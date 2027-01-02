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

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use futures_util::{StreamExt as _, stream};
use kyubi_core::animation::ImageKind;
use kyubi_core::attachment::claims_drawing;
use kyubi_core::decoding::drawing::declares_drawing;
pub use kyubi_core::history_share::SharedWords;
use kyubi_core::history_share::{SdkShield, ShieldCode, ShieldLook, row_says};
use kyubi_core::key_pool::{OwnDecryption, PoolResult, RowStanding, row_standing};
use kyubi_core::levels::quoted::less_quoted;
use kyubi_core::playing::claim::{PlayClaim, play_claim};
pub use kyubi_core::replied::{QuoteShown, Quoted};
use kyubi_core::rich_text::HtmlToken;
pub use kyubi_core::room_list::Membership;
use kyubi_core::room_list::room_facts;
use kyubi_core::text_file::{TextClaim, text_claim};
use kyubi_core::thread_rules::UnreadCounts;
use matrix_sdk::deserialized_responses::EncryptionInfo;
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::message::{MessageFormat, MessageType};
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceId, EventId, MxcUri, OwnedDeviceId, OwnedEventId, OwnedMxcUri, OwnedRoomId, OwnedUserId,
    RoomId, UInt, UserId,
};
use matrix_sdk::{QueueWedgeError, Room};
use matrix_sdk_ui::room_list_service::RoomListItem;
use matrix_sdk_ui::spaces::SpaceRoom;
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, InReplyToDetails, MsgLikeKind, Profile, TimelineDetails,
    TimelineEventShieldState, TimelineEventShieldStateCode, TimelineItem, TimelineItemContent,
    VirtualTimelineItem,
};

use super::arrivals;
use super::avatars::{AvatarKey, Face, seed};
use super::changes::Change;
use super::devices::DeviceKey;
use super::downloads::{FileKey, SentFile};
use super::drawings::DrawnFor;
use super::edits::{Replaces, Unsent};
use super::encrypted_state::{SealedState, counts, room_name, room_topic};
use super::everyone::{self, NotOwn};
use super::faces;
use super::latest::{Latest, latest};
use super::link_servers::LinkServers;
pub use super::mentions::SentAs;
use super::one_line;
use super::own_reads::{room_counts, sdk_counts};
use super::polls::PollRelations;
use super::previews::{PreviewFiles, PreviewKey, unsent};
pub use super::quotes::QuoteText;
use super::quotes::Quotes;
use super::reactions::Reacted;
use super::room_settings::LookupFor;
use super::threads::{ThreadInfo, ThreadKey};
use crate::key_pool::{PooledContent, item_own};
use crate::markdown::EMOTICON;
use crate::storage::AcctId;
use crate::typed_links::typed_links;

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
    /// unlike the server's count, covers encrypted rooms. Mentions that a
    /// message only quotes are left out (D509).
    pub highlights: u64,
    /// How many of `highlights` are messages to everyone in the room that
    /// name neither the user nor a keyword (D506). What they count as is the
    /// setting's to say, so they are in both numbers.
    pub everyone: u64,
    /// The room's unread messages, counted the same way
    /// (`num_unread_messages`).
    pub messages: u64,
    /// How many of `messages` are known to notify at no level (D1242): the
    /// push rules leave them out, as they do notices and the messages of
    /// somebody whom a rule mutes.
    pub silent: u64,
    /// The room's unread notifying messages, counted the same way
    /// (`num_unread_notifications`).
    pub notifications: u64,
    /// The account's membership of the room: joined, invited, or asking to
    /// join.
    pub membership: Membership,
    /// Whether the room is a space the account has joined. One it is only
    /// invited to is listed and drawn as a room (the core's `room_facts`,
    /// RL-24).
    pub space: bool,
    /// Whether the room is encrypted, as the client holds its state; a room
    /// whose state is not known counts as not.
    pub encrypted: bool,
    /// The room's topic, if it has one.
    pub topic: Option<String>,
    /// The room's avatar and colour seed.
    pub face: Face,
    /// What names the room beyond doubt: its main alias, or its room ID
    /// where it has none. Text to draw only (D92): it is in no snapshot,
    /// label, accessibility ID or log.
    pub address: String,
    /// The user IDs of the people the account has a direct room with here,
    /// sorted, from its `m.direct` account data; empty for any other room.
    /// Text to draw only, as `address` is (D92, D104).
    pub direct_with: Vec<String>,
    /// The room's latest message the account can read, if it has one
    /// (D175). Message content: it is in no log or `Debug` output, and a
    /// snapshot redacts it.
    pub latest: Option<Latest>,
}

/// What the inbox knows of a room beside its entry (D430).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomActivity {
    /// The time of its latest message, in milliseconds since the Unix
    /// epoch; 0 where it has none.
    pub at: u64,
    /// Whether the account's push rules mute the room itself.
    pub silenced: bool,
}

/// One space tab of the navigator: a top-level joined space.
#[derive(Clone, PartialEq, Eq)]
pub struct SpaceTab {
    /// The space's key, from the same interner as rooms.
    pub space: RoomKey,
    /// The space's display name as the SDK computed it.
    pub name: String,
    /// The space's avatar and colour seed.
    pub face: Face,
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
        face: keys.room_face(&room.room_id, room.avatar_url.as_deref()),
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
    /// `security.encryption.send_to = cross-signed-devices`) the SDK refuses to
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
    pub(crate) fn of(error: &matrix_sdk::Error) -> Self {
        Self::of_wedge(&QueueWedgeError::from(error))
    }

    /// The failure of a send the SDK's store holds as `error`.
    pub(crate) fn of_wedge(error: &QueueWedgeError) -> Self {
        match error {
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
            Self::CallInvite => "call_invite",
            Self::RtcNotification => "rtc_notification",
        }
    }
}

/// What a row that stands for no event marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Divider {
    /// The start of a day, as a time on it in milliseconds since the Unix
    /// epoch.
    Day(u64),
    /// Where the account's own read marker stands.
    ReadMarker,
    /// The start of the room.
    Start,
}

/// The message a row replies to, as a quote over the row shows it (D691).
#[derive(Clone, PartialEq, Eq)]
pub struct ReplyPreview {
    /// What the UI has the message looked for by, and where that stands
    /// (`super::quotes`); `None` where the row's own timeline has loaded it.
    pub quoted: Option<Quoted>,
    /// What the quote shows: the core's answer (RP-9).
    pub shown: QuoteShown,
    /// The sender, where the message can be shown or cannot be decrypted.
    pub sender: Option<UserKey>,
    /// The sender's display name, or the user ID when there is none; empty
    /// without a sender.
    pub sender_name: String,
    /// Whether `sender_name` is the user ID, for want of a display name, and
    /// so drawn as an identifier (D123) and in no label (D92).
    pub named_by_id: bool,
    /// The sender's avatar and colour seed.
    pub face: Face,
    /// What the message says, where it can be shown.
    pub text: Option<QuoteText>,
    /// The account of the key pool that decrypted it, where that was not
    /// this one (D46), and the room as that account's actor names it.
    pub by: Option<(AcctId, RoomKey)>,
}

impl Default for ReplyPreview {
    /// A message of which nothing is known yet.
    fn default() -> Self {
        Self {
            quoted: None,
            shown: QuoteShown::Loading,
            sender: None,
            sender_name: String::new(),
            named_by_id: false,
            face: Face::default(),
            text: None,
            by: None,
        }
    }
}

/// The name of what a quote shows, for a log or a snapshot.
#[must_use]
pub const fn quote_name(shown: QuoteShown) -> &'static str {
    match shown {
        QuoteShown::Loading => "loading",
        QuoteShown::Own => "own",
        QuoteShown::Pooled => "pooled",
        QuoteShown::Undecryptable => "undecryptable",
        QuoteShown::Deleted => "deleted",
        QuoteShown::Ignored => "ignored",
        QuoteShown::Refused => "refused",
        QuoteShown::Failed => "failed",
    }
}

impl std::fmt::Debug for ReplyPreview {
    /// Without the sender's name and the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplyPreview")
            .field("quote", &self.quoted.map(|quoted| quoted.number))
            .field("shown", &quote_name(self.shown))
            .field("sender", &self.sender)
            .field("text", &self.text)
            .field("by", &self.by)
            .finish_non_exhaustive()
    }
}

/// One reaction under a message, with who sent it.
#[derive(Clone, PartialEq, Eq)]
pub struct Reaction {
    /// What it is shown and sent as: the emoji where a key it was sent with
    /// is one or names one (D513), and else that key.
    pub key: String,
    /// How many users sent it.
    pub count: usize,
    /// Whether the account itself did.
    pub own: bool,
    /// The picture the key names, when the key is the address of one
    /// (MSC4027, D510): it is drawn in place of the key, which nothing
    /// shows.
    pub image: Option<PreviewKey>,
    /// The people who sent it, the account itself among them like anybody
    /// else (D1230), in the order their reactions came: those whose profiles
    /// are read from the account's store, where the readers are
    /// (`account::readers`); empty elsewhere.
    pub people: Vec<Person>,
}

impl std::fmt::Debug for Reaction {
    /// Without the key, which is message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reaction")
            .field("count", &self.count)
            .field("own", &self.own)
            .finish_non_exhaustive()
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
        /// Which kind of message it is: what its sender says, what they do
        /// (`m.emote`, D266), or a notice (`m.notice`, D492).
        sent_as: SentAs,
    },
    /// An encrypted event the account could not decrypt, and that the key
    /// pool does not show.
    Undecryptable,
    /// A message that was deleted, or one the SDK could not parse.
    Other,
    /// A day divider, the read marker or the start of the timeline.
    Virtual(Divider),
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
    /// A change of the room: any state event (D1030).
    Change(Arc<Change>),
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
            Self::Typed { .. } | Self::OtherMessageLike { .. } | Self::UnknownMsgType { .. }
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

/// The code of a grey shield that has no other reason than that somebody
/// else shared the message's key (D1102): kyubi's own, not the SDK's.
pub const KEY_SHARED: &str = "shared key";

