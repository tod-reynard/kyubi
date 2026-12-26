// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key file, `<data>/keys.enc`: where kyubi keeps its keys when no
//! keyring opens (D14, D392;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#passphrase-fallback)).
//!
//! It holds the state key and every account's store key, sealed with
//! XChaCha20-Poly1305 under a key that Argon2id derives from one passphrase.
//! The layout (`KYK1`, all numbers little-endian):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | `KYK1` |
//! | 4 | 1 | version, 1 |
//! | 5 | 3 | zero |
//! | 8 | 4 | Argon2id memory in KiB |
//! | 12 | 4 | Argon2id passes |
//! | 16 | 4 | Argon2id lanes |
//! | 20 | 16 | salt |
//! | 36 | 24 | nonce, new at every write |
//! | 60 | | the sealed keys and their tag |
//!
//! The first 60 bytes are the associated data, so none can be changed. The
//! sealed keys are the state key's 32 bytes, then for each account the 16
//! bytes of its `acct-id` and the 32 of its store key.
//!
//! Sessions are not kept here: the core sends every session of such a store
//! to the account's own `session.enc` (`session_place`, ST-9), so a refreshed
//! token never writes this file. [`PassphraseStore`] refuses one all the same,
//! as [`StoreError::TooLarge`].
//!
//! Key files (D634) may have to be there beside the passphrase. The header
//! does not say so: a wrong passphrase, a missing key file and a changed file
//! all look alike.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead as _, Generate as _, KeyInit as _, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use kyubi_core::storage::{PassphraseStart, passphrase_start};
use kyubi_platform::secret_mem::SecretKey;
use zeroize::Zeroizing;

use super::keys::{from_stored, random_key};
use super::secrets::{AcctId, SecretName, SecretStore, StoreError};

/// The key file's name in the data directory.
pub const KEYS_FILE: &str = "keys.enc";

/// The file whose lock a write of the key file holds. It stays empty: the key
/// file itself is replaced at each write, and its lock with it.
const LOCK_FILE: &str = "keys.lock";

/// What the file starts with: the format and its version, then three bytes
/// that are zero.
const MAGIC: &[u8; 8] = b"KYK1\x01\0\0\0";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
/// The authenticated plain part.
const HEADER_LEN: usize = MAGIC.len() + 3 * 4 + SALT_LEN + NONCE_LEN;
/// The header up to the nonce: what stays the same from write to write.
const FIXED_LEN: usize = HEADER_LEN - NONCE_LEN;

/// A key, wiped when dropped.
type KeyBytes = SecretKey;

/// The numbers Argon2id is run with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// Memory in KiB.
    pub m_kib: u32,
    /// Passes over the memory.
    pub passes: u32,
    /// Lanes.
    pub lanes: u32,
}

impl Stretch {
    /// What a new key file gets: 64 MiB, 3 passes and 4 lanes, the second
    /// recommended option of RFC 9106, section 4 (D392).
    pub const CHOSEN: Self = Self {
        m_kib: 65_536,
        passes: 3,
        lanes: 4,
    };
}

/// How much of a key file counts.
const KEY_FILE_READ: u64 = 1 << 20;

/// What the key files beside a passphrase come to: one value from all of
/// them, in no order, or none (D634).
#[derive(Clone, Default)]
pub struct KeyFiles(Option<KeyBytes>);

impl fmt::Debug for KeyFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyFiles(..)")
    }
}

