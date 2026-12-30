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
    RoomKey, RowContent, RowKey, RowPool, RowSource, SendState, SentAs, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::rich_rows::POOLED_LINK;
use super::super::rich_rows::actions::{OpenLink, ToggleDetails, ToggleSpoilers};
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

pub(super) fn quiet() -> Arc<dyn AccountHandle> {
    Arc::new(Quiet {
        acct: AcctId::new_random(),
    })
}

/// A message with `html` as its body and `body` as its plain text.
pub(in crate::workspace) fn html_row(key: u64, body: &str, html: &str) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: body.to_owned(),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: Some(Arc::new(RowSource {
            original: None,
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            shared: None,
            html: Some(Arc::from(html)),
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        })),
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// Draws the window once, as a frame would.
pub(super) fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// What the focused timeline's snapshot says of row `key`'s rich text.
pub(super) fn rich(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
) -> Option<RichSnap> {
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

pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// Room 1 open in a timeline panel with a message holding a spoiler (row
/// 5) under one longer than the sanitizer keeps (row 6), row 5 selected.
/// The long one is many windows high, so anything above it is not drawn,
/// and a row that is not drawn has no body read.
/// The rows are handed over without running the executors, so a body the
/// frame asks for is not parsed yet on return.
fn shown(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let long = "a".repeat(70_000);
    shown_with(
        cx,
        quiet(),
        vec![
            html_row(6, &long, &format!("<p>{long}</p>")),
            html_row(
                5,
                "the end: secret",
                "<p>the end: <span data-mx-spoiler=\"\">secret</span></p>",
            ),
        ],
        5,
    )
}

/// Room 1 of `handle`'s account open in a timeline panel with `rows`, row
/// `selected` selected.
pub(super) fn shown_with(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
    rows: Vec<TimelineRow>,
    selected: u64,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    // A run before this one, on the same thread, left its parses behind.
    super::super::rich_rows::forget_prepared();
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let diffs = vec![VectorDiff::Reset {
        values: rows.into_iter().collect(),
    }];
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(selected));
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
            image: None,
            motion: None,
            file: None,
            text: None,
            metadata: None,
            quote: None,
            spoilers: Some("masked"),
            details: Vec::new(),
            drawings: Vec::new(),
        })
    );
    assert_eq!(
        rich(&workspace, cx, 6),
        Some(RichSnap {
            shortened: true,
            image: None,
            motion: None,
            file: None,
            text: None,
            metadata: None,
            quote: None,
            spoilers: None,
            details: Vec::new(),
            drawings: Vec::new(),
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

/// What the snapshot gives as row `key`'s text, and what the panel draws
/// as its text and reads in its label (`Workspace::shown_body`, which the
/// row's plain drawing and its label both take).
fn texts(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
    key: u64,
) -> (Option<String>, Option<String>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let snapshot = match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.into_iter().find(|r| r.key == key).and_then(|r| r.text)
            }
            _ => None,
        };
        let shown = ws
            .accounts
            .first()
            .and_then(|m| m.timelines.get(&RoomKey(1)))
            .and_then(|rows| rows.iter().find(|r| r.key == RowKey(key)))
            .and_then(|r| match &r.content {
                RowContent::Message { body, .. } => Some(ws.shown_body(panel, r, body)),
                _ => None,
            });
        (snapshot, shown)
    })
}

/// A message with a spoiler shows none of the spoiler's text before the
/// panel reveals it: while its body is being read the row's drawn text,
/// its label and the snapshot give the placeholder; once read, the parsed
/// text with the spoiler masked; once revealed, the message.
#[gpui::test]
fn a_spoiler_stays_hidden_while_its_body_is_read(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx);
    draw(cx);
    assert_eq!(
        rich(&workspace, cx, 5),
        Some(RichSnap::default()),
        "the body is still being read"
    );
    let pending = Some("Message with a spoiler".to_owned());
    assert_eq!(texts(&workspace, cx, panel, 5), (pending.clone(), pending));
    cx.run_until_parked();
    let masked = Some("the end: (spoiler)".to_owned());
    assert_eq!(texts(&workspace, cx, panel, 5), (masked.clone(), masked));
    cx.dispatch_action(ToggleSpoilers::default());
    let revealed = Some("the end: secret".to_owned());
    assert_eq!(
        texts(&workspace, cx, panel, 5),
        (revealed.clone(), revealed)
    );
    // A message without a spoiler shows its body throughout.
    assert_eq!(
        texts(&workspace, cx, panel, 6).0.map(|t| t.len()),
        Some(70_000)
    );
}

