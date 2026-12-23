// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The listener a browser comes back to after a login (D311, B251).

use std::time::Duration;

use kyubi_net::LoopbackListener;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

/// A connection to `port` on this machine, if anything listens there.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's browser, which connects to the listener alone"
)]
async fn open(port: u16) -> std::io::Result<TcpStream> {
    TcpStream::connect(("127.0.0.1", port)).await
}

async fn send(port: u16, line: &str) -> String {
    let mut stream = open(port).await.expect("it listens");
    stream
        .write_all(format!("{line}\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
        .await
        .expect("sent");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.expect("answered");
    answer
}

/// The port is never free while the listener lives, whatever comes to
/// it, so nobody else can take what the browser brings; and a
/// connection that says nothing holds up no other.
#[tokio::test]
async fn the_port_is_kept_through_every_request() {
    let mut listener = LoopbackListener::bind().await.expect("bound");
    let port = listener.port();
    let _silent = open(port).await.expect("open");
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let hearing = tokio::spawn(async move {
        for _ in 0..3 {
            let _sent = tell.send(listener.next_query().await);
        }
    });
    for turn in ["one", "two"] {
        assert!(
            send(port, "GET / HTTP/1.1").await.contains(" 200 "),
            "no query"
        );
        assert!(send(port, "POST /?x HTTP/1.1").await.contains(" 405 "));
        let answer = send(port, &format!("GET /?{turn} HTTP/1.1")).await;
        assert!(answer.ends_with("You can close this page."));
        assert_eq!(told.recv().await.as_deref(), Some(turn));
        TcpListener::bind(("127.0.0.1", port))
            .await
            .expect_err("nobody else can take the port");
    }
    hearing.abort();
    let _ended = hearing.await;
    // Closed once it is dropped.
    tokio::time::timeout(Duration::from_secs(5), async {
        while open(port).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the port is closed");
}
