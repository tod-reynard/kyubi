// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is copied of a message with its formatting: the HTML that goes on
//! the clipboard beside the plain text
//! ([D1330](../../../../../docs/architecture.md#decision-records)).
//!
//! It says what the plain text says and no more, but for a link's address:
//! both are made of the pieces the core cuts a stretch into (component 86),
//! so a masked spoiler is "(spoiler)" in both. Which links keep their
//! address, whether there is any HTML, and how the containers of the blocks
//! are opened and closed is the core's too (`kyubi_core::formatted_copy`,
//! component 224). Written here is the markup itself (EX-5).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use kyubi_core::copied::copied_pieces;
use kyubi_core::formatted_copy::{CopyShape, PartFacts, Step, copy_shape, link_shown, nest};
use kyubi_core::rich_text::{Kind, RichToken};
use kyubi_matrix::account::rows::TimelineRow;

use super::{Block, BlockKind, Prepared, SPOILER_MASK_TEXT, Slot, cached, reading, user_of};
use crate::workspace::Workspace;

/// A container of blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Quote,
    Bullets,
    /// An ordered list, with the number it starts at.
    Numbers(u64),
    /// An item, with its number in an ordered list.
    Item(Option<u64>),
    Table,
    Row,
    Cell {
        header: bool,
        column: u16,
    },
    Caption,
}

/// A container and its number, which no other of the message has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Holder {
    id: u64,
    what: Held,
}

/// The containers open on the walk over a message's tokens, outermost first.
#[derive(Default)]
pub(super) struct Within {
    path: Vec<Holder>,
    /// Of each open element, whether it is one of `path`.
    opened: Vec<bool>,
    /// What the last token does to `path`, once the walk is past it: the
    /// block that ends at a tag is still inside what the tag closes, and
    /// outside what it opens.
    entering: Option<Held>,
    leaving: bool,
    /// How many there have been.
    made: u64,
    /// The next number of each open list, and the next column of each row.
    numbers: Vec<Option<u64>>,
    columns: Vec<u16>,
}

impl Within {
    /// Goes on to `token`, or past the last one. Where that changed the path,
    /// the path.
    pub(super) fn step(&mut self, token: Option<&RichToken>) -> Option<&[Holder]> {
        let changed = self.settle();
        match token {
            Some(RichToken::Open { kind, .. }) => {
                self.entering = self.held(kind);
                self.opened.push(self.entering.is_some());
            }
            Some(RichToken::Close) => self.leaving = self.opened.pop() == Some(true),
            _ => {}
        }
        changed.then_some(&self.path)
    }

    fn settle(&mut self) -> bool {
        let left = std::mem::take(&mut self.leaving)
            .then(|| self.path.pop())
            .flatten();
        match left.map(|holder| holder.what) {
            Some(Held::Bullets | Held::Numbers(_)) => {
                self.numbers.pop();
            }
            Some(Held::Row) => {
                self.columns.pop();
            }
            _ => {}
        }
        let Some(what) = self.entering.take() else {
            return left.is_some();
        };
        match what {
            Held::Bullets => self.numbers.push(None),
            Held::Numbers(start) => self.numbers.push(Some(start)),
            Held::Row => self.columns.push(0),
            _ => {}
        }
        self.made += 1;
        self.path.push(Holder {
            id: self.made,
            what,
        });
        true
    }

    fn held(&mut self, kind: &Kind) -> Option<Held> {
        Some(match kind {
            Kind::Quote => Held::Quote,
            Kind::BulletList => Held::Bullets,
            Kind::OrderedList { start } => Held::Numbers(start.unwrap_or(1)),
            Kind::Item => Held::Item(match self.numbers.last_mut() {
                Some(Some(next)) => {
                    let number = *next;
                    *next = next.saturating_add(1);
                    Some(number)
                }
                _ => None,
            }),
            Kind::Table => Held::Table,
            Kind::Row => Held::Row,
            Kind::Cell { header } => {
                let column = self.columns.last_mut().map_or(0, |next| {
                    let column = *next;
                    *next = next.saturating_add(1);
                    column
                });
                Held::Cell {
                    header: *header,
                    column,
                }
            }
            Kind::Caption => Held::Caption,
            _ => return None,
        })
    }
}

