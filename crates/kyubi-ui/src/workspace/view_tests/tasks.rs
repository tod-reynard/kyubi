// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the background tasks (`tasks.rs`, D680 to D682): a command
//! on several people is listed with its counts, pauses, goes on, is
//! cancelled and asked again about the rest, by key and by mouse; its
//! question may close meanwhile; and nothing of a removed account stays.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_core::membership::{JoinRule, leave_notice};
use kyubi_core::moderation::{Act, ActQuestion};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::membership::{ChangeMembership, MembershipChange};
use kyubi_matrix::account::moderation::{Answer, Batch, Failure, ModerationCommand, Stop, Way};
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::TaskList;
use tokio::sync::mpsc::UnboundedSender;

use super::super::acting::{Target, Wanted, actions as moderate};
use super::super::room_commands::{self, Which};
use super::super::stage_tests::Config;
use super::super::tasks::job::{Job, Ready};
use super::super::tasks::{About, TasksSnap, What, actions, failed_item, limits_of};
use super::super::{ActingSnap, PanelKind, Workspace};
use super::{click, workspace};
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// A command under way: what the account was told, and how it answers.
struct Run {
    batch: Batch,
    stop: Stop,
    answers: UnboundedSender<(usize, Answer)>,
}

/// An account that says of everybody that the act can be done, and leaves
/// each run to the test.
struct Steered {
    acct: AcctId,
    runs: Arc<Mutex<Vec<Run>>>,
    /// The leaves that were agreed to, unanswered.
    leaves: Arc<Mutex<Vec<ChangeMembership>>>,
}

impl AccountHandle for Steered {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Moderation(ModerationCommand::Plan { batch, answers, .. }) => {
                for at in 0..batch.pairs.len() {
                    let _sent = answers.send((at, Answer::Ready));
                }
            }
            Command::Moderation(ModerationCommand::Act {
                batch,
                stop,
                answers,
                ..
            }) => lock(&self.runs).push(Run {
                batch,
                stop,
                answers,
            }),
            Command::ChangeMembership(command) if command.confirmed => {
                lock(&self.leaves).push(command);
            }
            Command::ChangeMembership(command) => {
                let notice = leave_notice(JoinRule::Invite, None);
                let _sent = command.done.send(Ok(MembershipChange::Asks {
                    notice,
                    members_known: false,
                }));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        lock(&self.runs).len()
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().expect("nobody panicked")
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    runs: Arc<Mutex<Vec<Run>>>,
    leaves: Arc<Mutex<Vec<ChangeMembership>>>,
}

impl<'a> Shown<'a> {
    /// Room 1 of the account, open.
    fn new(cx: &'a mut TestAppContext) -> Self {
        let runs = Arc::<Mutex<Vec<Run>>>::default();
        let leaves = Arc::<Mutex<Vec<ChangeMembership>>>::default();
        let handle = Steered {
            acct: AcctId::new_random(),
            runs: Arc::clone(&runs),
            leaves: Arc::clone(&leaves),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        Self {
            workspace,
            cx,
            runs,
            leaves,
        }
    }

    /// Lifts the bans of the `people` of room 1, as a command with `--yes`
    /// does.
    fn unban(&mut self, people: std::ops::Range<u64>) {
        self.act(Act::Unban, people);
    }

    fn act(&mut self, act: Act, people: std::ops::Range<u64>) {
        let targets = people.map(|user| Target {
            room: RoomKey(1),
            user: UserKey(user),
            name: Some(format!("Person {user}")),
            id: Some(format!("@user{user}:example.org")),
        });
        let wanted = Wanted {
            account: 0,
            act,
            targets: targets.collect(),
            reason: String::new(),
            answers: false,
            pattern: false,
            yes: true,
            choose: false,
            dry: false,
            delete: None,
            joined: None,
            typed: None,
        };
        self.workspace
            .update_in(self.cx, |ws, w, cx| ws.act_on_people(wanted, w, cx));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, end: &str) {
        click(self.cx, end);
    }

    /// Run `run` sends the request of step `at`.
    fn goes_out(&mut self, run: usize, at: usize) {
        lock(&self.runs)[run].stop.tell(at, Way::Out);
        self.cx.run_until_parked();
    }

    /// The homeserver answers for step `at` of run `run`.
    fn answers(&mut self, run: usize, at: usize, answer: Answer) {
        let sent = lock(&self.runs)[run].answers.send((at, answer));
        sent.expect("somebody listens");
        self.cx.run_until_parked();
    }

    /// The last answers of run `run` have come.
    fn ends(&mut self, run: usize) {
        lock(&self.runs).remove(run);
        self.cx.run_until_parked();
    }

    fn asked_to_stop(&self, run: usize) -> bool {
        lock(&self.runs)[run].stop.asked()
    }

    fn question(&mut self) -> Option<ActingSnap> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).acting)
    }

    /// The tasks as `state: done of steps`, whatever is on screen.
    fn tasks(&mut self) -> Vec<String> {
        let snap = self.snap();
        let line = |task: &super::super::tasks::TaskSnap| {
            format!("{}: {} of {}", task.state, task.done, task.steps)
        };
        snap.tasks.iter().map(line).collect()
    }

    fn snap(&mut self) -> TasksSnap {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| workspace.read(cx).tasks_snap())
    }

    /// Opens the view by its keys, and has the keys in it.
    fn open_view(&mut self) {
        self.keys("escape secondary-shift-b");
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel();
            assert_eq!(ws.panel_kind(panel), PanelKind::View(ViewKind::Tasks));
            let model = ws.panel_model(panel, cx);
            assert!(matches!(model, Some(ModelSnap::Tasks(_))), "it has a model");
        });
    }

    fn status(&mut self) -> Option<String> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.status.as_deref().map(str::to_owned)
        })
    }
}

