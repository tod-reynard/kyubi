// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The random keys kyubi keeps in the keyring: each account's 32-byte store
//! key, passed to matrix-sdk through `SqliteStoreConfig::key` (D14), and
//! the installation's state key, which seals kyubi's state files (D32).
//!
//! Creating a key replaces any key under the same name, so a caller creates
//! one only where its decision says the key is new: an account being added,
//! or a first start.

use std::fmt;

use kyubi_platform::secret_mem::SecretKey;

use super::secrets::{AcctId, SecretName, SecretStore, StoreError};

/// A 32-byte key from the OS random number generator, zeroed on drop.
pub(super) fn random_key() -> Result<SecretKey, StoreError> {
    SecretKey::filled(|key| getrandom::fill(key).map_err(|_rng| StoreError::Random))
}

/// A 64-bit seed from the OS random number generator, for a delay the core
/// computes from it (D11): the first eight bytes of a fresh random key.
///
/// # Errors
///
/// [`StoreError::Random`] when the OS gives no randomness.
pub fn random_seed() -> Result<u64, StoreError> {
    let key = random_key()?;
    let raw = key.first_chunk::<8>().ok_or(StoreError::Random)?;
    Ok(u64::from_le_bytes(*raw))
}

/// The key that a secret store holds as `bytes`.
pub(super) fn from_stored(bytes: &[u8]) -> Result<SecretKey, StoreError> {
    let bytes = bytes.try_into().map_err(|_len| StoreError::BadName)?;
    Ok(SecretKey::copied(bytes))
}

/// An account's store key: the key matrix-sdk-sqlite encrypts the
/// account's stores with (D14).
pub struct StoreKey(SecretKey);

impl StoreKey {
    /// Creates a random store key for `acct` and stores it, replacing any
    /// key the account had.
    ///
    /// # Errors
    ///
    /// When the OS gives no randomness or the store cannot be written.
    pub fn create(store: &dyn SecretStore, acct: AcctId) -> Result<Self, StoreError> {
        let key = random_key()?;
        store.set(SecretName::StoreKey(acct), key.as_slice())?;
        Ok(Self(key))
    }

    /// Reads `acct`'s store key; `None` when it has none, which makes the
    /// account locked.
    ///
    /// # Errors
    ///
    /// When the store cannot be read or the entry is not 32 bytes.
    pub fn read(store: &dyn SecretStore, acct: AcctId) -> Result<Option<Self>, StoreError> {
        store
            .get(SecretName::StoreKey(acct))?
            .map(|bytes| from_stored(&bytes).map(Self))
            .transpose()
    }

    /// The key's bytes, for `SqliteStoreConfig::key` and the session seal.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The same key once more, for a part of the account that outlives the
    /// borrow it was built with.
    pub(crate) fn again(&self) -> Self {
        Self(SecretKey::copied(&self.0))
    }
}

impl fmt::Debug for StoreKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StoreKey(..)")
    }
}

/// The installation's state key, under service `kyubi`, user
/// `app/state-key` (D32).
pub struct StateKey(SecretKey);

impl StateKey {
    /// Creates a random state key and stores it, replacing any there was.
    ///
    /// # Errors
    ///
    /// When the OS gives no randomness or the store cannot be written.
    pub fn create(store: &dyn SecretStore) -> Result<Self, StoreError> {
        let key = random_key()?;
        store.set(SecretName::StateKey, key.as_slice())?;
        Ok(Self(key))
    }

    /// Reads the state key; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When the store cannot be read or the entry is not 32 bytes.
    pub fn read(store: &dyn SecretStore) -> Result<Option<Self>, StoreError> {
        store
            .get(SecretName::StateKey)?
            .map(|bytes| from_stored(&bytes).map(Self))
            .transpose()
    }

    /// The key's bytes, for the seal.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for StateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StateKey(..)")
    }
}
