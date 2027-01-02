// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the commands that a quit cuts off (`tasks/kept.rs`, D682): each
//! step is in the sealed file once its request is out; the next start lists
//! what was left as cut off and sends nothing; and only the answer to the
//! command's own question does.

use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::membership::{JoinRule, leave_notice};
use kyubi_core::moderation::Act;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::manager::{Manager, WindowsRead};
use kyubi_matrix::account::membership::MembershipChange;
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand, Pair, Stop, Way};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::saved::{Found, Names, SavedCommand, SavedId};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use super::Workspace;
use super::acting::{Target, Wanted};
use super::room_commands::{self, Which};
use super::session_file::{ActFile, Id, KeptTasks, StepFile, TaskFile, WindowFile};
use super::session_plan::Saving;
use super::session_tests::{Temp, read_back, wait_for};
use super::tasks::{About, What, actions};
use super::view_tests::workspace_of;
use crate::accounts::AccountsGlobal;

struct Run {
    batch: Batch,
    stop: Stop,
    answers: UnboundedSender<(usize, Answer)>,
}

type Asked = (Vec<SavedId>, Vec<SavedId>, oneshot::Sender<Found>);

/// An account that names room `n` `!r<n>:hs.test` and person `n`
/// `@u<n>:hs.test`, says of everybody that the act can be done, and leaves
/// each run to the test.
struct Named {
    acct: AcctId,
    /// What its keys are more than the numbers in the IDs: an account counts
    /// its own.
    ahead: u64,
    /// Whether it leaves a save's questions for names open.
    silent: bool,
    unanswered: Mutex<Vec<oneshot::Sender<Names>>>,
    has: Vec<u64>,
    runs: Mutex<Vec<Run>>,
    /// The leaves that were agreed to, in order.
    left: Mutex<Vec<RoomKey>>,
    /// The questions of a restore, while the rooms are not listed yet.
    held: Mutex<Option<Vec<Asked>>>,
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().expect("nobody panicked")
}

fn number(id: &SavedId) -> u64 {
    let digits = id.as_str().chars().filter(char::is_ascii_digit);
    digits.collect::<String>().parse().expect("a number")
}

impl Named {
    fn new(acct: AcctId, has: &[u64]) -> Arc<Self> {
        Arc::new(Self::plain(acct, has))
    }

    fn plain(acct: AcctId, has: &[u64]) -> Self {
        Self {
            acct,
            ahead: 0,
            silent: false,
            unanswered: Mutex::default(),
            has: has.to_vec(),
            runs: Mutex::default(),
            left: Mutex::default(),
            held: Mutex::default(),
        }
    }

    fn find(&self, (rooms, people, done): Asked) {
        let key = |id: &SavedId| number(id) + self.ahead;
        let had = |id: &SavedId| self.has.contains(&number(id)).then(|| RoomKey(key(id)));
        let _sent = done.send(Found {
            rooms: rooms.iter().map(had).collect(),
            threads: Vec::new(),
            people: people.iter().map(|id| Some(UserKey(key(id)))).collect(),
        });
    }
}

