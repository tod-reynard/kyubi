// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one socket kyubi listens on: where the browser comes back to after a
//! login on a homeserver's page (D311;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#fail-closed-rules),
//! rule 5).
//!
//! matrix-sdk has such a listener (`utils::local_server`), which ends with
//! the first request it hears. Any program of any user of the machine may
//! send that request, and whoever then takes the port receives the login
//! token the browser brings. This one keeps its port until it is dropped,
//! and hands on what every request brought.

use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

/// The ports it takes one of: matrix-sdk's own range, since the homeserver
/// reads the port in the address its page leads back to (D23).
const FIRST_PORT: u16 = 20_000;
const PORTS: u16 = 10_000;

/// How many ports are tried, as many as matrix-sdk tries.
const TRIES: usize = 11;

/// How many connections are served at once; further ones wait.
const CONNECTIONS: usize = 16;

/// How long a connection may take over its request. A browser also opens
/// connections it sends nothing on.
const REQUEST_LIMIT: Duration = Duration::from_secs(10);

/// The most a request's head may hold.
const HEAD_LIMIT: usize = 32 * 1024;

/// The wait after a connection that could not be taken, so that a machine
/// out of file handles is not asked again at once.
const AFTER_ERROR: Duration = Duration::from_millis(100);

/// What the browser shows. It names no program.
const DONE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\
     Content-Length: 24\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
const DONE_TEXT: &str = "You can close this page.";
const REFUSED: &str =
    "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// A listener on `127.0.0.1` for what a browser brings back. Dropping it
/// closes the port and every connection.
#[derive(Debug)]
pub struct LoopbackListener {
    listener: TcpListener,
    port: u16,
    served: JoinSet<Option<String>>,
}

impl LoopbackListener {
    /// Listens on a random free port.
    ///
    /// # Errors
    ///
    /// When no port could be taken, or the operating system gave no random
    /// bytes.
    pub async fn bind() -> io::Result<Self> {
        let mut last = None;
        for _ in 0..TRIES {
            let mut drawn = [0_u8; 4];
            getrandom::fill(&mut drawn).map_err(io::Error::other)?;
            let offset = u32::from_ne_bytes(drawn) % u32::from(PORTS);
            let port = FIRST_PORT.saturating_add(u16::try_from(offset).unwrap_or(0));
            match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                Ok(listener) => {
                    return Ok(Self {
                        listener,
                        port,
                        served: JoinSet::new(),
                    });
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| io::ErrorKind::AddrInUse.into()))
    }

    /// The port it holds.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The query of the next request that has one. A call may be dropped at
    /// any time and made again.
    pub async fn next_query(&mut self) -> String {
        loop {
            tokio::select! {
                biased;
                Some(done) = self.served.join_next() => {
                    if let Ok(Some(query)) = done {
                        return query;
                    }
                }
                taken = self.listener.accept(), if self.served.len() < CONNECTIONS => {
                    match taken {
                        Ok((stream, _from)) => {
                            self.served.spawn(async move {
                                timeout(REQUEST_LIMIT, serve(stream)).await.ok().flatten()
                            });
                        }
                        Err(_) => sleep(AFTER_ERROR).await,
                    }
                }
            }
        }
    }
}

/// Reads one request, answers it, and returns its query.
async fn serve(mut stream: TcpStream) -> Option<String> {
    let mut head = Vec::new();
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let mut part = [0_u8; 2048];
        let read = stream.read(&mut part).await.ok().filter(|read| *read > 0)?;
        head.extend(part.iter().take(read));
        if head.len() > HEAD_LIMIT {
            return None;
        }
    }
    let request = Request::read(&head);
    let answer = match &request {
        Some(Request { head: true, .. }) => DONE.to_owned(),
        Some(_) => format!("{DONE}{DONE_TEXT}"),
        None => REFUSED.to_owned(),
    };
    // What the browser brought counts whether or not it hears the answer.
    let _heard = stream.write_all(answer.as_bytes()).await;
    let _closed = stream.shutdown().await;
    request?.query
}

/// What the first line of a request says.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    /// Whether it asks for the head alone.
    head: bool,
    query: Option<String>,
}

impl Request {
    /// Reads a `GET` or a `HEAD` request; `None` for anything else.
    fn read(head: &[u8]) -> Option<Self> {
        let line = head.split(|byte| *byte == b'\r').next()?;
        let mut words = std::str::from_utf8(line).ok()?.split(' ');
        let (method, target, version) = (words.next()?, words.next()?, words.next()?);
        if words.next().is_some() || !version.starts_with("HTTP/1.") {
            return None;
        }
        let head = match method {
            "GET" => false,
            "HEAD" => true,
            _ => return None,
        };
        let query = target
            .split_once('?')
            .map(|(_path, query)| query.to_owned())
            .filter(|query| !query.is_empty());
        Some(Self { head, query })
    }
}

#[cfg(test)]
mod tests {
    use super::{DONE, DONE_TEXT, Request};

    /// The query of the request `head`, empty for a request without one.
    fn query(head: &str) -> Option<String> {
        Request::read(head.as_bytes()).map(|request| request.query.unwrap_or_default())
    }

    #[test]
    fn a_request_is_read_by_its_first_line() {
        assert_eq!(
            query("GET /callback?code=a&state=b HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some("code=a&state=b".to_owned())
        );
        assert_eq!(query("HEAD /?x HTTP/1.0\r\n\r\n"), Some("x".into()));
        assert_eq!(
            query("GET /favicon.ico HTTP/1.1\r\n\r\n"),
            Some(String::new())
        );
        assert_eq!(query("GET /? HTTP/1.1\r\n\r\n"), Some(String::new()));
        for other in [
            "",
            "\r\n\r\n",
            "GET\r\n\r\n",
            "GET /?x\r\n\r\n",
            "GET /?x SSH-2\r\n\r\n",
            "GET /?x y HTTP/1.1\r\n\r\n",
            "POST /?x HTTP/1.1\r\n\r\n",
        ] {
            assert_eq!(query(other), None, "{other:?}");
        }
        assert_eq!(Request::read(b"GET /?\xff HTTP/1.1\r\n\r\n"), None);
        assert!(DONE.contains(&format!("Content-Length: {}\r\n", DONE_TEXT.len())));
    }
}