/// A command on several people goes to the background, and is paused, goes
/// on and is cancelled there by key. What was done stays done, and asking
/// again is about the rest alone.
#[gpui::test]
fn a_command_is_steered_by_key(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(2..6);
    assert_eq!(w.question().map(|q| q.stage), Some("acting"));
    w.goes_out(0, 0);
    w.answers(0, 0, Answer::Done);
    w.keys("b");
    assert!(w.question().is_none(), "the question gives way");
    assert!(!w.asked_to_stop(0), "the work goes on");

    w.open_view();
    assert_eq!(w.tasks(), ["running: 1 of 4"]);
    w.goes_out(0, 1);
    w.keys("j p");
    assert_eq!(w.tasks(), ["pausing: 1 of 4"]);
    w.answers(0, 1, Answer::Done);
    assert_eq!(w.tasks(), ["paused: 2 of 4"]);
    let busy = w
        .workspace
        .read_with(w.cx, |ws, _| ws.busy_and_data_revision().0);
    assert_eq!(
        busy, 1,
        "only the account's own count, which this one keeps"
    );
    w.keys("p");
    assert_eq!(w.tasks(), ["running: 2 of 4"]);

    w.goes_out(0, 2);
    w.keys("x");
    assert!(w.asked_to_stop(0));
    assert_eq!(w.tasks(), ["cancelling: 2 of 4"]);
    w.answers(0, 2, Answer::Done);
    w.answers(0, 3, Answer::Failed(Failure::Stopped));
    w.ends(0);
    assert_eq!(w.tasks(), ["cancelled: 3 of 4"]);
    assert_eq!(w.snap().tasks[0].not_sent, 1);
    let says = |ws: &Workspace| ws.status.as_ref().map(ToString::to_string);
    let says = w.workspace.read_with(w.cx, |ws, _| says(ws));
    let says = says.expect("the status bar says how it ended");
    assert!(says.ends_with("; 1 not sent"), "not a failure: {says}");

    w.keys("r");
    let again = w.question().expect("it is asked again");
    let listed: Vec<u64> = again.listed.iter().map(|(_, user, _)| *user).collect();
    assert_eq!((again.stage, listed), ("asked", vec![5]));
    assert_eq!(w.tasks(), ["cancelled: 3 of 4"], "nothing began yet");
    w.keys("y");
    assert_eq!(lock(&w.runs)[0].batch.pairs.len(), 1);
    assert_eq!(w.tasks(), Vec::<String>::new(), "one person is quick");
    w.cx.executor().advance_clock(Duration::from_secs(6));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["running: 0 of 1"], "unless the server is slow");
}

