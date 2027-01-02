// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of the step that cleans an SVG the user sends (D1375;
//! component 232 of verification.md, "The callers" and SG-1 to SG-5), by
//! neither Verus role (D77) and with the names and the reader of CSS of
//! `svg_kept.rs`, which says what it was written from. Its author had read the
//! step's code, and no specification.
//!
//! Random files hold listed and unlisted names with random values, and what
//! comes out is compared, element by element, with what the design keeps of
//! them. Files as Inkscape, Illustrator and Figma write them have a name, a
//! path or a note in every place that these programs have for one, and none of
//! that is in what comes out. The layouts are written from what the programs
//! are known to write, by hand: no file of theirs is here.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{Rgba, RgbaImage};
use img_parts::jpeg::{Jpeg, JpegSegment, markers};
use img_parts::png::{Png, PngChunk};
use kyubi_core::attachment::{MimeKey, Unstrippable};
use kyubi_media::{Done, Pixels, Prepared, Settings, examine, sniff, to_draw};
use proptest::prelude::*;
use proptest::sample::select;
use roxmltree::{Document, Node, ParsingOptions};
use simplecss::DeclarationTokenizer;

use crate::svg_kept::{NAMES, addresses, names_nothing_outside, value};

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// In everything that must go.
const SEED: &str = "zqseed";

fn cleaned(file: &str) -> String {
    let clean = to_draw(file.as_bytes(), true).expect("an SVG that can be read");
    String::from_utf8(clean.0.into_owned()).expect("text")
}

fn parsed(text: &str) -> Document<'_> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).expect("well-formed")
}

/// `text` as XML holds it, in an attribute or between tags.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\t', "&#9;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
}

// Random files.

/// An element as the design has it in the clean file, without what depends on
/// the rest of the file.
#[derive(Debug, PartialEq, Eq)]
struct Kept {
    depth: usize,
    name: String,
    /// The attributes but `id` and `style`.
    attributes: BTreeMap<String, String>,
    /// The characters that stand right in it, in one.
    text: String,
}

/// An attribute's name as it is written, if it is one of SVG's.
fn written_name(attribute: roxmltree::Attribute<'_, '_>) -> Option<String> {
    match (attribute.namespace(), attribute.name()) {
        (None, name) => Some(name.to_owned()),
        (Some(XLINK), "href") => Some("xlink:href".to_owned()),
        (Some(XML), "space") => Some("xml:space".to_owned()),
        _ => None,
    }
}

/// What the design makes of an attribute's value. No picture of a random file
/// is one by its bytes, so each goes.
fn kept_value(written: &str, value: &str) -> Option<String> {
    let name = written.rsplit(':').next().unwrap_or_default();
    let stays = match name {
        "requiredExtensions" => return Some(String::new()),
        "href" => value.starts_with('#'),
        _ => NAMES.attribute(name) && names_nothing_outside(value),
    };
    stays.then(|| value.to_owned())
}

/// What the design keeps below `node`, in the file's order, with the `id` each
/// element has in the file.
fn outline(node: Node<'_, '_>, depth: usize, in_text: bool, out: &mut Vec<(Kept, Option<String>)>) {
    let ours = matches!(node.tag_name().namespace(), None | Some(SVG));
    let name = node.tag_name().name();
    if !ours || !NAMES.elements.contains(name) {
        return;
    }
    let in_text = in_text || name == "text";
    let attributes = node
        .attributes()
        .filter_map(|attribute| {
            let written = written_name(attribute)?;
            let value = kept_value(&written, attribute.value())?;
            Some((written, value))
        })
        .filter(|(name, _)| !["id", "style"].contains(&name.as_str()))
        .collect();
    let text = node
        .children()
        .filter(|child| in_text && child.is_text())
        .filter_map(|child| child.text())
        .collect();
    let kept = Kept {
        depth,
        name: name.to_owned(),
        attributes,
        text,
    };
    out.push((kept, node.attribute("id").map(str::to_owned)));
    for child in node.children().filter(Node::is_element) {
        outline(child, depth + 1, in_text, out);
    }
}

/// What a clean file is made of may be what the design keeps and nothing else.
/// Gives the names it points at.
fn is_clean(doc: &Document<'_>) -> Result<BTreeSet<String>, TestCaseError> {
    let mut pointed_at = BTreeSet::new();
    let (mut ids, mut values) = (Vec::new(), Vec::new());
    for node in doc.descendants().filter(|node| !node.is_root()) {
        prop_assert!(node.is_element() || node.is_text(), "{node:?}");
        if node.is_text() {
            let in_text = node.ancestors().any(|above| above.has_tag_name("text"));
            prop_assert!(in_text, "characters outside a text");
            continue;
        }
        prop_assert_eq!(node.tag_name().namespace(), Some(SVG));
        prop_assert!(NAMES.elements.contains(node.tag_name().name()));
        for attribute in node.attributes() {
            let written = written_name(attribute);
            let written = written.expect("an attribute of SVG's");
            let value = attribute.value();
            if written != "id" {
                values.push(value);
            }
            match written.as_str() {
                "id" => ids.push(value.to_owned()),
                "requiredExtensions" => prop_assert_eq!(value, ""),
                "href" | "xlink:href" => match value.strip_prefix('#') {
                    Some(name) => {
                        pointed_at.insert(name.to_owned());
                    }
                    None => is_clean_picture(node, value)?,
                },
                "style" => {
                    for of in DeclarationTokenizer::from(value) {
                        prop_assert!(NAMES.property(of.name), "{}", of.name);
                        pointed_at.extend(inside(of.value)?);
                    }
                }
                name => {
                    let name = name.strip_prefix("xml:").unwrap_or(name);
                    prop_assert!(NAMES.attribute(name), "{name}");
                    pointed_at.extend(inside(value)?);
                }
            }
        }
    }
    // "By the `#` names in" what is written. That counts one which stands in
    // quotes or behind another function's name too: it says nothing that the
    // value doesn't say already.
    for id in ids {
        let name = format!("#{id}");
        let named = values.iter().any(|value| value.contains(&name));
        prop_assert!(named, "nothing points at {id:?}");
    }
    Ok(pointed_at)
}

