// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the emoji faces below GPUI's text layout, on a platform that
//! writes down what it is asked.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, FontWeight, GlyphId, LineLayout,
    NoopTextSystem, Pixels, PlatformTextSystem, RenderGlyphParams, Result, Size, TextRenderingMode,
    font, point, px, size,
};
use kyubi_core::emoji::EmojiPlatform;
use kyubi_settings::groups::EmojiStyle;
use proptest::prelude::*;

use super::super::{SYSTEM, overrides_with};
use super::{EmojiTextSystem, TIMES, cut, shown};
use crate::assets::{BLOBMOJI, MONO, NOTO, SANS, TWEMOJI};

const WINDOWS: EmojiPlatform = EmojiPlatform {
    bundled_colour: true,
    system_flags: false,
};

/// A platform whose fonts are numbered in the order they are asked for. It
/// lays a line out as one em a font run, and draws every glyph as a red box
/// that starts half a pixel left of its origin.
#[derive(Default)]
pub(crate) struct Written {
    fonts: Mutex<Vec<Font>>,
    lines: Mutex<Vec<(String, Vec<FontRun>)>>,
}

impl Written {
    fn family(&self, id: FontId) -> String {
        let fonts = self.fonts.lock().expect("fonts");
        fonts.get(id.0).expect("a font").family.to_string()
    }

    /// Every line laid out, in order: each run's text and family.
    pub(crate) fn lines(&self) -> Vec<Vec<(String, String)>> {
        let lines = self.lines.lock().expect("lines");
        let parts = |(text, runs): &(String, Vec<FontRun>)| {
            let mut at = 0;
            runs.iter()
                .map(|run| {
                    let part = text.get(at..at + run.len).expect("whole characters");
                    at += run.len;
                    (part.to_owned(), self.family(run.font_id))
                })
                .collect()
        };
        lines.iter().map(parts).collect()
    }

    /// The last line laid out.
    fn last(&self) -> Vec<(String, String)> {
        self.lines().pop().expect("a line")
    }

    /// The number of `font`, given at its first use.
    fn id(&self, font: &Font) -> FontId {
        let mut fonts = self.fonts.lock().expect("fonts");
        let at = fonts.iter().position(|known| known == font);
        FontId(at.unwrap_or_else(|| {
            fonts.push(font.clone());
            fonts.len() - 1
        }))
    }

    /// Forgets the lines laid out so far.
    pub(crate) fn forget(&self) {
        self.lines.lock().expect("lines").clear();
    }
}

impl PlatformTextSystem for Written {
    fn add_fonts(&self, _: Vec<Cow<'static, [u8]>>) -> Result<()> {
        Ok(())
    }
    fn all_font_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn font_id(&self, font: &Font) -> Result<FontId> {
        assert!(
            font.fallbacks.is_none(),
            "the platform is asked for {font:?}"
        );
        if font.family == "Missing" {
            anyhow::bail!("no such face");
        }
        Ok(self.id(font))
    }
    fn font_metrics(&self, id: FontId) -> FontMetrics {
        self.family(id);
        NoopTextSystem.font_metrics(id)
    }
    fn typographic_bounds(&self, id: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.family(id);
        NoopTextSystem.typographic_bounds(id, glyph)
    }
    fn advance(&self, id: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        self.family(id);
        NoopTextSystem.advance(id, glyph)
    }
    fn glyph_for_char(&self, id: FontId, c: char) -> Option<GlyphId> {
        self.family(id);
        NoopTextSystem.glyph_for_char(id, c)
    }
    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        // Two pixels wide and one high at a scale of 1, half a pixel left
        // of the origin.
        #[expect(clippy::cast_possible_truncation, reason = "a few pixels")]
        let at = |pixels: f32| DevicePixels((pixels * params.scale_factor).round() as i32);
        Ok(Bounds {
            origin: point(at(-0.5), at(-1.)),
            size: size(at(2.), at(1.)),
        })
    }
    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        let ink = self.glyph_raster_bounds(params)?;
        let mut pixels = Vec::new();
        for y in 0..bounds.size.height.0 {
            for x in 0..bounds.size.width.0 {
                let at = point(
                    bounds.origin.x + DevicePixels(x),
                    bounds.origin.y + DevicePixels(y),
                );
                let inside = at.x >= ink.origin.x
                    && at.x < ink.origin.x + ink.size.width
                    && at.y >= ink.origin.y
                    && at.y < ink.origin.y + ink.size.height;
                pixels.extend(if inside { [0, 0, 255, 255] } else { [0; 4] });
            }
        }
        Ok((bounds.size, pixels))
    }
    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        let mut lines = self.lines.lock().expect("lines");
        lines.push((text.to_owned(), runs.to_vec()));
        LineLayout {
            font_size,
            width: runs.iter().map(|_| font_size).sum(),
            len: text.len(),
            ..LineLayout::default()
        }
    }
    fn recommended_rendering_mode(&self, _: FontId, _: Pixels) -> TextRenderingMode {
        TextRenderingMode::Grayscale
    }
}

