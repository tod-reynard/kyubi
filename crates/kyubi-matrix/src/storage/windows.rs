// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows' saved layouts, `<data>/session/windows.enc`, sealed under
//! the installation's state key (D32, D110;
//! [ui-and-keyboard.md, Persistence](../../../docs/ui-and-keyboard.md#persistence)).
//! The file names `acct-id`s, room IDs and thread roots, so it is sealed
//! like the account registry; this module reads and writes its bytes, sets
//! a rejected copy aside and deletes the copies. What the bytes say, and
//! what a load keeps of them, is `kyubi-ui`'s file form and the core's
//! loader.
//!
//! The decisions around the I/O are plain functions over plain data, with
//! no I/O of their own (D15, D18), so that they can move into the verified
//! core (TODO.md, "Saved window layouts"): what a read's outcome asks for
//! ([`read_plan`]), which number a set-aside copy takes and which copies go
//! ([`aside_plan`]), and what the one writer does with each queued
//! operation ([`writer_step`], [`writer_after`]).

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::sealed::{Purpose, SealError, read_sealed, write_sealed};

/// The file, relative to `<data>`.
pub const WINDOWS_FILE: &str = "session/windows.enc";

/// How many set-aside copies are kept; the oldest goes first.
pub const REJECTED_KEPT: u32 = 3;

/// The prefix of a set-aside copy's name, before its number.
const REJECTED_PREFIX: &str = "windows.enc.rejected-";

/// What reading the file gave, without its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOutcome {
    /// There is no file.
    Missing,
    /// It was read and opened.
    Opened,
    /// It was read and does not open under the key: another key, another
    /// installation's file, a damaged or truncated file.
    Unreadable,
    /// It could not be read: an I/O error, which may pass.
    Io,
}

impl ReadOutcome {
    /// The outcome of `read`.
    #[must_use]
    pub fn of<T>(read: &Result<Option<T>, SealError>) -> Self {
        match read {
            Ok(None) => Self::Missing,
            Ok(Some(_)) => Self::Opened,
            Err(SealError::Unreadable) => Self::Unreadable,
            Err(SealError::Io(..) | SealError::Random) => Self::Io,
        }
    }
}

/// What a start does about the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadPlan {
    /// Nothing to restore; saving starts.
    Nothing,
    /// Restore what was read; saving starts once it is restored.
    Restore,
    /// Set the file aside before any save, so the only copy is kept; then
    /// saving starts with nothing restored.
    SetAside,
    /// No restore and no saving in this run: the accounts are not known
    /// (the registry was not listed, or was set aside unreadable), or the
    /// file could not be read, which may pass. A save would overwrite a
    /// file that may be good.
    Off,
}

/// What a start does about the file, from whether the registry was listed
/// as it is on disk and what reading the file gave.
#[must_use]
pub fn read_plan(registry_listed: bool, read: ReadOutcome) -> ReadPlan {
    if !registry_listed {
        return ReadPlan::Off;
    }
    match read {
        ReadOutcome::Missing => ReadPlan::Nothing,
        ReadOutcome::Opened => ReadPlan::Restore,
        ReadOutcome::Unreadable => ReadPlan::SetAside,
        ReadOutcome::Io => ReadPlan::Off,
    }
}

/// Where a set-aside copy goes, and which copies are deleted after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsidePlan {
    /// The new copy's number.
    pub next: u32,
    /// The numbers of the copies to delete, oldest first.
    pub delete: Vec<u32>,
}

/// The number of the next copy, one more than the highest of `existing`,
/// and the copies to delete so that `kept` remain with it, lowest number
/// first. `None` when no number is left: the file is then not set aside,
/// and no copy is overwritten.
#[must_use]
pub fn aside_plan(existing: &[u32], kept: u32) -> Option<AsidePlan> {
    let next = match existing.iter().max() {
        None => 1,
        Some(n) => n.checked_add(1)?,
    };
    let mut numbers = existing.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    let keep_old = usize::try_from(kept.saturating_sub(1)).unwrap_or(usize::MAX);
    let surplus = numbers.len().saturating_sub(keep_old);
    numbers.truncate(surplus);
    Some(AsidePlan {
        next,
        delete: numbers,
    })
}

