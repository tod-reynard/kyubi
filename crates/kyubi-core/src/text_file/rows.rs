// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows a text is drawn in: TF-13 to TF-16 of component 124 of
//! [verification.md](../../../../docs/verification.md), and TF-18, those of
//! the card in the timeline.
//!
//! The viewer draws a file in a monospace face, in a window so many cells
//! wide, and wraps every line at that width, after a space where there is
//! one. A row is as long as its characters as they are drawn: a tab reaches
//! to the next stop, a character that cannot be seen takes the length of its
//! name ([`super::char_shown`]), one that a face may draw wide takes two cells
//! and any other one. A space or a tab that ends a row may stand past the
//! window's edge, where nothing of it is missed.
//!
//! The specification function builds the rows from the first character on.
//! The lemmas say what the rows are without it: that they tile the text
//! (TF-13), that each fits (TF-14), where one ends within its line (TF-15)
//! and which line it is of (TF-16). Together these leave one answer.
use super::{CharShown, char_shown, joiner, selector};
#[cfg(verus_only)]
use super::{spec_char_shown, spec_joiner, spec_selector};
use vstd::prelude::*;

verus! {

/// One row of a text: the characters from `from` up to and without `to`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TextRow {
    /// The place of the row's first character in the text.
    pub from: usize,
    /// The place after its last one: `from` itself for an empty line.
    pub to: usize,
    /// The number of the line the row is of, from 1.
    pub line: usize,
    /// Whether the row begins its line.
    pub first: bool,
}

/// A row as the specification has it.
pub ghost struct RowModel {
    /// The place of the row's first character.
    pub from: int,
    /// The place after its last one.
    pub to: int,
    /// The number of its line, from 1.
    pub line: int,
    /// Whether it begins its line.
    pub first: bool,
}

impl View for TextRow {
    type V = RowModel;

    open spec fn view(&self) -> RowModel {
        RowModel {
            from: self.from as int,
            to: self.to as int,
            line: self.line as int,
            first: self.first,
        }
    }
}

/// TF-13. Whether a character ends a line, by itself or as a half of a pair.
pub open spec fn spec_ends_line(c: char) -> bool {
    c == '\n' || c == '\r'
}

/// TF-13. How many characters the line end at a place has: two for `\r\n`,
/// one for `\n` and for a `\r` alone, and none where no line ends.
pub closed spec fn spec_line_end(text: Seq<char>, at: int) -> int {
    if at < 0 || at >= text.len() {
        0
    } else if text[at] == '\n' {
        1
    } else if text[at] == '\r' {
        if at + 1 < text.len() && text[at + 1] == '\n' {
            2
        } else {
            1
        }
    } else {
        0
    }
}

/// TF-15. Whether a row may end after a character that is not its line's
/// last: after a space or a tab.
pub open spec fn spec_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// TF-14. Whether a character takes two cells: those that a face, or the one
/// that stands in for it, may draw wide. In this order: the Indic scripts, Thai,
/// Tibetan, Myanmar and Hangul's first letters; angle brackets; the emoji among
/// the signs; Chinese, Japanese, Korean and Yi; an Arabic phrase in one
/// character and the forms of full width; and emoji and the planes of
/// ideographs.
pub closed spec fn spec_wide(c: char) -> bool {
    let code = c as u32;
    ||| 0x0900 <= code <= 0x115F
    ||| 0x2329 <= code <= 0x232A
    ||| 0x231A <= code <= 0x231B
    ||| 0x23E9 <= code <= 0x23EC
    ||| code == 0x23F0
    ||| code == 0x23F3
    ||| 0x25FD <= code <= 0x25FE
    ||| 0x2600 <= code <= 0x27BF
    ||| 0x2B1B <= code <= 0x2B1C
    ||| code == 0x2B50
    ||| code == 0x2B55
    ||| 0x2E80 <= code <= 0x303E
    ||| 0x3041 <= code <= 0xA4CF
    ||| 0xA960 <= code <= 0xA97F
    ||| 0xAC00 <= code <= 0xD7A3
    ||| 0xF900 <= code <= 0xFAFF
    ||| code == 0xFDFD
    ||| 0xFE30 <= code <= 0xFE6F
    ||| 0xFF00 <= code <= 0xFF60
    ||| 0xFFE0 <= code <= 0xFFE6
    ||| 0x1F000 <= code <= 0x1FAFF
    ||| 0x20000 <= code <= 0x3FFFD
}

/// TF-14. The character before a place in its line, which
/// [`super::char_shown`] is asked with: none at the beginning of a line. It may
/// stand in the row before.
pub closed spec fn spec_before(text: Seq<char>, at: int) -> Option<char> {
    if at <= 0 || at > text.len() || spec_ends_line(text[at - 1]) {
        None
    } else {
        Some(text[at - 1])
    }
}

/// TF-14. The column after a character that is drawn at a column of its row,
/// with `before` before it in its line. A tab reaches to the next multiple of
/// four. A character drawn as its name takes the length of that: `[U+`, four
/// hexadecimal digits or five, and `]`. A joiner or a variation selector that
/// is drawn as itself takes no cell, a wide character two, and any other one.
pub closed spec fn spec_next_column(column: int, c: char, before: Option<char>) -> int {
    match spec_char_shown(c, before) {
        CharShown::Tab => (column / 4 + 1) * 4,
        CharShown::Named => column + if c as u32 <= 0xFFFF {
            8int
        } else {
            9int
        },
        CharShown::Itself => column + if spec_joiner(c) || spec_selector(c) {
            0int
        } else if spec_wide(c) {
            2int
        } else {
            1int
        },
    }
}

/// TF-14. The column after the characters from `from` up to `to`, drawn from
/// the beginning of a row: how many cells they take.
pub closed spec fn spec_column(text: Seq<char>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from {
        0
    } else {
        spec_next_column(spec_column(text, from, to - 1), text[to - 1], spec_before(text, to - 1))
    }
}

/// TF-14. The width of the window: `cells`, and one cell where it is none.
pub open spec fn spec_window(cells: int) -> int {
    if cells < 1 {
        1
    } else {
        cells
    }
}

/// TF-15. How far a row that began at `from` reaches, from `at` on, where its
/// characters up to `at` take `column` cells: to the end of the line or of the
/// text, or to the first character that does not fit, but never less far than
/// one character.
pub closed spec fn spec_reach(text: Seq<char>, from: int, at: int, column: int, window: int) -> int
    decreases text.len() - at,
{
    if at >= text.len() || spec_ends_line(text[at]) {
        at
    } else {
        let next = spec_next_column(column, text[at], spec_before(text, at));
        if at > from && next > window {
            at
        } else {
            spec_reach(text, from, at + 1, next, window)
        }
    }
}

/// TF-15. The place after the last space or tab from `from` up to `to`, and
/// `from` where there is none.
pub closed spec fn spec_after_blank(text: Seq<char>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from {
        from
    } else if spec_blank(text[to - 1]) {
        to
    } else {
        spec_after_blank(text, from, to - 1)
    }
}

/// TF-15. Where a row that begins at `from` ends. It is as far as it reaches,
/// where the line ends there. Where the line goes on with a space or a tab, the
/// row takes that one too. Else it is after the last space or tab the row
/// holds, and as far as it reaches where it holds none.
pub closed spec fn spec_row_end(text: Seq<char>, from: int, window: int) -> int {
    let reach = spec_reach(text, from, from, 0, window);
    let after = spec_after_blank(text, from, reach);
    if reach >= text.len() || spec_ends_line(text[reach]) {
        reach
    } else if spec_blank(text[reach]) {
        reach + 1
    } else if after == from {
        reach
    } else {
        after
    }
}

/// TF-13 to TF-16. The rows from a place on, where a row of line `line`
/// begins. A row that ends at a line end is followed by the next line, and any
/// other by the next row of its own; the end of the text begins none.
pub closed spec fn spec_rows_from(
    text: Seq<char>,
    at: int,
    line: int,
    first: bool,
    window: int,
) -> Seq<RowModel>
    decreases text.len() - at,
    via lemma_tf17_each_row_goes_on
{
    if at < 0 || at >= text.len() {
        Seq::empty()
    } else {
        let to = spec_row_end(text, at, window);
        let end = spec_line_end(text, to);
        seq![RowModel { from: at, to, line, first }] + if end > 0 {
            spec_rows_from(text, to + end, line + 1, true, window)
        } else {
            spec_rows_from(text, to, line, false, window)
        }
    }
}

/// TF-13 to TF-16. The rows of a text in a window `cells` wide.
pub closed spec fn spec_text_rows(text: Seq<char>, cells: int) -> Seq<RowModel> {
    spec_rows_from(text, 0, 1, true, spec_window(cells))
}

/// TF-16. How many line ends stand before a place that is not inside one: a
/// `\r` with a `\n` after it is counted with that.
pub closed spec fn spec_lines_before(text: Seq<char>, at: int) -> int
    decreases at,
{
    if at <= 0 {
        0
    } else {
        spec_lines_before(text, at - 1) + if text[at - 1] == '\n' || (text[at - 1] == '\r' && !(at
            < text.len() && text[at] == '\n')) {
            1int
        } else {
            0int
        }
    }
}

/// A row's reach is within the text and not before the place it is asked
/// from, and past the row's beginning where a character stands there.
proof fn lemma_reach_goes_on(text: Seq<char>, from: int, at: int, column: int, window: int)
    requires
        0 <= from <= at <= text.len(),
    ensures
        at <= spec_reach(text, from, at, column, window) <= text.len(),
        at == from && at < text.len() && !spec_ends_line(text[at]) ==> spec_reach(
            text,
            from,
            at,
            column,
            window,
        ) > from,
    decreases text.len() - at,
{
    if at < text.len() && !spec_ends_line(text[at]) {
        let next = spec_next_column(column, text[at], spec_before(text, at));
        if !(at > from && next > window) {
            lemma_reach_goes_on(text, from, at + 1, next, window);
        }
    }
}

