// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a space's children lists hold and in which order (component 70 of
//! [verification.md](../../../../docs/verification.md), RO-4 and RO-5), and
//! what of a list of entries does not depend on its order. Proofs only.
#[cfg(verus_only)]
use super::sorting::{
    lemma_by_place_orders, lemma_first_place, lemma_held_first, lemma_in_order, spec_strict,
};
#[cfg(verus_only)]
use super::{
    spec_by_place, spec_child_first, spec_children_of, spec_first_place, spec_in_order,
    spec_listed_at,
};
#[cfg(verus_only)]
use crate::room_tree::{
    SpaceChildren, TreeRoom, TreeRow, lemma_filter_all_or_none, lemma_filters_agree,
    lemma_split_holds, lemma_split_is_a_filter, spec_child, spec_has, spec_once, spec_ready,
    spec_side, spec_split,
};
use vstd::prelude::*;

verus! {

/// Where the list of entry `i` of `spaces` begins in its space's children.
spec fn spec_begins(spaces: Seq<SpaceChildren>, space: u64, i: int) -> int {
    spec_children_of(spaces.take(i), space).len() as int
}

/// The children of a space, entry by entry.
proof fn lemma_begins(spaces: Seq<SpaceChildren>, space: u64, i: int)
    requires
        0 <= i < spaces.len(),
        spaces[i].space == space,
    ensures
        0 <= spec_begins(spaces, space, i),
        spec_begins(spaces, space, i) + spaces[i].children@.len() <= spec_children_of(
            spaces,
            space,
        ).len(),
        forall|j: int|
            i < j < spaces.len() ==> spec_begins(spaces, space, i) + spaces[i].children@.len()
                <= #[trigger] spec_begins(spaces, space, j),
        forall|x: int|
            0 <= x < spaces[i].children@.len() ==> #[trigger] spec_children_of(
                spaces,
                space,
            )[spec_begins(spaces, space, i) + x] == spaces[i].children@[x],
    decreases spaces.len(),
{
    let fewer = spaces.drop_last();
    let all = spec_children_of(spaces, space);
    let begins = spec_begins(spaces, space, i);
    if i < fewer.len() {
        lemma_begins(fewer, space, i);
        assert(fewer.take(i) =~= spaces.take(i));
        assert forall|j: int| i < j < spaces.len() implies begins + spaces[i].children@.len()
            <= #[trigger] spec_begins(spaces, space, j) by {
            if j < fewer.len() {
                assert(fewer.take(j) =~= spaces.take(j));
                assert(spec_begins(fewer, space, j) == spec_begins(spaces, space, j));
            } else {
                assert(spaces.take(j) =~= fewer);
            }
        }
        assert forall|x: int| 0 <= x < spaces[i].children@.len() implies #[trigger] all[begins + x]
            == spaces[i].children@[x] by {
            assert(spec_children_of(fewer, space)[begins + x] == fewer[i].children@[x]);
        }
    } else {
        assert(spaces.take(i) =~= fewer);
    }
}

/// Which entry a place in a space's children is of.
proof fn lemma_place_of(spaces: Seq<SpaceChildren>, space: u64, place: int) -> (at: (int, int))
    requires
        0 <= place < spec_children_of(spaces, space).len(),
    ensures
        0 <= at.0 < spaces.len(),
        spaces[at.0].space == space,
        0 <= at.1 < spaces[at.0].children@.len(),
        spec_begins(spaces, space, at.0) + at.1 == place,
        spaces[at.0].children@[at.1] == spec_children_of(spaces, space)[place],
    decreases spaces.len(),
{
    let fewer = spaces.drop_last();
    let before = spec_children_of(fewer, space);
    if place < before.len() {
        let at = lemma_place_of(fewer, space, place);
        assert(fewer.take(at.0) =~= spaces.take(at.0));
        at
    } else {
        assert(spaces.take(spaces.len() - 1) =~= fewer);
        (spaces.len() - 1, place - before.len())
    }
}

