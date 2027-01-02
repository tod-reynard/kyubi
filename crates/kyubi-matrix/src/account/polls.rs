// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Polls in the account actor: the related events of each poll a room's
//! timeline shows, and creating, answering and ending polls
//! ([features-and-mscs.md, Limits of the module path](../../../docs/features-and-mscs.md#limits-of-the-module-path);
//! MSC3381).
//!
//! matrix-sdk-ui 0.20 aggregates only unstable polls, takes the first end
//! event it sees whoever sent it, and keeps the responses it aggregated
//! private: its `PollState::results` is ruma's tally, not the core's. So
//! the actor keeps a poll's related events itself, for both identifier
//! sets, as the module-side aggregation of the design: it back-fills them
//! with `Room::relations` (which decrypts) when a poll row first shows,
//! and adds each new one from a room event handler. What it keeps is
//! plain data with interned users, [`PollRelations`], which rides on the
//! poll's [`TimelineRow`]; the polls module converts it into
//! `kyubi_core::poll`'s inputs and asks `tally`, `may_end` and
//! `results_visible` (D15, PL-1 to PL-12). Nothing here counts a vote.
//!
//! A vote's ballot is the core's too (`vote_ballot`, D67, PL-18 and
//! PL-19): the actor passes where a poll's back-fill stands and the
//! account's own responses that are still on their way. It notes each
//! response when the room's send queue takes it, and each one the queue
//! still holds from an earlier run when it starts to watch the room's
//! queue. It drops a note when the queue reports the response cancelled,
//! or once the response's echo is among the events held: the event the
//! queue says the server made of it, or an event that carries the note's
//! transaction in its `unsigned` part, which the server adds for the
//! device that sent it. A report of the queue that comes before the note
//! it is for is kept, a bounded few per room, for the note to find.
//!
//! Where a poll's back-fill stands is the core's `BackfillWatch` (PL-20 to
//! PL-25), one for each poll the actor keeps. The aggregator steps it when
//! a back-fill ends, arms one timer for each wait the core gives and steps
//! it when the timer fires; the vote path steps it on each toggle. A watch
//! carries a tag no other watch of the store had, and every back-fill and
//! timer carries the tag of the watch it was started for: a report whose
//! tag is not its poll's watch's any more is dropped, and the room's
//! back-fills and timers are stopped when its polls are dropped.
//!
//! The actor knows no module. The polls module's account hook sends
//! [`PollCommand::Room`] with its resolution for a room, and the actor
//! keeps poll relations only for rooms where that resolution is active:
//! a room where the module is off makes no `/relations` request. The names
//! a send uses ([`PollNames`]) are the core's `identifier_use` answer,
//! carried in each command.
//!
//! This file is SDK glue and wire parsing (D18). Event IDs and user IDs
//! never leave it; answers and the question are message content and are
//! never logged.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use kyubi_core::attachment::{Generated, generated_text};
use kyubi_core::gate::SyncPhase;
use kyubi_core::poll::{
    Backfill, BackfillWatch, BallotRefusal, DraftFault, RetryWait, ReturnWait, VoteRefusal,
    check_poll_draft,
};
use kyubi_core::send::SendPermit;
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::room::{IncludeRelations, RelationsOptions};
use matrix_sdk::ruma::api::Direction;
use matrix_sdk::ruma::events::message::TextContentBlock;
use matrix_sdk::ruma::events::poll::end::PollEndEventContent;
use matrix_sdk::ruma::events::poll::response::PollResponseEventContent;
use matrix_sdk::ruma::events::poll::start::{
    PollAnswer, PollAnswers, PollContentBlock, PollKind, PollStartEventContent,
};
use matrix_sdk::ruma::events::poll::unstable_end::UnstablePollEndEventContent;
use matrix_sdk::ruma::events::poll::unstable_response::UnstablePollResponseEventContent;
use matrix_sdk::ruma::events::poll::unstable_start::{
    NewUnstablePollStartEventContent, UnstablePollAnswer, UnstablePollAnswers,
    UnstablePollStartContentBlock, UnstablePollStartEventContent,
};
use matrix_sdk::ruma::events::relation::RelationType;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevels;
use matrix_sdk::ruma::events::{AnyMessageLikeEventContent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, RoomId, TransactionId, UInt, UserId,
};
use matrix_sdk::send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate};
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::{Timeline, TimelineItem};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{SendError, StateCell};
use super::poll_start::{AnswerRef, ballot, parse_start};
use super::rows::{ContentKind, Keys, RoomKey, RowContent, RowKey, TimelineRow, UserKey};
use super::send_as::{SendAs, Target};
use super::threads::ThreadKey;
use crate::fault;
use crate::log_events;

/// The stable start type, which matrix-sdk-ui keeps as `Other`.
pub const STABLE_START: &str = "m.poll.start";
/// The unstable start type, which matrix-sdk-ui shows as a poll.
pub const UNSTABLE_START: &str = "org.matrix.msc3381.poll.start";
const STABLE_RESPONSE: &str = "m.poll.response";
const UNSTABLE_RESPONSE: &str = "org.matrix.msc3381.poll.response";
const STABLE_END: &str = "m.poll.end";
const UNSTABLE_END: &str = "org.matrix.msc3381.poll.end";

/// Which identifier set a poll send uses: the core's `identifier_use`
/// answer (`NameSet`) for the module's resolution, converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollNames {
    /// `m.poll.*`.
    Stable,
    /// `org.matrix.msc3381.poll.*`.
    Unstable,
}

/// Whether a new poll's results show while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewPollKind {
    /// `m.poll.disclosed`.
    Disclosed,
    /// `m.poll.undisclosed`.
    Undisclosed,
}

/// A response to a poll, as plain data.
#[derive(Clone, PartialEq, Eq)]
pub struct ResponseFacts {
    /// Its sender.
    pub sender: UserKey,
    /// Its `origin_server_ts`.
    pub ts: u64,
    /// The answer IDs it selects, in its order.
    pub answers: Vec<String>,
}

impl std::fmt::Debug for ResponseFacts {
    /// Without the answers, which are message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResponseFacts")
            .field("sender", &self.sender)
            .field("ts", &self.ts)
            .field("selections", &self.answers.len())
            .finish()
    }
}

/// An event that asks to end a poll, as plain data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndFacts {
    /// Its sender.
    pub sender: UserKey,
    /// Its `origin_server_ts`.
    pub ts: u64,
    /// Whether the sender may redact other users' events in the room now,
    /// by the room's power levels (ruma's `user_can_redact_event_of_other`
    /// over the SDK's `Room::power_levels`, which counts a version 12
    /// room's creators).
    pub can_redact: bool,
}

/// What the actor knows of a poll's related events, in the order it
/// learnt them. It rides on the poll's row ([`TimelineRow::poll`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollRelations {
    /// The responses, each once, none redacted.
    pub responses: Vec<ResponseFacts>,
    /// The end events, each once, none redacted.
    pub ends: Vec<EndFacts>,
    /// The account's own user.
    pub own: Option<UserKey>,
    /// Whether the account's own user may redact other users' events in
    /// the room now.
    pub own_can_redact: bool,
    /// Whether a back-fill from `/relations` brought every page (the poll's
    /// watch stands complete); until one does, older related events may
    /// be missing.
    pub complete: bool,
}

/// A poll command from the UI.
#[derive(Debug)]
pub enum PollCommand {
    /// The polls module's resolution for a room: keep the relations of its
    /// polls while `active`, and drop them when not.
    Room {
        /// The room.
        room: RoomKey,
        /// Whether the module is active there.
        active: bool,
    },
    /// Start a poll in a room through its open timeline. This and the
    /// other sends go through the send-as check first (`super::send_as`).
    Create {
        /// The panel's account, and the user's confirmation.
        send_as: SendAs,
        /// The room; its timeline must be open.
        room: RoomKey,
        /// The identifier set to send.
        names: PollNames,
        /// The question.
        question: String,
        /// The answers' texts, in order. Each gets a random ID (ruma's
        /// `TransactionId`), so no ID shows an answer's position.
        answers: Vec<String>,
        /// Whether results show while it is open.
        kind: NewPollKind,
        /// How many answers one user may select.
        max_selections: u64,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), PollError>>,
    },
    /// Toggle an answer of a poll a row of the room's open timeline, or of
    /// one of its open thread timelines, shows: the ballot sent is the
    /// core's `vote_ballot` over the events held and the account's own
    /// responses still on their way (PL-13 to PL-19, D67).
    Respond {
        /// The panel's account, and the user's confirmation.
        send_as: SendAs,
        /// The context of the panel the poll's row was selected in.
        target: Target,
        /// The room; its timeline must be open.
        room: RoomKey,
        /// The thread whose open timeline shows the row, or `None` for the
        /// room's live timeline.
        thread: Option<ThreadKey>,
        /// The poll's row.
        row: RowKey,
        /// The identifier set to send.
        names: PollNames,
        /// The answer toggled.
        answer: AnswerRef,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), PollError>>,
    },
    /// End a poll a row of the room's open timeline shows. Whether the user
    /// may is the core's `may_end`, which the module asked first.
    End {
        /// The panel's account, and the user's confirmation.
        send_as: SendAs,
        /// The context of the panel the poll's row was selected in.
        target: Target,
        /// The room; its timeline must be open.
        room: RoomKey,
        /// The thread whose open timeline shows the row, or `None` for the
        /// room's live timeline.
        thread: Option<ThreadKey>,
        /// The poll's row.
        row: RowKey,
        /// The identifier set to send.
        names: PollNames,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), PollError>>,
    },
}

impl PollCommand {
    /// The room the command acts in.
    pub fn room(&self) -> RoomKey {
        match self {
            Self::Room { room, .. }
            | Self::Create { room, .. }
            | Self::Respond { room, .. }
            | Self::End { room, .. } => *room,
        }
    }

    /// The thread whose open timeline shows the command's row, or `None`
    /// for the room's live timeline.
    pub fn thread(&self) -> Option<ThreadKey> {
        match self {
            Self::Respond { thread, .. } | Self::End { thread, .. } => *thread,
            Self::Room { .. } | Self::Create { .. } => None,
        }
    }

    /// What the send-as check reads of a command that sends: its account,
    /// its room and, for a response or an end, its relation's context.
    /// `None` for [`Self::Room`], which sends nothing.
    pub fn send_check(&self) -> Option<(SendAs, RoomKey, Option<Target>)> {
        match self {
            Self::Room { .. } => None,
            Self::Create { send_as, room, .. } => Some((*send_as, *room, None)),
            Self::Respond {
                send_as,
                target,
                room,
                ..
            }
            | Self::End {
                send_as,
                target,
                room,
                ..
            } => Some((*send_as, *room, Some(*target))),
        }
    }

