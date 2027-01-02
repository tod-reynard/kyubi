// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dedicated GPUI `Entity` (`NetworkMapCanvas`) and batched GPU-friendly
//! renderer for the 2D profile network map
//! ([D1070](../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../docs/plans/network-map.md)).
//!
//! Performance design:
//! - Isolated inside its own GPUI `Entity` so 30 fps physics ticks, pan/zoom,
//!   hover changes, and live message comets repaint ONLY the canvas instead of
//!   re-rendering the entire `Workspace`.
//! - Edges and curved arcs are batched into positively-wound filled quads and
//!   arrowheads (`TriangleBatch` over `PathBuilder::fill`), collapsing
//!   thousands of per-edge Lyon stroke tessellations into a handful of GPU
//!   draw calls.
//! - Every hull, edge, pulse, ripple, and node is viewport-culled before
//!   submitting primitives.
//! - Labels use a spatial `LabelGrid` + previous-frame hysteresis
//!   (`shown_labels`) and test estimated bounding boxes *before* invoking
//!   `window.text_system().shape_line`, avoiding wasted shaping and flicker.
//!
//! Geometry and painting live here under `EX-1`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, BorderStyle, Bounds, Context, CursorStyle, Font, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Path, PathBuilder, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, ShapedLine, SharedString, Styled as _, TextAlign, TextRun, WeakEntity, Window,
    canvas, div, fill, font, point, px, quad, size, transparent_black,
};
use kyubi_core::network_map::{LabelMode, NodeKind, NodeRef, SpaceEdgeKind};

use super::sim::{
    eval_quad_bezier, padded_convex_hull, quad_arc_control, quad_bezier_tangent, room_core_metrics,
};
use super::{NodeDrag, PanDrag};
use crate::accounts::Reader;
use crate::emoji::faces::with_emoji;
use crate::theme::fonts;
use crate::workspace::Workspace;

/// Dedicated GPUI view entity for the 2D network map canvas so animation ticks,
/// hovering, panning, and zooming repaint only the canvas subtree.
pub(super) struct NetworkMapCanvas {
    workspace: WeakEntity<Workspace>,
    panel: u64,
    /// Labels drawn on the previous frame; win placement ties to prevent flicker.
    shown_labels: Rc<RefCell<HashSet<(u8, u64)>>>,
}

impl NetworkMapCanvas {
    pub(super) fn new(workspace: WeakEntity<Workspace>, panel: u64) -> Self {
        Self {
            workspace,
            panel,
            shown_labels: Rc::new(RefCell::new(HashSet::new())),
        }
    }

    pub(super) const fn panel(&self) -> u64 {
        self.panel
    }

    pub(super) fn set_panel(&mut self, panel: u64) {
        self.panel = panel;
    }
}

impl Render for NetworkMapCanvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let ws_paint = self.workspace.clone();
        let shown_labels = Rc::clone(&self.shown_labels);
        let canvas_el = canvas(
            move |bounds, _, _| bounds,
            move |bounds, _, window, cx| {
                paint_workspace_canvas(&ws_paint, &shown_labels, bounds, window, cx);
            },
        )
        .size_full();

        // A node is pressed, the free canvas is held and dragged.
        let cursor = self
            .workspace
            .upgrade()
            .map_or(CursorStyle::OpenHand, |ws| {
                let nm = &ws.read(cx).network_map;
                if nm.panning.is_some() || nm.dragging.is_some_and(|drag| drag.moved) {
                    CursorStyle::ClosedHand
                } else if nm.hovered.is_some() {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::OpenHand
                }
            });
        let ws_down = self.workspace.clone();
        let ws_move = self.workspace.clone();
        let ws_up = self.workspace.clone();
        let ws_up_out = self.workspace.clone();
        let ws_middle_up = self.workspace.clone();
        let ws_middle_out = self.workspace.clone();
        let ws_scroll = self.workspace.clone();

        // Use plain closures rather than `cx.listener(...)` so GPUI does not
        // hold a mutable lease on `NetworkMapCanvas` while `Workspace` calls
        // `notify_network_canvas(cx)` (`canvas.update(...)`), which otherwise
        // panics with a re-entrant entity update (B1219).
        div()
            .id(SharedString::from(format!(
                "network-map-{}-canvas",
                self.panel
            )))
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(cursor)
            .on_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
                if !matches!(event.button, MouseButton::Left | MouseButton::Middle) {
                    return;
                }
                if let Some(ws) = ws_down.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_down(event, window, cx));
                }
            })
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                if let Some(ws) = ws_move.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_move(event, cx));
                }
            })
            .on_mouse_up(MouseButton::Left, move |event: &MouseUpEvent, _, cx| {
                if let Some(ws) = ws_up.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_up(event, cx));
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |event: &MouseUpEvent, _, cx| {
                if let Some(ws) = ws_up_out.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_up_out(event, cx));
                }
            })
            .on_mouse_up(MouseButton::Middle, move |event: &MouseUpEvent, _, cx| {
                if let Some(ws) = ws_middle_up.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_up(event, cx));
                }
            })
            .on_mouse_up_out(MouseButton::Middle, move |event: &MouseUpEvent, _, cx| {
                if let Some(ws) = ws_middle_out.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_mouse_up_out(event, cx));
                }
            })
            .on_scroll(move |event: &ScrollEvent, _, cx| {
                if let Some(ws) = ws_scroll.upgrade() {
                    ws.update(cx, |ws, cx| ws.network_scroll_wheel(event, cx));
                }
            })
            .child(canvas_el)
    }
}

