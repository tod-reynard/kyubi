// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what a panel says while its account does not get through
//! (`outages.rs`, D1110), with a fake account that keeps the messages it is
//! handed and answers for them when the test says so.

use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::held::{Held, What};
use kyubi_matrix::account::rows::{RoomKey, SendFailure};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey, ThreadOutcome};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::nontext::What as Kind;
use super::super::outages::{AWAY_SHOWS, SEND_SHOWS, STILL_SENDING};
use super::custom_emoji::image;
use super::{draft, type_and_send, workspace};

/// The answers owed for the messages the account was handed.
#[derive(Default)]
struct Owed {
    room: Vec<oneshot::Sender<Result<(), SendError>>>,
    thread: Vec<oneshot::Sender<ThreadOutcome>>,
}

/// What is owed. Its panic is the test's.
fn lock(owed: &Mutex<Owed>) -> MutexGuard<'_, Owed> {
    owed.lock().expect("one test")
}

/// An account that takes no message until it is told to.
struct Slow {
    acct: AcctId,
    owed: Arc<Mutex<Owed>>,
}

impl AccountHandle for Slow {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut owed = lock(&self.owed);
        match command {
            Command::SendText { done, .. } => owed.room.push(done),
            Command::SendSticker(send) => owed.room.push(send.done),
            Command::Threads(ThreadCommand::Send { done, .. }) => owed.thread.push(done),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with room 1 open, and the answers its account owes.
fn window(
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    PanelId,
    Arc<Mutex<Owed>>,
) {
    let owed = Arc::<Mutex<Owed>>::default();
    let handle = Slow {
        acct: AcctId::new_random(),
        owed: Arc::clone(&owed),
    };
    let (workspace, cx) = workspace(cx, Arc::new(handle));
    let panel = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.layout.focused_panel()
    });
    cx.run_until_parked();
    (workspace, cx, panel, owed)
}

/// Has the account say `event`.
fn hear(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, event: AccountEvent) {
    workspace.update(cx, |ws, cx| ws.account_event(0, event, cx));
    cx.run_until_parked();
}

/// Whether the window draws `text` for a screen reader too.
fn says(cx: &mut VisualTestContext, text: &str) -> bool {
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    tree.is_some_and(|tree| tree.contains(text))
}

const AWAY: &str = "The homeserver can't be reached";
const ERRORS: &str = "The homeserver answers with errors";
const NOT_TAKEN: &str = "Your message waits for the account";

/// An account that is without its homeserver for a while says so over the
/// composer, and what is wrong; a short break shows nothing, and the note
/// goes with the first answer. A send that failed has the bar's place.
#[gpui::test]
fn an_outage_is_said_over_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = window(cx);
    hear(&workspace, cx, AccountEvent::State(AccountState::Offline));
    cx.executor().advance_clock(AWAY_SHOWS / 2);
    cx.run_until_parked();
    assert!(!says(cx, AWAY));
    hear(&workspace, cx, AccountEvent::State(AccountState::Syncing));
    cx.executor().advance_clock(AWAY_SHOWS);
    cx.run_until_parked();
    assert!(!says(cx, AWAY), "the break was a short one");

    // Another reason meanwhile is no other outage.
    hear(&workspace, cx, AccountEvent::State(AccountState::Offline));
    cx.executor().advance_clock(AWAY_SHOWS / 2);
    hear(&workspace, cx, AccountEvent::State(AccountState::Error));
    cx.executor().advance_clock(AWAY_SHOWS / 2);
    cx.run_until_parked();
    assert!(says(cx, ERRORS));
    hear(&workspace, cx, AccountEvent::State(AccountState::Offline));
    assert!(says(cx, AWAY) && !says(cx, ERRORS));

    let held = |held| AccountEvent::Held {
        room: RoomKey(1),
        held,
    };
    // That something is on its way for long says less than why.
    let slow = Held {
        id: 5,
        what: What::Message,
        why: None,
        retried: false,
    };
    let on_its_way = "A message is still on its way";
    hear(&workspace, cx, held(Some(slow)));
    assert!(says(cx, AWAY) && !says(cx, on_its_way));
    let failed = Held {
        why: Some(SendFailure::Other),
        retried: true,
        ..slow
    };
    hear(&workspace, cx, held(Some(failed)));
    assert!(says(cx, "A message was not sent") && !says(cx, AWAY));
    hear(&workspace, cx, held(None));
    assert!(says(cx, AWAY));
    hear(&workspace, cx, AccountEvent::State(AccountState::Syncing));
    assert!(!says(cx, AWAY));
}

