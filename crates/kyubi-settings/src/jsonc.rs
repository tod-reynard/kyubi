// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSONC adapter: jsonc-parser's AST as the reader, its CST as the
//! lossless editor
//! ([configuration.md, Format adapters](../../../docs/configuration.md#format-adapters)).
//! Comments and trailing commas are allowed; JSON5's extras are not, and the
//! reader and the editor parse with the same options.

use jsonc_parser::ast::{ObjectPropName, Value as Ast};
use jsonc_parser::common::Ranged;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use jsonc_parser::{CollectOptions, CommentCollectionStrategy, ParseOptions, parse_to_ast};
use serde_json::Value;

use crate::Registry;
use crate::edit::{
    DefaultStyle, EditError, Format, Plan, SettingEdit, plan, remove_lines, skip_trivia, split_bom,
};
use crate::read::FileKind;
use crate::tree::{Entry, Node, NodeValue};

/// A file that does not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct SyntaxError {
    /// Bytes, from the start of the file.
    pub range: std::ops::Range<usize>,
    /// The parser's message.
    pub message: String,
}

/// The message of the syntax error a reader gives when its parser library
/// panicked on the file instead of returning an error.
pub const PARSER_FAILED: &str = "the file could not be parsed: the parser stopped on it";

/// Runs a parser library on a file's text and turns a panic inside it into
/// a syntax error over the whole file, so that a file the library cannot
/// read is refused as any other malformed one is, never stopping kyubi
/// (D113; `toml_edit` 0.25.21 panicked on some malformed files).
///
/// Sound to catch: `parse` may borrow the text and nothing else that
/// outlives it, since `UnwindSafe` is required here, not asserted, so the
/// caller can see no value the panic left half-changed, and what the
/// library built is dropped while unwinding. The libraries keep no other
/// state between calls that a panic could leave behind: `toml_edit`'s and
/// `toml_parser`'s statics exist only under their `debug` feature, which is
/// off; jsonc-parser has none; serde-saphyr's thread-locals are each set
/// back by a guard's `Drop`, which unwinding runs (their sources read on
/// 2026-12-19). Release builds unwind (the root `Cargo.toml`). The panic
/// hook still runs first, so the panic is reported, and the fuzz targets
/// still stop on it: libfuzzer-sys's hook aborts before any unwinding.
pub(crate) fn guarded<R>(
    text: &str,
    parse: impl FnOnce() -> R + std::panic::UnwindSafe,
) -> Result<R, SyntaxError> {
    std::panic::catch_unwind(parse).map_err(|_payload| SyntaxError {
        range: 0..text.len(),
        message: PARSER_FAILED.to_owned(),
    })
}

/// JSONC writes new keys flat and comments with `//` and `/*`.
const FORMAT: Format = Format {
    style: DefaultStyle::Flat,
    comment_markers: &["//", "/*"],
};

fn options() -> ParseOptions {
    ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    }
}

fn span(range: jsonc_parser::common::Range, offset: usize) -> std::ops::Range<usize> {
    range.start + offset..range.end + offset
}

fn node(value: Ast<'_>, offset: usize) -> Result<Node, SyntaxError> {
    let range = span(value.range(), offset);
    let value = match value {
        Ast::NullKeyword(_) => NodeValue::Null,
        Ast::BooleanLit(b) => NodeValue::Bool(b.value),
        Ast::StringLit(s) => NodeValue::String(s.value.into_owned()),
        Ast::NumberLit(n) => {
            NodeValue::Number(serde_json::from_str(n.value).map_err(|e| SyntaxError {
                range: range.clone(),
                message: format!("not a number: {e}"),
            })?)
        }
        Ast::Array(a) => NodeValue::Array(
            a.elements
                .into_iter()
                .map(|v| node(v, offset))
                .collect::<Result<_, _>>()?,
        ),
        Ast::Object(o) => NodeValue::Object(
            o.properties
                .into_iter()
                .map(|p| {
                    let key_span = span(p.name.range(), offset);
                    let key = match p.name {
                        ObjectPropName::String(s) => s.value.into_owned(),
                        ObjectPropName::Word(w) => w.value.to_owned(),
                    };
                    Ok(Entry {
                        key,
                        key_span,
                        value: node(p.value, offset)?,
                    })
                })
                .collect::<Result<_, _>>()?,
        ),
    };
    Ok(Node { span: range, value })
}

