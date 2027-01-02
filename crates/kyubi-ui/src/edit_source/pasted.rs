// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Markdown a paste makes of the clipboard's HTML (D1331).
//!
//! The HTML is a stranger's: a web page's, an office program's, another chat
//! client's or Kyubi's own. It is parsed within limits, [`cleaned`] down to
//! the few tags a message has, and goes through the sanitizer a received
//! message goes through (component 16). Nothing in it is loaded; what comes
//! out is text.
//!
//! Such HTML is not laid out as a message is: a program closes a bold word
//! behind the space that follows it, writes one word in three spans, or
//! makes a line of each `div`. So its blocks are built anew ([`Flow`]), and
//! each is written as Markdown by the writer of an edit's draft and accepted
//! by the same test ([`gives`]). A block that no Markdown gives is written as
//! its text.
//!
//! Whether the Markdown or the clipboard's plain text is put in is the
//! core's answer (`kyubi_core::rich_paste`, component 223).

use std::time::{Duration, Instant};

use kyubi_core::rich_paste::Found;
use kyubi_core::rich_text::{HtmlAttr, HtmlToken};
use kyubi_matrix::markdown::emoji_text;

use super::{Laid, Node, Shape, Units, Way, gives, is_bare, name_units, text_of, tree_of, written};

/// The most bytes of HTML that are read, the most nodes its tree may have,
/// and how long the whole may take. Past one of them the paste is plain.
const MOST_BYTES: usize = 512 * 1024;
const MOST_NODES: usize = 40_000;
const MOST_TIME: Duration = Duration::from_millis(250);

/// The most cells a table is filled up to.
const MOST_CELLS: usize = 4096;

/// What a paste makes of the clipboard's HTML.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pasted {
    pub(crate) markdown: String,
    /// Whether it is more than a single line of text.
    pub(crate) blocks: bool,
}

/// Reads `html`: what came of it, and the Markdown where there is some.
pub(crate) fn read(html: &str) -> (Found, Pasted) {
    read_until(html, Instant::now() + MOST_TIME)
}

fn read_until(html: &str, until: Instant) -> (Found, Pasted) {
    let refused = || (Found::Refused, Pasted::default());
    let found = |formatted, faithful| Found::Read {
        formatted,
        faithful,
    };
    if html.len() > MOST_BYTES {
        return refused();
    }
    let Some(tokens) = crate::html::tokens_within(html, MOST_NODES, until) else {
        return refused();
    };
    if is_source(&tokens) {
        return (found(false, false), Pasted::default());
    }
    let (mut tree, shortened) = tree_of(&cleaned(tokens));
    if shortened {
        return refused();
    }
    name_units(&mut tree, Units::Named);
    let mut blocks = Flow::blocks(tree, &[]);
    if !blocks.iter().any(is_formatted) {
        return (found(false, false), Pasted::default());
    }
    let mut parts = Vec::with_capacity(blocks.len());
    for block in &mut blocks {
        if Instant::now() >= until {
            return refused();
        }
        let Some(part) = markdown_of(block) else {
            return (found(true, false), Pasted::default());
        };
        parts.push(part);
    }
    let markdown = parts.join("\n\n");
    // Two blocks that each do alone can become one beside each other.
    let whole = Laid::of_nodes(&blocks, false);
    let faithful = gives(&markdown.as_str().into(), &whole, true);
    let line = match blocks.as_slice() {
        [Node::Inside(Shape::Paragraph, line)] => !has_break(line) && !is_small(line),
        _ => false,
    };
    let pasted = Pasted {
        markdown,
        blocks: !line,
    };
    (found(true, faithful), pasted)
}

/// The Markdown of `block`, which becomes its text where none gives it.
fn markdown_of(block: &mut Node) -> Option<String> {
    let by = |node: &Node, escaped| {
        let node = std::slice::from_ref(node);
        let way = Way {
            mentions: false,
            escaped,
        };
        let draft = written(node, way);
        gives(&draft, &Laid::of_nodes(node, false), true).then_some(draft.text)
    };
    let both = |node: &Node| by(node, false).or_else(|| by(node, true));
    both(block).or_else(|| {
        *block = as_text(block);
        both(block)
    })
}