/// The names in the file that a value of CSS points at. It has no other.
fn inside(value: &str) -> Result<Vec<String>, TestCaseError> {
    addresses(value)
        .into_iter()
        .map(|address| {
            let name = address.strip_prefix('#').map(str::to_owned);
            name.ok_or_else(|| TestCaseError::fail(format!("{value:?} leads to {address:?}")))
        })
        .collect()
}

/// An embedded picture is one by its bytes, is called what it is, and has
/// nothing in it that names anybody.
fn is_clean_picture(node: Node<'_, '_>, address: &str) -> Result<(), TestCaseError> {
    prop_assert!(["image", "feImage"].contains(&node.tag_name().name()));
    let Some((kind, body)) = address.split_once(";base64,") else {
        return Err(TestCaseError::fail("an address that is no picture"));
    };
    let bytes = STANDARD
        .decode(body)
        .map_err(|error| TestCaseError::fail(error.to_string()))?;
    let expected = match sniff(&bytes).mime {
        Some(MimeKey::Png) => "data:image/png",
        Some(MimeKey::Jpeg) => "data:image/jpeg",
        Some(MimeKey::Gif) => "data:image/gif",
        Some(MimeKey::Webp) => "data:image/webp",
        _ => return Err(TestCaseError::fail("bytes that are no picture")),
    };
    prop_assert_eq!(kind, expected);
    let found = examine(&bytes).inventory;
    prop_assert!(found.parse_ok && found.findings.is_empty());
    let text = String::from_utf8_lossy(&bytes).to_lowercase();
    for seed in SEEDS {
        prop_assert!(!text.contains(seed), "{seed} in a picture");
    }
    Ok(())
}

/// A part of a random file.
#[derive(Clone, Debug)]
enum Part {
    Open(String, BTreeMap<String, String>),
    Close,
    Text(String),
    Sheet(String),
    /// Written as it stands: a comment, an instruction, characters in CDATA.
    Raw(&'static str),
}

/// Elements that go, as one reads them and with a prefix.
const GOING: [&str; 12] = [
    "script",
    "title",
    "desc",
    "metadata",
    "foreignObject",
    "animate",
    "set",
    "Rect",
    "inkscape:g",
    "sodipodi:namedview",
    "dc:creator",
    "html:svg",
];

fn listed(names: &BTreeSet<String>) -> impl Strategy<Value = String> + use<> {
    select(names.iter().cloned().collect::<Vec<_>>())
}

/// A value without the characters that XML 1.0 has no way to write.
fn xml_value() -> impl Strategy<Value = String> {
    value()
        .prop_map(|value| value.replace(|c: char| c.is_control() && !c.is_whitespace(), ""))
        .prop_map(|value| value.replace(['\u{b}', '\u{c}'], " "))
}

fn id() -> impl Strategy<Value = String> {
    select(&["a", "b", "ab", "layer-1", "Ebene 1"][..]).prop_map(str::to_owned)
}

/// The value of an attribute or a property: pieces, a word, or a name inside
/// the file.
fn any_value() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => xml_value(),
        1 => select(&["1", "red", "none", "0 0 1 1", "translate(1)"][..]).prop_map(str::to_owned),
        1 => id().prop_map(|id| format!("url(#{id})")),
        1 => id().prop_map(|id| format!("URL( '#{id}' ) blue")),
    ]
}

fn property() -> impl Strategy<Value = String> {
    let names = [
        "font",
        "marker",
        "background",
        "src",
        "mask-image",
        "--zqseed",
        "line-height",
    ];
    prop_oneof![
        2 => listed(NAMES.presentation()),
        3 => select(NAMES_IN_STYLE.to_vec()).prop_map(str::to_owned),
        2 => select(names.to_vec()).prop_map(str::to_owned),
    ]
}

const NAMES_IN_STYLE: [&str; 8] = [
    "fill",
    "stroke",
    "filter",
    "clip-path",
    "mask",
    "marker-end",
    "mix-blend-mode",
    "font-family",
];

/// Whether usvg's reader of styles ends `value` where it ends, and takes nothing
/// behind it for a part of it, as it does where a parenthesis or a quote is
/// open. [`a_broken_sheet_lets_no_selector_out`] has those.
fn ends_by_itself(value: &str) -> bool {
    ["", ")", "'", "\""].iter().all(|end| {
        let style = format!("fill:{value};{SEED}:1{end}");
        DeclarationTokenizer::from(style.as_str()).all(|of| !of.value.contains(SEED))
    })
}

