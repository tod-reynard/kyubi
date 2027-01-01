// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the rest of the module UI (TODO.md, "The rest of the
//! module UI"): a source longer than its panel scrolls by key; a fallback
//! row's spoilers are revealed and masked again as a message's are; and a
//! thread panel has a fallback row's formatted text parsed itself, without
//! the room's timeline panel drawing the row.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::{FallbackText, RoomKey, RowContent, RowKey, RowSource};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;

use super::super::rich_rows::{FORMATTED_PENDING_TEXT, actions::ToggleSpoilers};
use super::super::source::actions::{ScrollDown, ScrollToBottom, ScrollToTop, ScrollUp};
use super::super::{PanelKind, Workspace};
use super::rich::Quiet;
use super::source::{message, row_text, shown, status, unknown};
use super::workspace;
use crate::accounts::ViewSource;
use crate::snapshot::{ModelSnap, RichSnap};

/// A message row whose source is a JSON object of 400 fields, which
/// prints as 400 lines and more.
fn long_message(key: u64) -> kyubi_matrix::account::rows::TimelineRow {
    let fields: Vec<String> = (0..400).map(|i| format!(r#""f{i}":{i}"#)).collect();
    let json = format!("{{{}}}", fields.join(","));
    let mut row = message(key);
    row.source = Some(Arc::new(RowSource {
        original: Some(Arc::from(json.as_str())),
        latest_edit: None,
        encrypted: false,
        shield: kyubi_matrix::account::rows::Shield::None,
        shared: None,
        html: None,
        caption_html: None,
        addressed: None,
        image: None,
        file: None,
        utd: None,
        replaces: kyubi_matrix::account::edits::Replaces::Nothing,
        unsent: None,
        emoji: Arc::default(),
    }));
    row
}

/// The focused source panel's scroll offset and how far it can scroll,
/// both downwards and in pixels.
fn scrolled(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (f32, f32) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let PanelKind::Source(_, _, context) = ws.panel_kind(panel) else {
            panic!("a source panel has the focus");
        };
        let handle = ws
            .source
            .scroll_of(panel.raw(), context)
            .expect("the panel has a scroll position");
        (
            -f32::from(handle.offset().y),
            f32::from(handle.max_offset().y),
        )
    })
}

/// Draws a frame and lets what it asked for run.
fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// A source longer than its panel scrolls down and up by a line, to its
/// end and back to its start, by action and by its keys, within what the
/// panel drew; off a source panel the actions are refused.
#[gpui::test]
fn a_long_source_scrolls_by_key(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![long_message(5)]);
    cx.dispatch_action(ScrollDown);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: go to a message's source, a room's info, a profile or an invitation first")
    );
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    cx.dispatch_action(ViewSource);
    frame(cx);
    let (top, end) = scrolled(&workspace, cx);
    assert!(top.abs() < f32::EPSILON, "it opens at its start");
    assert!(end > 0., "the source is longer than its panel");

    cx.dispatch_action(ScrollDown);
    frame(cx);
    let (line, _) = scrolled(&workspace, cx);
    assert!(line > 0. && line < end, "a line down: {line} of {end}");
    cx.simulate_keystrokes("j");
    frame(cx);
    let (two, _) = scrolled(&workspace, cx);
    assert!((two - 2. * line).abs() < 0.5, "`j` is a line more: {two}");
    cx.simulate_keystrokes("k");
    frame(cx);
    assert!(
        (scrolled(&workspace, cx).0 - line).abs() < 0.5,
        "`k` a line back"
    );
    cx.dispatch_action(ScrollUp);
    cx.dispatch_action(ScrollUp);
    frame(cx);
    assert!(
        scrolled(&workspace, cx).0.abs() < f32::EPSILON,
        "never above its start"
    );

    cx.simulate_keystrokes("shift-g");
    frame(cx);
    let (bottom, end) = scrolled(&workspace, cx);
    assert!((bottom - end).abs() < 0.5, "`shift-g` to its end");
    cx.dispatch_action(ScrollDown);
    frame(cx);
    assert!(
        (scrolled(&workspace, cx).0 - end).abs() < 0.5,
        "never past its end"
    );
    cx.dispatch_action(ScrollToTop);
    frame(cx);
    assert!(scrolled(&workspace, cx).0.abs() < f32::EPSILON);
    cx.dispatch_action(ScrollToBottom);
    frame(cx);
    assert!((scrolled(&workspace, cx).0 - end).abs() < 0.5);
    cx.simulate_keystrokes("g g");
    frame(cx);
    assert!(scrolled(&workspace, cx).0.abs() < f32::EPSILON, "`g g`");
    assert_eq!(status(&workspace, cx), None);
}

