// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of pinned tabs (D963): how one is pinned, that it stands
//! first, shows its icon only and stays when others close, and that it is
//! pinned again after a restart and in a saved layout. That the pinned ones
//! come first and that a close spares them is the core's, proved there
//! (TO-4 to TO-7).

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use kyubi_core::layout::Region;
use kyubi_matrix::account::manager::WindowsRead;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::context_menu_tests::{entries, pick, right_click};
use super::drag_tests::{panel_of, press, reading, run, status};
use super::saved_layouts_tests::{Rooms, open_named, save, started, written};
use super::session_plan::Saving;
use super::tab_row_tests::{bar, many, more, overflow, panels, set, tabs, wheel};
use super::{PanelKind, Workspace};
use crate::actions;
use crate::actions::panel::TogglePin;

/// The rooms of the focused group's tabs, in their order, and whether each
/// is pinned.
fn row(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(u64, bool)> {
    let shown = panels(workspace, cx);
    workspace.read_with(cx, |ws, _| {
        let room = |raw: &u64| {
            let panel = ws.panel_numbered(*raw)?;
            match ws.panel_kind(panel) {
                PanelKind::Timeline(_, RoomKey(room)) => Some((room, ws.is_pinned(panel))),
                _ => None,
            }
        };
        shown.iter().filter_map(room).collect()
    })
}

/// Pins the tab of `room`, or unpins it.
fn pin(workspace: &Entity<Workspace>, room: u64, cx: &mut VisualTestContext) {
    let panel = Some(panel_of(workspace, room, cx).raw());
    run(cx, TogglePin { panel });
}

fn has(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(selector.leak()).is_some()
}

fn middle_click(cx: &mut VisualTestContext, panel: u64) {
    let tab = cx.debug_bounds(format!("tab-{panel}").leak());
    let at = tab.expect("the tab is drawn").center();
    cx.simulate_mouse_down(at, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Middle, Modifiers::default());
    cx.run_until_parked();
}

/// The menu, the key and the palette's action pin a tab, which goes to the
/// front in the order of the row, and unpin it where it stands.
#[gpui::test]
fn a_pinned_tab_stands_first(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 4, 1000.);
    let third = panel_of(&workspace, 3, cx).raw();
    let tab = cx.debug_bounds(format!("tab-{third}").leak());
    right_click(cx, tab.expect("drawn").center());
    assert!(entries(&workspace, cx).contains(&"pin_tab"));
    pick(cx, "pin_tab");
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (1, false), (2, false), (4, false)]
    );
    assert_eq!(reading(&workspace, cx), Some(4), "the shown tab stays");
    press(cx, "P-p");
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (4, true), (1, false), (2, false)]
    );
    // One that is moved before them goes back behind them.
    let first = panel_of(&workspace, 1, cx);
    run(cx, actions::ActivatePanel { panel: first.raw() });
    press(cx, "P-p");
    press(cx, "P-p");
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (4, true), (1, false), (2, false)]
    );
}

/// The close key and a middle click leave a pinned tab and say so, closing
/// the others leaves it too, and its menu closes it. Opened again it is a
/// tab like any other.
#[gpui::test]
fn a_pinned_tab_closes_from_its_menu_only(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 4, 1000.);
    pin(&workspace, 1, cx);
    pin(&workspace, 4, cx);
    press(cx, "secondary-w");
    assert_eq!(row(&workspace, cx).len(), 4);
    let said = status(&workspace, cx).expect("it says why");
    assert!(said.contains("pinned"), "{said}");
    let first = panel_of(&workspace, 1, cx).raw();
    middle_click(cx, first);
    assert_eq!(row(&workspace, cx).len(), 4);
    assert!(!has(cx, format!("kyubi.tab.{first}.close")));

    let second = panel_of(&workspace, 2, cx).raw();
    run(cx, actions::ActivatePanel { panel: second });
    run(cx, actions::CloseOtherTabs);
    assert_eq!(row(&workspace, cx), [(1, true), (4, true), (2, false)]);
    let said = status(&workspace, cx).expect("it says what stays");
    assert_eq!(said, "2 pinned tabs stay open");
    run(cx, actions::CloseGroup);
    assert_eq!(row(&workspace, cx), [(1, true), (4, true)]);

    let tab = cx.debug_bounds(format!("tab-{first}").leak());
    right_click(cx, tab.expect("drawn").center());
    pick(cx, "close");
    assert_eq!(row(&workspace, cx), [(4, true)]);
    press(cx, "secondary-shift-t");
    assert_eq!(row(&workspace, cx), [(4, true), (1, false)]);
}

