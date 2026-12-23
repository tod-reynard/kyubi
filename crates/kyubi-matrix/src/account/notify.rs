// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The facts of an event the account's push rules flag, for the desktop
//! notification ([D62](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts);
//! [verification.md §10](../../../docs/verification.md#10-notification-decision)).
//!
//! matrix-sdk runs the account's push rules over each sync response, on
//! the sliding-sync path too (`call_sync_response_handlers` in 0.20.0), and
//! hands every event they flag to the client's notification handlers with
//! the rule's actions. The actor registers one ([`watch`]). For each event
//! it reports plain facts in [`AccountEvent::Notification`]: the room's
//! key, whether the room is encrypted, whether the actions notify and
//! highlight, the sender's name and the message text, the event and the
//! sender as identities interned for the whole profile ([`ProfileIds`]),
//! the users of the profile's local accounts, and the settings resolved for
//! the event's (account, room) through the room-scope lookups (D54). For a
//! reply in a thread, where the threads module is active in the event's
//! room, it adds the room's `threads.notify` and the thread's subscription
//! from the local store. Nothing here decides whether a notification is shown or what it
//! says: the UI's notifier asks `kyubi_core::notify::decide_notification`.
//!
//! What the task decides on the way is the core's too (NT-10 to NT-16). It
//! passes each flagged event, with its `origin_server_ts`, and each state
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
//! An event that no sync of the account delivered is not reported, and
//! nothing is requested: every fact is read from local state.
//!
//! Event IDs, user IDs, names and message text never leave this file
//! except inside [`NotifyFacts`], whose `Debug` prints none of them, and
//! none is logged.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::{Stream, StreamExt as _};
use kyubi_core::notify::{
    AsRead, ContentLevel, FlaggedAs, ListState, NotifyReads, NotifySession, NotifySettings, Passed,
    Read as SettingRead, RoomEncryption, SharedEvent, ThreadReply, counts_as_encrypted,
    muted_as_read, settings_as_read, thread_rules_apply,
};
use kyubi_core::quiet::QuietHours;
use kyubi_core::thread_rules::ThreadNotify;
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedTimelineEvent;
use matrix_sdk::ruma::events::room::message::{MessageFormat, MessageType};
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::push::Action;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::sync::Notification;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::room_list_service::State;
use serde_json::Value;
use tokio::sync::mpsc;

use super::actor::AccountEvent;
use super::own_users::ProfileUsers;
use super::quiet;
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::threads;
use crate::log_events;
use crate::storage::AcctId;

/// The settings a notification's facts carry, in the order they are asked.
/// `notifications.muted` is the account's mute (D66), an account-scope
/// setting the room-scope lookup resolves like the others.
const KEYS: [&str; 7] = [
    "notifications.enabled",
    "notifications.content",
    "notifications.images",
    "notifications.show_account",
    "notifications.from_own_accounts",
    "threads.notify",
    "notifications.muted",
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
    next: u64,
}

impl IdsInner {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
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
        let room = if let Some(id) = inner.rooms.get(room) {
            *id
        } else {
            let id = inner.fresh();
            inner.rooms.insert(room.to_owned(), id);
            id
        };
        let id = if let Some(id) = inner.events.get(event) {
            *id
        } else {
            let id = inner.fresh();
            inner.events.insert(event.to_owned(), id);
            id
        };
        SharedEvent { room, id }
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
    /// The sender, in the profile's interner.
    pub sender: u64,
    /// Whether the room is encrypted; a room whose state is not known
    /// counts as encrypted.
    pub encrypted: bool,
    /// Whether the push rules' actions notify.
    pub push_notify: bool,
    /// Whether they highlight the event.
    pub push_highlight: bool,
    /// For a reply in a thread, where the threads module is active in the
    /// event's room, what the thread rules read.
    pub thread: Option<ThreadReply>,
    /// The sender's display name, or the user ID where there is none.
    pub sender_name: String,
    /// The message text; empty for an event that carries none.
    pub body: String,
    /// The message's HTML `formatted_body`, for the msgtypes that carry
    /// one, as a timeline row's `RowSource::html`: what the window reads
    /// for a spoiler before it puts `body` in a notification.
    pub html: Option<String>,
    /// The settings resolved for the event's (account, room), with the
    /// account's mute (`notifications.muted`, D66). Do-not-disturb is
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
    /// Whether the threads module is active for the account.
    pub threads: ThreadsActive,
    /// Where the facts go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
}

