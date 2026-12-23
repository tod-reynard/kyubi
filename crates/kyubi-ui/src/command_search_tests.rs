// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::command_search` (component 122 of
//! verification.md, PA-1 to PA-7; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the palette's implementer, by neither Verus role, from D550's
//! prose, whose author it is; the implementer had read the specification, so
//! it is only partly independent. A table worked out by hand, then random
//! commands against an order written with the standard library's string
//! searches and stable sort. How scattered letters match is component 15's:
//! the model asks `kyubi_core::keys::rank`. How the palette cuts and folds
//! its texts, and what the real table gives, is tested in
//! `workspace/palette_tests.rs`. Tested here, verified in `kyubi-core`.

use kyubi_core::command_search::{Command, command_order};
use kyubi_core::keys::rank;
use proptest::prelude::*;

use crate::palette::{fold, words_of};

/// A command as a reader sees it: its title and its hidden words.
type Plain = (String, String);

fn command((title, hidden): &Plain) -> Command {
    Command {
        title: words_of(title),
        hidden: words_of(hidden),
        text: fold(&format!("{title} {hidden}")),
    }
}

/// The core's answer for `typed` over `commands`.
fn core(typed: &str, commands: &[Plain]) -> Vec<usize> {
    let commands: Vec<Command> = commands.iter().map(command).collect();
    command_order(&words_of(typed), &fold(typed), &commands)
}

/// Whether `term` is `word` in the plural.
fn is_plural(term: &str, word: &str) -> bool {
    word.chars().count() >= 3 && [format!("{word}s"), format!("{word}es")].contains(&term.into())
}

/// What `term` is worth on a command: the first of D550's five ways that one
/// of its words allows.
fn worth(term: &str, title: &[&str], hidden: &[&str]) -> Option<u32> {
    let begins = |words: &[&str]| words.iter().any(|word| word.starts_with(term));
    let plural = |words: &[&str]| words.iter().any(|word| is_plural(term, word));
    let within = term.chars().count() >= 2 && title.iter().any(|word| word.contains(term));
    [
        (begins(title), 5),
        (plural(title), 4),
        (begins(hidden), 3),
        (plural(hidden), 2),
        (within, 1),
    ]
    .into_iter()
    .find_map(|(holds, worth)| holds.then_some(worth))
}

/// The order as D550 has it, over texts in lower case whose words are apart by
/// single spaces.
fn model(typed: &str, commands: &[Plain]) -> Vec<usize> {
    let terms: Vec<&str> = typed.split_whitespace().collect();
    let mut fitting: Vec<(usize, u32, u8)> = Vec::new();
    for (at, (title, hidden)) in commands.iter().enumerate() {
        let title: Vec<&str> = title.split_whitespace().collect();
        let hidden: Vec<&str> = hidden.split_whitespace().collect();
        let worths: Option<Vec<u32>> = terms.iter().map(|t| worth(t, &title, &hidden)).collect();
        let Some(worths) = worths.filter(|worths| !worths.is_empty()) else {
            continue;
        };
        let phrases: Vec<bool> = title
            .windows(terms.len())
            .map(|run| run.iter().zip(&terms).all(|(w, t)| w.starts_with(t)))
            .collect();
        let behind = match (phrases.first(), phrases.contains(&true)) {
            (Some(true), _) => 0,
            (_, true) => 1,
            _ => 2,
        };
        fitting.push((at, worths.iter().sum(), behind));
    }
    if fitting.is_empty() {
        let texts: Vec<Vec<u32>> = commands.iter().map(|c| command(c).text).collect();
        return rank(&fold(typed), &texts);
    }
    fitting.sort_by_key(|(_, worth, behind)| (std::cmp::Reverse(*worth), *behind));
    fitting.into_iter().map(|(at, ..)| at).collect()
}

/// Seven commands whose order is read off D550.
#[test]
fn a_table_by_hand() {
    let commands = [
        ("open accounts", "sign out log out app"),
        ("open or close the details", "message"),
        ("open the log", "app"),
        ("close this group and its tabs", "layout"),
        ("invite someone", "room"),
        ("open the catalogue in a tab", "go to"),
        ("sort the log by time", "log"),
    ]
    .map(|(title, hidden)| (title.to_owned(), hidden.to_owned()));
    for (typed, order) in [
        // The report: titles, then hidden words, and no scattered letters.
        ("logs", vec![2, 6, 0]),
        // Inside a title's word comes last.
        ("log", vec![2, 6, 0, 5]),
        ("log open", vec![2, 0, 5]),
        ("close", vec![3, 1]),
        ("in", vec![4, 5]),
        ("open the", vec![2, 5, 1]),
        // One letter is not looked for inside words.
        ("g", vec![3, 5]),
        // Nothing fits: the letters, scattered, the closest together first.
        ("opnlg", vec![2, 5, 0, 1]),
        ("zzz", vec![]),
        ("", vec![0, 1, 2, 3, 4, 5, 6]),
    ] {
        assert_eq!(core(typed, &commands), order, "for {typed:?}");
        assert_eq!(model(typed, &commands), order, "the model, for {typed:?}");
    }
}

/// Words of few letters, `e` and `s` among them, so that matches, plurals and
/// ties are common.
fn text(words: std::ops::Range<usize>) -> impl Strategy<Value = String> {
    prop::collection::vec("[abes]{1,5}", words).prop_map(|words| words.join(" "))
}

/// Which the shell never passes: an empty term fits nothing, so the letters
/// decide, and an empty word is fitted by nothing.
#[test]
fn empty_terms_and_words() {
    let commands = [
        Command {
            title: vec![Vec::new()],
            hidden: vec![Vec::new()],
            text: fold("a b"),
        },
        command(&("ab".into(), String::new())),
    ];
    assert_eq!(command_order(&[Vec::new()], &fold("b"), &commands), [0, 1]);
    assert_eq!(command_order(&words_of("a"), &fold("a"), &commands), [1]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// The core and the model agree.
    #[test]
    fn the_core_orders_as_the_model(
        typed in text(0..4),
        commands in prop::collection::vec((text(0..5), text(0..4)), 0..9),
    ) {
        prop_assert_eq!(core(&typed, &commands), model(&typed, &commands));
    }

    /// A query made of the beginnings of a command's words, or of a word and
    /// its plural, lists that command.
    #[test]
    fn beginnings_find_their_command(
        commands in prop::collection::vec((text(1..5), text(0..4)), 1..9),
        picks in prop::collection::vec((any::<prop::sample::Index>(), 1_usize..6), 1..4),
        which in any::<prop::sample::Index>(),
    ) {
        let at = which.index(commands.len());
        let (title, hidden) = &commands[at];
        let words: Vec<&str> = title.split(' ').chain(hidden.split_whitespace()).collect();
        let typed: Vec<&str> = picks
            .iter()
            .map(|(word, letters)| {
                let word = words[word.index(words.len())];
                word.get(..*letters).unwrap_or(word)
            })
            .collect();
        prop_assert!(core(&typed.join(" "), &commands).contains(&at));
    }
}
