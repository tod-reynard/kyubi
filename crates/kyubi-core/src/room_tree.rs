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
use crate::room_list::Tab;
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
closed spec fn spec_fresh(entries: Seq<TreeRoom>, taken: Seq<u64>) -> Seq<TreeRoom>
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
closed spec fn spec_split(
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
closed spec fn spec_of_kind(entries: Seq<TreeRoom>, space: bool) -> Seq<TreeRoom>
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
closed spec fn spec_rows(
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
closed spec fn spec_walk(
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
closed spec fn spec_root_taken(root: Option<u64>) -> Seq<u64> {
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
/// the pinned tab when none does.
pub closed spec fn spec_first_tab(tabs: Seq<u64>, room: u64, spaces: Seq<SpaceChildren>) -> Tab
    decreases tabs.len(),
{
    if tabs.len() == 0 {
        Tab::Outside
    } else if spec_holds(spaces, tabs.first(), room) {
        Tab::Space(tabs.first())
    } else {
        spec_first_tab(tabs.drop_first(), room, spaces)
    }
}

/// RT-8. The tab that shows a room: the room's own when it is the space of a
/// tab; otherwise the one browsed when its space holds the room, and else
/// the first that does.
pub closed spec fn spec_reveal_tab(
    browsed: Tab,
    tabs: Seq<u64>,
    room: u64,
    spaces: Seq<SpaceChildren>,
) -> Tab {
    if tabs.contains(room) {
        Tab::Space(room)
    } else {
        match browsed {
            Tab::Space(space) if spec_holds(spaces, space, room) => browsed,
            _ => spec_first_tab(tabs, room, spaces),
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
/// the browsed top-level space, and `None` on the pinned tab; `top` holds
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
    // A stub (D71): the verus-prover writes the body. It draws no row, which
    // the contract refuses for any tab with an entry.
    let _ = (root, top, rooms, spaces, closed);
    Vec::new()
}

/// Decides which tab shows `room`, for the action that shows the focused
/// panel's room in the navigator. `browsed` is the tab browsed, `tabs` the
/// account's top-level spaces in the order of their tabs, and `spaces` the
/// direct children of each joined space.
///
/// `tabs` must be the strip the navigator holds, the spaces it draws tabs
/// for (`room_list::strip_after`, RL-20), and not the account's own list,
/// which is empty while the SDK replaces it: for an empty list the answer is
/// the pinned tab, or the tab browsed.
///
/// RT-8: a room that is itself the space of one of `tabs` is shown by that
/// tab. Otherwise the space browsed stays browsed when it holds the room,
/// through any number of subspaces; else the answer is the first of `tabs`
/// that holds it, and the pinned tab when none does. A space does not hold
/// itself. RT-12: the function has no precondition, ends on a space graph
/// with cycles and never panics.
pub fn reveal_tab(browsed: Tab, tabs: &[u64], room: u64, spaces: &[SpaceChildren]) -> (tab: Tab)
    ensures
        tab == spec_reveal_tab(browsed, tabs@, room, spaces@),
        // RT-8. A room that is a tab's own space is shown by that tab.
        (exists|t: int| 0 <= t < tabs@.len() && #[trigger] tabs@[t] == room) ==> tab == Tab::Space(
            room,
        ),
        // RT-8. Any other leaves the browsed space where it holds the room.
        (forall|t: int| 0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room) ==> (
        browsed matches Tab::Space(space) ==> (spec_holds(spaces@, space, room) ==> tab
            == browsed)),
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
        // RT-8. The pinned tab only when no tab's space is or holds the room.
        tab is Outside ==> forall|t: int|
            0 <= t < tabs@.len() ==> #[trigger] tabs@[t] != room && !spec_holds(
                spaces@,
                tabs@[t],
                room,
            ),
{
    // A stub (D71): the verus-prover writes the body. It names the pinned
    // tab, which the contract refuses for a room a space holds.
    let _ = (browsed, tabs, room, spaces);
    Tab::Outside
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
    // A stub (D71): the verus-prover writes the body. It opens every space,
    // which the contract refuses for a fold that does not hide the room.
    let _ = (closed, room, spaces);
    Vec::new()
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
    // A stub (D71): the verus-prover writes the body. It sees no panel,
    // which the contract refuses for a key that has one.
    let _ = (panels, key);
    Presence::None
}

/// Every entry of a list is on one side of a split.
proof fn lemma_split_len(waiting: Seq<TreeRoom>, spaces: Seq<SpaceChildren>, space: u64)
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
}

/// RT-2 and RT-12, in values: a space's own child stays its child. Space 10
/// holds the spaces 20 and 30; 20 holds 30 too, room 5, itself and 10; 30
/// holds room 6. With nothing folded 30 stands beside 20 and not under it,
/// so folding 20 does not move it; and the cycles add no row. On the pinned
/// tab the rows are the tab's rooms.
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
}

/// RT-8 and RT-9, in values, for the spaces of `lemma_rt_cases_folds`, where
/// the account's tabs are the spaces 20, 1 and 40. Room 3 is in 20 and in
/// 30, which is in 10, which is in 1.
///
/// - Browsing 1, the tab stays 1, though 20 comes first; browsing 40 or the
///   pinned tab, it is 20, the first that holds the room.
/// - Room 9 is on the tab 1 alone, and room 7, in no space, on the pinned
///   tab.
/// - A browsed space that is no longer a tab stays while it holds the room.
/// - Room 20 is a tab's own space: its tab shows it, also while browsing 1,
///   which holds it. Room 10 is a space and no tab, so 1, which holds it,
///   stays.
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
            &&& spec_reveal_tab(Tab::Space(1), tabs, 3, spaces) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(40), tabs, 3, spaces) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Outside, tabs, 3, spaces) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Space(20), tabs, 9, spaces) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 7, spaces) == Tab::Outside
            &&& spec_reveal_tab(Tab::Space(10), tabs, 3, spaces) == Tab::Space(10)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 20, spaces) == Tab::Space(20)
            &&& spec_reveal_tab(Tab::Outside, tabs, 1, spaces) == Tab::Space(1)
            &&& spec_reveal_tab(Tab::Space(1), tabs, 10, spaces) == Tab::Space(1)
            &&& spec_opened_for(seq![40u64, 10, 20, 30], 3, spaces) =~= seq![40u64]
            &&& spec_opened_for(seq![30u64, 10, 20], 30, spaces) =~= seq![30u64, 20]
            &&& spec_opened_for(seq![30u64, 10, 20], 7, spaces) =~= seq![30u64, 10, 20]
        }),
{
}

/// RT-10. A room that is shown has a row, on a space's tab. `root` is the
/// space whose tab RT-8 names for the room, and the folds are those RT-9
/// leaves. The lists agree with each other: the tab lists every child of its
/// space that the account's rooms hold, and a space with a children list is
/// one of the account's rooms, listed as a space. Then the tree of that tab,
/// with those folds, has a row for the room. A room that is itself the space
/// of the tab has none (RT-4): the tab shows it.
///
/// The pinned tab is not covered. RT-8 names it when no tab's space holds
/// the room, but what the tab lists, `top`, is component 14's answer (RL-11)
/// from lists of its own: the rooms that are no space and that no space's
/// list holds. The two agree only when the caller's `spaces` is the SDK's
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
)
    requires
        rooms.len() <= usize::MAX,
        spec_reveal_tab(browsed, tabs, room, spaces) == Tab::Space(root),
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
}

} // verus!
