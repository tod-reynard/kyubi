// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The facts of an event the account's push rules flag, for the desktop
//! notification ([D62](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts);
//! [verification.md §10](../../../docs/verification.md#10-notification-decision)).
//!
//! matrix-sdk hands every event of a sync answer to the client's event
//! handlers, on the sliding-sync path too (`call_sync_response_handlers` in
//! 0.20.1). The actor registers one ([`watch`]) and asks the account's push
//! rules itself, without those for the event's room alone: which of the rest
//! notify there is the room's level's to say (`super::levels`, D500), and
//! matrix-sdk's own notification handlers would hear nothing of a room that
//! another client muted. For each event the level lets through (NL-3) it
//! reports plain facts in [`AccountEvent::Notification`]: the room's
//! key, whether the room is encrypted, whether the actions notify and
//! highlight, the sender's name and the message text, the event and the
//! sender as identities interned for the whole profile ([`ProfileIds`]),
//! the users of the profile's local accounts, and the settings resolved for
//! the event's (account, room) through the room-scope lookups (D54). For a
//! reply in a thread, where the threads module is active in the event's
//! room, it adds the room's `messages.threads.notify` and the thread's subscription
//! from the local store. Nothing here decides whether a notification is shown or what it
//! says: the UI's notifier asks `kyubi_core::notify::decide_notification`.
//!
//! What the task decides on the way is the core's too (NT-10 to NT-16). It
//! passes each event, with its `origin_server_ts`, and each state
//! of the account's room list to `NotifySession::step`, in the order they
//! arrive, and reports an event only when the step says so: a timeline
//! event, heard after a sync of the session has completed, and not more
//! than five minutes older than the session's start, which the task reads
//! off the wall clock once (D65, D69). It passes the room's encryption
//! state to `counts_as_encrypted`, what reading each setting gave to
//! `settings_as_read`, and whether the event is a reply in a thread, with
//! the threads module's activity, to `thread_rules_apply`: the gate's
//! answer for the event's room where a panel shows the room and the gate
//! has resolved it, and the account's answer, which stands in otherwise
//! ([`ThreadsActive`]).
//!
//! For the inbox (D430), the task also reports what the account's own read
//! receipts say, from this device or another ([`AccountEvent::ReadUpTo`]),
//! and which events were deleted ([`AccountEvent::Deleted`]), in the order
//! the sync brought them. What they do to the inbox is the core's
//! (`kyubi_core::inbox`).
//!
//! Where a sync answer left messages of a room out, the task asks for them
//! and reports them like the rest (`account::missed`, D432). That is its only
//! request: every other fact is read from local state, and an event that
//! neither a sync nor that request delivered is not reported.
//!
//! Event IDs, user IDs, names and message text never leave this file
//! except inside [`NotifyFacts`], whose `Debug` prints none of them, and
//! none is logged.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::stream::BoxStream;
use futures_util::{Stream, StreamExt as _};
use kyubi_core::levels::{Level, Matched, lets_through};
use kyubi_core::notify::{
    AsRead, ContentLevel, FlaggedAs, ListState, NotifyReads, NotifySession, NotifySettings, Passed,
    Read as SettingRead, RoomEncryption, SharedEvent, ThreadReply, counts_as_encrypted,
    settings_as_read, thread_rules_apply,
};
use kyubi_core::quiet::QuietHours;
use kyubi_core::thread_rules::ThreadNotify;
use matrix_sdk::deserialized_responses::EncryptionInfo;
use matrix_sdk::event_cache::RedecryptorReport;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType, SyncReceiptEvent};
use matrix_sdk::ruma::events::room::message::{MessageFormat, MessageType};
use matrix_sdk::ruma::events::room::redaction::SyncRoomRedactionEvent;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::room_list_service::State;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};

use super::actor::AccountEvent;
use super::encrypted_state::set_name;
use super::late_keys::{LateKeys, id_of, in_clear, is_encrypted};
use super::levels::{self, Levels};
use super::look::{LookAsk, LookFurther, Looks, is_read, read_by_sending};
use super::missed::{self, Flagged, Found, Gaps, Known, Part};
use super::own_deleted;
use super::own_reads::KeptReceipt;
use super::own_users::ProfileUsers;
use super::quiet::{self, Quiet};
use super::read_together::{self, Part as ReadOf};
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::{Threading, threads};
use crate::log_events;
use crate::storage::AcctId;

/// The settings a notification's facts carry, in the order they are asked.
const KEYS: [&str; 8] = [
    "notifications.messages.enabled",
    "notifications.details.content",
    "notifications.details.images",
    "notifications.details.show_account",
    "notifications.messages.from_own_accounts",
    "messages.threads.notify",
    "notifications.details.show_encrypted_text",
    "notifications.details.show_room",
];

/// One number for each event ID, each room ID and each user, the same for every local
/// account of one profile and never shared across profiles, as NT-3 and
/// NT-4 compare them across accounts. It also holds the users of the
/// profile's local accounts. Its contents are never logged: `Debug` prints
/// only how many it holds.
#[derive(Clone, Default)]
pub struct ProfileIds(Arc<Mutex<IdsInner>>);

#[derive(Default)]
struct IdsInner {
    events: HashMap<OwnedEventId, u64>,
    rooms: HashMap<OwnedRoomId, u64>,
    users: HashMap<OwnedUserId, u64>,
    own: BTreeSet<u64>,
    /// Up to which event each account was marked as having read a room or a
    /// thread for itself only, by its user (D1249).
    alone: HashMap<(OwnedUserId, ReadOf), OwnedEventId>,
    next: u64,
}

impl IdsInner {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn room(&mut self, room: &RoomId) -> u64 {
        if let Some(id) = self.rooms.get(room) {
            return *id;
        }
        let id = self.fresh();
        self.rooms.insert(room.to_owned(), id);
        id
    }
}

impl std::fmt::Debug for ProfileIds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f.debug_struct("ProfileIds")
            .field("events", &inner.events.len())
            .field("rooms", &inner.rooms.len())
            .field("users", &inner.users.len())
            .finish_non_exhaustive()
    }
}