/// A message another account of the profile decrypted for this one keeps
/// its spoiler hidden like any other, and is drawn with its formatting.
#[gpui::test]
fn a_pooled_message_hides_its_spoiler(cx: &mut TestAppContext) {
    let mut pooled = html_row(5, "the end: secret more", "");
    pooled.source = None;
    pooled.pooled_html = Some(Arc::from(
        "<p>the <b>end</b>: <span data-mx-spoiler=\"\">secret</span> \
         <a href=\"https://example.org\">more</a></p>",
    ));
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    let (workspace, cx, panel) = shown_with(cx, quiet(), vec![pooled], 5);
    draw(cx);
    let pending = Some("Message with a spoiler".to_owned());
    assert_eq!(texts(&workspace, cx, panel, 5), (pending.clone(), pending));
    cx.run_until_parked();
    let masked = Some("the end: (spoiler) more".to_owned());
    assert_eq!(texts(&workspace, cx, panel, 5), (masked.clone(), masked));
    cx.dispatch_action(ToggleSpoilers::default());
    let revealed = Some("the end: secret more".to_owned());
    assert_eq!(
        texts(&workspace, cx, panel, 5),
        (revealed.clone(), revealed)
    );
    // Its links stay shut: this account could not read them itself.
    cx.dispatch_action(OpenLink::default());
    assert_eq!(status(&workspace, cx).as_deref(), Some(POOLED_LINK));
    // Once the pool's text is taken back, the window keeps none of it.
    let held = workspace.update(cx, |ws, cx| {
        let rows = ws.accounts[0]
            .timelines
            .get_mut(&RoomKey(1))
            .expect("the rows");
        let mut row = rows.get(0).cloned().expect("the row");
        let held = Arc::downgrade(&row.pooled_html.take().expect("its text"));
        row.pool = None;
        row.content = RowContent::Undecryptable;
        rows.set(0, row);
        cx.notify();
        held
    });
    draw(cx);
    assert!(held.upgrade().is_none(), "the parse cache let go of it");
}

/// What the snapshot says of each `details` of row `key`.
fn details(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
) -> Vec<&'static str> {
    rich(workspace, cx, key).map_or_else(Vec::new, |r| r.details)
}

/// A message's `details` are closed until the panel opens them (D139):
/// `timeline::ToggleDetails` with no block named opens every one when any
/// is closed and closes them all when all are open; one named turns over
/// alone. A block the message lacks, and a message with none, are refused
/// and change nothing.
#[gpui::test]
fn details_open_and_close(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown_with(
        cx,
        quiet(),
        vec![
            html_row(8, "plain", "<p>plain</p>"),
            html_row(
                7,
                "More one two",
                "<details><summary>More</summary><p>one</p></details><details><p>two</p></details>",
            ),
        ],
        7,
    );
    draw(cx);
    cx.run_until_parked();
    assert_eq!(details(&workspace, cx, 7), vec!["closed", "closed"]);
    assert_eq!(details(&workspace, cx, 8), Vec::<&str>::new());
    cx.dispatch_action(ToggleDetails {
        panel: Some(panel),
        row: Some(7),
        details: Some(1),
    });
    assert_eq!(details(&workspace, cx, 7), vec!["closed", "open"]);
    cx.dispatch_action(ToggleDetails::default());
    assert_eq!(details(&workspace, cx, 7), vec!["open", "open"]);
    cx.dispatch_action(ToggleDetails::default());
    assert_eq!(details(&workspace, cx, 7), vec!["closed", "closed"]);
    assert_eq!(status(&workspace, cx), None);
    cx.dispatch_action(ToggleDetails {
        panel: None,
        row: None,
        details: Some(2),
    });
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no such details")
    );
    cx.dispatch_action(ToggleDetails {
        panel: None,
        row: Some(8),
        details: None,
    });
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no details to open")
    );
    assert_eq!(details(&workspace, cx, 7), vec!["closed", "closed"]);
}
