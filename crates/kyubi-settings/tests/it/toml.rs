// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! TOML: the round-trip property test and the adapter's fixed cases.

use std::fmt::Write as _;

use kyubi_settings::edit::{EditError, EditOp, SettingEdit};
use kyubi_settings::jsonc::PARSER_FAILED;
use kyubi_settings::read::{FileKind, Section, Table};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::tree::{Node, NodeValue};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::lossless::{
    self, KeyStyle, Layout, ModelSection, check_edit, edit_section, layout, model, nl, registry,
};
use crate::render::{Comments, style};

fn parse(text: &str) -> Result<Node, String> {
    kyubi_settings::toml::parse(text).map_err(|e| e.to_string())
}

fn apply(text: &str, edit: &SettingEdit) -> Result<String, String> {
    kyubi_settings::toml::edit(text, FileKind::Account, &registry(), edit)
        .map_err(|e| e.to_string())
}

fn quote(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare {
        key.to_owned()
    } else {
        Value::String(key.to_owned()).to_string()
    }
}

fn value(v: &Value, comments: &mut Comments<'_>, layout: &Layout, indent: &str) -> String {
    match v {
        Value::Array(items) if !items.is_empty() => {
            // A multi-line array with a comment inside, when one is due.
            match comments.take() {
                Some(c) => {
                    let nl = nl(layout);
                    let inner: Vec<String> = items
                        .iter()
                        .map(|i| format!("{indent}{}{}", layout.indent, i))
                        .collect();
                    format!("[ # {c}{nl}{},{nl}{indent}]", inner.join(&format!(",{nl}")))
                }
                None => format!(
                    "[{}]",
                    items
                        .iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }
        }
        Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{} = {}", quote(k), v))
                .collect();
            if inner.is_empty() {
                "{}".to_owned()
            } else {
                format!("{{ {} }}", inner.join(", "))
            }
        }
        other => other.to_string(),
    }
}

fn line(
    out: &mut String,
    key: &str,
    v: &Value,
    comments: &mut Comments<'_>,
    layout: &Layout,
    indent: &str,
) {
    let nl = nl(layout);
    if let Some(c) = comments.take() {
        write!(out, "{indent}# {c}{nl}").expect("writing to a String cannot fail");
    }
    write!(
        out,
        "{indent}{key} = {}",
        value(v, comments, layout, indent)
    )
    .expect("writing to a String cannot fail");
    if let Some(c) = comments.take() {
        write!(out, " # {c}").expect("writing to a String cannot fail");
    }
    out.push_str(nl);
}

fn header(out: &mut String, path: &[String], comments: &mut Comments<'_>, layout: &Layout) {
    let nl = nl(layout);
    out.push_str(nl);
    if let Some(c) = comments.take() {
        write!(out, "# {c}{nl}").expect("writing to a String cannot fail");
    }
    let keys: Vec<String> = path.iter().map(|k| quote(k)).collect();
    write!(out, "[{}]", keys.join(".")).expect("writing to a String cannot fail");
    if let Some(c) = comments.take() {
        write!(out, " # {c}").expect("writing to a String cannot fail");
    }
    out.push_str(nl);
}

fn dotted(key: &str) -> String {
    key.split('.').map(quote).collect::<Vec<_>>().join(".")
}

/// One `[table]`: its header path and its entries.
type TomlTable = (Vec<String>, Vec<(String, Value)>);

