// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads the encrypted state of rooms: names, topics and all else that
//! MSC4362 has encrypted
//! ([D1090, D1091](../../../../docs/architecture.md#decision-records);
//! [verification.md §185](../../../../docs/verification.md#185-encrypted-room-state)).
//!
//! A room that says it has encrypted state is *followed*. Its encrypted
//! events are kept as they came in the account's SDK state store, are
//! decrypted as messages are, and what is inside takes its place in the
//! store and in the SDK's `RoomInfo`, where every reader of a room's state
//! finds it. What is taken from inside an event, what a room shows, whether
//! encrypted state is on and when the homeserver is asked are the core's
//! (`reading`, `shown`, `turned_on`, `wait_to_ask`).
//!
//! The SDK's room list never asks for these events, so Kyubi does, with a
//! sliding sync of its own (egress inventory row 1), as for image packs: it
//! names the followed rooms, carries no extension and says "offline".
//! Changes that come with a sync are in the SDK's store already.
//!
//! What a room is called is a stranger's text. Nothing of it, and no
//! identifier, goes into a log.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::stream::{self, BoxStream};
use kyubi_core::encrypted_state::{
    Plain, Reading, Sealed, Sending, Shown, reading, sending, shown, turned_on, wait_to_ask,
};
use kyubi_core::timing::delay_in;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::{
    RawAnySyncOrStrippedState, TimelineEvent, VerificationLevel, VerificationState,
};
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::sync::{JoinedRoomUpdate, RoomUpdates, State};
use matrix_sdk::{Client, Room, StateChanges};
use matrix_sdk_base::{RawStateEventWithKeys, RoomInfoNotableUpdateReasons};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::Instant;

use super::actor::Busy;
use super::previews::locked;
use super::rows::Keys;
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::keys::random_seed;
use crate::storage::sealed::{Purpose, open, seal};

/// The type an encrypted state event has.
const ENCRYPTED: &str = "m.room.encrypted";
/// The event that says whether a room's state is encrypted.
const ENCRYPTION: &str = "m.room.encryption";
/// Its fields that say so: the proposal's own name, and the unstable one that
/// every client wrote on 2026-12-26.
const FLAGS: [&str; 2] = [
    "encrypt_state_events",
    "io.element.msc4362.encrypt_state_events",
];
const NAME: &str = "m.room.name";
const TOPIC: &str = "m.room.topic";
const AVATAR: &str = "m.room.avatar";

/// The request's connection, apart from the sync loop's: at most 16
/// characters, and a word that names no client.
const CONNECTION: &str = "encrypted-state";
/// How long the request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The longest random wait before a request, in milliseconds, so that two
/// accounts in one room don't ask in one moment.
const SPREAD_MS: u32 = 1000;
/// Where the account's store keeps what [`Kept`] holds.
const KEPT_KEY: &[u8] = b"kyubi.encrypted_state";

/// How a room with encrypted state has what it shows of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateMarks {
    /// Its name.
    pub name: Shown,
    /// Its topic.
    pub topic: Shown,
    /// Its picture.
    pub avatar: Shown,
}

/// What the account knows of its rooms with encrypted state, for whoever
/// shows a room. Shared through [`Keys`].
#[derive(Clone, Default)]
pub(super) struct SealedState {
    rooms: Arc<Mutex<HashMap<OwnedRoomId, Told>>>,
}

#[derive(Clone, PartialEq)]
struct Told {
    marks: StateMarks,
    /// The name, where the SDK's own may be an older one.
    name: Option<Arc<str>>,
}

impl SealedState {
    /// How `room` has its name, topic and picture, if its state is
    /// encrypted.
    pub(super) fn marks(&self, room: &RoomId) -> Option<StateMarks> {
        locked(&self.rooms).get(room).map(|told| told.marks)
    }

    /// The name `room` goes by, where the SDK's own doesn't count.
    fn name(&self, room: &RoomId) -> Option<Arc<str>> {
        locked(&self.rooms).get(room)?.name.clone()
    }
}

