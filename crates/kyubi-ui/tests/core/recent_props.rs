// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::recent`, the recently run commands
//! (component 100 of verification.md;
//! [D77](../../../../docs/architecture.md#decision-records)). It is written from
//! the prose of D334 by neither Verus role, and its author has read neither the
//! module nor its section of verification.md.
//!
//! The history is compared with a model that keeps every run, and the
//! palette's order with the standard library's stable sort. The last tests
//! put both functions before `kyubi_core::command_search::command_order`, as
//! the palette does. What the palette itself lists is tested in
//! `workspace/palette_tests.rs`.

use kyubi_core::command_search::{Command, command_order};
use kyubi_core::recent::{after_run, recent_first};
use proptest::prelude::*;
use proptest::sample::select;

/// How many commands the history holds, as D334 has it.
const HELD: usize = 10;

/// The history after `runs`, the oldest run first, from an empty one.
fn history_of(runs: &[u32]) -> Vec<u32> {
    runs.iter()
        .fold(Vec::new(), |history, run| after_run(&history, *run))
}

/// The last commands of `runs`, read off all of them from the newest back:
/// each once, and no more than the history holds.
fn last_commands(runs: &[u32]) -> Vec<u32> {
    let mut last = Vec::new();
    for run in runs.iter().rev() {
        if last.len() < HELD && !last.contains(run) {
            last.push(*run);
        }
    }
    last
}

/// The entries in the order of D334, by the standard library's stable sort:
/// by the newest place of an entry's command in the history, and those whose
/// command is not in it after all others.
fn sorted(commands: &[u32], history: &[u32]) -> Vec<usize> {
    let mut entries: Vec<usize> = (0..commands.len()).collect();
    entries.sort_by_key(|entry| {
        let place = history.iter().position(|held| *held == commands[*entry]);
        place.unwrap_or(usize::MAX)
    });
    entries
}

/// A command's number: mostly one of a few, so that commands come again, and
/// sometimes one that no entry has.
fn number() -> impl Strategy<Value = u32> {
    prop_oneof![
        12 => 0..14_u32,
        1 => select(vec![1_000, u32::MAX - 1, u32::MAX]),
    ]
}

/// A history as runs do not make it: with commands held more than once,
/// longer than ten, and with numbers that no entry has.
fn any_history() -> impl Strategy<Value = Vec<u32>> {
    prop::collection::vec(number(), 0..26)
}

