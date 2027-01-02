// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's own messages that somebody else deleted, for the inbox
//! ([D1081](../../../../docs/architecture.md#decision-records);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox),
//! IB-35, IB-36 and IB-40).
//!
//! `OwnDeleted` hears of every deletion that a sync brings, that a cut sync
//! left out (`super::missed`) or that the look through a room after a start
//! goes over (`super::look`). Which of them the list takes, and which stand
//! in it as one, is `kyubi_core::inbox::deletions`'s. This file reads the
//! deletion's event and the copy this computer has of what was deleted, keeps
//! who and why beside the core's entry, and tells the UI. Nothing is asked of
//! the homeserver.
//!
//! The list is a sealed custom value in the account's SDK state store
//! (`Purpose::OwnDeleted`). No room, event, user or reason is logged, and what
//! a message said is not read.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::inbox::deletions::{self, Deleted, Deletion, Kind, hear};
use kyubi_core::inbox::removal::Hand;
use kyubi_core::membership::Words;
use kyubi_core::notify::SharedEvent;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::room::redaction::SyncRoomRedactionEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, UserId};
use matrix_sdk::{Client, Room};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Mutex, mpsc};
use tokio::time::Instant;

use super::actor::AccountEvent;
use super::look::settled;
use super::membership::{shown, shown_name};
use super::missed::deletes;
use super::notify::{ProfileIds, now_ms};
use super::own_users::ProfileUsers;
use super::person::CutText;
use super::put_out::if_fit;
use super::readers::person_in;
use super::room_settings::{RoomSettingsLookups, read_inputs};
use super::rows::{Keys, Person, RoomKey};
use crate::fault::Fault;
use crate::log_events;
use crate::storage::sealed::{Purpose, open, seal};
use crate::storage::{AcctId, StoreKey};

/// The state store's key of the sealed list. It names no identifier, and not
/// the client.
const LIST_KEY: &[u8] = b"messages.deleted_by_others.v1";

/// Which deleted messages leave a line in a room (D1033). With `none` its
/// deletions are not listed either.
const SETTING: &str = "messages.timeline.show_deleted_messages";

/// How many deletions are taken in before the list is kept and told.
const AT_ONCE: usize = 64;

/// How long the event cache may take to hold what a sync brought, for all that
/// is taken in at once. It takes in one room after another, each with a write,
/// so a large answer keeps the last of them waiting; nothing else waits here.
const SETTLE: Duration = Duration::from_secs(10);

/// The event types that hold what somebody wrote.
const MESSAGES: [&str; 4] = [
    "m.room.message",
    "m.sticker",
    "m.poll.start",
    "org.matrix.msc3381.poll.start",
];

/// One message of the account's that somebody else deleted, as the UI shows
/// it.
#[derive(Clone, PartialEq, Eq)]
pub struct DeletedByOther {
    /// The core's entry. Its room is the [`RoomKey`]'s number, and its events
    /// and person have the profile's numbers.
    pub deletion: Deletion,
    /// The message.
    pub event: SharedEvent,
    /// The event that its run is known by.
    pub run: SharedEvent,
    /// Who deleted it.
    pub by: Person,
    /// The reason they gave, cut where the core cuts one. Text somebody else
    /// wrote.
    pub reason: Option<CutText>,
}

impl std::fmt::Debug for DeletedByOther {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeletedByOther")
            .field("room", &self.deletion.room)
            .field("seen", &self.deletion.seen)
            .finish_non_exhaustive()
    }
}

/// An entry, as the sealed value holds it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    room: OwnedRoomId,
    /// The message.
    event: OwnedEventId,
    /// What deleted it.
    deletion: OwnedEventId,
    /// What deleted the first of its run.
    run: OwnedEventId,
    at: u64,
    by: OwnedUserId,
    /// The name they had in the room then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default)]
    seen: bool,
}

/// What is read of a deletion's event. A field that is no such value counts as
/// missing, since whoever sent the event chose it.
#[derive(Deserialize)]
struct Said {
    #[serde(default, deserialize_with = "if_fit")]
    event_id: Option<OwnedEventId>,
    #[serde(default, deserialize_with = "if_fit")]
    sender: Option<OwnedUserId>,
    #[serde(default, deserialize_with = "if_fit")]
    origin_server_ts: Option<u64>,
    #[serde(default, deserialize_with = "if_fit")]
    content: Option<SaidContent>,
}

#[derive(Deserialize)]
struct SaidContent {
    #[serde(default, deserialize_with = "if_fit")]
    reason: Option<String>,
}

