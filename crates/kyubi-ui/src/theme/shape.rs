// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shape everything is drawn in: corners, spacing, gaps, lines, shadows
//! and raised edges, as `appearance.shape` or the theme has them (D886).
//!
//! A view names what it draws ([`RADIUS_CONTROL`], [`OUTLINE`], [`spaced`]) and
//! never a number of its own, and the name becomes a length when the element
//! is built. One shape serves the process, like the icons' thickness and the
//! components' theme (Q424).

use std::cell::Cell;

use gpui::{
    AbsoluteLength, BoxShadow, Div, Hsla, ParentElement as _, Pixels, Rems, Styled, div, hsla, px,
};
use kyubi_settings::groups::AppearanceShape;

use super::scaled;

/// The shape in numbers: design pixels, but for `spacing`, which is a share
/// of the usual.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    corners: f32,
    spacing: f32,
    gaps: f32,
    lines: f32,
    shadows: f32,
    raised: bool,
}

/// Kyubi's own shape, which the settings' defaults are; a test holds them to
/// each other.
const USUAL: Shape = Shape {
    corners: 5.,
    spacing: 1.,
    gaps: 0.,
    lines: 1.,
    shadows: 15.,
    raised: false,
};

thread_local! {
    static SHAPE: Cell<Shape> = const { Cell::new(USUAL) };
    /// Whether what is drawn is dark.
    static DARK: Cell<bool> = const { Cell::new(false) };
}

fn shape() -> Shape {
    SHAPE.get()
}

/// Draws in `wanted` from now on, and says whether that is another shape
/// than before.
pub(crate) fn set(wanted: &AppearanceShape) -> bool {
    // Every setting's bound is far below 65,536, so the conversion is exact.
    let number = |n: u32| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
    let wanted = Shape {
        corners: number(wanted.corners.get()),
        spacing: number(wanted.spacing.get()) / 100.,
        gaps: number(wanted.gaps.get()),
        lines: number(wanted.lines.get()),
        shadows: number(wanted.shadows.get()),
        raised: wanted.raised,
    };
    SHAPE.replace(wanted) != wanted
}

/// Raises edges for a dark or a light look from now on.
pub(super) fn set_dark(dark: bool) {
    DARK.set(dark);
}

/// The corners of a kind of thing. With square corners all of them are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    /// `appearance.shape.corners`, and this much more.
    Rounder(f32),
    /// A small thing's own radius at the usual setting, which follows it down
    /// to square and a little way up: a checkbox must not become a disc.
    Small(f32),
    /// The corners of a picture of this size, which never become so round
    /// that a room's picture looks like a person's.
    Picture(f32, f32),
    /// Round ends, unless corners are square.
    Pill,
}

/// The corners of a control: a button, an input, a list row.
pub const RADIUS_CONTROL: Corner = Corner::Rounder(0.);
/// The corners of an account's avatar in the account strip.
pub const RADIUS_ACCOUNT: Corner = Corner::Rounder(2.);
/// The corners of a floating sheet: the palette, a popover.
pub const RADIUS_OVERLAY: Corner = Corner::Rounder(3.);
/// The corners of a small mark: a checkbox, a badge, a key.
pub const RADIUS_SMALL: Corner = Corner::Small(3.);
/// Round ends: a reaction, a count.
pub const PILL: Corner = Corner::Pill;

impl Corner {
    /// The radius in design pixels.
    fn design(self) -> f32 {
        let corners = shape().corners;
        match self {
            _ if corners <= 0. => 0.,
            Self::Rounder(more) => corners + more,
            Self::Picture(more, size) => (corners + more).min(size * 0.3),
            Self::Small(usual) => usual * corners.min(8.) / USUAL.corners,
            Self::Pill => 9999.,
        }
    }

    /// The radius in a window whose text size is `rem`.
    pub fn to_pixels(self, rem: Pixels) -> Pixels {
        scaled(self.design()).to_pixels(rem)
    }
}

impl From<Corner> for AbsoluteLength {
    fn from(corner: Corner) -> Self {
        scaled(corner.design()).into()
    }
}

/// The thickness of an outline.
#[derive(Clone, Copy, Debug)]
pub struct Line;

/// The outline of a control or a panel.
pub const OUTLINE: Line = Line;

impl From<Line> for AbsoluteLength {
    fn from(_: Line) -> Self {
        px(shape().lines).into()
    }
}

/// The room above or below something that is `pixels` at the usual spacing.
pub fn spaced(pixels: f32) -> Rems {
    scaled(pixels * shape().spacing)
}

