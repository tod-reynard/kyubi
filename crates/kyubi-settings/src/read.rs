// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Steps 2 to 5 of the reading pipeline: normalise flat and nested keys into
//! sections, apply the scope answer, validate against the scope's schema, and
//! check each value's type
//! ([configuration.md, Pipeline](../../../docs/configuration.md#pipeline)).
//!
//! Reading is fault tolerant per key: a bad value drops that key from its
//! section and is reported; the rest of the file stays in effect. What was
//! dropped that way may have been the stricter value, so the file also keeps
//! a record of it ([`Unread`], D147).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde_json::{Map, Value};

use crate::convert;
use crate::registry::STAYS;
use crate::schema::{PermitFn, Refusal, Slot, SlotPermit};
use crate::tree::{Entry, LineCol, Node, NodeValue, line_col};
use crate::{Registry, Scope, SettingMeta};

/// Which scope file a text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// `settings.*` at the top of `<config>`.
    Application,
    /// A profile's `settings.*`.
    Profile,
    /// An account's `settings.*`, with `rooms` and `spaces` tables.
    Account,
    /// The user's lock file.
    Policy,
}

impl FileKind {
    fn top_scope(self) -> Scope {
        match self {
            Self::Application => Scope::Application,
            Self::Profile => Scope::Profile,
            Self::Account => Scope::Account,
            Self::Policy => Scope::Policy,
        }
    }
}

/// A table of a file: its top level, or one room's or space's table.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Table {
    /// The top level.
    Top,
    /// `rooms."<room-id>"`.
    Room(String),
    /// `spaces."<space-room-id>"`.
    Space(String),
}

impl Table {
    /// The literal keys from the file's root to the table.
    pub fn path(&self) -> Vec<String> {
        match self {
            Self::Top => Vec::new(),
            Self::Room(id) => vec!["rooms".to_owned(), id.clone()],
            Self::Space(id) => vec!["spaces".to_owned(), id.clone()],
        }
    }
}

/// One file section: a table's plain values, or one of its condition blocks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Section {
    /// The table.
    pub table: Table,
    /// The block's conditions, sorted, or `None` for plain values.
    pub condition: Option<Vec<String>>,
}

impl Section {
    /// The top level's plain values.
    pub fn top() -> Self {
        Self {
            table: Table::Top,
            condition: None,
        }
    }

    /// The normalised block key, such as `[dm][encrypted]`.
    pub fn condition_key(&self) -> Option<String> {
        self.condition.as_ref().map(|c| {
            c.iter()
                .map(|id| ["[", id.as_str(), "]"].concat())
                .collect()
        })
    }
}

/// How bad a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Informational.
    Info,
    /// The key is ignored or suspicious.
    Warning,
    /// The key or the file is not used.
    Error,
}

/// One problem found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Bytes.
    pub range: Range<usize>,
    /// Where `range` starts.
    pub start: LineCol,
    /// Severity.
    pub severity: Severity,
    /// A stable code from configuration.md, such as `duplicate`.
    pub code: &'static str,
    /// The setting, if the problem is about one.
    pub key: Option<&'static str>,
    /// What is wrong. Quotes keys and values only as written in the file.
    pub message: String,
}

/// Where one setting is written in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    /// The literal keys from the root to the entry; the last one is the
    /// entry's own key as written.
    pub path: Vec<String>,
    /// Bytes of the entry's key.
    pub key_span: Range<usize>,
    /// Bytes of its value.
    pub value_span: Range<usize>,
}

/// What of a file could not be read, though it may have been in force
/// ([configuration.md, What cannot be read](../../../docs/configuration.md#what-cannot-be-read),
/// D147). The store asks the core what stands in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unread {
    /// The whole file.
    pub file: bool,
    /// A profile file's `extends`.
    pub extends: bool,
    /// Every room's table.
    pub rooms: bool,
    /// Every space's table.
    pub spaces: bool,
    /// Whole tables, their condition blocks included.
    pub tables: BTreeSet<Table>,
    /// Whole condition blocks.
    pub blocks: BTreeSet<Section>,
    /// Single settings of a section.
    pub keys: BTreeSet<(Section, &'static str)>,
}

