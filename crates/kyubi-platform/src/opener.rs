// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opening a text file in a program of the user's
//! ([configuration.md, Opening the files](../../../docs/configuration.md#opening-the-files)).
//!
//! The program the system opens such a file with comes first. Few systems
//! have one for `.toml`, and Windows then asks the user to look for an app
//! in its store, so a plain text editor comes next, and the folder last.

use std::io;
use std::path::Path;

/// What [`open_text`] started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A program with the file in it.
    Editor,
    /// No program took the file, so its folder is shown.
    Folder,
}

/// Opens the text file `path` in the user's program for its kind, in a
/// plain text editor when there is none, or shows its folder when there is
/// no editor either. Blocks until the system has answered, for a few seconds
/// at most.
///
/// # Errors
///
/// When nothing could be started. The error names no path.
pub fn open_text(path: &Path) -> io::Result<Opened> {
    #[cfg(windows)]
    {
        crate::windows::open_text(path)
    }
    #[cfg(unix)]
    {
        programs::open_text(path)
    }
}

#[cfg(unix)]
mod programs {
    use std::ffi::OsStr;
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::Opened;

    /// How long a program may take to say that it failed. `xdg-open` may be
    /// the editor itself, which ends when the user closes it.
    const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

    /// Starts a program, and whether it did what it was asked: it ended well,
    /// or it still runs.
    fn run(program: &str, args: &[&OsStr]) -> io::Result<bool> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let (said, answer) = mpsc::channel();
        // The thread waits for as long as the program runs, so that no
        // zombie is left of it.
        std::thread::Builder::new()
            .name("text-editor".to_owned())
            .spawn(move || {
                let ended = child.wait().is_ok_and(|status| status.success());
                // Nobody listens once the time is over.
                let _heard = said.send(ended);
            })?;
        Ok(answer.recv_timeout(ANSWERS_WITHIN).unwrap_or(true))
    }

    /// Whether one of the calls worked, and else the last one's error.
    fn first(calls: &[(&str, &[&OsStr])]) -> io::Result<bool> {
        let mut last = Ok(false);
        for (program, args) in calls {
            match run(program, args) {
                Ok(true) => return Ok(true),
                other => last = other,
            }
        }
        last
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_text(path: &Path) -> io::Result<Opened> {
        const OPEN: &str = "/usr/bin/open";
        let file = path.as_os_str();
        // `-t` is the user's program for plain text.
        if matches!(
            first(&[(OPEN, &[file]), (OPEN, &[OsStr::new("-t"), file])]),
            Ok(true)
        ) {
            return Ok(Opened::Editor);
        }
        shown(first(&[(OPEN, &[OsStr::new("-R"), file])]))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn open_text(path: &Path) -> io::Result<Opened> {
        let file = path.as_os_str();
        if matches!(run("xdg-open", &[file]), Ok(true)) || in_plain_text_editor(file) {
            return Ok(Opened::Editor);
        }
        let folder = path.parent().unwrap_or(path).as_os_str();
        shown(first(&[("xdg-open", &[folder])]))
    }

    /// Opens the file in the desktop's program for plain text.
    #[cfg(not(target_os = "macos"))]
    fn in_plain_text_editor(file: &OsStr) -> bool {
        let asked = Command::new("xdg-mime")
            .args(["query", "default", "text/plain"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let Ok(answer) = asked else {
            return false;
        };
        let name = String::from_utf8_lossy(&answer.stdout);
        let name = name.trim();
        !name.is_empty()
            && !name.starts_with('-')
            && matches!(run("gtk-launch", &[OsStr::new(name), file]), Ok(true))
    }

    fn shown(folder: io::Result<bool>) -> io::Result<Opened> {
        if folder? {
            Ok(Opened::Folder)
        } else {
            Err(io::Error::other("no program opens the file or its folder"))
        }
    }

    #[cfg(test)]
    mod tests {
        use std::ffi::OsStr;

        use super::{first, run};

        #[test]
        fn a_program_answers_by_how_it_ends() {
            assert!(run("true", &[]).expect("it starts"));
            assert!(!run("false", &[]).expect("it starts"));
            run("kyubi-has-no-such-program", &[]).expect_err("there is none");
            // One that still runs has the file open.
            assert!(run("sleep", &[OsStr::new("5")]).expect("it starts"));
        }

        #[test]
        fn the_first_program_that_works_is_the_last_one_asked() {
            assert!(first(&[("false", &[]), ("true", &[])]).expect("one starts"));
            assert!(!first(&[("false", &[])]).expect("it starts"));
        }
    }
}