/// What `room` is called. The SDK works out a name again only with the next
/// sync of the room, and a sync can bring an older plain one, so the
/// encrypted one goes first.
pub(super) fn room_name(keys: &Keys, room: &Room) -> Option<String> {
    let sealed = keys.sealed_state().name(room.room_id());
    sealed
        .map(|name| name.to_string())
        .or_else(|| Some(room.cached_display_name()?.to_string()))
}

/// The name `room` was given, if it was: the encrypted one first, as in
/// [`room_name`].
pub(super) fn set_name(keys: &Keys, room: &Room) -> Option<String> {
    let sealed = keys.sealed_state().name(room.room_id());
    sealed.map(|name| name.to_string()).or_else(|| room.name())
}

/// What is kept of the followed rooms from one run to the next.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// By room, the encrypted events whose inside was put in the store: the
    /// event's ID by its packed key. A room stays here for good (ES-3).
    rooms: BTreeMap<OwnedRoomId, BTreeMap<String, String>>,
}

/// The fields of a state event that are read here.
#[derive(Clone, Deserialize)]
struct Head {
    #[serde(default)]
    state_key: String,
    event_id: String,
    #[serde(default)]
    origin_server_ts: u64,
    #[serde(default)]
    content: Value,
}

impl Head {
    fn of(raw: &Raw<AnySyncStateEvent>) -> Option<Self> {
        serde_json::from_str(raw.json().get()).ok()
    }

    /// Whether its content has anything to show.
    fn has_content(&self) -> bool {
        self.content.as_object().is_some_and(|all| !all.is_empty())
    }
}

/// What came of an encrypted event.
#[derive(Clone)]
struct Opened {
    event_id: String,
    sealed: Sealed,
    /// What was inside, where it counts.
    inner: Option<Raw<AnySyncStateEvent>>,
}

/// A followed room.
#[derive(Default)]
struct Followed {
    /// When its encrypted state was last asked for, in milliseconds since the
    /// account started.
    asked: Option<u64>,
    /// Whether it is to be asked for.
    due: bool,
    /// Its encrypted events, by packed key.
    opened: BTreeMap<String, Opened>,
    /// Its plain values of the same states, by packed key.
    plain: BTreeMap<String, Raw<AnySyncStateEvent>>,
    /// Whether an encrypted name was taken back since the SDK last worked out
    /// what the room is called, which it does with each sync of the room.
    name_taken_back: bool,
}

impl Followed {
    /// Whether a key would open more of it.
    fn waits_for_a_key(&self) -> bool {
        let mut all = self.opened.values();
        all.any(|opened| matches!(opened.sealed, Sealed::Locked))
    }
}

/// What the reader of an account's encrypted state needs.
pub(super) struct Parts {
    pub(super) client: Client,
    pub(super) keys: Keys,
    /// The account's store key.
    pub(super) key: Arc<StoreKey>,
    pub(super) busy: Busy,
}

/// Follows the account's rooms with encrypted state for as long as it runs.
pub(super) struct Reader {
    parts: Parts,
    kept: Kept,
    rooms: HashMap<OwnedRoomId, Followed>,
    started: Instant,
    /// When the homeserver is asked next.
    ask_at: Option<Instant>,
}

impl Reader {
    /// Reads what the account's store has, so that its rooms have their names
    /// before it syncs.
    pub(super) async fn start(parts: Parts) -> Self {
        let kept = read_kept(&parts).await;
        let mut reader = Self {
            parts,
            kept,
            rooms: HashMap::new(),
            started: Instant::now(),
            ask_at: None,
        };
        for room in reader.parts.client.joined_rooms() {
            if room.encryption_state().is_encrypted() {
                reader.look(&room).await;
            }
        }
        reader
    }

