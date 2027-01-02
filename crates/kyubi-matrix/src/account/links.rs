// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Matrix links opened in the app
//! ([ui-and-keyboard.md, Rich text](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
//!
//! A link in a message is a Matrix link exactly when the core's verified
//! parser, `kyubi_core::ids::MatrixUri::parse_link`, accepts it (ID-9,
//! ID-12, HS-3). The UI sends the link's target here, to the actor of the
//! panel's account, which reads what the link names with the same parser
//! and collects the rooms its client already holds that the link's
//! identifier names: the room with that ID, the rooms that carry that
//! alias, or the direct rooms with that user, each with whether the
//! account has joined it. What then happens is the core's answer,
//! `kyubi_core::egress::link_opens` (LA-8 to LA-10), asked by `decide`, a
//! synchronous step; the awaits only carry the answer out (D18):
//!
//! - a joined room opens. Where the link names an event, the answer says
//!   where: its row, when the room's live timeline has loaded it, or else
//!   a number the event panel's focused timeline is asked for (D68), so
//!   no event ID leaves the actor;
//! - without one, the answer is a question, `AskJoin` or `AskChat`, which
//!   the UI puts to the user, and nothing is fetched;
//! - an alias is the one identifier a room can claim for itself: anyone who
//!   may set a room's `m.room.canonical_alias` can write another room's
//!   alias there. So where a joined room claims the link's alias, the
//!   account's homeserver is asked which room the alias names, and only
//!   that room is held for the link (`named`; bug B263, inventory row 29).
//!   Where it cannot say, no room is, and the user is asked;
//! - when the user confirms, the UI sends the link again, confirmed, and
//!   the core's answer is asked again over what the client holds then: a
//!   room joined meanwhile opens, and otherwise the core answers `Join` or
//!   `Chat`. A join goes over the link's routing servers
//!   (`Client::join_room_by_id_or_alias`; inventory row 29), with the
//!   user's reason where they gave one (D463), and a chat is
//!   the SDK's direct room with the user (`Client::create_dm`; inventory
//!   row 47).
//!
//! The identifier bytes the parser gives were proved to be UTF-8 (Q144), so
//! `std::str::from_utf8` cannot fail on them; ruma's parsers can still
//! refuse an identifier the core's grammar allows, which is an error here,
//! never a panic.
//!
//! What a link's tooltip shows is read here as well (D713): the person, or
//! the message as `quotes.rs` finds one. That asks no server. It says
//! whether the window may have the homeserver asked for the rest.
//!
//! The way back is here too: the permalink of a row (`timeline::CopyPermalink`,
//! `shift-y`) is written by the core, `MatrixUri::of_event` and
//! `format_matrix_to` (ID-13, ID-14), from the room ID, the event ID and
//! the room's routing servers, each read first by the core's own parser;
//! a refusal there is an error, never a fallback to ruma's writer. The
//! routing servers are those of `link_servers.rs` (D1320), read from the
//! store; where it knows none but the user's own, the account's homeserver is
//! asked who is in the room (inventory row 10).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kyubi_core::egress::{
    HeldRoom, LinkFacts, LinkLookUp, LinkOpens, LinkShows, link_looked_up, link_opens, link_shows,
};
use kyubi_core::ids::{self as core_ids, MatrixUri, UriKind};
use kyubi_core::notify::{Read, SharedEvent};
use kyubi_core::wrong_account::Act;
use matrix_sdk::Client;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::alias::get_alias;
use matrix_sdk::ruma::api::client::membership::join_room_by_id_or_alias;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::{
    EventId, OwnedEventId, OwnedRoomAliasId, OwnedRoomId, OwnedRoomOrAliasId, OwnedServerName,
    OwnedUserId, RoomId, UserId,
};
use matrix_sdk::{Room, RoomState};
use matrix_sdk_ui::timeline::{Timeline, TimelineItem};
use tokio::sync::oneshot;

use super::history_share::OwnJoins;
use super::link_servers::Purpose;
use super::moderation::{Failure, Sent, Stop, Tries, failure, once, patiently};
use super::notify::ProfileIds;
use super::quiet::Shown;
use super::reach::{OwnAsked, ReachStep, Reaches};
use super::read_only::ReadOnly;
use super::readers::person_in;
use super::room_preview::{PreviewError, PreviewOutcome, Target};
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, Person, ReplyPreview, RoomKey, RowKey, UserKey};
use super::threads::ThreadKey;
use crate::fault::{self, Cause};
use crate::log_events;
use crate::reason::Reason;
use crate::storage::AcctId;

/// The core's facts about the link `href`, for every link a message has: the
/// scheme is what stands before the first `:`, and a UNC path starts with two
/// backslashes. Whether the link is a Matrix link is the answer of the core's
/// parser (HS-3), never the shell's.
#[must_use]
pub fn link_facts(href: &str) -> LinkFacts {
    LinkFacts {
        scheme: href
            .split_once(':')
            .map_or("", |(scheme, _)| scheme)
            .to_owned(),
        matrix: MatrixUri::parse_link(href).is_some(),
        unc_path: href.starts_with("\\\\"),
    }
}