/// What reaches the notification task, in the order it arrived.
enum Heard {
    /// The push rules flagged an event.
    Flagged(Box<(Notification, Room)>),
    /// The account's room list reported a state.
    State(ListState),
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

/// How the push rules' event was handed over, as the core names it: the
/// variant of the same name.
fn flagged_as(event: &RawAnySyncOrStrippedTimelineEvent) -> FlaggedAs {
    match event {
        RawAnySyncOrStrippedTimelineEvent::Sync(_) => FlaggedAs::Sync,
        RawAnySyncOrStrippedTimelineEvent::Stripped(_) => FlaggedAs::Stripped,
    }
}

/// The wall clock's time now in milliseconds since the Unix epoch, as the
/// core's `NotifySession::start` takes it: `None` where the clock stands
/// before the epoch or past what a `u64` holds. It converts and decides
/// nothing: what a session without a start reports is the core's (NT-16).
fn now_ms() -> Option<u64> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// A flagged event's `origin_server_ts` in milliseconds since the Unix
/// epoch, as the core's session step takes it: `None` for an invite's
/// stripped state, which has none, and for a value that is no such number
/// (EX-5: reading one field of the event's JSON).
fn sent_at(event: &RawAnySyncOrStrippedTimelineEvent) -> Option<u64> {
    match event {
        RawAnySyncOrStrippedTimelineEvent::Sync(raw) => {
            raw.get_field::<u64>("origin_server_ts").ok().flatten()
        }
        RawAnySyncOrStrippedTimelineEvent::Stripped(_) => None,
    }
}

/// Registers the account's notification handler and returns the task that
/// turns what it hands over into [`AccountEvent::Notification`]s, for a
/// session that starts now: the wall clock is read here, once, before the
/// account's sync starts (NT-16, D65). See [`watch_from`].
pub async fn watch(
    watch: Watch,
    states: impl Stream<Item = ListState> + Send + 'static,
) -> impl Future<Output = ()> + Send + 'static {
    watch_from(watch, states, now_ms()).await
}

/// Registers the account's notification handler and returns the task that
/// turns what it hands over into [`AccountEvent::Notification`]s. The
/// handler only passes each notification on: the reading happens in the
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
pub async fn watch_from(
    watch: Watch,
    states: impl Stream<Item = ListState> + Send + 'static,
    started: Option<u64>,
) -> impl Future<Output = ()> + Send + 'static {
    let (tx, mut rx) = mpsc::unbounded_channel::<Heard>();
    if let Some(own) = watch.client.user_id() {
        watch.ids.add_own(own);
    }
    let flagged = tx.clone();
    watch
        .client
        .register_notification_handler(move |notification, room, _client| {
            let _passed = flagged.send(Heard::Flagged(Box::new((notification, room))));
            std::future::ready(())
        })
        .await;
    let forward = async move {
        let mut states = std::pin::pin!(states);
        while let Some(state) = states.next().await {
            if tx.send(Heard::State(state)).is_err() {
                break;
            }
        }
    };
    let report = async move {
        let mut session = NotifySession::start(started);
        while let Some(heard) = rx.recv().await {
            let (passed, sent, flagged) = match heard {
                Heard::Flagged(flagged) => (
                    Passed::Flagged(flagged_as(&flagged.0.event)),
                    sent_at(&flagged.0.event),
                    Some(flagged),
                ),
                Heard::State(state) => (Passed::State(state), None, None),
            };
            // Whether the event is reported is the core's answer.
            let stepped = session.step(passed, sent);
            session = stepped.session;
            let Some(flagged) = flagged.filter(|_| stepped.reports) else {
                continue;
            };
            let (notification, room) = *flagged;
            let Some(facts) = facts(&watch, &notification, &room).await else {
                continue;
            };
            if watch
                .events
                .send(AccountEvent::Notification(Box::new(facts)))
                .is_err()
            {
                break;
            }
        }
    };
    async move {
        futures_util::future::join(forward, report).await;
    }
}

/// The event's own facts, read from the event alone.
struct Read {
    event: OwnedEventId,
    sender: OwnedUserId,
    body: String,
    html: Option<String>,
    thread_root: Option<OwnedEventId>,
}

