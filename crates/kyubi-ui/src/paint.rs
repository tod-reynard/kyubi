// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a frame paints, checked without knowing any view (family W of
//! `docs/bug-ledger.md`): the mark an overlay carries, and, under test,
//! two checks of a drawn frame that any view test can call.
//!
//! - **Stale frame.** The frame drawn after an input equals the frame a
//!   forced full redraw draws (`frame_is_current`). A state change that
//!   asks for no repaint, such as a hover style on an element GPUI keeps
//!   no state for (bug B3), leaves the two apart.
//! - **Paint order.** Nothing is painted over an element but its own
//!   descendants and true overlays (`crossings`). GPUI paints an
//!   element's border after its children, so a mark that overhangs its
//!   parent's edge, such as a counter on an avatar, is crossed by the
//!   parent's border unless that border is a layer of its own beneath the
//!   mark (bug B56).
//!
//! What the paint-order check can see: GPUI's test platform gives the
//! frame's quads (`Window::painted_quads`, gpui 0.3.0 with
//! `test-support`), each with its place in the drawing order, bounds and
//! content mask, and nothing that says which element painted it. Glyphs
//! and icons are sprites, which only `Window::rendered_scene` gives, under
//! gpui's `bench-support` feature; that feature brings `criterion`,
//! `bench_metrics` and `hdrhistogram`, two of them new to the lockfile, so
//! it is not used and text is not checked.
//!
//! So the check judges geometry: a border painted after a filled quad,
//! whose band crosses the fill's edge while the fill reaches outside the
//! border's own element, is a container's border over a descendant that
//! overhangs it. A fill painted after a fill is not judged, since siblings
//! overlap by design (a badge over an avatar), and GPUI never paints a
//! container's background after its children. A border of a true overlay
//! (the palette, a picker, a toolbar over a row) does cross what lies
//! under it, so each overlay carries [`overlay_mark`], whose bounds the
//! check reads, and a border inside an overlay is not judged against what
//! lies outside that overlay.

use std::cell::{Cell, RefCell};

use gpui::{Bounds, IntoElement, Pixels, Styled as _, canvas};

thread_local! {
    /// Whether overlays are noted: only while a test reads them.
    static NOTING: Cell<bool> = const { Cell::new(false) };
    /// The overlays painted while noting, since they were last taken.
    static OVERLAYS: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
}

/// An invisible layer over its parent, which must be positioned
/// (`relative` or `absolute`), that names the parent as an overlay for the
/// paint-order check. It paints nothing and takes no input; unless a test
/// reads the overlays, it notes nothing.
pub fn overlay_mark() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds: Bounds<Pixels>, (), _, _| note(bounds),
    )
    .absolute()
    .inset_0()
}

fn note(bounds: Bounds<Pixels>) {
    if NOTING.with(Cell::get) {
        OVERLAYS.with(|o| o.borrow_mut().push(bounds));
    }
}

#[cfg(test)]
pub(crate) use checks::*;

#[cfg(test)]
mod checks {
    use std::collections::HashMap;
    use std::fmt;

    use gpui::{Bounds, Pixels, Point, Quad, ScaledPixels, VisualTestContext};

    use super::{NOTING, OVERLAYS};

    /// The overlays painted since the last call, noting from now on.
    pub(crate) fn take_overlays() -> Vec<Bounds<Pixels>> {
        NOTING.with(|n| n.set(true));
        OVERLAYS.with(|o| std::mem::take(&mut *o.borrow_mut()))
    }

    /// Stops noting overlays, and forgets those noted.
    pub(crate) fn stop_noting() {
        NOTING.with(|n| n.set(false));
        OVERLAYS.with(|o| o.borrow_mut().clear());
    }

    /// How far, in scaled pixels, one rectangle may stand past another and
    /// still count as inside it: rounding in layout, not a crossing.
    const SLACK: f32 = 0.5;

    /// How far, in pixels, a fill must run along a border it crosses for
    /// the crossing to count: less is two edges meeting, a divider on a
    /// panel's edge or the strokes of a drawn outline, not a mark under a
    /// ring.
    const RUN: f32 = 2.;

