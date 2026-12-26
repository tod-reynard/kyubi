// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The HTML parser behind the rich-text sanitizer
//! ([verification.md §16](../../../docs/verification.md#16-rich-text-sanitizer)):
//! html5ever builds the tree of a received `formatted_body` (EX-3, EX-5), and
//! [`tokens`] writes it out as the flat [`HtmlToken`] list that
//! `kyubi_core::rich_text::sanitize` takes, in document order, with a
//! [`HtmlToken::Close`] for every [`HtmlToken::Open`], void elements such as
//! `br` included. The sanitizer decides everything else.
//!
//! The tree lives in a flat arena rather than in reference-counted nodes, and
//! both the writing-out and the dropping walk it without recursion, so a
//! message nested many thousands of levels deep costs no stack (HS-8).
//!
//! Text is written out as HTML lays it out (D136): outside a `pre` or `code`
//! element each run of ASCII white space, line breaks included, becomes one
//! space, so the line breaks a sender's client puts between tags draw
//! nothing. Only `br` breaks a line there. Inside `pre` or `code` the text
//! is kept as it came. What is left at the edges of a block, a space at the
//! start of a line or a block of nothing but spaces, the renderer drops.

use std::borrow::Cow;
use std::cell::RefCell;
use std::time::Instant;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, ExpandedName, LocalName, ParseOpts, Parser, QualName, local_name, ns};
use kyubi_core::rich_text::{HtmlAttr, HtmlToken};

/// Parses `html` as the content of a `div`, as a message body is, and writes
/// the tree out as tokens. Never fails: what the parser cannot read it
/// repairs as browsers do.
pub fn tokens(html: &str) -> Vec<HtmlToken> {
    parser().one(StrTendril::from(html)).write_out()
}

/// How much [`tokens_within`] gives the parser at a time: so little that what
/// one piece can cost is small whatever stands before it.
const PIECE: usize = 256;

/// How many bytes [`tokens_within`] writes out for any HTML, beside four for
/// each byte of it.
const WRITTEN: usize = 256 * 1024;

/// As [`tokens`], or nothing once the tree has more than `most` nodes, it is
/// `until`, or what is written out has grown far past `html`. What HTML costs is not to be read off it beforehand: a tag
/// left open is made anew in every paragraph after it, and an attribute is
/// compared with all before it in its tag, so a small file can ask for far
/// more than its size.
pub fn tokens_within(html: &str, most: usize, until: Instant) -> Option<Vec<HtmlToken>> {
    let mut parser = parser();
    let mut rest = html;
    while !rest.is_empty() {
        let (piece, after) = rest.split_at(rest.ceil_char_boundary(PIECE));
        parser.process(StrTendril::from(piece));
        rest = after;
        let nodes = parser.tokenizer.sink.sink.nodes.borrow().len();
        if nodes > most || Instant::now() >= until {
            return None;
        }
    }
    // Copies of one element share its attributes in the tree and not in what
    // is written out.
    let written = html.len().saturating_mul(4).saturating_add(WRITTEN);
    parser.finish().write_within(written)
}

/// The parser of the content of a `div`, at its beginning.
fn parser() -> Parser<Arena> {
    html5ever::parse_fragment(
        Arena::new(),
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("div")),
        Vec::new(),
        false,
    )
}

/// What a node of the tree is.
enum Data {
    Document,
    Element {
        name: QualName,
        attrs: Vec<Attribute>,
    },
    Text(StrTendril),
    /// A comment, a processing instruction or a doctype: written as nothing.
    Other,
}