/// Whether anything in `node` is formatted in a way that Markdown has. An
/// address that is a link to itself is one without any markup.
fn is_formatted(node: &Node) -> bool {
    match node {
        Node::Text(_) | Node::Break | Node::Image(..) | Node::Emoji(..) => false,
        Node::Inside(Shape::Paragraph, children) => children.iter().any(is_formatted),
        Node::Inside(Shape::Link(href), children) => !is_bare(href, children),
        Node::Rule | Node::Inside(..) => true,
    }
}

fn has_break(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Break => true,
        Node::Inside(_, children) => has_break(children),
        _ => false,
    })
}

fn is_small(nodes: &[Node]) -> bool {
    matches!(nodes, [Node::Inside(Shape::Small, _)])
}

/// `block` as a paragraph of its lines, with no formatting.
fn as_text(block: &Node) -> Node {
    fn lines(node: &Node, out: &mut Vec<String>) {
        match node {
            Node::Inside(Shape::Row, cells) => {
                let cells: Vec<String> = cells
                    .iter()
                    .map(|cell| text_of(std::slice::from_ref(cell)))
                    .collect();
                out.push(cells.join(" "));
            }
            Node::Inside(
                Shape::Quote
                | Shape::Bullets
                | Shape::Numbers(_)
                | Shape::Item
                | Shape::Table
                | Shape::Other(true, _),
                children,
            ) => children.iter().for_each(|child| lines(child, out)),
            _ => {
                let text = text_of(std::slice::from_ref(node));
                out.extend(text.lines().map(crate::html::collapse_white_space));
            }
        }
    }
    let mut all = Vec::new();
    lines(block, &mut all);
    let mut nodes = Vec::new();
    for line in all.iter().map(|line| line.trim()).filter(|l| !l.is_empty()) {
        if !nodes.is_empty() {
            nodes.push(Node::Break);
        }
        nodes.push(Node::Text(line.to_owned()));
    }
    Node::Inside(Shape::Paragraph, nodes)
}

/// A formatting that a stretch of text is in, the outermost first where
/// several have one extent: `***word***` is read as bold in italic, and code
/// holds nothing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Link(String),
    Spoiler,
    Strike,
    Underline,
    Italic,
    Bold,
    Small,
    Code,
}

impl Layer {
    fn of(shape: &Shape) -> Option<Self> {
        Some(match shape {
            Shape::Link(href) => Self::Link(href.clone()),
            Shape::Spoiler => Self::Spoiler,
            // One with a reason hides its text no less.
            Shape::Other(false, name) if name.starts_with("spoiler ") => Self::Spoiler,
            Shape::Bold => Self::Bold,
            Shape::Italic => Self::Italic,
            Shape::Underline => Self::Underline,
            Shape::Strike => Self::Strike,
            Shape::Small => Self::Small,
            Shape::Code => Self::Code,
            _ => return None,
        })
    }

    fn shape(&self) -> Shape {
        match self {
            Self::Link(href) => Shape::Link(href.clone()),
            Self::Spoiler => Shape::Spoiler,
            Self::Bold => Shape::Bold,
            Self::Italic => Shape::Italic,
            Self::Underline => Shape::Underline,
            Self::Strike => Shape::Strike,
            Self::Small => Shape::Small,
            Self::Code => Shape::Code,
        }
    }
}

/// A piece of a line: a text, or a line break, and the layers it is in.
#[derive(Clone, Debug)]
struct Piece {
    layers: Vec<Layer>,
    /// None for a break.
    text: Option<String>,
}

/// The blocks that a walk over a tree makes, and the line it is in.
#[derive(Default)]
struct Flow {
    done: Vec<Node>,
    line: Vec<Piece>,
}

impl Flow {
    /// `nodes`, which stand in `layers`, as blocks with nothing else beside
    /// them.
    fn blocks(nodes: Vec<Node>, layers: &[Layer]) -> Vec<Node> {
        let mut flow = Self::default();
        flow.all(nodes, layers);
        flow.end();
        flow.done
    }

    /// The same as the content of one line, for a heading or a cell.
    fn one_line(nodes: Vec<Node>, layers: &[Layer]) -> Vec<Node> {
        let mut pieces = Vec::new();
        line_of(nodes, layers, &mut pieces);
        for piece in &mut pieces {
            if piece.text.is_none() {
                piece.text = Some(" ".to_owned());
            }
        }
        built(&spaced(pieces), &[])
    }

