// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching the member lists that the network map lacks
//! (`network_map/members.rs`, D1270).

use std::sync::PoisonError;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::member_lists::Coverage;
use kyubi_matrix::account::actor::AccountState;
use kyubi_matrix::account::network_members::{FetchMembers, Fetched, NotFetched};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::steer::Way;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};

use super::super::Workspace;
use super::super::network_map::actions::{
    CancelSyncMembers, FetchSelectedMembers, NodeKindArg, Open, SelectNode, SetAccountFilter,
    SyncMembers, Toggle,
};
use super::super::tasks::actions::{Cancel, TryAgain};
use super::network_map::{Log, map_snap, setup_two_accounts};

/// What an account was asked to fetch, and not since taken.
fn taken(log: &Log) -> Vec<FetchMembers> {
    let mut recorded = log.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut recorded.fetches)
}

/// The one fetch an account was asked for.
fn fetch_of(log: &Log) -> FetchMembers {
    let mut fetches = taken(log);
    assert_eq!(fetches.len(), 1);
    fetches.pop().expect("one")
}

fn answer(fetch: &FetchMembers, at: usize, list: Result<(), NotFetched>) {
    let room = fetch.rooms[at];
    fetch.done.send(Fetched { room, list }).expect("it listens");
}

/// How the newest task stands: `state: done of steps`.
fn stands(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let tasks = cx.update(|_, cx| ws.read(cx).tasks_snap());
    let task = tasks.tasks.iter().max_by_key(|task| task.id);
    task.map_or_else(String::new, |task| {
        format!("{}: {} of {}", task.state, task.done, task.steps)
    })
}

