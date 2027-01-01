// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the rules of Vim keys come to: statements about every text, place and
//! command that do not follow the rules' own words (component 123, the second
//! statements beside the examples of `cases`).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;

verus! {

/// VI-3. At most two presses of `escape` lead from any mode and any pending
/// keys to Normal with nothing pending: the first drops the pending keys or
/// is the command, and the command always ends in Normal.
pub proof fn lemma_vi3_two_escapes_lead_to_normal(
    t: Seq<Cell>,
    place: Place,
    p: Pending,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    requires
        t.len() <= TEXT_MAX,
    ensures
        ({
            let escape = Command { count: None, register: None, act: Act::Escape };
            let first = spec_press(p, place.mode, Key::Escape);
            &&& first == Press::Do(escape) || first == Press::Cancel && spec_press(
                spec_no_keys(),
                place.mode,
                Key::Escape,
            ) == Press::Do(escape)
            &&& spec_apply(t, place, escape, last, reg, reg_lines, read_only).place.mode
                == Mode::Normal
        }),
{
    hide(spec_move);
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_motion_under);
}

/// Marked places counted from the first one on.
proof fn lemma_marks_first(t: Seq<Cell>, m: Mark, from: int, to: int)
    requires
        from < to,
    ensures
        spec_marks(t, m, from, to) == spec_marks(t, m, from + 1, to) + if spec_marked(t, m, from) {
            1int
        } else {
            0int
        },
    decreases to - from,
{
    reveal_with_fuel(spec_marks, 2);
    if from + 1 < to {
        lemma_marks_first(t, m, from, to - 1);
    }
}

/// A number of marked places is no less than none.
proof fn lemma_marks_some(t: Seq<Cell>, m: Mark, from: int, to: int)
    ensures
        spec_marks(t, m, from, to) >= 0,
    decreases to - from,
{
    if from < to {
        lemma_marks_some(t, m, from, to - 1);
    }
}

/// The first half of [`lemma_vi5_the_nth_marked_place`].
proof fn lemma_next(t: Seq<Cell>, m: Mark, from: int, n: int, j: int)
    requires
        0 <= from <= t.len() + 1,
        n >= 1,
    ensures
        spec_next(t, m, from, n) == Some(j) <==> {
            &&& from <= j <= t.len()
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, from, j) == n - 1
        },
        spec_next(t, m, from, n) is None <==> spec_marks(t, m, from, t.len() as int + 1) < n,
    decreases t.len() + 1 - from,
{
    let end = t.len() as int + 1;
    if from < end {
        lemma_marks_first(t, m, from, end);
        lemma_marks_some(t, m, from + 1, end);
        if from < j {
            lemma_marks_first(t, m, from, j);
            lemma_marks_some(t, m, from + 1, j);
        }
        lemma_next(t, m, from + 1, n, j);
        if n > 1 {
            lemma_next(t, m, from + 1, n - 1, j);
        }
    }
}

/// The second half of [`lemma_vi5_the_nth_marked_place`].
proof fn lemma_prev(t: Seq<Cell>, m: Mark, from: int, n: int, j: int)
    requires
        -1 <= from <= t.len(),
        n >= 1,
    ensures
        spec_prev(t, m, from, n) == Some(j) <==> {
            &&& 0 <= j <= from
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, j + 1, from + 1) == n - 1
        },
        spec_prev(t, m, from, n) is None <==> spec_marks(t, m, 0, from + 1) < n,
    decreases from + 1,
{
    if 0 <= from {
        lemma_marks_some(t, m, 0, from);
        lemma_marks_some(t, m, j + 1, from);
        lemma_prev(t, m, from - 1, n, j);
        if n > 1 {
            lemma_prev(t, m, from - 1, n - 1, j);
        }
    }
}

/// Where no place is marked between two, none is marked there.
proof fn lemma_marks_none(t: Seq<Cell>, m: Mark, from: int, to: int)
    ensures
        spec_marks(t, m, from, to) == 0 <==> forall|k: int|
            from <= k < to ==> !#[trigger] spec_marked(t, m, k),
    decreases to - from,
{
    if from < to {
        lemma_marks_none(t, m, from, to - 1);
        lemma_marks_some(t, m, from, to - 1);
        if spec_marks(t, m, from, to) == 0 {
            assert forall|k: int| from <= k < to implies !#[trigger] spec_marked(t, m, k) by {
                if k < to - 1 {
                }
            }
        }
    }
}

/// VI-5. The first marked place on from another.
pub(super) proof fn lemma_first_on(t: Seq<Cell>, m: Mark, from: int)
    requires
        0 <= from <= t.len(),
    ensures
        match spec_next(t, m, from, 1) {
            Some(j) => {
                &&& from <= j <= t.len()
                &&& spec_marked(t, m, j)
                &&& forall|k: int| from <= k < j ==> !#[trigger] spec_marked(t, m, k)
            },
            None => forall|k: int| from <= k <= t.len() ==> !#[trigger] spec_marked(t, m, k),
        },
{
    let found = spec_next(t, m, from, 1);
    lemma_next(t, m, from, 1, spec_or(found, 0));
    match found {
        Some(j) => lemma_marks_none(t, m, from, j),
        None => {
            lemma_marks_none(t, m, from, t.len() as int + 1);
            lemma_marks_some(t, m, from, t.len() as int + 1);
        },
    }
}

/// VI-5. The first marked place back from another.
pub(super) proof fn lemma_first_back(t: Seq<Cell>, m: Mark, from: int)
    requires
        0 <= from <= t.len(),
    ensures
        match spec_prev(t, m, from, 1) {
            Some(j) => {
                &&& 0 <= j <= from
                &&& spec_marked(t, m, j)
                &&& forall|k: int| j < k <= from ==> !#[trigger] spec_marked(t, m, k)
            },
            None => forall|k: int| 0 <= k <= from ==> !#[trigger] spec_marked(t, m, k),
        },
{
    let found = spec_prev(t, m, from, 1);
    lemma_prev(t, m, from, 1, spec_or(found, 0));
    match found {
        Some(j) => lemma_marks_none(t, m, j + 1, from + 1),
        None => {
            lemma_marks_none(t, m, 0, from + 1);
            lemma_marks_some(t, m, 0, from + 1);
        },
    }
}

/// VI-5. The n-th marked place on from `from` is the marked one with `n - 1`
/// marked ones from `from` up to it, and there is none exactly when fewer
/// than `n` are marked there; the same the other way.
pub proof fn lemma_vi5_the_nth_marked_place(t: Seq<Cell>, m: Mark, from: int, n: int, j: int)
    requires
        0 <= from <= t.len(),
        n >= 1,
    ensures
        spec_next(t, m, from, n) == Some(j) <==> {
            &&& from <= j <= t.len()
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, from, j) == n - 1
        },
        spec_next(t, m, from, n) is None <==> spec_marks(t, m, from, t.len() as int + 1) < n,
        spec_prev(t, m, from, n) == Some(j) <==> {
            &&& 0 <= j <= from
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, j + 1, from + 1) == n - 1
        },
        spec_prev(t, m, from, n) is None <==> spec_marks(t, m, 0, from + 1) < n,
{
    lemma_next(t, m, from, n, j);
    lemma_prev(t, m, from, n, j);
}

