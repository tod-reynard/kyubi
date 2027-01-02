// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The schema generator's rendering of the core's `permits` answer: which
//! section may set which key, and where only the empty set is allowed.

use kyubi_settings::schema::{SchemaFile, Slot, SlotPermit, plain_text, scope_schema};
use kyubi_settings::{Registry, SettingMeta};
use serde_json::{Value, json};

fn registry() -> Registry {
    Registry::collect().expect("the registered groups should form a registry")
}

/// The core's `permits` answer, as the store passes it.
fn table(meta: &SettingMeta, slot: Slot) -> SlotPermit {
    kyubi_settings::convert::file_permits(meta, slot)
}

fn schema(file: SchemaFile) -> Value {
    scope_schema(&registry(), file, &table).expect("the schema should generate")
}

fn valid(schema: &Value, instance: &Value) -> bool {
    jsonschema::validator_for(schema)
        .expect("the generated schema should compile")
        .is_valid(instance)
}

#[test]
fn every_schema_compiles_with_only_local_refs() {
    for file in [
        SchemaFile::Application,
        SchemaFile::Profile,
        SchemaFile::Account,
        SchemaFile::Policy,
    ] {
        let s = schema(file);
        assert!(jsonschema::validator_for(&s).is_ok(), "{file:?}");
        let text = s.to_string();
        assert!(!text.contains("$id"), "{file:?} has an $id");
        for (i, _) in text.match_indices("\"$ref\":\"") {
            let tail = text.get(i + 8..).unwrap_or_default();
            assert!(
                tail.starts_with("#/$defs/"),
                "{file:?} has a non-local $ref"
            );
        }
    }
}

#[test]
fn a_setting_validates_flat_nested_and_mixed() {
    let s = schema(SchemaFile::Application);
    for instance in [
        json!({ "privacy.activity.typing_notices": true }),
        json!({ "privacy": { "activity": { "typing_notices": true } } }),
        json!({ "privacy": { "activity.typing_notices": true } }),
        json!({ "$schema": "./schemas/application.schema.json", "advanced.logs.filter": "debug" }),
    ] {
        assert!(valid(&s, &instance), "{instance}");
    }
    for instance in [
        json!({ "privacy.activity.typing_notices": "yes" }),
        json!({ "privacy": { "activity": { "unknown": 1 } } }),
        json!({ "no.such.key": 1 }),
    ] {
        assert!(!valid(&s, &instance), "{instance}");
    }
}

#[test]
fn condition_blocks_hold_only_what_the_answer_permits() {
    let s = schema(SchemaFile::Application);
    assert!(valid(
        &s,
        &json!({ "[dm][encrypted]": { "writing.composer.send_key": "ctrl-enter" } })
    ));
    assert!(!valid(
        &s,
        &json!({ "[dm]": { "advanced.logs.filter": "debug" } })
    ));
    assert!(!valid(
        &s,
        &json!({ "[DM]": { "writing.composer.send_key": "enter" } })
    ));
}

/// A block of systems alone holds what the plain values may, and one that
/// asks for anything else does not, wherever it names the system.
#[test]
fn a_block_of_a_system_alone_holds_what_the_plain_values_may() {
    let application = schema(SchemaFile::Application);
    let broad = json!({ "advanced.logs.filter": "debug" });
    for key in [
        "[os=linux]",
        "[os=macos]",
        "[os=windows]",
        "[os=linux][os=macos]",
    ] {
        assert!(valid(&application, &json!({ key: broad })), "{key}");
        assert!(
            !valid(&application, &json!({ key: { "advanced.logs.filter": 3 } })),
            "{key}"
        );
    }
    for key in [
        "[dm][os=linux]",
        "[os=linux][dm]",
        "[os=linux][dm][os=macos]",
        "[os=macosx]",
        "[os]",
        "[os=]",
        "[os==linux]",
        "os=linux",
    ] {
        assert!(!valid(&application, &json!({ key: broad })), "{key}");
    }
    assert!(valid(
        &application,
        &json!({ "[dm][os=linux]": { "writing.composer.send_key": "enter" } })
    ));
    let account = schema(SchemaFile::Account);
    assert!(valid(
        &account,
        &json!({ "[os=macos]": { "accounts.names.tag": "W" } })
    ));
    assert!(!valid(&account, &json!({ "[os=macos]": broad })));
    let policy = schema(SchemaFile::Policy);
    assert!(!valid(&policy, &json!({ "[os=macos]": broad })));
}

