// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colours of an SVG that are the reader's (D933).
//!
//! CSS has names for colours that whoever shows a page fills in: `CanvasText`,
//! `light-dark(..)`, a style sheet's `prefers-color-scheme`. resvg knows none
//! of them but `currentColor`. So before it reads the file, [`fill`] writes
//! the theme's own colours in their place, in the attributes and the style
//! sheets that hold colours and nowhere else.
//!
//! The file is hostile. All of this is one pass over it, a nested value is
//! read to a fixed depth, and whatever is not understood stays as it is.

#![expect(
    clippy::string_slice,
    reason = "every place is one before or behind a byte of ASCII, or the end; and a panic refuses the file"
)]

use std::ops::Range;

use resvg::usvg::roxmltree::{Document, Node};

/// A colour without transparency: red, green, blue.
pub type Rgb = [u8; 3];

/// The reader's theme, as a drawing can name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    /// Whether the theme is a dark one.
    pub dark: bool,
    /// Text: `currentColor` and `CanvasText`.
    pub text: Rgb,
    /// What text stands on: `Canvas`.
    pub canvas: Rgb,
    /// Text that matters less: `GrayText`.
    pub gray_text: Rgb,
    /// A link: `LinkText`.
    pub link: Rgb,
    /// The theme's own colour: `AccentColor`.
    pub accent: Rgb,
    /// Text on it: `AccentColorText`.
    pub accent_text: Rgb,
    /// A button or a box: `ButtonFace`.
    pub button: Rgb,
    /// The line around it: `ButtonBorder`.
    pub border: Rgb,
    /// The ground of marked text: `Mark`.
    pub mark: Rgb,
}

impl Palette {
    /// Black on white, as a drawing for paper has it.
    pub const PAPER: Self = Self {
        dark: false,
        text: [0; 3],
        canvas: [255; 3],
        gray_text: [109; 3],
        link: [0, 0, 238],
        accent: [0, 95, 204],
        accent_text: [255; 3],
        button: [239; 3],
        border: [118; 3],
        mark: [255, 255, 0],
    };

    /// The colour of one of CSS's system names, in any case.
    fn named(&self, name: &str) -> Option<Rgb> {
        let is = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
        Some(match () {
            () if is(&["CanvasText", "ButtonText", "FieldText", "MarkText"]) => self.text,
            () if is(&["Canvas", "Field"]) => self.canvas,
            () if is(&["GrayText"]) => self.gray_text,
            () if is(&["LinkText", "ActiveText", "VisitedText"]) => self.link,
            () if is(&["AccentColor", "Highlight", "SelectedItem"]) => self.accent,
            () if is(&["AccentColorText", "HighlightText", "SelectedItemText"]) => self.accent_text,
            () if is(&["ButtonFace"]) => self.button,
            () if is(&["ButtonBorder"]) => self.border,
            () if is(&["Mark"]) => self.mark,
            () => return None,
        })
    }
}

/// What came of a file.
pub(crate) struct Filled {
    /// The file with the theme's colours in it, or `None` where it is as it
    /// was.
    pub text: Option<String>,
    /// Whether it uses any name that the theme fills in.
    pub follows_theme: bool,
    /// Whether it has text that is not drawn: HTML in a `foreignObject` with
    /// nothing else offered in its place.
    pub missing_text: bool,
    /// The colour of the ground that the file asks for behind all of it, as it
    /// is written.
    pub ground: Option<String>,
}

/// The attributes and properties that hold a colour.
const COLOURS: [&str; 6] = [
    "fill",
    "stroke",
    "color",
    "stop-color",
    "flood-color",
    "lighting-color",
];

/// How deep functions may stand in each other in a value. What is deeper stays
/// as it is, and is no colour then.
const DEPTH: u32 = 16;

