// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hand-drawn refusals of the layout edits, and calls that have nothing to
//! do. Each expected answer comes from ui-and-keyboard.md's
//! [Edit operations](../../../../docs/ui-and-keyboard.md#edit-operations),
//! not from the specification functions: for each edit a workspace it must
//! carry out and one it must refuse, so a body that always refuses fails
//! here, one that answers `Full` included. The Undo rule there names what
//! pushes an undo entry, so a call that changes none of it must leave
//! `undo` and `redo` as they were.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    AcctRef, Axis, ContextKey, Dest, Direction, EditError, FilterPair, Layout, Link, NodeId,
    NodeView, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, ProfileRef, Region, Side,
    Visibility,
};

use super::{START, facts, picture, tabs, timeline};

pub(super) fn navigation(context: u64) -> PanelFacts {
    PanelFacts {
        role: PanelRole::Navigation,
        ..facts(context)
    }
}

/// A panel of one account.
pub(super) fn of_account(context: u64, account: u32) -> PanelFacts {
    PanelFacts {
        accounts: PanelAccounts::One(AcctRef::new(account)),
        ..facts(context)
    }
}

/// The centre holds one group, with one panel.
pub(super) fn alone() -> (Layout, NodeId, PanelId) {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let group = layout.focus();
    let panel = layout.insert(facts(10), group, 0).unwrap();
    (layout, group, panel)
}

/// Two groups side by side, one panel in each; the second is focused.
pub(super) fn two() -> (Layout, NodeId, NodeId) {
    let (mut layout, left, _) = alone();
    layout
        .split(left, Axis::Horizontal, Side::After, facts(11))
        .unwrap();
    let right = layout.focus();
    (layout, left, right)
}

/// A group beside a split of two groups, one above the other.
pub(super) fn one_beside_two() -> (Layout, NodeId, NodeId, NodeId) {
    let (mut layout, left, upper) = two();
    layout
        .split(upper, Axis::Vertical, Side::After, facts(12))
        .unwrap();
    let lower = layout.focus();
    (layout, left, upper, lower)
}

pub(super) fn root(layout: &Layout, region: Region) -> NodeId {
    layout.root(region).unwrap()
}

pub(super) fn weights(layout: &Layout, split: NodeId) -> Vec<u32> {
    match layout.node(split) {
        Some(NodeView::Split { weights, .. }) => weights,
        _ => Vec::new(),
    }
}

pub(super) fn is_collapsed(layout: &Layout, group: NodeId) -> bool {
    matches!(
        layout.node(group),
        Some(NodeView::TabGroup {
            collapsed: true,
            ..
        })
    )
}

/// The edit is refused with `why`, and nothing changes.
#[track_caller]
fn refused<T: std::fmt::Debug>(
    layout: &mut Layout,
    why: EditError,
    edit: impl FnOnce(&mut Layout) -> Result<T, EditError>,
) {
    let before = picture(layout);
    assert_eq!(edit(layout).unwrap_err(), why);
    assert_eq!(picture(layout), before, "a refused edit changes nothing");
}

/// The edit succeeds with nothing to do: the workspace looks as it did, an
/// edit undone before it can still be redone, and no undo step is added.
/// `edit` finds its own nodes, since an undo renames them.
#[track_caller]
fn does_nothing(mut layout: Layout, edit: impl FnOnce(&mut Layout) -> Result<(), EditError>) {
    layout
        .set_dock_visibility(Region::Bottom, Visibility::Shown)
        .unwrap();
    layout.undo().unwrap();
    assert_eq!(layout.dock_visibility(Region::Bottom), Visibility::Hidden);
    let before = picture(&layout);
    edit(&mut layout).unwrap();
    assert_eq!(picture(&layout), before, "the call had nothing to do");
    layout.redo().unwrap();
    assert_eq!(
        layout.dock_visibility(Region::Bottom),
        Visibility::Shown,
        "the redo step is the one from before the call"
    );
    layout.undo().unwrap();
    assert_eq!(layout.dock_visibility(Region::Bottom), Visibility::Hidden);
}

/// An edit that does change something empties `redo`, so `does_nothing`
/// can fail.
#[test]
fn an_edit_with_something_to_do_empties_redo() {
    let (mut layout, _, _) = two();
    layout
        .set_dock_visibility(Region::Bottom, Visibility::Shown)
        .unwrap();
    layout.undo().unwrap();
    let group = layout.focus();
    layout.collapse(group).unwrap();
    assert_eq!(layout.redo().unwrap_err(), EditError::NothingToUndo);
}

