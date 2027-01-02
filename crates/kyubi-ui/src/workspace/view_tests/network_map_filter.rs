// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What of the network map is shown: only some nodes with their connections,
//! all but the hidden ones, and direct chats as lines (D1290, D1291), with
//! the mouse alone and with the keys alone (D200).

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use kyubi_matrix::account::rows::RoomKey;

use super::super::network_map::NetworkMapSnap;
use super::super::network_map::actions::{
    ClearFilter, FilterNode, NodeArg, NodeKindArg, NumberArg, Open, OpenSelected, OpenSelectedAs,
    SelectNode, SetAccountFilter, SetNumber, ShowRoom, Toggle,
};
use super::super::{PanelKind, Workspace};
use super::network_map::{add_direct_chats, map_snap, setup_two_accounts};
use super::network_map_controls::{place, press};

/// The map of two accounts, each with a direct chat with person 501.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    add_direct_chats(&logs);
    cx.simulate_resize(size(px(1600.), px(1400.)));
    cx.dispatch_action(Open);
    cx.run_until_parked();
    (ws, cx)
}

fn select(kind: NodeKindArg, id: u64, cx: &mut VisualTestContext) {
    cx.dispatch_action(SelectNode { kind, id });
    cx.run_until_parked();
}

/// Spaces, rooms, people and accounts.
const fn counts(snap: &NetworkMapSnap) -> [usize; 4] {
    [snap.spaces, snap.rooms, snap.people, snap.accounts]
}

/// What is there when nothing is left out, with the chats as lines.
const ALL: [usize; 4] = [2, 2, 2, 2];

fn focused(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = ws.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

#[gpui::test]
fn direct_chats_are_lines_then_rooms_then_nothing(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let snap = map_snap(&ws, cx);
    assert_eq!((counts(&snap), snap.people_lines), (ALL, 2));
    assert_eq!(snap.direct_chats, "lines");

    cx.simulate_keystrokes("d");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((counts(&snap), snap.people_lines), ([2, 4, 2, 2], 0));
    assert_eq!(snap.direct_chats, "rooms");

    cx.simulate_keystrokes("d");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((counts(&snap), snap.people_lines), (ALL, 0));
    assert_eq!(snap.direct_chats, "hidden");

    // And with the mouse.
    cx.simulate_keystrokes(",");
    press(place("directs.lines", cx).center(), cx);
    assert_eq!(map_snap(&ws, cx).people_lines, 2);
}

#[gpui::test]
fn a_person_opens_the_direct_chat_of_the_account_that_has_it(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    select(NodeKindArg::Person, 501, cx);
    // Both accounts have a chat with them, so it asks.
    cx.dispatch_action(OpenSelected);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).choosing_account, [1, 2]);
    cx.dispatch_action(OpenSelectedAs { account: 2 });
    cx.run_until_parked();
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(1, RoomKey(230)));

    cx.dispatch_action(Open);
    cx.dispatch_action(SetAccountFilter { account: Some(1) });
    select(NodeKindArg::Person, 501, cx);
    cx.dispatch_action(OpenSelected);
    cx.run_until_parked();
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(130)));

    // One without a direct chat has nothing to open.
    cx.dispatch_action(Open);
    select(NodeKindArg::Person, 502, cx);
    let before = focused(&ws, cx);
    cx.dispatch_action(OpenSelected);
    cx.run_until_parked();
    assert_eq!(focused(&ws, cx), before);
}

#[gpui::test]
fn the_keys_narrow_the_map_and_widen_it_again(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    select(NodeKindArg::Room, 102, cx);
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    // Its space, its account and the person who writes there.
    assert_eq!((counts(&snap), snap.chosen), ([1, 1, 1, 1], 1));
    assert!(snap.selected.is_some_and(|node| node.id == 102));

    // One connection more: the space's other room.
    cx.simulate_keystrokes("c right");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.rooms, snap.connections), (2, 2));
    cx.simulate_keystrokes("shift-left escape");
    cx.run_until_parked();
    assert_eq!(counts(&map_snap(&ws, cx)), [0, 1, 0, 0]);

    // The same key takes it out again.
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((counts(&snap), snap.chosen), (ALL, 0));

    cx.simulate_keystrokes("x");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.rooms, snap.hidden), (1, 1));
    assert!(snap.selected.is_none(), "what is hidden is not selected");
    cx.simulate_keystrokes("shift-x");
    cx.run_until_parked();
    assert_eq!(counts(&map_snap(&ws, cx)), ALL);

    select(NodeKindArg::Space, 11, cx);
    cx.simulate_keystrokes("o shift-o");
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((counts(&snap), snap.connections), (ALL, 1));
}

