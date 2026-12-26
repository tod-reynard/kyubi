// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the keys when another tab is shown (`tab_focus.rs`,
//! D964), each way there by the keys or the mouse a user has for it; and an
//! exhaustive check of the core's rule against the design's sentences,
//! which is component 178's second check.

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_core::tab_keys::{TabKeys, TabParts, keys_given, keys_left};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{Keymap, KeymapPreset};

use super::Workspace;
use super::context_menu_tests::{click, drawn, pick, right_click};
use super::drag_tests::{entry, panel_of, press, reading, run};
use super::invites::actions as invite;
use super::members::actions as members;
use super::preset_tests::workspace_with;

use crate::actions;

const EVERY: [Option<TabKeys>; 5] = [
    None,
    Some(TabKeys::Typing),
    Some(TabKeys::Commands),
    Some(TabKeys::Messages),
    Some(TabKeys::List),
];

/// Rooms 1, 2 and 3 as three tabs of one group, room 1 shown, its composer
/// with the keys.
fn tabs(
    cx: &mut TestAppContext,
    keys: impl Into<Keymap>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = workspace_with(cx, keys);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        model.rooms.clear();
        for key in 1..=3 {
            model.rooms.push_back(entry(key, false));
        }
        cx.notify();
    });
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let group = ws.layout.focus();
        for (room, at) in [(2, 1), (3, 2)] {
            let facts = ws.room_facts(0, RoomKey(room)).expect("it is listed");
            ws.edit(window, cx, |l| l.insert(facts, group, at));
        }
    });
    cx.run_until_parked();
    press(cx, tab_key(1).as_str());
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    assert_eq!(reading(&workspace, cx), Some(1));
    (workspace, cx)
}

/// The key of the tab at place `nth`.
fn tab_key(nth: usize) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "alt"
    };
    format!("{modifier}-{nth}")
}

/// The room shown, and the part of it that has the keys.
fn at(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Option<u64>, Option<TabKeys>) {
    let room = reading(workspace, cx);
    let keys = cx.update(|window, cx| {
        let ws = workspace.read(cx);
        ws.keys_now(ws.layout.focused_panel(), window, cx)
    });
    (room, keys)
}

/// Where the tab of `room` is drawn, or its close button.
fn tab_of(
    workspace: &Entity<Workspace>,
    room: u64,
    part: &str,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let panel = panel_of(workspace, room, cx).raw();
    drawn(cx, &format!("kyubi.tab.{panel}{part}"), part)
}

/// Goes to the messages of the shown room, as `escape` in its composer does.
fn read(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    press(cx, "escape");
    assert_eq!(at(workspace, cx).1, Some(TabKeys::Messages));
}

/// Whoever types in one room and shows another tab types there: by the keys
/// that step, by those that name a tab, and by a click.
#[gpui::test]
fn who_types_types_on(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    let types = |room| (Some(room), Some(TabKeys::Typing));
    cx.simulate_input("one");
    press(cx, "ctrl-tab");
    assert_eq!(at(&workspace, cx), types(2));
    cx.simulate_input("two");
    press(cx, "ctrl-shift-tab");
    assert_eq!(at(&workspace, cx), types(1));
    press(cx, &tab_key(3));
    assert_eq!(at(&workspace, cx), types(3));
    let second = tab_of(&workspace, 2, "", cx);
    click(cx, second);
    assert_eq!(at(&workspace, cx), types(2));
    cx.simulate_input(" and more");
    let drafts = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .iter()
            .filter_map(|p| ws.composers.get(&p.raw()))
            .map(|c| c.read(cx).value().to_string())
            .filter(|d| !d.is_empty())
            .collect::<Vec<_>>()
    });
    assert_eq!(drafts, ["one", "two and more"]);
    // The tab that is shown already keeps the keys where they are.
    let second = tab_of(&workspace, 2, "", cx);
    click(cx, second);
    assert_eq!(at(&workspace, cx), types(2));
}

