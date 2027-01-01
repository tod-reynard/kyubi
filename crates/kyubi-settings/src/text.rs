// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sealed settings of one account, room or space as a text a user can
//! edit outside kyubi (D621, D622;
//! [configuration.md, Editing sealed settings as text](../../../docs/configuration.md#editing-sealed-settings-as-text)).
//!
//! The text is the one that is sealed, comments and formatting included, but
//! for what would say whose it is: values of settings that identify someone
//! ([`SettingMeta::identifies`]), a room's pinned space and the reference to
//! a schema. They are taken out here ([`Settings::draft`]), named in a
//! comment at the top, and put back when a text is taken
//! ([`Settings::accept_account_text`], [`Settings::accept_room_text`]). A
//! text that sets one is refused, so that nobody takes the file for a place
//! to keep one.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde_json::Value;

use crate::accounts::{SealedText, empty_text};
use crate::convert;
use crate::edit::{EditOp, SettingEdit};
use crate::read::{FileKind, ReadFile, Section, Severity, Table};
use crate::schema::{FileFormat, SchemaError, Slot, SlotPermit, TextOf, text_schema};
use crate::store::{FileId, Settings, SettingsError, parse};
use crate::tree::{Node, line_col};
use crate::write::{Target, WriteError};
use crate::{Registry, SettingMeta, jsonc, toml, yaml};

/// A text to edit. `Debug` leaves the text out, since a comment in it is the
/// user's.
#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    /// What it holds the settings of.
    pub of: TextOf,
    /// Its format.
    pub format: FileFormat,
    /// The text, with the comment at its top.
    pub text: String,
}

impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Draft")
            .field("of", &self.of)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

/// One thing wrong with an edited text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    /// The line it is on, from 1.
    pub line: usize,
    /// What it is. It quotes keys and values only as the text has them.
    pub message: String,
}

/// What [`Settings::check_text`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextCheck {
    /// Why the text cannot be taken; empty when it can.
    pub mistakes: Vec<Mistake>,
    /// What has no effect in a text that can be taken, such as a key kyubi
    /// does not know.
    pub ignored: Vec<Mistake>,
}

/// The settings that no text holds: those that can say who the user is, or
/// name a room or a person.
fn identifying(registry: &Registry) -> impl Iterator<Item = &'static SettingMeta> + '_ {
    registry
        .settings()
        .filter(|meta| meta.identifies == Some(true))
}

impl TextOf {
    fn slot(self) -> Slot {
        Slot {
            scope: self.scope(),
            condition: None,
        }
    }

    /// The keys at the top of the text that kyubi keeps to itself.
    fn reserved(self) -> &'static [&'static str] {
        match self {
            Self::Account => &["rooms", "spaces"],
            Self::Room | Self::Space => &["settings_parent"],
        }
    }

    /// The reference to the schema that lies beside the text.
    fn schema_reference(self) -> String {
        format!("./{}", self.schema_name())
    }

    /// The table a room's or space's text is read in when nobody has said
    /// which room it is.
    fn nameless(self) -> Table {
        let id = "!room".to_owned();
        match self {
            Self::Account => Table::Top,
            Self::Room => Table::Room(id),
            Self::Space => Table::Space(id),
        }
    }
}

/// The comment at the top of a text, each line with its comment marker, and
/// the schema's reference where the format has it in a comment.
fn heading(registry: &Registry, of: TextOf, format: FileFormat) -> String {
    let what = match of {
        TextOf::Account => "one account",
        TextOf::Room => "one room",
        TextOf::Space => "one space and the rooms in it",
    };
    let mut lines = vec![
        format!("Settings of {what}, opened by Kyubi. Each time you save, Kyubi takes them."),
        "Kyubi deletes this file when you are done. It does not say whose settings these"
            .to_owned(),
        "are, so mind what you write in comments.".to_owned(),
    ];
    let mut kept: Vec<String> = identifying(registry)
        .filter(|meta| !matches!(convert::file_permits(meta, of.slot()), SlotPermit::Never(_)))
        .map(|meta| format!("  {} ({})", meta.key, meta.title))
        .collect();
    if !kept.is_empty() {
        lines.push("Left out here, and only to be changed in Kyubi itself:".to_owned());
        lines.append(&mut kept);
    }
    let marker = match format {
        FileFormat::Jsonc => "//",
        FileFormat::Toml | FileFormat::Yaml => "#",
    };
    let schema = match format {
        FileFormat::Jsonc => String::new(),
        FileFormat::Toml => format!("#:schema {}\n", of.schema_reference()),
        FileFormat::Yaml => format!(
            "# yaml-language-server: $schema={}\n",
            of.schema_reference()
        ),
    };
    lines.iter().fold(schema, |mut out, line| {
        out.push_str(marker);
        out.push(' ');
        out.push_str(line);
        out.push('\n');
        out
    })
}