impl Unread {
    /// Whether nothing was lost.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether every setting of a section was lost. The condition blocks of
    /// a lost table are not known, so its plain section stands for them.
    pub fn whole(&self, section: &Section) -> bool {
        self.blocks.contains(section)
            || section.condition.is_none()
                && (self.file
                    || self.tables.contains(&section.table)
                    || match section.table {
                        Table::Top => false,
                        Table::Room(_) => self.rooms,
                        Table::Space(_) => self.spaces,
                    })
    }

    /// The settings of `section` that were lost one by one.
    pub fn keys_of(&self, section: &Section) -> impl Iterator<Item = &'static str> + '_ {
        self.keys
            .iter()
            .filter({
                let section = section.clone();
                move |(s, _)| *s == section
            })
            .map(|(_, key)| *key)
    }

    /// The sections of `table` something of which was lost, its plain one
    /// included when the whole table was.
    pub fn sections_of(&self, table: &Table) -> BTreeSet<Section> {
        let plain = Section {
            table: table.clone(),
            condition: None,
        };
        let mut out: BTreeSet<Section> = self
            .blocks
            .iter()
            .chain(self.keys.iter().map(|(section, _)| section))
            .filter(|s| s.table == *table)
            .cloned()
            .collect();
        if self.whole(&plain) {
            out.insert(plain);
        }
        out
    }
}

/// A file as the pipeline read it.
#[derive(Debug, Clone, Default)]
pub struct ReadFile {
    /// The values each section sets, after every check.
    pub sections: BTreeMap<Section, BTreeMap<&'static str, Value>>,
    /// Where each setting is written, before any check: the editor's map.
    pub occurrences: BTreeMap<(Section, &'static str), Vec<Occurrence>>,
    /// The literal path of each condition block as written, by section.
    pub block_paths: BTreeMap<Section, Vec<Vec<String>>>,
    /// A profile file's `extends`.
    pub extends: Option<String>,
    /// Where that name is written.
    pub extends_span: Option<Range<usize>>,
    /// The `settings_parent` of each room and space table.
    pub settings_parents: BTreeMap<Table, String>,
    /// What could not be read.
    pub unread: Unread,
    /// Every problem, in file order.
    pub diagnostics: Vec<Diagnostic>,
}

impl ReadFile {
    /// The values of the top level's plain section.
    pub fn top(&self) -> Option<&BTreeMap<&'static str, Value>> {
        self.sections.get(&Section::top())
    }
}

/// What reading a file needs besides its text.
pub struct ReadContext<'a> {
    /// The registry.
    pub registry: &'a Registry,
    /// The core's answer to whether a slot may set a key.
    pub permits: PermitFn<'a>,
    /// The file's scope schema, compiled.
    pub validator: &'a jsonschema::Validator,
}

struct Reader<'a, 't> {
    registry: &'a Registry,
    text: &'t str,
    out: ReadFile,
    /// JSON pointer of each kept setting value to its span.
    pointers: BTreeMap<String, Range<usize>>,
}

/// The condition identifiers of a block key such as `[encrypted][dm]`,
/// sorted and without repeats, or `None` if the key is not a block key.
pub fn parse_condition_key(key: &str) -> Option<Vec<String>> {
    let mut rest = key;
    let mut ids = Vec::new();
    while !rest.is_empty() {
        let inner = rest.strip_prefix('[')?;
        let close = inner.find(']')?;
        let id = inner.get(..close)?;
        let word =
            !id.is_empty() && id != "os" && id.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        let system = || {
            id.strip_prefix(convert::SYSTEM_CONDITION)
                .is_some_and(|name| convert::system(name).is_some())
        };
        if !word && !system() {
            return None;
        }
        ids.push(id.to_owned());
        rest = inner.get(close + 1..)?;
    }
    if ids.is_empty() {
        return None;
    }
    ids.sort();
    ids.dedup();
    Some(ids)
}

fn looks_like_block(key: &str) -> bool {
    key.starts_with('[')
}

/// What is wrong with a key that starts as a block key does and is none.
fn no_block_message(key: &str) -> String {
    let asks_system = |id: &str| {
        id.trim_start().strip_prefix("os").is_some_and(|rest| {
            !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                && rest
                    .strip_prefix('=')
                    .is_none_or(|name| convert::system(name).is_none())
        })
    };
    if key.split(['[', ']']).any(asks_system) {
        format!("`{key}` names no system; write `[os=linux]`, `[os=macos]` or `[os=windows]`")
    } else {
        format!("`{key}` is not a condition block such as `[dm]`")
    }
}