/// A link command from the UI.
#[derive(Debug)]
pub enum LinkCommand {
    /// Find what a Matrix link names, for the UI to open it; with
    /// `confirmed`, carry out the join or the chat the user agreed to.
    Open {
        /// The link's target, as the message gave it.
        href: String,
        /// Whether the user was asked about this link and agreed (LA-9).
        confirmed: bool,
        /// Why the user joins, which everyone in the room can read (D463).
        /// Only a join sends it.
        reason: Option<Reason>,
        /// What the user agreed to with the chat, where
        /// [`LinkTarget::AskChat`] held it (D821).
        own: Option<OwnAsked>,
        /// Answered with what the link opens, or why it opens nothing.
        done: oneshot::Sender<LinkOutcome>,
    },
    /// Join the room a link names, as one of a list the user agreed to, for
    /// `/join` ([`join_listed`]). It runs beside the account's other
    /// commands.
    Join {
        /// The link to the room.
        href: String,
        /// Why the user joins, as for [`Self::Open`].
        reason: Option<Reason>,
        /// Pauses and cancels the list.
        stop: Stop,
        /// Answered with how it went.
        done: oneshot::Sender<Result<(), Failure>>,
    },
    /// Find an event the profile's interner has named, as the inbox names
    /// a message (D430), for the UI to go to it in its room.
    Locate {
        /// The room, as this account's key.
        room: RoomKey,
        /// The event.
        event: SharedEvent,
        /// Answered with where it is, or nothing where the account does not
        /// know the event as one of that room.
        done: oneshot::Sender<Option<LinkedEvent>>,
    },
    /// Find the message a row replies to, for the UI to go to it
    /// (`timeline::GoToReplied`, D521), among the messages of the timeline
    /// that shows the row.
    Replied {
        /// The room.
        room: RoomKey,
        /// Which of the room's timelines shows the row.
        shown: Shown,
        /// The reply's row.
        row: RowKey,
        /// Answered with where the message is, or nothing where the row is
        /// not there or is no reply.
        done: oneshot::Sender<Option<LinkedEvent>>,
    },
    /// Find the message that a draft answers and the room's timeline has not
    /// loaded, for the UI to go to it (`composer::GoToReplied`, D1251).
    Answered {
        /// The room.
        room: RoomKey,
        /// What the draft answers it by (`DraftQuote::row`).
        row: RowKey,
        /// Answered with where the message is, or nothing where `row` is no
        /// such message's.
        done: oneshot::Sender<Option<LinkedEvent>>,
    },
    /// Read what a Matrix link names, for its tooltip (D713), from what the
    /// account holds. It asks no server.
    Look {
        /// The link's target, as the message gave it.
        href: String,
        /// The room the link stands in.
        room: RoomKey,
        /// How the message it stands in came.
        came: LinkCame,
        /// Answered with what the link names, or nothing where that is
        /// neither a person nor a message of a room the account is in.
        done: oneshot::Sender<Option<LinkLook>>,
    },
    /// Read which person a link the user follows names (D714), for the UI
    /// to open their view. It asks no server, whoever they are.
    Person {
        /// The link's target, as the message gave it.
        href: String,
        /// Answered with the person, or why the link names none.
        done: oneshot::Sender<Result<UserKey, LinkError>>,
    },
    /// Write the `matrix.to` permalink of a row of the room's live
    /// timeline, for the UI to copy (`timeline::CopyPermalink`).
    Permalink {
        /// The room.
        room: RoomKey,
        /// The row, by the key the actor gave it.
        row: RowKey,
        /// Answered with the permalink, or why there is none.
        done: oneshot::Sender<PermalinkOutcome>,
    },
}

/// Go to an event the profile's interner has named where it stands
/// ([D435](../../../docs/architecture.md#decision-records)): in its room's
/// open live timeline, or in the open timeline of its thread. Older rows are
/// loaded until the timeline holds it, for [`REACH_PAGES`] pages at most,
/// and only while somebody waits for the answer.
#[derive(Debug)]
pub struct Reach {
    /// The room, as this account's key.
    pub room: RoomKey,
    /// The thread whose timeline to look in; `None` for the room's own.
    pub thread: Option<ThreadKey>,
    /// The event.
    pub event: SharedEvent,
    /// Answered with where it is, or nothing where the account does not know
    /// the event as one of that room.
    pub done: oneshot::Sender<Option<LinkedEvent>>,
}

/// How many pages of older rows a [`Reach`] loads.
pub const REACH_PAGES: usize = 10;

/// The item that shows `event`, if the UI has it:
/// matrix-sdk-ui 0.20.1 holds more items of a live timeline than it hands to
/// those who subscribed, and `Timeline::items` has them all. Those come one
/// page after another, as older ones from the homeserver do.
async fn shown(timeline: &Timeline, event: &EventId) -> Option<Arc<TimelineItem>> {
    let (items, _changes) = timeline.subscribe().await;
    let item = items.iter().find(|item| {
        item.as_event()
            .and_then(|held| held.event_id())
            .is_some_and(|held| held == event)
    })?;
    Some(Arc::clone(item))
}

/// The item that shows `event`, once the UI has it.
pub(super) async fn reach<T>(
    timeline: &Timeline,
    event: &EventId,
    page: u16,
    done: &oneshot::Sender<T>,
) -> Option<Arc<TimelineItem>> {
    let mut pages = 0;
    loop {
        if let Some(item) = shown(timeline, event).await {
            return Some(item);
        }
        if pages == REACH_PAGES || done.is_closed() {
            return None;
        }
        pages += 1;
        // At the start there is nothing older: what this page brought is
        // looked at once more, and then no other is asked for.
        match timeline.paginate_backwards(page).await {
            Ok(true) => pages = REACH_PAGES,
            Ok(false) => {}
            Err(_) => return None,
        }
    }
}

/// How the message that a link stands in came to the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LinkCame {
    /// Whether it arrived encrypted, or nobody knows.
    pub encrypted: bool,
    /// Whether only another account's keys decrypted it (D46).
    pub pooled: bool,
}

/// What a link's tooltip shows (D713).
#[derive(Clone, Debug)]
pub struct LinkLook {
    /// What the link names.
    pub names: LinkNames,
    /// The room whose name and picture of the person or of the message's
    /// sender these are: its settings say whether the picture is loaded.
    pub face_in: RoomKey,
    /// Whether the homeserver may be asked, without a click, for what the
    /// device does not hold of it: the core's answer (EG-30).
    pub asks: bool,
}

/// What a Matrix link names, as the account knows it.
#[derive(Clone, Debug)]
pub enum LinkNames {
    /// A person, as the link's room or a direct chat with them has them.
    Person(Person),
    /// A message of a room the account has joined.
    Message {
        /// The room.
        room: RoomKey,
        /// The message, as a quote shows one.
        preview: Arc<ReplyPreview>,
    },
}

/// Why a row has no permalink. The messages name no identifier.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PermalinkError {
    /// The room's live timeline is not open in this account.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The live timeline holds no event row of that key.
    #[error("the timeline lists no such row")]
    NoSuchRow,
    /// The row is a local echo: the server has not given it an event ID.
    #[error("the message has not been sent yet")]
    NotSent,
    /// The store could not give the room's routing servers.
    #[error("the room's servers could not be read")]
    Route,
    /// The core's parser refused the room ID, the event ID or a routing
    /// server that ruma gave.
    #[error("an identifier of the permalink is not valid")]
    Identifier,
}

