// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-tor`: arti behind a local SOCKS5 bridge, one isolated client per
//! slot (D5, D6;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! The supervisor in `kyubi-net` starts it with
//! `--state-dir <dir> --cache-dir <dir> --port-hint <port>` and talks to it
//! in newline-delimited JSON ([`protocol`]): stdin carries `configure`,
//! `add_client`, `remove_client`, `circuits`, `dormant` and `shutdown`; stdout
//! carries `listening`, `bootstrap`, `circuits` and `error`. EOF on stdin ends the helper, so a
//! crashed GUI leaves none behind. stderr carries log lines that name no
//! host, credential or slot.
//!
//! The helper binds `127.0.0.1:<port-hint>`, or `127.0.0.1:0` if that
//! fails, and no other address. The arti client is made at the first
//! `configure`, unbootstrapped and bootstrapping on demand, and the helper
//! then starts its bootstrap, so the supervisor's `ready` arrives without a
//! request having to wait for it.
//!
//! A build with the `test-network` feature, which only the end-to-end
//! harness builds, takes one more argument, `--test-network <file>`, and
//! refuses to start without it: arti then joins the private network the
//! file describes and never the public one (D44, D45).

#![warn(dead_code_pub_in_binary)]

mod bridge;
mod protocol;
mod tor;

use vstd::prelude::*;

verus! {

// Trusted models of the libraries the crate's verified island calls live
// here, and nowhere else in the crate (docs/verification.md, Verified
// islands). Everything outside a verus!{} block is ordinary, unverified Rust.
#[verus::trusted]
mod trusted;

} // verus!

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arti_client::HasKind as _;
use arti_client::config::Reconfigure;
use futures::StreamExt as _;
use kyubi_socks::creds::{Credential, CredentialMap, MapError, Slot, SlotKind};
use secrecy::{ExposeSecret, SecretString};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tracing::{info, warn};
use zeroize::Zeroize;

use crate::protocol::{Incoming, Kind, Outgoing};

/// The command line. Paths and a port only: no secret is ever an argument.
struct Args {
    state_dir: PathBuf,
    cache_dir: PathBuf,
    port_hint: u16,
    #[cfg(feature = "test-network")]
    test_network: PathBuf,
}

fn parse_args() -> Result<Args, &'static str> {
    let mut state_dir = None;
    let mut cache_dir = None;
    let mut port_hint = 0;
    #[cfg(feature = "test-network")]
    let mut test_network = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or("a flag without its value")?;
        match flag.to_str() {
            Some("--state-dir") => state_dir = Some(PathBuf::from(value)),
            Some("--cache-dir") => cache_dir = Some(PathBuf::from(value)),
            Some("--port-hint") => {
                port_hint = value
                    .to_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--port-hint is not a port")?;
            }
            #[cfg(feature = "test-network")]
            Some("--test-network") => test_network = Some(PathBuf::from(value)),
            _ => return Err("an unknown argument"),
        }
    }
    Ok(Args {
        state_dir: state_dir.ok_or("--state-dir is required")?,
        cache_dir: cache_dir.ok_or("--cache-dir is required")?,
        port_hint,
        #[cfg(feature = "test-network")]
        test_network: test_network
            .ok_or("this build joins only a test network; --test-network is required")?,
    })
}

fn main() -> ExitCode {
    // Before anything is read, and in release builds alone: a debugger has to
    // reach the others.
    let hardened = (!cfg!(debug_assertions))
        .then(|| kyubi_platform::harden_process(kyubi_platform::Program::Helper));
    init_logging();
    if let Some(got) = hardened {
        info!(
            event = "helper.hardened",
            no_dumps = got.no_dumps,
            closed_to_others = got.closed_to_others
        );
    }
    let args = match parse_args() {
        Ok(args) => args,
        Err(why) => {
            warn!(event = "helper.args_refused", reason = why);
            return ExitCode::from(2);
        }
    };
    // tor-rtcompat's rustls backend leaves the provider to the application
    // (docs/dependencies.md, TLS: one crypto provider).
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        warn!(event = "helper.crypto_provider_already_installed");
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_io) => {
            warn!(event = "helper.runtime_failed");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(run(args));
    // arti keeps background tasks; give them a moment, then go.
    runtime.shutdown_timeout(Duration::from_secs(2));
    code
}

/// Log lines on stderr: the helper's own at `info`, arti's at `warn`. No
/// environment variable changes the levels.
fn init_logging() {
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    let targets = Targets::new()
        .with_default(LevelFilter::WARN)
        .with_target("kyubi_tor", LevelFilter::INFO);
    let fmt = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_target(false);
    let _already = tracing_subscriber::registry()
        .with(targets)
        .with(fmt)
        .try_init();
}

