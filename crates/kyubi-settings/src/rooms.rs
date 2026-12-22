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

use crate::read::{ReadFile, Unread};
use crate::schema::FileFormat;
use crate::store::{FileId, ScopeFile, Settings, SettingsError};
use crate::write::{Edit, WriteError};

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
        let mut file = ScopeFile {
            id: FileId::Rooms(account.to_owned()),
            path: None,
            format: None,
            text: String::new(),
            read: ReadFile::default(),
            diagnostics: Vec::new(),
            base_lost: false,
        };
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
    /// room or a space of `account`; or what the account holds could not be
    /// read, or was not given yet.
    pub fn edit_rooms(&self, account: &str, edits: &[Edit]) -> Result<String, WriteError> {
        let file = self.rooms.get(account).ok_or(WriteError::RoomsUnread)?;
        if file.read.unread.file {
            return Err(WriteError::RoomsUnread);
        }
        let mut text = if file.format.is_some() {
            file.text.clone()
        } else {
            EMPTY.to_owned()
        };
        for edit in edits {
            let checked = self.checked(edit)?;
            if checked.file != file.id {
                return Err(WriteError::InvalidTarget);
            }
            text = self.edited(&checked, &text, FileFormat::Jsonc)?;
        }
        Ok(text)
    }
}