/// What the copy on this computer says of what was deleted.
struct Copy {
    own: bool,
    kind: Kind,
    /// The event that the copy names as what deleted it.
    because: Option<OwnedEventId>,
}

impl Copy {
    fn of(event: &TimelineEvent, own: &UserId) -> Option<Self> {
        let raw = event.raw();
        let kind = raw.get_field::<String>("type").ok().flatten()?;
        // A change of the room is an event with a key, whatever its type.
        let state = raw.get_field::<Value>("state_key").ok().flatten().is_some();
        let unsigned = raw.get_field::<Value>("unsigned").ok().flatten();
        Some(Self {
            own: event.sender().is_some_and(|sender| sender == own),
            kind: match kind.as_str() {
                _ if state => Kind::Other,
                "m.room.encrypted" => Kind::Unclear,
                kind if MESSAGES.contains(&kind) => Kind::Message,
                _ => Kind::Other,
            },
            because: unsigned
                .as_ref()
                .and_then(|unsigned| unsigned.pointer("/redacted_because/event_id"))
                .and_then(Value::as_str)
                .and_then(|id| EventId::parse(id).ok()),
        })
    }
}

/// A deletion that was heard of.
struct Heard {
    room: Room,
    event: Raw<AnySyncTimelineEvent>,
}

/// What was read of one, before the core is asked.
struct Facts {
    /// The entry it would be.
    entry: Stored,
    by: Hand,
    copy: Option<Copy>,
    lists: bool,
}

/// Where the account's other tasks hand on the deletions that no sync brought
/// by itself.
#[derive(Clone)]
pub struct Hears(mpsc::UnboundedSender<Heard>);

impl Hears {
    /// `event` of `room` is a deletion.
    pub(super) fn hear(&self, room: &Room, event: &Raw<AnySyncTimelineEvent>) {
        let _passed = self.0.send(Heard {
            room: room.clone(),
            event: event.clone(),
        });
    }
}

/// What an [`OwnDeleted`] is made with.
pub struct Parts {
    /// The account's client.
    pub client: Client,
    /// The account.
    pub acct: AcctId,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner of events and users.
    pub ids: ProfileIds,
    /// The users of the profile's accounts.
    pub own_users: Option<ProfileUsers>,
    /// Where settings lookups go.
    pub lookups: Option<RoomSettingsLookups>,
    /// Where events for the UI go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key, which seals the list.
    pub key: Arc<StoreKey>,
}

/// The account's list, and what is told with it.
#[derive(Clone)]
pub struct OwnDeleted {
    parts: Arc<Parts>,
    stored: Arc<Mutex<Vec<Stored>>>,
}

impl OwnDeleted {
    /// Opens the account's list, tells the UI of it where it holds any, and
    /// listens for deletions. It is called before the sync starts; the task it
    /// gives runs beside it, and ends once the handler and each [`Hears`] are
    /// gone.
    pub async fn start(
        parts: Parts,
    ) -> (
        Self,
        Hears,
        EventHandlerHandle,
        impl Future<Output = ()> + Send + 'static,
    ) {
        let (tx, mut heard) = mpsc::unbounded_channel();
        let hears = Hears(tx);
        let synced = hears.clone();
        let client = parts.client.clone();
        let handler =
            client.add_event_handler(move |event: Raw<SyncRoomRedactionEvent>, room: Room| {
                synced.hear(&room, event.cast_ref_unchecked());
                std::future::ready(())
            });
        let stored = read(&parts).await;
        let this = Self {
            parts: Arc::new(parts),
            stored: Arc::new(Mutex::new(stored)),
        };
        {
            let stored = this.stored.lock().await;
            if !stored.is_empty() {
                this.tell(&stored).await;
            }
        }
        let takes = this.clone();
        let follow = async move {
            let mut batch = Vec::new();
            while heard.recv_many(&mut batch, AT_ONCE).await > 0 {
                takes.take_in(std::mem::take(&mut batch)).await;
            }
        };
        (this, hears, handler, follow)
    }

    /// Reads what was heard, puts it to the core, one after another, and keeps
    /// and tells what follows once. The list is free while it reads, so that
    /// the account's actor never waits for the event cache.
    async fn take_in(&self, batch: Vec<Heard>) {
        let until = Instant::now() + SETTLE;
        let mut read = Vec::with_capacity(batch.len());
        for heard in &batch {
            read.extend(self.facts(heard, until).await);
        }
        let mut stored = self.stored.lock().await;
        let mut new = false;
        for facts in read {
            new |= self.heard(&mut stored, facts).unwrap_or(false);
        }
        if new {
            tracing::info!(name: log_events::ACCOUNT_OWN_DELETED, entries = stored.len());
            self.write(&stored).await;
            self.tell(&stored).await;
        }
    }

