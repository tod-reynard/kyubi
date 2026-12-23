// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Markdown file as HTML
//! ([D571](../../../docs/architecture.md#decision-records)).
//!
//! `comrak` reads the file and writes the HTML (EX-3, EX-5), with the HTML
//! that stands in the file left as it is: whatever comes out is a stranger's
//! markup, and has to go through [`crate::html::tokens`] and
//! `kyubi_core::rich_text::sanitize`, as a received message does, before any
//! of it is drawn. Nothing here fetches, resolves or opens anything.
//!
//! The parser of that HTML takes a time that grows with the square of how
//! deep it is nested, and the sender chose the file. So the depth and the
//! HTML are counted on comrak's tree first, and the core says whether they
//! are within bounds (`kyubi_core::text_file::markdown_view`). The count
//! reads tags as people write them, and markup made for it can lead it
//! astray, so the parser is stopped too, by what it has made and the time it
//! took ([`file_tokens`]).

use std::collections::HashMap;
use std::time::Instant;

use comrak::nodes::NodeValue;
use comrak::{Arena, Options, format_html, parse_document};
use kyubi_core::rich_text::HtmlToken;
use kyubi_core::text_file::{MarkdownView, markdown_view};

/// The elements that hold nothing, so that one never closed nests nothing
/// (HTML, 13.1.2 "Void elements").
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// How many spaces, slashes and quotes a tag may hold and count as one piece:
/// more than people write.
const MANY_PARTS: usize = 100;

/// The most nodes the tree of a file may have: two for each byte of the
/// largest that is drawn. A table of single letters, the densest that
/// Markdown makes, has three for two bytes.
const MOST_NODES: usize = 2 * 256 * 1024;

/// The Markdown file `text` as the tokens of its HTML, not sanitized, read
/// before it is `until`.
///
/// # Errors
///
/// Why the file is shown as its source alone: the core's answer, and
/// [`MarkdownView::TooMuchHtml`] where the parser had to be stopped.
pub fn file_tokens(text: &str, until: Instant) -> Result<Vec<HtmlToken>, MarkdownView> {
    let html = file_html(text)?;
    crate::html::tokens_within(&html, MOST_NODES, until).ok_or(MarkdownView::TooMuchHtml)
}

/// The HTML of the Markdown file `text`, not sanitized.
///
/// # Errors
///
/// Why the file is shown as its source alone: the core's answer, which is
/// not [`MarkdownView::Rendered`] here.
fn file_html(text: &str) -> Result<String, MarkdownView> {
    let within = |depth, raw| match markdown_view(text.len(), depth, raw) {
        MarkdownView::Rendered => Ok(()),
        view => Err(view),
    };
    // Before anything reads it.
    within(0, 0)?;
    let options = options();
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);

    let mut raw = Raw::default();
    let mut front = None;
    let mut depth = 0_usize;
    let mut deepest = 0_usize;
    for edge in root.traverse() {
        match edge {
            comrak::arena_tree::NodeEdge::Start(node) => {
                depth += 1;
                match &node.data().value {
                    NodeValue::HtmlBlock(block) => raw.read(&block.literal),
                    NodeValue::HtmlInline(html) => raw.read(html),
                    NodeValue::FrontMatter(text) => front = Some(text.clone()),
                    _ => {}
                }
                deepest = deepest.max(depth.saturating_add(raw.deepest));
            }
            comrak::arena_tree::NodeEdge::End(_) => depth = depth.saturating_sub(1),
        }
    }
    within(deepest, raw.pieces)?;

    let mut html = String::new();
    if let Some(front) = front {
        // comrak writes nothing for it. It is part of the file, so it is
        // drawn as what it is.
        let text = front.trim().trim_matches('-').trim();
        html.push_str("<pre><code class=\"language-yaml\">");
        html.push_str(&html_escaped(text));
        html.push_str("</code></pre>\n");
    }
    // Writing to a `String` does not fail.
    let _written = format_html(root, &options, &mut html);
    Ok(html)
}

/// `CommonMark` with the extensions of GitHub's READMEs. A task list's `[x]`
/// stays text, since a check box is no element a message may hold.
fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    options.extension.front_matter_delimiter = Some("---".to_owned());
    options.render.r#unsafe = true;
    options
}

