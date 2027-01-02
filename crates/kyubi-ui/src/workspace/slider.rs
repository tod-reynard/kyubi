// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A slider that the mouse drags and a screen reader steps. It knows places
//! on its track only, in thousandths; what number a place stands for is its
//! owner's, by the core.
//!
//! The theme editor's sliders (`theme_editor_view.rs`), whose tracks are
//! painted in colours, came first and are their own.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AccessibleAction, App, Bounds, Hsla, InteractiveElement as _, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, fill, point, px, size,
};
use kyubi_core::map_controls::WHOLE;

use crate::a11y::Pressable as _;
use crate::theme::{FOCUS, RADIUS_CONTROL, Tokens, scaled};

/// How wide the thumb is, in design pixels.
const THUMB: f32 = 8.;

/// Which slider of a view the mouse holds, by its accessibility ID, and how far
/// from the thumb's middle.
pub(super) type Held = Rc<RefCell<Option<(String, Pixels)>>>;

/// What is done with a place, in thousandths of the track.
type Placed = Rc<dyn Fn(u32, &mut Window, &mut App)>;
/// What is done with a step a screen reader asks for, up or down.
type Stepped = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// What a press that did not move the thumb does beside that.
type Picked = Rc<dyn Fn(&mut Window, &mut App)>;

/// A slider, as it is now.
pub(super) struct Slider {
    /// Its accessibility ID, with nothing of Matrix in it.
    pub(super) id: String,
    pub(super) label: SharedString,
    /// The number it stands at, its least and its greatest.
    pub(super) numbers: [u32; 3],
    /// Where the thumb is, in thousandths of the track.
    pub(super) place: u32,
    /// The number in words, with its unit.
    pub(super) value: SharedString,
    /// Whether the keys move it.
    pub(super) keyed: bool,
    pub(super) held: Held,
    pub(super) placed: Placed,
    pub(super) stepped: Stepped,
    /// Gives it the keys.
    pub(super) picked: Picked,
}

/// The place of `x` on a track drawn at `bounds`, whose ends are where the
/// thumb's middle can be.
fn place_at(x: Pixels, bounds: Bounds<Pixels>, thumb: Pixels) -> u32 {
    let way = (bounds.size.width - thumb).max(px(1.));
    let share = ((x - bounds.left() - thumb * 0.5) / way).clamp(0., 1.);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a share from 0 to 1 of a thousand is rounded"
    )]
    let place = (share * WHOLE as f32).round() as u32;
    place
}

/// The place of the thumb's middle for `place`: the other way round.
fn middle_of(place: u32, bounds: Bounds<Pixels>, thumb: Pixels) -> Pixels {
    let way = (bounds.size.width - thumb).max(px(1.));
    #[expect(
        clippy::cast_precision_loss,
        reason = "at most a thousand, and only where a thumb is drawn"
    )]
    let share = place.min(WHOLE) as f32 / WHOLE as f32;
    bounds.left() + thumb * 0.5 + way * share
}

/// Paints the track, full up to the thumb, and the thumb.
fn paint(bounds: Bounds<Pixels>, place: u32, t: [Hsla; 4], window: &mut Window) {
    let [full, rest, ink, edge] = t;
    let rem = window.rem_size();
    let (thumb, thick) = (
        scaled(THUMB).to_pixels(rem),
        scaled(5.).to_pixels(rem).max(px(2.)),
    );
    let left = middle_of(place, bounds, thumb) - thumb * 0.5;
    let top = bounds.center().y - thick * 0.5;
    let bar = |from: Pixels, to: Pixels| {
        Bounds::new(point(from, top), size((to - from).max(px(0.)), thick))
    };
    let round = thick * 0.5;
    window.paint_quad(fill(bar(bounds.left(), bounds.right()), rest).corner_radii(round));
    window.paint_quad(fill(bar(bounds.left(), left + thumb * 0.5), full).corner_radii(round));
    let high = scaled(15.).to_pixels(rem).min(bounds.size.height);
    let whole = Bounds::new(
        point(left, bounds.center().y - high * 0.5),
        size(thumb, high),
    );
    window.paint_quad(fill(whole, edge).corner_radii(px(3.)));
    window.paint_quad(fill(whole.inset(px(1.5)), ink).corner_radii(px(2.)));
}

/// Draws `slider`, as wide as it may be.
pub(super) fn slider(slider: Slider, t: &Tokens) -> Stateful<gpui::Div> {
    let Slider {
        id,
        label,
        numbers: [now, least, most],
        place,
        value,
        keyed,
        held,
        placed,
        stepped,
        picked,
    } = slider;
    let colours = [t.link, t.divider, t.text, t.surface];
    let own = id.clone();
    let painted = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            paint(bounds, place, colours, window);
            let thumb = scaled(THUMB).to_pixels(window.rem_size());
            let (down, name, press) = (Rc::clone(&held), own.clone(), Rc::clone(&placed));
            let middle = middle_of(place, bounds, thumb);
            let up = Rc::clone(&held);
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                if phase.capture() {
                    *up.borrow_mut() = None;
                }
            });
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window)
                {
                    // Taking hold of the thumb moves nothing.
                    let off = event.position.x - middle;
                    let on_thumb = off.abs() <= thumb * 0.5;
                    let off = if on_thumb { off } else { px(0.) };
                    *down.borrow_mut() = Some((name.clone(), off));
                    if !on_thumb {
                        press(place_at(event.position.x, bounds, thumb), window, cx);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let off = match held.borrow().as_ref() {
                    Some((id, off)) if *id == own && phase.capture() => *off,
                    _ => return,
                };
                if event.pressed_button == Some(MouseButton::Left) {
                    placed(place_at(event.position.x - off, bounds, thumb), window, cx);
                } else {
                    // Let go where no window heard of it.
                    *held.borrow_mut() = None;
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let (more, less) = (Rc::clone(&stepped), stepped);
    div()
        .id(SharedString::from(id.clone()))
        .role(Role::Slider)
        .aria_label(label)
        .aria_value(value)
        .aria_numeric_value(f64::from(now))
        .aria_min_numeric_value(f64::from(least))
        .aria_max_numeric_value(f64::from(most))
        .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
            more(true, window, cx);
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
            less(false, window, cx);
        })
        .pressable(id, move |_, window, cx| picked(window, cx))
        .cursor_pointer()
        .relative()
        .flex_1()
        .min_w(scaled(60.))
        .h(scaled(22.))
        .rounded(RADIUS_CONTROL)
        .border(FOCUS)
        .border_color(if keyed {
            t.focus_ring
        } else {
            gpui::transparent_black()
        })
        .child(painted)
}
