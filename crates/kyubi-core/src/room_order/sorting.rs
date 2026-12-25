// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The sorts behind the navigator's orders (component 70 of
//! [verification.md](../../../../docs/verification.md)): a merge sort by
//! name, and what holds of [`super`]'s `spec_in_order`, a stable sort by an
//! order given as a function.
//!
//! What a sort needs of its order is `spec_orders`: an item is not ahead of
//! itself, and an item that is ahead of another is ahead of every third or
//! has that third ahead of the other. Both orders have it, by name and by
//! place.

use super::NamedRoom;
#[cfg(verus_only)]
use super::{
    spec_by_name, spec_by_place, spec_first_place, spec_in_order, spec_name_before, spec_put,
    spec_reads_first, spec_rooms,
};
use crate::room_tree::TreeRoom;
#[cfg(verus_only)]
use crate::room_tree::{spec_fresh, spec_has, spec_of_kind, spec_once};
use vstd::prelude::*;

verus! {

/// Decides whether a name comes before another (RO-3).
fn name_before(one: &[u32], other: &[u32]) -> (before: bool)
    ensures
        before == spec_name_before(one@, other@),
{
    let mut at: usize = 0;
    assert(one@.skip(0) =~= one@ && other@.skip(0) =~= other@);
    while at < one.len() && at < other.len()
        invariant
            at <= one@.len(),
            at <= other@.len(),
            spec_name_before(one@, other@) == spec_name_before(
                one@.skip(at as int),
                other@.skip(at as int),
            ),
        decreases one@.len() - at,
    {
        proof {
            assert(one@.skip(at as int).drop_first() =~= one@.skip(at + 1));
            assert(other@.skip(at as int).drop_first() =~= other@.skip(at + 1));
        }
        if one[at] != other[at] {
            return one[at] < other[at];
        }
        at += 1;
    }
    at < other.len()
}

/// The items of a list at some places of it.
pub(super) open spec fn spec_at<A>(list: Seq<A>, places: Seq<usize>) -> Seq<A> {
    places.map_values(|place: usize| list[place as int])
}

/// Whether places are places of a list.
pub(super) open spec fn spec_inside(places: Seq<usize>, len: nat) -> bool {
    forall|i: int| 0 <= i < places.len() ==> #[trigger] places[i] < len
}

/// The entries of a list by name, by their places in the list (RO-3): a
/// merge sort, since a list may hold thousands of rooms.
fn sorted_places(list: &[NamedRoom], from: usize, to: usize) -> (places: Vec<usize>)
    requires
        from <= to <= list@.len(),
    ensures
        spec_inside(places@, list@.len()),
        spec_at(list@, places@) == spec_in_order(
            list@.subrange(from as int, to as int),
            spec_by_name(),
        ),
    decreases to - from,
{
    if to - from <= 1 {
        let mut places: Vec<usize> = Vec::new();
        if from < to {
            places.push(from);
        }
        proof {
            let part = list@.subrange(from as int, to as int);
            reveal_with_fuel(spec_in_order, 3);
            reveal_with_fuel(spec_put, 2);
            assert(spec_at(list@, places@) =~= part);
            assert(spec_in_order(part, spec_by_name()) =~= part);
        }
        return places;
    }
    let mid = from + (to - from) / 2;
    let first = sorted_places(list, from, mid);
    let second = sorted_places(list, mid, to);
    proof {
        let one = list@.subrange(from as int, mid as int);
        let other = list@.subrange(mid as int, to as int);
        assert(one + other =~= list@.subrange(from as int, to as int));
        lemma_by_name_orders();
        lemma_merge_sorts(one, other, spec_by_name());
    }
    merged(list, first, second)
}

/// One step of a merge from the end: the later of the two last items goes
/// before those that were taken already.
proof fn lemma_merge_step(
    list: Seq<NamedRoom>,
    first: Seq<usize>,
    second: Seq<usize>,
    behind: Seq<usize>,
    left: int,
    right: int,
)
    requires
        0 < left <= first.len(),
        0 < right <= second.len(),
    ensures
        ({
            let (ones, others) = (spec_at(list, first), spec_at(list, second));
            let (one, other) = (first[left - 1], second[right - 1]);
            let now = spec_merge(ones.take(left), others.take(right), spec_by_name()) + spec_at(
                list,
                behind,
            ).reverse();
            if spec_by_name()(list[other as int], list[one as int]) {
                now == spec_merge(ones.take(left - 1), others.take(right), spec_by_name())
                    + spec_at(list, behind.push(one)).reverse()
            } else {
                now == spec_merge(ones.take(left), others.take(right - 1), spec_by_name())
                    + spec_at(list, behind.push(other)).reverse()
            }
        }),
{
    let (ones, others) = (spec_at(list, first).take(left), spec_at(list, second).take(right));
    let (one, other) = (first[left - 1], second[right - 1]);
    let done = spec_at(list, behind).reverse();
    assert(ones.drop_last() =~= spec_at(list, first).take(left - 1));
    assert(others.drop_last() =~= spec_at(list, second).take(right - 1));
    assert(ones.last() == list[one as int] && others.last() == list[other as int]);
    if spec_by_name()(list[other as int], list[one as int]) {
        let after = spec_merge(ones.drop_last(), others, spec_by_name());
        assert(spec_at(list, behind.push(one)).reverse() =~= seq![list[one as int]] + done);
        assert(after.push(ones.last()) + done =~= after + (seq![ones.last()] + done));
    } else {
        let after = spec_merge(ones, others.drop_last(), spec_by_name());
        assert(spec_at(list, behind.push(other)).reverse() =~= seq![list[other as int]] + done);
        assert(after.push(others.last()) + done =~= after + (seq![others.last()] + done));
    }
}

/// Merges two lists of places. Of two entries neither of which is ahead of
/// the other, the first list's comes first.
fn merged(list: &[NamedRoom], first: Vec<usize>, second: Vec<usize>) -> (places: Vec<usize>)
    requires
        spec_inside(first@, list@.len()),
        spec_inside(second@, list@.len()),
    ensures
        spec_inside(places@, list@.len()),
        spec_at(list@, places@) == spec_merge(
            spec_at(list@, first@),
            spec_at(list@, second@),
            spec_by_name(),
        ),
{
    let ghost ones = spec_at(list@, first@);
    let ghost others = spec_at(list@, second@);
    let ghost all = spec_merge(ones, others, spec_by_name());
    let mut left = first.len();
    let mut right = second.len();
    let mut behind: Vec<usize> = Vec::with_capacity(left);
    proof {
        assert(ones.take(left as int) =~= ones && others.take(right as int) =~= others);
        assert(all =~= all + spec_at(list@, behind@).reverse());
    }
    while left > 0 && right > 0
        invariant
            left <= first@.len(),
            right <= second@.len(),
            spec_inside(first@, list@.len()),
            spec_inside(second@, list@.len()),
            spec_inside(behind@, list@.len()),
            ones == spec_at(list@, first@),
            others == spec_at(list@, second@),
            all == spec_merge(ones.take(left as int), others.take(right as int), spec_by_name())
                + spec_at(list@, behind@).reverse(),
        decreases left + right,
    {
        let one = first[left - 1];
        let other = second[right - 1];
        proof {
            lemma_merge_step(list@, first@, second@, behind@, left as int, right as int);
        }
        if name_before(list[other].name.as_slice(), list[one].name.as_slice()) {
            left -= 1;
            behind.push(one);
        } else {
            right -= 1;
            behind.push(other);
        }
    }
    let mut places = if left > 0 {
        let mut first = first;
        first.truncate(left);
        first
    } else {
        let mut second = second;
        second.truncate(right);
        second
    };
    proof {
        assert(ones.take(0).len() == 0 && others.take(0).len() == 0);
        assert(spec_at(list@, places@) =~= spec_merge(
            ones.take(left as int),
            others.take(right as int),
            spec_by_name(),
        ));
    }
    while let Some(place) = behind.pop()
        invariant
            spec_inside(places@, list@.len()),
            spec_inside(behind@, list@.len()),
            all == spec_at(list@, places@) + spec_at(list@, behind@).reverse(),
        ensures
            behind@.len() == 0,
        decreases behind@.len(),
    {
        let ghost left = behind@;
        assert(spec_at(list@, left.push(place)).reverse() =~= seq![list@[place as int]] + spec_at(
            list@,
            left,
        ).reverse());
        assert(spec_at(list@, places@.push(place)) =~= spec_at(list@, places@).push(
            list@[place as int],
        ));
        places.push(place);
    }
    places
}

/// The entries of a list by name (RO-3), without their names.
pub(super) fn by_name(list: &[NamedRoom]) -> (rooms: Vec<TreeRoom>)
    ensures
        rooms@ == spec_rooms(spec_in_order(list@, spec_by_name())),
{
    let places = sorted_places(list, 0, list.len());
    let mut rooms: Vec<TreeRoom> = Vec::with_capacity(places.len());
    let mut at: usize = 0;
    while at < places.len()
        invariant
            at <= places@.len(),
            spec_inside(places@, list@.len()),
            rooms@ =~= spec_rooms(spec_at(list@, places@.take(at as int))),
        decreases places@.len() - at,
    {
        let entry = &list[places[at]];
        rooms.push(TreeRoom { room: entry.room, space: entry.space });
        at += 1;
    }
    proof {
        assert(places@.take(places@.len() as int) =~= places@);
        assert(list@.subrange(0, list@.len() as int) =~= list@);
    }
    rooms
}

/// The entries of a list in its order, without their names.
pub(super) fn as_given(list: &[NamedRoom]) -> (rooms: Vec<TreeRoom>)
    ensures
        rooms@ == spec_rooms(list@),
{
    let mut rooms: Vec<TreeRoom> = Vec::with_capacity(list.len());
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            rooms@ =~= spec_rooms(list@.take(at as int)),
        decreases list@.len() - at,
    {
        let entry = &list[at];
        rooms.push(TreeRoom { room: entry.room, space: entry.space });
        at += 1;
    }
    assert(list@.take(list@.len() as int) =~= list@);
    rooms
}

/// Two lists in order as one, read from the end: the last item is the
/// first list's where the second's is ahead of it, and the second's
/// otherwise.
pub(super) open spec fn spec_merge<A>(
    first: Seq<A>,
    second: Seq<A>,
    ahead: spec_fn(A, A) -> bool,
) -> Seq<A>
    decreases first.len() + second.len(),
{
    if second.len() == 0 {
        first
    } else if first.len() == 0 {
        second
    } else if ahead(second.last(), first.last()) {
        spec_merge(first.drop_last(), second, ahead).push(first.last())
    } else {
        spec_merge(first, second.drop_last(), ahead).push(second.last())
    }
}

/// Whether a relation orders the items of a list: no two are ahead of each
/// other, and what is ahead of an item is ahead of any third or has that
/// third ahead of the item.
pub(super) open spec fn spec_orders<A>(ahead: spec_fn(A, A) -> bool) -> bool {
    &&& forall|a: A, b: A| #[trigger] ahead(a, b) ==> !ahead(b, a)
    &&& forall|a: A, b: A, c: A| #[trigger] ahead(a, b) || #[trigger] ahead(b, c) || !ahead(a, c)
}

/// Whether no item of a list is ahead of an earlier one.
pub(super) open spec fn spec_sorted<A>(list: Seq<A>, ahead: spec_fn(A, A) -> bool) -> bool {
    forall|i: int, j: int|
        0 <= i < j < list.len() ==> !ahead(#[trigger] list[j], #[trigger] list[i])
}

/// Whether every item of a list is ahead of the later ones.
pub(super) open spec fn spec_strict<A>(list: Seq<A>, ahead: spec_fn(A, A) -> bool) -> bool {
    forall|i: int, j: int| 0 <= i < j < list.len() ==> ahead(#[trigger] list[i], #[trigger] list[j])
}

/// Putting an item behind a merged list is putting it behind the second of
/// the two.
proof fn lemma_put_in_a_merge<A>(
    first: Seq<A>,
    second: Seq<A>,
    item: A,
    ahead: spec_fn(A, A) -> bool,
)
    requires
        spec_orders(ahead),
    ensures
        spec_put(spec_merge(first, second, ahead), item, ahead) == spec_merge(
            first,
            spec_put(second, item, ahead),
            ahead,
        ),
    decreases first.len() + second.len(),
{
    let put = spec_put(second, item, ahead);
    let merge = spec_merge(first, second, ahead);
    assert(second.push(item).drop_last() =~= second);
    if first.len() == 0 {
        if second.len() == 0 {
            assert(first =~= second);
        }
        lemma_put(second, item, ahead);
    } else if second.len() == 0 {
        reveal_with_fuel(spec_merge, 2);
        if ahead(item, first.last()) {
            lemma_put_in_a_merge(first.drop_last(), second, item, ahead);
        }
    } else if ahead(second.last(), first.last()) {
        let rest = spec_merge(first.drop_last(), second, ahead);
        assert(merge.drop_last() =~= rest);
        lemma_put_in_a_merge(first.drop_last(), second, item, ahead);
        assert(ahead(second.last(), first.last()));
        if ahead(item, second.last()) {
            assert(ahead(item, first.last()));
        } else {
        }
    } else {
        let rest = spec_merge(first, second.drop_last(), ahead);
        assert(merge.drop_last() =~= rest);
        if ahead(item, second.last()) {
            lemma_put_in_a_merge(first, second.drop_last(), item, ahead);
            assert(put.drop_last() =~= spec_put(second.drop_last(), item, ahead));
        } else {
            assert(!ahead(item, first.last()));
        }
    }
}

/// Two lists in order, merged, are the two lists behind each other in order.
proof fn lemma_merge_sorts<A>(one: Seq<A>, other: Seq<A>, ahead: spec_fn(A, A) -> bool)
    requires
        spec_orders(ahead),
    ensures
        spec_merge(spec_in_order(one, ahead), spec_in_order(other, ahead), ahead) == spec_in_order(
            one + other,
            ahead,
        ),
    decreases other.len(),
{
    if other.len() == 0 {
        assert(one + other =~= one);
    } else {
        let fewer = other.drop_last();
        lemma_merge_sorts(one, fewer, ahead);
        assert((one + other).drop_last() =~= one + fewer);
        assert((one + other).last() == other.last());
        lemma_put_in_a_merge(
            spec_in_order(one, ahead),
            spec_in_order(fewer, ahead),
            other.last(),
            ahead,
        );
    }
}

/// What putting an item in a list gives.
proof fn lemma_put<A>(ordered: Seq<A>, item: A, ahead: spec_fn(A, A) -> bool)
    ensures
        spec_put(ordered, item, ahead).len() == ordered.len() + 1,
        spec_put(ordered, item, ahead).to_multiset() == ordered.to_multiset().insert(item),
        spec_put(ordered, item, ahead).last() == item || (ordered.len() > 0 && ahead(
            item,
            ordered.last(),
        ) && spec_put(ordered, item, ahead).last() == ordered.last()),
        spec_orders(ahead) && spec_sorted(ordered, ahead) ==> spec_sorted(
            spec_put(ordered, item, ahead),
            ahead,
        ),
        forall|other: A| #[trigger]
            spec_put(ordered, item, ahead).contains(other) <==> ordered.contains(other) || other
                == item,
    decreases ordered.len(),
{
    let put = spec_put(ordered, item, ahead);
    if ordered.len() > 0 && ahead(item, ordered.last()) {
        let fewer = ordered.drop_last();
        let before = spec_put(fewer, item, ahead);
        lemma_put(fewer, item, ahead);
        vstd::seq_lib::to_multiset_build(before, ordered.last());
        vstd::seq_lib::to_multiset_build(fewer, ordered.last());
        assert(fewer.push(ordered.last()) =~= ordered);
        assert(put.to_multiset() =~= ordered.to_multiset().insert(item));
        assert forall|other: A| #[trigger]
            put.contains(other) <==> ordered.contains(other) || other == item by {
            lemma_one_more(before, ordered.last(), other);
            lemma_one_more(fewer, ordered.last(), other);
            assert(before.contains(other) <==> fewer.contains(other) || other == item);
        }
        if spec_orders(ahead) && spec_sorted(ordered, ahead) {
            assert(spec_sorted(fewer, ahead));
            assert forall|i: int, j: int| 0 <= i < j < put.len() implies !ahead(
                #[trigger] put[j],
                #[trigger] put[i],
            ) by {
                if j < before.len() {
                    assert(put[j] == before[j] && put[i] == before[i]);
                } else {
                    assert(before.contains(before[i]));
                    if before[i] != item {
                        let k = choose|k: int| 0 <= k < fewer.len() && fewer[k] == before[i];
                        assert(ordered[k] == before[i]);
                    }
                }
            }
        }
    } else {
        vstd::seq_lib::to_multiset_build(ordered, item);
        assert forall|other: A| #[trigger]
            put.contains(other) <==> ordered.contains(other) || other == item by {
            lemma_one_more(ordered, item, other);
        }
        if spec_orders(ahead) && spec_sorted(ordered, ahead) {
            assert forall|i: int, j: int| 0 <= i < j < put.len() implies !ahead(
                #[trigger] put[j],
                #[trigger] put[i],
            ) by {
                if j == ordered.len() {
                    let last = ordered[ordered.len() - 1];
                    assert(!ahead(item, last));
                    if i < ordered.len() - 1 {
                        assert(!ahead(last, ordered[i]));
                    }
                } else {
                    assert(put[j] == ordered[j] && put[i] == ordered[i]);
                }
            }
        }
    }
}

pub(super) proof fn lemma_one_more<A>(list: Seq<A>, item: A, other: A)
    ensures
        list.push(item).contains(other) <==> list.contains(other) || other == item,
{
    let more = list.push(item);
    if list.contains(other) {
        let i = choose|i: int| 0 <= i < list.len() && list[i] == other;
        assert(more[i] == other);
    }
    assert(more[list.len() as int] == item);
    if more.contains(other) {
        let i = choose|i: int| 0 <= i < more.len() && more[i] == other;
        if i < list.len() {
            assert(list[i] == other);
        }
    }
}

/// RO-1. A list in order has the entries of the list given, one for one, and
/// is sorted.
pub(super) proof fn lemma_in_order<A>(given: Seq<A>, ahead: spec_fn(A, A) -> bool)
    ensures
        spec_in_order(given, ahead).len() == given.len(),
        spec_in_order(given, ahead).to_multiset() == given.to_multiset(),
        forall|item: A| #[trigger]
            spec_in_order(given, ahead).contains(item) <==> given.contains(item),
        spec_orders(ahead) ==> spec_sorted(spec_in_order(given, ahead), ahead),
    decreases given.len(),
{
    if given.len() > 0 {
        let fewer = given.drop_last();
        let before = spec_in_order(fewer, ahead);
        let last = given.last();
        lemma_in_order(fewer, ahead);
        lemma_put(before, last, ahead);
        vstd::seq_lib::to_multiset_build(fewer, last);
        assert(fewer.push(last) =~= given);
        assert forall|item: A| #[trigger]
            spec_in_order(given, ahead).contains(item) <==> given.contains(item) by {
            lemma_one_more(fewer, last, item);
            assert(before.contains(item) <==> fewer.contains(item));
        }
    } else {
        assert(spec_in_order(given, ahead) =~= given);
    }
}

/// A list no item of which is ahead of an earlier one is in order.
pub(super) proof fn lemma_in_order_already<A>(given: Seq<A>, ahead: spec_fn(A, A) -> bool)
    requires
        spec_sorted(given, ahead),
    ensures
        spec_in_order(given, ahead) == given,
    decreases given.len(),
{
    if given.len() > 0 {
        let fewer = given.drop_last();
        lemma_in_order_already(fewer, ahead);
        if fewer.len() > 0 {
            assert(!ahead(given[given.len() - 1], given[given.len() - 2]));
        }
        assert(fewer.push(given.last()) =~= given);
    } else {
        assert(spec_in_order(given, ahead) =~= given);
    }
}

/// Sorting entries by what a function reads of them is sorting what it
/// reads.
pub(super) proof fn lemma_in_order_of_a_map<A, B>(
    given: Seq<A>,
    read: spec_fn(A) -> B,
    whole: spec_fn(A, A) -> bool,
    ahead: spec_fn(B, B) -> bool,
)
    requires
        forall|a: A, b: A| #[trigger] whole(a, b) == ahead(read(a), read(b)),
    ensures
        spec_in_order(given.map_values(read), ahead) == spec_in_order(given, whole).map_values(
            read,
        ),
    decreases given.len(),
{
    let maps = given.map_values(read);
    if given.len() > 0 {
        let fewer = given.drop_last();
        lemma_in_order_of_a_map(fewer, read, whole, ahead);
        assert(maps.drop_last() =~= fewer.map_values(read));
        lemma_put_in_a_map(spec_in_order(fewer, whole), given.last(), read, whole, ahead);
    } else {
        assert(spec_in_order(maps, ahead) =~= spec_in_order(given, whole).map_values(read));
    }
}

proof fn lemma_put_in_a_map<A, B>(
    ordered: Seq<A>,
    item: A,
    read: spec_fn(A) -> B,
    whole: spec_fn(A, A) -> bool,
    ahead: spec_fn(B, B) -> bool,
)
    requires
        forall|a: A, b: A| #[trigger] whole(a, b) == ahead(read(a), read(b)),
    ensures
        spec_put(ordered.map_values(read), read(item), ahead) == spec_put(
            ordered,
            item,
            whole,
        ).map_values(read),
    decreases ordered.len(),
{
    let maps = ordered.map_values(read);
    let put = spec_put(ordered, item, whole);
    if ordered.len() > 0 && whole(item, ordered.last()) {
        let fewer = ordered.drop_last();
        lemma_put_in_a_map(fewer, item, read, whole, ahead);
        assert(maps.drop_last() =~= fewer.map_values(read));
        assert(put.map_values(read) =~= spec_put(fewer, item, whole).map_values(read).push(
            read(ordered.last()),
        ));
    } else {
        assert(put.map_values(read) =~= maps.push(read(item)));
    }
}

/// Some of a list's items in order are those of the whole list in order.
pub(super) proof fn lemma_in_order_of_some<A>(
    given: Seq<A>,
    keep: spec_fn(A) -> bool,
    ahead: spec_fn(A, A) -> bool,
)
    requires
        spec_orders(ahead),
    ensures
        spec_in_order(given.filter(keep), ahead) == spec_in_order(given, ahead).filter(keep),
    decreases given.len(),
{
    reveal(Seq::filter);
    if given.len() > 0 {
        let fewer = given.drop_last();
        let last = given.last();
        let before = spec_in_order(fewer, ahead);
        lemma_in_order(fewer, ahead);
        lemma_in_order_of_some(fewer, keep, ahead);
        lemma_put_among_some(before, last, keep, ahead);
        if keep(last) {
            assert(fewer.filter(keep).push(last).drop_last() =~= fewer.filter(keep));
        }
    } else {
        assert(given.filter(keep) =~= given);
        assert(spec_in_order(given, ahead).filter(keep) =~= spec_in_order(given, ahead));
    }
}

proof fn lemma_put_among_some<A>(
    ordered: Seq<A>,
    item: A,
    keep: spec_fn(A) -> bool,
    ahead: spec_fn(A, A) -> bool,
)
    requires
        spec_orders(ahead),
        spec_sorted(ordered, ahead),
    ensures
        spec_put(ordered, item, ahead).filter(keep) == if keep(item) {
            spec_put(ordered.filter(keep), item, ahead)
        } else {
            ordered.filter(keep)
        },
    decreases ordered.len(),
{
    reveal(Seq::filter);
    let put = spec_put(ordered, item, ahead);
    let some = ordered.filter(keep);
    if ordered.len() > 0 && ahead(item, ordered.last()) {
        let fewer = ordered.drop_last();
        lemma_put_among_some(fewer, item, keep, ahead);
        assert(put.drop_last() =~= spec_put(fewer, item, ahead));
        if keep(ordered.last()) {
            assert(some.drop_last() =~= fewer.filter(keep));
        }
    } else {
        assert(put.drop_last() =~= ordered);
        if some.len() > 0 {
            lemma_filter_from(ordered, keep, some.last());
            let k = choose|k: int| 0 <= k < ordered.len() && ordered[k] == some.last();
            let last = ordered[ordered.len() - 1];
            assert(!ahead(item, last));
            if k < ordered.len() - 1 {
                assert(!ahead(last, ordered[k]));
            }
            assert(!ahead(item, some.last()));
        }
    }
}

/// What a filtered list holds.
pub(super) proof fn lemma_filter_from<A>(list: Seq<A>, keep: spec_fn(A) -> bool, item: A)
    ensures
        list.filter(keep).contains(item) <==> list.contains(item) && keep(item),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let fewer = list.drop_last();
        lemma_filter_from(fewer, keep, item);
        lemma_one_more(fewer, list.last(), item);
        lemma_one_more(fewer.filter(keep), list.last(), item);
        assert(fewer.push(list.last()) =~= list);
    }
}

/// Two lists with the same items, each strictly in order, are one list.
pub(super) proof fn lemma_one_order<A>(one: Seq<A>, other: Seq<A>, ahead: spec_fn(A, A) -> bool)
    requires
        spec_orders(ahead),
        spec_strict(one, ahead),
        spec_strict(other, ahead),
        forall|item: A| #[trigger] one.contains(item) <==> other.contains(item),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
            assert(one.contains(other[0]));
        }
        assert(one =~= other);
    } else {
        let a = one[one.len() - 1];
        assert(one.contains(a));
        assert(other.contains(a));
        let k = choose|k: int| 0 <= k < other.len() && other[k] == a;
        let b = other[other.len() - 1];
        assert(other.contains(b));
        assert(one.contains(b));
        let l = choose|l: int| 0 <= l < one.len() && one[l] == b;
        assert(a == b) by {
            if k < other.len() - 1 {
                assert(ahead(other[k], other[other.len() - 1]));
                if l < one.len() - 1 {
                    assert(ahead(one[l], one[one.len() - 1]));
                }
            }
        }
        let fewer = one.drop_last();
        let less = other.drop_last();
        assert forall|item: A| #[trigger] fewer.contains(item) <==> less.contains(item) by {
            lemma_one_more(fewer, a, item);
            lemma_one_more(less, a, item);
            assert(fewer.push(a) =~= one && less.push(a) =~= other);
            assert(one.contains(item) <==> other.contains(item));
            if fewer.contains(item) {
                let i = choose|i: int| 0 <= i < fewer.len() && fewer[i] == item;
                assert(ahead(one[i], one[one.len() - 1]));
            }
            if less.contains(item) {
                let i = choose|i: int| 0 <= i < less.len() && less[i] == item;
                assert(ahead(other[i], other[other.len() - 1]));
            }
        }
        lemma_one_order(fewer, less, ahead);
        assert(fewer.push(a) =~= one && less.push(a) =~= other);
    }
}

