// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the one-letter keys, the reaction picker and previews
//! must not send (D101, D99): nothing twice for a key held down, nothing to
//! another message than the one picked, nothing while a question or a dialog
//! is open, nothing for a room only looked at, and nothing through another
//! account.

use std::sync::{Arc, Mutex};

use gpui::{
    Entity, KeyUpEvent, Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext,
    point, px,
};
use kyubi_core::layout::OpenKind;
use kyubi_core::send::{ReceiptKind, receipt_check};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendOutcome, Tab};
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{Reaction, RoomKey, RowKey, RowPool, TimelineRow};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use super::Workspace;
use super::drag_tests::{entry, groups, open, panel_of, press, reading, run, status};
use super::preset_tests::workspace_with;
use super::view_tests::{message_row, model};
use crate::accounts::{self, navigator};
use crate::actions::panel::{Drop, Place, What};
use crate::actions::{self, Towards};

/// An actor that notes what it is sent, as `react row key` (with `pooled`
/// when the user confirmed a pooled row), `text`, `read room` and
/// `thread room`, and keeps the answer to a message until it is told.
pub(super) struct Hearing {
    acct: AcctId,
    heard: Mutex<Vec<String>>,
    asked: Mutex<Vec<Answer>>,
}

type Answer = tokio::sync::oneshot::Sender<SendOutcome>;

impl Hearing {
    fn note(&self, what: String) {
        self.heard.lock().expect("not poisoned").push(what);
    }

    /// What was heard since the last call.
    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.heard.lock().expect("not poisoned"))
    }
}

impl AccountHandle for Hearing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::React {
                row,
                key,
                confirmed,
                done,
                ..
            } => {
                let pooled = if confirmed { " pooled" } else { "" };
                self.note(format!("react {} {key}{pooled}", row.0));
                let _answered = done.send(Ok(()));
            }
            Command::SendText { done, .. } | Command::SendReply { done, .. } => {
                self.note("text".to_owned());
                if let Ok(mut asked) = self.asked.lock() {
                    asked.push(done);
                }
            }
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                let _answered = done.send(ReceiptAnswer {
                    at: ReceiptAt::Never,
                    newest: None,
                });
            }
            Command::Receipts(ReceiptCommand::Permitted(permit)) => {
                let acct = kyubi_core::key_pool::AcctId::new(self.acct().as_u128());
                if let Some(own) = receipt_check(permit, acct)
                    && own.kind() == ReceiptKind::Read
                {
                    self.note(format!("read {}", own.room()));
                }
            }
            Command::Threads(ThreadCommand::Open { room, .. }) => {
                self.note(format!("thread {}", room.0));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

const THUMB: &str = "\u{1f44d}";

fn reacted(row: u64, key: &str) -> Vec<String> {
    vec![format!("react {row} {key}")]
}

/// A workspace with the `kyubi` preset and two accounts, each in rooms 1
/// and 2 with messages 1 and 2, and focus on the navigator, which browses
/// the first.
pub(super) fn two(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, [Arc<Hearing>; 2], &mut VisualTestContext) {
    let actors = [(); 2].map(|()| {
        Arc::new(Hearing {
            acct: AcctId::new_random(),
            heard: Mutex::default(),
            asked: Mutex::default(),
        })
    });
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| {
        ws.accounts.clear();
        for (order, actor) in (0..).zip(&actors) {
            let handle: Arc<dyn AccountHandle> = Arc::<Hearing>::clone(actor);
            let mut account = model(handle, order);
            account.rooms.clear();
            account.tab_rooms_for = Some(Tab::Outside);
            for key in 1..=2 {
                account.rooms.push_back(entry(key, false));
                account.tab_rooms.push_back(entry(key, false));
                let rows = [1, 2].map(|row| message_row(row, false));
                account
                    .timelines
                    .insert(RoomKey(key), rows.into_iter().collect());
            }
            ws.accounts.push(account);
        }
        cx.notify();
    });
    run(cx, actions::OpenNavigator);
    (workspace, actors, cx)
}