/// What is copied of one block.
#[derive(Clone)]
pub(in crate::workspace) struct Part {
    kind: BlockKind,
    within: Vec<Holder>,
    language: Option<String>,
    /// The stretch as HTML, with nothing of the block around it.
    html: String,
    /// Whether anything in the stretch is formatted.
    marked: bool,
    /// Whether the stretch is all of the block.
    whole: bool,
}

/// How a part is made, once it is asked for.
pub(in crate::workspace) type MakePart = Rc<dyn Fn() -> Option<Part>>;

impl Part {
    /// A block of text with no formatting.
    pub(in crate::workspace) fn plain(text: &str) -> Self {
        let mut html = String::new();
        push_text(&mut html, text, false);
        Self {
            kind: BlockKind::Text,
            within: Vec::new(),
            language: None,
            html,
            marked: false,
            whole: true,
        }
    }

    fn facts(&self) -> PartFacts {
        PartFacts {
            bare: self.kind == BlockKind::Text && self.within.is_empty(),
            marked: self.marked,
        }
    }
}

/// The inline formatting a stretch of text may be in, each by the number
/// that `nest` knows it by. A link or a spoiler adds its own place.
const BOLD: u64 = 1;
const ITALIC: u64 = 2;
const UNDERLINE: u64 = 3;
const STRIKE: u64 = 4;
const CODE: u64 = 5;
const LINK: u64 = 1 << 32;
const SPOILER: u64 = 1 << 33;

fn numbered(kind: u64, place: usize) -> u64 {
    kind | u64::from(u32::try_from(place).unwrap_or(u32::MAX))
}

impl Prepared {
    /// What the stretch `range` of block `at`, as it is drawn, is copied as
    /// with its formatting. The arguments are those of [`Prepared::said`].
    pub(super) fn part(
        &self,
        at: usize,
        changed: Option<&Block>,
        range: &Range<usize>,
        revealed: bool,
    ) -> Option<Part> {
        let block = changed.or_else(|| self.drawn(revealed).get(at))?;
        Some(self.part_of(block, range, revealed))
    }

    /// The whole message with its spoilers masked, block by block.
    fn parts(&self) -> Vec<Part> {
        let blocks = self.blocks.iter();
        blocks
            .map(|block| self.part_of(block, &(0..block.text.len()), false))
            .collect()
    }

    fn part_of(&self, block: &Block, range: &Range<usize>, revealed: bool) -> Part {
        // The marker of an item is the list's to draw.
        let from = match block.text.find(' ') {
            Some(at) if block.item => at + 1,
            _ => 0,
        };
        let (html, marked) = self.inline(block, range.start.max(from)..range.end, revealed);
        Part {
            kind: block.kind,
            within: block.within.clone(),
            language: block.language.clone(),
            html,
            marked,
            whole: range.start <= from && range.end >= block.text.len(),
        }
    }

    /// The address link `place` is copied with: none where it names a
    /// person, whom a copy names without a link, and none where a masked
    /// spoiler hides any part of it (FC-11). The blocks are the message's
    /// own, since a label stands for a spoiler in those that are drawn.
    fn address(&self, place: usize, revealed: bool) -> Option<&str> {
        let href = self.links.get(place)?;
        let shown = revealed
            || self.blocks.iter().all(|block| {
                let mut links = block.links.iter().filter(|(_, at)| *at == place);
                links.all(|(range, _)| link_shown(range.clone(), &block.spoilers))
            });
        (shown && user_of(href).is_none()).then_some(href.as_str())
    }

