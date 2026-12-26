// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's keymap file, `<config>/keymap.*`, as far as it can be read
//! without knowing any action (D531;
//! [ui-and-keyboard.md, User keymap files](../../../docs/ui-and-keyboard.md#user-keymap-files)):
//! one file in any of the settings files' three formats, whose `bindings`
//! list holds an entry for each binding.
//!
//! What the entries' actions, arguments, keys and conditions mean is
//! `kyubi-ui`'s to check, which knows GPUI. An entry with a mistake in its
//! form is left out here, with a diagnostic, and the others are kept.

use std::ops::Range;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::read::{Diagnostic, Severity};
use crate::schema::FileFormat;
use crate::store::{Located, SettingsError, file_diagnostic, io, locate, parse};
use crate::tree::{Entry, Node, NodeValue, line_col};
use crate::write::{WriteError, create};

/// The keymap file's name without its extension.
pub const STEM: &str = "keymap";

/// The schema's file name under `<config>/schemas/`.
pub const SCHEMA_FILE: &str = "keymap.schema.json";

/// A value of the file with the bytes it stands at.
#[derive(Debug, Clone, PartialEq)]
pub struct At<T> {
    /// The value.
    pub value: T,
    /// Bytes.
    pub span: Range<usize>,
}

/// One entry of `bindings`.
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapEntry {
    /// Each of its bindings, as written.
    pub keys: Vec<At<String>>,
    /// The action's name, or `None` for `false`: the keys are taken away.
    pub action: At<Option<String>>,
    /// The action's arguments.
    pub args: Option<At<Value>>,
    /// Where it holds.
    pub when: Option<At<String>>,
}

/// What stands where the keymap file may be.
#[derive(Debug, Clone, PartialEq)]
pub enum KeymapRead {
    /// There is no file, or more than one, so there are no entries.
    None,
    /// There is a file and it could not be read as a keymap at all, as while
    /// it is half saved.
    Unread,
    /// Its entries, in file order.
    Entries(Vec<KeymapEntry>),
}

/// The keymap file as it was read.
#[derive(Clone)]
pub struct KeymapFile {
    /// Where it is; `None` when there is none, or two.
    pub path: Option<PathBuf>,
    /// Its text.
    pub text: String,
    /// What it holds.
    pub read: KeymapRead,
    /// Its problems, in file order.
    pub diagnostics: Vec<Diagnostic>,
}

// By hand, so that no file text gets into a log.
impl std::fmt::Debug for KeymapFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeymapFile")
            .field("bytes", &self.text.len())
            .field("diagnostics", &self.diagnostics.len())
            .finish_non_exhaustive()
    }
}

/// Reads the keymap file of a configuration directory.
///
/// # Errors
///
/// The directory cannot be looked at, or the file cannot be read.
pub fn load(config: &Path) -> Result<KeymapFile, SettingsError> {
    let mut file = KeymapFile {
        path: None,
        text: String::new(),
        read: KeymapRead::None,
        diagnostics: Vec::new(),
    };
    let Located { files, blocked } = locate(config, STEM)?;
    if blocked {
        file.read = KeymapRead::Unread;
        file.diagnostics.push(file_diagnostic(
            "",
            0..0,
            "not-a-file",
            "the keymap file's name leads to no file",
        ));
        return Ok(file);
    }
    let (path, format) = match files.as_slice() {
        [] => return Ok(file),
        [one] => one.clone(),
        [..] => {
            file.diagnostics.push(file_diagnostic(
                "",
                0..0,
                "two-files",
                "there is more than one keymap file; none is used",
            ));
            return Ok(file);
        }
    };
    let bytes = std::fs::read(&path).map_err(io("file read"))?;
    file.path = Some(path);
    if let Ok(text) = String::from_utf8(bytes) {
        (file.read, file.diagnostics) = read(&text, format);
        file.text = text;
    } else {
        file.read = KeymapRead::Unread;
        file.diagnostics.push(file_diagnostic(
            "",
            0..0,
            "syntax",
            "the file is not UTF-8 text",
        ));
    }
    Ok(file)
}

/// Where the keymap file is, for the user to edit; one that is not there yet
/// is made in `format`, as [`new_file`] writes it.
///
/// # Errors
///
/// There are two, or something else in the file's place, or it cannot be
/// written.
pub fn file_to_edit(config: &Path, format: FileFormat) -> Result<PathBuf, WriteError> {
    let Located { files, blocked } = locate(config, STEM)?;
    match files.as_slice() {
        _ if blocked => Err(WriteError::NotAFile),
        [] => {
            let path = config.join(format!("{STEM}.{}", format.extension()));
            create(&path, &new_file(format))?;
            Ok(path)
        }
        [(path, _)] => Ok(path.clone()),
        [..] => Err(WriteError::TwoFiles),
    }
}

