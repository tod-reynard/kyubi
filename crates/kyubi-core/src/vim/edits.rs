// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a command changes in the text, and where the caret rests in the text
//! as it is after it (component 123, VI-9 to VI-12).
//!
//! Each function carries out the specification function of the same name. The
//! text after an edit is never built: [`cell`] reads it through the edit.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;
use super::{
    Cell, Edit, INDENT, InsertAt, Mode, Operator, Outcome, PUT_MAX, Piece, Place, Span, Then, keys,
    marks,
};

verus! {

// ---------------------------------------------------------------------
// The answers
// ---------------------------------------------------------------------
/// Normal mode with the caret at `at`.
pub(super) fn normal(at: usize) -> (r: Place)
    ensures
        r == spec_normal(at as int),
{
    Place { mode: Mode::Normal, caret: at, anchor: at, goal: None }
}

/// Insert mode with the caret at `at`.
pub(super) fn insert(at: usize) -> (r: Place)
    ensures
        r == spec_insert(at as int),
{
    Place { mode: Mode::Insert, caret: at, anchor: at, goal: None }
}

/// A command that is the shell's to carry out.
pub(super) fn hands(place: Place, then: Then) -> (r: Outcome)
    ensures
        r@ == spec_then(place, then),
{
    Outcome { edit: None, yank: None, place, then }
}

/// A command that does nothing but leave the caret and the selection at
/// `place`.
pub(super) fn stands(place: Place) -> (r: Outcome)
    ensures
        r@ == spec_stands(place),
{
    Outcome { edit: None, yank: None, place, then: Then::Nothing }
}

/// A command that changes the text.
fn changes(edit: Edit, yank: Option<Span>, place: Place) -> (r: Outcome)
    ensures
        r@ == spec_changes(edit@, yank, place),
{
    Outcome { edit: Some(edit), yank, place, then: Then::Nothing }
}

// ---------------------------------------------------------------------
// The text after an edit
// ---------------------------------------------------------------------
/// Whether a piece is a cell that there is.
pub(super) open spec fn spec_piece_fits(piece: Piece, text: int, reg: int) -> bool {
    match piece {
        Piece::Old(i) | Piece::Swap(i) | Piece::Lower(i) | Piece::Upper(i) => i < text,
        Piece::Put(i) => i < reg,
        Piece::New(_) => true,
    }
}

/// Whether an edit is one of this text and this register.
pub(super) open spec fn spec_fits(t: Seq<Cell>, reg: Seq<Cell>, edit: Change) -> bool {
    &&& 0 <= edit.from <= edit.to <= t.len()
    &&& forall|k: int|
        0 <= k < edit.with.len() ==> spec_piece_fits(
            #[trigger] edit.with[k],
            t.len() as int,
            reg.len() as int,
        )
}

/// The cell at `i` of the text after an edit; none at its end and behind it.
fn cell(t: &[Cell], reg: &[Cell], edit: &Edit, i: usize) -> (r: Option<Cell>)
    requires
        spec_fits(t@, reg@, edit@),
    ensures
        r matches Some(c) ==> i < spec_after(t@, reg@, edit@).len() && spec_after(
            t@,
            reg@,
            edit@,
        )[i as int] == c,
        r is None ==> i >= spec_after(t@, reg@, edit@).len(),
{
    if i < edit.from {
        return Some(t[i]);
    }
    let k = i - edit.from;
    if k < edit.with.len() {
        assert(spec_piece_fits(edit@.with[k as int], t@.len() as int, reg@.len() as int));
        return Some(
            match edit.with[k] {
                Piece::Old(j) | Piece::Swap(j) | Piece::Lower(j) | Piece::Upper(j) => t[j],
                Piece::Put(j) => reg[j],
                Piece::New(ch) => Cell {
                    ch,
                    class: match ch {
                        ' ' | '\n' => 0,
                        _ => 1,
                    },
                },
            },
        );
    }
    let k = k - edit.with.len();
    if k < t.len() - edit.to {
        Some(t[edit.to + k])
    } else {
        None
    }
}

/// VI-5. Whether a line begins at `i` in the text after an edit.
fn starts(t: &[Cell], reg: &[Cell], edit: &Edit, i: usize) -> (r: bool)
    requires
        spec_fits(t@, reg@, edit@),
        i <= spec_after(t@, reg@, edit@).len(),
    ensures
        r == spec_starts(spec_after(t@, reg@, edit@), i as int),
{
    i == 0 || match cell(t, reg, edit, i - 1) {
        Some(c) => c.ch == '\n',
        None => false,
    }
}

/// VI-5. Where a caret rests that is put at `i` in the text after an edit.
fn rest(t: &[Cell], reg: &[Cell], edit: &Edit, i: usize) -> (r: usize)
    requires
        spec_fits(t@, reg@, edit@),
        i <= spec_after(t@, reg@, edit@).len(),
    ensures
        r == spec_rest(spec_after(t@, reg@, edit@), i as int),
{
    let ends = match cell(t, reg, edit, i) {
        Some(c) => c.ch == '\n',
        None => true,
    };
    if ends && !starts(t, reg, edit, i) {
        i - 1
    } else {
        i
    }
}

/// VI-5. Where a caret rests at the start of the text of the line at `i` in the
/// text after an edit. `stop` is a line's end behind `i`, so that no place on
/// the way is more than a `usize` holds.
fn rest_first(t: &[Cell], reg: &[Cell], edit: &Edit, i: usize, Ghost(stop): Ghost<int>) -> (r:
    usize)
    requires
        spec_fits(t@, reg@, edit@),
        i <= stop <= spec_after(t@, reg@, edit@).len(),
        stop <= usize::MAX,
        spec_ends(spec_after(t@, reg@, edit@), stop),
    ensures
        r == spec_rest_first(spec_after(t@, reg@, edit@), i as int),
{
    let ghost after = spec_after(t@, reg@, edit@);
    let mut start = i;
    while !starts(t, reg, edit, start)
        invariant
            spec_fits(t@, reg@, edit@),
            after == spec_after(t@, reg@, edit@),
            start <= i <= after.len(),
            spec_prev(after, Mark::LineStart, start as int, 1) == spec_prev(
                after,
                Mark::LineStart,
                i as int,
                1,
            ),
        decreases start,
    {
        start -= 1;
    }
    assert(start == spec_line_start(after, i as int));
    let mut at = start;
    loop
        invariant
            spec_fits(t@, reg@, edit@),
            after == spec_after(t@, reg@, edit@),
            at <= stop <= after.len(),
            stop <= usize::MAX,
            spec_ends(after, stop),
            spec_next(after, Mark::Text, at as int, 1) == spec_next(
                after,
                Mark::Text,
                start as int,
                1,
            ),
        ensures
            at <= after.len(),
            Some(at as int) == spec_next(after, Mark::Text, start as int, 1),
        decreases stop - at,
    {
        let blank = match cell(t, reg, edit, at) {
            Some(c) => c.class == 0 && c.ch != '\n',
            None => false,
        };
        if !blank {
            break;
        }
        at += 1;
    }
    rest(t, reg, edit, at)
}

// ---------------------------------------------------------------------
// Pieces
// ---------------------------------------------------------------------
/// VI-9. Adds the cells from `from` up to `to`, as they are.
fn push_olds(with: &mut Vec<Piece>, from: usize, to: usize)
    ensures
        final(with)@ == old(with)@ + spec_olds(from as int, to as int),
{
    let ghost before = with@;
    let mut i = from;
    while i < to
        invariant
            from <= i,
            i <= to || i == from,
            with@ == before + spec_olds(from as int, i as int),
        decreases to - i,
    {
        with.push(Piece::Old(i));
        i += 1;
        assert(with@ =~= before + spec_olds(from as int, i as int));
    }
    assert(with@ =~= before + spec_olds(from as int, to as int));
}

/// Adds the same character `n` times.
fn push_news(with: &mut Vec<Piece>, ch: char, n: usize)
    ensures
        final(with)@ == old(with)@ + spec_news(ch, n as int),
{
    let ghost before = with@;
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            with@ =~= before + spec_news(ch, i as int),
        decreases n - i,
    {
        with.push(Piece::New(ch));
        i += 1;
    }
}

/// One character.
fn one(ch: char) -> (r: Vec<Piece>)
    ensures
        r@ == spec_news(ch, 1),
{
    let mut with = Vec::new();
    push_news(&mut with, ch, 1);
    assert(with@ =~= spec_news(ch, 1));
    with
}

/// VI-9. The cells from `from` up to `to` in another case.
fn cased(op: Operator, from: usize, to: usize) -> (r: Vec<Piece>)
    ensures
        r@ == spec_cased(op, from as int, to as int),
{
    let mut with: Vec<Piece> = Vec::new();
    let mut i = from;
    while i < to
        invariant
            from <= i,
            i <= to || i == from,
            with@ =~= spec_cased(op, from as int, i as int),
        decreases to - i,
    {
        let piece = match op {
            Operator::Lower => Piece::Lower(i),
            Operator::Upper => Piece::Upper(i),
            _ => Piece::Swap(i),
        };
        with.push(piece);
        i += 1;
    }
    assert(with@ =~= spec_cased(op, from as int, to as int));
    with
}

// ---------------------------------------------------------------------
// Operators (VI-9)
// ---------------------------------------------------------------------
/// VI-9. The line that starts at `start`, moved by `by` blanks.
pub(super) open spec fn spec_moved(t: Seq<Cell>, start: int, right: bool, by: int) -> Seq<Piece> {
    let end = spec_line_end(t, start);
    if !right {
        spec_olds(spec_min(start + by, spec_first_text(t, start)), end)
    } else if spec_empty(t, start) {
        Seq::<Piece>::empty()
    } else {
        spec_news(' ', by) + spec_olds(start, end)
    }
}

/// VI-9. The first line moved, its break, and the lines behind it.
proof fn lemma_shifted_first(t: Seq<Cell>, start: int, to: int, right: bool, by: int)
    ensures
        spec_shifted(t, start, to, right, by) == if start <= spec_line_end(t, start)
            && spec_line_end(t, start) < to {
            let end = spec_line_end(t, start);
            spec_moved(t, start, right, by) + spec_olds(end, end + 1) + spec_shifted(
                t,
                end + 1,
                to,
                right,
                by,
            )
        } else {
            spec_moved(t, start, right, by)
        },
{
    hide(spec_olds);
    hide(spec_news);
    hide(spec_first_text);
    hide(spec_line_end);
    hide(spec_empty);
}

/// VI-9. Adds one line, moved by `by` blanks.
fn push_moved(with: &mut Vec<Piece>, t: &[Cell], start: usize, end: usize, right: bool, by: usize)
    requires
        start <= t@.len() <= TEXT_MAX,
        by <= INDENT * INDENTS_MAX,
        end == spec_line_end(t@, start as int),
    ensures
        final(with)@ == old(with)@ + spec_moved(t@, start as int, right, by as int),
{
    let ghost before = with@;
    if !right {
        let first = marks::first_text(t, start);
        let from = if start + by < first {
            start + by
        } else {
            first
        };
        push_olds(with, from, end);
    } else if !marks::empty(t, start) {
        push_news(with, ' ', by);
        push_olds(with, start, end);
    }
    assert(with@ =~= before + spec_moved(t@, start as int, right, by as int));
}

/// VI-9. The lines from the one that starts at `start` to the one that ends at
/// `to`, each moved by `by` blanks.
fn shifted(t: &[Cell], start: usize, to: usize, right: bool, by: usize) -> (r: Vec<Piece>)
    requires
        start <= to <= t@.len() <= TEXT_MAX,
        by <= INDENT * INDENTS_MAX,
    ensures
        r@ == spec_shifted(t@, start as int, to as int, right, by as int),
{
    hide(spec_shifted);
    hide(spec_moved);
    hide(spec_line_end);
    let ghost all = spec_shifted(t@, start as int, to as int, right, by as int);
    let mut with: Vec<Piece> = Vec::new();
    let mut at = start;
    assert(with@ + all =~= all);
    loop
        invariant_except_break
            with@ + spec_shifted(t@, at as int, to as int, right, by as int) == all,
        invariant
            at <= to <= t@.len() <= TEXT_MAX,
            by <= INDENT * INDENTS_MAX,
        ensures
            with@ == all,
        decreases to - at,
    {
        let ghost before = with@;
        let ghost line = spec_moved(t@, at as int, right, by as int);
        let end = marks::line_end(t, at);
        proof {
            lemma_shifted_first(t@, at as int, to as int, right, by as int);
        }
        push_moved(&mut with, t, at, end, right, by);
        if end >= to {
            break;
        }
        with.push(Piece::Old(end));
        proof {
            let rest = spec_shifted(t@, end + 1, to as int, right, by as int);
            assert(with@ + rest =~= before + (line + spec_olds(end as int, end + 1) + rest));
        }
        at = end + 1;
    }
    with
}

/// VI-9. What one line is moved to.
proof fn lemma_moved(t: Seq<Cell>, start: int, right: bool, by: int)
    requires
        0 <= start <= t.len() <= TEXT_MAX,
        0 <= by,
        spec_starts(t, start),
    ensures
        start <= spec_line_end(t, start) <= t.len(),
        spec_ends(t, spec_line_end(t, start)),
        forall|j: int| start <= j <= t.len() && spec_ends(t, j) ==> spec_line_end(t, start) <= j,
        spec_moved(t, start, right, by).len() <= by + spec_line_end(t, start) - start,
        forall|k: int|
            0 <= k < spec_moved(t, start, right, by).len() ==> match #[trigger] spec_moved(
                t,
                start,
                right,
                by,
            )[k] {
                Piece::Old(i) => start <= i < spec_line_end(t, start),
                Piece::New(_) => true,
                _ => false,
            },
{
    props::lemma_first_on(t, Mark::LineEnd, start);
    assert(spec_marked(t, Mark::LineEnd, t.len() as int));
    assert forall|j: int| start <= j <= t.len() && spec_ends(t, j) implies spec_line_end(t, start)
        <= j by {
        assert(spec_marked(t, Mark::LineEnd, j));
    }
    props::lemma_vi5_a_line(t, start);
    props::lemma_first_back(t, Mark::LineStart, start);
    assert(spec_marked(t, Mark::LineStart, start));
}

