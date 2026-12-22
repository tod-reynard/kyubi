// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The ordered rows without quantifiers, so that Verus can compute the trees
//! of component 70's cases in values
//! ([verification.md](../../../../docs/verification.md)). Proofs only.
#[cfg(verus_only)]
use super::sorting::{lemma_in_order, lemma_in_order_of_a_map};
#[cfg(verus_only)]
use super::{
    NamedRoom, RoomOrder, spec_by_name, spec_by_place, spec_children_of, spec_in_order,
    spec_name_before, spec_ordered_rows, spec_own_rows, spec_own_walk, spec_rooms,
};
#[cfg(verus_only)]
use crate::room_tree::{
    SpaceChildren, TreeRoom, TreeRow, lemma_fresh_len, lemma_hand_fresh, lemma_hand_keys,
    lemma_hand_rows, lemma_hand_split, lemma_split_len, spec_case, spec_fresh, spec_hand_fresh,
    spec_hand_keys, spec_hand_rows, spec_hand_split, spec_hand_tree, spec_of_kind, spec_root_taken,
    spec_rows, spec_same_kids, spec_split,
};
use vstd::prelude::*;

verus! {

/// The children of a space, from lists given as pairs.
pub(super) open spec fn spec_hand_children(kids: Seq<(u64, Seq<u64>)>, space: u64) -> Seq<u64>
    decreases kids.len(),
{
    if kids.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_hand_children(kids.drop_last(), space);
        if kids.last().0 == space {
            before + kids.last().1
        } else {
            before
        }
    }
}

/// The place of the first `key` in a list, from the place `at` on.
pub(super) open spec fn spec_hand_place(children: Seq<u64>, key: u64, at: nat) -> nat
    decreases children.len() - at,
{
    if at >= children.len() || children[at as int] == key {
        at
    } else {
        spec_hand_place(children, key, at + 1)
    }
}

/// An entry put in a list in the order of a space's children.
pub(super) open spec fn spec_hand_put(
    ordered: Seq<TreeRoom>,
    item: TreeRoom,
    children: Seq<u64>,
) -> Seq<TreeRoom>
    decreases ordered.len(),
{
    if ordered.len() > 0 && spec_hand_place(children, item.room, 0) < spec_hand_place(
        children,
        ordered.last().room,
        0,
    ) {
        spec_hand_put(ordered.drop_last(), item, children).push(ordered.last())
    } else {
        ordered.push(item)
    }
}

pub(super) open spec fn spec_hand_order(entries: Seq<TreeRoom>, children: Seq<u64>) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        spec_hand_put(spec_hand_order(entries.drop_last(), children), entries.last(), children)
    }
}

/// The walk in the order of each space, with a bound on its steps.
pub(super) open spec fn spec_hand_own_walk(
    steps: nat,
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
) -> Seq<TreeRow>
    decreases steps,
{
    if steps == 0 || pending.len() == 0 {
        Seq::empty()
    } else {
        let row = pending[0];
        let rest = pending.subrange(1, pending.len() as int);
        let left = (steps - 1) as nat;
        if row.open {
            let depth = (row.depth + 1) as usize;
            let parent = Some(row.room);
            let children = spec_hand_children(kids, row.room);
            seq![row] + spec_hand_rows(
                spec_hand_order(spec_hand_split(plain, kids, row.room, true), children),
                depth,
                closed,
                parent,
            ) + spec_hand_own_walk(
                left,
                spec_hand_rows(
                    spec_hand_order(spec_hand_split(waiting, kids, row.room, true), children),
                    depth,
                    closed,
                    parent,
                ) + rest,
                spec_hand_split(waiting, kids, row.room, false),
                plain,
                kids,
                closed,
            )
        } else {
            seq![row] + spec_hand_own_walk(left, rest, waiting, plain, kids, closed)
        }
    }
}

