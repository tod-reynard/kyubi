// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard tools: what the which-key overlay shows, how the command palette
//! and the quick switcher rank their entries, which labels hint mode gives
//! and what a key does to them, what the keymap's conflict checker
//! reports, and which chords an operating system reserves.
//!
//! Component 15 of [verification.md](../../../docs/verification.md):
//! properties KT-1 to KT-3 and KT-8 for [`which_key`], KT-23 to KT-27 for
//! [`rank`] and [`rank_named`] (they replace KT-9 to KT-11), KT-4 to KT-8 and
//! KT-19 for [`hint_labels`] and [`hint_narrow`], which are in the `hints`
//! module, KT-12 to KT-18 for [`conflict_findings`] and [`finding_severity`],
//! which are in the `conflicts` module, and KT-20 to KT-22 for
//! [`reserved_chord`] and [`first_reserved`], which are in the `chords`
//! module. Component 154, properties KB-1 to KB-9 for [`key_badge`] and
//! [`badge_step`], is in the `badges` module.
//!
//! The shell interns keystrokes, actions and group names to integers before it
//! calls [`which_key`]. It numbers keystrokes in the order their entries must
//! appear, so ordering by number is ordering by keystroke. For [`rank`] and
//! [`rank_named`] it case-folds the query and each entry's texts into code
//! points.
use vstd::prelude::*;

// Component 120, KW-1 to KW-6: what is left of a binding's condition once the
// operating system is known.
mod when;
pub use when::{Settled, When, double_equals, settle};

mod badges;
mod chords;
mod conflicts;
mod fits;
mod hints;
mod sorting;

pub use badges::{
    BadgeEvent, BadgeState, BadgeStep, HeldModifiers, KeyBadge, badge_step, key_badge,
};
pub use chords::{Chord, ChordKey, System, first_reserved, reserved_chord};
pub use conflicts::{
    BindingSeen, Finding, FindingKind, Layer, Match, Owner, Probe, Severity, Site,
    conflict_findings, finding_severity,
};
pub use hints::{HintError, HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow};

pub(crate) use fits::{Fit, fit_of, separates};
#[cfg(verus_only)]
use fits::{inside_by, lemma_alone_in_other_words, lemma_as_close, piece_by};
#[cfg(verus_only)]
pub(crate) use fits::{lemma_step_by, lemma_steps_in_other_words, separates_by, step_by};
pub(crate) use sorting::{Leads, sorted_positions};
#[cfg(verus_only)]
pub(crate) use sorting::{spec_apart, spec_in_order, spec_sorted};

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

/// KT-24. `at` places the first `at.len()` code points of `query` in `entry`:
/// `at[k]` is the position of `query[k]`, and the positions increase.
pub closed spec fn is_partial_matching(query: Seq<u32>, entry: Seq<u32>, at: Seq<int>) -> bool {
    &&& at.len() <= query.len()
    &&& forall|k: int|
        0 <= k < at.len() ==> 0 <= #[trigger] at[k] < entry.len() && entry[at[k]] == query[k]
    &&& forall|k: int, l: int| #![trigger at[k], at[l]] 0 <= k < l < at.len() ==> at[k] < at[l]
}

/// KT-24. `at` is one way of matching `query` as a subsequence of `entry`: it
/// places every code point of the query.
pub closed spec fn is_matching(query: Seq<u32>, entry: Seq<u32>, at: Seq<int>) -> bool {
    is_partial_matching(query, entry, at) && at.len() == query.len()
}

/// KT-25. `query` is a subsequence of `entry`. An empty query is one of every
/// entry.
pub closed spec fn is_subsequence(query: Seq<u32>, entry: Seq<u32>) -> bool {
    exists|at: Seq<int>| is_matching(query, entry, at)
}

/// KT-23. Whether a later word starts after the code point `c`: an ASCII one
/// that is no letter or digit, or one of the spaces and marks of U+2010 to
/// U+206F and U+3000 to U+303F.
pub open spec fn spec_separates(c: u32) -> bool {
    let digit = '0' as u32 <= c <= '9' as u32;
    let capital = 'A' as u32 <= c <= 'Z' as u32;
    let small = 'a' as u32 <= c <= 'z' as u32;
    ||| c < 0x80 && !digit && !capital && !small
    ||| 0x2010 <= c <= 0x206F
    ||| 0x3000 <= c <= 0x303F
}

/// KT-23. Whether the piece of `text` from place `at` on, as long as `query`,
/// is `query`.
pub closed spec fn spec_cut_is(query: Seq<u32>, text: Seq<u32>, at: int) -> bool {
    0 <= at <= text.len() - query.len() && text.subrange(at, at + query.len()) == query
}

/// KT-24. How many code points of the entry one matching takes, from the first
/// it places to the last, both counted. It places at least one.
pub closed spec fn spec_reach_of(at: Seq<int>) -> int {
    at.last() - at.first() + 1
}

/// KT-24. `span` is the least number of code points a matching of `query` in
/// `text` takes: some matching takes it, and none takes fewer.
pub closed spec fn is_least_span(query: Seq<u32>, text: Seq<u32>, span: int) -> bool {
    &&& exists|at: Seq<int>| #[trigger] is_matching(query, text, at) && spec_reach_of(at) == span
    &&& forall|at: Seq<int>| #[trigger] is_matching(query, text, at) ==> span <= spec_reach_of(at)
}

/// KT-24. The least span of `query` in `text`, and 0 where there is none.
pub closed spec fn spec_span(query: Seq<u32>, text: Seq<u32>) -> int {
    if query.len() > 0 && is_subsequence(query, text) {
        choose|span: int| is_least_span(query, text, span)
    } else {
        0
    }
}

/// How one text fits what is typed, the best way first.
pub ghost enum Way {
    /// It is what is typed. Nothing typed fits every text so.
    Exact,
    /// It starts with it.
    Start,
    /// One of its later words starts with it.
    Word,
    /// It has it in one piece somewhere else.
    Inside,
    /// It has its letters in their order, within twice their number.
    Close,
    /// It has its letters in their order, further apart.
    Loose,
    /// It has not all of them in their order.
    Not,
}

/// KT-23 and KT-24. How `text` fits `query`.
pub closed spec fn spec_way(query: Seq<u32>, text: Seq<u32>) -> Way {
    if query.len() == 0 || text == query {
        Way::Exact
    } else if spec_cut_is(query, text, 0) {
        Way::Start
    } else if exists|at: int|
        at > 0 && spec_separates(text[at - 1]) && #[trigger] spec_cut_is(query, text, at) {
        Way::Word
    } else if exists|at: int| #[trigger] spec_cut_is(query, text, at) {
        Way::Inside
    } else if !is_subsequence(query, text) {
        Way::Not
    } else if spec_span(query, text) <= 2 * query.len() {
        Way::Close
    } else {
        Way::Loose
    }
}

/// KT-27. The step of an entry whose name fits so, by its name alone; 13 for
/// none.
pub closed spec fn spec_name_step(way: Way) -> int {
    match way {
        Way::Exact => 1,
        Way::Start => 2,
        Way::Word => 4,
        Way::Inside => 6,
        Way::Close => 9,
        Way::Loose => 11,
        Way::Not => 13,
    }
}

/// KT-27. The step of an entry whose other text fits so, by that alone; 13 for
/// none.
pub closed spec fn spec_other_step(way: Way) -> int {
    match way {
        Way::Exact => 3,
        Way::Start => 5,
        Way::Word => 7,
        Way::Inside => 8,
        Way::Close => 10,
        Way::Loose => 12,
        Way::Not => 13,
    }
}

