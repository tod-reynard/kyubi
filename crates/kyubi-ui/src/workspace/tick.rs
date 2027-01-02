// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Boxes to tick, drawn one way everywhere (D1010;
//! [ui-and-keyboard.md, Selecting several](../../../../docs/ui-and-keyboard.md#selecting-several)):
//! the box itself ([`tick_box`]), the one in the margin of a list's row
//! ([`Workspace::row_tick`]), and the bar at the foot of a list that says
//! how many are ticked and what can be done to them
//! ([`Workspace::tick_bar`]).
//!
//! Which rows are ticked is the core's (`kyubi_core::ticks`). A list keeps
//! its [`kyubi_core::ticks::Ticks`] and hands this module what to draw and
//! the actions a click dispatches.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement as _, LayoutId, ParentElement as _, Pixels, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Toggled, Window, div, point, px,
};
use kyubi_core::broadcast::Checks;
use kyubi_core::ticks::{AllBox, Counts};

use super::Workspace;
use super::badges::Badged as _;
use super::key_tip::Words;
use super::timeline_view::HEADER;
use crate::a11y::{self, Pressable as _};
use crate::actions::ActivatePanel;
use crate::assets::Icon;
use crate::theme::{MARK, OUTLINE, RADIUS_SMALL, Tokens, scaled, spaced};

/// How wide the margin of a row is that its box stands in, in design
/// pixels.
pub(super) const TICK_MARGIN: f32 = 24.;

/// How wide and high a box is, in design pixels.
const BOX: f32 = 15.;

/// How far a box that is kept in sight stays from the list's edge.
const SIGHT_APART: f32 = 4.;

/// What an act is called, `label`, and to how many of `of` things it would be
/// done, where there are several.
pub(super) fn act_on_all(label: &str, may: usize, of: usize) -> String {
    if of > 1 && may == of {
        format!("{label} ({of})")
    } else {
        act_beside_count(label, may, of)
    }
}

/// The same beside a text that says how many there are: only an act that
/// leaves some out says how many it takes.
pub(super) fn act_beside_count(label: &str, may: usize, of: usize) -> String {
    if may < of {
        format!("{label} ({may} of {of})")
    } else {
        label.to_owned()
    }
}

/// How a box that stands for one thing is drawn.
pub(crate) const fn whole(on: bool) -> Checks {
    if on { Checks::All } else { Checks::None }
}

