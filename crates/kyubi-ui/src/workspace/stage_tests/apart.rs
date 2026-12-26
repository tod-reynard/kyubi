// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of profiles that never run together (`stage/apart.rs`, D596): the
//! question before one is disconnected for another, the wait after it, what
//! ends the wait, and that two of a group never run at one time, whatever
//! the user does meanwhile.

use std::time::Duration;

use super::*;
use crate::stage::Wait;

/// `work` and `home` are kept apart, with a wait of exactly five minutes.
const APART: &str = r#"{
    "privacy.timing.apart": [["work", "home"]],
    "privacy.timing.apart_min_minutes": 5,
    "privacy.timing.apart_max_minutes": 5
}"#;

fn apart(settings: &str) -> Config {
    let config = Config::new(&[("work", "{}"), ("home", "{}"), ("side", "{}")]);
    config.write("settings.jsonc", settings);
    config
}

fn pass(cx: &mut VisualTestContext, minutes: u64) {
    // In steps, as a clock runs: one jump is a computer that slept.
    for _ in 0..minutes * 6 {
        cx.executor().advance_clock(Duration::from_secs(10));
        cx.run_until_parked();
    }
}

/// The settings as the files say now.
fn reload(config: &Config, cx: &mut VisualTestContext) {
    let settings = config.load();
    cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
    cx.run_until_parked();
}

/// Whether both of the group run, which must never be.
fn both_run(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> bool {
    let runs = |state| !matches!(state, ProfileState::Inactive | ProfileState::Waiting(_));
    runs(state(stage, cx, "work")) && runs(state(stage, cx, "home"))
}

/// The whole way with keys: the question changes nothing by itself, a yes
/// disconnects, the wait runs from the end of the last account, and then the
/// profile comes into a window that shows none.
#[gpui::test]
fn one_comes_only_after_the_other_and_a_wait(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    let slow = Actor::new(true);
    connected(&stage, cx, "work", &[&slow]);

    show(&stage, cx, "home");
    assert_eq!(asks(&stage, cx), Some("disconnect"));
    assert_eq!(state(&stage, cx, "work"), ProfileState::Shown);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(slow.stops(), 0, "a no changes nothing");
    assert_eq!(state(&stage, cx, "home"), ProfileState::Inactive);

    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(slow.stops(), 1);
    assert_eq!(state(&stage, cx, "work"), ProfileState::Stopping);
    let waits = ProfileState::Waiting(Wait::ForAnother);
    assert_eq!(state(&stage, cx, "home"), waits);
    pass(cx, 10);
    assert_eq!(state(&stage, cx, "home"), waits, "it has not ended");

    slow.end();
    cx.run_until_parked();
    let waits = ProfileState::Waiting(Wait::Minutes(5));
    assert_eq!(state(&stage, cx, "home"), waits);
    pass(cx, 4);
    assert_eq!(
        state(&stage, cx, "home"),
        ProfileState::Waiting(Wait::Minutes(1))
    );
    pass(cx, 1);
    assert_eq!(state(&stage, cx, "home"), ProfileState::Shown);
    assert_eq!(state(&stage, cx, "work"), ProfileState::Inactive);

    // And back: the wait follows a disconnect by hand too.
    dispatch(cx, profile::Unload { name: None });
    show(&stage, cx, "work");
    assert_eq!(
        state(&stage, cx, "work"),
        ProfileState::Waiting(Wait::Minutes(5))
    );
}

/// With the mouse, and with another profile in the window: the one that
/// waited comes behind it. A profile in no group is connected at once.
#[gpui::test]
fn one_that_waited_comes_behind_the_profile_shown(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    let ends = Actor::new(false);
    connected(&stage, cx, "work", &[&ends]);
    let (side, _) = connected(&stage, cx, "side", &[&Actor::new(false)]);

    show(&stage, cx, "home");
    let yes = drawn(cx, "kyubi.switcher.yes", "");
    click(cx, yes);
    cx.run_until_parked();
    assert_eq!(ends.stops(), 1);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("side"));
    let said = status(&side, cx);
    assert!(said.contains("Home waits"), "{said}");
    let waits = ProfileState::Waiting(Wait::Minutes(5));
    assert_eq!(state(&stage, cx, "home"), waits);
    pass(cx, 5);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("side"));
    assert_eq!(state(&stage, cx, "home"), ProfileState::Background);
    assert!(!both_run(&stage, cx));
}