/// VI-9. What lines are moved to is made of their own cells and of blanks, and
/// its first line ends where a line ends in the text after the edit.
pub(super) proof fn lemma_shifted(t: Seq<Cell>, start: int, to: int, right: bool, by: int)
    requires
        0 <= start <= to <= t.len() <= TEXT_MAX,
        0 <= by,
        spec_starts(t, start),
        spec_ends(t, to),
    ensures
        forall|k: int|
            0 <= k < spec_shifted(t, start, to, right, by).len() ==> match #[trigger] spec_shifted(
                t,
                start,
                to,
                right,
                by,
            )[k] {
                Piece::Old(i) => start <= i < to,
                Piece::New(_) => true,
                _ => false,
            },
        ({
            let with = spec_shifted(t, start, to, right, by);
            let n = spec_moved(t, start, right, by).len();
            &&& n <= by + to - start
            &&& n <= with.len()
            &&& n < with.len() ==> (with[n as int] matches Piece::Old(i) && t[i as int].ch == '\n')
        }),
    decreases to - start,
{
    hide(spec_shifted);
    hide(spec_moved);
    hide(spec_line_end);
    let end = spec_line_end(t, start);
    let with = spec_shifted(t, start, to, right, by);
    let line = spec_moved(t, start, right, by);
    lemma_moved(t, start, right, by);
    lemma_shifted_first(t, start, to, right, by);
    if end < to {
        lemma_shifted(t, end + 1, to, right, by);
        let rest = spec_shifted(t, end + 1, to, right, by);
        assert(with[line.len() as int] == Piece::Old(end as usize));
        assert forall|k: int| 0 <= k < with.len() implies match #[trigger] with[k] {
            Piece::Old(i) => start <= i < to,
            Piece::New(_) => true,
            _ => false,
        } by {
            if k > line.len() {
                assert(with[k] == rest[k - line.len() - 1]);
            } else if k < line.len() {
                assert(with[k] == line[k]);
            }
        }
    }
}

