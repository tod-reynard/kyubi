// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSONC: the round-trip property test and the adapter's fixed cases.

use std::fmt::Write as _;

use kyubi_settings::edit::{EditError, EditOp, SettingEdit};
use kyubi_settings::read::{FileKind, Section, Table, normalise};
use kyubi_settings::tree::Node;
use proptest::prelude::*;
use serde_json::json;

use crate::lossless::{
    self, Layout, ModelSection, check_edit, edit_section, layout, model, nl, registry,
};
use crate::render::{Comments, Item, shape};

fn parse(text: &str) -> Result<Node, String> {
    kyubi_settings::jsonc::parse(text).map_err(|e| e.to_string())
}

fn apply(text: &str, edit: &SettingEdit) -> Result<String, String> {
    kyubi_settings::jsonc::edit(text, FileKind::Account, &registry(), edit)
        .map_err(|e| e.to_string())
}

fn scalar(value: &serde_json::Value, comments: &mut Comments<'_>) -> String {
    match value {
        serde_json::Value::Array(items) if !items.is_empty() => {
            let inner: Vec<String> = items.iter().map(ToString::to_string).collect();
            match comments.take() {
                Some(c) => format!("[/* {c} */ {}]", inner.join(", ")),
                None => format!("[{}]", inner.join(", ")),
            }
        }
        other => other.to_string(),
    }
}

fn object(
    items: &[(String, Item)],
    depth: usize,
    layout: &Layout,
    comments: &mut Comments<'_>,
) -> String {
    let nl = nl(layout);
    if items.is_empty() {
        return match comments.take() {
            Some(c) => format!("{{ /* {c} */ }}"),
            None => "{}".to_owned(),
        };
    }
    let inner = layout.indent.repeat(depth + 1);
    let mut out = format!("{{{nl}");
    for (i, (key, item)) in items.iter().enumerate() {
        if let Some(c) = comments.take() {
            write!(out, "{inner}// {c}{nl}").expect("writing to a String cannot fail");
        }
        out.push_str(&inner);
        if let Some(c) = comments.take() {
            write!(out, "/* {c} */ ").expect("writing to a String cannot fail");
        }
        out.push_str(&serde_json::Value::String(key.clone()).to_string());
        if let Some(c) = comments.take() {
            write!(out, " /* {c} */").expect("writing to a String cannot fail");
        }
        out.push_str(": ");
        match item {
            Item::Value(v) => out.push_str(&scalar(v, comments)),
            Item::Object(children) => out.push_str(&object(children, depth + 1, layout, comments)),
        }
        if i + 1 < items.len() || layout.trailing_commas {
            out.push(',');
        }
        if let Some(c) = comments.take() {
            write!(out, " // {c}").expect("writing to a String cannot fail");
        }
        out.push_str(nl);
    }
    out.push_str(&layout.indent.repeat(depth));
    out.push('}');
    out
}

/// One `rooms` or `spaces` table: its container, its ID and its entries.
type RoomTable = (String, String, Vec<(String, Item)>);

/// Renders the model as an account file in JSONC.
pub(crate) fn render(model: &[ModelSection], layout: &Layout) -> String {
    let mut comments = Comments::new(layout);
    let mut top: Vec<(String, Item)> = Vec::new();
    let mut tables: Vec<RoomTable> = Vec::new();
    for (index, section) in model.iter().enumerate() {
        if section.entries.is_empty() {
            continue;
        }
        let items = shape(index, section, layout);
        let (container, id) = match &section.table {
            Table::Top => (None, String::new()),
            Table::Room(id) => (Some("rooms"), id.clone()),
            Table::Space(id) => (Some("spaces"), id.clone()),
        };
        let target: &mut Vec<(String, Item)> = match container {
            None => &mut top,
            Some(name) => {
                let pos = tables.iter().position(|(n, i, _)| n == name && *i == id);
                let pos = pos.unwrap_or_else(|| {
                    tables.push((name.to_owned(), id.clone(), Vec::new()));
                    tables.len() - 1
                });
                &mut tables.get_mut(pos).expect("just pushed").2
            }
        };
        match &section.block {
            None => target.extend(items),
            Some(block) => target.push((block.clone(), Item::Object(items))),
        }
    }
    for name in ["rooms", "spaces"] {
        let rooms: Vec<(String, Item)> = tables
            .iter()
            .filter(|(n, _, _)| n == name)
            .map(|(_, id, items)| (id.clone(), Item::Object(items.clone())))
            .collect();
        if !rooms.is_empty() {
            top.push((name.to_owned(), Item::Object(rooms)));
        }
    }
    let nl = nl(layout);
    let mut text = String::new();
    if layout.bom {
        text.push('\u{feff}');
    }
    if let Some(c) = comments.take() {
        write!(text, "// {c}{nl}").expect("writing to a String cannot fail");
    }
    text.push_str(&object(&top, 0, layout, &mut comments));
    if let Some(c) = comments.take() {
        write!(text, "{nl}// {c}").expect("writing to a String cannot fail");
    }
    if layout.final_newline {
        text.push_str(nl);
    }
    text
}

proptest! {
    #![proptest_config(lossless::config())]

    /// configuration.md's property test for JSONC: random files with comments
    /// in every legal position and random formatting, then one to four Set
    /// and Remove edits, each checked against the lossless definition.
    #[test]
    fn jsonc_edits_are_lossless(
        model in model(),
        layout in layout(),
        edits in proptest::collection::vec(lossless::edit(), 1..=4),
    ) {
        let mut text = render(&model, &layout);
        for (section, key, value) in edits {
            let edit = SettingEdit {
                section: edit_section(section),
                key,
                op: value.map_or(EditOp::Remove, EditOp::Set),
            };
            text = check_edit(&text, &edit, parse, &apply, &["//", "/*"])?;
        }
    }
}

