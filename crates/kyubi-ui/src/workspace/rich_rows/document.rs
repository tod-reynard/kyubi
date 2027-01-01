// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Markdown file as the media viewer shows it (D571): the blocks a
//! formatted message is drawn as, from the same sanitizer within a file's
//! limits, in a column that scrolls.
//!
//! Nothing in it is hidden or folded: its spoilers are shown and its
//! `details` are open, since the file was opened to be read. An image is its
//! description, since nothing is fetched, and a link is opened as one in a
//! message is.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, FontWeight, HighlightStyle, IntoElement as _, ParentElement as _, Styled as _,
    WeakEntity, div, px,
};
use kyubi_core::rich_text::{HtmlToken, Limits, Theme};
use kyubi_core::text_file::{CharShown, MarkdownView, char_name, char_shown};
use kyubi_matrix::account::rows::RowKey;

use super::super::Workspace;
use super::super::text_select::{self, Picked};
use super::{Block, BlockKind, Prepared, Presses, Spot, draw_table, prepare_within, steps};
use crate::syntax::FILE_TIME;
use crate::theme::{Tokens, scaled, spaced};

/// The widest a line of it is drawn: longer ones are hard to read.
const COLUMN: f32 = 760.;

/// The most bytes of a paragraph, and of a block of code, drawn as one item:
/// the text system lays out all of an item at once, and the whole file can
/// be one paragraph. One of code costs less, and shows where it was parted.
const PARAGRAPH: usize = 8 << 10;
const CODE: usize = 32 << 10;

/// A Markdown file, ready to draw.
pub(in crate::workspace) struct Document {
    rich: Arc<Prepared>,
    items: Vec<Item>,
}

/// An item of the list a document is drawn as.
struct Item {
    /// Its blocks: one, or those of a table.
    blocks: Range<usize>,
    /// How far it stands from the item above.
    above: f32,
}

/// The most cells of a table drawn as one item, as many as a message's can
/// have or so: the item is drawn whole while any of it is in sight.
const CELLS: usize = 2_000;

/// How long reading a file as HTML may take, which is far more than any
/// honest one needs. The tests run unoptimized and many at a time.
const PARSE_TIME: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 5 });