/// Whether a list has an item of one sort before every item of another.
pub(super) open spec fn spec_first_of<A>(
    list: Seq<A>,
    one: spec_fn(A) -> bool,
    other: spec_fn(A) -> bool,
) -> bool {
    exists|i: int|
        0 <= i < list.len() && one(#[trigger] list[i]) && forall|j: int|
            0 <= j < list.len() && other(#[trigger] list[j]) ==> i < j
}

/// RO-3 and RO-4. What standing first in a sorted list says of the list
/// given: an item of the one sort is ahead of every item of the other, or
/// level with it and given earlier.
pub(super) proof fn lemma_first_as_given<A>(
    given: Seq<A>,
    ahead: spec_fn(A, A) -> bool,
    one: spec_fn(A) -> bool,
    other: spec_fn(A) -> bool,
) -> (i: int)
    requires
        spec_orders(ahead),
        spec_first_of(spec_in_order(given, ahead), one, other),
    ensures
        0 <= i < given.len(),
        one(given[i]),
        forall|j: int|
            0 <= j < given.len() && other(#[trigger] given[j]) ==> ahead(given[i], given[j]) || (
            !ahead(given[j], given[i]) && i < j),
    decreases given.len(),
{
    let ordered = spec_in_order(given, ahead);
    let at = choose|i: int|
        0 <= i < ordered.len() && one(#[trigger] ordered[i]) && forall|j: int|
            0 <= j < ordered.len() && other(#[trigger] ordered[j]) ==> i < j;
    let item = ordered[at];
    lemma_in_order(given, ahead);
    // The items level with that one, in the order given.
    let level = |a: A| !ahead(a, item) && !ahead(item, a) && (one(a) || other(a));
    lemma_in_order_of_some(given, level, ahead);
    let some = given.filter(level);
    assert(spec_sorted(some, ahead)) by {
        assert forall|i: int, j: int| 0 <= i < j < some.len() implies !ahead(
            #[trigger] some[j],
            #[trigger] some[i],
        ) by {
            assert(some.contains(some[i]) && some.contains(some[j]));
            lemma_filter_from(given, level, some[i]);
            lemma_filter_from(given, level, some[j]);
            assert(level(some[i]) && level(some[j]));
        }
    }
    lemma_in_order_already(some, ahead);
    assert(ordered.filter(level) == some);
    assert(level(item));
    let first = lemma_first_kept(ordered, level, at);
    assert(!other(ordered[first]));
    assert(one(some[0]));
    let i = lemma_first_kept_was(given, level);
    assert(ordered.contains(item));
    assert forall|j: int| 0 <= j < given.len() && other(#[trigger] given[j]) implies ahead(
        given[i],
        given[j],
    ) || (!ahead(given[j], given[i]) && i < j) by {
        assert(given.contains(given[j]));
        assert(ordered.contains(given[j]));
        let k = choose|k: int| 0 <= k < ordered.len() && ordered[k] == given[j];
        assert(at < k);
        assert(!ahead(ordered[k], ordered[at]));
        assert(level(given[i]));
        if !ahead(given[i], given[j]) {
            assert(level(given[j]));
        }
    }
    i
}

/// The first of the kept items is the list's first item that is kept.
proof fn lemma_first_kept<A>(list: Seq<A>, keep: spec_fn(A) -> bool, at: int) -> (first: int)
    requires
        0 <= at < list.len(),
        keep(list[at]),
    ensures
        0 <= first <= at,
        keep(list[first]),
        list.filter(keep).len() > 0,
        list.filter(keep)[0] == list[first],
    decreases list.len(),
{
    reveal(Seq::filter);
    let fewer = list.drop_last();
    if at < fewer.len() {
        lemma_first_kept(fewer, keep, at)
    } else if fewer.filter(keep).len() > 0 {
        let some = fewer.filter(keep);
        assert(some.contains(some[0]));
        lemma_filter_from(fewer, keep, some[0]);
        let k = choose|k: int| 0 <= k < fewer.len() && fewer[k] == some[0];
        lemma_first_kept(fewer, keep, k)
    } else {
        at
    }
}

proof fn lemma_first_kept_was<A>(list: Seq<A>, keep: spec_fn(A) -> bool) -> (first: int)
    requires
        list.filter(keep).len() > 0,
    ensures
        0 <= first < list.len(),
        keep(list[first]),
        list.filter(keep)[0] == list[first],
        forall|j: int| 0 <= j < first ==> !keep(#[trigger] list[j]),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() == 0 {
        0
    } else {
        let fewer = list.drop_last();
        if fewer.filter(keep).len() > 0 {
            let first = lemma_first_kept_was(fewer, keep);
            assert forall|j: int| 0 <= j < first implies !keep(#[trigger] list[j]) by {
                assert(fewer[j] == list[j]);
            }
            first
        } else {
            let first = list.len() - 1;
            assert forall|j: int| 0 <= j < first implies !keep(#[trigger] list[j]) by {
                if keep(list[j]) {
                    assert(fewer[j] == list[j]);
                    let k = lemma_first_kept(fewer, keep, j);
                }
            }
            first
        }
    }
}

/// RO-3. The order of names orders.
pub(super) proof fn lemma_by_name_orders()
    ensures
        spec_orders(spec_by_name()),
{
    let ahead = spec_by_name();
    assert forall|a: NamedRoom, b: NamedRoom| #[trigger] ahead(a, b) implies !ahead(b, a) by {
        lemma_names(a.name@, b.name@, b.name@);
    }
    assert forall|a: NamedRoom, b: NamedRoom, c: NamedRoom| #[trigger]
        ahead(a, b) || #[trigger] ahead(b, c) || !ahead(a, c) by {
        lemma_names(a.name@, b.name@, c.name@);
    }
}

/// RO-3. Of two names one comes before the other, or they are the same.
pub(super) proof fn lemma_names(a: Seq<u32>, b: Seq<u32>, c: Seq<u32>)
    ensures
        !(spec_name_before(a, b) && spec_name_before(b, a)),
        spec_name_before(a, b) || spec_name_before(b, a) || a == b,
        spec_name_before(a, c) ==> spec_name_before(a, b) || spec_name_before(b, c),
    decreases a.len() + b.len() + c.len(),
{
    if a.len() == 0 && b.len() == 0 {
        assert(a =~= b);
    } else if a.len() > 0 && b.len() > 0 && a.first() == b.first() {
        let less = if c.len() > 0 {
            c.drop_first()
        } else {
            c
        };
        lemma_names(a.drop_first(), b.drop_first(), less);
        if a.drop_first() == b.drop_first() {
            assert(a =~= seq![a.first()] + a.drop_first());
            assert(b =~= seq![b.first()] + b.drop_first());
        }
    }
}

/// RO-3. A name that comes before another reads first.
pub(super) proof fn lemma_reads_first(one: Seq<u32>, other: Seq<u32>) -> (k: int)
    requires
        spec_name_before(one, other),
    ensures
        0 <= k <= one.len(),
        k < other.len(),
        one.take(k) =~= other.take(k),
        k == one.len() || one[k] < other[k],
        spec_reads_first(one, other),
    decreases one.len(),
{
    if one.len() == 0 || one.first() != other.first() {
        assert(one.take(0) =~= other.take(0));
        0
    } else {
        let k = lemma_reads_first(one.drop_first(), other.drop_first());
        assert(one.take(k + 1) =~= seq![one.first()] + one.drop_first().take(k));
        assert(other.take(k + 1) =~= seq![other.first()] + other.drop_first().take(k));
        k + 1
    }
}

/// RO-4 and RO-5. The order of places orders.
pub(super) proof fn lemma_by_place_orders(children: Seq<u64>)
    ensures
        spec_orders(spec_by_place(children)),
{
}

/// RO-4 and RO-5. What the first place of a room is.
pub(super) proof fn lemma_first_place(children: Seq<u64>, room: u64)
    ensures
        spec_first_place(children, room) <= children.len(),
        spec_first_place(children, room) < children.len() <==> children.contains(room),
        spec_first_place(children, room) < children.len() ==> children[spec_first_place(
            children,
            room,
        ) as int] == room,
        forall|i: int| 0 <= i < spec_first_place(children, room) ==> #[trigger] children[i] != room,
    decreases children.len(),
{
    if children.len() > 0 && children.first() != room {
        let rest = children.drop_first();
        lemma_first_place(rest, room);
        assert forall|i: int|
            0 <= i < spec_first_place(children, room) implies #[trigger] children[i] != room by {
            if i > 0 {
                assert(rest[i - 1] == children[i]);
            }
        }
        if rest.contains(room) {
            let i = choose|i: int| 0 <= i < rest.len() && rest[i] == room;
            assert(children[i + 1] == room);
        }
        if children.contains(room) {
            let i = choose|i: int| 0 <= i < children.len() && children[i] == room;
            assert(rest[i - 1] == room);
        }
    } else if children.len() > 0 {
        assert(children[0] == room);
    }
}

