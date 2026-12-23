// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hand-drawn workspaces for where a thread opens, from ui-and-keyboard.md,
//! [Threads beside their timeline](../../../../docs/ui-and-keyboard.md#threads-beside-their-timeline)
//! and D330: the first thread of a timeline gets a group to the right of
//! the timeline's, which becomes its thread place, and covers no other
//! conversation.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    Axis, Dest, Direction, EditError, FilterPair, Layout, Link, NodeId, OpenKind, PanelId, Region,
    Side,
};

use super::refusals::{alone, deepest, is_collapsed, navigation, two};
use super::{facts, picture, tabs, timeline};

/// Two rooms side by side, `[room, other]`; the first is focused.
fn two_rooms() -> (Layout, PanelId, NodeId, NodeId) {
    let (mut layout, left, right) = two();
    let old = tabs(&layout, left)[0];
    let room = layout.insert(timeline(50), left, 0).unwrap();
    layout.close(old).unwrap();
    layout.focus_group(left).unwrap();
    (layout, room, left, right)
}

fn thread_place(layout: &Layout, room: PanelId) -> Option<NodeId> {
    layout.links().iter().find_map(|l| match l {
        Link::Target { from, to } if *from == room => Some(*to),
        _ => None,
    })
}

#[test]
fn a_first_thread_stands_between_its_room_and_the_next() {
    let (mut layout, room, left, right) = two_rooms();
    let other = tabs(&layout, right);
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(thread).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [left, place, right]);
    assert_eq!(tabs(&layout, place), [thread]);
    assert_eq!(tabs(&layout, left), [room]);
    assert_eq!(tabs(&layout, right), other, "the other room is not covered");
    assert_eq!(layout.focused_panel(), thread);
    assert_eq!(thread_place(&layout, room), Some(place));
    assert_eq!(layout.links().len(), 1);
}

/// One key press is one undo step: the thread and its place go together.
#[test]
fn one_undo_takes_the_thread_and_its_place_back() {
    let (mut layout, room, _, _) = two_rooms();
    let panels = layout.panels();
    layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    layout.undo().unwrap();
    assert_eq!(layout.panels(), panels);
    assert_eq!(layout.links(), []);
    assert_eq!(layout.reading_order(Region::Centre).len(), 2);
}

#[test]
fn a_collapsed_neighbour_stays_a_strip() {
    let (mut layout, room, _, right) = two_rooms();
    layout.collapse(right).unwrap();
    layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert!(is_collapsed(&layout, right));
}

#[test]
fn the_next_thread_takes_the_first_ones_place() {
    let (mut layout, room, left, right) = two_rooms();
    let first = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(first).unwrap();
    layout.focus_group(left).unwrap();
    let second = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    assert_eq!(tabs(&layout, place), [second]);
    assert_eq!(layout.reading_order(Region::Centre), [left, place, right]);
    assert_eq!(thread_place(&layout, room), Some(place));
}

/// "If `q` closes the thread panel and the group goes with it, the thread
/// place is cleared, so the next `t` makes the split again."
#[test]
fn after_the_thread_is_closed_the_next_one_splits_again() {
    let (mut layout, room, left, right) = two_rooms();
    let first = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    layout.close(first).unwrap();
    assert_eq!(thread_place(&layout, room), None);
    let next = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    let place = layout.group_of(next).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [left, place, right]);
}

/// A thread the user moved to a dock is focused there, and the dock does
/// not become the place of the timeline's next threads.
#[test]
fn an_open_thread_is_focused_and_makes_no_place() {
    let (mut layout, room, left, right) = two_rooms();
    let thread = layout.insert(timeline(51), left, 1).unwrap();
    layout
        .move_panel(thread, Dest::Region(Region::Left))
        .unwrap();
    layout.focus_group(left).unwrap();
    let found = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(found, thread);
    assert_eq!(layout.focused_panel(), thread);
    assert_eq!(layout.links(), []);

    let next = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    let place = layout.group_of(next).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [left, place, right]);
}

/// "A timeline in a dock has no thread place unless the user links one."
#[test]
fn a_docked_timeline_opens_threads_in_the_centre_and_gets_no_place() {
    let (mut layout, centre, _) = alone();
    let room = layout.insert(timeline(50), centre, 1).unwrap();
    layout.move_panel(room, Dest::Region(Region::Left)).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(thread), Some(centre));
    assert_eq!(layout.links(), []);
}

#[test]
fn a_linked_group_is_the_thread_place() {
    let (mut layout, room, _, right) = two_rooms();
    let link = Link::Target {
        from: room,
        to: right,
    };
    layout.link(link, FilterPair::Supported).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(thread), Some(right));
    assert_eq!(layout.links(), [link]);
}