impl PermalinkError {
    /// The reason as a written-out word, for the log outline.
    fn reason(&self) -> &'static str {
        match self {
            Self::NotOpen => "not_open",
            Self::NoSuchRow => "no_such_row",
            Self::NotSent => "not_sent",
            Self::Route => "route",
            Self::Identifier => "identifier",
        }
    }
}

/// The `matrix.to` link to a row, and what it says of the user (D1320). Its
/// `Debug` prints no link.
#[derive(Clone, PartialEq, Eq)]
pub struct Permalink {
    /// The link.
    pub link: String,
    /// Which servers it names.
    pub through: Through,
}

impl std::fmt::Debug for Permalink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Permalink")
            .field("through", &self.through)
            .finish_non_exhaustive()
    }
}

/// Which servers a link names. Of several links the greatest counts: one that
/// has to be asked for is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Through {
    /// Servers that say nothing of the user, or that the user lets links name.
    Servers,
    /// None: it opens only for those who are in the room.
    Nobody,
    /// The user's own alone: there is no other, and the user is asked before
    /// the link is copied.
    OwnOnly,
}

/// What a permalink command answers.
pub type PermalinkOutcome = Result<Permalink, PermalinkError>;

/// A channel for a permalink's answer.
pub fn permalink_reply() -> (
    oneshot::Sender<PermalinkOutcome>,
    oneshot::Receiver<PermalinkOutcome>,
) {
    oneshot::channel()
}

/// Where the event a link names is, in the room it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkedEvent {
    /// The room's live timeline has loaded it: this row.
    Row(RowKey),
    /// It is not loaded: the number to ask the event panel's focused
    /// timeline for (`FocusTarget::Link`, D68).
    NotLoaded(u64),
}

/// What a Matrix link opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A room the account has joined, or has just joined or created: the
    /// room itself, the room of an event, or the direct room with a user.
    Room {
        /// The room.
        room: RoomKey,
        /// The event the link names, if it names one.
        event: Option<LinkedEvent>,
    },
    /// The account has not joined the room the link names: the UI asks
    /// before joining (LA-9). Nothing started.
    AskJoin,
    /// The account has no joined direct room with the user the link names:
    /// the UI asks before starting a chat (LA-9). Nothing started.
    AskChat {
        /// Set where the user is another of the user's accounts, which the
        /// question then says (D821).
        own: Option<OwnAsked>,
    },
}

/// Why a Matrix link opens nothing.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// The core's parser does not accept the link.
    #[error("not a Matrix link")]
    NotMatrix,
    /// The parser accepted the link, but ruma refuses its identifier.
    #[error("the link's identifier is not valid")]
    Identifier,
    /// The homeserver did not let the account join the room.
    #[error("the room could not be joined")]
    JoinFailed,
    /// The homeserver does not allow the account to join the room. It may be
    /// one that takes requests to join (D740).
    #[error("the room does not let this account join")]
    JoinForbidden,
    /// The account is invited to the room, and a join that takes up an
    /// invitation cannot carry a reason (D463). Nothing was sent.
    #[error("you are invited to this room, and an invitation is accepted without a reason")]
    ReasonForInvitation,
    /// The account is in the room, so there is no join to give a reason for
    /// (D463). Nothing was sent.
    #[error("you are in this room already, so there is no join to give a reason for")]
    ReasonForJoined,
    /// The homeserver did not create the direct chat.
    #[error("the chat could not be started")]
    ChatFailed,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

impl LinkError {
    /// The reason as a written-out word, for the log outline.
    pub(super) fn reason(&self) -> &'static str {
        match self {
            Self::NotMatrix => "not_matrix",
            Self::Identifier => "identifier",
            Self::JoinFailed => "join_failed",
            Self::JoinForbidden => "join_forbidden",
            Self::ReasonForInvitation => "reason_for_invitation",
            Self::ReasonForJoined => "reason_for_joined",
            Self::ChatFailed => "chat_failed",
            Self::HeldBack(why) => why.name(),
        }
    }
}

/// What a link command answers.
pub type LinkOutcome = Result<LinkTarget, LinkError>;

/// A channel for a link's answer.
pub fn link_reply() -> (oneshot::Sender<LinkOutcome>, oneshot::Receiver<LinkOutcome>) {
    oneshot::channel()
}

/// The events links named that the room's live timeline had not loaded,
/// by the number the event panel asks for them with. Clones share them.
#[derive(Clone, Default)]
pub(super) struct Links(Arc<Mutex<LinksInner>>);

#[derive(Default)]
struct LinksInner {
    events: HashMap<u64, (RoomKey, OwnedEventId)>,
    next: u64,
    /// Where the homeserver may be asked for what a link names (D713), once
    /// the account's actor said it. Without one it isn't asked.
    look_ups: Option<LookUps>,
    /// Whom to tell of the rooms this device joins (D1107).
    joins: Option<OwnJoins>,
}

impl Links {
    /// Has `joins` told of the rooms joined by a link.
    pub(super) fn tell(&self, joins: Option<OwnJoins>) {
        let mut links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        links.joins = joins;
    }

    fn joins(&self) -> Option<OwnJoins> {
        let links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        links.joins.clone()
    }

    /// Has account `acct` ask its homeserver for what a link names where
    /// `settings` allow it.
    pub(super) fn look_up_with(&self, acct: AcctId, settings: Option<RoomSettingsLookups>) {
        let mut links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        links.look_ups = Some(LookUps { acct, settings });
    }

    /// Where the homeserver may be asked for what a link names.
    fn look_ups(&self) -> Option<LookUps> {
        let links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        links.look_ups.clone()
    }

    /// The number of `event` in `room`, made on first sight.
    pub(super) fn number(&mut self, room: RoomKey, event: OwnedEventId) -> u64 {
        let mut links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((key, _)) = links
            .events
            .iter()
            .find(|(_, (r, e))| *r == room && *e == event)
        {
            return *key;
        }
        links.next += 1;
        let key = links.next;
        links.events.insert(key, (room, event));
        key
    }

