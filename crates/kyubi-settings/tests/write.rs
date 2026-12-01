// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The write procedure: set and reset a setting at a chosen scope, through
//! the right file's adapter, confirmed against the core's `expected_after`
//! before the file is replaced
//! ([configuration.md, Write procedure](../../../docs/configuration.md#write-procedure)).

use std::path::{Path, PathBuf};

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph};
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

/// A set and a reset in a room table of a TOML account file: the store
/// resolves the new value at once, and the reset takes the file back to
/// what it was.
#[test]
fn set_and_reset_in_a_room_table() {
    let dir = config("room");
    let original = "# my account\n[composer]\nsend_key = \"enter\" # mine\n";
    write_file(&dir, "accounts/acct-a/settings.toml", original);
    let mut settings = load(&dir, FileFormat::Jsonc);
    settings
        .write(&set(room(), "composer.send_key", json!("ctrl-enter")))
        .expect("writes");
    assert_eq!(
        in_room(&settings, "composer.send_key", false),
        json!("ctrl-enter")
    );
    let text = read_file(&dir, "accounts/acct-a/settings.toml");
    assert!(text.starts_with(original), "{text}");
    assert!(
        settings
            .own_write(&FileId::Account("acct-a".to_owned()))
            .is_some()
    );
    settings
        .write(&reset(room(), "composer.send_key"))
        .expect("resets");
    assert_eq!(
        in_room(&settings, "composer.send_key", false),
        json!("enter")
    );
    // The table's lines go; the blank line the TOML adapter put before the
    // new table stays.
    assert_eq!(
        read_file(&dir, "accounts/acct-a/settings.toml"),
        format!("{original}\n")
    );
}

/// A condition block in a YAML profile file.
#[test]
fn set_in_a_condition_block_of_a_yaml_file() {
    let dir = config("block");
    write_file(
        &dir,
        "profiles/default/settings.yaml",
        "# defaults\nlog.filter: info\n",
    );
    let mut settings = load(&dir, FileFormat::Jsonc);
    let edit = Edit {
        condition: Some(vec!["dm".to_owned()]),
        ..set(
            Target::Profile("default".to_owned()),
            "notifications.enabled",
            json!(false),
        )
    };
    settings.write(&edit).expect("writes");
    assert_eq!(
        in_room(&settings, "notifications.enabled", true),
        json!(false)
    );
    assert_eq!(
        in_room(&settings, "notifications.enabled", false),
        json!(true)
    );
    let text = read_file(&dir, "profiles/default/settings.yaml");
    assert!(text.starts_with("# defaults\nlog.filter: info\n"), "{text}");
}

/// A scope without a file gets one in the format for new files, with its
/// schema reference.
#[test]
fn a_missing_file_is_created_with_its_schema_reference() {
    let dir = config("create");
    let mut settings = load(&dir, FileFormat::Toml);
    settings
        .write(&set(Target::Application, "appearance.mode", json!("dark")))
        .expect("writes");
    let text = read_file(&dir, "settings.toml");
    assert!(
        text.starts_with("#:schema ./schemas/application.schema.json\n"),
        "{text}"
    );
    let value = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("appearance.mode")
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
    write_file(&dir, "settings.jsonc", "{ \"log.filter\": ");
    let mut settings = load(&dir, FileFormat::Jsonc);
    assert!(matches!(
        settings.write(&set(room(), "log.filter", json!("debug"))),
        Err(WriteError::NotPermitted(Refusal::MaxScope))
    ));
    assert!(matches!(
        settings.write(&set(
            Target::Account("acct-a".to_owned()),
            "key_share.share_with",
            json!(["acct-b"])
        )),
        Err(WriteError::NotPermitted(Refusal::NonEmptyScope))
    ));
    assert!(matches!(
        settings.write(&set(room(), "composer.send_key", json!(3))),
        Err(WriteError::Value(_))
    ));
    assert!(matches!(
        settings.write(&Edit {
            condition: Some(vec!["sunny".to_owned()]),
            ..set(room(), "composer.send_key", json!("enter"))
        }),
        Err(WriteError::UnknownCondition)
    ));
    assert!(matches!(
        settings.write(&set(Target::Application, "log.filter", json!("debug"))),
        Err(WriteError::Edit(EditError::Syntax))
    ));
    assert_eq!(
        read_file(&dir, "accounts/acct-a/settings.jsonc"),
        "{\n  // mine\n}\n"
    );
    assert_eq!(read_file(&dir, "settings.jsonc"), "{ \"log.filter\": ");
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
                "composer.send_key",
                json!("ctrl-enter"),
            ))
            .expect("writes");
        let text = read_file(&dir, file);
        assert!(text.starts_with(head), "{text}");
        settings.reload().expect("reloads");
        let value = settings
            .stack(&Context::Window { profile: "work" })
            .expect("stack")
            .get("composer.send_key")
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
            settings.write(&set(target, "composer.send_key", json!("enter"))),
            Err(WriteError::InvalidTarget)
        ));
    }
    assert!(matches!(
        settings.write(&Edit {
            condition: Some(vec!["dm".to_owned()]),
            ..set(Target::UserPolicy, "composer.send_key", json!("enter"))
        }),
        Err(WriteError::InvalidTarget)
    ));
    // A marker tag has at most three characters.
    assert!(matches!(
        settings.write(&set(
            Target::Account("acct-a".to_owned()),
            "accounts.marker_tag",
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
        .write(&reset(Target::Application, "composer.send_key"))
        .expect("nothing to do");
    assert!(std::fs::read_dir(&dir).expect("lists").next().is_none());
    write_file(&dir, "settings.jsonc", "{ \"log.filter\": \"info\" }");
    settings.reload().expect("reloads");
    settings
        .write(&reset(Target::Application, "composer.send_key"))
        .expect("nothing to do");
    assert_eq!(settings.own_write(&FileId::Application), None);
    assert_eq!(
        read_file(&dir, "settings.jsonc"),
        "{ \"log.filter\": \"info\" }"
    );
}
