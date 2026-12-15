// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Formatted text and its spoilers: what a fallback row shows of the
//! representation it names, and which rows take the spoiler toggle.
//!
//! Component 31 of [verification.md](../../../../docs/verification.md),
//! properties RN-12, RN-14 and RN-15. The generic fallback shows an event's
//! `m.text` by one representation ([`fallback_row`](super::fallback_row),
//! RN-6). A representation that is not `text/plain` "goes through the
//! rich-text sanitizer", and "the row shows the text the sanitizer keeps,
//! with each spoiler masked"
//! ([features-and-mscs.md](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
//! `timeline::ToggleSpoilers` reveals a row's spoilers and masks them again
//! ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-timeline)).
//! The shell asks here (D15):
//!
//! - [`formatted_text`]: what a fallback row shows of its representation: the
//!   representation as it is, a placeholder, or the sanitizer's text with its
//!   spoilers masked or in the clear (RN-12);
//! - [`spoiler_text`]: which text of a row the toggle reads: none, the
//!   message's formatted body, or the representation the fallback shows
//!   (RN-14);
//! - [`toggle_taken`]: whether the row takes the toggle, once that text is
//!   parsed (RN-15).
//!
//! Parsing and sanitizing a text, and masking a spoiler's characters, stay
//! with the shell and the sanitizer (HS-1 to HS-8). Nothing here holds
//! message content: the inputs are kinds and flags.
use super::{FallbackReason, FallbackRow};
use vstd::prelude::*;

verus! {

/// RN-12. What a fallback row shows of the representation it names. A
/// `text/plain` representation as it is. Any other is read as HTML: a
/// placeholder until its parse is in, another when the sanitizer kept
/// nothing, and otherwise the sanitizer's text, with its spoilers masked
/// unless the row's panel revealed them. A text that holds no spoiler has
/// nothing to mask.
pub closed spec fn spec_formatted_text(
    kind: TextKind,
    parse: ParsedText,
    revealed: bool,
) -> FormattedText {
    match kind {
        TextKind::Plain => FormattedText::AsIs,
        TextKind::Html | TextKind::Other => match parse {
            ParsedText::NotIn => FormattedText::Pending,
            ParsedText::Nothing => FormattedText::Empty,
            ParsedText::Text { spoiler } => if spoiler && !revealed {
                FormattedText::Masked
            } else {
                FormattedText::Clear
            },
        },
    }
}

/// What a representation of an `m.text` is, by its `mimetype`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    /// `text/plain`, and a representation that names no `mimetype`.
    Plain,
    /// `text/html`.
    Html,
    /// Any other `mimetype`.
    Other,
}

/// What the parse of a formatted text gave: of a message's formatted body,
/// or of a representation that is not `text/plain`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ParsedText {
    /// The parse is not in: it was not asked for, or has not answered.
    NotIn,
    /// The sanitizer kept nothing of the text.
    Nothing,
    /// The sanitizer kept some text.
    Text {
        /// Whether the kept text holds a spoiler.
        spoiler: bool,
    },
}

/// What a fallback row shows of the representation it names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormattedText {
    /// The representation's text as it is.
    AsIs,
    /// The placeholder of a text whose parse is not in ("Formatted text").
    Pending,
    /// The placeholder of a text the sanitizer kept nothing of ("Formatted
    /// text with nothing to show").
    Empty,
    /// The sanitizer's text, each spoiler masked.
    Masked,
    /// The sanitizer's text in the clear.
    Clear,
}

/// Decides what a fallback row shows of the representation it names, from
/// the representation's kind, what its parse gave, and whether the row's
/// panel has the row's spoilers revealed.
///
/// RN-12: a `text/plain` representation is shown as it is and no other is; a
/// formatted one shows a placeholder until its parse is in and another when
/// the sanitizer kept nothing; and its text is shown with each spoiler
/// masked until the panel reveals the row. Two readings the owner has not
/// confirmed are built in, as `kyubi-ui` had them on 2026-12-13: every
/// representation that is not `text/plain` is read as HTML, whatever its
/// `mimetype`; and the placeholder, not the representation's own text,
/// stands in while the parse is not in. No precondition and no panic.
pub fn formatted_text(kind: TextKind, parse: ParsedText, revealed: bool) -> (text: FormattedText)
    ensures
        text == spec_formatted_text(kind, parse, revealed),
        text is AsIs <==> kind is Plain,
        // Reading: the placeholder stands in until the parse is in.
        text is Pending <==> !(kind is Plain) && parse is NotIn,
        text is Empty <==> !(kind is Plain) && parse is Nothing,
        // A spoiler is masked until the panel reveals the row.
        text is Masked <==> !(kind is Plain) && parse == (ParsedText::Text { spoiler: true })
            && !revealed,
        text is Clear <==> !(kind is Plain) && (parse == (ParsedText::Text { spoiler: false }) || (
        parse == (ParsedText::Text { spoiler: true }) && revealed)),
        // Reading: any other `mimetype` is read as HTML is.
        kind is Other ==> text == spec_formatted_text(TextKind::Html, parse, revealed),
{
    match kind {
        TextKind::Plain => FormattedText::AsIs,
        TextKind::Html | TextKind::Other => match parse {
            ParsedText::NotIn => FormattedText::Pending,
            ParsedText::Nothing => FormattedText::Empty,
            ParsedText::Text { spoiler } => {
                if spoiler && !revealed {
                    FormattedText::Masked
                } else {
                    FormattedText::Clear
                }
            },
        },
    }
}