fn newest(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<u64> {
    let tasks = cx.update(|_, cx| ws.read(cx).tasks_snap());
    tasks.tasks.iter().map(|task| task.id).max()
}

fn named(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(String, Vec<String>)> {
    cx.update(|_, cx| ws.read(cx).tasks_named())
}

fn status(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let said = cx.update(|_, cx| ws.read(cx).status.as_ref().map(|s| s.text().to_string()));
    said.unwrap_or_default()
}

/// Gives the second account a room that the first is not in.
fn apart(logs: &[Log]) {
    let mut recorded = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
    let snapshot = recorded.snapshot.as_mut().expect("it has one");
    let mut own = snapshot.rooms[0].clone();
    own.room_key = RoomKey(202);
    own.shared_id = 202;
    own.name = "Foxes".to_owned();
    snapshot.rooms.push(own);
}

/// The task names the rooms. A room that both accounts are in is fetched
/// through one of them, and the smallest come first.
#[gpui::test]
fn each_missing_list_is_fetched_once_and_by_name(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    let before = map_snap(&ws, cx);
    assert_eq!(
        (before.members_synced_rooms, before.members_total_rooms),
        (1, 4)
    );

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(taken(&logs[1]).is_empty());
    let fetch = fetch_of(&logs[0]);
    assert_eq!(fetch.rooms, [RoomKey(101), RoomKey(11), RoomKey(102)]);
    assert!(fetch.turn.is_none(), "an account alone waits for nobody");
    let rooms = ["Tor Harness", "Security Audits", "Announcements"];
    let rooms = rooms.map(ToOwned::to_owned).to_vec();
    let title = "Fetch the member lists of 3 rooms".to_owned();
    assert_eq!(named(&ws, cx), [(title, rooms)]);

    // What is fetched shows on the map once the run is over.
    {
        let mut recorded = logs[0].lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = recorded.snapshot.as_mut().expect("it has one");
        for room in &mut snapshot.rooms {
            room.coverage = Coverage::Full;
        }
    }
    for at in 0..3 {
        answer(&fetch, at, Ok(()));
    }
    drop(fetch);
    cx.run_until_parked();
    assert_eq!(stands(&ws, cx), "done: 3 of 3");
    let after = map_snap(&ws, cx);
    assert_eq!(after.members_synced_rooms, 4);
    assert!(!after.syncing_members);

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(logs.iter().all(|log| taken(log).is_empty()));
    assert_eq!(
        status(&ws, cx),
        "The member lists of all rooms are here already"
    );
}

/// Once every list was fetched, those that changed since are fetched again.
#[gpui::test]
fn outdated_lists_wait_for_the_missing_ones(cx: &mut TestAppContext) {
    let (_ws, logs, cx) = setup_two_accounts(cx);
    {
        let mut recorded = logs[0].lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = recorded.snapshot.as_mut().expect("it has one");
        snapshot.rooms[0].coverage = Coverage::Outdated;
        snapshot.rooms[1].coverage = Coverage::Outdated;
        snapshot.rooms[2].coverage = Coverage::Full;
    }
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    let fetch = fetch_of(&logs[0]);
    assert_eq!(fetch.rooms, [RoomKey(102)]);
    {
        let mut recorded = logs[0].lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = recorded.snapshot.as_mut().expect("it has one");
        snapshot.rooms[3].coverage = Coverage::Full;
    }
    answer(&fetch, 0, Ok(()));
    drop(fetch);
    cx.run_until_parked();

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    let again = fetch_of(&logs[0]);
    assert_eq!(again.rooms, [RoomKey(11), RoomKey(10)]);
}

/// From the inspector, the selected room's list is fetched and no other.
#[gpui::test]
fn one_room_s_list_is_fetched_alone(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(FetchSelectedMembers);
    cx.run_until_parked();
    assert_eq!(status(&ws, cx), "Refused: select a room first");

    cx.dispatch_action(SelectNode {
        kind: NodeKindArg::Room,
        id: 102,
    });
    cx.dispatch_action(FetchSelectedMembers);
    cx.run_until_parked();
    let fetch = fetch_of(&logs[0]);
    assert_eq!(fetch.rooms, [RoomKey(102)]);
    assert!(taken(&logs[1]).is_empty());
    let (title, _) = named(&ws, cx).remove(0);
    assert_eq!(title, "Fetch the member list of Announcements");
}

/// A fetch is a task: it goes on when the map is closed and when another
/// profile is shown, and ends as the task does.
#[gpui::test]
fn a_fetch_goes_on_without_the_map(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    // Without the map there is nothing to say which lists.
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(logs.iter().all(|log| taken(log).is_empty()));

    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    let fetch = fetch_of(&logs[0]);
    answer(&fetch, 0, Ok(()));
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert!(cx.update(|_, cx| !ws.read(cx).network_map_is_open()));
    assert!(!fetch.stop.asked());

    ws.update_in(cx, Workspace::step_back);
    cx.run_until_parked();
    answer(&fetch, 1, Ok(()));
    cx.run_until_parked();
    assert!(!fetch.stop.asked());
    assert_eq!(stands(&ws, cx), "running: 2 of 3");

    ws.update_in(cx, Workspace::come_forward);
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members, "the map shows it again");
    answer(&fetch, 2, Ok(()));
    drop(fetch);
    cx.run_until_parked();
    assert_eq!(stands(&ws, cx), "done: 3 of 3");
}

/// The accounts ask one after another, each after a gap of its own (D11).
#[gpui::test]
fn two_accounts_take_turns(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    apart(&logs);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    let mut fetches = [fetch_of(&logs[0]), fetch_of(&logs[1])];
    assert_eq!(fetches[1].rooms, [RoomKey(202)]);
    let mut turns = fetches
        .each_mut()
        .map(|fetch| fetch.turn.take().expect("it waits"));

    let clock = cx.executor();
    clock.advance_clock(Duration::from_millis(u64::from(FAN_OUT_MIN_GAP_MS) - 1));
    cx.run_until_parked();
    assert!(turns.iter_mut().all(|turn| turn.try_recv().is_err()));
    let longest = Duration::from_millis(u64::from(FAN_OUT_MAX_GAP_MS) + 50);
    clock.advance_clock(longest);
    cx.run_until_parked();
    let came = turns.each_mut().map(|turn| turn.try_recv().is_ok());
    assert_ne!(came[0], came[1], "one goes first");
    let (first, second) = if came[0] { (0, 1) } else { (1, 0) };

    // However long the first takes, the other waits for its end, and then
    // for its own gap.
    clock.advance_clock(longest * 3);
    cx.run_until_parked();
    assert!(turns[second].try_recv().is_err());
    for at in 0..fetches[first].rooms.len() {
        answer(&fetches[first], at, Err(NotFetched::NoAnswer));
    }
    let (ended, _) = tokio::sync::mpsc::unbounded_channel();
    fetches[first].done = ended;
    cx.run_until_parked();
    assert!(turns[second].try_recv().is_err());
    clock.advance_clock(longest);
    cx.run_until_parked();
    assert_eq!(turns[second].try_recv(), Ok(()));
    for at in 0..fetches[second].rooms.len() {
        answer(&fetches[second], at, Ok(()));
    }
    drop(fetches);
    cx.run_until_parked();
    assert!(status(&ws, cx).ends_with("could not be fetched"));
    assert!(stands(&ws, cx).starts_with("missed"));
}

/// What was not fetched is fetched again from the task, and that alone.
#[gpui::test]
fn what_failed_is_fetched_again_from_tasks(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    let fetch = fetch_of(&logs[0]);
    answer(&fetch, 0, Ok(()));
    answer(&fetch, 1, Err(NotFetched::Failed));
    answer(&fetch, 2, Ok(()));
    drop(fetch);
    cx.run_until_parked();
    assert_eq!(status(&ws, cx), "1 member list could not be fetched");
    assert_eq!(stands(&ws, cx), "missed: 2 of 3");

    cx.dispatch_action(Toggle);
    let task = newest(&ws, cx);
    cx.dispatch_action(TryAgain { task });
    cx.run_until_parked();
    assert_eq!(fetch_of(&logs[0]).rooms, [RoomKey(11)]);
    assert_eq!(named(&ws, cx).len(), 1, "it takes the other's place");
}

/// The map's own cancel and the task's end the run, and a second fetch
/// doesn't start beside one.
#[gpui::test]
fn a_cancel_ends_the_fetch(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    for from_tasks in [false, true] {
        cx.dispatch_action(SyncMembers);
        cx.run_until_parked();
        let fetch = fetch_of(&logs[0]);
        // The first room's request is out when the cancel comes.
        fetch.stop.tell(0, Way::Out);
        cx.dispatch_action(SyncMembers);
        cx.run_until_parked();
        assert!(taken(&logs[0]).is_empty());
        if from_tasks {
            let task = newest(&ws, cx);
            cx.dispatch_action(Cancel { task });
        } else {
            cx.dispatch_action(CancelSyncMembers);
        }
        cx.run_until_parked();
        assert!(fetch.stop.asked());
        for at in 0..3 {
            answer(&fetch, at, Err(NotFetched::Stopped));
        }
        drop(fetch);
        cx.run_until_parked();
        assert_eq!(stands(&ws, cx), "cancelled: 0 of 3");
        assert!(!map_snap(&ws, cx).syncing_members);
    }
}

/// An account that is paused or signed out is not asked, and one that is
/// removed ends the run.
#[gpui::test]
fn accounts_that_do_not_run_are_not_asked(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    apart(&logs);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    for state in [
        AccountState::SoftLoggedOut,
        AccountState::SignedOut,
        AccountState::Unsupported,
        AccountState::Paused,
    ] {
        ws.update(cx, |ws, _| {
            for account in &mut ws.accounts {
                account.state = state;
            }
        });
        cx.dispatch_action(SyncMembers);
        cx.run_until_parked();
        assert!(logs.iter().all(|log| taken(log).is_empty()), "{state:?}");
        assert!(status(&ws, cx).starts_with("Refused"));
    }

    // A room of both goes through the one that runs.
    ws.update(cx, |ws, _| ws.accounts[1].state = AccountState::Syncing);
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(taken(&logs[0]).is_empty());
    let fetch = fetch_of(&logs[1]);
    assert_eq!(fetch.rooms, [RoomKey(201), RoomKey(202)]);

    ws.update(cx, |ws, cx| ws.empty_slot(1, cx));
    cx.run_until_parked();
    assert!(fetch.stop.asked());
}

/// With one account shown, its rooms alone are fetched, through it.
#[gpui::test]
fn the_account_filter_holds_for_a_fetch(cx: &mut TestAppContext) {
    let (_ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(taken(&logs[0]).is_empty());
    assert_eq!(fetch_of(&logs[1]).rooms, [RoomKey(201)]);
}
