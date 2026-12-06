// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The core's ballot for a toggle (`kyubi_core::poll::next_ballot`, PL-13 to
//! PL-16) against a model written here, and against the core's own tally:
//! what a toggle sends is what the tally counts. The draft check
//! (`check_poll_draft`, PL-17) on its bounds. The whole of a vote
//! (`vote_ballot`, PL-18 and PL-19, D67) against a model of the tally's
//! count for one user written here: no vote before the back-fill ended or
//! after it failed, and a vote that starts from the account's own response
//! queued last. Tested here, verified in `kyubi-core`.

use std::collections::BTreeSet;

use kyubi_core::poll::{
    Backfill, BallotRefusal, DraftFault, MAX_ANSWERS, Poll, PollEnd, PollResponse, VoteRefusal,
    check_poll_draft, next_ballot, tally, vote_ballot,
};
use proptest::prelude::*;

/// The voter in every case.
const VOTER: u64 = 7;

/// The ballot a toggle sends, written without the core: the selections the
/// tally would count as a set, then the answer taken out or put in.
fn model(
    answers: &[u64],
    max: u64,
    closed: bool,
    counted: &[u64],
    answer: u64,
) -> Result<BTreeSet<u64>, BallotRefusal> {
    let answers: BTreeSet<u64> = answers.iter().copied().take(MAX_ANSWERS).collect();
    if closed {
        return Err(BallotRefusal::Closed);
    }
    if !answers.contains(&answer) {
        return Err(BallotRefusal::UnknownAnswer);
    }
    let mut held: BTreeSet<u64> = BTreeSet::new();
    for key in counted {
        if answers.contains(key) && u64::try_from(held.len()).unwrap_or(u64::MAX) < max {
            held.insert(*key);
        }
    }
    if held.remove(&answer) {
        return Ok(held);
    }
    if max == 1 {
        return Ok(BTreeSet::from([answer]));
    }
    if u64::try_from(held.len()).unwrap_or(u64::MAX) >= max {
        return Err(BallotRefusal::Full);
    }
    held.insert(answer);
    Ok(held)
}

/// When a poll closed, written without the core: the earliest timestamp
/// among the ends its creator sent or someone who may redact (MSC3381).
fn closed_model(creator: u64, ends: &[PollEnd]) -> Option<u64> {
    ends.iter()
        .filter(|end| end.sender == creator || end.can_redact)
        .map(|end| end.ts)
        .min()
}

/// The answers the tally counts `user` for, written without the core: of
/// the user's responses in time, the latest decides, the first given among
/// those of one timestamp; a selection the poll lacks spoils it, and
/// otherwise its first `max` selections count.
fn counted_model(
    answers: &[u64],
    max: u64,
    closed_at: Option<u64>,
    responses: &[PollResponse],
    user: u64,
) -> Vec<u64> {
    let answers: Vec<u64> = answers.iter().copied().take(MAX_ANSWERS).collect();
    let mut deciding: Option<&PollResponse> = None;
    for response in responses {
        let in_time = closed_at.is_none_or(|end| response.ts <= end);
        if response.sender == user && in_time && deciding.is_none_or(|d| response.ts > d.ts) {
            deciding = Some(response);
        }
    }
    let Some(deciding) = deciding else {
        return Vec::new();
    };
    if deciding.selections.iter().any(|s| !answers.contains(s)) {
        return Vec::new();
    }
    let ballot: Vec<u64> = deciding
        .selections
        .iter()
        .copied()
        .take(usize::try_from(max).unwrap_or(usize::MAX))
        .collect();
    answers
        .iter()
        .copied()
        .filter(|answer| ballot.contains(answer))
        .collect()
}