/// VI-9. An edit that moves whole lines is one of the text, and where its first
/// line ends in the text after it.
pub(super) proof fn lemma_moved_line_ends(t: Seq<Cell>, from: int, to: int, right: bool, by: int)
    requires
        0 <= from <= to <= t.len() <= TEXT_MAX,
        0 <= by,
        spec_starts(t, from),
        spec_ends(t, to),
    ensures
        ({
            let edit = Change { from, to, with: spec_shifted(t, from, to, right, by) };
            let after = spec_after(t, Seq::<Cell>::empty(), edit);
            let stop = from + spec_moved(t, from, right, by).len();
            &&& spec_fits(t, Seq::<Cell>::empty(), edit)
            &&& from <= stop <= after.len()
            &&& stop <= to + by
            &&& spec_ends(after, stop)
        }),
{
    hide(spec_shifted);
    hide(spec_moved);
    lemma_shifted(t, from, to, right, by);
    let with = spec_shifted(t, from, to, right, by);
    let edit = Change { from, to, with };
    let after = spec_after(t, Seq::<Cell>::empty(), edit);
    let n = spec_moved(t, from, right, by).len() as int;
    if n < with.len() {
        assert(after[from + n] == spec_piece(t, Seq::<Cell>::empty(), with[n]));
    } else if to < t.len() {
        assert(after[from + n] == t[to]);
    }
}

