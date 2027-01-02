// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Selection moves in the navigator's lists: where the selection of the
//! account rail, the space tabs or the room tree goes on one step (D38).
//!
//! Properties NV-1 to NV-5, *Account markers and selection moves*, of
//! [verification.md](../../../docs/verification.md). The shell keeps a list's
//! selection as an index counting from 0, or `None`, passes it with the list's
//! length and a [`Step`], calls [`move_selection`] and stores the answer. The
//! answer is always an item of the list, so a selection the list has outgrown
//! comes back in range.
//!
//! Properties NV-6 and NV-7 (specified 2026-12-18): which row of the room tree
//! is the n-th room, for the `kyubi` preset's `alt-1` to `alt-9` (D104, D105).
//! The shell passes, for each row the navigator draws from the top, whether it
//! is a space, calls [`nth_room`] and opens the row it answers as the
//! navigator's preview (D99). Space rows are not counted
//! ([Q344](../../../docs/open-questions.md#for-the-user), answered 2026-12-18).
//!
//! Properties NV-8 and NV-9 (specified 2026-12-25): the row of an entry of the
//! tree once the list, the folds or the order changed. [`row_of`] is a room's
//! row, and [`kept_row`] the row the selection goes to, so that it stays on the
//! entry it was on (D824).
//!
//! Properties NV-10 to NV-13 (specified 2026-12-25): whether the navigator
//! shows the open room by itself, with `interface.navigator.follow_open_room`
//! on (D453). Property NV-14 (specified 2027-01-01): it shows the room again
//! when the focus comes back to it (D1321).
//! The shell calls [`follow`] in every frame and carries out its answer.
use vstd::prelude::*;

verus! {

/// NV-4. A selection brought into a list of `len` items without moving it: an
/// index the list holds stays, an index past the end becomes the last item,
/// and no selection becomes the first item. An empty list has no selection.
pub closed spec fn spec_clamp_selection(current: Option<u32>, len: u32) -> Option<u32> {
    if len == 0 {
        None
    } else {
        match current {
            None => Some(0),
            Some(c) => if c < len {
                Some(c)
            } else {
                Some((len - 1) as u32)
            },
        }
    }
}

/// NV-1 to NV-5. Where the selection of a list of `len` items goes on `step`.
/// An empty list has no selection. Otherwise `First` and `Last` go to the
/// ends; `Next` and `Prev` move by one, stop at the ends and enter an
/// unselected list at its first and last item; and `To(i)` goes to `i` if the
/// list holds it and otherwise keeps the selection, brought into range. A
/// selection past the end goes to the last item on `Next` and on `Prev`.
pub closed spec fn spec_move_selection(current: Option<u32>, len: u32, step: Step) -> Option<u32> {
    if len == 0 {
        None
    } else {
        let last = (len - 1) as u32;
        match step {
            Step::First => Some(0),
            Step::Last => Some(last),
            Step::Next => match current {
                None => Some(0),
                Some(c) => if c < last {
                    Some((c + 1) as u32)
                } else {
                    Some(last)
                },
            },
            Step::Prev => match current {
                None => Some(last),
                Some(c) => if c == 0 {
                    Some(0)
                } else if c <= last {
                    Some((c - 1) as u32)
                } else {
                    Some(last)
                },
            },
            Step::To(i) => if i < len {
                Some(i)
            } else {
                spec_clamp_selection(current, len)
            },
        }
    }
}

/// One move of a list's selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// To the next item.
    Next,
    /// To the previous item.
    Prev,
    /// To the first item.
    First,
    /// To the last item.
    Last,
    /// To the item at this index, counting from 0.
    To(u32),
}