async fn run(args: Args) -> ExitCode {
    #[cfg(feature = "test-network")]
    let base = match tor::read_network(&args.test_network) {
        Ok(network) => tor::Base {
            network,
            ..tor::base(&args.state_dir, &args.cache_dir)
        },
        Err(e) => {
            warn!(event = "helper.test_network_refused", reason = e.0.as_str());
            return ExitCode::from(2);
        }
    };
    #[cfg(not(feature = "test-network"))]
    let base = tor::base(&args.state_dir, &args.cache_dir);

    let Some(listener) = bind(args.port_hint).await else {
        warn!(event = "helper.bind_failed");
        return ExitCode::FAILURE;
    };
    let port = listener.local_addr().map_or(0, |a| a.port());

    let (out_tx, out_rx) = mpsc::unbounded_channel::<Outgoing>();
    let writer = tokio::spawn(write_stdout(out_rx));
    let _sent = out_tx.send(Outgoing::Listening {
        port,
        protocol: protocol::PROTOCOL,
    });
    info!(event = "helper.listening", hinted = port == args.port_hint);

    let map = match CredentialMap::new(&[]) {
        Ok(map) => Arc::new(Mutex::new(map)),
        Err(_never) => return ExitCode::FAILURE,
    };
    let slots = tor::Slots::default();
    let opener = Arc::new(tor::ArtiOpener::new(slots.clone()));
    let accept = tokio::spawn(accept_loop(listener, Arc::clone(&map), opener));

    let mut state = State {
        base,
        client: None,
        map,
        slots,
        out: out_tx,
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    // EOF, or a read error, ends the helper as `shutdown` does.
    while let Ok(Some(mut line)) = lines.next_line().await {
        let parsed = protocol::parse(&line);
        line.zeroize();
        match parsed {
            Ok(Incoming::Shutdown) => break,
            Ok(message) => state.handle(message).await,
            Err(_parse) => state.error("protocol", "a line that is not a protocol-v1 message"),
        }
    }
    info!(event = "helper.exiting");
    accept.abort();
    drop(state);
    let _flushed = tokio::time::timeout(Duration::from_secs(1), writer).await;
    ExitCode::SUCCESS
}

/// Binds `127.0.0.1:<hint>`, else `127.0.0.1:0`. Never another address.
async fn bind(hint: u16) -> Option<TcpListener> {
    if hint != 0
        && let Ok(listener) = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, hint))).await
    {
        return Some(listener);
    }
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .ok()
}

async fn accept_loop(
    listener: TcpListener,
    map: Arc<Mutex<CredentialMap>>,
    opener: Arc<tor::ArtiOpener>,
) {
    loop {
        // An accept error (a connection reset before it was taken) ends
        // only that connection.
        let Ok((conn, _peer)) = listener.accept().await else {
            continue;
        };
        let map = Arc::clone(&map);
        let opener = Arc::clone(&opener);
        tokio::spawn(async move {
            let served = bridge::serve(conn, &map, opener.as_ref()).await;
            info!(event = "helper.connection_ended", how = ?served);
        });
    }
}

async fn write_stdout(mut rx: mpsc::UnboundedReceiver<Outgoing>) {
    let mut stdout = tokio::io::stdout();
    while let Some(message) = rx.recv().await {
        let mut line = protocol::line(&message);
        line.push('\n');
        if stdout.write_all(line.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
            break;
        }
    }
}

struct State {
    base: tor::Base,
    client: Option<Arc<tor::Tor>>,
    map: Arc<Mutex<CredentialMap>>,
    slots: tor::Slots,
    out: mpsc::UnboundedSender<Outgoing>,
}

impl State {
    fn error(&self, kind: &'static str, text: &str) {
        warn!(event = "helper.error", kind);
        let _sent = self.out.send(Outgoing::Error {
            kind,
            text: text.to_owned(),
        });
    }

    async fn handle(&mut self, message: Incoming) {
        match message {
            Incoming::Configure {
                bridges,
                transports,
            } => {
                // Before arti gets them, so that no circuit through one is ever
                // told with its address.
                if !bridges.is_empty() {
                    self.slots.uses_bridges();
                }
                let config = match tor::config(&self.base, &bridges, &transports) {
                    Ok(config) => config,
                    Err(e) => return self.error("configure", &e.0),
                };
                match &self.client {
                    Some(client) => {
                        if client
                            .reconfigure(&config, Reconfigure::WarnOnFailures)
                            .is_err()
                        {
                            self.error("configure", "arti refused the new configuration");
                        }
                    }
                    None => match tor::create(config).await {
                        Ok(client) => {
                            info!(event = "helper.client_created");
                            self.start_bootstrap(&client);
                            self.client = Some(client);
                        }
                        Err(e) => {
                            self.error("create", &format!("arti could not start: {}", e.kind()));
                        }
                    },
                }
            }
            Incoming::AddClient {
                slot,
                user,
                pass,
                kind,
            } => self.add_client(
                slot,
                &SecretString::from(user),
                &SecretString::from(pass),
                kind,
            ),
            Incoming::RemoveClient { slot } => {
                let in_map = self.map.lock().unwrap().remove(slot);
                let had_client = self.slots.remove(slot);
                if !in_map && !had_client {
                    self.error("remove_client", "no such slot");
                }
            }
            Incoming::Circuits { ask, slot } => {
                let circuits = self.slots.circuits(slot);
                let _sent = self.out.send(Outgoing::Circuits { ask, circuits });
            }
            Incoming::Dormant { mode } => {
                if let Some(client) = &self.client {
                    client.set_dormant(match mode {
                        protocol::DormantMode::Soft => arti_client::DormantMode::Soft,
                        protocol::DormantMode::Normal => arti_client::DormantMode::Normal,
                    });
                }
            }
            Incoming::Shutdown => {}
        }
    }

