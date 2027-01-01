// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the side of the page for several rooms that everyone in
//! them sees (D1020, D1021): that the user is told before the list and in it
//! what a change does and where it cannot be made, that what goes to the
//! account is what the list said, and that the changes are one background
//! task. What each request does is tested against a homeserver in
//! `kyubi-matrix`'s `tests/several_rooms.rs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::TestAppContext;
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{History, Own, Power, Warning};
use kyubi_core::several_rooms::{Setting, Value};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand};
use kyubi_matrix::account::room_admin::{EditAnswer, LevelName, Levels, Permissions, Question};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::several_rooms::{
    LeftWhy, LineAnswer, Names, RoomRead, RoomRun, SeveralRead,
};
use kyubi_matrix::account::steer::Stop;
use tokio::sync::mpsc::UnboundedSender;

use super::super::drag_tests::{press, run, status};
use super::super::room_settings_tests::{Window, window};
use super::super::tasks::actions::TryAgain;
use super::actions::{Choose, OtherSide, Select};
use super::{Entry, Page, Stage, Told};
use crate::actions::OpenNavigator;

const DONE: LineAnswer = LineAnswer::Edit(EditAnswer::Done);

/// What the account was asked to read, and where the page listens.
struct Feed {
    rooms: Vec<RoomKey>,
    names: Names,
    answers: UnboundedSender<SeveralRead>,
}

/// Changes on their way, each line answered by its place.
struct Run {
    rooms: Vec<RoomRun>,
    stop: Stop,
    answers: UnboundedSender<(usize, LineAnswer)>,
}

/// A room in which the account is a moderator.
fn room(key: u64) -> RoomRead {
    RoomRead {
        space: false,
        joined: true,
        let_in: None,
        topic: Some(0),
        encrypted: Some(false),
        join: Some(JoinRule::Invite),
        history: Some(History::Shared),
        listed: Some(false),
        joins: vec![JoinRule::Invite, JoinRule::Knock, JoinRule::Public],
        permissions: Some(power(50, &[])),
        ..RoomRead::unknown(RoomKey(key))
    }
}

/// The Matrix defaults with `events` beside them, for an account with power
/// `own`.
fn power(own: i64, events: &[(&str, i64)]) -> Arc<Permissions> {
    let of = |(kind, level): &(&str, i64)| ((*kind).to_owned(), *level);
    Arc::new(Permissions {
        levels: Levels {
            users_default: 0,
            events_default: 0,
            state_default: 50,
            invite: 0,
            kick: 50,
            ban: 50,
            redact: 50,
            notify_room: 50,
            events: events.iter().map(of).collect::<BTreeMap<_, _>>(),
        },
        content: serde_json::Map::new(),
        own: Own {
            joined: true,
            power: Power::Level(own),
        },
        own_listed: true,
    })
}

