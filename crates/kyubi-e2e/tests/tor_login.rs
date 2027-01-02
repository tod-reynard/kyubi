// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A `tor` account through the account manager, with the fake helper
//! `kyubi-fake-tor` (D44) and a SOCKS recorder in place of Tor (D312): the
//! first login starts the helper, the login uses the throwaway slot and the
//! account its own, a helper that dies has the account wait for Tor and
//! sync again, and the helper stops after its last account.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::account_state::AccountState;
use kyubi_core::network::Environment;
use kyubi_e2e_peer::leak::Recorder;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, Command};
use kyubi_matrix::account::manager::{
    AddFailure, ClientSettings, LoginBy, Manager, NewLogin, Started,
};
use kyubi_matrix::account::tor_service::{TorService, TorSetup, TorStatus};
use kyubi_matrix::account::url_parts;
use kyubi_matrix::storage::{AccountBook, DEFAULT_PROFILE, FileStore, NetworkPolicy, SecretStore};
use kyubi_net::tor::{HelperCommand, TorConfig, TorDirs};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};

/// The homeserver's name, which only the SOCKS recorder knows.
const HS: &str = "http://hs.test";

/// How long each awaited step may take.
const STEP: Duration = Duration::from_secs(30);

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// The file whose appearance ends the first helper: a step of the test, not
/// a time, since a login takes a slow machine longer than any short one
/// (docs/check-ledger.md).
struct HelperEnd(PathBuf);

impl HelperEnd {
    fn new(name: &str) -> Self {
        let file =
            std::env::temp_dir().join(format!("kyubi-tor-end-{name}-{}", std::process::id()));
        let _old = std::fs::remove_file(&file);
        Self(file)
    }

    fn helper(&self) -> [&str; 3] {
        [
            "--exit-only-first",
            "--exit-once-exists",
            self.0.to_str().expect("a readable temporary directory"),
        ]
    }

    fn end(&self) {
        std::fs::write(&self.0, "").expect("the file is written");
    }
}

impl Drop for HelperEnd {
    fn drop(&mut self) {
        let _removed = std::fs::remove_file(&self.0);
    }
}

/// Ends the helper at the first request, and refuses it once the helper is
/// gone.
struct EndsHelper(Arc<HelperEnd>);

impl Respond for EndsHelper {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.0.end();
        ResponseTemplate::new(403).set_delay(Duration::from_secs(6))
    }
}

struct Fixture {
    server: MatrixMockServer,
    recorder: Recorder,
    tor: TorService,
    manager: Manager,
    _temp: Temp,
}

async fn fixture(name: &str, env: Environment, helper: &[&str]) -> Fixture {
    fixture_with_delay(name, env, helper, 0).await
}

async fn fixture_with_delay(
    name: &str,
    env: Environment,
    helper: &[&str],
    gate_delay_max_secs: u32,
) -> Fixture {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/login"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "user_id": "@example:hs.test",
            "access_token": "synthetic-token",
            "device_id": "SYNTHETIC"
        })))
        .mount(server.server())
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "1", "rooms": {} }))
        .mount()
        .await;
    let recorder = Recorder::start(BTreeMap::from([(
        "hs.test".to_owned(),
        *server.server().address(),
    )]))
    .await
    .expect("recorder");
    let temp =
        Temp(std::env::temp_dir().join(format!("kyubi-tor-login-{name}-{}", std::process::id())));
    let _old = std::fs::remove_dir_all(&temp.0);
    let mut extra: Vec<OsString> = vec!["--report-port".into(), recorder.port().to_string().into()];
    extra.extend(helper.iter().map(OsString::from));
    let runtime = tokio::runtime::Handle::current();
    let tor = TorService::new(
        runtime.clone(),
        TorSetup {
            command: HelperCommand::harness(
                PathBuf::from(env!("CARGO_BIN_EXE_kyubi-fake-tor")),
                extra,
            ),
            dirs: TorDirs {
                state: temp.0.join("tor/state"),
                cache: temp.0.join("cache/tor"),
            },
            config: TorConfig::default(),
            gate_delay_max_secs,
            linger: Duration::from_millis(300),
        },
    );
    let store: Arc<dyn SecretStore> =
        Arc::new(FileStore::new(&temp.0.join("secrets")).expect("fixture store"));
    let book = AccountBook::open(store.as_ref(), &temp.0.join("data")).expect("book");
    let manager = Manager::new(
        runtime,
        store,
        temp.0.join("data"),
        temp.0.join("cache"),
        temp.0.join("config"),
        vec![url_parts(HS, "harness").expect("harness URL")],
        env,
        Arc::new(book),
    )
    .with_profile(DEFAULT_PROFILE, ClientSettings::default())
    .with_tor(tor.clone());
    Fixture {
        server,
        recorder,
        tor,
        manager,
        _temp: temp,
    }
}

impl Fixture {
    fn login(&self) -> kyubi_matrix::account::manager::AddRun {
        self.manager.add(NewLogin {
            homeserver: HS.to_owned(),
            user: "example".to_owned(),
            how: LoginBy::Password("synthetic".to_owned()),
            profile: DEFAULT_PROFILE.to_owned(),
            network: NetworkPolicy::Tor,
            exit_of: None,
        })
    }
}

