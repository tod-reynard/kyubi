// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Previews of rooms the account is not in
//! ([D730, D731](../../../../docs/architecture.md#decision-records)): the
//! latest messages of a room whose history anyone may read, for the panel
//! that shows them before the account joins.
//!
//! A preview is numbered by the UI, which interns the number as it does an
//! event panel's (`super::focused`), and its rows go out as that panel's
//! do, in [`FocusEvent`]s. What the panel says beside them is a
//! [`PreviewState`], sent whole at each change.
//!
//! Which request may go out, which events are drawn with which text and
//! what the panel says are the core's (`kyubi_core::room_preview`,
//! verification.md section 143): this file sends a request only for a
//! [`PreviewPermit`], hands the answer back, and converts. There are two
//! requests, each to the account's own homeserver, on its own client
//! (egress inventory): the room's summary and its messages. The SDK's
//! `Client::get_room_preview` is not used, since it falls back to the
//! public directory and to the room's whole state.
//!
//! Nothing is stored: the SDK's `Client::send` keeps no answer, and the
//! events live in the task of the preview, which ends with its panel. No
//! receipt, typing notice or membership is sent.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use eyeball_im::VectorDiff;
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Fuse, FusedFuture as _};
use kyubi_core::replied::QuoteShown;
use kyubi_core::room_preview::{
    Act, Answer, Class, Drawn, Kind, Preview, PreviewPermit, Request, Says, Seen, drawn,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::Direction;
use matrix_sdk::ruma::api::client::filter::LazyLoadOptions;
use matrix_sdk::ruma::api::client::message::get_message_events;
use matrix_sdk::ruma::api::client::room::get_summary;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::message::{MessageType, Relation};
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::events::{
    AnyMessageLikeEvent, AnyStateEvent, AnyTimelineEvent, MessageLikeEvent, StateEvent,
};
use matrix_sdk::ruma::room::{RoomSummary, RoomType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    OwnedEventId, OwnedMxcUri, OwnedRoomAliasId, OwnedRoomId, OwnedRoomOrAliasId, OwnedServerName,
    OwnedUserId, UInt, UserId,
};
use matrix_sdk::{Client, HttpError, RoomState};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::avatars::Face;
use super::focused::FocusEvent;
use super::rows::{
    self, ContentKind, FallbackText, Keys, QuoteText, ReplyPreview, RoomKey, RowContent, Said,
    SendState, TimelineRow, Utd, Whose,
};
use super::spaces::{JoinRule, join_rule};
use crate::log_events;

/// The row keys of a preview are made in a key space of their own, above
/// the event panels' (`1 << 42`).
const PREVIEW_ROW_SPACE: u64 = 1 << 43;

/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(60);

/// Where the user met the room.
#[derive(Clone, PartialEq, Eq)]
pub enum PreviewOf {
    /// A Matrix link's target, or an address typed in the join dialog.
    Link(String),
    /// A room of a space, as its browser lists it.
    Child {
        /// The browser.
        browser: u64,
        /// The room.
        room: RoomKey,
    },
    /// A room the account is invited to, or was in before.
    Room(RoomKey),
    /// The room that a preview of the same number was of.
    Again,
}

impl std::fmt::Debug for PreviewOf {
    /// Without the address.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Link(_) => "Link",
            Self::Child { .. } => "Child",
            Self::Room(_) => "Room",
            Self::Again => "Again",
        })
    }
}

/// Why no preview opens. The messages name no identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    /// What the user gave names no room.
    #[error("this names no room")]
    NoRoomNamed,
    /// The homeserver knows no such room, or does not say so to this
    /// account.
    #[error("the homeserver knows no such room, or does not show it to this account")]
    NoSuchRoom,
    /// The homeserver did not answer.
    #[error("the homeserver gave no answer about the room")]
    Failed,
    /// The homeserver does not allow the account to join the room.
    #[error("the room does not let this account join")]
    JoinForbidden,
    /// The room could not be joined for another reason.
    #[error("the room could not be joined")]
    JoinFailed,
    /// The preview is not open any more.
    #[error("the preview is closed")]
    Closed,
    /// The account is read-only (D350), or whether it is could not be read;
    /// nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

/// The room a preview found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// The room.
    pub room: RoomKey,
    /// Whether the account is in it already: its timeline is to open, and
    /// the preview has ended.
    pub joined: bool,
}

/// What a preview's command answers.
pub type PreviewOutcome<T> = Result<T, PreviewError>;

