// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The navigator's orders (D175): the rows of the room tree sorted by recent
//! activity, by name or as each space orders its rooms; which order the
//! button goes on to; which settings file a button's change is written to;
//! whom the line of a room's latest message names (D452); and whether a row's
//! tooltip shows that message (D1404).
//!
//! Component 70 of [verification.md](../../../docs/verification.md),
//! properties RO-1 to RO-10. Which rows the tree has, and where a subspace
//! stands, are [`crate::room_tree`]'s: under an order the rows are those of
//! [`tree_rows`](crate::room_tree::tree_rows) for its lists in another order,
//! but that under `Space` the plain rooms side by side under one space take
//! that space's own order. No order adds or drops a room, or puts a row
//! under a space that does not hold it.
//!
//! - [`ordered_rows`]: the rows of the tree under an order;
//! - [`next_order`]: the order the button goes on to;
//! - [`write_scope`]: the settings file a button writes;
//! - [`latest_names`]: whom the line under a room's name names;
//! - [`tip_shows`]: whether a row's tooltip shows the room's latest message.
//!
//! Rooms and spaces are the shell's interned keys, never room IDs. Names are
//! read to compare them and are in no answer.
use crate::room_tree::{self, SpaceChildren, TreeRow};
#[cfg(verus_only)]
use crate::room_tree::{
    TreeRoom, lemma_rt3_plain_rooms_first_then_the_lists_order, lemma_split_len,
    lemma_tree_by_hand, spec_account_plain, spec_child, spec_first_rows, spec_first_spaces,
    spec_first_waiting, spec_fresh, spec_listed_first, spec_of_kind, spec_root_taken, spec_rows,
    spec_side_by_side, spec_split, spec_stands_under, spec_tree_rows,
};
use vstd::prelude::*;

mod cases;
mod listed;
mod sorting;
mod tree;
mod walk;

verus! {

/// RO-3. Whether the name `a` comes before the name `b`: at the first code
/// point where they differ `a` has the lower one, or `a` ends there and `b`
/// goes on. No name comes before itself.
pub closed spec fn spec_name_before(a: Seq<u32>, b: Seq<u32>) -> bool
    decreases a.len(),
{
    if b.len() == 0 {
        false
    } else if a.len() == 0 {
        true
    } else if a.first() != b.first() {
        a.first() < b.first()
    } else {
        spec_name_before(a.drop_first(), b.drop_first())
    }
}

/// RO-1. A list in order with one more item: the item stands behind every
/// item but those at the end that it is ahead of. An item it is not ahead of
/// stops it.
pub closed spec fn spec_put<A>(ordered: Seq<A>, item: A, ahead: spec_fn(A, A) -> bool) -> Seq<A>
    decreases ordered.len(),
{
    if ordered.len() > 0 && ahead(item, ordered.last()) {
        spec_put(ordered.drop_last(), item, ahead).push(ordered.last())
    } else {
        ordered.push(item)
    }
}

/// RO-1. A list in the order `ahead` gives, where two items neither of which
/// is ahead of the other keep the order given.
pub closed spec fn spec_in_order<A>(given: Seq<A>, ahead: spec_fn(A, A) -> bool) -> Seq<A>
    decreases given.len(),
{
    if given.len() == 0 {
        Seq::empty()
    } else {
        spec_put(spec_in_order(given.drop_last(), ahead), given.last(), ahead)
    }
}

/// RO-4 and RO-5. The children a space lists, in its own order. Several
/// entries for one space are read as one, their lists one after the other.
pub closed spec fn spec_children_of(spaces: Seq<SpaceChildren>, space: u64) -> Seq<u64>
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_children_of(spaces.drop_last(), space);
        if spaces.last().space == space {
            before + spaces.last().children@
        } else {
            before
        }
    }
}

/// RO-4 and RO-5. The first place of a room in a list of children, and the
/// place after the last where the list does not hold it.
pub closed spec fn spec_first_place(children: Seq<u64>, room: u64) -> nat
    decreases children.len(),
{
    if children.len() == 0 || children.first() == room {
        0
    } else {
        1 + spec_first_place(children.drop_first(), room)
    }
}

/// RO-3. One entry ahead of another by name.
pub closed spec fn spec_by_name() -> spec_fn(NamedRoom, NamedRoom) -> bool {
    |a: NamedRoom, b: NamedRoom| spec_name_before(a.name@, b.name@)
}

/// RO-4 and RO-5. One entry ahead of another by its first place in a list of
/// children. An entry the list holds is ahead of one it does not hold.
pub closed spec fn spec_by_place(children: Seq<u64>) -> spec_fn(TreeRoom, TreeRoom) -> bool {
    |a: TreeRoom, b: TreeRoom|
        spec_first_place(children, a.room) < spec_first_place(children, b.room)
}

/// The entries of a list as [`tree_rows`](crate::room_tree::tree_rows) takes
/// them, without their names.
pub open spec fn spec_rooms(list: Seq<NamedRoom>) -> Seq<TreeRoom> {
    list.map_values(|entry: NamedRoom| TreeRoom { room: entry.room, space: entry.space })
}

