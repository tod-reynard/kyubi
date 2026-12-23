// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of closing a panel whose view belongs in the bottom dock
//! (D780): every way to close it elsewhere sends it back, and the dock and
//! the focus are left as they were. Which panels go back is the core's,
//! proved there (HM-1 and on).

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Axis, NodeView, Region, Side as Beside, Visibility};

use super::context_menu_tests::{click, drawn, pick, right_click};
use super::drag_tests::{groups, press, reading, rooms, run, status, two_and_one};
use super::{PanelKind, Workspace};
use crate::actions::{self, RegionArg, panel};
use crate::views::ViewKind::{self, Log, Notifications};

/// The views and rooms (as nothing) of the bottom dock's tabs, and the
/// place of the one in front.
fn bottom(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(Vec<Option<ViewKind>>, usize)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let group = ws.layout.root(Region::Bottom)?;
        match ws.layout.node(group)? {
            NodeView::TabGroup { panels, active, .. } => {
                let views = panels.into_iter().map(|p| match ws.panel_kind(p) {
                    PanelKind::View(kind) => Some(kind),
                    _ => None,
                });
                Some((views.collect(), active))
            }
            NodeView::Split { .. } => panic!("the dock is not split"),
        }
    })
}

/// The numbers of the panels that show `view`, each with its region.
fn panels(
    workspace: &Entity<Workspace>,
    view: ViewKind,
    cx: &mut VisualTestContext,
) -> Vec<(u64, Region)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter(|p| ws.panel_kind(*p) == PanelKind::View(view))
            .filter_map(|p| Some((p.raw(), ws.layout.region_of(ws.layout.group_of(p)?)?)))
            .collect()
    })
}

fn visibility(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Visibility {
    cx.update(|_, cx| workspace.read(cx).layout.dock_visibility(Region::Bottom))
}

fn to(region: RegionArg) -> actions::MoveToRegion {
    actions::MoveToRegion { region }
}

/// The log, moved out of the bottom dock into the centre's group `group`,
/// counted from 1, and focused there, with the inbox left in the dock.
fn log_out(workspace: &Entity<Workspace>, group: usize, cx: &mut VisualTestContext) -> u64 {
    run(cx, actions::OpenLog);
    workspace.update_in(cx, Workspace::open_inbox);
    cx.run_until_parked();
    // A panel goes to the group that had the focus last.
    run(cx, actions::FocusGroup { group });
    run(cx, actions::OpenLog);
    run(cx, to(RegionArg::Centre));
    let found = panels(workspace, Log, cx);
    let [(log, Region::Centre)] = found[..] else {
        panic!("the log is in the centre: {found:?}");
    };
    assert_eq!(bottom(workspace, cx), Some((vec![Some(Notifications)], 0)));
    log
}

/// The close key, the X, a middle click and the menu's entry each send the
/// log back as the same panel, behind the tab that is in front in the dock.
/// The dock stays shown and the focus goes to the room.
#[gpui::test]
fn a_view_goes_back_however_it_is_closed(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let ways: [fn(&mut VisualTestContext, u64); 5] = [
        |cx, _| press(cx, "secondary-w"),
        |cx, log| run(cx, panel::Close { panel: log }),
        |cx, log| {
            let x = drawn(cx, &format!("kyubi.tab.{log}.close"), "");
            click(cx, x);
        },
        |cx, log| {
            let tab = drawn(cx, &format!("kyubi.tab.{log}"), "");
            cx.simulate_mouse_down(tab, MouseButton::Middle, Modifiers::default());
            cx.simulate_mouse_up(tab, MouseButton::Middle, Modifiers::default());
            cx.run_until_parked();
        },
        |cx, log| {
            let tab = drawn(cx, &format!("kyubi.tab.{log}"), "");
            right_click(cx, tab);
            pick(cx, "close");
        },
    ];
    for (i, close) in ways.into_iter().enumerate() {
        let log = log_out(&workspace, 2, cx);
        close(cx, log);
        assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)], "{i}");
        let tabs = vec![Some(Notifications), Some(Log)];
        assert_eq!(bottom(&workspace, cx), Some((tabs, 0)), "{i}");
        assert!(visibility(&workspace, cx) == Visibility::Shown, "{i}");
        assert_eq!(reading(&workspace, cx), Some(3), "{i}");
        assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]], "{i}");
        assert_eq!(status(&workspace, cx), None, "{i}: it is in plain sight");
    }
}

/// The dock's only tab, moved out, leaves the dock hidden. Closed, it goes
/// back without showing the dock, and the status line says where it is; the
/// dock's key then shows it. Closed there too, by name, it is gone.
#[gpui::test]
fn a_hidden_dock_takes_its_view_back(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::OpenLog);
    run(cx, to(RegionArg::Centre));
    assert_eq!(visibility(&workspace, cx), Visibility::Hidden);
    press(cx, "secondary-w");
    assert_eq!(bottom(&workspace, cx), Some((vec![Some(Log)], 0)));
    assert_eq!(visibility(&workspace, cx), Visibility::Hidden);
    assert_eq!(reading(&workspace, cx), Some(3));
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(
        said.starts_with("Log is back in the bottom dock; "),
        "{said}"
    );
    assert!(said.ends_with(" shows it"), "{said}");
    run(
        cx,
        actions::ToggleDock {
            side: actions::Side::Bottom,
        },
    );
    assert_eq!(visibility(&workspace, cx), Visibility::Shown);
    let log = panels(&workspace, Log, cx)[0].0;
    run(cx, panel::Close { panel: log });
    assert_eq!(panels(&workspace, Log, cx), []);
    assert_eq!(bottom(&workspace, cx), None);
}