    /// The event number `key` names, if it was made here for `room`.
    pub(crate) fn event(&self, key: u64, room: RoomKey) -> Option<OwnedEventId> {
        let links = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        links
            .events
            .get(&key)
            .filter(|(r, _)| *r == room)
            .map(|(_, e)| e.clone())
    }
}

/// What reads the settings of a link's room.
#[derive(Clone)]
struct LookUps {
    acct: AcctId,
    settings: Option<RoomSettingsLookups>,
}

/// Where the homeserver may be asked for what a link names.
const LOOK_UP: &str = "privacy.tooltips.look_up";

impl LookUps {
    /// Whether the homeserver may be asked for what a link in `room` names:
    /// the core's answer (EG-30).
    async fn asks(&self, client: &Client, room: &Room, came: LinkCame) -> bool {
        let setting = match &self.settings {
            None => Read::Absent,
            Some(lookups) => {
                let inputs = room_settings::read_inputs(client, room).await;
                let wanted = [LOOK_UP.to_owned()];
                let values = lookups.ask(&self.acct.to_string(), &inputs, &wanted).await;
                let value = values.and_then(|values| values.into_iter().next().flatten());
                match value.as_ref().and_then(serde_json::Value::as_str) {
                    Some("never") => Read::Value(LinkLookUp::Never),
                    Some("unencrypted") => Read::Value(LinkLookUp::Unencrypted),
                    Some("always") => Read::Value(LinkLookUp::Always),
                    _ => Read::Failed,
                }
            }
        };
        link_looked_up(
            &setting,
            super::notify::encryption(room),
            came.encrypted,
            came.pooled,
        )
    }
}

/// What `href`, a link in the room `at`, names, from what the client holds
/// (D713). It asks no server, so an alias is that of the one joined room
/// that claims it: the tooltip names the room the message is in, and where
/// a click goes is [`named`]'s to say.
async fn look(
    client: &Client,
    keys: &Keys,
    look_ups: Option<LookUps>,
    (href, at, came): (&str, RoomKey, LinkCame),
) -> Option<LinkLook> {
    let uri = MatrixUri::parse_link(href)?;
    let id = id_text(&uri).ok()?;
    let here = client.get_room(&keys.room_id(at)?)?;
    let asks = match look_ups {
        Some(look_ups) => look_ups.asks(client, &here, came).await,
        None => false,
    };
    let (names, face_in) = match uri.kind() {
        UriKind::User => {
            let user = OwnedUserId::try_from(id).ok()?;
            let (person, of) = known_as(client, keys, &here, &user).await;
            (LinkNames::Person(person), of)
        }
        UriKind::RoomId | UriKind::RoomAlias => {
            let event = event_id(&uri).ok()??;
            let room = joined(client, uri.kind(), id)?;
            let room = keys.room(room.room_id());
            let mut face_in = room;
            let mut preview = keys.quotes().linked(keys, room, &event, asks);
            // Its room may hold the names of those alone who wrote lately.
            if preview.named_by_id
                && let Ok(sender) = OwnedUserId::try_from(preview.sender_name.as_str())
            {
                let (known, of) = known_as(client, keys, &here, &sender).await;
                if let Some(name) = known.display_name() {
                    name.clone_into(&mut preview.sender_name);
                    preview.named_by_id = false;
                    preview.face = known.face;
                    face_in = of;
                }
            }
            let preview = Arc::new(preview);
            (LinkNames::Message { room, preview }, face_in)
        }
    };
    Some(LinkLook {
        names,
        face_in,
        asks,
    })
}

/// `user` as the room `here` has them, or else as a direct chat with them
/// does, where that alone has a name; and which of the rooms that is.
async fn known_as(client: &Client, keys: &Keys, here: &Room, user: &UserId) -> (Person, RoomKey) {
    let person = person_in(here, keys, user).await;
    let here = keys.room(here.room_id());
    if person.display_name().is_some() {
        return (person, here);
    }
    for chat in client.get_dm_rooms(user) {
        let known = person_in(&chat, keys, user).await;
        if known.display_name().is_some() {
            return (known, keys.room(chat.room_id()));
        }
    }
    (person, here)
}

/// The one room the account has joined that has the ID or claims the alias
/// `id`.
fn joined(client: &Client, kind: UriKind, id: &str) -> Option<Room> {
    if matches!(kind, UriKind::RoomId) {
        let room = client.get_room(&OwnedRoomId::try_from(id).ok()?)?;
        return (room.state() == RoomState::Joined).then_some(room);
    }
    let alias = OwnedRoomAliasId::try_from(id).ok()?;
    let mut claim = client
        .joined_rooms()
        .into_iter()
        .filter(|room| claims(room, &alias));
    claim.next().filter(|_| claim.next().is_none())
}

/// Whether `room` says that `alias` is its own, which anyone who may set its
/// aliases can have it say.
fn claims(room: &Room, alias: &OwnedRoomAliasId) -> bool {
    room.canonical_alias().as_ref() == Some(alias) || room.alt_aliases().contains(alias)
}