/// VI-5. A line is what stands between two breaks: it begins at the text's
/// start or behind a break, ends at a break or the text's end, and holds
/// none. Its text begins behind the blanks it begins with, and a caret rests
/// on one of its characters unless it has none.
pub proof fn lemma_vi5_a_line(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        ({
            let start = spec_line_start(t, i);
            let end = spec_line_end(t, i);
            let text = spec_first_text(t, i);
            let rest = spec_rest(t, i);
            &&& 0 <= start <= i <= end <= t.len()
            &&& start == 0 || t[start - 1].ch == '\n'
            &&& end == t.len() || t[end].ch == '\n'
            &&& forall|k: int| start <= k < end ==> (#[trigger] t[k]).ch != '\n'
            &&& start <= text <= end
            &&& forall|k: int| start <= k < text ==> (#[trigger] t[k]).class == 0
            &&& text == end || t[text].class != 0
            &&& start <= rest <= i
            &&& i < end ==> rest == i
            &&& i == end && start < end ==> rest == end - 1
        }),
{
    let start = spec_line_start(t, i);
    let end = spec_line_end(t, i);
    lemma_first_back(t, Mark::LineStart, i);
    lemma_first_on(t, Mark::LineEnd, i);
    assert(spec_marked(t, Mark::LineStart, 0));
    assert(spec_marked(t, Mark::LineEnd, t.len() as int));
    assert forall|k: int| start <= k < end implies (#[trigger] t[k]).ch != '\n' by {
        if k < i {
            assert(!spec_marked(t, Mark::LineStart, k + 1));
        } else {
            assert(!spec_marked(t, Mark::LineEnd, k));
        }
    }
    lemma_first_on(t, Mark::Text, start);
    let text = spec_first_text(t, i);
    assert(spec_marked(t, Mark::Text, end));
    assert forall|k: int| start <= k < text implies (#[trigger] t[k]).class == 0 by {
        assert(!spec_marked(t, Mark::Text, k));
    }
}

/// VI-5. The text of a line is in it, and a caret rests there.
pub(super) proof fn lemma_rest_first(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        0 <= spec_rest_first(t, i) <= spec_line_end(t, i) <= t.len(),
{
    lemma_vi5_a_line(t, i);
}

/// VI-5. The line `n` below another begins behind that one's end.
pub(super) proof fn lemma_below(t: Seq<Cell>, i: int, n: int)
    requires
        0 <= i <= t.len(),
    ensures
        0 <= spec_line_start(t, i) <= spec_below(t, i, n) <= t.len(),
        spec_starts(t, spec_below(t, i, n)),
        n > 0 && spec_line_end(t, i) < t.len() ==> spec_below(t, i, n) > spec_line_end(t, i),
        n <= 0 ==> spec_below(t, i, n) == spec_line_start(t, i),
        spec_line_end(t, spec_below(t, i, n)) >= spec_line_end(t, i),
{
    hide(spec_next);
    hide(spec_prev);
    let end = spec_line_end(t, i);
    let below = spec_below(t, i, n);
    lemma_vi5_a_line(t, i);
    lemma_first_back(t, Mark::LineStart, t.len() as int);
    lemma_first_back(t, Mark::LineStart, i);
    assert(spec_marked(t, Mark::LineStart, 0));
    if end < t.len() {
        assert(spec_marked(t, Mark::LineStart, end + 1));
    }
    if n > 0 {
        let found = spec_next(t, Mark::LineStart, i + 1, n);
        lemma_next(t, Mark::LineStart, i + 1, n, spec_or(found, 0));
    }
    assert(spec_marked(t, Mark::LineStart, below));
    lemma_first_on(t, Mark::LineEnd, below);
    assert(spec_marked(t, Mark::LineEnd, t.len() as int));
}

/// VI-5. The line `n` above another ends before that one begins.
pub(super) proof fn lemma_above(t: Seq<Cell>, i: int, n: int)
    requires
        0 <= i <= t.len(),
        n > 0,
        spec_line_start(t, i) > 0,
    ensures
        0 <= spec_above(t, i, n) <= spec_line_end(t, spec_above(t, i, n)) < spec_line_start(t, i),
{
    hide(spec_next);
    hide(spec_prev);
    let start = spec_line_start(t, i);
    let above = spec_above(t, i, n);
    let found = spec_prev(t, Mark::LineStart, i, n + 1);
    lemma_prev(t, Mark::LineStart, i, n + 1, spec_or(found, 0));
    lemma_vi5_a_line(t, i);
    lemma_first_back(t, Mark::LineStart, i);
    if above >= start {
        assert(found is Some);
        lemma_marks_none(t, Mark::LineStart, above + 1, i + 1);
    }
    lemma_first_on(t, Mark::LineEnd, above);
    assert(spec_marked(t, Mark::LineEnd, start - 1));
}

/// VI-6. The partner of a bracket is in the text.
proof fn lemma_partner(t: Seq<Cell>, at: int)
    requires
        0 <= at <= t.len(),
    ensures
        spec_match(t, at) matches Some(to) ==> 0 <= to <= t.len(),
{
    hide(spec_next);
    hide(spec_prev);
    hide(spec_times);
    lemma_first_on(t, Mark::Bracket, at);
    lemma_vi5_a_line(t, at);
    if let Some(j) = spec_next(t, Mark::Bracket, at, 1) {
        if j < t.len() {
            let to = spec_or(spec_match(t, at), 0);
            lemma_prev(t, Mark::Opens { open: '(', to: j }, j - 1, 1, to);
            lemma_prev(t, Mark::Opens { open: '[', to: j }, j - 1, 1, to);
            lemma_prev(t, Mark::Opens { open: '{', to: j }, j - 1, 1, to);
            lemma_next(t, Mark::Closes { open: t[j].ch, from: j + 1 }, j + 1, 1, to);
        }
    }
}

/// VI-6. A character that is found is on the line, on the side it was looked
/// for.
proof fn lemma_found(t: Seq<Cell>, at: int, f: Find, n: int, again: bool)
    requires
        0 <= at <= t.len(),
        n >= 1,
    ensures
        spec_find(t, at, f, n, again) matches Some(to) ==> {
            let found = if !f.till {
                to
            } else if f.back {
                to - 1
            } else {
                to + 1
            };
            &&& 0 <= to <= t.len()
            &&& spec_line_start(t, at) <= found < spec_line_end(t, at) && t[found].ch == f.ch
            &&& if f.back {
                found < at && to <= at
            } else {
                found > at && to >= at
            }
        },
{
    hide(spec_next);
    hide(spec_prev);
    let skip = if again && f.till && n == 1 {
        2int
    } else {
        1int
    };
    lemma_vi5_a_line(t, at);
    let m = Mark::Char(f.ch);
    if f.back {
        if at - skip >= -1 {
            lemma_prev(t, m, at - skip, n, spec_or(spec_prev(t, m, at - skip, n), 0));
        } else {
            reveal_with_fuel(spec_prev, 1);
        }
    } else {
        if at + skip <= t.len() + 1 {
            lemma_next(t, m, at + skip, n, spec_or(spec_next(t, m, at + skip, n), 0));
        } else {
            reveal_with_fuel(spec_next, 1);
        }
    }
}

/// VI-6. A motion leads to a place in the text, on the side its key says:
/// `h`, `l`, `0`, `f`, `F`, `t` and `T` stay in the line, `j` and `k` leave
/// it, and `w`, `b` and `{` never stay where they are.
pub proof fn lemma_vi6_where_a_motion_can_lead(
    t: Seq<Cell>,
    at: int,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
    visual: bool,
)
    requires
        0 <= at <= t.len(),
    ensures
        spec_motion(t, at, goal, m, count, last, visual) matches Some((to, _)) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& 0 <= to <= t.len()
            &&& match m {
                Motion::Left | Motion::LineStart => start <= to <= at,
                Motion::Right => at <= to <= end,
                Motion::Down => to > end,
                Motion::Up => to < start,
                Motion::LineEnd => to >= end && (to == t.len() || t[to].ch == '\n'),
                Motion::Word { .. } => to > at,
                Motion::WordBack { .. } | Motion::ParaBack => to < at,
                Motion::Find(f) => {
                    let found = if !f.till {
                        to
                    } else if f.back {
                        to - 1
                    } else {
                        to + 1
                    };
                    &&& start <= found < end && t[found].ch == f.ch
                    &&& if f.back {
                        found < at && to <= at
                    } else {
                        found > at && to >= at
                    }
                },
                _ => true,
            }
        },
{
    hide(spec_next);
    hide(spec_prev);
    hide(spec_marks);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_below);
    hide(spec_above);
    hide(spec_rest_first);
    let n = spec_count(count);
    let end = t.len() as int;
    lemma_vi5_a_line(t, at);
    lemma_rest_first(t, at);
    lemma_rest_first(t, end);
    lemma_below(t, 0, n - 1);
    lemma_rest_first(t, spec_below(t, 0, n - 1));
    match m {
        Motion::Down => {
            lemma_below(t, at, n);
            lemma_vi5_a_line(t, spec_below(t, at, n));
        },
        Motion::Up => if spec_line_start(t, at) > 0 {
            lemma_above(t, at, n);
        },
        Motion::LineEnd => {
            lemma_below(t, at, n - 1);
            lemma_vi5_a_line(t, spec_below(t, at, n - 1));
        },
        Motion::Word { big } => {
            lemma_next(
                t,
                Mark::WordStart { big },
                at + 1,
                n,
                spec_or(spec_next(t, Mark::WordStart { big }, at + 1, n), 0),
            );
        },
        Motion::WordEnd { big } => {
            lemma_next(
                t,
                Mark::WordEnd { big },
                at + 1,
                n,
                spec_or(spec_next(t, Mark::WordEnd { big }, at + 1, n), 0),
            );
        },
        Motion::WordBack { big } => {
            lemma_prev(
                t,
                Mark::WordStart { big },
                at - 1,
                n,
                spec_or(spec_prev(t, Mark::WordStart { big }, at - 1, n), 0),
            );
        },
        Motion::ParaNext => {
            lemma_next(
                t,
                Mark::ParaNext,
                at + 1,
                n,
                spec_or(spec_next(t, Mark::ParaNext, at + 1, n), 0),
            );
        },
        Motion::ParaBack => {
            lemma_prev(
                t,
                Mark::ParaBack,
                at - 1,
                n,
                spec_or(spec_prev(t, Mark::ParaBack, at - 1, n), 0),
            );
        },
        Motion::Match => lemma_partner(t, at),
        Motion::Find(f) => lemma_found(t, at, f, n, false),
        Motion::FindAgain { back } => match last {
            Some(f) => lemma_found(t, at, Find { back: f.back != back, ..f }, n, true),
            None => {},
        },
        _ => {},
    }
}

/// Between two edges the characters are of one kind.
proof fn lemma_one_kind(t: Seq<Cell>, big: bool, from: int, to: int)
    requires
        forall|k: int| from < k < to ==> !#[trigger] spec_marked(t, Mark::Edge { big }, k),
    ensures
        forall|k: int|
            from <= k < to ==> #[trigger] spec_kind(t, k, big) == spec_kind(t, from, big),
    decreases to - from,
{
    if from + 1 < to {
        lemma_one_kind(t, big, from, to - 1);
        assert(!spec_marked(t, Mark::Edge { big }, to - 1));
        assert(spec_kind(t, to - 2, big) == spec_kind(t, from, big));
    }
}

/// VI-8. `i w` and `a w`.
proof fn lemma_word_object(t: Seq<Cell>, at: int, big: bool, around: bool)
    requires
        0 <= at <= t.len() <= usize::MAX,
    ensures
        spec_word_object(t, at, big, around) matches Some(s) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& !s.lines
            &&& around ==> s.from < s.to
            &&& start <= s.from <= at <= s.to <= end <= t.len()
            &&& at < end ==> at < s.to
            &&& !around ==> forall|k: int|
                s.from <= k < s.to ==> #[trigger] spec_kind(t, k, big) == spec_kind(t, at, big)
        },
{
    hide(spec_next);
    hide(spec_prev);
    hide(spec_kind);
    let edge = Mark::Edge { big };
    let start = spec_line_start(t, at);
    let end = spec_line_end(t, at);
    lemma_vi5_a_line(t, at);
    if !spec_ends(t, at) {
        assert(at < end);
        assert(spec_marked(t, edge, start));
        assert(spec_marked(t, edge, end));
        lemma_first_back(t, edge, at);
        lemma_first_on(t, edge, at + 1);
        let from = spec_or(spec_prev(t, edge, at, 1), 0);
        let to = spec_or(spec_next(t, edge, at + 1, 1), t.len() as int);
        assert(start <= from <= at < to <= end);
        lemma_one_kind(t, big, from, to);
        assert(spec_kind(t, at, big) == spec_kind(t, from, big));
        if to < end {
            lemma_first_on(t, edge, to + 1);
        }
        if from > start {
            lemma_first_back(t, edge, from - 1);
        }
    }
}

/// A character that is counted is there.
proof fn lemma_times_some(t: Seq<Cell>, ch: char, from: int, to: int)
    requires
        0 <= from,
        spec_times(t, ch, from, to) > 0,
    ensures
        exists|k: int| from <= k < to && k < t.len() && (#[trigger] t[k]).ch == ch,
    decreases to - from,
{
    if from < to {
        if to <= t.len() && t[to - 1].ch == ch {
        } else {
            lemma_times_some(t, ch, from, to - 1);
        }
    }
}

/// A count is the sum of two counts.
proof fn lemma_times_split(t: Seq<Cell>, ch: char, from: int, mid: int, to: int)
    requires
        from <= mid <= to,
    ensures
        spec_times(t, ch, from, to) == spec_times(t, ch, from, mid) + spec_times(t, ch, mid, to),
    decreases to - mid,
{
    if mid < to {
        lemma_times_split(t, ch, from, mid, to - 1);
    }
}

/// VI-8. A quotation.
proof fn lemma_quote_object(t: Seq<Cell>, at: int, quote: char, around: bool)
    requires
        0 <= at <= t.len() <= usize::MAX,
    ensures
        spec_object(t, at, Object::Quote(quote), around) matches Some(s) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& s.from <= s.to <= t.len()
            &&& !s.lines
            &&& around ==> s.from < s.to
            &&& start <= s.from && s.to <= end
            &&& !around ==> {
                &&& start < s.from && at <= s.to < end
                &&& t[s.from - 1].ch == quote && t[s.to as int].ch == quote
                &&& forall|k: int| s.from <= k < s.to ==> (#[trigger] t[k]).ch != quote
            }
        },
{
    hide(spec_next);
    hide(spec_prev);
    let start = spec_line_start(t, at);
    let end = spec_line_end(t, at);
    let m = Mark::QuoteEnd { quote, from: start };
    lemma_vi5_a_line(t, at);
    lemma_first_on(t, m, at);
    if let Some(b) = spec_next(t, m, at, 1) {
        if b < end {
            assert(spec_marked(t, m, b));
            assert(spec_times(t, quote, start, b) != 0);
            lemma_times_zero(t, quote, start, b);
            lemma_times_some(t, quote, start, b);
            let there = choose|k: int|
                start <= k < b && k < t.len() && (#[trigger] t[k]).ch == quote;
            assert(spec_marked(t, Mark::Char(quote), there));
            lemma_first_back(t, Mark::Char(quote), b - 1);
            let a = spec_or(spec_prev(t, Mark::Char(quote), b - 1, 1), 0);
            assert(start <= there <= a < b);
            assert forall|k: int| a < k < b implies (#[trigger] t[k]).ch != quote by {
                assert(!spec_marked(t, Mark::Char(quote), k));
            }
            lemma_first_on(t, Mark::Text, b + 1);
            assert(spec_marked(t, Mark::Text, end));
            lemma_first_back(t, Mark::BehindText, a);
            assert(spec_marked(t, Mark::BehindText, start));
        }
    }
}

/// A count is no less than none.
proof fn lemma_times_zero(t: Seq<Cell>, ch: char, from: int, to: int)
    ensures
        spec_times(t, ch, from, to) >= 0,
    decreases to - from,
{
    if from < to {
        lemma_times_zero(t, ch, from, to - 1);
    }
}

/// VI-8. What a bracket and its partner hold.
proof fn lemma_bracket_object(t: Seq<Cell>, at: int, open: char, around: bool)
    requires
        0 <= at <= t.len() <= usize::MAX,
    ensures
        spec_object(t, at, Object::Bracket(open), around) matches Some(s) ==> {
            let from = if around {
                s.from as int
            } else {
                s.from - 1
            };
            let to = if around {
                s.to - 1
            } else {
                s.to as int
            };
            &&& s.from <= s.to <= t.len()
            &&& !s.lines
            &&& around ==> s.from < s.to
            &&& 0 <= from <= at <= to < t.len()
            &&& t[from].ch == open && t[to].ch == spec_closer(open)
            &&& spec_times(t, open, from + 1, to) == spec_times(t, spec_closer(open), from + 1, to)
        },
{
    hide(spec_next);
    hide(spec_prev);
    hide(spec_times);
    hide(spec_closer);
    let close = spec_closer(open);
    if close != open {
        let here = at < t.len() && t[at].ch == open;
        let opens = Mark::Opens { open, to: at };
        let first = if here {
            Some(at)
        } else {
            spec_prev(t, opens, at - 1, 1)
        };
        if !here {
            if at > 0 {
                lemma_first_back(t, opens, at - 1);
            } else {
                assert(first is None) by {
                    reveal_with_fuel(spec_prev, 1);
                }
            }
        }
        if let Some(a) = first {
            if !here {
                assert(spec_marked(t, opens, a));
                marks::lemma_times_first(t, open, a, at);
                marks::lemma_times_first(t, close, a, at);
                if a + 1 < at {
                    assert(!spec_marked(t, opens, a + 1));
                } else {
                    lemma_times_none(t, open, at);
                    lemma_times_none(t, close, at);
                }
                assert(t[a].ch == open);
                assert(spec_times(t, open, a + 1, at) == spec_times(t, close, a + 1, at));
            }
            let closes = Mark::Closes { open, from: a + 1 };
            lemma_first_on(t, closes, a + 1);
            if let Some(b) = spec_next(t, closes, a + 1, 1) {
                assert(spec_marked(t, closes, b));
                lemma_times_last(t, open, a + 1, b + 1);
                lemma_times_last(t, close, a + 1, b + 1);
                if a + 1 < b {
                    assert(!spec_marked(t, closes, b - 1));
                } else {
                    lemma_times_none(t, open, b);
                    lemma_times_none(t, close, b);
                }
                assert(b < t.len() && t[b].ch == close);
                assert(spec_times(t, open, a + 1, b) == spec_times(t, close, a + 1, b));
                if b < at {
                    lemma_times_split(t, open, a + 1, b + 1, at);
                    lemma_times_split(t, close, a + 1, b + 1, at);
                    if b + 1 < at {
                        assert(!spec_marked(t, opens, b + 1));
                    } else {
                        lemma_times_none(t, open, at);
                        lemma_times_none(t, close, at);
                    }
                    assert(false);
                }
            }
        }
    }
}

/// Nothing is counted between a place and itself.
proof fn lemma_times_none(t: Seq<Cell>, ch: char, at: int)
    ensures
        spec_times(t, ch, at, at) == 0,
{
}

/// The last place of a count.
proof fn lemma_times_last(t: Seq<Cell>, ch: char, from: int, to: int)
    requires
        0 <= from < to,
    ensures
        spec_times(t, ch, from, to) == spec_times(t, ch, from, to - 1) + if to <= t.len() && t[to
            - 1].ch == ch {
            1int
        } else {
            0int
        },
{
}

/// VI-8. What stands inside a word object, a quotation and a pair of
/// brackets, and what stands at both its ends.
pub proof fn lemma_vi8_what_an_object_names(t: Seq<Cell>, at: int, object: Object, around: bool)
    requires
        0 <= at <= t.len() <= usize::MAX,
    ensures
        spec_object(t, at, object, around) matches Some(s) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& s.from <= s.to <= t.len()
            &&& !s.lines
            &&& around ==> s.from < s.to
            &&& match object {
                Object::Word { big } => {
                    &&& start <= s.from <= at <= s.to <= end
                    &&& at < end ==> at < s.to
                    &&& !around ==> forall|k: int|
                        s.from <= k < s.to ==> #[trigger] spec_kind(t, k, big) == spec_kind(
                            t,
                            at,
                            big,
                        )
                },
                Object::Quote(quote) => {
                    &&& start <= s.from && s.to <= end
                    &&& !around ==> {
                        &&& start < s.from && at <= s.to < end
                        &&& t[s.from - 1].ch == quote && t[s.to as int].ch == quote
                        &&& forall|k: int| s.from <= k < s.to ==> (#[trigger] t[k]).ch != quote
                    }
                },
                Object::Bracket(open) => {
                    let from = if around {
                        s.from as int
                    } else {
                        s.from - 1
                    };
                    let to = if around {
                        s.to - 1
                    } else {
                        s.to as int
                    };
                    &&& 0 <= from <= at <= to < t.len()
                    &&& t[from].ch == open && t[to].ch == spec_closer(open)
                    &&& spec_times(t, open, from + 1, to) == spec_times(
                        t,
                        spec_closer(open),
                        from + 1,
                        to,
                    )
                },
            }
        },
{
    match object {
        Object::Word { big } => lemma_word_object(t, at, big, around),
        Object::Quote(quote) => lemma_quote_object(t, at, quote, around),
        Object::Bracket(open) => lemma_bracket_object(t, at, open, around),
    }
}

/// VI-9. A count before `>` and `<` in Visual moves the lines that are
/// selected by two blanks for each, and by 40 for 20 and any more.
pub proof fn lemma_vi9_a_count_in_visual(
    t: Seq<Cell>,
    place: Place,
    n: u32,
    right: bool,
    reg: Seq<Cell>,
    reg_lines: bool,
)
    requires
        t.len() <= TEXT_MAX,
        place.mode == Mode::Visual || place.mode == Mode::VisualLine,
        1 <= n,
    ensures
        ({
            let op = if right {
                Operator::Indent
            } else {
                Operator::Outdent
            };
            let c = Command {
                count: Some(n),
                register: None,
                act: Act::Operate(op, Target::Selection),
            };
            let s = spec_selection(t, place);
            let first = spec_line_start(t, s.from as int);
            let last = spec_line_end(t, spec_max(s.from as int, s.to - 1));
            spec_apply(t, place, c, None, reg, reg_lines, false).edit == Some(
                Change {
                    from: first,
                    to: last,
                    with: spec_shifted(
                        t,
                        first,
                        last,
                        right,
                        if n < 20 {
                            2 * n
                        } else {
                            40
                        },
                    ),
                },
            )
        }),
{
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_shifted);
    hide(spec_after);
    hide(spec_rest_first);
    hide(spec_object);
    hide(spec_first_text);
    hide(spec_times);
    hide(spec_move);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_motion_under);
}

