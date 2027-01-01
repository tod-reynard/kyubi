// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator that shows the open room by itself (D453, D1321), and the
//! selection that stays on its room when the list changes (D824).

use eyeball_im::VectorDiff;
use gpui::{Entity, ScrollStrategy, TestAppContext, VisualTestContext, point};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, Tab};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::super::{PanelKind, ViewKind, Workspace, node_name};
use super::navigator::{Said, browsing, entry, fill, hearing, settings, take, tree};
use crate::accounts::navigator as nav;
use crate::settings::SettingsGlobal;

const WORK: Tab = Tab::Space(RoomKey(10));

/// Turns the option on or off, as a read of the settings does.
fn ask(ws: &Entity<Workspace>, cx: &mut VisualTestContext, on: bool) {
    ws.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator.follow_open_room = on;
        }
        cx.notify();
    });
    cx.run_until_parked();
}

fn open(ws: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

fn tab(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Tab {
    cx.update(|_, cx| ws.read(cx).nav.tab)
}

/// The selected row, as the tree shows it.
fn selected(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    let (rows, at) = tree(ws, cx);
    at.and_then(|at| rows.get(at).cloned())
}

/// Off, the navigator stays where the user left it. On, it goes to each room
/// that is opened, and unfolds what the room stands under. Who looks elsewhere
/// is left there until the focus comes back to the room.
#[gpui::test]
fn the_navigator_goes_to_the_room_that_is_opened(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (ws, cx) = browsing(cx, handle);
    ws.update(cx, |ws, cx| ws.set_fold(RoomKey(13), true, cx));
    open(&ws, cx, 2);
    assert_eq!(tab(&ws, cx), WORK, "nobody asked for it");

    ask(&ws, cx, true);
    assert_eq!(tab(&ws, cx), Tab::Outside);
    fill(&ws, cx);
    assert_eq!(selected(&ws, cx).as_deref(), Some("bob"));

    open(&ws, cx, 23);
    fill(&ws, cx);
    assert_eq!(tab(&ws, cx), WORK);
    assert_eq!(selected(&ws, cx).as_deref(), Some("    kernel"));

    // The user looks elsewhere, and is left there.
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
    fill(&ws, cx);
    take(&heard);
    for _ in 0..3 {
        ws.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    cx.dispatch_action(crate::actions::OpenSettings);
    cx.run_until_parked();
    assert_eq!(tab(&ws, cx), Tab::Outside);
    let browsed = take(&heard)
        .into_iter()
        .any(|said| matches!(said, Said::Browse(_)));
    assert!(!browsed);
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    fill(&ws, cx);
    assert_eq!(tab(&ws, cx), WORK, "the focus came back to the room");
    assert_eq!(selected(&ws, cx).as_deref(), Some("    kernel"));
}

/// Presses the middle of the element with this debug selector.
fn press(cx: &mut VisualTestContext, name: &'static str) {
    let at = cx.debug_bounds(name).expect("it is drawn").center();
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// D1321, with the mouse alone and with the keyboard alone: in the navigator
/// the user looks at other tabs for as long as they like, and back in the
/// room the navigator shows it again, unless the option is off.
#[gpui::test]
fn back_in_the_room_the_navigator_shows_it_again(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    open(&ws, cx, 23);
    let (navigator, room) = cx.update(|_, cx| {
        let ws = ws.read(cx);
        let panels = ws.layout.panels();
        let of = |kind| panels.iter().copied().find(|p| ws.panel_kind(*p) == kind);
        let navigator = of(PanelKind::View(ViewKind::Navigator)).expect("a navigator");
        (navigator.raw(), ws.layout.focused_panel().raw())
    });
    let go = |cx: &mut VisualTestContext, panel: u64, mouse: bool| {
        if mouse {
            let group = cx.update(|_, cx| {
                let layout = &ws.read(cx).layout;
                let of = layout.panels().into_iter().find(|p| p.raw() == panel);
                of.and_then(|p| layout.group_of(p))
                    .expect("it is in a group")
            });
            let name: &'static str = format!("group-{}", node_name(group)).leak();
            let bounds = cx.debug_bounds(name).expect("it is drawn");
            // Under the rows, where a press does nothing but take the focus.
            let at = bounds.origin + point(bounds.size.width * 0.9, bounds.size.height * 0.8);
            cx.simulate_click(at, gpui::Modifiers::none());
            cx.run_until_parked();
        } else {
            ws.update_in(cx, |ws, window, cx| ws.activate_panel(panel, window, cx));
            cx.run_until_parked();
        }
    };
    for (on, mouse) in [(false, false), (true, false), (true, true)] {
        ask(&ws, cx, on);
        go(cx, room, mouse);
        fill(&ws, cx);
        go(cx, navigator, mouse);
        ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
        fill(&ws, cx);
        assert_eq!(tab(&ws, cx), Tab::Outside, "left alone: {on} {mouse}");
        go(cx, room, mouse);
        fill(&ws, cx);
        let there = if on { WORK } else { Tab::Outside };
        assert_eq!(tab(&ws, cx), there, "{on} {mouse}");
        // A tab shown from within the room stays on the way into the
        // navigator too.
        ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
        fill(&ws, cx);
        go(cx, navigator, mouse);
        fill(&ws, cx);
        assert_eq!(tab(&ws, cx), Tab::Outside, "left alone: {on} {mouse}");
        go(cx, room, mouse);
        fill(&ws, cx);
    }
    assert_eq!(selected(&ws, cx).as_deref(), Some("    kernel"));
}

/// D1321: the button is a switch. A press turns the option on and shows the
/// open room, the next one turns it off, and so does the key.
#[gpui::test]
fn the_button_is_a_switch(cx: &mut TestAppContext) {
    let name = format!("kyubi-follow-{}", AcctId::new_random());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).expect("a folder");
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    cx.update(|_, cx| {
        let mut store = settings(&dir);
        for model in &ws.read(cx).accounts {
            store.set_account(
                &model.acct.to_string(),
                kyubi_settings::store::AccountInfo {
                    profile: model.profile.clone(),
                    network: model.policy,
                },
            );
        }
        cx.set_global(SettingsGlobal(store));
    });
    open(&ws, cx, 23);
    let p = cx.update(|_, cx| {
        let ws = ws.read(cx);
        let mut panels = ws.layout.panels().into_iter();
        let navigator = panels.find(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Navigator));
        navigator.expect("a navigator").raw()
    });
    let button: &'static str = format!("kyubi.panel.navigator.{p}.follow").leak();
    for by_key in [false, true] {
        for on in [true, false] {
            ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
            fill(&ws, cx);
            if by_key {
                cx.simulate_keystrokes("space n a");
                cx.run_until_parked();
            } else {
                press(cx, button);
            }
            fill(&ws, cx);
            let now = cx.update(|_, cx| ws.read(cx).nav_style().follow_open_room);
            assert_eq!(now, on, "{by_key}");
            let there = if on { WORK } else { Tab::Outside };
            assert_eq!(tab(&ws, cx), there, "{by_key} {on}");
        }
    }
    let _left_behind = std::fs::remove_dir_all(&dir);
}

/// A room listed under two subspaces keeps the row the user chose, and text
/// in the filter is not taken away: the room is shown once it is gone.
#[gpui::test]
fn what_the_user_chose_or_typed_stays(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    ask(&ws, cx, true);
    let rows = tree(&ws, cx).0;
    let last = cx.update(|_, cx| {
        let rows = ws.read(cx).nav_rows();
        rows.iter().rposition(|row| row.room == RoomKey(21))
    });
    let last = last.expect("the room has rows");
    assert!(rows[..last].contains(&rows[last]), "it has two: {rows:?}");
    ws.update(cx, |ws, cx| ws.select_nav_row(last, cx));
    cx.dispatch_action(crate::actions::OpenNavigator);
    cx.dispatch_action(nav::Open);
    cx.run_until_parked();
    assert_eq!(tree(&ws, cx).1, Some(last));

    cx.dispatch_action(nav::FindRoom);
    cx.simulate_input("e");
    cx.run_until_parked();
    open(&ws, cx, 2);
    assert_eq!(tab(&ws, cx), WORK);
    assert_eq!(cx.update(|_, cx| ws.read(cx).nav_filter(cx)), "e");
    ws.update_in(cx, Workspace::clear_nav_filter);
    cx.run_until_parked();
    assert_eq!(tab(&ws, cx), Tab::Outside);
}

/// Sends the account's rooms outside spaces, in this order.
fn list(ws: &Entity<Workspace>, cx: &mut VisualTestContext, rooms: impl Iterator<Item = u64>) {
    let values: eyeball_im::Vector<RoomEntry> = rooms
        .map(|key| entry(key, &format!("room {key}"), false))
        .collect();
    ws.update(cx, |ws, cx| {
        let whole = |values| vec![VectorDiff::Reset { values }];
        for event in [
            AccountEvent::Spaces(whole(eyeball_im::Vector::new())),
            AccountEvent::SpaceChildren(Vec::new()),
            AccountEvent::Rooms(vec![VectorDiff::Reset {
                values: values.clone(),
            }]),
            AccountEvent::TabRooms {
                tab: Tab::Outside,
                diffs: vec![VectorDiff::Reset { values }],
            },
        ] {
            ws.account_event(0, event, cx);
        }
    });
    cx.run_until_parked();
}

/// Room 3 is open and other rooms get messages, so it sinks from row 2 to
/// row 80 of the list. The selection goes along either way; the list scrolls
/// after it only with the option on, and not once the user scrolled away.
#[gpui::test]
fn the_open_room_stays_in_sight(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).navigator.drawn.clone());
    let sunk = || (1..=2).chain(4..=81).chain([3]).chain(82..=120);
    for (on, away) in [(false, false), (true, false), (true, true)] {
        ask(&ws, cx, on);
        list(&ws, cx, 1..=120);
        open(&ws, cx, 4);
        open(&ws, cx, 3);
        ws.update(cx, |ws, cx| ws.select_nav_row(2, cx));
        cx.run_until_parked();
        assert!(drawn(cx).contains(&2) && !drawn(cx).contains(&80));
        if away {
            ws.update(cx, |ws, cx| {
                let scroll = &ws.navigator.scroll.0;
                scroll.scroll_to_item(110, ScrollStrategy::Bottom);
                cx.notify();
            });
            cx.run_until_parked();
            assert!(!drawn(cx).contains(&2) && !drawn(cx).contains(&80));
        }
        list(&ws, cx, sunk());
        assert_eq!(selected(&ws, cx).as_deref(), Some("room 3"));
        assert_eq!(drawn(cx).contains(&80), on && !away, "{on} {away}");
    }
}

/// D824: the selection stays on its entry whatever changes, and goes to the
/// row that takes its place when the room leaves the list.
#[gpui::test]
fn the_selection_stays_on_its_room(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
    list(&ws, cx, 1..=5);
    ws.update(cx, |ws, cx| ws.select_nav_row(1, cx));
    list(&ws, cx, [5, 4, 3, 2, 1].into_iter());
    assert_eq!(selected(&ws, cx).as_deref(), Some("room 2"));
    // For a moment there are none.
    list(&ws, cx, std::iter::empty());
    list(&ws, cx, 1..=5);
    assert_eq!(selected(&ws, cx).as_deref(), Some("room 2"));
    list(&ws, cx, [1, 3, 4].into_iter());
    assert_eq!(selected(&ws, cx).as_deref(), Some("room 3"));
    list(&ws, cx, [1].into_iter());
    assert_eq!(selected(&ws, cx).as_deref(), Some("room 1"));
}
