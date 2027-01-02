// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The write procedure: set and reset a setting at a chosen scope, through
//! the right file's adapter, confirmed against the core's `expected_after`
//! before the file is replaced
//! ([configuration.md, Write procedure](../../../docs/configuration.md#write-procedure)).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph, System};
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::edit::{EditError, EditOp};
use kyubi_settings::schema::{FileFormat, Refusal};
use kyubi_settings::store::{AccountInfo, Context, FileId, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use serde_json::{Value, json};

const R: &str = "!r:example.org";

fn config(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-write")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write_file(config: &Path, file: &str, text: &str) {
    let path = config.join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    std::fs::write(path, text).expect("the file is written");
}

fn read_file(config: &Path, file: &str) -> String {
    std::fs::read_to_string(config.join(file)).expect("the file reads")
}

fn load(config: &Path, new_file_format: FileFormat) -> Settings {
    let mut settings = Settings::load(Options {
        config: config.to_owned(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format,
    })
    .expect("the store loads");
    settings
        .open_accounts(Arc::new(MemoryVault::default()))
        .expect("the accounts open");
    settings.set_account(
        "acct-a",
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

fn set(target: Target, key: &str, value: Value) -> Edit {
    Edit {
        target,
        condition: None,
        key: key.to_owned(),
        op: EditOp::Set(value),
    }
}

fn reset(target: Target, key: &str) -> Edit {
    Edit {
        target,
        condition: None,
        key: key.to_owned(),
        op: EditOp::Remove,
    }
}

fn room() -> Target {
    Target::Room {
        account: "acct-a".to_owned(),
        room: R.to_owned(),
    }
}

fn in_room(settings: &Settings, key: &str, direct: bool) -> Value {
    let graph = SpaceGraph { rooms: Vec::new() };
    let facts = Facts {
        os: System::Linux,
        direct,
        encrypted: false,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    };
    settings
        .stack(&Context::Account {
            account: "acct-a",
            place: Place::Room {
                id: R,
                facts,
                graph: &graph,
            },
        })
        .expect("the stack builds")
        .get(key)
        .expect("resolves")
        .value
}

/// A room's setting is not the store's to write: its text goes back to the
/// account's actor, and no configuration file changes.
#[test]
fn a_rooms_settings_are_not_written_here() {
    let dir = config("room");
    let mut settings = load(&dir, FileFormat::Jsonc);
    assert!(matches!(
        settings.write(&set(
            room(),
            "writing.composer.send_key",
            json!("ctrl-enter")
        )),
        Err(WriteError::Sealed)
    ));
    assert!(!dir.join("accounts").exists());
}

/// A condition block in a YAML profile file.
#[test]
fn set_in_a_condition_block_of_a_yaml_file() {
    let dir = config("block");
    write_file(
        &dir,
        "profiles/default/settings.yaml",
        "# defaults\nadvanced.logs.filter: info\n",
    );
    let mut settings = load(&dir, FileFormat::Jsonc);
    let edit = Edit {
        condition: Some(vec!["dm".to_owned()]),
        ..set(
            Target::Profile("default".to_owned()),
            "notifications.messages.enabled",
            json!(false),
        )
    };
    settings.write(&edit).expect("writes");
    assert_eq!(
        in_room(&settings, "notifications.messages.enabled", true),
        json!(false)
    );
    assert_eq!(
        in_room(&settings, "notifications.messages.enabled", false),
        json!(true)
    );
    let text = read_file(&dir, "profiles/default/settings.yaml");
    assert!(
        text.starts_with("# defaults\nadvanced.logs.filter: info\n"),
        "{text}"
    );
}

/// A scope without a file gets one in the format for new files, with its
/// schema reference.
#[test]
fn a_missing_file_is_created_with_its_schema_reference() {
    let dir = config("create");
    let mut settings = load(&dir, FileFormat::Toml);
    settings
        .write(&set(
            Target::Application,
            "appearance.colours.mode",
            json!("dark"),
        ))
        .expect("writes");
    let text = read_file(&dir, "settings.toml");
    assert!(
        text.starts_with("#:schema ./schemas/application.schema.json\n"),
        "{text}"
    );
    let value = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("appearance.colours.mode")
        .expect("resolves")
        .value;
    assert_eq!(value, json!("dark"));
}

/// What the core's `permits` refuses is never written, and neither is a
/// value of the wrong type; a file with syntax errors is left alone.
#[test]
fn refused_edits_leave_the_file_alone() {
    let dir = config("refused");
    write_file(&dir, "accounts/acct-a/settings.jsonc", "{\n  // mine\n}\n");
    write_file(&dir, "settings.jsonc", "{ \"advanced.logs.filter\": ");
    let mut settings = load(&dir, FileFormat::Jsonc);
    assert!(matches!(
        settings.write(&set(room(), "advanced.logs.filter", json!("debug"))),
        Err(WriteError::NotPermitted(Refusal::MaxScope))
    ));
    assert!(matches!(
        settings.write(&set(
            Target::Account("acct-a".to_owned()),
            "grants.share_with",
            json!(["acct-b"])
        )),
        Err(WriteError::NotPermitted(Refusal::NonEmptyScope))
    ));
    assert!(matches!(
        settings.write(&set(room(), "writing.composer.send_key", json!(3))),
        Err(WriteError::Value(_))
    ));
    assert!(matches!(
        settings.write(&Edit {
            condition: Some(vec!["sunny".to_owned()]),
            ..set(room(), "writing.composer.send_key", json!("enter"))
        }),
        Err(WriteError::UnknownCondition)
    ));
    assert!(matches!(
        settings.write(&set(
            Target::Application,
            "advanced.logs.filter",
            json!("debug")
        )),
        Err(WriteError::Edit(EditError::Syntax))
    ));
    let account = settings
        .file(&FileId::Account("acct-a".to_owned()))
        .expect("known");
    assert_eq!(account.text, "{\n  // mine\n}\n");
    assert_eq!(
        read_file(&dir, "settings.jsonc"),
        "{ \"advanced.logs.filter\": "
    );
}

/// New files in JSONC and YAML, the other two formats.
#[test]
fn new_files_in_jsonc_and_yaml() {
    for (format, file, head) in [
        (
            FileFormat::Jsonc,
            "profiles/work/settings.jsonc",
            "{\n  \"$schema\": \"../../schemas/profile.schema.json\"",
        ),
        (
            FileFormat::Yaml,
            "profiles/work/settings.yaml",
            "# yaml-language-server: $schema=../../schemas/profile.schema.json\n",
        ),
    ] {
        let dir = config(&format!("new-{format:?}"));
        let mut settings = load(&dir, format);
        settings
            .write(&set(
                Target::Profile("work".to_owned()),
                "writing.composer.send_key",
                json!("ctrl-enter"),
            ))
            .expect("writes");
        let text = read_file(&dir, file);
        assert!(text.starts_with(head), "{text}");
        settings.reload().expect("reloads");
        let value = settings
            .stack(&Context::Window { profile: "work" })
            .expect("stack")
            .get("writing.composer.send_key")
            .expect("resolves")
            .value;
        assert_eq!(value, json!("ctrl-enter"), "{format:?}");
    }
}

/// A target that names no section kyubi writes, and a value the type
/// accepts but its schema bounds refuse, are refused before any text is
/// written.
#[test]
fn bad_targets_and_out_of_bounds_values_are_refused() {
    let dir = config("targets");
    let mut settings = load(&dir, FileFormat::Jsonc);
    for target in [
        Target::Profile("..".to_owned()),
        Target::Profile("Work".to_owned()),
        Target::Account("../escape".to_owned()),
        Target::Room {
            account: "acct-a".to_owned(),
            room: "#alias:example.org".to_owned(),
        },
    ] {
        assert!(matches!(
            settings.write(&set(target, "writing.composer.send_key", json!("enter"))),
            Err(WriteError::InvalidTarget)
        ));
    }
    assert!(matches!(
        settings.write(&Edit {
            condition: Some(vec!["dm".to_owned()]),
            ..set(
                Target::UserPolicy,
                "writing.composer.send_key",
                json!("enter")
            )
        }),
        Err(WriteError::InvalidTarget)
    ));
    // A marker tag has at most three characters.
    assert!(matches!(
        settings.write(&set(
            Target::Account("acct-a".to_owned()),
            "accounts.names.tag",
            json!("WORK")
        )),
        Err(WriteError::Invalid)
    ));
    assert!(
        std::fs::read_dir(&dir).expect("lists").next().is_none(),
        "nothing was written"
    );
}

/// A reset of a key the section does not set writes nothing: no file is
/// created for a scope without one, and an existing file is not rewritten.
#[test]
fn a_reset_of_an_unset_key_writes_nothing() {
    let dir = config("noop");
    let mut settings = load(&dir, FileFormat::Jsonc);
    settings
        .write(&reset(Target::Application, "writing.composer.send_key"))
        .expect("nothing to do");
    assert!(std::fs::read_dir(&dir).expect("lists").next().is_none());
    write_file(
        &dir,
        "settings.jsonc",
        "{ \"advanced.logs.filter\": \"info\" }",
    );
    settings.reload().expect("reloads");
    settings
        .write(&reset(Target::Application, "writing.composer.send_key"))
        .expect("nothing to do");
    assert_eq!(
        read_file(&dir, "settings.jsonc"),
        "{ \"advanced.logs.filter\": \"info\" }"
    );
}

/// D566. Vim's keys turned on by the settings of before are the `vim` preset
/// from the next start on, in every format, whatever else the file says; the
/// old settings are gone from it, and what it chooses later stays.
#[test]
fn the_old_settings_of_vims_keys_become_the_preset() {
    let vim = [
        (
            "settings.jsonc",
            "{\n  // Mine.\n  \"controls.keyboard.preset\": \"standard\",\n  \"keymap.modal\": \"vim\",\n  \"advanced.logs.filter\": \"warn\"\n}\n",
        ),
        (
            "settings.jsonc",
            "{ \"keymap\": { \"modal\": \"vim\", \"modal_scope\": \"composer_only\" }, \"advanced.logs.filter\": \"warn\" } // Mine.\n",
        ),
        (
            "settings.toml",
            "# Mine.\n[advanced.logs]\nfilter = \"warn\"\n\n[keymap]\nmodal = \"vim\"\nmodal_scope = \"everywhere\"\n",
        ),
        (
            "settings.yaml",
            "# Mine.\nadvanced.logs:\n  filter: warn\ncontrols.keyboard.preset: kyubi\nkeymap:\n  modal: vim\n",
        ),
    ];
    let value = |settings: &Settings, key: &str| {
        let context = Context::Window { profile: "default" };
        let stack = settings.stack(&context).expect("a stack");
        stack.get(key).expect("a value").value
    };
    for (at, (file, text)) in vim.into_iter().enumerate() {
        let config = config(&format!("old-vim-{at}"));
        write_file(&config, file, text);
        let mut settings = load(&config, FileFormat::Jsonc);
        assert!(settings.fold_old_keys().expect("folded"), "{file}");
        let after = read_file(&config, file);
        assert!(
            after.contains("Mine.") && !after.contains("modal"),
            "{after}"
        );
        assert_eq!(value(&settings, "controls.keyboard.preset"), json!("vim"));
        assert_eq!(value(&settings, "advanced.logs.filter"), json!("warn"));
        // The next start finds nothing to do, and another choice holds.
        let edit = set(
            Target::Application,
            "controls.keyboard.preset",
            json!("kyubi"),
        );
        settings.write(&edit).expect("chosen");
        let mut again = load(&config, FileFormat::Jsonc);
        assert!(!again.fold_old_keys().expect("nothing"), "{file}");
        assert_eq!(value(&again, "controls.keyboard.preset"), json!("kyubi"));
        let file = again.file(&FileId::Application).expect("the file");
        assert!(file.diagnostics.is_empty(), "{:?}", file.diagnostics);
    }
}

/// D566. Where Vim's keys were off, the old settings go and the preset stays
/// what it was. A file that does not parse is not touched, nor is one made.
#[test]
fn the_old_settings_go_where_vims_keys_were_off() {
    let config_of = config("old-none");
    let text = "[controls.keyboard]\npreset = \"standard\"\n\n[keymap]\nmodal = \"none\"\nmodal_scope = \"everywhere\"\n";
    write_file(&config_of, "settings.toml", text);
    let mut settings = load(&config_of, FileFormat::Jsonc);
    assert!(!settings.fold_old_keys().expect("folded"));
    assert_eq!(
        read_file(&config_of, "settings.toml"),
        "[controls.keyboard]\npreset = \"standard\"\n\n"
    );

    let broken = config("old-broken");
    let text = "[keymap]\nmodal = \"vim\"\nmodal_scope = \n";
    write_file(&broken, "settings.toml", text);
    let mut settings = load(&broken, FileFormat::Jsonc);
    let _why = settings
        .fold_old_keys()
        .expect_err("a file that is not read");
    assert_eq!(read_file(&broken, "settings.toml"), text);

    let empty = config("old-empty");
    let mut settings = load(&empty, FileFormat::Jsonc);
    assert!(!settings.fold_old_keys().expect("nothing"));
    assert!(
        std::fs::read_dir(&empty)
            .expect("a directory")
            .next()
            .is_none()
    );
}

/// A file may go on using a setting's former key: it is in force, with a
/// warning that names the new one. An edit changes the line where it stands,
/// and a reset takes it away, so that the old value never comes back from
/// under the new name.
#[test]
fn a_file_with_a_settings_old_name_keeps_working() {
    let files = [
        (
            "settings.jsonc",
            "{\n  \"appearance\": { \"focus_border\": \"dim\" }\n}\n",
        ),
        (
            "settings.jsonc",
            "{\n  \"appearance.focus_mark\": \"dim\" // a former key\n}\n",
        ),
        ("settings.toml", "[appearance]\nfocus_border = \"dim\"\n"),
        ("settings.yaml", "appearance:\n  focus_border: dim\n"),
    ];
    for (at, (file, text)) in files.into_iter().enumerate() {
        let config = config(&format!("old-name-{at}"));
        write_file(&config, file, text);
        let mut settings = load(&config, FileFormat::Toml);
        let mark = |settings: &Settings| {
            settings
                .stack(&Context::Window { profile: "default" })
                .expect("stack")
                .get("interface.panels.focus_mark")
                .expect("resolves")
                .value
        };
        assert_eq!(mark(&settings), json!("dim"), "{text}");
        let read = settings.file(&FileId::Application).expect("read");
        let codes: Vec<&str> = read.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, ["renamed"], "{text}");
        settings
            .write(&set(
                Target::Application,
                "interface.panels.focus_mark",
                json!("off"),
            ))
            .expect("it is set");
        assert_eq!(mark(&settings), json!("off"), "{text}");
        assert!(!read_file(&config, file).contains("dim"), "{text}");
        settings
            .write(&reset(Target::Application, "interface.panels.focus_mark"))
            .expect("it is reset");
        assert_eq!(mark(&settings), json!("room"), "{text}");
        assert!(!read_file(&config, file).contains("focus_"), "{text}");
    }
}
