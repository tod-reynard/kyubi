// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of editing and deleting messages (`message_edit.rs`, D250),
//! with a fake account that records each change it is sent and answers it:
//! through the keys, the message's menu and the buttons, in a timeline
//! panel and in a thread panel.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::host::Broadcast;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::AccountState;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::edits::{Change, Done, RedactRights, Replaces, Unsent};
use kyubi_matrix::account::held::{Held, What};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowPool, RowSource, SendFailure, SendState, SentAs, Shield,
    TimelineRow,
};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::context_menu_tests::{click, drawn, pick, right_click};
use super::super::drafts::ReplyTo;
use super::super::drag_tests::{entry, panel_of};
use super::super::layouts::EDIT_ENDED;
use super::super::one_place_tests::only_when_asked;
use super::super::open_by_mouse_tests::{BACK, FORWARD, side_button};
use super::super::read_only::REFUSED;
use super::super::unsent::said;
use super::{draft, feed, message_row, type_and_send, workspace, workspace_of};
use crate::a11y::Pressables;
use crate::accounts::send_as;
use crate::actions;
use crate::snapshot::{DeletionSnap, ModelSnap};

/// A change as the fake actor was sent it: the thread, the row, the change
/// and whether it carried the user's confirmation for the account.
type Changes = Arc<Mutex<Vec<(Option<u64>, u64, Change, bool)>>>;

/// The answers an actor owes.
type Owed = Arc<Mutex<Vec<oneshot::Sender<Result<(), SendError>>>>>;

/// An actor that records each change of a message. With `asks` it answers
/// an unconfirmed one `ConfirmSend`, with `refuses` every one with an
/// error, and with `owed` it leaves every answer there.
struct Changing {
    acct: AcctId,
    changes: Changes,
    asks: bool,
    refuses: bool,
    owed: Option<Owed>,
}

impl Changing {
    fn start(asks: bool, refuses: bool) -> (Arc<dyn AccountHandle>, Changes) {
        let changes = Changes::default();
        let handle = Self {
            acct: AcctId::new_random(),
            changes: Arc::clone(&changes),
            asks,
            refuses,
            owed: None,
        };
        (Arc::new(handle), changes)
    }

    /// One that answers only when the test does.
    fn slow() -> (Arc<dyn AccountHandle>, Changes, Owed) {
        let (changes, owed) = (Changes::default(), Owed::default());
        let handle = Self {
            acct: AcctId::new_random(),
            changes: Arc::clone(&changes),
            asks: false,
            refuses: false,
            owed: Some(Arc::clone(&owed)),
        };
        (Arc::new(handle), changes, owed)
    }
}

impl AccountHandle for Changing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::ChangeMessage(message) = command {
            assert_eq!(message.send_as.acct, self.acct, "the panel's account");
            assert_eq!(
                (message.target.acct, message.target.room),
                (self.acct, message.place.room),
                "the panel's context"
            );
            let confirmed = message.send_as.confirmed_for == Some(self.acct);
            let place = message.place;
            if let Ok(mut changes) = self.changes.lock() {
                changes.push((
                    place.thread.map(|t| t.0),
                    place.row.0,
                    message.change,
                    confirmed,
                ));
            }
            if let Some(owed) = &self.owed {
                if let Ok(mut owed) = owed.lock() {
                    owed.push(message.done);
                }
                return Ok(());
            }
            let answer = if self.refuses {
                Err(SendError::NotEditable)
            } else if self.asks && !confirmed {
                Err(SendError::ConfirmSend)
            } else {
                Ok(())
            };
            let _answered = message.done.send(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// What the fake actor was sent so far.
fn sent(changes: &Changes) -> Vec<(Option<u64>, u64, Change, bool)> {
    changes.lock().map_or_else(|_| Vec::new(), |c| c.clone())
}

/// An edit to `text` in a room whose composer reads no Markdown, which is
/// every room of these tests but one.
fn edit_to(text: &str) -> Change {
    Change::Edit {
        text: text.into(),
        markdown: false,
    }
}

/// The account's own text message `key`.
pub(super) fn own(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    row.own = true;
    row.source = Some(Arc::new(RowSource {
        original: None,
        latest_edit: None,
        encrypted: true,
        shield: Shield::None,
        shared: None,
        html: None,
        addressed: None,
        caption_html: None,
        image: None,
        file: None,
        utd: None,
        replaces: Replaces::Text,
        unsent: None,
        emoji: Arc::default(),
    }));
    row
}

/// The account's own message `key`, formatted as `html`.
fn formatted(key: u64, html: &str, replaces: Replaces) -> TimelineRow {
    let mut row = own(key);
    row.content = RowContent::Message {
        body: "[Spoiler]".to_owned(),
        sent_as: SentAs::Text,
    };
    if let Some(source) = row.source.as_mut().map(Arc::make_mut) {
        source.replaces = replaces;
        if replaces == Replaces::Text {
            source.html = Some(html.into());
        } else {
            source.caption_html = Some(html.into());
        }
    }
    row
}

/// Says whether `writing.composer.markdown` is on for room 1 and its threads.
fn markdown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, on: bool) {
    markdown_of(workspace, cx, on, on);
}

/// Says whether `writing.composer.markdown` is on for room 1 and, apart from it, for
/// its threads.
fn markdown_of(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    room: bool,
    thread: bool,
) {
    setting_of(workspace, cx, "writing.composer.markdown", [room, thread]);
}

/// Says whether the setting `key` is on for room 1 and for its threads.
pub(super) fn setting_of(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: &str,
    [room, thread]: [bool; 2],
) {
    workspace.update_in(cx, |ws, _, cx| {
        let handle = Arc::clone(&ws.accounts.first().expect("the account").handle);
        let values = |on: bool| RoomSettingValues(vec![(key.to_owned(), Some(on.into()))]);
        let event = AccountEvent::RoomSettings {
            room: RoomKey(1),
            values: values(room),
            in_thread: values(thread),
        };
        let syncing = AccountState::Syncing;
        ws.features
            .before_event(0, "acct-test", &handle, syncing, &event, cx);
        cx.notify();
    });
    cx.run_until_parked();
}

/// Replaces the workspace with the preset `classic`, whose panels are
/// numbered afresh, and gives the panel that shows the room then.
fn load_layout(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    load_layout_named(workspace, cx, "classic")
}

/// Opens the layout `name`, and gives the panel that has the focus then.
fn load_layout_named(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    name: &str,
) -> PanelId {
    let layout = actions::OpenLayout {
        name: Some(name.to_owned()),
        place: None,
    };
    workspace.update_in(cx, |ws, window, cx| ws.open_layout(&layout, window, cx));
    cx.run_until_parked();
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Opens the focused room again in a new group beside it, whose panel it
/// gives.
fn split(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.dispatch_action(actions::SplitRight);
    cx.run_until_parked();
    // The new tab's first entry is the room.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Opens room 1 with its timeline's `rows`, where the account may delete
/// its own messages and, with `others`, everybody's.
fn open(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    rows: Vec<TimelineRow>,
    others: bool,
) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model
                .redact_rights
                .insert(RoomKey(1), RedactRights { own: true, others });
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let rows = rows.into_iter().collect();
    feed(workspace, cx, vec![VectorDiff::Reset { values: rows }]);
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Opens thread 7 of room 1 from `from`, with two rows.
fn open_thread(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    from: PanelId,
) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        let event = ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(7),
            diffs: vec![VectorDiff::Reset {
                values: [message_row(1, false), own(2)].into_iter().collect(),
            }],
        };
        ws.threads.apply(0, event);
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Selects row `key` of the focused timeline.
fn select(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) {
    workspace.update(cx, |ws, cx| ws.select_row(key, cx));
    cx.run_until_parked();
}

/// The row `panel` edits and its question before a deletion, as its
/// snapshot gives them.
fn state(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: PanelId,
) -> (Option<u64>, Option<Box<DeletionSnap>>) {
    cx.update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
        Some(
            ModelSnap::Timeline {
                editing, deletion, ..
            }
            | ModelSnap::Thread {
                editing, deletion, ..
            },
        ) => (editing, deletion),
        _ => (None, None),
    })
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let status = workspace.read(cx).status.clone();
        status.as_deref().map(str::to_owned)
    })
}

