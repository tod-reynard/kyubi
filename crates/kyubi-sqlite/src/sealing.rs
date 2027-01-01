// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moving a database that is not encrypted into one that is.
//!
//! The copy is written beside the original, read back and compared with it,
//! and then renamed over it. The name therefore holds the whole original up to
//! the rename and the whole copy from then on, wherever this stops (DB-6). A
//! copy that a stopped move left is deleted by the next one, never used.

use std::ffi::{OsStr, OsString};
use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kyubi_core::database::{
    Beside, FileSeen, FirstStep, MoveEnd, MoveFacts, OpenWith, ReplacePermit, Unmet, end_of_move,
    first_step, open_after_move,
};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use zeroize::Zeroizing;

use super::{OpenError, PageKey, keyed};

/// The names matrix-sdk gives its databases end so.
const DATABASE: &str = "sqlite3";
/// What a copy's name adds to its original's until it replaces it.
const COPY: &str = ".sealing";
/// What every SQLite database starts with that is not encrypted.
const PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";
/// How long a move waits for another kyubi to let go of a database.
const BUSY: Duration = Duration::from_secs(2);

/// What became of one database that was not encrypted.
#[derive(Clone, Debug)]
pub struct Moved {
    /// The database's file name, which is matrix-sdk's own.
    pub file: OsString,
    /// How its move ended.
    pub outcome: Outcome,
}

/// How a move ended.
#[derive(Clone, Copy, Debug)]
pub enum Outcome {
    /// The database is encrypted.
    Encrypted,
    /// The database is what it was, and is opened as it is for this run.
    Kept(MoveError),
    /// The database is not opened in this run (Q920): its name holds nothing
    /// although a copy is beside it, where a new database would hide the loss;
    /// or the disk may still undo the rename, and would lose with it what is
    /// written until then. With what failed, if something did in this run.
    Shut(Option<MoveError>),
}

/// Why a database was not moved.
#[derive(Clone, Copy, Debug, thiserror::Error)]
pub enum MoveError {
    /// SQLite failed: another program has the database open, or the disk is
    /// full, for example. Its message is dropped, since it repeats the name
    /// the copy was given, with the key in it; its code is kept.
    #[error("the database could not be {0} (SQLite code {1})")]
    Sqlite(&'static str, i32),
    /// A file could not be read or written, with the operating system's code
    /// for why, or 0.
    #[error("a file of the database could not be {0} (system code {1})")]
    File(&'static str, i32),
    /// The core did not let the copy replace the original.
    #[error("the copy may not replace the database: {0:?}")]
    Unmet(Unmet),
}

impl MoveError {
    /// A fixed word for the log: what the move failed at.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            Self::Sqlite(at, _) | Self::File(at, _) => at,
            Self::Unmet(Unmet::NotAlone) => "in use",
            Self::Unmet(Unmet::LeftBeside | Unmet::BesideNotFlushed) => "log left",
            Self::Unmet(Unmet::CopyNotIntact) => "copy damaged",
            Self::Unmet(Unmet::CopyDiffers) => "copy differs",
            Self::Unmet(Unmet::CopyNotFlushed) => "copy not flushed",
            Self::Unmet(Unmet::CopyNotEncrypted) => "copy not encrypted",
        }
    }

    /// SQLite's or the operating system's code for why, or 0.
    #[must_use]
    pub const fn code(&self) -> i32 {
        match self {
            Self::Sqlite(_, code) | Self::File(_, code) => *code,
            Self::Unmet(_) => 0,
        }
    }

    fn sqlite(at: &'static str) -> impl Fn(rusqlite::Error) -> Self {
        move |e| Self::Sqlite(at, e.sqlite_extended_error_code().unwrap_or(0))
    }

    fn file(at: &'static str) -> impl Fn(std::io::Error) -> Self {
        move |e| Self::File(at, e.raw_os_error().unwrap_or(0))
    }
}

/// The places a move can be stopped at, for the tests that stop it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Held,
    Copied,
    ReadBack,
    Flushed,
    Allowed,
    Renamed,
    #[cfg(unix)]
    Wiped,
}

