// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Matrix identifiers as drawn (D123, D124): in the monospace face, with
//! each character outside ASCII escaped as `U+` and its code point on a
//! tint. Which characters are escaped, and how, is the verified core's
//! (`kyubi_core::id_escape`, component 48); this module only splices the
//! core's pieces into the text around them and styles the result. What it
//! makes is drawn text only, never a label or a snapshot (D92).

use std::ops::Range;

use gpui::{HighlightStyle, Hsla, SharedString, StyledText, hsla};
use kyubi_core::id_escape::escape_identifier;

use crate::assets::MONO;

/// The tint under an escaped character: a grey at a quarter strength,
/// which shows on the light and the dark themes alike.
const TINT: Hsla = hsla(0., 0., 0.5, 0.25);

/// A text with the identifiers in it as drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Drawn {
    /// The text, each identifier in it replaced by its drawn pieces.
    pub(crate) text: String,
    /// Each identifier's bytes in `text`, in order.
    pub(crate) ids: Vec<Range<usize>>,
    /// Each escape's bytes in `text`, in order.
    pub(crate) escapes: Vec<Range<usize>>,
    /// For each identifier, in order, whether the core escaped any of it.
    pub(crate) escaped_ids: Vec<bool>,
    /// Each identifier's bytes in the text given and in `text`, to move a
    /// place in the one to the other.
    moves: Vec<(Range<usize>, Range<usize>)>,
}

impl Drawn {
    /// Whether any character was escaped.
    pub(crate) fn escaped(&self) -> bool {
        !self.escapes.is_empty()
    }

    /// Where byte `at` of the text given stands in `text`: shifted by what
    /// the identifiers before it grew by. A place inside an identifier
    /// moves to the identifier's end.
    pub(crate) fn moved(&self, at: usize) -> usize {
        let mut shift: isize = 0;
        for (given, drawn) in &self.moves {
            if at <= given.start {
                break;
            }
            if at < given.end {
                return drawn.end;
            }
            shift = drawn.end.cast_signed() - given.end.cast_signed();
        }
        at.saturating_add_signed(shift)
    }

    /// A range of the text given, moved into `text`.
    pub(crate) fn moved_range(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.moved(range.start);
        // An identifier that ends the range keeps all of its drawn text.
        let end = self
            .moves
            .iter()
            .find(|(given, _)| given.end == range.end)
            .map_or_else(|| self.moved(range.end), |(_, drawn)| drawn.end);
        start..end
    }
}

/// `text` with the identifiers at `at` drawn as the core escapes them.
/// `at` holds byte ranges of `text` in order, without overlaps, each on
/// character boundaries, as `navigator_view::id_ranges` gives them; a
/// range that is not is drawn as it is and counts as not escaped.
pub(crate) fn draw_ids(text: &str, at: &[Range<usize>]) -> Drawn {
    let mut drawn = Drawn {
        text: String::with_capacity(text.len()),
        ..Drawn::default()
    };
    let mut from = 0;
    for range in at {
        let (Some(before), Some(id)) = (text.get(from..range.start), text.get(range.clone()))
        else {
            // Kept in step with `at`, which `tip_text` reads beside it.
            drawn.escaped_ids.push(false);
            continue;
        };
        drawn.text.push_str(before);
        let start = drawn.text.len();
        let mut escaped = false;
        for piece in escape_identifier(id) {
            let piece_start = drawn.text.len();
            drawn.text.push_str(&piece.drawn);
            if piece.escaped {
                drawn.escapes.push(piece_start..drawn.text.len());
                escaped = true;
            }
        }
        drawn.ids.push(start..drawn.text.len());
        drawn.escaped_ids.push(escaped);
        drawn.moves.push((range.clone(), start..drawn.text.len()));
        from = range.end;
    }
    drawn.text.push_str(text.get(from..).unwrap_or_default());
    drawn
}

/// One identifier, all of `id`, as drawn.
pub(crate) fn draw_id(id: &str) -> Drawn {
    draw_ids(id, std::slice::from_ref(&(0..id.len())))
}

/// A name that is a user ID for want of a display name, or is not: drawn
/// as one identifier when `is_id`, as it is otherwise.
pub(crate) fn name_or_id(text: &str, is_id: bool) -> StyledText {
    let whole = 0..text.len();
    styled(
        draw_ids(
            text,
            if is_id {
                std::slice::from_ref(&whole)
            } else {
                &[]
            },
        ),
        &[],
    )
}

