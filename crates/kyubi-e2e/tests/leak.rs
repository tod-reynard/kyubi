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
//! The OS-level tier (`just leak-test --os`, `e2e/harness/leak-os.sh`)
//! runs the same tests with `KYUBI_LEAK_OS=1` and adds a fifth sensor that
//! watches the probe's whole process, not only reqwest: on Linux the probe
//! runs under `strace`, inside a network namespace whose only route leads
//! to a captured dummy interface; on Windows the Filtering Platform's
//! connection events (5156, 5157) for the probe's process are read back.
//! Every connection it records must go to the one loopback address the run
//! allows: the SOCKS recorder for Tor runs, the mock server for `direct`.
//! Two canaries, ignored outside that tier, show the sensor catches a
//! connection to a non-loopback address and a system name lookup.
//!
//! One function, [`verdict`], turns what the sensors saw into findings, for
//! clean runs and for the runs with an injected defect alike: a clean run
//! passes with no finding, and an injected run must fail.
//!
//! Nothing here leaves loopback. Tor homeservers are `http://hs.test`,
//! which no resolver knows; `direct` runs use the mock server's loopback
//! literal, so no name reaches the system resolver either. The canaries
//! reach for a TEST-NET address and a `.invalid` name, and run only where
//! the namespace or a block rule keeps them on the machine.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};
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
/// The external canary's destination: TEST-NET-1 (RFC 5737), which routes
/// nowhere. Inside the namespace it leaves by the captured dummy interface;
/// on Windows the tier's block rule stops it.
const CANARY_EXTERNAL: &str = "192.0.2.10:80";
/// The DNS canary's name: `.invalid` (RFC 6761) never resolves, and
/// resolvers that know it answer without asking upstream.
#[cfg(target_os = "linux")]
const CANARY_LOOKUP: &str = "kyubi-leak-canary.invalid";

/// What the probe printed.
#[derive(Debug, Default, serde::Deserialize)]
struct ProbeReport {
    logins_ok: usize,
    errors: Vec<String>,
    resolver_trips: usize,
    slots: Vec<SlotUsers>,
    hostile_env_seen: bool,
    #[serde(default)]
    downgrades_refused: usize,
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
    /// A `direct` login to an `https` front that redirects every request
    /// to the plain listener over `http`.
    downgrade: bool,
    /// An OS-level tier canary.
    canary: Option<Canary>,
}

impl Run {
    fn tor(self) -> bool {
        self.policy != "direct"
    }
}

/// A defect only the OS-level sensors can see.
#[derive(Clone, Copy, Debug)]
enum Canary {
    /// A direct connection to [`CANARY_EXTERNAL`].
    External,
    /// A system lookup of [`CANARY_LOOKUP`]; Linux only (see
    /// `canary_system_lookup_is_caught`).
    #[cfg(target_os = "linux")]
    Lookup,
}

/// Where one connection the OS-level sensor recorded went.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OsDest {
    Inet(SocketAddr),
    /// An `AF_UNIX` path; an abstract name starts with `@`.
    Unix(String),
}