/// KT-27. The step of an entry, from 1, the best, to 12, and 13 where neither
/// of its texts fits: the better of its name's and its other text's.
pub closed spec fn spec_step(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let by_name = spec_name_step(spec_way(query, name));
    let by_other = spec_other_step(spec_way(query, other));
    if by_name <= by_other {
        by_name
    } else {
        by_other
    }
}

/// KT-26. How far the letters stand apart in the text an entry has its step
/// by: the least span in the steps of scattered letters, and 0 in the others.
pub closed spec fn spec_spread(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let step = spec_step(query, name, other);
    if step == 9 || step == 11 {
        spec_span(query, name)
    } else if step == 10 || step == 12 {
        spec_span(query, other)
    } else {
        0
    }
}

/// KT-26. Whether the entry with the texts `one` fits better than the one with
/// the texts `other`, each a name and what else finds the entry: it has the
/// better step, or the same with its letters closer together.
pub open spec fn spec_fits_better(
    query: Seq<u32>,
    one: (Seq<u32>, Seq<u32>),
    other: (Seq<u32>, Seq<u32>),
) -> bool {
    let first = spec_step(query, one.0, one.1);
    let second = spec_step(query, other.0, other.1);
    first < second || (first == second && spec_spread(query, one.0, one.1) < spec_spread(
        query,
        other.0,
        other.1,
    ))
}

