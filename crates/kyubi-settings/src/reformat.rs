// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A settings or keymap file written again in another format
//! ([configuration.md, Another format](../../../docs/configuration.md#another-format)).
//!
//! The settings are written in the order they stand in, each with the
//! comments above it and behind it, in the new format's usual style. How the
//! old file was laid out is not kept. The new text is read before anything is
//! written, and has to give what the old one gave.
//!
//! The new file is written before the old one is put aside. If kyubi stops
//! between the two there are two files, which counts as a file that cannot
//! be read, so the settings stand at their safest (D147); with none, they
//! would be at their defaults.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Registry;
use crate::edit::EditError;
use crate::keymap;
use crate::schema::{FileFormat, SchemaFile, new_file};
use crate::store::{FileId, Settings, SettingsError, io, locate, parse};
use crate::toml::toml_value;
use crate::tree::{Entry, Node, NodeValue};
use crate::write::{WriteError, write_atomic};

/// Why a file was not written in another format. Nothing has changed then.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReformatError {
    /// There is no file.
    #[error("there is no file to convert")]
    NoFile,
    /// It has the format already.
    #[error("the file has this format already")]
    Already,
    /// A part of it cannot be read, and would be lost.
    #[error("a part of the file cannot be read; repair it first")]
    Unread,
    /// The new text did not give what the old one gives. This is kyubi's bug.
    #[error("the new file would not say the same; nothing was written")]
    Differs,
    /// The old file could not be put aside.
    #[error("the old file could not be put aside; nothing was changed")]
    Aside,
    /// The file could not be found, read or written.
    #[error(transparent)]
    Write(#[from] WriteError),
}

impl From<SettingsError> for ReformatError {
    fn from(e: SettingsError) -> Self {
        Self::Write(e.into())
    }
}

/// What was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reformatted {
    /// The new file.
    pub path: PathBuf,
    /// The old one, under the name it was put aside.
    pub aside: PathBuf,
}

impl Settings {
    /// Writes the application's or a profile's file, or the user policy, in
    /// another format, puts the old one aside, and reads the new one.
    ///
    /// # Errors
    ///
    /// See [`ReformatError`].
    pub fn reformat(&mut self, id: &FileId, to: FileFormat) -> Result<Reformatted, ReformatError> {
        if !matches!(
            id,
            FileId::Application | FileId::Profile(_) | FileId::UserPolicy
        ) {
            return Err(WriteError::NotWritable.into());
        }
        let found = self.located(id)?;
        let (path, from) = one(&found.files, found.blocked)?;
        let old = text_of(&path)?;
        let before = self.pipeline(id, &old, from)?;
        if !before.unread.is_empty() {
            return Err(ReformatError::Unread);
        }
        let new = settings_text(self.registry(), id.schema(), &old, from, to)?;
        let after = self
            .pipeline(id, &new, to)
            .map_err(|_error| ReformatError::Differs)?;
        if !after.unread.is_empty()
            || before.sections != after.sections
            || before.extends != after.extends
            || before.settings_parents != after.settings_parents
        {
            return Err(ReformatError::Differs);
        }
        let done = swap(&path, &old, to, &new)?;
        self.reload()?;
        Ok(done)
    }
}

/// Writes the keymap file of a configuration directory in another format and
/// puts the old one aside.
///
/// # Errors
///
/// See [`ReformatError`].
pub fn reformat_keymap(config: &Path, to: FileFormat) -> Result<Reformatted, ReformatError> {
    let found = locate(config, keymap::STEM)?;
    let (path, from) = one(&found.files, found.blocked)?;
    let old = text_of(&path)?;
    let read = |text: &str, format| {
        let (read, diagnostics) = keymap::read(text, format);
        let keymap::KeymapRead::Entries(entries) = read else {
            return None;
        };
        let plain = |entry: keymap::KeymapEntry| {
            (
                entry.keys.into_iter().map(|k| k.value).collect::<Vec<_>>(),
                entry.action.value,
                entry.args.map(|a| a.value),
                entry.when.map(|w| w.value),
            )
        };
        diagnostics
            .is_empty()
            .then(|| entries.into_iter().map(plain).collect::<Vec<_>>())
    };
    let before = read(&old, from).ok_or(ReformatError::Unread)?;
    let new = keymap_text(&old, from, to)?;
    if read(&new, to).as_ref() != Some(&before) {
        return Err(ReformatError::Differs);
    }
    swap(&path, &old, to, &new)
}