/// The rows under `Space`, for the entries without their names.
pub(super) open spec fn spec_hand_own(
    root: Option<u64>,
    given: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let taken = match root {
        Some(space) => seq![space],
        None => seq![],
    };
    let top = match root {
        Some(space) => spec_hand_order(given, spec_hand_children(kids, space)),
        None => given,
    };
    let waiting = spec_hand_fresh(rooms, spec_hand_keys(top, taken), true);
    spec_hand_rows(spec_hand_fresh(top, taken, false), 0, closed, None) + spec_hand_own_walk(
        top.len() + rooms.len(),
        spec_hand_rows(spec_hand_fresh(top, taken, true), 0, closed, None),
        waiting,
        spec_hand_fresh(rooms, taken, false),
        kids,
        closed,
    )
}

proof fn lemma_hand_children(spaces: Seq<SpaceChildren>, kids: Seq<(u64, Seq<u64>)>, space: u64)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_children(kids, space) == spec_children_of(spaces, space),
    decreases kids.len(),
{
    if kids.len() > 0 {
        assert(kids[kids.len() - 1].0 == spaces[kids.len() - 1].space);
        lemma_hand_children(spaces.drop_last(), kids.drop_last(), space);
    }
}

proof fn lemma_hand_place(children: Seq<u64>, key: u64, at: nat)
    requires
        at <= children.len(),
    ensures
        spec_hand_place(children, key, at) == at + super::spec_first_place(
            children.skip(at as int),
            key,
        ),
    decreases children.len() - at,
{
    if at < children.len() && children[at as int] != key {
        lemma_hand_place(children, key, at + 1);
        assert(children.skip(at as int).drop_first() =~= children.skip(at as int + 1));
    }
}

proof fn lemma_hand_put(ordered: Seq<TreeRoom>, item: TreeRoom, children: Seq<u64>)
    ensures
        spec_hand_put(ordered, item, children) == super::spec_put(
            ordered,
            item,
            spec_by_place(children),
        ),
    decreases ordered.len(),
{
    if ordered.len() > 0 {
        assert(children.skip(0) =~= children);
        lemma_hand_place(children, item.room, 0);
        lemma_hand_place(children, ordered.last().room, 0);
        lemma_hand_put(ordered.drop_last(), item, children);
    }
}

proof fn lemma_hand_order(entries: Seq<TreeRoom>, children: Seq<u64>)
    ensures
        spec_hand_order(entries, children) == spec_in_order(entries, spec_by_place(children)),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_order(entries.drop_last(), children);
        lemma_hand_put(spec_hand_order(entries.drop_last(), children), entries.last(), children);
    }
}

proof fn lemma_hand_own_walk(
    steps: nat,
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
)
    requires
        spec_same_kids(spaces, kids),
        pending.len() + waiting.len() <= steps,
    ensures
        spec_hand_own_walk(steps, pending, waiting, plain, kids, closed) == spec_own_walk(
            pending,
            waiting,
            plain,
            spaces,
            closed,
        ),
    decreases steps,
{
    if pending.len() > 0 {
        let row = pending.first();
        let rest = pending.drop_first();
        let left = (steps - 1) as nat;
        if row.open {
            let depth = (row.depth + 1) as usize;
            let parent = Some(row.room);
            let children = spec_children_of(spaces, row.room);
            let some = spec_split(plain, spaces, row.room, true);
            let held = spec_split(waiting, spaces, row.room, true);
            let rooms = spec_in_order(some, spec_by_place(children));
            let subspaces = spec_in_order(held, spec_by_place(children));
            lemma_split_len(waiting, spaces, row.room);
            lemma_in_order(held, spec_by_place(children));
            lemma_hand_children(spaces, kids, row.room);
            lemma_hand_split(plain, spaces, kids, row.room, true);
            lemma_hand_split(waiting, spaces, kids, row.room, true);
            lemma_hand_split(waiting, spaces, kids, row.room, false);
            lemma_hand_order(some, children);
            lemma_hand_order(held, children);
            lemma_hand_rows(rooms, depth, closed, parent);
            lemma_hand_rows(subspaces, depth, closed, parent);
            lemma_hand_own_walk(
                left,
                spec_rows(subspaces, depth, closed, parent) + rest,
                spec_split(waiting, spaces, row.room, false),
                plain,
                spaces,
                kids,
                closed,
            );
        } else {
            lemma_hand_own_walk(left, rest, waiting, plain, spaces, kids, closed);
        }
    }
}

