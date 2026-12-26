// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `/delete` (D466 to D468): what it has looked for, the
//! question that says whose messages go, by key and by mouse, what `--yes`
//! and `--dry-run` change, and what the background tasks make of it.

use kyubi_core::sweep::DeleteRefusal;
use kyubi_matrix::account::deleting::{
    Answer, Batch, Found, Outcome, Search, Sender, Told, Which, Who,
};
use kyubi_matrix::account::steer::Stop;
use matrix_sdk::ruma::EventId;
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::workspace::DeletingSnap;
use crate::workspace::view_tests::click;

/// A search under way.
pub(super) struct Searching {
    pub(super) search: Search,
    pub(super) stop: Stop,
    pub(super) told: UnboundedSender<Told>,
}

/// Messages that are being deleted.
pub(super) struct Deletion {
    pub(super) batch: Batch,
    pub(super) stop: Stop,
    pub(super) answers: UnboundedSender<(usize, Answer)>,
}

/// Three messages and an edit: two of one person and one of another.
fn found() -> Outcome {
    let one = |user, at: u64, edit| {
        let event = EventId::parse(format!("$event{at}")).expect("an event ID");
        Found::new(HOME, UserKey(user), at * 60_000, edit, event)
    };
    let sender = |user, name: Option<&str>, id: &str| Sender {
        user: UserKey(user),
        name: name.map(str::to_owned),
        id: id.to_owned(),
    };
    Outcome {
        found: vec![
            one(5, 9, false),
            one(6, 8, false),
            one(5, 7, false),
            one(5, 10, true),
        ],
        senders: vec![
            sender(5, Some("Spam"), "@a:spam.example"),
            sender(6, None, "@b:spam.example"),
        ],
        missed: Vec::new(),
    }
}

impl Window<'_> {
    fn delete(&mut self, line: &str) {
        self.write();
        self.typed(line);
        self.keys("enter");
    }

    fn deleting(&mut self) -> Option<DeletingSnap> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).deleting)
    }

    /// The search that is under way says `told`.
    fn told(&mut self, told: Told) {
        let asked = self.asked().searches.last().map(|s| s.told.clone());
        let _heard = asked.expect("a search").send(told);
        self.cx.run_until_parked();
    }

    /// The search is over.
    fn finds(&mut self, outcome: Outcome) {
        let searching = self.asked().searches.pop().expect("a search");
        let _heard = searching.told.send(Told::Over(outcome));
        drop(searching);
        self.cx.run_until_parked();
    }

    /// Every message of the last deletion is answered so.
    fn deletes(&mut self, answer: impl Fn(usize) -> Answer) -> Batch {
        let deletion = self.asked().deletions.pop().expect("a deletion");
        for at in 0..deletion.batch.list.len() {
            let _heard = deletion.answers.send((at, answer(at)));
        }
        let batch = deletion.batch.clone();
        drop(deletion);
        self.cx.run_until_parked();
        batch
    }

    fn click(&mut self, id: &str) {
        let panel = self.focused().raw();
        let id = format!("kyubi.panel.timeline.{panel}.deleting.{id}");
        click(self.cx, &id);
        self.cx.run_until_parked();
    }
}

/// The rooms are read first, and the question counts along. Then it says
/// whose messages go. Agreed to, exactly those are deleted, with the reason;
/// the command leaves its composer once there is something to delete.
#[gpui::test]
fn the_question_says_whose_messages_go(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/delete @*:spam.example --past 2h raid");
    let search = w.asked().searches[0].search.clone();
    assert_eq!(search.rooms, [HOME]);
    assert!(matches!(&search.who[..], [Who::Pattern(p)] if p == "@*:spam.example"));
    assert!(search.range.since().is_some() && search.range.last().is_none());
    w.told(Told::Read {
        events: 100,
        messages: 2,
        back_to_ms: 60_000,
    });
    let reads = w.deleting().expect("the question is there at once");
    assert_eq!(
        (reads.stage, reads.read, reads.messages),
        ("reading", 100, 2)
    );
    // Nothing is agreed to before the list is there.
    w.keys("y");
    assert_eq!(w.asked().deletions.len(), 0);

    w.finds(found());
    let asked = w.deleting().expect("it asks");
    assert_eq!((asked.stage, asked.messages, asked.edits), ("asked", 3, 1));
    let people: Vec<_> = asked.people.iter().map(|p| (p.user, p.listed)).collect();
    assert_eq!(people, [(5, 3), (6, 1)]);
    w.keys("y");
    assert_eq!(w.deleting().map(|q| q.stage), Some("acting"));
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!(
        (batch.agreed, batch.yes, batch.list.len()),
        (Some(4), false, 4)
    );
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("raid"));
    assert!(matches!(&batch.list[3], Which::Found(found) if found.edit));
    assert_eq!(w.deleting(), None);
    assert_eq!(w.said().as_deref(), Some("Deleted 3 messages and 1 edit"));
    assert_eq!(w.text(), "");
}

/// `*` is everybody, and with `--yes` nothing is asked.
#[gpui::test]
fn everybodys_messages_go_without_a_question(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/purge * --last 20 -y -t m.reaction -t m.sticker");
    let search = w.asked().searches[0].search.clone();
    assert!(matches!(&search.who[..], [Who::Pattern(p)] if p == "*"));
    assert_eq!(search.range.last(), Some(20));
    assert_eq!(search.types, ["m.reaction", "m.sticker"]);
    w.finds(found());
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!((batch.agreed, batch.yes), (None, true));
    assert_eq!(w.said().as_deref(), Some("Deleted 3 events and 1 edit"));
}