/// A preview command from the UI.
#[derive(Debug)]
pub enum PreviewCommand {
    /// Ask for a room's summary and, where anyone may read it, its newest
    /// messages. The answer comes once the summary did; the panel then says
    /// [`PreviewCommand::Show`], since what is sent before it opens is lost
    /// on it.
    Open {
        /// The preview's number, which the UI chose and uses once.
        preview: u64,
        /// The room, as the user met it.
        of: PreviewOf,
        /// Answered with the room, or with why there is no preview.
        done: oneshot::Sender<PreviewOutcome<Found>>,
    },
    /// Send the preview's state and rows again, whole.
    Show {
        /// The preview's number.
        preview: u64,
    },
    /// The user asks for the newest messages again, or for older ones.
    Ask {
        /// The preview's number.
        preview: u64,
        /// What they ask.
        act: Act,
    },
    /// Join the room, over the servers the link or the space named.
    Join {
        /// The preview's number.
        preview: u64,
        /// Answered with the room once joined, or with why not.
        done: oneshot::Sender<PreviewOutcome<RoomKey>>,
    },
    /// Close the preview: its messages are dropped.
    Close {
        /// The preview's number.
        preview: u64,
    },
}

/// What the homeserver's summary says of the room.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomAbout {
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Its topic, if it has one.
    pub topic: Option<String>,
    /// How many people are in it.
    pub members: u64,
    /// Who may join it.
    pub join_rule: JoinRule,
    /// Whether it is a space.
    pub space: bool,
    /// Whether its messages are encrypted.
    pub encrypted: bool,
    /// Its avatar and colour seed.
    pub face: Face,
}

impl std::fmt::Debug for RoomAbout {
    /// Without the name and the topic.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomAbout")
            .field("members", &self.members)
            .field("join_rule", &self.join_rule)
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

/// How a preview stands, beside its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewState {
    /// The preview's number.
    pub preview: u64,
    /// What the last summary said; `None` before one came.
    pub about: Option<RoomAbout>,
    /// What the panel says (RV-10).
    pub says: Says,
    /// The request under way.
    pub asking: Option<Request>,
    /// Whether older messages may be asked for (RV-6).
    pub older: bool,
    /// The request that failed last, while what came before it stays on
    /// screen; `None` once another was sent.
    pub failed: Option<Request>,
}

/// The room of a preview.
struct Met {
    /// The room as it was met.
    target: Target,
    /// The room's ID, once known.
    room: Arc<OnceLock<OwnedRoomId>>,
}

/// The rooms of an account's previews, by the previews' numbers.
#[derive(Default)]
pub(super) struct Previewed(HashMap<u64, Met>);

/// An open preview.
struct Open {
    commands: mpsc::UnboundedSender<(Told, BusyGuard)>,
    task: AbortHandle,
}

/// What a preview's task is told.
enum Told {
    Show,
    Ask(Act),
}

/// The room, as requests name it.
#[derive(Clone)]
pub(super) struct Target {
    /// Its ID, or an alias of it.
    pub(super) id: OwnedRoomOrAliasId,
    /// The servers the homeserver may ask about it.
    pub(super) via: Vec<OwnedServerName>,
}

impl Target {
    /// The same room by its ID, once that is known. An alias's server is
    /// one that knows the room.
    fn of_room(&self, room: Option<&OwnedRoomId>) -> Self {
        let Some(room) = room else {
            return self.clone();
        };
        let mut via = self.via.clone();
        if let Ok(alias) = OwnedRoomAliasId::try_from(self.id.clone())
            && !via.iter().any(|server| server == alias.server_name())
        {
            via.push(alias.server_name().to_owned());
        }
        Self {
            id: room.clone().into(),
            via,
        }
    }
}

/// The account's previews.
pub struct RoomPreviews {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    open: HashMap<u64, Open>,
    /// The rooms of the previews, those of closed ones too: a panel that is
    /// opened again asks for the room that was read, and so does a join,
    /// wherever an alias points by then.
    met: Arc<Mutex<Previewed>>,
    /// The tasks of the open previews, and of others until they ended.
    tasks: JoinSet<()>,
}