/// The rows under `Space`, computed.
pub(super) proof fn lemma_own_by_hand(
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_own(root, spec_rooms(top), spec_rooms(rooms), kids, closed) == spec_ordered_rows(
            RoomOrder::Space,
            root,
            top,
            rooms,
            spaces,
            closed,
        ),
{
    let taken = spec_root_taken(root);
    let list = spec_rooms(rooms);
    let own = match root {
        Some(space) => spec_in_order(
            spec_rooms(top),
            spec_by_place(spec_children_of(spaces, space)),
        ),
        None => spec_rooms(top),
    };
    if let Some(space) = root {
        lemma_hand_children(spaces, kids, space);
        lemma_hand_order(spec_rooms(top), spec_children_of(spaces, space));
    }
    let placed = spec_hand_keys(own, taken);
    lemma_hand_keys(own, taken);
    lemma_hand_fresh(own, taken, false);
    lemma_hand_fresh(own, taken, true);
    lemma_hand_fresh(list, placed, true);
    lemma_hand_fresh(list, taken, false);
    lemma_hand_rows(spec_of_kind(spec_fresh(own, taken), false), 0, closed, None);
    lemma_hand_rows(spec_of_kind(spec_fresh(own, taken), true), 0, closed, None);
    lemma_fresh_len(own, taken, true);
    lemma_fresh_len(list, placed, true);
    lemma_hand_own_walk(
        own.len() + list.len(),
        spec_rows(spec_of_kind(spec_fresh(own, taken), true), 0, closed, None),
        spec_of_kind(spec_fresh(list, placed), true),
        spec_of_kind(spec_fresh(list, taken), false),
        spaces,
        kids,
        closed,
    );
}

/// Whether a name comes before another, from the place `at` on.
pub(super) open spec fn spec_hand_before(a: Seq<u32>, b: Seq<u32>, at: nat) -> bool
    decreases b.len() - at,
{
    if at >= b.len() {
        false
    } else if at >= a.len() {
        true
    } else if a[at as int] != b[at as int] {
        a[at as int] < b[at as int]
    } else {
        spec_hand_before(a, b, at + 1)
    }
}

proof fn lemma_hand_before(a: Seq<u32>, b: Seq<u32>, at: nat)
    requires
        at <= a.len(),
        at <= b.len(),
    ensures
        spec_hand_before(a, b, at) == spec_name_before(a.skip(at as int), b.skip(at as int)),
    decreases b.len() - at,
{
    if at < a.len() && at < b.len() && a[at as int] == b[at as int] {
        lemma_hand_before(a, b, at + 1);
        assert(a.skip(at as int).drop_first() =~= a.skip(at as int + 1));
        assert(b.skip(at as int).drop_first() =~= b.skip(at as int + 1));
    }
}

/// An entry put in a list by name. An entry is a room with its name.
pub(super) open spec fn spec_hand_put_name(
    ordered: Seq<(TreeRoom, Seq<u32>)>,
    item: (TreeRoom, Seq<u32>),
) -> Seq<(TreeRoom, Seq<u32>)>
    decreases ordered.len(),
{
    if ordered.len() > 0 && spec_hand_before(item.1, ordered.last().1, 0) {
        spec_hand_put_name(ordered.drop_last(), item).push(ordered.last())
    } else {
        ordered.push(item)
    }
}

pub(super) open spec fn spec_hand_by_name(entries: Seq<(TreeRoom, Seq<u32>)>) -> Seq<
    (TreeRoom, Seq<u32>),
>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        spec_hand_put_name(spec_hand_by_name(entries.drop_last()), entries.last())
    }
}

pub(super) open spec fn spec_hand_unnamed(entries: Seq<(TreeRoom, Seq<u32>)>) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        spec_hand_unnamed(entries.drop_last()).push(entries.last().0)
    }
}

/// The entries of a list with their names as values.
pub(super) open spec fn spec_named(list: Seq<NamedRoom>) -> Seq<(TreeRoom, Seq<u32>)> {
    list.map_values(
        |entry: NamedRoom| (TreeRoom { room: entry.room, space: entry.space }, entry.name@),
    )
}