/// What an edit has in the composer is no message to send, so it is not
/// taken for one that goes to several rooms (B358).
#[gpui::test]
fn an_edit_is_not_broadcast(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(2)], false);
    workspace.update_in(cx, Workspace::edit_last);
    cx.run_until_parked();
    let held = draft(&workspace, cx, panel, false);
    assert_ne!(held, "");
    workspace.update_in(cx, |ws, window, cx| {
        let asked = Broadcast {
            text: None,
            to: None,
        };
        ws.open_broadcast(panel.raw(), asked, window, cx)
            .expect("a panel with a composer");
        assert!(ws.broadcasts.flow.is_none());
    });
    let says = status(&workspace, cx).expect("it says why");
    assert!(says.contains("finish the edit"), "{says}");
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
    assert_eq!(draft(&workspace, cx, panel, false), held);
    assert_eq!(sent(&changes), []);
}

/// `e` on the selected message puts its text in the composer, where typing
/// goes on at its end, and `enter` sends the new text for that row. The
/// draft that was there comes back with its reply target.
#[gpui::test]
fn e_edits_the_selected_message_and_the_draft_comes_back(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let acct = handle.acct();
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![message_row(1, false), own(2)], false);
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&panel.raw()).cloned();
        let composer = composer.expect("a composer");
        composer.update(cx, |state, cx| {
            state.set_value("half a thought", window, cx);
        });
        let target = Target {
            acct,
            room: RoomKey(1),
        };
        ws.timeline_ui.entry(panel.raw()).or_default().reply_to = Some(ReplyTo {
            notify: false,
            ..ReplyTo::of(1, target)
        });
    });

    select(&workspace, cx, 2);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
    assert_eq!(draft(&workspace, cx, panel, false), "message 2");
    let replies = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel.raw()].reply_to);
    assert!(replies.is_none(), "an edit is no reply");

    cx.simulate_input("!");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let edit = edit_to("message 2!");
    assert_eq!(sent(&changes), [(None, 2, edit, false)]);
    assert_eq!(state(&workspace, cx, panel).0, None, "the edit is over");
    assert_eq!(draft(&workspace, cx, panel, false), "half a thought");
    let reply = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel.raw()].reply_to);
    let reply = reply.map(|reply| (reply.row, reply.notify));
    assert_eq!(reply, Some((RowKey(1), false)), "with its bell");
}

/// `up` in an empty composer edits the account's latest message that can be
/// edited, past another's and one that was not sent, and selects it. An edit
/// that changes nothing sends nothing, and in text `up` stays the caret's.
#[gpui::test]
fn up_in_an_empty_composer_edits_the_latest_own_message(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let mut failed = own(4);
    failed.send_state = SendState::Failed(SendFailure::Other);
    let rows = vec![own(1), own(2), message_row(3, false), failed];
    let panel = open(&workspace, cx, rows, false);

    cx.simulate_keystrokes("i up");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
    let selected = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel.raw()].selected);
    assert_eq!(selected, Some(RowKey(2)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, None);
    assert_eq!(draft(&workspace, cx, panel, false), "");
    assert_eq!(sent(&changes), [], "nothing changed, so nothing is sent");

    cx.simulate_input("some text");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, None);
    assert_eq!(draft(&workspace, cx, panel, false), "some text");
}

/// `escape` cancels an edit and leaves the keys in the composer; the bar's
/// button does the same. An edit gone straight to from another keeps the
/// first draft.
#[gpui::test]
fn an_edit_is_cancelled_by_escape_and_by_its_button(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1), own(2)], false);
    cx.simulate_keystrokes("i");
    cx.simulate_input("a draft");
    cx.simulate_keystrokes("escape");

    for button in [false, true] {
        select(&workspace, cx, 1);
        cx.simulate_keystrokes("e escape");
        cx.run_until_parked();
        assert_eq!(state(&workspace, cx, panel).0, None);
        cx.simulate_keystrokes("escape");
        select(&workspace, cx, 1);
        cx.simulate_keystrokes("e");
        cx.run_until_parked();
        select(&workspace, cx, 2);
        cx.dispatch_action(super::super::message_edit_actions::EditMessage);
        cx.run_until_parked();
        assert_eq!(state(&workspace, cx, panel).0, Some(2));
        assert_eq!(draft(&workspace, cx, panel, false), "message 2");
        if button {
            let at = drawn(cx, "kyubi.panel.timeline.", ".edit.cancel");
            click(cx, at);
        } else {
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
        assert_eq!(state(&workspace, cx, panel).0, None);
        assert_eq!(draft(&workspace, cx, panel, false), "a draft");
        cx.simulate_input("s");
        assert_eq!(draft(&workspace, cx, panel, false), "a drafts");
        cx.simulate_keystrokes("backspace escape");
        cx.run_until_parked();
    }
    assert_eq!(sent(&changes), []);
}

