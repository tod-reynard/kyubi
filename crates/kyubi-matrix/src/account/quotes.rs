// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages that replies and drafts of one account answer, where the
//! panel that shows the reply has not loaded them
//! ([D690, D691, D692](../../../../docs/architecture.md#decision-records);
//! [verification.md §139](../../../../docs/verification.md#139-the-message-a-reply-answers)).
//!
//! matrix-sdk-ui fills the quote over a reply from its timeline's own items.
//! For the others [`Quotes`] keeps one [`Replied`] a message, by a number the
//! UI names it with, and what was found of it. A row conversion that meets
//! such a reply reads it here (`Quotes::preview`), and by doing so has it
//! looked for. The account's one `Runner` does the looking: in the event
//! cache's store first, which asks nobody, and then, when the UI says that
//! the account's turn has come (D332), at the account's own homeserver
//! (egress row 1).
//!
//! When the homeserver is asked, what an answer changes and what a quote
//! shows are the core's answers (`kyubi_core::replied`, RP-1 to RP-11);
//! which edit stands is too (`kyubi_core::message_search`, MS-9). This file
//! is SDK glue and conversion (D18).
//!
//! What was found is content: it is in memory only, until the account stops,
//! and neither it nor an identifier is in a log or a `Debug` output.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::{Stream, StreamExt as _};
use kyubi_core::account_state::AccountState;
use kyubi_core::key_pool::{PoolResult, RowStanding, row_standing};
use kyubi_core::message_search::{EditSeen, standing_edit};
use kyubi_core::replied::{
    Answer, Found, Input, QuoteShown, Quoted, Replied, ReplyBell, Stage, quote_shown, reply_bell,
};
use kyubi_core::send_queue::switch_due;
use kyubi_core::sync_restart::restart_due;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::{EncryptionInfo, TimelineEvent, UnsignedEventLocation};
use matrix_sdk::event_cache::{EventCache, RoomEventCacheGenericUpdate};
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::poll::unstable_start::{
    OriginalSyncUnstablePollStartEvent, UnstablePollStartEventContent,
};
use matrix_sdk::ruma::events::relation::RelationType;
use matrix_sdk::ruma::events::room::encrypted::{self, OriginalSyncRoomEncryptedEvent};
use matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback;
use matrix_sdk::ruma::events::room::message::{
    AddMentions, ForwardThread, MessageType, OriginalSyncRoomMessageEvent, Relation, ReplyMetadata,
    ReplyWithinThread, RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::room::redaction::SyncRoomRedactionEvent;
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_base::check_validity_of_replacement_events;
use matrix_sdk_ui::timeline::{
    EmbeddedEvent, MsgLikeContent, MsgLikeKind, Profile, TimelineDetails, TimelineItemContent,
};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Sleep;
use tracing::Instrument as _;

use super::actor::{AccountEvent, StateCell, next_change};
use super::history_share::{ImportedKeys, keys_received};
use super::notify::html_body;
use super::one_line::{Lines, OneLine, Run, one_line};
use super::readers::{MemberChanges, Members, next_members, person_in};
use super::rows::{
    self, ContentKind, Keys, Person, PoolEntry, PoolMark, ReplyPreview, RoomKey, RowContent,
    RowKey, RowPool, SPOILER_TEXT, TimelineRow, may_hold_spoiler, quoted_text,
};
use crate::fault;
use crate::key_pool::{self, PooledContent, Seat, item_own};
use crate::log_events;

/// How long the homeserver has to answer for one message. The account asks
/// for no other meanwhile.
const ANSWER_WAITS: Duration = Duration::from_secs(30);

/// How long after a change of a room's messages on this device they are
/// looked through again, so that a busy room is not read for each of them.
const SETTLE: Duration = Duration::from_millis(300);

/// What a quote says of a message that was found.
#[derive(Clone, PartialEq, Eq)]
pub enum QuoteText {
    /// Its text; for a poll the question, for a sticker its description.
    Said(String),
    /// Its formatted text on one line (D696).
    Line(Arc<[Run]>),
    /// A location was shared.
    Location,
    /// A sticker without a description.
    Sticker,
    /// Nothing that could be read out.
    Wordless,
}

impl std::fmt::Debug for QuoteText {
    /// Without the text, which is message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Said(_) => "Said(..)",
            Self::Line(_) => "Line(..)",
            Self::Location => "Location",
            Self::Sticker => "Sticker",
            Self::Wordless => "Wordless",
        })
    }
}

impl QuoteText {
    /// `text`, or `other` where it is blank.
    fn said(text: String, other: Self) -> Self {
        if text.trim().is_empty() {
            other
        } else {
            Self::Said(text)
        }
    }

    /// What a message says whose formatted body comes to `line`: that, or
    /// `body` where it has nothing to draw, as the message itself does.
    fn of_line(line: Option<OneLine>, body: impl FnOnce() -> String) -> Self {
        match line {
            Some(OneLine::Runs(runs)) => Self::Line(runs),
            // The plain body would show what the line leaves out.
            Some(OneLine::LeftOut) => Self::Wordless,
            Some(OneLine::Body) | None => Self::said(body(), Self::Wordless),
        }
    }

    /// What a message says. Its custom emoji are asked for as the message's
    /// own are.
    pub(super) fn of_message(keys: &Keys, message: &MessageType) -> Self {
        match message {
            MessageType::Location(_) => Self::Location,
            message => {
                let line = html_body(message).map(|html| {
                    let lines = &keys.quotes().lines;
                    lines.line(&html, |address| rows::picture(keys, address))
                });
                Self::of_line(line, || quoted_text(message))
            }
        }
    }

    /// What a sticker says.
    pub(super) fn of_sticker(sticker: &StickerEventContent) -> Self {
        Self::said(sticker.body.clone(), Self::Sticker)
    }

    /// What a poll says, given as the JSON of its event: its question.
    pub(super) fn of_poll(json: &str) -> Self {
        match serde_json::from_str(json) {
            Ok(AnySyncTimelineEvent::MessageLike(event)) => match event.original_content() {
                Some(AnyMessageLikeEventContent::UnstablePollStart(poll)) => Self::of_start(&poll),
                _ => Self::Wordless,
            },
            _ => Self::Wordless,
        }
    }

    /// The question that a poll's event or an edit of it asks.
    fn of_start(poll: &UnstablePollStartEventContent) -> Self {
        let question = match poll {
            UnstablePollStartEventContent::New(poll) => &poll.poll_start.question,
            UnstablePollStartEventContent::Replacement(edit) => {
                &edit.relates_to.new_content.poll_start.question
            }
            _ => return Self::Wordless,
        };
        Self::said(question.text.clone(), Self::Wordless)
    }

    /// What the message of `row` says, of the custom emoji that the row
    /// shows. It parses the message's HTML.
    fn of_row(row: &TimelineRow) -> Self {
        let source = row.source.as_deref();
        let body = match &row.content {
            RowContent::Message { body, .. } | RowContent::UnknownMsgType { body, .. } => body,
            RowContent::Typed {
                kind: ContentKind::Poll,
            } => {
                let json = source.and_then(|s| s.latest_edit.as_ref().or(s.original.as_ref()));
                return json.map_or(Self::Wordless, |json| Self::of_poll(json));
            }
            RowContent::Typed {
                kind: ContentKind::LiveLocation,
            } => return Self::Location,
            _ => return Self::Wordless,
        };
        let html = row.rich_html();
        let emoji = source.map_or(&[][..], |source| &*source.emoji);
        let picture = |address: &str| {
            let shown = emoji.iter().find(|emoji| &*emoji.uri == address);
            shown.map(|emoji| emoji.preview)
        };
        let plain = || {
            if html.is_some_and(|html| may_hold_spoiler(html)) {
                SPOILER_TEXT.to_owned()
            } else {
                body.clone()
            }
        };
        Self::of_line(html.map(|html| one_line(html, picture)), plain)
    }

    /// What a loaded item says.
    fn of_item(keys: &Keys, content: &TimelineItemContent) -> Self {
        let TimelineItemContent::MsgLike(MsgLikeContent { kind, .. }) = content else {
            return Self::Wordless;
        };
        match kind {
            MsgLikeKind::Message(message) => Self::of_message(keys, message.msgtype()),
            MsgLikeKind::Sticker(sticker) => Self::of_sticker(sticker.content()),
            MsgLikeKind::Poll(poll) => Self::said(poll.results().question, Self::Wordless),
            MsgLikeKind::LiveLocation(_) => Self::Location,
            MsgLikeKind::Redacted | MsgLikeKind::UnableToDecrypt(_) | MsgLikeKind::Other(_) => {
                Self::Wordless
            }
        }
    }

