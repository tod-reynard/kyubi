// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the tabs of a group where there are more than fit (D962):
//! the three ways of `interface.tabs.overflow`, the button that says how many are out
//! of view, and the menu of all tabs. Which tabs count as out of view is
//! the core's, proved there (TO-1 to TO-3).

use gpui::{
    App, Bounds, Entity, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    point, px, size,
};
use kyubi_core::layout::{NodeView, OpenKind, PanelId};
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::context_menu_tests::{click, entries, pick};
use super::drag_tests::{entry, press, reading, rooms, run};
use super::stage_tests::Config;
use crate::actions;
use crate::settings::SettingsGlobal;

/// Sets `interface.tabs.overflow`.
pub(super) fn overflow(cx: &mut TestAppContext, how: &str) {
    let text = format!(r#"{{ "tabs": {{ "overflow": "{how}" }} }}"#);
    cx.update(|cx| set(cx, &text));
}

/// Has `text` as the settings of the profile.
pub(super) fn set(cx: &mut App, text: &str) {
    let settings = Config::new(&[("default", text)]).load();
    cx.set_global(SettingsGlobal(settings));
}

/// A window `width` wide with rooms 1 to `count` as the tabs of one group,
/// the last of them shown.
pub(super) fn many(
    cx: &mut TestAppContext,
    count: u64,
    width: f32,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = rooms(cx);
    cx.simulate_resize(size(px(width), px(700.)));
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        for key in 4..=count {
            model.rooms.push_back(entry(key, false));
        }
        cx.notify();
    });
    for room in 1..=count {
        // From the navigator, all rooms open in one group.
        run(cx, actions::OpenNavigator);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
        });
        run(cx, actions::panel::KeepOpen { panel: None });
    }
    assert_eq!(reading(&workspace, cx), Some(count));
    (workspace, cx)
}