/// The one file of a scope.
fn one(
    files: &[(PathBuf, FileFormat)],
    blocked: bool,
) -> Result<(PathBuf, FileFormat), ReformatError> {
    match files {
        _ if blocked => Err(WriteError::NotAFile.into()),
        [] => Err(ReformatError::NoFile),
        [one] => Ok(one.clone()),
        [..] => Err(WriteError::TwoFiles.into()),
    }
}

fn text_of(path: &Path) -> Result<String, ReformatError> {
    let bytes = std::fs::read(path).map_err(io("file read"))?;
    String::from_utf8(bytes).map_err(|_error| ReformatError::Unread)
}

/// Writes `new` beside the file at `path` and puts that one aside, unless it
/// has changed since `old` was read.
fn swap(path: &Path, old: &str, to: FileFormat, new: &str) -> Result<Reformatted, ReformatError> {
    let target = path.with_extension(to.extension());
    if target == path || target.exists() {
        return Err(ReformatError::Already);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let aside = (0..100_u8)
        .map(|n| match n {
            0 => path.with_file_name(format!("{name}.bak")),
            n => path.with_file_name(format!("{name}.bak{n}")),
        })
        .find(|aside| std::fs::symlink_metadata(aside).is_err())
        .ok_or(ReformatError::Aside)?;
    if text_of(path)? != old {
        return Err(WriteError::Conflict.into());
    }
    write_atomic(&target, new)?;
    if std::fs::rename(path, &aside).is_err() {
        // The new file is ours, and the old one still says the same.
        let _removed = std::fs::remove_file(&target);
        return Err(ReformatError::Aside);
    }
    Ok(Reformatted {
        path: target,
        aside,
    })
}

/// One line of a file: a setting, or a member of a keymap's entry.
struct Leaf {
    /// The condition block it stands in, or none.
    block: Vec<String>,
    /// The parts of its key; one for a key kyubi does not know, as written.
    key: Vec<String>,
    value: Value,
    /// Where its key begins and its value ends in the old text.
    span: std::ops::Range<usize>,
    /// The comments on the lines above it.
    above: Vec<String>,
    /// The comment behind it.
    behind: Option<String>,
}

impl Leaf {
    fn new(block: &[String], key: Vec<String>, entry: &Entry) -> Self {
        Self {
            block: block.to_vec(),
            key,
            value: entry.value.to_json(),
            span: entry.key_span.start..entry.value.span.end,
            above: Vec::new(),
            behind: None,
        }
    }
}

/// The comments that belong to no line.
#[derive(Default)]
struct Loose {
    head: Vec<String>,
    foot: Vec<String>,
}

/// The text of a settings file in the format `to`.
fn settings_text(
    registry: &Registry,
    file: SchemaFile,
    old: &str,
    from: FileFormat,
    to: FileFormat,
) -> Result<String, ReformatError> {
    if from == to {
        return Err(ReformatError::Already);
    }
    let root = tree(old, from)?;
    let mut leaves = Vec::new();
    collect(
        registry,
        root.entries().unwrap_or(&[]),
        &[],
        "",
        &mut leaves,
    );
    let loose = attach(&mut leaves, comments(old, from, &root), old);
    settings_lines(&leaves, &loose, file, to).map_err(|e| WriteError::from(e).into())
}

/// The default of every setting as a file in the format `to`, each with what
/// it does above it (`kyubi config defaults`).
///
/// # Errors
///
/// A default does not serialize.
pub fn defaults_text(registry: &Registry, to: FileFormat) -> Result<String, EditError> {
    let defaults = registry
        .defaults()
        .map_err(|_error| EditError::Unwritable)?;
    let mut leaves = Vec::new();
    let mut unset = Vec::new();
    for (key, value) in defaults {
        // TOML has no `null`; a setting without a default is only named.
        if value.is_null() {
            unset.push(format!("{key} has no default"));
            continue;
        }
        leaves.push(Leaf {
            block: Vec::new(),
            key: key.split('.').map(str::to_owned).collect(),
            value,
            span: 0..0,
            above: Vec::new(),
            behind: None,
        });
    }
    let loose = Loose {
        head: vec!["Every setting with its default.".to_owned()],
        foot: unset,
    };
    settings_lines(&leaves, &loose, SchemaFile::Application, to)
}

fn tree(text: &str, format: FileFormat) -> Result<Node, ReformatError> {
    match parse(text, format) {
        Ok((root, None)) => Ok(root),
        _ => Err(ReformatError::Unread),
    }
}

/// The settings of an object, in file order. `name` is the key so far.
fn collect(
    registry: &Registry,
    entries: &[Entry],
    block: &[String],
    name: &str,
    out: &mut Vec<Leaf>,
) {
    for entry in entries {
        if name.is_empty() && block.is_empty() && entry.key == "$schema" {
            continue;
        }
        let inner = entry.value.entries().filter(|inner| !inner.is_empty());
        if let Some(inner) = inner
            && name.is_empty()
            && entry.key.starts_with('[')
        {
            let mut block = block.to_vec();
            block.push(entry.key.clone());
            collect(registry, inner, &block, "", out);
            continue;
        }
        let full = if name.is_empty() {
            entry.key.clone()
        } else {
            format!("{name}.{}", entry.key)
        };
        if registry.named(&full).is_some() {
            let key = full.split('.').map(str::to_owned).collect();
            out.push(Leaf::new(block, key, entry));
        } else if let Some(inner) = inner {
            collect(registry, inner, block, &full, out);
        } else {
            out.push(Leaf::new(block, vec![full], entry));
        }
    }
}

/// A comment of the old file, without its sign.
struct Comment {
    at: usize,
    end: usize,
    lines: Vec<String>,
    /// Whether nothing but blanks stands before it on its line.
    alone: bool,
}

/// The comments of a file, in order. What is in quotes is none, and nor is
/// what a YAML value holds without them.
fn comments(text: &str, format: FileFormat, root: &Node) -> Vec<Comment> {
    let mut scalars = Vec::new();
    if format == FileFormat::Yaml {
        spans(root, &mut scalars);
    }
    let bytes = text.as_bytes();
    let starts = |at: usize, sign: &str| {
        bytes
            .get(at..)
            .is_some_and(|rest| rest.starts_with(sign.as_bytes()))
    };
    let after = |at: usize, sign: &str| {
        let rest = text.get(at..).unwrap_or_default();
        rest.find(sign).map_or(text.len(), |i| at + i)
    };
    let mut out: Vec<Comment> = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let (end, lines) = match (format, byte) {
            (FileFormat::Toml, b'"' | b'\'') | (FileFormat::Jsonc, b'"') => {
                at = quoted(bytes, at);
                continue;
            }
            (FileFormat::Toml, b'#') => (after(at, "\n"), at + 1),
            (FileFormat::Yaml, b'#')
                if !scalars.iter().any(|s| s.contains(&at))
                    && at
                        .checked_sub(1)
                        .and_then(|b| bytes.get(b))
                        .is_none_or(u8::is_ascii_whitespace) =>
            {
                (after(at, "\n"), at + 1)
            }
            (FileFormat::Jsonc, b'/') if starts(at, "//") => (after(at, "\n"), at + 2),
            (FileFormat::Jsonc, b'/') if starts(at, "/*") => (after(at + 2, "*/"), at + 2),
            _ => {
                at += 1;
                continue;
            }
        };
        let line = text.get(..at).unwrap_or_default();
        let line = line.rsplit('\n').next().unwrap_or_default();
        let said = text.get(lines..end).unwrap_or_default();
        out.push(Comment {
            at,
            end,
            lines: said
                .lines()
                .map(|line| {
                    let line = line.trim().trim_start_matches('*').trim();
                    line.replace(|c: char| c.is_control(), " ")
                })
                .filter(|line| !is_reference(line))
                .collect(),
            alone: line.trim().is_empty(),
        });
        at = end;
    }
    out.retain(|c| !c.lines.is_empty());
    out
}

