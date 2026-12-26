// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How one text, or a name and what else finds an entry, fits what is typed:
//! KT-23, KT-24 and KT-27 of component 15 of
//! [verification.md](../../../../docs/verification.md), as the lists of
//! [`rank`](super::rank), [`rank_named`](super::rank_named), the quick
//! switcher (component 104) and the palette (component 122) ask it.
//!
//! The `_by` functions say the rule the way the code works it out, step by
//! step from the front of the text. [`lemma_step_by`] proves them equal to
//! `spec_step` and `spec_spread`, and the lemmas in values compute with them.
#[cfg(verus_only)]
use super::{
    Way, is_least_span, is_matching, is_partial_matching, is_subsequence, spec_cut_is,
    spec_fits_better, spec_has_piece, spec_has_word, spec_name_step, spec_other_step,
    spec_piece_at, spec_reach_of, spec_reaches, spec_separates, spec_span, spec_spread, spec_step,
    spec_way, spec_within,
};
use vstd::prelude::*;

verus! {

/// Whether the first `count` code points of `query` stand in `text` from `at`
/// on.
pub(crate) open spec fn piece_by(query: Seq<u32>, text: Seq<u32>, at: int, count: int) -> bool
    decreases count,
{
    count <= 0 || (piece_by(query, text, at, count - 1) && text[at + count - 1] == query[count - 1])
}

/// Whether a later word starts after the code point `c`, by numbers, since a
/// character is nothing that can be computed with.
pub(crate) open spec fn separates_by(c: u32) -> bool {
    ||| c <= 0x2F
    ||| 0x3A <= c <= 0x40
    ||| 0x5B <= c <= 0x60
    ||| 0x7B <= c <= 0x7F
    ||| 0x2010 <= c <= 0x206F
    ||| 0x3000 <= c <= 0x303F
}

/// The best way `query` stands in one piece at a place from 1 up to `to`, that
/// left out: 2 at the start of a later word, 1 elsewhere, 0 nowhere.
pub(crate) open spec fn inside_by(query: Seq<u32>, text: Seq<u32>, to: int) -> int
    decreases to,
{
    if to <= 1 {
        0
    } else {
        let before = inside_by(query, text, to - 1);
        if before == 2 || !piece_by(query, text, to - 1, query.len() as int) {
            before
        } else if separates_by(text[to - 2]) {
            2
        } else {
            1
        }
    }
}

/// Where the latest matching of the first `count` code points of `query` in the
/// first `upto` of `text` starts, counted from 1, and 0 where there is none.
pub(crate) open spec fn latest_by(query: Seq<u32>, text: Seq<u32>, count: int, upto: int) -> int
    decreases upto,
{
    if upto <= 0 || count <= 0 {
        0
    } else if text[upto - 1] != query[count - 1] {
        latest_by(query, text, count, upto - 1)
    } else if count == 1 {
        upto
    } else {
        latest_by(query, text, count - 1, upto - 1)
    }
}

/// The least span of `query` in the first `upto` code points of `text`, and 0
/// where there is none.
pub(crate) open spec fn least_by(query: Seq<u32>, text: Seq<u32>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = least_by(query, text, upto - 1);
        let start = if text[upto - 1] != query.last() {
            0
        } else if query.len() == 1 {
            upto
        } else {
            latest_by(query, text, query.len() - 1, upto - 1)
        };
        if start > 0 && (before == 0 || upto - start + 1 < before) {
            upto - start + 1
        } else {
            before
        }
    }
}

