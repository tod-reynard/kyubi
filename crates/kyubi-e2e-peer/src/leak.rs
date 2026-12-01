// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sensors of the network-leak harness
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#11-the-network-leak-harness)):
//! the fake SOCKS5 [`Recorder`], the [`Sentinel`] listeners that must see
//! nothing, and [`read_helper_ready`], which reads the helper protocol's
//! first events from a (fake) helper's stdout.
//!
//! The recorder speaks the subset kyubi's clients use (RFC 1928 CONNECT with RFC
//! 1929 username and password, or no authentication) and records every
//! request: the SOCKS username that selects the slot, the address type,
//! the host and the port. It forwards only the synthetic hosts on its
//! allowlist (`hs.test` and the like) to their loopback backends, and
//! refuses everything else with reply `0x02`, recording the attempt. It
//! resolves no name and opens no socket except to an allowlisted backend.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// A listener that must see no connection: it stands for a direct
/// destination, or for the proxy the hostile environment names. It counts
/// every connection on `127.0.0.1` and, when the port is free there, on
/// `[::1]`, and closes each at once.
pub struct Sentinel {
    port: u16,
    hits: Arc<AtomicUsize>,
    tasks: Vec<JoinHandle<()>>,
}

impl Sentinel {
    /// Starts counting on a free loopback port.
    ///
    /// # Errors
    ///
    /// When `127.0.0.1` cannot be bound.
    pub async fn start() -> Result<Self, RecorderError> {
        let v4 = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(RecorderError)?;
        let port = v4.local_addr().map_err(RecorderError)?.port();
        let hits = Arc::new(AtomicUsize::new(0));
        let mut tasks = vec![count(v4, Arc::clone(&hits))];
        if let Ok(v6) = TcpListener::bind(("::1", port)).await {
            tasks.push(count(v6, Arc::clone(&hits)));
        }
        Ok(Self { port, hits, tasks })
    }

    /// The port, the same on both addresses.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `127.0.0.1:<port>`.
    #[must_use]
    pub fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Connections seen so far.
    #[must_use]
    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

impl Drop for Sentinel {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn count(listener: TcpListener, hits: Arc<AtomicUsize>) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            hits.fetch_add(1, Ordering::SeqCst);
            drop(socket);
        }
    })
}

/// Reads the helper protocol's events from a helper's stdout until it is
/// listening and ready, and returns the SOCKS port of its `listening`
/// event. `None` if stdout ends first or an event does not parse.
pub fn read_helper_ready<B: std::io::BufRead>(lines: &mut std::io::Lines<B>) -> Option<u16> {
    let mut port = None;
    for line in lines {
        let event: serde_json::Value = serde_json::from_str(&line.ok()?).ok()?;
        match event.get("type")?.as_str()? {
            "listening" => port = Some(u16::try_from(event.get("port")?.as_u64()?).ok()?),
            "bootstrap" if event.get("ready")?.as_bool()? => return port,
            _ => {}
        }
    }
    None
}
/// The address type of a SOCKS5 request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrType {
    /// `0x03`: a name, resolved by the proxy (`socks5h`).
    Domain,
    /// `0x01`: an IPv4 literal.
    Ipv4,
    /// `0x04`: an IPv6 literal.
    Ipv6,
}

/// One SOCKS5 request the recorder read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The SOCKS username, or `None` when the client chose no
    /// authentication.
    pub user: Option<String>,
    /// The address type.
    pub atyp: AddrType,
    /// The host, as a name or a literal.
    pub host: String,
    /// The port.
    pub port: u16,
    /// Whether the host was on the allowlist and the recorder forwarded
    /// the stream to its backend.
    pub forwarded: bool,
}

/// A running recorder. Dropping it, or [`Recorder::stop`], closes the
/// listening socket.
pub struct Recorder {
    addr: SocketAddr,
    log: Arc<Mutex<Vec<Attempt>>>,
    task: JoinHandle<()>,
}