/// Decides where the selection of a list of `len` items goes on `step`.
/// `current` is the selection before the step, an index counting from 0, or
/// `None` for no selection.
///
/// NV-1: the answer is `None` exactly when the list is empty, and otherwise an
/// index below `len`. NV-2: `Next` and `Prev` move by one and stop at the
/// ends, without wrapping. NV-3: `First` and `Last` go to the ends. NV-4:
/// `To(i)` goes to `i` when the list holds it, and otherwise keeps the
/// selection, brought into range. NV-5: from no selection, `Next` gives the
/// first item and `Prev` the last. The function has no precondition and never
/// panics.
pub fn move_selection(current: Option<u32>, len: u32, step: Step) -> (r: Option<u32>)
    ensures
        r == spec_move_selection(current, len, step),
        // NV-1. No selection exactly in an empty list, and never one outside
        // the list.
        r is None <==> len == 0,
        r matches Some(i) ==> i < len,
        // NV-2. From an item, `Next` is one item on and `Prev` one item back.
        // The last item stays under `Next` and the first under `Prev`, so
        // neither wraps. A selection past the end goes to the last item.
        current matches Some(c) ==> {
            &&& step is Next && c + 1 < len ==> r == Some((c + 1) as u32)
            &&& step is Next && c + 1 == len ==> r == Some(c)
            &&& step is Prev && 0 < c < len ==> r == Some((c - 1) as u32)
            &&& step is Prev && c == 0 && len > 0 ==> r == Some(c)
            &&& (step is Next || step is Prev) && 0 < len <= c ==> r == Some((len - 1) as u32)
        },
        // NV-3. The ends.
        step is First && len > 0 ==> r == Some(0u32),
        step is Last && len > 0 ==> r == Some((len - 1) as u32),
        // NV-4. `To(t)` goes to `t` when the list holds it. Otherwise the
        // selection is kept, brought into range: an item of the list stays, an
        // index past the end becomes the last item, and no selection becomes
        // the first item.
        step matches Step::To(t) ==> {
            &&& t < len ==> r == Some(t)
            &&& t >= len ==> r == spec_clamp_selection(current, len)
            &&& t >= len ==> (current matches Some(c) ==> {
                &&& c < len ==> r == Some(c)
                &&& 0 < len <= c ==> r == Some((len - 1) as u32)
            })
            &&& t >= len && current is None && len > 0 ==> r == Some(0u32)
        },
        // NV-5. From no selection.
        current is None && len > 0 ==> {
            &&& step is Next ==> r == Some(0u32)
            &&& step is Prev ==> r == Some((len - 1) as u32)
        },
{
    if len == 0 {
        return None;
    }
    let last = len - 1;
    match step {
        Step::First => Some(0),
        Step::Last => Some(last),
        Step::Next => match current {
            None => Some(0),
            Some(c) => if c < last {
                Some(c + 1)
            } else {
                Some(last)
            },
        },
        Step::Prev => match current {
            None => Some(last),
            Some(c) => if c == 0 {
                Some(0)
            } else if c <= last {
                Some(c - 1)
            } else {
                Some(last)
            },
        },
        Step::To(i) => if i < len {
            Some(i)
        } else {
            match current {
                None => Some(0),
                Some(c) => if c < len {
                    Some(c)
                } else {
                    Some(last)
                },
            }
        },
    }
}

/// NV-1. The selection after a step is `None` exactly when the list is empty,
/// and otherwise an index below `len`, whatever the selection before and
/// whatever the step.
pub proof fn lemma_nv1_selection_exactly_in_a_nonempty_list(
    current: Option<u32>,
    len: u32,
    step: Step,
)
    ensures
        spec_move_selection(current, len, step) is None <==> len == 0,
        spec_move_selection(current, len, step) matches Some(i) ==> i < len,
{
}

/// NV-2. From an item of the list, `Next` and `Prev` move by one and stop at
/// the ends: the last item stays under `Next` and the first under `Prev`, so
/// neither wraps to the other end.
pub proof fn lemma_nv2_next_and_prev_move_by_one_and_clamp(c: u32, len: u32)
    requires
        c < len,
    ensures
        spec_move_selection(Some(c), len, Step::Next) == Some(
            if c + 1 < len {
                (c + 1) as u32
            } else {
                c
            },
        ),
        spec_move_selection(Some(c), len, Step::Prev) == Some(
            if c > 0 {
                (c - 1) as u32
            } else {
                c
            },
        ),
{
}

/// NV-2. A selection past the end of a list that has an item goes to the last
/// item, on `Next` and on `Prev` alike.
pub proof fn lemma_nv2_past_the_end_goes_to_the_last_item(c: u32, len: u32)
    requires
        0 < len <= c,
    ensures
        spec_move_selection(Some(c), len, Step::Next) == Some((len - 1) as u32),
        spec_move_selection(Some(c), len, Step::Prev) == Some((len - 1) as u32),
{
}

/// NV-3. In a list that has an item, `First` gives the first item and `Last`
/// the last, whatever the selection before.
pub proof fn lemma_nv3_first_and_last_go_to_the_ends(current: Option<u32>, len: u32)
    requires
        len > 0,
    ensures
        spec_move_selection(current, len, Step::First) == Some(0u32),
        spec_move_selection(current, len, Step::Last) == Some((len - 1) as u32),
{
}

/// NV-4. `To(i)` goes to `i` when the list holds it, whatever the selection
/// before, and otherwise gives the selection brought into range.
pub proof fn lemma_nv4_to_goes_there_or_keeps_the_selection(current: Option<u32>, len: u32, i: u32)
    ensures
        i < len ==> spec_move_selection(current, len, Step::To(i)) == Some(i),
        i >= len ==> spec_move_selection(current, len, Step::To(i)) == spec_clamp_selection(
            current,
            len,
        ),
{
}

/// NV-4. What "brought into range" means: an item of the list is unchanged, an
/// index past the end becomes the last item, no selection becomes the first
/// item, and an empty list has none.
pub proof fn lemma_nv4_clamp_keeps_an_item_and_fills_a_gap(current: Option<u32>, len: u32)
    ensures
        len == 0 ==> spec_clamp_selection(current, len) is None,
        len > 0 ==> (current matches Some(c) ==> (c < len ==> spec_clamp_selection(current, len)
            == current)),
        len > 0 ==> (current matches Some(c) ==> (c >= len ==> spec_clamp_selection(current, len)
            == Some((len - 1) as u32))),
        len > 0 && current is None ==> spec_clamp_selection(current, len) == Some(0u32),
{
}

