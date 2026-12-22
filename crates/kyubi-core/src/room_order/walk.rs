// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The tree in the order of each space (component 70 of
//! [verification.md](../../../../docs/verification.md), RO-4 and RO-5): the
//! walk that draws it, and what holds between two of its steps.
//!
//! The walk goes through each open space's own children list once and looks
//! each child up in a set, so it costs what the lists it reads are long.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

#[cfg(verus_only)]
use super::listed::{lemma_child_is_listed, lemma_listed_strictly, lemma_same_entries};
#[cfg(verus_only)]
use super::sorting::{
    lemma_by_place_orders, lemma_first_place, lemma_held_first, lemma_in_order,
    lemma_in_order_of_fresh, lemma_in_order_of_kind, lemma_one_order, spec_strict,
};
#[cfg(verus_only)]
use super::{
    spec_by_place, spec_children_of, spec_first_place, spec_in_order, spec_own_rows, spec_own_walk,
};
use crate::room_tree::{SpaceChildren, TreeRoom, TreeRow, fresh, push_spaces, row_of, rows_of};
#[cfg(verus_only)]
use crate::room_tree::{
    lemma_next_step, lemma_ready_at_first, lemma_split_holds, lemma_split_len, spec_fresh,
    spec_has, spec_of_kind, spec_once, spec_placed, spec_ready, spec_root_taken, spec_row,
    spec_rows, spec_split, spec_still_waiting,
};
use std::collections::BTreeSet;
use vstd::prelude::*;