/// Renders the model as an account file in TOML. At the top level a flat
/// group is written as quoted keys and a nested one as `[group]` tables;
/// inside a block or a room table, nested keys are dotted.
pub(crate) fn render(model: &[ModelSection], layout: &Layout) -> String {
    let mut comments = Comments::new(layout);
    let mut root: Vec<(String, Value)> = Vec::new();
    // Each table: its header path, whether keys in it are written as given
    // (a top-level group) or need quoting, and its entries.
    let mut tables: Vec<TomlTable> = Vec::new();
    for (index, section) in model.iter().enumerate() {
        let mut path = match &section.table {
            Table::Top => Vec::new(),
            Table::Room(id) => vec!["rooms".to_owned(), id.clone()],
            Table::Space(id) => vec!["spaces".to_owned(), id.clone()],
        };
        if let Some(block) = &section.block {
            path.push(block.clone());
        }
        for (key, v) in &section.entries {
            let first = key.split('.').next().unwrap_or_default();
            let nested = style(layout, index, first) == KeyStyle::Nested;
            let (table, k) = match (path.is_empty(), nested) {
                (true, false) => {
                    root.push((quote(key), v.clone()));
                    continue;
                }
                (true, true) => {
                    let mut segments: Vec<String> = key.split('.').map(str::to_owned).collect();
                    let last = segments.pop().unwrap_or_default();
                    (segments, quote(&last))
                }
                (false, true) => (path.clone(), dotted(key)),
                (false, false) => (path.clone(), quote(key)),
            };
            match tables.iter_mut().find(|(p, _)| *p == table) {
                Some((_, list)) => list.push((k, v.clone())),
                None => tables.push((table, vec![(k, v.clone())])),
            }
        }
    }
    let nl = nl(layout);
    let mut out = String::new();
    if layout.bom {
        out.push('\u{feff}');
    }
    if let Some(c) = comments.take() {
        write!(out, "# {c}{nl}").expect("writing to a String cannot fail");
    }
    for (k, v) in &root {
        line(&mut out, k, v, &mut comments, layout, "");
    }
    for (path, entries) in &tables {
        header(&mut out, path, &mut comments, layout);
        for (k, v) in entries {
            line(&mut out, k, v, &mut comments, layout, layout.indent);
        }
    }
    if let Some(c) = comments.take() {
        write!(out, "{nl}# {c}").expect("writing to a String cannot fail");
    }
    if layout.final_newline {
        out.push_str(nl);
    }
    out
}

proptest! {
    #![proptest_config(lossless::config())]

    /// configuration.md's property test for TOML: random files with comments
    /// before keys and headers, after values and inside arrays, quoted, dotted
    /// and table-style keys, random formatting, then one to four Set and
    /// Remove edits, each checked against the lossless definition.
    #[test]
    fn toml_edits_are_lossless(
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
            text = check_edit(&text, &edit, parse, &apply, &["#"])?;
        }
    }
}

fn set(section: Section, key: &'static str, value: Value) -> SettingEdit {
    SettingEdit {
        section,
        key,
        op: EditOp::Set(value),
    }
}

#[test]
fn a_new_top_level_key_gets_its_group_table() {
    let text = "# settings\nadvanced.logs.filter = \"info\"\n";
    let new = apply(
        text,
        &set(
            Section::top(),
            "privacy.activity.typing_notices",
            json!(true),
        ),
    )
    .expect("edits");
    assert!(new.starts_with(text), "{new}");
    assert!(new.contains("[privacy.activity]"), "{new}");
}

#[test]
fn a_new_key_in_a_new_room_gets_the_room_table() {
    let section = Section {
        table: Table::Room("!r:example.org".to_owned()),
        condition: None,
    };
    let new = apply(
        "",
        &set(section, "writing.composer.send_key", json!("ctrl-enter")),
    )
    .expect("edits");
    assert!(new.contains("[rooms.\"!r:example.org\"]"), "{new}");
    assert!(!new.contains("[rooms]"), "{new}");
}

#[test]
fn a_value_keeps_its_trailing_comment() {
    let text = "[appearance.colours]\nmode = \"dark\" # mine\n";
    let new = apply(
        text,
        &set(Section::top(), "appearance.colours.mode", json!("light")),
    )
    .expect("edits");
    assert_eq!(new, "[appearance.colours]\nmode = \"light\" # mine\n");
}

#[test]
fn a_duplicated_setting_is_refused() {
    let text = "\"advanced.logs.filter\" = \"info\"\n[advanced.logs]\nfilter = \"warn\"\n";
    let result = kyubi_settings::toml::edit(
        text,
        FileKind::Account,
        &registry(),
        &set(Section::top(), "advanced.logs.filter", json!("debug")),
    );
    assert_eq!(result, Err(EditError::Duplicate));
}