    fn add_client(&mut self, slot: u64, user: &SecretString, pass: &SecretString, kind: Kind) {
        let Some(client) = &self.client else {
            return self.error("add_client", "add_client before configure");
        };
        let credential = Credential {
            username: user.expose_secret().as_bytes().to_vec(),
            password: pass.expose_secret().as_bytes().to_vec(),
            slot: Slot {
                id: slot,
                kind: match kind {
                    Kind::Account => SlotKind::Account,
                    Kind::Throwaway => SlotKind::Throwaway,
                    Kind::PerDestination => SlotKind::PerDestination,
                },
            },
        };
        let inserted = self.map.lock().unwrap().insert(credential);
        match inserted {
            Ok(()) => {
                self.slots.add(slot, client.isolated_client());
                info!(event = "helper.slot_added", kind = ?kind);
            }
            Err(e) => self.error(
                "add_client",
                match e {
                    MapError::UsernameLength => "username length",
                    MapError::PasswordLength => "password length",
                    MapError::DuplicateUsername => "duplicate username",
                    MapError::DuplicateSlot => "duplicate slot",
                },
            ),
        }
    }

    /// Forwards bootstrap events and starts the bootstrap.
    fn start_bootstrap(&self, client: &Arc<tor::Tor>) {
        let out = self.out.clone();
        let mut events = client.bootstrap_events();
        tokio::spawn(async move {
            let mut last = None;
            while let Some(status) = events.next().await {
                let ready = status.ready_for_traffic();
                let blocked = status.blocked().map(|b| b.to_string());
                // Only changes are reported: arti repeats unchanged statuses.
                let percent = percent(status.as_frac());
                let key = (percent, ready, blocked.clone());
                if last.as_ref() == Some(&key) {
                    continue;
                }
                last = Some(key);
                info!(event = "helper.bootstrap", percent, ready);
                if out
                    .send(Outgoing::Bootstrap {
                        frac: status.as_frac(),
                        ready,
                        blocked,
                        text: status.to_string(),
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let client = Arc::clone(client);
        let out = self.out.clone();
        tokio::spawn(async move {
            if let Err(e) = client.bootstrap().await {
                warn!(event = "helper.bootstrap_failed", kind = %e.kind());
                let _sent = out.send(Outgoing::Error {
                    kind: "bootstrap",
                    text: format!("bootstrap failed: {}", e.kind()),
                });
            }
        });
    }
}

/// A bootstrap fraction as a whole percentage, clamped to 0..=100.
fn percent(frac: f32) -> u8 {
    let scaled = (frac.clamp(0.0, 1.0) * 100.0).round();
    // Within 0..=100 after the clamp, so the conversion is exact.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100 first"
    )]
    let p = scaled as u8;
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `configure` with bridges has the first relay of every circuit told
    /// as the user's bridge from then on, even where arti refuses the lines
    /// (D1351).
    #[tokio::test]
    async fn bridges_are_noted_before_arti_gets_them() {
        let dir = std::env::temp_dir().join("kyubi-tor-bridges-test");
        let (out, mut told) = mpsc::unbounded_channel();
        let map = CredentialMap::new(&[]).expect("an empty map");
        let mut state = State {
            base: tor::Base {
                state_dir: dir.join("state"),
                cache_dir: dir.join("cache"),
                network: serde_json::Map::new(),
            },
            client: None,
            map: Arc::new(Mutex::new(map)),
            slots: tor::Slots::default(),
            out,
        };
        assert!(!state.slots.has_bridges());
        let message = Incoming::Configure {
            bridges: vec!["not a bridge line".to_owned()],
            transports: std::collections::BTreeMap::new(),
        };
        state.handle(message).await;
        assert!(state.slots.has_bridges());
        assert!(matches!(
            told.try_recv(),
            Ok(Outgoing::Error {
                kind: "configure",
                ..
            })
        ));
    }
}