/// How `text` fits `query`: the way by its number, the best 0, and the span
/// where the letters are scattered, otherwise 0.
pub(crate) open spec fn fit_by(query: Seq<u32>, text: Seq<u32>) -> (int, int) {
    let count = query.len() as int;
    if count == 0 {
        (0, 0)
    } else if text.len() < count {
        (6, 0)
    } else if piece_by(query, text, 0, count) {
        if text.len() == count {
            (0, 0)
        } else {
            (1, 0)
        }
    } else {
        let inside = inside_by(query, text, text.len() - count + 1);
        if inside == 2 {
            (2, 0)
        } else if inside == 1 {
            (3, 0)
        } else {
            let span = least_by(query, text, text.len() as int);
            if span == 0 {
                (6, 0)
            } else if span <= 2 * count {
                (4, span)
            } else {
                (5, span)
            }
        }
    }
}

/// The step of a name that fits in the way of this number (KT-27).
pub(crate) open spec fn name_step_by(way: int) -> int {
    if way == 0 {
        1
    } else if way == 1 {
        2
    } else if way == 2 {
        4
    } else if way == 3 {
        6
    } else if way == 4 {
        9
    } else if way == 5 {
        11
    } else {
        13
    }
}

/// The step of another text that fits in the way of this number (KT-27).
pub(crate) open spec fn other_step_by(way: int) -> int {
    if way == 0 {
        3
    } else if way == 1 {
        5
    } else if way == 2 {
        7
    } else if way == 3 {
        8
    } else if way == 4 {
        10
    } else if way == 5 {
        12
    } else {
        13
    }
}