    /// Answers a sending command the send-as check gave no permit.
    pub fn refuse(self, refusal: SendError) {
        let (command, done) = match self {
            Self::Room { .. } => return,
            Self::Create { done, .. } => ("create", done),
            Self::Respond { done, .. } => ("respond", done),
            Self::End { done, .. } => ("end", done),
        };
        let _answered = done.send(logged(command, Err(PollError::SendAs(refusal))));
    }
}

/// Why a poll command did nothing. The messages name no identifier.
#[derive(Debug, thiserror::Error)]
pub enum PollError {
    /// The room's timeline is not open.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The row is not a sent poll in the open timeline.
    #[error("the row is not a sent poll")]
    NoSuchPoll,
    /// The account may not end the poll: it is not the creator and may not
    /// redact other users' events (the core's `may_end`, PL-1).
    #[error("only the poll's creator or a moderator may end it")]
    NotAllowed,
    /// The core refused the draft (`check_poll_draft`, PL-17): a poll
    /// needs a question, 1 to 20 answers none of which is blank, and a
    /// number of selections from 1 to the number of its answers.
    #[error("{}", draft_text(.0))]
    Draft(DraftFault),
    /// The core sends no ballot for the toggle (`next_ballot`, PL-15): the
    /// poll is closed, has no such answer, or the account's ballot is
    /// full.
    #[error("{}", ballot_text(.0))]
    Ballot(BallotRefusal),
    /// The poll's responses are still being loaded, so the account's
    /// ballot cannot be read yet (the core's `vote_ballot`, PL-18).
    #[error("the poll's responses are still loading")]
    NotLoaded,
    /// The poll's earlier responses could not be loaded, so an answer the
    /// account gave before may be missing from its ballot: no vote is sent
    /// (the core's `vote_ballot`, PL-18, D67).
    #[error("the poll's earlier responses could not be loaded, so a vote could drop an answer")]
    Incomplete,
    /// ruma refused the answers: a poll has 1 to 20.
    #[error("a poll needs 1 to 20 answers")]
    Answers,
    /// The send queue refused the event.
    #[error("the event could not be queued")]
    Queue,
    /// The send-as check gave no permit for the send
    /// ([`super::send_as`]): it was refused, or `writing.composer.confirm_send`
    /// asks the user first ([`SendError::ConfirmSend`]).
    #[error(transparent)]
    SendAs(SendError),
    /// The send reached the poll path without the send-as check's permit;
    /// only the actor asks for one.
    #[error("the send was not checked")]
    NoPermit,
    /// The actor has stopped.
    #[error("the account is not connected")]
    Gone,
}

impl PollError {
    fn reason(&self) -> &'static str {
        match self {
            Self::NotOpen => "not_open",
            Self::NoSuchPoll => "no_such_poll",
            Self::NotAllowed => "not_allowed",
            Self::Draft(fault) => match fault {
                DraftFault::NoQuestion => "no_question",
                DraftFault::NoAnswers => "no_answers",
                DraftFault::TooManyAnswers => "too_many_answers",
                DraftFault::BlankAnswer => "blank_answer",
                DraftFault::NoSelections => "no_selections",
                DraftFault::TooManySelections => "too_many_selections",
            },
            Self::Ballot(refusal) => match refusal {
                BallotRefusal::Closed => "ballot_closed",
                BallotRefusal::UnknownAnswer => "ballot_unknown_answer",
                BallotRefusal::Full => "ballot_full",
            },
            Self::NotLoaded => "not_loaded",
            Self::Incomplete => "incomplete",
            Self::Answers => "answers",
            Self::Queue => "queue",
            Self::SendAs(_) => "send_as",
            Self::NoPermit => "no_permit",
            Self::Gone => "gone",
        }
    }
}

/// What the user is told about a draft the core refused: a fixed sentence
/// for each fault, never the draft's text. The polls module's `/poll`
/// command refuses with it too.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "thiserror hands the variant's field by reference"
)]
pub fn draft_text(fault: &DraftFault) -> &'static str {
    match fault {
        DraftFault::NoQuestion => "a poll needs a question",
        DraftFault::NoAnswers | DraftFault::TooManyAnswers => "a poll needs 1 to 20 answers",
        DraftFault::BlankAnswer => "a poll's answers must not be blank",
        DraftFault::NoSelections | DraftFault::TooManySelections => {
            "a poll lets a user select from 1 to as many answers as it has"
        }
    }
}

/// What the user is told about a toggle the core sends no ballot for.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "thiserror hands the variant's field by reference"
)]
fn ballot_text(refusal: &BallotRefusal) -> &'static str {
    match refusal {
        BallotRefusal::Closed => "the poll has ended",
        BallotRefusal::UnknownAnswer => "the poll has no such answer",
        BallotRefusal::Full => "you have selected as many answers as the poll allows",
    }
}

/// A related event of a poll, parsed from its JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Related {
    /// A response, with the answer IDs it selects.
    Response {
        /// The poll's start event.
        poll: OwnedEventId,
        /// The answer IDs.
        answers: Vec<String>,
    },
    /// An end event.
    End {
        /// The poll's start event.
        poll: OwnedEventId,
    },
    /// A redaction, of any event.
    Redaction {
        /// The redacted event.
        redacts: OwnedEventId,
    },
}

/// A related event with its envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RelatedEvent {
    pub(crate) id: OwnedEventId,
    pub(crate) sender: OwnedUserId,
    pub(crate) ts: u64,
    /// The transaction in the event's `unsigned` part, which the server
    /// adds for the device that sent the event.
    pub(crate) txn: Option<OwnedTransactionId>,
    pub(crate) related: Related,
}

/// The event a reference relation points to.
fn reference(content: &serde_json::Value) -> Option<OwnedEventId> {
    let relates = content.get("m.relates_to")?;
    if relates.get("rel_type")?.as_str()? != "m.reference" {
        return None;
    }
    OwnedEventId::try_from(relates.get("event_id")?.as_str()?).ok()
}

/// A list of strings, or `None` when it is not one.
fn strings(value: &serde_json::Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The poll a response of type `kind` answers and the answer IDs it
/// selects, from its content, under either name. `None` for another type,
/// for content without a reference relation, and for selections that are
/// not a list of strings (which ruma also refuses).
fn response_content(
    kind: &str,
    content: &serde_json::Value,
) -> Option<(OwnedEventId, Vec<String>)> {
    let selections = match kind {
        STABLE_RESPONSE => content.get("m.selections")?,
        UNSTABLE_RESPONSE => content.get(UNSTABLE_RESPONSE)?.get("answers")?,
        _ => return None,
    };
    Some((reference(content)?, strings(selections)?))
}

/// Parses an event that may relate to a poll: a response or an end under
/// either name, with a reference relation, or a redaction. Anything else,
/// or a response whose selections are not a list of strings (which ruma
/// also refuses), is `None`.
pub(crate) fn parse_related(json: &str) -> Option<RelatedEvent> {
    let event: serde_json::Value = serde_json::from_str(json).ok()?;
    let id = OwnedEventId::try_from(event.get("event_id")?.as_str()?).ok()?;
    let sender = OwnedUserId::try_from(event.get("sender")?.as_str()?).ok()?;
    let ts = event.get("origin_server_ts")?.as_u64()?;
    let txn = event
        .get("unsigned")
        .and_then(|unsigned| unsigned.get("transaction_id"))
        .and_then(serde_json::Value::as_str)
        .map(OwnedTransactionId::from);
    let content = event.get("content")?;
    let related = match event.get("type")?.as_str()? {
        kind @ (STABLE_RESPONSE | UNSTABLE_RESPONSE) => {
            let (poll, answers) = response_content(kind, content)?;
            Related::Response { poll, answers }
        }
        STABLE_END | UNSTABLE_END => Related::End {
            poll: reference(content)?,
        },
        "m.room.redaction" => {
            let redacts = event
                .get("redacts")
                .or_else(|| content.get("redacts"))?
                .as_str()?;
            Related::Redaction {
                redacts: OwnedEventId::try_from(redacts).ok()?,
            }
        }
        _ => return None,
    };
    Some(RelatedEvent {
        id,
        sender,
        ts,
        txn,
        related,
    })
}

/// A response of the account's own that the room's send queue holds, as
/// [`RoomSendQueue::subscribe`](matrix_sdk::send_queue::RoomSendQueue::subscribe)
/// hands it over: the poll it answers and its selections, under the
/// transaction it was queued under. `None` for anything else the queue
/// holds.
fn held_response(echo: &LocalEcho) -> Option<Queued> {
    let LocalEchoContent::Event {
        serialized_event, ..
    } = &echo.content
    else {
        return None;
    };
    let (raw, kind) = serialized_event.raw();
    let content: serde_json::Value = serde_json::from_str(raw.json().get()).ok()?;
    let (poll, answers) = response_content(kind, &content)?;
    Some(Queued {
        poll,
        txn: echo.transaction_id.clone(),
        event: None,
        answers,
    })
}

/// Whether a row shows a poll's start, under either name.
pub fn is_poll_start(content: &RowContent) -> bool {
    match content {
        RowContent::Typed {
            kind: ContentKind::Poll,
        } => true,
        RowContent::OtherMessageLike { event_type } => is_poll_start_type(event_type),
        _ => false,
    }
}

/// Whether an event type is a poll's start, under either name.
pub(crate) fn is_poll_start_type(event_type: &str) -> bool {
    event_type == STABLE_START || event_type == UNSTABLE_START
}

/// One related event a poll keeps.
#[derive(Clone)]
enum Kept {
    Response { answers: Vec<String> },
    End,
}

/// A related event a poll keeps, with its envelope.
struct KeptEvent {
    id: OwnedEventId,
    sender: OwnedUserId,
    ts: u64,
    /// The transaction in its `unsigned` part, for an event this device
    /// sent.
    txn: Option<OwnedTransactionId>,
    kept: Kept,
}

/// A response of the account's own that the room's send queue took, in
/// this run or an earlier one, and that is not among its poll's kept
/// events yet (PL-19). Notes are kept for the room, not for the poll's
/// entry, so that one the queue held when the actor started to watch it
/// waits for the poll's row to show.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Queued {
    /// The poll it answers.
    poll: OwnedEventId,
    /// The transaction the send queue queued it under.
    txn: OwnedTransactionId,
    /// The event the server made of it, once the queue said so: its echo
    /// is known by this ID.
    event: Option<OwnedEventId>,
    /// The answer IDs it selects.
    answers: Vec<String>,
}

