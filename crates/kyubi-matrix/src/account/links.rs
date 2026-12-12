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
//!   the UI puts to the user. Nothing is fetched: a room alias is looked up
//!   among the aliases of the rooms the client holds, never resolved on
//!   the server;
//! - when the user confirms, the UI sends the link again, confirmed, and
//!   the core's answer is asked again over what the client holds then: a
//!   room joined meanwhile opens, and otherwise the core answers `Join` or
//!   `Chat`. A join goes over the link's routing servers
//!   (`Client::join_room_by_id_or_alias`; inventory row 29), and a chat is
//!   the SDK's direct room with the user (`Client::create_dm`; inventory
//!   row 47).
//!
//! The identifier bytes the parser gives were proved to be UTF-8 (Q144), so
//! `std::str::from_utf8` cannot fail on them; ruma's parsers can still
//! refuse an identifier the core's grammar allows, which is an error here,
//! never a panic.

use std::collections::HashMap;
use std::sync::Arc;

use kyubi_core::egress::{HeldRoom, LinkOpens, link_opens};
use kyubi_core::ids::{MatrixUri, UriKind};
use matrix_sdk::Client;
use matrix_sdk::ruma::{
    OwnedEventId, OwnedRoomAliasId, OwnedRoomId, OwnedRoomOrAliasId, OwnedServerName, OwnedUserId,
};
use matrix_sdk::{Room, RoomState};
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::oneshot;

use super::rows::{Keys, RoomKey, RowKey};
use crate::log_events;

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
        /// Answered with what the link opens, or why it opens nothing.
        done: oneshot::Sender<LinkOutcome>,
    },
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
    AskChat,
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
    /// The homeserver did not create the direct chat.
    #[error("the chat could not be started")]
    ChatFailed,
}