impl Workspace {
    /// Returns the isolated interactive 2D graph canvas element for `panel`.
    pub(super) fn render_network_canvas(
        &self,
        panel: u64,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let entity = self.network_canvas_entity(panel, cx);
        entity.into_any_element()
    }

    fn local_canvas_pos(&self, pos: Point<Pixels>) -> (f32, f32) {
        let bounds = self.network_map.canvas_bounds.get();
        (
            f32::from(pos.x - bounds.origin.x),
            f32::from(pos.y - bounds.origin.y),
        )
    }

    pub(super) fn network_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.network_map.followed = None;
        // The keys go back to the map.
        if self.network_map.numbers.has_keys() {
            self.select_map_number(None, window, cx);
        }
        let (lx, ly) = self.local_canvas_pos(event.position);
        // The middle button, or Shift, moves the map wherever the pointer is,
        // so that no node is grabbed.
        if event.button == MouseButton::Middle || event.modifiers.shift {
            self.pan_network_map_from((lx, ly), false, cx);
            return;
        }
        let (wx, wy) = self.network_map.camera.screen_to_world(lx, ly);
        if let Some(hit) = self.network_map.sim.hit_test(wx, wy) {
            if event.click_count >= 2 {
                if self.network_map.sim.is_pinned(hit) {
                    self.network_map.sim.unpin(hit);
                    self.settle_or_animate_network(cx);
                    self.network_map_acted(cx);
                } else {
                    self.network_map.selected = Some(hit);
                    self.network_map.choosing_account = None;
                    if hit.kind == NodeKind::Room {
                        self.open_selected_network_room(window, cx);
                    } else {
                        self.network_map.inspector_open = true;
                        self.network_map_acted(cx);
                    }
                }
                return;
            }
            self.network_map.dragging = Some(NodeDrag {
                node: hit,
                start_wx: wx,
                start_wy: wy,
                moved: false,
            });
            self.network_map.panning = None;
            self.network_map.sim.set_alpha_target(0.18);
            self.select_network_node(Some(hit), true, cx);
        } else {
            if event.click_count >= 2 {
                let (w, h) = self.network_canvas_dims();
                self.network_map.camera = self.network_map.sim.fit(w, h);
                self.network_map_acted(cx);
                return;
            }
            self.pan_network_map_from((lx, ly), true, cx);
        }
    }

    /// Has the map follow the pointer from `start` on the canvas.
    fn pan_network_map_from(
        &mut self,
        (start_x, start_y): (f32, f32),
        clears: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.network_map.dragging = None;
        self.network_map.panning = Some(PanDrag {
            start_x,
            start_y,
            cam_tx: self.network_map.camera.tx,
            cam_ty: self.network_map.camera.ty,
            moved: false,
            clears,
        });
        self.notify_network_canvas(cx);
    }

    pub(super) fn network_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let (lx, ly) = self.local_canvas_pos(event.position);
        if let Some(mut drag) = self.network_map.dragging {
            let (wx, wy) = self.network_map.camera.screen_to_world(lx, ly);
            let moved_dist = (wx - drag.start_wx).hypot(wy - drag.start_wy);
            if moved_dist > 2.5 {
                drag.moved = true;
            }
            if drag.moved {
                self.network_map.sim.drag_to(drag.node, wx, wy);
                self.ensure_network_anim(cx);
            }
            self.network_map.dragging = Some(drag);
            self.notify_network_canvas(cx);
            return;
        }
        if let Some(mut pan) = self.network_map.panning {
            let dx = lx - pan.start_x;
            let dy = ly - pan.start_y;
            if dx.hypot(dy) > 3.0 {
                pan.moved = true;
            }
            self.network_map.camera.tx = pan.cam_tx + dx;
            self.network_map.camera.ty = pan.cam_ty + dy;
            self.network_map.panning = Some(pan);
            self.notify_network_canvas(cx);
            return;
        }
        let (wx, wy) = self.network_map.camera.screen_to_world(lx, ly);
        let hit = self.network_map.sim.hit_test(wx, wy);
        if hit != self.network_map.hovered {
            self.network_map.hovered = hit;
            self.notify_network_canvas(cx);
        }
    }

    pub(super) fn network_mouse_up(&mut self, _event: &MouseUpEvent, cx: &mut Context<'_, Self>) {
        if let Some(drag) = self.network_map.dragging.take() {
            self.network_map.sim.set_alpha_target(0.0);
            if drag.moved {
                self.network_map_acted(cx);
            }
            return;
        }
        if let Some(pan) = self.network_map.panning.take() {
            self.notify_network_canvas(cx);
            if pan.moved || !pan.clears {
                return;
            }
            self.network_map.selected = None;
            self.network_map.choosing_account = None;
            self.network_map_acted(cx);
        }
    }

    /// Clears any active node drag or canvas pan if the pointer button is
    /// released outside the canvas bounds (e.g. over the toolbar, inspector,
    /// or another window) so panning never gets stuck.
    pub(super) fn network_mouse_up_out(
        &mut self,
        _event: &MouseUpEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(drag) = self.network_map.dragging.take() {
            self.network_map.sim.set_alpha_target(0.0);
            if drag.moved {
                self.network_map_acted(cx);
            }
        }
        self.network_map.panning = None;
        self.notify_network_canvas(cx);
    }

    pub(super) fn network_scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<'_, Self>) {
        let dy = match event.delta {
            ScrollDelta::Lines(delta) => delta.y * 24.0,
            ScrollDelta::Pixels(delta) => f32::from(delta.y),
        };
        if dy.abs() < 0.01 {
            return;
        }
        self.network_map.followed = None;
        let prev_pct = self.network_map.camera.zoom_pct();
        let (lx, ly) = self.local_canvas_pos(event.position);
        let factor = if dy > 0.0 { 1.12 } else { 1.0 / 1.12 };
        self.network_map.camera.zoom_around(lx, ly, factor);
        cx.stop_propagation();
        self.notify_network_canvas(cx);
        // Only repaint the Workspace HUD if the displayed zoom percentage changed.
        if self.network_map.camera.zoom_pct() != prev_pct {
            cx.notify();
        }
    }
}

