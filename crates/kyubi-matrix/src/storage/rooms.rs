// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own room and space settings,
//! `<data>/accounts/<acct-id>/rooms.enc`, sealed under the account's store
//! key (D146;
//! [configuration.md, Sealed room settings](../../../docs/configuration.md#sealed-room-settings)).
//! The text names rooms, so it is padded with spaces, which JSON ignores,
//! and its length says only roughly how much is in it. This module reads
//! and writes the bytes; what the text says is `kyubi-settings`' to read.
//!
//! A file that does not open stays where it is, so that every start sees it
//! and the account's rooms keep the safest values (D147), until the user
//! discards it ([`discard`]).

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::keys::StoreKey;
use super::sealed::{Purpose, SealError, flush_name, read_sealed, set_aside, write_sealed};
use super::secrets::AcctId;

/// The file, in the account's data directory.
pub const ROOMS_FILE: &str = "rooms.enc";

/// The text's length on disk is a multiple of this many bytes.
const PADDED_TO: usize = 4096;

/// How many discarded copies are kept; the oldest goes first.
const REJECTED_KEPT: u32 = 3;

/// What reading the file gave. `Debug` shows no text.
#[derive(Clone, PartialEq, Eq)]
pub enum RoomsRead {
    /// There is no file.
    Missing,
    /// Its text.
    Text(Zeroizing<String>),
    /// There is a file, and it could not be read, does not open under the
    /// key or holds no text.
    Unread,
}

impl std::fmt::Debug for RoomsRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl RoomsRead {
    /// The outcome's name, for the log.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Text(_) => "read",
            Self::Unread => "unread",
        }
    }
}

fn path(data: &Path, acct: AcctId) -> PathBuf {
    data.join("accounts")
        .join(acct.to_string())
        .join(ROOMS_FILE)
}

/// `text` with spaces after it, up to the next multiple of [`PADDED_TO`]
/// bytes; an empty one is padded too.
fn padded(text: &str) -> Zeroizing<String> {
    let length = text.len().max(1).next_multiple_of(PADDED_TO);
    let mut out = Zeroizing::new(String::with_capacity(length));
    out.push_str(text);
    out.extend(std::iter::repeat_n(' ', length - text.len()));
    out
}

/// Reads and opens the file. Blocking.
#[must_use]
pub fn read(data: &Path, acct: AcctId, key: &StoreKey) -> RoomsRead {
    read_padded(&path(data, acct), key.as_bytes(), Purpose::RoomSettings)
}

/// Reads and opens a file [`write_padded`] wrote.
pub(super) fn read_padded(file: &Path, key: &[u8; 32], purpose: Purpose) -> RoomsRead {
    match read_sealed(file, key, purpose) {
        Ok(None) => RoomsRead::Missing,
        Ok(Some(bytes)) => std::str::from_utf8(&bytes).map_or(RoomsRead::Unread, |text| {
            RoomsRead::Text(Zeroizing::new(text.trim_end().to_owned()))
        }),
        Err(_) => RoomsRead::Unread,
    }
}

/// Pads and seals `text` and writes it atomically. Blocking.
///
/// # Errors
///
/// When there is no randomness for the nonce or the file cannot be written;
/// the file that was there stays.
pub fn write(data: &Path, acct: AcctId, key: &StoreKey, text: &str) -> Result<(), SealError> {
    write_padded(
        &path(data, acct),
        key.as_bytes(),
        Purpose::RoomSettings,
        text,
    )
}

/// Pads and seals `text`, a JSON document, and writes it atomically, on the
/// disk to stay: the plain file that it was read from may go next (D620).
pub(super) fn write_padded(
    file: &Path,
    key: &[u8; 32],
    purpose: Purpose,
    text: &str,
) -> Result<(), SealError> {
    write_sealed(file, key, purpose, padded(text).as_bytes())?;
    flush_name(file).map_err(|e| SealError::Io("written", e))
}

/// Sets the file aside as `rooms.enc.rejected-<n>`, still sealed, so the
/// account starts again without room settings. Blocking.
///
/// # Errors
///
/// When the directory cannot be listed or the file cannot be renamed.
pub fn discard(data: &Path, acct: AcctId) -> std::io::Result<()> {
    set_aside(&path(data, acct), REJECTED_KEPT).map(|_copy| ())
}

#[cfg(test)]
mod tests {
    use super::super::secrets::FileStore;
    use super::*;

    /// A data directory of this test's own, with an account and its key.
    fn account(test: &str) -> (PathBuf, AcctId, StoreKey) {
        let dir = std::env::temp_dir().join(format!("kyubi-rooms-{test}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let acct = AcctId::new_random();
        let store = FileStore::new(&dir.join("secrets")).expect("a store");
        let key = StoreKey::create(&store, acct).expect("a store key");
        (dir, acct, key)
    }

    #[test]
    fn what_is_written_is_read_back_and_its_length_says_little() {
        let (data, acct, key) = account("round");
        assert_eq!(read(&data, acct, &key), RoomsRead::Missing);
        let mut lengths = Vec::new();
        for text in ["{\n}", "{ \"rooms\": { \"!r:example.org\": {} } }"] {
            write(&data, acct, &key, text).expect("written");
            let back = read(&data, acct, &key);
            assert_eq!(back, RoomsRead::Text(Zeroizing::new(text.to_owned())));
            let bytes = std::fs::read(path(&data, acct)).expect("the file");
            assert!(!bytes.windows(7).any(|w| w == b"example"));
            lengths.push(bytes.len());
        }
        assert_eq!(lengths.first(), lengths.last(), "one length");
        let long = "x".repeat(PADDED_TO + 1);
        assert_eq!(padded(&long).len(), 2 * PADDED_TO);
        assert_eq!(padded(&"x".repeat(PADDED_TO)).len(), PADDED_TO);
        assert_eq!(padded("").len(), PADDED_TO);
        let _removed = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_file_that_does_not_open_stays_until_it_is_discarded() {
        let (data, acct, key) = account("lost");
        write(&data, acct, &key, "{}").expect("written");
        let file = path(&data, acct);
        std::fs::write(&file, b"KYS1 damaged").expect("damaged");
        for _start in 0..2 {
            assert_eq!(read(&data, acct, &key), RoomsRead::Unread);
        }
        discard(&data, acct).expect("discarded");
        assert_eq!(read(&data, acct, &key), RoomsRead::Missing);
        let copy = file.with_file_name("rooms.enc.rejected-1");
        assert_eq!(std::fs::read(copy).expect("the copy"), b"KYS1 damaged");
        // Another account's key does not open it, and nothing to discard is
        // no error.
        discard(&data, acct).expect("nothing to do");
        let _removed = std::fs::remove_dir_all(&data);
    }
}
