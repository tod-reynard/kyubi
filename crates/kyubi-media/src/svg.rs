// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An SVG the user sends: whether a file is one, what is in it beside the
//! drawing, and the same drawing without that
//! ([D1375](../../../docs/architecture.md#decision-records)).
//!
//! The core says which elements, attributes and style properties stay
//! (`svg_element_kept`, `svg_attribute`, `svg_property_kept`; SG-1 to SG-5).
//! This module reads the XML, asks about each, and writes what stays as a new
//! file of its own: nothing is copied from the old file but names the core
//! knows, the values it keeps, and the characters inside a `text`. So comments,
//! processing instructions, the document type and everything another program
//! wrote for itself are left out by being written nowhere.
//!
//! A style sheet is not written again. Its selectors hold the names a drawing
//! program made of layers, so its declarations are written into the `style` of
//! each element they match, in the order usvg applies them, and the drawing
//! stays the same. Rules in an at-rule (`@media`, `@font-face`) go.
//!
//! The file is the user's own, or one they forward, which somebody else made.
//! So what it can make this process do is bounded: [`MOST_BYTES`] are read,
//! [`MOST_GROWTH`] bounds what its entities become, [`MOST_STEPS`] the work of
//! its attributes, namespaces and selectors, and [`MOST_WRITTEN`] what is
//! written. Nothing recurses. What the parsers would do before anything here
//! can count it is bounded from the text: this module puts in the entities
//! itself, and gives `simplecss` one rule at a time ([`xml`], [`Sheet`]).

use std::cell::Cell;
use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kyubi_core::attachment::{
    FindingKind, SvgAttribute, svg_attribute, svg_element_kept, svg_property_kept,
};
use roxmltree::{Document, Node, ParsingOptions};
use simplecss::{AttributeOperator, DeclarationTokenizer, Element, PseudoClass, StyleSheet};

use crate::decode::ImageFormat;
use crate::{inventory, process, sniff};

mod sheet;
mod xml;

use sheet::Sheet;

/// The most bytes of an SVG that are read (D1375).
const MOST_BYTES: usize = 8 << 20;
/// The most bytes that are written of one. A style sheet's rules can be
/// written many times over.
const MOST_WRITTEN: usize = 16 << 20;
/// The most bytes that the entities of a document type may become.
const MOST_GROWTH: usize = 64 << 20;
/// The most that may be asked of a file's attributes, of its namespaces, and of
/// the selectors and rules of its style sheets, each.
const MOST_STEPS: u64 = 20_000_000;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Whether `bytes` are an SVG: what begins as one does, with a root that is
/// called `svg`. It need not be well-formed. One that can't be read must not be
/// taken for a plain text, in which nothing is looked for (D1375). Only one
/// that can be, and whose root is of another namespace than SVG's, is none.
pub(crate) fn is_svg(bytes: &[u8]) -> bool {
    if !xml::begins_as_svg(bytes) {
        return false;
    }
    let read = xml::read(bytes);
    let doc = read.as_ref().and_then(|read| parsed(&read.text));
    doc.is_none_or(|doc| is_ours(doc.root_element()))
}

/// A file without what its drawing doesn't need, and the kinds of what was left
/// out, each once.
pub(crate) struct Cleaned {
    /// The new file.
    pub bytes: Vec<u8>,
    /// What the old one has beside it.
    pub kinds: Vec<FindingKind>,
    /// Whether the old one has words in HTML, which no drawing shows.
    pub missing_text: bool,
}

/// Writes `bytes` again with only what the core keeps. `None` where it is no
/// SVG, or one that asks for more than this module's bounds.
pub(crate) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let read = xml::read(bytes)?;
    let doc = parsed(&read.text)?;
    if !is_ours(doc.root_element()) {
        return None;
    }
    let mut kinds = Kinds::default();
    if read.has_document_type {
        kinds.add(FindingKind::Embedded);
    }
    for (name, space) in &read.spaces {
        match space.as_str() {
            SVG | XLINK | XML => {
                if !matches!(
                    name.as_str(),
                    "xmlns" | "xmlns:svg" | "xmlns:xlink" | "xmlns:xml"
                ) {
                    kinds.add(FindingKind::Embedded);
                }
            }
            space if is_path(space) => kinds.add(FindingKind::Person),
            space => kinds.add(of_namespace(Some(space))),
        }
    }
    let steps = Cell::new(0);
    let sheets = sheets(&doc, &steps, &mut kinds)?;
    let items = kept(&doc, &sheets, &steps, &mut kinds)?;
    let bytes = written(&items, &mut kinds)?;
    Some(Cleaned {
        bytes,
        kinds: kinds.0,
        missing_text: has_words_in_html(&doc),
    })
}