verus! {

/// The children a space lists, in its own order (`spec_children_of`).
fn children_of(spaces: &[SpaceChildren], space: u64) -> (children: Vec<u64>)
    ensures
        children@ == spec_children_of(spaces@, space),
{
    let mut children: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < spaces.len()
        invariant
            at <= spaces@.len(),
            children@ == spec_children_of(spaces@.take(at as int), space),
        decreases spaces@.len() - at,
    {
        let entry = &spaces[at];
        assert(spaces@.take(at + 1).drop_last() =~= spaces@.take(at as int));
        if entry.space == space {
            let ghost before = children@;
            let mut next: usize = 0;
            while next < entry.children.len()
                invariant
                    next <= entry.children@.len(),
                    children@ =~= before + entry.children@.take(next as int),
                decreases entry.children@.len() - next,
            {
                children.push(entry.children[next]);
                next += 1;
            }
            assert(entry.children@.take(next as int) =~= entry.children@);
        }
        at += 1;
    }
    assert(spaces@.take(spaces@.len() as int) =~= spaces@);
    children
}

/// Whether a set holds the keys of a list's entries, and no other.
spec fn spec_keys(keys: Set<u64>, list: Seq<TreeRoom>) -> bool {
    forall|key: u64| #[trigger] keys.contains(key) <==> spec_has(list, key)
}

/// The keys of a list's entries.
fn keys_of(list: &[TreeRoom]) -> (keys: BTreeSet<u64>)
    ensures
        vstd::std_specs::btree::btree_set_wf(&keys),
        spec_keys(keys@, list@),
{
    let mut keys: BTreeSet<u64> = BTreeSet::new();
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            vstd::std_specs::btree::btree_set_wf(&keys),
            forall|key: u64| #[trigger]
                keys@.contains(key) <==> exists|i: int|
                    0 <= i < at && (#[trigger] list@[i]).room == key,
        decreases list@.len() - at,
    {
        keys.insert(list[at].room);
        at += 1;
    }
    keys
}

/// Whether a list is one of rooms, or one of spaces, that names each once.
spec fn spec_kind_once(list: Seq<TreeRoom>, space: bool) -> bool {
    &&& spec_once(list)
    &&& forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).space == space
}

/// Takes from `left`, the keys of a list of rooms or of spaces, those that a
/// space's children list holds, and answers them in that list's order.
fn take_listed(
    children: &[u64],
    left: &mut BTreeSet<u64>,
    space: bool,
    Ghost(list): Ghost<Seq<TreeRoom>>,
    Ghost(spaces): Ghost<Seq<SpaceChildren>>,
    Ghost(owner): Ghost<u64>,
) -> (held: Vec<TreeRoom>)
    requires
        children@ == spec_children_of(spaces, owner),
        vstd::std_specs::btree::btree_set_wf(old(left)),
        spec_keys(old(left)@, list),
        spec_kind_once(list, space),
    ensures
        held@ == spec_in_order(
            spec_split(list, spaces, owner, true),
            spec_by_place(spec_children_of(spaces, owner)),
        ),
        vstd::std_specs::btree::btree_set_wf(final(left)),
        spec_keys(final(left)@, spec_split(list, spaces, owner, false)),
{
    let ghost ahead = spec_by_place(children@);
    let mut held: Vec<TreeRoom> = Vec::new();
    let mut at: usize = 0;
    assert(children@.take(0) =~= Seq::empty());
    while at < children.len()
        invariant
            at <= children@.len(),
            vstd::std_specs::btree::btree_set_wf(left),
            ahead == spec_by_place(children@),
            spec_kind_once(list, space),
            forall|key: u64| #[trigger]
                left@.contains(key) <==> spec_has(list, key) && !children@.take(at as int).contains(
                    key,
                ),
            forall|entry: TreeRoom| #[trigger]
                held@.contains(entry) <==> list.contains(entry) && children@.take(
                    at as int,
                ).contains(entry.room),
            forall|i: int|
                0 <= i < held@.len() ==> spec_first_place(children@, (#[trigger] held@[i]).room)
                    < at,
            spec_strict(held@, ahead),
        decreases children@.len() - at,
    {
        let room = children[at];
        let ghost before = held@;
        let ghost seen = children@.take(at as int);
        let ghost was = left@;
        let ghost entry = TreeRoom { room, space };
        if left.remove(&room) {
            proof {
                assert(was.contains(room));
                lemma_met_first(children@, at as int);
                let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).room == room;
                assert(list[i] == entry);
            }
            held.push(TreeRoom { room, space });
        }
        proof {
            assert(children@.take(at + 1) =~= seen.push(room));
            assert forall|other: TreeRoom| #[trigger]
                held@.contains(other) <==> list.contains(other) && children@.take(at + 1).contains(
                    other.room,
                ) by {
                super::sorting::lemma_one_more(seen, room, other.room);
                super::sorting::lemma_one_more(before, entry, other);
                assert(before.contains(other) <==> list.contains(other) && seen.contains(
                    other.room,
                ));
                if list.contains(other) && other.room == room {
                    let i = choose|i: int| 0 <= i < list.len() && list[i] == other;
                    assert(list[i].room == room);
                    assert(other == entry);
                    assert(was.contains(room) <==> spec_has(list, room) && !seen.contains(room));
                }
            }
            assert forall|key: u64| #[trigger]
                left@.contains(key) <==> spec_has(list, key) && !children@.take(at + 1).contains(
                    key,
                ) by {
                super::sorting::lemma_one_more(seen, room, key);
                assert(was.contains(key) <==> spec_has(list, key) && !seen.contains(key));
            }
        }
        at += 1;
    }
    proof {
        assert(children@.take(children@.len() as int) =~= children@);
        let some = spec_split(list, spaces, owner, true);
        lemma_split_holds(list, spaces, owner, true);
        lemma_listed_strictly(some, spaces, owner);
        lemma_in_order(some, ahead);
        lemma_by_place_orders(children@);
        assert forall|entry: TreeRoom| #[trigger]
            held@.contains(entry) <==> spec_in_order(some, ahead).contains(entry) by {
            lemma_child_is_listed(spaces, owner, entry.room);
            assert(some.contains(entry) <==> list.contains(entry) && spec_child_is(
                spaces,
                owner,
                entry.room,
            ));
        }
        lemma_one_order(held@, spec_in_order(some, ahead), ahead);
        assert forall|key: u64| #[trigger]
            left@.contains(key) <==> spec_has(spec_split(list, spaces, owner, false), key) by {
            lemma_split_keys(list, spaces, owner, key);
            lemma_child_is_listed(spaces, owner, key);
        }
    }
    held
}

/// `spec_child`, under a name a proof can match.
spec fn spec_child_is(spaces: Seq<SpaceChildren>, space: u64, room: u64) -> bool {
    crate::room_tree::spec_child(spaces, space, room)
}

/// A key met at a place, and at none before it, has its first place there.
proof fn lemma_met_first(children: Seq<u64>, at: int)
    requires
        0 <= at < children.len(),
        !children.take(at).contains(children[at]),
    ensures
        spec_first_place(children, children[at]) == at,
{
    let room = children[at];
    lemma_first_place(children, room);
    let place = spec_first_place(children, room) as int;
    assert(children.contains(room));
    if place < at {
        assert(children.take(at)[place] == room);
    }
}

/// Which keys each side of a split has.
proof fn lemma_split_keys(list: Seq<TreeRoom>, spaces: Seq<SpaceChildren>, space: u64, key: u64)
    ensures
        spec_has(spec_split(list, spaces, space, true), key) <==> spec_has(list, key)
            && crate::room_tree::spec_child(spaces, space, key),
        spec_has(spec_split(list, spaces, space, false), key) <==> spec_has(list, key)
            && !crate::room_tree::spec_child(spaces, space, key),
{
    let child = crate::room_tree::spec_child(spaces, space, key);
    let some = spec_split(list, spaces, space, true);
    let others = spec_split(list, spaces, space, false);
    lemma_split_holds(list, spaces, space, true);
    lemma_split_holds(list, spaces, space, false);
    if spec_has(list, key) {
        let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).room == key;
        assert(list.contains(list[i]));
        if child {
            assert(some.contains(list[i]));
            let k = choose|k: int| 0 <= k < some.len() && some[k] == list[i];
            assert(some[k].room == key);
        } else {
            assert(others.contains(list[i]));
            let k = choose|k: int| 0 <= k < others.len() && others[k] == list[i];
            assert(others[k].room == key);
        }
    }
    if spec_has(some, key) {
        let k = choose|k: int| 0 <= k < some.len() && (#[trigger] some[k]).room == key;
        assert(some.contains(some[k]));
        assert(list.contains(some[k]));
        let i = choose|i: int| 0 <= i < list.len() && list[i] == some[k];
        assert(list[i].room == key);
    }
    if spec_has(others, key) {
        let k = choose|k: int| 0 <= k < others.len() && (#[trigger] others[k]).room == key;
        assert(others.contains(others[k]));
        assert(list.contains(others[k]));
        let i = choose|i: int| 0 <= i < list.len() && list[i] == others[k];
        assert(list[i].room == key);
    }
}

/// A tab's own entries of one kind in the browsed space's order, and behind
/// them those its list does not hold, as given (RO-4).
fn in_the_order_of(
    children: &[u64],
    list: &[TreeRoom],
    space: bool,
    Ghost(spaces): Ghost<Seq<SpaceChildren>>,
    Ghost(owner): Ghost<u64>,
) -> (ordered: Vec<TreeRoom>)
    requires
        children@ == spec_children_of(spaces, owner),
        spec_kind_once(list@, space),
    ensures
        ordered@ == spec_in_order(list@, spec_by_place(children@)),
{
    let mut left = keys_of(list);
    let mut ordered = take_listed(
        children,
        &mut left,
        space,
        Ghost(list@),
        Ghost(spaces),
        Ghost(owner),
    );
    let ghost held = ordered@;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            vstd::std_specs::btree::btree_set_wf(&left),
            spec_keys(left@, spec_split(list@, spaces, owner, false)),
            ordered@ =~= held + spec_split(list@.take(at as int), spaces, owner, false),
        decreases list@.len() - at,
    {
        let entry = list[at];
        proof {
            assert(list@.take(at + 1).drop_last() =~= list@.take(at as int));
            lemma_split_keys(list@, spaces, owner, entry.room);
            assert(list@[at as int].room == entry.room);
        }
        if left.contains(&entry.room) {
            ordered.push(entry);
        }
        at += 1;
    }
    proof {
        assert(list@.take(list@.len() as int) =~= list@);
        super::listed::lemma_held_then_others(list@, spaces, owner);
    }
    ordered
}

/// Adds the rows of the rooms a space holds, and puts their keys back.
fn push_rooms(
    rows: &mut Vec<TreeRow>,
    keys: &mut BTreeSet<u64>,
    held: &[TreeRoom],
    depth: usize,
    closed: &[u64],
    parent: Option<u64>,
)
    requires
        vstd::std_specs::btree::btree_set_wf(old(keys)),
    ensures
        vstd::std_specs::btree::btree_set_wf(final(keys)),
        forall|key: u64| #[trigger]
            final(keys)@.contains(key) <==> old(keys)@.contains(key) || spec_has(held@, key),
        final(rows)@ == old(rows)@ + spec_rows(held@, depth, closed@, parent),
{
    let ghost drawn = rows@;
    let ghost others = keys@;
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            vstd::std_specs::btree::btree_set_wf(keys),
            forall|key: u64| #[trigger]
                keys@.contains(key) <==> others.contains(key) || exists|i: int|
                    0 <= i < at && (#[trigger] held@[i]).room == key,
            rows@ =~= drawn + spec_rows(held@.take(at as int), depth, closed@, parent),
        decreases held@.len() - at,
    {
        let entry = held[at];
        keys.insert(entry.room);
        rows.push(row_of(entry, depth, closed, parent));
        at += 1;
    }
    assert(held@.take(held@.len() as int) =~= held@);
}

/// RO-4. The rows one step of the walk draws: a space, and the plain rooms
/// directly under it in its order when it is open.
pub(super) open spec fn spec_own_now(
    pending: Seq<TreeRow>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let row = pending.first();
    if row.open {
        seq![row] + spec_rows(
            spec_in_order(
                spec_split(plain, spaces, row.room, true),
                spec_by_place(spec_children_of(spaces, row.room)),
            ),
            (row.depth + 1) as usize,
            closed,
            Some(row.room),
        )
    } else {
        seq![row]
    }
}

/// RO-5. The spaces waiting before a step, with those it places first, in
/// the order it places them in.
pub(super) open spec fn spec_placed_first(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
) -> Seq<TreeRoom> {
    let row = pending.first();
    if row.open {
        spec_in_order(
            spec_split(waiting, spaces, row.room, true),
            spec_by_place(spec_children_of(spaces, row.room)),
        ) + spec_split(waiting, spaces, row.room, false)
    } else {
        waiting
    }
}

/// One step of the walk: its rows, and a next step that is component 41's
/// for the waiting spaces in the order this one places them in.
pub(super) proof fn lemma_own_step(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
    ensures
        ({
            let first = spec_placed_first(pending, waiting, spaces);
            let next = spec_placed(pending, first, spaces, closed) + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            &&& spec_own_walk(pending, waiting, plain, spaces, closed) == spec_own_now(
                pending,
                plain,
                spaces,
                closed,
            ) + spec_own_walk(next, still, plain, spaces, closed)
            &&& spec_still_waiting(pending, first, spaces) == still
            &&& spec_ready(pending, first, plain, closed, room_for)
            &&& spec_ready(next, still, plain, closed, room_for)
            &&& next.len() + still.len() + 1 == pending.len() + waiting.len()
            &&& first.to_multiset() == waiting.to_multiset()
            &&& pending.first().open ==> spec_split(first, spaces, pending.first().room, true)
                == spec_in_order(
                spec_split(waiting, spaces, pending.first().room, true),
                spec_by_place(spec_children_of(spaces, pending.first().room)),
            )
        }),
{
    let row = pending.first();
    let first = spec_placed_first(pending, waiting, spaces);
    let still = spec_still_waiting(pending, waiting, spaces);
    let next = spec_placed(pending, first, spaces, closed) + pending.drop_first();
    if row.open {
        let some = spec_split(waiting, spaces, row.room, true);
        let ahead = spec_by_place(spec_children_of(spaces, row.room));
        let held = spec_in_order(some, ahead);
        lemma_in_order(some, ahead);
        lemma_split_holds(waiting, spaces, row.room, true);
        lemma_split_holds(waiting, spaces, row.room, false);
        lemma_split_len(waiting, spaces, row.room);
        assert forall|i: int| 0 <= i < held.len() implies crate::room_tree::spec_child(
            spaces,
            row.room,
            (#[trigger] held[i]).room,
        ) by {
            assert(held.contains(held[i]));
            assert(some.contains(held[i]));
        }
        assert forall|i: int| 0 <= i < still.len() implies !crate::room_tree::spec_child(
            spaces,
            row.room,
            (#[trigger] still[i]).room,
        ) by {
            assert(still.contains(still[i]));
        }
        super::listed::lemma_split_of_parts(held, still, spaces, row.room);
        super::listed::lemma_split_multiset(waiting, spaces, row.room);
        vstd::seq_lib::lemma_multiset_commutative(held, still);
        vstd::seq_lib::lemma_multiset_commutative(some, still);
    } else {
        assert(next =~= pending.drop_first());
    }
    super::listed::lemma_ready_in_another_order(pending, waiting, first, plain, closed, room_for);
    lemma_next_step(pending, first, plain, spaces, closed, room_for);
}

/// A step's rows under an open row, at a depth that stays at the largest
/// number instead of passing it: nothing is drawn or placed there.
proof fn lemma_own_step_at_a_depth(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
    room_for: int,
    depth: usize,
    under: Seq<TreeRoom>,
    parent: Option<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        depth == if pending.first().depth < usize::MAX {
            pending.first().depth + 1
        } else {
            usize::MAX as int
        },
        under.len() <= plain.len() || under.len() <= waiting.len(),
    ensures
        spec_rows(under, depth, closed, parent) == spec_rows(
            under,
            (pending.first().depth + 1) as usize,
            closed,
            parent,
        ),
{
    let row = pending[0];
    if row.depth == usize::MAX {
        assert(row.depth + waiting.len() <= room_for);
        assert(under.len() == 0);
        assert(spec_rows(under, depth, closed, parent) =~= spec_rows(
            under,
            (row.depth + 1) as usize,
            closed,
            parent,
        ));
    }
}

/// Adds the rows of the spaces in `stack`, the next one last, with everything
/// under them, in the order of each space.
fn push_own_walk(
    rows: &mut Vec<TreeRow>,
    stack: Vec<TreeRow>,
    waiting: &[TreeRoom],
    plain: &[TreeRoom],
    spaces: &[SpaceChildren],
    closed: &[u64],
)
    requires
        spec_ready(stack@.reverse(), waiting@, plain@, closed@, waiting@.len() as int),
    ensures
        final(rows)@ == old(rows)@ + spec_own_walk(
            stack@.reverse(),
            waiting@,
            plain@,
            spaces@,
            closed@,
        ),
{
    let ghost all = rows@ + spec_own_walk(stack@.reverse(), waiting@, plain@, spaces@, closed@);
    let ghost room_for = waiting@.len() as int;
    let ghost mut pending = stack@.reverse();
    let ghost mut waits = waiting@;
    let mut stack = stack;
    let mut left = keys_of(waiting);
    let mut keys = keys_of(plain);
    while let Some(row) = stack.pop()
        invariant
            pending == stack@.reverse(),
            spec_ready(pending, waits, plain@, closed@, room_for),
            vstd::std_specs::btree::btree_set_wf(&left),
            vstd::std_specs::btree::btree_set_wf(&keys),
            spec_keys(left@, waits),
            spec_keys(keys@, plain@),
            rows@ + spec_own_walk(pending, waits, plain@, spaces@, closed@) == all,
        ensures
            rows@ == all,
        decreases stack@.len() + waits.len(),
    {
        let ghost drawn = rows@;
        let ghost below = stack@;
        let ghost first = spec_placed_first(pending, waits, spaces@);
        proof {
            assert(pending.first() == row);
            assert(pending.drop_first() =~= stack@.reverse());
            lemma_own_step(pending, waits, plain@, spaces@, closed@, room_for);
        }
        rows.push(row);
        if row.open {
            let depth = row.depth.saturating_add(1);
            let children = children_of(spaces, row.room);
            let ghost some = spec_split(plain@, spaces@, row.room, true);
            let ghost held = spec_split(waits, spaces@, row.room, true);
            let rooms = take_listed(
                children.as_slice(),
                &mut keys,
                false,
                Ghost(plain@),
                Ghost(spaces@),
                Ghost(row.room),
            );
            push_rooms(rows, &mut keys, rooms.as_slice(), depth, closed, Some(row.room));
            let subspaces = take_listed(
                children.as_slice(),
                &mut left,
                true,
                Ghost(waits),
                Ghost(spaces@),
                Ghost(row.room),
            );
            push_spaces(&mut stack, subspaces.as_slice(), depth, closed, Some(row.room));
            proof {
                lemma_split_len(plain@, spaces@, row.room);
                lemma_split_len(waits, spaces@, row.room);
                lemma_in_order(some, spec_by_place(children@));
                lemma_in_order(held, spec_by_place(children@));
                lemma_own_step_at_a_depth(
                    pending,
                    waits,
                    plain@,
                    closed@,
                    room_for,
                    depth,
                    rooms@,
                    Some(row.room),
                );
                lemma_own_step_at_a_depth(
                    pending,
                    waits,
                    plain@,
                    closed@,
                    room_for,
                    depth,
                    subspaces@,
                    Some(row.room),
                );
                assert forall|key: u64| #[trigger]
                    keys@.contains(key) <==> spec_has(plain@, key) by {
                    lemma_split_keys(plain@, spaces@, row.room, key);
                    super::listed::lemma_same_has(rooms@, some, key);
                }
            }
        }
        proof {
            let next = spec_placed(pending, first, spaces@, closed@) + pending.drop_first();
            assert(stack@.reverse() =~= next);
            assert(rows@ =~= drawn + spec_own_now(pending, plain@, spaces@, closed@));
            waits = spec_still_waiting(pending, waits, spaces@);
            pending = next;
        }
    }
}

/// Which keys are taken does not depend on the order they are given in.
proof fn lemma_fresh_of_the_same(entries: Seq<TreeRoom>, one: Seq<u64>, other: Seq<u64>)
    requires
        forall|key: u64| #[trigger] one.contains(key) <==> other.contains(key),
    ensures
        spec_fresh(entries, one) == spec_fresh(entries, other),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_fresh_of_the_same(entries.drop_last(), one, other);
    }
}

/// The tree in the order of each space (RO-4 and RO-5), for the tab's own
/// entries as given.
pub(super) fn own_rows(
    root: Option<u64>,
    top: &[TreeRoom],
    rooms: &[TreeRoom],
    spaces: &[SpaceChildren],
    closed: &[u64],
) -> (rows: Vec<TreeRow>)
    ensures
        rows@ == spec_own_rows(
            root,
            match root {
                Some(space) => spec_in_order(top@, spec_by_place(spec_children_of(spaces@, space))),
                None => top@,
            },
            rooms@,
            spaces@,
            closed@,
        ),
{
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut seen_plain: BTreeSet<u64> = BTreeSet::new();
    if let Some(space) = root {
        seen.insert(space);
        seen_plain.insert(space);
    }
    let ghost taken = spec_root_taken(root);
    let ghost placed = taken + top@.map_values(|entry: TreeRoom| entry.room);
    let ghost own = match root {
        Some(space) => spec_in_order(top@, spec_by_place(spec_children_of(spaces@, space))),
        None => top@,
    };
    proof {
        assert forall|key: u64| seen@.contains(key) <==> #[trigger] taken.contains(key) by {
            crate::room_tree::lemma_taken_at_first(root, top@, key);
        }
    }
    let (mut own_rooms, mut own_spaces) = fresh(top, &mut seen, Ghost(taken));
    proof {
        assert forall|key: u64| seen@.contains(key) <==> #[trigger] placed.contains(key) by {
            crate::room_tree::lemma_taken_at_first(root, top@, key);
        }
    }
    let (_, waiting) = fresh(rooms, &mut seen, Ghost(placed));
    let (plain, _) = fresh(rooms, &mut seen_plain, Ghost(taken));
    proof {
        crate::room_tree::lemma_fresh_holds(top@, taken);
        lemma_kinds_once(spec_fresh(top@, taken));
    }
    if let Some(space) = root {
        let children = children_of(spaces, space);
        proof {
            lemma_in_order_of_fresh(top@, children@, taken);
            lemma_in_order_of_kind(spec_fresh(top@, taken), children@, false);
            lemma_in_order_of_kind(spec_fresh(top@, taken), children@, true);
        }
        own_rooms =
        in_the_order_of(
            children.as_slice(),
            own_rooms.as_slice(),
            false,
            Ghost(spaces@),
            Ghost(space),
        );
        own_spaces =
        in_the_order_of(
            children.as_slice(),
            own_spaces.as_slice(),
            true,
            Ghost(spaces@),
            Ghost(space),
        );
    }
    proof {
        let keys = taken + own.map_values(|entry: TreeRoom| entry.room);
        assert forall|key: u64| #[trigger] placed.contains(key) <==> keys.contains(key) by {
            crate::room_tree::lemma_taken_at_first(root, top@, key);
            crate::room_tree::lemma_taken_at_first(root, own, key);
            if let Some(space) = root {
                lemma_in_order(top@, spec_by_place(spec_children_of(spaces@, space)));
            }
            super::listed::lemma_same_has(own, top@, key);
        }
        lemma_fresh_of_the_same(rooms@, placed, keys);
        assert(rooms@.len() == rooms.len());
        lemma_ready_at_first(root, own, rooms@, closed@);
    }
    let mut rows = rows_of(own_rooms.as_slice(), 0, closed, None);
    let mut stack: Vec<TreeRow> = Vec::new();
    push_spaces(&mut stack, own_spaces.as_slice(), 0, closed, None);
    assert(stack@.reverse() =~= spec_rows(own_spaces@, 0, closed@, None));
    push_own_walk(&mut rows, stack, waiting.as_slice(), plain.as_slice(), spaces, closed);
    rows
}

proof fn lemma_kinds_once(list: Seq<TreeRoom>)
    requires
        spec_once(list),
    ensures
        spec_kind_once(spec_of_kind(list, true), true),
        spec_kind_once(spec_of_kind(list, false), false),
{
    crate::room_tree::lemma_of_kind_holds(list, true);
    crate::room_tree::lemma_of_kind_holds(list, false);
    let spaces = spec_of_kind(list, true);
    let rooms = spec_of_kind(list, false);
    assert forall|i: int| 0 <= i < spaces.len() implies (#[trigger] spaces[i]).space by {
        assert(spaces.contains(spaces[i]));
    }
    assert forall|i: int| 0 <= i < rooms.len() implies !(#[trigger] rooms[i]).space by {
        assert(rooms.contains(rooms[i]));
    }
}

} // verus!