impl KeyFiles {
    /// Reads the first MiB of each file and hashes them into one value. The
    /// order plays no part, and a file given twice counts once.
    ///
    /// # Errors
    ///
    /// [`KeyFileError::KeyFile`] when one cannot be read,
    /// [`KeyFileError::EmptyKeyFile`] when one holds nothing.
    pub fn read(paths: &[PathBuf]) -> Result<Self, KeyFileError> {
        if paths.is_empty() {
            return Ok(Self(None));
        }
        let mut hashes = Vec::with_capacity(paths.len());
        for path in paths {
            let mut held = Zeroizing::new(Vec::new());
            std::fs::File::open(path)
                .and_then(|file| file.take(KEY_FILE_READ).read_to_end(&mut held))
                .map_err(KeyFileError::KeyFile)?;
            if held.is_empty() {
                return Err(KeyFileError::EmptyKeyFile);
            }
            hashes.push(Zeroizing::new(blake3::derive_key(
                "kyubi key file v1",
                &held,
            )));
        }
        hashes.sort_unstable_by(|a, b| a.as_slice().cmp(b.as_slice()));
        hashes.dedup_by(|a, b| a.as_slice() == b.as_slice());
        let mut all = blake3::Hasher::new_derive_key("kyubi key files v1");
        for hash in &hashes {
            all.update(hash.as_slice());
        }
        let all = Zeroizing::new(*all.finalize().as_bytes());
        Ok(Self(Some(SecretKey::copied(&all))))
    }
}

/// What opens a `keys.enc`: a passphrase, and the key files beside it.
#[derive(Clone, Copy)]
pub struct Unlocking<'a> {
    /// The passphrase.
    pub passphrase: &'a str,
    /// The key files.
    pub key_files: &'a KeyFiles,
}

impl<'a> From<&'a str> for Unlocking<'a> {
    /// A passphrase alone.
    fn from(passphrase: &'a str) -> Self {
        const NONE: &KeyFiles = &KeyFiles(None);
        Self {
            passphrase,
            key_files: NONE,
        }
    }
}

/// The key file could not be made, opened or written.
#[derive(Debug, thiserror::Error)]
pub enum KeyFileError {
    /// The passphrase does not open the file. A changed file looks the same.
    #[error("the passphrase does not open the key file")]
    Closed,
    /// The file is no key file of this version, or asks for numbers the core
    /// refuses.
    #[error("the key file is damaged")]
    Damaged,
    /// There is a key file already, which is never replaced by a new one.
    #[error("there is a key file already")]
    Exists,
    /// There are accounts already whose keys are elsewhere, which a new key
    /// file would shut out (ST-20).
    #[error("there are accounts whose keys are not in a key file")]
    Accounts,
    /// A key file beside the passphrase could not be read.
    #[error("a key file could not be read")]
    KeyFile(#[source] std::io::Error),
    /// A key file beside the passphrase holds nothing.
    #[error("a key file is empty")]
    EmptyKeyFile,
    /// There was not enough memory to stretch the passphrase.
    #[error("there is not enough memory to use the passphrase")]
    Memory,
    /// The OS random number generator failed.
    #[error("no randomness for a new key")]
    Random,
    /// The file could not be read or written.
    #[error("the key file could not be {0}")]
    Io(&'static str, #[source] std::io::Error),
}

/// Whether `data` holds a key file, for the core's `choose_secret_store`
/// and `passphrase_start`.
///
/// # Errors
///
/// When that cannot be told: a start that guessed would make a second key
/// file, or set the accounts aside.
pub fn key_file_exists(data: &Path) -> std::io::Result<bool> {
    data.join(KEYS_FILE).try_exists()
}

/// The keys of the file.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Keys {
    pub(super) state: KeyBytes,
    pub(super) stores: BTreeMap<AcctId, KeyBytes>,
}

impl Keys {
    fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        // The whole length at once: a vector that grew would leave copies of
        // the keys behind.
        let mut out = Zeroizing::new(Vec::with_capacity(32 + self.stores.len() * 48));
        out.extend_from_slice(self.state.as_slice());
        for (acct, key) in &self.stores {
            out.extend_from_slice(&acct.as_u128().to_be_bytes());
            out.extend_from_slice(key.as_slice());
        }
        out
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (state, rest) = bytes.split_first_chunk::<32>()?;
        let (entries, rest) = rest.as_chunks::<48>();
        if !rest.is_empty() {
            return None;
        }
        let stores = entries
            .iter()
            .map(|entry| {
                let (acct, key) = entry.split_first_chunk::<16>()?;
                let key = SecretKey::copied(key.try_into().ok()?);
                Some((AcctId::from_u128(u128::from_be_bytes(*acct)), key))
            })
            .collect::<Option<_>>()?;
        Some(Self {
            state: SecretKey::copied(state),
            stores,
        })
    }
}

