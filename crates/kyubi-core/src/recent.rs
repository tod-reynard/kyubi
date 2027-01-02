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
    let mut kept: Vec<u32> = Vec::new();
    kept.push(command);
    let mut k: usize = 0;
    while k < history.len()
        invariant
            k <= history@.len(),
            kept@ == spec_after_run(history@.take(k as int), command, KEPT as nat),
        decreases history@.len() - k,
    {
        assert(history@.take(k + 1).drop_last() =~= history@.take(k as int));
        if history[k] != command && kept.len() < KEPT {
            kept.push(history[k]);
        }
        k += 1;
    }
    proof {
        assert(history@.take(k as int) =~= history@);
        lemma_others_are_others(history@, command);
        if !history@.contains(command) {
            lemma_others_of_a_new_one(history@, command);
        }
        assert forall|at: int|
            0 <= at < history@.len() && #[trigger] history@[at] == command && (forall|k: int|
                0 <= k < history@.len() && k != at ==> #[trigger] history@[k]
                    != command) implies spec_others(history@, command) == history@.remove(at) by {
            lemma_others_of_one_held_once(history@, command, at);
        }
    }
    kept
}

/// RC-1. What is held of other commands does not hold this one.
proof fn lemma_others_are_others(history: Seq<u32>, command: u32)
    ensures
        forall|k: int|
            0 <= k < spec_others(history, command).len() ==> #[trigger] spec_others(
                history,
                command,
            )[k] != command,
    decreases history.len(),
{
    if history.len() > 0 {
        let before = spec_others(history.drop_last(), command);
        lemma_others_are_others(history.drop_last(), command);
        assert forall|k: int|
            0 <= k < spec_others(history, command).len() implies #[trigger] spec_others(
            history,
            command,
        )[k] != command by {
            assert(k < before.len() ==> before[k] != command);
        }
    }
}

/// RC-2. A history without the command holds only others.
proof fn lemma_others_of_a_new_one(history: Seq<u32>, command: u32)
    requires
        forall|k: int| 0 <= k < history.len() ==> #[trigger] history[k] != command,
    ensures
        spec_others(history, command) == history,
    decreases history.len(),
{
    if history.len() > 0 {
        lemma_others_of_a_new_one(history.drop_last(), command);
    }
}

/// RC-2. A history with the command at one place holds others at the rest.
proof fn lemma_others_of_one_held_once(history: Seq<u32>, command: u32, at: int)
    requires
        0 <= at < history.len(),
        history[at] == command,
        forall|k: int| 0 <= k < history.len() && k != at ==> #[trigger] history[k] != command,
    ensures
        spec_others(history, command) == history.remove(at),
    decreases history.len(),
{
    if at == history.len() - 1 {
        lemma_others_of_a_new_one(history.drop_last(), command);
    } else {
        lemma_others_of_one_held_once(history.drop_last(), command, at);
    }
}

/// RC-6. The first place of a command in the history, or the history's length.
fn place(history: &[u32], command: u32) -> (r: usize)
    ensures
        r == spec_place(history@, command),
{
    let mut k: usize = 0;
    while k < history.len() && history[k] != command
        invariant
            k <= history@.len(),
            forall|j: int| 0 <= j < k ==> #[trigger] history@[j] != command,
        decreases history@.len() - k,
    {
        k += 1;
    }
    proof {
        lemma_place(history@, command);
    }
    k
}

/// RC-6. The place in other words.
proof fn lemma_place(history: Seq<u32>, command: u32)
    ensures
        spec_place(history, command) <= history.len(),
        spec_place(history, command) < history.len() ==> history[spec_place(
            history,
            command,
        ) as int] == command,
        forall|k: int| 0 <= k < spec_place(history, command) ==> #[trigger] history[k] != command,
    decreases history.len(),
{
    if history.len() > 0 && history[0] != command {
        let rest = history.drop_first();
        lemma_place(rest, command);
        assert forall|k: int| 0 <= k < spec_place(history, command) implies #[trigger] history[k]
            != command by {
            assert(k > 0 ==> rest[k - 1] == history[k]);
        }
    }
}

