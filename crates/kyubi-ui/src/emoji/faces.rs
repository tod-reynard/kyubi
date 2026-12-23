// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Emoji faces below GPUI's text layout, and emoji drawn without coloured
//! edges ([D640, D641](../../../../docs/architecture.md#decision-records)).
//!
//! [`super::styled`] gives the emoji of a text kyubi draws itself their face.
//! An input field lays its text out on its own and takes one font for all of
//! it. So a view asks for the emoji faces with its font
//! ([`EmojiFaces::emoji_faces`]), and [`EmojiTextSystem`], which stands
//! between GPUI and the platform's text system, cuts each line laid out in
//! that font into the core's emoji runs. Whatever measures the line, for a
//! caret, a selection or a wrap, gets the widths that are drawn.
//!
//! It also draws the glyphs of emoji. A COLRv0 glyph is a stack of shapes,
//! and the platform blends each shape's soft edge over the ones below it, so
//! that a pixel at the rim shows a little of every colour under it (B640).
//! Drawn [`TIMES`] larger and averaged, only the pixels of the large drawing
//! do, a fraction of each pixel that is shown.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use gpui::{
    Bounds, DevicePixels, Font, FontFallbacks, FontId, FontMetrics, FontRun, GlyphId, Hsla,
    LineLayout, MissingGlyphSink, Pixels, PlatformTextSystem, RenderGlyphParams, Result, Size,
    Styled, TextRenderingMode, point, size,
};
use image::RgbaImage;
use kyubi_core::emoji::{EmojiPlatform, TextKind};
use kyubi_settings::groups::EmojiStyle;

use super::{DROPS_TAGS, SYSTEM, from_number, number, overrides_with, style, without_tags};
use crate::assets::EMOJI_FAMILIES;

/// How many times larger than shown an emoji is drawn, on each side.
/// Measured on 2026-12-23 over every glyph of the bundled faces: at 4 hardly
/// a pixel is visibly off, at 3 some are (D641).
const TIMES: u8 = 4;

/// What the one name in a font's fallback list starts with where its emoji
/// take the setting's face. The rest is the setting's number, so that GPUI
/// and the input fields, which keep what they measured by font, measure
/// again when the setting changes.
const ASKED: &str = "kyubi-emoji-faces-";

/// The fallback list that asks for the faces of `style`.
fn asking(style: EmojiStyle) -> FontFallbacks {
    FontFallbacks::from_fonts(vec![format!("{ASKED}{}", number(style))])
}

/// The setting whose faces a font asks for.
fn asked(font: &Font) -> Option<EmojiStyle> {
    let [name] = font.fallbacks.as_ref()?.fallback_list() else {
        return None;
    };
    name.strip_prefix(ASKED)?.parse().ok().map(from_number)
}

/// `font`, its emoji drawn in the face `style` chooses.
pub(crate) fn asks(font: Font, style: EmojiStyle) -> Font {
    Font {
        fallbacks: Some(asking(style)),
        ..font
    }
}

/// `font`, its emoji drawn in the face the setting chooses.
pub(crate) fn with_emoji(font: Font) -> Font {
    asks(font, style())
}

/// An element whose text, and that of all it holds, takes the emoji faces.
pub(crate) trait EmojiFaces: Styled + Sized {
    /// Draws every emoji in the element, those typed in its input fields
    /// too, in the face the setting chooses.
    fn emoji_faces(mut self) -> Self {
        self.text_style().font_fallbacks = Some(asking(style()));
        self
    }
}

impl<T: Styled> EmojiFaces for T {}

/// The first of the [`FontId`]s [`EmojiTextSystem`] gives out itself. The
/// platform's count up from nothing.
const FIRST: usize = 1 << (usize::BITS - 1);

/// The platform's text system, with emoji in the faces the setting chooses
/// and without coloured edges.
pub(crate) struct EmojiTextSystem {
    platform: Arc<dyn PlatformTextSystem>,
    /// What the core's choice of a face takes of the platform.
    facts: EmojiPlatform,
    /// The platform's font and the setting behind each font that asked for
    /// emoji faces, by the font's ID less [`FIRST`].
    asked: RwLock<Vec<(FontId, EmojiStyle)>>,
    /// The emoji faces asked for so far, `None` for one that is missing.
    faces: RwLock<HashMap<String, Option<FontId>>>,
}