/// What cannot be edited is refused with the reason: another member's
/// message, a message another account's key decrypted, and one that is not
/// text. `delete` on another's message needs the right to it.
#[gpui::test]
fn what_an_account_may_not_change_is_refused(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (other, _) = Changing::start(false, false);
    let by = other.acct();
    let (workspace, cx) = workspace_of(cx, vec![handle, other]);
    let mut pooled = own(2);
    pooled.pool = Some(RowPool::Shown {
        by,
        room: RoomKey(1),
        shield: Shield::None,
    });
    let mut unknown = own(3);
    unknown.content = RowContent::Undecryptable;
    let panel = open(
        &workspace,
        cx,
        vec![message_row(1, false), pooled, unknown],
        false,
    );
    for key in 1..=3 {
        select(&workspace, cx, key);
        cx.simulate_keystrokes("e");
        cx.run_until_parked();
        assert_eq!(state(&workspace, cx, panel).0, None, "row {key}");
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.starts_with("Refused: "), "row {key}: {said}");
    }
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).1, None);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("may not delete"), "{said}");
    assert_eq!(sent(&changes), []);
}

/// Where the account only reads (D350), it edits and deletes nothing and
/// sends nothing again, and nothing is asked first. What was never sent it
/// may still take back, since nobody else hears of that. A room whose
/// threads are open for writing keeps them so.
#[gpui::test]
fn a_read_only_room_changes_nothing_others_see(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (workspace, cx) = workspace(cx, handle);
    let mut failed = own(2);
    failed.send_state = SendState::Failed(SendFailure::Other);
    let panel = open(&workspace, cx, vec![own(1), failed], true);
    setting_of(&workspace, cx, "writing.composer.read_only", [true, false]);
    hold(&workspace, cx, Some((5, What::Message)));
    select(&workspace, cx, 1);
    for keys in ["e", "shift-d", "g a"] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let said = status(&workspace, cx);
        assert_eq!(said.as_deref(), Some(REFUSED), "{keys}");
        assert_eq!(state(&workspace, cx, panel), (None, None), "{keys}");
        workspace.update(cx, |ws, _| ws.status = None);
    }
    select(&workspace, cx, 2);
    cx.simulate_keystrokes("shift-d enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("g x enter");
    cx.run_until_parked();
    let taken_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    let both = [
        (None, 2, taken_back, true),
        (None, 0, Change::GiveUp { held: 5 }, true),
    ];
    assert_eq!(sent(&changes), both);

    let thread = open_thread(&workspace, cx, panel);
    let at = drawn(cx, "kyubi.panel.thread.", ".row.2");
    right_click(cx, at);
    pick(cx, "edit");
    assert_eq!(state(&workspace, cx, thread).0, Some(2));
}

/// `shift-d` and `delete` ask first, naming the account; `escape` keeps the
/// message and `enter` deletes it, confirmed for that account. The question
/// is not asked twice where `writing.composer.confirm_send` asks (SA-15).
#[gpui::test]
fn a_deletion_asks_first(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![message_row(1, false), own(2)], true);
    select(&workspace, cx, 2);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert_eq!((asked.row, asked.unsent), (Some(2), false));
    assert!(asked.text.contains("Account 1"), "{}", asked.text);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).1, None);
    assert_eq!(sent(&changes), [], "kept");

    let gone = Change::Delete {
        confirmed: false,
        unsent: false,
        reason: None,
    };
    cx.simulate_keystrokes("delete enter");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).1, None);
    assert_eq!(sent(&changes), [(None, 2, gone.clone(), true)]);

    // A moderator deletes another member's message, by the mouse alone.
    let at = drawn(cx, "kyubi.panel.timeline.", ".row.1");
    right_click(cx, at);
    pick(cx, "delete");
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert!(asked.text.contains("another member"), "{}", asked.text);
    let at = drawn(cx, "kyubi.panel.timeline.", ".delete.confirm");
    click(cx, at);
    assert_eq!(state(&workspace, cx, panel).1, None);
    assert_eq!(sent(&changes).last(), Some(&(None, 1, gone, true)));
}

/// The mouse's side buttons lead nowhere while the question waits: a jump
/// would take the panel, and the question with it, away (D205).
#[gpui::test]
fn a_jump_by_mouse_waits_for_the_question(cx: &mut TestAppContext) {
    let (handle, _) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(2)], true);
    let focused = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw())
    };
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    side_button(cx, BACK);
    assert_eq!(focused(cx), panel.raw(), "back in the room");
    select(&workspace, cx, 2);
    cx.dispatch_action(super::super::message_edit_actions::DeleteMessage);
    cx.run_until_parked();
    assert!(state(&workspace, cx, panel).1.is_some());
    side_button(cx, FORWARD);
    assert!(state(&workspace, cx, panel).1.is_some());
    assert_eq!(focused(cx), panel.raw());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    side_button(cx, FORWARD);
    assert_ne!(focused(cx), panel.raw(), "and jumps once it is answered");
}

