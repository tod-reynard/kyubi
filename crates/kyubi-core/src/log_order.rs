// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log viewer's table: the order its rows stand in under a sort, and the
//! sort a press on a column's header or a key gives (D155).
//!
//! Component 58, properties LO-1 to LO-8, *The log table's order*, of
//! [verification.md](../../../docs/verification.md). Which records the table
//! lists is [`crate::log_filter`]'s; this module puts them in order. The
//! shell converts each record the query keeps to a [`LogRow`], whose texts
//! are the UTF-8 bytes of what the row draws, and calls [`log_order`]. The
//! answer is the places of the rows, the first to draw first:
//!
//! - by the sort's column: the order recorded, the severity (`error` first),
//!   or a text byte by byte, with a record of no account before any account;
//! - rows the column does not tell apart by the order recorded, and then as
//!   they were given;
//! - descending, the exact reverse of all that.
//!
//! A row's texts are the user's values in the clear: nothing here is written
//! to a log, and [`LogRow`]'s `Debug` prints lengths.
use crate::log_filter::Level;
use vstd::prelude::*;

verus! {

/// LO-3. Whether the text `a` comes before the text `b` from place `at` on,
/// the bytes before `at` being the same in both: at the first place where
/// they differ `a` has the lower byte, or `a` ends there and `b` goes on.
pub closed spec fn spec_text_before_from(a: Seq<u8>, b: Seq<u8>, at: int) -> bool
    decreases a.len() - at,
{
    if at < 0 || at >= b.len() {
        false
    } else if at >= a.len() {
        true
    } else if a[at] != b[at] {
        a[at] < b[at]
    } else {
        spec_text_before_from(a, b, at + 1)
    }
}

/// LO-3. Whether the text `a` comes before the text `b`, byte by byte.
pub closed spec fn spec_text_before(a: Seq<u8>, b: Seq<u8>) -> bool {
    spec_text_before_from(a, b, 0)
}

/// LO-3. Whether the account `a` comes before the account `b`: no account
/// before any account, and two accounts by their texts.
pub closed spec fn spec_account_before(a: Option<&[u8]>, b: Option<&[u8]>) -> bool {
    match (a, b) {
        (None, Some(_)) => true,
        (Some(x), Some(y)) => spec_text_before(x@, y@),
        _ => false,
    }
}

/// LO-2. Where a level stands when the levels are sorted ascending: the most
/// severe first.
pub closed spec fn spec_level_place(level: Level) -> int {
    match level {
        Level::Error => 0,
        Level::Warn => 1,
        Level::Info => 2,
        Level::Debug => 3,
        Level::Trace => 4,
    }
}

/// LO-2. Whether `column` puts the row `a` before the row `b` when it is
/// sorted ascending. Each column compares what it shows and nothing else;
/// `Time` compares the sequence numbers.
pub closed spec fn spec_column_before(column: Column, a: LogRow<'_>, b: LogRow<'_>) -> bool {
    match column {
        Column::Time => a.seq < b.seq,
        Column::Level => spec_level_place(a.level) < spec_level_place(b.level),
        Column::Account => spec_account_before(a.account, b.account),
        Column::Event => spec_text_before(a.event@, b.event@),
        Column::Source => spec_text_before(a.source@, b.source@),
        Column::Details => spec_text_before(a.details@, b.details@),
    }
}

/// LO-4. Whether the row at place `p` stands before the row at place `q` in
/// the ascending order: the column puts it first; or the column does not
/// tell the two apart and it was recorded first; or it does not, both have
/// one sequence number, and it was given first.
pub closed spec fn spec_stands_before(
    rows: Seq<LogRow<'_>>,
    column: Column,
    p: int,
    q: int,
) -> bool {
    if spec_column_before(column, rows[p], rows[q]) {
        true
    } else if spec_column_before(column, rows[q], rows[p]) {
        false
    } else if rows[p].seq != rows[q].seq {
        rows[p].seq < rows[q].seq
    } else {
        p < q
    }
}

/// LO-1 and LO-4. Whether `order` is the ascending order of the rows by
/// `column`: it holds places of rows and no other, it holds every row's
/// place, and each place it holds stands before every place after it.
pub closed spec fn spec_ascending(
    rows: Seq<LogRow<'_>>,
    column: Column,
    order: Seq<usize>,
) -> bool {
    &&& forall|k: int| 0 <= k < order.len() ==> (#[trigger] order[k]) < rows.len()
    &&& forall|p: usize| p < rows.len() ==> #[trigger] order.contains(p)
    &&& forall|j: int, k: int|
        0 <= j < k < order.len() ==> spec_stands_before(
            rows,
            column,
            #[trigger] order[j] as int,
            #[trigger] order[k] as int,
        )
}

/// LO-5. Whether `order` is the rows' order under `sort`: the ascending
/// order by its column, or, descending, the reverse of that.
pub closed spec fn spec_shown(rows: Seq<LogRow<'_>>, sort: Sort, order: Seq<usize>) -> bool {
    if sort.descending {
        spec_ascending(rows, sort.column, order.reverse())
    } else {
        spec_ascending(rows, sort.column, order)
    }
}

/// LO-7. The sort the first press on a column's header gives: ascending.
pub closed spec fn spec_first_sort(column: Column) -> Sort {
    Sort { column, descending: false }
}

/// LO-7. The sort after a press on the header of `pressed`: the column
/// sorted by already is reversed, and any other column gets its first sort.
pub closed spec fn spec_sort_after_press(current: Sort, pressed: Column) -> Sort {
    if pressed == current.column {
        Sort { column: current.column, descending: !current.descending }
    } else {
        spec_first_sort(pressed)
    }
}

/// LO-7. Where a column stands in the table, from the left.
pub closed spec fn spec_column_place(column: Column) -> int {
    match column {
        Column::Time => 0,
        Column::Level => 1,
        Column::Account => 2,
        Column::Event => 3,
        Column::Source => 4,
        Column::Details => 5,
    }
}

/// LO-7. The table's columns, from the left.
pub closed spec fn spec_columns() -> Seq<Column> {
    seq![
        Column::Time,
        Column::Level,
        Column::Account,
        Column::Event,
        Column::Source,
        Column::Details,
    ]
}

/// LO-7. The sort after a step to the next column: the first sort of the
/// column one place to the right, and of the first column after the last.
pub closed spec fn spec_next_sort(current: Sort) -> Sort {
    spec_first_sort(spec_columns()[(spec_column_place(current.column) + 1) % 6])
}

/// A column of the log viewer's table, from the left.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// The time, sorted by the order recorded.
    Time,
    /// The level, sorted by severity.
    Level,
    /// The account's user ID, or its `acct-id` tag.
    Account,
    /// The event's name.
    Event,
    /// The module that emitted it.
    Source,
    /// The event's message and the fields.
    Details,
}

/// What the table is sorted by, and which way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    /// The column.
    pub column: Column,
    /// Whether the order is the reverse of the column's ascending order,
    /// which is oldest first, `error` first, or A to Z.
    pub descending: bool,
}

