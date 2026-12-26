// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hand-drawn workspaces for what a layout edit leaves alone, from
//! ui-and-keyboard.md's
//! [Edit operations](../../../../docs/ui-and-keyboard.md#edit-operations),
//! not from the specification functions: the weights, the order, the tabs,
//! the docks, the zoom and the focus history written out after each edit.
//! The numbers are those of the one-time audit's findings L1-3, L1-8 to
//! L1-12 and L2-1, and of the bugs B274 and B275.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    Axis, ContextKey, Dest, Direction, FilterPair, Layout, Link, NodeId, NodeView, OpenKind,
    PanelId, PanelRef, ProfileRef, Region, Side, Visibility,
};

use super::refusals::{alone, is_collapsed, navigation, of_account, root, two, weights};
use super::{START, facts, tabs, timeline};

/// Groups side by side with these weights, one panel in each. The last one
/// is focused, and the ones before it were focused in order.
pub(super) fn row(shares: &[u32]) -> (Layout, Vec<NodeId>) {
    let (mut layout, first, _) = alone();
    let mut groups = vec![first];
    for n in 1..shares.len() {
        layout
            .split(
                *groups.last().unwrap(),
                Axis::Horizontal,
                Side::After,
                facts(10 + n as u64),
            )
            .unwrap();
        groups.push(layout.focus());
    }
    let split = root(&layout, Region::Centre);
    for (n, share) in shares.iter().enumerate().take(shares.len() - 1) {
        let now = weights(&layout, split)[n];
        layout
            .resize(split, n, i64::from(*share) - i64::from(now))
            .unwrap();
    }
    assert_eq!(weights(&layout, split), shares);
    (layout, groups)
}

fn active(layout: &Layout, group: NodeId) -> Option<PanelId> {
    match layout.node(group) {
        Some(NodeView::TabGroup { panels, active, .. }) => panels.get(active).copied(),
        _ => None,
    }
}

/// A new panel alone in `dock`, which is shown; the focus goes to it.
fn docked(layout: &mut Layout, dock: Region, context: u64) -> PanelId {
    let group = root_group(layout);
    let panel = layout.insert(facts(context), group, 0).unwrap();
    layout.move_panel(panel, Dest::Region(dock)).unwrap();
    assert_eq!(layout.dock_visibility(dock), Visibility::Shown);
    panel
}

fn root_group(layout: &Layout) -> NodeId {
    layout.reading_order(Region::Centre)[0]
}

#[test]
fn a_new_group_takes_half_of_its_neighbours_weight() {
    let (mut layout, groups) = row(&[3_000, 7_000]);
    let split = root(&layout, Region::Centre);
    layout
        .split(groups[1], Axis::Horizontal, Side::Before, facts(20))
        .unwrap();
    let new = layout.focus();
    assert_eq!(
        layout.reading_order(Region::Centre),
        [groups[0], new, groups[1]]
    );
    assert_eq!(weights(&layout, split), [3_000, 3_500, 3_500]);
}

#[test]
fn a_group_put_across_its_split_shares_a_new_one_evenly() {
    let (mut layout, groups) = row(&[3_000, 7_000]);
    let split = root(&layout, Region::Centre);
    layout
        .split(groups[1], Axis::Vertical, Side::After, facts(20))
        .unwrap();
    let new = layout.focus();
    assert_eq!(weights(&layout, split), [3_000, 7_000]);
    let Some(NodeView::Split { children, .. }) = layout.node(split) else {
        unreachable!("the root is the row");
    };
    assert_eq!(weights(&layout, children[1]), [5_000, 5_000]);
    assert_eq!(
        layout.reading_order(Region::Centre),
        [groups[0], groups[1], new]
    );
}

/// "Open it in a new group right of / below the target group": each axis
/// and side names its own place.
#[test]
fn an_open_beside_goes_where_it_says() {
    for (axis, side) in [
        (Axis::Horizontal, Side::Before),
        (Axis::Horizontal, Side::After),
        (Axis::Vertical, Side::Before),
        (Axis::Vertical, Side::After),
    ] {
        let (mut layout, centre, _) = alone();
        let nav = layout.insert(navigation(40), centre, 0).unwrap();
        layout.move_panel(nav, Dest::Region(Region::Left)).unwrap();
        let room = layout
            .open(nav, timeline(50), OpenKind::Beside(axis, side))
            .unwrap();
        let new = layout.group_of(room).unwrap();
        let split = root(&layout, Region::Centre);
        assert!(matches!(
            layout.node(split),
            Some(NodeView::Split { axis: drawn, .. }) if drawn == axis
        ));
        assert_eq!(weights(&layout, split), [5_000, 5_000]);
        let expected = match side {
            Side::Before => [new, centre],
            Side::After => [centre, new],
        };
        assert_eq!(layout.reading_order(Region::Centre), expected);
    }
}