/// RO-4 and RO-5. A space's children are what `spec_child` says.
pub(super) proof fn lemma_child_is_listed(spaces: Seq<SpaceChildren>, space: u64, room: u64)
    ensures
        spec_child(spaces, space, room) <==> spec_children_of(spaces, space).contains(room),
{
    let children = spec_children_of(spaces, space);
    crate::room_tree::lemma_child_parts(spaces, space, room);
    if spec_child(spaces, space, room) {
        let i = choose|i: int|
            0 <= i < spaces.len() && (#[trigger] spaces[i]).space == space
                && spaces[i].children@.contains(room);
        let x = choose|x: int| 0 <= x < spaces[i].children@.len() && spaces[i].children@[x] == room;
        lemma_begins(spaces, space, i);
        assert(children[spec_begins(spaces, space, i) + x] == room);
    }
    if children.contains(room) {
        let place = choose|place: int| 0 <= place < children.len() && children[place] == room;
        let at = lemma_place_of(spaces, space, place);
        assert(spaces[at.0].children@.contains(room));
    }
}

/// RO-4 and RO-5. A lower first place in a space's children, said of the
/// entries of `spaces` and the places in their lists.
pub(super) proof fn lemma_child_first(spaces: Seq<SpaceChildren>, space: u64, one: u64, other: u64)
    requires
        ({
            let children = spec_children_of(spaces, space);
            spec_first_place(children, one) < spec_first_place(children, other)
        }),
    ensures
        spec_child_first(spaces, space, one, other),
{
    let children = spec_children_of(spaces, space);
    lemma_first_place(children, one);
    lemma_first_place(children, other);
    let place = spec_first_place(children, one) as int;
    let (i, x) = lemma_place_of(spaces, space, place);
    assert(spec_listed_at(spaces, i, x, one));
    assert forall|j: int, y: int| #[trigger]
        spec_listed_at(spaces, j, y, other) && spaces[j].space == space implies i < j || (i == j
        && x < y) by {
        lemma_begins(spaces, space, i);
        lemma_begins(spaces, space, j);
        let there = spec_begins(spaces, space, j) + y;
        assert(children[there] == other);
        assert(place < there);
        if j < i {
            assert(spec_begins(spaces, space, j) + spaces[j].children@.len() <= spec_begins(
                spaces,
                space,
                i,
            ));
        }
    }
}

/// Two lists with the same entries, each as often.
proof fn lemma_same_contains<A>(one: Seq<A>, other: Seq<A>, item: A)
    requires
        one.to_multiset() == other.to_multiset(),
    ensures
        one.contains(item) <==> other.contains(item),
        one.len() == other.len(),
{
    vstd::seq_lib::to_multiset_contains(one, item);
    vstd::seq_lib::to_multiset_contains(other, item);
    vstd::seq_lib::to_multiset_len(one);
    vstd::seq_lib::to_multiset_len(other);
}

pub(super) proof fn lemma_same_entries<A>(one: Seq<A>, other: Seq<A>)
    requires
        one.to_multiset() == other.to_multiset(),
    ensures
        one.len() == other.len(),
        forall|item: A| #[trigger] one.contains(item) <==> other.contains(item),
        one.no_duplicates() ==> other.no_duplicates(),
{
    vstd::seq_lib::to_multiset_len(one);
    vstd::seq_lib::to_multiset_len(other);
    assert forall|item: A| #[trigger] one.contains(item) <==> other.contains(item) by {
        lemma_same_contains(one, other, item);
    }
    if one.no_duplicates() {
        one.lemma_multiset_has_no_duplicates();
        other.lemma_multiset_has_no_duplicates_conv();
    }
}

/// Which keys a list has is in its entries, whatever their order.
pub(super) proof fn lemma_same_has(one: Seq<TreeRoom>, other: Seq<TreeRoom>, key: u64)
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

