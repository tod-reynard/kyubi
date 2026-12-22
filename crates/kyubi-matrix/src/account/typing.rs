// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who types in a room whose timeline is open (D186): what its forwarding
//! task says of them, until the timeline ends.

use std::sync::{Mutex, PoisonError};

use tokio::sync::mpsc;

use super::actor::AccountEvent;
use super::rows::{Person, RoomKey};

/// The one place that sends an open timeline's [`AccountEvent::Typing`].
/// The forwarding task may still run for a moment after the actor stopped
/// it, so the end is kept under the lock the sends take: the empty list
/// [`Self::end`] sends is the last.
pub(super) struct Typists {
    room: RoomKey,
    events: mpsc::UnboundedSender<AccountEvent>,
    ended: Mutex<bool>,
}

impl Typists {
    pub(super) fn new(room: RoomKey, events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        Self {
            room,
            events,
            ended: Mutex::new(false),
        }
    }

    /// Says that `people` type now, unless the timeline ended. Answers
    /// whether anybody still listens.
    pub(super) fn say(&self, people: Vec<Person>) -> bool {
        let ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        *ended || self.send(people)
    }

    /// The timeline ended: nobody follows who types there any more.
    pub(super) fn end(&self) {
        let mut ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        if !*ended {
            *ended = true;
            let _sent = self.send(Vec::new());
        }
    }

    fn send(&self, people: Vec<Person>) -> bool {
        let room = self.room;
        self.events
            .send(AccountEvent::Typing { room, people })
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{room_id, user_id};
    use tokio::sync::mpsc;

    use super::Typists;
    use crate::account::actor::AccountEvent;
    use crate::account::rows::{Keys, Person};

    /// D186: a list the forwarding task was still naming when its timeline
    /// ended is not sent, so nobody is left typing in a closed room.
    #[test]
    fn a_list_after_the_end_is_not_sent() {
        let keys = Keys::default();
        let (events, mut sent) = mpsc::unbounded_channel();
        let typists = Typists::new(keys.room(room_id!("!r:hs.test")), events);
        let bob = Person::new(&keys, user_id!("@bob:hs.test"), None, None);
        assert!(typists.say(vec![bob.clone()]));
        typists.end();
        assert!(typists.say(vec![bob]), "the task ends by its abort alone");
        typists.end();
        let mut counts = Vec::new();
        while let Ok(AccountEvent::Typing { people, .. }) = sent.try_recv() {
            counts.push(people.len());
        }
        assert_eq!(counts, [1, 0]);
    }
}