#[test]
fn syntax_errors_are_refused() {
    let result = kyubi_settings::toml::edit(
        "[log\nfilter = 1",
        FileKind::Account,
        &registry(),
        &set(Section::top(), "advanced.logs.filter", json!("debug")),
    );
    assert_eq!(result, Err(EditError::Syntax));
}

#[test]
fn a_first_key_in_a_comment_only_file_goes_below_the_comments() {
    let edit = set(Section::top(), "accounts.names.tag", json!("W"));
    for (text, expected) in [
        (
            "#:schema ./x.json",
            "#:schema ./x.json\n[accounts.names]\ntag = \"W\"\n",
        ),
        (
            "#:schema ./x.json\r\n",
            "#:schema ./x.json\r\n[accounts.names]\r\ntag = \"W\"\r\n",
        ),
        ("# a\n\n# b", "# a\n\n# b\n[accounts.names]\ntag = \"W\"\n"),
    ] {
        assert_eq!(apply(text, &edit).expect("edits"), expected, "{text:?}");
    }
}

/// An inline table whose first entry is a dotted key of `parts` parts with
/// no value, then another bare key, then a table header: the shape on which
/// `toml_edit` 0.25.21 panicked from 81 parts on (toml-rs/toml#1273), as the
/// fuzz seeds `dotted-key-<parts>-parts-then-header` hold it.
fn dotted_key_then_header(parts: usize) -> String {
    format!("x = {{ {}, b }}\n[c]\n", vec!["a"; parts].join("."))
}

#[test]
fn a_dotted_key_at_the_recursion_limit_before_a_header_is_a_syntax_error() {
    for (parts, seed) in [
        (
            81,
            include_str!("../../../../fuzz/seeds/settings_toml/dotted-key-81-parts-then-header"),
        ),
        (
            80,
            include_str!("../../../../fuzz/seeds/settings_toml/dotted-key-80-parts-then-header"),
        ),
    ] {
        let text = dotted_key_then_header(parts);
        assert_eq!(text, seed, "the seed of {parts} parts");
        for error in [
            kyubi_settings::toml::parse(&text).map(drop),
            kyubi_settings::store::parse(&text, FileFormat::Toml).map(drop),
        ]
        .map(|result| result.expect_err("refused"))
        {
            assert_ne!(
                error.message, PARSER_FAILED,
                "toml_edit itself refuses {parts} parts"
            );
        }
    }
}

/// The inputs on which the nightly fuzz runs of 2026-12-16 and 2026-12-19
/// found `toml_edit` 0.25.21 panicking (`docs/check-ledger.md`).
#[test]
fn the_fuzzer_s_crashes_are_syntax_errors() {
    for (date, bytes) in [
        (
            "2026-12-16",
            &include_bytes!("../../../../fuzz/seeds/settings_toml/toml-edit-1273-crash-2026-12-16")
                [..],
        ),
        (
            "2026-12-19",
            &include_bytes!("../../../../fuzz/seeds/settings_toml/toml-edit-1273-crash-2026-12-19")
                [..],
        ),
    ] {
        let text = std::str::from_utf8(bytes).expect("UTF-8, so the fuzz target parsed it");
        for error in [
            kyubi_settings::toml::parse(text).map(drop),
            kyubi_settings::store::parse(text, FileFormat::Toml).map(drop),
        ]
        .map(|result| result.expect_err("refused"))
        {
            assert_ne!(
                error.message, PARSER_FAILED,
                "toml_edit itself refuses the crash of {date}"
            );
        }
    }
}

#[test]
fn a_header_after_a_long_dotted_key_keeps_its_key() {
    let text = format!("x = {{ {} = 1 }}\n[c]\nd = 2\n", ["a"; 40].join("."));
    let root = parse(&text).expect("parses");
    let NodeValue::Object(entries) = root.value else {
        panic!("the root is a table");
    };
    let keys: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["x", "c"]);
    let Some(NodeValue::Object(c)) = entries.get(1).map(|e| &e.value.value) else {
        panic!("`c` is a table");
    };
    assert_eq!(c.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["d"]);
}