/// Reads and opens the file. `Ok(None)` when there is none.
///
/// # Errors
///
/// When it cannot be read, or does not open under `key` (a lost key, a
/// damaged file, another installation's file).
pub fn read(data: &Path, key: &[u8; 32]) -> Result<Option<Zeroizing<Vec<u8>>>, SealError> {
    read_sealed(&data.join(WINDOWS_FILE), key, Purpose::WindowLayouts)
}

/// Seals `plaintext` and writes it atomically, creating `session/`.
///
/// # Errors
///
/// When there is no randomness for the nonce or the file cannot be written;
/// the file that was there stays.
pub fn write(data: &Path, key: &[u8; 32], plaintext: &[u8]) -> Result<(), SealError> {
    write_sealed(
        &data.join(WINDOWS_FILE),
        key,
        Purpose::WindowLayouts,
        plaintext,
    )
}

/// Renames the file to `windows.enc.rejected-<n>` beside it, as
/// [`aside_plan`] numbers it, and deletes the oldest copies beyond
/// [`REJECTED_KEPT`]. Answers the copy's path, or `None` when there was no
/// file to set aside. The copy stays sealed.
///
/// # Errors
///
/// When the directory cannot be listed, no number is left, or the rename
/// fails; a copy that cannot be deleted is left.
pub fn set_aside(data: &Path) -> std::io::Result<Option<PathBuf>> {
    let file = data.join(WINDOWS_FILE);
    let Some(dir) = file.parent() else {
        return Ok(None);
    };
    if !file.exists() {
        return Ok(None);
    }
    let numbers = rejected_numbers(dir)?;
    let plan = aside_plan(&numbers, REJECTED_KEPT)
        .ok_or_else(|| std::io::Error::other("no number is left for a set-aside copy"))?;
    let aside = dir.join(format!("{REJECTED_PREFIX}{}", plan.next));
    std::fs::rename(&file, &aside)?;
    for old in plan.delete {
        let _removed = std::fs::remove_file(dir.join(format!("{REJECTED_PREFIX}{old}")));
    }
    Ok(Some(aside))
}

/// Deletes every set-aside copy: when an account is removed or forgotten,
/// so that no copy keeps its `acct-id` and room IDs. Answers how many were
/// deleted.
///
/// # Errors
///
/// When the directory cannot be listed or a copy cannot be deleted; the
/// others are still deleted.
pub fn clear_rejected(data: &Path) -> std::io::Result<usize> {
    let file = data.join(WINDOWS_FILE);
    let Some(dir) = file.parent() else {
        return Ok(0);
    };
    if !dir.exists() {
        return Ok(0);
    }
    let mut deleted = 0;
    let mut failed = None;
    for n in rejected_numbers(dir)? {
        match std::fs::remove_file(dir.join(format!("{REJECTED_PREFIX}{n}"))) {
            Ok(()) => deleted += 1,
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(deleted),
    }
}

/// The numbers of the set-aside copies in `dir`.
fn rejected_numbers(dir: &Path) -> std::io::Result<Vec<u32>> {
    let mut numbers = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(n) = name
            .to_str()
            .and_then(|n| n.strip_prefix(REJECTED_PREFIX))
            .and_then(|n| n.parse::<u32>().ok())
        {
            numbers.push(n);
        }
    }
    Ok(numbers)
}

/// An operation queued for the one writer of the file, by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    /// Write a layout.
    Write,
    /// Set the file aside.
    SetAside,
    /// Delete the set-aside copies.
    ClearRejected,
}

/// The writer's state between operations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriterState {
    /// A set-aside failed: the file it was to move is still there, and no
    /// write may overwrite it until a later set-aside moves it.
    pub blocked: bool,
}

