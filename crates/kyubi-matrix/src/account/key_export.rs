// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's room keys in a file under a passphrase, written and read at
//! the user's wish alone (D1421): what keeps the messages of a room readable
//! whose keys stay out of the key backup.
//!
//! The file is the one every Matrix client knows ("Key exports" in the
//! client-server API's end-to-end encryption module), so that another client
//! opens it. Nothing here moves keys between the accounts of this computer
//! by itself (D46).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use matrix_sdk::Client;
use matrix_sdk::encryption::RoomKeyImportError;
use matrix_sdk_base::crypto::olm::InboundGroupSession;
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::{KeyExportError, RoomKeyImportResult, encrypt_room_key_export};
use ruma::OwnedRoomId;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::oneshot;

use super::rows::RoomKey;
use crate::log_events;
use crate::storage::sealed::write_atomically;

/// The rounds of PBKDF2 a file is written with, as matrix-sdk 0.21.0 does; few
/// in this crate's tests, where they are slow.
const ROUNDS: u32 = if cfg!(test) { 1_000 } else { 500_000 };

/// The most rounds a file that is read may ask for. The count comes from the
/// file, and the work can't be stopped once it runs; this much takes some
/// seconds.
const MOST_ROUNDS: u32 = 10_000_000;

/// The largest file that is read: several hundred thousand keys.
const LARGEST_FILE: u64 = 256 * 1024 * 1024;

/// The line a file begins with.
const HEADER: &str = "-----BEGIN MEGOLM SESSION DATA-----";

/// The line it ends with.
const FOOTER: &str = "-----END MEGOLM SESSION DATA-----";

/// What comes before the keys: a version, a salt of 16 bytes, a starting
/// value of 16, and the rounds.
const BEFORE_KEYS: usize = 1 + 16 + 16 + 4;

/// What comes after them: a seal of 32 bytes.
const AFTER_KEYS: usize = 32;

/// What is done with a file of room keys.
#[derive(Debug)]
pub enum KeyFileCommand {
    /// Write the account's keys, or one room's, to a file. A file that is
    /// there is replaced once the new one is whole.
    Save {
        /// The room; none for every room.
        room: Option<RoomKey>,
        /// What opens the file.
        passphrase: SecretString,
        /// Where it goes.
        path: PathBuf,
        /// Answered with how many keys it holds.
        done: oneshot::Sender<SavedKeys>,
    },
    /// Take the keys of a file that this account holds none as good for.
    Load {
        /// What opens the file.
        passphrase: SecretString,
        /// The file.
        path: PathBuf,
        /// Answered with what came of it.
        done: oneshot::Sender<LoadedKeys>,
    },
}

/// What came of reading a file of room keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// The keys the account didn't have, or not from as early on.
    pub new: usize,
    /// The keys in the file.
    pub all: usize,
}

/// Why a file of room keys was not written or read. None names the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyFileError {
    /// The account holds no key of the kind.
    #[error("there are no keys to save")]
    NoKeys,
    /// The room is not known any more.
    #[error("the room is not known")]
    UnknownRoom,
    /// The passphrase is empty.
    #[error("the file needs a passphrase")]
    NoPassphrase,
    /// It is no file of room keys, or a broken one.
    #[error("the file holds no exported message keys, or is damaged")]
    NotAKeyFile,
    /// It is larger, or asks for more work, than any client writes.
    #[error("the file is too large, or made to take very long to open")]
    TooMuch,
    /// The passphrase is another one, or the file was changed.
    #[error("the passphrase doesn't open the file")]
    WrongPassphrase,
    /// The system didn't let the file be read.
    #[error("the file could not be read")]
    NotRead,
    /// The system didn't let the file be written.
    #[error("the file could not be written")]
    NotWritten,
    /// The account's own store failed.
    #[error("the account's keys could not be read or saved")]
    Store,
}

impl KeyFileError {
    const fn reason(self) -> &'static str {
        match self {
            Self::NoKeys => "no_keys",
            Self::UnknownRoom => "unknown_room",
            Self::NoPassphrase => "no_passphrase",
            Self::NotAKeyFile => "not_a_key_file",
            Self::TooMuch => "too_much",
            Self::WrongPassphrase => "wrong_passphrase",
            Self::NotRead => "not_read",
            Self::NotWritten => "not_written",
            Self::Store => "store",
        }
    }
}

/// What a [`KeyFileCommand::Save`] is answered with: how many keys the file
/// holds.
pub type SavedKeys = Result<usize, KeyFileError>;

/// What a [`KeyFileCommand::Load`] is answered with.
pub type LoadedKeys = Result<Loaded, KeyFileError>;

/// The channel a [`KeyFileCommand::Save`] is answered on.
pub fn saved_reply() -> (oneshot::Sender<SavedKeys>, oneshot::Receiver<SavedKeys>) {
    oneshot::channel()
}

/// The channel a [`KeyFileCommand::Load`] is answered on.
pub fn loaded_reply() -> (oneshot::Sender<LoadedKeys>, oneshot::Receiver<LoadedKeys>) {
    oneshot::channel()
}

/// Writes the keys of `store`, those of `room` alone if one is given, to
/// `path` under `passphrase`. Answers with how many there are.
pub(crate) async fn save(
    store: &DynCryptoStore,
    room: Option<OwnedRoomId>,
    passphrase: SecretString,
    path: PathBuf,
) -> Result<usize, KeyFileError> {
    let saved = write(store, room, passphrase, path).await;
    tell("save", saved.map(|keys| (keys, 0)));
    saved
}

