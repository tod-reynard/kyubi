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
//! What was inside an event is stored under an event ID of its own
//! (`inside_id`): the SDK's store fails, and with it the whole sync, when
//! an event is deleted that it has twice.
//!
//! What a room is called is a stranger's text. Nothing of it, and no
//! identifier, goes into a log.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt as _, StreamExt as _};
use kyubi_core::encrypted_state::{
    Plain, Reading, Sealed, Sending, Shown, reading, sending, shown, turned_on, wait_to_ask,
};
use kyubi_core::timing::delay_in;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::{
    EncryptionInfo, RawAnySyncOrStrippedState, TimelineEvent, TimelineEventKind,
    UnableToDecryptReason, VerificationLevel, VerificationState,
};
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::encryption::PossiblyRedactedRoomEncryptionEventContent;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent, StateEventType};
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk::sync::{JoinedRoomUpdate, RoomUpdates, State};
use matrix_sdk::{Client, Room, StateChanges};
use matrix_sdk_base::{RawStateEventWithKeys, RoomInfo, RoomInfoNotableUpdateReasons};
use matrix_sdk_ui::timeline::{EventTimelineItem, TimelineItemContent};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;
use tracing::Instrument as _;

use super::actor::Busy;
use super::history_share::{ImportedKeys, keys_received};
use super::previews::locked;
use super::rows::Keys;
use crate::fault::{self, Cause};
use crate::key_pool::read_own_state;
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::keys::random_seed;
use crate::storage::sealed::{Purpose, open, seal};

/// The type an encrypted state event has.
pub(super) const ENCRYPTED: &str = "m.room.encrypted";
/// The event that says whether a room's state is encrypted.
const ENCRYPTION: &str = "m.room.encryption";
/// Its fields that say so: the proposal's own name, and the unstable one that
/// every client wrote on 2026-12-26.
const FLAGS: [&str; 2] = ["encrypt_state_events", UNSTABLE_FLAG];
pub(super) const UNSTABLE_FLAG: &str = "io.element.msc4362.encrypt_state_events";
pub(super) const NAME: &str = "m.room.name";
pub(super) const TOPIC: &str = "m.room.topic";
const AVATAR: &str = "m.room.avatar";

/// The request's connection, apart from the sync loop's: at most 16
/// characters, and a word that names no client.
const CONNECTION: &str = "encrypted-state";
/// How long the request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The longest random wait before a request, in milliseconds, so that two
/// accounts in one room don't ask in one moment.
const SPREAD_MS: u32 = 1000;
/// What the event ID of an encrypted event's inside starts with.
const INSIDE: &str = "$inside.";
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
    /// The rooms of [`Kept`]: what was once encrypted stays so (ST-3).
    once_on: Arc<Mutex<HashSet<OwnedRoomId>>>,
    /// Told when a room joins `once_on`.
    on: watch::Sender<()>,
    /// Whom the user has invited and who still needs the state sent again
    /// (ST-7).
    waiting: Arc<Mutex<Waiting>>,
    /// Told when `waiting` changes, so that it is kept.
    news: Arc<Notify>,
    /// Told when a room shows something else of itself than before.
    shown: watch::Sender<()>,
    /// Told which rooms' keys came, `None` where some were missed, once the
    /// rooms themselves have been read with them.
    keys: KeyNews,
}

/// Tells of the rooms whose keys came.
#[derive(Clone)]
struct KeyNews(broadcast::Sender<KeysCame>);

/// The rooms whose keys came together; `None` where some were missed.
pub(super) type KeysCame = Option<Arc<[OwnedRoomId]>>;

impl Default for KeyNews {
    fn default() -> Self {
        Self(broadcast::channel(16).0)
    }
}

/// By room, who waits for its state.
type Waiting = BTreeMap<OwnedRoomId, BTreeSet<OwnedUserId>>;

/// What an encrypted state says, or that it says nothing.
#[derive(Clone, PartialEq)]
struct Text(Option<String>);

/// What a room shows of itself. A sync can put a plain value in the SDK's
/// `RoomInfo` at any time, so the encrypted ones are held here too.
#[derive(Clone, PartialEq)]
struct Told {
    marks: StateMarks,
    /// The encrypted name, where that is what counts and it isn't empty.
    name: Option<String>,
    /// What the encrypted topic's event holds, in all its forms, where that
    /// counts.
    topic: Option<Value>,
    /// The encrypted picture, or that there is none, where that counts.
    avatar: Option<Text>,
}