/// A tab that is not pinned still closes by a middle click.
#[gpui::test]
fn another_tab_closes_as_before(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 3, 1000.);
    pin(&workspace, 1, cx);
    let second = panel_of(&workspace, 2, cx).raw();
    middle_click(cx, second);
    assert_eq!(row(&workspace, cx), [(1, true), (3, false)]);
    press(cx, "secondary-w");
    assert_eq!(row(&workspace, cx), [(1, true)]);
}

/// Pinning a preview keeps it open: the next room opens beside it. The tab
/// is there although it is the only one.
#[gpui::test]
fn a_pinned_preview_is_kept_open(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 1, 1000.);
    let only = panel_of(&workspace, 1, cx).raw();
    assert!(!has(cx, format!("tab-{only}")));
    press(cx, "P-p");
    assert!(has(cx, format!("tab-{only}")));
    run(cx, actions::OpenNavigator);
    press(cx, "j enter");
    let first = panel_of(&workspace, 2, cx);
    assert!(workspace.read_with(cx, |ws, _| ws.gives_way(first)));
    press(cx, "P-p");
    assert!(!workspace.read_with(cx, |ws, _| ws.gives_way(first)));
    assert_eq!(row(&workspace, cx), [(1, true), (2, true)]);
}

/// A pinned tab is as narrow as its icon, and with `interface.tabs.pinned_names` it
/// has its name and the sign of a pinned tab.
#[gpui::test]
fn a_pinned_tab_shows_its_icon_only(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 3, 1000.);
    let width = |cx: &mut VisualTestContext| tabs(&workspace, cx)[0].size.width;
    let named = width(cx);
    pin(&workspace, 1, cx);
    let first = panel_of(&workspace, 1, cx).raw();
    assert!(width(cx) < px(48.), "{:?}", width(cx));
    assert!(has(cx, format!("tab-{first}-room")));
    assert!(!has(cx, format!("tab-{first}-pin")));
    cx.update(|window, cx| {
        set(cx, r#"{ "interface.tabs": { "pinned_names": true } }"#);
        window.refresh();
    });
    cx.run_until_parked();
    assert!(width(cx) >= named - px(20.), "{:?}", width(cx));
    assert!(has(cx, format!("tab-{first}-pin")));
}

/// Pinned tabs stay in view while the others scroll beside them.
#[gpui::test]
fn pinned_tabs_do_not_scroll_away(cx: &mut TestAppContext) {
    for how in ["scroll", "shrink"] {
        overflow(cx, how);
        let (workspace, cx) = many(cx, 14, 700.);
        pin(&workspace, 1, cx);
        pin(&workspace, 2, cx);
        let out = more(cx).expect("not all fit");
        assert!((1..12).contains(&out), "{out}");
        let (_, place) = bar(&workspace, cx);
        let before = tabs(&workspace, cx);
        assert!(before[0].left() >= place.left() - px(1.));
        assert!(
            before[13].right() <= place.right() + px(1.),
            "the shown one"
        );
        wheel(cx, before[13], 10_000.);
        let after = tabs(&workspace, cx);
        assert_eq!(after[..2], before[..2]);
        assert!(after[2].left() > before[2].left(), "the others scroll");
        assert!(after[2].left() >= after[1].right() - px(1.));
    }
}