    /// What `event` says. A message that is an edit says its new text.
    fn of_event(keys: &Keys, event: &AnySyncTimelineEvent) -> Self {
        let AnySyncTimelineEvent::MessageLike(event) = event else {
            return Self::Wordless;
        };
        if let AnySyncMessageLikeEvent::Sticker(sticker) = event {
            return sticker
                .as_original()
                .map_or(Self::Wordless, |sticker| Self::of_sticker(&sticker.content));
        }
        match event.original_content() {
            Some(AnyMessageLikeEventContent::RoomMessage(message)) => match &message.relates_to {
                Some(Relation::Replacement(edit)) => {
                    Self::of_message(keys, &edit.new_content.msgtype)
                }
                // A reply from an older client begins with a quotation of
                // the message it answers.
                Some(Relation::Reply(_)) => match Self::of_message(keys, &message.msgtype) {
                    Self::Said(text) => Self::said(
                        remove_plain_reply_fallback(&text).to_owned(),
                        Self::Wordless,
                    ),
                    other => other,
                },
                _ => Self::of_message(keys, &message.msgtype),
            },
            Some(AnyMessageLikeEventContent::UnstablePollStart(poll)) => Self::of_start(&poll),
            _ => Self::Wordless,
        }
    }

    /// What another account's keys read of a message. Its row shows no
    /// custom emoji's picture, and neither does its quote.
    fn of_pooled(content: &PooledContent) -> Self {
        match content {
            PooledContent::Message { body, html, .. } => {
                let html = html.as_deref();
                let plain = || {
                    if html.is_some_and(may_hold_spoiler) {
                        SPOILER_TEXT.to_owned()
                    } else {
                        body.clone()
                    }
                };
                Self::of_line(html.map(|html| one_line(html, |_| None)), plain)
            }
            PooledContent::Dispatched { text, .. } => {
                let plain = text.text.iter().find(|(plain, _)| *plain);
                let said = plain
                    .map(|(_, text)| text.to_string())
                    .or_else(|| text.body.clone());
                Self::said(said.unwrap_or_default(), Self::Wordless)
            }
            PooledContent::Other => Self::Wordless,
        }
    }
}

impl ReplyPreview {
    /// The message of `row`, as a quote of it would show it (D1251), from
    /// what the row itself shows. It parses the row's HTML, so the window
    /// doesn't call it on its own thread where there is any.
    #[must_use]
    pub fn of_row(row: &TimelineRow) -> Self {
        let quote = Self::unread(row);
        let text = matches!(quote.shown, QuoteShown::Own | QuoteShown::Pooled)
            .then(|| QuoteText::of_row(row));
        Self { text, ..quote }
    }

    /// As [`Self::of_row`], without what the message says: nothing is
    /// parsed.
    #[must_use]
    pub fn unread(row: &TimelineRow) -> Self {
        let (shown, by) = match (&row.content, row.pool) {
            (RowContent::Other, _) => (QuoteShown::Deleted, None),
            (RowContent::Undecryptable, _) => (QuoteShown::Undecryptable, None),
            (_, Some(RowPool::Shown { by, room, .. })) => (QuoteShown::Pooled, Some((by, room))),
            _ => (QuoteShown::Own, None),
        };
        if shown == QuoteShown::Deleted {
            // Nobody hears whose a deleted message was, as in a quote.
            return Self {
                shown,
                ..Self::default()
            };
        }
        Self {
            shown,
            sender: row.sender,
            sender_name: row.sender_name.clone(),
            named_by_id: row.named_by_id(),
            face: row.face,
            by,
            ..Self::default()
        }
    }
}

/// A quotes command from the UI, which names a message by its number
/// ([`Quoted::number`]).
#[derive(Debug)]
pub enum QuoteCommand {
    /// The message is on screen and the account's turn has reached it.
    Turn {
        /// The message.
        quote: u64,
        /// Answered once the homeserver has answered. Dropped where it is
        /// not asked: at once, or while another request is out, once that is
        /// answered.
        done: oneshot::Sender<QuoteAnswer>,
    },
    /// The user pressed *Try again* for it.
    Press {
        /// The message.
        quote: u64,
        /// Answered as for `Turn`, or at once where another request is out.
        done: oneshot::Sender<QuoteAnswer>,
    },
}

/// What came of a [`QuoteCommand`]. Where nothing is asked and nothing
/// waits, the sender is dropped instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteAnswer {
    /// The homeserver answered.
    Answered,
    /// Another request is out, and the message waits for its turn again.
    Waits,
}

/// A message a stored draft answers, which the room's timeline has not
/// loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftQuote {
    /// What a reply names it by.
    pub row: RowKey,
    /// What the composer shows of it.
    pub preview: Arc<ReplyPreview>,
    /// Whether the account itself sent it, once it is known who did.
    pub own: Option<bool>,
}

/// An edit of a message.
struct Edit {
    event: OwnedEventId,
    time: u64,
    text: QuoteText,
}

/// What is held of a message that was found.
struct Holds {
    /// The message itself: encrypted, for one the account cannot decrypt.
    message: TimelineEvent,
    sender: OwnedUserId,
    person: Person,
    /// What it said before any edit.
    text: QuoteText,
    /// Its valid edits.
    edits: Vec<Edit>,
    /// What may edit it and cannot be decrypted yet.
    sealed: Vec<(OwnedEventId, Raw<AnySyncTimelineEvent>)>,
}

impl Holds {
    /// What the message says: its standing edit's text (MS-9).
    fn says(&self) -> &QuoteText {
        let seen: Vec<EditSeen> = self
            .edits
            .iter()
            .map(|edit| EditSeen {
                valid: true,
                time: edit.time,
            })
            .collect();
        standing_edit(&seen)
            .and_then(|at| self.edits.get(at))
            .map_or(&self.text, |edit| &edit.text)
    }

    /// Takes in those of `events` that are valid edits of the message, and
    /// keeps those that cannot be decrypted until their key comes. Whether
    /// any edit was new.
    fn take_edits<'a>(&mut self, events: impl Iterator<Item = &'a Related>) -> bool {
        let before = self.edits.len();
        for related in events {
            let Ok(Some(event)) = related.event.get_field::<OwnedEventId>("event_id") else {
                continue;
            };
            if self.edits.iter().any(|held| held.event == event) {
                continue;
            }
            if is_sealed(&related.event) {
                if !self.sealed.iter().any(|(held, _)| *held == event) {
                    self.sealed.push((event, related.event.clone()));
                }
            } else {
                self.sealed.retain(|(held, _)| *held != event);
                self.edits.extend(related.edits(&self.message));
            }
        }
        // Of edits with one time the greatest event ID stands, which is the
        // spec's rule and the last listed here.
        self.edits.sort_by(|a, b| a.event.cmp(&b.event));
        self.edits.len() > before
    }

    /// Whether `event` is one of its edits.
    fn is_edited_by(&self, event: &EventId) -> bool {
        self.edits.iter().any(|edit| edit.event == event)
            || self.sealed.iter().any(|(sealed, _)| sealed == event)
    }

    /// Drops the edits that `gone` names.
    fn drop_edits(&mut self, gone: &HashSet<OwnedEventId>) {
        self.edits.retain(|edit| !gone.contains(&edit.event));
        self.sealed.retain(|(event, _)| !gone.contains(event));
    }
}

/// Whether an event is still encrypted.
fn is_sealed(event: &Raw<AnySyncTimelineEvent>) -> bool {
    event
        .get_field::<String>("type")
        .ok()
        .flatten()
        .is_some_and(|kind| kind == "m.room.encrypted")
}

/// An event that may edit a message, as the device or the homeserver has it.
struct Related {
    event: Raw<AnySyncTimelineEvent>,
    encryption: Option<Arc<EncryptionInfo>>,
    /// What it says, read before the quotes are locked: a stranger's HTML
    /// can take a while.
    says: Option<Says>,
}

/// What an event says that may be an edit.
struct Says {
    event: OwnedEventId,
    time: u64,
    text: QuoteText,
}

impl Says {
    fn read(keys: &Keys, event: &Raw<AnySyncTimelineEvent>) -> Option<Self> {
        let event = event.deserialize().ok()?;
        Some(Self {
            event: event.event_id().to_owned(),
            time: u64::from(event.origin_server_ts().0),
            text: QuoteText::of_event(keys, &event),
        })
    }
}

impl Related {
    fn of(keys: &Keys, event: &TimelineEvent) -> Self {
        Self {
            says: Says::read(keys, event.raw()),
            event: event.raw().clone(),
            encryption: event.encryption_info().cloned(),
        }
    }