async fn until(started: &mut Started, wanted: AccountState) {
    tokio::time::timeout(STEP, async {
        loop {
            match started.events.recv().await {
                Some(AccountEvent::State(state)) if state == wanted => return,
                Some(_) => {}
                None => unreachable!("the account ended before {wanted:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_elapsed| unreachable!("no {wanted:?} within {STEP:?}"));
}

/// The whole life of a `tor` account, though `network.tor.required` is on.
/// Every connection goes to the helper's port by the homeserver's name; the
/// login's and the account's take different circuits.
#[tokio::test(flavor = "multi_thread")]
async fn a_tor_account_logs_in_waits_out_a_dead_helper_and_lets_it_go() {
    let end = HelperEnd::new("life");
    let fixture = fixture("life", Environment::Plain, &end.helper()).await;
    assert_eq!(*fixture.tor.status().borrow(), None, "nothing runs yet");
    let mut started = tokio::time::timeout(STEP, fixture.login().outcome)
        .await
        .expect("the add ends")
        .expect("answered")
        .expect("the account is added");
    assert!(matches!(
        *fixture.tor.status().borrow(),
        Some(TorStatus::Ready { .. })
    ));
    until(&mut started, AccountState::Syncing).await;
    // The helper dies, and comes back on the same port.
    end.end();
    until(&mut started, AccountState::WaitingForTor).await;
    until(&mut started, AccountState::Starting).await;
    until(&mut started, AccountState::Syncing).await;
    let attempts = fixture.recorder.attempts();
    assert!(attempts.iter().all(|a| a.host == "hs.test"));
    let slots: BTreeSet<_> = attempts.iter().map(|a| a.user.clone()).collect();
    assert_eq!(slots.len(), 2, "the login's circuit is not the account's");
    assert!(slots.iter().all(Option::is_some), "each names its slot");

    let (done, stopped) = tokio::sync::oneshot::channel();
    started
        .handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    let mut status = fixture.tor.status();
    tokio::time::timeout(STEP, status.wait_for(Option::is_none))
        .await
        .expect("the helper is let go")
        .expect("the service is there");
}

/// The path matrix-sdk asks for users' keys at.
const KEYS_QUERY: &str = "/_matrix/client/v3/keys/query";

/// An account whose helper came back is online again, although its state never
/// was offline: it asks for its own user's keys once more, as after any other
/// return (D396, B458).
#[tokio::test(flavor = "multi_thread")]
async fn a_returned_helper_brings_the_account_online_again() {
    let end = HelperEnd::new("online");
    let fixture = fixture("online", Environment::Plain, &end.helper()).await;
    for (at, answer) in [
        (
            KEYS_QUERY,
            serde_json::json!({ "device_keys": { "@example:hs.test": {} } }),
        ),
        (
            "/_matrix/client/v3/keys/upload",
            serde_json::json!({ "one_time_key_counts": { "signed_curve25519": 50 } }),
        ),
    ] {
        Mock::given(method("POST"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(fixture.server.server())
            .await;
    }
    let asked = async || {
        let requests = fixture.server.server().received_requests().await;
        let requests = requests.expect("requests are recorded");
        requests
            .iter()
            .filter(|r| r.url.path() == KEYS_QUERY)
            .count()
    };
    let mut started = tokio::time::timeout(STEP, fixture.login().outcome)
        .await
        .expect("the add ends")
        .expect("answered")
        .expect("the account is added");
    until(&mut started, AccountState::Syncing).await;
    // Past the question of its start, 5 seconds after the first answer.
    tokio::time::sleep(Duration::from_secs(8)).await;
    let before = asked().await;
    assert!(before > 0, "it asked after its start");
    end.end();
    until(&mut started, AccountState::WaitingForTor).await;
    until(&mut started, AccountState::Syncing).await;
    assert_eq!(asked().await, before, "nothing else asks at the return");
    // Five seconds after the return. This server keeps no signature, so the
    // account asks some 35 seconds after its start in any case (D393).
    tokio::time::timeout(Duration::from_secs(15), async {
        while asked().await == before {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("it asks after the return");

    let (done, stopped) = tokio::sync::oneshot::channel();
    started
        .handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
}

/// NP-5: on Tails, whose traffic goes over Tor already, a `tor` login is
/// refused and starts no helper.
#[tokio::test(flavor = "multi_thread")]
async fn tails_never_starts_the_helper() {
    let fixture = fixture("tails", Environment::Tails, &[]).await;
    let refused = tokio::time::timeout(STEP, fixture.login().outcome)
        .await
        .expect("the add ends")
        .expect("answered")
        .expect_err("refused");
    assert_eq!(refused.failure(), AddFailure::NotAllowed);
    assert_eq!(*fixture.tor.status().borrow(), None);
    assert_eq!(fixture.recorder.attempts().len(), 0);
}

/// Tor that goes away once the account is kept is the account's state, not
/// the login's: the window has the account at once, waiting for Tor (B253).
/// After a restart its gate opens only after a random delay, up to an hour
/// here.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_account_is_there_while_it_waits_for_tor() {
    let end = Arc::new(HelperEnd::new("kept"));
    let fixture = fixture_with_delay("kept", Environment::Plain, &end.helper(), 3600).await;
    // The first request after the account is kept ends the helper and is
    // answered once it is gone.
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/keys/query"))
        .respond_with(EndsHelper(Arc::clone(&end)))
        .with_priority(1)
        .mount(fixture.server.server())
        .await;
    let mut started = tokio::time::timeout(STEP, fixture.login().outcome)
        .await
        .expect("the add ends")
        .expect("answered")
        .expect("the account is added");
    until(&mut started, AccountState::WaitingForTor).await;
    let (done, stopped) = tokio::sync::oneshot::channel();
    started
        .handle
        .command(Command::Stop { done })
        .expect("the start listens");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("stopped in time")
        .expect("the start stopped");
}
