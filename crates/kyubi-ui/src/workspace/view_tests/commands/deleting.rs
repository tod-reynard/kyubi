// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `/delete` (D466 to D468): what it has looked for, the
//! question that says whose messages go, by key and by mouse, what `--yes`
//! and `--dry-run` change, and what the background tasks make of it.

use std::time::Duration;

use kyubi_core::moderation::Refusal;
use kyubi_core::sweep::DeleteRefusal;
use kyubi_matrix::account::deleting::{
    Answer, Batch, Found, Outcome, Search, Sender, Told, Which, Who,
};
use kyubi_matrix::account::moderation as acting;
use kyubi_matrix::account::steer::Stop;
use matrix_sdk::ruma::EventId;
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::workspace::DeletingSnap;
use crate::workspace::delete_command::now_ms;
use crate::workspace::view_tests::click;

/// A search under way.
pub(super) struct Searching {
    pub(super) search: Search,
    pub(super) stop: Stop,
    pub(super) told: UnboundedSender<Told>,
}

/// People who are being acted on.
pub(super) struct Acting {
    pub(super) batch: acting::Batch,
    pub(super) stop: Stop,
    pub(super) answers: UnboundedSender<(usize, acting::Answer)>,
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
    pub(super) fn delete(&mut self, line: &str) {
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

    /// The people of the last list are acted on, and this comes of it.
    fn acts(&mut self, answers: &[acting::Answer]) {
        let acting = self.asked().slow.as_mut().and_then(Vec::pop);
        let acting = acting.expect("an act");
        assert_eq!(acting.batch.pairs.len(), answers.len());
        for (at, answer) in answers.iter().enumerate() {
            let _heard = acting.answers.send((at, *answer));
        }
        drop(acting);
        self.cx.run_until_parked();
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

/// Each person the last act was about gets this answer, in the list's order.
fn outcome_of(users: &[u64]) -> Outcome {
    let mut outcome = found();
    outcome.found.retain(|found| users.contains(&found.by.0));
    outcome
}

/// A ban takes the messages of a wave along: the span is chosen in the
/// question, by key or by mouse, nothing is looked for before the people are
/// out, and then it is theirs alone that go, without another question
/// (D1261).
#[gpui::test]
fn a_ban_takes_their_messages_along(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example raid");
    let asked = w.acting().expect("it asks");
    assert!(asked.offers_delete);
    assert_eq!(asked.delete_past, None, "nothing goes that was not chosen");
    w.keys("d d shift-d");
    assert_eq!(
        w.acting().and_then(|q| q.delete_past).as_deref(),
        Some("1h")
    );
    let panel = w.focused().raw();
    click(
        w.cx,
        &format!("kyubi.panel.timeline.{panel}.acting.delete.1d"),
    );
    w.cx.run_until_parked();
    assert_eq!(
        w.acting().and_then(|q| q.delete_past).as_deref(),
        Some("1d")
    );
    assert_eq!(w.asked().searches.len(), 0);
    w.keys("y");
    assert_eq!(w.asked().acted.len(), 1);
    let search = w.asked().searches[0].search.clone();
    assert_eq!(search.rooms, [HOME]);
    assert!(matches!(
        search.who[..],
        [Who::User(UserKey(5)), Who::User(UserKey(6))]
    ));
    assert!(search.range.since().is_some() && search.range.last().is_none());
    // The keys are with the user again.
    assert_eq!((w.acting(), w.deleting()), (None, None));
    w.typed("hello");
    // Whoever else was found stays.
    let mut outcome = found();
    outcome.found[1].by = UserKey(1);
    w.finds(outcome);
    assert_eq!(w.deleting(), None, "nothing more is asked");
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!((batch.agreed, batch.yes, batch.list.len()), (None, true, 3));
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("raid"));
    assert_eq!(w.said().as_deref(), Some("Deleted 3 messages"));
    assert_eq!(w.text(), "hello");
}

/// `--delete` chooses the span, and with `--yes` nothing is asked; a span
/// that is none is refused, and so is the flag of a command that puts nobody
/// out.
#[gpui::test]
fn a_command_names_how_far_back(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/kick @carol:example.org -d 30m");
    let asked = w.acting().expect("it asks");
    assert_eq!(asked.delete_past.as_deref(), Some("30m"));
    w.keys("n");
    w.clear();
    w.delete("/kick @carol:example.org -y -d 30m");
    assert_eq!(w.acting(), None);
    w.finds(Outcome::default());
    assert_eq!(
        w.said().as_deref(),
        Some("They wrote nothing there in that time")
    );
    assert_eq!(w.asked().deletions.len(), 0);
    w.delete("/ban @carol:example.org -d soon");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /ban: --delete takes a time such as 30s, 5m, 2h, 1d or 1w")
    );
    assert_eq!(w.text(), "/ban @carol:example.org -d soon");
    w.clear();
    w.delete("/unban @carol:example.org -d 1h");
    assert!(w.said().is_some_and(|said| said.contains("no flag -d")));
    assert_eq!(w.asked().acted.len(), 1);
}

/// The tasks, with the keys in their list. What is over at once is on no
/// list, so a task shows after a moment.
fn tasks(w: &mut Window<'_>) {
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_in_bottom_dock(crate::views::ViewKind::Tasks, window, cx);
    });
    w.cx.executor().advance_clock(Duration::from_secs(6));
    w.cx.run_until_parked();
}

