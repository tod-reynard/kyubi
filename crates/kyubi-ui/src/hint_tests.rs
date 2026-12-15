// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of hint mode in `kyubi_core::keys` (component 15 of
//! verification.md, KT-4 to KT-8), kept in the shell that will consume it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, against the rule
//! in ui-and-keyboard.md: target counts and alphabets with the label length
//! worked out apart, reading order against a sort, and every way of typing
//! a label.
//!
//! Reading order by rows (KT-19, D79) is tested by neither Verus role
//! ([D77](../../../docs/architecture.md#decision-records)), from the
//! owner's answer to Q145: "targets whose vertical extents overlap read as
//! one row, rows go top to bottom, and targets go left to right within a
//! row". The rows are grouped here apart from the core's definition, by
//! sorting the targets by top edge and merging extents that overlap. The
//! targets hold only what that answer decides. Left out until the owner
//! answers [Q263](../../../docs/open-questions.md#for-the-user): a chain of
//! targets each overlapping the next but not all overlapping one another
//! (1), a staircase and a tall target beside two stacked ones among them;
//! edges that touch (2); a target of no height (3); and two targets of one
//! row with one left edge (4). So every target here has a height, the
//! targets of a row all cross one line, a row's last bottom edge is above
//! the next row's first top edge, and the left edges in a row differ.
//!
//! The file reads `kyubi_core` and the standard library only, so the same
//! tests can be run against `kyubi-core` as any commit left it.

use std::collections::BTreeSet;

use kyubi_core::keys::{
    HintError, HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow,
};

fn letters(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}

/// Targets at places that repeat rows, columns and whole corners. Each is
/// 20 pixels high and the rows are 25 apart, so no two rows overlap and the
/// order by top and left edge is the order by rows too (KT-19). The tests
/// of rows with tops that differ are the `kt19_` ones below.
fn targets(count: usize) -> Vec<HintTarget> {
    (0..count)
        .map(|n| {
            let n = i64::try_from(n).expect("a small count");
            let top = (n * 11) % 4 * 25;
            HintTarget {
                id: 1000 + u64::try_from(n).expect("not negative"),
                left: (n * 37) % 5 * 40 - 60,
                top,
                bottom: top + 20,
            }
        })
        .collect()
}

/// The least length of at least 1 with which `base` letters write `count`
/// labels: `max(1, ceil(log_base count))`, by multiplying.
fn wanted_len(count: usize, base: usize) -> usize {
    let mut len = 1;
    let mut reach = base;
    while reach < count {
        reach *= base;
        len += 1;
    }
    len
}

fn labels_of(count: usize, alphabet: &str) -> Vec<HintLabel> {
    match hint_labels(&targets(count), &letters(alphabet)) {
        Ok(labels) => labels,
        Err(HintError::Alphabet) => panic!("{alphabet} has two letters"),
    }
}

/// KT-4, KT-5: every target gets one label, the labels are distinct and of
/// the one least length, the targets stand in reading order, and the labels
/// follow the alphabet's order.
#[test]
fn every_target_gets_one_label_in_reading_order() {
    for alphabet in ["ab", "asdfghjkl", "aabbc", "zyxzy", "ab\u{e9}"] {
        let alphabet_letters = letters(alphabet);
        let mut distinct: Vec<u32> = Vec::new();
        for letter in &alphabet_letters {
            if !distinct.contains(letter) {
                distinct.push(*letter);
            }
        }
        for count in [0, 1, 2, 3, 4, 5, 8, 9, 10, 27, 28, 81, 82, 200] {
            let all = targets(count);
            let labels = labels_of(count, alphabet);
            assert_eq!(labels.len(), count, "{alphabet} {count}");
            // KT-4: one label a target.
            let sources: BTreeSet<usize> = labels.iter().map(|label| label.source).collect();
            assert_eq!(sources.len(), count);
            assert!(sources.iter().all(|source| *source < count));
            assert!(
                labels
                    .iter()
                    .all(|label| label.target == all[label.source].id)
            );
            // KT-4: one length, the least that gives `count` labels.
            let len = wanted_len(count, distinct.len());
            assert!(labels.iter().all(|label| label.label.len() == len));
            let texts: BTreeSet<&[u32]> = labels.iter().map(|label| &label.label[..]).collect();
            assert_eq!(texts.len(), count);
            // KT-5: reading order, by top, then left, then the given order.
            let key = |source: usize| (all[source].top, all[source].left, source);
            assert!(
                labels
                    .windows(2)
                    .all(|pair| key(pair[0].source) < key(pair[1].source))
            );
            // KT-5: the labels in the alphabet's order.
            let places = |label: &HintLabel| -> Vec<usize> {
                label
                    .label
                    .iter()
                    .map(|letter| {
                        distinct
                            .iter()
                            .position(|held| held == letter)
                            .expect("a letter of the alphabet")
                    })
                    .collect()
            };
            assert!(
                labels
                    .windows(2)
                    .all(|pair| places(&pair[0]) < places(&pair[1]))
            );
            if count > 0 {
                assert!(places(&labels[0]).iter().all(|place| *place == 0));
            }
        }
    }
}

