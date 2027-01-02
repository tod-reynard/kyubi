// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Inviting, removing, banning and unbanning people and setting their power
//! levels, in one room or many, through one account
//! ([D470](../../../../docs/architecture.md#decision-records)).
//!
//! This is the only place that sends such a request. Whoever asks (the
//! members view, a message's menu, a slash command) hands over a [`Batch`]
//! of (room, person) pairs, and for each pair the core's
//! `kyubi_core::moderation::act_step` answers from what is known at that
//! moment: refused, asked about first, or allowed. A pair whose facts have
//! changed since the question was shown is refused or asked about again, and
//! a batch never grows (MO-1 to MO-10). A dry run answers the same and sends
//! nothing.
//!
//! Requests go one at a time to the account's own homeserver. When it wants
//! a pause it gets one, and the user can pause or cancel the rest at any
//! time (`super::steer`).
//!
//! What a room is set to, and the edits of it, are in `super::room_admin`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kyubi_core::moderation::{
    Act, ActPermit, ActQuestion, ActStep, Asked, Lasting, Needs, Own, Person, Power, Refusal,
    act_step, answer_step,
};
use kyubi_core::room_list::Membership;
use kyubi_core::wrong_account;
use kyubi_decoder::Decoder;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::RawSyncOrStrippedState;
use matrix_sdk::ruma::api::client::membership::{ban_user, kick_user, unban_user};
use matrix_sdk::ruma::api::client::state::get_state_event_for_key;
use matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::StateEventFormat;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::{
    RoomPowerLevels, RoomPowerLevelsEventContent, RoomPowerLevelsSource, UserPowerLevel,
};
use matrix_sdk::ruma::events::{AnyStateEventContent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk::{Client, EncryptionState, ROOM_VERSION_RULES_FALLBACK, Room, RoomState};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy};
use super::attachments::PictureError;
use super::deleting;
use super::encrypted_state::{self, Inside};
use super::history_share::ahead::{AheadChoice, AheadNote, AheadNotes};
use super::members::{self, Member};
use super::moderation_log;
use super::newcomers;
use super::own_member::{OwnChange, OwnChanged, OwnError, change_own};
use super::pictures::Pictures;
use super::reach::{OwnAsked, ReachStep, Reaches};
use super::read_only::{HeldBack, ReadOnly};
use super::resend_state::{self, Invited, ResendOutcome};
use super::room_admin::{self, EditAnswer, RoomChange, RoomEvent};
use super::room_picture::{self, NewPicture};
use super::room_upgrade;
use super::rows::{Keys, RoomKey, UserKey};
use super::several_rooms::{self, Again, LineAnswer, Names, RoomRun, SeveralRead};
use super::state_writes::{Seals, StateError, not_sent, send_plain_state, send_state};
use super::steer::{Kept, Turns};
pub use super::steer::{Stop, Stopper, Way, Ways, stopper};
use crate::fault;
use crate::log_events;
use crate::reason::Reason;
use crate::room::invite_without_history;
use crate::storage::AcctId;

/// One person in one room, and what the user agreed to about them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// The room.
    pub room: RoomKey,
    /// The person.
    pub user: UserKey,
    /// What [`Answer::Asks`] held for the pair when the question was shown,
    /// once the user agreed to it. The core holds it to this room, person
    /// and act, and to the membership they had then.
    pub agreed: Option<ActQuestion>,
    /// What [`Answer::AsksOwn`] held for the pair, once the user agreed to
    /// it. It serves this pair alone.
    pub own: Option<OwnAsked>,
}

impl std::fmt::Debug for Pair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pair")
            .field("room", &self.room)
            .field("user", &self.user)
            .field("agreed", &self.agreed.is_some())
            .field("own", &self.own.is_some())
            .finish()
    }
}

/// One act on a list of people.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    /// What is done to each.
    pub act: Act,
    /// The people, each in a room. Nobody else is acted on.
    pub pairs: Vec<Pair>,
    /// The reason sent with an invitation, a removal, a ban or its lifting,
    /// which everyone in the room can read (D463).
    pub reason: Option<Reason>,
    /// Whether it answers people who asked to join: whoever does not ask any
    /// more is not let in (MO-24).
    pub answers: bool,
    /// Whether the list came from a pattern or from "everywhere".
    pub pattern: bool,
    /// Whether a command came with `--yes`.
    pub yes: bool,
    /// Whether an invitation goes out without the room's history, which is
    /// the user's choice once [`Failure::HistoryUnshared`] was the answer
    /// (Q70).
    pub unshared: bool,
    /// What invitations to spaces share ahead, a choice for each space
    /// (D1104); a space without one shares nothing.
    pub ahead: Vec<Arc<AheadChoice>>,
}

impl std::fmt::Debug for Batch {
    /// Without the reason.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Batch")
            .field("act", &act_name(self.act))
            .field("pairs", &self.pairs.len())
            .finish_non_exhaustive()
    }
}

/// An act as a written-out word, for the log outline and snapshots.
#[must_use]
pub const fn act_name(act: Act) -> &'static str {
    match act {
        Act::Invite => "invite",
        Act::Remove => "remove",
        Act::Ban => "ban",
        Act::Unban => "unban",
        Act::SetLevel(_) => "set_level",
    }
}

/// Why something allowed was not done, or why that is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// The account does not have the room.
    #[error("the account does not have this room")]
    UnknownRoom,
    /// The key names no person.
    #[error("no such person")]
    UnknownPerson,
    /// The message, or the reaction to it, is not there any more.
    #[error("the message is not there any more")]
    NoSuchMessage,
    /// What the room holds now could not be read, so nothing was sent.
    #[error("the room's settings could not be read")]
    Unreadable,
    /// The homeserver does not allow it.
    #[error("the homeserver does not allow it")]
    NotAllowed,
    /// The homeserver kept wanting a pause.
    #[error("the homeserver wants a longer pause")]
    TooManyTries,
    /// The homeserver refused for another reason.
    #[error("the homeserver could not do it")]
    Refused,
    /// The room's name, topic and other state are encrypted, and this could
    /// not be, so nothing was sent (D1092).
    #[error("it could not be encrypted, so it was not sent")]
    NotEncrypted,
    /// No usable answer came back: the homeserver may have done it.
    #[error("no answer came back, and the homeserver may have done it")]
    Unclear,
    /// The invitation that shares the room's history did not go through: the
    /// history could not be shared, or the invitation after it failed. The
    /// SDK does not say which.
    #[error("the invitation with the room's history did not go through")]
    HistoryUnshared,
    /// The invitation went out, but the request that gives its reason after
    /// it failed (D463).
    #[error("the invitation was sent, but without its reason")]
    ReasonNotSent,
    /// The account is invited to the room, and a join that takes up an
    /// invitation cannot carry a reason (D463). Nothing was sent.
    #[error("you are invited to this room, and an invitation is accepted without a reason")]
    ReasonForInvitation,
    /// The account is in the room, so there is no join to give a reason for
    /// (D463). Nothing was sent.
    #[error("you are in this room already, so there is no join to give a reason for")]
    ReasonForJoined,
    /// The user stopped before this one was sent.
    #[error("stopped before this one")]
    Stopped,
    /// The room is read-only for this account (D350).
    #[error(transparent)]
    HeldBack(#[from] HeldBack),
}

impl Failure {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UnknownRoom => "unknown_room",
            Self::UnknownPerson => "unknown_person",
            Self::NoSuchMessage => "no_such_message",
            Self::Unreadable => "unreadable",
            Self::NotAllowed => "not_allowed",
            Self::TooManyTries => "too_many_tries",
            Self::Refused => "refused",
            Self::NotEncrypted => "not_encrypted",
            Self::Unclear => "unclear",
            Self::HistoryUnshared => "history_unshared",
            Self::ReasonNotSent => "reason_not_sent",
            Self::ReasonForInvitation => "reason_for_invitation",
            Self::ReasonForJoined => "reason_for_joined",
            Self::Stopped => "stopped",
            Self::HeldBack(why) => why.name(),
        }
    }
}

