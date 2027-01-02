// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deleting many messages, and finding those a command describes
//! ([D467, D468](../../../../docs/architecture.md#decision-records)).
//!
//! This is the only place that deletes several messages. Whoever asks (the
//! `/delete` command, messages ticked in a timeline) hands over a
//! [`Batch`]: a list that does not change any more. For each message the
//! core's `kyubi_core::sweep::delete_step` answers right before its request
//! from the room's power levels then (DL-7), and one request goes at a
//! time, steered as the acts on people are (`super::steer`).
//!
//! [`run_search`] reads rooms from their newest event back and shows every
//! event to the core's `Sweep`, which says what counts and when to stop
//! (DL-3 to DL-6); `listed` then makes the list (DL-10). It reads what the
//! homeserver has, not what a timeline shows, since a message that was
//! hidden here still stands there.
//!
//! No event ID leaves this module: the UI holds a [`Found`], which shows
//! none.

use std::collections::HashMap;

use kyubi_core::command::matches_pattern;
use kyubi_core::sweep::{
    self, DeleteRefusal, DeleteStep, Fact, Look, Range, Sort, Sweep, delete_step, listed,
};
use kyubi_core::wrong_account;
use matrix_sdk::ruma::api::Direction;
use matrix_sdk::ruma::api::client::filter::RoomEventFilter;
use matrix_sdk::ruma::api::client::message::get_message_events;
use matrix_sdk::ruma::api::client::redact::redact_event;
use matrix_sdk::ruma::api::client::relations::get_relating_events_with_rel_type;
use matrix_sdk::ruma::events::relation::RelationType;
use matrix_sdk::ruma::events::{AnyMessageLikeEvent, AnyTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedUserId, TransactionId};
use matrix_sdk::{Client, Room};
use serde::Deserialize;
use tokio::sync::mpsc;

use super::edits::RedactRights;
use super::held::drop_edits;
use super::moderation::{Failure, Sent, Tries, once, patiently, room_of, unread};
use super::read_only::ReadOnly;
use super::room_settings::LookupFor;
use super::rows::{Keys, RoomKey, RowKey, UserKey};
use super::steer::Stop;
use crate::key_pool::read_type;
use crate::log_events;
use crate::reason::Reason;

/// Whose messages are looked for.
#[derive(Clone, PartialEq, Eq)]
pub enum Who {
    /// One person's.
    User(UserKey),
    /// Those of everybody whose user ID the pattern matches.
    Pattern(String),
}

impl std::fmt::Debug for Who {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::User(_) => "User",
            Self::Pattern(_) => "Pattern",
        })
    }
}

/// Which messages are looked for.
#[derive(Clone, PartialEq, Eq)]
pub struct Search {
    /// The rooms, read one after the other.
    pub rooms: Vec<RoomKey>,
    /// Whose.
    pub who: Vec<Who>,
    /// How far back, in each room.
    pub range: Range,
    /// The types of the events wanted; empty for messages.
    pub types: Vec<String>,
}

impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("rooms", &self.rooms.len())
            .field("who", &self.who.len())
            .field("types", &self.types.len())
            .finish_non_exhaustive()
    }
}

/// An event the search found.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    /// The room it stands in.
    pub room: RoomKey,
    /// Who sent it.
    pub by: UserKey,
    /// When, by its sender's homeserver, in milliseconds since 1970.
    pub at_ms: u64,
    /// Whether it is an edit of a message, not one itself.
    pub edit: bool,
    /// Why the account may not delete it, as its power is now.
    pub refused: Option<DeleteRefusal>,
    own: bool,
    event: OwnedEventId,
}

impl Found {
    /// A message or an edit of somebody else's that may be deleted, by its
    /// event. The event does not come out again.
    #[must_use]
    pub const fn new(
        room: RoomKey,
        by: UserKey,
        at_ms: u64,
        edit: bool,
        event: OwnedEventId,
    ) -> Self {
        Self {
            room,
            by,
            at_ms,
            edit,
            refused: None,
            own: false,
            event,
        }
    }
}

impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("room", &self.room)
            .field("by", &self.by)
            .field("edit", &self.edit)
            .finish_non_exhaustive()
    }
}

/// Somebody whose messages were found.
#[derive(Clone, PartialEq, Eq)]
pub struct Sender {
    /// Their key.
    pub user: UserKey,
    /// Their display name in the room, if they set one and are known there.
    pub name: Option<String>,
    /// Their user ID. Text to draw only (D92).
    pub id: String,
}

