// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The definition of lossless every format adapter is held to, and the
//! document model the property tests generate files from
//! ([configuration.md, Property tests and the YAML fallback](../../../../docs/configuration.md#property-tests-and-the-yaml-fallback)).
//!
//! Lossless means: after an edit, every byte of the old text outside the
//! edited entry's lines is in the new text, in order, and re-reading the new
//! text gives exactly the old values with the edit applied.
//!
//! - **Set** of an existing key may change only the bytes of its old value.
//! - **Remove** may change only the full lines of the removed entry (its own
//!   trailing comment included), the separator comma before it, and the full
//!   lines of each container the removal left empty (which hold no comment
//!   by construction).
//! - **Set** of a new key may only insert: the old text is a subsequence of
//!   the new one, in at most a few inserted runs.

use std::collections::BTreeMap;
use std::ops::Range;

use kyubi_settings::Registry;
use kyubi_settings::edit::{EditOp, SettingEdit};
use kyubi_settings::read::{FileKind, ReadFile, Section, Table, normalise};
use kyubi_settings::tree::{Entry, Node};
use proptest::prelude::*;
use serde_json::{Value, json};

/// Every case runs at least this many times per format.
pub(crate) const CASES: u32 = 256;

/// The proptest configuration: a fixed case count, and no regression files
/// written into the tree.
pub(crate) fn config() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

pub(crate) fn registry() -> Registry {
    Registry::collect().expect("the registry builds")
}

/// The values of every section, empty sections dropped.
pub(crate) type Values = BTreeMap<Section, BTreeMap<&'static str, Value>>;

pub(crate) fn values(read: &ReadFile) -> Values {
    read.sections
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(s, v)| (s.clone(), v.clone()))
        .collect()
}

pub(crate) fn expected(old: &Values, edit: &SettingEdit) -> Values {
    let mut out = old.clone();
    match &edit.op {
        EditOp::Set(v) => {
            out.entry(edit.section.clone())
                .or_default()
                .insert(edit.key, v.clone());
        }
        EditOp::Remove => {
            if let Some(section) = out.get_mut(&edit.section) {
                section.remove(edit.key);
            }
        }
    }
    out.retain(|_, v| !v.is_empty());
    out
}

/// The full lines covering `span`, with the line break after them.
pub(crate) fn lines(text: &str, span: &Range<usize>) -> Range<usize> {
    let start = text
        .get(..span.start)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let end = text
        .get(span.end..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| span.end + i + 1);
    start..end
}

/// Checks that `new` holds every byte of `old` outside `cuts`, in order: the
/// first kept piece as a prefix, the last as a suffix.
pub(crate) fn kept(old: &str, new: &str, cuts: &[Range<usize>]) -> Result<(), String> {
    let mut cuts = cuts.to_vec();
    cuts.sort_by_key(|c| c.start);
    let mut pieces = Vec::new();
    let mut at = 0;
    for c in &cuts {
        if c.start > at {
            pieces.push(old.get(at..c.start).ok_or("cut inside a character")?);
        }
        at = at.max(c.end);
    }
    pieces.push(old.get(at..).ok_or("cut inside a character")?);
    let starts_cut = cuts.first().is_some_and(|c| c.start == 0);
    let ends_cut = cuts.iter().any(|c| c.end >= old.len());
    let mut pos = 0;
    let count = pieces.len();
    for (i, piece) in pieces.into_iter().enumerate() {
        if piece.is_empty() {
            continue;
        }
        if i == 0 && !starts_cut {
            if !new.starts_with(piece) {
                return Err(format!("the text before the edit changed: {piece:?}"));
            }
            pos = piece.len();
        } else if i + 1 == count && !ends_cut {
            if !new.get(pos..).is_some_and(|t| t.ends_with(piece)) {
                return Err(format!("the text after the edit changed: {piece:?}"));
            }
        } else {
            let found = new
                .get(pos..)
                .and_then(|t| t.find(piece))
                .ok_or_else(|| format!("a kept piece is missing: {piece:?}"))?;
            pos += found + piece.len();
        }
    }
    Ok(())
}

