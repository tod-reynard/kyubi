// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The databases of an account that an earlier kyubi made are encrypted when
//! the account starts, and nothing they hold is lost (D630).

use std::path::{Path, PathBuf};

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, BuildError, ClientSpec, ReceiveFrom, SendTo, Threading, Versions,
    build_client, url_parts,
};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use kyubi_sqlite::PageKey;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::store::RoomLoadSettings;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, SessionMeta, SessionTokens, SqliteStoreConfig};
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::Curve25519PublicKey;
use matrix_sdk_base::crypto::vodozemac::megolm::{
    GroupSession, InboundGroupSession, SessionConfig,
};
use ruma::{device_id, room_id, user_id};
use rusqlite::Connection;

/// What every database SQLite does not encrypt starts with.
const PLAIN: &[u8] = b"SQLite format 3\0";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

fn session() -> MatrixSession {
    MatrixSession {
        meta: SessionMeta {
            user_id: user_id!("@fixture:example.org").to_owned(),
            device_id: device_id!("FIXTURE").to_owned(),
        },
        tokens: SessionTokens {
            access_token: "synthetic".to_owned(),
            refresh_token: None,
        },
    }
}

pub(crate) async fn restore(client: &Client) {
    client
        .matrix_auth()
        .restore_session(session(), RoomLoadSettings::default())
        .await
        .expect("the session is restored");
}

/// The databases in the account's two directories.
fn databases(dirs: &AccountDirs) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = [&dirs.sdk, &dirs.cache]
        .into_iter()
        .flat_map(|dir| std::fs::read_dir(dir).expect("the directory is read"))
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sqlite3"))
        .collect();
    all.sort();
    all
}

fn is_plain(path: &Path) -> bool {
    std::fs::read(path)
        .expect("the file is read")
        .starts_with(PLAIN)
}

/// Gives the account the keys of `count` sessions of a room.
async fn make_room_keys(client: &Client, count: u8) {
    let keys = (0..count)
        .map(|n| {
            let session = GroupSession::new(SessionConfig::version_1());
            let inbound =
                InboundGroupSession::new(&session.session_key(), SessionConfig::version_1());
            ExportedRoomKey {
                algorithm: EventEncryptionAlgorithm::MegolmV1AesSha2,
                room_id: room_id!("!synthetic:example.org").to_owned(),
                sender_key: Curve25519PublicKey::from_bytes([n; 32]),
                session_id: session.session_id(),
                session_key: inbound.export_at_first_known_index(),
                sender_claimed_keys: std::iter::empty().collect(),
                forwarding_curve25519_key_chain: Vec::new(),
                shared_history: false,
            }
        })
        .collect();
    let machine = client.olm_machine_for_testing().await;
    machine
        .as_ref()
        .expect("the client has its encryption")
        .store()
        .import_exported_room_keys(keys, |_, _| {})
        .await
        .expect("the room keys are kept");
}

/// The identity keys of the account's device, its room keys as they are
/// exported, and a value of the state store.
async fn held(client: &Client) -> (Option<String>, Option<String>, Vec<String>, Option<Vec<u8>>) {
    let encryption = client.encryption();
    let machine = client.olm_machine_for_testing().await;
    let machine = machine.as_ref().expect("the client has its encryption");
    let mut keys: Vec<String> = machine
        .store()
        .export_room_keys(|_all| true)
        .await
        .expect("the room keys are read")
        .into_iter()
        .map(|key| format!("{} {}", key.session_id, key.session_key.to_base64()))
        .collect();
    keys.sort();
    (
        encryption.ed25519_key().await,
        encryption.curve25519_key().await.map(|key| key.to_base64()),
        keys,
        client
            .state_store()
            .get_custom_value(b"synthetic")
            .await
            .expect("the state store is read"),
    )
}