/// A message that never went out is taken back, not redacted, and one that
/// another account's key decrypted names that account first (KS-24).
#[gpui::test]
fn the_question_says_what_the_deletion_does(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (other, _) = Changing::start(false, false);
    let by = other.acct();
    let (workspace, cx) = workspace_of(cx, vec![handle, other]);
    let mut failed = own(1);
    failed.send_state = SendState::Failed(SendFailure::Other);
    let mut pooled = message_row(2, false);
    pooled.pool = Some(RowPool::Shown {
        by,
        room: RoomKey(1),
        shield: Shield::None,
    });
    let panel = open(&workspace, cx, vec![failed, pooled], true);

    select(&workspace, cx, 1);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert!(asked.unsent, "{}", asked.text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };

    select(&workspace, cx, 2);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert!(asked.text.contains("Account 2"), "{}", asked.text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let gone = Change::Delete {
        confirmed: true,
        unsent: false,
        reason: None,
    };
    assert_eq!(
        sent(&changes),
        [(None, 1, back, true), (None, 2, gone, true)]
    );
}

/// An edit emptied of its text asks to delete the message: `escape` goes
/// back to the edit, and `enter` deletes the message and ends the edit.
#[gpui::test]
fn an_emptied_edit_asks_to_delete(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    cx.simulate_keystrokes("i");
    cx.simulate_input("later");
    cx.simulate_keystrokes("escape");
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "  ");
    assert!(state(&workspace, cx, panel).1.is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel), (Some(1), None));
    // The keys are back in the composer.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(state(&workspace, cx, panel).1.is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel), (None, None));
    let gone = Change::Delete {
        confirmed: false,
        unsent: false,
        reason: None,
    };
    assert_eq!(sent(&changes), [(None, 1, gone, true)]);
    assert_eq!(draft(&workspace, cx, panel, false), "later");
}

/// Where `writing.composer.confirm_send` asks, an edit waits behind its question
/// with its text still in the composer, and goes out confirmed.
#[gpui::test]
fn an_edit_waits_for_the_send_confirmation(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "better");
    let (what, _) = super::waiting(&workspace, cx).expect("the edit waits");
    assert_eq!(what, "edit");
    assert_eq!(state(&workspace, cx, panel).0, Some(1));
    assert_eq!(draft(&workspace, cx, panel, false), "better");
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(super::waiting(&workspace, cx), None);
    assert_eq!(state(&workspace, cx, panel).0, None);
    let edit = edit_to("better");
    assert_eq!(
        sent(&changes),
        [(None, 1, edit.clone(), false), (None, 1, edit, true)]
    );
}

/// An edit the account refuses stays open with its text, and says why.
#[gpui::test]
fn a_refused_edit_stays_open(cx: &mut TestAppContext) {
    let (handle, _) = Changing::start(false, true);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "better");
    assert_eq!(state(&workspace, cx, panel).0, Some(1));
    assert_eq!(draft(&workspace, cx, panel, false), "better");
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("not edited"), "{said}");
}

/// An edit's text goes out as it stands, a `/` at its start too: it is no
/// command.
#[gpui::test]
fn an_edit_is_never_a_command(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "/shrug");
    let edit = edit_to("/shrug");
    assert_eq!(sent(&changes), [(None, 1, edit, false)]);
}

/// `/paste` run by its action puts the clipboard's text into no edit, not
/// even one emptied of its text (D670).
#[gpui::test]
fn a_paste_command_goes_into_no_edit(cx: &mut TestAppContext) {
    let (handle, _changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("a log".to_owned()));
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers[&panel.raw()].clone();
        composer.update(cx, |state, cx| state.set_value("", window, cx));
    });
    cx.dispatch_action(crate::accounts::composer::RunCommand {
        line: "/paste".to_owned(),
    });
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx, panel, false), "");
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("holds a draft"), "{said}");
}

/// A thread panel edits and deletes as a timeline does, naming its thread,
/// from the keys and from the message's menu.
#[gpui::test]
fn a_thread_panel_edits_and_deletes(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let from = open(&workspace, cx, vec![message_row(1, false)], false);
    let panel = open_thread(&workspace, cx, from);

    let at = drawn(cx, "kyubi.panel.thread.", ".row.2");
    right_click(cx, at);
    pick(cx, "edit");
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
    assert_eq!(draft(&workspace, cx, panel, true), "message 2");
    cx.simulate_input("?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, None);
    let edit = edit_to("message 2?");
    assert_eq!(sent(&changes), [(Some(7), 2, edit, false)]);

    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    assert!(state(&workspace, cx, panel).1.is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let gone = Change::Delete {
        confirmed: false,
        unsent: false,
        reason: None,
    };
    assert_eq!(sent(&changes).last(), Some(&(Some(7), 2, gone, true)));
}

/// An edit in a thread goes by the thread's settings, not by the room's.
#[gpui::test]
fn an_edit_in_a_thread_goes_by_its_markdown_setting(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let from = open(&workspace, cx, vec![own(1)], false);
    markdown_of(&workspace, cx, false, true);
    let _thread = open_thread(&workspace, cx, from);
    let at = drawn(cx, "kyubi.panel.thread.", ".row.2");
    right_click(cx, at);
    pick(cx, "edit");
    cx.simulate_input("?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let edit = Change::Edit {
        text: "message 2?".into(),
        markdown: true,
    };
    assert_eq!(sent(&changes), [(Some(7), 2, edit, false)]);
}

/// An edit and a question follow their message when the timeline gives it a
/// new key.
#[gpui::test]
fn an_edit_follows_its_message(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let rows = [own(9)].into_iter().collect();
        let diffs = vec![VectorDiff::Reset { values: rows }];
        let carried = [(RowKey(1), RowKey(9))];
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &carried));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(9));
    type_and_send(&workspace, cx, panel, false, "moved");
    let edit = edit_to("moved");
    assert_eq!(sent(&changes), [(None, 9, edit, false)]);
}

/// A loaded layout numbers the panels afresh. The edit goes with its
/// composer to the panel that shows the room, with the draft it put aside;
/// so does a question.
#[gpui::test]
fn an_edit_survives_a_loaded_layout(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let _first = open(&workspace, cx, vec![own(1)], false);
    let panel = split(&workspace, cx);
    cx.simulate_keystrokes("i");
    cx.simulate_input("half a thought");
    cx.simulate_keystrokes("escape");
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();

    let moved = load_layout(&workspace, cx);
    assert_ne!(moved, panel, "the layout numbers its panels afresh");
    assert_eq!(state(&workspace, cx, moved).0, Some(1));
    type_and_send(&workspace, cx, moved, false, "better");
    assert!(super::waiting(&workspace, cx).is_some());

    // The confirmation that waits finds the panel too.
    let again = load_layout(&workspace, cx);
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    let edit = edit_to("better");
    assert_eq!(
        sent(&changes),
        [(None, 1, edit.clone(), false), (None, 1, edit, true)]
    );
    assert_eq!(state(&workspace, cx, again).0, None);
    assert_eq!(draft(&workspace, cx, again, false), "half a thought");

    select(&workspace, cx, 1);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let last = load_layout(&workspace, cx);
    assert!(state(&workspace, cx, last).1.is_some());
}