impl SealedState {
    /// How `room` has its name, topic and picture, if its state is
    /// encrypted.
    pub(super) fn marks(&self, room: &RoomId) -> Option<StateMarks> {
        locked(&self.rooms).get(room).map(|told| told.marks)
    }

    /// Changes whenever some room shows something else of itself.
    pub(super) fn changes(&self) -> watch::Receiver<()> {
        self.shown.subscribe()
    }

    /// The rooms whose keys come from now on.
    pub(super) fn keys(&self) -> broadcast::Receiver<KeysCame> {
        self.keys.0.subscribe()
    }

    /// Whether the account has ever seen that the state of `room` is
    /// encrypted.
    pub(super) fn once_on(&self, room: &RoomId) -> bool {
        locked(&self.once_on).contains(room)
    }

    /// Notes that the state of `room` is encrypted from now on: this account
    /// has turned it on, or the room says so.
    pub(super) fn turned_on(&self, room: &RoomId) {
        let new = locked(&self.once_on).insert(room.to_owned());
        if new {
            self.on.send_replace(());
        }
    }

    /// Has `user`, whom the user has invited to `room`, wait for its state.
    pub(super) fn wait_for(&self, room: &RoomId, user: OwnedUserId) {
        let new = locked(&self.waiting)
            .entry(room.to_owned())
            .or_default()
            .insert(user);
        if new {
            self.news.notify_one();
        }
    }

    /// Who waits for the state of `room`.
    pub(super) fn waiting(&self, room: &RoomId) -> BTreeSet<OwnedUserId> {
        locked(&self.waiting).get(room).cloned().unwrap_or_default()
    }

    /// Has `users` wait for the state of `room` no longer.
    pub(super) fn waited(&self, room: &RoomId, users: &BTreeSet<OwnedUserId>) {
        if users.is_empty() {
            return;
        }
        let mut all = locked(&self.waiting);
        if let Some(waiting) = all.get_mut(room) {
            waiting.retain(|user| !users.contains(user));
            if waiting.is_empty() {
                all.remove(room);
            }
        }
        self.news.notify_one();
    }

    /// The account has left `room`.
    fn left(&self, room: &RoomId) {
        locked(&self.rooms).remove(room);
        if locked(&self.waiting).remove(room).is_some() {
            self.news.notify_one();
        }
    }

    fn told<T>(&self, room: &RoomId, pick: impl FnOnce(&Told) -> T) -> Option<T> {
        locked(&self.rooms).get(room).map(pick)
    }
}

/// For an open timeline, when it becomes known that its room's state is
/// encrypted: its rows say then what was sent in the clear (D1409).
pub(super) struct TurnsOn {
    keys: Keys,
    on: watch::Receiver<()>,
    /// Whether the rows say so already. It is so for good (ST-3).
    known: bool,
}

impl TurnsOn {
    /// Follows `room` from now on: before the first item is read, so that
    /// nothing falls between.
    pub(super) fn of(keys: &Keys, room: &RoomId) -> Self {
        let on = keys.sealed_state().on.subscribe();
        let known = keys.sealed_state().once_on(room);
        let keys = keys.clone();
        Self { keys, on, known }
    }

    /// Waits until `room`, the one it follows, has encrypted state where it
    /// had none.
    pub(super) async fn came(&mut self, room: &RoomId) {
        while !self.known {
            self.known = self.keys.sealed_state().once_on(room);
            if self.known {
                return;
            }
            if self.on.changed().await.is_err() {
                break;
            }
        }
        std::future::pending().await
    }
}

/// Whether the state of `room` is encrypted, as far as the account knows.
pub(super) fn known_on(keys: &Keys, room: &Room) -> bool {
    keys.sealed_state().once_on(room.room_id()) || room.encryption_state().is_state_encrypted()
}

/// What `room` is called: by its encrypted name, if that is what counts.
pub(super) fn room_name(keys: &Keys, room: &Room) -> Option<String> {
    let sealed = keys.sealed_state();
    let sealed = sealed.told(room.room_id(), |told| told.name.clone());
    sealed
        .flatten()
        .or_else(|| Some(room.cached_display_name()?.to_string()))
}

/// The name `room` was given, if it was: the encrypted one first.
pub(super) fn set_name(keys: &Keys, room: &Room) -> Option<String> {
    let sealed = keys.sealed_state();
    let sealed = sealed.told(room.room_id(), |told| told.name.clone());
    sealed.flatten().or_else(|| room.name())
}

/// The content of the encrypted topic of `room`, where that is what counts.
pub(super) fn sealed_topic(keys: &Keys, room: &Room) -> Option<Value> {
    let sealed = keys.sealed_state();
    sealed
        .told(room.room_id(), |told| told.topic.clone())
        .flatten()
}

