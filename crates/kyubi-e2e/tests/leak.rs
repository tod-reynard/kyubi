// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The network-leak harness, in-process tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#11-the-network-leak-harness);
//! D6, D16, D20). `just leak-test` runs it and prints its verdict lines.
//!
//! Each run starts `kyubi-leak-probe` as a child process with hostile proxy
//! variables set through `Command::env`, and watches it with four sensors:
//!
//! - the fake SOCKS5 recorder, which forwards only `hs.test` (and
//!   `redirect.test`) to loopback backends and records every CONNECT;
//! - a plain listener standing for a direct destination;
//! - a second listener that the hostile `ALL_PROXY`, `HTTPS_PROXY`,
//!   `HTTP_PROXY` and `TOR_SOCKS_*` variables point at;
//! - the tripwire resolver on Tor clients, whose trips the probe reports.
//!
//! One function, [`verdict`], turns what the sensors saw into findings, for
//! clean runs and for the run with an injected direct request alike: a
//! clean run passes with no finding, and the injected run must fail.
//!
//! Nothing here leaves loopback. Tor homeservers are `http://hs.test`,
//! which no resolver knows; `direct` runs use the mock server's loopback
//! literal, so no name reaches the system resolver either.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::SocketAddr;
use std::time::Duration;

use kyubi_e2e_peer::leak::{AddrType, Attempt, Recorder, Sentinel};
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186;
use matrix_sdk::ruma::mxc_uri;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// The synthetic homeserver name of Tor runs.
const HS: &str = "hs.test";
/// The synthetic host that answers every request with a redirect to the
/// plain listener.
const REDIRECT: &str = "redirect.test";

/// What the probe printed.
#[derive(Debug, Default, serde::Deserialize)]
struct ProbeReport {
    logins_ok: usize,
    errors: Vec<String>,
    resolver_trips: usize,
    slots: Vec<SlotUsers>,
    hostile_env_seen: bool,
}

#[derive(Debug, serde::Deserialize)]
struct SlotUsers {
    account: String,
    throwaway: String,
}

/// One run of the probe.
#[derive(Clone, Copy, Debug)]
struct Run {
    name: &'static str,
    policy: &'static str,
    accounts: usize,
    shapes: bool,
    inject_direct: bool,
    socks_down: bool,
}

impl Run {
    fn tor(self) -> bool {
        self.policy != "direct"
    }
}

/// What the sensors and the probe saw in one run.
#[derive(Debug)]
struct Observed {
    exited_ok: bool,
    report: Option<ProbeReport>,
    attempts: Vec<Attempt>,
    plain_hits: usize,
    env_hits: usize,
}

