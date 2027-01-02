// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the settings and keymap files read again while kyubi runs:
//! what the window shows and says of each kind of save. The watch over real
//! directories is `kyubi-settings`' to test (`tests/look.rs`); here a report
//! is made by hand.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_settings::store::{Context, Settings};

use super::Workspace;
use super::stage_tests::{Config, show, staged};
use crate::live_files::{AT_ACCOUNT_START, AT_ACTIVATION, AT_START, look_again};
use crate::settings::SettingsGlobal;

const FILE: &str = "profiles/work/settings.jsonc";

fn reported(cx: &mut VisualTestContext) {
    cx.update(|_, cx| look_again(cx));
    cx.run_until_parked();
}

fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let status = ws.read(cx).status.as_ref();
        status.map_or_else(String::new, |s| s.text().to_string())
    })
}

fn value(cx: &mut VisualTestContext, key: &str) -> serde_json::Value {
    cx.update(|_, cx| {
        let settings: &Settings = &cx.global::<SettingsGlobal>().0;
        let window = Context::Window { profile: "work" };
        let stack = settings.stack(&window).expect("a stack");
        stack.get(key).expect("resolves").value
    })
}

/// A saved change is in force and said at once; a mistake is said with its
/// line, and what the file held before stays.
#[gpui::test]
fn a_saved_file_is_read_again_and_a_mistake_is_said(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    config.write(FILE, r#"{ "writing.composer.markdown": false }"#);
    reported(cx);
    assert_eq!(value(cx, "writing.composer.markdown"), false);
    assert_eq!(said(&ws, cx), "Settings read again");

    config.write(
        FILE,
        "{\n  \"writing.composer.markdown\": true,\n  \"advanced.logs.filter\" }",
    );
    reported(cx);
    assert_eq!(value(cx, "writing.composer.markdown"), false);
    assert_eq!(
        said(&ws, cx),
        "The settings for the profile work cannot be read, from line 3 on. Until that is \
         fixed, the last ones stay in use"
    );

    // The status line never repeats what is in the file.
    config.write(
        FILE,
        "{\n  \"writing.composer.markdown\": true,\n  \"advanced.logs.filter\": 5,\n  \"@alice:example.org\": 1 }",
    );
    reported(cx);
    assert_eq!(value(cx, "writing.composer.markdown"), true);
    assert_eq!(
        said(&ws, cx),
        "Line 3 of the settings for the profile work has a mistake in advanced.logs.filter. The rest is \
         in use. Run \"kyubi config check\" to see more"
    );
    config.write(FILE, "{\n  \"@alice:example.org\": 1 }");
    reported(cx);
    assert_eq!(
        said(&ws, cx),
        "Line 2 of the settings for the profile work has a mistake. The rest is in use. Run \
         \"kyubi config check\" to see more"
    );
}

/// A report that finds the files as they were says nothing.
#[gpui::test]
fn a_report_of_nothing_new_says_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    let before = said(&ws, cx);
    config.write(FILE, "{}");
    reported(cx);
    assert_eq!(said(&ws, cx), before);
}

/// The message names the changed settings that a running kyubi does not
/// follow, and those an account reads at its next start.
#[gpui::test]
fn settings_that_wait_for_a_start_are_named(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    let title = |cx: &mut VisualTestContext, key: &str| {
        cx.update(|_, cx| {
            let registry = cx.global::<SettingsGlobal>().0.registry();
            registry.get(key).map(|meta| meta.title.to_owned())
        })
    };
    for key in AT_START
        .into_iter()
        .chain(AT_ACTIVATION)
        .chain(AT_ACCOUNT_START)
    {
        assert!(title(cx, key).is_some(), "{key} is a setting");
    }
    config.write("settings.jsonc", r#"{ "advanced.logs.filter": "debug" }"#);
    reported(cx);
    let log = title(cx, "advanced.logs.filter").expect("a title");
    assert_eq!(
        said(&ws, cx),
        format!("Settings read again. Changes once Kyubi starts again: {log}")
    );
    config.write(FILE, r#"{ "network.connections.ipv4_only": true }"#);
    reported(cx);
    let ipv4 = title(cx, "network.connections.ipv4_only").expect("a title");
    assert_eq!(
        said(&ws, cx),
        format!("Settings read again. Changes at an account's next start: {ipv4}")
    );
}

/// A profile that comes or goes with its file changes no setting that waits:
/// it has nothing to compare with.
#[gpui::test]
fn a_new_profile_waits_for_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    config.write(
        "profiles/home/settings.jsonc",
        r#"{ "network.connections.ipv4_only": true }"#,
    );
    reported(cx);
    assert_eq!(said(&ws, cx), "Settings read again");
}

/// A file that is gone only at the second look waits for one of its own.
#[gpui::test]
fn a_file_gone_at_the_second_look_waits_too(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", r#"{ "network.tor.required": true }"#)]);
    config.write(
        "settings.jsonc",
        r#"{ "writing.composer.markdown": false }"#,
    );
    let (stage, cx) = staged(cx, &config, None);
    let _ws = show(&stage, cx, "work");
    let second = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    };
    std::fs::remove_file(config.path().join("settings.jsonc")).expect("removed");
    reported(cx);
    std::fs::remove_file(config.path().join(FILE)).expect("removed");
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
    assert_eq!(value(cx, "writing.composer.markdown"), true, "gone twice");
    assert_eq!(value(cx, "network.tor.required"), true, "gone once");
    second(cx);
    assert_eq!(value(cx, "network.tor.required"), false);
}

/// A file that is gone for a moment, as while an editor replaces it, changes
/// nothing; one that stays away sets nothing any more.
#[gpui::test]
fn a_file_that_is_gone_is_believed_at_the_second_look(cx: &mut TestAppContext) {
    let text = r#"{ "network.tor.required": true }"#;
    let config = Config::new(&[("work", text)]);
    let (stage, cx) = staged(cx, &config, None);
    let _ws = show(&stage, cx, "work");
    let file = config.path().join(FILE);
    let second = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    };
    std::fs::remove_file(&file).expect("removed");
    reported(cx);
    assert_eq!(value(cx, "network.tor.required"), true);
    config.write(FILE, text);
    second(cx);
    assert_eq!(value(cx, "network.tor.required"), true, "it is back");

    std::fs::remove_file(&file).expect("removed");
    reported(cx);
    assert_eq!(value(cx, "network.tor.required"), true);
    second(cx);
    assert_eq!(value(cx, "network.tor.required"), false, "it stayed away");
}

/// The keymap file is read again too, and keeps its shortcuts at a mistake.
#[gpui::test]
fn the_keymap_file_is_read_again(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    let dir = config.path().to_owned();
    cx.update(|_, cx| crate::keymap::user::install(Some(dir), cx));
    let bound = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.global::<crate::keymap::user::UserKeymap>().bound())
    };
    config.write(
        "keymap.jsonc",
        r#"{ "bindings": [{ "keys": "f9", "action": "workspace::OpenLog" }] }"#,
    );
    reported(cx);
    assert_eq!(bound(cx), 1);
    assert_eq!(
        said(&ws, cx),
        "Your keyboard shortcuts file adds 1 shortcut"
    );
    config.write("keymap.jsonc", "{ \"bindings\": [\n");
    reported(cx);
    assert_eq!(bound(cx), 1);
    let text = said(&ws, cx);
    assert!(
        text.starts_with("Your keyboard shortcuts file has a problem."),
        "{text}"
    );
}
