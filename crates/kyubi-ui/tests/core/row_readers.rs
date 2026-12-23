// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whose avatar stands beside which row (component 78, RD-2 to RD-6), from
//! the sentences of
//! [D185](../../../../docs/architecture.md#decision-records) and not from the
//! specification functions: "its readers stand at the nearest drawn row
//! before it", "the newest receipt comes first", "up to three readers are
//! three avatars; of more, two are drawn", and a sender's own receipt is not.

use std::cmp::Reverse;

use kyubi_core::readers::{Receipt, readers_end, row_readers};
use proptest::prelude::*;

/// Every pattern of up to eight drawn and undrawn rows: each row's readers
/// stand at the nearest drawn row found by walking back from it.
#[test]
fn a_reader_stands_at_the_nearest_drawn_row_before() {
    for rows in 0..=8_usize {
        for pattern in 0..1_u32 << rows {
            let mut drawn = 0;
            let places: Vec<Option<usize>> = (0..rows)
                .map(|row| {
                    (pattern >> row & 1 == 1).then(|| {
                        drawn += 1;
                        drawn - 1
                    })
                })
                .collect();
            for at in 0..rows {
                let standing: Vec<usize> = (0..rows)
                    .filter(|row| (0..=*row).rev().find(|r| places[*r].is_some()) == Some(at))
                    .collect();
                let range: Vec<usize> = (at..readers_end(&places, at)).collect();
                assert_eq!(range, standing, "row {at} of {places:?}");
            }
            for past in [rows, rows + 1, usize::MAX] {
                assert_eq!(readers_end(&places, past), past, "of {places:?}");
            }
        }
    }
}

#[test]
fn up_to_three_readers_are_avatars_and_two_of_more() {
    for (readers, faces) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 2), (5, 2), (120, 2)] {
        let receipts: Vec<Receipt> = (0..readers)
            .map(|user| Receipt {
                user,
                at: Some(1_000 - user),
            })
            .collect();
        let shown = row_readers(&receipts, None);
        assert_eq!(shown.faces, faces, "of {readers}");
        assert!(shown.order.iter().copied().eq(0..receipts.len()));
        // The sender's own receipt takes nobody's place.
        let shown = row_readers(&receipts, Some(0));
        let others = readers.saturating_sub(1);
        assert_eq!(
            shown.faces,
            if others > 3 {
                2
            } else {
                usize::try_from(others).unwrap()
            }
        );
    }
}

fn time() -> impl Strategy<Value = Option<u64>> {
    prop_oneof![
        1 => Just(None),
        3 => (0_u64..4).prop_map(Some),
        1 => Just(Some(u64::MAX)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_000, .. ProptestConfig::default() })]

    /// Few distinct times, so that many are as new as each other: those stay
    /// in the order given, as the standard library's stable sort leaves them.
    #[test]
    fn the_newest_receipt_comes_first(
        times in proptest::collection::vec(time(), 0..12),
        sender in proptest::option::of(0_u64..14),
    ) {
        let receipts: Vec<Receipt> = (0..)
            .zip(&times)
            .map(|(user, at)| Receipt { user, at: *at })
            .collect();
        let mut wanted: Vec<usize> = (0..receipts.len())
            .filter(|i| Some(receipts[*i].user) != sender)
            .collect();
        // `None` is below every `Some`, so reversed it comes last.
        wanted.sort_by_key(|i| Reverse(receipts[*i].at));
        let shown = row_readers(&receipts, sender);
        prop_assert_eq!(&shown.order, &wanted);
        prop_assert_eq!(shown.faces, if wanted.len() > 3 { 2 } else { wanted.len() });
    }
}