/// KT-7: an alphabet with fewer than two distinct letters is refused, with
/// targets or without.
#[test]
fn an_alphabet_needs_two_distinct_letters() {
    for alphabet in ["", "a", "aaaa"] {
        for count in [0, 1, 5] {
            assert!(matches!(
                hint_labels(&targets(count), &letters(alphabet)),
                Err(HintError::Alphabet)
            ));
        }
    }
    assert!(hint_labels(&targets(0), &letters("ab")).is_ok_and(|labels| labels.is_empty()));
}

/// The places of the labels that start with `typed`.
fn starting_with(labels: &[HintLabel], typed: &[u32]) -> Vec<usize> {
    labels
        .iter()
        .enumerate()
        .filter(|(_, label)| label.label.starts_with(typed))
        .map(|(place, _)| place)
        .collect()
}

/// KT-6: typing a label letter by letter narrows to exactly the labels that
/// start with the typed letters and completes on the last letter;
/// `backspace` takes a letter back; `escape` and a letter that leaves no
/// label cancel.
#[test]
fn typing_narrows_and_completes() {
    let labels = labels_of(12, "asd");
    assert!(labels.iter().all(|label| label.label.len() == 3));
    for wanted in &labels {
        let mut typed: Vec<u32> = Vec::new();
        for (at, letter) in wanted.label.iter().enumerate() {
            let state = hint_narrow(&labels, &typed, HintKey::Letter(*letter));
            typed.push(*letter);
            if at + 1 == wanted.label.len() {
                assert!(
                    matches!(state, HintState::Completed { target } if target == wanted.target)
                );
            } else {
                let HintState::Narrowed {
                    typed: now,
                    remaining,
                } = state
                else {
                    panic!("more letters are needed");
                };
                assert_eq!(now, typed);
                assert_eq!(remaining, starting_with(&labels, &typed));
                assert!(remaining.len() > 1 || labels.len() < 9);
            }
        }
    }
    let first = &labels[0].label;
    // `backspace` takes the last letter back, and nothing from nothing.
    let state = hint_narrow(&labels, &first[..2], HintKey::Backspace);
    assert!(matches!(
        state,
        HintState::Narrowed { typed, remaining }
            if typed == first[..1] && remaining == starting_with(&labels, &first[..1])
    ));
    let state = hint_narrow(&labels, &[], HintKey::Backspace);
    assert!(matches!(
        state,
        HintState::Narrowed { typed, remaining }
            if typed.is_empty() && remaining.len() == labels.len()
    ));
    // `escape` cancels, wherever the typing is.
    assert!(matches!(
        hint_narrow(&labels, &first[..1], HintKey::Escape),
        HintState::Cancelled
    ));
    // A letter outside the alphabet, and one that no label goes on with.
    assert!(matches!(
        hint_narrow(&labels, &[], HintKey::Letter(u32::from('q'))),
        HintState::Cancelled
    ));
    let unused: Vec<u32> = letters("dd");
    assert_eq!(starting_with(&labels, &unused), Vec::<usize>::new());
    assert!(matches!(
        hint_narrow(&labels, &unused[..1], HintKey::Letter(unused[1])),
        HintState::Cancelled
    ));
    // With no label there is nothing to narrow to.
    assert!(matches!(
        hint_narrow(&[], &[], HintKey::Backspace),
        HintState::Cancelled
    ));
}