/// What came of one pair.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// A dry run: it would be sent.
    Ready,
    /// Nothing was sent: the user is asked this first.
    Asks(ActQuestion),
    /// Nothing was sent, nor the homeserver asked: the person to invite is
    /// another of the user's accounts, which the user is asked about first,
    /// whatever else is agreed to or said with `--yes` (D821).
    AsksOwn(OwnAsked),
    /// Nothing was sent, for this reason.
    Refused(Refusal),
    /// Done.
    Done,
    /// Not done, or not known to be done.
    Failed(Failure),
}

impl Answer {
    /// The answer as a written-out word, for the log outline and snapshots.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Asks(question) => match question.lasting {
                None => "asks",
                Some(Lasting::Equal) => "asks_equal",
                Some(Lasting::OwnLevel) => "asks_own_level",
                Some(Lasting::NoUnban) => "asks_no_unban",
            },
            Self::AsksOwn(_) => "asks_own_account",
            Self::Refused(refusal) => refusal_name(refusal),
            Self::Done => "done",
            Self::Failed(failure) => failure.name(),
        }
    }

    /// Whether it was tried and failed: a question, a refusal known before
    /// anything was sent and the user's own stop are none of that.
    const fn broke(&self) -> bool {
        matches!(self, Self::Failed(failure) if !matches!(failure, Failure::Stopped))
    }
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A refusal of the core as a written-out word.
#[must_use]
pub const fn refusal_name(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NotInRoom => "not_in_room",
        Refusal::Yourself => "yourself",
        Refusal::Creator => "creator",
        Refusal::Level(_) => "level",
        Refusal::Rank => "rank",
        Refusal::AboveOwn => "above_own",
        Refusal::NotThere => "not_there",
        Refusal::AlreadyIn => "already_in",
        Refusal::IsBanned => "is_banned",
        Refusal::AlreadyBanned => "already_banned",
        Refusal::NotBanned => "not_banned",
        Refusal::Unchanged => "unchanged",
        Refusal::NotAsking => "not_asking",
    }
}

/// The answers of a batch, each with the place of its pair in the list, as
/// they come. The channel closes after the last.
pub type Answers = mpsc::UnboundedReceiver<(usize, Answer)>;

/// A moderation command from the UI.
#[derive(Debug)]
pub enum ModerationCommand {
    /// Interns the person a user ID names, for an act on someone the account
    /// has never seen: an invitation, or a ban ahead of time. Asks nobody.
    Person {
        /// The user ID as text.
        id: String,
        /// Answered with the key, or `None` where the text is no user ID.
        done: oneshot::Sender<Option<UserKey>>,
    },
    /// What an act would do to each pair. Sends no act: it only reads.
    Plan {
        /// The act and the people.
        batch: Batch,
        /// Stops the reading.
        stop: Stop,
        /// Each pair's answer.
        answers: mpsc::UnboundedSender<(usize, Answer)>,
    },
    /// Acts on each pair the core allows.
    Act {
        /// The act and the people.
        batch: Batch,
        /// Stops the rest.
        stop: Stop,
        /// Each pair's answer.
        answers: mpsc::UnboundedSender<(usize, Answer)>,
    },
    /// Finds the messages a command describes, to delete them (D467). Only
    /// reads.
    FindMessages {
        /// Which messages, in which rooms.
        search: deleting::Search,
        /// Ends the reading; what was found until then is the answer.
        stop: Stop,
        /// How far it is, and what it found.
        told: mpsc::UnboundedSender<deleting::Told>,
    },
    /// Finds who came into rooms in the last minutes (D1262). Only reads.
    FindArrivals {
        /// Which rooms, how far back, and what for.
        search: newcomers::Search,
        /// Ends the reading, and then nobody is found.
        stop: Stop,
        /// Whom it found, or `None` once it is stopped.
        done: oneshot::Sender<Option<newcomers::Arrived>>,
    },
    /// Reads on in what moderators did in a room (D1267). Only reads.
    ReadHistory {
        /// What was read before.
        log: Box<moderation_log::Log>,
        /// Ends the reading; what was found until then stays.
        stop: Stop,
        /// The same with what was found added.
        done: oneshot::Sender<Result<Box<moderation_log::Log>, Failure>>,
    },
    /// Deletes messages, each one the core allows (D468).
    DeleteMessages {
        /// The messages.
        batch: deleting::Batch,
        /// Stops the rest.
        stop: Stop,
        /// Each message's answer.
        answers: mpsc::UnboundedSender<(usize, deleting::Answer)>,
    },
    /// Changes the name or the picture this account is shown with in one
    /// room (D469).
    Own {
        /// The room.
        room: RoomKey,
        /// What it is to be shown with.
        change: OwnChange,
        /// Ends it before it is sent.
        stop: Stop,
        /// What came of it.
        done: oneshot::Sender<Result<OwnChanged, OwnError>>,
    },
    /// What this account may do in a room, as its store has it: for which
    /// acts a menu offers. Asks nobody.
    Rights {
        /// The room.
        room: RoomKey,
        /// Answered with the rights, or `None` where the room is not known
        /// or its power levels cannot be read.
        done: oneshot::Sender<Option<Rights>>,
    },
    /// Sends the encrypted state of a room again, for those who have no key
    /// to it (D1094).
    ResendState {
        /// The room.
        room: RoomKey,
        /// Ends it, between two values.
        stop: Stop,
        /// Answered with what was sent.
        done: oneshot::Sender<ResendOutcome>,
    },
    /// Reads what a room is set to and follows it until
    /// [`ModerationCommand::Unfollow`]. A room followed already is read
    /// again.
    Follow {
        /// The room.
        room: RoomKey,
    },
    /// Stops following a room.
    Unfollow {
        /// The room.
        room: RoomKey,
    },
    /// Cleans a picture the user chose for a room or a space, and gives it
    /// as it would be uploaded. Nothing leaves this machine.
    CleanPicture {
        /// The file.
        bytes: Vec<u8>,
        /// Answered with the picture.
        done: oneshot::Sender<Result<NewPicture, PictureError>>,
    },
    /// Changes what rooms are set to, one after the other, in the order
    /// given except that a room's permissions go last. With `dry` nothing is
    /// sent.
    Edit {
        /// The changes.
        changes: Vec<RoomChange>,
        /// Whether only to say what each would do.
        dry: bool,
        /// Stops the rest.
        stop: Stop,
        /// Each change's answer.
        answers: mpsc::UnboundedSender<(usize, EditAnswer)>,
    },
    /// Reads what an upgrade of a room would mean, for the question before it
    /// (D1266). Sends no act.
    LookUpgrade {
        /// The room.
        room: RoomKey,
        /// Ends the reading.
        stop: Stop,
        /// Answered with what was read.
        done: oneshot::Sender<Result<Box<room_upgrade::Look>, Failure>>,
    },
    /// Replaces a room by a new one of a newer version, or brings the others
    /// along into one that has replaced it (D1266).
    Upgrade {
        /// What the user agreed to.
        upgrade: room_upgrade::Upgrade,
        /// Pauses or ends it, between its requests.
        stop: Stop,
        /// Each step's answer, by its place: the upgrade, the spaces, the
        /// people.
        answers: mpsc::UnboundedSender<(usize, room_upgrade::UpgradeAnswer)>,
    },
    /// Reads what several rooms are set to, for the page that sets them
    /// together (D1020), and again whenever one of them changes, until the
    /// other end of `answers` is dropped. Only reads.
    FollowSeveral {
        /// The rooms.
        rooms: Vec<RoomKey>,
        /// The page's numbers.
        names: Names,
        /// The rooms as they were read.
        answers: mpsc::UnboundedSender<SeveralRead>,
    },
    /// Makes the changes of several rooms that the user agreed to as one
    /// list, each only where the room is as the list showed it.
    EditSeveral {
        /// The changes, room by room.
        rooms: Vec<RoomRun>,
        /// The page's numbers.
        names: Names,
        /// Pauses or ends it.
        stop: Stop,
        /// The answer to each line, by its place among all of them.
        answers: mpsc::UnboundedSender<(usize, LineAnswer)>,
    },
}

