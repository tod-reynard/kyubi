// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's state at rest, against the file-backed fixture store and a
//! store with Windows Credential Manager's 2,560-byte limit. None of these
//! tests touches the OS keyring.

use std::path::PathBuf;
use std::sync::Mutex;

use kyubi_matrix::storage::{
    AcctId, FileStore, NetworkPolicy, Registry, RegistryEntry, RegistryError, SecretName,
    SecretStore, SessionPlace, StateKey, StoreError, StoreKey, StoredSession, session,
};
use matrix_sdk::SessionMeta;
use matrix_sdk::authentication::SessionTokens;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{owned_device_id, owned_user_id};
use zeroize::Zeroizing;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kyubi-matrix-{name}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("the scratch directory should be created");
    dir
}

/// An in-memory store that refuses values over Windows Credential
/// Manager's limit, as windows-native-keyring-store 1.1.0's
/// `validate_secret` does.
#[derive(Default)]
struct LimitedStore {
    entries: Mutex<Vec<(String, Vec<u8>)>>,
}

const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 2560;

impl SecretStore for LimitedStore {
    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let entries = self.entries.lock().map_err(|_poison| StoreError::BadName)?;
        Ok(entries
            .iter()
            .find(|(n, _)| *n == name.user())
            .map(|(_, v)| Zeroizing::new(v.clone())))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        if value.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE {
            return Err(StoreError::TooLarge);
        }
        let mut entries = self.entries.lock().map_err(|_poison| StoreError::BadName)?;
        entries.retain(|(n, _)| *n != name.user());
        entries.push((name.user(), value.to_vec()));
        Ok(())
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.entries
            .lock()
            .map_err(|_poison| StoreError::BadName)?
            .retain(|(n, _)| *n != name.user());
        Ok(())
    }
}

fn session_with_token(len: usize) -> StoredSession {
    StoredSession::Matrix(MatrixSession {
        meta: SessionMeta {
            user_id: owned_user_id!("@someone:example.org"),
            device_id: owned_device_id!("ABCDEFGHIJ"),
        },
        tokens: SessionTokens {
            access_token: "a".repeat(len),
            refresh_token: Some("r".repeat(32)),
        },
    })
}

#[test]
fn entry_names_are_service_kyubi_and_acct_ids_only() {
    let acct = AcctId::parse("acct-6f0c1c3e-8a4e-4c55-9d4e-2b6f6b2c9a10").unwrap();
    assert_eq!(kyubi_matrix::storage::KEYRING_SERVICE, "kyubi");
    assert_eq!(
        SecretName::StoreKey(acct).user(),
        "acct-6f0c1c3e-8a4e-4c55-9d4e-2b6f6b2c9a10/store-key"
    );
    assert_eq!(
        SecretName::Session(acct).user(),
        "acct-6f0c1c3e-8a4e-4c55-9d4e-2b6f6b2c9a10/session"
    );
    assert_eq!(SecretName::StateKey.user(), "app/state-key");
    assert_eq!(
        acct.to_string(),
        "acct-6f0c1c3e-8a4e-4c55-9d4e-2b6f6b2c9a10"
    );
    assert!(matches!(
        AcctId::parse("6f0c1c3e-8a4e-4c55-9d4e-2b6f6b2c9a10"),
        Err(StoreError::BadName)
    ));
}

#[test]
fn store_keys_are_random_32_bytes_per_account_and_read_back() {
    let dir = scratch("keys");
    let store = FileStore::new(&dir.join("credentials")).unwrap();
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    assert!(StoreKey::read(&store, a).unwrap().is_none());
    let key_a = StoreKey::create(&store, a).unwrap();
    let key_b = StoreKey::create(&store, b).unwrap();
    assert_ne!(key_a.as_bytes(), key_b.as_bytes());
    assert_ne!(key_a.as_bytes(), &[0u8; 32]);
    let read = StoreKey::read(&store, a).unwrap().unwrap();
    assert_eq!(read.as_bytes(), key_a.as_bytes());
    assert_eq!(format!("{read:?}"), "StoreKey(..)");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_registry_round_trips_sealed_and_never_in_plain_text() {
    let dir = scratch("registry");
    let store = FileStore::new(&dir.join("credentials")).unwrap();
    let key = StateKey::create(&store).unwrap();
    assert!(Registry::load(&dir, &key).unwrap().is_none());
    let registry = Registry {
        accounts: vec![RegistryEntry {
            acct: AcctId::new_random(),
            label: "Account 1".to_owned(),
            homeserver: "https://matrix.example.org".to_owned(),
            network: NetworkPolicy::TorExternal {
                external_socks: "socks5h://127.0.0.1:9050".to_owned(),
            },
            order: 0,
            enabled: true,
        }],
    };
    registry.save(&dir, &key).unwrap();
    let raw = std::fs::read(dir.join("accounts.enc")).unwrap();
    assert!(raw.starts_with(b"KYS1"));
    for needle in [&b"example"[..], b"Account", b"acct-", b"9050"] {
        assert!(!raw.windows(needle.len()).any(|w| w == needle));
    }
    assert_eq!(Registry::load(&dir, &key).unwrap(), Some(registry.clone()));

    // A second save writes a fresh nonce: the file changes, the contents do not.
    registry.save(&dir, &key).unwrap();
    assert_ne!(std::fs::read(dir.join("accounts.enc")).unwrap(), raw);

    // Under another state key the registry is unreadable, never empty.
    let other = StateKey::create(&FileStore::new(&dir.join("other")).unwrap()).unwrap();
    assert!(matches!(
        Registry::load(&dir, &other),
        Err(RegistryError::Unreadable)
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_session_that_fits_goes_to_the_keyring_and_a_larger_one_to_session_enc() {
    let dir = scratch("session");
    let store = LimitedStore::default();
    let acct = AcctId::new_random();
    let key = StoreKey::create(&store, acct).unwrap();
    let file = session::session_path(&dir, acct);

    let small = session_with_token(64);
    assert!(small.to_bytes().unwrap().len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE);
    assert_eq!(
        session::persist(&store, &dir, acct, &key, &small).unwrap(),
        SessionPlace::Keyring
    );
    assert!(!file.exists());
    assert!(session::load(&store, &dir, acct, &key).unwrap().is_some());

    let large = session_with_token(3000);
    assert_eq!(
        session::persist(&store, &dir, acct, &key, &large).unwrap(),
        SessionPlace::File
    );
    assert!(file.exists());
    assert!(store.get(SecretName::Session(acct)).unwrap().is_none());
    let raw = std::fs::read(&file).unwrap();
    assert!(!raw.windows(8).any(|w| w == b"aaaaaaaa"));
    let StoredSession::Matrix(loaded) = session::load(&store, &dir, acct, &key).unwrap().unwrap()
    else {
        panic!("the stored kind should be matrix");
    };
    assert_eq!(loaded.tokens.access_token.len(), 3000);

    // Back under the limit, the session returns to the keyring and the file goes.
    session::persist(&store, &dir, acct, &key, &small).unwrap();
    assert!(!file.exists());
    session::delete(&store, &dir, acct).unwrap();
    assert!(session::load(&store, &dir, acct, &key).unwrap().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stored_sessions_carry_a_kind_tag_and_hide_tokens_from_debug() {
    let bytes = session_with_token(16).to_bytes().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["kind"], "matrix");
    assert!(json["session"]["access_token"].is_string());
    assert_eq!(
        format!("{:?}", session_with_token(16)),
        "StoredSession::Matrix(..)"
    );
}