/// VI-9. `>` and `<` over a stretch.
fn indent(t: &[Cell], op: Operator, s: Span, times: usize) -> (r: Outcome)
    requires
        s.from <= s.to <= t@.len() <= TEXT_MAX,
        times <= INDENTS_MAX,
        op == Operator::Indent || op == Operator::Outdent,
    ensures
        forall|land: int| r@ == #[trigger] spec_operate(t@, op, s, land, times as int),
{
    hide(spec_shifted);
    hide(spec_moved);
    hide(spec_after);
    hide(spec_rest_first);
    let right = keys::same(op, Operator::Indent);
    let from = marks::line_start(t, s.from);
    let last = if s.from < s.to {
        s.to - 1
    } else {
        s.from
    };
    let to = marks::line_end(t, last);
    let with = shifted(t, from, to, right, INDENT * times);
    let edit = Edit { from, to, with };
    let reg: Vec<Cell> = Vec::new();
    let ghost stop = from + spec_moved(t@, from as int, right, INDENT * times).len();
    proof {
        props::lemma_first_on(t@, Mark::LineEnd, last as int);
        assert(spec_marked(t@, Mark::LineEnd, t@.len() as int));
        props::lemma_first_back(t@, Mark::LineStart, s.from as int);
        assert(spec_marked(t@, Mark::LineStart, 0));
        lemma_moved_line_ends(t@, from as int, to as int, right, INDENT * times);
        assert(reg@ =~= Seq::<Cell>::empty());
    }
    let caret = rest_first(t, reg.as_slice(), &edit, from, Ghost(stop));
    changes(edit, None, normal(caret))
}