/// Everything works by mouse alone: the arrow lists the steps, and the
/// buttons pause, cancel and clear.
#[gpui::test]
fn a_command_is_steered_by_mouse(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(2..5);
    w.click(".acting.background");
    w.open_view();
    let id = w.snap().tasks[0].id;
    w.click(&format!(".task.{id}.fold"));
    assert!(w.snap().tasks[0].open);
    let rows = w.workspace.read_with(w.cx, |ws, _| ws.tasks.rows().len());
    assert_eq!(rows, 4);
    w.click(&format!(".task.{id}.step.2"));
    assert_eq!(w.snap().selected, Some(3));
    w.click(&format!(".task.{id}.fold"));
    assert_eq!(w.snap().selected, Some(0), "from a step to its task");

    w.click(&format!(".task.{id}.pause"));
    assert_eq!(w.tasks(), ["paused: 0 of 3"]);
    let paused = |ws: &Workspace| ws.tasks.paused();
    assert_eq!(w.workspace.read_with(w.cx, |ws, _| paused(ws)), 1);
    w.click(".pause_all");
    assert_eq!(w.workspace.read_with(w.cx, |ws, _| paused(ws)), 0);
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    w.click(&format!(".task.{id}.cancel"));
    for at in 0..3 {
        w.answers(0, at, Answer::Failed(Failure::Stopped));
    }
    w.ends(0);
    assert_eq!(w.tasks(), ["cancelled: 0 of 3"]);
    w.click(&format!(".task.{id}.clear"));
    assert_eq!(w.tasks(), Vec::<String>::new());
}

/// The status bar's button counts what goes on, opens the view and hides
/// it again, and says when a part was not done until the view was seen.
#[gpui::test]
fn the_status_bar_shows_and_hides_the_view(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let label = |w: &mut Shown<'_>| {
        let summary = w.workspace.read_with(w.cx, |ws, _| ws.tasks.summary());
        super::super::tasks_view::button_label(summary)
    };
    assert_eq!(label(&mut w), "Tasks, nothing goes on");
    w.unban(2..4);
    assert_eq!(label(&mut w), "Tasks, 1 task goes on");
    w.keys("b");
    w.answers(0, 0, Answer::Done);
    w.answers(0, 1, Answer::Failed(Failure::Refused));
    w.ends(0);
    assert_eq!(
        label(&mut w),
        "Tasks, nothing goes on, 1 ended with a part not done"
    );
    w.click("status.tasks");
    w.cx.update(|window, _| window.refresh());
    w.cx.run_until_parked();
    assert_eq!(label(&mut w), "Tasks, nothing goes on");
    let shown = |w: &mut Shown<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.find(ViewKind::Tasks.key());
            panel.is_some_and(|panel| ws.on_screen(panel))
        })
    };
    assert!(shown(&mut w));
    w.click("status.tasks");
    assert!(!shown(&mut w));
    w.cx.dispatch_action(actions::Toggle);
    w.cx.run_until_parked();
    assert!(shown(&mut w));
}

/// Two commands run beside each other, "Pause all" pauses both, and "Clear
/// finished" leaves what goes on.
#[gpui::test]
fn several_tasks_are_steered_at_once(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(2..4);
    w.unban(4..7);
    assert_eq!(
        lock(&w.runs).len(),
        2,
        "the first goes on in the background"
    );
    w.keys("b");
    w.open_view();
    w.keys("shift-p");
    assert_eq!(w.tasks(), ["paused: 0 of 2", "paused: 0 of 3"]);
    w.keys("shift-p");
    for at in 0..2 {
        w.answers(0, at, Answer::Done);
    }
    w.ends(0);
    let mut tasks = w.tasks();
    tasks.sort();
    assert_eq!(tasks, ["done: 2 of 2", "running: 0 of 3"]);
    w.keys("shift-d");
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    w.keys("shift-d");
    assert_eq!(w.status().as_deref(), Some("Refused: no task has ended"));
}

/// An account that stops cuts its tasks off, and says so; removed, it takes
/// them with it.
#[gpui::test]
fn an_account_takes_its_tasks_with_it(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(2..5);
    w.goes_out(0, 0);
    w.ends(0);
    assert_eq!(w.tasks(), ["cut_off: 0 of 3"]);
    let task = w.snap();
    assert_eq!((task.tasks[0].unclear, task.tasks[0].not_sent), (1, 2));
    assert_eq!(task.missed, 1, "nobody has seen it");
    w.keys("escape");
    w.open_view();
    w.cx.update(|window, _| window.refresh());
    w.cx.run_until_parked();
    assert_eq!(w.snap().missed, 0, "it is on screen");
    w.keys("shift-d");
    assert_eq!(
        w.tasks(),
        ["cut_off: 0 of 3"],
        "it stays until it is answered"
    );
    w.workspace
        .update_in(w.cx, |ws, _, cx| ws.account_removed(0, cx));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), Vec::<String>::new());
    let gone = w
        .workspace
        .read_with(w.cx, |ws, _| ws.tasks.holds_nothing_of(0));
    assert!(gone);
}