/// An edit in a panel that a layout leaves behind ends, and says so: the
/// layout before it comes back with the draft the edit had put aside, never
/// with the edit's text as a new message.
#[gpui::test]
fn an_edit_left_behind_ends(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let edited = open(&workspace, cx, vec![own(1)], false);
    cx.simulate_keystrokes("i");
    cx.simulate_input("half a thought");
    cx.simulate_keystrokes("escape");
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, edited).0, Some(1));

    let _second = split(&workspace, cx);
    let shown = load_layout(&workspace, cx);
    assert_eq!(state(&workspace, cx, shown).0, None);
    // The room's one draft, which the edit had put aside, shows here (D412).
    assert_eq!(draft(&workspace, cx, shown, false), "half a thought");
    assert_eq!(status(&workspace, cx).as_deref(), Some(EDIT_ENDED));

    load_layout_named(&workspace, cx, "previous");
    assert_eq!(state(&workspace, cx, edited).0, None);
    assert_eq!(draft(&workspace, cx, edited, false), "half a thought");
    assert_eq!(sent(&changes), []);
}

/// Room 1 as the preview, where message 1 is edited to say "better" over a
/// draft.
fn edited_preview(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.dispatch_action(actions::OpenNavigator);
    show(workspace, cx, 1);
    let rows = vec![own(1)].into_iter().collect();
    feed(workspace, cx, vec![VectorDiff::Reset { values: rows }]);
    cx.simulate_keystrokes("i");
    cx.simulate_input("half a thought");
    cx.simulate_keystrokes("escape");
    select(workspace, cx, 1);
    cx.simulate_keystrokes("e secondary-a");
    cx.simulate_input("better");
    cx.run_until_parked();
}

/// Goes to room `room` as a click on it does, and gives its panel.
fn show(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.preview_room(0, RoomKey(room), true, window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.layout.panels().len(), 2, "the navigator and the room");
        ws.layout.focused_panel()
    })
}

/// Where only asking makes a tab, an edit waits in its room while another
/// takes the room's place, follows its message to another row, and goes on
/// when the room is back, with the draft it had put aside behind it.
#[gpui::test]
fn an_edit_waits_in_its_room(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    edited_preview(&workspace, cx);
    let other = show(&workspace, cx, 2);
    assert_eq!(state(&workspace, cx, other).0, None);
    assert_eq!(draft(&workspace, cx, other, false), "");
    workspace.update(cx, |ws, _| {
        let carried = std::iter::once((1, 9)).collect();
        ws.edits.carry(0, RoomKey(1), &carried);
    });
    let back = show(&workspace, cx, 1);
    assert_eq!(state(&workspace, cx, back).0, Some(9));
    assert_eq!(draft(&workspace, cx, back, false), "better");
    cx.simulate_keystrokes("i enter");
    cx.run_until_parked();
    assert_eq!(sent(&changes), [(None, 9, edit_to("better"), false)]);
    assert_eq!(state(&workspace, cx, back).0, None);
    assert_eq!(draft(&workspace, cx, back, false), "half a thought");
}

/// An edit that was sent before another room took the place is over once it
/// is queued, and waits on when it is refused. One in a preview that the
/// user closes ends with it.
#[gpui::test]
fn an_edit_left_on_its_way_ends_with_its_answer(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (handle, _, owed) = Changing::slow();
    let (workspace, cx) = workspace(cx, handle);
    let answer = |cx: &mut VisualTestContext, answer| {
        let done = owed.lock().expect("the answers").pop();
        let _heard = done.expect("an edit waits for its answer").send(answer);
        cx.run_until_parked();
    };
    edited_preview(&workspace, cx);
    cx.simulate_keystrokes("enter");
    show(&workspace, cx, 2);
    answer(cx, Err(SendError::NotEditable));
    let back = show(&workspace, cx, 1);
    assert_eq!(state(&workspace, cx, back).0, Some(1));
    assert_eq!(draft(&workspace, cx, back, false), "better");

    cx.simulate_keystrokes("i enter");
    show(&workspace, cx, 2);
    answer(cx, Ok(()));
    let back = show(&workspace, cx, 1);
    assert_eq!(state(&workspace, cx, back).0, None);
    assert_eq!(draft(&workspace, cx, back, false), "half a thought");

    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    cx.dispatch_action(actions::Close);
    cx.run_until_parked();
    let back = show(&workspace, cx, 1);
    assert_eq!(state(&workspace, cx, back).0, None, "closed, so ended");
}

/// Another account in the same room gets nothing of an edit that waits, and
/// an account that is removed takes its edit with it.
#[gpui::test]
fn an_edit_waits_for_its_own_account(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (one, _) = Changing::start(false, false);
    let (two, _) = Changing::start(false, false);
    let (workspace, cx) = workspace_of(cx, vec![one, two]);
    edited_preview(&workspace, cx);
    let look = |cx: &mut VisualTestContext, account| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.show_room(account, RoomKey(1), window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
    };
    let other = look(cx, 1);
    assert_eq!(state(&workspace, cx, other).0, None);
    assert_eq!(draft(&workspace, cx, other, false), "");
    let back = look(cx, 0);
    assert_eq!(state(&workspace, cx, back).0, Some(1));
    assert_eq!(draft(&workspace, cx, back, false), "better");

    let _other = look(cx, 1);
    workspace.update(cx, |ws, cx| {
        assert!(ws.edits.waits_in(0, RoomKey(1)));
        ws.account_removed(0, cx);
        assert!(!ws.edits.waits_in(0, RoomKey(1)));
    });
}

/// A room that is open in a tab too is gone to there, so the edit goes on
/// there when the preview makes way.
#[gpui::test]
fn an_edit_goes_on_in_the_rooms_other_tab(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    edited_preview(&workspace, cx);
    let preview = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let tab = split(&workspace, cx);
    assert_eq!(draft(&workspace, cx, tab, false), "half a thought");
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.layout.is_preview(preview) && !ws.layout.is_preview(tab));
        ws.preview_room(0, RoomKey(2), true, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, tab).0, Some(1));
    assert_eq!(draft(&workspace, cx, tab, false), "better");
    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(tab.raw(), window, cx);
    });
    cx.simulate_keystrokes("i enter");
    cx.run_until_parked();
    assert_eq!(sent(&changes), [(None, 1, edit_to("better"), false)]);
    assert_eq!(draft(&workspace, cx, tab, false), "half a thought");
}