/// VI-9. A deletion.
fn delete(t: &[Cell], s: Span) -> (r: Outcome)
    requires
        s.from <= s.to <= t@.len() <= TEXT_MAX,
        s.from < s.to || s.lines,
    ensures
        forall|land: int, times: int|
            r@ == #[trigger] spec_operate(t@, Operator::Delete, s, land, times),
{
    let from = if s.lines && s.to == t.len() && s.from > 0 {
        s.from - 1
    } else {
        s.from
    };
    let to = if s.lines && s.to < t.len() {
        s.to + 1
    } else {
        s.to
    };
    let edit = Edit { from, to, with: Vec::new() };
    let reg: Vec<Cell> = Vec::new();
    proof {
        assert(reg@ =~= Seq::<Cell>::empty());
        assert(edit@.with =~= Seq::<Piece>::empty());
    }
    let caret = if s.lines {
        let ghost stop = spec_after(t@, reg@, edit@).len() as int;
        rest_first(t, reg.as_slice(), &edit, from, Ghost(stop))
    } else {
        rest(t, reg.as_slice(), &edit, from)
    };
    changes(edit, Some(s), normal(caret))
}

/// VI-9. An operator carried out over a stretch.
pub(super) fn operate(t: &[Cell], op: Operator, s: Span, land: usize, times: usize) -> (r: Outcome)
    requires
        s.from <= s.to <= t@.len() <= TEXT_MAX,
        times <= INDENTS_MAX,
    ensures
        r@ == spec_operate(t@, op, s, land as int, times as int),
{
    let some = s.from < s.to || s.lines;
    match op {
        Operator::Change => {
            let edit = Edit { from: s.from, to: s.to, with: Vec::new() };
            assert(edit@.with =~= Seq::<Piece>::empty());
            let yank = if some {
                Some(s)
            } else {
                None
            };
            changes(edit, yank, insert(s.from))
        },
        Operator::Indent | Operator::Outdent => indent(t, op, s, times),
        _ => if !some {
            stands(normal(marks::rest(t, s.from)))
        } else if keys::same(op, Operator::Yank) {
            Outcome {
                edit: None,
                yank: Some(s),
                place: normal(marks::rest(t, land)),
                then: Then::Nothing,
            }
        } else if keys::same(op, Operator::Delete) {
            delete(t, s)
        } else {
            let with = cased(op, s.from, s.to);
            changes(Edit { from: s.from, to: s.to, with }, None, normal(marks::rest(t, land)))
        },
    }
}

// ---------------------------------------------------------------------
// Put, join and replace (VI-10 to VI-12)
// ---------------------------------------------------------------------
/// VI-10. How many cells copies of a register are, and which.
pub(super) proof fn lemma_copies(len: int, lines: bool, n: int)
    requires
        0 <= len <= usize::MAX,
        0 <= n,
    ensures
        spec_copies(len, lines, n).len() == n * (len + if lines {
            1int
        } else {
            0int
        }),
        forall|k: int|
            0 <= k < spec_copies(len, lines, n).len() ==> match #[trigger] spec_copies(
                len,
                lines,
                n,
            )[k] {
                Piece::Put(i) => i < len,
                Piece::New(ch) => lines && ch == '\n',
                _ => false,
            },
        lines && n > 0 ==> spec_copies(len, lines, n).len() > 0,
    decreases n,
{
    let one = len + if lines {
        1int
    } else {
        0int
    };
    if n > 0 {
        lemma_copies(len, lines, n - 1);
        assert(n * one == (n - 1) * one + one) by (nonlinear_arith);
        assert(0 <= (n - 1) * one) by (nonlinear_arith)
            requires
                n >= 1,
                one >= 0,
        ;
    } else {
        assert(n * one == 0) by (nonlinear_arith)
            requires
                n == 0,
        ;
    }
}