#[test]
fn swap_needs_two_groups_of_one_region() {
    let (mut layout, left, right) = two();
    layout.swap(left, right).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [right, left]);
    refused(&mut layout, EditError::Alone, |l| l.swap(left, left));
    let split = root(&layout, Region::Centre);
    refused(&mut layout, EditError::NotTabGroup, |l| l.swap(left, split));

    let moved = layout.focused_panel();
    let extra = layout.insert(facts(13), left, 0).unwrap();
    layout
        .move_panel(extra, Dest::Region(Region::Left))
        .unwrap();
    let docked = layout.group_of(extra).unwrap();
    refused(&mut layout, EditError::OtherRegion, |l| {
        l.swap(left, docked)
    });

    let gone = layout.group_of(moved).unwrap();
    layout.close_group(gone).unwrap();
    refused(&mut layout, EditError::Stale, |l| l.swap(left, gone));
}

#[test]
fn swapping_with_the_next_group_needs_another() {
    let (mut layout, left, right) = two();
    layout.swap_next(left).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [right, left]);
    // The last one swaps with the one before it.
    layout.swap_next(left).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [left, right]);
    let (mut layout, group, _) = alone();
    refused(&mut layout, EditError::Alone, |l| l.swap_next(group));
}

#[test]
fn a_resize_is_clamped_and_never_refused_for_its_step() {
    let (mut layout, left, _) = two();
    let split = root(&layout, Region::Centre);
    layout.resize(split, 0, 100).unwrap();
    assert_eq!(weights(&layout, split), [5_100, 4_900]);
    layout.resize(split, 0, i64::MAX).unwrap();
    assert_eq!(weights(&layout, split), [9_500, 500]);
    layout.resize(split, 0, i64::MIN).unwrap();
    assert_eq!(weights(&layout, split), [500, 9_500]);
    // The last child has no neighbour after it.
    refused(&mut layout, EditError::OutOfRange, |l| {
        l.resize(split, 1, 100)
    });
    refused(&mut layout, EditError::NotSplit, |l| l.resize(left, 0, 100));
}

#[test]
fn a_split_keeps_one_child_expanded() {
    let (mut layout, group, _) = alone();
    refused(&mut layout, EditError::LastExpanded, |l| l.collapse(group));

    let (mut layout, left, right) = two();
    layout.collapse(left).unwrap();
    refused(&mut layout, EditError::LastExpanded, |l| l.collapse(right));

    // A split beside a group is a child that is not a collapsed group.
    let (mut layout, left, upper, lower) = one_beside_two();
    layout.collapse(upper).unwrap();
    layout.collapse(left).unwrap();
    assert!(is_collapsed(&layout, upper) && is_collapsed(&layout, left));
    refused(&mut layout, EditError::LastExpanded, |l| l.collapse(lower));
}

#[test]
fn only_a_group_in_a_split_rotates_or_flips() {
    let (mut layout, left, right) = two();
    layout.rotate(left, true).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [right, left]);
    layout.flip_axis(left).unwrap();
    let split = root(&layout, Region::Centre);
    assert!(matches!(
        layout.node(split),
        Some(NodeView::Split {
            axis: Axis::Vertical,
            ..
        })
    ));

    let (mut layout, group, _) = alone();
    refused(&mut layout, EditError::NoSplit, |l| l.flip_axis(group));
    refused(&mut layout, EditError::NoSplit, |l| l.rotate(group, true));
}

#[test]
fn the_dock_toggle_needs_a_dock_only_from_the_centre() {
    let (mut layout, centre, _) = alone();
    refused(&mut layout, EditError::NoDock, Layout::toggle_dock_focus);

    let docked = layout.insert(facts(12), centre, 1).unwrap();
    layout
        .move_panel(docked, Dest::Region(Region::Right))
        .unwrap();
    let dock = layout.group_of(docked).unwrap();
    layout.focus_group(centre).unwrap();
    layout.toggle_dock_focus().unwrap();
    assert_eq!(layout.focus(), dock);
    layout.toggle_dock_focus().unwrap();
    assert_eq!(layout.focus(), centre);
}