impl ProfileIds {
    /// The account reads `thread` of `room` up to `event` for itself only: what
    /// it has read so is not told to the others (D1249). It is known for as
    /// long as the window is, also to the account's next actor.
    pub fn read_alone(&self, room: &Room, thread: &ReceiptThread, event: &EventId) {
        if let Some(part) = ReadOf::of(room, thread) {
            let of = (room.own_user_id().to_owned(), part);
            self.inner().alone.insert(of, event.to_owned());
        }
    }

    /// Up to which event the account `own` has read `part` for itself only.
    pub(super) fn alone_to(&self, own: &UserId, part: &ReadOf) -> Option<OwnedEventId> {
        let of = (own.to_owned(), part.clone());
        self.inner().alone.get(&of).cloned()
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, IdsInner> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The profile's name for the event `event` of `room`: its room's number
    /// and its own. An event ID alone does not name an event, since a server
    /// can send one ID in two rooms (NT-4).
    #[must_use]
    pub fn event(&self, room: &RoomId, event: &EventId) -> SharedEvent {
        let mut inner = self.inner();
        let room = inner.room(room);
        let id = if let Some(id) = inner.events.get(event) {
            *id
        } else {
            let id = inner.fresh();
            inner.events.insert(event.to_owned(), id);
            id
        };
        SharedEvent { room, id }
    }

    /// The profile's number for a room, the one [`Self::event`] gives its
    /// events.
    #[must_use]
    pub fn room(&self, room: &RoomId) -> u64 {
        self.inner().room(room)
    }

    /// The event the profile's name `event` stands for, if one of the
    /// profile's actors gave it out.
    pub(crate) fn event_id(&self, event: SharedEvent) -> Option<(OwnedRoomId, OwnedEventId)> {
        let inner = self.inner();
        let (room, _) = inner.rooms.iter().find(|(_, id)| **id == event.room)?;
        let (id, _) = inner.events.iter().find(|(_, id)| **id == event.id)?;
        Some((room.clone(), id.clone()))
    }

    /// The profile's number for a user.
    #[must_use]
    pub fn user(&self, user: &UserId) -> u64 {
        let mut inner = self.inner();
        if let Some(id) = inner.users.get(user) {
            return *id;
        }
        let id = inner.fresh();
        inner.users.insert(user.to_owned(), id);
        id
    }

    /// Notes that `user` is a local account's user.
    pub fn add_own(&self, user: &UserId) {
        let id = self.user(user);
        self.inner().own.insert(id);
    }

    /// The users of the profile's local accounts.
    #[must_use]
    pub fn own(&self) -> Vec<u64> {
        self.inner().own.iter().copied().collect()
    }
}

/// The [`ProfileIds`] of each profile, which the account manager hands to
/// the actors it starts.
#[derive(Clone, Debug, Default)]
pub struct ProfileInterners(Arc<Mutex<HashMap<String, ProfileIds>>>);

impl ProfileInterners {
    /// The interner of the profile `name`.
    #[must_use]
    pub fn profile(&self, name: &str) -> ProfileIds {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(name.to_owned())
            .or_default()
            .clone()
    }
}

/// The facts of one event the account's push rules flagged, as
/// `kyubi_core::notify::EventFacts` and the settings read them. `Debug`
/// prints no name or text.
#[derive(Clone, PartialEq, Eq)]
pub struct NotifyFacts {
    /// The event's room, in the account's interner.
    pub room: RoomKey,
    /// The event, in the profile's interner.
    pub event: SharedEvent,
    /// The event's `origin_server_ts`, in milliseconds since the Unix
    /// epoch, or the time it was heard at where that lies ahead of it.
    pub at: u64,
    /// The root of the thread the event replies in, for an account whose
    /// client counts threads apart from their room (`Threading::On`):
    /// where it does not, the room's counts hold the reply.
    pub root: Option<SharedEvent>,
    /// The root of the thread the event replies in, whatever the account's
    /// client does with threads: where the window shows it (D508).
    pub in_thread: Option<SharedEvent>,
    /// Whether the account had read the event before this was sent, on
    /// another device most likely (D433).
    pub read: bool,
    /// The sender, in the profile's interner.
    pub sender: u64,
    /// Whether the event counts as encrypted: it came encrypted, or its room
    /// is not known to be unencrypted.
    pub encrypted: bool,
    /// Whether the push rules and the room's level let the event through
    /// (NL-3). An event they hold back is not reported.
    pub push_notify: bool,
    /// Whether the event would be let through in a room set to mentions and
    /// keywords too.
    pub loud: bool,
    /// Whether the push rules highlight the event, and so a mention or a
    /// keyword as [`everyone`](Self::everyone) has it.
    pub push_highlight: bool,
    /// Whether the event is to everyone in the room (`@room`) and nothing
    /// else in it mentions the user or is a keyword (NL-10). Where that is an
    /// ordinary message, `loud` and `push_highlight` are those of one.
    pub everyone: bool,
    /// For a reply in a thread, where the threads module is active in the
    /// event's room, what the thread rules read.
    pub thread: Option<ThreadReply>,
    /// The sender's display name, or the user ID where there is none.
    pub sender_name: String,
    /// Whether `sender_name` is a display name. Where it is the user ID it
    /// is text to draw only: no label or snapshot carries it (D92).
    pub sender_named: bool,
    /// The name the room was given (`m.room.name`); empty where it has
    /// none. Never the name computed for a room without one, which is the
    /// other person's in a direct chat, or the room's address (D503).
    pub room_name: String,
    /// The message text; empty for an event that carries none.
    pub body: String,
    /// The message's HTML `formatted_body`, for the msgtypes that carry
    /// one, as a timeline row's `RowSource::html`: what the window reads
    /// for a spoiler before it puts `body` in a notification.
    pub html: Option<String>,
    /// The settings resolved for the event's (account, room).
    /// Do-not-disturb is
    /// `false` here: the window's notifier, which keeps it, passes the
    /// core's `dnd_holds` in its place (NT-17).
    pub settings: NotifySettings,
    /// The quiet hours of the event's (account, room) (D341).
    pub hours: QuietHours,
    /// The users of the profile's local accounts.
    pub own: Vec<u64>,
}

impl std::fmt::Debug for NotifyFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyFacts")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("encrypted", &self.encrypted)
            .field("push_notify", &self.push_notify)
            .field("push_highlight", &self.push_highlight)
            .finish_non_exhaustive()
    }
}