/// Writes the colours of `palette` where the file names one. `text` is the file
/// that `file` was read from.
pub(crate) fn fill(text: &str, file: &Document<'_>, palette: &Palette) -> Filled {
    let mut filler = Filler {
        palette,
        names: 0,
        current: false,
        own_text: false,
    };
    let root = file.root_element();
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut missing_text = false;
    let mut ground = None;
    // HTML is not drawn, and says nothing of the colours.
    let mut html_until = 0;
    for node in file.descendants().filter(Node::is_element) {
        if node.range().start < html_until {
            continue;
        }
        if node.tag_name().name() == "foreignObject" {
            html_until = node.range().end;
            // In a `switch` the next that can be drawn is drawn for it.
            let instead = node.parent().is_some_and(|p| p.has_tag_name("switch"));
            missing_text |= !instead && node.descendants().any(says_something);
            continue;
        }
        for attribute in node.attributes().filter(|a| a.namespace().is_none()) {
            let place = attribute.range_value();
            let style = attribute.name() == "style";
            let holds_colour = COLOURS.contains(&attribute.name());
            let Some(value) = (style || holds_colour)
                .then(|| text.get(place.clone()))
                .flatten()
            else {
                continue;
            };
            let filled = if style {
                filler.declarations(value)
            } else {
                filler.value_of(attribute.name(), value)
            };
            if style && node == root {
                ground = ground_of(value).map(|written| filler.colour(&written));
            }
            if filled != value {
                edits.push((place, filled));
            }
        }
        if node.tag_name().name() == "style"
            && let Some((place, sheet)) = inside(text, &node)
        {
            let filled = filler.sheet(sheet);
            if filled != sheet {
                edits.push((place, filled));
            }
        }
    }
    let follows_theme = filler.names > 0 || filler.current && !filler.own_text;
    if follows_theme
        && filler.current
        && !root.has_attribute("color")
        && let Some(after) = after_name(text, &root)
    {
        edits.push((after..after, format!(" color=\"{}\"", hex(palette.text))));
    }
    Filled {
        text: (!edits.is_empty()).then(|| with(text, edits)),
        follows_theme,
        missing_text,
        ground,
    }
}

/// Whether a node is text that is more than white space.
fn says_something(node: Node<'_, '_>) -> bool {
    node.is_text() && node.text().is_some_and(|text| !text.trim().is_empty())
}

/// `text` with every edit made. Places that an entity of the file has twice are
/// edited once.
fn with(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(place, _)| (place.start, place.end));
    let mut out = String::with_capacity(text.len() * 2);
    let mut at = 0;
    for (place, new) in edits {
        if let Some(before) = text.get(at..place.start) {
            out.push_str(before);
            out.push_str(&new);
            at = place.end;
        }
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

/// What stands between an element's tags, and where.
fn inside<'a>(text: &'a str, element: &Node<'_, '_>) -> Option<(Range<usize>, &'a str)> {
    let all = element.range();
    let last = element.attributes().map(|a| a.range().end).max();
    let from = last.unwrap_or(all.start);
    let start = from + text.get(from..all.end)?.find('>')? + 1;
    let end = start + text.get(start..all.end)?.rfind("</")?;
    Some((start..end, text.get(start..end)?))
}

/// The place after the name in an element's first tag.
fn after_name(text: &str, element: &Node<'_, '_>) -> Option<usize> {
    let all = element.range();
    let tag = text.get(all.clone())?;
    let ends = |c: char| c.is_ascii_whitespace() || c == '/' || c == '>';
    Some(all.start + tag.find(ends)?)
}

/// The ground that a style asks for, if it is no more than a colour.
fn ground_of(style: &str) -> Option<String> {
    let mut ground = None;
    for declaration in split(style) {
        if let Some((name, value)) = declaration.split_once(':')
            && ["background", "background-color"]
                .iter()
                .any(|known| name.trim().eq_ignore_ascii_case(known))
        {
            let plain = |c: char| c.is_ascii_alphanumeric() || "#(),.%- ".contains(c);
            let value = value.trim();
            ground = value.chars().all(plain).then(|| value.to_owned());
        }
    }
    ground
}

fn hex([red, green, blue]: Rgb) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Reads values and style sheets, and remembers what they used.
struct Filler<'a> {
    palette: &'a Palette,
    /// How many names of the theme were met.
    names: usize,
    /// Whether `currentColor` was.
    current: bool,
    /// Whether the file gives `color` a value of its own, which is what
    /// `currentColor` is then.
    own_text: bool,
}