/// Checks that `new` is `old` with at most `max_runs` runs of text inserted.
pub(crate) fn inserted_only(old: &str, new: &str, max_runs: usize) -> Result<(), String> {
    let old = old.as_bytes();
    let new = new.as_bytes();
    // Match the common prefix and suffix first, then the middle greedily.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old
        .get(prefix..)
        .unwrap_or_default()
        .iter()
        .rev()
        .zip(new.get(prefix..).unwrap_or_default().iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_mid = old.get(prefix..old.len() - suffix).unwrap_or_default();
    let new_mid = new.get(prefix..new.len() - suffix).unwrap_or_default();
    let mut runs = 0;
    let mut in_run = false;
    let mut i = 0;
    for &b in new_mid {
        if old_mid.get(i) == Some(&b) {
            i += 1;
            in_run = false;
        } else {
            if !in_run {
                runs += 1;
            }
            in_run = true;
        }
    }
    if i < old_mid.len() {
        return Err(format!(
            "old bytes were removed: {:?}",
            String::from_utf8_lossy(old_mid.get(i..).unwrap_or_default())
        ));
    }
    if runs > max_runs {
        return Err(format!("{runs} separate insertions, more than {max_runs}"));
    }
    Ok(())
}

/// The cuts a Remove may change, from the old file's reader tree: the full
/// lines of the removed entry, then of each container above it that holds
/// only the entry below it and no comment outside that entry's lines, and
/// in a format with commas the separator after the previous sibling when
/// the outermost removed entry was the last one.
pub(crate) fn remove_cuts(
    old: &str,
    root: &Node,
    read: &ReadFile,
    edit: &SettingEdit,
    comment_markers: &[&str],
) -> Vec<Range<usize>> {
    let Some([occ]) = read
        .occurrences
        .get(&(edit.section.clone(), edit.key))
        .map(Vec::as_slice)
    else {
        return Vec::new();
    };
    // The entries from the root to the removed one, each with its parent's
    // entry list and its index there.
    let mut chain: Vec<(&[Entry], usize)> = Vec::new();
    let mut node = root;
    for key in &occ.path {
        let Some(entries) = node.entries() else { break };
        let Some(i) = entries.iter().position(|e| {
            &e.key == key && (e.key_span == occ.key_span || e.value.entries().is_some())
        }) else {
            break;
        };
        chain.push((entries, i));
        node = &entries[i].value;
    }
    let lines_of = |k: usize| -> Range<usize> {
        let (entries, i) = chain[k];
        let entry = &entries[i];
        let end = chain[k..]
            .iter()
            .map(|(es, j)| es[*j].key_span.end.max(es[*j].value.span.end))
            .max()
            .unwrap_or(entry.key_span.end);
        lines(old, &(entry.key_span.start..end))
    };
    let mut outer = chain.len() - 1;
    while outer > 0 {
        let k = outer - 1;
        let (entries, i) = chain[k];
        let single = entries[i].value.entries().is_some_and(|e| e.len() == 1);
        let (mine, child) = (lines_of(k), lines_of(outer));
        let outside = [
            mine.start..child.start.max(mine.start),
            child.end.min(mine.end)..mine.end,
        ]
        .map(|r| old.get(r).unwrap_or_default())
        .concat();
        if !single || comment_markers.iter().any(|m| outside.contains(m)) {
            break;
        }
        outer = k;
    }
    let mut cuts = vec![lines_of(outer)];
    let (entries, i) = chain[outer];
    if comment_markers.contains(&"//") && i + 1 == entries.len() && i > 0 {
        let previous = &entries[i - 1];
        let between = previous.value.span.end..lines_of(outer).start;
        if let Some(at) = old.get(between.clone()).and_then(|t| t.find(',')) {
            cuts.push(between.start + at..between.start + at + 1);
        }
    }
    cuts
}

/// One generated setting value for a key of the test pool.
pub(crate) fn value_for(key: &str) -> BoxedStrategy<Value> {
    match key {
        "appearance.colours.mode" => prop_oneof![
            Just(json!("system")),
            Just(json!("light")),
            Just(json!("dark"))
        ]
        .boxed(),
        "writing.composer.send_key" => {
            prop_oneof![Just(json!("enter")), Just(json!("ctrl-enter"))].boxed()
        }
        "writing.spelling.languages" => {
            proptest::sample::subsequence(vec!["en-GB", "de", "fr", "ja"], 0..=3)
                .prop_map(|v| json!(v))
                .boxed()
        }
        "messages.timeline.event_visibility" => proptest::collection::btree_map(
            prop_oneof![
                Just("m.room.member"),
                Just("m.reaction"),
                Just("org.example.x")
            ],
            prop_oneof![Just("shown"), Just("collapsed"), Just("hidden")],
            0..=2,
        )
        .prop_map(|m| json!(m))
        .boxed(),
        "privacy.attachments.unstrippable" => {
            prop_oneof![Just(json!("refuse")), Just(json!("ask"))].boxed()
        }
        "accounts.names.tag" => prop_oneof![
            Just(json!("")),
            Just(json!("W")),
            Just(json!("狐")),
            Just(json!("a\"b")),
            Just(json!("x\\y"))
        ]
        .boxed(),
        "advanced.logs.filter" => {
            prop_oneof![Just(json!("info")), Just(json!("warn,kyubi=debug"))].boxed()
        }
        _ => any::<bool>().prop_map(Value::Bool).boxed(),
    }
}

/// The keys the generators use: every merge kind, one to three levels deep,
/// two pairs sharing a first segment.
pub(crate) const KEYS: [&str; 10] = [
    "appearance.colours.mode",
    "writing.composer.send_key",
    "writing.spelling.languages",
    "messages.timeline.show_membership_events",
    "messages.timeline.event_visibility",
    "privacy.activity.typing_notices",
    "privacy.attachments.unstrippable",
    "accounts.names.tag",
    "advanced.logs.filter",
    "notifications.messages.enabled",
];

/// How one entry's key is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyStyle {
    /// `"privacy.activity.typing_notices"`.
    Flat,
    /// Nested objects or tables.
    Nested,
}

