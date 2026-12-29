// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! GPUI `canvas` renderer and pointer interaction for the 2D profile network
//! map ([D1070](../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../docs/plans/network-map.md)).
//!
//! Orthogonal visual channels:
//! - **Hue:** deterministic Kyubi identity colour (`Tokens::hashed(seed)`)
//! - **Silhouette:** flat-top double-framed hexagon (space), rounded square
//!   (room), circle (person), double-ringed square chip (own profile account)
//! - **Room dual encoding:** outer footprint = memberships, inner thermal core
//!   + soft halo = window-normalized msgs/day; multi-account corner pip (`t.link`)
//! - **Directed space edges:** solid curved parent-coloured arc + arrowhead for
//!   canonical parents; lighter dashed curved arc + arrowhead for non-canonical
//!   space listings; opposing arcs bow symmetrically apart
//! - **Live signals:** sender-coloured comets along edges + arrival ripples
//!
//! Geometry and painting live here under `EX-1`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Font, FontWeight, Hsla, InteractiveElement as _,
    IntoElement as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, PathBuilder, Pixels, Point, ScrollDelta, ScrollEvent, SharedString,
    Styled as _, TextAlign, TextRun, Window, canvas, div, fill, font, point, px, quad, size,
    transparent_black,
};
use kyubi_core::network_map::{
    LabelMode, NodeKind, NodeRef, SpaceEdgeKind, canonical_hull_members,
};

use super::sim::{
    Camera, Pulse, Ripple, eval_quad_bezier, padded_convex_hull, quad_arc_control,
    quad_bezier_tangent, room_core_metrics,
};
use super::{NodeDrag, PanDrag};
use crate::accounts::Reader;
use crate::emoji::faces::with_emoji;
use crate::theme::{Tokens, fonts};
use crate::workspace::Workspace;

/// Pre-built immutable draw list handed to `gpui::canvas` for one frame.
struct PaintFrame {
    bounds_out: Rc<Cell<Bounds<Pixels>>>,
    camera: Camera,
    tokens: Tokens,
    show_hulls: bool,
    show_hierarchy: bool,
    labels: LabelMode,
    reduced_motion: bool,
    selected: Option<NodeRef>,
    hovered: Option<NodeRef>,
    hulls: Vec<PaintHull>,
    member_edges: Vec<PaintMemberEdge>,
    space_edges: Vec<PaintSpaceEdge>,
    pulses: Vec<PaintPulse>,
    ripples: Vec<PaintRipple>,
    nodes: Vec<PaintNode>,
}

struct PaintHull {
    points: Vec<(f32, f32)>,
    colour: Hsla,
    highlighted: bool,
}

struct PaintMemberEdge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    colour: Hsla,
    highlighted: bool,
}

struct PaintSpaceEdge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    target_r: f32,
    canonical: bool,
    has_opposite: bool,
    colour: Hsla,
    highlighted: bool,
}

struct PaintPulse {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    t: f32,
    colour: Hsla,
}

struct PaintRipple {
    x: f32,
    y: f32,
    base_r: f32,
    age: f32,
    colour: Hsla,
}

struct PaintNode {
    key: NodeRef,
    x: f32,
    y: f32,
    radius: f32,
    colour: Hsla,
    label: String,
    monogram: String,
    core_ratio: f32,
    glow: f32,
    flash: f32,
    multi_account: bool,
    paused: bool,
    pinned: bool,
    dimmed: bool,
    label_rank: u32,
}

