// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret copy read back from outside the process: another program
//! lists the clipboard's types and reads the text and the marker, the clear
//! empties the clipboard, and a later copy by another program is not wiped.
//!
//! These tests use the real clipboard, so they are ignored by default; CI
//! runs them by name (`secret_clipboard::readback_tests::`): on Linux under
//! Xvfb with `xclip` and under a headless sway with `wl-clipboard`, and on
//! macOS with `osascript` and `pbpaste` (ci.yml's `test` job and
//! ci-macos.yml's).

use std::process::{Command, Stdio};

use super::{Platform, SecretClipboard as _};

/// The text copied: no real secret.
const SECRET: &str = "readback test secret 4f2a 9c1e";
/// What the other program copies.
const OTHER: &str = "copied by another program";

/// Runs `program` with `args` and returns its standard output, or `None`
/// when it fails (an empty clipboard, for the readers used here).
fn read(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the reading program started");
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Copies `text` with `program`, as another program would.
fn copy_with(program: &str, args: &[&str], text: &str) {
    use std::io::Write as _;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the copying program started");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(text.as_bytes())
        .expect("the text written");
    assert!(child.wait().expect("waited").success(), "{program} failed");
}

/// Waits until `read` gives `want`, for programs that copy in a child they
/// leave running.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn until_read(want: &str, read: impl Fn() -> Option<String>) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(10);
    while read().as_deref() != Some(want) {
        assert!(
            Instant::now() < deadline,
            "the clipboard never read {want:?}"
        );
        // A plain test thread with nothing to wake it: parking with a
        // timeout is its pause (no UI thread or runtime is blocked).
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[test]
#[ignore = "uses the real clipboard; CI runs it under Xvfb and under sway"]
fn readback_linux() {
    use super::linux::{Display, HINT};

    let display = Display::from_env().expect("DISPLAY or WAYLAND_DISPLAY names a display");
    let wayland = matches!(display, Display::Wayland(_));
    let clipboard = Platform {
        display: Some(display),
    };
    // The readers: the type list, then one type's data.
    let types = || {
        if wayland {
            read("wl-paste", &["--list-types"])
        } else {
            read("xclip", &["-selection", "clipboard", "-o", "-t", "TARGETS"])
        }
    };
    let data = |mime_type: &str| {
        if wayland {
            read("wl-paste", &["--no-newline", "--type", mime_type])
        } else {
            read("xclip", &["-selection", "clipboard", "-o", "-t", mime_type])
        }
    };
    let text_type = if wayland {
        "text/plain;charset=utf-8"
    } else {
        "UTF8_STRING"
    };

    let copy = clipboard.copy(SECRET).expect("the secret copied");
    let listed = types().expect("the types listed");
    let listed: Vec<&str> = listed.lines().collect();
    assert!(listed.contains(&HINT), "no marker among {listed:?}");
    assert!(listed.contains(&text_type), "no text among {listed:?}");
    assert_eq!(data(HINT).as_deref(), Some("secret"));
    assert_eq!(data(text_type).as_deref(), Some(SECRET));

    assert_eq!(clipboard.clear_if_current(copy), Ok(true));
    until_read("", || Some(data(text_type).unwrap_or_default()));
    assert_eq!(clipboard.clear_if_current(copy), Ok(false), "cleared twice");

    let copy = clipboard.copy(SECRET).expect("the secret copied again");
    if wayland {
        copy_with("wl-copy", &[], OTHER);
    } else {
        copy_with("xclip", &["-selection", "clipboard", "-i"], OTHER);
    }
    until_read(OTHER, || data(text_type));
    assert_eq!(clipboard.clear_if_current(copy), Ok(false));
    assert_eq!(
        data(text_type).as_deref(),
        Some(OTHER),
        "the later copy was wiped"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses the real clipboard; ci-macos runs it"]
fn readback_macos() {
    const TYPES: &str = "ObjC.import('AppKit'); \
        (ObjC.deepUnwrap($.NSPasteboard.generalPasteboard.types) || []).join('\\n')";
    let types = || read("osascript", &["-l", "JavaScript", "-e", TYPES]).expect("the types listed");
    let text = || read("pbpaste", &[]).expect("pbpaste ran");
    let clipboard = Platform::default();

    let copy = clipboard.copy(SECRET).expect("the secret copied");
    let listed = types();
    for wanted in [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
        "public.utf8-plain-text",
    ] {
        assert!(
            listed.lines().any(|t| t == wanted),
            "{wanted} not among {listed:?}"
        );
    }
    assert_eq!(text(), SECRET);

    assert_eq!(clipboard.clear_if_current(copy), Ok(true));
    assert_eq!(text(), "");
    assert_eq!(types().trim(), "", "types left after the clear");

    // The plain copy carries the text and none of the markers.
    super::copy_unmarked(OTHER).expect("the plain text copied");
    assert_eq!(text(), OTHER);
    assert!(
        !types().contains("org.nspasteboard"),
        "a plain copy is marked"
    );

    let copy = clipboard.copy(SECRET).expect("the secret copied again");
    copy_with("pbcopy", &[], OTHER);
    assert_eq!(clipboard.clear_if_current(copy), Ok(false));
    assert_eq!(text(), OTHER, "the later copy was wiped");
}
