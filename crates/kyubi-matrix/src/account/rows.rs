// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kyubi-owned values an account actor sends to the UI: room-list
//! entries and timeline rows (glossary: *entry*, *row*). matrix-sdk-ui's
//! items cannot be built outside the SDK, so the actor converts each one
//! here and views, renderers and test fakes see only these types
//! ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
//!
//! No room ID, user ID or event ID crosses to the UI as a field: each is
//! interned to a per-process integer key ([`RoomKey`], [`UserKey`],
//! [`RowKey`]), which is also what accessibility IDs and automation aliases
//! use. The display strings a view must show (a room's name, a sender's
//! name, a message's text) are carried as text; snapshots redact them.
//!
//! One exception carries identifiers on purpose: an event row's
//! [`RowSource`], the event's JSON as the server sent it, which holds its
//! sender and event ID. A feature module's renderer parses it, and view
//! source shows it ([features-and-mscs.md, Renderer registry](../../../../docs/features-and-mscs.md#renderer-registry)).
//! It is never in a row's `Debug` output, a label, a snapshot or a log.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kyubi_core::key_pool::{PoolResult, RowStanding, row_standing};
use matrix_sdk::QueueWedgeError;
use matrix_sdk::ruma::events::room::message::{MessageFormat, MessageType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk_ui::room_list_service::RoomListItem;
use matrix_sdk_ui::spaces::SpaceRoom;
use matrix_sdk_ui::timeline::{
    AnyOtherStateEventContentChange, EventSendState, EventTimelineItem, MsgLikeKind,
    TimelineDetails, TimelineEventShieldState, TimelineItem, TimelineItemContent,
};

use super::polls::PollRelations;
use super::threads::{ThreadInfo, ThreadKey};
use crate::key_pool::PooledContent;
use crate::storage::AcctId;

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
    /// The room's unread highlights as the account's client counts them
    /// from its read receipts (the SDK's `num_unread_mentions`), which,
    /// unlike the server's count, covers encrypted rooms.
    pub highlights: u64,
    /// The room's unread messages, counted the same way
    /// (`num_unread_messages`).
    pub messages: u64,
    /// The room's unread notifying messages, counted the same way
    /// (`num_unread_notifications`).
    pub notifications: u64,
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
    /// A local echo whose send failed, and why.
    Failed(SendFailure),
}

/// Why a local echo's send failed, as the SDK's send queue classifies the
/// error (matrix-sdk 0.20.0's `QueueWedgeError`, from `&matrix_sdk::Error`).
/// It carries no identifier: the users and devices the SDK names are left
/// out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendFailure {
    /// This device is not signed by the account's cross-signing identity,
    /// or the account has none. Under `IdentityBasedStrategy` (MSC4153,
    /// `encryption.send_to = cross-signed-devices`) the SDK refuses to
    /// encrypt from it (`SendingFromUnverifiedDevice`,
    /// `CrossSigningNotSetup`) until it is verified with another device,
    /// recovered with the recovery key, or the identity is reset
    /// (accounts-and-crypto.md, Cross-signing bootstrap).
    UnverifiedDevice,
    /// A user this account had verified has a new identity.
    IdentityChanged,
    /// A user this account had verified has a device their identity did
    /// not sign.
    InsecureDevices,
    /// The server rejected the session's access token.
    SignedOut,
    /// Any other error.
    Other,
}

