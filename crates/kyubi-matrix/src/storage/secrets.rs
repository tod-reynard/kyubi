// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyring entries and the stores that hold them
//! ([privacy-and-security.md](../../../docs/privacy-and-security.md#store-encryption-and-the-keyring)).
//!
//! Every entry is named by service [`KEYRING_SERVICE`] and a user string
//! that names an `acct-id` or the application, never an MXID, a homeserver
//! or a label (D23).

use std::fmt;
use std::path::Path;
#[cfg(debug_assertions)]
use std::path::PathBuf;
use std::sync::Arc;

use keyring_core::{CredentialStore, Entry};
use zeroize::Zeroizing;

/// The keyring service every kyubi entry uses (D23: local names may say
/// `kyubi`).
pub const KEYRING_SERVICE: &str = "kyubi";

/// A local account's identifier: `acct-` and a random v4 UUID
/// ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#the-account-registry-and-acct-ids)).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AcctId(uuid::Uuid);

impl AcctId {
    /// A fresh, random `acct-id`.
    #[must_use]
    pub fn new_random() -> Self {
        Self(uuid::Uuid::new_v4())
    }

    /// Parses `acct-<uuid>`.
    ///
    /// # Errors
    ///
    /// [`StoreError::BadName`] when the text is not `acct-` and a UUID.
    pub fn parse(text: &str) -> Result<Self, StoreError> {
        text.strip_prefix("acct-")
            .and_then(|rest| uuid::Uuid::try_parse(rest).ok())
            .map(Self)
            .ok_or(StoreError::BadName)
    }

    /// The UUID as the 128-bit number its 32 hexadecimal digits write: the
    /// key-pool policy's name for the account (`kyubi_core::key_pool::AcctId`),
    /// whose order is the order of the `acct-id`s as text.
    #[must_use]
    pub fn as_u128(self) -> u128 {
        self.0.as_u128()
    }

    /// The `acct-id` whose UUID is the 128-bit number `raw`: the inverse of
    /// [`Self::as_u128`], for an account the core names, such as a removal
    /// ticket's.
    #[must_use]
    pub fn from_u128(raw: u128) -> Self {
        Self(uuid::Uuid::from_u128(raw))
    }
}

impl fmt::Display for AcctId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "acct-{}", self.0.hyphenated())
    }
}

impl fmt::Debug for AcctId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AcctId({self})")
    }
}

impl serde::Serialize for AcctId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for AcctId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// The name of one keyring entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretName {
    /// An account's 32-byte store key (D14).
    StoreKey(AcctId),
    /// An account's serialized session.
    Session(AcctId),
    /// The installation's state key, which seals kyubi's state files (D32).
    StateKey,
}

impl SecretName {
    /// The entry's user string: `acct-<uuid>/store-key`,
    /// `acct-<uuid>/session` or `app/state-key`. The keyring adds an
    /// installation's own id to the last ([`OsKeyring::of_installation`]).
    #[must_use]
    pub fn user(&self) -> String {
        match self {
            Self::StoreKey(acct) => format!("{acct}/store-key"),
            Self::Session(acct) => format!("{acct}/session"),
            Self::StateKey => "app/state-key".to_owned(),
        }
    }
}

