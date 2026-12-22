// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSONC adapter: jsonc-parser's AST as the reader, its CST as the
//! lossless editor
//! ([configuration.md, Format adapters](../../../docs/configuration.md#format-adapters)).
//! Comments and trailing commas are allowed; JSON5's extras are not, and the
//! reader and the editor parse with the same options.

use jsonc_parser::ast::{ObjectPropName, Value as Ast};
use jsonc_parser::common::Ranged;
use jsonc_parser::cst::{CstInputValue, CstObject, CstObjectProp, CstRootNode};
use jsonc_parser::{CollectOptions, CommentCollectionStrategy, ParseOptions, parse_to_ast};
use serde_json::Value;

use crate::Registry;
use crate::edit::{
    DefaultStyle, EditError, Format, Plan, SettingEdit, plan, remove_lines, split_bom,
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
    let tree = parse(text).map_err(|_syntax| EditError::Syntax)?;
    let plan = plan(&tree, text, kind, registry, edit, FORMAT)?;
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
/// often it is written.
pub(crate) fn without_table(text: &str, table: &str, name: &str) -> Result<String, EditError> {
    parse(text).map_err(|_syntax| EditError::Syntax)?;
    let (bom, body) = split_bom(text);
    let root = CstRootNode::parse(body, &options()).map_err(|_syntax| EditError::Syntax)?;
    let named = |object: &CstObject, name: &str| -> Vec<_> {
        object
            .properties()
            .into_iter()
            .filter(|p| p.decoded_name().as_deref() == Some(name))
            .collect()
    };
    let tables = root
        .object_value()
        .map_or_else(Vec::new, |o| named(&o, table));
    for table in tables.iter().filter_map(CstObjectProp::object_value) {
        for property in named(&table, name) {
            property.remove();
        }
    }
    Ok(format!("{bom}{root}"))
}

#[cfg(test)]
mod tests {
    use super::{PARSER_FAILED, SyntaxError, guarded};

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