/// What the actor tells the UI about moderation.
#[derive(Debug)]
pub enum ModerationEvent {
    /// A followed room was read.
    Room(RoomEvent),
    /// Somebody the user has invited needs the room's encrypted state sent
    /// again, and not all of it was (D1094).
    StateResent {
        /// The room.
        room: RoomKey,
        /// What came of it.
        outcome: ResendOutcome,
    },
}

/// What this account may do in a room, as the core's functions take it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    /// The account's own standing.
    pub own: Own,
    /// What each act needs.
    pub needs: Needs,
    /// The power level of whoever has none of their own.
    pub users_default: i64,
    /// Whether it may delete what others wrote.
    pub deletes: bool,
}

impl std::fmt::Debug for Rights {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rights")
            .field("joined", &self.own.joined)
            .finish_non_exhaustive()
    }
}

impl Rights {
    /// Why the core refuses `act` on a listed member of `room`, or `None`
    /// where it is allowed, asked about first or not. For drawing which acts
    /// a view offers: the act itself is judged again when it is sent.
    #[must_use]
    pub fn refuses(&self, room: RoomKey, member: &Member, act: Act) -> Option<Refusal> {
        let person = Person {
            own: member.own,
            membership: Some(match member.membership {
                members::Membership::Joined => Membership::Joined,
                members::Membership::Invited => Membership::Invited,
                members::Membership::Asking => Membership::Knocked,
                members::Membership::Left => Membership::Left,
                members::Membership::Banned => Membership::Banned,
            }),
            power: match member.power {
                members::Power::Creator => Power::Creator,
                members::Power::Level(level) => Power::Level(level),
            },
            listed: member.listed,
        };
        self.judge(room.0, member.user.0, act, person)
    }

    /// Why the core refuses `act` on somebody of `room` who has joined it
    /// and has the power everyone has: whether a menu offers it at all.
    #[must_use]
    pub fn refuses_anyone(&self, room: RoomKey, act: Act) -> Option<Refusal> {
        let person = Person {
            own: false,
            membership: Some(Membership::Joined),
            power: Power::Level(self.users_default),
            listed: false,
        };
        self.judge(room.0, u64::MAX, act, person)
    }

    pub(super) fn judge(&self, room: u64, user: u64, act: Act, person: Person) -> Option<Refusal> {
        let asked = Asked {
            agreed: None,
            many: false,
            pattern: false,
            yes: false,
        };
        match act_step(room, user, act, self.own, self.needs, person, asked) {
            ActStep::Refuse(refusal) => Some(refusal),
            ActStep::Ask(_) | ActStep::Do(_) => None,
        }
    }
}

/// A room's power levels and this account's place in them.
pub(super) struct Standing {
    /// The levels, with the creators of a room that privileges them.
    pub(super) levels: RoomPowerLevels,
    /// The content of the power levels event, with whatever else it holds.
    pub(super) content: Map<String, Value>,
    own: OwnedUserId,
    joined: bool,
}

impl Standing {
    /// From the content of the room's power levels event, `None` where it
    /// has none, which is when the Matrix defaults hold.
    fn new(room: &Room, content: Option<Map<String, Value>>) -> Result<Self, Failure> {
        let rules = room
            .version()
            .and_then(|version| version.rules())
            .unwrap_or(ROOM_VERSION_RULES_FALLBACK)
            .authorization;
        let creators = room.creators().unwrap_or_default();
        let (levels, content) = if let Some(content) = content {
            let read: RoomPowerLevelsEventContent =
                serde_json::from_value(Value::Object(content.clone()))
                    .map_err(|_unread| Failure::Unreadable)?;
            let source = RoomPowerLevelsSource::Original(read);
            (RoomPowerLevels::new(source, &rules, creators), content)
        } else {
            let levels = RoomPowerLevels::new(RoomPowerLevelsSource::None, &rules, creators);
            // An event written from here keeps the powers that hold without
            // one, the creator's above all.
            let written = RoomPowerLevelsEventContent::try_from(levels.clone())
                .ok()
                .and_then(|content| serde_json::to_value(content).ok());
            let Some(Value::Object(content)) = written else {
                return Err(Failure::Unreadable);
            };
            (levels, content)
        };
        Ok(Self {
            levels,
            content,
            own: room.own_user_id().to_owned(),
            joined: room.state() == RoomState::Joined,
        })
    }

    /// As the account's store holds them.
    pub(super) async fn held(room: &Room) -> Result<Self, Failure> {
        let event = room
            .get_state_event_static::<RoomPowerLevelsEventContent>()
            .await
            .map_err(|_store| Failure::Unreadable)?;
        let content = event.and_then(|event| {
            let raw = match event {
                RawSyncOrStrippedState::Sync(raw) => raw.get_field::<Map<String, Value>>("content"),
                RawSyncOrStrippedState::Stripped(raw) => {
                    raw.get_field::<Map<String, Value>>("content")
                }
            };
            raw.ok().flatten()
        });
        Self::new(room, content)
    }

    /// As the homeserver holds them now, for an act that writes them.
    pub(super) async fn fresh(
        client: &Client,
        room: &Room,
        stop: &mut Stop,
    ) -> Result<Self, Failure> {
        let content = state(client, room, StateEventType::RoomPowerLevels, "", stop).await?;
        Self::new(room, content)
    }

    /// The account's own standing.
    pub(super) fn own(&self) -> Own {
        Own {
            joined: self.joined,
            power: power(self.levels.for_user(&self.own)),
        }
    }

    /// Whether the levels name this account, rather than give it what
    /// everyone has.
    pub(super) fn own_listed(&self) -> bool {
        self.levels.users.contains_key(&self.own)
    }

    /// What the acts on people need.
    pub(super) fn needs(&self) -> Needs {
        Needs {
            invite: self.levels.invite.into(),
            kick: self.levels.kick.into(),
            ban: self.levels.ban.into(),
            power_levels: self
                .levels
                .for_state(StateEventType::RoomPowerLevels)
                .into(),
        }
    }

    /// What this account may do here.
    pub(super) fn rights(&self) -> Rights {
        Rights {
            own: self.own(),
            needs: self.needs(),
            users_default: self.levels.users_default.into(),
            deletes: self.levels.user_can_redact_event_of_other(&self.own),
        }
    }

    /// Whether `user` may delete the messages of others here.
    pub(super) fn deletes_others(&self, user: &UserId) -> bool {
        self.levels.user_can_redact_event_of_other(user)
    }

    pub(super) fn person(&self, user: &UserId, membership: Option<Membership>) -> Person {
        Person {
            own: *user == *self.own,
            membership,
            power: power(self.levels.for_user(user)),
            listed: self.levels.users.contains_key(user),
        }
    }

    /// Writes `level` as the person's own into the event's content. The
    /// level everyone has is kept by having no entry, as in the SDK.
    fn set_level(&mut self, user: &UserId, level: i64) {
        let users = self
            .content
            .entry("users")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(users) = users {
            if level == i64::from(self.levels.users_default) {
                users.remove(user.as_str());
            } else {
                users.insert(user.as_str().to_owned(), level.into());
            }
        }
    }
}

/// The core's power of ruma's.
pub(super) fn power(level: UserPowerLevel) -> Power {
    match level {
        UserPowerLevel::Int(level) => Power::Level(level.into()),
        // `Infinite`, and any variant a later ruma adds, which is above
        // every number as `Infinite` is.
        _ => Power::Creator,
    }
}

/// What this account may do in `room`, from the store.
pub(super) async fn rights(room: &Room) -> Option<Rights> {
    Standing::held(room)
        .await
        .ok()
        .map(|standing| standing.rights())
}

/// How long one request may take: a homeserver can need most of a minute
/// for a change to a large room.
pub(super) const ASK_WAITS: Duration = Duration::from_secs(120);

/// How long an invitation may take that first shares the room's history,
/// which can be a download of keys and an upload.
const SHARE_WAITS: Duration = Duration::from_secs(600);

/// One request, sent once: the SDK's own retries would go on for up to 15
/// minutes, and past the user's stop (matrix-sdk 0.20.1,
/// `http_client/native.rs`).
pub(super) fn once() -> RequestConfig {
    RequestConfig::new().disable_retry().timeout(ASK_WAITS)
}

