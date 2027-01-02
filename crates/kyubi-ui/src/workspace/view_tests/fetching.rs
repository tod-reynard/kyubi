// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the fetching of old messages among the tasks
//! (`tasks/fetching.rs`, D683), with a fake account that says how it stands
//! when the test has it do so: what is listed and said, what a pause and a
//! cancel ask of the account, and what is left when it stops. How the account
//! fetches is `kyubi-matrix`'s to test.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::history::{HistoryCommand, HistoryNow, HistoryStands, RoomHistory};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::store::{AccountInfo, Settings};

use super::super::Workspace;
use super::super::tasks::TaskSnap;
use super::navigator::settings;
use super::{click, workspace_of};
use crate::settings::SettingsGlobal;

/// 2025-03-14 12:00 UTC, which is the same day in most zones.
const MARCH: u64 = 1_741_953_600_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

type Sent = Arc<Mutex<Vec<HistoryCommand>>>;
/// How often the account was told to read its settings again.
type Read = Arc<AtomicUsize>;

fn lock(sent: &Sent) -> MutexGuard<'_, Vec<HistoryCommand>> {
    sent.lock().expect("nobody panicked")
}

/// An account that notes what is asked of its fetching.
struct Fetches {
    acct: AcctId,
    sent: Sent,
    read: Read,
}

impl AccountHandle for Fetches {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::History(command) => lock(&self.sent).push(command),
            Command::RefreshRoomSettings => {
                self.read.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    acct: AcctId,
    sent: Sent,
    read: Read,
    /// Another account of the same profile, and what it was asked.
    other: (AcctId, Sent),
    /// How many cancels the account says that it has heard of.
    cancels: u32,
    cx: &'a mut VisualTestContext,
}

impl<'a> Shown<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        Self::with(cx, |_settings| {})
    }

    /// With the settings as `change` leaves them.
    fn with(cx: &'a mut TestAppContext, change: impl FnOnce(&mut Settings)) -> Self {
        let accts = [AcctId::new_random(), AcctId::new_random()];
        let dir = std::env::temp_dir().join(format!("kyubi-fetching-{}", accts[0]));
        std::fs::create_dir_all(&dir).expect("a directory");
        std::fs::write(dir.join("settings.jsonc"), "{}").expect("the settings file");
        let mut store = settings(&dir);
        for acct in accts {
            let info = AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            };
            store.set_account(&acct.to_string(), info);
        }
        change(&mut store);
        cx.update(|cx| cx.set_global(SettingsGlobal(store)));
        let read = [Read::default(), Read::default()];
        let sent = [Sent::default(), Sent::default()];
        let handles = [0, 1].map(|at| {
            Arc::new(Fetches {
                acct: accts[at],
                sent: Arc::clone(&sent[at]),
                read: Arc::clone(&read[at]),
            }) as Arc<dyn AccountHandle>
        });
        let (workspace, cx) = workspace_of(cx, handles.into());
        let [own, other] = sent;
        let [read, _] = read;
        Self {
            workspace,
            acct: accts[0],
            sent: own,
            read,
            other: (accts[1], other),
            cancels: 0,
            cx,
        }
    }

    /// The account says where its fetching stands.
    fn says(&mut self, stands: HistoryStands, rooms: &[(u64, RoomHistory)]) {
        self.account_says(0, stands, rooms);
    }

    fn account_says(&mut self, at: usize, stands: HistoryStands, rooms: &[(u64, RoomHistory)]) {
        let rooms = rooms.iter().map(|(room, how)| (RoomKey(*room), *how));
        let now = HistoryNow {
            stands,
            rooms: rooms.collect(),
            cancels: self.cancels,
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(at, AccountEvent::History(now), cx);
        });
        self.cx.run_until_parked();
    }

    fn wait(&mut self, seconds: u64) {
        self.cx
            .executor()
            .advance_clock(Duration::from_secs(seconds));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn tasks(&mut self) -> Vec<TaskSnap> {
        self.workspace
            .read_with(self.cx, |ws, _| ws.tasks_snap().tasks)
    }

    /// The listed tasks, as `state: done of steps`.
    fn listed(&mut self) -> Vec<String> {
        let line = |task: TaskSnap| {
            assert_eq!(task.kind, "fetch");
            format!("{}: {} of {}", task.state, task.done, task.steps)
        };
        self.tasks().into_iter().map(line).collect()
    }

    /// What the one task's line says, its title first.
    fn line(&mut self) -> (String, String) {
        let id = self.tasks()[0].id;
        self.workspace.read_with(self.cx, |ws, _| {
            let task = ws.tasks.task(id).expect("it is listed");
            (ws.task_title(task), ws.task_words(task))
        })
    }

    /// What the lines of its rooms say.
    fn rooms(&mut self) -> Vec<String> {
        let id = self.tasks()[0].id;
        self.workspace.read_with(self.cx, |ws, _| {
            let task = ws.tasks.task(id).expect("it is listed");
            (0..).map_while(|at| task.step_words(at)).collect()
        })
    }

    fn asked(&self) -> Vec<HistoryCommand> {
        std::mem::take(&mut *lock(&self.sent))
    }

    fn other_asked(&self) -> Vec<HistoryCommand> {
        std::mem::take(&mut *lock(&self.other.1))
    }

    /// What the status line says.
    fn status(&mut self) -> String {
        let said = self
            .workspace
            .read_with(self.cx, |ws, _| ws.status.as_ref().map(ToString::to_string));
        said.expect("the status line says something")
    }

    /// The account's own setting of how far back to fetch.
    fn setting(&mut self) -> Option<serde_json::Value> {
        self.setting_of(self.acct)
    }

    fn setting_of(&mut self, acct: AcctId) -> Option<serde_json::Value> {
        let acct = acct.to_string();
        self.cx.update(|_, cx| {
            let settings = &cx.global::<SettingsGlobal>().0;
            let values = settings.account_values(&acct, &["messages.search.history".to_owned()]);
            values.into_iter().next().flatten()
        })
    }
}

