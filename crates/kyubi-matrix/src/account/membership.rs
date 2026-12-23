// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accepting and declining an invitation, leaving a room and withdrawing a
//! request to join, through one account
//! ([D280, D281](../../../../docs/architecture.md#decision-records);
//! inventory rows 50 and 51).
//!
//! Every ask goes through the core's `kyubi_core::membership::step` with
//! the membership the client holds at that moment, so an ask from a button
//! drawn before a sync came in is refused (JL-1 to JL-6). What the leave
//! question warns of is the core's too (JL-7).
//!
//! A room is left with `leave` alone, which takes the core's permit. The
//! SDK's `Room::leave` also leaves every earlier version of the room the
//! account is in, by the `predecessor` the room's creator wrote (B220), so
//! it is called only for a room whose create event the client holds and
//! that names none. For any other room this module sends the one `/leave`
//! request itself.

use std::time::Duration;

use kyubi_core::membership::{
    Ask, JoinRule as Rule, LeaveNotice, LeavePermit, LeaveWay, Others, Refusal, Step, leave_notice,
    step,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::room::{RoomMember, RoomMemberRole};
use matrix_sdk::ruma::RoomId;
use matrix_sdk::ruma::api::client::membership::leave_room;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::UserPowerLevel;
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::{Client, ROOM_VERSION_RULES_FALLBACK, Room, RoomMemberships, RoomState};
use tokio::sync::oneshot;

use super::moderation::{Failure, Sent, Stop, Tries, once};
use super::rows::{Keys, Person, RoomKey};
use crate::log_events;

/// An ask about the account's membership of a room.
#[derive(Debug)]
pub struct ChangeMembership {
    /// The room.
    pub room: RoomKey,
    /// What is asked.
    pub ask: MembershipAsk,
    /// Whether the user agreed to the leave question.
    pub confirmed: bool,
    /// Pauses and cancels it, where it is one of a list: a leave the user
    /// agreed to takes the account's turn then (D681).
    pub stop: Option<Stop>,
    /// Answered with what came of it.
    pub done: oneshot::Sender<MembershipOutcome>,
}

/// What the user asks, the core's [`Ask`] by the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MembershipAsk {
    /// Accept the invitation.
    Accept,
    /// Decline the invitation.
    Decline,
    /// Leave the joined room.
    Leave,
    /// Withdraw the request to join.
    Withdraw,
}

impl MembershipAsk {
    /// The ask as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Decline => "decline",
            Self::Leave => "leave",
            Self::Withdraw => "withdraw",
        }
    }

    const fn core(self) -> Ask {
        match self {
            Self::Accept => Ask::Accept,
            Self::Decline => Ask::Decline,
            Self::Leave => Ask::Leave,
            Self::Withdraw => Ask::Withdraw,
        }
    }
}

/// What came of an ask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MembershipChange {
    /// The account has joined the room.
    Joined {
        /// Whether it is a space, which has no timeline to show.
        space: bool,
    },
    /// The account is no longer in the room, invited to it or asking to
    /// join it.
    Left,
    /// Nothing was sent: the user is asked first.
    Asks {
        /// What the question warns of.
        notice: LeaveNotice,
        /// Whether the room's members could be read. Where they could not,
        /// the notice is silent about who is left in the room.
        members_known: bool,
    },
}

impl MembershipChange {
    const fn name(self) -> &'static str {
        match self {
            Self::Joined { .. } => "joined",
            Self::Left => "left",
            Self::Asks { .. } => "asks",
        }
    }
}

