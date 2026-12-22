// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The bundled faces through the platform's own text system (B93, B166).
//!
//! GPUI finds a face by its family name, and a name the system does not
//! know is not an error where the face is drawn: the text falls back to
//! another face. Only the platform's text system says what a family is
//! called there, so this asks it, on Windows, where DirectWrite reads a
//! style that is not a weight, width or slope into the family.
#![cfg(windows)]

use std::borrow::Cow;
use std::collections::BTreeMap;

use gpui::{FontRun, FontWeight, px};
use kyubi_ui::assets::{FAMILIES, FONTS, OPENMOJI, SANS, TWEMOJI};

fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    let system = gpui_platform::current_platform(false).text_system();
    system
        .add_fonts(FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect())
        .expect("the bundled faces load");
    system
}

/// Every family kyubi asks for resolves, in each weight it is drawn in,
/// and no two families resolve to the same face.
#[test]
fn every_bundled_family_resolves_by_its_name() {
    let system = text_system();
    let unknown = gpui::font("No such face");
    assert!(
        system.font_id(&unknown).is_err(),
        "an unknown family must not resolve, or this test proves nothing"
    );
    for weight in [FontWeight::NORMAL, FontWeight::SEMIBOLD] {
        let mut seen = BTreeMap::new();
        for family in FAMILIES {
            let mut font = gpui::font(family);
            font.weight = weight;
            let id = system
                .font_id(&font)
                .unwrap_or_else(|e| panic!("{family} at {weight:?} does not resolve: {e:#}"));
            if let Some(other) = seen.insert(id.0, family) {
                panic!("{family} and {other} resolve to one face");
            }
        }
    }
}

/// A heart with its selector, in an emoji run between text runs, is drawn
/// from the emoji face asked for, in colour.
#[test]
fn an_emoji_run_is_drawn_from_the_face_asked_for() {
    let system = text_system();
    let text = "a\u{2764}\u{fe0f}b";
    let sans = system.font_id(&gpui::font(SANS)).expect("sans");
    for family in [TWEMOJI, OPENMOJI] {
        let emoji = system.font_id(&gpui::font(family)).expect(family);
        let runs = [
            FontRun {
                len: 1,
                font_id: sans,
            },
            FontRun {
                len: text.len() - 2,
                font_id: emoji,
            },
            FontRun {
                len: 1,
                font_id: sans,
            },
        ];
        let layout = system.layout_line(text, px(15.), &runs);
        let heart: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)))
            .filter(|(_, glyph)| glyph.index == 1)
            .collect();
        assert!(
            heart
                .iter()
                .all(|(id, glyph)| *id == emoji && glyph.is_emoji),
            "{family}: the heart is drawn from {heart:?}, not {emoji:?} in colour"
        );
        assert!(!heart.is_empty(), "{family}: no glyph for the heart");
    }
}

/// Every kind of emoji sequence is drawn from the emoji face asked for as
/// one glyph in colour, with nothing beside it but zero-width glyphs (B166).
/// The flag is spelled as kyubi hands it to DirectWrite, which drops tag
/// characters.
#[test]
fn an_emoji_sequence_is_drawn_as_one_glyph() {
    let system = text_system();
    let mut wrong = Vec::new();
    for family in [TWEMOJI, OPENMOJI] {
        let emoji = system.font_id(&gpui::font(family)).expect(family);
        for (name, text) in [
            ("a country's flag", "\u{1f1ee}\u{1f1f9}"),
            (
                "England's flag",
                "\u{f0001}\u{200d}\u{200d}\u{200d}\u{200d}\u{200d}\u{200d}\u{200d}\u{200d}",
            ),
            ("the rainbow flag", "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}"),
            ("the pirate flag", "\u{1f3f4}\u{200d}\u{2620}\u{fe0f}"),
            ("a keycap", "1\u{fe0f}\u{20e3}"),
            ("a family", "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"),
            ("a skin tone", "\u{1f919}\u{1f3fd}"),
        ] {
            let runs = [FontRun {
                len: text.len(),
                font_id: emoji,
            }];
            let layout = system.layout_line(text, px(15.), &runs);
            let drawn = layout
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)))
                .filter(|(_, glyph)| glyph.is_emoji)
                .collect::<Vec<_>>();
            let one = matches!(drawn.as_slice(), [(id, _)] if *id == emoji);
            // One emoji wide, so nothing else takes room beside it.
            let wide = f32::from(layout.width);
            if !one || !(15. ..=22.).contains(&wide) {
                wrong.push(format!("{family}, {name}: {wide} px, {:?}", layout.runs));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
