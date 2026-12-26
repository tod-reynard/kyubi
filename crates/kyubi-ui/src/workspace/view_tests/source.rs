// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the source panel (`source.rs`) and of what a timeline
//! panel's snapshot says of a row the generic fallback draws
//! (`module_rows.rs`): the source opens in a panel of its own, its
//! snapshot names the row and how it was encrypted, and it keeps what it
//! took once the timeline no longer holds the row; a fallback row's
//! formatted text is the sanitizer's, parsed off the UI thread, with its
//! spoilers masked.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SentEvent};
use kyubi_matrix::account::rows::{
    FallbackText, RoomKey, RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::super::{PanelKind, Workspace};
use super::rich::Quiet;
use super::workspace;
use crate::accounts::{CopySource, ViewSource};
use crate::snapshot::ModelSnap;

/// An event of an unknown type whose `m.text` is HTML holding a spoiler.
pub(super) const FALLBACK_JSON: &str = r#"{"type":"org.example.note","content":{"m.text":[
    {"mimetype":"text/html","body":"<p>it was <span data-mx-spoiler>the butler</span></p>"}
]}}"#;

/// A message row, encrypted, with a grey shield and an edit.
pub(super) fn message(key: u64) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: "hello".to_owned(),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: Some(Arc::new(RowSource {
            original: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
            latest_edit: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
            encrypted: true,
            shield: Shield::Grey("UnverifiedIdentity"),
            html: None,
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
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A row the generic fallback draws: an unknown message-like event.
pub(super) fn unknown(key: u64) -> TimelineRow {
    TimelineRow {
        content: RowContent::OtherMessageLike {
            event_type: "org.example.note".to_owned(),
        },
        fallback: Some(Arc::new(FallbackText::from_json(FALLBACK_JSON))),
        source: Some(Arc::new(RowSource {
            original: Some(Arc::from(FALLBACK_JSON)),
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            html: None,
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        })),
        ..message(key)
    }
}

/// Room 1 open in a timeline panel holding `rows`, with nothing selected.
pub(super) fn shown(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let acct = AcctId::new_random();
    shown_by(cx, Arc::new(Quiet { acct }), rows)
}

/// As [`shown`], with an account of `handle`.
pub(super) fn shown_by(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    // A run before this one, on the same thread, left its parses behind.
    super::super::rich_rows::forget_prepared();
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    reset(&workspace, cx, rows);
    (workspace, cx, panel)
}

/// Hands room 1's timeline `rows` as a reset.
pub(super) fn reset(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    rows: Vec<TimelineRow>,
) {
    let values = rows.into_iter().collect();
    apply(workspace, cx, vec![VectorDiff::Reset { values }]);
}

/// Hands `diffs` to room 1's timeline.
pub(super) fn apply(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    diffs: Vec<VectorDiff<TimelineRow>>,
) {
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
    });
}

pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// The focused panel's kind and model.
pub(super) fn focused(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (PanelKind, Option<ModelSnap>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        (ws.panel_kind(panel), ws.panel_model(panel, cx))
    })
}

/// `timeline::ViewSource` with nothing selected is refused; with a row
/// selected it opens the row's source panel, whose snapshot names the row
/// and how it was encrypted. Once the timeline no longer holds the row,
/// the panel shows what it took, and says so.
#[gpui::test]
fn the_source_opens_in_a_panel_of_its_own(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    cx.dispatch_action(ViewSource);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no message selected")
    );
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    cx.dispatch_action(ViewSource);
    cx.run_until_parked();
    let (kind, model) = focused(&workspace, cx);
    assert!(
        matches!(kind, PanelKind::Source(0, RoomKey(1), _)),
        "the source panel has the focus, not {kind:?}"
    );
    let Some(ModelSnap::Source {
        account,
        room,
        row,
        held,
        loaded,
        local_echo,
        edited,
        encrypted,
        shield,
        shield_code,
        ..
    }) = model
    else {
        panic!("a source panel's model, not {model:?}");
    };
    assert_eq!((account, room, row), (1, 1, 5));
    assert!(held && loaded && edited && encrypted && !local_echo);
    assert_eq!((shield, shield_code), ("grey", Some("UnverifiedIdentity")));
    // The panel copies its source.
    cx.dispatch_action(CopySource);
    assert_eq!(status(&workspace, cx).as_deref(), Some("Source copied"));
    // The timeline is reset without the row: the panel keeps what it took.
    reset(&workspace, cx, vec![unknown(6)]);
    match focused(&workspace, cx).1 {
        Some(ModelSnap::Source { held, loaded, .. }) => {
            assert!(held, "the panel keeps the source it took");
            assert!(!loaded, "the timeline no longer holds the row");
        }
        other => panic!("a source panel's model, not {other:?}"),
    }
}