/// A report of the room's send queue that no note matched when it
/// arrived: the response it is about may be noted after it (the actor
/// notes a response once the queue took it, on another task).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Report {
    /// The server made this event of the one queued under the transaction.
    Sent(OwnedTransactionId, OwnedEventId),
    /// The event queued under the transaction was cancelled.
    Cancelled(OwnedTransactionId),
}

impl Report {
    fn txn(&self) -> &TransactionId {
        match self {
            Self::Sent(txn, _) | Self::Cancelled(txn) => txn,
        }
    }
}

/// How many reports no note matched a room keeps, the oldest dropped
/// first. Every event the room's queue sends is reported, a poll response
/// or not, and a report waits only for the note the actor makes as soon
/// as the queue took the response, so a few suffice.
const UNMATCHED_REPORTS: usize = 64;

/// One poll the actor keeps relations for.
struct Entry {
    /// Its related events, in the order learnt.
    kept: Vec<KeptEvent>,
    /// Where its back-fill stands: the core's watch (PL-20 to PL-28).
    watch: BackfillWatch,
    /// The watch's tag, which no other watch of the store had: the
    /// back-fills and timers started for it carry it.
    tag: u64,
    /// What its row carries, after the last publish.
    published: Option<Arc<PollRelations>>,
}

/// The polls the actor keeps relations for, per room.
#[derive(Default)]
struct Store {
    /// The rooms where the polls module is active.
    rooms: HashSet<OwnedRoomId>,
    /// Per room, its polls by start event.
    polls: HashMap<OwnedRoomId, HashMap<OwnedEventId, Entry>>,
    /// Per room, the account's own responses on their way, in the order
    /// queued.
    queued: HashMap<OwnedRoomId, Vec<Queued>>,
    /// Per room, the reports of its send queue no note matched, oldest
    /// first.
    reports: HashMap<OwnedRoomId, VecDeque<Report>>,
    /// The rooms whose timeline opened and that wait for the account's turn
    /// to ask its homeserver.
    waiting: HashSet<OwnedRoomId>,
    /// The first back-fills of the polls seen in those rooms, for that turn.
    held: Vec<Run>,
    /// The tag the next watch gets.
    next_tag: u64,
}

/// A back-fill to start: the poll, the tag of the watch it is for, and
/// the number the watch gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    room: OwnedRoomId,
    poll: OwnedEventId,
    tag: u64,
    run: u64,
}

/// A request to the aggregator task.
enum Request {
    /// Back-fill a poll's relations.
    Backfill(Run, Asked),
    /// Keep a related event that arrived by sync.
    Live(OwnedRoomId, Raw<AnySyncTimelineEvent>),
    /// The responses the room's send queue held when the actor started to
    /// watch it, in its order.
    Held(OwnedRoomId, Vec<Queued>),
    /// The room's send queue reports that the server took the event queued
    /// under a transaction, and which event it made of it.
    Sent(OwnedRoomId, OwnedTransactionId, OwnedEventId),
    /// The room's send queue reports that an event it held was cancelled
    /// before it was sent.
    Cancelled(OwnedRoomId, OwnedTransactionId),
    /// The room's polls were dropped: stop its back-fills and timers.
    Dropped(OwnedRoomId),
    /// The account's sync came back after it was offline (PL-26).
    Returned,
}

/// What asked for a back-fill, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// The poll's row showed for the first time.
    Shown,
    /// A wait the core gave after a failure was over (PL-21, PL-22).
    Wait,
    /// The user toggled an answer of a failed poll (PL-23).
    Vote,
    /// A wait the core gave when sync came back was over (PL-26, PL-27).
    Return,
}

impl Asked {
    fn name(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Wait => "wait",
            Self::Vote => "vote",
            Self::Return => "return",
        }
    }
}

/// The handle the actor's timeline tasks use: which poll relations a row
/// carries, and a signal when they change.
#[derive(Clone)]
pub struct PollWatch {
    store: Arc<Mutex<Store>>,
    changes: broadcast::Sender<OwnedRoomId>,
    requests: mpsc::UnboundedSender<Request>,
}

impl PollWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Fills a converted row's [`TimelineRow::poll`] with what is known of
    /// its poll, in a room where the module is active, and asks for the
    /// poll's back-fill the first time it is seen: its watch begins there
    /// (PL-20). A local echo has no event ID yet and carries nothing, and
    /// neither does a row the key pool shows: the generic fallback draws it,
    /// and the account's own client cannot read the poll a vote would answer.
    /// In a room that waits for the account's turn, so does the back-fill
    /// (`wait`).
    pub fn attach(&self, room: &RoomId, item: &TimelineItem, row: &mut TimelineRow) {
        if !is_poll_start(&row.content) || row.pool.is_some() {
            return;
        }
        let Some(event) = item.as_event().and_then(|e| e.event_id()) else {
            return;
        };
        let mut store = self.lock();
        if !store.rooms.contains(room) {
            return;
        }
        let tag = store.next_tag;
        let polls = store.polls.entry(room.to_owned()).or_default();
        if let Some(entry) = polls.get(event) {
            row.poll.clone_from(&entry.published);
            return;
        }
        let watch = BackfillWatch::begun();
        let run = watch.run();
        polls.insert(
            event.to_owned(),
            Entry {
                kept: Vec::new(),
                watch,
                tag,
                published: None,
            },
        );
        store.next_tag = tag.wrapping_add(1);
        let start = Run {
            room: room.to_owned(),
            poll: event.to_owned(),
            tag,
            run,
        };
        if store.waiting.contains(room) {
            store.held.push(start);
            return;
        }
        drop(store);
        let _asked = self.requests.send(Request::Backfill(start, Asked::Shown));
    }

    /// Holds the back-fills of the polls first seen in `room` from now on,
    /// until [`Self::release`]: its timeline opens, and the homeserver is
    /// asked nothing before the account's turn (D333).
    pub(super) fn wait(&self, room: &RoomId) {
        self.lock().waiting.insert(room.to_owned());
    }

    /// As [`Self::wait`], where the polls module is about to become active in
    /// `room`: a setting can turn it on in every account at once.
    pub(super) fn wait_for_new(&self, room: &RoomId) {
        let mut store = self.lock();
        if !store.rooms.contains(room) {
            store.waiting.insert(room.to_owned());
        }
    }

    /// The account's turn came for the rooms that `of` names: asks for
    /// their back-fills held.
    pub(super) fn release(&self, of: impl Fn(&RoomId) -> bool) {
        let held = {
            let mut store = self.lock();
            store.waiting.retain(|room| !of(room));
            let all = std::mem::take(&mut store.held);
            let (now, later) = all.into_iter().partition(|start: &Run| of(&start.room));
            store.held = later;
            now
        };
        let held: Vec<Run> = held;
        for start in held {
            let _asked = self.requests.send(Request::Backfill(start, Asked::Shown));
        }
    }

    /// What a vote reads of the poll whose start is `poll`, in `room`, as
    /// the core's `vote_ballot` takes it: where the poll's back-fill
    /// stands, what the actor published for it, and the answers of each
    /// response of the account's own that is still on its way, in the
    /// order queued. A poll the actor keeps nothing for, whose back-fill
    /// has not begun, is `Loading`.
    ///
    /// The vote is the user's toggle of an answer of the poll, so this
    /// steps the poll's watch with `voted` after it read `standing`, under
    /// the same lock (PL-23, PL-25), and asks for the back-fill the watch
    /// asks for: the vote itself is still refused as `Incomplete`.
    fn vote(
        &self,
        room: &RoomId,
        poll: &OwnedEventId,
    ) -> (Backfill, Arc<PollRelations>, Vec<Vec<String>>) {
        let mut store = self.lock();
        let queued = queued_answers(&store, room, poll);
        let Some(entry) = store
            .polls
            .get_mut(room)
            .and_then(|polls| polls.get_mut(poll))
        else {
            return (Backfill::Loading, Arc::default(), queued);
        };
        let backfill = entry.watch.standing();
        let published = entry.published.clone().unwrap_or_default();
        let retry = entry.watch.voted().then(|| Run {
            room: room.to_owned(),
            poll: poll.clone(),
            tag: entry.tag,
            run: entry.watch.run(),
        });
        drop(store);
        if let Some(start) = retry {
            let _asked = self.requests.send(Request::Backfill(start, Asked::Vote));
        }
        (backfill, published, queued)
    }

    /// Notes that the room's send queue took a response of the account's
    /// own to `poll`, with `answers`, under the transaction `txn`: until
    /// its echo is kept, a vote starts from it (PL-19).
    fn queued(
        &self,
        room: &RoomId,
        poll: &OwnedEventId,
        txn: OwnedTransactionId,
        answers: Vec<String>,
    ) {
        note(
            &mut self.lock(),
            room,
            Queued {
                poll: poll.clone(),
                txn,
                event: None,
                answers,
            },
        );
    }

    /// A receiver of the rooms whose poll relations changed.
    pub fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changes.subscribe()
    }
}

/// The answers of each response of the account's own to `poll` that is on
/// its way, in the order queued.
fn queued_answers(store: &Store, room: &RoomId, poll: &OwnedEventId) -> Vec<Vec<String>> {
    store
        .queued
        .get(room)
        .into_iter()
        .flatten()
        .filter(|q| q.poll == *poll)
        .map(|q| q.answers.clone())
        .collect()
}

/// Whether a kept event of `poll` is the echo of `queued`: the event the
/// queue said the server made of it, or one that carries its transaction.
fn echoed(store: &Store, room: &RoomId, queued: &Queued) -> bool {
    store
        .polls
        .get(room)
        .and_then(|polls| polls.get(&queued.poll))
        .is_some_and(|entry| {
            entry.kept.iter().any(|kept| {
                queued.event.as_ref() == Some(&kept.id) || kept.txn.as_ref() == Some(&queued.txn)
            })
        })
}

