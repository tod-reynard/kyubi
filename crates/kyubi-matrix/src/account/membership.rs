// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accepting and declining an invitation, leaving a room and withdrawing a
//! request to join, through one account
//! ([D280 to D282](../../../../docs/architecture.md#decision-records);
//! inventory rows 50 and 51).
//!
//! Every ask goes through the core's `kyubi_core::membership::step` with
//! the membership the client holds at that moment, so an ask from a button
//! drawn before a sync came in is refused (JL-1 to JL-6). What the leave
//! question warns of is the core's too (JL-7).
//!
//! [`invitation`] reads what this device knows of an invitation and its
//! sender, and asks no server for any of it (D282).
//!
//! A room is left with `leave` alone, which takes the core's permit. The
//! SDK's `Room::leave` also leaves every earlier version of the room the
//! account is in, by the `predecessor` the room's creator wrote (B220), so
//! it is called only for a room whose create event the client holds and
//! that names none. For any other room this module sends the one `/leave`
//! request itself, and also where the user gave a reason, which the SDK's
//! call has no place for ([D463](../../../../docs/architecture.md#decision-records)).

use std::time::Duration;

use kyubi_core::membership::{
    self as core, Ask, JoinRule as Rule, LeaveNotice, LeavePermit, LeaveWay, Met, Others, Refusal,
    Step, Words, leave_notice, step,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::room::{RoomMember, RoomMemberRole};
use matrix_sdk::ruma::api::client::membership::leave_room;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::UserPowerLevel;
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::ruma::{RoomId, UserId};
use matrix_sdk::{
    Client, ROOM_VERSION_RULES_FALLBACK, Room, RoomMemberships, RoomState, StoreError,
};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use tokio::sync::oneshot;

use super::avatars::Face;
use super::encrypted_state::{room_avatar, room_name};
use super::identities::Identities;
use super::moderation::{Failure, Sent, Stop, Tries, once};
use super::person::{self, CutText, Verified};
use super::rows::{self, Keys, Person, RoomKey};
use crate::fault;
use crate::log_events;
use crate::reason::Reason;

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
    /// Why, for a leave or a declined invitation. An invitation is accepted
    /// without one: only the SDK's own join takes the history its inviter
    /// shared, and that takes no reason.
    pub reason: Option<Reason>,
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

    pub(super) fn of(error: &matrix_sdk::Error) -> Self {
        Self::from_code(
            error.client_api_error_kind(),
            error
                .as_client_api_error()
                .is_some_and(|e| e.status_code.is_server_error()),
        )
    }

    /// As [`Self::of`], and logs why `command` failed, which the answer to
    /// the UI does not carry.
    pub(super) fn logged(command: &'static str, error: &matrix_sdk::Error) -> Self {
        fault::failed(command, error);
        Self::of(error)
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

/// A room or a space the account shares with the sender of an invitation.
#[derive(Clone, PartialEq, Eq)]
pub struct CommonRoom {
    /// The room.
    pub room: RoomKey,
    /// Its display name as the SDK computed it.
    pub name: String,
    /// Its avatar and colour seed.
    pub face: Face,
    /// Whether anybody can join it, so that being in it says little.
    pub public: bool,
}

/// The rooms, or the spaces, the account shares with the sender of an
/// invitation, as far as this device knows.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct InCommon {
    /// Those an invitation lists, in the core's order (JL-9).
    pub listed: Vec<CommonRoom>,
    /// How many there are, listed or not (JL-10).
    pub all: usize,
}

/// An invitation as the account's store holds it, with what the store knows
/// of its sender.
/// Text another person wrote: it is in no log, and a snapshot redacts it.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitation {
    /// Who sent it. Their name is cut (JL-8), their user ID is not.
    pub inviter: Person,
    /// Whether the account has verified them.
    pub verified: Verified,
    /// The reason they gave, if they gave one.
    pub reason: Option<CutText>,
    /// The start of the reason, on one line, for a list of invitations.
    pub listed_reason: Option<CutText>,
    /// Whether the room is a space.
    pub space: bool,
    /// Whether the inviter marked the room as a direct chat.
    pub direct: bool,
    /// Whether the invitation says that the room is encrypted. One that does
    /// not say so may still be to an encrypted room: a server should send
    /// that event along with an invitation, and need not.
    pub encrypted: bool,
    /// Whether it says that the room's name, topic and other state are
    /// encrypted too (MSC4362), which an invitation can't show then: what it
    /// has of them is older.
    pub state_encrypted: bool,
    /// How many members the homeserver says have joined; `None` where it
    /// said none.
    pub members: Option<u64>,
    /// The rooms the account shares with the sender.
    pub rooms: InCommon,
    /// The spaces the account shares with the sender.
    pub spaces: InCommon,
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

/// Whether the account is invited to `room` or asked to join it. Nothing of
/// such a room is asked of a server but on the user's own press (D282). The
/// SDK's `Room::members` would ask for the members of one whose invitation
/// says that its history can be read.
pub(super) fn yet_to_join(room: &Room) -> bool {
    let offered = core::offers(Some(super::actor::membership(room.state())));
    offered.accept || offered.withdraw
}

/// `text`, which somebody else wrote, as an invitation shows it: cut where
/// the core cuts it (JL-8).
#[must_use]
pub fn shown(text: &str, words: Words) -> CutText {
    let one_line = match words {
        Words::Name | Words::ListedReason => ' ',
        Words::Topic | Words::Reason => '\n',
    };
    let text = person::breaks(text, one_line);
    let chars: Vec<char> = text.trim().chars().collect();
    let shown = core::words_cut(&chars, words);
    CutText {
        text: chars.iter().take(shown).collect(),
        cut: shown < chars.len(),
    }
}

/// A name as [`shown`], with a mark where it was cut; `None` for one that is
/// blank.
#[must_use]
pub fn shown_name(name: &str) -> Option<String> {
    let CutText { mut text, cut } = shown(name, Words::Name);
    if cut {
        text.push('…');
    }
    (!text.is_empty()).then_some(text)
}

/// Reads the invitation to `room`, from the store alone. `None` where the
/// account is not invited to the room, or its invitation cannot be read.
/// `identities` is what the account remembers of people's.
pub async fn invitation(
    client: &Client,
    keys: &Keys,
    identities: Option<&Identities>,
    room: RoomKey,
) -> Option<Invitation> {
    let sdk_room = room_of(client, keys, room)?;
    let details = sdk_room.invite_details().await.ok()?;
    let inviter = details.inviter.as_ref();
    let reason = details
        .invitee
        .event()
        .reason()
        .filter(|reason| !reason.trim().is_empty());
    let (rooms, spaces) = in_common(client, keys, &details.inviter_id).await;
    let identity = client
        .encryption()
        .get_user_identity(&details.inviter_id)
        .await
        .ok()
        .flatten();
    // The SDK forgets that it changed once a new verification is asked for
    // (D873), and that is written before.
    let owed = match identities {
        Some(identities) => identities.owes(&details.inviter_id).await,
        None => false,
    };
    // Not `encryption_state`: for an invitation that is unknown even where its
    // stripped state has the event (matrix-sdk-base 0.20.1,
    // `RoomInfo::handle_stripped_state_event`).
    let encryption = sdk_room.encryption_settings();
    Some(Invitation {
        inviter: Person::new(
            keys,
            &details.inviter_id,
            inviter
                .and_then(|member| member.display_name())
                .and_then(shown_name),
            inviter.and_then(|member| member.avatar_url()),
        ),
        verified: if owed {
            Verified::Changed
        } else {
            person::verified(identity.as_ref())
        },
        reason: reason.map(|reason| shown(reason, Words::Reason)),
        listed_reason: reason.map(|reason| shown(reason, Words::ListedReason)),
        space: sdk_room.is_space(),
        direct: sdk_room.is_direct().await.unwrap_or(false),
        encrypted: encryption.is_some(),
        state_encrypted: encryption.is_some_and(|settings| settings.encrypt_state_events),
        members: Some(sdk_room.joined_members_count()).filter(|count| *count != 0),
        rooms,
        spaces,
    })
}

/// The rooms and the spaces the account has joined and that its store has
/// `user` in: the member events it has met, which are not all there are.
async fn in_common(client: &Client, keys: &Keys, user: &UserId) -> (InCommon, InCommon) {
    let mut joined: Vec<(String, Room)> = client
        .joined_rooms()
        .into_iter()
        .map(|room| (room_name(keys, &room).unwrap_or_default(), room))
        .collect();
    joined.sort_by_cached_key(|(name, room)| (name.to_lowercase(), room.room_id().to_owned()));
    let (spaces, rooms): (Vec<_>, Vec<_>) =
        joined.into_iter().partition(|(_, room)| room.is_space());
    (
        common_of(keys, user, &rooms).await,
        common_of(keys, user, &spaces).await,
    )
}

/// Those of `rooms` that `user` is in too, as an invitation lists them.
async fn common_of(keys: &Keys, user: &UserId, rooms: &[(String, Room)]) -> InCommon {
    let mut met = Vec::with_capacity(rooms.len());
    for (_, room) in rooms {
        met.push(Met {
            here: person::joined(room, user).await,
            rule: rule(room.join_rule().as_ref()),
        });
    }
    let common = core::common(&met);
    InCommon {
        listed: common
            .shown
            .into_iter()
            .filter_map(|at| rooms.get(at))
            .map(|(name, room)| {
                let avatar = room_avatar(keys, room).or_else(|| {
                    rows::others_avatar(room.direct_targets_length(), room.clone_info().heroes())
                });
                CommonRoom {
                    room: keys.room(room.room_id()),
                    name: shown_name(name).unwrap_or_default(),
                    face: keys.room_face(room.room_id(), avatar.as_deref()),
                    public: matches!(room.join_rule(), Some(JoinRule::Public)),
                }
            })
            .collect(),
        all: common.all,
    }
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
/// that it is not in the room, which counts as left, as in the SDK. With a
/// `reason` the one request goes out whatever the permit's way: it asks for
/// no more than the SDK's leave of a room without a predecessor does.
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned site: the core's permit says the room names no predecessor (D281)"
)]
async fn leave(
    client: &Client,
    keys: &Keys,
    permit: LeavePermit,
    reason: Option<&Reason>,
) -> Result<(), MembershipError> {
    let sdk_room =
        room_of(client, keys, RoomKey(permit.room())).ok_or(MembershipError::UnknownRoom)?;
    let invited = sdk_room.state() == RoomState::Invited;
    if matches!(permit.way(), LeaveWay::WithTheSdk) && reason.is_none() {
        let leaving = async {
            let left = sdk_room.leave().await;
            left.map_err(|e| MembershipError::logged("leave", &e))
        };
        if !invited {
            return leaving.await;
        }
        // The SDK has the homeserver forget a declined room before it
        // answers, and tries that for many minutes. By then the account is
        // out of the room, so that is the answer.
        tokio::select! {
            left = leaving => left?,
            () = forgotten_late(&sdk_room) => {}
        }
        // The SDK takes the room off the direct chats only once the
        // homeserver has forgotten it, and then drops the room.
        if client.get_room(sdk_room.room_id()).is_some() && sdk_room.direct_targets_length() != 0 {
            let _marked = tokio::time::timeout(FORGET_WAITS, sdk_room.set_is_direct(false)).await;
        }
        return Ok(());
    }
    send_leave(client, &sdk_room, reason).await?;
    // The account is out of the room by now, whatever fails below. The next
    // sync takes the room off the list where the store did not, if the
    // homeserver tells of it (B752).
    let _noted = note_state(&sdk_room, |now| !out(now), RoomState::Left).await;
    Ok(())
}

