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

} // verus!