/// Why a request failed, from the homeserver's error answer. `kind` is its
/// error code, `None` where no answer of the specification's form came;
/// `broken` says that the server answered with its own fault (a 5xx status),
/// which does not say whether it did what was asked.
const fn failed(kind: Option<&ErrorKind>, broken: bool) -> Failure {
    match kind {
        Some(ErrorKind::LimitExceeded(_)) => Failure::TooManyTries,
        _ if broken => Failure::Unclear,
        None => Failure::Unclear,
        Some(ErrorKind::Forbidden) => Failure::NotAllowed,
        Some(_) => Failure::Refused,
    }
}

/// Whether the server answered with its own fault.
fn broken(error: &matrix_sdk::Error) -> bool {
    error
        .as_client_api_error()
        .is_some_and(|e| e.status_code.is_server_error())
}

/// Why something failed that the SDK tried for as long as it does.
pub(super) fn failure(error: &matrix_sdk::Error) -> Failure {
    failed(error.client_api_error_kind(), broken(error))
}

/// What came of sending a request once.
#[derive(Debug)]
pub(super) enum Sent<T> {
    /// It was done, with this answer.
    Got(T),
    /// Nothing was done: the homeserver or the user wanted a pause first.
    /// The room may have changed meanwhile, so an act is judged again before
    /// it is sent.
    Paused,
}

/// The tries of one act: what steers it, and how often the homeserver put it
/// off.
pub(super) struct Tries {
    pub(super) stop: Stop,
    /// The places of the steps the act is, which are reported on.
    pub(super) places: Vec<usize>,
    put_off: u32,
    /// Whether one of several acts is done, so that the steps have acted
    /// whatever becomes of the rest.
    acted: bool,
}

impl Tries {
    pub(super) fn new(stop: &Stop, places: Vec<usize>) -> Self {
        Self {
            stop: stop.clone(),
            places,
            put_off: 0,
            acted: false,
        }
    }

    /// One of several acts is done: the next one has all its tries.
    pub(super) const fn done(&mut self) {
        self.put_off = 0;
        self.acted = true;
    }

    /// Whether one of several acts is done.
    pub(super) const fn acted(&self) -> bool {
        self.acted
    }

    /// Sends a request that acts, once and in the account's turn. After a
    /// pause it is not sent: what it does is judged again first.
    pub(super) async fn act<T>(
        &mut self,
        request: impl Future<Output = matrix_sdk::Result<T>>,
    ) -> Result<Sent<T>, Failure> {
        let (_turn, waited) = self.stop.turn().await?;
        if self.stop.lost() || waited {
            return Ok(Sent::Paused);
        }
        self.stop.send_out(&self.places)?;
        self.send(request).await
    }

    /// Sends a request that only reads, once and in the account's turn.
    async fn read<T>(
        &mut self,
        request: impl Future<Output = matrix_sdk::Result<T>>,
    ) -> Result<Sent<T>, Failure> {
        let (_turn, _waited) = self.stop.turn().await?;
        self.send(request).await
    }

    /// Carries out work of the SDK's that acts, in the account's turn, for
    /// no longer than `longest` ([`Stop::within`]).
    pub(super) async fn sdk<T>(
        &mut self,
        longest: Duration,
        work: impl Future<Output = T>,
    ) -> Result<Sent<T>, Failure> {
        let (_turn, waited) = self.stop.turn().await?;
        if self.stop.lost() || waited {
            return Ok(Sent::Paused);
        }
        self.stop.send_out(&self.places)?;
        self.stop.within(longest, work).await.map(Sent::Got)
    }

    /// Uploads a file once, in the account's turn, for no longer than
    /// `longest` ([`Stop::within`]). It changes no room, so no step is
    /// reported on. After a pause it is not sent: whether it is still wanted
    /// is judged again first.
    pub(super) async fn upload<T>(
        &mut self,
        longest: Duration,
        request: impl Future<Output = matrix_sdk::Result<T>>,
    ) -> Result<Sent<T>, Failure> {
        let (_turn, waited) = self.stop.turn().await?;
        if self.stop.lost() || waited {
            return Ok(Sent::Paused);
        }
        self.stop.send_out(&[])?;
        match self.stop.within(longest, request).await {
            Ok(answer) => self.answered(answer),
            // What became of the file is not known, but the room is as it was.
            Err(_) if self.stop.asked() => Err(Failure::Stopped),
            Err(failure) => Err(failure),
        }
    }

    async fn send<T>(
        &mut self,
        request: impl Future<Output = matrix_sdk::Result<T>>,
    ) -> Result<Sent<T>, Failure> {
        let Ok(answer) = tokio::time::timeout(ASK_WAITS, request).await else {
            fault::failed_by("manage_room", "timeout");
            return Err(Failure::Unclear);
        };
        self.answered(answer)
    }

    /// What came of a request that was sent once.
    pub(super) fn answered<T>(
        &mut self,
        answer: matrix_sdk::Result<T>,
    ) -> Result<Sent<T>, Failure> {
        let error = match answer {
            Ok(answer) => return Ok(Sent::Got(answer)),
            Err(error) => error,
        };
        if self.put_off_by(&error) {
            return Ok(Sent::Paused);
        }
        fault::failed("manage_room", &error);
        Err(failure(&error))
    }

    /// Whether `error` is the homeserver asking for a pause after which the
    /// request goes again. The account's bulk work waits for it then.
    pub(super) fn put_off_by(&mut self, error: &matrix_sdk::Error) -> bool {
        let Some(ErrorKind::LimitExceeded(limit)) = error.client_api_error_kind() else {
            return false;
        };
        let again = self.stop.put_off(limit.retry_after.as_ref(), self.put_off);
        self.put_off = self.put_off.saturating_add(1);
        if again {
            // A later act's pause does not undo what an earlier one did.
            let places = self.places.iter().filter(|_| !self.acted);
            for place in places {
                self.stop.tell(*place, Way::PutOff);
            }
        }
        again
    }
}

/// Sends what `send` makes, again after each pause the homeserver asks for.
/// For what only reads: an act is judged again after a pause.
pub(super) async fn patiently<T, F>(
    stop: &mut Stop,
    mut send: impl FnMut() -> F,
) -> Result<T, Failure>
where
    F: Future<Output = matrix_sdk::Result<T>>,
{
    let mut tries = Tries::new(stop, Vec::new());
    loop {
        if let Sent::Got(answer) = tries.read(send()).await? {
            return Ok(answer);
        }
    }
}

/// Why an act was not sent whose read failed with `failure`: a read that
/// got no answer leaves nothing unclear.
pub(super) const fn unread(failure: Failure) -> Failure {
    match failure {
        Failure::Stopped => Failure::Stopped,
        _ => Failure::Unreadable,
    }
}

/// The content of one state event as the homeserver holds it now; `None`
/// where the room has none.
pub(super) async fn state(
    client: &Client,
    room: &Room,
    event_type: StateEventType,
    key: &str,
    stop: &mut Stop,
) -> Result<Option<Map<String, Value>>, Failure> {
    let content = fetched(
        client,
        room,
        event_type,
        key,
        StateEventFormat::Content,
        stop,
    )
    .await?;
    content
        .map(|content| serde_json::from_str(content.get()).map_err(|_unread| Failure::Unreadable))
        .transpose()
}

/// As [`state`], but in a room whose state is encrypted (`on`) what the
/// encrypted event says, where one counts (D1092).
///
/// # Errors
///
/// [`Failure::Unreadable`] also where this account can't decrypt it.
pub(super) async fn newest(
    room: &Room,
    on: bool,
    event_type: StateEventType,
    key: &str,
    stop: &mut Stop,
) -> Result<Option<Map<String, Value>>, Failure> {
    let client = room.client();
    let kind = event_type.to_string();
    if on && encrypted_state::is_sealed(&kind) {
        let packed = format!("{kind}:{key}");
        let sealed = StateEventType::from(encrypted_state::ENCRYPTED);
        let format = StateEventFormat::Event;
        if let Some(event) = fetched(&client, room, sealed, &packed, format, stop).await? {
            match encrypted_state::inside(room, &Raw::from_json(event)).await {
                Inside::Content(content) => return Ok(Some(content)),
                Inside::Locked => return Err(Failure::Unreadable),
                Inside::Nothing => {}
            }
        }
    }
    state(&client, room, event_type, key, stop).await
}

