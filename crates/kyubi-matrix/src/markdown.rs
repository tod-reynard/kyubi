// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Markdown of a draft
//! ([D180](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The composer](../../../docs/ui-and-keyboard.md#the-composer)):
//! what a draft is sent as ([`render`]), and where its markup stands, for
//! the composer to colour ([`marks`]). Both read the draft through one
//! parser with one set of options, so what the composer shows as formatted
//! is what is sent formatted.
//!
//! `comrak` parses the draft (EX-3, EX-5). Its tree is written out as the
//! same flat [`HtmlToken`] list a received message's HTML is, and the
//! verified sanitizer, `kyubi_core::rich_text::sanitize`, says what of it is
//! kept: the allowlist, the link schemes, the nesting and the size limits
//! (HS-1 to HS-9). The `formatted_body` is written from the sanitizer's
//! output alone, so a sent message holds nothing kyubi would not draw. HTML
//! typed in a draft is text.
//!
//! A mention is one piece of the draft (D410), so while the parser reads the
//! draft one character stands for each: a name with an asterisk or an
//! underscore in it formats nothing. The names are put back in its answer, as
//! links where a link may stand.
//!
//! The fuzz target `composer_markdown` includes this file, so it names no
//! crate of the SDK's.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;

use comrak::nodes::{LineColumn, ListType, NodeValue, Sourcepos};
use comrak::{Arena, Node, Options, parse_document};
use kyubi_core::ids::MxcUri;
use kyubi_core::image_packs::{PictureName, picture_name};
use kyubi_core::rich_text::{
    HtmlAttr, HtmlToken, Kind, Limits, Rgb, RichText, RichToken, Theme, sanitize,
};

/// The most bytes a message's `body` and `formatted_body` may take together,
/// as JSON writes them, for the message to go out formatted. The
/// specification caps an event at 65,536 bytes, and in an encrypted room the
/// content grows by a third as base64; the rest is left for the event's other
/// fields, so that a message with formatting always fits (D670).
pub const MAX_FORMATTED: usize = 42 * 1024;

/// How often a draft is parsed again to close code blocks where a chat does
/// ([`Source`]). The ones after that many stay open to the draft's end, as
/// the composer's colours show.
const MAX_SPLITS: usize = 64;

/// What ends a bare link where it is put, and is left out of whatever is
/// sent: a tab, since the parser ends an address only at a white space that
/// people type too, and a form feed to tell it from theirs. A form feed of
/// the draft's own is read as a space.
const GAP: &str = "\t\u{c}";

/// What stands for a spoiler's text in a message's plain `body`.
const HIDDEN: &str = "[Spoiler]";

/// What a draft is sent as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// The event's `body`.
    pub body: String,
    /// The event's `formatted_body`, when the draft has formatting.
    pub html: Option<String>,
}

impl Outgoing {
    /// Whether it hides text until it is clicked. What a person typed is
    /// escaped, so that a tag is one of the message's own.
    #[must_use]
    pub fn hides(&self) -> bool {
        self.html
            .as_deref()
            .is_some_and(|html| html.contains("<span data-mx-spoiler"))
    }

    /// `text` as it was typed, with no formatting.
    #[must_use]
    pub fn plain(text: &str) -> Self {
        Self {
            body: text.to_owned(),
            html: None,
        }
    }
}

/// A mention or a custom emoji in a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// Where its text stands in the draft, in UTF-8 bytes.
    pub range: Range<usize>,
    /// The link to whom it names; `None` for the whole room, which has none.
    /// A Matrix content address (`mxc://`) is a custom emoji's picture, which
    /// goes out as one with the text as its name (D512).
    pub href: Option<String>,
}

/// The attribute that makes an `img` a custom emoji
/// ([Matrix 1.20, image packs](https://spec.matrix.org/v1.20/client-server-api/#image-packs)).
pub const EMOTICON: &str = "data-mx-emoticon";

/// The longest name of a custom emoji that is shown, in characters.
const EMOJI_NAME: usize = 100;

/// What stands for a custom emoji where its picture does not: `:name:`, by
/// the `title` or else the `alt` of the `img` whose attributes `attrs` are
/// (IP-6), or words for one without a name. `None` for any other image.
pub fn emoji_text(attrs: &[HtmlAttr]) -> Option<String> {
    let value = |name: &str| {
        let found = attrs.iter().find(|attr| attr.name == name);
        found.map(|attr| attr.value.as_str())
    };
    value(EMOTICON)?;
    let (title, alt) = (value("title").unwrap_or(""), value("alt").unwrap_or(""));
    let name = match picture_name(title.as_bytes(), alt.as_bytes()) {
        PictureName::Title { from, to } => title.get(from..to),
        PictureName::Alt { from, to } => alt.get(from..to),
        PictureName::Unnamed => None,
    };
    let words = |name: &str| {
        let words = name.split(|c: char| c.is_whitespace() || c.is_control());
        let line = words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        line.chars().take(EMOJI_NAME).collect::<String>()
    };
    Some(match name.map(words) {
        Some(name) if !name.is_empty() => format!(":{name}:"),
        _ => NO_NAME.to_owned(),
    })
}

/// What a custom emoji without a name is called.
pub const NO_NAME: &str = "custom emoji";

/// A mention while the parser reads its draft.
struct Stand<'a> {
    /// The character that stands for it.
    mark: char,
    /// Where that character is in the parser's draft.
    at: usize,
    /// Where the mention is in the draft.
    range: Range<usize>,
    /// Its text.
    name: &'a str,
    /// The link to whom it names.
    href: Option<&'a str>,
}

/// A draft with one character for each mention.
struct Stood<'a> {
    text: Cow<'a, str>,
    mentions: Vec<Stand<'a>>,
}

impl<'a> Stood<'a> {
    /// `draft` with a private-use character it does not hold for each of
    /// `mentions`, which are in order and apart; one that is not, or that is
    /// no stretch of the draft, stays text.
    fn of(draft: &'a str, mentions: &'a [Named]) -> Self {
        if mentions.is_empty() {
            return Self {
                text: Cow::Borrowed(draft),
                mentions: Vec::new(),
            };
        }
        let held: BTreeSet<char> = draft.chars().filter(|c| STANDS.contains(c)).collect();
        let marks = STANDS.filter(|mark| !held.contains(mark));
        let mut text = String::with_capacity(draft.len());
        let mut stands = Vec::with_capacity(mentions.len());
        let mut done = 0;
        for (mention, mark) in mentions.iter().zip(marks) {
            let range = mention.range.clone();
            let (Some(before), Some(name)) =
                (draft.get(done..range.start), draft.get(range.clone()))
            else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            text.push_str(before);
            stands.push(Stand {
                mark,
                at: text.len(),
                range: range.clone(),
                name,
                href: mention.href.as_deref(),
            });
            text.push(mark);
            done = range.end;
        }
        text.push_str(draft.get(done..).unwrap_or_default());
        Self {
            text: Cow::Owned(text),
            mentions: stands,
        }
    }

