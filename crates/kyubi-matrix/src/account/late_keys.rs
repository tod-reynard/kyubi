// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Messages that came before their key, for the notification task
//! ([D500](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Levels](../../../docs/accounts-and-crypto.md#levels)).
//!
//! Messages and keys come over two connections (`SyncService` runs the
//! encryption's sync beside the room list's), so the first message of a new
//! session can be here before its key. Nobody can say yet whether it
//! mentions the user. Where the room's level would let it through only if it
//! did, [`LateKeys`] keeps it until matrix-sdk has decrypted it, and the
//! task asks the push rules again. matrix-sdk decrypts such a message by
//! itself, in its event cache, when the key arrives; nothing is asked of
//! anyone here.
//!
//! No event ID, room ID or text is logged here.

use std::collections::{BTreeSet, VecDeque};

use matrix_sdk::Room;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, RoomId};

use super::notify::{Arrived, thread_root};

/// How many messages of an account wait at most. The oldest gives way.
const MOST: usize = 256;

/// A message that waits for its key.
pub(super) struct Late {
    pub(super) room: Room,
    pub(super) event: OwnedEventId,
    /// The root of the thread it replies in, which it says in the clear.
    root: Option<OwnedEventId>,
    /// Whether only the inbox hears of it: it waited before the session
    /// started, or was notified of already without its text.
    pub(super) quietly: bool,
}

/// The messages that wait, oldest first.
#[derive(Default)]
pub(super) struct LateKeys(VecDeque<Late>);

impl LateKeys {
    /// Keeps a message until its key is here.
    pub(super) fn hold(&mut self, room: &Room, event: &Raw<AnySyncTimelineEvent>, quietly: bool) {
        let Some(id) = id_of(event) else { return };
        if self.0.len() == MOST {
            self.0.pop_front();
        }
        self.0.push_back(Late {
            room: room.clone(),
            event: id,
            root: thread_root(event),
            quietly,
        });
    }

    /// Takes those of `room` that matrix-sdk has decrypted.
    pub(super) fn decrypted(
        &mut self,
        room: &RoomId,
        events: &BTreeSet<OwnedEventId>,
    ) -> VecDeque<Late> {
        self.take(|late| late.room.room_id() == room && events.contains(&late.event))
    }

    /// Takes all, where reports of what was decrypted were lost.
    pub(super) fn all(&mut self) -> VecDeque<Late> {
        self.take(|_| true)
    }

    /// Puts one back that is still not decrypted.
    pub(super) fn put_back(&mut self, late: Late) {
        self.0.push_back(late);
    }

    /// Forgets a deleted message.
    pub(super) fn deleted(&mut self, room: &RoomId, event: &EventId) {
        self.0
            .retain(|late| late.room.room_id() != room || late.event != event);
    }

    /// Forgets what the user has read elsewhere: the messages of the
    /// receipt's part of `room` that `covered` says it reaches.
    pub(super) fn read(
        &mut self,
        room: &RoomId,
        part: &ReceiptThread,
        covered: impl Fn(&EventId) -> bool,
    ) {
        self.0.retain(|late| {
            let in_part = match part {
                ReceiptThread::Unthreaded => true,
                ReceiptThread::Main => late.root.is_none(),
                ReceiptThread::Thread(root) => late.root.as_ref() == Some(root),
                _ => false,
            };
            late.room.room_id() != room || !in_part || !covered(&late.event)
        });
    }

    fn take(&mut self, wanted: impl Fn(&Late) -> bool) -> VecDeque<Late> {
        let (taken, left) = std::mem::take(&mut self.0).into_iter().partition(wanted);
        self.0 = left;
        taken
    }
}

/// An event's ID.
pub(super) fn id_of(event: &Raw<AnySyncTimelineEvent>) -> Option<OwnedEventId> {
    event.get_field("event_id").ok().flatten()
}

/// Whether an event is still encrypted, for want of its key.
pub(super) fn is_encrypted(event: &Raw<AnySyncTimelineEvent>) -> bool {
    let kind = event.get_field::<String>("type").ok().flatten();
    kind.is_some_and(|kind| kind == "m.room.encrypted")
}

/// An event in the clear, where matrix-sdk has decrypted it since.
pub(super) async fn in_clear(room: &Room, event: &EventId) -> Option<Arrived> {
    let client = room.client();
    let (cache, _keep) = client.event_cache()?.room(room.room_id()).await.ok()?;
    let held = cache.find_event(event).await.ok().flatten()?;
    (!is_encrypted(held.raw())).then(|| Arrived::new(held.raw().clone(), true))
}