/// The height of a row that is `pixels` high at the usual spacing, of which
/// `text` is its lines of text, which keep their height.
pub fn row_height(pixels: f32, text: f32) -> f32 {
    (pixels - text).mul_add(shape().spacing, text)
}

/// The gap between panels, or `None` where a line divides them.
pub fn gap() -> Option<f32> {
    Some(shape().gaps).filter(|gap| *gap > 0.)
}

/// Whether controls have raised edges.
pub fn is_raised() -> bool {
    shape().raised
}

/// What makes a card of the panel it is laid over: its corners covered in
/// `behind`, the colour of the gap, since an element clips its content to a
/// rectangle and not to its own rounded corners, and its raised edges. The
/// panel's own box has to clip it. Over a picture there is no one colour, and
/// the corners stay square.
pub fn card(behind: Option<Hsla>) -> Div {
    let radius = scaled(RADIUS_OVERLAY.design());
    let cover = |behind| {
        div()
            .absolute()
            .inset(-radius)
            .border(radius)
            .border_color(behind)
            .rounded(scaled(2. * RADIUS_OVERLAY.design()))
    };
    div()
        .absolute()
        .inset_0()
        .child(raised_frame())
        .children(behind.filter(|_| RADIUS_OVERLAY.design() > 0.).map(cover))
}

/// The raised edges of a panel, inside its frame.
fn raised_frame() -> Div {
    let mut frame = div()
        .absolute()
        .inset(px(shape().lines))
        .rounded(RADIUS_CONTROL);
    frame.style().box_shadow = Some(edges(0., false));
    frame
}

/// What an element's shadow says about it.
pub trait Depth: Styled + Sized {
    /// The shadow of a sheet that floats over the rest, as far as
    /// `appearance.shape.shadows` has it reach.
    #[must_use]
    fn floats(mut self) -> Self {
        let reach = shape().shadows;
        let mut shadows = edges(shape().lines, false);
        if reach > 0. {
            let ink = hsla(0., 0., 0., 0.1);
            shadows.push(shadow(ink, reach * 2. / 3., reach, -reach / 5.));
            shadows.push(shadow(
                ink,
                reach * 4. / 15.,
                reach * 0.4,
                -reach * 4. / 15.,
            ));
        }
        self.style().box_shadow = Some(shadows);
        self
    }

    /// The edges of a control that can be pressed, where they are raised;
    /// `held` turns them round, as while it is pressed or on.
    #[must_use]
    fn stands_out(mut self, held: bool) -> Self {
        let edges = edges(shape().lines, held);
        if !edges.is_empty() {
            self.style().box_shadow = Some(edges);
        }
        self
    }
}

impl<E: Styled> Depth for E {}

fn shadow(ink: Hsla, down: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(down), ink)
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

/// The light and the dark edge of what is raised, inside its outline of
/// `outline` pixels, which is drawn over them: none where edges are flat.
fn edges(outline: f32, held: bool) -> Vec<BoxShadow> {
    if !is_raised() {
        return Vec::new();
    }
    // On a dark surface a white edge shows far more than a black one.
    let (light, dark) = if DARK.get() {
        (hsla(0., 0., 1., 0.16), hsla(0., 0., 0., 0.55))
    } else {
        (hsla(0., 0., 1., 0.9), hsla(0., 0., 0., 0.3))
    };
    let (above, below) = if held { (dark, light) } else { (light, dark) };
    let by = outline + 1.;
    [(by, above), (-by, below)]
        .into_iter()
        .map(|(by, ink)| {
            let mut edge = BoxShadow::new(px(by), px(by), ink);
            edge.inset = true;
            edge
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults of the settings are Kyubi's own shape.
    #[test]
    fn the_usual_shape_is_the_default() {
        assert!(!set(&AppearanceShape::default()));
    }

    /// Square corners make everything square, and small things stay small.
    #[test]
    fn corners_follow_the_setting() {
        let of = |corners: u32| {
            let corners = corners.try_into().unwrap_or_default();
            set(&AppearanceShape {
                corners,
                ..AppearanceShape::default()
            });
            [RADIUS_CONTROL, RADIUS_OVERLAY, RADIUS_SMALL, PILL].map(Corner::design)
        };
        assert_eq!(of(0), [0.; 4]);
        assert_eq!(of(5), [5., 8., 3., 9999.]);
        assert_eq!(of(16), [16., 19., 4.8, 9999.]);
        set(&AppearanceShape::default());
    }
}
