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
//! fetched (architecture, One network constructor).

use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, Image, ImageFormat, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    img, px,
};
use kyubi_feature_api::widgets::{ButtonAction, WidgetKit};

use crate::theme::Tokens;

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

/// The format of encoded image bytes, by their signature. Only raster
/// formats are drawn: an SVG can name other resources.
pub fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else {
        None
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
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(self.tokens.border)
            .child(body)
            .into_any_element()
    }

    fn sender_line(&self, sender: SharedString) -> AnyElement {
        div()
            .text_color(self.tokens.accent)
            .child(sender)
            .into_any_element()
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
                    .rounded_sm()
                    .border_1()
                    .border_color(self.tokens.border)
                    .text_sm()
                    .child(format!("{key} {n}"))
            }))
            .into_any_element()
    }

    fn media_thumbnail(&self, bytes: Arc<[u8]>, label: SharedString) -> AnyElement {
        let body = match image_format(&bytes) {
            Some(format) => img(Arc::new(Image::from_bytes(format, bytes.to_vec())))
                .max_w(px(240.))
                .max_h(px(240.))
                .into_any_element(),
            // Bytes of another format are not decoded: the label stands in.
            None => div()
                .text_color(self.tokens.muted)
                .child(label.clone())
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
            .accessibility_id(self.a11y(part))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(tokens.border)
            .hover(move |s| s.bg(tokens.accent_bg))
            .cursor_pointer()
            .on_click(move |_, window: &mut Window, cx: &mut App| {
                dispatch(&action, window, cx);
            })
            .child(label)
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
