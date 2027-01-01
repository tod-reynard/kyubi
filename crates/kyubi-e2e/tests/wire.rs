// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What kyubi presents on the wire (testing-and-automation.md, layer 12;
//! D23), in process, so `just test` runs it on every platform:
//!
//! - the User-Agent `kyubi-net` pins equals the literal in the matrix-sdk
//!   source that `cargo metadata` resolves, and equals what a plain
//!   matrix-sdk client sends to the same `MatrixMockServer`;
//! - against a raw loopback TCP listener, kyubi's discovery GET,
//!   password-login POST and media upload carry exactly the headers, in
//!   the same order and
//!   with the same values, as a plain matrix-sdk client's (the scripted
//!   peer's), and match the checked-in golden file;
//! - the login body carries no `initial_device_display_name`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, login_password, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use kyubi_net::SDK_DEFAULT_USER_AGENT;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The workspace root, for `cargo metadata`.
const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// A temporary directory, removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let suffix = format!("{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(format!("kyubi-wire-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// One kyubi account's directories, key and harness list.
struct Account {
    temp: Temp,
    dirs: AccountDirs,
    key: StoreKey,
    homeserver: String,
    harness: Vec<UrlParts>,
}

impl Account {
    fn new(name: &str, homeserver: &str) -> Self {
        let temp = Temp::new(name);
        let acct = AcctId::new_random();
        let store = FileStore::new(&temp.0.join("secrets")).expect("fixture store");
        let key = StoreKey::create(&store, acct).expect("store key");
        Self {
            dirs: AccountDirs::new(&temp.0.join("data"), &temp.0.join("cache"), acct),
            temp,
            key,
            homeserver: homeserver.to_owned(),
            harness: vec![url_parts(homeserver, "harness").expect("harness URL")],
        }
    }

    fn spec(&self) -> ClientSpec<'_> {
        ClientSpec {
            homeserver: &self.homeserver,
            network: &NetworkPolicy::Direct,
            stage: Stage::Account,
            env: Environment::Plain,
            harness: &self.harness,
            dirs: &self.dirs,
            store_key: &self.key,
            socks: None,
            tor: None,
            ipv4_only: false,
            require_tor: false,
            detect_environment: true,
            key_exchange: kyubi_matrix::account::KeyExchange::default(),
            backup_download: kyubi_matrix::account::BackupDownload::Once,
            receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
            send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
            threading: kyubi_matrix::account::Threading::Off,
            versions: kyubi_matrix::account::Versions::Discover,
        }
    }
}

/// The source of matrix-sdk's own HTTP client, from the package that
/// `cargo metadata` resolves for this workspace. Not `--offline`: metadata
/// wants every locked package, the other platforms' too, and a fresh CI
/// runner has fetched only its own.
fn sdk_http_client_source() -> String {
    let cargo = option_env!("CARGO").unwrap_or("cargo");
    let output = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--manifest-path",
        ])
        .arg(Path::new(WORKSPACE).join("Cargo.toml"))
        .output()
        .expect("cargo metadata runs");
    assert!(
        output.status.success(),
        "cargo metadata succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    let packages = metadata["packages"].as_array().expect("a package list");
    let sdk: Vec<&serde_json::Value> = packages
        .iter()
        .filter(|p| p["name"] == "matrix-sdk")
        .collect();
    assert_eq!(sdk.len(), 1, "one matrix-sdk in the graph");
    assert_eq!(sdk[0]["version"], "0.21.0", "the pinned matrix-sdk");
    let manifest = PathBuf::from(sdk[0]["manifest_path"].as_str().expect("a manifest path"));
    std::fs::read_to_string(
        manifest
            .parent()
            .expect("the package directory")
            .join("src/http_client/native.rs"),
    )
    .expect("the SDK's HTTP client source")
}

/// The literal `HttpSettings::make_client` falls back to.
fn sdk_user_agent_literal() -> String {
    let source = sdk_http_client_source();
    let lines: Vec<&str> = source
        .lines()
        .filter(|line| line.contains("let user_agent ="))
        .collect();
    assert_eq!(lines.len(), 1, "one place builds the default User-Agent");
    lines[0]
        .split('"')
        .nth(1)
        .expect("a string literal on the line")
        .to_owned()
}

/// D23: the pinned value is the SDK's own literal, and the literal appears
/// once, so a refactor of the SDK fails here instead of passing vacuously.
#[test]
fn pinned_user_agent_equals_the_sdk_source_literal() {
    assert_eq!(sdk_user_agent_literal(), SDK_DEFAULT_USER_AGENT);
}

