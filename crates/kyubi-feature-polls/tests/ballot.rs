// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The core's ballot for a toggle (`kyubi_core::poll::next_ballot`, PL-13 to
//! PL-16) against a model written here, and against the core's own tally:
//! what a toggle sends is what the tally counts. The draft check
//! (`check_poll_draft`, PL-17) on its bounds. Tested here, verified in
//! `kyubi-core`.

use std::collections::BTreeSet;

use kyubi_core::poll::{
    BallotRefusal, DraftFault, MAX_ANSWERS, Poll, PollResponse, check_poll_draft, next_ballot,
    tally,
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

proptest! {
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
