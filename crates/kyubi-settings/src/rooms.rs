// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own room and space settings (D146;
//! [configuration.md, Sealed room settings](../../../docs/configuration.md#sealed-room-settings)).
//!
//! They name rooms, so no configuration file holds them: the account's actor
//! keeps them in a file sealed under the account's store key, and gives the
//! store their text. The text is JSONC in the form the `rooms` and `spaces`
//! tables of an account's settings file have, read by the same pipeline. An
//! edit gives the actor the new text to seal; the store takes it once the
//! actor says that it is on disk.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::accounts::SealedText;
use crate::edit::{EditOp, SettingEdit};
use crate::read::{FileKind, ReadFile, Section, Table, Unread};
use crate::schema::{FileFormat, Slot, SlotPermit};
use crate::store::{
    Context, FileId, Inspection, Origin, Place, ScopeFile, Settings, SettingsError,
};
use crate::text::Draft;
use crate::write::{Edit, Target, WriteError};

/// What the actor found in an account's sealed file. It has no `Debug`,
/// since the text names rooms.
#[derive(Clone, PartialEq, Eq)]
pub enum RoomsText {
    /// There is no file: no room has settings of its own.
    Missing,
    /// The text.
    Text(String),
    /// There is a file, and it could not be read or opened.
    Unread,
}

/// Where one setting's value in a room or a space comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomSetting {
    /// Every layer that defines it and what each did. No origin in it holds
    /// a room's or a space's ID.
    pub inspection: Inspection,
    /// The place in the inspection's layers of the room's or space's own
    /// values, plain or in a block for this system, if they define it.
    pub layer: Option<usize>,
    /// The value the sealed file holds for it there, which an edit changes
    /// and a reset removes.
    pub own: Option<Value>,
}

/// The settings a room or a space can hold, as they are in force there, for
/// an interface that names rooms by its own keys. It names neither the room
/// nor any space.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomReport {
    /// Whether it is of a space.
    pub space: bool,
    /// Each setting by its key.
    pub settings: BTreeMap<&'static str, RoomSetting>,
    /// What is set there, as a text to edit outside kyubi, unless it cannot
    /// be given out (D622). It names no room either.
    pub draft: Option<Draft>,
}

impl RoomSetting {
    /// Whether only an old plain table of the account's settings file sets it
    /// there, which no edit of the sealed file changes.
    pub fn in_file(&self) -> bool {
        self.layer.is_some() && self.own.is_none()
    }
}

impl RoomReport {
    /// Whether an old plain table of the account's settings file sets
    /// something there that the sealed file does not.
    pub fn in_file(&self) -> bool {
        self.settings.values().any(RoomSetting::in_file)
    }
}

/// The text of a sealed file that holds nothing.
const EMPTY: &str = "{\n}\n";

impl Settings {
    /// Takes an account's room settings from its actor, in the place of what
    /// it gave before. Ones that could not be read, or do not parse, count as
    /// holding the safest values in every room and space of the account
    /// (D147).
    ///
    /// # Errors
    ///
    /// The schema they are checked against is missing.
    pub fn set_rooms(&mut self, account: &str, rooms: RoomsText) -> Result<(), SettingsError> {
        let lost = || ReadFile {
            unread: Unread {
                file: true,
                ..Unread::default()
            },
            ..ReadFile::default()
        };
        let mut file = ScopeFile::empty(FileId::Rooms(account.to_owned()));
        match rooms {
            RoomsText::Missing => {}
            RoomsText::Text(text) => self.read_into(&mut file, text, FileFormat::Jsonc, lost)?,
            RoomsText::Unread => file.read = lost(),
        }
        self.rooms.insert(account.to_owned(), file);
        Ok(())
    }

    /// An account's room settings, as its actor last gave them.
    pub fn rooms(&self, account: &str) -> Option<&ScopeFile> {
        self.rooms.get(account)
    }