/// A keyring operation failed. Messages name the operation, never an
/// entry's contents.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The value is larger than this store accepts; Windows Credential
    /// Manager takes at most 2,560 bytes.
    #[error("the value is larger than the keyring accepts")]
    TooLarge,
    /// The keyring is locked, absent or refused access.
    #[error("the keyring is not available")]
    Unavailable(#[source] keyring_core::Error),
    /// The keyring failed in another way.
    #[error("the keyring operation failed")]
    Keyring(#[source] keyring_core::Error),
    /// A file beside the keyring, or of the fixture store, failed.
    #[error("a file of the credential store could not be {0}")]
    File(&'static str, #[source] std::io::Error),
    /// The key file could not be written.
    #[error("the keys could not be stored")]
    KeyFile(#[source] super::key_file::KeyFileError),
    /// A name or a stored value is malformed.
    #[error("a keyring name or value is malformed")]
    BadName,
    /// The OS random number generator failed while making a key.
    #[error("no randomness for a new key")]
    Random,
}

/// Where kyubi keeps its secrets: the OS keyring, the key file a passphrase
/// opens ([`PassphraseStore`](super::key_file::PassphraseStore)), or, in
/// development builds under a harness root, the file-backed fixture store
/// ([testing-and-automation.md](../../../docs/testing-and-automation.md#gating-dev-builds-only)).
/// Which one is used is not this crate's choice; the caller passes it in.
pub trait SecretStore: Send + Sync {
    /// Which of the core's stores this is: what a missing state key says
    /// about a registry turns on it (ST-18).
    fn kind(&self) -> kyubi_core::storage::SecretStore;

    /// The entry's value, or `None` when there is no such entry.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError>;

    /// Creates or replaces the entry.
    ///
    /// # Errors
    ///
    /// [`StoreError::TooLarge`] when the store does not take a value this
    /// large; another error when it cannot be written.
    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError>;

    /// Deletes the entry; deleting a missing entry succeeds.
    ///
    /// # Errors
    ///
    /// When the store cannot be written.
    fn delete(&self, name: SecretName) -> Result<(), StoreError>;
}

/// The OS keyring through `keyring-core`: Windows Credential Manager with
/// `Local` persistence (the store's default, `Enterprise`, would roam the
/// credential to the user's other machines), the macOS Keychain, or the
/// Secret Service on Linux and the BSDs.
pub struct OsKeyring {
    store: Arc<CredentialStore>,
    service: String,
    /// The state key's user string, when it is not the plain one.
    state_key: Option<String>,
}

/// The file in the data directory that says which state key in the keyring
/// is this installation's (D634): 32 hexadecimal digits, drawn at random.
const KEYRING_ID_FILE: &str = "keyring-id";

/// The user string of the state key of the installation `id`.
fn own_state_key(id: uuid::Uuid) -> String {
    format!("app/state-key-{}", id.simple())
}

/// Whether `key` opens the registry of `data`; not where there is none.
///
/// # Errors
///
/// When the registry cannot be read, which says nothing about the key: taken
/// for a "no", the only key of the accounts here would be given up.
fn opens_registry(data: &Path, key: &super::StateKey) -> Result<bool, StoreError> {
    use super::SealError;
    let registry = data.join(super::registry::REGISTRY_FILE);
    match super::sealed::read_sealed(&registry, key.as_bytes(), super::Purpose::Registry) {
        Ok(opened) => Ok(opened.is_some()),
        Err(SealError::Unreadable) => Ok(false),
        Err(SealError::Io(_, e)) => Err(StoreError::File("read", e)),
        Err(SealError::Random) => Err(StoreError::Random),
    }
}

impl fmt::Debug for OsKeyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsKeyring")
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

impl OsKeyring {
    /// Opens the platform's keyring with entries under `service`, which is
    /// [`KEYRING_SERVICE`] for kyubi itself. A test that must touch the real
    /// keyring passes a service name of its own, so it never reads or
    /// overwrites kyubi's entries.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unavailable`] when the platform store cannot be opened.
    pub fn open(service: &str) -> Result<Self, StoreError> {
        Ok(Self {
            store: platform_store()?,
            service: service.to_owned(),
            state_key: None,
        })
    }

    /// This keyring with a state key entry that belongs to the installation
    /// at `data` alone, for one under `--data-root` (D634). At its first
    /// start with this, an installation that has accounts takes over the
    /// entry that all of them shared.
    ///
    /// # Errors
    ///
    /// When the id cannot be read or made, or the keyring not used.
    pub fn of_installation(mut self, data: &Path) -> Result<Self, StoreError> {
        self = self.of_installation_as_it_is(data)?;
        if self.state_key.is_some() {
            return Ok(self);
        }
        // The shared entry is this installation's when it opens what is here.
        let shared = match super::StateKey::read(&self)? {
            Some(key) => opens_registry(data, &key)?.then_some(key),
            None => None,
        };
        let id = uuid::Uuid::new_v4();
        self.state_key = Some(own_state_key(id));
        if let Some(key) = shared {
            self.set(SecretName::StateKey, key.as_bytes())?;
        }
        // Last: until the file is there, the shared entry counts. And for
        // good, before anything is sealed under a key that only it names.
        let file = data.join(KEYRING_ID_FILE);
        kyubi_platform::make_private_dir(data).map_err(|e| StoreError::File("created", e))?;
        super::sealed::write_atomically(&file, id.simple().to_string().as_bytes())
            .and_then(|()| super::sealed::flush_name(&file))
            .map_err(|e| StoreError::File("written", e))?;
        Ok(self)
    }

    /// [`Self::of_installation`] for a command that only reads: an
    /// installation that has not taken its own entry yet is read with the
    /// shared one, and nothing is changed.
    ///
    /// # Errors
    ///
    /// When there is an id and it cannot be read.
    pub fn of_installation_as_it_is(mut self, data: &Path) -> Result<Self, StoreError> {
        match std::fs::read_to_string(data.join(KEYRING_ID_FILE)) {
            Ok(id) => {
                let id = uuid::Uuid::try_parse(id.trim()).map_err(|_id| StoreError::BadName)?;
                self.state_key = Some(own_state_key(id));
                Ok(self)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(self),
            Err(e) => Err(StoreError::File("read", e)),
        }
    }

    fn entry(&self, name: SecretName) -> Result<Entry, StoreError> {
        let user = match (&self.state_key, name) {
            (Some(own), SecretName::StateKey) => own.clone(),
            _ => name.user(),
        };
        #[cfg(windows)]
        {
            let modifiers = std::collections::HashMap::from([("persistence", "Local")]);
            Entry::new_in_store_with_modifiers(&self.store, &self.service, &user, &modifiers)
                .map_err(map_keyring)
        }
        #[cfg(not(windows))]
        {
            Entry::new_in_store(&self.store, &self.service, &user).map_err(map_keyring)
        }
    }

    /// The entry's stored attributes, so a test can check how it was
    /// written (on Windows, `persistence` must read back as `Local`).
    ///
    /// # Errors
    ///
    /// When the entry cannot be read.
    pub fn attributes(
        &self,
        name: SecretName,
    ) -> Result<std::collections::HashMap<String, String>, StoreError> {
        self.entry(name)?.get_attributes().map_err(map_keyring)
    }
}

impl SecretStore for OsKeyring {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        match self.entry(name)?.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_keyring(e)),
        }
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.entry(name)?.set_secret(value).map_err(map_keyring)
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_keyring(e)),
        }
    }
}