    /// The place in the draft of a place in `text`.
    fn place(&self, at: usize) -> usize {
        let before = self.mentions.partition_point(|m| m.at < at);
        match before.checked_sub(1).and_then(|n| self.mentions.get(n)) {
            None => at,
            Some(m) => m.range.end + at.saturating_sub(m.at + m.mark.len_utf8()),
        }
    }
}

/// The characters that may stand for a mention: a plane of private use,
/// which the parser reads as letters.
const STANDS: std::ops::RangeInclusive<char> = '\u{F0000}'..='\u{FFFFD}';

/// A draft with a spoiler is too long to go out formatted, and sent as it
/// was typed it would show what the spoiler hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the message is too long to send with its spoilers hidden")]
pub struct SpoilerTooLong;

/// What a stretch of a draft is, for the composer to draw it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The characters that make the formatting, which are not sent as text.
    Markup,
    /// Bold text.
    Bold,
    /// Italic text.
    Italic,
    /// Underlined text.
    Underline,
    /// Struck-through text.
    Strike,
    /// Code, inline or a block.
    Code,
    /// A heading.
    Heading,
    /// A quotation.
    Quote,
    /// A link.
    Link,
    /// A spoiler.
    Spoiler,
    /// Small text (`-# `).
    Small,
}

/// The Markdown a draft is read as: `CommonMark` with GitHub's tables,
/// strikethrough and bare links, and the chat additions `||spoiler||`,
/// `-# small text` and `__underline__`. A line of dashes under text is a
/// rule and not a heading made of the text.
fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.underline = true;
    options.extension.spoiler = true;
    options.extension.subtext = true;
    options.extension.cjk_friendly_emphasis = true;
    options.parse.ignore_setext = true;
    // Kept in the tree, so that one is sent as the text it was typed as.
    options.parse.leave_link_reference_definitions = true;
    options
}

/// What `draft` is sent as.
///
/// A draft in which the Markdown changes nothing is sent as `body` alone.
/// With formatting, `body` is the draft as typed, which reads well as plain
/// text; but a draft with a spoiler has the text of the message there with
/// `[Spoiler]` for each one, since `body` is what notifications and plain
/// clients show.
///
/// # Errors
///
/// [`SpoilerTooLong`] when the draft hides text and is too long to go out
/// formatted. Any other draft too long for it is sent as it was typed.
pub fn render(draft: &str) -> Result<Outgoing, SpoilerTooLong> {
    render_with(draft, &[])
}

/// What `draft` is sent as, with `mentions` in it: as [`render`], and each
/// mention with a link goes out as one, its text the draft's, which gives the
/// message a `formatted_body`. In code, in another link and in an address a
/// mention is its text alone.
///
/// # Errors
///
/// As [`render`].
pub fn render_with(draft: &str, mentions: &[Named]) -> Result<Outgoing, SpoilerTooLong> {
    let stood = Stood::of(draft, mentions);
    let source = Source::of(&stood.text);
    let arena = Arena::new();
    let root = parse_document(&arena, &source.text, &options());
    match compose(root, &source, &stood, draft) {
        Composed::Formatted(message) => Ok(message),
        Composed::Plain | Composed::TooLong { spoiler: false } => Ok(Outgoing::plain(draft)),
        Composed::TooLong { spoiler: true } => Err(SpoilerTooLong),
    }
}

/// What `draft` is sent as where no Markdown is read: as it was typed, and
/// each mention with a link as one. A draft too long to go out formatted has
/// no links.
#[must_use]
pub fn typed_with(draft: &str, mentions: &[Named]) -> Outgoing {
    let stood = Stood::of(draft, mentions);
    let mut flat = Flat::default();
    for (n, line) in stood.text.split('\n').enumerate() {
        if n > 0 {
            flat.line_break();
        }
        flat.text(line);
    }
    flat.put_names(&stood.mentions);
    match flat.message(draft) {
        Composed::Formatted(message) => message,
        Composed::Plain | Composed::TooLong { .. } => Outgoing::plain(draft),
    }
}

/// What `draft` is sent as where all of it is hidden (`/spoiler`): as it was
/// typed, in one spoiler with `reason`, if there is one. The `body`, which
/// notifications and plain clients show, names the reason alone.
///
/// # Errors
///
/// [`SpoilerTooLong`] when the message is too long to go out formatted, or
/// when nothing of it would be hidden.
pub fn hidden_with(
    draft: &str,
    mentions: &[Named],
    reason: &str,
) -> Result<Outgoing, SpoilerTooLong> {
    let stood = Stood::of(draft, mentions);
    let mut flat = Flat {
        spoiler: true,
        formatted: true,
        ..Flat::default()
    };
    let _end = flat.open_with("span", vec![attr("data-mx-spoiler", reason)]);
    for (n, line) in stood.text.split('\n').enumerate() {
        if n > 0 {
            flat.line_break();
        }
        flat.text(line);
    }
    flat.tokens.push(HtmlToken::Close);
    flat.put_names(&stood.mentions);
    let mut message = match flat.message(draft) {
        Composed::Formatted(message) => message,
        // Sent plain, it would show what it is to hide.
        Composed::Plain | Composed::TooLong { .. } => return Err(SpoilerTooLong),
    };
    if !reason.is_empty() {
        message.body = format!("[Spoiler for {reason}]");
        let html = message.html.as_deref().unwrap_or_default();
        if json_len(&message.body).saturating_add(json_len(html)) > MAX_FORMATTED {
            return Err(SpoilerTooLong);
        }
    }
    Ok(message)
}

/// What a draft's tree comes to.
enum Composed {
    /// The Markdown changes nothing of the draft.
    Plain,
    /// The message with its formatting.
    Formatted(Outgoing),
    /// The message is past a limit with its formatting.
    TooLong {
        /// Whether it hides text.
        spoiler: bool,
    },
}

