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
//! ci-macos.yml's). Windows' test reads with PowerShell, and runs there by
//! hand through on-ci.yml.
//!
//! A formatted copy (D1332) is read back as text and as HTML, and HTML that
//! another program puts there is read by kyubi.

use std::process::{Command, Stdio};

#[cfg(not(windows))]
use super::{Platform, SecretClipboard as _};

/// The text copied: no real secret.
#[cfg(not(windows))]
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
#[cfg(not(windows))]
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

/// The text and the HTML of a formatted copy.
const FORMATTED: (&str, &str) = ("a b\u{f6}ld word", "a <strong>b\u{f6}ld</strong> word");

/// HTML longer than one answer of an X server holds.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn long_html() -> String {
    format!("<p>{}</p>", "<b>word</b> ".repeat(60_000))
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn html_of(display: &super::linux::Display) -> Option<String> {
    use std::time::{Duration, Instant};
    let until = Instant::now() + Duration::from_secs(10);
    let bytes = super::linux::html(Some(display), until).expect("the clipboard is read");
    bytes.and_then(|bytes| super::html_format::decoded(&bytes))
}

/// Kyubi reads the HTML it copied, over the display and not from its
/// memory. It needs no other program.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[test]
#[ignore = "uses the real clipboard; CI runs it under Xvfb and under sway"]
fn kyubi_reads_its_own_html() {
    let display = super::linux::Display::from_env().expect("a display");
    let (text, html) = FORMATTED;
    super::linux::copy_formatted(Some(&display), text, html).expect("copied");
    assert_eq!(html_of(&display).as_deref(), Some(html));
    let clipboard = Platform {
        display: Some(display.clone()),
    };
    let secret = clipboard.copy(SECRET).expect("the secret copied");
    assert_eq!(html_of(&display), None, "a secret has no HTML");
    assert_eq!(clipboard.clear_if_current(secret), Ok(true));
    assert_eq!(html_of(&display), None, "nor has an empty clipboard");
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[test]
#[ignore = "uses the real clipboard; CI runs it under Xvfb and under sway"]
fn readback_html_linux() {
    use super::linux::{Display, HINT};

    let display = Display::from_env().expect("DISPLAY or WAYLAND_DISPLAY names a display");
    let wayland = matches!(display, Display::Wayland(_));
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
    let (text, html) = FORMATTED;
    super::linux::copy_formatted(Some(&display), text, html).expect("copied");
    assert_eq!(data("text/html").as_deref(), Some(html));
    assert_eq!(data(text_type).as_deref(), Some(text));
    assert_eq!(data(HINT).unwrap_or_default(), "", "no secret");

    let long = long_html();
    super::linux::copy_formatted(Some(&display), text, &long).expect("a long one copied");
    assert!(
        data("text/html").as_ref() == Some(&long),
        "all of it arrives"
    );
    for html in ["<i>of another program</i>", &long] {
        if wayland {
            copy_with("wl-copy", &["--type", "text/html"], html);
        } else {
            let args = ["-selection", "clipboard", "-i", "-t", "text/html"];
            copy_with("xclip", &args, html);
        }
        until_read(html, || html_of(&display));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "uses the real clipboard; on-ci runs it"]
fn readback_windows() {
    use super::platform;
    // The clipboard is asked for from a thread of its own (`-STA`).
    let shell = |command: &str| {
        let forms = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
                     Add-Type -AssemblyName System.Windows.Forms; ";
        let command = format!("{forms}{command}");
        let args = ["-NoProfile", "-STA", "-Command", command.as_str()];
        read("powershell", &args).expect("PowerShell ran")
    };
    let text = || shell("[Console]::Write([Windows.Forms.Clipboard]::GetText('UnicodeText'))");
    // .NET Framework takes the format's UTF-8 for the system's own encoding,
    // which is undone here.
    let html = || {
        shell(
            "$read = [Windows.Forms.Clipboard]::GetText('Html'); \
             [Console]::Write([Text.Encoding]::UTF8.GetString([Text.Encoding]::Default.GetBytes($read)))",
        )
    };
    let own = || platform::html().and_then(|bytes| super::html_format::decoded(&bytes));

    platform::copy_formatted(FORMATTED.0, FORMATTED.1).expect("copied");
    assert_eq!(text(), FORMATTED.0);
    let whole = html();
    let fragment = format!("<!--StartFragment-->{}<!--EndFragment-->", FORMATTED.1);
    assert!(whole.contains(&fragment), "{whole}");
    assert_eq!(own().as_deref(), Some(FORMATTED.1));

    platform::copy_unmarked(OTHER).expect("the plain text copied");
    assert_eq!(text(), OTHER);
    assert_eq!(html(), "", "a plain copy has no HTML");
    assert_eq!(own(), None);

    shell("Set-Clipboard -AsHtml '<i>of another program</i>'");
    let read = own().expect("the other program's HTML");
    assert_eq!(read.trim(), "<i>of another program</i>");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses the real clipboard; ci-macos runs it"]
fn readback_html_macos() {
    use super::platform;
    const HTML: &str = "ObjC.import('AppKit'); \
        ObjC.unwrap($.NSPasteboard.generalPasteboard.stringForType('public.html')) || ''";
    const SET: &str = "ObjC.import('AppKit'); const p = $.NSPasteboard.generalPasteboard; \
        p.clearContents; p.setStringForType('<i>of another program</i>', 'public.html')";
    let html = || read("osascript", &["-l", "JavaScript", "-e", HTML]).expect("the HTML read");
    let own = || platform::html().and_then(|bytes| super::html_format::decoded(&bytes));

    platform::copy_formatted(FORMATTED.0, FORMATTED.1).expect("copied");
    assert_eq!(html().trim_end(), FORMATTED.1);
    assert_eq!(read("pbpaste", &[]).as_deref(), Some(FORMATTED.0));
    assert_eq!(own().as_deref(), Some(FORMATTED.1));

    super::copy_unmarked(OTHER).expect("the plain text copied");
    assert_eq!(own(), None, "a plain copy has no HTML");

    read("osascript", &["-l", "JavaScript", "-e", SET]).expect("the HTML set");
    assert_eq!(own().as_deref(), Some("<i>of another program</i>"));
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