/// "Connect now" says what it gives away first, and never makes two of a
/// group run together.
#[gpui::test]
fn connect_now_leaves_out_the_wait_and_nothing_else(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    let slow = Actor::new(true);
    connected(&stage, cx, "work", &[&slow]);
    let now = |agreed| profile::ConnectNow { name: None, agreed };
    dispatch(cx, now(true));
    assert_eq!(state(&stage, cx, "home"), ProfileState::Inactive, "no wish");

    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    dispatch(cx, now(true));
    assert!(!both_run(&stage, cx), "the other has not ended");
    slow.end();
    cx.run_until_parked();

    // The list, on the profile that waits, with its key.
    let on_home = |cx: &mut VisualTestContext| {
        stage.read_with(cx, |stage, cx| {
            let selected = stage.switcher(cx).and_then(|(_, selected)| selected);
            let mut rows = stage.rows(cx).into_iter();
            rows.any(|row| Some(row.number) == selected && row.name == "home")
        })
    };
    for _ in 0..5 {
        if !on_home(cx) {
            cx.simulate_keystrokes("down");
            cx.run_until_parked();
        }
    }
    assert!(on_home(cx));
    cx.simulate_keystrokes("ctrl-enter");
    cx.run_until_parked();
    assert_eq!(asks(&stage, cx), Some("connect_now"));
    assert!(matches!(
        state(&stage, cx, "home"),
        ProfileState::Waiting(_)
    ));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(state(&stage, cx, "home"), ProfileState::Shown);
}

/// A wait ends without a connection when the user says so, when they ask for
/// another profile that waits, and when the other profile can't be
/// disconnected, which the window says.
#[gpui::test]
fn a_wish_can_end(cx: &mut TestAppContext) {
    let config = apart(
        r#"{ "privacy.timing.apart": [["work", "home", "side"]],
             "privacy.timing.apart_min_minutes": 5,
             "privacy.timing.apart_max_minutes": 5 }"#,
    );
    let (stage, cx) = staged(cx, &config, None);
    let ends = Actor::new(false);
    connected(&stage, cx, "work", &[&ends]);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    show(&stage, cx, "side");
    assert_eq!(state(&stage, cx, "home"), ProfileState::Inactive);
    let waits = ProfileState::Waiting(Wait::Minutes(5));
    assert_eq!(state(&stage, cx, "side"), waits);
    let name = Some("side".to_owned());
    dispatch(cx, profile::Unload { name });
    pass(cx, 7);
    for name in ["work", "home", "side"] {
        assert_eq!(state(&stage, cx, name), ProfileState::Inactive);
    }

    let sends = Actor::new(false);
    let (work, _) = connected(&stage, cx, "work", &[&sends]);
    sends.sending.store(1, Ordering::Relaxed);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(state(&stage, cx, "work"), ProfileState::Shown);
    assert_eq!(state(&stage, cx, "home"), ProfileState::Inactive);
    let said = status(&work, cx);
    assert!(said.contains("Work was not disconnected"), "{said}");
}

