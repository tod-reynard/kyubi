// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The format-independent half of a lossless edit: where the setting is
//! written, and where a new one goes
//! ([configuration.md, Lossless editing](../../../docs/configuration.md#lossless-editing)).
//! Each format adapter carries out the plan on its own lossless tree.
//!
//! An edit is text in, text out. The values a file must hold after an edit
//! are the core's to compute (SR-20); the store compares the re-read text
//! with them before it writes.

use serde_json::Value;

use crate::Registry;
use crate::read::{FileKind, ReadFile, Section, normalise};
use crate::tree::{Node, NodeValue};

/// Set or remove one key. Remove is reset.
#[derive(Debug, Clone, PartialEq)]
pub enum EditOp {
    /// Write this value.
    Set(Value),
    /// Remove the key, so broader layers show through.
    Remove,
}

/// One edit of one file section.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingEdit {
    /// The section.
    pub section: Section,
    /// The setting.
    pub key: &'static str,
    /// What to do.
    pub op: EditOp,
}

/// Why an edit was refused. The file is left as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The file does not parse.
    #[error("the file has syntax errors; fix them in a text editor first")]
    Syntax,
    /// The key is not registered.
    #[error("no setting has this key")]
    UnknownKey,
    /// The setting is written more than once in the section.
    #[error("the setting is written more than once here; edit the file by hand")]
    Duplicate,
    /// A table on the way is given more than once, or is not a table.
    #[error("the file's structure is ambiguous at this section; edit it by hand")]
    Ambiguous,
    /// The path passes through a YAML alias or merge key.
    #[error("the setting is reached through a YAML alias or merge key; edit it by hand")]
    Alias,
    /// The format cannot write this value.
    #[error("the value cannot be written in this format")]
    Unwritable,
    /// The YAML file holds more than one document; only the first is read.
    #[error("the file holds more than one YAML document; edit it by hand")]
    FurtherDocuments,
    /// The setting is written in a shape the editor does not handle, such as
    /// a YAML complex key or a key after `- `.
    #[error("the setting is written in a form the editor does not handle; edit it by hand")]
    Unsupported,
    /// The file mixes CRLF and LF line endings, which the editor cannot keep.
    #[error("the file mixes line endings; edit it by hand")]
    MixedLineEndings,
    /// The format's library refused the edit.
    #[error("the editor could not apply the edit")]
    Library,
}

/// Which way a format writes a new setting by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DefaultStyle {
    /// One flat dotted key (JSONC).
    Flat,
    /// Nested tables or mappings (TOML, YAML).
    Nested,
}

/// What the planner needs to know about a format.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Format {
    /// How a new setting is written.
    pub(crate) style: DefaultStyle,
    /// The text that starts a comment.
    pub(crate) comment_markers: &'static [&'static str],
}

/// The full lines an entry is written on, with the line break after them.
pub fn entry_lines(
    text: &str,
    key_span: &std::ops::Range<usize>,
    value_span: &std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    let first = key_span.start;
    let last = key_span.end.max(value_span.end);
    let start = text
        .get(..first)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let end = text
        .get(last..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| last + i + 1);
    start..end
}

/// The lines of each entry on the path to `at`, from the outermost: each
/// runs to the end of the deepest entry below it, since a TOML `[table]` or
/// dotted key has no span of its own there.
fn chain_lines<'a>(
    root: &'a Node,
    text: &str,
    at: &[usize],
) -> Option<Vec<(&'a crate::tree::Entry, std::ops::Range<usize>)>> {
    let mut chain = Vec::new();
    let mut node = root;
    for &i in at {
        let entry = node.entries()?.get(i)?;
        chain.push(entry);
        node = &entry.value;
    }
    let mut out = Vec::new();
    for k in 0..chain.len() {
        let entry = *chain.get(k)?;
        let end = chain
            .get(k..)?
            .iter()
            .map(|e| e.key_span.end.max(e.value.span.end))
            .max()?;
        out.push((
            entry,
            entry_lines(text, &entry.key_span, &(entry.key_span.start..end)),
        ));
    }
    Some(out)
}