/// A deletion that has to be confirmed after another layout was opened asks
/// in no panel of it, whatever that panel's number is.
#[gpui::test]
fn a_deletion_answered_in_another_layout_asks_nowhere(cx: &mut TestAppContext) {
    let (handle, changes, owed) = Changing::slow();
    let (workspace, cx) = workspace(cx, handle);
    let _first = open(&workspace, cx, vec![own(1)], false);
    let panel = split(&workspace, cx);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("shift-d enter");
    cx.run_until_parked();
    assert_eq!(sent(&changes).len(), 1);
    assert_ne!(load_layout(&workspace, cx), panel);
    let done = owed.lock().expect("the answers").pop();
    let _heard = done
        .expect("the deletion waits")
        .send(Err(SendError::ConfirmSend));
    cx.run_until_parked();
    assert_eq!(super::waiting(&workspace, cx), None);
    let says = status(&workspace, cx).expect("it says so");
    assert!(says.contains("Nothing was changed"), "{says}");
}

/// The text of an edit is not sent to other rooms as a new message, and stays
/// in the composer (B443).
#[gpui::test]
fn an_edit_goes_to_no_other_room(cx: &mut TestAppContext) {
    let (handle, _) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.simulate_input(" and more");
    cx.run_until_parked();
    let text = draft(&workspace, cx, panel, false);
    let send = |cx: &mut VisualTestContext, given: Option<&str>| {
        let asked = Broadcast {
            text: given.map(str::to_owned),
            to: None,
        };
        workspace.update_in(cx, |ws, window, cx| {
            assert_eq!(ws.open_broadcast(panel.raw(), asked, window, cx), Ok(()));
        });
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| ws.broadcasts.flow.is_some())
    };
    assert!(!send(cx, None));
    let says = status(&workspace, cx).expect("it says so");
    assert!(says.contains("finish the edit"), "{says}");
    assert!(!send(cx, Some("something else")));
    assert_eq!(state(&workspace, cx, panel).0, Some(1));
    assert_eq!(draft(&workspace, cx, panel, false), text);
}

/// An edit never goes to another panel's draft: a loaded layout may give the
/// panel it carries the number another panel had.
#[gpui::test]
fn an_edit_never_takes_another_panels_draft(cx: &mut TestAppContext) {
    let (handle, _) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let _first = open(&workspace, cx, vec![own(1)], false);
    let edited = load_layout(&workspace, cx);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, edited).0, Some(1));

    // The same room in a second panel, with a draft of its own.
    let second = split(&workspace, cx);
    assert_ne!(second, edited);
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&second.raw()).cloned();
        let composer = composer.expect("the second panel shows the room");
        composer.update(cx, |state, cx| state.set_value("a new one", window, cx));
    });

    let reused = load_layout(&workspace, cx);
    assert_eq!(reused, edited, "the number is used again");
    assert_eq!(draft(&workspace, cx, reused, false), "a new one");
    assert_eq!(state(&workspace, cx, reused), (None, None));
}

/// While an edit waits for its confirmation no other begins, and cancelling
/// the edit takes its question away, so that it is never sent.
#[gpui::test]
fn a_waiting_edit_is_the_only_one_and_goes_when_cancelled(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1), own(2)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "better");
    assert!(super::waiting(&workspace, cx).is_some());

    let at = drawn(cx, "kyubi.panel.timeline.", ".row.2");
    right_click(cx, at);
    pick(cx, "edit");
    assert_eq!(state(&workspace, cx, panel).0, Some(1));
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("waits for confirmation"), "{said}");

    let at = drawn(cx, "kyubi.panel.timeline.", ".edit.cancel");
    click(cx, at);
    assert_eq!(state(&workspace, cx, panel).0, None);
    assert_eq!(super::waiting(&workspace, cx), None);
    assert_eq!(sent(&changes).len(), 1, "nothing goes out any more");

    // The composer edits again after it.
    cx.simulate_keystrokes("escape");
    select(&workspace, cx, 2);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(2));
}

/// The answer to an edit finds it after a sync gave its row another key and
/// a layout its panel another number, and an answer that comes after the
/// edit was cancelled changes nothing.
#[gpui::test]
fn a_late_answer_finds_its_edit(cx: &mut TestAppContext) {
    let (handle, changes, owed) = Changing::slow();
    let (workspace, cx) = workspace(cx, handle);
    let answer = |cx: &mut VisualTestContext, answer| {
        let done = owed.lock().expect("the answers").pop();
        let _heard = done.expect("an edit waits for its answer").send(answer);
        cx.run_until_parked();
    };
    let panel = open(&workspace, cx, vec![own(1)], false);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "better");
    workspace.update(cx, |ws, _| {
        let carried = std::iter::once((1, 9)).collect();
        ws.edits.carry(0, RoomKey(1), &carried);
    });
    let panel = load_layout(&workspace, cx);
    assert_eq!(state(&workspace, cx, panel).0, Some(9));
    answer(cx, Ok(()));
    assert_eq!(state(&workspace, cx, panel).0, None, "the edit is over");
    assert_eq!(draft(&workspace, cx, panel, false), "");

    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    type_and_send(&workspace, cx, panel, false, "again");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, None);
    answer(cx, Err(SendError::ConfirmSend));
    assert_eq!(super::waiting(&workspace, cx), None);
    assert_eq!(sent(&changes).len(), 2);
}

/// A message that hides text opens as Markdown that hides it again, a
/// caption too, and is not opened where the room's composer reads none. The
/// edit says how its text is to be read.
#[gpui::test]
fn hidden_text_stays_hidden(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let html = "<span data-mx-spoiler>secret</span>";
    let caption = Replaces::Caption { given: true };
    let mut bare = own(3);
    if let Some(source) = bare.source.as_mut().map(Arc::make_mut) {
        source.replaces = Replaces::Caption { given: false };
    }
    let rows = vec![
        formatted(1, html, Replaces::Text),
        formatted(2, html, caption),
        bare,
    ];
    let panel = open(&workspace, cx, rows, false);
    let begin = |cx: &mut VisualTestContext, key| {
        select(&workspace, cx, key);
        cx.simulate_keystrokes("e");
        cx.run_until_parked();
    };

    for key in [1, 2] {
        begin(cx, key);
        assert_eq!(state(&workspace, cx, panel).0, None, "row {key}");
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.contains("hides text"), "{said}");
    }
    begin(cx, 3);
    assert_eq!(
        draft(&workspace, cx, panel, false),
        "",
        "its name is no text"
    );
    cx.simulate_keystrokes("escape escape");

    markdown(&workspace, cx, true);
    for key in [2, 1] {
        begin(cx, key);
        assert_eq!(draft(&workspace, cx, panel, false), "||secret||");
        if key == 2 {
            cx.simulate_keystrokes("escape escape");
        }
    }
    // Turned off meanwhile, the account is still told what the text is.
    markdown(&workspace, cx, false);
    cx.simulate_input(" and more");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let edit = Change::Edit {
        text: "||secret|| and more".into(),
        markdown: true,
    };
    assert_eq!(sent(&changes), [(None, 1, edit, false)]);
}

