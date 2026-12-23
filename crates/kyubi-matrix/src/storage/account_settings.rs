// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own settings, `<data>/accounts/<acct-id>/settings.enc`,
//! sealed under the installation's state key and bound to the account's
//! `acct-id` (D620;
//! [configuration.md, Sealed account settings](../../../docs/configuration.md#sealed-account-settings)).
//! They are needed before the account starts, when its store key is not
//! read yet. This module reads and writes the document; what it says is
//! `kyubi-settings`' to read. [`AccountBook`](super::AccountBook) holds the
//! key and offers these calls.
//!
//! A file that does not open stays where it is until the user discards it,
//! as one of room settings does (`super::rooms`).

use std::fs::TryLockError;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use super::keys::StateKey;
use super::rooms::{RoomsRead, read_padded, write_padded};
use super::sealed::{Purpose, SealError, set_aside};
use super::secrets::AcctId;

/// The file, in the account's data directory.
pub const SETTINGS_FILE: &str = "settings.enc";

/// How many discarded copies are kept; the oldest goes first.
const REJECTED_KEPT: u32 = 3;

fn directory(data: &Path, acct: AcctId) -> PathBuf {
    data.join("accounts").join(acct.to_string())
}

/// Reads and opens the document. Blocking.
pub(super) fn read(data: &Path, acct: AcctId, key: &StateKey) -> RoomsRead {
    let file = directory(data, acct).join(SETTINGS_FILE);
    read_padded(&file, key.as_bytes(), Purpose::AccountSettings(acct))
}

/// Pads and seals `document` and writes it atomically. An account without a
/// data directory gets none: it is being removed, or was. Blocking.
pub(super) fn write(
    data: &Path,
    acct: AcctId,
    key: &StateKey,
    document: &Zeroizing<String>,
) -> Result<(), SealError> {
    let directory = directory(data, acct);
    if !directory.is_dir() {
        let gone = std::io::Error::from(ErrorKind::NotFound);
        return Err(SealError::Io("written", gone));
    }
    let file = directory.join(SETTINGS_FILE);
    write_padded(
        &file,
        key.as_bytes(),
        Purpose::AccountSettings(acct),
        document,
    )
}

/// Sets the file aside as `settings.enc.rejected-<n>`, still sealed.
/// Blocking.
pub(super) fn discard(data: &Path, acct: AcctId) -> std::io::Result<()> {
    set_aside(&directory(data, acct).join(SETTINGS_FILE), REJECTED_KEPT).map(|_copy| ())
}

/// How long [`lock`] waits. A change under the lock takes milliseconds.
const PATIENCE: Duration = Duration::from_secs(2);

/// Which of an account's sealed settings a lock is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locked {
    /// Its own settings.
    Account,
    /// Those of its rooms and spaces.
    Rooms,
}

/// Waits until no other program, such as `kyubi config edit`, changes these
/// settings of `acct`, and keeps them out until the answer is dropped.
/// `None` for an account without a data directory, whose settings cannot be
/// written either; none is made, so that a removed account leaves nothing.
/// `None` also where the file system has no locks. Blocking, for at most
/// two seconds, since a window may wait for it.
///
/// # Errors
///
/// When the lock file cannot be made or locked, or another program holds it
/// for too long.
#[expect(
    clippy::disallowed_methods,
    reason = "every call here blocks, and this one for less than two seconds"
)]
pub fn lock(data: &Path, acct: AcctId, what: Locked) -> std::io::Result<Option<std::fs::File>> {
    let name = match what {
        Locked::Account => "settings.lock",
        Locked::Rooms => "rooms.lock",
    };
    let opened = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory(data, acct).join(name));
    match opened {
        Ok(file) => {
            let begun = Instant::now();
            loop {
                match file.try_lock() {
                    Ok(()) => return Ok(Some(file)),
                    Err(TryLockError::WouldBlock) if begun.elapsed() < PATIENCE => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(TryLockError::WouldBlock) => return Err(ErrorKind::TimedOut.into()),
                    Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => {
                        return Ok(None);
                    }
                    Err(TryLockError::Error(e)) => return Err(e),
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::super::secrets::FileStore;
    use super::*;

    /// One account's file does not open in another's place, though both are
    /// sealed under one key; and neither shows its text or its length.
    #[test]
    fn a_file_opens_for_its_own_account_only() {
        let data = std::env::temp_dir().join(format!("kyubi-acct-settings-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&data);
        let store = FileStore::new(&data.join("secrets")).expect("a store");
        let key = StateKey::create(&store).expect("a state key");
        let (one, other) = (AcctId::new_random(), AcctId::new_random());
        assert_eq!(read(&data, one, &key), RoomsRead::Missing);
        assert!(
            lock(&data, one, Locked::Account)
                .expect("no error")
                .is_none()
        );
        assert!(!directory(&data, one).exists(), "a lock makes nothing");
        let text = Zeroizing::new("device den".to_owned());
        write(&data, one, &key, &text).expect_err("a removed account gets nothing back");
        assert!(!directory(&data, one).exists());
        std::fs::create_dir_all(directory(&data, one)).expect("a directory");
        write(&data, one, &key, &text).expect("written");
        assert_eq!(read(&data, one, &key), RoomsRead::Text(text));
        let file = directory(&data, one).join(SETTINGS_FILE);
        let bytes = std::fs::read(&file).expect("the file");
        assert!(!bytes.windows(3).any(|w| w == b"den"));
        assert!(bytes.len() > 4096);

        std::fs::create_dir_all(directory(&data, other)).expect("a directory");
        std::fs::copy(&file, directory(&data, other).join(SETTINGS_FILE)).expect("copied");
        assert_eq!(read(&data, other, &key), RoomsRead::Unread);
        discard(&data, other).expect("set aside");
        assert_eq!(read(&data, other, &key), RoomsRead::Missing);

        let held = lock(&data, one, Locked::Account).expect("no error");
        assert!(held.is_some());
        let late = lock(&data, one, Locked::Account).expect_err("held for too long");
        assert_eq!(late.kind(), ErrorKind::TimedOut);
        let again = std::fs::File::open(directory(&data, one).join("settings.lock"))
            .expect("the lock file");
        again.try_lock().expect_err("held");
        drop(lock(&data, one, Locked::Rooms).expect("the rooms' lock is another"));
        drop(held);
        again.try_lock().expect("free");
        let _removed = std::fs::remove_dir_all(&data);
    }
}