/// The panel shown, and the bounds of its group's bar.
pub(super) fn bar(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (u64, Bounds<Pixels>) {
    let p = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let bar = cx.debug_bounds(format!("tabs-of-{p}").leak());
    (p, bar.expect("the group has a tab bar"))
}

/// The tabs' bounds, in their order, wherever they are scrolled to.
pub(super) fn tabs(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<Bounds<Pixels>> {
    let panels = panels(workspace, cx);
    panels
        .into_iter()
        .map(|p| {
            let tab = cx.debug_bounds(format!("tab-{p}").leak());
            tab.expect("the tab is laid out")
        })
        .collect()
}

/// The panels of the focused group, in the order of its tabs.
pub(super) fn panels(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<u64> {
    workspace.read_with(cx, |ws, _| match ws.layout.node(ws.layout.focus()) {
        Some(NodeView::TabGroup { panels, .. }) => panels.iter().map(PanelId::raw).collect(),
        _ => Vec::new(),
    })
}

/// How many tabs the button at the end says are out of view; none where it
/// is not drawn.
pub(super) fn more(cx: &mut VisualTestContext) -> Option<usize> {
    (0..40).find(|n| {
        cx.debug_bounds(format!("tabs-more-of-{n}").leak())
            .is_some()
    })
}

pub(super) fn wheel(cx: &mut VisualTestContext, over: Bounds<Pixels>, by: f32) {
    cx.simulate_event(ScrollEvent {
        position: over.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

/// Marks `room` as mentioning the user `mentions` times.
fn mention(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64, mentions: u64) {
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        let mut rooms: Vec<_> = model.rooms.iter().cloned().collect();
        for entry in rooms.iter_mut().filter(|e| e.room == RoomKey(room)) {
            entry.messages = mentions;
            entry.highlights = mentions;
        }
        model.rooms = rooms.into_iter().collect();
        cx.notify();
    });
    cx.run_until_parked();
}

/// Few tabs have no button. Of many, the one shown is in view, and the
/// button says how many are not, also after the wheel moved them, which
/// brings none back by itself.
#[gpui::test]
fn a_row_that_scrolls_says_how_many_are_out_of_view(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 12, 1000.);
    cx.simulate_resize(size(px(2600.), px(700.)));
    cx.run_until_parked();
    assert_eq!(more(cx), None);
    cx.simulate_resize(size(px(700.), px(700.)));
    let (_, place) = bar(&workspace, cx);
    let all = tabs(&workspace, cx);
    assert_eq!(all.len(), 12);
    let last = all.last().expect("a tab");
    assert!(last.right() <= place.right() + px(1.), "{last:?} {place:?}");
    let out = more(cx).expect("not all fit");
    assert!((1..12).contains(&out), "{out}");
    let scrolled = all.first().expect("a tab").left();
    wheel(cx, place, 60.);
    let after = tabs(&workspace, cx);
    assert!(
        after.first().expect("a tab").left() > scrolled,
        "it scrolls"
    );
    let kept = tabs(&workspace, cx);
    cx.run_until_parked();
    assert_eq!(tabs(&workspace, cx), kept, "and stays there");
    wheel(cx, place, 10_000.);
    assert!(tabs(&workspace, cx)[0].left() >= place.left() - px(1.));
    assert!(more(cx).is_some());
}

/// The button has the mark of what it hides, and none for a tab in view.
#[gpui::test]
fn the_button_says_what_is_unread_in_the_hidden_tabs(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 12, 700.);
    let (shown, place) = bar(&workspace, cx);
    let mark: &'static str = format!("tabs-more-{shown}-count").leak();
    assert!(cx.debug_bounds(mark).is_none());
    mention(&workspace, cx, 12, 2);
    assert!(cx.debug_bounds(mark).is_none(), "its own tab shows it");
    mention(&workspace, cx, 1, 3);
    assert!(cx.debug_bounds(mark).is_some());
    wheel(cx, place, 10_000.);
    assert!(cx.debug_bounds(mark).is_none(), "room 1 is in view now");
}

/// A click on the button lists every tab, the shown one chosen, and an
/// entry goes to its tab, which is then in view.
#[gpui::test]
fn the_button_lists_every_tab(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 12, 700.);
    let (shown, _) = bar(&workspace, cx);
    let button = cx.debug_bounds(format!("tabs-more-{shown}").leak());
    click(cx, button.expect("not all fit").center());
    assert_eq!(entries(&workspace, cx).len(), 12);
    let first = panels(&workspace, cx)[0];
    pick(cx, &format!("tab.{first}"));
    assert_eq!(entries(&workspace, cx).len(), 0);
    assert_eq!(reading(&workspace, cx), Some(1));
    let (_, place) = bar(&workspace, cx);
    assert!(tabs(&workspace, cx)[0].left() >= place.left() - px(1.));
}

/// The key lists the tabs too, whether all fit or not, from the shown one
/// on.
#[gpui::test]
fn the_key_lists_the_tabs(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 3, 1000.);
    press(cx, "P-t");
    assert_eq!(entries(&workspace, cx).len(), 3);
    press(cx, "up enter");
    assert_eq!(reading(&workspace, cx), Some(2));
    press(cx, "P-t");
    press(cx, "escape");
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// With `shrink` tabs get narrower together, no narrower than their least
/// width, and only then does the row scroll.
#[gpui::test]
fn tabs_get_narrower_before_they_scroll(cx: &mut TestAppContext) {
    overflow(cx, "shrink");
    let (workspace, cx) = many(cx, 8, 2600.);
    let wide = tabs(&workspace, cx)[0].size.width;
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();
    let narrow = tabs(&workspace, cx);
    assert_eq!(more(cx), None, "all fit");
    assert!(narrow[0].size.width < wide, "{narrow:?}");
    let (_, place) = bar(&workspace, cx);
    assert!(narrow[7].right() <= place.right() + px(1.));
    cx.simulate_resize(size(px(600.), px(700.)));
    cx.run_until_parked();
    let least = tabs(&workspace, cx);
    assert!(more(cx).is_some());
    assert!(least.iter().all(|t| t.size.width >= px(79.)), "{least:?}");
}

/// With `wrap` tabs go on in up to three rows, which then scroll to
/// the one shown.
#[gpui::test]
fn tabs_go_on_in_more_rows(cx: &mut TestAppContext) {
    overflow(cx, "wrap");
    let (workspace, cx) = many(cx, 12, 1000.);
    assert_eq!(more(cx), None);
    let rows = |cx: &mut VisualTestContext| {
        let mut tops: Vec<Pixels> = tabs(&workspace, cx).iter().map(Bounds::top).collect();
        tops.dedup();
        tops.len()
    };
    assert!((2..=3).contains(&rows(cx)), "{:?}", tabs(&workspace, cx));
    let (_, place) = bar(&workspace, cx);
    let all = tabs(&workspace, cx);
    assert!(all.iter().all(|t| t.right() <= place.right() + px(1.)));
    let row = all[0].size.height;
    cx.simulate_resize(size(px(420.), px(700.)));
    cx.run_until_parked();
    let (_, place) = bar(&workspace, cx);
    assert!(rows(cx) > 3);
    assert!(place.size.height <= row * 3. + px(2.), "{place:?}");
    assert!(more(cx).is_some());
    let last = tabs(&workspace, cx)[11];
    assert!(
        last.bottom() <= place.bottom() + px(1.),
        "{last:?} {place:?}"
    );
}

/// In a narrow group the button is a short one, which leaves a tab room.
#[gpui::test]
fn a_narrow_group_has_a_short_button(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 9, 1000.);
    let width = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let (shown, _) = bar(&workspace, cx);
        let button = cx.debug_bounds(format!("tabs-more-{shown}").leak());
        button.expect("not all fit").size.width
    };
    cx.simulate_resize(size(px(700.), px(700.)));
    let wide = width(cx);
    cx.simulate_resize(size(px(300.), px(700.)));
    let (short, place) = (width(cx), bar(&workspace, cx).1);
    assert!(short < wide * 0.6, "{short:?} {wide:?} {place:?}");
    let (_, place) = bar(&workspace, cx);
    let shown = tabs(&workspace, cx)[8];
    assert!(shown.left() >= place.left() - px(1.) && shown.right() <= place.right() + px(1.));
    cx.simulate_resize(size(px(700.), px(700.)));
    assert_eq!(width(cx), wide);
}

