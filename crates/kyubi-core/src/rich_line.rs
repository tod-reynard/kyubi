// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A formatted message on one line, as the quote over a reply shows it
//! (D696).
//!
//! Component 184 of [verification.md](../../../docs/verification.md), "A
//! message on one line", properties RL-1 to RL-8. The sanitizer
//! ([`crate::rich_text`]) says what of a message may be shown, as a tree of
//! blocks and inlines. A line has no room for blocks and nothing on it can be
//! opened, so [`rich_line`] writes that tree out as a row of [`LinePart`]s:
//! the text and the images in their order, with the styles that a line keeps
//! and a space where one block ends and the next begins.
//!
//! What a reader would have to open stays closed: a text or an image inside a
//! spoiler says that it is hidden, and of a `details` only the summary is on
//! the line. A quotation is somebody else's words and is left out, a table is
//! one part that says so, and of a code block there is its first line.
//!
//! A text part names the input text it comes from and how many of its bytes
//! are kept; the shell slices the text there, on a character boundary, and
//! makes one space of each run of white space.
use crate::rich_text::{HtmlToken, Kind, RichText, RichToken};
use vstd::prelude::*;

verus! {

/// The most UTF-8 bytes of text a line holds. A proposed value (D696).
pub const LINE_MAX_TEXT: usize = 512;

/// The most parts a line holds. A proposed value (D696).
pub const LINE_MAX_PARTS: usize = 128;

/// How a part of a line is drawn.
#[derive(Clone, Copy)]
pub struct LineStyle {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
    /// Code, inline or a block's.
    pub code: bool,
    /// The text of a Matrix link: a mention, or a link to a room or message.
    pub mention: bool,
    /// Inside a spoiler, which nothing on the line opens.
    pub spoiler: bool,
}

/// A part of a line, in the message's order.
pub enum LinePart {
    /// The first `len` bytes of the input text at `source`, which end on a
    /// character boundary.
    Text {
        /// The position of the input text.
        source: usize,
        /// How many of its UTF-8 bytes are kept.
        len: usize,
        /// How it is drawn.
        style: LineStyle,
    },
    /// The image at `at` of the sanitizer's tokens.
    Image {
        /// Its position among the tokens.
        at: usize,
        /// How it is drawn.
        style: LineStyle,
    },
    /// A table, of which the line shows only that there is one.
    Table {
        /// How it is drawn.
        style: LineStyle,
    },
    /// What parts two blocks or two lines: a space.
    Space {
        /// Whether both sides of it are inside a spoiler.
        spoiler: bool,
    },
}

/// A message on one line. Only [`rich_line`] makes one.
pub struct RichLine {
    /// The parts, in order.
    parts: Vec<LinePart>,
    /// Whether a limit cut the line short.
    cut: bool,
    /// Whether no part shows anything: no text but white space, no image and
    /// no table.
    blank: bool,
}

impl RichLine {
    /// The parts, in order.
    pub fn parts(&self) -> (parts: &[LinePart]) {
        self.parts.as_slice()
    }

    /// Whether a limit cut the line short.
    pub fn cut(&self) -> (cut: bool) {
        self.cut
    }

    /// Whether nothing on the line shows, so that the shell says what the
    /// message is in another way: no text but ASCII white space, no image and
    /// no table.
    pub fn is_empty(&self) -> (empty: bool) {
        self.blank
    }
}

/// How much of the open code block is on the line.
#[derive(Clone, Copy)]
enum CodeLine {
    /// The position is in no code block.
    Outside,
    /// Nothing but white space yet.
    Before,
    /// Some of its first line.
    Within,
    /// Its first line has ended, and the rest is left out.
    Ended,
}

/// What an open node of the tree changed, to be undone at its end.
struct Frame {
    /// The style around it.
    style: LineStyle,
    /// Whether what is around it is left out.
    out: bool,
    /// Whether it is a `details`.
    details: bool,
    /// Whether it is a block or a table's cell, and so ends a line.
    block: bool,
    /// Whether it is the code block that the position is in, and not one
    /// inside another.
    code_block: bool,
}

/// Whether a byte is ASCII white space, as HTML has it.
fn white(byte: u8) -> (space: bool) {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0c | b'\r')
}