fn declarations() -> impl Strategy<Value = String> {
    let important = select(&["", "", " !important"][..]);
    prop::collection::vec((property(), any_value(), important), 0..4).prop_map(|all| {
        let all: Vec<String> = all
            .into_iter()
            .filter(|(_, value, _)| ends_by_itself(value))
            .map(|(name, value, important)| format!("{name}:{value}{important}"))
            .collect();
        all.join(";")
    })
}

fn attribute() -> impl Strategy<Value = (String, String)> {
    let known = prop_oneof![
        select(NAMES_IN_STYLE.to_vec()).prop_map(str::to_owned),
        select(
            &[
                "d",
                "x",
                "viewBox",
                "values",
                "result",
                "requiredExtensions",
                "xml:space"
            ][..]
        )
        .prop_map(str::to_owned),
    ];
    let href = prop_oneof![
        id().prop_map(|id| format!("#{id}")),
        xml_value(),
        Just("data:image/png;base64,AAAA".to_owned()),
    ];
    let going = select(
        &[
            "class",
            "onclick",
            "inkscape:label",
            "sodipodi:docname",
            "sodipodi:type",
            "inkscape:d",
            "xlink:type",
            "xlink:title",
            "xml:base",
            "xml:lang",
            "data-name",
            "aria-label",
            "pathLength",
            "Fill",
        ][..],
    );
    prop_oneof![
        4 => (known, any_value()),
        2 => (Just("id".to_owned()), id()),
        1 => (Just("id".to_owned()), Just(SEED.to_owned())),
        2 => (select(&["href", "xlink:href"][..]).prop_map(str::to_owned), href),
        2 => (Just("style".to_owned()), declarations()),
        2 => going.prop_map(|name| (name.to_owned(), SEED.to_owned())),
    ]
}

fn sheet() -> impl Strategy<Value = String> {
    let selectors = [
        "*",
        "rect",
        "g > rect",
        ".zqseed",
        "#a",
        "#zqseed",
        "[class=zqseed]",
        "text, a",
        "rect:first-child",
    ];
    let rule = (select(selectors.to_vec()), declarations())
        .prop_map(|(selector, all)| format!("{selector}{{{all}}}"));
    let other = select(
        &[
            "/* zqseed */",
            "@import 'zqseed.css';",
            "@font-face{font-family:zqseed;src:url(zqseed.woff)}",
            "@media print{rect{fill:zqseed}}",
        ][..],
    );
    prop::collection::vec(
        prop_oneof![3 => rule, 1 => other.prop_map(str::to_owned)],
        0..4,
    )
    .prop_map(|rules| rules.join("\n"))
}

fn part() -> impl Strategy<Value = Part> {
    let name = prop_oneof![
        3 => listed(&NAMES.elements),
        4 => select(&["g", "text", "rect", "a", "image", "tspan", "switch"][..])
            .prop_map(str::to_owned),
        1 => select(&GOING[..]).prop_map(str::to_owned),
    ];
    let attributes = prop::collection::vec(attribute(), 0..6)
        .prop_map(|all| all.into_iter().collect::<BTreeMap<_, _>>());
    let raw = [
        "<!-- zqseed -->",
        "<?zqseed href=\"zqseed\"?>",
        "<![CDATA[a <b> & c]]>",
        "&#32;",
    ];
    prop_oneof![
        6 => (name, attributes).prop_map(|(name, attributes)| Part::Open(name, attributes)),
        3 => Just(Part::Close),
        2 => xml_value().prop_map(Part::Text),
        1 => sheet().prop_map(Part::Sheet),
        1 => select(raw.to_vec()).prop_map(Part::Raw),
    ]
}

/// The file that the parts make, each element closed.
fn file(parts: &[Part]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\"?>\n<!-- {SEED} -->\n<svg xmlns=\"{SVG}\" xmlns:xlink=\"{XLINK}\" \
         xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" \
         xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:html=\"http://www.w3.org/1999/xhtml\" width=\"20\" height=\"10\">"
    );
    let mut open: Vec<&str> = Vec::new();
    for part in parts {
        match part {
            Part::Open(name, attributes) => {
                out.extend(["<", name]);
                for (name, value) in attributes {
                    out.extend([" ", name, "=\"", &escaped(value), "\""]);
                }
                out.push('>');
                open.push(name);
            }
            Part::Close => {
                if let Some(name) = open.pop() {
                    out.extend(["</", name, ">"]);
                }
            }
            Part::Text(text) => out.push_str(&escaped(text)),
            Part::Sheet(text) => out.extend(["<style>", &escaped(text), "</style>"]),
            Part::Raw(text) => out.push_str(text),
        }
    }
    while let Some(name) = open.pop() {
        out.extend(["</", name, ">"]);
    }
    out + "</svg>"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Of any file, every element, attribute and character that the design
    /// keeps is in the clean one, in its place, and nothing else is. An `id`
    /// stays exactly where something that stayed points at it.
    #[test]
    fn a_clean_file_has_what_the_design_keeps_and_no_more(
        parts in prop::collection::vec(part(), 0..24),
    ) {
        let file = file(&parts);
        let clean = cleaned(&file);
        prop_assert!(!clean.contains(SEED), "{file}\n{clean}");

        let (before, after) = (parsed(&file), parsed(&clean));
        let (mut expected, mut found) = (Vec::new(), Vec::new());
        outline(before.root_element(), 0, false, &mut expected);
        outline(after.root_element(), 0, false, &mut found);
        prop_assert_eq!(expected.len(), found.len(), "{}\n{}", &file, &clean);
        let pointed_at = is_clean(&after)?;
        for ((expected, had), (found, has)) in expected.iter().zip(&found) {
            prop_assert_eq!(expected, found, "{}\n{}", &file, &clean);
            match (had, has) {
                (Some(had), None) => prop_assert!(!pointed_at.contains(had), "{file}\n{clean}"),
                (had, Some(has)) => prop_assert_eq!(had.as_ref(), Some(has)),
                (None, None) => {}
            }
        }

        let again = examine(clean.as_bytes()).inventory;
        prop_assert!(again.parse_ok && again.findings.is_empty(), "{clean}");
        prop_assert_eq!(&cleaned(&clean), &clean);
    }
}

