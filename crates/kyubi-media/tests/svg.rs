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
    String::from_utf8(clean.0.into_owned()).expect("text")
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

/// A damaged SVG is one that can't be read, and no text in which nothing was
/// found: it can hold all that a whole one does. The core gives no permit for
/// one (Q141).
#[test]
fn a_damaged_svg_is_not_taken_for_a_text() {
    let path = "inkscape:export-filename=\"/home/alice/a.png\"";
    let wide = |file: &str, unit: fn(u16) -> [u8; 2]| -> Vec<u8> {
        file.encode_utf16().flat_map(unit).collect()
    };
    for file in [
        b"<svg>".to_vec(),
        b"<svg></g></svg>".to_vec(),
        b"<svg/>\nand a note".to_vec(),
        b"<svg".to_vec(),
        format!("<svg {path}/>").into_bytes(),
        format!("<svg {path}>&unknown;</svg>").into_bytes(),
        format!("\n<?xml version=\"1.0\"?>\n<svg {path}/>").into_bytes(),
        format!("<!DOCTYPE svg [ %other; ]><svg {path}/>").into_bytes(),
        b"<!DOCTYPE svg [ <!ENTITY a \"b\"".to_vec(),
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><svg id=\"\xe9\"/>".to_vec(),
        wide("<svg/>", u16::to_le_bytes),
        wide("\u{feff}<svg/>", u16::to_le_bytes),
        wide("\u{feff}<?xml version=\"1.0\"?><svg/>", u16::to_be_bytes),
    ] {
        let shown = String::from_utf8_lossy(&file);
        let examined = examine(&file);
        assert_eq!(examined.sniffed.mime, Some(MimeKey::Svg), "{shown}");
        assert!(!examined.inventory.parse_ok, "{shown}");
        assert!(to_draw(&file, true).is_none(), "{shown}");
    }
}

/// What a document type says is put in as XML has it.
#[test]
fn entities_are_put_in() {
    let file = "<?xml version=\"1.0\"?>\n<!DOCTYPE svg PUBLIC \"a > [b\" 'c' [\n\
         <!-- ]> \" --> <?a ]> ?> <!ELEMENT a ANY>\n\
         <!ENTITY ns \"http://www.w3.org/2000/svg\">\n\
         <!ENTITY words 'x]y > \"z\"'> <!ENTITY words \"not this\">\n\
         <!ENTITY unused \"&words;\"> ] >\n\
         <svg xmlns=\"&ns;\"><text font-family=\"&words;\">&words; &amp; &#65;\
         <![CDATA[&words;]]></text></svg>";
    let clean = cleaned(file);
    let words =
        "<text font-family=\"x]y &gt; &quot;z&quot;\">x]y &gt; \"z\" &amp; A&amp;words;</text>";
    assert!(clean.contains(words), "{clean}");
    assert!(!clean.contains("DOCTYPE"), "{clean}");
    for refused in ["&unused;", "&unknown;", "&words"] {
        let file = file.replace("&#65;", refused);
        assert!(to_draw(file.as_bytes(), true).is_none(), "{refused}");
    }
}

/// Whatever cleaning leaves out is a finding, so that the user is asked about it
/// where nothing is cleaned.
#[test]
fn what_is_left_out_is_found() {
    let png = {
        let image = RgbaImage::new(1, 1);
        let mut bytes = Vec::new();
        let format = image::ImageFormat::Png;
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("it is written");
        base64::Engine::encode(&STANDARD, bytes)
    };
    let image = |head: &str| format!("<image href=\"data:{head},{png}\"/>");
    for plain in [
        "<rect style=\"fill:red;stroke:blue !important; \"/>",
        "<rect style=\"fill:red ;\"/>",
        "<rect style=\"fill:red!important\"/>",
        "<rect/>",
        &image("image/png;base64"),
    ] {
        assert_eq!(kinds(svg(plain).as_bytes()), [], "{plain}");
    }
    for (body, kind) in [
        (
            "<g xmlns:x=\"file:///home/alice/offer\"/>",
            FindingKind::Person,
        ),
        ("<g xmlns:x=\"urn:offer\"/>", FindingKind::Embedded),
        (
            "<g xmlns:alice=\"http://www.w3.org/2000/svg\"/>",
            FindingKind::Embedded,
        ),
        (
            &image("image/png;name=/home/alice/x.png;base64"),
            FindingKind::Person,
        ),
        (
            "<rect style=\"fill:red;?/home/alice\"/>",
            FindingKind::Person,
        ),
        ("<rect style=\"/home/alice\"/>", FindingKind::Person),
        (
            "<rect style=\"fill:red!important layer\"/>",
            FindingKind::Embedded,
        ),
        (
            "<rect style=\"font-family:secret;font-family:a\"/>",
            FindingKind::Embedded,
        ),
        (
            "<rect style=\"font-family:a!important;font-family:secret\"/>",
            FindingKind::Embedded,
        ),
    ] {
        assert!(kinds(svg(body).as_bytes()).contains(&kind), "{body}");
        assert_eq!(kinds(cleaned(&svg(body)).as_bytes()), [], "{body}");
    }
}

