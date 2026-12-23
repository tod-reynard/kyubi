// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of where the docks and the groups are drawn: that the window
//! gives each the room the core says (LT-23, LT-27; L2-4 of the audit of
//! 2026-12-16). Expected places are from ui-and-keyboard.md, "Regions",
//! "Panel chrome and empty states" and "Zoom".

use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size};
use kyubi_core::layout::{NodeId, Region};

use super::context_menu_tests::{bounds, click, drag, drawn, pick, right_click};
use super::drag_tests::{groups, panel_of, press, reading, rooms, run, two_and_one};
use super::{Workspace, node_name};
use crate::actions::{self, Side};

/// The `at`th group of `region` in reading order.
fn group(
    workspace: &Entity<Workspace>,
    region: Region,
    at: usize,
    cx: &mut VisualTestContext,
) -> NodeId {
    cx.update(|_, cx| workspace.read(cx).layout.reading_order(region)[at])
}

/// Where the last frame drew group `id`, if it did.
fn place(id: NodeId, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let name: &'static str = Box::leak(format!("group-{}", node_name(id)).into_boxed_str());
    cx.debug_bounds(name)
}

fn close(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(1.5)
}

/// The window's width.
fn width(cx: &mut VisualTestContext) -> Pixels {
    cx.update(|window, _| window.viewport_size().width)
}

/// A zoomed group takes the whole width and the height of the others with
/// it, no other group and no dock is drawn, and its bar's badge ends it.
#[gpui::test]
fn a_zoomed_group_fills_the_window(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::OpenLog);
    let bottom = group(&workspace, Region::Bottom, 0, cx);
    let left = group(&workspace, Region::Left, 0, cx);
    let (first, second) = (
        group(&workspace, Region::Centre, 0, cx),
        group(&workspace, Region::Centre, 1, cx),
    );
    let window = width(cx);
    let whole = place(left, cx).expect("the left dock runs the full height");
    for (of, chosen) in [(first, 1), (second, 2), (bottom, 0)] {
        if chosen == 0 {
            run(cx, actions::FocusDock { side: Side::Bottom });
        } else {
            run(cx, actions::FocusGroup { group: chosen });
        }
        run(cx, actions::ToggleZoom);
        let now = place(of, cx).expect("the zoomed group is drawn");
        assert!(close(now.left(), px(0.)), "{now:?}");
        assert!(close(now.right(), window), "{now:?} of {window:?}");
        assert!(close(now.top(), whole.top()), "{now:?} of {whole:?}");
        assert!(close(now.bottom(), whole.bottom()), "{now:?} of {whole:?}");
        for other in [first, second, bottom, left] {
            assert_eq!(place(other, cx).is_some(), other == of);
        }
        let badge = bounds(cx, "unzoom").center();
        click(cx, badge);
        for each in [first, second, bottom, left] {
            assert!(place(each, cx).is_some(), "every group is back");
        }
        assert!(cx.debug_bounds("unzoom").is_none());
    }
}

/// An auto-hide dock takes no room from the centre: with the focus in it
/// it lies over the centre's edge at its size, and without it is gone.
#[gpui::test]
fn an_auto_hide_dock_lies_over_the_centre(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenLog);
    let centre = group(&workspace, Region::Centre, 0, cx);
    let beside = place(centre, cx).expect("the centre is drawn");
    let log = bounds(cx, "region-bottom");
    assert!(close(beside.bottom(), log.top()), "beside the centre");

    run(cx, actions::ToggleDockAutoHide { side: Side::Bottom });
    run(cx, actions::FocusDock { side: Side::Bottom });
    let full = place(centre, cx).expect("the centre is drawn");
    assert_eq!(bounds(cx, "region-bottom"), log, "where it was");
    assert!(close(full.bottom(), log.bottom()), "{full:?} under {log:?}");

    // A press on what the dock leaves free of the centre hides it.
    click(cx, full.origin + point(full.size.width / 2., px(60.)));
    assert_eq!(reading(&workspace, cx), Some(1));
    assert!(cx.debug_bounds("region-bottom").is_none(), "and gone");
    assert_eq!(place(centre, cx), Some(full));

    run(cx, actions::ToggleDockAutoHide { side: Side::Left });
    run(cx, actions::FocusDock { side: Side::Left });
    let nav = bounds(cx, "region-left");
    let wide = place(centre, cx).expect("the centre is drawn");
    assert!(close(wide.left(), px(0.)) && close(nav.left(), px(0.)));
    assert!(close(wide.right(), width(cx)));
    assert!(nav.right() > wide.left() && nav.right() < wide.right());
    // It is over the centre and not under it: a press on it is its own.
    click(cx, nav.center());
    assert_eq!(reading(&workspace, cx), None);
    assert!(cx.debug_bounds("region-left").is_some(), "still there");
}