/// Reads an event as the push rules received it. An invite's stripped
/// state has no event ID; the core's session step reports none (NT-14),
/// so none reaches here.
fn read(event: &RawAnySyncOrStrippedTimelineEvent) -> Option<Read> {
    let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = event else {
        return None;
    };
    let thread_root = thread_root(raw);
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
        thread_root,
    })
}

/// The root of the thread `event` replies in, whatever its type: a sticker,
/// a poll's start and an event that does not decrypt carry the relation as
/// a message does, the last in the clear on `m.room.encrypted` (bug B267).
fn thread_root(event: &Raw<AnySyncTimelineEvent>) -> Option<OwnedEventId> {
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
/// window reads it only for a spoiler.
fn html_body(msgtype: &MessageType) -> Option<String> {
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
///   the setting has, is a failed read. `threads.notify` is registered by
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
        // TODO (TODO.md, "The owner's answers of 2026-12-12 in the core and
        // the shell"): `notifications.show_encrypted_text` and
        // `notifications.show_room` are not in the lookup yet, so each is
        // absent here and takes its default (NT-23).
        encrypted_text: SettingRead::Absent,
        show_room: SettingRead::Absent,
    }
}

/// What reading `notifications.muted` gave, as the core's `muted_as_read`
/// takes it (NT-20), from a lookup's answer in [`KEYS`]' order. Like
/// [`reads`], this converts and picks nothing: without a settings route the
/// setting is absent; where nothing serves the lookups any more, or the
/// value is missing or no boolean, the read failed. What each counts as is
/// the core's.
fn muted_read(answer: &Reads<'_>) -> SettingRead<bool> {
    match answer {
        Reads::NoRoute => SettingRead::Absent,
        Reads::Gone => SettingRead::Failed,
        Reads::Answered(values) => flag(values.get(6).and_then(Option::as_ref)),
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
    /// The notification settings and `threads.notify` (NT-12).
    pub(super) as_read: AsRead,
    /// The quiet hours (D341).
    pub(super) hours: QuietHours,
}

/// The settings that notifications of `room` are decided with, or the
/// written-out reason why there are none. What reading each gave counts as
/// is the core's answer (NT-12): none where a read failed. The account's
/// mute is `notifications.muted` (D66), and what reading it gave counts as
/// is the core's too (NT-20). The quiet hours are read with them, and one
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
    muted_as_read(muted_read(&answer))
        .and_then(|muted| settings_as_read(reads(&answer), muted, false))
        .zip(hours)
        .map(|(as_read, hours)| SettingsRead { as_read, hours })
        .ok_or(match answer {
            Reads::Gone => "settings_gone",
            Reads::NoRoute | Reads::Answered(_) => "setting_unread",
        })
}

/// The facts of one notification, or `None` when it is not reported: an
/// event that does not parse, or settings the core gives none for.
async fn facts(watch: &Watch, notification: &Notification, room: &Room) -> Option<NotifyFacts> {
    let read = read(&notification.event)?;
    // What the client knows of the room's encryption, as it is: what an
    // unknown state counts as is the core's answer (NT-11).
    let state = room.encryption_state();
    let encrypted = counts_as_encrypted(if state.is_unknown() {
        RoomEncryption::Unknown
    } else if state.is_encrypted() {
        RoomEncryption::Encrypted
    } else {
        RoomEncryption::NotEncrypted
    });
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
            return None;
        }
    };
    let key = watch.keys.room(room.room_id());
    // Whether the event is put to the thread rules is the core's answer
    // (NT-13), from the gate's answer for the room where it holds one and
    // the threads module's answer for the account.
    let applies = thread_rules_apply(
        read.thread_root.is_some(),
        watch.threads.room(key),
        watch.threads.get(),
    );
    let thread = match &read.thread_root {
        Some(root) if applies => Some(ThreadReply {
            mode,
            subscription: threads::subscription_of(&watch.client, room.room_id(), root).await,
        }),
        _ => None,
    };
    let sender_name = match room.get_member_no_sync(&read.sender).await {
        Ok(Some(member)) => member.name().to_owned(),
        _ => read.sender.to_string(),
    };
    Some(NotifyFacts {
        room: key,
        event: watch.ids.event(room.room_id(), &read.event),
        sender: watch.ids.user(&read.sender),
        encrypted,
        push_notify: notification.actions.iter().any(Action::should_notify),
        push_highlight: notification.actions.iter().any(Action::is_highlight),
        thread,
        sender_name,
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
