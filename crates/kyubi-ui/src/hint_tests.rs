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

use std::collections::BTreeSet;

use kyubi_core::keys::{
    HintError, HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow,
};

fn letters(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}

/// Targets at places that repeat rows, columns and whole corners. Each is
/// 20 pixels high and the rows are 25 apart, so no two rows overlap and the
/// order by top and left edge is the order by rows too (KT-19).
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