    /// Goes on until the client is gone. `updates` was subscribed to before
    /// the account syncs.
    pub(super) async fn run(mut self, mut updates: broadcast::Receiver<RoomUpdates>) {
        let mut keys = came(&self.parts.client).await;
        loop {
            let at = self.ask_at;
            tokio::select! {
                update = updates.recv() => match update {
                    Ok(update) => self.synced(&update).await,
                    // What was missed may have changed any of them.
                    Err(RecvError::Lagged(_)) => self.missed().await,
                    Err(RecvError::Closed) => return,
                },
                Some(rooms) = keys.next() => self.keys_came(rooms).await,
                () = tokio::time::sleep_until(at.unwrap_or_else(Instant::now)), if at.is_some() => {
                    self.ask_at = None;
                    self.ask().await;
                }
            }
        }
    }

    /// Follows `room` if it has encrypted state, and reads it.
    async fn look(&mut self, room: &Room) {
        let id = room.room_id();
        let before = self.kept.rooms.contains_key(id);
        let kind = StateEventType::from(ENCRYPTION);
        let event = match room.get_state_event(kind, "").await {
            Ok(Some(RawAnySyncOrStrippedState::Sync(raw))) => Head::of(&raw),
            _ => None,
        };
        if !turned_on(before, event.is_some_and(|event| says_encrypted(&event))) {
            return;
        }
        if !before {
            self.kept.rooms.insert(id.to_owned(), BTreeMap::new());
            self.keep().await;
        }
        if !self.rooms.contains_key(id) {
            let new = Followed {
                due: true,
                ..Followed::default()
            };
            self.rooms.insert(id.to_owned(), new);
        }
        self.read(room).await;
    }

    /// Takes in what a sync brought: it is in the store already, but for
    /// what the reader's own answer has overwritten since.
    async fn synced(&mut self, updates: &RoomUpdates) {
        let _busy = self.parts.busy.raise();
        for (id, update) in &updates.joined {
            let events = state_of(update);
            let kinds: BTreeSet<_> = events.iter().filter_map(kind_of).collect();
            let sealed = kinds.contains(ENCRYPTED);
            let follows = self.rooms.contains_key(id);
            let Some(room) = self.parts.client.get_room(id) else {
                continue;
            };
            if follows && sealed {
                save(
                    &self.parts.client,
                    id,
                    events.iter().filter(|raw| is(raw, ENCRYPTED)),
                )
                .await;
            }
            if !follows && (kinds.contains(ENCRYPTION) || self.kept.rooms.contains_key(id)) {
                self.look(&room).await;
                continue;
            }
            let taken_back = self
                .rooms
                .get_mut(id)
                .is_some_and(|followed| std::mem::take(&mut followed.name_taken_back));
            if follows && (taken_back || !kinds.is_empty()) {
                self.read(&room).await;
            }
            if update.timeline.limited
                && let Some(followed) = self.rooms.get_mut(id)
            {
                followed.due = true;
            }
        }
        for id in updates.left.keys() {
            self.rooms.remove(id);
            locked(&self.parts.keys.sealed_state().rooms).remove(id);
        }
        self.plan();
    }

    /// Reads every followed room again, and asks for its state.
    async fn missed(&mut self) {
        let _busy = self.parts.busy.raise();
        for room in self.parts.client.joined_rooms() {
            if room.encryption_state().is_encrypted() {
                self.look(&room).await;
                if let Some(followed) = self.rooms.get_mut(room.room_id()) {
                    followed.due = true;
                }
            }
        }
        self.plan();
    }

    /// Reads the rooms whose keys came, or all where some were missed, if a
    /// key can open more of them.
    async fn keys_came(&mut self, rooms: Option<Vec<OwnedRoomId>>) {
        let _busy = self.parts.busy.raise();
        let waiting = self.rooms.iter().filter(|(id, followed)| {
            followed.waits_for_a_key() && rooms.as_ref().is_none_or(|rooms| rooms.contains(id))
        });
        let waiting: Vec<_> = waiting.map(|(id, _)| id.clone()).collect();
        for id in waiting {
            if let Some(room) = self.parts.client.get_room(&id) {
                self.read(&room).await;
            }
        }
    }

