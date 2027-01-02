// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! YAML: the editor's property test under D40's guarantee, and its fixed
//! cases
//! ([configuration.md, Property tests and the YAML fallback](../../../../docs/configuration.md#property-tests-and-the-yaml-fallback)).
//!
//! D40 guarantees that re-reading gives exactly the expected values and that
//! every byte outside the edited entry is unchanged, comments included. It
//! does not guarantee the edited value's style; where the editor keeps the
//! file's indentation unit anyway, the test checks that too.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::Range;

use kyubi_settings::edit::{EditError, EditOp, SettingEdit};
use kyubi_settings::read::{FileKind, ReadFile, Section, Table, normalise};
use kyubi_settings::tree::{Entry, Node};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::lossless::{
    self, KEYS, KeyStyle, Layout, ModelSection, edit_section, expected, inserted_only, kept,
    layout, nl, registry, value_for, values,
};
use crate::render::{Comments, Item, shape};

fn parse(text: &str) -> Result<Node, String> {
    let parsed = kyubi_settings::yaml::parse(text).map_err(|e| e.to_string())?;
    match parsed.further_documents {
        Some(e) => Err(e.message),
        None => Ok(parsed.root),
    }
}

fn read(text: &str) -> ReadFile {
    let root = parse(text).expect("parses");
    normalise(&root, text, FileKind::Account, &registry())
}

fn apply(text: &str, edit: &SettingEdit) -> Result<String, EditError> {
    kyubi_settings::yaml::edit(text, FileKind::Account, &registry(), edit)
}

/// Strings YAML reads as something else, or cannot write plain.
const HAZARDS: [&str; 22] = [
    "on",
    "no",
    "Yes",
    "true",
    "null",
    "1",
    "0x1F",
    "~",
    "-",
    ":",
    "#",
    "*a",
    "&a",
    "!x",
    "[",
    "",
    "a: b",
    "x #y",
    "'q'",
    "\"",
    "é",
    "tab\there",
];

/// Words a plain scalar must not be.
const RESERVED: [&str; 9] = ["on", "no", "true", "null", "yes", "off", "false", "y", "n"];

/// A value for a key, with YAML's hazard strings wherever a string goes.
fn yaml_value_for(key: &'static str) -> BoxedStrategy<Value> {
    let hazard = || proptest::sample::select(HAZARDS.to_vec());
    match key {
        "advanced.logs.filter" | "accounts.names.tag" => {
            prop_oneof![value_for(key), hazard().prop_map(|s| json!(s))].boxed()
        }
        "writing.spelling.languages" => {
            proptest::collection::vec(prop_oneof![Just("en-GB"), hazard()], 0..=3)
                .prop_map(|v| json!(v))
                .boxed()
        }
        "messages.timeline.event_visibility" => proptest::collection::btree_map(
            prop_oneof![Just("m.room.member"), Just("org.example.x"), hazard()],
            prop_oneof![Just("shown"), Just("collapsed"), Just("hidden")],
            0..=2,
        )
        .prop_map(|m| json!(m))
        .boxed(),
        _ => value_for(key),
    }
}

fn yaml_entries() -> impl Strategy<Value = Vec<(&'static str, Value)>> {
    proptest::sample::subsequence(KEYS.to_vec(), 0..=5).prop_flat_map(|keys| {
        keys.into_iter()
            .map(|k| yaml_value_for(k).prop_map(move |v| (k, v)))
            .collect::<Vec<_>>()
    })
}

/// The sections of `lossless::model`, with YAML's value pool.
fn yaml_model() -> impl Strategy<Value = Vec<ModelSection>> {
    (
        yaml_entries(),
        yaml_entries(),
        yaml_entries(),
        yaml_entries(),
        yaml_entries(),
        any::<bool>(),
    )
        .prop_map(|(top, block, room, room_block, space, swapped)| {
            let room_id = "!room:example.org".to_owned();
            let section = |table, block: Option<&str>, entries| ModelSection {
                table,
                block: block.map(str::to_owned),
                entries,
            };
            vec![
                section(Table::Top, None, top),
                section(
                    Table::Top,
                    Some(if swapped { "[encrypted][dm]" } else { "[dm]" }),
                    block,
                ),
                section(Table::Room(room_id.clone()), None, room),
                section(Table::Room(room_id), Some("[thread]"), room_block),
                section(Table::Space("!space:example.org".to_owned()), None, space),
            ]
        })
}

