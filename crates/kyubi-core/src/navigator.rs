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
//! Properties NV-8 to NV-12 (specified 2026-12-23): where the tree's selection
//! goes when the rows change under it (D824). The shell keeps the rows the
//! selection was last settled on beside its index. After a change of the list,
//! the folds or the order it passes them with the rows as they are now to
//! [`follow_selection`]: the selection stays on its room, and moves to the
//! nearest row that is left when the room is gone.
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

/// A row of the room tree as a selection remembers it: its room, and the
/// subspace it stands under. A room in several open subspaces has a row under
/// each (RT-2), so its room alone does not name a row; the two together do
/// (RT-4).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// The room, or the subspace whose own row this is.
    pub room: u64,
    /// The subspace the row stands under, or `None` at the tree's first level.
    pub parent: Option<u64>,
}

/// NV-9, NV-11. The first place from `from` on, in `rows`, of the row `row`:
/// the same room under the same subspace.
pub closed spec fn spec_row_place(rows: Seq<Row>, row: Row, from: int) -> Option<int>
    decreases rows.len() - from,
{
    if from < 0 || from >= rows.len() {
        None
    } else if rows[from] == row {
        Some(from)
    } else {
        spec_row_place(rows, row, from + 1)
    }
}

/// NV-10. The first place from `from` on, in `rows`, of a row of `room`,
/// whatever it stands under.
pub closed spec fn spec_room_place(rows: Seq<Row>, room: u64, from: int) -> Option<int>
    decreases rows.len() - from,
{
    if from < 0 || from >= rows.len() {
        None
    } else if rows[from].room == room {
        Some(from)
    } else {
        spec_room_place(rows, room, from + 1)
    }
}

/// NV-11. The place in `now` of the closest row above place `at` of `before`
/// that `now` still holds.
pub closed spec fn spec_left_above(before: Seq<Row>, at: int, now: Seq<Row>) -> Option<int>
    decreases at,
{
    if at <= 0 || at > before.len() {
        None
    } else {
        match spec_row_place(now, before[at - 1], 0) {
            Some(i) => Some(i),
            None => spec_left_above(before, at - 1, now),
        }
    }
}

/// NV-11. The place in `now` of the closest row at or below place `at` of
/// `before` that `now` still holds.
pub closed spec fn spec_left_below(before: Seq<Row>, at: int, now: Seq<Row>) -> Option<int>
    decreases before.len() - at,
{
    if at < 0 || at >= before.len() {
        None
    } else {
        match spec_row_place(now, before[at], 0) {
            Some(i) => Some(i),
            None => spec_left_below(before, at + 1, now),
        }
    }
}

/// NV-8 to NV-12. Where the selection at place `selected` of the rows `before`
/// is among the rows `now`: nowhere when there are none; on its own row; else
/// on the first row of its room; else on the closest row above it that is
/// left; else on the closest below it; and else, or when `selected` was no
/// place of `before`, at the same place, or on the last row when there are
/// fewer.
pub closed spec fn spec_follow_selection(before: Seq<Row>, selected: int, now: Seq<Row>) -> Option<
    int,
> {
    let kept = if selected < now.len() {
        selected
    } else {
        now.len() - 1
    };
    if now.len() == 0 {
        None
    } else if selected >= before.len() {
        Some(kept)
    } else {
        match spec_row_place(now, before[selected], 0) {
            Some(i) => Some(i),
            None => match spec_room_place(now, before[selected].room, 0) {
                Some(i) => Some(i),
                None => match spec_left_above(before, selected, now) {
                    Some(i) => Some(i),
                    None => match spec_left_below(before, selected + 1, now) {
                        Some(i) => Some(i),
                        None => Some(kept),
                    },
                },
            },
        }
    }
}