impl SendFailure {
    /// What the row says about it, after "not sent".
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::UnverifiedDevice => {
                "this device is not verified: verify it with another device or the recovery key"
            }
            Self::IdentityChanged => "a verified user's identity changed",
            Self::InsecureDevices => "a verified user has an unverified device",
            Self::SignedOut => "the account was signed out",
            Self::Other => "the server or the connection refused it",
        }
    }

    /// The failure's name in a snapshot.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UnverifiedDevice => "unverified_device",
            Self::IdentityChanged => "identity_changed",
            Self::InsecureDevices => "insecure_devices",
            Self::SignedOut => "signed_out",
            Self::Other => "other",
        }
    }

    /// The failure of a send the SDK's send queue reports with `error`.
    fn of(error: &matrix_sdk::Error) -> Self {
        match QueueWedgeError::from(error) {
            QueueWedgeError::CrossVerificationRequired => Self::UnverifiedDevice,
            QueueWedgeError::IdentityViolations { .. } => Self::IdentityChanged,
            QueueWedgeError::InsecureDevices { .. } => Self::InsecureDevices,
            QueueWedgeError::ExpiredAccessToken => Self::SignedOut,
            _ => Self::Other,
        }
    }
}

/// A kind of content the SDK understands and the core timeline has no
/// renderer for: what a feature module may claim with a renderer key of
/// the `Content` slot
/// ([features-and-mscs.md, Renderer registry](../../../../docs/features-and-mscs.md#renderer-registry)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentKind {
    /// matrix-sdk-ui's `MsgLikeKind::Poll`.
    Poll,
    /// matrix-sdk-ui's `MsgLikeKind::LiveLocation`.
    LiveLocation,
    /// matrix-sdk-ui's `MsgLikeKind::Sticker`.
    Sticker,
    /// matrix-sdk-ui's `TimelineItemContent::CallInvite`.
    CallInvite,
    /// matrix-sdk-ui's `TimelineItemContent::RtcNotification`.
    RtcNotification,
}

impl ContentKind {
    /// The kind's name: the name of its renderer key, as the registry and
    /// `kyubi_core::renderer::renderer_key` compare it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Poll => "poll",
            Self::LiveLocation => "live_location",
            Self::Sticker => "sticker",
            Self::CallInvite => "call_invite",
            Self::RtcNotification => "rtc_notification",
        }
    }
}

/// What a row shows.
#[derive(Clone, PartialEq, Eq)]
pub enum RowContent {
    /// A message with a text body (`m.text`, `m.notice`, `m.emote` and the
    /// other msgtypes the SDK knows, by their fallback body).
    Message {
        /// The body text.
        body: String,
    },
    /// An encrypted event the account could not decrypt, and that the key
    /// pool does not show.
    Undecryptable,
    /// Any other event the core timeline draws itself: membership, profile
    /// changes, the state types the SDK has a case for, redactions.
    Other,
    /// A day divider, the read marker or the start of the timeline.
    Virtual,
    /// Content the SDK understands that the core timeline has no renderer
    /// for. A module's renderer draws it, or the generic fallback.
    Typed {
        /// The kind.
        kind: ContentKind,
    },
    /// A message-like event that keeps only its type (the SDK's
    /// `MsgLikeKind::Other`).
    OtherMessageLike {
        /// The event type, from the wire.
        event_type: String,
    },
    /// A state event that keeps only its type (the SDK's `OtherState` of a
    /// type it has no case for).
    OtherState {
        /// The event type, from the wire.
        event_type: String,
    },
    /// An `m.room.message` whose `msgtype` the SDK does not know.
    UnknownMsgType {
        /// The `msgtype`, from the wire.
        msgtype: String,
        /// Its `body`.
        body: String,
    },
}

impl RowContent {
    /// Whether a module's renderer or the generic fallback draws the row,
    /// rather than the core timeline.
    pub fn is_dispatched(&self) -> bool {
        matches!(
            self,
            Self::Typed { .. }
                | Self::OtherMessageLike { .. }
                | Self::OtherState { .. }
                | Self::UnknownMsgType { .. }
        )
    }
}