fn yaml_edit_strategy() -> impl Strategy<Value = (usize, &'static str, Option<Value>)> {
    (
        0usize..7,
        proptest::sample::select(KEYS.to_vec()),
        any::<u8>(),
    )
        .prop_flat_map(|(section, key, op)| {
            (Just(section), Just(key), yaml_value_for(key))
                .prop_map(move |(s, k, v)| (s, k, if op % 3 == 0 { None } else { Some(v) }))
        })
}

/// A deterministic supply of style choices from the layout.
struct Pick<'a> {
    layout: &'a Layout,
    next: usize,
}

impl Pick<'_> {
    fn bit(&mut self) -> bool {
        let n = self.next;
        self.next += 1;
        self.layout
            .styles
            .get((n * 7 + 3) % self.layout.styles.len().max(1))
            .is_some_and(|s| *s == KeyStyle::Nested)
    }
}

/// YAML forbids tabs for indentation; the layout's tab becomes three spaces.
fn indent_unit(layout: &Layout) -> &'static str {
    if layout.indent == "\t" {
        "   "
    } else {
        layout.indent
    }
}

/// A scalar as the file writes it: plain where the test is sure YAML reads
/// it back unchanged, otherwise single- or double-quoted.
fn yaml_scalar(v: &Value, pick: &mut Pick<'_>) -> String {
    let Value::String(s) = v else {
        return v.to_string();
    };
    let plain = s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        && !RESERVED.contains(&s.as_str());
    if plain && pick.bit() {
        return s.clone();
    }
    if s.chars().all(|c| (' '..='~').contains(&c)) && pick.bit() {
        return format!("'{}'", s.replace('\'', "''"));
    }
    Value::String(s.clone()).to_string()
}

fn yaml_key(k: &str, pick: &mut Pick<'_>) -> String {
    let plain = k.starts_with(|c: char| c.is_ascii_lowercase())
        && k.chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
        && !RESERVED.contains(&k);
    if plain {
        k.to_owned()
    } else if k.chars().all(|c| (' '..='~').contains(&c)) && pick.bit() {
        format!("'{}'", k.replace('\'', "''"))
    } else {
        Value::String(k.to_owned()).to_string()
    }
}

fn flow(v: &Value, pick: &mut Pick<'_>) -> String {
    match v {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(|i| flow(i, pick)).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) => {
            let entries: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{}: {}", yaml_key(k, pick), flow(v, pick)))
                .collect();
            format!("{{{}}}", entries.join(", "))
        }
        other => yaml_scalar(other, pick),
    }
}

struct Writer<'a> {
    out: String,
    nl: &'static str,
    unit: &'static str,
    comments: Comments<'a>,
    pick: Pick<'a>,
}

impl Writer<'_> {
    fn end_line(&mut self) {
        if let Some(c) = self.comments.take() {
            write!(self.out, " # {c}").expect("writing to a String cannot fail");
        }
        self.out.push_str(self.nl);
    }

    fn comment_line(&mut self, indent: &str) {
        if let Some(c) = self.comments.take() {
            write!(self.out, "{indent}# {c}{}", self.nl).expect("writing to a String cannot fail");
        }
    }

    fn map(&mut self, items: &[(String, Item)], depth: usize) {
        let indent = self.unit.repeat(depth);
        for (k, item) in items {
            self.comment_line(&indent);
            let key = yaml_key(k, &mut self.pick);
            write!(self.out, "{indent}{key}:").expect("writing to a String cannot fail");
            match item {
                Item::Object(children) if children.is_empty() => {
                    self.out.push_str(" {}");
                    self.end_line();
                }
                Item::Object(children) => {
                    self.end_line();
                    self.map(children, depth + 1);
                }
                Item::Value(v) => self.value(v, depth),
            }
        }
    }

    fn value(&mut self, v: &Value, depth: usize) {
        let block = match v {
            Value::Array(a) => !a.is_empty() && self.pick.bit(),
            Value::Object(m) => !m.is_empty() && self.pick.bit(),
            _ => false,
        };
        if !block {
            let text = flow(v, &mut self.pick);
            write!(self.out, " {text}").expect("writing to a String cannot fail");
            self.end_line();
            return;
        }
        self.end_line();
        let deeper = self.unit.repeat(depth + 1);
        match v {
            Value::Array(items) => {
                // A compact sequence sits at its key's column.
                let indent = if self.pick.bit() {
                    self.unit.repeat(depth)
                } else {
                    deeper
                };
                for item in items {
                    self.comment_line(&indent);
                    let text = yaml_scalar(item, &mut self.pick);
                    write!(self.out, "{indent}- {text}").expect("writing to a String cannot fail");
                    self.end_line();
                }
            }
            Value::Object(map) => {
                for (k, item) in map {
                    self.comment_line(&deeper);
                    let key = yaml_key(k, &mut self.pick);
                    let text = yaml_scalar(item, &mut self.pick);
                    write!(self.out, "{deeper}{key}: {text}")
                        .expect("writing to a String cannot fail");
                    self.end_line();
                }
            }
            _ => {}
        }
    }
}

