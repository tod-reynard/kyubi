// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a command does: the bodies behind [`apply`](super::apply)
//! (component 123, VI-6 to VI-14).
//!
//! Each function carries out the specification function of the same name.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;
use super::{
    Act, Again, COUNT_MAX, Cell, Command, Find, Goal, INDENTS_MAX, Mode, Motion, Object, Operator,
    Outcome, Place, REPEATS_MAX, Reach, Span, TEXT_MAX, Target, Then, edits, keys, marks,
};

verus! {

/// The smaller of two numbers.
fn least(a: usize, b: usize) -> (r: usize)
    ensures
        r == spec_min(a as int, b as int),
{
    if a < b {
        a
    } else {
        b
    }
}

/// A number as a count, at most the greatest.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is less than the greatest count, a `u32`, which the proof shows"
)]
fn short(n: usize) -> (r: u32)
    ensures
        r == spec_min(n as int, COUNT_MAX as int),
{
    if n < COUNT_MAX as usize {
        n as u32
    } else {
        COUNT_MAX
    }
}

/// VI-18. What `.` does once `c` was carried out at `place`.
pub(super) fn again(t: &[Cell], place: Place, c: Command) -> (r: Again)
    ensures
        r == spec_again(t@, place, c),
        r matches Again::Do(d) ==> d == c || (d.count matches Some(n) && 1 <= n <= COUNT_MAX),
{
    let visual = matches!(place.mode, Mode::Visual | Mode::VisualLine);
    if !visual {
        return match c.act {
            Act::Operate(Operator::Yank, _) => Again::Keep,
            Act::ReplaceWith(_) => match place.mode {
                Mode::Normal => Again::Do(c),
                _ => Again::Keep,
            },
            Act::Put { .. } => match place.mode {
                Mode::Insert => Again::Keep,
                _ => Again::Do(c),
            },
            Act::Operate(_, _) | Act::Join | Act::Insert(_) | Act::SwapCase => Again::Do(c),
            Act::Overtype => Again::Nothing,
            _ => Again::Keep,
        };
    }
    let caret = marks::within(t, place.caret);
    let anchor = marks::within(t, place.anchor);
    let s = marks::selected(t, place.mode, anchor, caret);
    let breaks = if anchor < caret {
        marks::times(t, '\n', anchor, caret)
    } else {
        marks::times(t, '\n', caret, anchor)
    };
    let before = short(breaks);
    let lines = if before < COUNT_MAX {
        before + 1
    } else {
        before
    };
    let long = s.to - s.from;
    let in_line = !s.lines && 1 <= long && long <= COUNT_MAX as usize && marks::times(
        t,
        '\n',
        s.from,
        s.to,
    ) == 0;
    match c.act {
        Act::Operate(Operator::Yank, _) => Again::Keep,
        Act::Operate(op, Target::Selection) => {
            let whole = s.lines || matches!(op, Operator::Indent | Operator::Outdent);
            if whole {
                Again::Do(Command { count: Some(lines), act: Act::Operate(op, Target::Lines), ..c })
            } else if in_line {
                Again::Do(
                    Command {
                        count: Some(short(long)),
                        act: Act::Operate(op, Target::Motion(Motion::Right)),
                        ..c
                    },
                )
            } else {
                Again::Nothing
            }
        },
        Act::ReplaceWith(_) => if in_line {
            Again::Do(Command { count: Some(short(long)), ..c })
        } else {
            Again::Nothing
        },
        Act::Join => Again::Do(Command { count: Some(lines), ..c }),
        Act::Put { .. } => Again::Nothing,
        _ => Again::Keep,
    }
}

/// A place and a reach in the specification's words.
spec fn spec_led(led: Option<(usize, Reach)>) -> Option<(int, Reach)> {
    match led {
        Some((to, reach)) => Some((to as int, reach)),
        None => None,
    }
}

