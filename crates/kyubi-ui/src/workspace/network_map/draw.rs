// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Draws the network map, one function for each kind of thing in it
//! ([plans/network-map.md](../../../../../docs/plans/network-map.md)).
//!
//! What keeps a frame of a large map short:
//!
//! - Each function draws inside one `Window::paint_layer`. Outside of a layer
//!   GPUI looks for every primitive's place among all others before it.
//! - Nodes and lines know each other by index, so nothing is looked up by ID
//!   for a line.
//! - Lines and people are sprites ([`ink`]), and of a map with more lines than
//!   `interface.network_map.max_lines` those are drawn that say most.
//! - What is out of view is left out before anything is made for it, and a
//!   label is only shaped where there is room for it.
//!
//! Geometry and painting live here under `EX-1`.

mod ink;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::Hsla;
use gpui::{
    App, BorderStyle, Bounds, Font, FontWeight, Path, PathBuilder, Pixels, Point, ShapedLine,
    SharedString, TextAlign, TextRun, WeakEntity, Window, fill, font, point, px, quad, size,
    transparent_black,
};
use kyubi_core::network_map::{GraphNode, LabelMode, NodeKind, NodeRef, SpaceEdgeKind};

use self::ink::Ink;
use super::NetworkMapUi;
use super::look::Look;
use super::regions::Nearest;
use super::sim::{
    Camera, Link, eval_quad_bezier, quad_arc_control, quad_bezier_tangent, room_core_metrics,
};
use crate::accounts::Reader;
use crate::emoji::faces::with_emoji;
use crate::picture::{Cut, paint_later};
use crate::theme::shape::Corner;
use crate::theme::{Tokens, fonts};
use crate::workspace::Workspace;

/// One ribbon with its arrowhead, as positively-wound filled polygons in one
/// path. For a few shapes only: what many long lines cost is told in [`ink`].
struct TriangleBatch {
    path: PathBuilder,
    contours: usize,
    half_width: f32,
}

impl TriangleBatch {
    fn new(width: f32) -> Self {
        Self {
            path: PathBuilder::fill(),
            contours: 0,
            half_width: (width * 0.5).max(0.25),
        }
    }

    fn polygon(&mut self, pts: &mut [Point<Pixels>]) {
        let n = pts.len();
        if n < 3 {
            return;
        }
        let mut area = 0.0_f32;
        for i in 0..n {
            let p = pts[i];
            let q = pts[(i + 1) % n];
            area += f32::from(p.x) * f32::from(q.y) - f32::from(q.x) * f32::from(p.y);
        }
        if !area.is_finite() || area.abs() < 1e-6 {
            return;
        }
        if area < 0.0 {
            pts.reverse();
        }
        self.path.add_polygon(pts, true);
        self.contours += 1;
    }

    fn segment(&mut self, ax: f32, ay: f32, bx: f32, by: f32) {
        let dx = bx - ax;
        let dy = by - ay;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 0.25 {
            return;
        }
        let nx = (-dy / len) * self.half_width;
        let ny = (dx / len) * self.half_width;
        let mut quad_pts = [
            point(px(ax + nx), px(ay + ny)),
            point(px(bx + nx), px(by + ny)),
            point(px(bx - nx), px(by - ny)),
            point(px(ax - nx), px(ay - ny)),
        ];
        self.polygon(&mut quad_pts);
    }

    fn triangle(&mut self, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>) {
        let mut tri = [a, b, c];
        self.polygon(&mut tri);
    }

    fn polyline(&mut self, pts: &[(f32, f32)]) {
        if pts.len() < 2 {
            return;
        }
        for pair in pts.windows(2) {
            self.segment(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    }

    fn build(self) -> Option<Path> {
        if self.contours == 0 {
            return None;
        }
        self.path.build().ok()
    }
}

type LabelRect = (f32, f32, f32, f32);

/// Uniform spatial grid for fast `O(1)` average label overlap checks before
/// invoking text shaping.
#[derive(Default)]
struct LabelGrid {
    cells: HashMap<(i32, i32), Vec<LabelRect>>,
}

impl LabelGrid {
    const CELL: f32 = 48.0;

    fn cell_range(rect: LabelRect) -> (i32, i32, i32, i32) {
        let inv = 1.0 / Self::CELL;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "screen coordinates are bounded to viewport pixels"
        )]
        let (x0, y0, x1, y1) = (
            (rect.0 * inv).floor() as i32,
            (rect.1 * inv).floor() as i32,
            (rect.2 * inv).floor() as i32,
            (rect.3 * inv).floor() as i32,
        );
        (x0, y0, x1, y1)
    }

    fn fits(&self, rect: (f32, f32, f32, f32)) -> bool {
        let (x0, y0, x1, y1) = Self::cell_range(rect);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let Some(bucket) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                if bucket.iter().any(|&(ax0, ay0, ax1, ay1)| {
                    rect.0 < ax1 && rect.2 > ax0 && rect.1 < ay1 && rect.3 > ay0
                }) {
                    return false;
                }
            }
        }
        true
    }

    fn insert(&mut self, rect: (f32, f32, f32, f32)) {
        let (x0, y0, x1, y1) = Self::cell_range(rect);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                self.cells.entry((cx, cy)).or_default().push(rect);
            }
        }
    }
}

struct DeferredText {
    line: ShapedLine,
    origin: Point<Pixels>,
    line_height: Pixels,
    pill: Option<(Bounds<Pixels>, Hsla)>,
}

/// A node that may get a label.
struct LabelCandidate {
    at: usize,
    r: f32,
    dimmed: bool,
    is_focus: bool,
    rank: u32,
}

