// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log viewer's selection: which rows of its table are chosen, for a
//! copy to take, after a click, a key or a new listing (D157).
//!
//! Component 59, properties LS-1 to LS-11, *The log table's selection*, of
//! [verification.md](../../../docs/verification.md). The shell holds the
//! selection by the records' sequence numbers. For each act it gives the
//! rows as they are listed now, each with whether it is chosen, and the
//! places of the cursor and of the open range's start; [`after`] answers
//! what they are after the act:
//!
//! - a click chooses one row alone, and one with `ctrl` (`cmd` on macOS)
//!   adds the row to the chosen ones or takes it off;
//! - one with `shift` chooses the rows from the range's start to the row in
//!   place of the others, and with `ctrl` and `shift` beside them;
//! - the keys move the cursor, which takes the choice along, draws an open
//!   range, or leaves rows that were marked as they are.
//!
//! Which records the table lists is [`crate::log_filter`]'s, and their order
//! [`crate::log_order`]'s.
use vstd::prelude::*;

verus! {

/// A row of the table, as the selection reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// Whether it is chosen: a copy takes it, and it is drawn as selected.
    pub chosen: bool,
    /// Whether it is chosen beside the open range, and so stays chosen
    /// however the range is drawn. Without an open range nobody reads it.
    pub beside: bool,
}

/// The selection over the rows listed.
pub struct Selection {
    /// The rows, in the table's order.
    pub rows: Vec<Row>,
    /// The place of the row the keys move from.
    pub cursor: Option<usize>,
    /// The place an open range starts at; none while no range is open.
    pub start: Option<usize>,
    /// Whether rows were marked: a move of the cursor then leaves the chosen
    /// rows as they are.
    pub marking: bool,
}

/// What the user did, or what happened to the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A click on the row at this place.
    Alone(usize),
    /// A click with `ctrl` on it.
    Toggle(usize),
    /// A click with `shift` on it.
    To(usize),
    /// A click with `ctrl` and `shift` on it.
    AddTo(usize),
    /// A key moved the cursor to it.
    Move(usize),
    /// The key that opens a range at the cursor, or ends the open one.
    Range,
    /// The key that marks the cursor's row, or takes its mark off.
    Mark,
    /// The key that takes every mark off.
    Clear,
    /// The key that chooses every row.
    All,
    /// The list was made anew, the rows given being those listed now.
    Relist {
        /// Whether a range was open whose start is no longer listed.
        start_left: bool,
        /// Whether the table is sorted another way than before.
        sorted: bool,
    },
}

/// A place, where `rows` has a row at it.
pub closed spec fn spec_listed(place: Option<usize>, rows: Seq<Row>) -> Option<usize> {
    match place {
        Some(at) if at < rows.len() => Some(at),
        _ => None,
    }
}

/// LS-3. Whether the place `k` is one of the places from `a` to `b`, both
/// included, whichever of the two is the lower.
pub closed spec fn spec_between(a: int, b: int, k: int) -> bool {
    a <= k <= b || b <= k <= a
}

/// LS-3. Where a range drawn to `to` starts: at the open range's start, else
/// at the cursor, else at `to` itself.
pub closed spec fn spec_from(now: Selection, to: usize) -> usize {
    match (spec_listed(now.start, now.rows@), spec_listed(now.cursor, now.rows@)) {
        (Some(start), _) => start,
        (None, Some(cursor)) => cursor,
        (None, None) => to,
    }
}

/// Whether any row is chosen.
pub closed spec fn spec_any(rows: Seq<Row>) -> bool {
    exists|k: int| 0 <= k < rows.len() && (#[trigger] rows[k]).chosen
}

/// LS-1. The row at `at` alone is chosen, with no range open and nothing
/// marked.
pub closed spec fn spec_alone(now: Selection, at: Option<usize>, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: at == Some(k as usize), beside: false },
    )
    &&& next.cursor == at
    &&& next.start is None
    &&& !next.marking
}

/// LS-2. The row at `at` is chosen if it was not, and is not if it was; the
/// others stay as they are; no range is open any more, and the rows count
/// as marked.
pub closed spec fn spec_toggled(now: Selection, at: usize, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen != (k == at), beside: false },
    )
    &&& next.cursor == Some(at)
    &&& next.start is None
    &&& next.marking
}