/// `text` without the mark some editors put before it, which nothing may
/// stand in front of.
fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// `text` without the lines of `heading` that stand at its top, in whatever
/// line endings an editor gave them.
fn without_heading<'t>(text: &'t str, heading: &str) -> &'t str {
    let mut rest = text;
    for line in heading.lines() {
        let Some(after) = rest.strip_prefix(line) else {
            continue;
        };
        rest = after
            .strip_prefix("\r\n")
            .or_else(|| after.strip_prefix('\n'))
            .unwrap_or(after);
    }
    rest
}

/// `text` without a line that references a schema in a comment.
fn without_schema_line(text: &str, format: FileFormat) -> String {
    let reference = |line: &str| match format {
        FileFormat::Jsonc => false,
        FileFormat::Toml => line.trim_start().starts_with("#:schema"),
        FileFormat::Yaml => line
            .trim_start()
            .strip_prefix('#')
            .is_some_and(|c| c.trim_start().starts_with("yaml-language-server:")),
    };
    text.split_inclusive('\n')
        .filter(|line| !reference(line))
        .collect()
}

fn edited(
    text: &str,
    format: FileFormat,
    registry: &Registry,
    edit: &SettingEdit,
) -> Result<String, WriteError> {
    let kind = FileKind::Account;
    Ok(match format {
        FileFormat::Jsonc => jsonc::edit(text, kind, registry, edit)?,
        FileFormat::Toml => toml::edit(text, kind, registry, edit)?,
        FileFormat::Yaml => yaml::edit(text, kind, registry, edit)?,
    })
}

/// What stands at a path of literal keys; of keys written twice, the last.
fn at<'n>(node: &'n Node, path: &[String]) -> Option<&'n Node> {
    let Some((first, rest)) = path.split_first() else {
        return Some(node);
    };
    node.entries()?
        .iter()
        .rev()
        .filter(|entry| entry.key == *first)
        .find_map(|entry| at(&entry.value, rest))
}

/// The values of `read` that identify someone, in one table, by where they
/// stand.
fn kept(
    read: &ReadFile,
    registry: &Registry,
    table: &Table,
) -> Vec<(Section, &'static str, Value)> {
    let secret: BTreeSet<&str> = identifying(registry).map(|meta| meta.key).collect();
    read.sections
        .iter()
        .filter(|(section, _)| section.table == *table)
        .flat_map(|(section, values)| {
            values
                .iter()
                .filter(|(key, _)| secret.contains(*key))
                .map(|(key, value)| (section.clone(), *key, value.clone()))
        })
        .collect()
}

/// `read`'s values in `table`, the ones that identify someone left out.
fn values(
    read: &ReadFile,
    registry: &Registry,
    table: &Table,
) -> BTreeMap<Option<Vec<String>>, BTreeMap<&'static str, Value>> {
    let mut out = BTreeMap::new();
    for (section, values) in &read.sections {
        if section.table != *table {
            continue;
        }
        let mut values = values.clone();
        values.retain(|key, _| {
            registry
                .get(key)
                .is_none_or(|meta| meta.identifies != Some(true))
        });
        if !values.is_empty() {
            out.insert(section.condition.clone(), values);
        }
    }
    out
}

/// A room's text in the place it has in the sealed file, and how many bytes
/// stand before it.
fn in_place(table: &Table, text: &str) -> Option<(String, usize)> {
    let path = table.path();
    let [kind, id] = path.as_slice() else {
        return None;
    };
    let id = Value::String(id.clone());
    let head = format!("{{\"{kind}\":{{{id}:");
    let at = head.len();
    // A comment may end the text without a line break.
    Some((format!("{head}{text}\n}}}}"), at))
}

