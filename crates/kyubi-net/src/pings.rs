// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The HTTP/2 pings a client sends, so that a connection which died with a
//! network change is noticed and not used again (D1170,
//! [privacy-and-security.md](../../docs/privacy-and-security.md#http2-and-tls)).
//!
//! matrix-sdk 0.21.0's own client sends them
//! (`HttpSettings::make_client` in `src/http_client/native.rs`), and the
//! homeserver sees them, so Kyubi sends the same on every route (D23). It
//! waits longer for the answer: the SDK's five seconds cut an upload on a
//! slow line.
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
/// it with the SDK's source.
pub const EVERY: Duration = Duration::from_secs(10);

/// How long the answer to a ping may take. During an upload the ping waits
/// behind what was sent before it, which is up to what the homeserver takes
/// ahead (1 MiB for tuwunel), and a connection that is ended takes every
/// request on it along. This is enough from 35 kB a second on; matrix-sdk's
/// own five seconds need 210.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// How long it may take over Tor, which is slower, and where the next
/// connection may need a new circuit.
pub const ANSWER_WITHIN_OVER_TOR: Duration = Duration::from_secs(60);

/// How long a connection on `route` waits for the answer to a ping.
///
/// The choice is one literal for Tor and one for the rest, so it is not the
/// core's ("Left in the shell without a class" in docs/verification.md).
const fn answer_within(route: Route) -> Duration {
    match route {
        Route::Direct | Route::UserProxy => ANSWER_WITHIN,
        Route::Tor(_) => ANSWER_WITHIN_OVER_TOR,
    }
}

/// `builder` with the pings of a client on `route`.
pub(crate) fn with_pings(builder: ClientBuilder, route: Route) -> ClientBuilder {
    pinging(builder, EVERY, answer_within(route))
}