/// Told of each step as it is done.
pub(crate) type Watch<'a> = &'a mut dyn FnMut(Step);

/// Moves the databases in `dir` that are not encrypted. `named` is the
/// directory as [`keyed`] knows it.
pub(crate) fn move_all(dir: &Path, named: &Path, key: &PageKey) -> Result<Vec<Moved>, OpenError> {
    move_all_watched(dir, named, key, &mut |_step| {})
}

pub(crate) fn move_all_watched(
    dir: &Path,
    named: &Path,
    key: &PageKey,
    watch: Watch<'_>,
) -> Result<Vec<Moved>, OpenError> {
    let read = |e| OpenError::directory("read", e);
    // Not the canonical path, which on Windows is of a form SQLite's URIs do
    // not take.
    let dir = std::path::absolute(dir).map_err(&read)?;
    let mut files = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(&dir).map_err(&read)? {
        let name = entry.map_err(&read)?.file_name();
        if Path::new(&name).extension() == Some(OsStr::new(DATABASE)) {
            files.insert(name);
        } else if let Some(original) = name.to_str().and_then(|name| name.strip_suffix(COPY)) {
            files.insert(original.into());
        }
    }
    let ask = |file: &OsStr| {
        let path = dir.join(file);
        let leftover = beside(&suffixed(&path, COPY)) != Beside::Absent;
        let seen = seen(&path);
        if seen == FileSeen::Other {
            // A move that was stopped right after its rename did not get to
            // this. Q920 has what a failure should mean.
            let _tried = flush_directory(&path);
        }
        first_step(seen, leftover)
    };
    let mut moved = Vec::new();
    if files.iter().all(|file| ask(file) == FirstStep::OpenWithKey) {
        return Ok(moved);
    }
    // One kyubi at a time. The question is asked again under the lock: the one
    // that had it may have moved them. Without the lock nothing is moved, and
    // what is there is used as it is.
    let locked = lock(&dir).map_err(MoveError::file("locked"));
    for file in files {
        let path = dir.join(&file);
        match ask(&file) {
            FirstStep::OpenWithKey => {}
            FirstStep::DoNotOpen => {
                keyed::open_file(named, &file, OpenWith::NotAtAll);
                moved.push(Moved {
                    file,
                    outcome: Outcome::Shut(None),
                });
            }
            FirstStep::MoveFirst => {
                keyed::moving(named, &file);
                let result = match &locked {
                    Ok(_lock) => move_one(&path, key, watch),
                    Err(e) => Err(*e),
                };
                // It went well only if the rename is on the disk too. A flush
                // that failed is not made good by another one, since the
                // system may tell of a lost write only once.
                let with = open_after_move(seen(&path), result.is_ok());
                let outcome = match (with, result) {
                    (OpenWith::WithKey, _) => Outcome::Encrypted,
                    (OpenWith::WithoutKey, Err(e)) => {
                        give_back(&path);
                        Outcome::Kept(e)
                    }
                    (OpenWith::WithoutKey, Ok(())) | (OpenWith::NotAtAll, _) => {
                        Outcome::Shut(result.err())
                    }
                };
                keyed::open_file(named, &file, with);
                // Of a database that is gone the copy is all that is left.
                if locked.is_ok() && !matches!(outcome, Outcome::Shut(_)) {
                    let _tried = remove_copy(&suffixed(&path, COPY));
                }
                moved.push(Moved { file, outcome });
            }
        }
    }
    Ok(moved)
}

