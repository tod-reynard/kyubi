// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands run lately (D334): what the history of them holds after one
//! was run, and the order it gives the command palette's entries.
//!
//! Component 100 of [verification.md](../../../docs/verification.md),
//! properties RC-1 to RC-8. A command is a number the shell gives: equal
//! numbers mean the same command with the same arguments. The shell keeps a
//! history, asks [`after_run`] for the next one when a command is run from the
//! palette, and asks [`recent_first`] once, when the palette opens, in which
//! order to hand its entries to
//! [`command_order`](crate::command_search::command_order), which lists every
//! entry as given while nothing is typed and breaks ties by the index.
//!
//! A history says what somebody did: nothing here is written to a log.
use vstd::prelude::*;

verus! {

/// How many commands the history keeps (D334): twelve entries of the palette
/// are in view, so two of the table's own stay in sight.
pub const KEPT: usize = 10;

/// RC-2. What the history holds of other commands than this one, in its order.
pub closed spec fn spec_others(history: Seq<u32>, command: u32) -> Seq<u32>
    decreases history.len(),
{
    if history.len() == 0 {
        Seq::empty()
    } else if history.last() == command {
        spec_others(history.drop_last(), command)
    } else {
        spec_others(history.drop_last(), command).push(history.last())
    }
}

/// RC-1 to RC-3. The history, the newest first, after `command` was run: the
/// command, and behind it what the history held of other commands, in its order
/// and cut so that at most `most` are kept in all. Nothing for a `most` of 0.
pub closed spec fn spec_after_run(history: Seq<u32>, command: u32, most: nat) -> Seq<u32> {
    if most == 0 {
        Seq::empty()
    } else {
        let others = spec_others(history, command);
        if others.len() < most {
            seq![command] + others
        } else {
            seq![command] + others.take(most - 1)
        }
    }
}

/// RC-4. The history once the commands of `runs` were run, the first of them
/// first, from no history on.
pub open spec fn spec_history_of(runs: Seq<u32>, most: nat) -> Seq<u32>
    decreases runs.len(),
{
    if runs.len() == 0 {
        Seq::empty()
    } else {
        spec_after_run(spec_history_of(runs.drop_last(), most), runs.last(), most)
    }
}

/// RC-6. The first place of a command in the history, or the history's length
/// where it is not in it.
pub closed spec fn spec_place(history: Seq<u32>, command: u32) -> nat
    decreases history.len(),
{
    if history.len() == 0 || history[0] == command {
        0
    } else {
        1 + spec_place(history.drop_first(), command)
    }
}

/// RC-6. Whether entry `i` stands before entry `j`: its number has the earlier
/// first place in the history, where a number that is not in it comes after
/// all that are, or the same one and `i` is the lower index.
pub closed spec fn spec_stands_before(
    commands: Seq<u32>,
    history: Seq<u32>,
    i: usize,
    j: usize,
) -> bool {
    let one = spec_place(history, commands[i as int]);
    let other = spec_place(history, commands[j as int]);
    one < other || (one == other && i < j)
}

/// RC-5 and RC-6. Whether `order` is the order of the entries: it holds the
/// index of every one, each once, and each stands before those after it.
pub closed spec fn spec_order(commands: Seq<u32>, history: Seq<u32>, order: Seq<usize>) -> bool {
    &&& forall|i: usize| #[trigger] order.contains(i) <==> i < commands.len()
    &&& order.no_duplicates()
    &&& forall|a: int, b: int|
        0 <= a < b < order.len() ==> spec_stands_before(
            commands,
            history,
            #[trigger] order[a],
            #[trigger] order[b],
        )
}

/// Whether `expected` is the order of the entries and nothing else is, for the
/// lemma in values.
pub open spec fn spec_is_the_order(
    commands: Seq<u32>,
    history: Seq<u32>,
    expected: Seq<usize>,
) -> bool {
    forall|order: Seq<usize>| #[trigger] spec_order(commands, history, order) <==> order == expected
}

// The second statements' own words (D77). They share nothing with the
// functions above.
/// Whether one of the newest `newest` places of the history holds the command.
pub open spec fn spec_run_within(history: Seq<u32>, command: u32, newest: int) -> bool {
    exists|k: int| 0 <= k < newest && k < history.len() && #[trigger] history[k] == command
}

/// Whether `one` was run after every run of `other`: at some step it was, and
/// from there on `other` was not.
pub open spec fn spec_run_since(runs: Seq<u32>, one: u32, other: u32) -> bool {
    exists|k: int|
        0 <= k < runs.len() && #[trigger] runs[k] == one && forall|l: int|
            k <= l < runs.len() ==> #[trigger] runs[l] != other
}

/// The history after a command was run. Both histories hold the newest first.
///
/// - RC-1: the command is first and nowhere else.
/// - RC-2: behind it stands what the history held of other commands, in the
///   order it had there, and nothing else. At most ten are kept in all, and
///   what is cut is the oldest.
/// - RC-3: the history may be any numbers. A command other than this one that
///   it holds twice is kept at both places, and a longer one is cut.
/// - RC-8: the function has no precondition and never panics.
pub fn after_run(history: &[u32], command: u32) -> (r: Vec<u32>)
    ensures
        r@ == spec_after_run(history@, command, KEPT as nat),
        // RC-1. The command is first,
        r@.len() > 0 && r@[0] == command,
        // and nowhere else.
        forall|k: int| 0 < k < r@.len() ==> #[trigger] r@[k] != command,
        // RC-2. At most ten are kept.
        r@.len() <= 10,
        // RC-2. A command the history does not hold goes in front of it, and
        // only the bound takes something from the end.
        !history@.contains(command) && history@.len() < 10 ==> r@ == seq![command] + history@,
        !history@.contains(command) && history@.len() >= 10 ==> r@ == seq![command] + history@.take(
            9,
        ),
        // RC-2. One that it holds at one place moves from there to the front:
        // what stood before it stands one further back, and what stood behind
        // it stays where it is.
        forall|at: int|
            0 <= at < history@.len() && #[trigger] history@[at] == command && (forall|k: int|
                0 <= k < history@.len() && k != at ==> #[trigger] history@[k] != command) ==> {
                &&& r@.len() == if history@.len() < 10 {
                    history@.len()
                } else {
                    10
                }
                &&& forall|k: int|
                    0 < k < r@.len() ==> #[trigger] r@[k] == if k <= at {
                        history@[k - 1]
                    } else {
                        history@[k]
                    }
            },
{
    let _ = (history, command);
    Vec::new()
}

