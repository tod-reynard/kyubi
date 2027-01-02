// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An SVG the user sends is drawn from its clean file (D1375): cleaning takes
//! what is beside the drawing and leaves the drawing as it was, pixel for
//! pixel.

use std::fmt::Write as _;

use image::RgbaImage;
use kyubi_decoder::Palette;

#[expect(clippy::disallowed_methods, reason = "the test made the file")]
fn draw(file: &[u8]) -> RgbaImage {
    kyubi_decoder::draw(400, &Palette::PAPER, file)
        .expect("it is drawn")
        .image
}

/// Draws `file` and its clean form, which are the same picture, and not an
/// empty one.
fn stays(name: &str, file: &str) {
    let clean = kyubi_media::to_draw(file.as_bytes(), true)
        .expect("an SVG")
        .0;
    let (before, after) = (draw(file.as_bytes()), draw(&clean));
    assert!(before.pixels().any(|pixel| pixel.0[3] > 0), "{name}: empty");
    assert!(before == after, "{name}: another picture");
}

fn svg(inside: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 100 50\">{inside}</svg>"
    )
}

#[test]
fn a_clean_diagram_is_the_same_picture() {
    stays("mermaid", include_str!("../samples/mermaid-flowchart.svg"));
}

/// What decides how something looks is in many places: presentation
/// attributes, style sheets with every kind of selector, `style`, what an
/// element inherits, and what points at what.
#[test]
fn a_clean_drawing_is_the_same_picture() {
    let sheet = "<style>rect{fill:red} .a{fill:green} #b{fill:blue !important} \
         g>rect.a{stroke:black} g rect+rect{opacity:.5} [data-kind=\"x\"]{fill:orange} \
         rect:first-child{stroke:purple;stroke-width:3} *{stroke-linejoin:round} \
         text{font:bold 12px monospace} .m{marker:url(#dot)}</style>";
    for (name, inside) in [
        (
            "sheet",
            format!(
                "{sheet}<g><rect width=\"9\" height=\"9\"/><rect class=\"a c\" x=\"12\" width=\"9\" height=\"9\"/>\
                 <rect id=\"b\" class=\"a\" style=\"fill:pink;fill-opacity:.7\" x=\"24\" width=\"9\" height=\"9\"/></g>\
                 <rect data-kind=\"x\" x=\"40\" width=\"9\" height=\"9\"/><text y=\"40\">Fox <tspan dy=\"3\" \
                 fill=\"red\">and</tspan> hound</text>"
            ),
        ),
        (
            "references",
            format!(
                "{sheet}<defs><linearGradient id=\"g1\"><stop stop-color=\"red\"/><stop offset=\"1\" \
                 stop-color=\"blue\"/></linearGradient><linearGradient id=\"g2\" xlink:href=\"#g1\" x2=\"0\" y2=\"1\"/>\
                 <clipPath id=\"c\"><circle cx=\"20\" cy=\"20\" r=\"15\"/></clipPath>\
                 <mask id=\"m\"><rect width=\"99\" height=\"40\" style=\"fill:white\"/></mask>\
                 <filter id=\"f\"><feGaussianBlur stdDeviation=\"1\" result=\"r\"/><feOffset in=\"r\" dx=\"2\"/></filter>\
                 <marker id=\"dot\" markerWidth=\"4\" markerHeight=\"4\" refX=\"2\" refY=\"2\"><circle cx=\"2\" cy=\"2\" \
                 r=\"2\"/></marker><pattern id=\"p\" width=\"4\" height=\"4\" patternUnits=\"userSpaceOnUse\">\
                 <path d=\"M0 0L4 4\" stroke=\"green\"/></pattern><symbol id=\"s\" viewBox=\"0 0 4 4\"><circle r=\"4\"/></symbol></defs>\
                 <rect width=\"40\" height=\"40\" style=\"fill:url('#g2')\" clip-path=\"url(#c)\"/>\
                 <circle cx=\"60\" cy=\"20\" r=\"15\" fill=\"url( &quot;#p&quot; ) red\" mask=\"url(#m)\" filter=\"url(#f)\"/>\
                 <path class=\"m\" d=\"M5 45L50 45L90 30\" stroke=\"black\" fill=\"none\"/>\
                 <use href=\"#s\" x=\"80\" width=\"9\" height=\"9\"/>"
            ),
        ),
        (
            "another program's",
            "<title>t</title><metadata><a/></metadata><switch><foreignObject requiredExtensions=\"x\"/>\
             <g requiredExtensions=\"y\"><rect width=\"90\" height=\"50\"/></g><g><circle cx=\"9\" cy=\"9\" \
             r=\"9\"/></g></switch><text xml:space=\"preserve\" y=\"40\">  two  <!-- c --> spaces<title>x</title></text>\
             <a href=\"https://example.org\"><rect x=\"60\" width=\"9\" height=\"9\"/></a>"
                .to_owned(),
        ),
    ] {
        stays(name, &svg(&inside));
    }
}

/// A file with a document type whose entities are its namespaces, as
/// Illustrator writes them.
#[test]
fn a_clean_drawing_by_illustrator_is_the_same_picture() {
    let file = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
         \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\" [\n<!ENTITY ns_ai \"http://ns.adobe.com/AdobeIllustrator/10.0/\">\
         \n<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n<!ENTITY red \"#f00\">]>\n<svg xmlns:i=\"&ns_ai;\" \
         xmlns=\"&ns_svg;\" viewBox=\"0 0 9 9\" enable-background=\"new 0 0 9 9\"><g id=\"Layer_1\" i:layer=\"yes\">\
         <path fill=\"&red;\" d=\"M1,1\n\tl5,5H1z\"/></g></svg>";
    stays("illustrator", file);
}

/// Every pair of an element and a property that can change a picture, from a
/// sheet and from the element, in each order of who wins.
#[test]
fn a_rule_wins_over_the_same_one_as_before() {
    let mut inside = String::new();
    let ways = ["", " !important"];
    for (at, (sheet, own)) in ways
        .iter()
        .flat_map(|sheet| ways.iter().map(move |own| (sheet, own)))
        .enumerate()
    {
        for (row, late) in ways.iter().enumerate() {
            let class = format!("c{at}{row}");
            write!(
                inside,
                "<style>.{class}{{fill:red{sheet}}} rect.{class}{{fill:lime{late}}}</style>\
                 <rect class=\"{class}\" style=\"fill:blue{own}\" fill=\"black\" x=\"{}\" y=\"{}\" \
                 width=\"9\" height=\"9\"/>",
                at * 10,
                row * 10
            )
            .expect("a text takes it");
        }
    }
    stays("rules", &svg(&inside));
}