proof fn lemma_hand_put_name(ordered: Seq<(TreeRoom, Seq<u32>)>, item: (TreeRoom, Seq<u32>))
    ensures
        spec_hand_put_name(ordered, item) == super::spec_put(
            ordered,
            item,
            |a: (TreeRoom, Seq<u32>), b: (TreeRoom, Seq<u32>)| spec_name_before(a.1, b.1),
        ),
    decreases ordered.len(),
{
    if ordered.len() > 0 {
        let (one, other) = (item.1, ordered.last().1);
        assert(one.skip(0) =~= one && other.skip(0) =~= other);
        lemma_hand_before(one, other, 0);
        lemma_hand_put_name(ordered.drop_last(), item);
    }
}

proof fn lemma_hand_in_order(entries: Seq<(TreeRoom, Seq<u32>)>)
    ensures
        spec_hand_by_name(entries) == spec_in_order(
            entries,
            |a: (TreeRoom, Seq<u32>), b: (TreeRoom, Seq<u32>)| spec_name_before(a.1, b.1),
        ),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_in_order(entries.drop_last());
        lemma_hand_put_name(spec_hand_by_name(entries.drop_last()), entries.last());
    }
}

proof fn lemma_hand_unnamed(entries: Seq<(TreeRoom, Seq<u32>)>)
    ensures
        spec_hand_unnamed(entries) == entries.map_values(|entry: (TreeRoom, Seq<u32>)| entry.0),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_unnamed(entries.drop_last());
        assert(entries.map_values(|entry: (TreeRoom, Seq<u32>)| entry.0)
            =~= entries.drop_last().map_values(|entry: (TreeRoom, Seq<u32>)| entry.0).push(
            entries.last().0,
        ));
    } else {
        assert(entries.map_values(|entry: (TreeRoom, Seq<u32>)| entry.0) =~= Seq::empty());
    }
}

/// A list by name, computed.
pub(super) proof fn lemma_by_name_by_hand(list: Seq<NamedRoom>)
    ensures
        spec_hand_unnamed(spec_hand_by_name(spec_named(list))) == spec_rooms(
            spec_in_order(list, spec_by_name()),
        ),
{
    let read = |entry: NamedRoom| (TreeRoom { room: entry.room, space: entry.space }, entry.name@);
    let ahead = |a: (TreeRoom, Seq<u32>), b: (TreeRoom, Seq<u32>)| spec_name_before(a.1, b.1);
    let ordered = spec_in_order(list, spec_by_name());
    lemma_hand_in_order(spec_named(list));
    lemma_in_order_of_a_map(list, read, spec_by_name(), ahead);
    assert(spec_named(list) =~= list.map_values(read));
    lemma_hand_unnamed(ordered.map_values(read));
    assert(ordered.map_values(read).map_values(|entry: (TreeRoom, Seq<u32>)| entry.0)
        =~= spec_rooms(ordered));
}

/// The children lists of `lemma_ro_cases`.
pub(super) open spec fn spec_case_kids() -> Seq<(u64, Seq<u64>)> {
    seq![(1, seq![20, 3, 10, 2]), (10, seq![4, 5, 30]), (20, seq![40, 30, 5, 4]), (30, seq![6])]
}

pub(super) open spec fn spec_named_entry(room: u64, space: bool, name: Seq<u32>) -> (
    TreeRoom,
    Seq<u32>,
) {
    (TreeRoom { room, space }, name)
}

/// The tab of `lemma_ro_cases`.
pub(super) open spec fn spec_case_top() -> Seq<(TreeRoom, Seq<u32>)> {
    seq![
        spec_named_entry(2, false, seq![98]),
        spec_named_entry(10, true, seq![122]),
        spec_named_entry(9, false, seq![97, 98]),
        spec_named_entry(3, false, seq![97]),
        spec_named_entry(20, true, seq![121]),
    ]
}

/// The rooms of `lemma_ro_cases`.
pub(super) open spec fn spec_case_rooms() -> Seq<(TreeRoom, Seq<u32>)> {
    seq![
        spec_named_entry(5, false, seq![100]),
        spec_named_entry(2, false, seq![98]),
        spec_named_entry(40, true, seq![120]),
        spec_named_entry(10, true, seq![122]),
        spec_named_entry(9, false, seq![97, 98]),
        spec_named_entry(4, false, seq![99]),
        spec_named_entry(30, true, seq![119]),
        spec_named_entry(3, false, seq![97]),
        spec_named_entry(20, true, seq![121]),
        spec_named_entry(6, false, seq![101]),
    ]
}

