// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Matrix links opened in the app
//! ([ui-and-keyboard.md, Rich text](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
//!
//! A link in a message is a Matrix link exactly when the core's verified
//! parser, `kyubi_core::ids::MatrixUri::parse_link`, accepts it (ID-9,
//! ID-12, HS-3). The UI sends the link's target here, to the actor of the
//! panel's account, which reads what the link names with the same parser
//! and finds it among what the account's client already holds. Nothing is
//! fetched: a room alias is looked up among the joined rooms' aliases, never
//! resolved on the server.
//!
//! The identifier bytes the parser gives were proved to be UTF-8 (Q144), so
//! `std::str::from_utf8` cannot fail on them; ruma's parsers can still
//! refuse an identifier the core's grammar allows, which is an error here,
//! never a panic.
//!
//! Left (TODO.md, "Matrix links in the shell"): a link to a room the
//! account has not joined asks before joining, a link to a user with no
//! direct room asks before a new chat, and a link to an event selects the
//! event once its room is open.

use kyubi_core::ids::{MatrixUri, UriKind};
use matrix_sdk::Client;
use matrix_sdk::ruma::{OwnedRoomAliasId, OwnedRoomId, OwnedUserId};
use matrix_sdk::{Room, RoomState};
use tokio::sync::oneshot;

use super::rows::{Keys, RoomKey};
use crate::log_events;

/// A link command from the UI.
#[derive(Debug)]
pub enum LinkCommand {
    /// Find what a Matrix link names, for the UI to open it.
    Open {
        /// The link's target, as the message gave it.
        href: String,
        /// Answered with the room to open, or why there is none.
        done: oneshot::Sender<LinkOutcome>,
    },
}

/// What a Matrix link opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A room the account has joined: the room itself, the room of an
    /// event, or the direct room with a user.
    Room(RoomKey),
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
    /// The link names a room the account has not joined.
    #[error("this account has not joined the room the link names")]
    NotJoined,
    /// The link names a user the account has no direct room with.
    #[error("this account has no direct chat with the user the link names")]
    NoChat,
}

impl LinkError {
    /// The reason as a written-out word, for the log outline.
    fn reason(&self) -> &'static str {
        match self {
            Self::NotMatrix => "not_matrix",
            Self::Identifier => "identifier",
            Self::NotJoined => "not_joined",
            Self::NoChat => "no_chat",
        }
    }
}

/// What a link command answers.
pub type LinkOutcome = Result<LinkTarget, LinkError>;

/// A channel for a link's answer.
pub fn link_reply() -> (oneshot::Sender<LinkOutcome>, oneshot::Receiver<LinkOutcome>) {
    oneshot::channel()
}

/// Carries out a link command.
pub(super) fn command(client: &Client, keys: &Keys, command: LinkCommand) {
    match command {
        LinkCommand::Open { href, done } => {
            let answer = resolve(client, keys, &href);
            match &answer {
                Ok(_) => tracing::info!(name: log_events::ACCOUNT_LINK_OPENED, "link opened"),
                Err(e) => {
                    tracing::info!(name: log_events::ACCOUNT_LINK_REFUSED, reason = e.reason(), "link refused");
                }
            }
            let _gone = done.send(answer);
        }
    }
}

/// What `href` names among what the client holds.
fn resolve(client: &Client, keys: &Keys, href: &str) -> Result<LinkTarget, LinkError> {
    let uri = MatrixUri::parse_link(href).ok_or(LinkError::NotMatrix)?;
    let id = std::str::from_utf8(uri.id()).map_err(|_not_utf8| LinkError::Identifier)?;
    let room = match uri.kind() {
        UriKind::RoomId => {
            let id = OwnedRoomId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client.get_room(&id).ok_or(LinkError::NotJoined)?
        }
        UriKind::RoomAlias => {
            let alias = OwnedRoomAliasId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client
                .joined_rooms()
                .into_iter()
                .find(|room| {
                    room.canonical_alias().as_ref() == Some(&alias)
                        || room.alt_aliases().contains(&alias)
                })
                .ok_or(LinkError::NotJoined)?
        }
        UriKind::User => {
            let user = OwnedUserId::try_from(id).map_err(|_refused| LinkError::Identifier)?;
            client
                .get_dm_rooms(&user)
                .find(|room| room.state() == RoomState::Joined)
                .ok_or(LinkError::NoChat)?
        }
    };
    joined(keys, &room)
}

/// The room's key, when the account has joined it.
fn joined(keys: &Keys, room: &Room) -> Result<LinkTarget, LinkError> {
    if room.state() == RoomState::Joined {
        Ok(LinkTarget::Room(keys.room(room.room_id())))
    } else {
        Err(LinkError::NotJoined)
    }
}