/// What the actor extracted of an event's content for the generic
/// fallback: parsing, which stays in the shell
/// ([features-and-mscs.md, The generic fallback](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
/// `kyubi_core::renderer::fallback_row` decides from it which row applies.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FallbackText {
    /// The event's `type`, for the fallback's "unsupported" tag.
    pub event_type: Option<String>,
    /// The content's string `body`, if it has one.
    pub body: Option<String>,
    /// The representations of its `m.text` or `org.matrix.msc1767.text`,
    /// in order: whether each is `text/plain`, and its text. A string
    /// counts as one `text/plain` representation. The text is shared, so
    /// the window's parse cache keeps one answer per representation.
    pub text: Vec<(bool, Arc<str>)>,
    /// Whether its `m.relates_to` has `rel_type` `m.replace`.
    pub replaces: bool,
}

impl std::fmt::Debug for FallbackText {
    /// Without the text, which is message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FallbackText")
            .field("event_type", &self.event_type)
            .field("has_body", &self.body.is_some())
            .field(
                "text",
                &self
                    .text
                    .iter()
                    .map(|(plain, _)| *plain)
                    .collect::<Vec<_>>(),
            )
            .field("replaces", &self.replaces)
            .finish()
    }
}

impl FallbackText {
    /// Extracts the fallback's facts from an event's JSON. Content that is
    /// not an object, or JSON that does not parse, gives none of them.
    pub fn from_json(json: &str) -> Self {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(json) else {
            return Self::default();
        };
        let event_type = event
            .get("type")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let Some(content) = event.get("content").and_then(serde_json::Value::as_object) else {
            return Self {
                event_type,
                ..Self::default()
            };
        };
        let body = content
            .get("body")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let text = content
            .get("m.text")
            .or_else(|| content.get("org.matrix.msc1767.text"))
            .map_or_else(Vec::new, representations);
        let replaces = content
            .get("m.relates_to")
            .and_then(|r| r.get("rel_type"))
            .and_then(serde_json::Value::as_str)
            == Some("m.replace");
        Self {
            event_type,
            body,
            text,
            replaces,
        }
    }
}