impl Settings {
    /// The text of `target`, an account, a room or a space, to edit outside
    /// kyubi. A room's or space's is of its account's sealed room settings as
    /// its actor last gave them.
    ///
    /// # Errors
    ///
    /// The settings could not be read, or `target` is something else, or
    /// what identifies someone could not be taken out.
    pub fn draft(&self, target: &Target) -> Result<Draft, WriteError> {
        let (of, format, text) = match target {
            Target::Account(account) => {
                if self.account_unread(account) {
                    return Err(WriteError::AccountUnread);
                }
                let file = self
                    .file(&FileId::Account(account.clone()))
                    .ok_or(WriteError::AccountUnread)?;
                return if let Some(format) = file.format {
                    self.draft_of(&file.text, format)
                } else {
                    let format = self.new_file_format();
                    self.draft_of(empty_text(format), format)
                };
            }
            Target::Room { account, .. } | Target::Space { account, .. } => {
                let of = if matches!(target, Target::Room { .. }) {
                    TextOf::Room
                } else {
                    TextOf::Space
                };
                let text = self.room_draft(&target.table(), &self.rooms_text(account)?)?;
                (of, FileFormat::Jsonc, text)
            }
            _ => return Err(WriteError::InvalidTarget),
        };
        self.headed(of, format, text)
    }

    /// The draft of `text`, an account's sealed text.
    fn draft_of(&self, text: &str, format: FileFormat) -> Result<Draft, WriteError> {
        self.headed(TextOf::Account, format, self.account_draft(text, format)?)
    }

    /// `text` with what stands above it in a file to edit.
    fn headed(&self, of: TextOf, format: FileFormat, text: String) -> Result<Draft, WriteError> {
        let mut out = heading(self.registry(), of, format);
        out.push_str(&if format == FileFormat::Jsonc {
            jsonc::with_first(&text, "$schema", &of.schema_reference())?
        } else {
            text
        });
        Ok(Draft {
            of,
            format,
            text: out,
        })
    }

    /// An account's sealed text without what identifies someone.
    fn account_draft(&self, text: &str, format: FileFormat) -> Result<String, WriteError> {
        let read = self.sealed_read(text, format)?;
        let named = read
            .sections
            .keys()
            .map(|section| &section.table)
            .chain(read.settings_parents.keys())
            .any(|table| *table != Table::Top);
        if named || read.unread.rooms || read.unread.spaces || !read.unread.tables.is_empty() {
            // They go to the sealed room settings when the account starts.
            return Err(WriteError::InPlainFile);
        }
        let out = if format == FileFormat::Jsonc {
            jsonc::without_first(text, "$schema", "")?
        } else {
            without_schema_line(text, format)
        };
        // Whatever was wrong with it, no text leaves with one of them in it.
        self.holds_none(TextOf::Account, format, &out)?;
        Ok(out)
    }

    /// `text`, an account's settings file, as it is sealed: what identifies
    /// someone apart from the rest. Where that cannot be done, as with a
    /// value written twice or reached through a YAML alias, or where the two
    /// parts would not say what the file says, the text stays whole: nothing
    /// is lost, and only [`Self::draft`] refuses it.
    pub(crate) fn split(&self, format: FileFormat, text: &str) -> Result<SealedText, WriteError> {
        let read = self.sealed_read(text, format)?;
        let parts = self
            .cut(format, text, &read)
            .ok()
            .filter(|parts| self.says(parts, &read));
        Ok(parts.unwrap_or_else(|| SealedText::new(format, text)))
    }

    /// Whether `parts` are read as what `whole` was read from.
    fn says(&self, parts: &SealedText, whole: &ReadFile) -> bool {
        let sections = |read: &ReadFile| {
            let mut sections = read.sections.clone();
            sections.retain(|_, values| !values.is_empty());
            sections
        };
        self.account_file("", parts.clone()).is_ok_and(|file| {
            sections(&file.read) == sections(whole)
                && file.read.settings_parents == whole.settings_parents
                && file.read.unread == whole.unread
        })
    }