/// Notes a response of the account's own in a room whose polls are kept,
/// once: the reports of the send queue no note matched are read for its
/// transaction first, and a response that was cancelled, or whose echo
/// is kept already, is not noted.
fn note(store: &mut Store, room: &RoomId, mut queued: Queued) {
    if !store.rooms.contains(room) {
        return;
    }
    if store
        .queued
        .get(room)
        .is_some_and(|notes| notes.iter().any(|q| q.txn == queued.txn))
    {
        return;
    }
    let report = store.reports.get_mut(room).and_then(|reports| {
        let at = reports.iter().position(|r| r.txn() == queued.txn)?;
        reports.remove(at)
    });
    match report {
        Some(Report::Cancelled(_)) => return,
        Some(Report::Sent(_, event)) => queued.event = Some(event),
        None => {}
    }
    if echoed(store, room, &queued) {
        return;
    }
    store
        .queued
        .entry(room.to_owned())
        .or_default()
        .push(queued);
}

/// Keeps a report of the room's send queue that no note matched, for a
/// note made after it; the oldest goes once there are
/// [`UNMATCHED_REPORTS`].
fn unmatched(store: &mut Store, room: &RoomId, report: Report) {
    if !store.rooms.contains(room) {
        return;
    }
    let reports = store.reports.entry(room.to_owned()).or_default();
    if reports.len() >= UNMATCHED_REPORTS {
        let _oldest = reports.pop_front();
    }
    reports.push_back(report);
}

/// Notes the responses the room's send queue held when the actor started
/// to watch it. They were queued before any the actor noted since, except
/// those among them: so the room's notes become these, in the queue's
/// order, then every other note in its own.
fn held(store: &mut Store, room: &RoomId, held: Vec<Queued>) {
    if !store.rooms.contains(room) {
        return;
    }
    let earlier = store.queued.remove(room).unwrap_or_default();
    let (mut later, mut again): (Vec<Queued>, Vec<Queued>) = earlier
        .into_iter()
        .partition(|q| !held.iter().any(|h| h.txn == q.txn));
    for queued in held {
        // A note the actor made already keeps what it learnt.
        let queued = match again.iter().position(|q| q.txn == queued.txn) {
            Some(at) => again.swap_remove(at),
            None => queued,
        };
        note(store, room, queued);
    }
    store
        .queued
        .entry(room.to_owned())
        .or_default()
        .append(&mut later);
}

/// Notes that the server made `event` of the response queued under `txn`:
/// its echo is known by that ID from now on, and where the echo is among
/// the events held already, the response is no longer on its way. A
/// report no note matched is kept for the note.
fn sent(store: &mut Store, room: &RoomId, txn: &TransactionId, event: &OwnedEventId) {
    let Some(at) = store
        .queued
        .get(room)
        .and_then(|notes| notes.iter().position(|q| q.txn == txn))
    else {
        unmatched(store, room, Report::Sent(txn.to_owned(), event.clone()));
        return;
    };
    let Some(notes) = store.queued.get_mut(room) else {
        return;
    };
    let mut queued = notes.remove(at);
    queued.event = Some(event.clone());
    if !echoed(store, room, &queued)
        && let Some(notes) = store.queued.get_mut(room)
    {
        notes.insert(at, queued);
    }
}

/// Forgets a response the send queue cancelled before it was sent: it is
/// no longer on its way. A report no note matched is kept for the note.
fn cancelled(store: &mut Store, room: &RoomId, txn: &TransactionId) {
    let noted = store.queued.get_mut(room).and_then(|notes| {
        notes
            .iter()
            .position(|q| q.txn == txn)
            .map(|at| notes.remove(at))
    });
    if noted.is_none() {
        unmatched(store, room, Report::Cancelled(txn.to_owned()));
    }
}

/// Takes the end of a back-fill started for `run`: steps its poll's
/// watch with `ended` (PL-20, PL-21) when the watch is still the one the
/// back-fill was started for, and gives the core's answer.
fn take_end(store: &mut Store, run: &Run, ok: bool, seed: u64) -> EndTaken {
    store
        .polls
        .get_mut(&run.room)
        .and_then(|polls| polls.get_mut(&run.poll))
        .filter(|entry| entry.tag == run.tag)
        .map_or(EndTaken::Stale, |entry| {
            EndTaken::Taken(entry.watch.ended(run.run, ok, seed))
        })
}

/// What became of the end of a back-fill.
#[derive(Debug)]
enum EndTaken {
    /// The poll's watch was dropped, or is another's since: the report is
    /// dropped.
    Stale,
    /// The poll's watch took it, and gave this wait, if any.
    Taken(Option<RetryWait>),
}

/// Takes a wait that is over, given for `failure` of the watch tagged
/// `tag`: steps the poll's watch with `due` (PL-22) when it is still that
/// watch, and gives the back-fill to start where the core asks for one.
fn take_due(
    store: &mut Store,
    room: &RoomId,
    poll: &OwnedEventId,
    tag: u64,
    failure: u32,
) -> Option<Run> {
    let entry = store
        .polls
        .get_mut(room)
        .and_then(|polls| polls.get_mut(poll))
        .filter(|entry| entry.tag == tag)?;
    entry.watch.due(failure).then(|| Run {
        room: room.to_owned(),
        poll: poll.clone(),
        tag,
        run: entry.watch.run(),
    })
}

/// The waits before the polls whose back-fill is not complete are asked for
/// again, now that sync came back (PL-26): each poll's watch is asked with a
/// seed of its own from `seed`, and a poll for which that gives none gets
/// no wait, which is logged. Each wait comes with the back-fill its poll asked for last.
fn returned(store: &Store, mut seed: impl FnMut() -> Option<u64>) -> Vec<(Run, ReturnWait)> {
    let mut waits = Vec::new();
    for (room, polls) in &store.polls {
        for (poll, entry) in polls {
            let seed = seed();
            let Some(wait) = entry.watch.returned(seed.unwrap_or(0)) else {
                continue;
            };
            if seed.is_none() {
                tracing::warn!(name: log_events::ACCOUNT_POLL_BACKFILL_UNSEEDED, failure = 0);
                continue;
            }
            let run = Run {
                room: room.clone(),
                poll: poll.clone(),
                tag: entry.tag,
                run: wait.run,
            };
            waits.push((run, wait));
        }
    }
    waits
}

/// Takes a return's wait that is over, given at the back-fill `last`: steps
/// the poll's watch with `back_due` (PL-27) and the account's sync state
/// `now` when it is still the watch that gave the wait, and gives the
/// back-fill to start where the core asks for one.
fn take_back(store: &mut Store, last: Run, now: SyncPhase) -> Option<Run> {
    let entry = store
        .polls
        .get_mut(&last.room)
        .and_then(|polls| polls.get_mut(&last.poll))
        .filter(|entry| entry.tag == last.tag)?;
    entry.watch.back_due(last.run, now).then(|| Run {
        run: entry.watch.run(),
        ..last
    })
}

/// Whether the back-fill `run` is for is still its poll's: one whose
/// watch was dropped meanwhile is not started.
fn current(store: &Store, run: &Run) -> bool {
    store
        .polls
        .get(&run.room)
        .and_then(|polls| polls.get(&run.poll))
        .is_some_and(|entry| entry.tag == run.tag)
}

/// How a poll's wait is waited: the actor's sleeps for the seconds given.
/// A test hands its own, to release a wait without the time passing.
pub type Waits = Arc<dyn Fn(u32) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// The actor's waits: tokio's timer, for the seconds the core gave.
fn timer_waits() -> Waits {
    Arc::new(|secs| {
        Box::pin(tokio::time::sleep(std::time::Duration::from_secs(
            u64::from(secs),
        )))
    })
}

/// A seed for one failure's wait, drawn from the operating system for
/// that call alone (D11, PL-21).
fn fresh_seed() -> Option<u64> {
    let mut raw = [0_u8; 8];
    getrandom::fill(&mut raw).ok()?;
    Some(u64::from_le_bytes(raw))
}