/// RO-4 and RO-5. The walk down the tree in the order of each space: the walk
/// of component 41 (`room_tree`'s `spec_walk`, whose arguments these are),
/// but that what an open space places, its plain rooms and then those of its
/// subspaces that have no place yet, is placed in that space's own order.
/// Only the children list of a space that is drawn, and is open, is read.
/// Where `waiting` and `plain` have an entry makes no difference.
closed spec fn spec_own_walk(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow>
    decreases pending.len() + waiting.len(),
    via lemma_ro6_the_walk_ends
{
    if pending.len() == 0 {
        Seq::empty()
    } else {
        let row = pending.first();
        let rest = pending.drop_first();
        if row.open {
            let depth = (row.depth + 1) as usize;
            let parent = Some(row.room);
            let ahead = spec_by_place(spec_children_of(spaces, row.room));
            let rooms = spec_in_order(spec_split(plain, spaces, row.room, true), ahead);
            let subspaces = spec_in_order(spec_split(waiting, spaces, row.room, true), ahead);
            seq![row] + spec_rows(rooms, depth, closed, parent) + spec_own_walk(
                spec_rows(subspaces, depth, closed, parent) + rest,
                spec_split(waiting, spaces, row.room, false),
                plain,
                spaces,
                closed,
            )
        } else {
            seq![row] + spec_own_walk(rest, waiting, plain, spaces, closed)
        }
    }
}

/// RO-4 and RO-5. The rows of the tree in the order of each space, for the
/// tab's own entries in the order they are to stand in: `spec_tree_rows`
/// with the walk above.
pub closed spec fn spec_own_rows(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let taken = spec_root_taken(root);
    let own = spec_fresh(top, taken);
    let placed = taken + top.map_values(|entry: TreeRoom| entry.room);
    spec_rows(spec_of_kind(own, false), 0, closed, None) + spec_own_walk(
        spec_rows(spec_of_kind(own, true), 0, closed, None),
        spec_of_kind(spec_fresh(rooms, placed), true),
        spec_of_kind(spec_fresh(rooms, taken), false),
        spaces,
        closed,
    )
}

/// RO-1 to RO-5. The rows of the tree under an order:
///
/// - `Recent`: the tree of the lists as given;
/// - `Name`: the tree of the lists sorted by name;
/// - `Space`: the tree with the tab's entries in the browsed space's own
///   order, and the children of every other space in that space's.
pub closed spec fn spec_ordered_rows(
    order: RoomOrder,
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    match order {
        RoomOrder::Recent => spec_tree_rows(
            root,
            spec_rooms(top),
            spec_rooms(rooms),
            spaces,
            closed,
        ),
        RoomOrder::Name => spec_tree_rows(
            root,
            spec_rooms(spec_in_order(top, spec_by_name())),
            spec_rooms(spec_in_order(rooms, spec_by_name())),
            spaces,
            closed,
        ),
        RoomOrder::Space => {
            let own = match root {
                Some(space) => spec_in_order(
                    spec_rooms(top),
                    spec_by_place(spec_children_of(spaces, space)),
                ),
                None => spec_rooms(top),
            };
            spec_own_rows(root, own, spec_rooms(rooms), spaces, closed)
        },
    }
}

/// RO-3, in other words than `spec_name_before`: whether two names are the
/// same up to some place, where the first ends and the second goes on, or
/// has a lower code point than the second.
pub open spec fn spec_reads_first(one: Seq<u32>, other: Seq<u32>) -> bool {
    exists|k: int|
        0 <= k <= one.len() && k < other.len() && #[trigger] one.take(k) =~= other.take(k) && (k
            == one.len() || one[k] < other[k])
}

/// RO-3. Whether a list has an entry of one key that stands before every
/// entry of another: its name reads first, or the names are the same and it
/// is listed first.
pub open spec fn spec_named_first(list: Seq<NamedRoom>, one: u64, other: u64) -> bool {
    exists|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).room == one && forall|j: int|
            0 <= j < list.len() && (#[trigger] list[j]).room == other ==> spec_reads_first(
                list[i].name@,
                list[j].name@,
            ) || (list[i].name@ =~= list[j].name@ && i < j)
}

/// RO-4 and RO-5. Whether the children list of entry `i` of `spaces` has the
/// room at place `x`.
pub open spec fn spec_listed_at(spaces: Seq<SpaceChildren>, i: int, x: int, room: u64) -> bool {
    &&& 0 <= i < spaces.len()
    &&& 0 <= x < spaces[i].children@.len()
    &&& spaces[i].children@[x] == room
}

/// RO-4 and RO-5. Whether a space lists one room, and before the first place
/// where it lists another, if it lists that at all.
pub open spec fn spec_child_first(
    spaces: Seq<SpaceChildren>,
    space: u64,
    one: u64,
    other: u64,
) -> bool {
    exists|i: int, x: int| #[trigger]
        spec_listed_at(spaces, i, x, one) && spaces[i].space == space && forall|j: int, y: int|
         #[trigger]
            spec_listed_at(spaces, j, y, other) && spaces[j].space == space ==> i < j || (i == j
                && x < y)
}

/// RO-1. Whether a room has a row.
pub open spec fn spec_has_row(rows: Seq<TreeRow>, room: u64) -> bool {
    exists|a: int| 0 <= a < rows.len() && (#[trigger] rows[a]).room == room
}

/// RO-1. Whether a plain room has a row directly under a parent, or among the
/// tab's own where the parent is `None`.
pub open spec fn spec_has_plain_row(rows: Seq<TreeRow>, room: u64, parent: Option<u64>) -> bool {
    exists|a: int|
        0 <= a < rows.len() && (#[trigger] rows[a]).room == room && !rows[a].space && rows[a].parent
            == parent
}

/// RO-7. The order after an order: recent, name, space, and round again.
pub closed spec fn spec_next_order(order: RoomOrder) -> RoomOrder {
    match order {
        RoomOrder::Recent => RoomOrder::Name,
        RoomOrder::Name => RoomOrder::Space,
        RoomOrder::Space => RoomOrder::Recent,
    }
}

/// RO-8. The settings file a change is written to: the account's where it
/// sets the setting already, and otherwise the profile's.
pub closed spec fn spec_write_scope(set_in_account: bool, set_in_profile: bool) -> WriteScope {
    match (set_in_account, set_in_profile) {
        (true, _) => WriteScope::Account,
        (false, _) => WriteScope::Profile,
    }
}

/// RO-9. Whom the line of a room's latest message names. A message has its
/// sender's name before it; an emote and a happening begin with the name; an
/// invitation names nobody.
pub closed spec fn spec_latest_names(says: LatestSays) -> LatestNames {
    match says {
        LatestSays::Message => LatestNames::Before,
        LatestSays::Emote => LatestNames::Begins,
        LatestSays::Happening => LatestNames::Begins,
        LatestSays::Invitation => LatestNames::Nobody,
    }
}

/// RO-10. Whether the tooltip of a row shows the room's latest message:
/// always, never, or exactly where the row shows it too.
pub closed spec fn spec_tip_shows(tips: LatestTips, row_shows: bool) -> bool {
    match tips {
        LatestTips::Always => true,
        LatestTips::AsRows => row_shows,
        LatestTips::Never => false,
    }
}

/// An order of the navigator's rooms, the values of the setting
/// `interface.navigator.sort` (D175).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomOrder {
    /// The order of the account's room list, by latest activity.
    Recent,
    /// By name.
    Name,
    /// As each space orders its children. A tab that is no space keeps the
    /// recent order.
    Space,
}

/// One room or space of the browsed account, with the name it is sorted by.
pub struct NamedRoom {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the room is a space.
    pub space: bool,
    /// The room's name with its case folded, as code points. It is read only
    /// under `RoomOrder::Name` and may be empty under any other.
    pub name: Vec<u32>,
}

/// The settings file a button of the navigator writes (D175).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WriteScope {
    /// The browsed account's own file.
    Account,
    /// The file of the account's profile.
    Profile,
}

