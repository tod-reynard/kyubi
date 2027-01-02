// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The changes of a room that came encrypted (MSC4362), as a timeline shows
//! them ([D1098](../../../../docs/architecture.md#decision-records)).
//!
//! matrix-sdk decrypts such an event where it reads it from a room's
//! history, and leaves one that a sync brings as it came. And what an event
//! says was there before (`unsigned.prev_content`) is encrypted in both.
//! [`SealedChanges`] opens what is still closed, for one open timeline, and
//! puts what it finds on the converted rows. Each timeline asks it before it
//! converts an item, and again when a key comes.
//!
//! What counts of an encrypted event is decided where the room's state is
//! read (`encrypted_state`), by the core. Nothing that is read here becomes
//! the room's state, and none of it goes into a log.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kyubi_core::encrypted_state::Sealed;
use matrix_sdk::Room;
use matrix_sdk::deserialized_responses::EncryptionInfo;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedEventId, RoomId};
use matrix_sdk_ui::timeline::{EventTimelineItem, TimelineItem, TimelineItemContent};
use serde_json::{Value, json};
use tokio::sync::broadcast::{self, error::RecvError};

use super::changes::{Change, is_ciphertext};
use super::encrypted_state::{self, ENCRYPTED, KeysCame};
use super::previews::locked;
use super::rows::{self, Keys, RowContent, Shield, TimelineRow};

/// What is known of the encrypted changes in one open timeline.
pub(super) struct SealedChanges {
    keys: Keys,
    known: Mutex<HashMap<OwnedEventId, Known>>,
}

/// What is known of one.
struct Known {
    /// The JSON of the timeline's item it was read from. The item has another
    /// once it is deleted, or once matrix-sdk has decrypted it.
    of: Box<str>,
    /// How matrix-sdk decrypted the item, if it did. It can learn later whose
    /// key it was.
    by: Option<EncryptionInfo>,
    told: Told,
}

/// What a change says.
#[derive(PartialEq)]
enum Told {
    /// This.
    Open {
        change: Arc<Change>,
        /// The event, decrypted.
        json: Arc<str>,
        /// How it was encrypted, where matrix-sdk's item doesn't say so.
        info: Option<Arc<EncryptionInfo>>,
    },
    /// It can't be read here.
    Locked,
    /// Nothing that counts.
    Nothing,
}

/// The encrypted change of the room that `item` is, with its JSON: one that
/// is there and not deleted.
fn sealed(item: &TimelineItem) -> Option<(&EventTimelineItem, &Raw<AnySyncTimelineEvent>)> {
    let event = item.as_event()?;
    let kind = match event.content() {
        TimelineItemContent::OtherState(state) => state.content().event_type(),
        TimelineItemContent::FailedToParseState { event_type, .. } => event_type.clone(),
        _ => return None,
    };
    if kind != StateEventType::RoomEncrypted && event.encryption_info().is_none() {
        return None;
    }
    let raw = event.original_json()?;
    let unsigned: Option<Value> = raw.get_field("unsigned").ok().flatten();
    let deleted = unsigned.is_some_and(|unsigned| unsigned.get("redacted_because").is_some());
    (!deleted).then_some((event, raw))
}

impl SealedChanges {
    pub(super) fn new(keys: Keys) -> Self {
        Self {
            keys,
            known: Mutex::default(),
        }
    }

    /// Opens the encrypted changes among `items` that nothing is known of
    /// yet.
    pub(super) async fn learn(&self, room: &Room, items: impl Iterator<Item = &Arc<TimelineItem>>) {
        self.open(room, items, false).await;
    }

    /// Opens them again after a key came, which can open more or say whose the
    /// ones are that were taken. Answers whether any says something else now,
    /// so that the timeline converts its rows again.
    pub(super) async fn learn_again(
        &self,
        room: &Room,
        items: impl Iterator<Item = &Arc<TimelineItem>>,
    ) -> bool {
        self.open(room, items, true).await
    }

    async fn open(
        &self,
        room: &Room,
        items: impl Iterator<Item = &Arc<TimelineItem>>,
        again: bool,
    ) -> bool {
        let mut changed = false;
        for (event, raw) in items.filter_map(|item| sealed(item)) {
            let Some(id) = event.event_id() else {
                continue;
            };
            let of = raw.json().get();
            let by = event.encryption_info();
            // No key makes one count that was refused.
            let done = |known: &Known| {
                *known.of == *of
                    && known.by.as_ref() == by
                    && !(again && known.told != Told::Nothing)
            };
            if locked(&self.known).get(id).is_some_and(done) {
                continue;
            }
            let told = self.read(room, raw.cast_ref_unchecked(), by).await;
            let mut known = locked(&self.known);
            changed |= known.get(id).is_none_or(|known| known.told != told);
            let (of, by) = (of.into(), by.cloned());
            known.insert(id.to_owned(), Known { of, by, told });
        }
        changed
    }

