// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Matrix identifiers as drawn (D123, D124, D130): in the monospace face,
//! with each character outside printable ASCII (a control, DEL, or any
//! character above U+007F) escaped as `U+` and its code point on a tint.
//! Which characters are escaped, and how, is the verified core's
//! (`kyubi_core::id_escape`, component 48); this module only splices the
//! core's pieces into the text around them, styles the result and names
//! the escaped characters in tooltips. What it makes is drawn text only,
//! never a label or a snapshot (D92).

use std::ops::Range;

use gpui::{
    Div, HighlightStyle, Hsla, InteractiveElement as _, ParentElement as _, Rems, SharedString,
    Styled as _, StyledText, div, hsla, relative,
};
use kyubi_core::id_escape::escape_identifier;
use kyubi_core::ids::UserId;

use super::head_line::{on_baseline, on_line_baseline};
use super::id_words::{Part, parts, words};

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
    /// The character each escape stands for, beside `escapes`.
    originals: Vec<String>,
    /// Each identifier's bytes in the text given and in `text`, to move a
    /// place in the one to the other.
    moves: Vec<(Range<usize>, Range<usize>)>,
    /// The bytes in `text` that name a person and stand for them, each with
    /// the seed of their colour: what a tooltip draws in it (D706).
    pub(crate) people: Vec<(Range<usize>, u64)>,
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
/// range that is not is drawn as it is.
pub(crate) fn draw_ids(text: &str, at: &[Range<usize>]) -> Drawn {
    let mut drawn = Drawn {
        text: String::with_capacity(text.len()),
        ..Drawn::default()
    };
    let mut from = 0;
    for range in at {
        let (Some(before), Some(id)) = (text.get(from..range.start), text.get(range.clone()))
        else {
            continue;
        };
        drawn.text.push_str(before);
        let start = drawn.text.len();
        for piece in escape_identifier(id) {
            let piece_start = drawn.text.len();
            drawn.text.push_str(&piece.drawn);
            if piece.escaped {
                drawn.escapes.push(piece_start..drawn.text.len());
                drawn.originals.push(piece.original);
            }
        }
        drawn.ids.push(start..drawn.text.len());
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
/// as one identifier when `is_id`, as it is otherwise, and wrapped between
/// words only, so a user ID never breaks (D130).
pub(crate) fn name_or_id(text: &str, is_id: bool) -> Div {
    let whole = 0..text.len();
    let drawn = draw_ids(
        text,
        if is_id {
            std::slice::from_ref(&whole)
        } else {
            &[]
        },
    );
    wrapped(&drawn, &[], "name")
}

/// The same on one line, for a row of a fixed height: what does not fit is
/// cut, a name at its end and a user ID in its localpart, so that its
/// server stays (D125). The caller says how wide it may be.
pub(crate) fn name_on_one_line(text: &str, is_id: bool) -> Div {
    let whole = 0..text.len();
    let ids: &[Range<usize>] = if is_id {
        std::slice::from_ref(&whole)
    } else {
        &[]
    };
    let drawn = draw_ids(text, ids);
    let halves = drawn.ids.first().cloned().and_then(|id| {
        let halves = parts(&drawn.text, &drawn.ids, &id).into_iter().next()?;
        match halves {
            Part::Id { local, server } => Some((local, server)),
            Part::Plain(_) => None,
        }
    });
    let line = div().min_w_0().overflow_hidden().whitespace_nowrap();
    match halves {
        Some((local, server)) => line
            .flex()
            .flex_row()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(styled_part(&drawn, &[], &local))
                    .debug_selector(|| "name-id-0-local".to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .child(styled_part(&drawn, &[], &server))
                    .debug_selector(|| "name-id-0-server".to_owned()),
            )
            .debug_selector(|| "name-id-0".to_owned()),
        None => line
            .text_ellipsis()
            .child(styled(drawn, &[]))
            .debug_selector(|| "name".to_owned()),
    }
}

/// `drawn` as styled text: each identifier in the monospace face, each
/// escape on the tint, and each of `colours` (ranges of `drawn.text`) in
/// its style. The text is cut wherever any of them starts or ends, so each
/// run of it lies wholly inside or outside each, which GPUI's face
/// overrides need. Emoji outside the identifiers take the emoji face
/// (D133); an identifier is drawn escaped, so holds none.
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
    let mono = crate::theme::fonts::code();
    let ids: Vec<(Range<usize>, SharedString)> = drawn
        .ids
        .iter()
        .map(|range| (range.clone(), mono.clone()))
        .collect();
    crate::emoji::styled(SharedString::from(drawn.text), highlights, ids)
}

/// The bytes of `drawn.text` at `range` as drawn, with the identifiers,
/// escapes and `colours` that fall within it.
fn styled_part(
    drawn: &Drawn,
    colours: &[(Range<usize>, HighlightStyle)],
    range: &Range<usize>,
) -> StyledText {
    let within = |r: &Range<usize>| {
        let start = r.start.max(range.start);
        let end = r.end.min(range.end);
        (start < end).then(|| start - range.start..end - range.start)
    };
    let part = Drawn {
        text: drawn.text.get(range.clone()).unwrap_or_default().to_owned(),
        ids: drawn.ids.iter().filter_map(within).collect(),
        escapes: drawn.escapes.iter().filter_map(within).collect(),
        ..Drawn::default()
    };
    let colours: Vec<(Range<usize>, HighlightStyle)> = colours
        .iter()
        .filter_map(|(r, style)| Some((within(r)?, *style)))
        .collect();
    styled(part, &colours)
}

/// `drawn` laid out to wrap between words only, never inside an
/// identifier (D130): an identifier that does not fit at the end of a line
/// moves to the next one whole, and one wider than a whole line keeps its
/// server part and cuts its localpart short, as a sender line's user ID
/// does (D125). Every part stands on the baseline a line of the text style
/// has, so the sans words and the monospace identifiers share one device
/// pixel row. `name` names the parts for the tests: the whole is `name`,
/// an identifier `{name}-id-{n}`, its halves `-local` and `-server`.
pub(crate) fn wrapped(
    drawn: &Drawn,
    colours: &[(Range<usize>, HighlightStyle)],
    name: &str,
) -> Div {
    wrapped_on(drawn, colours, name, None)
}

/// [`wrapped`] with each line's baseline at `baseline` below its top, or
/// where the text style has it for `None`: for texts of two sizes side by
/// side in lines of one height.
pub(crate) fn wrapped_on(
    drawn: &Drawn,
    colours: &[(Range<usize>, HighlightStyle)],
    name: &str,
    baseline: Option<Rems>,
) -> Div {
    let mut ids = 0;
    let mut lines = div().flex().flex_col().min_w_0();
    for line in words(&drawn.text, &drawn.ids) {
        let mut row = div().flex().flex_row().flex_wrap().min_w_0();
        for word in line {
            let mut boxed = div()
                .flex()
                .flex_row()
                .min_w_0()
                .max_w(relative(1.))
                .whitespace_nowrap();
            for part in parts(&drawn.text, &drawn.ids, &word) {
                let piece = |range: &Range<usize>| {
                    let at = range.start;
                    let name = name.to_owned();
                    let text = styled_part(drawn, colours, range);
                    let probe = move || format!("{name}-at-{at}");
                    match baseline {
                        Some(baseline) => on_baseline(text, baseline, probe),
                        None => on_line_baseline(text, probe),
                    }
                };
                boxed = boxed.child(match part {
                    Part::Plain(range) => div().flex_none().child(piece(&range)),
                    Part::Id { local, server } => {
                        let id = format!("{name}-id-{ids}");
                        ids += 1;
                        let (at_local, at_server) = (format!("{id}-local"), format!("{id}-server"));
                        div()
                            .flex()
                            .flex_row()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(piece(&local).cut_as_mono())
                                    .debug_selector(move || at_local),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .child(piece(&server))
                                    .debug_selector(move || at_server),
                            )
                            .debug_selector(move || id)
                    }
                });
            }
            row = row.child(boxed);
        }
        lines = lines.child(row);
    }
    let name = name.to_owned();
    lines.debug_selector(move || name)
}