/// The user may give a docked timeline a thread place by hand.
#[test]
fn a_docked_timeline_uses_the_place_the_user_linked() {
    let (mut layout, _, left, right) = two_rooms();
    let room = layout.insert(timeline(50), left, 1).unwrap();
    layout.move_panel(room, Dest::Region(Region::Left)).unwrap();
    let link = Link::Target {
        from: room,
        to: right,
    };
    layout.link(link, FilterPair::Supported).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(thread), Some(right));
    assert_eq!(layout.links(), [link]);
}

#[test]
fn a_refused_thread_makes_no_place() {
    let (mut layout, room, _, _) = two_rooms();
    let other = layout.panels().into_iter().find(|p| *p != room).unwrap();
    let before = picture(&layout);
    // Only a timeline opens a thread.
    let refusal = layout
        .open(other, timeline(51), OpenKind::Thread)
        .unwrap_err();
    assert_eq!(refusal, EditError::NotNavigation);
    assert_eq!(picture(&layout), before);
    assert_eq!(layout.links(), []);
}

/// Where no split fits (Q631, as built): a tab of the timeline's own group.
#[test]
fn a_thread_with_no_room_beside_its_timeline_is_a_tab() {
    let (mut layout, group, axis) = deepest();
    assert_eq!(axis, Axis::Horizontal, "a group to the right does not fit");
    let room = layout.insert(timeline(50), group, 0).unwrap();
    let first = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(first), Some(group));
    assert_eq!(layout.focused_panel(), first);
    assert_eq!(layout.links(), []);
    let second = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(second), Some(group));
    assert!(layout.facts(first).is_none(), "in place of the earlier one");
}

/// `threads.open_in = "tab"` with `threads.tab_replaces` off: "the thread is
/// another tab", and still never a second panel of one thread, nor one in a
/// dock.
#[test]
fn threads_as_tabs_that_replace_nothing() {
    let (mut layout, room, left, _) = two_rooms();
    let first = layout.open_thread_tab(room, timeline(51), false).unwrap();
    assert_eq!(tabs(&layout, left), [room, first]);
    assert_eq!(layout.focused_panel(), first);
    layout.activate(left, 0).unwrap();
    let second = layout.open_thread_tab(room, timeline(52), false).unwrap();
    assert_eq!(tabs(&layout, left), [room, second, first]);
    assert_eq!(layout.focused_panel(), second);
    assert_eq!(layout.links(), []);

    layout.activate(left, 0).unwrap();
    let again = layout.open_thread_tab(room, timeline(51), false).unwrap();
    assert_eq!(again, first);
    assert_eq!(tabs(&layout, left).len(), 3);

    let (mut layout, centre, _) = alone();
    let room = layout.insert(timeline(50), centre, 1).unwrap();
    layout.move_panel(room, Dest::Region(Region::Left)).unwrap();
    let thread = layout.open_thread_tab(room, timeline(51), false).unwrap();
    assert_eq!(layout.group_of(thread), Some(centre));
}

/// Repair: a link to a closed group moves to the bottom right group of the
/// sibling before it, which touched the closed one, and not to the group
/// that is last in reading order.
#[test]
fn a_repaired_link_names_the_group_that_touched_the_closed_one() {
    // `[[a / b] | c]` over `closed`.
    let (mut layout, a, _) = alone();
    let rooms = layout.insert(navigation(60), a, 1).unwrap();
    layout
        .split(a, Axis::Vertical, Side::After, facts(20))
        .unwrap();
    let closed = layout.focus();
    layout
        .split(a, Axis::Horizontal, Side::After, facts(21))
        .unwrap();
    let c = layout.focus();
    layout
        .split(a, Axis::Vertical, Side::After, facts(22))
        .unwrap();
    let b = layout.focus();
    assert_eq!(layout.reading_order(Region::Centre), [a, c, b, closed]);
    let link = Link::Target {
        from: rooms,
        to: closed,
    };
    layout.link(link, FilterPair::Supported).unwrap();
    layout.close_group(closed).unwrap();
    assert_eq!(thread_place(&layout, rooms), Some(c));
}

/// Direction is only a name here: the place is to the right, whatever the
/// split the timeline's group stands in.
#[test]
fn a_thread_place_is_to_the_right_in_a_stack_too() {
    let (mut layout, upper, _) = alone();
    let room = layout.insert(timeline(50), upper, 1).unwrap();
    let lower = layout.insert(facts(11), upper, 2).unwrap();
    layout
        .move_panel(lower, Dest::Beside(upper, Direction::Down))
        .unwrap();
    let below = layout.group_of(lower).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(thread).unwrap();
    // Side by side above, so the place comes before the group below.
    assert_eq!(layout.reading_order(Region::Centre), [upper, place, below]);
}
