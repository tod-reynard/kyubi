// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When an open timeline asks its homeserver for a first screen of older rows
//! again, for `kyubi_core::timeline::asks_for_first_screen`.
//!
//! Every batch of up to three diffs is tried with every number of rows up to
//! one more than a screen. What is expected comes from a list to which the
//! diffs are really applied: the batch replaced the whole list when no row
//! that stood in it before is left. A few named examples follow, whose rows
//! are counted in such a list too. The author was given the rule in words and
//! the public signature, and had not read the specification functions, the
//! lemmas, the code or `docs/verification.md` (D77).

use std::iter;

use eyeball_im::{Vector, VectorDiff};
use kyubi_core::timeline::{DiffKind, asks_for_first_screen};
use kyubi_matrix::account::actor::FIRST_SCREEN;

/// Every kind of diff.
const KINDS: [DiffKind; 11] = [
    DiffKind::Append,
    DiffKind::Clear,
    DiffKind::PushFront,
    DiffKind::PushBack,
    DiffKind::PopFront,
    DiffKind::PopBack,
    DiffKind::Insert,
    DiffKind::Set,
    DiffKind::Remove,
    DiffKind::Truncate,
    DiffKind::Reset,
];

/// The most diffs in a batch.
const LONGEST_BATCH: usize = 3;
/// The most rows that are left after a batch.
const MOST_ROWS: usize = 31;

/// Where a row of the list came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// It stood in the list before the batch.
    Before,
    /// The batch brought it, even if it shows a message that was there before.
    Given,
}

/// So many rows from one place.
fn rows(from: Row, count: usize) -> Vector<Row> {
    iter::repeat_n(from, count).collect()
}

/// The number of rows in a first screen.
fn first_screen() -> usize {
    usize::from(FIRST_SCREEN)
}

/// A diff of this kind that takes away as little as such a diff can from a
/// list of `len` rows. A new kind breaks the build here.
fn smallest(kind: DiffKind, len: usize) -> VectorDiff<Row> {
    let value = Row::Given;
    match kind {
        DiffKind::Append => VectorDiff::Append {
            values: rows(value, 2),
        },
        DiffKind::Clear => VectorDiff::Clear,
        DiffKind::PushFront => VectorDiff::PushFront { value },
        DiffKind::PushBack => VectorDiff::PushBack { value },
        DiffKind::PopFront => VectorDiff::PopFront,
        DiffKind::PopBack => VectorDiff::PopBack,
        DiffKind::Insert => VectorDiff::Insert { index: 0, value },
        DiffKind::Set => VectorDiff::Set { index: 0, value },
        DiffKind::Remove => VectorDiff::Remove { index: 0 },
        DiffKind::Truncate => VectorDiff::Truncate {
            length: len.saturating_sub(1),
        },
        DiffKind::Reset => VectorDiff::Reset {
            values: rows(value, len),
        },
    }
}

/// Whether the batch leaves no row that stood in the list before it. The list
/// starts with one row more than the batch has diffs, so diffs that each take
/// one row away cannot empty it.
fn replaces_the_list(batch: &[DiffKind]) -> bool {
    let mut list = rows(Row::Before, batch.len() + 1);
    for &kind in batch {
        // An empty list has no row to set or to remove.
        if list.is_empty() && matches!(kind, DiffKind::Set | DiffKind::Remove) {
            continue;
        }
        smallest(kind, list.len()).apply(&mut list);
    }
    !list.contains(&Row::Before)
}

/// Whether a place on the screen stays empty once each row has taken one.
fn has_an_empty_place(rows: usize, screen: usize) -> bool {
    (0..screen).nth(rows).is_some()
}

/// Every batch of up to [`LONGEST_BATCH`] diffs.
fn batches() -> Vec<Vec<DiffKind>> {
    let mut all = vec![Vec::new()];
    let mut longest = all.clone();
    for _ in 0..LONGEST_BATCH {
        longest = longest
            .iter()
            .flat_map(|batch| {
                KINDS.map(|kind| {
                    let mut longer = batch.clone();
                    longer.push(kind);
                    longer
                })
            })
            .collect();
        all.extend_from_slice(&longest);
    }
    all
}

/// The cases in which an answer is not the expected one, described.
fn wrong_answers(answer: impl Fn(&[DiffKind], usize, usize, bool) -> bool) -> Vec<String> {
    let mut wrong = Vec::new();
    for batch in batches() {
        let replaced = replaces_the_list(&batch);
        for screen in [0, 1, first_screen(), MOST_ROWS] {
            for rows in 0..=MOST_ROWS {
                let short = has_an_empty_place(rows, screen);
                // Before its turn a timeline asks for nothing.
                for (fetched, expected) in [(false, false), (true, replaced && short)] {
                    if answer(&batch, rows, screen, fetched) != expected {
                        wrong.push(format!(
                            "{batch:?}, {rows} rows, screen {screen}, fetched {fetched}: \
                             expected {expected}"
                        ));
                    }
                }
            }
        }
    }
    wrong
}

