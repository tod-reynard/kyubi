// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mouse wheel and the touchpad with a modifier held
//! ([D862](../../../../docs/architecture.md#decision-records)): `alt`
//! scrolls whatever is under the pointer faster, and `secondary` zooms the
//! interface as `app::ZoomIn` and `app::ZoomOut` do, wherever the pointer
//! is.
//!
//! Both are heard in the capture phase, before any list, field or picture
//! hears the event. A faster scroll is the same event sent again with a
//! longer way, so that each element scrolls as it always does.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Context, DispatchPhase, IntoElement, PlatformInput, ScrollDelta, ScrollEvent, Styled, Window,
    canvas,
};
use kyubi_core::appearance::ZoomStep;
use kyubi_settings::groups::Mouse;

use super::Workspace;

/// How far a touchpad scrolls, in pixels, for one step of the zoom. A notch
/// of a wheel is a step.
const STEP: f32 = 60.;

/// The wheel's state in the workspace.
#[derive(Default)]
pub(super) struct Wheel {
    /// How far a touchpad has scrolled since the last step of the zoom.
    scrolled: f32,
    /// Whether the event being heard is one sent again.
    again: Rc<Cell<bool>>,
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

impl Workspace {
    /// What hears the wheel before anything else does.
    pub(super) fn render_wheel(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let again = Rc::clone(&self.wheel.again);
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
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
                    // With `shift` the way is sideways, as without `alt`.
                    if !held.alt || held.control || held.platform {
                        return;
                    }
                    let factor = this
                        .read_with(cx, |this, cx| {
                            this.window_settings::<Mouse>(cx).unwrap_or_default()
                        })
                        .map_or(1, |mouse| mouse.fast_scroll.get());
                    if factor == 1 {
                        return;
                    }
                    cx.stop_propagation();
                    let event = ScrollEvent {
                        delta: longer(event.delta, factor),
                        ..event.clone()
                    };
                    let again = Rc::clone(&again);
                    window.defer(cx, move |window, cx| {
                        again.set(true);
                        window.dispatch_event(PlatformInput::Scroll(event), cx);
                        again.set(false);
                    });
                });
            },
        )
        .absolute()
        .size_0()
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