/// VI-10. A put adds at most [`PUT_MAX`] cells, cells of the register and
/// breaks alone, and as many copies as the count says where they fit.
pub proof fn lemma_vi10_a_put_is_capped(
    t: Seq<Cell>,
    p: Place,
    reg: Seq<Cell>,
    lines: bool,
    before: bool,
    n: int,
)
    requires
        t.len() <= TEXT_MAX,
        p == spec_seen(t, p),
        n >= 1,
    ensures
        spec_put(t, p, reg, lines, before, n).edit matches Some(edit) ==> {
            &&& edit.with.len() <= PUT_MAX
            &&& forall|k: int|
                0 <= k < edit.with.len() ==> (#[trigger] edit.with[k] matches Piece::Put(_))
                    || lines && edit.with[k] == Piece::New('\n')
            &&& n * (reg.len() + 1) < PUT_MAX && !lines ==> edit.with.len() == n * reg.len()
        },
        spec_put(t, p, reg, lines, before, n).edit is None <==> reg.len() + 1 >= PUT_MAX
            || reg.len() == 0 && !lines,
{
    hide(spec_after);
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_broken);
    hide(spec_selected);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_copies);
    let len = reg.len() as int;
    let most = (PUT_MAX - 1) / (len + 1);
    let times = spec_min(n, most);
    assert(len + 1 >= PUT_MAX <==> most < 1) by (nonlinear_arith)
        requires
            most == (PUT_MAX - 1) / (len + 1),
            len >= 0,
    ;
    if times >= 1 {
        edits::lemma_copies(len, lines, times);
        edits::lemma_capped(len, times);
        if n * (len + 1) < PUT_MAX {
            assert(n <= most) by (nonlinear_arith)
                requires
                    most == (PUT_MAX - 1) / (len + 1),
                    n * (len + 1) <= PUT_MAX - 1,
                    len >= 0,
            ;
        }
        assert(times * (len + 0) == times * len);
    }
}

