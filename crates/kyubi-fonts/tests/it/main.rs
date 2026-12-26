// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What comes out of the cleaning of a font (D888): the same outlines, no
//! program, no name of the file's, and nothing for what is no font.
#![expect(
    clippy::disallowed_methods,
    reason = "these are the tests of what only the locked-down process calls"
)]

use std::collections::BTreeSet;
use std::panic::catch_unwind;

use kyubi_fonts::{clean, is_clean};
use proptest::prelude::*;
use write_fonts::FontBuilder;
use write_fonts::read::tables::glyf::Glyph;
use write_fonts::read::types::{GlyphId, Tag};
use write_fonts::read::{FontRef, TableProvider as _};

/// The fonts that kyubi ships: with shapes and marks, italic, monospaced.
const FONTS: [(&str, &[u8]); 4] = [
    (
        "Source Sans 3",
        include_bytes!("../../../kyubi-ui/assets/fonts/SourceSans3-Regular.ttf"),
    ),
    (
        "Source Sans 3 Italic",
        include_bytes!("../../../kyubi-ui/assets/fonts/SourceSans3-It.ttf"),
    ),
    (
        "Source Sans 3 Bold",
        include_bytes!("../../../kyubi-ui/assets/fonts/SourceSans3-Bold.ttf"),
    ),
    (
        "Source Code Pro",
        include_bytes!("../../../kyubi-ui/assets/fonts/SourceCodePro-Regular.ttf"),
    ),
];

/// The points of a glyph, and how many bytes of a program it has.
fn drawn(font: &FontRef<'_>, id: u32) -> (Vec<(i16, i16, bool)>, usize) {
    let (glyf, loca) = (font.glyf().expect("glyf"), font.loca(None).expect("loca"));
    match loca.get_glyf(id.into(), &glyf).expect("a glyph") {
        None => (Vec::new(), 0),
        Some(Glyph::Simple(simple)) => (
            simple.points().map(|p| (p.x, p.y, p.on_curve)).collect(),
            simple.instructions().len(),
        ),
        Some(Glyph::Composite(composite)) => {
            let parts = composite.components();
            let part = |part: write_fonts::read::tables::glyf::Component| {
                let glyph = i16::try_from(part.glyph.to_u32()).expect("few glyphs");
                (glyph, 0, true)
            };
            let program = composite.instructions().unwrap_or_default().len();
            (parts.map(part).collect(), program)
        }
    }
}

fn tables(font: &FontRef<'_>) -> BTreeSet<String> {
    let records = font.table_directory().table_records();
    records
        .iter()
        .map(|table| table.tag().to_string())
        .collect()
}

/// Every glyph keeps its outline and its width, and every character its
/// glyph, while the program and the names go.
#[test]
fn a_font_looks_the_same_without_its_program() {
    let mut programs = 0;
    for (number, (called, file)) in (1..).zip(FONTS) {
        let cleaned = clean(file, number).expect(called);
        assert!(is_clean(&cleaned, number), "{called}");
        assert!(!is_clean(&cleaned, number + 1), "that is another name");
        assert!(!is_clean(file, number), "{called} as it was");
        let own = FontRef::new(file).expect("a font");
        let font = FontRef::new(&cleaned).expect("a font");
        let glyphs = own.maxp().expect("maxp").num_glyphs();
        assert_eq!(font.maxp().expect("maxp").num_glyphs(), glyphs);
        let (of, to) = (own.hmtx().expect("hmtx"), font.hmtx().expect("hmtx"));
        for id in 0..u32::from(glyphs) {
            let (outline, program) = drawn(&own, id);
            assert_eq!(drawn(&font, id).0, outline, "{called}, glyph {id}");
            programs += program;
            assert_eq!(to.advance(id.into()), of.advance(id.into()));
        }
        let (of, to) = (own.cmap().expect("cmap"), font.cmap().expect("cmap"));
        // The sanitizer takes out the table of Mac OS Roman, by whose codes
        // the reader finds glyphs for control characters. Glyph 0 is the
        // one drawn for what a font doesn't have.
        let has = |id: &GlyphId| *id != GlyphId::NOTDEF;
        for char in (' '..'\u{7f}').chain('\u{a0}'..'\u{3000}') {
            let (now, before) = (to.map_codepoint(char), of.map_codepoint(char));
            assert_eq!(now.filter(has), before.filter(has), "{char:?}");
        }
        let (of, to) = (own.os2().expect("OS/2"), font.os2().expect("OS/2"));
        assert_eq!(to.us_weight_class(), of.us_weight_class());
        // Kerning and shapes stay.
        assert!(tables(&font).contains("GPOS"), "{called}");
    }
    assert!(programs > 0, "one of the fonts had programs to take out");
}

/// What has no outlines, and what is no font, gives none.
#[test]
fn what_is_no_font_is_refused() {
    let (_, whole) = FONTS[0];
    for bad in [
        &b""[..],
        b"<svg/>",
        b"\0\x01\0\0",
        &whole[..whole.len() / 2],
        &whole[1..],
        include_bytes!("../../../kyubi-ui/assets/themes/nord/theme.toml"),
    ] {
        assert_eq!(clean(bad, 1), None);
    }
}

/// An answer that is not what the cleaner gives is seen: each table too many,
/// a program in one glyph, another font's names.
#[test]
fn what_was_not_cleaned_is_seen() {
    let (_, file) = FONTS[0];
    let cleaned = clean(file, 3).expect("a font");
    let own = FontRef::new(file).expect("a font");
    let with = |tag: &[u8; 4], data: &[u8]| {
        let mut builder = FontBuilder::new();
        builder.add_raw(Tag::new(tag), data.to_vec());
        builder.copy_missing_tables(FontRef::new(&cleaned).expect("a font"));
        builder.build()
    };
    assert!(
        is_clean(&with(b"kern", b""), 3),
        "a table that may be there"
    );
    for tag in [
        b"fpgm", b"prep", b"cvt ", b"COLR", b"SVG ", b"fvar", b"xxxx",
    ] {
        assert!(!is_clean(&with(tag, b"\0\0\0\0"), 3), "{tag:?}");
    }
    let mut hinted = FontBuilder::new();
    for tag in [b"glyf", b"loca", b"head"] {
        let data = own.table_data(Tag::new(tag)).expect("a table");
        hinted.add_raw(Tag::new(tag), data.as_bytes().to_vec());
    }
    hinted.copy_missing_tables(FontRef::new(&cleaned).expect("a font"));
    assert!(!is_clean(&hinted.build(), 3));
    let name = own.table_data(Tag::new(b"name")).expect("names");
    assert!(!is_clean(&with(b"name", name.as_bytes()), 3));
    assert!(!is_clean(&cleaned[..cleaned.len() / 2], 3));
    assert!(!is_clean(b"", 3));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// A font with some of its bytes changed is refused, or comes out clean.
    #[test]
    fn a_broken_font_is_refused_or_clean(
        font in 0..FONTS.len(),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12),
        early in any::<bool>(),
    ) {
        let mut file = FONTS[font].1.to_vec();
        for (at, to) in changes {
            // The directory and the first tables decide the most.
            let within = if early { 2_000 } else { file.len() };
            file[at.index(within)] = to;
        }
        // The confined process survives neither, and answers nothing.
        if let Ok(Some(cleaned)) = catch_unwind(|| clean(&file, 7)) {
            prop_assert!(is_clean(&cleaned, 7));
        }
    }
}
