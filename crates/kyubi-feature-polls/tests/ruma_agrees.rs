// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The core's tally, through this crate's conversion, against ruma's
//! `compile_unstable_poll_results`, the function matrix-sdk tallies the
//! unstable polls it aggregates with (verification.md, the tests table:
//! "Poll tally"). Random polls, responses and end events, with timestamps
//! above 0, where §26 says the two agree. ruma takes the poll's end time
//! as given, so it is passed the time the core closed the poll at; that
//! the core picks the earliest end a permitted user sent is checked
//! beside it.

use std::collections::BTreeSet;

use kyubi_core::poll::{PollKind, tally};
use kyubi_feature_polls::convert::{PollView, Start, core_inputs};
use kyubi_matrix::account::polls::{EndFacts, PollRelations, ResponseFacts};
use kyubi_matrix::account::rows::UserKey;
use proptest::prelude::*;
use ruma::events::poll::unstable_start::{
    UnstablePollAnswer, UnstablePollAnswers, UnstablePollStartContentBlock,
};
use ruma::events::poll::{PollResponseData, compile_unstable_poll_results};
use ruma::{MilliSecondsSinceUnixEpoch, OwnedUserId, UInt};

const IDS: [&str; 4] = ["a", "b", "c", "d"];
const USERS: u64 = 4;

fn user(key: u64) -> OwnedUserId {
    OwnedUserId::try_from(format!("@u{key}:hs.test")).expect("a user ID")
}

fn key(user: &ruma::UserId) -> u64 {
    user.localpart()
        .trim_start_matches('u')
        .parse()
        .expect("a test user")
}

/// A selection: an answer of the poll by index, or one it lacks.
fn selection() -> impl Strategy<Value = String> {
    prop_oneof![
        8 => (0..IDS.len()).prop_map(|i| IDS[i].to_owned()),
        1 => Just("zzz".to_owned()),
    ]
}

fn responses() -> impl Strategy<Value = Vec<ResponseFacts>> {
    prop::collection::vec(
        (
            1..=USERS,
            1_u64..=12,
            prop::collection::vec(selection(), 0..=4),
        )
            .prop_map(|(sender, ts, answers)| ResponseFacts {
                sender: UserKey(sender),
                ts,
                answers,
            }),
        0..=10,
    )
}

fn ends() -> impl Strategy<Value = Vec<EndFacts>> {
    prop::collection::vec(
        (1..=USERS, 1_u64..=12, any::<bool>()).prop_map(|(sender, ts, can_redact)| EndFacts {
            sender: UserKey(sender),
            ts,
            can_redact,
        }),
        0..=3,
    )
}

proptest! {
    #[test]
    fn the_core_and_ruma_count_the_same_votes(
        answers in 2_usize..=4,
        max in 1_u64..=3,
        creator in 1..=USERS,
        responses in responses(),
        ends in ends(),
    ) {
        let start = Start {
            question: "Q".to_owned(),
            answers: IDS[..answers].iter().map(|i| ((*i).to_owned(), (*i).to_owned())).collect(),
            kind: PollKind::Disclosed,
            max_selections: max,
        };
        let relations = PollRelations {
            responses: responses.clone(),
            ends: ends.clone(),
            own: None,
            own_can_redact: false,
            complete: true,
        };
        let view = PollView::new(&start, creator, &relations);

        // The earliest end a permitted user sent closes the poll (PL-1, PL-2).
        let closed_at = ends
            .iter()
            .filter(|e| e.sender.0 == creator || e.can_redact)
            .map(|e| e.ts)
            .min();
        prop_assert_eq!(view.closed, closed_at.is_some());

        let block = UnstablePollStartContentBlock::new(
            "Q",
            UnstablePollAnswers::try_from(
                IDS[..answers]
                    .iter()
                    .map(|i| UnstablePollAnswer::new(*i, *i))
                    .collect::<Vec<_>>(),
            )
            .expect("2 to 4 answers"),
        );
        let mut block = block;
        block.max_selections = UInt::try_from(max).expect("small");
        let users: Vec<OwnedUserId> = responses.iter().map(|r| user(r.sender.0)).collect();
        let results = compile_unstable_poll_results(
            &block,
            responses.iter().zip(&users).map(|(r, u)| PollResponseData {
                sender: u,
                origin_server_ts: MilliSecondsSinceUnixEpoch(UInt::try_from(r.ts).expect("small")),
                selections: &r.answers,
            }),
            closed_at.map(|ts| MilliSecondsSinceUnixEpoch(UInt::try_from(ts).expect("small"))),
        );
        let (poll, core_ends, core_responses) = core_inputs(&start, creator, &relations);
        let counted = tally(&poll, &core_ends, &core_responses);
        for (at, answer) in view.answers.iter().enumerate() {
            let core: BTreeSet<u64> = counted.votes[at].iter().copied().collect();
            let ruma: BTreeSet<u64> = results
                .get(answer.id.as_str())
                .map_or_else(BTreeSet::new, |users| users.iter().map(|u| key(u)).collect());
            prop_assert_eq!(&core, &ruma, "answer {}", answer.id);
            prop_assert_eq!(answer.votes, Some(core.len()));
        }
    }
}
