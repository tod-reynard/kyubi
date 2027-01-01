// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing a received file (`write_received`, D300): it is whole, carries
//! the system's mark where the system has one, replaces a file only when it
//! may, and leaves nothing behind when it fails.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use kyubi_platform::{InternetMark, Writes, write_received};

/// An empty folder of its own, gone when this is.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kyubi-received-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).expect("the folder is made");
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// The names in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .expect("the folder is read")
            .map(|entry| {
                let entry = entry.expect("an entry");
                entry.file_name().to_string_lossy().into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("the file is read")
}

#[test]
fn a_file_is_written_whole_and_alone() {
    let folder = Folder::new();
    for replace in [false, true] {
        let target = folder.file(if replace { "b.txt" } else { "a.txt" });
        let mark =
            write_received(&target, b"fox", replace, &Writes::default()).expect("it is written");
        assert_eq!(read(&target), b"fox");
        // The temporary folder's file system can hold the mark.
        let marked = cfg!(any(windows, target_os = "macos"));
        let expected = if marked {
            InternetMark::Set
        } else {
            InternetMark::Unknown
        };
        assert_eq!(mark, expected);
    }
    assert_eq!(folder.names(), ["a.txt", "b.txt"]);
}

#[test]
fn a_file_there_is_replaced_only_when_it_may_be() {
    let folder = Folder::new();
    let target = folder.file("a.txt");
    std::fs::write(&target, "earlier and longer").expect("a file");
    let refused =
        write_received(&target, b"fox", false, &Writes::default()).expect_err("it is refused");
    assert_eq!(refused.kind(), ErrorKind::AlreadyExists);
    assert_eq!(read(&target), b"earlier and longer");
    write_received(&target, b"fox", true, &Writes::default()).expect("it is replaced");
    assert_eq!(read(&target), b"fox");
    assert_eq!(folder.names(), ["a.txt"]);
}

/// A folder in the file's place refuses the rename, the last step.
#[test]
fn a_failed_save_leaves_nothing_behind() {
    let folder = Folder::new();
    let taken = folder.file("taken");
    std::fs::create_dir_all(taken.join("inside")).expect("a folder");
    write_received(&taken, b"fox", true, &Writes::default()).expect_err("a folder is not replaced");
    assert_eq!(folder.names(), ["taken"]);
    let gone = folder.file("gone").join("a.txt");
    let refused = write_received(&gone, b"fox", false, &Writes::default()).expect_err("no folder");
    assert_eq!(refused.kind(), ErrorKind::NotFound);
    assert_eq!(folder.names(), ["taken"]);
}

/// Windows' mark is a stream of the file, with the zone and no address.
#[cfg(windows)]
#[test]
fn windows_marks_the_zone_alone() {
    let folder = Folder::new();
    let target = folder.file("a.txt");
    write_received(&target, b"fox", false, &Writes::default()).expect("it is written");
    let mut stream = target.into_os_string();
    stream.push(":Zone.Identifier");
    assert_eq!(read(Path::new(&stream)), b"[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// macOS's mark names the program, and neither an address nor a record.
#[cfg(target_os = "macos")]
#[test]
fn macos_quarantines_without_an_address() {
    let folder = Folder::new();
    let target = folder.file("a.txt");
    write_received(&target, b"fox", false, &Writes::default()).expect("it is written");
    let shown = std::process::Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(&target)
        .output()
        .expect("xattr runs");
    let value = String::from_utf8_lossy(&shown.stdout).trim().to_owned();
    let parts: Vec<&str> = value.split(';').collect();
    assert_eq!(parts.len(), 4, "{value}");
    assert_eq!((parts[0], parts[2], parts[3]), ("0081", "kyubi", ""));
}

/// A disk with no named streams, such as an exFAT one, takes the file and has
/// no room for the mark (D304). `KYUBI_STREAMLESS` names a folder on one.
/// `diskpart` makes one as an administrator: `create vdisk
/// file=C:\plain.vhdx maximum=256`, `attach vdisk`, `create partition
/// primary`, `format fs=exfat quick`, `assign letter=P`.
#[cfg(windows)]
#[test]
#[ignore = "needs a disk without named streams; run it as its comment says"]
fn a_disk_without_streams_takes_the_file() {
    let folder = std::env::var_os("KYUBI_STREAMLESS").expect("a folder on such a disk");
    let target = PathBuf::from(folder).join("a.txt");
    let mark = write_received(&target, b"fox", true, &Writes::default()).expect("it is written");
    assert_eq!(mark, InternetMark::NoRoom);
    assert_eq!(read(&target), b"fox");
    std::fs::remove_file(&target).expect("the file goes");
}
