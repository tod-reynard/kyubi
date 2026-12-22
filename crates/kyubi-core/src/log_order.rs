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

/// Each place of `places` stands before every place after it.
spec fn spec_in_order(rows: Seq<LogRow<'_>>, column: Column, places: Seq<usize>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < places.len() ==> spec_stands_before(
            rows,
            column,
            #[trigger] places[j] as int,
            #[trigger] places[k] as int,
        )
}

/// Each place of `first` stands before every place of `list` from `from` on.
spec fn spec_before_rest(
    rows: Seq<LogRow<'_>>,
    column: Column,
    first: Seq<usize>,
    list: Seq<usize>,
    from: int,
) -> bool {
    forall|j: int, k: int|
        0 <= j < first.len() && from <= k < list.len() ==> spec_stands_before(
            rows,
            column,
            #[trigger] first[j] as int,
            #[trigger] list[k] as int,
        )
}

/// `places` holds the places from `from` up to `to`, each once and no other,
/// in the ascending order.
spec fn spec_sorted(
    rows: Seq<LogRow<'_>>,
    column: Column,
    from: int,
    to: int,
    places: Seq<usize>,
) -> bool {
    &&& places.len() == to - from
    &&& forall|k: int| 0 <= k < places.len() ==> from <= (#[trigger] places[k]) < to
    &&& forall|p: usize| from <= p < to ==> #[trigger] places.contains(p)
    &&& spec_in_order(rows, column, places)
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

/// Which of two numbers is the lower: `Some(true)` for `a`, `Some(false)` for
/// `b`, `None` when they are the same.
fn lower_number(a: u64, b: u64) -> (first: Option<bool>)
    ensures
        first == Some(true) <==> a < b,
        first == Some(false) <==> b < a,
{
    if a == b {
        None
    } else {
        Some(a < b)
    }
}

/// Where a level stands when the levels are sorted ascending.
fn level_place(level: Level) -> (place: u64)
    ensures
        place == spec_level_place(level),
{
    match level {
        Level::Error => 0,
        Level::Warn => 1,
        Level::Info => 2,
        Level::Debug => 3,
        Level::Trace => 4,
    }
}

/// Which of two texts comes before the other: `Some(true)` for `a`,
/// `Some(false)` for `b`, `None` when they are the same. It reads the bytes
/// once, up to the first place where they differ.
fn earlier_text(a: &[u8], b: &[u8]) -> (first: Option<bool>)
    ensures
        first == Some(true) <==> spec_text_before(a@, b@),
        first == Some(false) <==> spec_text_before(b@, a@),
{
    let mut at: usize = 0;
    while at < a.len() && at < b.len()
        invariant
            at <= a@.len(),
            at <= b@.len(),
            spec_text_before(a@, b@) == spec_text_before_from(a@, b@, at as int),
            spec_text_before(b@, a@) == spec_text_before_from(b@, a@, at as int),
        decreases a@.len() - at,
    {
        if a[at] != b[at] {
            return Some(a[at] < b[at]);
        }
        at += 1;
    }
    if a.len() == b.len() {
        None
    } else {
        Some(a.len() < b.len())
    }
}

/// Which of two rows the column puts before the other: `Some(true)` for `a`,
/// `Some(false)` for `b`, `None` when it does not tell them apart.
fn column_puts_first(column: Column, a: &LogRow<'_>, b: &LogRow<'_>) -> (first: Option<bool>)
    ensures
        first == Some(true) <==> spec_column_before(column, *a, *b),
        first == Some(false) <==> spec_column_before(column, *b, *a),
{
    match column {
        Column::Time => lower_number(a.seq, b.seq),
        Column::Level => lower_number(level_place(a.level), level_place(b.level)),
        Column::Account => match (a.account, b.account) {
            (None, None) => None,
            (None, Some(_)) => Some(true),
            (Some(_), None) => Some(false),
            (Some(x), Some(y)) => earlier_text(x, y),
        },
        Column::Event => earlier_text(a.event, b.event),
        Column::Source => earlier_text(a.source, b.source),
        Column::Details => earlier_text(a.details, b.details),
    }
}

/// Whether the row at place `p` stands before the row at place `q` in the
/// ascending order.
fn stands_before(rows: &[LogRow<'_>], column: Column, p: usize, q: usize) -> (before: bool)
    requires
        p < rows@.len(),
        q < rows@.len(),
    ensures
        before == spec_stands_before(rows@, column, p as int, q as int),
{
    let a = &rows[p];
    let b = &rows[q];
    match column_puts_first(column, a, b) {
        Some(first) => first,
        None => if a.seq == b.seq {
            p < q
        } else {
            a.seq < b.seq
        },
    }
}

/// The places of `left` and of `right`, each in the ascending order, in one
/// list in that order: the lower of the two first places, over and over.
/// `left` holds the places from `from` up to `middle`, and `right` those from
/// there up to `to`.
fn merged(
    rows: &[LogRow<'_>],
    column: Column,
    left: &[usize],
    right: &[usize],
    Ghost(from): Ghost<int>,
    Ghost(middle): Ghost<int>,
    Ghost(to): Ghost<int>,
) -> (places: Vec<usize>)
    requires
        0 <= from <= middle <= to <= rows@.len(),
        to <= usize::MAX,
        spec_sorted(rows@, column, from, middle, left@),
        spec_sorted(rows@, column, middle, to, right@),
    ensures
        spec_sorted(rows@, column, from, to, places@),
{
    let mut places: Vec<usize> = Vec::with_capacity(left.len() + right.len());
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < left.len() || j < right.len()
        invariant
            0 <= from <= middle <= to <= rows@.len(),
            spec_sorted(rows@, column, from, middle, left@),
            spec_sorted(rows@, column, middle, to, right@),
            i <= left@.len(),
            j <= right@.len(),
            places@.len() == i + j,
            forall|k: int| 0 <= k < places@.len() ==> from <= (#[trigger] places@[k]) < to,
            forall|k: int| 0 <= k < i ==> places@.contains(#[trigger] left@[k]),
            forall|k: int| 0 <= k < j ==> places@.contains(#[trigger] right@[k]),
            spec_in_order(rows@, column, places@),
            spec_before_rest(rows@, column, places@, left@, i as int),
            spec_before_rest(rows@, column, places@, right@, j as int),
        decreases left@.len() - i + right@.len() - j,
    {
        let from_right = if i == left.len() {
            true
        } else if j == right.len() {
            false
        } else {
            stands_before(rows, column, right[j], left[i])
        };
        proof {
            if i < left@.len() && j < right@.len() {
                lemma_lo6_every_two_rows_are_ordered(
                    rows@,
                    column,
                    left@[i as int] as int,
                    right@[j as int] as int,
                    left@[i as int] as int,
                );
            }
        }
        if from_right {
            proof {
                lemma_take(rows@, column, places@, right@, j as int, left@, i as int);
            }
            places.push(right[j]);
            j += 1;
        } else {
            proof {
                lemma_take(rows@, column, places@, left@, i as int, right@, j as int);
            }
            places.push(left[i]);
            i += 1;
        }
    }
    proof {
        assert forall|p: usize| from <= p < to implies #[trigger] places@.contains(p) by {
            if p < middle {
                assert(left@.contains(p));
                let k = choose|k: int| 0 <= k < left@.len() && left@[k] == p;
            } else {
                assert(right@.contains(p));
                let k = choose|k: int| 0 <= k < right@.len() && right@[k] == p;
            }
        }
    }
    places
}

/// The places from `from` up to `to` in the ascending order: each half
/// sorted, and the two merged.
fn sorted_places(rows: &[LogRow<'_>], column: Column, from: usize, to: usize) -> (places: Vec<
    usize,
>)
    requires
        from <= to <= rows@.len(),
    ensures
        spec_sorted(rows@, column, from as int, to as int, places@),
    decreases to - from,
{
    let count = to - from;
    if count < 2 {
        let mut places: Vec<usize> = Vec::new();
        if count == 1 {
            places.push(from);
        }
        proof {
            if count == 1 {
                assert(places@[0] == from);
            }
        }
        return places;
    }
    let middle = from + count / 2;
    let left = sorted_places(rows, column, from, middle);
    let right = sorted_places(rows, column, middle, to);
    merged(
        rows,
        column,
        left.as_slice(),
        right.as_slice(),
        Ghost(from as int),
        Ghost(middle as int),
        Ghost(to as int),
    )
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
    let up = sorted_places(rows, sort.column, 0, rows.len());
    proof {
        lemma_in_order_once(rows@, sort.column, up@);
    }
    if !sort.descending {
        return up;
    }
    let count = up.len();
    let mut down: Vec<usize> = Vec::with_capacity(count);
    while down.len() < count
        invariant
            count == up@.len(),
            down@.len() <= count,
            forall|k: int| 0 <= k < down@.len() ==> #[trigger] down@[k] == up@[count - 1 - k],
        decreases count - down@.len(),
    {
        down.push(up[count - 1 - down.len()]);
    }
    proof {
        assert(down@.reverse() =~= up@);
    }
    down
}

/// Whether two columns are one.
fn same_column(a: Column, b: Column) -> (same: bool)
    ensures
        same == (a == b),
{
    match a {
        Column::Time => matches!(b, Column::Time),
        Column::Level => matches!(b, Column::Level),
        Column::Account => matches!(b, Column::Account),
        Column::Event => matches!(b, Column::Event),
        Column::Source => matches!(b, Column::Source),
        Column::Details => matches!(b, Column::Details),
    }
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
    Sort { column, descending: false }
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
    if same_column(pressed, current.column) {
        Sort { column: current.column, descending: !current.descending }
    } else {
        first_sort(pressed)
    }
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
    first_sort(
        match current.column {
            Column::Time => Column::Level,
            Column::Level => Column::Account,
            Column::Account => Column::Event,
            Column::Event => Column::Source,
            Column::Source => Column::Details,
            Column::Details => Column::Time,
        },
    )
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
    if spec_text_before(a, b) {
        let at = lemma_first_difference(a, b, 0);
        if at == a.len() {
            assert(a =~= b.subrange(0, a.len() as int));
        } else {
            assert(a.subrange(0, at) =~= b.subrange(0, at));
        }
    }
    if a.len() < b.len() && a == b.subrange(0, a.len() as int) {
        assert forall|k: int| 0 <= k < a.len() implies #[trigger] a[k] == b[k] by {}
        lemma_comes_first(a, b, a.len() as int);
    }
    if exists|at: int|
        0 <= at < a.len() && at < b.len() && (#[trigger] a[at]) < b[at] && a.subrange(0, at)
            == b.subrange(0, at) {
        let at = choose|at: int|
            0 <= at < a.len() && at < b.len() && (#[trigger] a[at]) < b[at] && a.subrange(0, at)
                == b.subrange(0, at);
        assert forall|k: int| 0 <= k < at implies #[trigger] a[k] == b[k] by {
            assert(b.subrange(0, at)[k] == b[k]);
        }
        lemma_comes_first(a, b, at);
    }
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
    lemma_comes_first(Seq::<u8>::empty(), seq![b'a'], 0);
    lemma_text_irreflexive(Seq::<u8>::empty(), 0);
    lemma_comes_first(seq![b'a'], seq![b'a', b'b'], 1);
    lemma_text_irreflexive(seq![b'a', b'b'], 0);
    lemma_comes_first(seq![b'a', b'b'], seq![b'b'], 0);
    lemma_comes_first(seq![b'a', b'1', b'0'], seq![b'a', b'9'], 1);
    lemma_comes_first(seq![b'Z'], seq![b'a'], 0);
    lemma_comes_first(seq![b'z'], seq![0xc3u8, 0xa9u8], 0);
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
    lemma_one_list(rows, column, up, down.reverse());
    assert forall|k: int| 0 <= k < up.len() implies #[trigger] down[k] == up[up.len() - 1 - k] by {}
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
    lemma_column_order(column, rows[p], rows[q], rows[r]);
    lemma_column_order(column, rows[q], rows[r], rows[p]);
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
    if sort.descending {
        lemma_one_list(rows, sort.column, one.reverse(), other.reverse());
        assert forall|k: int| 0 <= k < one.len() implies one[k] == other[k] by {
            assert(other.reverse()[one.len() - 1 - k] == other[k]);
        }
    } else {
        lemma_one_list(rows, sort.column, one, other);
    }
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
    lemma_five_in_order(rows, Column::Time, 3, 0, 1, 4, 2);
    lemma_five_in_order(rows, Column::Level, 3, 1, 4, 0, 2);
    // `Account`: the empty text, `@a`, `@b`.
    lemma_comes_first(rows[3].account->0@, rows[2].account->0@, 0);
    lemma_comes_first(rows[2].account->0@, rows[1].account->0@, 1);
    lemma_five_in_order(rows, Column::Account, 0, 4, 3, 2, 1);
    // `Event`: `send`, `syn`, `sync`.
    lemma_comes_first(rows[1].event@, rows[3].event@, 1);
    lemma_comes_first(rows[3].event@, rows[0].event@, 3);
    lemma_text_irreflexive(rows[0].event@, 0);
    lemma_five_in_order(rows, Column::Event, 1, 3, 0, 4, 2);
    // `Source`: `a`, `b`.
    lemma_text_irreflexive(rows[1].source@, 0);
    lemma_comes_first(rows[1].source@, rows[0].source@, 0);
    lemma_text_irreflexive(rows[0].source@, 0);
    lemma_five_in_order(rows, Column::Source, 3, 1, 0, 4, 2);
    // `Details`: the empty text, `x`, `x=1`, `x=10`.
    lemma_comes_first(rows[0].details@, rows[3].details@, 0);
    lemma_comes_first(rows[3].details@, rows[1].details@, 1);
    lemma_text_irreflexive(rows[1].details@, 0);
    lemma_comes_first(rows[2].details@, rows[4].details@, 3);
    lemma_five_in_order(rows, Column::Details, 0, 3, 1, 2, 4);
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
    let first = rows[order[j] as int];
    let second = rows[order[k] as int];
    lemma_column_order(column, first, second, first);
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

/// No text comes before itself from place `at` on.
proof fn lemma_text_irreflexive(a: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        !spec_text_before_from(a, a, at),
        at == 0 ==> !spec_text_before(a, a),
    decreases a.len() - at,
{
    if at < a.len() {
        lemma_text_irreflexive(a, at + 1);
    }
}

/// Of two texts, at most one comes before the other from place `at` on.
proof fn lemma_text_asymmetric(a: Seq<u8>, b: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_text_before_from(a, b, at) ==> !spec_text_before_from(b, a, at),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_text_asymmetric(a, b, at + 1);
    }
}

/// The order of texts from place `at` on carries over a text in between.
proof fn lemma_text_transitive(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_text_before_from(a, b, at) && spec_text_before_from(b, c, at)
            ==> spec_text_before_from(a, c, at),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && at < c.len() && a[at] == b[at] && b[at] == c[at] {
        lemma_text_transitive(a, b, c, at + 1);
    }
}

/// Two texts that agree before place `at`, neither of which comes before the
/// other from there on, are one text.
proof fn lemma_text_total(a: Seq<u8>, b: Seq<u8>, at: int)
    requires
        0 <= at <= a.len(),
        at <= b.len(),
        forall|k: int| 0 <= k < at ==> a[k] == b[k],
    ensures
        !spec_text_before_from(a, b, at) && !spec_text_before_from(b, a, at) ==> a == b,
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_text_total(a, b, at + 1);
    }
}

/// The order of texts: no text comes before itself, of two at most one comes
/// before the other, it carries over a text in between, and it tells two
/// apart unless they are one.
proof fn lemma_text_order(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    ensures
        !spec_text_before(a, a),
        spec_text_before(a, b) ==> !spec_text_before(b, a),
        spec_text_before(a, b) && spec_text_before(b, c) ==> spec_text_before(a, c),
        !spec_text_before(a, b) && !spec_text_before(b, a) ==> a == b,
{
    lemma_text_irreflexive(a, 0);
    lemma_text_asymmetric(a, b, 0);
    lemma_text_transitive(a, b, c, 0);
    lemma_text_total(a, b, 0);
}

/// Where `a`, which comes before `b` from place `from` on and is the same up
/// to there, has the lower byte, or ends.
proof fn lemma_first_difference(a: Seq<u8>, b: Seq<u8>, from: int) -> (at: int)
    requires
        0 <= from <= a.len(),
        from <= b.len(),
        forall|k: int| 0 <= k < from ==> a[k] == b[k],
        spec_text_before_from(a, b, from),
    ensures
        from <= at <= a.len(),
        at < b.len(),
        forall|k: int| 0 <= k < at ==> a[k] == b[k],
        at == a.len() || a[at] < b[at],
    decreases a.len() - from,
{
    if from < a.len() && a[from] == b[from] {
        lemma_first_difference(a, b, from + 1)
    } else {
        from
    }
}

/// A text that is the same as another up to `at`, and there ends or has the
/// lower byte, comes before it.
proof fn lemma_comes_first(a: Seq<u8>, b: Seq<u8>, at: int)
    requires
        0 <= at <= a.len(),
        at < b.len(),
        forall|k: int| 0 <= k < at ==> a[k] == b[k],
        at == a.len() || a[at] < b[at],
    ensures
        spec_text_before(a, b),
        !spec_text_before(b, a),
{
    lemma_comes_first_from(a, b, at, 0);
}

/// [`lemma_comes_first`], read from place `from` on.
proof fn lemma_comes_first_from(a: Seq<u8>, b: Seq<u8>, at: int, from: int)
    requires
        0 <= from <= at <= a.len(),
        at < b.len(),
        forall|k: int| 0 <= k < at ==> a[k] == b[k],
        at == a.len() || a[at] < b[at],
    ensures
        spec_text_before_from(a, b, from),
        !spec_text_before_from(b, a, from),
    decreases at - from,
{
    if from < at {
        lemma_comes_first_from(a, b, at, from + 1);
    }
}

/// The text of an account, or the empty text for none.
spec fn spec_account_text(account: Option<&[u8]>) -> Seq<u8> {
    match account {
        Some(text) => text@,
        None => Seq::empty(),
    }
}

/// What a column says of rows: it puts none before itself, of two at most one
/// before the other, it carries over a row in between, and a third row stands
/// the same way to two it does not tell apart.
proof fn lemma_column_order(column: Column, a: LogRow<'_>, b: LogRow<'_>, c: LogRow<'_>)
    ensures
        !spec_column_before(column, a, a),
        spec_column_before(column, a, b) ==> !spec_column_before(column, b, a),
        spec_column_before(column, a, b) && spec_column_before(column, b, c) ==> spec_column_before(
            column,
            a,
            c,
        ),
        !spec_column_before(column, a, b) && !spec_column_before(column, b, a) ==> {
            &&& spec_column_before(column, c, a) == spec_column_before(column, c, b)
            &&& spec_column_before(column, a, c) == spec_column_before(column, b, c)
        },
{
    match column {
        Column::Time | Column::Level => {},
        Column::Account => lemma_text_order(
            spec_account_text(a.account),
            spec_account_text(b.account),
            spec_account_text(c.account),
        ),
        Column::Event => lemma_text_order(a.event@, b.event@, c.event@),
        Column::Source => lemma_text_order(a.source@, b.source@, c.source@),
        Column::Details => lemma_text_order(a.details@, b.details@, c.details@),
    }
}

/// A step of the merge. `out` is in order and stands before what is left of
/// `mine`, from `i` on, and of `other`, from `j` on; and the first place left
/// of `mine` stands before the first left of `other`. Then the same holds
/// once `out` has taken that place.
proof fn lemma_take(
    rows: Seq<LogRow<'_>>,
    column: Column,
    out: Seq<usize>,
    mine: Seq<usize>,
    i: int,
    other: Seq<usize>,
    j: int,
)
    requires
        spec_in_order(rows, column, out),
        spec_in_order(rows, column, mine),
        spec_in_order(rows, column, other),
        0 <= i < mine.len(),
        0 <= j <= other.len(),
        spec_before_rest(rows, column, out, mine, i),
        spec_before_rest(rows, column, out, other, j),
        j < other.len() ==> spec_stands_before(rows, column, mine[i] as int, other[j] as int),
    ensures
        spec_in_order(rows, column, out.push(mine[i])),
        spec_before_rest(rows, column, out.push(mine[i]), mine, i + 1),
        spec_before_rest(rows, column, out.push(mine[i]), other, j),
        out.push(mine[i]).contains(mine[i]),
        forall|p: usize| #[trigger] out.contains(p) ==> out.push(mine[i]).contains(p),
{
    let next = out.push(mine[i]);
    assert(next[out.len() as int] == mine[i]);
    assert forall|p: usize| #[trigger] out.contains(p) implies next.contains(p) by {
        let k = choose|k: int| 0 <= k < out.len() && out[k] == p;
        assert(next[k] == p);
    }
    assert forall|m: int, k: int|
        0 <= m < next.len() && j <= k < other.len() implies spec_stands_before(
        rows,
        column,
        #[trigger] next[m] as int,
        #[trigger] other[k] as int,
    ) by {
        if m == out.len() && k > j {
            lemma_lo6_every_two_rows_are_ordered(
                rows,
                column,
                mine[i] as int,
                other[j] as int,
                other[k] as int,
            );
        }
    }
}

/// A list where each place stands before every later one holds no place
/// twice.
proof fn lemma_in_order_once(rows: Seq<LogRow<'_>>, column: Column, places: Seq<usize>)
    requires
        spec_in_order(rows, column, places),
    ensures
        places.no_duplicates(),
{
    assert forall|j: int, k: int|
        0 <= j < places.len() && 0 <= k < places.len() && j != k implies places[j] != places[k] by {
        let p = places[j] as int;
        lemma_lo6_every_two_rows_are_ordered(rows, column, p, p, p);
    }
}

/// Two lists that hold the same places, each in the ascending order, are one
/// list.
proof fn lemma_one_list(rows: Seq<LogRow<'_>>, column: Column, one: Seq<usize>, other: Seq<usize>)
    requires
        spec_ascending(rows, column, one),
        spec_ascending(rows, column, other),
    ensures
        one == other,
{
    lemma_in_order_once(rows, column, one);
    lemma_in_order_once(rows, column, other);
    assert forall|p: usize| one.contains(p) <==> #[trigger] other.contains(p) by {}
    lemma_same_places(rows, column, one, other);
}

/// [`lemma_one_list`], over any places: the first of each list is the first
/// of the other, and so on down.
proof fn lemma_same_places(
    rows: Seq<LogRow<'_>>,
    column: Column,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_in_order(rows, column, one),
        spec_in_order(rows, column, other),
        forall|p: usize|
            #![trigger one.contains(p)]
            #![trigger other.contains(p)]
            one.contains(p) <==> other.contains(p),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        lemma_in_order_once(rows, column, one);
        lemma_in_order_once(rows, column, other);
        assert(other.contains(one[0]));
        assert(one.contains(other[0]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[0];
        let n = choose|n: int| 0 <= n < one.len() && one[n] == other[0];
        if n > 0 && m > 0 {
            lemma_lo6_every_two_rows_are_ordered(
                rows,
                column,
                one[0] as int,
                other[0] as int,
                one[0] as int,
            );
        }
        let rest = one.drop_first();
        let others = other.drop_first();
        lemma_rest_holds(one, other);
        lemma_rest_holds(other, one);
        lemma_same_places(rows, column, rest, others);
        assert(other =~= seq![other[0]] + others);
    }
}

/// What `one` holds after its first place, `other` holds after the same first
/// place.
proof fn lemma_rest_holds(one: Seq<usize>, other: Seq<usize>)
    requires
        one.len() > 0,
        other.len() > 0,
        one[0] == other[0],
        one.no_duplicates(),
        forall|p: usize| #[trigger] one.contains(p) ==> other.contains(p),
    ensures
        forall|p: usize| #[trigger] one.drop_first().contains(p) ==> other.drop_first().contains(p),
{
    let rest = one.drop_first();
    let others = other.drop_first();
    assert forall|p: usize| #[trigger] rest.contains(p) implies others.contains(p) by {
        let i = choose|i: int| 0 <= i < rest.len() && rest[i] == p;
        assert(one.contains(p));
        let k = choose|k: int| 0 <= k < other.len() && other[k] == p;
        assert(others[k - 1] == p);
    }
}

/// `p` is one of five places.
spec fn spec_one_of(p: int, a: usize, b: usize, c: usize, d: usize, e: usize) -> bool {
    p == a || p == b || p == c || p == d || p == e
}

/// Five rows stand in the order `a`, `b`, `c`, `d`, `e`, when these are their
/// places and each stands before the next; and descending in the reverse.
proof fn lemma_five_in_order(
    rows: Seq<LogRow<'_>>,
    column: Column,
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    e: usize,
)
    requires
        rows.len() == 5,
        a < 5 && b < 5 && c < 5 && d < 5 && e < 5,
        forall|p: int| 0 <= p < 5 ==> #[trigger] spec_one_of(p, a, b, c, d, e),
        spec_stands_before(rows, column, a as int, b as int),
        spec_stands_before(rows, column, b as int, c as int),
        spec_stands_before(rows, column, c as int, d as int),
        spec_stands_before(rows, column, d as int, e as int),
    ensures
        spec_shown(rows, Sort { column, descending: false }, seq![a, b, c, d, e]),
        spec_shown(rows, Sort { column, descending: true }, seq![e, d, c, b, a]),
{
    let up = seq![a, b, c, d, e];
    lemma_lo6_every_two_rows_are_ordered(rows, column, a as int, b as int, c as int);
    lemma_lo6_every_two_rows_are_ordered(rows, column, a as int, c as int, d as int);
    lemma_lo6_every_two_rows_are_ordered(rows, column, a as int, d as int, e as int);
    lemma_lo6_every_two_rows_are_ordered(rows, column, b as int, c as int, d as int);
    lemma_lo6_every_two_rows_are_ordered(rows, column, b as int, d as int, e as int);
    lemma_lo6_every_two_rows_are_ordered(rows, column, c as int, d as int, e as int);
    assert forall|p: usize| p < rows.len() implies #[trigger] up.contains(p) by {
        assert(spec_one_of(p as int, a, b, c, d, e));
    }
    assert(seq![e, d, c, b, a].reverse() =~= up);
}

} // verus!
