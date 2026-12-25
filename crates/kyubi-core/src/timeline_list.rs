// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The timeline's list: which `ListState` call follows each diff of a
//! timeline's rows, where the selection goes, and when the panel asks for
//! older rows.
//!
//! Component 36 of [verification.md](../../../docs/verification.md),
//! properties TL-1 to TL-19. A timeline panel keeps a mirror of its
//! timeline's rows and a GPUI `ListState` with one item for each row of the
//! mirror, drawn or not
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#the-timeline)).
//! The shell converts and carries out; what it does is decided here (D15):
//!
//! - [`list_call`] gives the call on the list for one diff of the mirror, by
//!   the variants of `eyeball_im::VectorDiff`, and the number of rows after
//!   it. The shell asks before it applies the diff to the mirror, and a diff
//!   that does not fit the list is applied to neither (TL-1 to TL-3).
//! - [`selection_place`] says where the selected row stands in the list,
//!   and [`move_selection`] where the selection goes on a key: to the next
//!   or the previous row the selection may rest on (KS-35), or to the oldest
//!   or the newest (TL-4 to TL-7), and from no selection to the oldest or
//!   the newest row on screen (TL-18).
//! - [`page_selection`] says where the selection goes on a paging key: half
//!   a page or a page down or up, a page being the rows on screen that the
//!   selection may rest on (TL-15 to TL-17).
//! - [`selection_after`] says where the selection stands once the rows have
//!   changed: on its own row wherever that now is, or on the nearest row
//!   that is left when its own is gone (TL-8 to TL-10).
//! - [`PageWatch`] says when the panel asks its account's actor for older
//!   rows: while fewer than [`PAGE_THRESHOLD`] rows the selection may rest
//!   on stand before the first row on screen or the selected row, one
//!   request at a time, and never once the start of the timeline is reached
//!   (TL-11 to TL-13, TL-19).
//!
//! The `event_panel` module holds an event panel's own rules: [`NewerWatch`]
//! says when it asks for newer rows (TL-20 to TL-22), and [`open_event`]
//! what opening an event does when a panel may show it already (TL-23,
//! TL-24).
//!
//! Rows are named by the shell's interned keys, never by an event ID.
use crate::key_pool::{RowKind, selectable};
use vstd::prelude::*;

mod event_panel;

pub use event_panel::{
    EventLoad, EventOpen, EventPanel, EventTarget, NewerModel, NewerOutcome, NewerSeen, NewerWatch,
    open_event,
};

verus! {

/// TL-3. Whether a diff fits a list of `len` rows: eyeball-im applies it
/// without a panic (an insert at a place up to the end, a set or a remove
/// at a place the list holds), and the list it leaves has a length a
/// `usize` holds.
pub closed spec fn spec_fits(len: usize, diff: ListDiff) -> bool {
    match diff {
        ListDiff::Append { count } => len + count <= usize::MAX,
        ListDiff::PushFront | ListDiff::PushBack => len < usize::MAX,
        ListDiff::Insert { index } => index <= len && len < usize::MAX,
        ListDiff::Set { index } | ListDiff::Remove { index } => index < len,
        ListDiff::Clear
        | ListDiff::PopFront
        | ListDiff::PopBack
        | ListDiff::Truncate { .. }
        | ListDiff::Reset { .. } => true,
    }
}

/// TL-1. The call on a list of `len` rows for one diff: the table of
/// [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#applying-vectordiffs).
/// A diff that does not fit is refused. A pop of an empty list and a
/// truncation that cuts nothing call nothing.
pub closed spec fn spec_list_call(len: usize, diff: ListDiff) -> ListCall {
    if !spec_fits(len, diff) {
        ListCall::Unfit
    } else {
        match diff {
            ListDiff::Append { count } => ListCall::Splice { start: len, end: len, count },
            ListDiff::Clear => ListCall::Reset { count: 0 },
            ListDiff::PushFront => ListCall::Splice { start: 0, end: 0, count: 1 },
            ListDiff::PushBack => ListCall::Splice { start: len, end: len, count: 1 },
            ListDiff::PopFront => if len == 0 {
                ListCall::Nothing
            } else {
                ListCall::Splice { start: 0, end: 1, count: 0 }
            },
            ListDiff::PopBack => if len == 0 {
                ListCall::Nothing
            } else {
                ListCall::Splice { start: (len - 1) as usize, end: len, count: 0 }
            },
            ListDiff::Insert { index } => ListCall::Splice { start: index, end: index, count: 1 },
            ListDiff::Set { index } => ListCall::Replace { index },
            ListDiff::Remove { index } => ListCall::Splice {
                start: index,
                end: (index + 1) as usize,
                count: 0,
            },
            ListDiff::Truncate { length } => if length >= len {
                ListCall::Nothing
            } else {
                ListCall::Splice { start: length, end: len, count: 0 }
            },
            ListDiff::Reset { count } => ListCall::Reset { count },
        }
    }
}

/// TL-2. The number of rows a list of `len` rows holds after a diff: what
/// the call for it leaves.
pub closed spec fn spec_len_after(len: usize, diff: ListDiff) -> usize {
    match spec_list_call(len, diff) {
        ListCall::Splice { start, end, count } => (len - (end - start) + count) as usize,
        ListCall::Reset { count } => count,
        ListCall::Replace { .. } | ListCall::Nothing | ListCall::Unfit => len,
    }
}

/// TL-2. Whether `rows` are rows a diff can carry: as many as an append or a
/// reset says, one for a push, an insert or a set, and none for the others.
pub closed spec fn spec_carried(diff: ListDiff, rows: Seq<u64>) -> bool {
    match diff {
        ListDiff::Append { count } | ListDiff::Reset { count } => rows.len() == count,
        ListDiff::PushFront
        | ListDiff::PushBack
        | ListDiff::Insert { .. }
        | ListDiff::Set { .. } => rows.len() == 1,
        ListDiff::Clear
        | ListDiff::PopFront
        | ListDiff::PopBack
        | ListDiff::Remove { .. }
        | ListDiff::Truncate { .. } => rows.len() == 0,
    }
}

/// TL-2. A list of rows, by their keys, after eyeball-im applies a diff that
/// fits it (`VectorDiff::apply`, eyeball-im 0.9.1). `rows` are the rows the
/// diff carries.
pub closed spec fn spec_applied(list: Seq<u64>, diff: ListDiff, rows: Seq<u64>) -> Seq<u64> {
    match diff {
        ListDiff::Append { .. } | ListDiff::PushBack => list + rows,
        ListDiff::Clear => Seq::empty(),
        ListDiff::PushFront => rows + list,
        ListDiff::PopFront => if list.len() == 0 {
            list
        } else {
            list.subrange(1, list.len() as int)
        },
        ListDiff::PopBack => if list.len() == 0 {
            list
        } else {
            list.subrange(0, list.len() - 1)
        },
        ListDiff::Insert { index } => list.subrange(0, index as int) + rows + list.subrange(
            index as int,
            list.len() as int,
        ),
        ListDiff::Set { index } => list.subrange(0, index as int) + rows + list.subrange(
            index + 1,
            list.len() as int,
        ),
        ListDiff::Remove { index } => list.subrange(0, index as int) + list.subrange(
            index + 1,
            list.len() as int,
        ),
        ListDiff::Truncate { length } => if length >= list.len() {
            list
        } else {
            list.subrange(0, length as int)
        },
        ListDiff::Reset { .. } => rows,
    }
}

/// TL-2. A list of rows, by their keys, after a call: a splice puts the new
/// rows in place of the rows of its range and leaves every other row where
/// it stood before or after them; a reset leaves the new rows alone; and
/// without a call the list is what it was.
pub closed spec fn spec_called(list: Seq<u64>, call: ListCall, rows: Seq<u64>) -> Seq<u64> {
    match call {
        ListCall::Splice { start, end, .. } => list.subrange(0, start as int) + rows
            + list.subrange(end as int, list.len() as int),
        ListCall::Replace { index } => list.subrange(0, index as int) + rows + list.subrange(
            index + 1,
            list.len() as int,
        ),
        ListCall::Reset { .. } => rows,
        ListCall::Nothing | ListCall::Unfit => list,
    }
}

/// TL-4. Whether the selection may rest on the row at a place of a list:
/// the list holds the place, and the row there is one the core's
/// `selectable` takes (KS-35).
pub closed spec fn spec_rests(rows: Seq<ListRow>, at: int) -> bool {
    0 <= at < rows.len() && crate::key_pool::spec_selectable(rows[at].kind)
}

/// TL-4. The place of the row a selection names, among the first `n` rows of
/// a list: the first row with the key `key` on which the selection may
/// rest, or none.
pub closed spec fn spec_place_of(rows: Seq<ListRow>, key: u64, n: nat) -> Option<int>
    decreases n,
{
    if n == 0 || n > rows.len() {
        None
    } else {
        let before = spec_place_of(rows, key, (n - 1) as nat);
        if before is Some {
            before
        } else if rows[n - 1].key == key && spec_rests(rows, n - 1) {
            Some(n - 1)
        } else {
            None
        }
    }
}

/// TL-5. The first place at or after `from` on which the selection may
/// rest, or none.
pub closed spec fn spec_rest_from(rows: Seq<ListRow>, from: int) -> Option<int>
    decreases rows.len() - from,
{
    if from < 0 || from >= rows.len() {
        None
    } else if spec_rests(rows, from) {
        Some(from)
    } else {
        spec_rest_from(rows, from + 1)
    }
}

/// TL-5. The last place before `before` on which the selection may rest, or
/// none.
pub closed spec fn spec_rest_before(rows: Seq<ListRow>, before: int) -> Option<int>
    decreases before,
{
    if before <= 0 || before > rows.len() {
        None
    } else if spec_rests(rows, before - 1) {
        Some(before - 1)
    } else {
        spec_rest_before(rows, before - 1)
    }
}

/// TL-4. The place of the selected row in a list, or none when nothing is
/// selected or the list holds no row the selection names.
pub closed spec fn spec_selected_place(rows: Seq<ListRow>, selected: Option<u64>) -> Option<int> {
    match selected {
        Some(key) => spec_place_of(rows, key, rows.len()),
        None => None,
    }
}

/// TL-18 (D82). Where `Next` and `Prev` go with nothing selected, by the
/// rows on screen. `Next` goes to the oldest row on screen on which the
/// selection may rest: the first such row at or after the screen's first
/// row. `Prev` goes to the newest one on screen: the last such row before
/// the screen's end. Where the screen holds no such row the same search
/// goes on past it, and where it finds none, `Next` goes to the newest row
/// of the list on which the selection may rest and `Prev` to the oldest.
/// With the rows on screen unknown both go to the newest.
pub closed spec fn spec_first_move(
    rows: Seq<ListRow>,
    screen: Option<Screen>,
    down: bool,
) -> Option<int> {
    let newest = spec_rest_before(rows, rows.len() as int);
    match screen {
        None => newest,
        Some(seen) => if down {
            match spec_rest_from(rows, seen.first as int) {
                Some(at) => Some(at),
                None => newest,
            }
        } else {
            match spec_rest_before(
                rows,
                if seen.end <= rows.len() {
                    seen.end as int
                } else {
                    rows.len() as int
                },
            ) {
                Some(at) => Some(at),
                None => spec_rest_from(rows, 0),
            }
        },
    }
}

/// TL-5 to TL-7, TL-18. Where the selection of a list goes on a move, by
/// its place. `Oldest` and `Newest` go to the first and the last row the
/// selection may rest on. `Next` and `Prev` go to the nearest such row after
/// and before the selected one, and stay where there is none. With nothing
/// selected, `Next` goes to the oldest row on screen and `Prev` to the
/// newest row on screen (D82). The rows on screen are read in no other
/// case.
pub closed spec fn spec_move(
    rows: Seq<ListRow>,
    selected: Option<u64>,
    screen: Option<Screen>,
    step: Move,
) -> Option<int> {
    let newest = spec_rest_before(rows, rows.len() as int);
    match step {
        Move::Oldest => spec_rest_from(rows, 0),
        Move::Newest => newest,
        Move::Next => match spec_selected_place(rows, selected) {
            Some(at) => match spec_rest_from(rows, at + 1) {
                Some(next) => Some(next),
                None => Some(at),
            },
            None => spec_first_move(rows, screen, true),
        },
        Move::Prev => match spec_selected_place(rows, selected) {
            Some(at) => match spec_rest_before(rows, at) {
                Some(prev) => Some(prev),
                None => Some(at),
            },
            None => spec_first_move(rows, screen, false),
        },
    }
}

/// TL-15. How many of the places from `from` up to `to` of a list the
/// selection may rest on. A place the list does not hold counts for
/// nothing.
pub closed spec fn spec_rests_between(rows: Seq<ListRow>, from: int, to: int) -> nat
    decreases to - from,
{
    if from >= to {
        0
    } else {
        spec_rests_between(rows, from, to - 1) + if spec_rests(rows, to - 1) {
            1nat
        } else {
            0nat
        }
    }
}

/// TL-15. A page of a timeline's list, in rows: as many as the selection
/// may rest on among the rows on screen, and one when the rows on screen
/// are not known or the selection may rest on none of them.
pub closed spec fn spec_page_rows(rows: Seq<ListRow>, screen: Option<Screen>) -> nat {
    match screen {
        Some(seen) => {
            let shown = spec_rests_between(rows, seen.first as int, seen.end as int);
            if shown == 0 {
                1
            } else {
                shown
            }
        },
        None => 1,
    }
}

/// TL-15. How many rows a paging key moves the selection: a page for
/// `Down` and `Up`, and half a page, rounded down and at least one row, for
/// `HalfDown` and `HalfUp`.
pub closed spec fn spec_page_stride(
    rows: Seq<ListRow>,
    screen: Option<Screen>,
    step: PageMove,
) -> nat {
    let page = spec_page_rows(rows, screen);
    match step {
        PageMove::Down | PageMove::Up => page,
        PageMove::HalfDown | PageMove::HalfUp => if page < 2 {
            1
        } else {
            page / 2
        },
    }
}

/// TL-16. Whether a paging key moves down the list, to newer rows.
pub closed spec fn spec_pages_down(step: PageMove) -> bool {
    step is Down || step is HalfDown
}

/// TL-16. Where `stride` moves to the next row lead from a place: each to
/// the nearest row after on which the selection may rest, and none past the
/// last such row.
pub closed spec fn spec_rows_down(rows: Seq<ListRow>, at: int, stride: nat) -> int
    decreases stride,
{
    if stride == 0 {
        at
    } else {
        match spec_rest_from(rows, at + 1) {
            Some(next) => spec_rows_down(rows, next, (stride - 1) as nat),
            None => at,
        }
    }
}

/// TL-16. Where `stride` moves to the previous row lead from a place: each
/// to the nearest row before on which the selection may rest, and none past
/// the first such row.
pub closed spec fn spec_rows_up(rows: Seq<ListRow>, at: int, stride: nat) -> int
    decreases stride,
{
    if stride == 0 {
        at
    } else {
        match spec_rest_before(rows, at) {
            Some(prev) => spec_rows_up(rows, prev, (stride - 1) as nat),
            None => at,
        }
    }
}

/// TL-15 to TL-17. Where the selection of a list goes on a paging key, by
/// its place. From the selected row it goes as many rows on which the
/// selection may rest as the key's stride, down or up, and stops at the
/// newest or the oldest such row. With nothing selected, or a selection
/// that names no row of the list, a key that pages down goes where `Next`
/// goes and one that pages up where `Prev` goes.
pub closed spec fn spec_page_move(
    rows: Seq<ListRow>,
    selected: Option<u64>,
    screen: Option<Screen>,
    step: PageMove,
) -> Option<int> {
    match spec_selected_place(rows, selected) {
        Some(at) => Some(
            if spec_pages_down(step) {
                spec_rows_down(rows, at, spec_page_stride(rows, screen, step))
            } else {
                spec_rows_up(rows, at, spec_page_stride(rows, screen, step))
            },
        ),
        None => spec_move(
            rows,
            selected,
            screen,
            if spec_pages_down(step) {
                Move::Next
            } else {
                Move::Prev
            },
        ),
    }
}

/// TL-9. The first place among the first `n` keys of a list that holds
/// `key`, or none.
pub closed spec fn spec_key_place(keys: Seq<u64>, key: u64, n: nat) -> Option<int>
    decreases n,
{
    if n == 0 || n > keys.len() {
        None
    } else {
        let before = spec_key_place(keys, key, (n - 1) as nat);
        if before is Some {
            before
        } else if keys[n - 1] == key {
            Some(n - 1)
        } else {
            None
        }
    }
}

/// TL-9. The nearest row at or after the place `from` of the list as it was
/// that is left in the list as it is, by its place there: the first of
/// `before`'s keys from `from` on that a row of `after` has on which the
/// selection may rest.
pub closed spec fn spec_left_from(before: Seq<u64>, after: Seq<ListRow>, from: int) -> Option<int>
    decreases before.len() - from,
{
    if from < 0 || from >= before.len() {
        None
    } else {
        match spec_place_of(after, before[from], after.len()) {
            Some(at) => Some(at),
            None => spec_left_from(before, after, from + 1),
        }
    }
}

/// TL-9. The nearest row before the place `to` of the list as it was that
/// is left in the list as it is, by its place there.
pub closed spec fn spec_left_before(before: Seq<u64>, after: Seq<ListRow>, to: int) -> Option<int>
    decreases to,
{
    if to <= 0 || to > before.len() {
        None
    } else {
        match spec_place_of(after, before[to - 1], after.len()) {
            Some(at) => Some(at),
            None => spec_left_before(before, after, to - 1),
        }
    }
}

/// TL-8 to TL-10. Where the selection stands once a list's rows have
/// changed, by its place in the list as it is. `before` holds the keys of
/// the list as it was, in order, and `after` the rows as they are. Nothing
/// selected stays nothing. A selected row that is still listed, and still
/// one the selection may rest on, stays selected wherever it stands. When
/// it is not, the selection goes to the nearest row after its old place
/// that is left, then to the nearest before it, and to none when no row is
/// left or the list as it was did not hold the selected row.
pub closed spec fn spec_selection_after(
    before: Seq<u64>,
    after: Seq<ListRow>,
    selected: Option<u64>,
) -> Option<int> {
    match selected {
        None => None,
        Some(key) => match spec_place_of(after, key, after.len()) {
            Some(at) => Some(at),
            None => match spec_key_place(before, key, before.len()) {
                None => None,
                Some(was) => match spec_left_from(before, after, was + 1) {
                    Some(at) => Some(at),
                    None => spec_left_before(before, after, was),
                },
            },
        },
    }
}

/// TL-11. Whether a place of a list is near its start: fewer than
/// [`PAGE_THRESHOLD`] rows on which the selection may rest (KS-35) stand
/// before it. Rows the selection may not rest on, those nothing draws
/// among them, are not counted, and a place at or past the list's end has
/// every row of the list before it.
pub closed spec fn spec_place_near_start(rows: Seq<ListRow>, place: usize) -> bool {
    spec_rests_between(rows, 0, place as int) < PAGE_THRESHOLD
}

/// TL-11. Whether what a panel shows is near the start of its list: the
/// list holds a row, and the first row on screen, or the selected row, is
/// near its start.
pub closed spec fn spec_near_start(rows: Seq<ListRow>, seen: PageSeen) -> bool {
    0 < rows.len() && ((seen.first_visible matches Some(place) && spec_place_near_start(
        rows,
        place,
    )) || (seen.selected matches Some(place) && spec_place_near_start(rows, place)))
}

/// TL-11. Whether a page of older rows is asked for: no request is
/// outstanding, the start of the timeline is not reached, and what the
/// panel shows is near the start of its list.
pub closed spec fn spec_page_due(watch: PageModel, rows: Seq<ListRow>, seen: PageSeen) -> bool {
    !watch.outstanding && !watch.start_reached && spec_near_start(rows, seen)
}

/// TL-11, TL-12. A watch after one look at the panel: a request is
/// outstanding once one is asked for, and the watch is otherwise as it was.
pub closed spec fn spec_page_step(
    watch: PageModel,
    rows: Seq<ListRow>,
    seen: PageSeen,
) -> PageModel {
    if spec_page_due(watch, rows, seen) {
        PageModel { outstanding: true, start_reached: false, stale: false }
    } else {
        watch
    }
}

/// TL-19 (D82). Whether the panel steps the watch again once an answer is
/// noted: the answer is to the outstanding request, and it says that the
/// page was loaded. A failed page, and an answer nobody waits for, step
/// nothing.
pub closed spec fn spec_steps_again(watch: PageModel, outcome: PageOutcome) -> bool {
    watch.outstanding && outcome is Loaded
}

/// TL-12, TL-13. A watch after the actor answered. An answer to an
/// outstanding request ends it, and marks the start reached when the answer
/// says so and the list was not replaced since the request. An answer
/// nobody waits for changes nothing.
pub closed spec fn spec_page_answered(watch: PageModel, outcome: PageOutcome) -> PageModel {
    if !watch.outstanding {
        watch
    } else {
        PageModel {
            outstanding: false,
            start_reached: watch.start_reached || (!watch.stale && outcome == PageOutcome::Loaded {
                reached_start: true,
            }),
            stale: false,
        }
    }
}

/// TL-13. A watch after the list was replaced: the start is not reached any
/// more, and the answer to a request that is outstanding is stale.
pub closed spec fn spec_page_replaced(watch: PageModel) -> PageModel {
    PageModel { outstanding: watch.outstanding, start_reached: false, stale: watch.outstanding }
}

/// How far from the start of its list a panel's first row on screen or its
/// selected row may stand before the panel asks for older rows (TL-11):
/// fewer than this many rows on which the selection may rest stand before
/// it. The event panel reads it from the end for newer rows (TL-20).
pub const PAGE_THRESHOLD: usize = 10;

/// One row of a timeline's list, as far as the selection reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListRow {
    /// The row's stable key in its timeline, an interned integer.
    pub key: u64,
    /// What the row shows (KS-35).
    pub kind: RowKind,
}