/// The secret store over an opened key file. The passphrase is not kept,
/// only the key it was stretched to, which seals every later write.
pub struct PassphraseStore {
    path: PathBuf,
    open: Mutex<Open>,
}

/// An opened key file.
#[derive(Clone)]
struct Open {
    seal: Seal,
    keys: Keys,
}

/// What seals the file: the header without its nonce, and the key that the
/// passphrase was stretched to with the numbers and the salt in it.
#[derive(Clone)]
struct Seal {
    fixed: [u8; FIXED_LEN],
    kek: KeyBytes,
}

impl Seal {
    /// A seal under `with`, with a new salt.
    fn new(with: Unlocking<'_>, stretch: Stretch) -> Result<Self, KeyFileError> {
        let random = random_key().map_err(|_rng| KeyFileError::Random)?;
        let salt = random
            .first_chunk::<SALT_LEN>()
            .ok_or(KeyFileError::Random)?;
        let mut fixed = Vec::with_capacity(FIXED_LEN);
        fixed.extend_from_slice(MAGIC);
        for number in [stretch.m_kib, stretch.passes, stretch.lanes] {
            fixed.extend_from_slice(&number.to_le_bytes());
        }
        fixed.extend_from_slice(salt);
        Ok(Self {
            fixed: fixed.try_into().map_err(|_len| KeyFileError::Damaged)?,
            kek: stretched(with, stretch, salt)?,
        })
    }

    /// The seal that `bytes`, a key file, has if `with` opens it.
    fn of(bytes: &[u8], with: Unlocking<'_>) -> Result<Self, KeyFileError> {
        let fixed = *bytes
            .first_chunk::<FIXED_LEN>()
            .ok_or(KeyFileError::Damaged)?;
        let (stretch, salt) = read_fixed(&fixed).ok_or(KeyFileError::Damaged)?;
        Ok(Self {
            fixed,
            kek: stretched(with, stretch, &salt)?,
        })
    }

    /// `keys` as a key file, under a new nonce.
    fn sealed(&self, keys: &Keys) -> Result<Vec<u8>, KeyFileError> {
        let nonce = XNonce::try_generate().map_err(|_rng| KeyFileError::Random)?;
        let mut out = Vec::with_capacity(HEADER_LEN + 64 + keys.stores.len() * 48);
        out.extend_from_slice(&self.fixed);
        out.extend_from_slice(nonce.as_slice());
        let sealed = XChaCha20Poly1305::new((&*self.kek).into())
            .encrypt(
                &nonce,
                Payload {
                    msg: &keys.to_bytes(),
                    aad: &out,
                },
            )
            .map_err(|_aead| KeyFileError::Damaged)?;
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// The keys in the key file `bytes`.
    fn opened(&self, bytes: &[u8]) -> Result<Keys, KeyFileError> {
        let (header, sealed) = bytes
            .split_first_chunk::<HEADER_LEN>()
            .ok_or(KeyFileError::Damaged)?;
        let nonce = header
            .last_chunk::<NONCE_LEN>()
            .ok_or(KeyFileError::Damaged)?;
        let nonce = XNonce::try_from(nonce.as_slice()).map_err(|_len| KeyFileError::Damaged)?;
        let opened = XChaCha20Poly1305::new((&*self.kek).into())
            .decrypt(
                &nonce,
                Payload {
                    msg: sealed,
                    aad: header,
                },
            )
            .map(Zeroizing::new)
            .map_err(|_aead| KeyFileError::Closed)?;
        Keys::from_bytes(&opened).ok_or(KeyFileError::Damaged)
    }
}

impl fmt::Debug for PassphraseStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PassphraseStore(..)")
    }
}