fn pointer_escape(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

impl Reader<'_, '_> {
    fn diag(
        &mut self,
        range: Range<usize>,
        severity: Severity,
        code: &'static str,
        key: Option<&'static str>,
        message: String,
    ) {
        let start = line_col(self.text, range.start);
        self.out.diagnostics.push(Diagnostic {
            range,
            start,
            severity,
            code,
            key,
            message,
        });
    }

    fn file(&mut self, root: &Node, kind: FileKind) {
        let Some(entries) = root.entries() else {
            self.out.unread.file = true;
            self.diag(
                root.span.clone(),
                Severity::Error,
                "syntax",
                None,
                "the file's top level is not an object".to_owned(),
            );
            return;
        };
        let counts = key_counts(entries);
        let mut plain = Vec::new();
        for e in entries {
            let duplicated = counts.get(e.key.as_str()).copied().unwrap_or(0) > 1;
            let reserved = matches!(
                e.key.as_str(),
                "$schema" | "extends" | "rooms" | "spaces" | "settings_parent"
            ) || looks_like_block(&e.key);
            if reserved && duplicated {
                self.diag(
                    e.key_span.clone(),
                    Severity::Error,
                    "duplicate",
                    None,
                    format!("`{}` is given more than once; none of them is used", e.key),
                );
                match (e.key.as_str(), kind) {
                    ("extends", FileKind::Profile) => self.out.unread.extends = true,
                    ("rooms", FileKind::Account) => self.out.unread.rooms = true,
                    ("spaces", FileKind::Account) => self.out.unread.spaces = true,
                    // A policy file may hold no condition block at all.
                    (_, FileKind::Policy) => {}
                    (key, _) => {
                        if let Some(ids) = parse_condition_key(key) {
                            self.out.unread.blocks.insert(Section {
                                table: Table::Top,
                                condition: Some(ids),
                            });
                        }
                    }
                }
                continue;
            }
            match e.key.as_str() {
                "$schema" => {}
                "extends" if kind == FileKind::Profile => {
                    if let NodeValue::String(s) = &e.value.value {
                        self.out.extends = Some(s.clone());
                        self.out.extends_span = Some(e.value.span.clone());
                    } else {
                        self.out.unread.extends = true;
                        self.diag(
                            e.value.span.clone(),
                            Severity::Error,
                            "type",
                            None,
                            "`extends` names a profile".to_owned(),
                        );
                    }
                }
                "rooms" | "spaces" if kind == FileKind::Account => self.tables(e),
                "extends" | "rooms" | "spaces" | "settings_parent" => self.diag(
                    e.key_span.clone(),
                    Severity::Error,
                    "reserved-key",
                    None,
                    format!("`{}` is not allowed at the top of this file", e.key),
                ),
                _ if looks_like_block(&e.key) && kind == FileKind::Policy => self.diag(
                    e.key_span.clone(),
                    Severity::Error,
                    "reserved-key",
                    None,
                    "a policy file holds plain values only, not condition blocks".to_owned(),
                ),
                _ => plain.push(e.clone()),
            }
        }
        self.table(&plain, &Table::Top, &[]);
    }

    fn tables(&mut self, e: &Entry) {
        let make: fn(String) -> Table = if e.key == "rooms" {
            Table::Room
        } else {
            Table::Space
        };
        let Some(children) = e.value.entries() else {
            if e.key == "rooms" {
                self.out.unread.rooms = true;
            } else {
                self.out.unread.spaces = true;
            }
            self.diag(
                e.value.span.clone(),
                Severity::Error,
                "type",
                None,
                format!("`{}` holds a table per room ID", e.key),
            );
            return;
        };
        let counts = key_counts(children);
        for child in children {
            if counts.get(child.key.as_str()).copied().unwrap_or(0) > 1 {
                self.out.unread.tables.insert(make(child.key.clone()));
                self.diag(
                    child.key_span.clone(),
                    Severity::Error,
                    "duplicate",
                    None,
                    format!(
                        "the table `{}` is given more than once; none is used",
                        child.key
                    ),
                );
                continue;
            }
            if !child.key.starts_with('!') {
                self.diag(
                    child.key_span.clone(),
                    Severity::Error,
                    "alias-key",
                    None,
                    format!(
                        "`{}` is not a room ID; tables are keyed by room ID, never by alias",
                        child.key
                    ),
                );
                continue;
            }
            let Some(entries) = child.value.entries() else {
                self.out.unread.tables.insert(make(child.key.clone()));
                self.diag(
                    child.value.span.clone(),
                    Severity::Error,
                    "type",
                    None,
                    "a room or space table is an object".to_owned(),
                );
                continue;
            };
            let table = make(child.key.clone());
            let path = vec![e.key.clone(), child.key.clone()];
            let mut plain = Vec::new();
            let pins = key_counts(entries)
                .get("settings_parent")
                .copied()
                .unwrap_or(0);
            for entry in entries {
                if entry.key == "settings_parent" {
                    // Without its pin the table's room is in other spaces, or
                    // in none, and what those spaces hold is lost (Q425).
                    match &entry.value.value {
                        _ if pins > 1 => {
                            self.out.unread.tables.insert(table.clone());
                            self.diag(
                                entry.key_span.clone(),
                                Severity::Error,
                                "duplicate",
                                None,
                                "`settings_parent` is given more than once; none of them is used"
                                    .to_owned(),
                            );
                        }
                        NodeValue::String(s) if s.starts_with('!') => {
                            self.out.settings_parents.insert(table.clone(), s.clone());
                        }
                        _ => {
                            self.out.unread.tables.insert(table.clone());
                            self.diag(
                                entry.value.span.clone(),
                                Severity::Error,
                                "type",
                                None,
                                "`settings_parent` is a space's room ID".to_owned(),
                            );
                        }
                    }
                } else if matches!(
                    entry.key.as_str(),
                    "rooms" | "spaces" | "extends" | "$schema"
                ) {
                    self.diag(
                        entry.key_span.clone(),
                        Severity::Error,
                        "reserved-key",
                        None,
                        format!(
                            "`{}` is not allowed inside a room or space table",
                            entry.key
                        ),
                    );
                } else {
                    plain.push(entry.clone());
                }
            }
            self.table(&plain, &table, &path);
        }
    }

    /// One table: its plain values and its condition blocks.
    fn table(&mut self, entries: &[Entry], table: &Table, path: &[String]) {
        let mut plain = Vec::new();
        let mut blocks: BTreeMap<Vec<String>, Vec<&Entry>> = BTreeMap::new();
        for e in entries {
            if looks_like_block(&e.key) {
                match parse_condition_key(&e.key) {
                    Some(ids) => blocks.entry(ids).or_default().push(e),
                    None => self.diag(
                        e.key_span.clone(),
                        Severity::Error,
                        "unknown-key",
                        None,
                        no_block_message(&e.key),
                    ),
                }
            } else {
                plain.push(e.clone());
            }
        }
        let section = Section {
            table: table.clone(),
            condition: None,
        };
        self.section(&plain, &section, path);
        for (ids, found) in blocks {
            let section = Section {
                table: table.clone(),
                condition: Some(ids),
            };
            if let [one] = found.as_slice() {
                let mut block_path = path.to_vec();
                block_path.push(one.key.clone());
                self.out
                    .block_paths
                    .entry(section.clone())
                    .or_default()
                    .push(block_path.clone());
                if let Some(inner) = one.value.entries() {
                    let inner: Vec<Entry> = inner
                        .iter()
                        .filter(|e| {
                            let nested = looks_like_block(&e.key)
                                || matches!(
                                    e.key.as_str(),
                                    "rooms" | "spaces" | "extends" | "settings_parent"
                                );
                            if nested {
                                self.out.diagnostics.push(Diagnostic {
                                    range: e.key_span.clone(),
                                    start: line_col(self.text, e.key_span.start),
                                    severity: Severity::Error,
                                    code: "reserved-key",
                                    key: None,
                                    message: format!(
                                        "`{}` is not allowed inside a condition block",
                                        e.key
                                    ),
                                });
                            }
                            !nested
                        })
                        .cloned()
                        .collect();
                    self.section(&inner, &section, &block_path);
                } else {
                    self.out.unread.blocks.insert(section);
                    self.diag(
                        one.value.span.clone(),
                        Severity::Error,
                        "type",
                        None,
                        "a condition block is an object".to_owned(),
                    );
                }
            } else {
                self.out.unread.blocks.insert(section);
                for e in found {
                    self.diag(
                        e.key_span.clone(),
                        Severity::Error,
                        "duplicate",
                        None,
                        format!(
                            "the condition block `{}` is given more than once; none is used",
                            e.key
                        ),
                    );
                }
            }
        }
    }

    /// Collects the settings one section writes, flat or nested.
    fn section(&mut self, entries: &[Entry], section: &Section, path: &[String]) {
        let mut found = Found::default();
        self.walk(entries, &[], path, &mut found);
        for key in found.lost {
            self.out.unread.keys.insert((section.clone(), key));
        }
        for (key, occurrences) in found.settings {
            self.out.occurrences.insert(
                (section.clone(), key),
                occurrences.iter().map(|(o, _)| o.clone()).collect(),
            );
            if let [(occurrence, node)] = occurrences.as_slice() {
                if node.contains_null() {
                    self.out.unread.keys.insert((section.clone(), key));
                    self.diag(
                        occurrence.value_span.clone(),
                        Severity::Error,
                        "null",
                        Some(key),
                        format!("`{key}` is null, which means nothing: remove the key to reset it"),
                    );
                    continue;
                }
                self.out
                    .sections
                    .entry(section.clone())
                    .or_default()
                    .insert(key, node.to_json());
                let mut pointer = String::new();
                for segment in section_pointer(section) {
                    pointer.push('/');
                    pointer.push_str(&pointer_escape(&segment));
                }
                pointer.push('/');
                pointer.push_str(&pointer_escape(key));
                self.pointers.insert(pointer, occurrence.value_span.clone());
            } else {
                self.out.unread.keys.insert((section.clone(), key));
                for (occurrence, _) in &occurrences {
                    self.diag(
                        occurrence.key_span.clone(),
                        Severity::Error,
                        "duplicate",
                        Some(key),
                        format!("`{key}` is set more than once here; none of them is used"),
                    );
                }
            }
        }
    }

    fn walk(&mut self, entries: &[Entry], prefix: &[&str], path: &[String], found: &mut Found) {
        for e in entries {
            let mut segments: Vec<&str> = prefix.to_vec();
            segments.extend(e.key.split('.'));
            let mut entry_path = path.to_vec();
            entry_path.push(e.key.clone());
            if segments.iter().any(|s| s.is_empty()) {
                self.unknown(e);
                continue;
            }
            let mut hit = None;
            for i in 1..=segments.len() {
                let candidate = segments.get(..i).map_or_default(|s| s.join("."));
                if let Some(meta) = self.registry.named(&candidate) {
                    if meta.key != candidate && !STAYS.contains(&candidate.as_str()) {
                        self.renamed(e, &candidate, meta.key);
                    }
                    hit = Some((meta, i));
                    break;
                }
            }
            match hit {
                Some((meta, i)) if i == segments.len() => {
                    found.settings.entry(meta.key).or_default().push((
                        Occurrence {
                            path: entry_path,
                            key_span: e.key_span.clone(),
                            value_span: e.value.span.clone(),
                        },
                        e.value.clone(),
                    ));
                }
                Some((meta, _)) => {
                    found.lost.insert(meta.key);
                    self.diag(
                        e.key_span.clone(),
                        Severity::Error,
                        "unknown-key",
                        Some(meta.key),
                        format!(
                            "`{}` reaches into the entries of `{}`; write them inside its value",
                            e.key, meta.key
                        ),
                    );
                }
                None => {
                    let joined = segments.join(".");
                    match e.value.entries() {
                        Some(children) if self.registry.is_key_or_prefix(&joined) => {
                            self.walk(children, &segments, &entry_path, found);
                        }
                        // A group's name with a value that is no object: the
                        // group's settings are lost.
                        None if self.registry.is_key_or_prefix(&joined) => {
                            found
                                .lost
                                .extend(self.registry.in_group(&joined).map(|m| m.key));
                            self.unknown(e);
                        }
                        _ => self.unknown(e),
                    }
                }
            }
        }
    }

    /// Says that `e` gives the setting `key` by a name it had before.
    fn renamed(&mut self, e: &Entry, former: &str, key: &'static str) {
        self.diag(
            e.key_span.clone(),
            Severity::Warning,
            "renamed",
            Some(key),
            format!("`{former}` is now called `{key}`: the value counts, but use the new name"),
        );
    }

    fn unknown(&mut self, e: &Entry) {
        self.diag(
            e.key_span.clone(),
            Severity::Warning,
            "unknown-key",
            None,
            format!("`{}` is not a setting", e.key),
        );
    }
}

/// What a section's entries write, before any check.
#[derive(Default)]
struct Found {
    /// Each setting and where it is written.
    settings: BTreeMap<&'static str, Vec<(Occurrence, Node)>>,
    /// The settings whose place holds something that cannot be one.
    lost: BTreeSet<&'static str>,
}

fn key_counts(entries: &[Entry]) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for e in entries {
        *counts.entry(e.key.as_str()).or_insert(0) += 1;
    }
    counts
}

