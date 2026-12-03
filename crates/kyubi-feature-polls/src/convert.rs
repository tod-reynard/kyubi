// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Conversion between a poll row and `kyubi_core::poll`
//! ([verification.md §26](../../../docs/verification.md#26-poll-tally)).
//!
//! A poll's start is parsed from its row's latest JSON, under either name,
//! with ruma's content types; its related events come from the account
//! actor on the row ([`PollRelations`]). This module interns them into the
//! core's [`Poll`], [`PollEnd`] and [`PollResponse`], asks the core
//! [`tally`], [`may_end`] and [`results_visible`], and puts the answers into
//! a [`PollView`] the renderer draws. It counts nothing itself (D15).
//!
//! Interning follows §26: users are the actor's `UserKey`s; an answer's key
//! is the position of the first answer the start event lists under its
//! ID, so two answers listed under one ID share a key, and a selection that
//! names no listed answer gets [`UNKNOWN_ANSWER`], which no answer has.

use kyubi_core::poll::{
    Poll, PollEnd, PollKind, PollResponse, PollTally, may_end, results_visible, tally,
};
use kyubi_matrix::account::polls::PollRelations;
use kyubi_matrix::account::rows::TimelineRow;
use ruma::events::poll::start::{PollContentBlock, PollKind as RumaKind};
use ruma::events::poll::unstable_start::UnstablePollStartContentBlock;

/// The key of a selection that names no answer of the poll.
pub const UNKNOWN_ANSWER: u64 = u64::MAX;

/// A poll's start, as its row's JSON describes it.
#[derive(Clone, PartialEq, Eq)]
pub struct Start {
    /// The question's plain text.
    pub question: String,
    /// The listed answers, in order: ID and plain text. ruma keeps the
    /// first 20, as MSC3381 asks.
    pub answers: Vec<(String, String)>,
    /// Its kind.
    pub kind: PollKind,
    /// How many answers one user may select.
    pub max_selections: u64,
}

impl std::fmt::Debug for Start {
    /// Without the question and answers, which are message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Start")
            .field("answers", &self.answers.len())
            .field("max_selections", &self.max_selections)
            .finish_non_exhaustive()
    }
}

/// The core's kind of a ruma poll kind: one it does not know is
/// `Unknown`, which the core treats as undisclosed (PL-11).
fn kind(kind: &RumaKind) -> PollKind {
    match kind {
        RumaKind::Disclosed => PollKind::Disclosed,
        RumaKind::Undisclosed => PollKind::Undisclosed,
        _ => PollKind::Unknown,
    }
}

/// The plain text of an extensible text block, or else its first
/// representation.
fn plain(text: &ruma::events::message::TextContentBlock) -> String {
    text.find_plain()
        .map(str::to_owned)
        .or_else(|| text.iter().next().map(|t| t.body.clone()))
        .unwrap_or_default()
}

/// Parses a poll start from an event's JSON: the unstable block
/// (`org.matrix.msc3381.poll.start`) or the stable one (`m.poll`), from the
/// content or, for an edit, its `m.new_content`. `None` when neither
/// parses.
pub fn parse_start(json: &str) -> Option<Start> {
    let event: serde_json::Value = serde_json::from_str(json).ok()?;
    let content = event.get("content")?;
    let content = content.get("m.new_content").unwrap_or(content);
    if let Some(block) = content.get("org.matrix.msc3381.poll.start") {
        let block: UnstablePollStartContentBlock = serde_json::from_value(block.clone()).ok()?;
        return Some(Start {
            question: block.question.text.clone(),
            answers: block
                .answers
                .iter()
                .map(|a| (a.id.clone(), a.text.clone()))
                .collect(),
            kind: kind(&block.kind),
            max_selections: block.max_selections.into(),
        });
    }
    let block: PollContentBlock = serde_json::from_value(content.get("m.poll")?.clone()).ok()?;
    Some(Start {
        question: plain(&block.question.text),
        answers: block
            .answers
            .iter()
            .map(|a| (a.id.clone(), plain(&a.text)))
            .collect(),
        kind: kind(&block.kind),
        max_selections: block.max_selections.into(),
    })
}

/// The key of an answer ID: the position of the first listed answer with
/// that ID, or [`UNKNOWN_ANSWER`].
pub fn answer_key(start: &Start, id: &str) -> u64 {
    start
        .answers
        .iter()
        .position(|(listed, _)| listed == id)
        .map_or(UNKNOWN_ANSWER, |at| at as u64)
}