impl PassphraseStore {
    /// Makes the key file of `data` under a passphrase, with a new state key
    /// in it. Blocks for as long as the passphrase takes to stretch.
    ///
    /// # Errors
    ///
    /// [`KeyFileError::Exists`] when there is one, and
    /// [`KeyFileError::Accounts`] when there are accounts without one;
    /// otherwise when memory, randomness or the disk fails.
    pub fn create<'a>(data: &Path, with: impl Into<Unlocking<'a>>) -> Result<Self, KeyFileError> {
        Self::create_with(data, with, Stretch::CHOSEN)
    }

    /// [`Self::create`] with other numbers, for tests that would otherwise
    /// spend their time stretching.
    ///
    /// # Errors
    ///
    /// As [`Self::create`], and [`KeyFileError::Damaged`] for numbers the
    /// core refuses.
    pub fn create_with<'a>(
        data: &Path,
        with: impl Into<Unlocking<'a>>,
        stretch: Stretch,
    ) -> Result<Self, KeyFileError> {
        // Asked before the passphrase is stretched, and again below.
        may_create(data)?;
        let keys = Keys {
            state: random_key().map_err(|_rng| KeyFileError::Random)?,
            stores: BTreeMap::new(),
        };
        Self::put(data, with.into(), stretch, keys, may_create)
    }

    /// Makes the key file of `data` with `keys` in it, which is where they
    /// are from then on, though there are accounts (D634).
    pub(super) fn take_over(
        data: &Path,
        with: Unlocking<'_>,
        stretch: Stretch,
        keys: Keys,
    ) -> Result<Self, KeyFileError> {
        Self::put(data, with, stretch, keys, |data| {
            if key_file_exists(data).map_err(|e| KeyFileError::Io("looked for", e))? {
                Err(KeyFileError::Exists)
            } else {
                Ok(())
            }
        })
    }

    /// Writes a new key file where `may` allows one.
    fn put(
        data: &Path,
        with: Unlocking<'_>,
        stretch: Stretch,
        keys: Keys,
        may: impl Fn(&Path) -> Result<(), KeyFileError>,
    ) -> Result<Self, KeyFileError> {
        let seal = Seal::new(with, stretch)?;
        let store = Self {
            path: data.join(KEYS_FILE),
            open: Mutex::new(Open { seal, keys }),
        };
        // Asked where no other kyubi can write in between: the window may
        // have stood open while another one was started (ST-20).
        kyubi_platform::make_private_dir(data).map_err(|e| KeyFileError::Io("made", e))?;
        let _locked = store.lock_file()?;
        may(data)?;
        let open = store.lock().clone();
        store.write(&open)?;
        Ok(store)
    }

    /// Opens the key file of `data`. Blocks for as long as the passphrase
    /// takes to stretch. Changes nothing on the disk.
    ///
    /// # Errors
    ///
    /// [`KeyFileError::Closed`] for a passphrase or key files that are not
    /// the file's; [`KeyFileError::Damaged`] for a file that is no key file,
    /// or whose numbers the core refuses before any memory is taken for them;
    /// otherwise when memory or the disk fails.
    pub fn open<'a>(data: &Path, with: impl Into<Unlocking<'a>>) -> Result<Self, KeyFileError> {
        Self::open_from(KEYS_FILE, data, with.into())
    }

    /// Opens the key file that has the name `name` in `data` for now. What
    /// this store writes goes to the key file's own name, which the caller
    /// gives it before anybody has the store.
    pub(super) fn open_from(
        name: &str,
        data: &Path,
        with: Unlocking<'_>,
    ) -> Result<Self, KeyFileError> {
        let path = data.join(KEYS_FILE);
        let bytes = std::fs::read(data.join(name)).map_err(|e| KeyFileError::Io("read", e))?;
        let seal = Seal::of(&bytes, with)?;
        let keys = seal.opened(&bytes)?;
        Ok(Self {
            path,
            open: Mutex::new(Open { seal, keys }),
        })
    }

    /// Seals the keys under another passphrase, or other key files, once
    /// `old` has opened the file as it is on the disk. The keys stay the
    /// same. Blocks for as long as both take to stretch.
    ///
    /// # Errors
    ///
    /// [`KeyFileError::Closed`] when `old` does not open the file; nothing
    /// was changed then, nor after any other error.
    pub fn change_passphrase<'a>(
        &self,
        old: impl Into<Unlocking<'a>>,
        new: impl Into<Unlocking<'a>>,
        stretch: Stretch,
    ) -> Result<(), KeyFileError> {
        let _locked = self.lock_file()?;
        let mut open = self.lock();
        let bytes = std::fs::read(&self.path).map_err(|e| KeyFileError::Io("read", e))?;
        let keys = Seal::of(&bytes, old.into())?.opened(&bytes)?;
        let changed = Open {
            seal: Seal::new(new.into(), stretch)?,
            keys,
        };
        self.write(&changed)?;
        *open = changed;
        Ok(())
    }

    /// The keys, for a move to another store.
    pub(super) fn keys(&self) -> Keys {
        self.lock().keys.clone()
    }

    /// Waits until no other kyubi changes the key file, and keeps them out
    /// until the returned file is dropped. Always before the keys in memory
    /// are locked, or two threads would wait for each other.
    pub(super) fn lock_file(&self) -> Result<std::fs::File, KeyFileError> {
        let locked = || {
            let file = std::fs::File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .open(self.path.with_file_name(LOCK_FILE))?;
            file.lock()?;
            Ok(file)
        };
        locked().map_err(|e| KeyFileError::Io("locked", e))
    }

    /// Whether the file on the disk holds the keys this store has, under the
    /// seal it has.
    pub(super) fn is_as_on_disk(&self) -> Result<bool, KeyFileError> {
        let open = self.lock();
        let bytes = std::fs::read(&self.path).map_err(|e| KeyFileError::Io("read", e))?;
        Ok(open.seal.opened(&bytes)? == open.keys)
    }

    /// The keys as they are on the disk. A writer changes a copy and puts it
    /// here once it is written, so a panic leaves nothing half changed and a
    /// poisoned lock can be used.
    fn lock(&self) -> std::sync::MutexGuard<'_, Open> {
        self.open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Replaces the file with the keys of `open`, sealed under a new nonce.
    fn write(&self, open: &Open) -> Result<(), KeyFileError> {
        super::sealed::write_atomically(&self.path, &open.seal.sealed(&open.keys)?)
            .map_err(|e| KeyFileError::Io("written", e))
    }

    /// Changes the keys with `change`, on the disk first. It starts from what
    /// the disk holds now, so that a second kyubi on the same data loses no
    /// key the first one has added since.
    fn change(&self, change: impl FnOnce(&mut Keys)) -> Result<(), StoreError> {
        let _locked = self.lock_file().map_err(StoreError::KeyFile)?;
        let mut open = self.lock();
        let write = || {
            // Another kyubi on the same data may have changed them.
            let bytes = std::fs::read(&self.path).map_err(|e| KeyFileError::Io("read", e))?;
            let mut changed = Open {
                keys: open.seal.opened(&bytes)?,
                seal: open.seal.clone(),
            };
            change(&mut changed.keys);
            self.write(&changed)?;
            Ok(changed)
        };
        let changed = write().map_err(StoreError::KeyFile)?;
        *open = changed;
        Ok(())
    }
}