/// What the tree at `root` is sent as: `source` is what was parsed, made from
/// `stood`, which is `draft` with one character for each mention.
fn compose(root: Node<'_>, source: &Source, stood: &Stood<'_>, draft: &str) -> Composed {
    let mut flat = Flat::of(root, source);
    if !same_but_for_space(&flat.shown, &stood.text) {
        flat.formatted = true;
    }
    flat.put_names(&stood.mentions);
    flat.message(draft)
}

/// How many bytes `text` takes in a JSON string.
pub(crate) fn json_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
            0..0x20 => 6,
            _ => 1,
        })
        .sum()
}

/// The verified sanitizer's answer. The theme decides only over colours,
/// which no draft holds and no plain text shows.
fn kept(tokens: &[HtmlToken]) -> RichText {
    let theme = Theme {
        background: Rgb {
            red: 255,
            green: 255,
            blue: 255,
        },
        high_contrast: true,
    };
    sanitize(tokens, Limits::standard(), theme)
}

/// Whether two texts are the same once every white space is taken out.
fn same_but_for_space(a: &str, b: &str) -> bool {
    a.chars()
        .filter(|c| !c.is_whitespace())
        .eq(b.chars().filter(|c| !c.is_whitespace()))
}

/// A character put in a draft for the parser.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Insert {
    /// A line end.
    Line,
    /// A [`GAP`].
    Gap,
}

/// A draft as the parser is given it, with one kind of line end and with the
/// characters that make the parser read it as a chat does, where that and
/// `CommonMark` differ:
///
/// - A blank line stands before the line under a quotation, which is the
///   answer to it and not a part of it.
/// - A code block's closing backticks stand on a line of their own when they
///   were typed at the end of its last one.
/// - The bars after an address end it, so that a spoiler that ends in a link
///   is closed.
/// - A line that would define a link for others to name does not.
///
/// Where these go is read from the parser's own tree and not guessed from the
/// text, so nothing is put inside a code block or an address in parentheses.
struct Source {
    text: String,
    /// Where each line of `text` starts in it, and where the same line
    /// starts in the draft.
    starts: Vec<(usize, usize)>,
    /// Where each byte of a [`GAP`] stands in `text`.
    gaps: Vec<usize>,
    /// The draft's length.
    len: usize,
}

impl Source {
    fn of(draft: &str) -> Self {
        let mut inserts = BTreeSet::new();
        let mut splits = 0;
        loop {
            let source = Self::with(draft, &inserts);
            let before = inserts.len();
            splits += usize::from(source.missing(splits < MAX_SPLITS, &mut inserts));
            // Each round puts in at least one character more, before
            // characters of the draft that had none before them.
            if inserts.len() == before {
                return source;
            }
        }
    }

    /// The draft with `inserts` put in, each at an offset of the draft.
    fn with(draft: &str, inserts: &BTreeSet<(usize, Insert)>) -> Self {
        let mut source = Self {
            text: String::with_capacity(draft.len() + inserts.len()),
            starts: Vec::new(),
            gaps: Vec::new(),
            len: draft.len(),
        };
        let mut inserts = inserts.iter().copied().peekable();
        let mut at = 0;
        while let Some(rest) = draft.get(at..).filter(|rest| !rest.is_empty()) {
            let line = first_line(rest);
            // One kind of line end, so that one put in after a lone carriage
            // return does not become the second half of its end.
            let content = line.trim_end_matches(['\r', '\n']);
            source.starts.push((source.text.len(), at));
            let mut done = 0;
            while let Some((place, insert)) =
                inserts.next_if(|(place, _)| *place <= at + content.len())
            {
                let next = place.saturating_sub(at).max(done);
                source.push(content.get(done..next).unwrap_or_default());
                done = next;
                match insert {
                    Insert::Line => {
                        source.text.push('\n');
                        source.starts.push((source.text.len(), at + done));
                    }
                    Insert::Gap => {
                        for c in GAP.chars() {
                            source.gaps.push(source.text.len());
                            source.text.push(c);
                        }
                    }
                }
            }
            source.push(content.get(done..).unwrap_or_default());
            if content.len() < line.len() {
                source.text.push('\n');
            }
            at += line.len();
        }
        source
    }

    /// Writes a part of the draft, in which nothing may look like a [`GAP`].
    fn push(&mut self, part: &str) {
        self.text
            .extend(part.chars().map(|c| if c == '\u{c}' { ' ' } else { c }));
    }

    /// Adds what the parser still needs put in to `inserts`, and says whether
    /// a code block is to be closed. That is one at a time, since what is
    /// after it was read as code, and only while `split` allows it.
    fn missing(&self, split: bool, inserts: &mut BTreeSet<(usize, Insert)>) -> bool {
        let arena = Arena::new();
        let root = parse_document(&arena, &self.text, &options());
        let mut closed = false;
        for node in root.descendants() {
            let data = node.data();
            let at = data.sourcepos;
            match &data.value {
                NodeValue::BlockQuote if is_document(node.parent()) => {
                    for line in at.start.line..=at.end.line {
                        let text = self.line(line);
                        let quoted = block_start(text).is_some_and(|t| t.starts_with('>'));
                        if !quoted && !text.trim().is_empty() {
                            inserts.extend(self.place(line, 1).map(|p| (p, Insert::Line)));
                        }
                    }
                }
                NodeValue::CodeBlock(code)
                    if split && !closed && code.fenced && is_document(node.parent()) =>
                {
                    let fence = (char::from(code.fence_char), code.fence_length);
                    let end = (at.start.line + 1..=at.end.line)
                        .find_map(|line| Some((line, fence_at_end(fence, self.line(line))?)));
                    if let Some((line, column)) = end {
                        let place = self.place(line, column + 1);
                        inserts.extend(place.map(|p| (p, Insert::Line)));
                        closed = true;
                    }
                }
                NodeValue::Link(link) if is_bare_link(node, &link.url) => {
                    let text = self.slice(at);
                    inserts.extend(
                        text.match_indices("||")
                            .filter_map(|(n, _)| self.place(at.start.line, at.start.column + n))
                            .map(|p| (p, Insert::Gap)),
                    );
                }
                NodeValue::LinkReferenceDefinition(_) => {
                    let label = self.slice(at);
                    let end = label
                        .match_indices(']')
                        .map(|(n, _)| n)
                        .find(|n| !label.get(..*n).is_some_and(|t| t.ends_with('\\')));
                    let offset = self.offset(at.start).zip(end).map(|(s, n)| s + n + 1);
                    inserts.extend(
                        offset
                            .and_then(|offset| self.draft_place(offset))
                            .map(|p| (p, Insert::Gap)),
                    );
                }
                _ => {}
            }
        }
        closed
    }

