// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the gate's facts as the actor reads them
//! ([features-and-mscs.md, Server tier](../../../docs/features-and-mscs.md#server-tier)):
//! a client built through `build_client` against `MatrixMockServer`, with
//! a restored session, as an account's actor holds it.

use kyubi_core::egress::{NetworkPolicy as Policy, Stage};
use kyubi_core::network::Environment;
use kyubi_matrix::account::facts::{SendType, room_facts, server_facts};
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::api::client::discovery::get_capabilities::v3::Capabilities;
use matrix_sdk::ruma::{owned_device_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, SessionMeta, SessionTokens};

/// A restored client of `@alice:hs.test` on `server`, with its temporary
/// directory.
async fn client(server: &MatrixMockServer, name: &str) -> (Client, std::path::PathBuf) {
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
        detect_environment: true,
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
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
    (client, dir)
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
