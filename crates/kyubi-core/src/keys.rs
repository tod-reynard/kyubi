// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard tools: what the which-key overlay shows, how the command palette
//! and the quick switcher rank their entries, which labels hint mode gives
//! and what a key does to them, what the keymap's conflict checker
//! reports, which chords an operating system reserves, and what is left of a
//! binding's condition once the operating system is known.
//!
//! Component 15 of [verification.md](../../../docs/verification.md):
//! properties KT-1 to KT-3 and KT-8 for [`which_key`], KT-9 to KT-11 for
//! [`rank`], KT-4 to KT-8 and KT-19 for [`hint_labels`] and [`hint_narrow`],
//! which are in the `hints` module, KT-12 to KT-18 for [`conflict_findings`]
//! and [`finding_severity`], which are in the `conflicts` module, and KT-20
//! to KT-22 for [`reserved_chord`] and [`first_reserved`], which are in the
//! `chords` module. The `when` module is component 120, KW-1 to KW-6:
//! [`settle`] and [`double_equals`].
//!
//! The shell interns keystrokes, actions and group names to integers before it
//! calls [`which_key`]. It numbers keystrokes in the order their entries must
//! appear, so ordering by number is ordering by keystroke. For [`rank`] it
//! case-folds the query and each entry's name into code points.
use vstd::prelude::*;

mod chords;
mod conflicts;
mod hints;
mod when;

pub use chords::{Chord, ChordKey, System, first_reserved, reserved_chord};
pub use conflicts::{
    BindingSeen, Finding, FindingKind, Layer, Match, Owner, Probe, Severity, Site,
    conflict_findings, finding_severity,
};
pub use hints::{HintError, HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow};
pub use when::{Settled, When, double_equals, settle};

verus! {

/// KT-2. `keys` extends the pending sequence: it starts with every pending
/// keystroke and has at least one more.
pub closed spec fn extends_pending(keys: Seq<u32>, pending: Seq<u32>) -> bool {
    &&& keys.len() > pending.len()
    &&& forall|t: int|
        #![trigger keys[t]]
        #![trigger pending[t]]
        0 <= t < pending.len() ==> keys[t] == pending[t]
}

/// The keystroke a binding that extends the pending sequence adds directly
/// after it.
pub closed spec fn next_key(keys: Seq<u32>, pending: Seq<u32>) -> u32 {
    keys[pending.len() as int]
}

/// KT-2. A binding with `keys` is under the entry for `next`: it extends the
/// pending sequence, and by that keystroke.
pub closed spec fn under_entry(keys: Seq<u32>, pending: Seq<u32>, next: u32) -> bool {
    extends_pending(keys, pending) && next_key(keys, pending) == next
}

/// KT-2. How many of the first `upto` bindings are under the entry for `next`.
pub closed spec fn count_under(
    bindings: Seq<PendingBinding>,
    pending: Seq<u32>,
    next: u32,
    upto: int,
) -> nat
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        count_under(bindings, pending, next, upto - 1) + if under_entry(
            bindings[upto - 1].keys@,
            pending,
            next,
        ) {
            1nat
        } else {
            0nat
        }
    }
}

/// KT-3. The index of the first binding at or after `from` whose whole
/// sequence is `target`, if there is one.
pub closed spec fn first_binding(
    bindings: Seq<PendingBinding>,
    target: Seq<u32>,
    from: int,
) -> Option<int>
    decreases bindings.len() - from,
{
    if from < 0 || from >= bindings.len() {
        None
    } else if bindings[from].keys@ == target {
        Some(from)
    } else {
        first_binding(bindings, target, from + 1)
    }
}

/// KT-3. The index of the first key group at or after `from` whose prefix is
/// `target`, if there is one.
pub closed spec fn first_group(groups: Seq<KeyGroup>, target: Seq<u32>, from: int) -> Option<int>
    decreases groups.len() - from,
{
    if from < 0 || from >= groups.len() {
        None
    } else if groups[from].prefix@ == target {
        Some(from)
    } else {
        first_group(groups, target, from + 1)
    }
}

/// KT-3. The label of the entry whose keystrokes so far are `target` (the
/// pending sequence and the entry's next keystroke): the action of the first
/// binding that `target` completes; otherwise the name of the first key group
/// with that prefix; otherwise none.
pub closed spec fn label_for(
    bindings: Seq<PendingBinding>,
    groups: Seq<KeyGroup>,
    target: Seq<u32>,
) -> EntryLabel {
    match first_binding(bindings, target, 0) {
        Some(binding) => EntryLabel::Action(bindings[binding].action),
        None => match first_group(groups, target, 0) {
            Some(group) => EntryLabel::Group(groups[group].name),
            None => EntryLabel::Unnamed,
        },
    }
}

/// KT-2, KT-3. What one entry says: it stands for exactly the bindings under
/// it, of which there is at least one, and carries the label of [`label_for`].
pub closed spec fn entry_shows(
    entry: WhichKeyEntry,
    pending: Seq<u32>,
    bindings: Seq<PendingBinding>,
    groups: Seq<KeyGroup>,
) -> bool {
    &&& entry.bindings >= 1
    &&& entry.bindings == count_under(bindings, pending, entry.next, bindings.len() as int)
    &&& entry.label == label_for(bindings, groups, pending.push(entry.next))
}

