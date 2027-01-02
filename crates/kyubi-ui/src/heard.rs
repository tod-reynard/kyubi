// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What one account has heard that notifies, for the numbers of its rooms
//! ([D1240](../../docs/architecture.md#decision-records)).
//!
//! The inbox holds a message once, under one account, however many received
//! it (IB-2). A room's number is the account's own, so each account keeps what
//! it heard itself, by the same calls of the core
//! (`kyubi_core::inbox`); `kyubi_core::inbox::number` counts it. Nothing
//! here is written down, and no message's text is kept.

use std::collections::HashMap;

use kyubi_core::inbox::number::{self, Heard};
use kyubi_core::inbox::{self, Note, Receipt};
use kyubi_core::layout::AcctRef;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_matrix::account::rows::RoomKey;

/// The messages an account heard, and how many of them wait in each room.
#[derive(Default)]
pub struct HeardNotes {
    /// The latest first, as the core keeps them.
    notes: Vec<Note>,
    /// Those to everyone in their room alone (D506), and whether each
    /// notifies in a room set to mentions where such a one is an ordinary
    /// message.
    to_everyone: HashMap<u64, bool>,
    /// What waits in each room where something does.
    rooms: HashMap<RoomKey, Heard>,
}

impl HeardNotes {
    /// The messages, the latest first.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// What waits in `room`.
    pub fn in_room(&self, room: RoomKey) -> Heard {
        self.rooms.get(&room).copied().unwrap_or_default()
    }

    /// Changes the messages by one of the core's calls.
    fn change(&mut self, by: impl FnOnce(Vec<Note>) -> Vec<Note>) {
        self.notes = by(std::mem::take(&mut self.notes));
        self.to_everyone
            .retain(|event, _| self.notes.iter().any(|note| note.event == *event));
        self.count();
    }

    fn count(&mut self) {
        self.rooms.clear();
        for note in self.notes.iter().filter(|note| !note.done) {
            let room = RoomKey(note.room);
            self.rooms
                .entry(room)
                .or_insert_with(|| number::heard(&self.notes, room.0));
        }
    }

    /// Hears `note`; `to_everyone` where it is to everyone in the room alone.
    pub fn hear(&mut self, note: Note, to_everyone: Option<bool>) {
        if let Some(ordinary) = to_everyone {
            self.to_everyone.insert(note.event, ordinary);
        }
        self.change(|notes| inbox::note_added(notes, note));
    }

    /// Lets go of an event: it was deleted, or does not notify after all.
    pub fn forget(&mut self, event: u64) {
        if self.notes.iter().any(|note| note.event == event) {
            self.change(|notes| inbox::note_removed(notes, event));
        }
    }

    /// The account's receipt in a room moved.
    pub fn read(&mut self, account: AcctRef, room: RoomKey, receipt: Receipt, at: u64) {
        self.change(|notes| inbox::receipt_seen(notes, account, room.0, receipt, at));
    }

    /// Has the messages to everyone count as `setting` says for their rooms.
    pub fn everyone_counts(&mut self, setting: impl Fn(RoomKey) -> RoomMentions) {
        for note in &mut self.notes {
            if let Some(ordinary) = self.to_everyone.get(&note.event) {
                note.mention = setting(RoomKey(note.room)) == RoomMentions::Mention;
                note.loud = note.mention || *ordinary;
            }
        }
        self.count();
    }
}