/// The step and the spread of an entry (KT-27, KT-26).
pub(crate) open spec fn step_by(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> (int, int) {
    let by_name = fit_by(query, name);
    let by_other = fit_by(query, other);
    if name_step_by(by_name.0) <= other_step_by(by_other.0) {
        (name_step_by(by_name.0), by_name.1)
    } else {
        (other_step_by(by_other.0), by_other.1)
    }
}

/// How well an entry fits what is typed.
#[derive(Clone, Copy)]
pub(crate) struct Fit {
    /// Its step, from 1, the best, to 12, and 13 where it does not fit (KT-27).
    pub(crate) step: u8,
    /// How far its letters stand apart, where they are scattered (KT-26).
    pub(crate) spread: usize,
}

/// How an entry with a name and another text that finds it fits `query`.
pub(crate) fn fit_of(query: &[u32], name: &[u32], other: &[u32]) -> (fit: Fit)
    ensures
        fit.step == spec_step(query@, name@, other@),
        fit.spread == spec_spread(query@, name@, other@),
{
    proof {
        lemma_step_by(query@, name@, other@);
    }
    let (way, span) = text_fit(query, name);
    let by_name = Fit {
        step: match way {
            0 => 1,
            1 => 2,
            2 => 4,
            3 => 6,
            4 => 9,
            5 => 11,
            _ => 13,
        },
        spread: span,
    };
    // The other text is read only where it can do better.
    if by_name.step <= 3 {
        return by_name;
    }
    let (way, span) = text_fit(query, other);
    let by_other = Fit {
        step: match way {
            0 => 3,
            1 => 5,
            2 => 7,
            3 => 8,
            4 => 10,
            5 => 12,
            _ => 13,
        },
        spread: span,
    };
    if by_name.step <= by_other.step {
        by_name
    } else {
        by_other
    }
}

/// How `text` fits `query`: the number of the way, and the span where the
/// letters are scattered.
fn text_fit(query: &[u32], text: &[u32]) -> (r: (u8, usize))
    ensures
        r.0 == fit_by(query@, text@).0,
        r.1 == fit_by(query@, text@).1,
{
    let count = query.len();
    if count == 0 {
        return (0, 0);
    }
    if text.len() < count {
        return (6, 0);
    }
    if stands_at(query, text, 0) {
        if text.len() == count {
            return (0, 0);
        }
        return (1, 0);
    }
    let inside = way_inside(query, text);
    if inside == 2 {
        return (2, 0);
    }
    if inside == 1 {
        return (3, 0);
    }
    let span = least_span(query, text);
    if span == 0 {
        (6, 0)
    } else if span <= count || span - count <= count {
        (4, span)
    } else {
        (5, span)
    }
}

/// Whether `query` stands in `text` from `at` on.
fn stands_at(query: &[u32], text: &[u32], at: usize) -> (r: bool)
    requires
        at + query@.len() <= text@.len(),
    ensures
        r == piece_by(query@, text@, at as int, query@.len() as int),
{
    let mut k: usize = 0;
    while k < query.len()
        invariant
            k <= query@.len(),
            at + query@.len() <= text.len() == text@.len(),
            piece_by(query@, text@, at as int, k as int),
        decreases query@.len() - k,
    {
        if text[at + k] != query[k] {
            proof {
                lemma_piece(query@, text@, at as int, query@.len() as int);
            }
            return false;
        }
        k += 1;
    }
    true
}

/// Whether a later word starts after the code point `c` (KT-23).
pub(crate) fn separates(c: u32) -> (r: bool)
    ensures
        r == spec_separates(c),
{
    matches!(
        c,
        0..=0x2F
            | 0x3A..=0x40
            | 0x5B..=0x60
            | 0x7B..=0x7F
            | 0x2010..=0x206F
            | 0x3000..=0x303F
    )
}

/// The best way `query` stands in `text` in one piece behind its start.
fn way_inside(query: &[u32], text: &[u32]) -> (r: u8)
    requires
        0 < query@.len() <= text@.len(),
    ensures
        r == inside_by(query@, text@, text@.len() - query@.len() + 1),
{
    let places = text.len() - query.len() + 1;
    let mut best: u8 = 0;
    let mut at: usize = 1;
    while at < places
        invariant
            0 < query@.len() <= text@.len(),
            1 <= at <= places == text@.len() - query@.len() + 1,
            best <= 2,
            best == inside_by(query@, text@, at as int),
        decreases places - at,
    {
        if best < 2 && stands_at(query, text, at) {
            best =
            if separates(text[at - 1]) {
                2
            } else {
                1
            };
        }
        at += 1;
    }
    best
}

/// The least span of `query` in `text`, and 0 where there is none (KT-24): one
/// pass over the text with one row, the latest start for each beginning of the
/// query that has been found so far. A letter that is no part of the query
/// costs one comparison for each.
fn least_span(query: &[u32], text: &[u32]) -> (least: usize)
    requires
        query@.len() > 0,
    ensures
        least == least_by(query@, text@, text@.len() as int),
{
    let last = query.len() - 1;
    // `starts[k]` is where the latest matching of the first `k + 1` code points
    // starts, counted from 1. A beginning not found yet has no cell.
    let mut starts: Vec<usize> = Vec::new();
    let mut least: usize = 0;
    let mut upto: usize = 0;
    while upto < text.len()
        invariant
            last == query@.len() - 1,
            upto <= text.len() == text@.len(),
            starts@.len() <= last,
            forall|k: int|
                0 <= k < starts@.len() ==> #[trigger] starts@[k] == latest_by(
                    query@,
                    text@,
                    k + 1,
                    upto as int,
                ) && starts@[k] <= upto,
            forall|k: int|
                starts@.len() <= k < last ==> #[trigger] latest_by(
                    query@,
                    text@,
                    k + 1,
                    upto as int,
                ) == 0,
            least == least_by(query@, text@, upto as int),
        decreases text@.len() - upto,
    {
        let ghost old_starts = starts@;
        let c = text[upto];
        if c == query[last] {
            let start = if last == 0 {
                upto + 1
            } else if starts.len() == last {
                starts[last - 1]
            } else {
                0
            };
            proof {
                if last > 0 {
                    assert(start == latest_by(query@, text@, (last - 1) + 1, upto as int));
                }
            }
            if start > 0 {
                let span = upto + 1 - start + 1;
                if least == 0 || span < least {
                    least = span;
                }
            }
        }
        let found = starts.len();
        if found < last && c == query[found] {
            let start = if found == 0 {
                upto + 1
            } else {
                starts[found - 1]
            };
            starts.push(start);
        }
        let ghost filled = starts@.len();
        proof {
            assert forall|k: int| filled <= k < last implies #[trigger] latest_by(
                query@,
                text@,
                k + 1,
                upto + 1,
            ) == 0 by {
                assert(latest_by(query@, text@, k + 1, upto as int) == 0);
                if k > found {
                    assert(latest_by(query@, text@, (k - 1) + 1, upto as int) == 0);
                }
            }
        }
        let mut k = found;
        while k > 0
            invariant
                k <= found == old_starts.len() <= last == query@.len() - 1,
                upto < text@.len() <= usize::MAX,
                c == text@[upto as int],
                found <= starts@.len() == filled,
                forall|j: int|
                    0 <= j < found ==> #[trigger] old_starts[j] == latest_by(
                        query@,
                        text@,
                        j + 1,
                        upto as int,
                    ) && old_starts[j] <= upto,
                forall|j: int| 0 <= j < k ==> #[trigger] starts@[j] == old_starts[j],
                forall|j: int|
                    k <= j < starts@.len() ==> #[trigger] starts@[j] == latest_by(
                        query@,
                        text@,
                        j + 1,
                        upto + 1,
                    ) && starts@[j] <= upto + 1,
            decreases k,
        {
            k -= 1;
            if c == query[k] {
                let start = if k == 0 {
                    upto + 1
                } else {
                    starts[k - 1]
                };
                starts.set(k, start);
            }
        }
        upto += 1;
    }
    least
}