/// Nothing is listed otherwise than before D1362 until the user chooses.
#[test]
fn the_usual_limits_are_those_of_before() {
    let limits = limits_of(&TaskList::default());
    assert_eq!(limits.after_ms, 5_000);
    assert_eq!((limits.at_once_from, limits.marked_read_from), (2, 20));
    assert_eq!((limits.files_from, limits.keep_ended), (0, 50));
}

/// The settings of the list decide from how many people on a command is
/// listed at once, after how long another is, and how many that ended stay.
/// They hold at once, for what goes on already too, and hide no failure.
#[gpui::test]
fn the_settings_say_what_is_listed(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let load = |text: &str, cx: &mut gpui::App| {
        config.write("settings.jsonc", text);
        cx.set_global(SettingsGlobal(config.load()));
    };
    let few = r#"{ "interface.tasks.list_bulk_from": 4, "interface.tasks.list_after_seconds": 9 }"#;
    cx.update(|cx| load(few, cx));
    let mut w = Shown::new(cx);
    let none = Vec::<String>::new();

    w.unban(2..5);
    assert_eq!(w.tasks(), none, "three are fewer than four");
    w.cx.executor().advance_clock(Duration::from_millis(8_900));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), none, "it is not slow yet");
    w.cx.executor().advance_clock(Duration::from_millis(200));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["running: 0 of 3"]);

    w.cx.update(|_, cx| load(r#"{ "interface.tasks.list_after_seconds": 3600 }"#, cx));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["running: 0 of 3"], "listed at once from two on");
    w.cx.update(|_, cx| {
        load(
            r#"{ "interface.tasks.list_bulk_from": 4,
                 "interface.tasks.list_after_seconds": 3600 }"#,
            cx,
        );
    });
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), none, "and not any more");

    w.answers(0, 0, Answer::Done);
    w.answers(0, 1, Answer::Failed(Failure::NotAllowed));
    w.answers(0, 2, Answer::Done);
    w.ends(0);
    assert_eq!(w.tasks(), ["missed: 2 of 3"], "a failure is listed");
}

/// Of the tasks that ended well, as many stay as the user chose.
#[gpui::test]
fn as_many_ended_tasks_stay_as_chosen(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    config.write("settings.jsonc", r#"{ "interface.tasks.keep_ended": 1 }"#);
    cx.update(|cx| cx.set_global(SettingsGlobal(config.load())));
    let mut w = Shown::new(cx);
    for people in [2..4, 4..7] {
        let count = people.end - people.start;
        w.unban(people);
        for at in 0..count {
            w.answers(0, usize::try_from(at).expect("few"), Answer::Done);
        }
        w.ends(0);
        w.keys("escape");
        w.cx.executor().advance_clock(Duration::from_secs(1));
    }
    assert_eq!(w.tasks(), ["done: 3 of 3"]);
}

/// A job is over when its code ends, in whatever way: what was reported of
/// its steps is listed first, and those without an answer are cut off. The
/// one on its way may have been done, and the other was not sent.
#[gpui::test]
fn a_job_ends_with_its_code(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let (ready, stop) = Ready::new();
    let (leave, left) = tokio::sync::oneshot::channel::<()>();
    let job = Job {
        account: Some(0),
        what: What::Several(1),
        steps: (0..3).map(|_| About::Unnamed).collect(),
        ready,
    };
    w.workspace.update(w.cx, |ws, cx| {
        ws.run_job(job, cx, async move |doing, this, cx| {
            let _told = this.update(cx, |ws, cx| doing.heard(ws, 0, (Item::Done, None), cx));
            let _left = doing.wait(left, cx).await;
        });
    });
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["running: 1 of 3"]);
    stop.tell(1, Way::Out);
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["running: 1 of 3"]);
    drop(leave);
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["cut_off: 1 of 3"]);
    let task = w.snap();
    assert_eq!((task.tasks[0].unclear, task.tasks[0].not_sent), (1, 1));
}

