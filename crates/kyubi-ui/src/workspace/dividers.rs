// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Split dividers (D25;
//! [ui-and-keyboard.md, Accessibility](../../../docs/ui-and-keyboard.md#accessibility)).
//! Each divider between two children of a split is an accessibility
//! `Splitter` whose value is the weight of the child before it, as a
//! percentage of the split. Its Increment, Decrement and `SetValue` each
//! dispatch `tab_group::ResizeSplit`, which names the split and the child,
//! and whose handler makes one core `resize` edit; the core clamps.
//!
//! UI Automation offers a `Splitter` only `RangeValue`, so on Windows xa11y's
//! increment and decrement would arrive as `SetValue` of the published value
//! plus or minus the published step (xa11y-windows 0.16.2 `uia.rs`), but
//! none arrives: AccessKit reports a `Splitter`'s `RangeValue` read-only, and
//! UI Automation refuses `SetValue` before it reaches these handlers (Q314,
//! AccessKit issue 866). AT-SPI sends Increment and Decrement as actions, or
//! `SetValue` through its Value interface. `SetValue` converts the requested percentage to basis points
//! and asks for the difference: a unit conversion of the input, as a
//! mouse drag's pixel delta is (D15's geometry exception), with the
//! clamping left to the core.
//!
//! The mouse drags a divider, and the inner edge of a dock, by a handle
//! wider than the line drawn (D161). Each move of the pointer is read
//! against where the split or the dock is drawn in that frame, never
//! against where the drag began, and makes one core `resize` or
//! `resize_dock` edit, which clamps. A handle is the pointer's alone and
//! has no role: the `Splitter` and the resize keys do the same without it.

use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, DragMoveEvent, Empty, Orientation,
    Pixels, Point, Role, SharedString, Stateful, Window,
};
use gpui::{div, prelude::*, px, relative};
use kyubi_core::layout::{Axis, NodeId, NodeView, Region, WEIGHT_TOTAL};

use super::{RESIZE_STEP, Workspace, node_name, region_name};
use crate::actions::ResizeSplit;

/// How wide the part of a divider that takes the pointer is, in pixels.
const HANDLE: f32 = 7.;
/// How wide a dock's handle is. It lies inside the dock, over the edge of
/// what the dock shows, so it is narrower.
const DOCK_HANDLE: f32 = 5.;
/// How wide the line is that a handle shows while the pointer is on it.
const HANDLE_LINE: f32 = 2.;
/// The height of one line of text in rems, by which the bottom dock is
/// measured.
pub(super) const LINE_REMS: f32 = 1.5;

/// What a drag of a handle resizes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Resizing {
    /// The children on either side of the divider after child `child` of
    /// split `split`.
    Divider {
        /// The split.
        split: NodeId,
        /// The child before the divider.
        child: usize,
    },
    /// A dock, by its inner edge.
    Dock(Region),
}

/// A finite number of pixels, or of weight, as a whole number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "an f32 cast to i64 saturates, and the core clamps what it is given"
)]
fn whole(value: f32) -> i64 {
    value.round() as i64
}

/// The weight up to and with the child before a divider that would put the
/// divider under the pointer: `at` pixels into a split `length` long, with
/// `before` of its `dividers` dividers before this one (EX-1).
fn weight_at(at: f32, length: f32, before: usize, dividers: usize, total: u32) -> Option<i64> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a split has a handful of children and a weight of at most 10 000, exact in f32"
    )]
    let (before, dividers, total) = (before as f32, dividers as f32, total as f32);
    let shared = length - dividers;
    (shared > 0.).then(|| whole((at - before - 0.5) / shared * total))
}

/// The size a dock would have with its inner edge under the pointer, in
/// the dock's text units: em for a side dock, lines for the bottom dock
/// (EX-1).
fn dock_size_at(dock: Region, at: Point<Pixels>, bounds: Bounds<Pixels>, rem: Pixels) -> i64 {
    let rem = f32::from(rem).max(1.);
    let (distance, unit) = match dock {
        Region::Left => (at.x - bounds.left(), rem),
        Region::Bottom => (bounds.bottom() - at.y, rem * LINE_REMS),
        Region::Right | Region::Centre => (bounds.right() - at.x, rem),
    };
    whole(f32::from(distance) / unit)
}