#[test]
fn a_move_leaves_the_docks_and_the_other_groups_alone() {
    let (mut layout, groups) = row(&[2_000, 3_000, 5_000]);
    let split = root(&layout, Region::Centre);
    let moved = layout.insert(facts(30), groups[0], 1).unwrap();
    let kept = tabs(&layout, groups[0])[0];
    let last = tabs(&layout, groups[2]);
    layout.collapse(groups[2]).unwrap();
    layout.move_panel(moved, Dest::Into(groups[1], 0)).unwrap();
    assert_eq!(tabs(&layout, groups[0]), [kept]);
    assert_eq!(tabs(&layout, groups[1])[0], moved);
    assert_eq!(active(&layout, groups[1]), Some(moved));
    assert_eq!(tabs(&layout, groups[2]), last);
    assert!(is_collapsed(&layout, groups[2]));
    assert_eq!(weights(&layout, split), [2_000, 3_000, 5_000]);
    assert_eq!(layout.dock_visibility(Region::Bottom), Visibility::Hidden);
}

/// Of three tabs the middle one is in front; when it leaves, "the tab
/// before it becomes active".
#[test]
fn a_moved_tab_leaves_the_one_before_it_in_front() {
    let (mut layout, left, right) = two();
    let first = tabs(&layout, left)[0];
    let middle = layout.insert(facts(30), left, 1).unwrap();
    let end = layout.insert(facts(31), left, 2).unwrap();
    layout.activate(left, 1).unwrap();
    layout.move_panel(middle, Dest::Into(right, 1)).unwrap();
    assert_eq!(tabs(&layout, left), [first, end]);
    assert_eq!(active(&layout, left), Some(first));
}

#[test]
fn a_merged_groups_weight_goes_to_the_group_before_it() {
    let (mut layout, groups) = row(&[2_000, 3_000, 5_000]);
    let split = root(&layout, Region::Centre);
    let first = tabs(&layout, groups[0]);
    layout.merge(groups[2], groups[1]).unwrap();
    assert_eq!(layout.reading_order(Region::Centre), [groups[0], groups[1]]);
    assert_eq!(weights(&layout, split), [2_000, 8_000]);
    assert_eq!(tabs(&layout, groups[0]), first);
    assert_eq!(layout.focus(), groups[1]);
    assert_eq!(layout.dock_visibility(Region::Bottom), Visibility::Hidden);
}

/// B275: who merges the group they are in keeps looking at the same panel.
#[test]
fn a_merge_keeps_the_same_panel_in_front() {
    let (mut layout, left, right) = two();
    let old = tabs(&layout, left)[0];
    let behind = layout.insert(facts(30), left, 1).unwrap();
    layout.activate(left, 0).unwrap();
    let first = tabs(&layout, right)[0];
    let front = layout.insert(facts(31), right, 1).unwrap();
    let third = layout.insert(facts(32), right, 2).unwrap();
    layout.activate(right, 1).unwrap();
    layout.focus_group(right).unwrap();
    layout.merge_previous(right).unwrap();
    // After the active tab of the group that stays, in order.
    assert_eq!(tabs(&layout, left), [old, first, front, third, behind]);
    assert_eq!(layout.focused_panel(), front);
}

/// "The zoomed group" closes: the zoom ends with it, and only with it.
#[test]
fn a_zoom_ends_with_its_group_only() {
    let (mut layout, groups) = row(&[2_000, 3_000, 5_000]);
    layout.toggle_zoom(groups[0]).unwrap();
    layout.close(tabs(&layout, groups[2])[0]).unwrap();
    assert_eq!(layout.zoomed(), Some(groups[0]), "another group closed");
    layout.close(tabs(&layout, groups[0])[0]).unwrap();
    assert_eq!(layout.zoomed(), None);
    assert_eq!(layout.focus(), groups[1]);
}

/// Focus goes back through the groups in the order they were left.
#[test]
fn closes_keep_the_order_of_the_focus_history() {
    let (mut layout, groups) = row(&[2_500, 2_500, 2_500, 2_500]);
    for n in [1, 3, 0, 2] {
        layout.focus_group(groups[n]).unwrap();
    }
    for (gone, next) in [(2, 0), (0, 3), (3, 1)] {
        layout.close(tabs(&layout, groups[gone])[0]).unwrap();
        assert_eq!(layout.focus(), groups[next]);
    }
}