/// How many containers above the entry at `at` a removal empties and may
/// take with it: each holds only the entry below it, and no comment is
/// written on its lines outside that entry's lines. A container whose lines
/// hold a comment marker, even inside a string, is kept.
fn prune_depth(root: &Node, text: &str, at: &[usize], markers: &[&str]) -> usize {
    let Some(chain) = chain_lines(root, text, at) else {
        return 0;
    };
    let mut prune = 0;
    for k in (0..chain.len().saturating_sub(1)).rev() {
        let (Some((entry, lines)), Some((_, child))) = (chain.get(k), chain.get(k + 1)) else {
            break;
        };
        let single = entry.value.entries().is_some_and(|e| e.len() == 1);
        let outside = [
            lines.start..child.start.max(lines.start),
            child.end.min(lines.end)..lines.end,
        ];
        let commented = outside.iter().any(|r| {
            text.get(r.clone())
                .is_none_or(|t| markers.iter().any(|m| t.contains(m)))
        });
        if !single || commented {
            break;
        }
        prune += 1;
    }
    prune
}

/// Skips spaces, tabs and comments from `at`; returns where the next other
/// character is, or the line's end.
pub(crate) fn skip_trivia(text: &str, mut at: usize, format: Format, cross_lines: bool) -> usize {
    loop {
        let rest = text.get(at..).unwrap_or_default();
        let trimmed = rest.trim_start_matches([' ', '\t']);
        at += rest.len() - trimmed.len();
        if cross_lines && (trimmed.starts_with('\n') || trimmed.starts_with("\r\n")) {
            at += if trimmed.starts_with('\n') { 1 } else { 2 };
            continue;
        }
        if let Some(line) = format.comment_markers.first()
            && trimmed.starts_with(line)
            && *line != "/*"
        {
            at += trimmed.find('\n').unwrap_or(trimmed.len());
            if !cross_lines {
                return at;
            }
            continue;
        }
        if format.comment_markers.contains(&"/*")
            && trimmed.starts_with("/*")
            // `/*/` opens a comment and does not close it.
            && let Some(end) = trimmed.get(2..).and_then(|t| t.find("*/"))
        {
            let end = end + 2;
            let comment = trimmed.get(..end + 2).unwrap_or_default();
            if comment.contains('\n') && !cross_lines {
                return at;
            }
            at += end + 2;
            continue;
        }
        return at;
    }
}

/// One TOML key at `at`: bare, basic-quoted or literal-quoted, decoded, and
/// where it ends.
fn toml_key(text: &str, at: usize) -> Option<(String, usize)> {
    let rest = text.get(at..)?;
    if let Some(inner) = rest.strip_prefix('\'') {
        let close = inner.find('\'')?;
        return Some((inner.get(..close)?.to_owned(), at + close + 2));
    }
    if rest.starts_with('"') {
        let mut escaped = false;
        for (i, c) in rest.char_indices().skip(1) {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => {
                    let quoted = rest.get(..=i)?;
                    return Some((serde_json::from_str(quoted).ok()?, at + i + 1));
                }
                (false, _) => {}
            }
        }
        return None;
    }
    let len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(rest.len());
    (len > 0).then(|| (rest.get(..len).unwrap_or_default().to_owned(), at + len))
}

