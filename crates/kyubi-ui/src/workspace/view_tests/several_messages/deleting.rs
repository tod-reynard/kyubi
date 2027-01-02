// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of deleting the messages selected in a timeline (D1011,
//! D468): by mouse alone and by keys alone, which of them go, what the
//! question says, and what is left selected.

use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::deleting::{Answer, Batch, Which};
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::SendState;
use kyubi_matrix::reason::Reason;

use super::*;
use crate::workspace::DeletingSnap;

/// Messages that are being deleted.
pub(super) struct Deletion {
    pub(super) batch: Batch,
    pub(super) stop: Stop,
    pub(super) answers: UnboundedSender<(usize, Answer)>,
}

/// Message `key` of person `user`; person 1 is the account.
fn by(key: u64, user: u64) -> TimelineRow {
    let mut row = text(key);
    row.sender = Some(UserKey(user));
    row.sender_name = format!("Person {user}");
    row.own = user == 1;
    row
}

impl Shown<'_> {
    /// The account may delete its own messages and, with `others`,
    /// everybody's.
    fn may_delete(&mut self, others: bool) {
        self.workspace.update(self.cx, |ws, cx| {
            let rights = RedactRights { own: true, others };
            ws.accounts[0].redact_rights.insert(RoomKey(1), rights);
            ws.count_messages_in(0, RoomKey(1));
            cx.notify();
        });
        self.settle();
    }

    /// The account only reads in the room.
    fn reads_only(&mut self) {
        self.workspace.update(self.cx, |ws, cx| {
            let handle = Arc::clone(&ws.accounts[0].handle);
            let key = "writing.composer.read_only".to_owned();
            let values = RoomSettingValues(vec![(key, Some(true.into()))]);
            let event = AccountEvent::RoomSettings {
                room: RoomKey(1),
                values: values.clone(),
                in_thread: values,
            };
            let syncing = AccountState::Syncing;
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
            cx.notify();
        });
        self.settle();
    }

    fn question(&mut self) -> Option<DeletingSnap> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).deleting)
    }

    fn presses(&mut self, id: &str) {
        let id = format!("kyubi.panel.timeline.{}.deleting.{id}", self.panel);
        let at = bounds(self.cx, &id).center();
        self.click(at);
    }

    /// The rows of the deletion under way.
    fn going(&self) -> Vec<u64> {
        let asked = lock(&self.asked);
        let batch = &asked.deletions.last().expect("a deletion").batch;
        let rows = batch.list.iter().map(|which| match which {
            Which::Row { row, .. } => row.0,
            Which::Found(_) => panic!("nothing was looked for"),
        });
        rows.collect()
    }

    /// Each message of the last deletion is answered so.
    fn deleted(&mut self, answer: impl Fn(usize) -> Answer) {
        let deletion = lock(&self.asked).deletions.pop().expect("a deletion");
        for at in 0..deletion.batch.list.len() {
            let _heard = deletion.answers.send((at, answer(at)));
        }
        drop(deletion);
        self.settle();
    }
}

/// By mouse alone: the boxes, the bar's button, and the question, which
/// says how many of whom go. Nothing goes out before it is answered, and
/// then the messages are a background task.
#[gpui::test]
fn the_ticked_are_deleted_by_mouse(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2), by(3, 2), by(4, 3)]);
    w.may_delete(true);
    for row in [3, 1, 2] {
        let at = w.tick(row);
        w.click(at);
    }
    w.bar(".delete");
    let asked = w.question().expect("it asks");
    assert_eq!((asked.stage, asked.going), ("asked", 3));
    let people: Vec<_> = asked.people.iter().map(|p| (p.user, p.listed)).collect();
    assert_eq!(people, [(1, 1), (2, 2)]);
    assert!(lock(&w.asked).deletions.is_empty());
    w.presses("cancel");
    assert_eq!(w.question(), None);
    assert_eq!(w.rows(), [1, 2, 3], "they are still selected");

    w.bar(".delete");
    w.presses("confirm");
    assert_eq!(w.going(), [1, 2, 3], "in the room's order");
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    w.deleted(|_| Answer::Done);
    assert_eq!(w.question(), None);
}

/// By keys alone, with a reason. `escape` closes the question first and
/// leaves the selection.
#[gpui::test]
fn the_ticked_are_deleted_by_key(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2), by(3, 2)]);
    w.may_delete(true);
    w.keys("space shift-up");
    assert_eq!(w.rows(), [2, 3]);
    w.keys("delete");
    assert_eq!(w.question().map(|q| q.going), Some(2));
    w.keys("escape");
    assert_eq!((w.question(), w.rows()), (None, vec![2, 3]));
    w.keys("delete r");
    w.cx.simulate_input("spam");
    w.keys("enter y");
    assert_eq!(w.going(), [2, 3]);
    let reason = lock(&w.asked).deletions[0].batch.reason.clone();
    assert_eq!(reason.as_ref().map(Reason::text), Some("spam"));
    let agreed = lock(&w.asked).deletions[0].batch.agreed;
    assert_eq!(agreed, Some(2));
}

/// What the account may not delete, and what was never sent, is left out,
/// and the menu says so. A right that comes later is offered at once.
#[gpui::test]
fn only_what_may_go_is_asked_about(cx: &mut TestAppContext) {
    let mut unsent = by(3, 1);
    unsent.send_state = SendState::Sending;
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2), unsent]);
    w.keys("secondary-a delete");
    assert_eq!(w.question(), None, "it may delete none");
    w.may_delete(false);
    let tree = w.tree();
    assert!(tree.contains("Delete (1 of 3)"), "{tree}");
    w.may_delete(true);
    let tree = w.tree();
    assert!(tree.contains("Delete (2 of 3)"), "{tree}");
    w.keys("delete y");
    assert_eq!(w.going(), [1, 2]);
}