/// One diff of a timeline's list, by the names of `eyeball_im::VectorDiff`'s
/// variants (eyeball-im 0.9.1), with the places and the counts it carries.
/// The rows it carries stay in the shell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListDiff {
    /// `VectorDiff::Append`.
    Append {
        /// How many rows it appends.
        count: usize,
    },
    /// `VectorDiff::Clear`.
    Clear,
    /// `VectorDiff::PushFront`.
    PushFront,
    /// `VectorDiff::PushBack`.
    PushBack,
    /// `VectorDiff::PopFront`.
    PopFront,
    /// `VectorDiff::PopBack`.
    PopBack,
    /// `VectorDiff::Insert`.
    Insert {
        /// The place of the new row.
        index: usize,
    },
    /// `VectorDiff::Set`.
    Set {
        /// The place of the row that is replaced.
        index: usize,
    },
    /// `VectorDiff::Remove`.
    Remove {
        /// The place of the row that is removed.
        index: usize,
    },
    /// `VectorDiff::Truncate`.
    Truncate {
        /// How many rows remain.
        length: usize,
    },
    /// `VectorDiff::Reset`.
    Reset {
        /// How many rows the new list holds.
        count: usize,
    },
}

/// What the shell does with a panel's `ListState` for one diff (TL-1), by
/// the names of GPUI's calls (`gpui` 0.3.0, `src/elements/list.rs`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListCall {
    /// `splice(start..end, count)`: the rows of the range give way to
    /// `count` new ones.
    Splice {
        /// The first place of the range.
        start: usize,
        /// The place after the range's last.
        end: usize,
        /// How many rows take the range's place.
        count: usize,
    },
    /// `splice_focusable(index..index + 1, [handle])`: the row at `index` is
    /// replaced by one row, which takes the focus handle the replaced row
    /// held, if it held one.
    Replace {
        /// The place of the row.
        index: usize,
    },
    /// `reset(count)`: the whole list gives way to `count` rows.
    Reset {
        /// How many rows the list holds afterwards.
        count: usize,
    },
    /// No call: the diff changes nothing. The shell applies it to its
    /// mirror, where it changes nothing either.
    Nothing,
    /// No call, and the diff is not applied to the mirror: it names a place
    /// the list does not hold, so the stream is out of step with the list.
    Unfit,
}

/// The answer for one diff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListStep {
    /// The call on the list.
    pub call: ListCall,
    /// How many rows the list holds afterwards, to ask the next diff's call
    /// with.
    pub len: usize,
}

/// One move of a timeline's selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// To the next row, the one below (`j`).
    Next,
    /// To the previous row, the one above (`k`).
    Prev,
    /// To the oldest loaded row (`g g`).
    Oldest,
    /// To the newest row (`shift-g`).
    Newest,
}

/// The rows on screen in a timeline's list, for a paging key (TL-15): the
/// places from `first` up to `end`, the list's visible range. The places
/// are the mirror's, rows that nothing draws included, and `end` may lie
/// past the end of the list. The panel takes them from the rows its list
/// drew in its view in its latest layout of these rows, not from
/// `gpui` 0.3.0's `logical_scroll_top` and `bounds_for_item`, which
/// name no row on screen at the end of a list aligned to the bottom
/// (verification.md §36, reading 38).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    /// The place of the first row on screen.
    pub first: usize,
    /// The place after the last row on screen.
    pub end: usize,
}

/// One paging move of a timeline's selection (TL-15, TL-16).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageMove {
    /// Half a page down, to newer rows (`ctrl-d`).
    HalfDown,
    /// Half a page up, to older rows (`ctrl-u`).
    HalfUp,
    /// A page down (`pagedown`).
    Down,
    /// A page up (`pageup`).
    Up,
}

/// Where a timeline's selection rests.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Selected {
    /// The place of the selected row in the list.
    pub place: usize,
    /// Whether it is the newest row the selection may rest on: no such row
    /// stands after it. The list follows its tail only then.
    pub newest: bool,
}

/// What a panel shows, for the back-pagination trigger. The rows it counts
/// are passed beside it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PageSeen {
    /// The place of the first row on screen: the topmost row, whole or in
    /// part, that the list drew in its view in its latest layout, when
    /// that layout drew the rows passed beside it; `None` while the list
    /// has not been laid out with them. A row drawn because it holds focus
    /// off screen is not in the view (verification.md §36, reading 43).
    /// Never a place kept from a scroll event, and never `gpui`
    /// 0.3.14's `ListState::logical_scroll_top` alone, which answers the
    /// list's length, no row on screen, for a list aligned to the bottom
    /// that rests at its end (verification.md §36, reading 38).
    pub first_visible: Option<usize>,
    /// The place of the selected row, when one is selected.
    pub selected: Option<usize>,
}

/// How the actor answered a request for older rows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageOutcome {
    /// The request ended without an error.
    Loaded {
        /// Whether it hit the start of the timeline, as matrix-sdk-ui's
        /// `paginate_backwards` reports it.
        reached_start: bool,
    },
    /// The request failed.
    Failed,
}

/// What a [`PageWatch`] notes, as the specification reads it.
pub ghost struct PageModel {
    /// Whether a request for older rows is outstanding.
    pub outstanding: bool,
    /// Whether the start of the timeline is reached.
    pub start_reached: bool,
    /// Whether the list was replaced since the outstanding request was
    /// asked for.
    pub stale: bool,
}

/// What a timeline panel remembers of its requests for older rows (TL-11 to
/// TL-13). Its fields are private: a watch starts from [`PageWatch::idle`]
/// and changes only by its own steps.
pub struct PageWatch {
    /// Whether a request is outstanding.
    outstanding: bool,
    /// Whether the start of the timeline is reached.
    start_reached: bool,
    /// Whether the list was replaced since the outstanding request.
    stale: bool,
}

impl View for PageWatch {
    type V = PageModel;

    closed spec fn view(&self) -> PageModel {
        PageModel {
            outstanding: self.outstanding,
            start_reached: self.start_reached,
            stale: self.stale,
        }
    }
}

/// Decides the call on a timeline panel's list for one diff of its rows.
/// `len` is the number of rows the list holds before the diff, and the
/// answer's `len` the number after it. The shell asks before it applies the
/// diff to its mirror.
///
/// - TL-1: the call is the one the design's table gives for the diff's
///   variant: a splice at the place the diff names, a replacement that keeps
///   the row's focus handle for a set, a reset for a clear and for a reset.
///   A pop of an empty list and a truncation that cuts nothing call nothing.
/// - TL-2: a splice lies inside the list, and the number of rows after the
///   call is the number eyeball-im's `apply` leaves in the mirror.
/// - TL-3: a diff that does not fit the list is `Unfit`: an insert past the
///   end, a set or a remove of a place the list does not hold, or a list
///   longer than a `usize` counts. It changes nothing, and the shell applies
///   it to neither the mirror nor the list. Every other diff fits.
/// - TL-14: the function has no precondition and never panics.
pub fn list_call(len: usize, diff: ListDiff) -> (step: ListStep)
    ensures
        step.call == spec_list_call(len, diff),
        step.len == spec_len_after(len, diff),
        // TL-3. Refused exactly when the diff does not fit, and then
        // nothing changes.
        step.call is Unfit <==> !spec_fits(len, diff),
        step.call is Unfit || step.call is Nothing ==> step.len == len,
        // TL-2. A splice lies inside the list and leaves the rows outside
        // its range.
        step.call matches ListCall::Splice { start, end, count } ==> start <= end <= len && step.len
            == len - (end - start) + count,
        step.call matches ListCall::Replace { index } ==> index < len && step.len == len,
        step.call matches ListCall::Reset { count } ==> step.len == count,
{
    let unfit = ListStep { call: ListCall::Unfit, len };
    match diff {
        ListDiff::Append { count } => match len.checked_add(count) {
            Some(after) => ListStep {
                call: ListCall::Splice { start: len, end: len, count },
                len: after,
            },
            None => unfit,
        },
        ListDiff::Clear => ListStep { call: ListCall::Reset { count: 0 }, len: 0 },
        ListDiff::PushFront => match len.checked_add(1) {
            Some(after) => ListStep {
                call: ListCall::Splice { start: 0, end: 0, count: 1 },
                len: after,
            },
            None => unfit,
        },
        ListDiff::PushBack => match len.checked_add(1) {
            Some(after) => ListStep {
                call: ListCall::Splice { start: len, end: len, count: 1 },
                len: after,
            },
            None => unfit,
        },
        ListDiff::PopFront => if len == 0 {
            ListStep { call: ListCall::Nothing, len }
        } else {
            ListStep { call: ListCall::Splice { start: 0, end: 1, count: 0 }, len: len - 1 }
        },
        ListDiff::PopBack => if len == 0 {
            ListStep { call: ListCall::Nothing, len }
        } else {
            ListStep { call: ListCall::Splice { start: len - 1, end: len, count: 0 }, len: len - 1 }
        },
        ListDiff::Insert { index } => if index <= len && len < usize::MAX {
            ListStep { call: ListCall::Splice { start: index, end: index, count: 1 }, len: len + 1 }
        } else {
            unfit
        },
        ListDiff::Set { index } => if index < len {
            ListStep { call: ListCall::Replace { index }, len }
        } else {
            unfit
        },
        ListDiff::Remove { index } => if index < len {
            ListStep {
                call: ListCall::Splice { start: index, end: index + 1, count: 0 },
                len: len - 1,
            }
        } else {
            unfit
        },
        ListDiff::Truncate { length } => if length >= len {
            ListStep { call: ListCall::Nothing, len }
        } else {
            ListStep { call: ListCall::Splice { start: length, end: len, count: 0 }, len: length }
        },
        ListDiff::Reset { count } => ListStep { call: ListCall::Reset { count }, len: count },
    }
}