fn html_escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

/// The HTML in a file, as far as it was read.
#[derive(Default)]
struct Raw {
    /// The tags, of either kind, one with very many attributes as more.
    pieces: usize,
    /// How many tags of each name are open.
    open: HashMap<String, usize>,
    /// How many are open now, and at most so far.
    depth: usize,
    deepest: usize,
}

impl Raw {
    /// Reads the tags in `html`. A tag closes only one of its own name, as
    /// HTML's parser keeps `<b>` in force through whatever closes round it,
    /// and what stands in a comment or a quoted value counts too. So one that
    /// closes there makes the depth too small: [`file_tokens`] holds what
    /// slips past.
    fn read(&mut self, html: &str) {
        for tag in html.split('<').skip(1) {
            let (closes, tag) = match tag.strip_prefix('/') {
                Some(tag) => (true, tag),
                None => (false, tag),
            };
            // HTML's parser compares each attribute with all before it in its
            // tag, so what may be many of them counts for as many pieces.
            let parts = tag
                .matches(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '"' | '\''))
                .count();
            let pieces = if parts > MANY_PARTS { parts } else { 1 };
            self.pieces = self.pieces.saturating_add(pieces);
            if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let end = tag
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))
                .unwrap_or(tag.len());
            let name = tag.get(..end).unwrap_or(tag).to_ascii_lowercase();
            if closes {
                if let Some(open) = self.open.get_mut(&name).filter(|open| **open > 0) {
                    *open -= 1;
                    self.depth = self.depth.saturating_sub(1);
                }
            } else if !VOID.contains(&name.as_str()) {
                *self.open.entry(name).or_default() += 1;
                self.depth += 1;
                self.deepest = self.deepest.max(self.depth);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::time::{Duration, Instant};

    use kyubi_core::rich_text::{Limits, Rgb, Theme, sanitize};
    use kyubi_core::text_file::MarkdownView;

    use super::{file_html, file_tokens};

    fn html(text: &str) -> String {
        file_html(text).unwrap_or_default()
    }

    #[test]
    fn a_file_becomes_the_html_of_its_markdown() {
        assert_eq!(
            html("# Fox\n\n- [ ] one\n- **two** `a < b`\n"),
            "<h1>Fox</h1>\n<ul>\n<li>[ ] one</li>\n<li><strong>two</strong> \
             <code>a &lt; b</code></li>\n</ul>\n"
        );
        assert!(html("a | b\n--|--\n1 | 2\n").contains("<td>2</td>"));
        assert!(html("https://example.org").contains("href=\"https://example.org\""));
    }

    /// HTML goes on to the sanitizer as it was written.
    #[test]
    fn html_in_a_file_is_left_to_the_sanitizer() {
        assert!(html("<b onclick=\"x\">fox</b>").contains("<b onclick=\"x\">fox</b>"));
    }

    #[test]
    fn front_matter_is_shown_as_what_it_is() {
        assert_eq!(
            html("---\nname: <fox>\n---\n\nText\n"),
            "<pre><code class=\"language-yaml\">name: &lt;fox></code></pre>\n<p>Text</p>\n"
        );
    }

    #[test]
    fn a_file_past_a_bound_says_which() {
        let of = |text: &str| file_html(text).err();
        assert!(matches!(
            of(&"x".repeat(256 * 1024 + 1)),
            Some(MarkdownView::TooLarge)
        ));
        assert!(matches!(of(&"> ".repeat(100)), Some(MarkdownView::TooDeep)));
        assert!(matches!(
            of(&"<b>".repeat(100)),
            Some(MarkdownView::TooDeep)
        ));
        // What closes another element closes no `<b>`.
        assert!(matches!(
            of(&"<b></i>".repeat(100)),
            Some(MarkdownView::TooDeep)
        ));
        assert!(of(&"<br>\n".repeat(100)).is_none());
        assert!(of(&"<b>x</b> ".repeat(500)).is_none());
        assert!(matches!(
            of(&"<b>x</b> ".repeat(1001)),
            Some(MarkdownView::TooMuchHtml)
        ));
        assert!(matches!(
            of(&"<!-- x -->\n\n".repeat(2001)),
            Some(MarkdownView::TooMuchHtml)
        ));
    }

    /// The densest of honest files is within the bound of nodes, and one that
    /// is not read in time says so.
    #[test]
    fn a_dense_table_is_read_and_a_late_file_is_not() {
        let until = Instant::now() + Duration::from_secs(600);
        let dense = format!(
            "{}\n{}\n{}",
            "|a".repeat(16),
            "|-".repeat(16),
            "|a".repeat(16)
        );
        let dense = format!(
            "{dense}\n{}",
            format!("{}\n", "|a".repeat(16)).repeat(7_000)
        );
        assert!(dense.len() < 256 * 1024);
        assert!(matches!(file_tokens(&dense, until), Ok(tokens) if tokens.len() > 200_000));
        assert!(matches!(
            file_tokens("fox", Instant::now()),
            Err(MarkdownView::TooMuchHtml)
        ));
    }

    /// Whatever a sender writes, reading it ends in time. The bound is wide:
    /// this runs unoptimized and beside other tests.
    #[test]
    fn hostile_files_are_read_in_time() {
        const MOST: usize = 256 * 1024;
        let filled = |piece: &str| piece.repeat(MOST / piece.len());
        let mut attributes = "<a".to_owned();
        let mut references = String::new();
        for n in 0.. {
            if attributes.len() > MOST - 16 {
                break;
            }
            let _written = write!(attributes, " a{n:x}");
        }
        attributes.push('>');
        for n in 0..2000 {
            let _written = write!(references, "[{n}]: https://example.org/{n}\n\n[{n}] ");
        }
        let formatting = "<b id=fox>".repeat(50);
        let columns = "|a".repeat(5000);
        let rule = "|-".repeat(5000);
        let paragraphs = "x\n\n".repeat(80_000);
        // Tags that stay open, each another so that the parser keeps them
        // all, with an end that is none in a value or a comment.
        let (mut quoted, mut commented, mut values) = <(String, String, String)>::default();
        for n in 0..900 {
            let _written = write!(quoted, "<b id=\"{n}</b>\">");
            let _written = write!(commented, "<b id={n}><!--</b>-->");
        }
        let mut distinct = String::new();
        for n in 0..60 {
            let _written = write!(distinct, "<b id={n}>");
        }
        values.push_str("<a");
        for n in 0..30_000 {
            let start = if n % 90 == 0 { " q=\"<\"" } else { "" };
            let _written = write!(values, "{start} a{n:x}");
        }
        values.push('>');
        let files = [
            ("quoted ends", format!("{quoted}{paragraphs}")),
            ("commented ends", format!("{commented}{paragraphs}")),
            ("open tags", format!("{distinct}{paragraphs}")),
            ("quoted starts", values),
            (
                "an open value",
                format!("<div a=\"\n\n[x]({})\n", "/a".repeat(100_000)),
            ),
            ("quotes", filled("> ")),
            ("lists", filled("- ")),
            ("emphasis", filled("*a_ ")),
            ("stars", filled("*")),
            ("brackets", filled("[")),
            ("images", filled("![")),
            ("ticks", filled("`a``")),
            ("links", filled("[a](b")),
            ("entities", filled("&#x")),
            ("angles", filled("<")),
            ("lines", filled("\n")),
            ("notes", filled("[^1]")),
            ("addresses", filled("a@b.c ")),
            ("protocols", filled("http://a.b ")),
            ("paragraphs", format!("{formatting}{}", filled("x\n\n"))),
            (
                "tables",
                format!("{columns}\n{rule}\n{}", "|\n".repeat(50_000)),
            ),
            ("attributes", attributes),
            ("references", references),
        ];
        let theme = Theme {
            background: Rgb {
                red: 255,
                green: 255,
                blue: 255,
            },
            high_contrast: false,
        };
        for (name, mut file) in files {
            file.truncate(MOST);
            let start = Instant::now();
            if let Ok(tokens) = file_tokens(&file, start + Duration::from_secs(5)) {
                assert!(tokens.len() <= 1 << 20, "{name}");
                let rich = sanitize(&tokens, Limits::document(), theme);
                assert!(rich.tokens().len() <= 200_000, "{name}");
            }
            let took = start.elapsed();
            assert!(took.as_secs() < 60, "{name} took {took:?}");
        }
    }
}