/// D1170: the pings go out when the SDK's own do, by its constant and the
/// three options it sets. Kyubi waits longer than the SDK for the answer. A
/// bump that changes either fails here.
#[test]
fn pinned_pings_equal_the_sdk_source_constants() {
    let source = sdk_http_client_source();
    for (name, pinned) in [
        ("INTERVAL", kyubi_net::pings::EVERY),
        ("TIMEOUT", Duration::from_secs(5)),
    ] {
        let constant = format!(
            "const HTTP2_KEEP_ALIVE_{name}: Duration = Duration::from_secs({});",
            pinned.as_secs()
        );
        assert_eq!(source.matches(&constant).count(), 1, "{constant}");
    }
    let options = source
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with(".http2_"));
    assert_eq!(
        options.collect::<Vec<_>>(),
        [
            ".http2_keep_alive_interval(HTTP2_KEEP_ALIVE_INTERVAL)",
            ".http2_keep_alive_timeout(HTTP2_KEEP_ALIVE_TIMEOUT)",
            ".http2_keep_alive_while_idle(true);",
        ]
    );
}

/// D23: kyubi's client and a plain matrix-sdk client send byte-identical
/// User-Agents to the same `MatrixMockServer`.
#[tokio::test]
async fn kyubi_and_a_plain_sdk_client_send_the_same_user_agent() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let account = Account::new("ua", &server.uri());
    build_client(&account.spec())
        .await
        .expect("kyubi's client builds");
    let kyubi: Vec<Vec<u8>> = agents(&server).await;
    server.server().reset().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    Peer::build_client(&server.uri(), None)
        .await
        .expect("the plain client builds");
    let plain: Vec<Vec<u8>> = agents(&server).await;
    assert!(!kyubi.is_empty() && !plain.is_empty(), "both made requests");
    for agent in kyubi.iter().chain(&plain) {
        assert_eq!(agent.as_slice(), plain[0].as_slice(), "byte-identical");
    }
    assert_eq!(plain[0].as_slice(), SDK_DEFAULT_USER_AGENT.as_bytes());
    drop(account.temp);
}

async fn agents(server: &MatrixMockServer) -> Vec<Vec<u8>> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| {
            r.headers
                .get("user-agent")
                .map_or_else(Vec::new, |v| v.as_bytes().to_vec())
        })
        .collect()
}

/// One request as the raw listener read it.
#[derive(Clone, Debug)]
struct Captured {
    method: String,
    path: String,
    /// Header lines in wire order, names lower-cased by the client;
    /// `host` and `content-length` left out, `authorization` reduced to
    /// its scheme.
    headers: Vec<String>,
    body: Vec<u8>,
}

/// A loopback HTTP/1.1 server that records every request and answers
/// `/versions` (advertising simplified sliding sync) and `/login`.
async fn raw_server() -> (String, Arc<Mutex<Vec<Captured>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(serve(socket, Arc::clone(&record)));
        }
    });
    (format!("http://{addr}"), seen)
}

