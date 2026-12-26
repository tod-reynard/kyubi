// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which emoji what is typed finds, by their short codes and names, and in
//! which order (D517): those that hold it in one piece as every list has them
//! (D551), and behind them those that it finds with letters left out or with
//! one slip of the finger.
//!
//! Component 183 of [verification.md](../../../docs/verification.md),
//! properties ES-1 to ES-8. The shell gives the texts case-folded, with a space
//! for each `_` or inner `-`, and in the order that equals are to keep.
use vstd::prelude::*;

use crate::keys::{Leads, Named, fit_of, separates, sorted_positions};
#[cfg(verus_only)]
use crate::keys::{
    lemma_steps_in_other_words, separates_by, spec_has_piece, spec_has_word, spec_named,
    spec_piece_at, spec_separates, spec_sorted,
};

verus! {

/// An entry that is found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Match {
    /// Its index.
    pub entry: usize,
    /// Whether it is so near to what is typed that `enter` may take it though
    /// nobody chose it (ES-7).
    pub near: bool,
}

/// ES-2. Whether letters may be left out of `query`: it has three or more, and
/// not all of them are the same.
pub open spec fn spec_scatters(query: Seq<u32>) -> bool {
    query.len() >= 3 && exists|k: int| 0 < k < query.len() && #[trigger] query[k] != query[0]
}

/// Whether a word of `text` starts at place `p` (KT-23).
pub open spec fn spec_starts_word(text: Seq<u32>, p: int) -> bool {
    0 <= p < text.len() && (p == 0 || spec_separates(text[p - 1]))
}

/// The first place in `text` from `from` on where `c` stands, and its length
/// where there is none.
pub open spec fn spec_next(text: Seq<u32>, c: u32, from: int) -> int
    decreases text.len() - from,
{
    if from >= text.len() {
        text.len() as int
    } else if text[from] == c {
        from
    } else {
        spec_next(text, c, from + 1)
    }
}

/// The place of the last of the first `count` letters of `query`, where the
/// first stands at `p` and each other one as early as it can.
pub open spec fn spec_end(query: Seq<u32>, text: Seq<u32>, p: int, count: int) -> int
    decreases count,
{
    if count <= 1 {
        p
    } else {
        spec_next(text, query[count - 1], spec_end(query, text, p, count - 1) + 1)
    }
}

/// ES-3. How many code points of `text` the letters of `query` take in their
/// order when the first stands at `p`, the fewest; 0 where they are not there.
pub open spec fn spec_taken(query: Seq<u32>, text: Seq<u32>, p: int) -> int {
    let end = spec_end(query, text, p, query.len() as int);
    if text[p] == query[0] && end < text.len() {
        end - p + 1
    } else {
        0
    }
}

/// ES-3. The fewest that they take from the start of a word, among those that
/// start before `upto`; 0 where they are not there.
pub open spec fn spec_least(query: Seq<u32>, text: Seq<u32>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = spec_least(query, text, upto - 1);
        let here = if spec_starts_word(text, upto - 1) {
            spec_taken(query, text, upto - 1)
        } else {
            0
        };
        if here > 0 && (before == 0 || here < before) {
            here
        } else {
            before
        }
    }
}

/// ES-4. A wrong letter: the piece of `text` from `p` on is `query` but for the
/// letter `i`, which is not the first and stands for one of the same word.
pub open spec fn spec_wrong(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 < i < query.len()
    &&& p + query.len() <= text.len()
    &&& !spec_separates(text[p + i])
    &&& forall|k: int| 0 <= k < query.len() && k != i ==> #[trigger] query[k] == text[p + k]
}

/// ES-4. Two switched letters: the piece is `query` but for `i` and the one
/// behind it, each of which stands in the other's place.
pub open spec fn spec_switched(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 <= i < query.len() - 1
    &&& p + query.len() <= text.len()
    &&& query[i] == text[p + i + 1]
    &&& query[i + 1] == text[p + i]
    &&& forall|k: int|
        0 <= k < query.len() && k != i && k != i + 1 ==> #[trigger] query[k] == text[p + k]
}

/// ES-4. A letter too many: the piece is `query` without the letter `i`, which
/// is not the first.
pub open spec fn spec_extra(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 < i < query.len()
    &&& p + query.len() - 1 <= text.len()
    &&& forall|k: int| 0 <= k < i ==> #[trigger] query[k] == text[p + k]
    &&& forall|k: int| i < k < query.len() ==> #[trigger] query[k] == text[p + k - 1]
}

/// ES-4. Whether a piece as long as `query` from `p` on is one slip from it.
pub open spec fn spec_slip_as_long(query: Seq<u32>, text: Seq<u32>, p: int) -> bool {
    exists|i: int|
        #![trigger spec_wrong(query, text, p, i)]
        #![trigger spec_switched(query, text, p, i)]
        spec_wrong(query, text, p, i) || spec_switched(query, text, p, i)
}

/// ES-4. Whether a piece one shorter from `p` on is one slip from it.
pub open spec fn spec_slip_shorter(query: Seq<u32>, text: Seq<u32>, p: int) -> bool {
    exists|i: int| spec_extra(query, text, p, i)
}

/// ES-4. Whether all of `text` is one slip from `query`.
pub open spec fn spec_slip_whole(query: Seq<u32>, text: Seq<u32>) -> bool {
    ||| text.len() == query.len() && spec_slip_as_long(query, text, 0)
    ||| text.len() == query.len() - 1 && spec_slip_shorter(query, text, 0)
}

/// ES-4. Whether something in `text` that starts as a word does is one slip
/// from `query`.
pub open spec fn spec_slip_word(query: Seq<u32>, text: Seq<u32>) -> bool {
    exists|p: int| #[trigger]
        spec_starts_word(text, p) && (spec_slip_as_long(query, text, p) || spec_slip_shorter(
            query,
            text,
            p,
        ))
}