    fn all(&mut self, nodes: Vec<Node>, layers: &[Layer]) {
        for node in nodes {
            self.node(node, layers);
        }
    }

    fn node(&mut self, node: Node, layers: &[Layer]) {
        let (shape, children) = match node {
            Node::Inside(shape, children) => (shape, children),
            Node::Rule => {
                self.end();
                return self.done.push(Node::Rule);
            }
            node => return line_of(vec![node], layers, &mut self.line),
        };
        if !shape.is_block() {
            return self.all(children, &within(layers, &shape));
        }
        self.end();
        match shape {
            Shape::Heading(level) => {
                let line = Self::one_line(children, layers);
                self.block(Shape::Heading(level), line);
            }
            Shape::Quote => {
                let inner = Self::blocks(children, layers);
                self.block(Shape::Quote, inner);
            }
            Shape::CodeBlock(language) => {
                let code = text_of(&children).replace('\u{a0}', " ");
                if !code.trim().is_empty() {
                    let code = vec![Node::Text(code)];
                    self.block(Shape::CodeBlock(language), code);
                }
            }
            Shape::Bullets => self.list(Shape::Bullets, children, layers),
            Shape::Numbers(start) => self.list(Shape::Numbers(start), children, layers),
            Shape::Table => self.table(children, layers),
            // A paragraph, an item of no list or a block that Markdown has no
            // word for: what is in it.
            _ => {
                self.all(children, layers);
                self.end();
            }
        }
    }

    /// Adds a block with something in it.
    fn block(&mut self, shape: Shape, children: Vec<Node>) {
        if !children.is_empty() {
            self.done.push(Node::Inside(shape, children));
        }
    }

    /// Ends the line, which makes paragraphs: an empty line in it ends one.
    fn end(&mut self) {
        let line = std::mem::take(&mut self.line);
        let mut paragraphs: Vec<Vec<Piece>> = vec![Vec::new()];
        let mut breaks = 0;
        for piece in line {
            match &piece.text {
                None => breaks += 1,
                Some(text) if is_blank(text) => {}
                Some(_) => breaks = 0,
            }
            match paragraphs.last_mut() {
                Some(last) if breaks < 2 => last.push(piece),
                Some(last) if !last.is_empty() => paragraphs.push(Vec::new()),
                _ => {}
            }
        }
        for mut paragraph in paragraphs {
            // A line of small text is one only where all of it is.
            let seen = |piece: &Piece| piece.text.as_ref().is_some_and(|text| !is_blank(text));
            let small = paragraph.iter().all(|piece| {
                !seen(piece) && piece.text.is_some() || piece.layers.contains(&Layer::Small)
            });
            for piece in &mut paragraph {
                piece.layers.retain(|layer| *layer != Layer::Small);
            }
            let nodes = built(&spaced(paragraph), &[]);
            if nodes.is_empty() {
                continue;
            }
            let nodes = if small {
                vec![Node::Inside(Shape::Small, nodes)]
            } else {
                nodes
            };
            self.done.push(Node::Inside(Shape::Paragraph, nodes));
        }
    }

    fn list(&mut self, shape: Shape, children: Vec<Node>, layers: &[Layer]) {
        let mut items: Vec<Vec<Node>> = Vec::new();
        for child in children {
            match child {
                Node::Inside(Shape::Item, children) => {
                    items.push(joined(Self::blocks(children, layers)));
                }
                Node::Text(text) if is_blank(&text) => {}
                // Google Docs puts a list inside a list beside its items.
                other => {
                    let inner = Self::blocks(vec![other], layers);
                    match items.last_mut() {
                        Some(item) => item.extend(inner),
                        None => items.push(inner),
                    }
                }
            }
        }
        let items: Vec<Node> = items
            .into_iter()
            .filter(|item| !item.is_empty())
            .map(|item| Node::Inside(Shape::Item, item))
            .collect();
        self.block(shape, items);
    }