/// Batches straight segments, ribbons, and arrowheads as positively-wound
/// filled polygons inside one `PathBuilder::fill()` so GPUI renders thousands
/// of edges in a single GPU draw call without per-edge Lyon stroke tessellation.
struct TriangleBatch {
    path: PathBuilder,
    contours: usize,
    half_width: f32,
}

impl TriangleBatch {
    /// Maximum contours per `PathBuilder::fill()` chunk (`<= 2048` vertices per
    /// path) so large graphs with tens of thousands of edges never exceed
    /// per-path `u16` vertex/index limits in `gpui 0.3.0`.
    const MAX_CONTOURS: usize = 512;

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

    fn flush_if_full(&mut self, color: Hsla, window: &mut Window) {
        if self.contours >= Self::MAX_CONTOURS {
            self.flush(color, window);
        }
    }

    fn flush(&mut self, color: Hsla, window: &mut Window) {
        if self.contours == 0 {
            return;
        }
        let path = std::mem::replace(&mut self.path, PathBuilder::fill());
        self.contours = 0;
        if let Ok(built) = path.build() {
            window.paint_path(built, color);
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

struct LabelCandidate {
    key: NodeRef,
    sx: f32,
    sy: f32,
    r: f32,
    label: String,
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

/// Paints directly from `Workspace::network_map` without cloning `Tokens` or
/// building intermediate frame vectors. Text lines that pass viewport culling
/// and `LabelGrid` overlap checks are shaped in phase 1 and painted in phase 2
/// after dropping the immutable `Workspace` borrow.
fn paint_workspace_canvas(
    ws_weak: &WeakEntity<Workspace>,
    shown_labels: &Rc<RefCell<HashSet<(u8, u64)>>>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(ws_entity) = ws_weak.upgrade() else {
        return;
    };

    let deferred_text: Vec<DeferredText> = {
        let ws = ws_entity.read(cx);
        let nm = &ws.network_map;
        nm.canvas_bounds.set(bounds);

        let width = f32::from(bounds.size.width).max(1.0);
        let height = f32::from(bounds.size.height).max(1.0);
        let ox = f32::from(bounds.origin.x);
        let oy = f32::from(bounds.origin.y);
        let t = &ws.tokens;
        let cam = nm.camera;
        let z = cam.zoom;
        let to_screen = |wx: f32, wy: f32| -> (f32, f32) { cam.world_to_screen(wx, wy) };
        let to_pt = |wx: f32, wy: f32| -> Point<Pixels> {
            let (sx, sy) = cam.world_to_screen(wx, wy);
            point(px(ox + sx), px(oy + sy))
        };

        let focus_node = nm.hovered.or(nm.selected);
        let has_focus = focus_node.is_some();

        // Fast lookup from (kind, id) -> (wx, wy, radius).
        let mut pos_map: HashMap<(u8, u64), (f32, f32, f32)> =
            HashMap::with_capacity(nm.sim.nodes.len());
        for sn in &nm.sim.nodes {
            pos_map.insert(ref_pair(sn.key), (sn.x, sn.y, sn.radius));
        }

        // Compute 1-hop neighbourhood only when hovering or selecting a node.
        let mut incident: HashSet<(u8, u64)> = HashSet::new();
        if let Some(f) = focus_node {
            incident.insert(ref_pair(f));
            for e in &nm.graph.space_edges {
                let src = NodeRef {
                    kind: NodeKind::Space,
                    id: e.parent,
                };
                let dst = NodeRef {
                    kind: nm.room_kind(e.child),
                    id: e.child,
                };
                if src == f || dst == f {
                    incident.insert(ref_pair(src));
                    incident.insert(ref_pair(dst));
                }
            }
            for e in &nm.graph.member_edges {
                let m = NodeRef {
                    kind: e.member_kind,
                    id: e.member,
                };
                let r = NodeRef {
                    kind: nm.room_kind(e.room),
                    id: e.room,
                };
                if m == f || r == f {
                    incident.insert(ref_pair(m));
                    incident.insert(ref_pair(r));
                }
            }
        }

        // 1. Canonical space hulls (cached member lists, viewport-culled).
        if nm.show_hulls {
            let mut pts = Vec::new();
            for (space_id, members) in &nm.canonical_hulls {
                pts.clear();
                let mut any_visible = false;
                for &m_ref in members {
                    if let Some(&(wx, wy, wr)) = pos_map.get(&ref_pair(m_ref)) {
                        let (sx, sy) = to_screen(wx, wy);
                        if sx >= -120.0
                            && sx <= width + 120.0
                            && sy >= -120.0
                            && sy <= height + 120.0
                        {
                            any_visible = true;
                        }
                        pts.push((wx, wy, wr));
                    }
                }
                if !any_visible || pts.len() < 2 {
                    continue;
                }
                let poly = padded_convex_hull(&pts);
                if poly.len() < 3 {
                    continue;
                }
                let nr = NodeRef {
                    kind: NodeKind::Space,
                    id: *space_id,
                };
                let hue = t.hashed(ws.node_colour_seed(nr));
                let highlighted = focus_node == Some(nr);
                let screen_pts: Vec<Point<Pixels>> =
                    poly.iter().map(|&(x, y)| to_pt(x, y)).collect();

                let mut fill_path = PathBuilder::fill();
                fill_path.add_polygon(&screen_pts, true);
                if let Ok(path) = fill_path.build() {
                    let alpha = if t.high_contrast {
                        0.09
                    } else if highlighted {
                        0.12
                    } else {
                        0.055
                    };
                    window.paint_path(path, hue.opacity(alpha));
                }
                let mut stroke = PathBuilder::stroke(px(if highlighted { 1.4 } else { 1.0 }));
                stroke.add_polygon(&screen_pts, true);
                if let Ok(path) = stroke.build() {
                    let alpha = if t.high_contrast {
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

        // 2. Member edges batched into bounded GPU fill chunks for all normal
        //    edges, plus individual sender-coloured ribbons only for the 1-hop
        //    focused neighbourhood.
        let normal_edge_alpha = if has_focus {
            0.08
        } else if t.high_contrast {
            0.45
        } else {
            0.24
        };
        let normal_edge_color = t.divider.opacity(normal_edge_alpha);
        let mut normal_edges = TriangleBatch::new(if has_focus { 0.85 } else { 0.95 });
        let mut focused_edges: Vec<(f32, f32, f32, f32, Hsla)> = Vec::new();
        for e in &nm.graph.member_edges {
            let from = NodeRef {
                kind: e.member_kind,
                id: e.member,
            };
            let to = NodeRef {
                kind: nm.room_kind(e.room),
                id: e.room,
            };
            let (Some(&(x0, y0, _)), Some(&(x1, y1, _))) =
                (pos_map.get(&ref_pair(from)), pos_map.get(&ref_pair(to)))
            else {
                continue;
            };
            let (sx0, sy0) = to_screen(x0, y0);
            let (sx1, sy1) = to_screen(x1, y1);
            if !seg_visible(sx0, sy0, sx1, sy1, width, height) {
                continue;
            }
            if focus_node.is_some_and(|f| f == from || f == to) {
                focused_edges.push((
                    ox + sx0,
                    oy + sy0,
                    ox + sx1,
                    oy + sy1,
                    t.hashed(ws.node_colour_seed(from)),
                ));
            } else {
                normal_edges.segment(ox + sx0, oy + sy0, ox + sx1, oy + sy1);
                normal_edges.flush_if_full(normal_edge_color, window);
            }
        }
        normal_edges.flush(normal_edge_color, window);
        if !focused_edges.is_empty() {
            let focus_alpha = if t.high_contrast { 0.95 } else { 0.68 };
            for (ax, ay, bx, by, col) in focused_edges {
                let mut batch = TriangleBatch::new(1.55);
                batch.segment(ax, ay, bx, by);
                if let Some(path) = batch.build() {
                    window.paint_path(path, col.opacity(focus_alpha));
                }
            }
        }

        // 3. Directed space hierarchy arcs (canonical solid vs. listed dashed),
        //    rendered via batched ribbons + arrowheads without Lyon strokes.
        if nm.show_hierarchy {
            let mut curve_pts: Vec<(f32, f32)> = Vec::with_capacity(16);
            for e in &nm.graph.space_edges {
                let from = NodeRef {
                    kind: NodeKind::Space,
                    id: e.parent,
                };
                let to = NodeRef {
                    kind: nm.room_kind(e.child),
                    id: e.child,
                };
                let (Some(&(x0, y0, _)), Some(&(x1, y1, r1))) =
                    (pos_map.get(&ref_pair(from)), pos_map.get(&ref_pair(to)))
                else {
                    continue;
                };
                let (sx0, sy0) = to_screen(x0, y0);
                let (sx1, sy1) = to_screen(x1, y1);
                if !seg_visible(sx0, sy0, sx1, sy1, width, height) {
                    continue;
                }
                let canonical = e.kind == SpaceEdgeKind::Canonical;
                let highlighted = focus_node.is_some_and(|f| f == from || f == to);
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
                    if t.high_contrast { 1.0 } else { 0.92 }
                } else if has_focus {
                    if canonical { 0.18 } else { 0.11 }
                } else if t.high_contrast {
                    if canonical { 0.9 } else { 0.65 }
                } else if canonical {
                    0.62
                } else {
                    0.38
                };
                let col = t.hashed(ws.node_colour_seed(from)).opacity(alpha);

                let mut batch = TriangleBatch::new(width_px);
                let screen_len = (sx1 - sx0).hypot(sy1 - sy0);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "screen_len is clamped non-negative and bounded to 6..=20 steps"
                )]
                let steps = ((screen_len / 18.0).ceil() as usize).clamp(6, 20);
                curve_pts.clear();
                for step in 0..=steps {
                    #[expect(clippy::cast_precision_loss, reason = "step and steps are <= 20")]
                    let frac = (step as f32) / (steps as f32) * stop_t;
                    let (wx, wy) = eval_quad_bezier((x0, y0), ctrl, (x1, y1), frac);
                    let (sx, sy) = to_screen(wx, wy);
                    curve_pts.push((ox + sx, oy + sy));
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
                let (tip_sx, tip_sy) = to_screen(tip.0, tip.1);
                let arrow_len = if canonical { 7.5 } else { 6.0 };
                let arrow_half = if canonical { 3.6 } else { 2.8 };
                let bx = ox + tip_sx - tan.0 * arrow_len;
                let by = oy + tip_sy - tan.1 * arrow_len;
                let px_off = -tan.1 * arrow_half;
                let py_off = tan.0 * arrow_half;
                batch.triangle(
                    point(px(ox + tip_sx), px(oy + tip_sy)),
                    point(px(bx + px_off), px(by + py_off)),
                    point(px(bx - px_off), px(by - py_off)),
                );
                if let Some(path) = batch.build() {
                    window.paint_path(path, col);
                }
            }
        }

        // 4. Live message comets and arrival ripples.
        if !nm.reduced_motion {
            for pulse in &nm.pulses {
                let (Some(&(x0, y0, _)), Some(&(x1, y1, _))) = (
                    pos_map.get(&ref_pair(pulse.from)),
                    pos_map.get(&ref_pair(pulse.to)),
                ) else {
                    continue;
                };
                let tail_t = (pulse.t - 0.18).max(0.0);
                let hx = x0 + (x1 - x0) * pulse.t;
                let hy = y0 + (y1 - y0) * pulse.t;
                let tx = x0 + (x1 - x0) * tail_t;
                let ty = y0 + (y1 - y0) * tail_t;
                let (hsx, hsy) = to_screen(hx, hy);
                let (tsx, tsy) = to_screen(tx, ty);
                if !seg_visible(tsx, tsy, hsx, hsy, width, height) {
                    continue;
                }
                let col = t.hashed(pulse.colour_seed);
                let mut streak = TriangleBatch::new(2.4);
                streak.segment(ox + tsx, oy + tsy, ox + hsx, oy + hsy);
                if let Some(path) = streak.build() {
                    window.paint_path(path, col.opacity(0.65));
                }
                let r = (3.4 * z).clamp(2.4, 5.5);
                let dot = Bounds::new(
                    point(px(ox + hsx - r), px(oy + hsy - r)),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                window.paint_quad(fill(dot, col).corner_radii(px(r)));
            }
            for ripple in &nm.ripples {
                let Some(&(wx, wy, base_r)) = pos_map.get(&ref_pair(ripple.room)) else {
                    continue;
                };
                let (sx, sy) = to_screen(wx, wy);
                let expand = (base_r + ripple.age * 16.0) * z;
                if sx + expand < -10.0
                    || sx - expand > width + 10.0
                    || sy + expand < -10.0
                    || sy - expand > height + 10.0
                {
                    continue;
                }
                let alpha = (1.0 - ripple.age).clamp(0.0, 1.0) * 0.65;
                let col = t.hashed(ripple.colour_seed);
                let box_bounds = Bounds::new(
                    point(px(ox + sx - expand), px(oy + sy - expand)),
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

        // 5. Nodes sorted back-to-front: People -> Rooms -> Spaces -> Accounts.
        let mut node_order: Vec<usize> = (0..nm.graph.nodes.len()).collect();
        node_order.sort_by_key(|&i| draw_layer(nm.graph.nodes[i].kind));

        let mut deferred_text: Vec<DeferredText> = Vec::new();
        let mut label_candidates: Vec<LabelCandidate> = Vec::new();
        let family = fonts::interface();

        for idx in node_order {
            let gn = &nm.graph.nodes[idx];
            let nr = NodeRef {
                kind: gn.kind,
                id: gn.id,
            };
            let Some(&(wx, wy, world_r)) = pos_map.get(&ref_pair(nr)) else {
                continue;
            };
            let (sx, sy) = to_screen(wx, wy);
            let r = (world_r * z).max(if gn.kind == NodeKind::Person {
                2.5
            } else {
                3.5
            });
            let pad = r + 18.0;
            if sx + pad < 0.0 || sx - pad > width || sy + pad < 0.0 || sy - pad > height {
                continue;
            }

            let center = point(px(ox + sx), px(oy + sy));
            let colour = t.hashed(ws.node_colour_seed(nr));
            let is_selected = nm.selected == Some(nr);
            let is_hovered = nm.hovered == Some(nr);
            let dimmed = has_focus && !incident.contains(&ref_pair(nr));
            let alpha = if dimmed { t.fade(0.28) } else { 1.0 };

            match gn.kind {
                NodeKind::Person => {
                    let b = Bounds::new(
                        point(center.x - px(r), center.y - px(r)),
                        size(px(r * 2.0), px(r * 2.0)),
                    );
                    let fill_col = colour.opacity(if dimmed { alpha * 0.7 } else { 0.85 });
                    if r >= 4.0 {
                        window.paint_quad(quad(
                            b,
                            px(r),
                            fill_col,
                            px(1.0),
                            t.surface.opacity(alpha),
                            BorderStyle::Solid,
                        ));
                    } else {
                        // Tiny zoomed-out person dots skip the border quad cost.
                        window.paint_quad(fill(b, fill_col).corner_radii(px(r)));
                    }
                }
                NodeKind::Room => {
                    let (core_ratio, glow) = room_core_metrics(gn, nm.size_mode);
                    let flash = nm.room_flash.get(&gn.id).copied().unwrap_or(0.0);
                    let corner = (r * 0.32).clamp(3.0, 9.0);
                    let total_glow = (glow + flash * 0.45).clamp(0.0, 1.2);
                    if total_glow > 0.08 && !t.high_contrast && !dimmed {
                        let halo_r = r + 3.5 + total_glow * 5.0 * z.clamp(0.6, 1.4);
                        let hb = Bounds::new(
                            point(center.x - px(halo_r), center.y - px(halo_r)),
                            size(px(halo_r * 2.0), px(halo_r * 2.0)),
                        );
                        window.paint_quad(
                            fill(hb, colour.opacity((total_glow * 0.18).min(0.26)))
                                .corner_radii(px(corner + 4.0)),
                        );
                    }
                    let outer = Bounds::new(
                        point(center.x - px(r), center.y - px(r)),
                        size(px(r * 2.0), px(r * 2.0)),
                    );
                    let border_w = (1.2 + glow * 1.1).clamp(1.2, 2.5);
                    let border_col = colour.opacity(alpha * (0.68 + glow * 0.32).min(1.0));
                    window.paint_quad(quad(
                        outer,
                        px(corner),
                        t.surface_raised.opacity(t.fade(alpha)),
                        px(border_w),
                        border_col,
                        BorderStyle::Solid,
                    ));
                    let core_r = (r * core_ratio).clamp(2.0, (r - 2.0).max(2.0));
                    let inner = Bounds::new(
                        point(center.x - px(core_r), center.y - px(core_r)),
                        size(px(core_r * 2.0), px(core_r * 2.0)),
                    );
                    let core_alpha = if t.high_contrast {
                        (0.4 + glow * 0.55 + flash * 0.25).min(1.0)
                    } else {
                        (0.24 + glow * 0.56 + flash * 0.3).min(0.95)
                    } * alpha;
                    window.paint_quad(
                        fill(inner, colour.opacity(core_alpha))
                            .corner_radii(px((corner * core_ratio).max(2.0))),
                    );
                    if gn.seen_by.len() > 1 {
                        let pip_r = (3.0 * z).clamp(2.4, 4.5);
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
                            t.link.opacity(alpha),
                            px(1.2),
                            t.surface,
                            BorderStyle::Solid,
                        ));
                    }
                }
                NodeKind::Space => {
                    let outer_pts = hex_points(center, r);
                    let mut hex_fill = PathBuilder::fill();
                    hex_fill.add_polygon(&outer_pts, true);
                    if let Ok(path) = hex_fill.build() {
                        window.paint_path(path, t.surface_raised.opacity(t.fade(alpha)));
                    }
                    let mut hex_tint = PathBuilder::fill();
                    hex_tint.add_polygon(&outer_pts, true);
                    if let Ok(path) = hex_tint.build() {
                        let tint_a = if t.high_contrast { 0.28 } else { 0.16 };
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
                    if r >= 10.0 {
                        let label = ws.node_label_for(nr, Reader::Eye);
                        let mono = first_monogram(&label);
                        if !mono.is_empty() {
                            deferred_text.push(shape_centered_text(
                                &mono,
                                center,
                                (r * 0.72).clamp(9.0, 14.0),
                                FontWeight::SEMIBOLD,
                                colour.opacity(alpha),
                                &family,
                                window,
                            ));
                        }
                    }
                }
                NodeKind::Account => {
                    let paused = nm.account_meta.get(&gn.id).is_some_and(|m| m.paused);
                    let outer = Bounds::new(
                        point(center.x - px(r), center.y - px(r)),
                        size(px(r * 2.0), px(r * 2.0)),
                    );
                    let corner = (r * 0.36).clamp(3.0, 7.0);
                    let border_style = if paused {
                        BorderStyle::Dashed
                    } else {
                        BorderStyle::Solid
                    };
                    window.paint_quad(quad(
                        outer,
                        px(corner),
                        t.surface_raised.opacity(t.fade(alpha)),
                        px(1.9),
                        colour.opacity(alpha),
                        border_style,
                    ));
                    let inner_r = (r - 3.5).max(2.0);
                    let inner = Bounds::new(
                        point(center.x - px(inner_r), center.y - px(inner_r)),
                        size(px(inner_r * 2.0), px(inner_r * 2.0)),
                    );
                    window.paint_quad(
                        fill(inner, colour.opacity(0.24 * alpha))
                            .corner_radii(px((corner - 1.5).max(2.0))),
                    );
                    if r >= 9.0 {
                        let label = ws.node_label_for(nr, Reader::Eye);
                        let mono = first_monogram(&label);
                        if !mono.is_empty() {
                            deferred_text.push(shape_centered_text(
                                &mono,
                                center,
                                (r * 0.76).clamp(9.0, 13.0),
                                FontWeight::BOLD,
                                t.text.opacity(alpha),
                                &family,
                                window,
                            ));
                        }
                    }
                }
            }

            // Selection / hover focus ring.
            if is_selected || is_hovered {
                let ring_r = r + 3.5;
                let ring_col = if is_selected {
                    t.focus_ring
                } else {
                    t.text.opacity(0.65)
                };
                let ring_w = if is_selected { 2.0 } else { 1.3 };
                if gn.kind == NodeKind::Space {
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
                    let corner = if gn.kind == NodeKind::Person {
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
            if nm.sim.is_pinned(nr) {
                let pin_r = 3.0;
                let pb = Bounds::new(
                    point(center.x - px(r + 1.0), center.y - px(r + 1.0)),
                    size(px(pin_r * 2.0), px(pin_r * 2.0)),
                );
                window.paint_quad(quad(
                    pb,
                    px(pin_r),
                    t.accent,
                    px(1.0),
                    t.surface,
                    BorderStyle::Solid,
                ));
            }

            // Collect label candidates for visible nodes only.
            if nm.labels != LabelMode::None {
                let is_focus = is_selected || is_hovered;
                let eligible = match nm.labels {
                    LabelMode::None => false,
                    LabelMode::All => true,
                    LabelMode::Auto => {
                        is_focus
                            || match gn.kind {
                                NodeKind::Person => z >= 1.25,
                                NodeKind::Room => {
                                    z >= 0.55
                                        || label_priority(
                                            gn.kind,
                                            is_focus,
                                            is_selected,
                                            gn.member_score,
                                            gn.activity_score,
                                        ) >= 650
                                }
                                NodeKind::Space | NodeKind::Account => true,
                            }
                    }
                };
                if eligible {
                    let label = ws.node_label_for(nr, Reader::Eye);
                    if !label.is_empty() {
                        label_candidates.push(LabelCandidate {
                            key: nr,
                            sx,
                            sy,
                            r: r.max(4.0),
                            label,
                            dimmed,
                            is_focus,
                            rank: label_priority(
                                gn.kind,
                                is_focus,
                                is_selected,
                                gn.member_score,
                                gn.activity_score,
                            ),
                        });
                    }
                }
            }
        }

        // 6. Spatial-grid collision-avoided labels with previous-frame hysteresis.
        if label_candidates.is_empty() {
            shown_labels.borrow_mut().clear();
        } else {
            let prev = shown_labels.borrow();
            label_candidates.sort_by(|a, b| {
                b.is_focus
                    .cmp(&a.is_focus)
                    .then_with(|| b.rank.cmp(&a.rank))
                    .then_with(|| {
                        let a_prev = prev.contains(&ref_pair(a.key));
                        let b_prev = prev.contains(&ref_pair(b.key));
                        b_prev.cmp(&a_prev)
                    })
                    .then_with(|| ref_pair(a.key).cmp(&ref_pair(b.key)))
            });
            drop(prev);

            let mut placed = LabelGrid::default();
            let mut next_shown = HashSet::with_capacity(label_candidates.len().min(128));
            for cand in label_candidates {
                let text_str = truncate_label(&cand.label, 24);
                let font_size_f = match cand.key.kind {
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
                let est_lx = cand.sx - est_w * 0.5;
                let ly = cand.sy + cand.r + 4.0;
                let est_rect = (est_lx - 4.0, ly - 2.0, est_lx + est_w + 4.0, ly + lh);
                if !cand.is_focus && !placed.fits(est_rect) {
                    continue;
                }

                let weight = match cand.key.kind {
                    NodeKind::Space | NodeKind::Account => FontWeight::SEMIBOLD,
                    _ if cand.is_focus => FontWeight::SEMIBOLD,
                    _ => FontWeight::NORMAL,
                };
                let colour = if cand.dimmed {
                    t.text_muted.opacity(t.fade(0.45))
                } else if cand.is_focus
                    || matches!(cand.key.kind, NodeKind::Space | NodeKind::Account)
                {
                    t.text
                } else {
                    t.text_muted
                };
                let run = TextRun {
                    len: text_str.len(),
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
                    SharedString::from(text_str),
                    px(font_size_f),
                    &[run],
                    None,
                );
                let lw = f32::from(line.width);
                let lx = cand.sx - lw * 0.5;
                let rect = (lx - 4.0, ly - 2.0, lx + lw + 4.0, ly + lh);
                if !cand.is_focus && !placed.fits(rect) {
                    continue;
                }
                placed.insert(rect);
                next_shown.insert(ref_pair(cand.key));

                let pill = (cand.is_focus
                    || matches!(cand.key.kind, NodeKind::Space | NodeKind::Account))
                .then(|| {
                    (
                        Bounds::new(
                            point(px(ox + rect.0), px(oy + rect.1)),
                            size(px(rect.2 - rect.0), px(rect.3 - rect.1)),
                        ),
                        t.surface.opacity(if t.high_contrast { 0.96 } else { 0.84 }),
                    )
                });
                deferred_text.push(DeferredText {
                    line,
                    origin: point(px(ox + lx), px(oy + ly)),
                    line_height: px(lh),
                    pill,
                });
            }
            *shown_labels.borrow_mut() = next_shown;
        }

        deferred_text
    };

    // Phase 2: paint shaped text lines after releasing the Workspace read borrow.
    for item in deferred_text {
        if let Some((bounds, bg)) = item.pill {
            window.paint_quad(fill(bounds, bg).corner_radii(px(4.0)));
        }
        let _painted = item.line.paint(
            item.origin,
            item.line_height,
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

const fn draw_layer(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Person => 0,
        NodeKind::Room => 1,
        NodeKind::Space => 2,
        NodeKind::Account => 3,
    }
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