/// Reads a keymap file's text.
pub fn read(text: &str, format: FileFormat) -> (KeymapRead, Vec<Diagnostic>) {
    let syntax = |range, message: &str| {
        (
            KeymapRead::Unread,
            vec![file_diagnostic(text, range, "syntax", message)],
        )
    };
    let root = match parse(text, format) {
        Ok((root, None)) => root,
        Ok((_, Some(e))) | Err(e) => return syntax(e.range, &e.message),
    };
    let mut reader = Reader {
        text,
        diagnostics: Vec::new(),
    };
    let entries = match &root.value {
        // A file of comments alone is an empty mapping in TOML, and nothing
        // at all in YAML.
        NodeValue::Null => Vec::new(),
        NodeValue::Object(members) => reader.file(members),
        _ => return syntax(root.span, "the file's top level is not an object"),
    };
    let mut diagnostics = reader.diagnostics;
    diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
    (KeymapRead::Entries(entries), diagnostics)
}

/// A diagnostic of a keymap file's text.
pub fn diagnostic(
    text: &str,
    range: Range<usize>,
    severity: Severity,
    code: &'static str,
    message: String,
) -> Diagnostic {
    Diagnostic {
        start: line_col(text, range.start),
        range,
        severity,
        code,
        key: None,
        message,
    }
}

struct Reader<'t> {
    text: &'t str,
    diagnostics: Vec<Diagnostic>,
}

/// The members of an entry.
const MEMBERS: [&str; 5] = ["keys", "action", "args", "when", "context"];

impl Reader<'_> {
    fn error(&mut self, range: &Range<usize>, code: &'static str, message: String) {
        self.diagnostics.push(diagnostic(
            self.text,
            range.clone(),
            Severity::Error,
            code,
            message,
        ));
    }

    fn file(&mut self, members: &[Entry]) -> Vec<KeymapEntry> {
        let mut lists = Vec::new();
        for member in members {
            match member.key.as_str() {
                "$schema" => {}
                "bindings" => lists.push(member),
                key => self.error(
                    &member.key_span,
                    "unknown-key",
                    format!("`{key}` means nothing in a keymap file, which holds `bindings`"),
                ),
            }
        }
        let list = match lists.as_slice() {
            [] => return Vec::new(),
            [one] => one,
            [_, again, ..] => {
                self.error(
                    &again.key_span,
                    "duplicate",
                    "`bindings` is given more than once; none of them is used".to_owned(),
                );
                return Vec::new();
            }
        };
        match &list.value.value {
            NodeValue::Null => Vec::new(),
            NodeValue::Array(items) => items.iter().filter_map(|item| self.entry(item)).collect(),
            _ => {
                self.error(
                    &list.value.span,
                    "type",
                    "`bindings` is a list of entries".to_owned(),
                );
                Vec::new()
            }
        }
    }

    /// One entry, or `None` with what is wrong with it.
    fn entry(&mut self, item: &Node) -> Option<KeymapEntry> {
        let before = self.diagnostics.len();
        let Some(members) = item.entries() else {
            self.error(
                &item.span,
                "type",
                "an entry has `keys` and an `action`".to_owned(),
            );
            return None;
        };
        for (at, member) in members.iter().enumerate() {
            if !MEMBERS.contains(&member.key.as_str()) {
                self.error(
                    &member.key_span,
                    "unknown-key",
                    format!(
                        "`{}` means nothing in an entry; it has `keys`, `action`, `args` and `when`",
                        member.key
                    ),
                );
            } else if members.iter().take(at).any(|m| m.key == member.key) {
                self.error(
                    &member.key_span,
                    "duplicate",
                    format!("`{}` is given more than once in one entry", member.key),
                );
            }
        }
        let get = |name: &str| members.iter().find(|m| m.key == name);
        for name in ["keys", "action"] {
            if get(name).is_none() {
                self.error(
                    &item.span,
                    "missing-key",
                    format!("the entry has no `{name}`"),
                );
            }
        }
        let keys = get("keys").map(|m| self.keys(&m.value));
        let action = get("action").and_then(|m| self.action(&m.value));
        let args = get("args").map(|m| At {
            value: m.value.to_json(),
            span: m.value.span.clone(),
        });
        if let (Some(args), Some(At { value: None, .. })) = (&args, &action) {
            self.error(
                &args.span,
                "unknown-key",
                "`args` are an action's, and `action = false` is none".to_owned(),
            );
        }
        let when = match (get("when"), get("context")) {
            (Some(_), Some(again)) => {
                self.error(
                    &again.key_span,
                    "duplicate",
                    "`context` is another name for `when`; give one of them".to_owned(),
                );
                None
            }
            (one, other) => one.or(other).and_then(|member| self.text_of(member)),
        };
        if self.diagnostics.len() > before {
            return None;
        }
        Some(KeymapEntry {
            keys: keys?,
            action: action?,
            args,
            when,
        })
    }

    fn action(&mut self, node: &Node) -> Option<At<Option<String>>> {
        let value = match &node.value {
            NodeValue::String(name) => Some(name.clone()),
            NodeValue::Bool(false) => None,
            _ => {
                self.error(
                    &node.span,
                    "type",
                    "`action` is an action's name, or `false` to take the keys away".to_owned(),
                );
                return None;
            }
        };
        Some(At {
            value,
            span: node.span.clone(),
        })
    }

    fn keys(&mut self, node: &Node) -> Vec<At<String>> {
        let items = match &node.value {
            NodeValue::Array(items) => items.as_slice(),
            _ => std::slice::from_ref(node),
        };
        if items.is_empty() {
            self.error(&node.span, "type", "`keys` names no key".to_owned());
        }
        let mut keys = Vec::new();
        for item in items {
            match &item.value {
                NodeValue::String(text) if !text.trim().is_empty() => keys.push(At {
                    value: text.clone(),
                    span: item.span.clone(),
                }),
                _ => self.error(
                    &item.span,
                    "type",
                    "`keys` is a binding such as `\"ctrl-k\"`, or a list of them".to_owned(),
                ),
            }
        }
        keys
    }

    fn text_of(&mut self, member: &Entry) -> Option<At<String>> {
        if let NodeValue::String(text) = &member.value.value {
            Some(At {
                value: text.clone(),
                span: member.value.span.clone(),
            })
        } else {
            self.error(
                &member.value.span,
                "type",
                format!("`{}` is a condition in quotes", member.key),
            );
            None
        }
    }
}

