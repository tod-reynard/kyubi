// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An SVG the user sends (D1375): which file is one, what a clean one holds,
//! and what is sent of it. That a clean one draws as it did is tested where
//! drawings are made (`kyubi-decoder`, `tests/it/own_svg.rs`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{Rgba, RgbaImage};
use img_parts::png::{Png, PngChunk};
use kyubi_core::attachment::{FindingKind, MimeKey, Stem, Unstrippable};
use kyubi_media::{Done, Pixels, Prepared, Settings, examine, sniff, to_draw};

fn settings(strip: bool, original_quality: bool) -> Settings {
    Settings {
        strip,
        original_quality,
        unstrippable: Unstrippable::Ask,
        max_dimension: 2048,
        jpeg_quality: 85,
    }
}

/// `body` in an SVG element of 20 by 10.
fn svg(body: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"20\" height=\"10\">{body}</svg>"
    )
}

/// The clean file that is made of `file`.
fn cleaned(file: &str) -> String {
    let clean = to_draw(file.as_bytes(), true).expect("an SVG that can be read");
    String::from_utf8(clean.into_owned()).expect("text")
}

fn kinds(file: &[u8]) -> Vec<FindingKind> {
    let found = examine(file).inventory;
    assert!(found.parse_ok);
    found.findings.iter().map(|found| found.kind).collect()
}