#[test]
fn removing_an_account_is_never_refused() {
    let (mut layout, group, room) = alone();
    layout.insert(of_account(20, 7), group, 0).unwrap();
    layout.close_account(AcctRef::new(7)).unwrap();
    assert_eq!(layout.panels(), [room]);

    // Every panel of the centre goes: the start panel takes their place.
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let group = layout.focus();
    layout.insert(of_account(20, 7), group, 0).unwrap();
    layout
        .split(group, Axis::Vertical, Side::After, of_account(21, 7))
        .unwrap();
    layout.close_account(AcctRef::new(7)).unwrap();
    assert_eq!(layout.panels().len(), 1);
    assert!(matches!(
        layout.facts(layout.focused_panel()).unwrap().role,
        PanelRole::Start
    ));
}

#[test]
fn only_the_start_panels_group_cannot_be_closed() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let group = layout.focus();
    refused(&mut layout, EditError::LastPanel, |l| l.close_group(group));

    // The centre's last group closes, and a start panel takes its place.
    let (mut layout, group, room) = alone();
    layout.insert(facts(11), group, 1).unwrap();
    assert!(layout.close_group(group).unwrap().is_some());
    assert!(layout.facts(room).is_none());
    assert_eq!(layout.panels().len(), 1);

    let (mut layout, left, right) = two();
    assert!(layout.close_group(right).unwrap().is_none());
    assert_eq!(layout.reading_order(Region::Centre), [left]);
    refused(&mut layout, EditError::Stale, |l| l.close_group(right));

    // A dock's only group closes, and the dock is hidden.
    let docked = layout.insert(facts(12), left, 1).unwrap();
    layout
        .move_panel(docked, Dest::Region(Region::Left))
        .unwrap();
    let dock = layout.group_of(docked).unwrap();
    layout.close_group(dock).unwrap();
    assert!(layout.root(Region::Left).is_none());
    assert_eq!(layout.dock_visibility(Region::Left), Visibility::Hidden);
}

#[test]
fn closing_the_others_needs_only_a_live_group() {
    let (mut layout, group, first) = alone();
    layout.insert(facts(11), group, 1).unwrap();
    layout.activate(group, 0).unwrap();
    layout.close_other_tabs(group).unwrap();
    assert_eq!(tabs(&layout, group), [first]);

    let (mut layout, left, upper, lower) = one_beside_two();
    layout.close_others(upper).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [upper]);
    refused(&mut layout, EditError::Stale, |l| l.close_others(left));
    refused(&mut layout, EditError::Stale, |l| l.close_other_tabs(lower));
}

/// Every edit that makes a group carries it out where `split`'s rules
/// allow the group: none may answer that the arena is full.
#[test]
fn a_new_group_is_made_where_a_split_fits() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        for side in [Side::Before, Side::After] {
            let (mut layout, group, room) = alone();
            let opened = layout
                .open(room, timeline(20), OpenKind::Beside(axis, side))
                .unwrap();
            let made = layout.group_of(opened).unwrap();
            let order = layout.reading_order(Region::Centre);
            match side {
                Side::Before => assert_eq!(order, [made, group]),
                Side::After => assert_eq!(order, [group, made]),
            }

            let (mut layout, group, room) = alone();
            let second = layout.insert(facts(11), group, 1).unwrap();
            layout.split_out(second, axis, side).unwrap();
            assert_eq!(layout.group_of(room), Some(group));
            assert_eq!(layout.group_of(second), Some(layout.focus()));
            assert_eq!(layout.reading_order(Region::Centre).len(), 2);
            refused(&mut layout, EditError::Alone, |l| {
                l.split_out(second, axis, side)
            });
        }
    }
    for dir in [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
    ] {
        let (mut layout, group, _) = alone();
        let second = layout.insert(facts(11), group, 1).unwrap();
        layout.move_panel(second, Dest::Beside(group, dir)).unwrap();
        assert_eq!(layout.reading_order(Region::Centre).len(), 2);
    }
    for dock in [Region::Left, Region::Right, Region::Bottom] {
        let (mut layout, group, _) = alone();
        let second = layout.insert(facts(11), group, 1).unwrap();
        layout.move_panel(second, Dest::Region(dock)).unwrap();
        assert_eq!(layout.root(dock), layout.group_of(second));
        assert_eq!(layout.dock_visibility(dock), Visibility::Shown);
    }
}