/// "A selector, which can hold the name of a layer, is written nowhere", also
/// where a parenthesis that nothing closes, a missing semicolon or a brace in a
/// string makes it a part of a value.
#[test]
fn a_broken_sheet_lets_no_selector_out() {
    for sheet in [
        "rect{fill:rgb(1} .zqseed{stroke:url(#a)}",
        "rect{fill:rgb(1}\n.zqseed{stroke:red}\ng{fill:rgb(1,2,3)}",
        "rect{fill:red .zqseed{stroke:blue}}",
        "rect{fill:red\n.zqseed{stroke:blue}",
        "rect{fill:red/*}*/.zqseed/**/{stroke:blue}",
        "rect{fill:rgb(1;.zqseed:not(g){stroke:blue}}",
        "rect, :is([x=\"{fill:zqseed}\"]){stroke:blue}",
        "rect, [x={fill:zqseed}]{stroke:blue}",
        "rect, .a\\{fill:zqseed\\}{stroke:blue}",
    ] {
        let clean = cleaned(&file(&[
            Part::Sheet(sheet.to_owned()),
            Part::Open("rect".to_owned(), BTreeMap::new()),
        ]));
        assert!(!clean.contains(SEED), "{sheet}\n{clean}");
    }
}

/// Pieces of a sheet in any order. A seed is always part of a selector, with
/// its `{` behind it.
fn broken_sheet() -> impl Strategy<Value = String> {
    let piece = select(
        &[
            "rect",
            "rect{",
            "}",
            ";",
            "{",
            "fill:red",
            "fill:rgb(1,2,3)",
            "stroke:rgb(1",
            "font-family:'a b'",
            "font-family:\"a",
            "stroke:url(#a)",
            " ",
            "\n",
            ",",
            "(",
            ")",
            "[",
            "]",
            "'",
            "\"",
            "/*",
            "*/",
            "\\",
            "!important",
            ".zqseed{",
            ".zqseed {",
            " .zqseed/**/{",
            " .zqseed, rect{",
            " rect:not(.zqseed){",
            " [id=zqseed]{",
            " [id=\"zqseed\"]{",
            "#zqseed{",
            "zqseed{",
        ][..],
    );
    prop::collection::vec(piece, 1..24).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_096))]

    /// The same of every sheet, however broken.
    #[test]
    fn no_sheet_lets_a_selector_out(sheet in broken_sheet()) {
        let clean = cleaned(&file(&[
            Part::Sheet(sheet.clone()),
            Part::Open("rect".to_owned(), BTreeMap::new()),
        ]));
        prop_assert!(!clean.contains(SEED), "{}\n{}", sheet, clean);
    }
}

// Files as drawing programs write them.

/// What no clean file has: every seed holds one of these, and nothing else in
/// the files does.
const SEEDS: [&str; 5] = [SEED, "alice", "bob", "/home", "users\\"];

/// Fills the places of a program's layout: `~note~`, `~path~`, `~word~` for a
/// name without spaces, `~class~` for the same one each time, and the pictures. `forms` says what each is like.
struct Filling<'a> {
    forms: &'a [usize],
    salt: &'a str,
    used: usize,
}

impl Filling<'_> {
    fn form(&mut self, of: usize) -> usize {
        let form = self.forms[self.used % self.forms.len()];
        self.used += 1;
        form % of
    }

    fn plain(&mut self, place: &str) -> String {
        let tag = format!("{SEED}{}{}", self.salt, self.used);
        match place {
            "word" => match self.form(4) {
                0 => tag,
                1 => format!("Alice_x27_s_{tag}"),
                2 => format!("bob-{tag}"),
                _ => format!("Layer_{tag}_Alice"),
            },
            "path" => match self.form(4) {
                0 => format!("/home/alice/{tag}/offer.png"),
                1 => format!("file:///home/bob/{tag}.svg"),
                2 => format!("C:\\Users\\bob\\{tag}.ai"),
                _ => format!("../Alice/{tag}.png"),
            },
            // The one that stands in the file twice.
            "class" => format!("{SEED}{}-Alice", self.salt),
            "note" => match self.form(5) {
                0 => tag,
                1 => format!("Alice & Bob's \"{tag}\" <draft>"),
                2 => format!("for bob\n{tag}"),
                3 => format!("url(#{tag})"),
                _ => format!("Frame / Alice 名前 {tag}"),
            },
            _ => unreachable!("no place is called {place}"),
        }
    }

    fn fill(&mut self, layout: &str) -> String {
        let mut out = String::new();
        for (at, part) in layout.split('~').enumerate() {
            if at % 2 == 0 {
                out.push_str(part);
                continue;
            }
            let filled = match part {
                "png" => STANDARD.encode(png(&self.plain("note"))),
                "jpeg" => STANDARD.encode(jpeg(&self.plain("note"))),
                "gif" => STANDARD.encode(gif(&self.plain("word"))),
                place => escaped(&self.plain(place)),
            };
            out.push_str(&filled);
        }
        out
    }
}

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let pixels = RgbaImage::from_pixel(2, 2, Rgba([9, 99, 199, 255]));
    image::DynamicImage::ImageRgba8(pixels)
        .into_rgb8()
        .write_to(&mut bytes, format)
        .expect("written");
    bytes.into_inner()
}

