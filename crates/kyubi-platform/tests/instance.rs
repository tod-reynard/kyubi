// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One kyubi per data directory (D790). The other kyubi is a real process:
//! this test binary run again as a helper.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use kyubi_platform::{INSTANCE_LOCK, InstanceError, hold_instance, runs_on};

/// The data directory the helper holds, set by the test that starts it.
const HELPER: &str = "KYUBI_PLATFORM_INSTANCE_HELPER";

fn data(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kyubi-instance-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    dir
}

/// Another process that holds the lock of `dir`, until it is killed or its
/// standard input ends.
fn other(dir: &Path) -> Child {
    let mut child = Command::new(std::env::current_exe().expect("the test binary's path"))
        .args(["--exact", "instance::holder", "--ignored", "--nocapture"])
        .env(HELPER, dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the helper starts");
    let out = child.stdout.take().expect("the helper's output");
    let held = BufReader::new(out)
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains("held"));
    assert!(held, "the helper holds the lock");
    child
}

/// The helper of [`other`]; not a test of its own.
#[test]
#[ignore = "run by the other tests, as another process"]
fn holder() {
    let Some(dir) = std::env::var_os(HELPER) else {
        return;
    };
    let _held = hold_instance(Path::new(&dir), Duration::ZERO).expect("the helper takes the lock");
    let mut out = std::io::stdout();
    writeln!(out, "\nheld").expect("the helper says so");
    out.flush().expect("the helper says so");
    let mut line = String::new();
    let _ended = std::io::stdin().read_line(&mut line);
}

/// A second process is refused while the first runs, and let in once it was
/// killed: nothing is left to clean up after a crash.
#[test]
fn a_second_process_is_refused_until_the_first_is_gone() {
    let dir = data("two");
    let mut first = other(&dir);
    assert!(runs_on(&dir).expect("the lock is read"));
    let refused = hold_instance(&dir, Duration::from_millis(200));
    assert!(matches!(refused, Err(InstanceError::Held)), "{refused:?}");
    first.kill().expect("the first is killed");
    first.wait().expect("the first ends");
    assert!(!runs_on(&dir).expect("the lock is read"));
    let mine = hold_instance(&dir, Duration::ZERO).expect("the lock is free");
    assert!(runs_on(&dir).expect("the lock is read"));
    drop(mine);
    assert!(!runs_on(&dir).expect("the lock is read"));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A start that meets one that is quitting waits for it.
#[test]
fn a_start_waits_for_one_that_is_quitting() {
    let dir = data("quitting");
    let mut first = other(&dir);
    let input = first.stdin.take().expect("the helper's input");
    let quitting = std::thread::spawn(move || {
        std::thread::park_timeout(Duration::from_millis(300));
        drop(input);
    });
    let start = Instant::now();
    let mine = hold_instance(&dir, Duration::from_secs(60)).expect("the first lets go");
    assert!(start.elapsed() < Duration::from_secs(50));
    drop(mine);
    quitting.join().expect("the input is closed");
    first.wait().expect("the first ends");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// Looking creates nothing, and the file holds nothing.
#[test]
fn looking_creates_nothing() {
    let dir = data("looking");
    assert!(!runs_on(&dir).expect("no directory is no kyubi"));
    assert!(!dir.exists());
    let held = hold_instance(&dir, Duration::ZERO).expect("the lock is free");
    let length = std::fs::metadata(dir.join(INSTANCE_LOCK))
        .expect("the lock file")
        .len();
    assert_eq!(length, 0);
    drop(held);
    assert!(dir.join(INSTANCE_LOCK).exists(), "the file stays");
    let _removed = std::fs::remove_dir_all(&dir);
}