/// A generated section: which table, which block, and its entries.
#[derive(Debug, Clone)]
pub(crate) struct ModelSection {
    pub(crate) table: Table,
    /// The block key as written, possibly unsorted (`[encrypted][dm]`).
    pub(crate) block: Option<String>,
    pub(crate) entries: Vec<(&'static str, Value)>,
}

/// Formatting choices for one generated file.
#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub(crate) crlf: bool,
    pub(crate) bom: bool,
    pub(crate) final_newline: bool,
    pub(crate) indent: &'static str,
    pub(crate) trailing_commas: bool,
    /// One style per first key segment and section.
    pub(crate) styles: Vec<KeyStyle>,
    /// Where comments go; each `true` adds one.
    pub(crate) comments: Vec<bool>,
}

pub(crate) fn layout() -> impl Strategy<Value = Layout> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        prop_oneof![Just("  "), Just("    "), Just("\t")],
        any::<bool>(),
        proptest::collection::vec(
            prop_oneof![Just(KeyStyle::Flat), Just(KeyStyle::Nested)],
            64,
        ),
        proptest::collection::vec(any::<bool>(), 256),
    )
        .prop_map(
            |(crlf, bom, final_newline, indent, trailing_commas, styles, comments)| Layout {
                crlf,
                bom,
                final_newline,
                indent,
                trailing_commas,
                styles,
                comments,
            },
        )
}

fn entries() -> impl Strategy<Value = Vec<(&'static str, Value)>> {
    proptest::sample::subsequence(KEYS.to_vec(), 0..=5).prop_flat_map(|keys| {
        keys.into_iter()
            .map(|k| value_for(k).prop_map(move |v| (k, v)))
            .collect::<Vec<_>>()
    })
}