struct Node {
    data: Data,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// The tree under construction, every node in one vector.
struct Arena {
    nodes: RefCell<Vec<Node>>,
    /// The name `elem_name` gives a node that is no element. html5ever asks
    /// only for its own elements' names, so this is never compared.
    no_name: QualName,
}

/// A node of the arena, with its element name beside it so that
/// [`TreeSink::elem_name`] can lend it without holding the arena borrowed.
#[derive(Clone)]
struct Handle {
    id: usize,
    name: Option<std::rc::Rc<QualName>>,
}

impl Arena {
    fn new() -> Self {
        Self {
            nodes: RefCell::new(vec![Node {
                data: Data::Document,
                parent: None,
                children: Vec::new(),
            }]),
            no_name: QualName::new(None, ns!(), LocalName::from("")),
        }
    }

    fn push(&self, data: Data) -> Handle {
        let name = match &data {
            Data::Element { name, .. } => Some(std::rc::Rc::new(name.clone())),
            Data::Document | Data::Text(_) | Data::Other => None,
        };
        let mut nodes = self.nodes.borrow_mut();
        let id = nodes.len();
        nodes.push(Node {
            data,
            parent: None,
            children: Vec::new(),
        });
        Handle { id, name }
    }

    /// Takes `child` out of its parent's children, if it has a parent.
    fn detach(nodes: &mut [Node], child: usize) {
        let Some(parent) = nodes.get(child).and_then(|node| node.parent) else {
            return;
        };
        if let Some(parent) = nodes.get_mut(parent) {
            parent.children.retain(|&id| id != child);
        }
        if let Some(node) = nodes.get_mut(child) {
            node.parent = None;
        }
    }

    /// Puts `new` into `parent`'s children at `place`, or at the end. Text
    /// next to text joins it, as the parser expects of a DOM.
    fn insert(&self, parent: usize, place: Option<usize>, new: NodeOrText<Handle>) {
        let mut nodes = self.nodes.borrow_mut();
        let Some(children) = nodes.get(parent).map(|node| &node.children) else {
            return;
        };
        let at = place
            .and_then(|sibling| children.iter().position(|&id| id == sibling))
            .unwrap_or(children.len());
        let before = at.checked_sub(1).and_then(|i| children.get(i)).copied();
        let child = match new {
            NodeOrText::AppendNode(handle) => handle.id,
            NodeOrText::AppendText(text) => {
                if let Some(Node {
                    data: Data::Text(prior),
                    ..
                }) = before.and_then(|id| nodes.get_mut(id))
                {
                    prior.push_tendril(&text);
                    return;
                }
                let id = nodes.len();
                nodes.push(Node {
                    data: Data::Text(text),
                    parent: None,
                    children: Vec::new(),
                });
                id
            }
        };
        Self::detach(&mut nodes, child);
        // Detaching may have moved the place, when the child stood before it.
        let at = match place {
            Some(sibling) => nodes
                .get(parent)
                .and_then(|node| node.children.iter().position(|&id| id == sibling)),
            None => None,
        };
        if let Some(node) = nodes.get_mut(child) {
            node.parent = Some(parent);
        }
        if let Some(node) = nodes.get_mut(parent) {
            match at {
                Some(at) => node.children.insert(at, child),
                None => node.children.push(child),
            }
        }
    }

    /// Writes the content of the fragment's `html` element out in document
    /// order, iteratively: an element is its `Open`, its children and its
    /// `Close`.
    fn write_out(self) -> Vec<HtmlToken> {
        self.write_within(usize::MAX).unwrap_or_default()
    }