    /// The widest border, in pixels, that an overlay has.
    const BORDER: f32 = 2.;

    /// An axis-aligned rectangle in scaled pixels.
    #[derive(Clone, Copy, PartialEq)]
    pub(crate) struct Rect {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    }

    impl fmt::Debug for Rect {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                f,
                "({:.1},{:.1})-({:.1},{:.1})",
                self.x0, self.y0, self.x1, self.y1
            )
        }
    }

    impl Rect {
        fn of(b: &Bounds<ScaledPixels>) -> Self {
            Self {
                x0: b.origin.x.as_f32(),
                y0: b.origin.y.as_f32(),
                x1: b.origin.x.as_f32() + b.size.width.as_f32(),
                y1: b.origin.y.as_f32() + b.size.height.as_f32(),
            }
        }

        fn of_pixels(b: &Bounds<Pixels>, scale: f32) -> Self {
            Self::of(&b.scale(scale))
        }

        fn meet(self, o: Self) -> Self {
            Self {
                x0: self.x0.max(o.x0),
                y0: self.y0.max(o.y0),
                x1: self.x1.min(o.x1),
                y1: self.y1.min(o.y1),
            }
        }

        /// Whether the rectangle covers less than [`SLACK`] either way.
        fn is_thin(self) -> bool {
            self.x1 - self.x0 < SLACK || self.y1 - self.y0 < SLACK
        }

        /// The rectangle grown by `d` on every side.
        fn grown(self, d: f32) -> Self {
            Self {
                x0: self.x0 - d,
                y0: self.y0 - d,
                x1: self.x1 + d,
                y1: self.y1 + d,
            }
        }

        /// The smallest rectangle that holds both.
        fn join(self, o: Self) -> Self {
            Self {
                x0: self.x0.min(o.x0),
                y0: self.y0.min(o.y0),
                x1: self.x1.max(o.x1),
                y1: self.y1.max(o.y1),
            }
        }

        fn within(self, o: Self) -> bool {
            self.x0 >= o.x0 - SLACK
                && self.y0 >= o.y0 - SLACK
                && self.x1 <= o.x1 + SLACK
                && self.y1 <= o.y1 + SLACK
        }
    }

    /// One border painted over a fill it crosses.
    #[derive(Debug)]
    pub(crate) struct Crossing {
        /// The fill's place among the frame's quads, and what it covers.
        pub(crate) under: (usize, Rect),
        /// The border's place, its element's bounds and the band that
        /// crosses the fill.
        pub(crate) over: (usize, Rect, Rect),
    }

    /// What a quad fills: its bounds within its content mask, when its
    /// background shows.
    fn fill(q: &Quad) -> Option<Rect> {
        if q.background.is_transparent() {
            return None;
        }
        let r = Rect::of(&q.bounds).meet(Rect::of(&q.content_mask.bounds));
        (!r.is_thin()).then_some(r)
    }

    /// The bands a quad's border paints, within its content mask, each
    /// with whether it runs across (top and bottom) rather than down.
    fn bands(q: &Quad) -> Vec<(Rect, bool)> {
        if q.border_color.is_transparent() {
            return Vec::new();
        }
        let b = Rect::of(&q.bounds);
        let w = &q.border_widths;
        let mask = Rect::of(&q.content_mask.bounds);
        [
            (
                Rect {
                    y1: b.y0 + w.top.as_f32(),
                    ..b
                },
                true,
            ),
            (
                Rect {
                    y0: b.y1 - w.bottom.as_f32(),
                    ..b
                },
                true,
            ),
            (
                Rect {
                    x1: b.x0 + w.left.as_f32(),
                    ..b
                },
                false,
            ),
            (
                Rect {
                    x0: b.x1 - w.right.as_f32(),
                    ..b
                },
                false,
            ),
        ]
        .into_iter()
        .map(|(band, across)| (band.meet(mask), across))
        .filter(|(band, _)| !band.is_thin())
        .collect()
    }

    /// Whether fill `f`, a strip of `whole` or all of it, lies under band
    /// `band` across the band's whole width and for at least [`RUN`] pixels
    /// (at `scale`) along it, and `whole` does not hold all of the band.
    fn covers(band: Rect, across: bool, f: Rect, whole: Rect, scale: f32) -> bool {
        let m = band.meet(f);
        if m.is_thin() || band.within(whole) {
            return false;
        }
        let (width, cover, run) = if across {
            (band.y1 - band.y0, m.y1 - m.y0, m.x1 - m.x0)
        } else {
            (band.x1 - band.x0, m.x1 - m.x0, m.y1 - m.y0)
        };
        cover >= width - SLACK && run >= RUN * scale
    }

    /// The widest of a quad's four borders.
    fn widest_border(q: &Quad) -> f32 {
        let w = &q.border_widths;
        [w.top, w.right, w.bottom, w.left]
            .map(ScaledPixels::as_f32)
            .into_iter()
            .fold(0., f32::max)
    }

    /// The place among `quads` of the first one drawn by the element marked
    /// by `overlay`: the first with its bounds, or, where it paints none
    /// itself, the first after everything drawn outside it before `until`,
    /// since an overlay is drawn after all it lies over.
    fn first_of(quads: &[Quad], overlay: Rect, until: usize, scale: f32) -> usize {
        // Its border reaches past the mark, and may be a quad of its own.
        let widest = overlay.grown(BORDER * scale);
        let within = |q: &Quad| Rect::of(&q.bounds).within(widest);
        let own = |q: &Quad| within(q) && overlay.within(Rect::of(&q.bounds));
        quads.iter().position(own).unwrap_or_else(|| {
            let mut before = quads.iter().take(until);
            before.rposition(|q| !within(q)).map_or(0, |last| last + 1)
        })
    }

    /// The borders of `quads`, in the order GPUI draws them, that cross a
    /// fill drawn before them while the fill reaches outside the border's
    /// own element: a container's border over a descendant that overhangs
    /// it (B56). The fill must lie under the band across its width and for
    /// [`RUN`] pixels along it, and show there: an opaque fill painted
    /// between them over the place hides it, as a dialog's background hides
    /// what lies under the dialog. A border inside one of `overlays` (in pixels, at `scale`)
    /// is not judged against a fill outside that overlay.
    pub(crate) fn crossings(
        quads: &[Quad],
        overlays: &[Bounds<Pixels>],
        scale: f32,
    ) -> Vec<Crossing> {
        let overlays: Vec<Rect> = overlays.iter().map(|o| Rect::of_pixels(o, scale)).collect();
        let fills: Vec<(usize, Rect)> = quads
            .iter()
            .enumerate()
            .filter_map(|(i, q)| fill(q).map(|f| (i, f)))
            .collect();
        // GPUI draws the fill of an element with a border or round corners
        // in strips, each clipped on its own: what they cover together.
        let whole = |i: usize| {
            let bounds = Rect::of(&quads[i].bounds);
            let strips = fills
                .iter()
                .filter(|(k, _)| Rect::of(&quads[*k].bounds) == bounds);
            strips.map(|(_, f)| *f).reduce(Rect::join)
        };
        // Fills nothing shows through, which hide what was painted before
        // them.
        let opaque: Vec<(usize, Rect)> = fills
            .iter()
            .copied()
            .filter(|(i, _)| {
                quads[*i]
                    .background
                    .as_solid()
                    .is_some_and(|c| c.is_opaque())
            })
            .collect();
        let mut found = Vec::new();
        for (j, q) in quads.iter().enumerate() {
            let bands = bands(q);
            if bands.is_empty() {
                continue;
            }
            let own = Rect::of(&q.bounds).meet(Rect::of(&q.content_mask.bounds));
            // A mark lies inside its overlay's border (`inset_0` places it
            // in the padding box), so the overlay's own border reaches past
            // the mark by its width.
            let reach = widest_border(q);
            // Each overlay the border is in, with the first quad of the
            // overlay's own element: a fill drawn before that is under the
            // overlay, however small a part of it shows.
            let inside: Vec<(Rect, usize)> = overlays
                .iter()
                .map(|o| (o.grown(reach), first_of(quads, *o, j, scale)))
                .filter(|(o, _)| own.within(*o))
                .collect();
            for &(i, f) in fills.iter().take_while(|(i, _)| *i < j) {
                // An element's own fill, which GPUI may draw in strips, each
                // clipped on its own, as it does the border.
                let same = Rect::of(&quads[i].bounds) == Rect::of(&q.bounds);
                if same
                    || f.within(own)
                    || inside.iter().any(|(o, first)| i < *first || !f.within(*o))
                {
                    continue;
                }
                for &(band, across) in &bands {
                    let hidden = || {
                        let at = band.meet(f);
                        opaque.iter().any(|&(k, o)| i < k && k < j && at.within(o))
                    };
                    // Looked for only where the strip alone is crossed.
                    let crossed = covers(band, across, f, f, scale)
                        && whole(i).is_none_or(|all| covers(band, across, f, all, scale));
                    if crossed && !hidden() {
                        found.push(Crossing {
                            under: (i, f),
                            over: (j, own, band),
                        });
                        break;
                    }
                }
            }
        }
        found
    }

    /// The window's last frame, quad by quad.
    pub(crate) fn frame(cx: &mut VisualTestContext) -> Vec<Quad> {
        cx.update(|window, _| window.painted_quads())
    }

    /// A quad in a form two frames can be compared by (`Quad` has no
    /// `PartialEq`).
    fn key(q: &Quad) -> String {
        format!("{q:?}")
    }

    /// A quad in brief, for a report: what it covers, its clip, its fill
    /// and its border.
    fn brief(q: &Quad) -> String {
        let w = &q.border_widths;
        format!(
            "{:?} clip {:?} fill {:?} border {:?} {}/{}/{}/{}",
            Rect::of(&q.bounds),
            Rect::of(&q.content_mask.bounds),
            q.background,
            q.border_color,
            w.top.as_f32(),
            w.right.as_f32(),
            w.bottom.as_f32(),
            w.left.as_f32(),
        )
    }

    /// The quads of `a` that `b` lacks, counted as a multiset.
    fn missing_from(a: &[Quad], b: &[Quad]) -> Vec<String> {
        let mut left: HashMap<String, usize> = HashMap::new();
        for q in b {
            *left.entry(key(q)).or_default() += 1;
        }
        a.iter()
            .filter(|q| match left.get_mut(&key(q)) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .map(brief)
            .collect()
    }

    /// Draws the window again with every view rendered afresh
    /// (`Window::refresh`, which bypasses view caches), and gives the new
    /// frame's quads, the overlays it painted and the scale factor.
    pub(crate) fn redraw(cx: &mut VisualTestContext) -> (Vec<Quad>, Vec<Bounds<Pixels>>, f32) {
        let _stale = take_overlays();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| {
            (
                window.painted_quads(),
                take_overlays(),
                window.scale_factor(),
            )
        })
    }

    /// Whether `at`, in scaled pixels, is on the fill of `quad` and whether
    /// it is on its border, round corners and all, inside what clips it.
    pub(crate) fn lies_on(quad: &Quad, at: Point<ScaledPixels>) -> (bool, bool) {
        if !quad.bounds.contains(&at) || !quad.content_mask.bounds.contains(&at) {
            return (false, false);
        }
        let (from, to) = (quad.bounds.origin, quad.bounds.bottom_right());
        let (line, round) = (&quad.border_widths, &quad.corner_radii);
        let (left, right) = ((at.x - from.x).0, (to.x - at.x).0);
        let (above, below) = ((at.y - from.y).0, (to.y - at.y).0);
        // The nearest corner decides, as in GPUI's shader.
        let (x, line_x) = if left < right {
            (left, line.left.0)
        } else {
            (right, line.right.0)
        };
        let (y, line_y) = if above < below {
            (above, line.top.0)
        } else {
            (below, line.bottom.0)
        };
        let radius = match (left < right, above < below) {
            (true, true) => round.top_left.0,
            (false, true) => round.top_right.0,
            (true, false) => round.bottom_left.0,
            (false, false) => round.bottom_right.0,
        };
        let inside = |x: f32, y: f32, across: f32, down: f32| {
            let corner = x < across && y < down;
            x >= 0. && y >= 0. && !(corner && (1. - x / across).hypot(1. - y / down) > 1.)
        };
        if !inside(x, y, radius, radius) {
            return (false, false);
        }
        let (within_x, within_y) = (x - line_x, y - line_y);
        let on_line = !inside(within_x, within_y, radius - line_x, radius - line_y);
        (true, on_line)
    }

    /// Whether the frame drawn now equals the frame a forced full redraw
    /// draws: the quads in only one of the two, if any.
    pub(crate) fn frame_is_current(cx: &mut VisualTestContext) -> Result<(), String> {
        let drawn = frame(cx);
        let _redrawn = redraw(cx);
        let fresh = frame(cx);
        if drawn.iter().map(key).eq(fresh.iter().map(key)) {
            return Ok(());
        }
        let only_drawn = missing_from(&drawn, &fresh);
        let only_fresh = missing_from(&fresh, &drawn);
        let list = |quads: &[String]| -> String {
            quads
                .iter()
                .take(20)
                .flat_map(|q| ["\n    ", q.as_str()])
                .collect()
        };
        Err(format!(
            "the frame drawn is not what a full redraw draws: {} quads against {}; \
             {} only in the frame drawn:{}\n  {} only in the redraw:{}",
            drawn.len(),
            fresh.len(),
            only_drawn.len(),
            list(&only_drawn),
            only_fresh.len(),
            list(&only_fresh),
        ))
    }

    /// The paint-order check on a fresh frame of the window, for any view
    /// test: the crossings found, described.
    pub(crate) fn paint_order(cx: &mut VisualTestContext) -> Result<(), String> {
        let (quads, overlays, scale) = redraw(cx);
        let found = crossings(&quads, &overlays, scale);
        if found.is_empty() {
            return Ok(());
        }
        let shown: Vec<String> = found
            .iter()
            .take(30)
            .map(|c| {
                format!(
                    "  border {} of element {:?} crosses fill {} {:?} in band {:?}",
                    c.over.0, c.over.1, c.under.0, c.under.1, c.over.2
                )
            })
            .collect();
        // Each quad named, in full, and the overlays noted, so that a
        // report says what crossed what without a second run.
        let mut named: Vec<usize> = found.iter().flat_map(|c| [c.under.0, c.over.0]).collect();
        named.sort_unstable();
        named.dedup();
        let quads_named: Vec<String> = named
            .iter()
            .take(12)
            .filter_map(|&i| quads.get(i).map(|q| format!("  quad {i}: {}", brief(q))))
            .collect();
        let marks: Vec<String> = overlays
            .iter()
            .map(|o| format!("  {:?}", Rect::of_pixels(o, scale)))
            .collect();
        Err(format!(
            "{} border(s) painted over a fill that overhangs their element:\n{}\n\
             the quads:\n{}\noverlays noted: {}\n{}",
            found.len(),
            shown.join("\n"),
            quads_named.join("\n"),
            marks.len(),
            marks.join("\n")
        ))
    }

    mod tests {
        use gpui::{
            Background, Bounds, ContentMask, Corners, Edges, Hsla, Quad, ScaledPixels, point, px,
            size,
        };

        use super::crossings;

        fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
            Bounds {
                origin: point(ScaledPixels(x), ScaledPixels(y)),
                size: size(ScaledPixels(w), ScaledPixels(h)),
            }
        }

        fn quad(bounds: Bounds<ScaledPixels>, fill: bool, border: f32) -> Quad {
            Quad {
                bounds,
                content_mask: ContentMask {
                    bounds: rect(0., 0., 1000., 1000.),
                },
                background: if fill {
                    gpui::solid_background(gpui::red())
                } else {
                    Background::default()
                },
                border_color: if border > 0. {
                    gpui::blue()
                } else {
                    Hsla::transparent_black()
                },
                border_widths: Edges::all(ScaledPixels(border)),
                corner_radii: Corners::default(),
                ..Quad::default()
            }
        }

        /// B56's shape: an avatar's ring, drawn as the avatar's border
        /// after a counter that overhangs the avatar's corner, crosses the
        /// counter; the ring as a layer of its own beneath the counter
        /// crosses nothing.
        #[test]
        fn a_ring_over_an_overhanging_counter_is_found() {
            let avatar = rect(100., 100., 40., 40.);
            let counter = rect(130., 90., 16., 16.);
            let wrong = [
                quad(avatar, true, 0.),
                quad(counter, true, 0.),
                quad(avatar, false, 3.),
            ];
            let found = crossings(&wrong, &[], 1.);
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!((found[0].under.0, found[0].over.0), (1, 2));

            let right = [
                quad(avatar, true, 0.),
                quad(avatar, false, 3.),
                quad(counter, true, 0.),
            ];
            assert!(crossings(&right, &[], 1.).is_empty());
        }

        /// A bordered field cut by the end of its list, within its bottom
        /// border: the strips of its fill and of its border are clipped
        /// apart, and are of one element all the same.
        #[test]
        fn a_border_cut_by_its_list_does_not_cross_its_own_fill() {
            let field = rect(100., 55., 600., 54.);
            let mut face = quad(field, true, 0.);
            face.content_mask.bounds = rect(110., 56., 580., 52.);
            let mut bottom = quad(field, false, 2.);
            bottom.content_mask.bounds = rect(100., 106., 600., 2.);
            assert!(crossings(&[face, bottom], &[], 2.).is_empty());
        }

        /// The outline of the chosen one of a row of choices, inside the
        /// row's round track, which is drawn in strips: it crosses none of
        /// them. One that reaches past the track crosses it all the same.
        #[test]
        fn an_outline_inside_a_fill_drawn_in_strips_is_no_crossing() {
            let track = rect(100., 100., 500., 65.);
            let strip = |mask| {
                let mut strip = quad(track, true, 0.);
                strip.content_mask.bounds = mask;
                strip
            };
            let strips = [
                strip(rect(110., 101., 480., 63.)),
                strip(rect(100., 100., 500., 1.)),
                strip(rect(100., 101., 10., 63.)),
                strip(rect(590., 101., 10., 63.)),
                strip(rect(100., 164., 500., 1.)),
            ];
            let with = |outline| {
                let mut quads = strips.to_vec();
                quads.push(quad(outline, false, 2.));
                crossings(&quads, &[], 2.)
            };
            let inside = with(rect(106., 106., 163., 53.));
            assert!(inside.is_empty(), "{inside:?}");
            assert!(!with(rect(60., 106., 163., 53.)).is_empty());
        }

        /// A bordered button inside a filled panel, and a frame's border
        /// over a child inside the frame, cross nothing.
        #[test]
        fn a_border_inside_a_fill_or_around_it_is_no_crossing() {
            let panel = rect(0., 0., 400., 300.);
            let button = rect(10., 10., 80., 20.);
            let row = rect(0., 40., 400., 30.);
            let quads = [
                quad(panel, true, 0.),
                quad(row, true, 0.),
                quad(button, true, 1.),
                quad(panel, false, 1.),
            ];
            assert!(crossings(&quads, &[], 1.).is_empty());
        }

        /// Edges that meet are no crossing: a divider whose border lies
        /// half on a panel's edge, and the strokes of an outline that
        /// overlap at its corners by less than [`super::RUN`].
        #[test]
        fn edges_that_meet_are_no_crossing() {
            let panel = rect(10., 12., 700., 48.);
            let divider = rect(0., 11., 720., 3.);
            let side = rect(800., 18., 2.6, 36.);
            let top = rect(800., 15., 38., 4.3);
            let mut line = quad(divider, false, 2.);
            line.border_widths = Edges {
                top: ScaledPixels(2.),
                ..Edges::default()
            };
            let quads = [
                quad(panel, true, 0.),
                quad(side, true, 0.),
                line,
                quad(top, false, 2.),
            ];
            assert!(
                crossings(&quads, &[], 2.).is_empty(),
                "{:?}",
                crossings(&quads, &[], 2.)
            );
        }

        /// A border inside a dialog over a mark that lies under the dialog
        /// crosses nothing: the dialog's opaque background, painted between
        /// them, hides the mark there.
        #[test]
        fn a_border_over_a_hidden_fill_is_no_crossing() {
            let chip = rect(100., 90., 50., 20.);
            let dialog = rect(0., 50., 400., 200.);
            let divider = rect(0., 95., 400., 3.);
            let quads = [
                quad(chip, true, 0.),
                quad(dialog, true, 0.),
                quad(divider, false, 2.),
            ];
            assert!(crossings(&quads, &[], 1.).is_empty());
            let unhidden = [quad(chip, true, 0.), quad(divider, false, 2.)];
            assert_eq!(crossings(&unhidden, &[], 1.).len(), 1);
        }

        /// An overlay's border over two panels crosses their fills, unless
        /// the overlay carries its mark; a border inside the overlay over a
        /// fill inside it is still judged.
        #[test]
        fn an_overlay_s_border_is_judged_only_inside_it() {
            let left = rect(0., 0., 200., 300.);
            let right = rect(200., 0., 200., 300.);
            let palette = rect(100., 20., 200., 100.);
            let quads = [
                quad(left, true, 0.),
                quad(right, true, 0.),
                quad(palette, true, 2.),
            ];
            assert_eq!(crossings(&quads, &[], 1.).len(), 2);
            // The mark lies inside the palette's border, as `inset_0` puts
            // it.
            let mark = Bounds {
                origin: point(px(102.), px(22.)),
                size: size(px(196.), px(96.)),
            };
            assert!(crossings(&quads, &[mark], 1.).is_empty());
            // GPUI may draw the border in strips, each clipped to one edge.
            let mut top = quad(palette, true, 2.);
            top.content_mask.bounds = rect(100., 20., 200., 3.2);
            let strips = [quad(left, true, 0.), quad(right, true, 0.), top];
            assert_eq!(crossings(&strips, &[], 1.).len(), 2);
            assert!(crossings(&strips, &[mark], 1.).is_empty());
            // A mark under the palette of which so little shows that it lies
            // inside the palette's edge is still under it.
            let mut face = quad(rect(150., 20., 52., 52.), true, 0.);
            face.content_mask.bounds = rect(150., 20., 52., 3.9);
            let under = [face, quad(palette, false, 0.), top];
            assert!(crossings(&under, &[mark], 1.).is_empty());
            let of_the_palette = [quad(palette, false, 0.), face, top];
            assert_eq!(crossings(&of_the_palette, &[mark], 1.).len(), 1);
            // The same under an overlay that paints nothing itself, as a
            // tooltip with a box inside it.
            let boxed = quad(rect(120., 40., 160., 60.), false, 2.);
            let beside = quad(rect(110., 30., 60., 60.), true, 0.);
            let tip = [beside, quad(left, true, 0.), boxed];
            assert!(crossings(&tip, &[mark], 1.).is_empty());
            let inside = [quad(left, true, 0.), beside, boxed];
            assert_eq!(crossings(&inside, &[mark], 1.).len(), 1);

            let badge = rect(290., 10., 20., 20.);
            let inner = rect(250., 20., 50., 50.);
            let wrong = [
                quad(palette, true, 0.),
                quad(badge, true, 0.),
                quad(inner, false, 2.),
            ];
            let outer = Bounds {
                origin: point(px(100.), px(0.)),
                size: size(px(250.), px(150.)),
            };
            assert_eq!(crossings(&wrong, &[outer], 1.).len(), 1);
        }
    }
}