#[test]
fn account_files_have_room_and_space_tables() {
    let s = schema(SchemaFile::Account);
    let ok = json!({
        "accounts.names.tag": "W",
        "rooms": { "!r:example.org": {
            "settings_parent": "!s:example.org",
            "writing.composer.send_key": "ctrl-enter",
            "grants.share_with": ["acct-1"],
            "[thread]": { "messages.timeline.show_membership_events": false }
        } },
        "spaces": { "!s:example.org": { "messages": { "timeline": { "show_membership_events": false } } } }
    });
    assert!(valid(&s, &ok));
    assert!(!valid(
        &s,
        &json!({ "rooms": { "!r:example.org": { "accounts.names.tag": "W" } } })
    ));
    assert!(!valid(
        &s,
        &json!({ "rooms": { "#alias:example.org": {} } })
    ));
    assert!(
        !valid(&s, &json!({ "advanced.logs.filter": "debug" })),
        "dropped where the answer says Never"
    );
}

#[test]
fn empty_only_renders_as_max_items_zero() {
    let s = schema(SchemaFile::Account);
    assert!(valid(&s, &json!({ "grants.share_with": [] })));
    assert!(!valid(&s, &json!({ "grants.share_with": ["acct-1"] })));
    let policy = schema(SchemaFile::Policy);
    assert!(!valid(&policy, &json!({ "grants.share_with": ["acct-1"] })));
    assert!(
        !valid(&policy, &json!({ "[dm]": {} })),
        "policy files hold plain values"
    );
}

#[test]
fn properties_carry_descriptions_and_metadata() {
    let s = schema(SchemaFile::Application);
    let mode = s
        .pointer("/properties/appearance.colours.mode")
        .expect("flat property");
    assert_eq!(mode.get("enum"), Some(&json!(["system", "light", "dark"])));
    assert_eq!(
        mode.pointer("/enumDescriptions/0"),
        Some(&json!(
            "Follow the operating system's light or dark setting."
        ))
    );
    assert_eq!(mode.get("default"), Some(&json!("system")));
    assert_eq!(mode.get("x-kyubi-max-scope"), Some(&json!("profile")));
    let nested = s
        .pointer("/properties/appearance/properties/colours/properties/mode")
        .expect("nested property");
    assert_eq!(nested, mode);

    let unstrippable = s
        .pointer("/properties/privacy.attachments.unstrippable")
        .expect("registered");
    assert_eq!(
        unstrippable.pointer("/x-kyubi-safe-order/safest-first"),
        Some(&json!(["refuse", "ask"]))
    );
    assert_eq!(
        unstrippable.get("x-kyubi-merge"),
        Some(&json!("tighten-only"))
    );
    let receipts = s
        .pointer("/properties/privacy.activity.read_receipts")
        .expect("registered");
    assert_eq!(receipts.get("x-kyubi-tags"), Some(&json!(["privacy"])));
}

#[test]
fn schemas_do_not_depend_on_anything_but_the_registry() {
    assert_eq!(schema(SchemaFile::Account), schema(SchemaFile::Account));
}

#[test]
fn plain_text_strips_markdown() {
    assert_eq!(
        plain_text("Use `a.b` and *this* [link](https://example.org)."),
        "Use a.b and this link."
    );
}

