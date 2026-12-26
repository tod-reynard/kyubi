// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pointing at a colour in the window (`theme_editor::PointAt`, D889): what
//! is drawn in a theme's colour says so while the user points
//! ([`Shows::shows`]), the smallest such thing under the pointer is framed
//! and named, and a click selects its colour in the theme editor.
//!
//! The click reaches nothing else. Only the editor itself keeps working, so
//! that the pointing can be ended there too.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, Styled as _, Window, canvas, deferred, div,
    prelude::FluentBuilder as _, px, relative,
};
use kyubi_settings::theme::Token;

use super::{PanelKind, Workspace};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced, verdict};
use crate::views::ViewKind;

/// What the pointer is on, while the user points.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Pointed(Option<(Bounds<Pixels>, Token)>);

/// Something drawn: where, and in which colour. None for the editor.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    bounds: Bounds<Pixels>,
    token: Option<Token>,
}

/// What a window has drawn and where, in the order it was drawn.
#[derive(Clone, Default)]
pub(super) struct Spots(Rc<RefCell<Vec<Spot>>>);

thread_local! {
    /// The spots of the window being drawn, while it is pointed in.
    static DRAWN: RefCell<Option<Spots>> = const { RefCell::new(None) };
}

impl Spots {
    /// Starts a frame of the window, which is pointed in or not.
    pub(super) fn begin(&self, on: bool) {
        self.0.borrow_mut().clear();
        DRAWN.set(on.then(|| self.clone()));
    }

    /// What is at `at`.
    fn under(&self, at: Point<Pixels>) -> Option<Spot> {
        under(&self.0.borrow(), at)
    }
}

/// What says which colour it is drawn in.
pub(super) trait Shows: ParentElement + Sized {
    /// Its ground is drawn in the colour `token`.
    #[must_use]
    fn shows(self, token: Token) -> Self {
        self.children(spot(Some(token)))
    }

    /// It is the theme editor, which goes on working.
    #[must_use]
    fn keeps_the_mouse(self) -> Self {
        self.children(spot(None))
    }
}

impl<E: ParentElement> Shows for E {}

/// A layer over its parent that notes where the parent is. It paints nothing
/// and takes no input.
fn spot(token: Option<Token>) -> Option<impl IntoElement> {
    DRAWN.with_borrow(Clone::clone).map(|spots| {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let bounds = bounds.intersect(&window.content_mask().bounds);
                spots.0.borrow_mut().push(Spot { bounds, token });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    })
}

/// The thing at `at`: the editor where it is, or else the smallest.
fn under(spots: &[Spot], at: Point<Pixels>) -> Option<Spot> {
    let area = |spot: &Spot| {
        let size = spot.bounds.size;
        f32::from(size.width) * f32::from(size.height)
    };
    let here = || spots.iter().filter(|spot| spot.bounds.contains(&at));
    let editor = here().find(|spot| spot.token.is_none());
    editor
        .or_else(|| here().min_by(|a, b| area(a).total_cmp(&area(b))))
        .copied()
}

impl Workspace {
    /// Starts a frame. The pointing ends where the editor has not the focus:
    /// it was closed or left, and nothing there could end it any more.
    pub(super) fn begin_pointing(&mut self) {
        let focused = self.panel_kind(self.layout.focused_panel());
        let editor = &mut self.theme_editor;
        if focused != PanelKind::View(ViewKind::ThemeEditor) {
            editor.pointing = None;
        }
        editor.spots.begin(editor.pointing.is_some());
    }

    /// The pointer moved onto `spot`.
    fn pointer_on(&mut self, spot: Option<Spot>, cx: &mut Context<'_, Self>) {
        let on = Pointed(spot.and_then(|spot| Some((spot.bounds, spot.token?))));
        if let Some(pointing) = &mut self.theme_editor.pointing
            && *pointing != on
        {
            *pointing = on;
            cx.notify();
        }
    }

    /// What hears the mouse while the user points. It is the window's first
    /// child: GPUI asks what was painted first first, so a press reaches it
    /// before the panel under it, which would take the focus.
    pub(super) fn hear_pointing(&self, cx: &Context<'_, Self>) -> Option<impl IntoElement> {
        self.theme_editor.pointing?;
        let (ws, spots) = (cx.weak_entity(), self.theme_editor.spots.clone());
        let heard = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.set_window_cursor_style(CursorStyle::Crosshair);
                let (seen, moved) = (spots.clone(), ws.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let spot = seen.under(event.position);
                        let _gone = moved.update(cx, |this, cx| this.pointer_on(spot, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let spot = spots.under(event.position);
                    if !phase.capture() || spot.is_some_and(|spot| spot.token.is_none()) {
                        return;
                    }
                    cx.stop_propagation();
                    let token = spot.and_then(|spot| spot.token);
                    if event.button == MouseButton::Left
                        && let Some(token) = token
                    {
                        let _gone = ws.update(cx, |this, cx| {
                            this.theme_editor.pointing = None;
                            this.select_theme_line(token.name(), window, cx);
                        });
                    }
                });
            },
        );
        Some(heard.absolute().size_0())
    }

    /// The frame around what is under the pointer, with its name, over the
    /// window while the user points.
    pub(super) fn render_pointing(&self, window: &Window) -> Option<AnyElement> {
        let (bounds, token) = self.theme_editor.pointing?.0?;
        let t = verdict::legible(&self.tokens);
        // The name stands in the frame's corner that is nearer the middle of
        // the window, since it can be wider than what it names.
        let right = bounds.center().x > window.viewport_size().width / 2.;
        let name = div()
            .absolute()
            .top_0()
            .map(|d| if right { d.right_0() } else { d.left_0() })
            .px(scaled(6.))
            .py(spaced(2.))
            .whitespace_nowrap()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.surface)
            .text_color(t.text)
            .text_size(scaled(12.))
            .child(crate::paint::overlay_mark())
            .child(verdict::name(token));
        // Four bars and no border: the paint-order check cannot tell a
        // border around a thing from that thing's own, whose place is under
        // what it holds.
        let bar = || div().absolute().bg(t.focus_ring);
        let (thick, long) = (px(2.), relative(1.));
        let frame = div()
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .child(bar().top_0().left_0().w(long).h(thick))
            .child(bar().bottom_0().left_0().w(long).h(thick))
            .child(bar().top_0().left_0().w(thick).h(long))
            .child(bar().top_0().right_0().w(thick).h(long))
            .child(name);
        Some(deferred(frame).with_priority(100).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point, px, size};
    use kyubi_settings::theme::Token;

    use super::{Spot, under};

    fn spot(at: f32, side: f32, token: Option<Token>) -> Spot {
        Spot {
            bounds: Bounds::new(point(px(at), px(at)), size(px(side), px(side))),
            token,
        }
    }

    /// The smallest thing under the pointer is meant, in whatever order they
    /// were drawn, and the editor keeps its own ground.
    #[test]
    fn the_smallest_thing_is_meant_and_the_editor_is_left_alone() {
        let surface = spot(0., 100., Some(Token::Surface));
        let raised = spot(10., 20., Some(Token::SurfaceRaised));
        let editor = spot(50., 50., None);
        let button = spot(60., 5., Some(Token::Accent));
        for spots in [
            [surface, raised, editor, button],
            [button, editor, raised, surface],
        ] {
            let at = |n: f32| under(&spots, point(px(n), px(n)));
            assert_eq!(at(5.), Some(surface));
            assert_eq!(at(15.), Some(raised));
            assert_eq!(at(62.), Some(editor));
            assert_eq!(at(200.), None);
        }
    }
}