    /// The edit of `message` the homeserver sent along with it.
    fn bundled(keys: &Keys, message: &TimelineEvent) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Unsigned {
            #[serde(rename = "m.relations")]
            relations: Option<Relations>,
        }
        #[derive(serde::Deserialize)]
        struct Relations {
            #[serde(rename = "m.replace")]
            replace: Option<Raw<AnySyncTimelineEvent>>,
        }
        let unsigned = message.raw().get_field::<Unsigned>("unsigned").ok()??;
        let encryption = message
            .kind
            .unsigned_encryption_map()
            .and_then(|map| map.get(&UnsignedEventLocation::RelationsReplace))
            .and_then(|result| result.encryption_info())
            .cloned();
        let event = unsigned.relations?.replace?;
        Some(Self {
            says: Says::read(keys, &event),
            event,
            encryption,
        })
    }

    /// What it makes of `message`, if it is a valid edit of it by the
    /// spec's rules and can be read.
    fn edits(&self, message: &TimelineEvent) -> Option<Edit> {
        check_validity_of_replacement_events(
            message.raw(),
            message.encryption_info().map(AsRef::as_ref),
            &self.event,
            self.encryption.as_deref(),
        )
        .ok()?;
        let says = self.says.as_ref()?;
        Some(Edit {
            event: says.event.clone(),
            time: says.time,
            text: says.text.clone(),
        })
    }
}

/// What was read of a message, on the device or from the homeserver.
struct Read {
    /// The message and who sent it, where it was found.
    message: Option<(TimelineEvent, Person)>,
    /// What may edit it.
    related: Vec<Related>,
}

/// How a message was found. An event is asked whether it is deleted first:
/// a deleted one of type `m.room.encrypted` is no undecryptable one.
fn found(event: &TimelineEvent) -> Found {
    let deleted = match event.raw().deserialize() {
        Ok(event) => event.is_redacted(),
        Err(_) => event
            .raw()
            .get_field::<serde_json::Map<String, serde_json::Value>>("unsigned")
            .ok()
            .flatten()
            .is_some_and(|unsigned| unsigned.contains_key("redacted_because")),
    };
    if deleted {
        Found::Deleted
    } else if event.kind.is_utd() || event.kind.event_type().as_deref() == Some("m.room.encrypted")
    {
        Found::Undecryptable
    } else {
        Found::Readable
    }
}

/// How a message that a timeline holds stands.
fn stage_of(content: &TimelineItemContent) -> Stage {
    if content.is_redacted() {
        Stage::Deleted
    } else if content.is_unable_to_decrypt() {
        Stage::Undecryptable
    } else {
        Stage::Readable
    }
}

/// The latest reply of a thread, as the account has it.
#[derive(Clone, Copy)]
pub(super) enum LatestReply<'a> {
    /// As matrix-sdk-ui tells of it.
    Item {
        /// Its event ID, unless it is on its way.
        event: Option<&'a EventId>,
        /// Who sent it.
        sender: &'a UserId,
        /// Their profile in the room.
        profile: &'a TimelineDetails<Profile>,
        /// What it says; `None` for an event the SDK makes nothing of.
        content: Option<&'a TimelineItemContent>,
    },
    /// As the account's event cache holds it.
    Event(&'a HeldReply),
}

/// A reply that the account's event cache holds.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct HeldReply {
    event: OwnedEventId,
    pub(super) sender: OwnedUserId,
    stage: Stage,
    text: QuoteText,
}

impl HeldReply {
    /// `event`, with when it was sent; `None` for one that cannot be read at
    /// all.
    pub(super) fn of(keys: &Keys, event: &TimelineEvent) -> Option<(u64, Self)> {
        let says = event.raw().deserialize().ok()?;
        let stage = match found(event) {
            Found::Readable => Stage::Readable,
            Found::Undecryptable => Stage::Undecryptable,
            Found::Deleted => Stage::Deleted,
        };
        let held = Self {
            event: says.event_id().to_owned(),
            sender: says.sender().to_owned(),
            stage,
            text: QuoteText::of_event(keys, &says),
        };
        Some((says.origin_server_ts().get().into(), held))
    }
}

/// A note to the account's [`Runner`].
enum Note {
    /// Look for a message on the device.
    Look(u64),
    /// A message that only links named is needed now: the key pool is told how
    /// it stands.
    Needed(u64),
    /// The UI's command.
    Asked(QuoteCommand),
    /// The account came back online.
    Online,
    /// A sync brought the deletion of an event.
    Deleted(OwnedRoomId, OwnedEventId),
    /// A sync brought an edit of an event.
    Edited(OwnedRoomId, OwnedEventId),
    /// Look for the name and the avatar of the person a message is from.
    Name(RoomKey, OwnedUserId),
    /// Members of a room may have others now.
    Members(RoomKey, Members),
}

/// One message.
struct Held {
    room: RoomKey,
    event: OwnedEventId,
    /// The key a draft answers it by.
    row: RowKey,
    replied: Replied,
    holds: Option<Holds>,
    /// Whether a draft answers it or a link's tooltip shows it, so that the
    /// window hears of each change.
    heard: bool,
    /// Whether the key pool was told that it is undecryptable.
    reported: bool,
    /// Whether a reply or a draft answers it.
    answered: bool,
    /// Whether a link that the homeserver may be asked for names it (D713).
    /// A message that neither this nor `answered` holds for is no undecryptable
    /// row of the account's: its key is asked for nowhere, since that would
    /// tell which message the link names.
    asked_by_link: bool,
    /// What of it was deleted: the message, or edits of it. A copy from
    /// before, as an answer on its way or one that a later key decrypts,
    /// does not bring it back.
    gone: HashSet<OwnedEventId>,
}

impl Held {
    /// Whether its key may be asked for as that of a row is.
    fn needed(&self) -> bool {
        self.answered || self.asked_by_link
    }

    fn new(room: RoomKey, event: OwnedEventId, row: RowKey) -> Self {
        Self {
            room,
            event,
            row,
            replied: Replied::looking(),
            holds: None,
            heard: false,
            reported: false,
            answered: false,
            asked_by_link: false,
            gone: HashSet::new(),
        }
    }
}

#[derive(Default)]
struct Inner {
    numbers: HashMap<(RoomKey, OwnedEventId), u64>,
    /// By number: a message's number is its place here, so no two share
    /// one.
    held: Vec<Held>,
    ignored: HashSet<OwnedUserId>,
    seat: Option<Seat>,
    /// The senders of the messages that replies answer, as the store has
    /// them. The SDK fills a loaded message in once, with what it knew of
    /// its sender then, and never again (matrix-sdk-ui 0.20.1,
    /// `update_missing_sender_profiles`), so a quote would keep a user ID
    /// or an old name for good (B708).
    people: HashMap<(RoomKey, OwnedUserId), Person>,
}

impl Inner {
    fn get(&self, number: u64) -> Option<&Held> {
        self.held.get(usize::try_from(number).ok()?)
    }

    fn get_mut(&mut self, number: u64) -> Option<&mut Held> {
        self.held.get_mut(usize::try_from(number).ok()?)
    }

    fn numbered(&self) -> impl Iterator<Item = (u64, &Held)> {
        (0..).zip(self.held.iter())
    }
}

/// The messages that replies and drafts of an account answer and their
/// panels have not loaded, shared by the account's tasks through its
/// [`Keys`].
#[derive(Clone)]
pub struct Quotes {
    inner: Arc<Mutex<Inner>>,
    /// The lines the account's messages come to, apart from the rest: HTML is
    /// parsed with nothing locked.
    lines: Arc<Lines>,
    /// Says in which room a quote changed.
    changed: broadcast::Sender<OwnedRoomId>,
    notes: mpsc::UnboundedSender<Note>,
    /// The notes' other end, until the account's runner takes it.
    unheard: Arc<Mutex<Option<mpsc::UnboundedReceiver<Note>>>>,
}

impl std::fmt::Debug for Quotes {
    /// Without what is held, which is message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Quotes(..)")
    }
}

impl Default for Quotes {
    fn default() -> Self {
        let (notes, unheard) = mpsc::unbounded_channel();
        Self {
            inner: Arc::default(),
            lines: Arc::default(),
            changed: broadcast::channel(64).0,
            notes,
            unheard: Arc::new(Mutex::new(Some(unheard))),
        }
    }
}

impl Quotes {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same messages for the account's next actor (D541), whose runner
    /// looks for each anew. They keep their numbers and rows, which the
    /// window and its drafts hold, and what was deleted.
    pub(super) fn next(&self) -> Self {
        let next = Self::default();
        let (numbers, held) = {
            let inner = self.lock();
            let again = |held: &Held| Held {
                heard: held.heard,
                answered: held.answered,
                asked_by_link: held.asked_by_link,
                gone: held.gone.clone(),
                ..Held::new(held.room, held.event.clone(), held.row)
            };
            let held: Vec<Held> = inner.held.iter().map(again).collect();
            (inner.numbers.clone(), held)
        };
        let count = held.len() as u64;
        {
            let mut inner = next.lock();
            inner.numbers = numbers;
            inner.held = held;
        }
        for quote in 0..count {
            next.note(Note::Look(quote));
        }
        next
    }