proptest! {
    /// PL-18, PL-19: a vote is refused while the back-fill runs and after
    /// it failed, whatever else is known; otherwise it is the toggle's
    /// answer over the response queued last, or over what the tally counts
    /// the account for when none is queued.
    #[test]
    fn a_vote_waits_for_the_backfill_and_starts_from_what_is_queued(
        answers in prop::collection::vec(1_u64..=6, 0..=5),
        max in 0_u64..=4,
        ends in prop::collection::vec((1_u64..=3, 0_u64..=5, any::<bool>()), 0..=2),
        responses in prop::collection::vec(
            (6_u64..=8, 0_u64..=5, prop::collection::vec(1_u64..=8, 0..=4)),
            0..=5,
        ),
        queued in prop::collection::vec(prop::collection::vec(1_u64..=8, 0..=4), 0..=2),
        state in 0_u8..3,
        answer in 1_u64..=8,
    ) {
        let poll = Poll { answers: answers.clone(), max_selections: max, creator: 1 };
        let ends: Vec<PollEnd> = ends
            .into_iter()
            .map(|(sender, ts, can_redact)| PollEnd { sender, ts, can_redact })
            .collect();
        let responses: Vec<PollResponse> = responses
            .into_iter()
            .map(|(sender, ts, selections)| PollResponse { sender, ts, selections })
            .collect();
        let backfill = match state {
            0 => Backfill::Loading,
            1 => Backfill::Failed,
            _ => Backfill::Complete,
        };
        let sent = vote_ballot(&poll, &ends, &responses, VOTER, backfill, &queued, answer);
        let closed_at = closed_model(1, &ends);
        let start = queued.last().cloned().unwrap_or_else(|| {
            counted_model(&answers, max, closed_at, &responses, VOTER)
        });
        let expected = match backfill {
            Backfill::Loading => Err(VoteRefusal::Loading),
            Backfill::Failed => Err(VoteRefusal::Incomplete),
            Backfill::Complete => model(&answers, max, closed_at.is_some(), &start, answer)
                .map_err(VoteRefusal::Ballot),
        };
        match (&sent, &expected) {
            (Ok(ballot), Ok(set)) => {
                let as_set: BTreeSet<u64> = ballot.iter().copied().collect();
                prop_assert_eq!(&as_set, set);
                prop_assert_eq!(as_set.len(), ballot.len());
            }
            (Err(refusal), Err(model_refusal)) => prop_assert_eq!(refusal, model_refusal),
            _ => prop_assert!(false, "the core and the model disagree: {sent:?} {expected:?}"),
        }
    }

    /// PL-19 (D67): a second toggle before the first one's echo keeps the
    /// first one's answer. The first toggle's ballot is queued and not yet
    /// among the responses held; a second toggle of another answer, in a
    /// poll with room for both, sends both.
    #[test]
    fn a_second_toggle_before_the_echo_keeps_the_first_answer(
        max in 2_u64..=4,
        first in 1_u64..=6,
        second in 1_u64..=6,
    ) {
        prop_assume!(first != second);
        let poll = Poll { answers: vec![1, 2, 3, 4, 5, 6], max_selections: max, creator: 1 };
        let none: [PollResponse; 0] = [];
        let once = vote_ballot(&poll, &[], &none, VOTER, Backfill::Complete, &[], first);
        prop_assert_eq!(once.clone(), Ok(vec![first]));
        let queued = [once.unwrap_or_default()];
        let twice = vote_ballot(&poll, &[], &none, VOTER, Backfill::Complete, &queued, second);
        prop_assert_eq!(twice, Ok(vec![first, second]));
        // Without the queued response the second toggle would send the
        // second answer alone, dropping the first.
        let stale = vote_ballot(&poll, &[], &none, VOTER, Backfill::Complete, &[], second);
        prop_assert_eq!(stale, Ok(vec![second]));
    }

    #[test]
    fn a_toggle_sends_what_the_model_says_and_the_tally_counts_it(
        answers in prop::collection::vec(1_u64..=6, 0..=5),
        max in 0_u64..=4,
        closed in any::<bool>(),
        counted in prop::collection::vec(1_u64..=8, 0..=6),
        answer in 1_u64..=8,
    ) {
        let poll = Poll { answers: answers.clone(), max_selections: max, creator: 1 };
        let sent = next_ballot(&poll, closed, &counted, answer);
        let expected = model(&answers, max, closed, &counted, answer);
        match (&sent, &expected) {
            (Ok(ballot), Ok(set)) => {
                // PL-14: the answers the model holds, each once.
                let as_set: BTreeSet<u64> = ballot.iter().copied().collect();
                prop_assert_eq!(&as_set, set);
                prop_assert_eq!(as_set.len(), ballot.len());
                // PL-16: at most `max_selections`, and counted as sent.
                prop_assert!(u64::try_from(ballot.len()).unwrap_or(u64::MAX) <= max);
                let counted_now = tally(
                    &poll,
                    &[],
                    &[PollResponse { sender: VOTER, ts: 1, selections: ballot.clone() }],
                );
                for (at, key) in answers.iter().take(MAX_ANSWERS).enumerate() {
                    let votes = counted_now.votes.get(at).cloned().unwrap_or_default();
                    prop_assert_eq!(votes.contains(&VOTER), set.contains(key));
                }
            }
            (Err(refusal), Err(model_refusal)) => prop_assert_eq!(refusal, model_refusal),
            _ => prop_assert!(false, "the core and the model disagree: {sent:?} {expected:?}"),
        }
    }

    #[test]
    fn toggling_twice_gives_the_ballot_back(
        max in 2_u64..=4,
        held in prop::collection::btree_set(1_u64..=6, 0..=4),
        answer in 1_u64..=6,
    ) {
        // PL-14: an answer put in and taken out again, or taken out and put
        // back, leaves the same answers held.
        let poll = Poll { answers: vec![1, 2, 3, 4, 5, 6], max_selections: max, creator: 1 };
        let held: Vec<u64> = held
            .into_iter()
            .take(usize::try_from(max).unwrap_or(usize::MAX))
            .collect();
        if let Ok(once) = next_ballot(&poll, false, &held, answer) {
            let twice = next_ballot(&poll, false, &once, answer);
            let before: BTreeSet<u64> = held.iter().copied().collect();
            let after: Option<BTreeSet<u64>> = twice.ok().map(|b| b.into_iter().collect());
            prop_assert_eq!(after, Some(before));
        }
    }
}

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn a_draft_is_sent_only_within_its_bounds() {
    let two = texts(&["Yes", "No"]);
    assert_eq!(check_poll_draft("Tea?", &two, 1), Ok(()));
    assert_eq!(check_poll_draft("Tea?", &two, 2), Ok(()));
    assert_eq!(check_poll_draft("Tea?", &texts(&["Yes"]), 1), Ok(()));
    // The first failing condition, in order (PL-17).
    assert_eq!(check_poll_draft("", &[], 0), Err(DraftFault::NoQuestion));
    assert_eq!(
        check_poll_draft(" \t\r\n", &two, 1),
        Err(DraftFault::NoQuestion)
    );
    assert_eq!(check_poll_draft("Tea?", &[], 0), Err(DraftFault::NoAnswers));
    let twenty: Vec<String> = (1..=20).map(|n| format!("Answer {n}")).collect();
    assert_eq!(check_poll_draft("Tea?", &twenty, 20), Ok(()));
    let mut more = twenty.clone();
    more.push(String::new());
    assert_eq!(
        check_poll_draft("Tea?", &more, 1),
        Err(DraftFault::TooManyAnswers)
    );
    assert_eq!(
        check_poll_draft("Tea?", &texts(&["Yes", " "]), 0),
        Err(DraftFault::BlankAnswer)
    );
    assert_eq!(
        check_poll_draft("Tea?", &two, 0),
        Err(DraftFault::NoSelections)
    );
    assert_eq!(
        check_poll_draft("Tea?", &two, 3),
        Err(DraftFault::TooManySelections)
    );
    // Blank is spaces, tabs and line breaks alone: any other character,
    // a no-break space included, makes a text.
    assert_eq!(check_poll_draft("\u{a0}", &two, 1), Ok(()));
}