/// How many of the first `len` bytes of a text in a code block are on the
/// line: those before the first line break that follows something shown,
/// where `shown` says whether something was before the text. And whether the
/// first line has ended there, and whether it shows anything by then.
fn first_line(bytes: &[u8], len: usize, shown: bool) -> (answer: (usize, bool, bool))
    requires
        len <= bytes@.len(),
{
    let mut shown = shown;
    let mut at: usize = 0;
    while at < len
        invariant
            at <= len,
            len <= bytes@.len(),
        decreases len - at,
    {
        let byte = bytes[at];
        if byte == b'\n' && shown {
            return (at, true, true);
        }
        if !white(byte) {
            shown = true;
        }
        at += 1;
    }
    (len, false, shown)
}

/// The longest start of a text of at most `room` bytes that ends on a
/// character boundary.
fn fitting(bytes: &[u8], len: usize, room: usize) -> (keep: usize)
    requires
        len <= bytes@.len(),
    ensures
        keep <= len,
        keep <= room,
{
    if len <= room {
        return len;
    }
    let mut keep = room;
    while keep > 0 && matches!(bytes[keep], 0x80..=0xbf)
        invariant
            keep <= room < len,
            len <= bytes@.len(),
        decreases keep,
    {
        keep -= 1;
    }
    keep
}