    /// The time, in milliseconds since the account started.
    fn now(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Sets when the homeserver is asked next, unless that is set.
    fn plan(&mut self) {
        let now = self.now();
        let due = self.rooms.values().filter(|followed| followed.due);
        let soonest = due.map(|followed| wait_to_ask(followed.asked, now)).min();
        if let (None, Some(wait)) = (self.ask_at, soonest) {
            let spread = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
            let wait = Duration::from_millis(wait.saturating_add(spread.into()));
            self.ask_at = Some(Instant::now() + wait);
        }
    }

    /// Asks the homeserver for the state of the rooms that are due. Without
    /// an answer they stay so, and the next sync plans it again.
    async fn ask(&mut self) {
        let _busy = self.parts.busy.raise();
        let now = self.now();
        let mut due = Vec::new();
        for (id, followed) in &mut self.rooms {
            if followed.due && wait_to_ask(followed.asked, now) == 0 {
                followed.asked = Some(now);
                due.push(id.clone());
            }
        }
        if due.is_empty() {
            self.plan();
            return;
        }
        let config = RequestConfig::short_retry().timeout(TIMEOUT);
        let client = &self.parts.client;
        let answer = client.send(request(&due)).with_request_config(config).await;
        tracing::debug!(
            name: log_events::ACCOUNT_ENCRYPTED_STATE_ASKED,
            rooms = due.len(),
            ok = answer.is_ok()
        );
        let Ok(answer) = answer else {
            return;
        };
        for id in due {
            let events = answer.rooms.get(&id).map(|room| &room.required_state[..]);
            let events = events.unwrap_or_default();
            let (sealed, plain): (Vec<_>, Vec<_>) =
                events.iter().partition(|raw| is(raw, ENCRYPTED));
            save(&self.parts.client, &id, sealed.into_iter()).await;
            if let Some(followed) = self.rooms.get_mut(&id) {
                followed.due = false;
                for raw in plain {
                    if let (Some(kind), Some(head)) = (kind_of(raw), Head::of(raw)) {
                        let packed = format!("{kind}:{}", head.state_key);
                        followed.plain.insert(packed, raw.clone());
                    }
                }
            }
            if let Some(room) = self.parts.client.get_room(&id) {
                self.read(&room).await;
            }
        }
        self.plan();
    }

    /// Decrypts what `room` has of encrypted state, puts it where the SDK
    /// has state, and tells how the room has its name, topic and picture.
    async fn read(&mut self, room: &Room) {
        let id = room.room_id();
        let (Some(followed), Some(put)) = (self.rooms.get_mut(id), self.kept.rooms.get_mut(id))
        else {
            return;
        };
        let kind = StateEventType::from(ENCRYPTED);
        let events = room.get_state_events(kind).await.unwrap_or_default();
        let mut puts = Vec::new();
        let mut kept_more = false;
        let (mut taken, mut waiting, mut refused) = (0_usize, 0_usize, 0_usize);
        for event in &events {
            let RawAnySyncOrStrippedState::Sync(raw) = event else {
                continue;
            };
            let Some(head) = Head::of(raw) else {
                continue;
            };
            let Some((kind, key)) = head.state_key.split_once(':') else {
                continue;
            };
            if !matches!(sending(kind, Some(true), true), Sending::Sealed) {
                continue;
            }
            let opened = match followed.opened.get(&head.state_key) {
                Some(opened)
                    if opened.event_id == head.event_id
                        && !matches!(opened.sealed, Sealed::Locked)
                        && head.has_content() =>
                {
                    opened.clone()
                }
                _ => open_event(room, raw, &head, (kind, key)).await,
            };
            match opened.sealed {
                Sealed::Open => taken += 1,
                Sealed::Locked => waiting += 1,
                Sealed::Absent | Sealed::Void => refused += 1,
            }
            // What the store has of it is either what was put there or the
            // plain one.
            let held = held(room, kind, key).await;
            let ours = held.as_ref().is_some_and(|(held, _)| {
                held.event_id == head.event_id || put.get(&head.state_key) == Some(&held.event_id)
            });
            if let (false, Some((_, raw))) = (ours, &held) {
                followed.plain.insert(head.state_key.clone(), raw.clone());
            }
            let belongs = match (&opened.inner, ours) {
                (Some(inner), _) => Some(inner.clone()),
                // Its value was taken back, so the plain one counts again.
                (None, true) if matches!(opened.sealed, Sealed::Void) => {
                    let plain = followed.plain.get(&head.state_key).cloned();
                    plain.or_else(|| nothing(raw, (kind, key)))
                }
                (None, _) => None,
            };
            // What a deleted event leaves has its ID, but not its content.
            let which = |head: Head| (head.event_id, head.content);
            let wanted = belongs.as_ref().and_then(Head::of).map(which);
            if let (Some(belongs), true) = (belongs, wanted != held.map(|(held, _)| which(held))) {
                puts.push(belongs);
                followed.name_taken_back |= kind == NAME && opened.inner.is_none();
            }
            if matches!(opened.sealed, Sealed::Open)
                && put.get(&head.state_key) != Some(&head.event_id)
            {
                put.insert(head.state_key.clone(), head.event_id.clone());
                kept_more = true;
            }
            followed.opened.insert(head.state_key.clone(), opened);
        }
        let told = told(room, followed).await;
        let sealed_state = self.parts.keys.sealed_state();
        let news = locked(&sealed_state.rooms).insert(id.to_owned(), told.clone()) != Some(told);
        if kept_more {
            self.keep().await;
        }
        if news || !puts.is_empty() {
            tracing::debug!(
                name: log_events::ACCOUNT_ENCRYPTED_STATE,
                taken, waiting, refused
            );
            put_in_place(room, &puts).await;
        }
    }

    /// Writes what is kept from one run to the next.
    async fn keep(&self) {
        let sealed = serde_json::to_vec(&self.kept)
            .ok()
            .and_then(|json| seal(self.parts.key.as_bytes(), Purpose::EncryptedState, &json).ok());
        if let Some(bytes) = sealed {
            let store = self.parts.client.state_store();
            // What isn't kept is worked out again at the next start.
            let _kept = store.set_custom_value(KEPT_KEY, bytes).await;
        }
    }
}

/// What the last run kept. What can't be read is as if there was nothing:
/// each room's own `m.room.encryption` still says whether it is on.
async fn read_kept(parts: &Parts) -> Kept {
    let bytes = parts.client.state_store().get_custom_value(KEPT_KEY).await;
    let json = bytes
        .ok()
        .flatten()
        .and_then(|bytes| open(parts.key.as_bytes(), Purpose::EncryptedState, &bytes).ok());
    json.and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

/// The rooms whose keys come, together; `None` where some were missed.
async fn came(client: &Client) -> BoxStream<'static, Option<Vec<OwnedRoomId>>> {
    match client.encryption().room_keys_received_stream().await {
        Some(keys) => keys
            .map(|keys| {
                let keys = keys.ok()?;
                Some(keys.into_iter().map(|key| key.room_id).collect())
            })
            .boxed(),
        None => stream::pending().boxed(),
    }
}

/// Whether an `m.room.encryption` says that the room's state is encrypted.
fn says_encrypted(event: &Head) -> bool {
    let said = |flag: &&str| event.content.get(*flag).and_then(Value::as_bool);
    FLAGS.iter().any(|flag| said(flag) == Some(true))
}

/// The state events in what a sync brought of a room, in their order.
fn state_of(update: &JoinedRoomUpdate) -> Vec<Raw<AnySyncStateEvent>> {
    let (State::Before(state) | State::After(state)) = &update.state;
    let timeline = update.timeline.events.iter().map(TimelineEvent::raw);
    let timeline = timeline
        .filter(|raw| matches!(raw.get_field::<String>("state_key"), Ok(Some(_))))
        .map(|raw| raw.clone().cast_unchecked());
    state.iter().cloned().chain(timeline).collect()
}

fn kind_of(raw: &Raw<AnySyncStateEvent>) -> Option<String> {
    raw.get_field("type").ok().flatten()
}

fn is(raw: &Raw<AnySyncStateEvent>, kind: &str) -> bool {
    kind_of(raw).as_deref() == Some(kind)
}

/// Puts state events of `room` in the account's store as they are, the last
/// of each state key.
async fn save<'a>(
    client: &Client,
    room: &RoomId,
    events: impl Iterator<Item = &'a Raw<AnySyncStateEvent>>,
) {
    let mut changes = StateChanges::default();
    for raw in events {
        if let (Some(kind), Some(head)) = (kind_of(raw), Head::of(raw)) {
            let of_room = changes.state.entry(room.to_owned()).or_default();
            let of_kind = of_room.entry(StateEventType::from(kind)).or_default();
            of_kind.insert(head.state_key, raw.clone());
        }
    }
    if !changes.state.is_empty() {
        // Without it the room is read from what the store has.
        let _saved = client.state_store().save_changes(&changes).await;
    }
}