/// What the sensors and the probe saw in one run.
#[derive(Debug)]
struct Observed {
    exited_ok: bool,
    report: Option<ProbeReport>,
    attempts: Vec<Attempt>,
    plain_hits: usize,
    env_hits: usize,
    /// The OS-level sensor's record, in that tier only.
    os: Option<Vec<OsDest>>,
    /// The loopback addresses the run may connect to.
    allowed: Vec<SocketAddr>,
    /// Requests the `https` front answered with its redirect.
    front_served: usize,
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
    if let Some(os) = &seen.os {
        findings.extend(os_findings(os, &seen.allowed));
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
    if run.downgrade {
        if report.logins_ok > 0 {
            findings.push("a login completed through a redirect to plain http".to_owned());
        }
        if seen.front_served == 0 {
            findings.push("the https front answered no request, so nothing was tested".to_owned());
        }
        if report.downgrades_refused == 0 {
            findings.push(format!(
                "no login failed on a refused https-to-http hop ({:?})",
                report.errors
            ));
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

/// The OS-level sensor's findings: every connection must go to an address
/// the run allows, and the sensor must have seen at least one, or it
/// measured nothing.
fn os_findings(seen: &[OsDest], allowed: &[SocketAddr]) -> Vec<String> {
    let mut findings = Vec::new();
    if seen.is_empty() {
        findings.push("os: the sensor recorded no connection, so it measured nothing".to_owned());
    }
    for dest in seen {
        match dest {
            OsDest::Inet(addr) if allowed.contains(addr) => {}
            OsDest::Inet(addr) if addr.ip().is_loopback() => findings.push(format!(
                "os: a connection to loopback port {} that the run does not allow",
                addr.port()
            )),
            OsDest::Inet(addr) => findings.push(format!(
                "os: a connection to a non-loopback address, port {}",
                addr.port()
            )),
            OsDest::Unix(path) => findings.push(format!(
                "os: an AF_UNIX connection to {path}, which no run allows"
            )),
        }
    }
    findings.sort();
    findings.dedup();
    findings
}

/// The destinations of the `connect`, `sendto`, `sendmsg` and `sendmmsg`
/// calls in `strace -f -s 256` output. `AF_UNSPEC` (a datagram socket's
/// disconnect) and `AF_NETLINK` (the kernel) are not connections.
fn parse_strace(text: &str) -> Vec<OsDest> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.contains("resumed>")
            || !["connect(", "sendto(", "sendmsg(", "sendmmsg("]
                .iter()
                .any(|call| line.contains(call))
        {
            continue;
        }
        if line.contains("sa_family=AF_INET6") {
            let port = between(line, "sin6_port=htons(", ")").and_then(|p| p.parse::<u16>().ok());
            let ip = between(line, "inet_pton(AF_INET6, \"", "\"")
                .and_then(|ip| ip.parse::<IpAddr>().ok());
            if let (Some(ip), Some(port)) = (ip, port) {
                out.push(OsDest::Inet(SocketAddr::new(ip, port)));
            }
        } else if line.contains("sa_family=AF_INET,") {
            let port = between(line, "sin_port=htons(", ")").and_then(|p| p.parse::<u16>().ok());
            let ip = between(line, "inet_addr(\"", "\"").and_then(|ip| ip.parse::<IpAddr>().ok());
            if let (Some(ip), Some(port)) = (ip, port) {
                out.push(OsDest::Inet(SocketAddr::new(ip, port)));
            }
        } else if line.contains("sa_family=AF_UNIX") {
            let path = between(line, "sun_path=\"", "\"")
                .map(str::to_owned)
                .or_else(|| between(line, "sun_path=@\"", "\"").map(|p| format!("@{p}")));
            if let Some(path) = path {
                out.push(OsDest::Unix(path));
            }
        }
    }
    out
}

/// The outbound connections in `wevtutil qe Security /f:xml` output of
/// Filtering Platform events 5156 (permitted) and 5157 (blocked).
fn parse_wfp(xml: &str) -> Vec<OsDest> {
    let data = |event: &str, name: &str| {
        between(event, &format!("Name='{name}'>"), "<")
            .or_else(|| between(event, &format!("Name=\"{name}\">"), "<"))
            .map(str::to_owned)
    };
    let mut out = Vec::new();
    for event in xml.split("<Event ").skip(1) {
        // %%14593 is "Outbound"; the inbound half of a loopback connection
        // belongs to the listening process.
        if !data(event, "Direction").is_some_and(|d| d.contains("14593")) {
            continue;
        }
        let ip = data(event, "DestAddress").and_then(|ip| ip.parse::<IpAddr>().ok());
        let port = data(event, "DestPort").and_then(|p| p.parse::<u16>().ok());
        if let (Some(ip), Some(port)) = (ip, port) {
            out.push(OsDest::Inet(SocketAddr::new(ip, port)));
        }
    }
    out
}

/// The text between the first `start` in `text` and the next `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = text.get(text.find(start)? + start.len()..)?;
    rest.get(..rest.find(end)?)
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

/// A loopback `https` server that answers every request with a redirect to
/// `http://<to>/downgraded`: `scripts/leak-tls-front.py`, which makes a
/// throwaway CA and certificate for `127.0.0.1` with `openssl` in `dir`.
/// Linux only: the probe's `direct` client trusts the CA through the
/// platform verifier, which reads `SSL_CERT_FILE` there.
#[cfg(target_os = "linux")]
struct TlsFront {
    port: u16,
    ca: std::path::PathBuf,
    served: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    _child: tokio::process::Child,
}

#[cfg(target_os = "linux")]
impl TlsFront {
    async fn start(dir: &std::path::Path, to: &str) -> Self {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::AsyncBufReadExt;

        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/leak-tls-front.py");
        std::fs::create_dir_all(dir).expect("the front's directory");
        let mut child = tokio::process::Command::new("python3")
            .arg(script)
            .arg("--dir")
            .arg(dir)
            .arg("--to")
            .arg(to)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("python3 starts the https front");
        let stdout = child.stdout.take().expect("the front's stdout");
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        let port = loop {
            let line = tokio::time::timeout(Duration::from_secs(30), lines.next_line())
                .await
                .expect("the front listens within 30 s")
                .expect("the front's stdout reads")
                .expect("the front prints its port");
            if let Some(port) = line.strip_prefix("LISTENING ") {
                break port.trim().parse().expect("a port");
            }
        };
        let served = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&served);
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                if line.starts_with("SERVED") {
                    count.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        Self {
            port,
            ca: dir.join("ca.pem"),
            served,
            _child: child,
        }
    }

    fn addr(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.port))
    }