/// RC-5 and RC-6. Whether `order` is the order of the entries whose command
/// has an earlier place than `at`, and of those with that place below `upto`.
spec fn spec_order_so_far(
    commands: Seq<u32>,
    history: Seq<u32>,
    order: Seq<usize>,
    at: int,
    upto: int,
) -> bool {
    &&& forall|i: usize| #[trigger]
        order.contains(i) <==> i < commands.len() && (spec_place(history, commands[i as int]) < at
            || spec_place(history, commands[i as int]) == at && i < upto)
    &&& order.no_duplicates()
    &&& forall|a: int, b: int|
        0 <= a < b < order.len() ==> spec_stands_before(
            commands,
            history,
            #[trigger] order[a],
            #[trigger] order[b],
        )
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
    let mut places: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < commands.len()
        invariant
            i <= commands@.len(),
            places@.len() == i,
            forall|j: int|
                0 <= j < i ==> #[trigger] places@[j] == spec_place(history@, commands@[j]),
        decreases commands@.len() - i,
    {
        places.push(place(history, commands[i]));
        i += 1;
    }
    let mut order: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    loop
        invariant_except_break
            spec_order_so_far(commands@, history@, order@, at as int, 0),
        invariant
            at <= history@.len(),
            places@.len() == commands@.len(),
            forall|j: int|
                0 <= j < commands@.len() ==> #[trigger] places@[j] == spec_place(
                    history@,
                    commands@[j],
                ),
        ensures
            spec_order_so_far(
                commands@,
                history@,
                order@,
                history@.len() as int,
                commands@.len() as int,
            ),
        decreases history@.len() - at,
    {
        let mut i: usize = 0;
        while i < places.len()
            invariant
                i <= places@.len(),
                places@.len() == commands@.len(),
                forall|j: int|
                    0 <= j < commands@.len() ==> #[trigger] places@[j] == spec_place(
                        history@,
                        commands@[j],
                    ),
                spec_order_so_far(commands@, history@, order@, at as int, i as int),
            decreases places@.len() - i,
        {
            if places[i] == at {
                proof {
                    lemma_one_more(commands@, history@, order@, at as int, i);
                }
                order.push(i);
            }
            i += 1;
        }
        if at == history.len() {
            break;
        }
        at += 1;
    }
    proof {
        assert forall|i: int| 0 <= i < commands@.len() implies spec_place(
            history@,
            #[trigger] commands@[i],
        ) <= history@.len() by {
            lemma_place(history@, commands@[i]);
        }
        lemma_the_order_in_other_words(commands@, history@, order@);
    }
    order
}

/// RC-5 and RC-6. The next entry with the place `at` goes to the end.
proof fn lemma_one_more(commands: Seq<u32>, history: Seq<u32>, order: Seq<usize>, at: int, i: usize)
    requires
        i < commands.len(),
        spec_place(history, commands[i as int]) == at,
        spec_order_so_far(commands, history, order, at, i as int),
    ensures
        spec_order_so_far(commands, history, order.push(i), at, i + 1),
{
    let next = order.push(i);
    assert forall|j: usize| #[trigger] next.contains(j) <==> order.contains(j) || j == i by {
        if order.contains(j) {
            assert(next[order.index_of(j)] == j);
        }
        assert(next[order.len() as int] == i);
    }
    assert forall|a: int| 0 <= a < order.len() implies order.contains(#[trigger] order[a]) by {}
}