/// `text` with the name of each character that cannot be seen in its place,
/// as the file's source has it (D570). `before` is the character before it.
fn named(text: String, before: &mut Option<char>) -> String {
    let mut shown = |c: char| char_shown(c, before.replace(c)) == CharShown::Named;
    let places: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| shown(*c)).collect();
    if places.is_empty() {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, c) in places {
        out.push_str(text.get(from..at).unwrap_or_default());
        out.push_str(&char_name(c));
        from = at + c.len_utf8();
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// `html` with each image as its description, and what cannot be seen named.
/// The sanitizer keeps an image of a homeserver alone, as in a message, and
/// a file's are elsewhere.
fn described(html: Vec<HtmlToken>) -> Vec<HtmlToken> {
    let mut before = None;
    let mut html = html.into_iter();
    let mut out = Vec::with_capacity(html.len());
    while let Some(token) = html.next() {
        match token {
            HtmlToken::Open { tag, attrs } if tag == "img" => {
                let alt = attrs.iter().find(|attr| attr.name == "alt");
                let shown = match alt
                    .map(|alt| alt.value.trim())
                    .filter(|alt| !alt.is_empty())
                {
                    Some(alt) => format!("[image: {alt}]"),
                    None => "[image]".to_owned(),
                };
                out.push(HtmlToken::Text(named(shown, &mut before)));
                // Its end: the element holds nothing.
                html.next();
            }
            HtmlToken::Text(text) => out.push(HtmlToken::Text(named(text, &mut before))),
            token => out.push(token),
        }
    }
    out
}

/// Reads the Markdown file `text`.
///
/// # Errors
///
/// Why its source is shown alone, as the core says.
pub(in crate::workspace) fn read(text: &str, theme: Theme) -> Result<Document, MarkdownView> {
    let html = kyubi_matrix::markdown_file::file_tokens(text, Instant::now() + PARSE_TIME)?;
    let until = Some(Instant::now() + FILE_TIME);
    let input = described(html);
    let mut rich =
        prepare_within(input, false, theme, Limits::document(), until).unwrap_or_else(|| {
            Prepared {
                blocks: Vec::new(),
                links: Vec::new(),
                shortened: false,
                details: 0,
                labelled: None,
            }
        });
    let mut items: Vec<Item> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    for block in std::mem::take(&mut rich.blocks) {
        let table = |block: &Block| block.cell.map(|cell| cell.table);
        let last = blocks.last();
        if table(&block).is_some()
            && last.and_then(table) == table(&block)
            && let Some(item) = items.last_mut()
        {
            let row = |block: &Block| block.cell.map(|cell| cell.row);
            let full = item.blocks.len() >= CELLS && last.and_then(row) != row(&block)
                || item.blocks.len() >= 2 * CELLS;
            blocks.push(block);
            if full {
                items.push(Item {
                    blocks: blocks.len() - 1..blocks.len(),
                    above: 0.,
                });
            } else {
                item.blocks.end = blocks.len();
            }
            continue;
        }
        let mut above = match last {
            None => 16.,
            Some(last) if last.item && block.item => 3.,
            Some(_) => 10.,
        };
        if let BlockKind::Heading(level) = block.kind {
            above += heading(level).1;
        }
        let most = match block.kind {
            _ if block.cell.is_some() => usize::MAX,
            BlockKind::Code => CODE,
            _ => PARAGRAPH,
        };
        for part in block.parts(most) {
            blocks.push(part);
            items.push(Item {
                blocks: blocks.len() - 1..blocks.len(),
                above: std::mem::take(&mut above),
            });
        }
    }
    rich.blocks = blocks;
    Ok(Document {
        rich: Arc::new(rich),
        items,
    })
}

/// The theme a document is read for.
pub(in crate::workspace) fn theme(t: &Tokens) -> Theme {
    super::reading(t)
}

impl Document {
    /// How many items its list has.
    pub(in crate::workspace) const fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the end was cut off, being past the limits.
    pub(in crate::workspace) fn shortened(&self) -> bool {
        self.rich.shortened
    }

    /// Where link `at` goes.
    pub(in crate::workspace) fn link(&self, at: usize) -> Option<&str> {
        self.rich.links.get(at).map(String::as_str)
    }

    /// What the document shows for link `at`.
    pub(in crate::workspace) fn link_text(&self, at: usize) -> String {
        self.rich.link_text(at)
    }
}

/// How large a heading of `level` is drawn, and how far from what is above.
const fn heading(level: u8) -> (f32, f32) {
    match level {
        0 | 1 => (22., 14.),
        2 => (18., 12.),
        3 => (15.5, 10.),
        _ => (13.5, 8.),
    }
}

impl Workspace {
    /// Item `ix` of `document`, drawn with the names of the message `(p,
    /// key)` it is of. A press on its link dispatches what `link` gives for
    /// the link's place.
    pub(in crate::workspace) fn render_document_item(
        &self,
        (document, ix): (&Document, usize),
        (p, key): (u64, RowKey),
        picked: &Picked,
        link: super::OpensLink,
        workspace: &WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let (blocks, above) = document
            .items
            .get(ix)
            .map_or_default(|item| (item.blocks.clone(), item.above));
        let presses = Presses {
            link,
            // It draws none that is masked.
            spoiler: Rc::new(|| Box::new(gpui::NoAction)),
        };
        let mut cells = Vec::new();
        let mut line = None;
        for at in blocks {
            let Some(block) = document.rich.blocks.get(at) else {
                continue;
            };
            let left = steps(block.indent - block.cell.map_or(0, |c| c.indent.min(block.indent)));
            let drawn = if block.kind == BlockKind::Rule {
                div().my_1().h(px(1.)).bg(t.divider)
            } else {
                self.draw_block(
                    &document.rich,
                    block,
                    &Spot {
                        place: (p, key, at),
                        order: text_select::order(at, 0),
                        name: "viewer",
                        id: "kyubi.media_viewer",
                        revealed: true,
                        picked,
                        presses: &presses,
                        account: self
                            .panel_numbered(p)
                            .and_then(|panel| self.panel_account(panel)),
                        actor: HighlightStyle::default(),
                        // Its images are their descriptions.
                        emoji: &|_| None,
                        workspace,
                        // It stands in no room.
                        links_in: None,
                    },
                    cx,
                )
                .0
            };
            let drawn = match block.kind {
                BlockKind::Heading(level) => {
                    let (size, _) = heading(level);
                    drawn
                        .text_size(scaled(size))
                        .line_height(scaled(size * 1.35))
                }
                _ if block.fold.summary.is_some() => drawn.font_weight(FontWeight::BOLD),
                _ => drawn,
            };
            let drawn = drawn.ml(left).into_any_element();
            match block.cell {
                Some(cell) => cells.push((cell, drawn)),
                None => line = Some(drawn),
            }
        }
        let item = if cells.is_empty() {
            line
        } else {
            Some(draw_table(cells, t))
        };
        div()
            .w_full()
            .flex()
            .flex_row()
            .justify_center()
            .px(scaled(16.))
            .pt(spaced(above))
            .pb(spaced(if ix + 1 == document.len() { 24. } else { 0. }))
            .child(
                div()
                    .w_full()
                    .max_w(scaled(COLUMN))
                    .min_w_0()
                    .children(item),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image of a file, from Markdown or HTML, is its description, also in a
    /// link, and one very long paragraph or block of code is drawn in parts that
    /// lose nothing, as few as they can be, with each link whole.
    #[test]
    fn a_document_is_drawn_in_bounded_parts() {
        let look = || theme(&Tokens::for_look(kyubi_core::appearance::ThemeMode::Light));
        let texts = |text: &str| -> Vec<String> {
            read(text, look()).map_or_else(
                |_| Vec::new(),
                |document| {
                    document
                        .rich
                        .blocks
                        .iter()
                        .map(|block| block.text.clone())
                        .collect()
                },
            )
        };
        assert_eq!(
            texts(
                "![a plan](https://example.org/a.png) ![](b.png)\n\n<p><img alt=\"wide\" src=\"c.png\"> x</p>\n\n[![ok](d.svg)](https://example.org)"
            ),
            ["[image: a plan] [image]", "[image: wide] x", "[image: ok]"]
        );
        let words = "狐 and fox ".repeat(20_000);
        let parts = texts(&words);
        assert!(parts.iter().all(|part| part.len() <= 8 << 10));
        assert_eq!(parts.len(), words.len().div_ceil(8 << 10));
        assert_eq!(parts.concat().trim_end(), words.trim_end());
        let code = "let x = 1;\n\n".repeat(20_000);
        let parts = texts(&format!("```\n{code}```\n"));
        assert!(parts.iter().all(|part| part.len() <= 32 << 10));
        assert_eq!(parts.join("\n"), code.trim_end());
        let link = format!(
            "{}[{}](https://example.org) end",
            "a ".repeat(4_000),
            "b ".repeat(9_000)
        );
        let parts = texts(&link);
        assert!(
            parts
                .iter()
                .any(|part| part.trim_end() == "b ".repeat(9_000).trim_end())
        );
        assert_eq!(texts(&"x".repeat(20_000)).len(), 3);
    }

    /// A table is drawn in parts too, each of whole rows where one is not
    /// longer than a part.
    #[test]
    fn a_long_table_is_drawn_in_parts() {
        let look = theme(&Tokens::for_look(kyubi_core::appearance::ThemeMode::Light));
        for (columns, rows, parts) in [(3, 20, 1), (10, 499, 3), (128, 200, 13)] {
            let line = |cell: &str| format!("{}\n", format!("|{cell}").repeat(columns));
            let text = format!("{}{}{}", line("a"), line("-"), line("b").repeat(rows));
            let Ok(document) = read(&text, look) else {
                panic!("{columns} by {rows} is no document");
            };
            assert_eq!(document.len(), parts, "{columns} by {rows}");
            let mut next = 0;
            let row = |at: usize| document.rich.blocks[at].cell.map(|cell| cell.row);
            for item in &document.items {
                assert_eq!(item.blocks.start, next);
                next = item.blocks.end;
                assert!(item.blocks.len() < 2 * CELLS);
                assert!(next == document.rich.blocks.len() || row(next - 1) != row(next));
            }
            assert_eq!(next, document.rich.blocks.len());
        }
    }

    /// What cannot be seen is named in a document as in its source.
    #[test]
    fn a_document_names_what_cannot_be_seen() {
        let look = theme(&Tokens::for_look(kyubi_core::appearance::ThemeMode::Light));
        let text =
            "a\u{202e}b `c\u{200b}d` می\u{200c}خواهم 👩\u{200d}👧\n\n```\nx\u{2066}\ty\n```\n";
        let Ok(document) = read(text, look) else {
            panic!("no document");
        };
        let blocks: Vec<&str> = document
            .rich
            .blocks
            .iter()
            .map(|block| &*block.text)
            .collect();
        assert_eq!(
            blocks,
            [
                "a[U+202E]b c[U+200B]d می\u{200c}خواهم 👩\u{200d}👧",
                "x[U+2066]\ty"
            ]
        );
    }
}
