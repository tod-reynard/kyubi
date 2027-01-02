// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files that hold a setting under a key it had before (D1191). The former
//! keys here are on purpose: `scripts/setting_keys.py` leaves this file
//! alone.

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_settings::accounts::{AccountVault as _, Held, MemoryVault, SealedText};
use kyubi_settings::edit::EditOp;
use kyubi_settings::schema::{FileFormat, TextOf};
use kyubi_settings::store::{AccountInfo, Context, FileId, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const TOR: &str = "network.tor.required";
const TAG: &str = "accounts.names.tag";

fn load(test: &str, files: &[(&str, &str)], vault: Arc<MemoryVault>) -> Settings {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-former-keys")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("directories");
        std::fs::write(path, text).expect("the file is written");
    }
    let mut settings = Settings::load(Options {
        config: dir,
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
    let info = AccountInfo {
        profile: "default".to_owned(),
        network: NetworkPolicy::Direct,
    };
    settings.set_account(ACCT, info);
    settings.open_accounts(vault).expect("it opens");
    settings
}

fn value(settings: &Settings, key: &str) -> Value {
    let cx = Context::Account {
        account: ACCT,
        place: Place::Account,
    };
    let stack = settings.stack(&cx).expect("a stack");
    stack.get(key).expect("resolves").value
}

/// A file that required Tor still does, however it says so and in whichever
/// file, and so does one whose former key or group cannot be read.
#[test]
fn a_former_key_still_requires_tor() {
    for (at, text) in [
        r#""network.require_tor": true"#,
        r#""network": { "require_tor": true }"#,
        r#""network.require_tor": "true""#,
        r#""network.require_tor": null"#,
        r#""network.require_tor": false, "network.tor.required": false"#,
        r#""network": 3"#,
    ]
    .into_iter()
    .enumerate()
    {
        for file in [
            "settings.jsonc",
            "profiles/default/settings.jsonc",
            "policy.jsonc",
        ] {
            let text = format!("{{ {text} }}");
            let name = format!("tor-{at}-{}", file.replace('/', "-"));
            let settings = load(&name, &[(file, &text)], Arc::default());
            assert_eq!(value(&settings, TOR), json!(true), "{file}: {text}");
        }
    }
    let off = r#"{ "network.require_tor": false }"#;
    let settings = load("tor-off", &[("settings.jsonc", off)], Arc::default());
    assert_eq!(value(&settings, TOR), json!(false));
}

/// A former group that is no table costs each of its settings its value: the
/// safest one counts.
#[test]
fn a_former_group_that_cannot_be_read_counts_as_the_safest() {
    for (test, text, key, safest) in [
        (
            "group-encryption",
            r#"{ "encryption": true }"#,
            "security.encryption.receive_from",
            json!("cross-signed"),
        ),
        (
            "group-receipts",
            r#"{ "privacy": { "receipts": 3 } }"#,
            "privacy.activity.read_receipts",
            json!("none"),
        ),
    ] {
        let settings = load(test, &[("settings.jsonc", text)], Arc::default());
        assert_eq!(value(&settings, key), safest, "{text}");
    }
}

/// What is sealed beside an account's text under a former key is changed and
/// reset there, in a condition block too: the old value never comes back.
#[test]
fn a_former_key_beside_an_accounts_text_is_changed_and_reset() {
    for condition in [None, Some(vec!["os=linux".to_owned()])] {
        for op in [EditOp::Set(json!("W")), EditOp::Remove] {
            let vault = Arc::new(MemoryVault::default());
            let mut sealed = SealedText::new(FileFormat::Jsonc, "{}");
            let old = [
                ("accounts.marker_tag".to_owned(), json!("ME")),
                ("privacy.device_name".to_owned(), json!("den")),
            ];
            sealed
                .kept
                .insert(condition.clone(), old.into_iter().collect());
            vault.put(ACCT, Held::Text(sealed));
            let mut settings = load("beside", &[], Arc::clone(&vault));
            settings.set_system(kyubi_core::settings::System::Linux);
            assert_eq!(value(&settings, TAG), json!("ME"));
            let edit = Edit {
                target: Target::Account(ACCT.to_owned()),
                condition: None,
                key: TAG.to_owned(),
                op: op.clone(),
            };
            settings.write(&edit).expect("it is written");
            let want = if op == EditOp::Remove { "" } else { "W" };
            assert_eq!(value(&settings, TAG), json!(want), "{condition:?}");
            assert_eq!(value(&settings, "accounts.names.device"), json!("den"));
            let Held::Text(held) = vault.read(ACCT) else {
                panic!("the account's settings are held");
            };
            assert!(!held.document().contains("ME"));
        }
    }
}

/// A file with former keys, one of them for a map, is converted, and a line
/// with one in an edited text is not called without effect.
#[test]
fn a_former_key_is_converted_and_checked_as_the_new_one() {
    let text = r#"{ "timeline.event_visibility": { "m.room.topic": "hidden" } }"#;
    let mut settings = load("convert", &[("settings.jsonc", text)], Arc::default());
    settings
        .reformat(&FileId::Application, FileFormat::Toml)
        .expect("it is converted");
    let shown = value(&settings, "messages.timeline.event_visibility");
    assert_eq!(shown["m.room.topic"], json!("hidden"));
    let check = settings
        .check_text(
            TextOf::Account,
            FileFormat::Jsonc,
            r#"{ "composer.markdown": false }"#,
        )
        .expect("checked");
    assert_eq!(check, kyubi_settings::text::TextCheck::default());
}