    fn note(&self, note: Note) {
        // Without a runner, as in a test of the conversion alone or once
        // the account has stopped, nothing is looked for.
        let _heard = self.notes.send(note);
    }

    /// The signal a list's rows are converted again on.
    pub(super) fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changed.subscribe()
    }

    /// Hands a command of the UI to the account's runner, or gives it back
    /// where none runs.
    pub(super) fn command(&self, command: QuoteCommand) -> Option<QuoteCommand> {
        let unheard = self.unheard.lock().unwrap_or_else(PoisonError::into_inner);
        if unheard.is_some() {
            return Some(command);
        }
        match self.notes.send(Note::Asked(command)) {
            Err(mpsc::error::SendError(Note::Asked(command))) => Some(command),
            Ok(()) | Err(_) => None,
        }
    }

    /// Says that the account came back online.
    pub(super) fn online(&self) {
        self.note(Note::Online);
    }

    /// The number of `event` of `room`, which is looked for on the device
    /// from its first sight.
    fn number(&self, keys: &Keys, room: RoomKey, event: &EventId) -> u64 {
        let mut inner = self.lock();
        if let Some(number) = inner.numbers.get(&(room, event.to_owned())) {
            return *number;
        }
        let number = inner.held.len() as u64;
        let row = keys.quote_row();
        inner.numbers.insert((room, event.to_owned()), number);
        inner.held.push(Held::new(room, event.to_owned(), row));
        drop(inner);
        self.note(Note::Look(number));
        number
    }

    /// `user` of `room`, who sent a message that is answered: as the
    /// account's runner found them last, and until it has, as `person`.
    fn named(&self, room: RoomKey, user: &UserId, person: Person) -> Person {
        let place = (room, user.to_owned());
        let mut inner = self.lock();
        if let Some(person) = inner.people.get(&place) {
            return person.clone();
        }
        inner.people.insert(place, person.clone());
        drop(inner);
        self.note(Note::Name(room, user.to_owned()));
        person
    }

    /// The quote of the message `event` of `room` that a row answers and
    /// its timeline has not loaded.
    pub(super) fn preview(&self, keys: &Keys, room: RoomKey, event: &EventId) -> ReplyPreview {
        self.need(self.number(keys, room, event), |held| &mut held.answered);
        self.shown(keys, room, event)
    }

    /// Notes with `by` that a reply, a draft or a link needs `number`.
    fn need(&self, number: u64, by: impl FnOnce(&mut Held) -> &mut bool) {
        let first = {
            let mut inner = self.lock();
            let Some(held) = inner.get_mut(number) else {
                return;
            };
            let needed = held.needed();
            *by(held) = true;
            !needed
        };
        if first {
            self.note(Note::Needed(number));
        }
    }

    /// The message `event` of `room` as a quote shows it.
    fn shown(&self, keys: &Keys, room: RoomKey, event: &EventId) -> ReplyPreview {
        let number = self.number(keys, room, event);
        let seat = self.lock().seat.clone();
        let pool = seat.and_then(|seat| seat.entry(event));
        let inner = self.lock();
        let Some(held) = inner.get(number) else {
            return ReplyPreview::default();
        };
        let stage = held.replied.stage();
        let holds = held.holds.as_ref();
        let sender = holds.map(|holds| (holds.sender.clone(), holds.person.clone()));
        let text = holds.map(|holds| holds.says().clone());
        let ignored = sender
            .as_ref()
            .is_some_and(|(user, _)| inner.ignored.contains(user));
        drop(inner);
        let sender = sender.map(|(user, person)| self.named(room, &user, person));
        ReplyPreview {
            quoted: Some(Quoted { number, stage }),
            ..show(stage, ignored, pool, sender, text)
        }
    }

    /// The quote of a message a row answers and its timeline has loaded.
    pub(super) fn loaded(
        &self,
        keys: &Keys,
        room: RoomKey,
        event: &EventId,
        loaded: &EmbeddedEvent,
    ) -> ReplyPreview {
        let stage = stage_of(&loaded.content);
        let person = rows::person_of(keys, &loaded.sender, &loaded.sender_profile);
        let sender = self.named(room, &loaded.sender, person);
        self.held(Some(event), &loaded.sender, sender, stage, || {
            QuoteText::of_item(keys, &loaded.content)
        })
    }

    /// The quote of a message that is held and stands at `stage`, by `user`,
    /// whom the quote names as `sender`. Nothing is read of one whose words
    /// are not shown.
    fn held(
        &self,
        event: Option<&EventId>,
        user: &UserId,
        sender: Person,
        stage: Stage,
        text: impl FnOnce() -> QuoteText,
    ) -> ReplyPreview {
        let (seat, ignored) = {
            let inner = self.lock();
            (inner.seat.clone(), inner.ignored.contains(user))
        };
        let pool = seat
            .filter(|_| stage == Stage::Undecryptable)
            .zip(event)
            .and_then(|(seat, event)| seat.entry(event));
        let text = (stage == Stage::Readable && !ignored).then(text);
        show(stage, ignored, pool, Some(sender), text)
    }

    /// The latest reply of a thread, as the line under the thread's root and
    /// the thread list show it (D1250). Whoever shows the line names its
    /// sender anew when their profile comes.
    pub(super) fn latest_reply(&self, keys: &Keys, reply: LatestReply<'_>) -> ReplyPreview {
        match reply {
            LatestReply::Item {
                event,
                sender,
                profile,
                content,
            } => {
                let person = rows::person_of(keys, sender, profile);
                let stage = content.map_or(Stage::Readable, stage_of);
                self.held(event, sender, person, stage, || {
                    content.map_or(QuoteText::Wordless, |content| {
                        QuoteText::of_item(keys, content)
                    })
                })
            }
            LatestReply::Event(held) => {
                let person = Person::new(keys, &held.sender, None, None);
                self.held(Some(&held.event), &held.sender, person, held.stage, || {
                    held.text.clone()
                })
            }
        }
    }

    /// The message a stored draft answers, whose composer hears of each
    /// change of it from now on ([`AccountEvent::Quotes`]). Nothing for a
    /// room the account does not know, which nobody could be asked about.
    pub(super) fn drafted(
        &self,
        keys: &Keys,
        room: RoomKey,
        event: &EventId,
    ) -> Option<DraftQuote> {
        keys.room_id(room)?;
        let row = self.hear(keys, room, event)?;
        // Read again: a change before the mark was told to no composer.
        let preview = self.preview(keys, room, event);
        let sender = preview.sender.and_then(|sender| keys.user_id(sender));
        Some(DraftQuote {
            row,
            preview: Arc::new(preview),
            own: sender.map(|sender| keys.is_own(&sender)),
        })
    }

    /// The message a link names, for its tooltip, of whose changes the
    /// window hears from now on as of a draft's (D713). It is looked for on
    /// the device, and at the homeserver only in a turn the window asks for,
    /// which it may where the link `asks`. Only then is a key asked for, too.
    pub(super) fn linked(
        &self,
        keys: &Keys,
        room: RoomKey,
        event: &EventId,
        asks: bool,
    ) -> ReplyPreview {
        let _row = self.hear(keys, room, event);
        if asks {
            let number = self.number(keys, room, event);
            self.need(number, |held| &mut held.asked_by_link);
        }
        self.shown(keys, room, event)
    }

    /// Has the window hear of each change of `event` of `room`. Its row.
    fn hear(&self, keys: &Keys, room: RoomKey, event: &EventId) -> Option<RowKey> {
        let number = self.number(keys, room, event);
        let mut inner = self.lock();
        let held = inner.get_mut(number)?;
        held.heard = true;
        Some(held.row)
    }

    /// The message of `room` that `row` stands for, if it is one of these.
    pub(super) fn answered(&self, keys: &Keys, room: RoomKey, row: RowKey) -> Option<Answered> {
        let (event, message) = {
            let inner = self.lock();
            let held = inner
                .held
                .iter()
                .find(|held| held.row == row && held.room == room)?;
            let message = held.holds.as_ref().map(|holds| holds.message.raw().clone());
            (held.event.clone(), message)
        };
        let shown = self.shown(keys, room, &event).shown;
        Some(Answered { shown, message })
    }

    /// The event of `room` that `row` stands for, if it is one of these.
    pub(super) fn event_of(&self, room: RoomKey, row: RowKey) -> Option<OwnedEventId> {
        let inner = self.lock();
        let held = inner.held.iter();
        let held = held.filter(|held| held.row == row && held.room == room);
        held.map(|held| held.event.clone()).next()
    }

    /// Makes the account's runner and has it hear of what a sync brings.
    /// Called before the account syncs, once in its life; the handlers go
    /// with the account.
    pub(super) fn listen(&self, client: &Client) -> Vec<EventHandlerHandle> {
        self.lock().ignored = client
            .subscribe_to_ignore_user_list_changes()
            .get()
            .into_iter()
            .collect();
        let deletions = self.clone();
        let edits = self.clone();
        let polls = self.clone();
        let sealed = self.clone();
        vec![
            client.add_event_handler(move |event: SyncRoomRedactionEvent, room: Room| {
                let rules = room.clone_info().room_version_rules_or_default().redaction;
                if let Some(event) = event.redacts(&rules) {
                    let room = room.room_id().to_owned();
                    deletions.note(Note::Deleted(room, event.to_owned()));
                }
                std::future::ready(())
            }),
            client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
                if let Some(Relation::Replacement(edit)) = event.content.relates_to {
                    edits.note(Note::Edited(room.room_id().to_owned(), edit.event_id));
                }
                std::future::ready(())
            }),
            // One that cannot be decrypted yet.
            client.add_event_handler(move |event: OriginalSyncRoomEncryptedEvent, room: Room| {
                if let Some(encrypted::Relation::Replacement(edit)) = event.content.relates_to {
                    sealed.note(Note::Edited(room.room_id().to_owned(), edit.event_id));
                }
                std::future::ready(())
            }),
            client.add_event_handler(
                move |event: OriginalSyncUnstablePollStartEvent, room: Room| {
                    if let UnstablePollStartEventContent::Replacement(edit) = event.content {
                        let target = edit.relates_to.event_id;
                        polls.note(Note::Edited(room.room_id().to_owned(), target));
                    }
                    std::future::ready(())
                },
            ),
        ]
    }

    /// The account's runner, with its seat in the key pool; `None` once it
    /// was taken.
    pub(super) fn runner(
        &self,
        client: Client,
        keys: Keys,
        state: StateCell,
        seat: Option<Seat>,
        events: mpsc::UnboundedSender<AccountEvent>,
        imported: Option<ImportedKeys>,
    ) -> Option<Runner> {
        let notes = self
            .unheard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()?;
        self.lock().seat.clone_from(&seat);
        Some(Runner {
            quotes: self.clone(),
            client,
            keys,
            state,
            seat,
            events,
            imported,
            notes,
            request: None,
            touched: HashSet::new(),
            settle: None,
            stale: HashSet::new(),
            followed: HashSet::new(),
            follows: JoinSet::new(),
        })
    }
}

