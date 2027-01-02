// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of what an SVG the user sends keeps (component 232 of
//! verification.md, SG-1 to SG-6, and what the same change added to AT-1, AT-9,
//! AT-32, AT-68 and WR-6), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role (D77), from D1375 and the prose of section
//! 232, without reading the specification functions, the contracts or the
//! bodies. The names are read from the source of the usvg that `Cargo.lock`
//! names, so a new version that reads others fails here. The values are judged
//! twice: by the words of SG-4, and by [`addresses`], a reader of CSS after
//! [CSS Syntax Level 3](https://www.w3.org/TR/css-syntax-3/). The whole step is
//! tested in `svg_seeds.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use kyubi_core::attachment::{
    Action, ActionFacts, Encoding, Finding, FindingKind, Inventory, MimeKey, SVG_ATTRIBUTES,
    SVG_ELEMENTS, SVG_PRESENTATION, SVG_STYLE_ONLY, Sniffed, Stem, SvgAttribute, Unstrippable,
    attachment_action, encoded_as, image_encoding, kept_name, neutral_name, saved_name,
    svg_attribute, svg_element_kept, svg_picture_side, svg_property_kept,
};
use proptest::prelude::*;
use proptest::sample::select;

// The names, from usvg's source.

/// The folder with the source of `name` at the version in `Cargo.lock`.
fn locked_source(name: &str) -> PathBuf {
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let lock = std::fs::read_to_string(lock).expect("the lockfile");
    let versions: Vec<&str> = lock
        .split("[[package]]")
        .filter(|package| package.lines().any(|l| l == format!("name = \"{name}\"")))
        .filter_map(|package| {
            let line = package.lines().find_map(|l| l.strip_prefix("version = "))?;
            Some(line.trim_matches('"'))
        })
        .collect();
    assert_eq!(versions.len(), 1, "one {name} is locked: {versions:?}");
    let version = versions[0];
    let cargo = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
        .expect("cargo's folder");
    let folder = format!("{name}-{version}");
    std::fs::read_dir(cargo.join("registry/src"))
        .expect("the registry's sources")
        .filter_map(Result::ok)
        .map(|registry| registry.path().join(&folder).join("src"))
        .find(|source| source.is_dir())
        .expect("the locked source is unpacked; if not, run `cargo fetch --locked`")
}

/// Every Rust file below `folder`, with its text.
fn rust_files(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("a folder of sources") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                files.push((path, text));
            }
        }
    }
    files
}

/// The variants of `of` that `text` names: `Fill` for `AId::Fill`.
fn variants(text: &str, of: &str) -> BTreeSet<String> {
    text.split(&format!("{of}::"))
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect::<String>()
        })
        .collect()
}

/// The pairs of a name and its variant in the table of `names.rs`.
fn table(names: &str, of: &str) -> Vec<(String, String)> {
    let between = format!("\", {of}::");
    names
        .lines()
        .filter_map(|line| {
            let (name, variant) = line.trim().strip_prefix("(\"")?.split_once(&between)?;
            Some((name.to_owned(), variant.strip_suffix("),")?.to_owned()))
        })
        .collect()
}

/// `text` without what it only writes to a log.
fn without_logs(text: &str) -> String {
    let mut parts = text.split("log::warn!(");
    let mut left = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        left.push_str(part.split_once(");").map_or("", |(_, rest)| rest));
    }
    left
}

/// The names usvg knows, by what it does with them.
pub(crate) struct Names {
    /// Every element but `style`.
    pub(crate) elements: BTreeSet<String>,
    /// What it takes from an attribute and from a style.
    presentation: BTreeSet<String>,
    /// What it takes from a style alone.
    style_only: BTreeSet<String>,
    /// Other attributes that it or resvg asks for, but for those with a rule
    /// of their own.
    others: BTreeSet<String>,
    /// Attributes it has a name for and never asks for.
    unread: BTreeSet<String>,
}

impl Names {
    pub(crate) const fn presentation(&self) -> &BTreeSet<String> {
        &self.presentation
    }

    pub(crate) fn attribute(&self, name: &str) -> bool {
        self.presentation.contains(name) || self.others.contains(name)
    }

    pub(crate) fn property(&self, name: &str) -> bool {
        self.presentation.contains(name) || self.style_only.contains(name)
    }
}