/// KT-4: a single target gets a label of one letter.
#[test]
fn a_single_target_gets_one_letter() {
    let labels = labels_of(1, "asdfghjkl");
    assert_eq!(labels[0].label, letters("a"));
    assert!(matches!(
        hint_narrow(&labels, &[], HintKey::Letter(u32::from('a'))),
        HintState::Completed { target: 1000 }
    ));
}

/// The places of `targets` in the order `hint_labels` labels them.
fn labelled_order(targets: &[HintTarget]) -> Vec<usize> {
    match hint_labels(targets, &letters("asdfghjkl")) {
        Ok(labels) => labels.iter().map(|label| label.source).collect(),
        Err(HintError::Alphabet) => panic!("the alphabet has nine letters"),
    }
}

/// Whether two targets' vertical extents overlap: each extent holds its
/// top edge and not its bottom edge.
fn overlap(a: &HintTarget, b: &HintTarget) -> bool {
    a.top < b.bottom && b.top < a.bottom
}

/// The rows of `targets`, grouped apart from the core: sort the targets by
/// top edge and merge each into the row before it while its extent
/// overlaps the extent the row has reached so far. Each row is a list of
/// places, ordered by left edge; the rows go top to bottom.
fn rows_by_merging(targets: &[HintTarget]) -> Vec<Vec<usize>> {
    let mut by_top: Vec<usize> = (0..targets.len()).collect();
    by_top.sort_by_key(|place| targets[*place].top);
    let mut rows: Vec<(i64, Vec<usize>)> = Vec::new();
    for place in by_top {
        let target = &targets[place];
        match rows.last_mut() {
            Some((reach, row)) if target.top < *reach => {
                *reach = (*reach).max(target.bottom);
                row.push(place);
            }
            _ => rows.push((target.bottom, vec![place])),
        }
    }
    rows.into_iter()
        .map(|(_, mut row)| {
            row.sort_by_key(|place| targets[*place].left);
            row
        })
        .collect()
}

/// Random rows built so that no reading of Q263 is needed: in each row
/// every target crosses one line, a gap of at least a pixel lies between
/// rows, and the left edges of a row differ. The targets come in a random
/// order, with their rows as places into that order.
fn banded(dice: &mut Dice) -> (Vec<HintTarget>, Vec<Vec<usize>>) {
    let mut built: Vec<(HintTarget, usize)> = Vec::new();
    let row_count = 1 + dice.roll(5);
    let mut line = i64::try_from(dice.roll(40)).expect("small") - 20;
    for row in 0..row_count {
        let mut lefts: Vec<i64> = (0..30).map(|n| n * 17 - 100).collect();
        let mut lowest = line + 1;
        for _ in 0..=dice.roll(6) {
            let left = lefts.swap_remove(dice.roll(lefts.len()));
            let up = i64::try_from(dice.roll(16)).expect("small");
            let down = 1 + i64::try_from(dice.roll(16)).expect("small");
            let target = HintTarget {
                id: 5000 + u64::try_from(built.len()).expect("small"),
                left,
                top: line - up,
                bottom: line + down,
            };
            lowest = lowest.max(target.bottom);
            built.push((target, row));
        }
        // The next row's line lies far enough below that its highest top
        // edge (15 above the line) is below this row's lowest bottom edge.
        line = lowest + 16 + i64::try_from(dice.roll(10)).expect("small");
    }
    // The shell's order: shuffled.
    let mut order: Vec<usize> = (0..built.len()).collect();
    for at in (1..order.len()).rev() {
        order.swap(at, dice.roll(at + 1));
    }
    let targets: Vec<HintTarget> = order.iter().map(|k| built[*k].0).collect();
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); row_count];
    for (place, k) in order.iter().enumerate() {
        rows[built[*k].1].push(place);
    }
    for row in &mut rows {
        row.sort_by_key(|place| targets[*place].left);
    }
    (targets, rows)
}