/// Basis points in one percent of a split.
const PER_PERCENT: u32 = WEIGHT_TOTAL / 100;

impl Workspace {
    /// The divider after child `child` of split `split`, whose weight is
    /// `weight`.
    pub(super) fn render_divider(
        &self,
        split: NodeId,
        axis: Axis,
        child: usize,
        weight: u32,
    ) -> AnyElement {
        let name = node_name(split);
        // A side-by-side split's divider is a vertical line between columns.
        let (orientation, between) = match axis {
            Axis::Horizontal => (Orientation::Vertical, "columns"),
            Axis::Vertical => (Orientation::Horizontal, "rows"),
        };
        let step = RESIZE_STEP / PER_PERCENT;
        let divider = div()
            .id(SharedString::from(format!("divider-{name}-{child}")))
            .role(Role::Splitter)
            .aria_label(format!(
                "Divider between {between} {} and {}",
                child + 1,
                child + 2
            ))
            .accessibility_id(format!("kyubi.split.{name}.divider.{child}"))
            .aria_orientation(orientation)
            .aria_numeric_value(f64::from(weight) / f64::from(PER_PERCENT))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value_step(f64::from(step))
            .on_a11y_action(
                AccessibleAction::Increment,
                resize_by(name.clone(), child, i64::from(RESIZE_STEP)),
            )
            .on_a11y_action(
                AccessibleAction::Decrement,
                resize_by(name.clone(), child, -i64::from(RESIZE_STEP)),
            )
            .on_a11y_action(AccessibleAction::SetValue, move |data, window, cx| {
                let Some(accesskit::ActionData::NumericValue(percent)) = data else {
                    return;
                };
                if !percent.is_finite() {
                    return;
                }
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "a finite f64 cast to i64 saturates, and the core clamps the delta"
                )]
                let wanted = (percent * f64::from(PER_PERCENT)).round() as i64;
                let delta = wanted - i64::from(weight);
                window.dispatch_action(
                    Box::new(ResizeSplit {
                        split: name.clone(),
                        child,
                        delta,
                    }),
                    cx,
                );
            })
            .flex_none()
            .bg(self.tokens.divider);
        match axis {
            Axis::Horizontal => divider.w(px(1.)).h_full(),
            Axis::Vertical => divider.h(px(1.)).w_full(),
        }
        .into_any_element()
    }

    /// The part of the divider after child `child` of `split` that the mouse
    /// drags, to be laid over the split after its children: `up_to` is the
    /// weight of the children before the divider, of `total`, and
    /// `dividers` how many dividers the split has.
    pub(super) fn divider_handle(
        &self,
        split: NodeId,
        axis: Axis,
        child: usize,
        (up_to, total): (u32, u32),
        dividers: usize,
    ) -> AnyElement {
        let name = node_name(split);
        // The children share what the dividers leave of the split, so the
        // divider stands at its share of that, past the dividers before it.
        #[expect(
            clippy::cast_precision_loss,
            reason = "a split has a handful of children and a weight of at most 10 000, exact in f32"
        )]
        let (share, before, dividers) = (
            up_to as f32 / total.max(1) as f32,
            child as f32,
            dividers as f32,
        );
        let offset = px((HANDLE - 1.).mul_add(-0.5, share.mul_add(-dividers, before)));
        let handle = self.handle(
            format!("divider-handle-{name}-{child}"),
            Resizing::Divider { split, child },
            axis,
        );
        match axis {
            Axis::Horizontal => handle
                .top_0()
                .h_full()
                .w(px(HANDLE))
                .left(relative(share))
                .ml(offset),
            Axis::Vertical => handle
                .left_0()
                .w_full()
                .h(px(HANDLE))
                .top(relative(share))
                .mt(offset),
        }
        .into_any_element()
    }

    /// The part of dock `dock` that the mouse drags: its inner edge.
    pub(super) fn dock_handle(&self, dock: Region) -> AnyElement {
        let axis = match dock {
            Region::Bottom => Axis::Vertical,
            _ => Axis::Horizontal,
        };
        let handle = self.handle(
            format!("dock-handle-{}", region_name(dock)),
            Resizing::Dock(dock),
            axis,
        );
        match dock {
            Region::Bottom => handle.top_0().left_0().w_full().h(px(DOCK_HANDLE)),
            Region::Left => handle.top_0().right_0().h_full().w(px(DOCK_HANDLE)),
            _ => handle.top_0().left_0().h_full().w(px(DOCK_HANDLE)),
        }
        .into_any_element()
    }

    /// A handle that drags `what` along `axis`. It takes the pointer from
    /// what lies under it and shows a line while the pointer is on it.
    fn handle(&self, id: String, what: Resizing, axis: Axis) -> Stateful<Div> {
        let accent = self.tokens.accent;
        let group = SharedString::from(format!("{id}-hover"));
        let line = div()
            .invisible()
            .group_hover(group.clone(), Styled::visible)
            .bg(accent);
        let selector = id.clone();
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector.clone())
            .group(group)
            .absolute()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match axis {
                Axis::Horizontal => d
                    .cursor_col_resize()
                    .child(line.h_full().w(px(HANDLE_LINE))),
                Axis::Vertical => d
                    .cursor_row_resize()
                    .child(line.w_full().h(px(HANDLE_LINE))),
            })
            .on_drag(what, |_, _, _, cx: &mut App| cx.new(|_| Empty))
    }

    /// Lets the dividers of `split`, drawn as `drawn`, follow a drag of
    /// their handles.
    pub(super) fn split_drags(
        split: NodeId,
        drawn: Stateful<Div>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        drawn.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<Resizing>, _, cx| {
                if let Resizing::Divider { split: of, child } = *event.drag(cx)
                    && of == split
                {
                    this.drag_divider(split, child, event.event.position, event.bounds, cx);
                }
            }),
        )
    }

    /// Lets dock `dock`, drawn as `drawn`, follow a drag of its edge.
    pub(super) fn dock_drags(
        dock: Region,
        drawn: Stateful<Div>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        drawn.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<Resizing>, window, cx| {
                if *event.drag(cx) == Resizing::Dock(dock) {
                    let rem = window.rem_size();
                    let wanted = dock_size_at(dock, event.event.position, event.bounds, rem);
                    this.drag_dock(dock, wanted, cx);
                }
            }),
        )
    }

    /// Moves the divider after child `child` of `split`, which is drawn at
    /// `bounds`, under the pointer at `at`, as far as the core lets it.
    fn drag_divider(
        &mut self,
        split: NodeId,
        child: usize,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(NodeView::Split { axis, weights, .. }) = self.layout.node(split) else {
            return;
        };
        let (at, length) = match axis {
            Axis::Horizontal => (at.x - bounds.left(), bounds.size.width),
            Axis::Vertical => (at.y - bounds.top(), bounds.size.height),
        };
        let total: u32 = weights.iter().sum();
        let up_to: u32 = weights.iter().take(child + 1).sum();
        let dividers = weights.len().saturating_sub(1);
        let Some(wanted) = weight_at(at.into(), length.into(), child, dividers, total) else {
            return;
        };
        let delta = wanted - i64::from(up_to);
        if delta != 0 && self.layout.resize(split, child, delta).is_ok() {
            self.resized(cx);
        }
    }

    /// Gives dock `dock` the size `wanted`, as far as the core lets it. A
    /// dock that no longer fits beside the centre yields and is drawn over
    /// it, or not at all (LT-23), which would take the edge away from under
    /// the pointer, or another dock out of the window: the drag stops at the
    /// last size at which the core still draws each dock it drew beside the
    /// centre.
    fn drag_dock(&mut self, dock: Region, wanted: i64, cx: &mut Context<'_, Self>) {
        let before = self.layout.dock_size(dock);
        let beside = self.docks_beside_the_centre();
        if self
            .layout
            .resize_dock(dock, wanted - i64::from(before))
            .is_err()
        {
            return;
        }
        let one_yields = |this: &Self| {
            let now = this.docks_beside_the_centre();
            beside.iter().zip(now).any(|(was, is)| *was && !is)
        };
        while self.layout.dock_size(dock) > before && one_yields(self) {
            if self.layout.resize_dock(dock, -1).is_err() {
                break;
            }
        }
        if self.layout.dock_size(dock) != before {
            self.resized(cx);
        }
    }

    /// Which of the left, the right and the bottom dock the core draws
    /// beside the centre, taking room from it, in the last frame's window.
    fn docks_beside_the_centre(&self) -> [bool; 3] {
        let (em, lines) = self.window_units;
        let drawn = self.layout.dock_extents(em, lines);
        [drawn.left, drawn.right, drawn.bottom].map(|d| d.size > 0 && !d.overlay)
    }

    /// A drag resized something. Unlike a key's edit it leaves the focus
    /// where it is: a drag beside a composer does not take the keys from
    /// it.
    fn resized(&mut self, cx: &mut Context<'_, Self>) {
        self.layout_changed(cx);
        self.status = None;
        cx.notify();
    }

    /// `tab_group::ResizeSplit`: moves the divider after child `child` of
    /// the split named `split` by `delta` basis points, through the core's
    /// `resize`. A name no live split has is refused and changes nothing;
    /// the core refuses a child with no divider after it.
    pub(super) fn resize_split(
        &mut self,
        action: &ResizeSplit,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(split) = self.find_split(&action.split) else {
            self.status = Some("Refused: no split has that name".into());
            cx.notify();
            return;
        };
        let (child, delta) = (action.child, action.delta);
        self.edit(window, cx, |l| l.resize(split, child, delta));
    }

    /// The live split whose `index.generation` is `name`, in any region.
    fn find_split(&self, name: &str) -> Option<NodeId> {
        let mut stack: Vec<NodeId> = [Region::Centre, Region::Left, Region::Right, Region::Bottom]
            .into_iter()
            .filter_map(|r| self.layout.root(r))
            .collect();
        while let Some(id) = stack.pop() {
            if let Some(NodeView::Split { children, .. }) = self.layout.node(id) {
                if node_name(id) == name {
                    return Some(id);
                }
                stack.extend(children);
            }
        }
        None
    }
}