/// "`parse.rs` passes over" these in an attribute.
const NOT_AS_ATTRIBUTES: [&str; 3] = ["mix-blend-mode", "isolation", "font-kerning"];
/// "Which have rules of their own".
const OWN_RULES: [&str; 5] = ["href", "id", "class", "style", "requiredExtensions"];

pub(crate) static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let usvg = locked_source("usvg");
    let tree = usvg.join("parser/svgtree");
    let names = std::fs::read_to_string(tree.join("names.rs")).expect("usvg's names");
    let module = std::fs::read_to_string(tree.join("mod.rs")).expect("usvg's tree");
    let (_, list) = module
        .split_once("fn is_presentation(")
        .expect("the list of presentation attributes");
    let list = list.split("fn ").next().unwrap_or_default();
    let presentation = variants(list, "AId");

    // What is asked for anywhere but in the table of names.
    let mut asked = BTreeSet::new();
    for (path, text) in [rust_files(&usvg), rust_files(&locked_source("resvg"))].concat() {
        if path != tree.join("names.rs") {
            asked.extend(variants(&without_logs(&text), "AId"));
        }
    }

    let elements = table(&names, "EId");
    let attributes = table(&names, "AId");
    // The tables are whole: as many lines as the enums have variants.
    for (of, rows) in [("EId", &elements), ("AId", &attributes)] {
        let (_, body) = names
            .split_once(&format!("pub enum {of} {{"))
            .expect("the enum");
        let body = body.split('}').next().unwrap_or_default();
        assert_eq!(body.split_whitespace().count(), rows.len(), "{of}");
    }

    let only = |keep: &dyn Fn(&str, &String) -> bool| {
        attributes
            .iter()
            .filter(|(name, variant)| keep(name, variant))
            .map(|(name, _)| name.clone())
            .collect::<BTreeSet<_>>()
    };
    let own = |name: &str| OWN_RULES.contains(&name);
    let in_style = |name: &str| NOT_AS_ATTRIBUTES.contains(&name);
    Names {
        elements: elements
            .iter()
            .map(|(name, _)| name.clone())
            .filter(|name| name != "style")
            .collect(),
        presentation: only(&|name, variant| presentation.contains(variant) && !in_style(name)),
        // "The shorthands `font` and `marker`", and "`background`, the ground
        // kyubi draws itself".
        style_only: NOT_AS_ATTRIBUTES
            .iter()
            .chain(&["font", "marker", "background"])
            .map(|name| (*name).to_owned())
            .collect(),
        others: only(&|name, variant| {
            !presentation.contains(variant) && !own(name) && asked.contains(variant)
        }),
        unread: only(&|name, variant| {
            !presentation.contains(variant) && !own(name) && !asked.contains(variant)
        }),
    }
});

/// What no list may have: what runs, names somebody, or says who wrote the
/// file, as D1375 and SG-1 name it, and what usvg has no name for.
const NEVER_ELEMENTS: &str = "style script foreignObject metadata title desc animate \
    animateMotion animateTransform set animateColor cursor view audio video iframe canvas html \
    div p font font-face glyph hkern discard solidcolor hatch mesh feunknown namedview RDF Work \
    creator path-effect grid guide aipgf aipgfRef sfw slices variableSets pgf flowRoot flowPara";
const NEVER_ATTRIBUTES: &str = "onload onclick onmouseover onbegin label docname version \
    export-filename absref nodetypes role insensitive data-name data-figma-bg-blur-radius \
    aria-label aria-labelledby tabindex lang base target download ping rel title actuate show \
    baseProfile contentScriptType zoomAndPan externalResourcesRequired attributeName to from by \
    begin dur xmlns xlink xlink:href xml:space xml:lang inkscape:label sodipodi:docname";
const NEVER_PROPERTIES: &str = "src content cursor behavior -moz-binding list-style-image \
    border-image background-image mask-image mask-border-source shape-outside \
    -inkscape-stroke -inkscape-font-specification -inkscape-stroke-label --alice \
    line-height animation transition href class id style d x width height";

fn set(names: &[&str]) -> BTreeSet<String> {
    let set: BTreeSet<String> = names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(set.len(), names.len(), "a name stands twice");
    set
}

/// The lists are usvg's names, "but for what section 232 takes out".
#[test]
fn the_lists_are_the_names_in_usvgs_source() {
    assert_eq!(set(&SVG_ELEMENTS), NAMES.elements);
    assert_eq!(set(&SVG_PRESENTATION), NAMES.presentation);
    assert_eq!(set(&SVG_STYLE_ONLY), NAMES.style_only);
    assert_eq!(set(&SVG_ATTRIBUTES), NAMES.others);
    assert_eq!(
        NAMES.unread.len(),
        42,
        "nothing asks for {:?}",
        NAMES.unread
    );
    for name in ["pathLength", "mask-image", "enable-background"] {
        assert!(NAMES.unread.contains(name), "{name}");
    }
}

