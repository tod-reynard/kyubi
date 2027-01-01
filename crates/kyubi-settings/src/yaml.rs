// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The YAML adapter: serde-saphyr, with spans and its default budget, as the
//! reader, and kyubi's own editor under D40's weaker guarantee
//! ([configuration.md, Format adapters](../../../docs/configuration.md#format-adapters)).
//!
//! yaml-edit 0.3.6 re-indents the values it writes, so it failed the full
//! lossless property test
//! ([Q8](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
//! The editor ([`edit`]) writes each value's text itself and uses
//! yaml-edit's lexer only to bound values and to find anchors, aliases and
//! merge keys. An edit keeps the file's meaning and every byte outside the
//! edited entry, comments included; a replaced value may not keep the
//! file's style.
//!
//! The reader takes YAML 1.2 Core booleans only, so bare `on`, `off`, `yes`
//! and `no` are strings, and forwards duplicate keys so they can be
//! diagnosed. Anchors, aliases and merge keys are read. Only the first
//! document is read; a further one is reported.

use std::fmt;

use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde_saphyr::{DuplicateKeyPolicy, Spanned};

use crate::edit::split_bom;
use crate::jsonc::{SyntaxError, guarded};
use crate::tree::{Entry, Node, NodeValue};

mod editor;

pub use editor::edit;
pub(crate) use editor::edit_by;

/// A parsed YAML value before spans are attached.
enum Raw {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Seq(Vec<Spanned<Raw>>),
    Map(Vec<(Spanned<KeyText>, Spanned<Raw>)>),
}

/// A mapping key as text; scalars of any type are read as their text.
struct KeyText(String);

struct RawVisitor;

