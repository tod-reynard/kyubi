// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How much of a text file is rendered as Markdown and highlighted: TF-20 and
//! TF-21 of component 124 of
//! [verification.md](../../../../docs/verification.md).
//!
//! The sender chooses the file, and the time html5ever and syntect take grows
//! faster than its size, so both have bounds.
use vstd::prelude::*;

verus! {

/// TF-20. The most bytes a Markdown file may have to be rendered: 256 KiB. A
/// proposed value (D571).
pub const MARKDOWN_BYTES: usize = 256 * 1024;

/// TF-20. The deepest nesting a Markdown file may have to be rendered: 64
/// levels. A proposed value (D571).
pub const MARKDOWN_DEPTH: usize = 64;

/// TF-20. The most pieces of raw HTML a Markdown file may hold to be rendered:
/// 2,000. A proposed value (D571).
pub const MARKDOWN_RAW: usize = 2000;

/// TF-21. How far into a file lines are highlighted: 1 MiB. A proposed value
/// (D570).
pub const HIGHLIGHT_BYTES: usize = 1024 * 1024;

/// TF-21. The most bytes a line may have to be highlighted: 2,000. A proposed
/// value (D570).
pub const HIGHLIGHT_LINE_BYTES: usize = 2000;

/// Whether a Markdown file is rendered, or shown as its source alone and why.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkdownView {
    /// It may be rendered.
    Rendered,
    /// It has more than [`MARKDOWN_BYTES`] bytes.
    TooLarge,
    /// It is nested deeper than [`MARKDOWN_DEPTH`] levels.
    TooDeep,
    /// It holds more than [`MARKDOWN_RAW`] pieces of raw HTML.
    TooMuchHtml,
}

/// TF-20. Whether a Markdown file is rendered: the first bound it breaks, of
/// its size, its depth and its raw HTML, in that order.
pub closed spec fn spec_markdown_view(bytes: int, depth: int, raw: int) -> MarkdownView {
    if bytes > MARKDOWN_BYTES {
        MarkdownView::TooLarge
    } else if depth > MARKDOWN_DEPTH {
        MarkdownView::TooDeep
    } else if raw > MARKDOWN_RAW {
        MarkdownView::TooMuchHtml
    } else {
        MarkdownView::Rendered
    }
}

/// Says whether a Markdown file of `bytes` bytes, nested `depth` levels deep
/// and with `raw` pieces of raw HTML, is rendered or shown as its source alone.
///
/// TF-20: it is `TooLarge` over 256 KiB, whatever the others are, so that the
/// shell can ask before it parses, with 0 for both; else `TooDeep` over 64
/// levels; else `TooMuchHtml` over 2,000 pieces; and else `Rendered`. TF-17:
/// the function has no precondition and never panics.
pub fn markdown_view(bytes: usize, depth: usize, raw: usize) -> (view: MarkdownView)
    ensures
        view == spec_markdown_view(bytes as int, depth as int, raw as int),
        view == MarkdownView::TooLarge <==> bytes > 262_144,
        view == MarkdownView::TooDeep <==> bytes <= 262_144 && depth > 64,
        view == MarkdownView::TooMuchHtml <==> bytes <= 262_144 && depth <= 64 && raw > 2000,
        view == MarkdownView::Rendered <==> bytes <= 262_144 && depth <= 64 && raw <= 2000,
{
    if bytes > MARKDOWN_BYTES {
        MarkdownView::TooLarge
    } else if depth > MARKDOWN_DEPTH {
        MarkdownView::TooDeep
    } else if raw > MARKDOWN_RAW {
        MarkdownView::TooMuchHtml
    } else {
        MarkdownView::Rendered
    }
}

/// TF-20 in values: each bound and one past it, and which is named of several.
pub proof fn lemma_tf20_bounds_in_values()
    ensures
        MARKDOWN_BYTES == 262_144 && MARKDOWN_DEPTH == 64 && MARKDOWN_RAW == 2000,
        spec_markdown_view(0, 0, 0) == MarkdownView::Rendered,
        spec_markdown_view(262_144, 64, 2000) == MarkdownView::Rendered,
        spec_markdown_view(262_145, 0, 0) == MarkdownView::TooLarge,
        spec_markdown_view(0, 65, 0) == MarkdownView::TooDeep,
        spec_markdown_view(0, 0, 2001) == MarkdownView::TooMuchHtml,
        spec_markdown_view(262_145, 65, 2001) == MarkdownView::TooLarge,
        spec_markdown_view(262_144, 65, 2001) == MarkdownView::TooDeep,
{
}

/// TF-20. A file that is rendered is rendered too with less of anything.
pub proof fn lemma_tf20_less_is_rendered_too(
    bytes: int,
    depth: int,
    raw: int,
    fewer: int,
    flatter: int,
    less: int,
)
    requires
        fewer <= bytes,
        flatter <= depth,
        less <= raw,
    ensures
        spec_markdown_view(bytes, depth, raw) is Rendered ==> spec_markdown_view(
            fewer,
            flatter,
            less,
        ) is Rendered,
{
}

/// TF-21. Whether a line is highlighted: it is short enough, and ends within
/// the part of the file that is highlighted.
pub closed spec fn spec_line_highlighted(before: int, line: int) -> bool {
    line <= HIGHLIGHT_LINE_BYTES && before + line <= HIGHLIGHT_BYTES
}

/// Says whether a line of `line` bytes is highlighted that has `before` bytes
/// of the file before it.
///
/// TF-21: exactly when the line has at most 2,000 bytes and it ends within the
/// file's first MiB. TF-17: the function has no precondition and never panics:
/// the sum is that of the numbers, however large they are.
pub fn line_highlighted(before: usize, line: usize) -> (highlighted: bool)
    ensures
        highlighted == spec_line_highlighted(before as int, line as int),
        highlighted <==> line <= 2000 && before as int + line as int <= 1_048_576,
{
    line <= HIGHLIGHT_LINE_BYTES && before <= HIGHLIGHT_BYTES - line
}

/// TF-21. Once a line ends past the first MiB, no line after it is
/// highlighted; and in values, both bounds and one past each.
pub proof fn lemma_tf21_the_end_is_plain(before: int, line: int, later: int, other: int)
    requires
        0 <= line,
        0 <= other,
        before + line <= later,
    ensures
        before + line > 1_048_576 ==> !spec_line_highlighted(later, other),
        HIGHLIGHT_BYTES == 1_048_576 && HIGHLIGHT_LINE_BYTES == 2000,
        spec_line_highlighted(0, 0) && spec_line_highlighted(1_048_576, 0),
        spec_line_highlighted(0, 2000) && !spec_line_highlighted(0, 2001),
        spec_line_highlighted(1_046_576, 2000) && !spec_line_highlighted(1_046_577, 2000),
        !spec_line_highlighted(1_048_577, 0) && !spec_line_highlighted(usize::MAX as int, 1),
{
}

} // verus!