impl Filler<'_> {
    /// A style sheet. A block that counts for one kind of theme is opened up
    /// for that and dropped for the other.
    fn sheet(&mut self, css: &str) -> String {
        let mut out = String::with_capacity(css.len());
        let mut opened = 0_usize;
        let mut at = 0;
        while let Some(rest) = css.get(at..).filter(|rest| !rest.is_empty()) {
            let head = until(rest, |byte| matches!(byte, b'{' | b'}' | b';'));
            let (before, stop) = (&rest[..head], rest.as_bytes().get(head));
            let rule = after_comments(before);
            let (quiet, _) = before.split_at(before.len() - rule.len());
            at += head + usize::from(stop.is_some());
            match stop {
                Some(b'{') if rule.starts_with('@') => {
                    let inner = css.get(at..).unwrap_or_default();
                    let block = block(inner);
                    match self.counts(rule) {
                        Some(true) => {
                            out.push_str(quiet);
                            opened += 1;
                            continue;
                        }
                        Some(false) => out.push_str(quiet),
                        None => {
                            out.push_str(before);
                            out.push('{');
                            out.push_str(&inner[..block]);
                        }
                    }
                    at += block;
                }
                Some(b'{') => {
                    let inner = css.get(at..).unwrap_or_default();
                    let body = until(inner, |byte| byte == b'}');
                    out.push_str(before);
                    out.push('{');
                    out.push_str(&self.declarations(&inner[..body]));
                    at += body;
                    if inner.len() > body {
                        out.push('}');
                        at += 1;
                    }
                }
                Some(b'}') if opened > 0 => {
                    opened -= 1;
                    out.push_str(before);
                }
                _ => {
                    out.push_str(before);
                    out.extend(stop.map(|&byte| char::from(byte)));
                }
            }
        }
        out
    }

    /// Whether a rule for the reader's kind of theme counts for this one.
    /// `None` for every rule about anything else.
    fn counts(&mut self, rule: &str) -> Option<bool> {
        let rule = rule.to_ascii_lowercase();
        let asks = rule.strip_prefix("@media")?;
        let mut kinds = asks.split(',').map(|query| {
            let mut fits = true;
            let mut names_one = false;
            for part in query.split(" and ") {
                let part: String = part.split_whitespace().collect();
                match part.as_str() {
                    "(prefers-color-scheme:dark)" => {
                        fits &= self.palette.dark;
                        names_one = true;
                    }
                    "(prefers-color-scheme:light)" => {
                        fits &= !self.palette.dark;
                        names_one = true;
                    }
                    "screen" | "all" | "onlyscreen" => {}
                    _ => return None,
                }
            }
            names_one.then_some(fits)
        });
        let counts = kinds.try_fold(false, |any, fits| fits.map(|fits| any || fits))?;
        self.names += 1;
        Some(counts)
    }

    /// The declarations of a rule or of a `style` attribute.
    fn declarations(&mut self, style: &str) -> String {
        let mut out = String::with_capacity(style.len());
        for (nth, declaration) in split(style).enumerate() {
            if nth > 0 {
                out.push(';');
            }
            match declaration.split_once(':') {
                Some((name, value)) => {
                    let property = after_comments(name).trim_end().to_ascii_lowercase();
                    out.push_str(name);
                    out.push(':');
                    out.push_str(&self.value_of(&property, value));
                }
                None => out.push_str(declaration),
            }
        }
        out
    }

    /// The value of a property or an attribute, filled in if it holds a colour.
    fn value_of(&mut self, property: &str, value: &str) -> String {
        if !COLOURS.contains(&property) {
            return value.to_owned();
        }
        let names = self.names;
        let filled = self.colour(value);
        let same = ["inherit", "currentcolor"]
            .iter()
            .any(|word| value.trim().eq_ignore_ascii_case(word));
        self.own_text |= property == "color" && self.names == names && !same;
        filled
    }

    /// `value`, which holds a colour, with the theme's in the place of its names.
    fn colour(&mut self, value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        let mut at = 0;
        while at < value.len() {
            at = self.part(value, at, &mut out, 0);
            // A comma or a bracket that belongs to nothing.
            if let Some(&byte) = value.as_bytes().get(at) {
                out.push(char::from(byte));
                at += 1;
            }
        }
        out
    }

    /// Copies `value` from `at` up to a comma or a closing bracket of whatever
    /// it stands in, and says where that is.
    fn part(&mut self, value: &str, mut at: usize, out: &mut String, depth: u32) -> usize {
        while let Some(rest) = value.get(at..).filter(|rest| !rest.is_empty()) {
            let first = rest.as_bytes()[0];
            if matches!(first, b',' | b')') {
                return at;
            }
            // A `#` begins a colour in digits, which is no name.
            let word = usize::from(first == b'#') + word(&rest[usize::from(first == b'#')..]);
            if let Some(quiet) = quiet(rest) {
                out.push_str(&rest[..quiet]);
                at += quiet;
            } else if word == 0 {
                // One character of ASCII: all others belong to words.
                out.push(char::from(first));
                at += 1;
            } else if rest.as_bytes().get(word) == Some(&b'(') {
                at = self.function(value, at, word, out, depth);
            } else {
                self.word(&rest[..word], out);
                at += word;
            }
        }
        value.len()
    }

    /// A function of a value whose name has `name` bytes from `at`.
    fn function(
        &mut self,
        value: &str,
        at: usize,
        name: usize,
        out: &mut String,
        depth: u32,
    ) -> usize {
        let function = &value[at..at + name];
        let is = |known: &str| function.eq_ignore_ascii_case(known);
        if depth >= DEPTH || is("url") {
            let end = until(&value[at..], |byte| byte == b')');
            out.push_str(&value[at..at + end]);
            let closes = usize::from(at + end < value.len());
            out.push_str(&value[at + end..at + end + closes]);
            return at + end + closes;
        }
        let mut parts = Vec::new();
        let mut at = at + name + 1;
        loop {
            let mut part = String::new();
            at = self.part(value, at, &mut part, depth + 1);
            parts.push(part);
            let stop = value.as_bytes().get(at);
            at += usize::from(stop.is_some());
            if stop != Some(&b',') {
                break;
            }
        }
        match parts.as_slice() {
            [light, dark] if is("light-dark") => {
                self.names += 1;
                let theirs = if self.palette.dark { dark } else { light };
                out.push_str(theirs.trim());
            }
            [_, other @ ..] if is("var") && !other.is_empty() => {
                out.push_str(other.join(",").trim());
            }
            _ => {
                out.push_str(function);
                out.push('(');
                out.push_str(&parts.join(","));
                out.push(')');
            }
        }
        at
    }

    fn word(&mut self, word: &str, out: &mut String) {
        if let Some(colour) = self.palette.named(word) {
            self.names += 1;
            out.push_str(&hex(colour));
        } else {
            self.current |= word.eq_ignore_ascii_case("currentcolor");
            out.push_str(word);
        }
    }
}

