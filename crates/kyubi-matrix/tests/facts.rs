// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the gate's facts as the actor reads them
//! ([features-and-mscs.md, Server tier](../../../docs/features-and-mscs.md#server-tier)):
//! a client built through `build_client` against `MatrixMockServer`, with
//! a restored session, as an account's actor holds it, and the actor's
//! periodic reading of them at its own phase (D11).

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::egress::{NetworkPolicy as Policy, Stage};
use kyubi_core::network::Environment;
use kyubi_core::timing::phase_in;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, Command, FactsTimer, Options, SERVER_FACTS_PERIOD,
    SessionWriter,
};
use kyubi_matrix::account::facts::{SendType, room_facts, server_facts};
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::api::client::discovery::get_capabilities::v3::Capabilities;
use matrix_sdk::ruma::{owned_device_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, SessionMeta, SessionTokens};

/// A restored client of `@alice:hs.test` on `server`, with its temporary
/// directory.
async fn client(server: &MatrixMockServer, name: &str) -> (Client, std::path::PathBuf) {
    let (client, dir, _writer) = client_and_writer(server, name).await;
    (client, dir)
}

/// As [`client`], with the session writer its actor is started with.
async fn client_and_writer(
    server: &MatrixMockServer,
    name: &str,
) -> (Client, std::path::PathBuf, SessionWriter) {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let dir =
        std::env::temp_dir().join(format!("kyubi-t0-{name}-{:016x}", u64::from_le_bytes(raw)));
    let acct = AcctId::new_random();
    let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let harness = [url_parts(&uri, "harness").expect("harness URL")];
    let spec = ClientSpec {
        homeserver: &uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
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
    };
    let client = build_client(&spec).await.expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:hs.test").to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    let writer = SessionWriter {
        store: Arc::new(store) as Arc<dyn SecretStore>,
        data: dir.join("data"),
        acct,
        key: Arc::new(key),
    };
    (client, dir, writer)
}

/// The capabilities with `m.change_password` set to `enabled`.
fn change_password(enabled: bool) -> Capabilities {
    let mut capabilities = Capabilities::default();
    capabilities.change_password.enabled = enabled;
    capabilities
}

/// Starts an actor with a server-facts timer of `seed` and `period` against
/// a server whose `/capabilities` answer changes after its first reading,
/// asks for the facts once as the UI does at account start, and answers
/// when the timer's reading arrived: how long after the actor's start was
/// asked, and how long after it had started. The timer counts from a moment
/// between the two.
async fn timer_reading(name: &str, seed: u64, period: NonZeroU32) -> (Duration, Duration) {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_get_homeserver_capabilities()
        .ok_with_capabilities(change_password(false))
        .mock_once()
        .mount()
        .await;
    server
        .mock_get_homeserver_capabilities()
        .ok_with_capabilities(Capabilities::default())
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "0" }))
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, name).await;
    let acct = writer.acct;
    let options = Options {
        facts_timer: Some(FactsTimer { seed, period }),
        ..Options::default()
    };
    let asked = tokio::time::Instant::now();
    let (handle, mut events) = actor::start_with(acct, client, writer, options)
        .await
        .expect("the actor starts");
    let started = tokio::time::Instant::now();
    handle
        .command(Command::RefreshServerFacts {
            policy: Policy::Direct,
            capabilities: vec!["m.change_password".to_owned()],
        })
        .expect("the actor runs");
    let mut readings = Vec::new();
    tokio::time::timeout(Duration::from_secs(30), async {
        while readings.len() < 2 {
            match events.recv().await {
                Some(AccountEvent::ServerFacts(facts)) => {
                    readings.push((facts.capabilities, tokio::time::Instant::now()));
                }
                Some(_) => {}
                None => break,
            }
        }
    })
    .await
    .expect("two readings within the time");
    assert_eq!(readings.len(), 2, "the actor ran until both readings");
    assert_eq!(
        readings[0].0,
        vec![("m.change_password".to_owned(), false)],
        "the UI's reading"
    );
    // `enabled: true` is the capability's default, which ruma leaves out
    // when it serializes, so the reading lists the key as not advertised
    // (TODO.md, a capability at its default).
    assert_eq!(readings[1].0, Vec::new(), "the timer's reading");
    let at = readings[1].1;
    let (done, stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    let _removed = std::fs::remove_dir_all(dir);
    (at - asked, at - started)
}