impl RoomPreviews {
    /// None open.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            client,
            keys,
            events,
            busy,
            open: HashMap::new(),
            met: Arc::default(),
            tasks: JoinSet::new(),
        }
    }

    /// With the rooms the account's earlier actor met, so that a panel it
    /// left can be loaded again.
    pub(super) fn with_rooms(mut self, met: Arc<Mutex<Previewed>>) -> Self {
        self.met = met;
        self
    }

    /// The rooms, whatever became of a thread that held them.
    fn rooms(&self) -> MutexGuard<'_, Previewed> {
        self.met.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens preview `preview` of `target`, which answers `done`.
    pub(super) fn open(
        &mut self,
        preview: u64,
        target: PreviewOutcome<Target>,
        done: oneshot::Sender<PreviewOutcome<Found>>,
    ) {
        self.close(preview);
        while self.tasks.try_join_next().is_some() {}
        let target = match target {
            Ok(target) => target,
            Err(why) => {
                let _gone = done.send(Err(why));
                return;
            }
        };
        let (commands, told) = mpsc::unbounded_channel();
        let _queued = commands.send((Told::Ask(Act::Open), self.busy.raise()));
        let room = Arc::new(OnceLock::new());
        if let Ok(id) = OwnedRoomId::try_from(target.id.clone()) {
            let _first = room.set(id);
        }
        let reader = Reader {
            client: self.client.clone(),
            keys: self.keys.clone(),
            events: self.events.clone(),
            number: preview,
            room: Arc::clone(&room),
            target: target.clone(),
            core: Preview::new(preview),
            about: None,
            failed: None,
            held: Held::default(),
            shown: Vec::new(),
            opened: Some(done),
        };
        let task = self.tasks.spawn(reader.run(told).in_current_span());
        self.open.insert(preview, Open { commands, task });
        self.rooms().0.insert(preview, Met { target, room });
    }

    /// The room of preview `preview`, by its ID once that is known.
    pub(super) fn target(&self, preview: u64) -> PreviewOutcome<Target> {
        self.rooms()
            .0
            .get(&preview)
            .map(|met| met.target.of_room(met.room.get()))
            .ok_or(PreviewError::Closed)
    }

    /// Tells the preview's task that its panel opened.
    pub(super) fn show(&self, preview: u64) {
        self.tell(preview, Told::Show);
    }

    /// Tells the preview's task what the user asks.
    pub(super) fn ask(&self, preview: u64, act: Act) {
        self.tell(preview, Told::Ask(act));
    }

    fn tell(&self, preview: u64, told: Told) {
        if let Some(open) = self.open.get(&preview) {
            let _ended = open.commands.send((told, self.busy.raise()));
        }
    }

    /// The join of an open preview's room, over the servers it was met
    /// with, for a task of its own: the homeserver may take long over it.
    pub(super) fn join(
        &self,
        preview: u64,
    ) -> PreviewOutcome<impl Future<Output = PreviewOutcome<RoomKey>> + Send + use<>> {
        if !self.open.contains_key(&preview) {
            return Err(PreviewError::Closed);
        }
        let target = self.target(preview)?;
        let (client, keys) = (self.client.clone(), self.keys.clone());
        Ok(async move {
            let joined = client
                .join_room_by_id_or_alias(&target.id, &target.via)
                .await;
            tracing::info!(name: log_events::ACCOUNT_ROOM_PREVIEW_JOINED, ok = joined.is_ok());
            joined
                .map(|room| keys.room(room.room_id()))
                .map_err(|error| match error.client_api_error_kind() {
                    Some(ErrorKind::Forbidden) => PreviewError::JoinForbidden,
                    _ => PreviewError::JoinFailed,
                })
        })
    }

    /// Closes a preview: its task ends, and with it what it holds.
    pub(super) fn close(&mut self, preview: u64) {
        if let Some(open) = self.open.remove(&preview) {
            open.task.abort();
        }
    }

    /// Closes every preview, and returns once no task holds the client any
    /// more.
    pub(super) async fn stop(&mut self) {
        self.open.clear();
        self.tasks.shutdown().await;
    }
}

/// The room a preview of `room` asks for, by its key. The servers are those
/// of whoever invited the account: the homeserver may not know the room
/// itself, and a room ID need not name one that does.
pub(super) async fn target_of_room(
    client: &Client,
    keys: &Keys,
    room: RoomKey,
) -> PreviewOutcome<Target> {
    let id = keys.room_id(room).ok_or(PreviewError::NoRoomNamed)?;
    let mut via = Vec::new();
    if let Some(room) = client.get_room(&id)
        && room.state() == RoomState::Invited
        && let Ok(invite) = room.invite_details().await
        && let Some(inviter) = invite.inviter
    {
        via.push(inviter.user_id().server_name().to_owned());
    }
    Ok(Target { id: id.into(), via })
}

/// What a request brought.
enum Got {
    Summary(Result<Box<RoomSummary>, Fault>),
    Page(Result<Page, Fault>),
}

/// Why a request brought nothing, as the core tells the two apart.
#[derive(Clone, Copy)]
enum Fault {
    /// The homeserver refused, or knows no such room.
    Refused,
    /// Anything else.
    Failed,
}

