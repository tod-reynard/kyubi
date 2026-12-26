// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing a file someone sent to where the user wants it (D300;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#saved-files)).
//!
//! The bytes go to a new file in the folder of the chosen one, which is
//! marked as from the internet there and then renamed, so that a save that
//! fails leaves an earlier file as it was, and no program sees the file
//! under its own name without its mark.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Whether a written file carries the system's mark of a file that came
/// from the internet: Windows' `Zone.Identifier` stream, macOS's quarantine
/// attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InternetMark {
    /// It carries the mark.
    Set,
    /// The file system it is on has no room for one, as FAT and many
    /// network shares have none on Windows (D304).
    NoRoom,
    /// The file could have carried it, and the system refused; with the
    /// system's number for why, if it gave one.
    Refused(Option<i32>),
    /// The system has no such mark.
    Unknown,
}

/// How many names are tried for the file written first.
const NAMES: u32 = 1000;

/// The received files being written. A program that quits calls
/// [`Writes::abandon`], since the thread that writes one ends then without
/// removing what it wrote, which is what someone sent, in the clear.
#[derive(Clone, Default)]
pub struct Writes(Arc<Mutex<Made>>);

#[derive(Default)]
struct Made {
    /// Nothing is written any more.
    abandoned: bool,
    /// The files made and not finished.
    files: Vec<PathBuf>,
}

