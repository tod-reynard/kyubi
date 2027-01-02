// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's state at rest (D14, D32;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#at-rest)):
//!
//! - [`secrets`]: the keyring entries (`kyubi` / `acct-<uuid>/store-key`,
//!   `acct-<uuid>/session` and `app/state-key`) behind the [`SecretStore`]
//!   trait, with the OS keyring and, in development builds, the file-backed
//!   fixture store as two of its implementations;
//! - [`key_file`]: the third, for a system without a keyring: the keys in
//!   `<data>/keys.enc`, which one passphrase opens (D392);
//! - [`key_move`]: moving the keys between a keyring and the key file (D634);
//! - [`log_stream`]: the encrypted log files (D74, D635);
//! - [`keys`]: the random 32-byte store key per account and the
//!   installation's state key;
//! - [`sealed`]: the XChaCha20-Poly1305 seal of kyubi's own state files;
//! - [`registry`]: the sealed account registry, `<data>/accounts.enc`;
//! - [`book`]: the state key and the registry opened at startup, written
//!   when an account is added;
//! - [`exits`]: the lists of VPN exits, `<data>/exits.enc` (D1391);
//! - [`session`]: the serialized session, in the keyring or, when it does
//!   not fit, in `<data>/accounts/<acct-id>/session.enc`;
//! - [`rooms`]: an account's own room settings,
//!   `<data>/accounts/<acct-id>/rooms.enc` (D146);
//! - [`windows`]: the windows' saved layouts, `<data>/session/windows.enc`
//!   (D110).
//!
//! Nothing here chooses which store to use, whether to create a key that is
//! missing, or what an account's label is: the caller passes those in, and
//! the choices are `kyubi-core` decisions (D15). Keyring calls block; an
//! account actor makes them through `spawn_blocking`.

pub mod account_settings;
pub mod book;
pub mod exits;
pub mod key_file;
pub mod key_move;
pub mod keys;
pub mod log_stream;
pub mod registry;
pub mod rooms;
pub mod sealed;
pub mod secrets;
pub mod session;
pub mod windows;

pub use book::{AccountBook, Added, BookError};
pub use key_file::{
    KEYS_FILE, KeyFileError, KeyFiles, PassphraseStore, Stretch, Unlocking, key_file_exists,
};
pub use keys::{StateKey, StoreKey};
pub use registry::{DEFAULT_PROFILE, NetworkPolicy, Registry, RegistryEntry, RegistryError};
pub use sealed::{Purpose, SealError};
#[cfg(debug_assertions)]
pub use secrets::FileStore;
pub use secrets::{AcctId, KEYRING_SERVICE, OsKeyring, SecretName, SecretStore, StoreError};
pub use session::{SessionError, SessionPlace, StoredSession};