/// Ends [`FORGET_WAITS`] after the store has the account out of `room`.
async fn forgotten_late(room: &Room) {
    let mut infos = room.subscribe_info();
    while !out(room.state()) {
        if infos.next().await.is_none() {
            return std::future::pending().await;
        }
    }
    tokio::time::sleep(FORGET_WAITS).await;
}

/// Whether an account in `state` is out of the room.
const fn out(state: RoomState) -> bool {
    matches!(state, RoomState::Left | RoomState::Banned)
}

/// How long the homeserver has to forget a room, after which nobody waits
/// for it. Nothing depends on it.
const FORGET_WAITS: Duration = Duration::from_secs(10);

/// Notes in the client's store that `state` is what the account is in
/// `room`, as the SDK does after a leave of its own, unless the store has
/// something by then that `from` does not hold for. Whether it noted it. A
/// sync does not always bring it: a homeserver tells a connection of the end
/// of an invitation or a request only where it had told that connection of
/// the room (B752).
pub(super) async fn note_state(
    room: &Room,
    from: impl Fn(RoomState) -> bool,
    state: RoomState,
) -> Result<bool, StoreError> {
    let mut noted = false;
    // The state is read under the store's lock, which a sync takes too.
    room.update_and_save_room_info(|mut info| {
        if !from(info.state()) || info.state() == state {
            return (info, RoomInfoNotableUpdateReasons::empty());
        }
        noted = true;
        info.set_state(state);
        info.mark_state_partially_synced();
        info.mark_members_missing();
        (info, RoomInfoNotableUpdateReasons::MEMBERSHIP)
    })
    .await?;
    Ok(noted)
}