/// `written` with kyubi's emoji faces, as on Windows.
pub(crate) fn on_windows(written: &Arc<Written>) -> EmojiTextSystem {
    EmojiTextSystem::with_facts(Arc::clone(written) as _, WINDOWS)
}

/// `family` asking for the emoji faces of `style`.
fn asks(family: &'static str, style: EmojiStyle) -> Font {
    super::asks(font(family), style)
}

/// `text` in `family` as the platform is asked to lay it out.
fn laid_out(text: &str, family: &'static str, style: EmojiStyle) -> Vec<(String, String)> {
    let written = Arc::new(Written::default());
    let system = on_windows(&written);
    let font_id = system.font_id(&asks(family, style)).expect("a font");
    let len = text.len();
    system.layout_line(text, px(15.), &[FontRun { len, font_id }]);
    written.last()
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter()
        .map(|(text, family)| ((*text).to_owned(), (*family).to_owned()))
        .collect()
}

/// D640: a line in a font that asks for the emoji faces has its emoji in
/// the setting's face, and its bare heart, which is text, in its own.
#[test]
fn a_line_s_emoji_take_the_setting_s_face() {
    let text = "a \u{2764}\u{fe0f} \u{2764} \u{1f1ef}\u{1f1f5}!";
    for (style, face, flag) in [
        (EmojiStyle::System, SYSTEM, TWEMOJI),
        (EmojiStyle::Noto, NOTO, NOTO),
        (EmojiStyle::Blobmoji, BLOBMOJI, BLOBMOJI),
    ] {
        for own in [SANS, MONO] {
            assert_eq!(
                laid_out(text, own, style),
                pairs(&[
                    ("a ", own),
                    ("\u{2764}\u{fe0f}", face),
                    (" \u{2764} ", own),
                    ("\u{1f1ef}\u{1f1f5}", flag),
                    ("!", own),
                ])
            );
        }
    }
}

/// A font that does not ask, or that is an emoji face, is laid out as it is.
#[test]
fn a_font_that_does_not_ask_is_left_alone() {
    let written = Arc::new(Written::default());
    let system = on_windows(&written);
    let text = "a\u{1f600}";
    for font in [font(SANS), asks(TWEMOJI, EmojiStyle::Noto)] {
        let font_id = system.font_id(&font).expect("a font");
        let len = text.len();
        system.layout_line(text, px(15.), &[FontRun { len, font_id }]);
        assert_eq!(written.last(), pairs(&[(text, font.family.as_str())]));
    }
}

/// GPUI keeps a line by the IDs of its fonts, so another setting is another
/// ID, and the same font asked for again the same one. Everything asked
/// about such a font is asked of the platform's.
#[test]
fn a_font_that_asks_has_an_id_for_each_setting() {
    let system = on_windows(&Arc::default());
    let id = |font: &Font| system.font_id(font).expect("a font");
    let twemoji = id(&asks(SANS, EmojiStyle::Twemoji));
    assert_eq!(twemoji, id(&asks(SANS, EmojiStyle::Twemoji)));
    assert_ne!(twemoji, id(&asks(SANS, EmojiStyle::Noto)));
    assert_ne!(twemoji, id(&font(SANS)));
    let bold = Font {
        weight: FontWeight::BOLD,
        ..asks(SANS, EmojiStyle::Twemoji)
    };
    assert_ne!(twemoji, id(&bold));
    let missing = system.font_id(&asks("Missing", EmojiStyle::Noto));
    missing.expect_err("no font");
    // Each of these fails for an ID the platform did not give out.
    system.font_metrics(twemoji);
    system.glyph_for_char(twemoji, 'm');
    system.advance(twemoji, GlyphId(1)).expect("an advance");
    let bounds = system.typographic_bounds(twemoji, GlyphId(1));
    bounds.expect("bounds");
}

fn glyph(is_emoji: bool) -> RenderGlyphParams {
    RenderGlyphParams {
        font_id: FontId(0),
        glyph_id: GlyphId(1),
        font_size: px(15.),
        subpixel_variant: point(0, 0),
        scale_factor: 2.,
        is_emoji,
        subpixel_rendering: false,
        dilation: 0,
    }
}