/// RO-4. The entries of one kind in order.
pub(super) proof fn lemma_in_order_of_kind(given: Seq<TreeRoom>, children: Seq<u64>, space: bool)
    ensures
        spec_of_kind(spec_in_order(given, spec_by_place(children)), space) == spec_in_order(
            spec_of_kind(given, space),
            spec_by_place(children),
        ),
{
    let ahead = spec_by_place(children);
    lemma_by_place_orders(children);
    crate::room_tree::lemma_of_kind_is_a_filter(given, space);
    crate::room_tree::lemma_of_kind_is_a_filter(spec_in_order(given, ahead), space);
    lemma_in_order_of_some(given, crate::room_tree::spec_kind(space), ahead);
}

/// RT-4. The fresh entries in order are those of the list in order: of
/// entries with one key the first stays the first.
pub(super) proof fn lemma_in_order_of_fresh(
    given: Seq<TreeRoom>,
    children: Seq<u64>,
    taken: Seq<u64>,
)
    ensures
        spec_fresh(spec_in_order(given, spec_by_place(children)), taken) == spec_in_order(
            spec_fresh(given, taken),
            spec_by_place(children),
        ),
    decreases given.len(),
{
    let ahead = spec_by_place(children);
    lemma_by_place_orders(children);
    if given.len() > 0 {
        let fewer = given.drop_last();
        let last = given.last();
        let before = spec_in_order(fewer, ahead);
        lemma_in_order_of_fresh(fewer, children, taken);
        lemma_in_order(fewer, ahead);
        lemma_put_fresh(before, last, children, taken);
        lemma_same_keys(before, fewer, last.room);
        assert(spec_fresh(fewer, taken).push(last).drop_last() =~= spec_fresh(fewer, taken));
    } else {
        assert(spec_in_order(given, ahead) =~= given);
        assert(spec_fresh(given, taken) =~= given);
    }
}