/// Who shared the key that an event was decrypted with, after an invitation
/// or an offer (D1102). Nothing proves that the event's sender wrote it.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedKey {
    /// Who shared it.
    pub by: Person,
    /// Whether that is the event's sender.
    pub by_sender: bool,
    /// What the row says of it, as the core decides (HX-18).
    pub says: SharedWords,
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
    /// Who shared its key, where the sender's device did not send it.
    pub shared: Option<Arc<SharedKey>>,
    /// The message's `formatted_body`, when its `format` is
    /// `org.matrix.custom.html`: the rich text `kyubi-ui` parses and the
    /// core's sanitizer reduces (verification.md section 16). Read from the
    /// latest edit's content, as `body` is.
    pub html: Option<Arc<str>>,
    /// A media message's (audio, file, image, video) HTML formatted
    /// caption, read from the latest edit's content as `html` is. The
    /// row's `body` is then the caption in plain text, and `kyubi-ui`
    /// draws the caption from this as it draws `html` (D136).
    pub caption_html: Option<Arc<str>>,
    /// The message's `body`, or a media message's caption, where it has no
    /// HTML and the core finds a web address in it (MT-1 to MT-5): the text
    /// `kyubi-ui` draws with links in it (D266).
    pub addressed: Option<Arc<str>>,
    /// The image of an image message (`m.image`) or a sticker, or the picture
    /// sent along with a video, as its preview is asked for and drawn (`previews.rs`).
    pub image: Option<RowImage>,
    /// The custom emoji in `html` or `caption_html` (D510) and the pictures
    /// on its buttons (D923), each once.
    pub emoji: Arc<[RowEmoji]>,
    /// The file of a media message (audio, file, image, video), as it is
    /// asked for to be saved or viewed (`downloads.rs`).
    pub file: Option<RowFile>,
    /// Why the account's own client could not decrypt it, for an
    /// undecryptable event; `None` for any other.
    pub utd: Option<Utd>,
    /// What of it an edit replaces, whoever sent it (D250).
    pub replaces: Replaces,
    /// The account's own edit or deletion of it that the homeserver does
    /// not have yet.
    pub unsent: Option<Unsent>,
}

/// A custom emoji's picture in a message's HTML, or a button's.
#[derive(Clone, PartialEq, Eq)]
pub struct RowEmoji {
    /// The picture's address, as the message gives it: what `kyubi-ui` finds it
    /// by in the message.
    pub uri: Arc<str>,
    /// Which picture, for asking for it.
    pub preview: PreviewKey,
}

impl std::fmt::Debug for RowEmoji {
    /// Without the address.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowEmoji")
            .field("preview", &self.preview)
            .finish_non_exhaustive()
    }
}

/// An image message's or a sticker's image, or the picture a sender sent
/// along with a video, by what the event declares of it. The sender sets it all, so it is a hint for the layout and a label, never trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowImage {
    /// Which image, for asking for its preview.
    pub preview: PreviewKey,
    /// Its declared width and height in pixels, where both are given and
    /// neither is zero.
    pub size: Option<(u32, u32)>,
    /// Its declared size in bytes.
    pub bytes: Option<u64>,
    /// Whether the message's body is a caption, and not the file's name.
    pub captioned: bool,
    /// Whether it is a sticker (`m.sticker`), which is drawn smaller and
    /// whose body describes it.
    pub sticker: bool,
    /// Whether it moves, where the event says so (`info.is_animated`).
    pub moves: Option<bool>,
    /// What its declared type is, as far as it says something of moving.
    pub kind: ImageKind,
    /// Whether it declares an SVG and is no sticker, so that the core's rule
    /// for drawings says how large it is (D932).
    pub drawing: bool,
}

/// The core's form of a declared MIME type.
fn image_kind(mime: Option<&str>) -> ImageKind {
    let essence = mime.and_then(|mime| mime.split(';').next()).map(str::trim);
    let is = |name: &str| essence.is_some_and(|essence| essence.eq_ignore_ascii_case(name));
    if is("image/gif") {
        ImageKind::Gif
    } else if is("image/apng") {
        ImageKind::Apng
    } else if is("image/png") {
        ImageKind::Png
    } else if is("image/webp") {
        ImageKind::WebP
    } else if is("image/jpeg") {
        ImageKind::Jpeg
    } else {
        ImageKind::Other
    }
}

/// A media message's file, by what the event declares of it. The sender sets
/// it all, so it is a label, never trusted.
#[derive(Clone, PartialEq, Eq)]
pub struct RowFile {
    /// Which file, for asking for it.
    pub file: FileKey,
    /// What the message says it is.
    pub kind: FileKind,
    /// Its name: the user's content.
    pub name: Arc<str>,
    /// Its declared size in bytes.
    pub bytes: Option<u64>,
    /// How long it plays, as declared, in milliseconds.
    pub length: Option<u64>,
    /// Whether the message's body is a caption, and not the file's name.
    pub captioned: bool,
    /// Whether it claims to be text, by the core's `text_claim`: nothing but
    /// a file (`m.file`) does. Its bytes decide whether it is (D570).
    pub text: TextClaim,
    /// Where it claims to be a drawing, by the core's `claims_drawing`: what to
    /// ask for it by. Nothing but a file (`m.file`) does, and such a one claims
    /// to be text too (D1376).
    pub drawing: Option<PreviewKey>,
}

impl std::fmt::Debug for RowFile {
    /// Without the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowFile")
            .field("file", &self.file)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// What a media message says its file is: by its type, and for `m.file` also
/// by its name and its declared type (VP-23).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// `m.image`.
    Image,
    /// `m.video`, and an `m.file` that claims to be one.
    Video,
    /// `m.audio`, and an `m.file` that claims to be one.
    Audio,
    /// `m.file`.
    File,
}

/// Why an event could not be decrypted, as matrix-sdk-ui's `UtdCause`
/// guesses it (matrix-sdk-crypto 0.20.0 `types/events/utd_cause.rs`), so
/// the row can say whether the key is still to come, was withheld, or was
/// refused by the account's own `security.encryption.receive_from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Utd {
    /// No explanation is known: the key has not arrived (`Unknown`).
    KeyMissing,
    /// Sent before the account joined the room (`SentBeforeWeJoined`).
    SentBeforeJoined,
    /// Sent before this device existed, and no key backup exists
    /// (`HistoricalMessageAndBackupIsDisabled`).
    HistoryWithoutBackup,
    /// Sent before this device existed, and the backup needs this device
    /// verified (`HistoricalMessageAndDeviceIsUnverified`).
    HistoryOnUnverifiedDevice,
    /// The sender withheld the key from this device because it does not
    /// meet their trust requirements (`WithheldForUnverifiedOrInsecureDevice`).
    WithheldForThisDevice,
    /// The sender withheld the key, or could not send it
    /// (`WithheldBySender`).
    WithheldBySender,
    /// Refused by `security.encryption.receive_from`: the sender's device is not
    /// signed by its owner (`UnsignedDevice`).
    RefusedUnsignedDevice,
    /// Refused by `security.encryption.receive_from`: the sender's device could not
    /// be found securely (`UnknownDevice`).
    RefusedUnknownDevice,
    /// Refused by `security.encryption.receive_from`: the sender's identity changed
    /// since it was verified (`VerificationViolation`).
    RefusedIdentityChanged,
    /// Refused by `security.encryption.receive_from`, as the key pool's own read of
    /// the row found (`SenderIdentityNotTrusted`), where the timeline item's
    /// cause still says the key was missing.
    RefusedByTrust,
    /// The event is malformed, or uses an algorithm kyubi cannot read.
    Malformed,
}

impl Utd {
    /// The core's name for the reason (KS-29): a trust refusal, an event
    /// kyubi cannot read, or else a missing key.
    pub fn reason(self) -> kyubi_core::key_pool::UtdReason {
        use kyubi_core::key_pool::UtdReason;
        match self {
            Self::KeyMissing
            | Self::SentBeforeJoined
            | Self::HistoryWithoutBackup
            | Self::HistoryOnUnverifiedDevice
            | Self::WithheldForThisDevice
            | Self::WithheldBySender => UtdReason::MissingSession,
            Self::RefusedUnsignedDevice
            | Self::RefusedUnknownDevice
            | Self::RefusedIdentityChanged
            | Self::RefusedByTrust => UtdReason::SenderNotTrusted,
            Self::Malformed => UtdReason::Other,
        }
    }
}

/// `source` with the reason the account's own client last answered for
/// the row, where the key pool read one (`Room::decrypt_event`). The
/// timeline item's `UtdCause` is worked out once, from the first attempt,
/// and the SDK checks the sender's trust only after a Megolm decryption
/// succeeds, so a message whose key came later and was then refused still
/// reads as a missing key there (verification.md, key pool readings,
/// reading 5).
fn with_own_answer(mut source: RowSource, own: OwnDecryption) -> RowSource {
    use kyubi_core::key_pool::UtdReason;
    let refused = matches!(
        source.utd,
        Some(Utd::RefusedUnsignedDevice | Utd::RefusedUnknownDevice | Utd::RefusedIdentityChanged)
    );
    if source.utd.is_some() && !refused && own == OwnDecryption::Failed(UtdReason::SenderNotTrusted)
    {
        source.utd = Some(Utd::RefusedByTrust);
    }
    source
}