#[gpui::test]
fn the_mouse_narrows_the_map_and_widens_it_again(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    select(NodeKindArg::Room, 102, cx);
    press(place("inspector.only", cx).center(), cx);
    cx.dispatch_action(FilterNode {
        node: Some(NodeArg {
            kind: NodeKindArg::Space,
            id: 11,
        }),
    });
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.chosen, snap.spaces, snap.rooms), (2, 2, 2));

    // The bar names both, and a press takes one out.
    press(place("filter.chosen.0", cx).center(), cx);
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.chosen, snap.spaces, snap.rooms), (1, 1, 1));
    press(place("filter.clear", cx).center(), cx);
    assert_eq!(counts(&map_snap(&ws, cx)), ALL);

    select(NodeKindArg::Person, 501, cx);
    press(place("inspector.hide", cx).center(), cx);
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.people, snap.people_lines), (1, 0));
    press(place("filter.hidden", cx).center(), cx);
    assert_eq!(counts(&map_snap(&ws, cx)), ALL);
}

#[gpui::test]
fn a_narrowed_map_shows_what_it_is_asked_to(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    select(NodeKindArg::Room, 102, cx);
    cx.simulate_keystrokes("x");
    select(NodeKindArg::Space, 11, cx);
    cx.simulate_keystrokes("o");
    cx.dispatch_action(SetNumber {
        number: NumberArg::Connections,
        to: 0,
    });
    cx.run_until_parked();
    assert_eq!(counts(&map_snap(&ws, cx)), [1, 0, 0, 0]);

    cx.dispatch_action(ShowRoom { space: Some(102) });
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.chosen, snap.hidden), (2, 0));
    assert!(snap.selected.is_some_and(|node| node.id == 102));

    // A direct chat that is a line is found at the person it is with.
    cx.dispatch_action(ClearFilter);
    cx.dispatch_action(ShowRoom { space: Some(130) });
    cx.run_until_parked();
    let found = map_snap(&ws, cx).selected.expect("a person");
    assert_eq!((found.kind, found.id), ("person", 501));
}

#[gpui::test]
fn a_closed_map_keeps_what_it_was_narrowed_to(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    select(NodeKindArg::Room, 102, cx);
    cx.simulate_keystrokes("o d");
    cx.run_until_parked();
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    assert_eq!((snap.chosen, snap.direct_chats), (1, "rooms"));
    assert_eq!(snap.rooms, 1);
}

/// Everybody who is chosen is there though the limits are for fewer people
/// (D1298), and goes by the limits again once they aren't chosen.
#[gpui::test]
fn the_limits_leave_out_nobody_who_is_chosen(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| {
        ws.network_map.max_people_per_room = 1;
        ws.network_map.max_people_total = 1;
        ws.rebuild_network_map_graph(cx);
    });
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 1);
    // One person who is both chosen and selected makes room for one.
    let node = Some(NodeArg {
        kind: NodeKindArg::Person,
        id: 501,
    });
    cx.dispatch_action(FilterNode { node });
    select(NodeKindArg::Person, 501, cx);
    cx.dispatch_action(SetNumber {
        number: NumberArg::Connections,
        to: 5,
    });
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 1);
    cx.dispatch_action(ClearFilter);
    cx.run_until_parked();
    for id in [501, 502] {
        let kind = NodeKindArg::Person;
        cx.dispatch_action(FilterNode {
            node: Some(NodeArg { kind, id }),
        });
    }
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 2);
    cx.dispatch_action(ClearFilter);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 1);
}