/// A search that is cancelled deletes nothing, also of what it had found.
#[gpui::test]
fn a_cancelled_search_deletes_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w");
    tasks(&mut w);
    w.keys("g g x");
    assert!(w.asked().searches[0].stop.asked(), "nothing more is read");
    w.finds(outcome_of(&[5]));
    assert_eq!(w.asked().deletions.len(), 0);
}

/// What a search found while it was paused waits until the user goes on.
#[gpui::test]
fn a_paused_search_deletes_nothing_until_it_goes_on(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w");
    tasks(&mut w);
    w.keys("g g p");
    w.finds(outcome_of(&[5]));
    assert_eq!(w.asked().deletions.len(), 0, "it is paused");
    w.keys("p");
    assert_eq!(w.asked().deletions.len(), 1);
}

/// What it found then goes nowhere where the user cancels it, or the profile
/// is disconnected.
#[gpui::test]
fn what_a_paused_search_found_can_be_let_go(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w");
    tasks(&mut w);
    w.keys("g g p");
    w.finds(outcome_of(&[5]));
    w.keys("x");
    assert_eq!(w.asked().deletions.len(), 0);
}

/// A search that is cut off as its answer comes deletes nothing.
#[gpui::test]
fn a_search_that_is_cut_off_deletes_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w");
    w.workspace.update(w.cx, Workspace::cut_tasks);
    w.finds(outcome_of(&[5]));
    assert_eq!(w.asked().deletions.len(), 0);
}

/// A room that could not be read is looked through again from the tasks, and
/// then the question says what it found: the ban is some time ago.
#[gpui::test]
fn a_search_that_failed_asks_before_it_deletes(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w raid");
    w.finds(Outcome {
        missed: vec![(HOME, Failure::Unreadable)],
        ..Outcome::default()
    });
    assert_eq!(
        w.said().as_deref(),
        Some("Their messages could not be looked for; see Tasks")
    );
    tasks(&mut w);
    w.keys("shift-g r");
    let mut outcome = found();
    outcome.found[1].by = UserKey(1);
    w.finds(outcome);
    assert_eq!(w.asked().deletions.len(), 0);
    let asked = w.deleting().expect("it asks");
    assert_eq!((asked.stage, asked.going), ("asked", 3), "theirs alone");
    w.keys("y");
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!(
        (batch.agreed, batch.yes, batch.list.len()),
        (Some(3), false, 3)
    );
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("raid"));
}

/// Somebody who is banned already is asked about like anybody else before
/// their messages go (D1261): nothing was agreed to by typing the command.
#[gpui::test]
fn whoever_is_out_already_is_asked_about_first(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let out = acting::Answer::Refused(Refusal::AlreadyBanned);
    w.asked().judges.insert(UserKey(1), out);
    w.delete("/ban @carol:example.org -d 1w");
    let asked = w.acting().expect("it asks");
    assert_eq!((asked.stage, asked.going), ("asked", 0));
    assert_eq!(w.asked().searches.len(), 0);
    w.keys("y");
    assert_eq!(w.acting(), None);
    assert_eq!(w.asked().acted.len(), 0, "nobody is banned twice");
    let search = w.asked().searches[0].search.clone();
    assert!(matches!(search.who[..], [Who::User(UserKey(1))]));
    w.finds(Outcome::default());
    // Without a span there is nothing to agree to.
    w.delete("/ban @*:example.org");
    w.keys("y");
    assert_eq!(w.asked().searches.len(), 0);
}

