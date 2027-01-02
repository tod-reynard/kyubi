// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! YAML: the reader's fixed cases, and yaml-edit's observed output on the
//! inputs that decided Q8. yaml-edit 0.3.6 does not keep a file's
//! formatting when it replaces a value, so kyubi's YAML editor writes values
//! itself (D40; its tests are in `yaml_d40`). The `yaml_edit_*` tests pin
//! what the library does, for the record of Q8
//! ([research/yaml-lossless-editing.md](../../../../docs/research/yaml-lossless-editing.md)).

use std::str::FromStr;

use kyubi_settings::read::{FileKind, Section, Table, normalise};
use kyubi_settings::tree::NodeValue;
use serde_json::json;
use yaml_edit::{Document, ScalarValue, YamlNode, YamlValue};

use crate::lossless::registry;

fn read(text: &str) -> kyubi_settings::read::ReadFile {
    let parsed = kyubi_settings::yaml::parse(text).expect("parses");
    normalise(&parsed.root, text, FileKind::Account, &registry())
}

#[test]
fn bare_yaml_1_1_booleans_are_strings() {
    let read = read(
        "advanced.logs:\n  filter: on\nwriting.composer.send_key: yes\nprivacy.activity.typing_notices: true\n",
    );
    let top = read.top().expect("top");
    assert_eq!(top.get("advanced.logs.filter"), Some(&json!("on")));
    assert_eq!(top.get("writing.composer.send_key"), Some(&json!("yes")));
    assert_eq!(
        top.get("privacy.activity.typing_notices"),
        Some(&json!(true))
    );
}

#[test]
fn flat_nested_and_dotted_map_keys_read_as_in_the_other_formats() {
    let text = "privacy:\n  activity.typing_notices: true\nrooms:\n  \"!r:example.org\":\n    messages.timeline.event_visibility:\n      m.room.member: hidden\n";
    let read = read(text);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    assert_eq!(
        read.top()
            .and_then(|t| t.get("privacy.activity.typing_notices")),
        Some(&json!(true))
    );
    let room = Section {
        table: Table::Room("!r:example.org".to_owned()),
        condition: None,
    };
    assert_eq!(
        read.sections
            .get(&room)
            .and_then(|s| s.get("messages.timeline.event_visibility")),
        Some(&json!({ "m.room.member": "hidden" }))
    );
}

#[test]
fn anchors_aliases_and_merge_keys_are_read() {
    let text = "base: &b\n  send_key: ctrl-enter\nwriting.composer:\n  <<: *b\nprivacy.activity.typing_notices: &no false\nnotifications.messages.enabled: *no\n";
    let read = read(text);
    let top = read.top().expect("top");
    assert_eq!(
        top.get("writing.composer.send_key"),
        Some(&json!("ctrl-enter"))
    );
    assert_eq!(
        top.get("notifications.messages.enabled"),
        Some(&json!(false))
    );
}

#[test]
fn a_duplicate_key_and_a_key_without_value_are_diagnosed() {
    let read = read(
        "advanced.logs.filter: info\nadvanced.logs:\n  filter: warn\nappearance.colours.mode:\n",
    );
    let mut codes: Vec<&str> = read.diagnostics.iter().map(|d| d.code).collect();
    codes.sort_unstable();
    assert_eq!(codes, ["duplicate", "duplicate", "null"]);
}

#[test]
fn only_the_first_document_is_read_and_the_rest_is_reported() {
    let text = "advanced.logs.filter: info\n---\nadvanced.logs.filter: debug\n";
    let parsed = kyubi_settings::yaml::parse(text).expect("parses");
    let entries = parsed.root.entries().expect("mapping");
    assert!(
        matches!(&entries.first().expect("one").value.value, NodeValue::String(s) if s == "info")
    );
    let further = parsed.further_documents.expect("reported");
    assert!(
        text.get(further.range.start..)
            .is_some_and(|t| t.starts_with("advanced.logs.filter: debug"))
    );
}

