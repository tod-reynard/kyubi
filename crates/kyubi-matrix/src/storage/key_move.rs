// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moving the installation's keys between a keyring and the key file
//! (D634;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#passphrase-fallback)).
//!
//! The keys themselves stay the same, so nothing they seal is written again.
//! No account may run during a move: a session is refreshed at any moment,
//! and it is written to where the keys are.
//!
//! One step decides where the keys are, the key file's appearing or its
//! renaming (ST-19). Before it, what the other place needs is complete there;
//! after it, what is left behind is a copy. So a move cut short anywhere is
//! either not made or made, and may be begun again. What is left behind goes
//! at a later start: the keyring's copies once the passphrase has opened the
//! file ([`forget`], ST-25), the old file once the keyring has kept the keys
//! for a week ([`see_to_old_file`], ST-30).

use kyubi_core::storage::{
    Held, KeyMove, KeyMoveRefusal, OldFileStep, forget_in_keyring, key_move_admitted,
    old_keys_file_step,
};
use zeroize::Zeroizing;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use super::key_file::{KEYS_FILE, Keys};
use super::sealed::{Purpose, SealError, write_sealed};
use super::session::session_path;
use super::{
    AcctId, KeyFileError, PassphraseStore, Registry, RegistryError, SecretName, SecretStore,
    StateKey, StoreError, StoreKey, Stretch, Unlocking,
};

/// The key file that a move to the keyring left behind.
pub const OLD_KEYS_FILE: &str = "keys.enc.old";

/// The empty file that says that the keyring still holds copies.
const OWED_FILE: &str = "keyring-copies";