/// The place of the row a selection names (TL-4).
fn place_of(rows: &[ListRow], key: u64) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < rows@.len() && spec_place_of(rows@, key, rows@.len())
            == Some(at as int),
        place is None ==> spec_place_of(rows@, key, rows@.len()) is None,
{
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows@.len(),
            forall|i: int|
                0 <= i < at ==> !((#[trigger] rows@[i]).key == key && spec_rests(rows@, i)),
        decreases rows.len() - at,
    {
        let row = rows[at];
        if row.key == key && selectable(row.kind) {
            proof {
                lemma_tl4_place_among_the_first(rows@, key, rows@.len());
            }
            return Some(at);
        }
        at += 1;
    }
    proof {
        lemma_tl4_place_among_the_first(rows@, key, rows@.len());
    }
    None
}

/// The first place at or after `from` on which the selection may rest
/// (TL-5).
fn rest_from(rows: &[ListRow], from: usize) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> from <= at < rows@.len() && spec_rest_from(rows@, from as int)
            == Some(at as int),
        place is None ==> spec_rest_from(rows@, from as int) is None,
{
    let mut at: usize = from;
    while at < rows.len()
        invariant
            from <= at,
            spec_rest_from(rows@, from as int) == spec_rest_from(rows@, at as int),
        decreases rows.len() - at,
    {
        if selectable(rows[at].kind) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The last place before `before` on which the selection may rest (TL-5).
fn rest_before(rows: &[ListRow], before: usize) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < before && at < rows@.len() && spec_rest_before(
            rows@,
            before as int,
        ) == Some(at as int),
        place is None ==> spec_rest_before(rows@, before as int) is None,
{
    if before > rows.len() {
        return None;
    }
    let mut at: usize = before;
    while at > 0
        invariant
            at <= before <= rows@.len(),
            spec_rest_before(rows@, before as int) == spec_rest_before(rows@, at as int),
        decreases at,
    {
        at -= 1;
        if selectable(rows[at].kind) {
            return Some(at);
        }
    }
    None
}

/// The selection at a place, with whether it is the newest row the
/// selection may rest on (TL-7).
fn rests_at(rows: &[ListRow], place: Option<usize>) -> (to: Option<Selected>)
    ensures
        place is None ==> to is None,
        place matches Some(at) ==> (at >= rows@.len() ==> to is None),
        place matches Some(at) ==> (at < rows@.len() ==> (to matches Some(s) && s.place == at && (
        s.newest <==> spec_rest_from(rows@, at + 1) is None))),
{
    match place {
        Some(at) if at < rows.len() => Some(
            Selected { place: at, newest: rest_from(rows, at + 1).is_none() },
        ),
        _ => None,
    }
}

/// Finds the selected row in a timeline's list, to give it the focus
/// handle, reveal it and mark it. `rows` holds the rows of the panel's list
/// in order, oldest first, and `selected` the key of the selected row, or
/// `None` for no selection.
///
/// - TL-4: the answer is the place of the first row with the selected key
///   on which the selection may rest (KS-35). It is none when nothing is
///   selected and when the list holds no such row, so a key whose row the
///   selection may not rest on selects nothing.
/// - TL-7: `newest` is true exactly when no row on which the selection may
///   rest stands after the answer.
/// - TL-14: the function has no precondition and never panics.
pub fn selection_place(rows: &[ListRow], selected: Option<u64>) -> (at: Option<Selected>)
    ensures
        at matches Some(s) ==> spec_selected_place(rows@, selected) == Some(s.place as int),
        at is None ==> spec_selected_place(rows@, selected) is None,
        // TL-4. The row has the selected key, the selection may rest on it,
        // and no row before it is such a row.
        at matches Some(s) ==> spec_rests(rows@, s.place as int) && selected == Some(
            rows@[s.place as int].key,
        ) && forall|i: int|
            0 <= i < s.place ==> !(Some((#[trigger] rows@[i]).key) == selected && spec_rests(
                rows@,
                i,
            )),
        at is None <==> forall|i: int|
            0 <= i < rows@.len() ==> !(Some((#[trigger] rows@[i]).key) == selected && spec_rests(
                rows@,
                i,
            )),
        // TL-7. Whether it is the newest such row.
        at matches Some(s) ==> (s.newest <==> forall|i: int|
            s.place < i < rows@.len() ==> !spec_rests(rows@, i)),
{
    let place = match selected {
        Some(key) => place_of(rows, key),
        None => None,
    };
    proof {
        if let Some(key) = selected {
            lemma_tl4_the_selected_row_is_the_first_of_its_key(rows@, key);
        }
        if let Some(at) = place {
            lemma_tl5_the_nearest_row_on_either_side(rows@, at + 1);
        }
    }
    rests_at(rows, place)
}

/// Decides where a timeline's selection goes on a move. `rows` holds the
/// rows of the panel's list in order, oldest first; `selected` the key of
/// the selected row, or `None` for no selection; and `screen` the rows on
/// screen when the key is pressed, as the list has them then, or `None`
/// when the panel does not know them.
///
/// - TL-4: the answer is a row on which the selection may rest (KS-35), by
///   its place, and none exactly when the list holds no such row.
/// - TL-5: `Next` goes to the nearest row after the selected one on which
///   the selection may rest, and `Prev` to the nearest before it; at the
///   newest and at the oldest such row the selection stays, so neither
///   wraps.
/// - TL-6: `Oldest` goes to the first row on which the selection may rest
///   and `Newest` to the last, whatever is selected and whatever is on
///   screen.
/// - TL-18 (D82): with nothing selected, or a selection that names no row
///   of the list, `Next` goes to the oldest row on screen on which the
///   selection may rest and `Prev` to the newest such row on screen. Where
///   the screen holds no such row, `Next` goes to the nearest one after it
///   and `Prev` to the nearest before it, and where there is none on that
///   side, to the nearest on the other. With the rows on screen unknown
///   both go where `Newest` goes. With a row selected the rows on screen
///   are not read.
/// - TL-7: `newest` is true exactly when no row on which the selection may
///   rest stands after the answer.
/// - TL-14: the function has no precondition and never panics.
pub fn move_selection(
    rows: &[ListRow],
    selected: Option<u64>,
    screen: Option<Screen>,
    step: Move,
) -> (to: Option<Selected>)
    ensures
        to matches Some(s) ==> spec_move(rows@, selected, screen, step) == Some(s.place as int),
        to is None ==> spec_move(rows@, selected, screen, step) is None,
        // TL-4. The selection rests on a row it may rest on, and on none
        // exactly when there is no such row.
        to matches Some(s) ==> spec_rests(rows@, s.place as int),
        to is None <==> forall|i: int| 0 <= i < rows@.len() ==> !spec_rests(rows@, i),
        // TL-7. Whether it is the newest such row.
        to matches Some(s) ==> (s.newest <==> forall|i: int|
            s.place < i < rows@.len() ==> !spec_rests(rows@, i)),
        // TL-6. The ends.
        step is Oldest ==> (to matches Some(s) ==> forall|i: int|
            0 <= i < s.place ==> !spec_rests(rows@, i)),
        step is Newest ==> (to matches Some(s) ==> s.newest),
        // TL-5. From the selected row, one row on or back, with no row the
        // selection may rest on passed over, and no wrapping.
        spec_selected_place(rows@, selected) matches Some(at) ==> (to matches Some(s) ==> {
            &&& step is Next ==> at <= s.place && (forall|i: int|
                at < i < s.place ==> !spec_rests(rows@, i)) && (s.place == at ==> s.newest)
            &&& step is Prev ==> s.place <= at && (forall|i: int|
                s.place < i < at ==> !spec_rests(rows@, i)) && (s.place == at ==> forall|i: int|
                0 <= i < at ==> !spec_rests(rows@, i))
        }),
        // TL-18. From no selection and with the rows on screen unknown, to
        // the newest row.
        spec_selected_place(rows@, selected) is None && (step is Next || step is Prev)
            && screen is None ==> (to matches Some(s) ==> s.newest),
        // TL-18. From no selection, `Next`: the first row at or after the
        // screen's first row on which the selection may rest, and the
        // newest such row of the list when there is none there.
        spec_selected_place(rows@, selected) is None && step is Next ==> (screen matches Some(seen)
            ==> (to matches Some(s) ==> (seen.first <= s.place && forall|i: int|
            seen.first <= i < s.place ==> !spec_rests(rows@, i)) || (s.newest && forall|i: int|
            seen.first <= i < rows@.len() ==> !spec_rests(rows@, i)))),
        // TL-18. From no selection, `Prev`: the last row before the screen's
        // end on which the selection may rest, and the oldest such row of
        // the list when there is none there.
        spec_selected_place(rows@, selected) is None && step is Prev ==> (screen matches Some(seen)
            ==> (to matches Some(s) ==> (s.place < seen.end && forall|i: int|
            s.place < i < seen.end ==> !spec_rests(rows@, i)) || ((forall|i: int|
            0 <= i < seen.end ==> !spec_rests(rows@, i)) && forall|i: int|
            0 <= i < s.place ==> !spec_rests(rows@, i)))),
        // TL-18. With a row selected, and for the ends, the rows on screen
        // are not read.
        spec_selected_place(rows@, selected) is Some || step is Oldest || step is Newest
            ==> spec_move(rows@, selected, screen, step) == spec_move(rows@, selected, None, step),
{
    let len = rows.len();
    let current = match selected {
        Some(key) => place_of(rows, key),
        None => None,
    };
    let place = match step {
        Move::Oldest => rest_from(rows, 0),
        Move::Newest => rest_before(rows, len),
        Move::Next => match current {
            Some(at) => Some(rest_from(rows, at + 1).unwrap_or(at)),
            None => first_move(rows, screen, true),
        },
        Move::Prev => match current {
            Some(at) => Some(rest_before(rows, at).unwrap_or(at)),
            None => first_move(rows, screen, false),
        },
    };
    proof {
        lemma_tl5_a_move_goes_to_the_nearest_row(rows@, selected, screen, step);
        lemma_tl18_first_move(rows@, screen, true);
        lemma_tl18_first_move(rows@, screen, false);
        if let Some(at) = place {
            lemma_tl5_the_nearest_row_on_either_side(rows@, at + 1);
        }
    }
    rests_at(rows, place)
}

/// Where `Next` or `Prev` goes with nothing selected, by the rows on screen
/// (TL-18).
fn first_move(rows: &[ListRow], screen: Option<Screen>, down: bool) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < rows@.len() && spec_first_move(rows@, screen, down) == Some(
            at as int,
        ),
        place is None ==> spec_first_move(rows@, screen, down) is None,
{
    match screen {
        None => rest_before(rows, rows.len()),
        Some(seen) => if down {
            let found = rest_from(rows, seen.first);
            if found.is_some() {
                found
            } else {
                rest_before(rows, rows.len())
            }
        } else {
            let end = if seen.end <= rows.len() {
                seen.end
            } else {
                rows.len()
            };
            let found = rest_before(rows, end);
            if found.is_some() {
                found
            } else {
                rest_from(rows, 0)
            }
        },
    }
}

/// How many places from `first` up to `end` of a list the selection may
/// rest on, as a count the code can hold (TL-15).
fn rests_between(rows: &[ListRow], first: usize, end: usize) -> (count: usize)
    ensures
        count as int == spec_rests_between(rows@, first as int, end as int),
{
    let stop = if end <= rows.len() {
        end
    } else {
        rows.len()
    };
    let mut at: usize = first;
    let mut count: usize = 0;
    while at < stop
        invariant
            first <= at,
            stop <= rows@.len(),
            stop <= end,
            at <= stop || at == first,
            count as int == spec_rests_between(rows@, first as int, at as int),
            count <= at - first,
        decreases stop - at,
    {
        if selectable(rows[at].kind) {
            count += 1;
        }
        at += 1;
    }
    proof {
        if first < end && at >= rows@.len() {
            lemma_tl15_past_the_list(rows@, first as int, at as int, end as int);
        }
    }
    count
}

/// The stride of a paging key, as a count the code can hold (TL-15).
fn page_stride(rows: &[ListRow], screen: Option<Screen>, step: PageMove) -> (stride: usize)
    ensures
        stride as int == spec_page_stride(rows@, screen, step),
{
    let page = match screen {
        Some(seen) => {
            let shown = rests_between(rows, seen.first, seen.end);
            if shown == 0 {
                1
            } else {
                shown
            }
        },
        None => 1,
    };
    match step {
        PageMove::Down | PageMove::Up => page,
        PageMove::HalfDown | PageMove::HalfUp => if page < 2 {
            1
        } else {
            page / 2
        },
    }
}

/// Where `stride` moves to the next row lead from a place (TL-16).
fn rows_down(rows: &[ListRow], at: usize, stride: usize) -> (to: usize)
    requires
        at < rows@.len(),
    ensures
        to < rows@.len(),
        to as int == spec_rows_down(rows@, at as int, stride as nat),
{
    let len = rows.len();
    let mut to = at;
    let mut left = stride;
    while left > 0 && to + 1 < len
        invariant
            len == rows@.len(),
            to < rows@.len(),
            spec_rows_down(rows@, at as int, stride as nat) == spec_rows_down(
                rows@,
                to as int,
                left as nat,
            ),
        decreases left,
    {
        if let Some(next) = rest_from(rows, to + 1) {
            to = next;
            left -= 1;
        } else {
            return to;
        }
    }
    proof {
        if left > 0 {
            assert(spec_rest_from(rows@, to + 1) is None);
        }
    }
    to
}

/// Where `stride` moves to the previous row lead from a place (TL-16).
fn rows_up(rows: &[ListRow], at: usize, stride: usize) -> (to: usize)
    requires
        at < rows@.len(),
    ensures
        to < rows@.len(),
        to as int == spec_rows_up(rows@, at as int, stride as nat),
{
    let mut to = at;
    let mut left = stride;
    while left > 0
        invariant
            to < rows@.len(),
            spec_rows_up(rows@, at as int, stride as nat) == spec_rows_up(
                rows@,
                to as int,
                left as nat,
            ),
        decreases left,
    {
        if let Some(prev) = rest_before(rows, to) {
            to = prev;
            left -= 1;
        } else {
            return to;
        }
    }
    to
}

/// Decides where a timeline's selection goes on a paging key: half a page
/// or a page, down or up. `rows` holds the rows of the panel's list in
/// order, oldest first; `selected` the key of the selected row, or `None`;
/// and `screen` the rows on screen when the key is pressed, as the list has
/// them then, or `None` when the panel does not know them.
///
/// - TL-15: a page is as many rows as the selection may rest on among the
///   rows on screen, and one row when the rows on screen are not known or
///   hold no such row. `Down` and `Up` move a page; `HalfDown` and `HalfUp`
///   half a page, rounded down, and at least one row.
/// - TL-16: from the selected row the selection goes that many rows on
///   which it may rest, down or up, counting no other row, and stops at the
///   newest or the oldest such row: no paging key wraps.
/// - TL-17: with nothing selected, or a selection that names no row of the
///   list, a key that pages down goes where `Next` goes and one that pages
///   up where `Prev` goes ([`move_selection`]), so the first press selects
///   and does not page.
/// - TL-4, TL-7: the answer is a row on which the selection may rest, none
///   exactly when the list holds no such row, and `newest` says whether it
///   is the newest such row.
/// - TL-14: the function has no precondition and never panics.
pub fn page_selection(
    rows: &[ListRow],
    selected: Option<u64>,
    screen: Option<Screen>,
    step: PageMove,
) -> (to: Option<Selected>)
    ensures
        to matches Some(s) ==> spec_page_move(rows@, selected, screen, step) == Some(
            s.place as int,
        ),
        to is None ==> spec_page_move(rows@, selected, screen, step) is None,
        // TL-4. The selection rests on a row it may rest on, and on none
        // exactly when there is no such row.
        to matches Some(s) ==> spec_rests(rows@, s.place as int),
        to is None <==> forall|i: int| 0 <= i < rows@.len() ==> !spec_rests(rows@, i),
        // TL-7. Whether it is the newest such row.
        to matches Some(s) ==> (s.newest <==> forall|i: int|
            s.place < i < rows@.len() ==> !spec_rests(rows@, i)),
        // TL-16. From the selected row, down: no more rows the selection
        // may rest on are passed than the stride, and fewer only at the
        // newest such row.
        spec_selected_place(rows@, selected) matches Some(at) ==> (to matches Some(s) ==> (
        step is Down || step is HalfDown) ==> at <= s.place && spec_rests_between(
            rows@,
            at + 1,
            s.place + 1,
        ) <= spec_page_stride(rows@, screen, step) && (spec_rests_between(
            rows@,
            at + 1,
            s.place + 1,
        ) == spec_page_stride(rows@, screen, step) || s.newest)),
        // TL-16. And up: the same, and fewer only at the oldest such row.
        spec_selected_place(rows@, selected) matches Some(at) ==> (to matches Some(s) ==> (
        step is Up || step is HalfUp) ==> s.place <= at && spec_rests_between(
            rows@,
            s.place as int,
            at,
        ) <= spec_page_stride(rows@, screen, step) && (spec_rests_between(rows@, s.place as int, at)
            == spec_page_stride(rows@, screen, step) || forall|i: int|
            0 <= i < s.place ==> !spec_rests(rows@, i))),
        // TL-17. From no selection, as `Next` and `Prev` go.
        spec_selected_place(rows@, selected) is None ==> (to matches Some(s) ==> ((step is Down
            || step is HalfDown) ==> spec_move(rows@, selected, screen, Move::Next) == Some(
            s.place as int,
        )) && ((step is Up || step is HalfUp) ==> spec_move(rows@, selected, screen, Move::Prev)
            == Some(s.place as int))),
{
    let down = matches!(step, PageMove::Down | PageMove::HalfDown);
    let current = match selected {
        Some(key) => place_of(rows, key),
        None => None,
    };
    let place = match current {
        Some(at) => {
            let stride = page_stride(rows, screen, step);
            Some(
                if down {
                    rows_down(rows, at, stride)
                } else {
                    rows_up(rows, at, stride)
                },
            )
        },
        None => first_move(rows, screen, down),
    };
    proof {
        lemma_tl5_a_move_goes_to_the_nearest_row(rows@, selected, screen, Move::Next);
        lemma_tl5_a_move_goes_to_the_nearest_row(rows@, selected, screen, Move::Prev);
        if let Some(key) = selected {
            lemma_tl4_place_among_the_first(rows@, key, rows@.len());
        }
        if let Some(at) = current {
            let stride = spec_page_stride(rows@, screen, step);
            lemma_tl16_rows_down(rows@, at as int, stride);
            lemma_tl16_rows_up(rows@, at as int, stride);
        }
        if let Some(at) = place {
            lemma_tl5_the_nearest_row_on_either_side(rows@, at + 1);
        }
    }
    rests_at(rows, place)
}

/// The first place of a list of keys that holds `key` (TL-9).
fn key_place(keys: &[u64], key: u64) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < keys@.len() && spec_key_place(keys@, key, keys@.len())
            == Some(at as int),
        place is None ==> spec_key_place(keys@, key, keys@.len()) is None,
{
    let mut at: usize = 0;
    while at < keys.len()
        invariant
            at <= keys@.len(),
            forall|i: int| 0 <= i < at ==> keys@[i] != key,
        decreases keys.len() - at,
    {
        if keys[at] == key {
            proof {
                lemma_tl9_key_among_the_first(keys@, key, keys@.len());
            }
            return Some(at);
        }
        at += 1;
    }
    proof {
        lemma_tl9_key_among_the_first(keys@, key, keys@.len());
    }
    None
}

/// The nearest row at or after the place `from` of the list as it was that
/// is left in the list as it is (TL-9).
fn left_from(before: &[u64], after: &[ListRow], from: usize) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < after@.len() && spec_left_from(before@, after@, from as int)
            == Some(at as int),
        place is None ==> spec_left_from(before@, after@, from as int) is None,
{
    let mut at: usize = from;
    while at < before.len()
        invariant
            from <= at,
            spec_left_from(before@, after@, from as int) == spec_left_from(
                before@,
                after@,
                at as int,
            ),
        decreases before.len() - at,
    {
        let found = place_of(after, before[at]);
        if found.is_some() {
            return found;
        }
        at += 1;
    }
    None
}

/// The nearest row before the place `to` of the list as it was that is left
/// in the list as it is (TL-9).
fn left_before(before: &[u64], after: &[ListRow], to: usize) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < after@.len() && spec_left_before(before@, after@, to as int)
            == Some(at as int),
        place is None ==> spec_left_before(before@, after@, to as int) is None,
{
    if to > before.len() {
        return None;
    }
    let mut at: usize = to;
    while at > 0
        invariant
            at <= to <= before@.len(),
            spec_left_before(before@, after@, to as int) == spec_left_before(
                before@,
                after@,
                at as int,
            ),
        decreases at,
    {
        at -= 1;
        let found = place_of(after, before[at]);
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Decides where a timeline's selection stands once its rows have changed:
/// after a batch of diffs, and after a change of what the rows show.
/// `before` holds the keys of the list's rows as they were, in order;
/// `after` the rows as they are; and `selected` the key of the selected
/// row, or `None`.
///
/// - TL-8: nothing selected stays nothing. A selected row that the list
///   still holds as a row the selection may rest on stays selected, wherever
///   it stands now: the answer is its place.
/// - TL-9: when the selected row is gone, or is no longer a row the
///   selection may rest on, the selection goes to the nearest row that
///   stood after it in the list as it was and is left in the list as it is;
///   when none is, to the nearest that stood before it and is left.
/// - TL-10: when no row of the list as it was is left, or that list did not
///   hold the selected row, the answer is none: the selection never goes to
///   a row the old list did not hold.
/// - TL-4, TL-7: the answer is a row on which the selection may rest, and
///   `newest` says whether it is the newest such row.
/// - TL-14: the function has no precondition and never panics.
pub fn selection_after(before: &[u64], after: &[ListRow], selected: Option<u64>) -> (to: Option<
    Selected,
>)
    ensures
        to matches Some(s) ==> spec_selection_after(before@, after@, selected) == Some(
            s.place as int,
        ),
        to is None ==> spec_selection_after(before@, after@, selected) is None,
        // TL-4, TL-7. A row the selection may rest on, and whether it is
        // the newest.
        to matches Some(s) ==> spec_rests(after@, s.place as int),
        to matches Some(s) ==> (s.newest <==> forall|i: int|
            s.place < i < after@.len() ==> !spec_rests(after@, i)),
        // TL-8. Nothing selected stays nothing, and a selected row that is
        // left stays selected.
        selected is None ==> to is None,
        selected matches Some(key) ==> (forall|i: int|
            0 <= i < after@.len() && (#[trigger] after@[i]).key == key && spec_rests(after@, i)
                ==> (to matches Some(s) && after@[s.place as int].key == key && s.place <= i)),
        // TL-10. The answer is the selected row or a row the list held
        // before: a row that is new to the list is never selected.
        to matches Some(s) ==> (selected matches Some(key) ==> after@[s.place as int].key == key
            || exists|j: int| 0 <= j < before@.len() && before@[j] == after@[s.place as int].key),
{
    let place = match selected {
        None => None,
        Some(key) => {
            let here = place_of(after, key);
            if here.is_some() {
                here
            } else {
                match key_place(before, key) {
                    None => None,
                    Some(was) => {
                        proof {
                            assert(before@.len() == before.len());
                        }
                        let newer = left_from(before, after, was + 1);
                        if newer.is_some() {
                            newer
                        } else {
                            left_before(before, after, was)
                        }
                    },
                }
            }
        },
    };
    proof {
        if let Some(key) = selected {
            lemma_tl4_the_selected_row_is_the_first_of_its_key(after@, key);
            lemma_tl10_the_row_found_is_left(before@, after@, key);
        }
        if let Some(at) = place {
            lemma_tl5_the_nearest_row_on_either_side(after@, at + 1);
        }
    }
    rests_at(after, place)
}

impl PageWatch {
    /// A watch with no request outstanding, for a timeline whose start is
    /// not reached.
    pub fn idle() -> (watch: PageWatch)
        ensures
            watch@ == (PageModel { outstanding: false, start_reached: false, stale: false }),
    {
        PageWatch { outstanding: false, start_reached: false, stale: false }
    }

    /// Decides whether a timeline panel asks its account's actor for older
    /// rows now. `rows` are the mirror's rows as they are now, each with
    /// its key and the kind the panel draws it by (KS-35), as
    /// [`move_selection`] takes them. `seen` is what the panel shows: the
    /// place of the first row on screen, as the list's latest layout of
    /// these rows drew it, and the place of the selected row as it is now.
    ///
    /// The shell asks after each layout of a panel's list that drew other
    /// places or other rows than that panel's previous step saw, its first
    /// layout included; at once after a move of the selection; and after
    /// an answer for which [`PageWatch::answered`] says so (TL-19, D82);
    /// and at no other time: not after a failed page, not on a timer, and
    /// not on a frame that drew what the previous step saw. So a request
    /// goes out only when what the panel shows changed, on a move, or on a
    /// page that was loaded, and a failed request is not asked for again by
    /// its own answer. The watch belongs to the timeline, not to a panel:
    /// where several panels show one timeline, a step after an answer is
    /// taken for each of them, each with what it shows. Each step reads the
    /// first row on screen as drawn then, so a page whose rows arrived
    /// before its answer is judged by where those rows put the screen.
    /// Requests that the steps of one frame ask of several accounts go out
    /// one after another by `fan_out_schedule` (D11; verification.md §36,
    /// readings 41 and 42).
    ///
    /// - TL-11: a page is asked for exactly when no request is outstanding,
    ///   the start of the timeline is not reached, the list holds a row,
    ///   and fewer than [`PAGE_THRESHOLD`] rows on which the selection may
    ///   rest stand before the first row on screen or before the selected
    ///   row. Rows the selection may not rest on are not counted, so rows
    ///   nothing draws in front of the oldest message hold nothing back.
    /// - TL-12: once a page is asked for, a request is outstanding, and
    ///   while one is outstanding none is asked for: one request at a time.
    ///   A step that asks for nothing leaves the watch as it was.
    /// - TL-14: the function has no precondition and never panics.
    pub fn step(&mut self, rows: &[ListRow], seen: PageSeen) -> (ask: bool)
        ensures
            ask == spec_page_due(old(self)@, rows@, seen),
            final(self)@ == spec_page_step(old(self)@, rows@, seen),
            // TL-11 again, over the places. Never for a list with no row,
            // never for a panel that shows neither, and never past the
            // start.
            ask ==> 0 < rows@.len() && (seen.first_visible is Some || seen.selected is Some),
            ask ==> !old(self)@.start_reached,
            // TL-11. A place with no row the selection may rest on before
            // it asks: the oldest such row, and a screen above it.
            !old(self)@.outstanding && !old(self)@.start_reached && 0 < rows@.len() && (
            seen.selected matches Some(place) && forall|i: int|
                0 <= i < place ==> !spec_rests(rows@, i)) ==> ask,
            !old(self)@.outstanding && !old(self)@.start_reached && 0 < rows@.len() && (
            seen.first_visible matches Some(place) && forall|i: int|
                0 <= i < place ==> !spec_rests(rows@, i)) ==> ask,
            // TL-11. Every place among the first ten rows asks.
            !old(self)@.outstanding && !old(self)@.start_reached && 0 < rows@.len() && ((
            seen.selected matches Some(place) && place < PAGE_THRESHOLD) || (
            seen.first_visible matches Some(place) && place < PAGE_THRESHOLD)) ==> ask,
            // TL-11. Where the selection may rest on each of the first ten
            // rows, only a place among them asks.
            ask && (forall|i: int| 0 <= i < PAGE_THRESHOLD ==> spec_rests(rows@, i)) ==> (
            seen.first_visible matches Some(place) && place < PAGE_THRESHOLD) || (
            seen.selected matches Some(place) && place < PAGE_THRESHOLD),
            // TL-12. One request at a time.
            ask ==> !old(self)@.outstanding && final(self)@.outstanding,
            old(self)@.outstanding ==> !ask,
            !ask ==> final(self)@ == old(self)@,
    {
        let len = rows.len();
        let visible_near = match seen.first_visible {
            Some(place) => rests_between(rows, 0, place) < PAGE_THRESHOLD,
            None => false,
        };
        let selected_near = match seen.selected {
            Some(place) => rests_between(rows, 0, place) < PAGE_THRESHOLD,
            None => false,
        };
        proof {
            if let Some(place) = seen.first_visible {
                lemma_tl11_near_a_place(rows@, place);
            }
            if let Some(place) = seen.selected {
                lemma_tl11_near_a_place(rows@, place);
            }
        }
        let ask = !self.outstanding && !self.start_reached && 0 < len && (visible_near
            || selected_near);
        if ask {
            self.outstanding = true;
            self.stale = false;
        }
        ask
    }

    /// Whether a request for older rows is outstanding, so that an answer
    /// is still to come (TL-12).
    pub fn waits(&self) -> (waits: bool)
        ensures
            waits == self@.outstanding,
    {
        self.outstanding
    }

    /// Notes the actor's answer to a request for older rows, and says
    /// whether the shell steps the watch again now.
    ///
    /// - TL-12: the answer ends the outstanding request, whatever it says,
    ///   so a failed request may be asked for again at a later step.
    /// - TL-13: the start of the timeline counts as reached when the answer
    ///   says so and the list was not replaced since the request was asked
    ///   for. An answer nobody waits for changes nothing.
    /// - TL-19 (D82): `again` is true exactly when the answer is to the
    ///   outstanding request and says that the page was loaded. The shell
    ///   then calls [`PageWatch::step`] once for every panel that shows the
    ///   timeline, each with the rows and what that panel shows then, with
    ///   a row selected or none, so that loading goes on when the page's
    ///   rows arrived before its answer, in whichever panel is near the
    ///   start. After the first step that asks, the others ask nothing
    ///   (TL-12).
    ///   After a failed page, and after an answer nobody waits for, it does
    ///   not step: a page that fails is not asked for again at once.
    /// - TL-14: the function has no precondition and never panics.
    pub fn answered(&mut self, outcome: PageOutcome) -> (again: bool)
        ensures
            final(self)@ == spec_page_answered(old(self)@, outcome),
            // TL-19. Step again exactly after a loaded page that was waited
            // for.
            again == spec_steps_again(old(self)@, outcome),
            again <==> old(self)@.outstanding && !(outcome is Failed),
            outcome is Failed ==> !again,
            // TL-12. No request is outstanding afterwards.
            !final(self)@.outstanding,
            // TL-13. The start is newly reached only by an answer that says
            // so, to a request made since the list was last replaced.
            final(self)@.start_reached && !old(self)@.start_reached ==> old(self)@.outstanding
                && !old(self)@.stale && outcome == (PageOutcome::Loaded { reached_start: true }),
    {
        let again = self.outstanding && matches!(outcome, PageOutcome::Loaded { .. });
        if self.outstanding {
            let reached = match outcome {
                PageOutcome::Loaded { reached_start } => reached_start,
                PageOutcome::Failed => false,
            };
            if reached && !self.stale {
                self.start_reached = true;
            }
            self.outstanding = false;
            self.stale = false;
        }
        again
    }

    /// Notes that the list was replaced: a batch held a clear or a reset
    /// (EF-10), after which the list holds the room's newest rows alone.
    ///
    /// - TL-13: the start of the timeline is not reached any more, and the
    ///   answer to a request that is outstanding will not mark it reached.
    /// - TL-12: an outstanding request stays outstanding.
    /// - TL-14: the function has no precondition and never panics.
    pub fn replaced(&mut self)
        ensures
            final(self)@ == spec_page_replaced(old(self)@),
            !final(self)@.start_reached,
            final(self)@.outstanding == old(self)@.outstanding,
    {
        self.start_reached = false;
        self.stale = self.outstanding;
    }
}

/// TL-1. The table: the call for each diff that fits a list of `len` rows.
pub proof fn lemma_tl1_the_call_for_each_diff(len: usize, index: usize, count: usize)
    ensures
        len + count <= usize::MAX ==> spec_list_call(len, ListDiff::Append { count }) == (
        ListCall::Splice { start: len, end: len, count }),
        spec_list_call(len, ListDiff::Clear) == (ListCall::Reset { count: 0 }),
        len < usize::MAX ==> spec_list_call(len, ListDiff::PushFront) == (ListCall::Splice {
            start: 0,
            end: 0,
            count: 1,
        }) && spec_list_call(len, ListDiff::PushBack) == (ListCall::Splice {
            start: len,
            end: len,
            count: 1,
        }),
        len > 0 ==> spec_list_call(len, ListDiff::PopFront) == (ListCall::Splice {
            start: 0,
            end: 1,
            count: 0,
        }) && spec_list_call(len, ListDiff::PopBack) == (ListCall::Splice {
            start: (len - 1) as usize,
            end: len,
            count: 0,
        }),
        spec_list_call(0, ListDiff::PopFront) == ListCall::Nothing,
        spec_list_call(0, ListDiff::PopBack) == ListCall::Nothing,
        index <= len < usize::MAX ==> spec_list_call(len, ListDiff::Insert { index }) == (
        ListCall::Splice { start: index, end: index, count: 1 }),
        index < len ==> spec_list_call(len, ListDiff::Set { index }) == (ListCall::Replace {
            index,
        }) && spec_list_call(len, ListDiff::Remove { index }) == (ListCall::Splice {
            start: index,
            end: (index + 1) as usize,
            count: 0,
        }),
        index < len ==> spec_list_call(len, ListDiff::Truncate { length: index }) == (
        ListCall::Splice { start: index, end: len, count: 0 }),
        index >= len ==> spec_list_call(len, ListDiff::Truncate { length: index })
            == ListCall::Nothing,
        spec_list_call(len, ListDiff::Reset { count }) == (ListCall::Reset { count }),
{
}

/// TL-2. The call leaves the list the diff leaves. For a list of rows, a
/// diff that fits it and the rows the diff carries, the list after the call
/// is the list after eyeball-im's `apply`, row for row; its length is the
/// length [`list_call`] answers; a splice lies inside the list and puts in
/// as many rows as the diff carries; and a reset puts in all of them.
pub proof fn lemma_tl2_the_call_leaves_the_list_the_diff_leaves(
    list: Seq<u64>,
    diff: ListDiff,
    rows: Seq<u64>,
)
    requires
        list.len() <= usize::MAX,
        spec_fits(list.len() as usize, diff),
        spec_carried(diff, rows),
    ensures
        spec_called(list, spec_list_call(list.len() as usize, diff), rows) =~= spec_applied(
            list,
            diff,
            rows,
        ),
        spec_applied(list, diff, rows).len() == spec_len_after(list.len() as usize, diff),
        spec_list_call(list.len() as usize, diff) matches ListCall::Splice { start, end, count }
            ==> start <= end <= list.len() && count == rows.len(),
        spec_list_call(list.len() as usize, diff) matches ListCall::Replace { index } ==> index
            < list.len() && rows.len() == 1,
        spec_list_call(list.len() as usize, diff) matches ListCall::Reset { count } ==> count
            == rows.len(),
{
}

/// TL-2. A call touches only its range: every row before a splice's range
/// stays at its place, and every row after it stands as many places on as
/// the splice puts in more rows than it takes out. So a row the diff does
/// not name is never measured again.
pub proof fn lemma_tl2_a_splice_leaves_the_rows_outside_its_range(
    list: Seq<u64>,
    start: usize,
    end: usize,
    rows: Seq<u64>,
    i: int,
)
    requires
        start <= end <= list.len(),
        0 <= i < list.len(),
    ensures
        ({
            let call = ListCall::Splice { start, end, count: rows.len() as usize };
            let after = spec_called(list, call, rows);
            &&& after.len() == list.len() - (end - start) + rows.len()
            &&& i < start ==> after[i] == list[i]
            &&& i >= end ==> after[i - (end - start) + rows.len()] == list[i]
        }),
{
}

/// TL-3. Which diffs fit: an insert at a place up to the end, a set and a
/// remove at a place the list holds, and every clear, pop, truncation and
/// reset; a refused diff changes neither the call's list nor its length.
pub proof fn lemma_tl3_a_diff_that_does_not_fit_is_refused(len: usize, diff: ListDiff)
    ensures
        spec_list_call(len, diff) is Unfit <==> !spec_fits(len, diff),
        diff matches ListDiff::Insert { index } ==> (spec_fits(len, diff) <==> index <= len && len
            < usize::MAX),
        diff matches ListDiff::Set { index } ==> (spec_fits(len, diff) <==> index < len),
        diff matches ListDiff::Remove { index } ==> (spec_fits(len, diff) <==> index < len),
        diff is Clear || diff is PopFront || diff is PopBack || diff is Truncate || diff is Reset
            ==> spec_fits(len, diff),
        !spec_fits(len, diff) ==> spec_len_after(len, diff) == len,
        forall|list: Seq<u64>, rows: Seq<u64>|
            #![trigger spec_called(list, ListCall::Unfit, rows)]
            spec_called(list, ListCall::Unfit, rows) == list,
{
}

/// TL-4. Where the selected row stands: at the first row of the list with
/// the selected key on which the selection may rest, and nowhere when the
/// list holds no such row.
pub proof fn lemma_tl4_the_selected_row_is_the_first_of_its_key(rows: Seq<ListRow>, key: u64)
    ensures
        spec_selected_place(rows, None) is None,
        spec_selected_place(rows, Some(key)) matches Some(at) ==> {
            &&& spec_rests(rows, at)
            &&& rows[at].key == key
            &&& forall|i: int|
                0 <= i < at ==> !((#[trigger] rows[i]).key == key && spec_rests(rows, i))
        },
        spec_selected_place(rows, Some(key)) is None <==> forall|i: int|
            0 <= i < rows.len() ==> !((#[trigger] rows[i]).key == key && spec_rests(rows, i)),
        forall|i: int|
            spec_rests(rows, i) <==> 0 <= i < rows.len() && crate::key_pool::spec_selectable(
                (#[trigger] rows[i]).kind,
            ),
{
    lemma_tl4_place_among_the_first(rows, key, rows.len());
}

/// TL-5. The nearest rows: the first place at or after `from` on which the
/// selection may rest, with none passed over, and none exactly when there
/// is no such place; and the same before a place, looking back.
pub proof fn lemma_tl5_the_nearest_row_on_either_side(rows: Seq<ListRow>, from: int)
    requires
        0 <= from <= rows.len(),
    ensures
        spec_rest_from(rows, from) matches Some(at) ==> from <= at < rows.len() && spec_rests(
            rows,
            at,
        ) && forall|i: int| from <= i < at ==> !spec_rests(rows, i),
        spec_rest_from(rows, from) is None <==> forall|i: int|
            from <= i < rows.len() ==> !spec_rests(rows, i),
        spec_rest_before(rows, from) matches Some(at) ==> 0 <= at < from && spec_rests(rows, at)
            && forall|i: int| at < i < from ==> !spec_rests(rows, i),
        spec_rest_before(rows, from) is None <==> forall|i: int|
            0 <= i < from ==> !spec_rests(rows, i),
{
    lemma_tl5_rest_from(rows, from);
    lemma_tl5_rest_before(rows, from);
}

/// TL-5, TL-6. A move: the answer is a row on which the selection may rest,
/// and none exactly when the list holds none. `Oldest` and `Newest` go to
/// the first and the last such row. From a selected row, `Next` and `Prev`
/// go to the nearest such row after and before it, passing none over, and
/// stay at the newest and at the oldest: neither wraps. With nothing
/// selected, or a selection that names no row of the list, and the rows on
/// screen unknown, `Next` and `Prev` go where `Newest` goes (TL-18 has the
/// rest).
pub proof fn lemma_tl5_a_move_goes_to_the_nearest_row(
    rows: Seq<ListRow>,
    selected: Option<u64>,
    screen: Option<Screen>,
    step: Move,
)
    ensures
        spec_move(rows, selected, screen, step) matches Some(to) ==> spec_rests(rows, to),
        spec_move(rows, selected, screen, step) is None <==> forall|i: int|
            0 <= i < rows.len() ==> !spec_rests(rows, i),
        spec_move(rows, selected, screen, Move::Oldest) matches Some(to) ==> forall|i: int|
            0 <= i < to ==> !spec_rests(rows, i),
        spec_move(rows, selected, screen, Move::Newest) matches Some(to) ==> forall|i: int|
            to < i < rows.len() ==> !spec_rests(rows, i),
        spec_selected_place(rows, selected) matches Some(at) ==> {
            &&& spec_move(rows, selected, screen, Move::Next) matches Some(to) && at <= to && (
            forall|i: int| at < i < to ==> !spec_rests(rows, i)) && (to == at <==> forall|i: int|
                at < i < rows.len() ==> !spec_rests(rows, i))
            &&& spec_move(rows, selected, screen, Move::Prev) matches Some(to) && to <= at && (
            forall|i: int| to < i < at ==> !spec_rests(rows, i)) && (to == at <==> forall|i: int|
                0 <= i < at ==> !spec_rests(rows, i))
        },
        spec_selected_place(rows, selected) is None ==> spec_move(rows, selected, None, Move::Next)
            == spec_move(rows, selected, None, Move::Newest) && spec_move(
            rows,
            selected,
            None,
            Move::Prev,
        ) == spec_move(rows, selected, None, Move::Newest),
{
    lemma_tl5_rest_from(rows, 0);
    lemma_tl5_rest_before(rows, rows.len() as int);
    lemma_tl18_first_move(rows, screen, true);
    lemma_tl18_first_move(rows, screen, false);
    if let Some(key) = selected {
        lemma_tl4_place_among_the_first(rows, key, rows.len());
        if let Some(at) = spec_place_of(rows, key, rows.len()) {
            lemma_tl5_rest_from(rows, at + 1);
            lemma_tl5_rest_before(rows, at);
        }
    }
}

/// TL-18 (D82). From no selection, to the rows on screen. With nothing
/// selected, or a selection that names no row of the list, and a row `on`
/// on screen on which the selection may rest: `Next` goes to the oldest
/// such row on screen and `Prev` to the newest such row on screen. With a
/// row selected, and for `Oldest` and `Newest`, the rows on screen change
/// no answer.
pub proof fn lemma_tl18_from_no_selection_to_the_rows_on_screen(
    rows: Seq<ListRow>,
    selected: Option<u64>,
    first: usize,
    end: usize,
    on: int,
    step: Move,
)
    ensures
        spec_selected_place(rows, selected) is None && first <= on < end && spec_rests(rows, on)
            ==> {
            &&& spec_move(rows, selected, Some(Screen { first, end }), Move::Next) matches Some(to)
                && first <= to <= on && spec_rests(rows, to) && forall|i: int|
                first <= i < to ==> !spec_rests(rows, i)
            &&& spec_move(rows, selected, Some(Screen { first, end }), Move::Prev) matches Some(to)
                && on <= to < end && spec_rests(rows, to) && forall|i: int|
                to < i < end ==> !spec_rests(rows, i)
        },
        spec_selected_place(rows, selected) is Some || step is Oldest || step is Newest
            ==> spec_move(rows, selected, Some(Screen { first, end }), step) == spec_move(
            rows,
            selected,
            None,
            step,
        ),
{
    lemma_tl18_first_move(rows, Some(Screen { first, end }), true);
    lemma_tl18_first_move(rows, Some(Screen { first, end }), false);
}

/// TL-18 (D82). From no selection, in values. A list of nine rows, on each
/// of which the selection may rest, and nothing selected: with places 3 to
/// 6 on screen `Next` selects place 3 and `Prev` place 6; with the last two
/// rows on screen, in a range that ends past the list, places 7 and 8; with
/// a range past the list both select the newest row; with an empty range at
/// the top both select the oldest; and with the rows on screen unknown both
/// select the newest.
pub proof fn lemma_tl18_from_no_selection_in_values(rows: Seq<ListRow>)
    requires
        rows.len() == 9,
        forall|i: int| 0 <= i < 9 ==> spec_rests(rows, i),
    ensures
        spec_move(rows, None, Some(Screen { first: 3, end: 7 }), Move::Next) == Some(3int),
        spec_move(rows, None, Some(Screen { first: 3, end: 7 }), Move::Prev) == Some(6int),
        spec_move(rows, None, Some(Screen { first: 7, end: 12 }), Move::Next) == Some(7int),
        spec_move(rows, None, Some(Screen { first: 7, end: 12 }), Move::Prev) == Some(8int),
        spec_move(rows, None, Some(Screen { first: 9, end: 12 }), Move::Next) == Some(8int),
        spec_move(rows, None, Some(Screen { first: 9, end: 12 }), Move::Prev) == Some(8int),
        spec_move(rows, None, Some(Screen { first: 0, end: 0 }), Move::Next) == Some(0int),
        spec_move(rows, None, Some(Screen { first: 0, end: 0 }), Move::Prev) == Some(0int),
        spec_move(rows, None, None, Move::Next) == Some(8int),
        spec_move(rows, None, None, Move::Prev) == Some(8int),
        // The paging keys follow (TL-17).
        spec_page_move(rows, None, Some(Screen { first: 3, end: 7 }), PageMove::Down) == Some(3int),
        spec_page_move(rows, None, Some(Screen { first: 3, end: 7 }), PageMove::HalfUp) == Some(
            6int,
        ),
{
    reveal_with_fuel(spec_rest_from, 3);
    reveal_with_fuel(spec_rest_before, 3);
}

/// TL-18. From no selection, where the screen holds no row the selection
/// may rest on. A list of six rows where the selection may rest on places
/// 0, 2, 3 and 5 alone, and nothing selected. With place 1 alone on screen
/// `Next` selects place 2, the nearest after, and `Prev` place 0, the
/// nearest before. With place 4 alone, places 5 and 3. With places 1 to 4
/// on screen, places 2 and 3.
pub proof fn lemma_tl18_a_screen_of_rows_the_selection_may_not_rest_on(rows: Seq<ListRow>)
    requires
        rows.len() == 6,
        forall|i: int| spec_rests(rows, i) <==> i == 0 || i == 2 || i == 3 || i == 5,
    ensures
        spec_move(rows, None, Some(Screen { first: 1, end: 2 }), Move::Next) == Some(2int),
        spec_move(rows, None, Some(Screen { first: 1, end: 2 }), Move::Prev) == Some(0int),
        spec_move(rows, None, Some(Screen { first: 4, end: 5 }), Move::Next) == Some(5int),
        spec_move(rows, None, Some(Screen { first: 4, end: 5 }), Move::Prev) == Some(3int),
        spec_move(rows, None, Some(Screen { first: 1, end: 5 }), Move::Next) == Some(2int),
        spec_move(rows, None, Some(Screen { first: 1, end: 5 }), Move::Prev) == Some(3int),
{
    reveal_with_fuel(spec_rest_from, 3);
    reveal_with_fuel(spec_rest_before, 3);
}

/// TL-15. Counting the rows the selection may rest on: none in an empty
/// range, one more for each such row, and a place the list does not hold
/// counts for nothing. Where the selection may rest on every row of a range
/// inside the list, the count is the range's length, and where on none, it
/// is zero.
pub proof fn lemma_tl15_counting_the_rows(rows: Seq<ListRow>, from: int, to: int)
    requires
        0 <= from <= to,
    ensures
        spec_rests_between(rows, from, from) == 0,
        spec_rests_between(rows, from, to + 1) == spec_rests_between(rows, from, to)
            + if spec_rests(rows, to) {
            1nat
        } else {
            0nat
        },
        spec_rests_between(rows, from, to) <= to - from,
        to >= rows.len() ==> spec_rests_between(rows, from, to + 1) == spec_rests_between(
            rows,
            from,
            to,
        ),
        (forall|i: int| from <= i < to ==> spec_rests(rows, i)) ==> spec_rests_between(
            rows,
            from,
            to,
        ) == to - from,
        (forall|i: int| from <= i < to ==> !spec_rests(rows, i)) ==> spec_rests_between(
            rows,
            from,
            to,
        ) == 0,
{
    lemma_tl15_all(rows, from, to);
    lemma_tl15_none(rows, from, to);
}

/// TL-15. A page and half a page. A page is one row when the rows on screen
/// are not known, when the range is empty and when the selection may rest
/// on none of them; it is never less than one row; it is the number of rows
/// on screen where the selection may rest on all of them; and a range that
/// ends past the list counts the list's rows alone. `Down` and `Up` move a
/// page. `HalfDown` and `HalfUp` move half of it, rounded down, and one row
/// for a page of one: two rows of a page of four or of five.
pub proof fn lemma_tl15_a_page_is_the_rows_on_screen(
    rows: Seq<ListRow>,
    first: usize,
    end: usize,
    step: PageMove,
)
    ensures
        spec_page_rows(rows, None) == 1,
        spec_page_rows(rows, Some(Screen { first, end })) >= 1,
        first >= end ==> spec_page_rows(rows, Some(Screen { first, end })) == 1,
        (forall|i: int| first <= i < end ==> !spec_rests(rows, i)) ==> spec_page_rows(
            rows,
            Some(Screen { first, end }),
        ) == 1,
        (first < end <= rows.len() && forall|i: int| first <= i < end ==> spec_rests(rows, i))
            ==> spec_page_rows(rows, Some(Screen { first, end })) == end - first,
        (first < rows.len() <= end && forall|i: int|
            first <= i < rows.len() ==> spec_rests(rows, i)) ==> spec_page_rows(
            rows,
            Some(Screen { first, end }),
        ) == rows.len() - first,
        // The stride of each key.
        spec_page_stride(rows, Some(Screen { first, end }), PageMove::Down) == spec_page_rows(
            rows,
            Some(Screen { first, end }),
        ),
        spec_page_stride(rows, Some(Screen { first, end }), PageMove::Up) == spec_page_rows(
            rows,
            Some(Screen { first, end }),
        ),
        spec_page_stride(rows, Some(Screen { first, end }), PageMove::HalfDown) == spec_page_stride(
            rows,
            Some(Screen { first, end }),
            PageMove::HalfUp,
        ),
        spec_page_stride(rows, None, step) == 1,
        spec_page_stride(rows, Some(Screen { first, end }), step) >= 1,
        spec_page_rows(rows, Some(Screen { first, end })) == 1 ==> spec_page_stride(
            rows,
            Some(Screen { first, end }),
            PageMove::HalfDown,
        ) == 1,
        spec_page_rows(rows, Some(Screen { first, end })) == 4 || spec_page_rows(
            rows,
            Some(Screen { first, end }),
        ) == 5 ==> spec_page_stride(rows, Some(Screen { first, end }), PageMove::HalfDown) == 2,
        spec_page_rows(rows, Some(Screen { first, end })) == 7 ==> spec_page_stride(
            rows,
            Some(Screen { first, end }),
            PageMove::HalfUp,
        ) == 3,
{
    lemma_tl15_none(rows, first as int, end as int);
    if first <= end {
        lemma_tl15_all(rows, first as int, end as int);
    }
    if first < rows.len() && rows.len() <= end {
        lemma_tl15_split(rows, first as int, rows.len() as int, end as int);
        lemma_tl15_none(rows, rows.len() as int, end as int);
        lemma_tl15_all(rows, first as int, rows.len() as int);
    }
}

/// TL-16. Paging in values. A list of nine rows, on each of which the
/// selection may rest, with the row at place 4 selected. With the four rows
/// from place 3 on screen a page is four rows and half a page two. With six
/// rows on screen a page from place 4 stops at the newest and at the oldest
/// row. With the rows on screen not known, with an empty range and with
/// one row on screen, every key moves one row. A range that ends past the
/// list counts the two rows the list holds of it. And a page of five halves
/// to two.
pub proof fn lemma_tl16_paging_in_values(rows: Seq<ListRow>, selected: Option<u64>)
    requires
        rows.len() == 9,
        forall|i: int| 0 <= i < 9 ==> spec_rests(rows, i),
        spec_selected_place(rows, selected) == Some(4int),
    ensures
        spec_page_move(rows, selected, Some(Screen { first: 3, end: 7 }), PageMove::Down) == Some(
            8int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 3, end: 7 }), PageMove::HalfDown)
            == Some(6int),
        spec_page_move(rows, selected, Some(Screen { first: 3, end: 7 }), PageMove::Up) == Some(
            0int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 3, end: 7 }), PageMove::HalfUp) == Some(
            2int,
        ),
        // Six rows on screen: a page stops at the ends, half of it is three.
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::Down) == Some(
            8int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::Up) == Some(
            0int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::HalfDown)
            == Some(7int),
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::HalfUp) == Some(
            1int,
        ),
        // No rows on screen known, an empty range, one row: one row a key.
        spec_page_move(rows, selected, None, PageMove::Down) == Some(5int),
        spec_page_move(rows, selected, None, PageMove::HalfDown) == Some(5int),
        spec_page_move(rows, selected, None, PageMove::Up) == Some(3int),
        spec_page_move(rows, selected, None, PageMove::HalfUp) == Some(3int),
        spec_page_move(rows, selected, Some(Screen { first: 5, end: 5 }), PageMove::Down) == Some(
            5int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 4, end: 5 }), PageMove::Up) == Some(
            3int,
        ),
        // A range that ends past the list: the two rows from place 7.
        spec_page_move(rows, selected, Some(Screen { first: 7, end: 10 }), PageMove::Down) == Some(
            6int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 7, end: 10 }), PageMove::HalfDown)
            == Some(5int),
        // Five rows on screen: half a page is two.
        spec_page_move(rows, selected, Some(Screen { first: 2, end: 7 }), PageMove::HalfDown)
            == Some(6int),
        spec_page_move(rows, selected, Some(Screen { first: 2, end: 7 }), PageMove::HalfUp) == Some(
            2int,
        ),
{
    lemma_tl15_all(rows, 3, 7);
    lemma_tl15_all(rows, 0, 6);
    lemma_tl15_all(rows, 4, 5);
    lemma_tl15_all(rows, 2, 7);
    lemma_tl15_all(rows, 7, 9);
    lemma_tl15_past_the_list(rows, 7, 9, 10);
    assert(spec_rests_between(rows, 5, 5) == 0);
    lemma_tl16_rows_where_all_rest(rows, 4, 1);
    lemma_tl16_rows_where_all_rest(rows, 4, 2);
    lemma_tl16_rows_where_all_rest(rows, 4, 3);
    lemma_tl16_rows_where_all_rest(rows, 4, 4);
    lemma_tl16_rows_where_all_rest(rows, 4, 6);
}

/// TL-16. Only rows the selection may rest on are counted. A list of six
/// rows where the selection may rest on places 0, 2, 3 and 5 alone, with
/// the row at place 0 selected. With all six on screen a page is four rows:
/// a page down stops at the newest, place 5, three rows on, and half a page
/// goes two rows on, to place 3. With places 1 to 4 on screen a page is two
/// rows, to place 3, and half of it one, to place 2. With place 1 alone on
/// screen, on which the selection may not rest, a page is one row.
pub proof fn lemma_tl16_only_rows_the_selection_may_rest_on_count(
    rows: Seq<ListRow>,
    selected: Option<u64>,
)
    requires
        rows.len() == 6,
        forall|i: int| spec_rests(rows, i) <==> i == 0 || i == 2 || i == 3 || i == 5,
        spec_selected_place(rows, selected) == Some(0int),
    ensures
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::Down) == Some(
            5int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::HalfDown)
            == Some(3int),
        spec_page_move(rows, selected, Some(Screen { first: 1, end: 5 }), PageMove::Down) == Some(
            3int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 1, end: 5 }), PageMove::HalfDown)
            == Some(2int),
        spec_page_move(rows, selected, Some(Screen { first: 1, end: 2 }), PageMove::Down) == Some(
            2int,
        ),
        spec_page_move(rows, selected, Some(Screen { first: 0, end: 6 }), PageMove::Up) == Some(
            0int,
        ),
{
    reveal_with_fuel(spec_rests_between, 7);
    reveal_with_fuel(spec_rows_down, 5);
    reveal_with_fuel(spec_rows_up, 2);
    reveal_with_fuel(spec_rest_from, 3);
    reveal_with_fuel(spec_rest_before, 2);
}

/// TL-16, TL-17. Paging beside `j` and `k`. A paging key whose stride is one
/// row goes where `Next` or `Prev` goes, whatever is selected. With nothing
/// selected, or a selection that names no row of the list, every paging key
/// goes where `Next` or `Prev` goes, whatever is on screen. And a paging key
/// answers a row exactly when a move does.
pub proof fn lemma_tl17_paging_beside_next_and_prev(
    rows: Seq<ListRow>,
    selected: Option<u64>,
    screen: Option<Screen>,
    step: PageMove,
)
    ensures
        spec_page_stride(rows, screen, step) == 1 ==> spec_page_move(rows, selected, screen, step)
            == spec_move(
            rows,
            selected,
            screen,
            if step is Down || step is HalfDown {
                Move::Next
            } else {
                Move::Prev
            },
        ),
        spec_selected_place(rows, selected) is None ==> spec_page_move(
            rows,
            selected,
            screen,
            PageMove::Down,
        ) == spec_move(rows, selected, screen, Move::Next) && spec_page_move(
            rows,
            selected,
            screen,
            PageMove::HalfDown,
        ) == spec_move(rows, selected, screen, Move::Next) && spec_page_move(
            rows,
            selected,
            screen,
            PageMove::Up,
        ) == spec_move(rows, selected, screen, Move::Prev) && spec_page_move(
            rows,
            selected,
            screen,
            PageMove::HalfUp,
        ) == spec_move(rows, selected, screen, Move::Prev),
        spec_page_move(rows, selected, screen, step) is None <==> forall|i: int|
            0 <= i < rows.len() ==> !spec_rests(rows, i),
{
    reveal_with_fuel(spec_rows_down, 2);
    reveal_with_fuel(spec_rows_up, 2);
    lemma_tl5_a_move_goes_to_the_nearest_row(rows, selected, screen, Move::Next);
    lemma_tl5_a_move_goes_to_the_nearest_row(rows, selected, screen, Move::Prev);
    if let Some(key) = selected {
        lemma_tl4_place_among_the_first(rows, key, rows.len());
    }
}

/// TL-8. The selected row stays selected. Nothing selected stays nothing.
/// When the list as it is holds a row with the selected key on which the
/// selection may rest, the answer is the first such row, whatever the list
/// was before: the selection follows its row wherever a batch moves it,
/// and a row replaced by one of its own key keeps the selection.
pub proof fn lemma_tl8_the_selected_row_stays_selected(
    before: Seq<u64>,
    after: Seq<ListRow>,
    key: u64,
)
    ensures
        spec_selection_after(before, after, None) is None,
        spec_selected_place(after, Some(key)) is Some ==> spec_selection_after(
            before,
            after,
            Some(key),
        ) == spec_selected_place(after, Some(key)),
        spec_selection_after(before, after, Some(key)) matches Some(to) ==> spec_rests(after, to),
{
    lemma_tl10_the_row_found_is_left(before, after, key);
}

/// TL-9, TL-10. When the selected row is gone. `was` is the place the
/// selected key had in the list as it was. The answer is then the row of
/// the list as it is that has the key of the nearest old row after `was`
/// that is left, by `j`; when no old row after `was` is left, of the
/// nearest before it; and none when no old row is left at all. A row is
/// left when the list as it is holds a row of its key on which the
/// selection may rest. And a selection the list as it was did not hold goes
/// nowhere.
pub proof fn lemma_tl9_a_vanished_row_gives_way_to_the_nearest_left(
    before: Seq<u64>,
    after: Seq<ListRow>,
    key: u64,
    was: int,
    j: int,
)
    requires
        spec_selected_place(after, Some(key)) is None,
    ensures
// TL-10. A selection the old list did not hold goes nowhere.

        (forall|i: int| 0 <= i < before.len() ==> before[i] != key) ==> spec_selection_after(
            before,
            after,
            Some(key),
        ) is None,
        // TL-9. With `was` the first place of the key in the old list:
        (0 <= was < before.len() && before[was] == key && forall|i: int|
            0 <= i < was ==> before[i] != key) ==> {
            // the nearest old row after it that is left takes the selection;
            &&& (was < j < before.len() && spec_selected_place(after, Some(before[j])) is Some && (
            forall|i: int|
                was < i < j ==> spec_selected_place(after, Some(#[trigger] before[i])) is None))
                ==> spec_selection_after(before, after, Some(key)) == spec_selected_place(
                after,
                Some(before[j]),
            )
            // when none after it is left, the nearest before it;
            &&& (0 <= j < was && spec_selected_place(after, Some(before[j])) is Some && (forall|
                i: int,
            |
                j < i < before.len() && i != was ==> spec_selected_place(
                    after,
                    Some(#[trigger] before[i]),
                ) is None)) ==> spec_selection_after(before, after, Some(key))
                == spec_selected_place(
                after,
                Some(before[j]),
            )
            // and none when no old row is left.
            &&& (forall|i: int|
                0 <= i < before.len() && i != was ==> spec_selected_place(
                    after,
                    Some(#[trigger] before[i]),
                ) is None) ==> spec_selection_after(before, after, Some(key)) is None
        },
        // TL-10. The answer is never a row that is new to the list.
        spec_selection_after(before, after, Some(key)) matches Some(to) ==> exists|i: int|
            0 <= i < before.len() && before[i] == after[to].key,
{
    lemma_tl9_key_among_the_first(before, key, before.len());
    lemma_tl10_the_row_found_is_left(before, after, key);
    if 0 <= was < before.len() {
        lemma_tl9_left_from(before, after, was + 1, j);
        lemma_tl9_left_before(before, after, was, j);
    }
}

/// TL-11. When a page is asked for: exactly when no request is outstanding,
/// the start is not reached, and the panel shows something near the start.
/// Stated over the places, apart from the count the specification function
/// makes: a list with no row and a panel that shows neither ask for
/// nothing; the first row on screen and the selected row are read alike,
/// and either is enough; a place with no row the selection may rest on
/// before it is near the start, and so is every place among the first ten;
/// a place nearer the start is near whenever a later one is; past ten rows
/// the selection may rest on, a place is not near; where the selection may
/// rest on every row, the rule is the mirror's places, fewer than ten
/// before it; and a place past the last row has every row before it, so
/// in a list of fewer than ten rows it is near the start.
pub proof fn lemma_tl11_a_page_is_asked_near_the_start(
    watch: PageModel,
    rows: Seq<ListRow>,
    seen: PageSeen,
    place: usize,
    later: usize,
)
    ensures
        PAGE_THRESHOLD == 10,
        spec_page_due(watch, rows, seen) <==> !watch.outstanding && !watch.start_reached
            && spec_near_start(rows, seen),
        !spec_near_start(rows, PageSeen { first_visible: None, selected: None }),
        !spec_near_start(Seq::<ListRow>::empty(), seen),
        // The screen and the selection are read alike, and either is
        // enough.
        spec_near_start(rows, PageSeen { first_visible: Some(place), selected: None })
            == spec_near_start(rows, PageSeen { first_visible: None, selected: Some(place) }),
        spec_near_start(rows, seen) <==> spec_near_start(
            rows,
            PageSeen { first_visible: seen.first_visible, selected: None },
        ) || spec_near_start(rows, PageSeen { first_visible: None, selected: seen.selected }),
        // Rows the selection may not rest on are not counted.
        0 < rows.len() && (forall|i: int| 0 <= i < place ==> !spec_rests(rows, i))
            ==> spec_near_start(rows, PageSeen { first_visible: None, selected: Some(place) }),
        // Every place among the first ten is near.
        0 < rows.len() && place < 10 ==> spec_near_start(
            rows,
            PageSeen { first_visible: None, selected: Some(place) },
        ),
        // Nearer the start is near.
        place <= later && spec_near_start(
            rows,
            PageSeen { first_visible: None, selected: Some(later) },
        ) ==> spec_near_start(rows, PageSeen { first_visible: None, selected: Some(place) }),
        // Ten rows the selection may rest on before it: not near.
        (forall|i: int| 0 <= i < 10 ==> spec_rests(rows, i)) && 10 <= place ==> !spec_near_start(
            rows,
            PageSeen { first_visible: Some(place), selected: None },
        ),
        // Where the selection may rest on every row: the mirror's places.
        (forall|i: int| 0 <= i < rows.len() ==> spec_rests(rows, i)) && place <= rows.len() ==> (
        spec_near_start(rows, PageSeen { first_visible: Some(place), selected: None }) <==> 0
            < rows.len() && place < 10),
        // A short list at its end.
        0 < rows.len() < 10 && rows.len() <= place ==> spec_near_start(
            rows,
            PageSeen { first_visible: Some(place), selected: None },
        ),
{
    lemma_tl11_near_a_place(rows, place);
    if place <= later {
        lemma_tl15_split(rows, 0, place as int, later as int);
    }
}

/// TL-11, in values: the cases of the audit of 2026-12-16 (C-1) and the
/// mirror's places around them. Twelve membership changes, which nothing
/// draws and the selection may not rest on, stand before twenty messages:
/// `g g` selects place 12, and a step there asks, as does the screen's top
/// there; the screen asks while fewer than ten messages stand above it.
/// A page that brought twenty such rows in front of a selection at place 0
/// leaves it at place 20, still near the start. A list of thirty such rows
/// and nothing else asks with its last row or its first on top of the
/// screen, though nothing can be selected. Forty messages ask at places 0
/// to 9 and not from 10 on, so a screen of their last eight asks only by a
/// selected row; twelve that fit the screen ask by their first row on
/// screen, the oldest (the second audit's finding 1). An empty list asks for
/// nothing, and neither does a watch with a request out or the start
/// reached.
pub proof fn lemma_tl11_cases()
    ensures
        ({
            let idle = PageModel { outstanding: false, start_reached: false, stale: false };
            let out = PageModel { outstanding: true, start_reached: false, stale: false };
            let reached = PageModel { outstanding: false, start_reached: true, stale: false };
            let seen = |first_visible: Option<usize>, selected: Option<usize>|
                PageSeen { first_visible, selected };
            let joined = Seq::new(
                32,
                |i: int|
                    ListRow {
                        key: i as u64,
                        kind: if i < 12 {
                            RowKind::Other
                        } else {
                            RowKind::Message
                        },
                    },
            );
            let paged = Seq::new(
                40,
                |i: int|
                    ListRow {
                        key: i as u64,
                        kind: if i < 20 {
                            RowKind::Other
                        } else {
                            RowKind::Message
                        },
                    },
            );
            let blank = Seq::new(30, |i: int| ListRow { key: i as u64, kind: RowKind::Other });
            let messages = Seq::new(40, |i: int| ListRow { key: i as u64, kind: RowKind::Message });
            let twelve = Seq::new(12, |i: int| ListRow { key: i as u64, kind: RowKind::Message });
            // Twelve rows nobody sees before the oldest message.
            &&& spec_page_due(idle, joined, seen(None, Some(12)))
            &&& spec_page_due(idle, joined, seen(Some(12), None))
            &&& spec_page_due(idle, joined, seen(Some(0), None))
            &&& spec_page_due(idle, joined, seen(Some(21), None))
            &&& !spec_page_due(idle, joined, seen(Some(22), None))
            &&& !spec_page_due(idle, joined, seen(None, Some(22)))
            &&& !spec_page_due(
                idle,
                joined,
                seen(Some(31), Some(25)),
            )
            // A page of such rows in front of the selection.
            &&& spec_page_due(idle, paged, seen(None, Some(20)))
            &&& !spec_page_due(
                idle,
                paged,
                seen(None, Some(30)),
            )
            // Nothing that can be selected.
            &&& spec_page_due(idle, blank, seen(Some(29), None))
            &&& spec_page_due(idle, blank, seen(Some(0), None))
            &&& !spec_page_due(
                idle,
                blank,
                seen(None, None),
            )
            // Messages alone: the mirror's places. A screen of the last
            // eight of forty asks only by a selected row.
            &&& spec_page_due(idle, messages, seen(Some(9), None))
            &&& !spec_page_due(idle, messages, seen(Some(10), None))
            &&& spec_page_due(idle, messages, seen(None, Some(9)))
            &&& !spec_page_due(idle, messages, seen(None, Some(10)))
            &&& !spec_page_due(idle, messages, seen(Some(32), None))
            &&& spec_page_due(
                idle,
                messages,
                seen(Some(32), Some(3)),
            )
            // Twelve messages that fit the screen: the first row on screen
            // is the oldest (the second audit's finding 1).
            &&& spec_page_due(idle, twelve, seen(Some(0), None))
            &&& spec_page_due(
                idle,
                twelve,
                seen(Some(0), Some(11)),
            )
            // No rows, a request out, the start reached.
            &&& !spec_page_due(idle, Seq::<ListRow>::empty(), seen(Some(0), Some(0)))
            &&& !spec_page_due(out, joined, seen(None, Some(12)))
            &&& !spec_page_due(
                reached,
                joined,
                seen(None, Some(12)),
            )
            // The step.
            &&& spec_page_step(idle, joined, seen(None, Some(12))) == out
            &&& spec_page_step(idle, joined, seen(None, Some(22))) == idle
        }),
{
    let joined = Seq::new(
        32,
        |i: int|
            ListRow {
                key: i as u64,
                kind: if i < 12 {
                    RowKind::Other
                } else {
                    RowKind::Message
                },
            },
    );
    let paged = Seq::new(
        40,
        |i: int|
            ListRow {
                key: i as u64,
                kind: if i < 20 {
                    RowKind::Other
                } else {
                    RowKind::Message
                },
            },
    );
    let blank = Seq::new(30, |i: int| ListRow { key: i as u64, kind: RowKind::Other });
    let messages = Seq::new(40, |i: int| ListRow { key: i as u64, kind: RowKind::Message });
    let twelve = Seq::new(12, |i: int| ListRow { key: i as u64, kind: RowKind::Message });
    lemma_tl11_count_a_run_everywhere(joined, 12, 32);
    lemma_tl11_count_a_run_everywhere(paged, 20, 40);
    lemma_tl11_count_a_run_everywhere(blank, 0, 0);
    lemma_tl11_count_a_run_everywhere(messages, 0, 40);
    lemma_tl11_count_a_run_everywhere(twelve, 0, 12);
}

/// TL-11, beside the moves (relational, against `spec_move`): "`g g` ...
/// select the oldest loaded event and paginate backwards". Where `Oldest`
/// goes, a step asks, unless a request is out or the start is reached; `k`
/// at the oldest row the selection may rest on stays there, and a step
/// there asks again; and in a list on which the selection may rest
/// nowhere, `g g` selects nothing, and a step with any place on screen
/// asks.
pub proof fn lemma_tl11_the_oldest_row_asks(
    watch: PageModel,
    rows: Seq<ListRow>,
    selected: Option<u64>,
    screen: Option<Screen>,
)
    requires
        rows.len() <= usize::MAX,
        !watch.outstanding,
        !watch.start_reached,
    ensures
        spec_move(rows, selected, screen, Move::Oldest) matches Some(at) ==> spec_page_due(
            watch,
            rows,
            PageSeen { first_visible: None, selected: Some(at as usize) },
        ),
        spec_selected_place(rows, selected) matches Some(at) ==> (spec_rest_before(rows, at) is None
            ==> spec_move(rows, selected, screen, Move::Prev) == Some(at) && spec_page_due(
            watch,
            rows,
            PageSeen { first_visible: None, selected: Some(at as usize) },
        )),
        0 < rows.len() && (forall|i: int| 0 <= i < rows.len() ==> !spec_rests(rows, i)) ==> (
        spec_move(rows, selected, screen, Move::Oldest) is None && forall|p: usize| #[trigger]
            spec_page_due(watch, rows, PageSeen { first_visible: Some(p), selected: None })),
{
    lemma_tl5_rest_from(rows, 0);
    if let Some(at) = spec_move(rows, selected, screen, Move::Oldest) {
        lemma_tl15_none(rows, 0, at);
    }
    if let Some(at) = spec_selected_place(rows, selected) {
        if let Some(key) = selected {
            lemma_tl4_place_among_the_first(rows, key, rows.len());
        }
        lemma_tl5_rest_before(rows, at);
        lemma_tl15_none(rows, 0, at);
    }
    if 0 < rows.len() && (forall|i: int| 0 <= i < rows.len() ==> !spec_rests(rows, i)) {
        assert forall|p: usize| #[trigger]
            spec_page_due(watch, rows, PageSeen { first_visible: Some(p), selected: None }) by {
            lemma_tl15_none(rows, 0, p as int);
        }
    }
}

/// TL-12. One request at a time. A step that asks leaves a request
/// outstanding; while one is outstanding no step asks, whatever the panel
/// shows and whatever rows it holds; a step that does not ask and a
/// replaced list leave an outstanding request outstanding; and only an
/// answer ends it. So of two steps with no answer between them at most one
/// asks.
pub proof fn lemma_tl12_one_request_at_a_time(
    watch: PageModel,
    rows: Seq<ListRow>,
    seen: PageSeen,
    later_rows: Seq<ListRow>,
    later: PageSeen,
    outcome: PageOutcome,
)
    ensures
        spec_page_due(watch, rows, seen) ==> spec_page_step(watch, rows, seen).outstanding,
        watch.outstanding ==> !spec_page_due(watch, rows, seen) && spec_page_step(watch, rows, seen)
            == watch,
        watch.outstanding ==> spec_page_replaced(watch).outstanding,
        !spec_page_answered(watch, outcome).outstanding,
        !(spec_page_due(watch, rows, seen) && spec_page_due(
            spec_page_step(watch, rows, seen),
            later_rows,
            later,
        )),
        !(spec_page_due(watch, rows, seen) && spec_page_due(
            spec_page_replaced(spec_page_step(watch, rows, seen)),
            later_rows,
            later,
        )),
{
}

/// TL-19 (D82), in values: the case of the audit of 2026-12-16 (C-2). No
/// row is selected, and the panel was wheeled to the top of thirty
/// messages, so a step asks. The page brings six rows in front. Where they
/// arrive before its answer, GPUI moves the list's scroll top by six, so
/// the batch's step finds the request out and asks nothing, and the step
/// after the answer reads the first row on screen at place 6 and asks for
/// the next page. Where the answer comes first, its step reads the rows as
/// they were, and asks too. A page of twenty messages in front puts the
/// screen at place 20, and the step after its answer asks nothing; a page
/// of twenty membership changes puts it there too, with no message above
/// it, and that step asks. A selection far from the start changes none of
/// it, and a failed page steps nothing.
pub proof fn lemma_tl19_cases()
    ensures
        ({
            let idle = PageModel { outstanding: false, start_reached: false, stale: false };
            let seen = |first_visible: Option<usize>, selected: Option<usize>|
                PageSeen { first_visible, selected };
            let message = |i: int| ListRow { key: i as u64, kind: RowKind::Message };
            let before = Seq::new(30, message);
            let six = Seq::new(36, message);
            let twenty = Seq::new(50, message);
            let joins = Seq::new(
                50,
                |i: int|
                    ListRow {
                        key: i as u64,
                        kind: if i < 20 {
                            RowKind::Other
                        } else {
                            RowKind::Message
                        },
                    },
            );
            let loaded = PageOutcome::Loaded { reached_start: false };
            let asked = spec_page_step(idle, before, seen(Some(0), None));
            let after = spec_page_answered(asked, loaded);
            &&& spec_page_due(idle, before, seen(Some(0), None))
            &&& asked.outstanding
            // The rows first.
            &&& !spec_page_due(asked, six, seen(Some(6), None))
            &&& spec_steps_again(asked, loaded)
            &&& spec_page_due(
                after,
                six,
                seen(Some(6), None),
            )
            // The answer first.
            &&& spec_page_due(
                after,
                before,
                seen(Some(0), None),
            )
            // Pages that move the screen away from the start, or do not.
            &&& !spec_page_due(after, twenty, seen(Some(20), None))
            &&& spec_page_due(
                after,
                joins,
                seen(Some(20), None),
            )
            // A selection far from the start, and a failed page.
            &&& spec_page_due(after, six, seen(Some(6), Some(30)))
            &&& !spec_steps_again(asked, PageOutcome::Failed)
        }),
{
    let message = |i: int| ListRow { key: i as u64, kind: RowKind::Message };
    let before = Seq::new(30, message);
    let six = Seq::new(36, message);
    let twenty = Seq::new(50, message);
    let joins = Seq::new(
        50,
        |i: int|
            ListRow {
                key: i as u64,
                kind: if i < 20 {
                    RowKind::Other
                } else {
                    RowKind::Message
                },
            },
    );
    lemma_tl11_count_a_run_everywhere(before, 0, 30);
    lemma_tl11_count_a_run_everywhere(six, 0, 36);
    lemma_tl11_count_a_run_everywhere(twenty, 0, 50);
    lemma_tl11_count_a_run_everywhere(joins, 20, 50);
}

/// TL-19 (D82). A loaded page steps the watch again. The answer says so
/// exactly when it is to the outstanding request and does not say that the
/// page failed. Traced from a step that asked, for a panel that shows the
/// same afterwards, with the same rows, which is a page whose rows came
/// before its answer and a screen or a selection still near the start:
///
/// - a page that was loaded, short of the start: the watch is stepped
///   again, and that step asks for the next page;
/// - a page that reached the start: stepped again, and nothing is asked;
/// - a page that failed: not stepped, though a step would ask;
/// - a page loaded under a list that was replaced meanwhile: stepped
///   again, and that step asks, since the start is forgotten (TL-13).
///
/// An answer nobody waits for steps nothing.
pub proof fn lemma_tl19_a_loaded_page_steps_again(
    watch: PageModel,
    rows: Seq<ListRow>,
    seen: PageSeen,
    outcome: PageOutcome,
    reached_start: bool,
)
    ensures
        spec_steps_again(watch, outcome) <==> watch.outstanding && !(outcome is Failed),
        !spec_steps_again(watch, PageOutcome::Failed),
        !watch.outstanding ==> !spec_steps_again(watch, outcome),
        watch.outstanding ==> spec_steps_again(watch, PageOutcome::Loaded { reached_start }),
        // A second answer to one request steps nothing.
        !spec_steps_again(spec_page_answered(watch, outcome), outcome),
        spec_page_due(watch, rows, seen) ==> {
            let asked = spec_page_step(watch, rows, seen);
            &&& spec_steps_again(asked, PageOutcome::Loaded { reached_start: false })
            &&& spec_page_due(
                spec_page_answered(asked, PageOutcome::Loaded { reached_start: false }),
                rows,
                seen,
            )
            &&& spec_steps_again(asked, PageOutcome::Loaded { reached_start: true })
            &&& !spec_page_due(
                spec_page_answered(asked, PageOutcome::Loaded { reached_start: true }),
                rows,
                seen,
            )
            &&& !spec_steps_again(asked, PageOutcome::Failed)
            &&& spec_page_due(spec_page_answered(asked, PageOutcome::Failed), rows, seen)
            &&& spec_steps_again(
                spec_page_replaced(asked),
                PageOutcome::Loaded { reached_start: true },
            )
            &&& spec_page_due(
                spec_page_answered(
                    spec_page_replaced(asked),
                    PageOutcome::Loaded { reached_start: true },
                ),
                rows,
                seen,
            )
        },
{
}

/// TL-13. The start of the timeline. Once it is reached no step asks, until
/// the list is replaced. It is reached only by an answer that says so, to a
/// request that was asked for after the list was last replaced: an answer
/// that says otherwise, a failed request, an answer nobody waits for and an
/// answer to a request the list was replaced under leave it as it was. A
/// replaced list forgets it.
pub proof fn lemma_tl13_nothing_is_asked_past_the_start(
    watch: PageModel,
    rows: Seq<ListRow>,
    seen: PageSeen,
    outcome: PageOutcome,
)
    ensures
        watch.start_reached ==> !spec_page_due(watch, rows, seen),
        spec_page_answered(watch, outcome).start_reached <==> watch.start_reached || (
        watch.outstanding && !watch.stale && outcome == (PageOutcome::Loaded {
            reached_start: true,
        })),
        !spec_page_replaced(watch).start_reached,
        watch.outstanding ==> !spec_page_answered(spec_page_replaced(watch), outcome).start_reached,
        spec_page_due(watch, rows, seen) ==> (spec_page_answered(
            spec_page_step(watch, rows, seen),
            PageOutcome::Loaded { reached_start: true },
        ).start_reached),
{
}

/// The bodies of `spec_fits`, `spec_carried` and `spec_applied`, case by
/// case, for proofs in other modules, which do not see them: AN-9's replay
/// (`announce::rows`) is stated against them.
pub(crate) proof fn lemma_tl2_tl3_bodies(len: usize, list: Seq<u64>, diff: ListDiff, rows: Seq<u64>)
    ensures
        spec_fits(len, diff) == (match diff {
            ListDiff::Append { count } => len + count <= usize::MAX,
            ListDiff::PushFront | ListDiff::PushBack => len < usize::MAX,
            ListDiff::Insert { index } => index <= len && len < usize::MAX,
            ListDiff::Set { index } | ListDiff::Remove { index } => index < len,
            ListDiff::Clear
            | ListDiff::PopFront
            | ListDiff::PopBack
            | ListDiff::Truncate { .. }
            | ListDiff::Reset { .. } => true,
        }),
        spec_carried(diff, rows) == (match diff {
            ListDiff::Append { count } | ListDiff::Reset { count } => rows.len() == count,
            ListDiff::PushFront
            | ListDiff::PushBack
            | ListDiff::Insert { .. }
            | ListDiff::Set { .. } => rows.len() == 1,
            ListDiff::Clear
            | ListDiff::PopFront
            | ListDiff::PopBack
            | ListDiff::Remove { .. }
            | ListDiff::Truncate { .. } => rows.len() == 0,
        }),
        spec_applied(list, diff, rows) == (match diff {
            ListDiff::Append { .. } | ListDiff::PushBack => list + rows,
            ListDiff::Clear => Seq::empty(),
            ListDiff::PushFront => rows + list,
            ListDiff::PopFront => if list.len() == 0 {
                list
            } else {
                list.subrange(1, list.len() as int)
            },
            ListDiff::PopBack => if list.len() == 0 {
                list
            } else {
                list.subrange(0, list.len() - 1)
            },
            ListDiff::Insert { index } => list.subrange(0, index as int) + rows + list.subrange(
                index as int,
                list.len() as int,
            ),
            ListDiff::Set { index } => list.subrange(0, index as int) + rows + list.subrange(
                index + 1,
                list.len() as int,
            ),
            ListDiff::Remove { index } => list.subrange(0, index as int) + list.subrange(
                index + 1,
                list.len() as int,
            ),
            ListDiff::Truncate { length } => if length >= list.len() {
                list
            } else {
                list.subrange(0, length as int)
            },
            ListDiff::Reset { .. } => rows,
        }),
{
}

/// TL-4, by induction over the first `n` rows: the place found among them
/// holds a row with the key on which the selection may rest, no row before
/// it is such a row, and there is none exactly when none of them is one.
proof fn lemma_tl4_place_among_the_first(rows: Seq<ListRow>, key: u64, n: nat)
    requires
        n <= rows.len(),
    ensures
        spec_place_of(rows, key, n) is None <==> forall|i: int|
            0 <= i < n ==> !((#[trigger] rows[i]).key == key && spec_rests(rows, i)),
        spec_place_of(rows, key, n) matches Some(at) ==> {
            &&& 0 <= at < n
            &&& rows[at].key == key
            &&& spec_rests(rows, at)
            &&& forall|i: int|
                0 <= i < at ==> !((#[trigger] rows[i]).key == key && spec_rests(rows, i))
        },
    decreases n,
{
    if n > 0 {
        lemma_tl4_place_among_the_first(rows, key, (n - 1) as nat);
    }
}

/// TL-5, by induction from `from` to the end of the list: the first place
/// at or after `from` on which the selection may rest, with none passed
/// over, and none exactly when there is no such place.
proof fn lemma_tl5_rest_from(rows: Seq<ListRow>, from: int)
    requires
        0 <= from,
    ensures
        spec_rest_from(rows, from) matches Some(at) ==> from <= at < rows.len() && spec_rests(
            rows,
            at,
        ) && forall|i: int| from <= i < at ==> !spec_rests(rows, i),
        spec_rest_from(rows, from) is None <==> forall|i: int|
            from <= i < rows.len() ==> !spec_rests(rows, i),
    decreases rows.len() - from,
{
    if from < rows.len() {
        lemma_tl5_rest_from(rows, from + 1);
    }
}

/// TL-5, by induction over `before`: the last place before `before` on
/// which the selection may rest, with none passed over, and none exactly
/// when there is no such place.
proof fn lemma_tl5_rest_before(rows: Seq<ListRow>, before: int)
    requires
        0 <= before <= rows.len(),
    ensures
        spec_rest_before(rows, before) matches Some(at) ==> 0 <= at < before && spec_rests(rows, at)
            && forall|i: int| at < i < before ==> !spec_rests(rows, i),
        spec_rest_before(rows, before) is None <==> forall|i: int|
            0 <= i < before ==> !spec_rests(rows, i),
    decreases before,
{
    if before > 0 {
        lemma_tl5_rest_before(rows, before - 1);
    }
}

/// TL-18. The first move from no selection: a row the selection may rest
/// on, none exactly when the list holds none, and, with the rows on screen
/// known, the nearest such row from the screen's first row down or from its
/// end up, or else the fallback on the other side.
proof fn lemma_tl18_first_move(rows: Seq<ListRow>, screen: Option<Screen>, down: bool)
    ensures
        spec_first_move(rows, screen, down) matches Some(to) ==> spec_rests(rows, to),
        spec_first_move(rows, screen, down) is None <==> forall|i: int|
            0 <= i < rows.len() ==> !spec_rests(rows, i),
        screen is None ==> spec_first_move(rows, screen, down) == spec_rest_before(
            rows,
            rows.len() as int,
        ),
        down ==> (screen matches Some(seen) ==> (spec_first_move(rows, screen, down) matches Some(
            to,
        ) ==> (seen.first <= to && forall|i: int| seen.first <= i < to ==> !spec_rests(rows, i))
            || (spec_rest_from(rows, to + 1) is None && forall|i: int|
            seen.first <= i < rows.len() ==> !spec_rests(rows, i)))),
        !down ==> (screen matches Some(seen) ==> (spec_first_move(rows, screen, down) matches Some(
            to,
        ) ==> (to < seen.end && forall|i: int| to < i < seen.end ==> !spec_rests(rows, i)) || ((
        forall|i: int| 0 <= i < seen.end ==> !spec_rests(rows, i)) && forall|i: int|
            0 <= i < to ==> !spec_rests(rows, i)))),
{
    lemma_tl5_rest_from(rows, 0);
    lemma_tl5_rest_before(rows, rows.len() as int);
    if let Some(at) = spec_rest_before(rows, rows.len() as int) {
        lemma_tl5_rest_from(rows, at + 1);
    }
    if let Some(seen) = screen {
        lemma_tl5_rest_from(rows, seen.first as int);
        let end = if seen.end <= rows.len() {
            seen.end as int
        } else {
            rows.len() as int
        };
        lemma_tl5_rest_before(rows, end);
    }
}

/// TL-15. A count of rows splits at any place between its ends.
proof fn lemma_tl15_split(rows: Seq<ListRow>, from: int, mid: int, to: int)
    requires
        from <= mid <= to,
    ensures
        spec_rests_between(rows, from, to) == spec_rests_between(rows, from, mid)
            + spec_rests_between(rows, mid, to),
    decreases to - mid,
{
    if mid < to {
        lemma_tl15_split(rows, from, mid, to - 1);
    } else {
        assert(spec_rests_between(rows, mid, to) == 0);
    }
}

/// TL-15. A range with no row the selection may rest on counts none.
proof fn lemma_tl15_none(rows: Seq<ListRow>, from: int, to: int)
    ensures
        (forall|i: int| from <= i < to ==> !spec_rests(rows, i)) ==> spec_rests_between(
            rows,
            from,
            to,
        ) == 0,
    decreases to - from,
{
    if from < to {
        lemma_tl15_none(rows, from, to - 1);
    }
}

/// TL-15. A range of rows that the selection may all rest on counts each,
/// and no range counts more than its length.
proof fn lemma_tl15_all(rows: Seq<ListRow>, from: int, to: int)
    requires
        from <= to,
    ensures
        spec_rests_between(rows, from, to) <= to - from,
        (forall|i: int| from <= i < to ==> spec_rests(rows, i)) ==> spec_rests_between(
            rows,
            from,
            to,
        ) == to - from,
    decreases to - from,
{
    if from < to {
        lemma_tl15_all(rows, from, to - 1);
    }
}

/// TL-15. Places past the end of the list count for nothing.
proof fn lemma_tl15_past_the_list(rows: Seq<ListRow>, from: int, mid: int, to: int)
    requires
        from <= mid <= to,
        rows.len() <= mid,
    ensures
        spec_rests_between(rows, from, to) == spec_rests_between(rows, from, mid),
    decreases to - mid,
{
    if mid < to {
        lemma_tl15_past_the_list(rows, from, mid, to - 1);
    }
}

/// TL-11. One place, near the start or not: with no row the selection may
/// rest on before it, and among the first ten, it is near; past ten such
/// rows it is not; where the selection may rest on every row, it is near
/// exactly among the first ten; and past the end of a list of fewer than
/// ten rows it is near.
proof fn lemma_tl11_near_a_place(rows: Seq<ListRow>, place: usize)
    ensures
        (forall|i: int| 0 <= i < place ==> !spec_rests(rows, i)) ==> spec_place_near_start(
            rows,
            place,
        ),
        place < PAGE_THRESHOLD ==> spec_place_near_start(rows, place),
        (forall|i: int| 0 <= i < PAGE_THRESHOLD ==> spec_rests(rows, i)) && PAGE_THRESHOLD <= place
            ==> !spec_place_near_start(rows, place),
        (forall|i: int| 0 <= i < rows.len() ==> spec_rests(rows, i)) && place <= rows.len() ==> (
        spec_place_near_start(rows, place) <==> place < PAGE_THRESHOLD),
        rows.len() < PAGE_THRESHOLD && rows.len() <= place ==> spec_place_near_start(rows, place),
{
    lemma_tl15_none(rows, 0, place as int);
    lemma_tl15_all(rows, 0, place as int);
    if PAGE_THRESHOLD <= place {
        lemma_tl15_split(rows, 0, PAGE_THRESHOLD as int, place as int);
        lemma_tl15_all(rows, 0, PAGE_THRESHOLD as int);
    }
    if rows.len() <= place {
        lemma_tl15_past_the_list(rows, 0, rows.len() as int, place as int);
        lemma_tl15_all(rows, 0, rows.len() as int);
    }
}

/// TL-11, TL-20, for the cases in values: in a list whose rows the
/// selection may rest on are exactly those from `a` up to `b`, a range
/// counts the places it shares with them.
proof fn lemma_tl11_count_a_run(rows: Seq<ListRow>, a: int, b: int, from: int, to: int)
    requires
        0 <= a <= b <= rows.len(),
        forall|i: int| 0 <= i < rows.len() ==> (spec_rests(rows, i) <==> a <= i < b),
    ensures
        spec_rests_between(rows, from, to) == ({
            let lo = if a < from {
                from
            } else {
                a
            };
            let hi = if b < to {
                b
            } else {
                to
            };
            if lo < hi {
                hi - lo
            } else {
                0
            }
        }),
    decreases to - from,
{
    if from < to {
        lemma_tl11_count_a_run(rows, a, b, from, to - 1);
    }
}

/// TL-11, TL-20, for the cases in values: a list of messages from `a` up to
/// `b` and membership changes elsewhere counts, in any range, the places it
/// shares with the messages.
proof fn lemma_tl11_count_a_run_everywhere(rows: Seq<ListRow>, a: int, b: int)
    requires
        0 <= a <= b <= rows.len(),
        forall|i: int|
            0 <= i < rows.len() ==> (#[trigger] rows[i]).kind == (if a <= i < b {
                RowKind::Message
            } else {
                RowKind::Other
            }),
    ensures
        forall|from: int, to: int| #[trigger]
            spec_rests_between(rows, from, to) == ({
                let lo = if a < from {
                    from
                } else {
                    a
                };
                let hi = if b < to {
                    b
                } else {
                    to
                };
                if lo < hi {
                    hi - lo
                } else {
                    0
                }
            }),
{
    crate::key_pool::lemma_ks35_the_selection_rests_on_the_rows_that_are_drawn(RowKind::Message);
    assert forall|i: int| 0 <= i < rows.len() implies (#[trigger] spec_rests(rows, i)) <==> (a <= i
        < b) by {
        assert(rows[i].kind == (if a <= i < b {
            RowKind::Message
        } else {
            RowKind::Other
        }));
    }
    assert forall|from: int, to: int| #[trigger]
        spec_rests_between(rows, from, to) == ({
            let lo = if a < from {
                from
            } else {
                a
            };
            let hi = if b < to {
                b
            } else {
                to
            };
            if lo < hi {
                hi - lo
            } else {
                0
            }
        }) by {
        lemma_tl11_count_a_run(rows, a, b, from, to);
    }
}

/// TL-16. Paging down from a row the selection may rest on: the answer is
/// such a row at or after it, and it passes no more such rows than the
/// stride, and fewer only at the newest.
proof fn lemma_tl16_rows_down(rows: Seq<ListRow>, at: int, stride: nat)
    requires
        spec_rests(rows, at),
    ensures
        at <= spec_rows_down(rows, at, stride),
        spec_rests(rows, spec_rows_down(rows, at, stride)),
        spec_rests_between(rows, at + 1, spec_rows_down(rows, at, stride) + 1) <= stride,
        spec_rests_between(rows, at + 1, spec_rows_down(rows, at, stride) + 1) == stride
            || spec_rest_from(rows, spec_rows_down(rows, at, stride) + 1) is None,
    decreases stride,
{
    assert(spec_rests_between(rows, at + 1, at + 1) == 0);
    if stride > 0 {
        lemma_tl5_rest_from(rows, at + 1);
        if let Some(next) = spec_rest_from(rows, at + 1) {
            lemma_tl16_rows_down(rows, next, (stride - 1) as nat);
            let to = spec_rows_down(rows, next, (stride - 1) as nat);
            lemma_tl15_split(rows, at + 1, next + 1, to + 1);
            lemma_tl15_none(rows, at + 1, next);
            assert(spec_rests_between(rows, at + 1, next + 1) == 1);
        }
    }
}

/// TL-16. Paging up from a row the selection may rest on: the answer is
/// such a row at or before it, and it passes no more such rows than the
/// stride, and fewer only at the oldest.
proof fn lemma_tl16_rows_up(rows: Seq<ListRow>, at: int, stride: nat)
    requires
        spec_rests(rows, at),
    ensures
        spec_rows_up(rows, at, stride) <= at,
        spec_rests(rows, spec_rows_up(rows, at, stride)),
        spec_rests_between(rows, spec_rows_up(rows, at, stride), at) <= stride,
        spec_rests_between(rows, spec_rows_up(rows, at, stride), at) == stride || forall|i: int|
            0 <= i < spec_rows_up(rows, at, stride) ==> !spec_rests(rows, i),
    decreases stride,
{
    assert(spec_rests_between(rows, at, at) == 0);
    lemma_tl5_rest_before(rows, at);
    if stride > 0 {
        if let Some(prev) = spec_rest_before(rows, at) {
            lemma_tl16_rows_up(rows, prev, (stride - 1) as nat);
            let to = spec_rows_up(rows, prev, (stride - 1) as nat);
            lemma_tl15_split(rows, to, prev, at);
            lemma_tl15_split(rows, prev, prev + 1, at);
            lemma_tl15_none(rows, prev + 1, at);
            assert(spec_rests_between(rows, prev, prev) == 0);
        }
    }
}

/// TL-16. In a list whose every row the selection may rest on, paging moves
/// the stride, or to the end.
proof fn lemma_tl16_rows_where_all_rest(rows: Seq<ListRow>, at: int, stride: nat)
    requires
        0 <= at < rows.len(),
        forall|i: int| 0 <= i < rows.len() ==> spec_rests(rows, i),
    ensures
        spec_rows_down(rows, at, stride) == if at + stride < rows.len() {
            at + stride
        } else {
            rows.len() - 1
        },
        spec_rows_up(rows, at, stride) == if at - stride >= 0 {
            at - stride
        } else {
            0
        },
    decreases stride,
{
    if stride > 0 {
        if at + 1 < rows.len() {
            assert(spec_rest_from(rows, at + 1) == Some(at + 1));
            lemma_tl16_rows_where_all_rest(rows, at + 1, (stride - 1) as nat);
        } else {
            assert(spec_rest_from(rows, at + 1) is None);
        }
        if at > 0 {
            assert(spec_rest_before(rows, at) == Some(at - 1));
            lemma_tl16_rows_where_all_rest(rows, at - 1, (stride - 1) as nat);
        } else {
            assert(spec_rest_before(rows, at) is None);
        }
    }
}

/// TL-9, by induction over the first `n` keys: the place found among them
/// holds the key and no place before it does, and there is none exactly
/// when none of them holds it.
proof fn lemma_tl9_key_among_the_first(keys: Seq<u64>, key: u64, n: nat)
    requires
        n <= keys.len(),
    ensures
        spec_key_place(keys, key, n) is None <==> forall|i: int| 0 <= i < n ==> keys[i] != key,
        spec_key_place(keys, key, n) matches Some(at) ==> {
            &&& 0 <= at < n
            &&& keys[at] == key
            &&& forall|i: int| 0 <= i < at ==> keys[i] != key
        },
    decreases n,
{
    if n > 0 {
        lemma_tl9_key_among_the_first(keys, key, (n - 1) as nat);
    }
}

/// TL-9, by induction from `from` to the end of the list as it was: no row
/// from `from` on is left exactly when none of their keys has a row in the
/// list as it is, and the first of them that is left, `j`, gives the
/// answer.
proof fn lemma_tl9_left_from(before: Seq<u64>, after: Seq<ListRow>, from: int, j: int)
    requires
        0 <= from,
    ensures
        spec_left_from(before, after, from) is None <==> forall|i: int|
            from <= i < before.len() ==> spec_place_of(
                after,
                #[trigger] before[i],
                after.len(),
            ) is None,
        (from <= j < before.len() && spec_place_of(after, before[j], after.len()) is Some && (
        forall|i: int|
            from <= i < j ==> spec_place_of(after, #[trigger] before[i], after.len()) is None))
            ==> spec_left_from(before, after, from) == spec_place_of(after, before[j], after.len()),
    decreases before.len() - from,
{
    if from < before.len() {
        lemma_tl9_left_from(before, after, from + 1, j);
    }
}

/// TL-9, by induction over `to`: no row before `to` in the list as it was
/// is left exactly when none of their keys has a row in the list as it is,
/// and the last of them that is left, `j`, gives the answer.
proof fn lemma_tl9_left_before(before: Seq<u64>, after: Seq<ListRow>, to: int, j: int)
    requires
        0 <= to <= before.len(),
    ensures
        spec_left_before(before, after, to) is None <==> forall|i: int|
            0 <= i < to ==> spec_place_of(after, #[trigger] before[i], after.len()) is None,
        (0 <= j < to && spec_place_of(after, before[j], after.len()) is Some && (forall|i: int|
            j < i < to ==> spec_place_of(after, #[trigger] before[i], after.len()) is None))
            ==> spec_left_before(before, after, to) == spec_place_of(after, before[j], after.len()),
    decreases to,
{
    if to > 0 {
        lemma_tl9_left_before(before, after, to - 1, j);
    }
}

/// TL-9: the old row whose key gives the answer of `spec_left_from`.
proof fn lemma_tl9_left_from_witness(before: Seq<u64>, after: Seq<ListRow>, from: int) -> (k: int)
    requires
        0 <= from,
        spec_left_from(before, after, from) is Some,
    ensures
        from <= k < before.len(),
        spec_left_from(before, after, from) == spec_place_of(after, before[k], after.len()),
    decreases before.len() - from,
{
    if spec_place_of(after, before[from], after.len()) is Some {
        from
    } else {
        lemma_tl9_left_from_witness(before, after, from + 1)
    }
}

/// TL-9: the old row whose key gives the answer of `spec_left_before`.
proof fn lemma_tl9_left_before_witness(before: Seq<u64>, after: Seq<ListRow>, to: int) -> (k: int)
    requires
        spec_left_before(before, after, to) is Some,
    ensures
        0 <= k < to <= before.len(),
        spec_left_before(before, after, to) == spec_place_of(after, before[k], after.len()),
    decreases to,
{
    if spec_place_of(after, before[to - 1], after.len()) is Some {
        to - 1
    } else {
        lemma_tl9_left_before_witness(before, after, to - 1)
    }
}

/// TL-8 to TL-10: the row the selection stands on once the rows have
/// changed is one it may rest on, and it has the selected key or a key the
/// list as it was held.
proof fn lemma_tl10_the_row_found_is_left(before: Seq<u64>, after: Seq<ListRow>, key: u64)
    ensures
        spec_selection_after(before, after, Some(key)) matches Some(to) ==> spec_rests(after, to)
            && (after[to].key == key || exists|i: int|
            0 <= i < before.len() && before[i] == after[to].key),
{
    lemma_tl4_place_among_the_first(after, key, after.len());
    if spec_place_of(after, key, after.len()) is None {
        if let Some(was) = spec_key_place(before, key, before.len()) {
            if spec_left_from(before, after, was + 1) is Some {
                let k = lemma_tl9_left_from_witness(before, after, was + 1);
                lemma_tl4_place_among_the_first(after, before[k], after.len());
            } else if spec_left_before(before, after, was) is Some {
                let k = lemma_tl9_left_before_witness(before, after, was);
                lemma_tl4_place_among_the_first(after, before[k], after.len());
            }
        }
    }
}

} // verus!