/// The question of a command says that it is paused, and its keys steer it
/// there too.
#[gpui::test]
fn a_question_pauses_its_command(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(2..5);
    w.keys("p");
    assert_eq!(w.tasks(), ["paused: 0 of 3"]);
    let note = w.workspace.read_with(w.cx, |ws, _| {
        let id = ws.tasks.rows()[0].task;
        ws.task_note(id)
    });
    assert_eq!(note.as_deref(), Some("Paused."));
    w.keys("p");
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    w.keys("escape");
    assert!(w.asked_to_stop(0));
}

/// Somebody who was invited without the reason is invited: the step is done,
/// says so, and is not asked about again.
#[gpui::test]
fn an_invitation_without_its_reason_is_done(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.unban(1..3);
    w.keys("b");
    w.goes_out(0, 0);
    w.answers(0, 0, Answer::Failed(Failure::ReasonNotSent));
    w.goes_out(0, 1);
    w.answers(0, 1, Answer::Done);
    w.ends(0);
    let task = w.snap().tasks.remove(0);
    assert_eq!((task.done, task.not_done, task.state), (2, 0, "done"));
    assert_eq!(task.offers, [""; 0]);
    let said = w.status().expect("a failure stays");
    assert!(said.ends_with("the reason was not sent to 1"), "{said}");
}

/// A command on rooms that is paused when its account's actor ends is cut
/// off there and then, and the next actor is asked for nothing (D682).
#[gpui::test]
fn a_paused_command_on_rooms_ends_with_its_actor(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let rooms = (1..4).map(|room| Which::Room(RoomKey(room))).collect();
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let act = (room_commands::Act::Leave, None);
        ws.ask_about_the_rest(0, 0, act, rooms, window, cx);
    });
    w.cx.run_until_parked();
    w.keys("y");
    let first = lock(&w.leaves).pop().expect("the first is asked for");
    w.keys("p");
    let left = Ok(MembershipChange::Left);
    first.done.send(left).expect("somebody listens");
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["paused: 1 of 3"]);

    w.workspace.update(w.cx, |ws, cx| ws.actor_gone(0, cx));
    w.cx.run_until_parked();
    assert_eq!(w.tasks(), ["cut_off: 1 of 3"]);
    assert_eq!(w.snap().tasks[0].not_sent, 2);
    w.open_view();
    w.keys("p");
    assert!(lock(&w.leaves).is_empty(), "nothing more is asked for");
}

/// Whoever was to be invited without the room's history is asked about so
/// again.
#[gpui::test]
fn trying_again_keeps_the_history_back(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.act(Act::Invite, 2..4);
    for at in 0..2 {
        w.answers(0, at, Answer::Failed(Failure::HistoryUnshared));
    }
    w.ends(0);
    w.cx.dispatch_action(moderate::WithoutHistory);
    w.cx.run_until_parked();
    w.keys("y");
    assert!(lock(&w.runs)[0].batch.unshared);
    for at in 0..2 {
        w.answers(0, at, Answer::Failed(Failure::TooManyTries));
    }
    w.ends(0);
    w.open_view();
    w.keys("r");
    let asked = w.question().map(|question| question.stage);
    assert_eq!(asked, Some("asked"));
    w.keys("y");
    assert!(lock(&w.runs)[0].batch.unshared, "the choice stays");
}

/// Agreeing to the question one person raised leaves the others that were
/// not done on the list, to be tried again.
#[gpui::test]
fn a_question_of_one_keeps_what_failed_beside_it(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.act(Act::Ban, 2..5);
    w.answers(0, 0, Answer::Done);
    w.answers(0, 1, Answer::Failed(Failure::TooManyTries));
    let question = ActQuestion {
        room: 1,
        user: 4,
        act: Act::Ban,
        membership: None,
        lasting: None,
    };
    w.answers(0, 2, Answer::Asks(question));
    w.ends(0);
    w.keys("y");
    assert_eq!(lock(&w.runs)[0].batch.pairs.len(), 1);
    w.answers(0, 0, Answer::Done);
    w.ends(0);
    assert_eq!(w.tasks(), ["missed: 1 of 2"]);
    w.open_view();
    w.keys("r");
    let again = w.question().expect("it is asked again");
    let listed: Vec<u64> = again.listed.iter().map(|(_, user, _)| *user).collect();
    assert_eq!(listed, [3]);
}

/// What the user's own rule held back was refused, not failed: it is not
/// offered again.
#[test]
fn a_room_kept_read_only_is_no_failure() {
    let held = Failure::HeldBack(HeldBack::ReadOnly);
    assert_eq!(failed_item(held), Item::Refused);
}
