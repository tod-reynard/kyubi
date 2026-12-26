// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The directory in which sealed settings lie as text while the user edits
//! them outside kyubi (D622;
//! [configuration.md, Editing sealed settings as text](../../../docs/configuration.md#editing-sealed-settings-as-text)).
//!
//! `<cache>/edit/` holds one directory for each program that has a text
//! open, with a random name, and beside it a file of that name which the
//! program keeps locked for as long as it runs. A program that ended without
//! cleaning up, as in a crash, holds no lock any more, so whoever comes next
//! deletes what it left ([`clean`]).

use std::fs::{File, TryLockError};
use std::hash::{BuildHasher as _, RandomState};
use std::io;
use std::path::{Path, PathBuf};

use crate::text::Draft;

/// Restricts a directory to its owner, as `kyubi_platform::set_owner_only`
/// does.
pub type OwnerOnly = fn(&Path) -> io::Result<()>;

/// Held by whoever makes or deletes directories, so that no other program
/// takes one that is being made for one that was left.
const GATE: &str = "lock";

const LOCK: &str = "lock";

fn edits(cache: &Path) -> PathBuf {
    cache.join("edit")
}

fn opened(path: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

/// Waits for the gate of `<cache>/edit/`, which is held for moments only.
fn gate(edits: &Path) -> io::Result<File> {
    let gate = opened(&edits.join(GATE))?;
    gate.lock()?;
    Ok(gate)
}

/// Sixteen hexadecimal digits that nothing can be read from.
fn random_name() -> String {
    format!("{:016x}", RandomState::new().hash_one(0_u8))
}

/// The files this program gave out to edit. Dropping it deletes them.
#[derive(Debug)]
pub struct EditDir {
    dir: PathBuf,
    lock: Option<File>,
    lock_file: PathBuf,
}

impl EditDir {
    /// Makes a directory of this program's own under `<cache>/edit/`, which
    /// only the user can read.
    ///
    /// # Errors
    ///
    /// It cannot be made, or not be kept from other users.
    pub fn new(cache: &Path, owner_only: OwnerOnly) -> io::Result<Self> {
        let edits = edits(cache);
        std::fs::create_dir_all(&edits)?;
        owner_only(&edits)?;
        let _gate = gate(&edits)?;
        let name = random_name();
        let lock_file = edits.join(format!("{name}.{LOCK}"));
        let lock = opened(&lock_file)?;
        lock.lock()?;
        let dir = edits.join(name);
        // Fails if the name is taken, by a link for example, and then nothing
        // of that name is touched.
        std::fs::create_dir(&dir)?;
        let made = Self {
            dir,
            lock: Some(lock),
            lock_file,
        };
        owner_only(&made.dir)?;
        Ok(made)
    }

    /// The directory, to watch for saves.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// Writes `draft` to a new file with a random name, and beside it the
    /// `schema` it refers to.
    ///
    /// # Errors
    ///
    /// One of the two cannot be written.
    pub fn give_out(&self, draft: &Draft, schema: &str) -> io::Result<PathBuf> {
        std::fs::write(self.dir.join(draft.of.schema_name()), schema)?;
        let path = self.dir.join(format!(
            "settings-{}.{}",
            random_name(),
            draft.format.name()
        ));
        std::fs::write(&path, &draft.text)?;
        Ok(path)
    }

    /// Writes `text` to `file`, one that [`Self::give_out`] answered, whole
    /// or not at all: a part of it would pass for a save of the user's.
    ///
    /// # Errors
    ///
    /// It cannot be written, and `file` holds what it held.
    pub fn rewrite(&self, file: &Path, text: &str) -> io::Result<()> {
        let new = self.dir.join(format!("new-{}", random_name()));
        let written = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, file));
        if written.is_err() {
            let _removed = std::fs::remove_file(&new);
        }
        written
    }

    /// Whether the directory and its lock are still there. Whoever empties
    /// the cache takes both, and a directory made again in their place would
    /// be nobody's.
    pub fn whole(&self) -> bool {
        self.dir.is_dir() && self.lock_file.is_file()
    }

    /// Deletes the directory with the texts in it.
    ///
    /// # Errors
    ///
    /// Something in it cannot be deleted, such as a file that an editor keeps
    /// open on Windows. The directory is given back, still locked, to be
    /// closed later.
    pub fn close(mut self) -> Result<(), Self> {
        if self.delete() { Ok(()) } else { Err(self) }
    }

    /// Deletes the directory, and then its lock. Answers whether it is gone.
    fn delete(&mut self) -> bool {
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return false,
            _ => {}
        }
        if let Some(lock) = self.lock.take() {
            drop(lock);
            let _removed = std::fs::remove_file(&self.lock_file);
        }
        true
    }
}

impl Drop for EditDir {
    fn drop(&mut self) {
        // What cannot be deleted now goes at the next start: the lock is free
        // from here on.
        let _gone = self.delete();
    }
}