    /// The text at `range` of `block` as HTML, and whether any of it is
    /// formatted.
    fn inline(&self, block: &Block, range: Range<usize>, revealed: bool) -> (String, bool) {
        let code = block.kind == BlockKind::Code;
        // The masks are of the text that is sliced, as in `push_shown`.
        let masks: &[Range<usize>] = if revealed { &[] } else { &block.spoilers };
        let mut paths: Vec<Vec<u64>> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut marked = false;
        for piece in copied_pieces(range.start, range.end, masks) {
            if piece.masked {
                paths.push(Vec::new());
                texts.push(SPOILER_MASK_TEXT.to_owned());
                continue;
            }
            let mut from = piece.from;
            while from < piece.to {
                // The styles stand in order, and none lies over another.
                let next = block.styles.partition_point(|(r, _)| r.end <= from);
                let style = block.styles.get(next);
                let (to, style) = match style {
                    Some((r, style)) if r.start <= from => (r.end, Some(style)),
                    Some((r, _)) => (r.start, None),
                    None => (piece.to, None),
                };
                let to = to.min(piece.to);
                let mut path = Vec::new();
                if !code {
                    let link = block.links.iter().find(|(r, _)| r.contains(&from));
                    if let Some((r, place)) = link
                        && let Some(href) = self.address(*place, revealed)
                    {
                        path.push(numbered(LINK, *place));
                        marked |=
                            !block.pills.contains(r) && block.text.get(r.clone()) != Some(href);
                    }
                    let spoiler = block.spoilers.iter().position(|r| r.contains(&from));
                    let style = style.copied().unwrap_or_default();
                    let marks = path.len();
                    path.extend(spoiler.map(|place| numbered(SPOILER, place)));
                    for (on, mark) in [
                        (style.bold, BOLD),
                        (style.italic, ITALIC),
                        (style.underline, UNDERLINE),
                        (style.strike, STRIKE),
                        (style.code, CODE),
                    ] {
                        path.extend(on.then_some(mark));
                    }
                    marked |= path.len() > marks;
                }
                let mut text = String::new();
                block.push_said(&mut text, &(from..to));
                paths.push(path);
                texts.push(text);
                from = to;
            }
        }
        let mut html = String::new();
        let mut closes: Vec<&str> = Vec::new();
        for step in nest(&paths) {
            match step {
                Step::Open { part, level } => {
                    let id = paths.get(part).and_then(|path| path.get(level));
                    closes.push(self.open_inline(id.copied().unwrap_or_default(), &mut html));
                }
                Step::Part { part } => {
                    push_text(&mut html, texts.get(part).map_or("", String::as_str), code);
                }
                Step::Close => html.push_str(closes.pop().unwrap_or_default()),
            }
        }
        (html, marked)
    }

    /// Writes the start of the inline that `id` numbers, and gives its end.
    fn open_inline(&self, id: u64, html: &mut String) -> &'static str {
        let (start, end) = match id {
            BOLD => ("<strong>", "</strong>"),
            ITALIC => ("<em>", "</em>"),
            UNDERLINE => ("<u>", "</u>"),
            STRIKE => ("<del>", "</del>"),
            CODE => ("<code>", "</code>"),
            id if id & SPOILER != 0 => ("<span data-mx-spoiler>", "</span>"),
            id => {
                let place = usize::try_from(id & u64::from(u32::MAX)).ok();
                let href = place.and_then(|place| self.links.get(place));
                html.push_str("<a href=\"");
                push_escaped(html, href.map_or("", String::as_str));
                ("\">", "</a>")
            }
        };
        html.push_str(start);
        end
    }
}

/// Writes `text` with what HTML reads as markup escaped.
fn push_escaped(html: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            c => html.push(c),
        }
    }
}

/// Writes `text`, whose line ends are its own in `code` and breaks
/// elsewhere.
fn push_text(html: &mut String, text: &str, code: bool) {
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            html.push_str(if code { "\n" } else { "<br>" });
        }
        push_escaped(html, line);
    }
}

