// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key file on a real disk (D392). Expected values come from the
//! layout in the module's documentation and from D392's text.

use super::*;
use crate::storage::{AccountBook, BookError, NetworkPolicy, StoreKey};

const PASSPHRASE: &str = "seven paper cranes";

/// The least the core accepts, so the tests do not spend their time
/// stretching.
const QUICK: Stretch = Stretch {
    m_kib: 16_384,
    passes: 1,
    lanes: 1,
};

/// A directory of its own, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-key-file-{}", AcctId::new_random()));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

fn made(data: &Path) -> PassphraseStore {
    PassphraseStore::create_with(data, PASSPHRASE, QUICK).expect("a key file is made")
}

fn read(data: &Path) -> Vec<u8> {
    std::fs::read(data.join(KEYS_FILE)).expect("the key file is there")
}

/// What is kept comes back after a restart, and only with the passphrase.
#[test]
fn the_keys_come_back_with_the_passphrase_alone() {
    let dir = TempDir::new();
    let store = made(dir.path());
    let state = store
        .get(SecretName::StateKey)
        .expect("read")
        .expect("a state key");
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let key_a = StoreKey::create(&store, a).expect("a's key");
    let _key_b = StoreKey::create(&store, b).expect("b's key");
    store.delete(SecretName::StoreKey(b)).expect("b is removed");
    drop(store);

    let again = PassphraseStore::open(dir.path(), PASSPHRASE).expect("it opens");
    assert_eq!(again.get(SecretName::StateKey).expect("read"), Some(state));
    let kept = StoreKey::read(&again, a)
        .expect("read")
        .expect("a's key is kept");
    assert_eq!(kept.as_bytes(), key_a.as_bytes());
    assert!(StoreKey::read(&again, b).expect("read").is_none());
    for wrong in [
        "",
        "seven paper crane",
        "Seven paper cranes",
        "seven paper cranes ",
    ] {
        assert!(
            matches!(
                PassphraseStore::open(dir.path(), wrong),
                Err(KeyFileError::Closed)
            ),
            "{wrong:?}"
        );
    }
}

/// The header is the one the module documents, no key is in the file as it
/// is, and every write has a new nonce under the same salt.
#[test]
fn the_file_has_its_header_and_no_plain_key() {
    let dir = TempDir::new();
    let store = made(dir.path());
    let first = read(dir.path());
    assert_eq!(first.get(..8), Some(b"KYK1\x01\0\0\0".as_slice()));
    assert_eq!(first.get(8..12), Some([0, 0x40, 0, 0].as_slice()));
    assert_eq!(first.get(12..20), Some([1, 0, 0, 0, 1, 0, 0, 0].as_slice()));
    // The header, the state key and the tag.
    assert_eq!(first.len(), 60 + 32 + 16);
    let acct = AcctId::new_random();
    let key = StoreKey::create(&store, acct).expect("a key");
    let second = read(dir.path());
    assert_eq!(second.len(), first.len() + 48);
    assert_eq!(first.get(..36), second.get(..36));
    assert_ne!(first.get(36..60), second.get(36..60));
    let state = store
        .get(SecretName::StateKey)
        .expect("read")
        .expect("a state key");
    for secret in [key.as_bytes().as_slice(), state.as_slice()] {
        assert!(
            !second.windows(32).any(|w| w == secret),
            "a key in the open"
        );
    }
}

/// Any changed byte keeps the file closed, and none is written: the header
/// is authenticated too, and numbers the core refuses are never used.
#[test]
fn a_changed_file_does_not_open_and_is_left_alone() {
    let dir = TempDir::new();
    drop(made(dir.path()));
    let good = read(dir.path());
    let path = dir.path().join(KEYS_FILE);
    // The version, the salt, the nonce, the keys and the tag.
    for at in [4, 20, 36, 60, good.len() - 1] {
        let mut bad = good.clone();
        *bad.get_mut(at).expect("in the file") ^= 1;
        std::fs::write(&path, &bad).expect("written");
        assert!(
            PassphraseStore::open(dir.path(), PASSPHRASE).is_err(),
            "byte {at}"
        );
        assert_eq!(read(dir.path()), bad);
    }
    // 4 GiB of memory less one KiB, and no lanes.
    for (at, number) in [(8, u32::MAX), (16, 0)] {
        let mut bad = good.clone();
        bad.get_mut(at..at + 4)
            .expect("in the file")
            .copy_from_slice(&number.to_le_bytes());
        std::fs::write(&path, &bad).expect("written");
        assert!(matches!(
            PassphraseStore::open(dir.path(), PASSPHRASE),
            Err(KeyFileError::Damaged)
        ));
    }
    for len in [0, 59, 60, good.len() - 1] {
        std::fs::write(&path, good.get(..len).expect("shorter")).expect("written");
        assert!(
            PassphraseStore::open(dir.path(), PASSPHRASE).is_err(),
            "{len} bytes"
        );
    }
}

