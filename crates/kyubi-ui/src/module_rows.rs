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
//! again. This module draws the answer. The fallback never fetches media and
//! never follows a URL from an unknown event: it draws text only. A
//! representation that is not `text/plain` is drawn as the text the
//! rich-text sanitizer keeps of it, with each spoiler masked, as the
//! caller's [`Formatted`] reads it from the panel's parse cache.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div,
};
use kyubi_core::gate::Resolution;
use kyubi_core::renderer::{FallbackRow, UnsupportedEvents};
use kyubi_feature_api::dispatch::{self, Absent, Choice, Fallback, Known};
use kyubi_feature_api::render::{RenderCx, Rendered, RendererEntry};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};

use crate::theme::Tokens;
use crate::widgets::RowKit;
use crate::workspace::labels;

/// A drawn row: its accessible label and its element. A hidden row is not
/// drawn at all. The label is the sender and the time, as a message's is,
/// then the module's own label where its renderer gives one, else the event
/// type.
pub(crate) struct DrawnRow {
    /// The row's label: sender, time, then what it shows.
    pub(crate) label: String,
    /// The row's body.
    pub(crate) body: AnyElement,
}

/// The type the fallback names a row by: the `msgtype` of an unknown
/// message type, else the event type.
fn type_name(row: &TimelineRow) -> String {
    match &row.content {
        RowContent::UnknownMsgType { msgtype, .. } => msgtype.clone(),
        RowContent::OtherMessageLike { event_type } => event_type.clone(),
        RowContent::Change(change) => change.event_type.to_string(),
        RowContent::Typed { kind } => row
            .fallback
            .as_deref()
            .and_then(|f| f.event_type.clone())
            .unwrap_or_else(|| kind.name().to_owned()),
        RowContent::Message { .. }
        | RowContent::Undecryptable
        | RowContent::Other
        | RowContent::Virtual(_) => String::new(),
    }
}

/// What a fallback row shows of a representation that is not `text/plain`,
/// given the representation: the text the rich-text sanitizer keeps of it
/// with each spoiler masked unless the panel reveals the row's spoilers
/// (`timeline::ToggleSpoilers`), or a placeholder while it is being parsed
/// (`workspace::rich_rows`). It is never the representation itself, whose
/// markup may hold a spoiler's text in the clear.
pub(crate) type Formatted<'a> = &'a dyn Fn(&Arc<str>) -> String;

/// The tag of a row whose module is not active here: what the event is, and
/// why it is not drawn as usual.
fn known_tag(known: Known) -> String {
    let many = known.name.many;
    match known.absent {
        Absent::Off => format!("{many} are off here"),
        Absent::NotYet => format!("{many} are not ready here yet"),
        Absent::Unavailable => format!("{many} do not work here"),
    }
}

/// What a fallback row says, as its label and its lines: `None` for a
/// hidden row. A representation that is not `text/plain` is what
/// `formatted` makes of it.
pub(crate) fn fallback_text(
    row: &TimelineRow,
    fallback: Fallback,
    formatted: Formatted<'_>,
) -> Option<(String, String)> {
    let kind = type_name(row);
    let extracted = row.fallback.as_deref();
    // A stub's text is also its label and its snapshot text (D92).
    let sender = crate::accounts::sender_label(row);
    // An event whose module is not active here is no unknown one: it says
    // what it is, and why it is not drawn as usual (D650).
    let tag = fallback
        .known
        .map_or_else(|| format!("unsupported: {kind}"), known_tag);
    let text = match fallback.row {
        FallbackRow::Hidden => return None,
        FallbackRow::StateStub => return Some((format!("{sender} changed {kind}"), tag)),
        FallbackRow::MessageStub => {
            let what = fallback.known.map_or_else(
                || format!("an unsupported {kind} event"),
                |known| known.name.one.to_owned(),
            );
            return Some((format!("{sender} sent {what}"), tag));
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
                        String::from(&**text)
                    } else {
                        formatted(text)
                    }
                })
        }
    };
    Some((text, tag))
}

/// What a fallback row says, ready to draw: the fallback, its text and its
/// tag.
struct FallbackLines {
    fallback: Fallback,
    text: String,
    tag: String,
}

impl FallbackLines {
    /// The lines of `row`'s fallback: `None` for a hidden row.
    fn of(row: &TimelineRow, fallback: Fallback, formatted: Formatted<'_>) -> Option<Self> {
        let (text, tag) = fallback_text(row, fallback, formatted)?;
        Some(Self {
            fallback,
            text,
            tag,
        })
    }
}