    /// `text`, read as `read`, in two parts.
    fn cut(
        &self,
        format: FileFormat,
        text: &str,
        read: &ReadFile,
    ) -> Result<SealedText, WriteError> {
        let mut out = SealedText::new(
            format,
            self.without_identifying(text, format, read, &Table::Top)?,
        );
        // As written, with what a check refuses: it is refused again wherever
        // it is read, and never just gone.
        let (root, _) = parse(text, format).map_err(|_error| crate::edit::EditError::Syntax)?;
        let secret: BTreeSet<&str> = identifying(self.registry()).map(|meta| meta.key).collect();
        for ((section, key), places) in &read.occurrences {
            let last = places.last().and_then(|place| at(&root, &place.path));
            if let Some(node) = last
                && section.table == Table::Top
                && secret.contains(key)
            {
                out.kept
                    .entry(section.condition.clone())
                    .or_default()
                    .insert((*key).to_owned(), node.to_json());
            }
        }
        Ok(out)
    }

    /// The text of one room's or space's table in the sealed `rooms`, without
    /// what identifies someone.
    fn room_draft(&self, table: &Table, rooms: &str) -> Result<String, WriteError> {
        let read = self.sealed_read(rooms, FileFormat::Jsonc)?;
        let rooms = self.without_identifying(rooms, FileFormat::Jsonc, &read, table)?;
        let path = table.path();
        let [kind, id] = path.as_slice() else {
            return Err(WriteError::InvalidTarget);
        };
        let Some(text) = jsonc::table_text(&rooms, kind, id)? else {
            return Ok(empty_text(FileFormat::Jsonc).to_owned());
        };
        let pin = read.settings_parents.get(table).map_or("", String::as_str);
        let out = jsonc::without_first(&text, "settings_parent", pin)?;
        let of = if matches!(table, Table::Room(_)) {
            TextOf::Room
        } else {
            TextOf::Space
        };
        self.holds_none(of, FileFormat::Jsonc, &out)?;
        Ok(out)
    }

    fn without_identifying(
        &self,
        text: &str,
        format: FileFormat,
        read: &ReadFile,
        table: &Table,
    ) -> Result<String, WriteError> {
        let secret: BTreeSet<&str> = identifying(self.registry()).map(|meta| meta.key).collect();
        let mut out = text.to_owned();
        for (section, key) in read.occurrences.keys() {
            if section.table == *table && secret.contains(key) {
                let edit = SettingEdit {
                    section: section.clone(),
                    key,
                    op: EditOp::Remove,
                };
                out = edited(&out, format, self.registry(), &edit)?;
            }
        }
        Ok(out)
    }

    /// Refuses a text to give out in which something still identifies
    /// someone.
    fn holds_none(&self, of: TextOf, format: FileFormat, text: &str) -> Result<(), WriteError> {
        let (root, read, _) = self.read_text(of, format, text)?;
        if self.kept_back(of, &root, &read).is_empty() {
            Ok(())
        } else {
            Err(WriteError::InvalidTarget)
        }
    }

    /// The keys in a text that kyubi keeps to itself, by where they stand.
    fn kept_back(&self, of: TextOf, root: &Node, read: &ReadFile) -> Vec<(Range<usize>, String)> {
        let secret: BTreeSet<&str> = identifying(self.registry()).map(|meta| meta.key).collect();
        let reserved = root
            .entries()
            .unwrap_or_default()
            .iter()
            .filter(|e| of.reserved().contains(&e.key.as_str()))
            .map(|e| (e.key_span.clone(), e.key.clone()));
        read.occurrences
            .iter()
            .filter(|((_, key), _)| secret.contains(key))
            .flat_map(|((_, key), places)| {
                places
                    .iter()
                    .map(|place| (place.key_span.clone(), (*key).to_owned()))
            })
            .chain(reserved)
            .collect()
    }