impl std::fmt::Debug for Sender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sender")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// What a search tells while it goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// It read another page.
    Read {
        /// How many events it has read, in all rooms.
        events: usize,
        /// How many messages it has found.
        messages: usize,
        /// The time of the last event it read.
        back_to_ms: u64,
    },
    /// It is over, by itself or because it was stopped.
    Over(Outcome),
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// What is deleted, in the order it goes: messages before their edits.
    pub found: Vec<Found>,
    /// Who sent them, each once.
    pub senders: Vec<Sender>,
    /// The rooms that could not be read, or not to the end, and why. What
    /// was found there until then is in the list.
    pub missed: Vec<(RoomKey, Failure)>,
}

/// A message to delete.
#[derive(Clone, PartialEq, Eq)]
pub enum Which {
    /// One the search found.
    Found(Found),
    /// A row of a room's own timeline, or of a thread's. One of an event
    /// panel's or of the pinned list is not known here, and counts as gone.
    Row {
        /// The room.
        room: RoomKey,
        /// The row.
        row: RowKey,
        /// Who sent it.
        by: UserKey,
        /// Whether the account sent it.
        own: bool,
        /// Whether the user was told that another account's keys decrypted
        /// it, where they did (KS-24).
        pooled: bool,
    },
}

impl std::fmt::Debug for Which {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Found(found) => found.fmt(f),
            Self::Row { room, row, .. } => f
                .debug_struct("Row")
                .field("room", room)
                .field("row", row)
                .finish_non_exhaustive(),
        }
    }
}

impl Which {
    /// The room it stands in.
    #[must_use]
    pub const fn room(&self) -> RoomKey {
        match self {
            Self::Found(found) => found.room,
            Self::Row { room, .. } => *room,
        }
    }

    const fn own(&self) -> bool {
        match self {
            Self::Found(found) => found.own,
            Self::Row { own, .. } => *own,
        }
    }

    /// The sender of the edits to look up. Whatever the row says: it may
    /// have been edited since, and one the account cannot read says nothing.
    /// A search has found the edits itself.
    const fn edits_of(&self) -> Option<UserKey> {
        match self {
            Self::Row { by, .. } => Some(*by),
            Self::Found(_) => None,
        }
    }

    /// Whether it is a row that the user agreed to delete without having
    /// been told of another account's keys.
    pub(super) const fn is_untold(&self) -> bool {
        matches!(self, Self::Row { pooled: false, .. })
    }

    /// Moves a row of `at` to the one that now stands for its message, where
    /// `to` knows one.
    pub fn carry(&mut self, at: RoomKey, to: impl Fn(RowKey) -> Option<RowKey>) {
        if let Self::Row { room, row, .. } = self
            && *room == at
            && let Some(to) = to(*row)
        {
            *row = to;
        }
    }

    /// Whether it stands in the room's timeline or in a thread's.
    fn target(&self, keys: &Keys) -> LookupFor {
        match self {
            Self::Found(_) => LookupFor::Room,
            Self::Row { room, row, .. } => keys.lookup_of(*room, *row),
        }
    }

    pub(super) fn event(&self, keys: &Keys) -> Option<OwnedEventId> {
        match self {
            Self::Found(found) => Some(found.event.clone()),
            Self::Row { room, row, .. } => keys
                .event_of(*room, *row)
                .or_else(|| keys.threaded_event(*room, *row))
                .or_else(|| keys.earlier_event(*room, *row)),
        }
    }
}

/// The messages to delete. The list is fixed once the user agreed to it.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    /// What is deleted, in this order.
    pub list: Vec<Which>,
    /// The reason that goes with each, which everyone in the room can read.
    pub reason: Option<Reason>,
    /// How many places the list had when the user agreed to it; none where
    /// nobody was asked.
    pub agreed: Option<usize>,
    /// Whether a command came with `--yes`.
    pub yes: bool,
    /// The places of rows that another account's keys decrypted since the
    /// user was asked: each asks again. The account fills it in.
    pub unasked: Vec<usize>,
}

impl std::fmt::Debug for Batch {
    /// Without the reason.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Batch")
            .field("list", &self.list.len())
            .field("agreed", &self.agreed)
            .field("yes", &self.yes)
            .finish_non_exhaustive()
    }
}