impl Fault {
    fn of(error: &HttpError) -> Self {
        match error.client_api_error_kind() {
            Some(ErrorKind::Forbidden | ErrorKind::NotFound) => Self::Refused,
            _ => Self::Failed,
        }
    }

    const fn answer(self) -> Answer {
        match self {
            Self::Refused => Answer::Refused,
            Self::Failed => Answer::Failed,
        }
    }
}

/// A page of messages, newest first.
struct Page {
    events: Vec<Event>,
    /// The senders' names and avatars, from the member events that came with
    /// it.
    people: HashMap<OwnedUserId, Profile>,
    /// The token older events are asked for with.
    end: Option<String>,
}

/// What a member event says of somebody.
#[derive(Clone, Default)]
struct Profile {
    name: Option<String>,
    avatar: Option<OwnedMxcUri>,
}

/// One event, read.
struct Event {
    /// Its ID; `None` for one that is malformed.
    id: Option<OwnedEventId>,
    sender: Option<OwnedUserId>,
    /// When its sender's server says it was sent.
    time: u64,
    /// Its JSON, as the homeserver sent it.
    json: Arc<str>,
    says: Content,
    /// The event it edits.
    edits: Option<OwnedEventId>,
    /// The event it answers.
    answers: Option<OwnedEventId>,
    /// Whether the account ignores its sender.
    ignored: bool,
}

/// What an event says, as far as a preview draws it.
enum Content {
    Message(MessageType),
    Sticker(Box<StickerEventContent>),
    Poll,
    Encrypted,
    Deleted,
    /// A change of membership or of the room, a reaction, or a type kyubi
    /// draws nothing for.
    Nothing,
}

impl Content {
    const fn class(&self) -> Option<Class> {
        match self {
            Self::Message(_) => Some(Class::Text),
            Self::Sticker(_) => Some(Class::Sticker),
            Self::Poll => Some(Class::Poll),
            Self::Encrypted => Some(Class::Encrypted),
            Self::Deleted | Self::Nothing => None,
        }
    }

    const fn said(&self) -> Said<'_> {
        match self {
            Self::Message(message) => Said::Message(message),
            Self::Sticker(sticker) => Said::Sticker(sticker),
            _ => Said::Nothing,
        }
    }
}

/// The parts of an event's JSON that are read by hand: the relation, which
/// each type of content has a type of its own for.
fn relation(json: &str) -> Option<(String, Option<OwnedEventId>)> {
    let event: Value = serde_json::from_str(json).ok()?;
    let relates = event.get("content")?.get("m.relates_to")?;
    let kind = relates.get("rel_type")?.as_str()?.to_owned();
    let of = relates
        .get("event_id")
        .and_then(Value::as_str)
        .and_then(|id| OwnedEventId::try_from(id).ok());
    Some((kind, of))
}

impl Event {
    /// Reads one event of a page.
    fn read(raw: &Raw<AnyTimelineEvent>) -> Self {
        let json: Arc<str> = Arc::from(raw.json().get());
        let mut read = Self {
            id: raw.get_field("event_id").ok().flatten(),
            sender: raw.get_field("sender").ok().flatten(),
            time: 0,
            json,
            says: Content::Nothing,
            edits: None,
            answers: None,
            ignored: false,
        };
        let Ok(AnyTimelineEvent::MessageLike(event)) = raw.deserialize() else {
            return read;
        };
        read.time = u64::from(event.origin_server_ts().0);
        if event.is_redacted() {
            read.says = Content::Deleted;
            return read;
        }
        if let Some((kind, of)) = relation(&read.json)
            && kind == "m.replace"
        {
            // An edit that does not say of what is none, and no message.
            if of.is_none() {
                return read;
            }
            read.edits = of;
        }
        match event {
            AnyMessageLikeEvent::RoomMessage(MessageLikeEvent::Original(message)) => {
                let content = message.content;
                read.says = match content.relates_to {
                    // What the message says now, not the text beside it for
                    // clients that know no edits.
                    Some(Relation::Replacement(edit)) => Content::Message(edit.new_content.msgtype),
                    // Its new content could not be read.
                    _ if read.edits.is_some() => Content::Nothing,
                    Some(Relation::Reply(reply)) => {
                        read.answers = Some(reply.in_reply_to.event_id);
                        Content::Message(content.msgtype)
                    }
                    Some(Relation::Thread(thread)) => {
                        read.answers = thread
                            .in_reply_to
                            .filter(|_| !thread.is_falling_back)
                            .map(|reply| reply.event_id);
                        Content::Message(content.msgtype)
                    }
                    _ => Content::Message(content.msgtype),
                };
            }
            AnyMessageLikeEvent::Sticker(MessageLikeEvent::Original(sticker)) => {
                // A sticker cannot be edited.
                if read.edits.is_none() {
                    read.says = Content::Sticker(Box::new(sticker.content));
                }
            }
            AnyMessageLikeEvent::RoomEncrypted(MessageLikeEvent::Original(_)) => {
                read.says = Content::Encrypted;
            }
            other if super::polls::is_poll_start_type(&other.event_type().to_string()) => {
                read.says = Content::Poll;
            }
            _ => {}
        }
        read
    }
}

