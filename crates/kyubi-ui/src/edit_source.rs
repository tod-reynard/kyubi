// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text an edit starts from (D250;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! An edit replaces the whole message, so its draft has to give the message
//! again when it is sent as it is: the message's `body`, or the Markdown
//! [`written`] here from its formatting. Whether one does is read from what
//! the composer would send of it ([`gives`]): the two messages are laid out
//! ([`Laid`]) and compared, so that markup that draws the same, such as a
//! lone paragraph with and without its `p`, counts as the same. Which draft
//! is taken, and when a message that hides text is not opened at all, is the
//! core's `edit_draft` (ME-4).
//!
//! A link to a person, a room or a message is a mention in the draft again,
//! by its link (D410).

use std::fmt::Write as _;

use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::message_edit::{EditDraft, edit_draft};
use kyubi_core::rich_text::{HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::markdown::{Named, Outgoing, emoji_text, render_with, typed_with};

pub(crate) mod pasted;

/// The draft an edit of a message starts from, or `None` where every draft
/// would show what the message hides. `body` and `html` are the message's,
/// `hides` says whether it may hold a spoiler, and `markdown` whether the
/// room's composer reads Markdown.
pub(crate) fn starting_draft(
    body: &str,
    html: Option<&str>,
    hides: bool,
    markdown: bool,
) -> Option<DraftText> {
    // Escaped only where the plain writing does not do, and a link to a
    // person as Markdown only where a mention does not do.
    let ways = [(true, false), (true, true), (false, false), (false, true)];
    draft_by(&ways, Units::Kept, body, html, hides, markdown)
}

/// [`starting_draft`] in the first of `ways` that gives the message: whether
/// a person is a mention, and whether everything is escaped.
fn draft_by(
    ways: &[(bool, bool)],
    units: Units,
    body: &str,
    html: Option<&str>,
    hides: bool,
    markdown: bool,
) -> Option<DraftText> {
    let message = &Laid::by(body, html, units);
    let body_same = gives(&body.into(), message, markdown);
    let rebuilt = if body_same {
        None
    } else {
        let tree = match html {
            Some(html) => {
                let mut nodes = tree(html);
                name_units(&mut nodes, units);
                nodes
            }
            None => plain_tree(body),
        };
        ways.iter()
            .map(|&(mentions, escaped)| written(&tree, Way { mentions, escaped }))
            .find(|draft| gives(draft, message, markdown))
    };
    match edit_draft(hides, body_same, rebuilt.is_some()) {
        EditDraft::Body => Some(body.into()),
        EditDraft::Rebuilt => rebuilt,
        EditDraft::Refused => None,
    }
}

/// The text a composer gives a message again from, with nothing in it a
/// mention: a person it names is a Markdown link, or their name. Whoever
/// forwards a message calls nobody it mentioned (D252), and gives a custom
/// emoji by its name (D512).
pub(crate) fn unnamed_draft(
    body: &str,
    html: Option<&str>,
    hides: bool,
    markdown: bool,
) -> Option<String> {
    let ways = [(false, false), (false, true)];
    draft_by(&ways, Units::EmojiNamed, body, html, hides, markdown).map(|draft| draft.text)
}

/// [`unnamed_draft`] for a message that goes to several rooms at once, as
/// Markdown: a person is their name and no link, which would tell those
/// rooms of one the message was not written in (D410).
pub(crate) fn nameless_draft(body: &str, html: Option<&str>, hides: bool) -> Option<String> {
    let ways = [(false, false), (false, true)];
    draft_by(&ways, Units::Named, body, html, hides, true).map(|draft| draft.text)
}

/// The Markdown a room's topic is edited from, and whether sending it gives
/// the topic again (D950). `typed` is the plain text its sender gave with
/// `html`, and `text` what it says, with what `hides` in it masked.
pub(crate) fn topic_draft(
    typed: &str,
    html: Option<&str>,
    hides: bool,
    text: &str,
) -> (String, bool) {
    let ways = [(false, false), (false, true)];
    let draft = |units| {
        draft_by(&ways, units, typed, html, hides, true).filter(|draft| draft.mentions.is_empty())
    };
    let topic = Laid::of(typed, html);
    if let Some(whole) = draft(Units::Kept).filter(|draft| gives(draft, &topic, true)) {
        return (whole.text, true);
    }
    // A custom emoji has no Markdown a topic is sent from: it stays as its
    // name.
    let part = draft(Units::EmojiNamed).map_or_else(|| text.to_owned(), |draft| draft.text);
    (part, false)
}

/// What stays of the pieces of a message that stand for something else.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Units {
    /// All.
    Kept,
    /// Links to people; a custom emoji is its name.
    EmojiNamed,
    /// None: a person is their name too.
    Named,
}

/// Whether a text put behind a draft, the two together being `joined`,
/// hides there what it hides by itself, and the draft what it hid: an
/// unclosed code block of the draft's, say, would take the text into it and
/// show its spoiler in clear.
pub(crate) fn hides_behind(
    draft: &DraftText,
    text: &str,
    joined: &DraftText,
    markdown: bool,
) -> bool {
    let hidden = |draft: &DraftText| {
        let sent = as_sent(draft, markdown)?;
        let laid = Laid::of(&sent.body, sent.html.as_deref());
        (!laid.shortened).then_some(laid.hidden)
    };
    match (hidden(draft), hidden(&text.into()), hidden(joined)) {
        (Some(before), Some(own), Some(both)) => both == format!("{before}{own}"),
        _ => false,
    }
}

/// What a composer sends for `draft`, or `None` where it sends nothing.
fn as_sent(draft: &DraftText, markdown: bool) -> Option<Outgoing> {
    let named: Vec<Named> = draft
        .mentions
        .iter()
        .map(|mention| Named {
            range: mention.range.clone(),
            href: match &mention.to {
                MentionTo::Link(href) | MentionTo::Emoji(href) => Some(href.clone()),
                MentionTo::User(_)
                | MentionTo::Room(_)
                | MentionTo::Everyone
                | MentionTo::Nobody => None,
            },
        })
        .collect();
    if markdown {
        render_with(&draft.text, &named).ok()
    } else {
        Some(typed_with(&draft.text, &named))
    }
}