/// RC-5 to RC-7. The order in the words of `recent_first`.
proof fn lemma_the_order_in_other_words(commands: Seq<u32>, history: Seq<u32>, order: Seq<usize>)
    requires
        commands.len() <= usize::MAX,
        spec_order(commands, history, order),
    ensures
        order.len() == commands.len(),
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < commands.len(),
        forall|a: int, b: int, newest: int|
            #![trigger order[a], spec_run_within(history, commands[order[b] as int], newest)]
            0 <= a < b < order.len() && spec_run_within(history, commands[order[b] as int], newest)
                ==> spec_run_within(history, commands[order[a] as int], newest),
        forall|a: int, b: int|
            0 <= a < b < order.len() && !history.contains(commands[#[trigger] order[a] as int])
                && !history.contains(commands[#[trigger] order[b] as int]) ==> order[a] < order[b],
        history.len() == 0 ==> order == Seq::new(commands.len(), |i: int| i as usize),
{
    let given = Seq::new(commands.len(), |i: int| i as usize);
    assert forall|i: usize| #[trigger] given.contains(i) <==> i < commands.len() by {
        if i < commands.len() {
            assert(given[i as int] == i);
        }
    }
    lemma_as_many(given, order);
    assert forall|a: int| 0 <= a < order.len() implies (#[trigger] order[a]) < commands.len() by {
        assert(order.contains(order[a]));
    }
    assert forall|a: int| 0 <= a < order.len() implies {
        let command = commands[#[trigger] order[a] as int];
        let place = spec_place(history, command);
        &&& place <= history.len()
        &&& place < history.len() ==> history[place as int] == command
        &&& forall|k: int| 0 <= k < place ==> #[trigger] history[k] != command
    } by {
        lemma_place(history, commands[order[a] as int]);
    }
    if history.len() == 0 {
        lemma_rc8_the_order_is_the_only_one(commands, history, order, given);
    }
}

/// RC-5. Two lists of the same indices, each once, are as long.
proof fn lemma_as_many(one: Seq<usize>, other: Seq<usize>)
    requires
        one.no_duplicates(),
        other.no_duplicates(),
        forall|i: usize| #[trigger] one.contains(i) <==> other.contains(i),
    ensures
        one.len() == other.len(),
{
    broadcast use Seq::to_set_ensures;

    one.unique_seq_to_set();
    other.unique_seq_to_set();
    assert(one.to_set() =~= other.to_set());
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
    assert(spec_after_run(seq![], 5, 10) == seq![5u32]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 8, 10) == seq![8u32, 5, 6, 7]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 6, 10) == seq![6u32, 5, 7]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 5, 10) == seq![5u32, 6, 7]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 8, 3) == seq![8u32, 5, 6]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 7, 3) == seq![7u32, 5, 6]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 6, 1) == seq![6u32]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 7], 6, 0) == Seq::<u32>::empty()) by (compute_only);
    assert(spec_after_run(seq![1, 2, 3, 4, 5], 5, 3) == seq![5u32, 1, 2]) by (compute_only);
    assert(spec_after_run(seq![1, 2, 3, 4, 5], 6, 3) == seq![6u32, 1, 2]) by (compute_only);
    assert(spec_after_run(seq![6, 5, 6], 6, 10) == seq![6u32, 5]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 5, 7, 6], 7, 10) == seq![7u32, 5, 6, 5, 6]) by (compute_only);
    assert(spec_after_run(seq![5, 6, 5, 7, 6], 7, 4) == seq![7u32, 5, 6, 5]) by (compute_only);
    assert(spec_after_run(seq![10, 9, 8, 7, 6, 5, 4, 3, 2, 1], 11, KEPT as nat) == seq![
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
    ]) by (compute_only);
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
    if runs.len() > 0 && most > 0 {
        let earlier = runs.drop_last();
        let last = runs.last();
        let before = spec_history_of(earlier, most);
        lemma_rc4_the_commands_run_last(earlier, most);
        lemma_one_more_run(before, last, most);
        assert forall|c: u32| #[trigger] runs.contains(c) <==> earlier.contains(c) || c == last by {
            if earlier.contains(c) {
                assert(runs[earlier.index_of(c)] == c);
            }
            if runs.contains(c) && c != last {
                assert(earlier[runs.index_of(c)] == c);
            }
        }
        assert forall|one: u32, other: u32| #[trigger]
            spec_ahead(before, one, other) implies spec_run_since(earlier, one, other) by {}
        assert forall|one: u32, other: u32|
            other != last && (one == last || spec_run_since(
                earlier,
                one,
                other,
            )) implies #[trigger] spec_run_since(runs, one, other) by {
            let k = if one == last {
                runs.len() - 1
            } else {
                choose|k: int|
                    0 <= k < earlier.len() && #[trigger] earlier[k] == one && forall|l: int|
                        k <= l < earlier.len() ==> #[trigger] earlier[l] != other
            };
            assert forall|l: int| k <= l < runs.len() implies #[trigger] runs[l] != other by {
                if l < earlier.len() {
                    assert(earlier[l] == runs[l]);
                }
            }
        }
    }
}