/// A key file is never replaced by a new one.
#[test]
fn a_second_file_is_not_made_over_the_first() {
    let dir = TempDir::new();
    drop(made(dir.path()));
    let before = read(dir.path());
    assert!(matches!(
        PassphraseStore::create_with(dir.path(), "another passphrase", QUICK),
        Err(KeyFileError::Exists)
    ));
    assert_eq!(read(dir.path()), before);
}

/// Accounts whose keys are elsewhere stop a new key file, which would shut
/// them out at every later start (ST-20): the window for it may have stood
/// open while another kyubi added them.
#[test]
fn no_file_is_made_beside_accounts_of_a_keyring() {
    let dir = TempDir::new();
    let registry = dir.path().join("accounts.enc");
    std::fs::write(&registry, b"sealed elsewhere").expect("a registry");
    assert!(matches!(
        PassphraseStore::create_with(dir.path(), PASSPHRASE, QUICK),
        Err(KeyFileError::Accounts)
    ));
    assert!(!key_file_exists(dir.path()).expect("a look"));
    assert_eq!(std::fs::read(&registry).expect("read"), b"sealed elsewhere");
}

/// Two kyubis on the same data: what one adds or removes stays so when the
/// other writes, whether one after the other or at the same time.
#[test]
fn a_second_kyubi_loses_none_of_the_firsts_keys() {
    let dir = TempDir::new();
    let first = made(dir.path());
    let removed = AcctId::new_random();
    let _key = StoreKey::create(&first, removed).expect("a key");
    let second = PassphraseStore::open(dir.path(), PASSPHRASE).expect("it opens");
    first
        .delete(SecretName::StoreKey(removed))
        .expect("removed");
    let accounts: Vec<AcctId> = (0..16).map(|_| AcctId::new_random()).collect();
    let (left, right) = accounts.split_at(8);
    std::thread::scope(|threads| {
        for (store, accounts) in [(&first, left), (&second, right)] {
            threads.spawn(move || {
                for acct in accounts {
                    let _key = StoreKey::create(store, *acct).expect("a key");
                }
            });
        }
    });
    let after = PassphraseStore::open(dir.path(), PASSPHRASE).expect("it opens");
    for acct in accounts {
        assert!(StoreKey::read(&after, acct).expect("read").is_some());
    }
    assert!(StoreKey::read(&after, removed).expect("read").is_none());
}

/// A write that fails leaves the keys as they were, in memory and on the
/// disk.
#[test]
fn a_key_that_could_not_be_written_is_not_kept() {
    let dir = TempDir::new();
    let store = made(dir.path());
    let acct = AcctId::new_random();
    // A directory in the file's place cannot be replaced by a file.
    std::fs::remove_file(dir.path().join(KEYS_FILE)).expect("removed");
    std::fs::create_dir_all(dir.path().join(KEYS_FILE).join("in the way")).expect("made");
    assert!(matches!(
        StoreKey::create(&store, acct),
        Err(StoreError::KeyFile(KeyFileError::Io(..)))
    ));
    assert!(StoreKey::read(&store, acct).expect("read").is_none());
}

/// The registry over the key file: an account added is there at the next
/// start, and a file of another installation neither opens the registry nor
/// moves it.
#[test]
fn the_registry_opens_with_the_key_file() {
    let dir = TempDir::new();
    let acct = AcctId::new_random();
    let store = made(dir.path());
    AccountBook::open(&store, dir.path())
        .expect("a fresh book")
        .add(acct, "https://hs.test", NetworkPolicy::Direct, "default")
        .expect("added");
    let store = PassphraseStore::open(dir.path(), PASSPHRASE).expect("it opens");
    let book = AccountBook::open(&store, dir.path()).expect("the book opens");
    let accounts = book.registry().expect("read").accounts;
    assert_eq!(accounts.iter().map(|a| a.acct).collect::<Vec<_>>(), [acct]);

    let elsewhere = TempDir::new();
    let other = made(elsewhere.path());
    let sealed = std::fs::read(dir.path().join("accounts.enc")).expect("read");
    assert!(matches!(
        AccountBook::open(&other, dir.path()),
        Err(BookError::Registry(_))
    ));
    assert_eq!(
        std::fs::read(dir.path().join("accounts.enc")).expect("read"),
        sealed
    );
}

/// The key file may be the first thing a new installation writes: the folder
/// it makes is closed to others from the start (B884).
#[cfg(unix)]
#[test]
fn a_new_key_file_closes_its_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = TempDir::new();
    let data = root.path().join("data");
    let _store = PassphraseStore::create_with(&data, "seven paper cranes", QUICK).expect("made");
    let mode = std::fs::metadata(&data)
        .expect("there")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}
