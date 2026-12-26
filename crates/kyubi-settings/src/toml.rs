// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The TOML adapter: `toml_edit`'s `Document`, which keeps spans, as the
//! reader, and its `DocumentMut` as the lossless editor. The file is parsed
//! twice because a `Document` loses its spans when it becomes mutable
//! ([configuration.md, Format adapters](../../../docs/configuration.md#format-adapters)).

use serde_json::Value;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value as TomlValue};

use crate::Registry;
use crate::edit::{
    DefaultStyle, EditError, Format, Plan, SettingEdit, plan, remove_lines, split_bom,
};
use crate::jsonc::{SyntaxError, guarded};
use crate::read::FileKind;
use crate::tree::{Entry, Node, NodeValue};

/// TOML writes new keys in tables and comments with `#`.
const FORMAT: Format = Format {
    style: DefaultStyle::Nested,
    comment_markers: &["#"],
};

fn shift(span: Option<std::ops::Range<usize>>, offset: usize) -> std::ops::Range<usize> {
    span.map_or(0..0, |s| s.start + offset..s.end + offset)
}

fn value_node(v: &TomlValue, offset: usize) -> Result<Node, SyntaxError> {
    let span = shift(v.span(), offset);
    let value = match v {
        TomlValue::String(s) => NodeValue::String(s.value().clone()),
        TomlValue::Integer(i) => NodeValue::Number((*i.value()).into()),
        TomlValue::Float(f) => {
            NodeValue::Number(serde_json::Number::from_f64(*f.value()).ok_or_else(|| {
                SyntaxError {
                    range: span.clone(),
                    message: "infinite and NaN numbers are not setting values".to_owned(),
                }
            })?)
        }
        TomlValue::Boolean(b) => NodeValue::Bool(*b.value()),
        TomlValue::Datetime(d) => NodeValue::String(d.value().to_string()),
        TomlValue::Array(a) => NodeValue::Array(
            a.iter()
                .map(|v| value_node(v, offset))
                .collect::<Result<_, _>>()?,
        ),
        TomlValue::InlineTable(t) => NodeValue::Object(entries(t, offset)?),
    };
    Ok(Node { span, value })
}

fn item_node(item: &Item, offset: usize) -> Result<Option<Node>, SyntaxError> {
    Ok(match item {
        Item::None => None,
        Item::Value(v) => Some(value_node(v, offset)?),
        Item::Table(t) => Some(Node {
            span: shift(t.span(), offset),
            value: NodeValue::Object(entries(t, offset)?),
        }),
        Item::ArrayOfTables(a) => Some(Node {
            span: shift(a.span(), offset),
            value: NodeValue::Array(
                a.iter()
                    .map(|t| {
                        Ok(Node {
                            span: shift(t.span(), offset),
                            value: NodeValue::Object(entries(t, offset)?),
                        })
                    })
                    .collect::<Result<_, SyntaxError>>()?,
            ),
        }),
    })
}

fn entries(table: &dyn TableLike, offset: usize) -> Result<Vec<Entry>, SyntaxError> {
    let mut out = Vec::new();
    for (key, item) in table.iter() {
        let key_span = shift(table.key(key).and_then(toml_edit::Key::span), offset);
        if let Some(value) = item_node(item, offset)? {
            out.push(Entry {
                key: key.to_owned(),
                key_span,
                value,
            });
        }
    }
    Ok(out)
}

/// Reads a TOML file into the reader's tree. Spans are byte offsets into
/// `text`, a byte-order mark included.
pub fn parse(text: &str) -> Result<Node, SyntaxError> {
    let (bom, body) = split_bom(text);
    let doc =
        guarded(text, move || toml_edit::Document::parse(body))?.map_err(|e| SyntaxError {
            range: shift(e.span(), bom.len()),
            message: e.message().to_owned(),
        })?;
    Ok(Node {
        span: 0..text.len(),
        value: NodeValue::Object(entries(doc.as_table(), bom.len())?),
    })
}