/// KT-25. Whether the entry `i` is listed: it is in one of the first ten
/// steps, or it is loose, in one of the last two, and no entry is in the first
/// ten. `texts` holds each entry's name and what else finds it.
pub open spec fn spec_ranked(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, i: int) -> bool {
    &&& 0 <= i < texts.len()
    &&& {
        ||| spec_step(query, texts[i].0, texts[i].1) <= 10
        ||| spec_step(query, texts[i].0, texts[i].1) <= 12 && forall|j: int|
            0 <= j < texts.len() ==> spec_step(query, (#[trigger] texts[j]).0, texts[j].1) > 10
    }
}

/// KT-26. Whether the entry `i` stands before the entry `j`: it fits better,
/// or neither does and it has the lower index.
pub open spec fn spec_ranks_before(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    i: int,
    j: int,
) -> bool {
    ||| spec_fits_better(query, texts[i], texts[j])
    ||| !spec_fits_better(query, texts[j], texts[i]) && i < j
}

/// KT-25 and KT-26. Whether `order` is the ranking of the entries: it holds
/// exactly those that are listed, each once, and each stands before those
/// after it.
pub open spec fn spec_ranking(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    order: Seq<usize>,
) -> bool {
    &&& forall|i: usize| #[trigger] order.contains(i) <==> spec_ranked(query, texts, i as int)
    &&& order.no_duplicates()
    &&& forall|a: int, b: int|
        0 <= a < b < order.len() ==> spec_ranks_before(
            query,
            texts,
            #[trigger] order[a] as int,
            #[trigger] order[b] as int,
        )
}

/// The texts of entries that have a name and nothing else that finds them.
pub open spec fn spec_alone(entries: Seq<Vec<u32>>) -> Seq<(Seq<u32>, Seq<u32>)> {
    Seq::new(entries.len(), |i: int| (entries[i]@, Seq::empty()))
}

/// The texts of entries with a name and what else finds them.
pub open spec fn spec_named(entries: Seq<Named>) -> Seq<(Seq<u32>, Seq<u32>)> {
    Seq::new(entries.len(), |i: int| (entries[i].name@, entries[i].other@))
}

// The second statements' own words (D77): a piece is compared here code point
// by code point, and how close letters stand is said by a piece of the text
// that has them, not by places.
/// Whether the code points of `query` stand in `text` from place `at` on, one
/// directly after the other.
pub open spec fn spec_piece_at(query: Seq<u32>, text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + query.len() <= text.len()
    &&& forall|k: int| 0 <= k < query.len() ==> #[trigger] query[k] == text[at + k]
}

/// Whether `query` stands in `text` in one piece.
pub open spec fn spec_has_piece(query: Seq<u32>, text: Seq<u32>) -> bool {
    exists|at: int| #[trigger] spec_piece_at(query, text, at)
}

/// Whether `query` stands in `text` in one piece at the start of a word, the
/// first one or a later one.
pub open spec fn spec_has_word(query: Seq<u32>, text: Seq<u32>) -> bool {
    exists|at: int| #[trigger]
        spec_piece_at(query, text, at) && (at == 0 || spec_separates(text[at - 1]))
}

/// KT-24 in other words: whether some piece of `text` of at most `most` code
/// points has those of `query` in their order.
pub open spec fn spec_within(query: Seq<u32>, text: Seq<u32>, most: nat) -> bool {
    exists|from: int, to: int|
        0 <= from <= to <= text.len() && to - from <= most && is_subsequence(
            query,
            #[trigger] text.subrange(from, to),
        )
}

/// KT-23, KT-24 and KT-27 in other words: whether an entry is in one of the
/// first `step` steps, for something typed. Each line is one step.
pub open spec fn spec_reaches(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>, step: int) -> bool {
    ||| step >= 1 && name == query
    ||| step >= 2 && spec_piece_at(query, name, 0)
    ||| step >= 3 && other == query
    ||| step >= 4 && spec_has_word(query, name)
    ||| step >= 5 && spec_piece_at(query, other, 0)
    ||| step >= 6 && spec_has_piece(query, name)
    ||| step >= 7 && spec_has_word(query, other)
    ||| step >= 8 && spec_has_piece(query, other)
    ||| step >= 9 && spec_within(query, name, 2 * query.len())
    ||| step >= 10 && spec_within(query, other, 2 * query.len())
    ||| step >= 11 && is_subsequence(query, name)
    ||| step >= 12 && is_subsequence(query, other)
}

/// The code points of a text, for the lemmas in values.
pub open spec fn spec_spelled(text: &str) -> Seq<u32> {
    text@.map_values(|c: char| c as u32)
}

/// Whether a fit is that of an entry with these texts.
pub(crate) open spec fn spec_is_fit(
    fit: Fit,
    query: Seq<u32>,
    texts: (Seq<u32>, Seq<u32>),
) -> bool {
    &&& fit.step == spec_step(query, texts.0, texts.1)
    &&& fit.spread == spec_spread(query, texts.0, texts.1)
}

/// An entry that is listed, with what decides where it stands.
#[derive(Clone, Copy)]
struct Found {
    /// The entry's index.
    entry: usize,
    /// Its step (KT-27).
    step: u8,
    /// How far its letters stand apart (KT-26).
    spread: usize,
}

impl Leads for Found {
    closed spec fn spec_leads(self, other: Self) -> bool {
        if self.step != other.step {
            self.step < other.step
        } else if self.spread != other.spread {
            self.spread < other.spread
        } else {
            self.entry < other.entry
        }
    }

    proof fn lemma_leads_on(one: Self, two: Self, three: Self) {
    }

    fn leads(&self, other: &Self) -> (before: bool) {
        if self.step != other.step {
            self.step < other.step
        } else if self.spread != other.spread {
            self.spread < other.spread
        } else {
            self.entry < other.entry
        }
    }
}

/// Whether an entry that fits so is listed (KT-25).
spec fn spec_lists(fit: Fit, some_close: bool) -> bool {
    fit.step <= 10 || (!some_close && fit.step <= 12)
}

/// Whether `found` holds the listed entries among the first `upto`, by index.
spec fn spec_all_found(fits: Seq<Fit>, some_close: bool, found: Seq<Found>, upto: int) -> bool {
    &&& forall|k: int|
        0 <= k < found.len() ==> {
            &&& (#[trigger] found[k]).entry < upto
            &&& spec_lists(fits[found[k].entry as int], some_close)
            &&& found[k].step == fits[found[k].entry as int].step
            &&& found[k].spread == fits[found[k].entry as int].spread
        }
    &&& forall|k: int, l: int|
        0 <= k < l < found.len() ==> (#[trigger] found[k]).entry < (#[trigger] found[l]).entry
    &&& forall|i: usize|
        i < upto && spec_lists(#[trigger] fits[i as int], some_close) ==> exists|k: int|
            0 <= k < found.len() && (#[trigger] found[k]).entry == i
}

/// Whether a total is still to be listed: it is below the level listed last
/// by `highest_first`, or no level has been listed yet.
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

/// The place `index` has a mark of at least `level`.
spec fn marked_from(marks: Seq<Option<u128>>, level: u128, index: usize) -> bool {
    index < marks.len() && marks[index as int] is Some && marks[index as int]->0 >= level
}

/// The place `index` has a mark at or above the level listed last. It is one
/// predicate so that the solver sees the place in every clause that mentions
/// it.
spec fn marked_above(marks: Seq<Option<u128>>, ceiling: Option<u128>, index: usize) -> bool {
    ceiling is Some && marked_from(marks, ceiling->0, index)
}

/// Whether the place `first` of `marks` comes before the place `second`: its
/// mark is higher, or the same at the lower place.
pub(crate) open spec fn marked_before(
    marks: Seq<Option<u128>>,
    first: usize,
    second: usize,
) -> bool {
    let one = marks[first as int]->0;
    let other = marks[second as int]->0;
    one > other || (one == other && first < second)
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

/// An entry of [`rank_named`]: a name and what else finds it, as the local
/// part of a person's user ID, both with the case folded, as code points.
#[derive(Clone, PartialEq, Eq)]
pub struct Named {
    /// The name that is shown.
    pub name: Vec<u32>,
    /// What else finds the entry; empty for nothing.
    pub other: Vec<u32>,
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
/// been pending and `delay_ms` the setting `controls.keyboard.which_key_delay`.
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

/// The greatest of `marks` that is still to be listed under `ceiling`, if
/// there is one.
fn greatest_below(marks: &[Option<u128>], ceiling: Option<u128>) -> (r: Option<u128>)
    ensures
        r matches Some(level) ==> {
            &&& below(ceiling, level)
            &&& forall|j: int|
                0 <= j < marks@.len() && (#[trigger] marks@[j]) is Some && below(
                    ceiling,
                    marks@[j]->0,
                ) ==> marks@[j]->0 <= level
        },
        r is None ==> forall|j: int|
            0 <= j < marks@.len() && (#[trigger] marks@[j]) is Some ==> !below(
                ceiling,
                marks@[j]->0,
            ),
{
    let mut greatest: Option<u128> = None;
    let mut j: usize = 0;
    while j < marks.len()
        invariant
            j <= marks@.len(),
            greatest matches Some(level) ==> {
                &&& below(ceiling, level)
                &&& forall|k: int|
                    0 <= k < j && (#[trigger] marks@[k]) is Some && below(ceiling, marks@[k]->0)
                        ==> marks@[k]->0 <= level
            },
            greatest is None ==> forall|k: int|
                0 <= k < j && (#[trigger] marks@[k]) is Some ==> !below(ceiling, marks@[k]->0),
        decreases marks@.len() - j,
    {
        if let Some(mark) = marks[j] {
            let is_below = match ceiling {
                Some(limit) => mark < limit,
                None => true,
            };
            let is_greater = match greatest {
                Some(level) => level < mark,
                None => true,
            };
            if is_below && is_greater {
                greatest = Some(mark);
            }
        }
        j += 1;
    }
    greatest
}

/// The places in `marks` that have a mark, from the highest mark to the
/// lowest, ties by the lower place first. The second pass of the palette's
/// order (component 122).
///
/// It lists one level of marks at a time from the highest down, which takes
/// time proportional to the number of places times the number of distinct
/// marks among them.
pub(crate) fn highest_first(marks: &[Option<u128>]) -> (order: Vec<usize>)
    ensures
        forall|i: usize| #[trigger]
            order@.contains(i) <==> i < marks@.len() && marks@[i as int] is Some,
        forall|a: int, b: int|
            0 <= a < b < order@.len() ==> marked_before(
                marks@,
                #[trigger] order@[a],
                #[trigger] order@[b],
            ),
{
    let mut order: Vec<usize> = Vec::new();
    let mut ceiling: Option<u128> = None;
    let mut done = false;
    while !done
        invariant
            forall|a: int, b: int|
                0 <= a < b < order@.len() ==> marked_before(
                    marks@,
                    #[trigger] order@[a],
                    #[trigger] order@[b],
                ),
            // Each listed place has a mark at or above the last level.
            forall|p: int|
                0 <= p < order@.len() ==> marked_above(marks@, ceiling, #[trigger] order@[p]),
            // Every place with a mark at or above the last level is listed.
            forall|k: usize|
                k < marks@.len() && marks@[k as int] is Some && !below(ceiling, marks@[k as int]->0)
                    ==> #[trigger] order@.contains(k),
            done ==> forall|k: int|
                0 <= k < marks@.len() && (#[trigger] marks@[k]) is Some ==> !below(
                    ceiling,
                    marks@[k]->0,
                ),
        decreases
                (if done {
                    0
                } else {
                    1 + levels_left(ceiling)
                }),
    {
        if let Some(level) = greatest_below(marks, ceiling) {
            let mut j: usize = 0;
            while j < marks.len()
                invariant
                    below(ceiling, level),
                    j <= marks@.len(),
                    forall|a: int, b: int|
                        0 <= a < b < order@.len() ==> marked_before(
                            marks@,
                            #[trigger] order@[a],
                            #[trigger] order@[b],
                        ),
                    // Each listed place has a mark at or above this level, and
                    // those of this level come before the places still to scan.
                    forall|p: int|
                        0 <= p < order@.len() ==> marked_from(marks@, level, #[trigger] order@[p])
                            && (marks@[order@[p] as int]->0 == level ==> order@[p] < j),
                    forall|k: usize|
                        k < marks@.len() && marks@[k as int] is Some && (!below(
                            ceiling,
                            marks@[k as int]->0,
                        ) || (k < j && marks@[k as int]->0 == level))
                            ==> #[trigger] order@.contains(k),
                decreases marks@.len() - j,
            {
                if marks[j] == Some(level) {
                    proof {
                        lemma_contains_push(order@, j);
                    }
                    order.push(j);
                }
                j += 1;
            }
            ceiling = Some(level);
        } else {
            done = true;
        }
    }
    order
}

/// Ranks the entries of a list for a query: rows that have a name alone.
/// `query` and each entry are case-folded code points; the answer lists
/// indices into `entries`, the best first.
///
/// - KT-23: an entry fits, the best way first, when it is the query; starts
///   with it; has a later word that starts with it; has it in one piece
///   somewhere else; or has its code points in their order with others between
///   them. A later word starts after an ASCII code point that is no letter or
///   digit, or after one of U+2010 to U+206F or U+3000 to U+303F. An empty
///   query fits every entry equally.
/// - KT-24: how far scattered code points stand apart is the least span, over
///   all ways to place them, from the first to the last, both counted. More
///   than twice the query's length is loose.
/// - KT-25: the answer holds exactly the entries that fit, each once, and of
///   these the loose ones only when all are loose.
/// - KT-26: it is ordered by the way, then scattered ones by the smaller span,
///   then by the lower index, and the arguments leave one answer.
/// - KT-8: the function has no precondition and never panics.
///
/// It is [`rank_named`] with nothing else that finds an entry.
pub fn rank(query: &[u32], entries: &[Vec<u32>]) -> (r: Vec<usize>)
    ensures
        spec_ranking(query@, spec_alone(entries@), r@),
        // KT-25. Indices of entries, each once.
        forall|a: int| 0 <= a < r@.len() ==> (#[trigger] r@[a]) < entries@.len(),
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] != #[trigger] r@[b],
        // KT-25. Those with a piece of at most twice the query's length that
        // has it, scattered or not; where there is none, those that have it.
        forall|i: usize|
            i < entries@.len() ==> (#[trigger] r@.contains(i) <==> spec_within(
                query@,
                entries@[i as int]@,
                2 * query@.len(),
            ) || is_subsequence(query@, entries@[i as int]@) && forall|j: int|
                0 <= j < entries@.len() ==> !spec_within(
                    query@,
                    (#[trigger] entries@[j])@,
                    2 * query@.len(),
                )),
        // KT-23. Nothing typed lists every entry by index.
        query@.len() == 0 ==> r@ == Seq::new(entries@.len(), |i: int| i as usize),
        // KT-26. Whatever way an entry fits, those before it fit so or better,
        query@.len() > 0 ==> forall|a: int, b: int, step: int|
            #![trigger r@[a], spec_reaches(query@, entries@[r@[b] as int]@, Seq::empty(), step)]
            0 <= a < b < r@.len() && spec_reaches(
                query@,
                entries@[r@[b] as int]@,
                Seq::empty(),
                step,
            ) ==> spec_reaches(query@, entries@[r@[a] as int]@, Seq::empty(), step),
        // KT-24 and KT-26. and however close it has the letters, those before
        // it have them as close.
        forall|a: int, b: int, most: nat|
            #![trigger r@[a], spec_within(query@, entries@[r@[b] as int]@, most)]
            0 <= a < b < r@.len() && spec_within(query@, entries@[r@[b] as int]@, most)
                ==> spec_within(query@, entries@[r@[a] as int]@, most),
{
    let mut fits: Vec<Fit> = Vec::with_capacity(entries.len());
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            fits@.len() == i,
            forall|k: int|
                0 <= k < i ==> spec_is_fit(#[trigger] fits@[k], query@, spec_alone(entries@)[k]),
        decreases entries@.len() - i,
    {
        let nothing: &[u32] = &[];
        assert(nothing@ =~= Seq::empty());
        fits.push(fit_of(query, entries[i].as_slice(), nothing));
        i += 1;
    }
    let order = ranked(fits.as_slice(), Ghost(query@), Ghost(spec_alone(entries@)));
    proof {
        let texts = spec_alone(entries@);
        lemma_a_ranking_in_other_words(query@, texts, order@);
        lemma_a_ranking_by_pieces(query@, texts, order@);
        assert(forall|j: int| 0 <= j < entries@.len() ==> (#[trigger] entries@[j])@ == texts[j].0);
    }
    order
}

/// Ranks the entries of a list for a query as [`rank`] does, where each has a
/// name and another text that finds it too. The answer lists indices into
/// `entries`, the best first.
///
/// - KT-27: an entry has the best of these twelve steps that holds of it: 1
///   its name is the query, 2 its name starts with it, 3 its other text is it,
///   4 a later word of its name starts with it, 5 its other text starts with
///   it, 6 it is inside the name, 7 a later word of the other text starts with
///   it, 8 it is inside the other text, 9 its letters are scattered close
///   together in the name, 10 in the other text, 11 loosely in the name, 12
///   in the other text.
/// - KT-25: the answer holds exactly the entries with a step, each once, and
///   those of steps 11 and 12 only when no entry has a better one.
/// - KT-26: it is ordered by the step, in steps 9 to 12 by the smaller span in
///   the text of that step, and then by the lower index.
/// - KT-23, KT-24 and KT-8 as in [`rank`].
pub fn rank_named(query: &[u32], entries: &[Named]) -> (r: Vec<usize>)
    ensures
        spec_ranking(query@, spec_named(entries@), r@),
        // KT-25. Indices of entries, each once.
        forall|a: int| 0 <= a < r@.len() ==> (#[trigger] r@[a]) < entries@.len(),
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] != #[trigger] r@[b],
        // KT-25. Those in the first ten steps; where there is none, the others.
        forall|i: usize|
            i < entries@.len() ==> (#[trigger] r@.contains(i) <==> spec_reaches(
                query@,
                entries@[i as int].name@,
                entries@[i as int].other@,
                10,
            ) || spec_reaches(query@, entries@[i as int].name@, entries@[i as int].other@, 12)
                && forall|j: int|
                0 <= j < entries@.len() ==> !spec_reaches(
                    query@,
                    (#[trigger] entries@[j]).name@,
                    entries@[j].other@,
                    10,
                )),
        // KT-23. Nothing typed lists every entry by index.
        query@.len() == 0 ==> r@ == Seq::new(entries@.len(), |i: int| i as usize),
        // KT-27. Whatever step an entry has, those before it have it or a
        // better one.
        query@.len() > 0 ==> forall|a: int, b: int, step: int|
            #![trigger r@[a], spec_reaches(query@, entries@[r@[b] as int].name@, entries@[r@[b] as int].other@, step)]
            0 <= a < b < r@.len() && spec_reaches(
                query@,
                entries@[r@[b] as int].name@,
                entries@[r@[b] as int].other@,
                step,
            ) ==> spec_reaches(
                query@,
                entries@[r@[a] as int].name@,
                entries@[r@[a] as int].other@,
                step,
            ),
{
    let mut fits: Vec<Fit> = Vec::with_capacity(entries.len());
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            fits@.len() == i,
            forall|k: int|
                0 <= k < i ==> spec_is_fit(#[trigger] fits@[k], query@, spec_named(entries@)[k]),
        decreases entries@.len() - i,
    {
        fits.push(fit_of(query, entries[i].name.as_slice(), entries[i].other.as_slice()));
        i += 1;
    }
    let order = ranked(fits.as_slice(), Ghost(query@), Ghost(spec_named(entries@)));
    proof {
        let texts = spec_named(entries@);
        lemma_a_ranking_in_other_words(query@, texts, order@);
        assert(forall|j: int|
            0 <= j < entries@.len() ==> (#[trigger] entries@[j]).name@ == texts[j].0
                && entries@[j].other@ == texts[j].1);
    }
    order
}

/// The ranking of entries, by how each fits (KT-25 and KT-26). `texts` are
/// those that `fits` was worked out from.
pub(crate) fn ranked(
    fits: &[Fit],
    Ghost(query): Ghost<Seq<u32>>,
    Ghost(texts): Ghost<Seq<(Seq<u32>, Seq<u32>)>>,
) -> (order: Vec<usize>)
    requires
        texts.len() == fits@.len(),
        forall|i: int| 0 <= i < fits@.len() ==> spec_is_fit(#[trigger] fits@[i], query, texts[i]),
    ensures
        spec_ranking(query, texts, order@),
{
    let some_close = has_close(fits);
    let mut found: Vec<Found> = Vec::new();
    let mut i: usize = 0;
    while i < fits.len()
        invariant
            i <= fits@.len(),
            some_close == exists|j: int| 0 <= j < fits@.len() && (#[trigger] fits@[j]).step <= 10,
            spec_all_found(fits@, some_close, found@, i as int),
        decreases fits@.len() - i,
    {
        let fit = fits[i];
        let ghost before = found@;
        if fit.step <= 10 || (!some_close && fit.step <= 12) {
            found.push(Found { entry: i, step: fit.step, spread: fit.spread });
        }
        proof {
            if spec_lists(fit, some_close) {
                assert(found@[before.len() as int].entry == i);
                assert forall|k: int| 0 <= k < before.len() implies found@[k] == before[k] by {}
            }
        }
        i += 1;
    }
    let sorted = sorted_positions(found.as_slice(), 0, found.len());
    let mut order: Vec<usize> = Vec::with_capacity(sorted.len());
    let mut at: usize = 0;
    while at < sorted.len()
        invariant
            at <= sorted@.len(),
            order@.len() == at,
            spec_sorted(found@, 0, found@.len() as int, sorted@),
            forall|k: int| 0 <= k < at ==> #[trigger] order@[k] == found@[sorted@[k] as int].entry,
        decreases sorted@.len() - at,
    {
        order.push(found[sorted[at]].entry);
        at += 1;
    }
    proof {
        lemma_sorted_entries_are_the_ranking(
            query,
            texts,
            fits@,
            some_close,
            found@,
            sorted@,
            order@,
        );
    }
    order
}

/// Whether an entry is in one of the first ten steps, so that the loose ones
/// are left out (KT-25).
fn has_close(fits: &[Fit]) -> (r: bool)
    ensures
        r == exists|j: int| 0 <= j < fits@.len() && (#[trigger] fits@[j]).step <= 10,
{
    let mut i: usize = 0;
    while i < fits.len()
        invariant
            i <= fits@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] fits@[j]).step > 10,
        decreases fits@.len() - i,
    {
        if fits[i].step <= 10 {
            return true;
        }
        i += 1;
    }
    false
}

/// The entries of the sorted ones are the ranking.
proof fn lemma_sorted_entries_are_the_ranking(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    fits: Seq<Fit>,
    some_close: bool,
    found: Seq<Found>,
    sorted: Seq<usize>,
    order: Seq<usize>,
)
    requires
        texts.len() == fits.len() <= usize::MAX,
        found.len() <= usize::MAX,
        forall|i: int| 0 <= i < fits.len() ==> spec_is_fit(#[trigger] fits[i], query, texts[i]),
        some_close == exists|j: int| 0 <= j < fits.len() && (#[trigger] fits[j]).step <= 10,
        spec_all_found(fits, some_close, found, fits.len() as int),
        spec_sorted(found, 0, found.len() as int, sorted),
        order.len() == sorted.len(),
        forall|k: int|
            0 <= k < order.len() ==> #[trigger] order[k] == found[sorted[k] as int].entry,
    ensures
        spec_ranking(query, texts, order),
{
    assert forall|a: int, b: int| 0 <= a < b < order.len() implies spec_ranks_before(
        query,
        texts,
        #[trigger] order[a] as int,
        #[trigger] order[b] as int,
    ) && order[a] != order[b] by {
        let one = found[sorted[a] as int];
        let other = found[sorted[b] as int];
        assert(one.spec_leads(other));
        assert(spec_is_fit(fits[one.entry as int], query, texts[one.entry as int]));
        assert(spec_is_fit(fits[other.entry as int], query, texts[other.entry as int]));
    }
    if some_close {
        let j = choose|j: int| 0 <= j < fits.len() && (#[trigger] fits[j]).step <= 10;
        assert(spec_is_fit(fits[j], query, texts[j]));
        assert(spec_step(query, texts[j].0, texts[j].1) <= 10);
    } else {
        assert forall|j: int| 0 <= j < texts.len() implies spec_step(
            query,
            (#[trigger] texts[j]).0,
            texts[j].1,
        ) > 10 by {
            assert(spec_is_fit(fits[j], query, texts[j]));
        }
    }
    assert forall|i: usize| #[trigger]
        order.contains(i) <==> spec_ranked(query, texts, i as int) by {
        if i < texts.len() {
            assert(spec_is_fit(fits[i as int], query, texts[i as int]));
        }
        if order.contains(i) {
            let a = choose|a: int| 0 <= a < order.len() && order[a] == i;
            assert(found[sorted[a] as int].entry == i);
        }
        if spec_ranked(query, texts, i as int) {
            assert(spec_lists(fits[i as int], some_close));
            let k = choose|k: int| 0 <= k < found.len() && (#[trigger] found[k]).entry == i;
            assert(sorted.contains(k as usize));
            let a = choose|a: int| 0 <= a < sorted.len() && sorted[a] == k as usize;
            assert(order[a] == i);
        }
    }
}

/// KT-25. Which entries are in the first ten steps, in other words.
proof fn lemma_the_first_ten_in_other_words(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>)
    ensures
        forall|j: int|
            0 <= j < texts.len() ==> (spec_reaches(query, (#[trigger] texts[j]).0, texts[j].1, 10)
                <==> spec_step(query, texts[j].0, texts[j].1) <= 10),
{
    assert forall|j: int| 0 <= j < texts.len() implies (spec_reaches(
        query,
        (#[trigger] texts[j]).0,
        texts[j].1,
        10,
    ) <==> spec_step(query, texts[j].0, texts[j].1) <= 10) by {
        lemma_steps_in_other_words(query, texts[j].0, texts[j].1, 10);
    }
}

/// The clauses of [`rank`] that say its list by the pieces of each text, for
/// entries that have a name and nothing else, as the commands of component 122.
pub(crate) proof fn lemma_a_ranking_by_pieces(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    order: Seq<usize>,
)
    requires
        forall|j: int| 0 <= j < texts.len() ==> (#[trigger] texts[j]).1 == Seq::<u32>::empty(),
        spec_ranking(query, texts, order),
    ensures
        forall|i: usize|
            i < texts.len() ==> (#[trigger] order.contains(i) <==> spec_within(
                query,
                texts[i as int].0,
                2 * query.len(),
            ) || is_subsequence(query, texts[i as int].0) && forall|j: int|
                0 <= j < texts.len() ==> !spec_within(
                    query,
                    (#[trigger] texts[j]).0,
                    2 * query.len(),
                )),
        forall|a: int, b: int, most: nat|
            #![trigger order[a], spec_within(query, texts[order[b] as int].0, most)]
            0 <= a < b < order.len() && spec_within(query, texts[order[b] as int].0, most)
                ==> spec_within(query, texts[order[a] as int].0, most),
{
    assert forall|i: usize| i < texts.len() implies (#[trigger] order.contains(i) <==> spec_within(
        query,
        texts[i as int].0,
        2 * query.len(),
    ) || is_subsequence(query, texts[i as int].0) && forall|j: int|
        0 <= j < texts.len() ==> !spec_within(query, (#[trigger] texts[j]).0, 2 * query.len())) by {
        assert forall|j: int| 0 <= j < texts.len() implies (spec_step(
            query,
            (#[trigger] texts[j]).0,
            texts[j].1,
        ) <= 10 <==> spec_within(query, texts[j].0, 2 * query.len())) by {
            lemma_alone_in_other_words(query, texts[j].0);
        }
        lemma_alone_in_other_words(query, texts[i as int].0);
        if forall|j: int|
            0 <= j < texts.len() ==> !spec_within(query, (#[trigger] texts[j]).0, 2 * query.len()) {
            assert forall|j: int| 0 <= j < texts.len() implies spec_step(
                query,
                (#[trigger] texts[j]).0,
                texts[j].1,
            ) > 10 by {
                assert(!spec_within(query, texts[j].0, 2 * query.len()));
            }
        } else {
            let j = choose|j: int|
                0 <= j < texts.len() && spec_within(
                    query,
                    (#[trigger] texts[j]).0,
                    2 * query.len(),
                );
            assert(spec_step(query, texts[j].0, texts[j].1) <= 10);
        }
    }
    assert forall|a: int, b: int, most: nat|
        #![trigger order[a], spec_within(query, texts[order[b] as int].0, most)]
        0 <= a < b < order.len() && spec_within(
            query,
            texts[order[b] as int].0,
            most,
        ) implies spec_within(query, texts[order[a] as int].0, most) by {
        assert(order.contains(order[a]) && order.contains(order[b]));
        assert(spec_ranks_before(query, texts, order[a] as int, order[b] as int));
        lemma_as_close(query, texts[order[a] as int].0, texts[order[b] as int].0, most);
    }
}

/// Of the entries among the first `upto`, whether one is in the first ten
/// steps, as the code works it out.
spec fn some_close_by(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, upto: int) -> bool
    decreases upto,
{
    upto > 0 && (step_by(query, texts[upto - 1].0, texts[upto - 1].1).0 <= 10 || some_close_by(
        query,
        texts,
        upto - 1,
    ))
}

/// Whether a list has an index among its first `upto`.
spec fn has_by(list: Seq<usize>, i: int, upto: int) -> bool
    decreases upto,
{
    upto > 0 && (list[upto - 1] == i || has_by(list, i, upto - 1))
}

/// Whether the first `upto` entries are in the list exactly when they are to be
/// listed.
spec fn members_by(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    list: Seq<usize>,
    some_close: bool,
    upto: int,
) -> bool
    decreases upto,
{
    upto <= 0 || {
        let step = step_by(query, texts[upto - 1].0, texts[upto - 1].1).0;
        &&& has_by(list, upto - 1, list.len() as int) == (step <= 10 || (!some_close && step <= 12))
        &&& members_by(query, texts, list, some_close, upto - 1)
    }
}

/// Whether each of the first `upto` of the list is an entry and stands before
/// the next.
spec fn in_line_by(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    list: Seq<usize>,
    upto: int,
) -> bool
    decreases upto,
{
    upto <= 0 || {
        let j = list[upto - 1];
        &&& j < texts.len()
        &&& in_line_by(query, texts, list, upto - 1)
        &&& upto >= 2 ==> {
            let i = list[upto - 2];
            let one = step_by(query, texts[i as int].0, texts[i as int].1);
            let other = step_by(query, texts[j as int].0, texts[j as int].1);
            one.0 < other.0 || (one.0 == other.0 && (one.1 < other.1 || (one.1 == other.1 && i
                < j)))
        }
    }
}

/// Whether a list is the ranking, for the lemmas in values, which compute it.
spec fn ranking_by(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, list: Seq<usize>) -> bool {
    &&& members_by(
        query,
        texts,
        list,
        some_close_by(query, texts, texts.len() as int),
        texts.len() as int,
    )
    &&& in_line_by(query, texts, list, list.len() as int)
}

/// What [`some_close_by`] says.
proof fn lemma_some_close_by(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, upto: int)
    requires
        upto <= texts.len(),
    ensures
        some_close_by(query, texts, upto) <==> exists|j: int|
            0 <= j < upto && spec_step(query, (#[trigger] texts[j]).0, texts[j].1) <= 10,
    decreases upto,
{
    if upto > 0 {
        lemma_some_close_by(query, texts, upto - 1);
        lemma_step_by(query, texts[upto - 1].0, texts[upto - 1].1);
    }
}

/// What [`has_by`] says.
proof fn lemma_has_by(list: Seq<usize>, i: int, upto: int)
    requires
        upto <= list.len(),
    ensures
        has_by(list, i, upto) <==> exists|k: int| 0 <= k < upto && #[trigger] list[k] == i,
    decreases upto,
{
    if upto > 0 {
        lemma_has_by(list, i, upto - 1);
    }
}

/// What [`members_by`] says.
proof fn lemma_members_by(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    list: Seq<usize>,
    some_close: bool,
    upto: int,
)
    requires
        members_by(query, texts, list, some_close, upto),
    ensures
        forall|i: usize|
            i < upto ==> (#[trigger] list.contains(i) <==> {
                let step = spec_step(query, texts[i as int].0, texts[i as int].1);
                step <= 10 || (!some_close && step <= 12)
            }),
    decreases upto,
{
    if upto > 0 {
        lemma_members_by(query, texts, list, some_close, upto - 1);
        lemma_step_by(query, texts[upto - 1].0, texts[upto - 1].1);
        lemma_has_by(list, upto - 1, list.len() as int);
    }
}

/// What [`in_line_by`] says of every two places of the list.
proof fn lemma_in_line_by(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    list: Seq<usize>,
    upto: int,
)
    requires
        upto <= list.len(),
        in_line_by(query, texts, list, upto),
    ensures
        forall|a: int| 0 <= a < upto ==> (#[trigger] list[a]) < texts.len(),
        forall|a: int, b: int|
            0 <= a < b < upto ==> spec_ranks_before(
                query,
                texts,
                #[trigger] list[a] as int,
                #[trigger] list[b] as int,
            ),
    decreases upto,
{
    if upto > 0 {
        lemma_in_line_by(query, texts, list, upto - 1);
    }
    if upto >= 2 {
        let i = list[upto - 2] as int;
        let j = list[upto - 1] as int;
        lemma_step_by(query, texts[i].0, texts[i].1);
        lemma_step_by(query, texts[j].0, texts[j].1);
        assert forall|a: int, b: int| 0 <= a < b < upto implies spec_ranks_before(
            query,
            texts,
            #[trigger] list[a] as int,
            #[trigger] list[b] as int,
        ) by {
            if b == upto - 1 && a < upto - 2 {
                assert(spec_ranks_before(query, texts, list[a] as int, i));
            }
        }
    }
}

/// A list that is computed to be the ranking is the one there is.
proof fn lemma_ranking_by(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    order: Seq<usize>,
    list: Seq<usize>,
)
    requires
        texts.len() <= usize::MAX,
        spec_ranking(query, texts, order),
        ranking_by(query, texts, list),
    ensures
        order == list,
{
    let some_close = some_close_by(query, texts, texts.len() as int);
    lemma_some_close_by(query, texts, texts.len() as int);
    lemma_members_by(query, texts, list, some_close, texts.len() as int);
    lemma_in_line_by(query, texts, list, list.len() as int);
    assert forall|a: int, b: int|
        0 <= a < list.len() && 0 <= b < list.len() && a != b implies list[a] != list[b] by {
        if a < b {
            assert(spec_ranks_before(query, texts, list[a] as int, list[b] as int));
        } else {
            assert(spec_ranks_before(query, texts, list[b] as int, list[a] as int));
        }
    }
    lemma_kt26_the_ranking_is_the_only_one(query, texts, order, list);
}

/// The clauses of [`rank`] and [`rank_named`] that say a ranking in other
/// words.
proof fn lemma_a_ranking_in_other_words(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    order: Seq<usize>,
)
    requires
        texts.len() <= usize::MAX,
        spec_ranking(query, texts, order),
    ensures
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < texts.len(),
        forall|a: int, b: int|
            0 <= a < b < order.len() ==> #[trigger] order[a] != #[trigger] order[b],
        query.len() == 0 ==> order == Seq::new(texts.len(), |i: int| i as usize),
        forall|i: usize|
            i < texts.len() ==> (#[trigger] order.contains(i) <==> spec_reaches(
                query,
                texts[i as int].0,
                texts[i as int].1,
                10,
            ) || spec_reaches(query, texts[i as int].0, texts[i as int].1, 12) && forall|j: int|
                0 <= j < texts.len() ==> !spec_reaches(
                    query,
                    (#[trigger] texts[j]).0,
                    texts[j].1,
                    10,
                )),
        query.len() > 0 ==> forall|a: int, b: int, step: int|
            #![trigger order[a], spec_reaches(query, texts[order[b] as int].0, texts[order[b] as int].1, step)]
            0 <= a < b < order.len() && spec_reaches(
                query,
                texts[order[b] as int].0,
                texts[order[b] as int].1,
                step,
            ) ==> spec_reaches(query, texts[order[a] as int].0, texts[order[a] as int].1, step),
{
    assert forall|a: int| 0 <= a < order.len() implies (#[trigger] order[a]) < texts.len() by {
        assert(order.contains(order[a]));
    }
    if query.len() == 0 {
        let all = Seq::new(texts.len(), |i: int| i as usize);
        assert(query =~= Seq::empty());
        assert forall|i: int| 0 <= i < texts.len() implies spec_step(
            query,
            (#[trigger] texts[i]).0,
            texts[i].1,
        ) == 1 && spec_spread(query, texts[i].0, texts[i].1) == 0 by {
            lemma_kt23_nothing_typed_fits_every_entry(texts[i].0, texts[i].1);
        }
        assert forall|i: usize| #[trigger]
            all.contains(i) <==> spec_ranked(query, texts, i as int) by {
            if i < texts.len() {
                assert(all[i as int] == i);
            }
        }
        lemma_kt26_the_ranking_is_the_only_one(query, texts, order, all);
    }
    assert forall|i: usize| i < texts.len() implies (#[trigger] order.contains(i) <==> spec_reaches(
        query,
        texts[i as int].0,
        texts[i as int].1,
        10,
    ) || spec_reaches(query, texts[i as int].0, texts[i as int].1, 12) && forall|j: int|
        0 <= j < texts.len() ==> !spec_reaches(query, (#[trigger] texts[j]).0, texts[j].1, 10)) by {
        lemma_the_first_ten_in_other_words(query, texts);
        lemma_steps_in_other_words(query, texts[i as int].0, texts[i as int].1, 12);
    }
    assert forall|a: int, b: int, step: int|
        #![trigger order[a], spec_reaches(query, texts[order[b] as int].0, texts[order[b] as int].1, step)]
        query.len() > 0 && 0 <= a < b < order.len() && spec_reaches(
            query,
            texts[order[b] as int].0,
            texts[order[b] as int].1,
            step,
        ) implies spec_reaches(query, texts[order[a] as int].0, texts[order[a] as int].1, step) by {
        let one = texts[order[a] as int];
        let other = texts[order[b] as int];
        lemma_steps_in_other_words(query, one.0, one.1, step);
        lemma_steps_in_other_words(query, other.0, other.1, step);
        assert(spec_ranks_before(query, texts, order[a] as int, order[b] as int));
    }
}

/// A list that is extended keeps the places it had, and has the new one.
proof fn lemma_contains_push(order: Seq<usize>, value: usize)
    ensures
        forall|i: usize| #[trigger]
            order.push(value).contains(i) <==> order.contains(i) || i == value,
{
    let longer = order.push(value);
    assert(longer[order.len() as int] == value);
    assert forall|i: usize| order.contains(i) implies #[trigger] longer.contains(i) by {
        let j = choose|j: int| 0 <= j < order.len() && order[j] == i;
        assert(longer[j] == i);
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

/// KT-23. Nothing typed fits every entry the best way, whatever its texts are.
pub proof fn lemma_kt23_nothing_typed_fits_every_entry(name: Seq<u32>, other: Seq<u32>)
    ensures
        is_subsequence(Seq::<u32>::empty(), name),
        spec_step(Seq::empty(), name, other) == 1,
        spec_spread(Seq::empty(), name, other) == 0,
{
    assert(is_matching(Seq::empty(), name, Seq::<int>::empty()));
}

/// KT-23 in values, `b` typed over `a`, one code point and `b`: a later word
/// starts after a control character, a space and each ASCII mark, after U+2010
/// to U+206F and after U+3000 to U+303F. After any other, as a digit or a
/// letter of any script, `b` is inside a word.
pub proof fn lemma_kt23_where_a_word_starts_in_values(c: u32)
    ensures
        spec_step(seq!['b' as u32], seq!['a' as u32, c, 'b' as u32], Seq::empty()) == (if c <= 0x2F
            || 0x3A <= c <= 0x40 || 0x5B <= c <= 0x60 || 0x7B <= c <= 0x7F || 0x2010 <= c <= 0x206F
            || 0x3000 <= c <= 0x303F {
            4int
        } else {
            6
        }),
{
    let query = seq!['b' as u32];
    let text = seq!['a' as u32, c, 'b' as u32];
    lemma_step_by(query, text, Seq::empty());
    reveal_with_fuel(piece_by, 2);
    reveal_with_fuel(inside_by, 4);
}

/// KT-25 in values: `logs` typed. "lost images" has the letters over eleven
/// code points, more than twice four, so beside "server logs" it is left out,
/// and alone it is listed.
pub proof fn lemma_kt25_logs_in_values(both: Seq<usize>, alone: Seq<usize>)
    requires
        spec_ranking(
            spec_spelled("logs"),
            seq![
                (spec_spelled("lost images"), Seq::empty()),
                (spec_spelled("server logs"), Seq::empty()),
            ],
            both,
        ),
        spec_ranking(
            spec_spelled("logs"),
            seq![(spec_spelled("lost images"), Seq::empty())],
            alone,
        ),
    ensures
        both == seq![1usize],
        alone == seq![0usize],
{
    reveal_strlit("logs");
    reveal_strlit("lost images");
    reveal_strlit("server logs");
    assert(spec_spelled("logs") =~= seq![108u32, 111, 103, 115]);
    assert(spec_spelled("lost images") =~= seq![
        108u32,
        111,
        115,
        116,
        32,
        105,
        109,
        97,
        103,
        101,
        115,
    ]);
    assert(spec_spelled("server logs") =~= seq![
        115u32,
        101,
        114,
        118,
        101,
        114,
        32,
        108,
        111,
        103,
        115,
    ]);
    assert({
        let lost_images = seq![108u32, 111, 115, 116, 32, 105, 109, 97, 103, 101, 115];
        let server_logs = seq![115u32, 101, 114, 118, 101, 114, 32, 108, 111, 103, 115];
        ranking_by(
            seq![108u32, 111, 103, 115],
            seq![(lost_images, Seq::empty()), (server_logs, Seq::empty())],
            seq![1usize],
        )
    }) by (compute_only);
    assert({
        let lost_images = seq![108u32, 111, 115, 116, 32, 105, 109, 97, 103, 101, 115];
        ranking_by(seq![108u32, 111, 103, 115], seq![(lost_images, Seq::empty())], seq![0usize])
    }) by (compute_only);
    lemma_ranking_by(
        spec_spelled("logs"),
        seq![
            (spec_spelled("lost images"), Seq::empty()),
            (spec_spelled("server logs"), Seq::empty()),
        ],
        both,
        seq![1usize],
    );
    lemma_ranking_by(
        spec_spelled("logs"),
        seq![(spec_spelled("lost images"), Seq::empty())],
        alone,
        seq![0usize],
    );
}

/// KT-26. The query and the texts leave one ranking, so it depends on nothing
/// else.
pub proof fn lemma_kt26_the_ranking_is_the_only_one(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_ranking(query, texts, one),
        spec_ranking(query, texts, other),
    ensures
        one == other,
{
    let before = |i: usize, j: usize| spec_ranks_before(query, texts, i as int, j as int);
    lemma_strictly_ordered_lists_agree(one, other, before);
}

/// KT-23 to KT-27 in values: `ann` typed over fifteen entries, a name and what
/// else finds it. By index from the last, the best: 14 is "ann"; 13 and 12
/// start with it, the lower index first though "annette" is longer; 11 is
/// "zed", found by "ann"; 10 has it as a later word; 9 has it at the start of
/// the other text, and so has 7, whose name has it inside; 8 has it inside; 6
/// and 5 have it so in the other text. 4 has the letters over four code points
/// and 3 over five; 2 has them over five in the other text. 1 and 0 have them
/// over eight, which is loose, and are left out.
pub proof fn lemma_kt27_the_steps_in_values(order: Seq<usize>)
    requires
        spec_ranking(
            spec_spelled("ann"),
            seq![
                (spec_spelled("zed"), spec_spelled("a long name")),
                (spec_spelled("a long name"), spec_spelled("zed")),
                (spec_spelled("zed"), spec_spelled("a nine")),
                (spec_spelled("a nine"), spec_spelled("zed")),
                (spec_spelled("an nut"), spec_spelled("zed")),
                (spec_spelled("zed"), spec_spelled("joanna")),
                (spec_spelled("zed"), spec_spelled("mary ann")),
                (spec_spelled("joanna"), spec_spelled("annette")),
                (spec_spelled("joanna"), spec_spelled("zed")),
                (spec_spelled("zed"), spec_spelled("annette")),
                (spec_spelled("mary ann"), spec_spelled("zed")),
                (spec_spelled("zed"), spec_spelled("ann")),
                (spec_spelled("annette"), spec_spelled("zed")),
                (spec_spelled("anna"), spec_spelled("zed")),
                (spec_spelled("ann"), spec_spelled("zed")),
            ],
            order,
        ),
    ensures
        order == seq![14usize, 12, 13, 11, 10, 7, 9, 8, 6, 5, 4, 3, 2],
{
    reveal_strlit("ann");
    reveal_strlit("zed");
    reveal_strlit("a long name");
    reveal_strlit("a nine");
    reveal_strlit("an nut");
    reveal_strlit("joanna");
    reveal_strlit("mary ann");
    reveal_strlit("annette");
    reveal_strlit("anna");
    assert(spec_spelled("ann") =~= seq![97u32, 110, 110]);
    assert(spec_spelled("zed") =~= seq![122u32, 101, 100]);
    assert(spec_spelled("a long name") =~= seq![
        97u32,
        32,
        108,
        111,
        110,
        103,
        32,
        110,
        97,
        109,
        101,
    ]);
    assert(spec_spelled("a nine") =~= seq![97u32, 32, 110, 105, 110, 101]);
    assert(spec_spelled("an nut") =~= seq![97u32, 110, 32, 110, 117, 116]);
    assert(spec_spelled("joanna") =~= seq![106u32, 111, 97, 110, 110, 97]);
    assert(spec_spelled("mary ann") =~= seq![109u32, 97, 114, 121, 32, 97, 110, 110]);
    assert(spec_spelled("annette") =~= seq![97u32, 110, 110, 101, 116, 116, 101]);
    assert(spec_spelled("anna") =~= seq![97u32, 110, 110, 97]);
    assert({
        let zed = seq![122u32, 101, 100];
        let a_long_name = seq![97u32, 32, 108, 111, 110, 103, 32, 110, 97, 109, 101];
        let a_nine = seq![97u32, 32, 110, 105, 110, 101];
        let an_nut = seq![97u32, 110, 32, 110, 117, 116];
        let joanna = seq![106u32, 111, 97, 110, 110, 97];
        let mary_ann = seq![109u32, 97, 114, 121, 32, 97, 110, 110];
        let annette = seq![97u32, 110, 110, 101, 116, 116, 101];
        let ann = seq![97u32, 110, 110];
        let anna = seq![97u32, 110, 110, 97];
        ranking_by(
            seq![97u32, 110, 110],
            seq![
                (zed, a_long_name),
                (a_long_name, zed),
                (zed, a_nine),
                (a_nine, zed),
                (an_nut, zed),
                (zed, joanna),
                (zed, mary_ann),
                (joanna, annette),
                (joanna, zed),
                (zed, annette),
                (mary_ann, zed),
                (zed, ann),
                (annette, zed),
                (anna, zed),
                (ann, zed),
            ],
            seq![14usize, 12, 13, 11, 10, 7, 9, 8, 6, 5, 4, 3, 2],
        )
    }) by (compute_only);
    lemma_ranking_by(
        spec_spelled("ann"),
        seq![
            (spec_spelled("zed"), spec_spelled("a long name")),
            (spec_spelled("a long name"), spec_spelled("zed")),
            (spec_spelled("zed"), spec_spelled("a nine")),
            (spec_spelled("a nine"), spec_spelled("zed")),
            (spec_spelled("an nut"), spec_spelled("zed")),
            (spec_spelled("zed"), spec_spelled("joanna")),
            (spec_spelled("zed"), spec_spelled("mary ann")),
            (spec_spelled("joanna"), spec_spelled("annette")),
            (spec_spelled("joanna"), spec_spelled("zed")),
            (spec_spelled("zed"), spec_spelled("annette")),
            (spec_spelled("mary ann"), spec_spelled("zed")),
            (spec_spelled("zed"), spec_spelled("ann")),
            (spec_spelled("annette"), spec_spelled("zed")),
            (spec_spelled("anna"), spec_spelled("zed")),
            (spec_spelled("ann"), spec_spelled("zed")),
        ],
        order,
        seq![14usize, 12, 13, 11, 10, 7, 9, 8, 6, 5, 4, 3, 2],
    );
}

/// KT-25 to KT-27 in values: `ann` typed where nothing fits better than
/// loosely. All that have the letters are listed: first the names, 3 with them
/// over eight code points before 1 over twelve, then the other texts, 2 over
/// eight before 0 over twelve. 4 has not the letters.
pub proof fn lemma_kt27_loose_steps_in_values(order: Seq<usize>)
    requires
        spec_ranking(
            spec_spelled("ann"),
            seq![
                (spec_spelled("zed"), spec_spelled("a very long name")),
                (spec_spelled("a very long name"), spec_spelled("zed")),
                (spec_spelled("zed"), spec_spelled("a long name")),
                (spec_spelled("a long name"), spec_spelled("zed")),
                (spec_spelled("zed"), Seq::empty()),
            ],
            order,
        ),
    ensures
        order == seq![3usize, 1, 2, 0],
{
    reveal_strlit("ann");
    reveal_strlit("zed");
    reveal_strlit("a very long name");
    reveal_strlit("a long name");
    assert(spec_spelled("ann") =~= seq![97u32, 110, 110]);
    assert(spec_spelled("zed") =~= seq![122u32, 101, 100]);
    assert(spec_spelled("a very long name") =~= seq![
        97u32,
        32,
        118,
        101,
        114,
        121,
        32,
        108,
        111,
        110,
        103,
        32,
        110,
        97,
        109,
        101,
    ]);
    assert(spec_spelled("a long name") =~= seq![
        97u32,
        32,
        108,
        111,
        110,
        103,
        32,
        110,
        97,
        109,
        101,
    ]);
    assert({
        let zed = seq![122u32, 101, 100];
        let a_very_long_name = seq![
            97u32,
            32,
            118,
            101,
            114,
            121,
            32,
            108,
            111,
            110,
            103,
            32,
            110,
            97,
            109,
            101,
        ];
        let a_long_name = seq![97u32, 32, 108, 111, 110, 103, 32, 110, 97, 109, 101];
        ranking_by(
            seq![97u32, 110, 110],
            seq![
                (zed, a_very_long_name),
                (a_very_long_name, zed),
                (zed, a_long_name),
                (a_long_name, zed),
                (zed, Seq::empty()),
            ],
            seq![3usize, 1, 2, 0],
        )
    }) by (compute_only);
    lemma_ranking_by(
        spec_spelled("ann"),
        seq![
            (spec_spelled("zed"), spec_spelled("a very long name")),
            (spec_spelled("a very long name"), spec_spelled("zed")),
            (spec_spelled("zed"), spec_spelled("a long name")),
            (spec_spelled("a long name"), spec_spelled("zed")),
            (spec_spelled("zed"), Seq::empty()),
        ],
        order,
        seq![3usize, 1, 2, 0],
    );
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

} // verus!