/// NV-5. From no selection, in a list that has an item, `Next` gives the first
/// item and `Prev` the last.
pub proof fn lemma_nv5_from_no_selection_next_and_prev_enter_at_the_ends(len: u32)
    requires
        len > 0,
    ensures
        spec_move_selection(None, len, Step::Next) == Some(0u32),
        spec_move_selection(None, len, Step::Prev) == Some((len - 1) as u32),
{
}

/// NV-6, NV-7. How many of `spaces` are rooms: the rows that are not a
/// space, counted from the last row up.
pub closed spec fn spec_room_rows(spaces: Seq<bool>) -> nat
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        0
    } else {
        spec_room_rows(spaces.drop_last()) + if spaces.last() {
            0nat
        } else {
            1nat
        }
    }
}

/// NV-6, NV-7. The row of the `nth` room among drawn rows, read from the top:
/// `spaces[i]` says whether row `i` is a space. Rooms count from 1 and rows
/// from 0, and a space row is passed over without being counted. There is no
/// such row when `nth` is 0 or when the rows run out first.
pub closed spec fn spec_nth_room(spaces: Seq<bool>, nth: nat) -> Option<int>
    decreases spaces.len(),
{
    if nth == 0 || spaces.len() == 0 {
        None
    } else if !spaces[0] && nth == 1 {
        Some(0)
    } else {
        match spec_nth_room(
            spaces.drop_first(),
            if spaces[0] {
                nth
            } else {
                (nth - 1) as nat
            },
        ) {
            Some(i) => Some(i + 1),
            None => None,
        }
    }
}

/// Decides which drawn row of the room tree is the `nth` room, for the
/// `kyubi` preset's `alt-1` to `alt-9` (D104). `spaces` holds, for each row
/// the navigator draws, from the top, whether it is a space (a subspace's
/// row); `nth` counts rooms from 1. The answer is the index of that row,
/// counting from 0, or `None`.
///
/// NV-6: an answer is a row of the list, a room's row, with exactly
/// `nth - 1` room rows above it; space rows are not counted, and a room drawn
/// under two subspaces counts once for each of its rows. NV-7: there is no
/// answer exactly when `nth` is 0 or fewer than `nth` rows are rooms. The
/// function has no precondition and never panics.
pub fn nth_room(spaces: &[bool], nth: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => spec_nth_room(spaces@, nth as nat) == Some(i as int),
            None => spec_nth_room(spaces@, nth as nat) is None,
        },
        // NV-6, counted the other way: the answer is a room row of the list,
        // and exactly `nth - 1` of the rows above it are rooms.
        r matches Some(i) ==> {
            &&& i < spaces@.len()
            &&& !spaces@[i as int]
            &&& spec_room_rows(spaces@.subrange(0, i as int)) + 1 == nth
        },
        // NV-7. No answer exactly when no room is asked for, or the list has
        // fewer room rows than the one asked for.
        r is None <==> (nth == 0 || spec_room_rows(spaces@) < nth),
        // NV-6 in literal terms. The first room is the first row that is not
        // a space.
        nth == 1 ==> (r matches Some(i) ==> forall|j: int| 0 <= j < i ==> spaces@[j]),
        // Rows that are all rooms: the `nth` room is row `nth - 1`.
        (forall|j: int| 0 <= j < spaces@.len() ==> !spaces@[j]) && 1 <= nth <= spaces@.len() ==> r
            == Some((nth - 1) as usize),
        // NV-7 in literal terms. Rows that are all spaces hold no room.
        (forall|j: int| 0 <= j < spaces@.len() ==> spaces@[j]) ==> r is None,
{
    if nth == 0 {
        return None;
    }
    let mut i: usize = 0;
    // The room rows above row `i`.
    let mut seen: usize = 0;
    proof {
        assert(spaces@.subrange(0, spaces@.len() as int) =~= spaces@);
    }
    while i < spaces.len()
        invariant
            0 <= i <= spaces@.len(),
            0 <= seen < nth,
            // The walk from the top over the rows left gives the answer,
            // moved down by the rows passed.
            match spec_nth_room(
                spaces@.subrange(i as int, spaces@.len() as int),
                (nth - seen) as nat,
            ) {
                Some(k) => spec_nth_room(spaces@, nth as nat) == Some(k + i),
                None => spec_nth_room(spaces@, nth as nat) is None,
            },
            seen == 0 ==> forall|j: int| 0 <= j < i ==> spaces@[j],
            (forall|j: int| 0 <= j < spaces@.len() ==> !spaces@[j]) ==> seen == i,
        decreases spaces.len() - i,
    {
        let ghost rest = spaces@.subrange(i as int, spaces@.len() as int);
        proof {
            assert(rest[0] == spaces@[i as int]);
            assert(rest.drop_first() =~= spaces@.subrange(i + 1, spaces@.len() as int));
        }
        if !spaces[i] {
            if seen + 1 == nth {
                proof {
                    lemma_nv6_nv7_the_walk_counts_room_rows(spaces@, nth as nat);
                }
                return Some(i);
            }
            seen += 1;
        }
        i += 1;
    }
    proof {
        assert(spaces@.subrange(i as int, spaces@.len() as int).len() == 0);
        lemma_nv6_nv7_the_walk_counts_room_rows(spaces@, nth as nat);
    }
    None
}

