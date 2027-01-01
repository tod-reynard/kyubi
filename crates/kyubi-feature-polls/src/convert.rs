// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Conversion between a poll row and `kyubi_core::poll`
//! ([verification.md §26](../../../docs/verification.md#26-poll-tally)).
//!
//! A poll's start is parsed from its row's latest JSON, under either name,
//! and its related events, which come from the account actor on the row
//! ([`PollRelations`]), are interned into the core's inputs by
//! `kyubi_matrix::account::poll_start` (re-exported here), which the
//! actor's vote path uses too. This module asks the core [`tally`],
//! [`may_end`] and [`results_visible`] and puts the answers into a
//! [`PollView`] the renderer draws. It counts nothing itself (D15).

use kyubi_core::poll::{PollTally, may_end, results_visible, tally};
pub use kyubi_matrix::account::poll_start::{
    Start, UNKNOWN_ANSWER, answer_key, core_inputs, parse_start,
};
use kyubi_matrix::account::polls::PollRelations;
use kyubi_matrix::account::rows::TimelineRow;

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
    /// Whether one vote may name several of the answers.
    pub several: bool,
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
            .field("several", &self.several)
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
            several: start.max_selections > 1 && start.answers.len() > 1,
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
    /// how many voted where results show, and whether the account voted.
    /// It holds message content, as a message row's label does, and no
    /// identifier.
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