/// Whether sending `draft` gives `message` again.
fn gives(draft: &DraftText, message: &Laid, markdown: bool) -> bool {
    // A message past a limit is known only in part.
    as_sent(draft, markdown).is_some_and(|sent| {
        let sent = Laid::of(&sent.body, sent.html.as_deref());
        !message.shortened
            && !sent.shortened
            && sent.items == message.items
            && sent.hidden == message.hidden
    })
}

/// One part of a message as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// The start of an inline or a block that is not a paragraph, by its tag
    /// and what sets it apart from another of the tag.
    Open(String),
    /// The end of the innermost open one, by its tag.
    Close(&'static str),
    /// Where one paragraph ends and another block starts.
    Gap,
    /// Text.
    Text(String),
    /// A line break.
    Break,
    /// A rule.
    Rule,
    /// An image, by its source and its alternative text.
    Image(String, Option<String>),
    /// A custom emoji, by its source and its name.
    Emoji(String, String),
}

/// A message laid out for the comparison.
struct Laid {
    items: Vec<Item>,
    /// The text under a spoiler, read from the tree by itself, so that no
    /// shortcut of the layout's can lose what a message hides.
    hidden: String,
    /// Whether a limit of the sanitizer's cut it short.
    shortened: bool,
}

impl Laid {
    fn of(body: &str, html: Option<&str>) -> Self {
        Self::by(body, html, Units::Kept)
    }

    /// [`Self::of`], with only `units` left.
    fn by(body: &str, html: Option<&str>, units: Units) -> Self {
        let Some(html) = html else {
            return Self::of_nodes(&plain_tree(body), false);
        };
        let (mut nodes, shortened) = parsed(html);
        name_units(&mut nodes, units);
        Self::of_nodes(&nodes, shortened)
    }

    fn of_nodes(nodes: &[Node], shortened: bool) -> Self {
        let mut laid = Self::empty();
        for node in nodes {
            laid.node(node, false);
        }
        laid.end();
        laid.shortened = shortened;
        laid.hidden = hidden(nodes, false);
        laid
    }

    fn empty() -> Self {
        Self {
            items: Vec::new(),
            hidden: String::new(),
            shortened: false,
        }
    }

    /// Whether what comes next starts a line.
    fn fresh(&self) -> bool {
        match self.items.last() {
            None | Some(Item::Gap | Item::Break | Item::Rule) => true,
            Some(Item::Open(key)) => is_block_tag(key.split(' ').next().unwrap_or(key)),
            Some(Item::Close(tag)) => is_block_tag(tag),
            Some(Item::Text(_) | Item::Image(..) | Item::Emoji(..)) => false,
        }
    }

    /// Ends a line: a space there draws nothing.
    fn line_end(&mut self) {
        if let Some(Item::Text(text)) = self.items.last_mut() {
            text.truncate(text.trim_end_matches(' ').len());
            if text.is_empty() {
                self.items.pop();
            }
        }
    }

    /// Marks the edge of a paragraph, where no other block's edge is.
    fn gap(&mut self) {
        self.line_end();
        let edge = match self.items.last() {
            Some(Item::Break) | None => self.items.is_empty(),
            _ => self.fresh(),
        };
        if !edge {
            self.items.push(Item::Gap);
        }
    }

    /// Takes a gap back before another block's edge.
    fn block_edge(&mut self) {
        self.line_end();
        if self.items.last() == Some(&Item::Gap) {
            self.items.pop();
        }
    }

    fn end(&mut self) {
        self.block_edge();
    }

    fn text(&mut self, text: &str, code: bool) {
        let text = if !code && self.fresh() {
            text.trim_start_matches(' ')
        } else {
            text
        };
        if text.is_empty() {
            return;
        }
        if let Some(Item::Text(last)) = self.items.last_mut() {
            last.push_str(text);
        } else {
            self.items.push(Item::Text(text.to_owned()));
        }
    }

    fn node(&mut self, node: &Node, code: bool) {
        match node {
            Node::Text(text) => self.text(text, code),
            Node::Break => {
                self.line_end();
                self.items.push(Item::Break);
            }
            Node::Rule => {
                self.block_edge();
                self.items.push(Item::Rule);
            }
            Node::Image(src, alt) => self.items.push(Item::Image(src.clone(), alt.clone())),
            Node::Emoji(src, name) => self.items.push(Item::Emoji(src.clone(), name.clone())),
            Node::Inside(Shape::Paragraph, children) => {
                self.gap();
                self.all(children, code);
                self.gap();
            }
            Node::Inside(Shape::CodeBlock(language), children) => {
                self.block_edge();
                self.items.push(Item::Open(format!(
                    "pre {}",
                    language.as_deref().unwrap_or_default()
                )));
                if let Some(text) = code_text(children) {
                    self.items.push(Item::Text(
                        text.strip_suffix('\n').unwrap_or(&text).to_owned(),
                    ));
                } else {
                    // Formatting in the code, which no Markdown writes.
                    self.all(children, true);
                }
                self.items.push(Item::Close("pre"));
            }
            // An address drawn as itself is a link wherever it stands.
            Node::Inside(Shape::Link(href), children) if is_bare(href, children) => {
                self.text(&text_of(children), code);
            }
            Node::Inside(shape, children) => {
                let (key, tag) = shape.key();
                let block = is_block_tag(tag);
                if block {
                    self.block_edge();
                }
                self.items.push(Item::Open(key));
                self.all(children, code || matches!(shape, Shape::Code));
                if block {
                    self.block_edge();
                }
                self.items.push(Item::Close(tag));
            }
        }
    }