    /// Reads the change `raw`, which matrix-sdk has decrypted if there is
    /// `info`.
    async fn read(
        &self,
        room: &Room,
        raw: &Raw<AnySyncStateEvent>,
        info: Option<&EncryptionInfo>,
    ) -> Told {
        let (event, info) = match info {
            Some(info) if encrypted_state::is_taken(raw, info) => (raw.clone(), None),
            Some(_) => return Told::Nothing,
            None => match encrypted_state::decrypt(room, raw).await {
                Ok(inside) => (inside.event, Some(inside.info)),
                Err(Sealed::Locked) => return Told::Locked,
                Err(_) => return Told::Nothing,
            },
        };
        let Ok(mut event) = serde_json::from_str::<Value>(event.json().get()) else {
            return Told::Nothing;
        };
        let before = before(room, &event).await;
        if let Some(unsigned) = event.get_mut("unsigned").and_then(Value::as_object_mut) {
            // What the homeserver says there in the clear is not what an
            // encrypted event replaced.
            match before {
                Some(content) => unsigned.insert("prev_content".to_owned(), content),
                None => unsigned.remove("prev_content"),
            };
        }
        let json: Arc<str> = event.to_string().into();
        let Some(change) =
            Change::inside(&self.keys, self.keys.room(room.room_id()), &event, &json)
        else {
            return Told::Nothing;
        };
        let change = Arc::new(change);
        Told::Open { change, json, info }
    }

    /// Puts what the encrypted change `item` says on its `row`.
    pub(super) fn attach(&self, item: &TimelineItem, row: &mut TimelineRow) {
        let Some(event) = item.as_event() else {
            return;
        };
        let known = locked(&self.known);
        let Some(known) = event.event_id().and_then(|id| known.get(id)) else {
            return;
        };
        // A deleted one says nothing any more, but what was refused has no
        // line then either.
        let there = sealed(item).is_some_and(|(_, raw)| *known.of == *raw.json().get());
        if !there && known.told != Told::Nothing {
            return;
        }
        match &known.told {
            // The row says so.
            Told::Locked => {}
            Told::Nothing => {
                row.content = RowContent::Other;
                if let Some(source) = &mut row.source {
                    let source = Arc::make_mut(source);
                    (source.shield, source.shared) = (Shield::None, None);
                }
            }
            Told::Open { change, json, info } => {
                row.content = RowContent::Change(Arc::clone(change));
                if let Some(source) = &mut row.source {
                    let source = Arc::make_mut(source);
                    source.original = Some(Arc::clone(json));
                    if let Some(info) = info {
                        (source.shield, source.shared) = rows::vouched(&self.keys, event, info);
                    }
                }
            }
        }
    }
}

/// What the encrypted change `event` says was there before, decrypted. The
/// homeserver has to say whose that event was and what its ID is, since an
/// event counts only where its key is its sender's (ST-2).
async fn before(room: &Room, event: &Value) -> Option<Value> {
    let unsigned = &event["unsigned"];
    let content = &unsigned["prev_content"];
    if !is_ciphertext(content) {
        return None;
    }
    let packed = format!(
        "{}:{}",
        event["type"].as_str()?,
        event["state_key"].as_str()?
    );
    let earlier = json!({
        "type": ENCRYPTED,
        "state_key": packed,
        "event_id": unsigned["replaces_state"].as_str()?,
        "sender": unsigned["prev_sender"].as_str()?,
        // Nothing says when it was sent.
        "origin_server_ts": 0,
        "content": content,
    });
    let earlier = Raw::new(&earlier).ok()?.cast_unchecked();
    let earlier = encrypted_state::decrypt(room, &earlier).await.ok()?;
    let content: Option<Value> = earlier.event.get_field("content").ok().flatten();
    content.filter(Value::is_object)
}

/// The keys that come while a timeline is open.
pub(super) struct NewKeys(Option<broadcast::Receiver<KeysCame>>);

impl NewKeys {
    /// Follows them from now on: before the first item is read, so that none
    /// falls between.
    pub(super) fn of(keys: &Keys) -> Self {
        Self(Some(keys.sealed_state().keys()))
    }

    /// Waits until a key of `room` may have come.
    pub(super) async fn came(&mut self, room: &RoomId) {
        loop {
            let Some(keys) = &mut self.0 else {
                return std::future::pending().await;
            };
            match keys.recv().await {
                Ok(Some(rooms)) if !rooms.iter().any(|came| came == room) => {}
                Ok(_) | Err(RecvError::Lagged(_)) => return,
                Err(RecvError::Closed) => self.0 = None,
            }
        }
    }
}