/// The actor's polls: the store, the aggregator task and the room event
/// handlers.
pub struct Polls {
    client: Client,
    keys: Keys,
    watch: PollWatch,
    handlers: HashMap<OwnedRoomId, EventHandlerHandle>,
    /// Per room whose polls are kept, the task that passes on what its
    /// send queue reports.
    queues: HashMap<OwnedRoomId, tokio::task::JoinHandle<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl Polls {
    /// Starts the aggregator task for an account's client, whose waits
    /// before a failed back-fill is asked for again are tokio's timer.
    /// `state` is the account's, which a return's wait asks when it is over
    /// (PL-27).
    pub fn new(client: Client, keys: Keys, state: StateCell) -> Self {
        Self::with_waits(client, keys, state, timer_waits())
    }

    /// As [`Polls::new`], with `waits` in place of the timer: a test
    /// releases a wait when it chooses, and reads the seconds asked.
    pub fn with_waits(client: Client, keys: Keys, state: StateCell, waits: Waits) -> Self {
        let (changes, _) = broadcast::channel(64);
        let (requests, receiver) = mpsc::unbounded_channel();
        let watch = PollWatch {
            store: Arc::default(),
            changes,
            requests,
        };
        let aggregator = Aggregator {
            client: client.clone(),
            keys: keys.clone(),
            watch: watch.clone(),
            state,
            waits,
            tasks: JoinSet::new(),
            rooms: HashMap::new(),
        };
        let task = tokio::spawn(aggregator.run(receiver).in_current_span());
        Self {
            client,
            keys,
            watch,
            handlers: HashMap::new(),
            queues: HashMap::new(),
            task,
        }
    }

    /// The handle for the timeline tasks.
    pub fn watch(&self) -> PollWatch {
        self.watch.clone()
    }

    /// The account's sync came back after it was offline: the polls whose
    /// back-fill failed are asked for again, each after a wait of its own
    /// (PL-26 to PL-28, D80).
    pub fn returned(&self) {
        let _asked = self.watch.requests.send(Request::Returned);
    }

    /// Stops the aggregator and removes the event handlers.
    pub fn stop(&mut self) {
        self.task.abort();
        for (_, handle) in self.handlers.drain() {
            self.client.remove_event_handler(handle);
        }
        for (_, task) in self.queues.drain() {
            task.abort();
        }
    }

    /// Carries out a command. `timeline` is the room's open live timeline
    /// and the generation its row keys were made with.
    /// `permit` is the send-as check's permit for a command that sends,
    /// which the send takes by value (SA-7); a send without one is refused.
    pub async fn command(
        &mut self,
        command: PollCommand,
        timeline: Option<(Arc<Timeline>, u64)>,
        permit: Option<SendPermit>,
    ) {
        if let PollCommand::Room { room, active } = command {
            self.room(room, active);
            return;
        }
        let Some(permit) = permit else {
            command.refuse_unchecked();
            return;
        };
        // The permit names the room the check was asked for.
        let room = RoomKey(permit.room());
        match command {
            PollCommand::Room { .. } => {}
            PollCommand::Create {
                names,
                question,
                answers,
                kind,
                max_selections,
                done,
                ..
            } => {
                // Boxed: the SDK's send futures are deep enough to overflow the
                // query depth of a caller that awaits this one.
                let result = Box::pin(create(
                    permit,
                    timeline,
                    names,
                    question,
                    answers,
                    kind,
                    max_selections,
                ))
                .await;
                let _answered = done.send(logged("create", result));
            }
            PollCommand::Respond {
                row,
                names,
                answer,
                done,
                ..
            } => {
                let result = match Box::pin(self.poll_of(room, row, timeline)).await {
                    Ok(found) => match self.ballot(&found, &answer) {
                        Ok(answers) => {
                            let queued = Box::pin(respond(
                                permit,
                                &found.room,
                                names,
                                found.poll.clone(),
                                answers.clone(),
                            ))
                            .await;
                            // The next vote starts from this response until
                            // its echo is among the events held (PL-19).
                            queued.map(|txn| {
                                self.watch
                                    .queued(found.room.room_id(), &found.poll, txn, answers);
                            })
                        }
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("respond", result));
            }
            PollCommand::End {
                row, names, done, ..
            } => {
                let result = match Box::pin(self.poll_of(room, row, timeline)).await {
                    Ok(found) => {
                        if self.may_end(&found.room, &found.creator).await {
                            Box::pin(end(permit, &found.room, names, found.poll)).await
                        } else {
                            Err(PollError::NotAllowed)
                        }
                    }
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("end", result));
            }
        }
    }

    /// Starts or stops keeping a room's poll relations. Stopping forgets
    /// them, with their watches, the notes of the account's own responses
    /// and the reports no note matched, and stops the room's back-fills and
    /// timers; a room turned on again back-fills afresh, and notes again
    /// what its send queue holds.
    fn room(&mut self, room: RoomKey, active: bool) {
        let Some(room_id) = self.keys.room_id(room) else {
            return;
        };
        {
            let mut store = self.watch.lock();
            if active {
                store.rooms.insert(room_id.clone());
            } else {
                store.rooms.remove(&room_id);
                store.polls.remove(&room_id);
                store.queued.remove(&room_id);
                store.reports.remove(&room_id);
            }
        }
        if !active {
            // The dropped watches' tags are checked before any of their
            // reports is taken; this stops the work itself.
            let _stopped = self.watch.requests.send(Request::Dropped(room_id.clone()));
        }
        if active && !self.handlers.contains_key(&room_id) {
            let requests = self.watch.requests.clone();
            let id = room_id.clone();
            let handle = self.client.add_room_event_handler(
                &room_id,
                move |raw: Raw<AnySyncTimelineEvent>| {
                    let _kept = requests.send(Request::Live(id.clone(), raw));
                    std::future::ready(())
                },
            );
            self.handlers.insert(room_id.clone(), handle);
        }
        if !active && let Some(handle) = self.handlers.remove(&room_id) {
            self.client.remove_event_handler(handle);
        }
        // What the room's send queue reports of the events it took goes to
        // the aggregator, which knows the account's own poll responses by
        // their transactions (PL-19).
        if active
            && !self.queues.contains_key(&room_id)
            && let Some(sdk_room) = self.client.get_room(&room_id)
        {
            let requests = self.watch.requests.clone();
            let id = room_id.clone();
            let queue = sdk_room.send_queue();
            let reports = async move {
                let Ok((waiting, mut updates)) = queue.subscribe().await else {
                    return;
                };
                // What the queue holds now, from this run or an earlier
                // one: the account's own responses among it are on their
                // way.
                let held = waiting.iter().filter_map(held_response).collect();
                if requests.send(Request::Held(id.clone(), held)).is_err() {
                    return;
                }
                loop {
                    let request = match updates.recv().await {
                        Ok(RoomSendQueueUpdate::SentEvent {
                            transaction_id,
                            event_id,
                        }) => Request::Sent(id.clone(), transaction_id, event_id),
                        Ok(RoomSendQueueUpdate::CancelledLocalEvent { transaction_id }) => {
                            Request::Cancelled(id.clone(), transaction_id)
                        }
                        // A sent report missed by lagging leaves its note
                        // to the echo, which carries the note's transaction;
                        // a missed cancellation leaves its note (TODO.md).
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    if requests.send(request).is_err() {
                        break;
                    }
                }
            };
            self.queues
                .insert(room_id.clone(), tokio::spawn(reports.in_current_span()));
        }
        if !active && let Some(task) = self.queues.remove(&room_id) {
            task.abort();
        }
        // Rows are converted again: they gain or lose their relations.
        let _signalled = self.watch.changes.send(room_id);
    }

    /// Whether the account may end a poll: the core's `may_end` (PL-1),
    /// with the account's redaction power from the room's power levels now.
    async fn may_end(&self, room: &Room, creator: &OwnedUserId) -> bool {
        let Some(own) = self.client.user_id() else {
            return false;
        };
        let can_redact = room
            .power_levels()
            .await
            .is_ok_and(|levels| levels.user_can_redact_event_of_other(own));
        kyubi_core::poll::may_end(self.keys.user(creator).0, self.keys.user(own).0, can_redact)
    }

    /// The ballot a toggle of `answer` sends in the poll `found`: the start
    /// parsed from its row's JSON, the relations the actor published, where
    /// their back-fill stands and the account's own responses still on
    /// their way, converted, and the core's answer (`poll_start::ballot`,
    /// the core's `vote_ballot`). The core sends nothing until the poll's
    /// back-fill has ended, nor after it failed, since an earlier answer of
    /// the account may be missing; and it starts the vote from the
    /// account's own response queued last where one is not echoed yet
    /// (PL-18, PL-19, D67). A toggle on a poll whose back-fill failed asks
    /// for the back-fill again (PL-23), and is refused itself.
    fn ballot(&self, found: &FoundPoll, answer: &AnswerRef) -> Result<Vec<String>, PollError> {
        let start = found
            .json
            .as_deref()
            .and_then(parse_start)
            .ok_or(PollError::NoSuchPoll)?;
        let (backfill, relations, queued) = self.watch.vote(found.room.room_id(), &found.poll);
        let own = self.client.user_id().ok_or(PollError::Gone)?;
        ballot(
            &start,
            self.keys.user(&found.creator).0,
            self.keys.user(own).0,
            &relations,
            backfill,
            &queued,
            answer,
        )
        .map_err(|refusal| match refusal {
            VoteRefusal::Loading => PollError::NotLoaded,
            VoteRefusal::Incomplete => PollError::Incomplete,
            VoteRefusal::Ballot(refusal) => PollError::Ballot(refusal),
        })
    }

    /// The room and start event of a poll a row shows, and its creator.
    async fn poll_of(
        &self,
        room: RoomKey,
        row: RowKey,
        timeline: Option<(Arc<Timeline>, u64)>,
    ) -> Result<FoundPoll, PollError> {
        let (timeline, generation) = timeline.ok_or(PollError::NotOpen)?;
        let room_id = self.keys.room_id(room).ok_or(PollError::NotOpen)?;
        let sdk_room = self.client.get_room(&room_id).ok_or(PollError::NotOpen)?;
        let items = timeline.items().await;
        let item = items
            .iter()
            .find(|i| self.keys.row(room, generation, i) == row)
            .ok_or(PollError::NoSuchPoll)?;
        let event = item.as_event().ok_or(PollError::NoSuchPoll)?;
        let converted = super::rows::row(&self.keys, room, generation, item, None);
        if !is_poll_start(&converted.content) {
            return Err(PollError::NoSuchPoll);
        }
        let poll = event.event_id().ok_or(PollError::NoSuchPoll)?.to_owned();
        Ok(FoundPoll {
            room: sdk_room,
            poll,
            creator: event.sender().to_owned(),
            json: converted.json().map(str::to_owned),
        })
    }
}

/// A poll a row shows: its room, its start event and creator, and the
/// row's latest JSON.
struct FoundPoll {
    room: Room,
    poll: OwnedEventId,
    creator: OwnedUserId,
    json: Option<String>,
}

impl std::fmt::Debug for Polls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Polls")
            .field("rooms", &self.handlers.len())
            .finish_non_exhaustive()
    }
}

fn logged(command: &'static str, result: Result<(), PollError>) -> Result<(), PollError> {
    log_events::ended!(
        result.is_ok(), info | warn,
        name: log_events::ACCOUNT_POLL_SENT,
        command,
        ok = result.is_ok(),
        reason = result.as_ref().err().map_or("", PollError::reason)
    );
    result
}

impl PollCommand {
    /// Answers a sending command that came without a permit.
    fn refuse_unchecked(self) {
        let (command, done) = match self {
            Self::Room { .. } => return,
            Self::Create { done, .. } => ("create", done),
            Self::Respond { done, .. } => ("respond", done),
            Self::End { done, .. } => ("end", done),
        };
        let _answered = done.send(logged(command, Err(PollError::NoPermit)));
    }
}

/// Queues a new poll through the room's timeline, so its local echo shows,
/// under the send-as check's permit, taken by value (SA-7): this,
/// [`respond`] and [`end`] are the only senders of poll events.
async fn create(
    _permit: SendPermit,
    timeline: Option<(Arc<Timeline>, u64)>,
    names: PollNames,
    question: String,
    answers: Vec<String>,
    kind: NewPollKind,
    max_selections: u64,
) -> Result<(), PollError> {
    // Whether the draft can be sent at all is the core's (PL-17), asked
    // before anything is built: every way to start a poll comes through
    // here.
    check_poll_draft(&question, &answers, max_selections).map_err(PollError::Draft)?;
    let (timeline, _) = timeline.ok_or(PollError::NotOpen)?;
    let kind = match kind {
        NewPollKind::Disclosed => PollKind::Disclosed,
        NewPollKind::Undisclosed => PollKind::Undisclosed,
    };
    let max = UInt::try_from(max_selections).unwrap_or(UInt::MAX);
    // The text for clients that do not show polls, which MSC3381 requires
    // in both shapes and every member of the room reads: the core's
    // generated text (AT-5), the question and a numbered line an answer.
    let fallback = generated_text(Generated::PollFallback {
        question: &question,
        answers: &answers,
    });
    let content = match names {
        PollNames::Unstable => {
            let answers: Vec<UnstablePollAnswer> = answers
                .into_iter()
                .map(|text| UnstablePollAnswer::new(TransactionId::new().to_string(), text))
                .collect();
            let answers =
                UnstablePollAnswers::try_from(answers).map_err(|_refused| PollError::Answers)?;
            let mut block = UnstablePollStartContentBlock::new(question, answers);
            block.kind = kind;
            block.max_selections = max;
            AnyMessageLikeEventContent::UnstablePollStart(UnstablePollStartEventContent::New(
                NewUnstablePollStartEventContent::plain_text(fallback, block),
            ))
        }
        PollNames::Stable => {
            let answers: Vec<PollAnswer> = answers
                .into_iter()
                .map(|text| {
                    PollAnswer::new(
                        TransactionId::new().to_string(),
                        TextContentBlock::plain(text),
                    )
                })
                .collect();
            let answers = PollAnswers::try_from(answers).map_err(|_refused| PollError::Answers)?;
            let mut block = PollContentBlock::new(TextContentBlock::plain(question), answers);
            block.kind = kind;
            block.max_selections = max;
            AnyMessageLikeEventContent::PollStart(PollStartEventContent::with_plain_text(
                fallback, block,
            ))
        }
    };
    timeline
        .send(content)
        .await
        .map(|_handle| ())
        .map_err(|error| {
            fault::failed("poll_send", &error);
            PollError::Queue
        })
}

/// Queues a response through the room's send queue, under the send-as
/// check's permit, and returns the transaction it was queued under.
async fn respond(
    _permit: SendPermit,
    room: &Room,
    names: PollNames,
    poll: OwnedEventId,
    answers: Vec<String>,
) -> Result<OwnedTransactionId, PollError> {
    let content = match names {
        PollNames::Unstable => AnyMessageLikeEventContent::UnstablePollResponse(
            UnstablePollResponseEventContent::new(answers, poll),
        ),
        PollNames::Stable => AnyMessageLikeEventContent::PollResponse(
            PollResponseEventContent::new(answers.into(), poll),
        ),
    };
    room.send_queue()
        .send(content)
        .await
        .map(|handle| handle.transaction_id().to_owned())
        .map_err(|error| {
            fault::failed("poll_send", &error);
            PollError::Queue
        })
}

/// Queues an end event through the room's send queue, under the send-as
/// check's permit.
async fn end(
    _permit: SendPermit,
    room: &Room,
    names: PollNames,
    poll: OwnedEventId,
) -> Result<(), PollError> {
    // The fallback text of an end event, which MSC3381 requires and every
    // member of the room reads: the core's fixed constant (AT-5).
    let text = generated_text(Generated::PollEnd);
    let content = match names {
        PollNames::Unstable => AnyMessageLikeEventContent::UnstablePollEnd(
            UnstablePollEndEventContent::new(text, poll),
        ),
        PollNames::Stable => {
            AnyMessageLikeEventContent::PollEnd(PollEndEventContent::with_plain_text(text, poll))
        }
    };
    room.send_queue()
        .send(content)
        .await
        .map(|_handle| ())
        .map_err(|error| {
            fault::failed("poll_send", &error);
            PollError::Queue
        })
}

/// What a task of the aggregator's ends with.
enum Outcome {
    /// A back-fill ended: whether it brought every page, and how many it
    /// brought.
    Ended { run: Run, ok: bool, pages: u32 },
    /// A wait the core gave is over.
    Due {
        room: OwnedRoomId,
        poll: OwnedEventId,
        tag: u64,
        failure: u32,
    },
    /// A wait the core gave when sync came back is over: the back-fill the
    /// poll had asked for last by then.
    Back(Run),
}

/// The task that back-fills and keeps poll relations, and steps each
/// poll's watch when a back-fill ends and when a wait is over.
struct Aggregator {
    client: Client,
    keys: Keys,
    watch: PollWatch,
    /// The account's state, for its sync state when a return's wait is over.
    state: StateCell,
    waits: Waits,
    /// The back-fills and timers running.
    tasks: JoinSet<Outcome>,
    /// The room of each of them, to stop them when its polls are dropped.
    rooms: HashMap<tokio::task::Id, (OwnedRoomId, AbortHandle)>,
}

impl Aggregator {
    async fn run(mut self, mut requests: mpsc::UnboundedReceiver<Request>) {
        loop {
            tokio::select! {
                request = requests.recv() => match request {
                    None => break,
                    Some(request) => self.request(request).await,
                },
                Some(done) = self.tasks.join_next_with_id(), if !self.tasks.is_empty() => {
                    match done {
                        Ok((id, outcome)) => {
                            let _ended = self.rooms.remove(&id);
                            self.outcome(outcome).await;
                        }
                        // Stopped with its room's polls.
                        Err(stopped) => {
                            let _ended = self.rooms.remove(&stopped.id());
                        }
                    }
                }
            }
        }
    }