/// The room left free on the left and on the right in each tab of the
/// focused group: from its edge to its avatar or icon, and from the end of
/// its name to its other edge.
fn free(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(Pixels, Pixels)> {
    let tabs = tabs(workspace, cx);
    let panels = panels(workspace, cx);
    let ends = panels.into_iter().zip(tabs).map(|(p, tab)| {
        let mut part = |which: &str| cx.debug_bounds(format!("tab-{p}-{which}").leak());
        let sign = part("room").or_else(|| part("icon"));
        let sign = sign.expect("a tab leads with an avatar or an icon");
        let name = part("name").expect("a tab has its name");
        assert!(sign.right() < name.left(), "{sign:?} {name:?}");
        (sign.left() - tab.left(), tab.right() - name.right())
    });
    ends.collect()
}

/// A dock's tabs have each view's icon before its name, and as much room on
/// the right as on the left (B993), whichever is shown and wherever the
/// pointer is.
#[gpui::test]
fn a_docks_tabs_have_icons_and_even_room(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 1, 1400.);
    run(cx, crate::notify::actions::OpenInbox);
    run(cx, actions::OpenLog);
    let before = tabs(&workspace, cx);
    assert!(before.len() > 1, "the log is not alone in its dock");
    let even = |cx: &mut VisualTestContext| {
        for (left, right) in free(&workspace, cx) {
            // The line between two tabs is the tab's too.
            let right = right - px(1.);
            assert!((left - right).abs() <= px(1.), "{left:?} {right:?}");
        }
    };
    even(cx);
    for tab in &before {
        cx.simulate_mouse_move(tab.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        even(cx);
        assert_eq!(tabs(&workspace, cx), before, "no tab moves");
    }
}

/// A tab whose X is only there under the pointer has as much room at both
/// ends too, and keeps its width when the X comes.
#[gpui::test]
fn a_narrow_tab_has_even_room_without_its_x(cx: &mut TestAppContext) {
    overflow(cx, "shrink");
    let (workspace, cx) = many(cx, 3, 1400.);
    let before = tabs(&workspace, cx);
    let (left, right) = free(&workspace, cx)[0];
    assert!(
        (left - (right - px(1.))).abs() <= px(1.),
        "{left:?} {right:?}"
    );
    cx.simulate_mouse_move(before[0].center(), None, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(tabs(&workspace, cx), before, "no tab moves");
}

/// A view's tab in the centre leads with its icon, beside rooms' tabs with
/// their avatars, and so does its line in the menu of all tabs.
#[gpui::test]
fn a_views_tab_leads_with_its_icon(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 2, 1400.);
    run(cx, actions::OpenAccountManager);
    run(cx, actions::panel::KeepOpen { panel: None });
    let view = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let row = panels(&workspace, cx);
    assert!(row.len() > 2 && row.contains(&view), "{row:?}");
    let mut has = |name: String| cx.debug_bounds(name.leak()).is_some();
    for p in &row {
        assert_eq!(has(format!("tab-{p}-icon")), *p == view);
        assert_eq!(has(format!("tab-{p}-room")), *p != view);
    }
    press(cx, "P-t");
    let listed = cx.debug_bounds(format!("menu-tab-{view}-icon").leak());
    assert!(listed.is_some_and(|b| b.size.width > px(0.)));
}