/// Reads a JSONC file into the reader's tree. Spans are byte offsets into
/// `text`, a byte-order mark included.
pub fn parse(text: &str) -> Result<Node, SyntaxError> {
    let (bom, body) = split_bom(text);
    let parsed = guarded(text, move || {
        let collect = CollectOptions {
            comments: CommentCollectionStrategy::Off,
            tokens: false,
        };
        parse_to_ast(body, &collect, &options())
    })?
    .map_err(|e| SyntaxError {
        range: span(e.range(), bom.len()),
        message: e.kind().to_string(),
    })?;
    match parsed.value {
        Some(value) => node(value, bom.len()),
        None => Ok(Node {
            span: text.len()..text.len(),
            value: NodeValue::Object(Vec::new()),
        }),
    }
}

fn input(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(input).collect()),
        Value::Object(map) => {
            CstInputValue::Object(map.iter().map(|(k, v)| (k.clone(), input(v))).collect())
        }
    }
}

fn nest(keys: &[String], value: &Value) -> CstInputValue {
    match keys.split_first() {
        None => input(value),
        Some((first, rest)) => CstInputValue::Object(vec![(first.clone(), nest(rest, value))]),
    }
}

fn object_at(root: &CstRootNode, path: &[usize]) -> Result<CstObject, EditError> {
    let mut obj = root.object_value().ok_or(EditError::Ambiguous)?;
    for &i in path {
        let prop = obj
            .properties()
            .into_iter()
            .nth(i)
            .ok_or(EditError::Ambiguous)?;
        obj = prop.object_value().ok_or(EditError::Ambiguous)?;
    }
    Ok(obj)
}

/// Applies one edit to a JSONC file, keeping every byte outside the edited
/// entry. Refuses a file with syntax errors.
pub fn edit(
    text: &str,
    kind: FileKind,
    registry: &Registry,
    edit: &SettingEdit,
) -> Result<String, EditError> {
    edit_by(text, |tree| plan(tree, text, kind, registry, edit, FORMAT))
}

/// Changes a JSONC file as `plan` says for its tree, keeping every byte
/// outside the edited entry. Refuses a file with syntax errors.
pub(crate) fn edit_by(
    text: &str,
    plan: impl FnOnce(&Node) -> Result<Plan, EditError>,
) -> Result<String, EditError> {
    let tree = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let plan = plan(&tree)?;
    if let Plan::Remove { at, prune } = &plan
        && let Some(out) = remove_lines(text, &tree, at, *prune, FORMAT)
    {
        parse(&out).map_err(|_reparse| EditError::Library)?;
        return Ok(out);
    }
    let (bom, body) = split_bom(text);
    let root = CstRootNode::parse(body, &options()).map_err(|_syntax| EditError::Syntax)?;
    match plan {
        Plan::Unchanged => return Ok(text.to_owned()),
        Plan::Replace { at, value } => {
            let (last, parents) = at.split_last().ok_or(EditError::Ambiguous)?;
            let obj = object_at(&root, parents)?;
            let prop = obj
                .properties()
                .into_iter()
                .nth(*last)
                .ok_or(EditError::Ambiguous)?;
            prop.set_value(input(&value));
        }
        Plan::Remove { at, prune } => {
            // The outermost container the removal empties goes, and the
            // entry with it.
            let depth = at
                .len()
                .checked_sub(1 + prune)
                .ok_or(EditError::Ambiguous)?;
            let obj = object_at(&root, at.get(..depth).unwrap_or_default())?;
            let index = *at.get(depth).ok_or(EditError::Ambiguous)?;
            let prop = obj
                .properties()
                .into_iter()
                .nth(index)
                .ok_or(EditError::Ambiguous)?;
            prop.remove();
        }
        Plan::Insert {
            container,
            keys,
            value,
            ..
        } => {
            let obj = if container.is_empty() && root.value().is_none() {
                root.object_value_or_set()
            } else {
                object_at(&root, &container)?
            };
            let (first, rest) = keys.split_first().ok_or(EditError::Ambiguous)?;
            obj.append(first, nest(rest, &value));
        }
    }
    Ok(format!("{bom}{root}"))
}

/// `text` without anything at the literal path `[table, name]`, however
/// often it is written: each entry goes with everything up to the next one,
/// the comments behind it included, since those are its text's
/// ([`table_text`]).
pub(crate) fn without_table(text: &str, table: &str, name: &str) -> Result<String, EditError> {
    let root = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let mut entries: Vec<&Entry> = root
        .entries()
        .unwrap_or_default()
        .iter()
        .filter(|e| e.key == table)
        .flat_map(|e| e.value.entries().unwrap_or_default())
        .filter(|e| e.key == name)
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.key_span.start));
    let mut out = text.to_owned();
    for entry in entries {
        let start = text
            .get(..entry.key_span.start)
            .map_or(0, |t| t.trim_end_matches([' ', '\t']).len());
        let mut end = skip_trivia(text, entry.value.span.end, FORMAT, true);
        if text.get(end..).is_some_and(|t| t.starts_with(',')) {
            end += 1;
        }
        out.replace_range(start..end, "");
    }
    parse(&out).map_err(|_syntax| EditError::Library)?;
    Ok(out)
}