/// An Increment or Decrement handler: dispatches `tab_group::ResizeSplit`
/// with a fixed `delta`, through the window as a key binding would.
fn resize_by(
    split: String,
    child: usize,
    delta: i64,
) -> impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        window.dispatch_action(
            Box::new(ResizeSplit {
                split: split.clone(),
                child,
                delta,
            }),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point, px, size};
    use kyubi_core::layout::Region;

    use super::{dock_size_at, weight_at};

    /// Two equal children of a split of 801 pixels are 400 each, and the
    /// divider between them is the pixel from 400 to 401.
    #[test]
    fn a_divider_under_the_pointer_keeps_its_weight() {
        assert_eq!(weight_at(400.5, 801., 0, 1, 10_000), Some(5_000));
        assert_eq!(weight_at(200.5, 801., 0, 1, 10_000), Some(2_500));
        // The second of two dividers, at two thirds of 902 - 2 pixels.
        assert_eq!(weight_at(601.5, 902., 1, 2, 9_000), Some(6_000));
        assert_eq!(weight_at(10., 1., 0, 1, 10_000), None, "no room");
    }

    #[test]
    fn a_docks_size_is_counted_from_its_outer_edge() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(320.), px(240.)));
        let at = point(px(260.), px(170.));
        let rem = px(16.);
        assert_eq!(dock_size_at(Region::Left, at, bounds, rem), 10);
        assert_eq!(dock_size_at(Region::Right, at, bounds, rem), 10);
        assert_eq!(dock_size_at(Region::Bottom, at, bounds, rem), 5);
    }
}