/// VI-13. Whether a caret rests on a character or an empty line.
spec fn spec_rests(t: Seq<Cell>, i: int) -> bool {
    ||| i < t.len() && t[i].ch != '\n'
    ||| i == 0
    ||| t[i - 1].ch == '\n'
}

/// VI-13. What a command does is valid for the text as it is after it.
spec fn spec_sound(t: Seq<Cell>, reg: Seq<Cell>, done: Done) -> bool {
    let after = match done.edit {
        None => t,
        Some(edit) => spec_after(t, reg, edit),
    };
    let caret = done.place.caret as int;
    &&& done.edit matches Some(edit) ==> spec_in_place(edit, t.len() as int, reg.len() as int)
    &&& caret <= after.len() && done.place.anchor <= after.len()
    &&& done.place.mode == Mode::Normal ==> spec_rests(after, caret)
}

/// VI-13. An edit is a stretch of the text, and its pieces are cells of that
/// stretch and of the register.
spec fn spec_in_place(edit: Change, text: int, reg: int) -> bool {
    &&& 0 <= edit.from <= edit.to <= text
    &&& forall|k: int|
        0 <= k < edit.with.len() ==> match #[trigger] edit.with[k] {
            Piece::Old(i) | Piece::Swap(i) | Piece::Lower(i) | Piece::Upper(i) => edit.from <= i
                < edit.to,
            Piece::Put(i) => i < reg,
            Piece::New(_) => true,
        }
}

