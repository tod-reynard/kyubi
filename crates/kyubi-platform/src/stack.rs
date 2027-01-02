// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a thread is in the program, asked from another thread while the
//! first is stuck (D1160;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#reports-of-freezes-and-crashes)).
//!
//! - [`watch_this_thread`]: lets the calling thread be looked at;
//! - [`Watched::calls`]: the addresses of the calls it is in, innermost first;
//! - [`calls_here`]: the same of the calling thread, for a panic;
//! - [`place`]: the program file an address is in, and how far into it;
//! - [`names`]: the functions at an address, where the build's symbols are
//!   there. It may read a file of many megabytes, and takes its time.
//!
//! What is handed out names code and nothing else: addresses, functions, lines,
//! and files without the folder they are in, which may hold the user's name.
//! On Windows the stack itself is copied for a moment, and may hold texts and
//! keys; the copy never leaves `stack/windows.rs` and is wiped there.

use std::ffi::c_void;
use std::io;
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// The most calls that are told of one stack.
pub const MOST_CALLS: usize = 512;

/// A thread that [`watch_this_thread`] was called on.
#[derive(Debug)]
pub struct Watched {
    #[cfg(unix)]
    thread: unix::Thread,
    #[cfg(windows)]
    thread: windows::Thread,
}

/// A part of the program's memory as a file and a distance, which means the
/// same in every run of one build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The program's or library's file name, without its folder.
    pub module: String,
    /// How far into it, in bytes.
    pub offset: usize,
}

/// One function that an address is in. There are several where the compiler
/// put one into another, innermost first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The function with its modules.
    pub function: String,
    /// The source file's name, without its folder.
    pub file: Option<String>,
    /// The line in it.
    pub line: Option<u32>,
}

/// Lets the calling thread be looked at from others with [`Watched::calls`].
///
/// On Unix this installs a handler for `SIGURG`, which the system otherwise
/// ignores and nothing in kyubi uses.
///
/// # Errors
///
/// When the system refuses a handle of the thread or the handler.
pub fn watch_this_thread() -> io::Result<Watched> {
    #[cfg(unix)]
    {
        unix::Thread::this().map(|thread| Watched { thread })
    }
    #[cfg(windows)]
    {
        windows::Thread::this().map(|thread| Watched { thread })
    }
}

impl Watched {
    /// The addresses of the calls the thread is in, innermost first and at most
    /// [`MOST_CALLS`]. The first is where it is; each other is where the call
    /// before it returns to. The thread is held up for well under a millisecond,
    /// or on Unix for as long as it takes to walk its stack.
    ///
    /// # Errors
    ///
    /// When the thread is over, when it gives no answer (on Unix, while it is
    /// inside the system and cannot be interrupted), or when it is asked of
    /// itself.
    pub fn calls(&self) -> io::Result<Vec<usize>> {
        self.thread.calls()
    }
}

/// The addresses of the calls the calling thread is in, innermost first and at
/// most [`MOST_CALLS`].
#[must_use]
#[expect(unsafe_code, reason = "a walk without `backtrace`'s lock (D35, D1160)")]
pub fn calls_here() -> Vec<usize> {
    let mut calls = Vec::new();
    // Without the lock, which another thread may hold for seconds while it
    // reads names, and which panics for good once a thread panicked with it.
    //
    // SAFETY: the lock guards what the parts of `backtrace` share. Of this
    // part that is nothing on the systems kyubi is built for: on Unix it is the
    // C library's unwinder, on 64-bit Windows `RtlVirtualUnwind`, both on the
    // thread's own stack.
    unsafe {
        backtrace::trace_unsynchronized(|frame| {
            calls.push(frame.ip().addr());
            calls.len() < MOST_CALLS
        });
    }
    calls
}

/// The program file that `address` is in, or nothing if it is in none.
#[must_use]
pub fn place(address: usize) -> Option<Place> {
    #[cfg(unix)]
    {
        unix::place(address)
    }
    #[cfg(windows)]
    {
        windows::place(address)
    }
}

/// The functions that the call returning to `address` is in, innermost first;
/// empty where the build's symbols are not there, and on Windows for a call in
/// any file but the program's own.
#[must_use]
pub fn names(address: usize) -> Vec<Named> {
    #[cfg(windows)]
    if !windows::names_are_ready() {
        return Vec::new();
    }
    // What reads the symbols may panic on damaged ones. The thread that asks
    // goes on without the names.
    std::panic::catch_unwind(|| resolved(address)).unwrap_or_default()
}

fn resolved(address: usize) -> Vec<Named> {
    let mut names = Vec::new();
    backtrace::resolve(
        std::ptr::without_provenance_mut::<c_void>(address),
        |symbol| {
            if let Some(name) = symbol.name() {
                names.push(Named {
                    // Without the hash at the end.
                    function: format!("{name:#}"),
                    file: symbol.filename().and_then(file_name),
                    line: symbol.lineno(),
                });
            }
        },
    );
    names
}

/// The last part of a path.
fn file_name(path: &Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}