/// The row's form of matrix-sdk-ui's guess at why an event is
/// undecryptable.
pub(crate) fn utd_of(message: &matrix_sdk_ui::timeline::EncryptedMessage) -> Utd {
    use matrix_sdk_base::crypto::types::events::UtdCause as Cause;
    use matrix_sdk_ui::timeline::EncryptedMessage;
    let EncryptedMessage::MegolmV1AesSha2 { cause, .. } = message else {
        return Utd::Malformed;
    };
    match cause {
        Cause::SentBeforeWeJoined => Utd::SentBeforeJoined,
        Cause::VerificationViolation => Utd::RefusedIdentityChanged,
        Cause::UnsignedDevice => Utd::RefusedUnsignedDevice,
        Cause::UnknownDevice => Utd::RefusedUnknownDevice,
        Cause::HistoricalMessageAndBackupIsDisabled => Utd::HistoryWithoutBackup,
        Cause::WithheldForUnverifiedOrInsecureDevice => Utd::WithheldForThisDevice,
        Cause::WithheldBySender => Utd::WithheldBySender,
        Cause::HistoricalMessageAndDeviceIsUnverified => Utd::HistoryOnUnverifiedDevice,
        Cause::Malformed => Utd::Malformed,
        Cause::Unknown => Utd::KeyMissing,
    }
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
    /// Labels take [`Self::display_name`], which is never a user ID (D92).
    pub sender_name: String,
    /// The sender's user ID, drawn after a display name (D123): `None` for
    /// a row without a sender, and where `sender_name` is the user ID
    /// itself for want of a display name. Text to draw only (D92): in no
    /// label, snapshot, log or `Debug` output.
    pub sender_id: Option<String>,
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
    /// The HTML formatted body, or caption, of a message the key pool
    /// decrypted, whose source is not held here; `None` for every other
    /// row. Views read [`Self::rich_html`].
    pub pooled_html: Option<Arc<str>>,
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
    /// The sender's avatar and colour seed.
    pub face: Face,
    /// Whether the account's push rules highlight the event: a mention of
    /// the user, the room or one of their words.
    pub mention: bool,
    /// Whether that is for a mention of the room (`@room`) alone, which may
    /// count as no mention (D506).
    pub everyone: bool,
    /// Whether the message was edited.
    pub edited: bool,
    /// The message it replies to, if it is a reply.
    pub reply: Option<Arc<ReplyPreview>>,
    /// The reactions to it, in the order their keys were first used.
    pub reactions: Vec<Reaction>,
    /// The other users whose latest read receipt stands at the event, in a
    /// room's live timeline and in a thread's (D185, `account::readers`);
    /// empty elsewhere. A sender's receipt at their own message is among
    /// them.
    pub readers: Vec<RowReader>,
}

/// A person of a room, as the account's store has them: a reader of a row,
/// or somebody typing.
#[derive(Clone, PartialEq, Eq)]
pub struct Person {
    /// Who.
    pub user: UserKey,
    /// Their display name, or the user ID when there is none.
    pub name: String,
    /// Their user ID, drawn after a display name (D123); `None` where
    /// `name` is the user ID itself. Text to draw only (D92).
    pub id: Option<String>,
    /// Their avatar and colour seed.
    pub face: Face,
}

impl Person {
    /// `user` with the display name and the avatar their room profile
    /// gives, if it gives them.
    pub fn new(keys: &Keys, user: &UserId, name: Option<String>, avatar: Option<&MxcUri>) -> Self {
        let (name, id) = match name {
            Some(name) => (name, Some(user.to_string())),
            None => (user.to_string(), None),
        };
        Self {
            user: keys.user(user),
            name,
            id,
            face: keys.user_face(user, avatar),
        }
    }

    /// Their user ID: text to draw only (D92).
    pub fn user_id(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.name)
    }

    /// Their display name, for a label: `None` where `name` is their user
    /// ID, which no label carries (D92, D25).
    pub fn display_name(&self) -> Option<&str> {
        self.id.is_some().then_some(self.name.as_str())
    }
}

impl std::fmt::Debug for Person {
    /// Without the name and the user ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Person")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// Somebody who has read up to a row.
#[derive(Clone, PartialEq, Eq)]
pub struct RowReader {
    /// Who.
    pub person: Person,
    /// When their receipt says they read it, in milliseconds since the
    /// Unix epoch, if it says so. Another server sets it.
    pub at: Option<u64>,
}

impl std::fmt::Debug for RowReader {
    /// Without the time: when somebody read a message says something of
    /// them.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowReader")
            .field("person", &self.person)
            .finish_non_exhaustive()
    }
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
    /// The latest reply on one line, as a quote shows a message (D1250),
    /// once the account has it.
    pub latest: Option<ReplyPreview>,
    /// The thread's facts, read where the timeline hides thread replies
    /// (the threads module is active for the account), once read.
    pub info: Option<ThreadInfo>,
}

impl std::fmt::Debug for RootSummary {
    /// Without the latest reply.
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

    /// The HTML the row's rich text is drawn from (D136): its
    /// `formatted_body`, or a media message's formatted caption, whose
    /// `body` is the caption in plain text. A message the key pool
    /// decrypted has it too, so that its spoilers stay hidden.
    pub fn rich_html(&self) -> Option<&Arc<str>> {
        let source = self.source.as_deref();
        source
            .and_then(|s| s.html.as_ref().or(s.caption_html.as_ref()))
            .or(self.pooled_html.as_ref())
    }

    /// The sender's display name, for a label: `None` where `sender_name`
    /// is the sender's user ID, which no label carries (D92, D25).
    pub fn display_name(&self) -> Option<&str> {
        (self.sender.is_none() || self.sender_id.is_some()).then_some(self.sender_name.as_str())
    }

    /// Whether `sender_name` is the sender's user ID, for want of a display
    /// name, and so drawn as an identifier (D123).
    pub fn named_by_id(&self) -> bool {
        self.display_name().is_none()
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
        /// The shield of `by`'s view of the sender: the pooled row has no
        /// source of the account's own to read one from (D135).
        shield: Shield,
    },
    /// Account `by` could decrypt it, but this account's
    /// `security.encryption.receive_from` hides the result (KS-22).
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
        /// The shield of `by`'s view of the sender (D135).
        shield: Shield,
    },
    /// Hidden by this account's trust setting.
    Hidden {
        /// The account that could decrypt it.
        by: AcctId,
    },
}

/// What the key pool holds for a row it took: what the account's own
/// client last answered for it, the core's `OwnRecord::own()` (KS-44), and
/// the result it shows or hides, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolEntry {
    /// The own client's last answer.
    pub(crate) own: OwnDecryption,
    /// The result, if a candidate gave one.
    pub(crate) mark: Option<PoolMark>,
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
    /// The rooms with encrypted state.
    sealed_state: SealedState,
    inner: Arc<Mutex<KeysInner>>,
    /// The messages that replies answer and their timelines have not
    /// loaded.
    quotes: Quotes,
    /// Which servers its links name.
    link_servers: LinkServers,
    /// Told of each row that shows an event, for the time it came in.
    arrivals: arrivals::Rows,
}

#[derive(Default)]
struct KeysInner {
    rooms: HashMap<OwnedRoomId, RoomKey>,
    room_ids: HashMap<RoomKey, OwnedRoomId>,
    users: HashMap<OwnedUserId, UserKey>,
    user_ids: HashMap<UserKey, OwnedUserId>,
    avatars: HashMap<OwnedMxcUri, AvatarKey>,
    avatar_uris: HashMap<AvatarKey, OwnedMxcUri>,
    /// By everything the event says of the files, as JSON: two events that
    /// name one file with other keys or sizes are two previews.
    previews: HashMap<String, PreviewKey>,
    preview_files: HashMap<PreviewKey, Arc<PreviewFiles>>,
    /// The messages seen to hold each file.
    file_events: HashMap<FileKey, HashMap<OwnedEventId, u64>>,
    /// By everything the event says of the file, as `previews` is.
    /// The mark says whether the file claims to be text (`Keys::text_file`).
    files: HashMap<(String, bool), FileKey>,
    sent_files: HashMap<FileKey, Arc<SentFile>>,
    /// The files that claim to be text.
    text_files: HashSet<FileKey>,
    /// The encrypted files whose last fetch gave other bytes than were sent,
    /// by their address.
    altered: HashSet<OwnedMxcUri>,
    /// The events of list entries that were opened on their own.
    opened: HashMap<RowKey, OwnedEventId>,
    /// The account's own devices, as its homeserver lists them.
    devices: HashMap<OwnedDeviceId, DeviceKey>,
    device_ids: HashMap<DeviceKey, OwnedDeviceId>,
    /// The account's own user, whose reactions are marked.
    own: Option<OwnedUserId>,
    /// Per room: a timeline item's unique ID is unique within its
    /// timeline only (matrix-sdk-ui numbers each timeline's items from 0).
    rows: HashMap<(RoomKey, u64, String), RowKey>,
    /// Per room: the key of the row that last stood for an event in the
    /// room's live timeline ([`Keys::carry`]).
    live: HashMap<(RoomKey, OwnedEventId), RowKey>,
    /// The rows that stood for an event there before, and stand for none
    /// any more. A key is never given out twice.
    earlier: HashMap<(RoomKey, RowKey), OwnedEventId>,
    /// Per room: the key of the row that stands for an event in its thread's
    /// timeline, however often that is built ([`Keys::row`]).
    threaded: HashMap<(RoomKey, OwnedEventId), RowKey>,
    next: u64,
}

impl KeysInner {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl Keys {
    /// Which servers the account's links name.
    pub(super) fn link_servers(&self) -> &LinkServers {
        &self.link_servers
    }

    /// The account's replied-to messages that no timeline has loaded.
    pub(super) fn quotes(&self) -> &Quotes {
        &self.quotes
    }

    /// What is known of the account's rooms with encrypted state.
    pub(super) fn sealed_state(&self) -> &SealedState {
        &self.sealed_state
    }

    /// A key for a message that no timeline has loaded, which no row of one
    /// ever gets.
    pub(super) fn quote_row(&self) -> RowKey {
        RowKey(self.inner.lock().unwrap().fresh())
    }

    /// Forgets the rows, for the account's next actor: it numbers its
    /// timelines' items from 0 again, so a row of it would otherwise get the
    /// key of another event. The keys of rooms, people, files and devices
    /// stay, and so does which row last stood for an event, from which
    /// [`Self::carry`] tells the window what its rows have become.
    fn forget_rows(&self) {
        self.inner.lock().unwrap().rows.clear();
    }

