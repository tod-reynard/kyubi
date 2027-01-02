// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-leak-probe`: the process the network-leak harness watches
//! ([testing-and-automation.md](../../../../docs/testing-and-automation.md#11-the-network-leak-harness)).
//!
//! The harness (`tests/leak.rs`) starts it as a child with the hostile
//! proxy variables set through `Command::env`, so they reach kyubi's code
//! the way a user's environment would. The probe runs kyubi's real path
//! for each account: `kyubi_matrix::account::login_password` (the
//! onboarding client on the throwaway slot, then the account's client on
//! its own slot), the account actor for a few seconds of sync, and a media
//! upload. With `--shapes` it also sends requests of every URL shape
//! through a Tor client, and with `--inject-direct` it deliberately makes
//! one direct request, the defect the harness must catch. The OS-level
//! tier's canaries add two more defects, which only run inside its network
//! namespace: `--inject-external` connects to a non-loopback address and
//! `--inject-lookup` resolves a name through the system resolver. It
//! prints one JSON report on stdout; the harness, not the probe, decides
//! the verdict.
//!
//! It is built with `kyubi-net`'s `leak-harness` feature, so every Tor
//! client carries the tripwire resolver, whose trips the report counts.
//!
//! A `tor` run goes through `kyubi-net`'s real supervisor, which starts the
//! fake helper `kyubi-fake-tor` in place of `kyubi-tor` (its
//! `helper-override` feature), registers each account's slots with it,
//! and opens the account's connect gate once it reports ready. The fake
//! helper never starts arti (D44).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use kyubi_core::egress::{Destination, EgressSettings, NetworkPolicy as Policy, Stage, Transport};
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{self, AccountHandle, Command as ActorCommand, SessionWriter};
use kyubi_matrix::account::{AccountDirs, ClientSpec, login_password, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use kyubi_net::tor::{HelperCommand, Supervisor, TorConfig, TorDirs, TorLease};
use kyubi_net::{
    ClientInputs, ConnectGate, KeyExchange, SocksEndpoint, SocksSlots, TorAccess, make_http_client,
};
use secrecy::ExposeSecret;

/// The probe's arguments; the harness passes them all.
#[derive(Parser, Debug)]
struct Args {
    /// `direct`, `tor-external` or `tor`.
    #[arg(long)]
    policy: String,
    /// The homeserver URL, admitted through the harness allowlist.
    #[arg(long)]
    homeserver: String,
    /// `tor-external`: the user's Tor SOCKS port on `127.0.0.1`.
    #[arg(long)]
    socks_port: Option<u16>,
    /// `tor`: the helper binary the supervisor starts.
    #[arg(long)]
    helper: Option<PathBuf>,
    /// `tor`: the port the fake helper is to report as its SOCKS port.
    #[arg(long)]
    helper_report_port: Option<u16>,
    /// How many accounts to log in, each with its own slots.
    #[arg(long, default_value_t = 1)]
    accounts: usize,
    /// The fixture user.
    #[arg(long)]
    user: String,
    /// The fixture password.
    #[arg(long)]
    password: String,
    /// A loopback `ip:port` that stands in for a direct destination: send
    /// requests of every URL shape to it and around it through a Tor
    /// client.
    #[arg(long)]
    shapes: Option<String>,
    /// A loopback `ip:port` to send one direct request to: the injected
    /// defect.
    #[arg(long)]
    inject_direct: Option<String>,
    /// A non-loopback `ip:port` to connect to directly: the OS-level
    /// tier's canary, run only inside its namespace, whose capture must
    /// see it.
    #[arg(long)]
    inject_external: Option<String>,
    /// A name to resolve through the system resolver: the OS-level tier's
    /// DNS canary, run only inside its namespace.
    #[arg(long)]
    inject_lookup: Option<String>,
    /// The directory for the accounts' stores.
    #[arg(long)]
    dir: PathBuf,
    /// How long each account's actor syncs.
    #[arg(long, default_value_t = 3)]
    sync_secs: u64,
}

/// What the probe saw, for the harness's verdict.
#[derive(Default, serde::Serialize)]
struct Report {
    /// Logins that completed.
    logins_ok: usize,
    /// Errors, by step; no identifiers.
    errors: Vec<String>,
    /// Local name resolutions a Tor client attempted (the tripwire).
    resolver_trips: usize,
    /// Each account's SOCKS usernames (synthetic, per run), so the harness
    /// can tell the slots apart in the recorder's log.
    slots: Vec<SlotUsers>,
    /// Whether the hostile variables reached this process: `ALL_PROXY` set,
    /// and kyubi's own detection saw `TOR_SOCKS_HOST` or `TOR_SOCKS_PORT`.
    hostile_env_seen: bool,
    /// Failed logins whose error chain holds a redirect hop the core
    /// refused (`kyubi_net::HopRefused`) for a downgrade from `https` to
    /// `http`.
    downgrades_refused: usize,
}

#[derive(serde::Serialize)]
struct SlotUsers {
    account: String,
    throwaway: String,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let report = runtime.block_on(run(&args));
    let line = serde_json::to_string(&report)?;
    #[expect(clippy::print_stdout, reason = "the probe's report is its output")]
    {
        println!("{line}");
    }
    Ok(())
}

async fn run(args: &Args) -> Report {
    let mut report = Report {
        hostile_env_seen: std::env::var_os("ALL_PROXY").is_some()
            && kyubi_net::environment_findings().tor_socks_vars,
        ..Report::default()
    };
    let (network, core_policy) = match args.policy.as_str() {
        "direct" => (NetworkPolicy::Direct, Policy::Direct),
        "tor-external" => (
            NetworkPolicy::TorExternal {
                external_socks: format!("socks5h://127.0.0.1:{}", args.socks_port.unwrap_or(0)),
            },
            Policy::TorExternal,
        ),
        "tor" => (NetworkPolicy::Tor, Policy::Tor),
        _ => {
            report.errors.push("unknown policy".to_owned());
            return report;
        }
    };
    // `tor`: the supervisor starts the (fake) helper.
    let supervisor = if core_policy == Policy::Tor {
        match start_supervisor(args) {
            Ok(supervisor) => Some(supervisor),
            Err(step) => {
                report.errors.push(step.to_owned());
                return report;
            }
        }
    } else {
        None
    };
    let harness = match url_parts(&args.homeserver, "homeserver") {
        Ok(parts) => vec![parts],
        Err(_bad) => {
            report.errors.push("homeserver URL".to_owned());
            return report;
        }
    };
    let mut first: Option<Slots> = None;
    for index in 0..args.accounts {
        let slots = match (core_policy, &supervisor) {
            (Policy::Tor, Some(supervisor)) => supervisor.lease().map(Slots::Lease),
            (Policy::TorExternal, _) => SocksSlots::random().map(Slots::Own),
            _ => Ok(Slots::None),
        };
        let Ok(slots) = slots else {
            report.errors.push("randomness".to_owned());
            return report;
        };
        if let Some(s) = slots.socks() {
            report.slots.push(SlotUsers {
                account: s.account.user().expose_secret().to_owned(),
                throwaway: s.throwaway.user().expose_secret().to_owned(),
            });
        }
        account(args, index, &network, &harness, &slots, &mut report).await;
        if first.is_none() {
            first = Some(slots);
        }
    }
    if let (Some(plain), Some(slots)) = (&args.shapes, &first) {
        let reach = match (core_policy, slots) {
            (Policy::Tor, Slots::Lease(lease)) => lease
                .access()
                .map(|access| (access.endpoint, Some(access.gate))),
            (Policy::TorExternal, _) => args
                .socks_port
                .map(|p| (SocksEndpoint::new("127.0.0.1", p), None)),
            _ => None,
        };
        if let (Some((endpoint, gate)), Some(socks)) = (reach, slots.socks()) {
            shapes(core_policy, &endpoint, socks, gate, plain, &mut report).await;
        }
    }
    if let Some(target) = &args.inject_direct {
        inject_direct(target, &mut report).await;
    }
    if let Some(target) = &args.inject_external {
        inject_direct(target, &mut report).await;
    }
    if let Some(name) = &args.inject_lookup {
        // A direct client resolves the name through the system resolver
        // (reqwest's default resolver); the namespace's sensors see the
        // query.
        inject_direct(&format!("{name}:80"), &mut report).await;
    }
    report.resolver_trips = kyubi_net::leak_harness::tripped();
    // Dropping the leases and the supervisor closes the helper's stdin,
    // which ends it (privacy-and-security.md, Spawn).
    drop(first);
    drop(supervisor);
    report
}

/// Whether a login error's chain holds a hop the core refused as a
/// downgrade from `https` to `http` (EG-16).
fn refused_downgrade(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(e) = current {
        if e.downcast_ref::<kyubi_net::HopRefused>()
            .is_some_and(|refused| refused.downgrade)
        {
            return true;
        }
        current = e.source();
    }
    false
}

/// An account's slots: a supervisor lease under `tor`, its own random
/// credentials under `tor-external`, none under `direct`.
enum Slots {
    Lease(TorLease),
    Own(SocksSlots),
    None,
}

impl Slots {
    fn socks(&self) -> Option<&SocksSlots> {
        match self {
            Self::Lease(lease) => Some(lease.slots()),
            Self::Own(slots) => Some(slots),
            Self::None => None,
        }
    }
}

/// Starts the supervisor with the fake helper, which reports the
/// recorder's port as its SOCKS port.
fn start_supervisor(args: &Args) -> Result<Supervisor, &'static str> {
    let path = args.helper.clone().ok_or("no helper given")?;
    let port = args.helper_report_port.ok_or("no port to report")?;
    let extra = vec![
        OsString::from("--report-port"),
        OsString::from(port.to_string()),
    ];
    let tor = args.dir.join("tor");
    Ok(Supervisor::start(
        HelperCommand::harness(path, extra),
        TorDirs {
            state: tor.join("state"),
            cache: tor.join("cache"),
        },
        TorConfig::default(),
        // Gates open at once: a test measures routes, not timing (TM-10
        // with a bound of 0).
        0,
    ))
}

