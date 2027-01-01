// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The move of `<data>` out of the roaming folder on Windows (D792, bug
//! B621). Until D792 it was `AppData\Roaming\kyubi\data`, which a domain with
//! roaming profiles copies to a server; it is `AppData\Local\kyubi\data`.
//!
//! What to do next is `kyubi_core::data_move::next_step`'s to say (component
//! 149, [verification.md](../../../docs/verification.md)). This module says
//! what is in the folders, does the step, and looks again. A start that is
//! killed at any point leaves every file somewhere the next one finds it.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kyubi_core::data_move::{MoveStep, Place, next_step};
#[cfg(windows)]
use kyubi_matrix::log_events;
use kyubi_platform::{INSTANCE_LOCK, InstanceError, SoleInstance, hold_instance, runs_on};

/// The file in a finished copy that says it is one. It comes with the rename
/// that makes NEW, and goes once what was copied is deleted. Without it a NEW
/// beside an ASIDE is somebody else's, and ASIDE stays.
const COPIED: &str = "moved-from-roaming";

/// More steps than any start takes: four, and one more for each of the three
/// that can fail.
const STEPS: usize = 12;

/// How long a rename is tried while some program has a file open in the
/// folder: a search index or a virus scanner lets go of it soon.
const BUSY: Duration = Duration::from_secs(2);

/// The five folders of the move.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
    /// Where `<data>` was.
    old: PathBuf,
    /// OLD, set aside to be copied to another volume.
    aside: PathBuf,
    /// ASIDE, once its copy is in use: rubbish.
    done: PathBuf,
    /// Where `<data>` is.
    new: PathBuf,
    /// A copy that is not finished: rubbish at a start.
    partial: PathBuf,
}

impl Folders {
    /// The folders for a `<data>` that goes from `old` to `new`; `None` where
    /// the two are one, and nothing is to move.
    pub(crate) fn between(old: &Path, new: &Path) -> Option<Self> {
        let one = || Some(old.canonicalize().ok()? == new.canonicalize().ok()?);
        if old == new || one().unwrap_or(false) {
            return None;
        }
        let beside = |path: &Path, suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        Some(Self {
            aside: beside(old, ".moving"),
            done: beside(old, ".done"),
            partial: beside(new, ".partial"),
            old: old.to_owned(),
            new: new.to_owned(),
        })
    }
}

/// What a start does to the disk, so that a test can stop it anywhere and
/// have two folders on different volumes.
pub(crate) trait Disk {
    /// Gives a folder another name, or answers
    /// [`io::ErrorKind::CrossesDevices`].
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Makes a folder that is not there.
    fn create_dir(&self, path: &Path) -> io::Result<()>;
    /// Copies a file to one that is not there, and has the disk hold it.
    fn copy_file(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Writes an empty file and has the disk hold it.
    fn mark(&self, path: &Path) -> io::Result<()>;
    /// Removes a file.
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Removes a folder that is empty.
    fn remove_dir(&self, path: &Path) -> io::Result<()>;
    /// Removes a folder and what is in it, and follows no link.
    fn remove_tree(&self, path: &Path) -> io::Result<()>;
    /// As `kyubi_platform::flush_names`.
    fn flush_names(&self, dir: &Path) -> io::Result<bool>;
    /// Whether `e` says that some program has a file open there.
    fn in_use(&self, e: &io::Error) -> bool;
}

/// The computer's own disks.
pub(crate) struct RealDisk;

impl Disk for RealDisk {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let start = Instant::now();
        loop {
            match std::fs::rename(from, to) {
                Err(e) if in_use(&e) && start.elapsed() < BUSY => {
                    std::thread::park_timeout(Duration::from_millis(100));
                }
                answer => return answer,
            }
        }
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn copy_file(&self, from: &Path, to: &Path) -> io::Result<()> {
        let mut to = File::create_new(to)?;
        io::copy(&mut File::open(from)?, &mut to)?;
        to.sync_all()
    }