/// D641: an emoji is drawn larger and averaged, so an edge at half a pixel
/// is half covered in the shape's own colour, and it covers no more pixels
/// than it touches. A letter, and an emoji where the platform draws no
/// bundled face, are the platform's own.
#[test]
fn an_emoji_is_averaged_from_a_larger_drawing() {
    let odd = RenderGlyphParams {
        scale_factor: 1.,
        ..glyph(true)
    };
    let system = on_windows(&Arc::default());
    let bounds = system.glyph_raster_bounds(&odd).expect("bounds");
    assert_eq!(bounds.origin, point(DevicePixels(-1), DevicePixels(-1)));
    assert_eq!(bounds.size, size(DevicePixels(3), DevicePixels(1)));
    let (drawn, pixels) = system.rasterize_glyph(&odd, bounds).expect("pixels");
    assert_eq!(drawn, bounds.size);
    let half = [0, 0, 255, 128];
    assert_eq!(pixels, [half, [0, 0, 255, 255], half].concat());

    let elsewhere = EmojiPlatform {
        bundled_colour: false,
        system_flags: true,
    };
    for (facts, params) in [(WINDOWS, glyph(false)), (elsewhere, glyph(true))] {
        let system = EmojiTextSystem::with_facts(Arc::new(Written::default()), facts);
        assert_eq!(
            system.glyph_raster_bounds(&params).expect("bounds"),
            Written::default()
                .glyph_raster_bounds(&params)
                .expect("bounds")
        );
    }
}

proptest! {
    /// The pixels shown hold the whole larger drawing, and none is outside
    /// it entirely.
    #[test]
    fn the_pixels_shown_are_those_the_drawing_touches(
        x in -4000..4000_i32, y in -4000..4000_i32, w in 1..4000_i32, h in 1..4000_i32,
    ) {
        let times = i32::from(TIMES);
        let bounds = shown(Bounds {
            origin: point(DevicePixels(x), DevicePixels(y)),
            size: size(DevicePixels(w), DevicePixels(h)),
        });
        for (at, len, first, side) in [
            (x, w, bounds.origin.x.0, bounds.size.width.0),
            (y, h, bounds.origin.y.0, bounds.size.height.0),
        ] {
            let past = first + side;
            prop_assert!(first * times <= at && at < (first + 1) * times);
            prop_assert!((past - 1) * times < at + len && at + len <= past * times);
        }
    }

    /// Cutting runs keeps every byte in its place: each byte of a run that
    /// asked is in the emoji's font inside a range and in its own outside,
    /// each byte of another in its own, and no two neighbours are alike.
    #[test]
    fn cutting_keeps_every_byte_in_place(
        pieces in proptest::collection::vec(
            prop_oneof![
                Just("a"), Just("\u{2764}"), Just("\u{2764}\u{fe0f}"),
                Just("\u{1f600}"), Just("\u{1f1ef}\u{1f1f5}"), Just("1\u{fe0f}\u{20e3}"),
                Just("\u{e9}"),
            ],
            0..12,
        ),
        runs in proptest::collection::vec((1..9_usize, 0..3_usize, any::<bool>()), 1..8),
    ) {
        let text = pieces.concat();
        let emoji: Vec<_> = overrides_with(
            &text,
            kyubi_core::emoji::TextKind::Prose,
            EmojiStyle::Noto,
            WINDOWS,
        )
        .into_iter()
        .map(|(range, _)| (range, FontId(9)))
        .collect();
        let runs: Vec<_> = runs
            .into_iter()
            .map(|(len, id, asked)| (FontRun { len, font_id: FontId(id) }, asked))
            .collect();
        let spread = |runs: &[FontRun]| -> Vec<FontId> {
            runs.iter()
                .flat_map(|run| std::iter::repeat_n(run.font_id, run.len))
                .collect()
        };
        let out = cut(&runs, &emoji);
        prop_assert!(out.windows(2).all(|pair| pair[0].font_id != pair[1].font_id));
        prop_assert!(out.iter().all(|run| run.len > 0));
        let expected: Vec<FontId> = runs
            .iter()
            .flat_map(|(run, asked)| std::iter::repeat_n((run.font_id, *asked), run.len))
            .enumerate()
            .map(|(at, (own, asked))| {
                let inside = emoji.iter().any(|(range, _)| range.contains(&at));
                if asked && inside { FontId(9) } else { own }
            })
            .collect();
        prop_assert_eq!(spread(&out), expected);
    }
}
