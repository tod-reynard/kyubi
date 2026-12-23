// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One kyubi per data directory (D790), as the built binary: a start is
//! refused before it reads or writes anything there. The window never
//! opens, so this needs no display.

use std::process::Command;
use std::time::Duration;

/// While another process holds the data directory, a start says that kyubi
/// is running, fails and leaves the directory as it was. The commands that
/// only read files run beside the app.
#[test]
fn a_second_kyubi_is_refused_and_touches_nothing() {
    let root = std::env::temp_dir().join(format!("kyubi-second-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    let running =
        kyubi_platform::hold_instance(&data, Duration::ZERO).expect("the first kyubi starts");
    std::fs::write(data.join("accounts.enc"), "the list").expect("an account list");

    let kyubi = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kyubi"))
            .arg("--data-root")
            .arg(&root)
            .args(args)
            .env_remove("KYUBI_DATA_ROOT")
            .output()
            .expect("kyubi runs")
    };
    let second = kyubi(&[]);
    let said = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(2), "{said}");
    assert!(said.contains("already running"), "{said}");
    let mut left: Vec<_> = std::fs::read_dir(&data)
        .expect("the data directory")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["accounts.enc", kyubi_platform::INSTANCE_LOCK]);
    let list = std::fs::read_to_string(data.join("accounts.enc")).expect("the list");
    assert_eq!(list, "the list");

    let config = kyubi(&["config", "path"]);
    assert!(config.status.success(), "kyubi config runs beside the app");
    drop(running);
    let _removed = std::fs::remove_dir_all(&root);
}
