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
        "{\n  // the send key\n  \"writing.composer.send_key\": 7\n}\n",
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
        "{ \"writing.composer.send_key\": \"ctrl-enter\" }\n",
    )
    .expect("the file is written");
    let out = kyubi(&dir, &["get", "writing.composer.send_key", "--explain"]);
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(json["value"], "ctrl-enter");
    assert_eq!(json["default"], "enter");
    assert_eq!(json["layers"][0]["origin"], "application");
    assert_eq!(json["layers"][0]["role"], "winner");

    let out = kyubi(&dir, &["get", "no.such.key"]);
    assert_eq!(out.status.code(), Some(2));

    let out = kyubi(&dir, &["defaults", "--format", "json"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(json["advanced.logs.filter"], "warn,kyubi=info");
    // TOML unless another format is named, with the schema's line first.
    let toml = stdout(&kyubi(&dir, &["defaults"]));
    assert!(toml.starts_with("#:schema "), "{toml}");
    assert!(toml.contains("filter = \"warn,kyubi=info\""), "{toml}");

    let out = kyubi(&dir, &["schema"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("schemas/application.schema.json: written"));
    assert!(stdout(&out).contains("schemas/keymap.schema.json: written"));
    let out = kyubi(&dir, &["schema"]);
    assert!(stdout(&out).contains("schemas/application.schema.json: unchanged"));

    let out = kyubi(&dir, &["path"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("application: "));
    assert!(stdout(&out).contains("keymap: "));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `convert` writes a file in another format with its comments, keeps the
/// old one under a name that is not read, and refuses where there is
/// nothing to convert.
#[test]
fn convert_leaves_one_file_and_a_copy() {
    let dir = root("convert");
    let config = dir.join("config");
    let old = "{\n  // the send key\n  \"writing.composer.send_key\": \"ctrl-enter\"\n}\n";
    std::fs::write(config.join("settings.jsonc"), old).expect("the file is written");
    let out = kyubi(&dir, &["convert", "application", "--to", "toml"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert!(!config.join("settings.jsonc").exists());
    let kept = std::fs::read_to_string(config.join("settings.jsonc.bak"));
    assert_eq!(kept.expect("the copy"), old);
    let new = std::fs::read_to_string(config.join("settings.toml")).expect("the new file");
    assert!(new.contains("# the send key"), "{new}");
    let out = kyubi(&dir, &["get", "writing.composer.send_key"]);
    assert!(stdout(&out).contains("ctrl-enter"), "{}", stdout(&out));
    assert_eq!(kyubi(&dir, &["check"]).status.code(), Some(0));

    // Again, and for a scope with no file.
    for scope in ["application", "keymap"] {
        let out = kyubi(&dir, &["convert", scope, "--to", "toml"]);
        assert_eq!(out.status.code(), Some(2), "{scope}: {}", stdout(&out));
    }
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `check` says what is wrong with the keyboard shortcuts file, and where.
#[test]
fn check_reads_the_keymap_file() {
    let dir = root("keymap");
    let file = dir.join("config").join("keymap.toml");
    let entry = |action: &str| format!("[[bindings]]\nkeys = \"f4\"\naction = \"{action}\"\n");
    std::fs::write(&file, entry("workspace::OpenLog")).expect("the file is written");
    let out = kyubi(&dir, &["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    std::fs::write(&file, entry("workspace::OpenLgo")).expect("the file is written");
    let out = kyubi(&dir, &["check"]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    let said = "keymap.toml:3:10: error[unknown-action]: there is no action `workspace::OpenLgo`";
    assert!(stdout(&out).starts_with(said), "{}", stdout(&out));
    let _removed = std::fs::remove_dir_all(&dir);
}