/// How many bytes of a word `text` begins with.
fn word(text: &str) -> usize {
    text.bytes()
        .take_while(|&byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') || byte >= 128
        })
        .count()
}

/// How long the comment or the string is that `text` begins with. A string ends
/// at the latest with its line.
fn quiet(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if let Some(comment) = text.strip_prefix("/*") {
        return Some(comment.find("*/").map_or(text.len(), |end| end + 4));
    }
    let quote = *bytes
        .first()
        .filter(|&&byte| matches!(byte, b'"' | b'\''))?;
    let ends = |&byte: &u8| byte == quote || byte == b'\n';
    let end = bytes[1..].iter().position(ends);
    Some(end.map_or(text.len(), |end| end + 2))
}

/// How much of `text` stands before the first byte that `stops`, which is ASCII,
/// outside comments, strings and brackets.
fn until(text: &str, stops: impl Fn(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut open = 0_u32;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if matches!(byte, b'"' | b'\'' | b'/')
            && let Some(quiet) = quiet(&text[at..])
        {
            at += quiet;
            continue;
        }
        match byte {
            b'(' => open += 1,
            b')' if open > 1 => open -= 1,
            b')' if open == 1 && !stops(b')') => open = 0,
            _ if open <= u32::from(stops(b')')) && stops(byte) => return at,
            // A brace ends whatever was left open.
            b'{' | b'}' if stops(byte) => return at,
            _ => {}
        }
        at += 1;
    }
    text.len()
}

/// How much of `text` is a block that was opened before it, its closing brace
/// included.
fn block(text: &str) -> usize {
    let mut open = 1_u32;
    let mut at = 0;
    while open > 0 && at < text.len() {
        at += until(&text[at..], |byte| matches!(byte, b'{' | b'}'));
        match text.as_bytes().get(at) {
            Some(b'{') => open += 1,
            Some(_) => open -= 1,
            None => break,
        }
        at += 1;
    }
    at
}

/// The declarations of a style, without the semicolons between them.
fn split(style: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(style);
    std::iter::from_fn(move || {
        let text = rest?;
        let end = until(text, |byte| byte == b';');
        rest = text.get(end + 1..);
        Some(&text[..end])
    })
}

/// `text` without what it begins with that says nothing: white space, comments
/// and the marks around characters that XML is not to read.
fn after_comments(text: &str) -> &str {
    let mut text = text.trim_start();
    loop {
        let length = if text.starts_with("/*") {
            quiet(text).unwrap_or(text.len())
        } else if text.starts_with("<![CDATA[") {
            "<![CDATA[".len()
        } else if text.starts_with("]]>") {
            "]]>".len()
        } else {
            return text;
        };
        text = text[length..].trim_start();
    }
}
