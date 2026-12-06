// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing the timeline rows the core timeline does not draw itself: a
//! feature module's renderer, or the generic fallback
//! ([features-and-mscs.md, Renderer registry](../../docs/features-and-mscs.md#renderer-registry);
//! [The generic fallback and view source](../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
//!
//! What draws a row is `kyubi-core`'s decision, asked through
//! `kyubi_feature_api::dispatch`: the renderer the core chose is called,
//! when the row is drawn, with the row's latest JSON and the widget kit,
//! and when it reports that it could not parse the row the core is asked
//! again. This module draws the answer. The fallback never fetches media and never follows a URL
//! from an unknown event: it draws text only.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div,
};
use kyubi_core::gate::Resolution;
use kyubi_core::renderer::{FallbackRow, UnsupportedEvents};
use kyubi_feature_api::dispatch::{self, Choice, Fallback};
use kyubi_feature_api::render::{RenderCx, Rendered, RendererEntry};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};

use crate::theme::Tokens;
use crate::widgets::RowKit;

/// A drawn row: its accessible label and its element. A hidden row is not
/// drawn at all. The label is the sender, then the module's own label
/// where its renderer gives one, else the event type.
pub(crate) struct DrawnRow {
    /// The row's label: sender, then what it shows.
    pub(crate) label: String,
    /// The row's body.
    pub(crate) body: AnyElement,
}

/// The type the fallback names a row by: the `msgtype` of an unknown
/// message type, else the event type.
fn type_name(row: &TimelineRow) -> String {
    match &row.content {
        RowContent::UnknownMsgType { msgtype, .. } => msgtype.clone(),
        RowContent::OtherMessageLike { event_type } | RowContent::OtherState { event_type } => {
            event_type.clone()
        }
        RowContent::Typed { kind } => row
            .fallback
            .as_deref()
            .and_then(|f| f.event_type.clone())
            .unwrap_or_else(|| kind.name().to_owned()),
        RowContent::Message { .. }
        | RowContent::Undecryptable
        | RowContent::Other
        | RowContent::Virtual => String::new(),
    }
}