/// A message beside the ticks is deleted alone, by its own menu.
#[gpui::test]
fn a_message_beside_the_ticks_is_deleted_alone(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2), by(3, 2)]);
    w.may_delete(true);
    let at = w.tick(1);
    w.click(at);
    let alone = w.beside(3);
    right_click(w.cx, alone);
    pick(w.cx, "delete");
    w.settle();
    assert_eq!(w.question(), None, "not the question about several");
    let panel = w.panel;
    let asks = w
        .workspace
        .read_with(w.cx, |ws, _| ws.edits.is_asking(panel));
    assert!(asks, "but the one about this message");
    assert_eq!(w.rows(), [1]);
}

/// Another account's keys among them are named in the same question.
#[gpui::test]
fn the_question_names_whose_keys_were_used(cx: &mut TestAppContext) {
    let mut pooled = by(2, 2);
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    let mut w = Shown::new(cx, vec![by(1, 1), pooled]);
    w.may_delete(true);
    w.keys("secondary-a delete");
    let tree = w.tree();
    let warns = "Some were decrypted with keys from another account";
    assert!(tree.contains(warns), "{tree}");
    w.keys("escape escape");
    assert_eq!((w.question(), w.rows()), (None, Vec::new()));
    let row = w.tick(1);
    w.click(row);
    w.keys("delete");
    assert_eq!(w.question().map(|q| q.going), Some(1));
    assert!(!w.tree().contains(warns), "none of these was");
}

/// The timeline is built again, with new keys for its rows, while the
/// question waits and again before the rest is tried: the same messages go.
#[gpui::test]
fn a_timeline_built_again_changes_no_message(cx: &mut TestAppContext) {
    let rows = |from: u64| (0..3).map(|n| by(from + n, 2)).collect::<Vec<_>>();
    let mut w = Shown::new(cx, rows(1));
    w.may_delete(true);
    let again = |w: &mut Shown<'_>, from: u64, to: u64| {
        w.workspace.update(w.cx, |ws, cx| {
            let values = rows(to).into_iter().collect();
            let diffs = vec![VectorDiff::Reset { values }];
            let carried: Vec<_> = (0..3).map(|n| (RowKey(from + n), RowKey(to + n))).collect();
            let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &carried);
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
            cx.notify();
        });
        w.settle();
    };
    w.keys("secondary-a delete");
    again(&mut w, 1, 11);
    w.keys("y");
    assert_eq!(w.going(), [11, 12, 13]);
    w.deleted(|at| match at {
        1 => Answer::Failed(Failure::Refused),
        _ => Answer::Done,
    });
    again(&mut w, 11, 21);
    w.keys("escape secondary-shift-b");
    w.keys("r y");
    assert_eq!(w.going(), [22], "tried again from the background tasks");
}

/// A message that another account's keys decrypt while the question is open
/// is named in it from then on, and in the one that comes back when the
/// account found it so only as the deletion began.
#[gpui::test]
fn keys_that_come_later_are_named_too(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2)]);
    w.may_delete(true);
    let comes_from_the_pool = |w: &mut Shown<'_>, index: usize, of: u64| {
        let mut value = by(u64::try_from(index).expect("small") + 1, of);
        value.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: Shield::None,
        });
        w.workspace.update(w.cx, |ws, cx| {
            let diffs = vec![VectorDiff::Set { index, value }];
            let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &[]);
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
            cx.notify();
        });
        w.settle();
    };
    let told = |w: &Shown<'_>| {
        let asked = lock(&w.asked);
        let batch = &asked.deletions.last().expect("a deletion").batch;
        let told = batch.list.iter().map(|which| match which {
            Which::Row { pooled, .. } => *pooled,
            Which::Found(_) => panic!("nothing was looked for"),
        });
        told.collect::<Vec<_>>()
    };
    w.keys("secondary-a delete");
    assert!(!w.tree().contains("decrypted with keys"));
    comes_from_the_pool(&mut w, 1, 2);
    assert!(w.tree().contains("Some were decrypted with keys"));
    w.keys("y");
    assert_eq!(told(&w), [false, true]);
    comes_from_the_pool(&mut w, 0, 1);
    w.deleted(|at| match at {
        0 => Answer::Asks,
        _ => Answer::Done,
    });
    assert!(w.tree().contains("It was decrypted with keys"));
    w.keys("y");
    assert_eq!((w.going(), told(&w)), (vec![1], vec![true]));
}

/// A room the account only reads in keeps its messages, and nothing is
/// asked.
#[gpui::test]
fn a_read_only_room_deletes_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2)]);
    w.may_delete(true);
    w.keys("secondary-a");
    w.reads_only();
    w.keys("delete");
    assert_eq!((w.question(), w.rows()), (None, vec![1, 2]));
    let said = w.workspace.read_with(w.cx, |ws, _| ws.status.is_some());
    assert!(said, "it says why");
}

/// One that fails is asked about again, and only that one. `escape` stops
/// what goes out.
#[gpui::test]
fn what_failed_is_tried_again(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, vec![by(1, 1), by(2, 2), by(3, 2)]);
    w.may_delete(true);
    w.keys("secondary-a delete y");
    w.deleted(|at| match at {
        1 => Answer::Failed(Failure::Refused),
        _ => Answer::Done,
    });
    let over = w.question().expect("not all were deleted");
    assert_eq!((over.stage, over.going), ("finished", 1));
    w.keys("y");
    assert_eq!(w.going(), [2]);
    w.keys("escape");
    assert!(lock(&w.asked).deletions[0].stop.asked());
}