/// A list in another order names each key once where the list does.
pub(super) proof fn lemma_same_once(one: Seq<TreeRoom>, other: Seq<TreeRoom>)
    requires
        one.to_multiset() == other.to_multiset(),
        spec_once(one),
    ensures
        spec_once(other),
{
    assert(one.no_duplicates()) by {
        assert forall|i: int, j: int|
            0 <= i < one.len() && 0 <= j < one.len() && i != j implies one[i] != one[j] by {
            if i < j {
                assert(one[i].room != one[j].room);
            } else {
                assert(one[j].room != one[i].room);
            }
        }
    }
    lemma_same_entries(one, other);
    assert forall|i: int, j: int| 0 <= i < j < other.len() implies (#[trigger] other[i]).room != (
    #[trigger] other[j]).room by {
        assert(other.contains(other[i]) && other.contains(other[j]));
        assert(one.contains(other[i]) && one.contains(other[j]));
        let k = choose|k: int| 0 <= k < one.len() && one[k] == other[i];
        let l = choose|l: int| 0 <= l < one.len() && one[l] == other[j];
        assert(other[i] != other[j]);
        if k < l {
            assert(one[k].room != one[l].room);
        } else if l < k {
            assert(one[l].room != one[k].room);
        }
    }
}

/// RO-4 and RO-5. Entries that a space's children list holds, once each, are
/// strictly in its order when they are in its order.
pub(super) proof fn lemma_listed_strictly(
    entries: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
)
    requires
        spec_once(entries),
        forall|entry: TreeRoom| #[trigger]
            entries.contains(entry) ==> spec_child(spaces, space, entry.room),
    ensures
        ({
            let ahead = spec_by_place(spec_children_of(spaces, space));
            spec_strict(spec_in_order(entries, ahead), ahead)
        }),
{
    let children = spec_children_of(spaces, space);
    assert forall|entry: TreeRoom| #[trigger] entries.contains(entry) implies children.contains(
        entry.room,
    ) by {
        lemma_child_is_listed(spaces, space, entry.room);
    }
    lemma_places_strictly(entries, children);
}

/// The same for a list of keys.
pub(super) proof fn lemma_places_strictly(entries: Seq<TreeRoom>, children: Seq<u64>)
    requires
        spec_once(entries),
        forall|entry: TreeRoom| #[trigger]
            entries.contains(entry) ==> children.contains(entry.room),
    ensures
        spec_strict(spec_in_order(entries, spec_by_place(children)), spec_by_place(children)),
{
    let ahead = spec_by_place(children);
    let ordered = spec_in_order(entries, ahead);
    lemma_in_order(entries, ahead);
    lemma_by_place_orders(children);
    lemma_same_once(entries, ordered);
    assert forall|i: int, j: int| 0 <= i < j < ordered.len() implies ahead(
        #[trigger] ordered[i],
        #[trigger] ordered[j],
    ) by {
        assert(ordered.contains(ordered[i]) && ordered.contains(ordered[j]));
        assert(entries.contains(ordered[i]) && entries.contains(ordered[j]));
        lemma_first_place(children, ordered[i].room);
        lemma_first_place(children, ordered[j].room);
        assert(ordered[i].room != ordered[j].room);
        assert(!ahead(ordered[j], ordered[i]));
    }
}

/// RO-4. A list in a space's order: the entries it holds, and the others.
pub(super) proof fn lemma_held_then_others(
    list: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
)
    ensures
        ({
            let ahead = spec_by_place(spec_children_of(spaces, space));
            spec_in_order(list, ahead) == spec_in_order(
                spec_split(list, spaces, space, true),
                ahead,
            ) + spec_split(list, spaces, space, false)
        }),
{
    let children = spec_children_of(spaces, space);
    let held = |entry: TreeRoom| children.contains(entry.room);
    let other = |entry: TreeRoom| !children.contains(entry.room);
    lemma_held_first(list, children);
    lemma_split_is_a_filter(list, spaces, space, true);
    lemma_split_is_a_filter(list, spaces, space, false);
    assert forall|i: int| 0 <= i < list.len() implies held(#[trigger] list[i]) == spec_side(
        spaces,
        space,
        true,
    )(list[i]) && other(list[i]) == spec_side(spaces, space, false)(list[i]) by {
        lemma_child_is_listed(spaces, space, list[i].room);
    }
    lemma_filters_agree(list, held, spec_side(spaces, space, true));
    lemma_filters_agree(list, other, spec_side(spaces, space, false));
}