/// The place after the last space or tab is within what was looked at.
proof fn lemma_after_blank_is_within(text: Seq<char>, from: int, to: int)
    requires
        from <= to,
    ensures
        from <= spec_after_blank(text, from, to) <= to,
    decreases to - from,
{
    if to > from && !spec_blank(text[to - 1]) {
        lemma_after_blank_is_within(text, from, to - 1);
    }
}

/// TF-17. The rows end: each takes a character, or the line end it stops at
/// does.
#[via_fn]
proof fn lemma_tf17_each_row_goes_on(
    text: Seq<char>,
    at: int,
    line: int,
    first: bool,
    window: int,
) {
    if 0 <= at < text.len() {
        lemma_reach_goes_on(text, at, at, 0, window);
        lemma_after_blank_is_within(text, at, spec_reach(text, at, at, 0, window));
    }
}

/// What a row takes only grows with its characters.
proof fn lemma_column_grows(text: Seq<char>, from: int, to: int, further: int)
    requires
        to <= further,
    ensures
        0 <= spec_column(text, from, to) <= spec_column(text, from, further),
    decreases further - from,
{
    if further > from {
        let column = spec_column(text, from, further - 1);
        lemma_column_grows(
            text,
            from,
            if to < further {
                to
            } else {
                to - 1
            },
            further - 1,
        );
        lemma_tf14_a_character_takes_cells(
            column,
            column,
            text[further - 1],
            spec_before(text, further - 1),
        );
    }
}