/// Deletes what programs that ended without it left under `<cache>/edit/`.
/// Called at the start and when kyubi is unlocked; a directory whose program
/// still runs stays.
///
/// # Errors
///
/// Something is there that cannot be listed or deleted.
pub fn clean(cache: &Path) -> io::Result<()> {
    let edits = edits(cache);
    if !edits.try_exists()? {
        return Ok(());
    }
    let _gate = gate(&edits)?;
    let mut kept = Ok(());
    for entry in std::fs::read_dir(&edits)? {
        let entry = entry?;
        // Not followed, if it is a link.
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let lock_file = edits.join(format!("{}.{LOCK}", entry.file_name().display()));
        if lock_file.try_exists()? {
            match opened(&lock_file)?.try_lock() {
                Err(TryLockError::WouldBlock) => continue,
                // Where the file system has no locks nobody can say, and a
                // file that is being edited must not go.
                Err(TryLockError::Error(e)) => {
                    kept = Err(e);
                    continue;
                }
                Ok(()) => {}
            }
        }
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {
                let _removed = std::fs::remove_file(&lock_file);
            }
            Err(e) => kept = Err(e),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FileFormat, TextOf};

    fn draft() -> Draft {
        Draft {
            of: TextOf::Room,
            format: FileFormat::Jsonc,
            text: "{}".to_owned(),
        }
    }

    /// What a program left goes with the next clean, and what one that runs
    /// has open stays. The names say nothing, and a text goes with its
    /// program.
    #[test]
    fn only_what_was_left_goes() {
        let cache = std::env::temp_dir().join(format!("kyubi-edit-dir-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&cache);
        clean(&cache).expect("nothing there");
        assert!(!cache.exists(), "and nothing made");

        let open = |cache: &Path| EditDir::new(cache, |_| Ok(())).expect("a directory");
        let runs = open(&cache);
        let file = runs.give_out(&draft(), "{}").expect("written");
        assert_eq!(std::fs::read_to_string(&file).expect("there"), "{}");
        assert!(file.with_file_name(TextOf::Room.schema_name()).exists());

        // A program that crashed leaves all but the hold on its lock.
        let crashed = cache.join("edit").join("crashed");
        std::fs::create_dir(&crashed).expect("made");
        std::fs::write(cache.join("edit").join("crashed.lock"), "").expect("written");
        let left = crashed.join("text.jsonc");
        std::fs::write(&left, "{}").expect("written");
        let unlocked = cache.join("edit").join("no-lock-file");
        std::fs::create_dir(&unlocked).expect("made");

        clean(&cache).expect("cleaned");
        assert!(file.exists(), "the program still runs");
        assert!(!left.exists() && !unlocked.exists());
        assert_eq!(
            std::fs::read_dir(cache.join("edit"))
                .expect("there")
                .count(),
            3,
            "the gate, one directory and its lock"
        );
        drop(runs);
        assert!(!file.exists());
        assert_eq!(
            std::fs::read_dir(cache.join("edit"))
                .expect("there")
                .count(),
            1
        );
        let _removed = std::fs::remove_dir_all(&cache);
    }

    /// A text is replaced whole or not at all, and a directory that somebody
    /// took away is known to be gone.
    #[test]
    fn a_text_is_replaced_whole() {
        let cache = std::env::temp_dir().join(format!("kyubi-edit-whole-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&cache);
        let runs = EditDir::new(&cache, |_| Ok(())).expect("a directory");
        let file = runs.give_out(&draft(), "{}").expect("written");
        runs.rewrite(&file, "{ /* new */ }").expect("replaced");
        assert_eq!(
            std::fs::read_to_string(&file).expect("there"),
            "{ /* new */ }"
        );
        // A folder in the file's place stands for a write that fails.
        let taken = runs.path().join("taken");
        std::fs::create_dir_all(taken.join("inside")).expect("made");
        runs.rewrite(&taken, "{}").expect_err("not written");
        let left = std::fs::read_dir(runs.path()).expect("there").count();
        assert_eq!(left, 3, "the schema, the text and the folder");
        assert!(runs.whole());
        std::fs::remove_dir_all(cache.join("edit")).expect("emptied");
        assert!(!runs.whole());
        runs.close().expect("nothing is left to delete");
        let _removed = std::fs::remove_dir_all(&cache);
    }

    /// A file that a program keeps open without sharing it stays, and goes
    /// once the program lets go.
    #[cfg(windows)]
    #[test]
    fn a_file_kept_open_is_deleted_later() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let cache = std::env::temp_dir().join(format!("kyubi-edit-kept-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&cache);
        let runs = EditDir::new(&cache, |_| Ok(())).expect("a directory");
        let file = runs.give_out(&draft(), "{}").expect("written");
        let kept = File::options().read(true).share_mode(0).open(&file);
        let runs = runs.close().expect_err("it is open");
        clean(&cache).expect("nothing of a program that runs");
        assert!(file.exists());
        drop(kept);
        runs.close().expect("deleted");
        assert!(!file.exists());
        let _removed = std::fs::remove_dir_all(&cache);
    }

    /// A directory that cannot be kept from others is given up, with nothing
    /// in it.
    #[test]
    fn a_directory_others_can_read_is_not_used() {
        let cache = std::env::temp_dir().join(format!("kyubi-edit-open-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&cache);
        let refuse: OwnerOnly = |dir| {
            if dir.ends_with("edit") {
                Ok(())
            } else {
                Err(io::Error::other("no"))
            }
        };
        EditDir::new(&cache, refuse).expect_err("refused");
        assert_eq!(
            std::fs::read_dir(cache.join("edit"))
                .expect("there")
                .count(),
            1
        );
        let _removed = std::fs::remove_dir_all(&cache);
    }
}