    fn mark(&self, path: &Path) -> io::Result<()> {
        File::create_new(path)?.sync_all()
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)
    }

    fn remove_tree(&self, path: &Path) -> io::Result<()> {
        // `remove_dir_all` refuses a link, of which only the link goes.
        if std::fs::symlink_metadata(path)?.is_symlink() {
            return std::fs::remove_dir(path).or_else(|_no_folder| std::fs::remove_file(path));
        }
        std::fs::remove_dir_all(path)
    }

    fn flush_names(&self, dir: &Path) -> io::Result<bool> {
        kyubi_platform::flush_names(dir)
    }

    fn in_use(&self, e: &io::Error) -> bool {
        in_use(e)
    }
}

/// Whether `e` says that some program has a file open there: Windows'
/// `ERROR_ACCESS_DENIED` for a folder, `ERROR_SHARING_VIOLATION` and
/// `ERROR_LOCK_VIOLATION`.
fn in_use(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// Where `<data>` is for this run.
#[derive(Debug)]
pub(crate) struct Settled {
    /// `<data>`.
    pub(crate) data: PathBuf,
    /// Whether this start moved anything.
    pub(crate) moved: bool,
    /// What stayed in the roaming folder, of which the user is told.
    pub(crate) behind: Option<Behind>,
    /// Keeps another start from moving until this kyubi ends. Where `<data>`
    /// stays in the roaming folder, no other computer moves it either.
    _mover: Option<Locks>,
}

impl Settled {
    /// Logs what this start did, if it did or found anything.
    #[cfg(windows)]
    pub(crate) fn log(&self) {
        if self.moved || self.behind.is_some() {
            tracing::info!(
                name: log_events::DATA_MOVE,
                moved = self.moved,
                behind = self.behind.map_or("nothing", Behind::name),
            );
        }
    }
}

/// What is still in the roaming folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Behind {
    /// `<data>` itself, in use there, because it could not be moved.
    InUse,
    /// Data that is not in use: an older version of kyubi made it since.
    Old,
    /// Data that was set aside and is not known to be in NEW.
    Aside,
    /// Some of what was set aside and copied: it could not be deleted.
    Copied,
}

impl Behind {
    /// Its name in the log.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::InUse => "in_use",
            Self::Old => "old",
            Self::Aside => "aside",
            Self::Copied => "copied",
        }
    }

    /// What the user is told.
    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::InUse => {
                "Kyubi's data could not be moved out of the roaming folder. Another program may \
                 be using it, or Windows may not allow it. Kyubi will try again at the next start"
            }
            Self::Old => {
                "There is other Kyubi data in AppData\\Roaming\\kyubi\\data, which this version \
                 does not use. An older version may have made it"
            }
            Self::Aside => {
                "There is other Kyubi data in AppData\\Roaming\\kyubi\\data.moving, which this \
                 version does not use. Kyubi has not deleted it"
            }
            Self::Copied => {
                "Kyubi has moved its data, but some of the old copy could not be deleted from \
                 AppData\\Roaming\\kyubi\\data.done. Kyubi will try again at the next start"
            }
        }
    }
}

/// What failed in this start, which is not tried again.
#[derive(Default)]
struct Failed {
    /// The move of OLD.
    old: bool,
    /// The copy or the deletion of ASIDE.
    aside: bool,
    /// The first reason, for the user.
    why: Option<io::Error>,
}