/// RN-12, in values: a plain representation whatever else holds, and each
/// state of a formatted one's parse, masked and revealed.
pub proof fn lemma_rn12_cases()
    ensures
        spec_formatted_text(TextKind::Plain, ParsedText::NotIn, false) == FormattedText::AsIs,
        spec_formatted_text(TextKind::Plain, ParsedText::Text { spoiler: true }, true)
            == FormattedText::AsIs,
        spec_formatted_text(TextKind::Html, ParsedText::NotIn, false) == FormattedText::Pending,
        spec_formatted_text(TextKind::Html, ParsedText::NotIn, true) == FormattedText::Pending,
        spec_formatted_text(TextKind::Html, ParsedText::Nothing, false) == FormattedText::Empty,
        spec_formatted_text(TextKind::Html, ParsedText::Nothing, true) == FormattedText::Empty,
        spec_formatted_text(TextKind::Html, ParsedText::Text { spoiler: true }, false)
            == FormattedText::Masked,
        spec_formatted_text(TextKind::Html, ParsedText::Text { spoiler: true }, true)
            == FormattedText::Clear,
        spec_formatted_text(TextKind::Html, ParsedText::Text { spoiler: false }, false)
            == FormattedText::Clear,
        spec_formatted_text(TextKind::Html, ParsedText::Text { spoiler: false }, true)
            == FormattedText::Clear,
        spec_formatted_text(TextKind::Other, ParsedText::NotIn, false) == FormattedText::Pending,
        spec_formatted_text(TextKind::Other, ParsedText::Text { spoiler: true }, false)
            == FormattedText::Masked,
{
}

/// RN-12. A spoiler is in the clear only by the panel's reveal: a text that
/// holds a spoiler is shown in the clear only when the panel revealed the
/// row; the reveal changes what is shown exactly for a formatted
/// representation whose kept text holds a spoiler; a representation that is
/// not `text/plain` is never shown as it is, whatever its parse; and a
/// representation of another `mimetype` is shown as an HTML one is.
pub proof fn lemma_rn12_a_spoiler_is_clear_only_when_revealed(
    kind: TextKind,
    parse: ParsedText,
    revealed: bool,
)
    ensures
        spec_formatted_text(kind, ParsedText::Text { spoiler: true }, revealed) is Clear
            ==> revealed,
        spec_formatted_text(kind, parse, true) != spec_formatted_text(kind, parse, false) <==> !(
        kind is Plain) && parse == (ParsedText::Text { spoiler: true }),
        !(kind is Plain) ==> !(spec_formatted_text(kind, parse, revealed) is AsIs),
        spec_formatted_text(TextKind::Other, parse, revealed) == spec_formatted_text(
            TextKind::Html,
            parse,
            revealed,
        ),
{
}

/// RN-14. Which text of a row `timeline::ToggleSpoilers` reads. None on a
/// panel that is no timeline panel. On a timeline panel: the formatted body
/// of a message the core timeline draws, if it has one; none of a row a
/// renderer holds; and of a row the generic fallback draws, the
/// representation it shows when the row is its `m.text` row and that
/// representation is not `text/plain`, but none when the fallback stands in
/// for a renderer that could not parse the row.
pub closed spec fn spec_spoiler_text(
    timeline_panel: bool,
    drawer: RowDrawer,
    formatted_body: bool,
    kind: TextKind,
) -> SpoilerText {
    if !timeline_panel {
        SpoilerText::None
    } else {
        match drawer {
            RowDrawer::Timeline => if formatted_body {
                SpoilerText::FormattedBody
            } else {
                SpoilerText::None
            },
            RowDrawer::Renderer => SpoilerText::None,
            RowDrawer::Fallback { reason, row } => match row {
                FallbackRow::Text(at) => if reason is ParseFailed || kind is Plain {
                    SpoilerText::None
                } else {
                    SpoilerText::Representation(at)
                },
                _ => SpoilerText::None,
            },
        }
    }
}