/// What a room's latest message is, for the line under the room's name
/// (D452).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LatestSays {
    /// What someone sent: a text, a notice, a picture or another file, a
    /// place, a sticker, a poll or a call.
    Message,
    /// An emote (`m.emote`): what its sender does, told of them.
    Emote,
    /// What happened with a person: the account joined, or someone asks to
    /// join.
    Happening,
    /// An invitation the account has not answered.
    Invitation,
}

/// Whom the line under a room's name names, and where (D452). The name is
/// that of the message's sender, or of the person a happening is told of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LatestNames {
    /// Nobody.
    Nobody,
    /// The name stands before what the line says, apart from it: "name:
    /// message".
    Before,
    /// The line is a sentence that begins with the name: "name waves", "name
    /// joined".
    Begins,
}

/// Where the tooltip of a row of the navigator shows the room's latest
/// message, the values of the setting `interface.navigator.tooltips` (D1404).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LatestTips {
    /// On every row.
    Always,
    /// On a row that shows the message itself, cut to fit.
    AsRows,
    /// On none.
    Never,
}

/// Decides the rows of the navigator's room tree under an order, top to
/// bottom. The other arguments are those of
/// [`tree_rows`](crate::room_tree::tree_rows), which says what they must
/// hold: `root` is the browsed space, `None` on a pinned tab; `top` the tab's
/// own entries and `rooms` every room the account has not left, both in the
/// recent order; `spaces` the direct children of each joined space; and
/// `closed` the spaces the user folded.
///
/// Beside that, each `children` must be in its space's own order, with the
/// children known only by their own `m.space.parent` after the others, which
/// matters under `Space` alone. In which order `spaces` has the spaces makes
/// no difference, as long as each has one entry; several entries for one
/// space are read one after the other. Names must be folded where the order
/// is `Name`.
///
/// - RO-1: under every order the rows are those of a tree of the same
///   entries, listed in another order, in which the plain rooms side by side
///   under one space may change places. So a row deeper than 0 stands under
///   its parent, an open space that holds it; side by side plain rooms stand
///   before spaces; a parent and a room name one row; and RT-1 to RT-6 and
///   RT-12 hold but for the order RT-3 gives below the kinds.
/// - RO-2: `Recent` gives the tree of the lists as given.
/// - RO-3: `Name` sorts side by side entries of one kind by name, code point
///   by code point, a name before the longer names it begins; entries with
///   the same name keep the recent order.
/// - RO-4: `Space` sorts the plain rooms directly under a space by their
///   first place in that space's children list, for each space on its own,
///   and the browsed space's own entries by its list, those it does not hold
///   last, in the recent order. On a pinned tab depth 0 keeps the recent
///   order.
/// - RO-5: `Space` sorts the subspaces directly under a space by their first
///   place in that space's children list too, whatever other spaces hold
///   them. A subspace that two open spaces hold stands under the first of
///   them from the top, as the rows then stand (RT-2). A space that has no
///   row and is not the one browsed, or that is folded, orders nothing.
/// - RO-6: the function has no precondition, ends on a space graph with
///   cycles and never panics.
pub fn ordered_rows(
    order: RoomOrder,
    root: Option<u64>,
    top: &[NamedRoom],
    rooms: &[NamedRoom],
    spaces: &[SpaceChildren],
    closed: &[u64],
) -> (rows: Vec<TreeRow>)
    ensures
        rows@ == spec_ordered_rows(order, root, top@, rooms@, spaces@, closed@),
        // RO-2. The recent order is the tree of the lists as given.
        order is Recent ==> rows@ == spec_tree_rows(
            root,
            spec_rooms(top@),
            spec_rooms(rooms@),
            spaces@,
            closed@,
        ),
        // RO-1. Only the tab's own rows have no parent.
        forall|a: int|
            0 <= a < rows@.len() ==> ((#[trigger] rows@[a]).parent is None <==> rows@[a].depth
                == 0),
        // RO-1. Any other row stands under its parent, an open space whose
        // children list holds it.
        forall|b: int|
            0 <= b < rows@.len() && (#[trigger] rows@[b]).depth > 0 ==> exists|a: int| #[trigger]
                spec_stands_under(rows@, a, b) && rows@[a].open && rows@[b].parent == Some(
                    rows@[a].room,
                ) && spec_child(spaces@, rows@[a].room, rows@[b].room),
        // RO-1. Side by side no plain room stands after a space.
        forall|a: int, b: int| #[trigger]
            spec_side_by_side(rows@, a, b) && rows@[a].space ==> rows@[b].space,
        // RO-1. A parent and a room name one row, and a space has one row.
        forall|a: int, b: int|
            0 <= a < b < rows@.len() && (#[trigger] rows@[a]).room == (#[trigger] rows@[b]).room
                ==> rows@[a].parent != rows@[b].parent && !(rows@[a].space && rows@[b].space),
        // RO-1. The browsed space has no row, and a row is open exactly when
        // it is a space that is not folded.
        forall|a: int|
            0 <= a < rows@.len() ==> root != Some((#[trigger] rows@[a]).room) && (rows@[a].open
                <==> rows@[a].space && !closed@.contains(rows@[a].room)),
{
    let rows = match order {
        RoomOrder::Recent => {
            let top = sorting::as_given(top);
            let rooms = sorting::as_given(rooms);
            room_tree::tree_rows(root, top.as_slice(), rooms.as_slice(), spaces, closed)
        },
        RoomOrder::Name => {
            let top = sorting::by_name(top);
            let rooms = sorting::by_name(rooms);
            room_tree::tree_rows(root, top.as_slice(), rooms.as_slice(), spaces, closed)
        },
        RoomOrder::Space => {
            let top = sorting::as_given(top);
            let rooms = sorting::as_given(rooms);
            walk::own_rows(root, top.as_slice(), rooms.as_slice(), spaces, closed)
        },
    };
    proof {
        assert(rooms@.len() == rooms.len());
        let lists = lemma_a_tree_of_the_lists(order, root, top@, rooms@, spaces@, closed@);
        tree::lemma_rooms_of_the_same(lists.1, rooms@);
        tree::lemma_alike_contract(
            root,
            spec_rooms(lists.0),
            spec_rooms(lists.1),
            spaces@,
            closed@,
            rows@,
        );
    }
    rows
}

/// Decides the order the navigator's sort button goes on to
/// (`navigator::NextSort`).
///
/// RO-7: from recent to name, from name to space, and from space to recent
/// again, so each order has its turn. The function has no precondition and
/// never panics.
pub fn next_order(order: RoomOrder) -> (next: RoomOrder)
    ensures
        next == spec_next_order(order),
        order is Recent ==> next is Name,
        order is Name ==> next is Space,
        order is Space ==> next is Recent,
{
    match order {
        RoomOrder::Recent => RoomOrder::Name,
        RoomOrder::Name => RoomOrder::Space,
        RoomOrder::Space => RoomOrder::Recent,
    }
}

/// Decides which settings file a button of the navigator writes, from
/// whether the browsed account's own file sets the setting now and whether
/// its profile's file does.
///
/// RO-8: the account's file exactly when it sets the setting, whatever the
/// profile's does, and the profile's otherwise, also where neither sets it
/// and the value comes from the application's settings or the default. So a
/// change is never hidden behind an account's own value. The function has no
/// precondition and never panics.
pub fn write_scope(set_in_account: bool, set_in_profile: bool) -> (scope: WriteScope)
    ensures
        scope == spec_write_scope(set_in_account, set_in_profile),
        set_in_account ==> scope is Account,
        !set_in_account && set_in_profile ==> scope is Profile,
        !set_in_account && !set_in_profile ==> scope is Profile,
{
    let _ = set_in_profile;
    if set_in_account {
        WriteScope::Account
    } else {
        WriteScope::Profile
    }
}

/// Decides whom the line under a room's name names, while the rows show each
/// room's latest message (`interface.navigator.rows = preview`, D175, D452). `says` is
/// what the message is.
///
/// RO-9: a message has its sender's name before it, an emote and a happening
/// begin with the name, and an invitation names nobody. This holds in every
/// room alike, a direct room too, and whoever the sender is, the account
/// itself too. The function has no precondition and never panics.
pub fn latest_names(says: LatestSays) -> (names: LatestNames)
    ensures
        names == spec_latest_names(says),
        // RO-9 again, by the answer: exactly when each is given.
        names is Before <==> says is Message,
        names is Begins <==> says is Emote || says is Happening,
        names is Nobody <==> says is Invitation,
{
    match says {
        LatestSays::Message => LatestNames::Before,
        LatestSays::Emote | LatestSays::Happening => LatestNames::Begins,
        LatestSays::Invitation => LatestNames::Nobody,
    }
}

/// Decides whether the tooltip of a row of the navigator shows the room's
/// latest message (D1404). `tips` is the setting `interface.navigator.tooltips`, and
/// `row_shows` whether the row itself shows that message now, cut to fit.
///
/// RO-10: with `AsRows` a tooltip puts no message on the screen that the list
/// keeps off it. It shows one exactly where the row does; with `Always` it
/// shows one whatever the row does, and with `Never` none. The function has
/// no precondition and never panics.
pub fn tip_shows(tips: LatestTips, row_shows: bool) -> (shows: bool)
    ensures
        shows == spec_tip_shows(tips, row_shows),
        // RO-10 again, by what the row does: a message that the row does not
        // show is in its tooltip only where every tooltip has one, and one
        // that it shows is missing only where none has.
        !row_shows ==> (shows <==> tips is Always),
        row_shows ==> (!shows <==> tips is Never),
{
    match tips {
        LatestTips::Always => true,
        LatestTips::AsRows => row_shows,
        LatestTips::Never => false,
    }
}

/// RO-1. What an order changes. The two lists answered hold the entries of
/// `top` and `rooms`, each as often; and the rows are the rows of their tree,
/// each as often. Place by place the two have the same kind, depth and
/// parent, and every space and every entry of the tab stands where the tree
/// has it: all that has moved is a plain room among those directly under the
/// same space. RT-12's bound carries over with the rows: it counts them and
/// the open ones.
pub proof fn lemma_ro1_the_tree_of_the_lists_in_another_order(
    order: RoomOrder,
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> (lists: (Seq<NamedRoom>, Seq<NamedRoom>))
    requires
        rooms.len() <= usize::MAX,
    ensures
        lists.0.to_multiset() == top.to_multiset(),
        lists.1.to_multiset() == rooms.to_multiset(),
        ({
            let rows = spec_ordered_rows(order, root, top, rooms, spaces, closed);
            let tree = spec_tree_rows(
                root,
                spec_rooms(lists.0),
                spec_rooms(lists.1),
                spaces,
                closed,
            );
            &&& rows.to_multiset() == tree.to_multiset()
            &&& rows.len() == tree.len()
            &&& forall|k: int|
                0 <= k < rows.len() ==> {
                    &&& (#[trigger] rows[k]).space == tree[k].space
                    &&& rows[k].depth == tree[k].depth
                    &&& rows[k].parent == tree[k].parent
                    &&& rows[k].space || rows[k].depth == 0 ==> rows[k] == tree[k]
                }
        }),
{
    lemma_a_tree_of_the_lists(order, root, top, rooms, spaces, closed)
}

/// RO-1. The lists of entries whose tree the rows under an order are.
proof fn lemma_a_tree_of_the_lists(
    order: RoomOrder,
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> (lists: (Seq<NamedRoom>, Seq<NamedRoom>))
    requires
        rooms.len() <= usize::MAX,
    ensures
        lists.0.to_multiset() == top.to_multiset(),
        lists.1.to_multiset() == rooms.to_multiset(),
        tree::spec_alike(
            spec_ordered_rows(order, root, top, rooms, spaces, closed),
            spec_tree_rows(root, spec_rooms(lists.0), spec_rooms(lists.1), spaces, closed),
        ),
{
    match order {
        RoomOrder::Recent => (top, rooms),
        RoomOrder::Name => {
            sorting::lemma_in_order(top, spec_by_name());
            sorting::lemma_in_order(rooms, spec_by_name());
            (spec_in_order(top, spec_by_name()), spec_in_order(rooms, spec_by_name()))
        },
        RoomOrder::Space => {
            let own = match root {
                Some(space) => tree::lemma_named_by_place(top, spec_children_of(spaces, space)),
                None => top,
            };
            let keys = tree::lemma_own_tree(
                root,
                spec_rooms(own),
                spec_rooms(rooms),
                spaces,
                closed,
            );
            (own, tree::lemma_named_by_place(rooms, keys))
        },
    }
}

/// RO-1. Changing the order hides no room and shows no other: a room has a
/// row under an order exactly when it has one in the recent order, and a
/// plain room under exactly the same spaces. Only a subspace that two open
/// spaces hold may stand under the other of them, since its place is under
/// the first from the top (RT-2). The entries of one key must agree on
/// whether it is a space.
pub proof fn lemma_ro1_every_order_shows_the_same_rooms(
    order: RoomOrder,
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        rooms.len() <= usize::MAX,
        forall|i: int, j: int|
            0 <= i < (top + rooms).len() && 0 <= j < (top + rooms).len() && (#[trigger] (top
                + rooms)[i]).room == (#[trigger] (top + rooms)[j]).room ==> (top + rooms)[i].space
                == (top + rooms)[j].space,
    ensures
        ({
            let rows = spec_ordered_rows(order, root, top, rooms, spaces, closed);
            let recent = spec_tree_rows(root, spec_rooms(top), spec_rooms(rooms), spaces, closed);
            &&& forall|room: u64| #[trigger] spec_has_row(rows, room) == spec_has_row(recent, room)
            &&& forall|room: u64, parent: Option<u64>| #[trigger]
                spec_has_plain_row(rows, room, parent) == spec_has_plain_row(recent, room, parent)
        }),
{
    let rows = spec_ordered_rows(order, root, top, rooms, spaces, closed);
    let recent = spec_tree_rows(root, spec_rooms(top), spec_rooms(rooms), spaces, closed);
    let lists = lemma_a_tree_of_the_lists(order, root, top, rooms, spaces, closed);
    tree::lemma_rooms_of_the_same(lists.0, top);
    tree::lemma_rooms_of_the_same(lists.1, rooms);
    tree::lemma_agree(top, rooms);
    tree::lemma_shown_in_another_order(
        root,
        spec_rooms(lists.0),
        spec_rooms(lists.1),
        spec_rooms(top),
        spec_rooms(rooms),
        spaces,
        closed,
        rows,
        recent,
    );
    tree::lemma_shown_in_another_order(
        root,
        spec_rooms(top),
        spec_rooms(rooms),
        spec_rooms(lists.0),
        spec_rooms(lists.1),
        spaces,
        closed,
        recent,
        rows,
    );
}

/// RO-3. Two rows of one kind side by side under `Name`: the first's name
/// reads first, or the two have one name and the first is listed first, in
/// `top` for the tab's own entries and in `rooms` below them. Of a key listed
/// twice, the entry whose name reads first counts.
pub proof fn lemma_ro3_side_by_side_by_name(
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let rows = spec_ordered_rows(RoomOrder::Name, root, top, rooms, spaces, closed);
            spec_side_by_side(rows, a, b) && rows[a].space == rows[b].space
        }),
    ensures
        ({
            let rows = spec_ordered_rows(RoomOrder::Name, root, top, rooms, spaces, closed);
            let list = if rows[a].depth == 0 {
                top
            } else {
                rooms
            };
            spec_named_first(list, rows[a].room, rows[b].room)
        }),
{
    let rows = spec_ordered_rows(RoomOrder::Name, root, top, rooms, spaces, closed);
    let by_name = spec_by_name();
    let list = if rows[a].depth == 0 {
        top
    } else {
        rooms
    };
    let (one, other) = (rows[a].room, rows[b].room);
    let ordered = spec_in_order(list, by_name);
    sorting::lemma_in_order(top, by_name);
    sorting::lemma_in_order(rooms, by_name);
    lemma_rt3_plain_rooms_first_then_the_lists_order(
        root,
        spec_rooms(spec_in_order(top, by_name)),
        spec_rooms(spec_in_order(rooms, by_name)),
        spaces,
        closed,
        a,
        b,
    );
    let i = choose|i: int|
        0 <= i < ordered.len() && (#[trigger] spec_rooms(ordered)[i]).room == one && forall|j: int|
            0 <= j < ordered.len() && (#[trigger] spec_rooms(ordered)[j]).room == other ==> i < j;
    let is_one = |entry: NamedRoom| entry.room == one;
    let is_other = |entry: NamedRoom| entry.room == other;
    assert(is_one(ordered[i]));
    assert forall|j: int| 0 <= j < ordered.len() && is_other(#[trigger] ordered[j]) implies i
        < j by {
        assert(spec_rooms(ordered)[j].room == other);
    }
    sorting::lemma_by_name_orders();
    let k = sorting::lemma_first_as_given(list, by_name, is_one, is_other);
    assert(list[k].room == one);
    assert forall|j: int|
        0 <= j < list.len() && (#[trigger] list[j]).room == other implies spec_reads_first(
        list[k].name@,
        list[j].name@,
    ) || (list[k].name@ =~= list[j].name@ && k < j) by {
        assert(is_other(list[j]));
        sorting::lemma_names(list[k].name@, list[j].name@, list[j].name@);
        if by_name(list[k], list[j]) {
            let at = sorting::lemma_reads_first(list[k].name@, list[j].name@);
        }
    }
}

/// RO-3, in values: the order of two names. The empty name comes before every
/// other, a name before the longer ones it begins, and otherwise the first
/// code point that differs decides, whatever the lengths; no name comes
/// before itself. A code point above `U+FFFF` comes after one below, as it
/// would not in UTF-16.
pub proof fn lemma_ro3_names_in_values()
    ensures
        spec_name_before(Seq::<u32>::empty(), seq![97u32]),
        !spec_name_before(seq![97u32], Seq::<u32>::empty()),
        !spec_name_before(Seq::<u32>::empty(), Seq::<u32>::empty()),
        spec_name_before(seq![97u32], seq![97u32, 98]),
        !spec_name_before(seq![97u32, 98], seq![97u32]),
        spec_name_before(seq![97u32, 98], seq![98u32]),
        !spec_name_before(seq![98u32], seq![97u32, 98]),
        spec_name_before(seq![97u32, 97, 122], seq![97u32, 98]),
        !spec_name_before(seq![97u32, 98], seq![97u32, 97, 122]),
        !spec_name_before(seq![97u32, 98], seq![97u32, 98]),
        spec_name_before(seq![0xFF21u32], seq![0x1F600u32]),
{
    reveal_with_fuel(spec_name_before, 4);
    assert(seq![97u32].drop_first() =~= Seq::empty());
    assert(seq![97u32, 98].drop_first() =~= seq![98u32]);
    assert(seq![98u32].drop_first() =~= Seq::empty());
    assert(seq![97u32, 97, 122].drop_first() =~= seq![97u32, 122]);
}

/// RO-4. Two plain rooms side by side under `Space`. Under a space, the first
/// stands before the second in that space's own children list. Of the tab's
/// own entries, plain or both spaces, the browsed space's list has the first
/// before the second, or has the first and not the second; or it has neither,
/// and `top` lists the first before the second. On a pinned tab `top` alone
/// decides.
pub proof fn lemma_ro4_side_by_side_in_the_spaces_order(
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
            spec_side_by_side(rows, a, b) && rows[a].space == rows[b].space
        }),
    ensures
        ({
            let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
            let (one, other) = (rows[a].room, rows[b].room);
            let listed = spec_listed_first(spec_rooms(top), one, other);
            &&& rows[a].depth > 0 && !rows[a].space ==> rows[a].parent == rows[b].parent
                && rows[a].parent is Some && spec_child_first(spaces, rows[a].parent->0, one, other)
            &&& rows[a].depth == 0 && root is None ==> listed
            &&& rows[a].depth == 0 && root is Some ==> {
                ||| spec_child_first(spaces, root->0, one, other)
                ||| listed && !spec_child(spaces, root->0, one) && !spec_child(
                    spaces,
                    root->0,
                    other,
                )
            }
        }),
{
    let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
    let own = match root {
        Some(space) => spec_in_order(
            spec_rooms(top),
            spec_by_place(spec_children_of(spaces, space)),
        ),
        None => spec_rooms(top),
    };
    if rows[a].depth > 0 {
        tree::lemma_side_by_side_below(root, own, spec_rooms(rooms), spaces, closed, a, b);
    } else {
        tree::lemma_side_by_side_above(root, own, spec_rooms(rooms), spaces, closed, a, b);
        if let Some(space) = root {
            tree::lemma_listed_in_order(spec_rooms(top), spaces, space, rows[a].room, rows[b].room);
        }
    }
}

/// RO-5. Two subspaces side by side under a space, under `Space`: the first
/// stands before the second in the children list of the space both stand
/// under, whatever another list holds.
pub proof fn lemma_ro5_subspaces_in_their_parents_order(
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
            spec_side_by_side(rows, a, b) && rows[a].space && rows[b].space && rows[a].depth > 0
        }),
    ensures
        ({
            let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
            &&& rows[a].parent == rows[b].parent && rows[a].parent is Some
            &&& spec_child_first(spaces, rows[a].parent->0, rows[a].room, rows[b].room)
        }),
{
    let own = match root {
        Some(space) => spec_in_order(
            spec_rooms(top),
            spec_by_place(spec_children_of(spaces, space)),
        ),
        None => spec_rooms(top),
    };
    tree::lemma_side_by_side_below(root, own, spec_rooms(rooms), spaces, closed, a, b);
}

/// RO-5. A space that has no open row, and is not the one browsed, orders
/// nothing: under `Space`, two groups of children lists give the same rows
/// when they agree on the browsed space's list and on that of every space
/// open in the first tree. What any other space lists, in which order, and
/// where its entry stands makes no difference.
pub proof fn lemma_ro5_a_space_with_no_open_row_orders_nothing(
    root: Option<u64>,
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    others: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        root is Some ==> spec_children_of(others, root->0) =~= spec_children_of(spaces, root->0),
        ({
            let rows = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
            forall|a: int|
                0 <= a < rows.len() && (#[trigger] rows[a]).open ==> spec_children_of(
                    others,
                    rows[a].room,
                ) =~= spec_children_of(spaces, rows[a].room)
        }),
    ensures
        spec_ordered_rows(RoomOrder::Space, root, top, rooms, others, closed) =~= spec_ordered_rows(
            RoomOrder::Space,
            root,
            top,
            rooms,
            spaces,
            closed,
        ),
{
    let own = match root {
        Some(space) => spec_in_order(
            spec_rooms(top),
            spec_by_place(spec_children_of(spaces, space)),
        ),
        None => spec_rooms(top),
    };
    let rows = spec_own_rows(root, own, spec_rooms(rooms), spaces, closed);
    let first = spec_first_rows(root, own, closed);
    let walk = spec_own_walk(
        spec_first_spaces(root, own, closed),
        spec_first_waiting(root, own, spec_rooms(rooms)),
        spec_account_plain(root, spec_rooms(rooms)),
        spaces,
        closed,
    );
    let drawn = spec_ordered_rows(RoomOrder::Space, root, top, rooms, spaces, closed);
    assert(drawn == rows);
    assert(rows == first + walk);
    assert forall|a: int| 0 <= a < walk.len() && (#[trigger] walk[a]).open implies spec_children_of(
        others,
        walk[a].room,
    ) =~= spec_children_of(spaces, walk[a].room) by {
        let at = first.len() + a;
        assert(0 <= at < drawn.len());
        assert(drawn[at] == walk[a]);
        assert(drawn[at].open);
    }
    tree::lemma_walk_reads_open_spaces(
        spec_first_spaces(root, own, closed),
        spec_first_waiting(root, own, spec_rooms(rooms)),
        spec_account_plain(root, spec_rooms(rooms)),
        spaces,
        others,
        closed,
    );
}

/// Whether an entry is a room or space with a name, in values.
pub open spec fn spec_entry(entry: NamedRoom, room: u64, space: bool, name: Seq<u32>) -> bool {
    entry.room == room && entry.space == space && entry.name@ =~= name
}

/// RO-1 to RO-5, in values. The browsed space 1 holds, in its own order, the
/// space 20, room 3, the space 10 and room 2; 10 holds rooms 4 and 5 and the
/// space 30; 20 holds the spaces 40 and 30 and rooms 5 and 4; 30 holds room
/// 6. By latest activity the tab lists 2 ("b"), 10 ("z"), 9 ("ab"), 3 ("a")
/// and 20 ("y"), of which 1's list does not hold 9 yet; and the account 5
/// ("d"), 2, 40 ("x"), 10, 9, 4 ("c"), 30 ("w"), 3, 20 and 6 ("e").
///
/// - `Recent`: as `top` and `rooms` list them. 30 stands under 10, the first
///   open space that holds it.
/// - `Name`: 3, 9, 2 by name, and 20 before 10, so that 30 stands under 20.
/// - `Space`: 3 before 2 as 1 has them, and 9 last; 20 before 10; 5 before 4
///   under 20 and 4 before 5 under 10, each as that space has them. Under 20
///   the subspace 40 stands before 30, as 20 lists them; that 10 holds 30 too
///   makes no difference, since 20 comes first and 30 stands under it.
/// - `Space` with 10 folded: its rows go, and no other changes.
/// - `Space` on a pinned tab: the tab's entries stay in the recent order, and
///   what is under a space takes that space's order.
pub proof fn lemma_ro_cases(top: Seq<NamedRoom>, rooms: Seq<NamedRoom>, spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 4,
        spaces[0].space == 1 && spaces[0].children@ == seq![20u64, 3, 10, 2],
        spaces[1].space == 10 && spaces[1].children@ == seq![4u64, 5, 30],
        spaces[2].space == 20 && spaces[2].children@ == seq![40u64, 30, 5, 4],
        spaces[3].space == 30 && spaces[3].children@ == seq![6u64],
        top.len() == 5,
        spec_entry(top[0], 2, false, seq![98u32]),
        spec_entry(top[1], 10, true, seq![122u32]),
        spec_entry(top[2], 9, false, seq![97u32, 98]),
        spec_entry(top[3], 3, false, seq![97u32]),
        spec_entry(top[4], 20, true, seq![121u32]),
        rooms.len() == 10,
        spec_entry(rooms[0], 5, false, seq![100u32]),
        spec_entry(rooms[1], 2, false, seq![98u32]),
        spec_entry(rooms[2], 40, true, seq![120u32]),
        spec_entry(rooms[3], 10, true, seq![122u32]),
        spec_entry(rooms[4], 9, false, seq![97u32, 98]),
        spec_entry(rooms[5], 4, false, seq![99u32]),
        spec_entry(rooms[6], 30, true, seq![119u32]),
        spec_entry(rooms[7], 3, false, seq![97u32]),
        spec_entry(rooms[8], 20, true, seq![121u32]),
        spec_entry(rooms[9], 6, false, seq![101u32]),
    ensures
        ({
            let plain = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: false, depth, open: false, parent };
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let folded = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: false, parent };
            &&& spec_ordered_rows(RoomOrder::Recent, Some(1), top, rooms, spaces, seq![]) =~= seq![
                plain(2, 0, None),
                plain(9, 0, None),
                plain(3, 0, None),
                opened(10, 0, None),
                plain(5, 1, Some(10)),
                plain(4, 1, Some(10)),
                opened(30, 1, Some(10)),
                plain(6, 2, Some(30)),
                opened(20, 0, None),
                plain(5, 1, Some(20)),
                plain(4, 1, Some(20)),
                opened(40, 1, Some(20)),
            ]
            &&& spec_ordered_rows(RoomOrder::Name, Some(1), top, rooms, spaces, seq![]) =~= seq![
                plain(3, 0, None),
                plain(9, 0, None),
                plain(2, 0, None),
                opened(20, 0, None),
                plain(4, 1, Some(20)),
                plain(5, 1, Some(20)),
                opened(30, 1, Some(20)),
                plain(6, 2, Some(30)),
                opened(40, 1, Some(20)),
                opened(10, 0, None),
                plain(4, 1, Some(10)),
                plain(5, 1, Some(10)),
            ]
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, spaces, seq![]) =~= seq![
                plain(3, 0, None),
                plain(2, 0, None),
                plain(9, 0, None),
                opened(20, 0, None),
                plain(5, 1, Some(20)),
                plain(4, 1, Some(20)),
                opened(40, 1, Some(20)),
                opened(30, 1, Some(20)),
                plain(6, 2, Some(30)),
                opened(10, 0, None),
                plain(4, 1, Some(10)),
                plain(5, 1, Some(10)),
            ]
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, spaces, seq![10]) =~= seq![
                plain(3, 0, None),
                plain(2, 0, None),
                plain(9, 0, None),
                opened(20, 0, None),
                plain(5, 1, Some(20)),
                plain(4, 1, Some(20)),
                opened(40, 1, Some(20)),
                opened(30, 1, Some(20)),
                plain(6, 2, Some(30)),
                folded(10, 0, None),
            ]
            &&& spec_ordered_rows(RoomOrder::Space, None, top, rooms, spaces, seq![]) =~= seq![
                plain(2, 0, None),
                plain(9, 0, None),
                plain(3, 0, None),
                opened(10, 0, None),
                plain(4, 1, Some(10)),
                plain(5, 1, Some(10)),
                opened(30, 1, Some(10)),
                plain(6, 2, Some(30)),
                opened(20, 0, None),
                plain(5, 1, Some(20)),
                plain(4, 1, Some(20)),
                opened(40, 1, Some(20)),
            ]
        }),
{
    let kids = cases::spec_case_kids();
    let given = spec_rooms(top);
    let list = spec_rooms(rooms);
    assert forall|i: int| 0 <= i < kids.len() implies (#[trigger] kids[i]).0 == spaces[i].space
        && kids[i].1 == spaces[i].children@ by {}
    assert(cases::spec_named(top) =~= cases::spec_case_top());
    assert(cases::spec_named(rooms) =~= cases::spec_case_rooms());
    cases::lemma_rooms_by_hand(top);
    cases::lemma_rooms_by_hand(rooms);
    cases::lemma_by_name_by_hand(top);
    cases::lemma_by_name_by_hand(rooms);
    cases::lemma_values();
    let top_by_name = spec_rooms(spec_in_order(top, spec_by_name()));
    let list_by_name = spec_rooms(spec_in_order(rooms, spec_by_name()));
    lemma_tree_by_hand(Some(1), given, list, spaces, kids, seq![]);
    lemma_tree_by_hand(Some(1), top_by_name, list_by_name, spaces, kids, seq![]);
    cases::lemma_own_by_hand(Some(1), top, rooms, spaces, kids, seq![]);
    cases::lemma_own_by_hand(Some(1), top, rooms, spaces, kids, seq![10]);
    cases::lemma_own_by_hand(None, top, rooms, spaces, kids, seq![]);
}

/// Whether an entry of the children lists is a space's with these children,
/// in values.
pub open spec fn spec_lists(entry: SpaceChildren, space: u64, children: Seq<u64>) -> bool {
    entry.space == space && entry.children@ =~= children
}

/// RO-5, in values: another space that lists the same subspaces. The browsed
/// space 1 holds the space 20, which lists its subspaces 40 and then 30. The
/// space 50 is joined too, a tab of its own with no row in this tree, and
/// lists 30 and then 40; both 50 and 30 were active after 40. Under `Space`
/// 40 stands before 30 under 20, whether `spaces` has no entry for 50, has it
/// first, or has it last.
pub proof fn lemma_ro5_cases_another_space_lists_them(
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
    another: SpaceChildren,
)
    requires
        spaces.len() == 2,
        spec_lists(spaces[0], 1, seq![20u64]),
        spec_lists(spaces[1], 20, seq![40u64, 30]),
        spec_lists(another, 50, seq![30u64, 40]),
        top.len() == 1,
        spec_entry(top[0], 20, true, seq![]),
        rooms.len() == 4,
        spec_entry(rooms[0], 50, true, seq![]),
        spec_entry(rooms[1], 30, true, seq![]),
        spec_entry(rooms[2], 40, true, seq![]),
        spec_entry(rooms[3], 20, true, seq![]),
    ensures
        ({
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let rows = seq![opened(20, 0, None), opened(40, 1, Some(20)), opened(30, 1, Some(20))];
            let first = seq![another] + spaces;
            let last = spaces.push(another);
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, spaces, seq![]) =~= rows
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, first, seq![]) =~= rows
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, last, seq![]) =~= rows
        }),
{
    let first = seq![another] + spaces;
    let last = spaces.push(another);
    assert(spec_rooms(top) =~= cases::spec_one_space());
    assert(spec_rooms(rooms) =~= cases::spec_another_rooms());
    cases::lemma_own_by_hand(Some(1), top, rooms, spaces, cases::spec_another_kids(0), seq![]);
    cases::lemma_own_by_hand(Some(1), top, rooms, first, cases::spec_another_kids(1), seq![]);
    cases::lemma_own_by_hand(Some(1), top, rooms, last, cases::spec_another_kids(2), seq![]);
    cases::lemma_another_values();
}

/// RO-5, in values: two subspaces that two open spaces hold below depth 0.
/// The browsed space 1 holds the space 20, which lists 60 and then 70; 60
/// lists 40 and then 30, and 70 lists 30 and then 40. By latest activity 70
/// comes before 60 and 30 before 40, so that in the recent order both would
/// stand under 70.
///
/// - `Space`: 60 comes first, as 20 lists it, so 40 and 30 stand under it, in
///   its order and not in 70's.
/// - `Space` with 60 folded: both stand under 70, in 70's order.
pub proof fn lemma_ro5_cases_shared_below_the_first_level(
    top: Seq<NamedRoom>,
    rooms: Seq<NamedRoom>,
    spaces: Seq<SpaceChildren>,
)
    requires
        spaces.len() == 4,
        spec_lists(spaces[0], 1, seq![20u64]),
        spec_lists(spaces[1], 20, seq![60u64, 70]),
        spec_lists(spaces[2], 60, seq![40u64, 30]),
        spec_lists(spaces[3], 70, seq![30u64, 40]),
        top.len() == 1,
        spec_entry(top[0], 20, true, seq![]),
        rooms.len() == 5,
        spec_entry(rooms[0], 70, true, seq![]),
        spec_entry(rooms[1], 30, true, seq![]),
        spec_entry(rooms[2], 60, true, seq![]),
        spec_entry(rooms[3], 40, true, seq![]),
        spec_entry(rooms[4], 20, true, seq![]),
    ensures
        ({
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let folded = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: false, parent };
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, spaces, seq![]) =~= seq![
                opened(20, 0, None),
                opened(60, 1, Some(20)),
                opened(40, 2, Some(60)),
                opened(30, 2, Some(60)),
                opened(70, 1, Some(20)),
            ]
            &&& spec_ordered_rows(RoomOrder::Space, Some(1), top, rooms, spaces, seq![60]) =~= seq![
                opened(20, 0, None),
                folded(60, 1, Some(20)),
                opened(70, 1, Some(20)),
                opened(30, 2, Some(70)),
                opened(40, 2, Some(70)),
            ]
        }),
{
    let kids = cases::spec_shared_kids();
    assert(spec_rooms(top) =~= cases::spec_one_space());
    assert(spec_rooms(rooms) =~= cases::spec_shared_rooms());
    cases::lemma_own_by_hand(Some(1), top, rooms, spaces, kids, seq![]);
    cases::lemma_own_by_hand(Some(1), top, rooms, spaces, kids, seq![60]);
    cases::lemma_shared_values();
}

/// A list in order has the entries of the list given, one for one.
proof fn lemma_put_len<A>(ordered: Seq<A>, item: A, ahead: spec_fn(A, A) -> bool)
    ensures
        spec_put(ordered, item, ahead).len() == ordered.len() + 1,
    decreases ordered.len(),
{
    if ordered.len() > 0 && ahead(item, ordered.last()) {
        lemma_put_len(ordered.drop_last(), item, ahead);
    }
}

/// A list in order is as long as the list given.
proof fn lemma_in_order_len<A>(given: Seq<A>, ahead: spec_fn(A, A) -> bool)
    ensures
        spec_in_order(given, ahead).len() == given.len(),
    decreases given.len(),
{
    if given.len() > 0 {
        lemma_in_order_len(given.drop_last(), ahead);
        lemma_put_len(spec_in_order(given.drop_last(), ahead), given.last(), ahead);
    }
}

/// RO-6. The walk in the order of each space ends on any space graph, as
/// component 41's does: a waiting space that gets its place moves from one
/// list to the other, and each step draws one.
#[via_fn]
proof fn lemma_ro6_the_walk_ends(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) {
    if pending.len() > 0 {
        let space = pending.first().room;
        lemma_split_len(waiting, spaces, space);
        lemma_in_order_len(
            spec_split(waiting, spaces, space, true),
            spec_by_place(spec_children_of(spaces, space)),
        );
    }
}

/// RO-7. Every order has its turn: from any order the button comes to each of
/// the three within two presses, and back to the first with the third.
pub proof fn lemma_ro7_every_order_has_its_turn(order: RoomOrder)
    ensures
        ({
            let one = spec_next_order(order);
            let two = spec_next_order(one);
            &&& spec_next_order(two) == order
            &&& one != order && two != order && one != two
            &&& order is Recent || one is Recent || two is Recent
            &&& order is Name || one is Name || two is Name
            &&& order is Space || one is Space || two is Space
        }),
{
}

/// RO-9, in values: each of the four kinds of latest message.
pub proof fn lemma_ro9_names_in_values()
    ensures
        spec_latest_names(LatestSays::Message) is Before,
        spec_latest_names(LatestSays::Emote) is Begins,
        spec_latest_names(LatestSays::Happening) is Begins,
        spec_latest_names(LatestSays::Invitation) is Nobody,
{
}

/// RO-10, in values: each setting, for a row that shows the message and for
/// one that does not.
pub proof fn lemma_ro10_tips_in_values()
    ensures
        spec_tip_shows(LatestTips::Always, true),
        spec_tip_shows(LatestTips::Always, false),
        spec_tip_shows(LatestTips::AsRows, true),
        !spec_tip_shows(LatestTips::AsRows, false),
        !spec_tip_shows(LatestTips::Never, true),
        !spec_tip_shows(LatestTips::Never, false),
{
}

} // verus!