/// Carries out a link command. `open` gives a room's live timeline or
/// another one, if it is open, and the generation its rows' keys are made
/// with.
pub(super) async fn command(
    client: &Client,
    keys: &Keys,
    ids: Option<&ProfileIds>,
    links: &mut Links,
    (read_only, reaches): (&ReadOnly, &Reaches),
    open: impl Fn(RoomKey, Shown) -> Option<(Arc<Timeline>, u64)>,
    command: LinkCommand,
) {
    let live = |room| open(room, Shown::Room);
    let (href, confirmed, reason, own, done) = match command {
        LinkCommand::Open {
            href,
            confirmed,
            reason,
            own,
            done,
        } => (href, confirmed, reason, own, done),
        LinkCommand::Locate { room, event, done } => {
            let named = ids
                .and_then(|ids| ids.event_id(event))
                .filter(|(id, _)| keys.room_id(room).as_ref() == Some(id));
            let answer = match named {
                Some((_, event)) => Some(locate(keys, links, &live, room, event).await),
                None => None,
            };
            let _gone = done.send(answer);
            return;
        }
        LinkCommand::Join {
            href,
            reason,
            stop,
            done,
        } => {
            let joins = links.joins();
            let of = (client, keys, read_only);
            let joined = join_told(of, &href, reason.as_ref(), &stop, joins.as_ref());
            let _gone = done.send(joined.await);
            return;
        }
        LinkCommand::Replied {
            room,
            shown,
            row,
            done,
        } => {
            let there = |room| open(room, shown);
            let answer = match replied_to(keys, there(room), room, row).await {
                Some(event) => Some(locate(keys, links, &there, room, event).await),
                None => None,
            };
            let _gone = done.send(answer);
            return;
        }
        LinkCommand::Answered { room, row, done } => {
            let there = |room| open(room, Shown::Room);
            let answer = match keys.quotes().event_of(room, row) {
                Some(event) => Some(locate(keys, links, &there, room, event).await),
                None => None,
            };
            let _gone = done.send(answer);
            return;
        }
        LinkCommand::Look {
            href,
            room,
            came,
            done,
        } => {
            let look_ups = links.look_ups();
            let _gone = done.send(look(client, keys, look_ups, (&href, room, came)).await);
            return;
        }
        LinkCommand::Person { href, done } => {
            let person = linked_user(&href).map(|user| keys.user(&user));
            log_events::ended!(
                person.is_ok(), debug | warn,
                name: log_events::ACCOUNT_LINK_PERSON,
                ok = person.is_ok()
            );
            let _gone = done.send(person);
            return;
        }
        LinkCommand::Permalink { room, row, done } => {
            permalink_told(client, keys, live(room), (room, row), done).await;
            return;
        }
    };
    let link = Followed {
        href: &href,
        confirmed,
        reason: reason.as_ref(),
        own,
    };
    let guards = (read_only, reaches);
    let answer = carry_out(client, keys, links, guards, &live, link).await;
    match &answer {
        Ok(LinkTarget::Room { room, .. }) => {
            tracing::debug!(name: log_events::ACCOUNT_LINK_OPENED, room = room.0);
        }
        Ok(LinkTarget::AskJoin) => {
            tracing::debug!(name: log_events::ACCOUNT_LINK_ASKED, ask = "join");
        }
        Ok(LinkTarget::AskChat { .. }) => {
            tracing::debug!(name: log_events::ACCOUNT_LINK_ASKED, ask = "chat");
        }
        Err(e) => {
            tracing::info!(name: log_events::ACCOUNT_LINK_REFUSED, reason = e.reason());
        }
    }
    let _gone = done.send(answer);
}

/// The core's answer for `href`, over what the client holds now (LA-8 to
/// LA-10), with the link as the parser read it. Asks a server only what
/// [`named`] does.
async fn decide(
    client: &Client,
    keys: &Keys,
    href: &str,
    confirmed: bool,
) -> Result<(MatrixUri, LinkOpens), LinkError> {
    let uri = MatrixUri::parse_link(href).ok_or(LinkError::NotMatrix)?;
    let rooms = named(client, &uri).await?;
    let answer = opens(&uri, &rooms, keys, confirmed);
    Ok((uri, answer))
}

/// A link the user follows.
#[derive(Clone, Copy)]
struct Followed<'a> {
    href: &'a str,
    /// Whether the user was asked and agreed.
    confirmed: bool,
    /// Why they join.
    reason: Option<&'a Reason>,
    /// What they agreed to about a chat with an account of their own.
    own: Option<OwnAsked>,
}

/// Carries out the core's answer for `link`.
async fn carry_out(
    client: &Client,
    keys: &Keys,
    links: &mut Links,
    (read_only, reaches): (&ReadOnly, &Reaches),
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    link: Followed<'_>,
) -> LinkOutcome {
    let (uri, answer) = decide(client, keys, link.href, link.confirmed).await?;
    match answer {
        LinkOpens::Room { .. } if link.reason.is_some() => Err(LinkError::ReasonForJoined),
        LinkOpens::Room { room, event } => {
            let room = RoomKey(room);
            let event = if event {
                let id = event_id(&uri)?.ok_or(LinkError::Identifier)?;
                Some(locate(keys, links, live, room, id).await)
            } else {
                None
            };
            Ok(LinkTarget::Room { room, event })
        }
        LinkOpens::AskJoin => Ok(LinkTarget::AskJoin),
        LinkOpens::AskChat => {
            let user = link_user(&uri)?;
            let own = reaches.permit(client, &user, ReachStep::DirectChat, None);
            Ok(LinkTarget::AskChat { own: own.err() })
        }
        LinkOpens::Join => {
            read_only.check_account(Act::Join).await?;
            let before = match links.joins() {
                Some(joins) => Some(joins.before(None).await),
                None => None,
            };
            let joined = join(client, &uri, link.reason).await;
            if let (Some(before), Ok(room)) = (before, &joined) {
                before.joined(room);
            }
            log_events::ended!(
                joined.is_ok(), info | warn,
                name: log_events::ACCOUNT_LINK_JOINED,
                ok = joined.is_ok()
            );
            let room = keys.room(&joined?);
            // A room joined just now has no live timeline yet: its event
            // opens in the event panel.
            let event = event_id(&uri)?.map(|id| LinkedEvent::NotLoaded(links.number(room, id)));
            Ok(LinkTarget::Room { room, event })
        }
        LinkOpens::Chat => {
            // A chat about to be made has no room to read the setting for.
            read_only.check_account(Act::NewRoom).await?;
            let user = link_user(&uri)?;
            if let Err(asked) = reaches.permit(client, &user, ReachStep::DirectChat, link.own) {
                return Ok(LinkTarget::AskChat { own: Some(asked) });
            }
            let started = start_chat(client, &user).await;
            log_events::ended!(
                started.is_ok(), info | warn,
                name: log_events::ACCOUNT_LINK_CHAT_STARTED,
                ok = started.is_ok()
            );
            Ok(LinkTarget::Room {
                room: keys.room(started?.room_id()),
                event: None,
            })
        }
    }
}

/// The user the link `href` names.
fn linked_user(href: &str) -> Result<OwnedUserId, LinkError> {
    let uri = MatrixUri::parse_link(href).ok_or(LinkError::NotMatrix)?;
    if link_shows(&uri) != LinkShows::Person {
        return Err(LinkError::Identifier);
    }
    OwnedUserId::try_from(id_text(&uri)?).map_err(|_refused| LinkError::Identifier)
}