/// The events a preview holds, newest first, and who sent them.
#[derive(Default)]
struct Held {
    events: Vec<Event>,
    people: HashMap<OwnedUserId, Profile>,
    /// The core's numbers of the event IDs.
    numbers: HashMap<OwnedEventId, u64>,
    next: u64,
    /// The token older events are asked for with.
    end: Option<String>,
}

impl Held {
    fn number(&mut self, id: Option<&OwnedEventId>) -> u64 {
        if let Some(number) = id.and_then(|id| self.numbers.get(id)) {
            return *number;
        }
        self.next += 1;
        if let Some(id) = id {
            self.numbers.insert(id.clone(), self.next);
        }
        self.next
    }

    /// Takes in a page: the newest messages take the place of what is held,
    /// older ones go behind it. At most `room` events of it are kept (RV-12);
    /// returns how many were.
    fn take(&mut self, page: Page, newest: bool, room: usize) -> usize {
        if newest {
            *self = Self::default();
        }
        // A token that leads back to itself would load one page for ever.
        self.end = page.end.filter(|end| self.end.as_ref() != Some(end));
        let kept = page.events.len().min(room);
        self.events.extend(page.events.into_iter().take(room));
        for (user, profile) in page.people {
            // The newer page's word on somebody stands.
            self.people.entry(user).or_insert(profile);
        }
        kept
    }

    /// The events as the core reads them.
    fn seen(&mut self, keys: &Keys) -> Vec<Seen> {
        let events = std::mem::take(&mut self.events);
        let seen = events
            .iter()
            .map(|event| {
                let id = self.number(event.id.as_ref());
                let kind = match (event.says.class(), &event.edits) {
                    _ if event.id.is_none() || event.sender.is_none() => Kind::Other,
                    (Some(class), Some(of)) => Kind::Edit {
                        of: self.number(Some(of)),
                        class,
                    },
                    (Some(class), None) => Kind::Message { class },
                    (None, _) if matches!(event.says, Content::Deleted) => Kind::Deleted,
                    (None, _) => Kind::Other,
                };
                Seen {
                    id,
                    sender: event
                        .sender
                        .as_ref()
                        .map_or(0, |sender| keys.user(sender).0),
                    kind,
                    ignored: event.ignored,
                }
            })
            .collect();
        self.events = events;
        seen
    }

    /// Somebody's name, their user ID where it stands after one, and what
    /// stands for them.
    fn person(&self, keys: &Keys, user: &UserId) -> (String, Option<String>, Face) {
        let profile = self.people.get(user);
        let face = keys.user_face(user, profile.and_then(|p| p.avatar.as_deref()));
        match profile.and_then(|p| p.name.clone()) {
            Some(name) => (name, Some(user.to_string()), face),
            None => (user.to_string(), None, face),
        }
    }

    /// The message an event answers, as far as it is held and drawn.
    fn quoted(&self, keys: &Keys, rows: &[Drawn], id: &OwnedEventId) -> ReplyPreview {
        let found = rows.iter().find_map(|row| {
            let event = self.events.get(row.event)?;
            (event.id.as_ref() == Some(id)).then_some((event, self.events.get(row.text)?))
        });
        let Some((sender, text)) = found.and_then(|(e, text)| Some((e.sender.as_ref()?, text)))
        else {
            // Nobody looks for one that is not loaded: a preview asks for
            // whole pages, and only for the user (D731).
            return ReplyPreview::default();
        };
        let (sender_name, sender_id, face) = self.person(keys, sender);
        let text = match &text.says {
            Content::Message(message) => Some(QuoteText::of_message(keys, message)),
            Content::Sticker(sticker) => Some(QuoteText::of_sticker(sticker)),
            Content::Poll => Some(QuoteText::of_poll(keys, &text.json)),
            Content::Encrypted => None,
            // No row is drawn of these.
            Content::Deleted | Content::Nothing => Some(QuoteText::Wordless),
        };
        ReplyPreview {
            shown: if text.is_some() {
                QuoteShown::Own
            } else {
                QuoteShown::Undecryptable
            },
            sender: Some(keys.user(sender)),
            sender_name,
            named_by_id: sender_id.is_none(),
            face,
            text,
            ..ReplyPreview::default()
        }
    }