/// B274: a dock the user has hidden stays hidden when another dock's last
/// panel closes, though it had the focus just before.
#[test]
fn a_hidden_dock_stays_hidden_when_another_empties() {
    type Close = fn(&mut Layout, PanelId);
    let closes: [Close; 2] = [
        |layout, panel| {
            layout.close(panel).unwrap();
        },
        |layout, panel| {
            let group = layout.group_of(panel).unwrap();
            layout.close_group(group).unwrap();
        },
    ];
    for close in closes {
        let (mut layout, centre, _) = alone();
        docked(&mut layout, Region::Left, 30);
        let right = docked(&mut layout, Region::Right, 31);
        // The left dock is the last group focused before the right one.
        layout.focus_dock(Region::Left).unwrap();
        layout.focus_dock(Region::Right).unwrap();
        layout
            .set_dock_visibility(Region::Left, Visibility::Hidden)
            .unwrap();
        assert_eq!(layout.focused_panel(), right);
        close(&mut layout, right);
        assert_eq!(layout.focus(), centre);
        assert_eq!(layout.dock_visibility(Region::Left), Visibility::Hidden);
        assert_eq!(layout.dock_visibility(Region::Right), Visibility::Hidden);
    }
}

#[test]
fn a_removed_account_shows_no_hidden_dock() {
    let (mut layout, centre, _) = alone();
    docked(&mut layout, Region::Left, 30);
    let of_seven = layout.insert(of_account(31, 7), centre, 0).unwrap();
    layout
        .move_panel(of_seven, Dest::Region(Region::Right))
        .unwrap();
    layout.focus_dock(Region::Left).unwrap();
    layout.focus_dock(Region::Right).unwrap();
    layout
        .set_dock_visibility(Region::Left, Visibility::Hidden)
        .unwrap();
    layout
        .close_account(kyubi_core::layout::AcctRef::new(7))
        .unwrap();
    assert_eq!(layout.focus(), centre);
    assert_eq!(layout.dock_visibility(Region::Left), Visibility::Hidden);
}

/// An auto-hide dock is not hidden: focus may go there, as before.
#[test]
fn an_auto_hide_dock_may_take_the_focus() {
    let (mut layout, _, _) = alone();
    let left = docked(&mut layout, Region::Left, 30);
    let right = docked(&mut layout, Region::Right, 31);
    layout.focus_dock(Region::Left).unwrap();
    layout.focus_dock(Region::Right).unwrap();
    layout
        .set_dock_visibility(Region::Left, Visibility::AutoHide)
        .unwrap();
    layout.close(right).unwrap();
    assert_eq!(layout.focused_panel(), left);
    assert_eq!(layout.dock_visibility(Region::Left), Visibility::AutoHide);
}

/// A thread keeps its mark while the focus and other panels come and go, so
/// the next thread still takes its place.
#[test]
fn other_edits_keep_a_threads_mark() {
    let (mut layout, groups) = row(&[2_000, 3_000, 5_000]);
    let room = layout.insert(timeline(50), groups[0], 0).unwrap();
    let thread = layout.open(room, timeline(51), OpenKind::Thread).unwrap();
    let place = layout.group_of(thread).unwrap();
    assert_eq!(place, groups[2]);
    layout.focus_group(groups[1]).unwrap();
    layout.toggle_zoom(groups[1]).unwrap();
    layout.toggle_zoom(groups[1]).unwrap();
    let other = tabs(&layout, place)[0];
    layout
        .move_panel(other, Dest::Beside(groups[1], Direction::Down))
        .unwrap();
    let below = layout.group_of(other).unwrap();
    layout.merge(below, groups[1]).unwrap();
    layout.close(tabs(&layout, groups[1])[0]).unwrap();
    let next = layout.open(room, timeline(52), OpenKind::Thread).unwrap();
    assert_eq!(tabs(&layout, place), [next]);
}

/// "Shape only keeps view kinds, weights, dock sizes and links."
#[test]
fn the_saved_shape_keeps_weights_docks_and_links() {
    let (mut layout, groups) = row(&[7_000, 3_000]);
    let nav = layout.insert(navigation(40), groups[1], 0).unwrap();
    layout.move_panel(nav, Dest::Region(Region::Left)).unwrap();
    layout.resize_dock(Region::Left, 40).unwrap();
    let link = Link::Target {
        from: nav,
        to: groups[1],
    };
    layout.link(link, FilterPair::Supported).unwrap();
    let size = layout.dock_size(Region::Left);
    layout
        .set_dock_visibility(Region::Left, Visibility::Hidden)
        .unwrap();
    let old = tabs(&layout, groups[0])[0];
    layout.insert(timeline(50), groups[0], 0).unwrap();
    layout.close(old).unwrap();

    let shape = layout.shape_only().unwrap();
    assert_eq!(
        weights(&shape, root(&shape, Region::Centre)),
        [7_000, 3_000]
    );
    assert_eq!(shape.dock_visibility(Region::Left), Visibility::Hidden);
    assert_eq!(shape.dock_size(Region::Left), size);
    let centre = shape.reading_order(Region::Centre);
    assert_eq!(tabs(&shape, centre[1]), tabs(&layout, groups[1]));
    assert_eq!(
        shape.links(),
        [Link::Target {
            from: nav,
            to: centre[1]
        }]
    );
}

