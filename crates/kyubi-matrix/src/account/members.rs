// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's member list in the account actor, for the members view
//! ([ui-and-keyboard.md, Views](../../../docs/ui-and-keyboard.md#views)).
//!
//! The UI sends `Command::Members` and gets the joined members back once.
//! It names a member by an interned [`UserKey`], never by a user ID: the
//! user IDs stay in the actor's interner, and a report of a member
//! (`reporting::Subject::Member`) is resolved there.
//!
//! This file is SDK glue and conversion (D18). The list is
//! `Room::members(RoomMemberships::JOIN)`, which asks the account's own
//! homeserver for the room's members (`GET /rooms/{roomId}/members`, egress
//! row 1) when the store does not hold them all, as with lazy-loaded
//! members under sliding sync, and reads the store otherwise. The order is
//! the SDK's; how the view sorts or filters members is not decided
//! (TODO.md).

use matrix_sdk::Client;
use matrix_sdk::RoomMemberships;
use tokio::sync::oneshot;

use super::rows::{Keys, RoomKey, UserKey};
use crate::log_events;

/// One joined member of a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The member, as the actor interns users.
    pub user: UserKey,
    /// The member's display name in the room, when they set one. A member
    /// without one is shown without a name: the user ID never leaves the
    /// actor.
    pub display_name: Option<String>,
    /// Whether the member is this account.
    pub own: bool,
}

/// Why the member list could not be read. The messages name no identifier.
#[derive(Debug, thiserror::Error)]
pub enum MembersError {
    /// The room is not known to the account.
    #[error("the account knows no such room")]
    UnknownRoom,
    /// The homeserver did not give the members.
    #[error("the member list could not be read")]
    Request(#[source] Box<matrix_sdk::Error>),
}

impl MembersError {
    fn name(&self) -> &'static str {
        match self {
            Self::UnknownRoom => "unknown_room",
            Self::Request(_) => "request",
        }
    }
}

/// What `Command::Members` is answered with.
pub type MembersOutcome = Result<Vec<Member>, MembersError>;

/// The channel `Command::Members` is answered on, so a caller needs no
/// tokio of its own to make one.
pub fn members_reply() -> (
    oneshot::Sender<MembersOutcome>,
    oneshot::Receiver<MembersOutcome>,
) {
    oneshot::channel()
}

/// The joined members of `room`, in the SDK's order.
pub async fn list(client: &Client, keys: &Keys, room: RoomKey) -> MembersOutcome {
    let result = read(client, keys, room).await;
    match &result {
        Ok(members) => {
            tracing::info!(name: log_events::ACCOUNT_MEMBERS_LISTED, members = members.len());
        }
        Err(e) => tracing::warn!(name: log_events::ACCOUNT_MEMBERS_FAILED, reason = e.name()),
    }
    result
}

async fn read(client: &Client, keys: &Keys, room: RoomKey) -> MembersOutcome {
    let sdk_room = keys
        .room_id(room)
        .and_then(|id| client.get_room(&id))
        .ok_or(MembersError::UnknownRoom)?;
    let own = client.user_id().map(ToOwned::to_owned);
    let members = sdk_room
        .members(RoomMemberships::JOIN)
        .await
        .map_err(|e| MembersError::Request(Box::new(e)))?;
    Ok(members
        .iter()
        .map(|m| Member {
            user: keys.user(m.user_id()),
            display_name: m.display_name().map(ToOwned::to_owned),
            own: own.as_deref() == Some(m.user_id()),
        })
        .collect())
}
