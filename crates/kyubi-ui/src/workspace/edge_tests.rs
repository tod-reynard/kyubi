// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a pointer thrown at the window's edge (D812): each control
//! that stands there takes a press on the last pixel, the window bar's by
//! being as high as the bar and the rest through [`super::edges`].

#[cfg(target_os = "linux")]
use gpui::{Decorations, Tiling};
use gpui::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use kyubi_core::layout::Region;
use kyubi_matrix::account::actor::Tab;

use super::context_menu_tests::{bounds, click, drawn, entries, right_click};
use super::drag_tests::{open, rooms, run, two_and_one};
use super::stage_tests::{Config, show, staged};
use super::verification::actions as verification;
use super::{PanelKind, Workspace};
use crate::a11y::{Pressables, Pressed};
use crate::actions;
use crate::views::ViewKind;

/// The middle of the last pixel at each end of a side.
const HALF: Pixels = px(0.5);
const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};

/// The far corner of the window.
fn corner(cx: &mut VisualTestContext) -> Point<Pixels> {
    let size = cx.update(|window, _| window.viewport_size());
    point(size.width - HALF, size.height - HALF)
}

/// The controls the last frame drew whose IDs start as given.
fn controls(cx: &mut VisualTestContext, start: &str) -> Vec<Pressed> {
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx).into_iter();
        all.filter(|d| d.id.starts_with(start)).collect()
    })
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

fn dock_drawn(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| workspace.read(cx).dock_is_drawn(Region::Left))
}

/// Every control of the window bar takes a press on the window's first row
/// of pixels, and the mark has its corner.
#[gpui::test]
fn the_window_bar_reaches_the_top(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let all = controls(cx, "kyubi.bar.");
    for id in [
        "menu", "back", "forward", "switcher", "palette", "privacy", "settings",
    ] {
        assert!(
            all.iter().any(|d| d.id.ends_with(id)),
            "{id} is not in the bar"
        );
    }
    for control in &all {
        assert_eq!(control.bounds.top(), px(0.), "{}", control.id);
    }

    let top = |cx: &mut VisualTestContext, id| point(drawn(cx, id, "").x, HALF);
    // The system's own buttons have the corner on macOS.
    let corner = if cfg!(target_os = "macos") {
        top(cx, "kyubi.bar.menu")
    } else {
        point(HALF, HALF)
    };
    click(cx, corner);
    assert!(entries(&workspace, cx).contains(&"quit"), "Kyubi's menu");
    cx.simulate_keystrokes("escape");

    let dock = dock_drawn(&workspace, cx);
    let at = top(cx, "kyubi.bar.dock.left");
    click(cx, at);
    assert_ne!(dock_drawn(&workspace, cx), dock);

    for half in ["kyubi.bar.switcher", "kyubi.bar.palette"] {
        let at = top(cx, half);
        click(cx, at);
        let shown = cx.update(|_, cx| workspace.read(cx).palette.is_some());
        assert!(shown, "{half}");
        run(cx, actions::palette::Close);
    }

    let at = top(cx, "kyubi.bar.settings");
    click(cx, at);
    assert!(matches!(focused(&workspace, cx), PanelKind::Settings(_)));
}

/// The profile's button takes the first row of pixels too.
#[gpui::test]
fn the_profile_reaches_the_top(cx: &mut TestAppContext) {
    let config = Config::new(&[("personal", "")]);
    let (stage, cx) = staged(cx, &config, None);
    show(&stage, cx, "personal");
    let at = point(drawn(cx, "kyubi.bar.profile", "").x, HALF);
    click(cx, at);
    assert!(stage.read_with(cx, |stage, cx| stage.switcher(cx).is_some()));
}

/// The last button of the bar has the window's corner where the window's own
/// buttons do not stand in it.
#[cfg(target_os = "linux")]
#[gpui::test]
fn the_last_button_has_the_corner(cx: &mut TestAppContext) {
    let (_workspace, cx) = rooms(cx);
    let last = controls(cx, "kyubi.bar.");
    let right = last.iter().map(|d| d.bounds.right()).max();
    assert_eq!(right, Some(corner(cx).x + HALF));
}