    fn all(&mut self, children: &[Node], code: bool) {
        for child in children {
            self.node(child, code);
        }
    }
}

/// Puts its name in the place of each piece that `units` does not keep.
fn name_units(nodes: &mut Vec<Node>, units: Units) {
    if units == Units::Kept {
        return;
    }
    for mut node in std::mem::take(nodes) {
        match &mut node {
            Node::Emoji(_, name) => node = Node::Text(std::mem::take(name)),
            Node::Inside(shape, children) => {
                name_units(children, units);
                let person = matches!(shape, Shape::Link(href) if is_person(href));
                if person && units == Units::Named {
                    nodes.append(children);
                    continue;
                }
            }
            Node::Text(_) | Node::Break | Node::Rule | Node::Image(..) => {}
        }
        nodes.push(node);
    }
}

/// Whether the link `href` names a person.
fn is_person(href: &str) -> bool {
    MatrixUri::parse_link(href).is_some_and(|uri| uri.kind() == UriKind::User)
}

/// Whether a link's content is its address `href` as it is typed, with no
/// formatting of its own.
fn is_bare(href: &str, children: &[Node]) -> bool {
    let text = text_of(children);
    let text = text.as_str();
    children.iter().all(|child| matches!(child, Node::Text(_)))
        && (href == text
            || href.strip_prefix("http://") == Some(text)
            || href.strip_prefix("mailto:") == Some(text))
}

/// The text of a code block, where nothing but its `code` stands in it.
fn code_text(children: &[Node]) -> Option<String> {
    let plain = |nodes: &[Node]| {
        nodes
            .iter()
            .all(|node| matches!(node, Node::Text(_) | Node::Break))
    };
    let only_code = children.iter().all(|child| match child {
        Node::Inside(Shape::Code, code) => plain(code),
        child => plain(std::slice::from_ref(child)),
    });
    only_code.then(|| text_of(children))
}

/// The text of `nodes` that a spoiler hides, without its white space, each
/// spoiler ended by a mark; `inside` says that `nodes` stand in one.
fn hidden(nodes: &[Node], inside: bool) -> String {
    nodes.iter().fold(String::new(), |mut text, node| {
        match node {
            Node::Text(t) if inside => text.extend(t.split_whitespace()),
            Node::Inside(shape, children) => {
                let spoiler = match shape {
                    Shape::Spoiler => true,
                    Shape::Other(_, name) => name.starts_with("spoiler "),
                    _ => false,
                };
                text.push_str(&hidden(children, inside || spoiler));
                if spoiler {
                    text.push('\0');
                }
            }
            Node::Emoji(_, name) if inside => text.extend(name.split_whitespace()),
            Node::Text(_) | Node::Break | Node::Rule | Node::Image(..) | Node::Emoji(..) => {}
        }
        text
    })
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "h" | "blockquote" | "ul" | "ol" | "li" | "pre" | "table" | "tr" | "cell" | "block"
    )
}

/// A message's formatting as a tree.
#[derive(Clone, Debug)]
enum Node {
    Inside(Shape, Vec<Node>),
    Text(String),
    Break,
    Rule,
    Image(String, Option<String>),
    /// A custom emoji (D510), by its address and its name.
    Emoji(String, String),
}

/// What a part of a message is.
#[derive(Clone, Debug)]
enum Shape {
    Paragraph,
    Heading(u8),
    Quote,
    Bullets,
    Numbers(u64),
    Item,
    CodeBlock(Option<String>),
    Table,
    Row,
    Cell(bool),
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Small,
    Link(String),
    Spoiler,
    /// One that no Markdown makes, a block or an inline, by what sets it
    /// apart from another.
    Other(bool, String),
}

impl Shape {
    fn of(kind: &Kind) -> Self {
        let other = |name: &str| Self::Other(true, name.to_owned());
        match kind {
            Kind::Paragraph => Self::Paragraph,
            Kind::Heading(level) => Self::Heading(*level),
            Kind::Quote => Self::Quote,
            Kind::BulletList => Self::Bullets,
            Kind::OrderedList { start } => Self::Numbers(start.unwrap_or(1)),
            Kind::Item => Self::Item,
            Kind::CodeBlock => Self::CodeBlock(None),
            Kind::Table => Self::Table,
            Kind::Row => Self::Row,
            Kind::Cell { header } => Self::Cell(*header),
            Kind::Caption => other("caption"),
            Kind::Details => other("details"),
            Kind::Summary => other("summary"),
            Kind::Bold => Self::Bold,
            Kind::Italic => Self::Italic,
            Kind::Underline => Self::Underline,
            Kind::Strike => Self::Strike,
            Kind::Code { .. } => Self::Code,
            Kind::Superscript => Self::Other(false, "sup".to_owned()),
            Kind::Subscript => Self::Small,
            Kind::Link { href } | Kind::MatrixLink { href } | Kind::AppLink { href } => {
                Self::Link(href.clone())
            }
            Kind::Colour { colour } => Self::Other(
                false,
                format!("colour {} {} {}", colour.red, colour.green, colour.blue),
            ),
            Kind::Spoiler { reason: None } => Self::Spoiler,
            Kind::Spoiler {
                reason: Some(reason),
            } => Self::Other(false, format!("spoiler {reason}")),
        }
    }