fn set(section: Section, key: &'static str, value: serde_json::Value) -> SettingEdit {
    SettingEdit {
        section,
        key,
        op: EditOp::Set(value),
    }
}

#[test]
fn spans_are_bytes_after_a_bom_and_non_ascii() {
    let text = "\u{feff}{ \"accounts.names.tag\": \"狐\", \"advanced.logs.filter\": \"info\" }";
    let root = parse(text).expect("parses");
    let entries = root.entries().expect("object");
    let second = entries.get(1).expect("two entries");
    assert_eq!(
        text.get(second.key_span.clone()),
        Some("\"advanced.logs.filter\"")
    );
}

#[test]
fn a_new_key_is_flat_and_keeps_crlf() {
    let text = "{\r\n  // keep\r\n  \"advanced.logs.filter\": \"info\"\r\n}\r\n";
    let new = apply(
        text,
        &set(
            Section::top(),
            "privacy.activity.typing_notices",
            json!(true),
        ),
    )
    .expect("edits");
    assert!(
        new.contains("\"privacy.activity.typing_notices\": true"),
        "{new}"
    );
    assert!(
        !new.replace("\r\n", "").contains('\n'),
        "a bare LF was written: {new:?}"
    );
}

#[test]
fn a_new_key_goes_into_its_existing_group_object() {
    let text = "{\n  \"privacy\": {\n    \"attachments\": { \"unstrippable\": \"ask\" }\n  }\n}\n";
    let new = apply(
        text,
        &set(
            Section::top(),
            "privacy.activity.typing_notices",
            json!(true),
        ),
    )
    .expect("edits");
    let root = parse(&new).expect("parses");
    let privacy = root.entries().and_then(|e| e.first()).expect("privacy");
    assert_eq!(privacy.key, "privacy");
    assert!(
        privacy
            .value
            .entries()
            .is_some_and(|e| e.iter().any(|e| e.key == "activity.typing_notices")),
        "{new}"
    );
}

#[test]
fn removing_the_last_key_removes_empty_containers_without_comments() {
    let text = "{\n  \"advanced.logs.filter\": \"info\",\n  \"rooms\": {\n    \"!r:example.org\": { \"writing.composer.send_key\": \"enter\" }\n  }\n}\n";
    let section = Section {
        table: Table::Room("!r:example.org".to_owned()),
        condition: None,
    };
    let edit = SettingEdit {
        section,
        key: "writing.composer.send_key",
        op: EditOp::Remove,
    };
    let new = apply(text, &edit).expect("edits");
    assert!(!new.contains("rooms"), "{new}");
    let kept = "{\n  \"rooms\": {\n    // mine\n    \"!r:example.org\": { \"writing.composer.send_key\": \"enter\" }\n  }\n}\n";
    let new = apply(kept, &edit).expect("edits");
    assert!(new.contains("// mine"), "{new}");
}

#[test]
fn a_duplicated_setting_is_refused() {
    let text =
        "{ \"advanced.logs.filter\": \"info\", \"advanced\": { \"logs.filter\": \"warn\" } }";
    let result = kyubi_settings::jsonc::edit(
        text,
        FileKind::Account,
        &registry(),
        &set(Section::top(), "advanced.logs.filter", json!("debug")),
    );
    assert_eq!(result, Err(EditError::Duplicate));
}

#[test]
fn syntax_errors_and_json5_extras_are_refused() {
    for text in [
        "{ \"advanced.logs.filter\": }",
        "{ 'advanced.logs.filter': \"info\" }",
        "{ log: 1 }",
        "{ \"a\": 0x10 }",
    ] {
        assert!(parse(text).is_err(), "{text}");
        let result = kyubi_settings::jsonc::edit(
            text,
            FileKind::Account,
            &registry(),
            &set(Section::top(), "advanced.logs.filter", json!("debug")),
        );
        assert_eq!(result, Err(EditError::Syntax), "{text}");
    }
}

#[test]
fn a_flat_key_into_a_map_setting_is_an_error_and_map_keys_stay_literal() {
    let text = r#"{ "messages.timeline.event_visibility": { "m.room.member": "hidden" }, "timeline.event_visibility.m.reaction": "shown" }"#;
    let root = parse(text).expect("parses");
    let read = normalise(&root, text, FileKind::Account, &registry());
    let values = read.top().expect("top");
    assert_eq!(
        values.get("messages.timeline.event_visibility"),
        Some(&json!({ "m.room.member": "hidden" }))
    );
    assert!(read.diagnostics.iter().any(|d| d.code == "unknown-key"));
}

#[test]
fn a_first_key_in_an_empty_or_comment_only_file() {
    let edit = set(Section::top(), "accounts.names.tag", json!("W"));
    for (text, expected) in [
        ("", "{\n  \"accounts.names.tag\": \"W\"\n}\n"),
        ("// x", "// x\n{\n  \"accounts.names.tag\": \"W\"\n}\n"),
        (
            "// x\n{ // y\n}",
            "// x\n{ // y\n  \"accounts.names.tag\": \"W\"\n}",
        ),
    ] {
        assert_eq!(apply(text, &edit).expect("edits"), expected, "{text:?}");
    }
}