/// Closing a group, its other tabs or the other groups sends the views in
/// them home and closes the rooms.
#[gpui::test]
fn a_views_group_closes_without_it(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let home = |log| [(log, Region::Bottom)];
    // The log is the active tab of room 3's group.
    let log = log_out(&workspace, 2, cx);
    run(cx, actions::CloseGroup);
    assert_eq!(panels(&workspace, Log, cx), home(log), "the group");
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
    // It is another tab than the one that stays.
    let log = log_out(&workspace, 1, cx);
    press(cx, "ctrl-tab");
    let kept = reading(&workspace, cx).expect("a room is in front");
    run(cx, actions::CloseOtherTabs);
    assert_eq!(panels(&workspace, Log, cx), home(log), "the other tabs");
    assert_eq!(groups(&workspace, cx), [vec![kept]]);
    assert_eq!(reading(&workspace, cx), Some(kept));
    // It is alone in another group: only the inbox and it are outside.
    let log = log_out(&workspace, 1, cx);
    run(cx, actions::SplitOutRight);
    run(cx, actions::FocusGroup { group: 1 });
    run(cx, actions::CloseOthers);
    assert_eq!(panels(&workspace, Log, cx), home(log), "the other groups");
    assert_eq!(groups(&workspace, cx), [vec![kept]]);
    assert_eq!(reading(&workspace, cx), Some(kept));
}

/// In a side dock a view is not at home either.
#[gpui::test]
fn a_view_goes_back_from_a_side_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let log = log_out(&workspace, 1, cx);
    run(cx, to(RegionArg::Right));
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Right)]);
    run(cx, panel::Close { panel: log });
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)]);
}

/// A room that was in the bottom dock closes, as does a view that belongs
/// in no dock.
#[gpui::test]
fn what_belongs_in_no_dock_closes(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::FocusGroup { group: 2 });
    run(cx, to(RegionArg::Bottom));
    run(cx, to(RegionArg::Centre));
    assert_eq!(reading(&workspace, cx), Some(3));
    press(cx, "secondary-w");
    assert_eq!(bottom(&workspace, cx), None);
    assert_eq!(groups(&workspace, cx).concat(), [1, 2]);
    run(cx, actions::OpenSettings);
    run(cx, to(RegionArg::Bottom));
    run(cx, to(RegionArg::Centre));
    press(cx, "secondary-w");
    assert_eq!(panels(&workspace, ViewKind::Settings, cx), []);
    assert_eq!(bottom(&workspace, cx), None);
}

/// While another panel shows the log, one closes; the last one goes back.
#[gpui::test]
fn a_second_panel_of_a_view_closes(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let log = log_out(&workspace, 1, cx);
    let second = workspace.update_in(cx, |ws, window, cx| {
        let group = ws.layout.focus();
        let facts = Log.facts();
        ws.edited(window, cx, |l| {
            l.split(group, Axis::Horizontal, Beside::After, facts)
        })
        .expect("a second log")
        .raw()
    });
    cx.run_until_parked();
    run(cx, panel::Close { panel: second });
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Centre)]);
    run(cx, panel::Close { panel: log });
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)]);
}

/// Closing the view in a group that does not have the focus leaves the
/// focus, and one in a zoomed group leaves the zoom.
#[gpui::test]
fn focus_and_zoom_stay(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let zoomed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.zoomed().is_some())
    };
    let log = log_out(&workspace, 1, cx);
    run(cx, actions::FocusGroup { group: 2 });
    run(cx, panel::Close { panel: log });
    assert_eq!(reading(&workspace, cx), Some(3));
    let log = log_out(&workspace, 1, cx);
    run(cx, actions::OpenNavigator);
    let navigator = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    run(cx, panel::Close { panel: log });
    let now = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_eq!(now, navigator);
    let log = log_out(&workspace, 2, cx);
    run(cx, actions::ToggleZoom);
    assert!(zoomed(cx));
    press(cx, "secondary-w");
    assert!(zoomed(cx), "the group is still there");
    assert_eq!(reading(&workspace, cx), Some(3));
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)]);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(
        said.starts_with("Log is back"),
        "a zoom hides the dock: {said}"
    );
}

/// What went back was not closed: reopening brings the room closed before.
#[gpui::test]
fn reopening_passes_over_what_went_back(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::FocusGroup { group: 2 });
    press(cx, "secondary-w");
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
    let log = log_out(&workspace, 1, cx);
    press(cx, "secondary-w");
    run(cx, actions::ReopenClosed);
    assert_eq!(reading(&workspace, cx), Some(3));
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)]);
}

/// The start panel takes the place of a view that was all the centre had.
#[gpui::test]
fn the_centre_is_left_with_its_start_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let log = log_out(&workspace, 1, cx);
    run(cx, panel::Close { panel: log });
    assert_eq!(panels(&workspace, Log, cx), [(log, Region::Bottom)]);
    let start = panels(&workspace, ViewKind::Start, cx);
    assert!(matches!(start[..], [(_, Region::Centre)]), "{start:?}");
}