/// The part of a room a read receipt is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadPart {
    /// The room with its threads: the receipt names none.
    Whole,
    /// The room without its threads.
    Main,
    /// The thread of this root.
    Thread(SharedEvent),
}

/// Whether the threads module is active, as the gate answered it: for the
/// account, which the threads path sets from the module's account-level
/// resolution (`ThreadCommand::HideThreaded`), and for each room the gate
/// has resolved, which it sets from the module's room resolution and
/// drops when no panel shows the room any more
/// (`ThreadCommand::RoomActive`). `Debug` prints how many rooms it holds.
#[derive(Clone, Default)]
pub struct ThreadsActive(Arc<ThreadsInner>);

#[derive(Default)]
struct ThreadsInner {
    account: AtomicBool,
    rooms: Mutex<HashMap<RoomKey, bool>>,
}

impl std::fmt::Debug for ThreadsActive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThreadsActive")
            .field("account", &self.get())
            .field("rooms", &self.rooms().len())
            .finish()
    }
}

impl ThreadsActive {
    fn rooms(&self) -> std::sync::MutexGuard<'_, HashMap<RoomKey, bool>> {
        self.0
            .rooms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sets the account's answer.
    pub fn set(&self, active: bool) {
        self.0.account.store(active, Ordering::Relaxed);
    }

    /// Reads the account's answer.
    #[must_use]
    pub fn get(&self) -> bool {
        self.0.account.load(Ordering::Relaxed)
    }

    /// Sets the gate's answer for `room`, or drops it with `None`.
    pub fn set_room(&self, room: RoomKey, active: Option<bool>) {
        let mut rooms = self.rooms();
        match active {
            Some(active) => {
                rooms.insert(room, active);
            }
            None => {
                rooms.remove(&room);
            }
        }
    }

    /// The gate's answer for `room`, or `None` where it holds none.
    #[must_use]
    pub fn room(&self, room: RoomKey) -> Option<bool> {
        self.rooms().get(&room).copied()
    }
}

/// What the notification task needs.
pub struct Watch {
    /// The account.
    pub acct: AcctId,
    /// The account's client.
    pub client: Client,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner.
    pub ids: ProfileIds,
    /// The users of the profile's accounts, as the manager keeps them:
    /// known before an account starts and forgotten once it is removed
    /// (bug B268). `None` leaves the accounts whose tasks gave themselves
    /// to `ids`.
    pub own_users: Option<ProfileUsers>,
    /// The room-scope settings route; `None` reads the registered defaults.
    pub lookups: Option<RoomSettingsLookups>,
    /// The levels of the account's rooms.
    pub levels: Levels,
    /// Whether the threads module is active for the account.
    pub threads: ThreadsActive,
    /// The threading support the account's client was built with.
    pub threading: Threading,
    /// The account's timed mutes: a muted room is not looked through for
    /// what waits (D434). `None` has none.
    pub quiet: Option<Quiet>,
    /// The rooms the user wants older unread messages of
    /// (`Command::LookFurther`).
    pub further: mpsc::UnboundedReceiver<LookFurther>,
    /// Where the facts go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
    /// The receipts that are kept on this computer, which no sync brings
    /// (D522).
    pub kept: mpsc::UnboundedReceiver<KeptReceipt>,
    /// Where the deletions go that no sync brought by itself (D1081).
    pub deletions: Option<own_deleted::Hears>,
}

impl Watch {
    /// Whether the profile has other accounts, which could count as read what
    /// this one has read (D1249).
    fn has_others(&self) -> bool {
        self.own_users
            .as_ref()
            .is_none_or(|users| users.read().len() > 1)
    }
}

/// What reaches the notification task, in the order it arrived.
enum Heard {
    /// A sync brought an event.
    Event(Flagged),
    /// The account's room list reported a state.
    State(ListState),
    /// The account's own receipts in a room, from a sync or kept here, each
    /// by the event it names.
    Receipts(Room, Vec<(OwnedEventId, ReceiptThread)>),
    /// An event of a room was deleted.
    Deleted(OwnedRoomId, OwnedEventId),
    /// A sync answer's parts for the joined rooms.
    Parts(Vec<Part>),
}

/// The own read receipts a receipt event holds, public and private.
fn own_receipts(event: &SyncReceiptEvent, own: &UserId) -> Vec<(OwnedEventId, ReceiptThread)> {
    let mut found = Vec::new();
    for (id, receipts) in &event.content.0 {
        for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
            if let Some(receipt) = receipts.get(&kind).and_then(|users| users.get(own)) {
                found.push((id.clone(), receipt.thread.clone()));
            }
        }
    }
    found
}

/// Hands the account's own receipts and the deletions of a sync to the
/// task that reports them.
fn hear_reading(client: &Client, tx: &mpsc::UnboundedSender<Heard>) {
    let receipts = tx.clone();
    client.add_event_handler(move |event: SyncReceiptEvent, room: Room| {
        let own = own_receipts(&event, room.own_user_id());
        if !own.is_empty() {
            let _passed = receipts.send(Heard::Receipts(room, own));
        }
        std::future::ready(())
    });
    let deletions = tx.clone();
    client.add_event_handler(move |event: Raw<SyncRoomRedactionEvent>, room: Room| {
        if let Some(event) = missed::deletes(&room, event.cast_ref_unchecked()) {
            let _passed = deletions.send(Heard::Deleted(room.room_id().to_owned(), event));
        }
        std::future::ready(())
    });
}