/// D11, TM-7: each account's actor reads its server facts again at its own
/// phase, `phase_in` of the seed drawn for that account and that timer.
/// Two accounts started together, with seeds whose phases are 1 s and 4 s,
/// each read no sooner than their phase after their start was asked and
/// less than two and a half seconds past it after the start returned. A short
/// period keeps the test to seconds; the app's is a day.
#[tokio::test(flavor = "multi_thread")]
async fn each_account_reads_its_server_facts_again_at_its_own_phase() {
    assert_eq!(SERVER_FACTS_PERIOD.get(), 86_400, "a day (Q235)");
    let period = NonZeroU32::new(6).expect("not zero");
    let (seed_a, seed_b) = (7, 10);
    let phase = |seed| Duration::from_secs(u64::from(phase_in(seed, period.get())));
    let (phase_a, phase_b) = (phase(seed_a), phase(seed_b));
    assert_eq!(
        (phase_a, phase_b),
        (Duration::from_secs(1), Duration::from_secs(4)),
        "each phase is its own seed modulo the period"
    );
    let (a, b) = tokio::join!(
        timer_reading("phase-a", seed_a, period),
        timer_reading("phase-b", seed_b, period)
    );
    for ((after_asked, after_started), phase) in [(a, phase_a), (b, phase_b)] {
        assert!(
            after_asked >= phase && after_started < phase + Duration::from_millis(2500),
            "read {after_asked:?} after the start was asked, {after_started:?} after it              started; the phase is {phase:?}"
        );
    }
}

/// Right after restore the SDK's `/versions` cache is empty (it caches
/// only authenticated responses, and `build()` asked before the session
/// existed); the first reading still gets the server's versions and
/// flags, and `/capabilities` answers for the keys asked, a key the
/// server does not list being absent.
#[tokio::test]
async fn server_facts_read_versions_flags_and_capabilities() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_versions(vec!["v1.3", "v1.12"])
        .with_simplified_sliding_sync()
        .with_thread_subscriptions()
        .ok()
        .mount()
        .await;
    let mut capabilities = Capabilities::default();
    capabilities.change_password.enabled = false;
    server
        .mock_get_homeserver_capabilities()
        .ok_with_capabilities(capabilities)
        .mount()
        .await;
    let (client, dir) = client(&server, "facts").await;

    let facts = server_facts(
        &client,
        Policy::Tor,
        &[
            "m.change_password".to_owned(),
            "org.example.absent".to_owned(),
        ],
    )
    .await;
    assert!(facts.versions.contains(&(1, 3)));
    assert!(facts.versions.contains(&(1, 12)));
    assert!(
        facts
            .flags
            .contains(&("org.matrix.msc4306".to_owned(), true))
    );
    assert_eq!(
        facts.capabilities,
        vec![("m.change_password".to_owned(), false)]
    );
    assert!(matches!(facts.policy, Policy::Tor));

    // No key asked, no `/capabilities` read.
    let facts = server_facts(&client, Policy::Direct, &[]).await;
    assert_eq!(facts.capabilities, Vec::<(String, bool)>::new());
    let _removed = std::fs::remove_dir_all(dir);
}

/// B1262: the facts are read beside the commands, and only the last reading
/// counts: one asked for with older inputs, whose answer would come after
/// it, is not told.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_last_reading_is_told() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_get_homeserver_capabilities()
        .with_delay(Duration::from_secs(1))
        .ok_with_capabilities(change_password(false))
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "0" }))
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "last-reading").await;
    let acct = writer.acct;
    let (handle, mut events) = actor::start_with(acct, client, writer, Options::default())
        .await
        .expect("the actor starts");
    for capabilities in [vec!["m.change_password".to_owned()], Vec::new()] {
        handle
            .command(Command::RefreshServerFacts {
                policy: Policy::Direct,
                capabilities,
            })
            .expect("the actor runs");
    }
    let mut told = Vec::new();
    let _over = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(event) = events.recv().await {
            if let AccountEvent::ServerFacts(facts) = event {
                told.push(facts.capabilities);
            }
        }
    })
    .await;
    assert_eq!(told, [Vec::new()]);
    let (done, stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    let _removed = std::fs::remove_dir_all(dir);
}

/// A joined room without power levels or a create event in the store
/// reads with the spec's defaults: power 0, messages at 0, state at 50,
/// not encrypted, not a space.
#[tokio::test]
async fn room_facts_read_from_local_state() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let (client, dir) = client(&server, "room-facts").await;
    let room = server
        .sync_joined_room(&client, room_id!("!room:hs.test"))
        .await;
    let send = [
        SendType {
            event_type: "org.example.note".to_owned(),
            state: false,
        },
        SendType {
            event_type: "org.example.pin".to_owned(),
            state: true,
        },
    ];
    let facts = room_facts(&room, &send).await;
    assert_eq!(facts.power, 0);
    assert_eq!(
        facts.levels,
        vec![(send[0].clone(), 0), (send[1].clone(), 50)]
    );
    assert!(!facts.is_creator);
    assert!(!facts.encrypted);
    assert!(!facts.is_space);
    assert!(!facts.extensible_events);
    let _removed = std::fs::remove_dir_all(dir);
}