/// VI-6. Where the column of a caret is in the line that starts at `start`.
fn column(t: &[Cell], start: usize, goal: Goal) -> (r: usize)
    requires
        start <= t@.len(),
    ensures
        r == spec_column(t@, start as int, goal),
        r <= t@.len(),
{
    let end = marks::line_end(t, start);
    match goal {
        Goal::Column(column) => if column < end - start {
            start + column
        } else {
            end
        },
        Goal::End => end,
    }
}

/// VI-6. `f`, `F`, `t` and `T`, and `;` and `,` after them.
fn find(t: &[Cell], at: usize, f: Find, n: usize, again: bool) -> (r: Option<usize>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r matches Some(j) ==> spec_find(t@, at as int, f, n as int, again) == Some(j as int),
        r is None ==> spec_find(t@, at as int, f, n as int, again) is None,
        r matches Some(j) ==> j <= t@.len(),
{
    let skip: usize = if again && f.till && n == 1 {
        2
    } else {
        1
    };
    let sign = marks::Sign::Char(f.ch);
    if f.back {
        if at < skip {
            return None;
        }
        match marks::prev(t, sign, at - skip, n) {
            Some(j) => if j < marks::line_start(t, at) {
                None
            } else if f.till {
                Some(j + 1)
            } else {
                Some(j)
            },
            None => None,
        }
    } else {
        match marks::next(t, sign, at + skip, n) {
            Some(j) => if j >= marks::line_end(t, at) {
                None
            } else if f.till {
                Some(j - 1)
            } else {
                Some(j)
            },
            None => None,
        }
    }
}

/// VI-6. `%`.
fn partner(t: &[Cell], at: usize) -> (r: Option<usize>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r matches Some(j) ==> spec_match(t@, at as int) == Some(j as int),
        r is None ==> spec_match(t@, at as int) is None,
        r matches Some(j) ==> j <= t@.len(),
{
    match marks::next(t, marks::Sign::Bracket, at, 1) {
        Some(j) => {
            if j >= marks::line_end(t, at) {
                return None;
            }
            match t[j].ch {
                ')' => marks::opens(t, '(', j),
                ']' => marks::opens(t, '[', j),
                '}' => marks::opens(t, '{', j),
                open => marks::closes(t, open, j + 1),
            }
        },
        None => None,
    }
}

/// VI-7. A character found behind the caret is taken, one before it is not.
fn found(place: Option<usize>, back: bool) -> (r: Option<(usize, Reach)>)
    ensures
        place matches Some(j) ==> spec_led(r) == spec_found(Some(j as int), back),
        place is None ==> spec_led(r) == spec_found(None, back),
        r matches Some((to, _)) ==> place == Some(to),
{
    match place {
        Some(j) => if back {
            Some((j, Reach::Before))
        } else {
            Some((j, Reach::Through))
        },
        None => None,
    }
}

/// VI-2. How often a command is carried out.
fn how_often(count: Option<u32>) -> (r: usize)
    ensures
        r == spec_count(count),
        1 <= r <= COUNT_MAX,
{
    match count {
        None | Some(0) => 1,
        Some(n) => if n < COUNT_MAX {
            n as usize
        } else {
            COUNT_MAX as usize
        },
    }
}

/// VI-6 and VI-7. Where a motion leads from `at`, and what an operator takes
/// of it.
fn motion(
    t: &[Cell],
    at: usize,
    goal: Goal,
    m: Motion,
    times: Option<u32>,
    last: Option<Find>,
    visual: bool,
) -> (r: Option<(usize, Reach)>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        spec_led(r) == spec_motion(t@, at as int, goal, m, times, last, visual),
        r matches Some((to, _)) ==> to <= t@.len(),
{
    let n = how_often(times);
    match m {
        Motion::Left => {
            let start = marks::line_start(t, at);
            let to = if n < at - start {
                at - n
            } else {
                start
            };
            Some((to, Reach::Before))
        },
        Motion::Right => Some((least(at + n, marks::line_end(t, at)), Reach::Before)),
        Motion::Down => if marks::line_end(t, at) < t.len() {
            Some((column(t, marks::below(t, at, n), goal), Reach::Lines))
        } else {
            None
        },
        Motion::Up => if marks::line_start(t, at) > 0 {
            Some((column(t, marks::above(t, at, n), goal), Reach::Lines))
        } else {
            None
        },
        Motion::LineStart => Some((marks::line_start(t, at), Reach::Before)),
        Motion::FirstText => Some((marks::rest_first(t, at), Reach::Before)),
        Motion::LineEnd => Some((marks::line_end(t, marks::below(t, at, n - 1)), Reach::Through)),
        Motion::TextStart => Some((marks::rest_first(t, marks::below(t, 0, n - 1)), Reach::Lines)),
        Motion::TextEnd => {
            let line = if times.is_none() {
                t.len()
            } else {
                marks::below(t, 0, n - 1)
            };
            Some((marks::rest_first(t, line), Reach::Lines))
        },
        Motion::Word { big } => if at >= t.len() || visual && at + 1 == t.len() {
            None
        } else {
            let to = marks::or(marks::next(t, marks::Sign::WordStart { big }, at + 1, n), t.len());
            Some((to, Reach::Before))
        },
        Motion::WordEnd { big } => {
            let to = match marks::next(t, marks::Sign::WordEnd { big }, at + 1, n) {
                Some(j) => j,
                None => marks::rest(t, t.len()),
            };
            Some((to, Reach::Through))
        },
        Motion::WordBack { big } => if at == 0 {
            None
        } else {
            Some(
                (
                    marks::or(marks::prev(t, marks::Sign::WordStart { big }, at - 1, n), 0),
                    Reach::Before,
                ),
            )
        },
        Motion::ParaNext => match marks::next(t, marks::Sign::ParaNext, at + 1, n) {
            Some(j) => Some((j, Reach::Before)),
            None => Some((marks::rest(t, t.len()), Reach::Through)),
        },
        Motion::ParaBack => if at == 0 {
            None
        } else {
            Some((marks::or(marks::prev(t, marks::Sign::ParaBack, at - 1, n), 0), Reach::Before))
        },
        Motion::Match => found(partner(t, at), false),
        Motion::Find(f) => found(find(t, at, f, n, false), f.back),
        Motion::FindAgain { back } => match last {
            Some(f) => {
                let back = f.back != back;
                found(find(t, at, Find { back, ..f }, n, true), back)
            },
            None => None,
        },
    }
}

/// VI-7. Where a motion leads under an operator.
fn motion_under(
    t: &[Cell],
    at: usize,
    op: Operator,
    goal: Goal,
    m: Motion,
    times: Option<u32>,
    last: Option<Find>,
) -> (r: Option<(usize, Reach)>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        spec_led(r) == spec_motion_under(t@, at as int, op, goal, m, times, last),
        r matches Some((to, _)) ==> to <= t@.len(),
{
    let n = how_often(times);
    let (to, reach) = motion(t, at, goal, m, times, last, false)?;
    match m {
        Motion::Word { big } => if keys::same(op, Operator::Change) && marks::kind(t, at, big)
            != 0 {
            let to = match marks::next(t, marks::Sign::WordEnd { big }, at, n) {
                Some(j) => j,
                None => marks::rest(t, t.len()),
            };
            Some((to, Reach::Through))
        } else {
            let word = if n == 1 {
                at
            } else {
                marks::or(marks::next(t, marks::Sign::WordStart { big }, at + 1, n - 1), t.len())
            };
            let end = marks::line_end(t, word);
            let most = if end < word + 1 {
                word + 1
            } else {
                end
            };
            Some((least(to, most), reach))
        },
        _ => Some((to, reach)),
    }
}

/// VI-7. What an operator takes from `at` to where a motion leads.
fn stretch(t: &[Cell], at: usize, op: Operator, to: usize, reach: &Reach) -> (r: Span)
    requires
        at <= t@.len() <= TEXT_MAX,
        to <= t@.len(),
    ensures
        r == spec_stretch(t@, at as int, op, to as int, *reach),
        r.from <= r.to <= t@.len(),
{
    let (a, b) = if at < to {
        (at, to)
    } else {
        (to, at)
    };
    let whole = a <= marks::first_text(t, a);
    let end = marks::line_end(t, a);
    let (taken, lines) = match reach {
        Reach::Lines => (b, true),
        Reach::Through => if marks::ends(t, b) {
            (b, false)
        } else {
            (b + 1, false)
        },
        Reach::Before => if b > end && marks::starts(t, b) {
            (b - 1, whole)
        } else {
            (b, false)
        },
    };
    let lines = lines || keys::same(op, Operator::Delete) && whole && taken > end && marks::ends(
        t,
        marks::or(marks::next(t, marks::Sign::Text, taken, 1), t.len()),
    );
    if lines {
        let from = marks::line_start(t, a);
        let to = marks::line_end(t, taken);
        Span { from, to, lines: true }
    } else {
        Span { from: a, to: taken, lines: false }
    }
}

/// VI-8. `i w` and `a w`.
fn word_object(t: &[Cell], at: usize, big: bool, around: bool) -> (r: Option<Span>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r == spec_word_object(t@, at as int, big, around),
        r matches Some(s) ==> s.from <= s.to <= t@.len(),
{
    let edge = marks::Sign::Edge { big };
    if marks::ends(t, at) {
        return if around {
            None
        } else {
            Some(Span { from: at, to: at, lines: false })
        };
    }
    let from = marks::or(marks::prev(t, edge, at, 1), 0);
    let to = marks::or(marks::next(t, edge, at + 1, 1), t.len());
    if !around {
        return Some(Span { from, to, lines: false });
    }
    let blanks = marks::kind(t, at, big) == 0;
    if blanks && marks::ends(t, to) {
        return None;
    }
    if blanks || marks::blank(t, to) {
        let to = marks::or(marks::next(t, edge, to + 1, 1), t.len());
        return Some(Span { from, to, lines: false });
    }
    if from > 0 && marks::blank(t, from - 1) {
        let before = marks::or(marks::prev(t, edge, from - 1, 1), 0);
        if !marks::starts(t, before) {
            return Some(Span { from: before, to, lines: false });
        }
    }
    Some(Span { from, to, lines: false })
}

/// VI-8. A quotation.
fn quote_object(t: &[Cell], at: usize, quote: char, around: bool) -> (r: Option<Span>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r == spec_object(t@, at as int, Object::Quote(quote), around),
        r matches Some(s) ==> s.from <= s.to <= t@.len(),
{
    let start = marks::line_start(t, at);
    let b = marks::quote_end(t, quote, start, at)?;
    if b >= marks::line_end(t, at) {
        return None;
    }
    let a = marks::or(marks::prev(t, marks::Sign::Char(quote), b - 1, 1), 0);
    if !around {
        Some(Span { from: a + 1, to: b, lines: false })
    } else if marks::blank(t, b + 1) {
        let to = marks::or(marks::next(t, marks::Sign::Text, b + 1, 1), t.len());
        Some(Span { from: a, to, lines: false })
    } else {
        let from = marks::or(marks::prev(t, marks::Sign::BehindText, a, 1), 0);
        Some(Span { from, to: b + 1, lines: false })
    }
}

/// VI-8. What a bracket and its partner hold.
fn bracket_object(t: &[Cell], at: usize, open: char, around: bool) -> (r: Option<Span>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r == spec_object(t@, at as int, Object::Bracket(open), around),
        r matches Some(s) ==> s.from <= s.to <= t@.len(),
{
    if marks::closer(open) == open {
        return None;
    }
    let a = if at < t.len() && t[at].ch == open {
        at
    } else {
        match marks::opens(t, open, at) {
            Some(a) => a,
            None => {
                return None;
            },
        }
    };
    match marks::closes(t, open, a + 1) {
        Some(b) => if around {
            Some(Span { from: a, to: b + 1, lines: false })
        } else {
            Some(Span { from: a + 1, to: b, lines: false })
        },
        None => None,
    }
}

/// VI-8. What an object names at `at`.
fn named(t: &[Cell], at: usize, object: Object, around: bool) -> (r: Option<Span>)
    requires
        at <= t@.len() <= TEXT_MAX,
    ensures
        r == spec_object(t@, at as int, object, around),
        r matches Some(s) ==> s.from <= s.to <= t@.len(),
{
    match object {
        Object::Word { big } => word_object(t, at, big, around),
        Object::Quote(quote) => quote_object(t, at, quote, around),
        Object::Bracket(open) => bracket_object(t, at, open, around),
    }
}

// ---------------------------------------------------------------------
// Commands (VI-6 to VI-14)
// ---------------------------------------------------------------------
/// VI-6. A motion moves the caret.
fn moved(t: &[Cell], p: Place, goal: Goal, m: Motion, times: Option<u32>, last: Option<Find>) -> (r:
    Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
    ensures
        r@ == spec_move(t@, p, goal, m, times, last),
{
    let visual = matches!(p.mode, Mode::Visual | Mode::VisualLine);
    let Some((to, _)) = motion(t, p.caret, goal, m, times, last, visual) else {
        return edits::stands(p);
    };
    let caret = if visual {
        to
    } else {
        marks::rest(t, to)
    };
    if caret == p.caret && matches!(m, Motion::Left | Motion::Right) {
        return edits::stands(p);
    }
    let goal = match m {
        Motion::Up | Motion::Down => Some(goal),
        Motion::LineEnd => Some(Goal::End),
        _ => None,
    };
    edits::stands(Place { mode: p.mode, caret, anchor: p.anchor, goal })
}

/// The column that `j` and `k` keep, or that of the caret.
fn kept(t: &[Cell], p: Place) -> (r: Goal)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
    ensures
        r == match p.goal {
            Some(goal) => goal,
            None => Goal::Column((p.caret - spec_line_start(t@, p.caret as int)) as usize),
        },
{
    match p.goal {
        Some(goal) => goal,
        None => Goal::Column(p.caret - marks::line_start(t, p.caret)),
    }
}

/// VI-9. An operator over what it is to act on.
fn operates(
    t: &[Cell],
    p: Place,
    op: Operator,
    target: Target,
    times: Option<u32>,
    last: Option<Find>,
) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
        p.anchor <= t@.len(),
    ensures
        forall|c: Command, reg: Seq<Cell>, reg_lines: bool|
            c.act == Act::Operate(op, target) && c.count == times ==> r@ == #[trigger] spec_carry(
                t@,
                p,
                c,
                last,
                reg,
                reg_lines,
            ),
{
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_move);
    hide(spec_motion_under);
    hide(spec_stretch);
    hide(spec_object);
    hide(spec_selected);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_rest);
    hide(spec_first_text);
    hide(spec_below);
    hide(spec_times);
    let n = how_often(times);
    let caret = p.caret;
    match target {
        Target::Motion(motion) => match motion_under(
            t,
            caret,
            op,
            kept(t, p),
            motion,
            times,
            last,
        ) {
            Some((to, reach)) => {
                let taken = stretch(t, caret, op, to, &reach);
                edits::operate(t, op, taken, least(caret, to), 1)
            },
            None => edits::stands(p),
        },
        Target::Lines => {
            let from = marks::line_start(t, caret);
            let to = marks::line_end(t, marks::below(t, caret, n - 1));
            let land = if keys::same(op, Operator::Yank) {
                caret
            } else {
                marks::first_text(t, caret)
            };
            edits::operate(t, op, Span { from, to, lines: true }, land, 1)
        },
        Target::Object { object, around } => match named(t, caret, object, around) {
            Some(taken) => edits::operate(t, op, taken, taken.from, 1),
            None => edits::stands(p),
        },
        Target::Selection => {
            let taken = marks::selected(t, p.mode, p.anchor, caret);
            edits::operate(t, op, taken, taken.from, least(n, INDENTS_MAX))
        },
    }
}

/// VI-16. `v` and `V`.
fn selects(t: &[Cell], p: Place, lines: bool) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
    ensures
        forall|c: Command, last: Option<Find>, reg: Seq<Cell>, reg_lines: bool|
            c.act == (Act::Visual { lines }) ==> r@ == #[trigger] spec_carry(
                t@,
                p,
                c,
                last,
                reg,
                reg_lines,
            ),
{
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_move);
    hide(spec_motion_under);
    hide(spec_stretch);
    hide(spec_object);
    hide(spec_selected);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_rest);
    hide(spec_first_text);
    hide(spec_below);
    hide(spec_times);
    let mode = if lines {
        Mode::VisualLine
    } else {
        Mode::Visual
    };
    match (p.mode, lines) {
        (Mode::Visual, false) | (Mode::VisualLine, true) => edits::stands(
            edits::normal(marks::rest(t, p.caret)),
        ),
        (Mode::Visual | Mode::VisualLine, _) => edits::stands(Place { mode, ..p }),
        _ => edits::stands(Place { mode, anchor: p.caret, ..p }),
    }
}

/// VI-3. `escape` with nothing pending.
fn escape(t: &[Cell], p: Place) -> (r: Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
    ensures
        forall|c: Command, last: Option<Find>, reg: Seq<Cell>, reg_lines: bool|
            c.act == Act::Escape ==> r@ == #[trigger] spec_carry(t@, p, c, last, reg, reg_lines),
{
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_move);
    hide(spec_motion_under);
    hide(spec_stretch);
    hide(spec_object);
    hide(spec_selected);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_rest);
    hide(spec_first_text);
    hide(spec_below);
    hide(spec_times);
    match p.mode {
        Mode::Normal => edits::hands(p, Then::Leave),
        Mode::Insert | Mode::Replace => {
            let start = marks::line_start(t, p.caret);
            edits::stands(
                edits::normal(
                    if p.caret > start {
                        p.caret - 1
                    } else {
                        start
                    },
                ),
            )
        },
        _ => edits::stands(edits::normal(marks::rest(t, p.caret))),
    }
}

/// VI-23. How many lines a count of `left` leads over the first line.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is less than the most repeats, a `u32`, which the proof shows"
)]
fn over(left: usize) -> (r: u32)
    ensures
        r == spec_min(left as int, REPEATS_MAX as int),
{
    if left < REPEATS_MAX as usize {
        left as u32
    } else {
        REPEATS_MAX
    }
}

