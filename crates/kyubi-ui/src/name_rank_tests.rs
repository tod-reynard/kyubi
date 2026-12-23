// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::keys::rank` and `rank_named` (component
//! 15 of verification.md, KT-23 to KT-27; D77), kept in the shell that calls
//! them because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the implementer of the lists that ask them, by neither Verus
//! role, from D551's prose; the implementer had read the specification, so
//! it is only partly independent. A table worked out by hand, then random
//! texts against an order written with the standard library's string
//! searches and stable sort, in which every piece of a text is tried for the
//! span of scattered letters. `switcher_order_tests` uses that order too.
//! Tested here, verified in `kyubi-core`.

use kyubi_core::keys::{Named, rank, rank_named};
use proptest::prelude::*;

use crate::palette::fold;

/// How `query` fits one text: D551's ways, the best first, with the span
/// where its letters are scattered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    Whole,
    Start,
    LaterWord,
    Inside,
    Scattered(usize),
}

/// Whether the letters of `query` are in `text` in their order.
fn has_letters(query: &[char], text: &[char]) -> bool {
    let mut rest = text.iter();
    query.iter().all(|c| rest.any(|t| t == c))
}

/// Whether a word starts after `mark`.
fn ends_a_word(mark: char) -> bool {
    mark.is_ascii() && !mark.is_ascii_alphanumeric()
        || ('\u{2010}'..='\u{206F}').contains(&mark)
        || ('\u{3000}'..='\u{303F}').contains(&mark)
}

fn fit(query: &str, text: &str) -> Option<Fit> {
    if query.is_empty() || text == query {
        return Some(Fit::Whole);
    }
    if text.starts_with(query) {
        return Some(Fit::Start);
    }
    let letters: Vec<char> = text.chars().collect();
    let query: Vec<char> = query.chars().collect();
    let places = letters.windows(query.len()).enumerate();
    let mut places = places
        .filter(|(_, piece)| *piece == query)
        .map(|(at, _)| at)
        .peekable();
    if places.peek().is_some() {
        let word = places.any(|at| at > 0 && ends_a_word(letters[at - 1]));
        return Some(if word { Fit::LaterWord } else { Fit::Inside });
    }
    (1..=letters.len())
        .find(|span| {
            letters
                .windows(*span)
                .any(|piece| has_letters(&query, piece))
        })
        .map(Fit::Scattered)
}

/// The step of D551's list a fit is on, from 1, and its span.
fn step(query: &str, fit: Fit, of_the_name: bool) -> (u32, usize) {
    let (name, other, span) = match fit {
        Fit::Whole => (1, 3, 0),
        Fit::Start => (2, 5, 0),
        Fit::LaterWord => (4, 7, 0),
        Fit::Inside => (6, 8, 0),
        Fit::Scattered(span) if span <= 2 * query.chars().count() => (9, 10, span),
        Fit::Scattered(span) => (11, 12, span),
    };
    (if of_the_name { name } else { other }, span)
}

/// The places of the `entries`, each a name and another text, that `query`
/// lists, in D551's order. All texts are case-folded.
pub(crate) fn by_hand(query: &str, entries: &[(String, String)]) -> Vec<usize> {
    let mut found: Vec<((u32, usize), usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(at, (name, other))| {
            let name = fit(query, name).map(|fit| step(query, fit, true));
            let other = fit(query, other).map(|fit| step(query, fit, false));
            Some((name.into_iter().chain(other).min()?, at))
        })
        .collect();
    if found.iter().any(|((step, _), _)| *step <= 10) {
        found.retain(|((step, _), _)| *step <= 10);
    }
    found.sort_by_key(|(worth, _)| *worth);
    found.into_iter().map(|(_, at)| at).collect()
}

/// The core's answer over names and what else finds them.
fn core(query: &str, entries: &[(String, String)]) -> Vec<usize> {
    let named: Vec<Named> = entries
        .iter()
        .map(|(name, other)| Named {
            name: fold(name),
            other: fold(other),
        })
        .collect();
    rank_named(&fold(query), &named)
}

fn entry((name, other): (&str, &str)) -> (String, String) {
    (name.to_owned(), other.to_owned())
}

/// One entry for each step of D551, given the worst first.
#[test]
fn each_step_by_hand() {
    let loose = [("bo", "a long night"), ("a long night", "bo")].map(entry);
    let better = [
        ("cy", "anxn"),
        ("axnn", "cy"),
        ("eve", "hannah"),
        ("dave", "x-ann"),
        ("joanna", "j"),
        ("carl", "annie"),
        ("mary ann", "m"),
        ("bob", "ann"),
        ("annette", "n"),
        ("ann", "x"),
    ]
    .map(entry);
    assert_eq!(core("ann", &loose), [1, 0]);
    let all = [&loose[..], &better[..]].concat();
    let best_first: Vec<usize> = (2..all.len()).rev().collect();
    assert_eq!(core("ann", &all), best_first, "and nothing loose");
    assert_eq!(by_hand("ann", &loose), [1, 0]);
    assert_eq!(by_hand("ann", &all), best_first);
    // Closer letters first, and equals as they are given.
    let names = ["axxbx", "axb", "xaxb", "b"].map(fold);
    assert_eq!(rank(&fold("ab"), &names), [1, 2, 0]);
    assert_eq!(rank(&[], &names), [0, 1, 2, 3]);
}

/// Short texts of few letters and marks, so that every step and ties are
/// common.
fn text() -> impl Strategy<Value = String> {
    "[abb1 \\-–é]{0,9}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn the_core_ranks_as_by_hand(
        query in prop_oneof!["[ab]{0,4}", text()],
        entries in prop::collection::vec((text(), text()), 0..9),
    ) {
        prop_assert_eq!(core(&query, &entries), by_hand(&query, &entries));
        // `rank` is the same without another text, which an empty one is
        // for a query that is not empty.
        let names: Vec<Vec<u32>> = entries.iter().map(|(name, _)| fold(name)).collect();
        let alone: Vec<(String, String)> = entries
            .iter()
            .map(|(name, _)| (name.clone(), String::new()))
            .collect();
        prop_assert_eq!(rank(&fold(&query), &names), by_hand(&query, &alone));
    }
}
