// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas of the network map: an entity of its own, and what the mouse
//! does on it. What it shows is drawn in [`super::draw`].

use std::rc::Rc;

use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, SharedString, Styled as _, WeakEntity, Window, canvas, div,
};
use kyubi_core::network_map::NodeKind;

use super::draw::{ShownLabels, paint_map};
use super::{NodeDrag, PanDrag};
use crate::workspace::Workspace;

/// Dedicated GPUI view entity for the 2D network map canvas so animation ticks,
/// hovering, panning, and zooming repaint only the canvas subtree.
pub(super) struct NetworkMapCanvas {
    workspace: WeakEntity<Workspace>,
    panel: u64,
    /// Labels drawn on the previous frame; win placement ties to prevent flicker.
    shown_labels: ShownLabels,
}

impl NetworkMapCanvas {
    pub(super) fn new(workspace: WeakEntity<Workspace>, panel: u64) -> Self {
        Self {
            workspace,
            panel,
            shown_labels: ShownLabels::default(),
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
                paint_map(&ws_paint, &shown_labels, bounds, window, cx);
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
        self.leave_find(window, cx);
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
                self.network_map.fitted_once = true;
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
                self.settle_or_animate_network(cx);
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
                self.settle_or_animate_network(cx);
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
        self.network_map.fitted_once = true;
        cx.stop_propagation();
        self.notify_network_canvas(cx);
        // Only repaint the Workspace HUD if the displayed zoom percentage changed.
        if self.network_map.camera.zoom_pct() != prev_pct {
            cx.notify();
        }
    }
}