/// Removes the entry at `at` and the `prune` containers above it by deleting
/// exactly their lines, so every other byte stays. `None` when another entry
/// or a brace shares those lines; the adapter then uses its library.
pub(crate) fn remove_lines(
    text: &str,
    root: &Node,
    at: &[usize],
    prune: usize,
    format: Format,
) -> Option<String> {
    let mut chain = Vec::new();
    let mut parents = Vec::new();
    let mut node = root;
    for &i in at {
        let entries = node.entries()?;
        parents.push((entries, i));
        let entry = entries.get(i)?;
        chain.push(entry);
        node = &entry.value;
    }
    let depth = at.len().checked_sub(1 + prune)?;
    let removed = chain.get(depth..)?;
    let mut cuts: Vec<std::ops::Range<usize>> = Vec::new();
    for (k, entry) in removed.iter().enumerate() {
        // An entry ends where the deepest removed entry below it ends: a TOML
        // dotted key `a.b = 1` has no span of its own for `a`.
        let end = removed
            .get(k..)?
            .iter()
            .map(|e| e.key_span.end.max(e.value.span.end))
            .max()?;
        let lines = entry_lines(text, &entry.key_span, &(entry.key_span.start..end));
        if cuts
            .iter()
            .any(|c| c.start <= lines.start && lines.end <= c.end)
        {
            continue;
        }
        let line = text.get(lines.clone())?;
        let header = format.comment_markers == ["#"] && line.trim_start().starts_with('[');
        if header {
            // A TOML `[table]` header of a removed table: the header path,
            // then at most a comment, on its first line. The lines below are
            // the entries the table holds, which are removed with it.
            let first = line.split('\n').next()?;
            let close = first.rfind(']')?;
            let rest = skip_trivia(text, lines.start + close + 1, format, false);
            let line_end = lines.start + first.len();
            if !text.get(rest..line_end)?.trim_end_matches('\r').is_empty() {
                return None;
            }
        } else {
            // Only spaces and comments before the key, and only a comma,
            // spaces and comments after the value, may share its lines.
            // Before the key, a TOML dotted key may spell its ancestors'
            // keys on the same line: `a.b.c = 1`.
            let mut pos = skip_trivia(text, lines.start, format, false);
            let mut prefix = Vec::new();
            while pos < entry.key_span.start {
                let (key, end) = toml_key(text, pos)?;
                prefix.push(key);
                let dot = skip_trivia(text, end, format, false);
                if !text.get(dot..)?.starts_with('.') {
                    return None;
                }
                pos = skip_trivia(text, dot + 1, format, false);
            }
            if pos != entry.key_span.start {
                return None;
            }
            // The prefix spells the ancestors right above the entry.
            let index = depth + k;
            let above = chain.get(index.checked_sub(prefix.len())?..index)?;
            if !above.iter().zip(&prefix).all(|(e, p)| e.key == *p) {
                return None;
            }
            let mut after = skip_trivia(text, end, format, false);
            if text.get(after..)?.starts_with(',') {
                after = skip_trivia(text, after + 1, format, false);
            }
            if !text
                .get(after..lines.end)?
                .trim_end_matches(['\r', '\n'])
                .is_empty()
            {
                return None;
            }
        }
        cuts.push(lines);
    }
    // In JSONC, removing the last entry of an object leaves the comma after
    // the entry before it; it goes too, unless the file ends entries with a
    // comma anyway.
    let (entries, index) = parents.get(depth)?;
    let outer = chain.get(depth)?;
    if format.comment_markers.contains(&"//") && *index + 1 == entries.len() && *index > 0 {
        let own_end = outer.key_span.end.max(outer.value.span.end);
        let own_comma = text
            .get(skip_trivia(text, own_end, format, false)..)
            .is_some_and(|t| t.starts_with(','));
        if !own_comma {
            let previous = entries.get(index - 1)?;
            let comma = skip_trivia(text, previous.value.span.end, format, true);
            if text.get(comma..)?.starts_with(',') {
                cuts.push(comma..comma + 1);
            }
        }
    }
    cuts.sort_by_key(|c| c.start);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for cut in cuts {
        if cut.start > from {
            out.push_str(text.get(from..cut.start)?);
        }
        from = from.max(cut.end);
    }
    out.push_str(text.get(from..)?);
    Some(out)
}

