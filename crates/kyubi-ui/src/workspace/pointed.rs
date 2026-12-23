// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A box that points at what it is for, as a context menu does
//! ([D492](../../../../docs/architecture.md#decision-records)): it stands
//! beside a place in the window, with a tip on the edge that faces it.
//!
//! [`place`] says where the box goes and on which edge the tip is; it is
//! plain geometry in pixels.

use gpui::{
    AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, PathBuilder, Pixels, Point, Position, Size, Style, Window, point, px,
    size,
};

use crate::theme::Tokens;

/// How long the tip is, from the box's edge to the place it points at.
const LENGTH: f32 = 8.;
/// Half the width of the tip where it leaves the edge.
const HALF: f32 = 8.;
/// How far from the box's corner the tip stands where there is room.
const FROM_CORNER: f32 = 18.;

/// The edge of a box its tip is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Edge {
    /// The box stands right of the place, and its tip points left.
    Left,
    /// The box stands left of the place.
    Right,
    /// The box stands under the place.
    Top,
    /// The box stands over the place.
    Bottom,
}

/// The measures of a tip and of what is around it, in pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Measures {
    /// How far the box stays from the window's edges.
    pub margin: Pixels,
    /// The tip's length.
    pub length: Pixels,
    /// The least from the box's corner to the middle of the tip's foot,
    /// which leaves the rounded corner whole.
    pub least: Pixels,
    /// How far the tip may lean along the edge, to reach a place nearer to
    /// the corner than that.
    pub lean: Pixels,
    /// From the box's corner to the tip's middle, where there is room.
    pub usual: Pixels,
}

/// Where a box of `size` goes that is for the place `at` of a window of
/// `window`, and the edge its tip is on.
///
/// The box stands right of the place, else left of it, else under it, else
/// over it: the first of these at which it is whole inside the window and
/// its tip reaches the place, upright or else leaning. Where none is, it covers what it must to stay
/// inside the window, without a tip.
pub(super) fn place(
    at: Point<Pixels>,
    size: Size<Pixels>,
    window: Size<Pixels>,
    m: Measures,
) -> (Point<Pixels>, Option<Edge>) {
    // Where a box of `length` starts along an axis of the window of `room`,
    // as near to `from` as it is whole.
    let inside = |from: Pixels, length: Pixels, room: Pixels| {
        from.min(room - m.margin - length).max(m.margin)
    };
    let along = |at: Pixels, length: Pixels, room: Pixels, least: Pixels| {
        let start = inside(at - m.usual, length, room);
        let tip = at - start;
        (tip >= least && tip <= length - least).then_some(start)
    };
    let whole = |start: Pixels, length: Pixels, room: Pixels| {
        start >= m.margin && start + length <= room - m.margin
    };
    let across = |edge: Edge| match edge {
        Edge::Left => at.x + m.length,
        Edge::Right => at.x - m.length - size.width,
        Edge::Top => at.y + m.length,
        Edge::Bottom => at.y - m.length - size.height,
    };
    // An upright tip on any side is better than one that leans, which only
    // a place near a corner of the window needs: in a bar, whose menus hang
    // from it.
    let upright = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom].map(|e| (m.least, e));
    let leaning = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
    let leaning = leaning.map(|e| (m.least - m.lean, e));
    for (least, edge) in upright.into_iter().chain(leaning) {
        let start = across(edge);
        let origin = match edge {
            Edge::Left | Edge::Right => whole(start, size.width, window.width)
                .then(|| along(at.y, size.height, window.height, least))
                .flatten()
                .map(|y| point(start, y)),
            Edge::Top | Edge::Bottom => whole(start, size.height, window.height)
                .then(|| along(at.x, size.width, window.width, least))
                .flatten()
                .map(|x| point(x, start)),
        };
        if let Some(origin) = origin {
            return (origin, Some(edge));
        }
    }
    let origin = point(
        inside(at.x, size.width, window.width),
        inside(at.y, size.height, window.height),
    );
    (origin, None)
}

/// `child`, a box of its own background and border, beside the place `at` of
/// the window and pointing at it, at least `margin` from the window's edges.
pub(super) fn pointed(
    at: Point<Pixels>,
    margin: Pixels,
    corner: Pixels,
    tokens: &Tokens,
    child: impl IntoElement,
) -> Pointed {
    Pointed {
        at,
        margin,
        corner,
        fill: tokens.overlay,
        line: tokens.border,
        child: child.into_any_element(),
    }
}

/// See [`pointed`].
pub(super) struct Pointed {
    at: Point<Pixels>,
    margin: Pixels,
    corner: Pixels,
    fill: gpui::Hsla,
    line: gpui::Hsla,
    child: AnyElement,
}