fn seg_visible(ax: f32, ay: f32, bx: f32, by: f32, width: f32, height: f32) -> bool {
    let margin = 48.0;
    let min_x = ax.min(bx);
    let max_x = ax.max(bx);
    let min_y = ay.min(by);
    let max_y = ay.max(by);
    !(max_x < -margin || min_x > width + margin || max_y < -margin || min_y > height + margin)
}

/// Labels of the frame before, which win ties so that labels don't flicker.
pub(super) type ShownLabels = Rc<RefCell<HashSet<(u8, u64)>>>;

thread_local! {
    /// Whether this thread is drawing a layer.
    static IN_LAYER: Cell<bool> = const { Cell::new(false) };
}

/// Draws a layer over those before it. GPUI draws a layer that is begun
/// inside another one after all of that other one, whatever the order of the
/// calls (B1646), so a development build stops at one.
fn layer(window: &mut Window, draw: impl FnOnce(&mut Window)) {
    let inside = IN_LAYER.replace(true);
    debug_assert!(!inside, "a layer of the map inside another");
    window.paint_layer(draw);
    IN_LAYER.set(inside);
}

/// Draws the map into `bounds`.
pub(super) fn paint_map(
    workspace: &WeakEntity<Workspace>,
    shown_labels: &ShownLabels,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(workspace) = workspace.upgrade() else {
        return;
    };
    let (letters, labels) = {
        let ws = workspace.read(cx);
        ws.network_map.canvas_bounds.set(bounds);
        let frame = Frame::new(ws, bounds, window);
        layer(window, |window| frame.hulls(window));
        frame.memberships(window, cx);
        layer(window, |window| frame.between_people(window, cx));
        layer(window, |window| frame.hierarchy(window));
        layer(window, |window| frame.signals(window));
        let mut letters = Vec::new();
        // A rim is a sprite as a person is, so it needs a layer before theirs.
        layer(window, |window| frame.rims(window, cx));
        layer(window, |window| frame.people(&mut letters, window, cx));
        layer(window, |window| {
            frame.each(NodeKind::Room, |node| {
                frame.room(node, &mut letters, window, cx);
            });
        });
        layer(window, |window| {
            frame.each(NodeKind::Space, |node| {
                frame.space(node, &mut letters, window, cx);
            });
        });
        layer(window, |window| {
            frame.each(NodeKind::Account, |node| {
                frame.account(node, &mut letters, window, cx);
            });
        });
        layer(window, |window| frame.marks(window));
        (letters, frame.labels(shown_labels, window))
    };
    // Text is painted with the whole app in hand, so after the workspace was
    // read.
    for texts in [letters, labels] {
        layer(window, |window| {
            for text in texts {
                text.paint(window, cx);
            }
        });
    }
}

/// A node in view: its place among all nodes, its middle in the window, and
/// how it is drawn.
struct Seen<'a> {
    at: usize,
    node: &'a GraphNode,
    center: Point<Pixels>,
    /// Drawn radius.
    r: f32,
    colour: Hsla,
    /// Whether another node has the focus that this one isn't tied to.
    dimmed: bool,
    alpha: f32,
}

/// A node is drawn with its picture from this radius on, in pixels, and with a
/// letter from a little more.
const PICTURE_LEAST: f32 = 8.0;
const LETTER_LEAST: f32 = 11.0;

/// The side a picture is made at for a node that covers `side` device pixels:
/// one of a few, so that zooming doesn't make one for every step.
fn picture_side(side: u32) -> u32 {
    [24, 32, 48, 64, 96, 128]
        .into_iter()
        .find(|made| side <= *made)
        .unwrap_or(192)
}

/// What every part of a frame is drawn from.
struct Frame<'a> {
    ws: &'a Workspace,
    nm: &'a NetworkMapUi,
    t: &'a Tokens,
    ink: Ink,
    look: Look,
    family: SharedString,
    cam: Camera,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    /// Each node's colour.
    colours: Rc<[Hsla]>,
    /// Each node's middle on the canvas.
    spots: Vec<(f32, f32)>,
    /// The node the pointer is on, or else the selected one.
    focus: Option<usize>,
    /// With a focus, the nodes tied to it and itself.
    near: Vec<bool>,
}