/// The entries of a list without their names, computed.
pub(super) proof fn lemma_rooms_by_hand(list: Seq<NamedRoom>)
    ensures
        spec_hand_unnamed(spec_named(list)) == spec_rooms(list),
{
    lemma_hand_unnamed(spec_named(list));
    assert(spec_named(list).map_values(|entry: (TreeRoom, Seq<u32>)| entry.0) =~= spec_rooms(list));
}

/// Two spaces that list 30 and 40, for `lemma_ro5_cases_another_space_lists_them`.
pub(super) open spec fn spec_another_kids(place: int) -> Seq<(u64, Seq<u64>)> {
    if place == 0 {
        seq![(1, seq![20]), (20, seq![40, 30])]
    } else if place == 1 {
        seq![(50, seq![30, 40]), (1, seq![20]), (20, seq![40, 30])]
    } else {
        seq![(1, seq![20]), (20, seq![40, 30]), (50, seq![30, 40])]
    }
}

/// The children lists of `lemma_ro5_cases_shared_below_the_first_level`.
pub(super) open spec fn spec_shared_kids() -> Seq<(u64, Seq<u64>)> {
    seq![(1, seq![20]), (20, seq![60, 70]), (60, seq![40, 30]), (70, seq![30, 40])]
}

pub(super) open spec fn spec_space(room: u64) -> TreeRoom {
    TreeRoom { room, space: true }
}

/// The browsed tab of both cases of shared subspaces.
pub(super) open spec fn spec_one_space() -> Seq<TreeRoom> {
    seq![spec_space(20)]
}

/// The rooms of `lemma_ro5_cases_another_space_lists_them`.
pub(super) open spec fn spec_another_rooms() -> Seq<TreeRoom> {
    seq![spec_space(50), spec_space(30), spec_space(40), spec_space(20)]
}

/// The rooms of `lemma_ro5_cases_shared_below_the_first_level`.
pub(super) open spec fn spec_shared_rooms() -> Seq<TreeRoom> {
    seq![spec_space(70), spec_space(30), spec_space(60), spec_space(40), spec_space(20)]
}

