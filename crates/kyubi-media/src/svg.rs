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
//! [`MOST_GROWTH`] bounds what its entities can become, [`MOST_STEPS`] the work
//! of its selectors, and [`MOST_WRITTEN`] what is written. Nothing recurses.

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

/// The most bytes of an SVG that are read (D1375).
const MOST_BYTES: usize = 8 << 20;
/// The most bytes that are written of one. A style sheet's rules can be
/// written many times over.
const MOST_WRITTEN: usize = 16 << 20;
/// The most bytes that the entities of a document type may become.
const MOST_GROWTH: usize = 64 << 20;
/// The most elements that the selectors of a file's style sheets may look at.
const MOST_STEPS: u64 = 20_000_000;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Whether `bytes` are an SVG: well-formed XML whose root is `svg`, in SVG's
/// namespace or in none. One that is too large to read, or whose entities are,
/// counts by its root's name alone, so that it isn't taken for a plain text.
pub(crate) fn is_svg(bytes: &[u8]) -> bool {
    if !begins_as_svg(bytes) {
        return false;
    }
    match source(bytes) {
        Source::Text(text) => parsed(text).is_some_and(|doc| is_ours(doc.root_element())),
        Source::TooLarge => true,
        Source::NotText => false,
    }
}

/// A file without what its drawing doesn't need, and the kinds of what was left
/// out, each once.
pub(crate) struct Cleaned {
    /// The new file.
    pub bytes: Vec<u8>,
    /// What the old one has beside it.
    pub kinds: Vec<FindingKind>,
}

/// Writes `bytes` again with only what the core keeps. `None` where it is no
/// SVG, or one that asks for more than this module's bounds.
pub(crate) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let Source::Text(text) = source(bytes) else {
        return None;
    };
    let doc = parsed(text)?;
    if !is_ours(doc.root_element()) {
        return None;
    }
    let mut kinds = Kinds::default();
    if has_document_type(text) {
        kinds.add(FindingKind::Embedded);
    }
    let sheets = sheets(&doc, &mut kinds);
    let steps = Cell::new(0);
    let items = kept(&doc, &sheets, &steps, &mut kinds)?;
    let bytes = written(&items, &mut kinds)?;
    Some(Cleaned {
        bytes,
        kinds: kinds.0,
    })
}

enum Source<'a> {
    Text(&'a str),
    TooLarge,
    NotText,
}

fn source(bytes: &[u8]) -> Source<'_> {
    if bytes.len() > MOST_BYTES {
        return Source::TooLarge;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) if growth(text) > MOST_GROWTH => Source::TooLarge,
        Ok(text) => Source::Text(text),
        Err(_) => Source::NotText,
    }
}

/// The most that the entities a text declares can become. `roxmltree` follows
/// at most 255 references from one that stands in the text, each to at most all
/// of the declarations.
fn growth(text: &str) -> usize {
    let Some(declared) = text
        .rfind("<!ENTITY")
        .and_then(|last| text.get(last..)?.find('>').map(|end| last + end))
        .and_then(|end| text.get(text.find("<!ENTITY")?..end))
    else {
        return 0;
    };
    let each = if declared.contains('&') { 255 } else { 1 };
    text.matches('&')
        .count()
        .saturating_mul(each)
        .saturating_mul(declared.len())
}

fn parsed(text: &str) -> Option<Document<'_>> {
    // Illustrator writes a document type with entities.
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).ok()
}

