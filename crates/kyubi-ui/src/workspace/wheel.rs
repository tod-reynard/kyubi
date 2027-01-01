// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mouse wheel and the touchpad. With a modifier held
//! ([D862](../../../../docs/architecture.md#decision-records)) `alt`
//! scrolls whatever is under the pointer faster, and `secondary` zooms the
//! interface as `app::ZoomIn` and `app::ZoomOut` do, wherever the pointer
//! is. And a notch of the wheel glides (D1040, D1041).
//!
//! All of it is heard in the capture phase, before any list, field or
//! picture hears the event. A faster scroll is the same event sent again
//! with a longer way, and a glide is the event sent again in parts, one
//! before each frame, so that each element scrolls as it always does. What
//! a frame scrolls is the core's to say (`kyubi_core::glide`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    App, Context, DispatchPhase, IntoElement, MouseDownEvent, Pixels, PlatformInput, Point,
    ScrollDelta, ScrollEvent, ScrollSource, Styled, TouchPhase, WeakEntity, Window, canvas, point,
};
use kyubi_core::appearance::ZoomStep;
use kyubi_core::glide::{Glide, Turn, UNIT, Way, step, turned};
use kyubi_settings::groups::{Appearance, Mouse};

use super::Workspace;

/// How far a touchpad scrolls, in pixels, for one step of the zoom. A notch
/// of a wheel is a step.
const STEP: f32 = 60.;

/// The wheel's state in the workspace.
pub(super) struct Wheel {
    /// How far a touchpad has scrolled since the last step of the zoom.
    scrolled: f32,
    /// Whether the event being heard is one sent again.
    again: Rc<Cell<bool>>,
    /// What is left of the wheel's notches to scroll.
    glide: Glide,
    /// Whether the next frame is asked to go on with what glides.
    due: Rc<Cell<bool>>,
    /// When the clock of the glides began: the first time it was asked.
    epoch: Cell<Option<Instant>>,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            scrolled: 0.,
            again: Rc::default(),
            glide: Glide::still(),
            due: Rc::default(),
            epoch: Cell::new(None),
        }
    }
}

impl Wheel {
    /// The time on the clock of the glides, in microseconds. In a test it
    /// is the test's clock.
    pub(super) fn now(&self, cx: &App) -> u64 {
        let now = cx.background_executor().now();
        let epoch = self.epoch.get().unwrap_or(now);
        self.epoch.set(Some(epoch));
        u64::try_from(now.saturating_duration_since(epoch).as_micros()).unwrap_or(u64::MAX)
    }

    /// Whether the next frame is asked for. GPUI has callbacks of its own
    /// for it, so a test cannot tell by their number.
    #[cfg(test)]
    pub(super) fn waits(&self) -> bool {
        self.due.get()
    }
}

/// `units` as lines or pixels.
#[expect(
    clippy::cast_precision_loss,
    reason = "a way of more than 2^24 units is longer than any list a step of it matters in"
)]
pub(super) fn from_units(units: i64) -> f32 {
    units as f32 / UNIT as f32
}

/// Lines or pixels as units.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a float outside of i64 becomes the nearest one inside, and 1024 is exact"
)]
pub(super) fn to_units(way: f32) -> i64 {
    (way * UNIT as f32).round() as i64
}

/// `delta` made `factor` times longer.
fn longer(delta: ScrollDelta, factor: u32) -> ScrollDelta {
    // The factor is at most 20, so the conversion keeps its value.
    #[expect(clippy::cast_precision_loss, reason = "the factor is at most 20")]
    let factor = factor as f32;
    match delta {
        ScrollDelta::Lines(by) => ScrollDelta::Lines(by * factor),
        ScrollDelta::Pixels(by) => ScrollDelta::Pixels(by * factor),
    }
}

/// Sends `event` to what is under the pointer, past what hears the wheel
/// first.
fn send_again(event: ScrollEvent, again: &Cell<bool>, window: &mut Window, cx: &mut App) {
    again.set(true);
    window.dispatch_event(PlatformInput::Scroll(event), cx);
    again.set(false);
}