/// Keeps other kyubis from moving the same databases until it is dropped. Fails
/// where another one is still moving them after a while.
fn lock(dir: &Path) -> std::io::Result<File> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("moving.lock"))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < BUSY => {
                std::thread::park_timeout(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

fn move_one(path: &Path, key: &PageKey, watch: Watch<'_>) -> Result<(), MoveError> {
    let copy = suffixed(path, COPY);
    remove_copy(&copy).map_err(MoveError::file("cleared"))?;
    // Opened before SQLite's own handle and dropped after it: closing any
    // handle of a file gives up every lock the process has on it.
    #[cfg(unix)]
    let old = File::options()
        .write(true)
        .open(path)
        .map_err(MoveError::file("opened"))?;
    let original = Original::hold(path)?;
    watch(Step::Held);
    let permit = prepare(path, &copy, &original, key, watch)?;
    watch(Step::Allowed);
    // On Windows a file SQLite has open cannot be renamed over, so there the
    // database is let go of an instant before.
    #[cfg(not(unix))]
    drop(original);
    replace(permit, &copy, path).map_err(MoveError::file("replaced"))?;
    watch(Step::Renamed);
    // Only now that the rename is on the disk: were it undone by a power cut,
    // the name would hold the original again, which has to be whole then.
    // Windows renames over no file that somebody has open, so there the space
    // it took is only given back.
    #[cfg(unix)]
    {
        drop(original);
        let _tried = wipe(old);
        watch(Step::Wiped);
    }
    Ok(())
}

/// Copies the original, and asks the core whether the copy may replace it.
fn prepare(
    path: &Path,
    copy: &Path,
    original: &Original,
    key: &PageKey,
    watch: Watch<'_>,
) -> Result<ReplacePermit, MoveError> {
    original.copy_to(copy, key)?;
    watch(Step::Copied);
    let back = read_back(copy)?;
    let copy_same = match &back {
        Some(back) => *back == contents(&original.0)?,
        None => false,
    };
    watch(Step::ReadBack);
    let copy_flushed = flush(copy).is_ok();
    watch(Step::Flushed);
    let absent = |suffix| beside(&suffixed(copy, suffix)) == Beside::Absent;
    let facts = MoveFacts {
        original_held: original.is_held(),
        log: beside(&suffixed(path, "-wal")),
        journal: beside(&suffixed(path, "-journal")),
        // The log was deleted when the original was taken hold of. That has to
        // be on the disk before the rename: a log that came back after a power
        // cut would be played into the copy.
        beside_flushed: flush_beside(path).is_ok(),
        copy_intact: back.is_some() && absent("-wal") && absent("-journal"),
        copy_same,
        copy_flushed,
        copy_seen: seen(copy),
    };
    match end_of_move(facts) {
        MoveEnd::Replace(permit) => Ok(permit),
        MoveEnd::Keep(unmet) => Err(MoveError::Unmet(unmet)),
    }
}

/// Renames the copy over the original, on the core's permit.
fn replace(_permit: ReplacePermit, copy: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(copy, path)?;
    // The new name may be lost with the power until this is done, and the old
    // one is then still there, whole.
    flush_directory(path)
}

/// The original, which no other connection can read or write.
struct Original(Connection);

impl Original {
    fn hold(path: &Path) -> Result<Self, MoveError> {
        let held = MoveError::sqlite("held");
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let original = Self(
            keyed::as_moves_own(|| Connection::open_with_flags(path, flags))
                .map_err(MoveError::sqlite("opened"))?,
        );
        original.0.busy_timeout(BUSY).map_err(&held)?;
        // Leaving the log needs the database to itself, and writes what the
        // log still holds into it.
        let mode = text(&original.0, "PRAGMA journal_mode = DELETE").map_err(&held)?;
        if mode != "delete" {
            return Err(MoveError::Unmet(Unmet::NotAlone));
        }
        // In this mode a lock once taken is kept.
        let _mode = text(&original.0, "PRAGMA locking_mode = EXCLUSIVE").map_err(&held)?;
        original
            .0
            .execute_batch("BEGIN EXCLUSIVE; COMMIT;")
            .map_err(&held)?;
        Ok(original)
    }

    /// Whether the original is still nobody else's.
    fn is_held(&self) -> bool {
        text(&self.0, "PRAGMA main.locking_mode").is_ok_and(|mode| mode == "exclusive")
            && text(&self.0, "PRAGMA main.journal_mode").is_ok_and(|mode| mode == "delete")
            && self.0.execute_batch("BEGIN EXCLUSIVE; COMMIT;").is_ok()
    }

    /// Writes an encrypted copy to `copy`, where there is no file.
    fn copy_to(&self, copy: &Path, key: &PageKey) -> Result<(), MoveError> {
        let uri = uri(copy, key).ok_or(MoveError::File("named", 0))?;
        self.0
            .execute("VACUUM INTO ?1", [uri.as_str()])
            .map_err(MoveError::sqlite("copied"))?;
        Ok(())
    }
}

/// Gives an original that stays the log back that matrix-sdk sets up only when
/// it makes a database. Without it the database works too, more slowly.
fn give_back(path: &Path) {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let opened = keyed::as_moves_own(|| Connection::open_with_flags(path, flags));
    if let Ok(original) = opened {
        let _tried = original.busy_timeout(BUSY);
        let _tried = text(&original, "PRAGMA journal_mode = WAL");
    }
}

/// `path` as SQLite's URI, with the key the copy is written under.
fn uri(path: &Path, key: &PageKey) -> Option<Zeroizing<String>> {
    use std::fmt::Write as _;
    let path = path.to_str()?;
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    // Long enough for the whole, so that no copy of the key is left behind.
    let mut uri = Zeroizing::new(String::with_capacity(path.len() * 3 + 96));
    uri.push_str(if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.:".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").ok()?;
        }
    }
    uri.push_str("?key=raw:hex:");
    for byte in key.0.iter() {
        write!(uri, "{byte:02x}").ok()?;
    }
    Some(uri)
}