    /// A text as it would be read in its place. The ranges of the answer are
    /// the text's own; the number is what stands before it there.
    fn read_text(
        &self,
        of: TextOf,
        format: FileFormat,
        text: &str,
    ) -> Result<(Node, ReadFile, usize), WriteError> {
        let (root, _) = parse(text, format).map_err(|_error| crate::edit::EditError::Syntax)?;
        let (whole, at) = in_place(&of.nameless(), text).unwrap_or((text.to_owned(), 0));
        let mut read = self.sealed_read(&whole, format)?;
        for places in read.occurrences.values_mut() {
            for place in places {
                place.key_span = back(&place.key_span, at);
                place.value_span = back(&place.value_span, at);
            }
        }
        for found in &mut read.diagnostics {
            found.range = back(&found.range, at);
        }
        Ok((root, read, at))
    }

    /// What is wrong with `typed`, a text that [`Self::draft`] gave and a
    /// user edited.
    ///
    /// # Errors
    ///
    /// The schema the text is checked against is missing.
    pub fn check_text(
        &self,
        of: TextOf,
        format: FileFormat,
        typed: &str,
    ) -> Result<TextCheck, SettingsError> {
        let typed = without_bom(typed);
        let mut out = TextCheck::default();
        let mistake = |range: &Range<usize>, message: &str| Mistake {
            line: line_col(typed, range.start).line,
            message: message.to_owned(),
        };
        // The schema's reference is for the editor. Blanked rather than cut,
        // so that what is wrong elsewhere keeps its line.
        let text = match (format, parse(typed, format)) {
            (_, Err(e) | Ok((_, Some(e)))) => {
                out.mistakes.push(mistake(&e.range, &e.message));
                return Ok(out);
            }
            (FileFormat::Jsonc, Ok((root, None))) => jsonc::blanked(typed, &root, "$schema"),
            (_, Ok((_, None))) => typed.to_owned(),
        };
        if format == FileFormat::Jsonc && jsonc::is_empty(&text) {
            return Ok(out);
        }
        let (root, read, _) = match self.read_text(of, format, &text) {
            Ok(read) => read,
            Err(WriteError::Store(e)) => return Err(e),
            Err(e) => {
                out.mistakes.push(mistake(&(0..0), &e.to_string()));
                return Ok(out);
            }
        };
        // A value under a former key counts.
        for found in read.diagnostics.iter().filter(|d| d.code != "renamed") {
            let list = if found.severity == Severity::Error {
                &mut out.mistakes
            } else {
                &mut out.ignored
            };
            list.push(mistake(&found.range, &found.message));
        }
        for (range, key) in self.kept_back(of, &root, &read) {
            let message = format!("`{key}` can only be set in Kyubi itself, not in this file");
            out.mistakes.push(mistake(&range, &message));
        }
        if out.mistakes.is_empty() && !read.unread.is_empty() {
            out.mistakes
                .push(mistake(&(0..0), "a part of the text cannot be read"));
        }
        out.mistakes.sort_by_key(|m| m.line);
        out.ignored.sort_by_key(|m| m.line);
        Ok(out)
    }

    /// `typed` as the user's own text: without what [`Self::draft`] put at
    /// its top.
    fn own_text(&self, of: TextOf, format: FileFormat, typed: &str) -> Result<String, WriteError> {
        let check = self.check_text(of, format, typed)?;
        if !check.mistakes.is_empty() {
            return Err(WriteError::Invalid);
        }
        let own = without_heading(without_bom(typed), &heading(self.registry(), of, format));
        Ok(if format == FileFormat::Jsonc {
            if jsonc::is_empty(own) {
                // Comments alone are kept, with an object to stand by.
                let line = if own.is_empty() || own.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                format!("{own}{line}{}", empty_text(format))
            } else {
                jsonc::without_first(own, "$schema", &of.schema_reference())?
            }
        } else {
            own.to_owned()
        })
    }

