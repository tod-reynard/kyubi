// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `make_http_client` against permits from the core's egress decision, and
//! what its client puts on the wire (testing-and-automation.md, layer 12):
//! a raw loopback TCP listener, not a mock server, reads the request bytes,
//! so the header order is the one on the wire.

use std::time::Duration;

use kyubi_core::egress::{
    Destination, EgressPermit, EgressSettings, NetworkPolicy, OsFetch, Route, Stage, Transport,
};
use kyubi_net::{ClientInputs, HopRefused, KeyExchange, SDK_DEFAULT_USER_AGENT, make_http_client};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SETTINGS: EgressSettings = EgressSettings {
    third_party_on: false,
    require_tor: false,
    ipv4_only: false,
};

fn permit(policy: NetworkPolicy) -> EgressPermit {
    kyubi_core::egress::route(
        policy,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        SETTINGS,
    )
    .expect("a homeserver request over TCP is allowed")
}

/// A direct client's inputs: the core allows the operating system's
/// revocation fetches under `direct`, so the client keeps the platform
/// verifier, as matrix-sdk's own client does.
fn direct_inputs() -> ClientInputs<'static> {
    let revocation = kyubi_core::egress::route(
        NetworkPolicy::Direct,
        Destination::OperatingSystem(OsFetch::Revocation),
        Transport::Tcp,
        Stage::Account,
        false,
        SETTINGS,
    )
    .expect("allowed under direct");
    ClientInputs {
        tor: None,
        os_revocation: Some(revocation),
        gate: None,
        proxy: None,
        key_exchange: KeyExchange::default(),
        no_redirects: false,
    }
}

/// Accepts one connection, reads one request head and answers `200 {}`.
/// Returns the head as text.
async fn capture_one(listener: TcpListener) -> String {
    let (mut socket, _) = listener.accept().await.expect("a connection arrives");
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket
            .read(&mut chunk)
            .await
            .expect("the request is readable");
        assert!(n > 0, "the client closed before sending a full head");
        buf.extend_from_slice(&chunk[..n]);
    }
    socket
        .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
        .await
        .expect("the answer is writable");
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("the head ends");
    String::from_utf8(buf[..end].to_vec()).expect("the head is ASCII")
}

/// The header lines of a request head, in order, without `host` (its port
/// changes per run).
fn header_lines(head: &str) -> Vec<String> {
    head.lines()
        .skip(1)
        .filter(|line| !line.to_ascii_lowercase().starts_with("host:"))
        .map(str::to_owned)
        .collect()
}

/// A direct client sends exactly the golden header set on a GET, in that
/// order: the SDK's User-Agent, reqwest's `accept` and `accept-encoding`,
/// and nothing else (no `accept-language`, `cookie` or `referer`).
#[tokio::test]
async fn direct_client_sends_the_golden_get_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let server = tokio::spawn(capture_one(listener));
    let client = make_http_client(permit(NetworkPolicy::Direct), direct_inputs())
        .expect("a direct client builds")
        .into_reqwest();
    let response = client
        .get(format!("http://{addr}/_matrix/client/versions"))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .expect("the request succeeds");
    assert!(response.status().is_success());
    let head = server.await.expect("the listener task ends");
    assert!(
        head.starts_with("GET /_matrix/client/versions HTTP/1.1\r\n"),
        "an HTTP/1.1 GET on loopback"
    );
    let golden = include_str!("golden/direct-get.txt");
    let expected: Vec<&str> = golden.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(header_lines(&head), expected);
    for banned in ["accept-language", "cookie", "referer", "proxy-"] {
        assert!(
            !head.to_ascii_lowercase().contains(banned),
            "the request carries no {banned} header"
        );
    }
}

/// Every client asks the core on each redirect hop (EG-16 to EG-20): a
/// loopback server that redirects to itself forever is followed ten times,
/// and the eleventh hop fails with the core's refusal, not reqwest's own
/// limit.
#[tokio::test]
async fn a_client_stops_an_endless_redirect_at_the_cores_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let server = tokio::spawn(async move {
        let mut served = 0usize;
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return served;
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            served += 1;
            let answer = format!(
                "HTTP/1.1 302 Found\r\nlocation: /hop/{served}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            let _written = socket.write_all(answer.as_bytes()).await;
        }
    });
    let client = make_http_client(permit(NetworkPolicy::Direct), direct_inputs())
        .expect("a direct client builds")
        .into_reqwest();
    let error = client
        .get(format!("http://{addr}/"))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .expect_err("an endless redirect fails");
    assert!(error.is_redirect(), "the failure is a refused redirect");
    let refused = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<HopRefused>())
        .expect("the core's refusal is the cause");
    assert!(refused.too_many, "EG-18 refused it: {refused}");
    assert!(!refused.downgrade && !refused.other_host && !refused.unsplit);
    server.abort();
}

/// The pinned User-Agent is the one every direct client sends.
#[tokio::test]
async fn direct_client_sends_the_sdk_user_agent() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let server = tokio::spawn(capture_one(listener));
    let client = make_http_client(permit(NetworkPolicy::Direct), direct_inputs())
        .expect("a direct client builds");
    assert_eq!(client.route(), Route::Direct);
    client
        .into_reqwest()
        .get(format!("http://{addr}/"))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .expect("the request succeeds");
    let head = server.await.expect("the listener task ends");
    let agent = head
        .lines()
        .find_map(|l| l.strip_prefix("user-agent: "))
        .expect("a user-agent header");
    assert_eq!(agent, SDK_DEFAULT_USER_AGENT);
    assert_eq!(agent, "matrix-rust-sdk");
}

