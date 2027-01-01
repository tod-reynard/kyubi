// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture that Windows lays over Kyubi's taskbar icon (D832): a disc
//! with a digit or "9+" in it, or a small disc alone.

use kyubi_core::taskbar::Overlay;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Transform};

/// The face of the digits.
const FACE: &[u8] = include_bytes!("../../assets/fonts/SourceSans3-Semibold.ttf");

/// The side of the picture in the taskbar at a scale of 1.
const SIDE: f32 = 16.;
/// The largest side drawn: a scale of 5, which is the largest Windows has.
const LARGEST: u16 = 80;

/// The disc, the light theme's mark of a mention, on which white is read in
/// a light and in a dark taskbar.
const DISC: (u8, u8, u8) = (0xBA, 0x45, 0x0B);

/// A square picture.
pub(super) struct Picture {
    /// Its side in pixels.
    pub(super) size: u16,
    /// Its pixels: red, green, blue and alpha, the colours not multiplied.
    pub(super) rgba: Vec<u8>,
}

/// Draws `overlay` for a window of the scale `scale`; none where there is
/// nothing to show.
pub(super) fn draw(overlay: Overlay, scale: f32) -> Option<Picture> {
    let text = match overlay {
        Overlay::Nothing => return None,
        Overlay::Dot => String::new(),
        Overlay::Digit(digit) => digit.to_string(),
        Overlay::OverNine => "9+".to_owned(),
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "held between the smallest and the largest side first"
    )]
    let size = (SIDE * scale).round().clamp(SIDE, f32::from(LARGEST)) as u16;
    let side = f32::from(size);
    let mut pixels = Pixmap::new(size.into(), size.into())?;
    // The dot stands in the corner that the picture takes of the icon.
    let radius = if text.is_empty() {
        side * 0.32
    } else {
        side / 2.
    };
    let centre = side - radius;
    let disc = PathBuilder::from_circle(centre, centre, radius)?;
    let (red, green, blue) = DISC;
    fill(
        &mut pixels,
        &disc,
        Color::from_rgba8(red, green, blue, u8::MAX),
    );
    // Two characters are drawn smaller, to stay inside the disc.
    let height = side * if text.len() > 1 { 0.68 } else { 0.86 };
    if let Some(text) = outline(&text, height, centre) {
        fill(&mut pixels, &text, Color::WHITE);
    }
    let rgba = pixels
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Picture { size, rgba })
}

fn fill(pixels: &mut Pixmap, path: &Path, colour: Color) {
    let mut paint = Paint::default();
    paint.set_color(colour);
    paint.anti_alias = true;
    pixels.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// The outlines of `text` at `height` pixels an em, around the middle of the
/// picture at (`centre`, `centre`); none without any.
fn outline(text: &str, height: f32, centre: f32) -> Option<Path> {
    let face = FontRef::new(FACE).ok()?;
    let size = Size::new(height);
    let outlines = face.outline_glyphs();
    let advances = face.glyph_metrics(size, LocationRef::default());
    let mut pen = Pen {
        path: PathBuilder::new(),
        x: 0.,
    };
    for character in text.chars() {
        let glyph: GlyphId = face.charmap().map(character)?;
        outlines
            .get(glyph)?
            .draw(
                DrawSettings::unhinted(size, LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        pen.x += advances.advance_width(glyph)?;
    }
    let path = pen.path.finish()?;
    // By what is drawn, not by the advances: a "1" stands off its middle.
    let drawn = path.bounds();
    path.transform(Transform::from_translate(
        centre - f32::midpoint(drawn.left(), drawn.right()),
        centre - f32::midpoint(drawn.top(), drawn.bottom()),
    ))
}

/// Collects a glyph's outline, turned from up to down.
struct Pen {
    path: PathBuilder,
    x: f32,
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x, -y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x, -y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(self.x + cx, -cy, self.x + x, -y);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path
            .cubic_to(self.x + ax, -ay, self.x + bx, -by, self.x + x, -y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::taskbar::Overlay;

    use super::{Picture, draw};

    fn alpha(picture: &Picture, x: usize, y: usize) -> u8 {
        picture.rgba[(y * usize::from(picture.size) + x) * 4 + 3]
    }

    /// How many pixels are more white than the disc's colour.
    fn white(picture: &Picture) -> usize {
        let pixels = picture.rgba.as_chunks::<4>().0;
        pixels
            .iter()
            .filter(|pixel| pixel[2] > 0x84 && pixel[3] > 0x80)
            .count()
    }

    /// Every picture is as large as the window's scale asks, stays inside
    /// its disc, and no two of them look the same.
    #[test]
    fn each_count_has_a_picture_of_its_own() {
        assert!(draw(Overlay::Nothing, 1.).is_none());
        for (scale, side) in [(0.5, 16), (1., 16), (1.25, 20), (2., 32), (99., 80)] {
            let mut seen: Vec<Vec<u8>> = Vec::new();
            let digits = (1..=9).map(Overlay::Digit);
            for overlay in digits.chain([Overlay::OverNine, Overlay::Dot]) {
                let is_dot = matches!(overlay, Overlay::Dot);
                let picture = draw(overlay, scale).expect("there is something to show");
                assert_eq!(picture.size, side);
                let side = usize::from(side);
                assert_eq!(picture.rgba.len(), side * side * 4);
                assert_eq!(alpha(&picture, 0, 0), 0, "the corner is clear");
                assert_eq!(alpha(&picture, side * 2 / 3, side * 2 / 3), 255);
                // At least a pixel's width of a digit's height is white.
                assert_eq!(white(&picture) >= side / 2, !is_dot, "at {side}");
                assert!(!seen.contains(&picture.rgba), "two look the same");
                seen.push(picture.rgba);
            }
        }
    }
}
