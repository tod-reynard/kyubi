// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a list of VPN exits is asked for: by way of a stand-in for the proxy
//! inside the VPN. No VPN takes part in any test (Q1580).

use kyubi_core::vpn_exits::ExitList;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;

/// What a stand-in proxy was asked for.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    /// The SOCKS5 address type: 3 for a name.
    kind: u8,
    host: String,
    port: u16,
    /// The request's head, in lower case.
    head: String,
}

async fn socks(stream: &mut TcpStream) -> (u8, String, u16) {
    let [_version, methods] = [
        stream.read_u8().await.expect("read"),
        stream.read_u8().await.expect("read"),
    ];
    let mut offered = vec![0; usize::from(methods)];
    stream.read_exact(&mut offered).await.expect("read");
    stream.write_all(&[5, 0]).await.expect("written");
    let mut request = [0; 4];
    stream.read_exact(&mut request).await.expect("read");
    assert_eq!(request[3], 3, "a name, which the exit resolves");
    let length = stream.read_u8().await.expect("read");
    let mut host = vec![0; usize::from(length)];
    stream.read_exact(&mut host).await.expect("read");
    let port = stream.read_u16().await.expect("read");
    let host = String::from_utf8(host).expect("text");
    (request[3], host, port)
}

/// Takes one connection and answers the request in it with `body`.
async fn stand_in(listener: TcpListener, status: &str, body: Vec<u8>) -> Asked {
    let (mut stream, _from) = listener.accept().await.expect("a connection");
    let (kind, host, port) = socks(&mut stream).await;
    stream
        .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .expect("written");
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.expect("read"));
    }
    let answer = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
    let _cut_off = stream.write_all(answer.as_bytes()).await;
    let _cut_off = stream.write_all(&body).await;
    Asked {
        kind,
        host,
        port,
        head: String::from_utf8(head).expect("text").to_lowercase(),
    }
}

/// The permit to ask for Mullvad's list, with the stand-in at `port` in the
/// place of its proxy.
fn ask(port: u16) -> ListAsk {
    let ask = allowed(
        ExitSource::Mullvad,
        FetchLists::WhenAsked,
        false,
        KeyExchange::default(),
    );
    ListAsk {
        through: Endpoint {
            addr: u32::from(Ipv4Addr::LOCALHOST),
            port,
        },
        ..ask.expect("allowed")
    }
}

async fn through_stand_in(status: &str, body: Vec<u8>) -> (Result<Vec<u8>, NoExits>, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let port = listener.local_addr().expect("bound").port();
    let (read, asked) = tokio::join!(
        fetch(ask(port), "http://lists.test/exits"),
        stand_in(listener, status, body)
    );
    (read, asked)
}

/// The list comes through the proxy of the VPN alone, which resolves the
/// name too, and the request names neither kyubi, nor Matrix, nor an account.
#[tokio::test]
async fn a_list_comes_through_the_proxy_of_its_vpn() {
    let (read, asked) = through_stand_in("200 OK", b"[]".to_vec()).await;
    assert_eq!(read, Ok(b"[]".to_vec()));
    assert_eq!((asked.host.as_str(), asked.port), ("lists.test", 80));
    assert!(asked.head.starts_with("get /exits http/1.1"));
    for word in ["kyubi", "matrix", "cookie", "authorization", "referer"] {
        assert!(!asked.head.contains(word), "{word}");
    }
}

#[tokio::test]
async fn a_list_without_an_end_is_given_up_on() {
    let most = usize::try_from(LIST_BYTES).expect("fits");
    let (read, _) = through_stand_in("200 OK", vec![b' '; most + 1]).await;
    assert_eq!(read, Err(NoExits::NotTaken(NotTaken::TooLarge)));
}

#[tokio::test]
async fn no_list_says_what_was_missing() {
    let (read, _) = through_stand_in("503 Unavailable", Vec::new()).await;
    assert_eq!(read, Err(NoExits::NoAnswer));
    // Nothing listens where the proxy would be: the VPN is off.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let port = listener.local_addr().expect("bound").port();
    drop(listener);
    let read = fetch(ask(port), "http://lists.test/exits").await;
    assert_eq!(read, Err(NoExits::NoTunnel));
}

/// Nothing is asked for where the setting, or `network.tor.required`, says no,
/// and the user's own list has nobody to be asked of.
#[test]
fn the_settings_can_forbid_it() {
    let through = |source, setting, require_tor| {
        allowed(source, setting, require_tor, KeyExchange::default()).map(|ask| {
            (
                Ipv4Addr::from(ask.through.addr).to_string(),
                ask.through.port,
            )
        })
    };
    let asked = FetchLists::WhenAsked;
    assert_eq!(
        through(ExitSource::Mullvad, asked, false),
        Some(("10.64.0.1".to_owned(), 1080))
    );
    assert_eq!(
        through(ExitSource::Ivpn, asked, false),
        Some(("10.1.0.1".to_owned(), 1080))
    );
    assert_eq!(through(ExitSource::Own, asked, false), None);
    for source in ExitSource::ALL {
        assert_eq!(through(source, asked, true), None);
        for setting in [FetchLists::Never, FetchLists::Unread] {
            assert_eq!(through(source, setting, false), None);
        }
    }
}

/// The button names the host that is asked.
#[test]
fn the_named_host_is_the_one_that_is_asked() {
    for source in ExitSource::ALL {
        let host = list_url(source).map(|url| {
            let url = matrix_sdk::reqwest::Url::parse(url).expect("an address");
            assert_eq!(url.scheme(), "https");
            url.host_str().expect("a host").to_owned()
        });
        assert_eq!(host.as_deref(), list_host(source));
        assert_eq!(host.is_none(), source.core() == ExitList::Own);
    }
}
