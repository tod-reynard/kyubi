// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's outermost pixels (D812;
//! [ui-and-keyboard.md, Thrown to the edge](../../../docs/ui-and-keyboard.md#thrown-to-the-edge)).
//! In a window that fills the screen, the screen's edge stops a pointer that
//! is thrown at it, so what stands there needs no aim. That only holds if
//! the last pixel is part of it, and almost nothing is drawn out to there: a
//! tab group has its frame, a scroll bar's thumb and a button their space.
//!
//! So a press, a move or a wheel in a narrow band along the window's left,
//! right and bottom edges acts as one just inside the band does: it is
//! stopped before anything hears it and sent again from there. What is under
//! the pointer lights up, says its tooltip and takes the press as if the
//! pointer were on it, in every panel and without a rule of its own.
//!
//! The window bar is left out. Windows asks what is under the pointer there
//! before it sends a press, so a press that is stopped would move no window
//! and close none; the bar's own controls are as high as the bar instead
//! ([`super::chrome`]). While the media viewer covers the bar there is
//! nothing of the system's there, and the top edge has a band too.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Decorations, IntoElement, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollEvent, Styled as _, Window, canvas, point, px,
};

use super::chrome::WINDOW_BAR;
use crate::theme::scaled;

/// How deep the bands are, as [`scaled`] takes it: past a tab group's frame
/// and the space round the account at the navigator's corner, and past the
/// space beside, under and over a button.
const LEFT: f32 = 9.;
const RIGHT: f32 = 8.;
const BOTTOM: f32 = 6.;
const TOP: f32 = 8.;
/// The least and the most the right band is deep, in pixels at any zoom.
/// A scroll bar's thumb takes a press from 5 to 21 pixels off the edge, and
/// gpui-component does not scale it.
const RIGHT_LEAST: Pixels = px(6.);
const RIGHT_MOST: Pixels = px(20.);

/// The bands of one frame, in window coordinates.
#[derive(Clone, Copy, Debug)]
struct Bands {
    /// All of what the window shows.
    all: Bounds<Pixels>,
    /// What is no band's. What is above it and below `from` is one.
    inside: Bounds<Pixels>,
    /// Where the bands start at the top: under the window bar.
    from: Pixels,
}

impl Bands {
    /// The bands of a window that shows `all`; `covered` says that the media
    /// viewer covers the window bar.
    fn new(all: Bounds<Pixels>, covered: bool, window: &Window) -> Self {
        // A side that another window or the screen's edge does not hold is
        // where a frame drawn by the app itself resizes the window.
        let held = match window.window_decorations() {
            Decorations::Server => gpui::Tiling::tiled(),
            Decorations::Client { tiling } => tiling,
        };
        let deep = |held: bool, by: f32| {
            if held {
                scaled(by).to_pixels(window.rem_size())
            } else {
                Pixels::ZERO
            }
        };
        let right = if held.right {
            deep(true, RIGHT).clamp(RIGHT_LEAST, RIGHT_MOST)
        } else {
            Pixels::ZERO
        };
        let (from, top) = if covered {
            (all.top(), all.top() + deep(held.top, TOP))
        } else {
            let bar = all.top() + deep(true, WINDOW_BAR);
            (bar, bar)
        };
        Self {
            all,
            inside: Bounds::from_corners(
                point(all.left() + deep(held.left, LEFT), top),
                point(
                    all.right() - right,
                    all.bottom() - deep(held.bottom, BOTTOM),
                ),
            ),
            from,
        }
    }

    /// Where a pointer at `at` acts, if it is in a band.
    fn inward(&self, at: Point<Pixels>) -> Option<Point<Pixels>> {
        if !self.all.contains(&at) || at.y < self.from {
            return None;
        }
        // The far sides of bounds are not part of them.
        let last = self.inside.bottom_right() - point(px(0.5), px(0.5));
        let acts = point(
            at.x.min(last.x).max(self.inside.left()),
            at.y.min(last.y).max(self.inside.top()),
        );
        (acts != at).then_some(acts)
    }
}

/// Hears the pointer before anything else in the window and moves it out of
/// the bands. `began` is kept between frames: whether the button that is
/// down was pressed in a band. While one is down that was not, only what is
/// dragged and dropped is moved, so that a tab let go at the very edge lands
/// there: a selection of text goes on where the pointer is.
pub(super) fn edges(covered: bool, began: Rc<Cell<bool>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let bands = Bands::new(bounds, covered, window);
            let of_press = Rc::clone(&began);
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                let to = bands.inward(event.position);
                // The press sent again is in no band, and is still the one
                // that began in one.
                if to.is_some() || !SENT.get() {
                    of_press.set(to.is_some());
                }
                if let Some(position) = to {
                    let event = event.clone();
                    let event = MouseDownEvent { position, ..event };
                    again(PlatformInput::MouseDown(event), window, cx);
                }
            });
            let of_move = Rc::clone(&began);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let moves = event.pressed_button.is_none() || of_move.get() || cx.has_active_drag();
                if phase.capture()
                    && moves
                    && window.captured_hitbox().is_none()
                    && let Some(position) = bands.inward(event.position)
                {
                    let event = event.clone();
                    let event = MouseMoveEvent { position, ..event };
                    again(PlatformInput::MouseMove(event), window, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture()
                    && began.get()
                    // GPUI ends a drag and gives a captured pointer back as
                    // soon as it hears the button go up: one sent again would
                    // come too late.
                    && !cx.has_active_drag()
                    && window.captured_hitbox().is_none()
                    && let Some(position) = bands.inward(event.position)
                {
                    let event = event.clone();
                    let event = MouseUpEvent { position, ..event };
                    again(PlatformInput::MouseUp(event), window, cx);
                }
            });
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase.capture()
                    && let Some(position) = bands.inward(event.position)
                {
                    let event = event.clone();
                    let event = ScrollEvent { position, ..event };
                    again(PlatformInput::Scroll(event), window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

thread_local! {
    /// Whether the event being heard is one [`again`] sent.
    static SENT: Cell<bool> = const { Cell::new(false) };
}

/// Stops the event being heard and sends `event` in its place, once this one
/// is over: GPUI has the window's listeners in hand until then.
fn again(event: PlatformInput, window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    window.defer(cx, move |window, cx| {
        SENT.set(true);
        window.dispatch_event(event, cx);
        SENT.set(false);
    });
}
