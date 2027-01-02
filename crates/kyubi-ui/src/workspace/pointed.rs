// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A box that points at what it is for, as a context menu does
//! ([D492, D705](../../../../docs/architecture.md#decision-records)): it
//! stands beside a [`Thing`] in the window, with a tip on the edge that faces
//! it.
//!
//! [`place`] says where the box goes and on which edge the tip is; it is
//! plain geometry in pixels.

use gpui::{
    AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, PathBuilder, Pixels, Point, Position, Size, Style, Window, point, px,
    size,
};

use crate::theme::{OUTLINE, Tokens};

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

/// What a box is for: it leaves the whole of `area` free, and its tip ends
/// at the area's edge, at the height or the breadth of `aim`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Thing {
    /// The point the tip aims at, inside `area`.
    pub aim: Point<Pixels>,
    /// What the box and its tip leave free.
    pub area: Bounds<Pixels>,
    /// Whether the box hangs under the thing, or stands over it, before it
    /// stands beside it: for what lies in a row with others like it, which
    /// a box beside it would cover.
    pub hangs: bool,
}

/// How far a tip ends from the thing it points at, in design pixels.
const APART: f32 = 3.;

/// How much the pointer covers beside its own point, in design pixels: to
/// the left and above, to the right, and below. A tip that ends there would
/// be under it.
const POINTER: (f32, f32, f32) = (6., 14., 20.);

/// The highest a row is whose middle a tip aims at, in design pixels. In a
/// higher one, as a long message, the middle may be far from the pointer.
const ROW: f32 = 56.;

impl Thing {
    /// The whole of what is drawn at `bounds`, small enough that its middle
    /// is near wherever the pointer is on it. `unit` is a design pixel.
    pub(super) fn whole(bounds: Bounds<Pixels>, unit: Pixels) -> Self {
        Self {
            aim: bounds.center(),
            area: bounds.dilate(unit * APART),
            hangs: bounds.size.width > bounds.size.height * 1.5,
        }
    }

    /// The pointer at `at`, on the row drawn at `row` if it is on one: the
    /// tip aims at the row's middle, but beside the pointer, which may be
    /// far from the row's ends.
    pub(super) fn pointer(at: Point<Pixels>, row: Option<Bounds<Pixels>>, unit: Pixels) -> Self {
        let (before, after, below) = POINTER;
        let middle = row
            .filter(|row| row.size.height <= unit * ROW)
            .map_or(at.y, |row| row.center().y);
        let from = point(at.x - unit * before, at.y.min(middle) - unit * before);
        let to = point(at.x + unit * after, (at.y + unit * below).max(middle));
        Self {
            aim: point(at.x, middle),
            area: Bounds::from_corners(from, to),
            hangs: false,
        }
    }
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

/// Where a box of `size` goes that is for `thing` in a window of `window`,
/// and the edge its tip is on.
///
/// The box stands right of the thing, else left of it, else under it, else
/// over it, or under and over it first where it hangs: the first of these at
/// which it is whole inside the window and its tip reaches the thing,
/// upright or else leaning. Where none is, it covers what it must to stay
/// inside the window, without a tip.
pub(super) fn place(
    thing: Thing,
    size: Size<Pixels>,
    window: Size<Pixels>,
    m: Measures,
) -> (Point<Pixels>, Option<Edge>) {
    let Thing { aim, area, hangs } = thing;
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
        Edge::Left => area.right() + m.length,
        Edge::Right => area.left() - m.length - size.width,
        Edge::Top => area.bottom() + m.length,
        Edge::Bottom => area.top() - m.length - size.height,
    };
    // An upright tip on any side is better than one that leans, which only
    // a place near a corner of the window needs: in a bar, whose menus hang
    // from it.
    let beside = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
    let hanging = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
    let upright = if hangs { hanging } else { beside }.map(|e| (m.least, e));
    let leaning = hanging;
    let leaning = leaning.map(|e| (m.least - m.lean, e));
    for (least, edge) in upright.into_iter().chain(leaning) {
        let start = across(edge);
        let origin = match edge {
            Edge::Left | Edge::Right => whole(start, size.width, window.width)
                .then(|| along(aim.y, size.height, window.height, least))
                .flatten()
                .map(|y| point(start, y)),
            Edge::Top | Edge::Bottom => whole(start, size.height, window.height)
                .then(|| along(aim.x, size.width, window.width, least))
                .flatten()
                .map(|x| point(x, start)),
        };
        if let Some(origin) = origin {
            return (origin, Some(edge));
        }
    }
    let origin = point(
        inside(aim.x, size.width, window.width),
        inside(aim.y, size.height, window.height),
    );
    (origin, None)
}