/// `drawn` as styled text: each identifier in the monospace face, each
/// escape on the tint, and each of `colours` (ranges of `drawn.text`) in
/// its style. The text is cut wherever any of them starts or ends, so each
/// run of it lies wholly inside or outside each, which GPUI's face
/// overrides need.
pub(crate) fn styled(drawn: Drawn, colours: &[(Range<usize>, HighlightStyle)]) -> StyledText {
    let mut cuts: Vec<usize> = drawn
        .ids
        .iter()
        .chain(&drawn.escapes)
        .chain(colours.iter().map(|(range, _)| range))
        .flat_map(|range| [range.start, range.end])
        .filter(|at| *at <= drawn.text.len())
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let highlights: Vec<(Range<usize>, HighlightStyle)> = cuts
        .windows(2)
        .filter_map(|pair| {
            let part = pair.first().copied()?..pair.get(1).copied()?;
            let mut style = colours
                .iter()
                .find(|(range, _)| range.start <= part.start && part.end <= range.end)
                .map_or_else(HighlightStyle::default, |(_, style)| *style);
            if drawn
                .escapes
                .iter()
                .any(|range| range.start <= part.start && part.end <= range.end)
            {
                style.background_color = Some(TINT);
            }
            Some((part, style))
        })
        .collect();
    let mono = SharedString::from(MONO);
    let ids: Vec<(Range<usize>, SharedString)> = drawn
        .ids
        .iter()
        .map(|range| (range.clone(), mono.clone()))
        .collect();
    StyledText::new(SharedString::from(drawn.text))
        .with_highlights(highlights)
        .with_font_family_overrides(ids)
}

/// The text of a tooltip that names identifiers: the text as drawn and,
/// where any of them holds an escape, a line with each such identifier as
/// written, in the monospace face (D124).
pub(crate) fn tip_text(text: &str, at: &[Range<usize>]) -> Drawn {
    let mut drawn = draw_ids(text, at);
    let written: Vec<&str> = at
        .iter()
        .zip(drawn.escaped_ids.clone())
        .filter(|(_, escaped)| *escaped)
        .filter_map(|(range, _)| text.get(range.clone()))
        .collect();
    if !written.is_empty() {
        drawn.text.push_str("\nAs written: ");
        for (i, id) in written.into_iter().enumerate() {
            if i > 0 {
                drawn.text.push_str(", ");
            }
            let start = drawn.text.len();
            drawn.text.push_str(id);
            drawn.ids.push(start..drawn.text.len());
        }
    }
    drawn
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{draw_id, draw_ids, tip_text};

    /// A byte range, written apart from an array literal.
    const fn at(start: usize, end: usize) -> Range<usize> {
        start..end
    }

    /// D124: a user ID with a Cyrillic `а` where a Latin `a` would be is
    /// drawn with that one character escaped on the tint, and the rest as
    /// it is.
    #[test]
    fn a_look_alike_user_id_is_drawn_escaped() {
        let drawn = draw_id("@m\u{430}ra:example.org");
        assert_eq!(drawn.text, "@mU+0430ra:example.org");
        assert_eq!(drawn.escapes, [at(2, 8)]);
        assert_eq!(drawn.ids, [at(0, drawn.text.len())]);
        assert!(drawn.escaped());
    }

    /// D124: an identifier of ASCII alone is drawn as it is, with nothing
    /// on the tint.
    #[test]
    fn an_ascii_user_id_is_drawn_unchanged() {
        for id in ["@mara:example.org", "#room:example.org", "example.org"] {
            let drawn = draw_id(id);
            assert_eq!(drawn.text, id);
            assert!(!drawn.escaped(), "{id}");
            assert_eq!(drawn.ids, [at(0, id.len())]);
        }
    }

    /// The words around the identifiers stay as they are, and a place in
    /// the text given moves past what the identifiers before it grew by,
    /// so a colour over an identifier still covers all of it.
    #[test]
    fn the_text_around_identifiers_moves_with_them() {
        let text = "To \u{e9}t\u{e9} #r\u{43e}om:x from @a:x";
        let room = 9..text.find(" from").unwrap_or(0);
        let user = text.find('@').unwrap_or(0)..text.len();
        let drawn = draw_ids(text, &[room.clone(), user.clone()]);
        assert_eq!(drawn.text, "To \u{e9}t\u{e9} #rU+043Eom:x from @a:x");
        assert_eq!(drawn.moved_range(&room), 9..21);
        assert_eq!(drawn.moved_range(&user), 27..31);
        assert_eq!(drawn.escapes, [at(11, 17)]);
        assert_eq!(drawn.moved(0), 0);
    }

    /// D124: a tooltip naming an escaped identifier says it as drawn and
    /// then as written; one that names only ASCII identifiers says nothing
    /// more.
    #[test]
    fn a_tooltip_shows_an_escaped_identifier_as_written() {
        let text = "Sent by @m\u{430}ra:x";
        let tip = tip_text(text, &[at(8, text.len())]);
        assert_eq!(tip.text, "Sent by @mU+0430ra:x\nAs written: @m\u{430}ra:x");
        assert_eq!(tip.ids.len(), 2);
        let plain = tip_text("Sent by @mara:x", &[at(8, 15)]);
        assert_eq!(plain.text, "Sent by @mara:x");
    }
}
