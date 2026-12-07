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
//! response when the room's send queue takes it, and drops the note when
//! the queue reports the response cancelled, or once the event the queue
//! says the server made of it is among the events held.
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

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use kyubi_core::attachment::{Generated, generated_text};
use kyubi_core::poll::{Backfill, BallotRefusal, DraftFault, VoteRefusal, check_poll_draft};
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
use matrix_sdk::ruma::events::{AnyMessageLikeEventContent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, RoomId, TransactionId, UInt,
};
use matrix_sdk::send_queue::RoomSendQueueUpdate;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::{Timeline, TimelineItem};
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::Instrument as _;

use super::actor::SendError;
use super::poll_start::{AnswerRef, ballot, parse_start};
use super::rows::{ContentKind, Keys, RoomKey, RowContent, RowKey, TimelineRow, UserKey};
use super::send_as::{SendAs, Target};
use super::threads::ThreadKey;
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
    /// Whether the back-fill from `/relations` finished; until it does,
    /// or when it failed, older related events may be missing.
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
    /// ([`super::send_as`]): it was refused, or `composer.confirm_send`
    /// asks the user first ([`SendError::ConfirmSend`]).
    #[error(transparent)]
    SendAs(SendError),
    /// The send reached the poll path without the send-as check's permit;
    /// only the actor asks for one.
    #[error("the send was not checked")]
    NoPermit,
    /// The actor has stopped.
    #[error("the account actor has stopped")]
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

/// Parses an event that may relate to a poll: a response or an end under
/// either name, with a reference relation, or a redaction. Anything else,
/// or a response whose selections are not a list of strings (which ruma
/// also refuses), is `None`.
pub(crate) fn parse_related(json: &str) -> Option<RelatedEvent> {
    let event: serde_json::Value = serde_json::from_str(json).ok()?;
    let id = OwnedEventId::try_from(event.get("event_id")?.as_str()?).ok()?;
    let sender = OwnedUserId::try_from(event.get("sender")?.as_str()?).ok()?;
    let ts = event.get("origin_server_ts")?.as_u64()?;
    let content = event.get("content")?;
    let related = match event.get("type")?.as_str()? {
        STABLE_RESPONSE => Related::Response {
            poll: reference(content)?,
            answers: strings(content.get("m.selections")?)?,
        },
        UNSTABLE_RESPONSE => Related::Response {
            poll: reference(content)?,
            answers: strings(content.get(UNSTABLE_RESPONSE)?.get("answers")?)?,
        },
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
        related,
    })
}

/// Whether a row shows a poll's start, under either name.
pub fn is_poll_start(content: &RowContent) -> bool {
    match content {
        RowContent::Typed {
            kind: ContentKind::Poll,
        } => true,
        RowContent::OtherMessageLike { event_type } => {
            event_type == STABLE_START || event_type == UNSTABLE_START
        }
        _ => false,
    }
}

/// One related event a poll keeps.
#[derive(Clone)]
enum Kept {
    Response { answers: Vec<String> },
    End,
}

/// A response of the account's own that the room's send queue took and
/// that is not among a poll's kept events yet (PL-19).
struct Queued {
    /// The transaction the send queue queued it under.
    txn: OwnedTransactionId,
    /// The event the server made of it, once the queue said so: its echo
    /// is known by this ID.
    event: Option<OwnedEventId>,
    /// The answer IDs it selects.
    answers: Vec<String>,
}

/// One poll the actor keeps relations for.
#[derive(Default)]
struct Entry {
    /// Its related events, in the order learnt, by event ID.
    kept: Vec<(OwnedEventId, OwnedUserId, u64, Kept)>,
    /// Whether the back-fill succeeded.
    complete: bool,
    /// Whether the back-fill ended, by success or failure.
    finished: bool,
    /// What its row carries, after the last publish.
    published: Option<Arc<PollRelations>>,
    /// The account's own responses to the poll that are on their way, in
    /// the order queued.
    queued: Vec<Queued>,
}