    /// The row the core has drawn of an event, with the text of another
    /// where that edits it.
    fn row(
        &self,
        keys: &Keys,
        room: RoomKey,
        number: u64,
        all: &[Drawn],
        row: Drawn,
    ) -> Option<TimelineRow> {
        let event = self.events.get(row.event)?;
        let text = self.events.get(row.text)?;
        let (id, sender) = (event.id.as_ref()?, event.sender.as_ref()?);
        let edited = row.text != row.event;
        let (sender_name, sender_id, face) = self.person(keys, sender);
        let (content, utd) = match &text.says {
            Content::Message(message) => (rows::message_content(message), None),
            Content::Sticker(sticker) => (rows::sticker_content(sticker), None),
            Content::Poll => (
                RowContent::Typed {
                    kind: ContentKind::Poll,
                },
                None,
            ),
            // Its key is for those who were in the room when it was sent.
            Content::Encrypted => (RowContent::Undecryptable, Some(Utd::SentBeforeJoined)),
            Content::Deleted | Content::Nothing => return None,
        };
        let source = rows::raw_source(
            keys,
            text.says.said(),
            Whose {
                event: Some(id),
                own: keys.is_own(sender),
                echo: false,
                time: event.time,
            },
            Arc::clone(&event.json),
            edited.then(|| Arc::clone(&text.json)),
            utd,
        );
        Some(TimelineRow {
            key: keys.row_named(room, PREVIEW_ROW_SPACE + number, id.as_str(), None),
            sender: Some(keys.user(sender)),
            sender_name,
            sender_id,
            own: keys.is_own(sender),
            send_state: SendState::Remote,
            fallback: content
                .is_dispatched()
                .then(|| Arc::new(FallbackText::from_json(&text.json))),
            content,
            pool: None,
            source: Some(Arc::new(source)),
            pooled_html: None,
            poll: None,
            thread: None,
            pinned: false,
            time: Some(event.time),
            face,
            mention: false,
            everyone: false,
            edited,
            reply: event
                .answers
                .as_ref()
                .map(|id| Arc::new(self.quoted(keys, all, id))),
            reactions: Vec::new(),
            readers: Vec::new(),
        })
    }
}

/// The task of one preview: it holds the core's state and the events, sends
/// what a permit allows, one request at a time, and tells the UI.
struct Reader {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    number: u64,
    target: Target,
    /// The room's ID, once known.
    room: Arc<OnceLock<OwnedRoomId>>,
    core: Preview,
    about: Option<RoomAbout>,
    failed: Option<Request>,
    held: Held,
    /// The rows as last sent.
    shown: Vec<TimelineRow>,
    /// Answered once the first summary came.
    opened: Option<oneshot::Sender<PreviewOutcome<Found>>>,
}

/// The request under way.
type Asking = Fuse<BoxFuture<'static, Got>>;

impl Reader {
    /// Whether the account is in the room, as its client says now.
    fn joined(&self) -> bool {
        self.room
            .get()
            .and_then(|id| self.client.get_room(id))
            .is_some_and(|room| room.state() == RoomState::Joined)
    }

    async fn run(mut self, mut told: mpsc::UnboundedReceiver<(Told, BusyGuard)>) {
        let mut asking: Asking = Fuse::terminated();
        let mut busy = None;
        loop {
            tokio::select! {
                got = &mut asking, if !asking.is_terminated() => {
                    let permit = self.answered(got);
                    if !self.goes_on() {
                        return;
                    }
                    match permit {
                        Some(permit) => asking = self.send(permit),
                        None => busy = None,
                    }
                }
                next = told.recv() => {
                    let Some((next, guard)) = next else { return };
                    match next {
                        Told::Show => {
                            self.tell();
                            self.say(FocusEvent::Rows {
                                focus: self.number,
                                rows: self.shown.clone(),
                                target: None,
                            });
                        }
                        Told::Ask(act) => {
                            let joined = self.joined();
                            if let Some(permit) = self.core.act(act, joined) {
                                self.failed = None;
                                asking = self.send(permit);
                                busy = Some(guard);
                            }
                            if !self.goes_on() {
                                return;
                            }
                        }
                    }
                }
            }
            drop(busy.take_if(|_| asking.is_terminated()));
        }
    }