/// D822: a homeserver that sends the client on to an onion host with a dot
/// after its name, which Tor would take for an ordinary one and give to an
/// exit, is not followed. Nothing is looked up for it: the core's refusal is
/// the error, where a failed lookup would be a connection error.
#[tokio::test]
async fn a_redirect_to_an_onion_host_with_a_dot_is_refused() {
    for (location, dotted) in [
        ("http://name.onion./", true),
        ("https://name.ONION../", true),
        ("https://name.onion:1/", false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("a request");
            let mut chunk = [0u8; 4096];
            let _head = socket.read(&mut chunk).await.expect("its head");
            let answer = format!(
                "HTTP/1.1 302 Found\r\nlocation: {location}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            socket.write_all(answer.as_bytes()).await.expect("sent");
        });
        let client = make_http_client(permit(NetworkPolicy::Direct), direct_inputs())
            .expect("a direct client builds")
            .into_reqwest();
        let error = client
            .get(format!("http://{addr}/"))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .expect_err("no onion host answers here");
        let refused = std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<HopRefused>());
        assert_eq!(
            refused.is_some_and(|r| r.onion_trailing_dot),
            dotted,
            "{location}"
        );
        if let Some(refused) = refused {
            assert!(refused.to_string().contains("a dot after it"), "{refused}");
        }
        server.await.expect("the server");
    }
}

/// How a request of a direct client to `url` failed, in the log's word.
async fn failed_with(url: String) -> &'static str {
    let error = make_http_client(permit(NetworkPolicy::Direct), direct_inputs())
        .expect("a direct client builds")
        .into_reqwest()
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .expect_err("no answer comes");
    kyubi_net::failure::request_word(&error)
}

#[tokio::test]
async fn the_log_tells_a_refused_a_cut_and_an_untrusted_connection_apart() {
    let closed = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let nobody = closed.local_addr().expect("address");
    drop(closed);
    assert_eq!(
        failed_with(format!("http://{nobody}/")).await,
        "connection_refused"
    );

    // Reads the request and hangs up.
    let cuts = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = cuts.local_addr().expect("address");
    let server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = cuts.accept().await {
            let _read = socket.read(&mut [0u8; 4096]).await;
        }
    });
    assert_eq!(
        failed_with(format!("http://{address}/")).await,
        "connection_lost"
    );
    server.abort();

    // Answers a TLS hello with something else.
    let plain = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = plain.local_addr().expect("address");
    let server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = plain.accept().await {
            let _read = socket.read(&mut [0u8; 4096]).await;
            let _written = socket.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        }
    });
    assert_eq!(failed_with(format!("https://{address}/")).await, "tls");
    server.abort();
}

/// What a proxy sends, one after each thing it reads.
type Answers = Option<&'static [&'static [u8]]>;

/// What a proxy that sends `answers` and then hangs up makes of a
/// request; without `answers` nobody listens.
async fn through_a_proxy(scheme: &str, target: &str, answers: Answers) -> &'static str {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let server = answers.map(|answers| {
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                for answer in answers {
                    let _read = socket.read(&mut [0u8; 4096]).await;
                    let _written = socket.write_all(answer).await;
                }
            }
        })
    });
    let proxy = format!("{scheme}://{address}");
    let inputs = ClientInputs {
        proxy: Some(&proxy),
        ..ClientInputs::default()
    };
    let error = make_http_client(permit(NetworkPolicy::Proxy), inputs)
        .expect("a proxy client builds")
        .into_reqwest()
        .get(target)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .expect_err("no answer comes");
    if let Some(server) = server {
        server.abort();
    }
    kyubi_net::failure::request_word(&error)
}

/// The words depend on fixed texts of hyper-util's private errors, so this
/// fails when an update of it changes them.
#[tokio::test]
async fn the_log_tells_what_failed_at_a_proxy_from_what_failed_behind_it() {
    /// The proxy takes a client without a login.
    const HELLO: &[u8] = &[5, 0];
    let cases: [(&str, Answers, &str); 6] = [
        ("nobody listens", None, "proxy_unreachable"),
        ("it hangs up", Some(&[]), "proxy_lost"),
        (
            "no way to the server",
            Some(&[HELLO, &[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]]),
            "unreachable",
        ),
        (
            "the server refuses",
            Some(&[HELLO, &[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]]),
            "connection_refused",
        ),
        (
            "its rules forbid it",
            Some(&[HELLO, &[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]]),
            "proxy_refused",
        ),
        ("it wants a login", Some(&[&[5, 255]]), "proxy_login"),
    ];
    for (what, answers, word) in cases {
        let got = through_a_proxy("socks5h", "http://hs.test/", answers).await;
        assert_eq!(got, word, "SOCKS: {what}");
    }
    let cases: [(&str, Answers, &str); 3] = [
        ("nobody listens", None, "proxy_unreachable"),
        (
            "it wants a login",
            Some(&[b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"]),
            "proxy_login",
        ),
        (
            "it opens no tunnel",
            Some(&[b"HTTP/1.1 502 Bad Gateway\r\n\r\n"]),
            "proxy_refused",
        ),
    ];
    for (what, answers, word) in cases {
        let got = through_a_proxy("http", "https://hs.test/", answers).await;
        assert_eq!(got, word, "HTTP: {what}");
    }
}