/// What a space holds behind each other with what it does not hold, split.
pub(super) proof fn lemma_split_of_parts(
    held: Seq<TreeRoom>,
    others: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
)
    requires
        forall|i: int| 0 <= i < held.len() ==> spec_child(spaces, space, (#[trigger] held[i]).room),
        forall|i: int|
            0 <= i < others.len() ==> !spec_child(spaces, space, (#[trigger] others[i]).room),
    ensures
        spec_split(held + others, spaces, space, true) == held,
        spec_split(held + others, spaces, space, false) == others,
{
    let yes = spec_side(spaces, space, true);
    let no = spec_side(spaces, space, false);
    lemma_split_is_a_filter(held + others, spaces, space, true);
    lemma_split_is_a_filter(held + others, spaces, space, false);
    Seq::filter_distributes_over_add(held, others, yes);
    Seq::filter_distributes_over_add(held, others, no);
    lemma_filter_all_or_none(held, yes);
    lemma_filter_all_or_none(held, no);
    lemma_filter_all_or_none(others, yes);
    lemma_filter_all_or_none(others, no);
    assert(held + Seq::<TreeRoom>::empty() =~= held);
    assert(Seq::<TreeRoom>::empty() + others =~= others);
}

/// Every entry of a list is on one side of a split, as often as it is there.
pub(super) proof fn lemma_split_multiset(
    list: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
)
    ensures
        list.to_multiset() == spec_split(list, spaces, space, true).to_multiset().add(
            spec_split(list, spaces, space, false).to_multiset(),
        ),
    decreases list.len(),
{
    broadcast use vstd::multiset::group_multiset_axioms;

    if list.len() > 0 {
        let fewer = list.drop_last();
        let last = list.last();
        lemma_split_multiset(fewer, spaces, space);
        assert(fewer.push(last) =~= list);
        vstd::seq_lib::to_multiset_build(fewer, last);
        vstd::seq_lib::to_multiset_build(spec_split(fewer, spaces, space, true), last);
        vstd::seq_lib::to_multiset_build(spec_split(fewer, spaces, space, false), last);
        assert(list.to_multiset() =~= spec_split(list, spaces, space, true).to_multiset().add(
            spec_split(list, spaces, space, false).to_multiset(),
        ));
    } else {
        assert(list =~= Seq::empty());
        vstd::seq_lib::to_multiset_len(list);
        vstd::multiset::lemma_multiset_empty_len(list.to_multiset());
        assert(list.to_multiset() =~= list.to_multiset().add(list.to_multiset()));
    }
}

/// The walk is ready whatever the order of the waiting spaces.
pub(super) proof fn lemma_ready_in_another_order(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    another: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        waiting.to_multiset() == another.to_multiset(),
    ensures
        spec_ready(pending, another, plain, closed, room_for),
{
    lemma_same_entries(waiting, another);
    lemma_same_once(waiting, another);
    assert forall|key: u64| spec_has(another, key) == #[trigger] spec_has(waiting, key) by {
        lemma_same_has(waiting, another, key);
    }
    assert forall|i: int| 0 <= i < another.len() implies (#[trigger] another[i]).space && !spec_has(
        plain,
        another[i].room,
    ) by {
        assert(another.contains(another[i]));
        assert(waiting.contains(another[i]));
        let k = choose|k: int| 0 <= k < waiting.len() && waiting[k] == another[i];
        assert(waiting[k].space && !spec_has(plain, waiting[k].room));
    }
}

} // verus!
