// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the jump to the first unread message (`unread.rs`) with a
//! fake account: that the account is asked where its receipt stands before
//! the receipt that moves on goes out, where `g u` goes, that coming back
//! with nothing new keeps the mark and coming back to something new moves
//! it, and what is said when everything was read.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow};
use kyubi_matrix::account::unread::{ReadUpTo, UnreadCommand};
use kyubi_matrix::storage::AcctId;

use super::super::{PanelKind, Workspace};
use super::{feed, message_row, selected_and_items, workspace};

/// What the fake account holds, and heard.
#[derive(Default)]
struct Receipt {
    /// The row its receipt stands on, and whether the timeline has loaded
    /// it.
    at: Option<(u64, bool)>,
    heard: Vec<&'static str>,
}

/// An account whose events are numbered as their rows.
struct Reading {
    acct: AcctId,
    receipt: Arc<Mutex<Receipt>>,
}

impl AccountHandle for Reading {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Ok(mut receipt) = self.receipt.lock() else {
            return Err(ActorGone);
        };
        match command {
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                receipt.heard.push("where");
                let _answered = done.send(receipt.at.map(|(event, loaded)| ReadUpTo {
                    event,
                    row: loaded.then_some(RowKey(event)),
                }));
            }
            Command::Unread(UnreadCommand::Place { event, done, .. }) => {
                let loaded = receipt.at.is_none_or(|(at, loaded)| at != event || loaded);
                let _answered = done.send(Some(if loaded {
                    LinkedEvent::Row(RowKey(event))
                } else {
                    LinkedEvent::NotLoaded(event)
                }));
            }
            // Nothing is typed in these tests, so it is no typing notice.
            Command::Receipts(ReceiptCommand::Permitted(_)) => receipt.heard.push("read"),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

type Held = Arc<Mutex<Receipt>>;

/// Room 1 open and focused in an active window, with message rows 1 to 40,
/// and the receipt at `at`.
fn room(
    cx: &mut TestAppContext,
    at: Option<(u64, bool)>,
) -> (Entity<Workspace>, &mut VisualTestContext, Held) {
    let receipt = Arc::new(Mutex::new(Receipt {
        at,
        heard: Vec::new(),
    }));
    let handle = Arc::new(Reading {
        acct: AcctId::new_random(),
        receipt: Arc::clone(&receipt),
    });
    let (workspace, cx) = workspace(cx, handle);
    cx.update(|window, _| window.activate_window());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let values = (1..=40).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    (workspace, cx, receipt)
}

/// Runs the jump, and gives the selected row and the status line.
fn jump(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<u64>, Option<String>) {
    cx.dispatch_action(crate::accounts::GoToUnread);
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    (selected_and_items(workspace, cx, panel).0, status)
}

/// The window loses the focus, `new` arrives, and the user comes back with
/// the receipt at `at`.
fn away(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    receipt: &Held,
    at: u64,
    new: Vec<TimelineRow>,
) {
    cx.deactivate_window();
    cx.run_until_parked();
    let diffs = new
        .into_iter()
        .map(|value| VectorDiff::PushBack { value })
        .collect();
    feed(workspace, cx, diffs);
    receipt.lock().expect("no test thread panicked").at = Some((at, true));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

#[gpui::test]
fn the_account_is_asked_before_its_receipt_moves_on(cx: &mut TestAppContext) {
    let (workspace, cx, receipt) = room(cx, Some((12, true)));
    let heard = receipt.lock().expect("not poisoned").heard.clone();
    // Once as the room opens and once as its rows arrive, each time first.
    assert_eq!(heard, ["where", "read", "where", "read"]);
    assert_eq!(jump(&workspace, cx), (Some(13), None));
}

#[gpui::test]
fn the_mark_moves_only_when_something_is_new(cx: &mut TestAppContext) {
    let (workspace, cx, receipt) = room(cx, Some((12, true)));
    // Everything was read since: a look at another window keeps the place.
    away(&workspace, cx, &receipt, 40, Vec::new());
    assert_eq!(jump(&workspace, cx).0, Some(13));
    // A row the selection skips is nothing to read.
    let mut joined = message_row(41, false);
    joined.content = RowContent::Other;
    away(&workspace, cx, &receipt, 40, vec![joined]);
    assert_eq!(jump(&workspace, cx).0, Some(13));
    let new = vec![message_row(42, false), message_row(43, false)];
    away(&workspace, cx, &receipt, 41, new);
    assert_eq!(jump(&workspace, cx).0, Some(42), "past the skipped row");
}

/// The palette over the room and away again is no look at another room: the
/// place where the user was catching up stays, though a message came.
#[gpui::test]
fn the_mark_stays_while_something_lay_over_the_room(cx: &mut TestAppContext) {
    let (workspace, cx, receipt) = room(cx, Some((12, true)));
    cx.dispatch_action(crate::actions::palette::Open);
    cx.run_until_parked();
    receipt.lock().expect("no test thread panicked").at = Some((40, true));
    let value = message_row(41, false);
    feed(&workspace, cx, vec![VectorDiff::PushBack { value }]);
    cx.dispatch_action(crate::actions::palette::Close);
    cx.run_until_parked();
    assert_eq!(jump(&workspace, cx).0, Some(13));
}

#[gpui::test]
fn a_room_read_to_its_end_has_nothing_to_go_to(cx: &mut TestAppContext) {
    let (workspace, cx, _receipt) = room(cx, Some((40, true)));
    let said = Some("No unread messages".to_owned());
    assert_eq!(jump(&workspace, cx), (None, said));
}

#[gpui::test]
fn a_room_never_read_has_no_mark(cx: &mut TestAppContext) {
    let (workspace, cx, _receipt) = room(cx, None);
    assert_eq!(jump(&workspace, cx).0, None);
}

#[gpui::test]
fn a_place_not_loaded_opens_in_an_event_panel(cx: &mut TestAppContext) {
    let (workspace, cx, _receipt) = room(cx, Some((900, false)));
    cx.simulate_keystrokes("escape g u");
    cx.run_until_parked();
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert!(
        matches!(kind, PanelKind::Event(0, RoomKey(1), _)),
        "{kind:?}"
    );
}

/// Something a test does to the window.
type Step = fn(&Entity<Workspace>, &mut VisualTestContext);

/// Q383 (b): a message that comes while something lies over the panels is
/// not marked read before the user is back at them, and then it is, once.
#[gpui::test]
fn nothing_is_marked_read_behind_what_lies_over_the_panels(cx: &mut TestAppContext) {
    let (workspace, cx, receipt) = room(cx, Some((12, true)));
    let reads = || {
        let heard = &receipt.lock().expect("not poisoned").heard;
        heard.iter().filter(|said| **said == "read").count()
    };
    let layers: [(&str, Step, Step); 7] = [
        (
            "the palette",
            |_, cx| cx.dispatch_action(crate::actions::palette::Open),
            |_, cx| cx.dispatch_action(crate::actions::palette::Close),
        ),
        (
            "a dialog",
            |_, cx| cx.dispatch_action(super::super::invites::actions::Open),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "key hints",
            |_, cx| cx.dispatch_action(super::super::hints::actions::Start),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the question how long to mute",
            |_, cx| cx.dispatch_action(super::super::quiet::actions::Mute::default()),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the member list of a narrow panel",
            |_, cx| {
                cx.simulate_resize(size(px(480.), px(800.)));
                cx.run_until_parked();
                cx.dispatch_action(crate::workspace::members_actions::ToggleMembers);
            },
            |_, cx| cx.dispatch_action(crate::workspace::members_actions::ToggleMembers),
        ),
        (
            "the hints of a key sequence",
            |_, cx| {
                cx.simulate_keystrokes("escape g");
                cx.executor().advance_clock(Duration::from_secs(1));
            },
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the profile switcher",
            |ws, cx| {
                ws.update(cx, |ws, cx| {
                    ws.cover(true);
                    cx.notify();
                });
            },
            |ws, cx| {
                ws.update(cx, |ws, cx| {
                    ws.cover(false);
                    cx.notify();
                });
            },
        ),
    ];
    for (row, (name, open, close)) in (41..).zip(layers) {
        open(&workspace, cx);
        cx.run_until_parked();
        let before = reads();
        let value = message_row(row, false);
        feed(&workspace, cx, vec![VectorDiff::PushBack { value }]);
        assert_eq!(reads(), before, "marked read behind {name}");
        close(&workspace, cx);
        cx.run_until_parked();
        assert_eq!(reads(), before + 1, "not marked read after {name}");
    }
}