/// What the timeline does when its list had `before` rows and these diffs
/// come: whether it asks for a first screen.
fn asks(before: usize, diffs: Vec<VectorDiff<Row>>, fetched: bool) -> bool {
    let mut list = rows(Row::Before, before);
    let mut batch = Vec::new();
    for diff in diffs {
        batch.push(kind_of(&diff));
        diff.apply(&mut list);
    }
    asks_for_first_screen(&batch, list.len(), first_screen(), fetched)
}

/// The case of the rule that has the diff's name.
fn kind_of(diff: &VectorDiff<Row>) -> DiffKind {
    match diff {
        VectorDiff::Append { .. } => DiffKind::Append,
        VectorDiff::Clear => DiffKind::Clear,
        VectorDiff::PushFront { .. } => DiffKind::PushFront,
        VectorDiff::PushBack { .. } => DiffKind::PushBack,
        VectorDiff::PopFront => DiffKind::PopFront,
        VectorDiff::PopBack => DiffKind::PopBack,
        VectorDiff::Insert { .. } => DiffKind::Insert,
        VectorDiff::Set { .. } => DiffKind::Set,
        VectorDiff::Remove { .. } => DiffKind::Remove,
        VectorDiff::Truncate { .. } => DiffKind::Truncate,
        VectorDiff::Reset { .. } => DiffKind::Reset,
    }
}

/// A diff that gives the whole list again, with so many rows.
fn given_again(count: usize) -> VectorDiff<Row> {
    VectorDiff::Reset {
        values: rows(Row::Given, count),
    }
}

/// A diff that adds so many rows at the end.
fn appended(count: usize) -> VectorDiff<Row> {
    VectorDiff::Append {
        values: rows(Row::Given, count),
    }
}

#[test]
fn every_short_batch_gets_the_expected_answer() {
    let wrong = wrong_answers(asks_for_first_screen);
    assert!(
        wrong.is_empty(),
        "{} wrong answers, the first: {:?}",
        wrong.len(),
        wrong.first()
    );
}

/// The expected answers are only worth something if all the batches are there
/// and both answers occur among them.
#[test]
fn the_batches_are_all_there() {
    let all = batches();
    assert_eq!(all.len(), 1 + 11 + 11 * 11 + 11 * 11 * 11);
    // Nine kinds of diff leave the list in place, whatever their order.
    let replacing = all.iter().filter(|batch| replaces_the_list(batch)).count();
    assert_eq!(replacing, all.len() - (1 + 9 + 9 * 9 + 9 * 9 * 9));
}

#[test]
fn a_list_cut_to_two_rows_is_filled_again() {
    assert!(asks(200, vec![VectorDiff::Clear, appended(2)], true));
    assert!(asks(200, vec![given_again(2)], true));
}

#[test]
fn a_whole_list_given_again_asks_for_nothing() {
    assert!(!asks(200, vec![given_again(200)], true));
    // Exactly a screen is enough, and one row less is not.
    assert!(!asks(200, vec![given_again(first_screen())], true));
    assert!(asks(200, vec![given_again(first_screen() - 1)], true));
}

#[test]
fn a_cut_before_the_turn_asks_for_nothing() {
    assert!(!asks(200, vec![VectorDiff::Clear, appended(2)], false));
    assert!(!asks(200, vec![given_again(2)], false));
}

#[test]
fn a_cut_hidden_in_a_batch_of_three_is_seen() {
    let value = Row::Given;
    for cut in [VectorDiff::Clear, given_again(0)] {
        let hidden = vec![
            VectorDiff::PushBack { value },
            cut,
            VectorDiff::PushBack { value },
        ];
        assert!(asks(200, hidden, true));
    }
}

/// The rows are counted after the whole batch, not at the cut.
#[test]
fn a_cut_filled_by_its_own_batch_asks_for_nothing() {
    let refilled = vec![VectorDiff::Clear, appended(first_screen())];
    assert!(!asks(200, refilled, true));
}

/// A short list that was not replaced is not filled again.
#[test]
fn a_short_list_that_only_changes_asks_for_nothing() {
    let value = Row::Given;
    assert!(!asks(2, vec![VectorDiff::PushBack { value }], true));
    assert!(!asks(200, vec![VectorDiff::Truncate { length: 2 }], true));
    assert!(!asks(2, Vec::new(), true));
}
