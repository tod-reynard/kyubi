// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lines and dots of the network map as one small picture each, stretched and
//! turned into place by the graphics card
//! ([D1281](../../../../../../docs/architecture.md#decision-records)).
//!
//! GPUI draws a filled path by binning its curves into tiles on the processor,
//! every frame, and a tile keeps a copy of each curve that crosses it. Long
//! lines across the whole map cross most tiles, so some 10,000 of them cost
//! hundreds of megabytes a frame. A sprite is one record of a fixed size,
//! however long the line is.

use gpui::{
    App, Bounds, Hsla, Pixels, Point, SharedString, TransformationMatrix, Window, fill, point, px,
    size,
};

/// A line's cross-section: what a line one pixel wide covers of a pixel
/// beside it, which falls off over one pixel to both sides. Sampled at the
/// middle of each pixel this is an even, smooth edge at any angle.
const LINE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="16" viewBox="0 0 64 16"><defs><linearGradient id="a" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-opacity="0"/><stop offset=".5"/><stop offset="1" stop-opacity="0"/></linearGradient></defs><rect width="64" height="16" fill="url(#a)"/></svg>"#;
/// The line picture's size in device pixels.
const LINE_SIZE: (f32, f32) = (64.0, 16.0);
/// A disc with an empty edge around it, so that no neighbour in the atlas
/// shows at its border.
const DOT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 20 20"><circle cx="10" cy="10" r="9"/></svg>"#;
/// The part of the dot picture that is the disc.
const DOT_FILLED: f32 = 0.9;
/// Largest disc drawn as a sprite, in logical pixels across. Each size is a
/// picture of its own in the atlas, and large discs are few.
const DOT_LARGEST: f32 = 26.0;

/// Draws lines and dots at the window's scale.
pub(super) struct Ink {
    line: SharedString,
    dot: SharedString,
    scale: f32,
}

impl Ink {
    pub(super) fn new(window: &Window) -> Self {
        Self {
            line: SharedString::new_static("network-map-line"),
            dot: SharedString::new_static("network-map-dot"),
            scale: window.scale_factor(),
        }
    }

    /// A straight line of `width` logical pixels.
    pub(super) fn line(
        &self,
        from: Point<Pixels>,
        to: Point<Pixels>,
        width: f32,
        colour: Hsla,
        window: &mut Window,
        cx: &App,
    ) {
        let scaled =
            |at: Point<Pixels>| (f32::from(at.x) * self.scale, f32::from(at.y) * self.scale);
        // A line thinner than a pixel covers less of it.
        let width = width * self.scale;
        let Some(place) = line_transform(scaled(from), scaled(to), width.max(1.0) + 1.0) else {
            return;
        };
        let picture = Bounds::new(
            Point::default(),
            size(px(LINE_SIZE.0 / self.scale), px(LINE_SIZE.1 / self.scale)),
        );
        // Only a broken picture fails, and this one is a constant.
        let _drawn = window.paint_svg(
            picture,
            self.line.clone(),
            Some(LINE),
            place,
            colour.opacity(width.min(1.0)),
            cx,
        );
    }

    /// A disc of `radius` logical pixels.
    pub(super) fn dot(
        &self,
        middle: Point<Pixels>,
        radius: f32,
        colour: Hsla,
        window: &mut Window,
        cx: &App,
    ) {
        let across = radius * 2.0;
        if across > DOT_LARGEST {
            let disc = Bounds::new(
                point(middle.x - px(radius), middle.y - px(radius)),
                size(px(across), px(across)),
            );
            window.paint_quad(fill(disc, colour).corner_radii(px(radius)));
            return;
        }
        let exact = across / DOT_FILLED * self.scale;
        let side = exact.ceil().max(1.0);
        let corner = |at: Pixels| f32::from(at) * self.scale - exact * 0.5;
        let place = TransformationMatrix {
            rotation_scale: [[exact / side, 0.0], [0.0, exact / side]],
            translation: [corner(middle.x), corner(middle.y)],
        };
        let side = px(side / self.scale);
        let _drawn = window.paint_svg(
            Bounds::new(Point::default(), size(side, side)),
            self.dot.clone(),
            Some(DOT),
            place,
            colour,
            cx,
        );
    }
}

/// What puts the line picture from `from` to `to` in device pixels, `height`
/// across; `None` for a line too short to see.
fn line_transform(from: (f32, f32), to: (f32, f32), height: f32) -> Option<TransformationMatrix> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.hypot(dy);
    if !length.is_finite() || length < 0.5 {
        return None;
    }
    let (nx, ny) = (-dy / length * height, dx / length * height);
    Some(TransformationMatrix {
        rotation_scale: [
            [dx / LINE_SIZE.0, nx / LINE_SIZE.1],
            [dy / LINE_SIZE.0, ny / LINE_SIZE.1],
        ],
        translation: [from.0 - nx * 0.5, from.1 - ny * 0.5],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point of the picture comes to lie.
    fn placed(place: &TransformationMatrix, x: f32, y: f32) -> (f32, f32) {
        let [across, down] = place.rotation_scale;
        (
            (across[0] * x + across[1] * y + place.translation[0]).round(),
            (down[0] * x + down[1] * y + place.translation[1]).round(),
        )
    }

    #[test]
    fn a_line_goes_from_end_to_end() {
        for to in [(110.0, 20.0), (10.0, 320.0), (-90.0, -80.0), (40.0, -20.0)] {
            let from = (10.0, 20.0);
            let m = line_transform(from, to, 2.0).expect("long enough");
            let middle = LINE_SIZE.1 / 2.0;
            assert_eq!(placed(&m, 0.0, middle), from);
            assert_eq!(placed(&m, LINE_SIZE.0, middle), to);
        }
        // Its width is across, half to each side.
        let m = line_transform((0.0, 0.0), (100.0, 0.0), 2.0).expect("long enough");
        assert_eq!(placed(&m, 0.0, 0.0), (0.0, -1.0));
        assert_eq!(placed(&m, 0.0, LINE_SIZE.1), (0.0, 1.0));
    }

    #[test]
    fn no_line_without_a_length() {
        assert!(line_transform((1.0, 1.0), (1.0, 1.0), 2.0).is_none());
        assert!(line_transform((1.0, 1.0), (f32::NAN, 1.0), 2.0).is_none());
    }
}