    /// What the comparison knows it by, and its tag there.
    fn key(&self) -> (String, &'static str) {
        let (tag, detail) = match self {
            Self::Paragraph => ("p", String::new()),
            Self::Heading(level) => ("h", level.to_string()),
            Self::Quote => ("blockquote", String::new()),
            Self::Bullets => ("ul", String::new()),
            Self::Numbers(start) => ("ol", start.to_string()),
            Self::Item => ("li", String::new()),
            Self::CodeBlock(_) => ("pre", String::new()),
            Self::Table => ("table", String::new()),
            Self::Row => ("tr", String::new()),
            Self::Cell(header) => ("cell", header.to_string()),
            Self::Bold => ("strong", String::new()),
            Self::Italic => ("em", String::new()),
            Self::Underline => ("u", String::new()),
            Self::Strike => ("del", String::new()),
            Self::Code => ("code", String::new()),
            Self::Small => ("sub", String::new()),
            Self::Link(href) => ("a", href.clone()),
            Self::Spoiler => ("spoiler", String::new()),
            Self::Other(true, name) => ("block", name.clone()),
            Self::Other(false, name) => ("inline", name.clone()),
        };
        (format!("{tag} {detail}"), tag)
    }

    fn is_block(&self) -> bool {
        matches!(self, Self::Paragraph) || is_block_tag(self.key().1)
    }
}

/// The text of `nodes`, with nothing of their formatting.
fn text_of(nodes: &[Node]) -> String {
    nodes.iter().fold(String::new(), |mut text, node| {
        match node {
            Node::Text(t) => text.push_str(t),
            Node::Break => text.push('\n'),
            Node::Emoji(_, name) => text.push_str(name),
            Node::Inside(_, children) => text.push_str(&text_of(children)),
            Node::Rule | Node::Image(..) => {}
        }
        text
    })
}

fn tree(html: &str) -> Vec<Node> {
    parsed(html).0
}

/// A message's HTML as the verified sanitizer keeps it, and whether a limit
/// cut it short. The sanitizer keeps no more than 32 levels, so what walks
/// the tree may recurse.
fn parsed(html: &str) -> (Vec<Node>, bool) {
    tree_of(&crate::html::tokens(html))
}

/// [`parsed`] of what the parser gave.
fn tree_of(input: &[HtmlToken]) -> (Vec<Node>, bool) {
    // The colours are kept, so that a coloured text counts as one.
    let white = Rgb {
        red: 255,
        green: 255,
        blue: 255,
    };
    let theme = Theme {
        background: white,
        high_contrast: false,
    };
    let rich = sanitize(input, Limits::standard(), theme);
    let mut open: Vec<(Shape, Vec<Node>)> = Vec::new();
    let mut top = Vec::new();
    for token in rich.tokens() {
        let node = match token {
            RichToken::Open { kind, .. } => {
                let shape = shape_in(kind, &mut open);
                open.push((shape, Vec::new()));
                continue;
            }
            RichToken::Close => match open.pop() {
                Some((shape, children)) => Node::Inside(shape, children),
                None => continue,
            },
            RichToken::Text { source, len } => Node::Text(match input.get(*source) {
                Some(HtmlToken::Text(text)) => text.get(..*len).unwrap_or(text).to_owned(),
                _ => continue,
            }),
            RichToken::Break { .. } => Node::Break,
            RichToken::Rule { .. } => Node::Rule,
            RichToken::Image { source, src, alt } => match input.get(*source) {
                Some(HtmlToken::Open { attrs, .. }) if let Some(name) = emoji_text(attrs) => {
                    Node::Emoji(src.clone(), name)
                }
                _ => Node::Image(src.clone(), alt.clone()),
            },
        };
        open.last_mut()
            .map_or(&mut top, |(_, children)| children)
            .push(node);
    }
    (top, rich.shortened())
}

/// The shape of `kind`; the language of a code block's `code` goes to the
/// block.
fn shape_in(kind: &Kind, open: &mut [(Shape, Vec<Node>)]) -> Shape {
    if let Kind::Code {
        language: Some(language),
    } = kind
        && let Some((Shape::CodeBlock(of), _)) = open.last_mut()
    {
        *of = Some(language.clone());
    }
    Shape::of(kind)
}

/// A message without formatting: paragraphs between empty lines, and a line
/// break between two lines.
fn plain_tree(body: &str) -> Vec<Node> {
    let mut paragraphs = Vec::new();
    let mut lines: Vec<Node> = Vec::new();
    for line in body.lines() {
        let line = crate::html::collapse_white_space(line);
        if line.trim().is_empty() {
            if !lines.is_empty() {
                paragraphs.push(Node::Inside(Shape::Paragraph, std::mem::take(&mut lines)));
            }
            continue;
        }
        if !lines.is_empty() {
            lines.push(Node::Break);
        }
        lines.push(Node::Text(line));
    }
    if !lines.is_empty() {
        paragraphs.push(Node::Inside(Shape::Paragraph, lines));
    }
    paragraphs
}

/// How a message is written as a draft.
#[derive(Clone, Copy)]
struct Way {
    /// Whether a Matrix link is a mention, and not Markdown.
    mentions: bool,
    /// Whether every character that Markdown reads is marked as text.
    escaped: bool,
}

/// What stands around a mention while a draft is written: its text, the
/// link, and the end. They are private to this file, and a message that holds
/// one of them gets no mentions.
const MARKS: [char; 3] = ['\u{F0100}', '\u{F0101}', '\u{F0102}'];

/// How the address of a custom emoji starts, as no link to a person, a room
/// or a message does.
const MXC: &str = "mxc://";

/// `nodes` as Markdown and mentions, as `way` says. What Markdown has no way
/// to write is left out of it, which the comparison then finds.
fn written(nodes: &[Node], way: Way) -> DraftText {
    let marked = |node: &Node| text_of(std::slice::from_ref(node)).contains(MARKS);
    let mentions = way.mentions && !nodes.iter().any(marked);
    let text = blocks(nodes, Way { mentions, ..way }, false);
    if !mentions {
        return text.into();
    }
    let mut draft = DraftText::default();
    let mut rest = text.as_str();
    while let Some((before, mention, after)) = next_mention(rest) {
        draft.text.push_str(before);
        let start = draft.text.len();
        draft.text.push_str(mention.0);
        let to = if mention.1.starts_with(MXC) {
            MentionTo::Emoji(mention.1.to_owned())
        } else {
            MentionTo::Link(mention.1.to_owned())
        };
        draft.mentions.push(DraftMention {
            range: start..draft.text.len(),
            to,
        });
        rest = after;
    }
    draft.text.push_str(rest);
    draft
}

