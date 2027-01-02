// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hand-drawn workspaces for where a thread opens, from ui-and-keyboard.md,
//! [Threads beside their timeline](../../../../docs/ui-and-keyboard.md#threads-beside-their-timeline)
//! and D615: the first thread of a timeline opens in the split that is there,
//! where other threads are if there are any, and an unsplit centre is split. Its
//! group becomes the timeline's thread place, which the next room looked at in
//! the timeline's stead goes on with.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    Axis, Dest, Direction, EditError, FilterPair, Layout, Link, NodeId, OpenKind, PanelId, Region,
    Side,
};

use super::frames::row;
use super::refusals::{alone, deepest, navigation, two};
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

/// One room alone in the centre, focused.
fn one_room() -> (Layout, PanelId, NodeId) {
    let (mut layout, group, start) = alone();
    let room = layout.insert(timeline(50), group, 1).unwrap();
    layout.close(start).unwrap();
    layout.focus_group(group).unwrap();
    (layout, room, group)
}

#[test]
fn a_first_thread_splits_a_centre_that_is_not_split() {
    let (mut layout, room, group) = one_room();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(thread).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [group, place]);
    assert_eq!(tabs(&layout, place), [thread]);
    assert_eq!(tabs(&layout, group), [room]);
    assert_eq!(layout.focused_panel(), thread);
    assert_eq!(thread_place(&layout, room), Some(place));
    assert_eq!(layout.links().len(), 1);
}

#[test]
fn a_first_thread_opens_in_the_split_that_is_there() {
    let (mut layout, room, left, right) = two_rooms();
    let other = tabs(&layout, right);
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [left, right]);
    assert_eq!(tabs(&layout, right), [other[0], thread], "a tab beside it");
    assert_eq!(tabs(&layout, left), [room]);
    assert_eq!(layout.focused_panel(), thread);
    assert_eq!(thread_place(&layout, room), Some(right));
    assert_eq!(layout.links().len(), 1);
}

/// Three rooms side by side: the thread goes to the group used last.
#[test]
fn a_first_thread_opens_in_the_split_used_last() {
    for used in [1, 2] {
        let (mut layout, groups) = row(&[3_000, 3_000, 4_000]);
        let room = layout.insert(timeline(50), groups[0], 0).unwrap();
        layout.focus_group(groups[used]).unwrap();
        layout.focus_group(groups[0]).unwrap();
        let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
        assert_eq!(layout.group_of(thread), Some(groups[used]));
        assert_eq!(layout.reading_order(Region::Centre), groups);
    }
}

/// The group that shows threads comes before the one used last, so the
/// threads of several rooms gather in one.
#[test]
fn the_threads_of_two_rooms_gather_in_one_split() {
    let (mut layout, groups) = row(&[3_000, 3_000, 4_000]);
    let one = layout.insert(timeline(50), groups[0], 0).unwrap();
    let two = layout.insert(timeline(60), groups[1], 0).unwrap();
    layout.focus_group(groups[2]).unwrap();
    layout.focus_group(groups[0]).unwrap();
    let first = layout.open(one, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(first), Some(groups[2]));
    layout.focus_group(groups[0]).unwrap();
    layout.focus_group(groups[1]).unwrap();
    let second = layout.open(two, timeline(61), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(second), Some(groups[2]));
    assert!(layout.facts(first).is_some(), "another room's thread stays");
    assert_eq!(layout.reading_order(Region::Centre), groups);
}

/// Reading one room after another, each with a thread, as a click in the
/// navigator does: the next room goes on with the thread place, and one
/// thread tab is all there ever is.
#[test]
fn the_next_room_goes_on_with_the_thread_place() {
    let (mut layout, _, group) = one_room();
    let rooms = layout.insert(navigation(60), group, 1).unwrap();
    layout
        .move_panel(rooms, Dest::Region(Region::Left))
        .unwrap();
    let mut place = None;
    let mut earlier = None;
    for n in 0..3 {
        let room = layout
            .open(rooms, timeline(70 + 2 * n), OpenKind::Preview)
            .unwrap();
        assert_eq!(layout.group_of(room), Some(group));
        assert_eq!(thread_place(&layout, room), place);
        let thread = layout
            .open(room, timeline(71 + 2 * n), OpenKind::Thread)
            .unwrap();
        let shown = layout.group_of(thread).unwrap();
        assert_eq!(tabs(&layout, shown), [thread]);
        assert_eq!(layout.reading_order(Region::Centre), [group, shown]);
        assert!(place.is_none_or(|p| p == shown));
        if let Some(gone) = earlier.replace(thread) {
            assert!(layout.facts(gone).is_none(), "the last room's thread");
        }
        place = Some(shown);
    }
    assert_eq!(layout.links().len(), 1);
}

/// A thread the user kept is not the next room's to replace.
#[test]
fn a_kept_thread_stays_when_the_next_room_opens_one() {
    let (mut layout, _, group) = one_room();
    let rooms = layout.insert(navigation(60), group, 1).unwrap();
    layout
        .move_panel(rooms, Dest::Region(Region::Left))
        .unwrap();
    let room = layout.open(rooms, timeline(70), OpenKind::Preview).unwrap();
    let kept = layout.open(room, timeline(71), OpenKind::Thread).unwrap();
    layout.pin_preview(kept).unwrap();
    let next = layout.open(rooms, timeline(72), OpenKind::Preview).unwrap();
    let thread = layout.open(next, timeline(73), OpenKind::Thread).unwrap();
    let place = layout.group_of(kept).unwrap();
    assert_eq!(tabs(&layout, place), [kept, thread]);
}

