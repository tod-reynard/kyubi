// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Page encryption of the SQLite databases matrix-sdk keeps for an account
//! (D630; [privacy-and-security.md](../../../docs/privacy-and-security.md#the-sdks-databases)).
//!
//! matrix-sdk opens its databases itself and has no way to be handed a page
//! key, so kyubi gives every connection its key from a function SQLite calls
//! whenever this process opens one. [`open`] says which key a directory's
//! databases have, and [`Databases::move_existing`] moves those that are not
//! encrypted yet (`mod@sealing`). What is done, and when a copy may replace an original,
//! are the core's decisions (`kyubi_core::database`, DB-1 to DB-7).
//!
//! The crate is an exception to the workspace's `unsafe_code = "deny"`
//! (D631): the two SQLite calls that `rusqlite` has no safe form of are in
//! `mod@keyed`.

mod keyed;
mod sealing;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use kyubi_platform::secret_mem::SecretKey;
use zeroize::Zeroizing;

pub use sealing::{MoveError, Moved, Outcome, flush_directory};

/// What the page key is derived for, apart from every other use of an
/// account's store key.
const PAGE_KEY: &str = "kyubi sqlite page v1";

/// The key that encrypts the pages of one account's databases.
#[derive(Clone)]
pub struct PageKey(SecretKey);

impl PageKey {
    /// The page key that belongs to an account's store key.
    #[must_use]
    pub fn derive(store_key: &[u8; 32]) -> Self {
        let key = Zeroizing::new(blake3::derive_key(PAGE_KEY, store_key));
        Self(SecretKey::copied(&key))
    }
}

impl fmt::Debug for PageKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageKey(..)")
    }
}

/// The databases of a directory could not be made ready.
#[derive(Clone, Debug, thiserror::Error)]
pub enum OpenError {
    /// The directory could not be made or read.
    #[error("the directory of the databases could not be {0}")]
    Directory(&'static str, #[source] Arc<std::io::Error>),
    /// SQLite took no function for new connections.
    #[error("SQLite cannot be told the databases' keys")]
    Unsupported,
    /// The directory is open already, under another key.
    #[error("the databases are open under another key")]
    OtherKey,
}

impl OpenError {
    /// What could not be done with the directory, and why.
    fn directory(what: &'static str, why: std::io::Error) -> Self {
        Self::Directory(what, Arc::new(why))
    }
}

/// A directory whose databases can be opened. Once the last one for a
/// directory is dropped, its databases can no longer be: whoever holds a
/// client over them holds this too.
#[derive(Debug)]
pub struct Databases {
    /// The directory as the caller names it, and as the operating system does.
    dir: PathBuf,
    real: PathBuf,
    key: PageKey,
    moves: Arc<Moves>,
}

/// What became of the databases of a directory that were not encrypted, once
/// its first holder has moved them.
type Moves = OnceLock<Result<Vec<Moved>, OpenError>>;

impl Databases {
    /// Moves the databases that are not encrypted into encrypted ones, and
    /// tells what became of each. Blocks for as long as that takes. Every
    /// holder is to wait for it before it opens a database, and is told the
    /// same: only the first one's call does it.
    ///
    /// A database that could not be moved is left as it was and opened as it
    /// is (D630).
    ///
    /// # Errors
    ///
    /// When the directory cannot be read.
    pub fn move_existing(&self) -> Result<&[Moved], OpenError> {
        self.moves
            .get_or_init(|| sealing::move_all(&self.dir, &self.real, &self.key))
            .as_deref()
            .map_err(Clone::clone)
    }
}

impl Drop for Databases {
    fn drop(&mut self) {
        keyed::forget(&self.real);
    }
}

/// Refuses, from now on, every connection to a database anywhere under `root`
/// for which [`open`] has given no key.
///
/// # Errors
///
/// When the directory cannot be made, or SQLite cannot be told.
pub fn guard(root: &Path) -> Result<(), OpenError> {
    keyed::install()?;
    keyed::guard(real(root)?);
    Ok(())
}

/// Whether SQLite refuses, from now on, every connection to a database file
/// that has no key, in the whole program. A connection opened before the
/// first call of this, [`guard`] or [`open`] is not looked at.
#[must_use]
pub fn refuses_unencrypted() -> bool {
    keyed::install().is_ok()
}

/// Has the databases in `dir` opened with `key`, and makes the directory if
/// there is none. [`Databases::move_existing`] comes next, before anything is
/// opened: a database that is not encrypted does not open until then.
///
/// # Errors
///
/// When the directory cannot be made, SQLite cannot be told the key, or the
/// databases are open under another one.
pub fn open(dir: &Path, key: &PageKey) -> Result<Databases, OpenError> {
    keyed::install()?;
    let real = real(dir)?;
    let moves = keyed::register(&real, key)?;
    Ok(Databases {
        dir: dir.to_owned(),
        real,
        key: key.clone(),
        moves,
    })
}

/// `dir` as the operating system names it, made if there is none.
fn real(dir: &Path) -> Result<PathBuf, OpenError> {
    std::fs::create_dir_all(dir).map_err(|e| OpenError::directory("made", e))?;
    dir.canonicalize()
        .map_err(|e| OpenError::directory("read", e))
}
