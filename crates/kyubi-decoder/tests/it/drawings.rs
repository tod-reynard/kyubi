// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! SVG pictures (D930, D931): what people send is drawn by the decoding
//! process, and what is made to hold it up or to reach out of it is not.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::GzEncoder;
use image::{ImageFormat, Rgba, RgbaImage};
use kyubi_core::decoding::drawing::MOST_UNPACKED_BYTES;
use kyubi_core::media_limits::MediaLimits;
use kyubi_decoder::{Decoder, NotDecoded, Palette, Program};

const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
const GREEN: Rgba<u8> = Rgba([0, 128, 0, 255]);
const NOTHING: Rgba<u8> = Rgba([0, 0, 0, 0]);

fn decoder() -> Decoder {
    Decoder::new(Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into()))
}

/// `file` as this process draws it, without the limits of the other.
#[expect(clippy::disallowed_methods, reason = "the test made the file")]
fn draw(side: u32, file: &str) -> RgbaImage {
    kyubi_decoder::draw(side, &Palette::PAPER, file.as_bytes())
        .expect("it is drawn")
        .image
}

/// A picture of 100 by 50 units that holds `inside`.
fn svg(inside: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 100 50\">{inside}</svg>"
    )
}

/// The bytes of a small PNG that is all red.
fn red_png() -> Vec<u8> {
    let mut bytes = Vec::new();
    RgbaImage::from_pixel(4, 4, RED)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("a PNG encodes");
    bytes
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let bits = three
            .iter()
            .fold(0_u32, |all, byte| all << 8 | u32::from(*byte))
            << (8 * (3 - three.len()));
        for at in 0..4 {
            let digit = DIGITS[(bits >> (18 - 6 * at) & 63) as usize];
            text.push(if at > three.len() { '=' } else { digit.into() });
        }
    }
    text
}

/// What ordinary files are made of: a style sheet, a gradient, a clip path, a
/// shape used twice, a dashed line, an embedded picture and text.
fn everyday() -> String {
    let picture = base64(&red_png());
    svg(&format!(
        "<style>.leaf {{ fill: green }}</style>\
         <defs><linearGradient id=\"g\"><stop stop-color=\"blue\"/>\
         <stop offset=\"1\" stop-color=\"white\"/></linearGradient>\
         <clipPath id=\"c\"><circle cx=\"75\" cy=\"25\" r=\"20\"/></clipPath>\
         <rect id=\"leaf\" class=\"leaf\" width=\"20\" height=\"20\"/></defs>\
         <use href=\"#leaf\"/><use xlink:href=\"#leaf\" y=\"30\"/>\
         <image x=\"25\" width=\"20\" height=\"20\" href=\"data:image/png;base64,{picture}\"/>\
         <rect x=\"50\" width=\"50\" height=\"50\" fill=\"url(#g)\" clip-path=\"url(#c)\"/>\
         <path d=\"M25 45h20\" stroke=\"black\" stroke-dasharray=\"2 1\"/>\
         <text x=\"25\" y=\"35\" font-size=\"10\">Fox</text>"
    ))
}

#[test]
fn an_everyday_file_is_drawn_at_the_size_asked_for() {
    let decoder = decoder();
    let file = everyday();
    for side in [640, 2560] {
        let there = decoder
            .drawing(
                side,
                Palette::PAPER,
                &MediaLimits::defaults(),
                file.as_bytes(),
            )
            .expect("it is drawn")
            .image;
        assert_eq!(there.dimensions(), (side, side / 2));
        let here = draw(side, &file);
        assert!(here == there, "the process draws what the function does");
        let at = |x: u32, y: u32| *there.get_pixel(x * side / 100, y * side / 100);
        assert_eq!(at(10, 10), GREEN, "a shape by the style sheet");
        assert_eq!(at(10, 40), GREEN, "the same shape again");
        assert_eq!(at(35, 10), RED, "the embedded picture");
        assert_eq!(at(52, 2), NOTHING, "outside the clip path");
        assert_eq!(at(75, 25).0[3], 255, "inside it");
    }
}

