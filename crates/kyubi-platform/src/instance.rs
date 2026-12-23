// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One kyubi per data directory (D790;
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#one-kyubi-per-data-directory)).
//!
//! A running kyubi holds the operating system's lock on
//! `<data>/kyubi.lock`. The system lets go of it when the process ends,
//! however it ends, so a crash leaves nothing behind to clean up. The file
//! stays empty and is never deleted: a second kyubi that made it anew would
//! hold the lock of another file.

use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// The file in `<data>` whose lock the running kyubi holds.
pub const INSTANCE_LOCK: &str = "kyubi.lock";

/// How long a start waits between two attempts.
const AGAIN: Duration = Duration::from_millis(50);

/// This process is the one kyubi of a data directory, until it is dropped.
#[derive(Debug)]
#[must_use = "the lock is let go of when this is dropped"]
pub struct SoleInstance {
    _locked: File,
}

/// Why this process is not the one kyubi of a data directory.
#[derive(Debug)]
pub enum InstanceError {
    /// Another process is.
    Held,
    /// The lock file could not be opened or locked, so nothing is known.
    Io(io::Error),
}

/// Makes this process the one kyubi of `data`, which it creates where it is
/// missing. Waits up to `patience` for another process to let go: a kyubi
/// that is quitting, or a [`runs_on`] that is looking. Blocking.
///
/// # Errors
///
/// [`InstanceError::Held`] where another process still holds the lock then,
/// and [`InstanceError::Io`] where the lock file cannot be opened or locked.
pub fn hold_instance(data: &Path, patience: Duration) -> Result<SoleInstance, InstanceError> {
    std::fs::create_dir_all(data).map_err(InstanceError::Io)?;
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(data.join(INSTANCE_LOCK))
        .map_err(InstanceError::Io)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(SoleInstance { _locked: file }),
            Err(TryLockError::WouldBlock) if start.elapsed() < patience => {
                std::thread::park_timeout(AGAIN);
            }
            Err(TryLockError::WouldBlock) => return Err(InstanceError::Held),
            Err(TryLockError::Error(e)) => return Err(InstanceError::Io(e)),
        }
    }
}

/// Whether a kyubi runs on `data`, found by trying its lock and letting go
/// of it at once. Creates nothing: without a lock file none runs there.
///
/// # Errors
///
/// When the lock file is there and cannot be opened or locked.
pub fn runs_on(data: &Path) -> io::Result<bool> {
    let file = match File::options().write(true).open(data.join(INSTANCE_LOCK)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match file.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}