async fn serve(mut socket: TcpStream, record: Arc<Mutex<Vec<Captured>>>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            match socket.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    continue;
                }
            }
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_string();
        let mut lines = head.lines();
        let mut request_line = lines.next().unwrap_or_default().split(' ');
        let method = request_line.next().unwrap_or_default().to_owned();
        let path = request_line.next().unwrap_or_default().to_owned();
        let mut length = 0usize;
        let mut headers = Vec::new();
        for line in lines {
            let lower = line.to_ascii_lowercase();
            if let Some(value) = lower.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
                continue;
            }
            if lower.starts_with("host:") {
                continue;
            }
            if lower.starts_with("authorization:") {
                let scheme = line.split_once(':').map_or_else(String::new, |(_, v)| {
                    v.trim().split(' ').next().unwrap_or_default().to_owned()
                });
                headers.push(format!("authorization: {scheme} <token>"));
                continue;
            }
            headers.push(line.to_owned());
        }
        while buf.len() < end + 4 + length {
            match socket.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let body = buf[end + 4..end + 4 + length].to_vec();
        buf.drain(..end + 4 + length);
        let route = path.split('?').next().unwrap_or_default();
        let (status, answer) = match (method.as_str(), route) {
            ("GET", "/_matrix/client/versions") => (
                "200 OK",
                r#"{"versions":["v1.11"],"unstable_features":{"org.matrix.simplified_msc3575":true}}"#,
            ),
            ("POST", "/_matrix/client/v3/login") => (
                "200 OK",
                r#"{"user_id":"@wire:hs.test","access_token":"wire-token","device_id":"WIREDEVICE"}"#,
            ),
            ("GET", "/_matrix/client/v1/media/config") => {
                ("200 OK", r#"{"m.upload.size":52428800}"#)
            }
            ("POST", "/_matrix/media/v3/upload") => {
                ("200 OK", r#"{"content_uri":"mxc://hs.test/wire"}"#)
            }
            _ => (
                "404 Not Found",
                r#"{"errcode":"M_UNRECOGNIZED","error":"not here"}"#,
            ),
        };
        record.lock().unwrap().push(Captured {
            method,
            path,
            headers,
            body,
        });
        let response = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{answer}",
            answer.len()
        );
        if socket.write_all(response.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// The first request of each (method, path), in the order first seen.
fn first_of_each(seen: &[Captured]) -> BTreeMap<String, Captured> {
    let mut out = BTreeMap::new();
    for request in seen {
        out.entry(format!("{} {}", request.method, request.path))
            .or_insert_with(|| request.clone());
    }
    out
}

/// D23: kyubi's discovery GET, login POST and media upload carry the same
/// header set as a
/// plain matrix-sdk client's, in the same order, and the golden file pins
/// it; neither login body names a device.
#[expect(
    clippy::disallowed_methods,
    reason = "compares the upload request's headers with a plain client's, for eight bytes it made (dev-only)"
)]
#[tokio::test]
async fn login_requests_match_a_plain_sdk_client_and_the_golden_headers() {
    let (kyubi_url, kyubi_seen) = raw_server().await;
    let account = Account::new("login", &kyubi_url);
    let (client, _session) =
        login_password(&account.spec(), "wire", "synthetic-password", &|_host| {})
            .await
            .expect("kyubi logs in against the raw server");
    let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    client
        .media()
        .upload(
            &"image/png".parse().expect("a MIME type"),
            png.clone(),
            None,
        )
        .await
        .expect("kyubi uploads to the raw server");
    let (plain_url, plain_seen) = raw_server().await;
    let peer = Peer::login(&plain_url, "wire", "synthetic-password", None)
        .await
        .expect("the plain client logs in against the raw server");
    peer.client()
        .media()
        .upload(&"image/png".parse().expect("a MIME type"), png, None)
        .await
        .expect("the plain client uploads to the raw server");

    let kyubi = first_of_each(&kyubi_seen.lock().unwrap());
    let plain = first_of_each(&plain_seen.lock().unwrap());
    let compared = [
        "GET /_matrix/client/versions",
        "POST /_matrix/client/v3/login",
        "POST /_matrix/media/v3/upload",
    ];
    let mut golden = String::new();
    for name in compared {
        let k = kyubi
            .get(name)
            .unwrap_or_else(|| panic!("kyubi sent {name}"));
        let p = plain
            .get(name)
            .unwrap_or_else(|| panic!("the plain client sent {name}"));
        assert_eq!(
            k.headers, p.headers,
            "{name}: the same headers, order and values"
        );
        for banned in ["accept-language", "cookie", "referer"] {
            assert!(
                !k.headers
                    .iter()
                    .any(|h| h.to_ascii_lowercase().starts_with(banned)),
                "{name} carries no {banned}"
            );
        }
        golden.push_str(name);
        golden.push('\n');
        for header in &k.headers {
            golden.push_str(header);
            golden.push('\n');
        }
        golden.push('\n');
    }
    assert_eq!(
        golden,
        include_str!("golden/login-headers.txt").replace("\r\n", "\n")
    );

    for (who, seen) in [("kyubi", &kyubi), ("the plain client", &plain)] {
        let login = &seen["POST /_matrix/client/v3/login"];
        let body: serde_json::Value =
            serde_json::from_slice(&login.body).expect("the login body is JSON");
        assert!(
            body.get("initial_device_display_name").is_none(),
            "{who}'s login body has no initial_device_display_name: absent, not null or empty"
        );
    }
    // Nothing kyubi sent names it (D23), headers, paths or bodies.
    for request in kyubi_seen.lock().unwrap().iter() {
        let text = format!(
            "{} {} {} {}",
            request.method,
            request.path,
            request.headers.join("\n"),
            String::from_utf8_lossy(&request.body)
        );
        assert!(
            !text.to_ascii_lowercase().contains("kyubi"),
            "no request names kyubi"
        );
    }
}