/// What came of one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It is deleted.
    Done,
    /// It is deleted, but not all of its edits are.
    EditsLeft(Failure),
    /// Nothing was sent: the user has not agreed to this one.
    Asks,
    /// Nothing was sent, for this reason.
    Refused(DeleteRefusal),
    /// Not done, or not known to be done.
    Failed(Failure),
}

impl Answer {
    /// The answer as a written-out word, for the log outline and snapshots.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::EditsLeft(_) => "edits_left",
            Self::Asks => "asks",
            Self::Refused(refusal) => refusal_name(refusal),
            Self::Failed(failure) => failure.name(),
        }
    }
}

/// A refusal of the core as a written-out word.
#[must_use]
pub const fn refusal_name(refusal: DeleteRefusal) -> &'static str {
    match refusal {
        DeleteRefusal::Gone => "gone",
        DeleteRefusal::NotAllowed => "not_allowed",
    }
}

/// How many events one page asks for: what homeservers give at most.
pub(super) const PAGE: u32 = 100;

/// An event as the homeserver gives it, as far as the search reads it.
#[derive(Deserialize)]
struct Seen {
    #[serde(rename = "type")]
    kind: String,
    sender: OwnedUserId,
    event_id: OwnedEventId,
    #[serde(default)]
    origin_server_ts: u64,
    /// There for a setting of the room, whatever it holds.
    #[serde(default, deserialize_with = "is_there")]
    state_key: bool,
    #[serde(default)]
    content: SeenContent,
    #[serde(default)]
    unsigned: SeenUnsigned,
}

#[derive(Default, Deserialize)]
struct SeenContent {
    /// Its sender writes this, so nothing in it may keep the event from
    /// being read: a field of the wrong shape is one that is not there.
    #[serde(default, rename = "m.relates_to", deserialize_with = "or_none")]
    relates_to: Option<SeenRelation>,
}

#[derive(Default, Deserialize)]
struct SeenRelation {
    #[serde(default, deserialize_with = "or_none")]
    rel_type: Option<String>,
    #[serde(default, deserialize_with = "or_none")]
    event_id: Option<OwnedEventId>,
}

#[derive(Default, Deserialize)]
struct SeenUnsigned {
    #[serde(default, deserialize_with = "is_there")]
    redacted_because: bool,
}

/// Whether a field is there at all, `null` too.
pub(super) fn is_there<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(from).map(|_| true)
}

/// A field's value, or `None` where it has another shape.
pub(super) fn or_none<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    from: D,
) -> Result<Option<T>, D::Error> {
    serde_json::Value::deserialize(from).map(|value| serde_json::from_value(value).ok())
}

/// The time of an event that `Seen` could not read; it is nobody's then.
#[derive(Deserialize)]
struct SeenTime {
    #[serde(default)]
    origin_server_ts: u64,
}

impl Seen {
    fn relation(&self) -> Option<&str> {
        self.content.relates_to.as_ref()?.rel_type.as_deref()
    }

    /// The message this is an edit of.
    fn edits(&self) -> Option<&EventId> {
        self.content
            .relates_to
            .as_ref()
            .filter(|relates| relates.rel_type.as_deref() == Some("m.replace"))?
            .event_id
            .as_deref()
    }

    /// Whether only its inner type tells what it is. An encrypted event
    /// keeps its relation in the open: a vote and a step of a verification
    /// refer to what they are about, and a message does not have to, but may.
    fn aside(&self) -> bool {
        self.kind == "m.room.encrypted"
            && matches!(self.relation(), Some("m.reference" | "m.annotation"))
    }

    /// What it is to somebody who reads the room. `inner` is the type of an
    /// encrypted one that was decrypted; one that could not be stands in the
    /// timeline as a message that cannot be read.
    fn sort(&self, inner: Option<&str>) -> Sort {
        let message = matches!(
            inner.unwrap_or(&self.kind),
            "m.room.message"
                | "m.sticker"
                | "m.room.encrypted"
                | "m.poll.start"
                | "org.matrix.msc3381.poll.start"
        );
        match (message, self.edits()) {
            (true, Some(_)) => Sort::Edit,
            (true, None) => Sort::Message,
            (false, _) => Sort::Other,
        }
    }
}

