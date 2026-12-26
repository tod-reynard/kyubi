// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A console window of the process's own (D623).

use std::io::IsTerminal as _;
use std::process::Command;

const CHILD: &str = "KYUBI_TEST_NEW_CONSOLE";

/// All three standard streams lead to the new console, though they were
/// pipes before. In a process of its own, whose streams nobody else needs.
#[test]
fn a_new_console_takes_the_standard_streams() {
    if std::env::var_os(CHILD).is_some() {
        assert!(kyubi_platform::new_console());
        assert!(std::io::stdin().is_terminal());
        assert!(std::io::stdout().is_terminal());
        assert!(std::io::stderr().is_terminal());
        return;
    }
    if cfg!(not(windows)) {
        assert!(!kyubi_platform::new_console());
        return;
    }
    let child = Command::new(std::env::current_exe().expect("this test"))
        .args([
            "--exact",
            "--nocapture",
            "console::a_new_console_takes_the_standard_streams",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the child runs");
    assert!(child.status.success(), "the console was not taken");
    // Had the filter named no test, the child would have said so here.
    assert!(
        !String::from_utf8_lossy(&child.stdout).contains("0 passed"),
        "no test ran"
    );
}