/// Whether the first `len` bytes of a text show anything but white space.
fn shows(bytes: &[u8], len: usize) -> (shown: bool)
    requires
        len <= bytes@.len(),
{
    let mut at: usize = 0;
    while at < len
        invariant
            at <= len,
            len <= bytes@.len(),
        decreases len - at,
    {
        if !white(bytes[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// The input text at `source`, if there is one.
fn text_at(input: &[HtmlToken], source: usize) -> (text: Option<&String>) {
    if source >= input.len() {
        return None;
    }
    match &input[source] {
        HtmlToken::Text(text) => Some(text),
        _ => None,
    }
}

/// The style inside a node of kind `kind` whose surroundings have `style`.
fn style_in(kind: &Kind, style: LineStyle) -> (inside: LineStyle) {
    match kind {
        Kind::Bold => LineStyle { bold: true, ..style },
        Kind::Italic => LineStyle { italic: true, ..style },
        Kind::Strike => LineStyle { strike: true, ..style },
        Kind::Code { .. } | Kind::CodeBlock => LineStyle { code: true, ..style },
        Kind::MatrixLink { .. } => LineStyle { mention: true, ..style },
        Kind::Spoiler { .. } => LineStyle { spoiler: true, ..style },
        _ => style,
    }
}

/// Whether a node of kind `kind` stands on lines of its own, or is a table's
/// cell.
fn parts_lines(kind: &Kind) -> (block: bool) {
    matches!(
        kind,
        Kind::Paragraph | Kind::Heading(_) | Kind::Quote | Kind::BulletList
            | Kind::OrderedList { .. } | Kind::Item | Kind::CodeBlock | Kind::Table | Kind::Row
            | Kind::Cell { .. } | Kind::Caption | Kind::Details | Kind::Summary
    )
}

/// The message `rich`, which the sanitizer made of `input`, on one line of at
/// most [`LINE_MAX_TEXT`] bytes of text and [`LINE_MAX_PARTS`] parts.
pub fn rich_line(input: &[HtmlToken], rich: &RichText) -> (line: RichLine) {
    let tokens = rich.tokens();
    let count = tokens.len();
    let mut parts: Vec<LinePart> = Vec::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut style = LineStyle {
        bold: false,
        italic: false,
        strike: false,
        code: false,
        mention: false,
        spoiler: false,
    };
    // Whether the position is in a quotation, a table or a closed `details`.
    let mut out = false;
    let mut code = CodeLine::Outside;
    // Whether a block or a line ended since the last part, and whether that
    // part is inside a spoiler.
    let mut gap = false;
    let mut last_spoiler = false;
    let mut text: usize = 0;
    let mut cut = false;
    let mut blank = true;
    let mut at: usize = 0;
    while at < count && !cut
        invariant
            at <= count,
            count == tokens@.len(),
            text <= LINE_MAX_TEXT,
        decreases count - at,
    {
        let full = parts.len() >= LINE_MAX_PARTS - 1;
        let mut placed = false;
        match &tokens[at] {
            RichToken::Open { kind, .. } => {
                let block = parts_lines(kind);
                let details = matches!(kind, Kind::Details);
                let code_block = matches!(kind, Kind::CodeBlock) && matches!(
                    code,
                    CodeLine::Outside
                );
                // A `details` shows its summary alone.
                let opened = if matches!(kind, Kind::Summary) && !frames.is_empty() {
                    let around = &frames[frames.len() - 1];
                    if around.details {
                        Some(around.out)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if matches!(kind, Kind::Table) && !out {
                    if full {
                        cut = true;
                    } else {
                        if gap && !parts.is_empty() {
                            parts.push(LinePart::Space { spoiler: last_spoiler && style.spoiler });
                        }
                        parts.push(LinePart::Table { style });
                        last_spoiler = style.spoiler;
                        blank = false;
                    }
                }
                gap = gap || block;
                frames.push(Frame { style, out, details, block, code_block });
                if code_block {
                    code = CodeLine::Before;
                }
                style = style_in(kind, style);
                out = match opened {
                    Some(around) => around,
                    None => out || details || matches!(kind, Kind::Quote | Kind::Table),
                };
            },
            RichToken::Close => {
                if let Some(frame) = frames.pop() {
                    style = frame.style;
                    out = frame.out;
                    if frame.block {
                        gap = true;
                    }
                    if frame.code_block {
                        code = CodeLine::Outside;
                    }
                }
            },
            RichToken::Break { .. } => {
                gap = true;
                if matches!(code, CodeLine::Within) {
                    code = CodeLine::Ended;
                }
            },
            RichToken::Rule { .. } => {
                gap = true;
            },
            RichToken::Image { .. } => {
                if !out && !matches!(code, CodeLine::Ended) {
                    if full {
                        cut = true;
                    } else {
                        if gap && !parts.is_empty() {
                            parts.push(LinePart::Space { spoiler: last_spoiler && style.spoiler });
                        }
                        parts.push(LinePart::Image { at, style });
                        placed = true;
                        blank = false;
                        if matches!(code, CodeLine::Before) {
                            code = CodeLine::Within;
                        }
                    }
                }
            },
            RichToken::Text { source, len } => {
                let run = if out || matches!(code, CodeLine::Ended) {
                    None
                } else {
                    text_at(input, *source)
                };
                if let Some(run) = run {
                    let bytes = run.as_str().as_bytes();
                    let len = if *len <= bytes.len() {
                        *len
                    } else {
                        bytes.len()
                    };
                    let (len, next) = match code {
                        CodeLine::Before | CodeLine::Within => {
                            let within = matches!(code, CodeLine::Within);
                            let (len, ended, shown) = first_line(bytes, len, within);
                            (
                                len,
                                if ended {
                                    CodeLine::Ended
                                } else if shown {
                                    CodeLine::Within
                                } else {
                                    CodeLine::Before
                                },
                            )
                        },
                        _ => (len, code),
                    };
                    code = next;
                    let keep = fitting(bytes, len, LINE_MAX_TEXT - text);
                    if keep < len || (len > 0 && full) {
                        cut = true;
                    }
                    if keep > 0 && !full {
                        if gap && !parts.is_empty() {
                            parts.push(
                                LinePart::Space { spoiler: last_spoiler && style.spoiler },
                            );
                        }
                        parts.push(LinePart::Text { source: *source, len: keep, style });
                        text += keep;
                        placed = true;
                        if shows(bytes, keep) {
                            blank = false;
                        }
                    }
                }
            },
        }
        if placed {
            gap = false;
            last_spoiler = style.spoiler;
        }
        at += 1;
    }
    RichLine { parts, cut: cut || rich.shortened(), blank }
}

} // verus!