/// What [`piece_by`] says, place by place.
proof fn lemma_piece(query: Seq<u32>, text: Seq<u32>, at: int, count: int)
    ensures
        piece_by(query, text, at, count) <==> forall|k: int|
            0 <= k < count ==> #[trigger] query[k] == text[at + k],
    decreases count,
{
    if count > 0 {
        lemma_piece(query, text, at, count - 1);
        if piece_by(query, text, at, count) {
            assert forall|k: int| 0 <= k < count implies #[trigger] query[k] == text[at + k] by {
                if k == count - 1 {
                    assert(text[at + count - 1] == query[count - 1]);
                }
            }
        }
        if forall|k: int| 0 <= k < count ==> #[trigger] query[k] == text[at + k] {
            assert(query[count - 1] == text[at + (count - 1)]);
        }
    }
}

/// A piece said place by place is a piece of the text (KT-23).
proof fn lemma_piece_is_cut(query: Seq<u32>, text: Seq<u32>, at: int)
    ensures
        spec_piece_at(query, text, at) <==> spec_cut_is(query, text, at),
        spec_cut_is(query, text, at) <==> 0 <= at <= text.len() - query.len() && piece_by(
            query,
            text,
            at,
            query.len() as int,
        ),
{
    lemma_piece(query, text, at, query.len() as int);
    if 0 <= at <= text.len() - query.len() {
        let piece = text.subrange(at, at + query.len());
        if piece == query {
            assert forall|k: int| 0 <= k < query.len() implies #[trigger] query[k] == text[at
                + k] by {
                assert(piece[k] == text[at + k]);
            }
        }
        if spec_piece_at(query, text, at) {
            assert(piece =~= query);
        }
    }
}

/// What [`inside_by`] says of the places before `to`.
proof fn lemma_inside(query: Seq<u32>, text: Seq<u32>, to: int)
    requires
        to <= text.len() - query.len() + 1,
    ensures
        0 <= inside_by(query, text, to) <= 2,
        inside_by(query, text, to) == 2 <==> exists|at: int|
            0 < at < to && spec_separates(text[at - 1]) && #[trigger] spec_cut_is(query, text, at),
        inside_by(query, text, to) >= 1 <==> exists|at: int|
            0 < at < to && #[trigger] spec_cut_is(query, text, at),
    decreases to,
{
    if to > 1 {
        lemma_inside(query, text, to - 1);
        lemma_piece_is_cut(query, text, to - 1);
    }
}