/// The representations of an `m.text` value: a string, or a list of
/// objects with a `body` and an optional `mimetype` (absent means
/// `text/plain`, MSC1767). An entry without a string `body` is skipped.
fn representations(value: &serde_json::Value) -> Vec<(bool, Arc<str>)> {
    match value {
        serde_json::Value::String(text) => vec![(true, Arc::from(text.as_str()))],
        serde_json::Value::Array(list) => list
            .iter()
            .filter_map(|entry| {
                let body = entry.get("body")?.as_str()?;
                let plain = entry
                    .get("mimetype")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|m| m == "text/plain");
                Some((plain, Arc::from(body)))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The shield matrix-sdk-ui gives an event, without its message
/// (`TimelineEventShieldState`, non-strict).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shield {
    /// No shield.
    None,
    /// A grey shield, with the SDK's code.
    Grey(&'static str),
    /// A red shield, with the SDK's code.
    Red(&'static str),
}

/// An event row's source, for renderers and for view source: the event's
/// JSON as the server sent it, and how it was encrypted. It holds Matrix
/// identifiers (see the module's documentation).
#[derive(Clone, PartialEq, Eq)]
pub struct RowSource {
    /// The original event's JSON; `None` for a local echo.
    pub original: Option<Arc<str>>,
    /// The latest edit's JSON, if the event was edited.
    pub latest_edit: Option<Arc<str>>,
    /// Whether the event arrived encrypted.
    pub encrypted: bool,
    /// The event's shield.
    pub shield: Shield,
    /// The message's `formatted_body`, when its `format` is
    /// `org.matrix.custom.html`: the rich text `kyubi-ui` parses and the
    /// core's sanitizer reduces (verification.md section 16). Read from the
    /// latest edit's content, as `body` is.
    pub html: Option<Arc<str>>,
    /// A media message's (audio, file, image, video) HTML formatted
    /// caption, read from the latest edit's content as `html` is. It is
    /// neither parsed nor drawn: `kyubi-ui` reads it only for whether it
    /// may hold a spoiler, since the row's `body` is the caption in the
    /// clear.
    pub caption_html: Option<Arc<str>>,
}

impl RowSource {
    /// The row's latest JSON: the latest edit's, or else the original
    /// event's (`EventTimelineItem::latest_json`).
    pub fn latest(&self) -> Option<&str> {
        self.latest_edit.as_deref().or(self.original.as_deref())
    }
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
    /// Whether the key pool decrypted it (D46): shown with the shared-key
    /// badge, or hidden by this account's trust setting.
    pub pool: Option<RowPool>,
    /// The event's source, for an event row the account's own client
    /// holds; `None` for virtual rows and rows the key pool decrypted.
    pub source: Option<Arc<RowSource>>,
    /// What the generic fallback reads, for a row that a module's renderer
    /// or the fallback draws ([`RowContent::is_dispatched`]).
    pub fallback: Option<Arc<FallbackText>>,
    /// What the actor knows of a poll's related events, for a poll's row
    /// in a room where the polls module is active
    /// ([`super::polls`]); `None` for every other row, and until the
    /// module asks for the room's polls.
    pub poll: Option<Arc<PollRelations>>,
    /// The row's place in a thread, in a room's main timeline: the root's
    /// summary, or the thread an inline reply belongs to
    /// ([`super::threads::Roots`]); `None` for every other row and in
    /// thread timelines.
    pub thread: Option<RowThread>,
    /// Whether the room's pinned events hold the row's event, in a room's
    /// live timeline (the pins module's mark); `false` elsewhere.
    pub pinned: bool,
    /// When the event was sent, in milliseconds since the Unix epoch, as
    /// its `origin_server_ts` (or the local echo's time) says; the sender's
    /// server sets it, so it is shown, never trusted. `None` for virtual
    /// rows.
    pub time: Option<u64>,
}

/// A main-timeline row's place in a thread
/// ([features-and-mscs.md, Threads](../../../../docs/features-and-mscs.md#threads)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowThread {
    /// The row roots a thread.
    Root(Arc<RootSummary>),
    /// The row is a reply in a thread, shown inline because the timeline
    /// does not hide thread replies.
    Reply {
        /// The thread, by the key the thread list and the thread panel use.
        thread: ThreadKey,
    },
}

/// What a thread root's row shows of its thread: matrix-sdk-ui's thread
/// summary, and the thread's facts for the core's `thread_badge`.
#[derive(Clone, PartialEq, Eq)]
pub struct RootSummary {
    /// The thread, by the key the thread list and the thread panel use.
    pub thread: ThreadKey,
    /// How many events the thread holds besides its root; may be 0 when
    /// every reply was redacted.
    pub replies: u32,
    /// The latest reply's sender, by display name, once the SDK has it.
    pub latest_sender: Option<String>,
    /// The latest reply's text, once the SDK has it; empty for an event
    /// without one.
    pub latest_body: Option<String>,
    /// The thread's facts, read where the timeline hides thread replies
    /// (the threads module is active for the account), once read.
    pub info: Option<ThreadInfo>,
}

impl std::fmt::Debug for RootSummary {
    /// Without the latest reply's sender and text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RootSummary")
            .field("thread", &self.thread)
            .field("replies", &self.replies)
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

impl TimelineRow {
    /// The row's latest JSON, for a module's renderer.
    pub fn json(&self) -> Option<&str> {
        self.source.as_deref().and_then(RowSource::latest)
    }
}

/// How a row stands in the key pool, for the timeline to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPool {
    /// Decrypted by account `by` of the profile, and shown with the
    /// shared-key badge naming it. `room` is the room's key in `by`'s own
    /// interner, for opening the event in that account's context.
    Shown {
        /// The account whose keys decrypted it.
        by: AcctId,
        /// The room, as `by`'s actor names it.
        room: RoomKey,
    },
    /// Account `by` could decrypt it, but this account's
    /// `encryption.receive_from` hides the result (KS-22).
    Hidden {
        /// The account that could decrypt it.
        by: AcctId,
    },
}

/// A row's mark from the key pool, as the actor converts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolMark {
    /// Shown, with what account `by` decrypted.
    Shown {
        /// The account whose keys decrypted it.
        by: AcctId,
        /// The room, as `by`'s actor names it.
        room: RoomKey,
        /// What it decrypted.
        content: PooledContent,
    },
    /// Hidden by this account's trust setting.
    Hidden {
        /// The account that could decrypt it.
        by: AcctId,
    },
}

impl PoolMark {
    /// The core's form of what the pool holds.
    pub(crate) fn result(&self) -> PoolResult {
        match self {
            Self::Shown { .. } => PoolResult::Shown,
            Self::Hidden { .. } => PoolResult::Hidden,
        }
    }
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
            .field("pool", &self.pool)
            .field("thread", &self.thread)
            .field("pinned", &self.pinned)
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
    user_ids: HashMap<UserKey, OwnedUserId>,
    /// Per room: a timeline item's unique ID is unique within its
    /// timeline only (matrix-sdk-ui numbers each timeline's items from 0).
    rows: HashMap<(RoomKey, u64, String), RowKey>,
    /// Per room: the key of the row that last stood for an event in the
    /// room's live timeline ([`Keys::carry`]).
    live: HashMap<(RoomKey, OwnedEventId), RowKey>,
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
        inner.user_ids.insert(key, user.to_owned());
        key
    }

    /// The user a key names, if it was made here.
    pub fn user_id(&self, key: UserKey) -> Option<OwnedUserId> {
        self.inner.lock().unwrap().user_ids.get(&key).cloned()
    }

    /// The key of a timeline item's unique ID in `room`'s timeline, made on
    /// first sight. `generation` counts the times the room's timeline was
    /// built: a rebuilt timeline numbers its items from 0 again, so its
    /// rows get keys of their own rather than the keys of other events.
    pub(crate) fn row(&self, room: RoomKey, generation: u64, unique: &str) -> RowKey {
        let mut inner = self.inner.lock().unwrap();
        let id = (room, generation, unique.to_owned());
        if let Some(key) = inner.rows.get(&id) {
            return *key;
        }
        let key = RowKey(inner.fresh());
        inner.rows.insert(id, key);
        key
    }

    /// Records that `key` is the row of `event` in `room`'s live timeline,
    /// and returns the key of the row that stood for the event there
    /// before, when that was another: a timeline built again numbers its
    /// items anew, so its rows get new keys, and the UI moves what it held
    /// by the old ones to the new. Only the live timeline's forwarding task calls
    /// it, so a thread's, an event panel's or the pinned list's rows,
    /// whose keys are of their own generations, never stand for one. A
    /// lookup, not a decision.
    pub(crate) fn carry(&self, room: RoomKey, event: &EventId, key: RowKey) -> Option<RowKey> {
        let mut inner = self.inner.lock().unwrap();
        inner
            .live
            .insert((room, event.to_owned()), key)
            .filter(|earlier| *earlier != key)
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
        highlights: item.num_unread_mentions(),
        messages: item.num_unread_messages(),
        notifications: item.num_unread_notifications(),
    }
}

/// What the account's own client shows of an event: its content, as the
/// core timeline or the renderer dispatch reads it.
fn own_content(event: &EventTimelineItem) -> RowContent {
    match event.content() {
        TimelineItemContent::MsgLike(msg) => match &msg.kind {
            // A `msgtype` the SDK does not know is ruma's `_Custom`, which
            // is hidden from ruma's docs but is the one way it says so.
            MsgLikeKind::Message(message) => match message.msgtype() {
                MessageType::_Custom(_) => RowContent::UnknownMsgType {
                    msgtype: message.msgtype().msgtype().to_owned(),
                    body: message.body().to_owned(),
                },
                _ => RowContent::Message {
                    body: message.body().to_owned(),
                },
            },
            MsgLikeKind::Sticker(_) => RowContent::Typed {
                kind: ContentKind::Sticker,
            },
            MsgLikeKind::Poll(_) => RowContent::Typed {
                kind: ContentKind::Poll,
            },
            MsgLikeKind::LiveLocation(_) => RowContent::Typed {
                kind: ContentKind::LiveLocation,
            },
            MsgLikeKind::Other(other) => RowContent::OtherMessageLike {
                event_type: other.event_type().to_string(),
            },
            MsgLikeKind::Redacted | MsgLikeKind::UnableToDecrypt(_) => RowContent::Other,
        },
        // The SDK's catch-all for a state type it has no case for; hidden
        // from its docs, like ruma's `_Custom`.
        TimelineItemContent::OtherState(state) => match state.content() {
            AnyOtherStateEventContentChange::_Custom { event_type } => RowContent::OtherState {
                event_type: event_type.clone(),
            },
            _ => RowContent::Other,
        },
        TimelineItemContent::CallInvite => RowContent::Typed {
            kind: ContentKind::CallInvite,
        },
        TimelineItemContent::RtcNotification { .. } => RowContent::Typed {
            kind: ContentKind::RtcNotification,
        },
        TimelineItemContent::MembershipChange(_)
        | TimelineItemContent::ProfileChange(_)
        | TimelineItemContent::FailedToParseMessageLike { .. }
        | TimelineItemContent::FailedToParseState { .. } => RowContent::Other,
    }
}

/// The JSON of a raw event, as text.
fn json_text<T>(raw: &Raw<T>) -> Arc<str> {
    Arc::from(raw.json().get())
}

/// An event's source, as the account's own client holds it.
fn source(event: &EventTimelineItem) -> RowSource {
    RowSource {
        original: event.original_json().map(json_text),
        latest_edit: event.latest_edit_json().map(json_text),
        encrypted: event.encryption_info().is_some(),
        html: html_body(event),
        caption_html: caption_html(event),
        shield: match event.get_shield(false) {
            TimelineEventShieldState::None => Shield::None,
            TimelineEventShieldState::Grey { code } => Shield::Grey(shield_code(code)),
            TimelineEventShieldState::Red { code } => Shield::Red(shield_code(code)),
        },
    }
}

/// A message's HTML `formatted_body`, for the msgtypes that carry one.
fn html_body(event: &EventTimelineItem) -> Option<Arc<str>> {
    let TimelineItemContent::MsgLike(msg) = event.content() else {
        return None;
    };
    let MsgLikeKind::Message(message) = &msg.kind else {
        return None;
    };
    let formatted = match message.msgtype() {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Notice(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    (formatted.format == MessageFormat::Html).then(|| Arc::from(formatted.body.as_str()))
}

/// A media message's HTML formatted caption.
fn caption_html(event: &EventTimelineItem) -> Option<Arc<str>> {
    let TimelineItemContent::MsgLike(msg) = event.content() else {
        return None;
    };
    let MsgLikeKind::Message(message) = &msg.kind else {
        return None;
    };
    let formatted = match message.msgtype() {
        MessageType::Audio(content) => content.formatted.as_ref(),
        MessageType::File(content) => content.formatted.as_ref(),
        MessageType::Image(content) => content.formatted.as_ref(),
        MessageType::Video(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    (formatted.format == MessageFormat::Html).then(|| Arc::from(formatted.body.as_str()))
}

/// A shield code's name.
fn shield_code(code: matrix_sdk_ui::timeline::TimelineEventShieldStateCode) -> &'static str {
    use matrix_sdk_ui::timeline::TimelineEventShieldStateCode as Code;
    match code {
        Code::AuthenticityNotGuaranteed => "authenticity not guaranteed",
        Code::UnknownDevice => "unknown device",
        Code::UnsignedDevice => "unsigned device",
        Code::UnverifiedIdentity => "unverified identity",
        Code::VerificationViolation => "verification violation",
        Code::MismatchedSender => "mismatched sender",
        Code::SentInClear => "sent in clear",
    }
}

/// Converts an item of `room`'s timeline, built for the `generation`th
/// time, with what the key pool holds for it, if anything. What the row
/// shows follows the core's `row_standing` (KS-33), from whether the item
/// is undecryptable now and what the pool holds: the account's own
/// decryption wins.
pub fn row(
    keys: &Keys,
    room: RoomKey,
    generation: u64,
    item: &Arc<TimelineItem>,
    mark: Option<PoolMark>,
) -> TimelineRow {
    let key = keys.row(room, generation, &item.unique_id().0);
    let Some(event) = item.as_event() else {
        return TimelineRow {
            key,
            sender: None,
            sender_name: String::new(),
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Virtual,
            pool: None,
            source: None,
            fallback: None,
            poll: None,
            thread: None,
            pinned: false,
            time: None,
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
        Some(EventSendState::SendingFailed { error, .. }) => {
            SendState::Failed(SendFailure::of(error))
        }
    };
    let undecryptable = event.content().is_unable_to_decrypt();
    let result = mark.as_ref().map_or(PoolResult::Nothing, PoolMark::result);
    let (content, pool) = match (row_standing(undecryptable, result), mark) {
        (RowStanding::Own, _) => (own_content(event), None),
        (RowStanding::Pooled, Some(PoolMark::Shown { by, room, content })) => (
            match content {
                PooledContent::Message(body) => RowContent::Message { body },
                PooledContent::Other => RowContent::Other,
            },
            Some(RowPool::Shown { by, room }),
        ),
        (RowStanding::Hidden, Some(PoolMark::Hidden { by })) => {
            (RowContent::Undecryptable, Some(RowPool::Hidden { by }))
        }
        // `Waiting`. The standing was read from this mark, so `Pooled` and
        // `Hidden` always carry theirs.
        (RowStanding::Waiting | RowStanding::Pooled | RowStanding::Hidden, _) => {
            (RowContent::Undecryptable, None)
        }
    };
    // The source is the account's own client's; a pooled row's is not
    // held here.
    let source = pool.is_none().then(|| Arc::new(source(event)));
    let fallback = content
        .is_dispatched()
        .then(|| {
            source
                .as_deref()
                .and_then(RowSource::latest)
                .map(|json| Arc::new(FallbackText::from_json(json)))
        })
        .flatten();
    TimelineRow {
        key,
        sender: Some(keys.user(event.sender())),
        sender_name,
        own: event.is_own(),
        send_state,
        content,
        pool,
        source,
        fallback,
        poll: None,
        thread: None,
        pinned: false,
        time: Some(u64::from(event.timestamp().0)),
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::owned_event_id;

    use super::{Keys, RoomKey};

    /// A rebuilt timeline's row of an event gets a new key, and `carry`
    /// names the key the event's row had before, once; the same key again,
    /// another room's row and another event name none.
    #[test]
    fn carry_names_the_key_an_event_s_row_had_before() {
        let keys = Keys::default();
        let event = owned_event_id!("$one:example.org");
        let other = owned_event_id!("$two:example.org");
        let (room, elsewhere) = (RoomKey(1), RoomKey(2));
        let first = keys.row(room, 0, "item-0");
        let rebuilt = keys.row(room, 1, "item-0");
        assert_ne!(
            first, rebuilt,
            "a new generation's item has a key of its own"
        );
        assert_eq!(keys.carry(room, &event, first), None, "first sight");
        assert_eq!(keys.carry(room, &event, first), None, "the same row again");
        assert_eq!(keys.carry(room, &event, rebuilt), Some(first), "rebuilt");
        assert_eq!(keys.carry(room, &event, rebuilt), None, "once");
        assert_eq!(keys.carry(elsewhere, &event, first), None, "another room");
        assert_eq!(keys.carry(room, &other, first), None, "another event");
    }
}
