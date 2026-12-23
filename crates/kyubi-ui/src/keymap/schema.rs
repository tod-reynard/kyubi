// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSON Schema of the user's keymap file (D531): the names of the
//! actions with what each does, and the arguments of those that have some,
//! so that a text editor completes them.
//!
//! The schema helps while the file is written. What an entry means is
//! [`super::user::check`]'s to say, which knows more, such as what a `when`
//! may hold.

use std::path::Path;

use kyubi_settings::keymap::SCHEMA_FILE;
use kyubi_settings::schema::{WriteSchemasError, write_schema};
use serde_json::{Map, Value, json};

use super::user::{actions, generator};

/// Writes the schema into `<config>/schemas/`, unless the file there is the
/// same. Returns whether it wrote.
///
/// # Errors
///
/// The directory or the file cannot be read or written.
pub fn write(config: &Path) -> Result<bool, WriteSchemasError> {
    write_schema(&config.join("schemas"), SCHEMA_FILE, &text())
}

/// The schema's text.
pub fn text() -> String {
    format!("{:#}\n", schema())
}

/// The schema.
pub fn schema() -> Value {
    // One list of names, so that a name with a typing slip is one error and
    // not one for every action. `enumDescriptions` is VS Code's.
    let mut names = vec![Value::Bool(false)];
    let mut descriptions = vec!["Take the keys away.".to_owned()];
    let mut plain = Vec::new();
    let mut with_arguments = Vec::new();
    for action in actions() {
        names.push(Value::from(action.name));
        descriptions.push(action.documentation.map_or_else(String::new, one_line));
        let Some(args) = (action.json_schema)(&mut generator()) else {
            plain.push(action.name);
            continue;
        };
        let args = arguments(args.to_value());
        let needed = args
            .get("required")
            .and_then(Value::as_array)
            .is_some_and(|names| !names.is_empty());
        let mut then = json!({ "properties": { "args": args } });
        if let Some(then) = then.as_object_mut().filter(|_| needed) {
            then.insert("required".to_owned(), json!(["args"]));
        }
        with_arguments.push(json!({
            "if": named(&json!({ "const": action.name })),
            "then": then,
        }));
    }
    let mut rules = vec![json!({
        "if": named(&json!({ "enum": plain })),
        "then": { "properties": { "args": false } },
    })];
    rules.append(&mut with_arguments);
    json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "title": "Kyubi keyboard shortcuts",
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "$schema": { "type": "string" },
            "bindings": {
                "description": "The shortcuts. Where several hold for a key in the same \
                    place, the last one wins, and each wins over a built-in one there.",
                "type": "array",
                "items": { "$ref": "#/definitions/entry" },
            },
        },
        "definitions": {
            "keys": {
                "type": "string",
                "minLength": 1,
                "examples": ["secondary-j", "f4", "g g"],
            },
            "entry": {
                "type": "object",
                "additionalProperties": false,
                "required": ["keys", "action"],
                "properties": {
                    "keys": {
                        "description": "A key with its modifiers, such as `secondary-j`, \
                            several pressed in turn, such as `g g`, or a list of these. \
                            `secondary` is Command on macOS and Ctrl elsewhere; the others \
                            are `ctrl`, `alt`, `shift` and `cmd`.",
                        "anyOf": [
                            { "$ref": "#/definitions/keys" },
                            {
                                "type": "array",
                                "minItems": 1,
                                "items": { "$ref": "#/definitions/keys" },
                            },
                        ],
                    },
                    "action": {
                        "description": "What the keys do, or `false` to take them away.",
                        "enum": names,
                        "enumDescriptions": descriptions,
                    },
                    // Said out loud, since Tombi takes an object whose schema
                    // is silent for a closed one.
                    "args": {
                        "description": "The action's arguments.",
                        "additionalProperties": true,
                    },
                    "when": {
                        "description": "Where the shortcut holds, such as `Timeline && \
                            !Input`; everywhere without it. `os=linux`, `os=macos` and \
                            `os=windows` ask for the operating system.",
                        "type": "string",
                        "examples": ["Timeline && !Input", "Workspace && os=macos"],
                    },
                    "context": {
                        "description": "Another name for `when`.",
                        "type": "string",
                    },
                },
                "allOf": rules,
            },
        },
    })
}

/// An entry whose action is `name`.
fn named(name: &Value) -> Value {
    json!({ "properties": { "action": name }, "required": ["action"] })
}

/// The schema of an action's arguments, without what only its own document
/// needs, and closed to a member the action has not, as the loader is.
fn arguments(mut schema: Value) -> Value {
    if let Some(object) = schema.as_object_mut() {
        object.remove("$schema");
        object.remove("title");
        if object.contains_key("properties") {
            object.insert("additionalProperties".to_owned(), Value::Bool(false));
        }
    } else if schema == Value::Bool(true) {
        return Value::Object(Map::new());
    }
    schema
}

/// The words of a doc comment, without its line breaks.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use kyubi_settings::keymap::new_file;
    use kyubi_settings::schema::FileFormat;

    use super::*;

    fn valid(value: &Value) -> bool {
        jsonschema::validator_for(&schema())
            .expect("the schema compiles")
            .is_valid(value)
    }

    fn one(entry: &Value) -> bool {
        valid(&json!({ "bindings": [entry] }))
    }

    /// The schema takes what the loader takes, and marks a slip in an
    /// action's name, in its arguments and in a member.
    #[test]
    fn the_schema_knows_the_actions_and_their_arguments() {
        assert!(valid(&json!({})));
        for entry in [
            json!({ "keys": "f4", "action": "timeline::SelectNextRow" }),
            json!({ "keys": ["f4", "g g"], "action": false, "when": "os=macos" }),
            json!({ "keys": "f4", "action": "workspace::ToggleDock", "args": { "side": "left" } }),
        ] {
            assert!(one(&entry), "{entry}");
        }
        for entry in [
            json!({ "keys": "f4" }),
            json!({ "keys": [], "action": false }),
            json!({ "keys": "f4", "action": true }),
            json!({ "keys": "f4", "action": "timeline::SelectNxtRow" }),
            json!({ "keys": "f4", "action": "timeline::SelectNextRow", "args": {} }),
            json!({ "keys": "f4", "action": "workspace::ToggleDock" }),
            json!({ "keys": "f4", "action": "workspace::ToggleDock", "args": { "side": "up" } }),
            json!({ "keys": "f4", "action": "timeline::SelectNextRow", "where": "Timeline" }),
        ] {
            assert!(!one(&entry), "{entry}");
        }
    }

    /// A new keymap file is one the schema takes, whatever its format, and
    /// says where the schema is.
    #[test]
    fn a_new_file_fits_the_schema() {
        let text = new_file(FileFormat::Jsonc);
        let body: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        let value: Value = serde_json::from_str(&body).expect("JSON without its comments");
        assert!(valid(&value), "{value}");
        let schema = Path::new("./schemas").join(SCHEMA_FILE);
        assert_eq!(value["$schema"].as_str().map(Path::new), Some(&*schema));
        let first = format!("#:schema ./schemas/{SCHEMA_FILE}\n\n");
        assert!(new_file(FileFormat::Toml).starts_with(&first));
    }
}