/// One state event as the homeserver holds it now, or its content alone.
async fn fetched(
    client: &Client,
    room: &Room,
    event_type: StateEventType,
    key: &str,
    format: StateEventFormat,
    stop: &mut Stop,
) -> Result<Option<Box<RawValue>>, Failure> {
    let mut request = get_state_event_for_key::v3::Request::new(
        room.room_id().to_owned(),
        event_type,
        key.to_owned(),
    );
    request.format = format;
    patiently(stop, || {
        let request = client.send(request.clone()).with_request_config(once());
        async move {
            match request.await {
                Ok(response) => Ok(Some(response.event_or_content)),
                Err(error)
                    if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) =>
                {
                    Ok(None)
                }
                Err(error) => Err(error.into()),
            }
        }
    })
    .await
    .map_err(unread)
}

/// As [`write_state_at`], with an empty state key.
pub(super) async fn write_state(
    room: &Room,
    event_type: StateEventType,
    content: &Map<String, Value>,
    seals: Option<Seals<'_>>,
    tries: &mut Tries,
) -> Result<Sent<()>, Failure> {
    write_state_at(room, (&event_type, ""), content, seals, tries).await
}

/// Writes one state event of a type and a state key, in one try, encrypted
/// where the room's state is, as [`send_state`] has it. Without `seals` only
/// what leaves in the clear in every room is sent.
pub(super) async fn write_state_at(
    room: &Room,
    at: (&StateEventType, &str),
    content: &Map<String, Value>,
    seals: Option<Seals<'_>>,
    tries: &mut Tries,
) -> Result<Sent<()>, Failure> {
    let raw: Raw<AnyStateEventContent> = Raw::new(content)
        .map_err(|_unwritten| Failure::Refused)?
        .cast_unchecked();
    let mut unsealed = false;
    let mut held = None;
    let sent = tries
        .act(async {
            let sent = match seals {
                Some(seals) => send_state(room, at, raw, seals, Some(once())).await,
                None => send_plain_state(room, at, raw, Some(once()))
                    .await
                    .map_err(StateError::from),
            };
            let error = match sent {
                Ok(()) => return Ok(()),
                Err(StateError::HeldBack(why)) => {
                    held = Some(why);
                    return Err(matrix_sdk::Error::InsufficientData);
                }
                Err(StateError::Sdk(error)) => error,
            };
            unsealed = not_sent(&error);
            Err(error)
        })
        .await;
    if let Some(why) = held {
        return Err(why.into());
    }
    if unsealed {
        return Err(Failure::NotEncrypted);
    }
    sent
}

/// The client's room of `key`.
pub(super) fn room_of(client: &Client, keys: &Keys, key: RoomKey) -> Result<Room, Failure> {
    keys.room_id(key)
        .and_then(|id| client.get_room(&id))
        .ok_or(Failure::UnknownRoom)
}

/// The core's membership of ruma's; `None` for one it does not know.
pub(super) fn membership(state: &MembershipState) -> Option<Membership> {
    match state {
        MembershipState::Join => Some(Membership::Joined),
        MembershipState::Invite => Some(Membership::Invited),
        MembershipState::Knock => Some(Membership::Knocked),
        MembershipState::Leave => Some(Membership::Left),
        MembershipState::Ban => Some(Membership::Banned),
        _ => None,
    }
}

/// Whether an invitation to `room` shares its history first (MSC4268, D46):
/// what the SDK does unless nobody invited could read it, or nothing in the
/// room needs a key. Not knowing is taken for sharing.
pub(super) async fn shares_history(room: &Room) -> bool {
    use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
    if matches!(
        room.history_visibility_or_default(),
        HistoryVisibility::Joined | HistoryVisibility::Invited
    ) {
        return false;
    }
    !matches!(
        room.latest_encryption_state().await,
        Ok(EncryptionState::NotEncrypted)
    )
}

/// A person's membership of `room`, for this one person instead of the
/// whole list: from the homeserver before an act (`fresh`), since a sync
/// can leave a member's change out (B410), and from the store for a dry run
/// where the store has the list.
pub(super) async fn membership_of(
    client: &Client,
    room: &Room,
    user: &UserId,
    fresh: bool,
    stop: &mut Stop,
) -> Result<Option<Membership>, Failure> {
    if !fresh && room.are_members_synced() {
        return room
            .get_member_no_sync(user)
            .await
            .map(|member| member.and_then(|member| membership(member.membership())))
            .map_err(|_store| Failure::Unreadable);
    }
    let content = state(
        client,
        room,
        StateEventType::RoomMember,
        user.as_str(),
        stop,
    )
    .await?;
    Ok(content
        .as_ref()
        .and_then(|content| content.get("membership"))
        .and_then(Value::as_str)
        .and_then(|state| membership(&MembershipState::from(state))))
}

/// What a change of a room's state is for a read-only room (WA-1): the core
/// has one act for it, named after the first there was.
pub(super) const ROOM_CHANGE: wrong_account::Act = wrong_account::Act::SpaceEdit;

/// How a batch is carried out.
struct Run<'a> {
    client: &'a Client,
    keys: &'a Keys,
    read_only: &'a ReadOnly,
    reaches: &'a Reaches,
    batch: &'a Batch,
    dry: bool,
    stop: Stop,
    /// Who was invited.
    invited: Vec<Invited>,
}