/// `kyubi config schema` writes the four scope schemas, and a second run
/// with nothing changed writes none of them.
#[test]
fn schemas_are_written_only_when_they_change() {
    let dir = std::env::temp_dir().join(format!("kyubi-schemas-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    let first = kyubi_settings::schema::write_schemas(&registry(), &dir)
        .expect("the schemas should be written");
    assert!(first.iter().all(|(_, changed)| *changed));
    let expected = [
        SchemaFile::Application,
        SchemaFile::Profile,
        SchemaFile::Account,
        SchemaFile::Policy,
    ]
    .map(|file| (file.file_name(), schema(file)));
    let theme = ("theme.schema.json", kyubi_settings::theme::theme_schema());
    let expected: Vec<_> = expected.into_iter().chain([theme]).collect();
    let names: Vec<_> = first.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, expected.iter().map(|(n, _)| *n).collect::<Vec<_>>());
    for (name, schema) in &expected {
        let text = std::fs::read_to_string(dir.join("schemas").join(name))
            .expect("the schema file exists");
        let value: Value = serde_json::from_str(&text).expect("it is JSON");
        assert_eq!(value, *schema);
    }
    let second = kyubi_settings::schema::write_schemas(&registry(), &dir)
        .expect("the schemas should be checked");
    assert!(second.iter().all(|(_, changed)| !*changed));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The four generated scope schemas, pinned as insta snapshots
/// (testing-and-automation.md, 6. Snapshot tests): output too large to write
/// by hand. Adding, removing or retyping a setting, or a change to what the
/// core permits where, is a snapshot diff the commit justifies. The defaults
/// that differ by platform are replaced by a marker first, so the snapshots
/// are the same on every CI runner.
#[test]
fn the_generated_schemas_are_pinned() {
    for (name, file) in [
        ("application", SchemaFile::Application),
        ("profile", SchemaFile::Profile),
        ("account", SchemaFile::Account),
        ("policy", SchemaFile::Policy),
    ] {
        let mut s = schema(file);
        let marked = platform_neutral(&mut s, "");
        let expected = match file {
            SchemaFile::Account => 0,
            SchemaFile::Application | SchemaFile::Profile => 6,
            SchemaFile::Policy => 3,
        };
        assert_eq!(
            marked, expected,
            "{name}: the platform default should be marked flat, under its group and nested, \
             in the plain values and in the block of a system"
        );
        let shortened = shorten_system_blocks(&mut s);
        let expected = match file {
            SchemaFile::Application | SchemaFile::Profile => 1,
            SchemaFile::Account => 3,
            SchemaFile::Policy => 0,
        };
        assert_eq!(shortened, expected, "{name}: the blocks for a system");
        insta::assert_json_snapshot!(name, s);
    }
}

/// Replaces the settings of each block for a system, which are those of the
/// section it is in, with the names of the few it leaves out. So a new
/// setting is one entry of the snapshot, and two branches that each add one
/// merge. Returns how many blocks it shortened.
fn shorten_system_blocks(value: &mut Value) -> usize {
    const SYSTEMS: &str = "^(\\[os=(linux|macos|windows)\\])+$";
    let Value::Object(map) = value else {
        return 0;
    };
    let above = map.get("properties").cloned().unwrap_or_default();
    let block = map
        .get_mut("patternProperties")
        .and_then(|blocks| blocks.get_mut(SYSTEMS))
        .and_then(|block| block.get_mut("properties"));
    let mut shortened = 0;
    if let Some(block) = block {
        let settings = block.as_object().expect("the block's settings");
        for (name, setting) in settings {
            assert_eq!(above.get(name), Some(setting), "{name} in a system's block");
        }
        let above = above.as_object().expect("the section's settings");
        let without: Vec<&String> = above
            .keys()
            .filter(|name| !settings.contains_key(*name))
            .collect();
        *block = json!({ "(as in the section)": { "without": without } });
        shortened = 1;
    }
    let inner = map.values_mut().map(shorten_system_blocks);
    shortened + inner.sum::<usize>()
}

/// The settings whose default depends on the platform kyubi was built for:
/// `privacy.screen_capture.exclude` is on by default on Windows alone (D42).
const PLATFORM_DEFAULTS: [&str; 1] = ["privacy.screen_capture.exclude"];

/// Replaces the default of every setting in [`PLATFORM_DEFAULTS`] with the
/// marker `"(platform)"`, however the schema spells its key: flat at the top
/// (`privacy.screen_capture.exclude`), dotted under a group
/// (`screen_capture.exclude` under `privacy`) or fully nested. `prefix` is
/// the dotted setting path of the object `value` sits at; only a step through
/// `properties` extends it, so condition blocks and `$defs` start from the
/// path they sit at. Returns how many defaults it replaced.
fn platform_neutral(value: &mut Value, prefix: &str) -> usize {
    let mut marked = 0;
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if key == "properties"
                    && let Value::Object(properties) = entry
                {
                    for (name, setting) in properties.iter_mut() {
                        let path = if prefix.is_empty() {
                            name.clone()
                        } else {
                            format!("{prefix}.{name}")
                        };
                        if PLATFORM_DEFAULTS.contains(&path.as_str())
                            && let Some(default) = setting.get_mut("default")
                        {
                            *default = json!("(platform)");
                            marked += 1;
                        }
                        marked += platform_neutral(setting, &path);
                    }
                } else {
                    marked += platform_neutral(entry, prefix);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                marked += platform_neutral(item, prefix);
            }
        }
        _ => {}
    }
    marked
}