/// The count of room rows, read from the first row down: the first row is a
/// room or not, and the rows below it are counted the same way.
proof fn lemma_room_rows_front(spaces: Seq<bool>)
    requires
        spaces.len() > 0,
    ensures
        spec_room_rows(spaces) == (if spaces[0] {
            0nat
        } else {
            1nat
        }) + spec_room_rows(spaces.drop_first()),
    decreases spaces.len(),
{
    if spaces.len() > 1 {
        let front = spaces.drop_last();
        lemma_room_rows_front(front);
        assert(front.drop_first() =~= spaces.drop_first().drop_last());
        assert(spaces.drop_first().last() == spaces.last());
    } else {
        assert(spaces.drop_last().len() == 0);
        assert(spec_room_rows(spaces.drop_last()) == 0);
        assert(spaces.drop_first().len() == 0);
        assert(spec_room_rows(spaces.drop_first()) == 0);
    }
}

/// NV-6, NV-7. The walk from the top and the count from the bottom agree: the
/// walk answers a room row with `nth - 1` room rows above it, and answers
/// none exactly when `nth` is 0 or the rows hold fewer than `nth` rooms.
pub proof fn lemma_nv6_nv7_the_walk_counts_room_rows(spaces: Seq<bool>, nth: nat)
    ensures
        spec_nth_room(spaces, nth) matches Some(i) ==> {
            &&& 0 <= i < spaces.len()
            &&& !spaces[i]
            &&& spec_room_rows(spaces.subrange(0, i)) + 1 == nth
        },
        spec_nth_room(spaces, nth) is None <==> (nth == 0 || spec_room_rows(spaces) < nth),
    decreases spaces.len(),
{
    if nth == 0 {
    } else if spaces.len() == 0 {
    } else {
        lemma_room_rows_front(spaces);
        if !spaces[0] && nth == 1 {
            assert(spaces.subrange(0, 0).len() == 0);
            assert(spec_room_rows(spaces.subrange(0, 0)) == 0);
        } else {
            let rest = spaces.drop_first();
            let n = if spaces[0] {
                nth
            } else {
                (nth - 1) as nat
            };
            lemma_nv6_nv7_the_walk_counts_room_rows(rest, n);
            match spec_nth_room(rest, n) {
                Some(k) => {
                    let above = spaces.subrange(0, k + 1);
                    lemma_room_rows_front(above);
                    assert(above.drop_first() =~= rest.subrange(0, k));
                    assert(rest[k] == spaces[k + 1]);
                },
                None => {},
            }
        }
    }
}

/// NV-6, NV-7 in values. The rows: a space, a room, a space, a room, a room
/// (a room in two open subspaces is drawn this way, once under each). The
/// first room is row 1, the second row 3 and the third row 4; there is no
/// fourth, and no room 0. A list with no rows, and a list of spaces alone,
/// hold no first room.
pub proof fn lemma_nv6_nv7_worked_examples()
    ensures
        spec_nth_room(seq![true, false, true, false, false], 0) is None,
        spec_nth_room(seq![true, false, true, false, false], 1) == Some(1int),
        spec_nth_room(seq![true, false, true, false, false], 2) == Some(3int),
        spec_nth_room(seq![true, false, true, false, false], 3) == Some(4int),
        spec_nth_room(seq![true, false, true, false, false], 4) is None,
        spec_nth_room(Seq::<bool>::empty(), 1) is None,
        spec_nth_room(seq![true, true], 1) is None,
        spec_nth_room(seq![false, false], 2) == Some(1int),
{
    reveal_with_fuel(spec_nth_room, 6);
}

/// An entry of the room tree: a room or space, by its key, and the subspace
/// its row stands under, if any. A room in two open subspaces has a row, and
/// so an entry, under each (D38).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    /// The key of the room or space.
    pub room: u64,
    /// The key of the subspace its row stands under.
    pub under: Option<u64>,
}

/// A room as an account sees it: the account's place on the rail and the
/// room's key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OpenRoom {
    /// The account.
    pub account: u64,
    /// The key of the room.
    pub room: u64,
}

/// How the open room's row stood before the list changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Before {
    /// Whether the selection was on the room.
    pub selected: bool,
    /// Whether the selected row was in sight.
    pub in_sight: bool,
}

/// What the navigator does to show the open room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Follow {
    /// Nothing.
    Stay,
    /// Select this row of the tree it shows, and scroll until it is in sight.
    Select(usize),
    /// Browse the account and a tab that has the room, unfold what the room
    /// stands under, and select it there (RT-8 to RT-10).
    Browse,
}

