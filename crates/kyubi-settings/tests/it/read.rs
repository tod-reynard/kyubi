// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reading pipeline over parsed files: normalisation, the scope answer,
//! schema validation and per-key checks, with their diagnostics. The scope
//! answer is `kyubi-core`'s `permits`, as the store passes it.

use kyubi_settings::SettingMeta;
use kyubi_settings::read::{FileKind, ReadContext, Section, Severity, Table, read};
use kyubi_settings::schema::{SchemaFile, Slot, SlotPermit, scope_schema};
use serde_json::json;

use crate::lossless::registry;

/// The core's `permits` answer, which the store passes too.
fn table(meta: &SettingMeta, slot: Slot) -> SlotPermit {
    kyubi_settings::convert::file_permits(meta, slot)
}

fn read_jsonc(text: &str, kind: FileKind) -> kyubi_settings::read::ReadFile {
    let root = kyubi_settings::jsonc::parse(text).expect("parses");
    read_root(&root, text, kind)
}

/// The whole reading pipeline over a parsed file, with the scope schema
/// generated from the test table.
fn read_root(
    root: &kyubi_settings::tree::Node,
    text: &str,
    kind: FileKind,
) -> kyubi_settings::read::ReadFile {
    let registry = registry();
    let file = match kind {
        FileKind::Application => SchemaFile::Application,
        FileKind::Profile => SchemaFile::Profile,
        FileKind::Account => SchemaFile::Account,
        FileKind::Policy => SchemaFile::Policy,
    };
    let schema = scope_schema(&registry, file, &table).expect("schema");
    let validator = jsonschema::validator_for(&schema).expect("compiles");
    let cx = ReadContext {
        registry: &registry,
        permits: &table,
        validator: &validator,
    };
    read(root, text, kind, &cx)
}

fn codes(read: &kyubi_settings::read::ReadFile) -> Vec<&'static str> {
    read.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn flat_nested_and_mixed_keys_read_the_same() {
    for text in [
        r#"{ "privacy.activity.typing_notices": true }"#,
        r#"{ "privacy": { "activity": { "typing_notices": true } } }"#,
        r#"{ "privacy": { "activity.typing_notices": true } }"#,
    ] {
        let read = read_jsonc(text, FileKind::Application);
        assert!(
            read.diagnostics.is_empty(),
            "{text}: {:?}",
            read.diagnostics
        );
        assert_eq!(
            read.top()
                .and_then(|t| t.get("privacy.activity.typing_notices")),
            Some(&json!(true))
        );
    }
}

#[test]
fn a_duplicate_is_an_error_on_every_occurrence_and_unsets_the_key() {
    let read = read_jsonc(
        r#"{ "advanced.logs.filter": "info", "advanced": { "logs.filter": "warn" }, "appearance.colours.mode": "dark" }"#,
        FileKind::Application,
    );
    assert_eq!(codes(&read), ["duplicate", "duplicate"]);
    let top = read.top().expect("top");
    assert!(!top.contains_key("advanced.logs.filter"));
    assert_eq!(top.get("appearance.colours.mode"), Some(&json!("dark")));
}

#[test]
fn null_unknown_and_wrong_types_drop_only_their_key() {
    let read = read_jsonc(
        r#"{ "advanced.logs.filter": null, "no.such": 1, "appearance.colours.mode": "purple", "controls.keyboard.preset": "standard" }"#,
        FileKind::Application,
    );
    let mut got = codes(&read);
    got.sort_unstable();
    assert_eq!(got, ["null", "type", "unknown-key"]);
    let top = read.top().expect("top");
    assert_eq!(top.len(), 1);
    assert_eq!(
        top.get("controls.keyboard.preset"),
        Some(&json!("standard"))
    );
    let type_error = read
        .diagnostics
        .iter()
        .find(|d| d.code == "type")
        .expect("type");
    assert_eq!(type_error.key, Some("appearance.colours.mode"));
    assert_eq!(type_error.severity, Severity::Error);
    assert_eq!(type_error.start.line, 1);
}