/// `TooSmall`: the group would join its neighbour's split and take half of
/// a weight below twice the least. Along the other axis it is wrapped in a
/// split of its own, so nothing is too small.
#[test]
fn half_of_a_small_group_is_too_small() {
    let small = || {
        let (mut layout, left, right) = two();
        let split = root(&layout, Region::Centre);
        layout.insert(facts(12), left, 1).unwrap();
        // 999: half of it is 499.
        layout.resize(split, 0, -4_001).unwrap();
        assert_eq!(weights(&layout, split), [999, 9_001]);
        let panel = tabs(&layout, left)[0];
        // Opens of the navigation panel at the right land by the small one.
        let rooms = layout.insert(navigation(60), right, 1).unwrap();
        let link = Link::Target {
            from: rooms,
            to: left,
        };
        layout.link(link, FilterPair::Supported).unwrap();
        (layout, [left, right], panel, rooms)
    };
    let (mut layout, [left, right], panel, rooms) = small();
    refused(&mut layout, EditError::TooSmall, |l| {
        l.split_out(panel, Axis::Horizontal, Side::After)
    });
    refused(&mut layout, EditError::TooSmall, |l| {
        l.open(
            rooms,
            timeline(20),
            OpenKind::Beside(Axis::Horizontal, Side::After),
        )
    });
    refused(&mut layout, EditError::TooSmall, |l| {
        l.move_panel(panel, Dest::Beside(left, Direction::Right))
    });
    layout
        .move_panel(panel, Dest::Beside(right, Direction::Right))
        .unwrap();

    let (mut layout, _, panel, _) = small();
    layout
        .split_out(panel, Axis::Vertical, Side::After)
        .unwrap();
    let (mut layout, _, _, rooms) = small();
    layout
        .open(
            rooms,
            timeline(20),
            OpenKind::Beside(Axis::Vertical, Side::After),
        )
        .unwrap();

    // One unit more is enough.
    let (mut layout, _, panel, _) = small();
    let split = root(&layout, Region::Centre);
    layout.resize(split, 0, 1).unwrap();
    layout
        .split_out(panel, Axis::Horizontal, Side::After)
        .unwrap();
}

/// A group under as many splits as `MAX_DEPTH` allows, with two tabs, and
/// the axis along which one more group would need another split.
pub(super) fn deepest() -> (Layout, NodeId, Axis) {
    let (mut layout, _, _) = alone();
    let mut axis = Axis::Horizontal;
    let turned = |a: Axis| match a {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    };
    for k in 0..8 {
        let group = layout.focus();
        layout
            .split(group, axis, Side::After, facts(30 + k))
            .unwrap();
        axis = turned(axis);
    }
    let group = layout.focus();
    layout.insert(facts(40), group, 1).unwrap();
    (layout, group, axis)
}

#[test]
fn a_group_under_eight_splits_takes_no_ninth() {
    let (mut layout, group, axis) = deepest();
    let panel = layout.focused_panel();
    let dir = match axis {
        Axis::Horizontal => Direction::Right,
        Axis::Vertical => Direction::Down,
    };
    refused(&mut layout, EditError::DepthLimit, |l| {
        l.split_out(panel, axis, Side::After)
    });
    refused(&mut layout, EditError::DepthLimit, |l| {
        l.open(panel, timeline(20), OpenKind::Beside(axis, Side::After))
    });
    refused(&mut layout, EditError::DepthLimit, |l| {
        l.move_panel(panel, Dest::Beside(group, dir))
    });
}

/// A thread opened as a tab makes no group in the centre, so it is not
/// refused for room, from a timeline in a dock either.
#[test]
fn a_thread_tab_is_never_refused_for_room() {
    let (mut layout, group, _) = deepest();
    let room = layout.insert(timeline(50), group, 0).unwrap();
    layout.open_thread_tab(room, timeline(51), true).unwrap();

    let (mut layout, group, _) = deepest();
    let room = layout.insert(timeline(50), group, 0).unwrap();
    layout.move_panel(room, Dest::Region(Region::Left)).unwrap();
    let thread = layout.open_thread_tab(room, timeline(51), true).unwrap();
    let landed = layout.group_of(thread).unwrap();
    assert_eq!(layout.region_of(landed), Some(Region::Centre));
}

/// Two groups side by side; `edit` gets them in reading order.
#[track_caller]
fn two_do_nothing(
    prepare: impl FnOnce(&mut Layout, NodeId, NodeId),
    edit: impl FnOnce(&mut Layout, NodeId, NodeId) -> Result<(), EditError>,
) {
    let (mut layout, left, right) = two();
    prepare(&mut layout, left, right);
    does_nothing(layout, |l| {
        let order = l.reading_order(Region::Centre);
        edit(l, order[0], order[1])
    });
}

