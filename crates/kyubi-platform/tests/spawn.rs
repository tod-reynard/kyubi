// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A detached child must not hold its caller's stdout pipe (TODO.md,
//! "`kyubi-ctl launch` hangs a capturing pipe on Windows").
//!
//! The test runs this test binary again as a helper whose stdout is a pipe.
//! The helper starts a long-lived grandchild and exits at once. The reader
//! of the pipe must see end-of-file as soon as the helper exits. With
//! `std::process::Command`, the grandchild inherits the helper's
//! inheritable stdout handle and holds the pipe open for its whole life;
//! the control case shows that, so the test cannot pass vacuously.

#![cfg(windows)]

use std::ffi::OsStr;
use std::io::Read as _;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The helper's mode, set by the test that starts it.
const HELPER: &str = "KYUBI_PLATFORM_SPAWN_HELPER";
/// How long the grandchild lives: `ping` waits about a second per echo.
/// The grandchild is `ping.exe` itself, not `cmd.exe /c ping`: a detached
/// `cmd.exe` has no console, so the console program it starts would get a
/// new, visible console window on every test run.
const GRANDCHILD_ARGS: [&str; 3] = ["-n", "9", "127.0.0.1"];

/// `CREATE_NO_WINDOW`: the control case's grandchild opens no console
/// window either. It does not change which handles are inherited.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn ping_exe() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&root).join("System32").join("PING.EXE")
}

/// Runs the helper in `mode` with its stdout on a pipe, waits for it to
/// exit, and returns how long the pipe then took to reach end-of-file.
fn eof_delay_after_helper_exit(mode: &str) -> Duration {
    let (mut reader, writer) = std::io::pipe().expect("a pipe should be created");
    let exe = std::env::current_exe().expect("the test binary's path");
    let mut helper = Command::new(exe)
        // The test's name in the crate's one test binary (tests/it/main.rs).
        .args(["--exact", "spawn::spawn_helper", "--ignored", "--nocapture"])
        .env(HELPER, mode)
        .stdin(Stdio::null())
        .stdout(writer)
        .stderr(Stdio::null())
        .spawn()
        .expect("the helper should start");
    let status = helper.wait().expect("the helper should exit");
    assert!(status.success(), "the helper failed: {status}");
    let start = Instant::now();
    let mut sink = Vec::new();
    reader
        .read_to_end(&mut sink)
        .expect("the pipe should be readable to its end");
    start.elapsed()
}

#[test]
fn detached_child_does_not_hold_the_callers_pipe() {
    let delay = eof_delay_after_helper_exit("detached");
    assert!(
        delay < Duration::from_secs(2),
        "end-of-file came {delay:?} after the helper exited; the grandchild held the pipe"
    );
}

#[test]
fn control_std_spawn_holds_the_callers_pipe() {
    let delay = eof_delay_after_helper_exit("std");
    assert!(
        delay > Duration::from_secs(4),
        "the control case should show the inherited pipe, but end-of-file came after {delay:?}"
    );
}

/// Not a test of its own: the helper process the two tests above start.
#[test]
#[ignore = "the helper process for the spawn tests; they start it themselves"]
#[expect(
    clippy::zombie_processes,
    reason = "the helper exits at once and leaves the grandchild running, which is the point"
)]
fn spawn_helper() {
    let Some(mode) = std::env::var_os(HELPER) else {
        panic!("spawn_helper runs only as the spawn tests' helper");
    };
    let args: Vec<&OsStr> = GRANDCHILD_ARGS.iter().map(OsStr::new).collect();
    if mode == "detached" {
        kyubi_platform::spawn_detached(&ping_exe(), &args, &[], None)
            .expect("the detached spawn should succeed");
    } else {
        Command::new(ping_exe())
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the std spawn should succeed");
    }
}