/// The lines that explain a new file, without the format's comment sign.
const INTRODUCTION: [&str; 7] = [
    "Your keyboard shortcuts. They come on top of the built-in ones, and the",
    "last entry for a key wins where several hold in the same place.",
    "",
    "`secondary` is Command on macOS and Ctrl elsewhere. `when` says where an",
    "entry holds, and may ask for os=linux, os=macos or os=windows, so one file",
    "can serve every computer. `action = false` takes a key away. An editor that",
    "reads the schema above completes the actions' names.",
];

/// The text of a keymap file kyubi creates: the reference to its schema, an
/// explanation, and examples that are commented out.
pub fn new_file(format: FileFormat) -> String {
    let schema = format!("./schemas/{SCHEMA_FILE}");
    let (sign, head, example, tail) = match format {
        // Tombi reads the reference only in a comment of its own at the
        // file's start.
        FileFormat::Toml => (
            "#",
            format!("#:schema {schema}\n\n"),
            "#\n\
             # [[bindings]]\n\
             # keys = \"secondary-shift-l\"\n\
             # action = \"workspace::OpenLog\"\n\
             # when = \"Workspace && os!=macos\"\n",
            "",
        ),
        FileFormat::Yaml => (
            "#",
            format!("# yaml-language-server: $schema={schema}\n\n"),
            "#\n\
             # bindings:\n\
             #   - keys: secondary-shift-l\n\
             #     action: workspace::OpenLog\n\
             #     when: Workspace && os!=macos\n",
            "",
        ),
        FileFormat::Jsonc => (
            "  //",
            format!("{{\n  \"$schema\": \"{schema}\",\n"),
            "  \"bindings\": [\n    \
             // { \"keys\": \"secondary-shift-l\", \"action\": \"workspace::OpenLog\", \
             \"when\": \"Workspace && os!=macos\" }\n",
            "  ]\n}\n",
        ),
    };
    let mut out = head;
    for line in INTRODUCTION {
        out.push_str(sign);
        if !line.is_empty() {
            out.push(' ');
            out.push_str(line);
        }
        out.push('\n');
    }
    out.push_str(example);
    out.push_str(tail);
    out
}