/// A message the account has not taken stays in the composer, and the panel
/// says that it waits (B1263); another press of Enter sends nothing twice
/// and is answered. So it is in a room and in a thread.
#[gpui::test]
fn a_message_that_is_not_taken_is_said_to_wait(cx: &mut TestAppContext) {
    let (workspace, cx, room, owed) = window(cx);
    let thread = workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(room, 0, RoomKey(1), ThreadKey(7), window, cx);
        ws.layout.focused_panel()
    });
    cx.run_until_parked();
    for (panel, in_thread) in [(thread, true), (room, false)] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.activate_panel(panel.raw(), window, cx);
            ws.status = None;
        });
        type_and_send(&workspace, cx, panel, in_thread, "hello");
        assert!(!says(cx, NOT_TAKEN));
        cx.executor().advance_clock(SEND_SHOWS);
        cx.run_until_parked();
        assert!(says(cx, NOT_TAKEN));

        cx.dispatch_action(crate::accounts::composer::Send::default());
        cx.run_until_parked();
        let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
        assert_eq!(status.as_deref(), Some(STILL_SENDING));
        assert_eq!(draft(&workspace, cx, panel, in_thread), "hello");

        let (sends, replies) = {
            let mut owed = lock(&owed);
            (
                std::mem::take(&mut owed.room),
                std::mem::take(&mut owed.thread),
            )
        };
        assert_eq!(sends.len() + replies.len(), 1, "sent once");
        for done in sends {
            done.send(Ok(())).expect("the panel waits");
        }
        for done in replies {
            done.send(Ok(())).expect("the panel waits");
        }
        cx.run_until_parked();
        assert!(!says(cx, NOT_TAKEN));
        assert_eq!(draft(&workspace, cx, panel, in_thread), "");

        // The next one waits from its own start.
        type_and_send(&workspace, cx, panel, in_thread, "again");
        assert!(!says(cx, NOT_TAKEN));
        let mut owed = lock(&owed);
        for done in owed.room.drain(..) {
            done.send(Ok(())).expect("the panel waits");
        }
        for done in owed.thread.drain(..) {
            done.send(Ok(())).expect("the panel waits");
        }
        drop(owed);
        cx.run_until_parked();
    }
}

/// A sticker that is not taken is said to wait as well, from its own start:
/// the message sent before it in the same room has no part in that.
#[gpui::test]
fn a_sticker_that_is_not_taken_is_said_to_wait(cx: &mut TestAppContext) {
    let (workspace, cx, panel, owed) = window(cx);
    let taken = |cx: &mut VisualTestContext| {
        for done in lock(&owed).room.drain(..) {
            done.send(Ok(())).expect("the panel waits");
        }
        cx.run_until_parked();
    };
    type_and_send(&workspace, cx, panel, false, "hello");
    taken(cx);
    cx.executor().advance_clock(SEND_SHOWS);
    cx.run_until_parked();

    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(panel).expect("a room");
        let sticker = Kind::Sticker(Box::new(image(2, "nap", false, true)));
        let sticker = ws
            .to_send(at, sticker, false)
            .expect("nothing is on its way");
        ws.send_nontext(sticker, false, window, cx);
    });
    cx.run_until_parked();
    assert!(!says(cx, NOT_TAKEN));
    cx.executor().advance_clock(SEND_SHOWS);
    cx.run_until_parked();
    assert!(says(cx, NOT_TAKEN));
    taken(cx);
    assert!(!says(cx, NOT_TAKEN));
}