/// The state event the store has under a type and a state key.
async fn held(room: &Room, kind: &str, key: &str) -> Option<(Head, Raw<AnySyncStateEvent>)> {
    match room.get_state_event(StateEventType::from(kind), key).await {
        Ok(Some(RawAnySyncOrStrippedState::Sync(raw))) => Some((Head::of(&raw)?, raw)),
        _ => None,
    }
}

/// Has `events` count as the room's state, in the store and in the SDK's
/// `RoomInfo`, at once, and has whoever shows the room read it again.
async fn put_in_place(room: &Room, events: &[Raw<AnySyncStateEvent>]) {
    save(&room.client(), room.room_id(), events.iter()).await;
    let _kept = room
        .update_and_save_room_info(|mut info| {
            for event in events {
                let with_keys = RawStateEventWithKeys::try_from_raw_state_event(event.clone());
                if let Some(mut with_keys) = with_keys {
                    info.handle_state_event(&mut with_keys);
                }
            }
            (info, RoomInfoNotableUpdateReasons::DISPLAY_NAME)
        })
        .await;
}

/// The state `(kind, key)` with nothing in it, as the encrypted event `raw`
/// that no longer has a value leaves it.
fn nothing(
    raw: &Raw<AnySyncStateEvent>,
    (kind, key): (&str, &str),
) -> Option<Raw<AnySyncStateEvent>> {
    let mut event: Map<String, Value> = serde_json::from_str(raw.json().get()).ok()?;
    let content = match kind {
        // These two can't be read without their field.
        NAME => json!({ "name": "" }),
        TOPIC => json!({ "topic": "" }),
        _ => json!({}),
    };
    event.insert("type".to_owned(), kind.into());
    event.insert("state_key".to_owned(), key.into());
    event.insert("content".to_owned(), content);
    Some(Raw::new(&event).ok()?.cast_unchecked())
}