    /// The place in `text` of a line and column of the parser's, both
    /// counted from 1, the column in bytes.
    fn offset(&self, at: LineColumn) -> Option<usize> {
        let (start, _) = self.starts.get(at.line.checked_sub(1)?)?;
        Some(start + at.column.checked_sub(1)?)
    }

    /// The place in the draft of a place in `text`.
    fn draft_place(&self, offset: usize) -> Option<usize> {
        let line = self.starts.partition_point(|(start, _)| *start <= offset);
        self.place_on(line, offset)
    }

    /// The place in the draft of a line and column of the parser's.
    fn place(&self, line: usize, column: usize) -> Option<usize> {
        self.place_on(line, self.offset(LineColumn { line, column })?)
    }

    /// The place in the draft of a place in `text` that is on `line` or at
    /// its end.
    fn place_on(&self, line: usize, offset: usize) -> Option<usize> {
        let (start, draft) = self.starts.get(line.checked_sub(1)?)?;
        let gaps = self.gaps.partition_point(|gap| *gap < offset)
            - self.gaps.partition_point(|gap| gap < start);
        Some((draft + (offset - start) - gaps).min(self.len))
    }

    /// The stretch of the draft a node stands at.
    fn range(&self, at: Sourcepos) -> Option<Range<usize>> {
        let start = self.place(at.start.line, at.start.column)?;
        // The parser's end is the last byte of the node.
        let end = self.place(at.end.line, at.end.column + 1)?;
        (start < end).then_some(start..end)
    }

    /// The parser's text of a node.
    fn slice(&self, at: Sourcepos) -> &str {
        self.offset(at.start)
            .zip(self.offset(at.end))
            .and_then(|(start, end)| self.text.get(start..=end))
            .unwrap_or_default()
    }

    /// The parser's text on one line, from after one place in it to
    /// another.
    fn between(&self, after: LineColumn, to: LineColumn) -> Option<&str> {
        let (start, _) = self.starts.get(after.line.checked_sub(1)?)?;
        (after.line == to.line)
            .then(|| self.text.get(start + after.column..start + to.column))
            .flatten()
    }

    /// A line of the parser's text, without its end.
    fn line(&self, line: usize) -> &str {
        let start = line.checked_sub(1).and_then(|n| self.starts.get(n));
        let end = self.starts.get(line).map_or(self.text.len(), |(s, _)| *s);
        start
            .and_then(|(start, _)| self.text.get(*start..end))
            .unwrap_or_default()
            .trim_end_matches('\n')
    }
}

/// The first line of `text` with its line end, which is one of the three the
/// parser counts.
fn first_line(text: &str) -> &str {
    let end = match text.find(['\n', '\r']) {
        None => text.len(),
        Some(at) if text.get(at..).is_some_and(|t| t.starts_with("\r\n")) => at + 2,
        Some(at) => at + 1,
    };
    text.get(..end).unwrap_or(text)
}

/// A line without its indentation, unless it is indented as code is.
fn block_start(line: &str) -> Option<&str> {
    let text = line.trim_start_matches(' ');
    (line.len() - text.len() <= 3).then_some(text)
}

/// Where the backticks that close the code fence `open` stand in `line`,
/// when they end it after some code.
fn fence_at_end(open: (char, usize), line: &str) -> Option<usize> {
    let (mark, length) = open;
    let text = line.trim_end();
    let code = text.trim_end_matches('`');
    (mark == '`' && text.len() - code.len() >= length && !code.trim().is_empty())
        .then_some(code.len())
}

/// The parser's tree written out as the sanitizer takes it.
#[derive(Default)]
struct Flat {
    tokens: Vec<HtmlToken>,
    /// Every text of the message, one after the other.
    shown: String,
    /// Whether the message holds anything but paragraphs of text and bare
    /// links.
    formatted: bool,
    /// Whether it holds a spoiler.
    spoiler: bool,
    /// The positions in `tokens` of the links that are mentions and of the
    /// custom emoji.
    mentions: BTreeSet<usize>,
}

impl Flat {
    /// The message, whose draft is `draft`.
    fn message(&self, draft: &str) -> Composed {
        if !self.formatted && self.mentions.is_empty() {
            return Composed::Plain;
        }
        let rich = kept(&self.tokens);
        if rich.is_empty() {
            return Composed::Plain;
        }
        let html = html(&self.tokens, &rich);
        let body = if self.spoiler {
            plain_text(&self.tokens, &rich, &self.mentions)
        } else {
            draft.to_owned()
        };
        if rich.shortened() || json_len(&body).saturating_add(json_len(&html)) > MAX_FORMATTED {
            return Composed::TooLong {
                spoiler: self.spoiler,
            };
        }
        Composed::Formatted(Outgoing {
            body,
            html: Some(html),
        })
    }

