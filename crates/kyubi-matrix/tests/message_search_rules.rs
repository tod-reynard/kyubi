// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::message_search` (component 103 of
//! verification.md, MS-1 to MS-10 and MS-15 to MS-21; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the implementer of the search, by neither Verus role, from
//! D360, D361 and D892 and without reading the specification functions; MS-15
//! to MS-21 have one author for both, so there it only repeats the rules in
//! the standard library's words. Each rule
//! is worked out again with the standard library's own `split`, `contains`,
//! `starts_with` and sort. What the shell owes the core is tested beside it,
//! in `account/search_tests.rs`. Tested here, verified in `kyubi-core`.

use std::cmp::Reverse;

use kyubi_core::message_search::{
    EditSeen, Hit, Place, Span, Stretch, Tally, excerpt, found_by, found_together, hit_put, joined,
    loads_on, message_found, message_wanted, narrowing, place_wanted, standing_edit, text_spans,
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

/// Words on where and when to look, whole and half typed, among others.
fn wide_query() -> impl Strategy<Value = Vec<&'static str>> {
    vec(
        select(vec![
            "a",
            "from:a",
            "in:",
            "in:a",
            "in:ab",
            "in:b",
            "account:",
            "account:a",
            "account:b",
            "before:2025",
            "before:2024-2",
            "before:2024-02-30",
            "before:",
            "after:2023-12-31",
            "after:2024-02-29",
            "after:x",
            "in",
            "xin:a",
        ]),
        0..5,
    )
}

/// A year, a month and a day.
type Date = (u16, u8, u8);

/// The first day of a date and the first after it, for those above that are
/// dates.
fn days(date: &str) -> Option<(Date, Date)> {
    Some(match date {
        "2025" => ((2025, 1, 1), (2026, 1, 1)),
        "2024-2" => ((2024, 2, 1), (2024, 3, 1)),
        "2023-12-31" => ((2023, 12, 31), (2024, 1, 1)),
        "2024-02-29" => ((2024, 2, 29), (2024, 3, 1)),
        _ => return None,
    })
}

proptest! {
    #[test]
    fn a_query_is_taken_apart_word_by_word(words in wide_query()) {
        let query = words.join(" ");
        let read = narrowing(&codes(&query));
        let about = |word: &str| {
            ["in:", "account:", "before:", "after:"].iter().any(|start| word.starts_with(start))
        };
        let rest: String = read.rest.iter().filter_map(|c| char::from_u32(*c)).collect();
        let left: Vec<&str> = words.iter().copied().filter(|word| !about(word)).collect();
        prop_assert_eq!(rest.split_whitespace().collect::<Vec<_>>(), left);
        let of = |start: &str| {
            let dates: Vec<_> = words.iter().filter_map(|w| w.strip_prefix(start)).map(days).collect();
            dates
        };
        let (before, after) = (of("before:"), of("after:"));
        let day = |day: kyubi_core::message_search::Day| (day.year, day.month, day.day);
        prop_assert_eq!(read.end.map(day), before.iter().flatten().map(|d| d.0).min());
        prop_assert_eq!(read.first.map(day), after.iter().flatten().map(|d| d.1).max());
        prop_assert_eq!(read.unread, before.iter().chain(&after).any(Option::is_none));
        let named = ["in:", "account:"].iter().any(|start| {
            words.iter().any(|word| word.strip_prefix(start).is_some_and(|name| !name.is_empty()))
        });
        prop_assert_eq!(read.narrows, named || read.first.is_some() || read.end.is_some());
    }

    #[test]
    fn a_place_is_wanted_by_every_word_about_it(
        words in wide_query(),
        names in vec(select(vec!["a", "ab", "b", "abc"]), 0..3),
    ) {
        for (place, start) in [(Place::Room, "in:"), (Place::Account, "account:")] {
            let marks: Vec<String> = names.iter().map(|name| format!("{start}{name}")).collect();
            let coded: Vec<Vec<u32>> = marks.iter().map(|mark| codes(mark)).collect();
            let wanted = words
                .iter()
                .filter(|word| word.starts_with(start) && word.len() > start.len())
                .all(|word| marks.iter().any(|mark| mark.starts_with(word)));
            prop_assert_eq!(place_wanted(&codes(&words.join(" ")), place, &coded), wanted);
        }
    }

    #[test]
    fn a_message_is_wanted_in_the_stretch_alone(
        query in query(),
        text in text(),
        narrows in any::<bool>(),
        time in 0_u64..5,
        from in proptest::option::of(0_u64..5),
        until in proptest::option::of(0_u64..5),
    ) {
        let (query, text) = (codes(&query), codes(&text));
        let inside = from.is_none_or(|from| from <= time) && until.is_none_or(|until| time < until);
        let empty = query.iter().all(|c| [u32::from(' '), u32::from('\t')].contains(c));
        let found = if empty { narrows } else { message_found(&query, &text, &[]) };
        let wanted = message_wanted(&query, narrows, &text, &[], time, Stretch { from, until });
        prop_assert_eq!(wanted, inside && found);
    }

    /// The numbers have one time each, as those of the shell do.
    #[test]
    fn lists_are_joined_as_a_set_sorted_by_time(
        lists in vec(vec(0_u64..12, 0..6), 0..4),
        most in 0_usize..8,
    ) {
        let hit = |message: u64| Hit { time: message / 2, message };
        let lists: Vec<Vec<Hit>> = lists
            .into_iter()
            .map(|mut list| {
                list.sort_by_key(|message| Reverse(*message));
                list.dedup();
                list.into_iter().map(hit).collect()
            })
            .collect();
        let mut all: Vec<Hit> = Vec::new();
        for hit in lists.iter().flatten() {
            if !all.contains(hit) {
                all.push(*hit);
            }
        }
        // A stable sort: of one time the first listed stays first.
        all.sort_by_key(|hit| Reverse(hit.time));
        let one = joined(&lists, most);
        prop_assert_eq!(one.different, all.len());
        all.truncate(most);
        prop_assert_eq!(&one.hits, &all);
        for hit in &all {
            let holders: Vec<usize> = (0..lists.len()).filter(|at| lists[*at].contains(hit)).collect();
            prop_assert_eq!(found_by(&lists, hit.message), holders);
        }
        let tallies: Vec<Tally> = lists
            .iter()
            .map(|list| Tally { found: list.len(), listed: list.len() })
            .collect();
        let total = found_together(&tallies, one.different);
        prop_assert!(total.exact);
        prop_assert_eq!(total.most, one.different);
    }
}