impl Workspace {
    /// Builds the interactive 2D graph canvas element for `panel`.
    pub(super) fn render_network_canvas(
        &self,
        panel: u64,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let frame = self.build_network_paint_frame();
        let canvas_el = canvas(
            move |bounds, _, _| bounds,
            move |bounds, _, window, cx| {
                frame.bounds_out.set(bounds);
                paint_frame(&frame, bounds, window, cx);
            },
        )
        .size_full();

        div()
            .id(SharedString::from(format!("network-map-{panel}-canvas")))
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.network_mouse_down(event, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.network_mouse_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.network_mouse_up(event, cx);
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.network_scroll_wheel(event, cx);
            }))
            .child(canvas_el)
            .into_any_element()
    }

    fn build_network_paint_frame(&self) -> PaintFrame {
        let nm = &self.network_map;
        let t = &self.tokens;
        let focus_node = nm.hovered.or(nm.selected);

        // Compute the 1-hop neighbourhood of the hovered/selected node so
        // unrelated nodes and edges recede quietly during inspection.
        let mut incident: HashSet<(u8, u64)> = HashSet::new();
        if let Some(f) = focus_node {
            incident.insert(ref_pair(f));
            for e in &nm.graph.space_edges {
                let src = NodeRef {
                    kind: NodeKind::Space,
                    id: e.parent,
                };
                let dst = NodeRef {
                    kind: room_or_space_kind(&nm.graph.nodes, e.child),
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
                let r_kind = room_or_space_kind(&nm.graph.nodes, e.room);
                let r = NodeRef {
                    kind: r_kind,
                    id: e.room,
                };
                if m == f || r == f {
                    incident.insert(ref_pair(m));
                    incident.insert(ref_pair(r));
                }
            }
        }

        let mut pos_map: HashMap<(u8, u64), (f32, f32, f32)> =
            HashMap::with_capacity(nm.sim.nodes.len());
        for sn in &nm.sim.nodes {
            pos_map.insert(ref_pair(sn.key), (sn.x, sn.y, sn.radius));
        }

        // 1. Canonical space hulls (verified canonical_hull_members, NM-11).
        let mut hulls = Vec::new();
        if nm.show_hulls {
            for node in &nm.graph.nodes {
                if node.kind != NodeKind::Space {
                    continue;
                }
                let members = canonical_hull_members(&nm.graph, node.id);
                if members.len() < 2 {
                    continue;
                }
                let mut pts = Vec::with_capacity(members.len());
                for m_ref in members {
                    if let Some(&p) = pos_map.get(&ref_pair(m_ref)) {
                        pts.push(p);
                    }
                }
                if pts.len() >= 2 {
                    let poly = padded_convex_hull(&pts);
                    if poly.len() >= 3 {
                        let nr = NodeRef {
                            kind: NodeKind::Space,
                            id: node.id,
                        };
                        let hue = t.hashed(self.node_colour_seed(nr));
                        hulls.push(PaintHull {
                            points: poly,
                            colour: hue,
                            highlighted: focus_node == Some(nr),
                        });
                    }
                }
            }
        }

        // 2. Member edges (Person/Account -> Room).
        let mut member_edges = Vec::with_capacity(nm.graph.member_edges.len());
        for e in &nm.graph.member_edges {
            let from = NodeRef {
                kind: e.member_kind,
                id: e.member,
            };
            let to = NodeRef {
                kind: room_or_space_kind(&nm.graph.nodes, e.room),
                id: e.room,
            };
            let (Some(&(x0, y0, _)), Some(&(x1, y1, _))) =
                (pos_map.get(&ref_pair(from)), pos_map.get(&ref_pair(to)))
            else {
                continue;
            };
            let highlighted = focus_node.is_some_and(|f| f == from || f == to);
            let colour = if highlighted {
                t.hashed(self.node_colour_seed(from))
            } else {
                t.divider
            };
            member_edges.push(PaintMemberEdge {
                x0,
                y0,
                x1,
                y1,
                colour,
                highlighted,
            });
        }

        // 3. Directed space hierarchy arcs (canonical solid vs. listed dashed).
        let mut space_edges = Vec::with_capacity(nm.graph.space_edges.len());
        if nm.show_hierarchy {
            for e in &nm.graph.space_edges {
                let from = NodeRef {
                    kind: NodeKind::Space,
                    id: e.parent,
                };
                let to = NodeRef {
                    kind: room_or_space_kind(&nm.graph.nodes, e.child),
                    id: e.child,
                };
                let (Some(&(x0, y0, _)), Some(&(x1, y1, r1))) =
                    (pos_map.get(&ref_pair(from)), pos_map.get(&ref_pair(to)))
                else {
                    continue;
                };
                let highlighted = focus_node.is_some_and(|f| f == from || f == to);
                space_edges.push(PaintSpaceEdge {
                    x0,
                    y0,
                    x1,
                    y1,
                    target_r: r1,
                    canonical: e.kind == SpaceEdgeKind::Canonical,
                    has_opposite: e.has_opposite,
                    colour: t.hashed(self.node_colour_seed(from)),
                    highlighted,
                });
            }
        }

        // 4. Live message comets & arrival ripples.
        let pulses: Vec<PaintPulse> = if nm.reduced_motion {
            Vec::new()
        } else {
            nm.pulses
                .iter()
                .filter_map(|p: &Pulse| {
                    let &(x0, y0, _) = pos_map.get(&ref_pair(p.from))?;
                    let &(x1, y1, _) = pos_map.get(&ref_pair(p.to))?;
                    Some(PaintPulse {
                        x0,
                        y0,
                        x1,
                        y1,
                        t: p.t,
                        colour: t.hashed(p.colour_seed),
                    })
                })
                .collect()
        };
        let ripples: Vec<PaintRipple> = if nm.reduced_motion {
            Vec::new()
        } else {
            nm.ripples
                .iter()
                .filter_map(|r: &Ripple| {
                    let &(x, y, base_r) = pos_map.get(&ref_pair(r.room))?;
                    Some(PaintRipple {
                        x,
                        y,
                        base_r,
                        age: r.age,
                        colour: t.hashed(r.colour_seed),
                    })
                })
                .collect()
        };

        // 5. Nodes sorted back-to-front: People -> Rooms -> Spaces -> Accounts.
        let mut nodes = Vec::with_capacity(nm.graph.nodes.len());
        for gn in &nm.graph.nodes {
            let nr = NodeRef {
                kind: gn.kind,
                id: gn.id,
            };
            let Some(&(x, y, radius)) = pos_map.get(&ref_pair(nr)) else {
                continue;
            };
            let colour = t.hashed(self.node_colour_seed(nr));
            let label = self.node_label_for(nr, Reader::Eye);
            let monogram = first_monogram(&label);
            let (core_ratio, glow) = if gn.kind == NodeKind::Room {
                room_core_metrics(gn, nm.size_mode)
            } else {
                (0.0, 0.0)
            };
            let flash = if gn.kind == NodeKind::Room {
                nm.room_flash.get(&gn.id).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let paused = gn.kind == NodeKind::Account
                && nm.account_meta.get(&gn.id).is_some_and(|m| m.paused);
            let pinned = nm.sim.is_pinned(nr);
            let highlighted = focus_node == Some(nr);
            let dimmed = focus_node.is_some() && !incident.contains(&ref_pair(nr));
            let label_rank = label_priority(
                gn.kind,
                highlighted,
                nm.selected == Some(nr),
                gn.member_score,
                gn.activity_score,
            );
            nodes.push(PaintNode {
                key: nr,
                x,
                y,
                radius,
                colour,
                label,
                monogram,
                core_ratio,
                glow,
                flash,
                multi_account: gn.kind == NodeKind::Room && gn.seen_by.len() > 1,
                paused,
                pinned,
                dimmed,
                label_rank,
            });
        }
        nodes.sort_by_key(|n| draw_layer(n.key.kind));

        PaintFrame {
            bounds_out: Rc::clone(&nm.canvas_bounds),
            camera: nm.camera,
            tokens: t.clone(),
            show_hulls: nm.show_hulls,
            show_hierarchy: nm.show_hierarchy,
            labels: nm.labels,
            reduced_motion: nm.reduced_motion,
            selected: nm.selected,
            hovered: nm.hovered,
            hulls,
            member_edges,
            space_edges,
            pulses,
            ripples,
            nodes,
        }
    }

    fn local_canvas_pos(&self, pos: Point<Pixels>) -> (f32, f32) {
        let bounds = self.network_map.canvas_bounds.get();
        (
            f32::from(pos.x - bounds.origin.x),
            f32::from(pos.y - bounds.origin.y),
        )
    }

    fn network_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (lx, ly) = self.local_canvas_pos(event.position);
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
            self.network_map.dragging = None;
            self.network_map.panning = Some(PanDrag {
                start_x: lx,
                start_y: ly,
                cam_tx: self.network_map.camera.tx,
                cam_ty: self.network_map.camera.ty,
                moved: false,
            });
        }
    }

    fn network_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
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
            cx.notify();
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
            cx.notify();
            return;
        }
        let (wx, wy) = self.network_map.camera.screen_to_world(lx, ly);
        let hit = self.network_map.sim.hit_test(wx, wy);
        if hit != self.network_map.hovered {
            self.network_map.hovered = hit;
            cx.notify();
        }
    }

    fn network_mouse_up(&mut self, _event: &MouseUpEvent, cx: &mut Context<'_, Self>) {
        if let Some(drag) = self.network_map.dragging.take() {
            self.network_map.sim.set_alpha_target(0.0);
            if drag.moved {
                self.network_map_acted(cx);
            }
            return;
        }
        if let Some(pan) = self.network_map.panning.take()
            && !pan.moved
        {
            self.network_map.selected = None;
            self.network_map.choosing_account = None;
            self.network_map_acted(cx);
        }
    }

    fn network_scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<'_, Self>) {
        let dy = match event.delta {
            ScrollDelta::Lines(delta) => delta.y * 24.0,
            ScrollDelta::Pixels(delta) => f32::from(delta.y),
        };
        if dy.abs() < 0.01 {
            return;
        }
        let (lx, ly) = self.local_canvas_pos(event.position);
        let factor = if dy > 0.0 { 1.12 } else { 1.0 / 1.12 };
        self.network_map.camera.zoom_around(lx, ly, factor);
        cx.stop_propagation();
        cx.notify();
    }
}

