// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The TLS `ClientHello` kyubi presents (testing-and-automation.md, layer 12;
//! D23), compared with a checked-in golden fingerprint.
//!
//! A loopback listener reads the first TLS record, parses the `ClientHello`
//! and closes; the handshake never completes, so no certificate is needed.
//! kyubi's real constructor, `kyubi_matrix::account::build_client`,
//! connects to it by host name, so SNI is sent as in production: to
//! `localhost` for `direct`, and to `tls.test` through the fake SOCKS
//! recorder for `tor-external`. The test computes JA4 and compares it, with
//! the parsed lists, against `tests/golden/client-hello.txt`. The
//! extension list is compared as a set, because rustls randomizes its
//! order; the client random, session ID and key-share bytes are left out.
//!
//! It also records how rustls orders extensions across connections of one
//! client and across clients (Q79).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_e2e_peer::leak::Recorder;
use kyubi_matrix::account::{AccountDirs, ClientSpec, KeyExchange, build_client, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use kyubi_net::SocksSlots;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

/// The parts of one `ClientHello` the golden file compares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Hello {
    legacy_version: u16,
    cipher_suites: Vec<u16>,
    compression: Vec<u8>,
    /// In wire order.
    extensions: Vec<u16>,
    sni: Option<String>,
    supported_versions: Vec<u16>,
    supported_groups: Vec<u16>,
    signature_algorithms: Vec<u16>,
    alpn: Vec<String>,
    key_share_groups: Vec<u16>,
    ec_point_formats: Vec<u8>,
    psk_modes: Vec<u8>,
}

/// A GREASE value (RFC 8701): `0x?a?a` with both bytes equal.
fn grease(v: u16) -> bool {
    v & 0x0f0f == 0x0a0a && v >> 8 == v & 0xff
}

/// A cursor over a byte slice that fails instead of reading past its end.
struct Cur<'a>(&'a [u8]);

impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        assert!(self.0.len() >= n, "the ClientHello is truncated");
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        head
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        let b = self.take(2);
        u16::from_be_bytes([b[0], b[1]])
    }
    fn u16s(mut self) -> Vec<u16> {
        let mut out = Vec::new();
        while !self.0.is_empty() {
            out.push(self.u16());
        }
        out
    }
}

/// Parses a handshake message holding a `ClientHello`.
fn parse(handshake: &[u8]) -> Hello {
    let mut c = Cur(handshake);
    assert_eq!(c.u8(), 1, "a ClientHello");
    let len = c.take(3);
    let len = usize::from(len[0]) << 16 | usize::from(len[1]) << 8 | usize::from(len[2]);
    let mut c = Cur(c.take(len));
    let mut hello = Hello {
        legacy_version: c.u16(),
        ..Hello::default()
    };
    let _random = c.take(32);
    let sid = usize::from(c.u8());
    let _session_id = c.take(sid);
    let suites = usize::from(c.u16());
    hello.cipher_suites = Cur(c.take(suites)).u16s();
    let comp = usize::from(c.u8());
    hello.compression = c.take(comp).to_vec();
    let ext_len = usize::from(c.u16());
    let mut exts = Cur(c.take(ext_len));
    while !exts.0.is_empty() {
        let ty = exts.u16();
        let len = usize::from(exts.u16());
        let mut body = Cur(exts.take(len));
        hello.extensions.push(ty);
        match ty {
            0x0000 => {
                let _list = body.u16();
                assert_eq!(body.u8(), 0, "a host name");
                let n = usize::from(body.u16());
                hello.sni = Some(String::from_utf8(body.take(n).to_vec()).expect("ASCII"));
            }
            0x000a => {
                let n = usize::from(body.u16());
                hello.supported_groups = Cur(body.take(n)).u16s();
            }
            0x000b => {
                let n = usize::from(body.u8());
                hello.ec_point_formats = body.take(n).to_vec();
            }
            0x000d => {
                let n = usize::from(body.u16());
                hello.signature_algorithms = Cur(body.take(n)).u16s();
            }
            0x0010 => {
                let n = usize::from(body.u16());
                let mut list = Cur(body.take(n));
                while !list.0.is_empty() {
                    let l = usize::from(list.u8());
                    hello
                        .alpn
                        .push(String::from_utf8(list.take(l).to_vec()).expect("ASCII"));
                }
            }
            0x002b => {
                let n = usize::from(body.u8());
                hello.supported_versions = Cur(body.take(n)).u16s();
            }
            0x002d => {
                let n = usize::from(body.u8());
                hello.psk_modes = body.take(n).to_vec();
            }
            0x0033 => {
                let n = usize::from(body.u16());
                let mut shares = Cur(body.take(n));
                while !shares.0.is_empty() {
                    hello.key_share_groups.push(shares.u16());
                    let l = usize::from(shares.u16());
                    let _key = shares.take(l);
                }
            }
            _ => {}
        }
    }
    hello
}