/// TF-15. What a row reaches, from any place on up to which its characters are
/// known to fit: no line end, no more than the window but for one character, and
/// as far as that lets it.
proof fn lemma_reach(text: Seq<char>, from: int, at: int, window: int)
    requires
        0 <= from <= at <= text.len(),
        forall|i: int| from <= i < at ==> !spec_ends_line(#[trigger] text[i]),
        spec_column(text, from, at) <= window || at <= from + 1,
    ensures
        ({
            let reach = spec_reach(text, from, at, spec_column(text, from, at), window);
            &&& at <= reach <= text.len()
            &&& forall|i: int| from <= i < reach ==> !spec_ends_line(#[trigger] text[i])
            &&& spec_column(text, from, reach) <= window || reach <= from + 1
            &&& reach < text.len() && !spec_ends_line(text[reach]) ==> {
                &&& from < reach
                &&& spec_column(text, from, reach + 1) > window
            }
        }),
    decreases text.len() - at,
{
    if at < text.len() && !spec_ends_line(text[at]) {
        if !(at > from && spec_column(text, from, at + 1) > window) {
            lemma_reach(text, from, at + 1, window);
        }
    }
}

/// TF-15. The place after the last space or tab: one stands before it, or it is
/// the beginning, and none stands behind it.
proof fn lemma_after_blank(text: Seq<char>, from: int, to: int)
    requires
        from <= to,
    ensures
        ({
            let after = spec_after_blank(text, from, to);
            &&& from <= after <= to
            &&& after == from || spec_blank(text[after - 1])
            &&& forall|i: int| after <= i < to ==> !spec_blank(#[trigger] text[i])
        }),
    decreases to - from,
{
    if to > from && !spec_blank(text[to - 1]) {
        lemma_after_blank(text, from, to - 1);
    }
}

/// How far the row reaches that begins at a place.
spec fn spec_reached(text: Seq<char>, from: int, window: int) -> int {
    spec_reach(text, from, from, 0, window)
}

/// Whether the characters from `from` up to `to` fit in a row.
spec fn spec_fits(text: Seq<char>, from: int, to: int, window: int) -> bool {
    spec_column(text, from, to) <= window || to <= from + 1
}

/// TF-13 to TF-15. What one row is, by the place it begins at.
proof fn lemma_row(text: Seq<char>, from: int, window: int)
    requires
        0 <= from < text.len(),
        1 <= window,
    ensures
        ({
            let to = spec_row_end(text, from, window);
            let reach = spec_reached(text, from, window);
            &&& from <= to <= text.len()
            &&& to == from ==> spec_ends_line(text[from])
            &&& forall|i: int| from <= i < to ==> !spec_ends_line(#[trigger] text[i])
            &&& spec_fits(text, from, to, window) || spec_blank(text[to - 1]) && spec_fits(
                text,
                from,
                to - 1,
                window,
            )
            &&& from <= reach <= text.len()
            &&& forall|i: int| from <= i < reach ==> !spec_ends_line(#[trigger] text[i])
            &&& spec_fits(text, from, reach, window)
            &&& if reach == text.len() || spec_ends_line(text[reach]) {
                to == reach
            } else {
                &&& from < reach
                &&& spec_column(text, from, reach + 1) > window
                &&& if spec_blank(text[reach]) {
                    to == reach + 1
                } else {
                    &&& from < to <= reach
                    &&& forall|i: int| to <= i < reach ==> !spec_blank(#[trigger] text[i])
                    &&& spec_blank(text[to - 1]) || to == reach && forall|i: int|
                        from <= i < reach ==> !spec_blank(#[trigger] text[i])
                }
            }
        }),
{
    let reach = spec_reached(text, from, window);
    lemma_reach(text, from, from, window);
    lemma_after_blank(text, from, reach);
    lemma_column_grows(text, from, spec_after_blank(text, from, reach), reach);
}

/// TF-16. Between line ends none is counted.
proof fn lemma_lines_over_a_row(text: Seq<char>, from: int, to: int)
    requires
        0 <= from <= to <= text.len(),
        forall|i: int| from <= i < to ==> !spec_ends_line(#[trigger] text[i]),
    ensures
        spec_lines_before(text, to) == spec_lines_before(text, from),
    decreases to - from,
{
    if from < to {
        lemma_lines_over_a_row(text, from, to - 1);
    }
}

/// TF-16. No more line ends than characters.
proof fn lemma_lines_before_is_bounded(text: Seq<char>, at: int)
    requires
        0 <= at,
    ensures
        0 <= spec_lines_before(text, at) <= at,
    decreases at,
{
    if at > 0 {
        lemma_lines_before_is_bounded(text, at - 1);
    }
}

/// TF-16. Whether a row may begin at a place with that number and that mark: the
/// line ends before it are counted, and it is not inside of one.
spec fn spec_begins(text: Seq<char>, at: int, line: int, first: bool) -> bool {
    &&& line == 1 + spec_lines_before(text, at)
    &&& first <==> at == 0 || spec_ends_line(text[at - 1])
    &&& !(at > 0 && at < text.len() && text[at - 1] == '\r' && text[at] == '\n')
}

/// TF-16. Where a row or a line end stops, the next row may begin.
proof fn lemma_the_next_begins(text: Seq<char>, from: int, line: int, first: bool, window: int)
    requires
        0 <= from < text.len(),
        1 <= window,
        spec_begins(text, from, line, first),
    ensures
        ({
            let to = spec_row_end(text, from, window);
            let end = spec_line_end(text, to);
            &&& from < to + end <= text.len()
            &&& 0 <= end
            &&& spec_begins(
                text,
                to + end,
                if end > 0 {
                    line + 1
                } else {
                    line
                },
                end > 0,
            )
        }),
{
    let to = spec_row_end(text, from, window);
    lemma_row(text, from, window);
    lemma_lines_over_a_row(text, from, to);
    if spec_line_end(text, to) == 2 {
        assert(spec_lines_before(text, to + 2) == spec_lines_before(text, to + 1) + 1);
    }
}

/// TF-13, TF-16. What the rows from a place on are: each is the row of where it
/// begins, each begins where the one before it stops, and the last stops at the
/// end.
proof fn lemma_rows(text: Seq<char>, at: int, line: int, first: bool, window: int)
    requires
        0 <= at <= text.len(),
        1 <= window,
        spec_begins(text, at, line, first),
    ensures
        ({
            let rows = spec_rows_from(text, at, line, first, window);
            &&& rows.len() == 0 <==> at == text.len()
            &&& rows.len() <= text.len() - at
            &&& rows.len() > 0 ==> {
                let to = rows.last().to;
                &&& rows[0] == RowModel { from: at, to: rows[0].to, line, first }
                &&& to + spec_line_end(text, to) == text.len()
            }
            &&& forall|k: int|
                0 <= k < rows.len() ==> {
                    let row = #[trigger] rows[k];
                    &&& at <= row.from < text.len()
                    &&& row.to == spec_row_end(text, row.from, window)
                    &&& spec_begins(text, row.from, row.line, row.first)
                }
            &&& forall|j: int, k: int|
                #![trigger rows[j], rows[k]]
                0 <= j < rows.len() && k == j + 1 && k < rows.len() ==> {
                    let to = rows[j].to;
                    &&& rows[k].from == to + spec_line_end(text, to)
                    &&& rows[k].first <==> spec_line_end(text, to) > 0
                }
        }),
    decreases text.len() - at,
{
    if at < text.len() {
        let to = spec_row_end(text, at, window);
        let end = spec_line_end(text, to);
        let next = if end > 0 {
            line + 1
        } else {
            line
        };
        lemma_the_next_begins(text, at, line, first, window);
        lemma_rows(text, to + end, next, end > 0, window);
        let rows = spec_rows_from(text, at, line, first, window);
        let rest = spec_rows_from(text, to + end, next, end > 0, window);
        assert(rows == seq![RowModel { from: at, to, line, first }] + rest);
        assert forall|j: int, k: int|
            #![trigger rows[j], rows[k]]
            0 <= j < rows.len() && k == j + 1 && k < rows.len() implies {
            let to = rows[j].to;
            &&& rows[k].from == to + spec_line_end(text, to)
            &&& rows[k].first <==> spec_line_end(text, to) > 0
        } by {
            assert(rows[k] == rest[k - 1]);
            if j > 0 {
                assert(rows[j] == rest[j - 1]);
            }
        }
    }
}

/// TF-13. The place among the rows of the row that a character is in.
proof fn lemma_the_row_of(
    text: Seq<char>,
    at: int,
    line: int,
    first: bool,
    window: int,
    i: int,
) -> (k: int)
    requires
        0 <= at <= i < text.len(),
        1 <= window,
        !spec_ends_line(text[i]),
    ensures
        ({
            let rows = spec_rows_from(text, at, line, first, window);
            0 <= k < rows.len() && rows[k].from <= i < rows[k].to
        }),
    decreases text.len() - at,
{
    let to = spec_row_end(text, at, window);
    let end = spec_line_end(text, to);
    lemma_row(text, at, window);
    if i < to {
        0
    } else {
        let next = if end > 0 {
            line + 1
        } else {
            line
        };
        let k = lemma_the_row_of(text, to + end, next, end > 0, window, i);
        k + 1
    }
}

/// TF-13. Rows that follow each other stand in order.
proof fn lemma_rows_in_order(rows: Seq<RowModel>, j: int, k: int)
    requires
        0 <= j < k < rows.len(),
        forall|k: int| 0 <= k < rows.len() ==> (#[trigger] rows[k]).from <= rows[k].to,
        forall|j: int, k: int|
            #![trigger rows[j], rows[k]]
            0 <= j < rows.len() && k == j + 1 && k < rows.len() ==> rows[j].to <= rows[k].from,
    ensures
        rows[j].to <= rows[k].from,
    decreases k - j,
{
    if j < k - 1 {
        lemma_rows_in_order(rows, j, k - 1);
    }
}

/// Whether a character ends a line (TF-13).
fn ends_line(c: char) -> (r: bool)
    ensures
        r == spec_ends_line(c),
{
    c == '\n' || c == '\r'
}

/// Whether a row may end after a character (TF-15).
fn blank(c: char) -> (r: bool)
    ensures
        r == spec_blank(c),
{
    c == ' ' || c == '\t'
}

/// How many characters the line end at a place has (TF-13).
fn line_end(text: &[char], at: usize) -> (end: usize)
    requires
        at <= text@.len(),
    ensures
        end == spec_line_end(text@, at as int),
        at + end <= text@.len(),
{
    let rest = text.len() - at;
    if rest == 0 {
        0
    } else if text[at] == '\n' {
        1
    } else if text[at] == '\r' {
        if rest > 1 && text[at + 1] == '\n' {
            2
        } else {
            1
        }
    } else {
        0
    }
}

/// Whether a character takes two cells (TF-14).
fn wide(c: char) -> (r: bool)
    ensures
        r == spec_wide(c),
{
    matches!(
        c as u32,
        0x0900..=0x115F | 0x231A..=0x231B | 0x2329..=0x232A | 0x23E9..=0x23EC | 0x23F0 | 0x23F3
            | 0x25FD..=0x25FE | 0x2600..=0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55
            | 0x2E80..=0x303E | 0x3041..=0xA4CF | 0xA960..=0xA97F | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF | 0xFDFD | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
            | 0x1F000..=0x1FAFF | 0x20000..=0x3FFFD
    )
}

/// How many cells a character takes at a column of its row (TF-14).
fn cells_of(column: usize, c: char, before: Option<char>) -> (cells: usize)
    ensures
        column + cells == spec_next_column(column as int, c, before),
        cells <= 9,
{
    match char_shown(c, before) {
        CharShown::Tab => 4 - column % 4,
        CharShown::Named => if c as u32 <= 0xFFFF {
            8
        } else {
            9
        },
        CharShown::Itself => if joiner(c) || selector(c) {
            0
        } else if wide(c) {
            2
        } else {
            1
        },
    }
}

/// Where a row that begins at `from` ends (TF-15). It reads the row, and what
/// it reaches past the last space or tab in it, once.
fn row_end(text: &[char], from: usize, window: usize) -> (to: usize)
    requires
        from <= text@.len(),
    ensures
        to == spec_row_end(text@, from as int, window as int),
        from <= to <= text@.len(),
{
    let mut at = from;
    let mut column: usize = 0;
    // The place after the last space or tab, and `from` before there is one.
    let mut after = from;
    let mut before = if from > 0 && !ends_line(text[from - 1]) {
        Some(text[from - 1])
    } else {
        None
    };
    while at < text.len() && !ends_line(text[at])
        invariant
            from <= at <= text@.len(),
            at == from ==> column == 0,
            at > from + 1 ==> column <= window,
            column <= 9 || column <= window,
            before == spec_before(text@, at as int),
            after == spec_after_blank(text@, from as int, at as int),
            from <= after <= at,
            spec_reach(text@, from as int, at as int, column as int, window as int) == spec_reach(
                text@,
                from as int,
                from as int,
                0,
                window as int,
            ),
        decreases text@.len() - at,
    {
        let c = text[at];
        let cells = cells_of(column, c, before);
        if at > from && (column > window || cells > window - column) {
            return if blank(c) {
                at + 1
            } else if after == from {
                at
            } else {
                after
            };
        }
        column += cells;
        at += 1;
        if blank(c) {
            after = at;
        }
        before = Some(c);
    }
    at
}

/// Gives the rows a text is drawn in, in a window `cells` cells wide; none
/// counts as one.
///
/// - TF-13: a line ends at `\n`, at `\r\n` and at a `\r` alone, which are in
///   no row, and every other character is in exactly one row, in the text's
///   order. An empty line is one empty row. A line end that ends the text
///   opens no further line, and the empty text has no rows.
/// - TF-14: a row fits in the window or holds a single character, not counting
///   a space or a tab that is its last. A tab reaches to the next multiple of
///   four cells from the row's beginning; a character [`super::char_shown`]
///   says is named takes the length of its name; a joiner or a variation
///   selector that is drawn takes none; a character of the scripts and the
///   emoji that a face may draw wide takes two, and any other one.
/// - TF-15: a row takes as many characters of its line as fit, and at least
///   one. Where the line goes on with a space or a tab, the row takes that one
///   too and ends. Where it goes on with another character and the row holds a
///   space or a tab, it ends after the last of those.
/// - TF-16: `line` is the number of the row's line, from 1, and `first` says
///   whether the row begins it.
/// - TF-17: the function has no precondition and never panics, whatever the
///   width.
///
/// The answer has at most one row for each character. The time is linear in
/// the text: after a break at a space, only the part of that row which stands
/// after the space is looked at again.
pub fn text_rows(text: &[char], cells: usize) -> (rows: Vec<TextRow>)
    ensures
        rows@.map_values(|row: TextRow| row@) == spec_text_rows(text@, cells as int),
        // What a caller cuts the text by.
        forall|k: int|
            0 <= k < rows@.len() ==> (#[trigger] rows@[k]).from <= rows@[k].to <= text@.len(),
        rows@.len() <= text@.len(),
        rows@.len() == 0 <==> text@.len() == 0,
{
    let window = if cells == 0 {
        1
    } else {
        cells
    };
    let mut rows: Vec<TextRow> = Vec::new();
    let mut at: usize = 0;
    let mut line: usize = 1;
    let mut first = true;
    proof {
        assert(rows@.map_values(|row: TextRow| row@) + spec_text_rows(text@, cells as int)
            =~= spec_text_rows(text@, cells as int));
    }
    while at < text.len()
        invariant
            at <= text@.len(),
            window == spec_window(cells as int),
            at < text.len() ==> 1 <= line <= at + 1,
            rows@.len() <= at,
            rows@.len() == 0 <==> at == 0,
            forall|k: int|
                0 <= k < rows@.len() ==> (#[trigger] rows@[k]).from <= rows@[k].to <= text@.len(),
            rows@.map_values(|row: TextRow| row@) + spec_rows_from(
                text@,
                at as int,
                line as int,
                first,
                window as int,
            ) == spec_text_rows(text@, cells as int),
        decreases text@.len() - at,
    {
        let to = row_end(text, at, window);
        let row = TextRow { from: at, to, line, first };
        let end = line_end(text, to);
        proof {
            lemma_row(text@, at as int, window as int);
            let rest = if end > 0 {
                spec_rows_from(text@, to + end, line + 1, true, window as int)
            } else {
                spec_rows_from(text@, to as int, line as int, false, window as int)
            };
            assert(rows@.push(row).map_values(|row: TextRow| row@) + rest =~= rows@.map_values(
                |row: TextRow| row@,
            ) + (seq![row@] + rest));
        }
        rows.push(row);
        at = to + end;
        first = end > 0;
        if first && at < text.len() {
            line += 1;
        }
    }
    proof {
        assert(rows@.map_values(|row: TextRow| row@) =~= spec_text_rows(text@, cells as int));
    }
    rows
}

/// TF-13. The rows tile the text. The first begins at its beginning; each
/// begins where the one before it ends, or, as the first of the next line,
/// after exactly one line end; and the last ends at the text's end, or at one
/// line end that is the end. No row holds a character that ends a line, and
/// only an empty line's row is empty.
pub proof fn lemma_tf13_the_rows_tile_the_text(text: Seq<char>, cells: int)
    ensures
        ({
            let rows = spec_text_rows(text, cells);
            let size = text.len();
            &&& rows.len() == 0 <==> size == 0
            &&& rows.len() <= size
            &&& size > 0 ==> rows[0].from == 0 && rows[0].first
            &&& size > 0 ==> {
                let to = rows.last().to;
                ||| to == size
                ||| to == size - 1 && (text[to] == '\n' || text[to] == '\r')
                ||| to == size - 2 && text[to] == '\r' && text[to + 1] == '\n'
            }
            &&& forall|k: int|
                0 <= k < rows.len() ==> {
                    let row = #[trigger] rows[k];
                    &&& 0 <= row.from <= row.to <= size
                    &&& row.from == row.to ==> {
                        &&& row.first
                        &&& row.from < size
                        &&& text[row.from] == '\n' || text[row.from] == '\r'
                    }
                    &&& forall|i: int|
                        row.from <= i < row.to ==> #[trigger] text[i] != '\n' && text[i] != '\r'
                }
            &&& forall|k: int|
                0 < k < rows.len() ==> {
                    let row = #[trigger] rows[k];
                    let to = rows[k - 1].to;
                    if row.first {
                        ||| {
                            &&& row.from == to + 1
                            &&& text[to] == '\n' || (text[to] == '\r' && text[to + 1] != '\n')
                        }
                        ||| row.from == to + 2 && text[to] == '\r' && text[to + 1] == '\n'
                    } else {
                        row.from == to
                    }
                }
        }),
{
    let window = spec_window(cells);
    let rows = spec_text_rows(text, cells);
    lemma_rows(text, 0, 1, true, window);
    assert forall|k: int| 0 <= k < rows.len() implies {
        let row = #[trigger] rows[k];
        &&& 0 <= row.from <= row.to <= text.len()
        &&& row.from == row.to ==> {
            &&& row.first
            &&& row.from < text.len()
            &&& text[row.from] == '\n' || text[row.from] == '\r'
        }
        &&& forall|i: int| row.from <= i < row.to ==> #[trigger] text[i] != '\n' && text[i] != '\r'
    } by {
        lemma_row(text, rows[k].from, window);
        if k > 0 {
            // The line end at which an empty row begins would follow this one.
            assert(rows[k - 1].from < text.len());
        }
    }
}

/// TF-13. Every character is in one row, but those that end a line, which are
/// in none; and of two rows the later one stands after the other.
pub proof fn lemma_tf13_every_character_is_in_one_row(text: Seq<char>, cells: int, i: int)
    requires
        0 <= i < text.len(),
    ensures
        ({
            let rows = spec_text_rows(text, cells);
            &&& (exists|k: int| 0 <= k < rows.len() && (#[trigger] rows[k]).from <= i < rows[k].to)
                <==> text[i] != '\n' && text[i] != '\r'
            &&& forall|j: int, k: int|
                0 <= j < k < rows.len() ==> (#[trigger] rows[j]).to <= (#[trigger] rows[k]).from
        }),
{
    let window = spec_window(cells);
    let rows = spec_text_rows(text, cells);
    lemma_rows(text, 0, 1, true, window);
    if spec_ends_line(text[i]) {
        assert forall|k: int| 0 <= k < rows.len() implies !((#[trigger] rows[k]).from <= i
            < rows[k].to) by {
            lemma_row(text, rows[k].from, window);
        }
    } else {
        let k = lemma_the_row_of(text, 0, 1, true, window, i);
    }
    assert forall|k: int| 0 <= k < rows.len() implies (#[trigger] rows[k]).from <= rows[k].to by {
        lemma_row(text, rows[k].from, window);
    }
    assert forall|j: int, k: int| 0 <= j < k < rows.len() implies (#[trigger] rows[j]).to <= (
    #[trigger] rows[k]).from by {
        lemma_rows_in_order(rows, j, k);
    }
}

/// TF-14. A row fits in the window or holds one character, or does so without
/// its last character, a space or a tab.
pub proof fn lemma_tf14_a_row_fits(text: Seq<char>, cells: int, k: int)
    requires
        0 <= k < spec_text_rows(text, cells).len(),
    ensures
        ({
            let row = spec_text_rows(text, cells)[k];
            let fits = |to: int|
                spec_column(text, row.from, to) <= spec_window(cells) || to <= row.from + 1;
            ||| fits(row.to)
            ||| (text[row.to - 1] == ' ' || text[row.to - 1] == '\t') && fits(row.to - 1)
        }),
{
    lemma_rows(text, 0, 1, true, spec_window(cells));
    lemma_row(text, spec_text_rows(text, cells)[k].from, spec_window(cells));
}

/// TF-14. What a character takes: at most nine cells, a tab at most four, and
/// none exactly for a joiner or a variation selector that is not named. A
/// character further on in the row never makes the row shorter.
pub proof fn lemma_tf14_a_character_takes_cells(
    column: int,
    wider: int,
    c: char,
    before: Option<char>,
)
    ensures
        0 <= column ==> column <= spec_next_column(column, c, before) <= column + 9,
        0 <= column ==> (spec_next_column(column, c, before) == column <==> {
            &&& spec_char_shown(c, before) is Itself
            &&& {
                ||| '\u{200c}' <= c <= '\u{200d}'
                ||| '\u{180b}' <= c <= '\u{180d}'
                ||| c == '\u{180f}'
                ||| '\u{fe00}' <= c <= '\u{fe0f}'
                ||| '\u{e0100}' <= c <= '\u{e01ef}'
            }
        }),
        0 <= column && c == '\t' ==> {
            &&& column < spec_next_column(column, c, before) <= column + 4
            &&& spec_next_column(column, c, before) % 4 == 0
        },
        0 <= column <= wider ==> spec_next_column(column, c, before) <= spec_next_column(
            wider,
            c,
            before,
        ),
{
}

/// TF-14. One cell for what stands in tables and prose: printable ASCII, the
/// letters of Vietnamese and other Latin writing, Greek, Cyrillic, dashes and
/// curly quotes, arrows, and the lines and blocks that `tree` and tables are
/// drawn with.
pub proof fn lemma_tf14_letters_and_lines_take_one_cell(column: int, c: char, before: Option<char>)
    requires
        ({
            ||| ' ' <= c <= '~'
            ||| '\u{c0}' <= c <= '\u{17f}'
            ||| '\u{391}' <= c <= '\u{44f}'
            ||| '\u{1e00}' <= c <= '\u{1eff}'
            ||| '\u{2010}' <= c <= '\u{2027}'
            ||| '\u{2190}' <= c <= '\u{21ff}'
            ||| '\u{2500}' <= c <= '\u{259f}'
        }),
    ensures
        spec_next_column(column, c, before) == column + 1,
{
}

/// TF-14. A named character takes as many cells as its name has characters.
pub proof fn lemma_tf14_a_name_takes_its_length(column: int, c: char, before: Option<char>)
    ensures
        spec_char_shown(c, before) is Named ==> spec_next_column(column, c, before) == column
            + super::spec_char_name(c).len(),
{
    crate::id_escape::lemma_escape_length(c);
}

/// TF-14 in values: letters, tabs at each column up to a stop, names of four
/// digits and five, and the joiners and selectors in both places.
pub proof fn lemma_tf14_cells_in_values()
    ensures
        ({
            let next = |column: int, c: char| spec_next_column(column, c, None);
            let after = |before: char, c: char| spec_next_column(0, c, Some(before));
            &&& next(0, 'a') == 1 && next(7, ' ') == 8 && next(0, '\u{e9}') == 1
            &&& next(3, '\u{6f22}') == 5 && next(0, '\u{1f98a}') == 2
            &&& next(0, '\t') == 4 && next(1, '\t') == 4 && next(3, '\t') == 4
            &&& next(4, '\t') == 8 && next(5, '\t') == 8
            &&& next(0, '\u{7}') == 8 && next(1, '\u{ad}') == 9 && next(10, '\u{202e}') == 18
            &&& next(0, '\u{feff}') == 8 && next(0, '\u{e0041}') == 9
            &&& next(0, '\u{200d}') == 8 && next(0, '\u{fe0f}') == 8 && next(0, '\u{e0100}') == 9
            &&& after('\u{6cc}', '\u{200c}') == 0 && after('\u{2764}', '\u{fe0f}') == 0
            &&& after('\u{845b}', '\u{e0100}') == 0 && after('\u{e0100}', '\u{e0101}') == 9
            &&& after('a', '\u{200c}') == 8
        }),
{
}

/// TF-14 in values, the characters of two cells: both ends of each stretch and
/// the neighbours outside it.
pub proof fn lemma_tf14_wide_characters_in_values(before: Option<char>)
    ensures
        ({
            let two = |c: char| spec_next_column(0, c, before) == 2;
            let one = |c: char| spec_next_column(0, c, before) == 1;
            &&& one('\u{8ff}') && two('\u{900}') && two('\u{e01}') && two('\u{1100}')
            &&& two('\u{115e}') && one('\u{1161}')
            &&& one('\u{2319}') && two('\u{231a}') && two('\u{231b}') && one('\u{231c}')
            &&& one('\u{2328}') && two('\u{2329}') && two('\u{232a}') && one('\u{232b}')
            &&& one('\u{23e8}') && two('\u{23e9}') && two('\u{23ec}') && one('\u{23ed}')
            &&& one('\u{23ef}') && two('\u{23f0}') && one('\u{23f1}')
            &&& one('\u{23f2}') && two('\u{23f3}') && one('\u{23f4}')
            &&& one('\u{25fc}') && two('\u{25fd}') && two('\u{25fe}') && one('\u{25ff}')
            &&& two('\u{2600}') && two('\u{27bf}') && one('\u{27c0}')
            &&& one('\u{2b1a}') && two('\u{2b1b}') && two('\u{2b1c}') && one('\u{2b1d}')
            &&& one('\u{2b4f}') && two('\u{2b50}') && one('\u{2b51}')
            &&& one('\u{2b54}') && two('\u{2b55}') && one('\u{2b56}')
            &&& one('\u{2e7f}') && two('\u{2e80}') && two('\u{303e}') && one('\u{303f}')
            &&& one('\u{3040}') && two('\u{3041}') && two('\u{a4cf}') && one('\u{a4d0}')
            &&& one('\u{a95f}') && two('\u{a960}') && two('\u{a97f}') && one('\u{a980}')
            &&& one('\u{abff}') && two('\u{ac00}') && two('\u{d7a3}') && one('\u{d7a4}')
            &&& one('\u{f8ff}') && two('\u{f900}') && two('\u{faff}') && one('\u{fb00}')
            &&& one('\u{fdfc}') && two('\u{fdfd}') && one('\u{fdfe}')
            &&& one('\u{fe2f}') && two('\u{fe30}') && two('\u{fe6f}') && one('\u{fe70}')
            &&& one('\u{fefe}') && two('\u{ff00}') && two('\u{ff60}') && one('\u{ff61}')
            &&& one('\u{ffdf}') && two('\u{ffe0}') && two('\u{ffe6}') && one('\u{ffe7}')
            &&& one('\u{1efff}') && two('\u{1f000}') && two('\u{1faff}') && one('\u{1fb00}')
            &&& one('\u{1ffff}') && two('\u{20000}') && two('\u{3fffd}') && one('\u{3fffe}')
        }),
{
}

/// TF-15. Where a row ends that its line goes on after. There is a place up to
/// which the row reaches: what stands there does not fit any more, what stands
/// before it does (or is one character), and no line ends up to there. If a
/// space or a tab stands there, the row holds that one more and ends. If not,
/// the row ends after the last space or tab before that place, and at that
/// place where there is none.
pub proof fn lemma_tf15_a_row_ends_where_it_must(text: Seq<char>, cells: int, k: int)
    requires
        0 <= k < spec_text_rows(text, cells).len(),
    ensures
        ({
            let row = spec_text_rows(text, cells)[k];
            row.to < text.len() && text[row.to] != '\n' && text[row.to] != '\r' ==> exists|
                reach: int,
            |
                {
                    &&& row.from < reach < text.len()
                    &&& #[trigger] spec_column(text, row.from, reach) <= spec_window(cells) || reach
                        == row.from + 1
                    &&& spec_column(text, row.from, reach + 1) > spec_window(cells)
                    &&& forall|i: int|
                        row.from <= i <= reach ==> #[trigger] text[i] != '\n' && text[i] != '\r'
                    &&& if text[reach] == ' ' || text[reach] == '\t' {
                        row.to == reach + 1
                    } else {
                        &&& row.to <= reach
                        &&& forall|i: int|
                            row.to <= i < reach ==> #[trigger] text[i] != ' ' && text[i] != '\t'
                        &&& {
                            ||| text[row.to - 1] == ' '
                            ||| text[row.to - 1] == '\t'
                            ||| row.to == reach && forall|i: int|
                                row.from <= i < reach ==> #[trigger] text[i] != ' ' && text[i]
                                    != '\t'
                        }
                    }
                }
        }),
{
    let window = spec_window(cells);
    let row = spec_text_rows(text, cells)[k];
    lemma_rows(text, 0, 1, true, window);
    lemma_row(text, row.from, window);
    if row.to < text.len() && !spec_ends_line(text[row.to]) {
        let reach = spec_reached(text, row.from, window);
        assert(row.from < reach < text.len());
        assert(spec_fits(text, row.from, reach, window));
    }
}

/// TF-15. A line that fits is one row: a row reaches the end of its line
/// exactly when what is left of the line at the row's beginning fits, or is one
/// character, or does so without its last character, a space or a tab.
pub proof fn lemma_tf15_a_line_that_fits_is_one_row(text: Seq<char>, cells: int, k: int, end: int)
    requires
        0 <= k < spec_text_rows(text, cells).len(),
        spec_text_rows(text, cells)[k].from <= end <= text.len(),
        end == text.len() || text[end] == '\n' || text[end] == '\r',
        forall|i: int|
            spec_text_rows(text, cells)[k].from <= i < end ==> #[trigger] text[i] != '\n' && text[i]
                != '\r',
    ensures
        ({
            let row = spec_text_rows(text, cells)[k];
            let fits = |to: int|
                spec_column(text, row.from, to) <= spec_window(cells) || to <= row.from + 1;
            row.to == end <==> {
                ||| fits(end)
                ||| (text[end - 1] == ' ' || text[end - 1] == '\t') && fits(end - 1)
            }
        }),
{
    let window = spec_window(cells);
    let from = spec_text_rows(text, cells)[k].from;
    lemma_rows(text, 0, 1, true, window);
    lemma_row(text, from, window);
    let reach = spec_reached(text, from, window);
    if reach < end {
        // What does not fit stays too long, however much more is taken.
        if reach + 1 < end {
            lemma_column_grows(text, from, reach + 1, end - 1);
        }
    }
}

/// TF-16. A row's line is one more than the line ends before the row, and the
/// row begins it exactly when it begins the text or a line end stands just
/// before it.
pub proof fn lemma_tf16_the_lines_are_counted(text: Seq<char>, cells: int, k: int)
    requires
        0 <= k < spec_text_rows(text, cells).len(),
    ensures
        ({
            let row = spec_text_rows(text, cells)[k];
            &&& row.line == 1 + spec_lines_before(text, row.from)
            &&& row.first <==> row.from == 0 || text[row.from - 1] == '\n' || text[row.from - 1]
                == '\r'
            &&& 1 <= row.line <= text.len()
        }),
{
    lemma_rows(text, 0, 1, true, spec_window(cells));
    lemma_lines_before_is_bounded(text, spec_text_rows(text, cells)[k].from);
}

/// A row in values.
spec fn spec_row(from: int, to: int, line: int, first: bool) -> RowModel {
    RowModel { from, to, line, first }
}

/// TF-13 to TF-16 in values, part 1 of 6: line ends of each kind and empty lines.
proof fn lemma_rows_in_values_1()
    ensures
        spec_text_rows(Seq::empty(), 10) == Seq::<RowModel>::empty(),
        spec_text_rows(seq!['\n'], 10) == seq![spec_row(0, 0, 1, true)],
        spec_text_rows(seq!['a', '\n'], 10) == seq![spec_row(0, 1, 1, true)],
        spec_text_rows(seq!['a', '\n', '\n', 'b'], 10) == seq![
            spec_row(0, 1, 1, true),
            spec_row(2, 2, 2, true),
            spec_row(3, 4, 3, true),
        ],
        spec_text_rows(seq!['a', '\r', '\n', 'b', '\r', 'c'], 10) == seq![
            spec_row(0, 1, 1, true),
            spec_row(3, 4, 2, true),
            spec_row(5, 6, 3, true),
        ],
        spec_text_rows(seq!['\n', '\r'], 10) == seq![
            spec_row(0, 0, 1, true),
            spec_row(1, 1, 2, true),
        ],
{
    assert(spec_text_rows(Seq::empty(), 10) =~= Seq::<RowModel>::empty());
    let text = seq!['\n'];
    assert(spec_row_end(text, 0, 10) == 0) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 10) =~= seq![spec_row(0, 0, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
    let text = seq!['a', '\n'];
    assert(spec_row_end(text, 0, 10) == 1) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 10) =~= seq![spec_row(0, 1, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
    let text = seq!['a', '\n', '\n', 'b'];
    assert(spec_row_end(text, 0, 10) == 1) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 2, 10) == 2) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 3, 10) == 4) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 10) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(2, 2, 2, true),
        spec_row(3, 4, 3, true),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['a', '\r', '\n', 'b', '\r', 'c'];
    assert(spec_row_end(text, 0, 10) == 1) by {
        reveal_with_fuel(spec_reach, 6);
        reveal_with_fuel(spec_after_blank, 6);
    }
    assert(spec_row_end(text, 3, 10) == 4) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 5, 10) == 6) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 10) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(3, 4, 2, true),
        spec_row(5, 6, 3, true),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['\n', '\r'];
    assert(spec_row_end(text, 0, 10) == 0) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_row_end(text, 1, 10) == 1) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 10) =~= seq![spec_row(0, 0, 1, true), spec_row(1, 1, 2, true)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
}

/// TF-13 to TF-16 in values, part 2 of 6: breaks after a space, and a space past the edge.
proof fn lemma_rows_in_values_2()
    ensures
        spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 6) == seq![
            spec_row(0, 6, 1, true),
            spec_row(6, 8, 1, false),
        ],
        spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 5) == seq![
            spec_row(0, 6, 1, true),
            spec_row(6, 8, 1, false),
        ],
        spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 4) == seq![
            spec_row(0, 3, 1, true),
            spec_row(3, 6, 1, false),
            spec_row(6, 8, 1, false),
        ],
        spec_text_rows(seq!['a', 'b', 'c', 'd', 'e', ' ', 'f', 'g', 'h', 'i', 'j'], 5) == seq![
            spec_row(0, 6, 1, true),
            spec_row(6, 11, 1, false),
        ],
{
    let text = seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'];
    assert(spec_row_end(text, 0, 6) == 6) by {
        reveal_with_fuel(spec_reach, 10);
        reveal_with_fuel(spec_after_blank, 10);
    }
    assert(spec_row_end(text, 6, 6) == 8) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 6) =~= seq![spec_row(0, 6, 1, true), spec_row(6, 8, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'];
    assert(spec_row_end(text, 0, 5) == 6) by {
        reveal_with_fuel(spec_reach, 10);
        reveal_with_fuel(spec_after_blank, 10);
    }
    assert(spec_row_end(text, 6, 5) == 8) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 5) =~= seq![spec_row(0, 6, 1, true), spec_row(6, 8, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'];
    assert(spec_row_end(text, 0, 4) == 3) by {
        reveal_with_fuel(spec_reach, 8);
        reveal_with_fuel(spec_after_blank, 8);
    }
    assert(spec_row_end(text, 3, 4) == 6) by {
        reveal_with_fuel(spec_reach, 7);
        reveal_with_fuel(spec_after_blank, 7);
    }
    assert(spec_row_end(text, 6, 4) == 8) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 4) =~= seq![
        spec_row(0, 3, 1, true),
        spec_row(3, 6, 1, false),
        spec_row(6, 8, 1, false),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['a', 'b', 'c', 'd', 'e', ' ', 'f', 'g', 'h', 'i', 'j'];
    assert(spec_row_end(text, 0, 5) == 6) by {
        reveal_with_fuel(spec_reach, 13);
        reveal_with_fuel(spec_after_blank, 13);
    }
    assert(spec_row_end(text, 6, 5) == 11) by {
        reveal_with_fuel(spec_reach, 7);
        reveal_with_fuel(spec_after_blank, 7);
    }
    assert(spec_text_rows(text, 5) =~= seq![spec_row(0, 6, 1, true), spec_row(6, 11, 1, false)])
        by {
        reveal_with_fuel(spec_rows_from, 3);
    }
}

/// TF-13 to TF-16 in values, part 3 of 6: a space before a line end, a tab, and a line that just fits.
proof fn lemma_rows_in_values_3()
    ensures
        spec_text_rows(seq!['a', 'b', ' ', ' ', 'c'], 2) == seq![
            spec_row(0, 3, 1, true),
            spec_row(3, 5, 1, false),
        ],
        spec_text_rows(seq!['a', 'b', ' ', '\n', 'c'], 2) == seq![
            spec_row(0, 3, 1, true),
            spec_row(4, 5, 2, true),
        ],
        spec_text_rows(seq!['a', 'b', '\t', 'c'], 2) == seq![
            spec_row(0, 3, 1, true),
            spec_row(3, 4, 1, false),
        ],
{
    let text = seq!['a', 'b', ' ', ' ', 'c'];
    assert(spec_row_end(text, 0, 2) == 3) by {
        reveal_with_fuel(spec_reach, 7);
        reveal_with_fuel(spec_after_blank, 7);
    }
    assert(spec_row_end(text, 3, 2) == 5) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 2) =~= seq![spec_row(0, 3, 1, true), spec_row(3, 5, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', 'b', ' ', '\n', 'c'];
    assert(spec_row_end(text, 0, 2) == 3) by {
        reveal_with_fuel(spec_reach, 7);
        reveal_with_fuel(spec_after_blank, 7);
    }
    assert(spec_row_end(text, 4, 2) == 5) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 2) =~= seq![spec_row(0, 3, 1, true), spec_row(4, 5, 2, true)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', 'b', '\t', 'c'];
    assert(spec_row_end(text, 0, 2) == 3) by {
        reveal_with_fuel(spec_reach, 6);
        reveal_with_fuel(spec_after_blank, 6);
    }
    assert(spec_row_end(text, 3, 2) == 4) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 2) =~= seq![spec_row(0, 3, 1, true), spec_row(3, 4, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
}

/// TF-13 to TF-16 in values, part 4 of 6: words that are longer than the window, and tabs.
proof fn lemma_rows_in_values_4()
    ensures
        spec_text_rows(seq!['a', ' ', 'b', '\n', 'c'], 3) == seq![
            spec_row(0, 3, 1, true),
            spec_row(4, 5, 2, true),
        ],
        spec_text_rows(seq!['a', 'b', 'c', 'd', 'e'], 2) == seq![
            spec_row(0, 2, 1, true),
            spec_row(2, 4, 1, false),
            spec_row(4, 5, 1, false),
        ],
        spec_text_rows(seq![' ', 'a', 'b', 'c'], 2) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 3, 1, false),
            spec_row(3, 4, 1, false),
        ],
        spec_text_rows(seq!['\t', 'a', 'b'], 5) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 3, 1, false),
        ],
        spec_text_rows(seq!['a', '\t', 'b'], 5) == seq![spec_row(0, 3, 1, true)],
        spec_text_rows(seq!['\u{6f22}', '\u{5b57}'], 3) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 2, 1, false),
        ],
{
    let text = seq!['a', ' ', 'b', '\n', 'c'];
    assert(spec_row_end(text, 0, 3) == 3) by {
        reveal_with_fuel(spec_reach, 7);
        reveal_with_fuel(spec_after_blank, 7);
    }
    assert(spec_row_end(text, 4, 3) == 5) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 3) =~= seq![spec_row(0, 3, 1, true), spec_row(4, 5, 2, true)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', 'b', 'c', 'd', 'e'];
    assert(spec_row_end(text, 0, 2) == 2) by {
        reveal_with_fuel(spec_reach, 6);
        reveal_with_fuel(spec_after_blank, 6);
    }
    assert(spec_row_end(text, 2, 2) == 4) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 4, 2) == 5) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 2) =~= seq![
        spec_row(0, 2, 1, true),
        spec_row(2, 4, 1, false),
        spec_row(4, 5, 1, false),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq![' ', 'a', 'b', 'c'];
    assert(spec_row_end(text, 0, 2) == 1) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 1, 2) == 3) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 3, 2) == 4) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 2) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(1, 3, 1, false),
        spec_row(3, 4, 1, false),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['\t', 'a', 'b'];
    assert(spec_row_end(text, 0, 5) == 1) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 1, 5) == 3) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 5) =~= seq![spec_row(0, 1, 1, true), spec_row(1, 3, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['a', '\t', 'b'];
    assert(spec_row_end(text, 0, 5) == 3) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_text_rows(text, 5) =~= seq![spec_row(0, 3, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
    let text = seq!['\u{6f22}', '\u{5b57}'];
    assert(spec_row_end(text, 0, 3) == 1) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 1, 3) == 2) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 3) =~= seq![spec_row(0, 1, 1, true), spec_row(1, 2, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
}

/// TF-13 to TF-16 in values, part 5 of 6: wide characters, and a named one.
proof fn lemma_rows_in_values_5()
    ensures
        spec_text_rows(seq!['\u{6f22}', '\u{5b57}'], 4) == seq![spec_row(0, 2, 1, true)],
        spec_text_rows(seq!['\u{202e}', 'a'], 8) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 2, 1, false),
        ],
        spec_text_rows(seq!['\u{202e}', 'a'], 9) == seq![spec_row(0, 2, 1, true)],
        spec_text_rows(seq!['\u{6cc}', '\u{200c}', '\u{62e}'], 2) == seq![spec_row(0, 3, 1, true)],
{
    let text = seq!['\u{6f22}', '\u{5b57}'];
    assert(spec_row_end(text, 0, 4) == 2) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 4) =~= seq![spec_row(0, 2, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
    let text = seq!['\u{202e}', 'a'];
    assert(spec_row_end(text, 0, 8) == 1) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 1, 8) == 2) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 8) =~= seq![spec_row(0, 1, 1, true), spec_row(1, 2, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['\u{202e}', 'a'];
    assert(spec_row_end(text, 0, 9) == 2) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_text_rows(text, 9) =~= seq![spec_row(0, 2, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
    let text = seq!['\u{6cc}', '\u{200c}', '\u{62e}'];
    assert(spec_row_end(text, 0, 2) == 3) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_text_rows(text, 2) =~= seq![spec_row(0, 3, 1, true)]) by {
        reveal_with_fuel(spec_rows_from, 2);
    }
}

/// TF-13 to TF-16 in values, part 6 of 6: joiners and selectors, and no width.
proof fn lemma_rows_in_values_6()
    ensures
        spec_text_rows(seq!['a', '\u{200c}', 'b'], 9) == seq![
            spec_row(0, 2, 1, true),
            spec_row(2, 3, 1, false),
        ],
        spec_text_rows(seq!['\u{6f22}', '\u{e0100}', 'a', 'b'], 1) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 3, 1, false),
            spec_row(3, 4, 1, false),
        ],
        spec_text_rows(seq!['\u{6cc}', '\n', '\u{200c}', 'a'], 8) == seq![
            spec_row(0, 1, 1, true),
            spec_row(2, 3, 2, true),
            spec_row(3, 4, 2, false),
        ],
        spec_text_rows(seq!['a', 'b'], 0) == seq![
            spec_row(0, 1, 1, true),
            spec_row(1, 2, 1, false),
        ],
{
    let text = seq!['a', '\u{200c}', 'b'];
    assert(spec_row_end(text, 0, 9) == 2) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 2, 9) == 3) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 9) =~= seq![spec_row(0, 2, 1, true), spec_row(2, 3, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
    let text = seq!['\u{6f22}', '\u{e0100}', 'a', 'b'];
    assert(spec_row_end(text, 0, 1) == 1) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 1, 1) == 3) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 3, 1) == 4) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 1) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(1, 3, 1, false),
        spec_row(3, 4, 1, false),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['\u{6cc}', '\n', '\u{200c}', 'a'];
    assert(spec_row_end(text, 0, 8) == 1) by {
        reveal_with_fuel(spec_reach, 5);
        reveal_with_fuel(spec_after_blank, 5);
    }
    assert(spec_row_end(text, 2, 8) == 3) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 3, 8) == 4) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 8) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(2, 3, 2, true),
        spec_row(3, 4, 2, false),
    ]) by {
        reveal_with_fuel(spec_rows_from, 4);
    }
    let text = seq!['a', 'b'];
    assert(spec_row_end(text, 0, 1) == 1) by {
        reveal_with_fuel(spec_reach, 4);
        reveal_with_fuel(spec_after_blank, 4);
    }
    assert(spec_row_end(text, 1, 1) == 2) by {
        reveal_with_fuel(spec_reach, 3);
        reveal_with_fuel(spec_after_blank, 3);
    }
    assert(spec_text_rows(text, 0) =~= seq![spec_row(0, 1, 1, true), spec_row(1, 2, 1, false)]) by {
        reveal_with_fuel(spec_rows_from, 3);
    }
}