/// The keys were not moved. Whatever holds them held them before.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    /// The core refuses the move (ST-29).
    #[error("{}", refusal(*.0))]
    Refused(KeyMoveRefusal),
    /// The keyring holds no state key, or one that is no key.
    #[error("the keyring does not hold Kyubi's own key")]
    NoStateKey,
    /// The keyring could not be read or written.
    #[error("the keyring could not be used")]
    Keyring(#[source] StoreError),
    /// A session could not be sealed into its account's directory.
    #[error("a session could not be saved")]
    Session(#[source] SealError),
    /// The key file could not be made, read or deleted.
    #[error(transparent)]
    KeyFile(#[from] KeyFileError),
    /// What was written did not read back the same.
    #[error("the keys did not read back as they were written")]
    ReadBack,
}

/// Why the core refuses a move, for the person who asked.
fn refusal(why: KeyMoveRefusal) -> &'static str {
    match why {
        KeyMoveRefusal::AlreadyThere => "the keys are there already",
        KeyMoveRefusal::NoKeyring => "the system's keyring does not open",
        KeyMoveRefusal::AnothersKeys => {
            "the system's keyring holds the keys of another Kyubi folder on this computer"
        }
        KeyMoveRefusal::FixtureStore => "a test's keys are not moved",
    }
}

/// A key of 32 bytes under `name`; one of another length is an error, since
/// a move would drop it.
fn key(store: &dyn SecretStore, name: SecretName) -> Result<Option<KeyBytes>, StoreError> {
    store
        .get(name)?
        .map(|bytes| {
            let bytes: [u8; 32] = bytes
                .as_slice()
                .try_into()
                .map_err(|_len| StoreError::BadName)?;
            Ok(Zeroizing::new(bytes))
        })
        .transpose()
}

/// A key, wiped when dropped.
type KeyBytes = Zeroizing<[u8; 32]>;

/// What `keyring` holds under `name`, against `ours`. What cannot be read
/// counts as another's.
fn held(keyring: &dyn SecretStore, name: SecretName, ours: &KeyBytes) -> Held {
    match key(keyring, name) {
        Ok(None) => Held::Absent,
        Ok(Some(theirs)) if theirs == *ours => Held::Same,
        Ok(Some(_)) | Err(_) => Held::Different,
    }
}

/// Moves the keys of `accounts` and the state key out of `keyring` into a new
/// key file of `data`, and their sessions into each account's `session.enc`.
/// The keyring keeps what it had until [`forget`]. Blocks for as long as the
/// passphrase takes to stretch, twice.
///
/// # Errors
///
/// Any [`MoveError`]; the keyring is the place of the keys then, as before.
pub fn to_passphrase(
    keyring: &dyn SecretStore,
    data: &Path,
    accounts: &[AcctId],
    with: Unlocking<'_>,
    stretch: Stretch,
) -> Result<(), MoveError> {
    key_move_admitted(keyring.kind(), KeyMove::ToPassphrase, true, Held::Absent)
        .map_err(MoveError::Refused)?;
    let state = key(keyring, SecretName::StateKey)
        .map_err(MoveError::Keyring)?
        .ok_or(MoveError::NoStateKey)?;
    let mut stores = BTreeMap::new();
    for &acct in accounts {
        // An account without a key is locked already, and stays so.
        let Some(store) = key(keyring, SecretName::StoreKey(acct)).map_err(MoveError::Keyring)?
        else {
            continue;
        };
        if let Some(session) = keyring
            .get(SecretName::Session(acct))
            .map_err(MoveError::Keyring)?
        {
            write_sealed(
                &session_path(data, acct),
                &store,
                Purpose::Session,
                &session,
            )
            .map_err(MoveError::Session)?;
        }
        stores.insert(acct, store);
    }
    let keys = Keys { state, stores };
    // Before the move is made, so that no copy is forgotten about. Where it
    // is not made, the file says nothing: the keyring is in use then.
    std::fs::write(data.join(OWED_FILE), [])
        .map_err(|e| MoveError::KeyFile(KeyFileError::Io("written", e)))?;
    PassphraseStore::take_over(data, with, stretch, keys.clone())?;
    // Read as the next start will. A file that does not open would shut the
    // accounts out, so it goes and the keyring stays the place.
    let read = PassphraseStore::open(data, with);
    if !read.as_ref().is_ok_and(|store| store.keys() == keys) {
        std::fs::remove_file(data.join(KEYS_FILE))
            .map_err(|e| MoveError::KeyFile(KeyFileError::Io("deleted", e)))?;
        return Err(read.err().map_or(MoveError::ReadBack, MoveError::KeyFile));
    }
    Ok(())
}

/// Moves the keys of `store` into `keyring`, and renames the key file once
/// every one reads back the same. The sessions stay in `session.enc`, where
/// a session is looked for beside any keyring.
///
/// # Errors
///
/// Any [`MoveError`]; the key file is the place of the keys then, as before.
pub fn to_keyring(
    store: &PassphraseStore,
    keyring: &dyn SecretStore,
    data: &Path,
) -> Result<(), MoveError> {
    // No other kyubi adds a key to the file while it is read and renamed.
    let _locked = store.lock_file()?;
    if !store.is_as_on_disk()? {
        return Err(MoveError::ReadBack);
    }
    let keys = store.keys();
    key_move_admitted(
        store.kind(),
        KeyMove::ToKeyring,
        true,
        held(keyring, SecretName::StateKey, &keys.state),
    )
    .map_err(MoveError::Refused)?;
    let all = || {
        std::iter::once((SecretName::StateKey, &keys.state)).chain(
            keys.stores
                .iter()
                .map(|(acct, key)| (SecretName::StoreKey(*acct), key)),
        )
    };
    for (name, key) in all() {
        keyring
            .set(name, key.as_slice())
            .map_err(MoveError::Keyring)?;
    }
    for (name, key) in all() {
        if held(keyring, name, key) != Held::Same {
            return Err(MoveError::ReadBack);
        }
    }
    // A session in the keyring is looked at first, and one there now is from
    // before the passphrase: older than the file's.
    for &acct in keys.stores.keys() {
        if session_path(data, acct)
            .try_exists()
            .map_err(|e| MoveError::KeyFile(KeyFileError::Io("looked for", e)))?
        {
            keyring
                .delete(SecretName::Session(acct))
                .map_err(MoveError::Keyring)?;
        }
    }
    retire(data).map_err(|e| MoveError::KeyFile(KeyFileError::Io("renamed", e)))
}

/// Renames the key file to the old one's name, and has its time of change
/// say when that was.
fn retire(data: &Path) -> std::io::Result<()> {
    let (file, old) = (data.join(KEYS_FILE), data.join(OLD_KEYS_FILE));
    // The time first: a rename without it would have the file look as old as
    // the last account that was added.
    std::fs::File::options()
        .write(true)
        .open(&file)?
        .set_modified(SystemTime::now())?;
    std::fs::rename(file, old)
}

/// Sees to what a move to the keyring left behind, before the secret store
/// is chosen: puts the old file back where the keyring forgot the keys, or
/// deletes it after a week in which it did not (ST-30). `keyring` is `None`
/// where none opens. A file beside a new key file stays until [`forget`]
/// asks again, when that one has opened. Not for a harness root, whose keys
/// are in no keyring.
///
/// # Errors
///
/// When the files cannot be looked at or changed.
pub fn see_to_old_file(
    keyring: Option<&dyn SecretStore>,
    data: &Path,
) -> std::io::Result<OldFileStep> {
    let keys_file = data.join(KEYS_FILE).try_exists()?;
    // What a key file holds is not known before its passphrase.
    let keyring = keyring.filter(|_| !keys_file);
    old_file_step(keyring, data, keys_file)
}

/// Asks the core what becomes of the old key file, and does it. `place` is
/// where the keys are, as far as it can be read.
fn old_file_step(
    place: Option<&dyn SecretStore>,
    data: &Path,
    keys_file: bool,
) -> std::io::Result<OldFileStep> {
    let old = data.join(OLD_KEYS_FILE);
    if !old.try_exists()? {
        return Ok(OldFileStep::Nothing);
    }
    let registry = data.join(super::registry::REGISTRY_FILE).try_exists()?;
    let (state_key, all_keys) = match place {
        Some(place) => holds(place, data),
        None => (None, false),
    };
    let days = days_since(&old)?;
    let step = old_keys_file_step(true, keys_file, registry, state_key, all_keys, days);
    match step {
        OldFileStep::PutBack => std::fs::rename(old, data.join(KEYS_FILE))?,
        OldFileStep::Delete => std::fs::remove_file(old)?,
        OldFileStep::Nothing => {}
    }
    Ok(step)
}

/// Whether `place` holds the key that opens the registry, `None` where that
/// cannot be told, and whether it holds one for each account in it.
fn holds(place: &dyn SecretStore, data: &Path) -> (Option<bool>, bool) {
    let state = match StateKey::read(place) {
        Ok(Some(state)) => state,
        Ok(None) => return (Some(false), false),
        Err(_) => return (None, false),
    };
    match Registry::load(data, &state) {
        Ok(None) => (Some(true), true),
        Ok(Some(registry)) => {
            let has = |acct| matches!(StoreKey::read(place, acct), Ok(Some(_)));
            let all = registry.accounts.iter().all(|entry| has(entry.acct));
            (Some(true), all)
        }
        // Sealed under another key, or damaged; the old file's key may open
        // it.
        Err(RegistryError::Unreadable) => (Some(false), false),
        Err(_) => (None, false),
    }
}

/// Puts everything a lost passphrase locks into a new folder of its own in
/// `data`, whose name it answers, so that the next start begins anew (D634,
/// "Start over"). Deletes nothing.
///
/// # Errors
///
/// When something cannot be moved. The key file goes last, so the next start
/// asks for the passphrase again and this can be done again; each time makes
/// its own folder.
pub fn put_aside(data: &Path) -> std::io::Result<String> {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut n = 0;
    let folder = loop {
        let name = format!("locked-{}", secs + n);
        match std::fs::create_dir(data.join(&name)) {
            Ok(()) => break name,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    };
    let to = data.join(&folder);
    for name in [
        "session",
        "accounts",
        super::registry::REGISTRY_FILE,
        OLD_KEYS_FILE,
        KEYS_FILE,
    ] {
        match std::fs::rename(data.join(name), to.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            Ok(()) | Err(_) => {}
        }
    }
    Ok(folder)
}

/// Whole days since `file` was changed; none where the clock went back.
fn days_since(file: &Path) -> std::io::Result<u64> {
    let then = std::fs::metadata(file)?.modified()?;
    Ok(SystemTime::now()
        .duration_since(then)
        .map_or(0, |since| since.as_secs() / 86_400))
}

/// Whether a move to a passphrase left copies in the keyring that were not
/// all deleted yet. Without this a start with a passphrase would open the
/// system's keyring each time, which may ask for its own password.
#[must_use]
pub fn forgetting_owed(data: &Path) -> bool {
    data.join(OWED_FILE).try_exists().unwrap_or(false)
}

/// Deletes from `keyring` what `store`, the store in use, holds as well: what
/// a move to a passphrase left there. Which entry goes is the core's answer
/// (ST-25), and it asks whether the file on the disk holds the keys now, not
/// only this run's memory. A session goes once its account's `session.enc`
/// is there. An old key file from an earlier move is seen to as well
/// (ST-30). Does nothing where no move owes it ([`forgetting_owed`]). Answers
/// how many keys went.
///
/// # Errors
///
/// When the keyring or the disk does not delete one; the rest is tried at
/// the next start.
pub fn forget(
    store: &PassphraseStore,
    keyring: &dyn SecretStore,
    data: &Path,
) -> Result<usize, StoreError> {
    if !forgetting_owed(data) {
        return Ok(0);
    }
    let _locked = store.lock_file().map_err(StoreError::KeyFile)?;
    // A file that is gone, or was changed since, holds nothing for sure.
    let on_disk = store.is_as_on_disk().unwrap_or(false);
    let goes = |held| forget_in_keyring(store.kind(), held, on_disk);
    let keys = store.keys();
    let mut gone = 0;
    for (&acct, ours) in &keys.stores {
        let name = SecretName::StoreKey(acct);
        if goes(held(keyring, name, ours)) {
            // The session first: the key beside it is what says that both
            // are copies.
            if session_path(data, acct).try_exists().unwrap_or(false) {
                keyring.delete(SecretName::Session(acct))?;
            }
            keyring.delete(name)?;
            gone += 1;
        }
    }
    if goes(held(keyring, SecretName::StateKey, &keys.state)) {
        keyring.delete(SecretName::StateKey)?;
        gone += 1;
    }
    if on_disk {
        let _step =
            old_file_step(Some(store), data, true).map_err(|e| StoreError::File("deleted", e))?;
    }
    std::fs::remove_file(data.join(OWED_FILE)).map_err(|e| StoreError::File("deleted", e))?;
    Ok(gone)
}

#[cfg(test)]
mod tests;
