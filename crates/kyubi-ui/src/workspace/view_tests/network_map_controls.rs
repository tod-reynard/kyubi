// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The numbers in the controls of the network map, and moving its view,
//! each with the mouse alone and with the keys alone (D1293, D200); and the
//! way to a node from elsewhere in the window.

use std::time::Duration;

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point, px, size,
};

use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::super::Workspace;
use super::super::network_map::actions::{
    EditNumber, NumberArg, Open, ResetLimits, SelectNode, SetAccountFilter, SetNumber, ShowPerson,
    ShowRoom, ToggleControls, TogglePeople,
};
use super::network_map::{map_snap, setup_two_accounts};
use crate::a11y::Pressables;

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};

/// The map with its controls open, in a window that shows them whole.
fn controls(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.simulate_resize(size(px(1600.), px(1400.)));
    cx.dispatch_action(Open);
    cx.dispatch_action(ToggleControls);
    cx.run_until_parked();
    (ws, cx)
}

/// Where the control whose ID ends with `end` is drawn.
pub(super) fn place(end: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        let found = drawn.iter().find(|pressed| pressed.id.ends_with(end));
        found.unwrap_or_else(|| panic!("no {end}")).bounds
    })
}

fn number(ws: &Entity<Workspace>, number: NumberArg, cx: &mut VisualTestContext) -> u32 {
    cx.update(|_, cx| ws.read(cx).map_number(number))
}

pub(super) fn press(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, NONE);
    cx.run_until_parked();
}

#[gpui::test]
fn a_number_is_typed_with_the_mouse_and_with_the_keys(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    let per_room = NumberArg::PeoplePerRoom;

    press(place("cap.room.value", cx).center(), cx);
    cx.simulate_input("1,200");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(number(&ws, per_room, cx), 1200);

    // Escape leaves it as it was; the next escape leaves the numbers.
    cx.simulate_keystrokes("enter");
    cx.simulate_input("7");
    cx.simulate_keystrokes("escape");
    assert_eq!(number(&ws, per_room, cx), 1200);

    // What is no number is refused, and the field stays.
    cx.simulate_keystrokes("enter");
    cx.simulate_input("many");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let typed = cx.update(|_, cx| ws.read(cx).network_map.numbers.typed());
    assert_eq!(typed, Some(per_room));
    assert_eq!(number(&ws, per_room, cx), 1200);

    // A click elsewhere takes what is typed, as far as the range goes.
    cx.dispatch_action(EditNumber {
        number: Some(per_room),
    });
    cx.run_until_parked();
    cx.simulate_input("99999");
    press(place("force.repel.value", cx).center(), cx);
    assert_eq!(number(&ws, per_room, cx), 5000);
}

#[gpui::test]
fn the_keys_walk_step_and_reset_the_numbers(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    cx.dispatch_action(ToggleControls);
    cx.run_until_parked();
    // The first press opens the controls.
    cx.simulate_keystrokes("c right down right");
    cx.run_until_parked();
    assert_eq!(number(&ws, NumberArg::Connections, cx), 2);
    assert_eq!(number(&ws, NumberArg::PeoplePerRoom, cx), 55);
    cx.simulate_keystrokes("down shift-left");
    cx.run_until_parked();
    assert_eq!(number(&ws, NumberArg::PeopleTotal, cx), 1000);
    cx.simulate_keystrokes("x down right right");
    cx.run_until_parked();
    assert_eq!(number(&ws, NumberArg::PeopleTotal, cx), 1500);
    assert_eq!(number(&ws, NumberArg::CenterForce, cx), 150);
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(ResetLimits);
    cx.run_until_parked();
    assert_eq!(number(&ws, NumberArg::PeoplePerRoom, cx), 50);
    // The arrows select nodes again.
    cx.simulate_keystrokes("down");
    assert!(map_snap(&ws, cx).selected.is_some());
}