/// The rails at the left and the buttons of the status bar take a press on
/// the last pixel, and in the corners.
#[gpui::test]
fn the_rails_and_the_status_bar_reach_the_edge(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let far = corner(cx);
    let tab = drawn(cx, "kyubi.panel.navigator.", ".tab.direct");
    click(cx, point(HALF, tab.y));
    let shown = cx.update(|_, cx| workspace.read(cx).nav.tab);
    assert_eq!(shown, Tab::Direct);

    let account = drawn(cx, "kyubi.panel.navigator.", ".account.1");
    right_click(cx, point(HALF, account.y));
    assert!(!entries(&workspace, cx).is_empty(), "the account's menu");
    cx.simulate_keystrokes("escape");

    let inbox = drawn(cx, "kyubi.status.inbox", "");
    click(cx, point(inbox.x, far.y));
    let inbox = PanelKind::View(ViewKind::Notifications);
    assert_eq!(focused(&workspace, cx), inbox);

    click(cx, point(HALF, far.y));
    assert!(!entries(&workspace, cx).is_empty(), "the panel's menu");
    cx.simulate_keystrokes("escape");

    let last = controls(cx, "kyubi.status.")
        .into_iter()
        .max_by_key(|d| d.bounds.right())
        .expect("the bar has buttons");
    assert_eq!(last.id, "kyubi.status.account.1");
    right_click(cx, far);
    assert!(entries(&workspace, cx).len() > 1, "the account's menu");
}

/// The scroll bar of every view stands at the edge of its tab group, which
/// is the window's where the group is: its frame alone is between.
#[gpui::test]
fn every_views_scroll_bar_is_at_the_edge(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let views = [
        ViewKind::AccountManager,
        ViewKind::NewTab,
        ViewKind::PrivacyDashboard,
    ];
    for kind in views.into_iter().map(Some).chain([None]) {
        let group = workspace.update_in(cx, |ws, window, cx| {
            match kind {
                Some(kind) => ws.open_in_preview(kind.facts(), window, cx),
                None => ws.open_verification(&verification::Open { account: Some(1) }, window, cx),
            }
            super::node_name(ws.layout.focus())
        });
        cx.run_until_parked();
        let group = bounds(cx, &format!("group-{group}"));
        let bar = bounds(cx, "scroll-bar");
        assert!(group.contains(&bar.center()), "{kind:?}: {group:?} {bar:?}");
        assert_eq!(group.right() - bar.right(), px(1.), "{kind:?}: {bar:?}");
    }
}

/// So does that of the page for several rooms.
#[gpui::test]
fn the_scroll_bar_for_several_rooms_is_at_the_edge(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenNavigator);
    run(cx, crate::accounts::navigator::MarkAll);
    run(
        cx,
        super::room_settings::actions::OpenSettings { space: false },
    );
    let kind = focused(&workspace, cx);
    assert!(matches!(kind, PanelKind::Several(..)), "{kind:?}");
    let group = cx.update(|_, cx| super::node_name(workspace.read(cx).layout.focus()));
    let group = bounds(cx, &format!("group-{group}"));
    let bar = bounds(cx, "scroll-bar");
    assert!(group.contains(&bar.center()), "{group:?} {bar:?}");
    assert_eq!(group.right() - bar.right(), px(1.), "{bar:?}");
}

/// A window the app draws a frame for is resized by its edges: only a side
/// that is held, as each is while it is maximized, has a band.
#[cfg(target_os = "linux")]
#[gpui::test]
fn a_side_that_resizes_the_window_has_no_band(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let window = gpui::VisualContext::window_handle(cx);
    let far = corner(cx);
    let at = point(drawn(cx, "kyubi.status.inbox", "").x, far.y);
    for (tiling, takes) in [(Tiling::default(), false), (Tiling::tiled(), true)] {
        cx.simulate_window_decorations_change(window, Decorations::Client { tiling });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        click(cx, at);
        let inbox = PanelKind::View(ViewKind::Notifications);
        assert_eq!(focused(&workspace, cx) == inbox, takes, "{tiling:?}");
    }
}

/// A drag that comes to the edge from elsewhere is where the pointer is: a
/// tab dropped on the last pixel lands as it did.
#[gpui::test]
fn a_drag_ends_at_the_edge(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let before = open(&workspace, cx).len();
    let groups = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.layout.reading_order(Region::Centre).len()
        })
    };
    let had = groups(cx);
    let from = drawn(cx, "kyubi.tab.", "");
    let far = corner(cx);
    let to = point(far.x, far.y * 0.5);
    cx.simulate_mouse_down(from, MouseButton::Left, NONE);
    for at in [from + (to - from) * 0.5, to] {
        cx.simulate_mouse_move(at, MouseButton::Left, NONE);
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, MouseButton::Left, NONE);
    cx.run_until_parked();
    assert_eq!(open(&workspace, cx).len(), before);
    assert_eq!(groups(cx), had + 1, "a group of its own at the edge");
}