/// What stands before the first mention that [`mention`] wrote in `text`,
/// its text and link, and what stands behind it.
fn next_mention(text: &str) -> Option<(&str, (&str, &str), &str)> {
    let [start, link, end] = MARKS;
    let (before, rest) = text.split_once(start)?;
    let (name, rest) = rest.split_once(link)?;
    let (href, after) = rest.split_once(end)?;
    Some((before, (name, href), after))
}

/// Writes a link to `href` with `children` in it as a mention, if it is a
/// Matrix link with nothing but a name in it. Whether it did.
fn mention(href: &str, children: &[Node], out: &mut String) -> bool {
    let name = text_of(children);
    let plain = children.iter().all(|child| matches!(child, Node::Text(_)));
    if !plain
        || name.trim().is_empty()
        || name.contains(char::is_control)
        || href.contains(MARKS)
        || MatrixUri::parse_link(href).is_none()
    {
        return false;
    }
    let [start, link, end] = MARKS;
    let _ok = write!(out, "{start}{name}{link}{href}{end}");
    true
}

/// Writes the custom emoji at `src` as a mention is written, or as its name
/// where nothing is to be one (D512).
fn emoji(src: &str, name: &str, way: Way, out: &mut String) {
    let [start, link, end] = MARKS;
    if way.mentions && src.starts_with(MXC) && !src.contains(MARKS) {
        let _ok = write!(out, "{start}{name}{link}{src}{end}");
    } else {
        out.push_str(name);
    }
}

/// Blocks one under another, with an empty line between them, or only a line
/// end in a `tight` list item.
fn blocks(nodes: &[Node], way: Way, tight: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut line = String::new();
    let end = |line: &mut String, parts: &mut Vec<String>| {
        let text = std::mem::take(line);
        let text = text.trim();
        if !text.is_empty() {
            parts.push(if way.escaped {
                escape_starts(text)
            } else {
                text.to_owned()
            });
        }
    };
    for node in nodes {
        match node {
            Node::Rule => {
                end(&mut line, &mut parts);
                parts.push("---".to_owned());
            }
            Node::Inside(shape, children) if shape.is_block() => {
                end(&mut line, &mut parts);
                parts.push(block(shape, children, way));
            }
            _ => inline(node, way, &mut line),
        }
    }
    end(&mut line, &mut parts);
    parts.join(if tight { "\n" } else { "\n\n" })
}

fn block(shape: &Shape, children: &[Node], way: Way) -> String {
    match shape {
        Shape::Paragraph => match children {
            [Node::Inside(Shape::Small, small)] => format!("-# {}", inlines(small, way)),
            _ => blocks(children, way, false),
        },
        Shape::Heading(level) => format!(
            "{} {}",
            "#".repeat(usize::from(*level)),
            inlines(children, way)
        ),
        Shape::Quote => prefixed(&blocks(children, way, false), "> ", "> "),
        Shape::Bullets => list(children, way, |_| "- ".to_owned()),
        Shape::Numbers(start) => list(children, way, |n| format!("{}. ", start.saturating_add(n))),
        Shape::CodeBlock(language) => {
            let code = text_of(children);
            let fence = fence(&code, 3);
            format!(
                "{fence}{}\n{}\n{fence}",
                language.as_deref().unwrap_or_default(),
                code.strip_suffix('\n').unwrap_or(&code)
            )
        }
        Shape::Table => table(children, way),
        _ => blocks(children, way, false),
    }
}

fn list(items: &[Node], way: Way, marker: impl Fn(u64) -> String) -> String {
    let mut out: Vec<String> = Vec::new();
    for (n, item) in (0..).zip(items) {
        let Node::Inside(Shape::Item, children) = item else {
            continue;
        };
        let marker = marker(n);
        let text = blocks(children, way, true);
        out.push(prefixed(&text, &marker, &" ".repeat(marker.len())));
    }
    out.join("\n")
}

/// `text` with `first` before its first line and `rest` before the others.
fn prefixed(text: &str, first: &str, rest: &str) -> String {
    let mut out = String::from(first);
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
            out.push_str(if line.is_empty() {
                rest.trim_end()
            } else {
                rest
            });
        }
        out.push_str(line);
    }
    out
}

fn table(rows: &[Node], way: Way) -> String {
    let mut out = String::new();
    for (n, row) in rows.iter().enumerate() {
        let Node::Inside(Shape::Row, cells) = row else {
            continue;
        };
        let texts = cells.iter().map(|cell| match cell {
            Node::Inside(_, children) => inlines(children, way),
            _ => String::new(),
        });
        // Writing to a `String` cannot fail.
        let _written = write!(out, "{}|", if n > 0 { "\n" } else { "" });
        for text in texts {
            let _written = write!(out, " {text} |");
        }
        if n == 0 {
            out.push_str("\n|");
            out.push_str(&" --- |".repeat(cells.len()));
        }
    }
    out
}

/// Inlines on one line, as a heading and a table's cell hold them.
fn inlines(nodes: &[Node], way: Way) -> String {
    let mut out = String::new();
    for node in nodes {
        inline(node, way, &mut out);
    }
    out.trim().replace('\n', " ")
}