impl Element for Pointed {
    type RequestLayoutState = LayoutId;
    /// The box's bounds, and the edge its tip is on with the place of the
    /// middle of the tip's foot along it.
    type PrepaintState = (Bounds<Pixels>, Option<(Edge, Pixels)>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        // Out of the flow, as `gpui::anchored` is.
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) -> (Bounds<Pixels>, Option<(Edge, Pixels)>) {
        let laid = window.layout_bounds(*child).size;
        let unit = window.rem_size() / 16.;
        let measures = Measures {
            // On Linux the window's own shadow is part of it.
            margin: self.margin + window.client_inset().unwrap_or_default(),
            length: unit * LENGTH,
            least: self.corner + unit * HALF,
            lean: unit * HALF,
            usual: (unit * FROM_CORNER).max(self.corner + unit * HALF),
        };
        let (origin, edge) = place(self.at, laid, window.viewport_size(), measures);
        let origin = point(origin.x.round(), origin.y.round());
        window.with_element_offset(origin - bounds.origin, |window| {
            self.child.prepaint(window, cx);
        });
        let drawn = Bounds::new(origin, laid);
        let least = measures.least;
        let tip = edge.map(|edge| {
            let foot = match edge {
                Edge::Left | Edge::Right => {
                    let last = drawn.bottom() - least;
                    self.at.y.min(last).max(drawn.top() + least)
                }
                Edge::Top | Edge::Bottom => {
                    let last = drawn.right() - least;
                    self.at.x.min(last).max(drawn.left() + least)
                }
            };
            (edge, foot)
        });
        (drawn, tip)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut LayoutId,
        (drawn, tip): &mut (Bounds<Pixels>, Option<(Edge, Pixels)>),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        let Some((edge, foot)) = *tip else {
            return;
        };
        let half = window.rem_size() / 16. * HALF;
        // The tip lies over the box's border, one pixel wide, and opens it:
        // its fill reaches the border's inner side, and its own lines start
        // in the border's middle.
        let from = |depth: Pixels| match edge {
            Edge::Left => point(drawn.left() + depth, foot),
            Edge::Right => point(drawn.right() - depth, foot),
            Edge::Top => point(foot, drawn.top() + depth),
            Edge::Bottom => point(foot, drawn.bottom() - depth),
        };
        let side = match edge {
            Edge::Left | Edge::Right => size(px(0.), half),
            Edge::Top | Edge::Bottom => size(half, px(0.)),
        };
        let corners = |depth: Pixels| {
            let middle = from(depth);
            [
                point(middle.x - side.width, middle.y - side.height),
                self.at,
                point(middle.x + side.width, middle.y + side.height),
            ]
        };
        let mut inner = PathBuilder::fill();
        inner.add_polygon(&corners(px(1.)), true);
        let mut lines = PathBuilder::stroke(px(1.));
        lines.add_polygon(&corners(px(0.5)), false);
        for (path, colour) in [(inner, self.fill), (lines, self.line)] {
            if let Ok(path) = path.build() {
                window.paint_path(path, colour);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Edge, Measures, place};
    use gpui::{Bounds, point, px, size};

    const WINDOW: (f32, f32) = (400., 300.);

    fn measures() -> Measures {
        Measures {
            margin: px(8.),
            length: px(8.),
            least: px(16.),
            lean: px(8.),
            usual: px(18.),
        }
    }

    /// Wherever the place is and however large the box, the box is whole
    /// inside the window; with a tip, it leaves the place free and the tip
    /// ends at it, on the edge that faces it; and it has no tip only where
    /// no side has room.
    #[test]
    fn a_box_stands_beside_its_place() {
        let m = measures();
        let window = size(px(WINDOW.0), px(WINDOW.1));
        let steps = |to: f32| (0_u16..=40).map(move |n| px(to * f32::from(n) / 40.));
        let sizes = [
            (60., 40.),
            (150., 250.),
            (200., 284.),
            (384., 100.),
            (384., 284.),
        ];
        let mut seen = Vec::new();
        for (wide, high) in sizes {
            for x in steps(WINDOW.0) {
                for y in steps(WINDOW.1) {
                    let (at, size) = (point(x, y), size(px(wide), px(high)));
                    let (origin, edge) = place(at, size, window, m);
                    let drawn = Bounds::new(origin, size);
                    assert!(drawn.left() >= m.margin && drawn.top() >= m.margin);
                    assert!(drawn.right() <= window.width - m.margin);
                    assert!(drawn.bottom() <= window.height - m.margin);
                    let (gap, along, length) = match edge {
                        Some(Edge::Left) => (drawn.left() - x, y - drawn.top(), size.height),
                        Some(Edge::Right) => (x - drawn.right(), y - drawn.top(), size.height),
                        Some(Edge::Top) => (drawn.top() - y, x - drawn.left(), size.width),
                        Some(Edge::Bottom) => (y - drawn.bottom(), x - drawn.left(), size.width),
                        None => {
                            let beside =
                                |room: gpui::Pixels, at: gpui::Pixels, long: gpui::Pixels| {
                                    let need = long + m.length + m.margin;
                                    at >= need || room - at >= need
                                };
                            let inner = |room: gpui::Pixels, at: gpui::Pixels| {
                                let least = m.margin + m.least - m.lean;
                                at >= least && at <= room - least
                            };
                            let sides =
                                beside(window.width, x, size.width) && inner(window.height, y);
                            let ends =
                                beside(window.height, y, size.height) && inner(window.width, x);
                            assert!(!sides && !ends, "{at:?} {size:?} has room for a tip");
                            continue;
                        }
                    };
                    assert!((gap - m.length).abs() < px(0.01), "{at:?} {size:?} {gap:?}");
                    let near = m.least - m.lean;
                    assert!(along >= near && along <= length - near);
                    if !seen.contains(&edge) {
                        seen.push(edge);
                    }
                }
            }
        }
        assert_eq!(seen.len(), 4, "every edge has its turn: {seen:?}");
    }

    /// In the middle of a window a box stands right of its place, as a menu
    /// does by habit; at the bars it hangs under or stands over it.
    #[test]
    fn the_usual_sides() {
        let window = size(px(1000.), px(700.));
        let edge = |x: f32, y: f32| {
            place(
                point(px(x), px(y)),
                size(px(200.), px(300.)),
                window,
                measures(),
            )
            .1
        };
        assert_eq!(edge(500., 300.), Some(Edge::Left));
        assert_eq!(edge(900., 300.), Some(Edge::Right));
        assert_eq!(edge(500., 17.), Some(Edge::Top));
        assert_eq!(edge(500., 690.), Some(Edge::Bottom));
        assert_eq!(edge(980., 17.), Some(Edge::Top), "the last button of a bar");
        assert_eq!(edge(3., 697.), None, "a corner reaches no edge");
    }
}