/// Has the next frame go on with what glides in `this`, once.
fn glide_on(this: &WeakEntity<Workspace>, due: &Cell<bool>, window: &Window) {
    if due.replace(true) {
        return;
    }
    let this = this.clone();
    window.on_next_frame(move |window, cx| {
        let part = this.update(cx, |this, cx| this.glide_step(window, cx));
        let Ok(Some((Way { across, down }, again))) = part else {
            return;
        };
        // Where the pointer is and what is held now, which the window takes
        // from the event.
        let part = ScrollEvent {
            position: window.mouse_position(),
            delta: ScrollDelta::Lines(point(from_units(across), from_units(down))),
            modifiers: window.modifiers(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        };
        send_again(part, &again, window, cx);
    });
}

impl Workspace {
    /// One frame of what glides: the jump that is shown goes on, and the
    /// way the wheel scrolls in this frame is given, if any. Asks for
    /// another frame while anything is left.
    fn glide_step(
        &mut self,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<(Way, Rc<Cell<bool>>)> {
        self.wheel.due.set(false);
        self.slide_step(cx);
        let now = self.wheel.now(cx);
        let answer = step(
            self.wheel.glide,
            now,
            self.panel_under(window.mouse_position()),
        );
        self.wheel.glide = answer.glide;
        if answer.glide.moving() || self.slides.moving() {
            glide_on(&cx.weak_entity(), &self.wheel.due, window);
        }
        let some = answer.way != Way { across: 0, down: 0 };
        some.then(|| (answer.way, Rc::clone(&self.wheel.again)))
    }

    /// What hears the wheel before anything else does. Drawn in every
    /// frame, so it also asks for the next one while a jump is shown
    /// (`slide.rs`).
    pub(super) fn render_wheel(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let again = Rc::clone(&self.wheel.again);
        let due = Rc::clone(&self.wheel.due);
        let slides = self.slides.moving();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if slides {
                    glide_on(&this, &due, window);
                }
                let pressed = this.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    // Nothing moves away under a press.
                    if phase == DispatchPhase::Capture {
                        let _gone = pressed.update(cx, |this, cx| {
                            this.stop_glide();
                            this.end_slide(cx);
                        });
                    }
                });
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || again.get() {
                        return;
                    }
                    let held = event.modifiers;
                    if held.secondary(cx) && held.number_of_modifiers() == 1 {
                        let zoomed =
                            this.update(cx, |this, cx| this.zoom_by_wheel(event, window, cx));
                        if zoomed.unwrap_or(false) {
                            cx.stop_propagation();
                        }
                        return;
                    }
                    let Ok((factor, glides)) = this.update(cx, |this, cx| {
                        // The list is where the jump led before it scrolls.
                        this.end_slide(cx);
                        // With `shift` the way is sideways, as without `alt`.
                        let factor = if held.alt && !held.control && !held.platform {
                            this.window_settings::<Mouse>(cx)
                                .unwrap_or_default()
                                .fast_scroll
                                .get()
                        } else {
                            1
                        };
                        let delta = longer(event.delta, factor);
                        (factor, this.glides(delta, event.position, window, cx))
                    }) else {
                        return;
                    };
                    if glides {
                        cx.stop_propagation();
                    } else if factor != 1 {
                        cx.stop_propagation();
                        let event = ScrollEvent {
                            delta: longer(event.delta, factor),
                            ..event.clone()
                        };
                        let again = Rc::clone(&again);
                        window.defer(cx, move |window, cx| send_again(event, &again, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// `appearance.smooth_scrolling` in this window, and whether the system
    /// asks for less motion.
    pub(super) fn smooth_scrolling(&self, cx: &App) -> (bool, bool) {
        let asked = self
            .window_settings::<Appearance>(cx)
            .unwrap_or_default()
            .smooth_scrolling;
        (asked, cx.reduce_motion())
    }

    /// Takes a scroll by `delta` at `at` into the glide. Says whether it
    /// did; otherwise the event scrolls as it came. A touchpad's pixels
    /// always do, and so does all that the image viewer hears, which counts
    /// notches to zoom.
    fn glides(
        &mut self,
        delta: ScrollDelta,
        at: Point<Pixels>,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> bool {
        let ScrollDelta::Lines(lines) = delta else {
            return false;
        };
        if self.viewer.as_ref().is_some_and(|v| v.read(cx).zooms()) {
            self.stop_glide();
            return false;
        }
        let (asked, less_motion) = self.smooth_scrolling(cx);
        let answer = turned(
            self.wheel.glide,
            Turn {
                now: self.wheel.now(cx),
                over: self.panel_under(at),
                by: Way {
                    across: to_units(lines.x),
                    down: to_units(lines.y),
                },
                asked,
                less_motion,
            },
        );
        self.wheel.glide = answer.glide;
        if !answer.passes {
            glide_on(&cx.weak_entity(), &self.wheel.due, window);
        }
        !answer.passes
    }

    /// Drops what is left of the wheel's notches: a key or a mouse button
    /// was pressed.
    pub(super) fn stop_glide(&mut self) {
        self.wheel.glide = Glide::still();
    }

    /// The panel at `at` as a number for the core, 0 where there is none.
    fn panel_under(&self, at: Point<Pixels>) -> u64 {
        self.hints
            .panel_at(at)
            .map_or(0, |panel| panel.raw().saturating_add(1))
    }

    /// Zooms the interface by a step for each notch of a wheel, and for
    /// each [`STEP`] a touchpad scrolls. Whether the wheel zooms at all.
    fn zoom_by_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self
            .window_settings::<Mouse>(cx)
            .unwrap_or_default()
            .wheel_zoom
        {
            return false;
        }
        self.wheel.scrolled += match event.delta {
            ScrollDelta::Lines(lines) if lines.y == 0. => 0.,
            ScrollDelta::Lines(lines) => STEP.copysign(lines.y),
            ScrollDelta::Pixels(by) => f32::from(by.y),
        };
        if self.wheel.scrolled.abs() >= STEP {
            let step = if self.wheel.scrolled > 0. {
                ZoomStep::In
            } else {
                ZoomStep::Out
            };
            self.wheel.scrolled = 0.;
            self.zoom_by(step, window, cx);
        }
        true
    }
}
