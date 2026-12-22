// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What relates the ordered rows to component 41's tree (component 70 of
//! [verification.md](../../../../docs/verification.md), RO-1, RO-4 and
//! RO-5): the walk in the order of each space draws the tree of the same
//! entries listed in another order, but for plain rooms side by side. Proofs
//! only.
#[cfg(verus_only)]
use super::listed::{
    lemma_child_first, lemma_child_is_listed, lemma_listed_strictly, lemma_places_strictly,
    lemma_same_entries, lemma_same_has, lemma_same_once, lemma_split_of_parts,
};
#[cfg(verus_only)]
use super::sorting::{
    lemma_first_as_given, lemma_first_place, lemma_in_order, lemma_in_order_already,
    lemma_in_order_of_a_map, lemma_in_order_of_fresh, lemma_in_order_of_kind, lemma_one_order,
    spec_first_of, spec_sorted, spec_strict,
};
#[cfg(verus_only)]
use super::walk::{lemma_own_step, spec_own_now, spec_placed_first};
#[cfg(verus_only)]
use super::{
    NamedRoom, spec_by_place, spec_child_first, spec_children_of, spec_first_place,
    spec_has_plain_row, spec_has_row, spec_in_order, spec_own_rows, spec_own_walk, spec_rooms,
};
#[cfg(verus_only)]
use crate::room_tree::{
    SpaceChildren, TreeRoom, TreeRow, lemma_first_rows, lemma_next_step, lemma_ready_at_first,
    lemma_row_parts, lemma_split_holds, lemma_split_len, lemma_tree_contract, lemma_tree_once,
    lemma_tree_parts, lemma_tree_under, lemma_walk_of_nothing, lemma_walk_order, lemma_walk_rows,
    lemma_walk_step, spec_account_plain, spec_child, spec_drawn_now, spec_first_rows,
    spec_first_spaces, spec_first_waiting, spec_fresh, spec_has, spec_listed_first, spec_of_kind,
    spec_once, spec_placed, spec_ready, spec_root_taken, spec_row, spec_rows, spec_side_by_side,
    spec_split, spec_stands_under, spec_still_waiting, spec_tree_rows, spec_walk,
};
use vstd::prelude::*;