/// NV-8, NV-9. How many rows apart two places of a list are.
pub open spec fn spec_apart(a: int, b: int) -> int {
    if a < b {
        b - a
    } else {
        a - b
    }
}

/// NV-8, NV-9. Row `i` is, of the rows `hit` holds for, the one nearest to
/// the place `at`, and the upper one of two as near.
pub open spec fn spec_nearest(
    rows: Seq<Entry>,
    hit: spec_fn(Entry) -> bool,
    at: int,
    i: int,
) -> bool {
    &&& 0 <= i < rows.len()
    &&& hit(rows[i])
    &&& forall|j: int|
        #![trigger rows[j]]
        0 <= j < rows.len() && hit(rows[j]) ==> spec_apart(i, at) < spec_apart(j, at) || (
        spec_apart(i, at) == spec_apart(j, at) && i <= j)
}

/// NV-9. Where the selection goes that was on `was`, at the place `at`: `r`
/// is the row of the same entry; else the room's row under another subspace,
/// the nearest; else the row now at that place, or the last one. A list with
/// no rows has none.
pub open spec fn spec_kept(rows: Seq<Entry>, was: Entry, at: int, r: Option<usize>) -> bool {
    if exists|j: int| 0 <= j < rows.len() && #[trigger] rows[j] == was {
        r matches Some(i) && spec_nearest(rows, |e: Entry| e == was, at, i as int)
    } else if exists|j: int| 0 <= j < rows.len() && (#[trigger] rows[j]).room == was.room {
        r matches Some(i) && spec_nearest(rows, |e: Entry| e.room == was.room, at, i as int)
    } else if rows.len() == 0 {
        r is None
    } else {
        r matches Some(i) && i == if at < rows.len() {
            at
        } else {
            rows.len() - 1
        }
    }
}

/// NV-10 to NV-14. What the navigator does, and the room it counts as shown
/// from then on. NV-10: with the setting off, nothing, and no room counts as
/// shown; with no room open, nothing, and the room shown last stays the one
/// shown while a panel has it. NV-11: while it is not free, nothing, and only
/// the open room can stay shown. NV-12: the open room is shown already:
/// nothing, but where the list changed under its row, selected and in sight.
/// NV-13: another room is open: its row in the tree it shows, or else the tab
/// that has it. NV-14: the focus came back to the open room (`again`): as if
/// it was not shown yet.
pub open spec fn spec_follow(
    on: bool,
    free: bool,
    shown: Option<OpenRoom>,
    held: bool,
    open: Option<OpenRoom>,
    again: bool,
    row: Option<usize>,
    before: Option<Before>,
) -> (Follow, Option<OpenRoom>) {
    if !on {
        (Follow::Stay, None)
    } else if open is None {
        (
            Follow::Stay,
            if held {
                shown
            } else {
                None
            },
        )
    } else if !free {
        (
            Follow::Stay,
            if shown == open && !again {
                open
            } else {
                None
            },
        )
    } else if shown == open && !again {
        (
            match (row, before) {
                (Some(i), Some(b)) => if b.selected && b.in_sight {
                    Follow::Select(i)
                } else {
                    Follow::Stay
                },
                _ => Follow::Stay,
            },
            open,
        )
    } else {
        (
            match row {
                Some(i) => Follow::Select(i),
                None => Follow::Browse,
            },
            open,
        )
    }
}

/// Whether two entries are the same row of the tree.
fn same_entry(a: Entry, b: Entry) -> (r: bool)
    ensures
        r == (a == b),
{
    a.room == b.room && match (a.under, b.under) {
        (Some(x), Some(y)) => x == y,
        (None, None) => true,
        _ => false,
    }
}

/// Whether two views are on the same room, or both on none.
fn same_room(a: Option<OpenRoom>, b: Option<OpenRoom>) -> (r: bool)
    ensures
        r == (a == b),
{
    match (a, b) {
        (Some(x), Some(y)) => x.account == y.account && x.room == y.room,
        (None, None) => true,
        _ => false,
    }
}

/// How many rows apart two places are.
#[expect(clippy::manual_abs_diff, reason = "vstd has no specification of `usize::abs_diff`")]
fn apart(a: usize, b: usize) -> (r: usize)
    ensures
        r == spec_apart(a as int, b as int),
{
    if a < b {
        b - a
    } else {
        a - b
    }
}

/// Which rows [`nearest`] looks for: the entry `was` itself, or any row of
/// its room.
spec fn spec_hit(was: Entry, exact: bool) -> spec_fn(Entry) -> bool {
    |e: Entry|
        if exact {
            e == was
        } else {
            e.room == was.room
        }
}

