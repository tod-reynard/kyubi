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
//! going (ST-19). Before it, what the other place needs is complete there;
//! after it, what is left behind is a copy. So a move cut short anywhere is
//! either not made or made, and may be begun again.

use kyubi_core::dirs::RootSource;
use kyubi_core::storage::{Held, KeyMove, KeyMoveRefusal, forget_in_keyring, key_move_admitted};
use zeroize::Zeroizing;

use std::collections::BTreeMap;
use std::path::Path;

use super::key_file::{KEYS_FILE, Keys};
use super::sealed::{Purpose, SealError, write_sealed};
use super::session::session_path;
use super::{
    AcctId, KeyFileError, PassphraseStore, SecretName, SecretStore, StoreError, Stretch, Unlocking,
};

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
    PassphraseStore::take_over(data, with, stretch, keys.clone())?;
    // Read as the next start will. A file that does not open would shut the
    // accounts out, so it goes and the keyring stays the place.
    let read = PassphraseStore::open(data, with);
    if !read.as_ref().is_ok_and(|store| store.keys() == keys) {
        remove(data)?;
        return Err(read.err().map_or(MoveError::ReadBack, MoveError::KeyFile));
    }
    Ok(())
}

/// Moves the keys of `store` into `keyring`, and deletes the key file once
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
    // No other kyubi adds a key to the file while it is read and deleted.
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
    remove(data)
}

/// Deletes the key file.
fn remove(data: &Path) -> Result<(), MoveError> {
    std::fs::remove_file(data.join(KEYS_FILE))
        .map_err(|e| MoveError::KeyFile(KeyFileError::Io("deleted", e)))
}

/// Deletes from `keyring` what `store`, the store in use, holds as well: what
/// a move to a passphrase left there. Which entry goes is the core's answer
/// (ST-25). A session goes once its account's `session.enc` is there. Answers
/// how many entries went.
///
/// # Errors
///
/// When the keyring does not delete an entry; the rest is tried at the next
/// start.
pub fn forget(
    store: &PassphraseStore,
    keyring: &dyn SecretStore,
    data: &Path,
    root: RootSource,
) -> Result<usize, StoreError> {
    let keys = store.keys();
    let mut gone = 0;
    for (&acct, ours) in &keys.stores {
        let name = SecretName::StoreKey(acct);
        let copy = held(keyring, name, ours);
        // The session first: its account's key is what says that both are
        // copies.
        if forget_in_keyring(store.kind(), copy, false, root) {
            if session_path(data, acct).try_exists().unwrap_or(false) {
                keyring.delete(SecretName::Session(acct))?;
            }
            keyring.delete(name)?;
            gone += 1;
        }
    }
    let copy = held(keyring, SecretName::StateKey, &keys.state);
    if forget_in_keyring(store.kind(), copy, true, root) {
        keyring.delete(SecretName::StateKey)?;
        gone += 1;
    }
    Ok(gone)
}

#[cfg(test)]
mod tests;