    fn table(&mut self, children: Vec<Node>, layers: &[Layer]) {
        let mut rows: Vec<Vec<Vec<Node>>> = Vec::new();
        for child in children {
            let Node::Inside(Shape::Row, cells) = child else {
                // Its caption, above it.
                let above = Self::blocks(vec![child], layers);
                self.done.extend(above);
                continue;
            };
            let cells = cells.into_iter().filter_map(|cell| match cell {
                Node::Inside(Shape::Cell(_), children) => Some(children),
                Node::Text(text) if is_blank(&text) => None,
                other => Some(vec![other]),
            });
            rows.push(cells.collect());
        }
        let wide = rows.iter().map(Vec::len).max().unwrap_or_default();
        // One column is no table: a page lays itself out in such ones.
        if wide < 2 || rows.len().saturating_mul(wide) > MOST_CELLS {
            for cell in rows.into_iter().flatten() {
                self.all(cell, layers);
                self.line.push(Piece {
                    layers: Vec::new(),
                    text: None,
                });
            }
            return self.end();
        }
        let rows = rows
            .into_iter()
            .map(|row| {
                let mut row: Vec<Vec<Node>> = row
                    .into_iter()
                    .map(|cell| Self::one_line(cell, layers))
                    .collect();
                row.resize_with(wide, Vec::new);
                row
            })
            .filter(|row| row.iter().any(|cell| !cell.is_empty()));
        let rows = rows.enumerate().map(|(n, row)| {
            // Markdown's first row is the header.
            let cell = |cell| Node::Inside(Shape::Cell(n == 0), cell);
            Node::Inside(Shape::Row, row.into_iter().map(cell).collect())
        });
        let rows = rows.collect();
        self.block(Shape::Table, rows);
    }
}

/// An item's blocks, the paragraphs under each other as lines of one: an
/// item's Markdown has no empty line.
fn joined(blocks: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    for block in blocks {
        match (out.last_mut(), block) {
            (
                Some(Node::Inside(Shape::Paragraph, last)),
                Node::Inside(Shape::Paragraph, mut next),
            ) => {
                last.push(Node::Break);
                last.append(&mut next);
            }
            (_, block) => out.push(block),
        }
    }
    out
}

/// `layers` and the one that `shape` is, if it is one and not there yet.
fn within(layers: &[Layer], shape: &Shape) -> Vec<Layer> {
    let mut all = layers.to_vec();
    if let Some(layer) = Layer::of(shape)
        && !all.contains(&layer)
        // A link holds no link, and code nothing.
        && !(matches!(layer, Layer::Link(_)) && all.iter().any(|l| matches!(l, Layer::Link(_))))
        && !all.contains(&Layer::Code)
    {
        all.push(layer);
    }
    all
}

/// Writes the pieces of `nodes` to `line`, the blocks among them too, each
/// set apart by a space.
fn line_of(nodes: Vec<Node>, layers: &[Layer], line: &mut Vec<Piece>) {
    let piece = |text| Piece {
        layers: layers.to_vec(),
        text,
    };
    for node in nodes {
        match node {
            Node::Text(text) => line.push(piece(Some(text.replace('\u{a0}', " ")))),
            Node::Emoji(_, name) => line.push(piece(Some(name))),
            Node::Break => line.push(piece(None)),
            Node::Rule | Node::Image(..) => {}
            Node::Inside(shape, children) => {
                let apart = shape.is_block().then(|| piece(Some(" ".to_owned())));
                line.extend(apart.clone());
                line_of(children, &within(layers, &shape), line);
                line.extend(apart);
            }
        }
    }
}

fn is_blank(text: &str) -> bool {
    text.trim_matches([' ', '\u{a0}', '\n', '\t', '\r', '\u{c}'])
        .is_empty()
}

/// The pieces of a line with one space wherever there was white space, none
/// at the ends of a line, and each space in no layer that only one side of
/// it is in: `**bold **word` is no bold word.
fn spaced(line: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    // Whether white space waits for the next word, and a line break.
    let (mut space, mut line_end) = (false, false);
    for piece in line {
        let Some(text) = piece.text else {
            (space, line_end) = (false, true);
            continue;
        };
        let code = piece.layers.contains(&Layer::Code);
        let text = if code {
            text.replace(['\n', '\r'], " ")
        } else {
            crate::html::collapse_white_space(&text)
        };
        let word = if code {
            text.as_str()
        } else {
            text.trim_matches(' ')
        };
        if word.is_empty() {
            space |= !text.is_empty();
            continue;
        }
        space |= !code && text.starts_with(' ');
        if let Some(last) = out.last() {
            let both = |layer: &&Layer| **layer != Layer::Code && piece.layers.contains(layer);
            let shared = last.layers.iter().filter(both).cloned().collect();
            if line_end || space {
                out.push(Piece {
                    layers: shared,
                    text: (!line_end).then(|| " ".to_owned()),
                });
            }
        }
        (space, line_end) = (!code && text.ends_with(' '), false);
        out.push(Piece {
            text: Some(word.to_owned()),
            ..piece
        });
    }
    out
}