/// Room 1 of the first account kept open and focused, with message `row`
/// selected, and nothing heard yet.
fn at_row(
    workspace: &Entity<Workspace>,
    actors: &[Arc<Hearing>; 2],
    row: u64,
    cx: &mut VisualTestContext,
) -> u64 {
    press(cx, "shift-enter");
    assert_eq!(reading(workspace, cx), Some(1));
    let panel = select(workspace, row, cx);
    actors[0].take();
    panel
}

/// Selects message `row` of the focused panel, whose number it gives.
fn select(workspace: &Entity<Workspace>, row: u64, cx: &mut VisualTestContext) -> u64 {
    let panel = workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(row));
        cx.notify();
        panel
    });
    cx.run_until_parked();
    panel
}

/// Changes message 1 of room 1 of the first account.
fn change(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut TimelineRow),
) {
    workspace.update(cx, |ws, cx| {
        let rows = ws.accounts[0].timelines.get_mut(&RoomKey(1));
        f(&mut rows.expect("the room has messages")[0]);
        cx.notify();
    });
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key");
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Whether the focused panel asks before acting on a pooled message.
fn asks(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui
            .get(&panel)
            .is_some_and(|ui| ui.confirm.is_some())
    })
}

/// A key held down reacts once, and held `enter` starts a reply without
/// sending the draft that is there; a moving key goes on moving.
#[gpui::test]
fn a_held_key_sends_once(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    let panel = at_row(&workspace, &actors, 1, cx);
    release(cx, "a");
    press(cx, "l l l");
    assert_eq!(actors[0].take(), reacted(1, THUMB));
    release(cx, "l");
    press(cx, "l");
    assert_eq!(actors[0].take(), reacted(1, THUMB), "pressed again");
    release(cx, "l");

    press(cx, "k k j j");
    let selected = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel].selected);
    assert_eq!(selected, Some(RowKey(2)));
    release(cx, "j");

    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers[&panel].clone();
        composer.update(cx, |state, cx| state.set_value("draft", window, cx));
    });
    press(cx, "enter enter enter");
    let replies = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel].reply_to.is_some());
    assert!(replies);
    assert_eq!(actors[0].take(), Vec::<String>::new());
    release(cx, "enter");
    press(cx, "enter");
    assert_eq!(actors[0].take(), ["text"]);
}

/// `enter` held on a context menu's Reply starts one reply, and does not go
/// on to send the draft in the composer it leads to.
#[gpui::test]
fn a_held_key_runs_one_menu_entry(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    let panel = at_row(&workspace, &actors, 1, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers[&panel].clone();
        composer.update(cx, |state, cx| state.set_value("draft", window, cx));
    });
    release(cx, "a");
    press(cx, "shift-f10");
    release(cx, "shift-f10");
    press(cx, "enter enter enter");
    let replies = cx.update(|_, cx| workspace.read(cx).timeline_ui[&panel].reply_to.is_some());
    assert!(replies);
    assert_eq!(actors[0].take(), Vec::<String>::new());
}

/// The reaction chosen in the picker goes to the message it was opened for,
/// though another is selected by then, and to none where the focus has gone
/// to another panel, which closes the picker.
#[gpui::test]
fn the_picker_keeps_its_message(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    at_row(&workspace, &actors, 1, cx);
    press(cx, "r");
    select(&workspace, 2, cx);
    press(cx, "enter");
    assert_eq!(actors[0].take(), reacted(1, THUMB));

    press(cx, "r escape");
    select(&workspace, 1, cx);
    press(cx, "l");
    assert_eq!(actors[0].take(), reacted(1, THUMB), "the selected one");

    press(cx, "r");
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    select(&workspace, 1, cx);
    for actor in &actors {
        actor.take();
    }
    let open = cx.update(|_, cx| workspace.read(cx).emoji_picker.is_some());
    assert!(!open, "it goes with its panel");
    press(cx, "enter");
    for actor in &actors {
        let heard = actor.take();
        assert!(!heard.iter().any(|h| h.starts_with("react")), "{heard:?}");
    }
}

