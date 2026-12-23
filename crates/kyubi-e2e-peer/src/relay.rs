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
//! identity reset's test uses both. It can also keep an answer the
//! homeserver gave and give it again later, as an answer to an older
//! request that comes last (bug B336).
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
    /// Forwards it, hands the homeserver's answer on and keeps it, in place
    /// of the one kept before.
    Keep,
    /// Forwards nothing and answers with what [`Fault::Keep`] kept.
    Repeat,
    /// Forwards the first of them and hands the homeserver's answer on, as
    /// it was given, once [`Relay::relay_all`] or another fault has ended
    /// this one. The others go through.
    LateOnce,
    /// Keeps each of them back, and forwards it once [`Relay::relay_all`] or
    /// another fault has ended this one: the homeserver answers with what it
    /// has by then.
    Detain,
}

/// The requests a fault is for.
#[derive(Clone, Debug)]
struct Which {
    /// How their request lines start, in lower case.
    line: String,
    /// What their bodies hold; nothing for any body.
    body: Vec<u8>,
}

impl Which {
    fn is(&self, line: &str, request: &[u8]) -> bool {
        line.starts_with(&self.line)
            && (self.body.is_empty()
                || request
                    .windows(self.body.len())
                    .any(|part| part == self.body.as_slice()))
    }
}

/// The fault that is set, with the requests it is for.
type Rule = Arc<std::sync::Mutex<Option<(Fault, Which)>>>;

/// The answer [`Fault::Keep`] kept, as it was sent.
type Kept = Arc<std::sync::Mutex<Option<Vec<u8>>>>;

/// The last request [`Fault::Keep`] forwarded.
type Asked = Arc<std::sync::Mutex<Option<Vec<u8>>>>;

/// The first lines of the requests that came, in lower case.
type Lines = Arc<std::sync::Mutex<Vec<String>>>;

/// What a relayed connection reads of its [`Relay`].
#[derive(Clone, Debug)]
struct Shared {
    upstream: SocketAddr,
    refuse: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    rule: Rule,
    kept: Kept,
    asked: Asked,
    late: Arc<AtomicBool>,
    lines: Lines,
}