/// Whether a new key file may be made in `data`: the core's answer
/// (`passphrase_start`, ST-20) for what is there now.
fn may_create(data: &Path) -> Result<(), KeyFileError> {
    let look = |e| KeyFileError::Io("looked for", e);
    let keys_file = key_file_exists(data).map_err(look)?;
    let registry = data
        .join(super::registry::REGISTRY_FILE)
        .try_exists()
        .map_err(look)?;
    match passphrase_start(keys_file, registry) {
        PassphraseStart::AskNew => Ok(()),
        PassphraseStart::AskExisting => Err(KeyFileError::Exists),
        PassphraseStart::Refuse => Err(KeyFileError::Accounts),
    }
}

/// The numbers and the salt of a header, if the core accepts the numbers.
fn read_fixed(fixed: &[u8; FIXED_LEN]) -> Option<(Stretch, [u8; SALT_LEN])> {
    let rest = fixed.strip_prefix(MAGIC)?;
    let (m_kib, rest) = rest.split_first_chunk::<4>()?;
    let (passes, rest) = rest.split_first_chunk::<4>()?;
    let (lanes, salt) = rest.split_first_chunk::<4>()?;
    let stretch = Stretch {
        m_kib: u32::from_le_bytes(*m_kib),
        passes: u32::from_le_bytes(*passes),
        lanes: u32::from_le_bytes(*lanes),
    };
    Some((stretch, salt.try_into().ok()?))
}

