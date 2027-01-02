// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows' saved layouts through the account manager (D110;
//! ui-and-keyboard.md, Persistence): written sealed under the state key,
//! read back, and a file that does not open set aside as
//! `windows.enc.rejected-<n>` so that the next save does not overwrite it,
//! the writes carried out in the order they were asked, nothing read
//! when the registry was not, and the set-aside copies deleted when an
//! account's removal finishes.
//! Every test runs on temporary directories and the file-backed fixture
//! store, never the user's keyring.

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::network::Environment;
use kyubi_core::storage::{RemovalFacts, RemovalKind, RemovalNext};
use kyubi_matrix::account::manager::{Manager, WindowsRead};
use kyubi_matrix::storage::{AccountBook, AcctId, FileStore, SecretName, SecretStore, StoreError};
use zeroize::Zeroizing;

/// A temporary directory for one test, removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "kyubi-windows-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    fn file(&self) -> PathBuf {
        self.data().join("session").join("windows.enc")
    }

    fn manager(&self) -> Manager {
        let store = Keyring(FileStore::new(&self.0.join("secrets")).expect("store"));
        let book = AccountBook::open(&store, &self.data()).expect("book");
        Manager::new(
            tokio::runtime::Handle::current(),
            Arc::new(store) as Arc<dyn SecretStore>,
            self.data(),
            self.0.join("cache"),
            self.0.join("config"),
            Vec::new(),
            Environment::Plain,
            Arc::new(book),
        )
    }
}

/// A keyring kept in files, so that a missing state key counts as lost
/// (ST-8) and not as another root's (ST-18).
struct Keyring(FileStore);

impl SecretStore for Keyring {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        self.0.get(name)
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.0.set(name, value)
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.0.delete(name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// No file reads as none; a written file is sealed, names nothing in
/// plain text, and reads back as written.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_layout_reads_back_sealed() {
    let temp = Temp::new("roundtrip");
    let manager = temp.manager();
    let read = manager.load_window_layouts().await.expect("answered");
    assert!(matches!(read, WindowsRead::None), "{read:?}");

    let plaintext = br#"{"version":1,"windows":[],"marker":"acct-plain"}"#.to_vec();
    assert!(
        manager
            .save_window_layouts(plaintext.clone())
            .await
            .expect("answered")
    );
    let sealed = std::fs::read(temp.file()).expect("written");
    assert!(!sealed.windows(10).any(|w| w == b"acct-plain"));
    match manager.load_window_layouts().await.expect("answered") {
        WindowsRead::Read(bytes) => assert_eq!(bytes.as_slice(), plaintext.as_slice()),
        other => panic!("read {other:?}"),
    }
}

/// A file that does not open under the state key is set aside before the
/// answer, the next save writes a fresh file beside the copy, and a set
/// aside asked for later moves that one too.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_does_not_open_is_set_aside() {
    let temp = Temp::new("aside");
    let manager = temp.manager();
    std::fs::create_dir_all(temp.data().join("session")).expect("dir");
    std::fs::write(temp.file(), b"KYS1 not a sealed file").expect("written");

    let read = manager.load_window_layouts().await.expect("answered");
    assert!(matches!(read, WindowsRead::SetAside), "{read:?}");
    assert!(!temp.file().exists());
    let first = temp.data().join("session").join("windows.enc.rejected-1");
    assert_eq!(
        std::fs::read(&first).expect("kept"),
        b"KYS1 not a sealed file"
    );

    assert!(
        manager
            .save_window_layouts(b"{}".to_vec())
            .await
            .expect("answered")
    );
    assert!(temp.file().exists());
    assert!(
        manager
            .set_window_layouts_aside("not_as_written")
            .await
            .expect("answered")
    );
    assert!(!temp.file().exists());
    assert!(
        temp.data()
            .join("session")
            .join("windows.enc.rejected-2")
            .exists()
    );
    // Nothing to set aside is not a failure.
    assert!(
        manager
            .set_window_layouts_aside("not_as_written")
            .await
            .expect("answered")
    );
}

