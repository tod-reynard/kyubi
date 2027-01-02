// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config check`'s report: every scope file's diagnostics as text
//! and JSON, with paths relative to `<config>`
//! ([configuration.md, Where diagnostics appear](../../../docs/configuration.md#where-diagnostics-appear)).

use std::path::{Path, PathBuf};

use kyubi_core::network::EnvFindings;
use kyubi_settings::check::{ScopeFilter, report};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use serde_json::json;

fn config(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-check")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write(config: &Path, file: &str, text: &str) {
    let path = config.join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    std::fs::write(path, text).expect("the file is written");
}

fn load(config: &Path) -> Settings {
    Settings::load(Options {
        config: config.to_owned(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads")
}

#[test]
fn a_clean_configuration_reports_nothing() {
    let dir = config("clean");
    write(
        &dir,
        "settings.toml",
        "[appearance.colours]\nmode = \"dark\"\n",
    );
    let r = report(&load(&dir), None);
    assert!(r.files.is_empty());
    assert!(!r.has_errors());
    assert_eq!(r.text(), "");
    assert_eq!(r.json(), json!({ "errors": 0, "files": [] }));
}

#[test]
fn diagnostics_print_as_text_and_json_with_relative_paths() {
    let dir = config("problems");
    write(
        &dir,
        "profiles/home/settings.jsonc",
        "{\n  \"advanced.logs.filter\": \"debug\"\n}\n",
    );
    write(&dir, "profiles/work/settings.toml", "[composer\n");
    let r = report(&load(&dir), None);
    assert!(r.has_errors());
    let text = r.text();
    assert!(
        text.contains("profiles/home/settings.jsonc:2:3: warning[max-scope]: "),
        "{text}"
    );
    assert!(text.contains("profiles/work/settings.toml:1:"), "{text}");
    assert!(text.contains("error[syntax]"), "{text}");
    let json = r.json();
    assert_eq!(json["errors"], json!(1));
    let account = json["files"]
        .as_array()
        .expect("files")
        .iter()
        .find(|f| f["file"] == json!("profiles/home/settings.jsonc"))
        .expect("the profile file is reported");
    assert_eq!(account["diagnostics"][0]["code"], json!("max-scope"));
    assert_eq!(
        account["diagnostics"][0]["key"],
        json!("advanced.logs.filter")
    );
    assert_eq!(account["diagnostics"][0]["line"], json!(2));
}

#[test]
fn the_scope_filter_and_a_scope_with_two_files() {
    let dir = config("filter");
    write(&dir, "settings.jsonc", "{}");
    write(&dir, "settings.toml", "");
    write(&dir, "profiles/work/settings.toml", "[composer\n");
    let settings = load(&dir);
    let application = report(&settings, ScopeFilter::parse("application"));
    assert_eq!(application.files.len(), 1);
    assert_eq!(application.files[0].name, "settings");
    assert_eq!(application.files[0].diagnostics[0].code, "two-files");
    let profiles = report(&settings, ScopeFilter::parse("profile"));
    assert_eq!(profiles.files.len(), 1);
    assert_eq!(profiles.files[0].name, "profiles/work/settings.toml");
    assert!(
        report(&settings, ScopeFilter::parse("policy"))
            .files
            .is_empty()
    );
    assert_eq!(ScopeFilter::parse("room"), None);
}