/// What [`latest_by`] says: a matching starts there, and none that ends as
/// early starts later.
proof fn lemma_latest(query: Seq<u32>, text: Seq<u32>, count: int, upto: int)
    requires
        1 <= count <= query.len(),
        0 <= upto <= text.len(),
    ensures
        0 <= latest_by(query, text, count, upto) <= upto,
        latest_by(query, text, count, upto) > 0 ==> exists|at: Seq<int>|
            #![trigger is_partial_matching(query, text, at)]
            is_partial_matching(query, text, at) && at.len() == count && at.last() < upto
                && at.first() == latest_by(query, text, count, upto) - 1,
        forall|at: Seq<int>| #[trigger]
            is_partial_matching(query, text, at) && at.len() == count && at.last() < upto
                ==> at.first() < latest_by(query, text, count, upto),
    decreases upto,
{
    let latest = latest_by(query, text, count, upto);
    if upto == 0 {
    } else if text[upto - 1] != query[count - 1] {
        lemma_latest(query, text, count, upto - 1);
        assert forall|at: Seq<int>| #[trigger]
            is_partial_matching(query, text, at) && at.len() == count && at.last()
                < upto implies at.first() < latest by {
            assert(text[at[count - 1]] == query[count - 1]);
        }
    } else if count == 1 {
        let at = seq![upto - 1];
        assert(is_partial_matching(query, text, at));
    } else {
        lemma_latest(query, text, count - 1, upto - 1);
        if latest > 0 {
            let before = choose|at: Seq<int>|
                #![trigger is_partial_matching(query, text, at)]
                is_partial_matching(query, text, at) && at.len() == count - 1 && at.last() < upto
                    - 1 && at.first() == latest - 1;
            let at = before.push(upto - 1);
            assert forall|k: int, l: int|
                #![trigger at[k], at[l]]
                0 <= k < l < at.len() implies at[k] < at[l] by {
                if l == count - 1 && k < count - 2 {
                    assert(before[k] < before[count - 2]);
                }
            }
            assert(is_partial_matching(query, text, at));
        }
        assert forall|at: Seq<int>| #[trigger]
            is_partial_matching(query, text, at) && at.len() == count && at.last()
                < upto implies at.first() < latest by {
            let before = at.drop_last();
            assert(at[count - 2] < at[count - 1]);
            assert(is_partial_matching(query, text, before));
        }
    }
}

/// What [`least_by`] says: a matching has that span, and none that ends as
/// early has a smaller one.
proof fn lemma_least(query: Seq<u32>, text: Seq<u32>, upto: int)
    requires
        query.len() > 0,
        0 <= upto <= text.len(),
    ensures
        0 <= least_by(query, text, upto) <= upto,
        least_by(query, text, upto) > 0 ==> exists|at: Seq<int>| #[trigger]
            is_matching(query, text, at) && at.last() < upto && spec_reach_of(at) == least_by(
                query,
                text,
                upto,
            ),
        forall|at: Seq<int>| #[trigger]
            is_matching(query, text, at) && at.last() < upto ==> 0 < least_by(query, text, upto)
                <= spec_reach_of(at),
    decreases upto,
{
    if upto > 0 {
        let count = query.len() as int;
        let least = least_by(query, text, upto);
        lemma_least(query, text, upto - 1);
        if text[upto - 1] == query.last() {
            // A matching that ends here starts where the latest one does that
            // may end here.
            lemma_latest(query, text, count, upto);
            let start = latest_by(query, text, count, upto);
            if start > 0 {
                let at = choose|at: Seq<int>|
                    #![trigger is_partial_matching(query, text, at)]
                    is_partial_matching(query, text, at) && at.len() == count && at.last() < upto
                        && at.first() == start - 1;
                assert(is_matching(query, text, at));
            }
        }
        assert forall|at: Seq<int>| #[trigger]
            is_matching(query, text, at) && at.last() < upto implies 0 < least <= spec_reach_of(
            at,
        ) by {
            assert(text[at[count - 1]] == query[count - 1]);
        }
    }
}