/// A file as Inkscape writes one, with what it keeps for itself.
const INKSCAPE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="20" height="10" viewBox="0 0 20 10" version="1.1" id="svg5"
   inkscape:version="1.3 (0e150ed, 2023-07-21)" sodipodi:docname="Nils Holm offer.svg"
   inkscape:export-filename="/home/alice/Documents/offer.png"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns:xlink="http://www.w3.org/1999/xlink"
   xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
   xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmlns="http://www.w3.org/2000/svg">
  <title id="title1">Offer for Nils</title>
  <sodipodi:namedview id="namedview7" pagecolor="#ffffff"/>
  <metadata id="m"><rdf:RDF><dc:creator>Nils Holm</dc:creator><dc:date>2026-05-04</dc:date></rdf:RDF></metadata>
  <defs id="defs2"><linearGradient id="fade"><stop offset="0" stop-color="red"/></linearGradient></defs>
  <style id="sheet">/* Nils */ .secret-layer { fill: url(#fade); } .never { fill: url(https://example.org/x) }</style>
  <g inkscape:label="Nils notes" id="nils-layer" class="secret-layer" onclick="alert(1)">
    <desc>drawn by Nils</desc>
    <rect width="5" height="5" style="stroke:#000;-inkscape-stroke:none"/>
    <use xlink:href="#shape" x="3"/>
    <image xlink:href="file:///home/alice/photo.png" width="2" height="2"/>
  </g>
  <path id="shape" d="M0 0H5"/>
  <script>alert("Nils")</script>
  <text x="1" y="9">Hello &amp; <tspan>bye</tspan></text>
</svg>"##;

/// Well-formed XML with the root `svg` is an SVG where the user sends it,
/// whatever stands before the root. A received file is a text as before.
#[test]
fn which_file_is_an_svg() {
    let prefixed = "<s:svg xmlns:s=\"http://www.w3.org/2000/svg\"><s:g/></s:svg>";
    let declared = "\u{feff}<?xml version=\"1.0\"?>\n<!-- a > b -->\n\
         <!DOCTYPE svg [ <!ENTITY ns \"http://www.w3.org/2000/svg\"> ] >\n<svg xmlns=\"&ns;\"/>";
    for file in [&svg(""), "<svg/>", prefixed, declared, INKSCAPE] {
        let sniffed = examine(file.as_bytes()).sniffed;
        assert_eq!(sniffed.mime, Some(MimeKey::Svg), "{file}");
        assert!(matches!(sniffed.stem, Stem::Image));
        assert_eq!(sniff(file.as_bytes()).mime, Some(MimeKey::Text));
    }
    for file in [
        "<svg>",
        "<svg></g></svg>",
        "<html><svg/></html>",
        "<svgs/>",
        "<svg xmlns=\"urn:other\"/>",
        "text with <svg/>",
        "{ \"svg\": 1 }",
        "<!-- <svg/>",
        "<",
        "",
    ] {
        let sniffed = examine(file.as_bytes()).sniffed;
        assert_ne!(sniffed.mime, Some(MimeKey::Svg), "{file}");
        assert!(to_draw(file.as_bytes(), true).is_none());
    }
}

/// Nothing another program or the user wrote beside the drawing is left, and
/// the drawing is.
#[test]
fn a_clean_file_holds_the_drawing_and_nothing_beside_it() {
    let clean = cleaned(INKSCAPE);
    assert_eq!(
        clean,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"20\" height=\"10\" viewBox=\"0 0 20 10\">\
         <defs><linearGradient id=\"fade\"><stop offset=\"0\" stop-color=\"red\"/></linearGradient></defs>\
         <g style=\"fill:url(#fade)\">\
         <rect width=\"5\" height=\"5\" style=\"stroke:#000\"/>\
         <use xlink:href=\"#shape\" x=\"3\"/><image width=\"2\" height=\"2\"/></g>\
         <path id=\"shape\" d=\"M0 0H5\"/>\
         <text x=\"1\" y=\"9\">Hello &amp; <tspan>bye</tspan></text></svg>"
    );
    let found = kinds(INKSCAPE.as_bytes());
    for kind in [
        FindingKind::Person,
        FindingKind::Time,
        FindingKind::Software,
        FindingKind::Embedded,
    ] {
        assert!(found.contains(&kind));
    }
    assert!(kinds(clean.as_bytes()).is_empty());
    assert_eq!(cleaned(&clean), clean, "a clean file stays as it is");
}

/// Each way to name something outside the file goes.
#[test]
fn nothing_outside_the_file_is_named() {
    for body in [
        "<rect fill=\"url(https://example.org/a)\"/>",
        "<rect style=\"fill:url('https://example.org/a')\"/>",
        "<style>@import url(https://example.org/a); rect{fill:URL(https://example.org/a)}</style><rect/>",
        "<style>@font-face{font-family:x;src:url(https://example.org/a)}</style>",
        "<image href=\"https://example.org/a\"/>",
        "<image href=\"data:image/svg+xml;base64,PHN2Zy8+example.org\"/>",
        "<use href=\"https://example.org/a#b\"/>",
        "<a href=\"https://example.org/a\"><rect/></a>",
        "<foreignObject><p>example.org</p></foreignObject>",
        "<set attributeName=\"href\" to=\"https://example.org/a\"/>",
        "<switch><g requiredExtensions=\"https://example.org/a\"/></switch>",
        "<?xml-stylesheet href=\"https://example.org/a\"?>",
        "<g xml:base=\"https://example.org/a\"/>",
    ] {
        let file = svg(body);
        assert!(!cleaned(&file).contains("example.org"), "{body}");
        assert!(!kinds(file.as_bytes()).is_empty(), "{body}");
    }
}

/// A value is written so that it is read back as it was, and nothing in it
/// becomes an element or an attribute.
#[test]
fn what_is_kept_is_read_back_as_it_was() {
    let file = svg(
        "<text font-family=\"&quot;&lt;rect/&gt;&quot; &amp; 'a'\">&lt;script/&gt; ]]&gt; &amp;amp;</text>\
         <text xml:space=\"preserve\"> <![CDATA[<b> & c]]>\n</text>\
         <text font-family=\"a&#10;b&#9;c\">&#13;</text>",
    );
    let clean = cleaned(&file);
    assert!(!clean.contains("<script") && !clean.contains("<rect"));
    assert!(clean.contains("&lt;b&gt; &amp; c\n</text>"));
    assert!(clean.contains("a&#10;b&#9;c"));
    assert_eq!(cleaned(&clean), clean);
}

/// The declarations of a style sheet are written where they apply, in the
/// order that decides which one holds.
#[test]
fn a_style_sheet_is_written_into_its_elements() {
    let file = svg(
        "<style type=\"text/css\">.a{fill:red;stroke:blue} #b.a{fill:green} \
         .a{opacity:.5 !important} g > .a{stroke:none} text{fill:black}</style>\
         <style type=\"text/plain\">.a{fill:pink}</style>\
         <rect class=\"a\"/><g><rect id=\"b\" class=\"a\" style=\"stroke:red;opacity:1\"/></g>",
    );
    let clean = cleaned(&file);
    assert!(
        clean.contains("<rect style=\"fill:red;stroke:blue;opacity:.5 !important\"/>"),
        "{clean}"
    );
    assert!(
        clean.contains(
            "<g><rect style=\"opacity:.5 !important;fill:green;stroke:red;opacity:1\"/></g>"
        ),
        "{clean}"
    );
}

/// An embedded picture is cleaned as a file of its own. What only says that it
/// is one goes.
#[test]
fn an_embedded_picture_is_cleaned_too() {
    let mut png = std::io::Cursor::new(Vec::new());
    RgbaImage::from_pixel(2, 2, Rgba([9, 9, 9, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("written");
    let png = png.into_inner();
    let mut named = Png::from_bytes(png.clone().into()).expect("a PNG");
    let text = PngChunk::new(*b"tEXt", b"Author\0Nils Holm".as_slice().into());
    named.chunks_mut().insert(1, text);
    let named = named.encoder().bytes();
    let place = |bytes: &[u8]| {
        svg(&format!(
            "<image href=\"data:image/jpeg;base64,{}\"/>",
            STANDARD.encode(bytes)
        ))
    };
    let clean = cleaned(&place(&named));
    let address = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    assert!(clean.contains(&address), "{clean}");
    assert!(kinds(place(&named).as_bytes()).contains(&FindingKind::Embedded));
    assert!(kinds(clean.as_bytes()).is_empty());
    for not in [&b"<svg onload='x'/>"[..], b"%PDF-1.7", b"", &png[..40]] {
        let clean = cleaned(&place(not));
        assert!(clean.contains("<image/>"), "{clean}");
    }
}

fn drawn(alpha: u8) -> Pixels {
    Pixels {
        image: RgbaImage::from_pixel(800, 400, Rgba([0, 0, 0, alpha])),
        own_side: Some(20),
    }
}

/// By default a picture goes out, on white and never a JPEG. At original
/// quality the clean file does, with a small picture, and with cleaning off
/// the file as it is, once its findings are confirmed.
#[test]
fn what_is_sent_of_an_svg() {
    let file = INKSCAPE.as_bytes().to_vec();
    let item = Prepared::with(file.clone(), &settings(true, false), Some(drawn(0)));
    let item = item.expect("made");
    assert_eq!(
        (item.done(), item.mime_type()),
        (Done::ReEncoded, "image/webp")
    );
    assert_eq!(item.dimensions(), Some((800, 400)));
    assert_eq!(item.kept_name("offer.svg"), "offer.webp");
    assert!(item.thumbnail().is_none() && item.inventory().findings.is_empty());
    let pixels = image::load_from_memory(item.bytes())
        .expect("a picture")
        .into_rgba8();
    assert_eq!(pixels.get_pixel(3, 3), &Rgba([255, 255, 255, 255]));

    let item = Prepared::with(file.clone(), &settings(true, true), Some(drawn(128)));
    let item = item.expect("made");
    assert_eq!(
        (item.done(), item.mime_type()),
        (Done::Processed, "image/svg+xml")
    );
    assert_eq!(
        item.dimensions(),
        Some((20, 10)),
        "the size it gives itself"
    );
    assert_eq!(item.bytes(), cleaned(INKSCAPE).as_bytes());
    let small = item.thumbnail().expect("a small picture");
    assert_eq!(small.dimensions, (800, 400));
    assert_eq!(sniff(&small.bytes).mime, Some(MimeKey::Webp));
    assert!(item.inventory().findings.is_empty());

    for original_quality in [false, true] {
        let item = Prepared::with(
            file.clone(),
            &settings(false, original_quality),
            Some(drawn(255)),
        );
        let item = item.expect("made");
        assert_eq!(
            (item.done(), item.mime_type()),
            (Done::Ask, "image/svg+xml")
        );
        assert_eq!(item.bytes(), file);
        assert!(item.thumbnail().is_some());
    }
}

/// One that kyubi can't draw goes as a file, and as no picture to any program
/// on the way, but clean.
#[test]
fn one_that_cannot_be_drawn_goes_as_a_clean_file() {
    for original_quality in [false, true] {
        let item = Prepared::new(
            INKSCAPE.as_bytes().to_vec(),
            &settings(true, original_quality),
        );
        let item = item.expect("made");
        assert!(matches!(item.sniffed().stem, Stem::File));
        assert_eq!(
            (item.done(), item.mime_type()),
            (Done::Processed, "application/xml")
        );
        assert_eq!(item.bytes(), cleaned(INKSCAPE).as_bytes());
        assert_eq!(
            (item.dimensions(), item.thumbnail().is_none()),
            (None, true)
        );
    }
}

/// Files made to take this process's memory or time are not read, in no time,
/// and nothing of them goes out as if they were clean.
#[test]
fn a_file_that_asks_for_too_much_is_not_read() {
    let begun = std::time::Instant::now();
    let entity = format!(
        "<!DOCTYPE svg [<!ENTITY a \"{}\">]><svg>{}</svg>",
        "a".repeat(1 << 20),
        "&a;".repeat(1 << 16)
    );
    // Each `g` looks at all those above it, for each part of the selector.
    let deep = svg(&format!(
        "<style>a {} rect{{fill:red}}</style>{}<rect/>{}",
        "g ".repeat(12),
        "<g>".repeat(900),
        "</g>".repeat(900)
    ));
    let many = svg(&format!(
        "<style>{}</style>{}",
        "rect{font-family:abcdefgh!important}".repeat(3000),
        "<rect/>".repeat(3000)
    ));
    let large = svg(&"<g/>".repeat(3 << 20));
    for (name, file) in [
        ("entity", entity),
        ("deep", deep),
        ("many", many),
        ("large", large),
    ] {
        let examined = examine(file.as_bytes());
        assert_eq!(examined.sniffed.mime, Some(MimeKey::Svg), "{name}");
        assert!(!examined.inventory.parse_ok, "{name}");
        assert!(to_draw(file.as_bytes(), true).is_none(), "{name}");
    }
    assert!(begun.elapsed().as_secs() < 60);
}

/// A file as deep as a parser allows is written without recursion.
#[test]
fn a_deep_file_is_cleaned() {
    let deep = svg(&format!("{}{}", "<g>".repeat(900), "</g>".repeat(900)));
    assert!(cleaned(&deep).ends_with("</g></g></svg>"));
}