/// Whether an event of type `kind` is one of the type `wanted`: a poll is
/// one by the name it had before the spec took it, which clients still send.
fn is_type(kind: &str, wanted: &str) -> bool {
    kind == wanted || (wanted == "m.poll.start" && kind == "org.matrix.msc3381.poll.start")
}

/// A search on its way.
struct Reading<'a> {
    client: &'a Client,
    keys: &'a Keys,
    search: &'a Search,
    stop: Stop,
    told: &'a mpsc::UnboundedSender<Told>,
    /// The numbers the core tells events by, over all rooms.
    numbers: HashMap<OwnedEventId, u64>,
    looks: Vec<sweep::Found>,
    found: Vec<Found>,
    events: usize,
    messages: usize,
}

impl Reading<'_> {
    fn number(&mut self, event: &EventId) -> u64 {
        let next = self.numbers.len() as u64;
        *self.numbers.entry(event.to_owned()).or_insert(next)
    }

    fn named(&self, sender: &OwnedUserId) -> bool {
        self.search.who.iter().any(|who| match who {
            Who::User(user) => self.keys.user_id(*user).as_ref() == Some(sender),
            Who::Pattern(pattern) => {
                matches_pattern(pattern.as_bytes(), sender.as_str().as_bytes())
            }
        })
    }

    /// The people named, where each is named by a whole ID: the homeserver
    /// then leaves out everybody else's events.
    fn only(&self) -> Option<Vec<OwnedUserId>> {
        let whole = self.search.who.iter().map(|who| match who {
            Who::User(user) => self.keys.user_id(*user),
            Who::Pattern(_) => None,
        });
        whole.collect()
    }

    /// Reads one room back until the core has enough.
    async fn room(&mut self, key: RoomKey, gate: &ReadOnly) -> Result<(), Failure> {
        gate.check_room(wrong_account::Act::Message, key).await?;
        let room = room_of(self.client, self.keys, key)?;
        let rights = RedactRights::read(&room).await;
        let mut sweep = Sweep::begin(self.search.range);
        let mut from = None;
        while !sweep.over() {
            let mut request = get_message_events::v3::Request::new(
                room.room_id().to_owned(),
                Direction::Backward,
            );
            request.from = from.take();
            request.limit = PAGE.into();
            let mut filter = RoomEventFilter::default();
            filter.senders = self.only();
            request.filter = filter;
            let page = patiently(&mut self.stop, || {
                let request = self
                    .client
                    .send(request.clone())
                    .with_request_config(once());
                async move { request.await.map_err(Into::into) }
            })
            .await
            .map_err(unread)?;
            let mut back_to_ms = None;
            for raw in &page.chunk {
                self.events += 1;
                let Ok(seen) = raw.deserialize_as_unchecked::<Seen>() else {
                    // Shown to the core all the same, as nobody's.
                    let at = raw.deserialize_as_unchecked::<SeenTime>();
                    let at_ms = at.map_or(u64::MAX, |at| at.origin_server_ts);
                    sweep.look(Fact {
                        named: false,
                        state: false,
                        deleted: false,
                        sort: Sort::Other,
                        typed: None,
                        at_ms,
                    });
                    continue;
                };
                back_to_ms = Some(seen.origin_server_ts);
                let look = self.look(&room, raw, &seen, &mut sweep).await;
                if look != Look::Skip {
                    self.keep(key, seen, look, rights);
                }
            }
            if let Some(back_to_ms) = back_to_ms {
                let _gone = self.told.send(Told::Read {
                    events: self.events,
                    messages: self.messages,
                    back_to_ms,
                });
            }
            from = page.end;
            if from.is_none() {
                break;
            }
        }
        Ok(())
    }

    /// Shows the core one event.
    async fn look(
        &self,
        room: &Room,
        raw: &Raw<AnyTimelineEvent>,
        seen: &Seen,
        sweep: &mut Sweep,
    ) -> Look {
        let named = self.named(&seen.sender);
        let types = &self.search.types;
        let sealed = seen.kind == "m.room.encrypted";
        let inner = if named && sealed && (!types.is_empty() || seen.aside()) {
            read_type(room, raw.cast_ref_unchecked()).await
        } else {
            None
        };
        let is = |kind: &str| types.iter().any(|wanted| is_type(kind, wanted));
        let typed = (!types.is_empty()).then(|| is(&seen.kind) || inner.as_deref().is_some_and(is));
        sweep.look(Fact {
            named,
            state: seen.state_key,
            deleted: seen.unsigned.redacted_because,
            sort: seen.sort(inner.as_deref()),
            typed,
            at_ms: seen.origin_server_ts,
        })
    }

    fn keep(&mut self, room: RoomKey, seen: Seen, look: Look, rights: RedactRights) {
        let key = self.number(&seen.event_id);
        let of = seen.edits().map(ToOwned::to_owned);
        let of = of.map(|of| self.number(&of));
        self.looks.push(sweep::Found { key, of, look });
        self.messages += usize::from(look == Look::Take);
        let own = self.client.user_id() == Some(&seen.sender);
        let step = delete_step(0, own, true, rights.own, rights.others, None, false);
        self.found.push(Found {
            room,
            by: self.keys.user(&seen.sender),
            at_ms: seen.origin_server_ts,
            edit: look != Look::Take,
            refused: match step {
                DeleteStep::Refuse(refusal) => Some(refusal),
                DeleteStep::Ask | DeleteStep::Do(_) => None,
            },
            own,
            event: seen.event_id,
        });
    }

    /// Who sent what is on the list.
    async fn senders(&self, found: &[Found]) -> Vec<Sender> {
        let mut senders: Vec<Sender> = Vec::new();
        let mut met = std::collections::HashSet::new();
        for one in found {
            if !met.insert(one.by.0) {
                continue;
            }
            let Some(id) = self.keys.user_id(one.by) else {
                continue;
            };
            let member = match room_of(self.client, self.keys, one.room) {
                Ok(room) => room.get_member_no_sync(&id).await.ok().flatten(),
                Err(_) => None,
            };
            senders.push(Sender {
                user: one.by,
                name: member.and_then(|member| member.display_name().map(ToOwned::to_owned)),
                id: id.to_string(),
            });
        }
        senders
    }
}