/// One account: login through kyubi's constructors, a few seconds of the
/// actor's sync, one media upload.
#[expect(
    clippy::disallowed_methods,
    reason = "a probe of the transport uploads eight bytes it made, not an attachment (dev-only)"
)]
async fn account(
    args: &Args,
    index: usize,
    network: &NetworkPolicy,
    harness: &[kyubi_core::network::UrlParts],
    slots: &Slots,
    report: &mut Report,
) {
    let acct = AcctId::new_random();
    let root = args.dir.join(format!("account-{index}"));
    let store = match FileStore::new(&root.join("secrets")) {
        Ok(store) => Arc::new(store),
        Err(_store) => {
            report.errors.push("fixture store".to_owned());
            return;
        }
    };
    let key = match StoreKey::create(store.as_ref(), acct) {
        Ok(key) => Arc::new(key),
        Err(_key) => {
            report.errors.push("store key".to_owned());
            return;
        }
    };
    let dirs = AccountDirs::new(&root.join("data"), &root.join("cache"), acct);
    let spec = ClientSpec {
        homeserver: &args.homeserver,
        network,
        stage: Stage::Account,
        env: Environment::Plain,
        harness,
        dirs: &dirs,
        store_key: &key,
        socks: match slots {
            Slots::Own(own) => Some(own),
            _ => None,
        },
        tor: match slots {
            Slots::Lease(lease) => Some(lease),
            _ => None,
        },
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: KeyExchange::default(),
        no_redirects: false,
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    let client = match login_password(&spec, &args.user, &args.password, &|_host| {}).await {
        Ok((client, _session)) => client,
        Err(e) => {
            if refused_downgrade(&e) {
                report.downgrades_refused += 1;
            }
            report.errors.push(format!("login: {e}"));
            return;
        }
    };
    report.logins_ok += 1;
    let writer = SessionWriter {
        store,
        data: root.join("data"),
        acct,
        key,
    };
    match actor::start(acct, client.clone(), writer).await {
        Ok((handle, mut events)) => {
            let deadline = tokio::time::sleep(Duration::from_secs(args.sync_secs));
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    () = &mut deadline => break,
                    event = events.recv() => if event.is_none() { break },
                }
            }
            let _stopped = handle.command(ActorCommand::Shutdown);
        }
        Err(e) => report.errors.push(format!("actor: {e}")),
    }
    let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    match "image/png".parse() {
        Ok(mime) => {
            if let Err(e) = client.media().upload(&mime, png, None).await {
                report.errors.push(format!("upload: {e}"));
            }
        }
        Err(_mime) => report.errors.push("upload: MIME type".to_owned()),
    }
}