/// How many pixels are not empty.
fn ink(file: &str) -> usize {
    let drawn = draw(640, file);
    drawn.pixels().filter(|pixel| pixel.0[3] > 0).count()
}

/// Text is drawn with kyubi's own fonts, whatever the file names.
#[test]
fn text_is_drawn() {
    let words = |style: &str| ink(&svg(&format!("<text y=\"30\" {style}>Kyubi iiii</text>")));
    let plain = words("");
    assert!(plain > 500, "{plain} pixels");
    assert_eq!(words("font-family=\"No Such Font\""), plain);
    assert!(words("font-weight=\"bold\"") > plain);
    assert_ne!(words("font-style=\"italic\""), plain);
    let code = words("font-family=\"monospace\"");
    assert_ne!(code, plain);
    assert_eq!(words("font-family=\"DejaVu Sans Mono, serif\""), code);
}

/// A link to a file or an address shows nothing of it. This is the resolver's
/// doing: this process could open the file, which the decoding process can't.
#[test]
fn a_link_out_of_the_file_shows_nothing() {
    let name = format!("kyubi-t0-linked-{}.png", std::process::id());
    let linked = std::env::temp_dir().join(name);
    std::fs::write(&linked, red_png()).expect("a file is made");
    let path = linked.to_str().expect("a plain path").replace('\\', "/");
    let image = |link: &str| {
        svg(&format!(
            "<image width=\"100\" height=\"50\" href=\"{link}\"/>\
             <image width=\"100\" height=\"50\" xlink:href=\"{link}\"/>"
        ))
    };
    let nested = |link: &str| {
        let inner = base64(image(link).as_bytes());
        image(&format!("data:image/svg+xml;base64,{inner}"))
    };
    let mut shown = Vec::new();
    for link in [
        path.clone(),
        format!("file://{path}"),
        format!("file:///{path}"),
        "https://example.org/fox.png".to_owned(),
    ] {
        for file in [image(&link), nested(&link)] {
            shown.push(ink(&file));
        }
    }
    let there = Path::new(&path).exists();
    let _gone = std::fs::remove_file(&linked);
    assert!(there, "the file was there to be opened");
    assert_eq!(shown, [0; 8]);
    let own = format!("data:image/png;base64,{}", base64(&red_png()));
    assert!(ink(&image(&own)) > 100_000, "what it holds itself is drawn");
}

/// Files that ran without end, took all memory or ended the process when they
/// were tried (docs/research/2026-12-25-svg-and-mermaid.md).
fn hostile() -> Vec<(&'static str, String)> {
    let mut copies = "<defs><rect id=\"a0\" width=\"9\" height=\"9\" opacity=\".5\"/>".to_owned();
    for level in 1..10 {
        let uses = format!("<use href=\"#a{}\"/>", level - 1).repeat(10);
        write!(copies, "<g id=\"a{level}\">{uses}</g>").expect("it is written");
    }
    copies.push_str("</defs><use href=\"#a9\"/>");
    let dashed = "<path stroke=\"red\" stroke-width=\"50\" stroke-linecap=\"round\" \
                  stroke-dasharray=\".001\" d=\"M0 0L99 49\"/>"
        .repeat(9);
    vec![
        (
            "an arc to nowhere",
            svg("<path d=\"M0 0A9 9 0 1 1 1e38 5\"/>"),
        ),
        ("copies of copies", svg(&copies)),
        ("short dashes", svg(&dashed)),
        (
            "a path that panics twice",
            "<svg s=\"\" k=\"\" viewBox=\"0 0 10 1\"><path d=\"M0 0 0 0 0 0 0 1 9 0 1 1 0 0 9 5 0 1 0 \
             0 9 0 1 1 0 0 9 0 1 1 0 0 9 5 0 0 0 0 9 5 0 0 1 1 9 0 0 0A1 9 0 1199999991 1\"/></svg>"
                .to_owned(),
        ),
        ("nested too deep", svg(&"<g opacity=\".5\">".repeat(50_000))),
    ]
}