/// The number of a request that has not failed and takes long.
const LATE: u64 = 99;

/// Has the account say that request `id` of room 1, which does `what`, was
/// refused, or that nothing holds the room back.
fn hold(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, held: Option<(u64, What)>) {
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.apply(AccountEvent::Held {
                room: RoomKey(1),
                held: held.map(|(id, what)| Held {
                    id,
                    what,
                    why: (id != LATE).then_some(SendFailure::Other),
                    retried: what == What::Unknown || id == LATE,
                }),
            });
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// What the bar over the composers of room 1 says.
fn bar(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let held = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.accounts.first().expect("the account").held[&RoomKey(1)]
    });
    said(held)
}

/// What `panel` says over its composer that was not sent.
fn unsent(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: PanelId,
) -> Option<&'static str> {
    cx.update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
        Some(ModelSnap::Timeline { unsent, .. } | ModelSnap::Thread { unsent, .. }) => {
            unsent.map(|u| u.what)
        }
        _ => None,
    })
}

/// What was not sent is said over the composer, with a button for each way
/// out, though no row of the panel is of it. A message is taken back after
/// a question; anything else is given up at once.
#[gpui::test]
fn what_was_not_sent_is_sent_again_or_given_up(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    assert_eq!(unsent(&workspace, cx, panel), None);

    hold(&workspace, cx, Some((5, What::Deletion)));
    assert_eq!(unsent(&workspace, cx, panel), Some("deletion"));
    let text = bar(&workspace, cx);
    assert!(!text.contains("keeps trying"), "{text}");
    let at = drawn(cx, "kyubi.panel.timeline.", ".unsent.send_again");
    click(cx, at);
    cx.run_until_parked();
    let at = drawn(cx, "kyubi.panel.timeline.", ".unsent.give_up");
    click(cx, at);
    cx.run_until_parked();

    hold(&workspace, cx, Some((6, What::Reaction)));
    assert_eq!(unsent(&workspace, cx, panel), Some("reaction"));
    cx.simulate_keystrokes("g a g x");
    cx.run_until_parked();

    // What is not known is not given up: it may not be what failed.
    hold(&workspace, cx, Some((8, What::Unknown)));
    assert_eq!(unsent(&workspace, cx, panel), Some("unknown"));
    let text = bar(&workspace, cx);
    assert!(text.contains("Kyubi keeps trying"), "{text}");
    let offered = cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        all.iter().any(|d| d.id.ends_with(".unsent.give_up"))
    });
    assert!(!offered);
    cx.simulate_keystrokes("g x");
    cx.run_until_parked();
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("not known"), "{said}");

    // `escape` keeps the message, `enter` takes it back.
    hold(&workspace, cx, Some((7, What::Message)));
    for key in ["escape", "enter"] {
        cx.simulate_keystrokes("g x");
        cx.run_until_parked();
        let asked = state(&workspace, cx, panel).1.expect("a question");
        assert_eq!((asked.row, asked.unsent), (None, true), "{}", asked.text);
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(state(&workspace, cx, panel).1, None);
    }
    assert_eq!(
        sent(&changes),
        [
            (None, 0, Change::SendAgain { held: 5 }, false),
            (None, 0, Change::GiveUp { held: 5 }, true),
            (None, 0, Change::SendAgain { held: 6 }, false),
            (None, 0, Change::GiveUp { held: 6 }, true),
            (None, 0, Change::GiveUp { held: 7 }, true),
        ]
    );
}

/// D794: what takes long and has not failed is said with no way out, by
/// button or key.
#[gpui::test]
fn what_takes_long_is_said_without_a_way_out(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    hold(&workspace, cx, Some((LATE, What::Deletion)));
    assert_eq!(unsent(&workspace, cx, panel), Some("deletion"));
    assert_eq!(
        bar(&workspace, cx),
        "A message is still being deleted. Kyubi keeps trying. What you write after it waits."
    );
    let offered = cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        all.iter().any(|d| d.id.contains(".unsent."))
    });
    assert!(!offered);
    for keys in ["g a", "g x"] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }
    assert_eq!(sent(&changes), []);
    hold(&workspace, cx, None);
    assert_eq!(unsent(&workspace, cx, panel), None);
}

/// A room has one queue for its timeline and its threads, so a thread's
/// panel says what holds it back as well, and acts on it.
#[gpui::test]
fn a_thread_panel_says_what_holds_its_room_back(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let room = open(&workspace, cx, vec![message_row(1, false)], false);
    let thread = open_thread(&workspace, cx, room);
    hold(&workspace, cx, Some((5, What::Edit)));
    for panel in [room, thread] {
        assert_eq!(unsent(&workspace, cx, panel), Some("edit"));
    }
    let at = drawn(cx, "kyubi.panel.thread.", ".unsent.send_again");
    click(cx, at);
    cx.run_until_parked();
    cx.simulate_keystrokes("g x");
    cx.run_until_parked();
    assert_eq!(
        sent(&changes),
        [
            (Some(7), 0, Change::SendAgain { held: 5 }, false),
            (Some(7), 0, Change::GiveUp { held: 5 }, true),
        ]
    );
    hold(&workspace, cx, None);
    for panel in [room, thread] {
        assert_eq!(unsent(&workspace, cx, panel), None);
    }
}