/// Where the tip on `edge` of the box for `thing` ends.
fn tip_end(thing: Thing, edge: Edge) -> Point<Pixels> {
    let Thing { aim, area, .. } = thing;
    match edge {
        Edge::Left => point(area.right(), aim.y),
        Edge::Right => point(area.left(), aim.y),
        Edge::Top => point(aim.x, area.bottom()),
        Edge::Bottom => point(aim.x, area.top()),
    }
}

/// `child`, a box of its own background and border, beside `thing` and
/// pointing at it, at least `margin` from the window's edges.
pub(super) fn pointed(
    thing: Thing,
    margin: Pixels,
    corner: Pixels,
    tokens: &Tokens,
    child: impl IntoElement,
) -> Pointed {
    Pointed {
        thing,
        margin,
        corner,
        fill: tokens.overlay,
        line: tokens.border,
        tip: true,
        child: child.into_any_element(),
    }
}

/// See [`pointed`].
pub(super) struct Pointed {
    thing: Thing,
    margin: Pixels,
    corner: Pixels,
    fill: gpui::Hsla,
    line: gpui::Hsla,
    tip: bool,
    child: AnyElement,
}

impl Pointed {
    /// The same, with no tip.
    pub(super) const fn without_tip(mut self) -> Self {
        self.tip = false;
        self
    }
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
        let (origin, edge) = place(self.thing, laid, window.viewport_size(), measures);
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
                    self.thing.aim.y.min(last).max(drawn.top() + least)
                }
                Edge::Top | Edge::Bottom => {
                    let last = drawn.right() - least;
                    self.thing.aim.x.min(last).max(drawn.left() + least)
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
        let Some((edge, foot)) = tip.filter(|_| self.tip) else {
            return;
        };
        let half = window.rem_size() / 16. * HALF;
        let end = tip_end(self.thing, edge);
        let line = OUTLINE.thick();
        // The tip lies over the box's border, if it has one, and opens it:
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
                end,
                point(middle.x + side.width, middle.y + side.height),
            ]
        };
        let mut inner = PathBuilder::fill();
        inner.add_polygon(&corners(line), true);
        let mut lines = PathBuilder::stroke(line);
        lines.add_polygon(&corners(line / 2.), false);
        let stroked = (line > px(0.)).then_some((lines, self.line));
        for (path, colour) in [(inner, self.fill)].into_iter().chain(stroked) {
            if let Ok(path) = path.build() {
                window.paint_path(path, colour);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Edge, Measures, Thing, place, tip_end};
    use gpui::{Bounds, Pixels, point, px, size};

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

    /// The pointer at (`x`, `y`) alone, on a row and on a high message, and
    /// a tab, an avatar and a point there.
    fn things(x: Pixels, y: Pixels) -> [Thing; 6] {
        let at = |wide: f32, high: f32| {
            let half = point(px(wide / 2.), px(high / 2.));
            Bounds::new(point(x, y) - half, size(px(wide), px(high)))
        };
        let unit = px(1.);
        let row = Bounds::new(point(px(0.), y - px(9.)), size(px(WINDOW.0), px(30.)));
        [
            Thing::pointer(point(x, y), None, unit),
            Thing::pointer(point(x, y), Some(row), unit),
            Thing::pointer(point(x, y), Some(at(400., 200.)), unit),
            Thing::whole(at(90., 30.), unit),
            Thing::whole(at(24., 24.), unit),
            Thing {
                aim: point(x, y),
                area: at(0., 0.),
                hangs: false,
            },
        ]
    }

    /// Checks the box of `size` for `thing`, and says which edge its tip is
    /// on.
    fn check(thing: Thing, size: gpui::Size<Pixels>, m: Measures) -> Option<Edge> {
        let window = gpui::size(px(WINDOW.0), px(WINDOW.1));
        let (origin, edge) = place(thing, size, window, m);
        let Thing { aim, area, .. } = thing;
        let drawn = Bounds::new(origin, size);
        assert!(drawn.left() >= m.margin && drawn.top() >= m.margin);
        assert!(drawn.right() <= window.width - m.margin);
        assert!(drawn.bottom() <= window.height - m.margin);
        let near = m.least - m.lean;
        let Some(edge) = edge else {
            let inner =
                |room: Pixels, at: Pixels| at >= m.margin + near && at <= room - m.margin - near;
            let beside = |room: Pixels, from: Pixels, to: Pixels, long: Pixels| {
                let need = long + m.length + m.margin;
                from >= need || room - to >= need
            };
            let sides = beside(window.width, area.left(), area.right(), size.width)
                && inner(window.height, aim.y);
            let ends = beside(window.height, area.top(), area.bottom(), size.height)
                && inner(window.width, aim.x);
            assert!(!sides && !ends, "{thing:?} {size:?} has room for a tip");
            return None;
        };
        assert!(!drawn.intersects(&area), "{thing:?} {size:?} is covered");
        let end = tip_end(thing, edge);
        let (gap, along, length) = match edge {
            Edge::Left => (drawn.left() - end.x, end.y - drawn.top(), size.height),
            Edge::Right => (end.x - drawn.right(), end.y - drawn.top(), size.height),
            Edge::Top => (drawn.top() - end.y, end.x - drawn.left(), size.width),
            Edge::Bottom => (end.y - drawn.bottom(), end.x - drawn.left(), size.width),
        };
        assert!(
            (gap - m.length).abs() < px(0.01),
            "{thing:?} {size:?} {gap:?}"
        );
        assert!(along >= near && along <= length - near);
        Some(edge)
    }

    /// Wherever the thing is and however large the box, the box is whole
    /// inside the window; with a tip, it leaves the thing free and the tip
    /// ends at its edge, on the side that faces it; and it has no tip only
    /// where no side has room.
    #[test]
    fn a_box_stands_beside_its_place() {
        let m = measures();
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
            let size = size(px(wide), px(high));
            for x in steps(WINDOW.0) {
                for y in steps(WINDOW.1) {
                    for thing in things(x, y) {
                        let edge = check(thing, size, m);
                        if edge.is_some() && !seen.contains(&edge) {
                            seen.push(edge);
                        }
                    }
                }
            }
        }
        assert_eq!(seen.len(), 4, "every edge has its turn: {seen:?}");
    }

    /// In the middle of a window a box stands right of the pointer, as a menu
    /// does by habit; at the bars it hangs under or stands over it. For a tab
    /// it hangs, its tip at the tab's middle wherever the pointer is on it.
    #[test]
    fn the_usual_sides() {
        let window = size(px(1000.), px(700.));
        let menu = size(px(200.), px(300.));
        let edge = |x: f32, y: f32| {
            let thing = Thing::pointer(point(px(x), px(y)), None, px(1.));
            place(thing, menu, window, measures()).1
        };
        assert_eq!(edge(500., 300.), Some(Edge::Left));
        assert_eq!(edge(900., 300.), Some(Edge::Right));
        assert_eq!(edge(500., 17.), Some(Edge::Top));
        assert_eq!(edge(500., 690.), Some(Edge::Bottom));
        assert_eq!(edge(980., 17.), Some(Edge::Top), "the last button of a bar");
        assert_eq!(edge(3., 697.), None, "a corner reaches no edge");
        let tab = Bounds::new(point(px(300.), px(40.)), size(px(120.), px(32.)));
        let thing = Thing::whole(tab, px(1.));
        assert_eq!(place(thing, menu, window, measures()).1, Some(Edge::Top));
        assert_eq!(tip_end(thing, Edge::Top), point(px(360.), px(75.)));
    }

    /// On a row the tip aims at the row's middle and stays clear of the
    /// pointer; on a long message it stays at the pointer's height.
    #[test]
    fn a_row_s_menu_stands_at_its_middle() {
        let at = point(px(200.), px(104.));
        let row = |high: f32| Bounds::new(point(px(0.), px(100.)), size(px(600.), px(high)));
        let end = |high| tip_end(Thing::pointer(at, Some(row(high)), px(1.)), Edge::Left);
        assert_eq!(end(30.), point(px(214.), px(115.)));
        assert_eq!(end(400.), point(px(214.), px(104.)));
    }
}