/// An account that was never started, and its server.
pub(crate) struct Fixture {
    pub(crate) server: MatrixMockServer,
    _temp: Temp,
    uri: String,
    harness: [UrlParts; 1],
    key: StoreKey,
    pub(crate) dirs: AccountDirs,
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        let temp = Temp(std::env::temp_dir().join(format!("kyubi-t0-{}", uuid::Uuid::new_v4())));
        let acct = AcctId::new_random();
        let secrets = FileStore::new(&temp.0.join("secrets")).expect("fixture store");
        Self {
            uri: server.uri(),
            harness: [url_parts(&server.uri(), "harness").expect("the server's URL")],
            key: StoreKey::create(&secrets, acct).expect("store key"),
            dirs: AccountDirs::new(&temp.0.join("data"), &temp.0.join("cache"), acct),
            server,
            _temp: temp,
        }
    }

    pub(crate) fn spec(&self) -> ClientSpec<'_> {
        ClientSpec {
            key_exchange: kyubi_matrix::account::KeyExchange::default(),
            homeserver: &self.uri,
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
            backup_download: BackupDownload::Once,
            receive_from: ReceiveFrom::CrossSignedOrLegacy,
            send_to: SendTo::CrossSignedDevices,
            threading: Threading::Off,
            versions: Versions::Discover,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_keys_survive_the_move_into_encrypted_databases() {
    let fixture = Fixture::new().await;
    let Fixture {
        server, key, dirs, ..
    } = &fixture;

    // As kyubi built its client before: values encrypted, pages not.
    let before = {
        let store = SqliteStoreConfig::with_low_memory_config(&dirs.sdk).key(Some(key.as_bytes()));
        let cache = dirs.cache.clone();
        let client = server
            .client_builder()
            .unlogged()
            .on_builder(|b| b.sqlite_store_with_config_and_cache_path(store, Some(cache)))
            .build()
            .await;
        restore(&client).await;
        client
            .state_store()
            .set_custom_value(b"synthetic", b"a value".to_vec())
            .await
            .expect("the state store is written");
        make_room_keys(&client, 20).await;
        let before = held(&client).await;
        client.pause().await.expect("the stores close");
        before
    };
    assert_eq!(before.2.len(), 20);
    let files = databases(dirs);
    assert_eq!(files.len(), 4, "matrix-sdk has other databases than it had");
    assert!(files.iter().all(|file| is_plain(file)));

    // Kyubi's own beside them, the message index (D890).
    let mut all = files.clone();
    all.push(dirs.cache.join("messages.sqlite3"));
    all.sort();

    // Twice: as the databases are moved, and as they are found encrypted.
    for start in ["first", "second"] {
        let client = build_client(&fixture.spec())
            .await
            .expect("the client is built");
        restore(&client).await;
        assert_eq!(databases(dirs), all, "{start}");
        assert!(!all.iter().any(|file| is_plain(file)), "{start}");
        assert_eq!(held(&client).await, before, "{start}");
        // The stores' later connections open too.
        client.pause().await.expect("the stores close");
        client.resume().await.expect("they open again");
        assert_eq!(held(&client).await, before, "{start}");
        client.pause().await.expect("the stores close");
    }
}

/// Runs `sql` on each of `files`, which nobody else has open, and gives how
/// each gives space back then: 0 is not at all, and 2 is in steps.
fn vacuum_modes(files: &[PathBuf], key: &StoreKey, sql: &str) -> Vec<u8> {
    let key = PageKey::derive(key.as_bytes());
    let mode = |file: &PathBuf| {
        let dir = file.parent().expect("a directory");
        let _held = kyubi_sqlite::open(dir, &key).expect("the key is known");
        let connection = Connection::open(file).expect("the database opens");
        connection.execute_batch(sql).expect("it runs");
        connection
            .query_row("PRAGMA auto_vacuum", (), |row| row.get(0))
            .expect("the mode is read")
    };
    files.iter().map(mode).collect()
}

/// D1171: matrix-sdk 0.21 writes a database that an older one made once more,
/// so that it can shrink. That copy takes the database's place, so it has to
/// be encrypted and to hold everything.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_database_learns_to_shrink_and_stays_encrypted() {
    let fixture = Fixture::new().await;
    let Fixture { key, dirs, .. } = &fixture;
    let mut before = None;
    for start in ["first", "again", "once more"] {
        let client = build_client(&fixture.spec())
            .await
            .expect("the client is built");
        restore(&client).await;
        if before.is_none() {
            let value = b"a value".to_vec();
            let set = client.state_store().set_custom_value(b"synthetic", value);
            set.await.expect("the state store is written");
            make_room_keys(&client, 20).await;
            before = Some(held(&client).await);
        }
        assert_eq!(Some(held(&client).await), before, "{start}");
        client.pause().await.expect("the stores close");
        drop(client);

        let files: Vec<PathBuf> = databases(dirs)
            .into_iter()
            .filter(|file| !file.ends_with("messages.sqlite3"))
            .collect();
        assert_eq!(files.len(), 4, "{start}");
        assert_eq!(vacuum_modes(&files, key, ""), [2; 4], "{start}");
        assert!(!files.iter().any(|file| is_plain(file)), "{start}");
        let copies = [&dirs.sdk, &dirs.cache]
            .into_iter()
            .flat_map(|dir| std::fs::read_dir(dir).expect("the directory is read"))
            .filter(|entry| {
                let name = entry.as_ref().expect("an entry").file_name();
                name.to_string_lossy().contains("-vacuum")
            });
        assert_eq!(copies.count(), 0, "{start}");
        // As an older matrix-sdk made them.
        let older = "PRAGMA auto_vacuum = NONE; VACUUM";
        assert_eq!(vacuum_modes(&files, key, older), [0; 4], "{start}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_whose_database_is_gone_beside_a_copy_does_not_start() {
    let fixture = Fixture::new().await;
    let sdk = &fixture.dirs.sdk;
    let copy = sdk.join("matrix-sdk-crypto.sqlite3.sealing");
    std::fs::create_dir_all(sdk).expect("the directory is made");
    std::fs::write(&copy, b"all that is left").expect("a copy is there");
    let refused = build_client(&fixture.spec()).await;
    assert!(matches!(refused, Err(BuildError::DatabaseShut)));
    assert!(copy.exists());
    assert_eq!(databases(&fixture.dirs), Vec::<PathBuf>::new());
}