impl<'a> Frame<'a> {
    fn new(ws: &'a Workspace, bounds: Bounds<Pixels>, window: &Window) -> Self {
        let nm = &ws.network_map;
        let cam = nm.camera;
        let focus = nm.focus().and_then(|node| nm.sim.index_of(node));
        let mut frame = Self {
            ws,
            nm,
            t: &ws.tokens,
            ink: Ink::new(window),
            look: nm.look,
            family: fonts::interface(),
            cam,
            left: f32::from(bounds.origin.x),
            top: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width).max(1.0),
            height: f32::from(bounds.size.height).max(1.0),
            colours: ws.network_node_colours(),
            spots: nm
                .sim
                .nodes
                .iter()
                .map(|node| cam.world_to_screen(node.x, node.y))
                .collect(),
            focus,
            near: Vec::new(),
        };
        if let Some(focus) = focus {
            frame.near = vec![false; frame.spots.len()];
            frame.near[focus] = true;
            for (source, target) in nm.sim.ties() {
                if source == focus || target == focus {
                    frame.near[source] = true;
                    frame.near[target] = true;
                }
            }
        }
        frame
    }

    fn on_canvas(&self, x: f32, y: f32) -> (f32, f32) {
        self.cam.world_to_screen(x, y)
    }

    /// A place on the canvas as one in the window.
    fn at(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        point(px(self.left + x), px(self.top + y))
    }

    /// A node's place and radius in the world.
    fn place(&self, node: NodeRef) -> Option<(f32, f32, f32)> {
        let node = self.nm.sim.nodes.get(self.nm.sim.index_of(node)?)?;
        Some((node.x, node.y, node.radius))
    }

    fn key(&self, at: usize) -> NodeRef {
        self.nm.sim.nodes[at].key
    }

    fn radius(&self, at: usize, kind: NodeKind) -> f32 {
        let least = if kind == NodeKind::Person { 2.5 } else { 3.5 };
        (self.nm.sim.nodes[at].radius * self.cam.zoom).max(least)
    }

    /// Calls `draw` for each node of `kind` that is in view.
    fn each(&self, kind: NodeKind, mut draw: impl FnMut(&Seen<'a>)) {
        // The layout's nodes are the graph's, in its order.
        for (at, (node, &(x, y))) in self.nm.graph.nodes.iter().zip(&self.spots).enumerate() {
            if node.kind != kind {
                continue;
            }
            let r = self.radius(at, kind);
            let pad = r + 18.0;
            if x + pad < 0.0 || x - pad > self.width || y + pad < 0.0 || y - pad > self.height {
                continue;
            }
            let dimmed = self.focus.is_some() && !self.near[at];
            draw(&Seen {
                at,
                node,
                center: self.at((x, y)),
                r,
                colour: self.colour(at),
                dimmed,
                alpha: if dimmed { self.t.fade(0.28) } else { 1.0 },
            });
        }
    }

    fn colour(&self, at: usize) -> Hsla {
        self.colours.get(at).copied().unwrap_or(self.t.text)
    }

    /// What a room, space or account lies on, as faint as the theme lets it.
    fn raised(&self, alpha: f32) -> Hsla {
        let t = self.t;
        t.surface_raised.opacity(t.fade(alpha))
    }

    fn colour_of(&self, node: NodeRef) -> Hsla {
        self.nm
            .sim
            .index_of(node)
            .map_or(self.t.text, |at| self.colour(at))
    }

    /// The outlines of spaces around what is in them.
    fn hulls(&self, window: &mut Window) {
        if !self.nm.show_hulls {
            return;
        }
        let nodes = &self.nm.sim.nodes;
        let mut places = Vec::new();
        // Where each node lies in `places`, which hold only rooms and spaces.
        let mut slots = vec![usize::MAX; nodes.len()];
        for (slot, node) in slots.iter_mut().zip(nodes) {
            if matches!(node.key.kind, NodeKind::Room | NodeKind::Space) {
                *slot = places.len();
                places.push((node.x, node.y, node.radius));
            }
        }
        let nearest = Nearest::of(&places, (5.0 / self.nm.camera.zoom).clamp(7.0, 15.0));
        let mut inside = vec![false; places.len()];
        for (space_id, members) in &self.nm.outlines {
            inside.fill(false);
            for member in members {
                let slot = self.nm.sim.index_of(*member);
                let slot = slot.and_then(|at| slots.get(at));
                if let Some(inside) = slot.and_then(|slot| inside.get_mut(*slot)) {
                    *inside = true;
                }
            }
            let rings: Vec<Vec<Point<Pixels>>> = nearest
                .region(&inside)
                .iter()
                .map(|ring| ring.iter().map(|&(x, y)| self.at(self.on_canvas(x, y))))
                .map(Iterator::collect)
                .collect();
            let nr = NodeRef {
                kind: NodeKind::Space,
                id: *space_id,
            };
            // Its own also where the nodes show their type: what tells two
            // outlines apart is their colour.
            let hue = self.t.hashed(self.ws.node_colour_seed(nr));
            let highlighted = self.nm.focus() == Some(nr);
            let mut fill_path = PathBuilder::fill();
            for ring in &rings {
                fill_path.add_polygon(ring, true);
            }
            if let Ok(path) = fill_path.build() {
                let alpha = if self.t.high_contrast {
                    0.09
                } else if highlighted {
                    0.12
                } else {
                    0.055
                };
                window.paint_path(path, hue.opacity(alpha));
            }
            let mut stroke = PathBuilder::stroke(px(if highlighted { 1.4 } else { 1.0 }));
            for ring in &rings {
                stroke.add_polygon(ring, true);
            }
            if let Ok(path) = stroke.build() {
                let alpha = if self.t.high_contrast {
                    0.75
                } else if highlighted {
                    0.45
                } else {
                    0.22
                };
                window.paint_path(path, hue.opacity(alpha));
            }
        }
    }

    /// Lines between people or accounts and their rooms. Those of the node in
    /// focus are drawn above the others, in the person's colour.
    fn memberships(&self, window: &mut Window, cx: &App) {
        let links = self.nm.sim.memberships();
        let focused = |link: &Link| {
            self.focus
                .is_some_and(|focus| link.source as usize == focus || link.target as usize == focus)
        };
        let ends = |link: &Link| {
            let (a, b) = (
                self.spots[link.source as usize],
                self.spots[link.target as usize],
            );
            seg_visible(a.0, a.1, b.0, b.1, self.width, self.height)
                .then(|| (self.at(a), self.at(b)))
        };
        let alpha = if self.focus.is_some() {
            0.08
        } else if self.t.high_contrast {
            0.45
        } else {
            0.24
        };
        let colour = self.t.divider.opacity(alpha);
        let width = if self.focus.is_some() { 0.85 } else { 0.95 };
        layer(window, |window| {
            let lines = links.iter().filter(|link| !focused(link)).filter_map(ends);
            for (from, to) in lines.take(self.nm.max_lines) {
                self.ink.line(from, to, width, colour, window, cx);
            }
        });
        if self.focus.is_none() {
            return;
        }
        let alpha = if self.t.high_contrast { 0.95 } else { 0.68 };
        layer(window, |window| {
            for link in links.iter().filter(|link| focused(link)) {
                if let Some((from, to)) = ends(link) {
                    let colour = self.colour(link.source as usize).opacity(alpha);
                    self.ink.line(from, to, 1.55, colour, window, cx);
                }
            }
        });
    }

    /// Lines between two people, wider for more messages.
    fn between_people(&self, window: &mut Window, cx: &App) {
        for line in &self.nm.lines_between {
            let [Some(from), Some(to)] = line.ends.map(|end| self.nm.sim.index_of(end)) else {
                continue;
            };
            let (a, b) = (self.spots[from], self.spots[to]);
            if !seg_visible(a.0, a.1, b.0, b.1, self.width, self.height) {
                continue;
            }
            let focused = self.focus.is_some_and(|focus| focus == from || focus == to);
            let alpha = match (focused, self.focus.is_some(), self.t.high_contrast) {
                (true, _, true) => 1.0,
                (true, _, false) => 0.85,
                (false, true, _) => 0.14,
                (false, false, true) => 0.8,
                (false, false, false) => 0.5,
            };
            // What they say among others is fainter than a chat of their own.
            let alpha = if line.chat { alpha } else { alpha * 0.6 };
            // Ten times as many messages are half a pixel more.
            #[expect(clippy::cast_precision_loss, reason = "a line's width")]
            let width = 1.2 + 0.5 * (line.weight as f32).max(1.0).log10().min(4.0);
            let ink = self.t.text_muted;
            let colour = ink.opacity(alpha);
            self.ink
                .line(self.at(a), self.at(b), width, colour, window, cx);
        }
    }

    /// Arcs from spaces to what is in them, dashed where only the space says
    /// so.
    fn hierarchy(&self, window: &mut Window) {
        if !self.nm.show_hierarchy {
            return;
        }
        let mut curve_pts: Vec<(f32, f32)> = Vec::with_capacity(16);
        for e in &self.nm.graph.space_edges {
            let from = NodeRef {
                kind: NodeKind::Space,
                id: e.parent,
            };
            let to = NodeRef {
                kind: self.nm.room_kind(e.child),
                id: e.child,
            };
            let (Some((x0, y0, _)), Some((x1, y1, r1))) = (self.place(from), self.place(to)) else {
                continue;
            };
            let (sx0, sy0) = self.on_canvas(x0, y0);
            let (sx1, sy1) = self.on_canvas(x1, y1);
            if !seg_visible(sx0, sy0, sx1, sy1, self.width, self.height) {
                continue;
            }
            let canonical = e.kind == SpaceEdgeKind::Canonical;
            let highlighted = self.nm.focus().is_some_and(|f| f == from || f == to);
            let ctrl = quad_arc_control(x0, y0, x1, y1, e.has_opposite);
            let dist = (x1 - x0).hypot(y1 - y0).max(1.0);
            let stop_t = (1.0 - (r1 + 5.0) / dist).clamp(0.45, 0.95);
            let tip = eval_quad_bezier((x0, y0), ctrl, (x1, y1), stop_t);
            let tan = quad_bezier_tangent((x0, y0), ctrl, (x1, y1), stop_t);

            let width_px = if canonical {
                if highlighted { 2.2 } else { 1.55 }
            } else if highlighted {
                1.65
            } else {
                1.15
            };
            let alpha = if highlighted {
                if self.t.high_contrast { 1.0 } else { 0.92 }
            } else if self.focus.is_some() {
                if canonical { 0.18 } else { 0.11 }
            } else if self.t.high_contrast {
                if canonical { 0.9 } else { 0.65 }
            } else if canonical {
                0.62
            } else {
                0.38
            };
            let col = self.colour_of(from).opacity(alpha);

            let mut batch = TriangleBatch::new(width_px);
            let screen_len = (sx1 - sx0).hypot(sy1 - sy0);
            // A dashed line has a dash for every other step, so its steps are
            // as short as a dash.
            let (step_len, most) = if canonical { (18.0, 20) } else { (6.0, 120) };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "screen_len is no less than 0, and the steps are bounded"
            )]
            let steps = ((screen_len / step_len).ceil() as usize).clamp(6, most);
            curve_pts.clear();
            for step in 0..=steps {
                #[expect(clippy::cast_precision_loss, reason = "step and steps are <= 120")]
                let frac = (step as f32) / (steps as f32) * stop_t;
                let (wx, wy) = eval_quad_bezier((x0, y0), ctrl, (x1, y1), frac);
                let (sx, sy) = self.on_canvas(wx, wy);
                curve_pts.push((self.left + sx, self.top + sy));
            }
            if canonical {
                batch.polyline(&curve_pts);
            } else {
                // Dashed non-canonical space listing: alternating segments.
                for (idx, pair) in curve_pts.windows(2).enumerate() {
                    if idx % 2 == 0 {
                        batch.segment(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
                    }
                }
            }

            // Arrowhead triangle pointing along `tan` at `tip`.
            let (tip_sx, tip_sy) = self.on_canvas(tip.0, tip.1);
            let arrow_len = if canonical { 7.5 } else { 6.0 };
            let arrow_half = if canonical { 3.6 } else { 2.8 };
            let bx = self.left + tip_sx - tan.0 * arrow_len;
            let by = self.top + tip_sy - tan.1 * arrow_len;
            let px_off = -tan.1 * arrow_half;
            let py_off = tan.0 * arrow_half;
            batch.triangle(
                point(px(self.left + tip_sx), px(self.top + tip_sy)),
                point(px(bx + px_off), px(by + py_off)),
                point(px(bx - px_off), px(by - py_off)),
            );
            if let Some(path) = batch.build() {
                window.paint_path(path, col);
            }
        }
    }

    /// Messages on their way to a room, and the rings where they arrived.
    fn signals(&self, window: &mut Window) {
        if self.nm.reduced_motion {
            return;
        }
        for pulse in &self.nm.pulses {
            let (Some((x0, y0, _)), Some((x1, y1, _))) =
                (self.place(pulse.from), self.place(pulse.to))
            else {
                continue;
            };
            let tail_t = (pulse.t - 0.18).max(0.0);
            let hx = x0 + (x1 - x0) * pulse.t;
            let hy = y0 + (y1 - y0) * pulse.t;
            let tx = x0 + (x1 - x0) * tail_t;
            let ty = y0 + (y1 - y0) * tail_t;
            let (hsx, hsy) = self.on_canvas(hx, hy);
            let (tsx, tsy) = self.on_canvas(tx, ty);
            if !seg_visible(tsx, tsy, hsx, hsy, self.width, self.height) {
                continue;
            }
            let col = self.t.hashed(pulse.colour_seed);
            let mut streak = TriangleBatch::new(2.4);
            streak.segment(
                self.left + tsx,
                self.top + tsy,
                self.left + hsx,
                self.top + hsy,
            );
            if let Some(path) = streak.build() {
                window.paint_path(path, col.opacity(0.65));
            }
            let r = (3.4 * self.cam.zoom).clamp(2.4, 5.5);
            let dot = Bounds::new(
                point(px(self.left + hsx - r), px(self.top + hsy - r)),
                size(px(r * 2.0), px(r * 2.0)),
            );
            window.paint_quad(fill(dot, col).corner_radii(px(r)));
        }
        for ripple in &self.nm.ripples {
            let Some((wx, wy, base_r)) = self.place(ripple.room) else {
                continue;
            };
            let (sx, sy) = self.on_canvas(wx, wy);
            let expand = (base_r + ripple.age * 16.0) * self.cam.zoom;
            if sx + expand < -10.0
                || sx - expand > self.width + 10.0
                || sy + expand < -10.0
                || sy - expand > self.height + 10.0
            {
                continue;
            }
            let alpha = (1.0 - ripple.age).clamp(0.0, 1.0) * 0.65;
            let col = self.t.hashed(ripple.colour_seed);
            let box_bounds = Bounds::new(
                point(px(self.left + sx - expand), px(self.top + sy - expand)),
                size(px(expand * 2.0), px(expand * 2.0)),
            );
            let corner = (expand * 0.34).clamp(3.0, 12.0);
            window.paint_quad(quad(
                box_bounds,
                px(corner),
                transparent_black(),
                px(1.5),
                col.opacity(alpha),
                BorderStyle::Solid,
            ));
        }
    }

    /// A box `r` around `center`, with corners of `corner` unless every node is
    /// a circle.
    fn tile(&self, center: Point<Pixels>, r: f32, corner: f32) -> (Bounds<Pixels>, Pixels) {
        let bounds = Bounds::new(
            point(center.x - px(r), center.y - px(r)),
            size(px(r * 2.0), px(r * 2.0)),
        );
        (bounds, px(if self.look.circles { r } else { corner }))
    }

    /// The node's picture, `r` around its middle, cut to `cut`. Says whether
    /// there is one to draw.
    fn picture(&self, seen: &Seen<'_>, r: f32, cut: Cut, window: &mut Window, cx: &App) -> bool {
        // One that stands back is drawn without, as a picture can't be faded.
        if !self.look.pictures || seen.r < PICTURE_LEAST || seen.dimmed {
            return false;
        }
        let Some(picture) = self.ws.node_picture(self.key(seen.at)) else {
            return false;
        };
        let bounds = Bounds::new(
            point(seen.center.x - px(r), seen.center.y - px(r)),
            size(px(r * 2.0), px(r * 2.0)),
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a node's side in device pixels"
        )]
        let side = picture_side((r * 2.0 * window.scale_factor()).ceil() as u32);
        paint_later(&picture, (side, side), cut, bounds, window, cx);
        true
    }

    /// The first letter of the node's name over its middle.
    fn letter(
        &self,
        seen: &Seen<'_>,
        size: f32,
        weight: FontWeight,
        ink: Hsla,
        window: &Window,
    ) -> Option<DeferredText> {
        let label = self.ws.node_label_for(self.key(seen.at), Reader::Eye);
        let mono = first_monogram(&label);
        (!mono.is_empty()).then(|| {
            shape_centered_text(&mono, seen.center, size, weight, ink, &self.family, window)
        })
    }

    /// What keeps a person apart from the lines behind them, where there is
    /// room for it.
    fn rims(&self, window: &mut Window, cx: &App) {
        self.each(NodeKind::Person, |seen| {
            if seen.r >= 4.0 {
                let rim = self.t.surface.opacity(seen.alpha);
                self.ink.dot(seen.center, seen.r, rim, window, cx);
            }
        });
    }

    fn people(&self, texts: &mut Vec<DeferredText>, window: &mut Window, cx: &App) {
        self.each(NodeKind::Person, |seen| {
            let colour = seen
                .colour
                .opacity(if seen.dimmed { seen.alpha * 0.7 } else { 0.85 });
            let r = if seen.r >= 4.0 { seen.r - 1.0 } else { seen.r };
            self.ink.dot(seen.center, r, colour, window, cx);
            if self.picture(seen, r - 1.0, Cut::Round, window, cx) || !self.look.pictures {
                return;
            }
            if seen.r >= LETTER_LEAST {
                let paper = self.t.background;
                let ink = paper.opacity(seen.alpha);
                let size = (seen.r * 0.95).clamp(9.0, 22.0);
                texts.extend(self.letter(seen, size, FontWeight::BOLD, ink, window));
            }
        });
    }

    fn room(&self, seen: &Seen<'_>, texts: &mut Vec<DeferredText>, window: &mut Window, cx: &App) {
        let &Seen {
            node: gn,
            center,
            r,
            colour,
            dimmed,
            alpha,
            ..
        } = seen;
        let (core_ratio, glow) = room_core_metrics(gn, self.nm.size_mode);
        let flash = self.nm.room_flash.get(&gn.id).copied().unwrap_or(0.0);
        let corner = (r * 0.32).clamp(3.0, 9.0);
        let total_glow = (glow + flash * 0.45).clamp(0.0, 1.2);
        if total_glow > 0.08 && !self.t.high_contrast && !dimmed {
            let halo_r = r + 3.5 + total_glow * 5.0 * self.cam.zoom.clamp(0.6, 1.4);
            let (halo, round) = self.tile(center, halo_r, corner + 4.0);
            window.paint_quad(
                fill(halo, colour.opacity((total_glow * 0.18).min(0.26))).corner_radii(round),
            );
        }
        let (outer, round) = self.tile(center, r, corner);
        let border_w = (1.2 + glow * 1.1).clamp(1.2, 2.5);
        let border_col = colour.opacity(alpha * (0.68 + glow * 0.32).min(1.0));
        window.paint_quad(quad(
            outer,
            round,
            self.raised(alpha),
            px(border_w),
            border_col,
            BorderStyle::Solid,
        ));
        let core_r = (r * core_ratio).clamp(2.0, (r - 2.0).max(2.0));
        let (inner, round) = self.tile(center, core_r, (corner * core_ratio).max(2.0));
        let core_alpha = if self.t.high_contrast {
            (0.4 + glow * 0.55 + flash * 0.25).min(1.0)
        } else {
            (0.24 + glow * 0.56 + flash * 0.3).min(0.95)
        } * alpha;
        window.paint_quad(fill(inner, colour.opacity(core_alpha)).corner_radii(round));
        let cut = if self.look.circles {
            Cut::Round
        } else {
            Cut::Rounded(Corner::Small((corner - border_w).max(2.0)))
        };
        let pictured = self.picture(seen, r - border_w - 0.8, cut, window, cx);
        if !pictured && self.look.pictures && r >= LETTER_LEAST {
            let ink = self.t.text.opacity(alpha);
            let size = (r * 0.8).clamp(9.0, 22.0);
            texts.extend(self.letter(seen, size, FontWeight::SEMIBOLD, ink, window));
        }
        if gn.seen_by.len() > 1 {
            let pip_r = (3.0 * self.cam.zoom).clamp(2.4, 4.5);
            let pip = Bounds::new(
                point(
                    center.x + px(r - pip_r * 1.2),
                    center.y - px(r + pip_r * 0.3),
                ),
                size(px(pip_r * 2.0), px(pip_r * 2.0)),
            );
            window.paint_quad(quad(
                pip,
                px(pip_r),
                self.t.link.opacity(alpha),
                px(1.2),
                self.t.surface,
                BorderStyle::Solid,
            ));
        }
    }

    fn space(&self, seen: &Seen<'_>, texts: &mut Vec<DeferredText>, window: &mut Window, cx: &App) {
        let &Seen {
            r, colour, alpha, ..
        } = seen;
        if self.look.circles {
            self.ringed(seen, window);
        } else {
            self.hexagon(seen, window);
        }
        let pictured = self.picture(seen, r * 0.74, Cut::Round, window, cx);
        if !pictured && r >= 10.0 {
            let size = (r * 0.72).clamp(9.0, 18.0);
            let ink = colour.opacity(alpha);
            texts.extend(self.letter(seen, size, FontWeight::SEMIBOLD, ink, window));
        }
    }

    /// A space among circles: a circle in a circle.
    fn ringed(&self, seen: &Seen<'_>, window: &mut Window) {
        let &Seen {
            center,
            r,
            colour,
            alpha,
            ..
        } = seen;
        let tint = if self.t.high_contrast { 0.28 } else { 0.16 };
        let ground = self.raised(alpha);
        for (r, back, width, edge) in [
            (r, ground, 1.9, colour.opacity(alpha)),
            (
                (r * 0.74).max(3.0),
                colour.opacity(tint * alpha),
                1.0,
                colour.opacity(0.55 * alpha),
            ),
        ] {
            let (bounds, round) = self.tile(center, r, r);
            window.paint_quad(quad(
                bounds,
                round,
                back,
                px(width),
                edge,
                BorderStyle::Solid,
            ));
        }
    }

    fn hexagon(&self, seen: &Seen<'_>, window: &mut Window) {
        let &Seen {
            center,
            r,
            colour,
            alpha,
            ..
        } = seen;
        let outer_pts = hex_points(center, r);
        let mut hex_fill = PathBuilder::fill();
        hex_fill.add_polygon(&outer_pts, true);
        if let Ok(path) = hex_fill.build() {
            window.paint_path(path, self.raised(alpha));
        }
        let mut hex_tint = PathBuilder::fill();
        hex_tint.add_polygon(&outer_pts, true);
        if let Ok(path) = hex_tint.build() {
            let tint_a = if self.t.high_contrast { 0.28 } else { 0.16 };
            window.paint_path(path, colour.opacity(tint_a * alpha));
        }
        let mut outer_stroke = PathBuilder::stroke(px(1.9));
        outer_stroke.add_polygon(&outer_pts, true);
        if let Ok(path) = outer_stroke.build() {
            window.paint_path(path, colour.opacity(alpha));
        }
        let inner_pts = hex_points(center, (r * 0.74).max(3.0));
        let mut inner_stroke = PathBuilder::stroke(px(1.0));
        inner_stroke.add_polygon(&inner_pts, true);
        if let Ok(path) = inner_stroke.build() {
            window.paint_path(path, colour.opacity(0.55 * alpha));
        }
    }

    fn account(
        &self,
        seen: &Seen<'_>,
        texts: &mut Vec<DeferredText>,
        window: &mut Window,
        cx: &App,
    ) {
        let &Seen {
            node: gn,
            center,
            r,
            colour,
            alpha,
            ..
        } = seen;
        let paused = self.nm.account_meta.get(&gn.id).is_some_and(|m| m.paused);
        let corner = (r * 0.36).clamp(3.0, 7.0);
        let (outer, round) = self.tile(center, r, corner);
        let border_style = if paused {
            BorderStyle::Dashed
        } else {
            BorderStyle::Solid
        };
        window.paint_quad(quad(
            outer,
            round,
            self.raised(alpha),
            px(1.9),
            colour.opacity(alpha),
            border_style,
        ));
        let inner_r = (r - 3.5).max(2.0);
        let inner_corner = (corner - 1.5).max(2.0);
        let (inner, round) = self.tile(center, inner_r, inner_corner);
        window.paint_quad(fill(inner, colour.opacity(0.24 * alpha)).corner_radii(round));
        let cut = if self.look.circles {
            Cut::Round
        } else {
            Cut::Rounded(Corner::Small(inner_corner))
        };
        let pictured = self.picture(seen, inner_r, cut, window, cx);
        if !pictured && r >= 9.0 {
            let size = (r * 0.76).clamp(9.0, 18.0);
            let ink = self.t.text.opacity(alpha);
            texts.extend(self.letter(seen, size, FontWeight::BOLD, ink, window));
        }
    }

    /// Rings around the selected node and the one under the pointer, and a
    /// dot at each pinned one.
    fn marks(&self, window: &mut Window) {
        for (at, node) in self.nm.sim.nodes.iter().enumerate() {
            let is_selected = self.nm.selected == Some(node.key);
            let is_hovered = self.nm.hovered == Some(node.key);
            let pinned = node.pin.is_some();
            if !(is_selected || is_hovered || pinned) {
                continue;
            }
            let center = self.at(self.spots[at]);
            let r = self.radius(at, node.key.kind);
            // Selection / hover focus ring.
            if is_selected || is_hovered {
                let ring_r = r + 3.5;
                let ring_col = if is_selected {
                    self.t.focus_ring
                } else {
                    self.t.text.opacity(0.65)
                };
                let ring_w = if is_selected { 2.0 } else { 1.3 };
                if node.key.kind == NodeKind::Space && !self.look.circles {
                    let pts = hex_points(center, ring_r);
                    let mut ring = PathBuilder::stroke(px(ring_w));
                    ring.add_polygon(&pts, true);
                    if let Ok(path) = ring.build() {
                        window.paint_path(path, ring_col);
                    }
                } else {
                    let rb = Bounds::new(
                        point(center.x - px(ring_r), center.y - px(ring_r)),
                        size(px(ring_r * 2.0), px(ring_r * 2.0)),
                    );
                    let corner = if node.key.kind == NodeKind::Person || self.look.circles {
                        ring_r
                    } else {
                        (ring_r * 0.34).clamp(4.0, 11.0)
                    };
                    window.paint_quad(quad(
                        rb,
                        px(corner),
                        transparent_black(),
                        px(ring_w),
                        ring_col,
                        BorderStyle::Solid,
                    ));
                }
            }

            // Pin marker dot at top-left if manually pinned.
            if pinned {
                let pin_r = 3.0;
                let pb = Bounds::new(
                    point(center.x - px(r + 1.0), center.y - px(r + 1.0)),
                    size(px(pin_r * 2.0), px(pin_r * 2.0)),
                );
                window.paint_quad(quad(
                    pb,
                    px(pin_r),
                    self.t.accent,
                    px(1.0),
                    self.t.surface,
                    BorderStyle::Solid,
                ));
            }
        }
    }

    /// Chooses the labels there is room for, the most telling first, and
    /// shapes them.
    fn labels(&self, shown_labels: &ShownLabels, window: &Window) -> Vec<DeferredText> {
        let mut candidates = Vec::new();
        let mut texts = Vec::new();
        if self.nm.labels != LabelMode::None {
            for kind in [
                NodeKind::Account,
                NodeKind::Space,
                NodeKind::Room,
                NodeKind::Person,
            ] {
                self.each(kind, |seen| candidates.extend(self.label_candidate(seen)));
            }
        }
        if candidates.is_empty() {
            shown_labels.borrow_mut().clear();
        } else {
            let prev = shown_labels.borrow();
            candidates.sort_by(|a, b| {
                b.is_focus
                    .cmp(&a.is_focus)
                    .then_with(|| b.rank.cmp(&a.rank))
                    .then_with(|| {
                        let a_prev = prev.contains(&ref_pair(self.key(a.at)));
                        let b_prev = prev.contains(&ref_pair(self.key(b.at)));
                        b_prev.cmp(&a_prev)
                    })
                    .then_with(|| ref_pair(self.key(a.at)).cmp(&ref_pair(self.key(b.at))))
            });
            drop(prev);

            let mut placed = LabelGrid::default();
            let mut next_shown = HashSet::with_capacity(candidates.len().min(128));
            for cand in candidates {
                let key = self.key(cand.at);
                let (sx, sy) = self.spots[cand.at];
                let label = self.ws.node_label_for(key, Reader::Eye);
                if label.is_empty() {
                    continue;
                }
                let text_str = truncate_label(&label, 24);
                let font_size_f = match key.kind {
                    NodeKind::Space | NodeKind::Account => 11.5,
                    NodeKind::Room => 10.5,
                    NodeKind::Person => 9.5,
                };
                let lh = font_size_f + 4.0;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "truncated label length is <= 25 chars"
                )]
                let est_w = (text_str.chars().count() as f32) * font_size_f * 0.56;
                let est_lx = sx - est_w * 0.5;
                let ly = sy + cand.r + 4.0;
                let est_rect = (est_lx - 4.0, ly - 2.0, est_lx + est_w + 4.0, ly + lh);
                if !cand.is_focus && !placed.fits(est_rect) {
                    continue;
                }

                let weight = match key.kind {
                    NodeKind::Space | NodeKind::Account => FontWeight::SEMIBOLD,
                    _ if cand.is_focus => FontWeight::SEMIBOLD,
                    _ => FontWeight::NORMAL,
                };
                let colour = if cand.dimmed {
                    let t = self.t;
                    t.text_muted.opacity(t.fade(0.45))
                } else if cand.is_focus || matches!(key.kind, NodeKind::Space | NodeKind::Account) {
                    self.t.text
                } else {
                    self.t.text_muted
                };
                let run = TextRun {
                    len: text_str.len(),
                    font: with_emoji(Font {
                        weight,
                        ..font(self.family.clone())
                    }),
                    color: colour,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    SharedString::from(text_str),
                    px(font_size_f),
                    &[run],
                    None,
                );
                let lw = f32::from(line.width);
                let lx = sx - lw * 0.5;
                let rect = (lx - 4.0, ly - 2.0, lx + lw + 4.0, ly + lh);
                if !cand.is_focus && !placed.fits(rect) {
                    continue;
                }
                placed.insert(rect);
                next_shown.insert(ref_pair(key));

                let pill = (cand.is_focus
                    || matches!(key.kind, NodeKind::Space | NodeKind::Account))
                .then(|| {
                    (
                        Bounds::new(
                            point(px(self.left + rect.0), px(self.top + rect.1)),
                            size(px(rect.2 - rect.0), px(rect.3 - rect.1)),
                        ),
                        self.t
                            .surface
                            .opacity(if self.t.high_contrast { 0.96 } else { 0.84 }),
                    )
                });
                texts.push(DeferredText {
                    line,
                    origin: point(px(self.left + lx), px(self.top + ly)),
                    line_height: px(lh),
                    pill,
                });
            }
            *shown_labels.borrow_mut() = next_shown;
        }
        texts
    }

    fn label_candidate(&self, seen: &Seen<'_>) -> Option<LabelCandidate> {
        let key = self.key(seen.at);
        let is_selected = self.nm.selected == Some(key);
        let is_focus = is_selected || self.nm.hovered == Some(key);
        let rank = label_priority(
            key.kind,
            is_focus,
            is_selected,
            seen.node.member_score,
            seen.node.activity_score,
        );
        let zoom = self.cam.zoom;
        let wanted = match self.nm.labels {
            LabelMode::None => false,
            LabelMode::All => true,
            LabelMode::Auto => {
                is_focus
                    || match key.kind {
                        NodeKind::Person => zoom >= 1.25,
                        NodeKind::Room => zoom >= 0.55 || rank >= 650,
                        NodeKind::Space | NodeKind::Account => true,
                    }
            }
        };
        wanted.then_some(LabelCandidate {
            at: seen.at,
            r: seen.r.max(4.0),
            dimmed: seen.dimmed,
            is_focus,
            rank,
        })
    }
}