impl Window<'_> {
    /// Opens the page of the navigator's first `count` rooms at what
    /// everyone sees.
    fn open_everyone(&mut self, count: usize) -> Feed {
        run(self.cx, OpenNavigator);
        press(self.cx, "escape g g x");
        for _ in 1..count {
            press(self.cx, "shift-j");
        }
        press(self.cx, "secondary-shift-,");
        self.serve();
        run(self.cx, OtherSide);
        self.feed()
    }

    fn feed(&mut self) -> Feed {
        match self.asked() {
            ModerationCommand::FollowSeveral {
                rooms,
                names,
                answers,
            } => Feed {
                rooms,
                names,
                answers,
            },
            _ => panic!("the rooms are read first"),
        }
    }

    fn sent(&mut self) -> Run {
        match self.asked() {
            ModerationCommand::EditSeveral {
                rooms,
                stop,
                answers,
                ..
            } => Run {
                rooms,
                stop,
                answers,
            },
            _ => panic!("the changes go out"),
        }
    }

    fn asked(&mut self) -> ModerationCommand {
        let asked = std::mem::take(&mut *self.inbox.lock().expect("the inbox"));
        let mut asked = asked.into_iter().filter_map(|command| match command {
            Command::Moderation(command) => Some(command),
            _ => None,
        });
        let first = asked.next().expect("the account was asked");
        assert!(asked.next().is_none(), "one command");
        first
    }

    fn quiet(&self) -> bool {
        self.inbox.lock().expect("the inbox").is_empty()
    }

    fn hear(&mut self, feed: &Feed, rooms: Vec<RoomRead>, asking: bool) {
        let sent = feed.answers.send(SeveralRead { rooms, asking });
        assert!(sent.is_ok(), "the page listens");
        self.cx.run_until_parked();
    }

    fn told(&mut self, run: &Run, at: usize, answer: LineAnswer) {
        let sent = run.answers.send((at, answer));
        assert!(sent.is_ok(), "the page listens");
        self.cx.run_until_parked();
    }

    /// The only page there is.
    fn look<T>(&self, at: impl FnOnce(&Page) -> T) -> T {
        self.workspace.read_with(self.cx, |ws, _| {
            let mut pages = ws.several.pages.values();
            at(pages.next().expect("a page"))
        })
    }

    fn place(&self, id: &str) -> usize {
        self.look(|page| {
            let lines = &page.everyone.lines;
            let place = lines.iter().position(|line| line.id == id);
            place.unwrap_or_else(|| {
                let ids: Vec<_> = lines.iter().map(|line| line.id.clone()).collect();
                panic!("no line {id} in {ids:?}")
            })
        })
    }

    /// Chooses the value that line `id` calls `label`.
    fn choose(&mut self, id: &str, label: &str) {
        let line = self.place(id);
        let value = self.offers(id).iter().position(|offer| offer == label);
        let value = value.unwrap_or_else(|| panic!("no {label} in {:?}", self.offers(id)));
        run(self.cx, Choose { line, value });
    }

    fn offers(&self, id: &str) -> Vec<String> {
        let line = self.place(id);
        self.look(|page| {
            let offers = page.everyone.lines[line].offers.iter();
            offers.map(|offer| offer.label.clone()).collect()
        })
    }

    /// What stands under line `id`: what the choice does, and its warnings.
    fn under(&self, id: &str) -> (String, Vec<String>) {
        let line = self.place(id);
        self.look(|page| {
            let line = &page.everyone.lines[line];
            (
                line.effect.clone().unwrap_or_default(),
                line.warnings.clone(),
            )
        })
    }

    fn locked(&self, id: &str) -> Option<String> {
        let line = self.place(id);
        self.look(|page| page.everyone.lines[line].locked.clone())
    }

    /// The list of changes: `room: old > new`, and the notes.
    fn list(&self) -> (Vec<String>, Vec<String>) {
        self.look(|page| {
            let review = page.everyone.review.as_ref().expect("a list of changes");
            let (mut changes, mut notes) = (Vec::new(), Vec::new());
            for entry in &review.entries {
                match entry {
                    Entry::Change { room, old, new, .. } => {
                        changes.push(format!("{}: {old} > {new}", room.0));
                    }
                    Entry::Note { text, .. } => notes.push(text.clone()),
                    Entry::Heading { .. } => {}
                }
            }
            (changes, notes)
        })
    }

    fn stage(&self) -> Option<Stage> {
        self.look(|page| page.everyone.review.as_ref().map(|review| review.stage))
    }

    /// What became of each change.
    fn became(&self) -> Vec<Option<String>> {
        self.look(|page| {
            let review = page.everyone.review.as_ref().expect("a list of changes");
            let told = |entry: &Entry| match entry {
                Entry::Change { told, .. } => Some(told.as_ref().map(|told| match told {
                    Told::Done => "done".to_owned(),
                    Told::Not(why) => why.clone(),
                })),
                _ => None,
            };
            review.entries.iter().filter_map(told).collect()
        })
    }

    /// Room `key` as the navigator calls it.
    fn called(&self, key: u64) -> String {
        self.workspace
            .read_with(self.cx, |ws, _| ws.several_name(0, RoomKey(key)))
    }
}