fn map_keyring(e: keyring_core::Error) -> StoreError {
    match e {
        keyring_core::Error::TooLong(..) => StoreError::TooLarge,
        keyring_core::Error::NoStorageAccess(_) | keyring_core::Error::NoDefaultStore => {
            StoreError::Unavailable(e)
        }
        other => StoreError::Keyring(other),
    }
}

#[cfg(windows)]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    let store: Arc<CredentialStore> =
        windows_native_keyring_store::Store::new().map_err(StoreError::Unavailable)?;
    Ok(store)
}

#[cfg(target_os = "macos")]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    let store: Arc<CredentialStore> =
        apple_native_keyring_store::keychain::Store::new().map_err(StoreError::Unavailable)?;
    Ok(store)
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    use zbus_secret_service_keyring_store::Store;
    let store: Arc<CredentialStore> = match BUS.get().and_then(|connect| connect()) {
        Some(connection) => Store::over(connection),
        None => Store::new(),
    }
    .map_err(StoreError::Unavailable)?;
    Ok(store)
}

/// Opens a connection to the user's message bus, or answers that the keyring
/// is to be reached without.
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub type ConnectBus = fn() -> Option<zbus::blocking::Connection>;

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
static BUS: std::sync::OnceLock<ConnectBus> = std::sync::OnceLock::new();

/// Has every keyring opened from now on talk over a connection of `connect`:
/// a keyring that names the program that asks it looks at the process that
/// connected, and cannot at one whose memory is closed (D990). Answers whether
/// nobody had set another.
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub fn reach_keyring_over(connect: ConnectBus) -> bool {
    BUS.set(connect).is_ok()
}

/// The fixture credential store: one file per entry in a directory inside a
/// harness data root, for synthetic accounts on the harness homeserver,
/// never the OS keyring
/// ([testing-and-automation.md](../../../docs/testing-and-automation.md#gating-dev-builds-only)).
/// It exists only in development builds; whether a run uses it is the
/// core's decision, which requires a data-root override and a harness file.
#[cfg(debug_assertions)]
#[derive(Debug)]
pub struct FileStore {
    dir: PathBuf,
}

#[cfg(debug_assertions)]
impl FileStore {
    /// A store whose entries live in `dir`, created if needed.
    ///
    /// # Errors
    ///
    /// When the directory cannot be created.
    pub fn new(dir: &Path) -> Result<Self, StoreError> {
        let store = Self::at(dir);
        store.create_dir()?;
        Ok(store)
    }

    /// A store whose entries live in `dir`, which the first entry written
    /// creates: opening it changes nothing on the disk (ST-18).
    #[must_use]
    pub fn at(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
        }
    }

    fn create_dir(&self) -> Result<(), StoreError> {
        std::fs::create_dir_all(&self.dir).map_err(|e| StoreError::File("created", e))
    }

    fn path(&self, name: SecretName) -> PathBuf {
        // `acct-<uuid>/store-key` becomes `acct-<uuid>.store-key`: one flat
        // directory, named from acct-ids and fixed words only.
        self.dir.join(name.user().replace('/', "."))
    }
}