    /// What the core and the list need of a deletion. `None` for an event that
    /// cannot be read as one.
    async fn facts(&self, heard: &Heard, until: Instant) -> Option<Facts> {
        let parts = &*self.parts;
        let room = &heard.room;
        let id = room.room_id();
        let event = deletes(room, &heard.event)?;
        let said: Said = serde_json::from_str(heard.event.json().get()).ok()?;
        let deletion = said.event_id?;
        let own = parts.client.user_id()?;
        let by = match &said.sender {
            None => Hand::Unknown,
            Some(by) if by == own => Hand::Own,
            Some(by) if self.is_own(by) => Hand::Profile,
            Some(_) => Hand::Other,
        };
        let copy = match by {
            Hand::Other => copy_of(room, own, &event, &deletion, until).await,
            // Of these the core takes none, whatever was deleted.
            _ => None,
        };
        // The settings are asked for only where the answer has a say.
        let lists = match &copy {
            Some(copy) if copy.own => self.lists(room).await,
            _ => false,
        };
        let person = said.sender?;
        let now = now_ms().unwrap_or(0);
        let reason = said.content.and_then(|content| content.reason);
        let entry = Stored {
            room: id.to_owned(),
            event,
            run: deletion.clone(),
            deletion,
            at: said.origin_server_ts.unwrap_or(now),
            name: match room.get_member_no_sync(&person).await {
                Ok(Some(member)) => member.display_name().and_then(shown_name),
                _ => None,
            },
            by: person,
            reason: reason.filter(|reason| !reason.trim().is_empty()),
            seen: false,
        };
        Some(Facts {
            entry,
            by,
            copy,
            lists,
        })
    }

    /// Puts one deletion to the core, and has `stored` hold what follows. Says
    /// whether it went in.
    fn heard(&self, stored: &mut Vec<Stored>, facts: Facts) -> Option<bool> {
        let Facts {
            entry,
            by,
            copy,
            lists,
        } = facts;
        let deletion = entry.deletion.clone();
        let mut held = stored.clone();
        held.push(entry);
        let mut entries = self.entries(&held);
        let new = entries.pop()?;
        let answer = hear(
            entries,
            Deleted {
                room: new.room,
                event: new.event,
                deletion: new.deletion,
                at: new.at,
                by,
                own: copy.as_ref().map(|copy| copy.own),
                kind: copy.as_ref().map_or(Kind::Other, |copy| copy.kind),
                already: copy
                    .and_then(|copy| copy.because)
                    .is_some_and(|because| because != deletion),
                lists,
                person: new.person,
                reason: new.reason,
            },
            now_ms().unwrap_or(0),
        );
        if answer.new {
            *stored = self.records(&answer.list, &held);
        }
        Some(answer.new)
    }

    /// Whether `room` lists such deletions. Where the setting cannot be read
    /// it does: the entry stays on this computer, and one that is missing
    /// nobody would miss.
    async fn lists(&self, room: &Room) -> bool {
        let parts = &*self.parts;
        let Some(lookups) = &parts.lookups else {
            return true;
        };
        let inputs = read_inputs(&parts.client, room).await;
        let keys = [SETTING.to_owned()];
        let answer = lookups.ask(&parts.acct.to_string(), &inputs, &keys).await;
        let value = answer.and_then(|values| values.into_iter().next().flatten());
        value.is_none_or(|value| value.as_str() != Some("none"))
    }

    /// The user has seen the deletions of these messages, by their numbers
    /// (IB-35).
    pub async fn seen(&self, events: &[u64]) {
        let mut stored = self.stored.lock().await;
        let list = deletions::seen(self.entries(&stored), events);
        let after = self.records(&list, &stored);
        if after != *stored {
            *stored = after;
            self.write(&stored).await;
            self.tell(&stored).await;
        }
    }

    /// Whether `user` is another account of the profile.
    fn is_own(&self, user: &UserId) -> bool {
        match &self.parts.own_users {
            Some(own) => own.read().iter().any(|own| own == user),
            None => self.parts.ids.own().contains(&self.parts.ids.user(user)),
        }
    }