/// A PNG with an author and a packet of XMP.
fn png(seed: &str) -> Vec<u8> {
    let mut png = Png::from_bytes(picture(image::ImageFormat::Png).into()).expect("a PNG");
    let author = format!("Author\0{seed}").into_bytes();
    let packet = format!("XML:com.adobe.xmp\0\0\0\0\0<x>{seed}</x>").into_bytes();
    let chunks = png.chunks_mut();
    chunks.insert(1, PngChunk::new(*b"tEXt", author.into()));
    chunks.insert(2, PngChunk::new(*b"iTXt", packet.into()));
    png.encoder().bytes().to_vec()
}

/// A JPEG with a comment.
fn jpeg(seed: &str) -> Vec<u8> {
    let mut jpeg = Jpeg::from_bytes(picture(image::ImageFormat::Jpeg).into()).expect("a JPEG");
    let comment = JpegSegment::new_with_contents(markers::COM, seed.as_bytes().to_vec().into());
    jpeg.segments_mut().insert(1, comment);
    jpeg.encoder().bytes().to_vec()
}

/// A GIF of one pixel with a comment.
fn gif(seed: &str) -> Vec<u8> {
    let length = u8::try_from(seed.len()).expect("a short comment");
    let head = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff";
    let comment = [&[0x21, 0xfe, length], seed.as_bytes(), &[0]].concat();
    let pixel = b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b";
    [&head[..], &comment, pixel].concat()
}