#[gpui::test]
fn a_held_button_goes_on_and_letting_go_is_no_press(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    let per_room = NumberArg::PeoplePerRoom;
    let more = place("cap.room.inc", cx).center();

    press(more, cx);
    assert_eq!(number(&ws, per_room, cx), 55);

    cx.simulate_mouse_down(more, MouseButton::Left, NONE);
    cx.executor().advance_clock(Duration::from_millis(390));
    cx.run_until_parked();
    assert_eq!(number(&ws, per_room, cx), 55);
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    }
    let held = number(&ws, per_room, cx);
    assert!(held >= 70, "{held}");
    cx.simulate_mouse_up(more, MouseButton::Left, NONE);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(number(&ws, per_room, cx), held);

    // Let go beside it, the next press counts.
    cx.simulate_mouse_down(more, MouseButton::Left, NONE);
    cx.executor().advance_clock(Duration::from_millis(460));
    cx.run_until_parked();
    let beside = more + point(px(0.), px(60.));
    cx.simulate_mouse_move(beside, MouseButton::Left, NONE);
    cx.simulate_mouse_up(beside, MouseButton::Left, NONE);
    let held = number(&ws, per_room, cx);
    press(more, cx);
    assert!(number(&ws, per_room, cx) > held);
}

#[gpui::test]
fn a_slider_is_dragged_from_end_to_end(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    for (end, number_arg, [least, most]) in [
        ("cap.room.slider", NumberArg::PeoplePerRoom, [0, 5000]),
        ("force.repel.slider", NumberArg::RepelForce, [20, 300]),
    ] {
        let track = place(end, cx);
        cx.simulate_mouse_down(track.center(), MouseButton::Left, NONE);
        cx.run_until_parked();
        let middle = number(&ws, number_arg, cx);
        assert!(least < middle && middle < most, "{middle}");
        // Past its ends, and off its line.
        for (x, to) in [
            (track.right() + px(40.), most),
            (track.left() - px(40.), least),
        ] {
            let at = point(x, track.bottom() + px(30.));
            cx.simulate_mouse_move(at, MouseButton::Left, NONE);
            cx.run_until_parked();
            assert_eq!(number(&ws, number_arg, cx), to);
        }
        let left = point(track.left() - px(40.), track.center().y);
        cx.simulate_mouse_up(left, MouseButton::Left, NONE);
        cx.simulate_mouse_move(track.center(), None, NONE);
        cx.run_until_parked();
        assert_eq!(number(&ws, number_arg, cx), least);
    }
}

#[gpui::test]
fn taking_hold_of_a_slider_changes_nothing(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    for (what, end) in [
        (NumberArg::RepelForce, "force.repel"),
        (NumberArg::PeopleTotal, "cap.total"),
    ] {
        for to in [150, 75, 40] {
            cx.dispatch_action(SetNumber { number: what, to });
            cx.run_until_parked();
            let track = place(&format!("{end}.slider"), cx);
            // The thumb is where its number is: find it by its effect.
            let (least, most) = match what {
                NumberArg::RepelForce => (20, 300),
                _ => (0, 20_000),
            };
            let curved = what == NumberArg::PeopleTotal;
            let at = kyubi_core::map_controls::place_of(to, least, most, curved);
            let share = f32::from(u16::try_from(at).expect("small")) / 1000.;
            let thumb = px(8.);
            let inner = track.size.width - px(4.) - thumb;
            let x = track.left() + px(2.) + thumb * 0.5 + inner * share;
            press(point(x, track.center().y), cx);
            assert_eq!(number(&ws, what, cx), to, "{what:?}");
        }
    }
}

#[gpui::test]
fn what_is_typed_gives_way_to_a_press(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    cx.dispatch_action(EditNumber {
        number: Some(NumberArg::PeopleTotal),
    });
    cx.run_until_parked();
    cx.simulate_input("200");
    let more = place("cap.total.inc", cx);
    press(more.center(), cx);
    assert_eq!(number(&ws, NumberArg::PeopleTotal, cx), 225);
}

