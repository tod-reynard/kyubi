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

use gpui::{AccessibleAction, AnyElement, Context, Orientation, Role, SharedString, Window};
use gpui::{div, prelude::*, px};
use kyubi_core::layout::{Axis, NodeId, NodeView, Region, WEIGHT_TOTAL};

use super::{RESIZE_STEP, Workspace, node_name};
use crate::actions::ResizeSplit;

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
) -> impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut gpui::App) + 'static {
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