fn swapped(c: char) -> char {
    if c.is_ascii_lowercase() {
        c.to_ascii_uppercase()
    } else {
        c.to_ascii_lowercase()
    }
}

/// A name and those beside it: the first letter in the other case, all in the
/// other case, a letter more at either end, and a letter less at either end.
fn beside(name: &str) -> Vec<String> {
    let mut rest = name.chars();
    let first = rest.next().map(swapped);
    let mut shorter = name.chars();
    shorter.next_back();
    vec![
        name.to_owned(),
        first.into_iter().chain(rest.clone()).collect(),
        name.chars().map(swapped).collect(),
        format!("{name}s"),
        format!("x{name}"),
        format!("{name} "),
        format!(" {name}"),
        format!("{name}\0"),
        format!("svg:{name}"),
        rest.as_str().to_owned(),
        shorter.as_str().to_owned(),
    ]
}

/// SG-1, SG-2 and SG-5: each name of usvg's, each on a list, each that goes
/// and each beside one of them, asked for as an element, an attribute and a
/// property.
#[test]
fn a_name_is_kept_exactly_as_it_is_listed() {
    let known = [
        &NAMES.elements,
        &NAMES.presentation,
        &NAMES.style_only,
        &NAMES.others,
        &NAMES.unread,
    ];
    let never = [NEVER_ELEMENTS, NEVER_ATTRIBUTES, NEVER_PROPERTIES];
    let all: BTreeSet<String> = known
        .into_iter()
        .flatten()
        .map(String::as_str)
        .chain(never.into_iter().flat_map(str::split_whitespace))
        .chain(OWN_RULES)
        .flat_map(beside)
        .collect();
    let mut kept = (0, 0, 0);
    for name in &all {
        let element = svg_element_kept(name);
        assert_eq!(element, NAMES.elements.contains(name), "{name:?}");
        let property = svg_property_kept(name, "1");
        assert_eq!(property, NAMES.property(name), "{name:?}");
        kept.0 += usize::from(element);
        kept.2 += usize::from(property);
        if OWN_RULES.contains(&name.as_str()) {
            continue;
        }
        let expected = if NAMES.attribute(name) {
            SvgAttribute::Keep
        } else {
            SvgAttribute::Drop
        };
        let attribute = svg_attribute("rect", name, "1", false);
        assert!(attribute == expected, "{name:?}");
        kept.1 += usize::from(attribute == SvgAttribute::Keep);
    }
    assert_eq!(kept, (52, 63 + 98, 63 + 6));
    for name in NEVER_ELEMENTS.split_whitespace() {
        assert!(!svg_element_kept(name), "{name}");
    }
    for name in NEVER_ATTRIBUTES.split_whitespace() {
        let answer = svg_attribute("image", name, "1", true);
        assert!(answer == SvgAttribute::Drop, "{name}");
    }
    for name in NEVER_PROPERTIES.split_whitespace() {
        assert!(!svg_property_kept(name, "1"), "{name}");
    }
}

// The values.

/// CSS's white space.
const SPACE: [char; 5] = [' ', '\t', '\n', '\r', '\u{c}'];

/// A reader of CSS: one value's characters and a place in them.
struct Css {
    text: Vec<char>,
    at: usize,
}

const fn begins_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

