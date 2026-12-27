// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asking to join a room, through one account
//! ([D740](../../../../docs/architecture.md#decision-records); inventory
//! rows 62 and 63).
//!
//! The window first looks at the room ([`KnockCommand::Look`]): the
//! account's homeserver gives the room's summary, with its name and its
//! join rule, and the core's `way_in` says whether the account asks, joins
//! or has nothing to do. Nothing is sent to the room by that. Then it asks
//! ([`KnockCommand::Ask`]): the core's `knock_step` answers with a permit
//! that names the room and the reason, and `send` is the one place that
//! sends a request to join, under it.
//!
//! What is asked about is a link, a room a space's browser lists or a room
//! the account knows ([`Place`]); each gives the servers the request may be
//! routed over.
//!
//! No room, user or reason is logged.

use std::time::Duration;

use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::knocking::{KnockPermit, KnockStep, Refusal, WayIn, knock_step, way_in};
use kyubi_core::room_list::Membership;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::alias::get_alias;
use matrix_sdk::ruma::api::client::room::get_summary;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::room::JoinRuleSummary;
use matrix_sdk::ruma::{OwnedRoomAliasId, OwnedRoomId, OwnedRoomOrAliasId, OwnedServerName};
use matrix_sdk::{Client, HttpError, Room};
use tokio::sync::oneshot;

use super::links;
use super::membership::{ASK_WAITS, MembershipError, within};
use super::read_only::HeldBack;
use super::rows::{Keys, RoomKey};
use crate::fault;
use crate::log_events;

/// A room to ask about, as the window knows it.
#[derive(Clone, PartialEq, Eq)]
pub enum Place {
    /// One the account knows.
    Room(RoomKey),
    /// One a Matrix link names, with the servers the link gives.
    Link(String),
    /// One a space's browser lists, over the servers of its
    /// `m.space.child` event.
    Child {
        /// The browser.
        browser: u64,
        /// The room.
        room: RoomKey,
    },
    /// The one a preview shows, by the preview's number, over the
    /// servers the preview was asked for with.
    Preview(u64),
}

impl std::fmt::Debug for Place {
    /// Without the link, which names a room.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Room(_) => "Room",
            Self::Link(_) => "Link",
            Self::Child { .. } => "Child",
            Self::Preview(_) => "Preview",
        })
    }
}

/// A command about asking to join.
pub enum KnockCommand {
    /// Read what the homeserver says of the room and how the account gets
    /// in. Sends nothing to the room.
    Look {
        /// The room.
        place: Place,
        /// Whether a join was refused as forbidden just now.
        join_refused: bool,
        /// Answered with what was read.
        done: oneshot::Sender<LookOutcome>,
    },
    /// Ask to join the room.
    Ask {
        /// The room.
        place: Place,
        /// The room the user was asked about, as the look gave it. A
        /// request goes to no other: an alias can change hands meanwhile.
        named: Option<RoomKey>,
        /// The reason, as it was typed.
        reason: String,
        /// Whether the user agreed to ask in this room with this reason.
        confirmed: bool,
        /// Answered with the room asked, or why nothing was asked.
        done: oneshot::Sender<KnockOutcome>,
    },
}

impl std::fmt::Debug for KnockCommand {
    /// Without the reason.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Look { place, .. } => f.debug_tuple("Look").field(place).finish(),
            Self::Ask { place, .. } => f.debug_tuple("Ask").field(place).finish(),
        }
    }
}

/// What the homeserver says of a room the account may ask to join.
#[derive(Clone, PartialEq, Eq)]
pub struct Looked {
    /// The room, where its ID is known.
    pub room: Option<RoomKey>,
    /// Its name, if it says one. Text other people wrote.
    pub name: Option<String>,
    /// How the account gets in.
    pub way: WayIn,
}

impl std::fmt::Debug for Looked {
    /// Without the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Looked")
            .field("way", &way_name(self.way))
            .finish_non_exhaustive()
    }
}

/// The core's answer as a written-out word, for the log outline and
/// snapshots.
#[must_use]
pub const fn way_name(way: WayIn) -> &'static str {
    match way {
        WayIn::Open => "open",
        WayIn::Invitation => "invitation",
        WayIn::Waiting => "waiting",
        WayIn::Barred => "barred",
        WayIn::Ask => "ask",
        WayIn::Join => "join",
        WayIn::Closed => "closed",
    }
}