pub(crate) fn toml_value(value: &Value) -> Result<TomlValue, EditError> {
    Ok(match value {
        Value::Null => return Err(EditError::Unwritable),
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.into(),
            (None, Some(f)) => f.into(),
            (None, None) => return Err(EditError::Unwritable),
        },
        Value::String(s) => s.as_str().into(),
        Value::Array(items) => {
            let mut array = Array::new();
            for item in items {
                array.push(toml_value(item)?);
            }
            array.into()
        }
        Value::Object(map) => {
            let mut table = InlineTable::new();
            for (k, v) in map {
                table.insert(k, toml_value(v)?);
            }
            table.into()
        }
    })
}

/// The table-like item at an index path from the root.
fn table_at<'a>(
    root: &'a mut dyn TableLike,
    path: &[usize],
) -> Result<&'a mut dyn TableLike, EditError> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(root);
    };
    let key = root
        .iter()
        .nth(*first)
        .map(|(k, _)| k.to_owned())
        .ok_or(EditError::Ambiguous)?;
    let item = root.get_mut(&key).ok_or(EditError::Ambiguous)?;
    let next = item.as_table_like_mut().ok_or(EditError::Ambiguous)?;
    table_at(next, rest)
}

fn key_at(table: &dyn TableLike, index: usize) -> Result<String, EditError> {
    table
        .iter()
        .nth(index)
        .map(|(k, _)| k.to_owned())
        .ok_or(EditError::Ambiguous)
}

/// Replaces an item's value, keeping its decor (the spaces and a trailing
/// comment on the line). A table written with a header keeps the header and
/// gets the new entries.
fn replace(item: &mut Item, value: &Value) -> Result<(), EditError> {
    match (item, value) {
        (Item::Table(table), Value::Object(map)) => {
            table.clear();
            for (k, v) in map {
                table.insert(k, Item::Value(toml_value(v)?));
            }
        }
        (Item::Value(old), _) => {
            let decor = old.decor().clone();
            let mut new = toml_value(value)?;
            *new.decor_mut() = decor;
            *old = new;
        }
        (item, _) => *item = Item::Value(toml_value(value)?),
    }
    Ok(())
}

/// The item stored under `keys[at]` for a new entry. The first `headers`
/// keys become `[header]` tables, the rest dotted keys; inside an inline
/// table everything is inline.
fn build(
    keys: &[String],
    at: usize,
    headers: usize,
    value: &Value,
    inline: bool,
) -> Result<Item, EditError> {
    let Some(next) = keys.get(at + 1) else {
        return Ok(Item::Value(toml_value(value)?));
    };
    let child = build(keys, at + 1, headers, value, inline)?;
    if inline {
        let mut table = InlineTable::new();
        table.insert(
            next,
            child
                .into_value()
                .map_err(|_not_a_value| EditError::Unwritable)?,
        );
        return Ok(Item::Value(TomlValue::InlineTable(table)));
    }
    let mut table = Table::new();
    if at >= headers {
        table.set_dotted(true);
    } else if at + 1 < headers {
        // It holds only another header table, so it needs no `[x]` line.
        table.set_implicit(true);
    }
    table.insert(next, child);
    Ok(Item::Table(table))
}

/// Applies one edit to a TOML file, keeping every byte outside the edited
/// entry. Refuses a file with syntax errors.
pub fn edit(
    text: &str,
    kind: FileKind,
    registry: &Registry,
    edit: &SettingEdit,
) -> Result<String, EditError> {
    edit_by(text, |tree| plan(tree, text, kind, registry, edit, FORMAT))
}

