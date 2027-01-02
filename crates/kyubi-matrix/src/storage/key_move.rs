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
//! for a week ([`see_to_old_file`]) or a new key file has opened that holds
//! them all ([`see_to_old_file_beside`], ST-30).

use kyubi_core::storage::{
    Held, KeyMove, KeyMoveRefusal, OldFileStep, forget_in_keyring, key_move_admitted,
    old_keys_file_step,
};
use kyubi_platform::secret_mem::SecretKey;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use super::exits::EXITS_FILE;
use super::key_file::{KEYS_FILE, Keys};
use super::keys::from_stored;
use super::registry::REGISTRY_FILE;
use super::sealed::{
    Purpose, SealError, flush_name, read_sealed, set_aside, write_atomically, write_sealed,
};
use super::session::session_path;
use super::{
    AcctId, KeyFileError, PassphraseStore, Registry, SecretName, SecretStore, StateKey, StoreError,
    StoreKey, Stretch, Unlocking,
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

/// The old key file was not seen to.
#[derive(Debug, thiserror::Error)]
pub enum OldFileError {
    /// The keyring opens and does not say whether it holds the state key.
    #[error("the keyring does not say whether it holds the keys")]
    Silent,
    /// The files could not be looked at or changed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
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
fn key(store: &dyn SecretStore, name: SecretName) -> Result<Option<SecretKey>, StoreError> {
    store
        .get(name)?
        .map(|bytes| from_stored(&bytes))
        .transpose()
}

/// What `keyring` holds under `name`, against `ours`.
///
/// # Errors
///
/// When the keyring does not say, which is no answer: taken for another's
/// key, ours would be left there for good.
fn held(keyring: &dyn SecretStore, name: SecretName, ours: &SecretKey) -> Result<Held, StoreError> {
    Ok(match keyring.get(name)? {
        None => Held::Absent,
        Some(theirs) if theirs.as_slice() == ours.as_slice() => Held::Same,
        Some(_) => Held::Different,
    })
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
    write_atomically(&data.join(OWED_FILE), &[])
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
    // One from an earlier move goes if this file holds all that it can say of;
    // otherwise it may have the only copy of a key, and is not written over.
    let _step = see_to_old_file_beside(store, data)?;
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
        held(keyring, SecretName::StateKey, &keys.state).map_err(MoveError::Keyring)?,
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
        if held(keyring, name, key).map_err(MoveError::Keyring)? != Held::Same {
            return Err(MoveError::ReadBack);
        }
    }
    // A session in the keyring is looked at first, and one there now is from
    // before the passphrase: older than the file's.
    for &acct in keys.stores.keys() {
        if session_file_stands(data, acct)
            .map_err(|e| MoveError::KeyFile(KeyFileError::Io("looked for", e)))?
        {
            keyring
                .delete(SecretName::Session(acct))
                .map_err(MoveError::Keyring)?;
        }
    }
    retire(data).map_err(|e| MoveError::KeyFile(KeyFileError::Io("renamed", e)))
}

/// Whether the session of `acct` is in its own file, there to stay, so that a
/// copy elsewhere may go.
fn session_file_stands(data: &Path, acct: AcctId) -> std::io::Result<bool> {
    let file = session_path(data, acct);
    let there = file.try_exists()?;
    if there {
        flush_name(&file)?;
    }
    Ok(there)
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
    let _earlier = set_aside(&old, u32::MAX)?;
    std::fs::rename(file, old)?;
    // The keys are in both places: whichever name is there after a power
    // cut, one of them counts and is whole.
    let _tried = flush_name(&data.join(OLD_KEYS_FILE));
    Ok(())
}

/// Sees to what a move to the keyring left behind, before the secret store
/// is chosen: puts the old file back where the keyring forgot the keys, or
/// deletes it after a week in which it did not (ST-30). `keyring` is `None`
/// where none opens, and then nothing changes: an account that was added since
/// the move has its key in the keyring alone. A file beside a new key file
/// stays until that one has opened ([`see_to_old_file_beside`]). Not for a
/// harness root, whose keys are in no keyring.
///
/// # Errors
///
/// When the files cannot be looked at or changed, or the keyring opens and
/// does not say whether it holds the state key. The start does not ask that
/// keyring again: it might take a second answer for the truth and begin a new
/// list of accounts.
pub fn see_to_old_file(
    keyring: Option<&dyn SecretStore>,
    data: &Path,
) -> Result<OldFileStep, OldFileError> {
    let keys_file = data.join(KEYS_FILE).try_exists()?;
    // What a key file holds is not known before its passphrase.
    let keyring = keyring.filter(|_| !keys_file);
    old_file_step(keyring, data, keys_file)
}

/// Asks again at every start in which a passphrase has opened the key file,
/// now `store`: an old one beside it, which may open with a passphrase that
/// was given up, goes once this one holds every key on the disk (ST-30).
///
/// # Errors
///
/// When the files cannot be read or changed; the old one stays then.
pub fn see_to_old_file_beside(
    store: &PassphraseStore,
    data: &Path,
) -> Result<OldFileStep, KeyFileError> {
    if !old_file_left(data) {
        return Ok(OldFileStep::Nothing);
    }
    let _locked = store.lock_file()?;
    let place = store.is_as_on_disk()?.then_some(store as &dyn SecretStore);
    flush_name(&data.join(KEYS_FILE)).map_err(|e| KeyFileError::Io("written", e))?;
    old_file_step(place, data, true).map_err(|e| {
        let e = match e {
            OldFileError::Io(e) => e,
            // A store that is open answers.
            OldFileError::Silent => std::io::Error::other(e),
        };
        KeyFileError::Io("deleted", e)
    })
}

/// Whether a move to the keyring left a key file. A window that says why
/// kyubi does not open has more to say then.
#[must_use]
pub fn old_file_left(data: &Path) -> bool {
    data.join(OLD_KEYS_FILE).try_exists().unwrap_or(true)
}

/// Goes back to the old key file because the user says so, where the keyring
/// that has the keys now is gone for good: opens it with `with`, and only then
/// gives it the key file's name, since a key file always wins over a keyring
/// (ST-19). An account that was added since the move is locked from here on:
/// its key was in the keyring alone, and stays there. The copies of the file's
/// own keys go from the keyring as after any move ([`forget`]), if it ever
/// opens again. The caller holds the data directory's lock, and no account
/// runs. Blocks for as long as the passphrase takes to stretch.
///
/// # Errors
///
/// [`KeyFileError::Exists`] when there is a key file, which is never written
/// over; [`KeyFileError::Closed`] when `with` does not open the old one;
/// [`KeyFileError::Damaged`] when that is no key file, or its keys do not
/// open the list of accounts; otherwise when memory or the disk fails.
/// Nothing was changed then.
pub fn go_back(data: &Path, with: Unlocking<'_>) -> Result<PassphraseStore, KeyFileError> {
    let file = data.join(KEYS_FILE);
    if file
        .try_exists()
        .map_err(|e| KeyFileError::Io("looked for", e))?
    {
        return Err(KeyFileError::Exists);
    }
    let store = PassphraseStore::open_from(OLD_KEYS_FILE, data, with)?;
    let state = store.keys().state;
    match read_sealed(&data.join(REGISTRY_FILE), &state, Purpose::Registry) {
        Ok(_) => {}
        Err(SealError::Io(what, e)) => return Err(KeyFileError::Io(what, e)),
        Err(_) => return Err(KeyFileError::Damaged),
    }
    write_atomically(&data.join(OWED_FILE), &[]).map_err(|e| KeyFileError::Io("written", e))?;
    std::fs::rename(data.join(OLD_KEYS_FILE), &file).map_err(|e| KeyFileError::Io("renamed", e))?;
    // Whichever name is there after a power cut, the file is whole.
    let _tried = flush_name(&file);
    Ok(store)
}

/// Asks the core what becomes of the old key file, and does it. `place` is
/// where the keys are, as far as it can be read.
fn old_file_step(
    place: Option<&dyn SecretStore>,
    data: &Path,
    keys_file: bool,
) -> Result<OldFileStep, OldFileError> {
    let old = data.join(OLD_KEYS_FILE);
    if !old.try_exists()? {
        return Ok(OldFileStep::Nothing);
    }
    let registry = data.join(REGISTRY_FILE).try_exists()?;
    let (state_key, all_keys) = match place {
        Some(place) => holds(place, data),
        None => (None, false),
    };
    if state_key.is_none() && place.is_some() {
        return Err(OldFileError::Silent);
    }
    let step = old_keys_file_step(
        true,
        keys_file,
        registry,
        state_key,
        all_keys,
        days_since(&old),
    );
    match step {
        OldFileStep::PutBack => std::fs::rename(old, data.join(KEYS_FILE))?,
        OldFileStep::Delete => std::fs::remove_file(old)?,
        OldFileStep::Nothing => {}
    }
    Ok(step)
}

/// Whether `place` holds the key that opens the registry, `None` where that
/// cannot be told, and whether it holds one for each account in it. The old
/// file itself is closed, so nobody can ask whether every key *it* has is
/// there: an account that lost its key everywhere keeps it until that account
/// is removed.
fn holds(place: &dyn SecretStore, data: &Path) -> (Option<bool>, bool) {
    let state = match StateKey::read(place) {
        Ok(Some(state)) => state,
        Ok(None) => return (Some(false), false),
        Err(_) => return (None, false),
    };
    let file = data.join(REGISTRY_FILE);
    match read_sealed(&file, state.as_bytes(), Purpose::Registry) {
        Ok(None) => (Some(true), true),
        Ok(Some(_)) => {
            let has = |acct| matches!(StoreKey::read(place, acct), Ok(Some(_)));
            // One of a later version opens, and does not say its accounts.
            let all = matches!(
                Registry::load(data, &state),
                Ok(Some(registry)) if registry.accounts.iter().all(|entry| has(entry.acct))
            );
            (Some(true), all)
        }
        // Sealed under another key, or damaged; the old file's key may open
        // it.
        Err(SealError::Unreadable) => (Some(false), false),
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
        REGISTRY_FILE,
        EXITS_FILE,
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

/// Whole days since `file` was changed by this computer's clock; none where
/// it went back or nothing says when that was. A clock that jumps ahead ends
/// the week early, while the keyring holds every key.
fn days_since(file: &Path) -> u64 {
    std::fs::metadata(file)
        .and_then(|about| about.modified())
        .ok()
        .and_then(|then| SystemTime::now().duration_since(then).ok())
        .map_or(0, |since| since.as_secs() / 86_400)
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
/// is there. Does nothing where no move owes it ([`forgetting_owed`]), and
/// owes it on until the keyring has said of every key that it is gone or is
/// not ours. Answers how many keys went.
///
/// The keyring may ask the user something first, so nothing is locked while
/// it is read: an account can be added meanwhile.
///
/// # Errors
///
/// When the keyring or the disk does not answer or delete one; the rest is
/// tried at the next start.
pub fn forget(
    store: &PassphraseStore,
    keyring: &dyn SecretStore,
    data: &Path,
) -> Result<usize, StoreError> {
    if !forgetting_owed(data) {
        return Ok(0);
    }
    let keys = store.keys();
    let mut gone = 0;
    let mut all_asked = true;
    let state = (SecretName::StateKey, &keys.state, None);
    let accounts = keys
        .stores
        .iter()
        .map(|(&acct, key)| (SecretName::StoreKey(acct), key, Some(acct)));
    // The state key last: the others are nothing without the registry.
    for (name, ours, acct) in accounts.chain([state]) {
        let held = held(keyring, name, ours)?;
        if held != Held::Same {
            continue;
        }
        let _locked = store.lock_file().map_err(StoreError::KeyFile)?;
        // A file that was changed since holds nothing for sure, nor does one
        // whose account was removed while the keyring asked.
        let on_disk = store.is_as_on_disk().map_err(StoreError::KeyFile)?
            && self::held(store, name, ours)? == Held::Same;
        all_asked &= on_disk;
        if !forget_in_keyring(store.kind(), held, on_disk) {
            continue;
        }
        let flushed = |e| StoreError::File("written", e);
        flush_name(&data.join(KEYS_FILE)).map_err(flushed)?;
        // The session first: the key beside it is what says that both are
        // copies.
        if let Some(acct) = acct
            && session_file_stands(data, acct).map_err(flushed)?
        {
            keyring.delete(SecretName::Session(acct))?;
        }
        keyring.delete(name)?;
        gone += 1;
    }
    if all_asked {
        std::fs::remove_file(data.join(OWED_FILE)).map_err(|e| StoreError::File("deleted", e))?;
    }
    Ok(gone)
}

#[cfg(test)]
mod tests;
