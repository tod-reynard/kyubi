// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a second start gives to the kyubi that runs
//! ([D711](../../../docs/architecture.md#decision-records)).
//!
//! It is a few bytes, and an answer of one byte that says they were taken.
//! On Unix they go through a socket in a folder that only the user can enter,
//! and each end reads from the kernel who the other is. On Windows they go
//! through a named pipe whose access list has the user alone, which refuses
//! other computers, and the start that writes checks first that the pipe is
//! the user's own.
//!
//! One connection is served at a time, for [`PATIENCE`] at most, and no more
//! is read of it than the caller allows. What the bytes say is not looked at
//! here.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[cfg(unix)]
use crate::unix as system;
#[cfg(windows)]
use crate::windows as system;

/// How long one connection may take, from its beginning to its end.
pub const PATIENCE: Duration = Duration::from_secs(2);

/// How long the taking end waits after a connection that failed, so that an
/// error that repeats keeps no processor busy.
pub(crate) const AFTER_ERROR: Duration = Duration::from_millis(50);

/// The byte that says the running kyubi took what it was given.
pub(crate) const TAKEN: u8 = b'+';

/// Where the running kyubi of a data directory is met. Both ends build it in
/// the same way.
#[derive(Clone, Debug)]
pub struct MeetingPlace {
    /// The folders a socket may stand in, the best first. One that others can
    /// enter, or whose path is too long for a socket, is passed over. Windows
    /// has no use for them.
    pub folders: Vec<PathBuf>,
    /// What tells this kyubi's place from any other's: letters and digits.
    pub name: String,
}

/// The running kyubi takes what it is given until this is dropped.
#[derive(Debug)]
#[must_use = "nothing is taken any more once this is dropped"]
pub struct Taking {
    _end: system::TakingEnd,
}

/// Takes what other starts give, each at most `most` bytes, on a thread of
/// its own. `take` gets the bytes and says whether they were taken, which the
/// other start is told.
///
/// Only the one kyubi of a data directory may call this
/// ([`hold_instance`](crate::hold_instance)): it removes the socket that one
/// before it left behind.
///
/// # Errors
///
/// When no folder will do, when the name is taken, or when the thread cannot
/// be started.
pub fn take_handed(
    place: &MeetingPlace,
    most: usize,
    take: impl FnMut(&[u8]) -> bool + Send + 'static,
) -> io::Result<Taking> {
    system::take_handed(place, most, take).map(|end| Taking { _end: end })
}

/// Gives `bytes` to the kyubi that runs, once, and returns when it has taken
/// them. Blocks for [`PATIENCE`] or a little longer at most.
///
/// # Errors
///
/// When none is met there, when what is there is not the same user's, and when
/// it did not take them.
pub fn hand_over(place: &MeetingPlace, bytes: &[u8]) -> io::Result<()> {
    system::hand_over(place, bytes)
}

/// Lets the process `id` bring its window to the front, which Windows allows
/// only a program that the user has just used. This one was: they clicked a
/// link. Other systems have a mark for it that a process inherits.
pub fn let_come_forward(id: u32) {
    system::let_come_forward(id);
}

/// What a start is told whose bytes were read and not taken, or not answered.
pub(crate) fn not_taken() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "it was not taken")
}