/// Text from a representation that is not `text/plain`: its markup
/// removed and the five XML entities read, so it is drawn as plain text.
/// The core timeline has no formatted-message sanitizer yet (TODO.md, the
/// rest of the module UI); nothing here is interpreted as markup.
pub(crate) fn plain_text(markup: &str) -> String {
    let mut out = String::with_capacity(markup.len());
    let mut in_tag = false;
    for c in markup.chars() {
        match (in_tag, c) {
            (false, '<') => in_tag = true,
            (true, '>') => in_tag = false,
            (false, c) => out.push(c),
            (true, _) => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// What a fallback row says, as its label and its lines: `None` for a
/// hidden row.
pub(crate) fn fallback_text(row: &TimelineRow, fallback: Fallback) -> Option<(String, String)> {
    let kind = type_name(row);
    let extracted = row.fallback.as_deref();
    let sender = &row.sender_name;
    let tag = format!("unsupported: {kind}");
    let text = match fallback.row {
        FallbackRow::Hidden => return None,
        FallbackRow::StateStub => return Some((format!("{sender} changed {kind}"), tag)),
        FallbackRow::MessageStub => {
            return Some((format!("{sender} sent an unsupported {kind} event"), tag));
        }
        FallbackRow::Body => extracted
            .and_then(|f| f.body.clone())
            .or_else(|| match &row.content {
                RowContent::UnknownMsgType { body, .. } => Some(body.clone()),
                _ => None,
            })
            .unwrap_or_default(),
        FallbackRow::Text(at) => {
            extracted
                .and_then(|f| f.text.get(at))
                .map_or_else(String::new, |(plain, text)| {
                    if *plain {
                        text.clone()
                    } else {
                        plain_text(text)
                    }
                })
        }
    };
    Some((text, tag))
}

/// Draws a fallback row: `None` for a hidden one.
fn draw_fallback(row: &TimelineRow, fallback: Fallback, tokens: &Tokens) -> Option<DrawnRow> {
    let (text, tag) = fallback_text(row, fallback)?;
    let stub = matches!(
        fallback.row,
        FallbackRow::MessageStub | FallbackRow::StateStub
    );
    let mut label = if stub {
        text.clone()
    } else {
        format!("{}, {text}", row.sender_name)
    };
    label.push_str(", ");
    label.push_str(&tag);
    if let Some(note) = fallback.note {
        label.push_str(", ");
        label.push_str(note);
    }
    let first = if stub {
        div()
            .text_color(tokens.muted)
            .child(text)
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_row()
            .gap_2()
            .child(
                div()
                    .text_color(tokens.accent)
                    .child(row.sender_name.clone()),
            )
            .child(text)
            .into_any_element()
    };
    let mut marks = tag;
    if let Some(note) = fallback.note {
        marks.push_str(" (");
        marks.push_str(note);
        marks.push(')');
    }
    let body = div()
        .flex()
        .flex_col()
        .child(first)
        .when(!stub, |d| {
            d.child(div().text_sm().text_color(tokens.muted).child(marks))
        })
        .into_any_element();
    Some(DrawnRow { label, body })
}

/// A row a module's renderer draws. The renderer needs the window, so the
/// row calls it when it is itself drawn.
#[derive(IntoElement)]
pub(crate) struct RendererRow {
    row: TimelineRow,
    entry: RendererEntry,
    resolution: Resolution,
    setting: UnsupportedEvents,
    tokens: Tokens,
    view: &'static str,
    panel: u64,
}

impl RenderOnce for RendererRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kit = RowKit::in_view(self.tokens.clone(), self.view, self.panel, self.row.key.0);
        let render_cx = RenderCx {
            row: &self.row,
            json: self.row.json(),
            resolution: self.resolution,
            widgets: &kit,
        };
        match (self.entry.render)(&render_cx, window, cx) {
            Rendered::Element(body) => body,
            // A row its module applies itself, such as an edit.
            Rendered::Hidden => div().into_any_element(),
            // The core is asked again with the failure (RN-2, RN-3).
            Rendered::Fallback { .. } => draw_fallback(
                &self.row,
                dispatch::parse_failed(&self.row, self.resolution, self.setting),
                &self.tokens,
            )
            .map_or_else(|| div().into_any_element(), |drawn| drawn.body),
        }
    }
}

/// Prepares a row the core chose a renderer or the fallback for, in
/// timeline panel `panel`: `None` when the fallback hides it.
pub(crate) fn prepare(
    row: &TimelineRow,
    choice: Choice<'_>,
    setting: UnsupportedEvents,
    tokens: &Tokens,
    panel: u64,
) -> Option<DrawnRow> {
    prepare_in("timeline", row, choice, setting, tokens, panel)
}

/// As [`prepare`], in panel `panel` whose view is `view` (`timeline` or
/// `thread`), which names the row's controls.
pub(crate) fn prepare_in(
    view: &'static str,
    row: &TimelineRow,
    choice: Choice<'_>,
    setting: UnsupportedEvents,
    tokens: &Tokens,
    panel: u64,
) -> Option<DrawnRow> {
    match choice {
        Choice::Fallback(fallback) => draw_fallback(row, fallback, tokens),
        Choice::Renderer { entry, resolution } => {
            let what = entry
                .label
                .and_then(|label| label(row, row.json()))
                .unwrap_or_else(|| type_name(row));
            Some(DrawnRow {
                label: format!("{}, {what}", row.sender_name),
                body: RendererRow {
                    row: row.clone(),
                    entry: *entry,
                    resolution,
                    setting,
                    tokens: tokens.clone(),
                    view,
                    panel,
                }
                .into_any_element(),
            })
        }
    }
}