/// As Inkscape 1.3 writes its own format.
const INKSCAPE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) ~word~ -->
<svg
   width="210mm" height="297mm" viewBox="0 0 210 297" version="1.1" id="~word~"
   inkscape:version="1.3.2 (091e20e, 2023-11-25, custom)"
   sodipodi:docname="~note~"
   sodipodi:docbase="~path~"
   inkscape:export-filename="~path~"
   inkscape:export-xdpi="96" inkscape:export-ydpi="96" xml:space="preserve"
   xml:base="~path~"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns:xlink="http://www.w3.org/1999/xlink"
   xmlns="http://www.w3.org/2000/svg"
   xmlns:svg="http://www.w3.org/2000/svg"
   xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
   xmlns:cc="http://creativecommons.org/ns#"
   xmlns:dc="http://purl.org/dc/elements/1.1/">
  <title id="title1">~note~</title>
  <desc id="desc1">~note~</desc>
  <sodipodi:namedview id="namedview7" pagecolor="#ffffff" bordercolor="#000000"
     inkscape:document-units="mm" inkscape:window-width="1920" inkscape:window-x="0"
     inkscape:current-layer="~word~">
    <inkscape:page x="0" y="0" width="210" height="297" id="page2" inkscape:label="~note~" />
    <sodipodi:guide position="10,20" orientation="1,0" id="guide1" inkscape:label="~note~" />
    <inkscape:grid type="xygrid" id="grid1" />
  </sodipodi:namedview>
  <metadata id="metadata5"><rdf:RDF><cc:Work rdf:about="~path~">
    <dc:title>~note~</dc:title><dc:date>2026-05-04</dc:date>
    <dc:creator><cc:Agent><dc:title>~note~</dc:title></cc:Agent></dc:creator>
    <dc:rights><cc:Agent><dc:title>~note~</dc:title></cc:Agent></dc:rights>
    <dc:publisher><cc:Agent><dc:title>~note~</dc:title></cc:Agent></dc:publisher>
    <dc:contributor><cc:Agent><dc:title>~note~</dc:title></cc:Agent></dc:contributor>
    <dc:identifier>~path~</dc:identifier><dc:source>~path~</dc:source>
    <dc:relation>~path~</dc:relation><dc:coverage>~note~</dc:coverage>
    <dc:description>~note~</dc:description>
    <dc:subject><rdf:Bag><rdf:li>~note~</rdf:li></rdf:Bag></dc:subject>
    <cc:license rdf:resource="~path~" />
  </cc:Work></rdf:RDF></metadata>
  <defs id="defs2">
    <inkscape:path-effect effect="spiro" id="~word~" is_visible="true" lpeversion="1" />
    <inkscape:perspective sodipodi:type="inkscape:persp3d" id="~word~" />
    <linearGradient id="linearGradient12" inkscape:label="~note~" inkscape:swatch="solid">
      <stop style="stop-color:#ff0000;stop-opacity:1;" offset="0" id="~word~" />
    </linearGradient>
    <linearGradient inkscape:collect="always" xlink:href="#linearGradient12"
       id="linearGradient14" x1="0" y1="0" x2="10" y2="0" gradientUnits="userSpaceOnUse" />
    <linearGradient id="~word~"><stop offset="0" /></linearGradient>
    <font horiz-adv-x="1024" id="~word~"><font-face font-family="~note~" /></font>
    <script id="script1" xlink:href="~path~">/* ~note~ */</script>
    <style id="style1">/* ~note~ */ .~class~ { fill: #123456 } @import url("~word~.css");</style>
  </defs>
  <g inkscape:label="~note~" inkscape:groupmode="layer" id="~word~" sodipodi:insensitive="true"
     style="display:inline;-inkscape-stroke-label:'~word~'">
    <title>~note~</title><desc>~note~</desc>
    <path style="fill:url(#linearGradient14);stroke:#000000;-inkscape-stroke:none"
       d="M 10,10 C 20,20 30,20 40,10" id="~word~" sodipodi:nodetypes="cc" sodipodi:type="~word~"
       inkscape:connector-curvature="0" inkscape:original-d="M 10,10 40,10"
       inkscape:path-effect="#~word~" aria-label="~note~" inkscape:label="~note~"
       inkscape:export-filename="~path~" onclick="alert('~word~')" onload="~note~" />
    <image xlink:href="~path~" sodipodi:absref="~path~" id="~word~" x="1" y="2"
       width="30" height="20" preserveAspectRatio="none" />
    <image xlink:href="data:image/png;base64,~png~" id="~word~" width="31" height="20" />
    <image xlink:href="data:image/jpeg;base64,
~jpeg~" id="image3" width="32" height="20" inkscape:svg-dpi="96" />
    <text xml:space="preserve" id="~word~" x="5" y="50" inkscape:label="~note~"
       style="font-size:10px;font-family:Cantarell;-inkscape-font-specification:'~word~, Bold'"
       ><tspan sodipodi:role="line" id="~word~" x="5" y="50">Visible words</tspan></text>
    <flowRoot id="flowRoot1"><flowRegion><rect width="1" /></flowRegion>
      <flowPara>~note~</flowPara></flowRoot>
    <a xlink:href="~path~" xlink:title="~note~" target="~word~" id="~word~"
       ><rect width="33" height="20" class="~class~" data-note="~note~" /></a>
    <use xlink:href="#image3" x="40" xlink:role="~path~" />
  </g>
  <!-- ~word~ -->
</svg>
<!-- ~word~ -->
"##;
const INKSCAPE_DRAWN: &[&str] = &[
    "viewBox=\"0 0 210 297\"",
    "<linearGradient id=\"linearGradient12\"",
    "xlink:href=\"#linearGradient12\"",
    "url(#linearGradient14)",
    "<linearGradient id=\"linearGradient14\"",
    "d=\"M 10,10 C 20,20 30,20 40,10\"",
    "font-family:Cantarell",
    "Visible words",
    "<rect width=\"33\" height=\"20\" style=\"fill:#123456\"/>",
    "<image id=\"image3\"",
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "xlink:href=\"#image3\"",
];

/// As Illustrator writes one: both by "Save As", with its own data kept in the
/// file, and by "Export", with classes and `data-name`.
const ILLUSTRATOR: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<?xml-stylesheet type="text/css" href="~path~" ?>
<!-- Generator: Adobe Illustrator 27.0.1, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_extend "http://ns.adobe.com/Extensibility/1.0/">
	<!ENTITY ns_ai "http://ns.adobe.com/AdobeIllustrator/10.0/">
	<!ENTITY ns_graphs "http://ns.adobe.com/Graphs/1.0/">
	<!ENTITY ns_vars "http://ns.adobe.com/Variables/1.0/">
	<!ENTITY ns_sfw "http://ns.adobe.com/SaveForWeb/1.0/">
	<!ENTITY ns_svg "http://www.w3.org/2000/svg">
	<!ENTITY who "~word~">
]>
<svg version="1.1" id="~word~" xmlns:x="&ns_extend;" xmlns:i="&ns_ai;" xmlns:graph="&ns_graphs;"
	 xmlns="&ns_svg;" xmlns:xlink="http://www.w3.org/1999/xlink" x="0px" y="0px"
	 viewBox="0 0 100 100" style="enable-background:new 0 0 100 100;" xml:space="preserve"
	 data-name="~note~">