/// The literal keys of a section in the canonical (flat) tree.
fn section_pointer(section: &Section) -> Vec<String> {
    let mut path = section.table.path();
    if let Some(key) = section.condition_key() {
        path.push(key);
    }
    path
}

fn slot(kind: FileKind, section: &Section) -> Slot {
    let scope = match section.table {
        Table::Top => kind.top_scope(),
        Table::Room(_) => Scope::Room,
        Table::Space(_) => Scope::Space,
    };
    Slot {
        scope,
        condition: section
            .condition
            .as_ref()
            .map(|names| convert::conditions(names).unwrap_or_else(convert::no_conditions)),
    }
}

fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn first_span(occurrences: Option<&Vec<Occurrence>>) -> Range<usize> {
    occurrences
        .and_then(|o| o.first())
        .map_or(0..0, |o| o.key_span.clone())
}

/// Step 2 alone: the sections and where each setting is written, with the
/// diagnostics of normalisation (duplicates, null, reserved keys, alias
/// keys, unknown keys). The editor plans from this.
pub fn normalise(root: &Node, text: &str, kind: FileKind, registry: &Registry) -> ReadFile {
    let mut reader = Reader {
        registry,
        text,
        out: ReadFile::default(),
        pointers: BTreeMap::new(),
    };
    reader.file(root, kind);
    reader
        .out
        .diagnostics
        .sort_by_key(|d| (d.range.start, d.range.end));
    reader.out
}