/// The square of a box to tick: empty, or filled with a check mark, or with
/// a line where only some of what it stands for is ticked. `muted` is one
/// that cannot be changed.
pub(crate) fn tick_box(t: &Tokens, checks: Checks, muted: bool) -> Div {
    let ticked = checks != Checks::None;
    let fill = if muted { t.text_disabled } else { t.accent };
    div()
        .flex_none()
        .size(scaled(BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(RADIUS_SMALL)
        .border(MARK)
        .border_color(match (ticked, muted) {
            (true, _) => fill,
            (false, true) => t.divider,
            (false, false) => t.border,
        })
        .bg(if ticked { fill } else { t.background })
        .when(checks == Checks::All, |d| d.child(Workspace::check_mark(t)))
        .when(checks == Checks::Some, |d| {
            d.child(div().w(scaled(7.)).h(scaled(2.)).bg(t.on_accent))
        })
}

/// The box in the margin of a list's row, and what a click on it does.
pub(super) struct RowTick {
    /// The panel a click brings forward first; none where the list has seen
    /// to that.
    pub panel: Option<u64>,
    /// Its accessibility ID, the row's with its part.
    pub id: String,
    /// The name of the row's group, whose hover shows the box.
    pub group: SharedString,
    /// What the row is called.
    pub label: SharedString,
    /// Whether it is ticked.
    pub on: bool,
    /// Whether anything in the list is, so that every row shows its box.
    pub any: bool,
    /// What a click does.
    pub tick: Box<dyn Action>,
    /// What a click with `shift` does.
    pub draw: Box<dyn Action>,
    /// Where it stands in the row.
    pub place: TickPlace,
}

/// Where a row's box stands, in design pixels.
#[derive(Clone, Copy)]
pub(super) struct TickPlace {
    /// How far the margin starts from the row's left edge.
    pub from: f32,
    /// How wide the margin is.
    pub width: f32,
    /// Whether the box of a row that is higher than the list stays in sight
    /// while any of the row is. Otherwise it stands in the row's middle.
    pub in_sight: bool,
}

impl TickPlace {
    /// In a list whose rows have one line.
    pub(super) const MIDDLE: Self = Self {
        from: 0.,
        width: TICK_MARGIN,
        in_sight: false,
    };
}

/// `child` in the middle of the place it is laid out in the middle of, or as
/// near to that as it can be seen whole there. It takes the child's space.
struct InSight {
    child: AnyElement,
}

/// How far a box whose middle is at `middle` has to move to lie between
/// `top` and `bottom`, `apart` from each: not at all where it does.
fn into_sight(middle: Pixels, (top, bottom): (Pixels, Pixels), apart: Pixels) -> Pixels {
    let (first, last) = (top + apart, bottom - apart);
    if first > last {
        return px(0.);
    }
    middle.max(first).min(last) - middle
}

impl Element for InSight {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let seen = window.content_mask().bounds;
        let apart = scaled(BOX / 2. + SIGHT_APART).to_pixels(window.rem_size());
        let by = into_sight(bounds.center().y, (seen.top(), seen.bottom()), apart);
        window.with_element_offset(point(px(0.), by.round()), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// Has `panel` come forward, as a press on any of its rows does.
pub(super) fn bring_forward(panel: Option<u64>, window: &mut Window, cx: &mut App) {
    if let Some(panel) = panel {
        window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
    }
}

/// The bar under a list with something ticked.
pub(super) struct TickBar<'a> {
    pub panel: u64,
    /// What the accessibility IDs of its parts start with.
    pub id: String,
    pub counts: Counts,
    /// The box and the button in words of the list: "all members shown".
    pub all: &'static str,
    /// The acts, as buttons.
    pub acts: Vec<AnyElement>,
    /// Whether the acts stand under the count, in a narrow list.
    pub narrow: bool,
    pub tick_all: &'a dyn Action,
    pub clear: &'a dyn Action,
}

impl Workspace {
    /// The box of a list's row. It fills the margin at the row's left, the
    /// whole height of it, and is seen while the row is pointed at or
    /// anything is ticked. The row is `relative`, a group by the name given,
    /// and leaves [`TICK_MARGIN`] free.
    ///
    /// It is no hint target of its own, which would put a second label on
    /// every row: the keys that tick do the same.
    pub(super) fn row_tick(&self, tick: RowTick) -> AnyElement {
        let RowTick {
            panel,
            id,
            group,
            label,
            on,
            any,
            tick,
            draw,
            place,
        } = tick;
        let square = format!("{id}.box");
        let mark = tick_box(&self.tokens, whole(on), false).debug_selector(move || square);
        let selector = id.clone();
        let press = tick.boxed_clone();
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(format!("Select {label}"))
            .aria_toggled(on.into())
            .accessibility_id(id)
            .debug_selector(move || selector.clone())
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                bring_forward(panel, window, cx);
                window.dispatch_action(press.boxed_clone(), cx);
            })
            .on_click(move |event, window, cx| {
                // The click is the box's, and not the row's too.
                cx.stop_propagation();
                let act = if event.modifiers().shift {
                    &draw
                } else {
                    &tick
                };
                bring_forward(panel, window, cx);
                window.dispatch_action(act.boxed_clone(), cx);
            })
            .cursor_pointer()
            .absolute()
            .left(scaled(place.from))
            .top_0()
            .h_full()
            .w(scaled(place.width))
            .flex()
            .justify_center()
            .items_center()
            .child({
                let mark = if any {
                    mark
                } else {
                    mark.invisible().group_hover(group, Styled::visible)
                };
                let child = mark.into_any_element();
                if place.in_sight {
                    InSight { child }.into_any_element()
                } else {
                    child
                }
            })
            .into_any_element()
    }

    /// Runs `run` with every act of the panel about one row alone, where
    /// `alone` names one by panel and key: what fills a menu.
    pub(super) fn about_alone<T>(
        &mut self,
        alone: Option<(u64, u64)>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.alone = alone;
        let done = run(self);
        self.alone = None;
        done
    }

    /// Has every act of the panel take that row alone until it is called
    /// again with none: for an entry of a menu, whose action is dispatched.
    pub(super) const fn act_alone(&mut self, alone: Option<(u64, u64)>) {
        self.alone = alone;
    }

    /// The bar at the foot of a list; none while nothing is ticked.
    pub(super) fn tick_bar(&self, bar: TickBar<'_>) -> Option<AnyElement> {
        self.bar_at(bar, false)
    }

    /// The bar in the place of a panel's title bar, and as tall. A list that
    /// keeps to its foot, as a timeline does, would move under the pointer
    /// if the bar came in below it: the second click of two on the last
    /// row's box would land on the bar.
    pub(super) fn tick_title_bar(&self, bar: TickBar<'_>) -> Option<AnyElement> {
        self.bar_at(bar, true)
    }

    fn bar_at(&self, bar: TickBar<'_>, title: bool) -> Option<AnyElement> {
        let TickBar {
            panel: p,
            id,
            counts,
            all,
            acts,
            narrow,
            tick_all,
            clear,
        } = bar;
        if counts.ticked == 0 {
            return None;
        }
        let t = &self.tokens;
        let text = count_text(counts);
        let (checks, toggled, label) = match counts.all {
            AllBox::Full => (Checks::All, Toggled::True, format!("Unselect {all}")),
            AllBox::Partial => (Checks::Some, Toggled::Mixed, format!("Select {all}")),
            AllBox::Empty => (Checks::None, Toggled::False, format!("Select {all}")),
        };
        let all_id = format!("{id}.all");
        let head = div()
            .flex_none()
            .when(narrow, Styled::w_full)
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .id(SharedString::from(all_id.clone()))
                    .role(Role::CheckBox)
                    .aria_label(label.clone())
                    .aria_toggled(toggled)
                    .debug_selector(|| all_id.clone())
                    .pressable(
                        all_id.clone(),
                        a11y::click_handler(Some(p), tick_all.boxed_clone()),
                    )
                    .key_tipped(self.badge_tip(Words::say(label), Some(p), tick_all.boxed_clone()))
                    .cursor_pointer()
                    .flex_none()
                    .size(scaled(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tick_box(t, checks, false)),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{id}.count")))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .accessibility_id(format!("{id}.count"))
                    .when(narrow, Styled::flex_1)
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(12.5))
                    .child(text.clone()),
            );
        let close = self.icon_button(
            format!("{id}.clear"),
            Icon::Close,
            "Clear the selection",
            false,
            Some(p),
            clear.boxed_clone(),
        );
        let acts = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(5.))
            .children(acts);
        Some(
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Group)
                .aria_label(text)
                .accessibility_id(id)
                .flex_none()
                .w_full()
                .px(scaled(6.))
                .flex()
                .gap(scaled(6.))
                .border_color(t.divider)
                .map(|d| {
                    if title {
                        d.min_h(scaled(HEADER)).border_b(OUTLINE)
                    } else {
                        d.py(spaced(5.)).border_t(OUTLINE)
                    }
                })
                .map(|d| {
                    if title {
                        // The title bar's own X, which closes the panel, is
                        // at the right: a second click there must not find it.
                        d.flex_row()
                            .items_center()
                            .child(head)
                            .child(close)
                            .child(acts)
                    } else if narrow {
                        d.flex_col()
                            .child(head.child(close))
                            .child(div().w_full().flex().px(scaled(5.)).child(acts))
                    } else {
                        d.flex_row()
                            .items_center()
                            .child(head)
                            .child(acts)
                            .child(close)
                    }
                })
                .into_any_element(),
        )
    }
}

/// How many are ticked, and how many of them a filter hides.
fn count_text(counts: Counts) -> String {
    if counts.hidden == 0 {
        format!("{} selected", counts.ticked)
    } else {
        format!("{} selected, {} hidden", counts.ticked, counts.hidden)
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::ticks::{AllBox, Counts};

    use super::count_text;

    #[test]
    fn the_bar_says_how_many_are_hidden() {
        let counts = |ticked, hidden| Counts {
            ticked,
            hidden,
            all: AllBox::Partial,
        };
        assert_eq!(count_text(counts(3, 0)), "3 selected");
        assert_eq!(count_text(counts(3, 1)), "3 selected, 1 hidden");
    }
}