/// How many cells a row is filled up to, so that one long row of a hostile
/// table does not lengthen all others.
const MOST_FILLED: u16 = 64;

/// The HTML of a copy of `parts`, each with its message's place among those
/// copied, or nothing where the plain text says it all or is asked for.
pub(in crate::workspace) fn html_of(parts: &[(usize, Part)], plain: bool) -> Option<String> {
    let facts: Vec<PartFacts> = parts.iter().map(|(_, part)| part.facts()).collect();
    let whole = parts.first().is_some_and(|(_, part)| part.whole);
    match copy_shape(&facts, whole, plain) {
        CopyShape::Plain => None,
        CopyShape::Inline => parts.first().map(|(_, part)| part.html.clone()),
        CopyShape::Blocks => Some(blocks_of(parts)),
    }
}

/// The blocks of `parts` in their containers.
fn blocks_of(parts: &[(usize, Part)]) -> String {
    // Two messages number their containers alike.
    let number = |message: usize, holder: &Holder| {
        (u64::try_from(message).unwrap_or(u64::MAX) << 32) | holder.id
    };
    let mut widest: HashMap<u64, u16> = HashMap::new();
    let mut paths: Vec<Vec<u64>> = Vec::with_capacity(parts.len());
    for (message, part) in parts {
        let path: Vec<u64> = part.within.iter().map(|h| number(*message, h)).collect();
        for (level, holder) in part.within.iter().enumerate() {
            if let Held::Cell { column, .. } = holder.what
                && let Some(table) = level.checked_sub(2).and_then(|level| path.get(level))
            {
                let most = widest.entry(*table).or_default();
                *most = (*most).max(column.saturating_add(1)).min(MOST_FILLED);
            }
        }
        paths.push(path);
    }
    let mut html = String::new();
    let mut open: Vec<Held> = Vec::new();
    // Of each open row, how many cells it has and how many it needs.
    let mut rows: Vec<(u16, u16)> = Vec::new();
    // Whether the next part is the first of what it stands in.
    let mut first = false;
    for step in nest(&paths) {
        match step {
            Step::Open { part, level } => {
                let Some((_, of)) = parts.get(part) else {
                    continue;
                };
                let Some(holder) = of.within.get(level) else {
                    continue;
                };
                let inner = of.within.get(level + 1).map(|holder| holder.what);
                if holder.what == Held::Row {
                    let table = level.checked_sub(1).and_then(|at| paths.get(part)?.get(at));
                    let most = table.and_then(|table| widest.get(table)).copied();
                    rows.push((0, most.unwrap_or_default()));
                }
                open_holder(&mut html, holder.what, inner, &mut rows);
                open.push(holder.what);
                first = true;
            }
            Step::Part { part } => {
                if let Some((_, of)) = parts.get(part) {
                    push_block(&mut html, of, first);
                }
                first = false;
            }
            Step::Close => {
                if let Some(what) = open.pop() {
                    close_holder(&mut html, what, &mut rows);
                }
            }
        }
    }
    html
}

/// Writes the start of a container, `inner` being the next one in it.
fn open_holder(html: &mut String, what: Held, inner: Option<Held>, rows: &mut [(u16, u16)]) {
    match what {
        Held::Quote => html.push_str("<blockquote>"),
        Held::Bullets => html.push_str("<ul>"),
        // A list goes on at the number of the first item that is copied.
        Held::Numbers(start) => {
            let number = match inner {
                Some(Held::Item(Some(number))) => number,
                _ => start,
            };
            if number == 1 {
                html.push_str("<ol>");
            } else {
                let _ok = write!(html, "<ol start=\"{number}\">");
            }
        }
        Held::Item(_) => html.push_str("<li>"),
        Held::Table => html.push_str("<table>"),
        Held::Row => html.push_str("<tr>"),
        Held::Cell { header, column } => {
            // A cell with nothing in it is no part, and keeps its place.
            if let Some((cells, _)) = rows.last_mut() {
                fill(html, cells, column.min(MOST_FILLED));
                *cells = cells.saturating_add(1);
            }
            html.push_str(if header { "<th>" } else { "<td>" });
        }
        Held::Caption => html.push_str("<caption>"),
    }
}