/// Each way to react to a message read with another account's keys asks
/// first (D46), and while it asks no other key reacts.
#[gpui::test]
fn a_reaction_to_a_pooled_message_asks_first(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    change(&workspace, cx, |row| {
        row.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: kyubi_matrix::account::rows::Shield::None,
        });
        row.reactions.push(Reaction {
            key: "x".to_owned(),
            count: 1,
            own: false,
            others: Vec::new(),
            image: None,
        });
    });
    at_row(&workspace, &actors, 1, cx);
    for keys in ["l", "1", "r enter"] {
        press(cx, keys);
        assert!(asks(&workspace, cx), "{keys}");
        press(cx, "h 1 r");
        assert!(asks(&workspace, cx), "{keys}: still the same question");
        assert_eq!(actors[0].take(), Vec::<String>::new(), "{keys}");
        press(cx, "escape");
        assert!(!asks(&workspace, cx), "{keys}: dropped");
    }
    press(cx, "1 enter");
    assert_eq!(actors[0].take(), ["react 1 x pooled"]);
}

/// With a dialog open over the messages, the keys that act on a message do
/// nothing, though the panel has the focus.
#[gpui::test]
fn the_keys_rest_while_a_dialog_is_open(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    let panel = at_row(&workspace, &actors, 1, cx);
    workspace.update_in(cx, |ws, window, cx| ws.open_poll_dialog(panel, window, cx));
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        let handle = ws.focus_handles[&panel].clone();
        window.focus(&handle, cx);
    });
    press(cx, "l d enter");
    assert_eq!(actors[0].take(), Vec::<String>::new());
    let (picker, replies) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.palette.is_some(),
            ws.timeline_ui[&panel].reply_to.is_some(),
        )
    });
    assert!(!picker && !replies);
    workspace.update(cx, |ws, cx| {
        ws.poll_dialogs.dialogs.clear();
        cx.notify();
    });
    press(cx, "l");
    assert_eq!(actors[0].take(), reacted(1, THUMB));
}

/// The answer to a message sent from one panel does not take the focus from
/// the composer of another, where the next letters would be reactions.
#[gpui::test]
fn a_late_answer_leaves_the_focus(cx: &mut TestAppContext) {
    use kyubi_matrix::account::actor::SendError;

    let (workspace, actors, cx) = two(cx);
    at_row(&workspace, &actors, 1, cx);
    press(cx, "i h i enter");
    assert_eq!(actors[0].take().last().map(String::as_str), Some("text"));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = select(&workspace, 1, cx);
    press(cx, "i");
    for done in actors[0].asked.lock().expect("not poisoned").drain(..) {
        let _told = done.send(Err(SendError::ConfirmSend));
    }
    cx.run_until_parked();
    press(cx, "l");
    let draft = cx.update(|_, cx| {
        let composer = workspace.read(cx).composers[&panel].read(cx);
        composer.value().to_string()
    });
    assert_eq!(draft, "l");
    let heard = actors[1].take();
    assert!(!heard.iter().any(|h| h.starts_with("react")), "{heard:?}");
}