/// VI-15. What is yanked is what was removed, or named by `y` if `yanks`.
spec fn spec_yanked(t: Seq<Cell>, done: Done, yanks: bool) -> bool {
    done.yank matches Some(s) ==> {
        &&& s.from <= s.to <= t.len()
        &&& s.from < s.to || s.lines
        &&& s.lines ==> {
            &&& s.from == 0 || t[s.from - 1].ch == '\n'
            &&& s.to == t.len() || t[s.to as int].ch == '\n'
        }
        &&& match done.edit {
            None => yanks,
            Some(edit) => {
                ||| edit.from == s.from && edit.to == s.to
                ||| s.lines && edit.from == s.from && edit.to == s.to + 1
                ||| s.lines && edit.from == s.from - 1 && edit.to == s.to
            },
        }
    }
}

/// VI-13. A stretch that an operator can be carried out over.
spec fn spec_whole(t: Seq<Cell>, s: Span) -> bool {
    &&& s.from <= s.to <= t.len()
    &&& s.lines ==> spec_starts(t, s.from as int) && spec_ends(t, s.to as int)
}

/// VI-5. A caret that rests is in the text, and not behind where it was put.
proof fn lemma_rests(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        0 <= spec_rest(t, i) <= i,
        spec_rests(t, spec_rest(t, i)),
{
}

/// VI-5. The same for the first character of a line that is not blank, which is
/// not behind any end of a line there.
proof fn lemma_rests_first(t: Seq<Cell>, i: int, stop: int)
    requires
        0 <= i <= stop <= t.len(),
        spec_ends(t, stop),
    ensures
        0 <= spec_rest_first(t, i) <= stop,
        spec_rests(t, spec_rest_first(t, i)),
{
    lemma_vi5_a_line(t, i);
    lemma_first_on(t, Mark::LineEnd, i);
    assert(spec_marked(t, Mark::LineEnd, stop));
    assert(spec_line_end(t, i) <= stop);
    lemma_rests(t, spec_first_text(t, i));
}

/// VI-9. An edit that puts nothing gives the same text whatever the register
/// holds.
proof fn lemma_after_without_register(t: Seq<Cell>, reg: Seq<Cell>, edit: Change)
    requires
        forall|k: int| 0 <= k < edit.with.len() ==> !(#[trigger] edit.with[k] is Put),
    ensures
        spec_after(t, reg, edit) == spec_after(t, Seq::<Cell>::empty(), edit),
{
    assert(spec_after(t, reg, edit) =~= spec_after(t, Seq::<Cell>::empty(), edit));
}

/// VI-13 to VI-15. Whether what an operator does is valid, and yanks what it
/// removes.
spec fn spec_operated(t: Seq<Cell>, op: Operator, reg: Seq<Cell>, done: Done) -> bool {
    let removes = op == Operator::Delete || op == Operator::Change;
    &&& spec_sound(t, reg, done)
    &&& spec_yanked(t, done, op == Operator::Yank)
    &&& done.then == Then::Nothing
    &&& done.place.mode == if op == Operator::Change {
        Mode::Insert
    } else {
        Mode::Normal
    }
    &&& done.edit is Some ==> op != Operator::Yank
    &&& done.yank is Some ==> removes || op == Operator::Yank
    &&& done.edit matches Some(edit) ==> edit.from < edit.to && removes ==> done.yank is Some
}

/// VI-9. What `>` and `<` come to.
proof fn lemma_operated_lines(
    t: Seq<Cell>,
    op: Operator,
    s: Span,
    land: int,
    times: int,
    reg: Seq<Cell>,
)
    requires
        op == Operator::Indent || op == Operator::Outdent,
        t.len() <= TEXT_MAX,
        spec_whole(t, s),
        0 <= land <= t.len(),
        0 <= times <= INDENTS_MAX,
    ensures
        spec_operated(t, op, reg, spec_operate(t, op, s, land, times)),
{
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_shifted);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_after);
    let none = Seq::<Cell>::empty();
    let from = s.from as int;
    let to = s.to as int;
    let first = spec_line_start(t, from);
    let end = spec_max(from, to - 1);
    let last = spec_line_end(t, end);
    let right = op == Operator::Indent;
    let by = INDENT as int * times;
    let edit = Change { from: first, to: last, with: spec_shifted(t, first, last, right, by) };
    lemma_vi5_a_line(t, from);
    lemma_vi5_a_line(t, end);
    edits::lemma_shifted(t, first, last, right, by);
    edits::lemma_moved_line_ends(t, first, last, right, by);
    lemma_after_without_register(t, reg, edit);
    let after = spec_after(t, none, edit);
    lemma_rests_first(after, first, first + edits::spec_moved(t, first, right, by).len());
    assert(spec_in_place(edit, t.len() as int, reg.len() as int));
}

/// VI-9. What a deletion comes to.
proof fn lemma_operated_away(
    t: Seq<Cell>,
    op: Operator,
    s: Span,
    land: int,
    times: int,
    reg: Seq<Cell>,
)
    requires
        op == Operator::Delete,
        s.from < s.to || s.lines,
        t.len() <= TEXT_MAX,
        spec_whole(t, s),
        0 <= land <= t.len(),
        0 <= times <= INDENTS_MAX,
    ensures
        spec_operated(t, op, reg, spec_operate(t, op, s, land, times)),
{
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_shifted);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_after);
    let none = Seq::<Cell>::empty();
    let from = s.from as int;
    let to = s.to as int;
    let edit = spec_operate(t, op, s, land, times).edit->0;
    lemma_after_without_register(t, reg, edit);
    let after = spec_after(t, none, edit);
    assert(after.len() == edit.from + t.len() - edit.to) by {
        reveal(spec_after);
    }
    lemma_rests(after, edit.from);
    lemma_rests_first(after, edit.from, after.len() as int);
}

/// VI-9. What an operator comes to.
proof fn lemma_operated(t: Seq<Cell>, op: Operator, s: Span, land: int, times: int, reg: Seq<Cell>)
    requires
        t.len() <= TEXT_MAX,
        spec_whole(t, s),
        0 <= land <= t.len(),
        0 <= times <= INDENTS_MAX,
    ensures
        spec_operated(t, op, reg, spec_operate(t, op, s, land, times)),
{
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_shifted);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_after);
    let from = s.from as int;
    let to = s.to as int;
    lemma_rests(t, from);
    lemma_rests(t, land);
    match op {
        Operator::Indent | Operator::Outdent => {
            lemma_operated_lines(t, op, s, land, times, reg);
        },
        Operator::Change => {
            reveal(spec_after);
        },
        Operator::Yank => {},
        Operator::Delete => if from < to || s.lines {
            lemma_operated_away(t, op, s, land, times, reg);
        },
        _ => if from < to || s.lines {
            // A letter in another case is the cell it was.
            reveal(spec_after);
            let edit = Change { from, to, with: spec_cased(op, from, to) };
            assert(spec_after(t, reg, edit) =~= t);
        },
    }
}