/// Whoever reads the messages reads on, so that a key such as `g t` can be
/// pressed again and types nothing.
#[gpui::test]
fn who_reads_reads_on(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    let reads = |room| (Some(room), Some(TabKeys::Messages));
    read(&workspace, cx);
    press(cx, "g t");
    assert_eq!(at(&workspace, cx), reads(2));
    press(cx, "g t");
    assert_eq!(at(&workspace, cx), reads(3));
    press(cx, &tab_key(1));
    assert_eq!(at(&workspace, cx), reads(1));
    let second = tab_of(&workspace, 2, "", cx);
    click(cx, second);
    assert_eq!(at(&workspace, cx), reads(2));
}

/// Closing the shown tab shows another, where the keys are as they were; one
/// that closes behind it leaves them alone. Every way to close does it.
#[gpui::test]
fn a_close_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    let types = |room| (Some(room), Some(TabKeys::Typing));
    let third = tab_of(&workspace, 3, "", cx);
    cx.simulate_mouse_down(third, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(third, MouseButton::Middle, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(at(&workspace, cx), types(1), "a middle click behind it");
    press(cx, "secondary-w");
    assert_eq!(at(&workspace, cx), types(2), "the shown one");
}

#[gpui::test]
fn a_close_button_and_the_menu_keep_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    let types = |room| (Some(room), Some(TabKeys::Typing));
    let close = tab_of(&workspace, 3, ".close", cx);
    click(cx, close);
    assert_eq!(at(&workspace, cx), types(1), "the button of one behind");
    let second = tab_of(&workspace, 2, "", cx);
    right_click(cx, second);
    press(cx, "escape");
    assert_eq!(at(&workspace, cx), types(1), "a menu that closes");
    let close = tab_of(&workspace, 1, ".close", cx);
    click(cx, close);
    assert_eq!(at(&workspace, cx), types(2), "the shown one's");
}

#[gpui::test]
fn closing_the_others_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    run(cx, actions::CloseOtherTabs);
    assert_eq!(at(&workspace, cx), (Some(1), Some(TabKeys::Typing)));
}

/// The list of all tabs (D962) leads to one as its tab does, by the keys and
/// by a click, though the list had the keys itself.
#[gpui::test]
fn the_list_of_tabs_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    run(cx, actions::ListTabs);
    press(cx, "down enter");
    let typing = Some(TabKeys::Typing);
    assert_eq!(at(&workspace, cx), (Some(2), typing));
    run(cx, actions::ListTabs);
    let third = panel_of(&workspace, 3, cx).raw();
    pick(cx, &format!("tab.{third}"));
    assert_eq!(at(&workspace, cx), (Some(3), typing));
}

/// A pinned tab (D963) that stays keeps the keys, and so does what is typed
/// after "Close other tabs".
#[gpui::test]
fn a_pinned_tab_that_stays_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    let types = (Some(1), Some(TabKeys::Typing));
    run(cx, actions::panel::TogglePin { panel: None });
    assert_eq!(at(&workspace, cx), types, "pinned");
    press(cx, "secondary-w");
    assert_eq!(at(&workspace, cx), types, "it did not close");
    run(cx, actions::CloseOtherTabs);
    assert_eq!(at(&workspace, cx), types, "the others closed");
}

/// A tab that is no conversation has no such place: the next conversation
/// has the keys where they were before it, and with nothing before it, in
/// the composer.
#[gpui::test]
fn a_view_between_does_not_change_it(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    run(cx, actions::OpenSettings);
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
    };
    let settings = focused(cx);
    let go = |cx: &mut VisualTestContext, room| {
        let panel = panel_of(&workspace, room, cx).raw();
        run(cx, actions::ActivatePanel { panel });
        at(&workspace, cx)
    };
    // Opened, and not gone to as a tab: nothing before it.
    assert_eq!(go(cx, 1), (Some(1), Some(TabKeys::Typing)));
    read(&workspace, cx);
    run(cx, actions::ActivatePanel { panel: settings });
    assert_eq!(focused(cx), settings);
    assert_eq!(go(cx, 2), (Some(2), Some(TabKeys::Messages)));
    workspace.update_in(cx, Workspace::focus_composer);
    run(cx, actions::ActivatePanel { panel: settings });
    assert_eq!(go(cx, 3), (Some(3), Some(TabKeys::Typing)));
}