/// A message that a draft answers and no timeline has loaded.
pub(super) struct Answered {
    /// What a quote of it shows.
    pub(super) shown: QuoteShown,
    message: Option<Raw<AnySyncTimelineEvent>>,
}

impl Answered {
    /// `content` as the reply to it, from what is held. It is what
    /// `Room::make_reply_event` makes of a message (matrix-sdk 0.20.1,
    /// `room/reply.rs`), which asks the homeserver for one that the event
    /// cache lacks. `notify` is the bell's choice (D695). In the thread of
    /// `root` it answers the message there (D1437). `None` if nothing is held
    /// of it, or it is in no such thread.
    pub(super) fn reply(
        &self,
        own: Option<&UserId>,
        content: RoomMessageEventContentWithoutRelation,
        notify: bool,
        root: Option<&EventId>,
    ) -> Option<RoomMessageEventContent> {
        let event = self.message.as_ref()?.deserialize().ok()?;
        let AnySyncTimelineEvent::MessageLike(message) = &event else {
            return None;
        };
        let relation = message
            .original_content()
            .and_then(|content| content.relation());
        let thread = match &relation {
            Some(encrypted::Relation::Thread(thread)) => Some(thread),
            _ => None,
        };
        let mentions = answer_mentions(own.map(|own| own == event.sender()), notify);
        let to = ReplyMetadata::new(event.event_id(), event.sender(), thread);
        let Some(root) = root else {
            return Some(content.make_reply_to(to, ForwardThread::Yes, mentions));
        };
        let of = thread.map_or_else(|| event.event_id(), |thread| &*thread.event_id);
        (of == root).then(|| content.make_for_thread(to, ReplyWithinThread::Yes, mentions))
    }
}

/// Whether an answer to a message mentions who sent it (D695): the core's
/// answer (RP-13), which the bell shows too. `own` says whether the account
/// itself sent the message.
pub(super) fn answer_mentions(own: Option<bool>, notify: bool) -> AddMentions {
    match reply_bell(own, notify) {
        ReplyBell::Notifies => AddMentions::Yes,
        ReplyBell::Silent | ReplyBell::Hidden => AddMentions::No,
    }
}

/// What a quote shows (D691): the core's answer (RP-9), with what the shell
/// has for it.
fn show(
    stage: Stage,
    ignored: bool,
    pool: Option<PoolEntry>,
    sender: Option<Person>,
    text: Option<QuoteText>,
) -> ReplyPreview {
    let own = item_own(
        stage == Stage::Undecryptable,
        pool.as_ref().map(|entry| entry.own),
    );
    let mark = pool.and_then(|entry| entry.mark);
    let result = mark.as_ref().map_or(PoolResult::Nothing, PoolMark::result);
    let standing: RowStanding = row_standing(own, result);
    let shown = quote_shown(stage, ignored, standing);
    let (text, by) = match (shown, mark) {
        (QuoteShown::Own, _) => (text, None),
        (
            QuoteShown::Pooled,
            Some(PoolMark::Shown {
                by, room, content, ..
            }),
        ) => (Some(QuoteText::of_pooled(&content)), Some((by, room))),
        _ => (None, None),
    };
    // Whose message it is, only where the message may be shown or cannot be
    // read: nobody hears of a deleted one's sender or of an ignored person.
    let named = matches!(
        shown,
        QuoteShown::Own | QuoteShown::Pooled | QuoteShown::Undecryptable
    );
    let person = sender.filter(|_| named);
    ReplyPreview {
        quoted: None,
        shown,
        sender: person.as_ref().map(|person| person.user),
        face: person.as_ref().map_or_default(|person| person.face),
        named_by_id: person.as_ref().is_some_and(|person| person.id.is_none()),
        sender_name: person.map_or_default(|person| person.name),
        text,
        by,
    }
}

/// What the homeserver answered.
enum Fetched {
    Event(Box<TimelineEvent>),
    Refused,
    Failed,
}

/// The one request of an account that is out.
struct Request {
    quote: u64,
    done: oneshot::Sender<QuoteAnswer>,
    answer: Pin<Box<dyn Future<Output = Fetched> + Send>>,
    /// The turns that came meanwhile, dropped with it.
    waits: Vec<oneshot::Sender<QuoteAnswer>>,
}

/// Asks the account's homeserver for a message, once and with a time limit.
/// Another event than the one asked for is a failure: `Room::event` does not
/// compare them (matrix-sdk 0.20.1, `room/mod.rs`).
async fn fetch(room: Option<Room>, event: OwnedEventId) -> Fetched {
    let Some(room) = room else {
        fault::failed_by("quote_fetch", "unknown_room");
        return Fetched::Failed;
    };
    let once = RequestConfig::new().disable_retry().timeout(ANSWER_WAITS);
    let Ok(answer) = tokio::time::timeout(ANSWER_WAITS, room.event(&event, Some(once))).await
    else {
        fault::failed_by("quote_fetch", "timeout");
        return Fetched::Failed;
    };
    match answer {
        Ok(found) if found.event_id() == Some(&*event) && found.sender().is_some() => {
            Fetched::Event(Box::new(found))
        }
        Ok(_) => {
            fault::failed_by("quote_fetch", "another_event");
            Fetched::Failed
        }
        Err(error) => {
            if let Some(ErrorKind::NotFound | ErrorKind::Forbidden) = error.client_api_error_kind()
            {
                return Fetched::Refused;
            }
            fault::failed("quote_fetch", &error);
            Fetched::Failed
        }
    }
}