/// TF-13 to TF-16 in values: line ends of each kind, empty lines, breaks after
/// a space and after a tab, a space past the edge, a word longer than the
/// window, wide characters, a named one, joiners and selectors, and no width.
pub proof fn lemma_tf13_rows_in_values()
    ensures
        ({
            let row = |from: int, to: int, line: int, first: bool|
                RowModel { from, to, line, first };
            // Lines and their ends.
            &&& spec_text_rows(Seq::empty(), 10) == Seq::<RowModel>::empty()
            &&& spec_text_rows(seq!['\n'], 10) == seq![row(0, 0, 1, true)]
            &&& spec_text_rows(seq!['a', '\n'], 10) == seq![row(0, 1, 1, true)]
            &&& spec_text_rows(seq!['a', '\n', '\n', 'b'], 10) == seq![
                row(0, 1, 1, true),
                row(2, 2, 2, true),
                row(3, 4, 3, true),
            ]
            &&& spec_text_rows(seq!['a', '\r', '\n', 'b', '\r', 'c'], 10) == seq![
                row(0, 1, 1, true),
                row(3, 4, 2, true),
                row(5, 6, 3, true),
            ]
            &&& spec_text_rows(seq!['\n', '\r'], 10) == seq![
                row(0, 0, 1, true),
                row(1, 1, 2, true),
            ]
            // Breaks after a space, one that stands past the edge among them.
            &&& spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 6) == seq![
                row(0, 6, 1, true),
                row(6, 8, 1, false),
            ]
            &&& spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 5) == seq![
                row(0, 6, 1, true),
                row(6, 8, 1, false),
            ]
            &&& spec_text_rows(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], 4) == seq![
                row(0, 3, 1, true),
                row(3, 6, 1, false),
                row(6, 8, 1, false),
            ]
            &&& spec_text_rows(seq!['a', 'b', 'c', 'd', 'e', ' ', 'f', 'g', 'h', 'i', 'j'], 5)
                == seq![row(0, 6, 1, true), row(6, 11, 1, false)]
            &&& spec_text_rows(seq!['a', 'b', ' ', ' ', 'c'], 2) == seq![
                row(0, 3, 1, true),
                row(3, 5, 1, false),
            ]
            &&& spec_text_rows(seq!['a', 'b', ' ', '\n', 'c'], 2) == seq![
                row(0, 3, 1, true),
                row(4, 5, 2, true),
            ]
            &&& spec_text_rows(seq!['a', 'b', '\t', 'c'], 2) == seq![
                row(0, 3, 1, true),
                row(3, 4, 1, false),
            ]
            &&& spec_text_rows(seq!['a', ' ', 'b', '\n', 'c'], 3) == seq![
                row(0, 3, 1, true),
                row(4, 5, 2, true),
            ]
            // A word that is longer than the window.
            &&& spec_text_rows(seq!['a', 'b', 'c', 'd', 'e'], 2) == seq![
                row(0, 2, 1, true),
                row(2, 4, 1, false),
                row(4, 5, 1, false),
            ]
            &&& spec_text_rows(seq![' ', 'a', 'b', 'c'], 2) == seq![
                row(0, 1, 1, true),
                row(1, 3, 1, false),
                row(3, 4, 1, false),
            ]
            // A tab reaches to its stop from the beginning of the row.
            &&& spec_text_rows(seq!['\t', 'a', 'b'], 5) == seq![
                row(0, 1, 1, true),
                row(1, 3, 1, false),
            ]
            &&& spec_text_rows(seq!['a', '\t', 'b'], 5) == seq![
                row(0, 3, 1, true),
            ]
            // Wide characters, a named one, and no width at all.
            &&& spec_text_rows(seq!['\u{6f22}', '\u{5b57}'], 3) == seq![
                row(0, 1, 1, true),
                row(1, 2, 1, false),
            ]
            &&& spec_text_rows(seq!['\u{6f22}', '\u{5b57}'], 4) == seq![row(0, 2, 1, true)]
            &&& spec_text_rows(seq!['\u{202e}', 'a'], 8) == seq![
                row(0, 1, 1, true),
                row(1, 2, 1, false),
            ]
            &&& spec_text_rows(seq!['\u{202e}', 'a'], 9) == seq![
                row(0, 2, 1, true),
            ]
            // A joiner and a selector take no cell where they belong, whatever
            // row that character is in, and the length of their name elsewhere.
            &&& spec_text_rows(seq!['\u{6cc}', '\u{200c}', '\u{62e}'], 2) == seq![
                row(0, 3, 1, true),
            ]
            &&& spec_text_rows(seq!['a', '\u{200c}', 'b'], 9) == seq![
                row(0, 2, 1, true),
                row(2, 3, 1, false),
            ]
            &&& spec_text_rows(seq!['\u{6f22}', '\u{e0100}', 'a', 'b'], 1) == seq![
                row(0, 1, 1, true),
                row(1, 3, 1, false),
                row(3, 4, 1, false),
            ]
            &&& spec_text_rows(seq!['\u{6cc}', '\n', '\u{200c}', 'a'], 8) == seq![
                row(0, 1, 1, true),
                row(2, 3, 2, true),
                row(3, 4, 2, false),
            ]
            &&& spec_text_rows(seq!['a', 'b'], 0) == seq![row(0, 1, 1, true), row(1, 2, 1, false)]
        }),
{
    lemma_rows_in_values_1();
    lemma_rows_in_values_2();
    lemma_rows_in_values_3();
    lemma_rows_in_values_4();
    lemma_rows_in_values_5();
    lemma_rows_in_values_6();
}

