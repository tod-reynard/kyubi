// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a process is left with once it has hardened itself (D632). Each test
//! runs in a process of its own: hardening cannot be taken back, and the
//! tests beside it would run under it.

use std::process::{Command, Stdio};

use kyubi_platform::{Program, harden_process};

/// Runs the ignored test `name` in a new process and fails with what it said.
fn alone(name: &str) {
    let output = Command::new(std::env::current_exe().expect("the test's own path"))
        .args(["--exact", name, "--ignored", "--nocapture"])
        .stdin(Stdio::null())
        .output()
        .expect("the child runs");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // A name that matches no test succeeds too.
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

#[test]
fn the_helper_is_closed_to_others_and_leaves_no_dump() {
    alone("harden::child_helper");
}

#[test]
fn the_app_leaves_no_dump_and_stays_known_to_the_portal() {
    alone("harden::child_app");
}

#[test]
#[ignore = "runs in a process of its own"]
fn child_helper() {
    let got = harden_process(Program::Helper);
    assert!(got.no_dumps);
    assert!(got.closed_to_others);
    assert_eq!(got.no_foreign_libraries, cfg!(windows));
    os::check(true);
    // A second call finds what the first left and changes nothing.
    assert!(harden_process(Program::Helper).no_dumps);
    os::check(true);
}

#[test]
#[ignore = "runs in a process of its own"]
fn child_app() {
    let got = harden_process(Program::App);
    assert!(got.no_dumps);
    assert_eq!(got.closed_to_others, !cfg!(target_os = "linux"));
    os::check(!cfg!(target_os = "linux"));
}

#[cfg(target_os = "linux")]
mod os {
    /// Linux says both in `/proc`: the limit, and who owns the entries of a
    /// process that is not dumpable.
    pub(super) fn check(closed: bool) {
        let limits = std::fs::read_to_string("/proc/self/limits").expect("proc is there");
        let core = limits
            .lines()
            .find(|line| line.starts_with("Max core file size"))
            .expect("the limit is listed");
        let numbers: Vec<&str> = core.split_whitespace().skip(4).take(2).collect();
        assert!(
            numbers == ["1", "1"] || numbers == ["0", "0"],
            "a dump may be {numbers:?} bytes"
        );
        // `/proc/<pid>/environ` belongs to root once the process is not
        // dumpable; run by root the owner says nothing, so the kernel is
        // asked itself.
        assert_eq!(dumpable(), !closed);
    }

    #[expect(unsafe_code, reason = "the attribute has no other reader")]
    fn dumpable() -> bool {
        // SAFETY: PR_GET_DUMPABLE takes no argument and no pointer.
        unsafe { libc::prctl(libc::PR_GET_DUMPABLE) == 1 }
    }
}

#[cfg(windows)]
mod os {
    use kyubi_platform::{AceKind, Trustee, read_process_acl};

    /// `PROCESS_VM_OPERATION`, `PROCESS_VM_READ`, `PROCESS_VM_WRITE`,
    /// `PROCESS_DUP_HANDLE`, `PROCESS_CREATE_THREAD`, `WRITE_DAC` and
    /// `WRITE_OWNER` (winnt.h).
    const REACHES_IN: u32 = 0x8 | 0x10 | 0x20 | 0x40 | 0x2 | 0x4_0000 | 0x8_0000;

    pub(super) fn check(closed: bool) {
        assert!(closed);
        let acl = read_process_acl().expect("the process reads its own list");
        assert!(acl.dacl_present && acl.protected);
        let mut seen = Vec::new();
        for ace in &acl.aces {
            assert_eq!(ace.kind, AceKind::Allow);
            seen.push(ace.trustee);
            match ace.trustee {
                Trustee::System | Trustee::Administrators => {}
                Trustee::CurrentUser | Trustee::OwnerRights => {
                    assert_eq!(ace.mask & REACHES_IN, 0, "{ace:?}");
                }
                Trustee::Other => unreachable!("an entry for someone else: {ace:?}"),
            }
        }
        assert!(seen.contains(&Trustee::OwnerRights), "{seen:?}");
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    pub(super) fn check(_closed: bool) {}
}