/// Why nothing was asked, or why that is not known. The messages name no
/// identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KnockError {
    /// The account has joined the room.
    #[error("this account is already in the room")]
    AlreadyIn,
    /// The account is invited to the room.
    #[error("this account is already invited to the room")]
    Invited,
    /// The account has asked already.
    #[error("this account has already asked to join the room")]
    AlreadyAsked,
    /// The account is banned from the room.
    #[error("this account is banned from the room")]
    Banned,
    /// The reason is too long.
    #[error("the reason is longer than 500 characters")]
    ReasonTooLong,
    /// The user has not agreed yet.
    #[error("the question is not answered yet")]
    Unconfirmed,
    /// The link names no room, or the account does not know the room.
    #[error("no such room was found")]
    UnknownRoom,
    /// The address leads to another room than the one asked about.
    #[error("the address leads to another room now; ask again")]
    OtherRoom,
    /// The homeserver does not allow it: the room takes no requests.
    #[error("the room does not take requests to join from this account")]
    NotAllowed,
    /// The homeserver wants a pause first.
    #[error("the homeserver wants a pause before another try")]
    TooManyTries,
    /// The homeserver refused for another reason.
    #[error("the homeserver could not do it")]
    Refused,
    /// No usable answer came back: the homeserver may have done it.
    #[error("no answer came back, and the homeserver may have done it")]
    Unclear,
    /// The account is read-only (D350); nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] HeldBack),
}

impl KnockError {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AlreadyIn => "already_in",
            Self::Invited => "invited",
            Self::AlreadyAsked => "already_asked",
            Self::Banned => "banned",
            Self::ReasonTooLong => "reason_too_long",
            Self::Unconfirmed => "unconfirmed",
            Self::UnknownRoom => "unknown_room",
            Self::OtherRoom => "other_room",
            Self::NotAllowed => "not_allowed",
            Self::TooManyTries => "too_many_tries",
            Self::Refused => "refused",
            Self::Unclear => "unclear",
            Self::HeldBack(why) => why.name(),
        }
    }

    const fn refused(refusal: Refusal) -> Self {
        match refusal {
            Refusal::AlreadyIn => Self::AlreadyIn,
            Refusal::Invited => Self::Invited,
            Refusal::AlreadyAsked => Self::AlreadyAsked,
            Refusal::Banned => Self::Banned,
            Refusal::ReasonTooLong => Self::ReasonTooLong,
        }
    }

    const fn sent(error: MembershipError) -> Self {
        match error {
            MembershipError::NotAllowed => Self::NotAllowed,
            MembershipError::TooManyTries => Self::TooManyTries,
            MembershipError::Unclear => Self::Unclear,
            MembershipError::UnknownRoom => Self::UnknownRoom,
            MembershipError::NotInvited
            | MembershipError::NotJoined
            | MembershipError::NotKnocked
            // Only one of a list is cancelled, and asking is none.
            | MembershipError::Stopped
            | MembershipError::Refused => Self::Refused,
        }
    }
}

/// What a look answers.
pub type LookOutcome = Result<Looked, KnockError>;

/// What an ask answers: the room asked.
pub type KnockOutcome = Result<RoomKey, KnockError>;

/// A channel for a look's answer.
pub fn look_reply() -> (oneshot::Sender<LookOutcome>, oneshot::Receiver<LookOutcome>) {
    oneshot::channel()
}

/// A channel for an ask's answer.
pub fn knock_reply() -> (
    oneshot::Sender<KnockOutcome>,
    oneshot::Receiver<KnockOutcome>,
) {
    oneshot::channel()
}

/// A room as the homeserver is asked about it.
#[derive(Clone)]
pub(super) struct Target {
    /// Its ID or an alias.
    pub(super) id: OwnedRoomOrAliasId,
    /// The servers a request may be routed over.
    pub(super) via: Vec<OwnedServerName>,
}

/// The room a Matrix link names; `None` for a link that names none.
fn linked(href: &str) -> Option<Target> {
    let uri = MatrixUri::parse_link(href)?;
    if matches!(uri.kind(), UriKind::User) {
        return None;
    }
    let (id, via) = links::address(&uri).ok()?;
    Some(Target { id, via })
}