fn hex4(values: &[u16]) -> String {
    values
        .iter()
        .map(|v| format!("{v:04x}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn sha12(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::new();
    for byte in digest.iter().take(6) {
        write!(out, "{byte:02x}").expect("a String takes writes");
    }
    out
}

/// JA4 (`FoxIO`'s specification): `t`, the highest supported version, `d`
/// with SNI or `i` without, the cipher and extension counts, the first and
/// last characters of the first ALPN value; then the truncated SHA-256 of
/// the sorted cipher suites; then of the sorted extensions without SNI and
/// ALPN, `_`, and the signature algorithms in wire order. GREASE values are
/// left out everywhere.
fn ja4(h: &Hello) -> String {
    let versions: Vec<u16> = h
        .supported_versions
        .iter()
        .copied()
        .filter(|v| !grease(*v))
        .collect();
    let top = versions.iter().copied().max().unwrap_or(h.legacy_version);
    let version = match top {
        0x0304 => "13",
        0x0303 => "12",
        0x0302 => "11",
        0x0301 => "10",
        _ => "00",
    };
    let ciphers: Vec<u16> = h
        .cipher_suites
        .iter()
        .copied()
        .filter(|v| !grease(*v))
        .collect();
    let exts: Vec<u16> = h
        .extensions
        .iter()
        .copied()
        .filter(|v| !grease(*v))
        .collect();
    let alpn = h.alpn.first().map_or_else(
        || "00".to_owned(),
        |first| {
            let chars: Vec<char> = first.chars().collect();
            format!(
                "{}{}",
                chars.first().copied().unwrap_or('0'),
                chars.last().copied().unwrap_or('0')
            )
        },
    );
    let a = format!(
        "t{version}{}{:02}{:02}{alpn}",
        if h.sni.is_some() { "d" } else { "i" },
        ciphers.len().min(99),
        exts.len().min(99)
    );
    let mut sorted_ciphers = ciphers.clone();
    sorted_ciphers.sort_unstable();
    let b = sha12(&hex4(&sorted_ciphers));
    let mut sorted_exts: Vec<u16> = exts
        .into_iter()
        .filter(|e| *e != 0x0000 && *e != 0x0010)
        .collect();
    sorted_exts.sort_unstable();
    let sigs: Vec<u16> = h
        .signature_algorithms
        .iter()
        .copied()
        .filter(|v| !grease(*v))
        .collect();
    let c_input = if sigs.is_empty() {
        hex4(&sorted_exts)
    } else {
        format!("{}_{}", hex4(&sorted_exts), hex4(&sigs))
    };
    format!("{a}_{b}_{}", sha12(&c_input))
}

/// The golden text of a `ClientHello`: JA4 and the parsed lists, extensions
/// as a sorted set, SNI as present or absent (its name differs per run).
fn golden_text(h: &Hello) -> String {
    let mut exts = h.extensions.clone();
    exts.sort_unstable();
    let mut out = String::new();
    writeln!(out, "ja4: {}", ja4(h)).expect("a String takes writes");
    writeln!(out, "legacy_version: {:04x}", h.legacy_version).expect("a String takes writes");
    writeln!(out, "supported_versions: {}", hex4(&h.supported_versions))
        .expect("a String takes writes");
    writeln!(out, "cipher_suites: {}", hex4(&h.cipher_suites)).expect("a String takes writes");
    writeln!(out, "compression: {:02x?}", h.compression).expect("a String takes writes");
    writeln!(out, "extensions_sorted: {}", hex4(&exts)).expect("a String takes writes");
    writeln!(
        out,
        "sni: {}",
        if h.sni.is_some() { "sent" } else { "absent" }
    )
    .expect("a String takes writes");
    writeln!(out, "supported_groups: {}", hex4(&h.supported_groups))
        .expect("a String takes writes");
    writeln!(out, "key_share_groups: {}", hex4(&h.key_share_groups))
        .expect("a String takes writes");
    writeln!(
        out,
        "signature_algorithms: {}",
        hex4(&h.signature_algorithms)
    )
    .expect("a String takes writes");
    writeln!(out, "alpn: {}", h.alpn.join(",")).expect("a String takes writes");
    writeln!(out, "ec_point_formats: {:02x?}", h.ec_point_formats).expect("a String takes writes");
    writeln!(out, "psk_modes: {:02x?}", h.psk_modes).expect("a String takes writes");
    out
}

/// Reads the first TLS record of a connection (by its length header, over
/// as many reads as it takes), parses its `ClientHello`, and closes.
async fn read_hello(mut socket: TcpStream) -> Option<Hello> {
    let mut header = [0u8; 5];
    socket.read_exact(&mut header).await.ok()?;
    if header[0] != 0x16 {
        return None;
    }
    let len = usize::from(u16::from_be_bytes([header[3], header[4]]));
    let mut body = vec![0u8; len];
    socket.read_exact(&mut body).await.ok()?;
    Some(parse(&body))
}

/// A loopback listener on `127.0.0.1` and, when the port is free there,
/// `[::1]`, that records every `ClientHello` it reads.
async fn hello_listener() -> (u16, Arc<Mutex<Vec<Hello>>>) {
    let v4 = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = v4.local_addr().expect("address").port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut listeners = vec![v4];
    if let Ok(v6) = TcpListener::bind(("::1", port)).await {
        listeners.push(v6);
    }
    for listener in listeners {
        let record = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let record = Arc::clone(&record);
                tokio::spawn(async move {
                    if let Some(hello) = read_hello(socket).await {
                        record.lock().unwrap().push(hello);
                    }
                });
            }
        });
    }
    (port, seen)
}