/// Brings `<data>` to where it belongs and says where it is. Creates nothing
/// where there is nothing to move. Waits up to `patience` for another kyubi
/// that is quitting. Blocking.
///
/// # Errors
///
/// The reason, for the user, why kyubi may not start: another one runs, or
/// there may be data that it cannot reach.
pub(crate) fn settle(
    folders: &Folders,
    disk: &dyn Disk,
    patience: Duration,
) -> Result<Settled, String> {
    let mut failed = Failed::default();
    let mut locks: Option<Locks> = None;
    let mut moved = false;
    for _step in 0..STEPS {
        let (places, aside_kept) = folders.look(disk, &failed);
        let step = next_step(places.old, places.aside, places.new);
        let moves = matches!(
            step,
            MoveStep::MoveOld | MoveStep::CopyAside | MoveStep::DeleteAside
        );
        if locks.is_none() && (moves || folders.rubbish()) {
            // What was seen before the locks were held may be gone.
            locks = Some(folders.lock(patience, &mut failed)?);
            folders.clean(disk);
            continue;
        }
        let done = match step {
            MoveStep::MoveOld => match folders.move_old(disk) {
                Err(e) if disk.in_use(&e) && folders.never_locked() => {
                    // The next start finds the lock file and goes on.
                    drop(hold_instance(&folders.old, Duration::ZERO));
                    return Err(OLDER_RUNS.to_owned());
                }
                answer => answer.map_err(|e| (&mut failed.old, e)),
            },
            MoveStep::CopyAside => folders.copy_aside(disk).map_err(|e| (&mut failed.aside, e)),
            MoveStep::DeleteAside => folders
                .delete_aside(disk)
                .map_err(|e| (&mut failed.aside, e)),
            MoveStep::UseNew { old_left } => {
                let mark = folders.new.join(COPIED);
                if places.aside == Place::Missing
                    && mark.is_file()
                    && folders.aside_gone_for_good(disk)
                {
                    // Nothing asks for it any more. One that stays does no
                    // harm: ASIDE is made only where there is no NEW, and a
                    // copy leaves the mark out.
                    let _gone = disk.remove_file(&mark);
                }
                let behind = if aside_kept {
                    Some(Behind::Aside)
                } else if there(&folders.done) {
                    Some(Behind::Copied)
                } else {
                    old_left.then_some(Behind::Old)
                };
                return Ok(Settled {
                    data: folders.new.clone(),
                    moved,
                    behind,
                    _mover: locks.map(|locks| Locks {
                        _roaming: None,
                        ..locks
                    }),
                });
            }
            MoveStep::UseOld => {
                return Ok(Settled {
                    data: folders.old.clone(),
                    moved,
                    behind: Some(Behind::InUse),
                    // The roaming one too: no other computer may move the
                    // folder before this kyubi holds it.
                    _mover: locks,
                });
            }
            MoveStep::Stop => return Err(stopped(failed.why.as_ref())),
        };
        match done {
            Ok(()) => moved = true,
            Err((step, e)) => {
                *step = true;
                let _first = failed.why.get_or_insert(e);
            }
        }
    }
    Err(stopped(failed.why.as_ref()))
}

/// Said once, where the folder cannot be moved and no kyubi has held it yet:
/// the versions before D790 take no lock, so one of them may have it open.
const OLDER_RUNS: &str = "An older version of Kyubi may still be running. Quit it, then start \
                          Kyubi again. If none is running, start Kyubi again all the same: it \
                          then uses its data where they are.";

/// Why kyubi does not start when data may be out of its reach.
fn stopped(why: Option<&io::Error>) -> String {
    let why = why.map_or_else(
        || "one of the folders could not be read".to_owned(),
        ToString::to_string,
    );
    format!(
        "Kyubi's data could not be moved from AppData\\Roaming\\kyubi to \
         AppData\\Local\\kyubi: {why}. Nothing was lost, and nothing should be deleted by hand. \
         Check that the disk has room and that both folders can be opened, then start Kyubi again."
    )
}

/// The locks of a start that moves something.
#[derive(Debug)]
struct Locks {
    /// `Local\kyubi\kyubi.lock`: no other kyubi of this computer moves.
    _local: SoleInstance,
    /// `Roaming\kyubi\kyubi.lock`: nor does one of another computer, where
    /// both have the same roaming folder on a server.
    _roaming: Option<SoleInstance>,
}