/// Reads a parsed file: normalises it, applies the scope answer, validates
/// it against its schema and checks each value's type.
pub fn read(root: &Node, text: &str, kind: FileKind, cx: &ReadContext<'_>) -> ReadFile {
    let mut reader = Reader {
        registry: cx.registry,
        text,
        out: ReadFile::default(),
        pointers: BTreeMap::new(),
    };
    reader.file(root, kind);

    // Step 3: the scope answer. A key a section may not set is reported once
    // and removed before schema validation.
    let mut dropped = Vec::new();
    for (section, values) in &reader.out.sections {
        for (key, value) in values {
            let Some(meta) = cx.registry.get(key) else {
                continue;
            };
            let slot = slot(kind, section);
            let reason = match (cx.permits)(meta, slot) {
                SlotPermit::Any => continue,
                SlotPermit::EmptyOnly if is_empty_value(value) => continue,
                SlotPermit::EmptyOnly => (
                    Refusal::NonEmptyScope.code(),
                    format!("`{key}` may only be empty here; it takes effect in a narrower scope"),
                ),
                // The diagnostic's code is the core's reason.
                SlotPermit::Never(reason) => {
                    (reason.code(), refusal_message(reason, key, meta, slot))
                }
            };
            dropped.push((section.clone(), meta, reason));
        }
    }
    for (section, meta, (code, message)) in dropped {
        let range = first_span(reader.out.occurrences.get(&(section.clone(), meta.key)));
        reader.diag(range, Severity::Warning, code, Some(meta.key), message);
        remove_value(&mut reader, &section, meta);
    }

    // Step 4: the schema.
    let canonical = canonical_tree(&reader.out, kind);
    let mut invalid = Vec::new();
    for error in cx.validator.iter_errors(&canonical) {
        let pointer = error.instance_path().as_str().to_owned();
        let (span, setting) = reader
            .pointers
            .iter()
            .filter(|(p, _)| pointer == **p || pointer.starts_with(&format!("{p}/")))
            .max_by_key(|(p, _)| p.len())
            .map_or((0..0, None), |(p, s)| (s.clone(), Some(p.clone())));
        invalid.push((span, setting, error.to_string()));
    }
    for (span, setting, message) in invalid {
        let located = setting
            .as_ref()
            .and_then(|p| locate_pointer(&reader.out, cx.registry, p));
        reader.diag(
            span,
            Severity::Error,
            "type",
            located.as_ref().map(|(_, m)| m.key),
            message,
        );
        if let Some((section, meta)) = located {
            remove_value(&mut reader, &section, meta);
            reader.out.unread.keys.insert((section, meta.key));
        }
    }

    // Step 5: each value deserializes into its setting's type.
    let mut wrong = Vec::new();
    for (section, values) in &reader.out.sections {
        for (key, value) in values {
            if let Some(meta) = cx.registry.get(key)
                && let Err(e) = (meta.check)(value.clone())
            {
                wrong.push((section.clone(), meta, e));
            }
        }
    }
    for (section, meta, e) in wrong {
        let range = reader
            .out
            .occurrences
            .get(&(section.clone(), meta.key))
            .and_then(|o| o.first())
            .map_or(0..0, |o| o.value_span.clone());
        let at = if e.path.is_empty() {
            String::new()
        } else {
            format!(" at `{}`", e.path)
        };
        reader.diag(
            range,
            Severity::Error,
            "type",
            Some(meta.key),
            format!("`{}`{at}: {}", meta.key, e.message),
        );
        remove_value(&mut reader, &section, meta);
        reader.out.unread.keys.insert((section, meta.key));
    }

    reader
        .out
        .diagnostics
        .sort_by_key(|d| (d.range.start, d.range.end));
    reader.out.sections.retain(|_, v| !v.is_empty());
    reader.out
}