/// What one of the account's own receipts says to the inbox: the part of
/// the room it is for and the time of the event it names, as the account's
/// event cache holds it. `None` for an event the cache does not hold and
/// for a thread kind kyubi does not know: nothing then says how far the
/// user has read.
async fn read_up_to(
    keys: &Keys,
    ids: &ProfileIds,
    room: &Room,
    event: &EventId,
    thread: &ReceiptThread,
) -> Option<AccountEvent> {
    let part = match thread {
        ReceiptThread::Unthreaded => ReadPart::Whole,
        ReceiptThread::Main => ReadPart::Main,
        ReceiptThread::Thread(root) => ReadPart::Thread(ids.event(room.room_id(), root)),
        _ => return None,
    };
    let client = room.client();
    let (cache, _keep) = client.event_cache()?.room(room.room_id()).await.ok()?;
    let held = cache.find_event(event).await.ok().flatten()?;
    let at = event_time(held.raw())?;
    Some(AccountEvent::ReadUpTo {
        room: keys.room(room.room_id()),
        part,
        at,
    })
}

/// The state of the SDK's room list as the core names it: the variant of
/// the same name. The state an error or a stop came from is dropped.
#[must_use]
pub fn list_state(state: &State) -> ListState {
    match state {
        State::Init => ListState::Init,
        State::SettingUp => ListState::SettingUp,
        State::Recovering => ListState::Recovering,
        State::Running => ListState::Running,
        State::Error { .. } => ListState::Error,
        State::Terminated { .. } => ListState::Terminated,
    }
}

/// The wall clock's time now in milliseconds since the Unix epoch, as the
/// core's `NotifySession::start` takes it: `None` where the clock stands
/// before the epoch or past what a `u64` holds. It converts and decides
/// nothing: what a session without a start reports is the core's (NT-16).
pub(super) fn now_ms() -> Option<u64> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// A time that a sender's server gave, held back to the time now where it
/// lies ahead. The inbox compares messages with receipts by these times:
/// taken as it is, one message dated years ahead would make every later one
/// count as read. matrix-sdk holds its own back in the same way
/// (`TimelineEvent::timestamp`, 0.20.1).
pub(super) fn not_after_now(at: u64) -> u64 {
    now_ms().map_or(at, |now| at.min(now))
}

/// An event's `origin_server_ts`, [`not_after_now`].
pub(super) fn event_time<T>(raw: &Raw<T>) -> Option<u64> {
    let at = raw.get_field::<u64>("origin_server_ts").ok().flatten()?;
    Some(not_after_now(at))
}

/// An event's `origin_server_ts` in milliseconds since the Unix epoch, as
/// the core's session step takes it: `None` for a value that is no such
/// number (EX-5: reading one field of the event's JSON).
fn sent_at(event: &Raw<AnySyncTimelineEvent>) -> Option<u64> {
    event.get_field::<u64>("origin_server_ts").ok().flatten()
}

/// Registers the account's event handler and returns the task that
/// turns what it hands over into [`AccountEvent::Notification`]s, for a
/// session that starts now: the wall clock is read here, once, before the
/// account's sync starts (NT-16, D65). See [`watch_from`].
pub fn watch(
    watch: Watch,
    states: impl Stream<Item = ListState> + Send + 'static,
) -> impl Future<Output = ()> + Send + 'static {
    watch_from(watch, states, now_ms())
}