impl Run<'_> {
    /// Keeps the account's turn while a step is judged and sent; a dry run
    /// sends nothing.
    async fn keep(&mut self) -> Result<Option<Kept>, Failure> {
        if self.dry {
            return Ok(None);
        }
        self.stop.keep().await.map(Some)
    }

    /// Whether the user keeps `room` read-only (D350), which holds back
    /// every act its members would see.
    async fn held_back(&self, room: RoomKey) -> Result<(), Failure> {
        let act = match self.batch.act {
            Act::Invite => wrong_account::Act::Invite,
            _ => ROOM_CHANGE,
        };
        Ok(self.read_only.check_room(act, room).await?)
    }

    /// What the user has to agree to first where `pair` is an invitation to
    /// another of their accounts (D821).
    fn asks_own(&self, pair: Pair) -> Result<Option<OwnAsked>, Failure> {
        if self.batch.act != Act::Invite {
            return Ok(None);
        }
        let user = self.keys.user_id(pair.user).ok_or(Failure::UnknownPerson)?;
        Ok(self
            .reaches
            .permit(self.client, &user, ReachStep::Invite, pair.own)
            .err())
    }

    /// The membership `pair` has now.
    async fn membership(&mut self, pair: Pair, room: &Room) -> Result<Option<Membership>, Failure> {
        let user = self.keys.user_id(pair.user).ok_or(Failure::UnknownPerson)?;
        // A room the account is not in tells it nobody's membership, and the
        // core refuses it on that alone (MO-2).
        if room.state() != RoomState::Joined {
            return Ok(None);
        }
        // Who asks to join is read from the homeserver, and the store may not
        // have heard of them (B410).
        let fresh = !self.dry || self.batch.answers;
        membership_of(self.client, room, &user, fresh, &mut self.stop).await
    }

    /// The core's answer for one pair, in a room whose standing is known.
    fn judge(
        &self,
        pair: Pair,
        membership: Option<Membership>,
        standing: &Standing,
    ) -> Result<ActStep, Failure> {
        let user = self.keys.user_id(pair.user).ok_or(Failure::UnknownPerson)?;
        let step = if self.batch.answers {
            answer_step
        } else {
            act_step
        };
        Ok(step(
            pair.room.0,
            pair.user.0,
            self.batch.act,
            standing.own(),
            standing.needs(),
            standing.person(&user, membership),
            Asked {
                agreed: pair.agreed,
                many: self.batch.pairs.len() > 1,
                pattern: self.batch.pattern,
                yes: self.batch.yes,
            },
        ))
    }

    /// Judges one pair and, unless this is a dry run, acts on it. After a
    /// pause it is judged again.
    async fn one(&mut self, at: usize, pair: Pair) -> Answer {
        let mut tries = Tries::new(&self.stop, vec![at]);
        loop {
            let kept = match self.keep().await {
                Ok(kept) => kept,
                Err(failure) => return Answer::Failed(failure),
            };
            let judged = async {
                self.held_back(pair.room).await?;
                // Before the homeserver is asked about the person.
                if let Some(asked) = self.asks_own(pair)? {
                    return Ok(Err(asked));
                }
                let room = room_of(self.client, self.keys, pair.room)?;
                let membership = self.membership(pair, &room).await?;
                let standing = Standing::held(&room).await?;
                Ok(Ok((self.judge(pair, membership, &standing)?, room)))
            }
            .await;
            let (permit, room) = match judged {
                Err(failure) => return Answer::Failed(failure),
                Ok(Err(asked)) => return Answer::AsksOwn(asked),
                Ok(Ok((ActStep::Refuse(refusal), _))) => return Answer::Refused(refusal),
                Ok(Ok((ActStep::Ask(question), _))) => return Answer::Asks(question),
                Ok(Ok((ActStep::Do(_), _))) if self.dry => return Answer::Ready,
                Ok(Ok((ActStep::Do(permit), room))) => (permit, room),
            };
            // Again right before it goes: the homeserver may have taken long,
            // and the person have become the user's own meanwhile.
            match self.asks_own(pair) {
                Ok(None) => {}
                Ok(Some(asked)) => return Answer::AsksOwn(asked),
                Err(failure) => return Answer::Failed(failure),
            }
            match self.send(permit, pair, &room, &mut tries).await {
                Ok(Sent::Got(())) => return Answer::Done,
                Ok(Sent::Paused) => drop(kept),
                Err(failure) => return Answer::Failed(failure),
            }
        }
    }

    /// Sends the one request `permit` allows, for the person it names
    /// (inventory row 52); an invitation that shares history and has a reason
    /// takes two (D463). `room` is the client's room of the pair judged.
    async fn send(
        &mut self,
        permit: ActPermit,
        pair: Pair,
        room: &Room,
        tries: &mut Tries,
    ) -> Result<Sent<()>, Failure> {
        let user = self
            .keys
            .user_id(UserKey(permit.user()))
            .ok_or(Failure::UnknownPerson)?;
        let id = self
            .keys
            .room_id(RoomKey(permit.room()))
            .ok_or(Failure::UnknownRoom)?;
        let given = self.batch.reason.as_ref();
        let reason = Reason::field(given);
        let client = self.client;
        match permit.act() {
            // The SDK's own, which first shares the history the room allows
            // (MSC4268, D46). It cannot be told to try once, so it is cut off
            // after a stop. It takes no reason, so the invitation goes out
            // once more with it: the server puts the newer in the place of
            // the first.
            Act::Invite if !self.batch.unshared && shares_history(room).await => {
                let shared = room.invite_user_by_id(&user);
                match tries.sdk(SHARE_WAITS, Box::pin(shared)).await? {
                    Sent::Paused => return Ok(Sent::Paused),
                    Sent::Got(Ok(())) => {}
                    // One of several requests failed. Only where the last
                    // one, the invitation, did not arrive is it known that
                    // nothing was done.
                    Sent::Got(Err(error)) => {
                        fault::failed("manage_room", &error);
                        match self.membership(pair, room).await {
                            Ok(Some(Membership::Invited | Membership::Joined)) => {}
                            Ok(_) => return Err(Failure::HistoryUnshared),
                            Err(_unread) => return Err(Failure::Unclear),
                        }
                    }
                }
                self.has_invited(pair);
                if given.is_some() {
                    self.say_why(pair, room, &user)
                        .await
                        .map_err(|_without| Failure::ReasonNotSent)?;
                }
                Ok(Sent::Got(()))
            }
            Act::Invite => {
                let request = invite_without_history(client, room, &user, given, Some(once()));
                let sent = tries
                    .act(async move { request.await.map_err(Into::into) })
                    .await?;
                if matches!(sent, Sent::Got(())) {
                    self.has_invited(pair);
                }
                Ok(sent)
            }
            Act::Remove => {
                let mut request = kick_user::v3::Request::new(id, user);
                request.reason = reason;
                let request = client.send(request).with_request_config(once());
                tries
                    .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
                    .await
            }
            Act::Ban => {
                let mut request = ban_user::v3::Request::new(id, user);
                request.reason = reason;
                let request = client.send(request).with_request_config(once());
                tries
                    .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
                    .await
            }
            Act::Unban => {
                let mut request = unban_user::v3::Request::new(id, user);
                request.reason = reason;
                let request = client.send(request).with_request_config(once());
                tries
                    .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
                    .await
            }
            // Written for a whole room at once, by `levels`.
            Act::SetLevel(_) => Err(Failure::Refused),
        }
    }

    fn has_invited(&mut self, pair: Pair) {
        self.invited.push(Invited {
            room: pair.room,
            user: pair.user,
        });
    }

    /// Sends the invitation of `pair`, which is out, once more with the
    /// batch's reason. After a pause it goes only where the invitation still
    /// stands: whoever declined it meanwhile is not invited again. It reports
    /// no step: the invitation is out whatever becomes of its reason.
    async fn say_why(&mut self, pair: Pair, room: &Room, user: &UserId) -> Result<(), Failure> {
        let mut tries = Tries::new(&self.stop, Vec::new());
        loop {
            let why = self.batch.reason.as_ref();
            let request = invite_without_history(self.client, room, user, why, Some(once()));
            let sent = tries
                .act(async move { request.await.map_err(Into::into) })
                .await?;
            if let Sent::Got(()) = sent {
                return Ok(());
            }
            self.held_back(pair.room).await?;
            if self.membership(pair, room).await? != Some(Membership::Invited) {
                return Err(Failure::Refused);
            }
        }
    }

    /// Sets the levels of everyone the batch names in one room with one
    /// event, so that no change is written over by the next. The levels are
    /// read from the homeserver last, just before they are written and in the
    /// same turn, and all
    /// is read again after a pause: a level somebody else changed meanwhile
    /// is not put back.
    async fn levels(&mut self, pairs: &[(usize, Pair)]) -> Vec<(usize, Answer)> {
        let mut tries = Tries::new(&self.stop, Vec::new());
        loop {
            match self.levels_once(pairs, &mut tries).await {
                Ok(Sent::Got(answers)) => return answers,
                Ok(Sent::Paused) => {}
                Err(failure) => {
                    return pairs
                        .iter()
                        .map(|(at, _)| (*at, Answer::Failed(failure)))
                        .collect();
                }
            }
        }
    }

    async fn levels_once(
        &mut self,
        pairs: &[(usize, Pair)],
        tries: &mut Tries,
    ) -> Result<Sent<Vec<(usize, Answer)>>, Failure> {
        let Some((_, first)) = pairs.first() else {
            return Ok(Sent::Got(Vec::new()));
        };
        let _kept = self.keep().await?;
        self.held_back(first.room).await?;
        let room = room_of(self.client, self.keys, first.room)?;
        let mut memberships = Vec::with_capacity(pairs.len());
        for (_, pair) in pairs {
            memberships.push(self.membership(*pair, &room).await);
        }
        // A room the account is not in does not answer; the core refuses it
        // (MO-1).
        let mut standing = if self.dry || room.state() != RoomState::Joined {
            Standing::held(&room).await?
        } else {
            Standing::fresh(self.client, &room, &mut self.stop).await?
        };
        let mut answers = Vec::with_capacity(pairs.len());
        let mut permits = Vec::new();
        for ((at, pair), membership) in pairs.iter().zip(memberships) {
            let step = membership.and_then(|held| self.judge(*pair, held, &standing));
            let answer = match step {
                Err(failure) => Answer::Failed(failure),
                Ok(ActStep::Refuse(refusal)) => Answer::Refused(refusal),
                Ok(ActStep::Ask(question)) => Answer::Asks(question),
                Ok(ActStep::Do(permit)) => {
                    permits.push((answers.len(), permit));
                    Answer::Ready
                }
            };
            answers.push((*at, answer));
        }
        if self.dry || permits.is_empty() {
            return Ok(Sent::Got(answers));
        }
        tries.places = permits
            .iter()
            .filter_map(|(n, _)| answers.get(*n).map(|(at, _)| *at))
            .collect();
        for (_, permit) in &permits {
            if let Act::SetLevel(level) = permit.act()
                && let Some(user) = self.keys.user_id(UserKey(permit.user()))
            {
                standing.set_level(&user, level);
            }
        }
        let written = write_state(
            &room,
            StateEventType::RoomPowerLevels,
            &standing.content,
            None,
            tries,
        )
        .await;
        let answer = match written {
            Ok(Sent::Got(())) => Answer::Done,
            Ok(Sent::Paused) => return Ok(Sent::Paused),
            Err(failure) => Answer::Failed(failure),
        };
        for (at, _) in permits {
            if let Some((_, held)) = answers.get_mut(at) {
                *held = answer;
            }
        }
        Ok(Sent::Got(answers))
    }
}