/// The page says what the rooms have, warns under the line of what a choice
/// lets happen, names in the list what each room had, and sends just that
/// with the warnings it gave. The background task holds one step for each.
#[gpui::test]
fn opening_rooms_to_all_is_warned_of_and_listed(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(3);
    assert_eq!(feed.rooms, [1, 2, 3].map(RoomKey));
    let knock = RoomRead {
        join: Some(JoinRule::Knock),
        ..room(2)
    };
    let public = RoomRead {
        join: Some(JoinRule::Public),
        ..room(3)
    };
    w.hear(&feed, vec![room(1), knock, public], false);
    assert_eq!(w.offers("join").len(), 4, "as they are, and three rules");
    let public = w.offers("join")[3].clone();
    w.choose("join", &public);
    let (effect, warnings) = w.under("join");
    assert_eq!(effect, "Changes 2 rooms.");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(w.quiet(), "nothing goes out yet");

    press(w.cx, "secondary-s");
    let (changes, notes) = w.list();
    let had = w.offers("join");
    let expected = [
        format!("1: {} > {public}", had[1]),
        format!("2: {} > {public}", had[2]),
    ];
    assert_eq!(changes, expected);
    assert_eq!(notes[0], warnings[0]);
    assert!(notes[1].contains(&w.called(3)), "{notes:?}");

    press(w.cx, "secondary-enter");
    let run = w.sent();
    let rooms: Vec<u64> = run.rooms.iter().map(|r| r.changes.room()).collect();
    assert_eq!(rooms, [1, 2]);
    for room in &run.rooms {
        let warned = &room.warnings.settings;
        assert_eq!(warned.as_slice(), [(Setting::Join, Warning::AnyoneJoins)]);
    }
    assert_eq!(w.stage(), Some(Stage::Making));
    let tasks = w
        .workspace
        .read_with(w.cx, |ws, _| ws.tasks_snap().tasks.len());
    assert_eq!(tasks, 1);
    w.told(&run, 0, DONE);
    w.told(&run, 1, DONE);
    drop(run);
    w.cx.run_until_parked();
    assert_eq!(w.stage(), None, "all was made");
}

/// A room this account may not change is named with the reason under the
/// line and in the list, and gets nothing; where it may change none of them
/// the line says so and takes no value.
#[gpui::test]
fn a_room_without_the_power_is_named(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    let member = |key| RoomRead {
        permissions: Some(power(0, &[("m.room.topic", 100)])),
        ..room(key)
    };
    w.hear(&feed, vec![room(1), member(2)], false);
    w.choose("history", "Members, from when they joined");
    let (effect, _) = w.under("history");
    let two = w.called(2);
    assert_eq!(
        effect,
        format!("Changes 1 room, and not {two}: that takes a moderator.")
    );
    press(w.cx, "secondary-s");
    let (changes, notes) = w.list();
    assert_eq!(changes.len(), 1);
    assert_eq!(
        notes,
        [format!("{two} cannot be changed: that takes a moderator.")]
    );
    press(w.cx, "escape");

    w.hear(&feed, vec![member(1)], false);
    let locked = w.locked("topic").unwrap_or_default();
    assert_eq!(locked, "This takes an admin in every one of them");
    let line = w.place("topic");
    run(w.cx, Select { line });
    press(w.cx, "enter");
    assert!(w.look(|page| page.writing.is_none()));
}

/// Whoever opens a permission by way of another is told which, at the one
/// they changed: what everyone has reaches all that hang on it.
#[gpui::test]
fn what_everyone_gets_is_spelt_out(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    let admin = |key| RoomRead {
        permissions: Some(power(100, &[("m.room.power_levels", 100)])),
        ..room(key)
    };
    w.hear(&feed, vec![admin(1), admin(2)], false);
    let ban = "level.ban";
    assert_eq!(w.offers(ban), ["Everyone", "Moderators", "Admins"]);
    w.choose(ban, "Everyone");
    let (effect, warnings) = w.under(ban);
    assert_eq!(effect, "Changes 2 rooms.");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("Everyone will be able to: "));
    press(w.cx, "secondary-s");
    assert!(w.list().1.contains(&warnings[0]));
    press(w.cx, "secondary-enter");
    let run = w.sent();
    for room in &run.rooms {
        let Some(Question::Levels {
            opens, own_falls, ..
        }) = &room.warnings.levels
        else {
            panic!("the run holds what was warned of");
        };
        assert_eq!(
            (opens.as_slice(), *own_falls),
            (&[LevelName::Ban][..], false)
        );
    }
}

/// A topic is written in a field; what others wrote for the rooms stands in
/// the list as it is, on one line.
#[gpui::test]
fn a_topic_is_written_for_all(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    let old = feed.names.topic_number("Tea\nand  cake");
    let two = RoomRead {
        topic: Some(old),
        ..room(2)
    };
    w.hear(&feed, vec![room(1), two], false);
    let line = w.place("topic");
    run(w.cx, Select { line });
    press(w.cx, "enter");
    w.cx.simulate_input("Foxes");
    press(w.cx, "enter secondary-s");
    let (changes, _) = w.list();
    assert_eq!(
        changes,
        ["1: No topic > Foxes", "2: Tea \u{21b5} and  cake > Foxes"]
    );
    press(w.cx, "secondary-enter");
    let run = w.sent();
    let Value::Other(new) = run.rooms[0].changes.lines()[0].new else {
        panic!("a topic");
    };
    assert_eq!(feed.names.topic(new), "Foxes");
}