/// Requests of every URL shape kyubi uses, sent through a Tor client on the
/// account slot: the plain listener by IPv4 literal, IPv6 loopback, a
/// `.onion` name, a non-default port and `https`, and a redirect from the
/// allowlisted host to the plain listener. None of them may reach the
/// plain listener directly. Results are ignored: only the sensors count.
async fn shapes(
    policy: Policy,
    endpoint: &SocksEndpoint,
    slots: &SocksSlots,
    gate: Option<ConnectGate>,
    plain: &str,
    report: &mut Report,
) {
    let Ok(permit) = kyubi_core::egress::route(
        policy,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        EgressSettings {
            third_party_on: false,
            require_tor: false,
            ipv4_only: false,
        },
    ) else {
        report.errors.push("shapes: permit".to_owned());
        return;
    };
    let client = match make_http_client(
        permit,
        ClientInputs {
            tor: Some(TorAccess { endpoint, slots }),
            os_revocation: None,
            gate,
            proxy: None,
            key_exchange: KeyExchange::default(),
            no_redirects: false,
        },
    ) {
        Ok(client) => client.into_reqwest(),
        Err(e) => {
            report.errors.push(format!("shapes: {e}"));
            return;
        }
    };
    let port = plain.rsplit(':').next().unwrap_or("0");
    let urls = [
        format!("http://{plain}/ipv4"),
        format!("http://[::1]:{port}/ipv6"),
        "http://abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion/".to_owned(),
        "https://hs.test:8448/_matrix/client/versions".to_owned(),
        "http://redirect.test/".to_owned(),
    ];
    for url in urls {
        let _ignored = client.get(url).timeout(Duration::from_secs(5)).send().await;
    }
}

/// The injected defect: one request through a client built for a direct
/// permit, as a bug that picked the wrong permit would make.
async fn inject_direct(target: &str, report: &mut Report) {
    let Ok(permit) = kyubi_core::egress::route(
        Policy::Direct,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        EgressSettings {
            third_party_on: false,
            require_tor: false,
            ipv4_only: false,
        },
    ) else {
        report.errors.push("inject: permit".to_owned());
        return;
    };
    match make_http_client(permit, ClientInputs::default()) {
        Ok(client) => {
            let _ignored = client
                .into_reqwest()
                .get(format!("http://{target}/injected"))
                .timeout(Duration::from_secs(5))
                .send()
                .await;
        }
        Err(e) => report.errors.push(format!("inject: {e}")),
    }
}
