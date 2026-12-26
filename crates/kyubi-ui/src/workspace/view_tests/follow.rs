// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator that shows the open room by itself (D453), and the
//! selection that stays on its room when the list changes (D824).

use eyeball_im::VectorDiff;
use gpui::{Entity, ScrollStrategy, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, Tab};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};

use super::super::Workspace;
use super::navigator::{Said, browsing, entry, fill, hearing, take, tree};
use crate::accounts::navigator as nav;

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
/// that is opened, once, and unfolds what the room stands under.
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
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(tab(&ws, cx), Tab::Outside);
    let browsed = take(&heard)
        .into_iter()
        .any(|said| matches!(said, Said::Browse(_)));
    assert!(!browsed);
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
                let scroll = &ws.navigator.scroll;
                scroll.scroll_to_item_strict(110, ScrollStrategy::Bottom);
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