/// TF-18. How many lines the card in the timeline shows. A proposed value
/// (D570).
pub const CARD_LINES: usize = 10;

/// TF-18. The most characters of a line the card in the timeline shows: more
/// than its width holds. A proposed value.
pub const CARD_CHARS: usize = 200;

/// TF-18. Where the line that a place is in stops: the first place from there
/// on that holds a line end, or the end of the text.
pub closed spec fn spec_line_stop(text: Seq<char>, at: int) -> int
    decreases text.len() - at,
{
    if at >= text.len() || spec_ends_line(text[at]) {
        at
    } else {
        spec_line_stop(text, at + 1)
    }
}

/// TF-18. The card's rows from a place on, where line `line` begins.
pub closed spec fn spec_card_from(text: Seq<char>, at: int, line: int) -> Seq<RowModel>
    decreases CARD_LINES + 1 - line,
{
    if at >= text.len() || line > CARD_LINES {
        Seq::empty()
    } else {
        let stop = spec_line_stop(text, at);
        let to = if stop - at > CARD_CHARS {
            at + CARD_CHARS
        } else {
            stop
        };
        seq![RowModel { from: at, to, line, first: true }] + spec_card_from(
            text,
            stop + spec_line_end(text, stop),
            line + 1,
        )
    }
}