#[test]
fn the_scope_answer_drops_keys_with_one_warning_each() {
    let text = r#"{
  "advanced.logs.filter": "debug",
  "[dm]": { "accounts.names.tag": "x", "writing.composer.send_key": "ctrl-enter" },
  "grants.share_with": ["acct-1"],
  "rooms": { "!r:example.org": { "grants.share_with": ["acct-1"], "accounts.names.tag": "W" } }
}"#;
    let read = read_jsonc(text, FileKind::Account);
    let mut got = codes(&read);
    got.sort_unstable();
    assert_eq!(
        got,
        [
            "condition-content",
            "max-scope",
            "max-scope",
            "nonempty-scope"
        ]
    );
    let room = Section {
        table: Table::Room("!r:example.org".to_owned()),
        condition: None,
    };
    assert_eq!(
        read.sections
            .get(&room)
            .and_then(|s| s.get("grants.share_with")),
        Some(&json!(["acct-1"]))
    );
    let dm = Section {
        table: Table::Top,
        condition: Some(vec!["dm".to_owned()]),
    };
    assert_eq!(
        read.sections.get(&dm).map(std::collections::BTreeMap::len),
        Some(1)
    );
}

#[test]
fn condition_blocks_are_normalised_and_duplicates_cancel() {
    let read = read_jsonc(
        r#"{ "[encrypted][dm]": { "writing.composer.send_key": "enter" }, "[dm][encrypted]": { "writing.composer.send_key": "ctrl-enter" }, "[thread]": { "writing.composer.send_key": "enter" } }"#,
        FileKind::Application,
    );
    assert_eq!(codes(&read), ["duplicate", "duplicate"]);
    let thread = Section {
        table: Table::Top,
        condition: Some(vec!["thread".to_owned()]),
    };
    assert!(read.sections.contains_key(&thread));
    assert_eq!(read.sections.len(), 1);
}

