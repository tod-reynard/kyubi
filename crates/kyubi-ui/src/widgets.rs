// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The widget kit feature-module renderers draw with
//! (`kyubi_feature_api::widgets::WidgetKit`;
//! [features-and-mscs.md, The `FeatureModule` trait](../../../docs/features-and-mscs.md#the-featuremodule-trait)).
//!
//! The kit is made for one row of one timeline or thread panel: it carries
//! the panel's theme tokens and the row's ids, so every element it returns
//! has an element ID unique in the window and, where it is a control, a
//! role, a label and an `accessibility_id` under the row's
//! (`kyubi.panel.<view>.<p>.row.<k>.<id>`; D25). A button dispatches its
//! action by name, as the palette does, so every click is also a named
//! action. A thumbnail is drawn from bytes the module holds and never
//! fetched (architecture, One network constructor), decoded by
//! `kyubi-media` and resized to the device pixels it covers (D143).

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_feature_api::widgets::{ButtonAction, Choice, WidgetKit};

use crate::a11y::Pressable as _;
use crate::picture::{self, Shown};
use crate::theme::{
    MARK, OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, Tokens, fonts, scaled, shape::Depth as _, spaced,
};

/// The kit for one row: what its elements are named under.
pub struct RowKit {
    tokens: Tokens,
    /// The panel's view, as its `accessibility_id` names it: `timeline` or
    /// `thread`.
    view: &'static str,
    /// The panel's raw ID.
    panel: u64,
    /// The row's interned key.
    row: u64,
}

impl RowKit {
    /// The kit for row `row` of timeline panel `panel`.
    pub fn new(tokens: Tokens, panel: u64, row: u64) -> Self {
        Self::in_view(tokens, "timeline", panel, row)
    }

    /// The kit for row `row` of panel `panel`, whose view is `view`.
    pub fn in_view(tokens: Tokens, view: &'static str, panel: u64, row: u64) -> Self {
        Self {
            tokens,
            view,
            panel,
            row,
        }
    }

    /// An element ID under the row's.
    fn id(&self, part: &str) -> ElementId {
        ElementId::Name(SharedString::from(format!(
            "row-{}-{}-{part}",
            self.panel, self.row
        )))
    }

    /// An `accessibility_id` under the row's.
    fn a11y(&self, part: &str) -> String {
        format!(
            "kyubi.panel.{}.{}.row.{}.{part}",
            self.view, self.panel, self.row
        )
    }
}

impl std::fmt::Debug for RowKit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowKit")
            .field("panel", &self.panel)
            .field("row", &self.row)
            .finish_non_exhaustive()
    }
}