/// The nodes of `line`, all of which stands in the layers `around`: each
/// layer over as many pieces as it reaches, since marks that end and start
/// anew in the middle of a word are not read as such.
fn built(line: &[Piece], around: &[Layer]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let mut rest = line;
    while let Some(piece) = rest.first() {
        let reach = |layer: &Layer| {
            let held = |piece: &&Piece| piece.layers.contains(layer);
            rest.iter().take_while(held).count()
        };
        let layers = piece.layers.iter().filter(|layer| !around.contains(layer));
        let widest = layers
            .map(|layer| {
                (
                    *layer == Layer::Code,
                    std::cmp::Reverse(reach(layer)),
                    layer,
                )
            })
            .min();
        if let Some((_, std::cmp::Reverse(reach), layer)) = widest {
            let (group, after) = rest.split_at(reach);
            let mut inside = around.to_vec();
            inside.push(layer.clone());
            out.push(Node::Inside(layer.shape(), built(group, &inside)));
            rest = after;
            continue;
        }
        match (&piece.text, out.last_mut()) {
            (None, _) => out.push(Node::Break),
            (Some(text), Some(Node::Text(last))) => last.push_str(text),
            (Some(text), _) => out.push(Node::Text(text.clone())),
        }
        rest = rest.get(1..).unwrap_or_default();
    }
    out
}

/// Whether the HTML is what a code editor makes of a stretch of source, whose
/// colours and weights are no formatting: one that keeps all white space, or
/// one `pre` and nothing beside it. A message's code says `code` in it.
fn is_source(tokens: &[HtmlToken]) -> bool {
    let mut depth = 0_usize;
    let mut top: Option<(&str, &[HtmlAttr])> = None;
    let mut code = false;
    for token in tokens {
        match token {
            HtmlToken::Open { tag, attrs } => {
                if depth == 0 && !matches!(tag.as_str(), "meta" | "style" | "title" | "link") {
                    if top.is_some() {
                        return false;
                    }
                    top = Some((tag, attrs));
                }
                code |= tag == "code";
                depth += 1;
            }
            HtmlToken::Close => depth = depth.saturating_sub(1),
            HtmlToken::Text(text) if depth == 0 && !is_blank(text) => return false,
            HtmlToken::Text(_) => {}
        }
    }
    match top {
        Some(("pre", _)) => !code,
        Some(("div", attrs)) => style(attrs).any(|(name, is)| name == "white-space" && is == "pre"),
        _ => false,
    }
}

/// The declarations of an element's `style`, in lower case and without
/// `!important`.
fn style(attrs: &[HtmlAttr]) -> impl Iterator<Item = (String, String)> {
    let all = attrs.iter().filter(|attr| attr.name == "style");
    all.flat_map(|attr| attr.value.split(';'))
        .filter_map(|one| one.split_once(':'))
        .map(|(name, is)| {
            let is = is.to_lowercase();
            let is = is.split('!').next().unwrap_or_default();
            (name.trim().to_lowercase(), is.trim().to_owned())
        })
}

/// What an element's `style` says of its text: bold, italic, underlined and
/// struck, each where it says so, and whether it is shown at all.
#[derive(Default)]
struct Styled {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    hidden: bool,
    /// Whether its letters have no size. What is in it may have one again.
    no_size: Option<bool>,
}