#[test]
fn reserved_keys_and_aliases_are_diagnosed() {
    let read = read_jsonc(
        r##"{ "rooms": { "#alias:example.org": {} }, "extends": "x", "$schema": "./schemas/account.schema.json" }"##,
        FileKind::Account,
    );
    assert_eq!(codes(&read), ["alias-key", "reserved-key"]);
    let profile = read_jsonc(
        r#"{ "extends": "private", "[dm]": { "writing.composer.send_key": "enter" } }"#,
        FileKind::Profile,
    );
    assert!(profile.diagnostics.is_empty(), "{:?}", profile.diagnostics);
    assert_eq!(profile.extends.as_deref(), Some("private"));
    let policy = read_jsonc(r#"{ "[dm]": {} }"#, FileKind::Policy);
    assert_eq!(codes(&policy), ["reserved-key"]);
}

#[test]
fn settings_parent_is_read_per_table() {
    let read = read_jsonc(
        r#"{ "rooms": { "!r:example.org": { "settings_parent": "!s:example.org" } } }"#,
        FileKind::Account,
    );
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    assert_eq!(
        read.settings_parents
            .get(&Table::Room("!r:example.org".to_owned()))
            .map(String::as_str),
        Some("!s:example.org")
    );
}

#[test]
fn diagnostics_have_lines_and_character_columns() {
    let read = read_jsonc(
        "{\n  \"accounts.names.tag\": \"狐\", \"no.such\": 1\n}",
        FileKind::Account,
    );
    let d = read.diagnostics.first().expect("one");
    assert_eq!(d.code, "unknown-key");
    // Column 30 in characters; in bytes it would be 32, after the three bytes of 狐.
    assert_eq!((d.start.line, d.start.column), (2, 30));
}

/// A file from before D140 that still sets `accounts.marker_color` loads:
/// the removed key draws the `unknown-key` warning alone, and the tag
/// beside it is read.
#[test]
fn a_removed_marker_colour_is_an_unknown_key() {
    let read = read_jsonc(
        "{\n  \"accounts.marker_color\": \"teal\",\n  \"accounts.names.tag\": \"W\"\n}",
        FileKind::Account,
    );
    let found: Vec<(&str, Severity)> = read
        .diagnostics
        .iter()
        .map(|d| (d.code, d.severity))
        .collect();
    assert_eq!(found, [("unknown-key", Severity::Warning)]);
    assert_eq!(
        read.top().and_then(|top| top.get("accounts.names.tag")),
        Some(&json!("W"))
    );
}

/// A file from before D583 that still sets
/// `privacy.attachments.keep_filenames` loads, whichever way it is written:
/// the key draws a warning, everything beside it is read, and files go under
/// neutral names.
#[test]
fn a_removed_choice_to_keep_file_names_is_an_unknown_key() {
    for text in [
        r#"{ "privacy.attachments.keep_filenames": true, "privacy.attachments.strip": false }"#,
        r#"{ "privacy": { "attachments": { "keep_filenames": true, "strip": false } } }"#,
    ] {
        let read = read_jsonc(text, FileKind::Account);
        let found: Vec<(&str, Severity)> = read
            .diagnostics
            .iter()
            .map(|d| (d.code, d.severity))
            .collect();
        assert_eq!(found, [("unknown-key", Severity::Warning)], "{text}");
        let top = read.top().expect("the file is read");
        assert_eq!(top.get("privacy.attachments.strip"), Some(&json!(false)));
        assert_eq!(top.get("privacy.attachments.filename_mode"), None);
    }
}

#[test]
fn new_files_reference_their_schema_relative_to_themselves() {
    use kyubi_settings::edit::{EditOp, SettingEdit};
    use kyubi_settings::schema::{FileFormat, new_file};

    assert_eq!(
        new_file(SchemaFile::Application, FileFormat::Jsonc),
        "{\n  \"$schema\": \"./schemas/application.schema.json\"\n}\n"
    );
    assert_eq!(
        new_file(SchemaFile::Profile, FileFormat::Toml),
        "#:schema ../../schemas/profile.schema.json\n\n"
    );
    assert_eq!(
        new_file(SchemaFile::Account, FileFormat::Yaml),
        "# yaml-language-server: $schema=../../schemas/account.schema.json\n"
    );
    assert_eq!(
        new_file(SchemaFile::Policy, FileFormat::Jsonc)
            .matches("./schemas/policy.schema.json")
            .count(),
        1
    );

    // A new file reads clean, and the first edit keeps the reference.
    let edit = SettingEdit {
        section: Section::top(),
        key: "accounts.names.tag",
        op: EditOp::Set(json!("W")),
    };
    let jsonc = new_file(SchemaFile::Account, FileFormat::Jsonc);
    let fresh = read_jsonc(&jsonc, FileKind::Account);
    assert!(fresh.diagnostics.is_empty(), "{:?}", fresh.diagnostics);
    let edited =
        kyubi_settings::jsonc::edit(&jsonc, FileKind::Account, &registry(), &edit).expect("edits");
    assert!(
        edited.contains("\"$schema\": \"../../schemas/account.schema.json\""),
        "{edited}"
    );
    let read = read_jsonc(&edited, FileKind::Account);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let toml = new_file(SchemaFile::Account, FileFormat::Toml);
    let edited =
        kyubi_settings::toml::edit(&toml, FileKind::Account, &registry(), &edit).expect("edits");
    assert!(
        edited.starts_with("#:schema ../../schemas/account.schema.json\n\n"),
        "{edited}"
    );
}

#[test]
fn toml_and_yaml_files_go_through_the_same_pipeline_with_positions() {
    let toml =
        "[accounts.names]\ntag = 3\n\n[rooms.\"!r:example.org\"]\naccounts.names.tag = \"W\"\n";
    let root = kyubi_settings::toml::parse(toml).expect("parses");
    let read = read_root(&root, toml, FileKind::Account);
    let mut found: Vec<(&str, usize, usize)> = read
        .diagnostics
        .iter()
        .map(|d| (d.code, d.start.line, d.start.column))
        .collect();
    found.sort_unstable();
    // `tag = 3` is not a string; the marker tag may not be set in a
    // room. A dotted key is reported at its last segment.
    assert_eq!(found, [("max-scope", 5, 16), ("type", 2, 7)]);

    let yaml = "accounts:\n  names:\n    tag: 3\nrooms:\n  \"!r:example.org\":\n    accounts.names.tag: W\n";
    let parsed = kyubi_settings::yaml::parse(yaml).expect("parses");
    let read = read_root(&parsed.root, yaml, FileKind::Account);
    let mut found: Vec<(&str, usize, usize)> = read
        .diagnostics
        .iter()
        .map(|d| (d.code, d.start.line, d.start.column))
        .collect();
    found.sort_unstable();
    assert_eq!(found, [("max-scope", 6, 5), ("type", 3, 10)]);
}