#[gpui::test]
fn nothing_moves_when_a_limit_is_at_its_end(cx: &mut TestAppContext) {
    let (_ws, cx) = controls(cx);
    let ends = [
        "cap.room.dec",
        "cap.room.slider",
        "cap.room.inc",
        "cap.room.value",
        "reset_limits",
    ];
    let before = ends.map(|end| place(end, cx));
    for to in [5000, 0] {
        cx.dispatch_action(SetNumber {
            number: NumberArg::PeoplePerRoom,
            to,
        });
        assert_eq!(ends.map(|end| place(end, cx)), before);
    }
    // The switch of the signals stands under the others, beside the button
    // that plays a sample.
    cx.update(|_, cx| cx.set_reduce_motion(false));
    cx.dispatch_action(SetNumber {
        number: NumberArg::NodeSpacing,
        to: 6,
    });
    let switches = ["layer.people", "layer.signals"].map(|end| place(end, cx));
    assert_eq!(switches[0].left(), switches[1].left());
    assert_eq!(switches[0].right(), switches[1].right());
    assert_eq!(switches[0].size, switches[1].size);
    let play = place("layer.burst", cx);
    assert!(play.right() < switches[1].right() - px(30.));
}

/// Where a node of the map is, in the window.
fn node(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Point<Pixels> {
    use super::super::network_map::actions::NodeKindArg;
    cx.dispatch_action(SelectNode {
        kind: NodeKindArg::Room,
        id: 101,
    });
    cx.run_until_parked();
    cx.update(|_, cx| ws.read(cx).network_node_place().expect("a node"))
}

#[gpui::test]
fn the_view_moves_without_grabbing_a_node(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    cx.dispatch_action(ToggleControls);
    cx.run_until_parked();
    let shift = Modifiers {
        shift: true,
        ..NONE
    };
    for (button, held) in [(MouseButton::Middle, NONE), (MouseButton::Left, shift)] {
        let from = node(&ws, cx);
        let to = from + point(px(50.), px(30.));
        cx.simulate_mouse_down(from, button, held);
        cx.simulate_mouse_move(to, button, held);
        let moved = cx.update(|_, cx| ws.read(cx).network_node_place().expect("a node"));
        cx.simulate_mouse_up(to, button, held);
        cx.run_until_parked();
        let off = moved - to;
        assert!(off.x.abs() < px(1.) && off.y.abs() < px(1.), "{off:?}");
        let selected = map_snap(&ws, cx).selected.expect("still selected");
        assert!(!selected.pinned, "the node was grabbed");
        // A press that moves nothing leaves the selection too.
        cx.simulate_mouse_down(to, button, held);
        cx.simulate_mouse_up(to, button, held);
        assert!(map_snap(&ws, cx).selected.is_some());
    }

    let before = node(&ws, cx);
    cx.simulate_keystrokes("shift-right shift-down");
    let after = cx.update(|_, cx| ws.read(cx).network_node_place().expect("a node"));
    assert!(after.x < before.x && after.y < before.y);
    cx.simulate_keystrokes("shift-left shift-up");
    let back = cx.update(|_, cx| ws.read(cx).network_node_place().expect("a node"));
    assert!((back.x - before.x).abs() < px(1.) && (back.y - before.y).abs() < px(1.));
}

#[gpui::test]
fn arrows_go_to_the_nearest_node(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    cx.dispatch_action(ToggleControls);
    let mut from = node(&ws, cx);
    let mut been = std::collections::HashSet::new();
    for _ in 0..4 {
        let mut led_on = false;
        for (key, x, y) in [
            ("right", 1., 0.),
            ("down", 0., 1.),
            ("left", -1., 0.),
            ("k", 0., -1.),
        ] {
            let before = map_snap(&ws, cx).selected.expect("selected").id;
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            let now = map_snap(&ws, cx).selected.expect("selected").id;
            let to = cx.update(|_, cx| ws.read(cx).network_node_place().expect("a node"));
            if now == before {
                continue;
            }
            led_on = true;
            been.insert(now);
            let (right, down) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
            let ahead = right * x + down * y;
            let aside = (right * y).abs() + (down * x).abs();
            assert!(ahead > 0. && aside <= ahead + 2., "{key}: {ahead} {aside}");
            from = to;
        }
        assert!(led_on, "no arrow leads on from a node");
    }
    assert!(been.len() > 1);
    // With nothing selected a key selects something.
    cx.simulate_keystrokes("escape");
    assert!(map_snap(&ws, cx).selected.is_none());
    cx.simulate_keystrokes("up");
    assert!(map_snap(&ws, cx).selected.is_some());
}

#[gpui::test]
fn a_node_is_found_by_its_name(cx: &mut TestAppContext) {
    let (ws, cx) = controls(cx);
    cx.dispatch_action(ToggleControls);
    let named = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        map_snap(ws, cx).selected.map(|node| node.kind)
    };

    // With the keys alone: what is typed is no key of the map.
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    cx.simulate_input("harness");
    cx.run_until_parked();
    assert_eq!(named(&ws, cx), None);
    cx.simulate_keystrokes("enter");
    assert_eq!(named(&ws, cx), Some("room"));
    let (at, middle) = cx.update(|_, cx| {
        let ws = ws.read(cx);
        let canvas = ws.network_map.canvas_bounds.get();
        (ws.network_node_place().expect("a node"), canvas.center())
    });
    assert!((at.x - middle.x).abs() < px(2.) && (at.y - middle.y).abs() < px(2.));

    // The field is shut, so the map has its keys again.
    cx.simulate_keystrokes("escape");
    assert_eq!(named(&ws, cx), None);

    // Escape shuts the field and selects nothing.
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    cx.simulate_input("harness");
    cx.simulate_keystrokes("escape");
    assert_eq!(named(&ws, cx), None);

    // With the mouse: the button, and a click on what was found.
    press(place("find.toggle", cx).center(), cx);
    cx.simulate_input("matrix");
    press(place("find.item.0", cx).center(), cx);
    assert_eq!(named(&ws, cx), Some("space"));
}