/// One `rooms` or `spaces` table: its container, its ID and its entries.
type RoomTable = (String, String, Vec<(String, Item)>);

/// Renders the model as an account file in YAML: nested or flat keys, block
/// or flow collections, compact sequences, plain and quoted scalars, and
/// comments before keys, after values, on container lines and between
/// sequence items.
fn render(model: &[ModelSection], layout: &Layout) -> String {
    let mut top: Vec<(String, Item)> = Vec::new();
    let mut tables: Vec<RoomTable> = Vec::new();
    for (index, section) in model.iter().enumerate() {
        if section.entries.is_empty() {
            continue;
        }
        let items = shape(index, section, layout);
        let target = match &section.table {
            Table::Top => &mut top,
            Table::Room(id) | Table::Space(id) => {
                let name = if matches!(section.table, Table::Room(_)) {
                    "rooms"
                } else {
                    "spaces"
                };
                let pos = tables
                    .iter()
                    .position(|(n, i, _)| n == name && i == id)
                    .unwrap_or_else(|| {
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
    let mut w = Writer {
        out: String::new(),
        nl: nl(layout),
        unit: indent_unit(layout),
        comments: Comments::new(layout),
        pick: Pick { layout, next: 0 },
    };
    if layout.bom {
        w.out.push('\u{feff}');
    }
    w.map(&top, 0);
    if let Some(c) = w.comments.take() {
        write!(w.out, "# {c}{}", w.nl).expect("writing to a String cannot fail");
    }
    if !layout.final_newline && w.out.ends_with(w.nl) {
        w.out.truncate(w.out.len() - w.nl.len());
    }
    w.out
}

/// The column of a byte, a BOM not counted.
fn column(text: &str, offset: usize) -> usize {
    let start = text
        .get(..offset)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let bom = if start == 0 && text.starts_with('\u{feff}') {
        3
    } else {
        0
    };
    offset - start - bom
}

/// The lines an entry is written on, by indentation alone and without the
/// editor's own helpers: its key's line, then every line indented deeper
/// than the key (or a compact sequence's `- ` at the key's column), up to
/// the last one that is not blank or a comment.
fn entry_lines(text: &str, key_start: usize) -> Range<usize> {
    let line_after = |at: usize| {
        text.get(at..)
            .and_then(|t| t.find('\n'))
            .map_or(text.len(), |i| at + i + 1)
    };
    let start = text
        .get(..key_start)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let col = column(text, key_start);
    let mut end = line_after(key_start);
    let mut at = end;
    while at < text.len() {
        let next = line_after(at);
        let line = text.get(at..next).unwrap_or_default();
        let body = line.trim_start_matches(' ');
        let content = body.trim_end();
        if content.is_empty() || content.starts_with('#') {
            at = next;
            continue;
        }
        let c = line.len() - body.len();
        if c > col || (c == col && (content == "-" || body.starts_with("- "))) {
            end = next;
            at = next;
        } else {
            break;
        }
    }
    start..end
}

/// Whether only spaces (and a BOM) come before `at` on its line.
fn own_line(text: &str, at: usize) -> bool {
    text.get(..at)
        .and_then(|t| t.rsplit('\n').next())
        .is_some_and(|l| l.trim_start_matches('\u{feff}').trim().is_empty())
}

/// The steps from a block mapping's key to the keys below it, file-wide.
fn indent_steps(text: &str, root: &Node) -> BTreeSet<usize> {
    fn walk(text: &str, node: &Node, out: &mut BTreeSet<usize>) {
        for e in node.entries().unwrap_or_default() {
            if let Some(child) = e.value.entries().and_then(|c| c.first())
                && child.key_span.start > e.key_span.end
                && own_line(text, child.key_span.start)
                && own_line(text, e.key_span.start)
            {
                out.insert(column(text, child.key_span.start) - column(text, e.key_span.start));
            }
            walk(text, &e.value, out);
        }
    }
    let mut out = BTreeSet::new();
    walk(text, root, &mut out);
    out
}

/// What a Remove may change: the lines of the entry and of each container
/// it empties that holds no comment outside the entry below it, and the
/// point after the colon of a surviving container left with nothing, where
/// `{}` goes.
fn remove_cuts(
    old: &str,
    root: &Node,
    path: &[String],
    key_span: &Range<usize>,
) -> Vec<Range<usize>> {
    let mut chain: Vec<&Entry> = Vec::new();
    let mut node = root;
    for key in path {
        let Some(entries) = node.entries() else { break };
        let Some(entry) = entries
            .iter()
            .find(|e| &e.key == key && (e.key_span == *key_span || e.value.entries().is_some()))
        else {
            break;
        };
        chain.push(entry);
        node = &entry.value;
    }
    let lines_of = |k: usize| entry_lines(old, chain[k].key_span.start);
    let single = |k: usize| chain[k].value.entries().is_some_and(|e| e.len() == 1);
    let mut outer = chain.len() - 1;
    while outer > 0 {
        let (mine, child) = (lines_of(outer - 1), lines_of(outer));
        let outside = [mine.start..child.start, child.end..mine.end]
            .map(|r| old.get(r).unwrap_or_default())
            .concat();
        if !single(outer - 1) || outside.contains('#') {
            break;
        }
        outer -= 1;
    }
    let mut cuts = vec![lines_of(outer)];
    if outer > 0 && single(outer - 1) {
        let after_key = chain[outer - 1].key_span.end;
        if let Some(colon) = old.get(after_key..).and_then(|t| t.find(':')) {
            cuts.push(after_key + colon + 1..after_key + colon + 1);
        }
    }
    cuts
}

/// One edit through the YAML adapter, checked against D40's guarantee.
fn check_yaml_edit(old: &str, edit: &SettingEdit) -> Result<String, TestCaseError> {
    let registry = registry();
    let root = parse(old)
        .map_err(|e| TestCaseError::fail(format!("the file does not parse: {e}\n{old}")))?;
    let before = normalise(&root, old, FileKind::Account, &registry);
    prop_assert!(
        before.diagnostics.is_empty(),
        "the file has diagnostics: {:?}\n{old}",
        before.diagnostics
    );
    let new = apply(old, edit)
        .map_err(|e| TestCaseError::fail(format!("edit refused: {e}\nedit: {edit:?}\n{old}")))?;
    let new_root = parse(&new)
        .map_err(|e| TestCaseError::fail(format!("the edited file does not parse: {e}\n{new}")))?;
    let after = normalise(&new_root, &new, FileKind::Account, &registry);
    prop_assert!(
        after.diagnostics.is_empty(),
        "the edited file has diagnostics: {:?}\n{new}",
        after.diagnostics
    );
    prop_assert_eq!(
        values(&after),
        expected(&values(&before), edit),
        "values after {:?}\nold:\n{}\nnew:\n{}",
        edit,
        old,
        new
    );
    let occurrence = before
        .occurrences
        .get(&(edit.section.clone(), edit.key))
        .and_then(|o| o.first());
    let outcome = match (&edit.op, occurrence) {
        (EditOp::Set(_), Some(o)) => kept(old, &new, &[entry_lines(old, o.key_span.start)]),
        (EditOp::Remove, Some(o)) => {
            kept(old, &new, &remove_cuts(old, &root, &o.path, &o.key_span))
        }
        (EditOp::Remove, None) => {
            if old == new {
                Ok(())
            } else {
                Err("a no-op removal changed the file".to_owned())
            }
        }
        (EditOp::Set(_), None) => inserted_only(old, &new, 4),
    };
    if let Err(why) = outcome {
        return Err(TestCaseError::fail(format!(
            "a byte outside the edited entry changed: {why}\nedit: {edit:?}\nold:\n{old}\nnew:\n{new}"
        )));
    }
    // Style where kyubi controls it: a file that shows its indentation unit
    // keeps it in every block mapping. D40 does not require this.
    let steps = indent_steps(old, &root);
    let new_steps = indent_steps(&new, &new_root);
    if !steps.is_empty() {
        prop_assert!(
            new_steps.is_subset(&steps),
            "indentation steps {:?} became {:?}\nold:\n{}\nnew:\n{}",
            steps,
            new_steps,
            old,
            new
        );
    }
    Ok(new)
}

proptest! {
    #![proptest_config(lossless::config())]

    /// configuration.md's property test for YAML, under D40: random account
    /// files with nested and flat keys; block, compact and flow collections;
    /// plain and quoted scalars with YAML's hazard strings; comments before
    /// keys, after values, on container lines and between sequence items;
    /// 2-, 3- and 4-space indentation, CRLF, a BOM and no final newline.
    /// Then one to four Set and Remove edits, each of which must re-read to
    /// exactly the expected values and keep every byte outside the edited
    /// entry, comments included.
    #[test]
    fn yaml_edits_keep_meaning_and_comments(
        model in yaml_model(),
        layout in layout(),
        edits in proptest::collection::vec(yaml_edit_strategy(), 1..=4),
    ) {
        let mut text = render(&model, &layout);
        for (section, key, value) in edits {
            let edit = SettingEdit {
                section: edit_section(section),
                key,
                op: value.map_or(EditOp::Remove, EditOp::Set),
            };
            text = check_yaml_edit(&text, &edit)?;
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

fn remove(section: Section, key: &'static str) -> SettingEdit {
    SettingEdit {
        section,
        key,
        op: EditOp::Remove,
    }
}

fn room(id: &str) -> Section {
    Section {
        table: Table::Room(id.to_owned()),
        condition: None,
    }
}

/// Q8's first counterexample, now written by kyubi: the replaced block
/// sequence keeps the file's four-space indentation and its last comment.
#[test]
fn a_replaced_block_sequence_keeps_the_files_indentation() {
    let text = "composer:\n    spellcheck:\n        languages:\n            - \"a\"\n            - \"b\" # last\nadvanced.logs.filter: info\n";
    let new = apply(
        text,
        &set(
            Section::top(),
            "writing.spelling.languages",
            json!(["c", "d"]),
        ),
    )
    .expect("edits");
    assert_eq!(
        new,
        "composer:\n    spellcheck:\n        languages:\n            - \"c\"\n            - \"d\" # last\nadvanced.logs.filter: info\n"
    );
}

#[test]
fn a_compact_sequence_stays_compact() {
    let text = "writing.spelling.languages:\n- en\n- de\nadvanced.logs.filter: info\n";
    let new = apply(
        text,
        &set(Section::top(), "writing.spelling.languages", json!(["fr"])),
    )
    .expect("edits");
    assert_eq!(
        new,
        "writing.spelling.languages:\n- fr\nadvanced.logs.filter: info\n"
    );
}

#[test]
fn a_flow_value_stays_flow_and_a_scalar_keeps_its_quotes_and_comment() {
    let text = "messages.timeline.event_visibility: {m.room.member: hidden} # c\nappearance.colours.mode: 'dark' # mine\n";
    let new = apply(
        text,
        &set(
            Section::top(),
            "messages.timeline.event_visibility",
            json!({ "m.reaction": "shown" }),
        ),
    )
    .expect("edits");
    let new = apply(
        &new,
        &set(Section::top(), "appearance.colours.mode", json!("light")),
    )
    .expect("edits");
    assert_eq!(
        new,
        "messages.timeline.event_visibility: {m.reaction: shown} # c\nappearance.colours.mode: 'light' # mine\n"
    );
}

#[test]
fn a_block_value_replaced_by_a_scalar_goes_after_the_colon() {
    let text = "writing.spelling.languages: # langs\n  - en\n  - de\nadvanced.logs.filter: info\n";
    let new = apply(
        text,
        &set(Section::top(), "writing.spelling.languages", json!([])),
    )
    .expect("edits");
    assert_eq!(
        new,
        "writing.spelling.languages: [] # langs\nadvanced.logs.filter: info\n"
    );
}

#[test]
fn strings_yaml_would_misread_are_quoted() {
    for (value, written) in [
        ("on", "\"on\""),
        ("yes", "\"yes\""),
        ("1", "\"1\""),
        ("~", "\"~\""),
        ("a: b", "\"a: b\""),
        ("x #y", "\"x #y\""),
        ("", "\"\""),
        ("tab\there", "\"tab\\there\""),
        ("warn", "warn"),
    ] {
        let new = apply(
            "advanced.logs.filter: info\n",
            &set(Section::top(), "advanced.logs.filter", json!(value)),
        )
        .expect("edits");
        assert_eq!(
            new,
            format!("advanced.logs.filter: {written}\n"),
            "{value:?}"
        );
        assert_eq!(
            read(&new).top().and_then(|t| t.get("advanced.logs.filter")),
            Some(&json!(value))
        );
    }
}

#[test]
fn a_key_with_no_value_gets_one() {
    let text = "advanced.logs.filter: # set me\nappearance.colours.mode: dark\n";
    let new = apply(
        text,
        &set(Section::top(), "advanced.logs.filter", json!("info")),
    )
    .expect("edits");
    assert_eq!(
        new,
        "advanced.logs.filter: \"info\" # set me\nappearance.colours.mode: dark\n"
    );
}

/// Removing a container's last entry when a comment keeps the container
/// leaves `{}`, never `key: # comment`, which YAML reads as null.
#[test]
fn a_kept_container_left_empty_is_written_as_an_empty_mapping() {
    for (text, expected) in [
        (
            "privacy: # mine\n  activity:\n    typing_notices: true\nadvanced.logs.filter: info\n",
            "privacy: {} # mine\nadvanced.logs.filter: info\n",
        ),
        (
            "privacy:\n  # about typing\n  activity.typing_notices: true\n",
            "privacy: {}\n  # about typing\n",
        ),
    ] {
        let new = apply(
            text,
            &remove(Section::top(), "privacy.activity.typing_notices"),
        )
        .expect("edits");
        assert_eq!(new, expected);
        assert!(read(&new).diagnostics.is_empty(), "{new}");
    }
    let text = "rooms:\n  \"!r:x\": # my room\n    writing.composer.send_key: enter\n";
    let new = apply(text, &remove(room("!r:x"), "writing.composer.send_key")).expect("edits");
    assert_eq!(new, "rooms:\n  \"!r:x\": {} # my room\n");
    assert!(read(&new).diagnostics.is_empty(), "{new}");
    let block = Section {
        table: Table::Top,
        condition: Some(vec!["dm".to_owned()]),
    };
    let text = "\"[dm]\":\n  # quiet in direct chats\n  notifications.messages.enabled: false\n";
    let new = apply(text, &remove(block, "notifications.messages.enabled")).expect("edits");
    assert_eq!(new, "\"[dm]\": {}\n  # quiet in direct chats\n");
    assert!(read(&new).diagnostics.is_empty(), "{new}");
}

#[test]
fn a_container_without_comments_goes_with_its_last_entry() {
    let text = "advanced.logs.filter: info\nrooms:\n  \"!r:x\":\n    writing:\n      composer:\n        send_key: enter\n";
    let new = apply(text, &remove(room("!r:x"), "writing.composer.send_key")).expect("edits");
    assert_eq!(new, "advanced.logs.filter: info\n");
}

#[test]
fn new_keys_nest_in_the_files_indentation_unit() {
    let text = "privacy:\n    activity:\n        typing_notices: true\n";
    let new = apply(
        text,
        &set(
            room("!new:example.org"),
            "writing.composer.send_key",
            json!("ctrl-enter"),
        ),
    )
    .expect("edits");
    assert_eq!(
        new,
        "privacy:\n    activity:\n        typing_notices: true\nrooms:\n    \"!new:example.org\":\n        writing:\n            composer:\n                send_key: \"ctrl-enter\"\n"
    );
}

#[test]
fn a_new_key_in_a_flow_mapping_is_written_in_flow() {
    let new = apply(
        "privacy: {} # none yet\n",
        &set(
            Section::top(),
            "privacy.activity.typing_notices",
            json!(true),
        ),
    )
    .expect("edits");
    assert_eq!(
        new,
        "privacy: {activity: {typing_notices: true}} # none yet\n"
    );
    let new = apply(
        "privacy: {activity.typing_notices: true, attachments.unstrippable: ask}\n",
        &remove(Section::top(), "privacy.activity.typing_notices"),
    )
    .expect("edits");
    assert_eq!(new, "privacy: {attachments.unstrippable: ask}\n");
}

#[test]
fn crlf_a_bom_and_no_final_newline_are_kept() {
    let text = "\u{feff}advanced.logs.filter: info\r\nappearance.colours.mode: dark";
    let new = apply(
        text,
        &set(Section::top(), "writing.composer.send_key", json!("enter")),
    )
    .expect("edits");
    assert_eq!(
        new,
        "\u{feff}advanced.logs.filter: info\r\nappearance.colours.mode: dark\r\nwriting:\r\n  composer:\r\n    send_key: \"enter\""
    );
}

#[test]
fn edits_through_anchors_aliases_and_merge_keys_are_refused() {
    let alias = "privacy.activity.typing_notices: &no false\nnotifications.messages.enabled: *no\n";
    // The anchored value: an edit would change the alias's value too.
    assert_eq!(
        apply(
            alias,
            &set(
                Section::top(),
                "privacy.activity.typing_notices",
                json!(true)
            )
        ),
        Err(EditError::Alias)
    );
    assert_eq!(
        apply(
            alias,
            &remove(Section::top(), "notifications.messages.enabled")
        ),
        Err(EditError::Alias)
    );
    // A key that comes from a merge key, and a mapping that holds one.
    let merged = "base: &b\n  send_key: ctrl-enter\ncomposer:\n  <<: *b\n  markdown: true\n";
    assert_eq!(
        apply(
            merged,
            &set(Section::top(), "writing.composer.send_key", json!("enter"))
        ),
        Err(EditError::Alias)
    );
    // An anchored container, and a container that is an alias.
    let anchored = "composer: &c\n  send_key: enter\n";
    assert_eq!(
        apply(
            anchored,
            &set(
                Section::top(),
                "writing.composer.send_key",
                json!("ctrl-enter")
            )
        ),
        Err(EditError::Alias)
    );
    let through = "c: &c\n  send_key: enter\ncomposer: *c\n";
    assert_eq!(
        apply(
            through,
            &set(
                Section::top(),
                "writing.composer.send_key",
                json!("ctrl-enter")
            )
        ),
        Err(EditError::Alias)
    );
}

#[test]
fn a_file_with_a_second_document_is_refused() {
    assert_eq!(
        apply(
            "advanced.logs.filter: info\n---\nadvanced.logs.filter: debug\n",
            &set(Section::top(), "advanced.logs.filter", json!("warn"))
        ),
        Err(EditError::FurtherDocuments)
    );
}

/// An explicit key in a mapping that also merges another: removing or
/// changing it could let the merged value show through, so it is refused.
#[test]
fn an_explicit_key_beside_a_merge_key_is_refused() {
    let text = "base: &b\n  spellcheck:\n    languages: [en]\ncomposer:\n  <<: *b\n  send_key: ctrl-enter\n";
    assert_eq!(
        apply(text, &remove(Section::top(), "writing.composer.send_key")),
        Err(EditError::Alias)
    );
}

/// A key YAML writes as an explicit `? ` key is not one the editor handles.
#[test]
fn an_explicit_key_form_is_unsupported() {
    let text = "? advanced.logs.filter\n: info\n";
    assert_eq!(
        read(text).top().and_then(|t| t.get("advanced.logs.filter")),
        Some(&json!("info"))
    );
    assert_eq!(
        apply(
            text,
            &set(Section::top(), "advanced.logs.filter", json!("warn"))
        ),
        Err(EditError::Unsupported)
    );
}