/// So many pinned tabs that they fill the bar scroll too, and leave room
/// for the others.
#[gpui::test]
fn many_pinned_tabs_leave_room_for_the_others(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 24, 1000.);
    for room in 1..=20 {
        pin(&workspace, room, cx);
    }
    cx.simulate_resize(size(px(640.), px(700.)));
    cx.run_until_parked();
    assert_eq!(reading(&workspace, cx), Some(24));
    let (_, place) = bar(&workspace, cx);
    let shown = tabs(&workspace, cx)[23];
    assert!(
        shown.right() <= place.right() + px(1.),
        "{shown:?} {place:?}"
    );
    let first = panel_of(&workspace, 20, cx).raw();
    run(cx, actions::ActivatePanel { panel: first });
    cx.run_until_parked();
    let shown = tabs(&workspace, cx)[19];
    assert!(shown.left() >= place.left() && shown.right() <= place.right());
    assert!(more(cx).is_some_and(|out| out > 1));
}

/// Pinned tabs are pinned again after a restart and in a saved layout, in
/// the panels that were, and an arrangement without rooms has none.
#[gpui::test]
fn pinned_tabs_come_back(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let file = {
        let (workspace, cx) = started(cx, vec![Rooms::new(acct)]);
        rooms_as_tabs(&workspace, cx);
        pin(&workspace, 3, cx);
        pin(&workspace, 2, cx);
        assert_eq!(
            row(&workspace, cx),
            [(3, true), (2, true), (1, false), (4, false)]
        );
        save(cx, "with pins");
        pin(&workspace, 2, cx);
        written(&workspace, cx)
    };
    let (workspace, cx) = started(cx, vec![Rooms::new(acct)]);
    let bytes = serde_json::to_vec(&file).expect("written");
    workspace.update_in(cx, |ws, window, cx| {
        ws.session.saving = Saving::Waiting;
        let read = Some(WindowsRead::Read(bytes.into()));
        assert!(ws.layout_read(read, window, cx).is_some());
    });
    cx.run_until_parked();
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (2, false), (1, false), (4, false)]
    );
    // The layout goes and comes back with its own pins.
    open_named(cx, "with pins");
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (2, true), (1, false), (4, false)]
    );
    open_named(cx, "previous");
    assert_eq!(
        row(&workspace, cx),
        [(3, true), (2, false), (1, false), (4, false)]
    );
    assert_eq!(
        written(&workspace, cx)["windows"][0]["layouts"],
        file["windows"][0]["layouts"]
    );
}

/// What is chosen in a pinned new tab opens in its place, pinned too.
#[gpui::test]
fn what_opens_in_a_pinned_tabs_place_is_pinned(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 1, 1000.);
    run(cx, actions::NewTab);
    press(cx, "P-p");
    let new = workspace.read_with(cx, |ws, _| ws.layout.focused_panel());
    assert!(workspace.read_with(cx, |ws, _| ws.is_pinned(new)));
    cx.simulate_input("Room 2");
    press(cx, "enter");
    assert_eq!(reading(&workspace, cx), Some(2));
    assert_eq!(row(&workspace, cx), [(2, true), (1, false)]);
}

fn rooms_as_tabs(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    for room in 1..=4 {
        // From the navigator, all rooms open in one group.
        run(cx, actions::OpenNavigator);
        super::saved_layouts_tests::open(workspace, 0, room, cx);
        run(cx, actions::panel::KeepOpen { panel: None });
    }
}

/// Only a tab of the centre is pinned: the action refuses the navigator,
/// and its menu does not offer it.
#[gpui::test]
fn a_dock_has_no_pinned_tabs(cx: &mut TestAppContext) {
    let (workspace, cx) = many(cx, 1, 1000.);
    run(cx, actions::OpenNavigator);
    let (panel, region) = workspace.read_with(cx, |ws, _| {
        let panel = ws.layout.focused_panel();
        (panel, ws.layout.region_of(ws.layout.focus()))
    });
    assert_ne!(region, Some(Region::Centre));
    press(cx, "P-p");
    assert!(!workspace.read_with(cx, |ws, _| ws.is_pinned(panel)));
}