/// Logs what came of a file: how many keys it holds, and how many of them
/// were new to the account.
fn tell(act: &'static str, done: Result<(usize, usize), KeyFileError>) {
    match done {
        Ok((keys, new)) => {
            tracing::info!(name: log_events::ACCOUNT_KEY_FILE, act, keys, new, reason = "none");
        }
        Err(why) => {
            let reason = why.reason();
            tracing::warn!(name: log_events::ACCOUNT_KEY_FILE, act, keys = 0, new = 0, reason);
        }
    }
}

async fn write(
    store: &DynCryptoStore,
    room: Option<OwnedRoomId>,
    passphrase: SecretString,
    path: PathBuf,
) -> Result<usize, KeyFileError> {
    if passphrase.expose_secret().is_empty() {
        return Err(KeyFileError::NoPassphrase);
    }
    let sessions: Vec<InboundGroupSession> = match &room {
        Some(room) => store.get_inbound_group_sessions_by_room_id(room).await,
        None => store.get_inbound_group_sessions().await,
    }
    .map_err(|_why| KeyFileError::Store)?;
    if sessions.is_empty() {
        return Err(KeyFileError::NoKeys);
    }
    let mut keys = Vec::with_capacity(sessions.len());
    for session in &sessions {
        keys.push(session.export().await);
    }
    drop(sessions);
    let count = keys.len();
    let written = tokio::task::spawn_blocking(move || {
        let text = encrypt_room_key_export(&keys, passphrase.expose_secret(), ROUNDS)
            .map_err(|_why| KeyFileError::Store)?;
        write_atomically(&path, text.as_bytes()).map_err(|_why| KeyFileError::NotWritten)
    });
    written.await.map_err(|_why| KeyFileError::NotWritten)??;
    Ok(count)
}

/// Takes the keys of the file at `path`, which `passphrase` opens, into the
/// account of `client`.
pub(crate) async fn load(
    client: &Client,
    passphrase: SecretString,
    path: PathBuf,
) -> Result<Loaded, KeyFileError> {
    let loaded = read(client, passphrase, path).await;
    tell("load", loaded.map(|Loaded { new, all }| (all, new)));
    loaded
}

#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned site: the user's own file, into the account they chose (D46, D1421)"
)]
async fn read(
    client: &Client,
    passphrase: SecretString,
    path: PathBuf,
) -> Result<Loaded, KeyFileError> {
    let looked = path.clone();
    tokio::task::spawn_blocking(move || look(&looked))
        .await
        .map_err(|_why| KeyFileError::NotRead)??;
    let RoomKeyImportResult {
        imported_count,
        total_count,
        ..
    } = client
        .encryption()
        .import_room_keys(path, passphrase.expose_secret())
        .await
        .map_err(|why| match why {
            RoomKeyImportError::Export(KeyExportError::InvalidMac) => KeyFileError::WrongPassphrase,
            RoomKeyImportError::Export(_) | RoomKeyImportError::SerdeJson(_) => {
                KeyFileError::NotAKeyFile
            }
            RoomKeyImportError::Io(_) => KeyFileError::NotRead,
            _ => KeyFileError::Store,
        })?;
    Ok(Loaded {
        new: imported_count,
        all: total_count,
    })
}

/// Looks at how large the file is and how much work it asks for, which the
/// SDK takes as they are.
fn look(path: &Path) -> Result<(), KeyFileError> {
    let file = std::fs::File::open(path).map_err(|_why| KeyFileError::NotRead)?;
    let about = file.metadata().map_err(|_why| KeyFileError::NotRead)?;
    if !about.is_file() {
        return Err(KeyFileError::NotAKeyFile);
    }
    if about.len() > LARGEST_FILE {
        return Err(KeyFileError::TooMuch);
    }
    let mut text = String::new();
    file.take(LARGEST_FILE)
        .read_to_string(&mut text)
        .map_err(|why| match why.kind() {
            std::io::ErrorKind::InvalidData => KeyFileError::NotAKeyFile,
            _ => KeyFileError::NotRead,
        })?;
    match rounds(&text) {
        None => Err(KeyFileError::NotAKeyFile),
        Some(rounds) if rounds > MOST_ROUNDS => Err(KeyFileError::TooMuch),
        Some(_) => Ok(()),
    }
}

/// The rounds the file `text` asks for; none where it is no such file. It has
/// to read the same letters as matrix-sdk-crypto does (`decrypt_room_key_export`
/// at 0.21.0), or a file could show one count here and another there: the SDK
/// leaves out each line that begins as the first or the last one does, with
/// all that is on it, and joins the others as they are.
fn rounds(text: &str) -> Option<u32> {
    if !text.trim_start().starts_with(HEADER) || !text.trim_end().ends_with(FOOTER) {
        return None;
    }
    let mut letters = text
        .lines()
        .filter(|line| !(line.starts_with(HEADER) || line.starts_with(FOOTER)))
        .flat_map(str::bytes);
    // Four letters hold three bytes.
    let start: Vec<u8> = letters.by_ref().take(BEFORE_KEYS.div_ceil(3) * 4).collect();
    let rest = letters.filter(|b| *b != b'=').count();
    // The SDK takes for granted that both parts are there.
    if (start.len() + rest) * 3 / 4 < BEFORE_KEYS + AFTER_KEYS {
        return None;
    }
    let bytes = ruma::serde::Base64::<ruma::serde::base64::Standard>::parse(&start).ok()?;
    let rounds = bytes.as_bytes().get(BEFORE_KEYS - 4..BEFORE_KEYS)?;
    Some(u32::from_be_bytes(rounds.try_into().ok()?))
}

#[cfg(test)]
#[path = "key_export_tests.rs"]
mod tests;