/// NV-10 to NV-12, for the second statements alone. No row of `rows` is
/// `room`'s, under any subspace.
pub open spec fn spec_room_gone(rows: Seq<Row>, room: u64) -> bool {
    forall|k: int| 0 <= k < rows.len() ==> (#[trigger] rows[k]).room != room
}

/// NV-9 and NV-11, for the second statements alone. The answer `r` is the
/// first place of `now` that holds `row`.
pub open spec fn spec_is_on(r: Option<usize>, now: Seq<Row>, row: Row) -> bool {
    r matches Some(i) && i < now.len() && now[i as int] == row && forall|k: int|
        0 <= k < i ==> #[trigger] now[k] != row
}

/// Decides where the room tree's selection goes when the rows change under it
/// (D824). `before` holds the rows the selection was last settled on, from the
/// top, and `selected` its place among them, counting from 0; `now` holds the
/// rows as they are. The answer is a place in `now`, or `None`.
///
/// NV-8: there is no answer exactly when `now` has no rows; the caller then
/// keeps `before` and `selected` and asks again with the next rows. NV-9: the
/// selection stays on its row, the same room under the same subspace. NV-10:
/// when that row is gone but its room has another, it goes to the room's first
/// row. NV-11: when the room is gone, it goes to the closest row above it that
/// is left, and when none above is left to the closest below. NV-12: when no
/// row is left, or `selected` was no place of `before`, it keeps its place, or
/// goes to the last row when there are fewer. The function has no precondition
/// and never panics.
pub fn follow_selection(before: &[Row], selected: usize, now: &[Row]) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => spec_follow_selection(before@, selected as int, now@) == Some(i as int),
            None => spec_follow_selection(before@, selected as int, now@) is None,
        },
        // NV-8. No answer exactly when there are no rows, and never a place
        // outside them.
        r is None <==> now@.len() == 0,
        r matches Some(i) ==> i < now@.len(),
        // NV-9. The row that was selected is still there: the first such row.
        selected < before@.len() && now@.contains(before@[selected as int]) ==> spec_is_on(
            r,
            now@,
            before@[selected as int],
        ),
        // NV-10. It is not, and its room has a row elsewhere: no row of the
        // room stands before the answer, which is one of them.
        selected < before@.len() && !now@.contains(before@[selected as int]) ==> forall|k: int|
            0 <= k < now@.len() && (#[trigger] now@[k]).room == before@[selected as int].room ==> (
            r matches Some(i) && i <= k && now@[i as int].room == before@[selected as int].room),
        // NV-11. The room is gone, and row `a` above it is left with none left
        // between the two: row `a`.
        selected < before@.len() && spec_room_gone(now@, before@[selected as int].room) ==> forall|
            a: int,
        |
            0 <= a < selected && now@.contains(#[trigger] before@[a]) && (forall|b: int|
                a < b < selected ==> !now@.contains(#[trigger] before@[b])) ==> spec_is_on(
                r,
                now@,
                before@[a],
            ),
        // NV-11. The room is gone, and row `a` below it is the first of all
        // the rows that is left: row `a`.
        selected < before@.len() && spec_room_gone(now@, before@[selected as int].room) ==> forall|
            a: int,
        |
            selected < a < before@.len() && now@.contains(#[trigger] before@[a]) && (forall|b: int|
                0 <= b < a ==> !now@.contains(#[trigger] before@[b])) ==> spec_is_on(
                r,
                now@,
                before@[a],
            ),
        // NV-12. The room is gone and no row is left, or nothing was selected:
        // the same place, or the last row.
        now@.len() > 0 && (selected >= before@.len() || (spec_room_gone(
            now@,
            before@[selected as int].room,
        ) && forall|b: int| 0 <= b < before@.len() ==> !now@.contains(#[trigger] before@[b]))) ==> {
            &&& selected < now@.len() ==> r == Some(selected)
            &&& selected >= now@.len() ==> r == Some((now@.len() - 1) as usize)
        },
{
    if now.is_empty() {
        return None;
    }
    if selected < before.len() {
        let row = before[selected];
        // One pass over `now`: the row itself ends it, and the first row of
        // its room is kept in case it does not come.
        let mut room_at: Option<usize> = None;
        let mut i: usize = 0;
        while i < now.len()
            invariant
                selected < before@.len(),
                row == before@[selected as int],
                i <= now@.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] now@[k] != row,
                match room_at {
                    Some(j) => j < i && now@[j as int].room == row.room && forall|k: int|
                        0 <= k < j ==> (#[trigger] now@[k]).room != row.room,
                    None => forall|k: int| 0 <= k < i ==> (#[trigger] now@[k]).room != row.room,
                },
            decreases now.len() - i,
        {
            if now[i].room == row.room {
                if same_row(now[i], row) {
                    proof {
                        lemma_row_place(now@, row, 0);
                    }
                    return Some(i);
                }
                if room_at.is_none() {
                    room_at = Some(i);
                }
            }
            i += 1;
        }
        proof {
            lemma_row_place(now@, row, 0);
            lemma_room_place(now@, row.room, 0);
        }
        if room_at.is_some() {
            return room_at;
        }
        let place = nearest_left(before, selected, now);
        if place.is_some() {
            return place;
        }
    }
    if selected < now.len() {
        Some(selected)
    } else {
        Some(now.len() - 1)
    }
}

/// Whether two rows are the same: the same room under the same subspace.
fn same_row(a: Row, b: Row) -> (same: bool)
    ensures
        same == (a == b),
{
    let parent = match (a.parent, b.parent) {
        (Some(one), Some(other)) => one == other,
        (None, None) => true,
        _ => false,
    };
    a.room == b.room && parent
}

/// NV-11. The place in `now` of the closest row above place `selected` of
/// `before` that is left, else of the closest below it, else `None`. Each row
/// tried is one pass over `now`.
fn nearest_left(before: &[Row], selected: usize, now: &[Row]) -> (r: Option<usize>)
    requires
        selected < before@.len(),
    ensures
        match r {
            Some(i) => {
                ||| spec_left_above(before@, selected as int, now@) == Some(i as int)
                ||| spec_left_above(before@, selected as int, now@) is None && spec_left_below(
                    before@,
                    selected + 1,
                    now@,
                ) == Some(i as int)
            },
            None => spec_left_above(before@, selected as int, now@) is None && spec_left_below(
                before@,
                selected + 1,
                now@,
            ) is None,
        },
        match r {
            Some(i) => exists|a: int|
                0 <= a < before@.len() && a != selected && spec_is_on(
                    r,
                    now@,
                    #[trigger] before@[a],
                ) && (forall|b: int|
                    if a < selected {
                        a < b < selected
                    } else {
                        0 <= b < a && b != selected
                    } ==> !now@.contains(#[trigger] before@[b])),
            None => forall|b: int|
                0 <= b < before@.len() && b != selected ==> !now@.contains(#[trigger] before@[b]),
        },
{
    let len = before.len();
    let mut at: usize = selected;
    while at > 0
        invariant
            at <= selected < before@.len(),
            spec_left_above(before@, at as int, now@) == spec_left_above(
                before@,
                selected as int,
                now@,
            ),
            forall|b: int| at <= b < selected ==> !now@.contains(#[trigger] before@[b]),
        decreases at,
    {
        at -= 1;
        let place = row_place(now, before[at]);
        if place.is_some() {
            return place;
        }
    }
    let mut at: usize = selected + 1;
    while at < len
        invariant
            selected < at <= len == before@.len(),
            spec_left_above(before@, selected as int, now@) is None,
            spec_left_below(before@, at as int, now@) == spec_left_below(
                before@,
                selected + 1,
                now@,
            ),
            forall|b: int| 0 <= b < at && b != selected ==> !now@.contains(#[trigger] before@[b]),
        decreases len - at,
    {
        let place = row_place(now, before[at]);
        if place.is_some() {
            return place;
        }
        at += 1;
    }
    None
}

/// The first place in `rows` of the row `row`.
fn row_place(rows: &[Row], row: Row) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => spec_row_place(rows@, row, 0) == Some(i as int),
            None => spec_row_place(rows@, row, 0) is None,
        },
        r is None ==> !rows@.contains(row),
        r is Some ==> spec_is_on(r, rows@, row),
{
    let mut i: usize = 0;
    while i < rows.len()
        invariant
            i <= rows@.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] rows@[k] != row,
        decreases rows.len() - i,
    {
        if same_row(rows[i], row) {
            proof {
                lemma_row_place(rows@, row, 0);
            }
            return Some(i);
        }
        i += 1;
    }
    proof {
        lemma_row_place(rows@, row, 0);
    }
    None
}

/// What the walk of [`spec_row_place`] answers: the first place from `from` on
/// that holds the row, or none exactly when no such place does.
proof fn lemma_row_place(rows: Seq<Row>, row: Row, from: int)
    requires
        0 <= from,
    ensures
        match spec_row_place(rows, row, from) {
            Some(i) => from <= i < rows.len() && rows[i] == row && forall|k: int|
                from <= k < i ==> #[trigger] rows[k] != row,
            None => forall|k: int| from <= k < rows.len() ==> #[trigger] rows[k] != row,
        },
    decreases rows.len() - from,
{
    if from < rows.len() {
        lemma_row_place(rows, row, from + 1);
    }
}

/// What the walk of [`spec_room_place`] answers: the first place from `from`
/// on that holds a row of the room, or none exactly when no such place does.
proof fn lemma_room_place(rows: Seq<Row>, room: u64, from: int)
    requires
        0 <= from,
    ensures
        match spec_room_place(rows, room, from) {
            Some(i) => from <= i < rows.len() && rows[i].room == room && forall|k: int|
                from <= k < i ==> (#[trigger] rows[k]).room != room,
            None => forall|k: int| from <= k < rows.len() ==> (#[trigger] rows[k]).room != room,
        },
    decreases rows.len() - from,
{
    if from < rows.len() {
        lemma_room_place(rows, room, from + 1);
    }
}

/// The walk up skips the rows that are not left: where none of `before` from
/// `to` to `at` is, it answers as from `to`.
proof fn lemma_left_above_skips(before: Seq<Row>, to: int, at: int, now: Seq<Row>)
    requires
        0 <= to <= at <= before.len(),
        forall|b: int| to <= b < at ==> !now.contains(#[trigger] before[b]),
    ensures
        spec_left_above(before, at, now) == spec_left_above(before, to, now),
    decreases at - to,
{
    if to < at {
        lemma_row_place(now, before[at - 1], 0);
        lemma_left_above_skips(before, to, at - 1, now);
    }
}

/// NV-9. In a list that did not change the selection does not move: each place
/// is answered with itself, unless the same row stands before it.
pub proof fn lemma_nv9_an_unchanged_list_moves_nothing(rows: Seq<Row>, selected: int)
    requires
        0 <= selected < rows.len(),
        forall|k: int| 0 <= k < selected ==> #[trigger] rows[k] != rows[selected],
    ensures
        spec_follow_selection(rows, selected, rows) == Some(selected),
{
    lemma_row_place(rows, rows[selected], 0);
}

/// NV-11. Folding a subspace with the selection inside it selects the
/// subspace. Row `fold` is the subspace's, the rows after it and before `end`
/// are what the fold takes away, the selection among them, and its room has no
/// other row.
pub proof fn lemma_nv11_a_fold_selects_its_subspace(
    before: Seq<Row>,
    fold: int,
    selected: int,
    end: int,
)
    requires
        0 <= fold < selected < end <= before.len(),
        before.no_duplicates(),
        spec_room_gone(
            before.subrange(0, fold + 1) + before.subrange(end, before.len() as int),
            before[selected].room,
        ),
    ensures
        spec_follow_selection(
            before,
            selected,
            before.subrange(0, fold + 1) + before.subrange(end, before.len() as int),
        ) == Some(fold),
{
    let now = before.subrange(0, fold + 1) + before.subrange(end, before.len() as int);
    lemma_row_place(now, before[selected], 0);
    lemma_room_place(now, before[selected].room, 0);
    lemma_left_above_skips(before, fold + 1, selected, now);
    lemma_row_place(now, before[fold], 0);
    assert(now[fold] == before[fold]);
}

/// NV-11. When the selected row alone goes, and its room with it, the
/// selection goes to the row above it, and from the first row to the one that
/// is now the first.
pub proof fn lemma_nv11_one_row_goes(before: Seq<Row>, selected: int)
    requires
        0 <= selected < before.len(),
        before.len() > 1,
        before.no_duplicates(),
        spec_room_gone(before.remove(selected), before[selected].room),
    ensures
        spec_follow_selection(before, selected, before.remove(selected)) == Some(
            if selected > 0 {
                selected - 1
            } else {
                0
            },
        ),
{
    let now = before.remove(selected);
    lemma_row_place(now, before[selected], 0);
    lemma_room_place(now, before[selected].room, 0);
    if selected > 0 {
        lemma_row_place(now, before[selected - 1], 0);
        assert(now[selected - 1] == before[selected - 1]);
    }
}

/// NV-8 to NV-12 in values, over a tree of six rows: room 10; the open
/// subspace 20 with the rooms 21 and 22; and the open subspace 30 with the
/// room 21 again. In turn: rooms 21 and 22 change places under 20 and the
/// selection goes with its room; the second row of room 21 is selected, and
/// stays the one selected; 20 is folded round room 22, and is selected; it is
/// folded round room 21, which has a row under 30; 30 is folded round room 21,
/// which has a row under 20; room 21 was selected under a subspace that is
/// gone, and the first of its two rows is; room 22 goes; room 10 goes, the
/// first row; and there are no rows.
pub proof fn lemma_nv8_nv11_a_tree_in_values()
    ensures
        ({
            let top = |room: u64| Row { room, parent: None };
            let under = |parent: u64, room: u64| Row { room, parent: Some(parent) };
            let tree = seq![top(10), top(20), under(20, 21), under(20, 22), top(30), under(30, 21)];
            let turned = seq![
                top(10),
                top(20),
                under(20, 22),
                under(20, 21),
                top(30),
                under(30, 21),
            ];
            let without_22 = seq![top(10), top(20), under(20, 21), top(30), under(30, 21)];
            let without_10 = seq![top(20), under(20, 21), under(20, 22), top(30), under(30, 21)];
            let folded_20 = seq![top(10), top(20), top(30), under(30, 21)];
            let folded_30 = seq![top(10), top(20), under(20, 21), under(20, 22), top(30)];
            &&& spec_follow_selection(tree, 3, turned) == Some(2int)
            &&& spec_follow_selection(tree, 2, turned) == Some(3int)
            &&& spec_follow_selection(tree, 5, turned) == Some(5int)
            &&& spec_follow_selection(tree, 5, tree) == Some(5int)
            &&& spec_follow_selection(tree, 3, folded_20) == Some(1int)
            &&& spec_follow_selection(tree, 2, folded_20) == Some(3int)
            &&& spec_follow_selection(tree, 5, folded_30) == Some(2int)
            &&& spec_follow_selection(seq![under(40, 21)], 0, tree) == Some(2int)
            &&& spec_follow_selection(tree, 3, without_22) == Some(2int)
            &&& spec_follow_selection(tree, 0, without_10) == Some(0int)
            &&& spec_follow_selection(tree, 3, Seq::<Row>::empty()) is None
        }),
{
    reveal_with_fuel(spec_row_place, 7);
    reveal_with_fuel(spec_room_place, 7);
}

/// NV-9 to NV-12 in values, over rooms at the first level but for one. Of the
/// rooms 1 to 4 the third is selected and goes: room 1, two rows above it, is
/// selected and not room 4 just below it; of rooms 2 and 1, both left, room 2,
/// wherever the two stand now. The first is selected and goes: room 3 before
/// room 4. A row whose room stands under another subspace now is not left. Of
/// two rows alike the first is selected. And where no row is left, or the
/// place was none, the place stays, or the last row is selected.
pub proof fn lemma_nv9_nv12_flat_lists_in_values()
    ensures
        ({
            let top = |room: u64| Row { room, parent: None };
            let under = |parent: u64, room: u64| Row { room, parent: Some(parent) };
            let four = seq![top(1), top(2), top(3), top(4)];
            let other = seq![top(7), top(8), top(9)];
            &&& spec_follow_selection(four, 2, seq![top(4), top(1)]) == Some(1int)
            &&& spec_follow_selection(four, 2, seq![top(9), top(1), top(2)]) == Some(2int)
            &&& spec_follow_selection(four, 0, seq![top(4), top(9), top(3)]) == Some(2int)
            &&& spec_follow_selection(
                seq![top(1), under(5, 2), top(3)],
                2,
                seq![under(6, 2), top(1)],
            ) == Some(1int)
            &&& spec_follow_selection(four, 0, seq![top(8), top(1), top(1)]) == Some(1int)
            &&& spec_follow_selection(four, 1, other) == Some(1int)
            &&& spec_follow_selection(four, 3, other) == Some(2int)
            &&& spec_follow_selection(four, 4, four) == Some(3int)
            &&& spec_follow_selection(Seq::<Row>::empty(), 0, other) == Some(0int)
            &&& spec_follow_selection(Seq::<Row>::empty(), 0, Seq::<Row>::empty()) is None
        }),
{
    reveal_with_fuel(spec_row_place, 5);
    reveal_with_fuel(spec_room_place, 5);
    reveal_with_fuel(spec_left_above, 4);
    reveal_with_fuel(spec_left_below, 4);
}

} // verus!