/// The sections of an account file: the top level, a block, a room with a
/// block, and a space.
pub(crate) fn model() -> impl Strategy<Value = Vec<ModelSection>> {
    (
        entries(),
        entries(),
        entries(),
        entries(),
        entries(),
        any::<bool>(),
    )
        .prop_map(|(top, block, room, room_block, space, swapped)| {
            let room_id = "!room:example.org".to_owned();
            vec![
                ModelSection {
                    table: Table::Top,
                    block: None,
                    entries: top,
                },
                ModelSection {
                    table: Table::Top,
                    block: Some(if swapped { "[encrypted][dm]" } else { "[dm]" }.to_owned()),
                    entries: block,
                },
                ModelSection {
                    table: Table::Room(room_id.clone()),
                    block: None,
                    entries: room,
                },
                ModelSection {
                    table: Table::Room(room_id),
                    block: Some("[thread]".to_owned()),
                    entries: room_block,
                },
                ModelSection {
                    table: Table::Space("!space:example.org".to_owned()),
                    block: None,
                    entries: space,
                },
            ]
        })
}

/// An edit of a section that exists in the model or is new.
pub(crate) fn edit() -> impl Strategy<Value = (usize, &'static str, Option<Value>)> {
    (
        0usize..7,
        proptest::sample::select(KEYS.to_vec()),
        any::<u8>(),
    )
        .prop_flat_map(|(section, key, op)| {
            let value = value_for(key);
            (Just(section), Just(key), value)
                .prop_map(move |(s, k, v)| (s, k, if op % 3 == 0 { None } else { Some(v) }))
        })
}

/// The section an edit's index names: the model's five, then a new room and
/// a new block in the existing room.
pub(crate) fn edit_section(index: usize) -> Section {
    let room = |id: &str| Table::Room(id.to_owned());
    match index {
        0 => Section::top(),
        1 => Section {
            table: Table::Top,
            condition: Some(vec!["dm".to_owned()]),
        },
        2 => Section {
            table: room("!room:example.org"),
            condition: None,
        },
        3 => Section {
            table: room("!room:example.org"),
            condition: Some(vec!["thread".to_owned()]),
        },
        4 => Section {
            table: Table::Space("!space:example.org".to_owned()),
            condition: None,
        },
        5 => Section {
            table: room("!new:example.org"),
            condition: None,
        },
        _ => Section {
            table: room("!room:example.org"),
            condition: Some(vec!["public".to_owned()]),
        },
    }
}

/// Runs one edit through an adapter and checks the lossless definition.
pub(crate) fn check_edit(
    old: &str,
    edit: &SettingEdit,
    parse: fn(&str) -> Result<Node, String>,
    apply: &dyn Fn(&str, &SettingEdit) -> Result<String, String>,
    comment_markers: &[&str],
) -> Result<String, TestCaseError> {
    let registry = registry();
    let root = parse(old).map_err(|e| {
        TestCaseError::fail(format!("the generated file does not parse: {e}\n{old}"))
    })?;
    let read = normalise(&root, old, FileKind::Account, &registry);
    prop_assert!(
        read.diagnostics.is_empty(),
        "generated file has diagnostics: {:?}\n{old}",
        read.diagnostics
    );
    let before = values(&read);
    let new =
        apply(old, edit).map_err(|e| TestCaseError::fail(format!("edit refused: {e}\n{old}")))?;
    let new_root = parse(&new)
        .map_err(|e| TestCaseError::fail(format!("the edited file does not parse: {e}\n{new}")))?;
    let new_read = normalise(&new_root, &new, FileKind::Account, &registry);
    prop_assert!(
        new_read.diagnostics.is_empty(),
        "edited file has diagnostics: {:?}\n{new}",
        new_read.diagnostics
    );
    prop_assert_eq!(
        values(&new_read),
        expected(&before, edit),
        "values after {:?}\nold:\n{}\nnew:\n{}",
        edit,
        old,
        new
    );
    let occurrence = read
        .occurrences
        .get(&(edit.section.clone(), edit.key))
        .and_then(|o| o.first());
    let outcome = match (&edit.op, occurrence) {
        (EditOp::Set(_), Some(o)) => kept(old, &new, std::slice::from_ref(&o.value_span)),
        (EditOp::Remove, Some(_)) => kept(
            old,
            &new,
            &remove_cuts(old, &root, &read, edit, comment_markers),
        ),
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
            "not lossless: {why}\nedit: {edit:?}\nold:\n{old}\nnew:\n{new}"
        )));
    }
    Ok(new)
}

pub(crate) fn nl(layout: &Layout) -> &'static str {
    if layout.crlf { "\r\n" } else { "\n" }
}