    /// Answers who opened the preview, once there is something to say, and
    /// tells the UI how it stands. `false` when there is no preview, or none
    /// any more: the account is in the room, or nothing could be learnt of
    /// it.
    fn goes_on(&mut self) -> bool {
        let says = self.core.says(self.joined());
        if self.opened.is_some() {
            let answer = match (says, self.room.get()) {
                (Says::NoSuchRoom, _) => Err(PreviewError::NoSuchRoom),
                (Says::SummaryFailed, _) => Err(PreviewError::Failed),
                (Says::Joined, Some(room)) => Ok(Found {
                    room: self.keys.room(room),
                    joined: true,
                }),
                (_, Some(room)) if self.about.is_some() => Ok(Found {
                    room: self.keys.room(room),
                    joined: false,
                }),
                _ => return true,
            };
            tracing::info!(
                name: log_events::ACCOUNT_ROOM_PREVIEW_OPENED,
                outcome = match answer {
                    Ok(Found { joined: true, .. }) => "joined",
                    Ok(Found { joined: false, .. }) => "found",
                    Err(PreviewError::NoSuchRoom) => "no_such_room",
                    Err(_) => "failed",
                }
            );
            let open = matches!(answer, Ok(Found { joined: false, .. }));
            if let Some(opened) = self.opened.take() {
                let _gone = opened.send(answer);
            }
            if !open {
                return false;
            }
        }
        self.tell();
        // A preview is of a room the account is not in, and is not taken up
        // again once it was in it (verification.md section 143).
        says != Says::Joined
    }

    fn say(&self, event: FocusEvent) {
        let _gone = self.events.send(AccountEvent::Focused(event));
    }

    /// Tells the UI how the preview stands.
    fn tell(&self) {
        let _gone = self.events.send(AccountEvent::RoomPreview(PreviewState {
            preview: self.number,
            about: self.about.clone(),
            says: self.core.says(self.joined()),
            asking: self.core.under_way(),
            older: self.core.older_left(),
            failed: self.failed,
        }));
    }

    /// Hands what came to the core, and takes from it what goes out next.
    fn answered(&mut self, got: Got) -> Option<PreviewPermit> {
        let joined = self.joined();
        let under_way = self.core.under_way();
        let answer = match got {
            // The preview is of one room: a summary of another, such as one
            // the homeserver gives for an ID it was not asked for, is no
            // answer.
            Got::Summary(Ok(summary))
                if self.room.get_or_init(|| summary.room_id.clone()) != &summary.room_id =>
            {
                self.failed = under_way;
                Answer::Failed
            }
            Got::Summary(Ok(summary)) => {
                let room = &summary.room_id;
                self.about = Some(about(&self.keys, room, &summary));
                Answer::Summary {
                    open: summary.world_readable,
                }
            }
            Got::Page(Ok(page)) => {
                let newest = under_way == Some(Request::Newest);
                let room = usize::try_from(self.core.page_room()).unwrap_or(usize::MAX);
                let came = page.events.len();
                let kept = self.held.take(page, newest, room);
                let more = self.held.end.is_some() || kept < came;
                let rows = drawn(&self.held.seen(&self.keys)).len();
                Answer::Page {
                    events: kept as u64,
                    rows: rows as u64,
                    more,
                }
            }
            Got::Summary(Err(fault)) | Got::Page(Err(fault)) => {
                self.failed = under_way;
                fault.answer()
            }
        };
        let what = under_way.map_or("none", name_of);
        let outcome = match answer {
            Answer::Summary { .. } | Answer::Page { .. } => "answered",
            Answer::Refused => "refused",
            Answer::Failed => "failed",
        };
        // Once the room exists as one the account is in, `joined` may have
        // changed with the ID just learnt.
        let permit = self.core.answered(answer, joined || self.joined());
        tracing::info!(name: log_events::ACCOUNT_ROOM_PREVIEW_ANSWERED, what, outcome);
        if matches!(self.core.says(false), Says::MembersOnly | Says::NotGiven) {
            self.held = Held::default();
        }
        self.draw();
        permit
    }

    /// Sends the rows as they are now: the ones that came before what is
    /// shown as such, so the panel keeps its place, and anything else whole.
    fn draw(&mut self) {
        let Some(room) = self.room.get().map(|room| self.keys.room(room)) else {
            return;
        };
        let all = drawn(&self.held.seen(&self.keys));
        let rows: Vec<TimelineRow> = all
            .iter()
            .filter_map(|row| self.held.row(&self.keys, room, self.number, &all, *row))
            .collect();
        if rows == self.shown {
            return;
        }
        let before = rows
            .strip_suffix(self.shown.as_slice())
            .filter(|_| !self.shown.is_empty());
        let event = if let Some(older) = before {
            FocusEvent::Timeline {
                focus: self.number,
                diffs: older
                    .iter()
                    .rev()
                    .map(|row| VectorDiff::PushFront { value: row.clone() })
                    .collect(),
                target: None,
            }
        } else {
            FocusEvent::Rows {
                focus: self.number,
                rows: rows.clone(),
                target: None,
            }
        };
        self.shown = rows;
        self.say(event);
    }