/// The polls the actor keeps relations for, per room.
#[derive(Default)]
struct Store {
    /// The rooms where the polls module is active.
    rooms: HashSet<OwnedRoomId>,
    /// Per room, its polls by start event.
    polls: HashMap<OwnedRoomId, HashMap<OwnedEventId, Entry>>,
}

/// A request to the aggregator task.
enum Request {
    /// Back-fill a poll's relations.
    Watch(OwnedRoomId, OwnedEventId),
    /// Keep a related event that arrived by sync.
    Live(OwnedRoomId, Raw<AnySyncTimelineEvent>),
    /// The room's send queue reports that the server took the event queued
    /// under a transaction, and which event it made of it.
    Sent(OwnedRoomId, OwnedTransactionId, OwnedEventId),
    /// The room's send queue reports that an event it held was cancelled
    /// before it was sent.
    Cancelled(OwnedRoomId, OwnedTransactionId),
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
    /// Fills a converted row's [`TimelineRow::poll`] with what is known of
    /// its poll, in a room where the module is active, and asks for the
    /// poll's back-fill the first time it is seen. A local echo has no
    /// event ID yet and carries nothing.
    pub fn attach(&self, room: &RoomId, item: &TimelineItem, row: &mut TimelineRow) {
        if !is_poll_start(&row.content) {
            return;
        }
        let Some(event) = item.as_event().and_then(|e| e.event_id()) else {
            return;
        };
        let mut store = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !store.rooms.contains(room) {
            return;
        }
        let polls = store.polls.entry(room.to_owned()).or_default();
        if let Some(entry) = polls.get(event) {
            row.poll.clone_from(&entry.published);
            return;
        }
        polls.insert(event.to_owned(), Entry::default());
        drop(store);
        let _asked = self
            .requests
            .send(Request::Watch(room.to_owned(), event.to_owned()));
    }

    /// What a vote reads of the poll whose start is `poll`, in `room`, as
    /// the core's `vote_ballot` takes it: where the poll's back-fill
    /// stands, what the actor published for it, and the answers of each
    /// response of the account's own that is still on its way, in the
    /// order queued. This converts: a back-fill that has not ended is
    /// `Loading`, as is that of a poll the actor keeps nothing for, whose
    /// back-fill has not begun; one that ended is `Complete` or `Failed`
    /// as it brought every page or not.
    fn vote_facts(
        &self,
        room: &RoomId,
        poll: &OwnedEventId,
    ) -> (Backfill, Arc<PollRelations>, Vec<Vec<String>>) {
        let store = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = store.polls.get(room).and_then(|polls| polls.get(poll)) else {
            return (Backfill::Loading, Arc::default(), Vec::new());
        };
        let backfill = match (entry.finished, entry.complete) {
            (false, _) => Backfill::Loading,
            (true, true) => Backfill::Complete,
            (true, false) => Backfill::Failed,
        };
        (
            backfill,
            entry.published.clone().unwrap_or_default(),
            entry.queued.iter().map(|q| q.answers.clone()).collect(),
        )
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
        let mut store = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = store
            .polls
            .get_mut(room)
            .and_then(|polls| polls.get_mut(poll))
        {
            entry.queued.push(Queued {
                txn,
                event: None,
                answers,
            });
        }
    }