    /// Takes `typed`, an edited [`Draft`] in `format`, as the settings of
    /// `account`, and seals it with what the draft left out. With `base`, the
    /// text it started from, it is refused when they changed since.
    ///
    /// # Errors
    ///
    /// The text has mistakes ([`Self::check_text`]); the settings changed
    /// meanwhile ([`WriteError::Conflict`]); or they could not be read or
    /// written.
    pub fn accept_account_text(
        &mut self,
        account: &str,
        format: FileFormat,
        typed: &str,
        base: Option<&str>,
    ) -> Result<(), WriteError> {
        let own = self.own_text(TextOf::Account, format, typed)?;
        self.change_account(account, |store, old| {
            // Of what is sealed now, which another program may have changed
            // since the store read it. It refuses a text with old room
            // tables, which would go unseen.
            let now = store.draft_of(&old.text, old.format)?;
            if base.is_some_and(|base| now.text != base) {
                return Err(WriteError::Conflict);
            }
            Ok(SealedText {
                format,
                text: own,
                kept: old.kept,
            })
        })
    }

    /// The text of `account`'s room settings with `typed`, an edited
    /// [`Draft`], as those of `target`, a room or a space, for the account's
    /// actor to seal as [`Settings::edit_rooms`]'s is.
    ///
    /// # Errors
    ///
    /// As [`Self::accept_account_text`].
    pub fn accept_room_text(
        &self,
        account: &str,
        target: &Target,
        typed: &str,
        base: Option<&str>,
    ) -> Result<String, WriteError> {
        if target.file() != FileId::Rooms(account.to_owned()) || !target.valid() {
            return Err(WriteError::InvalidTarget);
        }
        let of = if matches!(target, Target::Room { .. }) {
            TextOf::Room
        } else {
            TextOf::Space
        };
        let format = FileFormat::Jsonc;
        let own = self.own_text(of, format, typed)?;
        if let Some(base) = base
            && self.draft(target)?.text != base
        {
            return Err(WriteError::Conflict);
        }
        let old = self.rooms_text(account)?;
        let before = self.sealed_read(&old, format)?;
        let table = target.table();
        let path = table.path();
        let [kind, id] = path.as_slice() else {
            return Err(WriteError::InvalidTarget);
        };
        let pin = before.settings_parents.get(&table);
        let kept = kept(&before, self.registry(), &table);
        let mut text = jsonc::without_table(&old, kind, id)?;
        if pin.is_some() || !kept.is_empty() || own != empty_text(format) {
            let own = match pin {
                Some(pin) => jsonc::with_first(&own, "settings_parent", pin)?,
                None => own.clone(),
            };
            text = jsonc::with_table(&text, kind, id, &own)?;
        }
        for (section, key, value) in kept {
            let edit = SettingEdit {
                section,
                key,
                op: EditOp::Set(value),
            };
            text = edited(&text, format, self.registry(), &edit)?;
        }
        self.took(of, &own, (&before, &text), &table)?;
        Ok(text)
    }

    /// Checks that `after`, new room settings, says of `table` what the typed
    /// text says together with what was kept, and of everything else what
    /// was said `before`.
    fn took(
        &self,
        of: TextOf,
        typed: &str,
        (before, after): (&ReadFile, &str),
        table: &Table,
    ) -> Result<(), WriteError> {
        let registry = self.registry();
        let format = FileFormat::Jsonc;
        let after = self.sealed_read(after, format)?;
        let (_, typed, _) = self.read_text(of, format, typed)?;
        let others = |read: &ReadFile| {
            let mut sections = read.sections.clone();
            sections.retain(|s, values| s.table != *table && !values.is_empty());
            sections
        };
        let whole = values(&after, registry, table) == values(&typed, registry, &of.nameless())
            && kept(&after, registry, table) == kept(before, registry, table)
            && others(&after) == others(before)
            && after.settings_parents == before.settings_parents;
        if whole {
            Ok(())
        } else {
            Err(WriteError::Invalid)
        }
    }
}

/// `range`, moved back by the `at` bytes before the text it is in.
fn back(range: &Range<usize>, at: usize) -> Range<usize> {
    range.start.saturating_sub(at)..range.end.saturating_sub(at)
}

/// The schema that lies beside a text while it is edited, as a file's text.
///
/// # Errors
///
/// A setting's schema does not serialize.
pub fn schema_beside(registry: &Registry, of: TextOf) -> Result<String, SchemaError> {
    let schema = text_schema(registry, of, &convert::file_permits)?;
    serde_json::to_string_pretty(&schema).map_err(|source| SchemaError::Serialize {
        key: "$schema",
        source,
    })
}