fn cst(text: &str) -> Result<(&str, CstRootNode), EditError> {
    parse(text).map_err(|_syntax| EditError::Syntax)?;
    let (bom, body) = split_bom(text);
    let root = CstRootNode::parse(body, &options()).map_err(|_syntax| EditError::Syntax)?;
    Ok((bom, root))
}

/// Whether a text that parses holds comments and spaces only.
pub(crate) fn is_empty(text: &str) -> bool {
    cst(text).is_ok_and(|(_, root)| root.value().is_none())
}

/// `text` without the entries of its object named `key`.
pub(crate) fn without_key(text: &str, key: &str) -> Result<String, EditError> {
    let (bom, root) = cst(text)?;
    let entries = root
        .object_value()
        .map_or_else(Vec::new, |o| o.properties());
    for entry in entries {
        if entry.decoded_name().as_deref() == Some(key) {
            entry.remove();
        }
    }
    Ok(format!("{bom}{root}"))
}

/// The one entry at the literal path `[table, name]` of `text`, if there is
/// one.
fn table_entry(text: &str, table: &str, name: &str) -> Result<Option<Entry>, EditError> {
    let root = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let one = |entries: Option<&[Entry]>, name: &str| {
        let mut found = entries.unwrap_or_default().iter().filter(|e| e.key == name);
        match (found.next(), found.next()) {
            (Some(entry), None) => Ok(Some(entry.clone())),
            (None, _) => Ok(None),
            (Some(_), Some(_)) => Err(EditError::Duplicate),
        }
    };
    match one(root.entries(), table)? {
        Some(table) => one(table.value.entries(), name),
        None => Ok(None),
    }
}

/// The text of the object at the literal path `[table, name]`: everything
/// between its key's colon and the comma or brace after it, comments
/// included, moved left by the depth its closing brace has, and with one line
/// break at its end.
pub(crate) fn table_text(text: &str, table: &str, name: &str) -> Result<Option<String>, EditError> {
    let Some(entry) = table_entry(text, table, name)? else {
        return Ok(None);
    };
    let colon = skip_trivia(text, entry.key_span.end, FORMAT, true);
    let end = skip_trivia(text, entry.value.span.end, FORMAT, true);
    let after = text.get(colon..end).and_then(|t| t.strip_prefix(':'));
    let own = after.ok_or(EditError::Ambiguous)?;
    // One break after the colon, and what indents the next entry, are the
    // surroundings' and not the text's.
    let own = own
        .strip_prefix("\r\n")
        .or_else(|| own.strip_prefix('\n'))
        .unwrap_or_else(|| own.trim_start_matches([' ', '\t']));
    let own = own.trim_end();
    let depth = own
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.len() - last.trim_start_matches(' ').len());
    let indent = " ".repeat(depth);
    let moved = depth > 0
        && own
            .lines()
            .skip(1)
            .all(|line| line.trim().is_empty() || line.starts_with(&indent));
    let mut out = if moved {
        own.split_inclusive('\n')
            .enumerate()
            .map(|(i, line)| {
                if i == 0 {
                    line
                } else {
                    line.strip_prefix(&indent)
                        .unwrap_or_else(|| line.trim_start_matches(' '))
                }
            })
            .collect()
    } else {
        own.to_owned()
    };
    out.push('\n');
    Ok(Some(out))
}

/// `text` with `own`, the text of an object, at the literal path
/// `[table, name]`, where nothing is. It becomes the table's first entry,
/// with its comma on a line of its own, so that comments at its end stay its
/// own whatever is written after it.
pub(crate) fn with_table(
    text: &str,
    table: &str,
    name: &str,
    own: &str,
) -> Result<String, EditError> {
    let (bom, root) = cst(text)?;
    root.object_value_or_set()
        .object_value_or_create(table)
        .ok_or(EditError::Ambiguous)?;
    let made = format!("{bom}{root}");
    let tree = parse(&made).map_err(|_syntax| EditError::Library)?;
    let at = tree
        .entries()
        .unwrap_or_default()
        .iter()
        .find(|e| e.key == table)
        .map(|e| e.value.span.start + 1)
        .ok_or(EditError::Library)?;
    let (Some(before), Some(after)) = (made.get(..at), made.get(at..)) else {
        return Err(EditError::Library);
    };
    let own = own.strip_prefix('\u{feff}').unwrap_or(own);
    let name = Value::from(name);
    let out = format!("{before}\n    {name}:\n{own}\n,{after}");
    parse(&out).map_err(|_syntax| EditError::Library)?;
    Ok(out)
}