/// Whether a file has words in a `foreignObject`, which is not drawn, and
/// nothing that is drawn instead: as the decoding process says it of a file
/// that still has them.
fn has_words_in_html(doc: &Document<'_>) -> bool {
    doc.descendants()
        .filter(|node| {
            node.has_tag_name("foreignObject") || node.has_tag_name((SVG, "foreignObject"))
        })
        .filter(|node| {
            let parent = node.parent().map(|parent| parent.tag_name().name());
            parent != Some("switch")
        })
        .any(|node| {
            let inside = node.first_child();
            inside.is_some()
                && node.descendants().any(|inner| {
                    inner.is_text() && inner.text().is_some_and(|t| !t.trim().is_empty())
                })
        })
}

/// A text that [`xml::read`] gave, which has no document type any more.
fn parsed(text: &str) -> Option<Document<'_>> {
    Document::parse_with_options(text, ParsingOptions::default()).ok()
}

/// Whether an element is one of SVG: in its namespace, or in none, which usvg
/// reads as well.
fn is_svg_element(node: Node<'_, '_>) -> bool {
    node.is_element() && matches!(node.tag_name().namespace(), None | Some(SVG))
}

fn is_ours(root: Node<'_, '_>) -> bool {
    is_svg_element(root) && root.tag_name().name() == "svg"
}

/// The kinds found so far, each once.
#[derive(Default)]
struct Kinds(Vec<FindingKind>);

impl Kinds {
    fn add(&mut self, kind: FindingKind) {
        if !self.0.contains(&kind) {
            self.0.push(kind);
        }
    }

    /// A value that is left out. A path or a file's address names folders, and
    /// one of them is often the user.
    fn add_value(&mut self, value: &str, otherwise: FindingKind) {
        self.add(if is_path(value) {
            FindingKind::Person
        } else {
            otherwise
        });
    }

    /// An element that is left out, with all that is in it.
    fn add_element(&mut self, node: Node<'_, '_>) {
        for inner in node.descendants() {
            if inner.is_comment() {
                self.add_comment(inner);
            }
            if !inner.is_element() {
                continue;
            }
            self.add(match inner.tag_name().name() {
                "creator" | "contributor" | "publisher" | "rights" | "Agent" | "author" => {
                    FindingKind::Person
                }
                "date" | "CreateDate" | "ModifyDate" | "MetadataDate" => FindingKind::Time,
                "CreatorTool" | "namedview" => FindingKind::Software,
                _ if is_svg_element(inner) => FindingKind::Embedded,
                _ => of_namespace(inner.tag_name().namespace()),
            });
            for attribute in inner.attributes() {
                self.add_value(attribute.value(), FindingKind::Embedded);
            }
        }
    }

    fn add_comment(&mut self, node: Node<'_, '_>) {
        let text = node.text().unwrap_or_default().to_ascii_lowercase();
        let program = ["generator", "created with", "created using", "exported"];
        if program.iter().any(|word| text.contains(word)) {
            self.add(FindingKind::Software);
        } else {
            self.add_value(&text, FindingKind::Embedded);
        }
    }
}

/// What a name in another program's namespace says: which program it was.
fn of_namespace(uri: Option<&str>) -> FindingKind {
    const PROGRAMS: [&str; 8] = [
        "inkscape", "sodipodi", "adobe", "serif", "sketch", "figma", "corel", "boxy-svg",
    ];
    let uri = uri.unwrap_or_default().to_ascii_lowercase();
    if PROGRAMS.iter().any(|program| uri.contains(program)) {
        FindingKind::Software
    } else {
        FindingKind::Embedded
    }
}

fn is_path(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    ["file:", "/home/", "/users/", ":\\", ":/users", "\\\\"]
        .iter()
        .any(|part| value.contains(part))
}