/// RN-15. Whether a row takes `timeline::ToggleSpoilers`: the toggle reads a
/// text of the row, and the sanitizer kept a spoiler of it.
pub closed spec fn spec_toggle_taken(text: SpoilerText, parse: ParsedText) -> bool {
    !(text is None) && parse == (ParsedText::Text { spoiler: true })
}

/// What draws a row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowDrawer {
    /// The core timeline: the row is not looked up in the renderer registry.
    Timeline,
    /// The renderer that holds the row's key, as RN-2 answers before the
    /// renderer has read the row.
    Renderer,
    /// The generic fallback.
    Fallback {
        /// Why the row goes to the fallback.
        reason: FallbackReason,
        /// The row of the fallback's table that draws it.
        row: FallbackRow,
    },
}

/// Which text of a row `timeline::ToggleSpoilers` reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpoilerText {
    /// None: the row has no spoiler to reveal.
    None,
    /// The message's own formatted body.
    FormattedBody,
    /// The representation of the event's `m.text` at this position, which
    /// the fallback shows.
    Representation(usize),
}

/// Decides which text of a row `timeline::ToggleSpoilers` reads.
/// `timeline_panel` says whether the row's panel is a timeline panel,
/// `drawer` what draws the row, `formatted_body` whether the row is a message
/// with a formatted body of its own (a media message's formatted caption is
/// none), and `kind` the kind of the representation the fallback's `m.text`
/// row names, which is read for no other row.
///
/// RN-14: only a row of a timeline panel has a text to reveal. A message the
/// core timeline draws has its formatted body. A row the fallback draws has
/// the representation it shows, when it shows one that is not `text/plain`.
/// A row the fallback shows by `body` or as a stub, and a row a renderer
/// holds, have none; that last holds also when the fallback stands in after
/// the renderer could not parse the row, a reading built in as `kyubi-ui`
/// had it on 2026-12-14. No precondition and no panic.
pub fn spoiler_text(
    timeline_panel: bool,
    drawer: RowDrawer,
    formatted_body: bool,
    kind: TextKind,
) -> (text: SpoilerText)
    ensures
        text == spec_spoiler_text(timeline_panel, drawer, formatted_body, kind),
        text is FormattedBody <==> timeline_panel && drawer is Timeline && formatted_body,
        text is Representation <==> timeline_panel && !(kind is Plain) && (
        drawer matches RowDrawer::Fallback { reason, row } && row is Text && !(
        reason is ParseFailed)),
        text matches SpoilerText::Representation(at) ==> drawer matches RowDrawer::Fallback {
            row,
            ..
        } && row == FallbackRow::Text(at),
        // A thread panel, the event panel and the pinned list reveal none.
        !timeline_panel ==> text is None,
        // A row a renderer holds has none, also when the fallback stands in
        // after a failed parse (a reading).
        drawer is Renderer ==> text is None,
        (drawer matches RowDrawer::Fallback { reason, .. } && reason is ParseFailed)
            ==> text is None,
{
    if !timeline_panel {
        return SpoilerText::None;
    }
    match drawer {
        RowDrawer::Timeline => {
            if formatted_body {
                SpoilerText::FormattedBody
            } else {
                SpoilerText::None
            }
        },
        RowDrawer::Renderer => SpoilerText::None,
        RowDrawer::Fallback { reason, row } => {
            if let FallbackRow::Text(at) = row {
                if matches!(reason, FallbackReason::ParseFailed)
                    || matches!(kind, TextKind::Plain) {
                    SpoilerText::None
                } else {
                    SpoilerText::Representation(at)
                }
            } else {
                SpoilerText::None
            }
        },
    }
}

