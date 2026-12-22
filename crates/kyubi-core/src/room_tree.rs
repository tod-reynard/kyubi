// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The navigator's room tree: which rows it draws under the browsed tab,
//! with subspaces that fold; which tab and which folds show a given room;
//! and the mark that says whether an account has a panel on screen.
//!
//! Component 41 of [verification.md](../../../docs/verification.md),
//! properties RT-1 to RT-12. The tabs themselves and what a tab lists are
//! [`crate::room_list`]'s.
//!
//! - [`tree_rows`]: the tab's own entries at depth 0, and under each space
//!   that is not folded the rooms its children list holds. A room stands
//!   under every such space (D38), a subspace in one place only;
//! - [`reveal_tab`] and [`opened_for`]: the tab that holds a room, and the
//!   folds without those that hide it, for showing the focused panel's room;
//! - [`presence`]: whether an open panel belongs to a key, and whether one
//!   of them is on screen.
//!
//! Matrix lets a space contain a space above it, or itself, so the children
//! lists are a graph and not a tree. Nothing here relies on their being one.
//!
//! Rooms and spaces are the shell's interned keys, never room IDs.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use crate::room_list::Tab;
use std::collections::{BTreeMap, BTreeSet};
use vstd::prelude::*;

verus! {

/// RT-2. Whether a space's children list holds a room or space. Where
/// `spaces` names a space twice, one entry that holds it is enough.
pub closed spec fn spec_child(spaces: Seq<SpaceChildren>, space: u64, room: u64) -> bool {
    exists|i: int|
        0 <= i < spaces.len() && (#[trigger] spaces[i]).space == space
            && spaces[i].children@.contains(room)
}

/// RT-4. The entries of a list that can have a row of their own: those whose
/// key is not among `taken` and is not the key of an earlier entry, in
/// order. A key listed twice counts where it is listed first.
pub(crate) open spec fn spec_fresh(entries: Seq<TreeRoom>, taken: Seq<u64>) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        let before = entries.drop_last();
        let last = entries.last();
        if taken.contains(last.room) || (exists|j: int|
            0 <= j < before.len() && (#[trigger] before[j]).room == last.room) {
            spec_fresh(before, taken)
        } else {
            spec_fresh(before, taken).push(last)
        }
    }
}

/// RT-2. The entries of a list that the children list of `space` holds, with
/// `held`, or those it does not hold, without; in order.
pub(crate) open spec fn spec_split(
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
    held: bool,
) -> Seq<TreeRoom>
    decreases waiting.len(),
{
    if waiting.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_split(waiting.drop_last(), spaces, space, held);
        if spec_child(spaces, space, waiting.last().room) == held {
            before.push(waiting.last())
        } else {
            before
        }
    }
}

/// RT-3. The spaces of a list, or its plain rooms, in order.
pub(crate) open spec fn spec_of_kind(entries: Seq<TreeRoom>, space: bool) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_of_kind(entries.drop_last(), space);
        if entries.last().space == space {
            before.push(entries.last())
        } else {
            before
        }
    }
}

/// RT-6. The row of an entry at a depth, under `parent`: it is open exactly
/// when it is a space the user has not folded.
pub closed spec fn spec_row(
    entry: TreeRoom,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
) -> TreeRow {
    TreeRow {
        room: entry.room,
        space: entry.space,
        depth,
        open: entry.space && !closed.contains(entry.room),
        parent,
    }
}

/// RT-3. The rows of a list's entries, side by side under `parent`, in the
/// list's order.
pub(crate) open spec fn spec_rows(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
) -> Seq<TreeRow> {
    entries.map_values(|entry: TreeRoom| spec_row(entry, depth, closed, parent))
}

/// RT-2. The walk down the tree. `pending` holds the rows of the spaces that
/// have their place and are still to be drawn, the next one first; `waiting`
/// the spaces that have no place yet; `plain` the account's rooms that are no
/// space. The next space is drawn. When it is open, every plain room its
/// children list holds is drawn directly under it, one deeper; and after
/// them every waiting space its children list holds gets its place at once,
/// beside those rooms, and waits no longer. The plain rooms never run out: a
/// later space that holds one shows it again.
pub(crate) closed spec fn spec_walk(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow>
    decreases pending.len() + waiting.len(),
    via lemma_rt12_the_walk_ends
{
    if pending.len() == 0 {
        Seq::empty()
    } else {
        let row = pending.first();
        let rest = pending.drop_first();
        if row.open {
            let depth = (row.depth + 1) as usize;
            let parent = Some(row.room);
            seq![row] + spec_rows(spec_split(plain, spaces, row.room, true), depth, closed, parent)
                + spec_walk(
                spec_rows(spec_split(waiting, spaces, row.room, true), depth, closed, parent)
                    + rest,
                spec_split(waiting, spaces, row.room, false),
                plain,
                spaces,
                closed,
            )
        } else {
            seq![row] + spec_walk(rest, waiting, plain, spaces, closed)
        }
    }
}

/// The browsed space as the list of keys that never have a row (RT-4).
pub(crate) open spec fn spec_root_taken(root: Option<u64>) -> Seq<u64> {
    match root {
        Some(space) => seq![space],
        None => Seq::empty(),
    }
}

/// RT-1 to RT-6. The rows of the tree: the tab's own plain rooms, and then
/// the walk from the tab's own spaces, with every other space of the account
/// waiting.
pub closed spec fn spec_tree_rows(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let taken = spec_root_taken(root);
    let own = spec_fresh(top, taken);
    let placed = taken + top.map_values(|entry: TreeRoom| entry.room);
    spec_rows(spec_of_kind(own, false), 0, closed, None) + spec_walk(
        spec_rows(spec_of_kind(own, true), 0, closed, None),
        spec_of_kind(spec_fresh(rooms, placed), true),
        spec_of_kind(spec_fresh(rooms, taken), false),
        spaces,
        closed,
    )
}

/// RT-12. The lengths of the children lists of the spaces that are open in a
/// tree, added up. Where `spaces` names an open space twice, both lists
/// count.
pub closed spec fn spec_open_children(spaces: Seq<SpaceChildren>, rows: Seq<TreeRow>) -> nat
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        0
    } else {
        let before = spec_open_children(spaces.drop_last(), rows);
        if exists|a: int|
            0 <= a < rows.len() && (#[trigger] rows[a]).open && rows[a].room
                == spaces.last().space {
            before + spaces.last().children@.len()
        } else {
            before
        }
    }
}

/// RT-2. Whether the row at `a` is the one the row at `b` stands under: it
/// comes before it, is one less deep, and no row between them is less deep
/// than the row at `b`.
pub open spec fn spec_stands_under(rows: Seq<TreeRow>, a: int, b: int) -> bool {
    &&& 0 <= a < b < rows.len()
    &&& rows[a].depth + 1 == rows[b].depth
    &&& forall|m: int| a < m < b ==> (#[trigger] rows[m]).depth >= rows[b].depth
}

/// RT-3. Whether two rows are neighbours under one space, or both the tab's
/// own: as deep as each other, with no row between them less deep.
pub open spec fn spec_side_by_side(rows: Seq<TreeRow>, a: int, b: int) -> bool {
    &&& 0 <= a < b < rows.len()
    &&& rows[a].depth == rows[b].depth
    &&& forall|m: int| a < m < b ==> (#[trigger] rows[m]).depth >= rows[b].depth
}

/// RT-3. Whether a list's first entry of one key comes before every entry of
/// another.
pub open spec fn spec_listed_first(list: Seq<TreeRoom>, one: u64, other: u64) -> bool {
    exists|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).room == one && forall|j: int|
            0 <= j < list.len() && (#[trigger] list[j]).room == other ==> i < j
}

/// RT-7. The keys of the spaces among the rows from `from` up to `to`.
pub open spec fn spec_spaces_among(rows: Seq<TreeRow>, from: int, to: int) -> Seq<u64> {
    rows.subrange(from, to).filter(|row: TreeRow| row.space).map_values(|row: TreeRow| row.room)
}

/// RT-7. Whether a row is one of a listed space: the row of the space, or a
/// row directly under it.
pub open spec fn spec_row_of(row: TreeRow, listed: Seq<u64>) -> bool {
    ||| row.space && listed.contains(row.room)
    ||| row.parent is Some && listed.contains(row.parent->0)
}

/// RT-8. Whether a list of keys leads from its first to its last through
/// children lists: it holds at least two, and each one's children list holds
/// the next.
pub open spec fn spec_chain(spaces: Seq<SpaceChildren>, chain: Seq<u64>) -> bool {
    chain.len() >= 2 && forall|i: int|
        0 <= i < chain.len() - 1 ==> spec_child(spaces, #[trigger] chain[i], chain[i + 1])
}

/// RT-8. Whether a space holds a room through any number of subspaces: a
/// chain of children lists leads from the one to the other, and they are not
/// the same. A space that contains itself does not hold itself.
pub closed spec fn spec_holds(spaces: Seq<SpaceChildren>, space: u64, room: u64) -> bool {
    space != room && exists|chain: Seq<u64>| #[trigger]
        spec_chain(spaces, chain) && chain.first() == space && chain.last() == room
}

/// RT-8. The first of the account's top-level spaces that holds a room, and
/// when none does the pinned tab that lists it: the tab of direct messages
/// for a direct room, and the Rooms tab for any other.
pub closed spec fn spec_first_tab(
    tabs: Seq<u64>,
    room: u64,
    spaces: Seq<SpaceChildren>,
    direct: bool,
) -> Tab
    decreases tabs.len(),
{
    if tabs.len() == 0 {
        if direct {
            Tab::Direct
        } else {
            Tab::Outside
        }
    } else if spec_holds(spaces, tabs.first(), room) {
        Tab::Space(tabs.first())
    } else {
        spec_first_tab(tabs.drop_first(), room, spaces, direct)
    }
}

/// RT-8. The tab that shows a room: the room's own when it is the space of a
/// tab; otherwise the one browsed when it lists the room, which is a space
/// that holds it, or the tab of direct messages where the room is direct;
/// and else the first space that holds it, or a pinned tab.
pub closed spec fn spec_reveal_tab(
    browsed: Tab,
    tabs: Seq<u64>,
    room: u64,
    spaces: Seq<SpaceChildren>,
    direct: bool,
) -> Tab {
    if tabs.contains(room) {
        Tab::Space(room)
    } else {
        match browsed {
            Tab::Space(space) if spec_holds(spaces, space, room) => browsed,
            Tab::Direct if direct => browsed,
            _ => spec_first_tab(tabs, room, spaces, direct),
        }
    }
}

/// RT-9. The folds that are left once every space that holds a room is
/// opened, in order.
pub closed spec fn spec_opened_for(closed: Seq<u64>, room: u64, spaces: Seq<SpaceChildren>) -> Seq<
    u64,
>
    decreases closed.len(),
{
    if closed.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_opened_for(closed.drop_last(), room, spaces);
        if spec_holds(spaces, closed.last(), room) {
            before
        } else {
            before.push(closed.last())
        }
    }
}

/// RT-11. The presence of a key over the open panels, read from the first
/// on: a panel of the key on screen decides, and one that is not counts only
/// when no other is.
pub closed spec fn spec_presence(panels: Seq<(u64, bool)>, key: u64) -> Presence
    decreases panels.len(),
{
    if panels.len() == 0 {
        Presence::None
    } else if panels.first().0 != key {
        spec_presence(panels.drop_first(), key)
    } else if panels.first().1 || spec_presence(panels.drop_first(), key) is Visible {
        Presence::Visible
    } else {
        Presence::Background
    }
}

/// One room or space of the browsed account, as the tree reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TreeRoom {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the room is a space.
    pub space: bool,
}

/// A joined space and the rooms and spaces directly in it.
pub struct SpaceChildren {
    /// The space, as an interned key.
    pub space: u64,
    /// The keys of its children, rooms and spaces alike, in any order. One
    /// the account has not joined may be among them.
    pub children: Vec<u64>,
}

/// One row of the room tree. No two rows of a tree have the same `parent` and
/// `room`, so the two together name the row; `room` alone does not, since a
/// room stands under every open space that holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TreeRow {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the room is a space. No two rows of one room are both spaces.
    pub space: bool,
    /// How many spaces the row stands under, the browsed one not counted.
    pub depth: usize,
    /// Whether the space is open: its rooms are shown under it, and each of
    /// its subspaces there or at its one place elsewhere. Never for a room
    /// that is no space.
    pub open: bool,
    /// The space the row stands directly under, as an interned key. `None`
    /// for the tab's own entries, at depth 0.
    pub parent: Option<u64>,
}

/// Whether an account has an open panel, for the mark on its avatar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// No open panel is the key's.
    None,
    /// An open panel is the key's, and none of them is on screen: each is
    /// behind another tab of its group, or hidden by zoom or with its dock.
    Background,
    /// A panel of the key is on screen.
    Visible,
}