/// The rules of every style sheet in the file, in the order usvg applies them
/// (`resolve_css` in its `src/parser/svgtree/parse.rs`, 0.49.0), without the
/// declarations that aren't whole in their sheet. `None` where they ask for too
/// much.
fn sheets<'a>(
    doc: &'a Document<'_>,
    steps: &Cell<u64>,
    kinds: &mut Kinds,
) -> Option<StyleSheet<'a>> {
    let mut all = StyleSheet::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("style")) {
        let Some(text) = node.text() else { continue };
        if node.attribute("type").is_some_and(|t| t != "text/css") {
            kinds.add(FindingKind::Embedded);
            continue;
        }
        if text.contains("/*") || text.contains('@') {
            kinds.add_value(text, FindingKind::Embedded);
        }
        let sheet = Sheet::read(text);
        for statement in &sheet.statements {
            // `simplecss` copies a rule's declarations for each selector.
            let count = |of| statement.matches(of).count() as u64 + 1;
            spend(steps, count(',').saturating_mul(count(':')))?;
            spend_on_css(steps, statement)?;
            for mut rule in StyleSheet::parse(statement).rules {
                rule.declarations.retain(|of| {
                    let is_whole = sheet.has(text, of);
                    if !is_whole {
                        kinds.add_value(of.value, FindingKind::Embedded);
                    }
                    is_whole
                });
                all.rules.push(rule);
            }
        }
    }
    // As `parse_more` does after each sheet, by a sort that keeps the order too.
    all.rules
        .sort_by_cached_key(|rule| rule.selector.specificity());
    Some(all)
}

/// Counts what `simplecss` has to do with `css`. At the end of each value it
/// counts the lines and columns from the start, for an error nobody reads.
fn spend_on_css(steps: &Cell<u64>, css: &str) -> Option<()> {
    let ends = css.matches([':', ',']).count() as u64 + 1;
    spend(steps, ends.saturating_mul(css.len() as u64) / 64)
}

/// Counts `more` steps. `None` once there were too many.
fn spend(steps: &Cell<u64>, more: u64) -> Option<()> {
    steps.set(steps.get().saturating_add(more));
    (steps.get() <= MOST_STEPS).then_some(())
}

/// An element as a selector sees it, with a count of how many were looked at:
/// one selector can try every way up from every element.
#[derive(Clone)]
struct Counted<'a, 'input, 'c> {
    node: Node<'a, 'input>,
    steps: &'c Cell<u64>,
}

impl<'a, 'input> Counted<'a, 'input, '_> {
    /// The first element that `step` leads to, with each node on the way
    /// counted.
    fn lead(&self, step: impl Fn(Node<'a, 'input>) -> Option<Node<'a, 'input>>) -> Option<Self> {
        let mut node = self.node;
        loop {
            spend(self.steps, 1)?;
            node = step(node)?;
            if node.is_element() {
                return Some(Self {
                    node,
                    steps: self.steps,
                });
            }
        }
    }
}

// As usvg's own (`XmlNode` beside `resolve_css`), so that the same rules match.
impl Element for Counted<'_, '_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.lead(|node| node.parent())
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.lead(|node| node.prev_sibling())
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.node.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator<'_>) -> bool {
        let value = self.node.attribute(name);
        // Looking at a few names, or at a short value, is no work to speak of.
        let looked_at = self.node.attributes().len() / 16 + value.map_or(0, str::len) / 64;
        spend(self.steps, looked_at as u64).is_some()
            && value.is_some_and(|value| operator.matches(value))
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        matches!(class, PseudoClass::FirstChild) && self.prev_sibling_element().is_none()
    }
}

/// What is written, in the file's order, each with how deep it stands.
struct Item {
    depth: usize,
    what: What,
}