/// RC-4. Whether the history holds `one` at a place before one of `other`.
spec fn spec_ahead(history: Seq<u32>, one: u32, other: u32) -> bool {
    exists|i: int, j: int|
        0 <= i < j < history.len() && #[trigger] history[i] == one && #[trigger] history[j] == other
}

/// RC-4. One more run on a history that holds nothing twice: who stands in
/// front of whom stays as it was, and what goes stood behind all that stay.
proof fn lemma_one_more_run(before: Seq<u32>, last: u32, most: nat)
    requires
        0 < most,
        before.len() <= most,
        before.no_duplicates(),
    ensures
        ({
            let after = spec_after_run(before, last, most);
            &&& 0 < after.len() <= most
            &&& before.len() <= after.len()
            &&& after[0] == last
            &&& after.no_duplicates()
            &&& forall|k: int|
                0 < k < after.len() ==> #[trigger] after[k] != last && before.contains(after[k])
            &&& forall|a: int, b: int|
                0 < a < b < after.len() ==> spec_ahead(
                    before,
                    #[trigger] after[a],
                    #[trigger] after[b],
                )
            &&& forall|c: u32|
                #![trigger after.contains(c)]
                before.contains(c) && c != last && !after.contains(c) ==> after.len() == most
                    && forall|a: int|
                    0 < a < after.len() ==> spec_ahead(before, #[trigger] after[a], c)
        }),
{
    let after = spec_after_run(before, last, most);
    // The place that the last command had, or the end.
    let at = if before.contains(last) {
        lemma_others_of_one_held_once(before, last, before.index_of(last));
        before.index_of(last)
    } else {
        lemma_others_of_a_new_one(before, last);
        before.len() as int
    };
    assert forall|k: int| 0 < k < after.len() implies #[trigger] after[k] == before[spec_from(
        at,
        k,
    )] by {}
    assert forall|c: u32|
        #![trigger after.contains(c)]
        before.contains(c) && c != last && !after.contains(c) implies after.len() == most && forall|
        a: int,
    |
        0 < a < after.len() ==> spec_ahead(before, #[trigger] after[a], c) by {
        let i = before.index_of(c);
        let k = if i < at {
            i + 1
        } else {
            i
        };
        assert(k < after.len() ==> after[k] == c);
    }
}