/// The review says that words are missing from the picture, though the file
/// that is drawn has none of them any more.
#[test]
fn words_in_html_are_said_to_be_missing() {
    let html = "<foreignObject><p xmlns=\"http://www.w3.org/1999/xhtml\">A</p></foreignObject>";
    let missing = |body: &str| to_draw(svg(body).as_bytes(), true).expect("it is read").1;
    assert!(missing(html));
    assert!(!missing("<text>A</text>"));
    assert!(!missing("<foreignObject> </foreignObject>"));
    // The text that stands in for them is drawn.
    assert!(!missing(&format!("<switch>{html}<text>A</text></switch>")));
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
    assert_eq!(kinds(clean.as_bytes()), []);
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
        clean.contains("<g><rect style=\"opacity:.5 !important;fill:green;stroke:red\"/></g>"),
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
    assert_eq!(kinds(clean.as_bytes()), []);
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
    assert_eq!(item.inventory().findings, []);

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
    let quoted = format!(
        "<!DOCTYPE svg [<!ENTITY a \">{}\">]><svg><text>{}</text></svg>",
        "a".repeat(1 << 20),
        "&a;".repeat(1 << 16)
    );
    let nested = format!(
        "<!DOCTYPE svg [<!ENTITY a \"{}\"><!ENTITY b \"{}\">]><svg><text>&b;</text></svg>",
        "a".repeat(1 << 20),
        "&a;".repeat(255),
    );
    let product = svg(&format!(
        "<style>{}a{{{}}}</style>",
        "a,".repeat(50_000),
        "x:1;".repeat(25_000)
    ));
    let declarations = svg(&format!(
        "<style>*{{{}}}</style>{}",
        "a:b;".repeat(200_000),
        "<g/>".repeat(200_000)
    ));
    let inherited = svg(&format!(
        "<rect style=\"{}\"/>",
        "fill:inherit;".repeat(100_000)
    ));
    let attributes = (0..500_000).fold(String::new(), |all, n| all + &format!(" a{n:x}=\"\""));
    let attributes = svg(&format!("<g{attributes}/>"));
    let spaces = (0..2_000).fold(String::new(), |all, n| {
        all + &format!(" xmlns:a{n}=\"u:{n}\"")
    });
    let spaces = svg(&format!(
        "<g{spaces}>{}</g>",
        "<g xmlns:b=\"u:b\"/>".repeat(2_000)
    ));
    let own = svg(&format!("<g style=\"{}\"/>", "a:b;".repeat(500_000)));
    let siblings = svg(&format!(
        "<style>{}</style>{}<rect/>",
        "a+*{x:1}".repeat(50_000),
        "<!---->".repeat(500_000)
    ));
    for (name, file) in [
        ("entity", entity),
        ("deep", deep),
        ("many", many),
        ("large", large),
        ("quoted", quoted),
        ("nested", nested),
        ("product", product),
        ("declarations", declarations),
        ("inherited", inherited),
        ("attributes", attributes),
        ("spaces", spaces),
        ("own", own),
        ("siblings", siblings),
    ] {
        let begun = std::time::Instant::now();
        let examined = examine(file.as_bytes());
        let took = begun.elapsed();
        assert_eq!(examined.sniffed.mime, Some(MimeKey::Svg), "{name}");
        assert!(!examined.inventory.parse_ok, "{name}");
        assert!(to_draw(file.as_bytes(), true).is_none(), "{name}");
        assert!(took.as_secs() < 30, "{name} took {took:?}");
    }
}

/// A file as deep as a parser allows is written without recursion.
#[test]
fn a_deep_file_is_cleaned() {
    let deep = svg(&format!("{}{}", "<g>".repeat(900), "</g>".repeat(900)));
    assert!(cleaned(&deep).ends_with("</g></g></svg>"));
}