/// Writes empty cells until a row that has `cells` has `most`.
fn fill(html: &mut String, cells: &mut u16, most: u16) {
    while *cells < most {
        html.push_str("<td></td>");
        *cells += 1;
    }
}

fn close_holder(html: &mut String, what: Held, rows: &mut Vec<(u16, u16)>) {
    let end = match what {
        Held::Quote => "</blockquote>",
        Held::Bullets => "</ul>",
        Held::Numbers(_) => "</ol>",
        Held::Item(_) => "</li>",
        Held::Table => "</table>",
        Held::Row => {
            if let Some((mut cells, most)) = rows.pop() {
                fill(html, &mut cells, most);
            }
            "</tr>"
        }
        Held::Cell { header: true, .. } => "</th>",
        Held::Cell { header: false, .. } => "</td>",
        Held::Caption => "</caption>",
    };
    html.push_str(end);
}

/// Writes one block. The first text of an item or a cell is its own.
fn push_block(html: &mut String, part: &Part, first: bool) {
    let inside = part.within.last().map(|holder| holder.what);
    // Text that stands in no cell of its table: a row past those that are
    // laid out.
    let (before, after) = match inside {
        Some(Held::Row) => ("<td>", "</td>"),
        Some(Held::Table) => ("<tr><td>", "</td></tr>"),
        _ => ("", ""),
    };
    html.push_str(before);
    let text = &part.html;
    let _ok = match part.kind {
        BlockKind::Rule => write!(html, "<hr>"),
        BlockKind::Heading(level) => write!(html, "<h{level}>{text}</h{level}>"),
        BlockKind::Small => write!(html, "<p><sub>{text}</sub></p>"),
        BlockKind::Code => {
            html.push_str("<pre><code");
            if let Some(language) = &part.language {
                html.push_str(" class=\"language-");
                push_escaped(html, language);
                html.push('"');
            }
            write!(html, ">{text}</code></pre>")
        }
        BlockKind::Text | BlockKind::Quote => match inside {
            Some(Held::Item(_) | Held::Cell { .. } | Held::Caption) if first => {
                write!(html, "{text}")
            }
            Some(Held::Row | Held::Table) => write!(html, "{text}"),
            _ => write!(html, "<p>{text}</p>"),
        },
    };
    html.push_str(after);
}

impl Workspace {
    /// The HTML that goes beside the text of message `row` where all of it
    /// is copied, its spoilers masked as [`Workspace::masked_body`] has them.
    /// It is of the text the window draws, which a sender can make another
    /// than the `body` that is copied beside it. None of a message that is
    /// drawn shortened, since the plain text is all of it.
    pub(in crate::workspace) fn formatted_row(&self, row: &TimelineRow) -> Option<String> {
        let Some(Slot::Done(Some(rich))) = cached(row.rich_html()?, reading(&self.tokens)) else {
            return None;
        };
        if rich.shortened {
            return None;
        }
        let parts: Vec<(usize, Part)> = rich.parts().into_iter().map(|part| (0, part)).collect();
        html_of(&parts, false)
    }
}

/// How the part of a drawn block is made when it is copied.
pub(super) fn make_part(
    rich: &Arc<Prepared>,
    at: usize,
    changed: Option<&Rc<Block>>,
    range: &Range<usize>,
    revealed: bool,
) -> MakePart {
    let (rich, changed, range) = (Arc::clone(rich), changed.cloned(), range.clone());
    Rc::new(move || rich.part(at, changed.as_deref(), &range, revealed))
}

#[cfg(test)]
mod tests;
