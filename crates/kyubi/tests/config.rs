// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config` as a user runs it: the built binary over a data root of
//! its own, with no GUI, accounts or network
//! ([configuration.md](../../../docs/configuration.md#where-diagnostics-appear)).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A fresh data root under the system's temp directory.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kyubi-config-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("config")).expect("a temp config dir");
    dir
}

fn kyubi(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kyubi"))
        .arg("--data-root")
        .arg(root)
        .arg("config")
        .args(args)
        .env_remove("KYUBI_DATA_ROOT")
        .output()
        .expect("kyubi runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A file with an error exits 1 and names the file, line and column; a
/// clean configuration exits 0 and prints nothing.
#[test]
fn check_exits_non_zero_on_an_error_and_prints_its_position() {
    let dir = root("check");
    let out = kyubi(&dir, &["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(stdout(&out), "");

    std::fs::write(
        dir.join("config").join("settings.jsonc"),
        "{\n  // the send key\n  \"composer.send_key\": 7\n}\n",
    )
    .expect("the file is written");
    let out = kyubi(&dir, &["check"]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(
        text.starts_with("settings.jsonc:3:"),
        "the file and line: {text}"
    );
    assert!(text.contains("error["), "an error: {text}");

    let out = kyubi(&dir, &["check", "--format", "json"]);
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert!(json["errors"].as_u64().is_some_and(|n| n >= 1), "{json}");
    assert_eq!(json["files"][0]["file"], "settings.jsonc");
    assert_eq!(json["files"][0]["diagnostics"][0]["line"], 3);

    // `--scope` limits the check; the profile scope has no file.
    let out = kyubi(&dir, &["check", "--scope", "profile"]);
    assert_eq!(out.status.code(), Some(0));

    // A usage error is told apart from a failed check.
    let out = kyubi(&dir, &["check", "--format", "xml"]);
    assert_eq!(out.status.code(), Some(2));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `get` resolves for a window, `--explain` names each layer, `defaults`
/// lists every setting, and `schema` writes the scope schemas once.
#[test]
fn get_defaults_and_schema() {
    let dir = root("get");
    std::fs::write(
        dir.join("config").join("settings.jsonc"),
        "{ \"composer.send_key\": \"ctrl-enter\" }\n",
    )
    .expect("the file is written");
    let out = kyubi(&dir, &["get", "composer.send_key", "--explain"]);
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(json["value"], "ctrl-enter");
    assert_eq!(json["default"], "enter");
    assert_eq!(json["layers"][0]["origin"], "application");
    assert_eq!(json["layers"][0]["role"], "winner");

    let out = kyubi(&dir, &["get", "no.such.key"]);
    assert_eq!(out.status.code(), Some(2));

    let out = kyubi(&dir, &["defaults"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(json["log.filter"], "warn,kyubi=info");

    let out = kyubi(&dir, &["schema"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("schemas/application.schema.json: written"));
    let out = kyubi(&dir, &["schema"]);
    assert!(stdout(&out).contains("schemas/application.schema.json: unchanged"));

    let out = kyubi(&dir, &["path"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("application: "));
    let _removed = std::fs::remove_dir_all(&dir);
}