<style type="text/css">
	.st0{fill:#FF0000;stroke:#000000;stroke-miterlimit:10;}
	.st1{fill:url(#SVGID_1_);}
	.st2{font-family:'MyriadPro-Regular';}
	.~class~{stroke-width:3;}
	#~class~{opacity:0.25;}
	.st3{clip-path:url(#SVGID_3_);mask-image:url(~word~.png);--~word~:1;}
	.st4{fill:url("~word~.svg#a");}
</style>
<title>~note~</title>
<desc>~note~</desc>
<switch>
	<foreignObject requiredExtensions="&ns_ai;" x="0" y="0" width="1" height="1">
		<i:aipgfRef  xlink:href="#adobe_illustrator_pgf">
		</i:aipgfRef>
	</foreignObject>
	<g i:extraneous="self">
		<metadata>
			<variableSets  xmlns="&ns_vars;"><variableSet  varSetName="~note~" locked="none">
				<variables></variables>
				<v:sampleDataSets  xmlns:v="&ns_vars;" xmlns="http://ns.adobe.com/GenericCustomNamespace/1.0/"
				>~note~</v:sampleDataSets>
			</variableSet></variableSets>
			<sfw  xmlns="&ns_sfw;"><slices>~note~</slices><sliceSourceBounds  height="1"/></sfw>
			<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
			<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.1-c000 ~note~">
				<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description
				 xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/"
				 xmlns:stRef="http://ns.adobe.com/xap/1.0/sType/ResourceRef#"
				 rdf:about="~path~" stRef:filePath="~path~">
					<xmp:CreatorTool>Adobe Illustrator 27.0 (Macintosh) ~note~</xmp:CreatorTool>
					<xmp:CreateDate>2026-05-04T10:00:00+02:00</xmp:CreateDate>
					<dc:creator><rdf:Seq><rdf:li>~note~ &who;</rdf:li></rdf:Seq></dc:creator>
				</rdf:Description></rdf:RDF>
			</x:xmpmeta>
			<?xpacket end="w"?>
		</metadata>
		<g id="~word~" i:layer="yes" i:dimmedPercent="50" i:rgbTrio="#4F008000FFFF" i:name="~note~"
			 data-name="~note~">
			<g id="~word~_1_" data-name="~note~">
				<rect id="~word~" x="10" y="10" class="st0" width="31" height="30" i:knockout="Off"/>
				<linearGradient id="SVGID_1_" gradientUnits="userSpaceOnUse" x1="1" y1="1" x2="9" y2="1">
					<stop  offset="0" style="stop-color:#FFFFFF"/>
					<stop  offset="1" style="stop-color:#000000"/>
				</linearGradient>
				<circle id="~class~" class="st1 ~class~" cx="50" cy="50" r="20"/>
				<defs><path id="SVGID_2_" d="M1,2h3v4H1V2z"/><path id="~word~" d="M9,9"/></defs>
				<clipPath id="SVGID_3_"><use xlink:href="#SVGID_2_"  style="overflow:visible;"/></clipPath>
				<g class="st3"><polygon class="st4" points="1,2 3,4 5,6"/></g>
				<image style="overflow:visible;" width="7" height="8" id="~word~"
					 xlink:href="~path~"  transform="matrix(1 0 0 1 2 3)"/>
				<image width="17" height="18" xlink:href="data:image/jpeg;base64,~jpeg~"/>
				<image width="27" height="18" xlink:href="data:image/gif;base64,~gif~"/>
				<text transform="matrix(1 0 0 1 20 20)" class="st2" id="~word~">Shown letters</text>
				<a xlink:href="~path~" ><path d="M7,8L9,10"/></a>
				<graph:data graph:title="~note~">~note~</graph:data>
			</g>
		</g>
		<g requiredExtensions="~path~"><path d="M0,1"/></g>
	</g>
</switch>
<i:aipgf  id="adobe_illustrator_pgf" i:pgfEncoding="zstd/base64" i:pgfVersion="24">
	<![CDATA[
	~word~
	]]>
</i:aipgf>
</svg>
"##;
const ILLUSTRATOR_DRAWN: &[&str] = &[
    "viewBox=\"0 0 100 100\"",
    "width=\"31\" height=\"30\"",
    "stroke-miterlimit:10",
    "<linearGradient id=\"SVGID_1_\"",
    "style=\"fill:url(#SVGID_1_);stroke-width:3;opacity:0.25\"/>",
    "<path id=\"SVGID_2_\"",
    "<clipPath id=\"SVGID_3_\"",
    "clip-path:url(#SVGID_3_)",
    "points=\"1,2 3,4 5,6\"",
    "matrix(1 0 0 1 2 3)",
    "data:image/jpeg;base64,",
    "data:image/gif;base64,",
    "MyriadPro-Regular",
    "Shown letters",
    "M7,8L9,10",
    "requiredExtensions=\"\"",
];

/// As Figma exports one with the names of its layers.
const FIGMA: &str = r##"<svg width="375" height="812" viewBox="0 0 375 812" fill="none" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
<title>~note~</title>
<desc>~note~</desc>
<g id="~note~" clip-path="url(#clip0_1_2)">
<rect width="375" height="812" fill="white"/>
<g id="~note~" filter="url(#filter0_d_1_2)" data-figma-bg-blur-radius="4">
<rect id="~note~" x="20" y="20" width="335" height="100" rx="8" fill="url(#pattern0_1_2)"/>
</g>
<foreignObject x="-4" y="-4" width="8" height="8"><div xmlns="http://www.w3.org/1999/xhtml" style="backdrop-filter:blur(2px);clip-path:url(#bgblur_1_1_2_clip_path)" title="~note~">~note~</div></foreignObject>
<mask id="mask0_1_2" style="mask-type:alpha" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
<rect id="~note~" width="24" height="24" fill="#D9D9D9"/>
</mask>
<g id="~note~" mask="url(#mask0_1_2)" style="mix-blend-mode:multiply">
<path id="~note~" d="M12 2L2 7L12 12" stroke="url(#paint0_linear_1_2)" stroke-width="2" style="stroke:color(display-p3 0.1 0.2 0.3);stroke-opacity:1;"/>
<path id="Vector" d="M1 1V3" fill="black" data-figma-gradient-fill="~note~"/>
</g>
<text id="~note~" fill="black" xml:space="preserve" style="white-space: pre" font-family="Inter" font-size="16" letter-spacing="0em"><tspan x="20" y="200.5">Seen label</tspan></text>
<a id="~note~" href="~path~" target="_blank"><rect width="5" height="6" fill="black"/></a>
<use id="~note~" href="~path~"/>
</g>
<defs>
<filter id="filter0_d_1_2" x="16" y="20" width="343" height="108" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
<feFlood flood-opacity="0" result="BackgroundImageFix"/>
<feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 0 0" result="hardAlpha"/>
<feOffset dy="4"/>
<feGaussianBlur stdDeviation="2"/>
<feBlend mode="normal" in2="BackgroundImageFix" result="effect1_dropShadow_1_2"/>
<feImage href="~path~" result="no"/>
</filter>
<pattern id="pattern0_1_2" patternContentUnits="objectBoundingBox" width="1" height="1">
<use xlink:href="#image0_1_2" transform="scale(0.01)"/>
</pattern>
<clipPath id="bgblur_1_1_2_clip_path" transform="translate(4 4)"><rect width="1" height="1"/></clipPath>
<linearGradient id="paint0_linear_1_2" x1="12" y1="2" x2="12" y2="12" gradientUnits="userSpaceOnUse">
<stop stop-color="#111111"/>
<stop offset="1" stop-color="#EEEEEE" stop-opacity="0"/>
</linearGradient>
<clipPath id="clip0_1_2">
<rect width="375" height="812" fill="white"/>
</clipPath>
<image id="image0_1_2" data-name="~path~" width="100" height="100" preserveAspectRatio="none" xlink:href="data:image/png;base64,~png~"/>
</defs>
</svg>
"##;
const FIGMA_DRAWN: &[&str] = &[
    "clip-path=\"url(#clip0_1_2)\"",
    "<clipPath id=\"clip0_1_2\"",
    "<filter id=\"filter0_d_1_2\"",
    "result=\"BackgroundImageFix\"",
    "<pattern id=\"pattern0_1_2\"",
    "<image id=\"image0_1_2\"",
    "data:image/png;base64,",
    "<mask id=\"mask0_1_2\"",
    "mask-type:alpha",
    "mix-blend-mode:multiply",
    "stroke=\"url(#paint0_linear_1_2)\"",
    "stroke:color(display-p3 0.1 0.2 0.3)",
    "d=\"M12 2L2 7L12 12\"",
    "font-family=\"Inter\"",
    "Seen label",
];

/// A text in lower case, without the letters of its pictures, which can spell
/// anything. [`is_clean_picture`] looks into those.
fn without_pictures(text: &str) -> String {
    let mut parts = text.split(";base64,");
    let mut left = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        left.push_str(part.split_once('"').map_or("", |(_, rest)| rest));
    }
    left.to_lowercase()
}

/// Sends `file` in each way there is and looks at what would be uploaded.
fn goes_without_its_seeds(file: &str, drawn: &[&str]) -> Result<(), TestCaseError> {
    let before = examine(file.as_bytes());
    prop_assert_eq!(before.sniffed.mime, Some(MimeKey::Svg));
    prop_assert!(before.inventory.parse_ok && !before.inventory.findings.is_empty());

    let shown = cleaned(file);
    for (original_quality, can_be_drawn) in
        [(true, true), (true, false), (false, false), (false, true)]
    {
        let settings = Settings {
            strip: true,
            original_quality,
            unstrippable: Unstrippable::Ask,
            max_dimension: 2048,
            jpeg_quality: 85,
        };
        let pixels = can_be_drawn.then(|| Pixels {
            image: RgbaImage::from_pixel(16, 8, Rgba([0, 0, 0, 90])),
            own_side: Some(20),
        });
        let item = Prepared::with(file.as_bytes().to_vec(), &settings, pixels)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let found = item.inventory();
        prop_assert!(found.parse_ok && found.findings.is_empty());
        if can_be_drawn && !original_quality {
            prop_assert_eq!(item.done(), Done::ReEncoded);
            prop_assert_eq!(item.mime_type(), "image/webp");
            let bytes = String::from_utf8_lossy(item.bytes()).to_lowercase();
            prop_assert!(!bytes.contains(SEED));
            continue;
        }
        prop_assert_eq!(item.done(), Done::Processed);
        prop_assert_eq!(
            item.bytes(),
            shown.as_bytes(),
            "the review shows another file"
        );
        prop_assert_eq!(item.thumbnail().is_some(), can_be_drawn);
    }

    let words = without_pictures(&shown);
    for seed in SEEDS {
        prop_assert!(!words.contains(seed), "{seed} is left\n{shown}");
    }
    for program in [
        "inkscape",
        "sodipodi",
        "adobe",
        "illustrator",
        "data-",
        "figma",
        "<!",
        "<?",
    ] {
        prop_assert!(!words.contains(program), "{program} is left\n{shown}");
    }
    for part in drawn {
        prop_assert!(shown.contains(part), "{part} is gone\n{shown}");
    }
    is_clean(&parsed(&shown))?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever stands in the places that a program has for names, paths and
    /// notes, none of it goes out, and what is drawn does.
    #[test]
    fn a_programs_file_goes_without_what_it_says_of_the_user(
        forms in prop::collection::vec(0_usize..60, 1..80),
        salt in "[a-z0-9]{6}",
    ) {
        for (layout, places, drawn) in [
            (INKSCAPE, 60, INKSCAPE_DRAWN),
            (ILLUSTRATOR, 30, ILLUSTRATOR_DRAWN),
            (FIGMA, 15, FIGMA_DRAWN),
        ] {
            let mut filling = Filling { forms: &forms, salt: &salt, used: 0 };
            let file = filling.fill(layout);
            prop_assert!(filling.used >= places, "{} places", filling.used);
            goes_without_its_seeds(&file, drawn)?;
            // As Windows ends its lines.
            goes_without_its_seeds(&file.replace('\n', "\r\n"), drawn)?;
        }
    }
}
