// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The serialized session: the user ID, device ID and tokens, which
//! matrix-sdk does not persist itself. It lives in the keyring entry
//! `acct-<uuid>/session`, or, when the keyring refuses a value that large,
//! sealed under the account's store key in
//! `<data>/accounts/<acct-id>/session.enc`, with only the key in the
//! keyring ([architecture.md](../../../docs/architecture.md#on-disk-layout),
//! Q37).

use std::fmt;
use std::path::{Path, PathBuf};

use kyubi_core::storage::{SessionPlace as CorePlace, session_place};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::authentication::oauth::OAuthSession;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::keys::StoreKey;
use super::sealed::{Purpose, SealError, read_sealed, write_sealed};
use super::secrets::{AcctId, SecretName, SecretStore, StoreError};

/// The session file's name in the account's data directory.
pub const SESSION_FILE: &str = "session.enc";

/// A session as kyubi stores it, with a kind tag.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "session", rename_all = "kebab-case")]
pub enum StoredSession {
    /// A password or SSO login's session.
    Matrix(MatrixSession),
    /// An OAuth 2.0 login's session.
    #[serde(rename = "oauth")]
    OAuth(OAuthSession),
}

impl fmt::Debug for StoredSession {
    // Tokens and the user ID stay out of Debug output.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Matrix(_) => "StoredSession::Matrix(..)",
            Self::OAuth(_) => "StoredSession::OAuth(..)",
        })
    }
}

impl From<StoredSession> for matrix_sdk::AuthSession {
    /// The session as `Client::restore_session` takes it.
    fn from(session: StoredSession) -> Self {
        match session {
            StoredSession::Matrix(session) => session.into(),
            StoredSession::OAuth(session) => session.into(),
        }
    }
}

/// Where a session was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionPlace {
    /// In the keyring entry `acct-<uuid>/session`.
    Keyring,
    /// In `session.enc`, because the keyring refused a value that large.
    File,
}

/// Storing or loading a session failed.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The keyring failed.
    #[error("the session could not be stored in or read from the keyring")]
    Store(#[source] StoreError),
    /// `session.enc` could not be sealed, opened, read or written.
    #[error("the session file could not be sealed or stored")]
    Seal(#[source] SealError),
    /// The stored bytes are not a session.
    #[error("the stored session is malformed")]
    Malformed,
}

impl StoredSession {
    /// The bytes kyubi stores: the session as JSON with its kind tag.
    ///
    /// # Errors
    ///
    /// [`SessionError::Malformed`] if the session does not serialize.
    pub fn to_bytes(&self) -> Result<Zeroizing<Vec<u8>>, SessionError> {
        serde_json::to_vec(self)
            .map(Zeroizing::new)
            .map_err(|_json| SessionError::Malformed)
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, SessionError> {
        serde_json::from_slice(bytes).map_err(|_json| SessionError::Malformed)
    }
}

/// `<data>/accounts/<acct-id>/session.enc`.
#[must_use]
pub fn session_path(data_dir: &Path, acct: AcctId) -> PathBuf {
    data_dir
        .join("accounts")
        .join(acct.to_string())
        .join(SESSION_FILE)
}

/// Stores `session` in the keyring, or, when the keyring refuses it as too
/// large, in `session.enc` sealed under `key`; then removes the copy in the
/// other place, so only one exists, but in the week after the keys came back
/// from a passphrase. Called after login and after every token refresh.
///
/// # Errors
///
/// When neither place can be written.
pub fn persist(
    store: &dyn SecretStore,
    data_dir: &Path,
    acct: AcctId,
    key: &StoreKey,
    session: &StoredSession,
) -> Result<SessionPlace, SessionError> {
    let bytes = session.to_bytes()?;
    let file = session_path(data_dir, acct);
    // The core says where it goes (ST-9): never into the keys file that a
    // passphrase opens, and else where the store takes it.
    let written = match session_place(store.kind(), false) {
        CorePlace::Keyring => store.set(SecretName::Session(acct), &bytes),
        CorePlace::SealedFile => Err(StoreError::TooLarge),
    };
    let place = match &written {
        Err(StoreError::TooLarge) => session_place(store.kind(), true),
        _ => CorePlace::Keyring,
    };
    match (place, written) {
        // While the key file of a passphrase is kept, because the keyring may
        // forget (D634), so is the session it would open.
        (CorePlace::Keyring, Ok(()))
            if data_dir
                .join(super::key_move::OLD_KEYS_FILE)
                .try_exists()
                .unwrap_or(false) =>
        {
            write_sealed(&file, key.as_bytes(), Purpose::Session, &bytes)
                .map_err(SessionError::Seal)?;
            Ok(SessionPlace::Keyring)
        }
        (CorePlace::Keyring, Ok(())) => {
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(SessionError::Seal(SealError::Io("removed", e))),
            }
            Ok(SessionPlace::Keyring)
        }
        (CorePlace::SealedFile, _) => {
            write_sealed(&file, key.as_bytes(), Purpose::Session, &bytes)
                .map_err(SessionError::Seal)?;
            store
                .delete(SecretName::Session(acct))
                .map_err(SessionError::Store)?;
            Ok(SessionPlace::File)
        }
        (CorePlace::Keyring, Err(e)) => Err(SessionError::Store(e)),
    }
}

/// Loads `acct`'s session from the keyring, or from `session.enc`; `None`
/// when neither holds one, which makes the account locked.
///
/// # Errors
///
/// When a place cannot be read, or what it holds does not open or parse.
pub fn load(
    store: &dyn SecretStore,
    data_dir: &Path,
    acct: AcctId,
    key: &StoreKey,
) -> Result<Option<StoredSession>, SessionError> {
    if let Some(bytes) = store
        .get(SecretName::Session(acct))
        .map_err(SessionError::Store)?
    {
        return StoredSession::from_bytes(&bytes).map(Some);
    }
    read_sealed(
        &session_path(data_dir, acct),
        key.as_bytes(),
        Purpose::Session,
    )
    .map_err(SessionError::Seal)?
    .map(|bytes| StoredSession::from_bytes(&bytes))
    .transpose()
}

/// Deletes `acct`'s session from both places.
///
/// # Errors
///
/// When a place cannot be written.
pub fn delete(store: &dyn SecretStore, data_dir: &Path, acct: AcctId) -> Result<(), SessionError> {
    store
        .delete(SecretName::Session(acct))
        .map_err(SessionError::Store)?;
    match std::fs::remove_file(session_path(data_dir, acct)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SessionError::Seal(SealError::Io("removed", e))),
    }
}