/// The target of `place`. `held` gives a room that a space's browser or a
/// preview holds. A room
/// the account knows is reached over the servers of its members, as far as
/// the store has them.
pub(super) async fn target(
    client: &Client,
    keys: &Keys,
    place: &Place,
    held: impl FnOnce(&Place) -> Option<Target>,
) -> Option<Target> {
    match place {
        Place::Link(href) => linked(href),
        Place::Child { .. } | Place::Preview(_) => held(place),
        Place::Room(room) => {
            let id = keys.room_id(*room)?;
            let via = match client.get_room(&id) {
                Some(room) => room.route().await.unwrap_or_default(),
                None => Vec::new(),
            };
            Some(Target { id: id.into(), via })
        }
    }
}

/// How long the homeserver has to answer a question about a room, which it
/// may have to ask another server.
const LOOK_WAITS: Duration = Duration::from_secs(30);

fn look_config() -> RequestConfig {
    RequestConfig::new().disable_retry().timeout(LOOK_WAITS)
}

/// The core's name for a summary's join rule. A homeserver that leaves the
/// rule out reads as `Public`, the specification's default for it.
const fn rule(rule: &JoinRuleSummary) -> kyubi_core::membership::JoinRule {
    use kyubi_core::membership::JoinRule;
    match rule {
        JoinRuleSummary::Public => JoinRule::Public,
        JoinRuleSummary::Knock => JoinRule::Knock,
        JoinRuleSummary::Restricted(_) => JoinRule::Restricted,
        JoinRuleSummary::KnockRestricted(_) => JoinRule::KnockRestricted,
        JoinRuleSummary::Invite => JoinRule::Invite,
        JoinRuleSummary::Private => JoinRule::Private,
        _ => JoinRule::Other,
    }
}

/// The membership a summary gives. A homeserver says `leave` for a room the
/// account was never in too.
fn stated(state: Option<&MembershipState>) -> Option<Membership> {
    match state? {
        MembershipState::Join => Some(Membership::Joined),
        MembershipState::Invite => Some(Membership::Invited),
        MembershipState::Knock => Some(Membership::Knocked),
        MembershipState::Ban => Some(Membership::Banned),
        MembershipState::Leave => Some(Membership::Left),
        _ => None,
    }
}

/// The account's membership of `room` as its client holds it.
fn held(client: &Client, room: &OwnedRoomId) -> Option<Membership> {
    client
        .get_room(room)
        .map(|room| super::actor::membership(room.state()))
}

/// The room's summary, by one request to the account's own homeserver
/// (inventory row 62). `None` where it gives none: an older server, a room
/// it cannot find or one it keeps to itself.
async fn summary(client: &Client, target: &Target) -> Result<get_summary::v1::Response, HttpError> {
    let request = get_summary::v1::Request::new(target.id.clone(), target.via.clone());
    client
        .send(request)
        .with_request_config(look_config())
        .await
}

/// The account's membership of `room` as its homeserver has it now, for a
/// request to join that waits. `None` where the homeserver does not say.
pub(super) async fn now_in(client: &Client, room: &Room) -> Option<Membership> {
    let target = Target {
        id: room.room_id().to_owned().into(),
        via: room.route().await.unwrap_or_default(),
    };
    stated(summary(client, &target).await.ok()?.membership.as_ref())
}

/// What the homeserver says of `target`, and how the account gets in.
/// Where it says nothing the rule is unknown, and the core answers for
/// that.
async fn look(client: &Client, keys: &Keys, target: &Target, join_refused: bool) -> Looked {
    let read = summary(client, target)
        .await
        .inspect_err(|error| fault::failed("room_summary", error));
    let Ok(read) = read else {
        let id = OwnedRoomId::try_from(target.id.clone()).ok();
        let membership = id.as_ref().and_then(|id| held(client, id));
        return Looked {
            room: id.map(|id| keys.room(&id)),
            name: None,
            way: way_in(None, membership, join_refused),
        };
    };
    let id = read.summary.room_id;
    let membership = held(client, &id).or_else(|| stated(read.membership.as_ref()));
    Looked {
        room: Some(keys.room(&id)),
        name: read.summary.name,
        way: way_in(
            Some(rule(&read.summary.join_rule)),
            membership,
            join_refused,
        ),
    }
}