/// A temporary directory, removed on drop.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let suffix = format!("{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(format!("kyubi-tls-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// Builds the account's client through `build_client` against
/// `homeserver`; the build fails once the listener closes, after the
/// `ClientHello` was read.
async fn connect(
    name: &str,
    homeserver: &str,
    network: &NetworkPolicy,
    key_exchange: KeyExchange,
    socks: Option<&SocksSlots>,
) {
    let temp = Temp::new(name);
    let acct = AcctId::new_random();
    let store = FileStore::new(&temp.0.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&temp.0.join("data"), &temp.0.join("cache"), acct);
    let harness: Vec<UrlParts> = vec![url_parts(homeserver, "harness").expect("URL")];
    let spec = ClientSpec {
        homeserver,
        network,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
        socks,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange,
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    let built = build_client(&spec).await;
    assert!(built.is_err(), "the listener never completes the handshake");
}

/// D23: a `direct` client's `ClientHello`, sent to `localhost` by name,
/// matches the golden fingerprint; and over six connections, from two
/// clients, the extension order changes (Q79: rustls draws the order seed
/// per handshake, `client/hs.rs` in 0.23.49).
#[tokio::test]
async fn direct_client_hello_matches_the_golden_fingerprint() {
    let (port, seen) = hello_listener().await;
    let homeserver = format!("https://localhost:{port}");
    for round in 0..3 {
        connect(
            &format!("direct-{round}"),
            &homeserver,
            &NetworkPolicy::Direct,
            KeyExchange::default(),
            None,
        )
        .await;
    }
    let hellos = seen.lock().unwrap().clone();
    assert!(hellos.len() >= 3, "a ClientHello per connection");
    let first = &hellos[0];
    assert_eq!(first.sni.as_deref(), Some("localhost"), "SNI by name");
    let golden = include_str!("golden/client-hello.txt").replace("\r\n", "\n");
    let direct = section(&golden, "direct");
    assert_eq!(golden_text(first), direct, "direct ClientHello");
    for hello in &hellos {
        assert_eq!(golden_text(hello), direct, "every direct ClientHello");
    }
    let orders: std::collections::BTreeSet<Vec<u16>> =
        hellos.iter().map(|h| h.extensions.clone()).collect();
    eprintln!(
        "Q79: {} distinct extension orders over {} ClientHellos",
        orders.len(),
        hellos.len()
    );
    assert!(
        orders.len() > 1,
        "the extension order changes between connections (Q79)"
    );
}

/// D23 and Q76: a `tor-external` client's `ClientHello`, reaching `tls.test`
/// through the fake SOCKS recorder, matches the golden fingerprint too:
/// the bundled-roots verifier changes nothing on the wire.
#[tokio::test]
async fn tor_external_client_hello_matches_the_golden_fingerprint() {
    let (port, seen) = hello_listener().await;
    let mut allow = BTreeMap::new();
    allow.insert(
        "tls.test".to_owned(),
        std::net::SocketAddr::from(([127, 0, 0, 1], port)),
    );
    let recorder = Recorder::start(allow).await.expect("recorder");
    let slots = SocksSlots::random().expect("randomness");
    let network = NetworkPolicy::TorExternal {
        external_socks: format!("socks5h://127.0.0.1:{}", recorder.port()),
    };
    connect(
        "tor-external",
        "https://tls.test",
        &network,
        KeyExchange::default(),
        Some(&slots),
    )
    .await;
    let hellos = seen.lock().unwrap().clone();
    assert!(!hellos.is_empty(), "the ClientHello came through the proxy");
    assert_eq!(hellos[0].sni.as_deref(), Some("tls.test"), "SNI by name");
    let golden = include_str!("golden/client-hello.txt").replace("\r\n", "\n");
    assert_eq!(
        golden_text(&hellos[0]),
        section(&golden, "tor-external"),
        "tor-external ClientHello"
    );
}

/// D720: a `proxy` client offers what a `direct` one does.
#[tokio::test]
async fn proxy_client_hello_matches_the_golden_fingerprint() {
    let (port, seen) = hello_listener().await;
    let mut allow = BTreeMap::new();
    allow.insert(
        "tls.test".to_owned(),
        std::net::SocketAddr::from(([127, 0, 0, 1], port)),
    );
    let recorder = Recorder::start(allow).await.expect("recorder");
    let network = NetworkPolicy::Proxy {
        url: format!("socks5h://127.0.0.1:{}", recorder.port()),
    };
    connect(
        "proxy",
        "https://tls.test",
        &network,
        KeyExchange::default(),
        None,
    )
    .await;
    let hellos = seen.lock().unwrap().clone();
    assert!(!hellos.is_empty(), "the ClientHello came through the proxy");
    let golden = include_str!("golden/client-hello.txt").replace("\r\n", "\n");
    assert_eq!(
        golden_text(&hellos[0]),
        section(&golden, "proxy"),
        "proxy ClientHello"
    );
}

/// D720: with `network.connections.key_exchange` at `classical`, the `ClientHello` is the
/// default's without the hybrid group and its long key share.
#[tokio::test]
async fn classical_client_hello_matches_the_golden_fingerprint() {
    let (port, seen) = hello_listener().await;
    connect(
        "classical",
        &format!("https://localhost:{port}"),
        &NetworkPolicy::Direct,
        KeyExchange::Classical,
        None,
    )
    .await;
    let hellos = seen.lock().unwrap().clone();
    assert!(!hellos.is_empty(), "a ClientHello");
    let golden = include_str!("golden/client-hello.txt").replace("\r\n", "\n");
    assert_eq!(
        golden_text(&hellos[0]),
        section(&golden, "classical"),
        "classical ClientHello"
    );
}

/// The lines under `[name]` in the golden file, up to the next section.
fn section(golden: &str, name: &str) -> String {
    let header = format!("[{name}]");
    let mut out = String::new();
    let mut inside = false;
    for line in golden.lines() {
        if line.starts_with('[') {
            inside = line == header;
            continue;
        }
        if inside && !line.is_empty() {
            out.push_str(line);
            out.push('\n');
        }
    }
    assert!(!out.is_empty(), "the golden file has a [{name}] section");
    out
}