/// VI-10. As many copies as were asked for or as fit, and how many cells they
/// are at most.
pub(super) proof fn lemma_capped(len: int, n: int)
    requires
        0 <= len,
        0 <= n <= (PUT_MAX - 1) / (len + 1),
    ensures
        n * (len + 1) <= PUT_MAX - 1,
        n * len <= n * (len + 1),
{
    let most = (PUT_MAX - 1) / (len + 1);
    assert(most * (len + 1) <= PUT_MAX - 1) by (nonlinear_arith)
        requires
            most == (PUT_MAX - 1) / (len + 1),
            len + 1 > 0,
    ;
    assert(n * (len + 1) <= most * (len + 1)) by (nonlinear_arith)
        requires
            n <= most,
            len + 1 > 0,
    ;
    assert(n * len <= n * (len + 1)) by (nonlinear_arith)
        requires
            0 <= n,
    ;
}

/// VI-10. The register `n` times, without the first of the breaks before lines
/// if `bare`, and with one behind them all if `behind`.
fn copies(len: usize, lines: bool, n: usize, bare: bool, behind: bool) -> (r: Vec<Piece>)
    requires
        n >= 1,
        bare || behind ==> lines,
    ensures
        r@ == (if bare {
            spec_copies(len as int, lines, n as int).subrange(
                1,
                spec_copies(len as int, lines, n as int).len() as int,
            )
        } else {
            spec_copies(len as int, lines, n as int)
        }) + (if behind {
            spec_news('\n', 1)
        } else {
            Seq::<Piece>::empty()
        }),
{
    let mut with: Vec<Piece> = Vec::new();
    let mut k: usize = 0;
    while k < n
        invariant
            k <= n,
            bare ==> lines,
            k == 0 ==> with@ == Seq::<Piece>::empty(),
            k > 0 ==> with@ == if bare {
                spec_copies(len as int, lines, k as int).subrange(
                    1,
                    spec_copies(len as int, lines, k as int).len() as int,
                )
            } else {
                spec_copies(len as int, lines, k as int)
            },
        decreases n - k,
    {
        let ghost old = spec_copies(len as int, lines, k as int);
        let ghost puts = Seq::new(spec_max(len as int, 0) as nat, |i: int| Piece::Put(i as usize));
        proof {
            lemma_copies(len as int, lines, k as int);
            lemma_copies(len as int, lines, k + 1);
        }
        if lines && !(bare && k == 0) {
            with.push(Piece::New('\n'));
        }
        let ghost before = with@;
        let mut i: usize = 0;
        while i < len
            invariant
                i <= len,
                with@ =~= before + Seq::new(i as nat, |i: int| Piece::Put(i as usize)),
            decreases len - i,
        {
            with.push(Piece::Put(i));
            i += 1;
        }
        proof {
            let new = spec_copies(len as int, lines, k + 1);
            assert(with@ =~= before + puts);
            assert(new =~= old + (if lines {
                spec_news('\n', 1)
            } else {
                Seq::<Piece>::empty()
            }) + puts);
            assert(with@ =~= if bare {
                new.subrange(1, new.len() as int)
            } else {
                new
            });
        }
        k += 1;
    }
    if behind {
        with.push(Piece::New('\n'));
    }
    proof {
        let all = spec_copies(len as int, lines, n as int);
        assert(with@ =~= (if bare {
            all.subrange(1, all.len() as int)
        } else {
            all
        }) + (if behind {
            spec_news('\n', 1)
        } else {
            Seq::<Piece>::empty()
        }));
    }
    with
}

