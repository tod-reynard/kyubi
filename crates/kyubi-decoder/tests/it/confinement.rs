// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a process that is taken over by a crafted file can reach: nothing
//! ([privacy-and-security.md, Received media](../../../../docs/privacy-and-security.md#received-media),
//! rule 2).

use std::ffi::OsStr;
use std::io::Read as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kyubi_platform::spawn_confined;

const MEMORY: u64 = 1 << 30;

/// A directory of the test's own, gone when it ends.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-reach-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the test's directory");
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

/// The arguments: a file that is there, one that is not, and a server that
/// answers.
fn attempts(mode: &str, dir: &Dir, server: &TcpListener) -> Vec<String> {
    let secret = dir.0.join("secret");
    std::fs::write(&secret, "kept from it").expect("the test's file");
    vec![
        mode.to_owned(),
        MEMORY.to_string(),
        secret.to_str().expect("a UTF-8 path").to_owned(),
        dir.0
            .join("made")
            .to_str()
            .expect("a UTF-8 path")
            .to_owned(),
        server.local_addr().expect("its address").to_string(),
    ]
}

const PROGRAM: &str = env!("CARGO_BIN_EXE_kyubi-decoder-reach");

#[test]
fn a_confined_process_reaches_nothing() {
    reaches_nothing("confined", &["first", "earlier"]);
}

/// Nor does one that may start threads (D851), from any of them.
#[test]
fn a_confined_process_with_threads_reaches_nothing() {
    reaches_nothing("threads", &["first", "earlier", "later"]);
}

fn reaches_nothing(mode: &str, from: &[&str]) {
    let dir = Dir::new(mode);
    let server = TcpListener::bind("127.0.0.1:0").expect("a server");
    let args = attempts(mode, &dir, &server);
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let (_process, mut pipes) =
        spawn_confined(Path::new(PROGRAM), &args, MEMORY).expect("the process starts");
    let mut said = String::new();
    pipes
        .output
        .read_to_string(&mut said)
        .expect("it says what it reached");
    let nothing = "Reach { reads_files: false, writes_files: false, network: false, \
                   programs: false, parent: false, new_code: false }";
    let limit = if cfg!(target_os = "macos") {
        "memory unlimited"
    } else {
        "memory limited"
    };
    let mut wanted: Vec<String> = from.iter().map(|who| format!("{who} {nothing}")).collect();
    wanted.push(limit.to_owned());
    assert_eq!(said.lines().collect::<Vec<_>>(), wanted);
}

/// A process that faults is gone, and does not fault for ever: `seccomp`
/// refuses what Rust's own handler does to end it (B861).
#[test]
fn a_confined_process_that_faults_ends() {
    for fault in ["overflows", "aborts"] {
        ends(fault, Duration::from_secs(10));
    }
}

/// One that never ends by itself is ended by the system, where nobody is
/// left to end it. Windows ends it with the process that started it.
#[cfg(unix)]
#[test]
fn a_confined_process_has_only_so_much_of_the_processor() {
    ends("spins", Duration::from_secs(30));
}

/// Starts the program to do `what`, and waits until it is gone by itself.
#[expect(
    clippy::disallowed_methods,
    reason = "a test without an executor waits for a process"
)]
fn ends(what: &str, within: Duration) {
    let args = [OsStr::new(what), OsStr::new("1073741824")];
    let (mut process, mut pipes) =
        spawn_confined(Path::new(PROGRAM), &args, MEMORY).expect("the process starts");
    let mut said = [0; 8];
    pipes
        .output
        .read_exact(&mut said)
        .expect("it says when it is confined");
    assert_eq!(&said, b"confined", "{what}");
    let from = Instant::now();
    while process.runs() {
        assert!(from.elapsed() < within, "{what}: it still runs");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The same attempts work in a process that is not confined, so their
/// failure above is the confinement's doing.
#[test]
fn a_free_process_reaches_it_all() {
    let dir = Dir::new("free");
    let server = TcpListener::bind("127.0.0.1:0").expect("a server");
    let output = std::process::Command::new(PROGRAM)
        .args(attempts("free", &dir, &server))
        .arg("--parent")
        .arg(std::process::id().to_string())
        .output()
        .expect("the process runs");
    let said = String::from_utf8(output.stdout).expect("text");
    // Memory that is both written and run takes an entitlement on Apple's
    // own processors.
    let code = !cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let everything = format!(
        "Reach {{ reads_files: true, writes_files: true, network: true, programs: true, \
         parent: true, new_code: {code} }}"
    );
    assert_eq!(
        said,
        format!("first {everything}\nearlier {everything}\nmemory unlimited\n")
    );
}