impl AccountHandle for Named {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Saved(SavedCommand::Name { done, .. }) if self.silent => {
                lock(&self.unanswered).push(done);
            }
            Command::Saved(SavedCommand::Name {
                rooms,
                people,
                done,
                ..
            }) => {
                let named = |id: String| Some(SavedId::new(id));
                let rooms = rooms
                    .iter()
                    .map(|r| named(format!("!r{}:hs.test", r.0 - self.ahead)));
                let people = people
                    .iter()
                    .map(|u| named(format!("@u{}:hs.test", u.0 - self.ahead)));
                let _sent = done.send(Names {
                    rooms: rooms.collect(),
                    threads: Vec::new(),
                    people: people.collect(),
                });
            }
            Command::Saved(SavedCommand::Find {
                rooms,
                people,
                done,
                ..
            }) => {
                let asked = (rooms, people, done);
                match lock(&self.held).as_mut() {
                    Some(held) => held.push(asked),
                    None => self.find(asked),
                }
            }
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
            Command::ChangeMembership(command) => {
                let answer = if command.confirmed {
                    lock(&self.left).push(command.room);
                    MembershipChange::Left
                } else {
                    MembershipChange::Asks {
                        notice: leave_notice(JoinRule::Invite, None),
                        members_known: false,
                    }
                };
                let _sent = command.done.send(Ok(answer));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn step(item: Item, room: u64, user: Option<u64>) -> StepFile {
    StepFile {
        item,
        room: Id(format!("!r{room}:hs.test")),
        link: None,
        user: user.map(|user| Id(format!("@u{user}:hs.test"))),
        name: None,
        why: None,
    }
}

fn task(acct: AcctId, act: ActFile, steps: Vec<StepFile>) -> TaskFile {
    TaskFile {
        account: acct.to_string(),
        act,
        reason: None,
        pattern: false,
        unshared: false,
        answers: false,
        steps,
    }
}

/// A window whose file holds `tasks`, with accounts of `handles`.
fn started(
    cx: &mut TestAppContext,
    handles: Vec<Arc<dyn AccountHandle>>,
    tasks: Vec<TaskFile>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = workspace_of(cx, handles);
    workspace.update_in(cx, |ws, window, cx| {
        ws.tasks_read(KeptTasks(tasks), cx);
        ws.session.saving = Saving::On;
        ws.ask_finds(None, cx);
        ws.open_room(
            0,
            RoomKey(1),
            kyubi_core::layout::OpenKind::Target,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    (workspace, cx)
}

/// The tasks as `state: done of steps, unclear, not sent`.
fn listed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let snap = cx.update(|_, cx| workspace.read(cx).tasks_snap());
    let line = |t: &super::tasks::TaskSnap| {
        format!(
            "{}: {} of {}, {} unclear, {} not sent",
            t.state, t.done, t.steps, t.unclear, t.not_sent
        )
    };
    snap.tasks.iter().map(line).collect()
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.read_with(cx, |ws, _| ws.status.as_deref().map(str::to_owned))
}

/// Asks about the rest of the first task.
fn go_on(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let task = cx.update(|_, cx| workspace.read(cx).tasks_snap()).tasks[0].id;
    cx.dispatch_action(actions::TryAgain { task: Some(task) });
    cx.run_until_parked();
}

fn items(window: Option<WindowFile>) -> Vec<Vec<Item>> {
    let tasks = window.map_or_else(Vec::new, |w| w.tasks.0);
    let of = |task: &TaskFile| task.steps.iter().map(|s| s.item).collect();
    tasks.iter().map(of).collect()
}

/// Has account 0 ban `people` in room 1.
fn ban(workspace: &Entity<Workspace>, people: std::ops::Range<u64>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let targets = people.map(|user| Target {
            room: RoomKey(1),
            user: UserKey(user),
            name: Some(format!("Person {user}")),
            id: None,
        });
        let wanted = Wanted {
            account: 0,
            act: Act::Ban,
            targets: targets.collect(),
            reason: "spam".to_owned(),
            answers: false,
            pattern: false,
            yes: true,
            choose: false,
            dry: false,
            delete: None,
            joined: None,
            typed: None,
        };
        ws.act_on_people(wanted, window, cx);
    });
    cx.run_until_parked();
}

/// A command on four people, end to end through the sealed file: a step is
/// in it as on its way without a quit or a wait; the quit ends the command
/// and knows of the request that went out just before it; the next start
/// lists the command as cut off and sends nothing; and agreeing to its
/// question sends what was left, with the reason that was given.
#[gpui::test]
fn a_command_that_a_quit_cut_off_is_asked_about_again(cx: &mut TestAppContext) {
    // The manager's writer answers from a tokio thread.
    cx.executor().allow_parking();
    let acct = AcctId::new_random();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let temp = Temp::new();
    let manager: Arc<Manager> = temp.manager(&runtime);
    let global = Arc::clone(&manager);
    cx.update(|cx| cx.set_global(AccountsGlobal(global)));

    let read = {
        let account = Named::new(acct, &[1]);
        let handle: Arc<dyn AccountHandle> = Arc::<Named>::clone(&account);
        let (workspace, cx) = workspace_of(cx, vec![handle]);
        workspace.update_in(cx, |ws, window, cx| {
            let nothing = ws.layout_read(Some(WindowsRead::None), window, cx);
            assert!(nothing.is_none());
        });
        ban(&workspace, 1..5, cx);
        if lock(&account.runs).is_empty() {
            cx.simulate_keystrokes("y");
            cx.run_until_parked();
        }
        let stored = || items(read_back(&runtime, &manager));
        wait_for(cx, || stored() == [[Item::Waiting; 4]]);
        lock(&account.runs)[0].stop.tell(0, Way::Out);
        wait_for(cx, || {
            stored() == [[Item::Out, Item::Waiting, Item::Waiting, Item::Waiting]]
        });
        let answers = lock(&account.runs)[0].answers.clone();
        answers.send((0, Answer::Done)).expect("somebody listens");
        lock(&account.runs)[0].stop.tell(1, Way::Out);
        wait_for(cx, || {
            stored() == [[Item::Done, Item::Out, Item::Waiting, Item::Waiting]]
        });
        // Nobody has read this report when the quit comes.
        lock(&account.runs)[0].stop.tell(2, Way::Out);
        let quit = workspace.update(cx, Workspace::save_at_quit);
        assert!(lock(&account.runs)[0].stop.asked(), "nothing more goes out");
        runtime.block_on(quit);
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
        runtime
            .block_on(manager.load_window_layouts())
            .expect("read")
    };

    let account = Named::new(acct, &[1]);
    let handle: Arc<dyn AccountHandle> = Arc::<Named>::clone(&account);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    workspace.update_in(cx, |ws, window, cx| {
        let _restored = ws.layout_read(Some(read), window, cx);
    });
    cx.run_until_parked();
    let cut = ["cut_off: 1 of 4, 2 unclear, 1 not sent"];
    assert_eq!(listed(&workspace, cx), cut);
    let missed = cx.update(|_, cx| workspace.read(cx).tasks_snap().missed);
    assert_eq!(missed, 1, "the button says so");
    assert!(lock(&account.runs).is_empty(), "nothing is sent by itself");

    go_on(&workspace, cx);
    assert_eq!(listed(&workspace, cx), cut, "it stays until that is agreed");
    assert!(lock(&account.runs).is_empty(), "nothing before the answer");
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    {
        let runs = lock(&account.runs);
        let batch = &runs.first().expect("agreed to").batch;
        let left = [2, 3, 4].map(|user| Pair {
            room: RoomKey(1),
            user: UserKey(user),
            agreed: None,
            own: None,
        });
        assert_eq!(batch.pairs, left);
        assert_eq!(batch.reason.as_ref().map(Reason::text), Some("spam"));
    }
    wait_for(cx, || {
        items(read_back(&runtime, &manager)) == [[Item::Waiting; 3]]
    });
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// An account that does not answer holds up nobody else's commands, its own
/// are in the file once it has; and a profile that is disconnected ends its
/// commands at once, whenever its accounts stop, with what went out.
#[gpui::test]
fn a_silent_account_holds_up_no_other(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let temp = Temp::new();
    let manager: Arc<Manager> = temp.manager(&runtime);
    let global = Arc::clone(&manager);
    cx.update(|cx| cx.set_global(AccountsGlobal(global)));
    let account = Named::new(AcctId::new_random(), &[1]);
    let silent = Arc::new(Named {
        silent: true,
        ..Named::plain(AcctId::new_random(), &[1])
    });
    let handles: Vec<Arc<dyn AccountHandle>> =
        vec![Arc::<Named>::clone(&account), Arc::<Named>::clone(&silent)];
    let (workspace, cx) = workspace_of(cx, handles);
    workspace.update_in(cx, |ws, window, cx| {
        let _nothing = ws.layout_read(Some(WindowsRead::None), window, cx);
        let rooms = [1, 2].map(|n| About::Room(Which::Room(RoomKey(n))));
        let leave = What::Rooms {
            act: room_commands::Act::Leave,
            reason: None,
        };
        ws.begin_task(Some(1), leave, rooms.into(), None, cx);
    });
    ban(&workspace, 1..4, cx);
    if lock(&account.runs).is_empty() {
        cx.simulate_keystrokes("y");
        cx.run_until_parked();
    }
    let stored = || items(read_back(&runtime, &manager));
    lock(&account.runs)[0].stop.tell(0, Way::Out);
    let own = [Item::Out, Item::Waiting, Item::Waiting].to_vec();
    wait_for(cx, || stored() == [own.clone()]);

    let asked = std::mem::take(&mut *lock(&silent.unanswered));
    for done in asked {
        let _sent = done.send(Names {
            rooms: [1, 2]
                .map(|n| Some(SavedId::new(format!("!r{n}:hs.test"))))
                .into(),
            ..Names::default()
        });
    }
    let others = [Item::Waiting; 2].to_vec();
    wait_for(cx, || stored() == [others.clone(), own.clone()]);

    lock(&account.runs)[0].stop.tell(1, Way::Out);
    let _handles = workspace.update(cx, Workspace::retire);
    assert!(lock(&account.runs)[0].stop.asked(), "nothing more goes out");
    let own = [Item::Unclear, Item::Unclear, Item::NotSent].to_vec();
    wait_for(cx, || stored() == [others.clone(), own.clone()]);
}

/// Two accounts of one window each number people and rooms their own way:
/// what one found is not taken for the other's.
#[gpui::test]
fn each_account_finds_its_own_people(cx: &mut TestAppContext) {
    let accts = [(); 2].map(|()| AcctId::new_random());
    let [first, second] = [0, 10].map(|ahead| {
        Arc::new(Named {
            ahead,
            ..Named::plain(accts[usize::from(ahead > 0)], &[1])
        })
    });
    let people = || [1, 2].map(|user| step(Item::Waiting, 1, Some(user))).into();
    let tasks = accts.map(|acct| task(acct, ActFile::Ban, people())).into();
    let handles: Vec<Arc<dyn AccountHandle>> = vec![first, second];
    let (workspace, cx) = started(cx, handles, tasks);
    let left = workspace.read_with(cx, |ws, _| {
        let ids = ws.tasks_snap().tasks.into_iter().map(|t| (t.account, t.id));
        let mut left: Vec<_> = ids.map(|(a, id)| (a, ws.people_left(id))).collect();
        left.sort();
        left
    });
    let pairs = |ahead: u64| [1, 2].map(|user| (RoomKey(1 + ahead), UserKey(user + ahead)));
    let expected = [(Some(1), pairs(0).to_vec()), (Some(2), pairs(10).to_vec())];
    assert_eq!(left, expected);
}

/// Rooms the account no longer has are not asked about, and say why, but for
/// those that were done; and while it has not said which it has, nothing is.
#[gpui::test]
fn a_room_that_is_gone_is_not_asked_about(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let account = Named::new(acct, &[1, 2]);
    *lock(&account.held) = Some(Vec::new());
    let mut steps: Vec<_> = (1..4).map(|n| step(Item::Waiting, n, None)).collect();
    steps.push(step(Item::Done, 4, None));
    let handle: Arc<dyn AccountHandle> = Arc::<Named>::clone(&account);
    let (workspace, cx) = started(cx, vec![handle], vec![task(acct, ActFile::Leave, steps)]);
    let cut = ["cut_off: 1 of 4, 0 unclear, 3 not sent"];
    assert_eq!(listed(&workspace, cx), cut);

    go_on(&workspace, cx);
    let said = status(&workspace, cx).expect("it says why");
    assert_eq!(said, "Refused: the account has not listed its rooms yet");

    let was = workspace.update(cx, |ws, _| {
        std::mem::replace(&mut ws.accounts[0].state, AccountState::Paused)
    });
    go_on(&workspace, cx);
    let said = status(&workspace, cx).expect("it says why");
    assert_eq!(said, "Refused: connect the account first, which is paused");
    workspace.update(cx, |ws, _| ws.accounts[0].state = was);

    let asked = lock(&account.held).take().expect("held");
    for asked in asked {
        account.find(asked);
    }
    cx.run_until_parked();
    let words = |at| {
        workspace.read_with(cx, |ws, _| {
            let id = ws.tasks_snap().tasks[0].id;
            ws.tasks.task(id).and_then(|task| task.step_words(at))
        })
    };
    assert_eq!(words(0).as_deref(), Some("Not sent"));
    let gone = "The account is not in this room any more";
    assert_eq!(words(2).as_deref(), Some(gone));
    assert_eq!(words(3).as_deref(), Some("Done"), "it was left as asked");
    let whys = workspace.read_with(cx, |ws, _| {
        let steps = ws.kept_tasks().0.remove(0).steps;
        steps.into_iter().filter_map(|step| step.why).count()
    });
    assert_eq!(whys, 0, "a later start looks again");
    go_on(&workspace, cx);
    assert!(lock(&account.left).is_empty(), "nothing before the answer");
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    assert_eq!(*lock(&account.left), [RoomKey(1), RoomKey(2)]);
}

/// A command none of whose rooms is left says so, and can be cleared.
#[gpui::test]
fn a_command_without_a_room_left_is_only_cleared(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let account = Named::new(acct, &[1]);
    let steps = (2..4).map(|user| step(Item::Out, 9, Some(user))).collect();
    let (workspace, cx) = started(cx, vec![account], vec![task(acct, ActFile::Ban, steps)]);
    go_on(&workspace, cx);
    let said = status(&workspace, cx).expect("it says why");
    assert_eq!(
        said,
        "Refused: the account is in none of the rooms that are left"
    );
    let kept =
        |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.kept_tasks().0.len());
    assert_eq!(kept(cx), 1, "it is written back");
    let task = cx.update(|_, cx| workspace.read(cx).tasks_snap()).tasks[0].id;
    cx.dispatch_action(actions::Clear { task: Some(task) });
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx), Vec::<String>::new());
    assert_eq!(kept(cx), 0);
}