impl LinkError {
    /// The reason as a written-out word, for the log outline.
    pub(super) fn reason(&self) -> &'static str {
        match self {
            Self::NotMatrix => "not_matrix",
            Self::Identifier => "identifier",
            Self::JoinFailed => "join_failed",
            Self::ChatFailed => "chat_failed",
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
/// by the number the event panel asks for them with.
#[derive(Default)]
pub(super) struct Links {
    events: HashMap<u64, (RoomKey, OwnedEventId)>,
    next: u64,
}

impl Links {
    /// The number of `event` in `room`, made on first sight.
    fn number(&mut self, room: RoomKey, event: OwnedEventId) -> u64 {
        if let Some((key, _)) = self
            .events
            .iter()
            .find(|(_, (r, e))| *r == room && *e == event)
        {
            return *key;
        }
        self.next += 1;
        self.events.insert(self.next, (room, event));
        self.next
    }

    /// The event number `key` names, if it was made here for `room`.
    pub(crate) fn event(&self, key: u64, room: RoomKey) -> Option<OwnedEventId> {
        self.events
            .get(&key)
            .filter(|(r, _)| *r == room)
            .map(|(_, e)| e.clone())
    }
}

/// Carries out a link command. `live` gives the room's live timeline, if
/// one is open, and the generation its rows' keys are made with.
pub(super) async fn command(
    client: &Client,
    keys: &Keys,
    links: &mut Links,
    live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    command: LinkCommand,
) {
    let LinkCommand::Open {
        href,
        confirmed,
        done,
    } = command;
    let answer = carry_out(client, keys, links, &live, &href, confirmed).await;
    match &answer {
        Ok(LinkTarget::Room { .. }) => {
            tracing::info!(name: log_events::ACCOUNT_LINK_OPENED, "link opened");
        }
        Ok(LinkTarget::AskJoin) => {
            tracing::info!(name: log_events::ACCOUNT_LINK_ASKED, ask = "join", "link asks");
        }
        Ok(LinkTarget::AskChat) => {
            tracing::info!(name: log_events::ACCOUNT_LINK_ASKED, ask = "chat", "link asks");
        }
        Err(e) => {
            tracing::info!(name: log_events::ACCOUNT_LINK_REFUSED, reason = e.reason(), "link refused");
        }
    }
    let _gone = done.send(answer);
}

/// The core's answer for `href`, over what the client holds now (LA-8 to
/// LA-10), with the link as the parser read it. Asks no server.
fn decide(
    client: &Client,
    keys: &Keys,
    href: &str,
    confirmed: bool,
) -> Result<(MatrixUri, LinkOpens), LinkError> {
    let uri = MatrixUri::parse_link(href).ok_or(LinkError::NotMatrix)?;
    let rooms = held(client, &uri)?;
    let answer = opens(&uri, &rooms, keys, confirmed);
    Ok((uri, answer))
}

/// Carries out the core's answer for `href`.
async fn carry_out(
    client: &Client,
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    href: &str,
    confirmed: bool,
) -> LinkOutcome {
    let (uri, answer) = decide(client, keys, href, confirmed)?;
    match answer {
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
        LinkOpens::AskChat => Ok(LinkTarget::AskChat),
        LinkOpens::Join => {
            let joined = join(client, &uri).await;
            tracing::info!(name: log_events::ACCOUNT_LINK_JOINED, ok = joined.is_ok());
            let room = keys.room(joined?.room_id());
            // A room joined just now has no live timeline yet: its event
            // opens in the event panel.
            let event = event_id(&uri)?.map(|id| LinkedEvent::NotLoaded(links.number(room, id)));
            Ok(LinkTarget::Room { room, event })
        }
        LinkOpens::Chat => {
            let started = start_chat(client, &uri).await;
            tracing::info!(name: log_events::ACCOUNT_LINK_CHAT_STARTED, ok = started.is_ok());
            Ok(LinkTarget::Room {
                room: keys.room(started?.room_id()),
                event: None,
            })
        }
    }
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

/// The rooms the client holds that the link's identifier names, in the
/// client's order.
fn held(client: &Client, uri: &MatrixUri) -> Result<Vec<Room>, LinkError> {
    let id = id_text(uri)?;
    Ok(match uri.kind() {
        UriKind::RoomId => {
            let id = OwnedRoomId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client.get_room(&id).into_iter().collect()
        }
        UriKind::RoomAlias => {
            let alias = OwnedRoomAliasId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client
                .rooms()
                .into_iter()
                .filter(|room| {
                    room.canonical_alias().as_ref() == Some(&alias)
                        || room.alt_aliases().contains(&alias)
                })
                .collect()
        }
        UriKind::User => {
            let user = OwnedUserId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client.get_dm_rooms(&user).collect()
        }
    })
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

/// Where `event` of `room` is: its row in the room's live timeline, or a
/// number for the event panel.
async fn locate(
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    event: OwnedEventId,
) -> LinkedEvent {
    if let Some((timeline, generation)) = live(room) {
        let row = timeline
            .items()
            .await
            .iter()
            .find(|i| {
                i.as_event()
                    .and_then(|e| e.event_id())
                    .is_some_and(|e| *e == *event)
            })
            .map(|i| keys.row(room, generation, &i.unique_id().0));
        if let Some(row) = row {
            return LinkedEvent::Row(row);
        }
    }
    LinkedEvent::NotLoaded(links.number(room, event))
}

/// Joins the room the link names, over its routing servers (inventory row
/// 29), on the account's own client.
async fn join(client: &Client, uri: &MatrixUri) -> Result<Room, LinkError> {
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
    client
        .join_room_by_id_or_alias(&id, &via)
        .await
        .map_err(|_failed| LinkError::JoinFailed)
}

/// Starts a direct chat with the user the link names (inventory row 47):
/// the SDK's direct room, encrypted, inviting them, on the account's own
/// client.
async fn start_chat(client: &Client, uri: &MatrixUri) -> Result<Room, LinkError> {
    let user = OwnedUserId::try_from(id_text(uri)?).map_err(|_refused| LinkError::Identifier)?;
    client
        .create_dm(&user)
        .await
        .map_err(|_failed| LinkError::ChatFailed)
}