/// What the adapter does to its lossless tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Plan {
    /// Replace the value of the entry at this index path.
    Replace {
        /// Entry indices from the root.
        at: Vec<usize>,
        /// The new value.
        value: Value,
    },
    /// Remove the entry at this index path, then the `prune` innermost
    /// containers above it, which the removal leaves empty.
    Remove {
        /// Entry indices from the root.
        at: Vec<usize>,
        /// How many containers go with it.
        prune: usize,
    },
    /// Add a new entry inside the existing object at `container`.
    Insert {
        /// Entry indices from the root to the object that receives it.
        container: Vec<usize>,
        /// Literal keys to nest, outermost first. The first
        /// `section_keys` of them are section tables (`rooms`, a room ID, a
        /// condition block); the rest spell the setting.
        keys: Vec<String>,
        /// How many leading keys are section tables.
        section_keys: usize,
        /// The value.
        value: Value,
    },
    /// Removing a key that is not there.
    Unchanged,
}

/// The entry indices from the root to the one entry whose key has exactly
/// this span; `None` if no entry or several have it. Spans, not positions,
/// identify entries, because a TOML table's entries need not be contiguous.
fn index_path(root: &Node, key_span: &std::ops::Range<usize>) -> Option<Vec<usize>> {
    fn search(
        node: &Node,
        key_span: &std::ops::Range<usize>,
        prefix: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        let Some(entries) = node.entries() else {
            return;
        };
        for (i, e) in entries.iter().enumerate() {
            prefix.push(i);
            if e.key_span == *key_span {
                out.push(prefix.clone());
            }
            search(&e.value, key_span, prefix, out);
            prefix.pop();
        }
    }
    let mut found = Vec::new();
    search(root, key_span, &mut Vec::new(), &mut found);
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// The unique entry with this key in an object, by index.
fn unique_child<'a>(node: &'a Node, key: &str) -> Result<Option<(usize, &'a Node)>, EditError> {
    let Some(entries) = node.entries() else {
        return Err(EditError::Ambiguous);
    };
    let mut found = entries.iter().enumerate().filter(|(_, e)| e.key == key);
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some((i, e)), None) => {
            if matches!(e.value.value, NodeValue::Object(_)) {
                Ok(Some((i, &e.value)))
            } else {
                Err(EditError::Ambiguous)
            }
        }
        (Some(_), Some(_)) => Err(EditError::Ambiguous),
    }
}

/// Plans an edit against the parsed file.
pub(crate) fn plan(
    root: &Node,
    text: &str,
    kind: FileKind,
    registry: &Registry,
    edit: &SettingEdit,
    format: Format,
) -> Result<Plan, EditError> {
    let meta = registry.get(edit.key).ok_or(EditError::UnknownKey)?;
    let read: ReadFile = normalise(root, text, kind, registry);
    let occurrences = read
        .occurrences
        .get(&(edit.section.clone(), meta.key))
        .map_or(&[][..], Vec::as_slice);
    match (occurrences, &edit.op) {
        ([], EditOp::Remove) => Ok(Plan::Unchanged),
        ([one], EditOp::Remove) => {
            let at = index_path(root, &one.key_span).ok_or(EditError::Ambiguous)?;
            let prune = prune_depth(root, text, &at, format.comment_markers);
            Ok(Plan::Remove { at, prune })
        }
        ([one], EditOp::Set(value)) => Ok(Plan::Replace {
            at: index_path(root, &one.key_span).ok_or(EditError::Ambiguous)?,
            value: value.clone(),
        }),
        ([], EditOp::Set(value)) => insert_plan(root, &read, edit, meta.key, value, format.style),
        (_, _) => Err(EditError::Duplicate),
    }
}