proof fn lemma_same_keys(one: Seq<TreeRoom>, other: Seq<TreeRoom>, key: u64)
    requires
        forall|item: TreeRoom| #[trigger] one.contains(item) <==> other.contains(item),
    ensures
        spec_has(one, key) <==> spec_has(other, key),
{
    if spec_has(one, key) {
        let i = choose|i: int| 0 <= i < one.len() && (#[trigger] one[i]).room == key;
        assert(one.contains(one[i]));
        assert(other.contains(one[i]));
        let j = choose|j: int| 0 <= j < other.len() && other[j] == one[i];
        assert(other[j].room == key);
    }
    if spec_has(other, key) {
        let i = choose|i: int| 0 <= i < other.len() && (#[trigger] other[i]).room == key;
        assert(other.contains(other[i]));
        assert(one.contains(other[i]));
        let j = choose|j: int| 0 <= j < one.len() && one[j] == other[i];
        assert(one[j].room == key);
    }
}

proof fn lemma_has_last(list: Seq<TreeRoom>, key: u64)
    requires
        list.len() > 0,
    ensures
        spec_has(list, key) <==> spec_has(list.drop_last(), key) || list.last().room == key,
{
    let fewer = list.drop_last();
    if spec_has(list, key) {
        let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).room == key;
        if i < fewer.len() {
            assert(fewer[i].room == key);
        }
    }
    if spec_has(fewer, key) {
        let i = choose|i: int| 0 <= i < fewer.len() && (#[trigger] fewer[i]).room == key;
        assert(list[i].room == key);
    }
    assert(list[list.len() - 1] == list.last());
}

proof fn lemma_put_fresh(
    ordered: Seq<TreeRoom>,
    item: TreeRoom,
    children: Seq<u64>,
    taken: Seq<u64>,
)
    requires
        spec_sorted(ordered, spec_by_place(children)),
    ensures
        spec_fresh(spec_put(ordered, item, spec_by_place(children)), taken) == if taken.contains(
            item.room,
        ) || spec_has(ordered, item.room) {
            spec_fresh(ordered, taken)
        } else {
            spec_put(spec_fresh(ordered, taken), item, spec_by_place(children))
        },
    decreases ordered.len(),
{
    let ahead = spec_by_place(children);
    let put = spec_put(ordered, item, ahead);
    let fresh = spec_fresh(ordered, taken);
    if ordered.len() > 0 && ahead(item, ordered.last()) {
        let last = ordered.last();
        let fewer = ordered.drop_last();
        let before = spec_put(fewer, item, ahead);
        assert(spec_sorted(fewer, ahead));
        lemma_put_fresh(fewer, item, children, taken);
        assert(put.drop_last() =~= before && put.last() == last);
        assert(last.room != item.room);
        lemma_has_last(ordered, item.room);
        lemma_put(fewer, item, ahead);
        lemma_has_last(fewer.push(item), last.room);
        assert(fewer.push(item).drop_last() =~= fewer);
        assert forall|other: TreeRoom| #[trigger]
            before.contains(other) <==> fewer.push(item).contains(other) by {
            lemma_one_more(fewer, item, other);
        }
        lemma_same_keys(before, fewer.push(item), last.room);
        if !(taken.contains(last.room) || spec_has(fewer, last.room)) {
            assert(fresh.drop_last() =~= spec_fresh(fewer, taken));
        }
    } else {
        assert(put.drop_last() =~= ordered && put.last() == item);
        if fresh.len() > 0 {
            crate::room_tree::lemma_fresh_holds(ordered, taken);
            assert(fresh.contains(fresh[fresh.len() - 1]));
            let k = choose|k: int| #[trigger]
                crate::room_tree::spec_is_fresh(ordered, taken, k) && ordered[k]
                    == fresh[fresh.len() - 1];
            if k < ordered.len() - 1 {
                assert(!ahead(ordered[ordered.len() - 1], ordered[k]));
            }
            assert(!ahead(item, fresh.last()));
        }
    }
}

/// RO-4. A list in the order of places: the entries `children` holds in that
/// order, and behind them the others as given.
pub(super) proof fn lemma_held_first(given: Seq<TreeRoom>, children: Seq<u64>)
    ensures
        ({
            let ahead = spec_by_place(children);
            let held = |entry: TreeRoom| children.contains(entry.room);
            let other = |entry: TreeRoom| !children.contains(entry.room);
            spec_in_order(given, ahead) == spec_in_order(given.filter(held), ahead) + given.filter(
                other,
            )
        }),
    decreases given.len(),
{
    let ahead = spec_by_place(children);
    let held = |entry: TreeRoom| children.contains(entry.room);
    let other = |entry: TreeRoom| !children.contains(entry.room);
    reveal(Seq::filter);
    if given.len() > 0 {
        let fewer = given.drop_last();
        let last = given.last();
        lemma_held_first(fewer, children);
        let before = spec_in_order(fewer.filter(held), ahead);
        let behind = fewer.filter(other);
        lemma_first_place(children, last.room);
        if held(last) {
            assert(fewer.filter(held).push(last).drop_last() =~= fewer.filter(held));
            lemma_put_before(before, behind, last, children);
        } else {
            let all = before + behind;
            if all.len() > 0 {
                lemma_first_place(children, all.last().room);
            }
            assert(all.push(last) =~= before + behind.push(last));
        }
    } else {
        assert(given.filter(held) =~= given && given.filter(other) =~= given);
        assert(spec_in_order(given, ahead) =~= given);
    }
}

/// An item goes past entries it is ahead of.
proof fn lemma_put_before(
    before: Seq<TreeRoom>,
    behind: Seq<TreeRoom>,
    item: TreeRoom,
    children: Seq<u64>,
)
    requires
        children.contains(item.room),
        forall|i: int| 0 <= i < behind.len() ==> !children.contains((#[trigger] behind[i]).room),
    ensures
        spec_put(before + behind, item, spec_by_place(children)) == spec_put(
            before,
            item,
            spec_by_place(children),
        ) + behind,
    decreases behind.len(),
{
    let ahead = spec_by_place(children);
    if behind.len() > 0 {
        let fewer = behind.drop_last();
        lemma_put_before(before, fewer, item, children);
        lemma_first_place(children, item.room);
        assert(!children.contains(behind[behind.len() - 1].room));
        lemma_first_place(children, behind.last().room);
        assert((before + behind).drop_last() =~= before + fewer);
        assert(spec_put(before + behind, item, ahead) =~= spec_put(before, item, ahead) + behind);
    } else {
        assert(before + behind =~= before);
        assert(spec_put(before, item, ahead) + behind =~= spec_put(before, item, ahead));
    }
}

} // verus!