    /// Puts the names back where a character stands for each of `mentions`,
    /// as a link or a custom emoji where one may stand.
    fn put_names(&mut self, mentions: &[Stand<'_>]) {
        if mentions.is_empty() {
            return;
        }
        let by_mark: BTreeMap<char, &Stand<'_>> = mentions.iter().map(|m| (m.mark, m)).collect();
        // Whether each open element, or one around it, takes no link.
        let mut open: Vec<bool> = Vec::new();
        for token in std::mem::take(&mut self.tokens) {
            match token {
                HtmlToken::Open { tag, attrs } => {
                    let closed =
                        open.last() == Some(&true) || matches!(tag.as_str(), "a" | "code" | "pre");
                    open.push(closed);
                    let attrs = attrs
                        .into_iter()
                        .map(|attr| HtmlAttr {
                            name: attr.name,
                            value: with_names(attr.value, &by_mark),
                        })
                        .collect();
                    self.tokens.push(HtmlToken::Open { tag, attrs });
                }
                HtmlToken::Close => {
                    open.pop();
                    self.tokens.push(HtmlToken::Close);
                }
                HtmlToken::Text(text) if open.last() == Some(&true) => {
                    self.tokens
                        .push(HtmlToken::Text(with_names(text, &by_mark)));
                }
                HtmlToken::Text(text) => self.put_linked(&text, &by_mark),
            }
        }
    }

    /// Writes `text` with a link for each mention that has one.
    fn put_linked(&mut self, text: &str, by_mark: &BTreeMap<char, &Stand<'_>>) {
        let mut run = String::new();
        for c in text.chars() {
            match by_mark.get(&c) {
                None => run.push(c),
                Some(Stand {
                    name, href: None, ..
                }) => run.push_str(name),
                Some(Stand {
                    name,
                    href: Some(href),
                    ..
                }) => {
                    if !run.is_empty() {
                        self.tokens.push(HtmlToken::Text(std::mem::take(&mut run)));
                    }
                    self.mentions.insert(self.tokens.len());
                    if MxcUri::parse(href).is_ok() {
                        self.tokens.extend([
                            HtmlToken::Open {
                                tag: "img".to_owned(),
                                attrs: vec![
                                    attr(EMOTICON, ""),
                                    attr("src", href),
                                    attr("alt", name),
                                    attr("title", name),
                                ],
                            },
                            HtmlToken::Close,
                        ]);
                        continue;
                    }
                    self.tokens.extend([
                        HtmlToken::Open {
                            tag: "a".to_owned(),
                            attrs: vec![attr("href", href)],
                        },
                        HtmlToken::Text((*name).to_owned()),
                        HtmlToken::Close,
                    ]);
                }
            }
        }
        if !run.is_empty() {
            self.tokens.push(HtmlToken::Text(run));
        }
    }

    /// Walks the tree without recursion, so that a deeply nested draft costs
    /// no stack.
    fn of(root: Node<'_>, source: &Source) -> Self {
        let mut flat = Self::default();
        // A message of one paragraph is sent without a `p` around it.
        let alone = root
            .first_child()
            .is_some_and(|n| n.next_sibling().is_none());
        // What to write at the end of each node being walked.
        let mut ends: Vec<End> = Vec::new();
        for edge in root.traverse() {
            match edge {
                comrak::arena_tree::NodeEdge::Start(node) => {
                    let end = flat.start(node, alone, source);
                    ends.push(end);
                }
                comrak::arena_tree::NodeEdge::End(_) => {
                    let end = ends.pop().unwrap_or_default();
                    flat.text(&end.text);
                    for _ in 0..end.closes {
                        flat.tokens.push(HtmlToken::Close);
                    }
                }
            }
        }
        flat.space_out_too_deep();
        flat
    }

    /// Puts a line break before each block that is nested deeper than the
    /// sanitizer keeps a node for, so that its text does not run into the one
    /// before it.
    fn space_out_too_deep(&mut self) {
        let deepest = Limits::standard().max_depth.saturating_sub(1);
        let mut depth = 0usize;
        let mut begun = false;
        let mut out = Vec::with_capacity(self.tokens.len());
        for token in std::mem::take(&mut self.tokens) {
            match &token {
                HtmlToken::Open { tag, .. } => {
                    let block = matches!(
                        tag.as_str(),
                        "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "tr"
                    );
                    if block && begun && depth >= deepest {
                        out.push(HtmlToken::Open {
                            tag: "br".to_owned(),
                            attrs: Vec::new(),
                        });
                        out.push(HtmlToken::Close);
                        begun = false;
                    }
                    depth += 1;
                }
                HtmlToken::Close => depth = depth.saturating_sub(1),
                HtmlToken::Text(_) => begun = true,
            }
            out.push(token);
        }
        self.tokens = out;
    }

    /// Writes the start of a node, and says what its end is.
    fn start(&mut self, node: Node<'_>, alone: bool, source: &Source) -> End {
        let data = node.data();
        match &data.value {
            NodeValue::Paragraph => {
                let bare = alone && is_document(node.parent()) || in_tight_item(node);
                if bare { End::default() } else { self.open("p") }
            }
            NodeValue::Text(text) => self.leaf(text),
            NodeValue::HtmlInline(text) | NodeValue::Raw(text) => self.leaf(text),
            NodeValue::SoftBreak | NodeValue::LineBreak => {
                self.line_break();
                End::default()
            }
            NodeValue::HtmlBlock(block) => self.typed(&block.literal),
            // [`Source`] leaves none of these; one it missed is sent as it
            // was typed.
            NodeValue::LinkReferenceDefinition(_) => self.typed(source.slice(data.sourcepos)),
            NodeValue::EscapedTag(tag) => {
                self.text(tag);
                End {
                    text: (*tag).to_owned(),
                    closes: 0,
                }
            }
            NodeValue::Link(link) => {
                if !is_bare_link(node, &link.url) {
                    self.formatted = true;
                    return self.link(["[", "]"], &link.url);
                }
                if sent_as_link(node, source) {
                    return self.open_with("a", vec![attr("href", &link.url)]);
                }
                // An address in angle brackets, or what looks like one, such
                // as `Option<io::Error>`.
                let angle = source.slice(data.sourcepos).starts_with('<');
                let (before, after) = if angle { ("<", ">") } else { ("", "") };
                self.text(before);
                End {
                    text: after.to_owned(),
                    closes: 0,
                }
            }
            // Only an image already on a homeserver may be sent as one, and
            // a draft has no way to put one there.
            NodeValue::Image(link) => {
                self.formatted = true;
                self.link(["![", "]"], &link.url)
            }
            NodeValue::Heading(heading) => self.element(match heading.level {
                1 => "h1",
                2 => "h2",
                3 => "h3",
                4 => "h4",
                5 => "h5",
                _ => "h6",
            }),
            NodeValue::BlockQuote => self.element("blockquote"),
            NodeValue::List(list) => {
                self.formatted = true;
                match list.list_type {
                    ListType::Bullet => self.open("ul"),
                    ListType::Ordered if list.start == 1 => self.open("ol"),
                    ListType::Ordered => {
                        self.open_with("ol", vec![attr("start", &list.start.to_string())])
                    }
                }
            }
            NodeValue::Item(_) => self.element("li"),
            NodeValue::CodeBlock(code) => {
                self.formatted = true;
                self.open("pre");
                // What follows the opening fence is the language when it is
                // a name the sanitizer keeps, and else the first line of the
                // code, which it was most likely meant as.
                let code_text = code.literal.strip_suffix('\n').unwrap_or(&code.literal);
                if code.info.is_empty() {
                    self.open("code");
                } else if let Some(class) = language(&code.info) {
                    self.open_with("code", vec![class]);
                } else {
                    self.open("code");
                    self.text(&code.info);
                    self.tokens.push(HtmlToken::Text("\n".to_owned()));
                }
                self.text(code_text);
                End {
                    closes: 2,
                    ..End::default()
                }
            }
            NodeValue::Code(code) => {
                let end = self.element("code");
                self.text(&code.literal);
                end
            }
            NodeValue::ThematicBreak(_) => self.element("hr"),
            NodeValue::Table(_) => self.element("table"),
            NodeValue::TableRow(_) => self.element("tr"),
            NodeValue::TableCell => {
                let header = node.parent().is_some_and(
                    |row| matches!(row.data().value, NodeValue::TableRow(ref row) if row.header),
                );
                let end = self.element(if header { "th" } else { "td" });
                End {
                    text: past_last_cell(node, source).unwrap_or_default(),
                    ..end
                }
            }
            NodeValue::Strong(_) => self.element("strong"),
            NodeValue::Emph(_) => self.element("em"),
            NodeValue::Underline => self.element("u"),
            NodeValue::Strikethrough(_) => self.element("del"),
            NodeValue::SpoileredText => {
                self.formatted = true;
                self.spoiler = true;
                self.open_with("span", vec![attr("data-mx-spoiler", "")])
            }
            NodeValue::Subtext => {
                self.formatted = true;
                self.open("p");
                self.open("sub");
                End {
                    closes: 2,
                    ..End::default()
                }
            }
            // The document itself, and the nodes of extensions that are off.
            _ => End::default(),
        }
    }

    fn open(&mut self, tag: &str) -> End {
        self.open_with(tag, Vec::new())
    }

    fn open_with(&mut self, tag: &str, attrs: Vec<HtmlAttr>) -> End {
        self.tokens.push(HtmlToken::Open {
            tag: tag.to_owned(),
            attrs,
        });
        End {
            closes: 1,
            ..End::default()
        }
    }

    /// An element that makes the message a formatted one.
    fn element(&mut self, tag: &str) -> End {
        self.formatted = true;
        self.open(tag)
    }

    fn text(&mut self, text: &str) {
        let text = if text.contains(GAP) {
            Cow::Owned(text.replace(GAP, ""))
        } else {
            Cow::Borrowed(text)
        };
        if !text.is_empty() {
            self.shown.push_str(&text);
            self.tokens.push(HtmlToken::Text(text.into_owned()));
        }
    }

    fn leaf(&mut self, text: &str) -> End {
        self.text(text);
        End::default()
    }

    fn line_break(&mut self) {
        self.open("br");
        self.tokens.push(HtmlToken::Close);
    }

    /// A block that is sent as the text it was typed as.
    fn typed(&mut self, text: &str) -> End {
        let end = self.open("p");
        for (n, line) in text.trim_end().lines().enumerate() {
            if n > 0 {
                self.line_break();
            }
            self.text(line);
        }
        end
    }

    /// A link with a text of its own, or the text it was typed as when the
    /// sanitizer would drop its target, so that no address is lost.
    fn link(&mut self, [before, after]: [&str; 2], url: &str) -> End {
        if target_kept(url) {
            return self.open_with("a", vec![attr("href", url)]);
        }
        self.text(before);
        End {
            text: format!("{after}({url})"),
            closes: 0,
        }
    }
}

/// Whether the sanitizer keeps a link to `url`, and other clients do. They
/// may drop the target of an app link (D710), whose scheme the specification
/// does not list, so one is sent as the text it was typed as.
fn target_kept(url: &str) -> bool {
    let tokens = [
        HtmlToken::Open {
            tag: "a".to_owned(),
            attrs: vec![attr("href", url)],
        },
        HtmlToken::Close,
    ];
    matches!(
        kept(&tokens).tokens().first(),
        Some(RichToken::Open { kind, .. }) if !matches!(kind, Kind::AppLink { .. })
    )
}

/// Whether a link or an image goes out as a link. `<http::Error>` is a path
/// of a program's and not an address, though it has a scheme's name.
fn sent_as_link(node: Node<'_>, source: &Source) -> bool {
    let data = node.data();
    let (NodeValue::Link(link) | NodeValue::Image(link)) = &data.value else {
        return false;
    };
    let path = source.slice(data.sourcepos).starts_with('<')
        && link
            .url
            .split_once(':')
            .is_some_and(|(_, rest)| rest.starts_with(':'));
    !path && target_kept(&link.url)
}

/// `text` with each mention's text for the character that stands for it.
fn with_names(text: String, by_mark: &BTreeMap<char, &Stand<'_>>) -> String {
    if !text.contains(|c| STANDS.contains(&c)) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match by_mark.get(&c) {
            Some(mention) => out.push_str(mention.name),
            None => out.push(c),
        }
    }
    out
}

