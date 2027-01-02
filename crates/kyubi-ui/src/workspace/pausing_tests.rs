// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of accounts that rest (`pausing.rs`, D594 and D595): what
//! counts as turning to an account, what holds a pause back, when an unused
//! account pauses, and what the window shows of one that rests. No test
//! has an account manager, so each asks what the manager was asked for;
//! what it then does is tested in `kyubi-matrix` (`tests/pausing.rs`).

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use serde_json::json;

use super::account_page::actions as account;
use super::account_page_tests::{Sent, keeping, run, shows, status, take};
use super::pausing::Draw;
use super::reroute::For;
use super::view_tests::navigator::settings;
use super::view_tests::workspace_of;
use super::{SettingsOf, Workspace};
use crate::text_edit::Whose;

/// Two accounts, each in room 1, in state `state`, whose settings are these.
fn two<'a>(
    cx: &'a mut TestAppContext,
    state: AccountState,
    set: &[(&str, serde_json::Value)],
) -> (Entity<Workspace>, [Sent; 2], &'a mut VisualTestContext) {
    let (a, a_sent) = keeping(AcctId::new_random());
    let (b, b_sent) = keeping(AcctId::new_random());
    let dir = std::env::temp_dir().join(format!("kyubi-pausing-{}", AcctId::new_random()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let set: serde_json::Map<_, _> = set
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    let text = serde_json::Value::Object(set).to_string();
    std::fs::write(dir.join("settings.jsonc"), text).expect("the settings file");
    let mut store = settings(&dir);
    for handle in [&a, &b] {
        store.set_account(
            &handle.acct().to_string(),
            kyubi_settings::store::AccountInfo {
                profile: "default".to_owned(),
                network: kyubi_core::egress::NetworkPolicy::Direct,
            },
        );
    }
    cx.update(|cx| cx.set_global(crate::settings::SettingsGlobal(store)));
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    cx.update(|window, _| window.activate_window());
    workspace.update(cx, |ws, _| {
        for account in &mut ws.accounts {
            account.state = state;
        }
    });
    cx.run_until_parked();
    asked(&workspace, cx);
    (workspace, [a_sent, b_sent], cx)
}

/// Takes what the account manager was asked for.
fn asked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(usize, For)> {
    workspace.update(cx, |ws, _| std::mem::take(&mut ws.rests.asked))
}

fn open(workspace: &Entity<Workspace>, account: usize, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(account, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

/// Answers the one count that was asked for.
fn answer_count(sent: &Sent, waiting: usize, cx: &mut VisualTestContext) {
    let mut asked = take(sent, |command| match command {
        Command::CountWaiting { done } => Ok(done),
        other => Err(Box::new(other)),
    });
    assert_eq!(asked.len(), 1, "it is asked once");
    let _heard = asked.remove(0).send(waiting);
    cx.run_until_parked();
}

const ON_DEMAND: (&str, &str) = ("accounts.connection.start_mode", "on-demand");

/// D595: a panel opened, a focus moved into one, and the account chosen are
/// the user turning to it. A panel that gets the focus because another was
/// closed, and one that a notification opens, are not.
#[gpui::test]
fn only_the_users_own_turn_connects(cx: &mut TestAppContext) {
    let set = [(ON_DEMAND.0, json!(ON_DEMAND.1))];
    let (workspace, _, cx) = two(cx, AccountState::Paused, &set);

    open(&workspace, 0, cx);
    assert_eq!(asked(&workspace, cx), [(0, For::TurnedTo)], "opened");

    // Beside it, one of the other account.
    workspace.update_in(cx, |ws, window, cx| {
        let room = RoomKey(1);
        ws.open_room(
            1,
            room,
            OpenKind::Beside(Axis::Horizontal, Side::After),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), [(1, For::TurnedTo)], "opened beside");

    run(cx, crate::actions::FocusLeft);
    assert_eq!(asked(&workspace, cx), [(0, For::TurnedTo)], "moved to");

    run(cx, crate::actions::Close);
    let focused = workspace.update(cx, |ws, _| ws.panel_account(ws.layout.focused_panel()));
    assert_eq!(focused, Some(1), "the focus fell to the other");
    assert_eq!(asked(&workspace, cx), [], "which nobody turned to");

    let browse = crate::accounts::navigator::BrowseAccount { account: 2 };
    run(cx, browse);
    assert_eq!(asked(&workspace, cx), [(1, For::TurnedTo)], "chosen");

    workspace.update_in(cx, |ws, window, cx| {
        ws.for_a_notification(|ws| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), [], "a notification");
}

/// D594, D595: one the user paused, and one whose mode is `paused`, wait
/// for "Connect". Where the mode is `auto` nothing rests by itself, and an
/// account that did not is not connected again.
#[gpui::test]
fn an_account_paused_by_hand_waits_for_its_button(cx: &mut TestAppContext) {
    let set = [(ON_DEMAND.0, json!(ON_DEMAND.1))];
    let (workspace, _, cx) = two(cx, AccountState::Paused, &set);
    workspace.update(cx, |ws, _| ws.rests.listed(0, false, false));
    open(&workspace, 0, cx);
    assert_eq!(asked(&workspace, cx), [], "paused by hand");
    assert!(shows(cx, ".paused.connect"), "its panel has the way out");
    run(cx, account::Resume { account: Some(1) });
    assert_eq!(asked(&workspace, cx), [(0, For::Connect)]);

    workspace.update(cx, |ws, _| {
        ws.rests.listed(0, true, false);
        ws.accounts[0].state = AccountState::Syncing;
    });
    cx.run_until_parked();
    run(cx, account::Resume { account: Some(1) });
    assert_eq!(asked(&workspace, cx), []);
    let said = status(&workspace, cx).expect("it says so");
    assert!(said.contains("not paused"), "{said}");
    assert!(!shows(cx, ".paused.connect"), "it does not rest");
}

/// D594: a pause says first what waits to be sent, and the second one goes
/// ahead. Without anything there is no question.
#[gpui::test]
fn a_pause_says_what_waits_to_be_sent(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = two(cx, AccountState::Syncing, &[]);
    let pause = || account::Pause { account: Some(1) };
    run(cx, pause());
    answer_count(&a, 2, cx);
    assert_eq!(asked(&workspace, cx), []);
    let said = status(&workspace, cx).expect("it says so");
    assert!(said.contains("2 messages"), "{said}");
    run(cx, pause());
    assert_eq!(asked(&workspace, cx), [(0, For::Pause)], "asked again");

    // Later that is no second time.
    run(cx, pause());
    answer_count(&a, 1, cx);
    cx.executor().advance_clock(Duration::from_secs(31));
    run(cx, pause());
    answer_count(&a, 0, cx);
    assert_eq!(asked(&workspace, cx), [(0, For::Pause)], "nothing waits");

    // An account that says nothing does not hold it back for ever.
    run(cx, pause());
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), [(0, For::Pause)], "no answer");

    workspace.update(cx, |ws, _| ws.rests.listed(0, false, false));
    run(cx, pause());
    assert_eq!(asked(&workspace, cx), [], "it is paused already");
}

/// D595: an `on-demand` account pauses some time after its panel lost the
/// focus, not before, and not while it has it or still sends something.
#[gpui::test]
fn an_unused_account_pauses_by_itself(cx: &mut TestAppContext) {
    let set = [
        (ON_DEMAND.0, json!(ON_DEMAND.1)),
        ("accounts.connection.idle_pause_minutes", json!(8)),
    ];
    let minutes = |n: u64| Duration::from_secs(60 * n);
    let (workspace, [a, b], cx) = two(cx, AccountState::Syncing, &set);
    open(&workspace, 1, cx);
    open(&workspace, 0, cx);
    cx.executor().advance_clock(minutes(5));
    open(&workspace, 1, cx);
    cx.executor().advance_clock(minutes(7));
    cx.run_until_parked();
    assert!(a.lock().unwrap().iter().all(|c| !is_count(c)), "not yet");

    // A quarter more at most: 10 minutes after the focus went.
    wait_for_count(&a, 3, cx);
    answer_count(&a, 1, cx);
    assert_eq!(asked(&workspace, cx), [], "a message waits");
    wait_for_count(&a, 2, cx);
    let unanswered = take(&a, Ok::<_, Box<Command>>);
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), [], "it did not say");
    drop(unanswered);
    wait_for_count(&a, 2, cx);
    answer_count(&a, 0, cx);
    assert_eq!(asked(&workspace, cx), [(0, For::PauseUnused)]);
    assert!(b.lock().unwrap().iter().all(|c| !is_count(c)), "it is used");

    // The user goes to another application: the time of the other runs.
    cx.deactivate_window();
    wait_for_count(&b, 11, cx);
    answer_count(&b, 0, cx);
    assert!(asked(&workspace, cx).contains(&(1, For::PauseUnused)));
}

/// Lets the time pass until account `sent` is asked what waits, for at most
/// so many minutes, their last second included.
fn wait_for_count(sent: &Sent, minutes: u64, cx: &mut VisualTestContext) {
    for _ in 0..=minutes * 60 {
        if sent.lock().unwrap().iter().any(is_count) {
            return;
        }
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    panic!("nobody asks what waits");
}

fn is_count(command: &Command) -> bool {
    matches!(command, Command::CountWaiting { .. })
}

/// The account's page says why it rests and offers what fits.
#[gpui::test]
fn the_page_says_why_an_account_rests(cx: &mut TestAppContext) {
    let set = [(ON_DEMAND.0, json!(ON_DEMAND.1))];
    let (workspace, _, cx) = two(cx, AccountState::Paused, &set);
    let words = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| ws.rest_words(0, cx))
    };
    run(cx, account::Edit { account: Some(1) });
    assert!(shows(cx, ".account.resume") && !shows(cx, ".account.pause"));
    let on_demand = words(&workspace, cx).expect("it rests");
    assert!(on_demand.contains("open or select"), "{on_demand}");
    workspace.update(cx, |ws, _| ws.rests.listed(0, false, false));
    let by_hand = words(&workspace, cx).expect("it rests");
    assert!(by_hand.starts_with("You paused"), "{by_hand}");

    workspace.update(cx, |ws, cx| {
        ws.rests.listed(0, true, false);
        ws.accounts[0].state = AccountState::Syncing;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(shows(cx, ".account.pause") && !shows(cx, ".account.resume"));
    assert_eq!(words(&workspace, cx), None);
}

/// The rooms of an account that rests are not known after a start, which is
/// not the same as having none (D597).
#[gpui::test]
fn the_navigator_of_an_account_that_rests_offers_to_connect_it(cx: &mut TestAppContext) {
    let (workspace, _, cx) = two(cx, AccountState::Paused, &[]);
    assert!(shows(cx, ".connect") && !shows(cx, ".first_room"));
    workspace.update(cx, |ws, cx| {
        // It has no display name yet, and its picture is no number.
        ws.accounts[0].own_profile = None;
        ws.accounts[0].user_id = Some("@night-owl:example.org".to_owned());
        assert_eq!(ws.account_initials(0), "NO");
        ws.accounts[0].state = AccountState::Syncing;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!shows(cx, ".connect"));
}

/// The time of an unused account is over at once when the computer wakes.
/// It waits a random time more, whatever asks in between, such as the end of
/// its connection, which comes with the waking (D107).
#[gpui::test]
fn after_a_sleep_an_account_waits_a_time_of_its_own(cx: &mut TestAppContext) {
    let set = [
        (ON_DEMAND.0, json!(ON_DEMAND.1)),
        ("accounts.connection.idle_pause_minutes", json!(8)),
    ];
    let (workspace, [a, _], cx) = two(cx, AccountState::Syncing, &set);
    open(&workspace, 0, cx);
    open(&workspace, 1, cx);
    let counts = |a: &Sent| a.lock().unwrap().iter().filter(|c| is_count(c)).count();
    assert_eq!(counts(&a), 0);
    // The system's draw can be no wait at all, once in 5,001.
    workspace.update(cx, |ws, _| ws.rests.draw = Draw(|| Ok(3_000)));
    crate::waking::sleep_through(cx, Duration::from_secs(3600));
    workspace.update(cx, |ws, cx| {
        ws.look_at_uses(cx);
        ws.look_whether_unused(0, cx);
    });
    cx.run_until_parked();
    for _ in 0..29 {
        assert_eq!(counts(&a), 0, "not at the moment it wakes");
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    assert_eq!(counts(&a), 0, "not before the time that was drawn");
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(counts(&a), 1, "at that time");
}

/// How the last recovery went is no work under way: only one that runs
/// keeps an unused account connected.
#[gpui::test]
fn a_recovery_that_ended_holds_no_pause_back(cx: &mut TestAppContext) {
    let set = [
        (ON_DEMAND.0, json!(ON_DEMAND.1)),
        ("accounts.connection.idle_pause_minutes", json!(8)),
    ];
    let (workspace, [a, _], cx) = two(cx, AccountState::Syncing, &set);
    workspace.update(cx, |ws, _| ws.recoveries.insert(0, "recovering"));
    open(&workspace, 0, cx);
    open(&workspace, 1, cx);
    for _ in 0..12 * 60 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert!(a.lock().unwrap().iter().all(|c| !is_count(c)), "it runs");
    workspace.update(cx, |ws, _| ws.recoveries.insert(0, "failed"));
    wait_for_count(&a, 2, cx);
}

/// A command that has something left to do, be it paused, keeps its account
/// connected: a pause of the account would cut it off (D682). The user's own
/// pause says so first.
#[gpui::test]
fn a_background_task_holds_a_pause_back(cx: &mut TestAppContext) {
    use kyubi_core::tasks::Item;

    use super::room_commands::{Act, Which};
    use super::tasks::{About, What, actions::TogglePause};

    let set = [
        (ON_DEMAND.0, json!(ON_DEMAND.1)),
        ("accounts.connection.idle_pause_minutes", json!(8)),
    ];
    let (workspace, [a, _], cx) = two(cx, AccountState::Syncing, &set);
    open(&workspace, 0, cx);
    open(&workspace, 1, cx);
    let task = workspace.update(cx, |ws, cx| {
        let what = What::Rooms {
            act: Act::Leave,
            reason: None,
        };
        let rooms = [1, 2].map(|room| About::Room(Which::Room(RoomKey(room))));
        let task = ws.begin_task(Some(0), what, rooms.into(), None, cx);
        ws.task_heard(task, 0, Item::Done, None, cx);
        task
    });
    run(cx, TogglePause { task: Some(task) });
    for _ in 0..12 * 60 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert!(a.lock().unwrap().iter().all(|c| !is_count(c)), "it waits");
    run(cx, account::Pause { account: Some(1) });
    let said = status(&workspace, cx).expect("it says so");
    assert!(said.contains("cut off"), "{said}");
    assert_eq!(asked(&workspace, cx), []);

    workspace.update(cx, |ws, cx| ws.task_gone(task, cx));
    wait_for_count(&a, 2, cx);
}

/// D622: only the account can take a room's settings from a text file, so
/// it stays while one is open.
#[gpui::test]
fn a_rooms_open_text_holds_the_pause_back(cx: &mut TestAppContext) {
    let set = [
        (ON_DEMAND.0, json!(ON_DEMAND.1)),
        ("accounts.connection.idle_pause_minutes", json!(8)),
    ];
    let (workspace, [a, _], cx) = two(cx, AccountState::Syncing, &set);
    open(&workspace, 0, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_editor(SettingsOf::Room(0, RoomKey(1)), window, cx);
        let acct = ws.accounts[0].acct.to_string();
        ws.edited_texts.push(Whose::Room(acct, RoomKey(1)));
    });
    open(&workspace, 1, cx);
    for _ in 0..12 * 60 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert!(a.lock().unwrap().iter().all(|c| !is_count(c)), "it runs");
    workspace.update(cx, |ws, _| ws.edited_texts.clear());
    wait_for_count(&a, 2, cx);
}

/// A pause that could not be saved is said on the account's page, and can be
/// made again.
#[gpui::test]
fn a_pause_that_was_not_saved_can_be_made_again(cx: &mut TestAppContext) {
    let (workspace, _, cx) = two(cx, AccountState::Paused, &[]);
    run(cx, account::Edit { account: Some(1) });
    workspace.update(cx, |ws, cx| {
        ws.rests.listed(0, false, true);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(shows(cx, ".account.resume") && shows(cx, ".account.pause"));
    let words = workspace.update(cx, |ws, cx| ws.rest_words(0, cx));
    let words = words.expect("it rests");
    assert!(words.contains("could not be saved"), "{words}");
    run(cx, account::Pause { account: Some(1) });
    assert_eq!(asked(&workspace, cx), [(0, For::Pause)]);
}