impl DeferredText {
    fn paint(self, window: &mut Window, cx: &mut App) {
        if let Some((bounds, background)) = self.pill {
            window.paint_quad(fill(bounds, background).corner_radii(px(4.0)));
        }
        let _painted = self.line.paint(
            self.origin,
            self.line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

fn shape_centered_text(
    text: &str,
    center: Point<Pixels>,
    font_size_f: f32,
    weight: FontWeight,
    colour: Hsla,
    family: &SharedString,
    window: &Window,
) -> DeferredText {
    let run = TextRun {
        len: text.len(),
        font: with_emoji(Font {
            weight,
            ..font(family.clone())
        }),
        color: colour,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        px(font_size_f),
        &[run],
        None,
    );
    let lh = font_size_f * 1.15;
    let origin = point(center.x - line.width * 0.5, center.y - px(lh * 0.5));
    DeferredText {
        line,
        origin,
        line_height: px(lh),
        pill: None,
    }
}

fn hex_points(center: Point<Pixels>, r: f32) -> [Point<Pixels>; 6] {
    let mut pts = [center; 6];
    for (i, slot) in pts.iter_mut().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "i is 0..6")]
        let ang = (i as f32) * std::f32::consts::FRAC_PI_3;
        *slot = point(center.x + px(r * ang.cos()), center.y + px(r * ang.sin()));
    }
    pts
}

fn first_monogram(label: &str) -> String {
    label
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_default(|c| c.to_uppercase().to_string())
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

const fn kind_tag(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    }
}

const fn ref_pair(nr: NodeRef) -> (u8, u64) {
    (kind_tag(nr.kind), nr.id)
}

fn label_priority(
    kind: NodeKind,
    highlighted: bool,
    selected: bool,
    member_score: u16,
    activity_score: u16,
) -> u32 {
    let mut p: u32 = match kind {
        NodeKind::Account => 900,
        NodeKind::Space => 800,
        NodeKind::Room => 400 + u32::from(member_score) / 4 + u32::from(activity_score) / 4,
        NodeKind::Person => 100,
    };
    if highlighted {
        p += 1000;
    }
    if selected {
        p += 2000;
    }
    p
}