/// Whether `entries` has an entry for the keystroke `next`.
pub closed spec fn has_entry(entries: Seq<WhichKeyEntry>, next: u32) -> bool {
    exists|j: int| 0 <= j < entries.len() && (#[trigger] entries[j]).next == next
}

/// KT-3. Entries are ordered by next keystroke, strictly, so no keystroke has
/// two entries.
pub closed spec fn in_key_order(entries: Seq<WhichKeyEntry>) -> bool {
    forall|a: int, b: int|
        #![trigger entries[a], entries[b]]
        0 <= a < b < entries.len() ==> entries[a].next < entries[b].next
}

/// Whether the keystroke `next` comes after the last keystroke an entry was
/// made for.
spec fn above(floor: Option<u32>, next: u32) -> bool {
    floor is None || floor->0 < next
}

/// How many keystrokes can still get an entry, as a termination measure.
spec fn keys_left(floor: Option<u32>) -> int {
    match floor {
        None => 0x1_0000_0000,
        Some(last) => 0xFFFF_FFFF - last,
    }
}

/// KT-3. Binding `i` is the first whose whole sequence is `target`.
pub closed spec fn is_first_binding(
    bindings: Seq<PendingBinding>,
    target: Seq<u32>,
    i: int,
) -> bool {
    &&& 0 <= i < bindings.len()
    &&& bindings[i].keys@ == target
    &&& forall|k: int| 0 <= k < i ==> (#[trigger] bindings[k]).keys@ != target
}

/// KT-3. Key group `i` is the first whose prefix is `target`.
pub closed spec fn is_first_group(groups: Seq<KeyGroup>, target: Seq<u32>, i: int) -> bool {
    &&& 0 <= i < groups.len()
    &&& groups[i].prefix@ == target
    &&& forall|k: int| 0 <= k < i ==> (#[trigger] groups[k]).prefix@ != target
}

/// KT-3. No binding's whole sequence is `target`.
pub closed spec fn no_binding_is(bindings: Seq<PendingBinding>, target: Seq<u32>) -> bool {
    forall|k: int| 0 <= k < bindings.len() ==> (#[trigger] bindings[k]).keys@ != target
}

/// KT-3. No key group's prefix is `target`.
pub closed spec fn no_group_is(groups: Seq<KeyGroup>, target: Seq<u32>) -> bool {
    forall|k: int| 0 <= k < groups.len() ==> (#[trigger] groups[k]).prefix@ != target
}

/// KT-9. `at` places the first `at.len()` code points of `query` in `entry`:
/// `at[k]` is the position of `query[k]`, and the positions increase.
pub closed spec fn is_partial_matching(query: Seq<u32>, entry: Seq<u32>, at: Seq<int>) -> bool {
    &&& at.len() <= query.len()
    &&& forall|k: int|
        0 <= k < at.len() ==> 0 <= #[trigger] at[k] < entry.len() && entry[at[k]] == query[k]
    &&& forall|k: int, l: int| #![trigger at[k], at[l]] 0 <= k < l < at.len() ==> at[k] < at[l]
}

/// KT-9. `at` is one way of matching `query` as a subsequence of `entry`: it
/// places every code point of the query.
pub closed spec fn is_matching(query: Seq<u32>, entry: Seq<u32>, at: Seq<int>) -> bool {
    is_partial_matching(query, entry, at) && at.len() == query.len()
}

/// KT-9. `query` is a subsequence of `entry`. An empty query is one of every
/// entry.
pub closed spec fn is_subsequence(query: Seq<u32>, entry: Seq<u32>) -> bool {
    exists|at: Seq<int>| is_matching(query, entry, at)
}

/// KT-11. What the matched code point `k` earns: one point, two more when it
/// sits directly after the previous matched code point, and three more when
/// it is the first matched code point and sits at the entry's first position.
pub closed spec fn point(at: Seq<int>, k: int) -> int {
    1 + (if k > 0 && at[k] == at[k - 1] + 1 {
        2int
    } else {
        0int
    }) + (if k == 0 && at[0] == 0 {
        3int
    } else {
        0int
    })
}

/// KT-11. What the matched code points from `k` on earn together.
pub closed spec fn total_from(at: Seq<int>, k: int) -> int
    decreases at.len() - k,
{
    if k < 0 || k >= at.len() {
        0
    } else {
        point(at, k) + total_from(at, k + 1)
    }
}

/// KT-11. The total of one matching.
pub closed spec fn matching_total(at: Seq<int>) -> int {
    total_from(at, 0)
}

/// KT-11. `total` is the best total over the ways of matching `query` as a
/// subsequence of `entry`: some matching has it, and none has more.
pub closed spec fn is_best_total(query: Seq<u32>, entry: Seq<u32>, total: int) -> bool {
    &&& exists|at: Seq<int>| #[trigger] is_matching(query, entry, at) && matching_total(at) == total
    &&& forall|at: Seq<int>| #[trigger]
        is_matching(query, entry, at) ==> matching_total(at) <= total
}

/// KT-10, KT-11. The score of `entry` for `query`: the best total when the
/// query is a subsequence of the entry. It is 0 otherwise, for an entry the
/// ranking leaves out.
pub closed spec fn score(query: Seq<u32>, entry: Seq<u32>) -> int {
    if is_subsequence(query, entry) {
        choose|total: int| is_best_total(query, entry, total)
    } else {
        0
    }
}

/// KT-10. The entry `first` is ranked before the entry `second`: it scores
/// higher, or the same with the lower index.
pub closed spec fn ranks_before(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    first: int,
    second: int,
) -> bool {
    let first_score = score(query, entries[first]@);
    let second_score = score(query, entries[second]@);
    first_score > second_score || (first_score == second_score && first < second)
}

/// KT-10. `order` lists entries from the highest score to the lowest, ties by
/// the lower index first. The order is strict, so no index is listed twice.
pub closed spec fn in_rank_order(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    order: Seq<usize>,
) -> bool {
    forall|a: int, b: int|
        #![trigger order[a], order[b]]
        0 <= a < b < order.len() ==> ranks_before(query, entries, order[a] as int, order[b] as int)
}

/// Whether the entry `index` is in the ranking `order`.
pub closed spec fn is_ranked(order: Seq<usize>, index: int) -> bool {
    exists|j: int| 0 <= j < order.len() && (#[trigger] order[j]) == index
}

/// The better of two optional totals, where `None` is no matching.
spec fn better(a: Option<int>, b: Option<int>) -> Option<int> {
    if a is None {
        b
    } else if b is None {
        a
    } else if a->0 >= b->0 {
        a
    } else {
        b
    }
}

/// What matching code point `i` at position `j` earns, `after` saying that
/// code point `i - 1` was matched at position `j - 1`.
spec fn gain(i: int, j: int, after: bool) -> int {
    1 + (if after {
        2int
    } else {
        0int
    }) + (if i == 0 && j == 0 {
        3int
    } else {
        0int
    })
}

/// The table [`rank`] fills: the best total of matching `query` from code
/// point `i` on within `entry` from position `j` on, `after` saying that code
/// point `i - 1` was matched at position `j - 1`; `None` when there is no such
/// matching. Position `j` is either skipped or, when it holds code point `i`,
/// taken.
spec fn best_tail(query: Seq<u32>, entry: Seq<u32>, i: int, j: int, after: bool) -> Option<int>
    decreases entry.len() - j,
{
    if i >= query.len() {
        Some(0)
    } else if j >= entry.len() {
        None
    } else {
        let skip = best_tail(query, entry, i, j + 1, false);
        let rest = best_tail(query, entry, i + 1, j + 1, true);
        let take = if entry[j] == query[i] && rest is Some {
            Some(rest->0 + gain(i, j, after))
        } else {
            None
        };
        better(skip, take)
    }
}

/// Whether a table cell the code computed holds the value the table has:
/// one more than the total, or 0 for no matching.
spec fn agrees(have: u128, want: Option<int>) -> bool {
    match want {
        Some(total) => 0 <= total && have == total + 1,
        None => have == 0,
    }
}

/// Whether a total is still to be listed: it is below the level [`rank`]
/// listed last, or no level has been listed yet.
spec fn below(ceiling: Option<u128>, total: u128) -> bool {
    ceiling is None || total < ceiling->0
}

/// How many levels can still be listed, as a termination measure.
spec fn levels_left(ceiling: Option<u128>) -> int {
    match ceiling {
        None => u128::MAX + 1,
        Some(level) => level as int,
    }
}

/// The entry `index` matches the query and scores at least `level`.
spec fn listed_from(query: Seq<u32>, entries: Seq<Vec<u32>>, level: u128, index: usize) -> bool {
    &&& index < entries.len()
    &&& is_subsequence(query, entries[index as int]@)
    &&& score(query, entries[index as int]@) >= level
}

/// The entry `index` matches the query and scores at least the level listed
/// last. It is one predicate so that the solver sees the entry in every
/// clause that mentions it.
spec fn listed_above(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    ceiling: Option<u128>,
    index: usize,
) -> bool {
    ceiling is Some && listed_from(query, entries, ceiling->0, index)
}

/// What the first pass of [`rank`] has recorded: `matched` lists, by ascending
/// index, the entries below `upto` that `query` is a subsequence of, and
/// `totals` their scores.
spec fn holds_matches(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    matched: Seq<usize>,
    totals: Seq<u128>,
    upto: int,
) -> bool {
    &&& totals.len() == matched.len()
    &&& forall|j: int|
        0 <= j < matched.len() ==> (#[trigger] matched[j]) < upto && is_subsequence(
            query,
            entries[matched[j] as int]@,
        )
    &&& forall|j: int|
        0 <= j < matched.len() ==> (#[trigger] totals[j]) == score(
            query,
            entries[matched[j] as int]@,
        )
    &&& forall|a: int, b: int|
        #![trigger matched[a], matched[b]]
        0 <= a < b < matched.len() ==> matched[a] < matched[b]
    &&& forall|x: int|
        0 <= x < upto && is_subsequence(query, (#[trigger] entries[x])@) ==> is_ranked(matched, x)
}

/// The matching that places code point `k` at position `k`.
spec fn straight(len: nat) -> Seq<int> {
    Seq::new(len, |k: int| k)
}

/// The most the code points from `k` on can earn: three each, and one more
/// for the first.
spec fn most_from(len: int, k: int) -> int {
    3 * (len - k) + if k == 0 && len > 0 {
        1int
    } else {
        0int
    }
}

/// A key binding whose sequence the pending keystrokes may be starting.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingBinding {
    /// The binding's whole keystroke sequence, as interned keystrokes.
    pub keys: Vec<u32>,
    /// The interned action the binding runs.
    pub action: u32,
}

/// A name the key-group registry gives to a keystroke prefix.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyGroup {
    /// The prefix, as interned keystrokes.
    pub prefix: Vec<u32>,
    /// The interned group name.
    pub name: u32,
}

/// What a which-key entry is labelled with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryLabel {
    /// The entry completes a binding: the shell shows the first line of this
    /// action's documentation.
    Action(u32),
    /// The entry is a prefix with a name in the key-group registry.
    Group(u32),
    /// The entry is a prefix the registry has no name for.
    Unnamed,
}

/// One line of the which-key overlay.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WhichKeyEntry {
    /// The keystroke that follows the pending sequence.
    pub next: u32,
    /// What the entry is labelled with.
    pub label: EntryLabel,
    /// How many bindings the entry stands for.
    pub bindings: usize,
}

/// Whether `keys` extends `pending` by at least one keystroke.
fn extends(keys: &[u32], pending: &[u32]) -> (r: bool)
    ensures
        r == extends_pending(keys@, pending@),
{
    if keys.len() <= pending.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < pending.len()
        invariant
            keys@.len() > pending@.len(),
            at <= pending@.len(),
            forall|t: int| 0 <= t < at ==> keys@[t] == pending@[t],
        decreases pending@.len() - at,
    {
        if keys[at] != pending[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `keys` is the pending sequence followed by `next` and nothing more.
fn is_pending_then(keys: &[u32], pending: &[u32], next: u32) -> (r: bool)
    ensures
        r == (keys@ == pending@.push(next)),
{
    let found = extends(keys, pending) && keys.len() - 1 == pending.len() && keys[pending.len()]
        == next;
    proof {
        if found {
            assert(keys@ =~= pending@.push(next));
        }
    }
    found
}

/// The smallest keystroke above `floor` that some binding adds directly after
/// the pending sequence, with the index of such a binding; `None` when no
/// binding adds one.
fn least_next_above(pending: &[u32], bindings: &[PendingBinding], floor: Option<u32>) -> (r: (
    Option<u32>,
    Ghost<int>,
))
    ensures
        r.0 matches Some(next) ==> {
            &&& above(floor, next)
            &&& 0 <= r.1@ < bindings@.len()
            &&& under_entry(bindings@[r.1@].keys@, pending@, next)
            &&& forall|i: int|
                0 <= i < bindings@.len() && extends_pending(
                    (#[trigger] bindings@[i]).keys@,
                    pending@,
                ) && above(floor, next_key(bindings@[i].keys@, pending@)) ==> next <= next_key(
                    bindings@[i].keys@,
                    pending@,
                )
        },
        r.0 is None ==> forall|i: int|
            0 <= i < bindings@.len() && extends_pending((#[trigger] bindings@[i]).keys@, pending@)
                ==> !above(floor, next_key(bindings@[i].keys@, pending@)),
{
    let mut least: Option<u32> = None;
    let ghost mut witness: int = 0;
    let mut i: usize = 0;
    while i < bindings.len()
        invariant
            i <= bindings@.len(),
            least matches Some(next) ==> {
                &&& above(floor, next)
                &&& 0 <= witness < i
                &&& under_entry(bindings@[witness].keys@, pending@, next)
                &&& forall|w: int|
                    0 <= w < i && extends_pending((#[trigger] bindings@[w]).keys@, pending@)
                        && above(floor, next_key(bindings@[w].keys@, pending@)) ==> next
                        <= next_key(bindings@[w].keys@, pending@)
            },
            least is None ==> forall|w: int|
                0 <= w < i && extends_pending((#[trigger] bindings@[w]).keys@, pending@) ==> !above(
                    floor,
                    next_key(bindings@[w].keys@, pending@),
                ),
        decreases bindings@.len() - i,
    {
        let keys = bindings[i].keys.as_slice();
        if extends(keys, pending) {
            let next = keys[pending.len()];
            let is_above = match floor {
                Some(last) => last < next,
                None => true,
            };
            let is_lower = match least {
                Some(current) => next < current,
                None => true,
            };
            if is_above && is_lower {
                proof {
                    witness = i as int;
                }
                least = Some(next);
            }
        }
        i += 1;
    }
    (least, Ghost(witness))
}

/// The entry for the keystroke `next`: how many bindings are under it, and its
/// label.
fn entry_for(
    pending: &[u32],
    bindings: &[PendingBinding],
    groups: &[KeyGroup],
    next: u32,
) -> (entry: WhichKeyEntry)
    ensures
        entry.next == next,
        entry.bindings == count_under(bindings@, pending@, next, bindings@.len() as int),
        entry.label == label_for(bindings@, groups@, pending@.push(next)),
{
    let ghost target = pending@.push(next);
    let mut count: usize = 0;
    let mut action: Option<u32> = None;
    let mut i: usize = 0;
    while i < bindings.len()
        invariant
            target == pending@.push(next),
            i <= bindings@.len(),
            count <= i,
            count == count_under(bindings@, pending@, next, i as int),
            action is None ==> first_binding(bindings@, target, 0) == first_binding(
                bindings@,
                target,
                i as int,
            ),
            action matches Some(found) ==> first_binding(bindings@, target, 0) is Some && found
                == bindings@[first_binding(bindings@, target, 0)->0].action,
        decreases bindings@.len() - i,
    {
        let keys = bindings[i].keys.as_slice();
        let mut completes = false;
        if extends(keys, pending) && keys[pending.len()] == next {
            count += 1;
            completes = keys.len() - 1 == pending.len();
        }
        proof {
            if completes {
                assert(keys@ =~= target);
            }
        }
        if completes && action.is_none() {
            action = Some(bindings[i].action);
        }
        i += 1;
    }
    let label = if let Some(found) = action {
        EntryLabel::Action(found)
    } else {
        let mut name: Option<u32> = None;
        let mut g: usize = 0;
        while g < groups.len()
            invariant
                target == pending@.push(next),
                g <= groups@.len(),
                name is None ==> first_group(groups@, target, 0) == first_group(
                    groups@,
                    target,
                    g as int,
                ),
                name matches Some(found) ==> first_group(groups@, target, 0) is Some && found
                    == groups@[first_group(groups@, target, 0)->0].name,
            decreases groups@.len() - g,
        {
            if name.is_none() && is_pending_then(groups[g].prefix.as_slice(), pending, next) {
                name = Some(groups[g].name);
            }
            g += 1;
        }
        if let Some(found) = name {
            EntryLabel::Group(found)
        } else {
            EntryLabel::Unnamed
        }
    };
    WhichKeyEntry { next, label, bindings: count }
}

/// Decides what the which-key overlay shows. `pending` is the pending
/// keystroke sequence, `bindings` the bindings the shell found for it,
/// `groups` the key-group registry, `elapsed_ms` how long the sequence has
/// been pending and `delay_ms` the setting `keyboard.which_key_delay`.
///
/// KT-1: the answer is `Some` exactly when the pending sequence is non-empty
/// and the delay has passed. KT-2: each entry stands for the bindings that
/// extend the pending sequence by its next keystroke, there is at least one
/// such binding, and every binding that extends the pending sequence is under
/// exactly one entry. KT-3: an entry that completes a binding is labelled with
/// that binding's action (the first such binding's, if several), any other
/// with its key group's name if it has one, and the entries are in the order
/// of their next keystroke. KT-8: the function has no precondition and never
/// panics.
pub fn which_key(
    pending: &[u32],
    bindings: &[PendingBinding],
    groups: &[KeyGroup],
    elapsed_ms: u32,
    delay_ms: u32,
) -> (r: Option<Vec<WhichKeyEntry>>)
    ensures
        r is Some <==> pending@.len() > 0 && elapsed_ms >= delay_ms,  // KT-1. Delay.
        // KT-2 and KT-3. Each entry: the bindings it stands for, and its label.
        r matches Some(entries) ==> forall|j: int|
            0 <= j < entries@.len() ==> entry_shows(
                #[trigger] entries@[j],
                pending@,
                bindings@,
                groups@,
            ),
        // KT-2. Every binding that extends the pending sequence has its entry.
        r matches Some(entries) ==> forall|i: int|
            0 <= i < bindings@.len() && extends_pending((#[trigger] bindings@[i]).keys@, pending@)
                ==> has_entry(entries@, next_key(bindings@[i].keys@, pending@)),
        // KT-3. Order, which also makes that entry the only one.
        r matches Some(entries) ==> in_key_order(entries@),
{
    let pending_len = pending.len();
    if pending_len == 0 || elapsed_ms < delay_ms {
        return None;
    }
    let mut entries: Vec<WhichKeyEntry> = Vec::new();
    let mut floor: Option<u32> = None;
    let mut done = false;
    while !done
        invariant
            in_key_order(entries@),
            forall|j: int| 0 <= j < entries@.len() ==> !above(floor, (#[trigger] entries@[j]).next),
            forall|j: int|
                0 <= j < entries@.len() ==> entry_shows(
                    #[trigger] entries@[j],
                    pending@,
                    bindings@,
                    groups@,
                ),
            forall|i: int|
                0 <= i < bindings@.len() && extends_pending(
                    (#[trigger] bindings@[i]).keys@,
                    pending@,
                ) && !above(floor, next_key(bindings@[i].keys@, pending@)) ==> has_entry(
                    entries@,
                    next_key(bindings@[i].keys@, pending@),
                ),
            done ==> forall|i: int|
                0 <= i < bindings@.len() && extends_pending(
                    (#[trigger] bindings@[i]).keys@,
                    pending@,
                ) ==> !above(floor, next_key(bindings@[i].keys@, pending@)),
        decreases
                (if done {
                    0
                } else {
                    1 + keys_left(floor)
                }),
    {
        let found = least_next_above(pending, bindings, floor);
        if let Some(next) = found.0 {
            let entry = entry_for(pending, bindings, groups, next);
            proof {
                lemma_count_positive(bindings@, pending@, next, bindings@.len() as int, found.1@);
                let extended = entries@.push(entry);
                assert forall|i: int|
                    0 <= i < bindings@.len() && extends_pending(
                        (#[trigger] bindings@[i]).keys@,
                        pending@,
                    ) && !above(
                        Some(next),
                        next_key(bindings@[i].keys@, pending@),
                    ) implies has_entry(extended, next_key(bindings@[i].keys@, pending@)) by {
                    let key = next_key(bindings@[i].keys@, pending@);
                    if above(floor, key) {
                        assert(extended[entries@.len() as int].next == key);
                    } else {
                        let j = choose|j: int| 0 <= j < entries@.len() && entries@[j].next == key;
                        assert(extended[j].next == key);
                    }
                }
            }
            entries.push(entry);
            floor = Some(next);
        } else {
            done = true;
        }
    }
    Some(entries)
}

/// A row of the table with no matching in it.
fn empty_row(len: usize) -> (row: Vec<u128>)
    ensures
        row@.len() == len,
        forall|k: int| 0 <= k < len ==> (#[trigger] row@[k]) == 0,
{
    let mut row: Vec<u128> = Vec::with_capacity(len);
    let mut filled: usize = 0;
    while filled < len
        invariant
            filled <= len,
            row@.len() == filled,
            forall|k: int| 0 <= k < filled ==> (#[trigger] row@[k]) == 0,
        decreases len - filled,
    {
        row.push(0);
        filled += 1;
    }
    row
}

/// Decides whether `query` is a subsequence of `entry` in one pass: each code
/// point of the query is matched at the first position left that holds it.
fn is_found(query: &[u32], entry: &[u32]) -> (found: bool)
    ensures
        found == is_subsequence(query@, entry@),
{
    proof {
        lemma_score_is_best_tail(query@, entry@);
    }
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < query.len() && j < entry.len()
        invariant
            i <= query@.len(),
            j <= entry@.len(),
            best_tail(query@, entry@, 0, 0, false) is Some <==> best_tail(
                query@,
                entry@,
                i as int,
                j as int,
                false,
            ) is Some,
        decreases entry@.len() - j,
    {
        if entry[j] == query[i] {
            proof {
                lemma_best_tail_of_fewer(query@, entry@, i as int, j + 1);
            }
            i += 1;
        }
        j += 1;
    }
    i == query.len()
}

/// The best total of matching `query` as a subsequence of `entry`, or `None`
/// when it is not one, which one pass over the entry tells. It fills the
/// table of `best_tail` from the last position of `entry` back to the first,
/// keeping one row for each value of `after`. A cell holds one more than the
/// total, and 0 where there is no matching. Totals are `u128`: a total is at
/// most six points a code point, so it fits whatever the lengths are.
pub(crate) fn best_total(query: &[u32], entry: &[u32]) -> (r: Option<u128>)
    ensures
        r is Some <==> is_subsequence(query@, entry@),
        r matches Some(total) ==> total == score(query@, entry@),
{
    let query_len = query.len();
    proof {
        lemma_score_is_best_tail(query@, entry@);
    }
    if query_len == 0 {
        return Some(0);
    }
    if !is_found(query, entry) {
        return None;
    }
    // `plain` and `after` hold the row for position `j`. The row for position
    // `j - 1` is written over it from the first cell on: a cell reads the
    // same cell and the next one of the old row.

    let mut plain = empty_row(query_len);
    let mut after = empty_row(query_len);
    let mut j: usize = entry.len();
    while j > 0
        invariant
            query_len == query@.len(),
            query_len > 0,
            j <= entry@.len(),
            plain@.len() == query_len,
            after@.len() == query_len,
            forall|k: int|
                0 <= k < query_len ==> agrees(
                    #[trigger] plain@[k],
                    best_tail(query@, entry@, k, j as int, false),
                ),
            forall|k: int|
                0 <= k < query_len ==> agrees(
                    #[trigger] after@[k],
                    best_tail(query@, entry@, k, j as int, true),
                ),
        decreases j,
    {
        j -= 1;
        let here = entry[j];
        let mut i: usize = 0;
        while i < query_len
            invariant
                query_len == query@.len(),
                j < entry@.len(),
                here == entry@[j as int],
                i <= query_len,
                plain@.len() == query_len,
                after@.len() == query_len,
                forall|k: int|
                    i <= k < query_len ==> agrees(
                        #[trigger] plain@[k],
                        best_tail(query@, entry@, k, j + 1, false),
                    ),
                forall|k: int|
                    i <= k < query_len ==> agrees(
                        #[trigger] after@[k],
                        best_tail(query@, entry@, k, j + 1, true),
                    ),
                forall|k: int|
                    0 <= k < i ==> agrees(
                        #[trigger] plain@[k],
                        best_tail(query@, entry@, k, j as int, false),
                    ),
                forall|k: int|
                    0 <= k < i ==> agrees(
                        #[trigger] after@[k],
                        best_tail(query@, entry@, k, j as int, true),
                    ),
            decreases query_len - i,
        {
            let skip = plain[i];
            let mut now_after = skip;
            if here == query[i] {
                let rest: u128 = if i + 1 < query_len {
                    after[i + 1]
                } else {
                    1
                };
                if rest > 0 {
                    proof {
                        lemma_best_tail_range(query@, entry@, i + 1, j + 1, true);
                    }
                    let first: u128 = if i == 0 && j == 0 {
                        3
                    } else {
                        0
                    };
                    let take = rest + 1 + first;
                    if take > skip {
                        plain[i] = take;
                    }
                    if take + 2 > skip {
                        now_after = take + 2;
                    }
                }
            }
            after[i] = now_after;
            i += 1;
        }
    }
    Some(plain[0] - 1)
}

/// The greatest of `totals` that is still to be listed under `ceiling`, if
/// there is one.
fn greatest_below(totals: &[u128], ceiling: Option<u128>) -> (r: Option<u128>)
    ensures
        r matches Some(level) ==> {
            &&& below(ceiling, level)
            &&& forall|j: int|
                0 <= j < totals@.len() && below(ceiling, #[trigger] totals@[j]) ==> totals@[j]
                    <= level
        },
        r is None ==> forall|j: int|
            0 <= j < totals@.len() ==> !below(ceiling, #[trigger] totals@[j]),
{
    let mut greatest: Option<u128> = None;
    let mut j: usize = 0;
    while j < totals.len()
        invariant
            j <= totals@.len(),
            greatest matches Some(level) ==> {
                &&& below(ceiling, level)
                &&& forall|k: int|
                    0 <= k < j && below(ceiling, #[trigger] totals@[k]) ==> totals@[k] <= level
            },
            greatest is None ==> forall|k: int|
                0 <= k < j ==> !below(ceiling, #[trigger] totals@[k]),
        decreases totals@.len() - j,
    {
        let total = totals[j];
        let is_below = match ceiling {
            Some(limit) => total < limit,
            None => true,
        };
        let is_greater = match greatest {
            Some(level) => level < total,
            None => true,
        };
        if is_below && is_greater {
            greatest = Some(total);
        }
        j += 1;
    }
    greatest
}

/// Ranks the entries of the command palette or the quick switcher for a
/// query. `query` and each entry are case-folded code points; the answer
/// lists indices into `entries`.
///
/// KT-9: an index is in the answer exactly when the query is a subsequence of
/// its entry, an empty query being one of every entry, and no index is there
/// twice. KT-10: the answer is sorted by `score` from the highest to the
/// lowest, ties broken by the lower index first. KT-11: the score is the best
/// total over the ways of matching the query. KT-8: the function has no
/// precondition and never panics.
///
/// It scores every entry, then lists the matching entries one score level at
/// a time from the highest down, which takes time proportional to the number
/// of matching entries times the number of distinct scores among them.
pub fn rank(query: &[u32], entries: &[Vec<u32>]) -> (r: Vec<usize>)
    ensures
        in_rank_order(query@, entries@, r@),  // KT-10. Order.
        // KT-9. Matches: only entries the query is a subsequence of,
        forall|j: int|
            0 <= j < r@.len() ==> (#[trigger] r@[j]) < entries@.len() && is_subsequence(
                query@,
                entries@[r@[j] as int]@,
            ),
        // KT-9. every such entry,
        forall|i: int|
            0 <= i < entries@.len() && is_subsequence(query@, (#[trigger] entries@[i])@)
                ==> is_ranked(r@, i),
        // KT-9. and each index at most once.
        forall|a: int, b: int| #![trigger r@[a], r@[b]] 0 <= a < b < r@.len() ==> r@[a] != r@[b],
{
    // First pass: the entries the query is a subsequence of, by ascending
    // index, each with its total.
    let mut matched_entries: Vec<usize> = Vec::new();
    let mut matched_totals: Vec<u128> = Vec::new();
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            holds_matches(query@, entries@, matched_entries@, matched_totals@, i as int),
        decreases entries@.len() - i,
    {
        if let Some(total) = best_total(query, entries[i].as_slice()) {
            proof {
                lemma_holds_matches_push(
                    query@,
                    entries@,
                    matched_entries@,
                    matched_totals@,
                    i,
                    total,
                );
            }
            matched_entries.push(i);
            matched_totals.push(total);
        }
        i += 1;
    }
    // Second pass: one level of totals at a time, from the highest down.
    // Within a level the entries keep their ascending index.
    let matched = matched_entries.as_slice();
    let totals = matched_totals.as_slice();
    let mut order: Vec<usize> = Vec::new();
    let mut ceiling: Option<u128> = None;
    let mut done = false;
    while !done
        invariant
            holds_matches(query@, entries@, matched@, totals@, entries@.len() as int),
            in_rank_order(query@, entries@, order@),
            // Each listed entry is a matching one at or above the last level.
            forall|p: int|
                0 <= p < order@.len() ==> listed_above(
                    query@,
                    entries@,
                    ceiling,
                    #[trigger] order@[p],
                ),
            // Every matching entry at or above the last level is listed.
            forall|k: int|
                0 <= k < matched@.len() && !below(ceiling, #[trigger] totals@[k]) ==> is_ranked(
                    order@,
                    matched@[k] as int,
                ),
            done ==> forall|k: int|
                0 <= k < totals@.len() ==> !below(ceiling, #[trigger] totals@[k]),
        decreases
                (if done {
                    0
                } else {
                    1 + levels_left(ceiling)
                }),
    {
        if let Some(level) = greatest_below(totals, ceiling) {
            let mut j: usize = 0;
            while j < matched.len()
                invariant
                    holds_matches(query@, entries@, matched@, totals@, entries@.len() as int),
                    below(ceiling, level),
                    j <= matched@.len(),
                    in_rank_order(query@, entries@, order@),
                    forall|p: int|
                        0 <= p < order@.len() ==> listed_from(
                            query@,
                            entries@,
                            level,
                            #[trigger] order@[p],
                        ),
                    // The entries of this level listed so far have lower
                    // indices than the entries still to scan.
                    forall|p: int, q: int|
                        #![trigger order@[p], matched@[q]]
                        0 <= p < order@.len() && j <= q < matched@.len() && score(
                            query@,
                            entries@[order@[p] as int]@,
                        ) == level ==> order@[p] < matched@[q],
                    forall|k: int|
                        0 <= k < matched@.len() && !below(ceiling, #[trigger] totals@[k])
                            ==> is_ranked(order@, matched@[k] as int),
                    forall|k: int|
                        0 <= k < j && (#[trigger] totals@[k]) == level ==> is_ranked(
                            order@,
                            matched@[k] as int,
                        ),
                decreases matched@.len() - j,
            {
                if totals[j] == level {
                    proof {
                        let entry = matched@[j as int];
                        let longer = order@.push(entry);
                        assert forall|a: int, b: int|
                            #![trigger longer[a], longer[b]]
                            0 <= a < b < longer.len() implies ranks_before(
                            query@,
                            entries@,
                            longer[a] as int,
                            longer[b] as int,
                        ) by {}
                        assert forall|k: int|
                            0 <= k < matched@.len() && (!below(ceiling, #[trigger] totals@[k]) || (k
                                <= j && totals@[k] == level)) implies is_ranked(
                            longer,
                            matched@[k] as int,
                        ) by {
                            lemma_is_ranked_push(order@, entry, matched@[k] as int);
                        }
                    }
                    order.push(matched[j]);
                }
                j += 1;
            }
            ceiling = Some(level);
        } else {
            done = true;
        }
    }
    proof {
        assert forall|x: int|
            0 <= x < entries@.len() && is_subsequence(
                query@,
                (#[trigger] entries@[x])@,
            ) implies is_ranked(order@, x) by {
            let k = choose|k: int| 0 <= k < matched@.len() && matched@[k] == x;
            assert(!below(ceiling, totals@[k]));
        }
    }
    order
}

/// A ranking that is extended keeps the entries it had, and has the new one.
proof fn lemma_is_ranked_push(order: Seq<usize>, value: usize, index: int)
    ensures
        is_ranked(order, index) ==> is_ranked(order.push(value), index),
        is_ranked(order.push(value), value as int),
{
    let longer = order.push(value);
    assert(longer[order.len() as int] == value);
    if is_ranked(order, index) {
        let j = choose|j: int| 0 <= j < order.len() && order[j] == index;
        assert(longer[j] == index);
    }
}

/// The first pass of [`rank`] keeps its record when it adds a matching entry.
proof fn lemma_holds_matches_push(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    matched: Seq<usize>,
    totals: Seq<u128>,
    index: usize,
    total: u128,
)
    requires
        holds_matches(query, entries, matched, totals, index as int),
        is_subsequence(query, entries[index as int]@),
        total == score(query, entries[index as int]@),
    ensures
        holds_matches(query, entries, matched.push(index), totals.push(total), index + 1),
{
    let longer = matched.push(index);
    assert forall|x: int|
        0 <= x < index + 1 && is_subsequence(query, (#[trigger] entries[x])@) implies is_ranked(
        longer,
        x,
    ) by {
        lemma_is_ranked_push(matched, index, x);
    }
}

/// A binding under the entry for `next` among the first `upto` makes the
/// count positive.
proof fn lemma_count_positive(
    bindings: Seq<PendingBinding>,
    pending: Seq<u32>,
    next: u32,
    upto: int,
    witness: int,
)
    requires
        0 <= witness < upto,
        under_entry(bindings[witness].keys@, pending, next),
    ensures
        count_under(bindings, pending, next, upto) >= 1,
    decreases upto,
{
    if witness < upto - 1 {
        lemma_count_positive(bindings, pending, next, upto - 1, witness);
    }
}

/// KT-2. No keystroke has two entries, so a binding that extends the pending
/// sequence is under exactly one: the entry [`which_key`] says it has.
pub proof fn lemma_kt2_one_entry_per_keystroke(entries: Seq<WhichKeyEntry>, a: int, b: int)
    requires
        in_key_order(entries),
        0 <= a < entries.len(),
        0 <= b < entries.len(),
        entries[a].next == entries[b].next,
    ensures
        a == b,
{
}

/// KT-2. An entry stands only for bindings that extend the pending sequence:
/// a positive count has a binding that extends it by the entry's keystroke.
pub proof fn lemma_kt2_entry_has_a_pending_binding(
    bindings: Seq<PendingBinding>,
    pending: Seq<u32>,
    next: u32,
    upto: int,
) -> (witness: int)
    requires
        count_under(bindings, pending, next, upto) >= 1,
    ensures
        0 <= witness < upto,
        extends_pending(bindings[witness].keys@, pending),
        next_key(bindings[witness].keys@, pending) == next,
    decreases upto,
{
    if under_entry(bindings[upto - 1].keys@, pending, next) {
        upto - 1
    } else {
        lemma_kt2_entry_has_a_pending_binding(bindings, pending, next, upto - 1)
    }
}

/// KT-2. No binding that does not extend the pending sequence is shown: it is
/// under no entry, so no count includes it.
pub proof fn lemma_kt2_other_bindings_are_under_no_entry(
    keys: Seq<u32>,
    pending: Seq<u32>,
    next: u32,
)
    requires
        !extends_pending(keys, pending),
    ensures
        !under_entry(keys, pending, next),
{
}

/// What [`first_binding`] finds from `from` on.
proof fn lemma_first_binding(bindings: Seq<PendingBinding>, target: Seq<u32>, from: int)
    requires
        0 <= from,
    ensures
        match first_binding(bindings, target, from) {
            Some(i) => from <= i < bindings.len() && bindings[i].keys@ == target && forall|k: int|
                from <= k < i ==> (#[trigger] bindings[k]).keys@ != target,
            None => forall|k: int|
                from <= k < bindings.len() ==> (#[trigger] bindings[k]).keys@ != target,
        },
    decreases bindings.len() - from,
{
    if from < bindings.len() && bindings[from].keys@ != target {
        lemma_first_binding(bindings, target, from + 1);
    }
}

/// What [`first_group`] finds from `from` on.
proof fn lemma_first_group(groups: Seq<KeyGroup>, target: Seq<u32>, from: int)
    requires
        0 <= from,
    ensures
        match first_group(groups, target, from) {
            Some(i) => from <= i < groups.len() && groups[i].prefix@ == target && forall|k: int|
                from <= k < i ==> (#[trigger] groups[k]).prefix@ != target,
            None => forall|k: int|
                from <= k < groups.len() ==> (#[trigger] groups[k]).prefix@ != target,
        },
    decreases groups.len() - from,
{
    if from < groups.len() && groups[from].prefix@ != target {
        lemma_first_group(groups, target, from + 1);
    }
}

/// KT-3. Labels: an entry that completes a binding is labelled with the
/// action of the first binding it completes; otherwise with the name of the
/// first key group whose prefix it is; otherwise it has no name.
pub proof fn lemma_kt3_label_is_first_binding_else_first_group(
    bindings: Seq<PendingBinding>,
    groups: Seq<KeyGroup>,
    target: Seq<u32>,
)
    ensures
        match label_for(bindings, groups, target) {
            EntryLabel::Action(action) => exists|i: int| #[trigger]
                is_first_binding(bindings, target, i) && bindings[i].action == action,
            EntryLabel::Group(name) => no_binding_is(bindings, target) && exists|i: int| #[trigger]
                is_first_group(groups, target, i) && groups[i].name == name,
            EntryLabel::Unnamed => no_binding_is(bindings, target) && no_group_is(groups, target),
        },
{
    lemma_first_binding(bindings, target, 0);
    lemma_first_group(groups, target, 0);
    if let Some(i) = first_binding(bindings, target, 0) {
        assert(is_first_binding(bindings, target, i));
    } else if let Some(i) = first_group(groups, target, 0) {
        assert(is_first_group(groups, target, i));
    }
}

/// Every table value is a total of at most six points for each code point
/// still to match, which keeps the arithmetic of [`best_total`] in range.
proof fn lemma_best_tail_range(query: Seq<u32>, entry: Seq<u32>, i: int, j: int, after: bool)
    requires
        0 <= i <= query.len(),
    ensures
        best_tail(query, entry, i, j, after) matches Some(total) ==> 0 <= total <= 6 * (query.len()
            - i),
    decreases entry.len() - j,
{
    if i < query.len() && j < entry.len() {
        lemma_best_tail_range(query, entry, i, j + 1, false);
        lemma_best_tail_range(query, entry, i + 1, j + 1, true);
    }
}

/// Where the table has a matching from code point `i` on, it has one from the
/// next code point on.
proof fn lemma_best_tail_of_fewer(query: Seq<u32>, entry: Seq<u32>, i: int, j: int)
    requires
        0 <= i < query.len(),
        0 <= j <= entry.len(),
    ensures
        best_tail(query, entry, i, j, false) is Some ==> best_tail(
            query,
            entry,
            i + 1,
            j,
            false,
        ) is Some,
        best_tail(query, entry, i + 1, j, true) is Some <==> best_tail(
            query,
            entry,
            i + 1,
            j,
            false,
        ) is Some,
    decreases entry.len() - j,
{
    if j < entry.len() {
        lemma_best_tail_of_fewer(query, entry, i, j + 1);
    }
}

/// The table bounds every matching: one that places code point `i` at
/// position `j` or later, and code point `i - 1` before `j`, earns from `i` on
/// no more than the table's value there.
proof fn lemma_best_tail_bounds(query: Seq<u32>, entry: Seq<u32>, at: Seq<int>, i: int, j: int)
    requires
        is_matching(query, entry, at),
        0 <= i <= query.len(),
        0 <= j <= entry.len(),
        i < query.len() ==> j <= at[i],
        i > 0 ==> at[i - 1] < j,
    ensures
        best_tail(query, entry, i, j, i > 0 && at[i - 1] == j - 1) is Some,
        total_from(at, i) <= best_tail(query, entry, i, j, i > 0 && at[i - 1] == j - 1)->0,
    decreases entry.len() - j,
{
    if i < query.len() {
        if at[i] == j {
            lemma_best_tail_bounds(query, entry, at, i + 1, j + 1);
        } else {
            lemma_best_tail_bounds(query, entry, at, i, j + 1);
        }
    }
}

/// The table's value is the total of a real matching: a partial matching
/// `pre` that ends before position `j` extends to a whole matching that earns,
/// from code point `pre.len()` on, exactly the table's value there.
proof fn lemma_best_tail_achieved(query: Seq<u32>, entry: Seq<u32>, pre: Seq<int>, j: int) -> (at:
    Seq<int>)
    requires
        is_partial_matching(query, entry, pre),
        0 <= j <= entry.len(),
        forall|k: int| 0 <= k < pre.len() ==> #[trigger] pre[k] < j,
        best_tail(query, entry, pre.len() as int, j, pre.len() > 0 && pre.last() == j - 1) is Some,
    ensures
        is_matching(query, entry, at),
        forall|k: int| 0 <= k < pre.len() ==> #[trigger] at[k] == pre[k],
        total_from(at, pre.len() as int) == best_tail(
            query,
            entry,
            pre.len() as int,
            j,
            pre.len() > 0 && pre.last() == j - 1,
        )->0,
    decreases entry.len() - j,
{
    let i = pre.len() as int;
    let after = i > 0 && pre.last() == j - 1;
    if i >= query.len() {
        pre
    } else {
        let skip = best_tail(query, entry, i, j + 1, false);
        let rest = best_tail(query, entry, i + 1, j + 1, true);
        if entry[j] == query[i] && rest is Some && (skip is None || skip->0 < rest->0 + gain(
            i,
            j,
            after,
        )) {
            lemma_best_tail_achieved(query, entry, pre.push(j), j + 1)
        } else {
            lemma_best_tail_achieved(query, entry, pre, j + 1)
        }
    }
}

/// The table's first cell is the score: it holds a value exactly when `query`
/// is a subsequence of `entry`, and the value is then the best total.
proof fn lemma_score_is_best_tail(query: Seq<u32>, entry: Seq<u32>)
    ensures
        is_subsequence(query, entry) <==> best_tail(query, entry, 0, 0, false) is Some,
        is_subsequence(query, entry) ==> is_best_total(query, entry, score(query, entry)) && score(
            query,
            entry,
        ) == best_tail(query, entry, 0, 0, false)->0,
{
    let best = best_tail(query, entry, 0, 0, false);
    if is_subsequence(query, entry) {
        let any = choose|at: Seq<int>| is_matching(query, entry, at);
        lemma_best_tail_bounds(query, entry, any, 0, 0);
    }
    if best is Some {
        lemma_best_tail_achieved(query, entry, Seq::<int>::empty(), 0);
        assert forall|at: Seq<int>| #[trigger] is_matching(query, entry, at) implies matching_total(
            at,
        ) <= best->0 by {
            lemma_best_tail_bounds(query, entry, at, 0, 0);
        }
        assert(is_best_total(query, entry, best->0));
    }
}

/// No matching earns more, from `k` on, than three points a code point and
/// one more for the first.
proof fn lemma_total_at_most(at: Seq<int>, k: int)
    requires
        0 <= k <= at.len(),
    ensures
        total_from(at, k) <= most_from(at.len() as int, k),
    decreases at.len() - k,
{
    if k < at.len() {
        lemma_total_at_most(at, k + 1);
    }
}

/// The matching that places code point `k` at position `k` earns the most
/// there is to earn.
proof fn lemma_straight_total(len: nat, k: int)
    requires
        0 <= k <= len,
    ensures
        total_from(straight(len), k) == most_from(len as int, k),
    decreases len - k,
{
    if k < len {
        lemma_straight_total(len, k + 1);
    }
}

/// KT-9. Matches: an empty query is a subsequence of every entry, and scores
/// 0 on it.
pub proof fn lemma_kt9_empty_query_matches_every_entry(entry: Seq<u32>)
    ensures
        is_subsequence(Seq::<u32>::empty(), entry),
        score(Seq::<u32>::empty(), entry) == 0,
{
    lemma_score_is_best_tail(Seq::<u32>::empty(), entry);
}

/// KT-11. Score: when `query` is a subsequence of `entry`, the score is the
/// best total over the ways of matching it.
pub proof fn lemma_kt11_score_is_best_total(query: Seq<u32>, entry: Seq<u32>)
    requires
        is_subsequence(query, entry),
    ensures
        is_best_total(query, entry, score(query, entry)),
{
    lemma_score_is_best_tail(query, entry);
}

/// KT-11. An entry equal to the query, or having it as a prefix, scores at
/// least as high as any other entry.
pub proof fn lemma_kt11_prefix_scores_highest(query: Seq<u32>, prefixed: Seq<u32>, other: Seq<u32>)
    requires
        query.len() <= prefixed.len(),
        forall|k: int| 0 <= k < query.len() ==> prefixed[k] == query[k],
    ensures
        is_subsequence(query, prefixed),
        score(query, prefixed) >= score(query, other),
{
    let at = straight(query.len());
    assert(is_matching(query, prefixed, at));
    lemma_score_is_best_tail(query, prefixed);
    lemma_straight_total(query.len(), 0);
    if is_subsequence(query, other) {
        lemma_score_is_best_tail(query, other);
        let best = choose|at: Seq<int>| #[trigger]
            is_matching(query, other, at) && matching_total(at) == score(query, other);
        lemma_total_at_most(best, 0);
    }
}

/// Two lists in the same strict order that have the same members are the
/// same list.
pub(crate) proof fn lemma_strictly_ordered_lists_agree<A>(
    a: Seq<A>,
    b: Seq<A>,
    before: spec_fn(A, A) -> bool,
)
    requires
        forall|x: A, y: A| #[trigger] before(x, y) ==> !before(y, x),
        forall|i: int, j: int| 0 <= i < j < a.len() ==> before(#[trigger] a[i], #[trigger] a[j]),
        forall|i: int, j: int| 0 <= i < j < b.len() ==> before(#[trigger] b[i], #[trigger] b[j]),
        forall|x: A|
            #![trigger a.contains(x)]
            #![trigger b.contains(x)]
            a.contains(x) <==> b.contains(x),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
        }
    } else if b.len() == 0 {
        assert(a.contains(a[0]));
    } else {
        // The heads agree: otherwise each head comes later in the other
        // list, and the two heads would each be before the other.
        assert(a.contains(a[0]));
        assert(b.contains(b[0]));
        // The tails are in the same order and have the same members.
        let a_tail = a.skip(1);
        let b_tail = b.skip(1);
        assert forall|x: A|
            #![trigger a_tail.contains(x)]
            #![trigger b_tail.contains(x)]
            a_tail.contains(x) <==> b_tail.contains(x) by {
            if a_tail.contains(x) {
                assert(a.contains(x));
                let m = choose|m: int| 0 <= m < b.len() && b[m] == x;
                assert(b_tail[m - 1] == x);
            }
            if b_tail.contains(x) {
                assert(b.contains(x));
                let m = choose|m: int| 0 <= m < a.len() && a[m] == x;
                assert(a_tail[m - 1] == x);
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < a_tail.len() implies before(
            #[trigger] a_tail[i],
            #[trigger] a_tail[j],
        ) by {}
        assert forall|i: int, j: int| 0 <= i < j < b_tail.len() implies before(
            #[trigger] b_tail[i],
            #[trigger] b_tail[j],
        ) by {}
        lemma_strictly_ordered_lists_agree(a_tail, b_tail, before);
        assert forall|i: int| 0 <= i < a.len() implies a[i] == b[i] by {
            if i > 0 {
                assert(a_tail[i - 1] == b_tail[i - 1]);
            }
        }
    }
}

/// KT-3. Order: the keystrokes shown, and their order, depend only on which
/// keystrokes have an entry. Two lists in key order with entries for the same
/// keystrokes show the same keystroke in every place, whatever order the
/// bindings came in.
pub proof fn lemma_kt3_order_depends_only_on_keystrokes(
    a: Seq<WhichKeyEntry>,
    b: Seq<WhichKeyEntry>,
)
    requires
        in_key_order(a),
        in_key_order(b),
        forall|next: u32|
            #![trigger has_entry(a, next)]
            #![trigger has_entry(b, next)]
            has_entry(a, next) <==> has_entry(b, next),
    ensures
        a.len() == b.len(),
        forall|j: int| 0 <= j < a.len() ==> (#[trigger] a[j]).next == b[j].next,
{
    let a_keys = Seq::new(a.len(), |j: int| a[j].next);
    let b_keys = Seq::new(b.len(), |j: int| b[j].next);
    let before = |x: u32, y: u32| x < y;
    assert forall|next: u32|
        #![trigger a_keys.contains(next)]
        #![trigger b_keys.contains(next)]
        a_keys.contains(next) <==> b_keys.contains(next) by {
        if a_keys.contains(next) {
            assert(has_entry(b, next));
            let m = choose|m: int| 0 <= m < b.len() && b[m].next == next;
            assert(b_keys[m] == next);
        }
        if b_keys.contains(next) {
            assert(has_entry(a, next));
            let m = choose|m: int| 0 <= m < a.len() && a[m].next == next;
            assert(a_keys[m] == next);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < a_keys.len() implies before(
        #[trigger] a_keys[i],
        #[trigger] a_keys[j],
    ) by {}
    assert forall|i: int, j: int| 0 <= i < j < b_keys.len() implies before(
        #[trigger] b_keys[i],
        #[trigger] b_keys[j],
    ) by {}
    lemma_strictly_ordered_lists_agree(a_keys, b_keys, before);
    assert forall|j: int| 0 <= j < a.len() implies (#[trigger] a[j]).next == b[j].next by {
        assert(a_keys[j] == b_keys[j]);
    }
}

/// KT-10. Order: the ranking depends only on the query and the entries. Two
/// lists in rank order that rank the same entries are the same list.
pub proof fn lemma_kt10_order_depends_only_on_inputs(
    query: Seq<u32>,
    entries: Seq<Vec<u32>>,
    a: Seq<usize>,
    b: Seq<usize>,
)
    requires
        in_rank_order(query, entries, a),
        in_rank_order(query, entries, b),
        forall|index: int|
            #![trigger is_ranked(a, index)]
            #![trigger is_ranked(b, index)]
            is_ranked(a, index) <==> is_ranked(b, index),
    ensures
        a == b,
{
    let before = |x: usize, y: usize| ranks_before(query, entries, x as int, y as int);
    assert forall|x: usize|
        #![trigger a.contains(x)]
        #![trigger b.contains(x)]
        a.contains(x) <==> b.contains(x) by {
        if a.contains(x) {
            assert(is_ranked(a, x as int));
        }
        if b.contains(x) {
            assert(is_ranked(b, x as int));
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < a.len() implies before(
        #[trigger] a[i],
        #[trigger] a[j],
    ) by {}
    assert forall|i: int, j: int| 0 <= i < j < b.len() implies before(
        #[trigger] b[i],
        #[trigger] b[j],
    ) by {}
    lemma_strictly_ordered_lists_agree(a, b, before);
}

} // verus!