/// What is read while the list is open waits: the list stays what the user
/// reads, and the page has the news once it is closed.
#[gpui::test]
fn the_open_list_stays_as_it_is(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], false);
    w.choose("history", "Members, from when they joined");
    press(w.cx, "secondary-s");
    let before = w.list();
    let joined = RoomRead {
        history: Some(History::Joined),
        ..room(2)
    };
    w.hear(&feed, vec![joined], false);
    assert_eq!(w.list(), before);
    press(w.cx, "escape");
    assert_eq!(w.under("history").0, "Changes 1 room.");
}

/// Each answer is told at its change, the background task counts them, what
/// got none is said to be unknown, and the list is there to try again.
#[gpui::test]
fn each_change_says_what_became_of_it(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(3);
    w.hear(&feed, vec![room(1), room(2), room(3)], false);
    w.choose("history", "Members, from when they joined");
    w.choose("listed", "On");
    press(w.cx, "secondary-s secondary-enter");
    let run = w.sent();
    let lines: usize = run.rooms.iter().map(|r| r.changes.lines().len()).sum();
    assert_eq!(lines, 6);
    let selected =
        |w: &Window<'_>| w.look(|page| page.everyone.review.as_ref().map(|review| review.selected));
    press(w.cx, "]");
    assert_eq!(selected(&w), Some(3), "the first of the other setting");
    press(w.cx, "[");
    assert_eq!(selected(&w), Some(0));
    w.told(&run, 0, DONE);
    w.told(
        &run,
        1,
        LineAnswer::Edit(EditAnswer::Failed(Failure::Refused)),
    );
    w.told(&run, 2, LineAnswer::Left(LeftWhy::Another));
    w.told(&run, 3, LineAnswer::Left(LeftWhy::Another));
    let asks = EditAnswer::Asks(Question::Setting(Warning::AnyoneReads));
    w.told(&run, 4, LineAnswer::Edit(asks));
    assert_eq!(w.became().iter().flatten().count(), 5);
    drop(run);
    w.cx.run_until_parked();
    assert_eq!(w.stage(), Some(Stage::Made));
    let became = w.became();
    let done = became.iter().filter(|told| told.as_deref() == Some("done"));
    assert_eq!((done.count(), became.iter().flatten().count()), (1, 6));
    let said = |text: &str| became.iter().flatten().any(|told| told.contains(text));
    assert!(said("anyone could read the messages"), "{became:?}");
    assert!(said("No answer came"), "{became:?}");
    press(w.cx, "escape");
    assert_eq!(w.stage(), None);
    assert_eq!(w.look(|page| page.everyone.edits.len()), 2);
}

/// `escape` ends the run: the account hears of it, and what was not sent is
/// told as such.
#[gpui::test]
fn sending_can_be_stopped(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], false);
    w.choose("listed", "On");
    press(w.cx, "secondary-s secondary-enter");
    let run = w.sent();
    assert!(!run.stop.asked());
    let state = |w: &Window<'_>| {
        w.workspace
            .read_with(w.cx, |ws, _| ws.tasks_snap().tasks[0].state)
    };
    press(w.cx, "p");
    assert_eq!(state(&w), "paused", "`p` pauses the run");
    press(w.cx, "p");
    assert_eq!(state(&w), "running");
    press(w.cx, "escape");
    assert!(run.stop.asked());
    let stopped = || LineAnswer::Edit(EditAnswer::Failed(Failure::Stopped));
    w.told(&run, 0, stopped());
    w.told(&run, 1, stopped());
    drop(run);
    w.cx.run_until_parked();
    let not = Some("Not sent: stopped before this one".to_owned());
    assert_eq!(w.became(), [not.clone(), not]);

    // "Try again" in the background tasks shows the page with what is left.
    let task = w
        .workspace
        .read_with(w.cx, |ws, _| ws.tasks_snap().tasks[0].id);
    let task = Some(task);
    w.cx.dispatch_action(TryAgain { task });
    w.cx.run_until_parked();
    assert_eq!(w.stage(), None);
    assert_eq!(w.under("listed").0, "Changes 2 rooms.");
}

