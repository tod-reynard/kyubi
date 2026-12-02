// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kyubi-owned values an account actor sends to the UI: room-list
//! entries and timeline rows (glossary: *entry*, *row*). matrix-sdk-ui's
//! items cannot be built outside the SDK, so the actor converts each one
//! here and views, renderers and test fakes see only these types
//! ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
//!
//! No room ID, user ID or event ID crosses to the UI: each is interned to a
//! per-process integer key ([`RoomKey`], [`UserKey`], [`RowKey`]), which is
//! also what accessibility IDs and automation aliases use. The display
//! strings a view must show (a room's name, a sender's name, a message's
//! text) are carried as text; snapshots redact them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk_ui::room_list_service::RoomListItem;
use matrix_sdk_ui::spaces::SpaceRoom;
use matrix_sdk_ui::timeline::{EventSendState, TimelineDetails, TimelineItem};

/// A room, as the UI names it: an interned key, never the room ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoomKey(pub u64);

/// A user, as the UI names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserKey(pub u64);

/// A timeline row's stable identity within one timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowKey(pub u64);

/// One room-list entry.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomEntry {
    /// The room's key.
    pub room: RoomKey,
    /// The room's display name as the SDK computed it.
    pub name: String,
    /// Whether the account's `m.direct` account data, as last synced,
    /// lists the room as a direct room with someone.
    pub direct: bool,
}

/// One space tab of the navigator: a top-level joined space.
#[derive(Clone, PartialEq, Eq)]
pub struct SpaceTab {
    /// The space's key, from the same interner as rooms.
    pub space: RoomKey,
    /// The space's display name as the SDK computed it.
    pub name: String,
}

impl std::fmt::Debug for SpaceTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceTab")
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

/// Converts a joined space.
pub fn space(keys: &Keys, room: &SpaceRoom) -> SpaceTab {
    SpaceTab {
        space: keys.room(&room.room_id),
        name: room.display_name.clone(),
    }
}

/// Where a message the account sent stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendState {
    /// Received from the server: not a local echo.
    Remote,
    /// A local echo still in the send queue.
    Sending,
    /// A local echo the server acknowledged.
    Sent,
    /// A local echo whose send failed.
    Failed,
}

/// What a row shows.
#[derive(Clone, PartialEq, Eq)]
pub enum RowContent {
    /// A message with a text body (`m.text`, `m.notice`, `m.emote` and the
    /// other msgtypes' fallback body).
    Message {
        /// The body text.
        body: String,
    },
    /// Any other event: membership, state, an undecryptable message.
    Other,
    /// A day divider, the read marker or the start of the timeline.
    Virtual,
}

/// One timeline row (glossary: *row*).
#[derive(Clone, PartialEq, Eq)]
pub struct TimelineRow {
    /// The row's identity.
    pub key: RowKey,
    /// The sender, for event rows.
    pub sender: Option<UserKey>,
    /// The sender's display name, or the user ID when there is none.
    pub sender_name: String,
    /// Whether the account itself sent it.
    pub own: bool,
    /// The send state.
    pub send_state: SendState,
    /// What it shows.
    pub content: RowContent,
}

impl std::fmt::Debug for RoomEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomEntry")
            .field("room", &self.room)
            .field("direct", &self.direct)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for TimelineRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimelineRow")
            .field("key", &self.key)
            .field("sender", &self.sender)
            .field("own", &self.own)
            .field("send_state", &self.send_state)
            .finish_non_exhaustive()
    }
}

/// The per-process interner from Matrix identifiers to the keys the UI
/// sees. Shared by an account's tasks; a lookup, not a decision.
#[derive(Clone, Default)]
pub struct Keys {
    inner: Arc<Mutex<KeysInner>>,
}

#[derive(Default)]
struct KeysInner {
    rooms: HashMap<OwnedRoomId, RoomKey>,
    room_ids: HashMap<RoomKey, OwnedRoomId>,
    users: HashMap<OwnedUserId, UserKey>,
    rows: HashMap<String, RowKey>,
    next: u64,
}

impl KeysInner {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl Keys {
    /// The key of `room`, made on first sight.
    pub fn room(&self, room: &RoomId) -> RoomKey {
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.rooms.get(room) {
            return *key;
        }
        let key = RoomKey(inner.fresh());
        inner.rooms.insert(room.to_owned(), key);
        inner.room_ids.insert(key, room.to_owned());
        key
    }

    /// The room a key names, if it was made here.
    pub fn room_id(&self, key: RoomKey) -> Option<OwnedRoomId> {
        self.inner.lock().unwrap().room_ids.get(&key).cloned()
    }

    /// The key of `user`, made on first sight.
    pub fn user(&self, user: &UserId) -> UserKey {
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.users.get(user) {
            return *key;
        }
        let key = UserKey(inner.fresh());
        inner.users.insert(user.to_owned(), key);
        key
    }

    fn row(&self, unique: &str) -> RowKey {
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.rows.get(unique) {
            return *key;
        }
        let key = RowKey(inner.fresh());
        inner.rows.insert(unique.to_owned(), key);
        key
    }
}

/// Converts a room-list item.
pub fn entry(keys: &Keys, item: &RoomListItem) -> RoomEntry {
    RoomEntry {
        room: keys.room(item.room_id()),
        name: item
            .cached_display_name()
            .map_or_else(String::new, |name| name.to_string()),
        direct: item.direct_targets_length() != 0,
    }
}

/// Converts a timeline item.
pub fn row(keys: &Keys, item: &Arc<TimelineItem>) -> TimelineRow {
    let key = keys.row(&item.unique_id().0);
    let Some(event) = item.as_event() else {
        return TimelineRow {
            key,
            sender: None,
            sender_name: String::new(),
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Virtual,
        };
    };
    let sender_name = match event.sender_profile() {
        TimelineDetails::Ready(profile) => profile
            .display_name
            .clone()
            .unwrap_or_else(|| event.sender().to_string()),
        _ => event.sender().to_string(),
    };
    let send_state = match event.send_state() {
        None => SendState::Remote,
        Some(EventSendState::NotSentYet { .. }) => SendState::Sending,
        Some(EventSendState::Sent { .. }) => SendState::Sent,
        Some(_) => SendState::Failed,
    };
    let content = match event.content().as_message() {
        Some(message) => RowContent::Message {
            body: message.body().to_owned(),
        },
        None => RowContent::Other,
    };
    TimelineRow {
        key,
        sender: Some(keys.user(event.sender())),
        sender_name,
        own: event.is_own(),
        send_state,
        content,
    }
}