/// `builder` with a ping after `every` without a word, whose answer may take
/// `within`.
fn pinging(builder: ClientBuilder, every: Duration, within: Duration) -> ClientBuilder {
    builder
        .http2_keep_alive_interval(every)
        .http2_keep_alive_timeout(within)
        .http2_keep_alive_while_idle(true)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kyubi_core::egress::{Route, Slot};
    use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::time::Instant;

    use super::{ANSWER_WITHIN, ANSWER_WITHIN_OVER_TOR, EVERY, answer_within, pinging};
    use crate::cleartext_http2;

    const DATA: u8 = 0;
    const HEADERS: u8 = 1;
    const SETTINGS: u8 = 4;
    const PING: u8 = 6;
    const ACK: u8 = 1;

    /// One HTTP/2 frame: its type, flags, stream and payload (RFC 9113,
    /// section 4.1); `None` once the client closed the connection.
    async fn frame(socket: &mut (impl AsyncRead + Unpin)) -> Option<(u8, u8, [u8; 4], Vec<u8>)> {
        let mut head = [0; 9];
        socket.read_exact(&mut head).await.ok()?;
        let [a, b, c, kind, flags, stream @ ..] = head;
        let mut payload = vec![0; usize::try_from(u32::from_be_bytes([0, a, b, c])).ok()?];
        socket.read_exact(&mut payload).await.ok()?;
        Some((kind, flags, stream, payload))
    }

    async fn send(
        socket: &mut (impl AsyncWrite + Unpin),
        kind: u8,
        flags: u8,
        stream: [u8; 4],
        payload: &[u8],
    ) {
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
                    since = Instant::now();
                    send(&mut socket, HEADERS, 4, stream, &[0x88]).await;
                    send(&mut socket, DATA, 1, stream, &[]).await;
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

    /// How many times as fast as it says everything here runs. It runs by the
    /// real clock: a paused one jumps to the next timer while the kernel
    /// still carries bytes between the two ends, which on macOS made pings
    /// come half a minute late (B1523).
    const SPEED: u32 = 10;

    /// What a server sees of an idle client on `route` that it answers two
    /// pings of.
    async fn seen(route: Route) -> (Vec<Duration>, Duration) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}/", listener.local_addr().expect("an address"));
        let client = pinging(
            cleartext_http2(),
            EVERY / SPEED,
            answer_within(route) / SPEED,
        )
        .build()
        .expect("a client");
        let server = tokio::spawn(serve(listener, 2));
        let answer = client.get(url).send().await.expect("an answer");
        assert!(answer.bytes().await.expect("a body").is_empty());
        let seen = server.await.expect("the server ends");
        drop(client);
        seen
    }

    /// Checks the pings on `route`, whose answer may take `within`. A busy
    /// machine makes each step late and none early, so the lower bounds are
    /// exact, each counted from what the client had to hear before. The upper
    /// one tells the wait of one route from the other's.
    async fn pinged_and_closed(route: Route, within: Duration) {
        let (pings, closed) = seen(route).await;
        let [first, second, third] = pings[..] else {
            panic!("{pings:?}")
        };
        let (every, within) = (EVERY / SPEED, within / SPEED);
        assert!(first >= every, "{pings:?}");
        assert!(second >= first + every, "{pings:?}");
        assert!(third >= second + every, "{pings:?}");
        assert!(closed >= second + every + within, "{pings:?} {closed:?}");
        assert!(closed < third + within * 2, "{pings:?} {closed:?}");
    }

    /// D1170: an idle connection is pinged every ten seconds on every route,
    /// as matrix-sdk's own client pings it, and one that no longer answers is
    /// closed: after thirty seconds, over Tor after sixty.
    #[tokio::test]
    async fn an_idle_connection_is_pinged_and_closed_once_it_is_dead() {
        tokio::join!(
            pinged_and_closed(Route::Direct, ANSWER_WITHIN),
            pinged_and_closed(Route::UserProxy, ANSWER_WITHIN),
            pinged_and_closed(Route::Tor(Slot::Account), ANSWER_WITHIN_OVER_TOR),
            pinged_and_closed(Route::Tor(Slot::Throwaway), ANSWER_WITHIN_OVER_TOR),
        );
    }

    /// How much a homeserver lets a client send ahead of what it has read:
    /// hyper's own server, which tuwunel uses, takes this much.
    const AHEAD: u32 = 1024 * 1024;

    /// Reads one upload at `rate` bytes a second, as a slow line would bring
    /// it, and answers pings when it comes to them. Says how much it read.
    ///
    /// The line is a queue in memory, so that only `rate` and the window slow
    /// the client down, and not the kernel's buffers, which differ.
    async fn read_slowly(listener: TcpListener, rate: u32) -> usize {
        const WINDOW_UPDATE: u8 = 8;
        let (socket, _) = listener.accept().await.expect("a connection");
        let (mut from, mut to) = socket.into_split();
        let mut preface = [0; 24];
        from.read_exact(&mut preface).await.expect("the preface");
        let mut window = vec![0, 4];
        window.extend(AHEAD.to_be_bytes());
        send(&mut to, SETTINGS, 0, [0; 4], &window).await;
        let more = (AHEAD - 65_535).to_be_bytes();
        send(&mut to, WINDOW_UPDATE, 0, [0; 4], &more).await;
        let (line, mut arrives) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(frame) = frame(&mut from).await {
                line.send(frame).expect("somebody reads");
            }
        });
        let mut read = 0;
        while let Some((kind, flags, stream, payload)) = arrives.recv().await {
            match kind {
                SETTINGS if flags & ACK == 0 => send(&mut to, SETTINGS, ACK, [0; 4], &[]).await,
                PING if flags & ACK == 0 => send(&mut to, PING, ACK, [0; 4], &payload).await,
                DATA => {
                    read += payload.len();
                    let length = u32::try_from(payload.len()).expect("a frame");
                    tokio::time::sleep(Duration::from_secs(1) * length / rate).await;
                    if length != 0 {
                        for of in [[0; 4], stream] {
                            send(&mut to, WINDOW_UPDATE, 0, of, &length.to_be_bytes()).await;
                        }
                    }
                    if flags & 1 != 0 {
                        send(&mut to, HEADERS, 5, stream, &[0x88]).await;
                    }
                }
                _ => {}
            }
        }
        read
    }

    /// Whether an upload of 3 MiB ends well on a line of `rate` bytes a
    /// second, if the answer to a ping may take `within`.
    async fn uploads(rate: u32, within: Duration) -> bool {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}/", listener.local_addr().expect("an address"));
        let client = pinging(cleartext_http2(), EVERY / SPEED, within / SPEED)
            .build()
            .expect("a client");
        let server = tokio::spawn(read_slowly(listener, rate * SPEED));
        let size = 3 * 1024 * 1024;
        let answer = client.post(url).body(vec![0; size]).send().await;
        let whole = answer.is_ok();
        drop((answer, client));
        let read = server.await.expect("the server ends");
        assert!(!whole || read == size, "{read}");
        whole
    }

    /// D1170: during an upload the answer to a ping waits behind what was
    /// sent before it, and nothing else that comes counts as a sign of life.
    /// A slow line must not lose its upload to that, as it would with the
    /// five seconds of matrix-sdk.
    #[tokio::test]
    async fn a_slow_upload_is_not_cut() {
        let (direct, tor, as_the_sdk) = tokio::join!(
            uploads(100_000, answer_within(Route::Direct)),
            uploads(50_000, answer_within(Route::Tor(Slot::Account))),
            uploads(100_000, Duration::from_secs(5)),
        );
        assert!(direct);
        assert!(tor);
        assert!(!as_the_sdk, "the wait could be the SDK's");
    }
}