/// Whether the first element's name is `svg`, by reading no further than that.
fn begins_as_svg(bytes: &[u8]) -> bool {
    let mut rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    loop {
        rest = rest.trim_ascii_start();
        let Some(tag) = rest.strip_prefix(b"<") else {
            return false;
        };
        let end: &[u8] = if tag.starts_with(b"?") {
            b"?>"
        } else if tag.starts_with(b"!--") {
            b"-->"
        } else if tag.starts_with(b"!DOCTYPE") {
            // With declarations it ends at `]>`, where there is space between
            // the two at times.
            let bracket = tag.iter().position(|b| *b == b'[');
            let close = tag.iter().position(|b| *b == b'>');
            if bracket < close && bracket.is_some() {
                let Some(at) = tag.iter().position(|b| *b == b']') else {
                    return false;
                };
                rest = tag.get(at + 1..).unwrap_or_default().trim_ascii_start();
                rest = rest.strip_prefix(b">").unwrap_or(rest);
                continue;
            }
            b">"
        } else {
            let name = tag
                .split(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
                .next()
                .unwrap_or_default();
            let local = name.rsplit(|b| *b == b':').next().unwrap_or_default();
            return local == b"svg";
        };
        let Some(at) = tag.windows(end.len()).position(|w| w == end) else {
            return false;
        };
        rest = tag.get(at + end.len()..).unwrap_or_default();
    }
}

/// Whether a text has a document type. Only comments and processing
/// instructions stand before one.
fn has_document_type(text: &str) -> bool {
    text.contains("<!DOCTYPE")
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
/// declarations that aren't whole in their sheet.
fn sheets<'a>(doc: &'a Document<'_>, kinds: &mut Kinds) -> StyleSheet<'a> {
    let mut sheet = StyleSheet::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("style")) {
        let Some(text) = node.text() else { continue };
        if node.attribute("type").is_some_and(|t| t != "text/css") {
            kinds.add(FindingKind::Embedded);
            continue;
        }
        if text.contains("/*") || text.contains('@') {
            kinds.add_value(text, FindingKind::Embedded);
        }
        let whole = declarations(text);
        // Where a part of `text` begins in it.
        let at = |part: &str| part.as_ptr().addr().wrapping_sub(text.as_ptr().addr());
        for mut rule in StyleSheet::parse(text).rules {
            rule.declarations.retain(|of| {
                let place = (at(of.name), at(of.value).wrapping_add(of.value.len()));
                let is_whole = whole.binary_search(&place).is_ok();
                if !is_whole {
                    kinds.add_value(of.value, FindingKind::Embedded);
                }
                is_whole
            });
            sheet.rules.push(rule);
        }
    }
    // As `parse_more` does after each sheet, by a sort that keeps the order too.
    sheet
        .rules
        .sort_by_cached_key(|rule| rule.selector.specificity());
    sheet
}

/// Where the declarations of a style sheet stand, each from its name to the end
/// of its value, in order, as CSS has it: strings, comments and brackets are
/// read as such, and a declaration ends at a `;`, a `}`, its `!important` or
/// the sheet's end.
///
/// `simplecss` is less exact. Of `rect{fill:red .Bob{stroke:blue}}`, where a
/// `;` is missing, it gives `red .Bob` as a value, and a selector can be the
/// name of a layer. What it gives is used only where it stands here as well
/// (D1375; verification.md §232, *Not proved*).
fn declarations(sheet: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    // Whether a declaration may begin, where the one being read began, and the
    // end of what was last read of it.
    let mut may_begin = false;
    let mut begun = None;
    let mut end = 0;
    let mut brackets = 0_usize;
    let mut quote = None;
    let mut bytes = sheet.bytes().enumerate().peekable();
    while let Some((at, byte)) = bytes.next() {
        if quote.is_none() && byte == b'/' && bytes.next_if(|next| next.1 == b'*').is_some() {
            let mut star = false;
            for (_, inside) in bytes.by_ref() {
                if star && inside == b'/' {
                    break;
                }
                star = inside == b'*';
            }
            continue;
        }
        if quote.is_none() && byte.is_ascii_whitespace() {
            continue;
        }
        if quote.is_none() && brackets == 0 {
            if matches!(byte, b';' | b'}' | b'!') {
                found.extend(begun.take().map(|begun| (begun, end)));
                may_begin = byte == b';';
                continue;
            }
            if byte == b'{' {
                begun = None;
                may_begin = true;
                continue;
            }
            // A `*` before the name is an old trick that `simplecss` passes over.
            if may_begin && byte != b'*' {
                begun = Some(at);
                may_begin = false;
            }
        }
        end = at.saturating_add(1);
        match (quote, byte) {
            (_, b'\\') => {
                if let Some((escaped, _)) = bytes.next() {
                    end = escaped.saturating_add(1);
                }
            }
            (Some(open), _) if byte == open || byte == b'\n' => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(' | b'[') => brackets = brackets.saturating_add(1),
            (None, b')' | b']') => brackets = brackets.saturating_sub(1),
            (None, _) => {}
        }
    }
    if quote.is_none() && brackets == 0 {
        found.extend(begun.map(|begun| (begun, end)));
    }
    found
}

/// An element as a selector sees it, with a count of how many were looked at:
/// one selector can try every way up from every element.
#[derive(Clone)]
struct Counted<'a, 'input, 'c> {
    node: Node<'a, 'input>,
    steps: &'c Cell<u64>,
}

impl<'a, 'input> Counted<'a, 'input, '_> {
    fn next(&self, node: Option<Node<'a, 'input>>) -> Option<Self> {
        self.steps.set(self.steps.get().saturating_add(1));
        if self.steps.get() > MOST_STEPS {
            return None;
        }
        Some(Self {
            node: node?,
            steps: self.steps,
        })
    }
}

// As usvg's own (`XmlNode` beside `resolve_css`), so that the same rules match.
impl Element for Counted<'_, '_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.next(self.node.parent_element())
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.next(self.node.prev_sibling_element())
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.node.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator<'_>) -> bool {
        self.node
            .attribute(name)
            .is_some_and(|value| operator.matches(value))
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        matches!(class, PseudoClass::FirstChild) && self.node.prev_sibling_element().is_none()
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
    for space in doc.root_element().namespaces() {
        if !matches!(space.uri(), SVG | XLINK | XML) {
            kinds.add(of_namespace(Some(space.uri())));
        }
    }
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
    let mut all: Vec<(&str, &str, bool)> = Vec::new();
    let mut add = |name, value, important: bool| {
        if !svg_property_kept(name, value) {
            kinds.add_value(value, FindingKind::Embedded);
            return;
        }
        if !important {
            all.retain(|earlier| earlier.0 != name || earlier.2);
        }
        all.push((name, value, important));
    };
    let element = Counted { node, steps };
    for rule in &sheet.rules {
        steps.set(steps.get().saturating_add(1));
        if steps.get() > MOST_STEPS {
            break;
        }
        if rule.selector.matches(&element) {
            for of in &rule.declarations {
                add(of.name, of.value, of.important);
            }
        }
    }
    for of in DeclarationTokenizer::from(own.unwrap_or_default()) {
        add(of.name, of.value, of.important);
    }
    if own.is_some_and(|own| own.contains("/*")) {
        kinds.add(FindingKind::Embedded);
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
        let inside = value.get(at..)?.split(')').next()?;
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