    async fn request(&mut self, request: Request) {
        match request {
            Request::Backfill(run, asked) => {
                if current(&self.watch.lock(), &run) {
                    self.start(run, asked);
                }
            }
            Request::Held(room, responses) => held(&mut self.watch.lock(), &room, responses),
            Request::Sent(room, txn, event) => sent(&mut self.watch.lock(), &room, &txn, &event),
            Request::Cancelled(room, txn) => cancelled(&mut self.watch.lock(), &room, &txn),
            Request::Dropped(room) => self.rooms.retain(|_, (of, task)| {
                let dropped = *of == room;
                if dropped {
                    task.abort();
                }
                !dropped
            }),
            Request::Returned => {
                let waits = returned(&self.watch.lock(), fresh_seed);
                for (run, wait) in waits {
                    self.arm_return(run, wait);
                }
            }
            Request::Live(room, raw) => {
                let related = parse_related(raw.json().get());
                // The power levels decide every end's `can_redact` and the
                // account's own.
                let levels = related.is_none()
                    && raw.get_field::<String>("type").ok().flatten().as_deref()
                        == Some("m.room.power_levels");
                if related.is_none() && !levels {
                    return;
                }
                // Read before the lock is taken, so that nothing is awaited
                // between a change and what is published of it.
                let Some(rights) = Rights::read(&self.client, &room).await else {
                    return;
                };
                let changed = {
                    let mut store = self.watch.lock();
                    if let Some(event) = related {
                        keep_and_publish(&mut store, &self.keys, &rights, &room, event)
                    } else {
                        publish(&mut store, &self.keys, &rights, &room);
                        true
                    }
                };
                if changed {
                    let _signalled = self.watch.changes.send(room);
                }
            }
        }
    }

    async fn outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Ended { run, ok, pages } => {
                log_events::ended!(
                    ok, debug | warn,
                    name: log_events::ACCOUNT_POLL_BACKFILLED,
                    ok,
                    pages
                );
                // A fresh seed for this one call (D11, PL-21).
                let seed = fresh_seed();
                // Read before the lock is taken, as for a live event. A room
                // the client no longer knows has no row to publish for.
                let rights = Rights::read(&self.client, &run.room).await;
                let taken = {
                    let mut store = self.watch.lock();
                    let taken = take_end(&mut store, &run, ok, seed.unwrap_or(0));
                    if let (EndTaken::Taken(_), Some(rights)) = (&taken, &rights) {
                        publish(&mut store, &self.keys, rights, &run.room);
                    }
                    taken
                };
                let EndTaken::Taken(wait) = taken else {
                    // The poll's watch was dropped: its report goes with it.
                    return;
                };
                if let Some(wait) = wait {
                    if seed.is_some() {
                        self.arm(&run, wait);
                    } else {
                        // Without a seed the wait is not armed, and only a
                        // vote asks for the back-fill again (PL-23).
                        tracing::warn!(
                            name: log_events::ACCOUNT_POLL_BACKFILL_UNSEEDED,
                            failure = wait.failure,
                        );
                    }
                }
                if rights.is_some() {
                    let _signalled = self.watch.changes.send(run.room);
                }
            }
            Outcome::Due {
                room,
                poll,
                tag,
                failure,
            } => {
                let asked = take_due(&mut self.watch.lock(), &room, &poll, tag, failure);
                if let Some(run) = asked {
                    self.start(run, Asked::Wait);
                }
            }
            Outcome::Back(last) => {
                let asked = take_back(&mut self.watch.lock(), last, self.state.phase());
                if let Some(run) = asked {
                    self.start(run, Asked::Return);
                }
            }
        }
    }

    /// Starts the back-fill `run` names.
    fn start(&mut self, run: Run, asked: Asked) {
        tracing::debug!(
            name: log_events::ACCOUNT_POLL_BACKFILL_ASKED,
            by = asked.name(),
            run = run.run,
        );
        let room = run.room.clone();
        let task = backfill(self.client.clone(), self.watch.clone(), run);
        self.spawn(room, task);
    }

    /// Arms one timer for a wait the core gave the back-fill `run`.
    fn arm(&mut self, run: &Run, wait: RetryWait) {
        tracing::debug!(
            name: log_events::ACCOUNT_POLL_BACKFILL_WAITING,
            secs = wait.secs,
            failure = wait.failure,
        );
        let waits = Arc::clone(&self.waits);
        let (room, poll, tag) = (run.room.clone(), run.poll.clone(), run.tag);
        let task = async move {
            waits(wait.secs).await;
            Outcome::Due {
                room,
                poll,
                tag,
                failure: wait.failure,
            }
        };
        self.spawn(run.room.clone(), task);
    }

    /// Arms one timer for a wait the core gave the poll of the back-fill
    /// `run` when sync came back.
    fn arm_return(&mut self, run: Run, wait: ReturnWait) {
        tracing::debug!(name: log_events::ACCOUNT_POLL_RETURN_WAITING, secs = wait.secs);
        let waits = Arc::clone(&self.waits);
        let room = run.room.clone();
        let task = async move {
            waits(wait.secs).await;
            Outcome::Back(run)
        };
        self.spawn(room, task);
    }

    fn spawn(&mut self, room: OwnedRoomId, task: impl Future<Output = Outcome> + Send + 'static) {
        let handle = self.tasks.spawn(task.in_current_span());
        let _running = self.rooms.insert(handle.id(), (room, handle));
    }
}