/// `text` with a `settings_parent` in the table at the literal path
/// `[table, name]`, which is made if it is not there.
pub(crate) fn pinned(
    text: &str,
    table: &str,
    name: &str,
    parent: &str,
) -> Result<String, EditError> {
    let (bom, root) = cst(text)?;
    root.object_value_or_set()
        .object_value_or_create(table)
        .and_then(|tables| tables.object_value_or_create(name))
        .ok_or(EditError::Ambiguous)?
        .append("settings_parent", CstInputValue::String(parent.to_owned()));
    Ok(format!("{bom}{root}"))
}

/// The line [`with_first`] writes, without the comma after it.
fn first_line(key: &str, value: &str) -> String {
    let (key, value) = (Value::from(key), Value::from(value));
    format!("\n  {key}: {value}")
}

/// `text` with the string `value` as the first entry of its object, under a
/// `key` it does not have, on a line of its own.
pub(crate) fn with_first(text: &str, key: &str, value: &str) -> Result<String, EditError> {
    let root = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let entries = root.entries().ok_or(EditError::Ambiguous)?;
    let at = root.span.start + 1;
    let (Some(before), Some(after)) = (text.get(..at), text.get(at..)) else {
        return Err(EditError::Ambiguous);
    };
    let comma = if entries.is_empty() { "" } else { "," };
    let line = if after.starts_with(['\n', '\r']) {
        ""
    } else {
        "\n"
    };
    Ok(format!(
        "{before}{}{comma}{line}{after}",
        first_line(key, value)
    ))
}

/// `text` without the entries of its object named `key`: exactly without
/// what [`with_first`] wrote for `value`, where that still stands.
pub(crate) fn without_first(text: &str, key: &str, value: &str) -> Result<String, EditError> {
    let root = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let at = root.span.start + 1;
    let line = first_line(key, value);
    let cut = |line: &str| {
        let (before, after) = (text.get(..at)?, text.get(at..)?);
        let rest = after.strip_prefix(line)?;
        let rest = rest.strip_prefix(',').unwrap_or(rest);
        Some(format!("{before}{rest}"))
    };
    match cut(&line).or_else(|| cut(&line.replace('\n', "\r\n"))) {
        Some(out) if !has_key(&out, key) => Ok(out),
        _ if has_key(text, key) => without_key(text, key),
        _ => Ok(text.to_owned()),
    }
}

/// Whether the object of a text that parses has an entry named `key`.
fn has_key(text: &str, key: &str) -> bool {
    parse(text).is_ok_and(|root| {
        root.entries()
            .unwrap_or_default()
            .iter()
            .any(|e| e.key == key)
    })
}

/// `text`, which parses to `root`, with spaces in the place of the entries
/// of its object named `key`.
pub(crate) fn blanked(text: &str, root: &Node, key: &str) -> String {
    let mut out = text.to_owned();
    for entry in root.entries().unwrap_or_default() {
        if entry.key != key {
            continue;
        }
        let mut end = skip_trivia(text, entry.value.span.end, FORMAT, true);
        if text.get(end..).is_some_and(|t| t.starts_with(',')) {
            end += 1;
        }
        let range = entry.key_span.start..end;
        let blank: String = text
            .get(range.clone())
            .unwrap_or_default()
            .bytes()
            .map(|b| if b == b'\n' { '\n' } else { ' ' })
            .collect();
        out.replace_range(range, &blank);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{PARSER_FAILED, SyntaxError, guarded};

    /// `/*/` opens a comment that the next `*/` closes (B620).
    #[test]
    fn a_comment_that_starts_with_a_slash_is_skipped_whole() {
        let skip = |text| crate::edit::skip_trivia(text, 0, super::FORMAT, false);
        for text in ["/*/*/x", "/*/ a */x", "/**/x", " /* a */ x"] {
            assert_eq!(skip(text), text.len() - 1, "{text}");
        }
        assert_eq!(skip("/*/x"), 0, "it never ends");
    }

    #[test]
    fn a_parser_that_panics_gives_a_syntax_error_over_the_whole_file() {
        let text = "x = 1\n";
        let result = guarded(text, || -> u8 { panic!("a parser library's own panic") });
        assert_eq!(
            result,
            Err(SyntaxError {
                range: 0..text.len(),
                message: PARSER_FAILED.to_owned(),
            })
        );
    }

    #[test]
    fn a_parser_that_returns_is_passed_through() {
        assert_eq!(guarded("x = 1\n", || 7_u8), Ok(7));
    }
}