    /// As [`Self::write_out`], or nothing where the texts and attributes
    /// written have more than `most` bytes together.
    fn write_within(self, most: usize) -> Option<Vec<HtmlToken>> {
        let mut left = most;
        let nodes = self.nodes.into_inner();
        // parse_fragment puts the content under one `html` element of the
        // document.
        let root = nodes.first().and_then(|document| {
            document.children.iter().copied().find(|&id| {
                matches!(
                    nodes.get(id).map(|node| &node.data),
                    Some(Data::Element { name, .. }) if name.local == local_name!("html")
                )
            })
        });
        let mut out = Vec::new();
        let Some(root) = root else {
            return Some(out);
        };
        // Each frame is a node whose children are being written, the place
        // of the next one, and whether its text keeps its white space.
        let mut stack: Vec<(usize, usize, bool)> = vec![(root, 0, false)];
        while let Some(frame) = stack.last_mut() {
            let (id, next, keep) = *frame;
            let child = nodes
                .get(id)
                .and_then(|node| node.children.get(next))
                .copied();
            let Some(child) = child else {
                stack.pop();
                // The root's own `Close` is not written: it was never opened.
                if !stack.is_empty() {
                    out.push(HtmlToken::Close);
                }
                continue;
            };
            frame.1 = next + 1;
            match nodes.get(child).map(|node| &node.data) {
                Some(Data::Element { name, attrs }) => {
                    let bytes = attrs.iter().map(|attr| attr.value.len32() as usize);
                    left = left.checked_sub(bytes.sum())?;
                    out.push(HtmlToken::Open {
                        tag: tag_name(name),
                        attrs: attrs
                            .iter()
                            .map(|attr| HtmlAttr {
                                name: attr_name(&attr.name),
                                value: attr.value.to_string(),
                            })
                            .collect(),
                    });
                    stack.push((child, 0, keep || keeps_white_space(name)));
                }
                Some(Data::Text(text)) => {
                    left = left.checked_sub(text.len())?;
                    out.push(HtmlToken::Text(if keep {
                        text.to_string()
                    } else {
                        collapse_white_space(text)
                    }));
                }
                Some(Data::Document | Data::Other) | None => {}
            }
        }
        Some(out)
    }
}

/// Whether the text inside an element keeps its white space as it came:
/// HTML's preformatted elements, and `code`, which a message uses for code
/// whose line breaks matter even where no `pre` holds it.
fn keeps_white_space(name: &QualName) -> bool {
    name.ns == ns!(html)
        && matches!(
            name.local,
            local_name!("pre")
                | local_name!("code")
                | local_name!("listing")
                | local_name!("plaintext")
                | local_name!("textarea")
        )
}

/// `text` with each run of ASCII white space (space, tab, line feed, form
/// feed, carriage return) made one space, as HTML's normal white-space
/// processing draws it. Other spaces, a no-break space among them, are
/// kept.
pub fn collapse_white_space(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\u{c}' | '\r') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// An HTML element's name as the parser gives it, in lower case. An element
/// of another namespace (SVG, `MathML`) is written with a prefix that no
/// allowlist entry has, so the sanitizer keeps only its text. A `script` or
/// `style` keeps its plain name in every namespace, so it goes with its
/// content inside an SVG too (B276).
fn tag_name(name: &QualName) -> String {
    let hidden = matches!(&*name.local, "script" | "style");
    if name.ns == ns!(html) || hidden {
        name.local.to_string()
    } else if name.ns == ns!(svg) {
        format!("svg:{}", name.local)
    } else if name.ns == ns!(mathml) {
        format!("math:{}", name.local)
    } else {
        format!("other:{}", name.local)
    }
}

/// An attribute's name, with its prefix when it has one (`xlink:href`), so a
/// namespaced attribute is never read as an HTML one.
fn attr_name(name: &QualName) -> String {
    match &name.prefix {
        Some(prefix) => format!("{prefix}:{}", name.local),
        None => name.local.to_string(),
    }
}

impl TreeSink for Arena {
    type Handle = Handle;
    type Output = Self;
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) -> Self {
        self
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Handle { id: 0, name: None }
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        target.name.as_deref().unwrap_or(&self.no_name).expanded()
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> Handle {
        self.push(Data::Element { name, attrs })
    }

    fn create_comment(&self, _text: StrTendril) -> Handle {
        self.push(Data::Other)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        self.push(Data::Other)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.insert(parent.id, None, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        let parent = self
            .nodes
            .borrow()
            .get(element.id)
            .and_then(|node| node.parent);
        match parent {
            Some(_) => self.append_before_sibling(element, child),
            None => self.append(prev_element, child),
        }
    }

    fn append_doctype_to_document(
        &self,
        _name: StrTendril,
        _public: StrTendril,
        _system: StrTendril,
    ) {
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        target.clone()
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x.id == y.id
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        let parent = self
            .nodes
            .borrow()
            .get(sibling.id)
            .and_then(|node| node.parent);
        if let Some(parent) = parent {
            self.insert(parent, Some(sibling.id), new_node);
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        let mut nodes = self.nodes.borrow_mut();
        if let Some(Node {
            data: Data::Element { attrs: held, .. },
            ..
        }) = nodes.get_mut(target.id)
        {
            for attr in attrs {
                if !held.iter().any(|old| old.name == attr.name) {
                    held.push(attr);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        Self::detach(&mut self.nodes.borrow_mut(), target.id);
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let mut nodes = self.nodes.borrow_mut();
        let children = nodes
            .get_mut(node.id)
            .map_or_default(|node| std::mem::take(&mut node.children));
        for &child in &children {
            if let Some(child) = nodes.get_mut(child) {
                child.parent = Some(new_parent.id);
            }
        }
        if let Some(parent) = nodes.get_mut(new_parent.id) {
            parent.children.extend(children);
        }
    }
}

#[cfg(test)]
// An explicit path: the fuzz target includes this file through `#[path]`,
// which would otherwise look for the module beside it in `src/`.
#[path = "html/corpus.rs"]
pub(crate) mod corpus;

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::time::{Duration, Instant};

    use kyubi_core::rich_text::{HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};

    use super::{tokens, tokens_within};

    fn shape(html: &str) -> String {
        shape_of(tokens(html))
    }

    fn shape_of(tokens: Vec<HtmlToken>) -> String {
        let mut out = String::new();
        for token in tokens {
            match token {
                HtmlToken::Open { tag, attrs } => {
                    out.push('<');
                    out.push_str(&tag);
                    for attr in attrs {
                        write!(out, " {}={}", attr.name, attr.value)
                            .expect("a String takes any text");
                    }
                    out.push('>');
                }
                HtmlToken::Close => out.push_str("</>"),
                HtmlToken::Text(text) => out.push_str(&text),
            }
        }
        out
    }

    fn theme() -> Theme {
        Theme {
            background: Rgb {
                red: 255,
                green: 255,
                blue: 255,
            },
            high_contrast: false,
        }
    }

    /// The text the sanitizer keeps, sliced from the tokens as the renderer
    /// slices it.
    fn kept_text(html: &str) -> String {
        let input = tokens(html);
        let rich = sanitize(&input, Limits::standard(), theme());
        let mut out = String::new();
        for token in rich.tokens() {
            if let RichToken::Text { source, len } = token
                && let Some(HtmlToken::Text(text)) = input.get(*source)
            {
                out.push_str(text.get(..*len).expect("a proved boundary"));
            }
        }
        out
    }

    /// Read in pieces, HTML is what it is read at once, whatever a piece ends
    /// in, and what outgrows its bound is given up.
    #[test]
    fn a_bound_changes_nothing_or_gives_up() {
        let until = Instant::now() + Duration::from_secs(600);
        let html =
            "<p title=\"狐 &amp; fox\">a &lt; é <!-- no --> 狐</p>\r\n<pre>x\r\ny</pre>".repeat(40);
        for start in 0..80 {
            let html = format!("{}{html}", "x".repeat(start));
            let whole = tokens(&html);
            let pieces = tokens_within(&html, usize::MAX, until).expect("in time");
            assert_eq!(pieces.len(), whole.len());
            assert_eq!(shape_of(pieces), shape_of(whole));
        }
        assert!(tokens_within(&html, 1_000, until).is_some());
        assert!(tokens_within(&html, 100, until).is_none());
        // Each paragraph opens every `b` before it anew.
        let mut open = "<p>".to_owned();
        for n in 0..50 {
            write!(open, "<b id={n}>").expect("a String takes any text");
        }
        open.push_str(&"<p>x".repeat(50));
        assert!(tokens_within(&open, 10_000, until).is_some());
        assert!(tokens_within(&open, 2_000, until).is_none());
    }

    #[test]
    fn elements_come_out_in_document_order_with_their_close() {
        assert_eq!(
            shape("<p>a <b>bold</b> c</p><ul><li>one</li></ul>"),
            "<p>a <b>bold</> c</><ul><li>one</></>"
        );
    }

    #[test]
    fn void_elements_get_a_close() {
        assert_eq!(shape("a<br>b<hr>c"), "a<br></>b<hr></>c");
        assert_eq!(
            shape(r#"<img src="mxc://example.org/abc" alt="x">"#),
            "<img src=mxc://example.org/abc alt=x></>"
        );
    }

    /// A `br` inside a dropped element must not take the rest of the message
    /// with it: its `Close` keeps the frames balanced.
    #[test]
    fn a_break_inside_a_reply_fallback_drops_only_the_fallback() {
        assert_eq!(kept_text("<mx-reply>a<br>b</mx-reply>after"), "after");
    }

    #[test]
    fn tags_and_attribute_names_arrive_in_lower_case() {
        assert_eq!(
            shape(r#"<B CLASS="x">t</B><A HREF="https://example.org">l</A>"#),
            "<b class=x>t</><a href=https://example.org>l</>"
        );
    }

    #[test]
    fn misnested_tags_are_repaired_into_a_tree() {
        assert_eq!(shape("<b><i>x</b>y</i>"), "<b><i>x</></><i>y</>");
    }

    #[test]
    fn foreign_elements_are_never_read_as_html() {
        assert_eq!(
            shape(r#"<svg><a xlink:href="https://example.org">t</a></svg>"#),
            "<svg:svg><svg:a xlink:href=https://example.org>t</></>"
        );
    }

    #[test]
    fn line_breaks_between_tags_become_one_space() {
        assert_eq!(
            shape("<p>one</p>\n<ul>\n<li>a\n  b</li>\n</ul>\n"),
            "<p>one</> <ul> <li>a b</> </> "
        );
        assert_eq!(shape("a\t\r\n b\u{a0} c"), "a b\u{a0} c");
    }

    #[test]
    fn pre_and_code_keep_their_white_space() {
        assert_eq!(
            shape("<pre><code>fn x() {\n    1\n}\n</code></pre>"),
            "<pre><code>fn x() {\n    1\n}\n</></>"
        );
        assert_eq!(shape("<code>a\n  b</code> c\n d"), "<code>a\n  b</> c d");
        // The parser drops the line break that opens a `pre`.
        assert_eq!(shape("<pre>\nx\n</pre>"), "<pre>x\n</>");
    }

    #[test]
    fn comments_and_doctypes_write_nothing() {
        assert_eq!(shape("a<!-- note -->b"), "ab");
    }

    #[test]
    fn a_matrix_link_survives_as_a_matrix_link() {
        let input = tokens(r#"<a href="https://matrix.to/#/%23room:example.org">room</a>"#);
        let rich = sanitize(&input, Limits::standard(), theme());
        assert!(rich.tokens().iter().any(|token| matches!(
            token,
            RichToken::Open {
                kind: Kind::MatrixLink { .. },
                ..
            }
        )));
    }

    /// Parse, write out, sanitize and drop a message nested ten thousand
    /// levels deep. A stack overflow aborts the process rather than failing
    /// the test, so this test passing is the evidence.
    #[test]
    fn deep_nesting_costs_no_stack() {
        let depth = 10_000;
        let html = format!("{}x{}", "<div>".repeat(depth), "</div>".repeat(depth));
        assert_eq!(kept_text(&html), "x");
        let html = format!("{}x", "<b>".repeat(depth));
        assert_eq!(kept_text(&html), "x");
    }
}