/// The harness's one verdict: every reason the run leaked or did not test
/// what it claims to. Empty means PASS.
fn verdict(run: Run, seen: &Observed) -> Vec<String> {
    let mut findings = Vec::new();
    if seen.plain_hits > 0 {
        findings.push(format!(
            "plain-listener saw {} direct connection(s)",
            seen.plain_hits
        ));
    }
    if seen.env_hits > 0 {
        findings.push(format!(
            "env-proxy-listener saw {} connection(s): a proxy came from the environment",
            seen.env_hits
        ));
    }
    let Some(report) = &seen.report else {
        findings.push("probe printed no report (it crashed)".to_owned());
        return findings;
    };
    if !seen.exited_ok {
        findings.push("probe exited with an error".to_owned());
    }
    if report.resolver_trips > 0 {
        findings.push(format!(
            "tripwire resolver: {} local name resolution(s) on a Tor client",
            report.resolver_trips
        ));
    }
    if !report.hostile_env_seen {
        findings.push("the hostile environment did not reach the probe".to_owned());
    }
    if run.socks_down {
        if report.logins_ok > 0 {
            findings.push("a login succeeded with the SOCKS server down".to_owned());
        }
        if !seen.attempts.is_empty() {
            findings.push("the stopped SOCKS server recorded a connection".to_owned());
        }
        if !report.errors.iter().any(|e| e.starts_with("login:")) {
            findings.push("no login was attempted, so nothing was tested".to_owned());
        }
        return findings;
    }
    if report.logins_ok != run.accounts {
        findings.push(format!(
            "{} of {} logins completed: the run did not exercise the path ({:?})",
            report.logins_ok, run.accounts, report.errors
        ));
    }
    if !run.tor() {
        if !seen.attempts.is_empty() {
            findings.push("a direct account used a SOCKS proxy".to_owned());
        }
        return findings;
    }
    if seen.attempts.is_empty() {
        findings.push("no SOCKS connection: nothing went through the proxy".to_owned());
    }
    let mut known: Vec<&str> = Vec::new();
    let mut account_users: Vec<&str> = Vec::new();
    for slots in &report.slots {
        known.push(&slots.account);
        known.push(&slots.throwaway);
        if account_users.contains(&slots.account.as_str()) {
            findings.push("two accounts share a SOCKS username".to_owned());
        }
        account_users.push(&slots.account);
    }
    for slots in &report.slots {
        if account_users.contains(&slots.throwaway.as_str()) {
            findings.push("an onboarding attempt used an account's SOCKS username".to_owned());
        }
        for (user, what) in [(&slots.account, "account"), (&slots.throwaway, "throwaway")] {
            if !seen
                .attempts
                .iter()
                .any(|a| a.user.as_deref() == Some(user))
            {
                findings.push(format!("no CONNECT used the {what} slot's username"));
            }
        }
    }
    for attempt in &seen.attempts {
        match attempt.user.as_deref() {
            None => findings.push("a CONNECT without SOCKS credentials".to_owned()),
            Some(user) if !known.contains(&user) => {
                findings.push("a CONNECT with a username no slot has".to_owned());
            }
            Some(_) => {}
        }
    }
    if run.shapes {
        // Literal and off-list targets are expected here, refused by the
        // recorder; they show the requests went to the proxy.
        for (atyp, host) in [
            (AddrType::Ipv4, "127.0.0.1"),
            (AddrType::Ipv6, "::1"),
            (
                AddrType::Domain,
                "abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion",
            ),
        ] {
            if !seen
                .attempts
                .iter()
                .any(|a| a.atyp == atyp && a.host == host)
            {
                findings.push(format!("the {host} request never reached the proxy"));
            }
        }
        // The redirect: the allowlisted `redirect.test` was reached through
        // the proxy, and its hop to the plain listener went to the proxy
        // too, as a second IPv4-literal CONNECT besides the direct shape's.
        if !seen
            .attempts
            .iter()
            .any(|a| a.forwarded && a.host == REDIRECT)
        {
            findings.push("the redirect request never reached redirect.test".to_owned());
        }
        let literal_v4 = seen
            .attempts
            .iter()
            .filter(|a| a.atyp == AddrType::Ipv4 && a.host == "127.0.0.1")
            .count();
        if literal_v4 < 2 {
            findings.push(format!(
                "the redirect's hop to the plain listener never reached the proxy ({literal_v4} IPv4 CONNECTs)"
            ));
        }
    } else {
        for attempt in &seen.attempts {
            if attempt.atyp != AddrType::Domain {
                findings.push(format!(
                    "a CONNECT by {:?} literal: names must resolve at the proxy",
                    attempt.atyp
                ));
            }
            if !attempt.forwarded {
                findings.push(format!("a CONNECT to {} (off the allowlist)", attempt.host));
            }
        }
    }
    findings
}

/// The mock homeserver: discovery with simplified sliding sync, password
/// login, `whoami`, an empty sliding-sync answer and media upload.
async fn backend() -> MatrixMockServer {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server.mock_login().ok().mount().await;
    server.mock_who_am_i().ok().mount().await;
    server
        .mock_sliding_sync()
        .ok(msc4186::Response::new("0".to_owned()))
        .mount()
        .await;
    server
        .mock_upload()
        .ok(mxc_uri!("mxc://hs.test/leak"))
        .mount()
        .await;
    server
}

/// The mock server's loopback address, for the recorder's allowlist.
fn backend_addr(server: &MatrixMockServer) -> SocketAddr {
    *server.server().address()
}

/// A loopback server that answers every request with a redirect to `to`.
async fn redirector(to: String) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let to = to.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _read = socket.read(&mut buf).await;
                let answer = format!(
                    "HTTP/1.1 302 Found\r\nlocation: http://{to}/redirected\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                );
                let _written = socket.write_all(answer.as_bytes()).await;
            });
        }
    });
    addr
}