/// What the core is told of the three places.
struct Places {
    old: Place,
    aside: Place,
    new: Place,
}

impl Folders {
    /// What is in the three places, and whether ASIDE holds something that is
    /// not known to be in NEW, or could not be deleted.
    fn look(&self, disk: &dyn Disk, failed: &Failed) -> (Places, bool) {
        let old = match place(&self.old) {
            Place::Holds if failed.old => Place::Stays,
            seen => seen,
        };
        let new = place(&self.new);
        let aside = place(&self.aside);
        // Only a finished copy of ASIDE lets it be deleted, and only once the
        // disk is known to hold that copy's name: a power cut could undo the
        // rename that made NEW and keep the deletion.
        let kept = aside == Place::Holds
            && new == Place::Holds
            && (failed.aside
                || !self.new.join(COPIED).is_file()
                || !matches!(disk.flush_names(parent(&self.new)), Ok(true)));
        let aside = if kept || (failed.aside && aside != Place::Missing) {
            Place::Unusable
        } else {
            aside
        };
        (Places { old, aside, new }, kept)
    }

    /// Whether an earlier start left something to delete.
    fn rubbish(&self) -> bool {
        there(&self.done) || there(&self.partial)
    }

    /// Whether no kyubi that takes D790's lock has used OLD.
    fn never_locked(&self) -> bool {
        !there(&self.old.join(INSTANCE_LOCK))
    }

    /// Whether the disk holds that ASIDE is gone. A power cut could otherwise
    /// bring it back, and without the mark nothing would say what it is.
    fn aside_gone_for_good(&self, disk: &dyn Disk) -> bool {
        let roaming = parent(&self.old);
        !there(roaming) || matches!(disk.flush_names(roaming), Ok(true))
    }

    /// Deletes it. What cannot be deleted now is tried again at the next
    /// start.
    fn clean(&self, disk: &dyn Disk) {
        for path in [&self.done, &self.partial] {
            let _gone = disk.remove_tree(path);
        }
    }

    /// Keeps every other start that would move something away, and makes sure
    /// that no kyubi runs on either folder.
    fn lock(&self, patience: Duration, failed: &mut Failed) -> Result<Locks, String> {
        let start = Instant::now();
        let left = || patience.saturating_sub(start.elapsed());
        let local = hold_instance(parent(&self.new), patience).map_err(|e| super::not_held(&e))?;
        let roaming = parent(&self.old);
        let roaming = if roaming.is_dir() {
            match hold_instance(roaming, left()) {
                Ok(held) => Some(held),
                Err(InstanceError::Held) => {
                    return Err(
                        "Kyubi uses its data, or moves them, on another computer that has the \
                         same roaming folder. Quit it there, then start Kyubi again."
                            .to_owned(),
                    );
                }
                // A folder that takes no lock is left as it is.
                Err(InstanceError::Io(e)) => {
                    failed.old = true;
                    failed.aside = true;
                    failed.why = Some(e);
                    None
                }
            }
        } else {
            None
        };
        for data in [&self.old, &self.new] {
            while runs_on(data).map_err(|e| super::not_held(&InstanceError::Io(e)))? {
                if left().is_zero() {
                    return Err(super::not_held(&InstanceError::Held));
                }
                std::thread::park_timeout(Duration::from_millis(50));
            }
        }
        Ok(Locks {
            _local: local,
            _roaming: roaming,
        })
    }