/// RC-2. From which place of a history that held the command at `at` alone the
/// one at `k`, not the first, comes.
spec fn spec_from(at: int, k: int) -> int {
    if k <= at {
        k - 1
    } else {
        k
    }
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
    assert(spec_place(seq![4u32, 9, 2], 1) == 3) by (compute_only);
    assert(spec_place(seq![4u32, 9, 2], 2) == 2) by (compute_only);
    assert(spec_place(seq![4u32, 9, 2], 3) == 3) by (compute_only);
    assert(spec_place(seq![4u32, 9, 2], 4) == 0) by (compute_only);
    lemma_an_order_in_values(seq![1, 2, 3, 2, 4], seq![4, 9, 2], seq![4, 1, 3, 0, 2]);
    assert(spec_place(seq![3u32, 1], 1) == 1) by (compute_only);
    assert(spec_place(seq![3u32, 1], 2) == 2) by (compute_only);
    assert(spec_place(seq![3u32, 1], 3) == 0) by (compute_only);
    lemma_an_order_in_values(seq![1, 2, 3], seq![3, 1], seq![2, 0, 1]);
    assert(spec_place(seq![4u32, 2, 4], 1) == 3) by (compute_only);
    assert(spec_place(seq![4u32, 2, 4], 2) == 1) by (compute_only);
    assert(spec_place(seq![4u32, 2, 4], 3) == 3) by (compute_only);
    assert(spec_place(seq![4u32, 2, 4], 4) == 0) by (compute_only);
    lemma_an_order_in_values(seq![1, 2, 3, 4], seq![4, 2, 4], seq![3, 1, 0, 2]);
    assert(spec_place(Seq::<u32>::empty(), 3) == 0) by (compute_only);
    assert(spec_place(Seq::<u32>::empty(), 1) == 0) by (compute_only);
    assert(spec_place(Seq::<u32>::empty(), 2) == 0) by (compute_only);
    lemma_an_order_in_values(seq![3, 1, 2], seq![], seq![0, 1, 2]);
    lemma_an_order_in_values(seq![], seq![3, 1], seq![]);
}

/// RC-6. An order in values: as many indices as there are entries, each before
/// those after it, are the one order.
proof fn lemma_an_order_in_values(commands: Seq<u32>, history: Seq<u32>, order: Seq<usize>)
    requires
        order.len() == commands.len() <= usize::MAX,
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < commands.len(),
        forall|a: int, b: int|
            0 <= a < b < order.len() ==> spec_stands_before(
                commands,
                history,
                #[trigger] order[a],
                #[trigger] order[b],
            ),
    ensures
        spec_is_the_order(commands, history, order),
{
    broadcast use Seq::to_set_ensures;

    let given = Seq::new(commands.len(), |i: int| i as usize);
    given.unique_seq_to_set();
    order.unique_seq_to_set();
    assert forall|i: usize| #[trigger] given.contains(i) <==> i < commands.len() by {
        if i < commands.len() {
            assert(given[i as int] == i);
        }
    }
    vstd::set_lib::lemma_subset_equality(order.to_set(), given.to_set());
    assert forall|i: usize| #[trigger] order.contains(i) <==> i < commands.len() by {
        assert(order.to_set().contains(i) <==> given.to_set().contains(i));
    }
    assert forall|other: Seq<usize>| #[trigger] spec_order(commands, history, other) implies other
        == order by {
        lemma_rc8_the_order_is_the_only_one(commands, history, other, order);
    }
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
    let first = order[0];
    assert(order.contains(commands.index_of(command) as usize));
    assert forall|i: int| 0 <= i < commands.len() && #[trigger] commands[i] == command implies first
        <= i && commands[first as int] == command by {
        assert(order.contains(i as usize));
    }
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
    lemma_as_many(one, other);
    lemma_same_up_to(commands, history, one, other, one.len() as int);
}

/// RC-8. Two orders of the entries are the same up to every place.
proof fn lemma_same_up_to(
    commands: Seq<u32>,
    history: Seq<u32>,
    one: Seq<usize>,
    other: Seq<usize>,
    upto: int,
)
    requires
        spec_order(commands, history, one),
        spec_order(commands, history, other),
        0 <= upto <= one.len() == other.len(),
    ensures
        forall|k: int| 0 <= k < upto ==> #[trigger] one[k] == other[k],
    decreases upto,
{
    if upto > 0 {
        let k = upto - 1;
        lemma_same_up_to(commands, history, one, other, k);
        assert(one.contains(one[k]) && other.contains(other[k]));
        assert(one.contains(other[k]) && other.contains(one[k]));
        let a = one.index_of(other[k]);
        let b = other.index_of(one[k]);
        if one[k] != other[k] {
            assert(b < k ==> one[b] == other[b]);
            assert(spec_stands_before(commands, history, one[k], one[a]));
            assert(spec_stands_before(commands, history, other[k], other[b]));
        }
    }
}

} // verus!