/// What a timeline panel's snapshot says of row `key`.
pub(super) fn row_text(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
    key: u64,
) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let found = ws.layout.panels().into_iter().find(|p| p.raw() == panel)?;
        match ws.panel_model(found, cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.into_iter().find(|r| r.key == key).and_then(|r| r.text)
            }
            _ => None,
        }
    })
}

/// A fallback row's formatted `m.text` is in the snapshot as the
/// sanitizer's text with its spoiler masked, once the frame that draws the
/// row has had it parsed off the UI thread; before that it is a
/// placeholder, and never the markup or the spoiler's text.
#[gpui::test]
fn a_fallback_row_s_formatted_text_is_sanitized(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![unknown(6)]);
    assert_eq!(
        row_text(&workspace, cx, panel, 6).as_deref(),
        Some(super::super::rich_rows::FORMATTED_PENDING_TEXT)
    );
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    assert_eq!(
        row_text(&workspace, cx, panel, 6).as_deref(),
        Some("it was (spoiler)")
    );
}

/// The rows a [`Fetching`] actor was asked for, by room.
type Asked = Arc<Mutex<Vec<(RoomKey, RowKey)>>>;

/// An actor that answers each `Command::FetchSentEvent` with `answer` and
/// records which row of which room it was asked for.
struct Fetching {
    acct: AcctId,
    answer: SentEvent,
    asked: Asked,
}

impl AccountHandle for Fetching {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::FetchSentEvent { room, row, done } = command {
            if let Ok(mut asked) = self.asked.lock() {
                asked.push((room, row));
            }
            let _answered = done.send(self.answer.clone());
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Room 1 open in a timeline panel of a [`Fetching`] account holding
/// `rows`, with row `selected` selected.
fn fetching(
    cx: &mut TestAppContext,
    answer: SentEvent,
    rows: Vec<TimelineRow>,
    selected: u64,
) -> (Entity<Workspace>, &mut VisualTestContext, Asked) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Fetching {
            acct: AcctId::new_random(),
            answer,
            asked: Arc::clone(&asked),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    reset(&workspace, cx, rows);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(selected));
    });
    (workspace, cx, asked)
}

fn asked(asked: &Asked) -> Vec<(RoomKey, RowKey)> {
    asked.lock().map_or_else(|_| Vec::new(), |a| a.clone())
}

/// D136: opening the source panel of an encrypted row asks the panel's
/// account, once, for that row's event as it was sent, and the panel
/// shows and copies it under its heading beside the decrypted event.
#[gpui::test]
fn an_encrypted_row_s_source_shows_the_encrypted_event(cx: &mut TestAppContext) {
    let sent = r#"{"type":"m.room.encrypted","content":{"algorithm":"m.megolm.v1.aes-sha2"}}"#;
    let (_workspace, cx, calls) =
        fetching(cx, SentEvent::Fetched(Arc::from(sent)), vec![message(5)], 5);
    cx.dispatch_action(ViewSource);
    cx.run_until_parked();
    assert_eq!(asked(&calls), vec![(RoomKey(1), RowKey(5))]);
    cx.dispatch_action(CopySource);
    let copied = cx
        .read_from_clipboard()
        .and_then(|c| c.text())
        .unwrap_or_default();
    assert!(copied.starts_with("Decrypted event:\n"), "{copied}");
    assert!(
        copied.contains(
            "Encrypted event, as the homeserver holds it:\n{\n  \"type\": \"m.room.encrypted\""
        ),
        "{copied}"
    );
    assert!(copied.contains("Latest edit:\n"), "{copied}");
    // Drawing the panel draws the sections.
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// A row that did not arrive encrypted is never asked for, and its
/// source has no encrypted part.
#[gpui::test]
fn a_plain_row_s_source_asks_nothing(cx: &mut TestAppContext) {
    let plain = TimelineRow {
        source: Some(Arc::new(RowSource {
            original: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            html: None,
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        })),
        ..message(6)
    };
    let (_workspace, cx, calls) = fetching(cx, SentEvent::Failed, vec![message(5), plain], 6);
    cx.dispatch_action(ViewSource);
    cx.run_until_parked();
    assert_eq!(asked(&calls), Vec::new());
    cx.dispatch_action(CopySource);
    let copied = cx
        .read_from_clipboard()
        .and_then(|c| c.text())
        .unwrap_or_default();
    assert_eq!(copied, "{\n  \"type\": \"m.room.message\"\n}");
}
