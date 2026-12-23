// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Starting kyubi again, for a lock and for a move of the keys (D634, D636).
//!
//! The kyubi that ends starts the next one before it does, with the same
//! arguments and `--start-again <why>`. The next one's standard input is a
//! pipe that only the ending process holds the other end of, and it waits for
//! that pipe to close before it reads or opens anything: the system closes it
//! when the process is gone, however it went. So the two never have the
//! accounts open at once, on any system, and nobody guesses at process
//! numbers. The end is kept open until then in a leaked handle.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use kyubi_ui::at_rest::Again;

/// The option that says why kyubi started again.
pub(crate) const FLAG: &str = "--start-again";

/// Every reason with its name on the command line.
const REASONS: [(Again, &str); 6] = [
    (Again::Set, "set-passphrase"),
    (Again::Change, "change-passphrase"),
    (Again::UseKeyring, "use-keyring"),
    (Again::Locked, "locked"),
    (Again::LockedItself, "locked-itself"),
    (Again::StartedOver, "started-over"),
];

/// The reason called `name`.
pub(crate) fn reason(name: &OsStr) -> Option<Again> {
    REASONS
        .iter()
        .find(|(_, known)| name == *known)
        .map(|(again, _)| *again)
}

/// The arguments of the next kyubi: this one's without an earlier reason.
fn arguments(own: impl Iterator<Item = OsString>, again: Again) -> Vec<OsString> {
    let mut own = own;
    let mut next = Vec::new();
    while let Some(arg) = own.next() {
        if arg == FLAG {
            let _earlier = own.next();
        } else {
            next.push(arg);
        }
    }
    let name = REASONS
        .iter()
        .find(|(known, _)| *known == again)
        .map_or("locked", |(_, name)| name);
    next.extend([FLAG.into(), name.into()]);
    next
}

/// The program to start: this one's file, or the one that took its place in
/// an update meanwhile. Linux marks a file that was replaced or deleted by
/// adding to its name; with none in its place, the running one still starts.
fn program(running: PathBuf) -> PathBuf {
    if !cfg!(target_os = "linux") || running.exists() {
        return running;
    }
    let named = running.to_string_lossy();
    match named.strip_suffix(" (deleted)").map(PathBuf::from) {
        Some(newer) if newer.exists() => newer,
        _ => PathBuf::from("/proc/self/exe"),
    }
}

/// Starts the next kyubi, which waits until this process has ended.
///
/// # Errors
///
/// When the system starts no process; nothing changed then.
pub(crate) fn start(again: Again) -> io::Result<()> {
    let mut next = Command::new(program(std::env::current_exe()?))
        .args(arguments(std::env::args_os().skip(1), again))
        .stdin(Stdio::piped())
        .spawn()?;
    // Held until this process is gone, and nothing is ever written to it.
    if let Some(end) = next.stdin.take() {
        let _held: &'static mut _ = Box::leak(Box::new(end));
    }
    Ok(())
}

/// Waits until the kyubi that started this one has ended.
///
/// # Errors
///
/// When standard input cannot be read: then nobody knows whether it has.
pub(crate) fn wait() -> io::Result<()> {
    io::copy(&mut io::stdin().lock(), &mut io::sink()).map(|_nothing| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An update replaces the file while kyubi runs.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_updated_program_is_the_new_one() {
        let running = std::env::current_exe().expect("this test's file");
        assert_eq!(program(running.clone()), running);
        let mut marked = running.clone().into_os_string();
        marked.push(" (deleted)");
        assert_eq!(program(marked.into()), running);
        let gone = PathBuf::from("/nowhere/kyubi (deleted)");
        assert_eq!(program(gone), PathBuf::from("/proc/self/exe"));
    }

    #[test]
    fn the_arguments_stay_and_the_reason_is_the_last_one() {
        for (again, name) in REASONS {
            assert_eq!(reason(name.as_ref()), Some(again));
        }
        assert_eq!(reason("other".as_ref()), None);
        let own = ["--data-root", "a", FLAG, "locked", "--profile", "work"];
        assert_eq!(
            arguments(own.iter().map(OsString::from), Again::Change),
            [
                "--data-root",
                "a",
                "--profile",
                "work",
                FLAG,
                "change-passphrase"
            ]
        );
    }
}
