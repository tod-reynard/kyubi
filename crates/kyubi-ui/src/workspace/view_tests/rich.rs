// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a timeline row's rich text (`rich_rows.rs`): the body is
//! parsed off the UI thread and the row is drawn from it once the answer is
//! in, a spoiler is masked until `timeline::ToggleSpoilers` reveals it, and
//! a body the sanitizer cut short says so in the snapshot.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowSource, SendState, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::rich_rows::actions::ToggleSpoilers;
use super::workspace;
use crate::snapshot::{ModelSnap, RichSnap};

/// An actor that takes every command and answers none.
pub(super) struct Quiet {
    pub(super) acct: AcctId,
}

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message with `html` as its body and `body` as its plain text.
fn html_row(key: u64, body: &str, html: &str) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: body.to_owned(),
        },
        pool: None,
        source: Some(Arc::new(RowSource {
            original: None,
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            html: Some(Arc::from(html)),
        })),
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
    }
}

/// Draws the window once, as a frame would.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// What the focused timeline's snapshot says of row `key`'s rich text.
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

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// Room 1 open in a timeline panel with a message holding a spoiler (row
/// 5) and one longer than the sanitizer keeps (row 6), row 5 selected.
/// The rows are handed over without running the executors, so a body the
/// frame asks for is not parsed yet on return.
fn shown(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    // A run before this one, on the same thread, left its parses behind.
    super::super::rich_rows::forget_prepared();
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let long = "a".repeat(70_000);
    let diffs = vec![VectorDiff::Reset {
        values: [
            html_row(
                5,
                "the end: secret",
                "<p>the end: <span data-mx-spoiler=\"\">secret</span></p>",
            ),
            html_row(6, &long, &format!("<p>{long}</p>")),
        ]
        .into_iter()
        .collect(),
    }];
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    (workspace, cx, panel)
}

/// Drawing a row asks for its body on the background executor (GPUI's test
/// mode draws a dirty window as its effects flush, and the frame below
/// makes sure of one): right after the frame nothing is parsed, and once
/// the executors have run the snapshot
/// reads the answer from the cache: a spoiler, masked, and a body cut
/// short.
#[gpui::test]
fn a_body_is_parsed_off_the_ui_thread(cx: &mut TestAppContext) {
    let (workspace, cx, _panel) = shown(cx);
    draw(cx);
    assert_eq!(
        rich(&workspace, cx, 5),
        Some(RichSnap::default()),
        "the frame drew the row without parsing its body"
    );
    cx.run_until_parked();
    assert_eq!(
        rich(&workspace, cx, 5),
        Some(RichSnap {
            shortened: false,
            spoilers: Some("masked"),
        })
    );
    assert_eq!(
        rich(&workspace, cx, 6),
        Some(RichSnap {
            shortened: true,
            spoilers: None,
        })
    );
}

/// `timeline::ToggleSpoilers` reveals the selected message's spoilers and
/// masks them again; a message with none, or a row the timeline does not
/// hold, is refused and changes nothing.
#[gpui::test]
fn spoilers_are_revealed_and_masked_again(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx);
    cx.run_until_parked();
    cx.dispatch_action(ToggleSpoilers::default());
    assert_eq!(
        rich(&workspace, cx, 5).and_then(|r| r.spoilers),
        Some("revealed")
    );
    assert_eq!(status(&workspace, cx), None);
    cx.dispatch_action(ToggleSpoilers {
        panel: Some(panel),
        row: Some(5),
    });
    assert_eq!(
        rich(&workspace, cx, 5).and_then(|r| r.spoilers),
        Some("masked")
    );
    cx.dispatch_action(ToggleSpoilers {
        panel: None,
        row: Some(6),
    });
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no spoilers")
    );
    cx.dispatch_action(ToggleSpoilers {
        panel: None,
        row: Some(99),
    });
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no such message")
    );
    assert_eq!(
        rich(&workspace, cx, 5).and_then(|r| r.spoilers),
        Some("masked")
    );
}