    /// Sends the request a permit names: the one place a preview asks the
    /// homeserver anything (egress inventory).
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a permit is spent on its one request"
    )]
    fn send(&self, permit: PreviewPermit) -> Asking {
        let client = self.client.clone();
        let request = permit.request();
        tracing::info!(name: log_events::ACCOUNT_ROOM_PREVIEW_ASKED, what = name_of(request));
        let asked: BoxFuture<'static, Got> = match (request, self.room.get().cloned()) {
            (Request::Summary, _) => summary(client, self.target.of_room(self.room.get())).boxed(),
            (Request::Newest, Some(room)) => page(client, room, permit.limit(), None).boxed(),
            (Request::Older, Some(room)) => {
                let end = self.held.end.clone();
                page(client, room, permit.limit(), end).boxed()
            }
            // A summary names its room, so messages are never asked for
            // before one is known.
            (_, None) => std::future::ready(Got::Page(Err(Fault::Failed))).boxed(),
        };
        asked.fuse()
    }
}

/// A request's name in the log outline.
const fn name_of(request: Request) -> &'static str {
    match request {
        Request::Summary => "summary",
        Request::Newest => "newest",
        Request::Older => "older",
    }
}

/// One try, so that a permit is one request; the user may load again.
fn config() -> RequestConfig {
    RequestConfig::new().disable_retry()
}

/// The room's summary (`GET /room_summary/{roomIdOrAlias}`).
async fn summary(client: Client, target: Target) -> Got {
    let request = get_summary::v1::Request::new(target.id, target.via);
    let sent = client.send(request).with_request_config(config());
    Got::Summary(match tokio::time::timeout(TIMEOUT, sent).await {
        Ok(Ok(answer)) => Ok(Box::new(answer.summary)),
        Ok(Err(error)) => Err(Fault::of(&error)),
        Err(_late) => Err(Fault::Failed),
    })
}

/// At most `limit` messages (`GET /rooms/{roomId}/messages`), going back
/// from `from`, or from the newest, with the filter the SDK's own timeline
/// asks with: the senders' member events come along.
async fn page(client: Client, room: OwnedRoomId, limit: u32, from: Option<String>) -> Got {
    let mut request = get_message_events::v3::Request::new(room, Direction::Backward);
    request.from = from;
    request.limit = UInt::from(limit);
    request.filter.lazy_load_options = LazyLoadOptions::Enabled {
        include_redundant_members: false,
    };
    let sent = client.send(request).with_request_config(config());
    let answer = match tokio::time::timeout(TIMEOUT, sent).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(error)) => return Got::Page(Err(Fault::of(&error))),
        Err(_late) => return Got::Page(Err(Fault::Failed)),
    };
    let mut events: Vec<Event> = answer.chunk.iter().map(Event::read).collect();
    let mut ignored: HashMap<OwnedUserId, bool> = HashMap::new();
    for event in &mut events {
        let Some(sender) = &event.sender else {
            continue;
        };
        event.ignored = if let Some(known) = ignored.get(sender) {
            *known
        } else {
            let answer = client.is_user_ignored(sender).await;
            ignored.insert(sender.clone(), answer);
            answer
        };
    }
    let people = answer.state.iter().filter_map(member).collect();
    Got::Page(Ok(Page {
        events,
        people,
        end: answer.end,
    }))
}

/// Whom a state event names as a member, and how.
fn member(raw: &Raw<AnyStateEvent>) -> Option<(OwnedUserId, Profile)> {
    let Ok(AnyStateEvent::RoomMember(StateEvent::Original(event))) = raw.deserialize() else {
        return None;
    };
    let name = event.content.displayname.filter(|name| !name.is_empty());
    let avatar = event.content.avatar_url;
    Some((event.state_key, Profile { name, avatar }))
}

/// What a summary says of the room.
fn about(keys: &Keys, room: &OwnedRoomId, summary: &RoomSummary) -> RoomAbout {
    RoomAbout {
        name: summary.name.clone(),
        topic: summary.topic.clone(),
        members: u64::from(summary.num_joined_members),
        join_rule: join_rule(Some(&summary.join_rule)),
        space: matches!(summary.room_type, Some(RoomType::Space)),
        encrypted: summary.encryption.is_some(),
        face: keys.room_face(room, summary.avatar_url.as_deref()),
    }
}

#[cfg(test)]
#[path = "room_preview_tests.rs"]
mod tests;
