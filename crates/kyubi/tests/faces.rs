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

use gpui::{
    Bounds, DevicePixels, FontRun, FontWeight, GlyphId, PlatformTextSystem, RenderGlyphParams,
    point, px,
};
use kyubi_settings::groups::EmojiStyle;
use kyubi_ui::assets::{BLOBMOJI, EMOJI_FAMILIES, FAMILIES, FONTS, NOTO, OPENMOJI, SANS, TWEMOJI};
use kyubi_ui::platform::{font_with_emoji, with_emoji_faces};

fn text_system() -> std::sync::Arc<dyn PlatformTextSystem> {
    loaded(gpui_platform::current_platform(false).text_system())
}

/// The text system kyubi's views draw with (D640).
fn kyubi_s_text_system() -> std::sync::Arc<dyn PlatformTextSystem> {
    loaded(with_emoji_faces(gpui_platform::current_platform(false)).text_system())
}

fn loaded(
    system: std::sync::Arc<dyn PlatformTextSystem>,
) -> std::sync::Arc<dyn PlatformTextSystem> {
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
    for family in EMOJI_FAMILIES {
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
    for family in EMOJI_FAMILIES {
        let emoji = system.font_id(&gpui::font(family)).expect(family);
        for (name, text) in [
            ("a country's flag", "\u{1f1ef}\u{1f1f5}"),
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

/// A line in the text face that asks for emoji faces, as an input field
/// lays one out, has each emoji as one glyph in colour from the face of the
/// setting, a flag from Twemoji where the system's face has none, and the
/// width of what is drawn (D640).
#[test]
fn a_typed_emoji_is_drawn_from_the_setting_s_face() {
    let system = kyubi_s_text_system();
    let flag = "\u{1f1ef}\u{1f1f5}";
    let england = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
    for (style, face, flags) in [
        (EmojiStyle::System, "Segoe UI Emoji", TWEMOJI),
        (EmojiStyle::Blobmoji, BLOBMOJI, BLOBMOJI),
        (EmojiStyle::Noto, NOTO, NOTO),
        (EmojiStyle::OpenMoji, OPENMOJI, OPENMOJI),
        (EmojiStyle::Twemoji, TWEMOJI, TWEMOJI),
    ] {
        let id = |family| system.font_id(&gpui::font(family)).expect("a face");
        let typed = system
            .font_id(&font_with_emoji(SANS, style))
            .expect("the text face");
        for (emoji, face) in [
            ("\u{2764}\u{fe0f}", face),
            ("\u{1f600}", face),
            (flag, flags),
            (england, flags),
        ] {
            let text = format!("a{emoji}b");
            let lay = |text: &str, font_id| {
                let len = text.len();
                system.layout_line(text, px(15.), &[FontRun { len, font_id }])
            };
            let line = lay(&text, typed);
            let coloured: Vec<_> = line
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)))
                .filter(|(_, glyph)| glyph.is_emoji)
                .collect();
            assert!(
                matches!(coloured.as_slice(), [(id_drawn, glyph)]
                    if *id_drawn == id(face) && glyph.index == 1),
                "{style:?}, {emoji:?}: {:?}",
                line.runs
            );
            let letters = f32::from(lay("a", typed).width) + f32::from(lay("b", typed).width);
            let wide = f32::from(line.width) - letters;
            assert!((15. ..=22.).contains(&wide), "{style:?}, {emoji:?}: {wide}");
        }
    }
}

/// How far the drawing `one` of a glyph, straight BGRA at `at`, is from
/// `other` at its worst pixel, over a dark and a light background.
fn apart(
    (at, one): (Bounds<DevicePixels>, &[u8]),
    (other_at, other): (Bounds<DevicePixels>, &[u8]),
) -> (f32, usize) {
    let pixel = |(at, pixels): (Bounds<DevicePixels>, &[u8]), x: i32, y: i32| -> [f32; 4] {
        let (x, y) = (x - at.origin.x.0, y - at.origin.y.0);
        if x < 0 || y < 0 || x >= at.size.width.0 || y >= at.size.height.0 {
            return [0.; 4];
        }
        let from = usize::try_from((y * at.size.width.0 + x) * 4).expect("inside");
        let part = pixels.get(from..from + 4).expect("a pixel");
        [0, 1, 2, 3].map(|i| f32::from(part[i]))
    };
    let over = |[b, g, r, a]: [f32; 4], ground: f32| {
        [b, g, r].map(|c| (c * a + ground * (255. - a)) / 255.)
    };
    let (mut worst, mut off) = (0_f32, 0);
    let all = at.union(&other_at);
    for y in all.origin.y.0..all.origin.y.0 + all.size.height.0 {
        for x in all.origin.x.0..all.origin.x.0 + all.size.width.0 {
            let (a, b) = (pixel((at, one), x, y), pixel((other_at, other), x, y));
            let far = [30., 250.]
                .into_iter()
                .flat_map(|ground| {
                    let (a, b) = (over(a, ground), over(b, ground));
                    [0, 1, 2].map(|i| (a[i] - b[i]).abs())
                })
                .fold(0., f32::max);
            worst = worst.max(far);
            off += usize::from(far > 24.);
        }
    }
    (worst, off)
}

/// Every seventh glyph of each bundled emoji face, drawn at 28 pixels, has
/// the colours of the same glyph drawn 16 times larger and averaged. As
/// DirectWrite's layers are blended at 28 pixels it has not (B640).
#[test]
fn an_emoji_has_no_coloured_edges() {
    let platform = text_system();
    let system = kyubi_s_text_system();
    for (family, bytes) in EMOJI_FAMILIES.iter().zip(&FONTS[7..]) {
        let own = platform.font_id(&gpui::font(*family)).expect("the face");
        let id = system.font_id(&gpui::font(*family)).expect("the face");
        let glyphs = colour_glyphs(bytes);
        let (mut before, mut after, mut count) = (0, 0, 0);
        let (mut worst_before, mut worst) = (0_f32, 0_f32);
        let (mut time_before, mut time) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for glyph in glyphs.into_iter().step_by(7) {
            let params = |font_id, scale_factor| RenderGlyphParams {
                font_id,
                glyph_id: GlyphId(glyph),
                font_size: px(14.),
                subpixel_variant: point(0, 0),
                scale_factor,
                is_emoji: true,
                subpixel_rendering: false,
                dilation: 0,
            };
            let draw = |system: &dyn PlatformTextSystem, params: &RenderGlyphParams| {
                let bounds = system.glyph_raster_bounds(params).expect("bounds");
                let (_, pixels) = system.rasterize_glyph(params, bounds).expect("pixels");
                (bounds, pixels)
            };
            let started = std::time::Instant::now();
            let plain = draw(&*platform, &params(own, 2.));
            time_before += started.elapsed();
            let started = std::time::Instant::now();
            let shown = draw(&*system, &params(id, 2.));
            time += started.elapsed();
            let bounds = shown.0;
            let larger = |at: DevicePixels| DevicePixels(at.0 * 16);
            let large = Bounds {
                origin: bounds.origin.map(larger),
                size: bounds.size.map(larger),
            };
            let (size, pixels) = platform
                .rasterize_glyph(&params(own, 32.), large)
                .expect("pixels");
            let side = |edge: DevicePixels| u32::try_from(edge.0).expect("a side");
            let image = image::RgbaImage::from_raw(side(size.width), side(size.height), pixels)
                .expect("a picture");
            let truth = kyubi_media::sized::averaged(&image, 16).into_raw();
            let (far, off) = apart((plain.0, &plain.1), (bounds, &truth));
            (worst_before, before) = (worst_before.max(far), before + off);
            let (far, off) = apart((bounds, &shown.1), (bounds, &truth));
            (worst, after) = (worst.max(far), after + off);
            count += 1;
        }
        println!(
            "{family}: {count} glyphs, pixels visibly off {before} -> {after}, worst \
             {worst_before:.0} -> {worst:.0}, drawn in {time_before:?} -> {time:?}"
        );
        assert!(count > 400, "{family}: {count} glyphs");
        assert!(after * 20 < before, "{family}: {before} -> {after}");
        assert!(after < count / 4, "{family}: {after} of {count} glyphs");
    }
}

/// The glyphs with colour layers in the font `bytes`.
fn colour_glyphs(bytes: &[u8]) -> Vec<u32> {
    use skrifa::MetadataProvider as _;
    let font = skrifa::FontRef::new(bytes).expect("the face parses");
    let count = font.glyph_metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let colours = font.color_glyphs();
    (0..count.glyph_count())
        .filter(|id| colours.get(skrifa::GlyphId::new(*id)).is_some())
        .collect()
}