/// The members at the side have the keys in the next tab too, where it has
/// a list; else its composer does.
#[gpui::test]
fn the_list_at_the_side_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    for nth in [1, 2] {
        press(cx, &tab_key(nth));
        run(cx, members::FocusMembers);
    }
    assert_eq!(at(&workspace, cx), (Some(2), Some(TabKeys::List)));
    press(cx, &tab_key(1));
    assert_eq!(at(&workspace, cx), (Some(1), Some(TabKeys::List)));
    press(cx, &tab_key(3));
    assert_eq!(at(&workspace, cx), (Some(3), Some(TabKeys::Typing)));
    // The keys were in the composer there, so they go to the next one.
    press(cx, &tab_key(1));
    assert_eq!(at(&workspace, cx), (Some(1), Some(TabKeys::Typing)));
}

/// With Vim's keys the mode goes along: Insert types on whatever mode the
/// other composer was left in, and from Normal no key types by surprise.
#[gpui::test]
fn the_mode_goes_along(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, Keymap::vim(KeymapPreset::Kyubi));
    let room = |room, keys| (Some(room), Some(keys));
    cx.simulate_input("one");
    press(cx, "ctrl-tab");
    assert_eq!(at(&workspace, cx), room(2, TabKeys::Typing));
    cx.simulate_input("two");
    press(cx, "escape");
    assert_eq!(at(&workspace, cx), room(2, TabKeys::Commands));
    // Room 1 was left in Insert, and room 3 never written in.
    press(cx, "ctrl-shift-tab");
    assert_eq!(at(&workspace, cx), room(1, TabKeys::Commands));
    press(cx, &tab_key(3));
    assert_eq!(at(&workspace, cx), room(3, TabKeys::Commands));
    press(cx, "i");
    assert_eq!(at(&workspace, cx), room(3, TabKeys::Typing));
    // Room 2 was left in Normal.
    press(cx, "ctrl-shift-tab");
    assert_eq!(at(&workspace, cx), room(2, TabKeys::Typing));
    cx.simulate_input("!");
    let draft = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.composers[&panel].read(cx).value().to_string()
    });
    assert_eq!(draft.replace('!', ""), "two");
    assert!(draft.contains('!'));
}

/// A dialog that is open in a room keeps the keys there.
#[gpui::test]
fn a_dialog_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = tabs(cx, KeymapPreset::Kyubi);
    run(cx, invite::Open);
    let dialog = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel();
            (
                ws.invites.is_open(panel.raw()),
                ws.composer_has_keys(panel, window, cx),
            )
        })
    };
    assert_eq!(dialog(cx), (true, false));
    press(cx, "ctrl-tab");
    assert_eq!(at(&workspace, cx).0, Some(2));
    press(cx, "ctrl-shift-tab");
    assert_eq!(dialog(cx), (true, false));
}

/// The design's sentences, over every case (D964). The expected part is
/// built from what the tab has, in the order the design names, not as the
/// core's code finds it.
#[test]
fn the_rule_over_every_case() {
    let flags = [false, true];
    for left in EVERY {
        for modes in flags {
            for (messages, composer, list) in flags
                .iter()
                .flat_map(|m| flags.map(|c| (*m, c)))
                .flat_map(|(m, c)| flags.map(|l| (m, c, l)))
            {
                let tab = TabParts {
                    messages,
                    composer,
                    list,
                };
                let writes = if modes {
                    TabKeys::Commands
                } else {
                    TabKeys::Typing
                };
                // What the tab has, best first.
                let mut has = Vec::new();
                has.extend(match left {
                    Some(TabKeys::List) if !list => None,
                    Some(TabKeys::Typing | TabKeys::Commands) if !composer => None,
                    Some(TabKeys::Commands) if !modes => None,
                    same => same,
                });
                has.extend(composer.then_some(writes));
                has.push(TabKeys::Messages);
                let expected = messages.then(|| has[0]);
                assert_eq!(keys_given(left, modes, tab), expected, "{left:?} {modes}");
                for now in EVERY {
                    let conversation = messages && composer;
                    let went_to_its_list = now == Some(TabKeys::List);
                    let expected = match left {
                        Some(before) if !conversation && !went_to_its_list => Some(before),
                        _ => now,
                    };
                    assert_eq!(keys_left(now, left, tab), expected, "{now:?} {left:?}");
                }
            }
        }
    }
}