    /// The text of `account`'s room settings with `edits` applied in order,
    /// for its actor to seal. The store is unchanged until the actor gives
    /// the text back ([`Settings::set_rooms`]).
    ///
    /// # Errors
    ///
    /// An edit is refused as [`Settings::write`] refuses it, or is not for a
    /// room or a space of `account`; or it takes away a value that only the
    /// account's settings file has; or what the account holds could not be
    /// read, or was not given yet.
    pub fn edit_rooms(&self, account: &str, edits: &[Edit]) -> Result<String, WriteError> {
        let mut text = self.rooms_text(account)?;
        for edit in edits {
            let checked = self.checked(edit)?;
            if checked.file != FileId::Rooms(account.to_owned()) {
                return Err(WriteError::InvalidTarget);
            }
            let after = self.edited(&checked, &text, FileFormat::Jsonc)?;
            if matches!(edit.op, EditOp::Remove) && after == text && self.set_plainly(account, edit)
            {
                return Err(WriteError::InPlainFile);
            }
            text = after;
        }
        Ok(text)
    }

    /// Whether the account's settings file sets what `edit` is about, in a
    /// plain table from before the values of rooms were sealed.
    fn set_plainly(&self, account: &str, edit: &Edit) -> bool {
        let table = edit.target.table();
        self.occurrences(&edit.key).iter().any(|(file, section)| {
            matches!(file, FileId::Account(a) if a == account)
                && section.table == table
                && match &edit.condition {
                    None => self.is_own(section.condition.as_deref().unwrap_or_default()),
                    Some(_) => section.condition.is_some(),
                }
        })
    }

    /// The text of an account's room settings without anything that one room
    /// or space, `target`, sets, condition blocks and a pinned space
    /// included, for the account's actor to seal as
    /// [`Settings::edit_rooms`]'s is.
    ///
    /// # Errors
    ///
    /// `target` is not a room or a space of `account`, or what the account
    /// holds could not be read, or was not given yet.
    pub fn clear_room(&self, account: &str, target: &Target) -> Result<String, WriteError> {
        if target.file() != FileId::Rooms(account.to_owned()) {
            return Err(WriteError::InvalidTarget);
        }
        self.cleared(target, &self.rooms_text(account)?)
    }

    /// Moves what an account's settings still say of single rooms and spaces,
    /// from before those were sealed on their own (D146), to its room
    /// settings. Answers the text for the actor to seal, which has the old
    /// values beneath the sealed ones, key by key, as they apply already.
    /// Once it is given back ([`Settings::set_rooms`]), the next call takes
    /// the old tables out of the account's settings and answers `None`, as it
    /// does when there are none.
    ///
    /// # Errors
    ///
    /// One of the two could not be read whole, or not written.
    pub fn fold_rooms(&mut self, account: &str) -> Result<Option<String>, WriteError> {
        let id = FileId::Account(account.to_owned());
        let Some(old) = self.file(&id) else {
            return Ok(None);
        };
        let of_rooms = |section: &Section| section.table != Table::Top;
        let unread = &old.read.unread;
        if unread.file {
            return Err(WriteError::AccountUnread);
        }
        let lost = unread.rooms
            || unread.spaces
            || !unread.tables.is_empty()
            || unread.blocks.iter().any(of_rooms)
            || unread.keys.iter().any(|(section, _)| of_rooms(section));
        let tables: Vec<_> = old
            .read
            .sections
            .iter()
            .filter(|(section, _)| of_rooms(section))
            .map(|(section, values)| (section.clone(), values.clone()))
            .collect();
        let pins = old.read.settings_parents.clone();
        if lost {
            return Err(WriteError::InPlainFile);
        }
        if tables.is_empty() && pins.is_empty() {
            return Ok(None);
        }
        let before = self.rooms_text(account)?;
        let sealed = self.sealed_read(&before, FileFormat::Jsonc)?;
        let mut text = before.clone();
        for (section, values) in tables {
            let target = match section.table.clone() {
                Table::Room(room) => Target::Room {
                    account: account.to_owned(),
                    room,
                },
                Table::Space(space) => Target::Space {
                    account: account.to_owned(),
                    space,
                },
                Table::Top => continue,
            };
            let there = sealed.sections.get(&section);
            for (key, value) in values {
                if there.is_some_and(|there| there.contains_key(key)) {
                    continue;
                }
                let edit = Edit {
                    target: target.clone(),
                    condition: section.condition.clone(),
                    key: key.to_owned(),
                    op: EditOp::Set(value),
                };
                // A block of the sealed settings keeps what it says.
                let mut checked = self.checked(&edit)?;
                checked.exact = true;
                text = self.edited(&checked, &text, FileFormat::Jsonc)?;
            }
        }
        for (table, pin) in pins {
            if !sealed.settings_parents.contains_key(&table)
                && let [kind, id] = table.path().as_slice()
            {
                text = crate::jsonc::pinned(&text, kind, id, &pin)?;
            }
        }
        if text != before {
            return Ok(Some(text));
        }
        self.change_account(account, |store, old| {
            let text = store.without_rooms(old.format, &old.text)?;
            Ok(SealedText { text, ..old })
        })?;
        Ok(None)
    }