#[test]
fn a_syntax_error_has_a_position() {
    let text = "advanced.logs:\n  filter: [unclosed\n";
    let error = kyubi_settings::yaml::parse(text).expect_err("does not parse");
    assert!(error.range.start > 0, "{error:?}");
}

#[test]
fn spans_are_bytes_after_a_bom_and_non_ascii() {
    let text = "\u{feff}accounts.names.tag: \"狐\"\nadvanced.logs.filter: info\n";
    let parsed = kyubi_settings::yaml::parse(text).expect("parses");
    let second = parsed
        .root
        .entries()
        .and_then(|e| e.get(1))
        .expect("two entries");
    assert_eq!(
        text.get(second.key_span.clone()),
        Some("advanced.logs.filter")
    );
}

fn sequence(items: &[&str]) -> YamlValue {
    YamlValue::Sequence(
        items
            .iter()
            .map(|s| YamlValue::from(ScalarValue::double_quoted(*s)))
            .collect(),
    )
}

fn replaced(before: &str, key: &str, value: impl yaml_edit::AsYaml, flow: bool) -> String {
    let doc = Document::from_str(before).expect("parses");
    let mapping = doc.as_mapping().expect("mapping");
    mapping
        .find_entry_by_key(key)
        .expect("entry")
        .set_value(value, flow);
    doc.to_string()
}

/// Q8, counterexample 1: replacing a block sequence re-indents its items to
/// two spaces in a file indented with four, against configuration.md's
/// rule that the indentation unit is kept.
#[test]
fn yaml_edit_reindents_a_replaced_block_sequence() {
    let before = "l:\n    - \"a\"\n    - \"b\"\nz: 1\n";
    assert_eq!(
        replaced(before, "l", sequence(&["c", "d"]), false),
        "l:\n  - \"c\"\n  - \"d\"\nz: 1\n"
    );
}

/// Q8, counterexample 2: a sequence parsed from text indented like the file
/// is re-indented the same way.
#[test]
fn yaml_edit_reindents_a_node_backed_block_sequence() {
    let before = "l:\n    - \"a\"\n    - \"b\"\nz: 1\n";
    let source = Document::from_str("- \"c\"\n- \"d\"\n").expect("parses");
    let node = YamlNode::Sequence(source.as_sequence().expect("sequence"));
    assert_eq!(
        replaced(before, "l", node, false),
        "l:\n  - \"c\"\n  - \"d\"\nz: 1\n"
    );
}

/// Q8, counterexample 3: an empty flow mapping set to a mapping becomes a
/// block mapping, and the space after the colon goes.
#[test]
fn yaml_edit_turns_a_flow_mapping_into_a_block() {
    let value = YamlValue::Mapping(
        std::iter::once((
            "k".to_owned(),
            YamlValue::from(ScalarValue::double_quoted("v")),
        ))
        .collect(),
    );
    assert_eq!(replaced("m: {}\n", "m", value, false), "m:\n  k: \"v\"\n");
}

/// What yaml-edit does keep, for the record: a scalar's trailing comment, a
/// comment line above a removed key, and CRLF on a new key.
#[test]
fn yaml_edit_keeps_scalar_comments_and_line_endings() {
    let doc = Document::from_str("a: 1 # c\n").expect("parses");
    doc.as_mapping().expect("mapping").set("a", 2);
    assert_eq!(doc.to_string(), "a: 2 # c\n");
    let doc = Document::from_str("a: 1\n# about b\nb: 2\nc: 3\n").expect("parses");
    doc.as_mapping().expect("mapping").remove("b");
    assert_eq!(doc.to_string(), "a: 1\n# about b\nc: 3\n");
    let doc = Document::from_str("a: 1\r\nb: 2\r\n").expect("parses");
    doc.as_mapping().expect("mapping").set("c", 3);
    assert_eq!(doc.to_string(), "a: 1\r\nb: 2\r\nc: 3\r\n");
}
