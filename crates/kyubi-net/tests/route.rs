// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How `make_http_client` carries out each route: the SOCKS route of a Tor
//! permit with the slot it names (D6), the verifier the core's revocation
//! answer selects (inventory row 8, Q76), and refusals for what is not
//! wired. Nothing here leaves loopback.

use std::time::Duration;

use kyubi_core::egress::{
    Denial, Destination, EgressPermit, EgressSettings, NetworkPolicy, OsFetch, Route, Slot, Stage,
    Transport,
};
use kyubi_net::{
    ClientError, ClientInputs, KeyExchange, SocksEndpoint, SocksSlots, TorAccess, Verifier,
    make_http_client,
};
use secrecy::ExposeSecret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn permit_at(policy: NetworkPolicy, dest: Destination, stage: Stage) -> EgressPermit {
    kyubi_core::egress::route(
        policy,
        dest,
        Transport::Tcp,
        stage,
        true,
        EgressSettings {
            third_party_on: true,
            require_tor: false,
            ipv4_only: false,
        },
    )
    .expect("the request is allowed")
}

fn permit(policy: NetworkPolicy) -> EgressPermit {
    permit_at(policy, Destination::Homeserver, Stage::Account)
}

/// The core's answer for the operating system's revocation fetches.
fn revocation(policy: NetworkPolicy) -> Result<EgressPermit, Denial> {
    kyubi_core::egress::route(
        policy,
        Destination::OperatingSystem(OsFetch::Revocation),
        Transport::Tcp,
        Stage::Account,
        false,
        EgressSettings {
            third_party_on: false,
            require_tor: false,
            ipv4_only: false,
        },
    )
}