impl Writes {
    /// Removes every unfinished file, and has each write end with
    /// [`io::ErrorKind::Interrupted`] from now on.
    pub fn abandon(&self) {
        let mut made = self.lock();
        made.abandoned = true;
        for path in made.files.drain(..) {
            // The program is about to end, and nobody is left to tell.
            let _left_behind = fs::remove_file(path);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Made> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes a new, empty file at `path`, where there may be none.
    fn make(&self, path: PathBuf) -> io::Result<(File, Unfinished)> {
        let mut made = self.lock();
        made.may_go_on()?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        made.files.push(path.clone());
        let writes = self.clone();
        Ok((file, Unfinished { path, writes }))
    }
}

impl Made {
    fn may_go_on(&self) -> io::Result<()> {
        if self.abandoned {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}

/// Writes `bytes` to `target`, marked as from the internet, as one of
/// `writes`. With `replace`, a file already there is replaced once all of the
/// new one is written; otherwise it stays, and the call fails.
///
/// The mark names neither where the file came from nor who sent it. An
/// error's text holds no path.
///
/// # Errors
///
/// What the file system reports; [`io::ErrorKind::AlreadyExists`] for a
/// `target` that exists without `replace`; and
/// [`io::ErrorKind::Interrupted`] once `writes` are abandoned.
pub fn write_received(
    target: &Path,
    bytes: &[u8],
    replace: bool,
    writes: &Writes,
) -> io::Result<InternetMark> {
    let folder = match target.parent() {
        Some(folder) if folder.as_os_str().is_empty() => Path::new("."),
        Some(folder) => folder,
        None => return Err(io::ErrorKind::InvalidInput.into()),
    };
    // Without `replace` the name is taken first, by an empty file that only
    // this call could have made, so no other program's file is replaced.
    let claim = if replace {
        None
    } else {
        Some(writes.make(target.to_owned())?.1)
    };
    let (mut file, part) = beside(folder, writes)?;
    file.write_all(bytes)?;
    let mark = mark(&file, &part.path);
    file.sync_all()?;
    drop(file);
    // In one go with the rename, so that a file is either finished or
    // abandoned, and never removed under its own name.
    let mut made = writes.lock();
    made.may_go_on()?;
    fs::rename(&part.path, target)?;
    made.files
        .retain(|file| *file != part.path && claim.as_ref().is_none_or(|c| *file != c.path));
    Ok(mark)
}

/// A file this module made, removed again unless it is finished: while it
/// is among the unfinished ones.
struct Unfinished {
    path: PathBuf,
    writes: Writes,
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        let mut made = self.writes.lock();
        if let Some(at) = made.files.iter().position(|file| *file == self.path) {
            made.files.swap_remove(at);
            // The save has failed already, and says why.
            let _left_behind = fs::remove_file(&self.path);
        }
    }
}

/// A new, empty file in `folder`, under a name no file there has.
fn beside(folder: &Path, writes: &Writes) -> io::Result<(File, Unfinished)> {
    let process = std::process::id();
    for number in 0..NAMES {
        let path = folder.join(format!("kyubi-{process}-{number}.part"));
        match writes.make(path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Marks the open file at `path` as from the internet. `ZoneId=3` is the
/// internet zone, and the address and referrer a browser adds are left out
/// ([MS-FSCC] 5.6.1).
#[cfg(windows)]
fn mark(file: &File, path: &Path) -> InternetMark {
    use windows::Win32::Foundation::ERROR_INVALID_NAME;
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    match fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        Ok(()) => InternetMark::Set,
        Err(error) => {
            // The file itself was made under this name, so what is wrong
            // with the name can only be that it names a stream.
            let no_stream = error.raw_os_error() == Some(ERROR_INVALID_NAME.0.cast_signed());
            if no_stream || crate::windows::holds_streams(file).is_ok_and(|holds| !holds) {
                InternetMark::NoRoom
            } else {
                InternetMark::Refused(error.raw_os_error())
            }
        }
    }
}

/// Marks the open file as from the internet: the flags a browser sets on a
/// download, the time, and the program's name, with no event ID, which
/// would name a record of the address in the system's own database.
#[cfg(target_os = "macos")]
fn mark(file: &File, _path: &Path) -> InternetMark {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let value = format!("0081;{now:08x};kyubi;");
    match crate::unix::set_attribute(file, c"com.apple.quarantine", value.as_bytes()) {
        Ok(()) => InternetMark::Set,
        Err(error) => match error.raw_os_error() {
            Some(libc::ENOTSUP) => InternetMark::NoRoom,
            code => InternetMark::Refused(code),
        },
    }
}

/// No mark: the system has none.
#[cfg(not(any(windows, target_os = "macos")))]
const fn mark(_file: &File, _path: &Path) -> InternetMark {
    InternetMark::Unknown
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::InternetMark;
    use super::{Writes, beside, write_received};
    use std::io::{ErrorKind, Write as _};

    /// What is half written when kyubi quits goes, and nothing is written
    /// after that.
    #[test]
    fn an_abandoned_write_leaves_nothing() {
        let folder = std::env::temp_dir().join(format!("kyubi-abandoned-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let files = || std::fs::read_dir(&folder).expect("the folder").count();
        let writes = Writes::default();
        let target = folder.join("a.txt");
        write_received(&target, b"fox", false, &writes).expect("it is written");

        let (mut file, part) = beside(&folder, &writes).expect("a part");
        file.write_all(b"half").expect("it is written");
        assert_eq!(files(), 2);
        writes.abandon();
        assert_eq!(files(), 1, "the finished file stays");
        drop((file, part));
        let late = write_received(&folder.join("b.txt"), b"fox", false, &writes);
        assert_eq!(late.map_err(|e| e.kind()), Err(ErrorKind::Interrupted));
        assert_eq!(files(), 1);
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }

    /// A mark that a disk with room for it refuses is told from a disk with
    /// none: here the stream's own folder is gone, error 3.
    #[cfg(windows)]
    #[test]
    fn a_refused_mark_keeps_the_systems_reason() {
        let folder = std::env::temp_dir().join(format!("kyubi-refused-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let writes = Writes::default();
        let (file, part) = beside(&folder, &writes).expect("a part");
        let gone = folder.join("gone").join("a.txt");
        assert_eq!(super::mark(&file, &gone), InternetMark::Refused(Some(3)));
        assert_eq!(super::mark(&file, &part.path), InternetMark::Set);
        drop((file, part));
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }
}