/// The link's identifier as text.
fn id_text(uri: &MatrixUri) -> Result<&str, LinkError> {
    std::str::from_utf8(uri.id()).map_err(|_not_utf8| LinkError::Identifier)
}

/// The event the link names, if it names one.
fn event_id(uri: &MatrixUri) -> Result<Option<OwnedEventId>, LinkError> {
    uri.event()
        .map(|bytes| {
            std::str::from_utf8(bytes)
                .ok()
                .and_then(|text| OwnedEventId::try_from(text).ok())
                .ok_or(LinkError::Identifier)
        })
        .transpose()
}

/// How long the homeserver has to say which room an alias names, before the
/// user is asked instead. The actor carries out no other command meanwhile.
const ALIAS_TIMEOUT: Duration = Duration::from_secs(10);

/// The rooms the client holds that the link's identifier names, in the
/// client's order. For an alias that a joined room claims, the one room the
/// account's homeserver says it names, if the client holds it.
pub async fn named(client: &Client, uri: &MatrixUri) -> Result<Vec<Room>, LinkError> {
    let id = id_text(uri)?;
    Ok(match uri.kind() {
        UriKind::RoomId => {
            let id = OwnedRoomId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client.get_room(&id).into_iter().collect()
        }
        UriKind::RoomAlias => {
            let alias = OwnedRoomAliasId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            let mut rooms = client.joined_rooms().into_iter();
            let claimed = rooms.any(|room| claims(&room, &alias));
            if claimed {
                resolve(client, alias).await.into_iter().collect()
            } else {
                // No room that could open: the core asks about the join.
                Vec::new()
            }
        }
        UriKind::User => {
            let user = OwnedUserId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client.get_dm_rooms(&user).collect()
        }
    })
}

/// The room `alias` names, by the account's homeserver, when the client
/// holds it. `None` too when the homeserver does not answer in time.
async fn resolve(client: &Client, alias: OwnedRoomAliasId) -> Option<Room> {
    let config = RequestConfig::new().disable_retry().timeout(ALIAS_TIMEOUT);
    let answer = client
        .send(get_alias::v3::Request::new(alias))
        .with_request_config(config)
        .await;
    let failure = answer.as_ref().err().map(|error| fault::cause(error));
    let Cause { why, status, code } = failure.unwrap_or_default();
    log_events::ended!(
        answer.is_ok(), debug | warn,
        name: log_events::ACCOUNT_LINK_ALIAS_RESOLVED,
        ok = answer.is_ok(),
        why,
        status,
        code
    );
    client.get_room(&answer.ok()?.room_id)
}

/// The room a link names, for a preview of it (D730).
pub(super) fn room_target(href: &str) -> PreviewOutcome<Target> {
    MatrixUri::parse_link(href)
        .filter(|uri| !matches!(uri.kind(), UriKind::User))
        .and_then(|uri| target(&uri).ok())
        .map(|(id, via)| Target { id, via })
        .ok_or(PreviewError::NoRoomNamed)
}

/// What a link opens among `rooms`, the rooms the client holds that the
/// link's identifier names, in the client's order: the core's answer, with
/// `confirmed` saying whether the user agreed to a join or a chat. The
/// members view asks the same for a member's direct room
/// (`super::members`), never confirmed.
pub(super) fn opens(uri: &MatrixUri, rooms: &[Room], keys: &Keys, confirmed: bool) -> LinkOpens {
    let held: Vec<HeldRoom> = rooms
        .iter()
        .map(|room| HeldRoom {
            room: keys.room(room.room_id()).0,
            joined: room.state() == RoomState::Joined,
        })
        .collect();
    link_opens(uri, &held, confirmed)
}

/// Where `event` of `room` is: its row in the timeline that `live` gives,
/// the room's live one or another, or a number for the event panel.
pub(super) async fn locate(
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    event: OwnedEventId,
) -> LinkedEvent {
    if let Some((timeline, generation)) = live(room)
        && let Some(item) = shown(&timeline, &event).await
    {
        return LinkedEvent::Row(keys.row(room, generation, &item));
    }
    LinkedEvent::NotLoaded(links.number(room, event))
}

