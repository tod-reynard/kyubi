// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tree every format reader produces: values with byte spans, objects as
//! ordered entry lists so duplicate keys survive to be diagnosed
//! ([configuration.md, Pipeline](../../../docs/configuration.md#pipeline)).

use std::ops::Range;

/// A value with its byte span in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Bytes of the value in the file, BOM included in the offsets.
    pub span: Range<usize>,
    /// The value.
    pub value: NodeValue,
}

/// A parsed value. `Null` is kept so it can be diagnosed.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeValue {
    /// `null`, or a YAML key with no value.
    Null,
    /// A bool.
    Bool(bool),
    /// A number.
    Number(serde_json::Number),
    /// A string.
    String(String),
    /// An array or sequence.
    Array(Vec<Node>),
    /// An object, table or mapping, in file order.
    Object(Vec<Entry>),
}

/// One key of an object, as written (a flat key keeps its dots).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The decoded key.
    pub key: String,
    /// Bytes of the key.
    pub key_span: Range<usize>,
    /// The value.
    pub value: Node,
}

impl Node {
    /// The entries of an object, or `None`.
    pub fn entries(&self) -> Option<&[Entry]> {
        match &self.value {
            NodeValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    /// The value as JSON. A duplicate key keeps its last value; the
    /// normaliser diagnoses duplicates before this is used for a setting.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value;
        match &self.value {
            NodeValue::Null => Value::Null,
            NodeValue::Bool(b) => Value::Bool(*b),
            NodeValue::Number(n) => Value::Number(n.clone()),
            NodeValue::String(s) => Value::String(s.clone()),
            NodeValue::Array(items) => Value::Array(items.iter().map(Node::to_json).collect()),
            NodeValue::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|e| (e.key.clone(), e.value.to_json()))
                    .collect(),
            ),
        }
    }

    /// Whether the value holds a `null` anywhere.
    pub fn contains_null(&self) -> bool {
        match &self.value {
            NodeValue::Null => true,
            NodeValue::Array(items) => items.iter().any(Node::contains_null),
            NodeValue::Object(entries) => entries.iter().any(|e| e.value.contains_null()),
            NodeValue::Bool(_) | NodeValue::Number(_) | NodeValue::String(_) => false,
        }
    }
}

/// A 1-based line and a 1-based column counted in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    /// Line, from 1.
    pub line: usize,
    /// Column in characters, from 1.
    pub column: usize,
}

/// The line and column of byte `offset` in `text`.
pub fn line_col(text: &str, offset: usize) -> LineCol {
    let before = text.get(..offset.min(text.len())).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before.get(line_start..).map_or(0, |s| s.chars().count());
    LineCol {
        line: before.matches('\n').count() + 1,
        column: column + 1,
    }
}