/// KT-24. The least span that is worked out is the least span there is.
proof fn lemma_span(query: Seq<u32>, text: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        spec_span(query, text) == least_by(query, text, text.len() as int),
        is_subsequence(query, text) <==> spec_span(query, text) > 0,
        is_subsequence(query, text) ==> is_least_span(query, text, spec_span(query, text)),
{
    let least = least_by(query, text, text.len() as int);
    lemma_least(query, text, text.len() as int);
    if is_subsequence(query, text) {
        let at = choose|at: Seq<int>| is_matching(query, text, at);
        assert(at[query.len() - 1] < text.len());
        assert forall|at: Seq<int>| #[trigger] is_matching(query, text, at) implies least
            <= spec_reach_of(at) by {
            assert(at[query.len() - 1] < text.len());
        }
        assert(is_least_span(query, text, least));
    }
}

/// The number of a way, the best 0.
spec fn way_number(way: Way) -> int {
    match way {
        Way::Exact => 0,
        Way::Start => 1,
        Way::Word => 2,
        Way::Inside => 3,
        Way::Close => 4,
        Way::Loose => 5,
        Way::Not => 6,
    }
}

/// How a text fits is what the code works out (KT-23 and KT-24).
proof fn lemma_fit_by(query: Seq<u32>, text: Seq<u32>)
    ensures
        fit_by(query, text).0 == way_number(spec_way(query, text)),
        fit_by(query, text).1 == match spec_way(query, text) {
            Way::Close | Way::Loose => spec_span(query, text),
            _ => 0,
        },
{
    let count = query.len() as int;
    if count > 0 {
        lemma_span(query, text);
        lemma_piece_is_cut(query, text, 0);
        if text.len() < count {
            lemma_least_is_as_long(query, text);
        } else {
            if text.len() == count {
                assert(text.subrange(0, count) =~= text);
            }
            lemma_inside(query, text, text.len() - count + 1);
            let inside = inside_by(query, text, text.len() - count + 1);
            if exists|at: int| #[trigger] spec_cut_is(query, text, at) {
                let at = choose|at: int| #[trigger] spec_cut_is(query, text, at);
                assert(at == 0 || inside >= 1);
            }
        }
    }
}

/// A matching takes no fewer code points than it places.
proof fn lemma_reach(query: Seq<u32>, text: Seq<u32>, at: Seq<int>, k: int)
    requires
        is_partial_matching(query, text, at),
        0 <= k < at.len(),
    ensures
        at[k] - at[0] >= k,
    decreases k,
{
    if k > 0 {
        lemma_reach(query, text, at, k - 1);
        assert(at[k - 1] < at[k]);
    }
}