/// Opens the copy as matrix-sdk will, gives it the log matrix-sdk expects,
/// and reads it whole. `None` when SQLite finds it damaged.
fn read_back(copy: &Path) -> Result<Option<Contents>, MoveError> {
    let read = MoveError::sqlite("read back");
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let back = Connection::open_with_flags(copy, flags).map_err(&read)?;
    if text(&back, "PRAGMA journal_mode = WAL").map_err(&read)? != "wal" {
        return Ok(None);
    }
    if text(&back, "PRAGMA integrity_check").map_err(&read)? != "ok" {
        return Ok(None);
    }
    let contents = contents(&back).map_err(|_e| MoveError::Unmet(Unmet::CopyNotIntact))?;
    // The last connection takes its log along.
    back.close().map_err(|(_back, e)| read(e))?;
    Ok(Some(contents))
}

/// Everything a database holds, but for where in the file it is.
#[derive(PartialEq, Eq)]
struct Contents {
    user_version: i64,
    application_id: i64,
    encoding: String,
    /// The schema's entries, each with its type, name, table and text.
    schema: Vec<[Option<String>; 4]>,
    /// Each table's rows in their order, hashed.
    tables: Vec<(String, u64, blake3::Hash)>,
}

fn contents(db: &Connection) -> Result<Contents, MoveError> {
    let read = MoveError::sqlite("compared");
    let number = |pragma: &str| db.query_row(pragma, (), |row| row.get::<_, i64>(0));
    let mut schema: Vec<[Option<String>; 4]> = db
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema")
        .and_then(|mut query| {
            query
                .query_map((), |row| {
                    Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])
                })?
                .collect()
        })
        .map_err(&read)?;
    schema.sort();
    let mut tables = Vec::new();
    for [kind, name, ..] in &schema {
        if kind.as_deref() == Some("table")
            && let Some(name) = name
        {
            let (rows, hash) = rows(db, name).map_err(&read)?;
            tables.push((name.clone(), rows, hash));
        }
    }
    Ok(Contents {
        user_version: number("PRAGMA user_version").map_err(&read)?,
        application_id: number("PRAGMA application_id").map_err(&read)?,
        encoding: text(db, "PRAGMA encoding").map_err(&read)?,
        schema,
        tables,
    })
}

