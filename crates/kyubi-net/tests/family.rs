// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The address family of a permit (EG-15, D43): a `direct` client built
//! for an IPv4 permit never connects over IPv6. Loopback only: `[::1]`
//! stands for the IPv6 route outside an IPv4-only VPN.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_core::egress::{
    AddressFamily, Destination, EgressPermit, EgressSettings, NetworkPolicy, Stage, Transport,
};
use kyubi_net::{ClientInputs, make_http_client};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn direct(ipv4_only: bool) -> EgressPermit {
    kyubi_core::egress::route(
        NetworkPolicy::Direct,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        EgressSettings {
            third_party_on: false,
            require_tor: false,
            ipv4_only,
        },
    )
    .expect("a direct homeserver request is allowed")
}

/// Counts connections on `listener` and answers each with an empty `200`.
fn count(listener: TcpListener, hits: Arc<AtomicUsize>) {
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            hits.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _read = socket.read(&mut buf).await;
                let _written = socket
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    .await;
            });
        }
    });
}

/// With `ipv4_only` on, the permit says `Ipv4`, and the client refuses an
/// IPv6 literal and reaches a name that resolves to both families over
/// IPv4 only. The same request on an `Any` client does reach `[::1]`, so
/// the IPv6 listener can see a connection when one is made.
#[tokio::test]
async fn an_ipv4_permit_never_connects_over_ipv6() {
    let v4 = TcpListener::bind("127.0.0.1:0").await.expect("bind IPv4");
    let port = v4.local_addr().expect("address").port();
    let v6 = TcpListener::bind(("::1", port))
        .await
        .expect("IPv6 loopback is available on the same port");
    let (v4_hits, v6_hits) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    count(v4, Arc::clone(&v4_hits));
    count(v6, Arc::clone(&v6_hits));

    let permit = direct(true);
    assert!(matches!(permit.facts().family, AddressFamily::Ipv4));
    let bound = make_http_client(permit, ClientInputs::default())
        .expect("a direct client builds")
        .into_reqwest();
    let refused = bound
        .get(format!("http://[::1]:{port}/"))
        .timeout(Duration::from_secs(5))
        .send()
        .await;
    assert!(refused.is_err(), "an IPv6 literal is unreachable");
    let named = bound
        .get(format!("http://localhost:{port}/"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .expect("localhost is reachable over IPv4");
    assert!(named.status().is_success());
    assert_eq!(v6_hits.load(Ordering::SeqCst), 0, "nothing over IPv6");
    assert!(
        v4_hits.load(Ordering::SeqCst) >= 1,
        "the request went over IPv4"
    );

    let permit = direct(false);
    assert!(matches!(permit.facts().family, AddressFamily::Any));
    let any = make_http_client(permit, ClientInputs::default())
        .expect("a direct client builds")
        .into_reqwest();
    any.get(format!("http://[::1]:{port}/"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .expect("an unbound client reaches the IPv6 literal");
    assert_eq!(
        v6_hits.load(Ordering::SeqCst),
        1,
        "the control reached [::1]"
    );
}
