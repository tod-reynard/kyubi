// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The HTTP/2 pings a client sends, so that a connection which died with a
//! network change is noticed and not used again (D1170,
//! [privacy-and-security.md](../../docs/privacy-and-security.md#http2-and-tls)).
//!
//! matrix-sdk 0.21.0's own client sends them
//! (`HttpSettings::make_client` in `src/http_client/native.rs`), and the
//! homeserver sees them, so Kyubi sends the same on every route (D23). How
//! long it waits for an answer is no one's to see, and Tor gets longer.
//!
//! hyper pings a connection on which nothing was read for [`EVERY`], and
//! ends it once the answer is late, whatever else arrives by then
//! (`KeepAlive` in `src/proto/h2/ping.rs` of 1.12.0). A connection nobody
//! uses is closed by the pool all the same: a ping is no use of it.

use std::time::Duration;

use kyubi_core::egress::Route;
use reqwest::ClientBuilder;

/// How long nothing was read on a connection before a ping goes out:
/// matrix-sdk's `HTTP2_KEEP_ALIVE_INTERVAL`. A test in `kyubi-e2e` compares
/// both values with the SDK's source.
pub const EVERY: Duration = Duration::from_secs(10);

/// How long the answer to a ping may take: matrix-sdk's
/// `HTTP2_KEEP_ALIVE_TIMEOUT`.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// How long it may take over Tor, where the answer queues behind a download
/// on the same circuit. A connection that is ended takes every request on it
/// along, and the next one may need a new circuit.
pub const ANSWER_WITHIN_OVER_TOR: Duration = Duration::from_secs(30);

/// `builder` with the pings of a client on `route`.
///
/// The choice is one literal for Tor and one for the rest, so it is not the
/// core's ("Left in the shell without a class" in docs/verification.md).
pub(crate) fn with_pings(builder: ClientBuilder, route: Route) -> ClientBuilder {
    let within = match route {
        Route::Direct | Route::UserProxy => ANSWER_WITHIN,
        Route::Tor(_) => ANSWER_WITHIN_OVER_TOR,
    };
    builder
        .http2_keep_alive_interval(EVERY)
        .http2_keep_alive_timeout(within)
        .http2_keep_alive_while_idle(true)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kyubi_core::egress::{Route, Slot};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::time::Instant;

    use super::{ANSWER_WITHIN, ANSWER_WITHIN_OVER_TOR, EVERY, with_pings};

    const DATA: u8 = 0;
    const HEADERS: u8 = 1;
    const SETTINGS: u8 = 4;
    const PING: u8 = 6;
    const ACK: u8 = 1;

    /// One HTTP/2 frame: its type, flags, stream and payload (RFC 9113,
    /// section 4.1); `None` once the client closed the connection.
    async fn frame(socket: &mut TcpStream) -> Option<(u8, u8, [u8; 4], Vec<u8>)> {
        let mut head = [0; 9];
        socket.read_exact(&mut head).await.ok()?;
        let [a, b, c, kind, flags, stream @ ..] = head;
        let mut payload = vec![0; usize::try_from(u32::from_be_bytes([0, a, b, c])).ok()?];
        socket.read_exact(&mut payload).await.ok()?;
        Some((kind, flags, stream, payload))
    }

    async fn send(socket: &mut TcpStream, kind: u8, flags: u8, stream: [u8; 4], payload: &[u8]) {
        let [.., length] = payload.len().to_be_bytes();
        let mut frame = vec![0, 0, length, kind, flags];
        frame.extend(stream);
        frame.extend(payload);
        let _closed = socket.write_all(&frame).await;
    }

    /// Answers the one request of `listener`'s first connection, and then
    /// each ping but those after the first `answered`. Gives the times at
    /// which pings came and the time the client closed the connection,
    /// counted from the answer.
    async fn serve(listener: TcpListener, answered: usize) -> (Vec<Duration>, Duration) {
        let (mut socket, _) = listener.accept().await.expect("a connection");
        let mut preface = [0; 24];
        socket.read_exact(&mut preface).await.expect("the preface");
        send(&mut socket, SETTINGS, 0, [0; 4], &[]).await;
        let mut since = Instant::now();
        let mut pings = Vec::new();
        while let Some((kind, flags, stream, payload)) = frame(&mut socket).await {
            match kind {
                SETTINGS if flags & ACK == 0 => {
                    send(&mut socket, SETTINGS, ACK, [0; 4], &[]).await;
                }
                HEADERS => {
                    // `:status: 200` from HPACK's static table, then an empty
                    // body that ends the stream.
                    send(&mut socket, HEADERS, 4, stream, &[0x88]).await;
                    send(&mut socket, DATA, 1, stream, &[]).await;
                    since = Instant::now();
                }
                PING if flags & ACK == 0 => {
                    pings.push(since.elapsed());
                    if pings.len() <= answered {
                        send(&mut socket, PING, ACK, [0; 4], &payload).await;
                    }
                }
                _ => {}
            }
        }
        (pings, since.elapsed())
    }

    /// What a server sees of an idle client on `route` that it answers two
    /// pings of.
    async fn seen(route: Route) -> (Vec<Duration>, Duration) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}/", listener.local_addr().expect("an address"));
        let builder = reqwest::Client::builder()
            .no_proxy()
            .http2_prior_knowledge();
        let client = with_pings(builder, route).build().expect("a client");
        let server = tokio::spawn(serve(listener, 2));
        let answer = client.get(url).send().await.expect("an answer");
        assert!(answer.bytes().await.expect("a body").is_empty());
        let seen = server.await.expect("the server ends");
        drop(client);
        seen
    }

    fn about(seen: Duration, expected: Duration) -> bool {
        seen.abs_diff(expected) < Duration::from_millis(500)
    }

    /// D1170: an idle connection is pinged every ten seconds on every route,
    /// as matrix-sdk's own client pings it, and one that no longer answers is
    /// closed: after five seconds as the SDK does it, over Tor after thirty.
    #[tokio::test(start_paused = true)]
    async fn an_idle_connection_is_pinged_and_closed_once_it_is_dead() {
        for (route, within) in [
            (Route::Direct, ANSWER_WITHIN),
            (Route::UserProxy, ANSWER_WITHIN),
            (Route::Tor(Slot::Account), ANSWER_WITHIN_OVER_TOR),
            (Route::Tor(Slot::Throwaway), ANSWER_WITHIN_OVER_TOR),
        ] {
            let (pings, closed) = seen(route).await;
            assert_eq!(pings.len(), 3, "{pings:?}");
            for (ping, at) in pings.iter().zip([EVERY, EVERY * 2, EVERY * 3]) {
                assert!(about(*ping, at), "{pings:?}");
            }
            assert!(about(closed, EVERY * 3 + within), "{closed:?}");
        }
    }
}
