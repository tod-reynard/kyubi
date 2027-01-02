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
    AccessibleAction, AnyElement, App, Bounds, ClickEvent, Context, Div, DragMoveEvent, Empty,
    Orientation, Pixels, Point, Role, SharedString, Stateful, Window,
};
use gpui::{div, prelude::*, px, relative};
use kyubi_core::layout::{Axis, Drawn, NodeId, NodeView, Region, WEIGHT_TOTAL};

use super::{RESIZE_STEP, Workspace, node_name, region_name};
use crate::actions::ResizeSplit;
use crate::theme::shape;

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

/// The part of a split that its children share by weight, and what comes
/// before one divider. A collapsed group is drawn as a strip, so its weight
/// counts for nothing here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Shares {
    /// The weight of the children drawn at their weight.
    pub(super) total: u32,
    /// The weight of those before the divider.
    up_to: u32,
    /// How many strips there are.
    strips: u16,
    /// How many of them come before the divider.
    strips_before: u16,
}

/// The shares of a split whose children weigh `weights`, of which `strips`
/// are drawn as strips, at the divider before child `child`.
pub(super) fn shares(strips: &[bool], weights: &[u32], child: usize) -> Shares {
    let mut shares = Shares {
        total: 0,
        up_to: 0,
        strips: 0,
        strips_before: 0,
    };
    for (at, (strip, weight)) in strips.iter().zip(weights).enumerate() {
        let before = at < child;
        if *strip {
            shares.strips += 1;
            shares.strips_before += u16::from(before);
        } else {
            shares.total += weight;
            shares.up_to += if before { *weight } else { 0 };
        }
    }
    shares.total = shares.total.max(1);
    shares
}