impl EmojiTextSystem {
    /// `platform` with kyubi's emoji faces.
    pub(crate) fn new(platform: Arc<dyn PlatformTextSystem>) -> Self {
        Self::with_facts(platform, super::platform())
    }

    /// [`Self::new`] on a platform of these `facts`.
    pub(crate) fn with_facts(platform: Arc<dyn PlatformTextSystem>, facts: EmojiPlatform) -> Self {
        Self {
            platform,
            facts,
            asked: RwLock::default(),
            faces: RwLock::default(),
        }
    }

    /// The platform's font behind `id`, and the setting it asked for.
    fn behind(&self, id: FontId) -> (FontId, Option<EmojiStyle>) {
        let Some(at) = id.0.checked_sub(FIRST) else {
            return (id, None);
        };
        let asked = self.asked.read().unwrap_or_else(PoisonError::into_inner);
        asked
            .get(at)
            .map_or((id, None), |(font, style)| (*font, Some(*style)))
    }

    /// The platform's font behind `id`.
    fn font(&self, id: FontId) -> FontId {
        self.behind(id).0
    }

    /// The font of the emoji face named `family`, if there is one.
    fn face(&self, family: &str) -> Option<FontId> {
        let known = self
            .faces
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(family)
            .copied();
        known.unwrap_or_else(|| {
            let font = gpui::font(family.to_owned());
            let id = self.platform.font_id(&font).ok();
            self.faces
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(family.to_owned(), id);
            id
        })
    }

    /// `params` for the glyph drawn [`TIMES`] larger, for an emoji on a
    /// platform that draws its layers one over the other.
    fn enlarged(&self, params: &RenderGlyphParams) -> Option<RenderGlyphParams> {
        (params.is_emoji && self.facts.bundled_colour).then(|| RenderGlyphParams {
            font_id: self.font(params.font_id),
            scale_factor: params.scale_factor * f32::from(TIMES),
            ..params.clone()
        })
    }

    /// `params` with the platform's font.
    fn own(&self, params: &RenderGlyphParams) -> RenderGlyphParams {
        RenderGlyphParams {
            font_id: self.font(params.font_id),
            ..params.clone()
        }
    }
}

/// `runs`, each with whether it asked for emoji faces, with every part of
/// one that did inside a range of `emoji` in that range's font. The ranges
/// are in order and apart. Neighbours of one font are joined, so that a
/// sequence is not cut where only a colour changes.
fn cut(runs: &[(FontRun, bool)], emoji: &[(std::ops::Range<usize>, FontId)]) -> Vec<FontRun> {
    let mut out: Vec<FontRun> = Vec::with_capacity(runs.len() + 2 * emoji.len());
    let mut push = |from: usize, to: usize, font_id: FontId| {
        let len = to.saturating_sub(from);
        match out.last_mut() {
            _ if len == 0 => {}
            Some(last) if last.font_id == font_id => last.len += len,
            _ => out.push(FontRun { len, font_id }),
        }
    };
    let mut at = 0_usize;
    for (run, asked) in runs {
        let end = at.saturating_add(run.len);
        if *asked {
            for (range, face) in emoji {
                let (from, to) = (range.start.max(at), range.end.min(end));
                if from < to {
                    push(at, from, run.font_id);
                    push(from, to, *face);
                    at = to;
                }
            }
        }
        push(at, end, run.font_id);
        at = end;
    }
    out
}

/// The pixels shown that `drawn`, in pixels [`TIMES`] smaller, touches.
fn shown(drawn: Bounds<DevicePixels>) -> Bounds<DevicePixels> {
    let times = i32::from(TIMES);
    let first = |at: i32| at.div_euclid(times);
    let past = |at: i32| at.saturating_add(times - 1).div_euclid(times);
    let (left, top) = (first(drawn.origin.x.0), first(drawn.origin.y.0));
    let right = past(drawn.origin.x.0.saturating_add(drawn.size.width.0));
    let bottom = past(drawn.origin.y.0.saturating_add(drawn.size.height.0));
    Bounds {
        origin: point(DevicePixels(left), DevicePixels(top)),
        size: size(DevicePixels(right - left), DevicePixels(bottom - top)),
    }
}

/// `bounds` in pixels [`TIMES`] smaller.
fn drawn(bounds: Bounds<DevicePixels>) -> Bounds<DevicePixels> {
    let larger = |at: DevicePixels| DevicePixels(at.0.saturating_mul(i32::from(TIMES)));
    Bounds {
        origin: bounds.origin.map(larger),
        size: bounds.size.map(larger),
    }
}

