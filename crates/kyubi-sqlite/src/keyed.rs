// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key of every connection this process opens.
//!
//! SQLite calls [`opened`] at the end of `sqlite3_open_v2`, before anything
//! is read from the database, and fails the open if it fails.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, OsStr, OsString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use kyubi_core::database::{ConnectionStep, OpenWith, Place, Registered, connection_step};
use libsqlite3_sys as ffi;
use zeroize::Zeroizing;

use super::{Moves, OpenError, PageKey};

/// What the page encryption takes for a key that is used as it is.
const RAW: &[u8] = b"raw:bin:";

/// One directory's databases.
struct Entry {
    key: PageKey,
    /// The files that are not simply opened with the key: `None` for one that
    /// is not opened at all.
    others: BTreeMap<OsString, Option<Registered>>,
    /// What its holders share: the moves are the first one's to make.
    moves: Arc<Moves>,
    holders: usize,
}

/// Which databases this process may open, and how. Paths are as the operating
/// system names them.
struct Book {
    guarded: BTreeSet<PathBuf>,
    open: BTreeMap<PathBuf, Entry>,
}

static BOOK: RwLock<Book> = RwLock::new(Book {
    guarded: BTreeSet::new(),
    open: BTreeMap::new(),
});

thread_local! {
    /// Whether the connection this thread opens now is a move's own, reading
    /// the original.
    static MOVES_OWN: Cell<bool> = const { Cell::new(false) };
}

fn book() -> RwLockReadGuard<'static, Book> {
    BOOK.read().unwrap_or_else(PoisonError::into_inner)
}

fn book_mut() -> RwLockWriteGuard<'static, Book> {
    BOOK.write().unwrap_or_else(PoisonError::into_inner)
}

/// Has SQLite call [`opened`] for every connection from now on.
#[expect(unsafe_code, reason = "D631: rusqlite has no safe form of this call")]
pub(crate) fn install() -> Result<(), OpenError> {
    static INSTALLED: OnceLock<c_int> = OnceLock::new();
    // SAFETY: `opened` has the signature SQLite calls an extension's entry
    // point with, is a function of this program and so never goes away, and
    // unwinds into nobody.
    let code = *INSTALLED.get_or_init(|| unsafe { ffi::sqlite3_auto_extension(Some(opened)) });
    if code == ffi::SQLITE_OK {
        Ok(())
    } else {
        Err(OpenError::Unsupported)
    }
}

/// Keeps every database under `root` shut that has no key.
pub(crate) fn guard(root: PathBuf) {
    if !book().guarded.contains(&root) {
        book_mut().guarded.insert(root);
    }
}

/// Gives the databases in `dir` their key, and one holder more.
pub(crate) fn register(dir: &Path, key: &PageKey) -> Result<Arc<Moves>, OpenError> {
    let mut book = book_mut();
    book.guarded.insert(dir.to_owned());
    if let Some(entry) = book.open.get_mut(dir) {
        if *entry.key.0 != *key.0 {
            return Err(OpenError::OtherKey);
        }
        entry.holders += 1;
        return Ok(Arc::clone(&entry.moves));
    }
    let moves = Arc::<Moves>::default();
    book.open.insert(
        dir.to_owned(),
        Entry {
            key: key.clone(),
            others: BTreeMap::new(),
            moves: Arc::clone(&moves),
            holders: 1,
        },
    );
    Ok(moves)
}

/// Has `file` of the registered `dir` opened by its move alone.
pub(crate) fn moving(dir: &Path, file: &OsStr) {
    if let Some(entry) = book_mut().open.get_mut(dir) {
        entry
            .others
            .insert(file.to_owned(), Some(Registered::Moving));
    }
}

/// Has `file` of the registered `dir` opened as `with` says.
pub(crate) fn open_file(dir: &Path, file: &OsStr, with: OpenWith) {
    if let Some(entry) = book_mut().open.get_mut(dir) {
        let other = match with {
            OpenWith::WithKey => {
                entry.others.remove(file);
                return;
            }
            OpenWith::WithoutKey => Some(Registered::WithoutKey),
            OpenWith::NotAtAll => None,
        };
        entry.others.insert(file.to_owned(), other);
    }
}

/// One holder of `dir` less; the last one takes the key along. The directory
/// stays guarded.
pub(crate) fn forget(dir: &Path) {
    let mut book = book_mut();
    if let Some(entry) = book.open.get_mut(dir) {
        entry.holders = entry.holders.saturating_sub(1);
        if entry.holders == 0 {
            book.open.remove(dir);
        }
    }
}