/// The task comes once the fetching has gone on for five seconds, says how
/// far each room is and why one is given up, takes rooms that come later,
/// and is gone soon after the last room is done.
#[gpui::test]
fn rooms_are_fetched_step_by_step(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(HistoryStands::Unasked, &[]);
    w.says(HistoryStands::Fetches, &[]);
    w.wait(10);
    assert_eq!(w.listed(), [""; 0], "nothing is to be fetched");

    let since = RoomHistory::Since;
    let rooms = [(1, since(MARCH)), (2, since(MARCH)), (3, since(MARCH))];
    w.says(HistoryStands::Fetches, &rooms);
    assert_eq!(w.listed(), [""; 0], "not at once");
    w.wait(6);
    assert_eq!(w.listed(), ["running: 0 of 3"]);
    assert_eq!(w.tasks()[0].offers, ["pause", "cancel"]);

    w.says(
        HistoryStands::Fetches,
        &[
            (1, since(MARCH - DAY)),
            (2, RoomHistory::Refused),
            (3, RoomHistory::Ended),
            (4, since(MARCH)),
            (5, RoomHistory::Done),
        ],
    );
    assert_eq!(w.listed(), ["running: 2 of 4"]);
    assert_eq!(
        w.rooms(),
        [
            "Fetched back to 2025-03-13",
            "The homeserver refuses it",
            "The homeserver gives no more",
            "Fetched back to 2025-03-14",
        ]
    );
    let (title, words) = w.line();
    assert_eq!(title, "Fetch old messages of 4 rooms");
    assert_eq!(words, "2 of 4 done");

    // What a room that is finished says later begins it no second time.
    let late = [(2, since(MARCH)), (1, RoomHistory::Done)];
    w.says(HistoryStands::Fetches, &late);
    assert_eq!(w.listed(), ["running: 3 of 4"]);
    w.says(HistoryStands::Done, &[(4, RoomHistory::Done)]);
    assert_eq!(w.listed(), ["done: 4 of 4"]);
    w.wait(2);
    assert_eq!(w.listed(), [""; 0], "it leaves by itself");
    assert!(w.workspace.read_with(w.cx, |ws, _| ws.status.is_none()));
}

/// One room is named, and its line says how far back it is.
#[gpui::test]
fn one_room_is_named(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(HistoryStands::Fetches, &[(1, RoomHistory::Since(MARCH))]);
    w.wait(6);
    let (title, words) = w.line();
    assert_eq!(title, "Fetch old messages of general");
    assert_eq!(words, "Fetched back to 2025-03-14");
}