    /// The keys for the account's next actor, without the rows, and with
    /// the replied-to messages for its runner to look for anew.
    pub(super) fn next(self) -> Self {
        self.forget_rows();
        Self {
            quotes: self.quotes.next(),
            ..self
        }
    }

    /// The event of list entry `entry`, which was looked up as `event` just
    /// now, or by an earlier opening of it.
    pub(super) fn opened(
        &self,
        entry: RowKey,
        event: Option<OwnedEventId>,
    ) -> Option<OwnedEventId> {
        let mut inner = self.inner.lock().unwrap();
        if let Some(event) = &event {
            inner.opened.insert(entry, event.clone());
        }
        event.or_else(|| inner.opened.get(&entry).cloned())
    }

    /// A number no key of this table has.
    pub(super) fn fresh(&self) -> u64 {
        self.inner.lock().unwrap().fresh()
    }

    /// The key of the account's device `device`, made on first sight.
    pub fn device(&self, device: &DeviceId) -> DeviceKey {
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.devices.get(device) {
            return *key;
        }
        let key = DeviceKey(inner.fresh());
        inner.devices.insert(device.to_owned(), key);
        inner.device_ids.insert(key, device.to_owned());
        key
    }

    /// The device a key names, if it was made here.
    pub(crate) fn device_id(&self, key: DeviceKey) -> Option<OwnedDeviceId> {
        self.inner.lock().unwrap().device_ids.get(&key).cloned()
    }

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

    /// The key of the avatar at `uri`, made on first sight.
    pub fn avatar(&self, uri: &MxcUri) -> AvatarKey {
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.avatars.get(uri) {
            return *key;
        }
        let key = AvatarKey(inner.fresh());
        inner.avatars.insert(uri.to_owned(), key);
        inner.avatar_uris.insert(key, uri.to_owned());
        key
    }

    /// The avatar a key names, if it was made here.
    pub(crate) fn avatar_uri(&self, key: AvatarKey) -> Option<OwnedMxcUri> {
        self.inner.lock().unwrap().avatar_uris.get(&key).cloned()
    }

    /// The key of the preview made from `files`, made on first sight.
    pub fn preview(&self, files: PreviewFiles) -> PreviewKey {
        let named = files.name();
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.previews.get(&named) {
            return *key;
        }
        let key = PreviewKey(inner.fresh());
        inner.previews.insert(named, key);
        inner.preview_files.insert(key, Arc::new(files));
        key
    }

    /// The files of the preview a key names, if it was made here.
    pub(crate) fn preview_files(&self, key: PreviewKey) -> Option<Arc<PreviewFiles>> {
        self.inner.lock().unwrap().preview_files.get(&key).cloned()
    }

    /// The key of a message's `file`, made on first sight.
    pub fn file(&self, file: SentFile) -> FileKey {
        self.file_as(file, false)
    }

    /// [`Self::file`] for a file that claims to be text, by the core's
    /// `text_claim` of the name and the type its sender gives it: only such
    /// a file is read as text (D570).
    pub fn text_file(&self, file: SentFile) -> FileKey {
        self.file_as(file, true)
    }

    fn file_as(&self, file: SentFile, text: bool) -> FileKey {
        let named = (file.named(), text);
        let mut inner = self.inner.lock().unwrap();
        if let Some(key) = inner.files.get(&named) {
            return *key;
        }
        let key = FileKey(inner.fresh());
        inner.files.insert(named, key);
        inner.sent_files.insert(key, Arc::new(file));
        if text {
            inner.text_files.insert(key);
        }
        key
    }

    /// Whether `key` is that of a file that claims to be text.
    pub(crate) fn claims_text(&self, key: FileKey) -> bool {
        self.inner.lock().unwrap().text_files.contains(&key)
    }

    /// Notes how the last whole fetch of the encrypted file at `uri` ended:
    /// whether its bytes were `altered`, by the hash its event gives.
    pub(super) fn note_altered(&self, uri: &MxcUri, altered: bool) {
        let mut inner = self.inner.lock().unwrap();
        if altered {
            inner.altered.insert(uri.to_owned());
        } else {
            inner.altered.remove(uri);
        }
    }

    /// Whether the file at `uri` was altered when it was last fetched.
    pub(super) fn was_altered(&self, uri: &MxcUri) -> bool {
        self.inner.lock().unwrap().altered.contains(uri)
    }

    /// The file a key names, if it was made here.
    pub(crate) fn sent_file(&self, key: FileKey) -> Option<Arc<SentFile>> {
        self.inner.lock().unwrap().sent_files.get(&key).cloned()
    }

    /// Notes that the message `event`, sent at `sent` in milliseconds since
    /// the Unix epoch, holds the file `key`.
    pub fn holds(&self, event: &EventId, key: FileKey, sent: u64) {
        let mut inner = self.inner.lock().unwrap();
        let events = inner.file_events.entry(key).or_default();
        if !events.contains_key(event) {
            events.insert(event.to_owned(), sent);
        }
    }

    /// The messages seen to hold the file `key`, in any room, the newest
    /// first, and when each was sent.
    pub(crate) fn holders(&self, key: FileKey) -> Vec<(u64, OwnedEventId)> {
        let inner = self.inner.lock().unwrap();
        let events = inner.file_events.get(&key);
        let events = events.into_iter().flatten();
        let mut events: Vec<_> = events.map(|(event, sent)| (*sent, event.clone())).collect();
        events.sort_unstable_by(|a, b| b.cmp(a));
        events
    }

    /// Names the account's own user.
    pub(crate) fn set_own(&self, user: &UserId) {
        self.inner.lock().unwrap().own = Some(user.to_owned());
    }

    /// Whether `user` is the account's own.
    pub(crate) fn is_own(&self, user: &UserId) -> bool {
        self.inner.lock().unwrap().own.as_deref() == Some(user)
    }

    /// What stands for `room`, drawn as a room: `avatar`, and its ID's colour
    /// seed. A room the account is in may be a direct chat, which
    /// `faces::room_face` tells.
    pub fn room_face(&self, room: &RoomId, avatar: Option<&MxcUri>) -> Face {
        self.face(room.as_str(), avatar, false)
    }

    /// What stands for `user`: their avatar, and their ID's colour seed.
    pub fn user_face(&self, user: &UserId, avatar: Option<&MxcUri>) -> Face {
        self.face(user.as_str(), avatar, true)
    }

    fn face(&self, id: &str, avatar: Option<&MxcUri>, person: bool) -> Face {
        Face {
            avatar: self.picture(avatar),
            person,
            seed: seed(id),
        }
    }

    /// The key of `uri`, which may be empty: that is how some servers say
    /// that there is no picture.
    pub(super) fn picture(&self, uri: Option<&MxcUri>) -> Option<AvatarKey> {
        uri.filter(|uri| !uri.as_str().is_empty())
            .map(|uri| self.avatar(uri))
    }

    /// The key of `item` in the timeline of `room` that `generation` names,
    /// made on first sight. A timeline that is built again has another
    /// generation, since it numbers its items from 0 again: a key of the
    /// one before never names another event.
    ///
    /// In a thread's timeline an event keeps its key when the timeline is
    /// built again, so that a row the UI holds is still the same message.
    pub(crate) fn row(&self, room: RoomKey, generation: u64, item: &TimelineItem) -> RowKey {
        let event = item.as_event().and_then(EventTimelineItem::event_id);
        let key = self.row_named(room, generation, &item.unique_id().0, event);
        if let Some(event) = event {
            self.arrivals.shown(room, event, key);
        }
        key
    }

    /// What is told of each row that shows an event.
    pub(super) fn arrivals(&self) -> &arrivals::Rows {
        &self.arrivals
    }

    /// [`Self::row`] of the item with the unique ID `unique`, which shows
    /// `event`, if the server knows it already.
    pub(super) fn row_named(
        &self,
        room: RoomKey,
        generation: u64,
        unique: &str,
        event: Option<&EventId>,
    ) -> RowKey {
        let mut inner = self.inner.lock().unwrap();
        let id = (room, generation, unique.to_owned());
        let event = event
            .filter(|_| super::threads::is_thread(generation))
            .map(|event| (room, event.to_owned()));
        let known = inner.rows.get(&id).copied();
        let before = event.as_ref().and_then(|e| inner.threaded.get(e).copied());
        let key = known.or(before).unwrap_or_else(|| RowKey(inner.fresh()));
        if known.is_none() {
            inner.rows.insert(id, key);
        }
        // An event that was on its way when its row was first seen has a
        // name only now.
        if let Some(event) = event.filter(|_| before != Some(key)) {
            inner.threaded.insert(event, key);
        }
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
        let earlier = inner
            .live
            .insert((room, event.to_owned()), key)
            .filter(|earlier| *earlier != key)?;
        inner.earlier.insert((room, earlier), event.to_owned());
        Some(earlier)
    }

    /// The event for which `key` stood in `room`'s live timeline before that
    /// was built again: for what the user agreed to while it still did.
    pub(crate) fn earlier_event(&self, room: RoomKey, key: RowKey) -> Option<OwnedEventId> {
        let inner = self.inner.lock().unwrap();
        inner.earlier.get(&(room, key)).cloned()
    }

    /// The event whose row in `room`'s live timeline `key` is, or was last
    /// when that timeline was open.
    pub(crate) fn event_of(&self, room: RoomKey, key: RowKey) -> Option<OwnedEventId> {
        let inner = self.inner.lock().unwrap();
        let mut live = inner.live.iter();
        live.find(|((of, _), row)| *of == room && **row == key)
            .map(|((_, event), _)| event.clone())
    }

    /// The event whose row in a thread's timeline of `room` `key` is.
    pub(crate) fn threaded_event(&self, room: RoomKey, key: RowKey) -> Option<OwnedEventId> {
        let inner = self.inner.lock().unwrap();
        let mut threaded = inner.threaded.iter();
        threaded
            .find(|((of, _), row)| *of == room && **row == key)
            .map(|((_, event), _)| event.clone())
    }

