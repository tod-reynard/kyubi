// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moves of the keys on a real disk, against a keyring in memory that can
//! fail at any of its calls (D634). Whatever is cut short, the next start
//! has to find every key and every session.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;
use crate::storage::key_file::key_file_exists;
use crate::storage::sealed::read_sealed;
use kyubi_core::storage::SecretStore as Kind;

const PASSPHRASE: &str = "seven paper cranes";
const QUICK: Stretch = Stretch {
    m_kib: 16_384,
    passes: 1,
    lanes: 1,
};

/// A directory of its own, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-key-move-{}", AcctId::new_random()));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// A keyring in memory, which fails from its `fails_at`th change on.
struct Keyring {
    held: Mutex<BTreeMap<String, Vec<u8>>>,
    changes: AtomicUsize,
    fails_at: AtomicUsize,
}

impl Keyring {
    fn new() -> Self {
        Self {
            held: Mutex::default(),
            changes: AtomicUsize::new(0),
            fails_at: AtomicUsize::new(usize::MAX),
        }
    }

    fn failing_at(&self, n: usize) {
        self.changes.store(0, Ordering::Relaxed);
        self.fails_at.store(n, Ordering::Relaxed);
    }

    fn change(&self) -> Result<(), StoreError> {
        let n = self.changes.fetch_add(1, Ordering::Relaxed);
        if n >= self.fails_at.load(Ordering::Relaxed) {
            return Err(StoreError::Unavailable(keyring_core::Error::NoDefaultStore));
        }
        Ok(())
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.held.lock().expect("no test panicked with it")
    }

    fn names(&self) -> Vec<String> {
        self.held().keys().cloned().collect()
    }
}

impl SecretStore for Keyring {
    fn kind(&self) -> Kind {
        Kind::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        Ok(self.held().get(&name.user()).cloned().map(Zeroizing::new))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.change()?;
        let _before = self.held().insert(name.user(), value.to_vec());
        Ok(())
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.change()?;
        let _gone = self.held().remove(&name.user());
        Ok(())
    }
}

/// An installation with two accounts, the first with a session.
struct Installation {
    dir: TempDir,
    keyring: Keyring,
    accounts: [AcctId; 2],
}

const STATE: [u8; 32] = [7; 32];
const STORES: [[u8; 32]; 2] = [[1; 32], [2; 32]];
const SESSION: &[u8] = b"a session";

fn installation() -> Installation {
    let keyring = Keyring::new();
    let accounts = [AcctId::new_random(), AcctId::new_random()];
    let set = |name, value: &[u8]| keyring.set(name, value).expect("the keyring takes it");
    set(SecretName::StateKey, &STATE);
    set(SecretName::StoreKey(accounts[0]), &STORES[0]);
    set(SecretName::StoreKey(accounts[1]), &STORES[1]);
    set(SecretName::Session(accounts[0]), SESSION);
    let dir = TempDir::new();
    let state = StateKey::read(&keyring)
        .expect("read")
        .expect("a state key");
    let entry = |acct| crate::storage::RegistryEntry {
        acct,
        label: "Account".to_owned(),
        homeserver: "https://example.org".to_owned(),
        network: crate::storage::NetworkPolicy::Direct,
        order: 0,
        enabled: true,
        profile: "default".to_owned(),
    };
    let registry = Registry {
        accounts: accounts.map(entry).to_vec(),
    };
    registry.save(&dir.0, &state).expect("a registry");
    Installation {
        dir,
        keyring,
        accounts,
    }
}

impl Installation {
    fn data(&self) -> &Path {
        &self.dir.0
    }

    fn lock(&self) -> Result<(), MoveError> {
        to_passphrase(
            &self.keyring,
            self.data(),
            &self.accounts,
            PASSPHRASE.into(),
            QUICK,
        )
    }

    fn open(&self) -> PassphraseStore {
        PassphraseStore::open(self.data(), PASSPHRASE).expect("the passphrase opens it")
    }