/// Why the recorder did not start.
#[derive(Debug, thiserror::Error)]
#[error("the SOCKS recorder could not listen on loopback")]
pub struct RecorderError(#[source] std::io::Error);

impl Recorder {
    /// Listens on `127.0.0.1` on a free port. `allow` maps each synthetic
    /// host name to the loopback backend it is forwarded to, whatever the
    /// requested port.
    ///
    /// # Errors
    ///
    /// When the loopback listener cannot be bound.
    pub async fn start(allow: BTreeMap<String, SocketAddr>) -> Result<Self, RecorderError> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(RecorderError)?;
        let addr = listener.local_addr().map_err(RecorderError)?;
        let log = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&log);
        let allow = Arc::new(allow);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, Arc::clone(&allow), Arc::clone(&record)));
            }
        });
        Ok(Self { addr, log, task })
    }

    /// The port the recorder listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Every request recorded so far, in arrival order.
    #[must_use]
    pub fn attempts(&self) -> Vec<Attempt> {
        self.log.lock().unwrap().clone()
    }

    /// Stops accepting and closes the listening socket. Streams already
    /// forwarded run on until either side closes.
    pub fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Reads exactly `n` bytes.
async fn read_n(socket: &mut TcpStream, n: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; n];
    socket.read_exact(&mut buf).await.ok()?;
    Some(buf)
}

async fn serve(
    mut socket: TcpStream,
    allow: Arc<BTreeMap<String, SocketAddr>>,
    log: Arc<Mutex<Vec<Attempt>>>,
) {
    let Some(attempt) = handshake(&mut socket).await else {
        return;
    };
    let backend = (attempt.atyp == AddrType::Domain)
        .then(|| allow.get(&attempt.host).copied())
        .flatten();
    let forwarded = backend.is_some();
    if let Ok(mut l) = log.lock() {
        l.push(Attempt {
            forwarded,
            ..attempt
        });
    }
    let Some(backend) = backend else {
        // 0x02: connection not allowed by ruleset.
        let _refused = socket.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return;
    };
    let Ok(mut upstream) = connect(backend).await else {
        // 0x05: connection refused.
        let _refused = socket.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return;
    };
    if socket
        .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
        .await
        .is_err()
    {
        return;
    }
    let _copied = tokio::io::copy_bidirectional(&mut socket, &mut upstream).await;
}

/// The one socket the recorder opens: to an allowlisted loopback backend.
#[expect(
    clippy::disallowed_methods,
    reason = "dev-only test support: the recorder forwards allowlisted hosts to their loopback backends"
)]
async fn connect(backend: SocketAddr) -> std::io::Result<TcpStream> {
    TcpStream::connect(backend).await
}

/// Reads the greeting, the authentication and the request, and returns
/// the request with `forwarded` unset. `None` for anything outside the
/// subset, which is closed without an answer.
async fn handshake(socket: &mut TcpStream) -> Option<Attempt> {
    let head = read_n(socket, 2).await?;
    if head.first() != Some(&5) {
        return None;
    }
    let methods = read_n(socket, usize::from(*head.get(1)?)).await?;
    let user = if methods.contains(&2) {
        socket.write_all(&[5, 2]).await.ok()?;
        let ver_len = read_n(socket, 2).await?;
        let user = read_n(socket, usize::from(*ver_len.get(1)?)).await?;
        let plen = read_n(socket, 1).await?;
        let _pass = read_n(socket, usize::from(*plen.first()?)).await?;
        socket.write_all(&[1, 0]).await.ok()?;
        Some(String::from_utf8_lossy(&user).into_owned())
    } else if methods.contains(&0) {
        socket.write_all(&[5, 0]).await.ok()?;
        None
    } else {
        let _refused = socket.write_all(&[5, 0xff]).await;
        return None;
    };
    let request = read_n(socket, 4).await?;
    if request.get(..3) != Some(&[5, 1, 0][..]) {
        let _refused = socket.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return None;
    }
    let (atyp, host) = match request.get(3)? {
        3 => {
            let len = read_n(socket, 1).await?;
            let name = read_n(socket, usize::from(*len.first()?)).await?;
            (
                AddrType::Domain,
                String::from_utf8_lossy(&name).into_owned(),
            )
        }
        1 => {
            let ip: [u8; 4] = read_n(socket, 4).await?.try_into().ok()?;
            (AddrType::Ipv4, Ipv4Addr::from(ip).to_string())
        }
        4 => {
            let ip: [u8; 16] = read_n(socket, 16).await?.try_into().ok()?;
            (AddrType::Ipv6, Ipv6Addr::from(ip).to_string())
        }
        _ => return None,
    };
    let port: [u8; 2] = read_n(socket, 2).await?.try_into().ok()?;
    Some(Attempt {
        user,
        atyp,
        host,
        port: u16::from_be_bytes(port),
        forwarded: false,
    })
}