fn inline(node: &Node, way: Way, out: &mut String) {
    let (shape, children) = match node {
        Node::Text(text) if way.escaped => return escape(text, out),
        Node::Text(text) => return out.push_str(text),
        Node::Break => return out.push('\n'),
        Node::Emoji(src, name) => return emoji(src, name, way, out),
        Node::Rule | Node::Image(..) => return,
        Node::Inside(shape, children) => (shape, children),
    };
    if let Shape::Link(href) = shape
        && way.mentions
        && !is_bare(href, children)
        && mention(href, children, out)
    {
        return;
    }
    let mut around = |mark: &str| {
        out.push_str(mark);
        for child in children {
            inline(child, way, out);
        }
        out.push_str(mark);
    };
    match shape {
        Shape::Bold => around("**"),
        Shape::Italic => around("*"),
        Shape::Underline => around("__"),
        Shape::Strike => around("~~"),
        Shape::Spoiler => around("||"),
        Shape::Code => {
            let code = text_of(children);
            let fence = fence(&code, 1);
            let edge = code.starts_with('`') || code.ends_with('`');
            let pad = if edge { " " } else { "" };
            let _ok = write!(out, "{fence}{pad}{code}{pad}{fence}");
        }
        Shape::Link(href) if is_bare(href, children) => {
            out.push_str(&text_of(children));
        }
        Shape::Link(href) => {
            out.push('[');
            for child in children {
                inline(child, way, out);
            }
            if href.contains(['(', ')', ' ']) {
                let _ok = write!(out, "](<{href}>)");
            } else {
                let _ok = write!(out, "]({href})");
            }
        }
        _ => around(""),
    }
}

/// Backticks enough to stand around `code`, at least `least`.
fn fence(code: &str, least: usize) -> String {
    let longest = code
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    "`".repeat(least.max(if longest >= least { longest + 1 } else { least }))
}

/// Writes `text` so that Markdown reads each character as itself.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '~' | '|' | '[' | ']' | '<' | '>' | '#' | '&'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
}

