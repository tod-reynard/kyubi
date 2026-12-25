// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The refreshed session an account's actor writes, through a running
//! actor against `MatrixMockServer` (accounts-and-crypto.md, Token refresh
//! and server-side sign-out): which tokens end up in the secret store, and
//! that a stopped actor writes nothing more.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{self, AccountHandle as _, Command, SessionWriter};
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, Threading, Versions, build_client,
    url_parts,
};
use kyubi_matrix::storage::{
    AcctId, FileStore, NetworkPolicy, SecretName, SecretStore, StoreError, StoreKey, StoredSession,
    session,
};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{owned_device_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{SessionMeta, SessionTokens};
use zeroize::Zeroizing;

/// A secret store whose writes of a session say that they began and then
/// wait to be let go, as a locked keyring makes them.
struct Held {
    inner: FileStore,
    began: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
}

impl Held {
    fn wait(&self) {
        let _told = self.began.lock().expect("one writer").send(());
        self.go
            .lock()
            .expect("one writer")
            .recv_timeout(Duration::from_secs(60))
            .expect("the test lets the write go");
    }
}

impl SecretStore for Held {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        self.inner.get(name)
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        if matches!(name, SecretName::Session(_)) {
            self.wait();
        }
        self.inner.set(name, value)
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.inner.delete(name)
    }
}

/// An actor is stopped while it writes a refreshed session, after two more
/// refreshes: the stop is answered only once the newest tokens are written,
/// so a removal that deletes the account's secrets next is the last to
/// touch them, and a quit loses no refresh token.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_waits_for_the_session_being_written() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "0" }))
        .mount()
        .await;
    for (old, access, new) in [("R0", "A1", "R1"), ("R1", "A2", "R2"), ("R2", "A3", "R3")] {
        server
            .mock_refresh(Some(old))
            .ok_with_both_tokens(access, new)
            .mount()
            .await;
    }

    let acct = AcctId::new_random();
    let dir = std::env::temp_dir().join(format!("kyubi-session-{}", uuid::Uuid::new_v4().simple()));
    let inner = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&inner, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let client = build_client(&ClientSpec {
        homeserver: &uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &[url_parts(&uri, "harness").expect("harness URL")],
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: BackupDownload::Once,
        receive_from: ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: Threading::Off,
        versions: Versions::Discover,
    })
    .await
    .expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:hs.test").to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "A0".to_owned(),
                refresh_token: Some("R0".to_owned()),
            },
        })
        .await
        .expect("restore");

    let (began, begun) = channel();
    let (go, held) = channel();
    let store: Arc<dyn SecretStore> = Arc::new(Held {
        inner,
        began: Mutex::new(began),
        go: Mutex::new(held),
    });
    let key = Arc::new(key);
    let writer = SessionWriter {
        store: Arc::clone(&store),
        data: dir.join("data"),
        acct,
        key: Arc::clone(&key),
    };
    let (handle, _events) = actor::start(acct, client.clone(), writer)
        .await
        .expect("the actor starts");

    let auth = client.matrix_auth();
    auth.refresh_access_token()
        .await
        .expect("the first refresh");
    let begun = tokio::task::spawn_blocking(move || {
        begun
            .recv_timeout(Duration::from_secs(30))
            .expect("the first write begins");
        begun
    })
    .await
    .expect("the wait");
    auth.refresh_access_token()
        .await
        .expect("the second refresh");
    auth.refresh_access_token()
        .await
        .expect("the third refresh");

    let (done, mut stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    assert!(
        tokio::time::timeout(Duration::from_secs(1), &mut stopped)
            .await
            .is_err(),
        "the stop is not answered while a session is being written"
    );
    // The first write, the one for the change the channel lost, and the one
    // for the change it kept.
    for _ in 0..3 {
        go.send(()).expect("the store waits");
    }
    tokio::time::timeout(Duration::from_secs(30), stopped)
        .await
        .expect("the stop within the time")
        .expect("the actor stopped");
    assert_eq!(begun.try_iter().count(), 2, "the writes after the first");
    let Some(StoredSession::Matrix(saved)) =
        session::load(store.as_ref(), &dir.join("data"), acct, &key).expect("load")
    else {
        unreachable!("a Matrix session was written");
    };
    assert_eq!(saved.tokens.access_token, "A3");
    assert_eq!(saved.tokens.refresh_token.as_deref(), Some("R3"));
    let _removed = std::fs::remove_dir_all(dir);
}