/// Keeps a related event for the poll it relates to, if the room's polls
/// are kept and the poll is watched; a redaction drops the event it
/// redacts. With `tag`, the event comes from a back-fill started for the
/// watch so tagged, and is kept only while that watch is the poll's.
/// Whether anything changed.
///
/// An event that is the echo of a response the account noted, by the
/// event the queue said the server made of it or by the transaction it
/// carries, is among the events held from now on: the note goes (PL-19).
fn keep(store: &mut Store, room: &RoomId, event: RelatedEvent, tag: Option<u64>) -> bool {
    if !store.rooms.contains(room) {
        return false;
    }
    if let Some(notes) = store.queued.get_mut(room) {
        notes.retain(|q| q.event.as_ref() != Some(&event.id) && event.txn.as_ref() != Some(&q.txn));
    }
    let Some(polls) = store.polls.get_mut(room) else {
        return false;
    };
    let (poll, kept) = match event.related {
        Related::Redaction { redacts } => {
            let mut changed = false;
            for entry in polls.values_mut() {
                let before = entry.kept.len();
                entry.kept.retain(|kept| kept.id != redacts);
                changed |= entry.kept.len() != before;
            }
            return changed;
        }
        Related::Response { poll, answers } => (poll, Kept::Response { answers }),
        Related::End { poll } => (poll, Kept::End),
    };
    let Some(entry) = polls.get_mut(&poll) else {
        return false;
    };
    if tag.is_some_and(|tag| tag != entry.tag) || entry.kept.iter().any(|k| k.id == event.id) {
        return false;
    }
    entry.kept.push(KeptEvent {
        id: event.id,
        sender: event.sender,
        ts: event.ts,
        txn: event.txn,
        kept,
    });
    true
}

/// Back-fills one poll's relations from `/relations`, oldest first, page
/// by page, for the watch `run` names. A failed page ends the back-fill
/// with what it has, as a failure; so does a room the client no longer
/// knows.
async fn backfill(client: Client, watch: PollWatch, run: Run) -> Outcome {
    let Some(room) = client.get_room(&run.room) else {
        return Outcome::Ended {
            run,
            ok: false,
            pages: 0,
        };
    };
    let mut options = RelationsOptions {
        dir: Direction::Forward,
        limit: Some(UInt::from(100_u32)),
        include_relations: IncludeRelations::RelationsOfType(RelationType::Reference),
        ..RelationsOptions::default()
    };
    let mut ok = true;
    let mut pages = 0_u32;
    loop {
        let Ok(page) = room.relations(run.poll.clone(), options.clone()).await else {
            ok = false;
            break;
        };
        pages += 1;
        for event in &page.chunk {
            if let Some(related) = parse_related(event.raw().json().get()) {
                let _kept = keep(&mut watch.lock(), &run.room, related, Some(run.tag));
            }
        }
        match page.next_batch_token {
            Some(token) if !page.chunk.is_empty() => options.from = Some(token),
            _ => break,
        }
    }
    Outcome::Ended { run, ok, pages }
}

/// Who may redact whose events in a room, as its power levels stood when
/// it was read, and the account's own user.
struct Rights {
    own: Option<OwnedUserId>,
    levels: Option<RoomPowerLevels>,
}

impl Rights {
    /// Reads them for `room`. `None` when the client does not know the room.
    async fn read(client: &Client, room: &RoomId) -> Option<Self> {
        let room = client.get_room(room)?;
        Some(Self {
            own: client.user_id().map(ToOwned::to_owned),
            levels: room.power_levels().await.ok(),
        })
    }

    fn can_redact(&self, user: &UserId) -> bool {
        self.levels
            .as_ref()
            .is_some_and(|levels| levels.user_can_redact_event_of_other(user))
    }
}

/// Keeps a related event that came by sync, and publishes the room's polls
/// again if that changed anything, both under the caller's one lock. The
/// note an echo drops and the response it brings must change together: a
/// vote between the two would read neither, and send a ballot without that
/// answer (bug B262). Whether anything changed.
fn keep_and_publish(
    store: &mut Store,
    keys: &Keys,
    rights: &Rights,
    room: &RoomId,
    event: RelatedEvent,
) -> bool {
    let changed = keep(store, room, event, None);
    if changed {
        publish(store, keys, rights, room);
    }
    changed
}

/// Converts every watched poll of a room into what its row carries, with
/// the room's power levels as `rights` read them. The caller holds the
/// lock it changed the polls under, and signals the rows to be converted
/// again once it has let go of it.
fn publish(store: &mut Store, keys: &Keys, rights: &Rights, room: &RoomId) {
    let Some(polls) = store.polls.get_mut(room) else {
        return;
    };
    let own_can_redact = rights
        .own
        .as_deref()
        .is_some_and(|own| rights.can_redact(own));
    for entry in polls.values_mut() {
        let mut relations = PollRelations {
            own: rights.own.as_deref().map(|user| keys.user(user)),
            own_can_redact,
            complete: matches!(entry.watch.standing(), Backfill::Complete),
            ..PollRelations::default()
        };
        for KeptEvent {
            sender, ts, kept, ..
        } in &entry.kept
        {
            match kept {
                Kept::Response { answers } => relations.responses.push(ResponseFacts {
                    sender: keys.user(sender),
                    ts: *ts,
                    answers: answers.clone(),
                }),
                Kept::End => relations.ends.push(EndFacts {
                    sender: keys.user(sender),
                    ts: *ts,
                    can_redact: rights.can_redact(sender),
                }),
            }
        }
        entry.published = Some(Arc::new(relations));
    }
}

/// What a poll command answers.
pub type PollOutcome = Result<(), PollError>;

/// Where a poll command's answer arrives.
pub type PollReply = oneshot::Receiver<PollOutcome>;

/// A reply channel for a poll command.
pub fn reply() -> (oneshot::Sender<PollOutcome>, PollReply) {
    oneshot::channel()
}