    /// Whether the sent message `row` stands in `room`'s timeline or in that
    /// of a thread, for the settings that an act on it reads.
    pub(crate) fn lookup_of(&self, room: RoomKey, row: RowKey) -> LookupFor {
        LookupFor::of(self.threaded_event(room, row).as_ref())
    }
}

/// How many rooms' latest messages are named at once: each reads the store
/// a few times.
const NAMED_AT_ONCE: usize = 16;

/// Converts changes of a room list, in order. The names of those who sent
/// the rooms' latest messages are read from the account's store first
/// (D452), as is what stands for each room (D1380), and nothing is asked of
/// the homeserver.
pub(super) async fn entries(
    keys: &Keys,
    threaded: bool,
    diffs: Vec<VectorDiff<RoomListItem>>,
) -> Vec<VectorDiff<RoomEntry>> {
    let mut items = Vec::new();
    for diff in &diffs {
        diff.clone().map(|item| items.push(item));
    }
    let mut read: VecDeque<(Face, Option<Latest>, UnreadCounts, NotOwn)> = stream::iter(items)
        .map(|item| {
            let keys = keys.clone();
            async move {
                let receipts = item.read_receipts();
                let part = everyone::Part::Room { threaded };
                let not_own = everyone::count(&item, part, &receipts).await;
                let unread = room_counts(&item).await;
                let face = faces::room_face(&keys, &item).await;
                (face, latest(&keys, &item).await, unread, not_own)
            }
        })
        .buffered(NAMED_AT_ONCE)
        .collect()
        .await;
    // The same changes are gone through in the same order as above.
    diffs
        .into_iter()
        .map(|diff| {
            diff.map(|item| {
                let (face, latest, unread, not_own) = read.pop_front().unwrap_or_else(|| {
                    let face = keys.room_face(item.room_id(), None);
                    (face, None, sdk_counts(&item), NotOwn::default())
                });
                entry(keys, &item, face, latest, (unread, not_own))
            })
        })
        .collect()
}

/// Converts a room-list item, with what stands for it, its `latest` message,
/// its unread counts and how many of its mentions are not the user's own.
fn entry(
    keys: &Keys,
    item: &RoomListItem,
    face: Face,
    latest: Option<Latest>,
    (unread, not_own): (UnreadCounts, NotOwn),
) -> RoomEntry {
    let room = keys.room(item.room_id());
    let direct = item.direct_targets_length() != 0;
    let membership = super::actor::membership(item.state());
    let facts = room_facts(room.0, membership, item.is_space(), direct);
    RoomEntry {
        room,
        name: room_name(keys, item).unwrap_or_default(),
        direct,
        highlights: less_quoted(unread.mentions, not_own.quoted),
        everyone: not_own.everyone,
        messages: unread.messages,
        silent: not_own.silent,
        notifications: unread.notifications,
        membership,
        space: facts.is_space,
        encrypted: item.encryption_state().is_encrypted(),
        topic: room_topic(keys, item).filter(|topic| !topic.trim().is_empty()),
        face,
        address: item
            .canonical_alias()
            .map_or_else(|| item.room_id().to_string(), |alias| alias.to_string()),
        direct_with: direct_with(item),
        latest,
    }
}

/// The entry of a room the account is out of, which the room list has no
/// more, as the client's store has the room (D438).
pub(super) async fn out_entry(keys: &Keys, room: Room) -> RoomEntry {
    let item = RoomListItem::from(room);
    let unread = sdk_counts(&item);
    let face = faces::room_face(keys, &item).await;
    entry(keys, &item, face, None, (unread, NotOwn::default()))
}

/// A room-list item's [`RoomActivity`], with the room's key.
pub fn activity(keys: &Keys, item: &RoomListItem) -> (RoomKey, RoomActivity) {
    let activity = RoomActivity {
        at: item
            .latest_event_timestamp()
            .map_or(0, |at| super::notify::not_after_now(at.get().into())),
        silenced: item.cached_user_defined_notification_mode() == Some(RoomNotificationMode::Mute),
    };
    (keys.room(item.room_id()), activity)
}

/// The user IDs a direct room is with, sorted.
fn direct_with(item: &RoomListItem) -> Vec<String> {
    let users = faces::direct_users(item);
    let mut ids: Vec<String> = users.iter().map(ToString::to_string).collect();
    ids.sort();
    ids
}

/// What a message shows, in a timeline or in the preview of a room the
/// account is not in. A `msgtype` the SDK does not know is ruma's
/// `_Custom`, which is hidden from ruma's docs but is the one way it says
/// so.
pub(super) fn message_content(message: &MessageType) -> RowContent {
    match message {
        MessageType::_Custom(_) => RowContent::UnknownMsgType {
            msgtype: message.msgtype().to_owned(),
            body: shown_text(message.body()).to_owned(),
        },
        msgtype => RowContent::Message {
            body: shown_text(message.body()).to_owned(),
            sent_as: SentAs::of(msgtype),
        },
    }
}

/// What a sticker shows: its description, which its picture stands for.
pub(super) fn sticker_content(sticker: &StickerEventContent) -> RowContent {
    RowContent::Message {
        body: sticker.body.clone(),
        sent_as: SentAs::Text,
    }
}

/// What the account's own client shows of an event: its content, as the
/// core timeline or the renderer dispatch reads it.
fn own_content(keys: &Keys, room: RoomKey, event: &EventTimelineItem) -> RowContent {
    if let Some(change) = Change::of(keys, room, event) {
        return RowContent::Change(Arc::new(change));
    }
    match event.content() {
        TimelineItemContent::MsgLike(msg) => match &msg.kind {
            MsgLikeKind::Message(message) => message_content(message.msgtype()),
            MsgLikeKind::Sticker(sticker) => sticker_content(sticker.content()),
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
        TimelineItemContent::CallInvite => RowContent::Typed {
            kind: ContentKind::CallInvite,
        },
        TimelineItemContent::RtcNotification { .. } => RowContent::Typed {
            kind: ContentKind::RtcNotification,
        },
        // `Change::of` answers for every state event.
        TimelineItemContent::MembershipChange(_)
        | TimelineItemContent::ProfileChange(_)
        | TimelineItemContent::OtherState(_)
        | TimelineItemContent::FailedToParseMessageLike { .. }
        | TimelineItemContent::FailedToParseState { .. } => RowContent::Other,
    }
}

/// Whether `event` was deleted, and what it said with it.
fn redacted(event: &EventTimelineItem) -> bool {
    matches!(
        event.content(),
        TimelineItemContent::MsgLike(msg) if matches!(msg.kind, MsgLikeKind::Redacted)
    )
}

/// The JSON of a raw event, as text.
fn json_text<T>(raw: &Raw<T>) -> Arc<str> {
    Arc::from(raw.json().get())
}

/// What a row's text, pictures and file are read from.
#[derive(Clone, Copy)]
pub(super) enum Said<'e> {
    /// A message.
    Message(&'e MessageType),
    /// A sticker.
    Sticker(&'e StickerEventContent),
    /// Neither.
    Nothing,
}

impl<'e> Said<'e> {
    /// What a timeline's item says.
    fn of(event: &'e EventTimelineItem) -> Self {
        let content = event.content();
        match (content.as_message(), content.as_sticker()) {
            (Some(message), _) => Self::Message(message.msgtype()),
            (None, Some(sticker)) => Self::Sticker(sticker.content()),
            (None, None) => Self::Nothing,
        }
    }

    /// The message, if it is one.
    const fn message(self) -> Option<&'e MessageType> {
        match self {
            Self::Message(message) => Some(message),
            Self::Sticker(_) | Self::Nothing => None,
        }
    }
}

/// Which event a file is of, and whose.
#[derive(Clone, Copy)]
pub(super) struct Whose<'e> {
    /// The event, once it has an ID.
    pub(super) event: Option<&'e EventId>,
    /// Whether the account sent it.
    pub(super) own: bool,
    /// Whether it is a local echo.
    pub(super) echo: bool,
    /// When it was sent, as the event says.
    pub(super) time: u64,
}

/// The source of an event that no client holds, from its JSON: one of a
/// room the account is not in (`super::room_preview`), which arrived as the
/// homeserver sent it.
pub(super) fn raw_source(
    keys: &Keys,
    said: Said<'_>,
    whose: Whose<'_>,
    original: Arc<str>,
    latest_edit: Option<Arc<str>>,
    utd: Option<Utd>,
) -> RowSource {
    let (html, caption_html) = (html_body(said), caption_html(said));
    let emoji = html.as_ref().or(caption_html.as_ref());
    RowSource {
        original: Some(original),
        latest_edit,
        encrypted: utd.is_some(),
        emoji: emoji.map_or_else(Arc::default, |html| emoji_in(keys, html)),
        html,
        caption_html,
        addressed: addressed(said),
        image: image(keys, said, false).or_else(|| poster(keys, said, false)),
        file: file(keys, said, whose),
        shield: Shield::None,
        shared: None,
        utd,
        replaces: Replaces::default(),
        unsent: None,
    }
}

/// An event's source, as the account's own client holds it.
fn source(keys: &Keys, event: &EventTimelineItem) -> RowSource {
    let said = Said::of(event);
    let echo = event.is_local_echo();
    let whose = Whose {
        event: event.event_id(),
        own: event.is_own(),
        echo,
        time: event.timestamp().0.into(),
    };
    let (html, caption_html) = (html_body(said), caption_html(said));
    let emoji = html.as_ref().or(caption_html.as_ref());
    let mut emoji = emoji.map_or_else(Vec::new, |html| emoji_in(keys, html).to_vec());
    let original = event.original_json().map(json_text);
    let latest_edit = event.latest_edit_json().map(json_text);
    for picture in super::buttons::pictures(original.as_deref(), latest_edit.as_deref()) {
        let uri: Arc<str> = super::previews::uri(&picture.image).as_str().into();
        let known = emoji.iter_mut().find(|emoji| emoji.uri == uri);
        let encrypted = picture.is_encrypted();
        let preview = || keys.preview(picture.clone());
        match known {
            // The text's emoji at an encrypted file's address is that file.
            Some(known) if encrypted => known.preview = preview(),
            Some(_) => {}
            None => {
                let preview = preview();
                emoji.push(RowEmoji { uri, preview });
            }
        }
    }
    let info = event.encryption_info();
    let closed = is_closed(event);
    let (shield, shared) = if closed {
        // matrix-sdk-ui takes it for one that was sent in the clear.
        (Shield::None, None)
    } else {
        shared(keys, event, info, event.get_shield(false))
    };
    RowSource {
        original,
        latest_edit,
        encrypted: closed || info.is_some(),
        emoji: emoji.into(),
        html,
        caption_html,
        addressed: addressed(said),
        image: image(keys, said, echo).or_else(|| poster(keys, said, echo)),
        file: file(keys, said, whose),
        shield,
        shared,
        utd: event.content().as_unable_to_decrypt().map(utd_of),
        replaces: Replaces::of(event),
        unsent: Unsent::of(event),
    }
}

/// Whether `event` is a change of the room that is still encrypted.
fn is_closed(event: &EventTimelineItem) -> bool {
    matches!(
        event.content(),
        TimelineItemContent::OtherState(state)
            if state.content().event_type() == StateEventType::RoomEncrypted
    )
}

/// The shield of `event`, which Kyubi decrypted itself with `info`, and who
/// shared its key, as of a message that matrix-sdk decrypted.
pub(super) fn vouched(
    keys: &Keys,
    event: &EventTimelineItem,
    info: &EncryptionInfo,
) -> (Shield, Option<Arc<SharedKey>>) {
    let state = info.verification_state.to_shield_state_lax().into();
    shared(keys, event, Some(info), state)
}

/// The shield of `event` and who shared its key, where that wasn't its
/// sender's device.
fn shared(
    keys: &Keys,
    event: &EventTimelineItem,
    info: Option<&EncryptionInfo>,
    state: TimelineEventShieldState,
) -> (Shield, Option<Arc<SharedKey>>) {
    let forwarder = info
        .and_then(|info| info.forwarder.as_ref())
        .map(|forwarder| &forwarder.user_id);
    let (shield, says) = shield_of(event.is_own(), forwarder.is_some(), state);
    let shared = forwarder.zip(says).map(|(user, says)| {
        let profile = event.forwarder_profile();
        Arc::new(SharedKey {
            by: person_of(keys, user, profile.unwrap_or(&TimelineDetails::Unavailable)),
            by_sender: user == event.sender(),
            says,
        })
    });
    (shield, shared)
}

/// The row's form of a shield matrix-sdk-ui gives, without the SDK's
/// message, and what the row says of who shared the key, both as the core
/// decides (HX-18): `own` is whether the message's sender is the account's
/// user, `shared` whether it is known who shared its key. The key pool
/// converts the decrypting account's shield for a pooled row with it too
/// (D135).
pub(crate) fn shield_of(
    own: bool,
    shared: bool,
    state: TimelineEventShieldState,
) -> (Shield, Option<SharedWords>) {
    let given = match state {
        TimelineEventShieldState::None => SdkShield::Nothing,
        TimelineEventShieldState::Grey { code } => SdkShield::Grey(core_code(code)),
        TimelineEventShieldState::Red { code } => SdkShield::Red(core_code(code)),
    };
    let says = row_says(own, shared, given);
    let code = says.reason.map_or(KEY_SHARED, shield_code);
    let shield = match says.look {
        ShieldLook::Nothing => Shield::None,
        ShieldLook::Grey => Shield::Grey(code),
        ShieldLook::Red => Shield::Red(code),
    };
    (shield, says.shared)
}

/// A message's plain text as it is shown and copied: without the white
/// space around it, which some clients and bridges send (D708).
fn shown_text(body: &str) -> &str {
    body.trim()
}

/// A message's HTML `formatted_body`, for the msgtypes that carry one.
fn html_body(said: Said<'_>) -> Option<Arc<str>> {
    let formatted = match said.message()? {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Notice(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    (formatted.format == MessageFormat::Html).then(|| Arc::from(formatted.body.as_str()))
}

/// The custom emoji in `html`: each `img` that names the emoji attribute,
/// whatever its value, and has a Matrix content address (D510). None where
/// the HTML costs too much to parse: they are then their names.
fn emoji_in(keys: &Keys, html: &str) -> Arc<[RowEmoji]> {
    if !names(html, EMOTICON) {
        return Arc::default();
    }
    let mut found: Vec<RowEmoji> = Vec::new();
    for token in one_line::tokens_of(html).unwrap_or_default() {
        let HtmlToken::Open { tag, attrs } = token else {
            continue;
        };
        if tag != "img" || !attrs.iter().any(|attr| attr.name == EMOTICON) {
            continue;
        }
        let Some(src) = attrs.into_iter().find(|attr| attr.name == "src") else {
            continue;
        };
        if found.iter().any(|emoji| *emoji.uri == *src.value) {
            continue;
        }
        if let Some(preview) = picture(keys, &src.value) {
            found.push(RowEmoji {
                uri: Arc::from(src.value),
                preview,
            });
        }
    }
    found.into()
}

/// The small picture at `address`, when that is a Matrix content address.
pub(super) fn picture(keys: &Keys, address: &str) -> Option<PreviewKey> {
    kyubi_core::ids::MxcUri::parse(address).ok()?;
    Some(keys.preview(PreviewFiles::small(MediaSource::Plain(address.into()))))
}

/// What stands for a message that may hold a spoiler where nothing has read
/// its formatted body, or where a view cannot reveal the spoiler.
pub const SPOILER_TEXT: &str = "Message with a spoiler";

/// Whether `html` may hold a spoiler: it names `data-mx-spoiler` anywhere,
/// in any ASCII case. The parser lowercases attribute names and decodes no
/// entity in one, so every spoiler the sanitizer keeps passes this test;
/// text that merely mentions the name passes it too, which only hides
/// more.
pub fn may_hold_spoiler(html: &str) -> bool {
    names(html, "data-mx-spoiler")
}

/// Whether `html` holds `name` anywhere, in any ASCII case.
fn names(html: &str, name: &str) -> bool {
    html.as_bytes()
        .windows(name.len())
        .any(|w| w.eq_ignore_ascii_case(name.as_bytes()))
}

/// A message's plain `body` where it stands as a line of text: with the word
/// "Drawing" for each code block tagged `svg`, whose markup says nothing there
/// (D932). Most bodies hold nothing like it, and are not read for one.
#[must_use]
pub fn body_as_line(body: &str) -> String {
    if names(body, "svg") {
        kyubi_core::decoding::code_block::without_drawings(body)
    } else {
        body.to_owned()
    }
}

/// A message's text for a view that quotes it and cannot reveal a spoiler,
/// such as the quote over a reply and a thread's summary: its plain `body`,
/// as [`body_as_line`] reads it,
/// or [`SPOILER_TEXT`] when its formatted body or caption may hold a
/// spoiler, whose text `body` gives in the clear.
pub(crate) fn quoted_text(message: &MessageType) -> String {
    let html = super::notify::html_body(message);
    if names(message.body(), "svg") && !html.as_deref().is_some_and(may_hold_spoiler) {
        return body_as_line(message.body());
    }
    if html.as_deref().is_some_and(may_hold_spoiler) {
        SPOILER_TEXT.to_owned()
    } else {
        shown_text(message.body()).to_owned()
    }
}

/// [`quoted_text`] of a message, or a sticker's description; `None` for
/// anything else.
pub(crate) fn quoted(content: &TimelineItemContent) -> Option<String> {
    match content.as_message() {
        Some(message) => Some(quoted_text(message.msgtype())),
        None => content.as_sticker().map(|s| s.content().body.clone()),
    }
}

/// A media message's HTML formatted caption.
fn caption_html(said: Said<'_>) -> Option<Arc<str>> {
    let formatted = match said.message()? {
        MessageType::Audio(content) => content.formatted.as_ref(),
        MessageType::File(content) => content.formatted.as_ref(),
        MessageType::Image(content) => content.formatted.as_ref(),
        MessageType::Video(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    (formatted.format == MessageFormat::Html).then(|| Arc::from(formatted.body.as_str()))
}

/// A message's text, or a media message's caption, where it has no HTML and
/// holds a link that somebody typed (D266, D269).
fn addressed(said: Said<'_>) -> Option<Arc<str>> {
    if html_body(said).or_else(|| caption_html(said)).is_some() {
        return None;
    }
    let text = match said.message()? {
        MessageType::Text(content) => content.body.as_str(),
        MessageType::Notice(content) => content.body.as_str(),
        MessageType::Emote(content) => content.body.as_str(),
        MessageType::Audio(content) => content.caption()?,
        MessageType::File(content) => content.caption()?,
        MessageType::Image(content) => content.caption()?,
        MessageType::Video(content) => content.caption()?,
        _ => return None,
    };
    let text = shown_text(text);
    (!typed_links(text).is_empty()).then(|| Arc::from(text))
}

/// The picture that the sender of a video sent along with it. It is fetched
/// and drawn as an image message's image is; a video without one has none,
/// since the video itself is fetched only to be played. `echo` says that the
/// message is a local echo.
fn poster(keys: &Keys, said: Said<'_>, echo: bool) -> Option<RowImage> {
    let MessageType::Video(content) = said.message()? else {
        return None;
    };
    let info = content.info.as_deref()?;
    let source = info.thumbnail_source.clone()?;
    let small = info.thumbnail_info.as_deref();
    let bytes = small.and_then(|info| info.size).map(u64::from);
    // The video's own shape where it says so: some programs send a square.
    let size = sides(info.width, info.height)
        .or_else(|| small.and_then(|info| sides(info.width, info.height)));
    Some(RowImage {
        preview: keys.preview(PreviewFiles {
            pending: echo && unsent(&source),
            image: source,
            bytes,
            thumbnail: None,
            thumbnail_bytes: None,
            drawing: None,
            small: false,
        }),
        size,
        bytes,
        captioned: content.caption().is_some(),
        sticker: false,
        moves: Some(false),
        kind: image_kind(small.and_then(|info| info.mimetype.as_deref())),
        drawing: false,
    })
}

/// A declared width and height, where both are there and neither is zero.
fn sides(width: Option<UInt>, height: Option<UInt>) -> Option<(u32, u32)> {
    let side = |side: Option<UInt>| u32::try_from(u64::from(side?)).ok().filter(|s| *s > 0);
    side(width).zip(side(height))
}

/// The image of an image message or a sticker. `echo` says that it is a
/// local echo.
fn image(keys: &Keys, said: Said<'_>, echo: bool) -> Option<RowImage> {
    let (source, info, captioned, sticker) = match said {
        Said::Sticker(content) => {
            let source = MediaSource::from(content.source.clone());
            (source, Some(&content.info), false, true)
        }
        Said::Message(MessageType::Image(content)) => {
            let captioned = content.caption().is_some();
            let source = content.source.clone();
            (source, content.info.as_deref(), captioned, false)
        }
        Said::Message(_) | Said::Nothing => return None,
    };
    let bytes = info.and_then(|info| info.size).map(u64::from);
    let thumbnail = info.and_then(|info| info.thumbnail_info.as_deref());
    let declared = info.and_then(|info| info.mimetype.as_deref());
    let size = info.and_then(|info| sides(info.width, info.height));
    let drawing = declares_drawing(declared.unwrap_or_default()).then(|| {
        if sticker {
            DrawnFor::Sticker
        } else {
            let declared = size.map(|(width, height)| width.max(height));
            DrawnFor::Message { declared }
        }
    });
    Some(RowImage {
        preview: keys.preview(PreviewFiles {
            pending: echo && unsent(&source),
            image: source,
            bytes,
            thumbnail: info.and_then(|info| info.thumbnail_source.clone()),
            thumbnail_bytes: thumbnail.and_then(|info| info.size).map(u64::from),
            drawing,
            small: false,
        }),
        size,
        bytes,
        captioned,
        sticker,
        moves: info.and_then(|info| info.is_animated),
        kind: image_kind(info.and_then(|info| info.mimetype.as_deref())),
        drawing: matches!(drawing, Some(DrawnFor::Message { .. })),
    })
}

/// What a media message says of its file.
pub(super) struct NamedFile<'a> {
    kind: FileKind,
    source: &'a MediaSource,
    name: &'a str,
    bytes: Option<u64>,
    mime: Option<&'a str>,
    captioned: bool,
    message: &'a MessageType,
}

impl<'a> NamedFile<'a> {
    /// The file a message of this kind names, if it is a media message.
    pub(super) fn of(message: &'a MessageType) -> Option<Self> {
        let (kind, source, name, bytes, mime, captioned) = match message {
            MessageType::Image(content) => (
                FileKind::Image,
                &content.source,
                content.filename(),
                content.info.as_deref().and_then(|info| info.size),
                content
                    .info
                    .as_deref()
                    .and_then(|info| info.mimetype.as_deref()),
                content.caption().is_some(),
            ),
            MessageType::Video(content) => (
                FileKind::Video,
                &content.source,
                content.filename(),
                content.info.as_deref().and_then(|info| info.size),
                content
                    .info
                    .as_deref()
                    .and_then(|info| info.mimetype.as_deref()),
                content.caption().is_some(),
            ),
            MessageType::Audio(content) => (
                FileKind::Audio,
                &content.source,
                content.filename(),
                content.info.as_deref().and_then(|info| info.size),
                content
                    .info
                    .as_deref()
                    .and_then(|info| info.mimetype.as_deref()),
                content.caption().is_some(),
            ),
            MessageType::File(content) => (
                FileKind::File,
                &content.source,
                content.filename(),
                content.info.as_deref().and_then(|info| info.size),
                content
                    .info
                    .as_deref()
                    .and_then(|info| info.mimetype.as_deref()),
                content.caption().is_some(),
            ),
            _ => return None,
        };
        Some(Self {
            kind,
            source,
            name,
            bytes: bytes.map(u64::from),
            mime,
            captioned,
            message,
        })
    }

    /// The file as the account's interner knows it. `own` says that the
    /// account sent the message, `pending` that it is still being uploaded.
    pub(super) fn sent(&self, own: bool, pending: bool) -> SentFile {
        SentFile {
            source: self.source.clone(),
            name: self.name.to_owned(),
            bytes: self.bytes,
            pending,
            own,
            picture: super::downloads::declares_picture(self.kind, self.mime),
            said: super::same_file::Said::of(self.message),
        }
    }
}

/// The file of a media message or a sticker.
fn file(keys: &Keys, said: Said<'_>, whose: Whose<'_>) -> Option<RowFile> {
    if let Said::Sticker(content) = said {
        let bytes = content.info.size.map(u64::from);
        return Some(RowFile {
            file: keys.file(SentFile {
                source: MediaSource::from(content.source.clone()),
                name: content.body.clone(),
                bytes,
                pending: false,
                own: whose.own,
                // Mostly a pack's and sent many times: looked at when it is
                // asked for, and not fetched for it (D581).
                picture: false,
                said: None,
            }),
            kind: FileKind::Image,
            name: Arc::from(content.body.as_str()),
            bytes,
            length: None,
            captioned: false,
            text: TextClaim::Nothing,
            drawing: None,
        });
    }
    let message = said.message()?;
    let mut named = NamedFile::of(message)?;
    let length = match message {
        MessageType::Video(content) => content.info.as_deref().and_then(|info| info.duration),
        MessageType::Audio(content) => content.info.as_deref().and_then(|info| info.duration),
        _ => None,
    };
    let length = length.and_then(|length| u64::try_from(length.as_millis()).ok());
    let text = match named.kind {
        FileKind::File => text_claim(named.name, named.mime.unwrap_or_default()),
        _ => TextClaim::Nothing,
    };
    // A sender's program that doesn't know a kind of video sends it as a file.
    if named.kind == FileKind::File && text == TextClaim::Nothing {
        named.kind = match play_claim(named.name, named.mime.unwrap_or_default()) {
            PlayClaim::Video => FileKind::Video,
            PlayClaim::Sound => FileKind::Audio,
            PlayClaim::Nothing => FileKind::File,
        };
    }
    let pending = whose.echo && unsent(named.source);
    let claims =
        named.kind == FileKind::File && claims_drawing(named.name, named.mime.unwrap_or_default());
    // No event's thumbnail is asked for: the file is what is drawn.
    let drawing = claims.then(|| {
        keys.preview(PreviewFiles {
            pending,
            image: named.source.clone(),
            bytes: named.bytes,
            thumbnail: None,
            thumbnail_bytes: None,
            drawing: Some(DrawnFor::Message { declared: None }),
            small: false,
        })
    });
    let sent = named.sent(whose.own, pending);
    let key = if text == TextClaim::Nothing {
        keys.file(sent)
    } else {
        keys.text_file(sent)
    };
    if let Some(event) = whose.event {
        keys.holds(event, key, whose.time);
    }
    Some(RowFile {
        file: key,
        kind: named.kind,
        name: Arc::from(named.name),
        bytes: named.bytes,
        length,
        captioned: named.captioned,
        text,
        drawing,
    })
}

/// The core's form of a shield code.
const fn core_code(code: TimelineEventShieldStateCode) -> ShieldCode {
    use TimelineEventShieldStateCode as Code;
    match code {
        Code::AuthenticityNotGuaranteed => ShieldCode::AuthenticityNotGuaranteed,
        Code::UnknownDevice => ShieldCode::UnknownDevice,
        Code::UnsignedDevice => ShieldCode::UnsignedDevice,
        Code::UnverifiedIdentity => ShieldCode::UnverifiedIdentity,
        Code::VerificationViolation => ShieldCode::VerificationViolation,
        Code::MismatchedSender => ShieldCode::MismatchedSender,
        Code::SentInClear => ShieldCode::SentInClear,
    }
}

/// A shield code's name.
const fn shield_code(code: ShieldCode) -> &'static str {
    match code {
        ShieldCode::AuthenticityNotGuaranteed => "authenticity not guaranteed",
        ShieldCode::UnknownDevice => "unknown device",
        ShieldCode::UnsignedDevice => "unsigned device",
        ShieldCode::UnverifiedIdentity => "unverified identity",
        ShieldCode::VerificationViolation => "verification violation",
        ShieldCode::MismatchedSender => "mismatched sender",
        ShieldCode::SentInClear => "sent in clear",
    }
}

/// Converts an item of `room`'s timeline, built for the `generation`th
/// time, with what the key pool holds for it, if it took the row. What the
/// row shows follows the core's `row_standing` (KS-33), from what the
/// account's own client answers for it and what the pool holds: an item
/// the client does not hold as undecryptable is the client's own, and for
/// one it does, the answer is the pool's record of the row, or not known
/// for a row the pool did not take. The account's own decryption and its
/// own refusal win, and so does a row whose answer is not known.
pub fn row(
    keys: &Keys,
    room: RoomKey,
    generation: u64,
    item: &Arc<TimelineItem>,
    pool: Option<PoolEntry>,
) -> TimelineRow {
    let key = keys.row(room, generation, item);
    let Some(event) = item.as_event() else {
        return TimelineRow {
            key,
            sender: None,
            sender_name: String::new(),
            sender_id: None,
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Virtual(divider(item)),
            pool: None,
            source: None,
            pooled_html: None,
            fallback: None,
            poll: None,
            thread: None,
            pinned: false,
            time: None,
            face: Face::default(),
            mention: false,
            everyone: false,
            edited: false,
            reply: None,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
    };
    let (sender_name, sender_id, face) = person(keys, event.sender(), event.sender_profile());
    let send_state = match event.send_state() {
        None => SendState::Remote,
        Some(EventSendState::NotSentYet { .. }) => SendState::Sending,
        Some(EventSendState::Sent { .. }) => SendState::Sent,
        Some(EventSendState::SendingFailed { error, .. }) => {
            SendState::Failed(SendFailure::of(error))
        }
    };
    let undecryptable = event.content().is_unable_to_decrypt();
    let (own, mark) = match pool {
        Some(entry) => (item_own(undecryptable, Some(entry.own)), entry.mark),
        None => (item_own(undecryptable, None), None),
    };
    let result = mark.as_ref().map_or(PoolResult::Nothing, PoolMark::result);
    let mut pooled_text = None;
    let mut pooled_html = None;
    let (content, pool) = match (row_standing(own, result), mark) {
        // The client's own refusal, or a row whose answer is not known:
        // it shows as the client holds it.
        (RowStanding::Own, _) if undecryptable => (RowContent::Undecryptable, None),
        (RowStanding::Own, _) if !counts(event) => (RowContent::Other, None),
        (RowStanding::Own, _) => (own_content(keys, room, event), None),
        (
            RowStanding::Pooled,
            Some(PoolMark::Shown {
                by,
                room,
                content,
                shield,
            }),
        ) => (
            match content {
                PooledContent::Message {
                    body,
                    sent_as,
                    html,
                } => {
                    pooled_html = html;
                    RowContent::Message { body, sent_as }
                }
                PooledContent::Dispatched { event_type, text } => {
                    pooled_text = Some(text);
                    RowContent::OtherMessageLike { event_type }
                }
                PooledContent::Other => RowContent::Other,
            },
            Some(RowPool::Shown { by, room, shield }),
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
    let source = pool.is_none().then(|| {
        let mut source = with_own_answer(source(keys, event), own);
        // What is left of a deleted message has nothing to vouch for.
        if redacted(event) {
            source.shield = Shield::None;
        }
        Arc::new(source)
    });
    let fallback = pooled_text.or_else(|| {
        content
            .is_dispatched()
            .then(|| {
                source
                    .as_deref()
                    .and_then(RowSource::latest)
                    .map(|json| Arc::new(FallbackText::from_json(json)))
            })
            .flatten()
    });
    TimelineRow {
        key,
        sender: Some(keys.user(event.sender())),
        sender_name,
        sender_id,
        own: event.is_own(),
        send_state,
        content,
        pool,
        source,
        pooled_html,
        fallback,
        poll: None,
        thread: None,
        pinned: false,
        time: Some(u64::from(event.timestamp().0)),
        face,
        mention: event.is_highlighted() && !redacted(event),
        everyone: false,
        edited: edited(event.content()),
        reply: reply(keys, room, event.content()).map(Arc::new),
        reactions: reactions(keys, event),
        readers: Vec::new(),
    }
}

/// What an item that is no event marks.
fn divider(item: &TimelineItem) -> Divider {
    match item.as_virtual() {
        Some(VirtualTimelineItem::DateDivider(day)) => Divider::Day(u64::from(day.0)),
        Some(VirtualTimelineItem::ReadMarker) => Divider::ReadMarker,
        Some(VirtualTimelineItem::TimelineStart) | None => Divider::Start,
    }
}

/// A sender's name, or the user ID when no profile gives one; the user ID
/// to draw after a name that is not it (D123); and what stands for them.
fn person(
    keys: &Keys,
    user: &UserId,
    profile: &TimelineDetails<Profile>,
) -> (String, Option<String>, Face) {
    let profile = match profile {
        TimelineDetails::Ready(profile) => Some(profile),
        _ => None,
    };
    let face = keys.user_face(user, profile.and_then(|p| p.avatar_url.as_deref()));
    match profile.and_then(|p| p.display_name.clone()) {
        Some(name) => (name, Some(user.to_string()), face),
        None => (user.to_string(), None, face),
    }
}

/// [`person`], as a [`Person`].
pub(super) fn person_of(keys: &Keys, user: &UserId, profile: &TimelineDetails<Profile>) -> Person {
    let (name, id, face) = person(keys, user, profile);
    Person {
        user: keys.user(user),
        name,
        id,
        face,
    }
}

/// Whether a message was edited, as the SDK aggregated it.
fn edited(content: &TimelineItemContent) -> bool {
    content
        .as_message()
        .is_some_and(matrix_sdk_ui::timeline::Message::is_edited)
}

/// The preview of the message an event replies to, if it is a reply. The
/// SDK fills it from the timeline's own items; for one that is not there it
/// is what the account has found of it so far ([`Quotes::preview`]).
fn reply(keys: &Keys, room: RoomKey, content: &TimelineItemContent) -> Option<ReplyPreview> {
    let InReplyToDetails { event_id, event } = content.in_reply_to()?;
    Some(match event {
        TimelineDetails::Ready(event) => keys.quotes.loaded(keys, room, &event_id, &event),
        _ => keys.quotes.preview(keys, room, &event_id),
    })
}

/// The reactions to an event, in the SDK's order, those that mean one emoji
/// together (D513). Who sent each is filled in by `account::readers`.
fn reactions(keys: &Keys, event: &EventTimelineItem) -> Vec<Reaction> {
    let own = keys.inner.lock().unwrap().own.clone();
    Reacted::to(event, own.as_deref())
        .shown()
        .map(|(key, one)| Reaction {
            key: key.to_owned(),
            count: one.people.len(),
            own: one.own,
            image: picture(keys, key),
            people: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::owned_event_id;

    use matrix_sdk::ruma::events::room::message::{MessageType, TextMessageEventContent};

    use super::{
        KEY_SHARED, Keys, RoomKey, RowContent, SPOILER_TEXT, SharedWords, Shield,
        TimelineEventShieldState, TimelineEventShieldStateCode, message_content, quoted_text,
        shield_of, shown_text,
    };

    /// A row whose key somebody shared has a shield and says so, keeps a red
    /// one, and is the SDK's where nobody did (D1102, HX-18).
    #[test]
    fn a_shared_key_shows_in_the_shield() {
        let none = TimelineEventShieldState::None;
        let red = TimelineEventShieldState::Red {
            code: TimelineEventShieldStateCode::MismatchedSender,
        };
        let grey = TimelineEventShieldState::Grey {
            code: TimelineEventShieldStateCode::AuthenticityNotGuaranteed,
        };
        let of = |own, shared, state| {
            let (shield, says) = shield_of(own, shared, state);
            let says = says.map(|says| match says {
                SharedWords::SaysFromYou => "from you",
                SharedWords::CannotTell => "cannot tell",
            });
            (shield, says)
        };
        let general = Shield::Grey("authenticity not guaranteed");
        assert_eq!(of(false, false, none), (Shield::None, None));
        assert_eq!(of(false, false, grey), (general, None));
        let shared = Shield::Grey(KEY_SHARED);
        assert_eq!(of(false, true, grey), (shared, Some("cannot tell")));
        assert_eq!(of(true, true, none), (shared, Some("from you")));
        let mismatched = Shield::Red("mismatched sender");
        assert_eq!(of(false, true, red), (mismatched, Some("cannot tell")));
    }

    /// D708: a plain message loses the white space around it, and none in
    /// it.
    #[test]
    fn plain_text_is_shown_without_the_white_space_around_it() {
        assert_eq!(shown_text("\n\n one\n\n  two \t\n"), "one\n\n  two");
        assert_eq!(shown_text(" \n"), "");
        let plain = MessageType::Text(TextMessageEventContent::plain("hello \n"));
        assert_eq!(quoted_text(&plain), "hello");
        // In a timeline and in a preview alike.
        let shown = message_content(&plain);
        assert!(matches!(shown, RowContent::Message { body, .. } if body == "hello"));
    }

    /// A quote over a reply and a thread's summary cannot reveal a spoiler,
    /// so they never give its text (B441).
    #[test]
    fn a_quoted_message_never_gives_its_spoiler() {
        let quoted = |html: &str| {
            quoted_text(&MessageType::Text(TextMessageEventContent::html(
                "the end: secret",
                html,
            )))
        };
        assert_eq!(
            quoted("the end: <span DATA-MX-spoiler>secret</span>"),
            SPOILER_TEXT
        );
        assert_eq!(quoted("the <b>end</b>: secret"), "the end: secret");
    }

    /// A rebuilt timeline's row of an event gets a new key, and `carry`
    /// names the key the event's row had before, once; the same key again,
    /// another room's row and another event name none.
    #[test]
    fn carry_names_the_key_an_event_s_row_had_before() {
        let keys = Keys::default();
        let event = owned_event_id!("$one:example.org");
        let other = owned_event_id!("$two:example.org");
        let (room, elsewhere) = (RoomKey(1), RoomKey(2));
        let first = keys.row_named(room, 0, "item-0", Some(&event));
        let rebuilt = keys.row_named(room, 1, "item-0", Some(&event));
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

    /// B614: an event of a thread keeps its row's key when the thread's
    /// timeline is built again and numbers its items anew, also one that was
    /// on its way when its row was first seen. No other row has that key.
    #[test]
    fn a_thread_s_event_keeps_its_key() {
        let keys = Keys::default();
        let room = RoomKey(1);
        let root = owned_event_id!("$root:example.org");
        let one = owned_event_id!("$one:example.org");
        let two = owned_event_id!("$two:example.org");
        let build = |n| super::super::threads::generation(n);
        let row = |n, unique, event: Option<&super::EventId>| {
            keys.row_named(room, build(n), unique, event)
        };
        let first = row(1, "0", Some(&root));
        let day = row(1, "1", None);
        let earlier = row(1, "2", Some(&one));
        let sending = row(1, "3", None);
        assert_eq!(row(1, "3", Some(&two)), sending, "it has arrived");

        assert_eq!(row(2, "0", Some(&root)), first);
        assert_eq!(row(2, "1", Some(&one)), earlier);
        assert_eq!(row(2, "2", Some(&two)), sending);
        assert_eq!(row(2, "2", Some(&two)), sending, "asked again");
        assert_ne!(row(2, "3", None), day);
        let live = keys.row_named(room, 0, "0", Some(&root));
        assert_ne!(live, first, "the room's own row is another");
    }
}
