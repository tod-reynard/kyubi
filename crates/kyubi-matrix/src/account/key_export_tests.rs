// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files of room keys (D1421): what one holds, what opens it, and files that
//! are none or mean harm.

use matrix_sdk::ruma::{OwnedRoomId, owned_room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::crypto::decrypt_room_key_export;
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::store::{CryptoStore as _, IntoCryptoStore as _, MemoryStore};
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, megolm};

use super::*;

const PASSPHRASE: &str = "a long passphrase";

fn key(room: &OwnedRoomId) -> InboundGroupSession {
    let config = megolm::SessionConfig::version_1;
    let session = megolm::GroupSession::new(config());
    let inbound = megolm::InboundGroupSession::new(&session.session_key(), config());
    InboundGroupSession::from_export(&ExportedRoomKey {
        algorithm: EventEncryptionAlgorithm::MegolmV1AesSha2,
        room_id: room.clone(),
        sender_key: Curve25519PublicKey::from_bytes([7; 32]),
        session_id: session.session_id(),
        session_key: inbound.export_at_first_known_index(),
        sender_claimed_keys: std::iter::empty().collect(),
        forwarding_curve25519_key_chain: Vec::new(),
        shared_history: false,
    })
    .expect("a key")
}

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

/// A folder that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("kyubi-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn holding(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.file(name);
        std::fs::write(&path, text).expect("written");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

/// The rooms of the keys in the file at `path`.
fn rooms(path: &Path) -> Vec<OwnedRoomId> {
    let file = std::fs::File::open(path).expect("the file");
    let keys = decrypt_room_key_export(file, PASSPHRASE).expect("it opens");
    keys.into_iter().map(|key| key.room_id).collect()
}

/// A file as another client may write it, asking for `rounds`.
fn asking_for(rounds: u32) -> String {
    format!("{HEADER}\n{}\n{FOOTER}", body(rounds))
}

fn body(rounds: u32) -> String {
    let mut bytes = vec![1];
    bytes.extend([0; 32]);
    bytes.extend(rounds.to_be_bytes());
    bytes.extend([0; 64]);
    ruma::serde::Base64::<ruma::serde::base64::Standard>::new(bytes).encode()
}

/// A saved file holds the keys of every room or of the one that was named,
/// replaces an older one, is its owner's alone, and is taken by another
/// account, once.
#[tokio::test]
async fn a_file_holds_the_keys_and_gives_them_back() {
    let (a, b) = (
        owned_room_id!("!a:example.org"),
        owned_room_id!("!b:example.org"),
    );
    let store = MemoryStore::new();
    store
        .save_inbound_group_sessions(vec![key(&a), key(&a), key(&b)], None)
        .await
        .expect("saved");
    let store = store.into_crypto_store();
    let folder = Folder::new();
    let path = folder.holding("keys.txt", "an older one");

    let saved = save(&*store, Some(b.clone()), secret(PASSPHRASE), path.clone()).await;
    assert_eq!(saved, Ok(1));
    assert_eq!(rooms(&path), [b]);
    let saved = save(&*store, None, secret(PASSPHRASE), path.clone()).await;
    assert_eq!(saved, Ok(3));
    assert_eq!(rooms(&path).len(), 3);
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(!text.contains("example.org"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(std::fs::read_dir(&folder.0).expect("read").count(), 1);

    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let wrong = load(&client, secret("another"), path.clone()).await;
    assert_eq!(wrong, Err(KeyFileError::WrongPassphrase));
    let first = load(&client, secret(PASSPHRASE), path.clone()).await;
    assert_eq!(first, Ok(Loaded { new: 3, all: 3 }));
    let again = load(&client, secret(PASSPHRASE), path).await;
    assert_eq!(again, Ok(Loaded { new: 0, all: 3 }));
}

/// Without keys or without a passphrase nothing is written.
#[tokio::test]
async fn nothing_is_written_where_there_is_nothing_to_write() {
    let a = owned_room_id!("!a:example.org");
    let store = MemoryStore::new();
    store
        .save_inbound_group_sessions(vec![key(&a)], None)
        .await
        .expect("saved");
    let store = store.into_crypto_store();
    let folder = Folder::new();
    let path = folder.file("keys.txt");
    let empty = save(&*store, None, secret(""), path.clone()).await;
    assert_eq!(empty, Err(KeyFileError::NoPassphrase));
    let other = Some(owned_room_id!("!b:example.org"));
    let none = save(&*store, other, secret(PASSPHRASE), path.clone()).await;
    assert_eq!(none, Err(KeyFileError::NoKeys));
    assert!(!path.exists());
    let nowhere = folder.holding("a file", "").join("keys.txt");
    let refused = save(&*store, None, secret(PASSPHRASE), nowhere).await;
    assert_eq!(refused, Err(KeyFileError::NotWritten));
}

/// What is no file of keys, or asks for work without end, is refused before
/// the SDK reads it.
#[test]
fn a_file_is_looked_at_before_it_is_opened() {
    let folder = Folder::new();
    assert_eq!(look(&folder.file("none")), Err(KeyFileError::NotRead));
    for (name, bytes) in [
        ("empty", Vec::new()),
        ("text", b"Not a key in sight".to_vec()),
        ("bytes", vec![0xff; 4096]),
        ("short", format!("{HEADER}\nAQID").into_bytes()),
    ] {
        let path = folder.holding(name, bytes);
        assert_eq!(look(&path), Err(KeyFileError::NotAKeyFile), "{name}");
    }
    let endless = folder.holding("endless", asking_for(u32::MAX));
    assert_eq!(look(&endless), Err(KeyFileError::TooMuch));
    assert_eq!(rounds(&asking_for(MOST_ROUNDS)), Some(MOST_ROUNDS));
    let most = folder.holding("most", asking_for(MOST_ROUNDS));
    assert_eq!(look(&most), Ok(()));
    let large = folder.holding("large", asking_for(1));
    let file = std::fs::File::options().write(true).open(&large);
    file.expect("open")
        .set_len(LARGEST_FILE + 1)
        .expect("sparse");
    assert_eq!(look(&large), Err(KeyFileError::TooMuch));
}

/// The SDK leaves out what stands on the first and last line, so a modest
/// count there must not hide the one that it reads; and it breaks off where a
/// file ends before the keys do.
#[test]
fn a_file_cannot_show_one_count_and_ask_for_another() {
    let (few, endless) = (body(1_000), body(u32::MAX));
    let folder = Folder::new();
    for (name, text) in [
        ("first", format!("{HEADER}{few}\n{endless}\n{FOOTER}")),
        (
            "last",
            format!("{HEADER}\n{FOOTER}{few}\n{endless}\n{FOOTER}"),
        ),
        (
            "again",
            format!("{HEADER}\n{HEADER}{few}\n{endless}\n{FOOTER}"),
        ),
    ] {
        assert_eq!(rounds(&text), Some(u32::MAX), "{name}");
        let path = folder.holding(name, text);
        assert_eq!(look(&path), Err(KeyFileError::TooMuch), "{name}");
    }
    let one_line = format!("{HEADER}{few}{FOOTER}");
    assert_eq!(rounds(&one_line), None, "the SDK finds nothing in it");

    // 69 bytes are 92 letters.
    for (letters, read) in [(88, None), (91, None), (92, Some(1_000))] {
        let cut = few.get(..letters).expect("longer");
        let text = format!("{HEADER}\n{cut}\n{FOOTER}");
        assert_eq!(rounds(&text), read, "{letters}");
    }
}