/// LS-3, LS-4 and LS-5. A range is open from `from` to `to`, the cursor at
/// `to`. The rows chosen are the range's and those `beside` it.
pub closed spec fn spec_drawn(
    from: usize,
    to: usize,
    beside: Seq<bool>,
    marking: bool,
    next: Selection,
) -> bool {
    &&& next.rows@ == Seq::new(
        beside.len(),
        |k: int|
            Row { chosen: beside[k] || spec_between(from as int, to as int, k), beside: beside[k] },
    )
    &&& next.cursor == Some(to)
    &&& next.start == Some(from)
    &&& next.marking == marking
}

/// LS-6 and LS-9. The chosen rows stay chosen as marked ones, with no range
/// open.
pub closed spec fn spec_settled(now: Selection, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen, beside: false },
    )
    &&& next.cursor == now.cursor
    &&& next.start is None
    &&& next.marking
}

/// Nothing changes.
pub closed spec fn spec_same(now: Selection, next: Selection) -> bool {
    &&& next.rows@ == now.rows@
    &&& next.cursor == now.cursor
    &&& next.start == now.start
    &&& next.marking == now.marking
}

/// Which rows are chosen.
pub closed spec fn spec_chosen(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| rows[k].chosen)
}

/// Which rows are chosen beside the open range.
pub closed spec fn spec_beside(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| rows[k].beside)
}

/// No row.
pub closed spec fn spec_none(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| false)
}

/// Whether `next` is the selection `now` after `act` (LS-1 to LS-9).
pub closed spec fn spec_after(now: Selection, act: Act, next: Selection) -> bool {
    let rows = now.rows@;
    let cursor = spec_listed(now.cursor, rows);
    let start = spec_listed(now.start, rows);
    match act {
        Act::Alone(at) if at < rows.len() => spec_alone(now, Some(at), next),
        Act::Toggle(at) if at < rows.len() => spec_toggled(now, at, next),
        Act::To(at) if at < rows.len() => spec_drawn(
            spec_from(now, at),
            at,
            spec_none(rows),
            false,
            next,
        ),
        Act::AddTo(at) if at < rows.len() => spec_drawn(
            spec_from(now, at),
            at,
            spec_chosen(rows),
            true,
            next,
        ),
        Act::Move(at) if at < rows.len() => match start {
            Some(from) => spec_drawn(from, at, spec_beside(rows), now.marking, next),
            None => if now.marking && spec_any(rows) {
                &&& next.rows@ == rows
                &&& next.cursor == Some(at)
                &&& next.start is None
                &&& next.marking
            } else {
                spec_alone(now, Some(at), next)
            },
        },
        Act::Range => match (start, cursor) {
            (Some(_), _) => if now.marking {
                &&& next.rows@ == Seq::new(
                    rows.len(),
                    |k: int| Row { chosen: rows[k].beside, beside: false },
                )
                &&& next.cursor == now.cursor
                &&& next.start is None
                &&& next.marking
            } else {
                spec_alone(now, cursor, next)
            },
            (None, Some(at)) => spec_drawn(
                at,
                at,
                if now.marking {
                    spec_chosen(rows)
                } else {
                    spec_none(rows)
                },
                now.marking,
                next,
            ),
            (None, None) => spec_same(now, next),
        },
        Act::Mark => match (start, cursor) {
            (Some(_), _) => spec_settled(now, next),
            (None, Some(at)) => if now.marking {
                spec_toggled(now, at, next)
            } else {
                &&& next.rows@ == Seq::new(
                    rows.len(),
                    |k: int| Row { chosen: rows[k].chosen || k == at, beside: false },
                )
                &&& next.cursor == Some(at)
                &&& next.start is None
                &&& next.marking
            },
            (None, None) => spec_same(now, next),
        },
        Act::Clear => spec_alone(now, cursor, next),
        Act::All if rows.len() > 0 => spec_drawn(
            0,
            (rows.len() - 1) as usize,
            spec_none(rows),
            false,
            next,
        ),
        Act::Relist { start_left, sorted } => if start_left || (start is Some && (sorted
            || cursor is None)) {
            spec_settled(now, next)
        } else {
            spec_same(now, next)
        },
        // A place that is no row's, and every row of a list of none.
        _ => spec_same(now, next),
    }
}