/// A room only looked at is not marked read, by its account or another. It
/// is when it is gone to, by key or by a drop, through its own account.
#[gpui::test]
fn a_preview_is_read_only_with_focus(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    let reads = |actor: &Hearing| {
        let mut heard = actor.take();
        heard.retain(|h| h.starts_with("read"));
        heard
    };
    press(cx, "p j p");
    assert_eq!(open(&workspace, cx), [(2, true)]);
    assert_eq!(reads(&actors[0]), Vec::<String>::new());
    press(cx, "enter");
    assert_eq!(reading(&workspace, cx), Some(2));
    assert_eq!(reads(&actors[0]), ["read 2"]);

    workspace.update(cx, |ws, cx| ws.browse_account(1, cx));
    run(cx, actions::OpenNavigator);
    actors[0].take();
    press(cx, "k p");
    assert_eq!(open(&workspace, cx), [(1, true)], "of the second account");
    assert_eq!(reads(&actors[1]), Vec::<String>::new());
    let onto = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let preview = ws.layout.panels().into_iter();
        preview
            .filter(|p| ws.layout.is_preview(*p))
            .map(|p| p.raw())
            .next()
            .expect("the preview")
    });
    press(cx, "j");
    let key = workspace.update(cx, |ws, _| ws.timeline_context(1, RoomKey(2)).raw());
    run(
        cx,
        Drop {
            what: What::Entry(key),
            onto,
            place: Place::Right,
        },
    );
    assert_eq!(reading(&workspace, cx), Some(2));
    assert_eq!(reads(&actors[1]), ["read 2"], "the one dropped");
    assert_eq!(reads(&actors[0]), Vec::<String>::new());
}

/// A preview asked for while a preview has the focus is drawn in its place,
/// and the focus goes to the navigator, not to the new one.
#[gpui::test]
fn a_preview_never_takes_the_focus_of_the_last(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    press(cx, "enter");
    assert_eq!(reading(&workspace, cx), Some(1));
    assert_eq!(actors[0].take(), ["read 1"]);
    workspace.update(cx, |ws, _| ws.nav.selection += 1);
    run(cx, navigator::Preview);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    assert_eq!(reading(&workspace, cx), None);
    assert_eq!(actors[0].take(), Vec::<String>::new());
}

/// A quote in a preview is a draft, which keeps it.
#[gpui::test]
fn a_quote_keeps_a_preview(cx: &mut TestAppContext) {
    let (workspace, _actors, cx) = two(cx);
    press(cx, "enter");
    assert_eq!(open(&workspace, cx), [(1, true)]);
    select(&workspace, 1, cx);
    run(cx, accounts::Quote);
    assert_eq!(open(&workspace, cx), [(1, false)]);
}

/// `escape` ends a drag: letting go afterwards moves nothing.
#[gpui::test]
fn escape_ends_a_drag(cx: &mut TestAppContext) {
    let (workspace, _actors, cx) = two(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenNavigator);
    press(cx, "j shift-enter");
    run(
        cx,
        actions::MovePanel {
            direction: Towards::Right,
        },
    );
    run(
        cx,
        actions::ToggleDock {
            side: actions::Side::Left,
        },
    );
    let before = groups(&workspace, cx);
    assert_eq!(before, [vec![1], vec![2]]);
    let size = cx.update(|window, _| window.viewport_size());
    let from = point(px(40.), px(36. + 20.));
    let onto = point(size.width * 0.75, size.height * 0.5);
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(12.), px(4.)), MouseButton::Left, none);
    cx.simulate_mouse_move(onto, MouseButton::Left, none);
    cx.run_until_parked();
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    press(cx, "escape");
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    cx.simulate_mouse_move(onto, MouseButton::Left, none);
    cx.simulate_mouse_up(onto, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(groups(&workspace, cx), before);
}

/// A thread panel that comes back while threads are not on for its account
/// asks the server for nothing, and the status line says why.
#[gpui::test]
fn a_thread_comes_back_only_with_its_module(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    at_row(&workspace, &actors, 1, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        actors[0].take().first().map(String::as_str),
        Some("thread 1")
    );
    run(cx, actions::Close);
    run(cx, actions::ReopenClosed);
    let heard = actors[0].take();
    assert!(!heard.iter().any(|h| h.starts_with("thread")), "{heard:?}");
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("threads"), "{said}");
    let room = panel_of(&workspace, 1, cx);
    let focused = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_ne!(room, focused, "the thread's panel is back");
}