/// Sends the one request that leaves `room`.
async fn send_leave(
    client: &Client,
    room: &Room,
    reason: Option<&Reason>,
) -> Result<(), MembershipError> {
    let mut request = leave_room::v3::Request::new(room.room_id().to_owned());
    request.reason = Reason::field(reason);
    let sent = client
        .send(request)
        .with_request_config(RequestConfig::short_retry())
        .await;
    match sent {
        Ok(_left) => Ok(()),
        Err(e) => {
            let e = matrix_sdk::Error::from(e);
            match MembershipError::of(&e) {
                MembershipError::NotAllowed => Ok(()),
                _ => Err(MembershipError::logged("leave", &e)),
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
    reason: Option<&Reason>,
    stop: &Stop,
) -> Result<(), MembershipError> {
    let mut tries = Tries::new(stop, vec![0]);
    loop {
        let _kept = match tries.stop.keep().await {
            Ok(kept) => kept,
            Err(_stopped) => return Err(MembershipError::Stopped),
        };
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
        let mut request = leave_room::v3::Request::new(id);
        request.reason = Reason::field(reason);
        let request = client.send(request).with_request_config(once());
        let sent = tries
            .act(async move { request.await.map(|_left| ()).map_err(Into::into) })
            .await;
        return match sent {
            // Not allowed: it is not in the room, as in `leave`.
            Ok(Sent::Got(())) | Err(Failure::NotAllowed) => {
                if let Some(room) = &sdk_room {
                    let _noted = note_state(room, |now| !out(now), RoomState::Left).await;
                }
                Ok(())
            }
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
    reason: Option<&Reason>,
) -> Result<(), MembershipError> {
    let sdk_room = room_of(client, keys, room);
    match answer(sdk_room.as_ref(), room, MembershipAsk::Leave, true) {
        Step::Leave(permit) => within(ASK_WAITS, leave(client, keys, permit, reason)).await,
        // `Confirm` and `Join` are no answers to a confirmed leave (JL-1,
        // JL-3).
        Step::Refuse(_) | Step::Confirm | Step::Join => Ok(()),
    }
}

/// The core's name for a room's join rule.
pub(super) const fn rule(rule: Option<&JoinRule>) -> Rule {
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
pub(super) const ASK_WAITS: Duration = Duration::from_secs(120);

/// How long the leave question waits for the room's members.
const MEMBERS_WAIT: Duration = Duration::from_secs(20);

/// What `ask` answers within `limit`. After that nothing more is sent, and
/// whether the homeserver did it is not known. Which ask it was, the event
/// about the change says.
pub(super) async fn within<T>(
    limit: Duration,
    ask: impl Future<Output = Result<T, MembershipError>>,
) -> Result<T, MembershipError> {
    tokio::time::timeout(limit, ask).await.unwrap_or_else(|_| {
        fault::failed_by("membership", "timeout");
        Err(MembershipError::Unclear)
    })
}

/// Accepts the invitation to `room`. The SDK's join goes on after the
/// homeserver has let the account in: it marks a direct chat and takes the
/// inviter's history, and answers with the error of either. So whether the
/// account joined is read from the room, not from the answer.
async fn accept(client: &Client, room: &Room) -> MembershipOutcome {
    let answered = within(ASK_WAITS, async {
        join(client, room.room_id())
            .await
            .map_err(|e| MembershipError::logged("accept_invitation", &e))
    })
    .await;
    let space = room.is_space();
    match answered {
        Ok(_joined) => Ok(MembershipChange::Joined { space }),
        Err(_) if room.state() == RoomState::Joined => Ok(MembershipChange::Joined { space }),
        Err(error) => Err(error),
    }
}

/// Whether the user confirmed an ask, and how it is then carried out.
enum Confirmed {
    /// The user has not been asked.
    No,
    /// At once.
    Yes,
    /// The leave of one room of a list, in the account's turn.
    InTurn(Stop),
}

/// Joins a room the account was put out of again (D438), over the servers
/// of the members its client knows, since the account's own may have nobody
/// left there (inventory row 29).
pub async fn rejoin(
    client: &Client,
    keys: &Keys,
    key: RoomKey,
    done: oneshot::Sender<MembershipOutcome>,
) {
    let outcome = match room_of(client, keys, key) {
        None => Err(MembershipError::UnknownRoom),
        Some(room) => {
            // A store that fails to read leaves the homeserver to find it.
            let via = room.route().await.unwrap_or_default();
            let answered = within(ASK_WAITS, async {
                client
                    .join_room_by_id_or_alias(room.room_id().into(), &via)
                    .await
                    .map_err(|e| MembershipError::logged("rejoin", &e))
            })
            .await;
            let space = room.is_space();
            match answered {
                Err(error) if room.state() != RoomState::Joined => Err(error),
                _ => Ok(MembershipChange::Joined { space }),
            }
        }
    };
    tracing::info!(
        name: log_events::ACCOUNT_MEMBERSHIP_CHANGED,
        ask = "rejoin",
        outcome = match &outcome {
            Ok(change) => change.name(),
            Err(error) => error.name(),
        },
    );
    let _gone = done.send(outcome);
}

/// Carries out one ask.
async fn change(
    client: &Client,
    keys: &Keys,
    key: RoomKey,
    ask: MembershipAsk,
    confirmed: Confirmed,
    reason: Option<&Reason>,
) -> MembershipOutcome {
    let confirmed = match confirmed {
        Confirmed::InTurn(stop) => {
            return leave_in_turn(client, keys, key, reason, &stop)
                .await
                .map(|()| MembershipChange::Left);
        }
        Confirmed::Yes => true,
        Confirmed::No => false,
    };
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
        (Step::Leave(permit), Some(_)) => within(ASK_WAITS, leave(client, keys, permit, reason))
            .await
            .map(|()| MembershipChange::Left),
    }
}

/// Carries out `command` and answers it, for the account's actor. `withdrew`
/// is told of a request to join that was taken back.
pub async fn run(
    client: &Client,
    keys: &Keys,
    command: ChangeMembership,
    withdrew: impl FnOnce(RoomKey),
) {
    let ChangeMembership {
        room,
        ask,
        confirmed,
        reason,
        stop,
        done,
    } = command;
    let confirmed = match stop {
        Some(stop) if confirmed && ask == MembershipAsk::Leave => Confirmed::InTurn(stop),
        _ if confirmed => Confirmed::Yes,
        _ => Confirmed::No,
    };
    let outcome = change(client, keys, room, ask, confirmed, reason.as_ref()).await;
    log_events::ended!(
        outcome.is_ok(), info | warn,
        name: log_events::ACCOUNT_MEMBERSHIP_CHANGED,
        ask = ask.name(),
        outcome = match &outcome {
            Ok(change) => change.name(),
            Err(error) => error.name(),
        }
    );
    if ask == MembershipAsk::Withdraw && outcome.is_ok() {
        withdrew(room);
    }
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