/// The pairs of a list by room, in the order the rooms first come.
fn by_room(pairs: &[Pair]) -> Vec<Vec<(usize, Pair)>> {
    let mut rooms: Vec<Vec<(usize, Pair)>> = Vec::new();
    let mut place: HashMap<RoomKey, usize> = HashMap::new();
    for (at, pair) in pairs.iter().enumerate() {
        let room = *place.entry(pair.room).or_insert_with(|| {
            rooms.push(Vec::new());
            rooms.len() - 1
        });
        if let Some(held) = rooms.get_mut(room) {
            held.push((at, *pair));
        }
    }
    rooms
}

/// Carries out a batch and answers each pair once. A dry run sends no act.
pub async fn run_batch(
    client: &Client,
    keys: &Keys,
    (read_only, reaches): (&ReadOnly, &Reaches),
    batch: &Batch,
    dry: bool,
    stop: Stop,
    answers: &mpsc::UnboundedSender<(usize, Answer)>,
) {
    let of = (client, keys, read_only, reaches);
    let _invited = run_told(of, batch, dry, stop, answers, None).await;
}

/// As [`run_batch`], tells `ahead` of the invitations that are out, and says
/// who was invited.
pub(super) async fn run_told(
    (client, keys, read_only, reaches): (&Client, &Keys, &ReadOnly, &Reaches),
    batch: &Batch,
    dry: bool,
    stop: Stop,
    answers: &mpsc::UnboundedSender<(usize, Answer)>,
    ahead: Option<&AheadNotes>,
) -> Vec<Invited> {
    let told = Invitations::new(batch, ahead.filter(|_| !dry));
    let mut run = Run {
        client,
        keys,
        read_only,
        reaches,
        batch,
        dry,
        stop,
        invited: Vec::new(),
    };
    let say = |at: usize, answer: Answer| {
        if !dry {
            log_events::ended!(
                !answer.broke(), info | warn,
                name: log_events::ACCOUNT_PERSON_MODERATED,
                act = act_name(batch.act),
                outcome = answer.name()
            );
        }
        if let Some(pair) = batch.pairs.get(at) {
            told.answered(*pair, answer);
        }
        let _gone = answers.send((at, answer));
    };
    if let Act::SetLevel(_) = batch.act {
        for pairs in by_room(&batch.pairs) {
            for (at, answer) in run.levels(&pairs).await {
                say(at, answer);
            }
        }
    } else {
        for (at, pair) in batch.pairs.iter().enumerate() {
            let answer = if run.stop.asked() {
                Answer::Failed(Failure::Stopped)
            } else {
                run.one(at, *pair).await
            };
            say(at, answer);
        }
    }
    told.over();
    run.invited
}

/// Tells the account's notes of the invitations of one batch that are out:
/// what a space's shares ahead goes after them (D1104).
struct Invitations<'a> {
    batch: &'a Batch,
    notes: Option<&'a AheadNotes>,
    /// Tells this batch from every other of the run.
    number: u64,
}

impl<'a> Invitations<'a> {
    fn new(batch: &'a Batch, notes: Option<&'a AheadNotes>) -> Self {
        static BATCHES: AtomicU64 = AtomicU64::new(0);
        Self {
            batch,
            notes: notes.filter(|_| batch.act == Act::Invite),
            number: BATCHES.fetch_add(1, Ordering::Relaxed),
        }
    }

    fn answered(&self, pair: Pair, answer: Answer) {
        // Without its reason an invitation is out all the same.
        let out = matches!(
            answer,
            Answer::Done | Answer::Failed(Failure::ReasonNotSent)
        );
        let Some(notes) = self.notes.filter(|_| out) else {
            return;
        };
        let chosen = self
            .batch
            .ahead
            .iter()
            .find(|choice| choice.space == pair.room);
        notes.tell(match chosen {
            Some(choice) => AheadNote::Invited {
                batch: self.number,
                person: pair.user,
                choice: Arc::clone(choice),
            },
            None if self.batch.unshared => return,
            None => AheadNote::RoomInvited {
                room: pair.room,
                person: pair.user,
            },
        });
    }

    fn over(&self) {
        if let Some(notes) = self.notes {
            notes.tell(AheadNote::BatchOver { batch: self.number });
        }
    }
}

/// Rooms to be read again after a change ([`Moderation::again`]).
struct ReadAgain {
    followed: Vec<room_admin::Reader>,
    pages: Vec<mpsc::UnboundedSender<Again>>,
    rooms: Vec<RoomKey>,
}

impl ReadAgain {
    fn read(self) {
        for reader in self.followed {
            reader.read_again();
        }
        for page in self.pages {
            for room in &self.rooms {
                let _closed = page.send(Again::Asked(*room));
            }
        }
    }
}

/// The account's moderation: its followed rooms, and what is under way.
pub struct Moderation {
    client: Client,
    acct: AcctId,
    keys: Keys,
    reaches: Reaches,
    read_only: ReadOnly,
    /// What decodes a HEIC or AVIF file given as the account's picture.
    pictures: Pictures,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    turns: Turns,
    ahead: Option<AheadNotes>,
    rooms: HashMap<RoomKey, room_admin::Followed>,
    /// What has a page for several rooms read one of them again.
    pages: Vec<mpsc::UnboundedSender<Again>>,
    tasks: Vec<JoinHandle<()>>,
}