/// ES-5. How an entry that has the query in no piece fits it, by its step from
/// 9, the best, to 16, and 17 where it does not.
pub open spec fn spec_loose_step(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let most = 2 * query.len();
    let in_name = spec_least(query, name, name.len() as int);
    let in_other = spec_least(query, other, other.len() as int);
    let slips = query.len() >= 4;
    if !spec_scatters(query) {
        17
    } else if name.len() > 0 && 0 < spec_taken(query, name, 0) <= query.len() + 2 {
        9
    } else if slips && spec_slip_whole(query, name) {
        10
    } else if 0 < in_name <= most {
        11
    } else if slips && spec_slip_word(query, name) {
        12
    } else if 0 < in_other <= most {
        13
    } else if slips && spec_slip_word(query, other) {
        14
    } else if in_name > 0 {
        15
    } else if in_other > 0 {
        16
    } else {
        17
    }
}

/// ES-1 and ES-5. The step of an entry, from 1, the best, to 16, and 17 where
/// it does not fit: the first eight are KT-27's.
pub open spec fn spec_step(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let whole = crate::keys::spec_step(query, name, other);
    if whole <= 8 {
        whole
    } else {
        spec_loose_step(query, name, other)
    }
}

/// ES-7. Whether an entry is near what is typed: it is in one of the first nine
/// steps.
pub open spec fn spec_near(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> bool {
    spec_step(query, name, other) <= 9
}

/// ES-6. How far the letters stand apart in the text an entry has its step by,
/// where the step is one of letters left out behind the near ones, and 0 in the
/// others.
pub open spec fn spec_spread(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let step = spec_step(query, name, other);
    if step == 11 || step == 15 {
        spec_least(query, name, name.len() as int)
    } else if step == 13 || step == 16 {
        spec_least(query, other, other.len() as int)
    } else {
        0
    }
}

/// ES-5. Whether the entry `i` is listed. The near ones always are, those in
/// steps 10 to 14 while no entry has the query in one piece, and those in the
/// last two while no entry is in a better one.
pub open spec fn spec_listed(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, i: int) -> bool {
    &&& 0 <= i < texts.len()
    &&& {
        ||| spec_near(query, texts[i].0, texts[i].1)
        ||| spec_step(query, texts[i].0, texts[i].1) <= 14 && forall|j: int|
            0 <= j < texts.len() ==> spec_step(query, (#[trigger] texts[j]).0, texts[j].1) > 8
        ||| spec_step(query, texts[i].0, texts[i].1) <= 16 && forall|j: int|
            0 <= j < texts.len() ==> spec_step(query, (#[trigger] texts[j]).0, texts[j].1) > 14
    }
}

/// ES-6. Whether the entry `i` stands before the entry `j`: by the step, then
/// by the smaller spread, then by the lower index.
pub open spec fn spec_before(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    i: int,
    j: int,
) -> bool {
    let (one, other) = (texts[i], texts[j]);
    let (a, b) = (spec_step(query, one.0, one.1), spec_step(query, other.0, other.1));
    let (c, d) = (spec_spread(query, one.0, one.1), spec_spread(query, other.0, other.1));
    a < b || a == b && (c < d || c == d && i < j)
}

/// ES-5 to ES-7. Whether `found` is the answer: it holds exactly the entries
/// that are listed, each once and before those that it stands before, and says
/// of each whether it is near.
pub open spec fn spec_found(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    found: Seq<Match>,
) -> bool {
    &&& forall|i: int|
        (exists|a: int| 0 <= a < found.len() && (#[trigger] found[a]).entry == i)
            <==> #[trigger] spec_listed(query, texts, i)
    &&& forall|a: int, b: int|
        0 <= a < b < found.len() ==> spec_before(
            query,
            texts,
            (#[trigger] found[a]).entry as int,
            (#[trigger] found[b]).entry as int,
        )
    &&& forall|a: int|
        0 <= a < found.len() ==> ((#[trigger] found[a]).near <==> spec_near(
            query,
            texts[found[a].entry as int].0,
            texts[found[a].entry as int].1,
        ))
}

/// ES-3 in other words: whether the letters of `query` stand in `text` in their
/// order, the first at `p`, over no more than `most` code points. `at` says
/// where each stands.
pub open spec fn spec_placed(
    query: Seq<u32>,
    text: Seq<u32>,
    p: int,
    most: int,
    at: Seq<int>,
) -> bool {
    &&& at.len() == query.len()
    &&& at[0] == p
    &&& at.last() - p < most
    &&& forall|k: int|
        0 <= k < at.len() ==> 0 <= #[trigger] at[k] < text.len() && text[at[k]] == query[k]
    &&& forall|k: int, l: int| 0 <= k < l < at.len() ==> #[trigger] at[k] < #[trigger] at[l]
}

/// ES-3 in other words: whether there are such places.
pub open spec fn spec_stand_within(query: Seq<u32>, text: Seq<u32>, p: int, most: int) -> bool {
    exists|at: Seq<int>| spec_placed(query, text, p, most, at)
}

/// Where an entry that is listed stands.
#[derive(Clone, Copy)]
struct Stands {
    entry: usize,
    step: u8,
    spread: usize,
}

impl Leads for Stands {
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

/// What the entries that `query` finds are, the best first. `query` and the
/// texts are case-folded code points; an entry has a name and another text
/// that finds it too.
///
/// - ES-1: an entry that has the query in one piece is found as every list
///   finds it (KT-23, KT-27), before all others.
/// - ES-2: letters are left out of nothing shorter than three letters, or of
///   one letter alone, and no slip is forgiven in fewer than four.
/// - ES-3: with letters left out, the first stands where a word starts, and
///   what counts is over how few code points they stand.
/// - ES-4: a slip is a wrong letter, a letter too many or two switched, in a
///   piece that starts where a word does. The first letter is right or
///   switched with the second.
/// - ES-5: behind the pieces, the best first: the letters from the name's first
///   on, with at most two others between; a name that is one slip away; the
///   letters in the name over at most twice their number; a word of the name
///   one slip away; the same two of the other text; the letters over more, in
///   the name and then in the other text. All but the first of these are
///   listed only where nothing has the query in one piece, and the last two
///   only where nothing has a better step.
/// - ES-6: near ones are equals; of others with letters left out those come
///   first whose letters take fewer code points; and then the index decides.
/// - ES-7: `near` are the pieces and the first of these.
/// - ES-8: no precondition and no panic.
pub fn emoji_found(query: &[u32], entries: &[Named]) -> (found: Vec<Match>)
    ensures
        spec_found(query@, spec_named(entries@), found@),
        // ES-5. Entries, each once.
        forall|a: int| 0 <= a < found@.len() ==> (#[trigger] found@[a]).entry < entries@.len(),
        forall|a: int, b: int|
            0 <= a < b < found@.len() ==> (#[trigger] found@[a]).entry != (
            #[trigger] found@[b]).entry,
        // ES-5 and ES-7. Those that are near stand first.
        forall|a: int, b: int|
            0 <= a < b < found@.len() && (#[trigger] found@[b]).near ==> (
            #[trigger] found@[a]).near,
        // ES-5 and ES-7. Beside a piece there are only near ones.
        (exists|j: int|
            0 <= j < entries@.len() && spec_step(
                query@,
                (#[trigger] entries@[j]).name@,
                entries@[j].other@,
            ) <= 8) ==> forall|a: int| 0 <= a < found@.len() ==> (#[trigger] found@[a]).near,
{
    let mut stands: Vec<Stands> = Vec::with_capacity(entries.len());
    let mut best: u8 = 17;
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            stands@.len() == i,
            forall|k: int| 0 <= k < i ==> spec_stands(query@, entries@, #[trigger] stands@[k], k),
            forall|k: int| 0 <= k < i ==> best <= (#[trigger] stands@[k]).step,
            best == 17 || exists|k: int| 0 <= k < i && (#[trigger] stands@[k]).step == best,
        decreases entries@.len() - i,
    {
        let (step, spread) = step_of(
            query,
            entries[i].name.as_slice(),
            entries[i].other.as_slice(),
        );
        let ghost before = stands@;
        stands.push(Stands { entry: i, step, spread });
        proof {
            assert(forall|k: int| 0 <= k < i ==> stands@[k] == before[k]);
            assert(stands@[i as int].step == step);
            if best != 17 {
                let k = choose|k: int| 0 <= k < i && (#[trigger] before[k]).step == best;
                assert(stands@[k].step == best);
            }
        }
        if step < best {
            best = step;
        }
        i += 1;
    }
    let last: u8 = if best <= 8 {
        9
    } else if best <= 14 {
        14
    } else {
        16
    };
    let sorted = sorted_positions(stands.as_slice(), 0, stands.len());
    let mut found: Vec<Match> = Vec::new();
    let mut at: usize = 0;
    while at < sorted.len() && stands[sorted[at]].step <= last
        invariant
            at <= sorted@.len(),
            found@.len() == at,
            spec_sorted(stands@, 0, stands@.len() as int, sorted@),
            forall|k: int| 0 <= k < stands@.len() ==> (#[trigger] stands@[k]).entry == k,
            spec_taken_over(stands@, sorted@, last, found@),
        ensures
            at == sorted@.len() || stands@[sorted@[at as int] as int].step > last,
        decreases sorted@.len() - at,
    {
        let one = stands[sorted[at]];
        found.push(Match { entry: one.entry, near: one.step <= 9 });
        at += 1;
    }
    proof {
        lemma_the_answer(query@, entries@, stands@, best, last, sorted@, found@);
    }
    found
}

/// Whether `one` says where the entry `k` stands.
spec fn spec_stands(query: Seq<u32>, entries: Seq<Named>, one: Stands, k: int) -> bool {
    &&& one.entry == k
    &&& one.step == spec_step(query, entries[k].name@, entries[k].other@)
    &&& one.spread == spec_spread(query, entries[k].name@, entries[k].other@)
}

/// Whether `found` says of the first of the sorted entries what they are, none
/// of them in a step behind `last`.
spec fn spec_taken_over(
    stands: Seq<Stands>,
    sorted: Seq<usize>,
    last: u8,
    found: Seq<Match>,
) -> bool {
    forall|k: int|
        0 <= k < found.len() ==> {
            &&& (#[trigger] found[k]).entry == sorted[k]
            &&& found[k].near == (stands[sorted[k] as int].step <= 9)
            &&& stands[sorted[k] as int].step <= last
        }
}

/// The sorted entries up to the last step that is listed are the answer.
proof fn lemma_the_answer(
    query: Seq<u32>,
    entries: Seq<Named>,
    stands: Seq<Stands>,
    best: u8,
    last: u8,
    sorted: Seq<usize>,
    found: Seq<Match>,
)
    requires
        stands.len() == entries.len() <= usize::MAX,
        forall|k: int|
            0 <= k < entries.len() ==> spec_stands(query, entries, #[trigger] stands[k], k),
        forall|k: int| 0 <= k < stands.len() ==> best <= (#[trigger] stands[k]).step,
        best == 17 || exists|k: int| 0 <= k < stands.len() && (#[trigger] stands[k]).step == best,
        last == if best <= 8 {
            9u8
        } else if best <= 14 {
            14u8
        } else {
            16u8
        },
        spec_sorted(stands, 0, stands.len() as int, sorted),
        found.len() <= sorted.len(),
        found.len() == sorted.len() || stands[sorted[found.len() as int] as int].step > last,
        spec_taken_over(stands, sorted, last, found),
    ensures
        spec_found(query, spec_named(entries), found),
        forall|a: int, b: int|
            0 <= a < b < found.len() ==> (#[trigger] found[a]).entry != (#[trigger] found[b]).entry,
        forall|a: int, b: int|
            0 <= a < b < found.len() && (#[trigger] found[b]).near ==> (#[trigger] found[a]).near,
        (exists|j: int|
            0 <= j < entries.len() && spec_step(
                query,
                (#[trigger] entries[j]).name@,
                entries[j].other@,
            ) <= 8) ==> forall|a: int| 0 <= a < found.len() ==> (#[trigger] found[a]).near,
{
    let texts = spec_named(entries);
    if exists|j: int|
        0 <= j < entries.len() && spec_step(query, (#[trigger] entries[j]).name@, entries[j].other@)
            <= 8 {
        let j = choose|j: int|
            0 <= j < entries.len() && spec_step(
                query,
                (#[trigger] entries[j]).name@,
                entries[j].other@,
            ) <= 8;
        assert(spec_stands(query, entries, stands[j], j));
        assert(best <= stands[j].step);
    }
    assert forall|a: int, b: int| 0 <= a < b < found.len() implies {
        &&& spec_before(
            query,
            texts,
            (#[trigger] found[a]).entry as int,
            (#[trigger] found[b]).entry as int,
        )
        &&& found[a].entry != found[b].entry
        &&& found[b].near ==> found[a].near
    } by {
        let one = stands[sorted[a] as int];
        let other = stands[sorted[b] as int];
        assert(one.spec_leads(other));
        assert(spec_stands(query, entries, one, sorted[a] as int));
        assert(spec_stands(query, entries, other, sorted[b] as int));
    }
    assert forall|a: int| 0 <= a < found.len() implies ((#[trigger] found[a]).near <==> spec_near(
        query,
        texts[found[a].entry as int].0,
        texts[found[a].entry as int].1,
    )) by {
        assert(spec_stands(query, entries, stands[sorted[a] as int], sorted[a] as int));
    }
    assert forall|j: int| 0 <= j < texts.len() implies spec_step(
        query,
        (#[trigger] texts[j]).0,
        texts[j].1,
    ) == stands[j].step by {
        assert(spec_stands(query, entries, stands[j], j));
    }
    assert forall|i: int|
        (exists|a: int| 0 <= a < found.len() && (#[trigger] found[a]).entry == i)
            <==> #[trigger] spec_listed(query, texts, i) by {
        if exists|a: int| 0 <= a < found.len() && (#[trigger] found[a]).entry == i {
            let a = choose|a: int| 0 <= a < found.len() && (#[trigger] found[a]).entry == i;
            assert(texts[i].0 == entries[i].name@);
            assert(stands[sorted[a] as int].step <= last);
            assert forall|j: int| 0 <= j < texts.len() implies spec_step(
                query,
                (#[trigger] texts[j]).0,
                texts[j].1,
            ) >= best by {
                assert(stands[j].step >= best);
            }
        }
        if spec_listed(query, texts, i) {
            assert(texts[i].0 == entries[i].name@);
            assert(stands[i].step <= last) by {
                if best != 17 {
                    let k = choose|k: int|
                        0 <= k < stands.len() && (#[trigger] stands[k]).step == best;
                    assert(texts[k].0 == entries[k].name@);
                }
            }
            assert(sorted.contains(i as usize));
            let a = choose|a: int| 0 <= a < sorted.len() && sorted[a] == i as usize;
            if a >= found.len() {
                let end = found.len() as int;
                if a > end {
                    assert(stands[sorted[end] as int].spec_leads(stands[sorted[a] as int]));
                }
                assert(false);
            }
            assert(found[a].entry == i);
        }
    }
}

/// The step of an entry and its spread (ES-5, ES-6).
fn step_of(query: &[u32], name: &[u32], other: &[u32]) -> (r: (u8, usize))
    ensures
        r.0 == spec_step(query@, name@, other@),
        r.1 == spec_spread(query@, name@, other@),
{
    let whole = fit_of(query, name, other).step;
    if whole <= 8 {
        return (whole, 0);
    }
    if !scatters(query) {
        return (17, 0);
    }
    let count = query.len();
    let slips = count >= 4;
    let in_name = least(query, name);
    proof {
        lemma_least(query@, name@, name@.len() as int);
        if name@.len() > 0 {
            assert(spec_starts_word(name@, 0));
        }
    }
    if in_name > 0 {
        let first = taken(query, name, 0);
        if first > 0 && (first <= count || first - count <= 2) {
            return (9, 0);
        }
    }
    if slips && slip_whole(query, name) {
        return (10, 0);
    }
    if in_name > 0 && (in_name <= count || in_name - count <= count) {
        return (11, in_name);
    }
    if slips && slip_word(query, name) {
        return (12, 0);
    }
    let in_other = least(query, other);
    if in_other > 0 && (in_other <= count || in_other - count <= count) {
        return (13, in_other);
    }
    if slips && slip_word(query, other) {
        return (14, 0);
    }
    if in_name > 0 {
        (15, in_name)
    } else if in_other > 0 {
        (16, in_other)
    } else {
        (17, 0)
    }
}

/// Whether letters may be left out of `query` (ES-2).
fn scatters(query: &[u32]) -> (r: bool)
    ensures
        r == spec_scatters(query@),
{
    if query.len() < 3 {
        return false;
    }
    let mut k: usize = 1;
    while k < query.len()
        invariant
            1 <= k <= query@.len(),
            query@.len() >= 3,
            forall|j: int| 0 < j < k ==> #[trigger] query@[j] == query@[0],
        decreases query@.len() - k,
    {
        if query[k] != query[0] {
            assert(query@[k as int] != query@[0]);
            return true;
        }
        k += 1;
    }
    false
}

/// Whether a word of `text` starts at `p`.
fn starts_word(text: &[u32], p: usize) -> (r: bool)
    requires
        p < text@.len(),
    ensures
        r == spec_starts_word(text@, p as int),
{
    p == 0 || separates(text[p - 1])
}

/// How many code points the letters of `query` take from `p` on (ES-3).
fn taken(query: &[u32], text: &[u32], p: usize) -> (r: usize)
    requires
        query@.len() > 0,
        p < text@.len(),
    ensures
        r == spec_taken(query@, text@, p as int),
{
    if text[p] != query[0] {
        return 0;
    }
    let mut end = p;
    let mut count: usize = 1;
    while count < query.len()
        invariant
            1 <= count <= query@.len(),
            p <= end < text@.len(),
            text@[p as int] == query@[0],
            end == spec_end(query@, text@, p as int, count as int),
        decreases query@.len() - count,
    {
        let mut from = end + 1;
        while from < text.len() && text[from] != query[count]
            invariant
                count < query@.len(),
                end < from <= text@.len(),
                spec_next(text@, query@[count as int], end + 1) == spec_next(
                    text@,
                    query@[count as int],
                    from as int,
                ),
            ensures
                from < text@.len() ==> text@[from as int] == query@[count as int],
            decreases text@.len() - from,
        {
            from += 1;
        }
        assert(from == spec_end(query@, text@, p as int, count + 1));
        if from == text.len() {
            proof {
                lemma_past_the_end(query@, text@, p as int, count + 1, query@.len() as int);
            }
            return 0;
        }
        end = from;
        count += 1;
    }
    end - p + 1
}

/// Once a letter is not there, those behind it are not either.
proof fn lemma_past_the_end(query: Seq<u32>, text: Seq<u32>, p: int, count: int, upto: int)
    requires
        1 < count <= upto <= query.len(),
        spec_end(query, text, p, count) >= text.len(),
    ensures
        spec_end(query, text, p, upto) >= text.len(),
    decreases upto,
{
    if count < upto {
        lemma_past_the_end(query, text, p, count, upto - 1);
    }
}

/// The least from the start of a word (ES-3).
fn least(query: &[u32], text: &[u32]) -> (r: usize)
    requires
        query@.len() > 0,
    ensures
        r == spec_least(query@, text@, text@.len() as int),
{
    let mut best: usize = 0;
    let mut p: usize = 0;
    while p < text.len()
        invariant
            query@.len() > 0,
            p <= text@.len(),
            best == spec_least(query@, text@, p as int),
        decreases text@.len() - p,
    {
        if starts_word(text, p) {
            let here = taken(query, text, p);
            if here > 0 && (best == 0 || here < best) {
                best = here;
            }
        }
        p += 1;
    }
    best
}

/// Whether the piece of `text` from `p` on is `query` from `from` up to `to`,
/// each letter `back` places further to the front.
fn same(query: &[u32], text: &[u32], p: usize, from: usize, to: usize, back: usize) -> (r: bool)
    requires
        from <= to <= query@.len(),
        back <= from,
        p + to <= text@.len() + back,
    ensures
        r <==> forall|k: int| from <= k < to ==> #[trigger] query@[k] == text@[p + k - back],
{
    let mut k = from;
    while k < to
        invariant
            from <= k <= to <= query@.len(),
            back <= from,
            p + to <= text@.len() + back,
            text@.len() == text.len(),
            forall|j: int| from <= j < k ==> #[trigger] query@[j] == text@[p + j - back],
        decreases to - k,
    {
        if query[k] != text[p + (k - back)] {
            return false;
        }
        k += 1;
    }
    true
}

/// Whether a piece as long as `query` from `p` on is one slip from it (ES-4).
fn slip_as_long(query: &[u32], text: &[u32], p: usize) -> (r: bool)
    requires
        p <= text@.len(),
    ensures
        r == spec_slip_as_long(query@, text@, p as int),
{
    let count = query.len();
    if text.len() - p < count {
        return false;
    }
    let mut i: usize = 0;
    while i < count && same(query, text, p, 0, i, 0)
        invariant
            count == query@.len(),
            p + count <= text@.len() == text.len(),
            i <= count,
            forall|j: int|
                #![trigger spec_wrong(query@, text@, p as int, j)]
                #![trigger spec_switched(query@, text@, p as int, j)]
                0 <= j < i ==> !spec_wrong(query@, text@, p as int, j) && !spec_switched(
                    query@,
                    text@,
                    p as int,
                    j,
                ),
        ensures
            i == count || exists|k: int| 0 <= k < i && #[trigger] query@[k] != text@[p + k],
        decreases count - i,
    {
        if i > 0 && !separates(text[p + i]) && same(query, text, p, i + 1, count, 0) {
            assert(spec_wrong(query@, text@, p as int, i as int));
            return true;
        }
        if i + 1 < count && query[i] == text[p + i + 1] && query[i + 1] == text[p + i] && same(
            query,
            text,
            p,
            i + 2,
            count,
            0,
        ) {
            assert(spec_switched(query@, text@, p as int, i as int));
            return true;
        }
        assert(!spec_wrong(query@, text@, p as int, i as int));
        assert(!spec_switched(query@, text@, p as int, i as int));
        i += 1;
    }
    proof {
        assert forall|j: int| i <= j implies !spec_wrong(query@, text@, p as int, j)
            && !spec_switched(query@, text@, p as int, j) by {}
    }
    false
}

/// Whether a piece one shorter than `query` from `p` on is one slip from it
/// (ES-4).
fn slip_shorter(query: &[u32], text: &[u32], p: usize) -> (r: bool)
    requires
        p <= text@.len(),
        query@.len() > 0,
    ensures
        r == spec_slip_shorter(query@, text@, p as int),
{
    let count = query.len();
    if text.len() - p < count - 1 {
        return false;
    }
    let mut i: usize = 1;
    while i < count && same(query, text, p, 0, i, 0)
        invariant
            count == query@.len(),
            p + count - 1 <= text@.len() == text.len(),
            1 <= i <= count,
            forall|j: int| 0 <= j < i ==> !#[trigger] spec_extra(query@, text@, p as int, j),
        ensures
            i == count || exists|k: int| 0 <= k < i && #[trigger] query@[k] != text@[p + k],
        decreases count - i,
    {
        if same(query, text, p, i + 1, count, 1) {
            assert(spec_extra(query@, text@, p as int, i as int));
            return true;
        }
        i += 1;
    }
    proof {
        assert forall|j: int| i <= j implies !#[trigger] spec_extra(
            query@,
            text@,
            p as int,
            j,
        ) by {}
    }
    false
}

/// Whether all of `text` is one slip from `query` (ES-4).
fn slip_whole(query: &[u32], text: &[u32]) -> (r: bool)
    requires
        query@.len() > 0,
    ensures
        r == spec_slip_whole(query@, text@),
{
    if text.len() == query.len() {
        slip_as_long(query, text, 0)
    } else if text.len() == query.len() - 1 {
        slip_shorter(query, text, 0)
    } else {
        false
    }
}

/// Whether something in `text` that starts as a word does is one slip from
/// `query` (ES-4).
fn slip_word(query: &[u32], text: &[u32]) -> (r: bool)
    requires
        query@.len() > 0,
    ensures
        r == spec_slip_word(query@, text@),
{
    let mut p: usize = 0;
    while p < text.len()
        invariant
            query@.len() > 0,
            p <= text@.len(),
            forall|j: int|
                0 <= j < p ==> !(#[trigger] spec_starts_word(text@, j) && (spec_slip_as_long(
                    query@,
                    text@,
                    j,
                ) || spec_slip_shorter(query@, text@, j))),
        decreases text@.len() - p,
    {
        if starts_word(text, p) && (slip_as_long(query, text, p) || slip_shorter(query, text, p)) {
            return true;
        }
        p += 1;
    }
    false
}

/// The least is one of those it is the least of.
proof fn lemma_least(query: Seq<u32>, text: Seq<u32>, upto: int)
    requires
        0 <= upto <= text.len(),
    ensures
        spec_least(query, text, upto) >= 0,
        forall|p: int|
            0 <= p < upto && #[trigger] spec_starts_word(text, p) && spec_taken(query, text, p) > 0
                ==> 0 < spec_least(query, text, upto) <= spec_taken(query, text, p),
        spec_least(query, text, upto) > 0 ==> exists|p: int|
            0 <= p < upto && #[trigger] spec_starts_word(text, p) && spec_taken(query, text, p)
                == spec_least(query, text, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_least(query, text, upto - 1);
        let before = spec_least(query, text, upto - 1);
        if spec_least(query, text, upto) != before {
            assert(spec_starts_word(text, upto - 1));
        } else if before > 0 {
            let p = choose|p: int|
                0 <= p < upto - 1 && #[trigger] spec_starts_word(text, p) && spec_taken(
                    query,
                    text,
                    p,
                ) == before;
            assert(spec_starts_word(text, p));
        }
    }
}

/// What [`spec_next`] answers: the first place from `from` on, or none.
proof fn lemma_next(text: Seq<u32>, c: u32, from: int)
    requires
        0 <= from <= text.len(),
    ensures
        from <= spec_next(text, c, from) <= text.len(),
        spec_next(text, c, from) < text.len() ==> text[spec_next(text, c, from)] == c,
        forall|j: int| from <= j < spec_next(text, c, from) ==> #[trigger] text[j] != c,
    decreases text.len() - from,
{
    if from < text.len() && text[from] != c {
        lemma_next(text, c, from + 1);
    }
}

/// Where the first `count` letters end, in terms of any way to place them: no
/// way ends before, and each letter stands behind the one before it.
proof fn lemma_end(query: Seq<u32>, text: Seq<u32>, p: int, count: int)
    requires
        1 <= count <= query.len(),
        0 <= p < text.len(),
        spec_end(query, text, p, count) < text.len(),
    ensures
        p <= spec_end(query, text, p, count),
        count > 1 ==> {
            &&& spec_end(query, text, p, count - 1) < spec_end(query, text, p, count)
            &&& text[spec_end(query, text, p, count)] == query[count - 1]
        },
    decreases count,
{
    if count > 1 {
        if spec_end(query, text, p, count - 1) >= text.len() {
            assert(false);
        }
        lemma_end(query, text, p, count - 1);
        lemma_next(text, query[count - 1], spec_end(query, text, p, count - 1) + 1);
    }
}

/// No way to place the letters has one before where [`spec_end`] has it.
proof fn lemma_earliest(
    query: Seq<u32>,
    text: Seq<u32>,
    p: int,
    most: int,
    at: Seq<int>,
    count: int,
)
    requires
        1 <= count <= query.len(),
        0 <= p < text.len(),
        spec_placed(query, text, p, most, at),
    ensures
        spec_end(query, text, p, count) <= at[count - 1],
    decreases count,
{
    if count > 1 {
        lemma_earliest(query, text, p, most, at, count - 1);
        let before = spec_end(query, text, p, count - 1);
        assert(at[count - 2] < at[count - 1]);
        assert(0 <= at[count - 2] < text.len() && 0 <= at[count - 1] < text.len());
        lemma_end(query, text, p, count - 1);
        lemma_next(text, query[count - 1], before + 1);
        assert(text[at[count - 1]] == query[count - 1]);
    }
}

/// ES-3 in other words: the letters take at most `most` code points from `p` on
/// exactly when there are places for them in their order, the first at `p`,
/// that lie within as many.
pub proof fn lemma_es3_in_other_words(query: Seq<u32>, text: Seq<u32>, p: int, most: int)
    requires
        query.len() > 0,
        0 <= p < text.len(),
    ensures
        0 < spec_taken(query, text, p) <= most <==> spec_stand_within(query, text, p, most),
{
    let count = query.len() as int;
    if 0 < spec_taken(query, text, p) <= most {
        let at = Seq::new(query.len(), |k: int| spec_end(query, text, p, k + 1));
        assert forall|k: int| 0 <= k < count implies 0 <= #[trigger] at[k] < text.len()
            && text[at[k]] == query[k] by {
            lemma_all_ends(query, text, p, k + 1, count);
            lemma_end(query, text, p, k + 1);
        }
        assert forall|k: int, l: int| 0 <= k < l < count implies #[trigger] at[k]
            < #[trigger] at[l] by {
            lemma_all_ends(query, text, p, l + 1, count);
            lemma_ends_ascend(query, text, p, k + 1, l + 1);
        }
        assert(spec_placed(query, text, p, most, at));
    }
    if spec_stand_within(query, text, p, most) {
        let at = choose|at: Seq<int>| spec_placed(query, text, p, most, at);
        lemma_earliest(query, text, p, most, at, count);
        assert(text[at[0]] == query[0]);
        assert(at[count - 1] < text.len());
        lemma_end(query, text, p, count);
    }
}

/// Where the last letter has a place, so has each before it.
proof fn lemma_all_ends(query: Seq<u32>, text: Seq<u32>, p: int, count: int, upto: int)
    requires
        1 <= count <= upto <= query.len(),
        0 <= p < text.len(),
        spec_end(query, text, p, upto) < text.len(),
    ensures
        spec_end(query, text, p, count) < text.len(),
{
    if count > 1 && spec_end(query, text, p, count) >= text.len() {
        lemma_past_the_end(query, text, p, count, upto);
    }
}

/// Later letters stand further behind.
proof fn lemma_ends_ascend(query: Seq<u32>, text: Seq<u32>, p: int, count: int, upto: int)
    requires
        1 <= count < upto <= query.len(),
        0 <= p < text.len(),
        spec_end(query, text, p, upto) < text.len(),
    ensures
        spec_end(query, text, p, count) < spec_end(query, text, p, upto),
    decreases upto,
{
    lemma_end(query, text, p, upto);
    if count < upto - 1 {
        lemma_ends_ascend(query, text, p, count, upto - 1);
    }
}

/// ES-1 and ES-7 in other words: an entry is near exactly when one of its texts
/// has the query in one piece, or its name has all the letters in their order
/// from its first on, with at most two others between them, and letters may be
/// left out. A piece has a better step than all else.
pub proof fn lemma_es7_in_other_words(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        spec_step(query, name, other) <= 8 <==> spec_has_piece(query, name) || spec_has_piece(
            query,
            other,
        ),
        spec_near(query, name, other) <==> {
            ||| spec_has_piece(query, name)
            ||| spec_has_piece(query, other)
            ||| spec_scatters(query) && name.len() > 0 && spec_stand_within(
                query,
                name,
                0,
                query.len() as int + 2,
            )
        },
{
    lemma_steps_in_other_words(query, name, other, 8);
    if name.len() > 0 {
        lemma_es3_in_other_words(query, name, 0, query.len() as int + 2);
    }
    assert(spec_has_word(query, name) ==> spec_has_piece(query, name));
    assert(spec_has_word(query, other) ==> spec_has_piece(query, other));
    assert(name == query ==> spec_piece_at(query, name, 0));
    assert(other == query ==> spec_piece_at(query, other, 0));
}

/// ES-6. The query and the texts leave one answer.
pub proof fn lemma_es6_the_answer_is_the_only_one(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    one: Seq<Match>,
    other: Seq<Match>,
)
    requires
        texts.len() <= usize::MAX,
        spec_found(query, texts, one),
        spec_found(query, texts, other),
    ensures
        one == other,
{
    let first = one.map_values(|m: Match| m.entry);
    let second = other.map_values(|m: Match| m.entry);
    lemma_same_place(query, texts, one, other, one.len() as int);
    lemma_same_place(query, texts, other, one, other.len() as int);
    assert(one =~= other);
}

/// The first `upto` of one answer are those of the other.
proof fn lemma_same_place(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    one: Seq<Match>,
    other: Seq<Match>,
    upto: int,
)
    requires
        0 <= upto <= one.len(),
        spec_found(query, texts, one),
        spec_found(query, texts, other),
    ensures
        upto <= other.len(),
        forall|a: int| 0 <= a < upto ==> #[trigger] one[a] == other[a],
    decreases upto,
{
    if upto > 0 {
        let last = upto - 1;
        lemma_same_place(query, texts, one, other, last);
        assert(one[last].entry == one[last].entry as int);
        assert(spec_listed(query, texts, one[last].entry as int));
        let b = choose|b: int|
            0 <= b < other.len() && (#[trigger] other[b]).entry == one[last].entry;
        if b < last {
            assert(one[b] == other[b]);
            assert(spec_before(query, texts, one[b].entry as int, one[last].entry as int));
            assert(false);
        }
        if b > last {
            // What stands here in the other list stands further on in this one.
            assert(spec_listed(query, texts, other[last].entry as int));
            let a = choose|a: int|
                0 <= a < one.len() && (#[trigger] one[a]).entry == other[last].entry;
            if a < last {
                assert(one[a] == other[a]);
                assert(spec_before(query, texts, other[a].entry as int, other[last].entry as int));
                assert(false);
            }
            assert(spec_before(query, texts, other[last].entry as int, other[b].entry as int));
            if a > last {
                assert(spec_before(query, texts, one[last].entry as int, one[a].entry as int));
            }
            assert(false);
        }
        assert(one[last] == other[last]);
    }
}

/// [`spec_least`] with numbers for characters, to compute with.
spec fn least_by(query: Seq<u32>, text: Seq<u32>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = least_by(query, text, upto - 1);
        let here = if upto == 1 || separates_by(text[upto - 2]) {
            spec_taken(query, text, upto - 1)
        } else {
            0
        };
        if here > 0 && (before == 0 || here < before) {
            here
        } else {
            before
        }
    }
}

/// They are the same.
proof fn lemma_least_by(query: Seq<u32>, text: Seq<u32>, upto: int)
    requires
        upto <= text.len(),
    ensures
        least_by(query, text, upto) == spec_least(query, text, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_least_by(query, text, upto - 1);
    }
}

/// ES-3 in values: how many code points the letters take from the start of a
/// word. `tda` takes four in "tada" and none in "birthday", where no word
/// starts so; `eye` takes three in "my eyes" though the first word has it
/// not; and `abc` takes three in "axxbc abc", the fewer of two.
pub proof fn lemma_es3_in_values()
    ensures
        spec_least(seq![116u32, 100, 97], seq![116u32, 97, 100, 97], 4) == 4,
        spec_least(seq![116u32, 100, 97], seq![98u32, 105, 114, 116, 104, 100, 97, 121], 8) == 0,
        spec_least(seq![101u32, 121, 101], seq![109u32, 121, 32, 101, 121, 101, 115], 7) == 3,
        spec_least(seq![97u32, 98, 99], seq![97u32, 120, 120, 98, 99, 32, 97, 98, 99], 9) == 3,
{
    lemma_least_by(seq![116u32, 100, 97], seq![116u32, 97, 100, 97], 4);
    assert(least_by(seq![116u32, 100, 97], seq![116u32, 97, 100, 97], 4) == 4) by (compute_only);
    lemma_least_by(seq![116u32, 100, 97], seq![98u32, 105, 114, 116, 104, 100, 97, 121], 8);
    assert(least_by(seq![116u32, 100, 97], seq![98u32, 105, 114, 116, 104, 100, 97, 121], 8) == 0)
        by (compute_only);
    lemma_least_by(seq![101u32, 121, 101], seq![109u32, 121, 32, 101, 121, 101, 115], 7);
    assert(least_by(seq![101u32, 121, 101], seq![109u32, 121, 32, 101, 121, 101, 115], 7) == 3)
        by (compute_only);
    lemma_least_by(seq![97u32, 98, 99], seq![97u32, 120, 120, 98, 99, 32, 97, 98, 99], 9);
    assert(least_by(seq![97u32, 98, 99], seq![97u32, 120, 120, 98, 99, 32, 97, 98, 99], 9) == 3)
        by (compute_only);
}

/// ES-4 in values: `abcd` is one slip from "abxd", "abdc", "bacd" and "abd",
/// and from none of "xbcd", whose first letter is another, "ab d", which has a
/// space there, "axcx", which takes two, and "abcde" as a whole.
pub proof fn lemma_es4_in_values()
    ensures
        ({
            let typed = seq![97u32, 98, 99, 100];
            &&& spec_slip_whole(typed, seq![97u32, 98, 120, 100])
            &&& spec_slip_whole(typed, seq![97u32, 98, 100, 99])
            &&& spec_slip_whole(typed, seq![98u32, 97, 99, 100])
            &&& spec_slip_whole(typed, seq![97u32, 98, 100])
            &&& !spec_slip_whole(typed, seq![120u32, 98, 99, 100])
            &&& !spec_slip_whole(typed, seq![97u32, 98, 32, 100])
            &&& !spec_slip_whole(typed, seq![97u32, 120, 99, 120])
            &&& !spec_slip_whole(typed, seq![97u32, 98, 99, 100, 101])
        }),
{
    let typed = seq![97u32, 98, 99, 100];
    assert(spec_wrong(typed, seq![97u32, 98, 120, 100], 0, 2));
    assert(spec_switched(typed, seq![97u32, 98, 100, 99], 0, 2));
    assert(spec_switched(typed, seq![98u32, 97, 99, 100], 0, 0));
    assert(spec_extra(typed, seq![97u32, 98, 100], 0, 2));
    assert(typed[0] == 97 && typed[1] == 98 && typed[2] == 99 && typed[3] == 100);
}

/// ES-2 and ES-5 in values: `abcd` over an entry for each step from 9 on, and
/// two that it does not find; and what is typed too short, or of one letter.
pub proof fn lemma_es5_in_values()
    ensures
        ({
            let typed = seq![97u32, 98, 99, 100];
            let none = Seq::<u32>::empty();
            let within = seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100];
            let far = seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100];
            let slipped = seq![97u32, 98, 100, 99, 122];
            &&& spec_loose_step(typed, seq![97u32, 120, 98, 99, 120, 100], none) == 9
            &&& spec_loose_step(typed, seq![97u32, 98, 100, 99], none) == 10
            &&& spec_loose_step(typed, within, none) == 11
            &&& spec_loose_step(typed, slipped, none) == 12
            &&& spec_loose_step(typed, none, within) == 13
            &&& spec_loose_step(typed, none, slipped) == 14
            &&& spec_loose_step(typed, far, none) == 15
            &&& spec_loose_step(typed, none, far) == 16
            &&& spec_loose_step(typed, seq![122u32, 97, 120, 98, 99, 100], none) == 17
            &&& spec_loose_step(typed, seq![120u32, 98, 99, 100], none) == 17
        }),
        // Two letters, one letter three times, and a slip in three letters.
        spec_loose_step(seq![97u32, 98], seq![97u32, 120, 98], Seq::empty()) == 17,
        spec_loose_step(seq![112u32, 112, 112], seq![112u32, 101, 112, 112], Seq::empty()) == 17,
        spec_loose_step(seq![97u32, 98, 99], seq![97u32, 99, 98], Seq::empty()) == 17,
{
    let typed = seq![97u32, 98, 99, 100];
    let within = seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100];
    let far = seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100];
    let slipped = seq![97u32, 98, 100, 99, 122];
    let inside = seq![122u32, 97, 120, 98, 99, 100];
    let other = seq![120u32, 98, 99, 100];
    assert(typed[0] == 97 && typed[1] == 98 && typed[2] == 99 && typed[3] == 100);
    let near = seq![97u32, 120, 98, 99, 120, 100];
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![97u32, 120, 98, 99, 120, 100], 0) == 6)
        by (compute_only);
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![97u32, 98, 100, 99], 0) == 0)
        by (compute_only);
    assert(spec_switched(typed, seq![97u32, 98, 100, 99], 0, 2));
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100], 0)
        == 0) by (compute_only);
    lemma_least_by(seq![97u32, 98, 99, 100], seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100], 9);
    assert(least_by(seq![97u32, 98, 99, 100], seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100], 9)
        == 7) by (compute_only);
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![97u32, 98, 100, 99, 122], 0) == 0)
        by (compute_only);
    lemma_least_by(seq![97u32, 98, 99, 100], seq![97u32, 98, 100, 99, 122], 5);
    assert(least_by(seq![97u32, 98, 99, 100], seq![97u32, 98, 100, 99, 122], 5) == 0)
        by (compute_only);
    assert(spec_switched(typed, slipped, 0, 2));
    assert(spec_starts_word(slipped, 0));
    assert(spec_taken(
        seq![97u32, 98, 99, 100],
        seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100],
        0,
    ) == 9) by (compute_only);
    lemma_least_by(seq![97u32, 98, 99, 100], seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100], 9);
    assert(least_by(seq![97u32, 98, 99, 100], seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100], 9)
        == 9) by (compute_only);
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![122u32, 97, 120, 98, 99, 100], 0) == 0)
        by (compute_only);
    lemma_least_by(seq![97u32, 98, 99, 100], seq![122u32, 97, 120, 98, 99, 100], 6);
    assert(least_by(seq![97u32, 98, 99, 100], seq![122u32, 97, 120, 98, 99, 100], 6) == 0)
        by (compute_only);
    assert(spec_taken(seq![97u32, 98, 99, 100], seq![120u32, 98, 99, 100], 0) == 0)
        by (compute_only);
    lemma_least_by(seq![97u32, 98, 99, 100], seq![120u32, 98, 99, 100], 4);
    assert(least_by(seq![97u32, 98, 99, 100], seq![120u32, 98, 99, 100], 4) == 0) by (compute_only);
    assert(spec_taken(seq![97u32, 98, 99], seq![97u32, 99, 98], 0) == 0) by (compute_only);
    lemma_least_by(seq![97u32, 98, 99], seq![97u32, 99, 98], 3);
    assert(least_by(seq![97u32, 98, 99], seq![97u32, 99, 98], 3) == 0) by (compute_only);
    let ppp = seq![112u32, 112, 112];
    assert(!spec_scatters(ppp)) by {
        assert(ppp[0] == 112 && ppp[1] == 112 && ppp[2] == 112);
    }
}

} // verus!