/// Sending again is a send, so it asks where `writing.composer.confirm_send` does;
/// and with nothing that failed there is no bar and nothing to do.
#[gpui::test]
fn sending_again_asks_as_a_send_does(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(true, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx, vec![own(1)], false);
    hold(&workspace, cx, Some((5, What::Edit)));
    cx.simulate_keystrokes("g a");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let again = |confirmed| (None, 0, Change::SendAgain { held: 5 }, confirmed);
    assert_eq!(sent(&changes), [again(false), again(true)]);

    hold(&workspace, cx, None);
    assert_eq!(unsent(&workspace, cx, panel), None);
    cx.simulate_keystrokes("g a g x");
    cx.run_until_parked();
    assert_eq!(sent(&changes).len(), 2);
    let said = status(&workspace, cx);
    assert_eq!(
        said.as_deref(),
        Some("Refused: nothing here failed to be sent")
    );
}

/// A message that says its edit was not sent offers both ways out in its
/// menu, by the names the bar gives them.
#[gpui::test]
fn a_failed_message_s_menu_has_both_ways_out(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let mut row = own(1);
    if let Some(source) = row.source.as_mut().map(Arc::make_mut) {
        source.unsent = Some(Unsent {
            done: Done::Edited,
            failed: Some(SendFailure::Other),
        });
    }
    let _panel = open(&workspace, cx, vec![row], false);
    hold(&workspace, cx, Some((5, What::Edit)));
    for entry in ["send_again", "give_up"] {
        let at = drawn(cx, "kyubi.panel.timeline.", ".row.1");
        right_click(cx, at);
        pick(cx, entry);
    }
    assert_eq!(
        sent(&changes),
        [
            (None, 0, Change::SendAgain { held: 5 }, false),
            (None, 0, Change::GiveUp { held: 5 }, true),
        ]
    );
}

/// A deletion of somebody else's message has a field for a reason, which has
/// the keys and says who can read it; the account's own has one too, behind
/// `r`, so that `enter` still deletes at once (D463). The snapshot gives the reason's length, never the reason.
#[gpui::test]
fn a_moderator_may_give_a_reason(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let rows = vec![own(1), message_row(2, false)];
    let panel = open(&workspace, cx, rows, true);
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert_eq!(asked.reason_chars, Some(0));
    cx.simulate_keystrokes("r");
    cx.simulate_input("typo");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let why = |why: &str| Change::Delete {
        confirmed: false,
        unsent: false,
        reason: Some(why.to_owned()),
    };
    assert_eq!(sent(&changes), [(None, 1, why("typo"), true)]);

    // `escape` in the field keeps the message and gives the keys back.
    select(&workspace, cx, 2);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    cx.simulate_input("not this");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).1, None);
    assert_eq!(sent(&changes).len(), 1);

    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    cx.simulate_input(" off topic ");
    cx.run_until_parked();
    let asked = state(&workspace, cx, panel).1.expect("a question");
    assert_eq!(asked.reason_chars, Some(11));
    assert!(!asked.text.contains("off topic"), "{}", asked.text);
    assert!(asked.text.contains("not encrypted"), "{}", asked.text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(sent(&changes)[1..], [(None, 2, why("off topic"), true)]);

    // The keys are the messages' again.
    select(&workspace, cx, 1);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, panel).0, Some(1));
}

/// An edit in a thread waits as a room's does (D961): another view takes the
/// thread's place beside the room, and the thread opened again goes on with
/// the edit, over the draft it had put aside.
#[gpui::test]
fn an_edit_waits_in_its_thread(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    cx.dispatch_action(actions::OpenNavigator);
    let room = show(&workspace, cx, 1);
    let thread = open_thread(&workspace, cx, room);
    workspace.update_in(cx, Workspace::focus_composer);
    cx.simulate_input("half a thought");
    cx.simulate_keystrokes("escape");
    let at = drawn(cx, "kyubi.panel.thread.", ".row.2");
    right_click(cx, at);
    pick(cx, "edit");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("better");
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, thread).0, Some(2));
    cx.dispatch_action(super::super::room_info::actions::Open);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let open = ws.layout.panels();
        assert!(!open.contains(&thread) && open.contains(&room));
    });
    let back = open_thread(&workspace, cx, room);
    assert_eq!(state(&workspace, cx, back).0, Some(2));
    assert_eq!(draft(&workspace, cx, back, true), "better");
    workspace.update_in(cx, Workspace::focus_composer);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(sent(&changes), [(Some(7), 2, edit_to("better"), false)]);
    assert_eq!(draft(&workspace, cx, back, true), "half a thought");
}

/// The question about a deletion keeps the keys while a tab behind it closes,
/// and has them again when its tab is gone to from a composer, as an open
/// dialog has (D964).
#[gpui::test]
fn a_question_about_a_deletion_has_the_keys_of_its_tab(cx: &mut TestAppContext) {
    let (handle, changes) = Changing::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let asks = open(&workspace, cx, vec![message_row(2, false)], true);
    workspace.update_in(cx, |ws, window, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        model.rooms.push_back(entry(2, false));
        model.rooms.push_back(entry(3, false));
        let group = ws.layout.focus();
        for (room, at) in [(2, 1), (3, 2)] {
            let facts = ws.room_facts(0, RoomKey(room)).expect("it is listed");
            ws.edit(window, cx, |l| l.insert(facts, group, at));
        }
    });
    cx.run_until_parked();
    let show = |panel: PanelId, cx: &mut VisualTestContext| {
        cx.dispatch_action(actions::ActivatePanel { panel: panel.raw() });
        cx.run_until_parked();
    };
    let second = panel_of(&workspace, 2, cx);
    let third = panel_of(&workspace, 3, cx);
    show(asks, cx);
    select(&workspace, cx, 2);
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    cx.simulate_input("off");
    let reason = |cx: &mut VisualTestContext| {
        let asked = state(&workspace, cx, asks).1.expect("a question");
        asked.reason_chars
    };
    let close = drawn(cx, &format!("kyubi.tab.{}.close", third.raw()), "");
    click(cx, close);
    cx.simulate_input(" topic");
    cx.run_until_parked();
    assert_eq!(reason(cx), Some(9), "a close behind it");

    show(second, cx);
    cx.simulate_input("one");
    show(asks, cx);
    cx.simulate_input(" two");
    cx.run_until_parked();
    assert_eq!(reason(cx), Some(13), "from the composer of another");
    assert_eq!(draft(&workspace, cx, second, false), "one");
    assert_eq!(sent(&changes), []);
}