/// The rooms are read for as long as the page is shown, and by the next
/// actor when one took the other's place; an account that is gone is asked
/// nothing and told of.
#[gpui::test]
fn the_rooms_are_read_while_the_page_is_shown(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], false);
    w.workspace.update(w.cx, |ws, cx| ws.several_again(0, cx));
    w.cx.run_until_parked();
    assert!(feed.answers.is_closed());
    let feed = w.feed();
    w.hear(&feed, vec![room(1), room(2)], false);
    w.choose("listed", "On");
    press(w.cx, "secondary-s");
    w.workspace
        .update(w.cx, |ws, _| ws.accounts[0].removed = true);
    press(w.cx, "secondary-enter");
    assert!(w.quiet(), "nothing is sent");
    let said = status(&w.workspace, w.cx).unwrap_or_default();
    assert!(said.contains("not connected"), "{said}");
    w.workspace
        .update(w.cx, |ws, _| ws.accounts[0].removed = false);
    run(w.cx, crate::actions::Close);
    assert!(feed.answers.is_closed(), "nobody reads any more");
}

/// The side that is not looked at misses what happens, so it is read again
/// once it is: after another actor took the account over, and after the tab
/// was closed.
#[gpui::test]
fn the_other_side_is_read_again(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], true);
    run(w.cx, OtherSide);
    w.serve();
    w.workspace.update(w.cx, |ws, cx| ws.several_again(0, cx));
    w.cx.run_until_parked();
    assert!(feed.answers.is_closed());
    assert!(w.quiet(), "nobody looks at it");
    run(w.cx, OtherSide);
    let feed = w.feed();
    assert_eq!(w.locked("history"), None);
    w.hear(&feed, vec![room(1), room(2)], false);
    run(w.cx, OtherSide);
    run(w.cx, OtherSide);
    assert!(w.quiet(), "it is followed all the while");
}

/// An actor that ends the reading is not asked over and over; the next one
/// is.
#[gpui::test]
fn an_ended_reading_waits_for_the_next_actor(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], false);
    drop(feed);
    w.cx.run_until_parked();
    run(w.cx, Select { line: 1 });
    assert!(w.quiet());
    w.workspace.update(w.cx, |ws, cx| ws.several_again(0, cx));
    w.cx.run_until_parked();
    assert_eq!(w.feed().rooms.len(), 2);
}

/// Changes that end while the other side is looked at are no choice any
/// more.
#[gpui::test]
fn a_run_ends_on_the_other_side(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    w.hear(&feed, vec![room(1), room(2)], false);
    w.choose("listed", "On");
    press(w.cx, "secondary-s secondary-enter");
    let sent = w.sent();
    run(w.cx, OtherSide);
    w.serve();
    w.told(&sent, 0, DONE);
    w.told(&sent, 1, DONE);
    drop(sent);
    w.cx.run_until_parked();
    run(w.cx, OtherSide);
    assert_eq!(w.under("listed").0, "");
    assert_eq!(w.stage(), None);
}

/// A change that is left out takes its warning along: the run agrees to
/// what the list still says, and to no more.
#[gpui::test]
fn a_change_left_out_is_not_agreed_to(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    let admin = |key| RoomRead {
        permissions: Some(power(100, &[("m.room.power_levels", 100)])),
        ..room(key)
    };
    w.hear(&feed, vec![admin(1), admin(2)], false);
    w.choose("level.remove", "Everyone");
    w.choose("level.ban", "Everyone");
    press(w.cx, "secondary-s");
    let (changes, notes) = w.list();
    assert_eq!((changes.len(), notes.len()), (4, 2));
    // Room 1 keeps who can remove people.
    press(w.cx, "x");
    press(w.cx, "secondary-enter");
    let run = w.sent();
    let opens = |at: usize| match &run.rooms[at].warnings.levels {
        Some(Question::Levels { opens, .. }) => opens.clone(),
        _ => Vec::new(),
    };
    assert_eq!(run.rooms[0].changes.lines().len(), 1);
    assert_eq!(opens(0), [LevelName::Ban]);
    assert_eq!(opens(1).len(), 2);
}

/// The place in the server's list comes from the homeserver, after the
/// rest: until then the line says so, and nothing is taken for unreadable.
#[gpui::test]
fn the_public_list_is_waited_for(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let feed = w.open_everyone(2);
    let early = |key| RoomRead {
        listed: None,
        ..room(key)
    };
    w.hear(&feed, vec![early(1), early(2)], true);
    let locked = w.locked("listed").unwrap_or_default();
    assert!(locked.starts_with("Asking the homeserver"), "{locked}");
    assert_eq!(w.locked("history"), None);
    w.hear(&feed, vec![room(1), room(2)], false);
    assert_eq!(w.locked("listed"), None);
    assert_eq!(w.offers("listed"), ["On", "Off"]);
}