/// A view that is no room, such as the settings, takes no thread place over,
/// and the thread that stays is nobody's.
#[test]
fn a_preview_that_is_no_room_takes_no_thread_place() {
    let (mut layout, _, group) = one_room();
    let rooms = layout.insert(navigation(60), group, 1).unwrap();
    layout
        .move_panel(rooms, Dest::Region(Region::Left))
        .unwrap();
    let room = layout.open(rooms, timeline(70), OpenKind::Preview).unwrap();
    let thread = layout.open(room, timeline(71), OpenKind::Thread).unwrap();
    let settings = layout.open(rooms, facts(72), OpenKind::Preview).unwrap();
    assert!(layout.facts(room).is_none());
    assert!(layout.facts(thread).is_some());
    assert_eq!(thread_place(&layout, settings), None);
    assert_eq!(layout.links(), []);
}

/// Back leads to a closed room in the preview's place, which goes on with
/// the thread place as the next room does.
#[test]
fn back_goes_on_with_the_thread_place() {
    let (mut layout, _, group) = one_room();
    let rooms = layout.insert(navigation(60), group, 1).unwrap();
    layout
        .move_panel(rooms, Dest::Region(Region::Left))
        .unwrap();
    for n in [70, 72] {
        layout.open(rooms, timeline(n), OpenKind::Preview).unwrap();
        layout.focus_group(group).unwrap();
    }
    let room = layout.focused_panel();
    let thread = layout.open(room, timeline(73), OpenKind::Thread).unwrap();
    let place = layout.group_of(thread).unwrap();
    layout.focus_group(group).unwrap();
    while layout.facts(room).is_some() {
        layout.jump(true).unwrap().unwrap();
    }
    let back = tabs(&layout, group)[tabs(&layout, group).len() - 1];
    assert_eq!(thread_place(&layout, back), Some(place));
    let next = layout.open(back, timeline(71), OpenKind::Thread).unwrap();
    assert_eq!(tabs(&layout, place), [next]);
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

/// A split that is a strip is drawn in full while the thread in it has focus.
#[test]
fn a_thread_in_a_collapsed_split_is_drawn_in_full() {
    let (mut layout, room, _, right) = two_rooms();
    layout.collapse(right).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(thread), Some(right));
    assert_eq!(layout.focused_panel(), thread);
}

#[test]
fn the_next_thread_takes_the_first_ones_place() {
    let (mut layout, room, left, right) = two_rooms();
    let other = tabs(&layout, right)[0];
    layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    layout.focus_group(left).unwrap();
    let second = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    assert_eq!(tabs(&layout, right), [other, second]);
    assert_eq!(layout.reading_order(Region::Centre), [left, right]);
    assert_eq!(thread_place(&layout, room), Some(right));
}

/// "If `q` closes the thread panel and the group goes with it, the thread
/// place is cleared, so the next `t` makes the split again."
#[test]
fn after_the_thread_is_closed_the_next_one_splits_again() {
    let (mut layout, room, group) = one_room();
    let first = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    layout.close(first).unwrap();
    assert_eq!(thread_place(&layout, room), None);
    let next = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    let place = layout.group_of(next).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [group, place]);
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
    assert_eq!(layout.group_of(next), Some(right));
    assert_eq!(layout.reading_order(Region::Centre), [left, right]);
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

/// Where no further split fits, the ones that are there do.
#[test]
fn a_thread_where_no_split_fits_opens_in_one_that_is_there() {
    let (mut layout, group, axis) = deepest();
    assert_eq!(axis, Axis::Horizontal, "a group to the right does not fit");
    let groups = layout.reading_order(Region::Centre);
    let room = layout.insert(timeline(50), group, 0).unwrap();
    let first = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(first).unwrap();
    assert_ne!(place, group);
    assert_eq!(layout.focused_panel(), first);
    assert_eq!(thread_place(&layout, room), Some(place));
    let second = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(second), Some(place));
    assert!(layout.facts(first).is_none(), "in place of the earlier one");
    assert_eq!(layout.reading_order(Region::Centre), groups);
}

/// `messages.threads.open_in = "tab"` with `messages.threads.tab_replaces` off: "the thread is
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

/// In a stack too the thread opens in the split that is there.
#[test]
fn a_thread_opens_in_the_group_below_in_a_stack() {
    let (mut layout, upper, _) = alone();
    let room = layout.insert(timeline(50), upper, 1).unwrap();
    let lower = layout.insert(facts(11), upper, 2).unwrap();
    layout
        .move_panel(lower, Dest::Beside(upper, Direction::Down))
        .unwrap();
    let below = layout.group_of(lower).unwrap();
    layout.focus_group(upper).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    assert_eq!(layout.group_of(thread), Some(below));
    assert_eq!(layout.reading_order(Region::Centre), [upper, below]);
}
