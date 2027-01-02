// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moves of the keys on a real disk, against a keyring in memory that can
//! fail at any of its calls (D634). Whatever is cut short, the next start
//! has to find every key and every session.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use super::*;
use crate::storage::key_file::key_file_exists;
use crate::storage::sealed::read_sealed;
use kyubi_core::storage::SecretStore as Kind;
use zeroize::Zeroizing;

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

/// A keyring in memory, which fails from its `fails_at`th change on, or at
/// every look while it is `shut`.
struct Keyring {
    held: Mutex<BTreeMap<String, Vec<u8>>>,
    changes: AtomicUsize,
    fails_at: AtomicUsize,
    shut: AtomicBool,
    /// What happens while it asks the user at the next look.
    asking: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Keyring {
    fn new() -> Self {
        Self {
            held: Mutex::default(),
            changes: AtomicUsize::new(0),
            fails_at: AtomicUsize::new(usize::MAX),
            shut: AtomicBool::new(false),
            asking: Mutex::default(),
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

    fn ask(&self) {
        let asking = self.asking.lock().expect("no test panicked with it").take();
        if let Some(asking) = asking {
            asking();
        }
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
        self.ask();
        if self.shut.load(Ordering::Relaxed) {
            return Err(StoreError::Unavailable(keyring_core::Error::NoDefaultStore));
        }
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
/// one has opened, and then goes at once, for it may open with a passphrase
/// that was given up. It is asked about at every start, not only while the
/// keyring still has copies.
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
    assert!(old.exists() && !forgetting_owed(made.data()));

    // One that lacks an account's key does not replace it.
    let gone = SecretName::StoreKey(made.accounts[1]);
    store.delete(gone).expect("lost");
    let step = see_to_old_file_beside(&made.open(), made.data()).expect("looked");
    assert_eq!(step, OldFileStep::Nothing);
    store.set(gone, &STORES[1]).expect("back");

    // Nor does one that another kyubi has changed since it was opened.
    let earlier = made.open();
    let new = SecretName::StoreKey(AcctId::new_random());
    store.set(new, &[5; 32]).expect("added");
    let step = see_to_old_file_beside(&earlier, made.data()).expect("looked");
    assert_eq!(step, OldFileStep::Nothing);

    let step = see_to_old_file_beside(&made.open(), made.data()).expect("looked");
    assert_eq!(step, OldFileStep::Delete);
    assert!(!old.exists());
    made.assert_whole();
}

/// A keyring that does not answer has not said that the keys are gone: they
/// are asked for again until it has.
#[test]
fn a_keyring_that_does_not_answer_is_asked_again() {
    let made = installation();
    made.lock().expect("moved");
    let store = made.open();
    made.keyring.shut.store(true, Ordering::Relaxed);
    let _error = forget(&store, &made.keyring, made.data()).expect_err("no answer");
    assert!(forgetting_owed(made.data()));
    made.keyring.shut.store(false, Ordering::Relaxed);
    for fails_at in 0..4 {
        made.keyring.failing_at(fails_at);
        let _error = forget(&store, &made.keyring, made.data());
        assert!(made.keyring.names().is_empty() || forgetting_owed(made.data()));
        made.assert_whole();
    }
    made.keyring.failing_at(usize::MAX);
    let _gone = forget(&store, &made.keyring, made.data()).expect("forgotten");
    assert!(made.keyring.names().is_empty() && !forgetting_owed(made.data()));
    made.assert_whole();
}

/// Nothing goes while the file on the disk is not the one that was opened.
#[test]
fn copies_stay_while_the_key_file_is_another() {
    let made = installation();
    made.lock().expect("moved");
    let earlier = made.open();
    let new = SecretName::StoreKey(AcctId::new_random());
    made.open().set(new, &[5; 32]).expect("added");
    let before = made.keyring.names();
    assert_eq!(forget(&earlier, &made.keyring, made.data()).ok(), Some(0));
    assert_eq!(made.keyring.names(), before);
    assert!(forgetting_owed(made.data()));
    std::fs::remove_file(made.data().join(KEYS_FILE)).expect("gone");
    let _error = forget(&earlier, &made.keyring, made.data()).expect_err("no file");
    assert_eq!(made.keyring.names(), before);
}

/// The keyring may ask the user for its password for as long as they like:
/// an account that signs in meanwhile gets its key stored.
#[test]
fn an_account_is_added_while_the_keyring_asks() {
    let made = installation();
    made.lock().expect("moved");
    let store = Arc::new(made.open());
    let new = SecretName::StoreKey(AcctId::new_random());
    let (added, waits) = mpsc::channel();
    let adding = Arc::clone(&store);
    *made.keyring.asking.lock().expect("nobody has it") = Some(Box::new(move || {
        let _thread = std::thread::spawn(move || {
            let _sent = added.send(adding.set(new, &[5; 32]).is_ok());
        });
        // Were it to wait for the keyring, this would end with an error.
        let stored = waits.recv_timeout(Duration::from_secs(20));
        assert_eq!(stored, Ok(true), "stored while the keyring asks");
    }));
    let _gone = forget(&store, &made.keyring, made.data()).expect("forgotten");
    assert_eq!(made.keyring.names(), Vec::<String>::new());
    assert!(made.open().get(new).expect("read").is_some());
    made.assert_whole();
}

/// Storing a key and forgetting the copies take the same two locks, in the
/// same order.
#[test]
fn storing_and_forgetting_do_not_wait_for_each_other() {
    let made = installation();
    made.lock().expect("moved");
    let store = Arc::new(made.open());
    let (done, waits) = mpsc::channel();
    let adding = Arc::clone(&store);
    let _thread = std::thread::spawn(move || {
        for n in 0..200 {
            let name = SecretName::StoreKey(AcctId::new_random());
            adding.set(name, &[n; 32]).expect("stored");
        }
        let _sent = done.send(());
    });
    while waits.try_recv().is_err() {
        let _step = see_to_old_file_beside(&store, made.data());
        std::fs::write(made.data().join(OWED_FILE), []).expect("owed again");
        let _gone = forget(&store, &made.keyring, made.data()).expect("forgotten");
    }
    made.assert_whole();
}

/// An old file that is kept because the keyring lost an account's key has the
/// only copy of it, and a later move to the keyring leaves it alone.
#[test]
fn a_kept_old_file_is_not_written_over() {
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let lost = SecretName::StoreKey(made.accounts[1]);
    made.keyring.delete(lost).expect("the keyring lost it");
    made.lock().expect("moved again");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("and back");
    let kept = std::fs::read_dir(made.data())
        .expect("listed")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("keys.enc.old."))
        })
        .expect("the first file");
    let aside = made.data().join("aside");
    std::fs::create_dir(&aside).expect("a folder");
    std::fs::rename(kept, aside.join(KEYS_FILE)).expect("moved");
    let first = PassphraseStore::open(&aside, PASSPHRASE).expect("it opens");
    assert!(first.get(lost).expect("read").is_some());
}

/// The user can go back to the old file with its own passphrase alone, which
/// opens every key it had, and never over a key file that is there. Whatever
/// does not open leaves the keys to the keyring (B1050).
#[test]
fn the_earlier_passphrase_goes_back_to_the_old_file() {
    let made = installation();
    let back = |passphrase: &str| go_back(made.data(), passphrase.into());
    let nothing = back(PASSPHRASE).expect_err("there is no old file");
    assert!(matches!(nothing, KeyFileError::Io(..)));
    made.lock().expect("moved");
    let in_use = back(PASSPHRASE).expect_err("there is a key file");
    assert!(matches!(in_use, KeyFileError::Exists));
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");

    let stays = || old_file_left(made.data()) && !key_file_exists(made.data()).expect("looked");
    let wrong = back("not that one").expect_err("another passphrase");
    assert!(matches!(wrong, KeyFileError::Closed) && stays());
    let old = made.data().join(OLD_KEYS_FILE);
    let whole = std::fs::read(&old).expect("read");
    std::fs::write(&old, &whole[..20]).expect("cut");
    let damaged = back(PASSPHRASE).expect_err("a damaged file");
    assert!(matches!(damaged, KeyFileError::Damaged) && stays());
    std::fs::write(&old, &whole).expect("whole again");

    let store = back(PASSPHRASE).expect("it opens");
    for acct in &made.accounts {
        let key = store.get(SecretName::StoreKey(*acct)).expect("read");
        assert!(key.is_some());
    }
    assert!(!old_file_left(made.data()));
    // The next start opens the same file.
    let _again = made.open();
}

/// An old file whose keys do not open the list of accounts is no way back.
#[test]
fn an_old_file_of_other_accounts_is_no_way_back() {
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let other = TempDir::new();
    let _store = PassphraseStore::create_with(&other.0, PASSPHRASE, QUICK).expect("made");
    std::fs::copy(other.0.join(KEYS_FILE), made.data().join(OLD_KEYS_FILE)).expect("copied");
    let refused = go_back(made.data(), PASSPHRASE.into()).expect_err("others' keys");
    assert!(matches!(refused, KeyFileError::Damaged));
    assert!(!key_file_exists(made.data()).expect("looked"));
}

/// An account that was added after the move is locked once the user went
/// back, and the keyring keeps its key and forgets the others: moving the keys
/// there again brings it back.
#[test]
fn an_account_added_since_comes_back_with_the_keyring() {
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let new = SecretName::StoreKey(AcctId::new_random());
    made.keyring.set(new, &[3; 32]).expect("an account more");
    let store = go_back(made.data(), PASSPHRASE.into()).expect("it opens");
    assert!(store.get(new).expect("read").is_none());
    assert_eq!(
        forget(&store, &made.keyring, made.data()).expect("asked"),
        3
    );
    assert!(
        made.keyring
            .get(SecretName::StateKey)
            .expect("read")
            .is_none()
    );
    to_keyring(&store, &made.keyring, made.data()).expect("moved again");
    let kept = made.keyring.get(new).expect("read").expect("its key");
    assert_eq!(kept.as_slice(), [3; 32]);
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

    // One that damage closes to every key: the file cannot do harm.
    let damaged = moved();
    std::fs::write(damaged.data().join(REGISTRY_FILE), b"KYS1 and no more").expect("damaged");
    assert_eq!(look(&damaged), OldFileStep::PutBack);

    // A list of accounts that this build does not read has its key.
    let later = moved();
    write_sealed(
        &later.data().join(REGISTRY_FILE),
        &STATE,
        Purpose::Registry,
        br#"{"version":4294967295}"#,
    )
    .expect("a later kyubi's");
    week_ago(&later.data().join(OLD_KEYS_FILE));
    assert_eq!(look(&later), OldFileStep::Nothing);
}

/// A start in which the keyring does not open, or does not answer, changes
/// nothing: an account that was added since the move has its key in the
/// keyring alone.
#[test]
fn a_keyring_that_does_not_open_once_costs_nothing() {
    let made = installation();
    made.lock().expect("moved");
    to_keyring(&made.open(), &made.keyring, made.data()).expect("back");
    let new = SecretName::StoreKey(AcctId::new_random());
    made.keyring.set(new, &[3; 32]).expect("an account more");
    let old = made.data().join(OLD_KEYS_FILE);
    week_ago(&old);
    let step = see_to_old_file(None, made.data()).expect("looked");
    assert_eq!(step, OldFileStep::Nothing);
    made.keyring.shut.store(true, Ordering::Relaxed);
    let unknown = see_to_old_file(Some(&made.keyring), made.data());
    assert!(matches!(unknown, Err(OldFileError::Silent)));
    made.keyring.shut.store(false, Ordering::Relaxed);
    assert!(old.exists() && !key_file_exists(made.data()).expect("looked"));
    assert!(made.keyring.get(new).expect("read").is_some());
    made.assert_whole();
}

/// A move that a full or damaged disk stops leaves the keyring the place of
/// the keys, and can be made later.
#[test]
fn a_move_whose_session_cannot_be_written_changes_nothing() {
    let made = installation();
    // A file where the account's folder has to be.
    let accounts = made.data().join("accounts");
    std::fs::write(&accounts, b"").expect("in the way");
    assert!(matches!(made.lock(), Err(MoveError::Session(_))));
    assert!(!key_file_exists(made.data()).expect("looked"));
    std::fs::remove_file(&accounts).expect("out of the way");
    made.assert_whole();
    // And where the key file itself has to be.
    std::fs::create_dir(made.data().join(KEYS_FILE)).expect("in the way");
    let _error = made.lock().expect_err("in the way");
    std::fs::remove_dir(made.data().join(KEYS_FILE)).expect("out of the way");
    made.assert_whole();
    made.lock().expect("moved in the end");
    made.assert_whole();
}

/// Putting the accounts aside, cut short and done again: every file is in one
/// of the folders, and the key file went last.
#[test]
fn putting_aside_can_be_done_again() {
    let made = installation();
    made.lock().expect("moved");
    let first = made.data().join("locked-cut-short");
    std::fs::create_dir(&first).expect("a folder");
    std::fs::rename(made.data().join("accounts"), first.join("accounts")).expect("moved");
    assert!(key_file_exists(made.data()).expect("looked"));
    let second = made.data().join(put_aside(made.data()).expect("put aside"));
    assert!(second.join(REGISTRY_FILE).exists() && second.join(KEYS_FILE).exists());
    assert!(!made.data().join(REGISTRY_FILE).exists());
    assert!(!key_file_exists(made.data()).expect("looked"));
}

/// Starting over moves all that the passphrase locks, and leaves the rest.
#[test]
fn a_lost_passphrase_puts_the_accounts_aside() {
    let made = installation();
    made.lock().expect("moved");
    std::fs::create_dir(made.data().join("tor")).expect("another folder");
    std::fs::write(made.data().join(EXITS_FILE), b"sealed").expect("written");
    let folder = put_aside(made.data()).expect("put aside");
    for name in ["accounts", "accounts.enc", EXITS_FILE, KEYS_FILE] {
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