/// A pause and going on reach the account, and hold against what it said
/// before it heard of them. A pause of an earlier run is taken over, and
/// what else holds the fetching up is said.
#[gpui::test]
fn it_is_paused_and_goes_on(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let rooms = [1, 2].map(|room| (room, RoomHistory::Since(MARCH)));
    w.says(HistoryStands::Paused, &rooms);
    w.wait(6);
    assert_eq!(w.listed(), ["paused: 0 of 2"]);
    assert_eq!(w.asked(), [], "nothing is asked of it for that");

    w.keys("secondary-shift-b j p");
    assert_eq!(w.listed(), ["running: 0 of 2"]);
    assert_eq!(w.asked(), [HistoryCommand::GoOn]);
    w.says(
        HistoryStands::Paused,
        &[(1, RoomHistory::Since(MARCH - DAY))],
    );
    assert_eq!(w.listed(), ["running: 0 of 2"], "it had not heard yet");
    w.says(HistoryStands::Offline, &[]);
    assert_eq!(w.line().1, "Waits for the connection. 0 of 2 done");
    w.says(HistoryStands::Full, &[]);
    assert_eq!(
        w.line().1,
        "The space for old messages is used up. 0 of 2 done"
    );
    w.says(HistoryStands::Fetches, &[]);
    assert_eq!(w.line().1, "0 of 2 done");

    let id = w.tasks()[0].id;
    click(w.cx, &format!(".task.{id}.pause"));
    assert_eq!(w.listed(), ["paused: 0 of 2"], "at once");
    assert_eq!(w.asked(), [HistoryCommand::Pause]);
    w.says(HistoryStands::Fetches, &[(1, RoomHistory::Since(MARCH))]);
    assert_eq!(w.listed(), ["paused: 0 of 2"], "it had not heard yet");
    w.says(HistoryStands::Paused, &[]);
    w.says(HistoryStands::Fetches, &[]);
    assert_eq!(w.listed(), ["running: 0 of 2"], "it goes by the account");
}

/// A cancel is told to the account and written to its settings, and what
/// the account said before it heard of it begins nothing again. A later
/// choice does.
#[gpui::test]
fn a_cancel_keeps_what_arrives_only(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let rooms = [1, 2].map(|room| (room, RoomHistory::Since(MARCH)));
    w.says(HistoryStands::Fetches, &rooms);
    w.wait(8);
    w.keys("secondary-shift-b j");
    let read = w.read.load(Ordering::Relaxed);
    w.keys("x");
    assert_eq!(w.listed(), [""; 0]);
    assert_eq!(
        w.read.load(Ordering::Relaxed),
        read + 1,
        "it reads the setting"
    );
    assert_eq!(w.asked(), [HistoryCommand::Cancel]);
    assert_eq!(w.setting(), Some("arriving".into()));
    let said = w.status();
    assert!(said.contains("what was fetched stays"), "{said}");

    let late = [(1, RoomHistory::Since(MARCH - DAY))];
    w.says(HistoryStands::Fetches, &late);
    w.wait(8);
    assert_eq!(w.listed(), [""; 0], "it had not heard yet");
    let done = [1, 2].map(|room| (room, RoomHistory::Done));
    w.says(HistoryStands::Done, &done);
    w.says(HistoryStands::Fetches, &late);
    w.wait(8);
    assert_eq!(w.listed(), [""; 0], "nor after it was done by itself");
    // Chosen anew before it said anything of the cancel.
    w.cancels = 1;
    w.says(HistoryStands::Fetches, &late);
    w.wait(6);
    assert_eq!(w.listed(), ["running: 0 of 1"], "chosen anew");

    // The next actor counts from the start.
    w.workspace.update(w.cx, |ws, cx| ws.actor_gone(0, cx));
    w.cancels = 0;
    w.says(HistoryStands::Fetches, &late);
    w.wait(6);
    assert_eq!(w.listed(), ["running: 0 of 1"], "of another actor");
}

/// Where something holds the setting, a cancel writes nothing and says so. The
/// account holds to it by itself, and what it has not fetched begins no task.
#[gpui::test]
fn a_cancel_is_said_where_the_setting_is_held(cx: &mut TestAppContext) {
    let mut w = Shown::with(cx, |settings| {
        let held = settings.set_command_line("messages.search.history", "everything".into());
        held.expect("the command line may set it");
    });
    let rooms = [1, 2].map(|room| (room, RoomHistory::Since(MARCH)));
    w.says(HistoryStands::Fetches, &rooms);
    w.wait(6);
    w.keys("secondary-shift-b j x");
    assert_eq!(w.asked(), [HistoryCommand::Cancel]);
    assert_eq!(w.setting(), Some("everything".into()));
    let said = w.status();
    assert!(said.contains("the command line holds it"), "{said}");
    w.cancels = 1;
    w.says(HistoryStands::Done, &rooms);
    w.wait(8);
    assert_eq!(w.listed(), [""; 0]);
}