/// Groups that cannot be read keep every profile apart from every other, and
/// without any group a profile is connected beside another as before. A
/// change of the setting disconnects nothing.
#[gpui::test]
fn groups_that_cannot_be_read_keep_all_apart(cx: &mut TestAppContext) {
    let config = apart(r#"{ "privacy.timing.apart": 7 }"#);
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "side", &[&Actor::new(false)]);
    show(&stage, cx, "home");
    assert_eq!(asks(&stage, cx), Some("disconnect"));
    cx.simulate_keystrokes("escape");

    config.write("settings.jsonc", "{}");
    reload(&config, cx);
    show(&stage, cx, "home");
    show(&stage, cx, "work");
    assert!(both_run(&stage, cx));

    config.write("settings.jsonc", APART);
    reload(&config, cx);
    assert!(both_run(&stage, cx), "nothing is disconnected by a setting");
    dispatch(cx, profile::Unload { name: None });
    show(&stage, cx, "work");
    assert_eq!(asks(&stage, cx), Some("disconnect"), "never again");
}

/// A key that opens the question is let go there, and the next press of it
/// answers: the workspace under the switcher, and those of other profiles,
/// remember a key as held until they hear of its release.
#[gpui::test]
fn the_key_that_opened_the_question_answers_it(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    let press = |cx: &mut VisualTestContext, key: &'static str| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).expect("a key"),
        });
        cx.run_until_parked();
    };
    connected(&stage, cx, "side", &[&Actor::new(false)]);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    press(cx, "down");
    dispatch(cx, profile::OpenSwitcher);
    cx.simulate_input("home");
    press(cx, "enter");
    assert_eq!(asks(&stage, cx), Some("disconnect"));
    press(cx, "enter");
    assert!(matches!(
        state(&stage, cx, "home"),
        ProfileState::Waiting(_)
    ));
}

/// A profile whose time comes while an account is moved between profiles
/// waits for the end of the move.
#[gpui::test]
fn nothing_connects_while_an_account_is_moved(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    let moves = Actor::new(true);
    connected(&stage, cx, "side", &[&Actor::new(false), &moves]);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(2),
            to: Some("default".to_owned()),
            new: None,
        },
    );
    assert_eq!(moves.stops(), 1);
    pass(cx, 7);
    assert!(matches!(
        state(&stage, cx, "home"),
        ProfileState::Waiting(Wait::Minutes(0))
    ));
    moves.end();
    cx.run_until_parked();
    assert_eq!(state(&stage, cx, "home"), ProfileState::Background);
}

/// A wait that ends while the computer sleeps does not end at the moment it
/// wakes, when everything else that was due happens.
#[gpui::test]
fn a_wait_that_slept_ends_a_random_time_after_waking(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // One draw of the OS in 5,001 is no wait at all, so the wait after the
    // sleep gets its draw from here: two seconds.
    stage.update(cx, |stage, _| stage.seeds = Box::new(|| Ok(2_000)));
    crate::waking::sleep_through(cx, Duration::from_secs(3600));
    assert!(matches!(
        state(&stage, cx, "home"),
        ProfileState::Waiting(_)
    ));
    for _ in 0..12 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
    }
    assert_eq!(state(&stage, cx, "home"), ProfileState::Shown);
}

fn rename(cx: &mut VisualTestContext, name: &str, label: &str) {
    let (name, label) = (Some(name.to_owned()), Some(label.to_owned()));
    dispatch(cx, profile::Rename { name, label });
}

