// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The open list of a setting's values, which the settings editor and the
//! theme editor draw over everything else, with a field to find one by
//! typing where the list is long.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, ClickEvent, Entity, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Pixels, Role, SharedString, Size,
    StatefulInteractiveElement as _, Styled as _, Window, anchored, deferred, div, point, px,
};
use gpui_base::input::{Input, InputState};
use kyubi_settings::shape::Choice;

use crate::a11y::Pressable as _;
use crate::actions::ActivatePanel;
use crate::assets::{Icon, icon};
use crate::live_region;
use crate::scroll::scrolled;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled, shape::Depth as _, spaced,
};

/// How wide a drop-down list's box and a field are.
pub(crate) const FIELD: f32 = 300.;
/// The tallest an open list of values grows before it scrolls.
const CHOICES: f32 = 320.;

/// A press that brings the editor forward and dispatches `actions` in
/// turn, and that the row around the control does not see.
pub(crate) fn press(
    panel: u64,
    actions: Vec<Box<dyn Action>>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
        for action in &actions {
            window.dispatch_action(action.boxed_clone(), cx);
        }
    }
}

/// An open list of values.
pub(crate) struct ChoiceList<'a> {
    /// The editor's panel.
    pub panel: u64,
    /// What the accessibility IDs of its parts begin with.
    pub base: String,
    /// The setting's title.
    pub title: &'a str,
    /// The value the setting has.
    pub current: &'a str,
    /// The values to choose from: those that fit what is typed.
    pub fits: Vec<&'a Choice>,
    /// Which of them is selected.
    pub at: usize,
    /// The field that finds one, in its key context.
    pub field: Option<(&'static str, &'a Entity<InputState>)>,
    /// What is drawn after a value's name, such as a theme's colours.
    pub mark: Option<&'a dyn Fn(&Choice) -> AnyElement>,
    /// What a press on a value does.
    pub pick: &'a dyn Fn(&Choice) -> Box<dyn Action>,
    /// What a press outside the list does.
    pub cancel: &'a dyn Fn() -> Box<dyn Action>,
}

impl ChoiceList<'_> {
    /// The list, under the box that is its parent. A press outside it closes
    /// it and does nothing else.
    pub(crate) fn render(self, t: &Tokens, size: Size<Pixels>) -> AnyElement {
        let (p, base, at) = (self.panel, &self.base, self.at);
        let (current, fits) = (self.current, &self.fits);
        let count = fits.len();
        let entries = fits.iter().enumerate().map(|(i, choice)| {
            let selected = i == at;
            div()
                .id(SharedString::from(format!(
                    "setting-choice-{p}-{}",
                    choice.value
                )))
                .role(Role::ListBoxOption)
                .aria_label(choice.label.clone())
                .aria_description(choice.description.clone())
                .aria_selected(selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("{base}.choice.{}", choice.value),
                    press(p, vec![(self.pick)(choice)]),
                )
                .cursor_pointer()
                .px(scaled(8.))
                .py(spaced(5.))
                .rounded(RADIUS_CONTROL)
                .flex()
                .flex_row()
                .items_start()
                .gap(scaled(7.))
                .map(|d| {
                    if selected {
                        d.bg(t.selection)
                    } else {
                        d.hover(|d| d.bg(t.hover))
                    }
                })
                .child(div().flex_none().w(scaled(13.)).pt(spaced(3.)).children(
                    (choice.value == current).then(|| icon(Icon::Check, 12.).text_color(t.link)),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(choice.label.clone())
                        .when(!choice.description.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(scaled(11.5))
                                    .text_color(t.text_muted)
                                    .child(choice.description.clone()),
                            )
                        }),
                )
                .children(
                    self.mark
                        .map(|mark| div().flex_none().pt(scaled(3.)).child(mark(choice))),
                )
        });
        // The focus is the editor's, and a list drawn over everything else
        // is no part of it in the tree, so the choice is spoken.
        let chosen = live_region::selection(
            "kyubi.panel.settings.choice",
            fits.get(at).map(|choice| choice.label.as_ref()),
            at,
            count,
        );
        let cancel = (self.cancel)();
        let backdrop = div().w(size.width).h(size.height).occlude().on_mouse_down(
            MouseButton::Left,
            move |_, window, cx| {
                window.dispatch_action(cancel.boxed_clone(), cx);
            },
        );
        let list = div()
            .id(SharedString::from(format!("setting-choices-{p}")))
            .role(Role::ListBox)
            .aria_label(format!("Values of {}", self.title))
            .accessibility_id(format!("{base}.choices"))
            .flex()
            .flex_col()
            .p(scaled(4.))
            .text_size(scaled(13.))
            .text_color(t.text)
            .children(entries)
            .when(count == 0, |d| {
                d.child(
                    div()
                        .px(scaled(8.))
                        .py(spaced(5.))
                        .text_color(t.text_muted)
                        .child("Nothing fits what you typed"),
                )
            });
        // The field stands above what scrolls.
        let field = self.field.map(|(context, input)| {
            div()
                .key_context(context)
                .flex_none()
                .h(scaled(31.))
                .px(scaled(10.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(7.))
                .border_b(OUTLINE)
                .border_color(t.border)
                .text_size(scaled(13.))
                .child(icon(Icon::Search, 13.).text_color(t.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(Input::new(input)),
                )
        });
        let frame = div().max_h(scaled(CHOICES));
        let menu = div()
            .occlude()
            .child(crate::paint::overlay_mark())
            .w(scaled(FIELD + 60.))
            .rounded(RADIUS_OVERLAY)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.overlay)
            .floats()
            .children(chosen)
            .children(field)
            .child(scrolled(format!("setting-choices-{p}-scroll"), frame, list).follow(Some(at)));
        div()
            .absolute()
            .top(scaled(30.))
            .left_0()
            .child(
                deferred(anchored().position(point(px(0.), px(0.))).child(backdrop))
                    .with_priority(1),
            )
            .child(
                deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu))
                    .with_priority(2),
            )
            .into_any_element()
    }
}