/// TF-18. The rows of the card in the timeline.
pub closed spec fn spec_text_card(text: Seq<char>) -> Seq<RowModel> {
    spec_card_from(text, 0, 1)
}

/// TF-18. Where a line stops: at the first line end, or at the text's end.
proof fn lemma_line_stop(text: Seq<char>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        ({
            let stop = spec_line_stop(text, at);
            &&& at <= stop <= text.len()
            &&& forall|i: int| at <= i < stop ==> !spec_ends_line(#[trigger] text[i])
            &&& stop < text.len() ==> spec_ends_line(text[stop])
        }),
    decreases text.len() - at,
{
    if at < text.len() && !spec_ends_line(text[at]) {
        lemma_line_stop(text, at + 1);
    }
}

/// TF-18. A line stops nowhere else.
proof fn lemma_line_stop_is(text: Seq<char>, at: int, stop: int)
    requires
        0 <= at <= stop <= text.len(),
        forall|i: int| at <= i < stop ==> !spec_ends_line(#[trigger] text[i]),
    ensures
        spec_line_stop(text, at) == spec_line_stop(text, stop),
        stop == text.len() || spec_ends_line(text[stop]) ==> spec_line_stop(text, at) == stop,
    decreases stop - at,
{
    if at < stop {
        lemma_line_stop_is(text, at + 1, stop);
    }
}

/// TF-18. What the card's rows from a place on are.
proof fn lemma_card(text: Seq<char>, at: int, line: int)
    requires
        0 <= at <= text.len(),
        1 <= line <= CARD_LINES + 1,
    ensures
        ({
            let card = spec_card_from(text, at, line);
            &&& card.len() <= CARD_LINES + 1 - line
            &&& card.len() == 0 <==> at == text.len() || line > CARD_LINES
            &&& forall|k: int|
                0 <= k < card.len() ==> {
                    let row = #[trigger] card[k];
                    &&& at <= row.from <= row.to <= text.len()
                    &&& row.to - row.from <= CARD_CHARS
                }
        }),
    decreases CARD_LINES + 1 - line,
{
    if at < text.len() && line <= CARD_LINES {
        let stop = spec_line_stop(text, at);
        lemma_line_stop(text, at);
        lemma_card(text, stop + spec_line_end(text, stop), line + 1);
    }
}

/// TF-18. In a window that every line fits a row reaches where its line stops.
proof fn lemma_reach_in_a_wide_window(text: Seq<char>, from: int, at: int, column: int, window: int)
    requires
        0 <= from <= at <= text.len(),
        0 <= column,
        column + 9 * (text.len() - at) <= window,
    ensures
        spec_reach(text, from, at, column, window) == spec_line_stop(text, at),
    decreases text.len() - at,
{
    if at < text.len() && !spec_ends_line(text[at]) {
        let before = spec_before(text, at);
        lemma_reach_in_a_wide_window(
            text,
            from,
            at + 1,
            spec_next_column(column, text[at], before),
            window,
        );
    }
}

/// TF-18. The card's rows from a line's beginning on, beside the rows of a window
/// that every line fits.
proof fn lemma_card_beside_rows(text: Seq<char>, at: int, line: int, window: int)
    requires
        0 <= at <= text.len(),
        1 <= line <= CARD_LINES + 1,
        9 * text.len() <= window,
        1 <= window,
    ensures
        ({
            let card = spec_card_from(text, at, line);
            let rows = spec_rows_from(text, at, line, true, window);
            &&& card.len() == if rows.len() < CARD_LINES + 1 - line {
                rows.len() as int
            } else {
                CARD_LINES + 1 - line
            }
            &&& forall|k: int|
                0 <= k < card.len() ==> {
                    let row = #[trigger] card[k];
                    &&& row.from == rows[k].from
                    &&& row.to == if rows[k].to - rows[k].from > CARD_CHARS {
                        rows[k].from + CARD_CHARS
                    } else {
                        rows[k].to
                    }
                    &&& row.line == line + k && rows[k].line == line + k
                    &&& row.first && rows[k].first
                }
        }),
    decreases CARD_LINES + 1 - line,
{
    if at < text.len() && line <= CARD_LINES {
        let stop = spec_line_stop(text, at);
        let next = stop + spec_line_end(text, stop);
        lemma_line_stop(text, at);
        lemma_reach_in_a_wide_window(text, at, at, 0, window);
        assert(spec_row_end(text, at, window) == stop);
        if stop == text.len() {
            assert(spec_rows_from(text, stop, line, false, window) =~= spec_rows_from(
                text,
                next,
                line + 1,
                true,
                window,
            ));
        }
        lemma_card_beside_rows(text, next, line + 1, window);
        let card = spec_card_from(text, at, line);
        let rows = spec_rows_from(text, at, line, true, window);
        let more = spec_card_from(text, next, line + 1);
        let rest = spec_rows_from(text, next, line + 1, true, window);
        assert(rows =~= seq![RowModel { from: at, to: stop, line, first: true }] + rest);
        assert(card.len() == 1 + more.len());
        assert(rows.len() == 1 + rest.len());
        assert forall|k: int| 0 <= k < card.len() implies {
            let row = #[trigger] card[k];
            &&& row.from == rows[k].from
            &&& row.to == if rows[k].to - rows[k].from > CARD_CHARS {
                rows[k].from + CARD_CHARS
            } else {
                rows[k].to
            }
            &&& row.line == line + k && rows[k].line == line + k
            &&& row.first && rows[k].first
        } by {
            if k > 0 {
                assert(card[k] == more[k - 1]);
                assert(rows[k] == rest[k - 1]);
            }
        }
    } else {
        assert(spec_card_from(text, at, line).len() == 0);
        if line <= CARD_LINES {
            assert(spec_rows_from(text, at, line, true, window).len() == 0);
        }
    }
}

/// TF-18. Two texts that are the same up to the character after the last row
/// have the same rows, from a place on where a line begins in both.
proof fn lemma_card_of_the_same_beginning(one: Seq<char>, other: Seq<char>, at: int, line: int)
    requires
        0 <= at <= one.len(),
        1 <= line <= CARD_LINES,
        spec_card_from(one, at, line).len() == CARD_LINES + 1 - line,
        spec_card_from(one, at, line).last().to < one.len(),
        spec_card_from(one, at, line).last().to < other.len(),
        forall|i: int|
            0 <= i <= spec_card_from(one, at, line).last().to ==> #[trigger] one[i] == other[i],
    ensures
        spec_card_from(other, at, line) == spec_card_from(one, at, line),
    decreases CARD_LINES + 1 - line,
{
    let last = spec_card_from(one, at, line).last().to;
    let stop = spec_line_stop(one, at);
    let next = stop + spec_line_end(one, stop);
    let rest = spec_card_from(one, next, line + 1);
    lemma_line_stop(one, at);
    lemma_card(one, next, line + 1);
    assert forall|i: int| at <= i < stop && i <= last implies !spec_ends_line(
        #[trigger] other[i],
    ) by {
        assert(one[i] == other[i]);
    }
    reveal_with_fuel(spec_card_from, 2);
    if line < CARD_LINES {
        lemma_line_stop_is(other, at, stop);
        lemma_card_of_the_same_beginning(one, other, next, line + 1);
    } else if stop - at > CARD_CHARS {
        lemma_line_stop_is(other, at, last + 1);
        lemma_line_stop(other, last + 1);
    } else {
        lemma_line_stop_is(other, at, last);
    }
}

/// The first place from `from` on that holds a line end, or `until` where none
/// does before it (TF-18).
fn line_stop(text: &[char], from: usize, until: usize) -> (stop: usize)
    requires
        from <= until <= text@.len(),
    ensures
        from <= stop <= until,
        stop == if spec_line_stop(text@, from as int) < until {
            spec_line_stop(text@, from as int)
        } else {
            until as int
        },
{
    let mut at = from;
    while at < until && !ends_line(text[at])
        invariant
            from <= at <= until <= text@.len(),
            spec_line_stop(text@, from as int) == spec_line_stop(text@, at as int),
        decreases until - at,
    {
        at += 1;
    }
    proof {
        lemma_line_stop(text@, at as int);
    }
    at
}

/// Gives the rows of a text's card in the timeline, which are not wrapped: the
/// shell cuts each at the card's edge.
///
/// TF-18: one row for each of the text's first ten lines, which are those of
/// [`text_rows`]: the line's first 200 characters, or all of it. TF-17: the
/// function has no precondition and never panics.
///
/// It reads no further than it must: up to the end of the tenth line, or, where
/// that one is cut, up to the cut.
pub fn text_card(text: &[char]) -> (rows: Vec<TextRow>)
    ensures
        rows@.map_values(|row: TextRow| row@) == spec_text_card(text@),
        rows@.len() <= 10,
        rows@.len() == 0 <==> text@.len() == 0,
        // What a caller cuts the text by, and the line each row is.
        forall|k: int|
            0 <= k < rows@.len() ==> {
                let row = #[trigger] rows@[k];
                &&& row.from <= row.to <= text@.len()
                &&& row.to - row.from <= 200
                &&& row.first
                &&& row.line == k + 1
            },
{
    let mut rows: Vec<TextRow> = Vec::new();
    let mut at: usize = 0;
    let mut line: usize = 1;
    proof {
        assert(rows@.map_values(|row: TextRow| row@) + spec_text_card(text@) =~= spec_text_card(
            text@,
        ));
    }
    while at < text.len()
        invariant
            at <= text@.len(),
            1 <= line <= CARD_LINES + 1,
            at < text@.len() ==> line <= CARD_LINES,
            rows@.len() == line - 1,
            rows@.len() == 0 <==> at == 0,
            forall|k: int|
                0 <= k < rows@.len() ==> {
                    let row = #[trigger] rows@[k];
                    &&& row.from <= row.to <= text@.len()
                    &&& row.to - row.from <= 200
                    &&& row.first
                    &&& row.line == k + 1
                },
            rows@.map_values(|row: TextRow| row@) + spec_card_from(text@, at as int, line as int)
                == spec_text_card(text@),
        decreases text@.len() - at,
    {
        let until = if text.len() - at > CARD_CHARS {
            at + CARD_CHARS
        } else {
            text.len()
        };
        let to = line_stop(text, at, until);
        let row = TextRow { from: at, to, line, first: true };
        proof {
            let stop = spec_line_stop(text@, at as int);
            let rest = spec_card_from(text@, stop + spec_line_end(text@, stop), line + 1);
            lemma_line_stop(text@, at as int);
            lemma_line_stop_is(text@, at as int, to as int);
            assert(rows@.push(row).map_values(|row: TextRow| row@) + rest =~= rows@.map_values(
                |row: TextRow| row@,
            ) + (seq![row@] + rest));
            if line == CARD_LINES {
                assert(rows@.push(row).map_values(|row: TextRow| row@) + rest =~= rows@.push(
                    row,
                ).map_values(|row: TextRow| row@));
            }
        }
        rows.push(row);
        if line == CARD_LINES {
            // The rest of this line is not looked at.
            return rows;
        }
        let stop = line_stop(text, to, text.len());
        at = stop + line_end(text, stop);
        line += 1;
    }
    proof {
        assert(rows@.map_values(|row: TextRow| row@) =~= spec_text_card(text@));
    }
    rows
}

/// TF-18. The card's rows are the first of the rows in a window that every line
/// fits, each cut after 200 characters, and there are as many of them as there
/// are lines, but at most ten.
pub proof fn lemma_tf18_the_card_is_the_first_lines(text: Seq<char>, cells: int)
    requires
        cells >= 9 * text.len(),
    ensures
        ({
            let card = spec_text_card(text);
            let rows = spec_text_rows(text, cells);
            &&& card.len() == if rows.len() < 10 {
                rows.len()
            } else {
                10
            }
            &&& forall|k: int|
                0 <= k < card.len() ==> {
                    let row = #[trigger] card[k];
                    &&& row.from == rows[k].from
                    &&& row.to == if rows[k].to - rows[k].from > 200 {
                        rows[k].from + 200
                    } else {
                        rows[k].to
                    }
                    &&& row.line == k + 1 && rows[k].line == k + 1
                    &&& row.first && rows[k].first
                }
        }),
{
    if text.len() > 0 {
        lemma_card_beside_rows(text, 0, 1, cells);
    }
}

/// TF-18. What stands after the card's tenth row does not count: another text
/// that is the same up to the character after that row has the same card.
pub proof fn lemma_tf18_the_rest_does_not_count(one: Seq<char>, other: Seq<char>)
    requires
        spec_text_card(one).len() == 10,
        spec_text_card(one)[9].to < one.len(),
        spec_text_card(one)[9].to < other.len(),
        forall|i: int| 0 <= i <= spec_text_card(one)[9].to ==> #[trigger] one[i] == other[i],
    ensures
        spec_text_card(other) == spec_text_card(one),
{
    lemma_card_of_the_same_beginning(one, other, 0, 1);
}

/// TF-18 in values: no text, line ends of each kind, a line of 200 characters
/// and one of 201 with a line after it, and eleven lines.
pub proof fn lemma_tf18_the_card_in_values()
    ensures
        ({
            let row = |from: int, to: int, line: int| RowModel { from, to, line, first: true };
            let run = |count: nat| Seq::new(count, |i: int| 'a');
            &&& spec_text_card(Seq::empty()) == Seq::<RowModel>::empty()
            &&& spec_text_card(seq!['a', '\r', '\n', '\n', 'b', '\n']) == seq![
                row(0, 1, 1),
                row(3, 3, 2),
                row(4, 5, 3),
            ]
            &&& spec_text_card(run(200)) == seq![row(0, 200, 1)]
            &&& spec_text_card(run(201) + seq!['\n', 'b']) == seq![row(0, 200, 1), row(202, 203, 2)]
            &&& spec_text_card(Seq::new(11, |i: int| '\n')) == Seq::new(
                10,
                |i: int| row(i, i, i + 1),
            )
        }),
{
    let run = |count: nat| Seq::new(count, |i: int| 'a');
    let cut = run(201) + seq!['\n', 'b'];
    reveal_with_fuel(spec_line_stop, 3);
    reveal_with_fuel(spec_card_from, 4);
    assert(spec_text_card(Seq::empty()) =~= Seq::<RowModel>::empty());
    assert(spec_text_card(seq!['a', '\r', '\n', '\n', 'b', '\n']) =~= seq![
        spec_row(0, 1, 1, true),
        spec_row(3, 3, 2, true),
        spec_row(4, 5, 3, true),
    ]);
    lemma_line_stop_is(run(200), 0, 200);
    assert(spec_text_card(run(200)) =~= seq![spec_row(0, 200, 1, true)]);
    lemma_line_stop_is(cut, 0, 201);
    assert(spec_text_card(cut) =~= seq![spec_row(0, 200, 1, true), spec_row(202, 203, 2, true)]);
    assert(spec_text_card(Seq::new(11, |i: int| '\n')) =~= Seq::new(
        10,
        |i: int| spec_row(i, i, i + 1, true),
    )) by {
        reveal_with_fuel(spec_card_from, 11);
    }
}

} // verus!