/// Whether a part ID is one the `accessibility_id` scheme accepts: ASCII
/// letters, digits and `_`.
fn part_ok(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl WidgetKit for RowKit {
    fn message_bubble(&self, body: AnyElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .max_w(scaled(440.))
            .px(scaled(12.))
            .py(spaced(9.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(self.tokens.divider)
            .bg(self.tokens.surface_raised)
            .child(body)
            .into_any_element()
    }

    /// Nothing: every panel that draws a module's row names the sender
    /// above it, beside their avatar (`workspace::timeline_view`).
    fn sender_line(&self, _sender: SharedString) -> AnyElement {
        // Out of the flow, so a column leaves no gap for it.
        div().absolute().into_any_element()
    }

    fn reaction_row(&self, reactions: &[(SharedString, usize)]) -> AnyElement {
        let count = reactions.len();
        div()
            .id(self.id("reactions"))
            .role(gpui::Role::List)
            .aria_label("Reactions")
            .accessibility_id(self.a11y("reactions"))
            .flex()
            .flex_row()
            .gap_1()
            .children(reactions.iter().enumerate().map(|(i, (key, n))| {
                div()
                    .id(self.id(&format!("reaction-{i}")))
                    .role(gpui::Role::ListItem)
                    .aria_label(format!("{key} {n}"))
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .px_1()
                    .rounded(RADIUS_SMALL)
                    .border(OUTLINE)
                    .border_color(self.tokens.divider)
                    .text_sm()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(crate::emoji::reaction_key(key.clone()))
                    .child(n.to_string())
            }))
            .into_any_element()
    }

    fn media_thumbnail(&self, bytes: Arc<[u8]>, label: SharedString) -> AnyElement {
        // Decoded by kyubi's own decoders off the main thread, and drawn at
        // one pixel per device pixel (D143).
        let body = match picture::thumbnail(&bytes) {
            Shown::Ready(picture, (width, height)) => picture.w(width).h(height).into_any_element(),
            Shown::Waiting(asking) => asking.into_any_element(),
            // Bytes kyubi does not decode: the label stands in.
            Shown::Refused => div()
                .text_color(self.tokens.text_muted)
                .child(crate::emoji::text(label.clone()))
                .into_any_element(),
        };
        div()
            .id(self.id("media"))
            .role(gpui::Role::Image)
            .aria_label(label)
            .accessibility_id(self.a11y("media"))
            .child(body)
            .into_any_element()
    }

    fn button(&self, id: &'static str, label: SharedString, action: ButtonAction) -> AnyElement {
        // A part ID outside the scheme is replaced, so the tree never
        // carries a malformed one.
        let part = if part_ok(id) { id } else { "button" };
        let tokens = self.tokens.clone();
        div()
            .id(self.id(&format!("button-{part}")))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .px(scaled(10.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(tokens.divider)
            .bg(tokens.surface_raised)
            .text_size(scaled(12.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .hover(move |s| s.border_color(tokens.border))
            .cursor_pointer()
            .pressable(
                self.a11y(part),
                move |_, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    dispatch(&action, window, cx);
                },
            )
            .child(crate::emoji::text(label))
            .into_any_element()
    }

    fn choice(&self, choice: Choice) -> AnyElement {
        let t = &self.tokens;
        let Choice {
            id,
            text,
            label,
            detail,
            share,
            chosen,
            several,
            action,
        } = choice;
        let part = if part_ok(id) { id } else { "choice" };
        let mark = div()
            .flex_none()
            .size(scaled(11.))
            .map(|d| {
                if several {
                    d.rounded(RADIUS_SMALL)
                } else {
                    d.rounded_full()
                }
            })
            .border(MARK)
            .border_color(if chosen { t.accent } else { t.border })
            .when(chosen, |d| {
                d.flex().items_center().justify_center().child(
                    div()
                        .size(scaled(5.))
                        .rounded(if several { scaled(1.) } else { scaled(2.5) })
                        .bg(t.accent),
                )
            });
        let hover = t.border;
        div()
            .id(self.id(&format!("choice-{part}")))
            .role(if action.is_some() {
                gpui::Role::Button
            } else {
                gpui::Role::ListItem
            })
            .aria_label(label)
            .when(action.is_none(), |d| d.accessibility_id(self.a11y(part)))
            .relative()
            .w_full()
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(if chosen { t.accent } else { t.divider })
            .bg(t.surface)
            .when_some(action, |d, action| {
                d.cursor_pointer()
                    .hover(move |d| d.border_color(hover))
                    .pressable(
                        self.a11y(part),
                        move |_, window: &mut Window, cx: &mut App| {
                            cx.stop_propagation();
                            dispatch(&action, window, cx);
                        },
                    )
            })
            .children(share.map(|share| {
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(gpui::relative(f32::from(share.min(100)) / 100.))
                    .bg(if chosen { t.mention_highlight } else { t.hover })
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .px(scaled(9.))
                    .py(spaced(5.))
                    .child(mark)
                    .child(div().flex_1().min_w_0().child(crate::emoji::text(text)))
                    .children(detail.map(|detail| {
                        div()
                            .flex_none()
                            .font_family(fonts::code())
                            .text_size(scaled(11.))
                            .text_color(t.text_muted)
                            .child(detail)
                    })),
            )
            .into_any_element()
    }
}

/// Dispatches a button's action by name, with its arguments, on the
/// focused path, as a palette entry does. An action that does not build
/// (no module registered it, or its arguments do not fit) does nothing.
fn dispatch(action: &ButtonAction, window: &mut Window, cx: &mut App) {
    let Ok(args) = action.args.as_deref().map(serde_json::from_str).transpose() else {
        return;
    };
    if let Ok(action) = cx.build_action(action.action, args) {
        window.dispatch_action(action, cx);
    }
}
