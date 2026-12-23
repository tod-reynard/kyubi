// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of answers that open something and come late (B301, B801):
//! focus moves only on what the user does (D11), so they open it where the
//! user still is where they asked, and nowhere else.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext, Window};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::pins::PinCommand;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::storage::AcctId;

use super::super::link_opener::Agreed;
use super::super::{PanelKind, Workspace};
use super::{message_row, workspace};

/// An answer the test has not given yet.
type Held = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;

/// An actor whose answers wait for the test: a pinned message is not
/// loaded, a link names room 9, and a row belongs to thread 7.
struct Slow {
    acct: AcctId,
    held: Held,
}

impl AccountHandle for Slow {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let answer: Box<dyn FnOnce() + Send> = match command {
            Command::Pins(PinCommand::Locate { done, .. }) => Box::new(move || {
                let _answered = done.send(None);
            }),
            Command::Links(LinkCommand::Open { done, .. }) => Box::new(move || {
                let _answered = done.send(Ok(LinkTarget::Room {
                    room: RoomKey(9),
                    event: None,
                }));
            }),
            Command::Threads(ThreadCommand::Resolve { done, .. }) => Box::new(move || {
                let _answered = done.send(Some(ThreadKey(7)));
            }),
            _ => return Ok(()),
        };
        if let Ok(mut held) = self.held.lock() {
            held.push(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

type Ask = fn(&mut Workspace, &mut Window, &mut gpui::Context<'_, Workspace>);

/// Each way to ask an account for something that opens, from the focused
/// timeline of room 1.
const ASKS: [(&str, Ask); 3] = [
    ("a pinned message", |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        let rows = vec![message_row(901, true)];
        ws.show_pinned_list(panel, 0, RoomKey(1), rows, Some(RowKey(901)));
        ws.go_to_pinned(window, cx);
    }),
    ("a link", |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        let href = "https://matrix.to/#/#garden:example.org".to_owned();
        ws.send_link(panel, 0, href, Agreed::No, window, cx);
    }),
    ("a thread", |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        let asked = ws.resolve_and_open_thread(panel, 0, RoomKey(1), RowKey(5), false, window, cx);
        assert!(asked.is_ok(), "the account is asked");
    }),
];

/// What the focused panel shows, and how many panels there are.
fn seen(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (PanelKind, usize) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let focused = ws.panel_kind(ws.layout.focused_panel());
        (focused, ws.layout.panels().len())
    })
}

fn open(workspace: &Entity<Workspace>, room: u64, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

/// Asks from room 1, does `meanwhile`, and gives the answer. Gives what is
/// seen before and after it.
fn answered_after(
    ask: Ask,
    meanwhile: impl FnOnce(&Entity<Workspace>, &mut VisualTestContext),
    cx: &mut TestAppContext,
) -> [(PanelKind, usize); 2] {
    let held = Held::default();
    let handle = Arc::new(Slow {
        acct: AcctId::new_random(),
        held: Arc::clone(&held),
    });
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, 1, cx);
    workspace.update_in(cx, ask);
    cx.run_until_parked();
    meanwhile(&workspace, cx);
    let before = seen(&workspace, cx);
    let answers = held.lock().map(|mut held| std::mem::take(&mut *held));
    let answers = answers.expect("not poisoned");
    assert_eq!(answers.len(), 1, "the account was asked once");
    for answer in answers {
        answer();
    }
    cx.run_until_parked();
    [before, seen(&workspace, cx)]
}

/// Where the user stayed, the answer opens what they asked for.
#[gpui::test]
fn an_answer_opens_what_was_asked_for(cx: &mut TestAppContext) {
    for (what, ask) in ASKS {
        let [before, after] = answered_after(ask, |_, _| (), cx);
        assert_ne!(before.0, after.0, "{what} opens");
    }
}

/// Where the user went to another room, or opened the command palette over
/// the one they asked from, the answer opens nothing and leaves the focus.
#[gpui::test]
fn a_late_answer_opens_nothing_and_moves_no_focus(cx: &mut TestAppContext) {
    for (what, ask) in ASKS {
        let [before, after] = answered_after(ask, |ws, cx| open(ws, 2, cx), cx);
        assert_eq!(before.0, PanelKind::Timeline(0, RoomKey(2)));
        assert_eq!(before, after, "{what}, from another room");

        let palette = |_: &Entity<Workspace>, cx: &mut VisualTestContext| {
            cx.dispatch_action(crate::actions::palette::Open);
            cx.run_until_parked();
        };
        let [before, after] = answered_after(ask, palette, cx);
        assert_eq!(before, after, "{what}, under the palette");
    }
}