/// Looks for an account's replied-to messages, one thing after another, so
/// that what a sync brought last is what stands.
pub(super) struct Runner {
    quotes: Quotes,
    client: Client,
    keys: Keys,
    state: StateCell,
    seat: Option<Seat>,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The keys of approved bundles, which the SDK's stream doesn't have.
    imported: Option<ImportedKeys>,
    notes: mpsc::UnboundedReceiver<Note>,
    request: Option<Request>,
    /// The rooms whose messages on this device changed since they were
    /// looked through.
    touched: HashSet<OwnedRoomId>,
    settle: Option<Pin<Box<Sleep>>>,
    /// The messages that can be read and are looked at once more when their
    /// room changes: one was found just before, while the store may not have
    /// had a deletion that came at the same time, or edited, and the store
    /// may not have the edit yet.
    stale: HashSet<u64>,
    /// The rooms whose changes of members are listened to, for the senders
    /// of the messages answered there. The tasks end with this.
    followed: HashSet<RoomKey>,
    follows: JoinSet<()>,
}

/// The keys that came: the rooms' sessions they are for, or `None` when some
/// were missed.
type KeysCame = super::history_share::KeysReceived;

impl Runner {
    pub(super) async fn run(mut self) {
        let cache = self.client.event_cache();
        let mut updates = cache.map(EventCache::subscribe_to_room_generic_updates);
        let mut keys = keys_received(&self.client, self.imported.as_ref()).await;
        let mut ignored = Some(self.client.subscribe_to_ignore_user_list_changes());
        self.ignore(
            ignored
                .as_ref()
                .map(eyeball::Subscriber::<Vec<OwnedUserId>>::get),
        );
        let mut pool = self.seat.as_ref().map(Seat::changes);
        let mut reports = self.seat.as_ref().map(Seat::reports);
        loop {
            tokio::select! {
                note = self.notes.recv() => {
                    let Some(note) = note else { return };
                    self.take(note).await;
                }
                (request, fetched) = answered(&mut self.request) => {
                    self.record(request.quote, fetched).await;
                    let _gone = request.done.send(QuoteAnswer::Answered);
                }
                room = touched(&mut updates) => {
                    if let Some(room) = room {
                        self.touched.insert(room);
                    }
                    self.settle
                        .get_or_insert_with(|| Box::pin(tokio::time::sleep(SETTLE)));
                }
                () = settled(&mut self.settle) => {
                    self.settle = None;
                    self.look_again().await;
                }
                came = next(&mut keys) => match came {
                    Some(came) => self.keys_came(came).await,
                    None => keys = None,
                },
                list = next(&mut ignored) => match list {
                    Some(list) => self.ignore(Some(list)),
                    None => ignored = None,
                },
                change = next_change(&mut pool) => match change {
                    Ok(room) => self.pool_changed(&room),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => pool = None,
                },
                again = key_pool::report_again(&mut reports) => {
                    if again {
                        self.report_all();
                    }
                }
            }
        }
    }

    async fn take(&mut self, note: Note) {
        match note {
            Note::Look(quote) => self.look(quote).await,
            Note::Needed(quote) => {
                let reported = self.quotes.lock().get(quote).is_none_or(|h| h.reported);
                if !reported {
                    self.report(quote);
                }
            }
            Note::Asked(QuoteCommand::Turn { quote, done }) => {
                if switch_due(self.state.get()) {
                    let busy = self.request.is_some();
                    self.ask(quote, Input::Turn { busy }, "turn", done);
                }
            }
            Note::Asked(QuoteCommand::Press { quote, done }) => {
                let state: AccountState = self.state.get();
                // An account that is offline tries, as the user asked.
                if restart_due(state) {
                    let busy = self.request.is_some();
                    self.ask(quote, Input::Press { busy }, "press", done);
                }
            }
            Note::Online => self.step_all(|_| Some(Input::Online)),
            Note::Name(room, user) => {
                // First, so that no change falls between.
                self.follow(room);
                self.name(room, vec![user]).await;
            }
            Note::Members(room, members) => {
                let mut users: Vec<OwnedUserId> = {
                    let inner = self.quotes.lock();
                    let of_room = inner.people.keys().filter(|(of, _)| *of == room);
                    of_room.map(|(_, user)| user.clone()).collect()
                };
                if let Members::Some(changed) = members {
                    users.retain(|user| changed.contains(user));
                }
                self.name(room, users).await;
            }
            Note::Deleted(room, event) => self.deleted(&room, &event),
            Note::Edited(room, event) => {
                let place = (self.keys.room(&room), event);
                let quote = self.quotes.lock().numbers.get(&place).copied();
                if let Some(quote) = quote {
                    self.look(quote).await;
                    // The store has a sync's events before the handlers run
                    // (matrix-sdk 0.20.1, `sync.rs`), which nothing
                    // promises.
                    self.stale.insert(quote);
                }
            }
        }
    }

    /// Listens to the changes of `room`'s members from now on.
    fn follow(&mut self, room: RoomKey) {
        let sdk_room = self.keys.room_id(room);
        let sdk_room = sdk_room.and_then(|id| self.client.get_room(&id));
        let Some(sdk_room) = sdk_room.filter(|_| self.followed.insert(room)) else {
            return;
        };
        let mut members = Some(MemberChanges::of(&sdk_room));
        let quotes = self.quotes.notes.downgrade();
        let follow = async move {
            while let Some(changed) = next_members(&mut members).await {
                let Some(quotes) = quotes.upgrade() else {
                    return;
                };
                if quotes.send(Note::Members(room, changed)).is_err() {
                    return;
                }
            }
        };
        self.follows.spawn(follow.in_current_span());
    }

    /// Reads the names and avatars of `users` in `room` from the store. One
    /// that it does not have stays as they are drawn.
    async fn name(&mut self, room: RoomKey, users: Vec<OwnedUserId>) {
        let sdk_room = self.keys.room_id(room);
        let Some(sdk_room) = sdk_room.and_then(|id| self.client.get_room(&id)) else {
            return;
        };
        let mut changed = false;
        for user in users {
            let Ok(Some(member)) = sdk_room.get_member_no_sync(&user).await else {
                continue;
            };
            let name = member.display_name().map(ToOwned::to_owned);
            let person = Person::new(&self.keys, &user, name, member.avatar_url());
            let mut inner = self.quotes.lock();
            let before = inner.people.insert((room, user), person.clone());
            changed |= before != Some(person);
        }
        if changed {
            // A composer names whom its draft answers, and a tooltip whom a link names.
            let of_room = |held: &Held| held.room == room && held.heard;
            let heard = self.quotes.lock().held.iter().any(of_room);
            self.say(room, heard);
        }
    }

    /// Steps `quote` and sends the request the core asks for in the same
    /// step.
    fn ask(
        &mut self,
        quote: u64,
        input: Input,
        by: &'static str,
        done: oneshot::Sender<QuoteAnswer>,
    ) {
        let mut inner = self.quotes.lock();
        let Some(held) = inner.get_mut(quote) else {
            return;
        };
        let before = held.replied.stage();
        let turns = matches!(input, Input::Turn { .. });
        let asks = held.replied.step(input);
        let (room, event, answered) = (held.room, held.event.clone(), held.answered);
        let changed = held.replied.stage() != before;
        drop(inner);
        if asks {
            tracing::debug!(name: log_events::ACCOUNT_QUOTE_ASKED, by);
            let sdk_room = self
                .keys
                .room_id(room)
                .and_then(|id| self.client.get_room(&id))
                // The account may have left the room since the link was read.
                .filter(|room| answered || room.state() == RoomState::Joined);
            self.request = Some(Request {
                quote,
                done,
                answer: Box::pin(fetch(sdk_room, event)),
                waits: Vec::new(),
            });
        } else if let Some(out) = &mut self.request
            && turns
        {
            // A press came first. The line hears that nothing was asked for
            // it once that is answered, so that it doesn't ask on and on.
            out.waits.push(done);
        } else if changed {
            // Only a press that found a request out changes anything unasked.
            let _gone = done.send(QuoteAnswer::Waits);
        }
        if changed {
            self.tell(quote);
        }
    }

    /// Records what the homeserver answered for `quote`.
    async fn record(&mut self, quote: u64, fetched: Fetched) {
        let (input, read, answer) = match fetched {
            Fetched::Refused => (Input::Answer(Answer::Refused), None, "refused"),
            Fetched::Failed => (Input::Answer(Answer::Failed), None, "failed"),
            Fetched::Event(event) => {
                let found = found(&event);
                let name = match found {
                    Found::Readable => "readable",
                    Found::Undecryptable => "undecryptable",
                    Found::Deleted => "deleted",
                };
                match self.read(quote, Some(*event)).await {
                    read @ Some(_) => (Input::Answer(Answer::Found(found)), read, name),
                    // The account left the room meanwhile.
                    None => (Input::Answer(Answer::Failed), None, "failed"),
                }
            }
        };
        log_events::ended!(
            answer != "failed", debug | warn,
            name: log_events::ACCOUNT_QUOTE_ANSWERED,
            answer
        );
        self.found(quote, input, read);
        // A key that came while the request was out was for no message that
        // was held then.
        self.try_key(quote).await;
    }