/// Answers to requests to join are still answers after a start: whoever has
/// stopped asking by then is passed over, not invited.
#[gpui::test]
fn answers_to_requests_come_back_as_answers(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let account = Named::new(acct, &[1]);
    let steps = [1, 2].map(|n| step(Item::Waiting, 1, Some(n))).to_vec();
    let answers = TaskFile {
        answers: true,
        ..task(acct, ActFile::Invite, steps)
    };
    let handle: Arc<dyn AccountHandle> = Arc::<Named>::clone(&account);
    let (workspace, cx) = started(cx, vec![handle], vec![answers]);
    let kept = workspace.read_with(cx, |ws, _| ws.kept_tasks());
    assert!(kept.0[0].answers, "it is written back so");
    go_on(&workspace, cx);
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    let runs = lock(&account.runs);
    assert!(runs.first().expect("agreed to").batch.answers);
}

/// Only what had not ended is listed again, of accounts that are here and of
/// a form this build knows; and an account that is removed takes its
/// commands out of the file.
#[gpui::test]
fn only_the_commands_of_accounts_here_come_back(cx: &mut TestAppContext) {
    let [here, elsewhere] = [(); 2].map(|()| AcctId::new_random());
    let people = |item| vec![step(Item::Done, 1, Some(1)), step(item, 1, Some(2))];
    let tasks = vec![
        task(elsewhere, ActFile::Ban, people(Item::Waiting)),
        task(here, ActFile::Ban, people(Item::Done)),
        task(here, ActFile::Leave, people(Item::Waiting)),
        task(here, ActFile::Invite, vec![step(Item::Waiting, 1, Some(1))]),
        task(here, ActFile::SetLevel(50), people(Item::Waiting)),
    ];
    let account = Named::new(here, &[1]);
    let (workspace, cx) = started(cx, vec![account], tasks);
    assert_eq!(
        listed(&workspace, cx),
        ["cut_off: 1 of 2, 0 unclear, 1 not sent"]
    );
    let kept = workspace.read_with(cx, |ws, _| ws.kept_tasks());
    assert!(matches!(kept.0[0].act, ActFile::SetLevel(50)));
    assert_eq!(format!("{kept:?}"), "KeptTasks(1)", "nobody is named");

    workspace.update(cx, |ws, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    assert!(workspace.read_with(cx, |ws, _| ws.kept_tasks().is_empty()));
}

/// Settings and an act on one person are not kept, and a join by its address
/// is asked about without the account's rooms.
#[gpui::test]
fn a_join_comes_back_by_its_address(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let (workspace, cx) = started(cx, vec![Named::new(acct, &[1])], Vec::new());
    let link = |n: u8| Which::Link {
        href: format!("https://matrix.to/#/%23r{n}:hs.test"),
        address: format!("#r{n}:hs.test"),
    };
    let kept = workspace.update(cx, |ws, cx| {
        let settings = vec![
            About::Setting(RoomKey(1), "Topic".into()),
            About::Setting(RoomKey(1), "Name".into()),
        ];
        ws.begin_task(Some(0), What::Settings(RoomKey(1)), settings, None, cx);
        let join = What::Rooms {
            act: room_commands::Act::Join,
            reason: None,
        };
        let rooms = [1, 2].map(|n| About::Room(link(n))).into();
        ws.begin_task(Some(0), join, rooms, None, cx);
        ws.kept_tasks()
    });
    assert_eq!(kept.0.len(), 1);
    let json = serde_json::to_value(&kept).expect("written");
    let read: KeptTasks = serde_json::from_value(json).expect("read");
    assert!(read == kept, "as it was written");
    workspace.update(cx, |ws, cx| {
        ws.tasks.forget_account(0);
        ws.tasks_read(read, cx);
        assert!(!ws.tasks.waits_for_rooms());
    });
    go_on(&workspace, cx);
    let asks = workspace.read_with(cx, |ws, _| {
        ws.question_waits(ws.layout.focused_panel().raw())
    });
    assert!(asks, "its question is open");
}

/// Of a list with an entry this build does not know, the others are read.
#[test]
fn an_unknown_command_costs_no_other() {
    let acct = AcctId::new_random();
    let known = task(
        acct,
        ActFile::Join,
        vec![step(Item::Waiting, 1, None), step(Item::Out, 2, None)],
    );
    let known = serde_json::to_value(known).expect("written");
    let mut unknown = known.clone();
    unknown["act"] = "teleport".into();
    let read: KeptTasks =
        serde_json::from_value(serde_json::json!([unknown, 7, known])).expect("read");
    assert_eq!(read.0.len(), 1);
    let read: KeptTasks = serde_json::from_value(serde_json::json!({"a": 1})).expect("read");
    assert!(read.is_empty());
}