/// Marks what would start a list or a rule at the start of a line as text.
fn escape_starts(text: &str) -> String {
    let lines = text.split('\n').map(|line| {
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (number, rest) = line.split_at(digits);
        let mark = if digits == 0 {
            line.starts_with(['-', '+', '='])
        } else {
            rest.starts_with(['.', ')'])
        };
        if mark {
            format!("{number}\\{rest}")
        } else {
            line.to_owned()
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::markdown::render;

    use super::*;

    /// What the edit of a message from another client starts from.
    fn from(body: &str, html: Option<&str>) -> Option<DraftText> {
        let hides = html.is_some_and(|h| h.contains("data-mx-spoiler"));
        starting_draft(body, html, hides, true)
    }

    /// The text it starts from, where nothing of it is a mention.
    fn text_from(body: &str, html: Option<&str>) -> Option<String> {
        let draft = from(body, html)?;
        assert_eq!(draft.mentions, [], "{body:?}");
        Some(draft.text)
    }

    /// A text behind a draft hides what it hides by itself, unless the draft
    /// left something open that takes the text in.
    #[test]
    fn a_draft_may_undo_what_a_text_hides() {
        let text = "the end: ||rain||";
        let still = |draft: &str, markdown| {
            let joined = format!("{draft}\n\n{text}");
            hides_behind(&draft.into(), text, &joined.as_str().into(), markdown)
        };
        for draft in ["look:", "- item", "> q", "||also|| hidden", "    code", ""] {
            assert!(still(draft, true), "{draft}");
        }
        for draft in ["```\ncode", "~~~", "<!-- note", "<pre>x"] {
            assert!(!still(draft, true), "{draft}");
        }
        assert!(still("look:", false), "it hides nothing there by itself");
    }

    /// Drafts of every kind of Markdown the composer reads.
    const DRAFTS: [&str; 30] = [
        "plain",
        "two\nlines",
        "two\n\nparagraphs",
        "**bold** and *italic* and __under__ and ~~gone~~",
        "***both***",
        "`code` and ``a ` tick``",
        "```rust\nfn main() {}\n\nlet x;\n```",
        "```\nplain code\n```\nafter",
        "# Heading\ntext",
        "### Third *level*",
        "> quoted\n\nanswer",
        "> two\n> lines",
        "> outer\n>\n> > inner",
        "- one\n- two\n  - nested\n- three",
        "3. three\n4. four",
        "- one\n\n- loose",
        "- text\n  1. first\n  2. second",
        "| a | b |\n| --- | --- |\n| **1** | 2 |",
        "above\n\n---\n\nbelow",
        "||hidden|| and shown",
        "**||bold hidden||**",
        "see [the page](https://example.org/a) now",
        "https://example.org/a_b_c and more",
        "[Carol](https://matrix.to/#/@carol:example.org): **hi**",
        "-# small text",
        "2 \\* 3 \\* 4 is **24**",
        "a_b_c and <b>tags</b> & \"quotes\"",
        "1\\. no list, **but bold**",
        "[x](https://example.org/a_(b))",
        "text ```inline``` text",
    ];

    /// A message of kyubi's own comes back as a draft that sends the same
    /// message, with every kind of formatting and whichever client's `body`
    /// stands beside the formatting.
    #[test]
    fn a_draft_sends_the_same_message_again() {
        for draft in DRAFTS {
            let sent = render(draft).expect("short");
            let hides = draft.contains("||");
            let again = |body: &str| {
                let start = starting_draft(body, sent.html.as_deref(), hides, true)
                    .unwrap_or_else(|| panic!("{draft:?} is refused"));
                let resent = as_sent(&start, true).expect("short");
                let laid = |m: &Outgoing| Laid::of(&m.body, m.html.as_deref()).items;
                assert_eq!(
                    laid(&resent),
                    laid(&sent),
                    "{draft:?} came as {:?}",
                    start.text
                );
                start
            };
            let start = again(&sent.body);
            if !hides {
                assert_eq!(start, draft.into());
            }
            if sent.html.is_some() {
                let _start = again("another client's plain text");
            }
        }
    }

    /// What a user wrote elsewhere: the formatting is written as Markdown,
    /// and marks that were text stay text.
    #[test]
    fn a_message_of_another_client_is_written_as_markdown() {
        let cases = [
            (
                "bold and more",
                Some("<p>bold <strong>and</strong> more</p>"),
                "bold **and** more",
            ),
            ("2 * 3 * 4", None, "2 * 3 * 4"),
            ("it is *not* bold", None, "it is \\*not\\* bold"),
            ("- no list", None, "\\- no list"),
            (
                "a\nb",
                Some("<ul>\n<li><p>a</p></li>\n<li>b</li>\n</ul>"),
                "- a\n- b",
            ),
            (
                "[Spoiler]",
                Some("<span data-mx-spoiler>secret</span>"),
                "||secret||",
            ),
        ];
        for (body, html, start) in cases {
            assert_eq!(text_from(body, html).as_deref(), Some(start), "{body:?}");
        }
    }

    /// A Matrix link comes back as a mention, wherever it stands and
    /// whatever its name holds, and sends the same message with Markdown and
    /// without. A link around formatting, and one to another place, is
    /// Markdown.
    #[test]
    fn a_link_to_a_person_is_a_mention_again() {
        let carol = "https://matrix.to/#/@carol:example.org";
        let link = |name: &str| format!("<a href=\"{carol}\">{name}</a>");
        let mentions = |body: &str, html: &str, markdown| {
            let draft = starting_draft(body, Some(html), html.contains("spoiler"), markdown);
            let draft = draft.unwrap_or_else(|| panic!("{html} is refused"));
            let names: Vec<String> = draft
                .mentions
                .iter()
                .map(|mention| {
                    assert_eq!(mention.to, MentionTo::Link(carol.to_owned()));
                    draft
                        .text
                        .get(mention.range.clone())
                        .expect("a part of the text")
                        .to_owned()
                })
                .collect();
            (draft.text, names)
        };
        let named = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        for markdown in [true, false] {
            let html = format!("{}: hi, {}", link("@Ca*r*ol"), link("Carol"));
            let expected = (
                "@Ca*r*ol: hi, Carol".to_owned(),
                named(&["@Ca*r*ol", "Carol"]),
            );
            assert_eq!(mentions("x", &html, markdown), expected);
        }
        let html = format!(
            "<ul><li><strong>hi {}</strong></li></ul><blockquote>{}</blockquote>\
             <span data-mx-spoiler>{}</span>",
            link("a|b"),
            link("Carol"),
            link("C [x]"),
        );
        let (text, names) = mentions("x", &html, true);
        assert_eq!(text, "- **hi a|b**\n\n> Carol\n\n||C [x]||");
        assert_eq!(names, named(&["a|b", "Carol", "C [x]"]));
        let (text, names) = mentions("x", &link("<em>Carol</em>"), true);
        assert_eq!((text, names), (format!("[*Carol*]({carol})"), named(&[])));
        let marked = format!("{} \u{F0101}", link("Carol"));
        assert_eq!(mentions("x", &marked, true).1, named(&[]));
    }

    /// A custom emoji comes back as the unit it was written as (D512), also
    /// where a spoiler hides it, and an image without the mark does not.
    #[test]
    fn a_custom_emoji_is_a_unit_again() {
        let uri = "mxc://example.org/wave";
        let emoji = format!(
            "<img data-mx-emoticon src=\"{uri}\" alt=\":wave:\" title=\":wave:\" height=\"32\">"
        );
        for (html, hides, text, range) in [
            (format!("hi {emoji} there"), false, "hi :wave: there", 3..9),
            (
                format!("<strong>{emoji}</strong>"),
                false,
                "**:wave:**",
                2..8,
            ),
            (
                format!("<span data-mx-spoiler>{emoji}</span>"),
                true,
                "||:wave:||",
                2..8,
            ),
        ] {
            let draft = starting_draft("x", Some(&html), hides, true);
            let draft = draft.unwrap_or_else(|| panic!("{html} is refused"));
            // Forwarded it is its name (D512).
            let forwarded = unnamed_draft("x", Some(&html), hides, true);
            assert_eq!(forwarded.as_deref(), Some(text), "{html}");
            assert_eq!(draft.text, text);
            let mentions = draft.mentions.iter().map(|m| (m.range.clone(), &m.to));
            let to = MentionTo::Emoji(uri.to_owned());
            assert_eq!(mentions.collect::<Vec<_>>(), [(range, &to)]);
        }
        let image = format!("<img src=\"{uri}\" alt=\":wave:\">");
        let draft = starting_draft("body", Some(&image), false, true).expect("a draft");
        assert_eq!((draft.text.as_str(), draft.mentions.len()), ("body", 0));
    }

    /// To several rooms a person goes by name, whatever stands in and around
    /// their link, and a link to a room or a page stays (D410).
    #[test]
    fn a_person_is_only_a_name_for_several_rooms() {
        let carol = "<a href=\"https://matrix.to/#/@carol:example.org\">";
        let page = "[here](https://example.org/)";
        let room = "[#a](https://matrix.to/#/#a:example.org)";
        for (html, hides, text) in [
            (
                format!("hi {carol}Carol</a>, look"),
                false,
                "hi Carol, look",
            ),
            (
                format!("<strong>{carol}Carol</a></strong>"),
                false,
                "**Carol**",
            ),
            (
                format!("<span data-mx-spoiler>it was {carol}Carol</a></span>"),
                true,
                "||it was Carol||",
            ),
            (
                "<a href=\"https://example.org/\">here</a>".to_owned(),
                false,
                page,
            ),
            (
                "<a href=\"https://matrix.to/#/#a:example.org\">#a</a>".to_owned(),
                false,
                room,
            ),
        ] {
            let draft = nameless_draft("x", Some(&html), hides);
            assert_eq!(draft.as_deref(), Some(text), "{html}");
        }
    }

    /// A topic starts from what its sender typed where that gives it again,
    /// and from Markdown made of it otherwise. A custom emoji, a colour and a
    /// spoiler's reason have none, which is said (D950).
    #[test]
    fn a_topic_starts_from_markdown_and_says_what_is_lost() {
        let draft = |typed: &str, html: Option<&str>, text: &str| {
            let hides = html.is_some_and(|h| h.contains("data-mx-spoiler"));
            topic_draft(typed, html, hides, text)
        };
        let whole = |text: &str| (text.to_owned(), true);
        let part = |text: &str| (text.to_owned(), false);
        let bold = Some("<b>Tea</b> time");
        assert_eq!(draft("__Tea__ time", None, "x"), whole(r"\_\_Tea\_\_ time"));
        assert_eq!(draft("**Tea** time", bold, "x"), whole("**Tea** time"));
        assert_eq!(draft("Tea time", bold, "x"), whole("**Tea** time"));
        assert_eq!(draft("Tea & trains", None, "x"), whole("Tea & trains"));
        let hana = "<a href=\"https://matrix.to/#/@hana:example.org\">Hana</a>";
        assert_eq!(
            draft("Ask Hana", Some(&format!("Ask {hana}")), "x"),
            whole("Ask [Hana](https://matrix.to/#/@hana:example.org)")
        );
        let emoji = "<b>Tea</b> <img data-mx-emoticon src=\"mxc://example.org/a\" alt=\":cup:\">";
        assert_eq!(draft("Tea :cup:", Some(emoji), "x"), part("**Tea** :cup:"));
        let coloured = "<span data-mx-color=\"#ff0000\">Tea</span>";
        assert_eq!(draft("Tea", Some(coloured), "x"), part("Tea"));
        let reason = "<span data-mx-spoiler=\"the end\">rain</span>";
        assert_eq!(draft("rain", Some(reason), "[Spoiler]"), part("[Spoiler]"));
    }

    /// Formatting no Markdown makes is lost, and only a message that hides
    /// text is refused for it.
    #[test]
    fn what_cannot_be_written_starts_from_the_body_unless_it_hides_text() {
        let coloured = "<span data-mx-color=\"#ff0000\">red</span>";
        assert_eq!(text_from("red", Some(coloured)).as_deref(), Some("red"));
        let reason = "<span data-mx-spoiler=\"the end\">secret</span>";
        assert_eq!(from("secret", Some(reason)), None);
        // With Markdown off every draft goes out as it is typed.
        let hidden = "<span data-mx-spoiler>secret</span>";
        assert_eq!(starting_draft("secret", Some(hidden), true, false), None);
        let bold = "<strong>loud</strong>";
        assert_eq!(
            starting_draft("**loud**", Some(bold), false, false),
            Some("**loud**".into())
        );
        assert_eq!(
            starting_draft("it is *not*", None, false, false),
            Some("it is *not*".into())
        );
    }

    /// What hides text in a message of any client stays hidden, wherever the
    /// spoiler stands: the draft hides the same text again, or there is
    /// none. Three elements deep, over everything that may stand around a
    /// spoiler.
    #[test]
    fn no_draft_shows_what_the_message_hides() {
        let around: [fn(&str) -> String; 14] = [
            |inner| format!("<p>{inner}</p>"),
            |inner| format!("<strong>{inner}</strong>"),
            |inner| format!("<a href=\"https://example.org/secret\">{inner}</a>"),
            |inner| format!("<a href=\"mailto:secret@example.org\">{inner}</a>"),
            |inner| format!("<a href=\"https://matrix.to/#/@secret:example.org\">{inner}</a>"),
            |inner| format!("<pre><code>{inner}</code></pre>"),
            |inner| format!("<pre>{inner}</pre>"),
            |inner| format!("<code>{inner}</code>"),
            |inner| format!("<blockquote>{inner}</blockquote>"),
            |inner| format!("<ul><li>{inner}</li></ul>"),
            |inner| format!("<table><tr><td>{inner}</td></tr></table>"),
            |inner| format!("<h2>{inner}</h2>"),
            |inner| format!("<sub>{inner}</sub>"),
            |inner| format!("<details><summary>{inner}</summary>more</details>"),
        ];
        let secrets = [
            "secret",
            "https://example.org/secret",
            "secret@example.org",
            "@secret:example.org",
        ];
        let mut opened = 0;
        for secret in secrets {
            for attribute in ["data-mx-spoiler", "data-mx-spoiler=\"why\""] {
                let spoiler = format!("<span {attribute}>{secret}</span>");
                for outer in around {
                    for inner in around {
                        for html in [
                            inner(&spoiler),
                            outer(&inner(&spoiler)),
                            outer(&format!("a {} b", inner(&spoiler))),
                        ] {
                            for body in ["[Spoiler]", secret] {
                                let Some(draft) = from(body, Some(&html)) else {
                                    continue;
                                };
                                opened += 1;
                                let sent = as_sent(&draft, true).expect("short");
                                // A link's address is no hidden text: the
                                // message shows it already.
                                assert!(
                                    html.contains("<a ") || !sent.body.contains(secret),
                                    "{html} opens as {:?}, sent as {:?}",
                                    draft.text,
                                    sent.body
                                );
                                let formatted = sent.html.expect("a spoiler is formatted");
                                assert_eq!(
                                    hidden(&tree(&formatted), false),
                                    hidden(&tree(&html), false),
                                    "{html} opens as {:?}",
                                    draft.text
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(opened > 100, "only {opened} of them open at all");
    }

    /// The links and code blocks of the review of D250, whose text alone was
    /// compared.
    #[test]
    fn a_spoiler_in_a_link_or_a_code_block_is_not_opened_unhidden() {
        let address = "https://example.org/secret";
        let sent = render(&format!("[||{address}||]({address})")).expect("short");
        let draft = starting_draft(&sent.body, sent.html.as_deref(), true, true);
        assert!(draft.is_none_or(|draft| draft.text.contains("||")));
        let block = "<pre><code><span data-mx-spoiler>secret</span></code></pre>";
        assert_eq!(from("secret", Some(block)), None);
    }
}
