// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A merge sort of positions, for the lists that are put in order at each key:
//! the entries [`rank`](super::rank) and
//! [`rank_named`](super::rank_named) find (KT-26), and the places the quick
//! switcher lists (component 104, QS-4 to QS-6). A list may hold thousands of
//! them, so the time is in n log n comparisons.
use vstd::prelude::*;

verus! {

/// What can stand in a sorted list: of two items one may lead the other, and
/// that carries over from one to the next.
pub(crate) trait Leads: Sized {
    /// Whether this item stands before the other.
    spec fn spec_leads(self, other: Self) -> bool;

    /// An item leads what those that it leads do.
    proof fn lemma_leads_on(one: Self, two: Self, three: Self)
        requires
            one.spec_leads(two),
            two.spec_leads(three),
        ensures
            one.spec_leads(three),
    ;

    /// Whether this item stands before the other.
    fn leads(&self, other: &Self) -> (before: bool)
        ensures
            before == self.spec_leads(*other),
    ;
}

/// Whether of every two items one leads.
pub(crate) open spec fn spec_apart<T: Leads>(items: Seq<T>) -> bool {
    forall|p: int, q: int|
        0 <= p < q < items.len() ==> (#[trigger] items[p]).spec_leads(#[trigger] items[q])
            || items[q].spec_leads(items[p])
}

/// Each position leads those after it.
pub(crate) open spec fn spec_in_order<T: Leads>(items: Seq<T>, list: Seq<usize>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < list.len() ==> items[#[trigger] list[j] as int].spec_leads(
            items[#[trigger] list[k] as int],
        )
}

/// Each position of `first` leads every position of `list` from `from` on.
spec fn spec_before_rest<T: Leads>(
    items: Seq<T>,
    first: Seq<usize>,
    list: Seq<usize>,
    from: int,
) -> bool {
    forall|j: int, k: int|
        0 <= j < first.len() && from <= k < list.len()
            ==> items[#[trigger] first[j] as int].spec_leads(items[#[trigger] list[k] as int])
}

/// `list` holds the positions from `from` up to `to`, each once and no other,
/// in order.
pub(crate) open spec fn spec_sorted<T: Leads>(
    items: Seq<T>,
    from: int,
    to: int,
    list: Seq<usize>,
) -> bool {
    &&& list.len() == to - from
    &&& forall|k: int| 0 <= k < list.len() ==> from <= (#[trigger] list[k]) < to
    &&& forall|p: usize| from <= p < to ==> #[trigger] list.contains(p)
    &&& spec_in_order(items, list)
}

/// The positions in `items` from `from` up to `to`, each before those after it.
pub(crate) fn sorted_positions<T: Leads>(items: &[T], from: usize, to: usize) -> (sorted: Vec<
    usize,
>)
    requires
        from <= to <= items@.len(),
        spec_apart(items@),
    ensures
        spec_sorted(items@, from as int, to as int, sorted@),
    decreases to - from,
{
    let count = to - from;
    if count < 2 {
        let mut sorted: Vec<usize> = Vec::new();
        if count == 1 {
            sorted.push(from);
        }
        proof {
            if count == 1 {
                assert(sorted@[0] == from);
            }
        }
        return sorted;
    }
    let middle = from + count / 2;
    let left = sorted_positions(items, from, middle);
    let right = sorted_positions(items, middle, to);
    merged(
        items,
        left.as_slice(),
        right.as_slice(),
        Ghost(from as int),
        Ghost(middle as int),
        Ghost(to as int),
    )
}

/// Two sorted lists of positions in one sorted list: the one of the two first
/// positions that leads, over and over. `left` holds the positions from
/// `from` up to `middle`, and `right` those from there up to `to`.
fn merged<T: Leads>(
    items: &[T],
    left: &[usize],
    right: &[usize],
    Ghost(from): Ghost<int>,
    Ghost(middle): Ghost<int>,
    Ghost(to): Ghost<int>,
) -> (sorted: Vec<usize>)
    requires
        0 <= from <= middle <= to <= items@.len(),
        to <= usize::MAX,
        spec_apart(items@),
        spec_sorted(items@, from, middle, left@),
        spec_sorted(items@, middle, to, right@),
    ensures
        spec_sorted(items@, from, to, sorted@),
{
    let mut sorted: Vec<usize> = Vec::with_capacity(left.len() + right.len());
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < left.len() || j < right.len()
        invariant
            0 <= from <= middle <= to <= items@.len(),
            spec_apart(items@),
            spec_sorted(items@, from, middle, left@),
            spec_sorted(items@, middle, to, right@),
            i <= left@.len(),
            j <= right@.len(),
            sorted@.len() == i + j,
            forall|k: int| 0 <= k < sorted@.len() ==> from <= (#[trigger] sorted@[k]) < to,
            forall|k: int| 0 <= k < i ==> sorted@.contains(#[trigger] left@[k]),
            forall|k: int| 0 <= k < j ==> sorted@.contains(#[trigger] right@[k]),
            spec_in_order(items@, sorted@),
            spec_before_rest(items@, sorted@, left@, i as int),
            spec_before_rest(items@, sorted@, right@, j as int),
        decreases left@.len() - i + right@.len() - j,
    {
        let from_right = if i == left.len() {
            true
        } else if j == right.len() {
            false
        } else {
            items[right[j]].leads(&items[left[i]])
        };
        if from_right {
            proof {
                lemma_take(items@, sorted@, right@, j as int, left@, i as int);
            }
            sorted.push(right[j]);
            j += 1;
        } else {
            proof {
                lemma_take(items@, sorted@, left@, i as int, right@, j as int);
            }
            sorted.push(left[i]);
            i += 1;
        }
    }
    proof {
        assert forall|p: usize| from <= p < to implies #[trigger] sorted@.contains(p) by {
            if p < middle {
                assert(left@.contains(p));
                let k = choose|k: int| 0 <= k < left@.len() && left@[k] == p;
            } else {
                assert(right@.contains(p));
                let k = choose|k: int| 0 <= k < right@.len() && right@[k] == p;
            }
        }
    }
    sorted
}

/// A merge keeps its order when it takes the first position left of one list,
/// which leads the first left of the other.
proof fn lemma_take<T: Leads>(
    items: Seq<T>,
    sorted: Seq<usize>,
    taken: Seq<usize>,
    at: int,
    other: Seq<usize>,
    other_at: int,
)
    requires
        0 <= at < taken.len(),
        0 <= other_at <= other.len(),
        spec_in_order(items, sorted),
        spec_in_order(items, taken),
        spec_in_order(items, other),
        spec_before_rest(items, sorted, taken, at),
        spec_before_rest(items, sorted, other, other_at),
        other_at < other.len() ==> items[taken[at] as int].spec_leads(
            items[other[other_at] as int],
        ),
    ensures
        spec_in_order(items, sorted.push(taken[at])),
        spec_before_rest(items, sorted.push(taken[at]), taken, at + 1),
        spec_before_rest(items, sorted.push(taken[at]), other, other_at),
        sorted.push(taken[at]).contains(taken[at]),
        forall|p: usize| #[trigger] sorted.contains(p) ==> sorted.push(taken[at]).contains(p),
{
    let longer = sorted.push(taken[at]);
    assert(longer[sorted.len() as int] == taken[at]);
    assert forall|p: usize| #[trigger] sorted.contains(p) implies longer.contains(p) by {
        let k = choose|k: int| 0 <= k < sorted.len() && sorted[k] == p;
        assert(longer[k] == p);
    }
    assert forall|k: int| other_at <= k < other.len() implies items[taken[at] as int].spec_leads(
        items[#[trigger] other[k] as int],
    ) by {
        if other_at < k {
            assert(items[other[other_at] as int].spec_leads(items[other[k] as int]));
            T::lemma_leads_on(
                items[taken[at] as int],
                items[other[other_at] as int],
                items[other[k] as int],
            );
        }
    }
}

} // verus!