/// Decides the rows of the navigator's room tree, top to bottom. `root` is
/// the browsed top-level space, and `None` on a pinned tab; `top` holds
/// the browsed tab's own entries in the tab's order; `rooms` every room the
/// account has not left, spaces included, in the room list's order;
/// `spaces` the direct children of each joined space; and `closed` the
/// spaces the user folded.
///
/// `rooms` must hold no room the account has left. `room_list`'s RL-17 keeps
/// such rooms from a tab's own entries, which is depth 0 alone; a left room
/// in `rooms` would have its row under every open space that holds it.
///
/// - RT-1: the rows at depth 0 are the tab's own entries, and nothing else
///   is, whatever is folded. They have no parent, and every other row has.
/// - RT-2: a row deeper than that stands under its parent, an open space
///   whose children list holds it. A room that is no space stands under
///   every open space that holds it, and at depth 0 too where `top` lists
///   it, once each. A space stands in one place: at depth 0 where `top`
///   lists it, and otherwise under the first open space, read from the top,
///   that holds it. An open space's subspaces get their places together, so
///   one is never drawn under another of them instead.
/// - RT-3: side by side stand the plain rooms and then the spaces, each in
///   the order of `top` at depth 0 and of `rooms` below it.
/// - RT-4: no two rows have the same parent and room, no two rows of one
///   room are both spaces, and `root` has none.
/// - RT-5: every entry of `top` has a row; every plain room that `rooms` and
///   an open space's children list hold has one under that space; and every
///   space they hold has one somewhere. A child `rooms` does not hold has
///   none. The browsed space is the one exception.
/// - RT-6: a row is open exactly when it is a space that is not folded.
/// - RT-7: folding a space takes away the rows under it and changes no other
///   row. A subspace whose place was among them may get its place further
///   down, with the rows under it, and no other row appears.
/// - RT-12: the function has no precondition, ends on a space graph with
///   cycles, never panics, and gives no more rows than `top` has entries and
///   the children lists of the open spaces have together. A subspace's
///   contents are never repeated, which is what keeps that bound.
pub fn tree_rows(
    root: Option<u64>,
    top: &[TreeRoom],
    rooms: &[TreeRoom],
    spaces: &[SpaceChildren],
    closed: &[u64],
) -> (rows: Vec<TreeRow>)
    ensures
        rows@ == spec_tree_rows(root, top@, rooms@, spaces@, closed@),
        // RT-1 and RT-5. Every entry of the tab but the browsed space itself
        // has a row at depth 0.
        forall|t: int|
            0 <= t < top@.len() && root != Some((#[trigger] top@[t]).room) ==> exists|a: int|
                0 <= a < rows@.len() && (#[trigger] rows@[a]).room == top@[t].room && rows@[a].depth
                    == 0,
        // RT-1. A row at depth 0 is an entry of the tab.
        forall|a: int|
            0 <= a < rows@.len() && (#[trigger] rows@[a]).depth == 0 ==> exists|t: int|
                0 <= t < top@.len() && (#[trigger] top@[t]).room == rows@[a].room && top@[t].space
                    == rows@[a].space,
        // RT-2. A deeper row is one of the account's rooms.
        forall|a: int|
            0 <= a < rows@.len() && (#[trigger] rows@[a]).depth > 0 ==> exists|r: int|
                0 <= r < rooms@.len() && (#[trigger] rooms@[r]).room == rows@[a].room
                    && rooms@[r].space == rows@[a].space,
        // RT-1. Only those rows have no parent.
        forall|a: int|
            0 <= a < rows@.len() ==> ((#[trigger] rows@[a]).parent is None <==> rows@[a].depth
                == 0),
        // RT-4. A parent and a room name one row.
        forall|a: int, b: int|
            0 <= a < b < rows@.len() && (#[trigger] rows@[a]).room == (#[trigger] rows@[b]).room
                ==> rows@[a].parent != rows@[b].parent,
        // RT-4. A space stands in one place.
        forall|a: int, b: int|
            0 <= a < b < rows@.len() && (#[trigger] rows@[a]).room == (#[trigger] rows@[b]).room
                ==> !(rows@[a].space && rows@[b].space),
        // RT-4. The browsed space has no row.
        forall|a: int| 0 <= a < rows@.len() ==> root != Some((#[trigger] rows@[a]).room),
        // RT-5. Every child of an open space that the account's rooms hold
        // has a row.
        forall|a: int, r: int|
            0 <= a < rows@.len() && 0 <= r < rooms@.len() && (#[trigger] rows@[a]).open
                && spec_child(spaces@, rows@[a].room, (#[trigger] rooms@[r]).room) && root != Some(
                rooms@[r].room,
            ) ==> exists|b: int|
                0 <= b < rows@.len() && (#[trigger] rows@[b]).room == rooms@[r].room,
        // RT-2 and RT-5. One that is no space, by its first entry in
        // `rooms`, has a row under that very space, under each that holds it.
        forall|a: int, r: int|
            0 <= a < rows@.len() && 0 <= r < rooms@.len() && (#[trigger] rows@[a]).open
                && spec_child(spaces@, rows@[a].room, (#[trigger] rooms@[r]).room) && root != Some(
                rooms@[r].room,
            ) && !rooms@[r].space && (forall|j: int|
                0 <= j < r ==> (#[trigger] rooms@[j]).room != rooms@[r].room) ==> exists|b: int|
                0 <= b < rows@.len() && (#[trigger] rows@[b]).room == rooms@[r].room
                    && rows@[b].parent == Some(rows@[a].room) && !rows@[b].space,
        // RT-6. Open exactly when it is a space that is not folded.
        forall|a: int|
            0 <= a < rows@.len() ==> ((#[trigger] rows@[a]).open <==> rows@[a].space && forall|
                c: int,
            |
                0 <= c < closed@.len() ==> #[trigger] closed@[c] != rows@[a].room),
        // RT-12. No more rows than the tab's entries and the children of the
        // open spaces.
        rows@.len() <= top@.len() + spec_open_children(spaces@, rows@),
{
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut seen_plain: BTreeSet<u64> = BTreeSet::new();
    if let Some(space) = root {
        seen.insert(space);
        seen_plain.insert(space);
    }
    let ghost taken = spec_root_taken(root);
    let ghost placed = taken + top@.map_values(|entry: TreeRoom| entry.room);
    proof {
        assert forall|key: u64| seen@.contains(key) <==> #[trigger] taken.contains(key) by {
            lemma_taken_at_first(root, top@, key);
        }
    }
    let (own_rooms, own_spaces) = fresh(top, &mut seen, Ghost(taken));
    proof {
        assert forall|key: u64| seen@.contains(key) <==> #[trigger] placed.contains(key) by {
            lemma_taken_at_first(root, top@, key);
        }
    }
    let (_, waiting) = fresh(rooms, &mut seen, Ghost(placed));
    let (plain, _) = fresh(rooms, &mut seen_plain, Ghost(taken));
    proof {
        assert(rooms@.len() == rooms.len());
        lemma_ready_at_first(root, top@, rooms@, closed@);
        assert(plain@ == spec_account_plain(root, rooms@));
        assert(waiting@ == spec_first_waiting(root, top@, rooms@));
    }
    let mut rows = rows_of(own_rooms.as_slice(), 0, closed, None);
    let mut stack: Vec<TreeRow> = Vec::new();
    push_spaces(&mut stack, own_spaces.as_slice(), 0, closed, None);
    assert(stack@.reverse() =~= spec_first_spaces(root, top@, closed@));
    push_walk(&mut rows, stack, waiting, plain.as_slice(), spaces, closed);
    proof {
        assert(rooms@.len() == rooms.len());
        lemma_tree_contract(root, top@, rooms@, spaces@, closed@);
    }
    rows
}

/// Decides which tab shows `room`, for the action that shows the focused
/// panel's room in the navigator. `browsed` is the tab browsed, `tabs` the
/// account's top-level spaces in the order of their tabs, `spaces` the
/// direct children of each joined space, and `on_direct_tab` whether the tab
/// of direct messages lists the room.
///
/// `on_direct_tab` is `room_list::tab_lists`' answer for `Tab::Direct`
/// (RL-23) and not whether `m.direct` names the room: it is `false` for a
/// space the account has joined and for a room it has left, though `m.direct`
/// name them.
/// The function would else name a tab that does not list the room. Below, a
/// room is direct when `on_direct_tab` is `true`.
///
/// `tabs` must be the strip the navigator holds, the spaces it draws tabs
/// for (`room_list::strip_after`, RL-20), and not the account's own list,
/// which is empty while the SDK replaces it: for an empty list the answer is
/// a pinned tab, or the tab browsed.
///
/// RT-8: a room that is itself the space of one of `tabs` is shown by that
/// tab. Otherwise the tab browsed stays browsed while it lists the room: a
/// space that holds it, through any number of subspaces, or the tab of direct
/// messages when the room is direct, also where a space holds the room. Else
/// the answer is the first of `tabs` that holds it, and when none does the
/// tab of direct messages for a direct room and the Rooms tab for any other.
/// A space does not hold itself. RT-12: the function has no precondition,
/// ends on a space graph with cycles and never panics.
pub fn reveal_tab(
    browsed: Tab,
    tabs: &[u64],
    room: u64,
    spaces: &[SpaceChildren],
    on_direct_tab: bool,
) -> (tab: Tab)
    ensures
        tab == spec_reveal_tab(browsed, tabs@, room, spaces@, on_direct_tab),
        // RT-8. A room that is a tab's own space is shown by that tab.
        (exists|t: int| 0 <= t < tabs@.len() && #[trigger] tabs@[t] == room) ==> tab == Tab::Space(
            room,
        ),
        // RT-8. Any other leaves the browsed space where it holds the room.
        (forall|t: int| 0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room) ==> (
        browsed matches Tab::Space(space) ==> (spec_holds(spaces@, space, room) ==> tab
            == browsed)),
        // RT-8. The tab of direct messages stays browsed for a direct room
        // that is no tab's own space, whatever holds it.
        browsed is Direct && on_direct_tab && (forall|t: int|
            0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room) ==> tab is Direct,
        // RT-8. A space it names is the room, as a tab, or holds it.
        tab matches Tab::Space(space) ==> (if space == room {
            exists|t: int| 0 <= t < tabs@.len() && #[trigger] tabs@[t] == room
        } else {
            spec_holds(spaces@, space, room)
        }),
        // RT-8. A space it names that is neither the room nor browsed is a
        // tab, and no tab before it holds the room.
        tab matches Tab::Space(space) ==> (tab != browsed && space != room ==> exists|t: int|
            0 <= t < tabs@.len() && #[trigger] tabs@[t] == space && forall|j: int|
                0 <= j < t ==> !spec_holds(spaces@, #[trigger] tabs@[j], room)),
        // RT-8. The Rooms tab only for a room that is not direct, and only
        // when no tab's space is or holds the room.
        tab is Outside ==> !on_direct_tab && forall|t: int|
            0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room && !spec_holds(
                spaces@,
                tabs@[t],
                room,
            ),
        // RT-8. The tab of direct messages only for a direct room that is no
        // tab's own space, and only where it is browsed or no tab's space
        // holds the room.
        tab is Direct ==> on_direct_tab && forall|t: int|
            0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room && (browsed is Direct
                || !spec_holds(spaces@, tabs@[t], room)),
{
    if has_key(tabs, room) {
        return Tab::Space(room);
    }
    let found = holders(room, spaces);
    match browsed {
        Tab::Space(space) if space != room && has_key(found.as_slice(), space) => {
            return browsed;
        },
        Tab::Direct if on_direct_tab => {
            return browsed;
        },
        _ => {},
    }
    let mut at: usize = 0;
    while at < tabs.len()
        invariant
            at <= tabs@.len(),
            !tabs@.contains(room),
            !(browsed matches Tab::Space(space) && spec_holds(spaces@, space, room)),
            !(browsed is Direct && on_direct_tab),
            forall|space: u64| #[trigger]
                spec_holds(spaces@, space, room) <==> space != room && found@.contains(space),
            forall|j: int| 0 <= j < at ==> !spec_holds(spaces@, #[trigger] tabs@[j], room),
        decreases tabs@.len() - at,
    {
        let space = tabs[at];
        if space != room && has_key(found.as_slice(), space) {
            proof {
                lemma_first_tab(tabs@, room, spaces@, on_direct_tab, at as int);
            }
            return Tab::Space(space);
        }
        at += 1;
    }
    proof {
        lemma_first_tab(tabs@, room, spaces@, on_direct_tab, tabs@.len() as int);
    }
    if on_direct_tab {
        Tab::Direct
    } else {
        Tab::Outside
    }
}

/// Decides which folds are left when the tree is to show `room`: `closed`
/// without the spaces that hold the room. Every such space is opened, also
/// one of another tab, and also when the room has a row already.
///
/// RT-9: a fold stays exactly when its space does not hold the room through
/// any number of subspaces, and the folds left keep their order. The room's
/// own fold, when it is a space, stays. RT-10: with them, and the tab
/// [`reveal_tab`] names, the room has a row. RT-12: the function has no
/// precondition, ends on a space graph with cycles and never panics.
pub fn opened_for(closed: &[u64], room: u64, spaces: &[SpaceChildren]) -> (opened: Vec<u64>)
    ensures
        opened@ == spec_opened_for(closed@, room, spaces@),
        // RT-9. Exactly the folds that do not hide the room.
        forall|space: u64| #[trigger]
            opened@.contains(space) <==> closed@.contains(space) && !spec_holds(
                spaces@,
                space,
                room,
            ),
        opened@.len() <= closed@.len(),
{
    let found = holders(room, spaces);
    let mut opened: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < closed.len()
        invariant
            at <= closed@.len(),
            forall|space: u64| #[trigger]
                spec_holds(spaces@, space, room) <==> space != room && found@.contains(space),
            opened@ == spec_opened_for(closed@.take(at as int), room, spaces@),
        decreases closed@.len() - at,
    {
        let space = closed[at];
        assert(closed@.take(at + 1).drop_last() =~= closed@.take(at as int));
        if space == room || !has_key(found.as_slice(), space) {
            opened.push(space);
        }
        at += 1;
    }
    proof {
        assert(closed@.take(closed@.len() as int) =~= closed@);
        lemma_opened_for_holds(closed@, room, spaces@);
    }
    opened
}

/// Decides the presence mark of `key` from the open panels, each given as
/// its key and whether it is on screen: the shown tab of its group, in a
/// group that is drawn. The navigator asks it for an account.
///
/// The caller must give a panel that zoom hides, or whose dock is hidden, as
/// not on screen, although it is the shown tab of its group. The function
/// cannot tell.
///
/// RT-11: `Visible` exactly when a panel of the key is on screen;
/// `Background` exactly when the key has a panel and none of them is;
/// `None` exactly when it has no panel. The order of the panels does not
/// matter. RT-12: the function has no precondition and never panics.
pub fn presence(panels: &[(u64, bool)], key: u64) -> (mark: Presence)
    ensures
        mark == spec_presence(panels@, key),
        mark is Visible <==> exists|i: int|
            0 <= i < panels@.len() && (#[trigger] panels@[i]).0 == key && panels@[i].1,
        mark is None <==> forall|i: int|
            0 <= i < panels@.len() ==> (#[trigger] panels@[i]).0 != key,
        mark is Background <==> (exists|i: int|
            0 <= i < panels@.len() && (#[trigger] panels@[i]).0 == key) && forall|i: int|
            0 <= i < panels@.len() && (#[trigger] panels@[i]).0 == key ==> !panels@[i].1,
{
    let mut mark = Presence::None;
    let mut at: usize = 0;
    while at < panels.len()
        invariant
            at <= panels@.len(),
            mark is None <==> forall|i: int| 0 <= i < at ==> (#[trigger] panels@[i]).0 != key,
            !(mark is Visible),
            forall|i: int| 0 <= i < at && (#[trigger] panels@[i]).0 == key ==> !panels@[i].1,
        decreases panels@.len() - at,
    {
        let (owner, shown) = panels[at];
        if owner == key {
            if shown {
                mark = Presence::Visible;
                proof {
                    lemma_presence(panels@, key);
                }
                return mark;
            }
            mark = Presence::Background;
        }
        at += 1;
    }
    proof {
        lemma_presence(panels@, key);
    }
    mark
}

/// Every entry of a list is on one side of a split.
pub(crate) proof fn lemma_split_len(waiting: Seq<TreeRoom>, spaces: Seq<SpaceChildren>, space: u64)
    ensures
        spec_split(waiting, spaces, space, true).len() + spec_split(
            waiting,
            spaces,
            space,
            false,
        ).len() == waiting.len(),
    decreases waiting.len(),
{
    if waiting.len() > 0 {
        lemma_split_len(waiting.drop_last(), spaces, space);
    }
}

/// RT-12. The walk ends on any space graph: each step draws one space, and a
/// waiting space that gets its place moves from one list to the other, so
/// the two together grow shorter by one.
#[via_fn]
proof fn lemma_rt12_the_walk_ends(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) {
    if pending.len() > 0 {
        lemma_split_len(waiting, spaces, pending.first().room);
    }
}

/// RT-2. Where a row deeper than 0 stands: under the open space its `parent`
/// names, whose children list holds it. For a space no open space drawn
/// above that one holds it.
pub proof fn lemma_rt2_under_an_open_space_that_holds_it(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    b: int,
)
    requires
        rooms.len() <= usize::MAX,
        0 <= b < spec_tree_rows(root, top, rooms, spaces, closed).len(),
        spec_tree_rows(root, top, rooms, spaces, closed)[b].depth > 0,
    ensures
        ({
            let rows = spec_tree_rows(root, top, rooms, spaces, closed);
            exists|a: int| #[trigger]
                spec_stands_under(rows, a, b) && rows[a].open && rows[b].parent == Some(
                    rows[a].room,
                ) && spec_child(spaces, rows[a].room, rows[b].room) && (rows[b].space ==> forall|
                    c: int,
                |
                    0 <= c < a && (#[trigger] rows[c]).open ==> !spec_child(
                        spaces,
                        rows[c].room,
                        rows[b].room,
                    ))
        }),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let a = lemma_tree_under(root, top, rooms, spaces, closed, b);
}

/// RT-3. The order of two rows side by side: a plain room before a space,
/// and two of one kind as the list they come from has them, the tab's
/// entries at depth 0 and the account's rooms below it. A key listed twice
/// stands where it is listed first.
pub proof fn lemma_rt3_plain_rooms_first_then_the_lists_order(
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
    ensures
        ({
            let rows = spec_tree_rows(root, top, rooms, spaces, closed);
            let list = if rows[a].depth == 0 {
                top
            } else {
                rooms
            };
            ||| !rows[a].space && rows[b].space
            ||| rows[a].space == rows[b].space && spec_listed_first(
                list,
                rows[a].room,
                rows[b].room,
            )
        }),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_first_rows(root, top, closed);
    lemma_first_lists(root, top, rooms);
    lemma_ready_at_first(root, top, rooms, closed);
    lemma_walk_rows(pending, waiting, plain, spaces, closed, waiting.len() as int);
    if rows[a].depth > 0 {
        // The last row above either that is less deep is the same.
        let over_a = lemma_tree_under(root, top, rooms, spaces, closed, a);
        let over_b = lemma_tree_under(root, top, rooms, spaces, closed, b);
    }
    if b < first.len() {
    } else {
        if a < first.len() {
            let i = choose|i: int| 0 <= i < pending.len() && pending[i] == rows[b];
        } else {
            lemma_walk_order(
                pending,
                waiting,
                plain,
                spaces,
                closed,
                waiting.len() as int,
                a - first.len(),
                b - first.len(),
            );
            if pending.contains(rows[a]) {
                let i = choose|i: int| 0 <= i < pending.len() && pending[i] == rows[a];
                let j = choose|j: int| 0 <= j < pending.len() && pending[j] == rows[b];
            }
        }
    }
}

/// RT-7. Folding a space. `before` is the tree with the space open, which
/// has its row at `k` and the rows under it from `k + 1` up to `end`;
/// `moved` holds the subspaces that had their place among those. With the
/// space folded, the tree without the rows of those subspaces is the tree as
/// it was without the rows under the space: every other row is there, in its
/// order, at its depth and under its parent, and no other is. What else the
/// folded tree may hold is the row of such a subspace and the rows directly
/// under it, where a space further down holds the subspace too.
pub proof fn lemma_rt7_folding_changes_no_row_outside(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    k: int,
    end: int,
)
    requires
        rooms.len() <= usize::MAX,
        ({
            let before = spec_tree_rows(root, top, rooms, spaces, closed);
            &&& 0 <= k < end <= before.len()
            &&& before[k].open
            &&& forall|m: int| k < m < end ==> (#[trigger] before[m]).depth > before[k].depth
            &&& end < before.len() ==> before[end].depth <= before[k].depth
        }),
    ensures
        ({
            let before = spec_tree_rows(root, top, rooms, spaces, closed);
            let after = spec_tree_rows(root, top, rooms, spaces, closed.push(before[k].room));
            let moved = spec_spaces_among(before, k + 1, end);
            &&& after.filter(|row: TreeRow| !spec_row_of(row, moved)) =~= before.take(k).push(
                TreeRow { open: false, ..before[k] },
            ) + before.skip(end)
            &&& after.take(k) =~= before.take(k)
            &&& k < after.len() && after[k] == (TreeRow { open: false, ..before[k] })
        }),
{
    let before = spec_tree_rows(root, top, rooms, spaces, closed);
    let space = before[k].room;
    let more = closed.push(space);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    let n = first.len() as int;
    lemma_first_rows(root, top, closed);
    lemma_ready_at_first(root, top, rooms, closed);
    assert forall|m: int| k - n < m < end - n implies (#[trigger] walk[m]).depth > walk[k
        - n].depth by {
        assert(walk[m] == before[m + n]);
    }
    lemma_fold_in_the_walk(
        pending,
        waiting,
        plain,
        spaces,
        closed,
        waiting.len() as int,
        k - n,
        end - n,
    );
    let own = spec_fresh(top, spec_root_taken(root));
    lemma_shut_rows(spec_of_kind(own, true), 0, closed, None, space);
    lemma_shut_nothing(first, space);
    let after = spec_whole_walk(root, top, rooms, spaces, more);
    assert(spec_tree_rows(root, top, rooms, spaces, more) == first + after);
    lemma_fold_below(first, walk, after, k - n, end - n);
    let moved = spec_spaces_among(before, k + 1, end);
    assert(first + walk == before);
    assert(spec_folded_at(before, first + after, k, end));
    lemma_filters_agree(
        first + after,
        spec_unmoved_row(moved),
        |row: TreeRow| !spec_row_of(row, moved),
    );
}

/// RT-7. Folding a space that has no row changes nothing, and neither does
/// folding a room that is no space.
pub proof fn lemma_rt7_folding_what_is_not_shown_changes_nothing(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    space: u64,
)
    requires
        rooms.len() <= usize::MAX,
        forall|a: int|
            0 <= a < spec_tree_rows(root, top, rooms, spaces, closed).len() ==> !((
            #[trigger] spec_tree_rows(root, top, rooms, spaces, closed)[a]).open && spec_tree_rows(
                root,
                top,
                rooms,
                spaces,
                closed,
            )[a].room == space),
    ensures
        spec_tree_rows(root, top, rooms, spaces, closed.push(space)) == spec_tree_rows(
            root,
            top,
            rooms,
            spaces,
            closed,
        ),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_first_rows(root, top, closed);
    if spec_shown_open(walk, space) {
        let a = choose|a: int|
            0 <= a < walk.len() && (#[trigger] walk[a]).open && walk[a].room == space;
        assert(rows[first.len() + a] == walk[a]);
    }
    if spec_shown_open(pending, space) {
        let a = choose|a: int|
            0 <= a < pending.len() && (#[trigger] pending[a]).open && pending[a].room == space;
        lemma_pending_is_drawn(pending, waiting, plain, spaces, closed, pending[a]);
        let m = choose|m: int| 0 <= m < walk.len() && walk[m] == pending[a];
    }
    let own = spec_fresh(top, spec_root_taken(root));
    lemma_shut_rows(spec_of_kind(own, true), 0, closed, None, space);
    lemma_shut_nothing(pending, space);
    lemma_walk_with_a_needless_fold(pending, waiting, plain, spaces, closed, space);
}

/// RT-1 to RT-7, in values. The browsed space 1 holds the spaces 10 and 20
/// and the room 2. Space 10 holds rooms 2 and 4, the space 30, the browsed
/// space and room 9, which the account has not joined; 30 holds 10 again
/// and room 3; 20 holds rooms 3 and 4. The tab lists 10, 2, 20, itself and 2
/// again.
///
/// - Nothing folded: 2; 10 with 4, 2 again and 30 under it, and 3 under 30;
///   20 with 3 again and 4 again.
/// - 30 folded: the 3 under it goes. Every other row stays.
/// - 10 folded: its four rows go, and nothing else changes.
/// - Both top-level spaces folded: the tab's three entries.
pub proof fn lemma_rt_cases_folds(spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 4,
        spaces[0].space == 1 && spaces[0].children@ == seq![10u64, 2, 20],
        spaces[1].space == 10 && spaces[1].children@ == seq![2u64, 4, 30, 1, 9],
        spaces[2].space == 30 && spaces[2].children@ == seq![10u64, 3],
        spaces[3].space == 20 && spaces[3].children@ == seq![3u64, 4],
    ensures
        ({
            let room = |room: u64| TreeRoom { room, space: false };
            let space = |room: u64| TreeRoom { room, space: true };
            let top = seq![space(10), room(2), space(20), space(1), room(2)];
            let rooms = seq![room(3), space(10), room(4), room(2), space(20), space(30), space(1)];
            let plain = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: false, depth, open: false, parent };
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let folded = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: false, parent };
            &&& spec_tree_rows(Some(1), top, rooms, spaces, seq![]) =~= seq![
                plain(2, 0, None),
                opened(10, 0, None),
                plain(4, 1, Some(10)),
                plain(2, 1, Some(10)),
                opened(30, 1, Some(10)),
                plain(3, 2, Some(30)),
                opened(20, 0, None),
                plain(3, 1, Some(20)),
                plain(4, 1, Some(20)),
            ]
            &&& spec_tree_rows(Some(1), top, rooms, spaces, seq![30]) =~= seq![
                plain(2, 0, None),
                opened(10, 0, None),
                plain(4, 1, Some(10)),
                plain(2, 1, Some(10)),
                folded(30, 1, Some(10)),
                opened(20, 0, None),
                plain(3, 1, Some(20)),
                plain(4, 1, Some(20)),
            ]
            &&& spec_tree_rows(Some(1), top, rooms, spaces, seq![10]) =~= seq![
                plain(2, 0, None),
                folded(10, 0, None),
                opened(20, 0, None),
                plain(3, 1, Some(20)),
                plain(4, 1, Some(20)),
            ]
            &&& spec_tree_rows(Some(1), top, rooms, spaces, seq![20, 10]) =~= seq![
                plain(2, 0, None),
                folded(10, 0, None),
                folded(20, 0, None),
            ]
        }),
{
    lemma_tree_by_hand(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spaces,
        spec_folds_kids(),
        seq![],
    );
    assert(spec_hand_tree(Some(1), spec_folds_top(), spec_folds_rooms(), spec_folds_kids(), seq![])
        == seq![
        spec_case(2, false, 0, false, None),
        spec_case(10, true, 0, true, None),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(2, false, 1, false, Some(10)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(3, false, 2, false, Some(30)),
        spec_case(20, true, 0, true, None),
        spec_case(3, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spaces,
        spec_folds_kids(),
        seq![30],
    );
    assert(spec_hand_tree(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spec_folds_kids(),
        seq![30],
    ) == seq![
        spec_case(2, false, 0, false, None),
        spec_case(10, true, 0, true, None),
        spec_case(4, false, 1, false, Some(10)),
        spec_case(2, false, 1, false, Some(10)),
        spec_case(30, true, 1, false, Some(10)),
        spec_case(20, true, 0, true, None),
        spec_case(3, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spaces,
        spec_folds_kids(),
        seq![10],
    );
    assert(spec_hand_tree(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spec_folds_kids(),
        seq![10],
    ) == seq![
        spec_case(2, false, 0, false, None),
        spec_case(10, true, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(3, false, 1, false, Some(20)),
        spec_case(4, false, 1, false, Some(20)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spaces,
        spec_folds_kids(),
        seq![20, 10],
    );
    assert(spec_hand_tree(
        Some(1),
        spec_folds_top(),
        spec_folds_rooms(),
        spec_folds_kids(),
        seq![20, 10],
    ) == seq![
        spec_case(2, false, 0, false, None),
        spec_case(10, true, 0, false, None),
        spec_case(20, true, 0, false, None),
    ]) by (compute_only);
}

/// RT-2 and RT-12, in values: a space's own child stays its child. Space 10
/// holds the spaces 20 and 30; 20 holds 30 too, room 5, itself and 10; 30
/// holds room 6. With nothing folded 30 stands beside 20 and not under it,
/// so folding 20 does not move it; and the cycles add no row. On a pinned tab
/// the rows are the tab's rooms.
pub proof fn lemma_rt_cases_own_children_and_cycles(spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 3,
        spaces[0].space == 10 && spaces[0].children@ == seq![20u64, 30],
        spaces[1].space == 20 && spaces[1].children@ == seq![30u64, 5, 20, 10],
        spaces[2].space == 30 && spaces[2].children@ == seq![6u64],
    ensures
        ({
            let room = |room: u64| TreeRoom { room, space: false };
            let space = |room: u64| TreeRoom { room, space: true };
            let rooms = seq![space(20), room(6), space(30), room(5), space(10)];
            let plain = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: false, depth, open: false, parent };
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let folded = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: false, parent };
            &&& spec_tree_rows(Some(1), seq![space(10)], rooms, spaces, seq![]) =~= seq![
                opened(10, 0, None),
                opened(20, 1, Some(10)),
                plain(5, 2, Some(20)),
                opened(30, 1, Some(10)),
                plain(6, 2, Some(30)),
            ]
            &&& spec_tree_rows(Some(1), seq![space(10)], rooms, spaces, seq![20]) =~= seq![
                opened(10, 0, None),
                folded(20, 1, Some(10)),
                opened(30, 1, Some(10)),
                plain(6, 2, Some(30)),
            ]
            &&& spec_tree_rows(None, seq![room(8), room(7)], rooms, spaces, seq![]) =~= seq![
                plain(8, 0, None),
                plain(7, 0, None),
            ]
        }),
{
    lemma_tree_by_hand(
        Some(1),
        seq![spec_a_space(10)],
        spec_cycle_rooms(),
        spaces,
        spec_cycle_kids(),
        seq![],
    );
    assert(spec_hand_tree(
        Some(1),
        seq![spec_a_space(10)],
        spec_cycle_rooms(),
        spec_cycle_kids(),
        seq![],
    ) == seq![
        spec_case(10, true, 0, true, None),
        spec_case(20, true, 1, true, Some(10)),
        spec_case(5, false, 2, false, Some(20)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(6, false, 2, false, Some(30)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        seq![spec_a_space(10)],
        spec_cycle_rooms(),
        spaces,
        spec_cycle_kids(),
        seq![20],
    );
    assert(spec_hand_tree(
        Some(1),
        seq![spec_a_space(10)],
        spec_cycle_rooms(),
        spec_cycle_kids(),
        seq![20],
    ) == seq![
        spec_case(10, true, 0, true, None),
        spec_case(20, true, 1, false, Some(10)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(6, false, 2, false, Some(30)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        None,
        seq![spec_a_room(8), spec_a_room(7)],
        spec_cycle_rooms(),
        spaces,
        spec_cycle_kids(),
        seq![],
    );
    assert(spec_hand_tree(
        None,
        seq![spec_a_room(8), spec_a_room(7)],
        spec_cycle_rooms(),
        spec_cycle_kids(),
        seq![],
    ) == seq![spec_case(8, false, 0, false, None), spec_case(7, false, 0, false, None)])
        by (compute_only);
}

/// RT-2, RT-4, RT-7 and RT-12, in values: a shared subspace. The tab lists
/// the spaces 10 and 20, and each of them holds the space 30 and room 2. 30
/// holds the space 40 and room 5, and 40 holds rooms 6 and 5.
///
/// - Nothing folded: 2 stands under 10 and under 20, and 5 under 30 and
///   under 40. 30 stands under 10 alone, with what is in it, and 20 shows no
///   second one. The open lists have eight entries together, one more than
///   the rows below depth 0, since 30 is in two of them.
/// - 10 folded: 30 has its place under 20, with every row under it, and the
///   rows are as many as the bound allows: two entries and six children.
/// - 10 and 30 folded: 30 stands under 20, folded.
// At the default rlimit's edge: on 2026-12-19 changes to other modules of
// the crate, none to this one, tipped it over (on-ci run 50467483052, 167
// verified and this one failed, where master gave 168).
#[verifier::rlimit(20)]
pub proof fn lemma_rt_cases_shared_subspace(spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 4,
        spaces[0].space == 10 && spaces[0].children@ == seq![30u64, 2],
        spaces[1].space == 20 && spaces[1].children@ == seq![30u64, 2],
        spaces[2].space == 30 && spaces[2].children@ == seq![40u64, 5],
        spaces[3].space == 40 && spaces[3].children@ == seq![6u64, 5],
    ensures
        ({
            let room = |room: u64| TreeRoom { room, space: false };
            let space = |room: u64| TreeRoom { room, space: true };
            let top = seq![space(10), space(20)];
            let rooms = seq![room(2), space(10), space(20), space(30), space(40), room(5), room(6)];
            let plain = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: false, depth, open: false, parent };
            let opened = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: true, parent };
            let folded = |room: u64, depth: usize, parent: Option<u64>|
                TreeRow { room, space: true, depth, open: false, parent };
            let all = spec_tree_rows(Some(1), top, rooms, spaces, seq![]);
            let without = spec_tree_rows(Some(1), top, rooms, spaces, seq![10]);
            &&& all =~= seq![
                opened(10, 0, None),
                plain(2, 1, Some(10)),
                opened(30, 1, Some(10)),
                plain(5, 2, Some(30)),
                opened(40, 2, Some(30)),
                plain(5, 3, Some(40)),
                plain(6, 3, Some(40)),
                opened(20, 0, None),
                plain(2, 1, Some(20)),
            ]
            &&& spec_open_children(spaces, all) == 8
            &&& without =~= seq![
                folded(10, 0, None),
                opened(20, 0, None),
                plain(2, 1, Some(20)),
                opened(30, 1, Some(20)),
                plain(5, 2, Some(30)),
                opened(40, 2, Some(30)),
                plain(5, 3, Some(40)),
                plain(6, 3, Some(40)),
            ]
            &&& spec_open_children(spaces, without) == 6
            &&& spec_tree_rows(Some(1), top, rooms, spaces, seq![10, 30]) =~= seq![
                folded(10, 0, None),
                opened(20, 0, None),
                plain(2, 1, Some(20)),
                folded(30, 1, Some(20)),
            ]
        }),
{
    lemma_tree_by_hand(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spaces,
        spec_shared_kids(),
        seq![],
    );
    assert(spec_hand_tree(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spec_shared_kids(),
        seq![],
    ) == seq![
        spec_case(10, true, 0, true, None),
        spec_case(2, false, 1, false, Some(10)),
        spec_case(30, true, 1, true, Some(10)),
        spec_case(5, false, 2, false, Some(30)),
        spec_case(40, true, 2, true, Some(30)),
        spec_case(5, false, 3, false, Some(40)),
        spec_case(6, false, 3, false, Some(40)),
        spec_case(20, true, 0, true, None),
        spec_case(2, false, 1, false, Some(20)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spaces,
        spec_shared_kids(),
        seq![10],
    );
    assert(spec_hand_tree(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spec_shared_kids(),
        seq![10],
    ) == seq![
        spec_case(10, true, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(2, false, 1, false, Some(20)),
        spec_case(30, true, 1, true, Some(20)),
        spec_case(5, false, 2, false, Some(30)),
        spec_case(40, true, 2, true, Some(30)),
        spec_case(5, false, 3, false, Some(40)),
        spec_case(6, false, 3, false, Some(40)),
    ]) by (compute_only);
    lemma_tree_by_hand(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spaces,
        spec_shared_kids(),
        seq![10, 30],
    );
    assert(spec_hand_tree(
        Some(1),
        seq![spec_a_space(10), spec_a_space(20)],
        spec_shared_rooms(),
        spec_shared_kids(),
        seq![10, 30],
    ) == seq![
        spec_case(10, true, 0, false, None),
        spec_case(20, true, 0, true, None),
        spec_case(2, false, 1, false, Some(20)),
        spec_case(30, true, 1, false, Some(20)),
    ]) by (compute_only);
    lemma_hand_open_children(
        spaces,
        spec_shared_kids(),
        spec_hand_tree(
            Some(1),
            seq![spec_a_space(10), spec_a_space(20)],
            spec_shared_rooms(),
            spec_shared_kids(),
            seq![],
        ),
    );
    assert(spec_hand_open_children(
        spec_shared_kids(),
        spec_hand_tree(
            Some(1),
            seq![spec_a_space(10), spec_a_space(20)],
            spec_shared_rooms(),
            spec_shared_kids(),
            seq![],
        ),
    ) == 8) by (compute_only);
    lemma_hand_open_children(
        spaces,
        spec_shared_kids(),
        spec_hand_tree(
            Some(1),
            seq![spec_a_space(10), spec_a_space(20)],
            spec_shared_rooms(),
            spec_shared_kids(),
            seq![10],
        ),
    );
    assert(spec_hand_open_children(
        spec_shared_kids(),
        spec_hand_tree(
            Some(1),
            seq![spec_a_space(10), spec_a_space(20)],
            spec_shared_rooms(),
            spec_shared_kids(),
            seq![10],
        ),
    ) == 6) by (compute_only);
}

/// RT-8 and RT-9. What it is to hold a room: a space holds a room that is
/// not itself exactly when the room is its child, or the child of a space it
/// holds, at any depth, or of one of its children that holds it.
pub proof fn lemma_rt8_holding_goes_through_children(
    spaces: Seq<SpaceChildren>,
    space: u64,
    room: u64,
)
    ensures
        !spec_holds(spaces, space, space),
        space != room && spec_child(spaces, space, room) ==> spec_holds(spaces, space, room),
        spec_holds(spaces, space, room) <==> space != room && (spec_child(spaces, space, room)
            || exists|between: u64| #[trigger]
            spec_child(spaces, space, between) && spec_holds(spaces, between, room)),
        (forall|i: int| 0 <= i < spaces.len() ==> (#[trigger] spaces[i]).space != space)
            ==> !spec_holds(spaces, space, room),
{
    if space != room && spec_child(spaces, space, room) {
        lemma_leads_to_a_child(spaces, space, room);
    }
    if spec_holds(spaces, space, room) {
        let next = lemma_leads_by_a_first_step(spaces, space, room);
    }
    if space != room && exists|between: u64| #[trigger]
        spec_child(spaces, space, between) && spec_holds(spaces, between, room) {
        let between = choose|between: u64| #[trigger]
            spec_child(spaces, space, between) && spec_holds(spaces, between, room);
        lemma_leads_through_a_child(spaces, space, between, room);
    }
}

/// RT-8 and RT-9, in values, for the spaces of `lemma_rt_cases_folds`, where
/// the account's tabs are the spaces 20, 1 and 40. Room 3 is in 20 and in
/// 30, which is in 10, which is in 1.
///
/// - Browsing 1, the tab stays 1, though 20 comes first; browsing 40 or the
///   Rooms tab, it is 20, the first that holds the room, direct or not.
/// - Room 9 is on the tab 1 alone, and room 7, in no space, on the Rooms tab,
///   or, when it is direct, on the tab of direct messages; whichever tab is
///   browsed.
/// - Browsing the tab of direct messages, it stays for room 3 while that is
///   direct, though 20 and 1 hold it, and gives way to 20 when it is not.
/// - A browsed space that is no longer a tab stays while it holds the room.
/// - Room 20 is a tab's own space: its tab shows it, also while browsing 1,
///   which holds it, or the tab of direct messages. Room 10 is a space and
///   no tab, so 1, which holds it, stays.
/// - Showing room 3 opens 10, 20 and 30 and leaves 40 folded; showing 30
///   opens 10 and leaves 30 itself folded, although the two contain each
///   other.
pub proof fn lemma_rt_cases_reveal(spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 4,
        spaces[0].space == 1 && spaces[0].children@ == seq![10u64, 2, 20],
        spaces[1].space == 10 && spaces[1].children@ == seq![2u64, 4, 30, 1, 9],
        spaces[2].space == 30 && spaces[2].children@ == seq![10u64, 3],
        spaces[3].space == 20 && spaces[3].children@ == seq![3u64, 4],
    ensures
        ({
            let tabs = seq![20u64, 1, 40];
            &&& spec_reveal_tab(Tab::Space(1), tabs, 3, spaces, false) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(40), tabs, 3, spaces, false) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Outside, tabs, 3, spaces, false) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Space(20), tabs, 9, spaces, false) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 7, spaces, false) == Tab::Outside
            &&& spec_reveal_tab(Tab::Space(10), tabs, 3, spaces, false) == Tab::Space(10)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 20, spaces, false) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Outside, tabs, 1, spaces, false) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 10, spaces, false) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Direct, tabs, 3, spaces, true) == Tab::Direct
            &&& spec_reveal_tab(Tab::Direct, tabs, 3, spaces, false) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 3, spaces, true) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Outside, tabs, 3, spaces, true) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 7, spaces, true) == Tab::Direct
            &&& spec_reveal_tab(Tab::Outside, tabs, 7, spaces, true) == Tab::Direct
            &&& spec_reveal_tab(Tab::Direct, tabs, 7, spaces, true) == Tab::Direct
            &&& spec_reveal_tab(Tab::Direct, tabs, 7, spaces, false) == Tab::Outside
            &&& spec_reveal_tab(Tab::Direct, tabs, 20, spaces, true) == Tab::Space(20)
            &&& spec_opened_for(seq![40u64, 10, 20, 30], 3, spaces) =~= seq![40u64]
            &&& spec_opened_for(seq![30u64, 10, 20], 30, spaces) =~= seq![30u64, 20]
            &&& spec_opened_for(seq![30u64, 10, 20], 7, spaces) =~= seq![30u64, 10, 20]
        }),
{
    lemma_reveal_cases_hold(spaces);
    let tabs = seq![20u64, 1, 40];
    reveal_with_fuel(spec_first_tab, 4);
    reveal_with_fuel(spec_opened_for, 5);
}

/// RT-10. A room that is shown has a row, on a space's tab. `root` is the
/// space whose tab RT-8 names for the room, and the folds are those RT-9
/// leaves. The lists agree with each other: the tab lists every child of its
/// space that the account's rooms hold, and a space with a children list is
/// one of the account's rooms, listed as a space. Then the tree of that tab,
/// with those folds, has a row for the room. A room that is itself the space
/// of the tab has none (RT-4): the tab shows it.
///
/// The pinned tabs are not covered. RT-8 names the tab of direct messages for
/// a direct room, and that tab lists every direct room (RL-23), so the room
/// is there whenever the caller's `on_direct_tab` is that answer. It names the Rooms
/// tab when no tab's space holds the room, but what that tab lists, `top`, is
/// component 14's answer (RL-11) from lists of its own: the rooms that are no
/// space, not direct and in no space's list. The two agree only when the caller's `spaces` is the SDK's
/// own graph, the one those lists and the tabs come from, with its loops
/// cut. Nothing here can say that of plain lists.
pub proof fn lemma_rt10_a_revealed_room_has_a_row(
    browsed: Tab,
    tabs: Seq<u64>,
    room: u64,
    root: u64,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    direct: bool,
)
    requires
        rooms.len() <= usize::MAX,
        spec_reveal_tab(browsed, tabs, room, spaces, direct) == Tab::Space(root),
        root != room,
        exists|r: int| 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == room,
        forall|r: int|
            0 <= r < rooms.len() && (#[trigger] rooms[r]).room != root && spec_child(
                spaces,
                root,
                rooms[r].room,
            ) ==> exists|t: int| 0 <= t < top.len() && (#[trigger] top[t]).room == rooms[r].room,
        forall|i: int|
            0 <= i < spaces.len() ==> exists|r: int|
                0 <= r < rooms.len() && (#[trigger] rooms[r]).room == (#[trigger] spaces[i]).space,
        forall|i: int, r: int|
            0 <= i < spaces.len() && 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == (
            #[trigger] spaces[i]).space ==> rooms[r].space,
        forall|i: int, t: int|
            0 <= i < spaces.len() && 0 <= t < top.len() && (#[trigger] top[t]).room == (
            #[trigger] spaces[i]).space ==> top[t].space,
    ensures
        exists|a: int|
            0 <= a < spec_tree_rows(
                Some(root),
                top,
                rooms,
                spaces,
                spec_opened_for(closed, room, spaces),
            ).len() && (#[trigger] spec_tree_rows(
                Some(root),
                top,
                rooms,
                spaces,
                spec_opened_for(closed, room, spaces),
            )[a]).room == room,
{
    let left = spec_opened_for(closed, room, spaces);
    lemma_first_tab_holds(tabs, room, spaces, direct);
    let chain = choose|chain: Seq<u64>| #[trigger]
        spec_chain(spaces, chain) && chain.first() == root && chain.last() == room;
    lemma_opened_for_holds(closed, room, spaces);
    let a = lemma_shown_along_a_chain(room, root, top, rooms, spaces, left, chain, chain.len() - 1);
}

/// RT-11, in values. Key 1 has a panel behind another tab and one on
/// screen, in either order; key 2 has one behind another tab; key 3 has
/// none, though panels of other keys are on screen.
pub proof fn lemma_rt11_cases()
    ensures
        ({
            let panels = seq![(1u64, false), (2u64, false), (1u64, true)];
            &&& spec_presence(panels, 1) == Presence::Visible
            &&& spec_presence(seq![(1u64, true), (1u64, false)], 1) == Presence::Visible
            &&& spec_presence(panels, 2) == Presence::Background
            &&& spec_presence(panels, 3) == Presence::None
            &&& spec_presence(Seq::empty(), 1) == Presence::None
        }),
{
    let panels = seq![(1u64, false), (2u64, false), (1u64, true)];
    lemma_presence(panels, 1);
    lemma_presence(panels, 2);
    lemma_presence(panels, 3);
}

/// Whether a list has an entry of a key.
pub(crate) open spec fn spec_has(entries: Seq<TreeRoom>, key: u64) -> bool {
    exists|i: int| 0 <= i < entries.len() && (#[trigger] entries[i]).room == key
}

/// Whether rows have one of a key.
pub(crate) open spec fn spec_drawn(rows: Seq<TreeRow>, key: u64) -> bool {
    exists|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).room == key
}

/// Whether no two entries of a list have the same key.
pub(crate) open spec fn spec_once(entries: Seq<TreeRoom>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < entries.len() ==> (#[trigger] entries[i]).room != (#[trigger] entries[j]).room
}

/// Whether an entry of one key comes before an entry of another.
pub(crate) open spec fn spec_before(entries: Seq<TreeRoom>, one: u64, other: u64) -> bool {
    exists|i: int, j: int|
        0 <= i < j < entries.len() && (#[trigger] entries[i]).room == one && (
        #[trigger] entries[j]).room == other
}

/// The test of `spec_split`.
pub(crate) open spec fn spec_side(spaces: Seq<SpaceChildren>, space: u64, held: bool) -> spec_fn(
    TreeRoom,
) -> bool {
    |entry: TreeRoom| spec_child(spaces, space, entry.room) == held
}

/// The test of `spec_of_kind`.
pub(crate) open spec fn spec_kind(space: bool) -> spec_fn(TreeRoom) -> bool {
    |entry: TreeRoom| entry.space == space
}

pub(crate) proof fn lemma_split_is_a_filter(
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
    held: bool,
)
    ensures
        spec_split(waiting, spaces, space, held) == waiting.filter(spec_side(spaces, space, held)),
    decreases waiting.len(),
{
    reveal(Seq::filter);
    if waiting.len() > 0 {
        lemma_split_is_a_filter(waiting.drop_last(), spaces, space, held);
    }
}

pub(crate) proof fn lemma_of_kind_is_a_filter(entries: Seq<TreeRoom>, space: bool)
    ensures
        spec_of_kind(entries, space) == entries.filter(spec_kind(space)),
    decreases entries.len(),
{
    reveal(Seq::filter);
    if entries.len() > 0 {
        lemma_of_kind_is_a_filter(entries.drop_last(), space);
    }
}

/// What a filtered list holds, once each where the list does, in its order.
proof fn lemma_filtered(entries: Seq<TreeRoom>, keep: spec_fn(TreeRoom) -> bool)
    ensures
        forall|entry: TreeRoom| #[trigger]
            entries.filter(keep).contains(entry) <==> entries.contains(entry) && keep(entry),
        spec_once(entries) ==> spec_once(entries.filter(keep)),
        forall|one: u64, other: u64| #[trigger]
            spec_before(entries.filter(keep), one, other) ==> spec_before(entries, one, other),
        entries.filter(keep).len() <= entries.len(),
    decreases entries.len(),
{
    reveal(Seq::filter);
    let kept = entries.filter(keep);
    if entries.len() > 0 {
        let start = entries.drop_last();
        let last = entries.last();
        let before = start.filter(keep);
        lemma_filtered(start, keep);
        assert forall|entry: TreeRoom| #[trigger]
            kept.contains(entry) <==> entries.contains(entry) && keep(entry) by {
            if kept.contains(entry) {
                let i = choose|i: int| 0 <= i < kept.len() && kept[i] == entry;
                if i < before.len() {
                    assert(before.contains(entry));
                    let j = choose|j: int| 0 <= j < start.len() && start[j] == entry;
                } else {
                    assert(entries[entries.len() - 1] == entry);
                }
            }
            if entries.contains(entry) && keep(entry) {
                let i = choose|i: int| 0 <= i < entries.len() && entries[i] == entry;
                if i < start.len() {
                    assert(start[i] == entry);
                    assert(before.contains(entry));
                    let j = choose|j: int| 0 <= j < before.len() && before[j] == entry;
                    assert(kept[j] == entry);
                } else {
                    assert(kept[kept.len() - 1] == entry);
                }
            }
        }
        if spec_once(entries) {
            assert(spec_once(start)) by {
                assert forall|i: int, j: int| 0 <= i < j < start.len() implies (
                #[trigger] start[i]).room != (#[trigger] start[j]).room by {
                    assert(entries[i].room != entries[j].room);
                }
            }
            assert forall|i: int, j: int| 0 <= i < j < kept.len() implies (#[trigger] kept[i]).room
                != (#[trigger] kept[j]).room by {
                if j < before.len() {
                    assert(before[i].room != before[j].room);
                } else {
                    assert(before.contains(before[i]));
                    let k = choose|k: int| 0 <= k < start.len() && start[k] == before[i];
                    assert(entries[k].room != entries[entries.len() - 1].room);
                }
            }
        }
        assert forall|one: u64, other: u64| #[trigger]
            spec_before(kept, one, other) implies spec_before(entries, one, other) by {
            let (i, j) = choose|i: int, j: int|
                0 <= i < j < kept.len() && (#[trigger] kept[i]).room == one && (
                #[trigger] kept[j]).room == other;
            if j < before.len() {
                assert(before[i].room == one && before[j].room == other);
                assert(spec_before(before, one, other));
                let (k, l) = choose|k: int, l: int|
                    0 <= k < l < start.len() && (#[trigger] start[k]).room == one && (
                    #[trigger] start[l]).room == other;
                assert(entries[k].room == one && entries[l].room == other);
            } else {
                assert(before.contains(before[i]));
                let k = choose|k: int| 0 <= k < start.len() && start[k] == before[i];
                assert(entries[k].room == one && entries[entries.len() - 1].room == other);
            }
        }
    }
}

pub(crate) proof fn lemma_split_holds(
    entries: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    space: u64,
    held: bool,
)
    ensures
        forall|entry: TreeRoom| #[trigger]
            spec_split(entries, spaces, space, held).contains(entry) <==> entries.contains(entry)
                && spec_child(spaces, space, entry.room) == held,
        spec_once(entries) ==> spec_once(spec_split(entries, spaces, space, held)),
        forall|one: u64, other: u64| #[trigger]
            spec_before(spec_split(entries, spaces, space, held), one, other) ==> spec_before(
                entries,
                one,
                other,
            ),
        spec_split(entries, spaces, space, held).len() <= entries.len(),
{
    lemma_split_is_a_filter(entries, spaces, space, held);
    lemma_filtered(entries, spec_side(spaces, space, held));
}

pub(crate) proof fn lemma_of_kind_holds(entries: Seq<TreeRoom>, space: bool)
    ensures
        forall|entry: TreeRoom| #[trigger]
            spec_of_kind(entries, space).contains(entry) <==> entries.contains(entry) && entry.space
                == space,
        spec_once(entries) ==> spec_once(spec_of_kind(entries, space)),
        forall|one: u64, other: u64| #[trigger]
            spec_before(spec_of_kind(entries, space), one, other) ==> spec_before(
                entries,
                one,
                other,
            ),
        spec_of_kind(entries, space).len() <= entries.len(),
{
    lemma_of_kind_is_a_filter(entries, space);
    lemma_filtered(entries, spec_kind(space));
}

/// RT-12. The last of a list's entries is of one kind and fresh once at most.
proof fn lemma_kinds_len(entries: Seq<TreeRoom>, one: Seq<u64>, other: Seq<u64>)
    ensures
        spec_of_kind(spec_fresh(entries, one), true).len() + spec_of_kind(
            spec_fresh(entries, other),
            false,
        ).len() <= entries.len(),
    decreases entries.len(),
{
    if entries.len() > 0 {
        let before = entries.drop_last();
        let last = entries.last();
        lemma_kinds_len(before, one, other);
        assert(spec_fresh(before, one).push(last).drop_last() =~= spec_fresh(before, one));
        assert(spec_fresh(before, other).push(last).drop_last() =~= spec_fresh(before, other));
    }
}

/// Whether the entry at `i` is the first of its key in a list, and its key is
/// not among `taken`.
pub(crate) open spec fn spec_is_fresh(entries: Seq<TreeRoom>, taken: Seq<u64>, i: int) -> bool {
    &&& 0 <= i < entries.len()
    &&& !taken.contains(entries[i].room)
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] entries[j]).room != entries[i].room
}

/// RT-4. The fresh entries are the first of each key that is not taken, in
/// the list's order.
pub(crate) proof fn lemma_fresh_holds(entries: Seq<TreeRoom>, taken: Seq<u64>)
    ensures
        forall|entry: TreeRoom| #[trigger]
            spec_fresh(entries, taken).contains(entry) <==> exists|i: int| #[trigger]
                spec_is_fresh(entries, taken, i) && entries[i] == entry,
        spec_once(spec_fresh(entries, taken)),
        forall|one: u64, other: u64| #[trigger]
            spec_before(spec_fresh(entries, taken), one, other) ==> spec_listed_first(
                entries,
                one,
                other,
            ),
    decreases entries.len(),
{
    let fresh = spec_fresh(entries, taken);
    if entries.len() > 0 {
        let start = entries.drop_last();
        let last = entries.last();
        let end = entries.len() - 1;
        let before = spec_fresh(start, taken);
        lemma_fresh_holds(start, taken);
        let kept = spec_is_fresh(entries, taken, end);
        assert(kept <==> !(taken.contains(last.room) || (exists|j: int|
            0 <= j < start.len() && (#[trigger] start[j]).room == last.room))) by {
            if exists|j: int| 0 <= j < start.len() && (#[trigger] start[j]).room == last.room {
                let j = choose|j: int|
                    0 <= j < start.len() && (#[trigger] start[j]).room == last.room;
            } else {
                assert forall|j: int| 0 <= j < end implies (#[trigger] entries[j]).room
                    != last.room by {
                    assert(start[j].room != last.room);
                }
            }
        }
        assert forall|i: int| 0 <= i < end implies (#[trigger] spec_is_fresh(entries, taken, i)
            <==> spec_is_fresh(start, taken, i)) by {
            if spec_is_fresh(start, taken, i) {
                assert forall|j: int| 0 <= j < i implies (#[trigger] entries[j]).room
                    != entries[i].room by {
                    assert(start[j].room != start[i].room);
                }
            }
        }
        assert forall|entry: TreeRoom| #[trigger]
            fresh.contains(entry) <==> exists|i: int| #[trigger]
                spec_is_fresh(entries, taken, i) && entries[i] == entry by {
            if fresh.contains(entry) {
                let k = choose|k: int| 0 <= k < fresh.len() && fresh[k] == entry;
                if k < before.len() {
                    assert(before.contains(entry));
                    let i = choose|i: int| #[trigger]
                        spec_is_fresh(start, taken, i) && start[i] == entry;
                    assert(spec_is_fresh(entries, taken, i) && entries[i] == entry);
                } else {
                }
            }
            if exists|i: int| #[trigger] spec_is_fresh(entries, taken, i) && entries[i] == entry {
                let i = choose|i: int| #[trigger]
                    spec_is_fresh(entries, taken, i) && entries[i] == entry;
                if i < end {
                    assert(before.contains(entry));
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == entry;
                    assert(fresh[k] == entry);
                } else {
                    assert(fresh[fresh.len() - 1] == entry);
                }
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < fresh.len() implies (#[trigger] fresh[i]).room
            != (#[trigger] fresh[j]).room by {
            if j < before.len() {
            } else {
                assert(before.contains(before[i]));
                let k = choose|k: int| #[trigger]
                    spec_is_fresh(start, taken, k) && start[k] == before[i];
            }
        }
        assert forall|one: u64, other: u64| #[trigger]
            spec_before(fresh, one, other) implies spec_listed_first(entries, one, other) by {
            let (i, j) = choose|i: int, j: int|
                0 <= i < j < fresh.len() && (#[trigger] fresh[i]).room == one && (
                #[trigger] fresh[j]).room == other;
            if j < before.len() {
                assert(spec_before(before, one, other));
                let k = choose|k: int|
                    0 <= k < start.len() && (#[trigger] start[k]).room == one && forall|l: int|
                        0 <= l < start.len() && (#[trigger] start[l]).room == other ==> k < l;
                assert forall|l: int|
                    0 <= l < entries.len() && (#[trigger] entries[l]).room == other implies k
                    < l by {
                    if l < end {
                        assert(start[l].room == other);
                    }
                }
            } else {
                assert(before.contains(before[i]));
                let k = choose|k: int| #[trigger]
                    spec_is_fresh(start, taken, k) && start[k] == before[i];
            }
        }
    }
}

/// The key of every entry is taken or fresh.
proof fn lemma_fresh_misses_nothing(entries: Seq<TreeRoom>, taken: Seq<u64>, i: int) -> (first: int)
    requires
        0 <= i < entries.len(),
        !taken.contains(entries[i].room),
    ensures
        0 <= first <= i,
        entries[first].room == entries[i].room,
        spec_is_fresh(entries, taken, first),
        spec_fresh(entries, taken).contains(entries[first]),
    decreases i,
{
    lemma_fresh_holds(entries, taken);
    if exists|j: int| 0 <= j < i && (#[trigger] entries[j]).room == entries[i].room {
        let j = choose|j: int| 0 <= j < i && (#[trigger] entries[j]).room == entries[i].room;
        lemma_fresh_misses_nothing(entries, taken, j)
    } else {
        i
    }
}

/// RT-2. The spaces one step of the walk gives their place.
pub(crate) open spec fn spec_placed(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let row = pending.first();
    if row.open {
        spec_rows(
            spec_split(waiting, spaces, row.room, true),
            (row.depth + 1) as usize,
            closed,
            Some(row.room),
        )
    } else {
        Seq::empty()
    }
}

/// RT-2. The rows one step of the walk draws: a space, and the plain rooms
/// directly under it when it is open.
pub(crate) open spec fn spec_drawn_now(
    pending: Seq<TreeRow>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let row = pending.first();
    if row.open {
        seq![row] + spec_rows(
            spec_split(plain, spaces, row.room, true),
            (row.depth + 1) as usize,
            closed,
            Some(row.room),
        )
    } else {
        seq![row]
    }
}

/// The spaces still waiting after one step of the walk.
pub(crate) open spec fn spec_still_waiting(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
) -> Seq<TreeRoom> {
    if pending.first().open {
        spec_split(waiting, spaces, pending.first().room, false)
    } else {
        waiting
    }
}

/// A walk from nothing draws nothing.
pub(crate) proof fn lemma_walk_of_nothing(
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    ensures
        spec_walk(Seq::empty(), waiting, plain, spaces, closed) == Seq::<TreeRow>::empty(),
{
}

/// The tree, in the parts its walk starts from.
pub(crate) proof fn lemma_tree_parts(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    ensures
        spec_tree_rows(root, top, rooms, spaces, closed) == spec_first_rows(root, top, closed)
            + spec_whole_walk(root, top, rooms, spaces, closed),
{
}

/// What it is to be a child of a space, for another module.
pub(crate) proof fn lemma_child_parts(spaces: Seq<SpaceChildren>, space: u64, room: u64)
    ensures
        spec_child(spaces, space, room) <==> exists|i: int|
            0 <= i < spaces.len() && (#[trigger] spaces[i]).space == space
                && spaces[i].children@.contains(room),
{
}

/// What the row of an entry is, for another module.
pub(crate) proof fn lemma_row_parts(
    entry: TreeRoom,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
)
    ensures
        spec_row(entry, depth, closed, parent) == (TreeRow {
            room: entry.room,
            space: entry.space,
            depth,
            open: entry.space && !closed.contains(entry.room),
            parent,
        }),
{
}

/// One step of the walk, in the parts above.
pub(crate) proof fn lemma_walk_step(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        pending.len() > 0,
    ensures
        spec_walk(pending, waiting, plain, spaces, closed) == spec_drawn_now(
            pending,
            plain,
            spaces,
            closed,
        ) + spec_walk(
            spec_placed(pending, waiting, spaces, closed) + pending.drop_first(),
            spec_still_waiting(pending, waiting, spaces),
            plain,
            spaces,
            closed,
        ),
        (spec_placed(pending, waiting, spaces, closed) + pending.drop_first()).len()
            + spec_still_waiting(pending, waiting, spaces).len() + 1 == pending.len()
            + waiting.len(),
{
    lemma_split_len(waiting, spaces, pending.first().room);
}

/// What holds between two steps of the walk. `room_for` bounds the depth of a
/// row that is still to be placed.
pub(crate) open spec fn spec_ready(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
    room_for: int,
) -> bool {
    &&& room_for + plain.len() <= usize::MAX
    &&& forall|i: int|
        0 <= i < pending.len() ==> {
            let row = #[trigger] pending[i];
            &&& row.space
            &&& row.open == !closed.contains(row.room)
            &&& row.depth + waiting.len() <= room_for
            &&& row.parent is None <==> row.depth == 0
            &&& !spec_has(waiting, row.room)
            &&& row.parent matches Some(parent) ==> {
                &&& !spec_has(plain, row.room)
                &&& !spec_drawn(pending, parent)
                &&& !spec_has(waiting, parent)
            }
        }
    &&& forall|i: int, j: int|
        0 <= i < j < pending.len() ==> (#[trigger] pending[i]).room != (#[trigger] pending[j]).room
            && pending[i].depth >= pending[j].depth
    &&& spec_once(waiting)
    &&& spec_once(plain)
    &&& forall|i: int| 0 <= i < waiting.len() ==> (#[trigger] waiting[i]).space
    &&& forall|i: int| 0 <= i < plain.len() ==> !(#[trigger] plain[i]).space
    &&& forall|i: int| 0 <= i < waiting.len() ==> !spec_has(plain, (#[trigger] waiting[i]).room)
}

/// A space as an entry of a list.
pub(crate) open spec fn spec_a_space(room: u64) -> TreeRoom {
    TreeRoom { room, space: true }
}

/// A room that is no space as an entry of a list.
pub(crate) open spec fn spec_a_room(room: u64) -> TreeRoom {
    TreeRoom { room, space: false }
}

/// Rows of entries side by side keep the entries' order.
pub(crate) proof fn lemma_rows_hold(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
)
    ensures
        spec_rows(entries, depth, closed, parent).len() == entries.len(),
        forall|i: int|
            0 <= i < entries.len() ==> {
                let row = #[trigger] spec_rows(entries, depth, closed, parent)[i];
                &&& row == spec_row(entries[i], depth, closed, parent)
                &&& entries.contains(TreeRoom { room: row.room, space: row.space })
            },
        forall|i: int, j: int|
            0 <= i < j < entries.len() ==> spec_before(
                entries,
                (#[trigger] spec_rows(entries, depth, closed, parent)[i]).room,
                (#[trigger] spec_rows(entries, depth, closed, parent)[j]).room,
            ),
        forall|entry: TreeRoom| #[trigger]
            entries.contains(entry) ==> spec_rows(entries, depth, closed, parent).contains(
                spec_row(entry, depth, closed, parent),
            ),
{
    let rows = spec_rows(entries, depth, closed, parent);
    assert forall|i: int, j: int| 0 <= i < j < entries.len() implies spec_before(
        entries,
        (#[trigger] rows[i]).room,
        (#[trigger] rows[j]).room,
    ) by {}
    assert forall|entry: TreeRoom| #[trigger] entries.contains(entry) implies rows.contains(
        spec_row(entry, depth, closed, parent),
    ) by {
        let i = choose|i: int| 0 <= i < entries.len() && entries[i] == entry;
        assert(rows[i] == spec_row(entry, depth, closed, parent));
    }
}

/// What the rows of one step are.
pub(crate) proof fn lemma_drawn_now(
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
            let now = spec_drawn_now(pending, plain, spaces, closed);
            let row = pending.first();
            &&& now.len() > 0
            &&& now[0] == row
            &&& forall|i: int|
                1 <= i < now.len() ==> {
                    let under = #[trigger] now[i];
                    &&& row.open
                    &&& !under.space
                    &&& !under.open
                    &&& under.depth == row.depth + 1
                    &&& under.parent == Some(row.room)
                    &&& plain.contains(spec_a_room(under.room))
                    &&& spec_child(spaces, row.room, under.room)
                }
            &&& forall|i: int, j: int|
                1 <= i < j < now.len() ==> spec_before(
                    plain,
                    (#[trigger] now[i]).room,
                    (#[trigger] now[j]).room,
                ) && now[i].room != now[j].room
            &&& forall|entry: TreeRoom|
                row.open && #[trigger] plain.contains(entry) && spec_child(
                    spaces,
                    row.room,
                    entry.room,
                ) ==> exists|i: int| 1 <= i < now.len() && (#[trigger] now[i]).room == entry.room
        }),
{
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let row = pending.first();
    if row.open {
        let held = spec_split(plain, spaces, row.room, true);
        let depth = (row.depth + 1) as usize;
        lemma_split_holds(plain, spaces, row.room, true);
        lemma_rows_hold(held, depth, closed, Some(row.room));
        let rows = spec_rows(held, depth, closed, Some(row.room));
        assert forall|i: int| 1 <= i < now.len() implies {
            let under = #[trigger] now[i];
            &&& !under.space
            &&& !under.open
            &&& under.depth == row.depth + 1
            &&& under.parent == Some(row.room)
            &&& plain.contains(spec_a_room(under.room))
            &&& spec_child(spaces, row.room, under.room)
        } by {
            let under = rows[i - 1];
            assert(now[i] == under);
            let entry = TreeRoom { room: under.room, space: under.space };
            assert(held.contains(entry));
            assert(plain.contains(entry));
            let k = choose|k: int| 0 <= k < plain.len() && plain[k] == entry;
            assert(!plain[k].space);
            assert(entry == spec_a_room(under.room));
        }
        assert forall|i: int, j: int| 1 <= i < j < now.len() implies spec_before(
            plain,
            (#[trigger] now[i]).room,
            (#[trigger] now[j]).room,
        ) && now[i].room != now[j].room by {
            assert(now[i] == rows[i - 1] && now[j] == rows[j - 1]);
            assert(spec_before(held, rows[i - 1].room, rows[j - 1].room));
            assert(held[i - 1].room != held[j - 1].room);
        }
        assert forall|entry: TreeRoom| #[trigger]
            plain.contains(entry) && spec_child(spaces, row.room, entry.room) implies exists|i: int|

            1 <= i < now.len() && (#[trigger] now[i]).room == entry.room by {
            assert(held.contains(entry));
            let k = choose|k: int| 0 <= k < held.len() && held[k] == entry;
            assert(now[k + 1] == rows[k]);
            assert(now[k + 1].room == entry.room);
        }
    }
}

/// What the spaces placed in one step are, and that the walk is ready for the
/// next.
pub(crate) proof fn lemma_next_step(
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
            let row = pending.first();
            let placed = spec_placed(pending, waiting, spaces, closed);
            let next = placed + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            &&& spec_ready(next, still, plain, closed, room_for)
            &&& forall|i: int|
                0 <= i < placed.len() ==> {
                    let under = #[trigger] placed[i];
                    &&& row.open
                    &&& under.space
                    &&& under.depth == row.depth + 1
                    &&& under.parent == Some(row.room)
                    &&& waiting.contains(spec_a_space(under.room))
                    &&& spec_child(spaces, row.room, under.room)
                }
            &&& forall|i: int, j: int|
                0 <= i < j < placed.len() ==> spec_before(
                    waiting,
                    (#[trigger] placed[i]).room,
                    (#[trigger] placed[j]).room,
                )
            &&& forall|entry: TreeRoom| #[trigger]
                waiting.contains(entry) ==> if row.open && spec_child(
                    spaces,
                    row.room,
                    entry.room,
                ) {
                    spec_drawn(placed, entry.room)
                } else {
                    still.contains(entry)
                }
            &&& forall|entry: TreeRoom| #[trigger]
                still.contains(entry) ==> waiting.contains(entry) && !(row.open && spec_child(
                    spaces,
                    row.room,
                    entry.room,
                ))
            &&& forall|one: u64, other: u64| #[trigger]
                spec_before(still, one, other) ==> spec_before(waiting, one, other)
            &&& !spec_has(still, row.room)
            &&& !spec_drawn(next, row.room)
            &&& still.len() <= waiting.len()
        }),
{
    let row = pending.first();
    let rest = pending.drop_first();
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + rest;
    let still = spec_still_waiting(pending, waiting, spaces);
    let held = spec_split(waiting, spaces, row.room, true);
    let depth = (row.depth + 1) as usize;
    assert(row == pending[0]);
    lemma_split_holds(waiting, spaces, row.room, true);
    lemma_split_holds(waiting, spaces, row.room, false);
    lemma_split_len(waiting, spaces, row.room);
    lemma_rows_hold(held, depth, closed, Some(row.room));
    assert forall|i: int| 0 <= i < placed.len() implies {
        let under = #[trigger] placed[i];
        &&& row.open
        &&& under.space
        &&& under.open == !closed.contains(under.room)
        &&& under.depth == row.depth + 1
        &&& under.depth + still.len() <= room_for
        &&& under.parent == Some(row.room)
        &&& waiting.contains(spec_a_space(under.room))
        &&& spec_child(spaces, row.room, under.room)
        &&& held.contains(spec_a_space(under.room))
    } by {
        let under = placed[i];
        let entry = TreeRoom { room: under.room, space: under.space };
        assert(held.contains(entry));
        assert(waiting.contains(entry));
        let k = choose|k: int| 0 <= k < waiting.len() && waiting[k] == entry;
        assert(waiting[k].space);
        assert(entry == spec_a_space(under.room));
    }
    assert forall|entry: TreeRoom| #[trigger] waiting.contains(entry) implies if row.open
        && spec_child(spaces, row.room, entry.room) {
        spec_drawn(placed, entry.room)
    } else {
        still.contains(entry)
    } by {
        if row.open && spec_child(spaces, row.room, entry.room) {
            assert(held.contains(entry));
            let k = choose|k: int| 0 <= k < held.len() && held[k] == entry;
            assert(placed[k].room == entry.room);
        }
    }
    // No key is both waiting and pending, and one placed waits no longer.
    assert forall|key: u64| spec_has(still, key) implies spec_has(waiting, key) && !spec_drawn(
        next,
        key,
    ) by {
        let k = choose|k: int| 0 <= k < still.len() && (#[trigger] still[k]).room == key;
        assert(still.contains(still[k]));
        assert(waiting.contains(still[k]));
        let l = choose|l: int| 0 <= l < waiting.len() && waiting[l] == still[k];
        assert(waiting[l].room == key);
        if spec_drawn(next, key) {
            let i = choose|i: int| 0 <= i < next.len() && (#[trigger] next[i]).room == key;
            if i < placed.len() {
                assert(next[i] == placed[i]);
                assert(spec_child(spaces, row.room, key));
            } else {
                assert(next[i] == pending[i - placed.len() + 1]);
            }
        }
    }
    assert(!spec_drawn(next, row.room)) by {
        if spec_drawn(next, row.room) {
            let i = choose|i: int| 0 <= i < next.len() && (#[trigger] next[i]).room == row.room;
            if i < placed.len() {
                assert(next[i] == placed[i]);
                let k = choose|k: int|
                    0 <= k < waiting.len() && waiting[k] == spec_a_space(row.room);
                assert(waiting[k].room == row.room);
            } else {
                assert(next[i] == pending[i - placed.len() + 1]);
            }
        }
    }
    assert forall|i: int| 0 <= i < next.len() implies {
        let under = #[trigger] next[i];
        &&& under.space
        &&& under.open == !closed.contains(under.room)
        &&& under.depth + still.len() <= room_for
        &&& under.parent is None <==> under.depth == 0
        &&& !spec_has(still, under.room)
        &&& under.parent matches Some(parent) ==> {
            &&& !spec_has(plain, under.room)
            &&& !spec_drawn(next, parent)
            &&& !spec_has(still, parent)
        }
    } by {
        let under = next[i];
        if i < placed.len() {
            assert(under == placed[i]);
            let k = choose|k: int| 0 <= k < waiting.len() && waiting[k] == spec_a_space(under.room);
            assert(!spec_has(plain, waiting[k].room));
        } else {
            assert(under == pending[i - placed.len() + 1]);
            if let Some(parent) = under.parent {
                if spec_drawn(next, parent) {
                    let j = choose|j: int|
                        0 <= j < next.len() && (#[trigger] next[j]).room == parent;
                    if j < placed.len() {
                        assert(next[j] == placed[j]);
                        let k = choose|k: int|
                            0 <= k < waiting.len() && waiting[k] == spec_a_space(parent);
                        assert(waiting[k].room == parent);
                    } else {
                        assert(next[j] == pending[j - placed.len() + 1]);
                    }
                }
            }
        }
        assert(spec_drawn(next, under.room));
    }
    assert forall|i: int, j: int| 0 <= i < j < next.len() implies (#[trigger] next[i]).room != (
    #[trigger] next[j]).room && next[i].depth >= next[j].depth by {
        if j < placed.len() {
            assert(next[i] == placed[i] && next[j] == placed[j]);
            assert(held[i].room != held[j].room);
        } else if i < placed.len() {
            assert(next[i] == placed[i]);
            assert(next[j] == pending[j - placed.len() + 1]);
            let k = choose|k: int|
                0 <= k < waiting.len() && waiting[k] == spec_a_space(placed[i].room);
            assert(waiting[k].room == placed[i].room);
        } else {
            assert(next[i] == pending[i - placed.len() + 1]);
            assert(next[j] == pending[j - placed.len() + 1]);
        }
    }
    assert forall|i: int| 0 <= i < still.len() implies (#[trigger] still[i]).space && !spec_has(
        plain,
        still[i].room,
    ) by {
        assert(still.contains(still[i]));
        let k = choose|k: int| 0 <= k < waiting.len() && waiting[k] == still[i];
        assert(waiting[k].space);
    }
    if spec_has(still, row.room) {
        assert(spec_has(waiting, pending[0].room));
    }
}

/// What a row of the walk is: one that was pending, or one under a space that
/// was pending or waiting.
pub(crate) open spec fn spec_fits(
    row: TreeRow,
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
) -> bool {
    &&& row.open == (row.space && !closed.contains(row.room))
    &&& row.parent is None <==> row.depth == 0
    &&& row.space ==> spec_drawn(pending, row.room) || waiting.contains(spec_a_space(row.room))
    &&& !row.space ==> plain.contains(spec_a_room(row.room))
    &&& !pending.contains(row) ==> {
        &&& row.parent matches Some(parent) && (spec_drawn(pending, parent) || spec_has(
            waiting,
            parent,
        ))
        &&& row.space ==> waiting.contains(spec_a_space(row.room))
    }
}

/// A row that fits the next step of the walk fits this one.
proof fn lemma_fits_the_step_before(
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
        spec_fits(
            row,
            spec_placed(pending, waiting, spaces, closed) + pending.drop_first(),
            spec_still_waiting(pending, waiting, spaces),
            plain,
            closed,
        ),
    ensures
        spec_fits(row, pending, waiting, plain, closed),
{
    let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
    let still = spec_still_waiting(pending, waiting, spaces);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    if spec_drawn(next, row.room) {
        let i = choose|i: int| 0 <= i < next.len() && (#[trigger] next[i]).room == row.room;
        if pending.contains(next[i]) {
            let j = choose|j: int| 0 <= j < pending.len() && pending[j] == next[i];
        }
    }
    if let Some(parent) = row.parent {
        if !spec_drawn(pending, parent) && !spec_has(waiting, parent) {
            lemma_parent_was_there(pending, waiting, plain, spaces, closed, room_for, parent);
        }
    }
}

/// Every row of the walk fits.
pub(crate) proof fn lemma_walk_rows(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
    ensures
        forall|m: int|
            0 <= m < spec_walk(pending, waiting, plain, spaces, closed).len() ==> spec_fits(
                #[trigger] spec_walk(pending, waiting, plain, spaces, closed)[m],
                pending,
                waiting,
                plain,
                closed,
            ),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_rows(next, still, plain, spaces, closed, room_for);
        assert forall|m: int| 0 <= m < walk.len() implies spec_fits(
            #[trigger] walk[m],
            pending,
            waiting,
            plain,
            closed,
        ) by {
            if m < now.len() {
                lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
            } else {
                lemma_fits_the_step_before(
                    pending,
                    waiting,
                    plain,
                    spaces,
                    closed,
                    room_for,
                    walk[m],
                );
            }
        }
    }
}

/// Every pending row is one of the walk.
proof fn lemma_pending_is_drawn(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    row: TreeRow,
)
    requires
        pending.contains(row),
    ensures
        spec_walk(pending, waiting, plain, spaces, closed).contains(row),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    let still = spec_still_waiting(pending, waiting, spaces);
    let later = spec_walk(next, still, plain, spaces, closed);
    lemma_walk_step(pending, waiting, plain, spaces, closed);
    let i = choose|i: int| 0 <= i < pending.len() && pending[i] == row;
    if i == 0 {
        assert(walk[0] == row);
    } else {
        assert(next[placed.len() + i - 1] == row);
        lemma_pending_is_drawn(next, still, plain, spaces, closed, row);
        let m = choose|m: int| 0 <= m < later.len() && later[m] == row;
        assert(walk[now.len() + m] == row);
    }
}

/// RT-4. No two rows of the walk have the same parent and room, and no two
/// rows of one room are both spaces.
pub(crate) proof fn lemma_walk_once(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            forall|a: int, b: int|
                0 <= a < b < walk.len() && (#[trigger] walk[a]).room == (#[trigger] walk[b]).room
                    ==> walk[a].parent != walk[b].parent && !(walk[a].space && walk[b].space)
        }),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_once(next, still, plain, spaces, closed, room_for);
        lemma_walk_rows(next, still, plain, spaces, closed, room_for);
        lemma_contains_has(waiting);
        lemma_contains_has(plain);
        lemma_contains_has(still);
        assert forall|a: int, b: int|
            0 <= a < b < walk.len() && (#[trigger] walk[a]).room == (
            #[trigger] walk[b]).room implies walk[a].parent != walk[b].parent && !(walk[a].space
            && walk[b].space) by {
            if a >= now.len() {
            } else if b < now.len() {
            } else {
                let under = later[b - now.len()];
                if a > 0 && under.parent == Some(row.room) {
                    let i = choose|i: int| 0 <= i < next.len() && next[i] == under;
                    if i < placed.len() {
                        let k = choose|k: int|
                            0 <= k < waiting.len() && waiting[k] == spec_a_space(under.room);
                    } else {
                    }
                }
            }
        }
    }
}

/// An entry of a list has its key there.
proof fn lemma_contains_has(entries: Seq<TreeRoom>)
    ensures
        forall|entry: TreeRoom| #[trigger]
            entries.contains(entry) ==> spec_has(entries, entry.room),
{
}

/// RT-5. Every waiting space an open row's children list holds has a row, and
/// every plain room it holds has one under that very row.
proof fn lemma_walk_misses_nothing(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    a: int,
    entry: TreeRoom,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        0 <= a < spec_walk(pending, waiting, plain, spaces, closed).len(),
        spec_walk(pending, waiting, plain, spaces, closed)[a].open,
        spec_child(spaces, spec_walk(pending, waiting, plain, spaces, closed)[a].room, entry.room),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            &&& waiting.contains(entry) ==> exists|b: int|
                0 <= b < walk.len() && (#[trigger] walk[b]).room == entry.room && walk[b].space
            &&& plain.contains(entry) ==> exists|b: int|
                0 <= b < walk.len() && (#[trigger] walk[b]).room == entry.room && walk[b].parent
                    == Some(walk[a].room) && !walk[b].space
        }),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_rows(next, still, plain, spaces, closed, room_for);
        if a < now.len() {
            if plain.contains(entry) {
                let i = choose|i: int| 1 <= i < now.len() && (#[trigger] now[i]).room == entry.room;
                assert(walk[i] == now[i]);
            }
        } else {
            lemma_walk_misses_nothing(
                next,
                still,
                plain,
                spaces,
                closed,
                room_for,
                a - now.len(),
                entry,
            );
            if plain.contains(entry) {
                let b = choose|b: int|
                    0 <= b < later.len() && (#[trigger] later[b]).room == entry.room
                        && later[b].parent == Some(walk[a].room) && !later[b].space;
                assert(walk[now.len() + b] == later[b]);
            }
            if still.contains(entry) {
                let b = choose|b: int|
                    0 <= b < later.len() && (#[trigger] later[b]).room == entry.room
                        && later[b].space;
                assert(walk[now.len() + b] == later[b]);
            }
        }
        if waiting.contains(entry) && !still.contains(entry) {
            let i = choose|i: int|
                0 <= i < placed.len() && (#[trigger] placed[i]).room == entry.room;
            assert(next[i] == placed[i]);
            lemma_pending_is_drawn(next, still, plain, spaces, closed, placed[i]);
            let b = choose|b: int| 0 <= b < later.len() && later[b] == placed[i];
            assert(walk[now.len() + b] == placed[i]);
        }
    }
}

/// RT-2. No row above one that was pending is less deep than it.
proof fn lemma_nothing_above_is_less_deep(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    b: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        0 <= b < spec_walk(pending, waiting, plain, spaces, closed).len(),
        pending.contains(spec_walk(pending, waiting, plain, spaces, closed)[b]),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            forall|m: int| 0 <= m <= b ==> (#[trigger] walk[m]).depth >= walk[b].depth
        }),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        let i = choose|i: int| 0 <= i < pending.len() && pending[i] == walk[b];
        if b >= now.len() {
            assert(walk[b] != walk[0]) by {
                lemma_walk_once(pending, waiting, plain, spaces, closed, room_for);
            }
            lemma_still_pending(pending, waiting, plain, spaces, closed, room_for);
            lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
            lemma_nothing_above_is_less_deep(
                next,
                still,
                plain,
                spaces,
                closed,
                room_for,
                b - now.len(),
            );
        }
    }
}

/// RT-2. Where the row at `b` stands: under the open row at `a`, whose
/// children list holds it, and for a space no open row above does.
pub(crate) open spec fn spec_placed_under(
    rows: Seq<TreeRow>,
    spaces: Seq<SpaceChildren>,
    a: int,
    b: int,
) -> bool {
    &&& spec_stands_under(rows, a, b)
    &&& rows[a].open
    &&& rows[b].parent == Some(rows[a].room)
    &&& spec_child(spaces, rows[a].room, rows[b].room)
    &&& rows[b].space ==> forall|c: int|
        0 <= c < a && (#[trigger] rows[c]).open ==> !spec_child(spaces, rows[c].room, rows[b].room)
}

/// RT-2. Every row of the walk that was not pending stands under one.
proof fn lemma_walk_under(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    b: int,
) -> (a: int)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        0 <= b < spec_walk(pending, waiting, plain, spaces, closed).len(),
        !pending.contains(spec_walk(pending, waiting, plain, spaces, closed)[b]),
    ensures
        spec_placed_under(spec_walk(pending, waiting, plain, spaces, closed), spaces, a, b),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() == 0 {
        0
    } else {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_rows(next, still, plain, spaces, closed, room_for);
        if b < now.len() {
            0
        } else {
            let under = later[b - now.len()];
            if next.contains(under) {
                let i = choose|i: int| 0 <= i < next.len() && next[i] == under;
                lemma_nothing_above_is_less_deep(
                    next,
                    still,
                    plain,
                    spaces,
                    closed,
                    room_for,
                    b - now.len(),
                );
                0
            } else {
                let a = lemma_walk_under(
                    next,
                    still,
                    plain,
                    spaces,
                    closed,
                    room_for,
                    b - now.len(),
                );
                a + now.len()
            }
        }
    }
}

/// Whether a row of one key comes before a row of another.
pub(crate) open spec fn spec_row_before(rows: Seq<TreeRow>, one: u64, other: u64) -> bool {
    exists|i: int, j: int|
        0 <= i < j < rows.len() && (#[trigger] rows[i]).room == one && (#[trigger] rows[j]).room
            == other
}

/// RT-3. How two rows with one parent stand: both were pending, in that
/// order; or the plain rooms come first, and each kind in its list's order.
pub(crate) open spec fn spec_in_order(
    one: TreeRow,
    other: TreeRow,
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
) -> bool {
    if pending.contains(one) {
        pending.contains(other) && spec_row_before(pending, one.room, other.room)
    } else {
        &&& !pending.contains(other)
        &&& if one.space {
            other.space && spec_before(waiting, one.room, other.room)
        } else {
            other.space || spec_before(plain, one.room, other.room)
        }
    }
}

pub(crate) proof fn lemma_walk_order(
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
        0 <= a < b < spec_walk(pending, waiting, plain, spaces, closed).len(),
        spec_walk(pending, waiting, plain, spaces, closed)[a].parent == spec_walk(
            pending,
            waiting,
            plain,
            spaces,
            closed,
        )[b].parent,
    ensures
        spec_in_order(
            spec_walk(pending, waiting, plain, spaces, closed)[a],
            spec_walk(pending, waiting, plain, spaces, closed)[b],
            pending,
            waiting,
            plain,
        ),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let rest = pending.drop_first();
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + rest;
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_rows(next, still, plain, spaces, closed, room_for);
        lemma_still_pending(pending, waiting, plain, spaces, closed, room_for);
        if a < now.len() {
            if b < now.len() {
            } else {
                let other = later[b - now.len()];
                if a == 0 {
                    if let Some(parent) = row.parent {
                        if !next.contains(other) {
                            lemma_parent_was_there(
                                pending,
                                waiting,
                                plain,
                                spaces,
                                closed,
                                room_for,
                                parent,
                            );
                        }
                    }
                    let j = choose|j: int| 0 <= j < pending.len() && pending[j] == other;
                }
            }
        } else {
            let one = later[a - now.len()];
            let other = later[b - now.len()];
            lemma_walk_once(pending, waiting, plain, spaces, closed, room_for);
            lemma_walk_order(
                next,
                still,
                plain,
                spaces,
                closed,
                room_for,
                a - now.len(),
                b - now.len(),
            );
            lemma_order_before_the_step(
                pending,
                waiting,
                plain,
                spaces,
                closed,
                room_for,
                one,
                other,
            );
        }
    }
}

/// Two rows with one parent that stand in order from the next step on stand
/// in order from this one on.
proof fn lemma_order_before_the_step(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    one: TreeRow,
    other: TreeRow,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        one.parent == other.parent,
        spec_in_order(
            one,
            other,
            spec_placed(pending, waiting, spaces, closed) + pending.drop_first(),
            spec_still_waiting(pending, waiting, spaces),
            plain,
        ),
        one != pending.first(),
        other != pending.first(),
    ensures
        spec_in_order(one, other, pending, waiting, plain),
{
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_still_pending(pending, waiting, plain, spaces, closed, room_for);
    if next.contains(one) {
        let (i, j) = choose|i: int, j: int|
            0 <= i < j < next.len() && (#[trigger] next[i]).room == one.room && (
            #[trigger] next[j]).room == other.room;
        let k = choose|k: int| 0 <= k < next.len() && next[k] == one;
        let l = choose|l: int| 0 <= l < next.len() && next[l] == other;
        if i < placed.len() {
            if j < placed.len() {
            } else {
            }
        } else {
        }
    }
}

/// Which of the rows of the next step were pending before it.
pub(crate) proof fn lemma_still_pending(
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
            let row = pending.first();
            let placed = spec_placed(pending, waiting, spaces, closed);
            let next = placed + pending.drop_first();
            &&& forall|other: TreeRow| #[trigger]
                next.contains(other) <==> placed.contains(other) || (pending.contains(other)
                    && other != row)
            &&& forall|other: TreeRow| #[trigger]
                placed.contains(other) ==> !pending.contains(other) && other.parent == Some(
                    row.room,
                )
            &&& forall|other: TreeRow| #[trigger]
                pending.contains(other) ==> other.parent != Some(row.room)
            &&& forall|i: int|
                1 <= i < spec_drawn_now(pending, plain, spaces, closed).len() ==> !pending.contains(
                    #[trigger] spec_drawn_now(pending, plain, spaces, closed)[i],
                )
        }),
{
    let row = pending[0];
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    assert forall|other: TreeRow| #[trigger]
        next.contains(other) <==> placed.contains(other) || (pending.contains(other) && other
            != row) by {
        if next.contains(other) {
            let i = choose|i: int| 0 <= i < next.len() && next[i] == other;
            if i < placed.len() {
            } else {
            }
        }
        if placed.contains(other) {
            let i = choose|i: int| 0 <= i < placed.len() && placed[i] == other;
            assert(next[i] == other);
        }
        if pending.contains(other) && other != row {
            let i = choose|i: int| 0 <= i < pending.len() && pending[i] == other;
            assert(next[placed.len() + i - 1] == other);
        }
    }
}

/// A key under which a pending row stands is neither pending nor waiting
/// after the step.
proof fn lemma_parent_was_there(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    parent: u64,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        !spec_drawn(pending, parent),
        !spec_has(waiting, parent),
    ensures
        !spec_drawn(spec_placed(pending, waiting, spaces, closed) + pending.drop_first(), parent),
        !spec_has(spec_still_waiting(pending, waiting, spaces), parent),
{
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    let still = spec_still_waiting(pending, waiting, spaces);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    if spec_drawn(next, parent) {
        let i = choose|i: int| 0 <= i < next.len() && (#[trigger] next[i]).room == parent;
        if i < placed.len() {
        } else {
        }
    }
    if spec_has(still, parent) {
        let i = choose|i: int| 0 <= i < still.len() && (#[trigger] still[i]).room == parent;
        assert(still.contains(still[i]));
    }
}

/// The tab's own plain rooms, as they are drawn before the walk.
pub(crate) open spec fn spec_first_rows(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    spec_rows(spec_of_kind(spec_fresh(top, spec_root_taken(root)), false), 0, closed, None)
}

/// The tab's own spaces, from which the walk starts.
pub(crate) open spec fn spec_first_spaces(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    spec_rows(spec_of_kind(spec_fresh(top, spec_root_taken(root)), true), 0, closed, None)
}

/// The spaces that wait when the walk starts.
pub(crate) open spec fn spec_first_waiting(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
) -> Seq<TreeRoom> {
    spec_of_kind(
        spec_fresh(rooms, spec_root_taken(root) + top.map_values(|entry: TreeRoom| entry.room)),
        true,
    )
}

/// The account's plain rooms.
pub(crate) open spec fn spec_account_plain(root: Option<u64>, rooms: Seq<TreeRoom>) -> Seq<
    TreeRoom,
> {
    spec_of_kind(spec_fresh(rooms, spec_root_taken(root)), false)
}

/// The walk from the tab's own spaces.
pub(crate) open spec fn spec_whole_walk(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    spec_walk(
        spec_first_spaces(root, top, closed),
        spec_first_waiting(root, top, rooms),
        spec_account_plain(root, rooms),
        spaces,
        closed,
    )
}

/// The keys that no waiting space has when the walk starts.
pub(crate) proof fn lemma_taken_at_first(root: Option<u64>, top: Seq<TreeRoom>, key: u64)
    ensures
        (spec_root_taken(root) + top.map_values(|entry: TreeRoom| entry.room)).contains(key) <==> (
        root == Some(key) || spec_has(top, key)),
        spec_root_taken(root).contains(key) <==> root == Some(key),
{
    let taken = spec_root_taken(root);
    let keys = top.map_values(|entry: TreeRoom| entry.room);
    if root == Some(key) {
        assert((taken + keys)[0] == key);
    }
    if spec_has(top, key) {
        let t = choose|t: int| 0 <= t < top.len() && (#[trigger] top[t]).room == key;
        assert((taken + keys)[taken.len() + t] == key);
    }
    if (taken + keys).contains(key) {
        let i = choose|i: int| 0 <= i < (taken + keys).len() && (taken + keys)[i] == key;
    }
}

/// The walk is ready to start.
pub(crate) proof fn lemma_ready_at_first(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    closed: Seq<u64>,
)
    requires
        rooms.len() <= usize::MAX,
    ensures
        spec_ready(
            spec_first_spaces(root, top, closed),
            spec_first_waiting(root, top, rooms),
            spec_account_plain(root, rooms),
            closed,
            spec_first_waiting(root, top, rooms).len() as int,
        ),
{
    let taken = spec_root_taken(root);
    let placed = taken + top.map_values(|entry: TreeRoom| entry.room);
    let own = spec_fresh(top, taken);
    let own_spaces = spec_of_kind(own, true);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    lemma_kinds_len(rooms, placed, taken);
    lemma_fresh_holds(top, taken);
    lemma_fresh_holds(rooms, placed);
    lemma_fresh_holds(rooms, taken);
    lemma_of_kind_holds(own, true);
    lemma_of_kind_holds(spec_fresh(rooms, placed), true);
    lemma_of_kind_holds(spec_fresh(rooms, taken), false);
    assert forall|i: int| 0 <= i < pending.len() implies !spec_has(
        waiting,
        (#[trigger] pending[i]).room,
    ) && pending[i].space by {
        assert(own_spaces.contains(own_spaces[i]));
        assert(own.contains(own_spaces[i]));
        let t = choose|t: int| #[trigger] spec_is_fresh(top, taken, t) && top[t] == own_spaces[i];
        assert(top[t].room == pending[i].room);
        lemma_taken_at_first(root, top, pending[i].room);
        if spec_has(waiting, pending[i].room) {
            let k = choose|k: int|
                0 <= k < waiting.len() && (#[trigger] waiting[k]).room == pending[i].room;
            assert(waiting.contains(waiting[k]));
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < pending.len() implies (#[trigger] pending[i]).room
        != (#[trigger] pending[j]).room by {
        assert(own_spaces[i].room != own_spaces[j].room);
    }
    assert forall|i: int| 0 <= i < waiting.len() implies (#[trigger] waiting[i]).space && !spec_has(
        plain,
        waiting[i].room,
    ) by {
        assert(waiting.contains(waiting[i]));
        if spec_has(plain, waiting[i].room) {
            let k = choose|k: int|
                0 <= k < plain.len() && (#[trigger] plain[k]).room == waiting[i].room;
            assert(plain.contains(plain[k]));
            let one = choose|r: int| #[trigger]
                spec_is_fresh(rooms, placed, r) && rooms[r] == waiting[i];
            let other = choose|r: int| #[trigger]
                spec_is_fresh(rooms, taken, r) && rooms[r] == plain[k];
            assert(one == other);
        }
    }
    assert forall|i: int| 0 <= i < plain.len() implies !(#[trigger] plain[i]).space by {
        assert(plain.contains(plain[i]));
    }
}

/// RT-1. The rows before the walk: the tab's own plain rooms.
pub(crate) proof fn lemma_first_rows(root: Option<u64>, top: Seq<TreeRoom>, closed: Seq<u64>)
    ensures
        ({
            let first = spec_first_rows(root, top, closed);
            &&& forall|i: int|
                0 <= i < first.len() ==> {
                    let row = #[trigger] first[i];
                    &&& !row.space
                    &&& !row.open
                    &&& row.depth == 0
                    &&& row.parent is None
                    &&& root != Some(row.room)
                    &&& top.contains(spec_a_room(row.room))
                    &&& forall|s: int|
                        0 <= s < spec_first_spaces(root, top, closed).len() ==> (
                        #[trigger] spec_first_spaces(root, top, closed)[s]).room != row.room
                }
            &&& forall|i: int, j: int|
                0 <= i < j < first.len() ==> spec_listed_first(
                    top,
                    (#[trigger] first[i]).room,
                    (#[trigger] first[j]).room,
                ) && first[i].room != first[j].room
        }),
        ({
            let first = spec_first_spaces(root, top, closed);
            &&& forall|i: int|
                0 <= i < first.len() ==> {
                    let row = #[trigger] first[i];
                    &&& row.depth == 0
                    &&& row.space
                    &&& root != Some(row.room)
                    &&& top.contains(spec_a_space(row.room))
                }
            &&& forall|one: u64, other: u64| #[trigger]
                spec_row_before(first, one, other) ==> spec_listed_first(top, one, other)
        }),
{
    let taken = spec_root_taken(root);
    let own = spec_fresh(top, taken);
    let own_plain = spec_of_kind(own, false);
    let own_spaces = spec_of_kind(own, true);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    lemma_fresh_holds(top, taken);
    lemma_of_kind_holds(own, false);
    lemma_of_kind_holds(own, true);
    lemma_rows_hold(own_spaces, 0, closed, None);
    assert forall|i: int| 0 <= i < pending.len() implies {
        let row = #[trigger] pending[i];
        &&& row.depth == 0
        &&& row.space
        &&& root != Some(row.room)
        &&& top.contains(spec_a_space(row.room))
        &&& own.contains(spec_a_space(row.room))
    } by {
        let entry = own_spaces[i];
        assert(own_spaces.contains(entry));
        assert(own.contains(entry));
        assert(entry == spec_a_space(pending[i].room));
        lemma_taken_at_first(root, top, pending[i].room);
    }
    assert forall|i: int| 0 <= i < first.len() implies {
        let row = #[trigger] first[i];
        &&& !row.space
        &&& !row.open
        &&& row.depth == 0
        &&& row.parent is None
        &&& root != Some(row.room)
        &&& top.contains(spec_a_room(row.room))
        &&& forall|s: int| 0 <= s < pending.len() ==> (#[trigger] pending[s]).room != row.room
    } by {
        let entry = own_plain[i];
        assert(own_plain.contains(entry));
        assert(own.contains(entry));
        assert(entry == spec_a_room(first[i].room));
        lemma_taken_at_first(root, top, first[i].room);
        assert forall|s: int| 0 <= s < pending.len() implies (#[trigger] pending[s]).room
            != first[i].room by {
            assert(own.contains(spec_a_space(pending[s].room)));
            let k = choose|k: int| 0 <= k < own.len() && own[k] == entry;
            let l = choose|l: int| 0 <= l < own.len() && own[l] == spec_a_space(pending[s].room);
            assert(k != l);
            assert(own[k].room != own[l].room);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < first.len() implies spec_listed_first(
        top,
        (#[trigger] first[i]).room,
        (#[trigger] first[j]).room,
    ) && first[i].room != first[j].room by {
        assert(spec_before(own_plain, first[i].room, first[j].room));
        assert(own_plain[i].room != own_plain[j].room);
    }
    assert forall|one: u64, other: u64| #[trigger]
        spec_row_before(pending, one, other) implies spec_listed_first(top, one, other) by {
        let (i, j) = choose|i: int, j: int|
            0 <= i < j < pending.len() && (#[trigger] pending[i]).room == one && (
            #[trigger] pending[j]).room == other;
        assert(spec_before(own_spaces, pending[i].room, pending[j].room));
    }
}

/// What the lists of the walk hold when it starts.
pub(crate) proof fn lemma_first_lists(root: Option<u64>, top: Seq<TreeRoom>, rooms: Seq<TreeRoom>)
    ensures
        forall|entry: TreeRoom| #[trigger]
            spec_first_waiting(root, top, rooms).contains(entry) ==> root != Some(entry.room)
                && rooms.contains(entry) && !spec_has(top, entry.room),
        forall|entry: TreeRoom| #[trigger]
            spec_account_plain(root, rooms).contains(entry) ==> root != Some(entry.room)
                && rooms.contains(entry),
        forall|one: u64, other: u64| #[trigger]
            spec_before(spec_first_waiting(root, top, rooms), one, other) ==> spec_listed_first(
                rooms,
                one,
                other,
            ),
        forall|one: u64, other: u64| #[trigger]
            spec_before(spec_account_plain(root, rooms), one, other) ==> spec_listed_first(
                rooms,
                one,
                other,
            ),
{
    let taken = spec_root_taken(root);
    let placed = taken + top.map_values(|entry: TreeRoom| entry.room);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    lemma_fresh_holds(rooms, placed);
    lemma_fresh_holds(rooms, taken);
    lemma_of_kind_holds(spec_fresh(rooms, placed), true);
    lemma_of_kind_holds(spec_fresh(rooms, taken), false);
    assert forall|entry: TreeRoom| #[trigger] waiting.contains(entry) implies root != Some(
        entry.room,
    ) && rooms.contains(entry) && !spec_has(top, entry.room) by {
        lemma_taken_at_first(root, top, entry.room);
    }
    assert forall|entry: TreeRoom| #[trigger] plain.contains(entry) implies root != Some(entry.room)
        && rooms.contains(entry) by {
        lemma_taken_at_first(root, top, entry.room);
    }
}

/// RT-1 and RT-5. An entry of the tab has a row at depth 0.
proof fn lemma_top_is_drawn(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    t: int,
) -> (a: int)
    requires
        0 <= t < top.len(),
        root != Some(top[t].room),
    ensures
        0 <= a < spec_tree_rows(root, top, rooms, spaces, closed).len(),
        spec_tree_rows(root, top, rooms, spaces, closed)[a].room == top[t].room,
        spec_tree_rows(root, top, rooms, spaces, closed)[a].depth == 0,
{
    let taken = spec_root_taken(root);
    let own = spec_fresh(top, taken);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    let one = lemma_fresh_misses_nothing(top, taken, t);
    let entry = top[one];
    lemma_of_kind_holds(own, entry.space);
    assert(spec_of_kind(own, entry.space).contains(entry));
    lemma_rows_hold(spec_of_kind(own, entry.space), 0, closed, None);
    let row = spec_row(entry, 0, closed, None);
    if entry.space {
        lemma_pending_is_drawn(
            pending,
            spec_first_waiting(root, top, rooms),
            spec_account_plain(root, rooms),
            spaces,
            closed,
            row,
        );
        let m = choose|m: int| 0 <= m < walk.len() && walk[m] == row;
        first.len() + m
    } else {
        choose|m: int| 0 <= m < first.len() && first[m] == row
    }
}

/// RT-1, RT-2, RT-4 and RT-6. What every row of the tree is.
pub(crate) proof fn lemma_tree_row(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
)
    requires
        rooms.len() <= usize::MAX,
        0 <= a < spec_tree_rows(root, top, rooms, spaces, closed).len(),
    ensures
        ({
            let row = spec_tree_rows(root, top, rooms, spaces, closed)[a];
            &&& row.parent is None <==> row.depth == 0
            &&& row.open == (row.space && !closed.contains(row.room))
            &&& root != Some(row.room)
            &&& if row.depth == 0 {
                top.contains(TreeRoom { room: row.room, space: row.space })
            } else {
                rooms.contains(TreeRoom { room: row.room, space: row.space })
            }
        }),
{
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    let row = spec_tree_rows(root, top, rooms, spaces, closed)[a];
    lemma_first_rows(root, top, closed);
    if a < first.len() {
    } else {
        lemma_ready_at_first(root, top, rooms, closed);
        lemma_walk_rows(pending, waiting, plain, spaces, closed, waiting.len() as int);
        lemma_first_lists(root, top, rooms);
        if pending.contains(row) {
            let i = choose|i: int| 0 <= i < pending.len() && pending[i] == row;
        }
    }
}

/// RT-4. Two rows of one room in the tree have two parents, and one of them
/// at most is a space.
pub(crate) proof fn lemma_tree_once(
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
        0 <= a < b < spec_tree_rows(root, top, rooms, spaces, closed).len(),
        spec_tree_rows(root, top, rooms, spaces, closed)[a].room == spec_tree_rows(
            root,
            top,
            rooms,
            spaces,
            closed,
        )[b].room,
    ensures
        ({
            let rows = spec_tree_rows(root, top, rooms, spaces, closed);
            rows[a].parent != rows[b].parent && !(rows[a].space && rows[b].space)
        }),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_first_rows(root, top, closed);
    lemma_ready_at_first(root, top, rooms, closed);
    if a >= first.len() {
        lemma_walk_once(pending, waiting, plain, spaces, closed, waiting.len() as int);
    } else if b < first.len() {
    } else {
        lemma_walk_rows(pending, waiting, plain, spaces, closed, waiting.len() as int);
        if pending.contains(rows[b]) {
            let i = choose|i: int| 0 <= i < pending.len() && pending[i] == rows[b];
        }
    }
}

/// RT-5. A child of an open space that the account's rooms hold has a row: by
/// its first entry a plain room under that very space, and a space anywhere.
proof fn lemma_child_is_drawn(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    a: int,
    r: int,
) -> (b: int)
    requires
        rooms.len() <= usize::MAX,
        0 <= a < spec_tree_rows(root, top, rooms, spaces, closed).len(),
        0 <= r < rooms.len(),
        spec_tree_rows(root, top, rooms, spaces, closed)[a].open,
        spec_child(spaces, spec_tree_rows(root, top, rooms, spaces, closed)[a].room, rooms[r].room),
        root != Some(rooms[r].room),
    ensures
        ({
            let rows = spec_tree_rows(root, top, rooms, spaces, closed);
            &&& 0 <= b < rows.len()
            &&& rows[b].room == rooms[r].room
            &&& !rooms[r].space && (forall|j: int|
                0 <= j < r ==> (#[trigger] rooms[j]).room != rooms[r].room) ==> rows[b].parent
                == Some(rows[a].room) && !rows[b].space
        }),
{
    let taken = spec_root_taken(root);
    let placed = taken + top.map_values(|entry: TreeRoom| entry.room);
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_first_rows(root, top, closed);
    lemma_ready_at_first(root, top, rooms, closed);
    let one = lemma_fresh_misses_nothing(rooms, taken, r);
    let entry = rooms[one];
    lemma_of_kind_holds(spec_fresh(rooms, taken), false);
    if !entry.space {
        lemma_walk_misses_nothing(
            pending,
            waiting,
            plain,
            spaces,
            closed,
            waiting.len() as int,
            a - first.len(),
            entry,
        );
        let b = choose|b: int|
            0 <= b < walk.len() && (#[trigger] walk[b]).room == entry.room && walk[b].parent
                == Some(walk[a - first.len()].room) && !walk[b].space;
        first.len() + b
    } else if spec_has(top, entry.room) {
        let t = choose|t: int| 0 <= t < top.len() && (#[trigger] top[t]).room == entry.room;
        lemma_top_is_drawn(root, top, rooms, spaces, closed, t)
    } else {
        let other = lemma_fresh_misses_nothing(rooms, placed, r);
        lemma_of_kind_holds(spec_fresh(rooms, placed), true);
        lemma_walk_misses_nothing(
            pending,
            waiting,
            plain,
            spaces,
            closed,
            waiting.len() as int,
            a - first.len(),
            entry,
        );
        let b = choose|b: int|
            0 <= b < walk.len() && (#[trigger] walk[b]).room == entry.room && walk[b].space;
        first.len() + b
    }
}

/// RT-12. The children lists of the entries for one space, one after the
/// other.
spec fn spec_lists_of(spaces: Seq<SpaceChildren>, space: u64) -> Seq<u64>
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_lists_of(spaces.drop_last(), space);
        if spaces.last().space == space {
            before + spaces.last().children@
        } else {
            before
        }
    }
}

proof fn lemma_lists_hold_the_children(spaces: Seq<SpaceChildren>, space: u64, room: u64)
    requires
        spec_child(spaces, space, room),
    ensures
        spec_lists_of(spaces, space).contains(room),
    decreases spaces.len(),
{
    let i = choose|i: int|
        0 <= i < spaces.len() && (#[trigger] spaces[i]).space == space
            && spaces[i].children@.contains(room);
    let before = spec_lists_of(spaces.drop_last(), space);
    if i < spaces.len() - 1 {
        assert(spaces.drop_last()[i].space == space);
        lemma_lists_hold_the_children(spaces.drop_last(), space, room);
        let k = choose|k: int| 0 <= k < before.len() && before[k] == room;
        assert(spec_lists_of(spaces, space)[k] == room);
    } else {
        let list = spaces.last().children@;
        let k = choose|k: int| 0 <= k < list.len() && list[k] == room;
        assert(spec_lists_of(spaces, space)[before.len() + k] == room);
    }
}

/// A list without repetition is no longer than one that holds all of it.
proof fn lemma_no_longer(keys: Seq<u64>, list: Seq<u64>)
    requires
        keys.no_duplicates(),
        forall|key: u64| #[trigger] keys.contains(key) ==> list.contains(key),
    ensures
        keys.len() <= list.len(),
{
    keys.unique_seq_to_set();
    list.lemma_cardinality_of_set();
    vstd::set_lib::lemma_len_subset(keys.to_set(), list.to_set());
}

/// Whether one of the rows is the open row of a space.
spec fn spec_shown_open(rows: Seq<TreeRow>, space: u64) -> bool {
    exists|a: int| 0 <= a < rows.len() && (#[trigger] rows[a]).open && rows[a].room == space
}

proof fn lemma_one_more_open(
    spaces: Seq<SpaceChildren>,
    all: Seq<TreeRow>,
    some: Seq<TreeRow>,
    space: u64,
)
    requires
        forall|key: u64| #[trigger] spec_shown_open(some, key) ==> spec_shown_open(all, key),
    ensures
        spec_open_children(spaces, some) <= spec_open_children(spaces, all),
        spec_shown_open(all, space) && !spec_shown_open(some, space) ==> spec_open_children(
            spaces,
            some,
        ) + spec_lists_of(spaces, space).len() <= spec_open_children(spaces, all),
    decreases spaces.len(),
{
    if spaces.len() > 0 {
        lemma_one_more_open(spaces.drop_last(), all, some, space);
        let last = spaces.last().space;
        assert(spec_shown_open(some, last) ==> spec_shown_open(all, last));
    }
}

/// RT-12. The walk draws the pending rows, and no more others than the
/// children lists of its open rows hold.
proof fn lemma_walk_len(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
    ensures
        spec_walk(pending, waiting, plain, spaces, closed).len() <= pending.len()
            + spec_open_children(spaces, spec_walk(pending, waiting, plain, spaces, closed)),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_len(next, still, plain, spaces, closed, room_for);
        assert forall|key: u64| #[trigger] spec_shown_open(later, key) implies spec_shown_open(
            walk,
            key,
        ) by {
            let a = choose|a: int|
                0 <= a < later.len() && (#[trigger] later[a]).open && later[a].room == key;
            assert(walk[now.len() + a] == later[a]);
        }
        lemma_one_more_open(spaces, walk, later, row.room);
        if row.open {
            assert(walk[0] == row);
            assert(spec_shown_open(walk, row.room));
            if spec_shown_open(later, row.room) {
                let a = choose|a: int|
                    0 <= a < later.len() && (#[trigger] later[a]).open && later[a].room == row.room;
                lemma_walk_rows(next, still, plain, spaces, closed, room_for);
                lemma_contains_has(still);
                assert(spec_fits(later[a], next, still, plain, closed));
            }
            lemma_step_len(pending, waiting, plain, spaces, closed, room_for);
        }
    }
}

/// RT-12. What one step draws and places under an open space is in its
/// children lists, once each.
proof fn lemma_step_len(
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
        spec_drawn_now(pending, plain, spaces, closed).len() + spec_placed(
            pending,
            waiting,
            spaces,
            closed,
        ).len() <= 1 + spec_lists_of(spaces, pending.first().room).len(),
{
    let row = pending[0];
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    let list = spec_lists_of(spaces, row.room);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    let keys = Seq::new(
        (now.len() - 1 + placed.len()) as nat,
        |i: int|
            if i < now.len() - 1 {
                now[i + 1].room
            } else {
                placed[i - (now.len() - 1)].room
            },
    );
    assert forall|i: int, j: int| 0 <= i < j < keys.len() implies keys[i] != keys[j] by {
        if j < now.len() - 1 {
        } else if i < now.len() - 1 {
            let under = placed[j - (now.len() - 1)];
            let k = choose|k: int| 0 <= k < waiting.len() && waiting[k] == spec_a_space(under.room);
        } else {
            let one = i - (now.len() - 1);
            let other = j - (now.len() - 1);
        }
    }
    assert forall|key: u64| #[trigger] keys.contains(key) implies list.contains(key) by {
        let i = choose|i: int| 0 <= i < keys.len() && keys[i] == key;
        if i < now.len() - 1 {
        } else {
        }
        lemma_lists_hold_the_children(spaces, row.room, key);
    }
    lemma_no_longer(keys, list);
}

/// RT-12. The bound of the tree.
proof fn lemma_tree_len(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        rooms.len() <= usize::MAX,
    ensures
        spec_tree_rows(root, top, rooms, spaces, closed).len() <= top.len() + spec_open_children(
            spaces,
            spec_tree_rows(root, top, rooms, spaces, closed),
        ),
{
    let taken = spec_root_taken(root);
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_kinds_len(top, taken, taken);
    lemma_ready_at_first(root, top, rooms, closed);
    lemma_walk_len(pending, waiting, plain, spaces, closed, waiting.len() as int);
    assert forall|key: u64| #[trigger] spec_shown_open(walk, key) implies spec_shown_open(
        rows,
        key,
    ) by {
        let a = choose|a: int|
            0 <= a < walk.len() && (#[trigger] walk[a]).open && walk[a].room == key;
        assert(rows[first.len() + a] == walk[a]);
    }
    lemma_one_more_open(spaces, rows, walk, 0);
}

/// RT-8. Whether a chain of children lists leads from a space to a room,
/// which may be the space itself.
spec fn spec_leads(spaces: Seq<SpaceChildren>, space: u64, room: u64) -> bool {
    exists|chain: Seq<u64>| #[trigger]
        spec_chain(spaces, chain) && chain.first() == space && chain.last() == room
}

proof fn lemma_leads_to_a_child(spaces: Seq<SpaceChildren>, space: u64, room: u64)
    requires
        spec_child(spaces, space, room),
    ensures
        spec_leads(spaces, space, room),
{
    let chain = seq![space, room];
    assert(spec_chain(spaces, chain));
}

proof fn lemma_leads_through_a_child(
    spaces: Seq<SpaceChildren>,
    space: u64,
    between: u64,
    room: u64,
)
    requires
        spec_child(spaces, space, between),
        spec_leads(spaces, between, room),
    ensures
        spec_leads(spaces, space, room),
{
    let rest = choose|chain: Seq<u64>| #[trigger]
        spec_chain(spaces, chain) && chain.first() == between && chain.last() == room;
    let chain = seq![space] + rest;
    assert(spec_chain(spaces, chain));
}

/// The first step of a chain: the room itself, or a child that leads to it.
proof fn lemma_leads_by_a_first_step(spaces: Seq<SpaceChildren>, space: u64, room: u64) -> (next:
    u64)
    requires
        spec_leads(spaces, space, room),
    ensures
        spec_child(spaces, space, next),
        next == room || spec_leads(spaces, next, room),
{
    let chain = choose|chain: Seq<u64>| #[trigger]
        spec_chain(spaces, chain) && chain.first() == space && chain.last() == room;
    if chain.len() > 2 {
        let rest = chain.drop_first();
        assert(spec_chain(spaces, rest));
    }
    chain[1]
}

/// Whether a list of keys holds a room and every space whose children list
/// holds one of its keys.
spec fn spec_closed_above(spaces: Seq<SpaceChildren>, room: u64, found: Seq<u64>) -> bool {
    &&& found.contains(room)
    &&& forall|i: int, k: int|
        0 <= i < spaces.len() && 0 <= k < found.len() && (#[trigger] spaces[i]).children@.contains(
            #[trigger] found[k],
        ) ==> found.contains(spaces[i].space)
}

proof fn lemma_chain_stays_inside(
    spaces: Seq<SpaceChildren>,
    room: u64,
    found: Seq<u64>,
    chain: Seq<u64>,
    at: int,
)
    requires
        spec_closed_above(spaces, room, found),
        spec_chain(spaces, chain),
        chain.last() == room,
        0 <= at < chain.len(),
    ensures
        found.contains(chain[at]),
    decreases chain.len() - at,
{
    if at < chain.len() - 1 {
        lemma_chain_stays_inside(spaces, room, found, chain, at + 1);
        let i = choose|i: int|
            0 <= i < spaces.len() && (#[trigger] spaces[i]).space == chain[at]
                && spaces[i].children@.contains(chain[at + 1]);
        let k = choose|k: int| 0 <= k < found.len() && found[k] == chain[at + 1];
    }
}

/// RT-8. The keys found are the room and the spaces that hold it.
proof fn lemma_found_are_the_holders(spaces: Seq<SpaceChildren>, room: u64, found: Seq<u64>)
    requires
        spec_closed_above(spaces, room, found),
        forall|k: int|
            0 <= k < found.len() ==> (#[trigger] found[k]) == room || spec_leads(
                spaces,
                found[k],
                room,
            ),
    ensures
        forall|space: u64| #[trigger]
            spec_holds(spaces, space, room) <==> space != room && found.contains(space),
{
    assert forall|space: u64| #[trigger]
        spec_holds(spaces, space, room) <==> space != room && found.contains(space) by {
        if spec_holds(spaces, space, room) {
            let chain = choose|chain: Seq<u64>| #[trigger]
                spec_chain(spaces, chain) && chain.first() == space && chain.last() == room;
            lemma_chain_stays_inside(spaces, room, found, chain, 0);
        }
    }
}

/// RT-9. A fold is left exactly when its space does not hold the room.
proof fn lemma_opened_for_holds(closed: Seq<u64>, room: u64, spaces: Seq<SpaceChildren>)
    ensures
        forall|space: u64| #[trigger]
            spec_opened_for(closed, room, spaces).contains(space) <==> closed.contains(space)
                && !spec_holds(spaces, space, room),
        spec_opened_for(closed, room, spaces).len() <= closed.len(),
    decreases closed.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if closed.len() > 0 {
        lemma_opened_for_holds(closed.drop_last(), room, spaces);
        assert(closed =~= closed.drop_last().push(closed.last()));
    }
}

/// RT-8. The first tab that holds the room, and a pinned one when none does.
proof fn lemma_first_tab(
    tabs: Seq<u64>,
    room: u64,
    spaces: Seq<SpaceChildren>,
    direct: bool,
    at: int,
)
    requires
        0 <= at <= tabs.len(),
        forall|j: int| 0 <= j < at ==> !spec_holds(spaces, #[trigger] tabs[j], room),
    ensures
        spec_first_tab(tabs, room, spaces, direct) == spec_first_tab(
            tabs.skip(at),
            room,
            spaces,
            direct,
        ),
    decreases at,
{
    if at > 0 {
        lemma_first_tab(tabs.drop_first(), room, spaces, direct, at - 1);
        assert(tabs.drop_first().skip(at - 1) =~= tabs.skip(at));
    } else {
        assert(tabs.skip(0) =~= tabs);
    }
}

/// How many of the marks are not set.
spec fn spec_unmarked(marks: Seq<bool>) -> nat
    decreases marks.len(),
{
    if marks.len() == 0 {
        0
    } else {
        spec_unmarked(marks.drop_last()) + if marks.last() {
            0nat
        } else {
            1nat
        }
    }
}

proof fn lemma_one_more_mark(marks: Seq<bool>, at: int)
    requires
        0 <= at < marks.len(),
        !marks[at],
    ensures
        spec_unmarked(marks.update(at, true)) + 1 == spec_unmarked(marks),
    decreases marks.len(),
{
    if at < marks.len() - 1 {
        lemma_one_more_mark(marks.drop_last(), at);
        assert(marks.update(at, true).drop_last() =~= marks.drop_last().update(at, true));
    } else {
        assert(marks.update(at, true).drop_last() =~= marks.drop_last());
    }
}

proof fn lemma_no_marks(marks: Seq<bool>)
    requires
        forall|i: int| 0 <= i < marks.len() ==> !#[trigger] marks[i],
    ensures
        spec_unmarked(marks) == marks.len(),
    decreases marks.len(),
{
    if marks.len() > 0 {
        lemma_no_marks(marks.drop_last());
    }
}

/// Whether a list of keys holds one.
fn has_key(list: &[u64], key: u64) -> (held: bool)
    ensures
        held == list@.contains(key),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|j: int| 0 <= j < at ==> #[trigger] list@[j] != key,
        decreases list@.len() - at,
    {
        if list[at] == key {
            return true;
        }
        at += 1;
    }
    false
}

/// RT-8. The room and every space that holds it, found from the room upwards:
/// each key found adds the spaces whose children lists hold it, and each list
/// counts once, so a loop of spaces ends it.
fn holders(room: u64, spaces: &[SpaceChildren]) -> (found: Vec<u64>)
    ensures
        forall|space: u64| #[trigger]
            spec_holds(spaces@, space, room) <==> space != room && found@.contains(space),
{
    let mut found: Vec<u64> = Vec::new();
    found.push(room);
    let mut marked = vec![false; spaces.len()];
    proof {
        lemma_no_marks(marked@);
    }
    let mut next: usize = 0;
    while next < found.len()
        invariant
            next <= found@.len(),
            marked@.len() == spaces@.len(),
            found@.len() + spec_unmarked(marked@) == 1 + spaces@.len(),
            0 < found@.len(),
            found@[0] == room,
            forall|k: int|
                0 <= k < found@.len() ==> (#[trigger] found@[k]) == room || spec_leads(
                    spaces@,
                    found@[k],
                    room,
                ),
            forall|i: int|
                0 <= i < spaces@.len() && #[trigger] marked@[i] ==> found@.contains(
                    spaces@[i].space,
                ),
            forall|i: int, k: int|
                0 <= i < spaces@.len() && 0 <= k < next && (
                #[trigger] spaces@[i]).children@.contains(#[trigger] found@[k]) ==> marked@[i],
        decreases 1 + spaces@.len() - next,
    {
        let key = found[next];
        let mut at: usize = 0;
        while at < spaces.len()
            invariant
                at <= spaces@.len(),
                next < found@.len(),
                key == found@[next as int],
                marked@.len() == spaces@.len(),
                found@.len() + spec_unmarked(marked@) == 1 + spaces@.len(),
                0 < found@.len(),
                found@[0] == room,
                forall|k: int|
                    0 <= k < found@.len() ==> (#[trigger] found@[k]) == room || spec_leads(
                        spaces@,
                        found@[k],
                        room,
                    ),
                forall|i: int|
                    0 <= i < spaces@.len() && #[trigger] marked@[i] ==> found@.contains(
                        spaces@[i].space,
                    ),
                forall|i: int, k: int|
                    0 <= i < spaces@.len() && 0 <= k < next && (
                    #[trigger] spaces@[i]).children@.contains(#[trigger] found@[k]) ==> marked@[i],
                forall|i: int|
                    0 <= i < at && (#[trigger] spaces@[i]).children@.contains(key) ==> marked@[i],
            decreases spaces@.len() - at,
        {
            let entry = &spaces[at];
            if !marked[at] && has_key(entry.children.as_slice(), key) {
                let ghost before = found@;
                proof {
                    lemma_one_more_mark(marked@, at as int);
                    if key == room {
                        lemma_leads_to_a_child(spaces@, entry.space, room);
                    } else {
                        lemma_leads_through_a_child(spaces@, entry.space, key, room);
                    }
                }
                marked.set(at, true);
                found.push(entry.space);
                proof {
                    assert(found@[found@.len() - 1] == entry.space);
                    assert forall|key: u64| #[trigger] before.contains(key) implies found@.contains(
                        key,
                    ) by {
                        let k = choose|k: int| 0 <= k < before.len() && before[k] == key;
                        assert(found@[k] == key);
                    }
                }
            }
            at += 1;
        }
        next += 1;
    }
    proof {
        assert(found@[0] == room);
        assert forall|i: int, k: int|
            0 <= i < spaces@.len() && 0 <= k < found@.len() && (
            #[trigger] spaces@[i]).children@.contains(#[trigger] found@[k]) implies found@.contains(
            spaces@[i].space,
        ) by {
            assert(marked@[i]);
        }
        lemma_found_are_the_holders(spaces@, room, found@);
    }
    found
}

/// RT-11. The mark by the panels, whatever their order.
proof fn lemma_presence(panels: Seq<(u64, bool)>, key: u64)
    ensures
        spec_presence(panels, key) is Visible <==> exists|i: int|
            0 <= i < panels.len() && (#[trigger] panels[i]).0 == key && panels[i].1,
        spec_presence(panels, key) is None <==> forall|i: int|
            0 <= i < panels.len() ==> (#[trigger] panels[i]).0 != key,
    decreases panels.len(),
{
    if panels.len() > 0 {
        let rest = panels.drop_first();
        lemma_presence(rest, key);
        assert forall|i: int| 1 <= i < panels.len() implies #[trigger] panels[i] == rest[i
            - 1] by {}
    }
}

/// RT-2. Where a row of the tree below depth 0 stands.
pub(crate) proof fn lemma_tree_under(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    b: int,
) -> (a: int)
    requires
        rooms.len() <= usize::MAX,
        0 <= b < spec_tree_rows(root, top, rooms, spaces, closed).len(),
        spec_tree_rows(root, top, rooms, spaces, closed)[b].depth > 0,
    ensures
        spec_placed_under(spec_tree_rows(root, top, rooms, spaces, closed), spaces, a, b),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    let first = spec_first_rows(root, top, closed);
    let pending = spec_first_spaces(root, top, closed);
    let waiting = spec_first_waiting(root, top, rooms);
    let plain = spec_account_plain(root, rooms);
    let walk = spec_whole_walk(root, top, rooms, spaces, closed);
    lemma_first_rows(root, top, closed);
    lemma_ready_at_first(root, top, rooms, closed);
    if pending.contains(rows[b]) {
        let i = choose|i: int| 0 <= i < pending.len() && pending[i] == rows[b];
    }
    let under = b - first.len();
    let over = lemma_walk_under(
        pending,
        waiting,
        plain,
        spaces,
        closed,
        waiting.len() as int,
        under,
    );
    let a = over + first.len();
    a
}

/// RT-8. The first tab, when it is a space's, holds the room.
proof fn lemma_first_tab_holds(tabs: Seq<u64>, room: u64, spaces: Seq<SpaceChildren>, direct: bool)
    ensures
        spec_first_tab(tabs, room, spaces, direct) matches Tab::Space(space) ==> spec_holds(
            spaces,
            space,
            room,
        ),
    decreases tabs.len(),
{
    if tabs.len() > 0 {
        lemma_first_tab_holds(tabs.drop_first(), room, spaces, direct);
    }
}

/// RT-10. Down a chain from the browsed space to the room, each other key has
/// a row, or the room has one already.
proof fn lemma_shown_along_a_chain(
    room: u64,
    root: u64,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    chain: Seq<u64>,
    at: int,
) -> (a: int)
    requires
        rooms.len() <= usize::MAX,
        root != room,
        spec_chain(spaces, chain),
        chain.first() == root,
        chain.last() == room,
        0 <= at < chain.len(),
        chain[at] != root,
        forall|space: u64| #[trigger] closed.contains(space) ==> !spec_holds(spaces, space, room),
        exists|r: int| 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == room,
        forall|r: int|
            0 <= r < rooms.len() && (#[trigger] rooms[r]).room != root && spec_child(
                spaces,
                root,
                rooms[r].room,
            ) ==> exists|t: int| 0 <= t < top.len() && (#[trigger] top[t]).room == rooms[r].room,
        forall|i: int|
            0 <= i < spaces.len() ==> exists|r: int|
                0 <= r < rooms.len() && (#[trigger] rooms[r]).room == (#[trigger] spaces[i]).space,
        forall|i: int, r: int|
            0 <= i < spaces.len() && 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == (
            #[trigger] spaces[i]).space ==> rooms[r].space,
        forall|i: int, t: int|
            0 <= i < spaces.len() && 0 <= t < top.len() && (#[trigger] top[t]).room == (
            #[trigger] spaces[i]).space ==> top[t].space,
    ensures
        0 <= a < spec_tree_rows(Some(root), top, rooms, spaces, closed).len(),
        spec_tree_rows(Some(root), top, rooms, spaces, closed)[a].room == chain[at]
            || spec_tree_rows(Some(root), top, rooms, spaces, closed)[a].room == room,
    decreases at,
{
    let rows = spec_tree_rows(Some(root), top, rooms, spaces, closed);
    // The key is one of the account's rooms: the room, or a space with a list.
    let r = if at == chain.len() - 1 {
        choose|r: int| 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == room
    } else {
        let i = choose|i: int|
            0 <= i < spaces.len() && (#[trigger] spaces[i]).space == chain[at]
                && spaces[i].children@.contains(chain[at + 1]);
        choose|r: int| 0 <= r < rooms.len() && (#[trigger] rooms[r]).room == spaces[i].space
    };
    let over = chain[at - 1];
    if over == root {
        let t = choose|t: int| 0 <= t < top.len() && (#[trigger] top[t]).room == rooms[r].room;
        lemma_top_is_drawn(Some(root), top, rooms, spaces, closed, t)
    } else {
        let a = lemma_shown_along_a_chain(room, root, top, rooms, spaces, closed, chain, at - 1);
        if rows[a].room == room {
            return a;
        }
        lemma_tree_row(Some(root), top, rooms, spaces, closed, a);
        let i = choose|i: int|
            0 <= i < spaces.len() && (#[trigger] spaces[i]).space == over
                && spaces[i].children@.contains(chain[at]);
        assert(rows[a].open) by {
            let rest = chain.subrange(at - 1, chain.len() as int);
            assert(spec_chain(spaces, rest));
        }
        lemma_child_is_drawn(Some(root), top, rooms, spaces, closed, a, r)
    }
}

/// Decides a row (RT-6).
pub(crate) fn row_of(entry: TreeRoom, depth: usize, closed: &[u64], parent: Option<u64>) -> (row:
    TreeRow)
    ensures
        row == spec_row(entry, depth, closed@, parent),
{
    TreeRow {
        room: entry.room,
        space: entry.space,
        depth,
        open: entry.space && !has_key(closed, entry.room),
        parent,
    }
}

/// The fresh entries of a list (RT-4), the plain rooms and the spaces apart.
/// `seen` holds the keys that are taken, and the list's too afterwards.
pub(crate) fn fresh(
    entries: &[TreeRoom],
    seen: &mut BTreeSet<u64>,
    Ghost(taken): Ghost<Seq<u64>>,
) -> (kinds: (Vec<TreeRoom>, Vec<TreeRoom>))
    requires
        vstd::std_specs::btree::btree_set_wf(old(seen)),
        forall|key: u64| old(seen)@.contains(key) <==> #[trigger] taken.contains(key),
    ensures
        vstd::std_specs::btree::btree_set_wf(final(seen)),
        kinds.0@ == spec_of_kind(spec_fresh(entries@, taken), false),
        kinds.1@ == spec_of_kind(spec_fresh(entries@, taken), true),
        forall|key: u64| #[trigger]
            final(seen)@.contains(key) <==> taken.contains(key) || spec_has(entries@, key),
{
    let mut plain: Vec<TreeRoom> = Vec::new();
    let mut spaces: Vec<TreeRoom> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            vstd::std_specs::btree::btree_set_wf(seen),
            plain@ == spec_of_kind(spec_fresh(entries@.take(at as int), taken), false),
            spaces@ == spec_of_kind(spec_fresh(entries@.take(at as int), taken), true),
            forall|key: u64| #[trigger]
                seen@.contains(key) <==> taken.contains(key) || spec_has(
                    entries@.take(at as int),
                    key,
                ),
        decreases entries@.len() - at,
    {
        let entry = entries[at];
        let ghost start = entries@.take(at as int);
        let ghost end = entries@.take(at + 1);
        let ghost known = spec_fresh(start, taken);
        proof {
            assert(end.drop_last() =~= start);
            assert(known.push(entry).drop_last() =~= known);
        }
        if seen.insert(entry.room) {
            if entry.space {
                spaces.push(entry);
            } else {
                plain.push(entry);
            }
        }
        at += 1;
    }
    assert(entries@.take(entries@.len() as int) =~= entries@);
    (plain, spaces)
}

proof fn lemma_has_one_more(entries: Seq<TreeRoom>, entry: TreeRoom)
    ensures
        forall|key: u64| #[trigger]
            spec_has(entries.push(entry), key) <==> spec_has(entries, key) || key == entry.room,
{
    let more = entries.push(entry);
    assert forall|key: u64| #[trigger]
        spec_has(more, key) <==> spec_has(entries, key) || key == entry.room by {
        if spec_has(entries, key) {
            let i = choose|i: int| 0 <= i < entries.len() && (#[trigger] entries[i]).room == key;
            assert(more[i].room == key);
        }
        if spec_has(more, key) {
            let i = choose|i: int| 0 <= i < more.len() && (#[trigger] more[i]).room == key;
        }
        assert(more[entries.len() as int] == entry);
    }
}

/// Whether a map gives the place of each key of a list, and no other key.
spec fn spec_indexes(places: Map<u64, usize>, entries: Seq<TreeRoom>) -> bool {
    &&& forall|i: int| 0 <= i < entries.len() ==> places.contains_key((#[trigger] entries[i]).room)
    &&& forall|key: u64| #[trigger]
        places.contains_key(key) ==> places[key] < entries.len() && entries[places[key] as int].room
            == key
}

/// Where each key of a list stands, so that a children list is looked up
/// without reading the whole list for each child.
fn places_of(entries: &[TreeRoom]) -> (places: BTreeMap<u64, usize>)
    ensures
        vstd::std_specs::btree::btree_map_wf(&places),
        spec_indexes(places@, entries@),
{
    let mut places: BTreeMap<u64, usize> = BTreeMap::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            vstd::std_specs::btree::btree_map_wf(&places),
            forall|i: int| 0 <= i < at ==> places@.contains_key((#[trigger] entries@[i]).room),
            forall|key: u64| #[trigger]
                places@.contains_key(key) ==> places@[key] < entries@.len()
                    && entries@[places@[key] as int].room == key,
        decreases entries@.len() - at,
    {
        places.insert(entries[at].room, at);
        at += 1;
    }
    places
}

/// RT-2. Which entries of a list, the plain rooms or the waiting spaces, a
/// space's children lists hold.
fn held_by(
    entries: &[TreeRoom],
    places: &BTreeMap<u64, usize>,
    spaces: &[SpaceChildren],
    space: u64,
) -> (marks: Vec<bool>)
    requires
        vstd::std_specs::btree::btree_map_wf(places),
        spec_indexes(places@, entries@),
        spec_once(entries@),
    ensures
        marks@.len() == entries@.len(),
        forall|i: int|
            0 <= i < entries@.len() ==> #[trigger] marks@[i] == spec_child(
                spaces@,
                space,
                entries@[i].room,
            ),
{
    let mut marks = vec![false; entries.len()];
    let mut at: usize = 0;
    while at < spaces.len()
        invariant
            at <= spaces@.len(),
            vstd::std_specs::btree::btree_map_wf(places),
            spec_indexes(places@, entries@),
            spec_once(entries@),
            marks@.len() == entries@.len(),
            forall|i: int|
                0 <= i < entries@.len() ==> #[trigger] marks@[i] == spec_child_up_to(
                    spaces@,
                    space,
                    entries@[i].room,
                    at as int,
                    0,
                ),
        decreases spaces@.len() - at,
    {
        let entry = &spaces[at];
        if entry.space == space {
            let mut k: usize = 0;
            while k < entry.children.len()
                invariant
                    k <= entry.children@.len(),
                    vstd::std_specs::btree::btree_map_wf(places),
                    spec_indexes(places@, entries@),
                    spec_once(entries@),
                    marks@.len() == entries@.len(),
                    at < spaces@.len(),
                    spaces@[at as int] == *entry,
                    entry.space == space,
                    forall|i: int|
                        0 <= i < entries@.len() ==> #[trigger] marks@[i] == spec_child_up_to(
                            spaces@,
                            space,
                            entries@[i].room,
                            at as int,
                            k as int,
                        ),
                decreases entry.children@.len() - k,
            {
                let child = entry.children[k];
                if let Some(place) = places.get(&child) {
                    marks.set(*place, true);
                }
                k += 1;
            }
        }
        at += 1;
    }
    marks
}

/// Whether the children lists of a space hold a room, among the entries
/// before `at` and the first `first` children of that one.
spec fn spec_child_up_to(
    spaces: Seq<SpaceChildren>,
    space: u64,
    room: u64,
    at: int,
    first: int,
) -> bool {
    ||| exists|i: int|
        0 <= i < at && (#[trigger] spaces[i]).space == space && spaces[i].children@.contains(room)
    ||| spaces[at].space == space && exists|k: int|
        0 <= k < first && #[trigger] spaces[at].children@[k] == room
}

/// RT-3. Draws the plain rooms that are marked, in their order.
fn push_rooms(
    rows: &mut Vec<TreeRow>,
    plain: &[TreeRoom],
    marks: &[bool],
    depth: usize,
    closed: &[u64],
    space: u64,
    Ghost(spaces): Ghost<Seq<SpaceChildren>>,
)
    requires
        marks@.len() == plain@.len(),
        forall|i: int|
            0 <= i < plain@.len() ==> #[trigger] marks@[i] == spec_child(
                spaces,
                space,
                plain@[i].room,
            ),
    ensures
        final(rows)@ == old(rows)@ + spec_rows(
            spec_split(plain@, spaces, space, true),
            depth,
            closed@,
            Some(space),
        ),
{
    let ghost drawn = rows@;
    let mut at: usize = 0;
    while at < plain.len()
        invariant
            at <= plain@.len(),
            marks@.len() == plain@.len(),
            forall|i: int|
                0 <= i < plain@.len() ==> #[trigger] marks@[i] == spec_child(
                    spaces,
                    space,
                    plain@[i].room,
                ),
            rows@ == drawn + spec_rows(
                spec_split(plain@.take(at as int), spaces, space, true),
                depth,
                closed@,
                Some(space),
            ),
        decreases plain@.len() - at,
    {
        let ghost before = spec_split(plain@.take(at as int), spaces, space, true);
        assert(plain@.take(at + 1).drop_last() =~= plain@.take(at as int));
        if marks[at] {
            rows.push(row_of(plain[at], depth, closed, Some(space)));
        }
        at += 1;
    }
    assert(plain@.take(plain@.len() as int) =~= plain@);
}

/// RT-3. Puts spaces on the stack of those still to be drawn, the first of
/// them on top.
pub(crate) fn push_spaces(
    stack: &mut Vec<TreeRow>,
    entries: &[TreeRoom],
    depth: usize,
    closed: &[u64],
    parent: Option<u64>,
)
    ensures
        final(stack)@ == old(stack)@ + spec_rows(entries@, depth, closed@, parent).reverse(),
{
    let ghost below = stack@;
    let mut left = entries.len();
    while left > 0
        invariant
            left <= entries@.len(),
            stack@ =~= below + spec_rows(
                entries@.skip(left as int),
                depth,
                closed@,
                parent,
            ).reverse(),
        decreases left,
    {
        left -= 1;
        stack.push(row_of(entries[left], depth, closed, parent));
    }
}

/// The rows of a list's entries.
pub(crate) fn rows_of(
    entries: &[TreeRoom],
    depth: usize,
    closed: &[u64],
    parent: Option<u64>,
) -> (rows: Vec<TreeRow>)
    ensures
        rows@ == spec_rows(entries@, depth, closed@, parent),
{
    let mut rows: Vec<TreeRow> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            rows@ == spec_rows(entries@.take(at as int), depth, closed@, parent),
        decreases entries@.len() - at,
    {
        rows.push(row_of(entries[at], depth, closed, parent));
        assert(rows@ =~= spec_rows(entries@.take(at + 1), depth, closed@, parent));
        at += 1;
    }
    assert(entries@.take(entries@.len() as int) =~= entries@);
    rows
}

/// RT-2. The waiting spaces that `marks` says a space's children lists hold,
/// and the others.
fn split(
    waiting: &[TreeRoom],
    marks: &[bool],
    Ghost(spaces): Ghost<Seq<SpaceChildren>>,
    Ghost(space): Ghost<u64>,
) -> (sides: (Vec<TreeRoom>, Vec<TreeRoom>))
    requires
        marks@.len() == waiting@.len(),
        forall|i: int|
            0 <= i < waiting@.len() ==> #[trigger] marks@[i] == spec_child(
                spaces,
                space,
                waiting@[i].room,
            ),
    ensures
        sides.0@ == spec_split(waiting@, spaces, space, true),
        sides.1@ == spec_split(waiting@, spaces, space, false),
{
    let mut held: Vec<TreeRoom> = Vec::new();
    let mut still: Vec<TreeRoom> = Vec::new();
    let mut at: usize = 0;
    while at < waiting.len()
        invariant
            at <= waiting@.len(),
            marks@.len() == waiting@.len(),
            forall|i: int|
                0 <= i < waiting@.len() ==> #[trigger] marks@[i] == spec_child(
                    spaces,
                    space,
                    waiting@[i].room,
                ),
            held@ == spec_split(waiting@.take(at as int), spaces, space, true),
            still@ == spec_split(waiting@.take(at as int), spaces, space, false),
        decreases waiting@.len() - at,
    {
        let entry = waiting[at];
        assert(waiting@.take(at + 1).drop_last() =~= waiting@.take(at as int));
        if marks[at] {
            held.push(entry);
        } else {
            still.push(entry);
        }
        at += 1;
    }
    assert(waiting@.take(waiting@.len() as int) =~= waiting@);
    (held, still)
}

/// Adds the rows of the plain rooms a space holds.
fn push_held_rooms(
    rows: &mut Vec<TreeRow>,
    plain: &[TreeRoom],
    places: &BTreeMap<u64, usize>,
    spaces: &[SpaceChildren],
    space: u64,
    depth: usize,
    closed: &[u64],
)
    requires
        vstd::std_specs::btree::btree_map_wf(places),
        spec_indexes(places@, plain@),
        spec_once(plain@),
    ensures
        final(rows)@ == old(rows)@ + spec_rows(
            spec_split(plain@, spaces@, space, true),
            depth,
            closed@,
            Some(space),
        ),
{
    let marks = held_by(plain, places, spaces, space);
    push_rooms(rows, plain, marks.as_slice(), depth, closed, space, Ghost(spaces@));
}

/// Puts the waiting spaces a space holds on `stack`, the first of them last,
/// and answers those that still wait.
fn place_held_spaces(
    stack: &mut Vec<TreeRow>,
    waiting: &[TreeRoom],
    spaces: &[SpaceChildren],
    space: u64,
    depth: usize,
    closed: &[u64],
) -> (still: Vec<TreeRoom>)
    requires
        spec_once(waiting@),
    ensures
        final(stack)@ == old(stack)@ + spec_rows(
            spec_split(waiting@, spaces@, space, true),
            depth,
            closed@,
            Some(space),
        ).reverse(),
        still@ == spec_split(waiting@, spaces@, space, false),
{
    let places = places_of(waiting);
    let marks = held_by(waiting, &places, spaces, space);
    let (held, still) = split(waiting, marks.as_slice(), Ghost(spaces@), Ghost(space));
    push_spaces(stack, held.as_slice(), depth, closed, Some(space));
    still
}

/// Adds the rows of the spaces in `stack`, the next one last, with everything
/// under them.
fn push_walk(
    rows: &mut Vec<TreeRow>,
    stack: Vec<TreeRow>,
    waiting: Vec<TreeRoom>,
    plain: &[TreeRoom],
    spaces: &[SpaceChildren],
    closed: &[u64],
)
    requires
        spec_ready(stack@.reverse(), waiting@, plain@, closed@, waiting@.len() as int),
        spec_once(plain@),
    ensures
        final(rows)@ == old(rows)@ + spec_walk(
            stack@.reverse(),
            waiting@,
            plain@,
            spaces@,
            closed@,
        ),
{
    let ghost all = rows@ + spec_walk(stack@.reverse(), waiting@, plain@, spaces@, closed@);
    let ghost room_for = waiting@.len() as int;
    let ghost mut pending = stack@.reverse();
    let places = places_of(plain);
    let mut stack = stack;
    let mut waiting = waiting;
    while let Some(row) = stack.pop()
        invariant
            pending == stack@.reverse(),
            spec_ready(pending, waiting@, plain@, closed@, room_for),
            spec_once(plain@),
            vstd::std_specs::btree::btree_map_wf(&places),
            spec_indexes(places@, plain@),
            rows@ + spec_walk(pending, waiting@, plain@, spaces@, closed@) == all,
        ensures
            rows@ == all,
        decreases stack@.len() + waiting@.len(),
    {
        let ghost drawn = rows@;
        let ghost before = waiting@;
        proof {
            assert(pending.first() == row);
            assert(pending.drop_first() =~= stack@.reverse());
            lemma_walk_step(pending, before, plain@, spaces@, closed@);
            lemma_next_step(pending, before, plain@, spaces@, closed@, room_for);
        }
        rows.push(row);
        if row.open {
            let depth = row.depth.saturating_add(1);
            proof {
                lemma_step_at_a_depth(pending, before, plain@, spaces@, closed@, room_for, depth);
            }
            push_held_rooms(rows, plain, &places, spaces, row.room, depth, closed);
            waiting =
            place_held_spaces(&mut stack, waiting.as_slice(), spaces, row.room, depth, closed);
        }
        proof {
            assert(stack@.reverse() =~= spec_placed(pending, before, spaces@, closed@)
                + pending.drop_first());
            assert(waiting@ == spec_still_waiting(pending, before, spaces@));
            assert(rows@ =~= drawn + spec_drawn_now(pending, plain@, spaces@, closed@));
            pending = stack@.reverse();
        }
    }
}

/// The step of an open row, at a depth that stays at the largest number
/// instead of passing it: the one under the row fits wherever a row is drawn
/// or placed there.
proof fn lemma_step_at_a_depth(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    depth: usize,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending.first().open,
        depth == if pending.first().depth < usize::MAX {
            pending.first().depth + 1
        } else {
            usize::MAX as int
        },
    ensures
        ({
            let row = pending.first();
            let space = Some(row.room);
            &&& spec_once(waiting)
            &&& spec_drawn_now(pending, plain, spaces, closed) == seq![row] + spec_rows(
                spec_split(plain, spaces, row.room, true),
                depth,
                closed,
                space,
            )
            &&& spec_placed(pending, waiting, spaces, closed) == spec_rows(
                spec_split(waiting, spaces, row.room, true),
                depth,
                closed,
                space,
            )
        }),
{
    let row = pending.first();
    let under = spec_split(plain, spaces, row.room, true);
    let held = spec_split(waiting, spaces, row.room, true);
    if row.depth == usize::MAX {
        assert(under.len() == 0 && held.len() == 0);
        assert(spec_rows(under, depth, closed, Some(row.room)) =~= spec_rows(
            under,
            (row.depth + 1) as usize,
            closed,
            Some(row.room),
        ));
        assert(spec_rows(held, depth, closed, Some(row.room)) =~= spec_rows(
            held,
            (row.depth + 1) as usize,
            closed,
            Some(row.room),
        ));
    }
}

/// The literal clauses of `tree_rows`' contract, for the specified rows.
pub(crate) proof fn lemma_tree_contract(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    requires
        rooms.len() <= usize::MAX,
    ensures
        ({
            let rows = spec_tree_rows(root, top, rooms, spaces, closed);
            &&& forall|t: int|
                0 <= t < top.len() && root != Some((#[trigger] top[t]).room) ==> exists|a: int|
                    0 <= a < rows.len() && (#[trigger] rows[a]).room == top[t].room && rows[a].depth
                        == 0
            &&& forall|a: int|
                0 <= a < rows.len() ==> {
                    let row = #[trigger] rows[a];
                    &&& row.parent is None <==> row.depth == 0
                    &&& row.open == (row.space && !closed.contains(row.room))
                    &&& root != Some(row.room)
                    &&& if row.depth == 0 {
                        top.contains(TreeRoom { room: row.room, space: row.space })
                    } else {
                        rooms.contains(TreeRoom { room: row.room, space: row.space })
                    }
                }
            &&& forall|a: int, b: int|
                0 <= a < b < rows.len() && (#[trigger] rows[a]).room == (#[trigger] rows[b]).room
                    ==> rows[a].parent != rows[b].parent && !(rows[a].space && rows[b].space)
            &&& forall|a: int, r: int|
                0 <= a < rows.len() && 0 <= r < rooms.len() && (#[trigger] rows[a]).open
                    && spec_child(spaces, rows[a].room, (#[trigger] rooms[r]).room) && root != Some(
                    rooms[r].room,
                ) ==> exists|b: int|
                    0 <= b < rows.len() && (#[trigger] rows[b]).room == rooms[r].room && (
                    !rooms[r].space && (forall|j: int|
                        0 <= j < r ==> (#[trigger] rooms[j]).room != rooms[r].room)
                        ==> rows[b].parent == Some(rows[a].room) && !rows[b].space)
            &&& rows.len() <= top.len() + spec_open_children(spaces, rows)
        }),
{
    let rows = spec_tree_rows(root, top, rooms, spaces, closed);
    assert forall|t: int|
        0 <= t < top.len() && root != Some((#[trigger] top[t]).room) implies exists|a: int|
        0 <= a < rows.len() && (#[trigger] rows[a]).room == top[t].room && rows[a].depth == 0 by {
        let a = lemma_top_is_drawn(root, top, rooms, spaces, closed, t);
    }
    assert forall|a: int| 0 <= a < rows.len() implies {
        let row = #[trigger] rows[a];
        &&& row.parent is None <==> row.depth == 0
        &&& row.open == (row.space && !closed.contains(row.room))
        &&& root != Some(row.room)
        &&& if row.depth == 0 {
            top.contains(TreeRoom { room: row.room, space: row.space })
        } else {
            rooms.contains(TreeRoom { room: row.room, space: row.space })
        }
    } by {
        lemma_tree_row(root, top, rooms, spaces, closed, a);
    }
    assert forall|a: int, b: int|
        0 <= a < b < rows.len() && (#[trigger] rows[a]).room == (
        #[trigger] rows[b]).room implies rows[a].parent != rows[b].parent && !(rows[a].space
        && rows[b].space) by {
        lemma_tree_once(root, top, rooms, spaces, closed, a, b);
    }
    assert forall|a: int, r: int|
        0 <= a < rows.len() && 0 <= r < rooms.len() && (#[trigger] rows[a]).open && spec_child(
            spaces,
            rows[a].room,
            (#[trigger] rooms[r]).room,
        ) && root != Some(rooms[r].room) implies exists|b: int|
        0 <= b < rows.len() && (#[trigger] rows[b]).room == rooms[r].room && (!rooms[r].space && (
        forall|j: int| 0 <= j < r ==> (#[trigger] rooms[j]).room != rooms[r].room)
            ==> rows[b].parent == Some(rows[a].room) && !rows[b].space) by {
        let b = lemma_child_is_drawn(root, top, rooms, spaces, closed, a, r);
        assert(rows[b].room == rooms[r].room);
    }
    lemma_tree_len(root, top, rooms, spaces, closed);
}

/// Filtering twice is filtering once where the second test implies the first.
proof fn lemma_filter_twice<A>(list: Seq<A>, one: spec_fn(A) -> bool, other: spec_fn(A) -> bool)
    requires
        forall|i: int| 0 <= i < list.len() && other(#[trigger] list[i]) ==> one(list[i]),
    ensures
        list.filter(one).filter(other) == list.filter(other),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let start = list.drop_last();
        lemma_filter_twice(start, one, other);
        assert(start.filter(one).push(list.last()).drop_last() =~= start.filter(one));
    }
}

/// Two tests may be applied in either order.
proof fn lemma_filters_swap<A>(list: Seq<A>, one: spec_fn(A) -> bool, other: spec_fn(A) -> bool)
    ensures
        list.filter(one).filter(other) == list.filter(other).filter(one),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let start = list.drop_last();
        lemma_filters_swap(start, one, other);
        assert(start.filter(one).push(list.last()).drop_last() =~= start.filter(one));
        assert(start.filter(other).push(list.last()).drop_last() =~= start.filter(other));
    }
}

/// Two tests that agree on a list filter it alike.
pub(crate) proof fn lemma_filters_agree<A>(
    list: Seq<A>,
    one: spec_fn(A) -> bool,
    other: spec_fn(A) -> bool,
)
    requires
        forall|i: int| 0 <= i < list.len() ==> one(#[trigger] list[i]) == other(list[i]),
    ensures
        list.filter(one) == list.filter(other),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let start = list.drop_last();
        lemma_filters_agree(start, one, other);
    }
}

/// A test that every item passes, or none does.
pub(crate) proof fn lemma_filter_all_or_none<A>(list: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        (forall|i: int| 0 <= i < list.len() ==> keep(#[trigger] list[i])) ==> list.filter(keep)
            == list,
        (forall|i: int| 0 <= i < list.len() ==> !keep(#[trigger] list[i])) ==> list.filter(keep)
            == Seq::<A>::empty(),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let start = list.drop_last();
        lemma_filter_all_or_none(start, keep);
    }
}

/// RT-7. The entries whose key has not moved.
spec fn spec_unmoved(moved: Seq<u64>) -> spec_fn(TreeRoom) -> bool {
    |entry: TreeRoom| !moved.contains(entry.room)
}

/// RT-7. The rows that are not of a moved space.
spec fn spec_unmoved_row(moved: Seq<u64>) -> spec_fn(TreeRow) -> bool {
    |row: TreeRow| !spec_row_of(row, moved)
}

/// Rows of spaces under an unmoved one are filtered by their entries.
proof fn lemma_unmoved_rows(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: u64,
    moved: Seq<u64>,
)
    requires
        !moved.contains(parent),
        forall|i: int| 0 <= i < entries.len() ==> (#[trigger] entries[i]).space,
    ensures
        spec_rows(entries, depth, closed, Some(parent)).filter(spec_unmoved_row(moved))
            == spec_rows(entries.filter(spec_unmoved(moved)), depth, closed, Some(parent)),
    decreases entries.len(),
{
    reveal(Seq::filter);
    let rows = spec_rows(entries, depth, closed, Some(parent));
    if entries.len() > 0 {
        let start = entries.drop_last();
        let last = entries.last();
        lemma_unmoved_rows(start, depth, closed, parent, moved);
        assert(rows.drop_last() =~= spec_rows(start, depth, closed, Some(parent)));
        let kept = start.filter(spec_unmoved(moved));
    } else {
    }
}

/// The walk is as ready for a part of the pending rows as for all of them.
proof fn lemma_ready_in_parts(
    one: Seq<TreeRow>,
    other: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
    room_for: int,
)
    requires
        spec_ready(one + other, waiting, plain, closed, room_for),
    ensures
        spec_ready(one, waiting, plain, closed, room_for),
        spec_ready(other, waiting, plain, closed, room_for),
{
    let all = one + other;
    assert forall|i: int| 0 <= i < one.len() implies #[trigger] one[i] == all[i] by {}
    assert forall|i: int| 0 <= i < other.len() implies #[trigger] other[i] == all[one.len()
        + i] by {}
}

/// The spaces left waiting when the pending rows have been walked.
closed spec fn spec_left(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) -> Seq<TreeRoom>
    decreases pending.len() + waiting.len(),
    via lemma_left_ends
{
    if pending.len() == 0 {
        waiting
    } else {
        spec_left(
            spec_placed(pending, waiting, spaces, closed) + pending.drop_first(),
            spec_still_waiting(pending, waiting, spaces),
            spaces,
            closed,
        )
    }
}

#[via_fn]
proof fn lemma_left_ends(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
) {
    if pending.len() > 0 {
        lemma_split_len(waiting, spaces, pending.first().room);
    }
}

/// The walk over two lists of pending rows is one walk after the other.
proof fn lemma_walk_in_parts(
    one: Seq<TreeRow>,
    other: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
)
    ensures
        spec_walk(one + other, waiting, plain, spaces, closed) == spec_walk(
            one,
            waiting,
            plain,
            spaces,
            closed,
        ) + spec_walk(other, spec_left(one, waiting, spaces, closed), plain, spaces, closed),
    decreases one.len() + waiting.len(),
{
    let all = one + other;
    if one.len() == 0 {
    } else {
        let placed = spec_placed(one, waiting, spaces, closed);
        let still = spec_still_waiting(one, waiting, spaces);
        lemma_walk_step(one, waiting, plain, spaces, closed);
        lemma_walk_step(all, waiting, plain, spaces, closed);
        assert(placed + all.drop_first() =~= (placed + one.drop_first()) + other);
        lemma_walk_in_parts(placed + one.drop_first(), other, still, plain, spaces, closed);
        let now = spec_drawn_now(one, plain, spaces, closed);
        let mid = spec_walk(placed + one.drop_first(), still, plain, spaces, closed);
        let end = spec_walk(other, spec_left(one, waiting, spaces, closed), plain, spaces, closed);
    }
}

/// Whether one of the rows is the row of a space.
spec fn spec_placed_among(rows: Seq<TreeRow>, key: u64) -> bool {
    exists|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).space && rows[i].room == key
}

/// The spaces left waiting are those the walk did not draw.
proof fn lemma_left_is_what_was_not_drawn(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        forall|entry: TreeRoom| #[trigger]
            waiting.contains(entry) ==> (moved.contains(entry.room) <==> spec_placed_among(
                spec_walk(pending, waiting, plain, spaces, closed),
                entry.room,
            )),
    ensures
        spec_left(pending, waiting, spaces, closed) == waiting.filter(spec_unmoved(moved)),
    decreases pending.len() + waiting.len(),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() == 0 {
        assert forall|i: int| 0 <= i < waiting.len() implies spec_unmoved(moved)(
            #[trigger] waiting[i],
        ) by {
            assert(waiting.contains(waiting[i]));
        }
        lemma_filter_all_or_none(waiting, spec_unmoved(moved));
    } else {
        let row = pending[0];
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        assert forall|entry: TreeRoom| #[trigger] still.contains(entry) implies (moved.contains(
            entry.room,
        ) <==> spec_placed_among(later, entry.room)) by {
            lemma_contains_has(still);
            if spec_placed_among(walk, entry.room) {
                let i = choose|i: int|
                    0 <= i < walk.len() && (#[trigger] walk[i]).space && walk[i].room == entry.room;
                if i < now.len() {
                } else {
                }
            }
            if spec_placed_among(later, entry.room) {
                let i = choose|i: int|
                    0 <= i < later.len() && (#[trigger] later[i]).space && later[i].room
                        == entry.room;
                assert(walk[now.len() + i] == later[i]);
            }
        }
        lemma_left_is_what_was_not_drawn(next, still, plain, spaces, closed, room_for, moved);
        if row.open {
            let side = spec_side(spaces, row.room, false);
            lemma_split_is_a_filter(waiting, spaces, row.room, false);
            assert forall|i: int|
                0 <= i < waiting.len() && spec_unmoved(moved)(#[trigger] waiting[i]) implies side(
                waiting[i],
            ) by {
                let entry = waiting[i];
                assert(waiting.contains(entry));
                if spec_child(spaces, row.room, entry.room) {
                    let k = choose|k: int|
                        0 <= k < placed.len() && (#[trigger] placed[k]).room == entry.room;
                    assert(next[k] == placed[k]);
                    lemma_pending_is_drawn(next, still, plain, spaces, closed, placed[k]);
                    let m = choose|m: int| 0 <= m < later.len() && later[m] == placed[k];
                    assert(walk[now.len() + m] == placed[k]);
                }
            }
            lemma_filter_twice(waiting, side, spec_unmoved(moved));
        }
    }
}

/// RT-7. The step of a space that has moved leaves waiting, of the spaces
/// that have not, what waited before it.
proof fn lemma_without_a_moved_space(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    moved: Seq<u64>,
)
    requires
        pending.len() > 0,
        pending[0].open ==> !closed.contains(pending[0].room),
        moved.contains(pending[0].room),
        forall|key: u64, entry: TreeRoom|
            moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
                && #[trigger] spec_child(spaces, key, entry.room) ==> moved.contains(entry.room),
    ensures
        spec_still_waiting(pending, waiting, spaces).filter(spec_unmoved(moved)) == waiting.filter(
            spec_unmoved(moved),
        ),
{
    let row = pending[0];
    let keep_entry = spec_unmoved(moved);
    if row.open {
        let side = spec_side(spaces, row.room, false);
        lemma_split_is_a_filter(waiting, spaces, row.room, false);
        assert forall|i: int|
            0 <= i < waiting.len() && keep_entry(#[trigger] waiting[i]) implies side(
            waiting[i],
        ) by {
            assert(waiting.contains(waiting[i]));
        }
        lemma_filter_twice(waiting, side, keep_entry);
    }
}

/// RT-7. The step of a space that has not moved places, of the spaces that
/// have not, what it places, and leaves waiting what it leaves.
proof fn lemma_without_moved_children(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        !moved.contains(pending[0].room),
        pending.filter(spec_unmoved_row(moved)).len() > 0,
        pending.filter(spec_unmoved_row(moved))[0] == pending[0],
    ensures
        ({
            let pending2 = pending.filter(spec_unmoved_row(moved));
            let waiting2 = waiting.filter(spec_unmoved(moved));
            &&& spec_placed(pending2, waiting2, spaces, closed) == spec_placed(
                pending,
                waiting,
                spaces,
                closed,
            ).filter(spec_unmoved_row(moved))
            &&& spec_still_waiting(pending2, waiting2, spaces) == spec_still_waiting(
                pending,
                waiting,
                spaces,
            ).filter(spec_unmoved(moved))
        }),
{
    let row = pending[0];
    let keep = spec_unmoved_row(moved);
    let keep_entry = spec_unmoved(moved);
    let waiting2 = waiting.filter(keep_entry);
    let placed = spec_placed(pending, waiting, spaces, closed);
    if row.open {
        let held = spec_split(waiting, spaces, row.room, true);
        let depth = (row.depth + 1) as usize;
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_split_is_a_filter(waiting, spaces, row.room, true);
        lemma_split_is_a_filter(waiting, spaces, row.room, false);
        lemma_split_is_a_filter(waiting2, spaces, row.room, true);
        lemma_split_is_a_filter(waiting2, spaces, row.room, false);
        lemma_filters_swap(waiting, spec_side(spaces, row.room, true), keep_entry);
        lemma_filters_swap(waiting, spec_side(spaces, row.room, false), keep_entry);
        assert forall|i: int| 0 <= i < held.len() implies (#[trigger] held[i]).space by {
            assert(placed[i] == spec_row(held[i], depth, closed, Some(row.room)));
        }
        lemma_unmoved_rows(held, depth, closed, row.room, moved);
    } else {
        lemma_filter_all_or_none(placed, keep);
        assert(placed.filter(keep) =~= Seq::empty());
    }
}

/// Taking rows out of a step and of what follows it, when the step's own rows
/// all stay or all go.
proof fn lemma_filter_of_a_step(
    row: TreeRow,
    now: Seq<TreeRow>,
    later: Seq<TreeRow>,
    placed: Seq<TreeRow>,
    rest: Seq<TreeRow>,
    keep: spec_fn(TreeRow) -> bool,
)
    requires
        forall|i: int| 0 <= i < now.len() ==> keep(#[trigger] now[i]) == keep(row),
        !keep(row) ==> forall|i: int| 0 <= i < placed.len() ==> !keep(#[trigger] placed[i]),
    ensures
        keep(row) ==> (now + later).filter(keep) == now + later.filter(keep),
        keep(row) ==> (placed + rest).filter(keep) == placed.filter(keep) + rest.filter(keep),
        keep(row) ==> (seq![row] + rest).filter(keep) == seq![row] + rest.filter(keep),
        !keep(row) ==> (now + later).filter(keep) == later.filter(keep),
        !keep(row) ==> (placed + rest).filter(keep) == rest.filter(keep),
        !keep(row) ==> (seq![row] + rest).filter(keep) == rest.filter(keep),
{
    Seq::filter_distributes_over_add(now, later, keep);
    Seq::filter_distributes_over_add(placed, rest, keep);
    Seq::filter_distributes_over_add(seq![row], rest, keep);
    lemma_filter_all_or_none(now, keep);
    lemma_filter_all_or_none(placed, keep);
    lemma_filter_all_or_none(seq![row], keep);
    let empty = Seq::<TreeRow>::empty();
    assert(empty + rest.filter(keep) =~= rest.filter(keep));
    assert(empty + later.filter(keep) =~= later.filter(keep));
}

/// RT-7. A step keeps what `lemma_walk_without` asks of the pending rows, and
/// the rows it draws go or stay with its space.
proof fn lemma_step_without(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        forall|i: int|
            0 <= i < pending.len() ==> moved.contains((#[trigger] pending[i]).room) || !(
            pending[i].parent is Some && moved.contains(pending[i].parent->0)),
        forall|key: u64, entry: TreeRoom|
            moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
                && #[trigger] spec_child(spaces, key, entry.room) ==> moved.contains(entry.room),
    ensures
        ({
            let row = pending[0];
            let keep = spec_unmoved_row(moved);
            let now = spec_drawn_now(pending, plain, spaces, closed);
            let placed = spec_placed(pending, waiting, spaces, closed);
            let next = placed + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            &&& spec_ready(next, still, plain, closed, room_for)
            &&& next.len() + still.len() < pending.len() + waiting.len()
            &&& row.open ==> !closed.contains(row.room)
            &&& keep(row) == !moved.contains(row.room)
            &&& forall|i: int| 0 <= i < now.len() ==> keep(#[trigger] now[i]) == keep(row)
            &&& !keep(row) ==> forall|i: int| 0 <= i < placed.len() ==> !keep(#[trigger] placed[i])
            &&& forall|i: int|
                0 <= i < next.len() ==> moved.contains((#[trigger] next[i]).room) || !(
                next[i].parent is Some && moved.contains(next[i].parent->0))
            &&& forall|entry: TreeRoom| #[trigger] still.contains(entry) ==> waiting.contains(entry)
        }),
{
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + pending.drop_first();
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_split_len(waiting, spaces, pending[0].room);
    assert forall|i: int|
        0 <= i < placed.len() && moved.contains(pending[0].room) implies moved.contains(
        (#[trigger] placed[i]).room,
    ) by {
        assert(waiting.contains(spec_a_space(placed[i].room)));
    }
    assert forall|i: int| 0 <= i < next.len() implies moved.contains((#[trigger] next[i]).room)
        || !(next[i].parent is Some && moved.contains(next[i].parent->0)) by {
        if i < placed.len() {
            assert(next[i] == placed[i]);
        } else {
            assert(next[i] == pending[i - placed.len() + 1]);
        }
    }
}

/// RT-7. The walk without the moved spaces: taking their rows out of it is
/// walking without them, when every space an open moved one holds has moved
/// too.
proof fn lemma_walk_without(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        forall|i: int|
            0 <= i < pending.len() ==> moved.contains((#[trigger] pending[i]).room) || !(
            pending[i].parent is Some && moved.contains(pending[i].parent->0)),
        forall|key: u64, entry: TreeRoom|
            moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
                && #[trigger] spec_child(spaces, key, entry.room) ==> moved.contains(entry.room),
    ensures
        spec_walk(pending, waiting, plain, spaces, closed).filter(spec_unmoved_row(moved))
            == spec_walk(
            pending.filter(spec_unmoved_row(moved)),
            waiting.filter(spec_unmoved(moved)),
            plain,
            spaces,
            closed,
        ),
    decreases pending.len() + waiting.len(),
{
    hide(spec_ready);
    hide(spec_walk);
    hide(spec_placed);
    hide(spec_still_waiting);
    let keep = spec_unmoved_row(moved);
    if pending.len() == 0 {
        reveal(spec_walk);
        lemma_filter_all_or_none(pending, keep);
        assert(pending.filter(keep) =~= Seq::empty());
    } else {
        let row = pending[0];
        let rest = pending.drop_first();
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(placed + rest, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_step_without(pending, waiting, plain, spaces, closed, room_for, moved);
        lemma_walk_without(placed + rest, still, plain, spaces, closed, room_for, moved);
        assert(pending =~= seq![row] + rest);
        lemma_filter_of_a_step(row, now, later, placed, rest, keep);
        if moved.contains(row.room) {
            lemma_without_a_moved_space(pending, waiting, spaces, closed, moved);
        } else {
            let pending2 = pending.filter(keep);
            let waiting2 = waiting.filter(spec_unmoved(moved));
            assert(pending2.first() == row);
            assert(pending2.drop_first() =~= rest.filter(keep));
            lemma_walk_step(pending2, waiting2, plain, spaces, closed);
            lemma_without_moved_children(pending, waiting, plain, spaces, closed, room_for, moved);
        }
    }
}

/// RT-7. Rows with the row of one key closed.
spec fn spec_shut(rows: Seq<TreeRow>, space: u64) -> Seq<TreeRow> {
    rows.map_values(
        |row: TreeRow|
            if row.room == space {
                TreeRow { open: false, ..row }
            } else {
                row
            },
    )
}

/// One more fold closes the row of its space and no other.
proof fn lemma_shut_rows(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
    space: u64,
)
    ensures
        spec_rows(entries, depth, closed.push(space), parent) == spec_shut(
            spec_rows(entries, depth, closed, parent),
            space,
        ),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

}

/// Rows none of which is the open row of a space are the same with it closed.
proof fn lemma_shut_nothing(rows: Seq<TreeRow>, space: u64)
    requires
        !spec_shown_open(rows, space),
    ensures
        spec_shut(rows, space) == rows,
{
}

/// RT-7. Folding a space that has no open row in the walk changes nothing.
proof fn lemma_walk_with_a_needless_fold(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    space: u64,
)
    requires
        !spec_shown_open(spec_walk(pending, waiting, plain, spaces, closed), space),
    ensures
        spec_walk(pending, waiting, plain, spaces, closed.push(space)) == spec_walk(
            pending,
            waiting,
            plain,
            spaces,
            closed,
        ),
    decreases pending.len() + waiting.len(),
{
    if pending.len() > 0 {
        let more = closed.push(space);
        let walk = spec_walk(pending, waiting, plain, spaces, closed);
        let row = pending.first();
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, more);
        assert(!spec_shown_open(later, space)) by {
            if spec_shown_open(later, space) {
                let a = choose|a: int|
                    0 <= a < later.len() && (#[trigger] later[a]).open && later[a].room == space;
                assert(walk[now.len() + a] == later[a]);
            }
        }
        if row.open {
            let depth = (row.depth + 1) as usize;
            let under = spec_split(plain, spaces, row.room, true);
            let held = spec_split(waiting, spaces, row.room, true);
            let rows = spec_rows(under, depth, closed, Some(row.room));
            lemma_shut_rows(under, depth, closed, Some(row.room), space);
            lemma_shut_rows(held, depth, closed, Some(row.room), space);
            if spec_shown_open(rows, space) {
                let a = choose|a: int|
                    0 <= a < rows.len() && (#[trigger] rows[a]).open && rows[a].room == space;
                assert(walk[a + 1] == rows[a]);
            }
            lemma_shut_nothing(rows, space);
            if spec_shown_open(placed, space) {
                let a = choose|a: int|
                    0 <= a < placed.len() && (#[trigger] placed[a]).open && placed[a].room == space;
                assert(next[a] == placed[a]);
                lemma_pending_is_drawn(next, still, plain, spaces, closed, placed[a]);
                let m = choose|m: int| 0 <= m < later.len() && later[m] == placed[a];
            }
            lemma_shut_nothing(placed, space);
        }
        lemma_walk_with_a_needless_fold(next, still, plain, spaces, closed, space);
    }
}

/// No row of the walk is less deep than every pending one.
proof fn lemma_walk_depth(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    depth: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        forall|i: int| 0 <= i < pending.len() ==> (#[trigger] pending[i]).depth >= depth,
    ensures
        forall|m: int|
            0 <= m < spec_walk(pending, waiting, plain, spaces, closed).len() ==> (
            #[trigger] spec_walk(pending, waiting, plain, spaces, closed)[m]).depth >= depth,
    decreases pending.len() + waiting.len(),
{
    if pending.len() > 0 {
        let walk = spec_walk(pending, waiting, plain, spaces, closed);
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let placed = spec_placed(pending, waiting, spaces, closed);
        let next = placed + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
        lemma_walk_depth(next, still, plain, spaces, closed, room_for, depth);
    }
}

/// RT-7. The step of a first pending space is the same when another space
/// folds, but for the folded one's row among those it places.
proof fn lemma_shut_step(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    space: u64,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].room != space,
    ensures
        ({
            let shut = spec_shut(pending, space);
            let more = closed.push(space);
            &&& spec_drawn_now(shut, plain, spaces, more) == spec_drawn_now(
                pending,
                plain,
                spaces,
                closed,
            )
            &&& spec_placed(shut, waiting, spaces, more) == spec_shut(
                spec_placed(pending, waiting, spaces, closed),
                space,
            )
        }),
{
    let more = closed.push(space);
    let row = pending[0];
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    if row.open {
        let depth = (row.depth + 1) as usize;
        let under = spec_split(plain, spaces, row.room, true);
        let rows = spec_rows(under, depth, closed, Some(row.room));
        lemma_shut_rows(
            spec_split(waiting, spaces, row.room, true),
            depth,
            closed,
            Some(row.room),
            space,
        );
        if spec_shown_open(rows, space) {
            let a = choose|a: int|
                0 <= a < rows.len() && (#[trigger] rows[a]).open && rows[a].room == space;
            assert(now[a + 1] == rows[a]);
        }
    } else {
    }
}

/// RT-7. The rows a step draws are of no space among the later ones.
proof fn lemma_rows_above_stay(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    from: int,
    until: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        ({
            let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            0 <= from <= until <= spec_walk(next, still, plain, spaces, closed).len()
        }),
    ensures
        ({
            let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            let later = spec_walk(next, still, plain, spaces, closed);
            let now = spec_drawn_now(pending, plain, spaces, closed);
            forall|i: int|
                0 <= i < now.len() ==> !spec_row_of(
                    #[trigger] now[i],
                    spec_spaces_among(later, from, until),
                )
        }),
{
    let row = pending[0];
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
    let still = spec_still_waiting(pending, waiting, spaces);
    let later = spec_walk(next, still, plain, spaces, closed);
    let moved = spec_spaces_among(later, from, until);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_walk_rows(next, still, plain, spaces, closed, room_for);
    assert forall|key: u64| moved.contains(key) implies spec_drawn(next, key) || spec_has(
        still,
        key,
    ) by {
        lemma_spaces_among(later, from, until, key);
        let m = choose|m: int|
            from <= m < until && (#[trigger] later[m]).space && later[m].room == key;
    }
    if let Some(parent) = row.parent {
        lemma_parent_was_there(pending, waiting, plain, spaces, closed, room_for, parent);
    }
}

/// RT-7. A later space of the walk is not the one it starts with.
proof fn lemma_first_is_another(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    k: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        0 < k < spec_walk(pending, waiting, plain, spaces, closed).len(),
        spec_walk(pending, waiting, plain, spaces, closed)[k].open,
    ensures
        pending[0].room != spec_walk(pending, waiting, plain, spaces, closed)[k].room,
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    lemma_walk_step(pending, waiting, plain, spaces, closed);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_walk_once(pending, waiting, plain, spaces, closed, room_for);
    lemma_walk_rows(pending, waiting, plain, spaces, closed, room_for);
    assert(walk[0] == pending[0]);
    assert(spec_fits(walk[k], pending, waiting, plain, closed));
}

/// RT-7. The fold of a later space of the walk is a fold in what follows the
/// first step.
proof fn lemma_fold_after_the_step(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    k: int,
    end: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            &&& 0 < k < end <= walk.len()
            &&& walk[k].open
            &&& forall|m: int| k < m < end ==> (#[trigger] walk[m]).depth > walk[k].depth
            &&& end < walk.len() ==> walk[end].depth <= walk[k].depth
        }),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            let now = spec_drawn_now(pending, plain, spaces, closed);
            let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
            let still = spec_still_waiting(pending, waiting, spaces);
            let later = spec_walk(next, still, plain, spaces, closed);
            let then = k - now.len();
            let until = end - now.len();
            &&& walk == now + later
            &&& spec_ready(next, still, plain, closed, room_for)
            &&& next.len() + still.len() < pending.len() + waiting.len()
            &&& pending[0].room != walk[k].room
            &&& 0 <= then < until <= later.len()
            &&& later[then] == walk[k]
            &&& forall|m: int| then < m < until ==> (#[trigger] later[m]).depth > later[then].depth
            &&& until < later.len() ==> later[until].depth <= later[then].depth
        }),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    let row = pending[0];
    let rest = pending.drop_first();
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + rest;
    let still = spec_still_waiting(pending, waiting, spaces);
    let later = spec_walk(next, still, plain, spaces, closed);
    let then = k - now.len();
    let until = end - now.len();
    lemma_walk_step(pending, waiting, plain, spaces, closed);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_split_len(waiting, spaces, row.room);
    lemma_first_is_another(pending, waiting, plain, spaces, closed, room_for, k);
    if k < now.len() {
        assert(walk[k] == now[k]);
    }
    assert(walk[k] == later[then]);
    assert forall|m: int| then < m < until implies (#[trigger] later[m]).depth
        > later[then].depth by {
        assert(later[m] == walk[m + now.len()]);
    }
    if until < later.len() {
        assert(later[until] == walk[end]);
    }
}

/// RT-7. The walk with another space folded draws the same first step.
proof fn lemma_shut_walk(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    space: u64,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].room != space,
    ensures
        ({
            let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
            let more = closed.push(space);
            spec_walk(spec_shut(pending, space), waiting, plain, spaces, more) == spec_drawn_now(
                pending,
                plain,
                spaces,
                closed,
            ) + spec_walk(
                spec_shut(next, space),
                spec_still_waiting(pending, waiting, spaces),
                plain,
                spaces,
                more,
            )
        }),
{
    let row = pending[0];
    let rest = pending.drop_first();
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let next = placed + rest;
    let still = spec_still_waiting(pending, waiting, spaces);
    let shut = spec_shut(pending, space);
    assert(shut[0] == row);
    lemma_walk_step(shut, waiting, plain, spaces, closed.push(space));
    assert(shut.drop_first() =~= spec_shut(rest, space));
    assert(spec_shut(next, space) =~= spec_shut(placed, space) + spec_shut(rest, space));
    lemma_shut_step(pending, waiting, plain, spaces, closed, room_for, space);
}

/// RT-7. What folding the open space at `k` of the walk does, when the rows
/// under it go up to `end`.
proof fn lemma_fold_in_the_walk(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    k: int,
    end: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            &&& 0 <= k < end <= walk.len()
            &&& walk[k].open
            &&& forall|m: int| k < m < end ==> (#[trigger] walk[m]).depth > walk[k].depth
            &&& end < walk.len() ==> walk[end].depth <= walk[k].depth
        }),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            let space = walk[k].room;
            spec_folded_at(
                walk,
                spec_walk(spec_shut(pending, space), waiting, plain, spaces, closed.push(space)),
                k,
                end,
            )
        }),
    decreases pending.len() + waiting.len(),
{
    hide(spec_ready);
    hide(spec_folded_at);
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    if pending.len() > 0 && k == 0 {
        lemma_walk_step(pending, waiting, plain, spaces, closed);
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
        assert(walk[0] == pending[0]);
        lemma_fold_first(pending, waiting, plain, spaces, closed, room_for, end);
    } else if pending.len() > 0 {
        let space = walk[k].room;
        let now = spec_drawn_now(pending, plain, spaces, closed);
        let next = spec_placed(pending, waiting, spaces, closed) + pending.drop_first();
        let still = spec_still_waiting(pending, waiting, spaces);
        let later = spec_walk(next, still, plain, spaces, closed);
        let after = spec_walk(spec_shut(next, space), still, plain, spaces, closed.push(space));
        let then = k - now.len();
        let until = end - now.len();
        lemma_fold_after_the_step(pending, waiting, plain, spaces, closed, room_for, k, end);
        lemma_fold_in_the_walk(next, still, plain, spaces, closed, room_for, then, until);
        lemma_shut_walk(pending, waiting, plain, spaces, closed, room_for, space);
        lemma_rows_above_stay(pending, waiting, plain, spaces, closed, room_for, then + 1, until);
        lemma_fold_below(now, later, after, then, until);
    }
}

/// RT-7. How the rows before and after a fold compare.
spec fn spec_folded_at(before: Seq<TreeRow>, after: Seq<TreeRow>, k: int, end: int) -> bool {
    let moved = spec_spaces_among(before, k + 1, end);
    let shut = TreeRow { open: false, ..before[k] };
    &&& after.filter(spec_unmoved_row(moved)) == before.take(k).push(shut) + before.skip(end)
    &&& after.take(k) == before.take(k)
    &&& k < after.len()
    &&& after[k] == shut
}

/// The keys of the spaces among some rows.
proof fn lemma_spaces_among(rows: Seq<TreeRow>, from: int, to: int, key: u64)
    requires
        0 <= from <= to <= rows.len(),
    ensures
        spec_spaces_among(rows, from, to).contains(key) <==> exists|m: int|
            from <= m < to && (#[trigger] rows[m]).space && rows[m].room == key,
{
    let some = rows.subrange(from, to);
    let is_space = |row: TreeRow| row.space;
    let found = some.filter(is_space);
    let keys = spec_spaces_among(rows, from, to);
    if keys.contains(key) {
        let i = choose|i: int| 0 <= i < keys.len() && keys[i] == key;
        some.lemma_filter_contains_rev(is_space, found[i]);
        let m = choose|m: int| 0 <= m < some.len() && some[m] == found[i];
    }
    if exists|m: int| from <= m < to && (#[trigger] rows[m]).space && rows[m].room == key {
        let m = choose|m: int| from <= m < to && (#[trigger] rows[m]).space && rows[m].room == key;
        some.lemma_filter_contains(is_space, m - from);
        let i = choose|i: int| 0 <= i < found.len() && found[i] == rows[m];
        assert(keys[i] == key);
    }
}

/// RT-7. A fold compares alike with rows above it that are of no moved space.
proof fn lemma_fold_below(
    above: Seq<TreeRow>,
    before: Seq<TreeRow>,
    after: Seq<TreeRow>,
    k: int,
    end: int,
)
    requires
        0 <= k < end <= before.len(),
        spec_folded_at(before, after, k, end),
        forall|i: int|
            0 <= i < above.len() ==> !spec_row_of(
                #[trigger] above[i],
                spec_spaces_among(before, k + 1, end),
            ),
    ensures
        spec_folded_at(above + before, above + after, k + above.len(), end + above.len()),
{
    let n = above.len() as int;
    let moved = spec_spaces_among(before, k + 1, end);
    let keep = spec_unmoved_row(moved);
    let shut = TreeRow { open: false, ..before[k] };
    assert((above + before).subrange(k + n + 1, end + n) =~= before.subrange(k + 1, end));
    lemma_filter_all_or_none(above, keep);
    assert((above + before).take(k + n).push(shut) + (above + before).skip(end + n) =~= above + (
    before.take(k).push(shut) + before.skip(end)));
    assert((above + after).take(k + n) =~= above + after.take(k));
    assert((above + before).take(k + n) =~= above + before.take(k));
}

/// RT-7. The walk is the rows of its first open space, then everything under
/// that space, then what follows. The rows under the space end where the next
/// pending row stands.
proof fn lemma_where_the_first_ends(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    end: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].open,
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            &&& 0 < end <= walk.len()
            &&& forall|m: int| 0 < m < end ==> (#[trigger] walk[m]).depth > pending[0].depth
            &&& end < walk.len() ==> walk[end].depth <= pending[0].depth
        }),
    ensures
        ({
            let rest = pending.drop_first();
            let now = spec_drawn_now(pending, plain, spaces, closed);
            let placed = spec_placed(pending, waiting, spaces, closed);
            let still = spec_still_waiting(pending, waiting, spaces);
            let under = spec_walk(placed, still, plain, spaces, closed);
            let left = spec_left(placed, still, spaces, closed);
            &&& spec_ready(rest, waiting, plain, closed, room_for)
            &&& spec_ready(placed, still, plain, closed, room_for)
            &&& end == now.len() + under.len()
            &&& spec_walk(pending, waiting, plain, spaces, closed) == now + under + spec_walk(
                rest,
                left,
                plain,
                spaces,
                closed,
            )
        }),
{
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    let row = pending[0];
    let rest = pending.drop_first();
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let still = spec_still_waiting(pending, waiting, spaces);
    let under = spec_walk(placed, still, plain, spaces, closed);
    let left = spec_left(placed, still, spaces, closed);
    let below = spec_walk(rest, left, plain, spaces, closed);
    let next = placed + rest;
    lemma_walk_step(pending, waiting, plain, spaces, closed);
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_walk_in_parts(placed, rest, still, plain, spaces, closed);
    lemma_ready_in_parts(placed, rest, still, plain, closed, room_for);
    assert(pending =~= seq![row] + rest);
    lemma_ready_in_parts(seq![row], rest, waiting, plain, closed, room_for);
    assert(walk =~= now + under + below);
    // The rows under the space end where the next pending row stands.
    let size = now.len() + under.len();
    lemma_walk_depth(placed, still, plain, spaces, closed, room_for, row.depth + 1);
    assert(end == size) by {
        if end < size {
            if end < now.len() {
                assert(walk[end] == now[end]);
            } else {
                assert(walk[end] == under[end - now.len()]);
            }
        }
        if end > size {
            assert(walk[size as int] == below[0]);
            if rest.len() > 0 {
                assert(below[0] == rest[0]);
                assert(rest[0] == pending[1]);
            }
        }
    }
}

/// RT-7. The spaces among the rows under the first one are those its step
/// leaves to be drawn under it.
proof fn lemma_spaces_under_the_first(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    below: Seq<TreeRow>,
    end: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].open,
        end == spec_drawn_now(pending, plain, spaces, closed).len() + spec_walk(
            spec_placed(pending, waiting, spaces, closed),
            spec_still_waiting(pending, waiting, spaces),
            plain,
            spaces,
            closed,
        ).len(),
    ensures
        ({
            let now = spec_drawn_now(pending, plain, spaces, closed);
            let under = spec_walk(
                spec_placed(pending, waiting, spaces, closed),
                spec_still_waiting(pending, waiting, spaces),
                plain,
                spaces,
                closed,
            );
            forall|key: u64| #[trigger]
                spec_spaces_among(now + under + below, 1, end).contains(key) <==> spec_placed_among(
                    under,
                    key,
                )
        }),
{
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let under = spec_walk(
        spec_placed(pending, waiting, spaces, closed),
        spec_still_waiting(pending, waiting, spaces),
        plain,
        spaces,
        closed,
    );
    let walk = now + under + below;
    lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    let moved = spec_spaces_among(walk, 1, end);
    assert forall|key: u64| #[trigger] moved.contains(key) <==> spec_placed_among(under, key) by {
        lemma_spaces_among(walk, 1, end, key);
        if moved.contains(key) {
            let m = choose|m: int|
                1 <= m < end && (#[trigger] walk[m]).space && walk[m].room == key;
            if m < now.len() {
                assert(walk[m] == now[m]);
            }
            assert(walk[m] == under[m - now.len()]);
        }
        if spec_placed_among(under, key) {
            let m = choose|m: int|
                0 <= m < under.len() && (#[trigger] under[m]).space && under[m].room == key;
            assert(walk[now.len() + m] == under[m]);
        }
    }
}

/// RT-7. The first pending row, folded, is no row of a moved space.
proof fn lemma_first_is_not_moved(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        forall|key: u64| #[trigger] moved.contains(key) ==> spec_has(waiting, key),
    ensures
        spec_unmoved_row(moved)(TreeRow { open: false, ..pending[0] }),
{
    let row = pending[0];
    if moved.contains(row.room) {
        assert(spec_has(waiting, row.room));
    }
    if row.parent is Some && moved.contains(row.parent->0) {
        assert(spec_has(waiting, row.parent->0));
    }
}

/// RT-7. How the rows compare when the fold is of the first one.
proof fn lemma_folded_at_the_start(
    walk: Seq<TreeRow>,
    after: Seq<TreeRow>,
    shut_row: TreeRow,
    end: int,
)
    requires
        0 < end <= walk.len(),
        shut_row == (TreeRow { open: false, ..walk[0] }),
        spec_unmoved_row(spec_spaces_among(walk, 1, end))(shut_row),
        after.filter(spec_unmoved_row(spec_spaces_among(walk, 1, end))) == walk.skip(end),
    ensures
        spec_folded_at(walk, seq![shut_row] + after, 0, end),
{
    let keep = spec_unmoved_row(spec_spaces_among(walk, 1, end));
    let folded = seq![shut_row] + after;
    Seq::filter_distributes_over_add(seq![shut_row], after, keep);
    lemma_filter_all_or_none(seq![shut_row], keep);
    assert(walk.take(0).push(shut_row) + walk.skip(end) =~= seq![shut_row] + walk.skip(end));
    assert(folded.take(0) =~= walk.take(0));
}

/// RT-7. Folding the first pending space.
proof fn lemma_fold_first(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    end: int,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].open,
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            &&& 0 < end <= walk.len()
            &&& forall|m: int| 0 < m < end ==> (#[trigger] walk[m]).depth > pending[0].depth
            &&& end < walk.len() ==> walk[end].depth <= pending[0].depth
        }),
    ensures
        ({
            let walk = spec_walk(pending, waiting, plain, spaces, closed);
            let space = pending[0].room;
            spec_folded_at(
                walk,
                spec_walk(spec_shut(pending, space), waiting, plain, spaces, closed.push(space)),
                0,
                end,
            )
        }),
{
    hide(spec_ready);
    hide(spec_walk);
    hide(spec_placed);
    hide(spec_still_waiting);
    hide(spec_left);
    hide(spec_placed_among);
    hide(spec_folded_at);
    let walk = spec_walk(pending, waiting, plain, spaces, closed);
    let row = pending[0];
    let rest = pending.drop_first();
    let now = spec_drawn_now(pending, plain, spaces, closed);
    let placed = spec_placed(pending, waiting, spaces, closed);
    let still = spec_still_waiting(pending, waiting, spaces);
    let under = spec_walk(placed, still, plain, spaces, closed);
    let left = spec_left(placed, still, spaces, closed);
    let below = spec_walk(rest, left, plain, spaces, closed);
    lemma_where_the_first_ends(pending, waiting, plain, spaces, closed, room_for, end);
    assert(walk.skip(end) =~= below);
    let moved = spec_spaces_among(walk, 1, end);
    lemma_spaces_under_the_first(pending, waiting, plain, spaces, closed, room_for, below, end);
    assert(now[0] == row) by {
        lemma_drawn_now(pending, waiting, plain, spaces, closed, room_for);
    }
    lemma_left_is_what_was_not_drawn(placed, still, plain, spaces, closed, room_for, moved);
    lemma_moved_were_waiting(pending, waiting, plain, spaces, closed, room_for, moved);
    lemma_fold_first_parts(pending, waiting, plain, spaces, closed, room_for, moved);
    let after = spec_walk(rest, waiting, plain, spaces, closed);
    let shut_row = TreeRow { open: false, ..row };
    lemma_first_is_not_moved(pending, waiting, plain, closed, room_for, moved);
    assert(walk[0] == row);
    lemma_folded_at_the_start(walk, after, shut_row, end);
}

/// RT-7. The spaces drawn under the first pending one were waiting, and every
/// waiting space an open one of them holds is among them.
proof fn lemma_moved_were_waiting(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].open,
        forall|key: u64| #[trigger]
            moved.contains(key) <==> spec_placed_among(
                spec_walk(
                    spec_placed(pending, waiting, spaces, closed),
                    spec_still_waiting(pending, waiting, spaces),
                    plain,
                    spaces,
                    closed,
                ),
                key,
            ),
    ensures
        forall|key: u64| #[trigger] moved.contains(key) ==> spec_has(waiting, key),
        forall|entry: TreeRoom| #[trigger]
            waiting.contains(entry) && spec_child(spaces, pending[0].room, entry.room)
                ==> moved.contains(entry.room),
        forall|key: u64, entry: TreeRoom|
            moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
                && #[trigger] spec_child(spaces, key, entry.room) ==> moved.contains(entry.room),
{
    let placed = spec_placed(pending, waiting, spaces, closed);
    let still = spec_still_waiting(pending, waiting, spaces);
    let under = spec_walk(placed, still, plain, spaces, closed);
    lemma_next_step(pending, waiting, plain, spaces, closed, room_for);
    lemma_ready_in_parts(placed, pending.drop_first(), still, plain, closed, room_for);
    lemma_walk_rows(placed, still, plain, spaces, closed, room_for);
    assert forall|entry: TreeRoom| #[trigger]
        waiting.contains(entry) && spec_child(
            spaces,
            pending[0].room,
            entry.room,
        ) implies moved.contains(entry.room) by {
        let i = choose|i: int| 0 <= i < placed.len() && (#[trigger] placed[i]).room == entry.room;
        lemma_pending_is_drawn(placed, still, plain, spaces, closed, placed[i]);
        let m = choose|m: int| 0 <= m < under.len() && under[m] == placed[i];
    }
    assert forall|key: u64, entry: TreeRoom|
        moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
            && #[trigger] spec_child(spaces, key, entry.room) implies moved.contains(
        entry.room,
    ) by {
        if !spec_child(spaces, pending[0].room, entry.room) {
            let a = choose|a: int|
                0 <= a < under.len() && (#[trigger] under[a]).space && under[a].room == key;
            lemma_walk_misses_nothing(placed, still, plain, spaces, closed, room_for, a, entry);
            let b = choose|b: int|
                0 <= b < under.len() && (#[trigger] under[b]).room == entry.room && under[b].space;
        }
    }
}

/// RT-7. With the first pending space folded the walk goes on from the other
/// pending rows with every waiting space, and without the moved ones it is
/// what it was.
proof fn lemma_fold_first_parts(
    pending: Seq<TreeRow>,
    waiting: Seq<TreeRoom>,
    plain: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    closed: Seq<u64>,
    room_for: int,
    moved: Seq<u64>,
)
    requires
        spec_ready(pending, waiting, plain, closed, room_for),
        spec_ready(pending.drop_first(), waiting, plain, closed, room_for),
        pending.len() > 0,
        pending[0].open,
        spec_left(
            spec_placed(pending, waiting, spaces, closed),
            spec_still_waiting(pending, waiting, spaces),
            spaces,
            closed,
        ) == spec_still_waiting(pending, waiting, spaces).filter(spec_unmoved(moved)),
        forall|key: u64| #[trigger] moved.contains(key) ==> spec_has(waiting, key),
        forall|entry: TreeRoom| #[trigger]
            waiting.contains(entry) && spec_child(spaces, pending[0].room, entry.room)
                ==> moved.contains(entry.room),
        forall|key: u64, entry: TreeRoom|
            moved.contains(key) && !closed.contains(key) && #[trigger] waiting.contains(entry)
                && #[trigger] spec_child(spaces, key, entry.room) ==> moved.contains(entry.room),
    ensures
        ({
            let row = pending[0];
            let rest = pending.drop_first();
            let after = spec_walk(rest, waiting, plain, spaces, closed);
            &&& spec_walk(
                spec_shut(pending, row.room),
                waiting,
                plain,
                spaces,
                closed.push(row.room),
            ) == seq![TreeRow { open: false, ..row }] + after
            &&& after.filter(spec_unmoved_row(moved)) == spec_walk(
                rest,
                spec_left(
                    spec_placed(pending, waiting, spaces, closed),
                    spec_still_waiting(pending, waiting, spaces),
                    spaces,
                    closed,
                ),
                plain,
                spaces,
                closed,
            )
        }),
{
    let row = pending[0];
    let space = row.room;
    let rest = pending.drop_first();
    let shut = spec_shut(pending, space);
    let after = spec_walk(rest, waiting, plain, spaces, closed);
    let more = closed.push(space);
    // The rows further down.
    assert(!spec_shown_open(after, space)) by {
        if spec_shown_open(after, space) {
            let a = choose|a: int|
                0 <= a < after.len() && (#[trigger] after[a]).open && after[a].room == space;
            lemma_walk_rows(rest, waiting, plain, spaces, closed, room_for);
            lemma_contains_has(waiting);
            let i = choose|i: int| 0 <= i < rest.len() && (#[trigger] rest[i]).room == space;
        }
    }
    lemma_walk_with_a_needless_fold(rest, waiting, plain, spaces, closed, space);
    lemma_walk_step(shut, waiting, plain, spaces, more);
    assert(shut.drop_first() =~= rest) by {
        assert forall|i: int| 0 <= i < rest.len() implies #[trigger] shut.drop_first()[i]
            == rest[i] by {
            assert(rest[i] == pending[i + 1]);
        }
    }
    assert(spec_placed(shut, waiting, spaces, more) + shut.drop_first() =~= rest);
    // Those of the spaces that did not move.
    let side = spec_side(spaces, space, false);
    lemma_split_is_a_filter(waiting, spaces, space, false);
    assert forall|i: int|
        0 <= i < waiting.len() && spec_unmoved(moved)(#[trigger] waiting[i]) implies side(
        waiting[i],
    ) by {
        assert(waiting.contains(waiting[i]));
    }
    lemma_filter_twice(waiting, side, spec_unmoved(moved));
    assert forall|i: int| 0 <= i < rest.len() implies spec_unmoved_row(moved)(
        #[trigger] rest[i],
    ) by {
        assert(rest[i] == pending[i + 1]);
    }
    lemma_filter_all_or_none(rest, spec_unmoved_row(moved));
    lemma_walk_without(rest, waiting, plain, spaces, closed, room_for, moved);
}

/// Whether a list holds a key, read from its end. With the functions that
/// follow it states the tree without quantifiers, so that Verus can compute
/// the trees in values.
pub(crate) open spec fn spec_hand_has(list: Seq<u64>, key: u64) -> bool
    decreases list.len(),
{
    list.len() > 0 && (list.last() == key || spec_hand_has(list.drop_last(), key))
}

pub(crate) open spec fn spec_hand_child(kids: Seq<(u64, Seq<u64>)>, space: u64, room: u64) -> bool
    decreases kids.len(),
{
    kids.len() > 0 && ((kids.last().0 == space && spec_hand_has(kids.last().1, room))
        || spec_hand_child(kids.drop_last(), space, room))
}

pub(crate) open spec fn spec_hand_listed(entries: Seq<TreeRoom>, key: u64) -> bool
    decreases entries.len(),
{
    entries.len() > 0 && (entries.last().room == key || spec_hand_listed(entries.drop_last(), key))
}

/// The fresh entries of one kind.
pub(crate) open spec fn spec_hand_fresh(
    entries: Seq<TreeRoom>,
    taken: Seq<u64>,
    space: bool,
) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_hand_fresh(entries.drop_last(), taken, space);
        let last = entries.last();
        if last.space != space || spec_hand_has(taken, last.room) || spec_hand_listed(
            entries.drop_last(),
            last.room,
        ) {
            before
        } else {
            before.push(last)
        }
    }
}

pub(crate) open spec fn spec_hand_keys(entries: Seq<TreeRoom>, taken: Seq<u64>) -> Seq<u64>
    decreases entries.len(),
{
    if entries.len() == 0 {
        taken
    } else {
        spec_hand_keys(entries.drop_last(), taken).push(entries.last().room)
    }
}

pub(crate) open spec fn spec_hand_split(
    entries: Seq<TreeRoom>,
    kids: Seq<(u64, Seq<u64>)>,
    space: u64,
    held: bool,
) -> Seq<TreeRoom>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_hand_split(entries.drop_last(), kids, space, held);
        if spec_hand_child(kids, space, entries.last().room) == held {
            before.push(entries.last())
        } else {
            before
        }
    }
}

pub(crate) open spec fn spec_hand_rows(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
) -> Seq<TreeRow>
    decreases entries.len(),
{
    if entries.len() == 0 {
        Seq::empty()
    } else {
        let last = entries.last();
        spec_hand_rows(entries.drop_last(), depth, closed, parent).push(
            TreeRow {
                room: last.room,
                space: last.space,
                depth,
                open: last.space && !spec_hand_has(closed, last.room),
                parent,
            },
        )
    }
}

/// The walk, with a bound on its steps.
pub(crate) open spec fn spec_hand_walk(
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
            seq![row] + spec_hand_rows(
                spec_hand_split(plain, kids, row.room, true),
                depth,
                closed,
                parent,
            ) + spec_hand_walk(
                left,
                spec_hand_rows(
                    spec_hand_split(waiting, kids, row.room, true),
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
            seq![row] + spec_hand_walk(left, rest, waiting, plain, kids, closed)
        }
    }
}

pub(crate) open spec fn spec_hand_tree(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
) -> Seq<TreeRow> {
    let taken = match root {
        Some(space) => seq![space],
        None => seq![],
    };
    let waiting = spec_hand_fresh(rooms, spec_hand_keys(top, taken), true);
    spec_hand_rows(spec_hand_fresh(top, taken, false), 0, closed, None) + spec_hand_walk(
        top.len() + rooms.len(),
        spec_hand_rows(spec_hand_fresh(top, taken, true), 0, closed, None),
        waiting,
        spec_hand_fresh(rooms, taken, false),
        kids,
        closed,
    )
}

/// Whether children lists are given as pairs of a space and its list.
pub(crate) open spec fn spec_same_kids(
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
) -> bool {
    &&& spaces.len() == kids.len()
    &&& forall|i: int|
        0 <= i < kids.len() ==> (#[trigger] kids[i]).0 == spaces[i].space && kids[i].1
            == spaces[i].children@
}

proof fn lemma_hand_has(list: Seq<u64>, key: u64)
    ensures
        spec_hand_has(list, key) == list.contains(key),
    decreases list.len(),
{
    if list.len() > 0 {
        lemma_hand_has(list.drop_last(), key);
        assert(list =~= list.drop_last().push(list.last()));
    }
}

proof fn lemma_hand_listed(entries: Seq<TreeRoom>, key: u64)
    ensures
        spec_hand_listed(entries, key) == spec_has(entries, key),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_listed(entries.drop_last(), key);
        assert(entries =~= entries.drop_last().push(entries.last()));
    }
}

proof fn lemma_hand_child(
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    space: u64,
    room: u64,
)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_child(kids, space, room) == spec_child(spaces, space, room),
    decreases kids.len(),
{
    if kids.len() > 0 {
        let fewer = spaces.drop_last();
        lemma_hand_child(fewer, kids.drop_last(), space, room);
        lemma_hand_has(kids.last().1, room);
        if spec_child(spaces, space, room) {
            let i = choose|i: int|
                0 <= i < spaces.len() && (#[trigger] spaces[i]).space == space
                    && spaces[i].children@.contains(room);
            if i < fewer.len() {
                assert(fewer[i].space == space);
            }
        }
        if spec_child(fewer, space, room) {
            let i = choose|i: int|
                0 <= i < fewer.len() && (#[trigger] fewer[i]).space == space
                    && fewer[i].children@.contains(room);
        }
    }
}

pub(crate) proof fn lemma_hand_fresh(entries: Seq<TreeRoom>, taken: Seq<u64>, space: bool)
    ensures
        spec_hand_fresh(entries, taken, space) == spec_of_kind(spec_fresh(entries, taken), space),
    decreases entries.len(),
{
    if entries.len() > 0 {
        let before = entries.drop_last();
        let last = entries.last();
        lemma_hand_fresh(before, taken, space);
        lemma_hand_has(taken, last.room);
        lemma_hand_listed(before, last.room);
        assert(spec_fresh(before, taken).push(last).drop_last() =~= spec_fresh(before, taken));
    }
}

pub(crate) proof fn lemma_hand_keys(entries: Seq<TreeRoom>, taken: Seq<u64>)
    ensures
        spec_hand_keys(entries, taken) == taken + entries.map_values(|entry: TreeRoom| entry.room),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_keys(entries.drop_last(), taken);
    }
}

pub(crate) proof fn lemma_hand_split(
    entries: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    space: u64,
    held: bool,
)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_split(entries, kids, space, held) == spec_split(entries, spaces, space, held),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_split(entries.drop_last(), spaces, kids, space, held);
        lemma_hand_child(spaces, kids, space, entries.last().room);
    }
}

pub(crate) proof fn lemma_hand_rows(
    entries: Seq<TreeRoom>,
    depth: usize,
    closed: Seq<u64>,
    parent: Option<u64>,
)
    ensures
        spec_hand_rows(entries, depth, closed, parent) == spec_rows(entries, depth, closed, parent),
    decreases entries.len(),
{
    if entries.len() > 0 {
        lemma_hand_rows(entries.drop_last(), depth, closed, parent);
        lemma_hand_has(closed, entries.last().room);
    }
}

proof fn lemma_hand_walk(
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
        spec_hand_walk(steps, pending, waiting, plain, kids, closed) == spec_walk(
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
            let held = spec_split(waiting, spaces, row.room, true);
            lemma_split_len(waiting, spaces, row.room);
            lemma_hand_split(plain, spaces, kids, row.room, true);
            lemma_hand_split(waiting, spaces, kids, row.room, true);
            lemma_hand_split(waiting, spaces, kids, row.room, false);
            lemma_hand_rows(spec_split(plain, spaces, row.room, true), depth, closed, parent);
            lemma_hand_rows(held, depth, closed, parent);
            lemma_hand_walk(
                left,
                spec_rows(held, depth, closed, parent) + rest,
                spec_split(waiting, spaces, row.room, false),
                plain,
                spaces,
                kids,
                closed,
            );
        } else {
            lemma_hand_walk(left, rest, waiting, plain, spaces, kids, closed);
        }
    }
}

pub(crate) proof fn lemma_tree_by_hand(
    root: Option<u64>,
    top: Seq<TreeRoom>,
    rooms: Seq<TreeRoom>,
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    closed: Seq<u64>,
)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_tree(root, top, rooms, kids, closed) == spec_tree_rows(
            root,
            top,
            rooms,
            spaces,
            closed,
        ),
{
    let taken = spec_root_taken(root);
    lemma_hand_keys(top, taken);
    lemma_hand_fresh(top, taken, false);
    lemma_hand_fresh(top, taken, true);
    let placed = spec_hand_keys(top, taken);
    lemma_hand_fresh(rooms, placed, true);
    lemma_hand_fresh(rooms, taken, false);
    lemma_hand_rows(spec_of_kind(spec_fresh(top, taken), false), 0, closed, None);
    lemma_hand_rows(spec_of_kind(spec_fresh(top, taken), true), 0, closed, None);
    lemma_fresh_len(top, taken, true);
    lemma_fresh_len(rooms, placed, true);
    lemma_hand_walk(
        top.len() + rooms.len(),
        spec_first_spaces(root, top, closed),
        spec_first_waiting(root, top, rooms),
        spec_account_plain(root, rooms),
        spaces,
        kids,
        closed,
    );
}

pub(crate) proof fn lemma_fresh_len(entries: Seq<TreeRoom>, taken: Seq<u64>, space: bool)
    ensures
        spec_of_kind(spec_fresh(entries, taken), space).len() <= entries.len(),
{
    lemma_kinds_len(entries, taken, taken);
}

/// A row in values.
pub(crate) open spec fn spec_case(
    room: u64,
    space: bool,
    depth: usize,
    open: bool,
    parent: Option<u64>,
) -> TreeRow {
    TreeRow { room, space, depth, open, parent }
}

/// The children lists of `lemma_rt_cases_folds`.
spec fn spec_folds_kids() -> Seq<(u64, Seq<u64>)> {
    seq![(1, seq![10, 2, 20]), (10, seq![2, 4, 30, 1, 9]), (30, seq![10, 3]), (20, seq![3, 4])]
}

/// The tab of `lemma_rt_cases_folds`.
spec fn spec_folds_top() -> Seq<TreeRoom> {
    seq![spec_a_space(10), spec_a_room(2), spec_a_space(20), spec_a_space(1), spec_a_room(2)]
}

/// The rooms of `lemma_rt_cases_folds`.
spec fn spec_folds_rooms() -> Seq<TreeRoom> {
    seq![
        spec_a_room(3),
        spec_a_space(10),
        spec_a_room(4),
        spec_a_room(2),
        spec_a_space(20),
        spec_a_space(30),
        spec_a_space(1),
    ]
}

/// The children lists of `lemma_rt_cases_own_children_and_cycles`.
spec fn spec_cycle_kids() -> Seq<(u64, Seq<u64>)> {
    seq![(10, seq![20, 30]), (20, seq![30, 5, 20, 10]), (30, seq![6])]
}

/// The rooms of `lemma_rt_cases_own_children_and_cycles`.
spec fn spec_cycle_rooms() -> Seq<TreeRoom> {
    seq![spec_a_space(20), spec_a_room(6), spec_a_space(30), spec_a_room(5), spec_a_space(10)]
}

/// The children lists of `lemma_rt_cases_shared_subspace`.
spec fn spec_shared_kids() -> Seq<(u64, Seq<u64>)> {
    seq![(10, seq![30, 2]), (20, seq![30, 2]), (30, seq![40, 5]), (40, seq![6, 5])]
}

/// The rooms of `lemma_rt_cases_shared_subspace`.
spec fn spec_shared_rooms() -> Seq<TreeRoom> {
    seq![
        spec_a_room(2),
        spec_a_space(10),
        spec_a_space(20),
        spec_a_space(30),
        spec_a_space(40),
        spec_a_room(5),
        spec_a_room(6),
    ]
}

spec fn spec_hand_open(rows: Seq<TreeRow>, space: u64) -> bool
    decreases rows.len(),
{
    rows.len() > 0 && ((rows.last().open && rows.last().room == space) || spec_hand_open(
        rows.drop_last(),
        space,
    ))
}

spec fn spec_hand_open_children(kids: Seq<(u64, Seq<u64>)>, rows: Seq<TreeRow>) -> nat
    decreases kids.len(),
{
    if kids.len() == 0 {
        0
    } else if spec_hand_open(rows, kids.last().0) {
        spec_hand_open_children(kids.drop_last(), rows) + kids.last().1.len()
    } else {
        spec_hand_open_children(kids.drop_last(), rows)
    }
}

proof fn lemma_hand_open(rows: Seq<TreeRow>, space: u64)
    ensures
        spec_hand_open(rows, space) == spec_shown_open(rows, space),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let fewer = rows.drop_last();
        lemma_hand_open(fewer, space);
        if spec_shown_open(rows, space) {
            let a = choose|a: int|
                0 <= a < rows.len() && (#[trigger] rows[a]).open && rows[a].room == space;
            if a < fewer.len() {
                assert(fewer[a] == rows[a]);
            }
        }
        if spec_shown_open(fewer, space) {
            let a = choose|a: int|
                0 <= a < fewer.len() && (#[trigger] fewer[a]).open && fewer[a].room == space;
        }
    }
}

proof fn lemma_hand_open_children(
    spaces: Seq<SpaceChildren>,
    kids: Seq<(u64, Seq<u64>)>,
    rows: Seq<TreeRow>,
)
    requires
        spec_same_kids(spaces, kids),
    ensures
        spec_hand_open_children(kids, rows) == spec_open_children(spaces, rows),
    decreases kids.len(),
{
    if kids.len() > 0 {
        let fewer = spaces.drop_last();
        lemma_hand_open_children(fewer, kids.drop_last(), rows);
        lemma_hand_open(rows, kids.last().0);
    }
}

/// A space holds what a child of it holds.
proof fn lemma_holds_through(spaces: Seq<SpaceChildren>, space: u64, between: u64, room: u64)
    requires
        spec_child(spaces, space, between),
        between == room || spec_holds(spaces, between, room),
        space != room,
    ensures
        spec_holds(spaces, space, room),
{
    lemma_rt8_holding_goes_through_children(spaces, space, room);
}

/// What the spaces of `lemma_rt_cases_reveal` hold.
proof fn lemma_reveal_cases_hold(spaces: Seq<SpaceChildren>)
    requires
        spaces.len() == 4,
        spaces[0].space == 1 && spaces[0].children@ == seq![10u64, 2, 20],
        spaces[1].space == 10 && spaces[1].children@ == seq![2u64, 4, 30, 1, 9],
        spaces[2].space == 30 && spaces[2].children@ == seq![10u64, 3],
        spaces[3].space == 20 && spaces[3].children@ == seq![3u64, 4],
    ensures
        spec_holds(spaces, 30, 3) && spec_holds(spaces, 20, 3) && spec_holds(spaces, 10, 3),
        spec_holds(spaces, 1, 3) && spec_holds(spaces, 1, 9) && spec_holds(spaces, 1, 10),
        spec_holds(spaces, 10, 30) && !spec_holds(spaces, 30, 30),
        !spec_holds(spaces, 20, 9) && !spec_holds(spaces, 20, 30) && !spec_holds(spaces, 40, 3),
        forall|space: u64| !#[trigger] spec_holds(spaces, space, 7),
{
    lemma_holds_through(spaces, 30, 3, 3);
    lemma_holds_through(spaces, 20, 3, 3);
    lemma_holds_through(spaces, 10, 30, 3);
    lemma_holds_through(spaces, 1, 10, 3);
    lemma_holds_through(spaces, 10, 9, 9);
    lemma_holds_through(spaces, 1, 10, 9);
    lemma_holds_through(spaces, 1, 10, 10);
    lemma_holds_through(spaces, 10, 30, 30);
    assert forall|space: u64, room: u64|
        space == 20 && (room == 9 || room == 30) || space == 40 && room == 3 || room
            == 7 implies !#[trigger] spec_holds(spaces, space, room) by {
        if spec_holds(spaces, space, room) {
            let chain = choose|chain: Seq<u64>| #[trigger]
                spec_chain(spaces, chain) && chain.first() == space && chain.last() == room;
            let last = chain.len() - 2;
            assert(spec_child(spaces, chain[last], chain[last + 1]));
            if chain.len() > 2 {
                let next = 1int;
                assert(spec_child(spaces, chain[next], chain[next + 1]));
            }
        }
    }
}

} // verus!