impl std::fmt::Debug for MembershipChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Why an ask changed nothing, or why that is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MembershipError {
    /// The account does not have the room.
    #[error("the account does not have this room")]
    UnknownRoom,
    /// The account is not invited to the room.
    #[error("the account is no longer invited to this room")]
    NotInvited,
    /// The account has not joined the room.
    #[error("the account is not in this room")]
    NotJoined,
    /// The account has not asked to join the room.
    #[error("the account is not asking to join this room")]
    NotKnocked,
    /// The homeserver does not allow it.
    #[error("the homeserver does not allow it")]
    NotAllowed,
    /// The homeserver wants a pause first.
    #[error("the homeserver wants a pause before another try")]
    TooManyTries,
    /// The homeserver refused for another reason, such as a room whose
    /// servers cannot be reached.
    #[error("the homeserver could not do it")]
    Refused,
    /// No usable answer came back: the homeserver may have done it.
    #[error("no answer came back, and the homeserver may have done it")]
    Unclear,
    /// The user cancelled before it was sent.
    #[error("cancelled before this one")]
    Stopped,
}

impl MembershipError {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UnknownRoom => "unknown_room",
            Self::NotInvited => "not_invited",
            Self::NotJoined => "not_joined",
            Self::NotKnocked => "not_knocked",
            Self::NotAllowed => "not_allowed",
            Self::TooManyTries => "too_many_tries",
            Self::Refused => "refused",
            Self::Unclear => "unclear",
            Self::Stopped => "stopped",
        }
    }

    const fn refused(refusal: Refusal) -> Self {
        match refusal {
            Refusal::UnknownRoom => Self::UnknownRoom,
            Refusal::NotInvited => Self::NotInvited,
            Refusal::NotJoined => Self::NotJoined,
            Refusal::NotKnocked => Self::NotKnocked,
        }
    }

    fn of(error: &matrix_sdk::Error) -> Self {
        Self::from_code(
            error.client_api_error_kind(),
            error
                .as_client_api_error()
                .is_some_and(|e| e.status_code.is_server_error()),
        )
    }

    /// Converts the server's error code, `None` where no answer of the
    /// specification's form came back. `broken` says that the server
    /// answered with its own fault (a 5xx status), which does not say
    /// whether it did what was asked, as no answer does not.
    const fn from_code(kind: Option<&ErrorKind>, broken: bool) -> Self {
        match kind {
            _ if broken => Self::Unclear,
            None => Self::Unclear,
            Some(ErrorKind::Forbidden) => Self::NotAllowed,
            Some(ErrorKind::LimitExceeded(_)) => Self::TooManyTries,
            Some(_) => Self::Refused,
        }
    }
}

/// What an ask answers.
pub type MembershipOutcome = Result<MembershipChange, MembershipError>;

/// A channel for an ask's answer.
pub fn membership_reply() -> (
    oneshot::Sender<MembershipOutcome>,
    oneshot::Receiver<MembershipOutcome>,
) {
    oneshot::channel()
}

/// An invitation as the account's store holds it.
/// Text another person wrote: it is in no log, and a snapshot redacts it.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitation {
    /// Who sent it.
    pub inviter: Person,
    /// The reason they gave, if they gave one.
    pub reason: Option<String>,
    /// Whether the room is a space.
    pub space: bool,
    /// Whether the inviter marked the room as a direct chat.
    pub direct: bool,
    /// How many members the homeserver says have joined; `None` where it
    /// said none.
    pub members: Option<u64>,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invitation")
            .field("direct", &self.direct)
            .finish_non_exhaustive()
    }
}

/// The client's room of `key`.
fn room_of(client: &Client, keys: &Keys, key: RoomKey) -> Option<Room> {
    keys.room_id(key).and_then(|id| client.get_room(&id))
}

/// Reads the invitation to `room`, from the store alone. `None` where the
/// account is not invited to the room, or its invitation cannot be read.
pub async fn invitation(client: &Client, keys: &Keys, room: RoomKey) -> Option<Invitation> {
    let sdk_room = room_of(client, keys, room)?;
    let details = sdk_room.invite_details().await.ok()?;
    let inviter = details.inviter.as_ref();
    Some(Invitation {
        inviter: Person::new(
            keys,
            &details.inviter_id,
            inviter
                .and_then(|member| member.display_name())
                .map(ToOwned::to_owned),
            inviter.and_then(|member| member.avatar_url()),
        ),
        reason: details
            .invitee
            .event()
            .reason()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(ToOwned::to_owned),
        space: sdk_room.is_space(),
        direct: sdk_room.is_direct().await.unwrap_or(false),
        members: Some(sdk_room.joined_members_count()).filter(|count| *count != 0),
    })
}