    /// [`MoveStep::MoveOld`].
    fn move_old(&self, disk: &dyn Disk) -> io::Result<()> {
        self.remove_bare_new(disk)?;
        match disk.rename(&self.old, &self.new) {
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                disk.rename(&self.old, &self.aside)?;
                // A power cut that undoes this gives OLD back, whole.
                let _held = disk.flush_names(parent(&self.old));
                Ok(())
            }
            answer => answer,
        }
    }

    /// [`MoveStep::CopyAside`].
    fn copy_aside(&self, disk: &dyn Disk) -> io::Result<()> {
        copy_tree(disk, &self.aside, &self.partial)?;
        // One of an earlier move says nothing of this copy.
        let _none = disk.remove_file(&self.partial.join(COPIED));
        disk.mark(&self.partial.join(COPIED))?;
        disk.flush_names(&self.partial)?;
        self.remove_bare_new(disk)?;
        disk.rename(&self.partial, &self.new)
    }

    /// [`MoveStep::DeleteAside`]. What is left of a deletion that stops is
    /// rubbish by its name.
    fn delete_aside(&self, disk: &dyn Disk) -> io::Result<()> {
        disk.rename(&self.aside, &self.done)?;
        let _next_start = disk.remove_tree(&self.done);
        Ok(())
    }

    /// Removes NEW, which is missing or bare: never with a call that would
    /// remove what is in it.
    fn remove_bare_new(&self, disk: &dyn Disk) -> io::Result<()> {
        let gone = |answer: io::Result<()>| match answer {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            answer => answer,
        };
        gone(disk.remove_file(&self.new.join(INSTANCE_LOCK)))?;
        gone(disk.remove_dir(&self.new))
    }
}

/// Whether anything is at `path`.
fn there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// The folder `path` is in.
fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// What is at `path`: [`Place::Unusable`] unless it can be told for certain.
fn place(path: &Path) -> Place {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && absent(path) => return Place::Missing,
        Err(_) => return Place::Unusable,
        Ok(_) => {}
    }
    // Fails for a file, and for a link to a folder that is not there.
    let Ok(entries) = std::fs::read_dir(path) else {
        return Place::Unusable;
    };
    for entry in entries {
        match entry {
            Ok(entry) if entry.file_name() == OsStr::new(INSTANCE_LOCK) => {}
            Ok(_) => return Place::Holds,
            Err(_) => return Place::Unusable,
        }
    }
    Place::Bare
}

/// Whether the folder that `path` would be in, or the one above where that is
/// missing, can be listed and has no such entry. "Not found" alone does not
/// say it: Windows answers a server or a drive that is away with the same.
fn absent(path: &Path) -> bool {
    let without = |path: &Path| -> io::Result<bool> {
        for entry in std::fs::read_dir(parent(path))? {
            if path.file_name() == Some(&entry?.file_name()) {
                return Ok(false);
            }
        }
        Ok(true)
    };
    match without(path) {
        Ok(answer) => answer,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            without(parent(path)).is_ok_and(|answer| answer)
        }
        Err(_) => false,
    }
}

/// Copies the folder `from` to `to`, which is not there, and reads every file
/// back. What a link leads to is copied, not the link.
fn copy_tree(disk: &dyn Disk, from: &Path, to: &Path) -> io::Result<()> {
    disk.create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let name = entry?.file_name();
        let (from, to) = (from.join(&name), to.join(&name));
        if std::fs::metadata(&from)?.is_dir() {
            copy_tree(disk, &from, &to)?;
        } else {
            disk.copy_file(&from, &to)?;
            if !same(&from, &to)? {
                return Err(io::Error::other("a copied file is not like the original"));
            }
        }
    }
    let _held = disk.flush_names(to)?;
    Ok(())
}

/// Whether two files hold the same bytes.
fn same(a: &Path, b: &Path) -> io::Result<bool> {
    const CHUNK: u64 = 256 * 1024;
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut from_a, mut from_b) = (Vec::new(), Vec::new());
    loop {
        from_a.clear();
        from_b.clear();
        a.by_ref().take(CHUNK).read_to_end(&mut from_a)?;
        b.by_ref().take(CHUNK).read_to_end(&mut from_b)?;
        if from_a != from_b {
            return Ok(false);
        }
        if from_a.is_empty() {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests;