impl Styled {
    fn of(attrs: &[HtmlAttr]) -> Self {
        let mut styled = Self {
            hidden: attrs.iter().any(|attr| attr.name == "hidden"),
            ..Self::default()
        };
        for (name, is) in style(attrs) {
            match name.as_str() {
                "font-weight" => {
                    styled.bold = match is.as_str() {
                        "bold" | "bolder" => Some(true),
                        "normal" | "lighter" => Some(false),
                        is => is.parse::<u16>().ok().map(|weight| weight >= 600),
                    };
                }
                "font-style" => styled.italic = Some(is.starts_with("italic")),
                "text-decoration" | "text-decoration-line" => {
                    styled.underline = Some(is.contains("underline"));
                    styled.strike = Some(is.contains("line-through"));
                }
                "display" => styled.hidden |= is == "none",
                "visibility" => styled.hidden |= is == "hidden" || is == "collapse",
                "opacity" => styled.hidden |= is_zero(&is),
                "font-size" => styled.no_size = Some(is_zero(&is)),
                _ => {}
            }
        }
        styled
    }
}

/// Whether a length or a share, such as `0px` or `0.0`, is none.
fn is_zero(is: &str) -> bool {
    let number = is.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    number.parse::<f32>().is_ok_and(|number| number <= 0.0)
}

