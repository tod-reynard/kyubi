// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a setting's value looks like, read from its type's schema, so that
//! the settings editor gives each setting a widget of its type without a
//! hand-written table
//! ([configuration.md, The settings UI](../../../docs/configuration.md#the-settings-ui);
//! D150). Reading a schema is a conversion of a library's type (EX-5):
//! a schema of no other known form is [`Shape::Json`], which any value can
//! be typed as.

use schemars::generate::SchemaSettings;
use serde_json::{Map, Value};

use crate::SettingMeta;
use crate::schema::{enum_descriptions, plain_text};

/// The word a number's setting takes for leaving it to Kyubi.
pub const AUTO: &str = "auto";

/// One value of a [`Shape::Choice`] or a [`Shape::Set`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The value as a file holds it, such as `ctrl-enter`.
    pub value: String,
    /// What a reader sees, such as `Ctrl enter`.
    pub label: String,
    /// What the value does, as plain text; empty when undocumented.
    pub description: String,
}

/// The form of a setting's values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// `true` or `false`.
    Toggle,
    /// One of the values listed.
    Choice(Vec<Choice>),
    /// A whole number, within its bounds where it has them.
    Number {
        /// The least value.
        min: Option<i64>,
        /// The greatest value.
        max: Option<i64>,
        /// Whether it can be `auto` too.
        auto: bool,
    },
    /// Text.
    Text,
    /// Any number of the values listed, in their order.
    Set(Vec<Choice>),
    /// A list of words.
    Words,
    /// One of the values listed for each name somebody gives one to.
    Table(Vec<Choice>),
    /// Anything else, written as JSON.
    Json,
}

impl Shape {
    /// The form of `meta`'s values.
    #[must_use]
    pub fn of(meta: &SettingMeta) -> Self {
        let mut generator = SchemaSettings::draft2020_12()
            .with(|s| s.inline_subschemas = true)
            .into_generator();
        let mut schema = (meta.schema)(&mut generator).to_value();
        enum_descriptions(&mut schema);
        schema.as_object().map_or(Self::Json, Self::read)
    }

    fn read(schema: &Map<String, Value>) -> Self {
        if let Some(values) = schema.get("enum").and_then(Value::as_array) {
            let texts = schema.get("markdownEnumDescriptions");
            let choices: Option<Vec<Choice>> = values
                .iter()
                .enumerate()
                .map(|(i, value)| {
                    let value = value.as_str()?;
                    let text = texts
                        .and_then(|t| t.get(i))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    Some(Choice {
                        value: value.to_owned(),
                        label: label(value),
                        description: one_line(&plain_text(text)),
                    })
                })
                .collect();
            return choices.map_or(Self::Json, Self::Choice);
        }
        if let Some([number, other]) = schema
            .get("anyOf")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            && let Some(Self::Number { min, max, .. }) = number.as_object().map(Self::read)
            && other.get("const").is_some_and(|word| word == AUTO)
        {
            return Self::Number {
                min,
                max,
                auto: true,
            };
        }
        let bound = |name: &str| schema.get(name).and_then(Value::as_i64);
        match schema.get("type").and_then(Value::as_str) {
            Some("boolean") => Self::Toggle,
            Some("integer") => Self::Number {
                min: bound("minimum"),
                max: bound("maximum"),
                auto: false,
            },
            Some("string") => Self::Text,
            Some("array") => match schema.get("items").cloned() {
                Some(mut items) => {
                    enum_descriptions(&mut items);
                    match items.as_object().map(Self::read) {
                        Some(Self::Choice(choices)) => Self::Set(choices),
                        Some(Self::Text) => Self::Words,
                        _ => Self::Json,
                    }
                }
                None => Self::Json,
            },
            Some("object") if !schema.contains_key("properties") => {
                let Some(mut each) = schema.get("additionalProperties").cloned() else {
                    return Self::Json;
                };
                enum_descriptions(&mut each);
                match each.as_object().map(Self::read) {
                    Some(Self::Choice(choices)) => Self::Table(choices),
                    _ => Self::Json,
                }
            }
            _ => Self::Json,
        }
    }

    /// The form's name in the semantic snapshot.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Choice(_) => "choice",
            Self::Number { .. } => "number",
            Self::Text => "text",
            Self::Set(_) => "set",
            Self::Words => "words",
            Self::Table(_) => "table",
            Self::Json => "json",
        }
    }

    /// `value` as a text field starts out: text without its quotes, a list's
    /// words with commas between them where no word needs more, a table's
    /// entries as `name = value` with commas between them on the same terms,
    /// and anything else as JSON. [`Shape::typed`] reads it back.
    #[must_use]
    pub fn edit_text(&self, value: &Value) -> String {
        match (self, value) {
            (Self::Words | Self::Set(_), Value::Array(words)) => {
                let plain: Option<Vec<&str>> = words
                    .iter()
                    .map(|w| w.as_str().filter(|w| is_plain_word(w)))
                    .collect();
                plain.map_or_else(|| value.to_string(), |w| w.join(", "))
            }
            (Self::Table(_), Value::Object(entries)) => {
                let plain: Option<Vec<String>> = entries
                    .iter()
                    .map(|(name, value)| {
                        let value = value.as_str()?;
                        (is_plain_word(name) && !name.contains('='))
                            .then(|| format!("{name} = {value}"))
                    })
                    .collect();
                plain.map_or_else(|| value.to_string(), |entries| entries.join(", "))
            }
            (_, Value::String(text)) => text.clone(),
            _ => value.to_string(),
        }
    }

    /// What was typed, as the text [`SettingMeta::value_from_text`] reads:
    /// a list typed as words becomes a JSON list, a table typed as
    /// `name = value` a JSON object, and anything else stays as it is.
    #[must_use]
    pub fn typed(&self, text: &str) -> String {
        if matches!(self, Self::Table(_)) && !text.trim_start().starts_with('{') {
            let entries: Option<Map<String, Value>> = text
                .split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(|entry| {
                    let (name, value) = entry.split_once('=')?;
                    let (name, value) = (name.trim(), value.trim());
                    (!name.is_empty()).then(|| (name.to_owned(), Value::String(value.to_owned())))
                })
                .collect();
            return entries.map_or_else(|| text.to_owned(), |e| Value::Object(e).to_string());
        }
        if !matches!(self, Self::Words | Self::Set(_)) || text.trim_start().starts_with('[') {
            return text.to_owned();
        }
        let words = text.split(',').map(str::trim).filter(|w| !w.is_empty());
        Value::Array(words.map(|w| Value::String(w.to_owned())).collect()).to_string()
    }
}

/// Whether a list's word can stand between commas and be read back.
fn is_plain_word(word: &str) -> bool {
    !word.is_empty() && word.trim() == word && !word.contains(',') && !word.starts_with(['[', '{'])
}

/// A value's name for a reader: `first-in-session` is `First in session`.
fn label(value: &str) -> String {
    let words = value.replace(['-', '_'], " ");
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Text with its line breaks as spaces: a doc comment's are where the
/// source wrapped.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
