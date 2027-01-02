// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a paste puts into a text field (D1331): Markdown, where the field is
//! a composer that sends it and the clipboard holds formatting that Markdown
//! gives again, and the clipboard's plain text everywhere else.
//!
//! Component 223 of [verification.md](../../../docs/verification.md),
//! properties PM-1 to PM-5.
use vstd::prelude::*;

verus! {

/// PM-1. Whether formatting can be put in there: into the composer of a room
/// or thread that sends Markdown, by a paste that is not a plain one, and
/// neither into a slash command nor into code.
pub closed spec fn spec_takes(into: PasteInto) -> bool {
    &&& !into.plain
    &&& into.composer
    &&& into.markdown
    &&& !into.command
    &&& !into.code
}

/// PM-2. What is put in: Markdown where formatting can be put in, some was
/// found and Markdown gives it again, and the plain text otherwise.
pub closed spec fn spec_puts_in(into: PasteInto, found: Found) -> PutIn {
    match found {
        Found::Read { formatted, faithful } if spec_takes(into) && formatted && faithful => {
            PutIn::Markdown
        },
        _ => PutIn::Text,
    }
}

/// PM-3 and PM-4. How many line ends are written on one side of what is
/// pasted: none beside a single line, none where no text stands, and
/// otherwise what two line ends lack.
pub closed spec fn spec_gap(blocks: bool, side: Beside) -> int {
    if !blocks || !side.text {
        0
    } else if side.ends == 0 {
        2
    } else if side.ends == 1 {
        1
    } else {
        0
    }
}

/// Where a paste goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PasteInto {
    /// The user asked for the plain text.
    pub plain: bool,
    /// The field is the composer of a room or of a thread.
    pub composer: bool,
    /// `writing.composer.markdown` is on there.
    pub markdown: bool,
    /// The draft is a slash command.
    pub command: bool,
    /// The caret is inside code.
    pub code: bool,
}

/// What came of the clipboard's HTML.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// The clipboard holds none, or it was not asked for.
    Nothing,
    /// It was too large, took too long, or the clipboard changed meanwhile.
    Refused,
    /// It was read.
    Read {
        /// Something in it is formatted in a way that Markdown has.
        formatted: bool,
        /// Markdown was found that gives it again when it is sent.
        faithful: bool,
    },
}

/// What a paste puts in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PutIn {
    /// The Markdown that was made of the clipboard's HTML.
    Markdown,
    /// The clipboard's plain text, as it is.
    Text,
}

/// One side of the caret, or of the selection that the paste replaces.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Beside {
    /// Something other than line ends stands on that side, near or far. White
    /// space counts.
    pub text: bool,
    /// How many line ends stand right at the caret on that side, with nothing
    /// between them.
    pub ends: usize,
}

/// Whether a paste asks the clipboard for its HTML at all.
///
/// - PM-1: exactly in the composer of a room or thread whose
///   `writing.composer.markdown` is on, unless the user asked for plain text, the
///   draft is a slash command or the caret is inside code.
/// - PM-5: no precondition, never panics, one answer.
#[must_use]
pub fn looks_for_formatting(into: PasteInto) -> (looks: bool)
    ensures
        looks == spec_takes(into),
        // PM-1. Of the 32 places there is one.
        looks <==> into == (PasteInto {
            plain: false,
            composer: true,
            markdown: true,
            command: false,
            code: false,
        }),
{
    !into.plain && into.composer && into.markdown && !into.command && !into.code
}

/// What a paste puts in, by where it goes and what came of the clipboard's
/// HTML.
///
/// - PM-2: Markdown exactly where the HTML is asked for, was read, holds
///   formatting, and Markdown gives it again. The plain text otherwise,
///   whatever `found` says of HTML that was not to be asked for.
/// - PM-5: no precondition, never panics, one answer.
#[must_use]
pub fn puts_in(into: PasteInto, found: Found) -> (put: PutIn)
    ensures
        put == spec_puts_in(into, found),
        // PM-2. Each thing that stands in the way, alone.
        into.plain ==> put is Text,
        !into.composer ==> put is Text,
        !into.markdown ==> put is Text,
        into.command ==> put is Text,
        into.code ==> put is Text,
        found is Nothing || found is Refused ==> put is Text,
        forall|faithful: bool|
            found == (Found::Read { formatted: false, faithful }) ==> put is Text,
        forall|formatted: bool|
            found == (Found::Read { formatted, faithful: false }) ==> put is Text,
        // And nothing in the way.
        into == (PasteInto {
            plain: false,
            composer: true,
            markdown: true,
            command: false,
            code: false,
        }) && found == (Found::Read { formatted: true, faithful: true }) ==> put is Markdown,
{
    match found {
        Found::Read { formatted: true, faithful: true } => {
            if looks_for_formatting(into) {
                PutIn::Markdown
            } else {
                PutIn::Text
            }
        },
        _ => PutIn::Text,
    }
}

/// How many line ends are written before and after pasted Markdown. `blocks`
/// is whether it is more than a single line of text. The Markdown itself
/// starts and ends with no line end.
///
/// - PM-3: between blocks and the text on a side there is an empty line: with
///   the line ends that stand there already at least two, and no more are
///   written than that takes. None is written where no text stands.
/// - PM-4: a single line of text goes in where the caret is, with none.
/// - PM-5: no precondition, never panics, one answer, for any count.
#[must_use]
pub fn line_gaps(blocks: bool, before: Beside, after: Beside) -> (gaps: (u8, u8))
    ensures
        gaps.0 == spec_gap(blocks, before),
        gaps.1 == spec_gap(blocks, after),
        // PM-3. An empty line is two line ends in a row. Enough, and where
        // any is written, exactly enough.
        blocks && before.text ==> before.ends + gaps.0 >= 2,
        blocks && after.text ==> gaps.1 + after.ends >= 2,
        gaps.0 > 0 ==> before.text && before.ends + gaps.0 == 2,
        gaps.1 > 0 ==> after.text && gaps.1 + after.ends == 2,
        // PM-4.
        !blocks ==> gaps == (0u8, 0u8),
{
    (gap(blocks, before), gap(blocks, after))
}

/// PM-3 and PM-4 on one side.
fn gap(blocks: bool, side: Beside) -> (gap: u8)
    ensures
        gap == spec_gap(blocks, side),
{
    if !blocks || !side.text {
        0
    } else {
        match side.ends {
            0 => 2,
            1 => 1,
            _ => 0,
        }
    }
}

} // verus!