enum What {
    Element {
        name: String,
        /// The attributes but for `id`, by the names they are written with.
        attributes: Vec<(&'static str, String, String)>,
        id: Option<String>,
    },
    Text(String),
}

fn kept(
    doc: &Document<'_>,
    sheet: &StyleSheet<'_>,
    steps: &Cell<u64>,
    kinds: &mut Kinds,
) -> Option<Vec<Item>> {
    let mut items = Vec::new();
    let mut written = 0_usize;
    // Every node still to be read, the next one last: a node, its depth, and
    // whether it stands inside a `text`.
    let mut open: Vec<(Node<'_, '_>, usize, bool)> =
        doc.root().children().map(|node| (node, 0, false)).collect();
    open.reverse();
    while let Some((node, depth, in_text)) = open.pop() {
        if node.is_comment() {
            kinds.add_comment(node);
        } else if node.is_pi() {
            kinds.add(FindingKind::Embedded);
        } else if node.is_text() {
            let text = node.text().unwrap_or_default();
            if in_text {
                written = written.saturating_add(text.len());
                items.push(Item {
                    depth,
                    what: What::Text(text.to_owned()),
                });
            } else if !text.trim().is_empty() {
                kinds.add(FindingKind::Embedded);
            }
        } else if node.is_element() {
            let name = node.tag_name().name();
            if !is_svg_element(node) || !svg_element_kept(name) {
                // A `style` too: its rules are written where they apply.
                kinds.add_element(node);
                continue;
            }
            let what = element(node, sheet, steps, kinds);
            if let What::Element { attributes, .. } = &what {
                let sizes = attributes.iter().map(|(_, _, value)| value.len());
                written = sizes.fold(written, usize::saturating_add);
            }
            if written > MOST_WRITTEN || steps.get() > MOST_STEPS {
                return None;
            }
            items.push(Item { depth, what });
            let inside = in_text || name == "text";
            let first = open.len();
            open.extend(node.children().map(|child| (child, depth + 1, inside)));
            open.get_mut(first..)?.reverse();
        }
    }
    Some(items)
}

fn element(
    node: Node<'_, '_>,
    sheet: &StyleSheet<'_>,
    steps: &Cell<u64>,
    kinds: &mut Kinds,
) -> What {
    let element = node.tag_name().name();
    let mut attributes = Vec::new();
    let mut id = None;
    let mut own_style = None;
    for attribute in node.attributes() {
        let value = attribute.value();
        let prefix = match (attribute.namespace(), attribute.name()) {
            (None, _) => "",
            (Some(XLINK), "href") => "xlink:",
            (Some(XML), "space") => "xml:",
            (space, _) => {
                kinds.add_value(value, of_namespace(space));
                continue;
            }
        };
        let name = attribute.name();
        if name == "id" {
            // Whether something refers to it is known once all is read.
            id = Some(value.to_owned());
            continue;
        }
        match svg_attribute(element, name, value, false) {
            SvgAttribute::Keep => attributes.push((prefix, name.to_owned(), value.to_owned())),
            SvgAttribute::Drop => kinds.add_value(value, FindingKind::Embedded),
            SvgAttribute::Empty => {
                if !value.is_empty() {
                    kinds.add_value(value, FindingKind::Embedded);
                }
                attributes.push((prefix, name.to_owned(), String::new()));
            }
            SvgAttribute::Declarations => own_style = Some(value),
            SvgAttribute::Picture => match picture(value, kinds) {
                Some(address) => attributes.push((prefix, name.to_owned(), address)),
                None => kinds.add(FindingKind::Embedded),
            },
        }
    }
    let style = style(node, sheet, own_style, steps, kinds);
    if !style.is_empty() {
        attributes.push(("", "style".to_owned(), style));
    }
    What::Element {
        name: element.to_owned(),
        attributes,
        id,
    }
}

/// The declarations that hold for an element, those of the sheets first, as
/// usvg applies them. An earlier one of the same property is left out where a
/// later one replaces it.
fn style(
    node: Node<'_, '_>,
    sheet: &StyleSheet<'_>,
    own: Option<&str>,
    steps: &Cell<u64>,
    kinds: &mut Kinds,
) -> String {
    // Each name once, but for what `inherit` may leave as it was.
    let mut all: Vec<(&str, &str, bool)> = Vec::new();
    let mut add = |name, value, important: bool| {
        spend(steps, all.len() as u64 + 1)?;
        if !svg_property_kept(name, value) {
            kinds.add_value(value, FindingKind::Embedded);
            return Some(());
        }
        // What is `!important` stands against everything after it. usvg passes
        // over an `inherit` that has nothing to inherit.
        let stands =
            |earlier: &(&str, &str, bool)| earlier.0 == name && earlier.2 && earlier.1 != "inherit";
        if all.iter().any(stands) {
            kinds.add_value(value, FindingKind::Embedded);
            return Some(());
        }
        if value != "inherit" {
            all.retain(|earlier| {
                let stays = earlier.0 != name || (earlier.2 && !important);
                if !stays {
                    kinds.add_value(earlier.1, FindingKind::Embedded);
                }
                stays
            });
        }
        all.push((name, value, important));
        Some(())
    };
    let element = Counted { node, steps };
    for rule in &sheet.rules {
        if spend(steps, 1).is_none() {
            break;
        }
        if rule.selector.matches(&element)
            && rule
                .declarations
                .iter()
                .try_for_each(|of| add(of.name, of.value, of.important))
                .is_none()
        {
            break;
        }
    }
    let own = own.unwrap_or_default();
    // Too much is left out here, and the whole file by the caller.
    let own = spend_on_css(steps, own).map_or("", |()| own);
    let mut end = 0;
    for of in DeclarationTokenizer::from(own) {
        end = sheet::place(own, of.value) + of.value.len();
        if add(of.name, of.value, of.important).is_none() {
            break;
        }
    }
    // What `simplecss` read nothing from, which ends its reading.
    let rest = own.get(end..).unwrap_or_default().trim_start();
    let rest = rest.strip_prefix('!').map_or(rest, |rest| {
        let rest = rest.trim_start();
        rest.strip_prefix("important").unwrap_or(rest)
    });
    let rest = rest.trim_matches(|c: char| c == ';' || c.is_ascii_whitespace());
    if own.contains("/*") || !rest.is_empty() {
        kinds.add_value(rest, FindingKind::Embedded);
    }
    let mut style = String::new();
    for (name, value, important) in all {
        let end = if important { " !important" } else { "" };
        let separator = if style.is_empty() { "" } else { ";" };
        for part in [separator, name, ":", value, end] {
            style.push_str(part);
        }
    }
    style
}

/// An embedded picture, cleaned as a file of its own by what its bytes are.
fn picture(address: &str, kinds: &mut Kinds) -> Option<String> {
    let (head, body) = address.split_once(',')?;
    if !head.to_ascii_lowercase().ends_with(";base64") {
        return None;
    }
    let body: Vec<u8> = body
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let bytes = STANDARD.decode(body).ok()?;
    if head.split(';').count() > 2 {
        // A name, say, which some programs write there.
        kinds.add_value(head, FindingKind::Embedded);
    }
    let mime = sniff(&bytes).mime;
    let format = ImageFormat::of(mime)?;
    for finding in inventory::image(format, &bytes).findings {
        kinds.add(finding.kind);
    }
    let clean = process::strip_image(format, &bytes).ok()?;
    let left = inventory::image(format, &clean);
    if !left.parse_ok || !left.findings.is_empty() {
        return None;
    }
    Some(format!(
        "data:{};base64,{}",
        crate::mime_type(mime),
        STANDARD.encode(clean)
    ))
}

/// The names in `value` that `url(#name)` points at.
fn pointed_at(value: &str) -> impl Iterator<Item = &str> {
    let small = value.to_ascii_lowercase();
    let places: Vec<usize> = small.match_indices("url(").map(|(at, _)| at + 4).collect();
    places.into_iter().filter_map(move |at| {
        // No further than the next one, so that each character is read once.
        let inside = value.get(at..)?.split([')', '(']).next()?;
        let inside = inside.trim().trim_matches(['"', '\'']).trim();
        inside.strip_prefix('#')
    })
}

/// The file made of what is kept.
fn written(items: &[Item], kinds: &mut Kinds) -> Option<Vec<u8>> {
    let mut referred: HashSet<&str> = HashSet::new();
    let mut linked = false;
    for item in items {
        if let What::Element { attributes, .. } = &item.what {
            for (prefix, name, value) in attributes {
                linked |= *prefix == "xlink:";
                if name == "href" {
                    referred.extend(value.strip_prefix('#'));
                } else {
                    referred.extend(pointed_at(value));
                }
            }
        }
    }
    let mut out = String::new();
    let mut open: Vec<&str> = Vec::new();
    for (place, item) in items.iter().enumerate() {
        while open.len() > item.depth {
            close(&mut out, open.pop()?);
        }
        match &item.what {
            What::Text(text) => escape(&mut out, text, false),
            What::Element {
                name,
                attributes,
                id,
            } => {
                out.push('<');
                out.push_str(name);
                if place == 0 {
                    attribute(&mut out, "", "xmlns", SVG);
                    if linked {
                        attribute(&mut out, "xmlns:", "xlink", XLINK);
                    }
                }
                if let Some(id) = id {
                    match svg_attribute(name, "id", id, referred.contains(id.as_str())) {
                        SvgAttribute::Keep => attribute(&mut out, "", "id", id),
                        _ => kinds.add_value(id, FindingKind::Embedded),
                    }
                }
                for (prefix, name, value) in attributes {
                    attribute(&mut out, prefix, name, value);
                }
                if items
                    .get(place + 1)
                    .is_some_and(|next| next.depth > item.depth)
                {
                    out.push('>');
                    open.push(name);
                } else {
                    out.push_str("/>");
                }
            }
        }
        if out.len() > MOST_WRITTEN {
            return None;
        }
    }
    while let Some(name) = open.pop() {
        close(&mut out, name);
    }
    Some(out.into_bytes())
}

fn close(out: &mut String, name: &str) {
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

fn attribute(out: &mut String, prefix: &str, name: &str, value: &str) {
    out.push(' ');
    out.push_str(prefix);
    out.push_str(name);
    out.push_str("=\"");
    escape(out, value, true);
    out.push('"');
}

/// Writes characters as XML reads them back. A tab or a line's end in an
/// attribute would come back as a space.
fn escape(out: &mut String, text: &str, in_attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if in_attribute => out.push_str("&quot;"),
            '\t' if in_attribute => out.push_str("&#9;"),
            '\n' if in_attribute => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}