/// Joins `room`, by its ID, which is how an invitation is accepted: the SDK
/// then takes the history the inviter shared and marks a direct chat
/// (matrix-sdk 0.20.1, `Client::join_room_by_id`; inventory row 50).
pub(super) async fn join(client: &Client, room: &RoomId) -> matrix_sdk::Result<Room> {
    client.join_room_by_id(room).await
}

/// Whether the SDK's leave could follow a predecessor out of `room`: its
/// create event names one, or the client holds no create event, so that
/// one could still arrive.
fn may_name_predecessor(room: &Room) -> bool {
    room.create_content()
        .is_none_or(|create| create.predecessor.is_some())
}

/// The core's answer to `ask` about `key`, from what the client holds now.
fn answer(sdk_room: Option<&Room>, key: RoomKey, ask: MembershipAsk, confirmed: bool) -> Step {
    step(
        key.0,
        ask.core(),
        sdk_room.map(|room| super::actor::membership(room.state())),
        confirmed,
        sdk_room.is_none_or(may_name_predecessor),
    )
}

/// Leaves the room `permit` names and no other (inventory row 51): the one
/// place a room is left. A server that says the account may not leave says
/// that it is not in the room, which counts as left, as in the SDK.
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned site: the core's permit says the room names no predecessor (D281)"
)]
async fn leave(client: &Client, keys: &Keys, permit: LeavePermit) -> Result<(), MembershipError> {
    let sdk_room =
        room_of(client, keys, RoomKey(permit.room())).ok_or(MembershipError::UnknownRoom)?;
    match permit.way() {
        LeaveWay::WithTheSdk => sdk_room.leave().await.map_err(|e| MembershipError::of(&e)),
        LeaveWay::ThisRoomOnly => {
            let request = leave_room::v3::Request::new(sdk_room.room_id().to_owned());
            let sent = client
                .send(request)
                .with_request_config(RequestConfig::short_retry())
                .await;
            match sent {
                Ok(_left) => Ok(()),
                Err(e) => match MembershipError::of(&e.into()) {
                    MembershipError::NotAllowed => Ok(()),
                    other => Err(other),
                },
            }
        }
    }
}

/// Leaves `key` as one of a list, in the account's turn: the one `/leave`
/// request alone, whatever way the permit names, so that a pause the
/// homeserver wants is seen and counted down (D681). After a pause it is
/// judged again.
async fn leave_in_turn(
    client: &Client,
    keys: &Keys,
    key: RoomKey,
    stop: &Stop,
) -> Result<(), MembershipError> {
    let mut tries = Tries::new(stop, vec![0]);
    loop {
        let sdk_room = room_of(client, keys, key);
        let permit = match answer(sdk_room.as_ref(), key, MembershipAsk::Leave, true) {
            Step::Leave(permit) => permit,
            Step::Refuse(refusal) => return Err(MembershipError::refused(refusal)),
            // No answers to a confirmed leave (JL-1, JL-3).
            Step::Confirm | Step::Join => return Err(MembershipError::Refused),
        };
        let id = keys
            .room_id(RoomKey(permit.room()))
            .ok_or(MembershipError::UnknownRoom)?;
        let request = client
            .send(leave_room::v3::Request::new(id))
            .with_request_config(once());
        let sent = tries
            .act(async move { request.await.map(|_left| ()).map_err(Into::into) })
            .await;
        return match sent {
            // Not allowed: it is not in the room, as in `leave`.
            Ok(Sent::Got(())) | Err(Failure::NotAllowed) => Ok(()),
            Ok(Sent::Paused) => continue,
            Err(Failure::Stopped) => Err(MembershipError::Stopped),
            Err(Failure::TooManyTries) => Err(MembershipError::TooManyTries),
            Err(Failure::Unclear) => Err(MembershipError::Unclear),
            Err(_) => Err(MembershipError::Refused),
        };
    }
}

