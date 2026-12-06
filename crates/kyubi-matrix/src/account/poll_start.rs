// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Conversion between a poll's row and `kyubi_core::poll`
//! ([verification.md §26](../../../../docs/verification.md#26-poll-tally)).
//!
//! A poll's start is parsed from its row's latest JSON, under either name,
//! with ruma's content types; its related events are what the actor keeps
//! ([`PollRelations`]). This module interns them into the core's [`Poll`],
//! [`PollEnd`] and [`PollResponse`]. The polls module draws a poll from
//! them, and the actor's `Respond` path asks the core's `vote_ballot` with
//! them for the ballot a toggle sends ([`ballot`]): whether the account
//! can vote yet, which ballot the vote starts from and what the toggle
//! makes of it are all the core's (D67, PL-13 to PL-19). It counts nothing
//! itself (D15).
//!
//! Interning follows §26: users are the actor's `UserKey`s; an answer's key
//! is the position of the first answer the start event lists under its
//! ID, so two answers listed under one ID share a key, and a selection that
//! names no listed answer gets [`UNKNOWN_ANSWER`], which no answer has.
//!
//! Moved here from the polls module's `convert` on 2026-12-06, so the
//! ballot is decided next to the send, where the relations are current.

use kyubi_core::poll::{Backfill, Poll, PollEnd, PollKind, PollResponse, VoteRefusal, vote_ballot};
use matrix_sdk::ruma::events::message::TextContentBlock;
use matrix_sdk::ruma::events::poll::start::{PollContentBlock, PollKind as RumaKind};
use matrix_sdk::ruma::events::poll::unstable_start::UnstablePollStartContentBlock;

use super::polls::PollRelations;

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
fn plain(text: &TextContentBlock) -> String {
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

/// Which answer a vote toggles: by its ID, as a button names it, or by its
/// number from 1 in the poll's list, as a key binding names it (answer IDs
/// are random, so a binding cannot name one).
#[derive(Clone, PartialEq, Eq)]
pub enum AnswerRef {
    /// The answer's ID.
    Id(String),
    /// The answer's number, from 1.
    Number(u64),
}

impl std::fmt::Debug for AnswerRef {
    /// Without the ID, which the poll's sender chose.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id(_) => f.write_str("Id"),
            Self::Number(n) => f.debug_tuple("Number").field(n).finish(),
        }
    }
}

/// The key of the answer `answer` names: [`UNKNOWN_ANSWER`] for an ID the
/// poll does not list or a number past its answers.
pub fn answer_ref_key(start: &Start, answer: &AnswerRef) -> u64 {
    match answer {
        AnswerRef::Id(id) => answer_key(start, id),
        AnswerRef::Number(number) => number
            .checked_sub(1)
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| start.answers.get(at))
            .map_or(UNKNOWN_ANSWER, |(id, _)| answer_key(start, id)),
    }
}

/// The ballot the account sends when the user toggles `answer` of a poll,
/// as the answer IDs to send, or why it sends none: the core's
/// `vote_ballot` (PL-13 to PL-19) over the poll, the related events the
/// actor holds, where their back-fill stands, and the answers of each
/// response of the account's own that is not among them yet, in the order
/// queued. This converts and decides nothing: the tally, the ballot the
/// vote starts from and the toggle are the core's. The keys of the core's
/// answer are positions of the start's list, so each maps back to its ID.
///
/// # Errors
///
/// The core's [`VoteRefusal`] (PL-18, PL-15).
pub fn ballot(
    start: &Start,
    creator: u64,
    own: u64,
    relations: &PollRelations,
    backfill: Backfill,
    queued: &[Vec<String>],
    answer: &AnswerRef,
) -> Result<Vec<String>, VoteRefusal> {
    let (poll, ends, responses) = core_inputs(start, creator, relations);
    let queued: Vec<Vec<u64>> = queued
        .iter()
        .map(|answers| answers.iter().map(|id| answer_key(start, id)).collect())
        .collect();
    let toggled = answer_ref_key(start, answer);
    let keys = vote_ballot(&poll, &ends, &responses, own, backfill, &queued, toggled)?;
    Ok(keys
        .into_iter()
        .filter_map(|key| {
            let at = usize::try_from(key).ok()?;
            start.answers.get(at).map(|(id, _)| id.clone())
        })
        .collect())
}