    /// A receiver of the rooms whose poll relations changed.
    pub fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changes.subscribe()
    }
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
    /// Starts the aggregator task for an account's client.
    pub fn new(client: Client, keys: Keys) -> Self {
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
    /// them, so a room turned on again back-fills afresh.
    fn room(&mut self, room: RoomKey, active: bool) {
        let Some(room_id) = self.keys.room_id(room) else {
            return;
        };
        {
            let mut store = self
                .watch
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active {
                store.rooms.insert(room_id.clone());
            } else {
                store.rooms.remove(&room_id);
                store.polls.remove(&room_id);
            }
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
                let Ok((_waiting, mut updates)) = queue.subscribe().await else {
                    return;
                };
                loop {
                    let request = match updates.recv().await {
                        Ok(RoomSendQueueUpdate::SentEvent {
                            transaction_id,
                            event_id,
                        }) => Request::Sent(id.clone(), transaction_id, event_id),
                        Ok(RoomSendQueueUpdate::CancelledLocalEvent { transaction_id }) => {
                            Request::Cancelled(id.clone(), transaction_id)
                        }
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
    /// (PL-18, PL-19, D67).
    fn ballot(&self, found: &FoundPoll, answer: &AnswerRef) -> Result<Vec<String>, PollError> {
        let start = found
            .json
            .as_deref()
            .and_then(parse_start)
            .ok_or(PollError::NoSuchPoll)?;
        let (backfill, relations, queued) =
            self.watch.vote_facts(found.room.room_id(), &found.poll);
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
            .find(|i| self.keys.row(room, generation, &i.unique_id().0) == row)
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
    tracing::info!(
        name: log_events::ACCOUNT_POLL_SENT,
        command,
        ok = result.is_ok(),
        reason = result.as_ref().err().map_or("", PollError::reason),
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
        .map_err(|_refused| PollError::Queue)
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
        .map_err(|_refused| PollError::Queue)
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
        .map_err(|_refused| PollError::Queue)
}

/// The task that back-fills and keeps poll relations.
struct Aggregator {
    client: Client,
    keys: Keys,
    watch: PollWatch,
}

impl Aggregator {
    async fn run(self, mut requests: mpsc::UnboundedReceiver<Request>) {
        let mut backfills = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                request = requests.recv() => {
                    match request {
                        None => break,
                        Some(Request::Watch(room, poll)) => {
                            let client = self.client.clone();
                            let keys = self.keys.clone();
                            let watch = self.watch.clone();
                            backfills.spawn(
                                backfill(client, keys, watch, room, poll).in_current_span(),
                            );
                        }
                        Some(Request::Sent(room, txn, event)) => {
                            sent(&self.watch, &room, &txn, &event);
                        }
                        Some(Request::Cancelled(room, txn)) => {
                            cancelled(&self.watch, &room, &txn);
                        }
                        Some(Request::Live(room, raw)) => {
                            let changed = match parse_related(raw.json().get()) {
                                Some(related) => keep(&self.watch, &room, related),
                                // The power levels decide every end's `can_redact`
                                // and the account's own.
                                None => {
                                    raw.get_field::<String>("type").ok().flatten().as_deref()
                                        == Some("m.room.power_levels")
                                }
                            };
                            if changed {
                                publish(&self.client, &self.keys, &self.watch, &room).await;
                            }
                        }
                    }
                }
                Some(_done) = backfills.join_next(), if !backfills.is_empty() => {}
            }
        }
    }
}

/// Notes that the server made `event` of the response queued under `txn`:
/// its echo is known by that ID from now on, and where the echo is among
/// the events held already, the response is no longer on its way.
fn sent(watch: &PollWatch, room: &RoomId, txn: &TransactionId, event: &OwnedEventId) {
    let mut store = watch
        .store
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(polls) = store.polls.get_mut(room) else {
        return;
    };
    for entry in polls.values_mut() {
        if entry.kept.iter().any(|(id, ..)| id == event) {
            entry.queued.retain(|q| q.txn != txn);
        } else if let Some(queued) = entry.queued.iter_mut().find(|q| q.txn == txn) {
            queued.event = Some(event.clone());
        }
    }
}

/// Forgets a response the send queue cancelled before it was sent: it is
/// no longer on its way.
fn cancelled(watch: &PollWatch, room: &RoomId, txn: &TransactionId) {
    let mut store = watch
        .store
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(polls) = store.polls.get_mut(room) else {
        return;
    };
    for entry in polls.values_mut() {
        entry.queued.retain(|q| q.txn != txn);
    }
}

/// Keeps a related event for the poll it relates to, if the room's polls
/// are kept and the poll is watched; a redaction drops the event it
/// redacts. Whether anything changed.
fn keep(watch: &PollWatch, room: &RoomId, event: RelatedEvent) -> bool {
    let mut store = watch
        .store
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(polls) = store.polls.get_mut(room) else {
        return false;
    };
    let (poll, kept) = match event.related {
        Related::Redaction { redacts } => {
            let mut changed = false;
            for entry in polls.values_mut() {
                let before = entry.kept.len();
                entry.kept.retain(|(id, ..)| *id != redacts);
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
    // The echo of a response the account queued here: it is among the
    // events held from now on, and no longer on its way (PL-19).
    entry.queued.retain(|q| q.event.as_ref() != Some(&event.id));
    if entry.kept.iter().any(|(id, ..)| *id == event.id) {
        return false;
    }
    entry.kept.push((event.id, event.sender, event.ts, kept));
    true
}

/// Back-fills one poll's relations from `/relations`, oldest first, page
/// by page, then publishes them. A failed page ends the back-fill with
/// what it has, marked incomplete.
async fn backfill(
    client: Client,
    keys: Keys,
    watch: PollWatch,
    room_id: OwnedRoomId,
    poll: OwnedEventId,
) {
    let Some(room) = client.get_room(&room_id) else {
        return;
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
        let Ok(page) = room.relations(poll.clone(), options.clone()).await else {
            ok = false;
            break;
        };
        pages += 1;
        for event in &page.chunk {
            if let Some(related) = parse_related(event.raw().json().get()) {
                let _kept = keep(&watch, &room_id, related);
            }
        }
        match page.next_batch_token {
            Some(token) if !page.chunk.is_empty() => options.from = Some(token),
            _ => break,
        }
    }
    {
        let mut store = watch
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = store.polls.get_mut(&room_id).and_then(|p| p.get_mut(&poll)) {
            entry.complete = ok;
            entry.finished = true;
        }
    }
    tracing::info!(name: log_events::ACCOUNT_POLL_BACKFILLED, ok, pages);
    publish(&client, &keys, &watch, &room_id).await;
}

/// Converts every watched poll of a room into what its row carries, with
/// the room's power levels now, and signals the rows to be converted
/// again.
async fn publish(client: &Client, keys: &Keys, watch: &PollWatch, room_id: &OwnedRoomId) {
    let Some(room) = client.get_room(room_id) else {
        return;
    };
    let levels = room.power_levels().await.ok();
    let can_redact = |user: &OwnedUserId| {
        levels
            .as_ref()
            .is_some_and(|l| l.user_can_redact_event_of_other(user))
    };
    let own = client.user_id().map(ToOwned::to_owned);
    let own_can_redact = own.as_ref().is_some_and(&can_redact);
    {
        let mut store = watch
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(polls) = store.polls.get_mut(room_id) else {
            return;
        };
        for entry in polls.values_mut() {
            let mut relations = PollRelations {
                own: own.as_deref().map(|u| keys.user(u)),
                own_can_redact,
                complete: entry.complete,
                ..PollRelations::default()
            };
            for (_, sender, ts, kept) in &entry.kept {
                match kept {
                    Kept::Response { answers } => relations.responses.push(ResponseFacts {
                        sender: keys.user(sender),
                        ts: *ts,
                        answers: answers.clone(),
                    }),
                    Kept::End => relations.ends.push(EndFacts {
                        sender: keys.user(sender),
                        ts: *ts,
                        can_redact: can_redact(sender),
                    }),
                }
            }
            entry.published = Some(Arc::new(relations));
        }
    }
    let _signalled = watch.changes.send(room_id.clone());
}

/// What a poll command answers.
pub type PollOutcome = Result<(), PollError>;

/// Where a poll command's answer arrives.
pub type PollReply = oneshot::Receiver<PollOutcome>;

/// A reply channel for a poll command.
pub fn reply() -> (oneshot::Sender<PollOutcome>, PollReply) {
    oneshot::channel()
}

/// Parsing the related events of a poll.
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
}