/// Parsing the related events of a poll, and the store's bookkeeping of
/// notes, reports and watches in the orders the tasks can bring them.
#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{owned_event_id, owned_user_id};
    use serde_json::json;

    use super::*;

    fn event(kind: &str, content: &serde_json::Value) -> String {
        json!({
            "type": kind,
            "event_id": "$r:hs.test",
            "sender": "@bob:hs.test",
            "origin_server_ts": 42,
            "content": content,
        })
        .to_string()
    }

    fn relates() -> serde_json::Value {
        json!({ "rel_type": "m.reference", "event_id": "$poll:hs.test" })
    }

    #[test]
    fn both_response_shapes_parse() {
        let unstable = event(
            UNSTABLE_RESPONSE,
            &json!({
                "m.relates_to": relates(),
                "org.matrix.msc3381.poll.response": { "answers": ["a", "b"] },
            }),
        );
        let stable = event(
            STABLE_RESPONSE,
            &json!({ "m.relates_to": relates(), "m.selections": ["a", "b"] }),
        );
        for json in [unstable, stable] {
            let parsed = parse_related(&json).expect("a response");
            assert_eq!(parsed.id, owned_event_id!("$r:hs.test"));
            assert_eq!(parsed.sender, owned_user_id!("@bob:hs.test"));
            assert_eq!(parsed.ts, 42);
            assert_eq!(
                parsed.related,
                Related::Response {
                    poll: owned_event_id!("$poll:hs.test"),
                    answers: vec!["a".to_owned(), "b".to_owned()],
                }
            );
        }
    }

    #[test]
    fn both_end_shapes_parse() {
        for kind in [STABLE_END, UNSTABLE_END] {
            let json = event(kind, &json!({ "m.relates_to": relates() }));
            assert_eq!(
                parse_related(&json).map(|e| e.related),
                Some(Related::End {
                    poll: owned_event_id!("$poll:hs.test")
                })
            );
        }
    }

    #[test]
    fn an_empty_selection_is_a_response() {
        let json = event(
            STABLE_RESPONSE,
            &json!({ "m.relates_to": relates(), "m.selections": [] }),
        );
        assert!(matches!(
            parse_related(&json).map(|e| e.related),
            Some(Related::Response { answers, .. }) if answers.is_empty()
        ));
    }

    #[test]
    fn malformed_or_unrelated_events_are_none() {
        let no_relation = event(STABLE_RESPONSE, &json!({ "m.selections": ["a"] }));
        let not_strings = event(
            STABLE_RESPONSE,
            &json!({ "m.relates_to": relates(), "m.selections": [1] }),
        );
        let thread = event(
            STABLE_END,
            &json!({ "m.relates_to": { "rel_type": "m.thread", "event_id": "$poll:hs.test" } }),
        );
        let message = event("m.room.message", &json!({ "m.relates_to": relates() }));
        for json in [no_relation, not_strings, thread, message] {
            assert_eq!(parse_related(&json), None);
        }
    }

    #[test]
    fn redactions_parse_in_both_places() {
        let old = json!({
            "type": "m.room.redaction", "event_id": "$x:hs.test", "sender": "@bob:hs.test",
            "origin_server_ts": 1, "redacts": "$r:hs.test", "content": {},
        })
        .to_string();
        let new = json!({
            "type": "m.room.redaction", "event_id": "$x:hs.test", "sender": "@bob:hs.test",
            "origin_server_ts": 1, "content": { "redacts": "$r:hs.test" },
        })
        .to_string();
        for json in [old, new] {
            assert_eq!(
                parse_related(&json).map(|e| e.related),
                Some(Related::Redaction {
                    redacts: owned_event_id!("$r:hs.test")
                })
            );
        }
    }

    #[test]
    fn the_transaction_in_unsigned_is_read() {
        let json = json!({
            "type": STABLE_RESPONSE,
            "event_id": "$r:hs.test",
            "sender": "@bob:hs.test",
            "origin_server_ts": 42,
            "unsigned": { "transaction_id": "t1" },
            "content": { "m.relates_to": relates(), "m.selections": ["a"] },
        })
        .to_string();
        assert_eq!(
            parse_related(&json).and_then(|e| e.txn),
            Some(OwnedTransactionId::from("t1"))
        );
        let without = event(
            STABLE_RESPONSE,
            &json!({ "m.relates_to": relates(), "m.selections": ["a"] }),
        );
        assert_eq!(parse_related(&without).and_then(|e| e.txn), None);
    }

    const ROOM: &str = "!polls:hs.test";

    fn room() -> OwnedRoomId {
        OwnedRoomId::try_from(ROOM).expect("a room ID")
    }

    fn poll() -> OwnedEventId {
        owned_event_id!("$poll:hs.test")
    }

    /// A store where the room's polls are kept and the poll has a watch
    /// tagged `tag`, whose first back-fill is running.
    fn active(tag: u64) -> Store {
        let mut store = Store::default();
        store.rooms.insert(room());
        store.polls.entry(room()).or_default().insert(
            poll(),
            Entry {
                kept: Vec::new(),
                watch: BackfillWatch::begun(),
                tag,
                published: None,
            },
        );
        store.next_tag = tag + 1;
        store
    }

    fn note_of(txn: &str, answers: &[&str]) -> Queued {
        Queued {
            poll: poll(),
            txn: OwnedTransactionId::from(txn),
            event: None,
            answers: answers.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    /// The echo of a response of the account's own, by sync.
    fn echo(id: &str, txn: Option<&str>) -> RelatedEvent {
        RelatedEvent {
            id: OwnedEventId::try_from(id).expect("an event ID"),
            sender: owned_user_id!("@me:hs.test"),
            ts: 5,
            txn: txn.map(OwnedTransactionId::from),
            related: Related::Response {
                poll: poll(),
                answers: vec!["a".to_owned()],
            },
        }
    }

    impl EndTaken {
        fn wait(self) -> Option<RetryWait> {
            match self {
                Self::Taken(wait) => wait,
                Self::Stale => None,
            }
        }
    }

    fn txns(store: &Store) -> Vec<String> {
        store
            .queued
            .get(&room())
            .into_iter()
            .flatten()
            .map(|q| q.txn.to_string())
            .collect()
    }

    /// The aggregator-ordering race: the queue's report that the server
    /// took a response reaches the store before the actor noted it. The
    /// report is kept, the note finds it and learns its event, and the
    /// echo by that event drops the note.
    #[test]
    fn a_report_before_its_note_is_found_by_the_note() {
        let mut store = active(0);
        let event = owned_event_id!("$sent:hs.test");
        sent(&mut store, &room(), &OwnedTransactionId::from("t1"), &event);
        note(&mut store, &room(), note_of("t1", &["a"]));
        assert_eq!(
            store.queued.get(&room()).map(|n| n[0].event.clone()),
            Some(Some(event)),
            "the note learnt its event from the kept report"
        );
        assert!(store.reports.get(&room()).is_some_and(VecDeque::is_empty));
        assert!(keep(&mut store, &room(), echo("$sent:hs.test", None), None));
        assert_eq!(
            txns(&store),
            Vec::<String>::new(),
            "the echo dropped the note"
        );
    }

    fn no_rights() -> Rights {
        Rights {
            own: Some(owned_user_id!("@me:hs.test")),
            levels: None,
        }
    }

    /// Bug B262: an echo drops the note of a response and publishes the
    /// response under one lock, so whoever takes the lock next finds the
    /// answer in one of the two.
    #[test]
    fn an_echo_moves_its_answer_from_the_notes_to_what_is_published() {
        let mut store = active(0);
        note(&mut store, &room(), note_of("t1", &["a"]));
        let changed = keep_and_publish(
            &mut store,
            &Keys::default(),
            &no_rights(),
            &room(),
            echo("$e1:hs.test", Some("t1")),
        );
        assert!(changed);
        assert_eq!(txns(&store), Vec::<String>::new());
        let published = store.polls[&room()][&poll()]
            .published
            .clone()
            .expect("published with the note's going");
        assert_eq!(
            published
                .responses
                .iter()
                .map(|r| r.answers.clone())
                .collect::<Vec<_>>(),
            [vec!["a".to_owned()]]
        );
    }

    /// A cancellation reported before the note keeps the response from
    /// being noted at all.
    #[test]
    fn a_cancel_before_its_note_keeps_it_from_being_noted() {
        let mut store = active(0);
        cancelled(&mut store, &room(), &OwnedTransactionId::from("t1"));
        note(&mut store, &room(), note_of("t1", &["a"]));
        assert_eq!(txns(&store), Vec::<String>::new());
    }

    /// The lagged broadcast: the report that the server took the response
    /// never arrives, and the echo carries the note's transaction, which
    /// drops the note.
    #[test]
    fn an_echo_with_the_notes_transaction_drops_it() {
        let mut store = active(0);
        note(&mut store, &room(), note_of("t1", &["a"]));
        note(&mut store, &room(), note_of("t2", &["b"]));
        assert!(keep(
            &mut store,
            &room(),
            echo("$e1:hs.test", Some("t1")),
            None
        ));
        assert_eq!(txns(&store), ["t2"], "only the echoed note went");
    }

    /// An echo kept before the actor's note, with its transaction: the
    /// response is among the events held, and is not noted.
    #[test]
    fn an_echo_kept_before_the_note_keeps_it_from_being_noted() {
        let mut store = active(0);
        assert!(keep(
            &mut store,
            &room(),
            echo("$e1:hs.test", Some("t1")),
            None
        ));
        note(&mut store, &room(), note_of("t1", &["a"]));
        assert_eq!(txns(&store), Vec::<String>::new());
    }

    /// A note is made once for one transaction, from the actor or from
    /// the queue.
    #[test]
    fn a_transaction_is_noted_once() {
        let mut store = active(0);
        note(&mut store, &room(), note_of("t1", &["a"]));
        note(&mut store, &room(), note_of("t1", &["a"]));
        assert_eq!(txns(&store), ["t1"]);
    }

    /// What the queue held when the actor started to watch it was queued
    /// before every response the actor noted that it does not hold: those
    /// come first, in the queue's order, and a note the actor made of one
    /// of them keeps the event it learnt.
    #[test]
    fn held_responses_come_before_later_notes() {
        let mut store = active(0);
        note(&mut store, &room(), note_of("mine", &["a"]));
        note(&mut store, &room(), note_of("later", &["b"]));
        sent(
            &mut store,
            &room(),
            &OwnedTransactionId::from("mine"),
            &owned_event_id!("$mine:hs.test"),
        );
        held(
            &mut store,
            &room(),
            vec![note_of("earlier", &["a", "b"]), note_of("mine", &["a"])],
        );
        assert_eq!(txns(&store), ["earlier", "mine", "later"]);
        assert_eq!(
            queued_answers(&store, &room(), &poll()),
            [vec!["a", "b"], vec!["a"], vec!["b"]]
        );
        assert_eq!(
            store.queued.get(&room()).map(|n| n[1].event.clone()),
            Some(Some(owned_event_id!("$mine:hs.test")))
        );
    }

    /// Nothing is noted, and no report kept, for a room whose polls are
    /// not kept.
    #[test]
    fn an_inactive_room_keeps_no_notes_or_reports() {
        let mut store = Store::default();
        note(&mut store, &room(), note_of("t1", &["a"]));
        held(&mut store, &room(), vec![note_of("t2", &["a"])]);
        cancelled(&mut store, &room(), &OwnedTransactionId::from("t3"));
        assert!(store.queued.is_empty() && store.reports.is_empty());
    }

    /// Every event the room's queue sends is reported, so the reports no
    /// note matched are bounded, the oldest dropped first.
    #[test]
    fn unmatched_reports_are_bounded() {
        let mut store = active(0);
        for n in 0..UNMATCHED_REPORTS + 6 {
            sent(
                &mut store,
                &room(),
                &OwnedTransactionId::from(format!("t{n}")),
                &owned_event_id!("$other:hs.test"),
            );
        }
        let reports = store.reports.get(&room()).expect("reports");
        assert_eq!(reports.len(), UNMATCHED_REPORTS);
        assert_eq!(
            reports.front().map(|r| r.txn().to_string()),
            Some("t6".to_owned())
        );
    }

    /// A failed back-fill of the poll's watch gives the core's wait, which
    /// is between 30 and 60 seconds after the first failure (PL-21); the
    /// wait, when over, asks for the next back-fill under the next number
    /// (PL-22).
    #[test]
    fn a_failed_end_waits_and_the_wait_asks_again() {
        let mut store = active(7);
        let first = Run {
            room: room(),
            poll: poll(),
            tag: 7,
            run: 0,
        };
        let wait = take_end(&mut store, &first, false, 12_345)
            .wait()
            .expect("a wait");
        assert!((30..=60).contains(&wait.secs), "{}", wait.secs);
        assert_eq!(wait.failure, 1);
        let next = take_due(&mut store, &room(), &poll(), 7, wait.failure).expect("asked");
        assert_eq!(next.run, 1);
        assert!(current(&store, &next));
    }

    /// A room's polls are dropped and kept again while a back-fill and a
    /// wait of the old watch are out: the new watch starts at number 0 with
    /// no failure, as the old one did, and only the tag tells them apart.
    /// The old back-fill's end, its events and its wait reach nothing.
    #[test]
    fn a_dropped_watchs_reports_reach_no_later_watch() {
        let mut store = active(0);
        let old = Run {
            room: room(),
            poll: poll(),
            tag: 0,
            run: 0,
        };
        let wait = take_end(&mut store, &old, false, 1).wait().expect("a wait");
        let _again = take_due(&mut store, &room(), &poll(), 0, wait.failure).expect("asked");
        // Dropped, kept again, and the new watch's first back-fill fails.
        store = store_after_drop(store);
        let new = Run {
            room: room(),
            poll: poll(),
            tag: 1,
            run: 0,
        };
        let new_wait = take_end(&mut store, &new, false, 2)
            .wait()
            .expect("the new watch's wait");
        assert_eq!(new_wait.failure, 1);
        // The old watch's reports.
        assert!(matches!(
            take_end(&mut store, &old, true, 3),
            EndTaken::Stale
        ));
        assert!(take_due(&mut store, &room(), &poll(), 0, wait.failure).is_none());
        assert!(!current(&store, &old));
        assert!(!keep(
            &mut store,
            &room(),
            echo("$old:hs.test", None),
            Some(0)
        ));
        let entry = store
            .polls
            .get(&room())
            .and_then(|p| p.get(&poll()))
            .expect("the new entry");
        assert_eq!(
            entry.kept.len(),
            0,
            "the old back-fill's event was not kept"
        );
        assert!(matches!(entry.watch.standing(), Backfill::Failed));
        // The new watch's own wait still asks.
        assert!(take_due(&mut store, &room(), &poll(), 1, new_wait.failure).is_some());
    }

    /// The store as dropping the room's polls and keeping them again
    /// leaves it, with the poll's row shown again: a new watch, with the
    /// next tag.
    fn store_after_drop(mut store: Store) -> Store {
        let tag = store.next_tag;
        store.polls.remove(&room());
        store.queued.remove(&room());
        store.reports.remove(&room());
        store.polls.entry(room()).or_default().insert(
            poll(),
            Entry {
                kept: Vec::new(),
                watch: BackfillWatch::begun(),
                tag,
                published: None,
            },
        );
        store.next_tag = tag + 1;
        store
    }
}