    /// What a start finds, wherever the keys are: the key file counts where
    /// there is one (ST-19).
    fn assert_whole(&self) {
        let file = key_file_exists(self.data())
            .expect("looked")
            .then(|| self.open());
        let store: &dyn SecretStore = match &file {
            Some(store) => store,
            None => &self.keyring,
        };
        let get = |name| store.get(name).expect("read").map(|v| v.to_vec());
        assert_eq!(get(SecretName::StateKey), Some(STATE.to_vec()));
        for (acct, key) in self.accounts.iter().zip(STORES) {
            assert_eq!(get(SecretName::StoreKey(*acct)), Some(key.to_vec()));
        }
        let session = get(SecretName::Session(self.accounts[0])).or_else(|| {
            read_sealed(
                &session_path(self.data(), self.accounts[0]),
                &STORES[0],
                Purpose::Session,
            )
            .expect("the session's file opens")
            .map(|v| v.to_vec())
        });
        assert_eq!(session.as_deref(), Some(SESSION));
    }
}

/// There and back, with what each start does in between.
#[test]
fn the_keys_go_to_a_passphrase_and_back() {
    let made = installation();
    made.lock().expect("moved");
    made.assert_whole();
    let store = made.open();
    assert_eq!(
        forget(&store, &made.keyring, made.data()).expect("forgotten"),
        3
    );
    assert!(made.keyring.names().is_empty(), "nothing is left there");
    made.assert_whole();

    to_keyring(&store, &made.keyring, made.data()).expect("moved back");
    assert!(!key_file_exists(made.data()).expect("looked"));
    made.assert_whole();
    // The same run looks again, and must not take what is the only copy.
    assert_eq!(
        forget(&store, &made.keyring, made.data()).expect("asked"),
        0
    );
    made.assert_whole();
}

/// Whatever call of the keyring fails, and whichever way the keys go, the
/// next start finds everything, and the move can be made again.
#[test]
fn a_move_cut_short_loses_nothing() {
    for n in 0..8 {
        let made = installation();
        made.lock()
            .expect("the way there writes nothing to the keyring");
        let store = made.open();
        made.keyring.failing_at(n);
        let first = forget(&store, &made.keyring, made.data());
        made.assert_whole();
        made.keyring.failing_at(n);
        let back = to_keyring(&store, &made.keyring, made.data());
        made.assert_whole();
        made.keyring.failing_at(usize::MAX);
        if back.is_err() {
            to_keyring(&store, &made.keyring, made.data())
                .unwrap_or_else(|e| panic!("again after {n} ({first:?}): {e}"));
            made.assert_whole();
        }
    }
}

/// A session in the keyring from before the passphrase does not come back
/// over the newer one.
#[test]
fn an_older_session_does_not_come_back() {
    let made = installation();
    made.lock().expect("moved");
    write_sealed(
        &session_path(made.data(), made.accounts[0]),
        &STORES[0],
        Purpose::Session,
        b"a newer one",
    )
    .expect("a refreshed session");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("moved back");
    let name = SecretName::Session(made.accounts[0]);
    assert!(made.keyring.get(name).expect("read").is_none());
}

/// A keyring with another installation's state key is left alone.
#[test]
fn anothers_keys_are_not_written_over() {
    let made = installation();
    made.lock().expect("moved");
    let set = made.keyring.set(SecretName::StateKey, &[9; 32]);
    set.expect("another's key");
    let refused = to_keyring(&made.open(), &made.keyring, made.data());
    assert!(
        matches!(
            refused,
            Err(MoveError::Refused(KeyMoveRefusal::AnothersKeys))
        ),
        "{refused:?}"
    );
    made.assert_whole();
}

fn week_ago(file: &Path) {
    std::fs::File::options()
        .write(true)
        .open(file)
        .and_then(|f| f.set_modified(SystemTime::now() - Duration::from_hours(7 * 24 + 1)))
        .expect("a week passes");
}

/// A second move to a passphrase: the first one's file stays until the new
/// one has opened, holds everything, and a week is over.
#[test]
fn an_old_file_outlives_a_new_one_nobody_opened() {
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let old = made.data().join(OLD_KEYS_FILE);
    week_ago(&old);
    made.lock().expect("moved again");
    let step = see_to_old_file(Some(&made.keyring), made.data()).expect("looked");
    assert_eq!(step, OldFileStep::Nothing);
    let store = made.open();
    let _gone = forget(&store, &made.keyring, made.data()).expect("forgotten");
    assert!(!old.exists(), "the new one opened");
    assert!(!forgetting_owed(made.data()));
    made.assert_whole();
}