/// The selection after an act.
///
/// - LS-1: a click chooses its row alone.
/// - LS-2: a click with `ctrl` adds its row to the chosen ones or takes it
///   off, and changes no other.
/// - LS-3: a click with `shift` chooses the rows from the range's start to
///   its row, and no other.
/// - LS-4: a click with both chooses those rows beside the ones chosen.
/// - LS-5, LS-6: the keys draw an open range, leave marked rows chosen, and
///   otherwise take the choice along.
/// - LS-7: a place that is no row's changes nothing.
/// - LS-8: the function has no precondition and never panics.
/// - LS-9: a new listing takes no row off the chosen ones and adds none.
pub fn after(now: &Selection, act: Act) -> (next: Selection)
    ensures
        spec_after(*now, act, next),
        // LS-8. The answer has the rows it was given, no more and no fewer.
        next.rows@.len() == now.rows@.len(),
        // LS-1, in literal terms.
        act matches Act::Alone(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is None
            &&& forall|k: int|
                0 <= k < next.rows@.len() ==> (#[trigger] next.rows@[k]).chosen == (k == at)
        },
        // LS-2. The row clicked is turned over, and no other.
        act matches Act::Toggle(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is None
            &&& next.rows@[at as int].chosen == !now.rows@[at as int].chosen
            &&& forall|k: int|
                0 <= k < next.rows@.len() && k != at ==> (#[trigger] next.rows@[k]).chosen
                    == now.rows@[k].chosen
        },
        // LS-3 and LS-4. The row clicked is chosen and holds the cursor; with
        // `ctrl` too, no row chosen before is lost.
        act matches Act::To(at) ==> at < now.rows@.len() ==> next.cursor == Some(at)
            && next.start is Some && next.rows@[at as int].chosen,
        act matches Act::AddTo(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is Some
            &&& next.rows@[at as int].chosen
            &&& forall|k: int|
                0 <= k < next.rows@.len() && now.rows@[k].chosen ==> (
                #[trigger] next.rows@[k]).chosen
        },
        // LS-9.
        act matches Act::Relist { .. } ==> forall|k: int|
            0 <= k < next.rows@.len() ==> (#[trigger] next.rows@[k]).chosen == now.rows@[k].chosen,
{
    // The frozen spec's stub.
    Selection { rows: Vec::new(), cursor: now.cursor, start: now.start, marking: now.marking }
}

/// LS-10. Whether the panel follows the newest record: the table is sorted
/// by time, and the newest record's row is the one the cursor is on and the
/// only one chosen, with no range open and nothing marked.
pub closed spec fn spec_follows(now: Selection, by_time: bool, newest: Option<usize>) -> bool {
    &&& by_time
    &&& now.start is None
    &&& !now.marking
    &&& now.cursor == newest
    &&& newest matches Some(at) && at < now.rows@.len() && spec_chosen(now.rows@) == Seq::new(
        now.rows@.len(),
        |k: int| k == at,
    )
}

/// Whether the panel goes on to the newest record when one arrives.
///
/// LS-10: exactly while the table is sorted by time and the newest record,
/// whose place is `newest`, is the one row chosen by itself. An open range,
/// a mark, or a selection of none stops it.
pub fn follows(now: &Selection, by_time: bool, newest: Option<usize>) -> (follow: bool)
    ensures
        follow == spec_follows(*now, by_time, newest),
        // LS-10, in literal terms: what stops it.
        !by_time ==> !follow,
        now.start is Some ==> !follow,
        now.marking ==> !follow,
        newest is None ==> !follow,
        follow ==> forall|k: int|
            0 <= k < now.rows@.len() ==> (#[trigger] now.rows@[k]).chosen == (Some(k as usize)
                == newest),
{
    // The frozen spec's stub.
    false
}

/// LS-11. The row the cursor stands on after a new listing: its own where
/// that is still listed, else the first of the chosen ones, else none.
pub closed spec fn spec_rests(now: Selection, at: Option<usize>) -> bool {
    match (spec_listed(now.cursor, now.rows@), at) {
        (Some(own), _) => at == Some(own),
        (None, Some(at)) => {
            &&& at < now.rows@.len()
            &&& now.rows@[at as int].chosen
            &&& forall|k: int| 0 <= k < at ==> !(#[trigger] now.rows@[k]).chosen
        },
        (None, None) => !spec_any(now.rows@),
    }
}

/// Where the cursor stands once the list was made anew, so that the keys
/// and a screen reader are not left without a row while rows are chosen.
///
/// LS-11: on its own row while that is listed, else on the first chosen row,
/// and nowhere where none is chosen. What is chosen does not change.
pub fn rests(now: &Selection) -> (at: Option<usize>)
    ensures
        spec_rests(*now, at),
        // LS-11, in literal terms.
        at matches Some(place) ==> place < now.rows@.len() && (now.cursor == at
            || now.rows@[place as int].chosen),
        now.cursor matches Some(own) ==> own < now.rows@.len() ==> at == now.cursor,
        at is None ==> forall|k: int|
            0 <= k < now.rows@.len() ==> !(#[trigger] now.rows@[k]).chosen,
{
    // The frozen spec's stub.
    now.cursor
}

/// LS-10 in cases, on a table sorted by time whose newest record is at
/// `last`: a click on it follows, and a click on another row, a range opened
/// at it, a mark on it and taking it off do not.
pub proof fn lemma_ls10_what_follows(
    now: Selection,
    last: usize,
    other: usize,
    click: Selection,
    elsewhere: Selection,
    open: Selection,
    marked: Selection,
    off: Selection,
)
    requires
        last < now.rows@.len(),
        other < now.rows@.len(),
        other != last,
        spec_after(now, Act::Alone(last), click),
        spec_after(now, Act::Alone(other), elsewhere),
        spec_after(click, Act::Range, open),
        spec_after(click, Act::Mark, marked),
        spec_after(click, Act::Toggle(last), off),
    ensures
        spec_follows(click, true, Some(last)),
        !spec_follows(click, false, Some(last)),
        !spec_follows(elsewhere, true, Some(last)),
        !spec_follows(open, true, Some(last)),
        !spec_follows(marked, true, Some(last)),
        !spec_follows(off, true, Some(last)),
{
}

/// Seven rows of which those at `places` are chosen, for the statements in
/// values.
pub closed spec fn spec_only_these(places: Seq<int>) -> Seq<bool> {
    Seq::new(7, |k: int| places.contains(k))
}

/// LS-1 to LS-4 as in a file list, on seven rows with the row at 2 clicked
/// first: `ctrl` on 5 gives 2 and 5; `ctrl` on 2 leaves 5 alone; `shift` on
/// 0 then gives 0 to 2, from the row clicked last, and loses 5; with `ctrl`
/// held as well 5 stays; and `shift` on 3 after it draws the range anew from
/// 2, the same start.
pub proof fn lemma_ls_clicks_in_values(
    click: Selection,
    ctrl5: Selection,
    ctrl2: Selection,
    shift0: Selection,
    both0: Selection,
    shift3: Selection,
    before: Selection,
)
    requires
        before.rows@.len() == 7,
        spec_after(before, Act::Alone(2), click),
        spec_after(click, Act::Toggle(5), ctrl5),
        spec_after(ctrl5, Act::Toggle(2), ctrl2),
        spec_after(ctrl2, Act::To(0), shift0),
        spec_after(ctrl2, Act::AddTo(0), both0),
        spec_after(shift0, Act::To(3), shift3),
    ensures
        spec_chosen(click.rows@) =~= spec_only_these(seq![2int]),
        spec_chosen(ctrl5.rows@) =~= spec_only_these(seq![2int, 5]),
        spec_chosen(ctrl2.rows@) =~= spec_only_these(seq![5int]),
        spec_chosen(shift0.rows@) =~= spec_only_these(seq![0int, 1, 2]),
        spec_chosen(both0.rows@) =~= spec_only_these(seq![0int, 1, 2, 5]),
        spec_chosen(shift3.rows@) =~= spec_only_these(seq![2int, 3]),
{
}

/// LS-5 and LS-6 on seven rows, by the keys alone, the cursor on 1: moving
/// takes the choice along; a mark on 1 stays while the cursor moves to 4,
/// which a second mark adds; a range from 4 drawn to 6 and back to 5 holds 4
/// and 5 beside 1; marking then keeps the three without a range; and taking
/// the marks off leaves the cursor's row.
pub proof fn lemma_ls_keys_in_values(
    before: Selection,
    at1: Selection,
    marked: Selection,
    moved: Selection,
    second: Selection,
    open: Selection,
    to6: Selection,
    to5: Selection,
    kept: Selection,
    cleared: Selection,
)
    requires
        before.rows@.len() == 7,
        before.start is None,
        !before.marking,
        spec_after(before, Act::Move(1), at1),
        spec_after(at1, Act::Mark, marked),
        spec_after(marked, Act::Move(4), moved),
        spec_after(moved, Act::Mark, second),
        spec_after(second, Act::Range, open),
        spec_after(open, Act::Move(6), to6),
        spec_after(to6, Act::Move(5), to5),
        spec_after(to5, Act::Mark, kept),
        spec_after(kept, Act::Clear, cleared),
    ensures
        spec_chosen(at1.rows@) =~= spec_only_these(seq![1int]),
        spec_chosen(marked.rows@) =~= spec_only_these(seq![1int]),
        spec_chosen(moved.rows@) =~= spec_only_these(seq![1int]) && moved.cursor == Some(4usize),
        spec_chosen(second.rows@) =~= spec_only_these(seq![1int, 4]),
        spec_chosen(open.rows@) =~= spec_only_these(seq![1int, 4]) && open.start == Some(4usize),
        spec_chosen(to6.rows@) =~= spec_only_these(seq![1int, 4, 5, 6]),
        spec_chosen(to5.rows@) =~= spec_only_these(seq![1int, 4, 5]),
        spec_chosen(kept.rows@) =~= spec_only_these(seq![1int, 4, 5]) && kept.start is None,
        spec_chosen(cleared.rows@) =~= spec_only_these(seq![5int]),
{
}

/// LS-2, as a relation: a second click with `ctrl` on the same row undoes
/// the first.
pub proof fn lemma_ls2_twice_is_nothing(
    now: Selection,
    at: usize,
    once: Selection,
    twice: Selection,
)
    requires
        at < now.rows@.len(),
        spec_after(now, Act::Toggle(at), once),
        spec_after(once, Act::Toggle(at), twice),
    ensures
        spec_chosen(twice.rows@) =~= spec_chosen(now.rows@),
{
}

/// LS-3, as a relation: clicks with `shift` on two rows, one after the
/// other, give what the second gives alone, since both start from one place.
pub proof fn lemma_ls3_a_range_is_drawn_anew(
    now: Selection,
    a: usize,
    b: usize,
    first: Selection,
    second: Selection,
    direct: Selection,
)
    requires
        a < now.rows@.len(),
        b < now.rows@.len(),
        spec_listed(now.start, now.rows@) is Some || spec_listed(now.cursor, now.rows@) is Some,
        spec_after(now, Act::To(a), first),
        spec_after(first, Act::To(b), second),
        spec_after(now, Act::To(b), direct),
    ensures
        second.rows@ =~= direct.rows@,
        second.start == direct.start,
        second.cursor == direct.cursor,
{
}

/// LS-7. A place that is no row's changes nothing.
pub proof fn lemma_ls7_no_row_no_change(now: Selection, at: usize, act: Act, next: Selection)
    requires
        at >= now.rows@.len(),
        act == Act::Alone(at) || act == Act::Toggle(at) || act == Act::To(at) || act == Act::AddTo(
            at,
        ) || act == Act::Move(at),
        spec_after(now, act, next),
    ensures
        next.rows@ == now.rows@,
        next.cursor == now.cursor,
        next.start == now.start,
        next.marking == now.marking,
{
}

/// LS-9 in cases. A listing that no longer has the range's start, or has the
/// rows in another order, ends the range with its rows still chosen, and the
/// next move of the cursor leaves them so.
pub proof fn lemma_ls9_a_range_ends_with_its_rows(
    now: Selection,
    start_left: bool,
    sorted: bool,
    listed: Selection,
    at: usize,
    moved: Selection,
)
    requires
        start_left || (spec_listed(now.start, now.rows@) is Some && sorted),
        spec_any(now.rows@),
        at < now.rows@.len(),
        spec_after(now, Act::Relist { start_left, sorted }, listed),
        spec_after(listed, Act::Move(at), moved),
    ensures
        listed.start is None,
        spec_chosen(listed.rows@) =~= spec_chosen(now.rows@),
        spec_chosen(moved.rows@) =~= spec_chosen(now.rows@),
{
}

} // verus!