/// The plain text of the topic of `room`: the encrypted one first.
pub(super) fn room_topic(keys: &Keys, room: &Room) -> Option<String> {
    match sealed_topic(keys, room) {
        Some(content) => Some(content.get("topic")?.as_str()?.to_owned()),
        None => room.topic(),
    }
}

/// The picture of `room`: the encrypted one first.
pub(super) fn room_avatar(keys: &Keys, room: &Room) -> Option<OwnedMxcUri> {
    let sealed = keys.sealed_state();
    let sealed = sealed.told(room.room_id(), |told| told.avatar.clone());
    sealed
        .flatten()
        .map_or_else(|| room.avatar_url(), |url| Some(OwnedMxcUri::from(url.0?)))
}

/// What is kept of the followed rooms from one run to the next, sealed.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// By room, its encrypted states, by packed key. A room stays here for
    /// good (ST-3).
    rooms: BTreeMap<OwnedRoomId, BTreeMap<String, Place>>,
    /// Who waits for a room's state (ST-7).
    #[serde(default)]
    waiting: Waiting,
}

/// The place in the SDK's store where a room has one of its states.
#[derive(Default, Serialize, Deserialize)]
struct Place {
    /// The event ID of what was put there from an encrypted event, if that is
    /// what stands there.
    put: Option<String>,
    /// The plain event of that state, which had the place before.
    plain: Option<Raw<AnySyncStateEvent>>,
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
    /// When it was sent.
    at: u64,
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
    /// Whether the homeserver's last answer left it out: it is asked for
    /// again once a sync has something of it.
    left_out: bool,
    /// What syncs brought since it was last asked for, by type and state key,
    /// and the events they deleted: the answer may be older.
    since: BTreeSet<(String, String)>,
    deleted: BTreeSet<String>,
    /// Its encrypted events, by packed key.
    opened: BTreeMap<String, Opened>,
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
    /// Tells of keys that came with a shared history (D1103), where the
    /// account can take one.
    pub(super) imported: Option<ImportedKeys>,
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
        let sealed = parts.keys.sealed_state();
        locked(&sealed.once_on).extend(kept.rooms.keys().cloned());
        sealed.on.send_replace(());
        locked(&sealed.waiting).clone_from(&kept.waiting);
        let mut reader = Self {
            parts,
            kept,
            rooms: HashMap::new(),
            started: Instant::now(),
            ask_at: None,
        };
        for room in reader.parts.client.joined_rooms() {
            let known = reader.kept.rooms.contains_key(room.room_id());
            if known || room.encryption_state().is_encrypted() {
                reader.look(&room).await;
            }
        }
        reader
    }

    /// Goes on until the client is gone. `updates` was subscribed to before
    /// the account syncs.
    pub(super) async fn run(mut self, mut updates: broadcast::Receiver<RoomUpdates>) {
        let mut keys = came(&self.parts).await;
        let sealed = self.parts.keys.sealed_state().clone();
        let mut asking: Option<BoxFuture<'static, Answer>> = None;
        loop {
            // One request at a time; a sync isn't kept waiting for it.
            let at = self.ask_at.filter(|_| asking.is_none());
            tokio::select! {
                update = updates.recv() => match update {
                    Ok(update) => self.synced(&update).await,
                    // What was missed may have changed any of them.
                    Err(RecvError::Lagged(_)) => self.missed().await,
                    Err(RecvError::Closed) => return,
                },
                Some(rooms) = keys.next() => self.keys_came(rooms).await,
                () = sealed.news.notified() => {
                    self.kept.waiting = locked(&sealed.waiting).clone();
                    self.keep().await;
                }
                () = tokio::time::sleep_until(at.unwrap_or_else(Instant::now)), if at.is_some() => {
                    self.ask_at = None;
                    asking = self.ask();
                }
                answer = async { Some(asking.as_mut()?.await) }, if asking.is_some() => {
                    asking = None;
                    if let Some(answer) = answer {
                        self.answered(answer).await;
                    }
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
            Ok(Some(RawAnySyncOrStrippedState::Sync(raw))) => Some(raw),
            _ => None,
        };
        let says = event.as_ref().and_then(turning_on);
        if !turned_on(before, says.is_some()) {
            return;
        }
        if let Some(content) = says {
            tell_sdk(room, content).await;
        }
        if !before {
            self.parts.keys.sealed_state().turned_on(id);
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
            let Some(room) = self.parts.client.get_room(id) else {
                continue;
            };
            let events = state_of(update);
            let deleted = deleted_by(update);
            let of = |kind| events.iter().any(|raw| is(raw, kind));
            if !self.rooms.contains_key(id) {
                if of(ENCRYPTION) || self.kept.rooms.contains_key(id) {
                    self.look(&room).await;
                }
                continue;
            }
            let present = events.iter().rfind(|raw| is(raw, ENCRYPTION));
            if let Some(content) = present.and_then(turning_on) {
                tell_sdk(&room, content).await;
            }
            if of(ENCRYPTED) {
                // The SDK has the deleted ones without their content.
                let there =
                    |raw: &Raw<_>| Head::of(raw).is_some_and(|h| !deleted.contains(&h.event_id));
                let sealed = events.iter().filter(|raw| is(raw, ENCRYPTED) && there(raw));
                save(&self.parts.client, id, sealed).await;
            }
            if let (Some(followed), Some(places)) =
                (self.rooms.get_mut(id), self.kept.rooms.get_mut(id))
            {
                followed.due |= update.timeline.limited || followed.left_out;
                for raw in &events {
                    let (Some(kind), Some(head)) = (kind_of(raw), Head::of(raw)) else {
                        continue;
                    };
                    // What stands in the store may have been put there since.
                    if let Some(place) = places.get_mut(&format!("{kind}:{}", head.state_key)) {
                        place.plain = Some(raw.clone());
                    }
                    followed.since.insert((kind, head.state_key));
                }
                for place in places.values_mut() {
                    let plain = place.plain.as_ref().and_then(Head::of);
                    if plain.is_some_and(|plain| deleted.contains(&plain.event_id)) {
                        place.plain = None;
                    }
                }
                followed.deleted.extend(deleted.iter().cloned());
            }
            if !events.is_empty() || !deleted.is_empty() {
                self.keep().await;
                self.read(&room).await;
            }
        }
        for id in updates.left.keys() {
            self.rooms.remove(id);
            self.parts.keys.sealed_state().left(id);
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
        // Nobody listens while no room is open.
        let sealed = self.parts.keys.sealed_state();
        let _nobody = sealed.keys.0.send(rooms.map(Into::into));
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

    /// The request for the state of the rooms that are due, if any is.
    fn ask(&mut self) -> Option<BoxFuture<'static, Answer>> {
        let now = self.now();
        let mut rooms = Vec::new();
        for (id, followed) in &mut self.rooms {
            if followed.due && wait_to_ask(followed.asked, now) == 0 {
                followed.asked = Some(now);
                followed.since.clear();
                followed.deleted.clear();
                rooms.push(id.clone());
            }
        }
        if rooms.is_empty() {
            self.plan();
            return None;
        }
        let client = self.parts.client.clone();
        let busy = self.parts.busy.raise();
        let request = async move {
            let _busy = busy;
            let config = RequestConfig::short_retry().timeout(TIMEOUT);
            let answer = client.send(request(&rooms)).with_request_config(config);
            let answer = answer.await;
            let fault = answer.as_ref().err().map(|error| fault::cause(error));
            let Cause { why, status, code } = fault.unwrap_or_default();
            log_events::ended!(
                answer.is_ok(), debug | warn,
                name: log_events::ACCOUNT_ENCRYPTED_STATE_ASKED,
                rooms = rooms.len(),
                ok = answer.is_ok(),
                why,
                status,
                code
            );
            Answer {
                rooms,
                answer: answer.ok(),
            }
        };
        Some(request.in_current_span().boxed())
    }

    /// Takes in what the homeserver answered. Without an answer the rooms
    /// stay due, and the next sync plans it again.
    async fn answered(&mut self, Answer { rooms, answer }: Answer) {
        let _busy = self.parts.busy.raise();
        let Some(answer) = answer else {
            return;
        };
        for id in rooms {
            let (Some(followed), Some(places)) =
                (self.rooms.get_mut(&id), self.kept.rooms.get_mut(&id))
            else {
                continue;
            };
            followed.due = false;
            let told = answer.rooms.get(&id);
            followed.left_out = told.is_none();
            let mut sealed = Vec::new();
            for raw in told.map_or(&[][..], |room| &room.required_state) {
                let (Some(kind), Some(head)) = (kind_of(raw), Head::of(raw)) else {
                    continue;
                };
                let packed = format!("{kind}:{}", head.state_key);
                if followed.since.contains(&(kind.clone(), head.state_key))
                    || followed.deleted.contains(&head.event_id)
                {
                    continue;
                }
                if kind == ENCRYPTED {
                    sealed.push(raw);
                } else {
                    places.entry(packed).or_default().plain = Some(raw.clone());
                }
            }
            save(&self.parts.client, &id, sealed.into_iter()).await;
            self.keep().await;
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
        let (Some(followed), Some(places)) = (self.rooms.get_mut(id), self.kept.rooms.get_mut(id))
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
            let known = followed.opened.get(&head.state_key).filter(|opened| {
                opened.event_id == head.event_id
                    && !matches!(opened.sealed, Sealed::Locked)
                    && head.has_content()
            });
            let opened = match known {
                Some(opened) => opened.clone(),
                None => open_event(room, raw, &head, (kind, key)).await,
            };
            match opened.sealed {
                Sealed::Open => taken += 1,
                Sealed::Locked => waiting += 1,
                Sealed::Absent | Sealed::Void => refused += 1,
            }
            followed
                .opened
                .insert(head.state_key.clone(), opened.clone());
            if !is_sealed(kind) {
                continue;
            }
            let place = places.entry(head.state_key.clone()).or_default();
            let held = held(room, kind, key).await;
            let ours = held
                .as_ref()
                .is_some_and(|(held, _)| place.put.as_ref() == Some(&held.event_id));
            if let (false, Some((held, raw))) = (ours, &held) {
                let plain = place.plain.as_ref().and_then(Head::of);
                if plain.is_none_or(|plain| plain.event_id != held.event_id) {
                    place.plain = Some(raw.clone());
                    kept_more = true;
                }
            }
            // An encrypted value that can't be read, or no longer counts,
            // leaves its place to the plain one: what an earlier encrypted
            // event said is over (ST-4).
            let belongs = match (&opened.inner, ours) {
                (Some(inner), _) => Some(inner.clone()),
                (None, true) => place.plain.clone().or_else(|| nothing(raw, (kind, key))),
                (None, false) => None,
            };
            let which = |head: Head| (head.event_id, head.content);
            let wanted = belongs.as_ref().and_then(Head::of).map(which);
            if let (Some(belongs), Some((wanted, content))) = (belongs, wanted)
                && held.map(|(held, _)| which(held)) != Some((wanted.clone(), content))
            {
                puts.push(belongs);
                place.put = Some(wanted).filter(|id| is_inside_id(id));
                kept_more = true;
            }
        }
        let told = told(room, followed, places).await;
        let sealed_state = self.parts.keys.sealed_state();
        let news = locked(&sealed_state.rooms).insert(id.to_owned(), told.clone()) != Some(told);
        // Before the store has it: after a crash between the two, what was put
        // there would count as a plain value.
        if kept_more {
            self.keep().await;
        }
        if news || !puts.is_empty() {
            tracing::debug!(
                name: log_events::ACCOUNT_ENCRYPTED_STATE,
                room = self.parts.keys.room(id).0,
                taken, waiting, refused
            );
            put_in_place(room, &puts).await;
        }
        if news {
            sealed_state.shown.send_replace(());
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

/// What came of a request for the state of `rooms`.
struct Answer {
    rooms: Vec<OwnedRoomId>,
    /// The homeserver's answer, if it gave one.
    answer: Option<msc4186::Response>,
}

/// Whether Kyubi reads a state of type `kind` from an encrypted event: not
/// those that it sends in the clear itself, which a homeserver acts on or
/// knows anyway (D1092). The plain value is the one that is in force there.
pub(super) fn is_sealed(kind: &str) -> bool {
    matches!(sending(kind, Some(true), true), Sending::Sealed)
}

/// Whether a state of type `kind` is encrypted in `room`, as far as the
/// account knows: whether Kyubi would send it so.
pub(super) fn sealed_in(keys: &Keys, room: &RoomId, kind: &str) -> bool {
    let on = keys.sealed_state().once_on(room);
    matches!(sending(kind, Some(on), true), Sending::Sealed)
}

/// Whether `event` is encrypted state: of the type of an encrypted message,
/// with a state key.
pub(super) fn is_encrypted_state<T>(event: &Raw<T>) -> bool {
    let text = |field: &str| event.get_field::<String>(field).ok().flatten();
    text("type").as_deref() == Some(ENCRYPTED) && text("state_key").is_some()
}

/// The event ID that what is inside the event `outer` is stored under. No
/// homeserver gives one like it.
fn inside_id(outer: &str) -> String {
    format!("{INSIDE}{}", outer.trim_start_matches('$'))
}

fn is_inside_id(id: &str) -> bool {
    id.starts_with(INSIDE)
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

/// The rooms whose keys come, together, from their senders, the key backup
/// or a shared history; `None` where some were missed.
async fn came(parts: &Parts) -> BoxStream<'static, Option<Vec<OwnedRoomId>>> {
    match keys_received(&parts.client, parts.imported.as_ref()).await {
        Some(keys) => keys
            .map(|keys| Some(keys?.into_iter().map(|(room, _)| room).collect()))
            .boxed(),
        None => stream::pending().boxed(),
    }
}

/// The content of an `m.room.encryption` that says that the room's state is
/// encrypted.
fn turning_on(event: &Raw<AnySyncStateEvent>) -> Option<Map<String, Value>> {
    match Head::of(event)?.content {
        Value::Object(content) if says_so(&content) => Some(content),
        _ => None,
    }
}

/// Whether this content of an `m.room.encryption` says so.
pub(super) fn says_so(content: &Map<String, Value>) -> bool {
    let said = |flag: &&str| content.get(*flag).and_then(Value::as_bool);
    FLAGS.iter().any(|flag| said(flag) == Some(true))
}

/// Has the SDK know that the state of `room` is encrypted, where it doesn't.
/// `content` is that of the room's present `m.room.encryption`, which says
/// so. The SDK reads the unstable name of the flag alone, what a Kyubi before
/// 2026-12-26 saved of a room has none, and a sync may still be on its way.
/// Else it would never encrypt what is sent there.
pub(super) async fn tell_sdk(room: &Room, mut content: Map<String, Value>) {
    if room.encryption_state().is_state_encrypted() {
        return;
    }
    content.insert(UNSTABLE_FLAG.to_owned(), true.into());
    let read = serde_json::from_value::<PossiblyRedactedRoomEncryptionEventContent>(content.into());
    let Ok(content) = read else {
        return;
    };
    if content.algorithm.is_none() {
        return;
    }
    let _kept = room
        .update_and_save_room_info(|mut info| {
            info.set_encryption_event(Some(content));
            info.mark_encryption_state_synced();
            (info, RoomInfoNotableUpdateReasons::empty())
        })
        .await;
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

/// The IDs of the events that a sync says were deleted.
fn deleted_by(update: &JoinedRoomUpdate) -> BTreeSet<String> {
    let deletion = |raw: &Raw<AnySyncTimelineEvent>| {
        let kind: Option<String> = raw.get_field("type").ok().flatten();
        kind.filter(|kind| kind == "m.room.redaction")?;
        // Where the event says it depends on the room's version.
        let content: Option<Value> = raw.get_field("content").ok().flatten();
        let inside = content.and_then(|content| Some(content.get("redacts")?.as_str()?.to_owned()));
        inside.or_else(|| raw.get_field("redacts").ok().flatten())
    };
    let events = update.timeline.events.iter();
    events.filter_map(|event| deletion(event.raw())).collect()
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
    let named = events.iter().any(|raw| is(raw, NAME));
    let shown_again = RoomInfoNotableUpdateReasons::DISPLAY_NAME;
    let _kept = room
        .update_and_save_room_info(|mut info| {
            for event in events {
                let with_keys = RawStateEventWithKeys::try_from_raw_state_event(event.clone());
                if let Some(mut with_keys) = with_keys {
                    info.handle_state_event(&mut with_keys);
                }
            }
            let info = if named {
                without_display_name(info)
            } else {
                info
            };
            (info, shown_again)
        })
        .await;
    if named {
        // Without a cached one it is worked out from the new name, or from
        // the members where there is none.
        let _name = room.display_name().await;
        let _kept = room
            .update_and_save_room_info(|info| (info, shown_again))
            .await;
    }
}

/// `info` without what the SDK worked out that the room is called, which it
/// otherwise does again only with the next sync of the room, and which can
/// only be taken out of its saved form.
fn without_display_name(info: RoomInfo) -> RoomInfo {
    let saved = serde_json::to_value(&info).ok();
    let without = saved.and_then(|mut saved| {
        saved.as_object_mut()?.remove("cached_display_name")?;
        serde_json::from_value(saved).ok()
    });
    without.unwrap_or(info)
}

/// The state `(kind, key)` with nothing in it, as the encrypted event `raw`
/// that has no value to read leaves it.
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
    let id = inside_id(event.get("event_id")?.as_str()?);
    event.insert("event_id".to_owned(), id.into());
    event.insert("type".to_owned(), kind.into());
    event.insert("state_key".to_owned(), key.into());
    event.insert("content".to_owned(), content);
    Some(Raw::new(&event).ok()?.cast_unchecked())
}

/// Whether a row may show what `event` says: not a change of the room that
/// came encrypted and belongs in the clear (ST-2), whether matrix-sdk has
/// decrypted it, as it does with a room's history, or left it as it came.
pub(super) fn counts(event: &EventTimelineItem) -> bool {
    let (kind, key) = match event.content() {
        TimelineItemContent::MembershipChange(_) | TimelineItemContent::ProfileChange(_) => {
            (StateEventType::RoomMember, "")
        }
        TimelineItemContent::OtherState(state) => (state.content().event_type(), state.state_key()),
        TimelineItemContent::FailedToParseState {
            event_type,
            state_key,
            ..
        } => (event_type.clone(), &**state_key),
        TimelineItemContent::MsgLike(_)
        | TimelineItemContent::CallInvite
        | TimelineItemContent::RtcNotification { .. }
        | TimelineItemContent::FailedToParseMessageLike { .. } => return true,
    };
    if kind == StateEventType::RoomEncrypted {
        let packed = key.split_once(':');
        return packed.is_some_and(|(kind, _)| is_sealed(kind));
    }
    event.encryption_info().is_none() || is_sealed(&kind.to_string())
}

/// What an encrypted state event that was fetched by itself says now.
pub(super) enum Inside {
    /// This content.
    Content(Map<String, Value>),
    /// Something that this account can't read.
    Locked,
    /// Nothing that counts: the plain value does.
    Nothing,
}

/// Reads an encrypted state event that was fetched by itself, as the reader
/// does.
pub(super) async fn inside(room: &Room, raw: &Raw<AnySyncStateEvent>) -> Inside {
    let head = Head::of(raw);
    let named = head
        .as_ref()
        .and_then(|head| head.state_key.split_once(':'));
    let (Some(head), Some(named)) = (&head, named) else {
        return Inside::Locked;
    };
    let opened = open_event(room, raw, head, named).await;
    match (opened.sealed, opened.inner.as_ref().and_then(Head::of)) {
        (Sealed::Open, Some(inner)) => match inner.content {
            Value::Object(content) => Inside::Content(content),
            _ => Inside::Nothing,
        },
        (Sealed::Locked, _) => Inside::Locked,
        _ => Inside::Nothing,
    }
}

/// Opens an encrypted state event, whose packed key names `named`, for the
/// SDK's store.
async fn open_event(
    room: &Room,
    raw: &Raw<AnySyncStateEvent>,
    head: &Head,
    named: (&str, &str),
) -> Opened {
    let (sealed, inner) = match decrypted(room, raw, head, named).await {
        Ok(inside) => match under_own_id(&inside.event, &head.event_id) {
            Some(inner) => (Sealed::Open, Some(inner)),
            None => (Sealed::Void, None),
        },
        Err(sealed) => (sealed, None),
    };
    Opened {
        event_id: head.event_id.clone(),
        at: head.origin_server_ts,
        sealed,
        inner,
    }
}

/// What was inside an encrypted state event, where it counts.
pub(super) struct Decrypted {
    /// The event, under the ID of the one it was in.
    pub(super) event: Raw<AnySyncStateEvent>,
    /// How it was encrypted.
    pub(super) info: Arc<EncryptionInfo>,
}

/// Decrypts an encrypted state event that stands by itself, as a timeline
/// has it. Without a key the answer is [`Sealed::Locked`], and for one that
/// doesn't count [`Sealed::Void`].
pub(super) async fn decrypt(
    room: &Room,
    raw: &Raw<AnySyncStateEvent>,
) -> Result<Decrypted, Sealed> {
    let head = Head::of(raw).ok_or(Sealed::Void)?;
    let named = head.state_key.split_once(':').ok_or(Sealed::Void)?;
    decrypted(room, raw, &head, named).await
}

/// Whether the change of the room `event`, which matrix-sdk has decrypted
/// with `info`, is its sender's and of the state it names (ST-2). The SDK has
/// compared what is inside with the packed key.
pub(super) fn is_taken(event: &Raw<AnySyncStateEvent>, info: &EncryptionInfo) -> bool {
    let key: Option<String> = event.get_field("state_key").ok().flatten();
    let kind = kind_of(event);
    let inside = kind.as_deref().zip(key.as_deref());
    kind.as_deref().is_some_and(is_sealed)
        && matches!(reading(by_sender(info), inside, inside), Reading::Taken)
}

/// Whether the key of an event is that of whom the homeserver names as its
/// sender, as far as the account can tell.
fn by_sender(info: &EncryptionInfo) -> bool {
    !matches!(
        info.verification_state,
        VerificationState::Unverified(VerificationLevel::MismatchedSender)
    )
}

/// Decrypts an encrypted state event, whose packed key names `named`.
async fn decrypted(
    room: &Room,
    raw: &Raw<AnySyncStateEvent>,
    head: &Head,
    named: (&str, &str),
) -> Result<Decrypted, Sealed> {
    let refused = |read| {
        tracing::warn!(
            name: log_events::ACCOUNT_ENCRYPTED_STATE_REFUSED,
            reason = refusal(read)
        );
        Err(Sealed::Void)
    };
    if !head.has_content() {
        return Err(Sealed::Void);
    }
    if !is_sealed(named.0) {
        return refused(Reading::StaysPlain);
    }
    let event = raw.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>();
    // Without an answer it is the account's database that failed, not the
    // event.
    let Some(event) = read_own_state(room, event).await else {
        return Err(Sealed::Locked);
    };
    // With the feature that sending needs, the SDK compares what is inside
    // with the packed key too.
    if let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &event.kind {
        match utd_info.reason {
            UnableToDecryptReason::StateKeyVerificationFailed => {
                return refused(Reading::OtherState);
            }
            // As `by_sender` below, where the account reads only what a
            // signed device wrote.
            UnableToDecryptReason::SenderIdentityNotTrusted(
                VerificationLevel::MismatchedSender,
            ) => return refused(reading(false, Some(named), Some(named))),
            _ => {}
        }
    }
    let Some(info) = event.encryption_info() else {
        return Err(Sealed::Locked);
    };
    let inner = event.raw().cast_ref_unchecked::<AnySyncStateEvent>();
    let kind = kind_of(inner);
    let key: Option<String> = inner.get_field("state_key").ok().flatten();
    let inside = kind.as_deref().zip(key.as_deref());
    let read = reading(by_sender(info), Some(named), inside);
    if !matches!(read, Reading::Taken) {
        return refused(read);
    }
    Ok(Decrypted {
        event: inner.clone(),
        info: Arc::clone(info),
    })
}

/// `inner`, which was inside the event `outer`, under its own event ID.
fn under_own_id(inner: &Raw<AnySyncStateEvent>, outer: &str) -> Option<Raw<AnySyncStateEvent>> {
    let mut event: Map<String, Value> = serde_json::from_str(inner.json().get()).ok()?;
    event.insert("event_id".to_owned(), inside_id(outer).into());
    Some(Raw::new(&event).ok()?.cast_unchecked())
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

/// How `room` has its name, topic and picture, and what they are where the
/// encrypted ones count.
async fn told(room: &Room, followed: &Followed, places: &BTreeMap<String, Place>) -> Told {
    let mut marks = [Shown::Nothing; 3];
    let mut values = [None, None, None];
    let shown_of = marks.iter_mut().zip(values.iter_mut());
    for ((mark, value), kind) in shown_of.zip([NAME, TOPIC, AVATAR]) {
        let packed = format!("{kind}:");
        let opened = followed.opened.get(&packed);
        let sealed = opened.map_or(Sealed::Absent, |opened| opened.sealed);
        let plain = match opened {
            Some(_) => places
                .get(&packed)
                .and_then(|place| Head::of(place.plain.as_ref()?)),
            None => held(room, kind, "").await.map(|(head, _)| head),
        };
        let plain = match plain.filter(Head::has_content) {
            None => Plain::Absent,
            Some(plain) if opened.is_some_and(|opened| plain.origin_server_ts > opened.at) => {
                Plain::Newer
            }
            Some(_) => Plain::Older,
        };
        *mark = shown(true, sealed, plain);
        if matches!(*mark, Shown::Sealed | Shown::SealedDespitePlain) {
            let inner = opened.and_then(|opened| Head::of(opened.inner.as_ref()?));
            *value = Some(inner.map_or(Value::Null, |head| head.content));
        }
    }
    let text = |content: Value, field: &str| {
        let text = content.get(field)?.as_str()?;
        (!text.trim().is_empty()).then(|| text.to_owned())
    };
    let [name, topic, avatar] = marks;
    let [name_is, topic_is, avatar_is] = values;
    Told {
        marks: StateMarks {
            name,
            topic,
            avatar,
        },
        name: name_is.and_then(|content| Some(text(content, "name")?.trim().to_owned())),
        topic: topic_is,
        avatar: avatar_is.map(|content| Text(text(content, "url"))),
    }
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