fn insert_plan(
    root: &Node,
    read: &ReadFile,
    edit: &SettingEdit,
    key: &'static str,
    value: &Value,
    style: DefaultStyle,
) -> Result<Plan, EditError> {
    // The section's literal path: its table, then its block as written, or
    // the normalised block key for a new block.
    let mut section_path = edit.section.table.path();
    if let Some(normalised) = edit.section.condition_key() {
        match read.block_paths.get(&edit.section).map(Vec::as_slice) {
            Some([one]) => section_path.push(one.last().cloned().unwrap_or(normalised)),
            Some([_, _, ..]) => return Err(EditError::Ambiguous),
            _ => section_path.push(normalised),
        }
    }
    let mut container = Vec::new();
    let mut at = root;
    let mut missing = Vec::new();
    for (depth, segment) in section_path.iter().enumerate() {
        if let Some((i, node)) = unique_child(at, segment)? {
            container.push(i);
            at = node;
        } else {
            missing = section_path.get(depth..).map_or_default(<[String]>::to_vec);
            break;
        }
    }
    let segments: Vec<&str> = key.split('.').collect();
    let mut consumed = 0;
    if missing.is_empty() {
        // The nearest existing ancestor: an object entry whose key spells the
        // next segments of the setting's group.
        'descend: while let Some(entries) = at.entries() {
            for (i, e) in entries.iter().enumerate() {
                let parts: Vec<&str> = e.key.split('.').collect();
                let end = consumed + parts.len();
                if end < segments.len()
                    && segments.get(consumed..end) == Some(parts.as_slice())
                    && matches!(e.value.value, NodeValue::Object(_))
                {
                    container.push(i);
                    at = &e.value;
                    consumed = end;
                    continue 'descend;
                }
            }
            break;
        }
    }
    let rest: Vec<&str> = segments.get(consumed..).map_or_default(<[&str]>::to_vec);
    let group_written_flat = consumed == 0
        && missing.is_empty()
        && at.entries().is_some_and(|entries| {
            let group = segments
                .get(..segments.len().saturating_sub(1))
                .map_or_default(|g| g.join("."));
            entries
                .iter()
                .any(|e| e.key.contains('.') && e.key.starts_with(&format!("{group}.")))
        });
    let mut keys = missing.clone();
    if style == DefaultStyle::Flat || group_written_flat {
        keys.push(rest.join("."));
    } else {
        keys.extend(rest.iter().map(|s| (*s).to_owned()));
    }
    Ok(Plan::Insert {
        container,
        keys,
        section_keys: missing.len(),
        value: value.clone(),
    })
}

/// Plans an edit of the one entry at `path`, in a file whose keys are no
/// settings: each table is written as its own, and a missing one is made.
pub(crate) fn plan_at(
    root: &Node,
    text: &str,
    path: &[&str],
    op: &EditOp,
    comment_markers: &[&str],
) -> Result<Plan, EditError> {
    let (last, tables) = path.split_last().ok_or(EditError::Ambiguous)?;
    let mut container = Vec::new();
    let mut at = root;
    for (depth, table) in tables.iter().enumerate() {
        if let Some((i, node)) = unique_child(at, table)? {
            container.push(i);
            at = node;
            continue;
        }
        let missing = path.get(depth..).unwrap_or_default();
        return Ok(match op {
            EditOp::Remove => Plan::Unchanged,
            EditOp::Set(value) => Plan::Insert {
                container,
                keys: missing.iter().map(|key| (*key).to_owned()).collect(),
                section_keys: missing.len() - 1,
                value: value.clone(),
            },
        });
    }
    let entries = at.entries().ok_or(EditError::Ambiguous)?;
    let mut found = entries.iter().enumerate().filter(|(_, e)| e.key == *last);
    match (found.next(), found.next(), op) {
        (Some(_), Some(_), _) => Err(EditError::Duplicate),
        (None, _, EditOp::Remove) => Ok(Plan::Unchanged),
        (None, _, EditOp::Set(value)) => Ok(Plan::Insert {
            container,
            keys: vec![(*last).to_owned()],
            section_keys: 0,
            value: value.clone(),
        }),
        (Some((i, _)), None, op) => {
            container.push(i);
            Ok(match op {
                EditOp::Set(value) => Plan::Replace {
                    at: container,
                    value: value.clone(),
                },
                EditOp::Remove => {
                    let prune = prune_depth(root, text, &container, comment_markers);
                    Plan::Remove {
                        at: container,
                        prune,
                    }
                }
            })
        }
    }
}

/// Splits a leading UTF-8 byte-order mark off `text`.
pub(crate) fn split_bom(text: &str) -> (&str, &str) {
    match text.strip_prefix('\u{feff}') {
        Some(body) => ("\u{feff}", body),
        None => ("", text),
    }
}