/// VI-10. `p` and `P`, and `ctrl-r` in Insert.
pub(super) fn put(
    t: &[Cell],
    p: Place,
    reg: &[Cell],
    lines: bool,
    before: bool,
    times: usize,
) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
        p.anchor <= t@.len(),
        times >= 1,
    ensures
        r@ == spec_put(t@, p, reg@, lines, before, times as int),
{
    hide(spec_after);
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_copies);
    hide(spec_selected);
    hide(spec_line_start);
    let n = if reg.len() >= PUT_MAX {
        proof {
            assert((PUT_MAX as int - 1) / (reg@.len() as int + 1) == 0) by (nonlinear_arith)
                requires
                    reg@.len() >= PUT_MAX,
            ;
        }
        0
    } else {
        let most = (PUT_MAX - 1) / (reg.len() + 1);
        if times < most {
            times
        } else {
            most
        }
    };
    if n < 1 || reg.is_empty() && !lines {
        return stands(p);
    }
    let caret = p.caret;
    let visual = matches!(p.mode, Mode::Visual | Mode::VisualLine);
    let typing = matches!(p.mode, Mode::Insert);
    let s = if visual {
        marks::selected(t, p.mode, p.anchor, caret)
    } else {
        let at = if typing {
            caret
        } else if lines && before {
            marks::line_start(t, caret)
        } else if lines {
            marks::line_end(t, caret)
        } else if before || marks::ends(t, caret) {
            caret
        } else {
            caret + 1
        };
        Span { from: at, to: at, lines: false }
    };
    let ahead = lines && if visual {
        !s.lines
    } else {
        !before && !typing
    };
    let behind = lines && if visual {
        !s.lines
    } else {
        before || typing
    };
    let with = copies(reg.len(), lines, n, lines && !ahead, behind);
    let edit = Edit { from: s.from, to: s.to, with };
    let ghost after = spec_after(t@, reg@, edit@);
    proof {
        lemma_copies(reg@.len() as int, lines, n as int);
        lemma_capped(reg@.len() as int, n as int);
        assert(n * (reg@.len() + 0) == n * reg@.len());
        assert(spec_fits(t@, reg@, edit@));
        assert(after.len() == edit.from + edit@.with.len() + t@.len() - edit.to) by {
            reveal(spec_after);
        }
        assert(reg@.len() > 0 && !lines ==> n * reg@.len() >= 1) by (nonlinear_arith)
            requires
                n >= 1,
        ;
    }
    let put = edit.with.len();
    let place = if typing {
        insert(s.from + put)
    } else if ahead {
        normal(rest_first(t, reg, &edit, s.from + 1, Ghost(after.len() as int)))
    } else if lines {
        normal(rest_first(t, reg, &edit, s.from, Ghost(after.len() as int)))
    } else if marks::line_end(reg, 0) < reg.len() {
        normal(rest(t, reg, &edit, s.from))
    } else {
        normal(s.from + put - 1)
    };
    let yank = if visual && !before && (s.from < s.to || s.lines) {
        Some(s)
    } else {
        None
    };
    changes(edit, yank, place)
}

/// VI-11. `J`: the line at `at` joined with the `n` after it.
pub(super) fn join(t: &[Cell], p: Place, at: usize, n: usize) -> (r: Outcome)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r@ == spec_join(t@, p, at as int, n as int),
{
    hide(spec_rest);
    hide(spec_line_start);
    let end = marks::line_end(t, at);
    if end >= t.len() {
        return stands(p);
    }
    let start = marks::line_start(t, at);
    let reg: Vec<Cell> = Vec::new();
    let mut edit = Edit { from: end, to: end, with: Vec::new() };
    let mut left = n;
    let ghost none = edit@;
    proof {
        assert(reg@ =~= Seq::<Cell>::empty());
        assert(none.with =~= Seq::<Piece>::empty());
    }
    loop
        invariant
            t@.len() <= TEXT_MAX,
            start <= edit.from <= edit.to < t@.len(),
            edit.with@.len() <= edit.to - edit.from,
            reg@ == Seq::<Cell>::empty(),
            spec_fits(t@, reg@, edit@),
            spec_joined(t@, start as int, edit@, left as int) == spec_joined(
                t@,
                start as int,
                none,
                n as int,
            ),
            spec_join(t@, p, at as int, n as int) == ({
                let (edit, met) = spec_joined(t@, start as int, none, n as int);
                spec_changes(edit, None, spec_normal(spec_rest(spec_after(t@, reg@, edit), met)))
            }),
        decreases left, t@.len() - edit.to,
    {
        let ghost before = edit@;
        let ghost after = spec_after(t@, reg@, before);
        let text = marks::or(marks::next(t, marks::Sign::Text, edit.to + 1, 1), t.len());
        let end = marks::line_end(t, text);
        let met = edit.from + edit.with.len();
        // Whether what was joined so far has a last character that is no blank.
        let solid = met > start && match cell(t, reg.as_slice(), &edit, met - 1) {
            Some(c) => c.class != 0 || c.ch == '\n',
            None => false,
        };
        proof {
            let so_far = after.subrange(start as int, met as int);
            assert(so_far.len() > 0 ==> so_far[so_far.len() - 1] == after[met - 1]);
        }
        if text < end && t[text].ch != ')' && solid {
            edit.with.push(Piece::New(' '));
        }
        let ghost spaced = edit.with@;
        push_olds(&mut edit.with, text, end);
        edit.to = end;
        proof {
            assert(spaced =~= before.with + spec_news(
                ' ',
                if spaced.len() > before.with.len() {
                    1
                } else {
                    0
                },
            ));
            assert(spec_fits(t@, reg@, edit@));
        }
        if left <= 1 || end >= t.len() {
            assert(spec_joined(t@, start as int, before, left as int) == (edit@, met as int));
            let caret = rest(t, reg.as_slice(), &edit, met);
            return changes(edit, None, normal(caret));
        }
        left -= 1;
    }
}