/// Runs `open`, which opens the original of a move, as the move's own.
pub(crate) fn as_moves_own<T>(open: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MOVES_OWN.set(false);
        }
    }
    MOVES_OWN.set(true);
    let _reset = Reset;
    open()
}

/// What becomes of a connection to the database at `path`, and the key if it
/// gets one.
fn step_for(path: &Path) -> (ConnectionStep, Option<PageKey>) {
    let book = book();
    let moves_own = MOVES_OWN.get();
    // Asked of the file's directory entry alone: opening the file and closing
    // it again would give up the locks of this process's other connections.
    let has_bytes = std::fs::metadata(path).is_ok_and(|data| data.len() > 0);
    let named = path
        .parent()
        .and_then(|dir| dir.canonicalize().ok())
        .zip(path.file_name());
    let place = match &named {
        Some((dir, _)) if book.guarded.iter().any(|root| dir.starts_with(root)) => Place::Inside,
        Some(_) => Place::Outside,
        None if book.guarded.is_empty() => Place::Outside,
        None => Place::Unknown,
    };
    let entry = named
        .as_ref()
        .and_then(|(dir, file)| Some((book.open.get(dir)?, *file)));
    let registered = entry.and_then(|(entry, file)| match entry.others.get(file) {
        Some(other) => *other,
        None => Some(Registered::WithKey),
    });
    (
        connection_step(place, registered, has_bytes, moves_own),
        entry.map(|(entry, _)| entry.key.clone()),
    )
}

/// The path of a connection's database, or `None` for one in memory or in a
/// temporary file, which has no name.
#[expect(unsafe_code, reason = "D631: read before the connection is rusqlite's")]
fn path_of(db: *mut ffi::sqlite3) -> Option<PathBuf> {
    // SAFETY: SQLite calls `opened` with a connection whose main database is
    // set up, and "main" names it.
    let name = unsafe { ffi::sqlite3_db_filename(db, c"main".as_ptr()) };
    if name.is_null() {
        return None;
    }
    // SAFETY: a name that is not null ends in a zero byte and lives as long as
    // the connection, which outlives this function.
    let bytes = unsafe { CStr::from_ptr(name) }.to_bytes();
    if bytes.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(PathBuf::from(OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        // SQLite's names are UTF-8 on Windows. One that is not has no parent
        // that could be read, and is refused.
        Some(PathBuf::from(String::from_utf8_lossy(bytes).into_owned()))
    }
}

/// Hands `key` to the connection.
#[expect(unsafe_code, reason = "D631: rusqlite has no form of this call")]
fn set_key(db: *mut ffi::sqlite3, key: &PageKey) -> c_int {
    let mut raw = Zeroizing::new(Vec::with_capacity(RAW.len() + key.0.len()));
    raw.extend_from_slice(RAW);
    raw.extend_from_slice(key.0.as_slice());
    let Ok(len) = c_int::try_from(raw.len()) else {
        return ffi::SQLITE_ERROR;
    };
    // SAFETY: the connection is the one SQLite is opening, the name ends in a
    // zero byte, and SQLite reads `len` bytes of the key and keeps no pointer
    // to them.
    unsafe { ffi::sqlite3_key_v2(db, c"main".as_ptr(), raw.as_ptr().cast::<c_void>(), len) }
}

/// Called by SQLite for each new connection. Nothing is read or written yet.
#[expect(unsafe_code, reason = "D631: the signature is SQLite's")]
unsafe extern "C" fn opened(
    db: *mut ffi::sqlite3,
    _message: *mut *mut c_char,
    _api: *const ffi::sqlite3_api_routines,
) -> c_int {
    std::panic::catch_unwind(|| {
        let Some(path) = path_of(db) else {
            return ffi::SQLITE_OK;
        };
        match step_for(&path) {
            (ConnectionStep::LeaveAlone | ConnectionStep::OpenWithoutKey, _) => ffi::SQLITE_OK,
            (ConnectionStep::UseKey, Some(key)) => set_key(db, &key),
            (ConnectionStep::UseKey, None) | (ConnectionStep::Refuse, _) => ffi::SQLITE_AUTH,
        }
    })
    .unwrap_or(ffi::SQLITE_ERROR)
}
