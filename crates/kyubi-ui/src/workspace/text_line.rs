// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One row of a text file as it is drawn (D570), in the timeline's card and
//! in the media viewer: a tab as the spaces to its next stop, and a character
//! that cannot be seen as its name in a colour of its own. Which characters
//! those are is the core's answer (`kyubi_core::text_file::char_shown`).
//!
//! What is copied is the file's own text: the row knows which stretch of it
//! each stretch it draws stands for.

use std::ops::Range;

use gpui::{HighlightStyle, SharedString, StyledText};
use kyubi_core::text_file::{CharShown, char_name, char_shown};

use super::rich_rows::syntax_style;
use crate::syntax::Syntax;
use crate::theme::Tokens;

/// How many cells there are from one tab stop to the next, as the core
/// counts them (TF-14).
const TAB: usize = 4;

/// A stretch of a drawn row and the stretch of the row's own text it stands
/// for, which is the same text where `same`.
struct Piece {
    drawn: Range<usize>,
    own: Range<usize>,
    same: bool,
}

/// A row, ready to draw.
pub(super) struct Line {
    pub(super) text: SharedString,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    pieces: Vec<Piece>,
}

/// The row `own`, which stands at `at` of its file and has `before` before it
/// in its line, in the colours `classes` give the file, in order.
pub(super) fn line(
    own: &str,
    at: usize,
    before: Option<char>,
    classes: &[(Range<usize>, Syntax)],
    t: &Tokens,
) -> Line {
    let mut text = String::with_capacity(own.len());
    let mut pieces: Vec<Piece> = Vec::new();
    let mut styles: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let named = HighlightStyle {
        color: Some(t.danger),
        ..HighlightStyle::default()
    };
    let mut before = before;
    let mut column = 0;
    let mut classes = classes.iter().peekable();
    for (place, c) in own.char_indices() {
        let from = text.len();
        let (same, style) = match char_shown(c, before) {
            CharShown::Itself => {
                text.push(c);
                column += 1;
                let here = at + place;
                while classes.next_if(|(range, _)| range.end <= here).is_some() {}
                let class = classes.peek().filter(|(range, _)| range.start <= here);
                (true, class.map(|(_, class)| syntax_style(*class, t)))
            }
            CharShown::Tab => {
                let to = (column / TAB + 1) * TAB;
                text.extend(std::iter::repeat_n(' ', to - column));
                column = to;
                (false, None)
            }
            CharShown::Named => {
                let name = char_name(c);
                column += name.len();
                text.push_str(&name);
                (false, Some(named))
            }
        };
        before = Some(c);
        let drawn = from..text.len();
        let own = place..place + c.len_utf8();
        match pieces.last_mut() {
            Some(last) if same && last.same => {
                last.drawn.end = drawn.end;
                last.own.end = own.end;
            }
            _ => pieces.push(Piece {
                drawn: drawn.clone(),
                own,
                same,
            }),
        }
        if let Some(style) = style {
            match styles.last_mut() {
                Some((range, was)) if range.end == drawn.start && *was == style => {
                    range.end = drawn.end;
                }
                _ => styles.push((drawn, style)),
            }
        }
    }
    Line {
        text: text.into(),
        styles,
        pieces,
    }
}

impl Line {
    /// The row to draw: in the monospace face of what holds it, with its
    /// emoji in theirs.
    pub(super) fn styled(&self) -> StyledText {
        crate::emoji::styled(self.text.clone(), self.styles.clone(), Vec::new())
    }

    /// The stretch of the row's own text that what is drawn at `drawn` stands
    /// for: all of a character of which a part of the name is taken.
    pub(super) fn own(&self, drawn: &Range<usize>) -> Range<usize> {
        if drawn.is_empty() {
            return 0..0;
        }
        let mut taken = self
            .pieces
            .iter()
            .filter(|piece| piece.drawn.start < drawn.end && drawn.start < piece.drawn.end)
            .map(|piece| {
                if piece.same {
                    let into = |at: usize| piece.own.start + at - piece.drawn.start;
                    let from = into(drawn.start.max(piece.drawn.start));
                    from..into(drawn.end.min(piece.drawn.end))
                } else {
                    piece.own.clone()
                }
            });
        let Some(first) = taken.next() else {
            return 0..0;
        };
        first.start..taken.next_back().map_or(first.end, |last| last.end)
    }
}

#[cfg(test)]
mod tests {
    use super::line;
    use crate::syntax::Syntax;
    use crate::theme::Tokens;
    use kyubi_core::appearance::ThemeMode;

    #[test]
    fn a_row_names_what_cannot_be_seen_and_copies_what_is_there() {
        let own = "a\t\u{202e}b\u{0}狐";
        let row = line(own, 0, None, &[], &Tokens::for_look(ThemeMode::Dark));
        assert_eq!(row.text.as_ref(), "a   [U+202E]b[U+0000]狐");
        let said = |from: &str, to: &str| {
            let start = row.text.find(from).expect("it is drawn");
            let end = row.text.find(to).expect("it is drawn") + to.len();
            own.get(row.own(&(start..end))).expect("whole characters")
        };
        assert_eq!(said("a", "狐"), own);
        assert_eq!(said("202", "b"), "\u{202e}b");
        assert_eq!(said("  ", " "), "\t");
        assert_eq!(said("b", "b"), "b");
        assert_eq!(row.own(&(3..3)), 0..0);
    }

    #[test]
    fn a_row_takes_the_colours_of_its_part_of_the_file() {
        let t = Tokens::for_look(ThemeMode::Dark);
        let classes = [(0..3, Syntax::Comment), (8..13, Syntax::Keyword)];
        let row = line("\tfn x", 6, None, &classes, &t);
        assert_eq!(row.text.as_ref(), "    fn x");
        let ranges: Vec<_> = row.styles.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [std::ops::Range { start: 5, end: 8 }]);
    }

    /// Whatever stands in a file, its row has a place in it for everything it
    /// draws, in order.
    #[test]
    fn every_stretch_of_a_row_stands_for_whole_characters() {
        let own = "x\u{200d}\u{200d}👩\u{200d}💻\t\t\u{fe0f}é\u{7f}";
        let row = line(own, 0, Some('x'), &[], &Tokens::for_look(ThemeMode::Dark));
        let ends: Vec<usize> = (0..=row.text.len())
            .filter(|at| row.text.is_char_boundary(*at))
            .collect();
        for (i, from) in ends.iter().enumerate() {
            for to in ends.get(i..).unwrap_or_default() {
                assert!(own.get(row.own(&(*from..*to))).is_some());
            }
        }
        assert_eq!(row.own(&(0..row.text.len())), 0..own.len());
    }
}