#[test]
fn a_tab_split_out_shares_its_groups_weight() {
    let (mut layout, groups) = row(&[3_000, 7_000]);
    let split = root(&layout, Region::Centre);
    let stays = tabs(&layout, groups[0])[0];
    let leaves = layout.insert(facts(30), groups[0], 1).unwrap();
    layout
        .split_out(leaves, Axis::Horizontal, Side::After)
        .unwrap();
    let new = layout.group_of(leaves).unwrap();
    assert_eq!(
        layout.reading_order(Region::Centre),
        [groups[0], new, groups[1]]
    );
    assert_eq!(weights(&layout, split), [1_500, 1_500, 7_000]);
    assert_eq!(tabs(&layout, groups[0]), [stays]);
    assert_eq!(layout.focused_panel(), leaves);
}

/// The group's old place goes to the one before it, and its new place is
/// half of the one it stands beside.
#[test]
fn a_moved_group_takes_and_leaves_weight_like_a_split_and_a_close() {
    let (mut layout, groups) = row(&[2_000, 3_000, 5_000]);
    let split = root(&layout, Region::Centre);
    let panels = tabs(&layout, groups[2]);
    layout
        .move_group(groups[2], Dest::Beside(groups[0], Direction::Left))
        .unwrap();
    let moved = layout.focus();
    assert_eq!(tabs(&layout, moved), panels);
    assert_eq!(
        layout.reading_order(Region::Centre),
        [moved, groups[0], groups[1]]
    );
    assert_eq!(weights(&layout, split), [1_000, 1_000, 8_000]);
}

/// "A start panel is closed, not moved: one in `into` gives its place up,
/// and when `group` holds it, `into`'s active tab stays."
#[test]
fn a_merge_never_keeps_a_start_panel() {
    for start_goes in [false, true] {
        let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
        let start = layout.focus();
        layout
            .split(start, Axis::Horizontal, Side::After, facts(10))
            .unwrap();
        let other = layout.focus();
        let first = tabs(&layout, other)[0];
        let front = layout.insert(facts(11), other, 1).unwrap();
        let (group, into) = if start_goes {
            (start, other)
        } else {
            (other, start)
        };
        layout.merge(group, into).unwrap();
        assert_eq!(layout.reading_order(Region::Centre), [into]);
        assert_eq!(tabs(&layout, into), [first, front]);
        assert_eq!(layout.focused_panel(), front);
    }
}

/// The closes of `shape_only` go by the panels' numbers, so the start
/// panels that take their places are numbered in that order too, whichever
/// room was moved last.
#[test]
fn the_saved_shape_closes_the_lowest_panel_first() {
    let (mut layout, left, right) = two();
    let old = [tabs(&layout, left)[0], tabs(&layout, right)[0]];
    let older = layout.insert(timeline(50), right, 0).unwrap();
    layout.insert(timeline(51), left, 0).unwrap();
    for panel in old {
        layout.close(panel).unwrap();
    }
    // Moved out and back, so the panel table holds it in another place.
    layout.move_panel(older, Dest::Into(left, 0)).unwrap();
    layout
        .move_panel(older, Dest::Beside(left, Direction::Right))
        .unwrap();
    let shape = layout.shape_only().unwrap();
    let centre = shape.reading_order(Region::Centre);
    let starts = [tabs(&shape, centre[0])[0], tabs(&shape, centre[1])[0]];
    assert!(starts[1].raw() < starts[0].raw(), "the right room is older");
}

/// A load that drops an unavailable panel is a close too: B274 there.
#[test]
fn a_load_that_empties_a_dock_shows_no_hidden_one() {
    let (mut layout, _, _) = alone();
    docked(&mut layout, Region::Left, 30);
    docked(&mut layout, Region::Right, 31);
    layout.focus_dock(Region::Left).unwrap();
    layout.focus_dock(Region::Right).unwrap();
    layout
        .set_dock_visibility(Region::Left, Visibility::Hidden)
        .unwrap();
    let unavailable = vec![PanelRef {
        region: Region::Right,
        index: 0,
    }];
    let saved = layout.describe().unwrap();
    let Ok(loaded) = Layout::prune(
        &saved,
        &unavailable,
        ContextKey::new(START),
        ProfileRef::new(0),
    ) else {
        unreachable!("the workspace was just described");
    };
    assert_eq!(loaded.region_of(loaded.focus()), Some(Region::Centre));
    assert_eq!(loaded.dock_visibility(Region::Left), Visibility::Hidden);
    assert!(loaded.root(Region::Right).is_none());
}