impl Css {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at += 1;
        Some(c)
    }

    fn skip_space(&mut self) {
        while self.peek(0).is_some_and(|c| SPACE.contains(&c)) {
            self.at += 1;
        }
    }

    /// Whether an escape stands `ahead`: a backslash that no line ends behind.
    fn is_escape(&self, ahead: usize) -> bool {
        self.peek(ahead) == Some('\\') && self.peek(ahead + 1) != Some('\n')
    }

    fn is_name(&self) -> bool {
        match self.peek(0) {
            Some('-') => {
                self.peek(1).is_some_and(|c| begins_name(c) || c == '-') || self.is_escape(1)
            }
            Some(c) => begins_name(c) || self.is_escape(0),
            None => false,
        }
    }

    /// The character an escape stands for; the backslash is read already.
    fn escaped(&mut self) -> char {
        let mut number = 0;
        let mut digits = 0;
        while let Some(digit) = self.peek(0).and_then(|c| c.to_digit(16)) {
            if digits == 6 {
                break;
            }
            number = number * 16 + digit;
            digits += 1;
            self.at += 1;
        }
        if digits == 0 {
            return self.next().unwrap_or('\u{fffd}');
        }
        if self.peek(0).is_some_and(|c| SPACE.contains(&c)) {
            self.at += 1;
        }
        char::from_u32(number)
            .filter(|c| *c != '\0')
            .unwrap_or('\u{fffd}')
    }

    fn name(&mut self) -> String {
        let mut name = String::new();
        while let Some(c) = self.peek(0) {
            if begins_name(c) || c.is_ascii_digit() || c == '-' {
                name.push(c);
                self.at += 1;
            } else if self.is_escape(0) {
                self.at += 1;
                name.push(self.escaped());
            } else {
                break;
            }
        }
        name
    }

    /// What stands in quotes; the first of them is read already.
    fn string(&mut self, quote: char) -> String {
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                break;
            }
            self.at += 1;
            if c == quote {
                break;
            }
            if c != '\\' {
                text.push(c);
            } else if self.peek(0) == Some('\n') {
                self.at += 1;
            } else if self.peek(0).is_some() {
                text.push(self.escaped());
            }
        }
        text
    }

    /// What stands bare in `url()`, up to the parenthesis. What CSS calls a bad
    /// address is one here, since another reader may be less strict.
    fn bare_address(&mut self) -> String {
        let mut text = String::new();
        while let Some(c) = self.next() {
            match c {
                ')' => break,
                '\\' => text.push(self.escaped()),
                c => text.push(c),
            }
        }
        text.trim_matches(SPACE).to_owned()
    }
}

/// Every address that a value of CSS gives, wherever it points: what `url()`
/// holds, and what stands in quotes in a function that takes an address so.
pub(crate) fn addresses(value: &str) -> Vec<String> {
    const TAKE_TEXT: [&str; 4] = ["src", "image", "image-set", "-webkit-image-set"];
    // As "Preprocessing the input stream" has it.
    let text = value.replace("\r\n", "\n").replace(['\r', '\u{c}'], "\n");
    let mut css = Css {
        text: text.replace('\0', "\u{fffd}").chars().collect(),
        at: 0,
    };
    let mut found = Vec::new();
    // The functions and parentheses that are open, a parenthesis without a name.
    let mut open: Vec<String> = Vec::new();
    while let Some(c) = css.peek(0) {
        if c == '/' && css.peek(1) == Some('*') {
            css.at += 2;
            while css.peek(0).is_some() && (css.peek(0), css.peek(1)) != (Some('*'), Some('/')) {
                css.at += 1;
            }
            css.at += 2;
        } else if css.is_name() {
            let name = css.name().to_ascii_lowercase();
            if css.peek(0) != Some('(') {
                continue;
            }
            css.at += 1;
            if name == "url" {
                // Its address stands first, in quotes or bare.
                css.skip_space();
                let quote = css.peek(0).filter(|c| matches!(c, '"' | '\''));
                let Some(quote) = quote else {
                    found.push(css.bare_address());
                    continue;
                };
                css.at += 1;
                found.push(css.string(quote));
            }
            open.push(name);
        } else {
            css.at += 1;
            match c {
                '"' | '\'' => {
                    let text = css.string(c);
                    let within = open.last().map_or("", String::as_str);
                    if TAKE_TEXT.contains(&within) {
                        found.push(text);
                    }
                }
                '(' => open.push(String::new()),
                ')' => {
                    open.pop();
                }
                // A name right behind is no function's: `#url` is a hash, `1url`
                // a number with a unit.
                '#' | '@' | '0'..='9' => {
                    css.name();
                }
                _ => {}
            }
        }
    }
    found
}