/// Where the question says that their messages stay they do: the account may
/// not delete them, or they only asked to join.
#[gpui::test]
fn nothing_goes_that_the_question_does_not_offer(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asked().no_deleting = true;
    w.delete("/ban @*:spam.example -d 1h");
    assert!(w.acting().is_some_and(|q| !q.offers_delete));
    w.keys("y");
    assert_eq!(w.asked().acted.len(), 1);
    assert_eq!(w.asked().searches.len(), 0);
    w.asked().no_deleting = false;
    let knocks = acting::Answer::Asks(ActQuestion {
        room: HOME.0,
        user: 1,
        act: Act::Remove,
        membership: Some(Membership::Knocked),
        lasting: None,
    });
    w.asked().judges.insert(UserKey(1), knocks);
    w.delete("/kick @carol:example.org -d 1h");
    assert!(w.acting().is_some_and(|q| !q.offers_delete));
}

/// The rights are read for each question anew: one that was lost since is
/// not offered, and one that came is.
#[gpui::test]
fn a_question_reads_the_rights_anew(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for none in [true, false, true] {
        w.asked().no_deleting = none;
        w.delete("/kick @carol:example.org");
        assert_eq!(w.acting().map(|q| q.offers_delete), Some(!none));
        w.keys("n");
    }
}

/// The messages of whom the act did not reach stay, and another try takes
/// theirs alone.
#[gpui::test]
fn only_whom_the_ban_reached_loses_messages(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asked().slow = Some(Vec::new());
    w.delete("/ban @*:spam.example -d 1h");
    // The clock goes on while the question is read.
    let opened = now_ms();
    while now_ms() < opened + 5 {
        std::hint::spin_loop();
    }
    let agreed = now_ms();
    w.keys("y");
    let failed = acting::Answer::Failed(Failure::NotAllowed);
    w.acts(&[acting::Answer::Done, failed]);
    let searching = w.asked().searches.pop().expect("a search");
    assert!(matches!(searching.search.who[..], [Who::User(UserKey(5))]));
    let hour = 60 * 60 * 1000;
    let since = searching.search.range.since();
    assert!(
        since.is_some_and(|since| since >= agreed - hour),
        "{since:?}"
    );
    drop(searching);
    w.cx.run_until_parked();
    // Again, for the other.
    w.keys("y");
    assert_eq!(w.acting().map(|q| q.stage), Some("asked"));
    w.keys("y");
    w.acts(&[acting::Answer::Done]);
    let search = w.asked().searches[0].search.clone();
    assert!(matches!(search.who[..], [Who::User(UserKey(6))]));
}

/// A ban that is stopped deletes nothing, also of those it had reached; once
/// the rest is agreed to, theirs go too. One whose profile is disconnected
/// deletes nothing either.
#[gpui::test]
fn a_ban_that_is_stopped_deletes_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asked().slow = Some(Vec::new());
    w.delete("/ban @*:spam.example -d 1h");
    w.keys("y");
    w.keys("n");
    assert!(w.asked().slow.iter().flatten().all(|act| act.stop.asked()));
    let stopped = acting::Answer::Failed(Failure::Stopped);
    w.acts(&[acting::Answer::Done, stopped]);
    assert_eq!(w.asked().searches.len(), 0);
    assert_eq!(w.said().as_deref(), Some("Stopped: no message is deleted"));
    w.keys("y");
    w.keys("y");
    w.acts(&[acting::Answer::Done]);
    let search = w.asked().searches.pop().expect("a search").search;
    assert_eq!(search.who.len(), 2);
    w.cx.run_until_parked();
    w.delete("/ban @*:spam.example -y -d 1h");
    w.workspace.update(w.cx, Workspace::cut_tasks);
    w.acts(&[acting::Answer::Done, acting::Answer::Done]);
    assert_eq!(w.asked().searches.len(), 0);
}

/// Whoever pauses a ban as its last answer comes has what follows it paused
/// too.
#[gpui::test]
fn a_ban_that_was_paused_has_its_search_paused(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asked().slow = Some(Vec::new());
    w.delete("/ban @*:spam.example -d 1h");
    w.keys("y p");
    w.acts(&[acting::Answer::Done, acting::Answer::Done]);
    w.finds(outcome_of(&[5]));
    assert_eq!(w.asked().deletions.len(), 0);
    tasks(&mut w);
    w.keys("g g p");
    assert_eq!(w.asked().deletions.len(), 1);
}

/// What stays of their messages is said with what went.
#[gpui::test]
fn what_could_not_be_deleted_is_said(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban @*:spam.example -y -d 1w");
    let mut outcome = found();
    outcome.found[0].refused = Some(DeleteRefusal::NotAllowed);
    outcome.missed = vec![(SHED, Failure::Unreadable)];
    w.finds(outcome);
    let batch = w.deletes(|_| Answer::Done);
    assert_eq!(batch.list.len(), 3);
    assert_eq!(
        w.said().as_deref(),
        Some("Deleted 3 messages; 1 not deleted; 1 room could not be read, see Tasks")
    );
}