/// Registers the account's event handler and returns the task that turns
/// what it hands over into [`AccountEvent::Notification`]s. The handler only
/// passes each event on: the reading happens in the
/// task, outside the sync loop.
///
/// `states` gives the states of the account's room list as they change.
/// They go through the channel the handler writes to, so the core's
/// `NotifySession` hears events and states in the order they arrived, and
/// says which events are reported (NT-10, NT-14). matrix-sdk-ui 0.20.0 sets
/// the list's state after a response's handlers have run
/// (`RoomListService::sync`), so the events of the session's first sync
/// are in the channel before the state that follows it.
///
/// `started` is when the session started, in milliseconds since the Unix
/// epoch, or `None` where the clock gave none. The core's session holds
/// back every event whose `origin_server_ts` is more than five minutes
/// older (NT-16, D69). [`watch`] reads the clock; a test gives the start
/// itself.
pub fn watch_from(
    mut watch: Watch,
    states: impl Stream<Item = ListState> + Send + 'static,
    started: Option<u64>,
) -> impl Future<Output = ()> + Send + 'static {
    let (tx, heard) = mpsc::unbounded_channel::<Heard>();
    let updates = watch.client.subscribe_to_all_room_updates();
    if let Some(own) = watch.client.user_id() {
        watch.ids.add_own(own);
    }
    // An invite's stripped state is no event of these; the core would hold
    // it back (NT-14).
    let heard_of = tx.clone();
    watch.client.add_event_handler(
        move |event: Raw<AnySyncTimelineEvent>, room: Room, info: Option<EncryptionInfo>| {
            let event = Arrived::new(event, info.is_some());
            let _passed = heard_of.send(Heard::Event(Box::new((event, room))));
            std::future::ready(())
        },
    );
    hear_reading(&watch.client, &tx);
    let (_, none) = mpsc::unbounded_channel();
    let mut kept = std::mem::replace(&mut watch.kept, none);
    let read_here = tx.clone();
    let here = async move {
        while let Some((room, event, thread)) = kept.recv().await {
            let read = Heard::Receipts(room, vec![(event, thread)]);
            if read_here.send(read).is_err() {
                break;
            }
        }
    };
    let forward = async move {
        let mut states = std::pin::pin!(states);
        while let Some(state) = states.next().await {
            if tx.send(Heard::State(state)).is_err() {
                break;
            }
        }
    };
    let (ordered, mut rx) = mpsc::unbounded_channel::<Heard>();
    let (gaps_tx, gaps_rx) = mpsc::unbounded_channel();
    let (found_tx, mut found_rx) = mpsc::unbounded_channel::<Found>();
    let mut gaps = Gaps::default();
    let (never, none) = mpsc::unbounded_channel();
    drop(never);
    let mut further = std::mem::replace(&mut watch.further, none);
    let watch = Arc::new(watch);
    let own = watch.client.user_id().map(ToOwned::to_owned);
    let (looks_tx, looks_rx) = mpsc::unbounded_channel();
    let (waits_tx, mut waits_rx) = mpsc::unbounded_channel();
    let looks = Looks::new(Arc::clone(&watch), waits_tx);
    let ask = missed::ask(
        watch.client.clone(),
        gaps.clone(),
        gaps_rx,
        found_tx,
        looks,
        looks_rx,
    );
    let report = async move {
        let mut hearing = Hearing::start(&watch, started);
        let mut decrypted = decryptions(&watch.client);
        // The newest event of each room until the looks start with them.
        let mut newest = Some(HashMap::new());
        while !watch.events.is_closed() {
            let heard = tokio::select! {
                heard = rx.recv() => heard,
                Some(ask) = further.recv() => {
                    let _asked = looks_tx.send(LookAsk::Further(ask));
                    continue;
                }
                Some(found) = found_rx.recv() => {
                    if let Some(hears) = &watch.deletions {
                        for deletion in &found.deletions {
                            hears.hear(&found.room, deletion);
                        }
                    }
                    for event in &found.deleted {
                        let event = watch.ids.event(found.room.room_id(), event);
                        let _sent = watch.events.send(AccountEvent::Deleted(event));
                    }
                    let room = &found.room;
                    for event in found.own {
                        if let Some(read) = read_by_sending(&watch, room, event).await {
                            let _sent = watch.events.send(read);
                        }
                    }
                    for event in found.flagged {
                        hearing.hear(&event, room).await;
                    }
                    for held in gaps.release(room.room_id()) {
                        hearing.hear(&held.0, room).await;
                    }
                    continue;
                }
                Some(waits) = waits_rx.recv() => {
                    hearing.await_key(&waits.room, &waits.event, true).await;
                    continue;
                }
                Some(report) = decrypted.next() => {
                    hearing.decrypted(report).await;
                    continue;
                }
                room = gaps.overdue() => {
                    for held in gaps.release(&room) {
                        hearing.hear(&held.0, &held.1).await;
                    }
                    continue;
                }
            };
            let Some(heard) = heard else { break };
            match heard {
                Heard::Event(event) => {
                    if let Some(event) = gaps.hold(event) {
                        hearing.hear(&event.0, &event.1).await;
                    }
                }
                Heard::State(state) => {
                    hearing.session = hearing.session.step(Passed::State(state), None).session;
                    // The list's second answer has come, which holds the
                    // latest 120 rooms: matrix-sdk-ui 0.20.1 asks for 20
                    // first (`room_list_service::state`).
                    if matches!(state, ListState::Running)
                        && let Some(newest) = newest.take()
                    {
                        let _asked = looks_tx.send(LookAsk::Start(newest));
                    }
                }
                Heard::Receipts(room, receipts) => {
                    for (event, thread) in &receipts {
                        let id = room.room_id();
                        hearing
                            .late
                            .read(id, thread, |late| gaps.is_since(id, event, late));
                        let read = read_up_to(&watch.keys, &watch.ids, &room, event, thread).await;
                        if let Some(read) = read {
                            let _sent = watch.events.send(read);
                        }
                        if !watch.has_others() {
                            continue;
                        }
                        let apart = !matches!(watch.threading, Threading::Off);
                        let there =
                            read_together::read_there(&room, apart, thread, event, &watch.ids)
                                .await;
                        if let Some(there) = there {
                            let _sent = watch.events.send(AccountEvent::ReadThere(there));
                        }
                    }
                }
                Heard::Deleted(room, event) => {
                    hearing.late.deleted(&room, &event);
                    gaps.deleted(&room, &event);
                    let event = watch.ids.event(&room, &event);
                    let _sent = watch.events.send(AccountEvent::Deleted(event));
                }
                Heard::Parts(parts) => {
                    for mut part in parts {
                        let room = watch.client.get_room(&part.room);
                        if let (Some(newest), Some(event)) = (&mut newest, part.newest()) {
                            newest.insert(part.room.clone(), event.clone());
                        }
                        if let Some(room) = &room {
                            for event in std::mem::take(&mut part.own) {
                                if let Some(read) = read_by_sending(&watch, room, event).await {
                                    let _sent = watch.events.send(read);
                                }
                            }
                        }
                        let level = watch.levels.known(&part.room).map(|room| room.level);
                        if let Some(gap) = gaps.hear(&part, room, level, hearing.session) {
                            let _asked = gaps_tx.send(gap);
                        }
                    }
                }
            }
        }
    };
    let order = in_order(own, updates, heard, ordered);
    async move {
        futures_util::future::join5(forward, here, order, ask, report).await;
    }
}

/// matrix-sdk's reports of what it decrypted after its key came late; none
/// where the client keeps no event cache. Reports that were lost read as
/// `Lagging`, which says the same.
fn decryptions(client: &Client) -> BoxStream<'static, RedecryptorReport> {
    match client.event_cache() {
        Some(cache) => cache
            .subscribe_to_decryption_reports()
            .map(|report| report.unwrap_or(RedecryptorReport::Lagging))
            .boxed(),
        None => futures_util::stream::pending().boxed(),
    }
}

/// What the report loop knows of the events it heard.
struct Hearing<'a> {
    watch: &'a Watch,
    session: NotifySession,
    /// The events it asked about. A sync brings some again, as when a room is
    /// opened, and by then the room's level may be another.
    heard: Known,
    /// Those whose key is not here yet.
    late: LateKeys,
}

impl<'a> Hearing<'a> {
    fn start(watch: &'a Watch, started: Option<u64>) -> Self {
        Self {
            watch,
            session: NotifySession::start(started),
            heard: Known::default(),
            late: LateKeys::default(),
        }
    }