/// Changes a TOML file as `plan` says for its tree, keeping every byte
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
    // toml_edit writes every line break as LF, so a CRLF file is edited as
    // LF and its breaks restored after. A file that mixes the two cannot be
    // restored and is refused.
    let crlf = body.contains("\r\n");
    let lf_body = body.replace("\r\n", "\n");
    if crlf && body.split("\r\n").any(|line| line.contains('\n')) {
        return Err(EditError::MixedLineEndings);
    }
    let mut doc: DocumentMut = lf_body.parse().map_err(|_parse| EditError::Syntax)?;
    let root: &mut dyn TableLike = doc.as_table_mut();
    match plan {
        Plan::Unchanged => return Ok(text.to_owned()),
        Plan::Replace { at, value } => {
            let (last, parents) = at.split_last().ok_or(EditError::Ambiguous)?;
            let table = table_at(root, parents)?;
            let key = key_at(table, *last)?;
            let item = table.get_mut(&key).ok_or(EditError::Ambiguous)?;
            replace(item, &value)?;
        }
        Plan::Remove { at, prune } => {
            // The outermost container the removal empties goes, and the
            // entry with it.
            let depth = at
                .len()
                .checked_sub(1 + prune)
                .ok_or(EditError::Ambiguous)?;
            let table = table_at(root, at.get(..depth).unwrap_or_default())?;
            let key = key_at(table, *at.get(depth).ok_or(EditError::Ambiguous)?)?;
            table.remove(&key);
        }
        Plan::Insert {
            container,
            keys,
            section_keys,
            value,
        } => {
            let at_root = container.is_empty();
            let in_inline = container_is_inline(root, &container)?;
            // Header tables: the section's own tables, and at the root the
            // setting's group, so a new key reads `[privacy.receipts]`.
            let setting_parts = keys.len().saturating_sub(section_keys);
            let headers = if in_inline {
                0
            } else if section_keys > 0 {
                section_keys
            } else if at_root && setting_parts > 1 {
                setting_parts - 1
            } else {
                0
            };
            let mut item = build(&keys, 0, headers, &value, in_inline)?;
            let first = keys.first().ok_or(EditError::Ambiguous)?;
            // A file of comments only, such as a new file's `#:schema` line,
            // holds them as the document's trailing text, which toml_edit
            // prints after every table. They lead the first entry instead.
            let leading = (doc.as_table().is_empty())
                .then(|| doc.trailing().as_str().map(str::to_owned))
                .flatten()
                .filter(|t| !t.is_empty());
            if let Some(mut text) = leading {
                // The entry starts on a line of its own.
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                let text = &text;
                doc.set_trailing("");
                if !set_leading(&mut item, text) {
                    doc.as_table_mut().insert(first, item);
                    let mut key = doc
                        .as_table_mut()
                        .key_mut(first)
                        .ok_or(EditError::Library)?;
                    key.leaf_decor_mut().set_prefix(text.as_str());
                    return Ok(finish(&doc, crlf, bom));
                }
            }
            let table = table_at(doc.as_table_mut(), &container)?;
            table.insert(first, item);
        }
    }
    Ok(finish(&doc, crlf, bom))
}

/// `text` without the entries of its top level named in `keys`, and what is
/// under them.
pub(crate) fn without_keys(text: &str, keys: &[&str]) -> Result<String, EditError> {
    let (bom, body) = split_bom(text);
    let crlf = body.contains("\r\n");
    let mut doc: DocumentMut = body
        .replace("\r\n", "\n")
        .parse()
        .map_err(|_parse| EditError::Syntax)?;
    for key in keys {
        doc.remove(key);
    }
    Ok(finish(&doc, crlf, bom))
}

/// Puts `text` before the first header a new item writes; `false` if it
/// writes no header, so the text must go before its key instead.
fn set_leading(item: &mut Item, text: &str) -> bool {
    let Item::Table(table) = item else {
        return false;
    };
    if table.is_dotted() {
        return false;
    }
    if !table.is_implicit() {
        table.decor_mut().set_prefix(text);
        return true;
    }
    table
        .iter_mut()
        .next()
        .is_some_and(|(_, child)| set_leading(child, text))
}

fn finish(doc: &DocumentMut, crlf: bool, bom: &str) -> String {
    let out = doc.to_string();
    let out = if crlf { out.replace('\n', "\r\n") } else { out };
    format!("{bom}{out}")
}

fn container_is_inline(root: &mut dyn TableLike, path: &[usize]) -> Result<bool, EditError> {
    let Some((last, parents)) = path.split_last() else {
        return Ok(false);
    };
    let parent = table_at(root, parents)?;
    let key = key_at(parent, *last)?;
    Ok(matches!(
        parent.get(&key),
        Some(Item::Value(TomlValue::InlineTable(_)))
    ))
}