/// VI-10. What a put comes to.
proof fn lemma_put(t: Seq<Cell>, p: Place, reg: Seq<Cell>, lines: bool, before: bool, n: int)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
        n >= 1,
    ensures
        ({
            let done = spec_put(t, p, reg, lines, before, n);
            &&& spec_sound(t, reg, done)
            &&& spec_yanked(t, done, false)
            &&& done.then == Then::Nothing
            &&& done.place.mode == p.mode || done.place.mode == Mode::Normal
            &&& done.yank is Some ==> !before
            &&& done.edit matches Some(edit) ==> edit.from < edit.to && !before
                ==> done.yank is Some
        }),
{
    hide(spec_rest);
    hide(spec_rest_first);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_copies);
    hide(spec_after);
    hide(spec_selected);
    let done = spec_put(t, p, reg, lines, before, n);
    let caret = p.caret as int;
    let len = reg.len() as int;
    let times = spec_min(n, (PUT_MAX - 1) / (len + 1));
    lemma_vi5_a_line(t, caret);
    lemma_selected(t, p.mode, p.anchor as int, caret);
    if let Some(edit) = done.edit {
        edits::lemma_capped(len, times);
        assert(len + 1 <= times * (len + 1)) by (nonlinear_arith)
            requires
                times >= 1,
                len >= 0,
        ;
        edits::lemma_copies(len, lines, times);
        assert(times * (len + 0) == times * len);
        assert(!lines ==> times * len >= 1) by (nonlinear_arith)
            requires
                times >= 1,
                !lines ==> len >= 1,
        ;
        let after = spec_after(t, reg, edit);
        assert(after.len() == edit.from + edit.with.len() + t.len() - edit.to) by {
            reveal(spec_after);
        }
        lemma_rests(after, edit.from);
        lemma_rests_first(after, edit.from, after.len() as int);
        if lines && edit.with.len() > 0 {
            lemma_rests_first(after, edit.from + 1, after.len() as int);
        }
        assert(spec_in_place(edit, t.len() as int, len));
        if !lines && !spec_broken(reg) {
            // No cell of the register is a break.
            lemma_vi5_a_line(reg, 0);
            let at = edit.from + edit.with.len() - 1;
            let piece = edit.with[edit.with.len() - 1];
            assert(piece is Put);
            assert(after[at] == spec_piece(t, reg, piece)) by {
                reveal(spec_after);
            }
            assert(after[at].ch != '\n') by {
                reveal(spec_line_start);
            }
        }
    }
}

/// VI-16. What is selected is a stretch of the text, or whole lines of it.
proof fn lemma_selected(t: Seq<Cell>, mode: Mode, anchor: int, caret: int)
    requires
        t.len() <= TEXT_MAX,
        0 <= anchor <= t.len(),
        0 <= caret <= t.len(),
    ensures
        spec_whole(t, spec_selected(t, mode, anchor, caret)),
{
    hide(spec_line_start);
    hide(spec_line_end);
    lemma_vi5_a_line(t, spec_min(anchor, caret));
    lemma_vi5_a_line(t, spec_max(anchor, caret));
}

/// VI-11. What was joined is a stretch of the text, and no more than was there.
proof fn lemma_joined(t: Seq<Cell>, start: int, edit: Change, n: int)
    requires
        t.len() <= TEXT_MAX,
        0 <= start <= edit.from <= edit.to < t.len(),
        spec_in_place(edit, t.len() as int, 0),
        edit.with.len() <= edit.to - edit.from,
    ensures
        ({
            let (joined, met) = spec_joined(t, start, edit, n);
            &&& joined.from == edit.from
            &&& spec_in_place(joined, t.len() as int, 0)
            &&& joined.with.len() <= joined.to - joined.from
            &&& edit.from <= met <= joined.from + joined.with.len()
        }),
    decreases n,
{
    hide(spec_after);
    hide(spec_blank);
    hide(spec_line_end);
    hide(spec_next);
    let text = spec_or(spec_next(t, Mark::Text, edit.to + 1, 1), t.len() as int);
    lemma_first_on(t, Mark::Text, edit.to + 1);
    let end = spec_line_end(t, text);
    lemma_vi5_a_line(t, text);
    let so_far = spec_after(t, Seq::<Cell>::empty(), edit).subrange(
        start,
        edit.from + edit.with.len(),
    );
    let space = text < end && t[text].ch != ')' && so_far.len() > 0 && !spec_blank(
        so_far,
        so_far.len() - 1,
    );
    let joined = Change {
        from: edit.from,
        to: end,
        with: edit.with + spec_news(
            ' ',
            if space {
                1
            } else {
                0
            },
        ) + spec_olds(text, end),
    };
    assert(spec_in_place(joined, t.len() as int, 0));
    if n > 1 && end < t.len() {
        lemma_joined(t, start, joined, n - 1);
    }
}

/// VI-11 and VI-12. What `J`, `r`, a character typed in Replace and the ways
/// into Insert come to.
proof fn lemma_join(t: Seq<Cell>, p: Place, at: int, n: int, reg: Seq<Cell>)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
        0 <= at <= t.len(),
    ensures
        ({
            let done = spec_join(t, p, at, n);
            &&& spec_sound(t, reg, done)
            &&& done.yank is None
            &&& done.then == Then::Nothing
            &&& done.place.mode == p.mode || done.place.mode == Mode::Normal
        }),
{
    hide(spec_after);
    hide(spec_joined);
    hide(spec_rest);
    hide(spec_line_start);
    hide(spec_line_end);
    let end = spec_line_end(t, at);
    let start = spec_line_start(t, at);
    let none = Change { from: end, to: end, with: Seq::<Piece>::empty() };
    lemma_vi5_a_line(t, at);
    if end < t.len() {
        lemma_joined(t, start, none, n);
        let (edit, met) = spec_joined(t, start, none, n);
        assert(forall|k: int| 0 <= k < edit.with.len() ==> !(#[trigger] edit.with[k] is Put));
        lemma_after_without_register(t, reg, edit);
        let after = spec_after(t, reg, edit);
        assert(after.len() == edit.from + edit.with.len() + t.len() - edit.to) by {
            reveal(spec_after);
        }
        lemma_rests(after, met);
    }
}

/// VI-12. What `r` comes to.
proof fn lemma_replaced(t: Seq<Cell>, p: Place, ch: char, n: int, reg: Seq<Cell>)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
        1 <= n <= COUNT_MAX,
    ensures
        ({
            let done = spec_replace(t, p, ch, n);
            &&& spec_sound(t, reg, done)
            &&& done.yank is None
            &&& done.then == Then::Nothing
            &&& done.place.mode == p.mode || done.place.mode == Mode::Normal
        }),
{
    hide(spec_rest);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_selected);
    let done = spec_replace(t, p, ch, n);
    lemma_vi5_a_line(t, p.caret as int);
    lemma_selected(t, p.mode, p.anchor as int, p.caret as int);
    if let Some(edit) = done.edit {
        lemma_after_without_register(t, reg, edit);
        let after = spec_after(t, reg, edit);
        lemma_rests(after, edit.from);
    }
}

/// VI-12. What a character typed in Replace, and a way into Insert, come to.
proof fn lemma_typing(t: Seq<Cell>, p: Place, ch: char, at: InsertAt, reg: Seq<Cell>)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len(),
    ensures
        spec_sound(t, reg, spec_overtype(t, p, ch)),
        spec_sound(t, reg, spec_enter(t, p.caret as int, at)),
{
    hide(spec_line_start);
    hide(spec_line_end);
    lemma_vi5_a_line(t, p.caret as int);
}

/// VI-6. A motion leaves the caret in the text.
proof fn lemma_moved(
    t: Seq<Cell>,
    p: Place,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
    reg: Seq<Cell>,
)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
    ensures
        ({
            let done = spec_move(t, p, goal, m, count, last);
            &&& spec_sound(t, reg, done)
            &&& done.edit is None && done.yank is None
            &&& done.then == Then::Nothing
            &&& done.place.mode == p.mode
        }),
{
    hide(spec_motion);
    hide(spec_rest);
    let visual = spec_selects(p.mode);
    lemma_vi6_where_a_motion_can_lead(t, p.caret as int, goal, m, count, last, visual);
    if let Some((to, _)) = spec_motion(t, p.caret as int, goal, m, count, last, visual) {
        lemma_rests(t, to);
    }
}

/// VI-7. What an operator takes of a motion is a stretch of the text, or whole
/// lines of it.
proof fn lemma_taken(
    t: Seq<Cell>,
    at: int,
    op: Operator,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
)
    requires
        0 <= at <= t.len() <= TEXT_MAX,
    ensures
        spec_motion_under(t, at, op, goal, m, count, last) matches Some((to, reach)) ==> 0 <= to
            <= t.len() && spec_whole(t, spec_stretch(t, at, op, to, reach)),
{
    hide(spec_motion);
    hide(spec_next);
    hide(spec_prev);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_first_text);
    hide(spec_stretch);
    lemma_vi6_where_a_motion_can_lead(t, at, goal, m, count, last, false);
    let n = spec_count(count);
    if let Motion::Word { big } = m {
        let on = spec_next(t, Mark::WordEnd { big }, at, n);
        lemma_next(t, Mark::WordEnd { big }, at, n, spec_or(on, 0));
        lemma_rests(t, t.len() as int);
        if n > 1 {
            let start = spec_next(t, Mark::WordStart { big }, at + 1, n - 1);
            lemma_next(t, Mark::WordStart { big }, at + 1, n - 1, spec_or(start, 0));
        }
    }
    if let Some((to, reach)) = spec_motion_under(t, at, op, goal, m, count, last) {
        lemma_stretch(t, at, op, to, reach);
    }
}

