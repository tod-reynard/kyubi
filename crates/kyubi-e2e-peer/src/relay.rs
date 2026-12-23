// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A loopback HTTP/1.1 relay in front of the harness homeserver that can
//! refuse media uploads or cut the network: fault injection for the T0 and
//! T1a tests
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#10-fault-injection)).
//!
//! A test points an account at the relay's URL, with that URL as the
//! harness allowlist, and the relay forwards each request to the homeserver
//! unchanged. While [`Relay::refuse_uploads`] is on, it answers every media
//! upload itself with `413 M_TOO_LARGE`, which matrix-sdk treats as
//! permanent and does not retry, and forwards nothing of it. The MSC4268
//! scenario uses it to make the history share's bundle upload fail before
//! the invite request, so the invite is not sent.
//!
//! [`Relay::fail`] does the same to one request by its method and path, or
//! has the homeserver do what it asks and loses the answer ([`Fault`]). The
//! identity reset's test uses both.
//!
//! While [`Relay::cut`] is on, the relay closes every connection it relays
//! and closes each new one as soon as it accepts it, so the client's
//! requests fail without an HTTP answer, as on a lost network; turned off,
//! it relays again on the same address. The outage tests use it (D107).
//!
//! The relay reads request heads to find uploads and copies everything
//! else as it comes: it expects HTTP/1.1 requests with a `content-length`
//! body, as reqwest sends to a plain `http://` server. A request with a
//! chunked body ends the relay's parsing of that connection, which it then
//! copies through unread.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

/// The answer to a refused upload.
const REFUSAL: &str = "{\"errcode\":\"M_TOO_LARGE\",\"error\":\"refused by the test relay\"}";

/// What the relay does to a request that [`Relay::fail`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers it with the refusal and forwards nothing.
    Refuse,
    /// Forwards it, waits for the homeserver's answer and answers with the
    /// refusal instead.
    LoseAnswer,
}

/// The fault that is set, with the start of the request lines it is for.
type Rule = Arc<std::sync::Mutex<Option<(Fault, String)>>>;

/// A running relay; it stops when dropped.
#[derive(Debug)]
pub struct Relay {
    url: String,
    refuse: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    rule: Rule,
    cut: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Relay {
    /// Starts a relay on a free loopback port in front of `upstream`, the
    /// harness homeserver's loopback address.
    ///
    /// # Errors
    ///
    /// When no loopback port can be bound.
    pub async fn start(upstream: SocketAddr) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let refuse = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(AtomicUsize::new(0));
        let (flag, count) = (Arc::clone(&refuse), Arc::clone(&refused));
        let rule = Rule::default();
        let ruled = Arc::clone(&rule);
        let (cut, watching) = watch::channel(false);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                if *watching.borrow() {
                    drop(socket);
                    continue;
                }
                tokio::spawn(relay(
                    socket,
                    upstream,
                    Arc::clone(&flag),
                    Arc::clone(&count),
                    Arc::clone(&ruled),
                    watching.clone(),
                ));
            }
        });
        Ok(Self {
            url,
            refuse,
            refused,
            rule,
            cut,
            task,
        })
    }

    /// The relay's URL, `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Turns the refusal of media uploads on or off.
    pub fn refuse_uploads(&self, on: bool) {
        self.refuse.store(on, Ordering::SeqCst);
    }

    /// Does `fault` to every request of `method` whose path starts with
    /// `path`, until [`Relay::relay_all`].
    pub fn fail(&self, fault: Fault, method: &str, path: &str) {
        let line = format!("{method} {path}").to_ascii_lowercase();
        self.set_rule(Some((fault, line)));
    }

    /// Ends what [`Relay::fail`] set.
    pub fn relay_all(&self) {
        self.set_rule(None);
    }

    fn set_rule(&self, to: Option<(Fault, String)>) {
        *self
            .rule
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = to;
    }

    /// How many requests the relay has answered itself.
    #[must_use]
    pub fn refused(&self) -> usize {
        self.refused.load(Ordering::SeqCst)
    }

    /// Cuts the network or restores it: while it is cut, every relayed
    /// connection is closed and every new one is closed once accepted.
    pub fn cut(&self, on: bool) {
        let _was = self.cut.send_replace(on);
    }
}