/// In a window too narrow for the left dock and the centre's least width,
/// the dock is drawn as an auto-hide one is.
#[gpui::test]
fn a_dock_without_room_lies_over_the_centre(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    let centre = group(&workspace, Region::Centre, 0, cx);
    assert!(bounds(cx, "region-left").right() > px(0.));
    cx.simulate_resize(size(px(640.), px(600.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("region-left").is_none(), "no focus in it");
    let full = place(centre, cx).expect("the centre is drawn");
    assert!(close(full.size.width, px(640.)), "{full:?}");
    run(cx, actions::FocusDock { side: Side::Left });
    assert!(bounds(cx, "region-left").size.width > px(0.));
    assert_eq!(place(centre, cx), Some(full), "the centre keeps its place");
}

/// A collapsed group without the focus is a strip as thick as a tab bar and
/// its sibling gets the rest; a press on it draws it in full at its weight.
#[gpui::test]
fn a_collapsed_group_is_a_strip(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let (first, second) = (
        group(&workspace, Region::Centre, 0, cx),
        group(&workspace, Region::Centre, 1, cx),
    );
    let before = (place(first, cx), place(second, cx));
    run(cx, actions::FocusGroup { group: 1 });
    run(cx, actions::Collapse);
    assert_eq!(reading(&workspace, cx), Some(3), "the focus leaves it");
    let strip = place(first, cx).expect("the strip is drawn");
    let rest = place(second, cx).expect("the other group is drawn");
    assert!(close(strip.size.width, px(32.)), "{strip:?}");
    assert!(close(rest.left(), strip.right() + px(1.)), "{rest:?}");
    assert!(close(rest.right(), width(cx)), "{rest:?}");

    let shown = panel_of(&workspace, 2, cx).raw();
    let at = drawn(cx, "kyubi.tab.", &format!(".{shown}"));
    click(cx, at);
    assert_eq!(reading(&workspace, cx), Some(2));
    assert_eq!((place(first, cx), place(second, cx)), before, "in full");
    run(cx, actions::FocusGroup { group: 2 });
    assert_eq!(place(first, cx), Some(strip), "and a strip again");

    // Below another group it lies flat.
    run(cx, actions::FlipAxis);
    let flat = place(first, cx).expect("the strip is drawn");
    assert!(close(flat.size.height, px(32.)), "{flat:?}");
    assert!(flat.size.width > px(200.));
}

/// Past a strip, the divider between two groups still follows the pointer,
/// and the strip has no edge to drag.
#[gpui::test]
fn a_divider_past_a_strip_is_dragged(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::FocusGroup { group: 2 });
    run(cx, actions::SplitRight);
    run(cx, actions::FocusGroup { group: 1 });
    run(cx, actions::Collapse);
    run(cx, actions::FocusGroup { group: 2 });
    let split = cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        node_name(layout.root(Region::Centre).expect("the centre has a tree"))
    });
    let of_strip: &'static str = Box::leak(format!("divider-handle-{split}-0").into_boxed_str());
    assert!(cx.debug_bounds(of_strip).is_none());
    let handle = format!("divider-handle-{split}-1");
    let from = bounds(cx, &handle).center();
    let second = group(&workspace, Region::Centre, 1, cx);
    let edge = place(second, cx).expect("the second group is drawn");
    assert!(close(edge.right(), from.x), "the handle is on the divider");
    let to = from + point(px(90.), px(0.));
    drag(cx, from, to);
    let off = bounds(cx, &handle).center().x - to.x;
    assert!(off.abs() <= px(1.5), "{off:?} from the pointer");
}

/// Choosing a tab that is not in front records that tab alone as gone to,
/// and not the one that was in front of its group (B278).
#[gpui::test]
fn back_after_a_chosen_tab_goes_to_where_one_was(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::FocusGroup { group: 2 });
    assert_eq!(reading(&workspace, cx), Some(3));
    let panel = panel_of(&workspace, 1, cx).raw();
    run(cx, actions::ActivatePanel { panel });
    assert_eq!(reading(&workspace, cx), Some(1));
    run(cx, actions::JumpBack);
    assert_eq!(reading(&workspace, cx), Some(3));
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
}

/// The mouse collapses a group by its tab's menu, and by the strip's menu
/// keeps it expanded, without the focus too.
#[gpui::test]
fn a_menu_collapses_and_keeps_expanded(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let first = group(&workspace, Region::Centre, 0, cx);
    let shown = panel_of(&workspace, 2, cx).raw();
    let in_full = place(first, cx);
    for width in [Some(px(32.)), None] {
        let at = drawn(cx, "kyubi.tab.", &format!(".{shown}"));
        right_click(cx, at);
        pick(cx, "collapse");
        run(cx, actions::FocusGroup { group: 2 });
        let now = place(first, cx).expect("the group is drawn");
        match width {
            Some(strip) => assert!(close(now.size.width, strip), "{now:?}"),
            None => assert_eq!(Some(now), in_full),
        }
    }
}