/// What the writer does with one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpAction {
    /// Carry it out.
    Perform,
    /// A write that a later write in the queue replaces: it is not carried
    /// out, and is answered with the later one's outcome.
    Superseded,
    /// A write refused because a set-aside failed before it.
    Refused,
}

/// Whether the write at `at` of the queue `ops` is replaced by a later
/// write that no set-aside separates from it: only the latest layout is
/// written, and an older one never lands after a newer. Any other entry,
/// or none, is not replaced.
#[must_use]
pub fn superseded(ops: &[OpKind], at: usize) -> bool {
    ops.get(at) == Some(&OpKind::Write)
        && ops
            .get(at.saturating_add(1)..)
            .unwrap_or_default()
            .iter()
            .take_while(|op| **op != OpKind::SetAside)
            .any(|op| *op == OpKind::Write)
}

/// What the writer does with `op`, in `state`, given whether a later write
/// replaces it ([`superseded`]).
#[must_use]
pub fn writer_step(state: WriterState, op: OpKind, replaced: bool) -> OpAction {
    match op {
        OpKind::Write if state.blocked => OpAction::Refused,
        OpKind::Write if replaced => OpAction::Superseded,
        OpKind::Write | OpKind::SetAside | OpKind::ClearRejected => OpAction::Perform,
    }
}