verus! {

/// RO-1. What an order may change of a tree: the rows are the tree's, each
/// as often, and stand where the tree has them but for plain rooms below
/// depth 0, at whose places other plain rooms of the same parent may stand.
pub(super) open spec fn spec_alike(rows: Seq<TreeRow>, tree: Seq<TreeRow>) -> bool {
    &&& rows.to_multiset() == tree.to_multiset()
    &&& rows.len() == tree.len()
    &&& forall|k: int|
        0 <= k < rows.len() ==> {
            &&& (#[trigger] rows[k]).space == tree[k].space
            &&& rows[k].depth == tree[k].depth
            &&& rows[k].parent == tree[k].parent
            &&& rows[k].space || rows[k].depth == 0 ==> rows[k] == tree[k]
        }
}

proof fn lemma_alike_behind(
    one: Seq<TreeRow>,
    first: Seq<TreeRow>,
    other: Seq<TreeRow>,
    second: Seq<TreeRow>,
)
    requires
        spec_alike(one, first),
        spec_alike(other, second),
    ensures
        spec_alike(one + other, first + second),
{
    vstd::seq_lib::lemma_multiset_commutative(one, other);
    vstd::seq_lib::lemma_multiset_commutative(first, second);
    let rows = one + other;
    let tree = first + second;
    assert forall|k: int| 0 <= k < rows.len() implies {
        &&& (#[trigger] rows[k]).space == tree[k].space
        &&& rows[k].depth == tree[k].depth
        &&& rows[k].parent == tree[k].parent
        &&& rows[k].space || rows[k].depth == 0 ==> rows[k] == tree[k]
    } by {
        if k < one.len() {
            assert(rows[k] == one[k] && tree[k] == first[k]);
        } else {
            assert(rows[k] == other[k - one.len()] && tree[k] == second[k - one.len()]);
        }
    }
}

/// The rows of plain rooms side by side, in the order of a list of keys.
proof fn lemma_plain_rows_alike(
    entries: Seq<TreeRoom>,
    children: Seq<u64>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
)
    requires
        forall|i: int| 0 <= i < entries.len() ==> !(#[trigger] entries[i]).space,
        entries.len() > 0 ==> depth > 0,
    ensures
        spec_alike(
            spec_rows(spec_in_order(entries, spec_by_place(children)), depth, closed, parent),
            spec_rows(entries, depth, closed, parent),
        ),
{
    let ahead = spec_by_place(children);
    let ordered = spec_in_order(entries, ahead);
    let read = |entry: TreeRoom| spec_row(entry, depth, closed, parent);
    let by_row = |a: TreeRow, b: TreeRow|
        spec_first_place(children, a.room) < spec_first_place(children, b.room);
    let rows = spec_rows(ordered, depth, closed, parent);
    let tree = spec_rows(entries, depth, closed, parent);
    assert forall|a: TreeRoom, b: TreeRoom| #[trigger] ahead(a, b) == by_row(read(a), read(b)) by {
        lemma_row_parts(a, depth, closed, parent);
        lemma_row_parts(b, depth, closed, parent);
    }
    lemma_in_order_of_a_map(entries, read, ahead, by_row);
    assert(tree =~= entries.map_values(read));
    assert(rows =~= ordered.map_values(read));
    lemma_in_order(tree, by_row);
    lemma_in_order(entries, ahead);
    assert forall|k: int| 0 <= k < rows.len() implies {
        &&& !(#[trigger] rows[k]).space
        &&& !tree[k].space
        &&& rows[k].depth == depth
        &&& tree[k].depth == depth
        &&& rows[k].parent == parent
        &&& tree[k].parent == parent
    } by {
        assert(ordered.contains(ordered[k]));
        assert(entries.contains(ordered[k]));
        lemma_row_parts(ordered[k], depth, closed, parent);
        lemma_row_parts(entries[k], depth, closed, parent);
        assert(!entries[k].space);
    }
}

/// RO-1. The walk in the order of each space is component 41's for the
/// waiting spaces in the order in which it places them.
proof fn lemma_own_walk_alike(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
) -> (order: Seq<TreeRoom>)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
    ensures
        order.to_multiset() == waiting.to_multiset(),
        spec_alike(
            spec_own_walk(pending, waiting, plain, spaces, closed),
            spec_walk(pending, order, plain, spaces, closed),
        ),
    decreases pending.len() + waiting.len(),
{
    if pending.len() == 0 {
        assert(pending =~= Seq::empty());
        lemma_walk_of_nothing(waiting, plain, spaces, closed);
        waiting
    } else {
        let row = pending.first();
        let first = spec_placed_first(pending, waiting, spaces);
        let next = spec_placed(pending, first, spaces, closed) + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        lemma_own_step(pending, waiting, plain, spaces, closed, room_for);
        let rest = lemma_own_walk_alike(next, still, plain, spaces, closed, room_for);
        let now = spec_own_now(pending, plain, spaces, closed);
        let drawn = spec_drawn_now(pending, plain, spaces, closed);
        let order = if row.open {
            let children = spec_children_of(spaces, row.room);
            let held = spec_split(first, spaces, row.room, true);
            let some = spec_split(plain, spaces, row.room, true);
            let depth = (row.depth + 1) as usize;
            let order = held + rest;
            lemma_split_holds(first, spaces, row.room, true);
            lemma_split_holds(waiting, spaces, row.room, false);
            lemma_same_entries(rest, still);
            assert forall|i: int| 0 <= i < held.len() implies spec_child(
                spaces,
                row.room,
                (#[trigger] held[i]).room,
            ) by {
                assert(held.contains(held[i]));
            }
            assert forall|i: int| 0 <= i < rest.len() implies !spec_child(
                spaces,
                row.room,
                (#[trigger] rest[i]).room,
            ) by {
                assert(rest.contains(rest[i]));
                assert(still.contains(rest[i]));
            }
            lemma_split_of_parts(held, rest, spaces, row.room);
            vstd::seq_lib::lemma_multiset_commutative(held, rest);
            vstd::seq_lib::lemma_multiset_commutative(held, still);
            lemma_split_holds(plain, spaces, row.room, true);
            assert(row == pending[0]);
            assert forall|i: int| 0 <= i < some.len() implies !(#[trigger] some[i]).space by {
                assert(some.contains(some[i]));
                let k = choose|k: int| 0 <= k < plain.len() && plain[k] == some[i];
                assert(!plain[k].space);
            }
            lemma_plain_rows_alike(some, children, depth, closed, Some(row.room));
            lemma_alike_behind(
                seq![row],
                seq![row],
                spec_rows(
                    spec_in_order(some, spec_by_place(children)),
                    depth,
                    closed,
                    Some(row.room),
                ),
                spec_rows(some, depth, closed, Some(row.room)),
            );
            order
        } else {
            rest
        };
        lemma_walk_step(pending, order, plain, spaces, closed);
        assert(spec_placed(pending, order, spaces, closed) == spec_placed(
            pending,
            first,
            spaces,
            closed,
        ));
        assert(spec_still_waiting(pending, order, spaces) == rest);
        lemma_alike_behind(
            now,
            drawn,
            spec_own_walk(next, still, plain, spaces, closed),
            spec_walk(next, rest, plain, spaces, closed),
        );
        order
    }
}

/// RO-1. The tree in the order of each space is component 41's tree of the
/// account's rooms with the keys answered first, in their order.
pub(super) proof fn lemma_own_tree(
    root: Option<u64>,
    own: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> (keys: Seq<u64>)
    requires
        rooms.len() <= usize::MAX,
    ensures
        spec_alike(
            spec_own_rows(root, own, rooms, spaces, closed),
            spec_tree_rows(root, own, spec_in_order(rooms, spec_by_place(keys)), spaces, closed),
        ),
{
    let pending = spec_first_spaces(root, own, closed);
    let waiting = spec_first_waiting(root, own, rooms);
    let plain = spec_account_plain(root, rooms);
    let taken = spec_root_taken(root);
    let placed = taken + own.map_values(|entry: TreeRoom| entry.room);
    lemma_ready_at_first(root, own, rooms, closed);
    let order = lemma_own_walk_alike(pending, waiting, plain, spaces, closed, waiting.len() as int);
    let keys = order.map_values(|entry: TreeRoom| entry.room);
    let ahead = spec_by_place(keys);
    let again = spec_in_order(rooms, ahead);
    lemma_same_entries(order, waiting);
    lemma_same_once(waiting, order);
    // The spaces that wait come in the order the walk placed them in.
    lemma_in_order_of_fresh(rooms, keys, placed);
    lemma_in_order_of_kind(spec_fresh(rooms, placed), keys, true);
    assert(spec_first_waiting(root, own, again) == spec_in_order(waiting, ahead));
    assert forall|entry: TreeRoom| #[trigger] waiting.contains(entry) implies keys.contains(
        entry.room,
    ) by {
        assert(order.contains(entry));
        let i = choose|i: int| 0 <= i < order.len() && order[i] == entry;
        assert(keys[i] == entry.room);
    }
    lemma_places_strictly(waiting, keys);
    lemma_in_order(waiting, ahead);
    super::sorting::lemma_by_place_orders(keys);
    assert(spec_strict(order, ahead)) by {
        assert forall|i: int| 0 <= i < order.len() implies spec_first_place(
            keys,
            (#[trigger] order[i]).room,
        ) == i by {
            let room = order[i].room;
            lemma_first_place(keys, room);
            assert(keys[i] == room);
            assert(keys.contains(room));
            let place = spec_first_place(keys, room) as int;
            assert(order[place].room == room);
            if place < i {
                assert(order[place].room != order[i].room);
            } else if i < place {
                assert(keys[i] != room);
            }
        }
    }
    assert forall|entry: TreeRoom| #[trigger]
        order.contains(entry) <==> spec_in_order(waiting, ahead).contains(entry) by {}
    lemma_one_order(order, spec_in_order(waiting, ahead), ahead);
    // None of the plain rooms is among the keys, so they stay as they are.
    lemma_in_order_of_fresh(rooms, keys, taken);
    lemma_in_order_of_kind(spec_fresh(rooms, taken), keys, false);
    assert(spec_account_plain(root, again) == spec_in_order(plain, ahead));
    assert forall|i: int| 0 <= i < plain.len() implies spec_first_place(
        keys,
        (#[trigger] plain[i]).room,
    ) == keys.len() by {
        lemma_first_place(keys, plain[i].room);
        if keys.contains(plain[i].room) {
            let k = choose|k: int| 0 <= k < keys.len() && keys[k] == plain[i].room;
            assert(order.contains(order[k]));
            assert(waiting.contains(order[k]));
            let l = choose|l: int| 0 <= l < waiting.len() && waiting[l] == order[k];
            assert(!spec_has(plain, waiting[l].room));
        }
    }
    assert(spec_sorted(plain, ahead));
    lemma_in_order_already(plain, ahead);
    lemma_tree_parts(root, own, again, spaces, closed);
    let first = spec_first_rows(root, own, closed);
    lemma_alike_behind(
        first,
        first,
        spec_own_walk(pending, waiting, plain, spaces, closed),
        spec_walk(pending, order, plain, spaces, closed),
    );
    keys
}

/// RO-4 and RO-5. A step's rows under an open space are strictly in that
/// space's order.
proof fn lemma_step_in_order(
    entries: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
    depth: usize,
    closed: Seq<u64>,
    i: int,
    j: int,
)
    requires
        spec_once(entries),
        ({
            let children = spec_children_of(spaces, space);
            let ordered = spec_in_order(
                spec_split(entries, spaces, space, true),
                spec_by_place(children),
            );
            0 <= i < j < ordered.len()
        }),
    ensures
        ({
            let children = spec_children_of(spaces, space);
            let rows = spec_rows(
                spec_in_order(spec_split(entries, spaces, space, true), spec_by_place(children)),
                depth,
                closed,
                Some(space),
            );
            spec_first_place(children, rows[i].room) < spec_first_place(children, rows[j].room)
        }),
{
    let children = spec_children_of(spaces, space);
    let ahead = spec_by_place(children);
    let some = spec_split(entries, spaces, space, true);
    let ordered = spec_in_order(some, ahead);
    lemma_split_holds(entries, spaces, space, true);
    lemma_listed_strictly(some, spaces, space);
    lemma_row_parts(ordered[i], depth, closed, Some(space));
    lemma_row_parts(ordered[j], depth, closed, Some(space));
    assert(ahead(ordered[i], ordered[j]));
}

/// What the rows after a step are that stand under the space it drew: the
/// subspaces it placed.
proof fn lemma_later_under(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    row: TreeRow,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        ({
            let first = spec_placed_first(pending, waiting, spaces);
            let next = spec_placed(pending, first, spaces, closed) + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            spec_own_walk(next, still, plain, spaces, closed).contains(row)
        }),
        !pending.contains(row),
    ensures
        ({
            let first = spec_placed_first(pending, waiting, spaces);
            let placed = spec_placed(pending, first, spaces, closed);
            let next = placed + pending.drop_first();
            &&& row.parent == Some(pending.first().room) <==> next.contains(row)
            &&& next.contains(row) ==> placed.contains(row) && row.space
        }),
{
    let first = spec_placed_first(pending, waiting, spaces);
    let placed = spec_placed(pending, first, spaces, closed);
    let next = placed + pending.drop_first();
    let still = spec_still_waiting(pending, waiting, spaces);
    let later = spec_own_walk(next, still, plain, spaces, closed);
    lemma_own_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, first, plain, spaces, closed, room_for);
    if next.contains(row) {
        let i = choose|i: int| 0 <= i < next.len() && next[i] == row;
        if i < placed.len() {
            assert(placed[i] == row);
        } else {
            assert(pending[i - placed.len() + 1] == row);
        }
    }
    let order = lemma_own_walk_alike(next, still, plain, spaces, closed, room_for);
    let tree = spec_walk(next, order, plain, spaces, closed);
    super::listed::lemma_ready_in_another_order(next, still, order, plain, closed, room_for);
    lemma_walk_rows(next, order, plain, spaces, closed, room_for);
    lemma_same_entries(later, tree);
    assert(tree.contains(row));
    let m = choose|m: int| 0 <= m < tree.len() && tree[m] == row;
    lemma_same_entries(order, still);
    lemma_same_has(order, still, pending.first().room);
}

/// RO-4 and RO-5. Two rows of one kind under one space stand in that space's
/// order, each drawn or placed by the step that drew the space.
proof fn lemma_own_walk_order(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    a: int,
    b: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        ({
            let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
            &&& 0 <= a < b < walk.len()
            &&& walk[a].parent == walk[b].parent
            &&& walk[a].space == walk[b].space
            &&& !pending.contains(walk[a])
            &&& !pending.contains(walk[b])
        }),
    ensures
        ({
            let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
            &&& walk[a].parent matches Some(parent) && spec_first_place(
                spec_children_of(spaces, parent),
                walk[a].room,
            ) < spec_first_place(spec_children_of(spaces, parent), walk[b].room)
        }),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending[0];
        let first = spec_placed_first(pending, waiting, spaces);
        let placed = spec_placed(pending, first, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_own_walk(next, still, plain, spaces, closed);
        let now = spec_own_now(pending, plain, spaces, closed);
        let depth = (row.depth + 1) as usize;
        let children = spec_children_of(spaces, row.room);
        lemma_own_step(pending, waiting, plain, spaces, closed, room_for);
        assert(walk[0] == row);
        assert(pending.contains(row));
        if a < now.len() {
            assert(a > 0);
            assert(row.open);
            let some = spec_in_order(
                spec_split(plain, spaces, row.room, true),
                spec_by_place(children),
            );
            let rows = spec_rows(some, depth, closed, Some(row.room));
            assert(walk[a] == rows[a - 1]);
            lemma_row_parts(some[a - 1], depth, closed, Some(row.room));
            if b < now.len() {
                assert(walk[b] == rows[b - 1]);
                lemma_step_in_order(plain, spaces, row.room, depth, closed, a - 1, b - 1);
            } else {
                assert(later[b - now.len()] == walk[b]);
                lemma_later_under(pending, waiting, plain, spaces, closed, room_for, walk[b]);
                // A row the step drew is a plain room.
                lemma_in_order(spec_split(plain, spaces, row.room, true), spec_by_place(children));
                lemma_split_holds(plain, spaces, row.room, true);
                assert(some.contains(some[a - 1]));
                let k = choose|k: int| 0 <= k < plain.len() && plain[k] == some[a - 1];
                assert(!plain[k].space);
                assert(false);
            }
        } else {
            let one = later[a - now.len()];
            let other = later[b - now.len()];
            assert(walk[a] == one && walk[b] == other);
            assert(later.contains(one) && later.contains(other));
            lemma_later_under(pending, waiting, plain, spaces, closed, room_for, one);
            lemma_later_under(pending, waiting, plain, spaces, closed, room_for, other);
            if next.contains(one) {
                let order = lemma_own_walk_alike(next, still, plain, spaces, closed, room_for);
                let tree = spec_walk(next, order, plain, spaces, closed);
                super::listed::lemma_ready_in_another_order(
                    next,
                    still,
                    order,
                    plain,
                    closed,
                    room_for,
                );
                assert(tree[a - now.len()] == one && tree[b - now.len()] == other);
                lemma_walk_order(
                    next,
                    order,
                    plain,
                    spaces,
                    closed,
                    room_for,
                    a - now.len(),
                    b - now.len(),
                );
                let (i, j) = choose|i: int, j: int|
                    0 <= i < j < next.len() && (#[trigger] next[i]).room == one.room && (
                    #[trigger] next[j]).room == other.room;
                let k = choose|k: int| 0 <= k < placed.len() && placed[k] == one;
                let l = choose|l: int| 0 <= l < placed.len() && placed[l] == other;
                assert(next[k] == one && next[l] == other);
                assert(i == k && j == l);
                assert(row.open);
                lemma_step_in_order(waiting, spaces, row.room, depth, closed, k, l);
            } else {
                lemma_own_walk_order(
                    next,
                    still,
                    plain,
                    spaces,
                    closed,
                    room_for,
                    a - now.len(),
                    b - now.len(),
                );
            }
        }
    }
}

/// RT-3. Two rows side by side below depth 0 have one parent.
proof fn lemma_one_parent(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        spec_side_by_side(spec_tree_rows(root, top, rooms, spaces, closed), a, b),
        spec_tree_rows(root, top, rooms, spaces, closed)[a].depth > 0,
    ensures
        ({
            let tree = spec_tree_rows(root, top, rooms, spaces, closed);
            tree[a].parent == tree[b].parent && tree[a].parent is Some
        }),
{
    let tree = spec_tree_rows(root, top, rooms, spaces, closed);
    let x = lemma_tree_under(root, top, rooms, spaces, closed, a);
    let y = lemma_tree_under(root, top, rooms, spaces, closed, b);
    assert(spec_stands_under(tree, x, a) && spec_stands_under(tree, y, b));
    assert(x == y) by {
        if a < y {
            assert(tree[y].depth >= tree[b].depth);
        }
        if x < y && y < a {
            assert(tree[y].depth >= tree[a].depth);
        }
        if y < x {
            assert(tree[x].depth >= tree[b].depth);
        }
    }
}

/// RO-4 and RO-5. Two rows of one kind side by side under a space stand as
/// that space's own children list has them.
pub(super) proof fn lemma_side_by_side_below(
    root: Option<u64>,
    own: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let rows = spec_own_rows(root, own, rooms, spaces, closed);
            spec_side_by_side(rows, a, b) && rows[a].space == rows[b].space && rows[a].depth > 0
        }),
    ensures
        ({
            let rows = spec_own_rows(root, own, rooms, spaces, closed);
            &&& rows[a].parent == rows[b].parent && rows[a].parent is Some
            &&& spec_child_first(spaces, rows[a].parent->0, rows[a].room, rows[b].room)
        }),
{
    let rows = spec_own_rows(root, own, rooms, spaces, closed);
    let keys = lemma_own_tree(root, own, rooms, spaces, closed);
    let again = spec_in_order(rooms, spec_by_place(keys));
    let tree = spec_tree_rows(root, own, again, spaces, closed);
    lemma_in_order(rooms, spec_by_place(keys));
    lemma_side_by_side_alike(rows, tree, a, b);
    lemma_one_parent(root, own, again, spaces, closed, a, b);
    assert(rows[a].parent == tree[a].parent && rows[b].parent == tree[b].parent);
    let first = spec_first_rows(root, own, closed);
    let pending = spec_first_spaces(root, own, closed);
    let waiting = spec_first_waiting(root, own, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
    assert(rows == first + walk);
    lemma_first_rows(root, own, closed);
    lemma_ready_at_first(root, own, rooms, closed);
    if a < first.len() {
        assert(rows[a] == first[a]);
    }
    let x = a - first.len();
    let y = b - first.len();
    assert(rows[a] == walk[x] && rows[b] == walk[y]);
    assert(!pending.contains(walk[x]) && !pending.contains(walk[y])) by {
        assert(forall|i: int| 0 <= i < pending.len() ==> (#[trigger] pending[i]).depth == 0);
    }
    lemma_own_walk_order(pending, waiting, plain, spaces, closed, waiting.len() as int, x, y);
    lemma_child_first(spaces, rows[a].parent->0, rows[a].room, rows[b].room);
}

/// RO-4. Two of the tab's own rows of one kind side by side stand as its
/// entries do.
pub(super) proof fn lemma_side_by_side_above(
    root: Option<u64>,
    own: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let rows = spec_own_rows(root, own, rooms, spaces, closed);
            spec_side_by_side(rows, a, b) && rows[a].space == rows[b].space && rows[a].depth == 0
        }),
    ensures
        ({
            let rows = spec_own_rows(root, own, rooms, spaces, closed);
            spec_listed_first(own, rows[a].room, rows[b].room) && spec_has(own, rows[b].room)
        }),
{
    let rows = spec_own_rows(root, own, rooms, spaces, closed);
    let keys = lemma_own_tree(root, own, rooms, spaces, closed);
    let again = spec_in_order(rooms, spec_by_place(keys));
    let tree = spec_tree_rows(root, own, again, spaces, closed);
    lemma_in_order(rooms, spec_by_place(keys));
    lemma_side_by_side_alike(rows, tree, a, b);
    assert(rows[a] == tree[a]);
    assert(rows[b] == tree[b]);
    crate::room_tree::lemma_rt3_plain_rooms_first_then_the_lists_order(
        root,
        own,
        again,
        spaces,
        closed,
        a,
        b,
    );
    crate::room_tree::lemma_tree_row(root, own, again, spaces, closed, b);
}

/// Rows side by side stand so where the tree has their places.
pub(super) proof fn lemma_side_by_side_alike(rows: Seq<TreeRow>, tree: Seq<TreeRow>, a: int, b: int)
    requires
        spec_alike(rows, tree),
    ensures
        spec_side_by_side(rows, a, b) <==> spec_side_by_side(tree, a, b),
{
    if spec_side_by_side(rows, a, b) {
        assert(rows[a].depth == tree[a].depth && rows[b].depth == tree[b].depth);
        assert forall|m: int| a < m < b implies (#[trigger] tree[m]).depth >= tree[b].depth by {
            assert(rows[m].depth == tree[m].depth);
        }
    }
    if spec_side_by_side(tree, a, b) {
        assert(rows[a].depth == tree[a].depth && rows[b].depth == tree[b].depth);
        assert forall|m: int| a < m < b implies (#[trigger] rows[m]).depth >= rows[b].depth by {
            assert(rows[m].depth == tree[m].depth);
        }
    }
}

/// RO-1. The literal clauses of the ordered rows, for rows that are a tree's
/// but for plain rooms side by side.
pub(super) proof fn lemma_alike_contract(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    rows: Seq<TreeRow>,
)
    requires
        rooms.len() <= usize::MAX,
        spec_alike(rows, spec_tree_rows(root, top, rooms, spaces, closed)),
    ensures
        forall|a: int|
            0 <= a < rows.len() ==> {
                &&& (#[trigger] rows[a]).parent is None <==> rows[a].depth == 0
                &&& root != Some(rows[a].room)
                &&& rows[a].open == (rows[a].space && !closed.contains(rows[a].room))
            },
        forall|b: int|
            0 <= b < rows.len() && (#[trigger] rows[b]).depth > 0 ==> exists|a: int| #[trigger]
                spec_stands_under(rows, a, b) && rows[a].open && rows[b].parent == Some(
                    rows[a].room,
                ) && spec_child(spaces, rows[a].room, rows[b].room),
        forall|a: int, b: int| #[trigger]
            spec_side_by_side(rows, a, b) && rows[a].space ==> rows[b].space,
        forall|a: int, b: int|
            0 <= a < b < rows.len() && (#[trigger] rows[a]).room == (#[trigger] rows[b]).room
                ==> rows[a].parent != rows[b].parent && !(rows[a].space && rows[b].space),
{
    let tree = spec_tree_rows(root, top, rooms, spaces, closed);
    lemma_tree_contract(root, top, rooms, spaces, closed);
    lemma_same_entries(rows, tree);
    assert forall|a: int| 0 <= a < rows.len() implies {
        &&& (#[trigger] rows[a]).parent is None <==> rows[a].depth == 0
        &&& root != Some(rows[a].room)
        &&& rows[a].open == (rows[a].space && !closed.contains(rows[a].room))
    } by {
        assert(rows.contains(rows[a]));
        let k = choose|k: int| 0 <= k < tree.len() && tree[k] == rows[a];
    }
    assert forall|b: int| 0 <= b < rows.len() && (#[trigger] rows[b]).depth > 0 implies exists|
        a: int,
    | #[trigger]
        spec_stands_under(rows, a, b) && rows[a].open && rows[b].parent == Some(rows[a].room)
            && spec_child(spaces, rows[a].room, rows[b].room) by {
        let a = lemma_tree_under(root, top, rooms, spaces, closed, b);
        assert(tree[a].space);
        assert(rows[a].space == tree[a].space);
        assert(rows[a] == tree[a]);
        assert(rows[b].depth == tree[b].depth);
        assert forall|m: int| a < m < b implies (#[trigger] rows[m]).depth >= rows[b].depth by {
            assert(rows[m].depth == tree[m].depth);
        }
        assert(spec_stands_under(rows, a, b));
        // The row at `b` stands somewhere under that parent in the tree.
        assert(rows.contains(rows[b]));
        let k = choose|k: int| 0 <= k < tree.len() && tree[k] == rows[b];
        let over = lemma_tree_under(root, top, rooms, spaces, closed, k);
    }
    assert forall|a: int, b: int| #[trigger]
        spec_side_by_side(rows, a, b) && rows[a].space implies rows[b].space by {
        lemma_side_by_side_alike(rows, tree, a, b);
        crate::room_tree::lemma_rt3_plain_rooms_first_then_the_lists_order(
            root,
            top,
            rooms,
            spaces,
            closed,
            a,
            b,
        );
        assert(rows[a].space == tree[a].space && rows[b].space == tree[b].space);
    }
    assert(tree.no_duplicates()) by {
        assert forall|i: int, j: int|
            0 <= i < tree.len() && 0 <= j < tree.len() && i != j implies tree[i] != tree[j] by {
            if i < j {
                assert(tree[i].room == tree[j].room ==> tree[i].parent != tree[j].parent);
            } else {
                assert(tree[j].room == tree[i].room ==> tree[j].parent != tree[i].parent);
            }
        }
    }
    lemma_same_entries(tree, rows);
    assert forall|a: int, b: int|
        0 <= a < b < rows.len() && (#[trigger] rows[a]).room == (
        #[trigger] rows[b]).room implies rows[a].parent != rows[b].parent && !(rows[a].space
        && rows[b].space) by {
        assert(rows.contains(rows[a]) && rows.contains(rows[b]));
        let k = choose|k: int| 0 <= k < tree.len() && tree[k] == rows[a];
        let l = choose|l: int| 0 <= l < tree.len() && tree[l] == rows[b];
        assert(rows[a] != rows[b]);
        if k < l {
            assert(tree[k].room == tree[l].room);
        } else {
            assert(l < k);
            assert(tree[l].room == tree[k].room);
        }
    }
}

/// Whether the entries of one key agree on whether it is a space.
pub(super) open spec fn spec_agree(top: Seq<TreeRoom>, rooms: Seq<TreeRoom>) -> bool {
    forall|one: TreeRoom, other: TreeRoom|
        #![trigger top.contains(one), top.contains(other)]
        #![trigger top.contains(one), rooms.contains(other)]
        #![trigger rooms.contains(one), rooms.contains(other)]
        (top.contains(one) || rooms.contains(one)) && (top.contains(other) || rooms.contains(other))
            && one.room == other.room ==> one.space == other.space
}

/// RO-1. A row of a tree is one of the tree of the same entries listed in
/// another order: a plain room's under the same parent, a space's anywhere.
pub(super) proof fn lemma_row_of_another_order(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    other_top: Seq<TreeRoom>,
    other_rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
) -> (b: int)
    requires
        rooms.len() <= usize::MAX,
        other_rooms.len() <= usize::MAX,
        forall|entry: TreeRoom| #[trigger] top.contains(entry) ==> other_top.contains(entry),
        forall|entry: TreeRoom| #[trigger] rooms.contains(entry) ==> other_rooms.contains(entry),
        spec_agree(other_top, other_rooms),
        0 <= a < spec_tree_rows(root, top, rooms, spaces, closed).len(),
    ensures
        ({
            let row = spec_tree_rows(root, top, rooms, spaces, closed)[a];
            let others = spec_tree_rows(root, other_top, other_rooms, spaces, closed);
            &&& 0 <= b < others.len()
            &&& others[b].room == row.room
            &&& others[b].space == row.space
            &&& !row.space ==> others[b].parent == row.parent
        }),
    decreases a,
{
    let tree = spec_tree_rows(root, top, rooms, spaces, closed);
    let others = spec_tree_rows(root, other_top, other_rooms, spaces, closed);
    let row = tree[a];
    let entry = TreeRoom { room: row.room, space: row.space };
    lemma_tree_contract(root, top, rooms, spaces, closed);
    lemma_tree_contract(root, other_top, other_rooms, spaces, closed);
    if row.depth == 0 {
        assert(top.contains(entry));
        assert(other_top.contains(entry));
        let t = choose|t: int| 0 <= t < other_top.len() && other_top[t] == entry;
        assert(root != Some(other_top[t].room));
        let b = choose|b: int|
            0 <= b < others.len() && (#[trigger] others[b]).room == other_top[t].room
                && others[b].depth == 0;
        assert(other_top.contains(TreeRoom { room: others[b].room, space: others[b].space }));
        b
    } else {
        let over = lemma_tree_under(root, top, rooms, spaces, closed, a);
        let c = lemma_row_of_another_order(
            root,
            top,
            rooms,
            other_top,
            other_rooms,
            spaces,
            closed,
            over,
        );
        assert(others[c].open);
        assert(rooms.contains(entry));
        assert(other_rooms.contains(entry));
        let any = choose|r: int| 0 <= r < other_rooms.len() && other_rooms[r] == entry;
        let r = lemma_first_of_a_key(other_rooms, any);
        assert(other_rooms.contains(other_rooms[r]));
        assert(other_rooms[r].space == entry.space);
        assert(spec_child(spaces, others[c].room, other_rooms[r].room));
        let b = choose|b: int|
            0 <= b < others.len() && (#[trigger] others[b]).room == other_rooms[r].room && (
            !other_rooms[r].space && (forall|j: int|
                0 <= j < r ==> (#[trigger] other_rooms[j]).room != other_rooms[r].room)
                ==> others[b].parent == Some(others[c].room) && !others[b].space);
        let drawn = TreeRoom { room: others[b].room, space: others[b].space };
        if others[b].depth == 0 {
            assert(other_top.contains(drawn));
        } else {
            assert(other_rooms.contains(drawn));
        }
        b
    }
}

/// The first entry of a key.
proof fn lemma_first_of_a_key(entries: Seq<TreeRoom>, at: int) -> (first: int)
    requires
        0 <= at < entries.len(),
    ensures
        0 <= first <= at,
        entries[first].room == entries[at].room,
        forall|j: int| 0 <= j < first ==> (#[trigger] entries[j]).room != entries[first].room,
    decreases at,
{
    if exists|j: int| 0 <= j < at && (#[trigger] entries[j]).room == entries[at].room {
        let j = choose|j: int| 0 <= j < at && (#[trigger] entries[j]).room == entries[at].room;
        lemma_first_of_a_key(entries, j)
    } else {
        at
    }
}

/// RO-5. A list split by what a space lists reads that list alone.
proof fn lemma_split_reads_one_list(
    list: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    others: Seq<SpaceChildren>,
    space: u64,
    held: bool,
)
    requires
        spec_children_of(others, space) == spec_children_of(spaces, space),
    ensures
        spec_split(list, others, space, held) == spec_split(list, spaces, space, held),
    decreases list.len(),
{
    if list.len() > 0 {
        lemma_split_reads_one_list(list.drop_last(), spaces, others, space, held);
        lemma_child_is_listed(spaces, space, list.last().room);
        lemma_child_is_listed(others, space, list.last().room);
    }
}

/// RO-5. The walk reads the children lists of the open spaces it draws, and
/// no other.
pub(super) proof fn lemma_walk_reads_open_spaces(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    others: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        ({
            let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
            forall|a: int|
                0 <= a < walk.len() && (#[trigger] walk[a]).open ==> spec_children_of(
                    others,
                    walk[a].room,
                ) =~= spec_children_of(spaces, walk[a].room)
        }),
    ensures
        spec_own_walk(pending, waiting, plain, others, closed) == spec_own_walk(
            pending,
            waiting,
            plain,
            spaces,
            closed,
        ),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_own_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending.first();
        let rest = pending.drop_first();
        let depth = (row.depth + 1) as usize;
        let parent = Some(row.room);
        let ahead = spec_by_place(spec_children_of(spaces, row.room));
        let rooms = spec_in_order(spec_split(plain, spaces, row.room, true), ahead);
        let some = spec_split(waiting, spaces, row.room, true);
        let still = spec_split(waiting, spaces, row.room, false);
        let next = spec_rows(spec_in_order(some, ahead), depth, closed, parent) + rest;
        let now = if row.open {
            seq![row] + spec_rows(rooms, depth, closed, parent)
        } else {
            seq![row]
        };
        let later = if row.open {
            spec_own_walk(next, still, plain, spaces, closed)
        } else {
            spec_own_walk(rest, waiting, plain, spaces, closed)
        };
        assert(walk == now + later);
        assert(walk[0] == row);
        assert forall|a: int|
            0 <= a < later.len() && (#[trigger] later[a]).open implies spec_children_of(
            others,
            later[a].room,
        ) =~= spec_children_of(spaces, later[a].room) by {
            assert(walk[now.len() + a] == later[a]);
        }
        if row.open {
            assert(spec_children_of(others, row.room) == spec_children_of(spaces, row.room));
            lemma_split_reads_one_list(plain, spaces, others, row.room, true);
            lemma_split_reads_one_list(waiting, spaces, others, row.room, true);
            lemma_split_reads_one_list(waiting, spaces, others, row.room, false);
            lemma_split_len(waiting, spaces, row.room);
            lemma_in_order(some, ahead);
            lemma_walk_reads_open_spaces(next, still, plain, spaces, others, closed);
        } else {
            lemma_walk_reads_open_spaces(rest, waiting, plain, spaces, others, closed);
        }
    }
}

/// A list of named entries in the order of a list of keys.
pub(super) proof fn lemma_named_by_place(list: Seq<NamedRoom>, children: Seq<u64>) -> (ordered: Seq<
    NamedRoom,
>)
    ensures
        ordered.to_multiset() == list.to_multiset(),
        spec_rooms(ordered) == spec_in_order(spec_rooms(list), spec_by_place(children)),
{
    let ahead = spec_by_place(children);
    let read = |entry: NamedRoom| TreeRoom { room: entry.room, space: entry.space };
    let whole = |a: NamedRoom, b: NamedRoom| ahead(read(a), read(b));
    lemma_in_order_of_a_map(list, read, whole, ahead);
    lemma_in_order(list, whole);
    assert(spec_rooms(list) =~= list.map_values(read));
    let ordered = spec_in_order(list, whole);
    assert(spec_rooms(ordered) =~= ordered.map_values(read));
    ordered
}

/// RO-1. What one order shows another does: a room, and a plain room under a
/// parent.
pub(super) proof fn lemma_shown_in_another_order(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    other_top: Seq<TreeRoom>,
    other_rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    rows: Seq<TreeRow>,
    others: Seq<TreeRow>,
)
    requires
        rooms.len() <= usize::MAX,
        other_rooms.len() <= usize::MAX,
        forall|entry: TreeRoom| #[trigger] top.contains(entry) ==> other_top.contains(entry),
        forall|entry: TreeRoom| #[trigger] rooms.contains(entry) ==> other_rooms.contains(entry),
        spec_agree(other_top, other_rooms),
        spec_alike(rows, spec_tree_rows(root, top, rooms, spaces, closed)),
        spec_alike(others, spec_tree_rows(root, other_top, other_rooms, spaces, closed)),
    ensures
        forall|room: u64| #[trigger] spec_has_row(rows, room) ==> spec_has_row(others, room),
        forall|room: u64, parent: Option<u64>| #[trigger]
            spec_has_plain_row(rows, room, parent) ==> spec_has_plain_row(others, room, parent),
{
    let tree = spec_tree_rows(root, top, rooms, spaces, closed);
    let other_tree = spec_tree_rows(root, other_top, other_rooms, spaces, closed);
    lemma_same_entries(rows, tree);
    lemma_same_entries(others, other_tree);
    assert forall|a: int| 0 <= a < rows.len() implies exists|b: int|
        0 <= b < others.len() && (#[trigger] others[b]).room == (#[trigger] rows[a]).room
            && others[b].space == rows[a].space && (!rows[a].space ==> others[b].parent
            == rows[a].parent) by {
        assert(rows.contains(rows[a]));
        let k = choose|k: int| 0 <= k < tree.len() && tree[k] == rows[a];
        let l = lemma_row_of_another_order(
            root,
            top,
            rooms,
            other_top,
            other_rooms,
            spaces,
            closed,
            k,
        );
        assert(other_tree.contains(other_tree[l]));
        assert(others.contains(other_tree[l]));
        let b = choose|b: int| 0 <= b < others.len() && others[b] == other_tree[l];
        assert(others[b].room == rows[a].room);
    }
    assert forall|room: u64| #[trigger] spec_has_row(rows, room) implies spec_has_row(
        others,
        room,
    ) by {
        let a = choose|a: int| 0 <= a < rows.len() && (#[trigger] rows[a]).room == room;
    }
    assert forall|room: u64, parent: Option<u64>| #[trigger]
        spec_has_plain_row(rows, room, parent) implies spec_has_plain_row(others, room, parent) by {
        let a = choose|a: int|
            0 <= a < rows.len() && (#[trigger] rows[a]).room == room && !rows[a].space
                && rows[a].parent == parent;
    }
}

/// Lists of named entries that hold the same, without their names.
pub(super) proof fn lemma_rooms_of_the_same(list: Seq<NamedRoom>, other: Seq<NamedRoom>)
    requires
        list.to_multiset() == other.to_multiset(),
    ensures
        spec_rooms(list).len() == spec_rooms(other).len(),
        forall|entry: TreeRoom| #[trigger]
            spec_rooms(list).contains(entry) <==> spec_rooms(other).contains(entry),
{
    lemma_same_entries(list, other);
    let one = spec_rooms(list);
    let two = spec_rooms(other);
    assert forall|entry: TreeRoom| #[trigger] one.contains(entry) <==> two.contains(entry) by {
        if one.contains(entry) {
            let i = choose|i: int| 0 <= i < one.len() && one[i] == entry;
            assert(list.contains(list[i]));
            assert(other.contains(list[i]));
            let j = choose|j: int| 0 <= j < other.len() && other[j] == list[i];
            assert(two[j] == entry);
        }
        if two.contains(entry) {
            let i = choose|i: int| 0 <= i < two.len() && two[i] == entry;
            assert(other.contains(other[i]));
            assert(list.contains(other[i]));
            let j = choose|j: int| 0 <= j < list.len() && list[j] == other[i];
            assert(one[j] == entry);
        }
    }
}

/// The entries of two lists that agree on what is a space.
pub(super) proof fn lemma_agree(top: Seq<NamedRoom>, rooms: Seq<NamedRoom>)
    requires
        forall|i: int, j: int|
            0 <= i < (top + rooms).len() && 0 <= j < (top + rooms).len() && (#[trigger] (top
                + rooms)[i]).room == (#[trigger] (top + rooms)[j]).room ==> (top + rooms)[i].space
                == (top + rooms)[j].space,
    ensures
        spec_agree(spec_rooms(top), spec_rooms(rooms)),
{
    let all = top + rooms;
    assert forall|entry: TreeRoom|
        spec_rooms(top).contains(entry) || spec_rooms(rooms).contains(entry) implies exists|i: int|
        0 <= i < all.len() && (#[trigger] all[i]).room == entry.room && all[i].space
            == entry.space by {
        if spec_rooms(top).contains(entry) {
            let i = choose|i: int| 0 <= i < top.len() && spec_rooms(top)[i] == entry;
            assert(all[i] == top[i]);
        } else {
            let i = choose|i: int| 0 <= i < rooms.len() && spec_rooms(rooms)[i] == entry;
            assert(all[top.len() + i] == rooms[i]);
        }
    }
}

/// RO-4. Two of the tab's own rows of one kind side by side, on the tab of a
/// space: as its children list has them, or as given where it has neither.
pub(super) proof fn lemma_listed_in_order(
    given: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
    one: u64,
    other: u64,
)
    requires
        spec_listed_first(
            spec_in_order(given, spec_by_place(spec_children_of(spaces, space))),
            one,
            other,
        ),
        spec_has(spec_in_order(given, spec_by_place(spec_children_of(spaces, space))), other),
    ensures
        spec_child_first(spaces, space, one, other) || (spec_listed_first(given, one, other)
            && !spec_child(spaces, space, one) && !spec_child(spaces, space, other)),
{
    let children = spec_children_of(spaces, space);
    let ahead = spec_by_place(children);
    let ordered = spec_in_order(given, ahead);
    let is_one = |entry: TreeRoom| entry.room == one;
    let is_other = |entry: TreeRoom| entry.room == other;
    super::sorting::lemma_by_place_orders(children);
    let i = choose|i: int|
        0 <= i < ordered.len() && (#[trigger] ordered[i]).room == one && forall|j: int|
            0 <= j < ordered.len() && (#[trigger] ordered[j]).room == other ==> i < j;
    assert(is_one(ordered[i]));
    assert(one != other);
    assert(spec_first_of(ordered, is_one, is_other));
    let k = lemma_first_as_given(given, ahead, is_one, is_other);
    lemma_first_place(children, one);
    lemma_first_place(children, other);
    lemma_child_is_listed(spaces, space, one);
    lemma_child_is_listed(spaces, space, other);
    if spec_first_place(children, one) < spec_first_place(children, other) {
        lemma_child_first(spaces, space, one, other);
    } else {
        lemma_in_order(given, ahead);
        let x = choose|x: int| 0 <= x < ordered.len() && (#[trigger] ordered[x]).room == other;
        assert(ordered.contains(ordered[x]));
        assert(given.contains(ordered[x]));
        let y = choose|y: int| 0 <= y < given.len() && given[y] == ordered[x];
        assert(is_other(given[y]));
        assert(given[k].room == one);
        assert forall|j: int| 0 <= j < given.len() && (#[trigger] given[j]).room == other implies k
            < j by {
            assert(is_other(given[j]));
        }
    }
}

} // verus!