/// VI-9 to VI-12. What a command does to a text that may be changed.
fn carry(t: &[Cell], p: Place, c: Command, last: Option<Find>, reg: &[Cell], reg_lines: bool) -> (r:
    Outcome)
    requires
        p.caret <= t@.len() <= TEXT_MAX,
        p.anchor <= t@.len(),
    ensures
        r@ == spec_carry(t@, p, c, last, reg@, reg_lines),
{
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_move);
    hide(spec_motion_under);
    hide(spec_stretch);
    hide(spec_object);
    hide(spec_selected);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_rest);
    hide(spec_first_text);
    hide(spec_below);
    hide(spec_times);
    let n = how_often(c.count);
    let caret = p.caret;
    let visual = matches!(p.mode, Mode::Visual | Mode::VisualLine);
    match c.act {
        Act::Move(motion) => {
            let up = matches!((motion, p.mode), (Motion::Up, Mode::Normal));
            let went = moved(t, p, kept(t, p), motion, c.count, last);
            if up {
                let above = marks::times(t, '\n', 0, caret);
                if above < n {
                    return Outcome { then: Then::Above { rows: over(n - above) }, ..went };
                }
            }
            went
        },
        Act::Operate(op, target) => operates(t, p, op, target, c.count, last),
        Act::Select { object, around } => match named(t, caret, object, around) {
            Some(taken) => if taken.from < taken.to {
                edits::stands(
                    Place {
                        mode: Mode::Visual,
                        caret: taken.to - 1,
                        anchor: taken.from,
                        goal: None,
                    },
                )
            } else {
                edits::stands(p)
            },
            None => edits::stands(p),
        },
        Act::Put { before } => edits::put(t, p, reg, reg_lines, before, n),
        Act::Insert(at) => edits::enter(t, caret, at),
        Act::ReplaceWith(ch) => if matches!(p.mode, Mode::Replace) {
            edits::overtype(t, p, ch)
        } else {
            edits::replace(t, p, ch, n)
        },
        Act::SwapCase => {
            let to = least(caret + n, marks::line_end(t, caret));
            edits::operate(t, Operator::Swap, Span { from: caret, to, lines: false }, to, 1)
        },
        Act::Join => if visual {
            let (first, last) = if p.anchor < caret {
                (p.anchor, caret)
            } else {
                (caret, p.anchor)
            };
            edits::join(t, p, first, marks::times(t, '\n', first, last))
        } else {
            edits::join(t, p, caret, n - 1)
        },
        Act::Visual { lines } => selects(t, p, lines),
        Act::SwapEnds => if visual {
            edits::stands(Place { mode: p.mode, caret: p.anchor, anchor: caret, goal: None })
        } else {
            edits::stands(p)
        },
        Act::Overtype => edits::stands(Place { mode: Mode::Replace, ..edits::normal(caret) }),
        Act::Escape => escape(t, p),
        Act::Undo => edits::hands(p, Then::Undo),
        Act::Redo => edits::hands(p, Then::Redo),
        Act::Repeat => edits::hands(p, Then::Repeat),
        Act::Send => edits::hands(p, Then::Send),
        Act::Palette => edits::hands(p, Then::Palette),
        Act::Search => edits::hands(p, Then::Search),
    }
}