/// The reader finds what CSS has as an address, and no more.
#[test]
fn the_reader_of_css_reads_css() {
    for (value, expected) in [
        ("red", &[][..]),
        ("url(#a)", &["#a"]),
        ("url( '#a' ) blue", &["#a"]),
        ("URL(\thttps://example.org/a )", &["https://example.org/a"]),
        ("\\75 rl(a)", &["a"]),
        ("u\\rl(a)", &["a"]),
        ("url(\"\\2f/example.org\")", &["//example.org"]),
        ("/* url(a) */ url(b)", &["b"]),
        ("ur/**/l(a)", &[]),
        ("'url(a)'", &[]),
        ("'url(' url(a)", &["a"]),
        ("url (a)", &[]),
        ("image-set('a' 1x, url(b) 2x)", &["a", "b"]),
        ("image-set(type('a') 1x)", &[]),
        ("image(\"a\")", &["a"]),
        ("src('a')", &["a"]),
        ("-WebKit-image-set('a' 1x)", &["a"]),
        ("format('a')", &[]),
        ("#url(a)", &[]),
        ("1url(a)", &[]),
        ("url(", &[""]),
        ("url(a url(b)", &["a url(b"]),
        ("url('#a' b) 'c'", &["#a"]),
    ] {
        assert_eq!(addresses(value), expected, "{value:?}");
    }
}

/// SG-4 in the words of its prose: no backslash, no `/*`, no function that
/// takes an address as text, and a `#` behind each `url(`, any white space
/// and at most one quote.
pub(crate) fn names_nothing_outside(value: &str) -> bool {
    let small = value.to_ascii_lowercase();
    let barred = ["\\", "/*", "src(", "image(", "image-set("];
    !barred.iter().any(|word| small.contains(word))
        && small.split("url(").skip(1).all(|behind| {
            let behind = behind.trim_start_matches(SPACE);
            behind
                .strip_prefix(['"', '\''])
                .unwrap_or(behind)
                .starts_with('#')
        })
}

/// SG-4 written out, so that the two ways to judge a value are not the only
/// ones that say it.
#[test]
fn values_that_stay_and_values_that_go() {
    for (value, stays) in [
        ("", true),
        ("red", true),
        ("url(#a)", true),
        ("url(\t\n\r\u{c} #a)", true),
        ("URL(\"#a\") url('#b') blue", true),
        ("url(#", true),
        ("'Alice Sans', src", true),
        ("url (a)", true),
        ("https://example.org/a", true),
        ("url(a)", false),
        ("url()", false),
        ("url(", false),
        ("url(#a) url(b)", false),
        ("url(\"\"#a)", false),
        ("url(\"'#a')", false),
        ("url(\" #a\")", false),
        ("url(\u{b}#a)", false),
        ("url(\u{a0}#a)", false),
        ("url(other.svg#a)", false),
        ("url(data:image/png;base64,AA)", false),
        ("xurl(a)", false),
        ("'url(a)'", false),
        ("u\\rl(a)", false),
        ("a\\", false),
        ("red /* a */", false),
        ("red / * 1", true),
        ("src(#a)", false),
        ("IMAGE('#a')", false),
        ("-webkit-image-set(url(#a) 1x)", false),
    ] {
        for name in ["fill", "filter", "font-family"] {
            assert_eq!(svg_property_kept(name, value), stays, "{value:?}");
            let kept = svg_attribute("g", name, value, false) == SvgAttribute::Keep;
            assert_eq!(kept, stays, "{value:?}");
        }
        let kept = svg_attribute("feBlend", "in2", value, false) == SvgAttribute::Keep;
        assert_eq!(kept, stays, "{value:?}");
        assert_eq!(names_nothing_outside(value), stays, "{value:?}");
    }
}

/// Pieces of an address and of what can stand around or in one.
const PIECES: [&str; 44] = [
    "url(",
    "url(",
    "URL(",
    "uRl(",
    "url(#",
    "Url('#a')",
    "url(\"#b\")",
    "url",
    "u",
    "rl(",
    "src(",
    "SRC(",
    "image(",
    "image-set(",
    "Image-Set(",
    "-webkit-image-set(",
    "\u{17f}rc(",
    "(",
    ")",
    ")",
    "#",
    "#",
    "#a",
    " ",
    "\t",
    "\n",
    "\r",
    "\u{c}",
    "\u{b}",
    "\u{a0}",
    "\"",
    "\"",
    "'",
    "'",
    "https://example.org/a",
    "file:///home/alice/b.png",
    "//example.org",
    "data:image/png;base64,AA",
    "a",
    "red",
    ",",
    ";",
    "1",
    "é",
];
/// What hides an address from a simple reader. Rarer, since any of them makes
/// a value go.
const HIDING: [&str; 7] = ["\\", "\\75 rl(", "\\28", "/*", "*/", "/", "*"];

/// A value put together from the pieces.
pub(crate) fn value() -> impl Strategy<Value = String> {
    let plain = prop::collection::vec(select(&PIECES[..]), 0..10);
    let hiding = prop::collection::vec(
        prop_oneof![3 => select(&PIECES[..]), 1 => select(&HIDING[..])],
        0..10,
    );
    prop_oneof![2 => plain, 1 => hiding].prop_map(|pieces| pieces.concat())
}