/// Leaves `room` after the user agreed to a question that listed it, as one
/// of a space's rooms or the space itself. A room the account is no longer
/// in needs no leaving.
pub(super) async fn leave_listed(
    client: &Client,
    keys: &Keys,
    room: RoomKey,
) -> Result<(), MembershipError> {
    let sdk_room = room_of(client, keys, room);
    match answer(sdk_room.as_ref(), room, MembershipAsk::Leave, true) {
        Step::Leave(permit) => within(ASK_WAITS, leave(client, keys, permit)).await,
        // `Confirm` and `Join` are no answers to a confirmed leave (JL-1,
        // JL-3).
        Step::Refuse(_) | Step::Confirm | Step::Join => Ok(()),
    }
}

/// The core's name for a room's join rule.
const fn rule(rule: Option<&JoinRule>) -> Rule {
    match rule {
        Some(JoinRule::Public) => Rule::Public,
        Some(JoinRule::Knock) => Rule::Knock,
        Some(JoinRule::Restricted(_)) => Rule::Restricted,
        Some(JoinRule::KnockRestricted(_)) => Rule::KnockRestricted,
        Some(JoinRule::Invite) => Rule::Invite,
        Some(JoinRule::Private) => Rule::Private,
        // A rule ruma does not know, or none held.
        _ => Rule::Other,
    }
}

/// The power level from which a member of a room whose version gives its
/// creators unlimited power counts as an owner, as matrix-sdk-ui 0.20.1
/// judges the last owner of a space's rooms (`spaces/leave.rs`).
const OWNER_BESIDE_CREATORS: i64 = 150;

/// Whether a member owns the room: a creator, or an administrator. Where
/// creators have unlimited power (`privileged`), an administrator is one
/// from [`OWNER_BESIDE_CREATORS`] up. The question of a space judges its
/// rooms the same way, so the two never disagree about a room.
fn owns(member: &RoomMember, privileged: bool) -> bool {
    match member.suggested_role_for_power_level() {
        RoomMemberRole::Creator => true,
        RoomMemberRole::Administrator => {
            !privileged
                || match member.power_level() {
                    UserPowerLevel::Int(level) => i64::from(level) >= OWNER_BESIDE_CREATORS,
                    _ => true,
                }
        }
        RoomMemberRole::Moderator | RoomMemberRole::User => false,
    }
}

/// Counts the room's other joined members and its owners; `None` where
/// the members could not be read. Asks the account's own homeserver for
/// the list when the store does not hold it all.
async fn others(room: &Room) -> Option<Others> {
    let members = room.members(RoomMemberships::JOIN).await.ok()?;
    let own = room.own_user_id();
    let privileged = room.create_content().is_some_and(|create| {
        create
            .room_version
            .rules()
            .unwrap_or(ROOM_VERSION_RULES_FALLBACK)
            .authorization
            .explicitly_privilege_room_creators
    });
    let mut counted = Others {
        joined: 0,
        managers: 0,
        own_manages: false,
    };
    for member in &members {
        if *member.membership() != MembershipState::Join {
            continue;
        }
        if member.user_id() == own {
            counted.own_manages = owns(member, privileged);
        } else {
            counted.joined = counted.joined.saturating_add(1);
            if owns(member, privileged) {
                counted.managers = counted.managers.saturating_add(1);
            }
        }
    }
    Some(counted)
}