/// The key `with` stretches to, by Argon2id version 1.3, its key files as the
/// secret input. The core says first whether the numbers may be used (ST-21), and the memory is
/// wiped afterwards.
fn stretched(
    with: Unlocking<'_>,
    stretch: Stretch,
    salt: &[u8; SALT_LEN],
) -> Result<KeyBytes, KeyFileError> {
    let Stretch {
        m_kib,
        passes,
        lanes,
    } = stretch;
    if !kyubi_core::storage::kdf_params_acceptable(m_kib, passes, lanes) {
        return Err(KeyFileError::Damaged);
    }
    let params =
        Params::new(m_kib, passes, lanes, Some(32)).map_err(|_params| KeyFileError::Damaged)?;
    let blocks = params.block_count();
    let mut memory = Zeroizing::new(Vec::new());
    memory
        .try_reserve_exact(blocks)
        .map_err(|_oom| KeyFileError::Memory)?;
    memory.resize(blocks, Block::default());
    let secret = with
        .key_files
        .0
        .as_ref()
        .map_or(&[][..], |hash| hash.as_slice());
    let argon2 = Argon2::new_with_secret(secret, Algorithm::Argon2id, Version::V0x13, params)
        .map_err(|_argon2| KeyFileError::Damaged)?;
    SecretKey::filled(|key| {
        argon2
            .hash_password_into_with_memory(
                with.passphrase.as_bytes(),
                salt,
                key,
                memory.as_mut_slice(),
            )
            .map_err(|_argon2| KeyFileError::Damaged)
    })
}

impl SecretStore for PassphraseStore {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::Passphrase
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let open = self.lock();
        let keys = &open.keys;
        let key = match name {
            SecretName::StateKey => Some(&keys.state),
            SecretName::StoreKey(acct) => keys.stores.get(&acct),
            SecretName::Session(_) => None,
        };
        Ok(key.map(|key| Zeroizing::new(key.to_vec())))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        let acct = match name {
            // A session goes to `session.enc`, as one too large for a
            // keyring does.
            SecretName::Session(_) => return Err(StoreError::TooLarge),
            SecretName::StateKey => None,
            SecretName::StoreKey(acct) => Some(acct),
        };
        let key = from_stored(value)?;
        self.change(|keys| match acct {
            None => keys.state = key,
            Some(acct) => {
                keys.stores.insert(acct, key);
            }
        })
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        match name {
            SecretName::StoreKey(acct) if self.lock().keys.stores.contains_key(&acct) => self
                .change(|keys| {
                    keys.stores.remove(&acct);
                }),
            // The file is never without a state key; nothing deletes it.
            SecretName::StateKey => Err(StoreError::BadName),
            SecretName::StoreKey(_) | SecretName::Session(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
