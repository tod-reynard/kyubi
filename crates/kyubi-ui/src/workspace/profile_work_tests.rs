// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of renaming and deleting a profile (D243, D244,
//! `crate::stage::work`): that the folder, the saved layout and the accounts
//! go with a new name, that nothing is deleted before every account has
//! somewhere to go, and what stays when a step fails. The order of the steps
//! is the core's, proved there. Every name is synthetic.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::AccountHandle as _;
use kyubi_matrix::account::manager::{Manager, RestoreInputs, WindowsRead};
use kyubi_matrix::account::removal::KeyLossFacts;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::store::AccountInfo;

use super::Workspace;
use super::context_menu_tests::{click, drawn, right_click};
use super::session_file::parse_profile;
use super::session_tests::{Temp, wait_for};
use super::stage_tests::{
    Actor, Config, asks, connected, dispatch, in_window, no_saves, profiles, staged, state, status,
};
use crate::accounts::AccountsGlobal;
use crate::actions::profile;
use crate::settings::SettingsGlobal;
use crate::stage::{ProfileState, Stage};

/// Has the settings know `acct` as an account of `profile`.
fn put(cx: &mut VisualTestContext, acct: AcctId, profile: &str) {
    let info = AccountInfo {
        profile: profile.to_owned(),
        network: NetworkPolicy::Direct,
    };
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|g, _| g.0.set_account(&acct.to_string(), info));
    });
}

/// The profile the settings have `acct` in.
fn profile_of(cx: &mut VisualTestContext, acct: AcctId) -> Option<String> {
    cx.update(|_, cx| {
        let settings = &cx.global::<SettingsGlobal>().0;
        let mut all = settings.accounts();
        all.find(|(id, _)| *id == acct.to_string())
            .map(|(_, info)| info.profile.clone())
    })
}

fn names(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    let all = profiles(stage, cx).into_iter();
    all.map(|(name, title, _)| (name, title)).collect()
}

fn pair(name: &str, title: &str) -> (String, String) {
    (name.to_owned(), title.to_owned())
}

fn rename(cx: &mut VisualTestContext, name: &str, label: &str) {
    dispatch(
        cx,
        profile::Rename {
            name: Some(name.to_owned()),
            label: Some(label.to_owned()),
        },
    );
}

fn delete(cx: &mut VisualTestContext, name: &str) {
    dispatch(
        cx,
        profile::Delete {
            name: Some(name.to_owned()),
        },
    );
}