/// VI-13. A place as this text can have it.
fn seen(t: &[Cell], place: Place) -> (r: Place)
    ensures
        r == spec_seen(t@, place),
        r.caret <= t@.len(),
        r.anchor <= t@.len(),
{
    let caret = marks::within(t, place.caret);
    let anchor = marks::within(t, place.anchor);
    let caret = if matches!(place.mode, Mode::Normal) {
        marks::rest(t, caret)
    } else {
        caret
    };
    Place { mode: place.mode, caret, anchor, goal: place.goal }
}

/// VI-23. The place for keys that come from above the text.
pub(super) fn from_above(t: &[Cell], place: Place) -> (r: Place)
    ensures
        r == spec_from_above(t@, place),
        r.mode == Mode::Normal,
        r.goal is None,
        r.caret <= t@.len(),
        forall|k: int| 0 <= k < r.caret ==> (#[trigger] t@[k]).ch != '\n',
        place.caret < t@.len() && (forall|k: int|
            0 <= k <= place.caret ==> (#[trigger] t@[k]).ch != '\n') ==> r.caret == place.caret,
        (exists|k: int| 0 <= k < place.caret && k < t@.len() && (#[trigger] t@[k]).ch == '\n')
            ==> r.caret == 0,
{
    let caret = marks::within(t, place.caret);
    proof {
        super::props::lemma_breaks_above(t@, caret as int);
    }
    if marks::times(t, '\n', 0, caret) == 0 {
        edits::normal(marks::rest(t, caret))
    } else {
        edits::normal(marks::rest(t, 0))
    }
}

/// VI-9 to VI-14. What a command does.
pub(super) fn apply(
    t: &[Cell],
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: &[Cell],
    reg_lines: bool,
    read_only: bool,
) -> (r: Outcome)
    ensures
        r@ == spec_apply(t@, place, c, last, reg@, reg_lines, read_only),
        read_only ==> r.edit is None,
        read_only && place.mode != Mode::Insert && place.mode != Mode::Replace ==> r.place.mode
            != Mode::Insert && r.place.mode != Mode::Replace,
        read_only ==> !(r.then is Undo) && !(r.then is Redo) && !(r.then is Repeat) && !(
        r.then is Send),
{
    hide(spec_carry);
    let p = seen(t, place);
    if t.len() > TEXT_MAX {
        return edits::stands(p);
    }
    let done = carry(t, p, c, last, reg, reg_lines);
    if read_only && (done.edit.is_some() || matches!(done.place.mode, Mode::Insert | Mode::Replace)
        || matches!(done.then, Then::Undo | Then::Redo | Then::Repeat | Then::Send)) {
        edits::stands(p)
    } else {
        done
    }
}

} // verus!