/// A small generator: the same numbers on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        // Knuth's MMIX constants.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let high = usize::try_from(self.0 >> 33).unwrap_or(usize::MAX);
        high % sides
    }
}

/// KT-19: over random targets with heights, in rows whose targets cross
/// one line, `hint_labels` reads the rows top to bottom and each row left
/// to right, as the rows grouped by merging overlapping extents say. In
/// most runs that order is not the order by top and left edge.
#[test]
fn kt19_random_rows_read_top_to_bottom_and_left_to_right() {
    let mut unlike_top_left = 0_u32;
    for seed in 0..500_u64 {
        let mut dice = Dice(seed);
        let (targets, built_rows) = banded(&mut dice);
        // Every two targets of a built row overlap, and none of two rows.
        for (r, row) in built_rows.iter().enumerate() {
            for a in row {
                for b in row {
                    assert!(overlap(&targets[*a], &targets[*b]), "seed {seed}");
                }
                for other in &built_rows[r + 1..] {
                    for b in other {
                        assert!(
                            targets[*a].bottom < targets[*b].top,
                            "seed {seed}: a gap between rows"
                        );
                    }
                }
            }
        }
        let rows = rows_by_merging(&targets);
        assert_eq!(rows, built_rows, "seed {seed}: the merge finds the rows");
        let wanted: Vec<usize> = rows.concat();
        assert_eq!(labelled_order(&targets), wanted, "seed {seed}: {rows:?}");
        let mut top_left: Vec<usize> = (0..targets.len()).collect();
        top_left.sort_by_key(|place| (targets[*place].top, targets[*place].left, *place));
        if top_left != wanted {
            unlike_top_left += 1;
        }
    }
    assert!(
        unlike_top_left > 300,
        "runs where rows differ from top and left: {unlike_top_left}"
    );
}

/// KT-19, Q145: two targets on one line of text whose tops differ by a
/// pixel read left to right, whichever the shell listed first; and so do a
/// tall target and a short one beside it whose extents overlap.
#[test]
fn kt19_overlapping_targets_read_left_to_right() {
    let at = |id: u64, left: i64, top: i64, bottom: i64| HintTarget {
        id,
        left,
        top,
        bottom,
    };
    // The two of Q145: the right one a pixel higher.
    let right_higher = [at(1, 300, 100, 120), at(2, 10, 101, 121)];
    assert_eq!(labelled_order(&right_higher), [1, 0]);
    let left_first = [at(2, 10, 101, 121), at(1, 300, 100, 120)];
    assert_eq!(labelled_order(&left_first), [0, 1]);
    // A tall target on the right, a short one inside its extent on the
    // left.
    let tall_and_short = [at(1, 50, 0, 100), at(2, 0, 40, 60)];
    assert_eq!(labelled_order(&tall_and_short), [1, 0]);
    // Two rows of two, apart by a gap: the lower row's targets read after
    // the upper row's, the further left one first in each.
    let two_rows = [
        at(1, 200, 10, 30),
        at(2, 20, 12, 32),
        at(3, 100, 60, 80),
        at(4, 0, 61, 81),
    ];
    assert_eq!(labelled_order(&two_rows), [1, 0, 3, 2]);
    let labels = hint_labels(&two_rows, &letters("ab")).expect("two letters");
    let ids: Vec<u64> = labels.iter().map(|label| label.target).collect();
    assert_eq!(ids, [2, 1, 4, 3]);
    let texts: Vec<Vec<u32>> = labels.into_iter().map(|label| label.label).collect();
    assert_eq!(
        texts,
        [letters("aa"), letters("ab"), letters("ba"), letters("bb")]
    );
}