/// Draws a fallback row from its lines.
fn draw_fallback(row: &TimelineRow, lines: FallbackLines, tokens: &Tokens) -> DrawnRow {
    let FallbackLines {
        fallback,
        text,
        tag,
    } = lines;
    let stub = matches!(
        fallback.row,
        FallbackRow::MessageStub | FallbackRow::StateStub
    );
    let mut label = if stub {
        text.clone()
    } else {
        labels::row_head(crate::accounts::sender_label(row), row.time, &text)
    };
    // A stub's text names the sender itself, so its time comes after it.
    if stub && let Some(time) = row.time.and_then(labels::moment) {
        label.push_str(", ");
        label.push_str(&time);
    }
    label.push_str(", ");
    label.push_str(&tag);
    if let Some(note) = fallback.note {
        label.push_str(", ");
        label.push_str(note);
    }
    let first = if stub {
        div()
            .text_color(tokens.text_muted)
            .child(crate::emoji::text(text))
            .into_any_element()
    } else {
        // The panel's row names the sender (`workspace::timeline_view`).
        div().child(crate::emoji::text(text)).into_any_element()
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
            d.child(div().text_sm().text_color(tokens.text_muted).child(marks))
        })
        .into_any_element();
    DrawnRow { label, body }
}

/// A row a module's renderer draws. The renderer needs the window, so the
/// row calls it when it is itself drawn.
#[derive(IntoElement)]
pub(crate) struct RendererRow {
    row: TimelineRow,
    entry: RendererEntry,
    resolution: Resolution,
    /// What the fallback draws when the renderer cannot parse the row:
    /// the core's answer for that failure (RN-2, RN-3), prepared with the
    /// row, since the panel's parse cache is not reachable here.
    failed: Option<FallbackLines>,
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
            // The core was asked again with the failure (RN-2, RN-3).
            Rendered::Fallback { .. } => self.failed.map_or_else(
                || div().into_any_element(),
                |lines| draw_fallback(&self.row, lines, &self.tokens).body,
            ),
        }
    }
}

/// What a renderer row shows, as its label after the sender: the module's
/// own label where its renderer gives one, else the event type.
fn renderer_text(row: &TimelineRow, entry: &RendererEntry) -> String {
    entry
        .label
        .and_then(|label| label(row, row.json()))
        .unwrap_or_else(|| type_name(row))
}

/// What a row the core chose a renderer or the fallback for shows, as a
/// panel's snapshot carries it (`RowSnap::text`): the renderer's label,
/// or the fallback's text; `None` for a row the fallback hides.
pub(crate) fn row_text(
    row: &TimelineRow,
    choice: Choice<'_>,
    formatted: Formatted<'_>,
) -> Option<String> {
    match choice {
        Choice::Fallback(fallback) => fallback_text(row, fallback, formatted).map(|(text, _)| text),
        Choice::Renderer { entry, .. } => Some(renderer_text(row, entry)),
    }
}

/// Prepares a row the core chose a renderer or the fallback for, in
/// timeline panel `panel`: `None` when the fallback hides it.
pub(crate) fn prepare(
    row: &TimelineRow,
    choice: Choice<'_>,
    setting: UnsupportedEvents,
    (tokens, formatted): (&Tokens, Formatted<'_>),
    panel: u64,
) -> Option<DrawnRow> {
    prepare_in("timeline", row, choice, setting, (tokens, formatted), panel)
}

/// As [`prepare`], in panel `panel` whose view is `view` (`timeline` or
/// `thread`), which names the row's controls.
pub(crate) fn prepare_in(
    view: &'static str,
    row: &TimelineRow,
    choice: Choice<'_>,
    setting: UnsupportedEvents,
    (tokens, formatted): (&Tokens, Formatted<'_>),
    panel: u64,
) -> Option<DrawnRow> {
    match choice {
        Choice::Fallback(fallback) => FallbackLines::of(row, fallback, formatted)
            .map(|lines| draw_fallback(row, lines, tokens)),
        Choice::Renderer { entry, resolution } => {
            let what = renderer_text(row, entry);
            let failed = FallbackLines::of(
                row,
                dispatch::parse_failed(row, resolution, setting),
                formatted,
            );
            Some(DrawnRow {
                label: labels::row_head(crate::accounts::sender_label(row), row.time, &what),
                body: RendererRow {
                    row: row.clone(),
                    entry: *entry,
                    resolution,
                    failed,
                    tokens: tokens.clone(),
                    view,
                    panel,
                }
                .into_any_element(),
            })
        }
    }
}