/// KT-24. No span is shorter than what is typed.
proof fn lemma_least_is_as_long(query: Seq<u32>, text: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        is_subsequence(query, text) ==> query.len() <= spec_span(query, text) <= text.len(),
{
    lemma_span(query, text);
    lemma_least(query, text, text.len() as int);
    if is_subsequence(query, text) {
        let span = spec_span(query, text);
        let at = choose|at: Seq<int>| #[trigger]
            is_matching(query, text, at) && spec_reach_of(at) == span;
        lemma_reach(query, text, at, query.len() - 1);
    }
}

/// The step and the spread are what the code works out.
pub(crate) proof fn lemma_step_by(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>)
    ensures
        step_by(query, name, other) == (
            spec_step(query, name, other),
            spec_spread(query, name, other),
        ),
{
    lemma_fit_by(query, name);
    lemma_fit_by(query, other);
}

/// KT-24. A piece has the letters exactly when the least span is no longer.
pub(crate) proof fn lemma_within_is_span(query: Seq<u32>, text: Seq<u32>, most: nat)
    ensures
        spec_within(query, text, most) <==> query.len() == 0 || is_subsequence(query, text)
            && spec_span(query, text) <= most,
{
    if query.len() == 0 {
        let none = text.subrange(0, 0);
        assert(is_matching(query, none, Seq::<int>::empty()));
        assert(is_subsequence(query, text.subrange(0, 0)));
    } else {
        lemma_span(query, text);
        let last = query.len() - 1;
        if spec_within(query, text, most) {
            let (from, to) = choose|from: int, to: int|
                0 <= from <= to <= text.len() && to - from <= most && is_subsequence(
                    query,
                    #[trigger] text.subrange(from, to),
                );
            let piece = text.subrange(from, to);
            let inner = choose|at: Seq<int>| is_matching(query, piece, at);
            let at = Seq::new(inner.len(), |k: int| inner[k] + from);
            assert forall|k: int| 0 <= k < at.len() implies 0 <= #[trigger] at[k] < text.len()
                && text[at[k]] == query[k] by {
                assert(piece[inner[k]] == query[k]);
            }
            assert(is_matching(query, text, at));
            assert(0 <= inner[0] && inner[last] < to - from);
        }
        if is_subsequence(query, text) && spec_span(query, text) <= most {
            let at = choose|at: Seq<int>| #[trigger]
                is_matching(query, text, at) && spec_reach_of(at) == spec_span(query, text);
            let from = at[0];
            let to = at[last] + 1;
            if last > 0 {
                assert(at[0] < at[last]);
            }
            let piece = text.subrange(from, to);
            let inner = Seq::new(at.len(), |k: int| at[k] - from);
            assert forall|k: int| 0 <= k < inner.len() implies 0 <= #[trigger] inner[k]
                < piece.len() && piece[inner[k]] == query[k] by {
                assert(text[at[k]] == query[k]);
                assert(at[0] <= at[k] <= at[last]);
            }
            assert(is_matching(query, piece, inner));
            assert(is_subsequence(query, text.subrange(from, to)));
        }
    }
}

/// A piece of the text has the letters in their order, and nothing between.
proof fn lemma_piece_is_a_span(query: Seq<u32>, text: Seq<u32>, at: int)
    requires
        query.len() > 0,
        spec_piece_at(query, text, at),
    ensures
        is_subsequence(query, text),
        spec_span(query, text) == query.len(),
{
    let places = Seq::new(query.len(), |k: int| at + k);
    assert(is_matching(query, text, places));
    lemma_span(query, text);
    lemma_least_is_as_long(query, text);
}

/// KT-23. The pieces of a text in the words of the second statements, for
/// something typed.
proof fn lemma_pieces_in_other_words(query: Seq<u32>, text: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        text == query ==> spec_piece_at(query, text, 0),
        spec_piece_at(query, text, 0) <==> spec_cut_is(query, text, 0),
        spec_has_word(query, text) <==> spec_cut_is(query, text, 0) || exists|at: int|
            at > 0 && spec_separates(text[at - 1]) && #[trigger] spec_cut_is(query, text, at),
        spec_has_piece(query, text) <==> exists|at: int| #[trigger] spec_cut_is(query, text, at),
        spec_has_piece(query, text) ==> is_subsequence(query, text) && spec_span(query, text)
            == query.len(),
{
    assert forall|at: int| #[trigger]
        spec_piece_at(query, text, at) == spec_cut_is(query, text, at) by {
        lemma_piece_is_cut(query, text, at);
    }
    assert forall|at: int| #[trigger]
        spec_cut_is(query, text, at) == spec_piece_at(query, text, at) by {
        lemma_piece_is_cut(query, text, at);
    }
    if spec_has_piece(query, text) {
        let at = choose|at: int| #[trigger] spec_piece_at(query, text, at);
        lemma_piece_is_a_span(query, text, at);
    }
}

/// KT-23 and KT-24, one text: each way in the words of the second statements,
/// for something typed.
proof fn lemma_way_in_other_words(query: Seq<u32>, text: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        ({
            let way = way_number(spec_way(query, text));
            &&& way == 0 <==> text == query
            &&& way <= 1 <==> spec_piece_at(query, text, 0)
            &&& way <= 2 <==> spec_has_word(query, text)
            &&& way <= 3 <==> spec_has_piece(query, text)
            &&& way <= 4 <==> spec_within(query, text, 2 * query.len())
            &&& way <= 5 <==> is_subsequence(query, text)
            &&& way <= 3 ==> spec_span(query, text) == query.len()
        }),
{
    hide(is_subsequence);
    hide(spec_span);
    hide(spec_cut_is);
    hide(spec_piece_at);
    hide(spec_has_word);
    hide(spec_has_piece);
    hide(spec_within);
    hide(spec_separates);
    lemma_pieces_in_other_words(query, text);
    lemma_within_is_span(query, text, 2 * query.len());
}

/// KT-27. The steps in other words, one line for each: an entry is in one of
/// the first `step` steps exactly when [`spec_reaches`] says so. Nothing typed
/// is in the first step of every entry, which [`spec_reaches`] says from the
/// second step on.
pub(crate) proof fn lemma_steps_in_other_words(
    query: Seq<u32>,
    name: Seq<u32>,
    other: Seq<u32>,
    step: int,
)
    requires
        query.len() > 0 || step >= 2,
    ensures
        spec_reaches(query, name, other, step) <==> spec_step(query, name, other) <= step
            && spec_step(query, name, other) <= 12,
        1 <= spec_step(query, name, other) <= 13,
{
    hide(spec_way);
    hide(is_subsequence);
    hide(spec_piece_at);
    hide(spec_has_word);
    hide(spec_has_piece);
    hide(spec_within);
    if query.len() > 0 {
        lemma_way_in_other_words(query, name);
        lemma_way_in_other_words(query, other);
    } else {
        reveal(spec_way);
        reveal(spec_piece_at);
        assert(spec_piece_at(query, name, 0));
    }
}

/// KT-25. An entry with a name alone is in the first ten steps when a piece of
/// at most twice the length of what is typed has it, and in one of the twelve
/// when the name has it at all.
pub(crate) proof fn lemma_alone_in_other_words(query: Seq<u32>, text: Seq<u32>)
    ensures
        spec_step(query, text, Seq::empty()) <= 10 <==> spec_within(query, text, 2 * query.len()),
        spec_step(query, text, Seq::empty()) <= 12 <==> is_subsequence(query, text),
{
    if query.len() > 0 {
        lemma_way_in_other_words(query, text);
        lemma_fit_by(query, Seq::empty());
    } else {
        lemma_within_is_span(query, text, 0);
        assert(is_matching(query, text, Seq::<int>::empty()));
    }
}

/// KT-26. Of two names, the one that does not fit worse has the letters as
/// close together as the other.
pub(crate) proof fn lemma_as_close(query: Seq<u32>, one: Seq<u32>, other: Seq<u32>, most: nat)
    requires
        !spec_fits_better(query, (other, Seq::empty()), (one, Seq::empty())),
        spec_within(query, other, most),
    ensures
        spec_within(query, one, most),
{
    hide(is_subsequence);
    hide(spec_span);
    hide(spec_cut_is);
    hide(spec_within);
    hide(spec_separates);
    hide(spec_has_word);
    hide(spec_has_piece);
    hide(spec_piece_at);
    lemma_within_is_span(query, one, most);
    lemma_within_is_span(query, other, most);
    if query.len() > 0 {
        lemma_fit_by(query, Seq::empty());
        lemma_way_in_other_words(query, one);
        lemma_way_in_other_words(query, other);
        lemma_least_is_as_long(query, other);
    }
}

} // verus!