/// Each costs its own process and at most the two seconds, once, and the next
/// file is drawn.
#[test]
fn a_file_that_holds_up_its_process_is_given_up_once() {
    let decoder = decoder();
    let everyday = everyday();
    for (what, file) in hostile() {
        let from = Instant::now();
        let answer = decoder.drawing(
            640,
            Palette::PAPER,
            &MediaLimits::defaults(),
            file.as_bytes(),
        );
        let took = from.elapsed();
        assert_eq!(answer.map(|_| ()), Err(NotDecoded::Refused), "{what}");
        // Two seconds and the start of a process on a busy machine. A second
        // try would show in the test of the lying process.
        assert!(took < Duration::from_secs(12), "{what}: {took:?}");
        decoder
            .drawing(
                640,
                Palette::PAPER,
                &MediaLimits::defaults(),
                everyday.as_bytes(),
            )
            .expect("the next one is drawn");
    }
}

#[test]
fn what_is_no_svg_or_too_large_is_refused() {
    let decoder = decoder();
    let mut large = svg("");
    large.push_str(&" ".repeat(1_048_576 - large.len()));
    assert!(
        decoder
            .drawing(
                640,
                Palette::PAPER,
                &MediaLimits::defaults(),
                large.as_bytes()
            )
            .is_ok(),
        "1 MiB"
    );
    large.push(' ');
    let gzip = [
        0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    for (what, file) in [
        ("over 1 MiB", large.as_bytes()),
        ("empty", b"".as_slice()),
        ("nothing, packed", &gzip),
        ("a picture", &red_png()),
        ("a page", b"<html><body>Fox</body></html>"),
        (
            "cut short",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox",
        ),
    ] {
        let answer = decoder
            .drawing(640, Palette::PAPER, &MediaLimits::defaults(), file)
            .map(|_| ());
        assert_eq!(answer, Err(NotDecoded::Refused), "{what}");
    }
}

/// `file`, packed as an `.svgz` is.
fn packed(file: &[u8]) -> Vec<u8> {
    let mut packer = GzEncoder::new(Vec::new(), Compression::best());
    packer.write_all(file).expect("it packs");
    packer.finish().expect("it packs")
}

/// A packed SVG is drawn as the same one is unpacked (D1203); one that is
/// too large, packed twice, cut short or no SVG is refused.
#[test]
fn a_packed_svg_is_unpacked_once() {
    let decoder = decoder();
    let draw = |file: &[u8]| {
        let limits = MediaLimits::defaults();
        let drawn = decoder.drawing(64, Palette::PAPER, &limits, file);
        drawn.map(|drawn| drawn.image)
    };
    let file = everyday();
    let small = packed(file.as_bytes());
    let plain = draw(file.as_bytes()).expect("a drawing");
    assert_eq!(draw(&small), Ok(plain));

    let most = usize::try_from(MOST_UNPACKED_BYTES).expect("it fits");
    let padded = |length: usize| {
        let mut file = svg("");
        file.push_str(&" ".repeat(length - file.len()));
        packed(file.as_bytes())
    };
    assert!(draw(&padded(most)).is_ok(), "16 MiB");
    for (what, file) in [
        ("over 16 MiB", padded(most + 1)),
        ("a bomb", padded(64 * most)),
        ("packed twice", packed(&small)),
        ("cut short", small[..small.len() / 2].to_vec()),
        ("a packed picture", packed(&red_png())),
    ] {
        assert_eq!(draw(&file), Err(NotDecoded::Refused), "{what}");
    }

    // One inside another is not unpacked, as before.
    let inner = base64(&packed(svg("<rect width=\"9\" height=\"9\"/>").as_bytes()));
    let outer = svg(&format!(
        "<image width=\"9\" height=\"9\" href=\"data:image/svg+xml;base64,{inner}\"/>"
    ));
    assert_eq!(draw(outer.as_bytes()), draw(svg("").as_bytes()));
}