impl Moderation {
    /// Nothing followed and nothing under way.
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        (read_only, reaches): (ReadOnly, Reaches),
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
        turns: Turns,
    ) -> Self {
        Self {
            client,
            acct,
            keys,
            reaches,
            read_only,
            pictures: Pictures::new(Decoder::default()),
            events,
            busy,
            turns,
            ahead: None,
            rooms: HashMap::new(),
            pages: Vec::new(),
            tasks: Vec::new(),
        }
    }

    /// The same with the account's way to the decoder of pictures.
    #[must_use]
    pub fn decoding(mut self, pictures: Pictures) -> Self {
        self.pictures = pictures;
        self
    }

    /// With whom to tell of invitations.
    #[must_use]
    pub(super) fn with_ahead(mut self, ahead: AheadNotes) -> Self {
        self.ahead = Some(ahead);
        self
    }

    /// Carries out a command. What asks the homeserver runs on a task of its
    /// own, so the account's other commands do not wait for it.
    pub fn command(&mut self, command: ModerationCommand) {
        match command {
            ModerationCommand::Person { id, done } => {
                let person = UserId::parse(id.trim()).ok();
                let _gone = done.send(person.map(|user| self.keys.user(&user)));
            }
            ModerationCommand::Plan {
                batch,
                stop,
                answers,
            } => self.batch(batch, true, stop, answers),
            ModerationCommand::Act {
                batch,
                stop,
                answers,
            } => self.batch(batch, false, stop, answers),
            ModerationCommand::FindMessages { search, stop, told } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let gate = self.read_only.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    deleting::run_search(&client, &keys, &gate, &search, stop, &told).await;
                });
            }
            ModerationCommand::FindArrivals { search, stop, done } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    let _gone = done.send(newcomers::run(&client, &keys, &search, stop).await);
                });
            }
            ModerationCommand::ReadHistory { log, stop, done } => {
                let (client, keys) = (self.client.clone(), self.keys.clone());
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    let _gone = done.send(moderation_log::read(&client, &keys, log, stop).await);
                });
            }
            ModerationCommand::DeleteMessages {
                batch,
                stop,
                answers,
            } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let gate = self.read_only.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    deleting::run_batch(&client, &keys, &gate, &batch, stop, &answers).await;
                });
            }
            ModerationCommand::Own {
                room,
                change,
                stop,
                done,
            } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let gate = self.read_only.clone();
                let pictures = self.pictures.clone();
                let acct = self.acct;
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    let changing =
                        change_own(&client, &keys, &gate, &pictures, acct, room, change, stop);
                    let came = changing.await;
                    let _gone = done.send(came);
                });
            }
            ModerationCommand::Rights { room, done } => {
                let found = self
                    .keys
                    .room_id(room)
                    .and_then(|id| self.client.get_room(&id));
                self.spawn(async move {
                    let read = match found {
                        Some(found) => rights(&found).await,
                        None => None,
                    };
                    let _gone = done.send(read);
                });
            }
            ModerationCommand::Follow { room } => {
                let busy = self.busy.raise();
                if let Some(followed) = self.rooms.get(&room)
                    && followed.read_again(Some(busy))
                {
                    return;
                }
                self.unfollow(room);
                let followed =
                    room_admin::follow(&self.client, &self.keys, &self.events, &self.busy, room);
                if let Some(followed) = followed {
                    self.rooms.insert(room, followed);
                }
            }
            ModerationCommand::Unfollow { room } => self.unfollow(room),
            ModerationCommand::ResendState { room, stop, done } => {
                let parts = self.resend_parts();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    let _gone = done.send(parts.asked(room, &stop).await);
                });
            }
            ModerationCommand::CleanPicture { bytes, done } => {
                let (pictures, acct) = (self.pictures.clone(), self.acct);
                self.spawn(async move {
                    let cleaned = room_picture::clean(&pictures, acct, bytes).await;
                    let _gone = done.send(cleaned);
                });
            }
            ModerationCommand::Edit {
                changes,
                dry,
                stop,
                answers,
            } => {
                let again = self.again(changes.iter().map(|change| change.room).collect());
                let client = self.client.clone();
                let keys = self.keys.clone();
                let gate = self.read_only.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    room_admin::run_edits(&client, &keys, &gate, &changes, dry, stop, &answers)
                        .await;
                    // Whether a room is in the public list comes with no
                    // event, so a followed room is read again.
                    if !dry {
                        again.read();
                    }
                });
            }
            ModerationCommand::LookUpgrade { room, stop, done } => {
                let (client, keys) = (self.client.clone(), self.keys.clone());
                let mut stop = stop.at(&self.turns);
                self.spawn(async move {
                    let read = room_upgrade::look(&client, &keys, room, &mut stop).await;
                    let _gone = done.send(read);
                });
            }
            ModerationCommand::Upgrade {
                upgrade,
                stop,
                answers,
            } => {
                let again = self.again(vec![upgrade.room]);
                let parts = self.resend_parts();
                let reaches = self.reaches.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    let with = room_upgrade::With {
                        client: &parts.client,
                        keys: &parts.keys,
                        read_only: &parts.read_only,
                        reaches: &reaches,
                    };
                    let invited = with.run(upgrade, stop, &answers).await;
                    // The upgrade has ended for the user.
                    drop(answers);
                    again.read();
                    parts.invited(&invited).await;
                });
            }
            ModerationCommand::FollowSeveral {
                rooms,
                names,
                answers,
            } => {
                let (again, wanted) = mpsc::unbounded_channel();
                self.pages.retain(|page| !page.is_closed());
                self.pages.push(again.clone());
                let page = several_rooms::Page {
                    client: self.client.clone(),
                    keys: self.keys.clone(),
                    names,
                    rooms,
                    busy: self.busy.clone(),
                    turns: self.turns.clone(),
                    answers,
                };
                let first = self.busy.raise();
                self.tasks.retain(|task| !task.is_finished());
                self.tasks.push(tokio::spawn(
                    page.follow(first, again, wanted).in_current_span(),
                ));
            }
            ModerationCommand::EditSeveral {
                rooms,
                names,
                stop,
                answers,
            } => {
                let again = self.again(
                    rooms
                        .iter()
                        .map(|run| RoomKey(run.changes.room()))
                        .collect(),
                );
                let client = self.client.clone();
                let keys = self.keys.clone();
                let gate = self.read_only.clone();
                let stop = stop.at(&self.turns);
                self.spawn(async move {
                    several_rooms::run_several(&client, &keys, &gate, &names, rooms, stop, answers)
                        .await;
                    again.read();
                });
            }
        }
    }

    /// What reads `rooms` again, once they were changed from here, wherever
    /// they are shown.
    fn again(&self, rooms: Vec<RoomKey>) -> ReadAgain {
        ReadAgain {
            followed: self
                .rooms
                .iter()
                .filter(|(room, _)| rooms.contains(room))
                .map(|(_, followed)| followed.reader())
                .collect(),
            pages: self.pages.clone(),
            rooms,
        }
    }

    fn batch(
        &mut self,
        batch: Batch,
        dry: bool,
        stop: Stop,
        answers: mpsc::UnboundedSender<(usize, Answer)>,
    ) {
        let parts = self.resend_parts();
        let stop = stop.at(&self.turns);
        let ahead = self.ahead.clone();
        let reaches = self.reaches.clone();
        self.spawn(async move {
            let of = (&parts.client, &parts.keys, &parts.read_only, &reaches);
            let invited = run_told(of, &batch, dry, stop, &answers, ahead.as_ref()).await;
            // The batch has ended for the user.
            drop(answers);
            parts.invited(&invited).await;
        });
    }

    /// Has `work` steer by the account's turns, on a task of its own that
    /// ends with the account: another module's list of requests.
    pub(super) fn begin<F: Future<Output = ()> + Send + 'static>(
        &mut self,
        stop: Stop,
        work: impl FnOnce(Stop) -> F,
    ) {
        let work = work(stop.at(&self.turns));
        self.spawn(work);
    }

    /// What it takes to send the encrypted state of a room again.
    pub(super) fn resend_parts(&self) -> resend_state::Parts {
        resend_state::Parts {
            client: self.client.clone(),
            keys: self.keys.clone(),
            read_only: self.read_only.clone(),
            turns: self.turns.clone(),
            events: self.events.clone(),
        }
    }

    /// Does for somebody who was invited elsewhere what follows an invitation
    /// (D1094).
    pub(super) fn has_invited(&mut self, invited: Invited) {
        let parts = self.resend_parts();
        self.spawn(async move { parts.invited(&[invited]).await });
    }

    fn spawn(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                work.await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    fn unfollow(&mut self, room: RoomKey) {
        if let Some(followed) = self.rooms.remove(&room) {
            followed.end(&self.client);
        }
    }

    /// Stops following every room and ends what is under way.
    pub fn stop(&mut self) {
        for (_, followed) in self.rooms.drain() {
            followed.end(&self.client);
        }
        for task in self.tasks.drain(..) {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::error::LimitExceededErrorData;

    use super::*;

    /// Only a clear answer says that nothing was done.
    #[test]
    fn a_fault_of_the_server_is_unclear() {
        let limit = ErrorKind::LimitExceeded(LimitExceededErrorData::new());
        assert_eq!(failed(None, false), Failure::Unclear);
        assert_eq!(failed(Some(&ErrorKind::Unknown), true), Failure::Unclear);
        assert_eq!(
            failed(Some(&ErrorKind::Forbidden), false),
            Failure::NotAllowed
        );
        assert_eq!(failed(Some(&limit), false), Failure::TooManyTries);
    }

    /// Rooms keep the order of the list, and each pair its place.
    #[test]
    fn pairs_are_grouped_by_room() {
        let pair = |room, user| Pair {
            room: RoomKey(room),
            user: UserKey(user),
            agreed: None,
            own: None,
        };
        let grouped = by_room(&[pair(2, 1), pair(1, 1), pair(2, 3)]);
        assert_eq!(
            grouped,
            [
                vec![(0, pair(2, 1)), (2, pair(2, 3))],
                vec![(1, pair(1, 1))]
            ]
        );
    }
}