/// Finds the messages of `search`, one room after the other. Every request
/// only reads (inventory row 68). Stopping it ends the reading, and what was
/// found until then is the answer.
pub async fn run_search(
    client: &Client,
    keys: &Keys,
    gate: &ReadOnly,
    search: &Search,
    stop: Stop,
    told: &mpsc::UnboundedSender<Told>,
) {
    let mut reading = Reading {
        client,
        keys,
        search,
        stop,
        told,
        numbers: HashMap::new(),
        looks: Vec::new(),
        found: Vec::new(),
        events: 0,
        messages: 0,
    };
    let mut missed = Vec::new();
    for room in &search.rooms {
        match reading.room(*room, gate).await {
            Ok(()) => {}
            Err(Failure::Stopped) => break,
            Err(failure) => missed.push((*room, failure)),
        }
    }
    let found: Vec<Found> = listed(&reading.looks)
        .into_iter()
        .filter_map(|at| reading.found.get(at).cloned())
        .collect();
    tracing::info!(
        name: log_events::ACCOUNT_MESSAGES_SEARCHED,
        rooms = search.rooms.len(),
        read = reading.events,
        found = found.len(),
        missed = missed.len()
    );
    let senders = reading.senders(&found).await;
    let _gone = told.send(Told::Over(Outcome {
        found,
        senders,
        missed,
    }));
}

/// A run that deletes.
struct Run<'a> {
    client: &'a Client,
    keys: &'a Keys,
    gate: &'a ReadOnly,
    batch: &'a Batch,
    stop: Stop,
}