/// A reading that the user ends asks about what it found, also with
/// `--yes`: only a list that is whole goes without a question.
#[gpui::test]
fn an_ended_reading_asks_in_spite_of_yes(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/delete * --all -y");
    w.keys("s");
    w.finds(found());
    assert_eq!(w.asked().deletions.len(), 0);
    assert_eq!(w.deleting().map(|q| q.stage), Some("asked"));
    w.keys("y");
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!((batch.agreed, batch.yes), (Some(4), false));
}

/// By mouse alone: the reading is ended, what was found is asked about,
/// and the deletion goes to the background.
#[gpui::test]
fn the_question_is_answered_by_mouse(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/delete @carol:example.org --all");
    assert!(matches!(
        w.asked().searches[0].search.who[..],
        [Who::User(UserKey(1))]
    ));
    w.click("stop_reading");
    assert!(w.asked().searches[0].stop.asked(), "nothing more is read");
    w.finds(found());
    w.click("confirm");
    w.click("background");
    assert_eq!(w.deleting(), None);
    assert!(!w.asked().deletions[0].stop.asked(), "the work goes on");
    w.deletes(|_| Answer::Done);
    assert_eq!(w.said().as_deref(), Some("Deleted 4 messages"));

    w.delete("/delete @carol:example.org -a");
    w.finds(found());
    w.click("cancel");
    assert_eq!(w.deleting(), None);
    assert_eq!(w.asked().deletions.len(), 0);
}

/// By key alone: `s` ends the reading, `n` closes the question while the
/// rooms are read, and `r` reaches the reason.
#[gpui::test]
fn the_question_is_answered_by_key(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/delete * -l 5");
    w.keys("s");
    assert!(w.asked().searches[0].stop.asked());
    w.finds(found());
    w.keys("r");
    w.typed("yes");
    w.keys("enter");
    assert_eq!(
        w.asked().deletions.len(),
        0,
        "a letter in the reason is text"
    );
    w.keys("y");
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("yes"));

    w.delete("/delete * -l 5");
    w.keys("n");
    assert_eq!(w.deleting(), None);
    assert!(w.asked().searches[0].stop.asked(), "nobody waits for it");
    w.finds(found());
    assert_eq!(w.deleting(), None, "a late answer opens nothing");
    assert_eq!(w.text(), "/delete * -l 5", "it can be put right");
}

/// What the account may not delete is counted and left out; what failed can
/// be tried again, here and from the background tasks.
#[gpui::test]
fn what_was_not_deleted_is_said(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/delete * -a");
    let mut outcome = found();
    outcome.found[1].refused = Some(DeleteRefusal::NotAllowed);
    w.finds(outcome);
    let asked = w.deleting().expect("it asks");
    assert_eq!((asked.going, asked.people[1].refused), (3, 1));
    w.keys("y");
    let batch = w.deletes(|at| match at {
        1 => Answer::Failed(Failure::Refused),
        _ => Answer::Done,
    });
    assert_eq!(batch.list.len(), 3, "without the one it may not delete");
    let over = w.deleting().expect("not all were deleted");
    assert_eq!((over.stage, over.going), ("finished", 1));
    let first = &over.people[0];
    assert_eq!((first.done, first.failed), (2, 1));
    w.keys("escape");

    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_in_bottom_dock(crate::views::ViewKind::Tasks, window, cx);
    });
    w.cx.run_until_parked();
    w.keys("r");
    let again = w.deleting().expect("the rest is asked about");
    assert_eq!((again.stage, again.going), ("asked", 1));
    w.keys("y");
    assert_eq!(w.deletes(|_| Answer::Done).agreed, Some(1));
}

/// A dry run lists, deletes nothing whatever is pressed, and stays in the
/// composer. So does a command that finds nothing, or says no range.
#[gpui::test]
fn nothing_is_deleted_by_mistake(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let line = "/delete * --all -n -y";
    w.delete(line);
    w.finds(found());
    assert!(w.deleting().expect("it shows them").dry_run);
    w.keys("y");
    assert_eq!(w.deleting(), None);
    assert_eq!(w.asked().deletions.len(), 0);
    assert_eq!(w.text(), line);

    w.clear();
    w.typed("/delete * --past 1h");
    w.keys("enter");
    w.finds(Outcome::default());
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: no message there is one you described")
    );
    assert_eq!(w.text(), "/delete * --past 1h");

    for (line, said) in [
        (
            "/delete *",
            "say how far back: --past with a time such as 2h, --last with a number, or --all",
        ),
        (
            "/delete * -a -l 3",
            "--all is everything, and goes with neither --past nor --last",
        ),
        (
            "/delete * -p soon",
            "--past takes a time such as 30s, 5m, 2h, 1d or 1w",
        ),
        (
            "/delete * -l 0",
            "--last takes a number of messages, 1 or more",
        ),
    ] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        assert_eq!(w.said(), Some(format!("Refused: /delete: {said}")));
        assert_eq!(w.text(), line);
    }
    assert_eq!(w.asked().searches.len(), 0);
}