    /// Looks for `quote` on the device.
    async fn look(&mut self, quote: u64) {
        let read = self.read(quote, None).await;
        let message = read.as_ref().and_then(|read| read.message.as_ref());
        let on_device = message.map(|(event, _)| found(event));
        if self.found(quote, Input::Device(on_device), read) && on_device == Some(Found::Readable) {
            self.stale.insert(quote);
        }
        self.try_key(quote).await;
    }

    /// Looks again for the messages of the rooms that changed: for those
    /// that have not been found or cannot be read, and for those read just
    /// before the change.
    async fn look_again(&mut self) {
        let rooms = std::mem::take(&mut self.touched);
        let rooms: HashSet<RoomKey> = rooms.iter().map(|room| self.keys.room(room)).collect();
        let quotes: Vec<u64> = self
            .quotes
            .lock()
            .numbered()
            .filter(|(number, held)| {
                rooms.contains(&held.room)
                    && match held.replied.stage() {
                        Stage::Deleted => false,
                        Stage::Readable => self.stale.contains(number),
                        _ => true,
                    }
            })
            .map(|(number, _)| number)
            .collect();
        for quote in quotes {
            let was_stale = self.stale.remove(&quote);
            self.look(quote).await;
            if was_stale {
                self.stale.remove(&quote);
            }
        }
    }

    /// What the device holds of `quote`, with `answer`, the message as the
    /// homeserver sent it, before the device's own. (By `&mut`, since the
    /// request that is out can be shared by no two threads.)
    async fn read(&mut self, quote: u64, answer: Option<TimelineEvent>) -> Option<Read> {
        let (room, event) = {
            let inner = self.quotes.lock();
            let held = inner.get(quote)?;
            (held.room, held.event.clone())
        };
        let room = self.client.get_room(&self.keys.room_id(room)?)?;
        let (stored, edits) = stored(&self.client, room.room_id(), &event).await;
        let message = answer.or(stored);
        let mut related: Vec<Related> = edits
            .iter()
            .map(|edit| Related::of(&self.keys, edit))
            .collect();
        let bundled = message.as_ref();
        related.extend(bundled.and_then(|event| Related::bundled(&self.keys, event)));
        let message = match message {
            Some(event) => {
                let sender = event.sender()?;
                let person = person_in(&room, &self.keys, &sender).await;
                Some((event, person))
            }
            None => None,
        };
        Some(Read { message, related })
    }

    /// Gives the core `input` for `quote` and keeps what was read, as far
    /// as the stage that follows allows. Whether the stage or the text
    /// changed.
    fn found(&self, quote: u64, input: Input, read: Option<Read>) -> bool {
        // Read before the lock, which every row with a quote waits for.
        let says = read
            .as_ref()
            .and_then(|read| read.message.as_ref())
            .map(|(event, _)| {
                let event = event.raw().deserialize();
                event.map_or(QuoteText::Wordless, |event| {
                    QuoteText::of_event(&self.keys, &event)
                })
            });
        let mut inner = self.quotes.lock();
        let Some(held) = inner.get_mut(quote) else {
            return false;
        };
        let (input, read) = if held.gone.contains(&held.event) {
            (Input::Deleted, None)
        } else {
            (input, read)
        };
        let before = held.replied.stage();
        // Only a turn and a press ask.
        let _asks = held.replied.step(input);
        let stage = held.replied.stage();
        let mut changed = stage != before;
        if stage == Stage::Deleted {
            held.holds = None;
        } else if let Some(Read { message, related }) = read {
            if let Some((event, person)) = message
                && matches!(
                    (stage, found(&event)),
                    (Stage::Readable, Found::Readable)
                        | (Stage::Undecryptable, Found::Undecryptable)
                )
                && let Some(sender) = event.sender()
            {
                let text = says.unwrap_or(QuoteText::Wordless);
                let before = held.holds.take();
                // An undecryptable one is read again and again.
                changed |= before.as_ref().is_none_or(|holds| {
                    holds.text != text || holds.sender != sender || holds.person != person
                });
                let (edits, sealed) = before.map_or_default(|holds| (holds.edits, holds.sealed));
                held.holds = Some(Holds {
                    message: event,
                    sender,
                    person,
                    text,
                    edits,
                    sealed,
                });
            }
            if let Some(holds) = &mut held.holds {
                changed |= holds.take_edits(related.iter());
                holds.drop_edits(&held.gone);
            }
        }
        drop(inner);
        if changed {
            self.report(quote);
            self.tell(quote);
        }
        changed
    }

    /// Tries to decrypt `quote` with the account's own keys, if it is held
    /// as undecryptable, and then what may edit it.
    async fn try_key(&mut self, quote: u64) {
        self.try_message(quote).await;
        self.try_edits(quote).await;
    }

    async fn try_edits(&mut self, quote: u64) {
        let (room, sealed) = {
            let inner = self.quotes.lock();
            let Some(held) = inner.get(quote) else { return };
            let Some(holds) = &held.holds else { return };
            if held.replied.stage() != Stage::Readable || holds.sealed.is_empty() {
                return;
            }
            (held.room, holds.sealed.clone())
        };
        let room = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id));
        let Some(room) = room else { return };
        let mut related = Vec::new();
        for (_, edit) in sealed {
            let edit = edit.cast_unchecked::<OriginalSyncRoomEncryptedEvent>();
            if let Some(event) = key_pool::read_quoted(&room, &edit).await
                && found(&event) == Found::Readable
            {
                related.push(Related::of(&self.keys, &event));
            }
        }
        if !related.is_empty() {
            let read = Read {
                message: None,
                related,
            };
            self.found(quote, Input::Key, Some(read));
        }
    }

    async fn try_message(&mut self, quote: u64) {
        let (room, encrypted) = {
            let inner = self.quotes.lock();
            let Some(held) = inner.get(quote) else { return };
            let Some(holds) = &held.holds else { return };
            if held.replied.stage() != Stage::Undecryptable {
                return;
            }
            (held.room, holds.message.raw().clone())
        };
        let room = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id));
        let Some(room) = room else { return };
        let encrypted = encrypted.cast_unchecked::<OriginalSyncRoomEncryptedEvent>();
        let Some(event) = key_pool::read_quoted(&room, &encrypted).await else {
            return;
        };
        if found(&event) != Found::Readable {
            return;
        }
        let read = self.read(quote, Some(event)).await;
        if read.as_ref().is_some_and(|read| read.message.is_some()) {
            self.found(quote, Input::Key, read);
        }
    }

    /// Keys came, for these sessions or for unknown ones: the messages they
    /// may be for are tried again.
    async fn keys_came(&mut self, came: KeysCame) {
        let quotes: Vec<u64> = {
            let inner = self.quotes.lock();
            let wanted = |held: &Held| {
                let Some(holds) = &held.holds else {
                    return false;
                };
                let message =
                    (held.replied.stage() == Stage::Undecryptable).then(|| holds.message.raw());
                let edits = holds.sealed.iter().map(|(_, edit)| edit);
                let sessions: Vec<Option<String>> =
                    message.into_iter().chain(edits).map(session_of).collect();
                !sessions.is_empty()
                    && came.as_ref().is_none_or(|came| {
                        let room = self.keys.room_id(held.room);
                        came.iter().any(|(of, id)| {
                            Some(of) == room.as_ref()
                                && sessions.iter().flatten().any(|session| session == id)
                        })
                    })
            };
            let held = inner.numbered().filter(|(_, held)| wanted(held));
            held.map(|(number, _)| number).collect()
        };
        for quote in quotes {
            self.try_key(quote).await;
        }
    }

    /// Takes the deletion of `event`: of a message, or of an edit, whose
    /// message then says what it said without it.
    fn deleted(&self, room: &RoomId, event: &OwnedEventId) {
        let key = self.keys.room(room);
        let mut inner = self.quotes.lock();
        let quote = inner.numbers.get(&(key, event.clone())).copied();
        // An answer on its way may bring an edit that is deleted meanwhile.
        let asked = self.request.as_ref().map(|request| request.quote);
        let mut edited = Vec::new();
        for (number, held) in (0..).zip(&mut inner.held) {
            if held.room != key {
                continue;
            }
            let holds = held
                .holds
                .as_mut()
                .filter(|holds| holds.is_edited_by(event));
            if holds.is_some() {
                edited.push(number);
            }
            if holds.is_some() || Some(number) == asked || Some(number) == quote {
                held.gone.insert(event.clone());
            }
            if let Some(holds) = &mut held.holds {
                holds.drop_edits(&held.gone);
            }
        }
        drop(inner);
        if let Some(quote) = quote {
            self.found(quote, Input::Deleted, None);
        }
        for quote in edited {
            self.tell(quote);
        }
    }

    /// Takes the list of the people the account ignores. When it changed,
    /// every message is looked for anew: a homeserver may refuse one of an
    /// ignored person, and that is not final (§139, point 8).
    fn ignore(&self, list: Option<Vec<OwnedUserId>>) {
        let list: HashSet<OwnedUserId> = list.into_iter().flatten().collect();
        let mut inner = self.quotes.lock();
        if inner.ignored == list {
            return;
        }
        inner.ignored = list;
        for held in &mut inner.held {
            held.replied = Replied::looking();
            held.holds = None;
        }
        let count = inner.held.len() as u64;
        drop(inner);
        for quote in 0..count {
            self.quotes.note(Note::Look(quote));
        }
        self.tell_all(|_| true);
    }

    /// Gives every message the input `of` has for it.
    fn step_all(&self, of: impl Fn(&Held) -> Option<Input>) {
        let mut changed = HashSet::new();
        let mut inner = self.quotes.lock();
        for held in &mut inner.held {
            let Some(input) = of(held) else { continue };
            let before = held.replied.stage();
            let _asks = held.replied.step(input);
            if held.replied.stage() != before {
                changed.insert(held.event.clone());
            }
        }
        drop(inner);
        if !changed.is_empty() {
            self.tell_all(|held| changed.contains(&held.event));
        }
    }

    /// Tells the key pool's asker how `quote` stands in the account's own
    /// client, as a timeline does of its rows (D46, [`Seat::report`]).
    fn report(&self, quote: u64) {
        let Some(seat) = &self.seat else { return };
        let mut inner = self.quotes.lock();
        let Some(held) = inner.get_mut(quote) else {
            return;
        };
        let Some(room) = self.keys.room_id(held.room) else {
            return;
        };
        match (&held.holds, held.replied.stage()) {
            (Some(holds), Stage::Undecryptable) => {
                if !held.needed() {
                    return;
                }
                seat.report_undecryptable(&room, &holds.message);
                held.reported = true;
            }
            _ if held.reported => {
                seat.report_decrypted(&held.event);
                held.reported = false;
            }
            _ => {}
        }
    }

    /// Reports every undecryptable message again (KS-45).
    fn report_all(&self) {
        let quotes: Vec<u64> = {
            let inner = self.quotes.lock();
            let held = inner.numbered().filter(|(_, held)| held.reported);
            held.map(|(number, _)| number).collect()
        };
        for quote in quotes {
            self.report(quote);
        }
    }

    /// The pool changed something in `room`. The open timelines hear it
    /// themselves; the pinned list and a composer hear of it here.
    fn pool_changed(&self, room: &RoomId) {
        let key = self.keys.room(room);
        self.tell_all(|held| held.room == key && held.reported);
    }

    /// Says that `quote` changed.
    fn tell(&self, quote: u64) {
        let inner = self.quotes.lock();
        let Some(held) = inner.get(quote) else { return };
        let (room, heard) = (held.room, held.heard);
        drop(inner);
        self.say(room, heard);
    }

    /// Says that the messages `which` names changed, once a room.
    fn tell_all(&self, which: impl Fn(&Held) -> bool) {
        let mut rooms: HashMap<RoomKey, bool> = HashMap::new();
        for held in self.quotes.lock().held.iter().filter(|held| which(held)) {
            *rooms.entry(held.room).or_default() |= held.heard;
        }
        for (room, heard) in rooms {
            self.say(room, heard);
        }
    }

    fn say(&self, room: RoomKey, heard: bool) {
        if let Some(id) = self.keys.room_id(room) {
            // Nobody listens while no list is open.
            let _heard = self.quotes.changed.send(id);
        }
        if heard {
            let _sent = self.events.send(AccountEvent::Quotes { room });
        }
    }
}