/// The writes land in the order they were asked, whichever blocking task
/// runs first: of three asked at once only the last is written, a
/// set-aside asked after them moves that one, and the write asked after
/// the set-aside is the file that remains (D110, the one writer).
#[tokio::test(flavor = "multi_thread")]
async fn writes_land_in_the_order_asked() {
    let temp = Temp::new("ordered");
    let manager = temp.manager();
    let first = manager.save_window_layouts(b"first".to_vec());
    let second = manager.save_window_layouts(b"second".to_vec());
    let third = manager.save_window_layouts(b"third".to_vec());
    let aside = manager.set_window_layouts_aside("not_as_written");
    let last = manager.save_window_layouts(b"last".to_vec());
    for (name, answer) in [("first", first), ("second", second), ("third", third)] {
        assert!(answer.await.expect("answered"), "{name}");
    }
    assert!(aside.await.expect("answered"));
    assert!(last.await.expect("answered"));
    assert!(
        temp.data()
            .join("session")
            .join("windows.enc.rejected-1")
            .exists(),
        "the set-aside moved a written file"
    );
    match manager.load_window_layouts().await.expect("answered") {
        WindowsRead::Read(bytes) => assert_eq!(bytes.as_slice(), b"last"),
        other => panic!("read {other:?}"),
    }
}

/// A registry that did not open at start, and was set aside, lists no
/// account: the windows' file is neither restored nor set aside, and is
/// left as it is, since the accounts it names are not known.
#[tokio::test(flavor = "multi_thread")]
async fn a_registry_set_aside_turns_saved_layouts_off() {
    let temp = Temp::new("noregistry");
    std::fs::create_dir_all(temp.data().join("session")).expect("dir");
    // A registry with no state key to open it: the book sets it aside.
    std::fs::write(temp.data().join("accounts.enc"), b"KYS1 lost key").expect("written");
    std::fs::write(temp.file(), b"KYS1 a layout").expect("written");
    let manager = temp.manager();
    let read = manager.load_window_layouts().await.expect("answered");
    assert!(matches!(read, WindowsRead::NoRegistry), "{read:?}");
    assert_eq!(std::fs::read(temp.file()).expect("left"), b"KYS1 a layout");
}

/// A finished account removal, through the manager, deletes every
/// set-aside copy, since a copy may name the account's rooms; a removal
/// still running deletes none. The deletion is queued in the writer's
/// order, so a write asked after it finds the copies gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_finished_removal_deletes_the_set_aside_copies() {
    let temp = Temp::new("removal");
    let manager = temp.manager();
    for _ in 0..2 {
        assert!(
            manager
                .save_window_layouts(b"{}".to_vec())
                .await
                .expect("answered")
        );
        assert!(
            manager
                .set_window_layouts_aside("not_as_written")
                .await
                .expect("answered")
        );
    }
    let session = temp.data().join("session");
    let copies = || {
        (1..=2)
            .filter(|n| session.join(format!("windows.enc.rejected-{n}")).exists())
            .count()
    };
    assert_eq!(copies(), 2);

    let facts = RemovalFacts {
        kind: RemovalKind::ForgetLocally,
        last_device: Some(false),
        recovery_set_up: Some(false),
        only_here: false,
        key_loss_confirmed: false,
        keep_settings: true,
    };
    let mut ticket = manager
        .begin_removal(AcctId::new_random(), facts)
        .expect("nothing at stake");
    // Only the run's bookkeeping: the steps themselves are not carried out.
    loop {
        match manager.removal_done(ticket, true) {
            RemovalNext::Do(next) => ticket = next,
            next => {
                assert!(matches!(next, RemovalNext::Finished));
                break;
            }
        }
        // A step done is not a removal finished: the copies stay.
        assert!(
            manager
                .save_window_layouts(b"{}".to_vec())
                .await
                .expect("answered")
        );
        assert_eq!(copies(), 2);
    }
    assert!(
        manager
            .save_window_layouts(b"after".to_vec())
            .await
            .expect("answered")
    );
    assert_eq!(copies(), 0, "every set-aside copy deleted");
    assert!(temp.file().exists(), "the file itself is written on");
}
