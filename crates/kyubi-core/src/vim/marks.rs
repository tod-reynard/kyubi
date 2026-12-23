// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Places in a text: its lines, and the n-th marked place after or before
//! another (component 123, VI-5).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;
use super::{Cell, Mode, Span};

verus! {

/// A mark whose place is known by itself and its neighbours: the marks of the
/// specification but for those that count.
#[derive(Clone, Copy)]
pub(super) enum Sign {
    /// A line begins here.
    LineStart,
    /// A line ends here.
    LineEnd,
    /// No blank stands here.
    Text,
    /// No blank stands before this place.
    BehindText,
    /// This character stands here.
    Char(char),
    /// A round, square or curly bracket stands here.
    Bracket,
    /// A word begins here, or the line is empty.
    WordStart {
        /// Blanks alone part the words.
        big: bool,
    },
    /// A word's last character stands here.
    WordEnd {
        /// Blanks alone part the words.
        big: bool,
    },
    /// Characters of one kind begin or end here, or the line does.
    Edge {
        /// Blanks alone part the words.
        big: bool,
    },
    /// The empty line behind a paragraph.
    ParaNext,
    /// The empty line before a paragraph.
    ParaBack,
}

/// The mark of the specification.
pub(super) open spec fn spec_mark(sign: Sign) -> Mark {
    match sign {
        Sign::LineStart => Mark::LineStart,
        Sign::LineEnd => Mark::LineEnd,
        Sign::Text => Mark::Text,
        Sign::BehindText => Mark::BehindText,
        Sign::Char(ch) => Mark::Char(ch),
        Sign::Bracket => Mark::Bracket,
        Sign::WordStart { big } => Mark::WordStart { big },
        Sign::WordEnd { big } => Mark::WordEnd { big },
        Sign::Edge { big } => Mark::Edge { big },
        Sign::ParaNext => Mark::ParaNext,
        Sign::ParaBack => Mark::ParaBack,
    }
}

/// A place in the text, or the text's end for one past it.
pub(super) fn within(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_min(i as int, t@.len() as int),
{
    if i < t.len() {
        i
    } else {
        t.len()
    }
}

/// VI-5. Whether a line begins at `i`.
pub(super) fn starts(t: &[Cell], i: usize) -> (r: bool)
    ensures
        r == spec_starts(t@, i as int),
{
    i == 0 || i <= t.len() && t[i - 1].ch == '\n'
}

/// VI-5. Whether a line ends at `i`.
pub(super) fn ends(t: &[Cell], i: usize) -> (r: bool)
    ensures
        r == spec_ends(t@, i as int),
{
    i >= t.len() || t[i].ch == '\n'
}

/// VI-5. Whether a blank stands at `i`.
pub(super) fn blank(t: &[Cell], i: usize) -> (r: bool)
    ensures
        r == spec_blank(t@, i as int),
{
    i < t.len() && t[i].class == 0 && t[i].ch != '\n'
}

/// VI-5. Whether the line at `i` is empty.
pub(super) fn empty(t: &[Cell], i: usize) -> (r: bool)
    ensures
        r == spec_empty(t@, i as int),
{
    starts(t, i) && ends(t, i)
}

/// VI-5. The kind of the character at `i` for the words.
pub(super) fn kind(t: &[Cell], i: usize, big: bool) -> (r: u8)
    ensures
        r == spec_kind(t@, i as int, big),
{
    if ends(t, i) {
        0
    } else if big && t[i].class > 1 {
        1
    } else {
        t[i].class
    }
}

/// VI-5. Whether the kind changes between `i` and the place before it.
fn turns(t: &[Cell], i: usize, big: bool) -> (r: bool)
    ensures
        r == (spec_kind(t@, i - 1, big) != spec_kind(t@, i as int, big)),
{
    let before = if i == 0 {
        0
    } else {
        kind(t, i - 1, big)
    };
    before != kind(t, i, big)
}

/// VI-5. Whether a place is marked.
fn marked(t: &[Cell], sign: Sign, i: usize) -> (r: bool)
    requires
        i <= t@.len(),
    ensures
        r == spec_marked(t@, spec_mark(sign), i as int),
{
    match sign {
        Sign::LineStart => starts(t, i),
        Sign::LineEnd => ends(t, i),
        Sign::Text => !blank(t, i),
        Sign::BehindText => i == 0 || !blank(t, i - 1),
        Sign::Char(ch) => i < t.len() && t[i].ch == ch,
        Sign::Bracket => i < t.len() && matches!(t[i].ch, '(' | ')' | '[' | ']' | '{' | '}'),
        Sign::WordStart { big } => empty(t, i) || kind(t, i, big) != 0 && turns(t, i, big),
        Sign::WordEnd { big } => i < t.len() && kind(t, i, big) != 0 && turns(t, i + 1, big),
        Sign::Edge { big } => starts(t, i) || ends(t, i) || turns(t, i, big),
        Sign::ParaNext => i > 0 && empty(t, i) && !empty(t, i - 1),
        Sign::ParaBack => i < t.len() && empty(t, i) && !empty(t, i + 1),
    }
}

/// VI-5. The n-th marked place from `from` on.
pub(super) fn next(t: &[Cell], sign: Sign, from: usize, n: usize) -> (r: Option<usize>)
    ensures
        r matches Some(j) ==> spec_next(t@, spec_mark(sign), from as int, n as int) == Some(
            j as int,
        ) && from <= j <= t@.len() && spec_marked(t@, spec_mark(sign), j as int),
        r is None ==> spec_next(t@, spec_mark(sign), from as int, n as int) is None,
{
    let mut at = from;
    let mut left = n;
    while at < t.len()
        invariant
            from <= at,
            at <= t@.len() || at == from,
            spec_next(t@, spec_mark(sign), at as int, left as int) == spec_next(
                t@,
                spec_mark(sign),
                from as int,
                n as int,
            ),
        decreases t@.len() - at,
    {
        if marked(t, sign, at) {
            if left <= 1 {
                return Some(at);
            }
            left -= 1;
        }
        at += 1;
    }
    proof {
        reveal_with_fuel(spec_next, 2);
    }
    if at == t.len() && left <= 1 && marked(t, sign, at) {
        Some(at)
    } else {
        None
    }
}

/// VI-5. The n-th marked place from `from` back.
pub(super) fn prev(t: &[Cell], sign: Sign, from: usize, n: usize) -> (r: Option<usize>)
    ensures
        r matches Some(j) ==> spec_prev(t@, spec_mark(sign), from as int, n as int) == Some(
            j as int,
        ) && j <= from && j <= t@.len() && spec_marked(t@, spec_mark(sign), j as int),
        r is None ==> spec_prev(t@, spec_mark(sign), from as int, n as int) is None,
{
    if from > t.len() {
        return None;
    }
    let mut at = from;
    let mut left = n;
    while at > 0
        invariant
            at <= from <= t@.len(),
            spec_prev(t@, spec_mark(sign), at as int, left as int) == spec_prev(
                t@,
                spec_mark(sign),
                from as int,
                n as int,
            ),
        decreases at,
    {
        if marked(t, sign, at) {
            if left <= 1 {
                return Some(at);
            }
            left -= 1;
        }
        at -= 1;
    }
    proof {
        reveal_with_fuel(spec_prev, 2);
    }
    if left <= 1 && marked(t, sign, 0) {
        Some(0)
    } else {
        None
    }
}

/// A place, or another where there is none.
pub(super) fn or(place: Option<usize>, other: usize) -> (r: usize)
    ensures
        place matches Some(j) ==> r == j,
        place is None ==> r == other,
{
    match place {
        Some(j) => j,
        None => other,
    }
}

/// VI-5. How often a character stands in the text from `from` up to `to`.
pub(super) fn times(t: &[Cell], ch: char, from: usize, to: usize) -> (r: usize)
    requires
        to <= t@.len(),
    ensures
        r == spec_times(t@, ch, from as int, to as int),
        r <= to,
{
    let mut n: usize = 0;
    let mut i = from;
    while i < to
        invariant
            to <= t@.len(),
            from <= i,
            i <= to || i == from,
            n == spec_times(t@, ch, from as int, i as int),
            n <= i - from,
        decreases to - i,
    {
        if t[i].ch == ch {
            n += 1;
        }
        i += 1;
    }
    n
}

/// VI-5. Where the line at `i` begins.
pub(super) fn line_start(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_line_start(t@, i as int),
        r <= i,
{
    or(prev(t, Sign::LineStart, i, 1), 0)
}

/// VI-5. Where the line at `i` ends.
pub(super) fn line_end(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_line_end(t@, i as int),
        r <= t@.len(),
        i <= t@.len() ==> i <= r,
{
    or(next(t, Sign::LineEnd, i, 1), t.len())
}

/// VI-5. The first character of the line at `i` that is not blank.
pub(super) fn first_text(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_first_text(t@, i as int),
        r <= t@.len(),
{
    or(next(t, Sign::Text, line_start(t, i), 1), t.len())
}

/// VI-5. Where a caret rests that is put at `i`.
pub(super) fn rest(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_rest(t@, i as int),
        r <= t@.len(),
        r <= i,
{
    let at = within(t, i);
    if ends(t, at) && !starts(t, at) {
        at - 1
    } else {
        at
    }
}

/// VI-5. Where a caret rests at the start of the text of a line.
pub(super) fn rest_first(t: &[Cell], i: usize) -> (r: usize)
    ensures
        r == spec_rest_first(t@, i as int),
        r <= t@.len(),
{
    rest(t, first_text(t, i))
}

/// VI-5. The start of the n-th line below that at `i`, or of the last.
pub(super) fn below(t: &[Cell], i: usize, n: usize) -> (r: usize)
    requires
        i <= t@.len(),
    ensures
        r == spec_below(t@, i as int, n as int),
        spec_line_start(t@, i as int) <= r <= t@.len(),
{
    proof {
        props::lemma_first_back(t@, Mark::LineStart, i as int);
        props::lemma_first_back(t@, Mark::LineStart, t@.len() as int);
        assert(spec_marked(t@, Mark::LineStart, 0));
    }
    if n == 0 {
        return line_start(t, i);
    }
    if i == t.len() {
        return line_start(t, i);
    }
    match next(t, Sign::LineStart, i + 1, n) {
        Some(start) => start,
        None => line_start(t, t.len()),
    }
}

/// VI-5. The start of the n-th line above that at `i`, or of the first.
pub(super) fn above(t: &[Cell], i: usize, n: usize) -> (r: usize)
    requires
        i <= t@.len(),
        n < usize::MAX,
    ensures
        r == spec_above(t@, i as int, n as int),
        r <= i,
{
    or(prev(t, Sign::LineStart, i, n + 1), 0)
}

/// VI-16. What is selected between two ends.
pub(super) fn selected(t: &[Cell], mode: Mode, anchor: usize, caret: usize) -> (r: Span)
    requires
        anchor <= t@.len(),
        caret <= t@.len(),
    ensures
        r == spec_selected(t@, mode, anchor as int, caret as int),
        r.from <= r.to <= t@.len(),
        r.lines == (mode == Mode::VisualLine),
{
    let (a, b) = if anchor < caret {
        (anchor, caret)
    } else {
        (caret, anchor)
    };
    if matches!(mode, Mode::VisualLine) {
        let from = line_start(t, a);
        let to = line_end(t, b);
        Span { from, to, lines: true }
    } else {
        let to = if b < t.len() {
            b + 1
        } else {
            b
        };
        Span { from: a, to, lines: false }
    }
}

/// VI-5. The bracket that closes what a bracket opens.
pub(super) fn closer(open: char) -> (r: char)
    ensures
        r == spec_closer(open),
{
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => open,
    }
}

/// VI-5. A character is counted from either end of a stretch.
pub(super) proof fn lemma_times_first(t: Seq<Cell>, ch: char, from: int, to: int)
    requires
        0 <= from < to,
    ensures
        spec_times(t, ch, from, to) == spec_times(t, ch, from + 1, to) + if from < t.len()
            && t[from].ch == ch {
            1int
        } else {
            0int
        },
    decreases to - from,
{
    reveal_with_fuel(spec_times, 2);
    if from + 1 < to {
        lemma_times_first(t, ch, from, to - 1);
    }
}

/// VI-6 and VI-8. The first place from `from` on where more brackets closed
/// than opened.
pub(super) fn closes(t: &[Cell], open: char, from: usize) -> (r: Option<usize>)
    requires
        from <= t@.len(),
    ensures
        r matches Some(j) ==> spec_next(
            t@,
            Mark::Closes { open, from: from as int },
            from as int,
            1,
        ) == Some(j as int) && from <= j < t@.len(),
        r is None ==> spec_next(
            t@,
            Mark::Closes { open, from: from as int },
            from as int,
            1,
        ) is None,
{
    let ghost m = Mark::Closes { open, from: from as int };
    let close = closer(open);
    let mut opened: usize = 0;
    let mut closed: usize = 0;
    let mut at = from;
    while at < t.len()
        invariant
            from <= at <= t@.len(),
            m == (Mark::Closes { open, from: from as int }),
            close == spec_closer(open),
            opened == spec_times(t@, open, from as int, at as int),
            closed == spec_times(t@, close, from as int, at as int),
            closed <= opened <= at - from,
            spec_next(t@, m, at as int, 1) == spec_next(t@, m, from as int, 1),
        decreases t@.len() - at,
    {
        let ch = t[at].ch;
        if ch == open {
            opened += 1;
        }
        if ch == close {
            closed += 1;
        }
        if closed > opened {
            return Some(at);
        }
        at += 1;
    }
    proof {
        reveal_with_fuel(spec_next, 2);
        reveal_with_fuel(spec_times, 2);
    }
    None
}

/// VI-6 and VI-8. The last place before `to` from which more brackets open
/// than close up to it.
pub(super) fn opens(t: &[Cell], open: char, to: usize) -> (r: Option<usize>)
    requires
        to <= t@.len(),
    ensures
        r matches Some(j) ==> spec_prev(t@, Mark::Opens { open, to: to as int }, to - 1, 1) == Some(
            j as int,
        ) && j < to,
        r is None ==> spec_prev(t@, Mark::Opens { open, to: to as int }, to - 1, 1) is None,
{
    let ghost m = Mark::Opens { open, to: to as int };
    let close = closer(open);
    let mut opened: usize = 0;
    let mut closed: usize = 0;
    let mut at = to;
    while at > 0
        invariant
            at <= to <= t@.len(),
            m == (Mark::Opens { open, to: to as int }),
            close == spec_closer(open),
            opened == spec_times(t@, open, at as int, to as int),
            closed == spec_times(t@, close, at as int, to as int),
            opened <= closed <= to - at,
            spec_prev(t@, m, at - 1, 1) == spec_prev(t@, m, to - 1, 1),
        decreases at,
    {
        proof {
            lemma_times_first(t@, open, at - 1, to as int);
            lemma_times_first(t@, close, at - 1, to as int);
        }
        at -= 1;
        let ch = t[at].ch;
        if ch == open {
            opened += 1;
        }
        if ch == close {
            closed += 1;
        }
        if opened > closed {
            return Some(at);
        }
    }
    None
}

/// VI-8. The first place from `at` on where a quotation ends, if the marks are
/// paired from `from` on.
pub(super) fn quote_end(t: &[Cell], quote: char, from: usize, at: usize) -> (r: Option<usize>)
    requires
        from <= at <= t@.len(),
    ensures
        r matches Some(j) ==> spec_next(
            t@,
            Mark::QuoteEnd { quote, from: from as int },
            at as int,
            1,
        ) == Some(j as int) && at <= j < t@.len() && from < j,
        r is None ==> spec_next(
            t@,
            Mark::QuoteEnd { quote, from: from as int },
            at as int,
            1,
        ) is None,
{
    let ghost m = Mark::QuoteEnd { quote, from: from as int };
    let mut open = times(t, quote, from, at) % 2 == 1;
    let mut j = at;
    while j < t.len()
        invariant
            from <= at <= j <= t@.len(),
            m == (Mark::QuoteEnd { quote, from: from as int }),
            open == (spec_times(t@, quote, from as int, j as int) % 2 == 1),
            spec_next(t@, m, j as int, 1) == spec_next(t@, m, at as int, 1),
        decreases t@.len() - j,
    {
        if t[j].ch == quote {
            if open {
                return Some(j);
            }
            open = true;
        }
        j += 1;
    }
    proof {
        reveal_with_fuel(spec_next, 2);
    }
    None
}

} // verus!