/// The drawing of `size` pixels in `pixels`, four bytes each with alpha
/// last, as it is shown: each square of [`TIMES`] by [`TIMES`] averaged.
fn averaged(size: Size<DevicePixels>, pixels: Vec<u8>) -> Option<(Size<DevicePixels>, Vec<u8>)> {
    let side = |edge: DevicePixels| u32::try_from(edge.0).ok();
    let image = RgbaImage::from_raw(side(size.width)?, side(size.height)?, pixels)?;
    let small = kyubi_media::sized::averaged(&image, u32::from(TIMES));
    let edge = |side: u32| i32::try_from(side).ok().map(DevicePixels);
    let size = gpui::size(edge(small.width())?, edge(small.height())?);
    Some((size, small.into_raw()))
}

// A method with a default that is not passed on would be lost in silence
// when a new GPUI adds one.
#[deny(clippy::missing_trait_methods)]
impl PlatformTextSystem for EmojiTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.platform.add_fonts(fonts)?;
        self.faces
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        Ok(())
    }

    fn set_missing_glyph_sink(&self, sink: Option<Arc<dyn MissingGlyphSink>>) {
        self.platform.set_missing_glyph_sink(sink);
    }

    fn all_font_names(&self) -> Vec<String> {
        self.platform.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> Result<FontId> {
        let Some(style) = asked(descriptor) else {
            return self.platform.font_id(descriptor);
        };
        let font = self.platform.font_id(&Font {
            fallbacks: None,
            ..descriptor.clone()
        })?;
        // A run given an emoji face by name keeps it.
        let family = descriptor.family.as_str();
        if family == SYSTEM || EMOJI_FAMILIES.contains(&family) {
            return Ok(font);
        }
        let mut asked = self.asked.write().unwrap_or_else(PoisonError::into_inner);
        let entry = (font, style);
        let at = asked
            .iter()
            .position(|known| *known == entry)
            .unwrap_or_else(|| {
                asked.push(entry);
                asked.len() - 1
            });
        Ok(FontId(FIRST + at))
    }

    fn prewarm_fonts(&self, font_ids: &[FontId]) {
        let fonts: Vec<FontId> = font_ids.iter().map(|id| self.font(*id)).collect();
        self.platform.prewarm_fonts(&fonts);
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        self.platform.font_metrics(self.font(font_id))
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        self.platform
            .typographic_bounds(self.font(font_id), glyph_id)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        self.platform.advance(self.font(font_id), glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.platform.glyph_for_char(self.font(font_id), ch)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        match self.enlarged(params) {
            Some(large) => self.platform.glyph_raster_bounds(&large).map(shown),
            None => self.platform.glyph_raster_bounds(&self.own(params)),
        }
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        let small = self.enlarged(params).and_then(|large| {
            let (size, pixels) = self
                .platform
                .rasterize_glyph(&large, drawn(raster_bounds))
                .ok()?;
            averaged(size, pixels)
        });
        match small {
            Some(small) => Ok(small),
            None => self
                .platform
                .rasterize_glyph(&self.own(params), raster_bounds),
        }
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let mut style = None;
        let runs: Vec<(FontRun, bool)> = runs
            .iter()
            .map(|run| {
                let (font_id, asked) = self.behind(run.font_id);
                style = style.or(asked);
                (
                    FontRun {
                        font_id,
                        len: run.len,
                    },
                    asked.is_some(),
                )
            })
            .collect();
        let emoji = style.map_or_else(Vec::new, |style| {
            overrides_with(text, TextKind::Prose, style, self.facts)
        });
        let faces: Vec<_> = emoji
            .iter()
            .filter_map(|(range, family)| Some((range.clone(), self.face(family)?)))
            .collect();
        let drawn = DROPS_TAGS.then(|| without_tags(text, &emoji)).flatten();
        self.platform.layout_line(
            drawn.as_deref().unwrap_or(text),
            font_size,
            &cut(&runs, &faces),
        )
    }

    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        self.platform
            .recommended_rendering_mode(self.font(font_id), font_size)
    }

    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        self.platform.glyph_dilation_for_color(color)
    }
}

#[cfg(test)]
#[path = "faces_tests.rs"]
pub(crate) mod tests;