/// How many rows a table has, and the hash of all their values. The copy has
/// the rows in the same order, though not always under the same row numbers.
fn rows(db: &Connection, table: &str) -> rusqlite::Result<(u64, blake3::Hash)> {
    let table = table.replace('"', "\"\"");
    let mut query = db.prepare(&format!("SELECT * FROM \"{table}\" NOT INDEXED"))?;
    let columns = query.column_count();
    let mut rows = query.query(())?;
    let mut hash = blake3::Hasher::new();
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        for column in 0..columns {
            let (kind, bytes): (u8, &[u8]) = match row.get_ref(column)? {
                ValueRef::Null => (0, &[]),
                ValueRef::Integer(n) => (1, &n.to_le_bytes()),
                ValueRef::Real(x) => (2, &x.to_bits().to_le_bytes()),
                ValueRef::Text(text) => (3, text),
                ValueRef::Blob(blob) => (4, blob),
            };
            hash.update(&[kind]);
            hash.update(&bytes.len().to_le_bytes());
            hash.update(bytes);
        }
    }
    Ok((count, hash.finalize()))
}

/// The one text a statement answers.
fn text(db: &Connection, sql: &str) -> rusqlite::Result<String> {
    db.query_row(sql, (), |row| row.get(0))
}

/// What the file at `path` begins with. Never asked while this process has a
/// connection to it: closing the file would give up that connection's locks.
fn seen(path: &Path) -> FileSeen {
    let mut head = [0; 16];
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return FileSeen::Missing,
        Err(_) => return FileSeen::Unreadable,
    };
    match (file.metadata(), file.read_exact(&mut head)) {
        (Ok(data), _) if data.len() == 0 => FileSeen::Empty,
        (Ok(_), Ok(())) if head == *PLAIN_HEADER => FileSeen::Plain,
        (Ok(_), Ok(())) => FileSeen::Other,
        _ => FileSeen::Unreadable,
    }
}

/// Whether there is something in the file at `path`, which is not opened.
fn beside(path: &Path) -> Beside {
    match std::fs::symlink_metadata(path) {
        Ok(data) if data.len() == 0 => Beside::Empty,
        Ok(_) => Beside::Filled,
        Err(e) if e.kind() == ErrorKind::NotFound => Beside::Absent,
        Err(_) => Beside::Unknown,
    }
}

/// Deletes what is left of a copy.
fn remove_copy(copy: &Path) -> std::io::Result<()> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        match std::fs::remove_file(suffixed(copy, suffix)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// `path` with `suffix` added to its file name.
fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Has the disk hold the file.
fn flush(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    tests::may_flush()?;
    File::options().write(true).open(path)?.sync_all()
}

/// Has the disk hold what is beside the original: that its log and journal are
/// gone, or that they are empty.
fn flush_beside(path: &Path) -> std::io::Result<()> {
    for suffix in ["-wal", "-journal"] {
        let file = suffixed(path, suffix);
        if beside(&file) != Beside::Absent {
            flush(&file)?;
        }
    }
    flush_directory(path)
}

/// Has the disk hold which files are beside `path`, and under which names: a
/// file that was written and renamed may otherwise be gone after a power cut,
/// although its own bytes were flushed. Wanted before anything is deleted that
/// the new file stands for.
///
/// # Errors
///
/// When the disk does not say that it holds them.
pub fn flush_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    tests::may_flush()?;
    let dir = path.parent().unwrap_or(path);
    #[cfg(windows)]
    let dir = {
        use std::os::windows::fs::OpenOptionsExt as _;
        /// What Windows opens a directory with.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        // Its flush asks for the right to write.
        File::options()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)?
    };
    #[cfg(not(windows))]
    let dir = File::open(dir)?;
    dir.sync_all()
}

/// Overwrites a file that has no name any more, so that the disk holds nothing
/// of it, as far as the disk writes in place.
#[cfg(unix)]
fn wipe(mut file: File) -> std::io::Result<()> {
    use std::io::{Seek as _, SeekFrom, Write as _};
    let zeros = vec![0; 64 * 1024];
    let mut left = file.metadata()?.len();
    file.seek(SeekFrom::Start(0))?;
    while left > 0 {
        let len = left.min(zeros.len() as u64);
        let some = usize::try_from(len).map_or(&zeros[..], |len| &zeros[..len]);
        file.write_all(some)?;
        left -= len;
    }
    file.sync_all()
}

#[cfg(test)]
#[path = "sealing/tests.rs"]
mod tests;