/// The row nearest to `at` of those the entry `was` has, or its room has.
fn nearest(rows: &[Entry], was: Entry, exact: bool, at: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => spec_nearest(rows@, spec_hit(was, exact), at as int, i as int),
            None => forall|j: int|
                0 <= j < rows@.len() ==> !spec_hit(was, exact)(#[trigger] rows@[j]),
        },
{
    let mut best: Option<usize> = None;
    let mut i: usize = 0;
    while i < rows.len()
        invariant
            0 <= i <= rows@.len(),
            match best {
                Some(b) => spec_nearest(
                    rows@.subrange(0, i as int),
                    spec_hit(was, exact),
                    at as int,
                    b as int,
                ),
                None => forall|j: int| 0 <= j < i ==> !spec_hit(was, exact)(#[trigger] rows@[j]),
            },
        decreases rows.len() - i,
    {
        let row = rows[i];
        let hit = if exact {
            same_entry(row, was)
        } else {
            row.room == was.room
        };
        let ghost seen = rows@.subrange(0, i as int);
        let ghost next = rows@.subrange(0, i + 1);
        proof {
            assert(hit == spec_hit(was, exact)(rows@[i as int]));
            assert(forall|j: int| 0 <= j < i ==> #[trigger] next[j] == seen[j]);
            assert(next[i as int] == rows@[i as int]);
        }
        let closer = match best {
            Some(b) => apart(i, at) < apart(b, at),
            None => true,
        };
        if hit && closer {
            best = Some(i);
        }
        proof {
            assert(forall|j: int| 0 <= j < i ==> #[trigger] next[j] == rows@[j]);
        }
        i += 1;
    }
    proof {
        assert(rows@.subrange(0, rows@.len() as int) =~= rows@);
    }
    best
}

/// The row that shows `room` among the tree's `rows`, from the top: of
/// several, the one nearest to the place `at`, and the upper of two as near.
/// `None` when no row shows it.
///
/// NV-8. The shell passes the selection as `at`, so a room that is selected
/// already keeps its row, whatever other rows it has, and 0 for a tab just
/// browsed, which gives the first. No precondition, no panic.
pub fn row_of(rows: &[Entry], room: u64, at: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => spec_nearest(rows@, |e: Entry| e.room == room, at as int, i as int),
            None => forall|j: int| 0 <= j < rows@.len() ==> (#[trigger] rows@[j]).room != room,
        },
        // NV-8 in literal terms. The row at the place itself wins.
        at < rows@.len() && rows@[at as int].room == room ==> r == Some(at),
        // From the top, the answer is the first of the room's rows.
        at == 0 ==> (r matches Some(i) ==> forall|j: int|
            0 <= j < i ==> (#[trigger] rows@[j]).room != room),
        // From past the end, it is the last of them.
        at >= rows@.len() ==> (r matches Some(i) ==> forall|j: int|
            i < j < rows@.len() ==> (#[trigger] rows@[j]).room != room),
{
    let r = nearest(rows, Entry { room, under: None }, false, at);
    proof {
        if let Some(i) = r {
            assert(forall|j: int|
                #![trigger rows@[j]]
                0 <= j < rows@.len() && rows@[j].room == room ==> spec_hit(
                    Entry { room, under: None },
                    false,
                )(rows@[j]));
        } else {
            assert forall|j: int| 0 <= j < rows@.len() implies (#[trigger] rows@[j]).room
                != room by {
                assert(!spec_hit(Entry { room, under: None }, false)(rows@[j]));
            }
        }
    }
    r
}

/// The row the selection goes to after the tree's rows changed: it was on
/// the entry `was`, at the place `at`, and `rows` are the rows now (D824).
/// `None` exactly when there are none.
///
/// NV-9. The same entry, a room under the same subspace; else the nearest
/// row of that room, under another subspace; else, for a room that left the
/// list, the row now at its place, or the last one. No precondition, no
/// panic.
pub fn kept_row(rows: &[Entry], was: Entry, at: usize) -> (r: Option<usize>)
    ensures
        spec_kept(rows@, was, at as int, r),
        // NV-9 in literal terms. The answer is a row of the list, and there
        // is one wherever the list has a row.
        r is None <==> rows@.len() == 0,
        r matches Some(i) ==> i < rows@.len(),
        // While a row shows the room, the selection is on that room.
        forall|j: int|
            0 <= j < rows@.len() && (#[trigger] rows@[j]).room == was.room ==> r is Some
                && rows@[r->0 as int].room == was.room,
        // While the entry has a row, the selection is on that entry.
        forall|j: int|
            0 <= j < rows@.len() && #[trigger] rows@[j] == was ==> r is Some && rows@[r->0 as int]
                == was,
        // A list that did not change under the selection does not move it.
        at < rows@.len() && rows@[at as int] == was ==> r == Some(at),
{
    let same = nearest(rows, was, true, at);
    if same.is_some() {
        proof {
            let i = same->0 as int;
            assert(spec_hit(was, true)(rows@[i]));
            assert(rows@[i] == was);
            assert(forall|j: int|
                #![trigger rows@[j]]
                0 <= j < rows@.len() && rows@[j] == was ==> spec_hit(was, true)(rows@[j]));
        }
        return same;
    }
    proof {
        assert forall|j: int| 0 <= j < rows@.len() implies #[trigger] rows@[j] != was by {
            assert(!spec_hit(was, true)(rows@[j]));
        }
    }
    let room = nearest(rows, was, false, at);
    if room.is_some() {
        proof {
            let i = room->0 as int;
            assert(spec_hit(was, false)(rows@[i]));
            assert(rows@[i].room == was.room);
            assert(forall|j: int|
                #![trigger rows@[j]]
                0 <= j < rows@.len() && rows@[j].room == was.room ==> spec_hit(was, false)(
                    rows@[j],
                ));
        }
        return room;
    }
    proof {
        assert forall|j: int| 0 <= j < rows@.len() implies (#[trigger] rows@[j]).room
            != was.room by {
            assert(!spec_hit(was, false)(rows@[j]));
        }
    }
    if rows.is_empty() {
        None
    } else if at < rows.len() {
        Some(at)
    } else {
        Some(rows.len() - 1)
    }
}

/// Whether the focus came back to a room's panel, for [`follow`]. `from` is
/// the panel that had the focus at the last call, and `focused` the one that
/// has it now. `browsing` says that this one is the navigator.
///
/// NV-14. Yes when another panel had the focus, and never in the navigator:
/// who goes there wants to look around. No precondition, no panic.
pub fn came_back(browsing: bool, from: Option<u64>, focused: u64) -> (r: bool)
    ensures
        r == (!browsing && from is Some && from->0 != focused),
        // In literal terms.
        browsing ==> !r,
        from is None ==> !r,
        from == Some(focused) ==> !r,
        !browsing && (from matches Some(p) && p != focused) ==> r,
{
    match from {
        Some(panel) => !browsing && panel != focused,
        None => false,
    }
}

/// What the navigator does to show the open room by itself (D453), and the
/// room to pass as `shown` the next time.
///
/// `on` is `interface.navigator.follow_open_room`. `free` says whether the navigator
/// can go to the open room: it is on screen, no text stands in its filter, no
/// form is open in it, and the room's account has told its spaces and lists
/// the room. `shown` is the room it was last taken to, and `held` whether a
/// panel still has that room. `open` is the focused panel's room, and `again`
/// is what [`came_back`] says. `row` is that
/// room's row in the tree the navigator shows, as [`row_of`] answers from the
/// selection once [`kept_row`] has placed it, and `None` also when the tree
/// is another account's. `before` is how the open room stood before a change
/// of the list, and `None` when the list did not change.
///
/// NV-10 to NV-14, as `spec_follow` states them. No precondition, no panic.
#[expect(
    clippy::fn_params_excessive_bools,
    clippy::too_many_arguments,
    reason = "each is one plain fact of the navigator or of the focus"
)]
pub fn follow(
    on: bool,
    free: bool,
    shown: Option<OpenRoom>,
    held: bool,
    open: Option<OpenRoom>,
    again: bool,
    row: Option<usize>,
    before: Option<Before>,
) -> (r: (Follow, Option<OpenRoom>))
    ensures
        r == spec_follow(on, free, shown, held, open, again, row, before),
        // NV-10 in literal terms. Off, it never does anything, and turned on
        // it owes the open room, whatever was open before.
        !on ==> r.0 is Stay && r.1 is None,
        // A view without a room in front of it takes the navigator nowhere,
        // and a room behind that view is not shown again.
        on && open is None ==> r.0 is Stay && (held ==> r.1 == shown) && (!held ==> r.1 is None),
        // NV-11. Nothing moves while it is not free, and a room opened then
        // is owed.
        !free ==> r.0 is Stay,
        !free && open is Some && (shown != open || again) ==> r.1 is None,
        // NV-12. A room it has shown is not shown again while the focus stays
        // where it is: the user may have browsed elsewhere since.
        on && open is Some && shown == open && !again && before is None ==> r.0 is Stay && r.1
            == open,
        // Nor where the user had moved the selection, or scrolled away.
        open is Some && shown == open && !again && (before matches Some(b) ==> !b.selected
            || !b.in_sight) ==> r.0 is Stay,
        // It never leaves the tree it shows while that has a row for the
        // room.
        r.0 is Browse ==> on && free && open is Some && (shown != open || again) && row is None,
        r.0 matches Follow::Select(i) ==> on && free && open is Some && row == Some(i),
        // NV-13. A room opened while it is free is shown.
        on && free && open is Some && shown != open ==> !(r.0 is Stay) && r.1 == open,
        // NV-14. So is one that the focus comes back to, wherever the user
        // browsed meanwhile.
        on && free && open is Some && again ==> !(r.0 is Stay) && r.1 == open,
{
    if !on {
        return (Follow::Stay, None);
    }
    if open.is_none() {
        return (
            Follow::Stay,
            if held {
                shown
            } else {
                None
            },
        );
    }
    let there = same_room(shown, open) && !again;
    if !free {
        return (
            Follow::Stay,
            if there {
                open
            } else {
                None
            },
        );
    }
    if there {
        let along = match before {
            Some(b) => b.selected && b.in_sight,
            None => false,
        };
        return match row {
            Some(i) if along => (Follow::Select(i), open),
            _ => (Follow::Stay, open),
        };
    }
    match row {
        Some(i) => (Follow::Select(i), open),
        None => (Follow::Browse, open),
    }
}

/// NV-10 to NV-14 in values: what a run of calls does. With room 3 of account
/// 0 open and in row 4, the first call selects it, and the next does nothing;
/// where a message moved the row from under the selection it goes along,
/// unless the user had scrolled away. Room 5, which the tree does not list, is
/// browsed to. Opened behind a filter it waits, and is browsed to once the
/// filter is gone. Going from room 3 to 5 and back behind a filter shows room
/// 3 again. Settings in front of room 3 move nothing, and room 3 closed and
/// opened again is shown again. The same room of another account is another
/// room. Back from the navigator, room 3 is selected where it has a row and
/// browsed to where it has none; behind a filter it is owed.
pub proof fn lemma_nv10_to_nv14_worked_examples()
    ensures
        ({
            let a = OpenRoom { account: 0, room: 3 };
            let b = OpenRoom { account: 0, room: 5 };
            let other = OpenRoom { account: 1, room: 3 };
            let seen = Some(Before { selected: true, in_sight: true });
            let away = Some(Before { selected: true, in_sight: false });
            let four = Some(4usize);
            let stay = Follow::Stay;
            let none = None::<OpenRoom>;
            &&& spec_follow(true, true, None, false, Some(a), false, four, None) == (
                Follow::Select(4),
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(a), false, four, None) == (
                stay,
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(a), false, Some(9), seen) == (
                Follow::Select(9),
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(a), false, Some(9), away) == (
                stay,
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(a), false, None, seen) == (
                stay,
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(b), false, None, None) == (
                Follow::Browse,
                Some(b),
            )
            &&& spec_follow(true, false, Some(a), true, Some(b), false, None, None) == (stay, none)
            &&& spec_follow(true, true, None, false, Some(b), false, None, None) == (
                Follow::Browse,
                Some(b),
            )
            &&& spec_follow(true, true, Some(a), true, Some(other), false, None, None) == (
                Follow::Browse,
                Some(other),
            )
            &&& spec_follow(true, true, Some(a), true, None, false, None, None) == (stay, Some(a))
            &&& spec_follow(true, true, Some(a), false, None, false, None, None) == (stay, none)
            &&& spec_follow(false, true, Some(a), true, Some(b), false, None, seen) == (stay, none)
            &&& spec_follow(true, true, Some(a), true, Some(a), true, four, None) == (
                Follow::Select(4),
                Some(a),
            )
            &&& spec_follow(true, true, Some(a), true, Some(a), true, None, None) == (
                Follow::Browse,
                Some(a),
            )
            &&& spec_follow(true, false, Some(a), true, Some(a), true, None, None) == (stay, none)
            &&& spec_follow(true, true, Some(a), true, None, true, None, None) == (stay, Some(a))
            &&& spec_follow(false, true, Some(a), true, Some(a), true, four, None) == (stay, none)
        }),
{
}

/// NV-9 in values. The rows: space 10, room 1 under it, space 20, room 1
/// under it, room 2 under it. The selection on room 1 under 20 stays there;
/// once space 20 is folded it goes to room 1 under 10; room 3, which left the
/// list from place 1, leaves the row now there; and one that stood past the
/// end leaves the last.
pub proof fn lemma_nv9_worked_examples()
    ensures
        ({
            let e = |room: u64, under: Option<u64>| Entry { room, under };
            let open = seq![
                e(10, None),
                e(1, Some(10)),
                e(20, None),
                e(1, Some(20)),
                e(2, Some(20)),
            ];
            let folded = seq![e(10, None), e(1, Some(10)), e(20, None)];
            &&& spec_kept(open, e(1, Some(20)), 0, Some(3usize))
            &&& !spec_kept(open, e(1, Some(20)), 0, Some(1usize))
            &&& spec_kept(folded, e(1, Some(20)), 3, Some(1usize))
            &&& !spec_kept(folded, e(1, Some(20)), 3, Some(2usize))
            &&& spec_kept(folded, e(3, Some(10)), 1, Some(1usize))
            &&& spec_kept(folded, e(2, Some(20)), 4, Some(2usize))
            &&& spec_kept(Seq::empty(), e(2, None), 4, None)
        }),
{
    let e = |room: u64, under: Option<u64>| Entry { room, under };
    let open = seq![e(10, None), e(1, Some(10)), e(20, None), e(1, Some(20)), e(2, Some(20))];
    let folded = seq![e(10, None), e(1, Some(10)), e(20, None)];
    assert(open[3] == e(1, Some(20)));
    assert(open[0] == e(10, None));
    assert(open[1] == e(1, Some(10)));
    assert(open[2] == e(20, None));
    assert(open[4] == e(2, Some(20)));
    assert(folded[0] == e(10, None));
    assert(folded[1] == e(1, Some(10)));
    assert(folded[2] == e(20, None));
}

} // verus!