/// The core's inputs for a poll: its start, its creator, and its related
/// events in the order the actor learnt them.
pub fn core_inputs(
    start: &Start,
    creator: u64,
    relations: &PollRelations,
) -> (Poll, Vec<PollEnd>, Vec<PollResponse>) {
    let poll = Poll {
        answers: start
            .answers
            .iter()
            .map(|(id, _)| answer_key(start, id))
            .collect(),
        max_selections: start.max_selections,
        creator,
    };
    let ends = relations
        .ends
        .iter()
        .map(|end| PollEnd {
            sender: end.sender.0,
            ts: end.ts,
            can_redact: end.can_redact,
        })
        .collect();
    let responses = relations
        .responses
        .iter()
        .map(|response| PollResponse {
            sender: response.sender.0,
            ts: response.ts,
            selections: response
                .answers
                .iter()
                .map(|id| answer_key(start, id))
                .collect(),
        })
        .collect();
    (poll, ends, responses)
}

/// One answer as the renderer draws it.
#[derive(Clone, PartialEq, Eq)]
pub struct AnswerView {
    /// Its ID, which a vote names.
    pub id: String,
    /// Its text.
    pub text: String,
    /// How many users' votes count for it, when the results are shown.
    pub votes: Option<usize>,
    /// Whether the account's own vote counts for it.
    pub mine: bool,
}

/// A poll as the renderer draws it: every answer the core gave.
#[derive(Clone, PartialEq, Eq)]
pub struct PollView {
    /// The question.
    pub question: String,
    /// The answers the poll has (the first 20 listed), in order.
    pub answers: Vec<AnswerView>,
    /// Whether the poll closed (PL-2).
    pub closed: bool,
    /// Whether the results are shown (PL-11).
    pub visible: bool,
    /// How many users voted, when the results are shown (PL-8).
    pub voters: Option<usize>,
    /// Whether the account may end it, and it is still open (PL-1).
    pub may_end: bool,
    /// Whether every related event the server holds was loaded; when not,
    /// the view says the result may be incomplete.
    pub complete: bool,
    /// Whether the account voted.
    pub voted: bool,
}

impl std::fmt::Debug for PollView {
    /// Without the question and answers, which are message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PollView")
            .field("answers", &self.answers.len())
            .field("closed", &self.closed)
            .field("visible", &self.visible)
            .field("voters", &self.voters)
            .field("may_end", &self.may_end)
            .field("complete", &self.complete)
            .field("voted", &self.voted)
            .finish_non_exhaustive()
    }
}

impl PollView {
    /// The view of a poll from its start, its creator and its relations:
    /// every count, the closing, who may end it and whether results show
    /// are the core's answers.
    pub fn new(start: &Start, creator: u64, relations: &PollRelations) -> Self {
        let (poll, ends, responses) = core_inputs(start, creator, relations);
        let PollTally {
            closed_at,
            votes,
            voters,
        } = tally(&poll, &ends, &responses);
        let closed = closed_at.is_some();
        let visible = results_visible(start.kind, closed);
        let own = relations.own.map(|u| u.0);
        let mine = |list: &[u64]| own.is_some_and(|o| list.contains(&o));
        let answers = start
            .answers
            .iter()
            .zip(&votes)
            .map(|((id, text), list)| AnswerView {
                id: id.clone(),
                text: text.clone(),
                votes: visible.then_some(list.len()),
                mine: mine(list),
            })
            .collect();
        Self {
            question: start.question.clone(),
            answers,
            closed,
            visible,
            voters: visible.then_some(voters.len()),
            may_end: !closed && own.is_some_and(|o| may_end(creator, o, relations.own_can_redact)),
            complete: relations.complete,
            voted: mine(&voters),
        }
    }

    /// The view of a row: `None` when its JSON holds no poll start. A row
    /// whose relations the actor has not sent yet is drawn with none.
    pub fn of_row(row: &TimelineRow, json: &str) -> Option<Self> {
        let start = parse_start(json)?;
        let creator = row.sender.map_or(0, |s| s.0);
        let empty = PollRelations::default();
        let relations = row.poll.as_deref().unwrap_or(&empty);
        Some(Self::new(&start, creator, relations))
    }

    /// The accessible label of the poll: what it asks, whether it is open,
    /// and the result where it is shown. It holds message content, as a
    /// message row's label does, and no identifier.
    pub fn label(&self) -> String {
        let state = if self.closed { "closed" } else { "open" };
        let mut label = format!("poll, {state}: {}", self.question);
        if let Some(voters) = self.voters {
            label = format!("{label}, {voters} voted");
        }
        if self.voted {
            label.push_str(", you voted");
        }
        label
    }
}