fn paint_frame(
    frame: &PaintFrame,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 2.0 || height <= 2.0 {
        return;
    }

    let t = &frame.tokens;
    let cam = frame.camera;
    let z = cam.zoom;
    let to_pt = |wx: f32, wy: f32| -> Point<Pixels> {
        let (sx, sy) = cam.world_to_screen(wx, wy);
        point(px(ox + sx), px(oy + sy))
    };

    // 0. Subtle dot grid background (omitted in high contrast).
    if !t.high_contrast {
        paint_dot_grid(ox, oy, width, height, cam, t, window);
    }

    // 1. Canonical space hulls.
    if frame.show_hulls {
        for hull in &frame.hulls {
            let pts: Vec<Point<Pixels>> = hull.points.iter().map(|&(x, y)| to_pt(x, y)).collect();
            if pts.len() < 3 {
                continue;
            }
            if !t.high_contrast {
                let mut fill_path = PathBuilder::fill();
                fill_path.add_polygon(&pts, true);
                if let Ok(path) = fill_path.build() {
                    let alpha = if hull.highlighted { 0.12 } else { 0.055 };
                    window.paint_path(path, hull.colour.opacity(alpha));
                }
            }
            let mut stroke = PathBuilder::stroke(px(if hull.highlighted { 1.4 } else { 1.0 }));
            stroke.add_polygon(&pts, true);
            if let Ok(path) = stroke.build() {
                let alpha = if t.high_contrast {
                    0.75
                } else if hull.highlighted {
                    0.45
                } else {
                    0.22
                };
                window.paint_path(path, hull.colour.opacity(alpha));
            }
        }
    }

    // 2. Member edges (quiet hairlines unless highlighted).
    let has_focus = frame.hovered.is_some() || frame.selected.is_some();
    for edge in &frame.member_edges {
        let mut p = PathBuilder::stroke(px(if edge.highlighted { 1.5 } else { 0.9 }));
        p.move_to(to_pt(edge.x0, edge.y0));
        p.line_to(to_pt(edge.x1, edge.y1));
        if let Ok(path) = p.build() {
            let alpha = if edge.highlighted {
                if t.high_contrast { 0.95 } else { 0.65 }
            } else if has_focus {
                0.08
            } else if t.high_contrast {
                0.45
            } else {
                0.24
            };
            window.paint_path(path, edge.colour.opacity(alpha));
        }
    }

    // 3. Space hierarchy arcs (solid canonical vs. dashed listed + arrowhead).
    if frame.show_hierarchy {
        for edge in &frame.space_edges {
            let ctrl = quad_arc_control(edge.x0, edge.y0, edge.x1, edge.y1, edge.has_opposite);
            // Stop the stroke cleanly outside the target silhouette so the
            // arrowhead meets the target border crisply.
            let dist = (edge.x1 - edge.x0).hypot(edge.y1 - edge.y0).max(1.0);
            let stop_t = (1.0 - (edge.target_r + 5.0) / dist).clamp(0.45, 0.95);
            let tip = eval_quad_bezier((edge.x0, edge.y0), ctrl, (edge.x1, edge.y1), stop_t);
            let tan = quad_bezier_tangent((edge.x0, edge.y0), ctrl, (edge.x1, edge.y1), stop_t);

            let width_px = if edge.canonical {
                if edge.highlighted { 2.2 } else { 1.55 }
            } else if edge.highlighted {
                1.65
            } else {
                1.15
            };
            let mut stroke = PathBuilder::stroke(px(width_px));
            if !edge.canonical {
                stroke = stroke.dash_array(&[px(4.5), px(3.5)]);
            }
            stroke.move_to(to_pt(edge.x0, edge.y0));
            // Quadratic Bézier sub-curve control point for [0..stop_t].
            let sub_ctrl = (
                edge.x0 + (ctrl.0 - edge.x0) * stop_t,
                edge.y0 + (ctrl.1 - edge.y0) * stop_t,
            );
            stroke.curve_to(to_pt(tip.0, tip.1), to_pt(sub_ctrl.0, sub_ctrl.1));

            let alpha = if edge.highlighted {
                if t.high_contrast { 1.0 } else { 0.92 }
            } else if has_focus {
                if edge.canonical { 0.18 } else { 0.11 }
            } else if t.high_contrast {
                if edge.canonical { 0.9 } else { 0.65 }
            } else if edge.canonical {
                0.62
            } else {
                0.38
            };
            let col = edge.colour.opacity(alpha);
            if let Ok(path) = stroke.build() {
                window.paint_path(path, col);
            }

            // Triangular arrowhead pointing along `tan` at `tip`.
            let arrow_len = if edge.canonical { 7.5 } else { 6.0 };
            let arrow_half = if edge.canonical { 3.6 } else { 2.8 };
            let back = (tip.0 - tan.0 * arrow_len, tip.1 - tan.1 * arrow_len);
            let perp = (-tan.1 * arrow_half, tan.0 * arrow_half);
            let mut head = PathBuilder::fill();
            head.add_polygon(
                &[
                    to_pt(tip.0, tip.1),
                    to_pt(back.0 + perp.0, back.1 + perp.1),
                    to_pt(back.0 - perp.0, back.1 - perp.1),
                ],
                true,
            );
            if let Ok(path) = head.build() {
                window.paint_path(path, col);
            }
        }
    }

    // 4. Live message comets and arrival ripples.
    if !frame.reduced_motion {
        for pulse in &frame.pulses {
            let tail_t = (pulse.t - 0.18).max(0.0);
            let hx = pulse.x0 + (pulse.x1 - pulse.x0) * pulse.t;
            let hy = pulse.y0 + (pulse.y1 - pulse.y0) * pulse.t;
            let tx = pulse.x0 + (pulse.x1 - pulse.x0) * tail_t;
            let ty = pulse.y0 + (pulse.y1 - pulse.y0) * tail_t;

            let mut streak = PathBuilder::stroke(px(2.4));
            streak.move_to(to_pt(tx, ty));
            streak.line_to(to_pt(hx, hy));
            if let Ok(path) = streak.build() {
                window.paint_path(path, pulse.colour.opacity(0.65));
            }
            let head = to_pt(hx, hy);
            let r = (3.4 * z).clamp(2.4, 5.5);
            let dot = Bounds::new(
                point(head.x - px(r), head.y - px(r)),
                size(px(r * 2.0), px(r * 2.0)),
            );
            window.paint_quad(fill(dot, pulse.colour).corner_radii(px(r)));
        }
        for ripple in &frame.ripples {
            let center = to_pt(ripple.x, ripple.y);
            let expand = (ripple.base_r + ripple.age * 16.0) * z;
            let alpha = (1.0 - ripple.age).clamp(0.0, 1.0) * 0.65;
            let box_bounds = Bounds::new(
                point(center.x - px(expand), center.y - px(expand)),
                size(px(expand * 2.0), px(expand * 2.0)),
            );
            let corner = (expand * 0.34).clamp(3.0, 12.0);
            window.paint_quad(quad(
                box_bounds,
                px(corner),
                transparent_black(),
                px(1.5),
                ripple.colour.opacity(alpha),
                BorderStyle::Solid,
            ));
        }
    }

    // 5. Nodes (People, Rooms, Spaces, Accounts).
    for node in &frame.nodes {
        let center = to_pt(node.x, node.y);
        let r = (node.radius * z).max(3.5);
        let alpha = if node.dimmed { t.fade(0.28) } else { 1.0 };
        let is_selected = frame.selected == Some(node.key);
        let is_hovered = frame.hovered == Some(node.key);

        match node.key.kind {
            NodeKind::Person => {
                let b = Bounds::new(
                    point(center.x - px(r), center.y - px(r)),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                let fill_col = node
                    .colour
                    .opacity(if node.dimmed { alpha * 0.7 } else { 0.85 });
                window.paint_quad(quad(
                    b,
                    px(r),
                    fill_col,
                    px(1.1),
                    t.surface.opacity(alpha),
                    BorderStyle::Solid,
                ));
            }
            NodeKind::Room => {
                let corner = (r * 0.32).clamp(3.0, 9.0);
                // Activity halo (layered translucent outer glow).
                let total_glow = (node.glow + node.flash * 0.45).clamp(0.0, 1.2);
                if total_glow > 0.08 && !t.high_contrast && !node.dimmed {
                    let halo_r = r + 3.5 + total_glow * 5.0 * z.clamp(0.6, 1.4);
                    let hb = Bounds::new(
                        point(center.x - px(halo_r), center.y - px(halo_r)),
                        size(px(halo_r * 2.0), px(halo_r * 2.0)),
                    );
                    window.paint_quad(
                        fill(hb, node.colour.opacity((total_glow * 0.18).min(0.26)))
                            .corner_radii(px(corner + 4.0)),
                    );
                }
                // Outer square: membership footprint.
                let outer = Bounds::new(
                    point(center.x - px(r), center.y - px(r)),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                let border_w = (1.2 + node.glow * 1.1).clamp(1.2, 2.5);
                let border_col = node
                    .colour
                    .opacity(alpha * (0.68 + node.glow * 0.32).min(1.0));
                window.paint_quad(quad(
                    outer,
                    px(corner),
                    t.surface_raised.opacity(t.fade(alpha)),
                    px(border_w),
                    border_col,
                    BorderStyle::Solid,
                ));
                // Inner thermal core: message rate (msgs/day).
                let core_r = (r * node.core_ratio).clamp(2.0, (r - 2.0).max(2.0));
                let inner = Bounds::new(
                    point(center.x - px(core_r), center.y - px(core_r)),
                    size(px(core_r * 2.0), px(core_r * 2.0)),
                );
                let core_alpha = if t.high_contrast {
                    (0.4 + node.glow * 0.55 + node.flash * 0.25).min(1.0)
                } else {
                    (0.24 + node.glow * 0.56 + node.flash * 0.3).min(0.95)
                } * alpha;
                window.paint_quad(
                    fill(inner, node.colour.opacity(core_alpha))
                        .corner_radii(px((corner * node.core_ratio).max(2.0))),
                );
                // Multi-account shared-room indicator pip (`t.link`).
                if node.multi_account {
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
                // Double-framed flat-top hexagon.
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
                    window.paint_path(path, node.colour.opacity(tint_a * alpha));
                }
                let mut outer_stroke = PathBuilder::stroke(px(1.9));
                outer_stroke.add_polygon(&outer_pts, true);
                if let Ok(path) = outer_stroke.build() {
                    window.paint_path(path, node.colour.opacity(alpha));
                }
                let inner_pts = hex_points(center, (r * 0.74).max(3.0));
                let mut inner_stroke = PathBuilder::stroke(px(1.0));
                inner_stroke.add_polygon(&inner_pts, true);
                if let Ok(path) = inner_stroke.build() {
                    window.paint_path(path, node.colour.opacity(0.55 * alpha));
                }
                // Centered monogram initial.
                if r >= 10.0 && !node.monogram.is_empty() {
                    paint_centered_text(
                        &node.monogram,
                        center,
                        (r * 0.72).clamp(9.0, 14.0),
                        FontWeight::SEMIBOLD,
                        node.colour.opacity(alpha),
                        window,
                        cx,
                    );
                }
            }
            NodeKind::Account => {
                let outer = Bounds::new(
                    point(center.x - px(r), center.y - px(r)),
                    size(px(r * 2.0), px(r * 2.0)),
                );
                let corner = (r * 0.36).clamp(3.0, 7.0);
                let border_style = if node.paused {
                    BorderStyle::Dashed
                } else {
                    BorderStyle::Solid
                };
                window.paint_quad(quad(
                    outer,
                    px(corner),
                    t.surface_raised.opacity(t.fade(alpha)),
                    px(1.9),
                    node.colour.opacity(alpha),
                    border_style,
                ));
                let inner_r = (r - 3.5).max(2.0);
                let inner = Bounds::new(
                    point(center.x - px(inner_r), center.y - px(inner_r)),
                    size(px(inner_r * 2.0), px(inner_r * 2.0)),
                );
                window.paint_quad(
                    fill(inner, node.colour.opacity(0.24 * alpha))
                        .corner_radii(px((corner - 1.5).max(2.0))),
                );
                if r >= 9.0 && !node.monogram.is_empty() {
                    paint_centered_text(
                        &node.monogram,
                        center,
                        (r * 0.76).clamp(9.0, 13.0),
                        FontWeight::BOLD,
                        t.text.opacity(alpha),
                        window,
                        cx,
                    );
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
            if node.key.kind == NodeKind::Space {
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
                let corner = if node.key.kind == NodeKind::Person {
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
        if node.pinned {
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
    }

    // 6. Collision-avoided screen-space labels.
    if frame.labels != LabelMode::None {
        paint_labels(frame, ox, oy, width, height, window, cx);
    }
}

fn paint_dot_grid(
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    cam: Camera,
    t: &Tokens,
    window: &mut Window,
) {
    let step = (36.0 * cam.zoom).clamp(20.0, 64.0);
    let start_x = cam.tx.rem_euclid(step);
    let start_y = cam.ty.rem_euclid(step);
    let col = t.divider.opacity(0.45);
    let mut y = start_y;
    while y < height {
        let mut x = start_x;
        while x < width {
            let dot = Bounds::new(point(px(ox + x), px(oy + y)), size(px(1.5), px(1.5)));
            window.paint_quad(fill(dot, col));
            x += step;
        }
        y += step;
    }
}

fn paint_labels(
    frame: &PaintFrame,
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let t = &frame.tokens;
    let cam = frame.camera;
    let z = cam.zoom;
    let mut order: Vec<usize> = (0..frame.nodes.len()).collect();
    order.sort_by(|&a, &b| frame.nodes[b].label_rank.cmp(&frame.nodes[a].label_rank));

    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
    let family = fonts::interface();
    for idx in order {
        let node = &frame.nodes[idx];
        if node.label.is_empty() {
            continue;
        }
        let is_focus = frame.selected == Some(node.key) || frame.hovered == Some(node.key);
        if frame.labels == LabelMode::Auto && !is_focus {
            match node.key.kind {
                NodeKind::Person if z < 1.35 => continue,
                NodeKind::Room if z < 0.65 && node.label_rank < 650 => continue,
                _ => {}
            }
        }
        let (sx, sy) = cam.world_to_screen(node.x, node.y);
        let r = (node.radius * z).max(4.0);
        if sx < -40.0 || sx > width + 40.0 || sy < -30.0 || sy > height + 30.0 {
            continue;
        }
        let text_str = truncate_label(&node.label, 24);
        let font_size_f = match node.key.kind {
            NodeKind::Space | NodeKind::Account => 11.5,
            NodeKind::Room => 10.5,
            NodeKind::Person => 9.5,
        };
        let weight = match node.key.kind {
            NodeKind::Space | NodeKind::Account => FontWeight::SEMIBOLD,
            _ if is_focus => FontWeight::SEMIBOLD,
            _ => FontWeight::NORMAL,
        };
        let colour = if node.dimmed {
            t.text_muted.opacity(t.fade(0.45))
        } else if is_focus || matches!(node.key.kind, NodeKind::Space | NodeKind::Account) {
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
        let lh = font_size_f + 4.0;
        let lx = sx - lw * 0.5;
        let ly = sy + r + 4.0;
        let rect = (lx - 4.0, ly - 2.0, lx + lw + 4.0, ly + lh);
        if !is_focus
            && placed.iter().any(|&(ax0, ay0, ax1, ay1)| {
                rect.0 < ax1 && rect.2 > ax0 && rect.1 < ay1 && rect.3 > ay0
            })
        {
            continue;
        }
        placed.push(rect);

        if is_focus || matches!(node.key.kind, NodeKind::Space | NodeKind::Account) {
            let pill = Bounds::new(
                point(px(ox + rect.0), px(oy + rect.1)),
                size(px(rect.2 - rect.0), px(rect.3 - rect.1)),
            );
            window.paint_quad(
                fill(
                    pill,
                    t.surface.opacity(if t.high_contrast { 0.96 } else { 0.84 }),
                )
                .corner_radii(px(4.0)),
            );
        }
        let _painted = line.paint(
            point(px(ox + lx), px(oy + ly)),
            px(lh),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

fn paint_centered_text(
    text: &str,
    center: Point<Pixels>,
    font_size_f: f32,
    weight: FontWeight,
    colour: Hsla,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let run = TextRun {
        len: text.len(),
        font: with_emoji(Font {
            weight,
            ..font(fonts::interface())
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
    let _painted = line.paint(origin, px(lh), TextAlign::Left, None, window, cx);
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

pub(super) fn room_or_space_kind(
    nodes: &[kyubi_core::network_map::GraphNode],
    id: u64,
) -> NodeKind {
    nodes
        .iter()
        .find(|n| (n.kind == NodeKind::Room || n.kind == NodeKind::Space) && n.id == id)
        .map_or(NodeKind::Room, |n| n.kind)
}