/// What the end of a node writes: a text, then a number of `Close`s.
#[derive(Default)]
struct End {
    text: String,
    closes: usize,
}

fn attr(name: &str, value: &str) -> HtmlAttr {
    HtmlAttr {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

/// The `class` that names a code block's language, when the sanitizer keeps
/// the whole of `name` as one.
fn language(name: &str) -> Option<HtmlAttr> {
    let class = format!("language-{name}");
    let tokens = [
        HtmlToken::Open {
            tag: "code".to_owned(),
            attrs: vec![attr("class", &class)],
        },
        HtmlToken::Close,
    ];
    match kept(&tokens).tokens().first() {
        Some(RichToken::Open {
            kind: Kind::Code {
                language: Some(kept),
            },
            ..
        }) if kept == name => Some(attr("class", &class)),
        _ => None,
    }
}

fn is_document(node: Option<Node<'_>>) -> bool {
    node.is_some_and(|node| matches!(node.data().value, NodeValue::Document))
}

/// Whether a paragraph is the text of an item of a list with no blank lines
/// between its items, which has no `p` of its own.
fn in_tight_item(paragraph: Node<'_>) -> bool {
    let Some(item) = paragraph.parent() else {
        return false;
    };
    matches!(item.data().value, NodeValue::Item(_))
        && item.parent().is_some_and(
            |list| matches!(list.data().value, NodeValue::List(ref list) if list.tight),
        )
}

/// What was typed in a row after its last cell, when the row has more cells
/// than the table has columns. The parser drops those; they are sent as
/// text in the last cell, so that nothing typed is lost.
fn past_last_cell(cell: Node<'_>, source: &Source) -> Option<String> {
    if cell.next_sibling().is_some() {
        return None;
    }
    let row = cell.parent()?.data().sourcepos;
    let rest = source.between(cell.data().sourcepos.end, row.end)?.trim();
    (!matches!(rest, "" | "|")).then(|| format!(" {rest}"))
}

/// Whether a link is an address typed as itself: `https://example.org`,
/// `www.example.org`, `someone@example.org`.
fn is_bare_link(link: Node<'_>, url: &str) -> bool {
    link.first_child().is_some_and(|child| {
        child.next_sibling().is_none()
            && matches!(&child.data().value, NodeValue::Text(text)
                if url == text.as_ref()
                    || url.strip_prefix("http://") == Some(text.as_ref())
                    || url.strip_prefix("mailto:") == Some(text.as_ref()))
    })
}

/// The text a run of the sanitizer's output names in its input.
fn run(input: &[HtmlToken], source: usize, len: usize) -> &str {
    match input.get(source) {
        Some(HtmlToken::Text(text)) => text.get(..len).unwrap_or(text),
        _ => "",
    }
}

/// The tag a kind is written as. A draft makes no coloured text.
fn tag(kind: &Kind) -> &'static str {
    match kind {
        Kind::Paragraph => "p",
        Kind::Heading(1) => "h1",
        Kind::Heading(2) => "h2",
        Kind::Heading(3) => "h3",
        Kind::Heading(4) => "h4",
        Kind::Heading(5) => "h5",
        Kind::Heading(_) => "h6",
        Kind::Quote => "blockquote",
        Kind::BulletList => "ul",
        Kind::OrderedList { .. } => "ol",
        Kind::Item => "li",
        Kind::CodeBlock => "pre",
        Kind::Table => "table",
        Kind::Row => "tr",
        Kind::Cell { header: true } => "th",
        Kind::Cell { header: false } => "td",
        Kind::Caption => "caption",
        Kind::Details => "details",
        Kind::Summary => "summary",
        Kind::Bold => "strong",
        Kind::Italic => "em",
        Kind::Underline => "u",
        Kind::Strike => "del",
        Kind::Code { .. } => "code",
        Kind::Superscript => "sup",
        Kind::Subscript => "sub",
        Kind::Link { .. } | Kind::MatrixLink { .. } | Kind::AppLink { .. } => "a",
        Kind::Colour { .. } | Kind::Spoiler { .. } => "span",
    }
}

/// The sanitizer's output as HTML. No line break stands between two tags:
/// some clients draw one as an empty line.
fn html(input: &[HtmlToken], rich: &RichText) -> String {
    let mut out = String::new();
    let mut open: Vec<&'static str> = Vec::new();
    for token in rich.tokens() {
        match token {
            RichToken::Open { kind, .. } => {
                let tag = tag(kind);
                out.push('<');
                out.push_str(tag);
                match kind {
                    Kind::OrderedList { start: Some(start) } => {
                        // Writing to a `String` cannot fail.
                        let _written = write!(out, " start=\"{start}\"");
                    }
                    Kind::Code {
                        language: Some(language),
                    } => {
                        out.push_str(" class=\"language-");
                        escape(&mut out, language);
                        out.push('"');
                    }
                    Kind::Link { href } | Kind::MatrixLink { href } | Kind::AppLink { href } => {
                        out.push_str(" href=\"");
                        escape(&mut out, href);
                        out.push('"');
                    }
                    Kind::Spoiler { reason: None } => out.push_str(" data-mx-spoiler"),
                    Kind::Spoiler {
                        reason: Some(reason),
                    } => {
                        out.push_str(" data-mx-spoiler=\"");
                        escape(&mut out, reason);
                        out.push('"');
                    }
                    _ => {}
                }
                out.push('>');
                open.push(tag);
            }
            RichToken::Close => {
                if let Some(tag) = open.pop() {
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
            RichToken::Text { source, len } => escape(&mut out, run(input, *source, *len)),
            RichToken::Break { .. } => out.push_str("<br>"),
            RichToken::Rule { .. } => out.push_str("<hr>"),
            // A draft makes none but custom emoji, whose name is the text
            // that stood for it. The height is the specification's.
            RichToken::Image { src, alt, .. } => {
                let name = alt.as_deref().unwrap_or_default();
                out.push_str("<img data-mx-emoticon src=\"");
                escape(&mut out, src);
                for (name_of, value) in [("alt", name), ("title", name)] {
                    // Writing to a `String` cannot fail.
                    let _written = write!(out, "\" {name_of}=\"");
                    escape(&mut out, value);
                }
                out.push_str("\" height=\"32\">");
            }
        }
    }
    out
}

/// Writes `text` so that HTML reads it as text, in an element or in a quoted
/// attribute.
fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// The sanitizer's output as plain text, with [`HIDDEN`] for each spoiler.
/// It is written from the kept tokens rather than cut out of the draft, so
/// that no slip in where a spoiler stands can show a part of it. `mentions`
/// are the positions in `input` of the links that are mentions, whose text
/// says enough.
fn plain_text(input: &[HtmlToken], rich: &RichText, mentions: &BTreeSet<usize>) -> String {
    let mut out = Plain::default();
    // Each open node, with where its text starts and whether it is a mention.
    let mut open: Vec<(&Kind, usize, bool)> = Vec::new();
    // The next number of each open list; none for a bullet list.
    let mut lists: Vec<Option<u64>> = Vec::new();
    // How many nodes are open from the outermost open spoiler on.
    let mut hidden = 0usize;
    for token in rich.tokens() {
        if hidden > 0 {
            match token {
                RichToken::Open { .. } => hidden += 1,
                RichToken::Close => hidden -= 1,
                _ => {}
            }
            continue;
        }
        match token {
            RichToken::Open { kind, source } => {
                match kind {
                    Kind::Spoiler { .. } => {
                        out.text(HIDDEN);
                        hidden = 1;
                        continue;
                    }
                    Kind::Quote => {
                        out.block();
                        out.quotes += 1;
                    }
                    Kind::BulletList => lists.push(None),
                    Kind::OrderedList { start } => lists.push(Some(start.unwrap_or(1))),
                    Kind::Item => {
                        out.block();
                        out.marker = match lists.last_mut() {
                            Some(Some(number)) => {
                                let marker = format!("{number}. ");
                                *number = number.saturating_add(1);
                                marker
                            }
                            _ => "- ".to_owned(),
                        };
                    }
                    Kind::Paragraph
                    | Kind::Heading(_)
                    | Kind::CodeBlock
                    | Kind::Table
                    | Kind::Row
                    | Kind::Caption
                    | Kind::Details
                    | Kind::Summary => out.block(),
                    Kind::Cell { .. } if !out.fresh() => out.text(" | "),
                    _ => {}
                }
                open.push((kind, out.text.len(), mentions.contains(source)));
            }
            RichToken::Close => match open.pop() {
                Some((Kind::Quote, ..)) => {
                    out.block();
                    out.quotes -= 1;
                }
                Some((Kind::BulletList | Kind::OrderedList { .. }, ..)) => {
                    lists.pop();
                    out.block();
                }
                Some((
                    Kind::Link { href } | Kind::MatrixLink { href } | Kind::AppLink { href },
                    start,
                    false,
                )) => {
                    let named = out.text.get(start..).unwrap_or_default().trim();
                    if !href.ends_with(named) || named.is_empty() {
                        out.text(&format!(" ({href})"));
                    }
                }
                Some((kind, ..)) if is_block(kind) => out.block(),
                _ => {}
            },
            RichToken::Text { source, len } => out.text(run(input, *source, *len)),
            RichToken::Break { .. } => out.line(),
            RichToken::Rule { .. } => {
                out.block();
                out.text("---");
                out.block();
            }
            RichToken::Image { source, .. } => {
                if let Some(HtmlToken::Open { attrs, .. }) = input.get(*source)
                    && let Some(text) = emoji_text(attrs)
                {
                    out.text(&text);
                }
            }
        }
    }
    out.text.truncate(out.text.trim_end().len());
    out.text
}

/// What a received formatted body says, as plain text with [`HIDDEN`] for
/// each spoiler, or nothing when the sanitizer kept no text. A link to a
/// person or a room in Matrix is its text alone, as the message shows it.
pub(crate) fn without_spoilers(html: &str) -> Option<String> {
    said(&crate::html::tokens(html))
}

/// [`without_spoilers`], or nothing where reading `html` costs more than
/// [`crate::html::tokens_within`] allows.
pub(crate) fn said_within(html: &str, most: usize, until: std::time::Instant) -> Option<String> {
    said(&crate::html::tokens_within(html, most, until)?)
}

fn said(tokens: &[HtmlToken]) -> Option<String> {
    let rich = kept(tokens);
    let mentions = rich.tokens().iter().filter_map(|token| match token {
        RichToken::Open {
            kind: Kind::MatrixLink { .. },
            source,
        } => Some(*source),
        _ => None,
    });
    let text = plain_text(tokens, &rich, &mentions.collect());
    (!text.is_empty()).then_some(text)
}

/// Whether what follows a node of this kind starts a line of its own.
fn is_block(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Paragraph
            | Kind::Heading(_)
            | Kind::Item
            | Kind::CodeBlock
            | Kind::Table
            | Kind::Row
            | Kind::Caption
            | Kind::Details
            | Kind::Summary
    )
}

/// Plain text being written, by line.
#[derive(Default)]
struct Plain {
    text: String,
    /// Whether the current line holds something.
    begun: bool,
    /// How many quotations are open.
    quotes: usize,
    /// The list item's marker the next text stands after.
    marker: String,
}

impl Plain {
    fn fresh(&self) -> bool {
        !self.begun
    }

    fn line(&mut self) {
        self.text.push('\n');
        self.begun = false;
    }

    /// Starts a line, unless the current one is still empty.
    fn block(&mut self) {
        if self.begun {
            self.line();
        }
    }

    fn text(&mut self, text: &str) {
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                self.line();
            }
            if line.is_empty() {
                continue;
            }
            if !self.begun {
                for _ in 0..self.quotes {
                    self.text.push_str("> ");
                }
                self.text.push_str(&std::mem::take(&mut self.marker));
                self.begun = true;
            }
            self.text.push_str(line);
        }
    }
}