/// What the focused timeline panel's snapshot says of row `key`'s
/// spoilers.
fn rich(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) -> Option<RichSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.into_iter().find(|r| r.key == key).and_then(|r| r.rich)
            }
            _ => None,
        }
    })
}

/// An unknown event the fallback shows by its `body`.
fn with_body(key: u64) -> kyubi_matrix::account::rows::TimelineRow {
    const JSON: &str = r#"{"type":"org.example.plain","content":{"body":"in the clear"}}"#;
    let mut row = unknown(key);
    row.content = RowContent::OtherMessageLike {
        event_type: "org.example.plain".to_owned(),
    };
    row.fallback = Some(Arc::new(FallbackText::from_json(JSON)));
    row
}

/// `timeline::ToggleSpoilers` reveals the spoilers of the representation
/// of a fallback row's `m.text` the fallback shows, as the sanitizer's
/// text in the clear, and masks them again; a fallback row shown by its
/// `body` has none and is refused.
#[gpui::test]
fn a_fallback_row_s_spoilers_are_revealed_and_masked_again(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![unknown(6), with_body(7)]);
    frame(cx);
    assert_eq!(
        row_text(&workspace, cx, panel, 6).as_deref(),
        Some("it was (spoiler)")
    );
    assert_eq!(
        rich(&workspace, cx, 6).and_then(|r| r.spoilers),
        Some("masked")
    );
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(6));
    });
    cx.dispatch_action(ToggleSpoilers::default());
    assert_eq!(status(&workspace, cx), None);
    assert_eq!(
        row_text(&workspace, cx, panel, 6).as_deref(),
        Some("it was the butler")
    );
    assert_eq!(
        rich(&workspace, cx, 6).and_then(|r| r.spoilers),
        Some("revealed")
    );
    cx.simulate_keystrokes("g h");
    assert_eq!(
        row_text(&workspace, cx, panel, 6).as_deref(),
        Some("it was (spoiler)"),
        "`g h` masks them again"
    );
    cx.dispatch_action(ToggleSpoilers {
        panel: Some(panel),
        row: Some(7),
    });
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no spoilers")
    );
    assert_eq!(
        row_text(&workspace, cx, panel, 7).as_deref(),
        Some("in the clear")
    );
    assert_eq!(rich(&workspace, cx, 7).and_then(|r| r.spoilers), None);
}

/// What the focused thread panel's snapshot says of row `key`.
fn thread_text(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Thread { rows, .. }) => {
                rows.into_iter().find(|r| r.key == key).and_then(|r| r.text)
            }
            other => panic!("a thread panel's model, not {other:?}"),
        }
    })
}

/// A thread panel whose thread holds a fallback row that the room's
/// timeline does not hold has its formatted `m.text` parsed off the UI
/// thread by drawing it, and then shows the sanitizer's text with its
/// spoiler masked: no other panel has to draw the row first. A thread
/// panel reveals no spoiler.
#[gpui::test]
fn a_thread_panel_has_a_fallback_row_parsed(cx: &mut TestAppContext) {
    super::super::rich_rows::forget_prepared();
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Quiet {
            acct: AcctId::new_random(),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs: vec![VectorDiff::Reset {
                    values: std::iter::once(unknown(6)).collect(),
                }],
            },
        );
        ws.data_revision += 1;
    });
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(kind, PanelKind::Thread(0, RoomKey(1), ThreadKey(7)));
    assert_eq!(
        thread_text(&workspace, cx, 6).as_deref(),
        Some(FORMATTED_PENDING_TEXT),
        "nothing has asked for the parse yet"
    );
    let held = cx.update(|_, cx| {
        workspace
            .read(cx)
            .accounts
            .first()
            .and_then(|m| m.timelines.get(&RoomKey(1)))
            .is_some_and(|rows| rows.iter().any(|r| r.key == RowKey(6)))
    });
    assert!(!held, "the room's timeline does not hold the row");
    frame(cx);
    assert_eq!(
        thread_text(&workspace, cx, 6).as_deref(),
        Some("it was (spoiler)")
    );
}