/// The room ID of `target`: an alias is looked up at the account's own
/// homeserver.
async fn room_id(client: &Client, target: &mut Target) -> Result<OwnedRoomId, KnockError> {
    let alias = match OwnedRoomId::try_from(target.id.clone()) {
        Ok(id) => return Ok(id),
        Err(alias) => alias,
    };
    let alias: OwnedRoomAliasId = alias;
    let answer = client
        .send(get_alias::v3::Request::new(alias))
        .with_request_config(look_config())
        .await
        .map_err(|_unknown| KnockError::UnknownRoom)?;
    for server in answer.servers.into_iter().take(MOST_SERVERS) {
        if !target.via.contains(&server) {
            target.via.push(server);
        }
    }
    Ok(answer.room_id)
}

/// How many of the servers an alias's own server names are passed on: they
/// go into the request's URL.
const MOST_SERVERS: usize = 5;

/// Sends the request `permit` stands for (inventory row 63): the one place
/// that asks to join. After a 429 or a server error matrix-sdk 0.20.1 sends
/// it again by itself, until [`ASK_WAITS`] is over; its `knock` takes no
/// request configuration, and only that call notes the room in the store.
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned site: under the core's permit (D740)"
)]
async fn send(
    client: &Client,
    keys: &Keys,
    permit: KnockPermit,
    via: Vec<OwnedServerName>,
) -> Result<RoomKey, KnockError> {
    let key = RoomKey(permit.room());
    let id = keys.room_id(key).ok_or(KnockError::UnknownRoom)?;
    let reason = permit.reason().map(ToOwned::to_owned);
    within(ASK_WAITS, async {
        client
            .knock(id.into(), reason, via)
            .await
            .map_err(|e| MembershipError::logged("knock", &e))
    })
    .await
    .map(|_room| key)
    .map_err(KnockError::sent)
}

/// Asks to join `target`, as the core answers.
async fn ask(
    client: &Client,
    keys: &Keys,
    mut target: Target,
    named: Option<RoomKey>,
    reason: &str,
    confirmed: bool,
) -> KnockOutcome {
    let id = room_id(client, &mut target).await?;
    if named.is_some_and(|named| named != keys.room(&id)) {
        return Err(KnockError::OtherRoom);
    }
    let membership = held(client, &id);
    match knock_step(keys.room(&id).0, membership, reason, confirmed) {
        KnockStep::Refuse(refusal) => Err(KnockError::refused(refusal)),
        KnockStep::Confirm => Err(KnockError::Unconfirmed),
        KnockStep::Send(permit) => send(client, keys, permit, target.via).await,
    }
}

/// Carries out `command` for the room it found, `None` where it names none,
/// and answers it. `asked` is told of a request that went out.
pub(super) async fn run(
    client: &Client,
    keys: &Keys,
    target: Option<Target>,
    command: KnockCommand,
    asked: impl FnOnce(RoomKey),
) {
    match command {
        KnockCommand::Look {
            join_refused, done, ..
        } => {
            let outcome = match &target {
                Some(target) => Ok(look(client, keys, target, join_refused).await),
                None => Err(KnockError::UnknownRoom),
            };
            log_events::ended!(
                outcome.is_ok(), debug | warn,
                name: log_events::ACCOUNT_WAY_IN_READ,
                outcome = match &outcome {
                    Ok(looked) => way_name(looked.way),
                    Err(error) => error.name(),
                }
            );
            let _gone = done.send(outcome);
        }
        KnockCommand::Ask {
            named,
            reason,
            confirmed,
            done,
            ..
        } => {
            let outcome = match target {
                Some(target) => ask(client, keys, target, named, &reason, confirmed).await,
                None => Err(KnockError::UnknownRoom),
            };
            log_events::ended!(
                outcome.is_ok(), info | warn,
                name: log_events::ACCOUNT_KNOCKED,
                outcome = match &outcome {
                    Ok(_) => "asked",
                    Err(error) => error.name(),
                }
            );
            if let Ok(room) = &outcome {
                asked(*room);
            }
            let _gone = done.send(outcome);
        }
    }
}

#[cfg(test)]
#[path = "knocking_tests.rs"]
mod tests;