/// Where the formatting of `draft` stands in it, as UTF-8 byte ranges, an
/// outer stretch before the ones inside it. A draft too long to go out
/// formatted, which [`render`] sends as typed, has none.
#[must_use]
pub fn marks(draft: &str) -> Vec<(Range<usize>, Mark)> {
    marks_with(draft, &[])
}

/// As [`marks`], for a draft with `mentions`, each of them in one stretch
/// with what is around it.
#[must_use]
pub fn marks_with(draft: &str, mentions: &[Named]) -> Vec<(Range<usize>, Mark)> {
    let stood = Stood::of(draft, mentions);
    let source = Source::of(&stood.text);
    let arena = Arena::new();
    let root = parse_document(&arena, &source.text, &options());
    if let Composed::TooLong { spoiler: false } = compose(root, &source, &stood, draft) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for node in root.descendants() {
        let data = node.data();
        let Some(whole) = source.range(data.sourcepos) else {
            continue;
        };
        // The markup on either side of what is inside the node.
        let around = || {
            // Read by its ends, since a child may be a [`GAP`] alone.
            let first = node.first_child().and_then(|child| {
                let start = child.data().sourcepos.start;
                source.place(start.line, start.column)
            });
            let last = node.last_child().and_then(|child| {
                let end = child.data().sourcepos.end;
                source.place(end.line, end.column + 1)
            });
            let first = first.unwrap_or(whole.end);
            let last = last.unwrap_or(whole.end);
            [whole.start..first, last..whole.end]
        };
        let none = || [0..0, 0..0];
        let (mark, markup) = match &data.value {
            NodeValue::Strong(_) => (Some(Mark::Bold), around()),
            NodeValue::Emph(_) => (Some(Mark::Italic), around()),
            NodeValue::Underline => (Some(Mark::Underline), around()),
            NodeValue::Strikethrough(_) => (Some(Mark::Strike), around()),
            NodeValue::SpoileredText => (Some(Mark::Spoiler), around()),
            NodeValue::Heading(_) => (Some(Mark::Heading), around()),
            NodeValue::Subtext => (Some(Mark::Small), around()),
            NodeValue::BlockQuote => (Some(Mark::Quote), none()),
            NodeValue::CodeBlock(_) => (Some(Mark::Code), none()),
            NodeValue::Code(code) => {
                let ticks = code.num_backticks;
                let markup = [
                    whole.start..whole.start + ticks,
                    whole.end.saturating_sub(ticks)..whole.end,
                ];
                (Some(Mark::Code), markup)
            }
            NodeValue::Link(_) | NodeValue::Image(_) if sent_as_link(node, &source) => {
                (Some(Mark::Link), around())
            }
            NodeValue::Item(_) => {
                let [before, _] = around();
                (None, [before, 0..0])
            }
            NodeValue::ThematicBreak(_) => (Some(Mark::Markup), none()),
            _ => continue,
        };
        out.extend(mark.map(|mark| (whole.clone(), mark)));
        out.extend(markup.map(|range| (range, Mark::Markup)));
    }
    for (range, _) in &mut out {
        *range = stood.place(range.start)..stood.place(range.end);
    }
    out.retain(|(range, _)| {
        range.start < range.end
            && draft.is_char_boundary(range.start)
            && draft.is_char_boundary(range.end)
    });
    out
}

#[cfg(test)]
#[path = "markdown/tests.rs"]
mod tests;