/// VI-7. The same for the place it leads to.
proof fn lemma_stretch(t: Seq<Cell>, at: int, op: Operator, to: int, reach: Reach)
    requires
        0 <= at <= t.len() <= TEXT_MAX,
        0 <= to <= t.len(),
    ensures
        spec_whole(t, spec_stretch(t, at, op, to, reach)),
{
    hide(spec_next);
    hide(spec_line_start);
    hide(spec_line_end);
    hide(spec_first_text);
    let a = spec_min(at, to);
    let b = spec_max(at, to);
    lemma_vi5_a_line(t, a);
    lemma_vi5_a_line(t, b);
    if b > 0 {
        lemma_vi5_a_line(t, b - 1);
    }
    if b < t.len() {
        lemma_vi5_a_line(t, b + 1);
    }
}

/// VI-23. Whether a command may lead over the first line by `rows`.
spec fn spec_over(p: Place, c: Command, rows: u32) -> bool {
    c.act == Act::Move(Motion::Up) && p.mode == Mode::Normal && 1 <= rows <= REPEATS_MAX
}

/// VI-13 to VI-15. Whether what a command does is valid, changes no more than
/// the command says, and yanks what it removes.
spec fn spec_carried(t: Seq<Cell>, p: Place, c: Command, reg: Seq<Cell>, done: Done) -> bool {
    &&& spec_sound(t, reg, done)
    &&& spec_yanked(t, done, c.act matches Act::Operate(Operator::Yank, _))
    &&& done.edit is Some ==> match c.act {
        Act::Operate(op, _) => op != Operator::Yank,
        Act::Put { .. } | Act::ReplaceWith(_) | Act::SwapCase | Act::Join => true,
        Act::Insert(at) => at == InsertAt::Below || at == InsertAt::Above,
        _ => false,
    }
    &&& done.place.mode != p.mode && done.place.mode == Mode::Insert ==> match c.act {
        Act::Operate(op, _) => op == Operator::Change,
        Act::Insert(_) => true,
        _ => false,
    }
    &&& done.place.mode != p.mode && done.place.mode == Mode::Replace ==> c.act == Act::Overtype
    &&& match done.then {
        Then::Undo => c.act == Act::Undo,
        Then::Redo => c.act == Act::Redo,
        Then::Repeat => c.act == Act::Repeat,
        Then::Send => c.act == Act::Send,
        Then::Above { rows } => spec_over(p, c, rows),
        _ => true,
    }
    &&& done.edit matches Some(edit) ==> edit.from < edit.to && match c.act {
        Act::Operate(op, _) => op == Operator::Delete || op == Operator::Change,
        Act::Put { before } => !before,
        _ => false,
    } ==> done.yank is Some
    &&& done.yank is Some ==> match c.act {
        Act::Operate(op, _) => op == Operator::Yank || op == Operator::Delete || op
            == Operator::Change,
        Act::Put { before } => !before,
        _ => false,
    }
}

/// VI-13 to VI-15. What an operator comes to, whatever it acts on.
proof fn lemma_operators(
    t: Seq<Cell>,
    p: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
)
    requires
        c.act is Operate,
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
    ensures
        spec_carried(t, p, c, reg, spec_carry(t, p, c, last, reg, reg_lines)),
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
    hide(spec_after);
    let n = spec_count(c.count);
    let caret = p.caret as int;
    let anchor = p.anchor as int;
    let start = spec_line_start(t, caret);
    let end = spec_line_end(t, caret);
    let goal = match p.goal {
        Some(goal) => goal,
        None => Goal::Column((caret - start) as usize),
    };
    lemma_vi5_a_line(t, caret);
    lemma_rests(t, caret);
    match c.act {
        Act::Operate(op, Target::Motion(m)) => {
            lemma_taken(t, caret, op, goal, m, c.count, last);
            if let Some((to, reach)) = spec_motion_under(t, caret, op, goal, m, c.count, last) {
                let s = spec_stretch(t, caret, op, to, reach);
                lemma_operated(t, op, s, spec_min(caret, to), 1, reg);
            }
        },
        Act::Operate(op, Target::Lines) => {
            let below = spec_below(t, caret, n - 1);
            lemma_below(t, caret, n - 1);
            lemma_vi5_a_line(t, below);
            let s = spec_span(start, spec_line_end(t, below), true);
            lemma_operated(t, op, s, caret, 1, reg);
            lemma_operated(t, op, s, spec_first_text(t, caret), 1, reg);
        },
        Act::Operate(op, Target::Object { object, around }) => {
            lemma_vi8_what_an_object_names(t, caret, object, around);
            if let Some(s) = spec_object(t, caret, object, around) {
                lemma_operated(t, op, s, s.from as int, 1, reg);
            }
        },
        Act::Operate(op, Target::Selection) => {
            let s = spec_selected(t, p.mode, anchor, caret);
            lemma_selected(t, p.mode, anchor, caret);
            lemma_operated(t, op, s, s.from as int, spec_min(n, INDENTS_MAX as int), reg);
        },
        _ => {},
    }
}

/// VI-13 to VI-15. What a command comes to in a text that may be changed.
proof fn lemma_carried(
    t: Seq<Cell>,
    p: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
)
    requires
        t.len() <= TEXT_MAX,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.mode == Mode::Normal ==> spec_rests(t, p.caret as int),
    ensures
        spec_carried(t, p, c, reg, spec_carry(t, p, c, last, reg, reg_lines)),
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
    hide(spec_after);
    let n = spec_count(c.count);
    let caret = p.caret as int;
    let anchor = p.anchor as int;
    let start = spec_line_start(t, caret);
    let end = spec_line_end(t, caret);
    let goal = match p.goal {
        Some(goal) => goal,
        None => Goal::Column((caret - start) as usize),
    };
    lemma_vi5_a_line(t, caret);
    lemma_rests(t, caret);
    match c.act {
        Act::Move(m) => lemma_moved(t, p, goal, m, c.count, last, reg),
        Act::Operate(_, _) => lemma_operators(t, p, c, last, reg, reg_lines),
        Act::Select { object, around } => {
            lemma_vi8_what_an_object_names(t, caret, object, around);
        },
        Act::Put { before } => lemma_put(t, p, reg, reg_lines, before, n),
        Act::Insert(at) => {
            lemma_typing(t, p, ' ', at, reg);
            reveal(spec_enter);
        },
        Act::ReplaceWith(ch) => {
            lemma_typing(t, p, ch, InsertAt::Caret, reg);
            lemma_replaced(t, p, ch, n, reg);
            reveal(spec_overtype);
        },
        Act::SwapCase => {
            let to = spec_min(caret + n, end);
            lemma_operated(t, Operator::Swap, spec_span(caret, to, false), to, 1, reg);
        },
        Act::Join => {
            lemma_join(
                t,
                p,
                spec_min(anchor, caret),
                spec_times(t, '\n', spec_min(anchor, caret), spec_max(anchor, caret)),
                reg,
            );
            lemma_join(t, p, caret, n - 1, reg);
        },
        Act::Escape => {
            lemma_before(t, caret);
        },
        _ => {},
    }
}