/// The text of a tooltip that names identifiers (D130): the text as drawn
/// and, where any of them holds an escape, one line for each character
/// escaped in them, once and in order: its escape as the core draws it, in
/// the monospace face on the tint, then its Unicode name. The identifiers
/// are not written out: a line feed in one would forge a line of the
/// tooltip, and a direction control would reorder it.
pub(crate) fn tip_text(text: &str, at: &[Range<usize>]) -> Drawn {
    let mut drawn = draw_ids(text, at);
    drawn.people = drawn
        .moves
        .iter()
        .filter_map(|(given, at)| {
            let id = text.get(given.clone())?;
            UserId::parse(id).ok()?;
            Some((at.clone(), kyubi_matrix::account::avatars::seed(id)))
        })
        .collect();
    let mut named: Vec<&str> = Vec::new();
    let escapes: Vec<(Range<usize>, String)> = drawn
        .escapes
        .iter()
        .cloned()
        .zip(drawn.originals.iter().cloned())
        .collect();
    for (range, original) in &escapes {
        if named.contains(&original.as_str()) {
            continue;
        }
        named.push(original.as_str());
        let Some(escape) = drawn.text.get(range.clone()).map(str::to_owned) else {
            continue;
        };
        drawn.text.push('\n');
        let start = drawn.text.len();
        drawn.text.push_str(&escape);
        drawn.ids.push(start..drawn.text.len());
        drawn.escapes.push(start..drawn.text.len());
        if let Some(name) = original.chars().next().and_then(char_name) {
            drawn.text.push(' ');
            drawn.text.push_str(&name);
        }
    }
    drawn
}

