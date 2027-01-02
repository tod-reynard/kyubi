// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `tor` and `tor-live` tiers (D44;
//! [testing-and-automation.md](../../../docs/testing-and-automation.md#a-private-tor-network)):
//! a `tor` account logs in through the real `kyubi-tor` helper, started by
//! `kyubi-net`'s supervisor, on kyubi-matrix's real login path
//! (`login_password`: the onboarding client on the throwaway slot, then the
//! account's client on its own slot, behind its connect gate).
//!
//! `just e2e` runs these with `--run-ignored only` and:
//!
//! - `KYUBI_E2E_FIXTURE`, the seeded homeserver's fixture;
//! - `KYUBI_E2E_TOR_HELPER`, the helper binary: for the `tor` tier the
//!   build with the `test-network` feature, for `tor-live` the plain one;
//! - `KYUBI_E2E_TOR_NETWORK`, the private network's arti configuration
//!   (`tor` tier only; the helper then joins nothing else);
//! - `KYUBI_E2E_ONION`, the homeserver's onion service, `http://<name>.onion`;
//! - `KYUBI_E2E_ARTIFACTS`, where the supervisor's log (with the helper's
//!   stderr) is written.
//!
//! A test whose variables are missing fails; it never passes vacuously.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_e2e_peer::Fixture;
use kyubi_matrix::account::{AccountDirs, ClientSpec, login_password, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use kyubi_net::tor::{HelperCommand, Hop, Supervisor, TorConfig, TorDirs, TorLease};
use secrecy::ExposeSecret;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt as _;

fn var(name: &str) -> String {
    let value = std::env::var(name).ok();
    assert!(value.is_some(), "{name} should be set by `just e2e`");
    value.unwrap_or_default()
}

fn fixture() -> Fixture {
    Fixture::load(&PathBuf::from(var("KYUBI_E2E_FIXTURE"))).expect("the fixture file should load")
}

/// Captures the supervisor's log, the helper's stderr included, in memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| std::io::Error::other("a poisoned log buffer"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captured {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

/// The supervisor, started as the app starts it, but on the harness's
/// helper binary and, for the private network, its network file.
fn supervisor(root: &std::path::Path) -> Supervisor {
    let helper = PathBuf::from(var("KYUBI_E2E_TOR_HELPER"));
    let extra = match std::env::var_os("KYUBI_E2E_TOR_NETWORK") {
        Some(network) => vec![OsString::from("--test-network"), network],
        None => Vec::new(),
    };
    Supervisor::start(
        HelperCommand::harness(helper, extra),
        TorDirs {
            state: root.join("tor").join("state"),
            cache: root.join("tor").join("cache"),
        },
        TorConfig::default(),
        // Gates open at once (TM-10 with a bound of 0).
        0,
    )
}

/// Asks the helper which circuits the account of `lease` uses, and checks
/// that there is one to the homeserver (D1351): relays alone, each with an
/// address, and to an onion service its own side at the end.
async fn check_circuits(lease: &TorLease, onion: bool) -> Result<(), String> {
    let answer = tokio::time::timeout(Duration::from_secs(10), lease.circuits());
    let circuits = answer
        .await
        .map_err(|_elapsed| "the helper did not tell the circuits in time")?
        .map_err(|_dropped| "the helper dropped the question about the circuits")?;
    let as_expected = |hops: &Vec<Hop>| {
        let relays = hops.len() - usize::from(onion);
        relays >= 3
            && hops
                .iter()
                .take(relays)
                .all(|hop| matches!(hop, Hop::Relay { addresses } if !addresses.is_empty()))
            && hops
                .iter()
                .skip(relays)
                .all(|hop| matches!(hop, Hop::Onion))
    };
    // Counts alone: a relay is named in no failure either.
    let lengths: Vec<usize> = circuits.iter().map(Vec::len).collect();
    if circuits.is_empty() || !circuits.iter().all(as_expected) {
        return Err(format!(
            "not the circuits of a login, by their hops: {lengths:?}"
        ));
    }
    Ok(())
}

/// Logs `kyubi-a` in through the helper at `homeserver` with `harness` as
/// the allowlist, checks the account's own client works and that the helper
/// tells the circuit it uses, and checks the supervisor's log names neither
/// the destination nor the credentials. `onion` is whether the homeserver is
/// an onion service.
async fn login_through_the_helper(name: &str, homeserver: &str, harness: &[UrlParts], onion: bool) {
    let fixture = fixture();
    let captured = Captured::default();
    // kyubi-net's events only: the SDK's own debug lines are not this
    // test's subject.
    let subscriber = tracing_subscriber::fmt()
        .with_writer(captured.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish()
        .with(Targets::new().with_target("kyubi_net", tracing::Level::DEBUG));
    // Global: the supervisor's tasks run on the runtime's worker threads.
    // nextest runs each test in its own process, so nothing else installs one.
    tracing::subscriber::set_global_default(subscriber).expect("one subscriber per test process");

    let user = fixture
        .user("kyubi-a")
        .expect("the default scenario seeds kyubi-a");
    let root = std::env::temp_dir().join(format!("kyubi-tor-{name}-{}", fixture.run_id));
    let artifacts = std::env::var_os("KYUBI_E2E_ARTIFACTS").map(PathBuf::from);
    // arti's state and cache are kept with the artifacts when there are
    // any: the guard sample it persists is evidence for Q35.
    let tor_root = artifacts.as_ref().map_or_else(
        || root.clone(),
        |dir| dir.join(format!("tor-state-{name}-{}", fixture.run_id)),
    );
    let acct = AcctId::new_random();
    let store: Arc<dyn SecretStore> =
        Arc::new(FileStore::new(&root.join("secrets")).expect("fixture store"));
    let key = StoreKey::create(store.as_ref(), acct).expect("store key");
    let dirs = AccountDirs::new(&root.join("data"), &root.join("cache"), acct);

    let supervisor = supervisor(&tor_root);
    let lease = supervisor.lease().expect("randomness");
    let spec = ClientSpec {
        homeserver,
        network: &NetworkPolicy::Tor,
        stage: Stage::Account,
        env: Environment::Plain,
        harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: Some(&lease),
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    // The outcome is kept, not asserted at once, so the log below is
    // written whatever happened. Ten minutes covers a cold bootstrap on the
    // public network in `tor-live`.
    let outcome = match tokio::time::timeout(
        Duration::from_secs(600),
        login_password(&spec, &user.localpart, &user.password, &|_host| {}),
    )
    .await
    {
        Err(_elapsed) => Err("the login through Tor did not finish within ten minutes".to_owned()),
        Ok(Err(e)) => Err(format!(
            "the login through the kyubi-tor helper failed: {e:?}"
        )),
        Ok(Ok((client, _session))) => match client.whoami().await {
            Ok(whoami) if whoami.user_id == user.user_id => check_circuits(&lease, onion).await,
            Ok(_other) => Err("whoami answered for another user".to_owned()),
            Err(e) => Err(format!("the account's own client failed: {e:?}")),
        },
    };

    let secrets = [
        lease.slots().account.user().expose_secret().to_owned(),
        lease.slots().account.pass().expose_secret().to_owned(),
        lease.slots().throwaway.user().expose_secret().to_owned(),
        lease.slots().throwaway.pass().expose_secret().to_owned(),
    ];
    drop(lease);
    drop(supervisor);
    // Let the helper's last stderr lines arrive.
    tokio::time::sleep(Duration::from_secs(1)).await;

    let log = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
    if let Some(dir) = &artifacts {
        let path = dir.join(format!("tor-{name}-{}.log", fixture.run_id));
        if let Ok(mut file) = std::fs::File::create(path) {
            let _written = file.write_all(log.as_bytes());
        }
    }
    let failure = outcome.err();
    if failure.is_some() {
        let _removed = std::fs::remove_dir_all(&root);
    }
    assert!(failure.is_none(), "{}", failure.unwrap_or_default());
    assert!(
        log.contains("helper.listening"),
        "the helper's stderr reached the log"
    );
    let host = url_parts(homeserver, "homeserver").expect("URL").host;
    let mut forbidden: Vec<String> = secrets.to_vec();
    forbidden.push(host);
    forbidden.push(user.localpart.clone());
    for needle in &forbidden {
        assert!(
            !log.contains(needle.as_str()),
            "the supervisor's log names a destination or a credential"
        );
    }
    let _removed = std::fs::remove_dir_all(&root);
}

/// The private network's exit reaches the loopback homeserver.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the private Tor network; run it through `just e2e --tier tor`"]
async fn tor_account_logs_in_through_the_helper_via_an_exit() {
    let fixture = fixture();
    let harness = vec![url_parts(&fixture.homeserver, "harness").expect("harness URL")];
    login_through_the_helper("exit", &fixture.homeserver, &harness, false).await;
}

/// The homeserver as an onion service, under the production rule: the
/// harness list is empty, and `http://` is admitted for `.onion` alone
/// (NP-1). This is Q14's test.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs an onion service; run it through `just e2e --tier tor` or `--tier tor-live`"]
async fn tor_account_logs_in_to_an_onion_homeserver() {
    let onion = var("KYUBI_E2E_ONION");
    login_through_the_helper("onion", &onion, &[], true).await;
}