impl Shares {
    /// The share of the weighted part before the divider.
    #[expect(
        clippy::cast_precision_loss,
        reason = "weights sum to at most 10 000, exact in f32"
    )]
    fn share(self) -> f32 {
        self.up_to as f32 / self.total as f32
    }

    /// How many pixels strips of `strip` pixels take, before the divider
    /// and in all.
    fn fixed(self, strip: f32) -> (f32, f32) {
        let taken = |count: u16| f32::from(count) * strip;
        (taken(self.strips_before), taken(self.strips))
    }

    /// The weight up to and with the child before a divider that would put
    /// the divider under the pointer: `at` pixels into a split `length`
    /// long, with `before` of its `dividers` dividers before this one,
    /// each `seam` pixels wide, and strips of `strip` pixels (EX-1).
    fn weight_at(
        self,
        at: f32,
        length: f32,
        before: usize,
        dividers: usize,
        (strip, seam): (f32, f32),
    ) -> Option<i64> {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a split has a handful of children and a weight of at most 10 000, exact in f32"
        )]
        let (before, dividers, total) = (before as f32, dividers as f32, self.total as f32);
        let (strips_before, strips) = self.fixed(strip);
        let shared = length - dividers * seam - strips;
        let passed = strips_before + (before + 0.5) * seam;
        (shared > 0.).then(|| whole((at - passed) / shared * total))
    }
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
            .map(|d| match shape::gap() {
                None => d.bg(self.tokens.divider),
                Some(_) => d.when_some(self.in_gaps(), Styled::bg),
            });
        match axis {
            Axis::Horizontal => divider.w(px(self.seam)).h_full(),
            Axis::Vertical => divider.h(px(self.seam)).w_full(),
        }
        .into_any_element()
    }

    /// The part of the divider after child `child` of `split` that the mouse
    /// drags, to be laid over the split after its children: `shares` is
    /// what comes before the divider, and `dividers` how many dividers the
    /// split has.
    pub(super) fn divider_handle(
        &self,
        split: NodeId,
        axis: Axis,
        child: usize,
        shares: Shares,
        dividers: usize,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let name = node_name(split);
        // The children share what the dividers and the strips leave of the
        // split, so the divider stands at its share of that, past the
        // dividers and the strips before it.
        #[expect(
            clippy::cast_precision_loss,
            reason = "a split has a handful of children, exact in f32"
        )]
        let (before, dividers) = (child as f32, dividers as f32);
        let share = shares.share();
        let (strips_before, strips) = shares.fixed(self.strip);
        let taken = dividers * self.seam + strips;
        let fixed = share.mul_add(-taken, before * self.seam + strips_before);
        let wide = HANDLE.max(self.seam);
        let offset = px((wide - self.seam).mul_add(-0.5, fixed));
        let handle = self
            .handle(
                format!("divider-handle-{name}-{child}"),
                Resizing::Divider { split, child },
                axis,
            )
            // A double click is the mouse's `workspace::Equalize`, for the
            // region the divider is in and not the focused one.
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2
                    && let Some(region) = this.layout.region_of(split)
                {
                    this.edit(window, cx, |l| l.equalize(region));
                }
            }));
        match axis {
            Axis::Horizontal => handle
                .top_0()
                .h_full()
                .w(px(wide))
                .left(relative(share))
                .ml(offset),
            Axis::Vertical => handle
                .left_0()
                .w_full()
                .h(px(wide))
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
            .block_mouse_except_scroll()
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

    /// Which of a split's children the core draws as a strip in a window of
    /// `win` text units (LT-27).
    pub(super) fn strips(&self, children: &[NodeId], win: (u32, u32)) -> Vec<bool> {
        let strip = |child: &NodeId| self.layout.draw_state(*child, win.0, win.1) == Drawn::Strip;
        children.iter().map(strip).collect()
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
        let Some(NodeView::Split {
            axis,
            weights,
            children,
        }) = self.layout.node(split)
        else {
            return;
        };
        let (at, length) = match axis {
            Axis::Horizontal => (at.x - bounds.left(), bounds.size.width),
            Axis::Vertical => (at.y - bounds.top(), bounds.size.height),
        };
        let strips = self.strips(&children, self.window_units);
        let shares = shares(&strips, &weights, child + 1);
        let dividers = weights.len().saturating_sub(1);
        let wanted = shares.weight_at(
            at.into(),
            length.into(),
            child,
            dividers,
            (self.strip, self.seam),
        );
        let Some(wanted) = wanted else {
            return;
        };
        let delta = wanted - i64::from(shares.up_to);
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
    pub(super) fn resized(&mut self, cx: &mut Context<'_, Self>) {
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

    use super::{dock_size_at, shares};

    /// The weight that puts the divider after child `child` at `at`, in a
    /// split `length` long whose strips are 32 pixels thick.
    fn at(strips: &[bool], weights: &[u32], child: usize, at: f32, length: f32) -> Option<i64> {
        shares(strips, weights, child + 1).weight_at(
            at,
            length,
            child,
            weights.len() - 1,
            (32., 1.),
        )
    }

    /// Two equal children of a split of 801 pixels are 400 each, and the
    /// divider between them is the pixel from 400 to 401.
    #[test]
    fn a_divider_under_the_pointer_keeps_its_weight() {
        let (two, halves) = ([false; 2], [5_000; 2]);
        assert_eq!(at(&two, &halves, 0, 400.5, 801.), Some(5_000));
        assert_eq!(at(&two, &halves, 0, 200.5, 801.), Some(2_500));
        // The second of two dividers, at two thirds of 902 - 2 pixels.
        let three = ([false; 3], [3_000; 3]);
        assert_eq!(at(&three.0, &three.1, 1, 601.5, 902.), Some(6_000));
        assert_eq!(at(&two, &halves, 0, 10., 1.), None, "no room");
    }

    /// A strip takes its thickness and no share: past one, two children of
    /// weight 2 000 and 4 000 share 634 - 2 - 32 pixels.
    #[test]
    fn a_strip_has_no_share_of_a_split() {
        let (strips, weights) = ([true, false, false], [3_000, 2_000, 4_000]);
        let second = shares(&strips, &weights, 2);
        assert_eq!((second.up_to, second.total), (2_000, 6_000));
        assert_eq!(second.fixed(32.), (32., 32.));
        assert_eq!(at(&strips, &weights, 1, 233.5, 634.), Some(2_000));
        assert_eq!(at(&strips, &weights, 1, 333.5, 634.), Some(3_000));
        assert_eq!(at(&[false, true], &weights[..2], 0, 10., 33.), None);
    }

    /// Between cards a divider is as wide as the gap a theme leaves there
    /// (D886): two halves of 810 - 10 pixels, with the middle at 405.
    #[test]
    fn a_wide_divider_is_counted_whole() {
        let two = shares(&[false; 2], &[5_000; 2], 1);
        let at = |at| two.weight_at(at, 810., 0, 1, (32., 10.));
        assert_eq!(at(405.), Some(5_000));
        assert_eq!(at(205.), Some(2_500));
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