/// A running relay; it stops when dropped.
#[derive(Debug)]
pub struct Relay {
    url: String,
    shared: Shared,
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
        let shared = Shared {
            upstream,
            refuse: Arc::default(),
            refused: Arc::default(),
            rule: Rule::default(),
            kept: Kept::default(),
            asked: Asked::default(),
            late: Arc::default(),
            lines: Lines::default(),
        };
        let accepting = shared.clone();
        let (cut, watching) = watch::channel(false);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                if *watching.borrow() {
                    drop(socket);
                    continue;
                }
                tokio::spawn(relay(socket, accepting.clone(), watching.clone()));
            }
        });
        Ok(Self {
            url,
            shared,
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
        self.shared.refuse.store(on, Ordering::SeqCst);
    }

    /// Does `fault` to every request of `method` whose path starts with
    /// `path`, until [`Relay::relay_all`].
    pub fn fail(&self, fault: Fault, method: &str, path: &str) {
        self.fail_holding(fault, method, path, "");
    }

    /// As [`Relay::fail`], only for the requests whose body holds `body`:
    /// two syncs differ in nothing else.
    pub fn fail_holding(&self, fault: Fault, method: &str, path: &str, body: &str) {
        let which = Which {
            line: format!("{method} {path}").to_ascii_lowercase(),
            body: body.into(),
        };
        self.set_rule(Some((fault, which)));
    }

    /// Ends what [`Relay::fail`] set.
    pub fn relay_all(&self) {
        self.set_rule(None);
    }

    fn set_rule(&self, to: Option<(Fault, Which)>) {
        *self
            .shared
            .rule
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = to;
    }

    /// The answer [`Fault::Keep`] kept, as text.
    #[must_use]
    pub fn kept(&self) -> Option<String> {
        let kept = self.shared.kept()?;
        Some(String::from_utf8_lossy(&kept).into_owned())
    }

    /// Sends the last request [`Fault::Keep`] forwarded once more and keeps
    /// its answer, so that a test need not wait until an account asks again.
    pub async fn keep_again(&self) {
        let asked = self.shared.asked.lock();
        let asked = asked
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(request) = asked
            && let Some(answer) = whole_answer(self.shared.upstream, &request).await
        {
            self.shared.keep(&answer);
        }
    }

    /// Whether [`Fault::LateOnce`] has held an answer back.
    #[must_use]
    pub fn late(&self) -> bool {
        self.shared.late.load(Ordering::SeqCst)
    }

    /// How many requests of `method` whose path starts with `path` came.
    #[must_use]
    pub fn count(&self, method: &str, path: &str) -> usize {
        let start = format!("{method} {path}").to_ascii_lowercase();
        self.shared
            .lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|line| line.starts_with(&start))
            .count()
    }

    /// How many requests the relay has answered itself.
    #[must_use]
    pub fn refused(&self) -> usize {
        self.shared.refused.load(Ordering::SeqCst)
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
async fn relay(client: TcpStream, shared: Shared, mut cut: watch::Receiver<bool>) {
    let Ok(server) = connect(shared.upstream).await else {
        return;
    };
    let (from_client, to_client) = client.into_split();
    let (from_server, to_server) = server.into_split();
    let to_client = Arc::new(Mutex::new(to_client));
    let back = tokio::spawn(copy_back(from_server, Arc::clone(&to_client)));
    tokio::select! {
        () = forward(from_client, to_server, &to_client, &shared) => {}
        _cut = cut.wait_for(|cut| *cut) => {}
    }
    back.abort();
}

/// Forwards the client's requests, answering a refused upload itself.
async fn forward(
    mut from_client: OwnedReadHalf,
    mut to_server: OwnedWriteHalf,
    to_client: &Mutex<OwnedWriteHalf>,
    shared: &Shared,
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
        shared
            .lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line.to_owned());
        let upload =
            line.starts_with("post ") && line.contains("/media/") && line.contains("/upload");
        let fault = shared
            .rule
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .filter(|(_, which)| which.is(line, &request))
            .map(|(fault, _)| *fault)
            .filter(|fault| *fault != Fault::LateOnce || !shared.late.swap(true, Ordering::SeqCst));
        if fault == Some(Fault::Detain) {
            shared.lasts(Fault::Detain).await;
            if to_server.write_all(&request).await.is_err() {
                break;
            }
            continue;
        }
        if let Some(fault @ (Fault::Keep | Fault::Repeat | Fault::LateOnce)) = fault {
            let answer = if fault == Fault::Repeat {
                shared.kept()
            } else {
                whole_answer(shared.upstream, &request).await
            };
            if fault == Fault::Keep {
                shared.remember(&request);
            }
            match (fault, &answer) {
                (Fault::Keep, Some(answer)) => shared.keep(answer),
                (Fault::LateOnce, Some(_)) => shared.lasts(Fault::LateOnce).await,
                _ => {}
            }
            let Some(answer) = answer else { break };
            if to_client.lock().await.write_all(&answer).await.is_err() {
                break;
            }
            continue;
        }
        if fault == Some(Fault::LoseAnswer) && !answered(shared.upstream, &request).await {
            break;
        }
        if fault.is_some() || (upload && shared.refuse.load(Ordering::SeqCst)) {
            shared.refused.fetch_add(1, Ordering::SeqCst);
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

impl Shared {
    /// Waits until `fault` has ended.
    async fn lasts(&self, fault: Fault) {
        let holds = || {
            let rule = self.rule.lock();
            let rule = rule.unwrap_or_else(std::sync::PoisonError::into_inner);
            matches!(*rule, Some((set, _)) if set == fault)
        };
        while holds() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    fn keep(&self, answer: &[u8]) {
        *self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(answer.to_vec());
    }

    fn remember(&self, request: &[u8]) {
        *self
            .asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(request.to_vec());
    }

    fn kept(&self) -> Option<Vec<u8>> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Sends `request` to the homeserver on a connection of its own and returns
/// its whole answer, whose body ends with its `content-length` or, sent in
/// chunks, with the last chunk; `None` for any other.
async fn whole_answer(upstream: SocketAddr, request: &[u8]) -> Option<Vec<u8>> {
    let (mut from, mut to) = connect(upstream).await.ok()?.into_split();
    to.write_all(request).await.ok()?;
    let mut answer = Vec::new();
    let head_end = read_head(&mut from, &mut answer).await?;
    let head = String::from_utf8_lossy(&answer[..head_end]).to_ascii_lowercase();
    if head.contains("transfer-encoding: chunked") {
        while !answer.ends_with(b"\r\n0\r\n\r\n") {
            read_more(&mut from, &mut answer).await?;
        }
        return Some(answer);
    }
    let length = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())?;
    let total = head_end + 4 + length;
    while answer.len() < total {
        read_more(&mut from, &mut answer).await?;
    }
    answer.truncate(total);
    Some(answer)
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