/// While the old file is kept, so is a refreshed session beside it, or a
/// keyring that forgot would cost the sign-in.
#[test]
fn a_refreshed_session_is_kept_beside_the_old_file() {
    use crate::storage::session;
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let acct = made.accounts[0];
    let store_key = StoreKey::read(&made.keyring, acct)
        .expect("read")
        .expect("it");
    let refreshed: session::StoredSession = serde_json::from_value(serde_json::json!({
        "kind": "matrix",
        "session": {
            "user_id": "@a:example.org",
            "device_id": "ADEVICE",
            "access_token": "refreshed",
        }
    }))
    .expect("a session");
    session::persist(&made.keyring, made.data(), acct, &store_key, &refreshed).expect("kept");
    made.keyring.held().clear();
    let step = see_to_old_file(Some(&made.keyring), made.data()).expect("looked");
    assert_eq!(step, OldFileStep::PutBack);
    let found = session::load(&made.open(), made.data(), acct, &store_key).expect("read");
    assert!(found.is_some(), "still signed in");
}

/// ST-30 on the disk: a keyring that forgot brings the file back, one that
/// kept the keys for a week lets it go.
#[test]
fn the_old_file_comes_back_or_goes() {
    let moved = || {
        let made = installation();
        made.lock().expect("moved");
        let store = made.open();
        let _gone = forget(&store, &made.keyring, made.data()).expect("forgotten");
        to_keyring(&store, &made.keyring, made.data()).expect("moved back");
        made
    };
    let look =
        |made: &Installation| see_to_old_file(Some(&made.keyring), made.data()).expect("looked");

    let kept = moved();
    assert_eq!(look(&kept), OldFileStep::Nothing);
    let old = kept.data().join(OLD_KEYS_FILE);
    week_ago(&old);
    assert_eq!(look(&kept), OldFileStep::Delete);
    assert!(!old.exists());
    kept.assert_whole();

    // The state key alone is not enough: an account's own may be missing.
    let partly = moved();
    let gone = SecretName::StoreKey(partly.accounts[1]);
    let lost = partly.keyring.get(gone).expect("read").expect("a key");
    partly.keyring.delete(gone).expect("forgotten");
    let old = partly.data().join(OLD_KEYS_FILE);
    week_ago(&old);
    assert_eq!(look(&partly), OldFileStep::Nothing);
    partly.keyring.set(gone, &lost).expect("back");
    assert_eq!(look(&partly), OldFileStep::Delete);

    // Nor is a state key that opens nothing here.
    let other = moved();
    let another = other.keyring.set(SecretName::StateKey, &[9; 32]);
    another.expect("another's");
    week_ago(&other.data().join(OLD_KEYS_FILE));
    assert_eq!(look(&other), OldFileStep::PutBack);
    other.assert_whole();

    let forgot = moved();
    forgot.keyring.held().clear();
    assert_eq!(look(&forgot), OldFileStep::PutBack);
    forgot.assert_whole();

    let shut = moved();
    let step = see_to_old_file(None, shut.data()).expect("looked");
    assert_eq!(step, OldFileStep::PutBack, "no keyring opens");
    shut.assert_whole();
}

/// Starting over moves all that the passphrase locks, and leaves the rest.
#[test]
fn a_lost_passphrase_puts_the_accounts_aside() {
    let made = installation();
    made.lock().expect("moved");
    std::fs::create_dir(made.data().join("tor")).expect("another folder");
    let folder = put_aside(made.data()).expect("put aside");
    for name in ["accounts", "accounts.enc", KEYS_FILE] {
        assert!(!made.data().join(name).exists(), "{name}");
        assert!(made.data().join(&folder).join(name).exists(), "{name}");
    }
    assert!(made.data().join("tor").exists());
    let again = PassphraseStore::open(&made.data().join(&folder), PASSPHRASE);
    assert_eq!(
        again.expect("it still opens").keys().state.as_slice(),
        STATE
    );
}