impl Run<'_> {
    /// Deletes one message, `event`, and its edits where it takes them
    /// along.
    async fn one(&mut self, at: usize, which: &Which, event: Option<OwnedEventId>) -> Answer {
        let place = (which.room(), which.target(self.keys));
        let own = which.own();
        let event = match self.delete(at, place, own, event).await {
            Ok(event) => event,
            Err(answer) => return answer,
        };
        let Some(by) = which.edits_of() else {
            return Answer::Done;
        };
        let edits = match self.edits(place.0, &event, by).await {
            Ok(edits) => edits,
            Err(failure) => return Answer::EditsLeft(failure),
        };
        let mut left = None;
        for edit in edits {
            let deleted = self.delete(at, place, own, Some(edit)).await;
            match deleted {
                Ok(_) => {}
                Err(Answer::Failed(Failure::Stopped)) => {
                    return Answer::EditsLeft(Failure::Stopped);
                }
                Err(Answer::Failed(failure)) => left = left.or(Some(failure)),
                Err(_refused) => left = left.or(Some(Failure::NotAllowed)),
            }
        }
        left.map_or(Answer::Done, Answer::EditsLeft)
    }

    /// Judges `event` and deletes it, for place `at` of the list; none is a
    /// message that is not there. After a pause it is judged again.
    async fn delete(
        &mut self,
        at: usize,
        (room, target): (RoomKey, LookupFor),
        own: bool,
        event: Option<OwnedEventId>,
    ) -> Result<OwnedEventId, Answer> {
        let mut tries = Tries::new(&self.stop, vec![at]);
        // The same for every try: the homeserver then takes a second one
        // for the first.
        let id = TransactionId::new();
        loop {
            let _kept = self.stop.keep().await.map_err(Answer::Failed)?;
            let judged = async {
                self.gate
                    .check_in(wrong_account::Act::Message, room, target)
                    .await?;
                let room = room_of(self.client, self.keys, room)?;
                let rights = RedactRights::read(&room).await;
                let step = delete_step(
                    at,
                    own,
                    event.is_some(),
                    rights.own,
                    rights.others,
                    self.batch.agreed,
                    self.batch.yes,
                );
                Ok::<_, Failure>((step, room))
            }
            .await;
            let (permit, room) = match judged.map_err(Answer::Failed)? {
                (DeleteStep::Refuse(refusal), _) => return Err(Answer::Refused(refusal)),
                (DeleteStep::Ask, _) => return Err(Answer::Asks),
                (DeleteStep::Do(permit), room) => (permit, room),
            };
            let Some(event) = &event else {
                return Err(Answer::Refused(DeleteRefusal::Gone));
            };
            if permit.at() != at {
                return Err(Answer::Asks);
            }
            // An edit that still waits here would bring the text back.
            if own && let Err(_queue) = drop_edits(&room, event).await {
                return Err(Answer::Failed(Failure::Unreadable));
            }
            let sent = self.redact(&room, event, &id, &mut tries).await;
            if let Sent::Got(()) = sent.map_err(Answer::Failed)? {
                return Ok(event.clone());
            }
        }
    }

    /// Sends one deletion (inventory row 69).
    async fn redact(
        &self,
        room: &Room,
        event: &EventId,
        id: &TransactionId,
        tries: &mut Tries,
    ) -> Result<Sent<()>, Failure> {
        let mut request = redact_event::v3::Request::new(
            room.room_id().to_owned(),
            event.to_owned(),
            id.to_owned(),
        );
        request.reason = Reason::field(self.batch.reason.as_ref());
        let request = self.client.send(request).with_request_config(once());
        tries
            .act(async move { request.await.map(|_event| ()).map_err(Into::into) })
            .await
    }

    /// The edits of a message that is deleted: they keep its text. Anybody
    /// can send an event that says it edits this one, so only those of `by`,
    /// its sender, whom the core judged, count (inventory row 69).
    async fn edits(
        &mut self,
        room: RoomKey,
        event: &EventId,
        by: UserKey,
    ) -> Result<Vec<OwnedEventId>, Failure> {
        let room = room_of(self.client, self.keys, room)?;
        let by = self.keys.user_id(by);
        let mut from = None;
        let mut edits = Vec::new();
        loop {
            let mut request = get_relating_events_with_rel_type::v1::Request::new(
                room.room_id().to_owned(),
                event.to_owned(),
                RelationType::Replacement,
            );
            request.from = from.take();
            request.limit = Some(PAGE.into());
            let page = patiently(&mut self.stop, || {
                let request = self
                    .client
                    .send(request.clone())
                    .with_request_config(once());
                async move { request.await.map_err(Into::into) }
            })
            .await
            .map_err(unread)?;
            let left = page
                .chunk
                .iter()
                .filter_map(|raw| edit_left(raw, by.as_ref()));
            edits.extend(left);
            from = page.next_batch;
            if from.is_none() {
                return Ok(edits);
            }
        }
    }
}

/// The ID of an edit of `by`'s that is not deleted yet.
fn edit_left(raw: &Raw<AnyMessageLikeEvent>, by: Option<&OwnedUserId>) -> Option<OwnedEventId> {
    let seen = raw.deserialize_as_unchecked::<Seen>().ok()?;
    let theirs = by == Some(&seen.sender) && !seen.state_key;
    (theirs && !seen.unsigned.redacted_because).then_some(seen.event_id)
}