    /// The core's form of a list. A reason's number is the place of the first
    /// entry that gives it.
    fn entries(&self, list: &[Stored]) -> Vec<Deletion> {
        let ids = &self.parts.ids;
        let of = |stored: &Stored| Deletion {
            room: self.parts.keys.room(&stored.room).0,
            event: ids.event(&stored.room, &stored.event).id,
            deletion: ids.event(&stored.room, &stored.deletion).id,
            at: stored.at,
            person: ids.user(&stored.by),
            reason: stored.reason.as_ref().and_then(|reason| {
                let same = |held: &Stored| held.reason.as_ref() == Some(reason);
                list.iter().position(same).map(|at| at as u64)
            }),
            run: ids.event(&stored.room, &stored.run).id,
            seen: stored.seen,
        };
        list.iter().map(of).collect()
    }

    /// The core's list with what `held` has beside each entry.
    fn records(&self, list: &[Deletion], held: &[Stored]) -> Vec<Stored> {
        let known = self.entries(held);
        let of = |entry: &Deletion| {
            let same = |other: &Deletion| other.room == entry.room && other.event == entry.event;
            let stored = held.get(known.iter().position(same)?)?;
            let run = known
                .iter()
                .zip(held)
                .find_map(|(other, held)| (other.run == entry.run).then(|| held.run.clone()))?;
            Some(Stored {
                run,
                at: entry.at,
                seen: entry.seen,
                ..stored.clone()
            })
        };
        list.iter().filter_map(of).collect()
    }

    /// Writes the list. One the store does not take is lost with the session.
    async fn write(&self, list: &[Stored]) {
        let sealed = serde_json::to_vec(list)
            .ok()
            .and_then(|json| seal(self.parts.key.as_bytes(), Purpose::OwnDeleted, &json).ok());
        let failure = match sealed {
            Some(bytes) => {
                let store = self.parts.client.state_store();
                let written = store.set_custom_value(LIST_KEY, bytes).await;
                written.err().map(|error| Fault::of(&error).why)
            }
            None => Some("not_sealed"),
        };
        if let Some(why) = failure {
            tracing::warn!(name: log_events::ACCOUNT_OWN_DELETED_UNWRITTEN, why);
        }
    }

    /// Tells the UI the list. An entry of a room the client's store does not
    /// know is left out.
    async fn tell(&self, stored: &[Stored]) {
        let parts = &*self.parts;
        let mut list = Vec::with_capacity(stored.len());
        for (entry, deletion) in stored.iter().zip(self.entries(stored)) {
            let Some(room) = parts.client.get_room(&entry.room) else {
                continue;
            };
            let mut by = person_in(&room, &parts.keys, &entry.by).await;
            if let Some(name) = &entry.name {
                by.name.clone_from(name);
                by.id = Some(entry.by.to_string());
            } else if by.id.is_some() {
                by.name = shown_name(&by.name).unwrap_or(by.name);
            }
            list.push(DeletedByOther {
                deletion,
                event: parts.ids.event(&entry.room, &entry.event),
                run: parts.ids.event(&entry.room, &entry.run),
                by,
                reason: entry.reason.as_deref().map(|r| shown(r, Words::Reason)),
            });
        }
        let _sent = parts.events.send(AccountEvent::DeletedByOthers(list));
    }
}

impl DeletedByOther {
    /// Its room.
    #[must_use]
    pub const fn room(&self) -> RoomKey {
        RoomKey(self.deletion.room)
    }
}

/// The copy this computer has of `event` of `room`, once the event cache has
/// taken in what deleted it: the cache takes in a sync beside the handlers,
/// and what the copy names as its deletion is the first one only then.
async fn copy_of(
    room: &Room,
    own: &UserId,
    event: &EventId,
    deletion: &EventId,
    until: Instant,
) -> Option<Copy> {
    let client = room.client();
    let (cache, _keep) = client.event_cache()?.room(room.room_id()).await.ok()?;
    settled(&cache, deletion, until).await;
    let held = cache.find_event(event).await.ok().flatten()?;
    Copy::of(&held, own)
}

/// The sealed list of the account's store, empty where it has none or it
/// can't be read.
async fn read(parts: &Parts) -> Vec<Stored> {
    let unreadable = |reason| {
        tracing::warn!(name: log_events::ACCOUNT_OWN_DELETED_UNREADABLE, reason);
        Vec::new()
    };
    match parts.client.state_store().get_custom_value(LIST_KEY).await {
        Ok(None) => Vec::new(),
        Ok(Some(bytes)) => open(parts.key.as_bytes(), Purpose::OwnDeleted, &bytes)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_else(|| unreadable("not_opened")),
        Err(_) => unreadable("not_read"),
    }
}