#[gpui::test]
fn a_space_and_a_person_are_shown_in_the_map(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    // What would hide them: the other account's filter, and no people.
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.dispatch_action(TogglePeople);
    cx.run_until_parked();

    cx.dispatch_action(ShowRoom { space: Some(10) });
    cx.run_until_parked();
    let snap = map_snap(&ws, cx);
    let space = snap.selected.expect("a space");
    assert_eq!((space.kind, space.id), ("space", 10));
    assert_eq!(snap.account_filter, None);
    assert!(!snap.show_people, "the people stay hidden for a space");
    let middle = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = ws.read(cx);
            let at = ws.network_node_place().expect("a node");
            let canvas = ws.network_map.canvas_bounds.get();
            let (w, h) = ws.network_canvas_dims();
            let off = at - canvas.origin - point(px(w * 0.5), px(h * 0.5));
            assert!(off.x.abs() < px(2.) && off.y.abs() < px(2.), "{off:?}");
        });
    };
    middle(&ws, cx);

    let show = |user: u64, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            ws.update(cx, |ws, cx| {
                let person = PersonIn {
                    room: RoomKey(101),
                    user: UserKey(user),
                };
                let from = ws.layout.focused_panel();
                ws.show_person((0, person), from, false, window, cx);
            });
        });
        cx.run_until_parked();
        cx.dispatch_action(ShowPerson);
        cx.run_until_parked();
    };
    show(501, cx);
    let snap = map_snap(&ws, cx);
    let person = snap.selected.expect("a person");
    assert_eq!((person.kind, person.id), ("person", 501));
    assert!(snap.show_people);
    middle(&ws, cx);

    // An own account's user is its account.
    show(902, cx);
    let account = map_snap(&ws, cx).selected.expect("an account");
    assert_eq!((account.kind, account.id), ("account", 1));

    // Whom the limits leave out, and whom the map does not know, are said so.
    for (user, why) in [(501, "limits"), (777, "member lists")] {
        cx.dispatch_action(SetNumber {
            number: NumberArg::PeopleTotal,
            to: 0,
        });
        show(user, cx);
        let status = cx.update(|_, cx| ws.read(cx).status.clone());
        let said = format!("{status:?}");
        assert!(said.contains(why), "{said}");
    }
}