/// Decides whether a row takes `timeline::ToggleSpoilers`, from the text
/// [`spoiler_text`] answered for it and what the parse of that text gave.
/// The shell parses the text before it asks; for a row with no such text it
/// passes any value.
///
/// RN-15: the row takes the toggle exactly when the toggle reads a text of
/// it and the sanitizer kept a spoiler of that text. A text whose parse is
/// not in, one the sanitizer kept nothing of, and one with no spoiler take
/// none. No precondition and no panic.
pub fn toggle_taken(text: SpoilerText, parse: ParsedText) -> (taken: bool)
    ensures
        taken == spec_toggle_taken(text, parse),
        taken <==> !(text is None) && parse == (ParsedText::Text { spoiler: true }),
        text is None ==> !taken,
        parse is NotIn || parse is Nothing || parse == (ParsedText::Text { spoiler: false })
            ==> !taken,
{
    let has_text = !matches!(text, SpoilerText::None);
    has_text && matches!(parse, ParsedText::Text { spoiler: true })
}

/// RN-14, in values: a message, a renderer's row, and each row of the
/// fallback's table, on a timeline panel and on another.
pub proof fn lemma_rn14_cases()
    ensures
        ({
            let text_row = RowDrawer::Fallback {
                reason: FallbackReason::NoRenderer,
                row: FallbackRow::Text(2),
            };
            let inactive = RowDrawer::Fallback {
                reason: FallbackReason::Inactive,
                row: FallbackRow::Text(0),
            };
            let failed = RowDrawer::Fallback {
                reason: FallbackReason::ParseFailed,
                row: FallbackRow::Text(2),
            };
            let body_row = RowDrawer::Fallback {
                reason: FallbackReason::NoRenderer,
                row: FallbackRow::Body,
            };
            let stub = RowDrawer::Fallback {
                reason: FallbackReason::NoRenderer,
                row: FallbackRow::MessageStub,
            };
            // A message with a formatted body, and one without.
            &&& spec_spoiler_text(true, RowDrawer::Timeline, true, TextKind::Plain)
                == SpoilerText::FormattedBody
            &&& spec_spoiler_text(true, RowDrawer::Timeline, false, TextKind::Html)
                == SpoilerText::None
            // A row a renderer holds.
            &&& spec_spoiler_text(true, RowDrawer::Renderer, true, TextKind::Html)
                == SpoilerText::None
            // The fallback's `m.text` row, formatted and plain.
            &&& spec_spoiler_text(true, text_row, false, TextKind::Html)
                == SpoilerText::Representation(2)
            &&& spec_spoiler_text(true, text_row, false, TextKind::Other)
                == SpoilerText::Representation(2)
            &&& spec_spoiler_text(true, inactive, false, TextKind::Html)
                == SpoilerText::Representation(0)
            &&& spec_spoiler_text(true, text_row, false, TextKind::Plain)
                == SpoilerText::None
            // The fallback standing in after a failed parse (a reading).
            &&& spec_spoiler_text(true, failed, false, TextKind::Html)
                == SpoilerText::None
            // Its `body` row and a stub, even beside a formatted body.
            &&& spec_spoiler_text(true, body_row, true, TextKind::Html) == SpoilerText::None
            &&& spec_spoiler_text(true, stub, false, TextKind::Html)
                == SpoilerText::None
            // No row of a panel that is no timeline panel.
            &&& spec_spoiler_text(false, RowDrawer::Timeline, true, TextKind::Html)
                == SpoilerText::None
            &&& spec_spoiler_text(false, text_row, false, TextKind::Html) == SpoilerText::None
        }),
{
}

/// RN-15. A toggle changes what is shown. A row with no text for the toggle
/// takes none, whatever a parse says, and no text whose parse is not in or
/// holds no spoiler takes one. For a row the fallback draws on a timeline
/// panel, the toggle is taken exactly when the reveal changes what RN-12
/// shows of the representation, so no accepted toggle leaves the row as it
/// was and no row that would change refuses it.
pub proof fn lemma_rn15_a_toggle_changes_what_the_row_shows(
    reason: FallbackReason,
    at: usize,
    formatted_body: bool,
    kind: TextKind,
    parse: ParsedText,
    text: SpoilerText,
)
    ensures
        !spec_toggle_taken(SpoilerText::None, parse),
        !spec_toggle_taken(text, ParsedText::NotIn),
        !spec_toggle_taken(text, ParsedText::Nothing),
        !spec_toggle_taken(text, ParsedText::Text { spoiler: false }),
        spec_toggle_taken(SpoilerText::FormattedBody, ParsedText::Text { spoiler: true }),
        !(reason is ParseFailed) ==> (spec_toggle_taken(
            spec_spoiler_text(
                true,
                RowDrawer::Fallback { reason, row: FallbackRow::Text(at) },
                formatted_body,
                kind,
            ),
            parse,
        ) <==> spec_formatted_text(kind, parse, true) != spec_formatted_text(kind, parse, false)),
{
}

} // verus!