/// What the user does to a task reaches its own account alone, and "Pause all"
/// and "Go on with all" reach each of them once.
#[gpui::test]
fn each_account_is_asked_for_its_own(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let rooms = [(1, RoomHistory::Since(MARCH))];
    w.says(HistoryStands::Fetches, &rooms);
    w.account_says(1, HistoryStands::Fetches, &rooms);
    w.wait(8);
    assert_eq!(w.listed(), ["running: 0 of 1", "running: 0 of 1"]);
    w.keys("secondary-shift-b shift-p");
    assert_eq!(w.listed(), ["paused: 0 of 1", "paused: 0 of 1"]);
    assert_eq!(w.asked(), [HistoryCommand::Pause]);
    assert_eq!(w.other_asked(), [HistoryCommand::Pause]);
    w.keys("shift-p");
    assert_eq!(w.asked(), [HistoryCommand::GoOn]);
    assert_eq!(w.other_asked(), [HistoryCommand::GoOn]);

    let second = w.workspace.read_with(w.cx, |ws, _| ws.fetching_task(1));
    let second = second.expect("it is listed");
    click(w.cx, &format!(".task.{second}.pause"));
    assert_eq!(w.other_asked(), [HistoryCommand::Pause]);
    click(w.cx, &format!(".task.{second}.cancel"));
    assert_eq!(w.other_asked(), [HistoryCommand::Cancel]);
    assert_eq!(w.asked(), [], "not of the first");
    assert_eq!(w.listed(), ["running: 0 of 1"]);
    assert_eq!(w.setting_of(w.other.0), Some("arriving".into()));
    assert_ne!(w.setting(), Some("arriving".into()));
}

/// A finished room that has more to fetch again is not begun again in the same
/// task, but in the next, which begins when that one is over, paused where the
/// user has just paused.
#[gpui::test]
fn a_finished_room_comes_again_in_the_next_task(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let since = RoomHistory::Since(MARCH);
    w.says(HistoryStands::Fetches, &[(1, since), (2, since)]);
    w.wait(6);
    w.says(HistoryStands::Fetches, &[(1, RoomHistory::Done)]);
    w.says(HistoryStands::Fetches, &[(1, since)]);
    assert_eq!(w.listed(), ["running: 1 of 2"]);
    w.keys("secondary-shift-b j p");
    w.says(HistoryStands::Fetches, &[(2, RoomHistory::Done)]);
    w.wait(6);
    assert_eq!(w.listed(), ["paused: 0 of 1"], "the pause holds");
    assert_eq!(w.line().0, "Fetch old messages of general");
    w.says(HistoryStands::Paused, &[]);
    w.says(HistoryStands::Fetches, &[(1, RoomHistory::Done)]);
    w.wait(6);
    assert_eq!(w.listed(), [""; 0], "then nothing is left");
}

/// With its account the task leaves the list, paused or not, and nothing is
/// said. It keeps no account from resting, and nothing waits for it.
#[gpui::test]
fn it_leaves_with_its_account(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let rooms = [1, 2].map(|room| (room, RoomHistory::Since(MARCH)));
    for stands in [HistoryStands::Fetches, HistoryStands::Paused] {
        w.says(stands, &rooms);
        w.wait(6);
        assert_eq!(w.listed().len(), 1);
        w.workspace.update(w.cx, |ws, cx| {
            assert!(!ws.tasks.go_on_at(0));
            assert_eq!(ws.tasks.held(), 0);
            let task = ws.fetching_task(0).expect("it is found");
            ws.select_task_row(task, None, cx);
            assert!(ws.status.is_none(), "it can be selected");
            ws.actor_gone(0, cx);
            assert_eq!(ws.fetching_task(0), None);
            assert!(ws.status.is_none());
            assert_eq!(ws.tasks.said, "", "nor is anything read out");
        });
        assert_eq!(w.listed(), [""; 0]);
    }
}