/// The writer's state after `op` was carried out with outcome `ok`: a
/// failed set-aside blocks the writes after it, a set-aside that moved the
/// file, or found none, lifts that.
#[must_use]
pub fn writer_after(state: WriterState, op: OpKind, ok: bool) -> WriterState {
    match op {
        OpKind::SetAside => WriterState { blocked: !ok },
        OpKind::Write | OpKind::ClearRejected => state,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AsidePlan, OpAction, OpKind, REJECTED_KEPT, ReadOutcome, ReadPlan, WINDOWS_FILE,
        WriterState, aside_plan, clear_rejected, read, read_plan, set_aside, superseded, write,
        writer_after, writer_step,
    };
    use crate::storage::sealed::SealError;

    const KEY: [u8; 32] = [3; 32];

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kyubi-windows-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_written_file_reads_back_and_is_sealed() {
        let data = temp("roundtrip");
        assert!(read(&data, &KEY).unwrap().is_none());
        write(&data, &KEY, b"{\"version\":1}").unwrap();
        let bytes = std::fs::read(data.join(WINDOWS_FILE)).unwrap();
        assert!(bytes.starts_with(b"KYS1"));
        assert!(!bytes.windows(7).any(|w| w == b"version"));
        assert_eq!(
            read(&data, &KEY).unwrap().unwrap().as_slice(),
            b"{\"version\":1}"
        );
        let _refused = read(&data, &[4; 32]).expect_err("another key does not open it");
        let _removed = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn set_aside_numbers_copies_and_keeps_the_newest_three() {
        let data = temp("aside");
        assert!(set_aside(&data).unwrap().is_none());
        for _ in 0..5 {
            write(&data, &KEY, b"x").unwrap();
            assert!(set_aside(&data).unwrap().is_some());
            assert!(!data.join(WINDOWS_FILE).exists());
        }
        let dir = data.join("session");
        let mut kept: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        kept.sort();
        assert_eq!(kept.len(), REJECTED_KEPT as usize);
        assert_eq!(
            kept,
            [
                "windows.enc.rejected-3",
                "windows.enc.rejected-4",
                "windows.enc.rejected-5"
            ]
        );
        let _removed = std::fs::remove_dir_all(&data);
    }

    /// Removing an account deletes every set-aside copy, and leaves the
    /// file itself, which the next save rewrites.
    #[test]
    fn clearing_deletes_every_set_aside_copy() {
        let data = temp("clear");
        assert_eq!(clear_rejected(&data).unwrap(), 0);
        for _ in 0..2 {
            write(&data, &KEY, b"x").unwrap();
            assert!(set_aside(&data).unwrap().is_some());
        }
        write(&data, &KEY, b"y").unwrap();
        assert_eq!(clear_rejected(&data).unwrap(), 2);
        let left: Vec<String> = std::fs::read_dir(data.join("session"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["windows.enc"]);
        let _removed = std::fs::remove_dir_all(&data);
    }

    /// A copy takes one more than the highest number, the oldest go so
    /// that three remain with it, and no number past the last is made up.
    #[test]
    fn a_copy_is_numbered_after_the_highest() {
        assert_eq!(
            aside_plan(&[], REJECTED_KEPT),
            Some(AsidePlan {
                next: 1,
                delete: Vec::new()
            })
        );
        assert_eq!(
            aside_plan(&[4, 2, 7, 3], REJECTED_KEPT),
            Some(AsidePlan {
                next: 8,
                delete: vec![2, 3]
            })
        );
        assert_eq!(
            aside_plan(&[1, 2], REJECTED_KEPT),
            Some(AsidePlan {
                next: 3,
                delete: Vec::new()
            })
        );
        assert_eq!(aside_plan(&[u32::MAX], REJECTED_KEPT), None);
    }

    /// A file that does not open is set aside; one that could not be read
    /// turns restoring and saving off, as does a registry not listed.
    #[test]
    fn a_transient_read_error_is_not_set_aside() {
        let unreadable: Result<Option<()>, SealError> = Err(SealError::Unreadable);
        let io: Result<Option<()>, SealError> =
            Err(SealError::Io("read", std::io::Error::other("busy")));
        assert_eq!(ReadOutcome::of(&unreadable), ReadOutcome::Unreadable);
        assert_eq!(ReadOutcome::of(&io), ReadOutcome::Io);
        assert_eq!(ReadOutcome::of::<()>(&Ok(None)), ReadOutcome::Missing);
        assert_eq!(ReadOutcome::of(&Ok(Some(()))), ReadOutcome::Opened);
        assert_eq!(read_plan(true, ReadOutcome::Missing), ReadPlan::Nothing);
        assert_eq!(read_plan(true, ReadOutcome::Opened), ReadPlan::Restore);
        assert_eq!(read_plan(true, ReadOutcome::Unreadable), ReadPlan::SetAside);
        assert_eq!(read_plan(true, ReadOutcome::Io), ReadPlan::Off);
        for outcome in [
            ReadOutcome::Missing,
            ReadOutcome::Opened,
            ReadOutcome::Unreadable,
            ReadOutcome::Io,
        ] {
            assert_eq!(read_plan(false, outcome), ReadPlan::Off);
        }
    }

    /// Only the latest of consecutive writes is carried out; a set-aside
    /// keeps its place between writes; a failed one refuses every write
    /// until one succeeds.
    #[test]
    fn the_writer_writes_the_latest_in_order() {
        use OpKind::{ClearRejected, SetAside, Write};
        let ops = [Write, ClearRejected, Write, SetAside, Write];
        let replaced: Vec<bool> = (0..=ops.len()).map(|i| superseded(&ops, i)).collect();
        assert_eq!(replaced, [true, false, false, false, false, false]);

        let open = WriterState::default();
        assert_eq!(writer_step(open, Write, true), OpAction::Superseded);
        assert_eq!(writer_step(open, Write, false), OpAction::Perform);
        assert_eq!(writer_step(open, SetAside, false), OpAction::Perform);
        let blocked = writer_after(open, SetAside, false);
        assert!(blocked.blocked);
        assert_eq!(writer_step(blocked, Write, false), OpAction::Refused);
        assert_eq!(writer_step(blocked, Write, true), OpAction::Refused);
        assert_eq!(
            writer_step(blocked, ClearRejected, false),
            OpAction::Perform
        );
        assert_eq!(writer_after(blocked, Write, true), blocked);
        assert_eq!(writer_after(blocked, SetAside, true), open);
    }
}