/// The sentences of D334 on a few commands, worked out by hand.
#[test]
fn the_record_s_own_cases() {
    // The newest first, and each once.
    assert_eq!(history_of(&[3]), [3]);
    assert_eq!(history_of(&[3, 5, 8]), [8, 5, 3]);
    assert_eq!(history_of(&[3, 5, 8, 3]), [3, 8, 5]);
    assert_eq!(history_of(&[3, 3, 3]), [3]);

    // Ten of them: the eleventh command takes the place of the oldest, and a
    // command that is among the ten takes no other's place.
    let ten: Vec<u32> = (1..=10).collect();
    assert_eq!(history_of(&ten), [10, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
    let eleven: Vec<u32> = (1..=11).collect();
    assert_eq!(history_of(&eleven), [11, 10, 9, 8, 7, 6, 5, 4, 3, 2]);
    let again: Vec<u32> = (1..=10).chain([1]).collect();
    assert_eq!(history_of(&again), [1, 10, 9, 8, 7, 6, 5, 4, 3, 2]);

    // The recent commands the palette offers now stand first, the latest
    // ahead, and the others follow in the table's order. The palette does not
    // offer command 9 now.
    let table = [20, 21, 22, 23, 24];
    assert_eq!(recent_first(&table, &[]), [0, 1, 2, 3, 4]);
    assert_eq!(recent_first(&table, &[23, 9, 21]), [3, 1, 0, 2, 4]);
    assert_eq!(recent_first(&[], &[23, 9, 21]), [0_usize; 0]);
    // Two entries of one command keep the table's order between them.
    assert_eq!(recent_first(&[20, 21, 22, 21], &[22, 21]), [2, 1, 3, 0]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// After every run of a random row of them, the history holds the
    /// commands run last, as the model reads them off all runs.
    #[test]
    fn runs_leave_the_last_commands(
        runs in (2..16_u32).prop_flat_map(|few| prop::collection::vec(0..few, 0..50)),
    ) {
        let mut history = Vec::new();
        for (at, run) in runs.iter().enumerate() {
            history = after_run(&history, *run);
            prop_assert_eq!(&history, &last_commands(&runs[..=at]), "after run {}", at);
        }
    }

    /// From a history that no run makes, the command run comes first and is
    /// moved out of every place it had. Every other command stays at each of
    /// its places, a repeated one too, and the result is cut to ten.
    #[test]
    fn a_run_on_any_history(
        history in any_history(),
        other in number(),
        held in any::<prop::sample::Index>(),
        is_held in any::<bool>(),
    ) {
        let command = if is_held && !history.is_empty() {
            *held.get(&history)
        } else {
            other
        };
        let mut wanted = history.clone();
        wanted.retain(|held| *held != command);
        wanted.insert(0, command);
        wanted.truncate(HELD);
        prop_assert_eq!(after_run(&history, command), wanted);
    }

    /// Random entries, some of one command, before a random history: the
    /// order is the stable sort's. A command that the history holds twice
    /// counts by its latest run.
    #[test]
    fn entries_stand_as_the_stable_sort_has_them(
        commands in prop::collection::vec(0..16_u32, 0..30),
        history in any_history(),
    ) {
        prop_assert_eq!(recent_first(&commands, &history), sorted(&commands, &history));
    }
}

/// The words of `text`, which is in lower case with single spaces.
fn words(text: &str) -> Vec<Vec<u32>> {
    text.split_whitespace().map(code_points).collect()
}

fn code_points(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}

/// An entry of the palette: its title, its hidden words and the number of its
/// command.
type Entry = (String, String, u32);

fn searched((title, hidden, _): &Entry) -> Command {
    Command {
        title: words(title),
        hidden: words(hidden),
        text: code_points(&format!("{title} {hidden}")),
    }
}

/// What the palette lists for `typed`, as places in the table: the entries are
/// put in the order of D334 once, and the search is given them in that order.
/// A query with `::` in it has no terms, as D550 has it.
fn listed(typed: &str, table: &[Entry], history: &[u32]) -> Vec<usize> {
    let numbers: Vec<u32> = table.iter().map(|(.., number)| *number).collect();
    let opened = recent_first(&numbers, history);
    let entries: Vec<Command> = opened.iter().map(|at| searched(&table[*at])).collect();
    let terms = if typed.contains("::") {
        Vec::new()
    } else {
        words(typed)
    };
    command_order(&terms, &code_points(typed), &entries)
        .into_iter()
        .map(|at| opened[at])
        .collect()
}

/// Titles and hidden words by how well they fit `logs`, the best first, read
/// off D550. The last fits in no way, and the query's letters are not in it.
const LOGS: [(&str, &str); 7] = [
    ("logs of today", "app"),
    ("open the logs", "app"),
    ("open the log", "app"),
    ("open it", "logs"),
    ("open it", "log"),
    ("open the catalogs", "app"),
    ("quit", "app"),
];

/// The same for a query that is looked for by its letters alone: D550 lists a
/// text that has them together before one that has them scattered.
const LETTERS: [(&str, &str); 3] = [
    ("open", "app::log"),
    ("open", "app::l o g"),
    ("quit", "nothing"),
];

/// The table of entries that fit as `fits` says, and how well each does.
fn table_of(kinds: &[(&str, &str)], fits: &[(usize, u32)]) -> Vec<Entry> {
    fits.iter()
        .map(|(fit, number)| {
            let (title, hidden) = kinds[*fit];
            (title.to_owned(), hidden.to_owned(), *number)
        })
        .collect()
}

/// The entries that fit, the best first, and in the order of D334 where two
/// fit equally well. `none` is the fit of those that are not listed.
fn by_fit(fits: &[(usize, u32)], history: &[u32], none: usize) -> Vec<usize> {
    let numbers: Vec<u32> = fits.iter().map(|(_, number)| *number).collect();
    let mut wanted = sorted(&numbers, history);
    wanted.retain(|at| fits[*at].0 != none);
    wanted.sort_by_key(|at| fits[*at].0);
    wanted
}

/// Words of few letters, so that many entries fit a query, and many equally
/// well.
fn text(words: std::ops::Range<usize>) -> impl Strategy<Value = String> {
    prop::collection::vec("[abs]{1,4}", words).prop_map(|words| words.join(" "))
}

/// A command typed for stands before a recent one that fits less well, and a
/// recent one stands first among its equals.
#[test]
fn a_recent_command_among_the_logs() {
    let fits = [(2, 0), (1, 1), (2, 2), (6, 3), (2, 4), (1, 5)];
    let table = table_of(&LOGS, &fits);
    let history = history_of(&[5, 2, 3, 4]);
    assert_eq!(listed("", &table, &history), [4, 3, 2, 5, 0, 1]);
    assert_eq!(listed("logs", &table, &history), [5, 1, 4, 2, 0]);
    assert_eq!(listed("logs", &table, &[]), [1, 5, 0, 2, 4]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// Before anything is typed, the commands just run stand first, the
    /// latest ahead, and the others keep the table's order.
    #[test]
    fn nothing_typed_lists_what_was_run_first(
        table in prop::collection::vec((text(1..4), text(0..3), 0..16_u32), 0..20),
        runs in prop::collection::vec(0..18_u32, 0..30),
    ) {
        let numbers: Vec<u32> = table.iter().map(|(.., number)| *number).collect();
        let wanted = sorted(&numbers, &last_commands(&runs));
        prop_assert_eq!(listed("", &table, &history_of(&runs)), wanted);
    }

    /// Entries whose fit is known: the better fit stands first whatever was
    /// run, and the recent ones stand first among those that fit equally.
    #[test]
    fn a_recent_command_is_first_among_its_equals(
        fits in prop::collection::vec((0..LOGS.len(), 0..12_u32), 0..20),
        runs in prop::collection::vec(0..14_u32, 0..20),
    ) {
        let none = LOGS.len() - 1;
        prop_assert_eq!(
            listed("logs", &table_of(&LOGS, &fits), &history_of(&runs)),
            by_fit(&fits, &last_commands(&runs), none)
        );
    }

    /// The same where no word is looked for and the letters decide.
    #[test]
    fn a_recent_command_among_scattered_letters(
        fits in prop::collection::vec((0..LETTERS.len(), 0..12_u32), 0..20),
        runs in prop::collection::vec(0..14_u32, 0..20),
    ) {
        let none = LETTERS.len() - 1;
        prop_assert_eq!(
            listed("app::log", &table_of(&LETTERS, &fits), &history_of(&runs)),
            by_fit(&fits, &last_commands(&runs), none)
        );
    }

    /// Random entries and queries, where the search itself says which of two
    /// entries fits better: the one it puts first whichever of them the table
    /// has first. What was run changes no such pair and lists no other
    /// entries, and it decides every pair that fits equally well.
    #[test]
    fn what_was_run_decides_between_equals_alone(
        typed in text(1..3),
        table in prop::collection::vec((text(1..4), text(0..3), 0..8_u32), 0..8),
        runs in prop::collection::vec(0..10_u32, 0..12),
    ) {
        let list = listed(&typed, &table, &history_of(&runs));
        let mut entries = list.clone();
        entries.sort_unstable();
        let mut without = listed(&typed, &table, &[]);
        without.sort_unstable();
        prop_assert_eq!(entries, without);

        let numbers: Vec<u32> = table.iter().map(|(.., number)| *number).collect();
        let opened = sorted(&numbers, &last_commands(&runs));
        let place = |entry: usize| opened.iter().position(|at| *at == entry);
        for (at, first) in list.iter().enumerate() {
            for second in &list[at + 1..] {
                let one_way = [table[*first].clone(), table[*second].clone()];
                let other_way = [table[*second].clone(), table[*first].clone()];
                let fits_better = listed(&typed, &one_way, &[]) == [0, 1]
                    && listed(&typed, &other_way, &[]) == [1, 0];
                prop_assert!(
                    fits_better || (listed(&typed, &other_way, &[]) == [0, 1]
                        && place(*first) < place(*second)),
                    "{} before {} in {:?}", first, second, list
                );
            }
        }
    }
}