/// The room the link names, and the servers to join it over.
fn target(uri: &MatrixUri) -> Result<(OwnedRoomOrAliasId, Vec<OwnedServerName>), LinkError> {
    let id =
        OwnedRoomOrAliasId::try_from(id_text(uri)?).map_err(|_refused| LinkError::Identifier)?;
    let via = uri
        .via()
        .iter()
        .map(|name| {
            std::str::from_utf8(name)
                .ok()
                .and_then(|text| OwnedServerName::try_from(text).ok())
                .ok_or(LinkError::Identifier)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((id, via))
}

/// The event that row `row` of `timeline`, one of `room`'s, replies to.
async fn replied_to(
    keys: &Keys,
    timeline: Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    row: RowKey,
) -> Option<OwnedEventId> {
    let (timeline, generation) = timeline?;
    let items = timeline.items().await;
    let item = items
        .iter()
        .find(|i| keys.row(room, generation, i) == row)?;
    let reply = item.as_event()?.content().in_reply_to()?;
    Some(reply.event_id)
}

/// The room the link names, by its ID or alias, and the servers it gives.
pub(super) fn address(
    uri: &MatrixUri,
) -> Result<(OwnedRoomOrAliasId, Vec<OwnedServerName>), LinkError> {
    let id =
        OwnedRoomOrAliasId::try_from(id_text(uri)?).map_err(|_refused| LinkError::Identifier)?;
    let via = uri
        .via()
        .iter()
        .map(|name| {
            std::str::from_utf8(name)
                .ok()
                .and_then(|text| OwnedServerName::try_from(text).ok())
                .ok_or(LinkError::Identifier)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((id, via))
}

/// Joins the room the link names, over its routing servers (inventory row
/// 29), on the account's own client. With a `reason` this module sends the
/// request itself, since the SDK's join has no place for one (D463).
///
/// # Errors
///
/// [`LinkError::Identifier`] where ruma refuses the link's identifier,
/// [`LinkError::ReasonForInvitation`], [`LinkError::ReasonForJoined`],
/// [`LinkError::JoinForbidden`], or [`LinkError::JoinFailed`].
pub async fn join(
    client: &Client,
    uri: &MatrixUri,
    reason: Option<&Reason>,
) -> Result<OwnedRoomId, LinkError> {
    let (id, via) = address(uri)?;
    if let Some(reason) = reason {
        return join_with_reason(client, id, via, reason).await;
    }
    let joined = with_the_sdk(client, &id, &via).await;
    joined
        .map(|room| room.room_id().to_owned())
        .map_err(|error| {
            fault::failed("link_join", &error);
            refused(error.client_api_error_kind())
        })
}

/// What a join that the homeserver answered with `kind` failed for.
const fn refused(kind: Option<&ErrorKind>) -> LinkError {
    match kind {
        Some(ErrorKind::Forbidden) => LinkError::JoinForbidden,
        _ => LinkError::JoinFailed,
    }
}

/// The SDK's join, which for an invitation also takes the history the
/// inviter shared.
async fn with_the_sdk(
    client: &Client,
    id: &OwnedRoomOrAliasId,
    via: &[OwnedServerName],
) -> matrix_sdk::Result<Room> {
    client.join_room_by_id_or_alias(id, via).await
}

/// How long a room that was joined with a reason may take to come with the
/// sync. The account has joined it all the same, and carries out no other
/// command meanwhile.
const ARRIVES_WITHIN: Duration = Duration::from_secs(10);

/// Joins a room and says why. What the SDK's join does beyond the request
/// is for an invitation: it marks a direct chat and takes the history the
/// inviter shared, in steps that cannot be called apart (matrix-sdk 0.20.1,
/// `Client::finish_join_room`). So a room the account is invited to is
/// refused here. The room is there once a sync brings it.
async fn join_with_reason(
    client: &Client,
    id: OwnedRoomOrAliasId,
    via: Vec<OwnedServerName>,
    reason: &Reason,
) -> Result<OwnedRoomId, LinkError> {
    let room = match OwnedRoomId::try_from(id.clone()) {
        Ok(room) => room,
        // As the SDK's join asks first, too.
        Err(alias) => {
            client
                .resolve_room_alias(&alias)
                .await
                .map_err(|error| {
                    fault::failed("link_alias", &error);
                    LinkError::JoinFailed
                })?
                .room_id
        }
    };
    match client.get_room(&room).map(|room| room.state()) {
        Some(RoomState::Invited) => return Err(LinkError::ReasonForInvitation),
        Some(RoomState::Joined) => return Err(LinkError::ReasonForJoined),
        _ => {}
    }
    let mut request = join_room_by_id_or_alias::v3::Request::new(id);
    request.via = via;
    request.reason = Reason::field(Some(reason));
    let joined = client
        .send(request)
        .await
        .map_err(|error| {
            fault::failed("link_join", &error);
            refused(error.client_api_error_kind())
        })?
        .room_id;
    let came = async {
        let room = client.await_room_remote_echo(&joined).await;
        // A room the account was in before is there already, as left.
        let mut changes = room.subscribe_info();
        while room.state() != RoomState::Joined && changes.next().await.is_some() {}
    };
    let _late = tokio::time::timeout(ARRIVES_WITHIN, came).await;
    Ok(joined)
}

/// The room `id` names, where the account's store has it. The homeserver
/// says which room an alias names, as the SDK's join asks it first, too.
async fn held(
    client: &Client,
    id: &OwnedRoomOrAliasId,
    stop: &mut Stop,
) -> Result<Option<Room>, Failure> {
    let room = match OwnedRoomId::try_from(id.clone()) {
        Ok(room) => room,
        Err(alias) => {
            let ask = || {
                let request = client.send(get_alias::v3::Request::new(alias.clone()));
                let request = request.with_request_config(once());
                async move { request.await.map_err(Into::into) }
            };
            let asked = patiently(stop, ask).await;
            // Without an answer nothing was joined: that is no doubt.
            asked
                .map_err(|failure| match failure {
                    Failure::Unclear => Failure::Refused,
                    known => known,
                })?
                .room_id
        }
    };
    Ok(client.get_room(&room))
}

/// How long the SDK's join may take, which sends its request again by itself
/// while the homeserver wants a pause.
const JOIN_WAITS: Duration = Duration::from_secs(120);

/// Joins the room `href` names, one of a list the user agreed to (inventory
/// row 29). The core judges it as it does a link (LA-8 to LA-10), again
/// after each pause. Only an invited account takes the SDK's join, which then
/// takes the history the inviter shared: for any other room it is the one
/// request alone, so that a pause the homeserver wants is seen and counted
/// down (D681), and the sync brings the room. A `reason` goes with that one
/// request, so none can go with an invitation taken up (D463).
///
/// # Errors
///
/// [`Failure::ReasonForInvitation`] and [`Failure::ReasonForJoined`] where
/// there is no join to send the reason with, and what the core, the user's
/// cancel or the homeserver refuses it for.
pub async fn join_listed(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    href: &str,
    reason: Option<&Reason>,
    stop: &Stop,
) -> Result<(), Failure> {
    join_told((client, keys, read_only), href, reason, stop, None).await
}

/// As [`join_listed`], and tells `joins` of the room.
pub(super) async fn join_told(
    (client, keys, read_only): (&Client, &Keys, &ReadOnly),
    href: &str,
    reason: Option<&Reason>,
    stop: &Stop,
    joins: Option<&OwnJoins>,
) -> Result<(), Failure> {
    let mut tries = Tries::new(stop, vec![0]);
    loop {
        let _kept = tries.stop.keep().await?;
        let (uri, answer) = decide(client, keys, href, true)
            .await
            .map_err(|_unnamed| Failure::UnknownRoom)?;
        match answer {
            // It is in the room already.
            LinkOpens::Room { .. } if reason.is_none() => return Ok(()),
            LinkOpens::Room { .. } => return Err(Failure::ReasonForJoined),
            LinkOpens::Join => {}
            LinkOpens::AskJoin | LinkOpens::AskChat | LinkOpens::Chat => {
                return Err(Failure::UnknownRoom);
            }
        }
        read_only.check_account(Act::Join).await?;
        let (id, via) = address(&uri).map_err(|_unnamed| Failure::UnknownRoom)?;
        let held = held(client, &id, &mut tries.stop).await?;
        let state = held.as_ref().map(|room| room.state());
        let invited = held.filter(|room| room.state() == RoomState::Invited);
        match state {
            Some(RoomState::Invited) if reason.is_some() => {
                return Err(Failure::ReasonForInvitation);
            }
            Some(RoomState::Joined) if reason.is_some() => return Err(Failure::ReasonForJoined),
            _ => {}
        }
        let before = match joins {
            Some(joins) => Some(joins.before(None).await),
            None => None,
        };
        let sent = if let Some(room) = invited {
            let id_of = room.room_id().to_owned();
            let join = Box::pin(with_the_sdk(client, &id, &via));
            match tries.sdk(JOIN_WAITS, join).await {
                Ok(Sent::Paused) => Sent::Paused,
                Ok(Sent::Got(Ok(_joined))) => Sent::Got(id_of),
                // What the SDK does after the request may fail, or its
                // answer be lost: whether the account joined is read from
                // the room.
                Ok(Sent::Got(Err(_))) | Err(Failure::Unclear)
                    if room.state() == RoomState::Joined =>
                {
                    Sent::Got(id_of)
                }
                Ok(Sent::Got(Err(error))) => return Err(failure(&error)),
                Err(failure) => return Err(failure),
            }
        } else {
            let mut request = join_room_by_id_or_alias::v3::Request::new(id);
            request.via = via;
            request.reason = Reason::field(reason);
            let request = client.send(request).with_request_config(once());
            tries
                .act(async move {
                    request
                        .await
                        .map(|joined| joined.room_id)
                        .map_err(Into::into)
                })
                .await?
        };
        if let Sent::Got(room) = sent {
            if let Some(before) = before {
                before.joined(&room);
            }
            tracing::info!(name: log_events::ACCOUNT_LINK_JOINED, ok = true);
            return Ok(());
        }
    }
}

/// Starts a direct chat with the user the link names (inventory row 47):
/// the SDK's direct room, encrypted, inviting them, on the account's own
/// client.
fn link_user(uri: &MatrixUri) -> Result<OwnedUserId, LinkError> {
    OwnedUserId::try_from(id_text(uri)?).map_err(|_refused| LinkError::Identifier)
}

/// Starts a direct chat with the user a link names (inventory row 47), once
/// [`Reaches::permit`] let it through: the SDK's direct room, encrypted,
/// inviting them, on the account's own client.
async fn start_chat(client: &Client, user: &UserId) -> Result<Room, LinkError> {
    start_dm(client, user).await.map_err(|error| {
        fault::failed("link_chat", &error);
        LinkError::ChatFailed
    })
}

/// The one call that creates a direct chat, for a link and for the members
/// view, each only on the core's `Chat` (LA-9; inventory row 47):
/// `Client::create_dm`, a room with the SDK's trusted-private preset,
/// encrypted, inviting `user`, then marked direct in the account's
/// `m.direct`, all on the account's own homeserver.
pub(super) async fn start_dm(client: &Client, user: &UserId) -> matrix_sdk::Result<Room> {
    client.create_dm(user).await
}

/// [`permalink`] for the command, which `done` is told of and the log.
pub(super) async fn permalink_told(
    client: &Client,
    keys: &Keys,
    live: Option<(Arc<Timeline>, u64)>,
    (room, row): (RoomKey, RowKey),
    done: oneshot::Sender<PermalinkOutcome>,
) {
    let answer = permalink(client, keys, live, room, row).await;
    match &answer {
        Ok(_) => {
            tracing::debug!(name: log_events::ACCOUNT_PERMALINK_WRITTEN, room = room.0);
        }
        Err(e) => tracing::info!(
            name: log_events::ACCOUNT_PERMALINK_REFUSED,
            reason = e.reason()
        ),
    }
    let _gone = done.send(answer);
}

/// The permalink of `row` of `room`'s live timeline, `live` with the
/// generation its rows' keys are made with, if one is open. Reads the
/// store, and asks the homeserver for the room's members where the store
/// knows no server to name but the user's own (D1320).
///
/// # Errors
///
/// Why the row has no permalink: no live timeline, no event row of that
/// key, a local echo, a store that cannot give the routing servers, or an
/// identifier the core's parser refuses.
pub async fn permalink(
    client: &Client,
    keys: &Keys,
    live: Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    row: RowKey,
) -> PermalinkOutcome {
    let (timeline, generation) = live.ok_or(PermalinkError::NotOpen)?;
    let event = timeline
        .items()
        .await
        .iter()
        .find(|i| keys.row(room, generation, i) == row)
        .and_then(|i| i.as_event().cloned())
        .ok_or(PermalinkError::NoSuchRow)?;
    let event_id = event.event_id().ok_or(PermalinkError::NotSent)?.to_owned();
    let room_id = keys.room_id(room).ok_or(PermalinkError::NotOpen)?;
    let sdk_room = client.get_room(&room_id).ok_or(PermalinkError::NotOpen)?;
    let named = keys
        .link_servers()
        .of_room(&sdk_room, Purpose::Copied)
        .await
        .map_err(|_unread| PermalinkError::Route)?;
    Ok(Permalink {
        link: permalink_text(&room_id, &event_id, &named.servers)?,
        through: match (named.asks, named.servers.is_empty()) {
            (true, _) => Through::OwnOnly,
            (false, true) => Through::Nobody,
            (false, false) => Through::Servers,
        },
    })
}

/// The `matrix.to` permalink of `event` in `room` through `via`, written by
/// the core (ID-13, ID-14) after its own parsers read each identifier ruma
/// gave. The conversion is the shell's; what is written is the core's.
///
/// # Errors
///
/// [`PermalinkError::Identifier`] where the core's parser refuses the room
/// ID, the event ID or a routing server.
pub fn permalink_text(
    room: &RoomId,
    event: &EventId,
    via: &[OwnedServerName],
) -> Result<String, PermalinkError> {
    let room =
        core_ids::RoomId::parse(room.as_str()).map_err(|_refused| PermalinkError::Identifier)?;
    let event =
        core_ids::EventId::parse(event.as_str()).map_err(|_refused| PermalinkError::Identifier)?;
    let via = via
        .iter()
        .map(|server| {
            core_ids::ServerName::parse(server.as_str())
                .map_err(|_refused| PermalinkError::Identifier)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MatrixUri::of_event(&room, &event, &via).format_matrix_to())
}