/// What a refused key's diagnostic says.
fn refusal_message(reason: Refusal, key: &str, meta: &SettingMeta, slot: Slot) -> String {
    match reason {
        Refusal::BlockContent => format!(
            "`{key}` cannot be set in this condition block; only a block of `[os=…]` alone holds settings a room may not set"
        ),
        Refusal::OnHomeserver => {
            format!("`{key}` is stored on your homeserver, not in a settings file")
        }
        Refusal::MaxScope => format!(
            "`{key}` cannot be set at {} scope; its narrowest scope is {}",
            slot.scope.as_str(),
            meta.max_scope.as_str()
        ),
        Refusal::SessionFlag | Refusal::Restricted | Refusal::NonEmptyScope => {
            format!("`{key}` cannot be set here")
        }
    }
}

fn remove_value(reader: &mut Reader<'_, '_>, section: &Section, meta: &SettingMeta) {
    if let Some(values) = reader.out.sections.get_mut(section) {
        values.remove(meta.key);
    }
    let mut pointer = String::new();
    for segment in section_pointer(section) {
        pointer.push('/');
        pointer.push_str(&pointer_escape(&segment));
    }
    pointer.push('/');
    pointer.push_str(&pointer_escape(meta.key));
    reader.pointers.remove(&pointer);
}