    /// Passes an event to the session, and reports its facts where the core's
    /// answer is to and the room's level lets it through. The push rules are
    /// asked after the session, which holds back what the first sync brings,
    /// so that a start asks them about none of it. An event heard before is
    /// passed over.
    async fn hear(&mut self, arrived: &Arrived, room: &Room) {
        let event = &arrived.event;
        if let Some(id) = id_of(event)
            && !self.heard.add(room.room_id(), &id)
        {
            return;
        }
        let stepped = (self.session).step(Passed::Flagged(FlaggedAs::Sync), sent_at(event));
        self.session = stepped.session;
        if !stepped.reports {
            return;
        }
        match self.tell(arrived, room, false).await {
            Told::Done => {}
            Told::Sealed => self.await_key(room, event, true).await,
            Told::NotYet => self.await_key(room, event, false).await,
        }
    }

    /// Reports a message anew once its key is here, `quietly` to the inbox
    /// alone.
    async fn await_key(&mut self, room: &Room, event: &Raw<AnySyncTimelineEvent>, quietly: bool) {
        // The key may have come since the sync that brought the event.
        let clear = match id_of(event) {
            Some(id) => in_clear(room, &id).await,
            None => None,
        };
        match clear {
            Some(clear) => {
                self.tell(&clear, room, quietly).await;
            }
            None => self.late.hold(room, event, quietly),
        }
    }

    /// Asks again about the messages that matrix-sdk has decrypted since.
    async fn decrypted(&mut self, report: RedecryptorReport) {
        let late = match report {
            RedecryptorReport::ResolvedUtds { room_id, events } => {
                self.late.decrypted(&room_id, &events)
            }
            RedecryptorReport::Lagging => self.late.all(),
            RedecryptorReport::BackupAvailable => return,
        };
        for late in late {
            match in_clear(&late.room, &late.event).await {
                Some(clear) => {
                    self.tell(&clear, &late.room, late.quietly).await;
                }
                None => self.late.put_back(late),
            }
        }
    }

    /// Reports an event's facts, if it notifies; `quietly` to the inbox alone.
    async fn tell(&self, arrived: &Arrived, room: &Room, quietly: bool) -> Told {
        match facts(self.watch, arrived, room, sent_at(&arrived.event)).await {
            Ok(mut facts) => {
                if let Some(id) = id_of(&arrived.event) {
                    facts.read = is_read(self.watch, room, &id).await;
                }
                let facts = Box::new(facts);
                let _sent = self.watch.events.send(if quietly {
                    AccountEvent::Unread(facts)
                } else {
                    AccountEvent::Notification(facts)
                });
                if is_encrypted(&arrived.event) {
                    Told::Sealed
                } else {
                    Told::Done
                }
            }
            Err(told) => told,
        }
    }
}

/// An event as the account has it now.
#[derive(Clone)]
pub(super) struct Arrived {
    pub(super) event: Raw<AnySyncTimelineEvent>,
    /// Whether it was sent encrypted, whatever its room's state says.
    came_encrypted: bool,
}

impl Arrived {
    /// `decrypted` says that matrix-sdk decrypted the event. One that is
    /// encrypted still came encrypted too.
    pub(super) fn new(event: Raw<AnySyncTimelineEvent>, decrypted: bool) -> Self {
        Self {
            came_encrypted: decrypted || is_encrypted(&event),
            event,
        }
    }
}

/// What became of asking about an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    /// It was reported, or does not notify.
    Done,
    /// It was reported without its text, for want of its key.
    Sealed,
    /// It is encrypted still, and only what is in it can say.
    NotYet,
}

/// Passes on what the client's handlers hear, with the parts of each sync
/// answer before what the handlers heard of it: matrix-sdk 0.20.1 sends a
/// response's room updates before it calls the handlers
/// (`Client::call_sync_response_handlers`), so what a handler heard has its answer's parts
/// waiting already. Ends when nobody hears it any more.
async fn in_order(
    own: Option<OwnedUserId>,
    mut updates: broadcast::Receiver<RoomUpdates>,
    mut heard: mpsc::UnboundedReceiver<Heard>,
    ordered: mpsc::UnboundedSender<Heard>,
) {
    use broadcast::error::{RecvError, TryRecvError};
    loop {
        let next = tokio::select! {
            biased;
            update = updates.recv() => match update {
                Ok(update) => Heard::Parts(missed::parts(update, own.as_deref())),
                // Parts that were dropped are not asked about.
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            next = heard.recv() => {
                let Some(next) = next else { break };
                loop {
                    match updates.try_recv() {
                        Ok(update) => {
                            let parts = missed::parts(update, own.as_deref());
                            let _passed = ordered.send(Heard::Parts(parts));
                        }
                        Err(TryRecvError::Lagged(_)) => {}
                        Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                    }
                }
                next
            }
        };
        if ordered.send(next).is_err() {
            break;
        }
    }
}

/// The event's own facts, read from the event alone.
struct Read {
    event: OwnedEventId,
    sender: OwnedUserId,
    body: String,
    html: Option<String>,
}

/// Reads an event.
fn read(raw: &Raw<AnySyncTimelineEvent>) -> Option<Read> {
    let event = raw.deserialize().ok()?;
    let (body, html) = match &event {
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        )) => (
            message.content.body().to_owned(),
            html_body(&message.content.msgtype),
        ),
        _ => (String::new(), None),
    };
    Some(Read {
        event: event.event_id().to_owned(),
        sender: event.sender().to_owned(),
        body,
        html,
    })
}

/// The root of the thread `event` replies in, whatever its type: a sticker,
/// a poll's start and an event that does not decrypt carry the relation as
/// a message does, the last in the clear on `m.room.encrypted` (bug B267).
pub(super) fn thread_root(event: &Raw<AnySyncTimelineEvent>) -> Option<OwnedEventId> {
    let content = event.get_field::<Value>("content").ok()??;
    let relates = content.get("m.relates_to")?;
    if relates.get("rel_type")?.as_str()? != "m.thread" {
        return None;
    }
    OwnedEventId::try_from(relates.get("event_id")?.as_str()?).ok()
}