/// The Unicode name of `c`, or for a control, which has none, its first
/// `control` alias in Unicode 17.0's `NameAliases.txt` (`figment` for the
/// three C1 code points without one). Unicode data, looked up in a
/// library's tables (EX-3); `None` for a code point with neither.
fn char_name(c: char) -> Option<String> {
    let code = u32::from(c);
    let alias = match code {
        0..=0x1F => usize::try_from(code).ok(),
        0x7F..=0x9F => usize::try_from(code - 0x7F + 0x20).ok(),
        _ => None,
    };
    match alias {
        Some(at) => CONTROL_ALIASES.get(at).map(|alias| (*alias).to_owned()),
        None => unicode_names2::name(c).map(|name| name.to_string()),
    }
}

/// The aliases of U+0000 to U+001F and then U+007F to U+009F, generated
/// from Unicode 17.0's `NameAliases.txt` (2025-04-23): each code point's
/// first `control` alias, else its first `figment`.
const CONTROL_ALIASES: [&str; 65] = [
    "NULL",
    "START OF HEADING",
    "START OF TEXT",
    "END OF TEXT",
    "END OF TRANSMISSION",
    "ENQUIRY",
    "ACKNOWLEDGE",
    "ALERT",
    "BACKSPACE",
    "CHARACTER TABULATION",
    "LINE FEED",
    "LINE TABULATION",
    "FORM FEED",
    "CARRIAGE RETURN",
    "SHIFT OUT",
    "SHIFT IN",
    "DATA LINK ESCAPE",
    "DEVICE CONTROL ONE",
    "DEVICE CONTROL TWO",
    "DEVICE CONTROL THREE",
    "DEVICE CONTROL FOUR",
    "NEGATIVE ACKNOWLEDGE",
    "SYNCHRONOUS IDLE",
    "END OF TRANSMISSION BLOCK",
    "CANCEL",
    "END OF MEDIUM",
    "SUBSTITUTE",
    "ESCAPE",
    "INFORMATION SEPARATOR FOUR",
    "INFORMATION SEPARATOR THREE",
    "INFORMATION SEPARATOR TWO",
    "INFORMATION SEPARATOR ONE",
    "DELETE",
    "PADDING CHARACTER",
    "HIGH OCTET PRESET",
    "BREAK PERMITTED HERE",
    "NO BREAK HERE",
    "INDEX",
    "NEXT LINE",
    "START OF SELECTED AREA",
    "END OF SELECTED AREA",
    "CHARACTER TABULATION SET",
    "CHARACTER TABULATION WITH JUSTIFICATION",
    "LINE TABULATION SET",
    "PARTIAL LINE FORWARD",
    "PARTIAL LINE BACKWARD",
    "REVERSE LINE FEED",
    "SINGLE SHIFT TWO",
    "SINGLE SHIFT THREE",
    "DEVICE CONTROL STRING",
    "PRIVATE USE ONE",
    "PRIVATE USE TWO",
    "SET TRANSMIT STATE",
    "CANCEL CHARACTER",
    "MESSAGE WAITING",
    "START OF GUARDED AREA",
    "END OF GUARDED AREA",
    "START OF STRING",
    "SINGLE GRAPHIC CHARACTER INTRODUCER",
    "SINGLE CHARACTER INTRODUCER",
    "CONTROL SEQUENCE INTRODUCER",
    "STRING TERMINATOR",
    "OPERATING SYSTEM COMMAND",
    "PRIVACY MESSAGE",
    "APPLICATION PROGRAM COMMAND",
];

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::super::id_words::{Part, parts, words};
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

    /// D130: a tooltip naming an escaped identifier says it as drawn and
    /// then names each escaped character on a line of its own, its escape
    /// in the monospace face on the tint, then its Unicode name; the
    /// identifier as written never appears. One that names only ASCII
    /// identifiers says nothing more.
    #[test]
    fn a_tooltip_names_each_escaped_character() {
        let text = "Sent by @m\u{430}ra:x";
        let tip = tip_text(text, &[at(8, text.len())]);
        assert_eq!(
            tip.text,
            "Sent by @mU+0430ra:x\nU+0430 CYRILLIC SMALL LETTER A"
        );
        assert_eq!(tip.ids, [at(8, 20), at(21, 27)]);
        assert_eq!(tip.escapes, [at(10, 16), at(21, 27)]);
        assert!(!tip.text.contains('\u{430}'));
        let plain = tip_text("Sent by @mara:x", &[at(8, 15)]);
        assert_eq!(plain.text, "Sent by @mara:x");
    }

    /// D706: a tooltip knows the people its user IDs name, each by the
    /// colour of the ID as written over all of it as drawn, and takes no
    /// room's address and no other text for a person.
    #[test]
    fn a_tooltip_knows_whom_it_names() {
        let (user, room) = ("@m\u{430}ra:x", "#mara:x");
        let text = format!("{user} in {room}");
        let of = |id: &str| {
            let start = text.find(id).unwrap_or(0);
            start..start + id.len()
        };
        let tip = tip_text(&text, &[of(user), of(room)]);
        let seed = kyubi_matrix::account::avatars::seed(user);
        assert_eq!(tip.people, [(at(0, 12), seed)]);
        assert_eq!(tip.text.get(at(0, 12)), Some("@mU+0430ra:x"));
        assert_eq!(tip_text("@mara:x", &[]).people, []);
        let part = tip_text("Mara", &[at(0, 4)]);
        assert!(part.people.is_empty(), "no user ID");
    }

    /// D130: a control has no Unicode name, so the tooltip gives its
    /// alias; a character the identifier holds twice is named once, in
    /// the order it first comes.
    #[test]
    fn a_tooltip_names_controls_by_alias_and_each_character_once() {
        let id = "@a\u{200b}b\tc\u{200b}:x";
        let tip = tip_text(id, &[at(0, id.len())]);
        assert_eq!(
            tip.text,
            "@aU+200BbU+0009cU+200B:x\nU+200B ZERO WIDTH SPACE\nU+0009 CHARACTER TABULATION"
        );
    }

    /// D130: a line feed, a NUL, DEL and a C1 control in an identifier
    /// add no line to the tooltip of their own: each is a named escape on
    /// the line the tooltip gives it, and the tooltip holds no control.
    #[test]
    fn controls_in_an_identifier_forge_no_tooltip_line() {
        let id = "@a\nNext line\u{0}\u{7f}\u{85}:x";
        let tip = tip_text(id, &[at(0, id.len())]);
        let lines: Vec<&str> = tip.text.lines().collect();
        assert_eq!(
            lines,
            [
                "@aU+000ANext lineU+0000U+007FU+0085:x",
                "U+000A LINE FEED",
                "U+0000 NULL",
                "U+007F DELETE",
                "U+0085 NEXT LINE",
            ]
        );
        assert!(!tip.text.chars().any(|c| c != '\n' && c.is_control()));
    }

    /// D130: a code point with no name, unassigned in Unicode 17.0, is
    /// listed by its escape alone.
    #[test]
    fn an_unnamed_code_point_is_listed_by_its_escape() {
        let id = "@a\u{378}:x";
        let tip = tip_text(id, &[at(0, id.len())]);
        assert_eq!(tip.text, "@aU+0378:x\nU+0378");
    }

    /// D130: a wrapped text breaks only where a space is followed by
    /// anything else outside every identifier, and at a line feed: an
    /// identifier with a space in it is one word, punctuation after it
    /// clings to it, and each identifier parts where its server part
    /// starts.
    #[test]
    fn a_wrapped_text_breaks_between_words_only() {
        let text = "To @a b:x, and #r:y\nnext  line";
        let id = text.find('@').unwrap_or(0);
        let room = text.find('#').unwrap_or(0);
        let drawn = draw_ids(text, &[at(id, id + 6), at(room, room + 4)]);
        let lines: Vec<Vec<&str>> = words(&drawn.text, &drawn.ids)
            .iter()
            .map(|line| {
                line.iter()
                    .map(|word| drawn.text.get(word.clone()).unwrap_or_default())
                    .collect()
            })
            .collect();
        assert_eq!(
            lines,
            [
                vec!["To ", "@a b:x, ", "and ", "#r:y"],
                vec!["next  ", "line"]
            ]
        );
        assert_eq!(
            parts(&drawn.text, &drawn.ids, &at(3, 12)),
            [
                Part::Id {
                    local: at(3, 7),
                    server: at(7, 9)
                },
                Part::Plain(at(9, 12)),
            ]
        );
    }
}