/// A row of the table, as its order reads it. The texts are the UTF-8 bytes
/// of what the row draws, the user's values in the clear, borrowed so that
/// the order makes no copy of them.
pub struct LogRow<'a> {
    /// The record's sequence number: the order recorded.
    pub seq: u64,
    /// The record's level.
    pub level: Level,
    /// The account drawn, or `None` for a record of no account.
    pub account: Option<&'a [u8]>,
    /// The event's name.
    pub event: &'a [u8],
    /// The module that emitted it.
    pub source: &'a [u8],
    /// The event's message and the fields, as drawn.
    pub details: &'a [u8],
}

/// Decides the order of the log table's rows under a sort. The answer holds
/// places into `rows`, the first to draw first.
///
/// - LO-1: every row stands in the answer once, and nothing else does.
/// - LO-2, LO-3: the rows stand by the sort's column.
/// - LO-4: rows the column does not tell apart stand by sequence number, and
///   then as they were given.
/// - LO-5: descending is the exact reverse of ascending.
/// - LO-8: the function has no precondition and never panics.
pub fn log_order(rows: &[LogRow<'_>], sort: Sort) -> (order: Vec<usize>)
    ensures
        spec_shown(rows@, sort, order@),
        // LO-1. As many places as rows, none twice, and none that is no
        // row's.
        order@.len() == rows@.len(),
        order@.no_duplicates(),
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < rows@.len(),
        // LO-5. Ascending, each row stands before every later one;
        // descending, after it.
        !sort.descending ==> forall|j: int, k: int|
            0 <= j < k < order@.len() ==> spec_stands_before(
                rows@,
                sort.column,
                #[trigger] order@[j] as int,
                #[trigger] order@[k] as int,
            ),
        sort.descending ==> forall|j: int, k: int|
            0 <= j < k < order@.len() ==> spec_stands_before(
                rows@,
                sort.column,
                #[trigger] order@[k] as int,
                #[trigger] order@[j] as int,
            ),
{
    // A stub (D71): the verus-prover writes the body. It gives no places,
    // which LO-1 refuses for any rows but none.
    let _ = rows;
    let _ = sort;
    Vec::new()
}

/// The sort the first press on a column's header gives.
///
/// LO-7: ascending, for every column: oldest first, most severe first, no
/// account first and then A to Z, and A to Z.
pub fn first_sort(column: Column) -> (sort: Sort)
    ensures
        sort == spec_first_sort(column),
        sort.column == column,
        !sort.descending,
{
    // A stub (D71): the verus-prover writes the body.
    let _ = column;
    Sort { column: Column::Time, descending: false }
}

/// The sort after a press on the header of `pressed`.
///
/// LO-7: the column sorted by already is reversed; any other gets its
/// [`first_sort`]. Pressing the current column is what `log::ReverseSort`
/// does.
pub fn sort_after_press(current: Sort, pressed: Column) -> (sort: Sort)
    ensures
        sort == spec_sort_after_press(current, pressed),
        sort.column == pressed,
        pressed == current.column ==> sort.descending == !current.descending,
        pressed != current.column ==> !sort.descending,
{
    // A stub (D71): the verus-prover writes the body.
    let _ = pressed;
    current
}

/// The sort after `log::SortNextColumn`.
///
/// LO-7: the [`first_sort`] of the next column in the order of the table,
/// `Time` after `Details`, whichever way the current one is sorted.
pub fn next_sort(current: Sort) -> (sort: Sort)
    ensures
        sort == spec_next_sort(current),
        !sort.descending,
        current.column is Time ==> sort.column is Level,
        current.column is Level ==> sort.column is Account,
        current.column is Account ==> sort.column is Event,
        current.column is Event ==> sort.column is Source,
        current.column is Source ==> sort.column is Details,
        current.column is Details ==> sort.column is Time,
{
    // A stub (D71): the verus-prover writes the body.
    current
}

/// LO-2, stated apart from `spec_column_before`'s match. `Time` compares the
/// sequence numbers alone. `Level` puts `error` before every other level,
/// `warn` before the three less severe, `info` before `debug` and `trace`,
/// and `debug` before `trace`, and tells two rows of one level not apart.
/// Each of the other columns compares its own text.
pub proof fn lemma_lo2_what_each_column_compares(a: LogRow<'_>, b: LogRow<'_>)
    ensures
        spec_column_before(Column::Time, a, b) <==> a.seq < b.seq,
        a.level is Error && !(b.level is Error) ==> spec_column_before(Column::Level, a, b),
        a.level is Warn && (b.level is Info || b.level is Debug || b.level is Trace)
            ==> spec_column_before(Column::Level, a, b),
        a.level is Info && (b.level is Debug || b.level is Trace) ==> spec_column_before(
            Column::Level,
            a,
            b,
        ),
        a.level is Debug && b.level is Trace ==> spec_column_before(Column::Level, a, b),
        a.level == b.level ==> !spec_column_before(Column::Level, a, b),
        spec_column_before(Column::Level, a, b) ==> !spec_column_before(Column::Level, b, a),
        a.account is None ==> (spec_column_before(Column::Account, a, b) <==> b.account is Some),
        a.account is Some && b.account is None ==> !spec_column_before(Column::Account, a, b),
        a.account is Some && b.account is Some ==> (spec_column_before(Column::Account, a, b)
            <==> spec_text_before(a.account->0@, b.account->0@)),
        spec_column_before(Column::Event, a, b) <==> spec_text_before(a.event@, b.event@),
        spec_column_before(Column::Source, a, b) <==> spec_text_before(a.source@, b.source@),
        spec_column_before(Column::Details, a, b) <==> spec_text_before(a.details@, b.details@),
{
}

/// LO-3, stated apart from the recursion. A text comes before another
/// exactly when it is a proper prefix of it, or the two are the same up to
/// some place where it has the lower byte.
pub proof fn lemma_lo3_the_first_difference_decides(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_text_before(a, b) <==> {
            ||| a.len() < b.len() && a == b.subrange(0, a.len() as int)
            ||| exists|at: int|
                0 <= at < a.len() && at < b.len() && (#[trigger] a[at]) < b[at] && a.subrange(0, at)
                    == b.subrange(0, at)
        },
{
}

/// LO-3 in values: the empty text before `a`; `a` before `ab`; `ab` before
/// `b`, where the first byte decides over the length; `a10` before `a9`,
/// digits being bytes too; `Z` before `a`, capitals before small letters;
/// `z` before the two bytes of `é`, compared as numbers without a sign. No
/// text comes before itself.
pub proof fn lemma_lo3_texts_in_values()
    ensures
        spec_text_before(Seq::<u8>::empty(), seq![b'a']),
        !spec_text_before(seq![b'a'], Seq::<u8>::empty()),
        !spec_text_before(Seq::<u8>::empty(), Seq::<u8>::empty()),
        spec_text_before(seq![b'a'], seq![b'a', b'b']),
        !spec_text_before(seq![b'a', b'b'], seq![b'a']),
        !spec_text_before(seq![b'a', b'b'], seq![b'a', b'b']),
        spec_text_before(seq![b'a', b'b'], seq![b'b']),
        !spec_text_before(seq![b'b'], seq![b'a', b'b']),
        spec_text_before(seq![b'a', b'1', b'0'], seq![b'a', b'9']),
        spec_text_before(seq![b'Z'], seq![b'a']),
        spec_text_before(seq![b'z'], seq![0xc3u8, 0xa9u8]),
        !spec_text_before(seq![0xc3u8, 0xa9u8], seq![b'z']),
{
}

/// LO-4 in cases. What the column says goes first, whatever the sequence
/// numbers and places say. Where it says nothing the row recorded first
/// stands first, whatever the places say, and of two rows with one sequence
/// number the one given first.
pub proof fn lemma_lo4_ties_stand_as_recorded(rows: Seq<LogRow<'_>>, column: Column, p: int, q: int)
    ensures
        spec_column_before(column, rows[p], rows[q]) ==> spec_stands_before(rows, column, p, q),
        ({
            &&& !spec_column_before(column, rows[p], rows[q])
            &&& !spec_column_before(column, rows[q], rows[p])
        }) ==> {
            &&& rows[p].seq < rows[q].seq ==> spec_stands_before(rows, column, p, q)
            &&& rows[p].seq > rows[q].seq ==> !spec_stands_before(rows, column, p, q)
            &&& rows[p].seq == rows[q].seq ==> (spec_stands_before(rows, column, p, q) <==> p < q)
        },
{
}

/// LO-5, as a relation: the descending order is the ascending one read from
/// its end.
pub proof fn lemma_lo5_descending_is_the_reverse(
    rows: Seq<LogRow<'_>>,
    column: Column,
    up: Seq<usize>,
    down: Seq<usize>,
)
    requires
        spec_shown(rows, Sort { column, descending: false }, up),
        spec_shown(rows, Sort { column, descending: true }, down),
    ensures
        down.len() == up.len(),
        forall|k: int| 0 <= k < up.len() ==> #[trigger] down[k] == up[up.len() - 1 - k],
{
}

/// LO-6. The ascending order is a strict total order of the rows' places:
/// no place stands before itself, of two places exactly one stands before
/// the other, and the order carries over a place in between.
pub proof fn lemma_lo6_every_two_rows_are_ordered(
    rows: Seq<LogRow<'_>>,
    column: Column,
    p: int,
    q: int,
    r: int,
)
    ensures
        !spec_stands_before(rows, column, p, p),
        p != q ==> (spec_stands_before(rows, column, p, q) <==> !spec_stands_before(
            rows,
            column,
            q,
            p,
        )),
        spec_stands_before(rows, column, p, q) && spec_stands_before(rows, column, q, r)
            ==> spec_stands_before(rows, column, p, r),
{
}

/// LO-6. One order: two answers for the same rows and sort are the same
/// list. So the answer does not depend on how it is sorted, and sorting
/// again the same rows moves none of them.
pub proof fn lemma_lo6_the_order_is_the_only_one(
    rows: Seq<LogRow<'_>>,
    sort: Sort,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_shown(rows, sort, one),
        spec_shown(rows, sort, other),
    ensures
        one == other,
{
}

/// LO-1 to LO-5 in a table of five rows, sorted by each column. The rows,
/// each with its sequence number, level, account, event, source and details:
///
/// - 0: 10, `info`, none, `sync`, `b`, nothing;
/// - 1: 11, `error`, `@b`, `send`, `a`, `x=1`;
/// - 2: 12, `trace`, `@a`, `sync`, `b`, `x=1`;
/// - 3: 9, `error`, an empty account, `syn`, `a`, `x`;
/// - 4: 11, `warn`, none, `sync`, `b`, `x=10`.
///
/// Row 3 was recorded before the rows given ahead of it, and rows 1 and 4
/// have one sequence number.
pub proof fn lemma_lo_a_table_in_values(rows: Seq<LogRow<'_>>)
    requires
        rows.len() == 5,
        rows[0].seq == 10,
        rows[0].level is Info,
        rows[0].account is None,
        rows[0].event@ == seq![b's', b'y', b'n', b'c'],
        rows[0].source@ == seq![b'b'],
        rows[0].details@ == Seq::<u8>::empty(),
        rows[1].seq == 11,
        rows[1].level is Error,
        rows[1].account is Some,
        rows[1].account->0@ == seq![b'@', b'b'],
        rows[1].event@ == seq![b's', b'e', b'n', b'd'],
        rows[1].source@ == seq![b'a'],
        rows[1].details@ == seq![b'x', b'=', b'1'],
        rows[2].seq == 12,
        rows[2].level is Trace,
        rows[2].account is Some,
        rows[2].account->0@ == seq![b'@', b'a'],
        rows[2].event@ == seq![b's', b'y', b'n', b'c'],
        rows[2].source@ == seq![b'b'],
        rows[2].details@ == seq![b'x', b'=', b'1'],
        rows[3].seq == 9,
        rows[3].level is Error,
        rows[3].account is Some,
        rows[3].account->0@ == Seq::<u8>::empty(),
        rows[3].event@ == seq![b's', b'y', b'n'],
        rows[3].source@ == seq![b'a'],
        rows[3].details@ == seq![b'x'],
        rows[4].seq == 11,
        rows[4].level is Warn,
        rows[4].account is None,
        rows[4].event@ == seq![b's', b'y', b'n', b'c'],
        rows[4].source@ == seq![b'b'],
        rows[4].details@ == seq![b'x', b'=', b'1', b'0'],
    ensures
        spec_shown(
            rows,
            Sort { column: Column::Time, descending: false },
            seq![3usize, 0, 1, 4, 2],
        ),
        spec_shown(rows, Sort { column: Column::Time, descending: true }, seq![2usize, 4, 1, 0, 3]),
        spec_shown(
            rows,
            Sort { column: Column::Level, descending: false },
            seq![3usize, 1, 4, 0, 2],
        ),
        spec_shown(
            rows,
            Sort { column: Column::Level, descending: true },
            seq![2usize, 0, 4, 1, 3],
        ),
        spec_shown(
            rows,
            Sort { column: Column::Account, descending: false },
            seq![0usize, 4, 3, 2, 1],
        ),
        spec_shown(
            rows,
            Sort { column: Column::Event, descending: false },
            seq![1usize, 3, 0, 4, 2],
        ),
        spec_shown(
            rows,
            Sort { column: Column::Source, descending: false },
            seq![3usize, 1, 0, 4, 2],
        ),
        spec_shown(
            rows,
            Sort { column: Column::Details, descending: false },
            seq![0usize, 3, 1, 2, 4],
        ),
{
}

/// LO-7, what a first press shows, read off two rows of the list with the
/// first above the second: by `Time` the first was recorded no later; by
/// `Level` it is no less severe, so an `error` has only errors above it and a
/// `trace` only traces below it; by `Account` a record of no account has only
/// such records above it; and by a text the second never comes before the
/// first.
pub proof fn lemma_lo7_what_a_first_press_shows(
    rows: Seq<LogRow<'_>>,
    column: Column,
    order: Seq<usize>,
    j: int,
    k: int,
)
    requires
        spec_shown(rows, spec_first_sort(column), order),
        0 <= j < k < order.len(),
    ensures
        ({
            let first = rows[order[j] as int];
            let second = rows[order[k] as int];
            &&& column is Time ==> first.seq <= second.seq
            &&& column is Level ==> {
                &&& second.level is Error ==> first.level is Error
                &&& second.level is Warn ==> first.level is Error || first.level is Warn
                &&& second.level is Info ==> !(first.level is Debug || first.level is Trace)
                &&& first.level is Trace ==> second.level is Trace
            }
            &&& column is Account ==> {
                &&& second.account is None ==> first.account is None
                &&& first.account is Some ==> !spec_text_before(
                    second.account->0@,
                    first.account->0@,
                )
            }
            &&& column is Event ==> !spec_text_before(second.event@, first.event@)
            &&& column is Source ==> !spec_text_before(second.source@, first.source@)
            &&& column is Details ==> !spec_text_before(second.details@, first.details@)
        }),
{
}

/// LO-7, as relations. Two presses on a column that is not sorted by give
/// its first sort and then the reverse; a third gives the first again. Two
/// presses on the column sorted by change nothing. Six steps to the next
/// column come back to the column they left, in its first sort.
pub proof fn lemma_lo7_presses_and_steps(current: Sort, pressed: Column)
    ensures
        ({
            let once = spec_sort_after_press(current, pressed);
            let twice = spec_sort_after_press(once, pressed);
            &&& pressed != current.column ==> once == spec_first_sort(pressed)
            &&& twice.column == pressed && twice.descending != once.descending
            &&& spec_sort_after_press(twice, pressed) == once
            &&& pressed == current.column ==> twice == current
        }),
        spec_next_sort(
            spec_next_sort(spec_next_sort(spec_next_sort(spec_next_sort(spec_next_sort(current))))),
        ) == spec_first_sort(current.column),
{
}

} // verus!