/// A message's HTML `formatted_body`, for every msgtype that carries one:
/// a text, notice or emote's, and a media message's caption (audio, file,
/// image, video), whose `body` is the caption a notification shows: what
/// `rows::html_body` and `rows::caption_html` read of a row together. The
/// window reads it only for a spoiler. The key pool reads it too, of what
/// another account decrypted (`PooledContent::of`).
pub(crate) fn html_body(msgtype: &MessageType) -> Option<String> {
    let formatted = match msgtype {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Notice(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        MessageType::Audio(content) => content.formatted.as_ref(),
        MessageType::File(content) => content.formatted.as_ref(),
        MessageType::Image(content) => content.formatted.as_ref(),
        MessageType::Video(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    (formatted.format == MessageFormat::Html).then(|| formatted.body.clone())
}

/// What reading a boolean setting gave: its value, or a failed read.
fn flag(value: Option<&Value>) -> SettingRead<bool> {
    value
        .and_then(Value::as_bool)
        .map_or(SettingRead::Failed, SettingRead::Value)
}

/// What reading each setting gave, as the core's `settings_as_read` takes
/// it (NT-12), from a lookup's answer in [`KEYS`]' order. This converts
/// and picks no default:
///
/// - without a settings route (`Reads::NoRoute`) every setting is absent;
/// - where nothing serves the lookups any more (`Reads::Gone`) every read
///   failed;
/// - in an answer, a `notifications.*` value that is missing, or is none
///   the setting has, is a failed read. `messages.threads.notify` is registered by
///   the threads module alone, and the lookup does not say why a key has
///   no value: with no value it is absent, and with a value that is none
///   of its three it is a failed read.
fn reads(answer: &Reads<'_>) -> NotifyReads {
    let values = match answer {
        Reads::NoRoute => {
            return NotifyReads {
                enabled: SettingRead::Absent,
                content: SettingRead::Absent,
                images: SettingRead::Absent,
                show_account: SettingRead::Absent,
                from_own_accounts: SettingRead::Absent,
                threads_notify: SettingRead::Absent,
                encrypted_text: SettingRead::Absent,
                show_room: SettingRead::Absent,
            };
        }
        Reads::Gone => {
            return NotifyReads {
                enabled: SettingRead::Failed,
                content: SettingRead::Failed,
                images: SettingRead::Failed,
                show_account: SettingRead::Failed,
                from_own_accounts: SettingRead::Failed,
                threads_notify: SettingRead::Failed,
                encrypted_text: SettingRead::Failed,
                show_room: SettingRead::Failed,
            };
        }
        Reads::Answered(values) => values,
    };
    let value = |at: usize| values.get(at).and_then(Option::as_ref);
    NotifyReads {
        enabled: flag(value(0)),
        content: match value(1).and_then(Value::as_str) {
            Some("generic") => SettingRead::Value(ContentLevel::Generic),
            Some("sender") => SettingRead::Value(ContentLevel::Sender),
            Some("full") => SettingRead::Value(ContentLevel::Full),
            _ => SettingRead::Failed,
        },
        images: flag(value(2)),
        show_account: flag(value(3)),
        from_own_accounts: flag(value(4)),
        threads_notify: match value(5) {
            None => SettingRead::Absent,
            Some(value) => match value.as_str() {
                Some("subscribed") => SettingRead::Value(ThreadNotify::Subscribed),
                Some("all") => SettingRead::Value(ThreadNotify::All),
                Some("mentions") => SettingRead::Value(ThreadNotify::Mentions),
                _ => SettingRead::Failed,
            },
        },
        encrypted_text: flag(value(6)),
        show_room: flag(value(7)),
    }
}

/// What became of asking the settings of an event's (account, room).
enum Reads<'a> {
    /// The actor has no settings route.
    NoRoute,
    /// Nothing serves the lookups any more.
    Gone,
    /// The lookup's answer, in [`KEYS`]' order, then the quiet hours'.
    Answered(&'a [Option<Value>]),
}

/// The settings of an (account, room), as read.
pub(super) struct SettingsRead {
    /// The notification settings and `messages.threads.notify` (NT-12).
    pub(super) as_read: AsRead,
    /// The quiet hours (D341).
    pub(super) hours: QuietHours,
}

/// The settings that notifications of `room` are decided with, or the
/// written-out reason why there are none. What reading each gave counts as
/// is the core's answer (NT-12): none where a read failed. The quiet hours are read with them, and one
/// that cannot be read gives none as well (D341). The actor has no state
/// of "do not disturb" and passes `false`: the window's notifier asks the
/// core's `dnd_holds` (NT-17).
pub(super) async fn settings_of(
    client: &Client,
    acct: AcctId,
    lookups: Option<&RoomSettingsLookups>,
    room: &Room,
) -> Result<SettingsRead, &'static str> {
    let inputs = room_settings::read_inputs(client, room).await;
    let answered = match lookups {
        Some(lookups) => {
            let keys: Vec<String> = KEYS
                .iter()
                .chain(&quiet::KEYS)
                .map(|k| (*k).to_owned())
                .collect();
            Some(lookups.ask(&acct.to_string(), &inputs, &keys).await)
        }
        None => None,
    };
    let answer = match &answered {
        None => Reads::NoRoute,
        Some(None) => Reads::Gone,
        Some(Some(values)) => Reads::Answered(values),
    };
    let hours = match &answer {
        Reads::NoRoute => Some(quiet::OFF),
        Reads::Gone => None,
        Reads::Answered(values) => values.get(KEYS.len()..).and_then(quiet::hours),
    };
    settings_as_read(reads(&answer), false)
        .zip(hours)
        .map(|(as_read, hours)| SettingsRead { as_read, hours })
        .ok_or(match answer {
            Reads::Gone => "settings_gone",
            Reads::NoRoute | Reads::Answered(_) => "setting_unread",
        })
}

/// What the client knows of `room`'s encryption, as it is: what an unknown
/// state counts as is the core's answer (NT-11, EG-30).
pub(super) fn encryption(room: &Room) -> RoomEncryption {
    let state = room.encryption_state();
    if state.is_unknown() {
        RoomEncryption::Unknown
    } else if state.is_encrypted() {
        RoomEncryption::Encrypted
    } else {
        RoomEncryption::NotEncrypted
    }
}

/// The facts of one notification, or why it is not reported: an event that
/// the push rules or the room's level leave out (NL-3) or that does not
/// parse, or settings the core gives none for. One that is still encrypted
/// is not left out for good where the level would let a mention through.
pub(super) async fn facts(
    watch: &Watch,
    arrived: &Arrived,
    room: &Room,
    sent: Option<u64>,
) -> Result<NotifyFacts, Told> {
    let event = &arrived.event;
    let key = watch.keys.room(room.room_id());
    let matches = levels::matches(room, event).await.ok_or(Told::Done)?;
    let root = thread_root(event);
    // Whether the event is put to the thread rules is the core's answer
    // (NT-13), from the gate's answer for the room where it holds one and
    // the threads module's answer for the account.
    let applies = thread_rules_apply(root.is_some(), watch.threads.room(key), watch.threads.get());
    if matches.left_out() {
        return Err(Told::Done);
    }
    let Some(level) = watch.levels.of(room).await else {
        let reason = "level_unread";
        tracing::warn!(name: log_events::ACCOUNT_NOTIFICATION_SKIPPED, reason);
        return Err(Told::Done);
    };
    // What a message to everyone counts as here (D506).
    let (counts, everyone) = matches.weighed(watch.levels.mentions(room).await);
    let push_notify = lets_through(level.level, counts.matched(), applies);
    if !push_notify {
        let a_mention_would = lets_through(level.level, Matched::Loud, applies);
        return Err(if a_mention_would && is_encrypted(event) {
            Told::NotYet
        } else {
            Told::Done
        });
    }
    let read = read(event).ok_or(Told::Done)?;
    let encrypted = counts_as_encrypted(encryption(room), arrived.came_encrypted);
    let SettingsRead {
        as_read: AsRead {
            settings,
            threads_notify: mode,
        },
        hours,
    } = match settings_of(&watch.client, watch.acct, watch.lookups.as_ref(), room).await {
        Ok(read) => read,
        Err(reason) => {
            tracing::warn!(name: log_events::ACCOUNT_NOTIFICATION_SKIPPED, reason);
            return Err(Told::Done);
        }
    };
    let thread = match &root {
        Some(root) if applies => Some(ThreadReply {
            mode,
            subscription: threads::subscription_of(&watch.client, room.room_id(), root).await,
        }),
        _ => None,
    };
    let (sender_name, sender_named) = match room.get_member_no_sync(&read.sender).await {
        Ok(Some(member)) => (member.name().to_owned(), member.display_name().is_some()),
        _ => (read.sender.to_string(), false),
    };
    Ok(NotifyFacts {
        room: key,
        event: watch.ids.event(room.room_id(), &read.event),
        at: sent.map_or(0, not_after_now),
        root: match (watch.threading, &root) {
            (Threading::On { .. }, Some(root)) => Some(watch.ids.event(room.room_id(), root)),
            _ => None,
        },
        in_thread: root.map(|root| watch.ids.event(room.room_id(), &root)),
        read: false,
        sender: watch.ids.user(&read.sender),
        encrypted,
        push_notify,
        loud: lets_through(Level::Mentions, counts.matched(), applies),
        push_highlight: counts.highlight,
        everyone,
        thread,
        sender_name,
        sender_named,
        room_name: set_name(&watch.keys, room).unwrap_or_default(),
        body: read.body,
        html: read.html,
        settings,
        hours,
        own: watch.own_users.as_ref().map_or_else(
            || watch.ids.own(),
            |own| own.read().iter().map(|u| watch.ids.user(u)).collect(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::{
        FormattedBody, ImageMessageEventContent, MessageType, TextMessageEventContent,
    };

    use matrix_sdk::ruma::serde::Raw;
    use serde_json::json;

    use super::{html_body, thread_root};

    /// Bug B267: the root of a thread reply is read from an event of any
    /// type, and only from a thread's relation.
    #[test]
    fn the_thread_of_a_reply_is_read_whatever_its_type() {
        let root = |kind: &str, relation: &str| {
            let event = json!({
                "type": kind,
                "content": {
                    "m.relates_to": { "rel_type": relation, "event_id": "$root:hs.test" },
                },
            });
            thread_root(&Raw::from_json_string(event.to_string()).expect("an event"))
                .map(|id| id.to_string())
        };
        for kind in [
            "m.room.message",
            "m.sticker",
            "org.matrix.msc3381.poll.start",
            "m.room.encrypted",
        ] {
            assert_eq!(root(kind, "m.thread").as_deref(), Some("$root:hs.test"));
            assert_eq!(root(kind, "m.reference"), None);
        }
    }

    /// A media message's formatted caption is read as a text message's
    /// formatted body is, so a spoiler in either keeps its `body` out of a
    /// notification; a message with no HTML body has none.
    #[test]
    fn a_caption_s_formatted_body_is_read_as_a_message_s() {
        let html = "<span data-mx-spoiler>the end</span>";
        let text = MessageType::Text(TextMessageEventContent::html("the end", html));
        assert_eq!(html_body(&text).as_deref(), Some(html));
        let mut image =
            ImageMessageEventContent::plain("the end".to_owned(), "mxc://example.org/a".into());
        image.filename = Some("a.png".to_owned());
        image.formatted = Some(FormattedBody::html(html));
        assert_eq!(html_body(&MessageType::Image(image)).as_deref(), Some(html));
        let plain = MessageType::Text(TextMessageEventContent::plain("the end"));
        assert_eq!(html_body(&plain), None);
    }
}