/// How long an ask may take. The SDK sends a join or a leave again for up to
/// 15 minutes while the homeserver answers with a fault of its own
/// (matrix-sdk 0.20.1, `http_client/native.rs`), so without a bound a server
/// that recovers would act on an ask the user has long given up.
const ASK_WAITS: Duration = Duration::from_secs(120);

/// How long the leave question waits for the room's members.
const MEMBERS_WAIT: Duration = Duration::from_secs(20);

/// What `ask` answers within `limit`. After that nothing more is sent, and
/// whether the homeserver did it is not known.
async fn within<T>(
    limit: Duration,
    ask: impl Future<Output = Result<T, MembershipError>>,
) -> Result<T, MembershipError> {
    tokio::time::timeout(limit, ask)
        .await
        .unwrap_or(Err(MembershipError::Unclear))
}

/// Accepts the invitation to `room`. The SDK's join goes on after the
/// homeserver has let the account in: it marks a direct chat and takes the
/// inviter's history, and answers with the error of either. So whether the
/// account joined is read from the room, not from the answer.
async fn accept(client: &Client, room: &Room) -> MembershipOutcome {
    let answered = within(ASK_WAITS, async {
        join(client, room.room_id())
            .await
            .map_err(|e| MembershipError::of(&e))
    })
    .await;
    let space = room.is_space();
    match answered {
        Ok(_joined) => Ok(MembershipChange::Joined { space }),
        Err(_) if room.state() == RoomState::Joined => Ok(MembershipChange::Joined { space }),
        Err(error) => Err(error),
    }
}

/// Carries out one ask.
async fn change(
    client: &Client,
    keys: &Keys,
    key: RoomKey,
    ask: MembershipAsk,
    confirmed: bool,
) -> MembershipOutcome {
    let sdk_room = room_of(client, keys, key);
    let answer = answer(sdk_room.as_ref(), key, ask, confirmed);
    match (answer, sdk_room) {
        (Step::Refuse(refusal), _) => Err(MembershipError::refused(refusal)),
        // Not reached: the core refuses a room the client does not have.
        (_, None) => Err(MembershipError::UnknownRoom),
        (Step::Confirm, Some(room)) => {
            let members = tokio::time::timeout(MEMBERS_WAIT, others(&room))
                .await
                .ok()
                .flatten();
            let joins = room.join_rule();
            let members_known = members.is_some();
            Ok(MembershipChange::Asks {
                notice: leave_notice(rule(joins.as_ref()), members),
                members_known,
            })
        }
        (Step::Join, Some(room)) => accept(client, &room).await,
        (Step::Leave(permit), Some(_)) => within(ASK_WAITS, leave(client, keys, permit))
            .await
            .map(|()| MembershipChange::Left),
    }
}

/// Carries out `command` and answers it, for the account's actor.
pub async fn run(client: &Client, keys: &Keys, command: ChangeMembership) {
    let ChangeMembership {
        room,
        ask,
        confirmed,
        stop,
        done,
    } = command;
    let outcome = match stop {
        Some(stop) if confirmed && ask == MembershipAsk::Leave => {
            leave_in_turn(client, keys, room, &stop)
                .await
                .map(|()| MembershipChange::Left)
        }
        _ => change(client, keys, room, ask, confirmed).await,
    };
    tracing::info!(
        name: log_events::ACCOUNT_MEMBERSHIP_CHANGED,
        ask = ask.name(),
        outcome = match &outcome {
            Ok(change) => change.name(),
            Err(error) => error.name(),
        },
    );
    let _gone = done.send(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ask that is not answered in time ends, and says that what came
    /// of it is not known.
    #[tokio::test]
    async fn an_ask_does_not_wait_for_ever() {
        let never = std::future::pending::<Result<(), MembershipError>>();
        assert_eq!(
            within(Duration::from_millis(1), never).await,
            Err(MembershipError::Unclear)
        );
        assert_eq!(within(ASK_WAITS, async { Ok(1) }).await, Ok(1));
    }
}