/// The platform verifier, which may fetch revocation data outside any
/// proxy, only with the core's permit for that fetch; otherwise the bundled
/// roots. The core gives no such permit under `tor`, `tor-external` or
/// `proxy`, so those clients always get the bundled roots.
#[test]
fn the_os_checks_revocation_only_with_the_cores_permit() {
    let with = make_http_client(
        permit(NetworkPolicy::Direct),
        ClientInputs {
            tor: None,
            os_revocation: Some(revocation(NetworkPolicy::Direct).expect("allowed")),
            gate: None,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    )
    .expect("a direct client builds");
    assert_eq!(with.verifier(), Verifier::Platform);
    let without = make_http_client(permit(NetworkPolicy::Direct), ClientInputs::default())
        .expect("a direct client builds");
    assert_eq!(without.verifier(), Verifier::BundledRoots);
    for policy in [
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
    ] {
        assert!(
            revocation(policy).is_err(),
            "the core never lets the OS fetch revocation data for this policy"
        );
    }
}

/// Under `network.connections.ipv4_only` the operating system fetches nothing by
/// itself, whose requests kyubi could not keep off IPv6: no policy has the
/// permit, and the client takes the bundled roots (Q386, EG-29). A permit
/// from before the setting was turned on fits no client made after it.
#[test]
fn under_ipv4_only_the_os_checks_no_revocation() {
    let ask = |policy, dest| {
        kyubi_core::egress::route(
            policy,
            dest,
            Transport::Tcp,
            Stage::Account,
            false,
            EgressSettings {
                third_party_on: false,
                require_tor: false,
                ipv4_only: true,
            },
        )
    };
    for policy in [
        NetworkPolicy::Direct,
        NetworkPolicy::Proxy,
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
    ] {
        let revocation = Destination::OperatingSystem(OsFetch::Revocation);
        assert!(
            ask(policy, revocation).is_err(),
            "the operating system may not ask for this policy"
        );
    }
    let client = || ask(NetworkPolicy::Direct, Destination::Homeserver).expect("allowed");
    let bundled = make_http_client(client(), ClientInputs::default()).expect("a client");
    assert_eq!(bundled.verifier(), Verifier::BundledRoots);
    let earlier = make_http_client(
        client(),
        ClientInputs {
            tor: None,
            os_revocation: Some(revocation(NetworkPolicy::Direct).expect("allowed")),
            gate: None,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    );
    assert!(matches!(earlier, Err(ClientError::MismatchedPermit)));
}

/// A revocation permit must be one for the OS's revocation fetches under
/// the client's own policy.
#[test]
fn a_mismatched_revocation_permit_is_refused() {
    let endpoint = SocksEndpoint::helper(9);
    let slots = SocksSlots::random().expect("randomness");
    let result = make_http_client(
        permit(NetworkPolicy::Tor),
        ClientInputs {
            tor: Some(TorAccess {
                endpoint: &endpoint,
                slots: &slots,
            }),
            os_revocation: Some(revocation(NetworkPolicy::Direct).expect("allowed")),
            gate: None,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    );
    assert!(matches!(result, Err(ClientError::MismatchedPermit)));
    let result = make_http_client(
        permit(NetworkPolicy::Direct),
        ClientInputs {
            tor: None,
            os_revocation: Some(permit(NetworkPolicy::Direct)),
            gate: None,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    );
    assert!(matches!(result, Err(ClientError::MismatchedPermit)));
}

/// A Tor permit without its SOCKS endpoint builds nothing, and nothing
/// falls back to a direct client (D6). The user-proxy route and isolated
/// slots are not wired yet.
#[test]
fn unwired_and_incomplete_routes_are_refused() {
    for policy in [NetworkPolicy::Tor, NetworkPolicy::TorExternal] {
        let result = make_http_client(permit(policy), ClientInputs::default());
        assert!(
            matches!(result, Err(ClientError::NoSocksEndpoint)),
            "a Tor permit without its endpoint is refused, not served directly"
        );
    }
    let result = make_http_client(permit(NetworkPolicy::Proxy), ClientInputs::default());
    assert!(
        matches!(result, Err(ClientError::NoProxy)),
        "a proxy permit without its proxy is refused, not served directly"
    );
    let result = make_http_client(
        permit(NetworkPolicy::Proxy),
        ClientInputs {
            proxy: Some("not a proxy: hs.test"),
            ..ClientInputs::default()
        },
    );
    let error = result.expect_err("text that is no URL builds no client");
    assert!(matches!(error, ClientError::NoProxy));
    assert!(!format!("{error:?} {error}").contains("hs.test"));
    let third = permit_at(NetworkPolicy::Tor, Destination::ThirdParty, Stage::Account);
    assert_eq!(third.facts().route, Route::Tor(Slot::PerDestination));
    let endpoint = SocksEndpoint::helper(9);
    let slots = SocksSlots::random().expect("randomness");
    let result = make_http_client(
        third,
        ClientInputs {
            tor: Some(TorAccess {
                endpoint: &endpoint,
                slots: &slots,
            }),
            os_revocation: None,
            gate: None,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    );
    assert!(matches!(
        result,
        Err(ClientError::RouteNotWired("isolated slot"))
    ));
}

/// One SOCKS5 CONNECT as a minimal server read it.
#[derive(Debug, PartialEq, Eq)]
struct Connect {
    user: String,
    atyp: u8,
    host: String,
    port: u16,
}

/// Reads one SOCKS5 greeting, username/password authentication (accepting
/// any pair) and CONNECT request, answers `0x02` (not allowed) and closes.
async fn socks_once(listener: &TcpListener) -> Connect {
    let (mut s, _) = listener.accept().await.expect("a connection arrives");
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await.expect("greeting");
    let mut methods = vec![0u8; usize::from(head[1])];
    s.read_exact(&mut methods).await.expect("methods");
    assert!(methods.contains(&2), "username/password offered");
    s.write_all(&[5, 2]).await.expect("method reply");
    let mut ver_len = [0u8; 2];
    s.read_exact(&mut ver_len).await.expect("auth header");
    let mut user = vec![0u8; usize::from(ver_len[1])];
    s.read_exact(&mut user).await.expect("user");
    let mut plen = [0u8; 1];
    s.read_exact(&mut plen).await.expect("password length");
    let mut pass = vec![0u8; usize::from(plen[0])];
    s.read_exact(&mut pass).await.expect("password");
    s.write_all(&[1, 0]).await.expect("auth reply");
    let mut req = [0u8; 4];
    s.read_exact(&mut req).await.expect("request");
    assert_eq!(&req[..3], &[5, 1, 0], "a CONNECT");
    let host = match req[3] {
        3 => {
            let mut len = [0u8; 1];
            s.read_exact(&mut len).await.expect("name length");
            let mut name = vec![0u8; usize::from(len[0])];
            s.read_exact(&mut name).await.expect("name");
            String::from_utf8(name).expect("ASCII name")
        }
        1 => {
            let mut ip = [0u8; 4];
            s.read_exact(&mut ip).await.expect("IPv4");
            std::net::Ipv4Addr::from(ip).to_string()
        }
        _ => {
            let mut ip = [0u8; 16];
            s.read_exact(&mut ip).await.expect("IPv6");
            std::net::Ipv6Addr::from(ip).to_string()
        }
    };
    let mut port = [0u8; 2];
    s.read_exact(&mut port).await.expect("port");
    let _refused = s.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await;
    Connect {
        user: String::from_utf8(user).expect("ASCII user"),
        atyp: req[3],
        host,
        port: u16::from_be_bytes(port),
    }
}

/// A Tor client hands the name to the proxy (`socks5h`, address type 3)
/// and authenticates with the credentials of the slot its permit names:
/// the account's slot on the account stage, the throwaway slot during
/// onboarding, and the two differ (D6, inventory row 2).
#[tokio::test]
async fn tor_clients_send_names_to_the_proxy_with_their_slots_credentials() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let endpoint = SocksEndpoint::new("127.0.0.1", listener.local_addr().expect("addr").port());
    let slots = SocksSlots::random().expect("randomness");
    let server = tokio::spawn(async move {
        let first = socks_once(&listener).await;
        let second = socks_once(&listener).await;
        (first, second)
    });
    for stage in [Stage::Account, Stage::Onboarding] {
        let client = make_http_client(
            permit_at(NetworkPolicy::TorExternal, Destination::Homeserver, stage),
            ClientInputs {
                tor: Some(TorAccess {
                    endpoint: &endpoint,
                    slots: &slots,
                }),
                os_revocation: None,
                gate: None,
                proxy: None,
                key_exchange: KeyExchange::default(),
                no_redirects: false,
            },
        )
        .expect("a Tor client builds");
        assert_eq!(client.verifier(), Verifier::BundledRoots);
        let result = client
            .into_reqwest()
            .get("http://hs.test/_matrix/client/versions")
            .timeout(Duration::from_secs(10))
            .send()
            .await;
        assert!(result.is_err(), "the proxy refused the CONNECT");
    }
    let (account, onboarding) = server.await.expect("the SOCKS task ends");
    assert_eq!(
        account,
        Connect {
            user: slots.account.user().expose_secret().to_owned(),
            atyp: 3,
            host: "hs.test".to_owned(),
            port: 80,
        }
    );
    assert_eq!(
        onboarding.user,
        slots.throwaway.user().expose_secret().to_owned()
    );
    assert_eq!((onboarding.atyp, onboarding.host.as_str()), (3, "hs.test"));
    assert_ne!(account.user, onboarding.user, "one slot per stage");
    assert_eq!(account.user.len(), 32, "128 bits as hex");
}

/// Reads one request's head from the proxy's side and answers it with
/// `503`.
async fn http_proxy_once(listener: &TcpListener) -> String {
    let (mut s, _) = listener.accept().await.expect("a connection arrives");
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut byte).await.expect("request head");
        head.extend_from_slice(&byte);
    }
    let _answered = s
        .write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
    String::from_utf8(head).expect("ASCII head")
}

/// A `proxy` client sends every request through the URL the user entered,
/// on both stages, and leaves the server's name to the proxy: an `https`
/// request as a `CONNECT`, an `http` one in absolute form, with the
/// credentials the URL holds. The server's name does not resolve, so a
/// direct request would fail without reaching the listener (D6, D20).
#[tokio::test]
async fn proxy_clients_send_everything_through_the_users_proxy() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let proxy = format!("http://sample:words@127.0.0.1:{port}");
    let server = tokio::spawn(async move {
        let mut heads = Vec::new();
        for _ in 0..4 {
            heads.push(http_proxy_once(&listener).await);
        }
        heads
    });
    for stage in [Stage::Account, Stage::Onboarding] {
        let client = make_http_client(
            permit_at(NetworkPolicy::Proxy, Destination::Homeserver, stage),
            ClientInputs {
                proxy: Some(&proxy),
                ..ClientInputs::default()
            },
        )
        .expect("a proxy client builds");
        assert_eq!(client.route(), Route::UserProxy);
        assert_eq!(client.verifier(), Verifier::BundledRoots);
        let client = client.into_reqwest();
        for url in ["https://hs.test/versions", "http://hs.test/versions"] {
            let _refused = client
                .get(url)
                .timeout(Duration::from_secs(10))
                .send()
                .await;
        }
    }
    let heads = tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .expect("every request reached the proxy")
        .expect("the proxy task ends");
    for (at, head) in heads.iter().enumerate() {
        let first = head.lines().next().expect("a request line");
        let wanted = if at % 2 == 0 {
            "CONNECT hs.test:443 HTTP/1.1"
        } else {
            "GET http://hs.test/versions HTTP/1.1"
        };
        assert_eq!(first, wanted);
        // `sample:words`, in Base64.
        assert!(
            head.to_ascii_lowercase()
                .contains("proxy-authorization: basic c2ftcgxlondvcmrz"),
            "{head}"
        );
    }
}

/// A `socks5h` proxy of a `proxy` account gets the server's name, not an
/// address (address type 3), with the credentials the URL holds.
#[tokio::test]
async fn a_socks_proxy_resolves_the_name() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let proxy = format!("socks5h://sample:words@127.0.0.1:{port}");
    let server = tokio::spawn(async move { socks_once(&listener).await });
    let client = make_http_client(
        permit(NetworkPolicy::Proxy),
        ClientInputs {
            proxy: Some(&proxy),
            ..ClientInputs::default()
        },
    )
    .expect("a proxy client builds")
    .into_reqwest();
    let result = client
        .get("http://hs.test/versions")
        .timeout(Duration::from_secs(10))
        .send()
        .await;
    assert!(result.is_err(), "the proxy refused the CONNECT");
    let connect = server.await.expect("the SOCKS task ends");
    assert_eq!(
        connect,
        Connect {
            user: "sample".to_owned(),
            atyp: 3,
            host: "hs.test".to_owned(),
            port: 80,
        }
    );
}