#[cfg(debug_assertions)]
impl SecretStore for FileStore {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::FixtureFile
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        match std::fs::read(self.path(name)) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StoreError::File("read", e)),
        }
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.create_dir()?;
        super::sealed::write_atomically(&self.path(name), value)
            .map_err(|e| StoreError::File("written", e))
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        match std::fs::remove_file(self.path(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StoreError::File("written", e)),
        }
    }
}

#[cfg(test)]
#[cfg(not(windows))]
mod tests {
    //! An installation's own entry in the keyring (D634), against
    //! `keyring-core`'s store in memory; on Windows that store refuses the
    //! persistence kyubi asks for.

    use super::*;
    use crate::storage::{Registry, StateKey};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let name = format!("kyubi-keyring-id-{}", AcctId::new_random());
            let dir = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&dir).expect("a directory");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _removed = std::fs::remove_dir_all(&self.0);
        }
    }

    const SHARED: [u8; 32] = [7; 32];

    /// The keyring that every installation shared, with a state key in it.
    fn shared() -> OsKeyring {
        let keyring = OsKeyring {
            store: keyring_core::mock::Store::new().expect("a store in memory"),
            service: "kyubi-test".to_owned(),
            state_key: None,
        };
        keyring.set(SecretName::StateKey, &SHARED).expect("stored");
        keyring
    }

    fn of(shared: &OsKeyring, data: &Path) -> Result<OsKeyring, StoreError> {
        let keyring = OsKeyring {
            store: Arc::clone(&shared.store),
            service: shared.service.clone(),
            state_key: None,
        };
        keyring.of_installation(data)
    }

    fn state_key(keyring: &OsKeyring) -> Option<Vec<u8>> {
        let key = keyring.get(SecretName::StateKey).expect("read");
        key.map(|key| key.to_vec())
    }

    fn registry_under(key: [u8; 32], data: &Path) {
        let store = shared();
        store.set(SecretName::StateKey, &key).expect("stored");
        let key = StateKey::read(&store).expect("read").expect("a key");
        let registry = Registry::default();
        registry.save(data, &key).expect("a registry");
    }

    /// One with accounts takes the shared key over, once, and keeps it when
    /// the others lose theirs; one without gets none; one whose accounts are
    /// under another key does not take it.
    #[test]
    fn an_installation_takes_over_the_key_that_opens_it() {
        let shared = shared();
        let (own, fresh, other) = (TempDir::new(), TempDir::new(), TempDir::new());
        registry_under(SHARED, &own.0);
        registry_under([9; 32], &other.0);
        let taken = of(&shared, &own.0).expect("told");
        assert_eq!(state_key(&taken).as_deref(), Some(SHARED.as_slice()));
        assert_eq!(state_key(&of(&shared, &fresh.0).expect("told")), None);
        assert_eq!(state_key(&of(&shared, &other.0).expect("told")), None);
        shared.delete(SecretName::StateKey).expect("deleted");
        let again = of(&shared, &own.0).expect("told");
        assert_eq!(state_key(&again).as_deref(), Some(SHARED.as_slice()));
    }

    /// A list of accounts that cannot be read says nothing about whose the
    /// key is: the start stops and has changed nothing.
    #[test]
    fn an_unreadable_registry_gives_up_no_key() {
        let shared = shared();
        let own = TempDir::new();
        let registry = own.0.join(crate::storage::registry::REGISTRY_FILE);
        std::fs::create_dir(&registry).expect("in the way");
        assert!(matches!(
            of(&shared, &own.0),
            Err(StoreError::File("read", _))
        ));
        assert!(!own.0.join(KEYRING_ID_FILE).exists());
        std::fs::remove_dir(&registry).expect("out of the way");
        registry_under(SHARED, &own.0);
        let taken = of(&shared, &own.0).expect("told");
        assert_eq!(state_key(&taken).as_deref(), Some(SHARED.as_slice()));
    }

    /// A command that only reads leaves an installation as it is.
    #[test]
    fn a_reader_takes_nothing_over() {
        let shared = shared();
        let own = TempDir::new();
        registry_under(SHARED, &own.0);
        let read = OsKeyring {
            store: Arc::clone(&shared.store),
            service: shared.service.clone(),
            state_key: None,
        };
        let read = read.of_installation_as_it_is(&own.0).expect("told");
        assert_eq!(state_key(&read).as_deref(), Some(SHARED.as_slice()));
        assert!(!own.0.join(KEYRING_ID_FILE).exists());
        std::fs::write(own.0.join(KEYRING_ID_FILE), b"no id").expect("damaged");
        assert!(matches!(of(&shared, &own.0), Err(StoreError::BadName)));
    }
}
