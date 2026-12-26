// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A switch turned on under the key it had before `features.*` became
//! `labs.*` stays on
//! ([configuration.md, A renamed key](../../../../docs/configuration.md#a-renamed-key),
//! D651).

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_feature_api::feature_flag;
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::edit::EditOp;
use kyubi_settings::read::Severity;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, FileId, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const KEY: &str = "labs.bots";

feature_flag! {
    static BOTS_FLAG: bots {
        title: "Bots",
        description: "A test module by the name of a real one.",
        default: false,
        merge: Replace,
        restricted: false,
        tags: [Experimental],
    }
}

fn load(test: &str, file: &str, text: &str) -> (PathBuf, Settings) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-renamed")
        .join(test);
    let _absent = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory");
    std::fs::write(dir.join(file), text).expect("the file is written");
    let mut settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads");
    settings
        .open_accounts(Arc::new(MemoryVault::default()))
        .expect("the accounts open");
    let info = AccountInfo {
        profile: "work".to_owned(),
        network: NetworkPolicy::Direct,
    };
    settings.set_account(ACCT, info);
    (dir, settings)
}

fn value(settings: &Settings) -> Value {
    let account = Context::Account {
        account: ACCT,
        place: Place::Account,
    };
    let stack = settings.stack(&account).expect("a stack");
    stack.get(KEY).expect("the switch resolves").value
}

fn found(settings: &Settings) -> Vec<(&'static str, Severity)> {
    let file = settings.file(&FileId::Application).expect("read");
    let found = file.diagnostics.iter();
    found.map(|d| (d.code, d.severity)).collect()
}

/// However the file spells it, the value counts, and the file says what the
/// key is called now.
#[test]
fn the_former_key_still_counts() {
    assert_eq!(BOTS_FLAG.metas[0].key, KEY);
    for (test, file, text) in [
        ("flat", "settings.jsonc", r#"{ "features.bots": true }"#),
        (
            "nested",
            "settings.jsonc",
            r#"{ "features": { "bots": true } }"#,
        ),
        ("toml", "settings.toml", "[features]\nbots = true\n"),
        ("yaml", "settings.yaml", "features:\n  bots: true\n"),
    ] {
        let (_, settings) = load(test, file, text);
        assert_eq!(value(&settings), json!(true), "{test}");
        assert_eq!(found(&settings), [("renamed", Severity::Warning)], "{test}");
    }
    let (_, settings) = load("new", "settings.toml", "[labs]\nbots = true\n");
    assert_eq!(value(&settings), json!(true));
    assert_eq!(found(&settings), []);
}

/// Changing the setting changes the line that is there, and taking it back
/// removes that line: the former key never stays behind to bring the old
/// value back.
#[test]
fn a_change_goes_where_the_former_key_stands() {
    let (dir, mut settings) = load("change", "settings.toml", "[features]\nbots = true\n");
    let mut change = |op| {
        let edit = Edit {
            target: Target::Application,
            condition: None,
            key: KEY.to_owned(),
            op,
        };
        settings.write(&edit).expect("written");
        let text = std::fs::read_to_string(dir.join("settings.toml")).expect("the file");
        (value(&settings), text)
    };
    let (now, text) = change(EditOp::Set(json!(false)));
    assert_eq!(now, json!(false));
    assert_eq!(text, "[features]\nbots = false\n");
    let (now, text) = change(EditOp::Remove);
    assert_eq!(now, json!(false));
    assert!(!text.contains("bots"), "{text}");
}

/// Both keys at once are the setting given twice: none of them is used, as
/// for any other key, and the file says so.
#[test]
fn both_keys_are_one_setting_given_twice() {
    let text = "[features]\nbots = true\n[labs]\nbots = true\n";
    let (_, settings) = load("both", "settings.toml", text);
    assert_eq!(value(&settings), json!(false));
    let errors = found(&settings);
    let errors = errors.iter().filter(|(_, how)| *how == Severity::Error);
    assert_eq!(
        errors.map(|(code, _)| *code).collect::<Vec<_>>(),
        ["duplicate"; 2]
    );
}
