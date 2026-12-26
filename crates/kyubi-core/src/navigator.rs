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

} // verus!