/// VI-3. The place before the caret, or the line's start, is one where a caret
/// rests.
proof fn lemma_before(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        spec_rests(t, spec_max(i - 1, spec_line_start(t, i))),
{
    lemma_vi5_a_line(t, i);
}

/// VI-13. What stands after a command is valid for the text as it is after
/// it: the edit is a stretch of the old text, its pieces are cells of that
/// stretch and of the register, a caret in Normal rests on a character or an
/// empty line, and in every other mode both ends are in the text.
pub proof fn lemma_vi13_what_stands_after_a_command(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            let after = match done.edit {
                None => t,
                Some(edit) => spec_after(t, reg, edit),
            };
            let caret = done.place.caret as int;
            &&& done.edit matches Some(edit) ==> {
                &&& 0 <= edit.from <= edit.to <= t.len()
                &&& forall|k: int|
                    0 <= k < edit.with.len() ==> match #[trigger] edit.with[k] {
                        Piece::Old(i) | Piece::Swap(i) | Piece::Lower(i) | Piece::Upper(i) => {
                            edit.from <= i < edit.to
                        },
                        Piece::Put(i) => i < reg.len(),
                        Piece::New(_) => true,
                    }
            }
            &&& caret <= after.len() && done.place.anchor <= after.len()
            &&& done.place.mode == Mode::Normal ==> {
                ||| caret < after.len() && after[caret].ch != '\n'
                ||| caret == 0
                ||| after[caret - 1].ch == '\n'
            }
        }),
{
    hide(spec_carry);
    let p = spec_seen(t, place);
    lemma_rests(t, spec_min(place.caret as int, t.len() as int));
    if t.len() <= TEXT_MAX {
        lemma_carried(t, p, c, last, reg, reg_lines);
    }
}

/// VI-14. The text changes only by a command that changes text, and never
/// when it is read alone; Insert and Replace are entered only by the commands
/// that say so, and never then; and the shell undoes, does again, repeats and
/// sends only for the command that says so, and never then.
pub proof fn lemma_vi14_what_can_change(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            &&& done.edit is Some ==> !read_only && match c.act {
                Act::Operate(op, _) => op != Operator::Yank,
                Act::Put { .. } | Act::ReplaceWith(_) | Act::SwapCase | Act::Join => true,
                Act::Insert(at) => at == InsertAt::Below || at == InsertAt::Above,
                _ => false,
            }
            &&& done.place.mode != place.mode && done.place.mode == Mode::Insert ==> !read_only
                && match c.act {
                Act::Operate(op, _) => op == Operator::Change,
                Act::Insert(_) => true,
                _ => false,
            }
            &&& done.place.mode != place.mode && done.place.mode == Mode::Replace ==> !read_only
                && c.act == Act::Overtype
            &&& match done.then {
                Then::Undo => !read_only && c.act == Act::Undo,
                Then::Redo => !read_only && c.act == Act::Redo,
                Then::Repeat => !read_only && c.act == Act::Repeat,
                Then::Send => !read_only && c.act == Act::Send,
                Then::Above { rows } => c.act == Act::Move(Motion::Up) && place.mode == Mode::Normal
                    && 1 <= rows <= REPEATS_MAX,
                _ => true,
            }
        }),
{
    hide(spec_carry);
    let p = spec_seen(t, place);
    lemma_rests(t, spec_min(place.caret as int, t.len() as int));
    if t.len() <= TEXT_MAX {
        lemma_carried(t, p, c, last, reg, reg_lines);
    }
}

/// VI-15. What is yanked is exactly the stretch that was removed, or named by
/// `y`; whole lines may go with one break beside them. What an operator
/// removes, and what `p` takes the place of, is always yanked; nothing empty
/// is, and neither is what `P` takes the place of.
pub proof fn lemma_vi15_what_is_yanked(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            &&& done.yank matches Some(s) ==> {
                &&& s.from <= s.to <= t.len()
                &&& s.from < s.to || s.lines
                &&& s.lines ==> {
                    &&& s.from == 0 || t[s.from - 1].ch == '\n'
                    &&& s.to == t.len() || t[s.to as int].ch == '\n'
                }
                &&& match done.edit {
                    None => c.act matches Act::Operate(Operator::Yank, _),
                    Some(edit) => {
                        ||| edit.from == s.from && edit.to == s.to
                        ||| s.lines && edit.from == s.from && edit.to == s.to + 1
                        ||| s.lines && edit.from == s.from - 1 && edit.to == s.to
                    },
                }
            }
            &&& done.edit matches Some(edit) ==> edit.from < edit.to && match c.act {
                Act::Operate(op, _) => op == Operator::Delete || op == Operator::Change,
                Act::Put { before } => !before,
                _ => false,
            } ==> done.yank is Some
            &&& done.yank is Some ==> match c.act {
                Act::Operate(op, _) => op == Operator::Yank || op == Operator::Delete || op
                    == Operator::Change,
                Act::Put { before } => !before,
                _ => false,
            }
        }),
{
    hide(spec_carry);
    let p = spec_seen(t, place);
    lemma_rests(t, spec_min(place.caret as int, t.len() as int));
    if t.len() <= TEXT_MAX {
        lemma_carried(t, p, c, last, reg, reg_lines);
    }
}

/// VI-17. What a command takes out of a text reaches the clipboard only where
/// a deletion or a change names `+` or `*`; what a put took the place of never
/// does, nor any register that has a name. What reaches it without a change of
/// the text was yanked by `y`, with no name, `"`, `+` or `*`.
pub proof fn lemma_vi17_what_reaches_the_clipboard(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            let kept = spec_stores(c);
            let named = c.register == Some('+') || c.register == Some('*');
            done.yank is Some ==> {
                &&& kept.clipboard && done.edit is Some ==> named && match c.act {
                    Act::Operate(op, _) => op == Operator::Delete || op == Operator::Change,
                    _ => false,
                }
                &&& kept.clipboard && done.edit is None ==> (named || c.register is None
                    || c.register == Some('"')) && match c.act {
                    Act::Operate(op, _) => op == Operator::Yank,
                    _ => false,
                }
                &&& c.act is Put ==> !kept.clipboard && !kept.zero && kept.named is None
            }
        }),
{
    hide(spec_apply);
    lemma_vi14_what_can_change(t, place, c, last, reg, reg_lines, read_only);
    lemma_vi15_what_is_yanked(t, place, c, last, reg, reg_lines, read_only);
}

/// VI-19. Text added at a place is typed there, however long it is, and
/// whatever its characters are.
pub proof fn lemma_vi19_what_was_added_was_typed(before: Seq<Cell>, added: Seq<Cell>, at: int)
    requires
        0 <= at <= before.len(),
    ensures
        spec_typed(
            before,
            before.subrange(0, at) + added + before.subrange(at, before.len() as int),
            at,
        ),
{
}

/// No break stands before a place exactly where no line is above it.
pub(super) proof fn lemma_breaks_above(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        spec_lines_above(t, i) >= 0,
        spec_lines_above(t, i) == 0 <==> forall|k: int| 0 <= k < i ==> (#[trigger] t[k]).ch != '\n',
    decreases i,
{
    if 0 < i {
        lemma_breaks_above(t, i - 1);
        assert(t[i - 1].ch == t[i - 1].ch);
    }
}

/// VI-23. `k` in Normal in a text's first line leads over it by its whole
/// count, and leaves the caret where it is. A `k` without a count from any
/// other line stays in the text.
pub proof fn lemma_vi23_over_the_first_line(
    t: Seq<Cell>,
    p: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    j: int,
)
    requires
        t.len() <= TEXT_MAX,
        p.mode == Mode::Normal,
        p.caret <= t.len() && p.anchor <= t.len(),
        p.caret < t.len() && t[p.caret as int].ch != '\n' || p.caret == 0 || t[p.caret - 1].ch
            == '\n',
        c.act == Act::Move(Motion::Up),
    ensures
        ({
            let done = spec_apply(t, p, c, last, reg, false, false);
            let n = match c.count {
                Some(n) => n,
                None => 1,
            };
            &&& (forall|k: int| 0 <= k < p.caret ==> (#[trigger] t[k]).ch != '\n') && 1 <= n
                <= REPEATS_MAX ==> done.then == Then::Above { rows: n } && done.place == p
            &&& 0 <= j < p.caret && t[j].ch == '\n' && n == 1 ==> done.then == Then::Nothing
        }),
{
    let caret = p.caret as int;
    lemma_vi5_a_line(t, caret);
    lemma_breaks_above(t, caret);
}

} // verus!