/// Decrypts an encrypted state event, whose packed key names `named`.
#[expect(
    clippy::disallowed_methods,
    reason = "the account's own encrypted state (D1090)"
)]
async fn open_event(
    room: &Room,
    raw: &Raw<AnySyncStateEvent>,
    head: &Head,
    named: (&str, &str),
) -> Opened {
    let without = |sealed| Opened {
        event_id: head.event_id.clone(),
        sealed,
        inner: None,
    };
    if !head.has_content() {
        return without(Sealed::Void);
    }
    let event = raw.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>();
    let Ok(event) = room.decrypt_event(event, None).await else {
        return without(Sealed::Void);
    };
    let Some(info) = event.encryption_info() else {
        return without(Sealed::Locked);
    };
    let by_sender = !matches!(
        info.verification_state,
        VerificationState::Unverified(VerificationLevel::MismatchedSender)
    );
    let inner = event.raw().clone().cast_unchecked::<AnySyncStateEvent>();
    let kind = kind_of(&inner);
    let key: Option<String> = inner.get_field("state_key").ok().flatten();
    let inside = kind.as_deref().zip(key.as_deref());
    let read = reading(by_sender, Some(named), inside);
    if matches!(read, Reading::Taken) {
        Opened {
            inner: Some(inner),
            ..without(Sealed::Open)
        }
    } else {
        tracing::warn!(
            name: log_events::ACCOUNT_ENCRYPTED_STATE_REFUSED,
            reason = refusal(read)
        );
        without(Sealed::Void)
    }
}