/// The one socket the relay opens: to the harness homeserver on loopback.
#[expect(
    clippy::disallowed_methods,
    reason = "dev-only test support: the fault-injecting relay forwards to the loopback harness homeserver"
)]
async fn connect(upstream: SocketAddr) -> std::io::Result<TcpStream> {
    TcpStream::connect(upstream).await
}

/// Relays one connection until either side closes it or the network is
/// cut, which closes both.
async fn relay(
    client: TcpStream,
    upstream: SocketAddr,
    refuse: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    rule: Rule,
    mut cut: watch::Receiver<bool>,
) {
    let Ok(server) = connect(upstream).await else {
        return;
    };
    let (from_client, to_client) = client.into_split();
    let (from_server, to_server) = server.into_split();
    let to_client = Arc::new(Mutex::new(to_client));
    let back = tokio::spawn(copy_back(from_server, Arc::clone(&to_client)));
    tokio::select! {
        () = forward(from_client, to_server, &to_client, upstream, &refuse, &refused, &rule) => {}
        _cut = cut.wait_for(|cut| *cut) => {}
    }
    back.abort();
}

/// Forwards the client's requests, answering a refused upload itself.
async fn forward(
    mut from_client: OwnedReadHalf,
    mut to_server: OwnedWriteHalf,
    to_client: &Mutex<OwnedWriteHalf>,
    upstream: SocketAddr,
    refuse: &AtomicBool,
    refused: &AtomicUsize,
    rule: &std::sync::Mutex<Option<(Fault, String)>>,
) {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let Some(head_end) = read_head(&mut from_client, &mut buf).await else {
            break;
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
        if head.contains("transfer-encoding: chunked") {
            // Not parsed: copy the rest of the connection through.
            if to_server.write_all(&buf).await.is_err() {
                break;
            }
            let _copied = tokio::io::copy(&mut from_client, &mut to_server).await;
            break;
        }
        let length = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let total = head_end + 4 + length;
        while buf.len() < total {
            if read_more(&mut from_client, &mut buf).await.is_none() {
                return;
            }
        }
        let request: Vec<u8> = buf.drain(..total).collect();
        let line = head.lines().next().unwrap_or_default();
        let upload =
            line.starts_with("post ") && line.contains("/media/") && line.contains("/upload");
        let fault = rule
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .filter(|(_, start)| line.starts_with(start.as_str()))
            .map(|(fault, _)| *fault);
        if fault == Some(Fault::LoseAnswer) && !answered(upstream, &request).await {
            break;
        }
        if fault.is_some() || (upload && refuse.load(Ordering::SeqCst)) {
            refused.fetch_add(1, Ordering::SeqCst);
            let answer = format!(
                "HTTP/1.1 413 Payload Too Large\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{REFUSAL}",
                REFUSAL.len()
            );
            if to_client
                .lock()
                .await
                .write_all(answer.as_bytes())
                .await
                .is_err()
            {
                break;
            }
            continue;
        }
        if to_server.write_all(&request).await.is_err() {
            break;
        }
    }
}

/// Sends `request` to the homeserver on a connection of its own, and
/// whether it answered; the answer goes nowhere.
async fn answered(upstream: SocketAddr, request: &[u8]) -> bool {
    let Ok(mut server) = connect(upstream).await else {
        return false;
    };
    if server.write_all(request).await.is_err() {
        return false;
    }
    let mut first = [0u8; 1024];
    matches!(server.read(&mut first).await, Ok(n) if n > 0)
}

/// Reads until `buf` holds a whole request head and returns where it ends;
/// `None` when the connection closes first.
async fn read_head(from: &mut OwnedReadHalf, buf: &mut Vec<u8>) -> Option<usize> {
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some(end);
        }
        read_more(from, buf).await?;
    }
}

async fn read_more(from: &mut OwnedReadHalf, buf: &mut Vec<u8>) -> Option<()> {
    let mut chunk = vec![0u8; 16 * 1024];
    match from.read(&mut chunk).await {
        Ok(0) | Err(_) => None,
        Ok(n) => {
            buf.extend_from_slice(chunk.get(..n)?);
            Some(())
        }
    }
}

/// Copies the server's answers to the client as they come.
async fn copy_back(mut from: OwnedReadHalf, to: Arc<Mutex<OwnedWriteHalf>>) {
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        match from.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let Some(bytes) = chunk.get(..n) else { break };
                if to.lock().await.write_all(bytes).await.is_err() {
                    break;
                }
            }
        }
    }
}