fn locate_pointer(
    read: &ReadFile,
    registry: &Registry,
    pointer: &str,
) -> Option<(Section, &'static SettingMeta)> {
    for (section, values) in &read.sections {
        for key in values.keys() {
            let mut p = String::new();
            for segment in section_pointer(section) {
                p.push('/');
                p.push_str(&pointer_escape(&segment));
            }
            p.push('/');
            p.push_str(&pointer_escape(key));
            if p == pointer {
                return registry.get(key).map(|meta| (section.clone(), meta));
            }
        }
    }
    None
}

/// The object at `path` below `root`, created where missing; `None` if a
/// value on the way is not an object.
fn table_mut<'a>(
    root: &'a mut Map<String, Value>,
    path: &[String],
) -> Option<&'a mut Map<String, Value>> {
    let mut at = root;
    for segment in path {
        at = at
            .entry(segment.clone())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()?;
    }
    Some(at)
}

/// The flat canonical tree the schema validates.
pub fn canonical_tree(read: &ReadFile, kind: FileKind) -> Value {
    let mut root = Map::new();
    for (section, values) in &read.sections {
        if let Some(at) = table_mut(&mut root, &section_pointer(section)) {
            for (key, value) in values {
                at.insert((*key).to_owned(), value.clone());
            }
        }
    }
    if kind == FileKind::Profile
        && let Some(extends) = &read.extends
    {
        root.insert("extends".to_owned(), Value::String(extends.clone()));
    }
    for (table, parent) in &read.settings_parents {
        if let Some(at) = table_mut(&mut root, &table.path()) {
            at.insert("settings_parent".to_owned(), Value::String(parent.clone()));
        }
    }
    Value::Object(root)
}