/// VI-12. `r`: in Visual every character but the breaks, else as many as the
/// count says.
pub(super) fn replace(t: &[Cell], p: Place, ch: char, n: usize) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
        p.anchor <= t@.len(),
        1 <= n <= COUNT_MAX,
    ensures
        r@ == spec_replace(t@, p, ch, n as int),
{
    let caret = p.caret;
    if matches!(p.mode, Mode::Visual | Mode::VisualLine) {
        let taken = marks::selected(t, p.mode, p.anchor, caret);
        let mut with: Vec<Piece> = Vec::new();
        let mut i = taken.from;
        while i < taken.to
            invariant
                taken.from <= i <= taken.to <= t@.len(),
                with@.len() == i - taken.from,
                forall|k: int|
                    0 <= k < with@.len() ==> #[trigger] with@[k] == if t@[taken.from as int + k].ch
                        == '\n' {
                        Piece::Old((taken.from as int + k) as usize)
                    } else {
                        Piece::New(ch)
                    },
            decreases taken.to - i,
        {
            with.push(
                if t[i].ch == '\n' {
                    Piece::Old(i)
                } else {
                    Piece::New(ch)
                },
            );
            i += 1;
        }
        let edit = Edit { from: taken.from, to: taken.to, with };
        let reg: Vec<Cell> = Vec::new();
        proof {
            assert(reg@ =~= Seq::<Cell>::empty());
            assert(edit@.with =~= spec_replace(t@, p, ch, n as int).edit->0.with);
        }
        let caret = rest(t, reg.as_slice(), &edit, taken.from);
        return changes(edit, None, normal(caret));
    }
    if caret + n > marks::line_end(t, caret) {
        stands(p)
    } else if ch == '\n' {
        changes(Edit { from: caret, to: caret + n, with: one('\n') }, None, normal(caret + 1))
    } else {
        let mut with = Vec::new();
        push_news(&mut with, ch, n);
        assert(with@ =~= spec_news(ch, n as int));
        changes(Edit { from: caret, to: caret + n, with }, None, normal(caret + n - 1))
    }
}

/// VI-12. A character typed in Replace mode.
pub(super) fn overtype(t: &[Cell], p: Place, ch: char) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
    ensures
        r@ == spec_overtype(t@, p, ch),
{
    let caret = p.caret;
    let to = if marks::ends(t, caret) {
        caret
    } else {
        caret + 1
    };
    changes(
        Edit { from: caret, to, with: one(ch) },
        None,
        Place { mode: Mode::Replace, ..normal(caret + 1) },
    )
}

/// VI-12. The six ways into Insert.
pub(super) fn enter(t: &[Cell], caret: usize, at: InsertAt) -> (r: Outcome)
    requires
        caret <= t@.len() <= TEXT_MAX,
    ensures
        r@ == spec_enter(t@, caret as int, at),
{
    match at {
        InsertAt::Caret => stands(insert(caret)),
        InsertAt::After => {
            let end = marks::line_end(t, caret);
            stands(
                insert(
                    if caret + 1 < end {
                        caret + 1
                    } else {
                        end
                    },
                ),
            )
        },
        InsertAt::FirstText => stands(insert(marks::first_text(t, caret))),
        InsertAt::LineEnd => stands(insert(marks::line_end(t, caret))),
        InsertAt::Below => {
            let end = marks::line_end(t, caret);
            changes(Edit { from: end, to: end, with: one('\n') }, None, insert(end + 1))
        },
        InsertAt::Above => {
            let start = marks::line_start(t, caret);
            changes(Edit { from: start, to: start, with: one('\n') }, None, insert(start))
        },
    }
}

} // verus!