/// The Megolm session of an encrypted event.
fn session_of(event: &Raw<AnySyncTimelineEvent>) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Content {
        session_id: Option<String>,
    }
    event.get_field::<Content>("content").ok()??.session_id
}

/// The message `event` as the device's store has it, and the edits it has of
/// it. A store that cannot be read has neither.
async fn stored(
    client: &Client,
    room: &RoomId,
    event: &EventId,
) -> (Option<TimelineEvent>, Vec<TimelineEvent>) {
    let Some(cache) = client.event_cache() else {
        return (None, Vec::new());
    };
    let Ok((cache, _keep)) = cache.room(room).await else {
        return (None, Vec::new());
    };
    let edits = || Some(vec![RelationType::Replacement]);
    match cache.find_event_with_relations(event, edits()).await {
        Ok(Some((message, edits))) => (Some(message), edits),
        Ok(None) => (
            None,
            cache
                .find_event_relations(event, edits())
                .await
                .unwrap_or_default(),
        ),
        Err(_) => (None, Vec::new()),
    }
}

/// The answer of the request that is out, which is then out no more; without
/// one, never.
async fn answered(request: &mut Option<Request>) -> (Request, Fetched) {
    let Some(out) = request.as_mut() else {
        return std::future::pending().await;
    };
    let fetched = out.answer.as_mut().await;
    match request.take() {
        Some(request) => (request, fetched),
        None => std::future::pending().await,
    }
}

/// The room whose messages on this device changed next; `None` when some
/// changes were missed or there will be no more. Without a cache, never.
async fn touched(
    updates: &mut Option<broadcast::Receiver<RoomEventCacheGenericUpdate>>,
) -> Option<OwnedRoomId> {
    let Some(changes) = updates.as_mut() else {
        return std::future::pending().await;
    };
    match changes.recv().await {
        Ok(update) => Some(update.room_id),
        Err(broadcast::error::RecvError::Lagged(_)) => None,
        Err(broadcast::error::RecvError::Closed) => {
            *updates = None;
            None
        }
    }
}

/// The end of a wait; without one, never.
async fn settled(wait: &mut Option<Pin<Box<Sleep>>>) {
    match wait {
        Some(wait) => wait.as_mut().await,
        None => std::future::pending().await,
    }
}

/// The next of `stream`; without one, never.
async fn next<S: Stream + Unpin>(stream: &mut Option<S>) -> Option<S::Item> {
    match stream {
        Some(stream) => stream.next().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{event_id, room_id};

    use super::*;
    use crate::account::rows::SentAs;

    /// A message that another account's keys read shows its formatting and
    /// not the pictures of its emoji: this account would ask its homeserver
    /// for them, which it can't know of (D46).
    #[test]
    fn a_pooled_message_asks_for_no_picture() {
        let html = r#"<b>hi</b> <img data-mx-emoticon src="mxc://hs.test/a" alt=":wave:">"#;
        let content = PooledContent::Message {
            body: "**hi** :wave:".to_owned(),
            sent_as: SentAs::Text,
            html: Some(html.into()),
        };
        let QuoteText::Line(runs) = QuoteText::of_pooled(&content) else {
            panic!("not formatted");
        };
        let said: Vec<&str> = runs.iter().map(|run| &*run.text).collect();
        assert_eq!(said, ["hi", " :wave:"]);
        assert!(runs.iter().all(|run| run.picture.is_none()));
    }

    /// D541: an account that starts again in place has a runner of its own
    /// for the messages the window and a draft still name, and looks for
    /// each anew (B707).
    #[test]
    fn a_restart_keeps_the_messages_and_looks_for_them_anew() {
        let keys = Keys::default();
        let room = keys.room(room_id!("!quotes:hs.test"));
        let events = [event_id!("$a:hs.test"), event_id!("$b:hs.test")];
        let quoted = |keys: &Keys, event| {
            let preview = keys.quotes().preview(keys, room, event);
            preview.quoted.expect("a message to look for")
        };
        let before = events.map(|event| quoted(&keys, event).number);
        let draft = keys.quotes().drafted(&keys, room, events[1]);
        let row = draft.expect("the room is known").row;
        let _asks = keys.quotes().lock().held[0].replied.step(Input::Deleted);
        assert_eq!(quoted(&keys, events[0]).stage, Stage::Deleted);
        let taken = keys.quotes().unheard.lock().expect("no panic").take();
        assert!(taken.is_some(), "the first runner's");

        let keys = keys.next();
        assert_eq!(events.map(|event| quoted(&keys, event).number), before);
        assert_eq!(quoted(&keys, events[0]).stage, Stage::Looking);
        assert!(keys.quotes().answered(&keys, room, row).is_some());
        let unheard = keys.quotes().unheard.lock().expect("no panic").take();
        let mut unheard = unheard.expect("for the next runner");
        let mut looked = Vec::new();
        while let Ok(Note::Look(quote)) = unheard.try_recv() {
            looked.push(quote);
        }
        assert_eq!(looked, before);
    }
}