impl<'de> Visitor<'de> for RawVisitor {
    type Value = Raw;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a YAML value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Raw, E> {
        Ok(Raw::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<Raw, E> {
        Ok(Raw::Null)
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Raw, E> {
        Ok(Raw::Bool(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Raw, E> {
        Ok(Raw::Number(v.into()))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Raw, E> {
        Ok(Raw::Number(v.into()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Raw, E> {
        serde_json::Number::from_f64(v)
            .map(Raw::Number)
            .ok_or_else(|| E::custom("infinite and NaN numbers are not setting values"))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Raw, E> {
        Ok(Raw::String(v.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Raw, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<Spanned<Raw>>()? {
            items.push(item);
        }
        Ok(Raw::Seq(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Raw, A::Error> {
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<Spanned<KeyText>>()? {
            entries.push((key, map.next_value::<Spanned<Raw>>()?));
        }
        Ok(Raw::Map(entries))
    }
}

impl<'de> Deserialize<'de> for Raw {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(RawVisitor)
    }
}

struct KeyVisitor;

impl Visitor<'_> for KeyVisitor {
    type Value = KeyText;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a scalar mapping key")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<KeyText, E> {
        Ok(KeyText(v.to_owned()))
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<KeyText, E> {
        Ok(KeyText(v.to_string()))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<KeyText, E> {
        Ok(KeyText(v.to_string()))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<KeyText, E> {
        Ok(KeyText(v.to_string()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<KeyText, E> {
        Ok(KeyText(v.to_string()))
    }

    fn visit_unit<E: de::Error>(self) -> Result<KeyText, E> {
        Ok(KeyText(String::new()))
    }
}

impl<'de> Deserialize<'de> for KeyText {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(KeyVisitor)
    }
}

/// The byte span of a spanned value, shifted past a BOM.
fn span_of<T>(s: &Spanned<T>, offset: usize) -> std::ops::Range<usize> {
    let span = s.referenced.span();
    let start = span
        .byte_offset()
        .and_then(|o| usize::try_from(o).ok())
        .unwrap_or(0);
    let len = span
        .byte_len()
        .and_then(|o| usize::try_from(o).ok())
        .unwrap_or(0);
    start + offset..start + len + offset
}

fn node(raw: Spanned<Raw>, offset: usize) -> Node {
    let mut span = span_of(&raw, offset);
    let value = match raw.value {
        Raw::Null => NodeValue::Null,
        Raw::Bool(b) => NodeValue::Bool(b),
        Raw::Number(n) => NodeValue::Number(n),
        Raw::String(s) => NodeValue::String(s),
        Raw::Seq(items) => NodeValue::Array(items.into_iter().map(|i| node(i, offset)).collect()),
        Raw::Map(entries) => NodeValue::Object(
            entries
                .into_iter()
                .map(|(k, v)| Entry {
                    key_span: span_of(&k, offset),
                    key: k.value.0,
                    value: node(v, offset),
                })
                .collect(),
        ),
    };
    // A collection's span ends where its last descendant ends.
    let end = match &value {
        NodeValue::Array(items) => items.iter().map(|i| i.span.end).max(),
        NodeValue::Object(entries) => entries
            .iter()
            .map(|e| e.value.span.end.max(e.key_span.end))
            .max(),
        _ => None,
    };
    if let Some(end) = end {
        span.end = span.end.max(end);
    }
    Node { span, value }
}

/// A YAML file as read: the first document, and a problem with any further
/// document, which is not read.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The first document.
    pub root: Node,
    /// Set when the file holds more than one document.
    pub further_documents: Option<SyntaxError>,
}

/// The byte offset of a 1-based line and character column in `body`.
fn offset_of(body: &str, line: u64, column: u64) -> Option<usize> {
    let line = usize::try_from(line).ok()?.checked_sub(1)?;
    let column = usize::try_from(column).ok()?.checked_sub(1)?;
    let start: usize = body.split_inclusive('\n').take(line).map(str::len).sum();
    let rest = body.get(start..)?;
    Some(
        start
            + rest
                .char_indices()
                .nth(column)
                .map_or(rest.len(), |(i, _)| i),
    )
}

fn syntax_error(e: &serde_saphyr::Error, offset: usize, text: &str) -> SyntaxError {
    let body = text.get(offset..).unwrap_or_default();
    let start = e
        .location()
        .and_then(|l| {
            l.span()
                .byte_offset()
                .and_then(|o| usize::try_from(o).ok())
                .or_else(|| offset_of(body, l.line(), l.column()))
        })
        .map_or(0, |o| (o + offset).min(text.len()));
    SyntaxError {
        range: start..start,
        message: e.to_string(),
    }
}

/// Reads a YAML file into the reader's tree. Spans are byte offsets into
/// `text`, a byte-order mark included.
pub fn parse(text: &str) -> Result<Parsed, SyntaxError> {
    let (bom, body) = split_bom(text);
    let documents: Vec<Spanned<Raw>> = guarded(
        text,
        move || -> Result<Vec<Spanned<Raw>>, serde_saphyr::Error> {
            let mut options = serde_saphyr::Options::default();
            options.strict_booleans = true;
            options.duplicate_keys = DuplicateKeyPolicy::PassThrough;
            options.budget = Some(serde_saphyr::Budget::default());
            serde_saphyr::from_str_multiple_with_options(body, options)
        },
    )?
    .map_err(|e| syntax_error(&e, bom.len(), text))?;
    let mut documents = documents.into_iter();
    let mut root = documents.next().map_or_else(
        || Node {
            span: text.len()..text.len(),
            value: NodeValue::Null,
        },
        |raw| node(raw, bom.len()),
    );
    if matches!(root.value, NodeValue::Null) {
        root.value = NodeValue::Object(Vec::new());
    }
    let further_documents = documents.next().map(|second| {
        let start = span_of(&second, bom.len()).start;
        SyntaxError {
            range: start..start,
            message: "only the first YAML document is read; remove the others".to_owned(),
        }
    });
    Ok(Parsed {
        root,
        further_documents,
    })
}