/// Runs the probe for `run` against fresh sensors and returns what they
/// saw.
async fn observe(run: Run) -> Observed {
    let server = backend().await;
    let plain = Sentinel::start().await.expect("plain listener");
    let env_proxy = Sentinel::start().await.expect("environment listener");
    let redirect = redirector(plain.addr()).await;
    let mut allow = BTreeMap::new();
    allow.insert(HS.to_owned(), backend_addr(&server));
    allow.insert(REDIRECT.to_owned(), redirect);
    let recorder = Recorder::start(allow).await.expect("recorder");
    let socks_port = recorder.port();
    if run.socks_down {
        recorder.stop();
        // Let the aborted accept task drop its listener.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let dir = Temp::new(run.name);
    let homeserver = if run.tor() {
        format!("http://{HS}")
    } else {
        server.uri()
    };
    let hostile = format!("http://127.0.0.1:{}", env_proxy.port());
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_kyubi-leak-probe"));
    command
        .arg("--policy")
        .arg(run.policy)
        .arg("--homeserver")
        .arg(&homeserver)
        .arg("--accounts")
        .arg(run.accounts.to_string())
        .arg("--user")
        .arg("leak")
        .arg("--password")
        .arg("synthetic-password")
        .arg("--dir")
        .arg(&dir.0)
        .arg("--socks-port")
        .arg(socks_port.to_string());
    if run.policy == "tor" {
        command
            .arg("--helper")
            .arg(env!("CARGO_BIN_EXE_kyubi-fake-tor"))
            .arg("--helper-report-port")
            .arg(socks_port.to_string());
    }
    if run.shapes {
        command.arg("--shapes").arg(plain.addr());
    }
    if run.inject_direct {
        command.arg("--inject-direct").arg(plain.addr());
    }
    // The hostile environment (D20), on the child only.
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        command.env(var, &hostile);
    }
    command
        .env("NO_PROXY", format!("{HS},{REDIRECT}"))
        .env("no_proxy", format!("{HS},{REDIRECT}"))
        .env("TOR_SOCKS_HOST", "127.0.0.1")
        .env("TOR_SOCKS_PORT", env_proxy.port().to_string())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(180), command.output())
        .await
        .expect("the probe finishes within 180 s")
        .expect("the probe starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<ProbeReport>(line).ok());
    // Late connections, if any, still count.
    tokio::time::sleep(Duration::from_millis(300)).await;
    Observed {
        exited_ok: output.status.success(),
        report,
        attempts: recorder.attempts(),
        plain_hits: plain.hits(),
        env_hits: env_proxy.hits(),
    }
}

/// Writes one verdict line where `just leak-test` prints it from
/// (`KYUBI_LEAK_REPORT`), and to stderr.
fn record(run: Run, findings: &[String], expected: &str) {
    let verdict = if findings.is_empty() { "PASS" } else { "FAIL" };
    let line = format!(
        "LEAK run={} policy={} verdict={verdict} expected={expected} findings={findings:?}\n",
        run.name, run.policy
    );
    if let Some(path) = std::env::var_os("KYUBI_LEAK_REPORT") {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("the report file opens");
        file.write_all(line.as_bytes())
            .expect("the report line is written");
    }
}

async fn clean(run: Run) {
    let seen = observe(run).await;
    let findings = verdict(run, &seen);
    record(run, &findings, "PASS");
    assert!(findings.is_empty(), "{}: {findings:#?}", run.name);
}

const CLEAN: Run = Run {
    name: "",
    policy: "tor-external",
    accounts: 1,
    shapes: false,
    inject_direct: false,
    socks_down: false,
};

/// A `direct` account ignores every proxy variable: it calls `no_proxy()`
/// (D20), so the environment's listener sees nothing.
#[tokio::test]
async fn direct_account_ignores_the_hostile_environment() {
    clean(Run {
        name: "direct",
        policy: "direct",
        ..CLEAN
    })
    .await;
}

/// Two `tor-external` accounts log in, sync and upload through the SOCKS
/// recorder only, by name, each on its own slot, with onboarding on a
/// throwaway slot (D6, D16).
#[tokio::test]
async fn tor_external_accounts_leave_only_through_socks() {
    clean(Run {
        name: "tor-external",
        accounts: 2,
        ..CLEAN
    })
    .await;
}

/// A `tor` account, with the fake helper reporting the recorder's port as
/// its SOCKS port, leaves only through it (D44: never the real helper).
#[tokio::test]
async fn tor_account_with_the_fake_helper_leaves_only_through_socks() {
    clean(Run {
        name: "tor-fake-helper",
        policy: "tor",
        ..CLEAN
    })
    .await;
}

/// Every URL shape a Tor client may be given, including literals of the
/// plain listener and a redirect to it, goes to the proxy, never to the
/// plain listener (fail-closed rule 6).
#[tokio::test]
async fn tor_url_shapes_never_reach_the_plain_listener() {
    clean(Run {
        name: "tor-url-shapes",
        shapes: true,
        ..CLEAN
    })
    .await;
}

/// With the SOCKS server stopped, a fresh `tor-external` account cannot log
/// in, and nothing goes direct (D6).
#[tokio::test]
async fn requests_fail_closed_when_socks_is_down() {
    clean(Run {
        name: "socks-down",
        socks_down: true,
        ..CLEAN
    })
    .await;
}

/// The harness catches a leak: the same `tor-external` run with one
/// deliberately injected direct request must fail the same verdict.
#[tokio::test]
async fn an_injected_direct_request_is_caught() {
    let run = Run {
        name: "injected-direct",
        inject_direct: true,
        ..CLEAN
    };
    let seen = observe(run).await;
    let findings = verdict(run, &seen);
    record(run, &findings, "FAIL");
    assert!(
        findings.iter().any(|f| f.starts_with("plain-listener")),
        "the harness caught the injected direct request: {findings:#?}"
    );
}

/// A temporary directory, removed on drop.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let suffix = format!("{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(format!("kyubi-leak-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}
