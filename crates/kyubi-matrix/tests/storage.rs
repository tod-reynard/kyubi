// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's state at rest, against the file-backed fixture store and a
//! store with Windows Credential Manager's 2,560-byte limit. None of these
//! tests touches the OS keyring.

use std::path::PathBuf;
use std::sync::Mutex;

use kyubi_matrix::storage::{
    AccountBook, AcctId, BookError, DEFAULT_PROFILE, FileStore, NetworkPolicy, Registry,
    RegistryEntry, RegistryError, SecretName, SecretStore, SessionPlace, StateKey, StoreError,
    StoreKey, StoredSession, session,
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
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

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
            profile: "default".to_owned(),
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

/// D392: with the keys in a file that a passphrase opens, a session of any
/// size goes to `session.enc`, so a refreshed token leaves `keys.enc` as it
/// was; and what kyubi writes is the owner's alone.
#[test]
fn a_session_never_goes_into_the_keys_file() {
    let dir = scratch("keys-session");
    let quick = kyubi_matrix::storage::Stretch {
        m_kib: 16_384,
        passes: 1,
        lanes: 1,
    };
    let store =
        kyubi_matrix::storage::PassphraseStore::create_with(&dir, "seven paper cranes", quick)
            .unwrap();
    let acct = AcctId::new_random();
    let key = StoreKey::create(&store, acct).unwrap();
    let keys_file = dir.join(kyubi_matrix::storage::KEYS_FILE);
    let before = std::fs::read(&keys_file).unwrap();
    for size in [64, 3000] {
        assert_eq!(
            session::persist(&store, &dir, acct, &key, &session_with_token(size)).unwrap(),
            SessionPlace::File
        );
        assert!(session::load(&store, &dir, acct, &key).unwrap().is_some());
    }
    assert_eq!(std::fs::read(&keys_file).unwrap(), before);
    #[cfg(unix)]
    for file in [keys_file, session::session_path(&dir, acct)] {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(file).unwrap().permissions().mode();
        assert!(kyubi_core::storage::mode_acceptable(mode), "{mode:o}");
    }
    session::delete(&store, &dir, acct).unwrap();
    assert!(session::load(&store, &dir, acct, &key).unwrap().is_none());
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

/// The book a first start opens creates the state key; accounts added to
/// it get the core's labels and orders, in the window's profile, and are
/// in the sealed file when `add` returns (ST-6, ST-7, ST-8).
#[test]
fn the_account_book_labels_orders_and_seals_new_accounts() {
    let dir = scratch("book");
    let store = FileStore::new(&dir.join("credentials")).unwrap();
    let book = AccountBook::open(&store, &dir).unwrap();
    assert!(book.set_aside().is_none());
    assert!(StateKey::read(&store).unwrap().is_some());
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let first = book
        .add(
            a,
            "http://127.0.0.1:1",
            NetworkPolicy::Direct,
            DEFAULT_PROFILE,
        )
        .unwrap();
    let second = book
        .add(
            b,
            "http://127.0.0.1:1",
            NetworkPolicy::Direct,
            DEFAULT_PROFILE,
        )
        .unwrap();
    assert_eq!((first.label.as_str(), first.order), ("Account 1", 0));
    assert_eq!((second.label.as_str(), second.order), ("Account 2", 1));

    // Reopened with the same key, the registry holds both, in their profile.
    let reopened = AccountBook::open(&store, &dir).unwrap();
    let registry = reopened.registry().unwrap();
    assert_eq!(registry.accounts.len(), 2);
    assert!(registry.accounts.iter().all(|e| e.profile == "default"));
    assert_eq!(registry.accounts[0].acct, a);

    // A third account takes the next free number and order.
    let third = reopened
        .add(
            AcctId::new_random(),
            "http://127.0.0.1:1",
            NetworkPolicy::Direct,
            "default",
        )
        .unwrap();
    assert_eq!((third.label.as_str(), third.order), ("Account 3", 2));
    std::fs::remove_dir_all(dir).unwrap();
}

/// An account moved among those of its profile takes its place there and in
/// the sealed file, and no account of another profile changes (RA-10).
#[test]
fn an_account_is_moved_among_those_of_its_profile() {
    let dir = scratch("book-arrange");
    let store = FileStore::new(&dir.join("credentials")).unwrap();
    let book = AccountBook::open(&store, &dir).unwrap();
    let ids: Vec<AcctId> = (0..4).map(|_| AcctId::new_random()).collect();
    for (id, profile) in ids.iter().zip(["default", "work", "default", "default"]) {
        book.add(*id, "http://127.0.0.1:1", NetworkPolicy::Direct, profile)
            .unwrap();
    }
    let [a, other, b, c] = ids[..] else {
        unreachable!("four were added")
    };

    let placed = book.arrange(c, a).unwrap();
    assert_eq!(placed, Some(vec![(c, 0), (a, 2), (b, 3)]));
    let order_of = |book: &AccountBook, acct| {
        let accounts = book.registry().unwrap().accounts;
        accounts.iter().find(|e| e.acct == acct).unwrap().order
    };
    let reopened = AccountBook::open(&store, &dir).unwrap();
    assert_eq!(
        [c, a, b, other].map(|id| order_of(&reopened, id)),
        [0, 2, 3, 1]
    );

    // Another profile's account is no place to move to, nor is one that is
    // not there.
    assert_eq!(book.arrange(a, other).unwrap(), None);
    assert_eq!(book.arrange(a, AcctId::new_random()).unwrap(), None);
    assert_eq!(order_of(&book, a), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Without its state key, an existing registry is set aside untouched and
/// a fresh one started, never silently dropped (ST-8). A registry that is
/// there with its key but does not open is an error, never replaced.
#[test]
fn a_registry_without_its_key_is_set_aside_and_a_broken_one_is_refused() {
    let dir = scratch("book-aside");
    let store = FileStore::new(&dir.join("credentials")).unwrap();
    let book = AccountBook::open(&store, &dir).unwrap();
    book.add(
        AcctId::new_random(),
        "http://127.0.0.1:1",
        NetworkPolicy::Direct,
        "default",
    )
    .unwrap();
    let sealed = std::fs::read(dir.join("accounts.enc")).unwrap();

    let other = LimitedStore::default();
    let fresh = AccountBook::open(&other, &dir).unwrap();
    let aside = fresh.set_aside().expect("the old registry is set aside");
    assert_eq!(std::fs::read(aside).unwrap(), sealed);
    assert_eq!(fresh.registry().unwrap().accounts, Vec::new());

    // The original key now meets a registry sealed under the other key.
    fresh
        .add(
            AcctId::new_random(),
            "http://127.0.0.1:1",
            NetworkPolicy::Direct,
            "default",
        )
        .unwrap();
    assert!(matches!(
        AccountBook::open(&store, &dir),
        Err(BookError::Registry(RegistryError::Unreadable))
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A command that edits what is there makes nothing where there is nothing,
/// and leaves a registry whose key is missing where the app finds it (D623).
#[test]
fn a_book_opened_for_a_command_makes_and_moves_nothing() {
    let dir = scratch("book-existing");
    let store = LimitedStore::default();
    assert!(AccountBook::open_existing(&store, &dir).unwrap().is_none());
    assert!(StateKey::read(&store).unwrap().is_none());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    AccountBook::open(&store, &dir)
        .unwrap()
        .add(
            AcctId::new_random(),
            "https://hs.test",
            NetworkPolicy::Direct,
            DEFAULT_PROFILE,
        )
        .unwrap();
    let there = AccountBook::open_existing(&store, &dir).unwrap().unwrap();
    assert_eq!(there.registry().unwrap().accounts.len(), 1);
    let sealed = std::fs::read(dir.join("accounts.enc")).unwrap();
    let other = LimitedStore::default();
    assert!(matches!(
        AccountBook::open_existing(&other, &dir),
        Err(BookError::NoKey)
    ));
    assert!(StateKey::read(&other).unwrap().is_none());
    assert_eq!(std::fs::read(dir.join("accounts.enc")).unwrap(), sealed);
    std::fs::remove_dir_all(dir).unwrap();
}

/// ST-18 (bug B65): with the harness's fixture store and no key in it, a
/// registry in the directory was sealed elsewhere. Opening refuses, moves
/// and creates nothing, and does so again.
#[test]
fn a_registry_the_harness_did_not_write_is_left_as_it_is() {
    let dir = scratch("book-harness");
    let data = dir.join("data");
    let keyring = LimitedStore::default();
    std::fs::create_dir_all(&data).unwrap();
    AccountBook::open(&keyring, &data)
        .unwrap()
        .add(
            AcctId::new_random(),
            "https://hs.test",
            NetworkPolicy::Direct,
            DEFAULT_PROFILE,
        )
        .unwrap();
    let sealed = std::fs::read(data.join("accounts.enc")).unwrap();
    let fixture = FileStore::at(&data.join("fixture-secrets"));
    for _ in 0..2 {
        assert!(matches!(
            AccountBook::open(&fixture, &data),
            Err(BookError::NotThisStores)
        ));
        let names: Vec<_> = std::fs::read_dir(&data)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["accounts.enc"]);
        assert_eq!(std::fs::read(data.join("accounts.enc")).unwrap(), sealed);
    }
    // The run that holds the key still reads its account.
    let book = AccountBook::open(&keyring, &data).unwrap();
    assert_eq!(book.registry().unwrap().accounts.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The digit of a mode for one class, as `ls -l` groups the nine permission
/// bits: `class` 2 is the owner's, 1 the group's and 0 everyone else's.
fn class_digit(mode: u32, class: u32) -> u32 {
    (mode / 8_u32.pow(class)) % 8
}

/// ST-11 and ST-12, against a rule written apart from the core's
/// (`kyubi_core::storage::mode_acceptable`, which the startup check of a
/// store's directory is to ask): a mode is acceptable exactly when the
/// group's digit and everyone else's are both 0, whatever the owner's digit,
/// the set-user-ID, set-group-ID and sticky bits and the file-type bits say.
/// Every mode of twelve bits is tried under each kind of file.
#[test]
fn st11_a_mode_is_acceptable_exactly_when_only_the_owner_has_a_bit() {
    use kyubi_core::storage::{mode_acceptable, mode_refusals};

    // `S_IFDIR`, `S_IFREG`, `S_IFLNK` and no type at all.
    let kinds: [u32; 4] = [0o040_000, 0o100_000, 0o120_000, 0];
    for kind in kinds {
        for bits in 0..=0o7777_u32 {
            let mode = kind | bits;
            let group = class_digit(bits, 1) != 0;
            let world = class_digit(bits, 0) != 0;
            let refusals = mode_refusals(mode);
            assert_eq!(refusals.group, group, "{mode:o}");
            assert_eq!(refusals.world, world, "{mode:o}");
            assert_eq!(mode_acceptable(mode), !group && !world, "{mode:o}");
        }
    }
    // The modes kyubi creates its directories and files with.
    assert!(mode_acceptable(0o700));
    assert!(mode_acceptable(0o600));
    // What a default umask leaves, and one bit of each class.
    for refused in [0o755, 0o750, 0o644, 0o640, 0o710, 0o701, 0o720, 0o702] {
        assert!(!mode_acceptable(refused), "{refused:o}");
    }
    // The largest number is read like any other.
    assert!(!mode_acceptable(u32::MAX));
    assert!(mode_acceptable(!0o077_u32));
}
