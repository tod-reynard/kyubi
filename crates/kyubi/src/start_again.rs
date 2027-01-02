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

use kyubi_core::outside_link::OPEN_LINK;
use kyubi_ui::at_rest::Again;

use crate::links::GIVEN;

/// The option that says why kyubi started again.
pub(crate) const FLAG: &str = "--start-again";

/// The option of a start at the list of profiles (D1340).
pub(crate) const CHOOSE_PROFILE: &str = "--choose-profile";

/// The option that names the profile to start with (D241).
pub(crate) const PROFILE: &str = "--profile";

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

/// The arguments of the next kyubi: this one's without an earlier reason, and
/// without the link it was started with, which was answered already (D711).
/// `choose` says that the next one begins at the list of profiles, whatever
/// this one was told: nobody has chosen a profile since it was asked to show
/// the list (D1340).
fn arguments(own: impl Iterator<Item = OsString>, again: Again, choose: bool) -> Vec<OsString> {
    let mut own = own;
    let mut next = Vec::new();
    while let Some(arg) = own.next() {
        if arg == FLAG || arg == OPEN_LINK || (choose && arg == PROFILE) {
            let _its_value = own.next();
        } else if arg != GIVEN && arg != CHOOSE_PROFILE {
            next.push(arg);
        }
    }
    let name = REASONS
        .iter()
        .find(|(known, _)| *known == again)
        .map_or("locked", |(_, name)| name);
    if choose {
        next.push(CHOOSE_PROFILE.into());
    }
    next.extend([FLAG.into(), name.into()]);
    next
}

/// The program to start: this one's file, or the one that took its place in
/// an update meanwhile. Linux marks a file that was replaced or deleted by
/// adding to its name; with none in its place, the running one still starts.
pub(crate) fn program(running: PathBuf) -> PathBuf {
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
pub(crate) fn start(again: Again, choose: bool) -> io::Result<()> {
    let mut next = Command::new(program(std::env::current_exe()?));
    next.args(arguments(std::env::args_os().skip(1), again, choose));
    hand_over(next)
}

/// Starts `next` with the pipe that says when this process is gone.
fn hand_over(mut next: Command) -> io::Result<()> {
    let started = {
        // It would hold the ends of pipes made for another program (B863).
        let _alone = kyubi_platform::starting();
        next.stdin(Stdio::piped()).spawn()
    };
    let mut next = started?;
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

    /// Which of the two processes a test program is that
    /// [`the_next_one_waits_for_the_end`] started, and their folder.
    const ROLE: &str = "KYUBI_TEST_START_AGAIN";

    /// This test program again, as the process `role`.
    fn as_process(role: &str, folder: &std::path::Path) -> Command {
        let mut next = Command::new(std::env::current_exe().expect("this test's file"));
        next.args(["--exact", "start_again::tests::one_of_two_processes"])
            .env(ROLE, format!("{role} {}", folder.display()))
            .stdout(Stdio::null());
        next
    }

    /// Not a test by itself: what each of the two processes does.
    #[test]
    fn one_of_two_processes() {
        let Ok(role) = std::env::var(ROLE) else {
            return;
        };
        let (role, folder) = role.split_once(' ').expect("a role and a folder");
        let folder = PathBuf::from(folder);
        if role == "first" {
            hand_over(as_process("second", &folder)).expect("started");
            // The last thing it does, long after the next one runs.
            std::thread::park_timeout(std::time::Duration::from_secs(1));
            std::fs::write(folder.join("first"), b"").expect("written");
            // As a crash or a kill would end it, with nothing closed.
            std::process::abort();
        }
        wait().expect("told");
        let told = if folder.join("first").exists() {
            "after"
        } else {
            "before"
        };
        std::fs::write(folder.join("part"), told).expect("written");
        std::fs::rename(folder.join("part"), folder.join("second")).expect("renamed");
    }

    /// D634, D636 with two real processes: the next one goes on only when
    /// the one that started it is gone, however it ended.
    #[test]
    fn the_next_one_waits_for_the_end() {
        let name = format!("kyubi-start-again-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).expect("a folder");
        let ended = as_process("first", &folder)
            .stderr(Stdio::null())
            .status()
            .expect("it ran");
        assert!(!ended.success(), "it aborted");
        let begun = std::time::Instant::now();
        let told = loop {
            if let Ok(told) = std::fs::read_to_string(folder.join("second")) {
                break told;
            }
            assert!(begun.elapsed().as_secs() < 20, "the next one never went on");
            std::thread::park_timeout(std::time::Duration::from_millis(20));
        };
        let _removed = std::fs::remove_dir_all(&folder);
        assert_eq!(told, "after");
    }

    #[test]
    fn the_arguments_stay_and_the_reason_is_the_last_one() {
        for (again, name) in REASONS {
            assert_eq!(reason(name.as_ref()), Some(again));
        }
        assert_eq!(reason("other".as_ref()), None);
        let own = ["--data-root", "a", FLAG, "locked", "--profile", "work"];
        assert_eq!(
            arguments(own.iter().map(OsString::from), Again::Change, false),
            [
                "--data-root",
                "a",
                "--profile",
                "work",
                FLAG,
                "change-passphrase"
            ]
        );
        for own in [
            &[OPEN_LINK, "matrix:r/tea:example.org"][..],
            &[GIVEN],
            &[CHOOSE_PROFILE],
        ] {
            assert_eq!(
                arguments(own.iter().map(OsString::from), Again::Locked, false),
                [FLAG, "locked"]
            );
        }
        // Nobody has chosen a profile yet (D1340). With both, the next start
        // would be refused.
        for own in [&own[..], &["--data-root", "a", CHOOSE_PROFILE]] {
            assert_eq!(
                arguments(own.iter().map(OsString::from), Again::Locked, true),
                ["--data-root", "a", CHOOSE_PROFILE, FLAG, "locked"]
            );
        }
    }
}