/// A profile that is renamed stays apart from those it was apart from, under
/// its new name, and comes back at once: it ran until a moment ago. One that
/// waits goes on waiting under its new name.
#[gpui::test]
fn a_renamed_profile_stays_apart(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    rename(cx, "work", "Clients");
    assert_eq!(state(&stage, cx, "clients"), ProfileState::Shown);
    let now = config.read("settings.jsonc");
    assert!(
        now.contains("\"clients\"") && !now.contains("\"work\""),
        "{now}"
    );

    show(&stage, cx, "home");
    assert_eq!(asks(&stage, cx), Some("disconnect"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let waits = ProfileState::Waiting(Wait::Minutes(5));
    assert_eq!(state(&stage, cx, "home"), waits);
    rename(cx, "home", "Studio");
    assert_eq!(state(&stage, cx, "studio"), waits);
    pass(cx, 5);
    assert_eq!(state(&stage, cx, "studio"), ProfileState::Shown);
    show(&stage, cx, "clients");
    assert_eq!(asks(&stage, cx), Some("disconnect"));
}

/// A profile that is to be disconnected for one that waits, and is renamed
/// before that, does not come back in the way of the other.
#[gpui::test]
fn a_renamed_profile_makes_room_for_the_one_that_waits(cx: &mut TestAppContext) {
    let config = apart(
        r#"{ "privacy.timing.apart": [["work", "home"], ["side", "home"]],
             "privacy.timing.apart_min_minutes": 5,
             "privacy.timing.apart_max_minutes": 5 }"#,
    );
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    connected(&stage, cx, "side", &[&Actor::new(false)]);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // One of them goes at once, the other within ten seconds.
    let runs = |name: &&str, cx: &mut VisualTestContext| {
        !matches!(state(&stage, cx, name), ProfileState::Inactive)
    };
    let left = ["work", "side"].into_iter().find(|name| runs(name, cx));
    let left = left.expect("one still runs");
    rename(cx, left, "Clients");
    assert_eq!(state(&stage, cx, "clients"), ProfileState::Inactive);
    let shown = stage.read_with(cx, |stage, _| stage.workspace().clone());
    let said = status(&shown, cx);
    assert!(said.contains("It was not connected again: Home"), "{said}");
    pass(cx, 6);
    assert_eq!(state(&stage, cx, "home"), ProfileState::Shown);
    assert_eq!(state(&stage, cx, "clients"), ProfileState::Inactive);
}

/// The groups no longer name a profile that was deleted, and the wait after
/// its end is kept all the same.
#[gpui::test]
fn the_wait_after_a_deleted_profile_is_kept(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    connected(&stage, cx, "work", &[]);
    let name = Some("work".to_owned());
    dispatch(cx, profile::Delete { name });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(config.read("profiles/work/settings.jsonc"), "");
    let now = config.read("settings.jsonc");
    assert!(
        !now.contains("work") && now.contains("max_minutes"),
        "{now}"
    );

    show(&stage, cx, "home");
    let waits = ProfileState::Waiting(Wait::Minutes(5));
    assert_eq!(state(&stage, cx, "home"), waits);
    pass(cx, 5);
    assert_eq!(state(&stage, cx, "home"), ProfileState::Shown);
}

/// A profile that waits and is deleted is not connected, and does not fail
/// to be either.
#[gpui::test]
fn a_deleted_profile_waits_no_longer(cx: &mut TestAppContext) {
    let config = apart(APART);
    let (stage, cx) = staged(cx, &config, None);
    let (side, _) = connected(&stage, cx, "side", &[&Actor::new(false)]);
    connected(&stage, cx, "work", &[&Actor::new(false)]);
    show(&stage, cx, "home");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let name = Some("home".to_owned());
    dispatch(cx, profile::Delete { name });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    pass(cx, 6);
    assert!(!profiles(&stage, cx).iter().any(|(name, ..)| name == "home"));
    assert_eq!(status(&side, cx), "Deleted Home");
}

/// Where the groups cannot be read, a profile could fall out of its own by a
/// new name, so it keeps the one it has.
#[gpui::test]
fn no_new_name_while_the_groups_cannot_be_read(cx: &mut TestAppContext) {
    let config = apart(r#"{ "privacy.timing.apart": 7 }"#);
    let (stage, cx) = staged(cx, &config, None);
    let (side, _) = connected(&stage, cx, "side", &[&Actor::new(false)]);
    rename(cx, "home", "Studio");
    let said = status(&side, cx);
    assert!(said.contains("never run together could not be"), "{said}");
    assert_ne!(config.read("profiles/home/settings.jsonc"), "");
}