/// The order of the palette's entries, those run lately first. `commands` holds
/// the number of each entry, in the table's order, and `history` the commands
/// run, the newest first. The answer holds indices into `commands`, the first
/// to show first.
///
/// - RC-5: it holds the index of every entry, each once.
/// - RC-6: the entries whose number is in the history stand before all others,
///   by the first place of their number in it; entries of one number stand by
///   the index.
/// - RC-7: the entries whose number is not in it keep the table's order. With
///   an empty history that is all of them.
/// - RC-8: the arguments leave one answer. The function has no precondition and
///   never panics: a number in the history that no entry has changes nothing,
///   and neither does a second place of one.
pub fn recent_first(commands: &[u32], history: &[u32]) -> (r: Vec<usize>)
    ensures
        spec_order(commands@, history@, r@),
        // RC-5. As many as there are entries, each an entry's, no two alike.
        r@.len() == commands@.len(),
        forall|a: int| 0 <= a < r@.len() ==> (#[trigger] r@[a]) < commands@.len(),
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] != #[trigger] r@[b],
        // RC-6. However many of the newest runs are looked at: where an entry's
        // command is among them, so is that of every entry before it.
        forall|a: int, b: int, newest: int|
            #![trigger r@[a], spec_run_within(history@, commands@[r@[b] as int], newest)]
            0 <= a < b < r@.len() && spec_run_within(history@, commands@[r@[b] as int], newest)
                ==> spec_run_within(history@, commands@[r@[a] as int], newest),
        // RC-6. Two entries of one command stand by the index,
        forall|a: int, b: int|
            0 <= a < b < r@.len() && commands@[#[trigger] r@[a] as int]
                == commands@[#[trigger] r@[b] as int] ==> r@[a] < r@[b],
        // RC-7. and so do two whose commands were not run.
        forall|a: int, b: int|
            0 <= a < b < r@.len() && !history@.contains(commands@[#[trigger] r@[a] as int])
                && !history@.contains(commands@[#[trigger] r@[b] as int]) ==> r@[a] < r@[b],
        // RC-7. With nothing run, every entry as given.
        history@.len() == 0 ==> r@ == Seq::new(commands@.len(), |i: int| i as usize),
{
    let _ = (commands, history);
    Vec::new()
}

/// RC-1 to RC-3 in values: first the first command ever run, a new one, and
/// ones that were run before.
pub proof fn lemma_rc2_histories_in_values()
    ensures
        spec_after_run(seq![], 5, 10) == seq![5u32],
        spec_after_run(seq![5, 6, 7], 8, 10) == seq![8u32, 5, 6, 7],
        spec_after_run(seq![5, 6, 7], 6, 10) == seq![6u32, 5, 7],
        spec_after_run(seq![5, 6, 7], 5, 10) == seq![5u32, 6, 7],
        // A full history loses its oldest to a new command and nothing to one
        // that it holds.
        spec_after_run(seq![5, 6, 7], 8, 3) == seq![8u32, 5, 6],
        spec_after_run(seq![5, 6, 7], 7, 3) == seq![7u32, 5, 6],
        // Room for one, and for none.
        spec_after_run(seq![5, 6, 7], 6, 1) == seq![6u32],
        spec_after_run(seq![5, 6, 7], 6, 0) == Seq::<u32>::empty(),
        // RC-3. Longer than allowed, the command among what goes or not.
        spec_after_run(seq![1, 2, 3, 4, 5], 5, 3) == seq![5u32, 1, 2],
        spec_after_run(seq![1, 2, 3, 4, 5], 6, 3) == seq![6u32, 1, 2],
        // RC-3. Commands held twice: the one run goes from every place, and
        // another stays at both, each of which counts for the bound.
        spec_after_run(seq![6, 5, 6], 6, 10) == seq![6u32, 5],
        spec_after_run(seq![5, 6, 5, 7, 6], 7, 10) == seq![7u32, 5, 6, 5, 6],
        spec_after_run(seq![5, 6, 5, 7, 6], 7, 4) == seq![7u32, 5, 6, 5],
        // The bound the history has: the eleventh command takes the place of
        // the first.
        spec_after_run(seq![10, 9, 8, 7, 6, 5, 4, 3, 2, 1], 11, KEPT as nat) == seq![
            11u32,
            10,
            9,
            8,
            7,
            6,
            5,
            4,
            3,
            2,
        ],
{
}

/// RC-4. What a history means that began empty and was only ever changed by
/// [`after_run`] with one bound: it holds the commands run last, each once, by
/// their last run, the latest first. A command is missing from it only while it
/// is full, and then every command it holds was run since.
pub proof fn lemma_rc4_the_commands_run_last(runs: Seq<u32>, most: nat)
    ensures
        ({
            let history = spec_history_of(runs, most);
            &&& history.len() <= most
            &&& history.no_duplicates()
            &&& forall|c: u32| #[trigger] history.contains(c) ==> runs.contains(c)
            &&& forall|a: int, b: int|
                0 <= a < b < history.len() ==> spec_run_since(
                    runs,
                    #[trigger] history[a],
                    #[trigger] history[b],
                )
            &&& history.len() < most ==> forall|c: u32| #[trigger]
                runs.contains(c) ==> history.contains(c)
            &&& forall|a: int, c: u32|
                0 <= a < history.len() && runs.contains(c) && !history.contains(c)
                    ==> #[trigger] spec_run_since(runs, history[a], c)
        }),
    decreases runs.len(),
{
}

/// RC-6 and RC-7 in values: the entries' numbers, the history, and the one
/// order there is. In the first, two entries have the number 2, and no entry
/// has the number 9.
pub proof fn lemma_rc6_orders_in_values()
    ensures
        spec_is_the_order(seq![1, 2, 3, 2, 4], seq![4, 9, 2], seq![4, 1, 3, 0, 2]),
        // The history's order, not the table's, and its newest first.
        spec_is_the_order(seq![1, 2, 3], seq![3, 1], seq![2, 0, 1]),
        // Of a number held twice the first place counts.
        spec_is_the_order(seq![1, 2, 3, 4], seq![4, 2, 4], seq![3, 1, 0, 2]),
        // Nothing run, and nothing offered.
        spec_is_the_order(seq![3, 1, 2], seq![], seq![0, 1, 2]),
        spec_is_the_order(seq![], seq![3, 1], seq![]),
{
}

/// RC-6 over both functions: once a command was run, its entry stands first
/// when the palette opens next, and of several entries of it the first one.
pub proof fn lemma_rc6_what_was_run_stands_first(
    commands: Seq<u32>,
    history: Seq<u32>,
    command: u32,
    most: nat,
    order: Seq<usize>,
)
    requires
        most > 0,
        commands.len() <= usize::MAX,
        commands.contains(command),
        spec_order(commands, spec_after_run(history, command, most), order),
    ensures
        order.len() > 0,
        order[0] < commands.len(),
        commands[order[0] as int] == command,
        forall|i: int| 0 <= i < order[0] ==> #[trigger] commands[i] != command,
{
}

/// RC-8. The arguments leave one order.
pub proof fn lemma_rc8_the_order_is_the_only_one(
    commands: Seq<u32>,
    history: Seq<u32>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_order(commands, history, one),
        spec_order(commands, history, other),
    ensures
        one == other,
{
}

} // verus!