/// Whether a comment names the schema, which the new file does in its way.
fn is_reference(line: &str) -> bool {
    line.starts_with(":schema ") || line.starts_with("yaml-language-server:")
}

/// The end of the text in quotes that begins at `at`: TOML's four kinds, of
/// which JSON has one.
fn quoted(bytes: &[u8], at: usize) -> usize {
    let quote = bytes.get(at).copied().unwrap_or(b'"');
    let three = [quote; 3];
    let rest = |from: usize| bytes.get(from..).unwrap_or_default();
    let close: &[u8] = if rest(at).starts_with(&three) {
        &three
    } else {
        std::slice::from_ref(&quote)
    };
    let mut i = at + close.len();
    while i < bytes.len() {
        if quote == b'"' && bytes.get(i) == Some(&b'\\') {
            i += 2;
        } else if rest(i).starts_with(close) {
            i += close.len();
            // `""""` ends a text whose last character is a quotation mark.
            while close.len() == 3 && bytes.get(i) == Some(&quote) {
                i += 1;
            }
            return i;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// The places of every key and every single value.
fn spans(node: &Node, out: &mut Vec<std::ops::Range<usize>>) {
    match &node.value {
        NodeValue::Object(entries) => {
            for entry in entries {
                out.push(entry.key_span.clone());
                spans(&entry.value, out);
            }
        }
        NodeValue::Array(items) => {
            for item in items {
                spans(item, out);
            }
        }
        _ => out.push(node.span.clone()),
    }
}

/// Gives each comment to the line it stands behind or above, and returns the
/// rest: what stands at the top before an empty line, and at the end.
fn attach(leaves: &mut [Leaf], comments: Vec<Comment>, text: &str) -> Loose {
    let mut loose = Loose::default();
    let between = |from: usize, to: usize| text.get(from..to).unwrap_or_default();
    let first = leaves.iter().map(|l| l.span.start).min();
    // The head ends at the first empty line behind a comment.
    let mut head_ends = None;
    for (i, comment) in comments.iter().enumerate() {
        let next = comments.get(i + 1).map(|c| c.at).into_iter().chain(first);
        let next = next.filter(|&n| n >= comment.end).min();
        let Some(next) = next.filter(|_| first.is_some_and(|f| comment.at < f)) else {
            break;
        };
        if between(comment.end, next).matches('\n').count() > 1 {
            head_ends = Some(comment.end);
            break;
        }
    }
    for comment in comments {
        if head_ends.is_some_and(|end| comment.end <= end) {
            loose.head.extend(comment.lines);
            continue;
        }
        let behind = leaves
            .iter_mut()
            .filter(|l| l.span.end <= comment.at)
            .max_by_key(|l| l.span.end)
            .filter(|l| !comment.alone && !between(l.span.end, comment.at).contains('\n'));
        if let Some(leaf) = behind {
            let said = comment.lines.join(" ");
            leaf.behind = Some(match leaf.behind.take() {
                Some(before) => format!("{before} {said}"),
                None => said,
            });
            continue;
        }
        let below = leaves
            .iter_mut()
            .filter(|l| l.span.end > comment.at)
            .min_by_key(|l| l.span.start);
        match below {
            Some(leaf) => leaf.above.extend(comment.lines),
            None => loose.foot.extend(comment.lines),
        }
    }
    loose
}

/// Writes comment lines.
fn say(out: &mut String, indent: &str, sign: &str, lines: &[String]) {
    for line in lines {
        let _infallible = writeln!(out, "{}", format!("{indent}{sign} {line}").trim_end());
    }
}

fn behind(leaf: &Leaf, sign: &str) -> String {
    leaf.behind
        .as_ref()
        .map_or_else(String::new, |said| format!(" {sign} {said}"))
}

/// A key or a table's name in TOML.
fn toml_path(parts: &[String]) -> String {
    let parts: Vec<String> = parts
        .iter()
        .map(|part| toml_edit::Key::new(part).to_string())
        .collect();
    parts.join(".")
}

/// The settings as a file.
fn settings_lines(
    leaves: &[Leaf],
    loose: &Loose,
    file: SchemaFile,
    to: FileFormat,
) -> Result<String, EditError> {
    let mut out = new_file(file, to);
    match to {
        FileFormat::Toml => {
            toml_settings(&mut out, leaves, loose)?;
        }
        FileFormat::Yaml => {
            out.push('\n');
            blocks(&mut out, leaves, loose, "#", 0, |leaf, _| {
                Ok(format!("{}: {}", yaml_key(&leaf.key.join(".")), leaf.value))
            })?;
        }
        FileFormat::Jsonc => {
            // The object is open until the last line is written.
            let reference = out.trim_end().trim_end_matches('}').trim_end().to_owned();
            out = reference;
            out.push_str(if leaves.is_empty() { "\n" } else { ",\n" });
            blocks(&mut out, leaves, loose, "//", 1, |leaf, _| {
                Ok(format!(
                    "{}: {}",
                    Value::from(leaf.key.join(".")),
                    leaf.value
                ))
            })?;
            out.push_str("}\n");
        }
    }
    Ok(out)
}

fn toml_settings(out: &mut String, leaves: &[Leaf], loose: &Loose) -> Result<(), EditError> {
    say(out, "", "#", &loose.head);
    if !loose.head.is_empty() {
        out.push('\n');
    }
    // Every table once, in the order of its first setting; the settings in
    // no table have to come first.
    let table = |leaf: &Leaf| {
        let mut table = leaf.block.clone();
        table.extend(
            leaf.key
                .split_last()
                .map_or(&[][..], |(_, t)| t)
                .iter()
                .cloned(),
        );
        table
    };
    let mut tables: Vec<Vec<String>> = vec![Vec::new()];
    for leaf in leaves {
        let table = table(leaf);
        if !tables.contains(&table) {
            tables.push(table);
        }
    }
    for name in tables {
        let mut held = leaves.iter().filter(|l| table(l) == name).peekable();
        if held.peek().is_none() {
            continue;
        }
        if !name.is_empty() {
            if !out.ends_with("\n\n") {
                out.push('\n');
            }
            let _infallible = writeln!(out, "[{}]", toml_path(&name));
        }
        for leaf in held {
            say(out, "", "#", &leaf.above);
            let key = leaf.key.last().map_or_default(std::slice::from_ref);
            let _infallible = writeln!(
                out,
                "{} = {}{}",
                toml_path(key),
                toml_value(&leaf.value)?.to_string().trim(),
                behind(leaf, "#"),
            );
        }
    }
    if !loose.foot.is_empty() {
        out.push('\n');
    }
    say(out, "", "#", &loose.foot);
    Ok(())
}

/// The settings of YAML and JSONC: one a line, each under its whole key, and
/// a block of its own for each condition.
fn blocks(
    out: &mut String,
    leaves: &[Leaf],
    loose: &Loose,
    sign: &str,
    depth: usize,
    line: impl Fn(&Leaf, usize) -> Result<String, EditError>,
) -> Result<(), EditError> {
    let json = sign == "//";
    let margin = "  ".repeat(depth);
    say(out, &margin, sign, &loose.head);
    if !loose.head.is_empty() {
        out.push('\n');
    }
    let mut names: Vec<&[String]> = Vec::new();
    for leaf in leaves {
        if !names.contains(&leaf.block.as_slice()) {
            names.push(&leaf.block);
        }
    }
    let last = names.len().saturating_sub(1);
    for (n, name) in names.iter().enumerate() {
        let mut indent = margin.clone();
        for part in *name {
            let open = if json { ": {" } else { ":" };
            let _infallible = writeln!(out, "{indent}{}{open}", Value::from(part.as_str()));
            indent.push_str("  ");
        }
        let held: Vec<&Leaf> = leaves.iter().filter(|l| l.block == **name).collect();
        for (i, leaf) in held.iter().enumerate() {
            say(out, &indent, sign, &leaf.above);
            // A comma stands before what follows in the same object.
            let more = i + 1 < held.len() || name.is_empty() && n < last;
            let comma = if json && more { "," } else { "" };
            let _infallible = writeln!(
                out,
                "{indent}{}{comma}{}",
                line(leaf, i)?,
                behind(leaf, sign)
            );
        }
        if json {
            for at in (0..name.len()).rev() {
                let comma = if at == 0 && n < last { "," } else { "" };
                let _infallible = writeln!(out, "{margin}{}}}{comma}", "  ".repeat(at));
            }
        }
    }
    say(out, &margin, sign, &loose.foot);
    Ok(())
}

/// A key in YAML: bare where it cannot be taken for anything else.
fn yaml_key(key: &str) -> String {
    let plain = key.starts_with(|c: char| c.is_ascii_alphabetic())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
        && !matches!(
            key.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
        );
    if plain {
        key.to_owned()
    } else {
        Value::from(key).to_string()
    }
}

/// The text of a keymap file in the format `to`.
fn keymap_text(old: &str, from: FileFormat, to: FileFormat) -> Result<String, ReformatError> {
    if from == to {
        return Err(ReformatError::Already);
    }
    let root = tree(old, from)?;
    let list = root
        .entries()
        .and_then(|members| members.iter().find(|m| m.key == "bindings"));
    let items = match list.map(|l| &l.value.value) {
        Some(NodeValue::Array(items)) => items.as_slice(),
        _ => &[],
    };
    let mut leaves = Vec::new();
    let mut lengths = Vec::new();
    for item in items {
        let members = item.entries().unwrap_or(&[]);
        lengths.push(members.len());
        for member in members {
            leaves.push(Leaf::new(&[], vec![member.key.clone()], member));
        }
    }
    let loose = attach(&mut leaves, comments(old, from, &root), old);
    keymap_lines(&leaves, &lengths, &loose, to).map_err(|e| WriteError::from(e).into())
}

fn keymap_lines(
    leaves: &[Leaf],
    lengths: &[usize],
    loose: &Loose,
    to: FileFormat,
) -> Result<String, EditError> {
    let schema = format!("./schemas/{}", keymap::SCHEMA_FILE);
    let (mut out, sign, margin) = match to {
        FileFormat::Toml => (format!("#:schema {schema}\n\n"), "#", ""),
        FileFormat::Yaml => (
            format!("# yaml-language-server: $schema={schema}\n\n"),
            "#",
            "  ",
        ),
        FileFormat::Jsonc => (format!("{{\n  \"$schema\": \"{schema}\",\n"), "//", "    "),
    };
    let top = if to == FileFormat::Jsonc { "  " } else { "" };
    say(&mut out, top, sign, &loose.head);
    if !loose.head.is_empty() {
        out.push('\n');
    }
    match to {
        FileFormat::Toml => {}
        FileFormat::Yaml if lengths.is_empty() => out.push_str("bindings: []\n"),
        FileFormat::Yaml => out.push_str("bindings:\n"),
        FileFormat::Jsonc => out.push_str("  \"bindings\": [\n"),
    }
    let mut rest = leaves;
    for (n, length) in lengths.iter().enumerate() {
        let (entry, after) = rest.split_at(*length);
        rest = after;
        let above = entry.first().map_or_default(|l| l.above.as_slice());
        if to == FileFormat::Toml && n > 0 {
            out.push('\n');
        }
        say(&mut out, margin, sign, above);
        let name = |leaf: &Leaf| leaf.key.concat();
        if to == FileFormat::Toml {
            out.push_str("[[bindings]]\n");
        }
        for (i, leaf) in entry.iter().enumerate() {
            if i > 0 {
                let deeper = if to == FileFormat::Toml { "" } else { "  " };
                say(&mut out, &format!("{margin}{deeper}"), sign, &leaf.above);
            }
            let last = i + 1 == entry.len();
            let line = match to {
                FileFormat::Toml => {
                    let value = toml_value(&leaf.value)?.to_string();
                    format!("{} = {}", name(leaf), value.trim())
                }
                FileFormat::Yaml => {
                    let dash = if i == 0 { "- " } else { "  " };
                    format!("{margin}{dash}{}: {}", name(leaf), leaf.value)
                }
                FileFormat::Jsonc => {
                    let open = if i == 0 { "{ " } else { "  " };
                    let close = match (last, n + 1 == lengths.len()) {
                        (false, _) => ",",
                        (true, false) => " },",
                        (true, true) => " }",
                    };
                    format!(
                        "{margin}{open}{}: {}{close}",
                        Value::from(name(leaf)),
                        leaf.value
                    )
                }
            };
            let _infallible = writeln!(out, "{line}{}", behind(leaf, sign));
        }
    }
    if to == FileFormat::Toml && !loose.foot.is_empty() {
        out.push('\n');
    }
    say(&mut out, margin, sign, &loose.foot);
    if to == FileFormat::Jsonc {
        out.push_str("  ]\n}\n");
    }
    Ok(out)
}
