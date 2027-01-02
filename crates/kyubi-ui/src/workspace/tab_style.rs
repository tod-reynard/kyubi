// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The looks of a tab (`appearance.shape.tab_style`, D1223): Kyubi's own, and
//! those that Windows 11, macOS, GNOME and KDE give theirs. What a tab says
//! and does is the same in all of them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Div, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, SharedString,
    Stateful, Styled as _, canvas, div, point, px, relative,
};
use kyubi_settings::groups::TabStyle;

use crate::theme::shape::{self, Corner, Depth as _};
use crate::theme::{OUTLINE, PILL, RADIUS_CONTROL, Tokens, scaled};

/// The corners of a tab as in Windows 11.
const FLUENT: Corner = Corner::Rounder(3.);
/// How far the foot of such a tab reaches beside it.
const FOOT: f32 = 6.;

/// Whether the tab that is shown lies on its bar as a pill does, and not on
/// the panel under it.
pub(super) const fn are_pills(style: TabStyle) -> bool {
    matches!(style, TabStyle::Macos | TabStyle::Adwaita)
}

/// Gives `tab`, the one at `at` of `count`, of which the one at `active` is
/// shown, the edges and the ground of its look. `group` is that of its hover.
pub(super) fn shaped(
    tab: Stateful<Div>,
    t: &Tokens,
    style: TabStyle,
    (at, active, count): (usize, usize, usize),
    group: &SharedString,
) -> Stateful<Div> {
    let shown = at == active;
    match style {
        TabStyle::Kyubi => tab
            .border_r(OUTLINE)
            .border_color(t.divider)
            .when_some(shape::tab_corners(), gpui::Styled::rounded_t),
        TabStyle::Breeze => tab
            .border_r(OUTLINE)
            .border_color(t.divider)
            .rounded_t(RADIUS_CONTROL),
        TabStyle::Fluent => tab
            .rounded_t(FLUENT)
            .when(at == 0, |d| d.ml(scaled(FOOT)))
            .when(shown, |d| {
                let ground = t.shown_tab();
                d.child(foot(ground, true)).child(foot(ground, false))
            })
            // A line only between two that are not shown.
            .when(!shown && at + 1 != active && at + 1 < count, |d| {
                d.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(relative(0.25))
                        .h(relative(0.5))
                        .w(OUTLINE.thick())
                        .bg(t.divider),
                )
            }),
        TabStyle::Macos => tab.child(pill(t, shown, PILL, true, group)),
        TabStyle::Adwaita => tab.child(pill(t, shown, Corner::Rounder(1.), false, group)),
    }
}

/// The line over the tab that is shown, in the colour of its room, its second
/// half that of its account where there is one: for tabs that have one.
pub(super) fn rule(style: TabStyle, room: Hsla, account: Option<Hsla>, p: u64) -> Option<Div> {
    let high = match style {
        TabStyle::Kyubi => 2.,
        TabStyle::Breeze => 3.,
        TabStyle::Fluent | TabStyle::Macos | TabStyle::Adwaita => return None,
    };
    let corner = match style {
        TabStyle::Breeze => Some(RADIUS_CONTROL),
        _ => shape::tab_corners(),
    };
    let half = |colour: Hsla, name: String| div().flex_1().bg(colour).debug_selector(|| name);
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            // Between the corners, where they are round.
            .when_some(corner, |d, corner| d.mx(gpui::AbsoluteLength::from(corner)))
            .h(scaled(high))
            .flex()
            .flex_row()
            .child(half(room, format!("tab-{p}-rule")))
            .children(account.map(|colour| half(colour, format!("tab-{p}-account-rule")))),
    )
}

/// What a tab lies on in a bar whose tabs are pills: `raised` from it where
/// it is shown, or a quiet ground. Another has one only under the pointer.
fn pill(t: &Tokens, shown: bool, corner: Corner, raised: bool, group: &SharedString) -> Div {
    let pill = div()
        .absolute()
        .top(scaled(3.))
        .bottom(scaled(3.))
        .left(scaled(2.))
        .right(scaled(2.))
        .rounded(corner);
    match (shown, raised) {
        (true, true) => pill
            .bg(t.surface_raised)
            .border(OUTLINE)
            .border_color(t.divider)
            .stands_out(false),
        (true, false) => pill.bg(t.selection),
        (false, _) => pill
            .bg(t.bar_hover())
            .invisible()
            .group_hover(group.clone(), gpui::Styled::visible),
    }
}

/// The foot of the tab that is shown, at its `left` or its right: what the
/// tab and the panel under it leave of a quarter of a circle.
fn foot(ground: Hsla, left: bool) -> impl IntoElement {
    let drawn = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (near, far) = if left {
                (bounds.right(), bounds.left())
            } else {
                (bounds.left(), bounds.right())
            };
            let mut path = PathBuilder::fill();
            path.move_to(point(near, bounds.top()));
            path.curve_to(point(far, bounds.bottom()), point(near, bounds.bottom()));
            path.line_to(point(near, bounds.bottom()));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, ground);
            }
        },
    );
    let foot = div().absolute().bottom(px(0.)).size(scaled(FOOT));
    let foot = if left {
        foot.left(scaled(-FOOT))
    } else {
        foot.right(scaled(-FOOT))
    };
    foot.child(drawn.size_full())
}