/// The five trees of `lemma_ro_cases`, computed.
pub(super) proof fn lemma_values()
    ensures
        spec_hand_tree(
            Some(1),
            spec_hand_unnamed(spec_case_top()),
            spec_hand_unnamed(spec_case_rooms()),
            spec_case_kids(),
            seq![],
        ) == seq![
            spec_case(2, false, 0, false, None),
            spec_case(9, false, 0, false, None),
            spec_case(3, false, 0, false, None),
            spec_case(10, true, 0, true, None),
            spec_case(5, false, 1, false, Some(10)),
            spec_case(4, false, 1, false, Some(10)),
            spec_case(30, true, 1, true, Some(10)),
            spec_case(6, false, 2, false, Some(30)),
            spec_case(20, true, 0, true, None),
            spec_case(5, false, 1, false, Some(20)),
            spec_case(4, false, 1, false, Some(20)),
            spec_case(40, true, 1, true, Some(20)),
        ],
        spec_hand_tree(
            Some(1),
            spec_hand_unnamed(spec_hand_by_name(spec_case_top())),
            spec_hand_unnamed(spec_hand_by_name(spec_case_rooms())),
            spec_case_kids(),
            seq![],
        ) == seq![
            spec_case(3, false, 0, false, None),
            spec_case(9, false, 0, false, None),
            spec_case(2, false, 0, false, None),
            spec_case(20, true, 0, true, None),
            spec_case(4, false, 1, false, Some(20)),
            spec_case(5, false, 1, false, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
            spec_case(6, false, 2, false, Some(30)),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(10, true, 0, true, None),
            spec_case(4, false, 1, false, Some(10)),
            spec_case(5, false, 1, false, Some(10)),
        ],
        spec_hand_own(
            Some(1),
            spec_hand_unnamed(spec_case_top()),
            spec_hand_unnamed(spec_case_rooms()),
            spec_case_kids(),
            seq![],
        ) == seq![
            spec_case(3, false, 0, false, None),
            spec_case(2, false, 0, false, None),
            spec_case(9, false, 0, false, None),
            spec_case(20, true, 0, true, None),
            spec_case(5, false, 1, false, Some(20)),
            spec_case(4, false, 1, false, Some(20)),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
            spec_case(6, false, 2, false, Some(30)),
            spec_case(10, true, 0, true, None),
            spec_case(4, false, 1, false, Some(10)),
            spec_case(5, false, 1, false, Some(10)),
        ],
        spec_hand_own(
            Some(1),
            spec_hand_unnamed(spec_case_top()),
            spec_hand_unnamed(spec_case_rooms()),
            spec_case_kids(),
            seq![10],
        ) == seq![
            spec_case(3, false, 0, false, None),
            spec_case(2, false, 0, false, None),
            spec_case(9, false, 0, false, None),
            spec_case(20, true, 0, true, None),
            spec_case(5, false, 1, false, Some(20)),
            spec_case(4, false, 1, false, Some(20)),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
            spec_case(6, false, 2, false, Some(30)),
            spec_case(10, true, 0, false, None),
        ],
        spec_hand_own(
            None,
            spec_hand_unnamed(spec_case_top()),
            spec_hand_unnamed(spec_case_rooms()),
            spec_case_kids(),
            seq![],
        ) == seq![
            spec_case(2, false, 0, false, None),
            spec_case(9, false, 0, false, None),
            spec_case(3, false, 0, false, None),
            spec_case(10, true, 0, true, None),
            spec_case(4, false, 1, false, Some(10)),
            spec_case(5, false, 1, false, Some(10)),
            spec_case(30, true, 1, true, Some(10)),
            spec_case(6, false, 2, false, Some(30)),
            spec_case(20, true, 0, true, None),
            spec_case(5, false, 1, false, Some(20)),
            spec_case(4, false, 1, false, Some(20)),
            spec_case(40, true, 1, true, Some(20)),
        ],
{
    assert(spec_hand_tree(
        Some(1),
        spec_hand_unnamed(spec_case_top()),
        spec_hand_unnamed(spec_case_rooms()),
        spec_case_kids(),
        seq![],
    ) == seq![
        spec_case(2, false, 0, false, None),
        spec_case(9, false, 0, false, None),
        spec_case(3, false, 0, false, None),
        spec_case(10, true, 0, true, None),
        spec_case(5, false, 1, false, Some(10)),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(6, false, 2, false, Some(30)),
        spec_case(20, true, 0, true, None),
        spec_case(5, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
        spec_case(40, true, 1, true, Some(20)),
    ]) by (compute_only);
    assert(spec_hand_tree(
        Some(1),
        spec_hand_unnamed(spec_hand_by_name(spec_case_top())),
        spec_hand_unnamed(spec_hand_by_name(spec_case_rooms())),
        spec_case_kids(),
        seq![],
    ) == seq![
        spec_case(3, false, 0, false, None),
        spec_case(9, false, 0, false, None),
        spec_case(2, false, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(4, false, 1, false, Some(20)),
        spec_case(5, false, 1, false, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
        spec_case(6, false, 2, false, Some(30)),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(10, true, 0, true, None),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(5, false, 1, false, Some(10)),
    ]) by (compute_only);
    assert(spec_hand_own(
        Some(1),
        spec_hand_unnamed(spec_case_top()),
        spec_hand_unnamed(spec_case_rooms()),
        spec_case_kids(),
        seq![],
    ) == seq![
        spec_case(3, false, 0, false, None),
        spec_case(2, false, 0, false, None),
        spec_case(9, false, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(5, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
        spec_case(6, false, 2, false, Some(30)),
        spec_case(10, true, 0, true, None),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(5, false, 1, false, Some(10)),
    ]) by (compute_only);
    assert(spec_hand_own(
        Some(1),
        spec_hand_unnamed(spec_case_top()),
        spec_hand_unnamed(spec_case_rooms()),
        spec_case_kids(),
        seq![10],
    ) == seq![
        spec_case(3, false, 0, false, None),
        spec_case(2, false, 0, false, None),
        spec_case(9, false, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(5, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
        spec_case(6, false, 2, false, Some(30)),
        spec_case(10, true, 0, false, None),
    ]) by (compute_only);
    assert(spec_hand_own(
        None,
        spec_hand_unnamed(spec_case_top()),
        spec_hand_unnamed(spec_case_rooms()),
        spec_case_kids(),
        seq![],
    ) == seq![
        spec_case(2, false, 0, false, None),
        spec_case(9, false, 0, false, None),
        spec_case(3, false, 0, false, None),
        spec_case(10, true, 0, true, None),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(5, false, 1, false, Some(10)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(6, false, 2, false, Some(30)),
        spec_case(20, true, 0, true, None),
        spec_case(5, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
        spec_case(40, true, 1, true, Some(20)),
    ]) by (compute_only);
}

/// The three trees of `lemma_ro5_cases_another_space_lists_them`, computed.
pub(super) proof fn lemma_another_values()
    ensures
        spec_hand_own(Some(1), spec_one_space(), spec_another_rooms(), spec_another_kids(0), seq![])
            == seq![
            spec_case(20, true, 0, true, None),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
        ],
        spec_hand_own(Some(1), spec_one_space(), spec_another_rooms(), spec_another_kids(1), seq![])
            == seq![
            spec_case(20, true, 0, true, None),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
        ],
        spec_hand_own(Some(1), spec_one_space(), spec_another_rooms(), spec_another_kids(2), seq![])
            == seq![
            spec_case(20, true, 0, true, None),
            spec_case(40, true, 1, true, Some(20)),
            spec_case(30, true, 1, true, Some(20)),
        ],
{
    assert(spec_hand_own(
        Some(1),
        spec_one_space(),
        spec_another_rooms(),
        spec_another_kids(0),
        seq![],
    ) == seq![
        spec_case(20, true, 0, true, None),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
    ]) by (compute_only);
    assert(spec_hand_own(
        Some(1),
        spec_one_space(),
        spec_another_rooms(),
        spec_another_kids(1),
        seq![],
    ) == seq![
        spec_case(20, true, 0, true, None),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
    ]) by (compute_only);
    assert(spec_hand_own(
        Some(1),
        spec_one_space(),
        spec_another_rooms(),
        spec_another_kids(2),
        seq![],
    ) == seq![
        spec_case(20, true, 0, true, None),
        spec_case(40, true, 1, true, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
    ]) by (compute_only);
}

/// The two trees of `lemma_ro5_cases_shared_below_the_first_level`, computed.
pub(super) proof fn lemma_shared_values()
    ensures
        spec_hand_own(Some(1), spec_one_space(), spec_shared_rooms(), spec_shared_kids(), seq![])
            == seq![
            spec_case(20, true, 0, true, None),
            spec_case(60, true, 1, true, Some(20)),
            spec_case(40, true, 2, true, Some(60)),
            spec_case(30, true, 2, true, Some(60)),
            spec_case(70, true, 1, true, Some(20)),
        ],
        spec_hand_own(Some(1), spec_one_space(), spec_shared_rooms(), spec_shared_kids(), seq![60])
            == seq![
            spec_case(20, true, 0, true, None),
            spec_case(60, true, 1, false, Some(20)),
            spec_case(70, true, 1, true, Some(20)),
            spec_case(30, true, 2, true, Some(70)),
            spec_case(40, true, 2, true, Some(70)),
        ],
{
    assert(spec_hand_own(Some(1), spec_one_space(), spec_shared_rooms(), spec_shared_kids(), seq![])
        == seq![
        spec_case(20, true, 0, true, None),
        spec_case(60, true, 1, true, Some(20)),
        spec_case(40, true, 2, true, Some(60)),
        spec_case(30, true, 2, true, Some(60)),
        spec_case(70, true, 1, true, Some(20)),
    ]) by (compute_only);
    assert(spec_hand_own(
        Some(1),
        spec_one_space(),
        spec_shared_rooms(),
        spec_shared_kids(),
        seq![60],
    ) == seq![
        spec_case(20, true, 0, true, None),
        spec_case(60, true, 1, false, Some(20)),
        spec_case(70, true, 1, true, Some(20)),
        spec_case(30, true, 2, true, Some(70)),
        spec_case(40, true, 2, true, Some(70)),
    ]) by (compute_only);
}

} // verus!