/// What [`cleaned`] makes of an element.
enum Cleaned {
    /// Nothing of it or in it.
    Gone,
    /// What is in it, in these elements.
    In(Vec<(&'static str, Vec<HtmlAttr>)>),
    /// What is in it, on lines of its own.
    Lines,
}

/// `tokens` with the tags a message has, and nothing of their attributes
/// but an address, a list's start, a code's language and a spoiler. Bold,
/// italic, underlined and struck text is told by a `style` too, as office
/// programs and browsers write it. A picture is its description.
fn cleaned(tokens: Vec<HtmlToken>) -> Vec<HtmlToken> {
    let mut out = Vec::with_capacity(tokens.len());
    // Of each open element, how many were opened for it, whether it stands on
    // lines of its own, and what it and those around it are.
    let mut open: Vec<(usize, bool, Inside)> = Vec::new();
    // How deep the walk is in something left out.
    let mut gone = 0_usize;
    // Whether a line begins here.
    let mut fresh = true;
    let line = |out: &mut Vec<HtmlToken>, fresh: &mut bool| {
        if !std::mem::replace(fresh, true) {
            out.push(HtmlToken::Open {
                tag: "br".to_owned(),
                attrs: Vec::new(),
            });
            out.push(HtmlToken::Close);
        }
    };
    for token in tokens {
        match token {
            HtmlToken::Open { .. } if gone > 0 => gone += 1,
            HtmlToken::Close if gone > 0 => gone -= 1,
            HtmlToken::Text(_) if gone > 0 => {}
            HtmlToken::Open { tag, attrs } => {
                let within = open.last().map_or_default(|(.., within)| *within);
                if tag == "img" {
                    let alt = attrs.iter().find(|attr| attr.name == "alt");
                    let text = emoji_text(&attrs).or_else(|| alt.map(|alt| alt.value.clone()));
                    let text = text.filter(|text| !is_blank(text));
                    fresh &= text.is_none();
                    out.extend(text.map(HtmlToken::Text));
                    gone = 1;
                    continue;
                }
                let block = is_block(&tag);
                let styled = Styled::of(&attrs);
                let inside = within.and(&tag, &styled);
                match clean(&tag, attrs, &styled, within) {
                    Cleaned::Gone => gone = 1,
                    Cleaned::Lines => {
                        line(&mut out, &mut fresh);
                        open.push((0, true, inside));
                    }
                    Cleaned::In(elements) => {
                        fresh |= block;
                        open.push((elements.len(), false, inside));
                        out.extend(elements.into_iter().map(|(tag, attrs)| HtmlToken::Open {
                            tag: tag.to_owned(),
                            attrs,
                        }));
                        if block {
                            // Closed it begins a line as well.
                            if let Some((.., within)) = open.last_mut() {
                                within.block = true;
                            }
                        }
                    }
                }
            }
            HtmlToken::Close => {
                let Some((opened, lines, within)) = open.pop() else {
                    continue;
                };
                if lines {
                    line(&mut out, &mut fresh);
                }
                fresh |= within.block;
                out.extend((0..opened).map(|_| HtmlToken::Close));
            }
            HtmlToken::Text(text) => {
                let within = open.last().map_or_default(|(.., within)| *within);
                if within.no_size {
                    continue;
                }
                if within.pre {
                    fresh = text.ends_with('\n');
                } else if !is_blank(&text) {
                    fresh = false;
                }
                out.push(HtmlToken::Text(text));
            }
        }
    }
    out
}

/// What the walk of [`cleaned`] stands in.
#[derive(Clone, Copy, Default)]
struct Inside {
    /// A heading or a table's header, which a browser draws bold.
    bold: bool,
    /// A link, which it underlines.
    link: bool,
    pre: bool,
    /// Text whose letters have no size.
    no_size: bool,
    /// The element itself is a block.
    block: bool,
}

impl Inside {
    fn and(self, tag: &str, styled: &Styled) -> Self {
        Self {
            bold: self.bold || matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th"),
            link: self.link || tag == "a",
            pre: self.pre || tag == "pre",
            no_size: styled.no_size.unwrap_or(self.no_size),
            block: false,
        }
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "caption"
            | "hr"
            | "br"
    )
}

/// What becomes of an element `tag` with `attrs`, which are `styled`, that
/// stands in `within`.
fn clean(tag: &str, mut attrs: Vec<HtmlAttr>, styled: &Styled, within: Inside) -> Cleaned {
    if styled.hidden {
        return Cleaned::Gone;
    }
    let mut keep = |name: &str| {
        let at = attrs.iter().position(|attr| attr.name == name);
        at.map(|at| attrs.swap_remove(at)).into_iter().collect()
    };
    let one = |tag| Cleaned::In(vec![(tag, Vec::new())]);
    // An element that its own style takes its meaning from: Google Docs puts
    // a whole document in a `b` that is not bold.
    let unless = |tag, no: Option<bool>| {
        if no == Some(false) {
            Cleaned::In(Vec::new())
        } else {
            one(tag)
        }
    };
    match tag {
        "script" | "style" | "title" | "head" | "template" | "noscript" | "meta" | "link"
        | "iframe" | "object" | "embed" | "svg" | "math" | "audio" | "video" | "canvas"
        | "button" | "select" | "datalist" | "textarea" | "input" | "mx-reply" => Cleaned::Gone,
        "b" | "strong" => unless("strong", styled.bold),
        "i" | "em" => unless("em", styled.italic),
        "u" | "ins" => unless("u", styled.underline),
        "s" | "strike" | "del" => unless("del", styled.strike),
        "tt" | "kbd" | "samp" => one("code"),
        "code" => Cleaned::In(vec![("code", keep("class"))]),
        "a" => Cleaned::In(vec![("a", keep("href"))]),
        "ol" => Cleaned::In(vec![("ol", keep("start"))]),
        "span" | "font" => {
            let mut spans = Vec::new();
            let spoiler: Vec<HtmlAttr> = keep("data-mx-spoiler");
            if !spoiler.is_empty() {
                spans.push(("span", spoiler));
            }
            for (on, tag) in [
                (styled.bold == Some(true) && !within.bold, "strong"),
                (styled.italic == Some(true), "em"),
                (styled.underline == Some(true) && !within.link, "u"),
                (styled.strike == Some(true), "del"),
            ] {
                if on {
                    spans.push((tag, Vec::new()));
                }
            }
            Cleaned::In(spans)
        }
        "br" if attrs
            .iter()
            .any(|attr| attr.value == "Apple-interchange-newline") =>
        {
            Cleaned::Gone
        }
        "p" => one("p"),
        "h1" => one("h1"),
        "h2" => one("h2"),
        "h3" => one("h3"),
        "h4" => one("h4"),
        "h5" => one("h5"),
        "h6" => one("h6"),
        "ul" => one("ul"),
        "li" => one("li"),
        "blockquote" => one("blockquote"),
        "pre" => one("pre"),
        "table" => one("table"),
        "tr" => one("tr"),
        "td" => one("td"),
        "th" => one("th"),
        "caption" => one("caption"),
        "hr" => one("hr"),
        "br" => one("br"),
        "sub" => one("sub"),
        "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "nav"
        | "address" | "center" | "dl" | "dt" | "dd" | "form" | "fieldset" | "figure"
        | "figcaption" | "details" | "summary" | "body" | "html" => Cleaned::Lines,
        _ => Cleaned::In(Vec::new()),
    }
}

#[cfg(test)]
mod tests;
