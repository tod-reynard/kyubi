// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::message_search` (component 103 of
//! verification.md, MS-1 to MS-10; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the implementer of the search, by neither Verus role, from
//! D360 and D361 and without reading the specification functions. Each rule
//! is worked out again with the standard library's own `split`, `contains`,
//! `starts_with` and sort. What the shell owes the core is tested beside it,
//! in `account/search_tests.rs`. Tested here, verified in `kyubi-core`.

use std::cmp::Reverse;

use kyubi_core::message_search::{
    EditSeen, Hit, Span, excerpt, hit_put, loads_on, message_found, standing_edit, text_spans,
};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

fn codes(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}

/// The words of a query, and whether each is a filter.
fn words(query: &str) -> impl Iterator<Item = (&str, bool)> {
    query
        .split([' ', '\t'])
        .filter(|word| !word.is_empty())
        .map(|word| (word, word.starts_with("from:") || word.starts_with("has:")))
}

/// Queries of words that often occur, filters whole and begun, and filters
/// not yet filters, with one or more separators anywhere.
fn query() -> impl Strategy<Value = String> {
    let word = select(vec![
        "a",
        "b",
        "ab",
        "aa",
        "aba",
        "茶",
        "a茶",
        "from:",
        "from:a",
        "from:ab",
        "from:b",
        "from",
        "has:",
        "has:i",
        "has:image",
        "has:link",
        "has",
        "xhas:i",
    ]);
    let gap = select(vec![" ", "\t", "  ", " \t "]);
    let edge = select(vec!["", " ", "\t"]);
    (vec((word, gap), 0..4), edge.clone(), edge).prop_map(|(words, before, after)| {
        let mut query = before.to_owned();
        for (at, (word, gap)) in words.iter().enumerate() {
            if at > 0 {
                query.push_str(gap);
            }
            query.push_str(word);
        }
        query + after
    })
}

/// Texts of few letters, now and then with what looks like a filter.
fn text() -> impl Strategy<Value = String> {
    let piece = select(vec![
        "a",
        "a",
        "b",
        "b",
        "茶",
        " ",
        "\t",
        "from:a",
        "has:image",
    ]);
    vec(piece, 0..10).prop_map(|pieces| pieces.concat())
}

fn marks() -> impl Strategy<Value = Vec<String>> {
    let mark = select(vec![
        "from:ab",
        "from:b",
        "from:@a",
        "has:image",
        "has:link",
        "a",
        "",
    ]);
    vec(mark.prop_map(str::to_owned), 0..4)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// Every word finds the message, and there is one.
    #[test]
    fn a_message_is_found_by_every_word(query in query(), text in text(), marks in marks()) {
        let expected = words(&query).next().is_some()
            && words(&query).all(|(word, filter)| {
                if filter {
                    marks.iter().any(|mark| mark.starts_with(word))
                } else {
                    text.contains(word)
                }
            });
        let marks: Vec<Vec<u32>> = marks.iter().map(|mark| codes(mark)).collect();
        prop_assert_eq!(message_found(&codes(&query), &codes(&text), &marks), expected);
    }

    /// What is highlighted is what the words cover, in spans that rise and
    /// do not touch.
    #[test]
    fn the_words_places_are_highlighted(query in query(), text in text()) {
        let len = text.chars().count();
        let mut expected = vec![false; len];
        for (word, _) in words(&query).filter(|(_, filter)| !filter) {
            let mut rest = text.chars();
            for place in 0..len {
                if rest.as_str().starts_with(word) {
                    expected[place..place + word.chars().count()].fill(true);
                }
                rest.next();
            }
        }
        let mut drawn = vec![false; len];
        let mut before: Option<usize> = None;
        for Span { start, end } in text_spans(&codes(&query), &codes(&text)) {
            prop_assert!(start < end && end <= len);
            prop_assert!(before.is_none_or(|before| before < start), "spans touch");
            drawn[start..end].fill(true);
            before = Some(end);
        }
        prop_assert_eq!(drawn, expected);
    }

    /// Hits put in one by one are all of them sorted, newest first and those
    /// of one time as they came, cut to the limit.
    #[test]
    fn the_newest_hits_are_kept(times in vec(0_u64..5, 0..12), limit in 0_usize..8) {
        let mut kept = Vec::new();
        let mut all: Vec<(u64, u64)> = Vec::new();
        for (time, message) in times.into_iter().zip(0..) {
            hit_put(&mut kept, Hit { time, message }, limit);
            all.push((time, message));
            let mut expected = all.clone();
            expected.sort_by_key(|(time, _)| Reverse(*time));
            expected.truncate(limit);
            let kept: Vec<(u64, u64)> = kept.iter().map(|hit| (hit.time, hit.message)).collect();
            prop_assert_eq!(kept, expected);
        }
    }
}

/// Every part of a text of up to thirteen code points: as long as fits, and
/// of the parts that long the one that begins nearest to a quarter of the
/// width before the span.
#[test]
fn the_part_shown_is_the_nearest_that_fits() {
    let signed = |place: usize| i64::try_from(place).expect("a small number");
    for len in 0..=13_usize {
        for width in 0..=15 {
            for first in std::iter::once(None).chain((0..=15).map(Some)) {
                let span = first.map(|start| Span {
                    start,
                    end: start + 1,
                });
                let part = excerpt(len, span, width);
                let begins = signed(first.unwrap_or(0)) - signed(width / 4);
                let expected = (0..=len.saturating_sub(width))
                    .min_by_key(|start| (signed(*start) - begins).abs())
                    .expect("0 is among them");
                assert_eq!(
                    (part.start, part.end),
                    (expected, expected + width.min(len)),
                    "{width} of {len}, first {first:?}"
                );
            }
        }
    }
}

/// Every list of up to four edits, at three times, valid or not.
#[test]
fn the_last_of_the_newest_valid_edits_stands() {
    let mut lists: Vec<Vec<(bool, u64)>> = vec![Vec::new()];
    let mut checked = 0;
    while let Some(list) = lists.pop() {
        let edits: Vec<EditSeen> = list
            .iter()
            .map(|(valid, time)| EditSeen {
                valid: *valid,
                time: *time,
            })
            .collect();
        // `max_by_key` answers the last of equal ones.
        let expected = (0..list.len())
            .filter(|at| list[*at].0)
            .max_by_key(|at| list[*at].1);
        assert_eq!(standing_edit(&edits), expected, "{list:?}");
        checked += 1;
        if list.len() < 4 {
            for edit in [true, false]
                .into_iter()
                .flat_map(|v| (0..3).map(move |t| (v, t)))
            {
                lists.push(list.iter().copied().chain([edit]).collect());
            }
        }
    }
    assert_eq!(checked, 1 + 6 + 36 + 216 + 1296);
}

/// Another page is asked for only while nothing ends the loading.
#[test]
fn loading_goes_on_until_something_ends_it() {
    for flags in 0..8_u8 {
        let [brought, reached_start, failed] = [1, 2, 4].map(|bit| flags & bit != 0);
        for left in [0, 1, 2, u32::MAX] {
            assert_eq!(
                loads_on(brought, reached_start, failed, left),
                flags == 0 && left != 0,
                "{brought} {reached_start} {failed} {left}"
            );
        }
    }
}
