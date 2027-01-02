// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of which file somebody sent as a file claims to be a
//! drawing (SG-7 of component 232 of verification.md, and the type that TF-3
//! of component 124 got with it), kept here because the verified core holds no
//! tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Written by neither Verus role (D77), from D1376 and the prose of the two
//! properties, without reading the specification functions. The rest of
//! component 232 is tested in `kyubi-media`.

use kyubi_core::attachment::claims_drawing;
use kyubi_core::text_file::{TextClaim, text_claim};
use proptest::prelude::*;
use proptest::sample::select;

/// "An `m.file` whose declared type is `image/svg+xml`, or whose name ends in
/// `.svg`, in any letter case", with the standard library.
fn expected(name: &str, declared: &str) -> bool {
    let by_name = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"));
    let kind = declared.split_once(';').map_or(declared, |(kind, _)| kind);
    by_name || kind.trim_matches(' ').eq_ignore_ascii_case("image/svg+xml")
}

/// What claims to be a drawing and what doesn't, written out.
#[test]
fn a_file_claims_to_be_a_drawing_by_its_name_or_its_type() {
    for (name, declared, claims) in [
        ("plan.svg", "", true),
        ("plan.SVG", "application/octet-stream", true),
        ("plan.sVg", "image/png", true),
        (".svg", "", true),
        ("a.png.svg", "", true),
        ("", "image/svg+xml", true),
        ("photo.png", "image/svg+xml", true),
        ("notes.exe", "IMAGE/Svg+Xml; charset=utf-8", true),
        ("plan", " image/svg+xml ;x", true),
        ("", "", false),
        ("svg", "", false),
        ("plansvg", "", false),
        ("plan.svg ", "", false),
        ("plan.svg.", "", false),
        ("plan.svgz", "", false),
        ("plan.svg.png", "image/png", false),
        ("plan.\u{17f}vg", "", false),
        ("plan\u{ff0e}svg", "", false),
        ("plan", "image/svg", false),
        ("plan", "image/svg+xmlx", false),
        ("plan", "image/png;image/svg+xml", false),
        ("plan", "\timage/svg+xml", false),
        ("plan", "text/xml", false),
    ] {
        assert_eq!(
            claims_drawing(name, declared),
            claims,
            "{name:?}, {declared:?}"
        );
    }
    // TF-3: the type claims a text where the name claims nothing.
    assert_eq!(text_claim("plan", "image/svg+xml"), TextClaim::Text);
    assert_eq!(text_claim("plan.exe", "Image/SVG+xml ; a"), TextClaim::Text);
    assert_eq!(text_claim("plan.md", "image/svg+xml"), TextClaim::Markdown);
    assert_eq!(text_claim("plan", "image/png"), TextClaim::Nothing);
}

const NAME: [&str; 18] = [
    ".",
    ".",
    ".",
    "svg",
    "svg",
    "SVG",
    "sVG",
    "s",
    "vg",
    "svgz",
    "png",
    "md",
    "plan",
    " ",
    "/",
    "\u{17f}vg",
    "名前",
    "\0",
];
const TYPE: [&str; 17] = [
    "image/svg+xml",
    "image/svg+xml",
    "IMAGE/SVG+XML",
    "Image/Svg",
    "image/",
    "svg+xml",
    "+xml",
    "image/png",
    "text/plain",
    "application/xml",
    " ",
    " ",
    ";",
    ";",
    "\t",
    "charset=utf-8",
    "x",
];

fn of(pieces: &'static [&'static str]) -> impl Strategy<Value = String> {
    prop::collection::vec(select(pieces), 0..5).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// SG-7 for names and types put together at random, and that whatever
    /// claims to be a drawing claims to be a text, so that it can be shown.
    #[test]
    fn a_claim_is_what_the_design_says_and_a_texts_too(
        name in of(&NAME),
        declared in of(&TYPE),
    ) {
        let claims = claims_drawing(&name, &declared);
        prop_assert_eq!(claims, expected(&name, &declared), "{:?}, {:?}", name, declared);
        if claims {
            prop_assert_ne!(text_claim(&name, &declared), TextClaim::Nothing);
        }
    }
}