    fn served(&self) -> usize {
        self.served.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Whether this run is part of the OS-level tier (`KYUBI_LEAK_OS=1`), which
/// adds the OS sensor around the probe.
fn os_tier() -> bool {
    std::env::var_os("KYUBI_LEAK_OS").is_some_and(|v| v == "1")
}

/// Where the OS-level sensor's record of `run` goes: where the tier
/// collects it (`KYUBI_LEAK_OS_DIR`), or the run's own directory.
fn os_log(run: Run, dir: &Temp) -> std::path::PathBuf {
    let base = std::env::var_os("KYUBI_LEAK_OS_DIR")
        .map_or_else(|| dir.0.clone(), std::path::PathBuf::from);
    let _made = std::fs::create_dir_all(&base);
    base.join(format!("{}.os.txt", run.name))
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
    #[cfg(target_os = "linux")]
    let front = if run.downgrade {
        Some(TlsFront::start(&dir.0.join("tls"), &plain.addr()).await)
    } else {
        None
    };
    #[cfg(not(target_os = "linux"))]
    assert!(
        !run.downgrade,
        "the downgrade run needs Linux's platform verifier"
    );
    #[cfg(target_os = "linux")]
    let front_addr = front.as_ref().map(TlsFront::addr);
    #[cfg(not(target_os = "linux"))]
    let front_addr: Option<SocketAddr> = None;
    // The one loopback address the probe may connect to.
    let allowed = vec![match front_addr {
        Some(addr) => addr,
        None if run.tor() => SocketAddr::from(([127, 0, 0, 1], socks_port)),
        None => backend_addr(&server),
    }];
    let homeserver = match front_addr {
        Some(addr) => format!("https://{addr}"),
        None if run.tor() => format!("http://{HS}"),
        None => server.uri(),
    };
    let hostile = format!("http://127.0.0.1:{}", env_proxy.port());
    let probe = env!("CARGO_BIN_EXE_kyubi-leak-probe");
    let os_log = os_tier().then(|| os_log(run, &dir));
    let mut command = match &os_log {
        #[cfg(target_os = "linux")]
        Some(log) => {
            let mut strace = tokio::process::Command::new(
                std::env::var_os("KYUBI_LEAK_STRACE").unwrap_or_else(|| "strace".into()),
            );
            strace
                .args(["-f", "-qq", "-s", "256", "-e", "signal=none"])
                .args(["-e", "trace=connect,sendto,sendmsg,sendmmsg", "-o"])
                .arg(log)
                .arg("--")
                .arg(probe);
            strace
        }
        _ => tokio::process::Command::new(probe),
    };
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
    match run.canary {
        Some(Canary::External) => {
            command.arg("--inject-external").arg(CANARY_EXTERNAL);
        }
        #[cfg(target_os = "linux")]
        Some(Canary::Lookup) => {
            command.arg("--inject-lookup").arg(CANARY_LOOKUP);
        }
        None => {}
    }
    #[cfg(target_os = "linux")]
    if let Some(front) = &front {
        // The front's throwaway CA, for the platform verifier alone.
        command.env("SSL_CERT_FILE", &front.ca);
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
    command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = command.spawn().expect("the probe starts");
    let pid = child.id();
    let output = tokio::time::timeout(Duration::from_secs(180), child.wait_with_output())
        .await
        .expect("the probe finishes within 180 s")
        .expect("the probe's output reads");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<ProbeReport>(line).ok());
    // Late connections, if any, still count.
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The audit records are written a moment after the connection.
    #[cfg(windows)]
    if os_log.is_some() {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    let os = os_log.map(|log| os_record(&log, pid));
    #[cfg(target_os = "linux")]
    let front_served = front.as_ref().map_or(0, TlsFront::served);
    #[cfg(not(target_os = "linux"))]
    let front_served = 0;
    Observed {
        exited_ok: output.status.success(),
        report,
        attempts: recorder.attempts(),
        plain_hits: plain.hits(),
        env_hits: env_proxy.hits(),
        os,
        allowed,
        front_served,
    }
}

/// What the OS-level sensor recorded for the probe: on Linux, the `strace`
/// log at `log`.
#[cfg(target_os = "linux")]
fn os_record(log: &std::path::Path, _pid: Option<u32>) -> Vec<OsDest> {
    std::fs::read_to_string(log).map_or_else(|_| Vec::new(), |text| parse_strace(&text))
}

/// What the OS-level sensor recorded for the probe: on Windows, the
/// Filtering Platform's connection events for its process, which the tier
/// turned on (`e2e/harness/leak-os-windows.ps1`), also written to `log`.
#[cfg(windows)]
fn os_record(log: &std::path::Path, pid: Option<u32>) -> Vec<OsDest> {
    let Some(pid) = pid else {
        return Vec::new();
    };
    let query = format!(
        "/q:*[System[(EventID=5156 or EventID=5157)] and EventData[Data[@Name='ProcessID']='{pid}']]"
    );
    let Ok(output) = std::process::Command::new("wevtutil")
        .args(["qe", "Security", &query, "/f:xml"])
        .output()
    else {
        return Vec::new();
    };
    let xml = String::from_utf8_lossy(&output.stdout);
    let _kept = std::fs::write(log, xml.as_bytes());
    parse_wfp(&xml)
}

/// No OS-level sensor on other systems: it records nothing, which the
/// verdict reports.
#[cfg(not(any(target_os = "linux", windows)))]
fn os_record(_log: &std::path::Path, _pid: Option<u32>) -> Vec<OsDest> {
    Vec::new()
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
    downgrade: false,
    canary: None,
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

/// A `direct` login to an `https` homeserver that redirects to plain `http`
/// fails on the core's hop rule (EG-16) under the hostile environment, and
/// nothing reaches the plain listener or the environment's proxy. Linux
/// only: the front's throwaway CA reaches the client through the platform
/// verifier's `SSL_CERT_FILE`, which Windows's verifier does not read; a Tor
/// client verifies against the bundled roots alone, so no Tor run can
/// complete the handshake.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_https_to_http_redirect_is_refused_under_the_hostile_environment() {
    clean(Run {
        name: "https-downgrade",
        policy: "direct",
        downgrade: true,
        ..CLEAN
    })
    .await;
}

/// Runs one OS-level canary, which must fail the verdict on what the OS
/// sensor saw.
async fn canary(run: Run) {
    assert!(
        os_tier(),
        "a canary runs only in the OS-level tier (KYUBI_LEAK_OS=1), inside its namespace or behind its block rule"
    );
    let seen = observe(run).await;
    let findings = verdict(run, &seen);
    record(run, &findings, "FAIL");
    assert!(
        findings.iter().any(|f| f.starts_with("os:")),
        "the OS sensor caught the canary: {findings:#?}"
    );
}

/// The OS-level tier catches a direct connection to a non-loopback
/// address that no in-process sensor sees.
#[tokio::test]
#[ignore = "the OS-level tier's canary: e2e/harness/leak-os.sh runs it inside its namespace"]
async fn canary_external_connection_is_caught() {
    canary(Run {
        name: "canary-external",
        canary: Some(Canary::External),
        ..CLEAN
    })
    .await;
}

/// The OS-level tier catches a name lookup through the system resolver.
/// Linux only: on Windows the DNS client service makes the query, so the
/// tripwire resolver stays the DNS check there.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "the OS-level tier's canary: e2e/harness/leak-os.sh runs it inside its namespace"]
async fn canary_system_lookup_is_caught() {
    canary(Run {
        name: "canary-lookup",
        canary: Some(Canary::Lookup),
        ..CLEAN
    })
    .await;
}

/// The `strace` reader keeps every family's destination and skips the
/// calls that are not connections.
#[test]
fn strace_lines_parse_into_destinations() {
    let text = concat!(
        "101 connect(7, {sa_family=AF_INET, sin_port=htons(40123), sin_addr=inet_addr(\"127.0.0.1\")}, 16) = -1 EINPROGRESS (Operation now in progress)\n",
        "101 connect(8, {sa_family=AF_INET6, sin6_port=htons(443), sin6_flowinfo=htonl(0), inet_pton(AF_INET6, \"2001:db8::5\", &sin6_addr), sin6_scope_id=0}, 28) = -1 ENETUNREACH (Network is unreachable)\n",
        "102 connect(3, {sa_family=AF_UNIX, sun_path=\"/run/systemd/resolve/io.systemd.Resolve\"}, 110) = 0\n",
        "102 connect(4, {sa_family=AF_UNIX, sun_path=@\"/tmp/.X11-unix/X99\"}, 21) = 0\n",
        "103 sendto(5, \"\\x12\", 1, MSG_NOSIGNAL, {sa_family=AF_INET, sin_port=htons(53), sin_addr=inet_addr(\"192.0.2.53\")}, 16) = 1\n",
        "103 sendto(6, \"x\", 1, 0, NULL, 0) = 1\n",
        "103 connect(9, {sa_family=AF_UNSPEC, sa_data=\"\"}, 16) = 0\n",
        "104 sendto(10, [{nlmsg_len=20}], 20, 0, {sa_family=AF_NETLINK, nl_pid=0, nl_groups=00000000}, 12) = 20\n",
        "105 <... connect resumed>) = 0\n",
        "106 read(3, \"connect(\", 8) = 8\n",
    );
    assert_eq!(
        parse_strace(text),
        vec![
            OsDest::Inet("127.0.0.1:40123".parse().expect("address")),
            OsDest::Inet("[2001:db8::5]:443".parse().expect("address")),
            OsDest::Unix("/run/systemd/resolve/io.systemd.Resolve".to_owned()),
            OsDest::Unix("@/tmp/.X11-unix/X99".to_owned()),
            OsDest::Inet("192.0.2.53:53".parse().expect("address")),
        ]
    );
}

/// The Filtering Platform reader keeps outbound events only.
#[test]
fn filtering_platform_events_parse_into_destinations() {
    let xml = concat!(
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><EventID>5156</EventID></System><EventData>",
        "<Data Name='ProcessID'>4242</Data><Data Name='Direction'>%%14593</Data>",
        "<Data Name='DestAddress'>127.0.0.1</Data><Data Name='DestPort'>40123</Data></EventData></Event>",
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><EventID>5157</EventID></System><EventData>",
        "<Data Name='ProcessID'>4242</Data><Data Name='Direction'>%%14593</Data>",
        "<Data Name='DestAddress'>192.0.2.10</Data><Data Name='DestPort'>80</Data></EventData></Event>",
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><EventID>5156</EventID></System><EventData>",
        "<Data Name='ProcessID'>4242</Data><Data Name='Direction'>%%14592</Data>",
        "<Data Name='DestAddress'>127.0.0.1</Data><Data Name='DestPort'>50000</Data></EventData></Event>",
    );
    assert_eq!(
        parse_wfp(xml),
        vec![
            OsDest::Inet("127.0.0.1:40123".parse().expect("address")),
            OsDest::Inet("192.0.2.10:80".parse().expect("address")),
        ]
    );
}

/// The OS-level verdict: allowed loopback passes; another loopback port, a
/// non-loopback address, an `AF_UNIX` path and an empty record each fail.
#[test]
fn os_findings_allow_only_the_runs_addresses() {
    let socks: SocketAddr = "127.0.0.1:1080".parse().expect("address");
    assert_eq!(
        os_findings(&[OsDest::Inet(socks)], &[socks]),
        Vec::<String>::new()
    );
    for bad in [
        OsDest::Inet("127.0.0.1:8008".parse().expect("address")),
        OsDest::Inet("192.0.2.10:80".parse().expect("address")),
        OsDest::Unix("/run/systemd/resolve/io.systemd.Resolve".to_owned()),
    ] {
        assert_eq!(os_findings(&[OsDest::Inet(socks), bad], &[socks]).len(), 1);
    }
    assert_eq!(os_findings(&[], &[socks]).len(), 1);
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