/// Why an event wasn't taken, for the log.
fn refusal(read: Reading) -> &'static str {
    match read {
        Reading::Taken => "none",
        Reading::OtherSender => "other_sender",
        Reading::NotState => "not_state",
        Reading::OtherState => "other_state",
        Reading::StaysPlain => "stays_plain",
    }
}

/// How `room` has its name, topic and picture, and what it is called where
/// the SDK's name for it doesn't count.
async fn told(room: &Room, followed: &Followed) -> Told {
    let mut marks = [Shown::Nothing; 3];
    for (mark, kind) in marks.iter_mut().zip([NAME, TOPIC, AVATAR]) {
        let packed = format!("{kind}:");
        let opened = followed.opened.get(&packed);
        let sealed = opened.map_or(Sealed::Absent, |opened| opened.sealed);
        let plain = match opened {
            Some(_) => followed.plain.get(&packed).and_then(Head::of),
            None => held(room, kind, "").await.map(|(head, _)| head),
        };
        let plain = plain.filter(Head::has_content);
        let since = match opened {
            Some(opened) => held_time(room, &packed, &opened.event_id).await,
            None => None,
        };
        let plain = match (plain, since) {
            (None, _) => Plain::Absent,
            (Some(plain), Some(since)) if plain.origin_server_ts > since => Plain::Newer,
            (Some(_), _) => Plain::Older,
        };
        *mark = shown(true, sealed, plain);
    }
    let [name, topic, avatar] = marks;
    let packed = format!("{NAME}:");
    let counts = match name {
        Shown::Sealed | Shown::SealedDespitePlain => {
            let opened = followed.opened.get(&packed);
            opened.and_then(|opened| opened.inner.as_ref())
        }
        _ if followed.name_taken_back => followed.plain.get(&packed),
        _ => None,
    };
    let words = counts.and_then(Head::of);
    let words = words.and_then(|head| Some(head.content.get("name")?.as_str()?.to_owned()));
    let words = words.filter(|words| !words.trim().is_empty());
    // A name that was deleted isn't shown until the SDK has another.
    let words = words.or_else(|| followed.name_taken_back.then(String::new));
    Told {
        marks: StateMarks {
            name,
            topic,
            avatar,
        },
        name: words.map(|words| Arc::from(words.trim())),
    }
}

/// When the encrypted event `event_id` under a packed key was sent.
async fn held_time(room: &Room, packed: &str, event_id: &str) -> Option<u64> {
    let (head, _) = held(room, ENCRYPTED, packed).await?;
    (head.event_id == event_id && head.origin_server_ts > 0).then_some(head.origin_server_ts)
}

/// The one request (D1090).
fn request(rooms: &[OwnedRoomId]) -> msc4186::Request {
    let mut subscription = msc4186::request::RoomSubscription::default();
    subscription.required_state = [(ENCRYPTED, "*"), (NAME, ""), (TOPIC, ""), (AVATAR, "")]
        .map(|(kind, key)| (StateEventType::from(kind), key.to_owned()))
        .into();
    let mut request = msc4186::Request::new();
    request.conn_id = Some(CONNECTION.to_owned());
    request.timeout = Some(Duration::ZERO);
    // ruma's default would show the account as online.
    request.set_presence = PresenceState::Offline;
    request.room_subscriptions = rooms
        .iter()
        .map(|room| (room.clone(), subscription.clone()))
        .collect();
    request
}