    /// An account's text without its tables of rooms and spaces. YAML is
    /// written anew from its values, since nothing else here takes a table
    /// out of it.
    fn without_rooms(&self, format: FileFormat, old: &str) -> Result<String, WriteError> {
        let read = self.sealed_read(old, format)?;
        let text = match format {
            FileFormat::Jsonc => {
                let text = crate::jsonc::without_key(old, "rooms")?;
                crate::jsonc::without_key(&text, "spaces")?
            }
            FileFormat::Toml => crate::toml::without_keys(old, &["rooms", "spaces"])?,
            FileFormat::Yaml => {
                let mut text = String::new();
                for (section, values) in &read.sections {
                    if section.table != Table::Top {
                        continue;
                    }
                    for (key, value) in values {
                        let edit = SettingEdit {
                            section: section.clone(),
                            key,
                            op: EditOp::Set(value.clone()),
                        };
                        text = crate::yaml::edit(&text, FileKind::Account, self.registry(), &edit)?;
                    }
                }
                text
            }
        };
        let after = self.sealed_read(&text, format)?;
        let mut kept = read.sections;
        kept.retain(|section, _| section.table == Table::Top);
        if after.sections == kept && after.settings_parents.is_empty() {
            Ok(text)
        } else {
            Err(WriteError::Mismatch {
                old: old.to_owned(),
                new: text,
            })
        }
    }

    pub(crate) fn rooms_text(&self, account: &str) -> Result<String, WriteError> {
        let file = self.rooms.get(account).ok_or(WriteError::RoomsUnread)?;
        if file.read.unread.file {
            return Err(WriteError::RoomsUnread);
        }
        Ok(if file.format.is_some() {
            file.text.clone()
        } else {
            EMPTY.to_owned()
        })
    }

    /// The settings that `place`, a room or a space of `account`, can hold,
    /// as they are in force there.
    ///
    /// # Errors
    ///
    /// The store cannot build the place's layers, or a setting does not
    /// resolve.
    pub fn report_room(
        &self,
        account: &str,
        place: Place<'_>,
    ) -> Result<RoomReport, SettingsError> {
        let owned = |id: &str| (account.to_owned(), id.to_owned());
        let (target, own_origin) = match place {
            Place::Account => return Err(SettingsError::UnknownAccount),
            Place::Room { id, .. } => {
                let (account, room) = owned(id);
                (Target::Room { account, room }, Origin::Room(id.to_owned()))
            }
            Place::Space { id, .. } => {
                let (account, space) = owned(id);
                let origin = Origin::Space(id.to_owned());
                (Target::Space { account, space }, origin)
            }
        };
        let slot = Slot {
            scope: target.scope(),
            condition: None,
        };
        let table = target.table();
        let sealed = self.rooms(account).map(|file| &file.read);
        let stack = self.stack(&Context::Account { account, place })?;
        let mut settings = BTreeMap::new();
        for meta in self.registry().settings() {
            if matches!(
                crate::convert::file_permits(meta, slot),
                SlotPermit::Never(_)
            ) {
                continue;
            }
            let mut inspection = stack.inspect(meta.key)?;
            let layer = inspection
                .layers
                .iter()
                .rposition(|l| l.origin == own_origin && self.is_own(&l.conditions));
            let own = sealed.and_then(|read| {
                read.sections
                    .get(&self.edit_section(&[read], &table, meta.key))?
                    .get(meta.key)
                    .cloned()
            });
            for layer in &mut inspection.layers {
                if let Origin::Room(id) | Origin::Space(id) | Origin::Account(id) =
                    &mut layer.origin
                {
                    id.clear();
                }
            }
            settings.insert(
                meta.key,
                RoomSetting {
                    inspection,
                    layer,
                    own,
                },
            );
        }
        Ok(RoomReport {
            space: matches!(target, Target::Space { .. }),
            settings,
            draft: self.draft(&target).ok(),
        })
    }
}