fn listed(names: &BTreeSet<String>) -> impl Strategy<Value = String> + use<> {
    select(names.iter().cloned().collect::<Vec<_>>())
}

/// The elements `href` and the rest are asked with: all of usvg's and some
/// that are none.
fn elements() -> Vec<String> {
    NAMES
        .elements
        .iter()
        .map(String::as_str)
        .chain(["style", "foreignObject", "script", "", "IMAGE", "feimage"])
        .map(str::to_owned)
        .collect()
}

/// SG-3: "exactly when its first character is `#`", and a picture "exactly when
/// the element is `image` or `feImage`" and the address begins as one's does.
fn expected_href(element: &str, address: &str) -> SvgAttribute {
    let small = address.to_ascii_lowercase();
    let kind = small
        .strip_prefix("data:image/")
        .and_then(|rest| rest.split_once([';', ',']))
        .map(|(kind, _)| kind);
    if address.starts_with('#') {
        SvgAttribute::Keep
    } else if ["image", "feImage"].contains(&element)
        && matches!(kind, Some("png" | "jpeg" | "jpg" | "gif" | "webp"))
    {
        SvgAttribute::Picture
    } else {
        SvgAttribute::Drop
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// SG-2, SG-4 and SG-5: any value under any listed name is kept only where
    /// CSS reads no address in it but those into the file, and exactly where
    /// SG-4 says. Under a name that goes, none is.
    #[test]
    fn a_value_is_kept_only_where_it_leads_nowhere(
        value in value(),
        presentation in listed(&NAMES.presentation),
        other in listed(&NAMES.others),
        in_style in listed(&NAMES.style_only),
        unread in listed(&NAMES.unread),
        element in select(elements()),
        referred in any::<bool>(),
    ) {
        let inside = names_nothing_outside(&value);
        if inside {
            for address in addresses(&value) {
                prop_assert!(address.starts_with('#'), "SG-4 itself lets {address:?} through");
            }
        }
        for name in [&presentation, &other] {
            let kept = svg_attribute(&element, name, &value, referred);
            let expected = if inside { SvgAttribute::Keep } else { SvgAttribute::Drop };
            prop_assert!(kept == expected, "{name}={value:?}");
        }
        for name in [&presentation, &in_style] {
            prop_assert_eq!(svg_property_kept(name, &value), inside, "{}:{:?}", name, value);
        }
        prop_assert!(svg_attribute(&element, &unread, &value, referred) == SvgAttribute::Drop);
        // `font` is read from a style alone.
        let in_style = NAMES.property(&unread) && inside;
        prop_assert_eq!(svg_property_kept(&unread, &value), in_style, "{}:{:?}", unread, value);
    }

    /// SG-2 and SG-3: the names with a rule of their own, under any value.
    #[test]
    fn a_name_with_a_rule_of_its_own_follows_it(
        value in value(),
        element in select(elements()),
        referred in any::<bool>(),
    ) {
        let asked = |name: &str| svg_attribute(&element, name, &value, referred);
        let id = if referred { SvgAttribute::Keep } else { SvgAttribute::Drop };
        prop_assert!(asked("id") == id);
        prop_assert!(asked("class") == SvgAttribute::Drop);
        prop_assert!(asked("requiredExtensions") == SvgAttribute::Empty);
        prop_assert!(asked("style") == SvgAttribute::Declarations);
        prop_assert!(asked("href") == expected_href(&element, &value), "{value:?}");
    }
}

/// SG-3: `href` of every element, with every type of picture and others, in
/// either case, and with what can stand around it.
#[test]
fn an_href_points_into_the_file_or_is_a_picture() {
    let types = [
        "png", "jpeg", "jpg", "gif", "webp", "svg+xml", "svg", "bmp", "tiff", "avif", "heic",
        "apng", "pjpeg", "x-png", "pn", "", "*",
    ];
    let mut addresses: Vec<String> = [
        "",
        "#",
        "#a",
        "##",
        "# a",
        "#\\/*url(a)",
        " #a",
        "\t#a",
        "a#b",
        "other.svg#a",
        "https://example.org/a.png",
        "https://example.org/data:image/png;base64,AA",
        "HTTPS://example.org/#a",
        "//example.org",
        "file:///home/alice/a.png",
        "C:\\a.png",
        "../a.png",
        "javascript:alert(1)",
        "data:,a",
        "data:text/html,a",
        "data:text/plain;image/png;base64,AA",
        "data:application/xml;base64,AA",
        "blob:a",
        "data:image",
        "url(#a)",
        "\u{ff03}a",
    ]
    .map(str::to_owned)
    .to_vec();
    for kind in types {
        for start in [
            "data:image/",
            "DATA:IMAGE/",
            "Data:Image/",
            " data:image/",
            "data: image/",
            "data:image /",
            "data:images/",
            "data:image//",
            "data:",
            "image/",
            "d\u{e5}ta:image/",
        ] {
            for end in [
                ";base64,AA",
                ",AA",
                ";",
                ",",
                "",
                " ;base64,AA",
                "x;base64,AA",
                ";a=b,",
                ":,",
                "#,",
                "\0;",
                "+xml;base64,AA",
            ] {
                addresses.push(format!("{start}{kind}{end}"));
                addresses.push(format!("{start}{}{end}", kind.to_ascii_uppercase()));
            }
        }
    }
    let mut pictures = 0;
    for element in elements() {
        for address in &addresses {
            for referred in [false, true] {
                let answer = svg_attribute(&element, "href", address, referred);
                assert!(
                    answer == expected_href(&element, address),
                    "{element}, {address:?}"
                );
                pictures += usize::from(answer == SvgAttribute::Picture);
            }
        }
    }
    // Two elements, either flag, five types in two cases, three ways to write
    // the start and five ends that go on with a semicolon or a comma.
    assert_eq!(pictures, 2 * 2 * 5 * 2 * 3 * 5);
}

// The picture's side.

/// SG-6: "twice the side the SVG gives itself, at least 512, and at most the
/// setting", and that "at least 1 and at most 8,192".
fn expected_side(own: u32, most: u32) -> u128 {
    let most = u128::from(most).clamp(1, 8192);
    (2 * u128::from(own)).max(512).min(most)
}

/// SG-6, at and around each limit, each half and each double of one, and at
/// the ends of the type.
#[test]
fn the_side_of_the_picture_is_twice_the_drawings() {
    let limits = [0, 1, 255, 256, 512, 1024, 2048, 4096, 8192, 16384];
    let mut numbers: BTreeSet<u32> = limits
        .into_iter()
        .chain([1 << 30, 1 << 31, u32::MAX])
        .flat_map(|n: u32| {
            [
                n.saturating_sub(2),
                n.saturating_sub(1),
                n,
                n.saturating_add(1),
                n.saturating_add(2),
            ]
        })
        .collect();
    // Settings that are no power of two, and the sides at which they hold.
    for most in [3_u32, 511, 513, 999, 1000, 1601, 8191] {
        numbers.extend([most, most / 2, most / 2 + 1]);
    }
    for own in &numbers {
        for most in &numbers {
            let side = u128::from(svg_picture_side(*own, *most));
            assert_eq!(side, expected_side(*own, *most), "{own}, {most}");
        }
    }
    assert_eq!(svg_picture_side(0, 2048), 512, "it gives itself no size");
    assert_eq!(svg_picture_side(300, 2048), 600);
    assert_eq!(svg_picture_side(5000, 2048), 2048);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// SG-6 for any two numbers, near the limits and not.
    #[test]
    fn any_two_sides_give_what_the_design_says(
        own in prop_oneof![any::<u32>(), 0_u32..10_000],
        most in prop_oneof![any::<u32>(), 0_u32..10_000],
    ) {
        let side = u128::from(svg_picture_side(own, most));
        prop_assert_eq!(side, expected_side(own, most));
    }
}

// What the same change added to other components.

/// Pieces of names a sender offers for a file.
const NAME_PIECES: [&str; 24] = [
    "a", "plan", ".", ".", ".", "..", " ", "svg", "SVG", "Svg", "svgz", "txt", "TXT", "md", "xml",
    "html", "png", "webp", "lnk", "%", "/", "\\", "\u{202e}", "名前",
];

fn offered() -> impl Strategy<Value = String> {
    prop::collection::vec(select(&NAME_PIECES[..]), 0..8).prop_map(|pieces| pieces.concat())
}

const STEMS: [Stem; 5] = [
    Stem::Image,
    Stem::Video,
    Stem::Audio,
    Stem::VoiceMessage,
    Stem::File,
];

const TYPES: [Option<MimeKey>; 19] = [
    Some(MimeKey::Jpeg),
    Some(MimeKey::Png),
    Some(MimeKey::Gif),
    Some(MimeKey::Webp),
    Some(MimeKey::Heic),
    Some(MimeKey::Avif),
    Some(MimeKey::Svg),
    Some(MimeKey::Mp4),
    Some(MimeKey::Webm),
    Some(MimeKey::QuickTime),
    Some(MimeKey::Ogg),
    Some(MimeKey::Mp3),
    Some(MimeKey::M4a),
    Some(MimeKey::Flac),
    Some(MimeKey::Wav),
    Some(MimeKey::Pdf),
    Some(MimeKey::Zip),
    Some(MimeKey::Text),
    None,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// AT-68: an SVG is saved as the same bytes sniffed as text are, and nothing
    /// is saved under a name that a browser opens as a drawing.
    #[test]
    fn an_svg_is_saved_as_a_text(name in offered()) {
        for stem in STEMS {
            let svg = saved_name(Sniffed { stem, mime: Some(MimeKey::Svg) }, &name);
            let text = saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, &name);
            prop_assert_eq!(&svg, &text, "{:?}", name);
            for mime in TYPES {
                let saved = saved_name(Sniffed { stem, mime }, &name);
                prop_assert!(!saved.to_ascii_lowercase().ends_with(".svg"), "{name:?}: {saved:?}");
            }
        }
    }

    /// WR-6: the extension is replaced, and nothing before it.
    #[test]
    fn a_drawing_sent_as_a_picture_is_called_one(
        stem in offered(),
        extension in select(&["svg", "SVG", "sVg"][..]),
    ) {
        let name = format!("{stem}.{extension}");
        prop_assert_eq!(kept_name(&name, MimeKey::Webp), format!("{stem}.webp"));
        prop_assert_eq!(kept_name(&name, MimeKey::Jpeg), format!("{stem}.jpg"));
        prop_assert_eq!(kept_name(&name, MimeKey::Svg), name);
    }
}