/// What the workspace in the window says.
fn said(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> String {
    let shown = stage.read_with(cx, |stage, _| stage.workspace().clone());
    status(&shown, cx)
}

/// Whether the saved layouts hold an entry of `name`.
fn has_layout(stage: &Entity<Stage>, cx: &mut VisualTestContext, name: &str) -> bool {
    let WindowsRead::Read(bytes) = stage.update(cx, |stage, _| stage.layouts()) else {
        panic!("the layouts are there");
    };
    parse_profile(&bytes, Some(name)).is_ok_and(|(own, _)| own.is_some())
}

/// Installs an account manager whose registry has each of `accounts` in the
/// profile named with it. The actors are the test's own, so it comes after
/// the profiles were connected.
fn managed(
    cx: &mut VisualTestContext,
    accounts: &[(AcctId, &str)],
) -> (Temp, Arc<Manager>, tokio::runtime::Runtime) {
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let temp = Temp::new();
    temp.register(accounts);
    let manager = temp.manager(&runtime);
    // Its own list of the profiles that are connected.
    let _listing = manager.restore_with("default", RestoreInputs::default(), Box::new(|| Ok(1)));
    let global = Arc::clone(&manager);
    cx.update(|_, cx| cx.set_global(AccountsGlobal(global)));
    (temp, manager, runtime)
}

/// A new name moves the settings folder, and with it what is built on it and
/// the profile Kyubi starts with; the label stays only where the name does
/// not say the same. The name of another profile is refused, and an empty
/// one keeps the folder.
#[gpui::test]
fn a_new_name_moves_the_folder(cx: &mut TestAppContext) {
    let config = Config::new(&[
        ("work", r#"{ "appearance.size.zoom": 1.25 }"#),
        ("side", r#"{ "extends": "work" }"#),
    ]);
    config.write("settings.jsonc", r#"{ "general.start.profile": "work" }"#);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let acct = AcctId::new_random();
    put(cx, acct, "work");

    rename(cx, "work", "Side");
    assert_eq!(
        status(&default, cx),
        "Refused: there is a profile of that name"
    );
    rename(cx, "work", "Day job");
    assert_eq!(status(&default, cx), "Renamed to Day job");
    let after = [
        pair("default", "Default"),
        pair("day-job", "Day job"),
        pair("side", "Side"),
    ];
    assert_eq!(names(&stage, cx), after);
    assert_eq!(config.read("profiles/work/settings.jsonc"), "");
    let moved = config.read("profiles/day-job/settings.jsonc");
    assert!(
        moved.contains("1.25") && moved.contains("Day job"),
        "{moved}"
    );
    assert!(
        config
            .read("profiles/side/settings.jsonc")
            .contains("\"day-job\"")
    );
    assert!(config.read("settings.jsonc").contains("\"day-job\""));
    assert_eq!(profile_of(cx, acct).as_deref(), Some("day-job"));

    rename(cx, "day-job", " ");
    assert_eq!(names(&stage, cx)[1], pair("day-job", "Day-job"));

    // From the row, with the key and back in the list after.
    cx.simulate_keystrokes("secondary-shift-s f2");
    assert_eq!(asks(&stage, cx), Some("label"));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Clients");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(names(&stage, cx).contains(&pair("clients", "Clients")));
    let moved = config.read("profiles/clients/settings.jsonc");
    assert!(!moved.contains("label"), "its name says it: {moved}");
    assert_eq!(asks(&stage, cx), Some("profile"));
    no_saves(&[&default], cx);
}

/// The profile every Kyubi has keeps its name, and so nothing of it stops.
#[gpui::test]
fn the_default_profile_gets_a_label_alone(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (default, _) = connected(&stage, cx, "default", &[&actor]);
    rename(cx, "default", "Home");
    assert_eq!(names(&stage, cx), [pair("default", "Home")]);
    assert_eq!(actor.stops(), 0);
    no_saves(&[&default], cx);
}

/// A connected profile disconnects for its new name and connects again in
/// front; nothing else starts, stops or is renamed until then, and its saved
/// layout goes with it. While something is sent the rename asks first.
#[gpui::test]
fn a_connected_profile_connects_again_under_its_new_name(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (stays, stops) = (Actor::new(false), Actor::new(true));
    let (default, _) = connected(&stage, cx, "default", &[&stays]);
    let (work, _) = connected(&stage, cx, "work", &[&stops]);
    work.update(cx, |ws, cx| drop(ws.save_now(cx)));
    assert!(has_layout(&stage, cx, "work"));

    stops.sending.store(1, Ordering::Relaxed);
    rename(cx, "work", "Clients");
    assert!(status(&work, cx).contains("still sending"));
    assert_eq!(stops.stops(), 0);
    rename(cx, "work", "Clients");
    assert_eq!(stops.stops(), 1);
    rename(cx, "default", "Home");
    assert_eq!(
        said(&stage, cx),
        "Refused: a profile is still being renamed"
    );
    dispatch(cx, profile::Unload::default());
    assert_eq!(stays.stops(), 0);
    let row = stage.read_with(cx, |stage, cx| {
        let mut rows = stage.rows(cx).into_iter();
        rows.find(|row| row.name == "work").and_then(|row| row.work)
    });
    assert_eq!(row, Some("Being renamed"));

    stops.end();
    cx.run_until_parked();
    assert_eq!(in_window(&stage, cx).as_deref(), Some("clients"));
    assert_eq!(said(&stage, cx), "Renamed to Clients");
    assert_eq!(state(&stage, cx, "default"), ProfileState::Background);
    assert_eq!(names(&stage, cx).len(), 2);
    assert!(has_layout(&stage, cx, "clients") && !has_layout(&stage, cx, "work"));
    let now = stage.read_with(cx, |stage, _| stage.workspace().clone());
    no_saves(&[&default, &work, &now], cx);
}

/// A profile behind the one shown is renamed behind it.
#[gpui::test]
fn a_profile_behind_is_renamed_behind(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (work, _) = connected(&stage, cx, "work", &[&Actor::new(false)]);
    let (default, _) = connected(&stage, cx, "default", &[&Actor::new(false)]);
    rename(cx, "work", "Clients");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    assert_eq!(state(&stage, cx, "clients"), ProfileState::Background);
    assert_eq!(status(&default, cx), "Renamed to Clients");
    no_saves(&[&default, &work], cx);
}

/// The registry gets the new name in one write. Where it cannot be written,
/// the profile keeps its name and its folder, and is connected again.
#[gpui::test]
fn a_registry_that_cannot_be_written_keeps_the_old_name(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let acct = AcctId::new_random();
    put(cx, acct, "work");
    let (temp, manager, _runtime) = managed(cx, &[(acct, "work")]);

    let sealed = temp.registry();
    let kept = std::fs::read(&sealed).expect("the registry");
    std::fs::remove_file(&sealed).expect("deleted");
    std::fs::create_dir(&sealed).expect("a folder in its place");
    rename(cx, "work", "Clients");
    let mut now = String::new();
    wait_for(cx, || {
        now = manager
            .accounts_in("work")
            .map_or_default(|n| n.to_string());
        !now.is_empty()
    });
    ended(&stage, cx);
    let told = status(&default, cx);
    assert!(
        told.starts_with("The profile was not renamed. The list of accounts"),
        "{told}"
    );
    // It cannot be read back either, so the registry may name both.
    assert!(told.ends_with("A copy of its settings is left under the new name"));
    assert_ne!(config.read("profiles/clients/settings.jsonc"), "");
    assert_eq!(names(&stage, cx)[1], pair("work", "Work"));
    assert_eq!(profile_of(cx, acct).as_deref(), Some("work"));
    assert_ne!(config.read("profiles/work/settings.jsonc"), "");

    std::fs::remove_dir(&sealed).expect("deleted");
    std::fs::write(&sealed, kept).expect("put back");
    rename(cx, "work", "Studio");
    ended(&stage, cx);
    assert_eq!(status(&default, cx), "Renamed to Studio");
    assert_eq!(manager.accounts_in("studio"), Some(1));
    assert_eq!(profile_of(cx, acct).as_deref(), Some("studio"));
    no_saves(&[&default], cx);
}

/// Runs the window until the accounts of the profile to be deleted are
/// listed.
fn wait_for_choice(stage: &Entity<Stage>, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.run_until_parked();
        if stage.read_with(cx, |stage, cx| stage.switcher(cx).and_then(|(_, at)| at)) == Some(1) {
            return;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

/// Runs the window until no work on a profile is under way.
fn ended(stage: &Entity<Stage>, cx: &mut VisualTestContext) {
    ended_but(stage, cx, 0);
}

/// As [`ended`], with `left` operations of the test's own still running.
fn ended_but(stage: &Entity<Stage>, cx: &mut VisualTestContext, left: usize) {
    for _ in 0..500 {
        cx.run_until_parked();
        if stage.read_with(cx, |stage, cx| stage.busy_and_data_revision(cx).0) <= left {
            return;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

/// Deleting a profile with keys: each account is given somewhere to go, one
/// after the other, and "Delete profile" does nothing until all have one.
/// Then the accounts are in the other profile, and the folder, the layout
/// and what named the profile are gone.
#[gpui::test]
fn a_profile_is_deleted_with_keys(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}"), ("side", "{}")]);
    config.write("settings.jsonc", r#"{ "general.start.profile": "work" }"#);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    // Without an account manager they are listed by their IDs.
    let mut accts = [AcctId::new_random(), AcctId::new_random()];
    accts.sort_by_key(ToString::to_string);
    let [a, b] = accts;
    put(cx, a, "work");
    put(cx, b, "work");
    // The list has "work" after "default" and "side".
    cx.simulate_keystrokes("secondary-shift-s");
    cx.simulate_input("work");
    cx.simulate_keystrokes("ctrl-shift-d");
    assert_eq!(asks(&stage, cx), Some("delete"));
    let selected = |cx: &mut VisualTestContext| {
        stage.read_with(cx, |stage, cx| stage.switcher(cx).and_then(|(_, at)| at))
    };
    assert_eq!(selected(cx), Some(1));
    // Up from the first is the last row, which deletes.
    cx.simulate_keystrokes("up enter");
    assert_eq!(asks(&stage, cx), Some("delete"));
    assert_eq!(
        status(&default, cx),
        "Refused: choose what happens to 2 more accounts"
    );
    cx.simulate_keystrokes("down enter");
    assert_eq!(asks(&stage, cx), Some("fate"));
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(&stage, cx), Some("delete"));
    cx.simulate_keystrokes("enter enter");
    assert_eq!(selected(cx), Some(2), "on to the one that is left");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("side");
    cx.simulate_keystrokes("enter");
    assert_eq!((asks(&stage, cx), selected(cx)), (Some("delete"), None));
    assert_eq!(names(&stage, cx).len(), 3, "nothing has happened yet");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        names(&stage, cx),
        [pair("default", "Default"), pair("side", "Side")]
    );
    assert_eq!(status(&default, cx), "Deleted Work");
    assert_eq!(asks(&stage, cx), Some("profile"), "back in the list");
    assert_eq!(profile_of(cx, a).as_deref(), Some("default"));
    assert_eq!(profile_of(cx, b).as_deref(), Some("side"));
    assert_eq!(config.read("profiles/work/settings.jsonc"), "");
    assert!(!config.read("settings.jsonc").contains("work"));
    no_saves(&[&default], cx);
}

/// With the mouse: the button of the row, an account, where it goes and the
/// last row. Escape goes back one question at a time and forgets the
/// answers.
#[gpui::test]
fn a_profile_is_deleted_with_the_mouse(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let acct = AcctId::new_random();
    put(cx, acct, "work");
    dispatch(cx, profile::OpenSwitcher);
    for back in [true, false] {
        for (start, asked) in [
            ("kyubi.switcher.delete.1", "delete"),
            ("kyubi.switcher.account.1", "fate"),
            ("kyubi.switcher.profile.0", "delete"),
        ] {
            let at = drawn(cx, start, "");
            click(cx, at);
            assert_eq!(asks(&stage, cx), Some(asked));
        }
        if back {
            cx.simulate_keystrokes("escape");
            assert_eq!(asks(&stage, cx), Some("profile"));
        }
    }
    assert_eq!(profile_of(cx, acct).as_deref(), Some("work"));
    let last = drawn(cx, "kyubi.switcher.delete", "delete");
    click(cx, last);
    cx.run_until_parked();
    assert_eq!(names(&stage, cx), [pair("default", "Default")]);
    assert_eq!(profile_of(cx, acct).as_deref(), Some("default"));
    no_saves(&[&default], cx);
}

/// The profile every Kyubi has, and one that another is built on, are not
/// deleted, and say so before anything is asked. The palette and the menu do
/// not offer the first.
#[gpui::test]
fn some_profiles_are_not_deleted(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}"), ("side", r#"{ "extends": "work" }"#)]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let offered = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        !ws.read_with(cx, |ws, cx| ws.idle(cx).contains(&"profile::Delete"))
    };
    assert!(!offered(&default, cx));
    delete(cx, "default");
    assert!(status(&default, cx).starts_with("Refused: this is the profile every Kyubi has"));
    assert_eq!(asks(&stage, cx), None);
    delete(cx, "work");
    assert!(status(&default, cx).starts_with("Refused: another profile's settings"));
    assert_eq!(asks(&stage, cx), None);
    delete(cx, "side");
    assert_eq!(asks(&stage, cx), Some("delete"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(names(&stage, cx).len(), 2);
    assert_eq!(asks(&stage, cx), None, "opened for this alone");

    let (work, _) = connected(&stage, cx, "work", &[]);
    assert!(offered(&work, cx));
    let chip = drawn(cx, "kyubi.bar.profile", "");
    right_click(cx, chip);
    let entry = drawn(cx, "kyubi.menu.item.", ".delete");
    click(cx, entry);
    assert_eq!(asks(&stage, cx), Some("delete"));
    no_saves(&[&default, &work], cx);
}

/// An account that is signed out: its actor alone is asked about its keys,
/// a loss is asked about once more, and one that cannot be signed out keeps
/// the profile, its folder and the account that was to move.
#[gpui::test]
fn an_account_that_stays_keeps_the_profile(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let (goes, moves) = (Actor::new(false), Actor::new(false));
    let (work, _) = connected(&stage, cx, "work", &[&goes, &moves]);
    let of = [(goes.acct(), "work"), (moves.acct(), "work")];
    for (acct, profile) in of {
        put(cx, acct, profile);
    }
    let (_temp, manager, _runtime) = managed(cx, &of);
    *goes.keys.lock().expect("one thread") = KeyLossFacts {
        last_device: Some(true),
        recovery_set_up: Some(false),
        only_here: false,
    };
    goes.offline.store(true, Ordering::Relaxed);

    let choose = |cx: &mut VisualTestContext| {
        dispatch(cx, profile::Delete { name: None });
        wait_for_choice(&stage, cx);
        // The last row of the first signs it out; the first of the second
        // moves it to the default profile.
        cx.simulate_keystrokes("enter up enter enter enter");
        cx.run_until_parked();
        assert_eq!(asks(&stage, cx), Some("delete"));
        // No key pressed again and again is the answer, only its own.
        for _ in 0..3 {
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
        }
        assert_eq!(asks(&stage, cx), Some("delete"));
        assert_eq!(goes.stops() + moves.stops(), 0, "the loss is asked about");
        cx.simulate_keystrokes("ctrl-enter");
        ended(&stage, cx);
    };
    choose(cx);
    let told = status(&work, cx);
    assert!(
        told.starts_with("Work was not deleted. An account could not be signed out"),
        "{told}"
    );
    assert_eq!(goes.sign_outs.load(Ordering::Relaxed), 1);
    assert_eq!(moves.stops(), 0);
    assert_eq!(manager.accounts_in("work"), Some(2));
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    dispatch(cx, crate::actions::palette::Close);

    goes.offline.store(false, Ordering::Relaxed);
    choose(cx);
    assert_eq!(said(&stage, cx), "Deleted Work");
    assert_eq!(names(&stage, cx), [pair("default", "Default")]);
    assert_eq!((goes.stops(), moves.stops()), (1, 1));
    assert_eq!(manager.accounts_in("work"), Some(0));
    assert_eq!(manager.accounts_in("default"), Some(1), "one moved");
    let there = |cx: &mut VisualTestContext| default.read_with(cx, |ws, _| ws.live_accounts());
    for _ in 0..500 {
        cx.run_until_parked();
        if !there(cx).is_empty() {
            break;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    assert_eq!(there(cx), [0], "and started where it is now");
    assert!(!has_layout(&stage, cx, "work"));
    assert_eq!(config.read("profiles/work/settings.jsonc"), "");
    no_saves(&[&default, &work], cx);
}

/// An account of a profile that is not connected cannot be signed out: the
/// row for it connects the profile, and the question goes on.
#[gpui::test]
fn signing_out_needs_the_profile_connected(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    put(cx, AcctId::new_random(), "work");
    delete(cx, "work");
    cx.simulate_keystrokes("enter up enter");
    cx.run_until_parked();
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    assert_eq!(asks(&stage, cx), Some("delete"));
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(&stage, cx), None);
    let work = stage.read_with(cx, |stage, _| stage.workspace().clone());
    no_saves(&[&default, &work], cx);
}

/// A profile is not disconnected under a login that still runs, which would
/// outlive it: the deletion ends there, with what was signed out until then.
#[gpui::test]
fn a_login_that_runs_keeps_the_profile(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let goes = Actor::new(true);
    let (work, _) = connected(&stage, cx, "work", &[&goes]);
    let of = [(goes.acct(), "work")];
    put(cx, goes.acct(), "work");
    let (_temp, manager, _runtime) = managed(cx, &of);
    *goes.keys.lock().expect("one thread") = KeyLossFacts {
        last_device: Some(false),
        recovery_set_up: Some(true),
        only_here: false,
    };
    dispatch(cx, profile::Delete { name: None });
    wait_for_choice(&stage, cx);
    cx.simulate_keystrokes("enter up enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        goes.stops(),
        1,
        "it is being removed: {}",
        status(&work, cx)
    );
    work.update(cx, |ws, _| ws.pending_logins += 1);
    goes.end();
    ended_but(&stage, cx, 1);
    let told = status(&work, cx);
    assert_eq!(
        told,
        "Work was not deleted. An account of it is still being added or changed"
    );
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    assert_eq!(manager.accounts_in("work"), Some(0));
    assert_ne!(config.read("profiles/work/settings.jsonc"), "");
    work.update(cx, |ws, _| ws.pending_logins -= 1);
    no_saves(&[&default, &work], cx);
}