#[test]
fn a_resize_that_moves_nothing_adds_no_undo_step() {
    two_do_nothing(
        |_, _, _| {},
        |l, _, _| {
            let split = root(l, Region::Centre);
            l.resize(split, 0, 0)
        },
    );
    // At its least size already.
    two_do_nothing(
        |l, _, _| {
            let split = root(l, Region::Centre);
            l.resize(split, 0, i64::MIN).unwrap();
        },
        |l, _, _| {
            let split = root(l, Region::Centre);
            l.resize(split, 0, -10)
        },
    );
    two_do_nothing(
        |_, _, _| {},
        |l, left, _| l.resize_toward(left, Direction::Right, 0),
    );
}

#[test]
fn a_flag_set_to_its_value_adds_no_undo_step() {
    two_do_nothing(|_, _, _| {}, |l, left, _| l.restore(left));
    two_do_nothing(
        |l, left, _| l.collapse(left).unwrap(),
        |l, left, _| l.collapse(left),
    );
    two_do_nothing(|_, _, _| {}, |l, _, _| l.equalize(Region::Centre));
    two_do_nothing(
        |_, _, _| {},
        |l, _, _| l.set_dock_visibility(Region::Bottom, Visibility::Hidden),
    );
}

#[test]
fn closing_others_where_there_are_none_adds_no_undo_step() {
    two_do_nothing(|_, _, _| {}, |l, left, _| l.close_other_tabs(left));
    let (layout, _, _) = alone();
    does_nothing(layout, |l| {
        let group = l.focus();
        l.close_others(group)
    });
}

#[test]
fn a_tab_moved_to_its_own_place_stays() {
    for place in 0..3 {
        let (mut layout, group, _) = alone();
        layout.insert(facts(11), group, 1).unwrap();
        layout.insert(facts(12), group, 2).unwrap();
        layout.activate(group, 1).unwrap();
        does_nothing(layout, |l| {
            let group = l.focus();
            let panel = tabs(l, group)[place];
            l.move_panel(panel, Dest::Into(group, place)).map(|_| ())
        });
    }
}

#[test]
fn a_link_made_again_adds_no_undo_step() {
    let target = |l: &Layout| {
        let order = l.reading_order(Region::Centre);
        Link::Target {
            from: tabs(l, order[0])[0],
            to: order[1],
        }
    };
    let build = || {
        let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
        let left = layout.focus();
        let rooms = layout.insert(navigation(10), left, 0).unwrap();
        layout
            .split(left, Axis::Horizontal, Side::After, facts(11))
            .unwrap();
        let link = target(&layout);
        layout.link(link, FilterPair::Supported).unwrap();
        (layout, rooms)
    };
    let (layout, _) = build();
    does_nothing(layout, |l| l.link(target(l), FilterPair::Supported));

    // The same link ends the source's preview, which is a change.
    let (mut layout, rooms) = build();
    let preview = layout.open(rooms, timeline(20), OpenKind::Preview).unwrap();
    assert!(layout.is_preview(preview));
    let link = target(&layout);
    layout.link(link, FilterPair::Supported).unwrap();
    assert!(!layout.is_preview(preview));
    layout.undo().unwrap();
    assert!(layout.is_preview(preview));

    let filter = |l: &Layout| {
        let order = l.reading_order(Region::Centre);
        Link::Filter {
            from: tabs(l, order[0])[0],
            to: tabs(l, order[1])[0],
        }
    };
    let (mut layout, _) = build();
    let link = filter(&layout);
    layout.link(link, FilterPair::Supported).unwrap();
    does_nothing(layout, |l| l.link(filter(l), FilterPair::Supported));
}

/// Collapsing a collapsed group that has focus moves focus, as a focus
/// move does: no undo step, and `redo` stays.
#[test]
fn collapsing_a_collapsed_group_in_focus_only_moves_focus() {
    let (mut layout, left, _) = two();
    layout.collapse(left).unwrap();
    layout
        .set_dock_visibility(Region::Bottom, Visibility::Shown)
        .unwrap();
    layout.undo().unwrap();
    let order = layout.reading_order(Region::Centre);
    layout.focus_group(order[0]).unwrap();
    layout.collapse(order[0]).unwrap();
    assert_eq!(layout.focus(), order[1]);
    assert!(is_collapsed(&layout, order[0]));
    layout.redo().unwrap();
    assert_eq!(layout.dock_visibility(Region::Bottom), Visibility::Shown);
}