/// AT-1: the two names an SVG goes under, as a picture and as a file.
#[test]
fn an_svg_has_a_neutral_name() {
    let name = |stem| {
        neutral_name(Sniffed {
            stem,
            mime: Some(MimeKey::Svg),
        })
    };
    assert_eq!(name(Stem::Image), "image.svg");
    assert_eq!(name(Stem::File), "file.svg");
}

/// AT-9 for an SVG: a picture of it where it could be drawn and original
/// quality isn't asked for, else a clean one, and never one that could not be
/// read, as if it were clean.
#[test]
fn an_svg_is_drawn_or_cleaned_or_left() {
    for bits in 0_u8..128 {
        let bit = |place: u8| bits & (1 << place) != 0;
        let (strip, original_quality, decoder, parse_ok) = (bit(0), bit(1), bit(2), bit(3));
        let facts = ActionFacts {
            mime: Some(MimeKey::Svg),
            animated: bit(4),
            strip,
            original_quality,
            unstrippable: if bit(5) {
                Unstrippable::Ask
            } else {
                Unstrippable::Refuse
            },
            decoder,
        };
        let finding = Finding {
            id: 1,
            kind: FindingKind::Person,
        };
        let inventory = Inventory {
            findings: bit(6).then_some(finding).into_iter().collect(),
            parse_ok,
        };
        let action = attachment_action(facts, &inventory);
        if strip && decoder && !original_quality {
            assert_eq!(action, Action::ReEncode, "{facts:?}");
        } else if strip && parse_ok {
            assert_eq!(action, Action::Strip, "{facts:?}");
        } else if !parse_ok {
            assert_eq!(action, Action::Refuse, "{facts:?}");
        } else {
            let left = match (bit(6), bit(5)) {
                (false, _) => Action::AsIs,
                (true, true) => Action::Ask,
                (true, false) => Action::Refuse,
            };
            assert_eq!(action, left, "{facts:?}");
        }
    }
}

/// AT-32: a drawing's picture is never a JPEG, and a photo's is as before.
#[test]
fn a_drawings_picture_is_written_without_loss() {
    for transparent in [false, true] {
        let encoding = image_encoding(transparent, true);
        assert!(matches!(encoding, Encoding::Webp));
        assert_eq!(encoded_as(encoding).mime, Some(MimeKey::Webp));
        let photo = matches!(image_encoding(transparent, false), Encoding::Webp);
        assert_eq!(photo, transparent);
    }
}