/// Deletes the messages of `batch`, one request at a time, and answers for
/// each by its place in the list.
pub async fn run_batch(
    client: &Client,
    keys: &Keys,
    gate: &ReadOnly,
    batch: &Batch,
    stop: Stop,
    answers: &mpsc::UnboundedSender<(usize, Answer)>,
) {
    // A row's key is its message's only until the timeline is built again,
    // which may happen while the others go.
    let events: Vec<_> = batch.list.iter().map(|which| which.event(keys)).collect();
    let mut run = Run {
        client,
        keys,
        gate,
        batch,
        stop,
    };
    let (mut done, mut failed) = (0_usize, 0_usize);
    for (at, (which, event)) in batch.list.iter().zip(events).enumerate() {
        let answer = if run.stop.asked() {
            Answer::Failed(Failure::Stopped)
        } else if batch.unasked.contains(&at) {
            Answer::Asks
        } else {
            run.one(at, which, event).await
        };
        match answer {
            Answer::Done => done += 1,
            Answer::EditsLeft(_) => failed += 1,
            Answer::Failed(failure) if failure != Failure::Stopped => failed += 1,
            Answer::Failed(_) | Answer::Asks | Answer::Refused(_) => {}
        }
        let _gone = answers.send((at, answer));
    }
    log_events::ended!(
        failed == 0, info | warn,
        name: log_events::ACCOUNT_MESSAGES_DELETED,
        asked = batch.list.len(),
        done = done,
        failed = failed
    );
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{event_id, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk::test_utils::wiremock::matchers::path_regex;
    use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
    use matrix_sdk_test::JoinedRoomBuilder;
    use serde_json::json;

    use super::super::steer::stopper;
    use super::*;
    use crate::storage::AcctId;

    fn seen(event: &serde_json::Value) -> Seen {
        let mut whole = json!({
            "sender": "@a:example.org", "event_id": "$e:example.org", "origin_server_ts": 5,
        });
        let (Some(whole_map), Some(more)) = (whole.as_object_mut(), event.as_object()) else {
            panic!("both are objects");
        };
        whole_map.extend(more.clone());
        serde_json::from_value(whole).expect("an event")
    }

    /// What a reader takes for a message, as the raw event tells it.
    #[test]
    fn an_event_is_sorted_by_its_type_and_relation() {
        let related = |kind: &str, rel: &str| {
            let relates = json!({ "rel_type": rel, "event_id": "$m:example.org" });
            seen(&json!({ "type": kind, "content": { "m.relates_to": relates } }))
        };
        let plain = |kind: &str| seen(&json!({ "type": kind })).sort(None);
        assert_eq!(plain("m.room.message"), Sort::Message);
        assert_eq!(plain("m.room.redaction"), Sort::Other);
        let sort = |kind: &str, rel: &str| related(kind, rel).sort(None);
        assert_eq!(sort("m.room.message", "m.thread"), Sort::Message);
        assert_eq!(sort("m.room.message", "m.replace"), Sort::Edit);
        assert_eq!(sort("m.room.encrypted", "m.replace"), Sort::Edit);
        assert_eq!(sort("m.room.encrypted", "m.thread"), Sort::Message);
        assert_eq!(sort("m.reaction", "m.annotation"), Sort::Other);

        // Whoever sends an encrypted message can write any relation on it.
        let sealed = related("m.room.encrypted", "m.reference");
        assert!(sealed.aside() && !related("m.room.encrypted", "m.thread").aside());
        assert_eq!(sealed.sort(Some("m.poll.response")), Sort::Other);
        assert_eq!(sealed.sort(Some("m.room.message")), Sort::Message);
        assert_eq!(sealed.sort(None), Sort::Message);
    }

    /// A relation of another shape hides no message.
    #[test]
    fn an_odd_relation_hides_no_message() {
        for odd in [
            json!({ "event_id": 5 }),
            json!({ "rel_type": "m.replace", "event_id": "no dollar" }),
            json!({ "rel_type": ["m.replace"] }),
            json!("m.replace"),
            json!(null),
        ] {
            let content = json!({ "m.relates_to": odd });
            let seen = seen(&json!({ "type": "m.room.message", "content": content }));
            assert_eq!(seen.sort(None), Sort::Message);
        }
    }

    /// An empty state key is one, and a deleted event says so.
    #[test]
    fn a_setting_and_a_deleted_event_are_told() {
        let topic = seen(&json!({ "type": "m.room.topic", "state_key": "" }));
        assert!(topic.state_key);
        let gone = seen(&json!({
            "type": "m.room.message", "content": {}, "unsigned": { "redacted_because": {} },
        }));
        assert!(gone.unsigned.redacted_because && !gone.state_key);
    }

    /// A row that was edited takes its sender's edits along, but neither one
    /// that is deleted already nor what somebody else sent as an edit of it,
    /// and a row whose event is not known is gone.
    #[tokio::test]
    async fn a_row_takes_its_edits_along() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = room_id!("!room:example.org");
        let state = |kind: &str, content: serde_json::Value| {
            Raw::new(&json!({
                "type": kind, "state_key": "", "content": content, "origin_server_ts": 1,
                "sender": "@ada:example.org", "event_id": format!("${kind}"),
            }))
            .expect("an event")
            .cast_unchecked()
        };
        let created = json!({ "creator": "@ada:example.org", "room_version": "10" });
        let levels = json!({ "users_default": 50, "users": { "@ada:example.org": 100 } });
        let joined = JoinedRoomBuilder::new(room)
            .add_state_event(state("m.room.create", created))
            .add_state_event(state("m.room.power_levels", levels));
        server.sync_room(&client, joined).await;
        let edit = |id: &str, by: &str, gone: bool| {
            let unsigned = if gone {
                json!({ "redacted_because": {} })
            } else {
                json!({})
            };
            json!({
                "type": "m.room.message", "event_id": id, "sender": by,
                "origin_server_ts": 5, "content": {}, "unsigned": unsigned,
            })
        };
        let (ben, eve) = (user_id!("@b:example.org"), "@eve:example.org");
        let edits = json!({ "chunk": [
            edit("$eves", eve, false),
            edit("$new", ben.as_str(), false),
            edit("$old", ben.as_str(), true),
        ] });
        for (event, edits) in [("first", edits), ("second", json!({ "chunk": [] }))] {
            Mock::given(path_regex(format!("/relations/[^/]*{event}/m.replace$")))
                .respond_with(ResponseTemplate::new(200).set_body_json(edits))
                .mount(server.server())
                .await;
        }
        let keys = Keys::default();
        // The timeline is built again as the first is deleted.
        let (again, at) = (keys.clone(), keys.room(room));
        Mock::given(path_regex("/redact/"))
            .respond_with(move |_: &Request| {
                again.carry(at, event_id!("$second"), RowKey(9));
                ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$r" }))
            })
            .mount(server.server())
            .await;
        let gate = ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None);
        keys.carry(keys.room(room), event_id!("$first"), RowKey(1));
        // The third is the row that stood for it when the user agreed.
        keys.carry(keys.room(room), event_id!("$second"), RowKey(3));
        keys.carry(keys.room(room), event_id!("$second"), RowKey(8));
        keys.carry(keys.room(room), event_id!("$third"), RowKey(4));
        let row = |row| Which::Row {
            room: keys.room(room),
            row,
            by: keys.user(ben),
            own: false,
            pooled: false,
        };
        let batch = Batch {
            list: vec![
                row(RowKey(1)),
                row(RowKey(2)),
                row(RowKey(3)),
                row(RowKey(4)),
            ],
            reason: None,
            agreed: Some(4),
            yes: false,
            unasked: vec![3],
        };
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        run_batch(&client, &keys, &gate, &batch, stop, &answers).await;
        assert_eq!(heard.recv().await, Some((0, Answer::Done)));
        let gone = Answer::Refused(DeleteRefusal::Gone);
        assert_eq!(heard.recv().await, Some((1, gone)));
        assert_eq!(heard.recv().await, Some((2, Answer::Done)));
        assert_eq!(heard.recv().await, Some((3, Answer::Asks)));
        let requests = server.received_requests().await.expect("they are kept");
        let deleted: Vec<String> = requests
            .iter()
            .filter_map(|request| {
                let (_, event) = request.url.path().split_once("/redact/")?;
                Some(event.split('/').next()?.replace("%24", "$"))
            })
            .collect();
        assert_eq!(deleted, ["$first", "$new", "$second"]);
    }
}
