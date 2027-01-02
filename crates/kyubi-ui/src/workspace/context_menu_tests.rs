// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the mouse got with D160 and D161: context menus,
//! opened by a right click, a key and the action; dividers and the edges of
//! docks, dragged; and the docks, which the keys of the centre's groups
//! neither close nor split. Which of a dock's edits are refused is the
//! core's, proved there (DK-1 and on).

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use kyubi_core::layout::{NodeView, Region, Visibility};
use kyubi_matrix::account::members::MembersEvent;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::context_menu::actions::{At, Open, Subject};
use super::drag_tests::{groups, open, panel_of, press, reading, rooms, run, status, two_and_one};
use super::navigator::tab_key;
use super::view_tests::commands::ordinary;
use super::view_tests::{feed, members_two, message_row};
use super::{Workspace, node_name};
use crate::a11y::Pressables;
use crate::actions::{self, Side, panel};

/// The IDs of the open menu's entries, and the selected one's place.
fn menu(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(Vec<&'static str>, usize)> {
    cx.update(|_, cx| {
        let menu = workspace.read(cx).menu.as_ref()?;
        Some(menu.read(cx).shown())
    })
}

/// The entries of the open menu.
pub(super) fn entries(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<&'static str> {
    menu(workspace, cx).map_or_default(|(entries, _)| entries)
}

/// The middle of the control whose ID starts and ends as given, as the last
/// frame drew it.
pub(super) fn drawn(cx: &mut VisualTestContext, start: &str, end: &str) -> Point<Pixels> {
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let found = all
            .iter()
            .find(|d| d.id.starts_with(start) && d.id.ends_with(end));
        let ids: Vec<_> = all.iter().map(|d| d.id.clone()).collect();
        found
            .unwrap_or_else(|| panic!("no {start}…{end} in {ids:?}"))
            .bounds
            .center()
    })
}

/// Where the last frame drew the element with debug selector `selector`.
pub(super) fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    // `debug_bounds` takes a `&'static str`; a test leaks a few bytes.
    let name: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

pub(super) fn right_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Right,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

pub(super) fn click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// Presses the open menu's entry `id`.
pub(super) fn pick(cx: &mut VisualTestContext, id: &str) {
    let at = drawn(cx, "kyubi.menu.item.", &format!(".{id}"));
    click(cx, at);
}

/// Drags from `from` to `to`, over a point between them.
pub(super) fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    for at in [from + (to - from) * 0.5, to] {
        cx.simulate_mouse_move(at, MouseButton::Left, none);
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
}

/// The size and visibility of a dock.
fn dock(
    workspace: &Entity<Workspace>,
    region: Region,
    cx: &mut VisualTestContext,
) -> (u32, Visibility) {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        (layout.dock_size(region), layout.dock_visibility(region))
    })
}

/// The number of the focused panel, and how many panels there are.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (u64, usize) {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        (layout.focused_panel().raw(), layout.panels().len())
    })
}

/// The centre's root split: its name and its weights.
pub(super) fn split(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (String, Vec<u32>) {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        let root = layout.root(Region::Centre).expect("the centre has a tree");
        match layout.node(root) {
            Some(NodeView::Split { weights, .. }) => (node_name(root), weights),
            _ => panic!("the centre is split"),
        }
    })
}

/// Rooms 1 and 2 beside room 3, with messages 6 and 7 in room 1, which is
/// focused.
fn messages(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    feed(
        &workspace,
        cx,
        vec![eyeball_im::VectorDiff::Reset {
            values: [message_row(6, false), message_row(7, false)]
                .into_iter()
                .collect(),
        }],
    );
    let panel = panel_of(&workspace, 1, cx).raw();
    (workspace, cx, panel)
}

fn selected_row(
    workspace: &Entity<Workspace>,
    panel: u64,
    cx: &mut VisualTestContext,
) -> Option<RowKey> {
    cx.update(|_, cx| workspace.read(cx).timeline_ui.get(&panel)?.selected)
}

/// A divider follows the pointer both ways, and the focus stays where it
/// was.
#[gpui::test]
fn a_divider_is_dragged(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let (name, before) = split(&workspace, cx);
    let focus = focused(&workspace, cx);
    let handle = format!("divider-handle-{name}-0");
    let from = bounds(cx, &handle).center();
    let to = from + point(px(120.), px(30.));
    drag(cx, from, to);
    let (_, wider) = split(&workspace, cx);
    assert!(wider[0] > before[0], "{before:?} to {wider:?}");
    assert_eq!(wider.iter().sum::<u32>(), before.iter().sum::<u32>());
    let off = bounds(cx, &handle).center().x - to.x;
    assert!(off.abs() <= px(1.5), "{off:?} from the pointer");
    assert_eq!(focused(&workspace, cx), focus);
    drag(cx, to, from - point(px(60.), px(0.)));
    assert!(split(&workspace, cx).1[0] < before[0], "and back past it");
}

/// The inner edge of a dock follows the pointer in whole text units.
#[gpui::test]
fn a_docks_edge_is_dragged(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenLog);
    let rem = cx.update(|window, _| window.rem_size());
    let left = dock(&workspace, Region::Left, cx).0;
    let from = bounds(cx, "dock-handle-left").center();
    drag(cx, from, from + point(rem * 4., px(0.)));
    assert_eq!(dock(&workspace, Region::Left, cx).0, left + 4);
    let edge = bounds(cx, "dock-handle-left").center();
    drag(cx, edge, edge - point(rem * 6., px(0.)));
    assert_eq!(dock(&workspace, Region::Left, cx).0, left - 2);
    let bottom = dock(&workspace, Region::Bottom, cx).0;
    let from = bounds(cx, "dock-handle-bottom").center();
    drag(cx, from, from + point(px(0.), rem * 3.));
    assert_eq!(dock(&workspace, Region::Bottom, cx).0, bottom - 2);
}

/// At another interface zoom (D170) a dock's edge still stays under the
/// pointer: a text unit is then as many more pixels.
#[gpui::test]
fn a_docks_edge_is_dragged_at_a_zoom(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let rem = px(24.);
    cx.update(|window, _| {
        window.set_rem_size(rem);
        window.refresh();
    });
    cx.run_until_parked();
    let left = dock(&workspace, Region::Left, cx).0;
    let from = bounds(cx, "dock-handle-left").center();
    let to = from + point(rem * 2., px(0.));
    drag(cx, from, to);
    assert_eq!(dock(&workspace, Region::Left, cx).0, left + 2);
    let off = bounds(cx, "dock-handle-left").center().x - to.x;
    assert!(off.abs() <= px(1.5), "{off:?} from the pointer");
}

/// Dragged as far as the window goes, a dock stops while it still lies
/// beside the centre, and so does every other dock: none leaves from under
/// the pointer.
#[gpui::test]
fn a_dragged_dock_does_not_yield(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenLog);
    let beside = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let (em, lines) = ws.window_units;
            let drawn = ws.layout.dock_extents(em, lines);
            [drawn.left, drawn.bottom].map(|d| d.size > 0 && !d.overlay)
        })
    };
    let before = dock(&workspace, Region::Left, cx).0;
    let window = cx.update(|window, _| window.viewport_size());
    assert_eq!(beside(cx), [true, true]);
    let from = bounds(cx, "dock-handle-left").center();
    drag(cx, from, point(window.width - px(2.), from.y));
    assert_eq!(beside(cx), [true, true]);
    assert!(dock(&workspace, Region::Left, cx).0 > before);
    let from = bounds(cx, "dock-handle-bottom").center();
    drag(cx, from, point(from.x, px(2.)));
    assert_eq!(beside(cx), [true, true]);
}

/// With focus in a dock, the keys that close, split and collapse the
/// centre's groups change nothing and say how the dock is hidden, in the
/// bottom dock and in the navigator's alike.
#[gpui::test]
fn a_dock_is_not_closed_or_split_as_the_centre_is(cx: &mut TestAppContext) {
    fn refused(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        region: Region,
        act: impl FnOnce(&mut VisualTestContext),
    ) {
        let before = focused(workspace, cx);
        act(cx);
        assert_eq!(focused(workspace, cx), before, "{region}");
        let shown = dock(workspace, region, cx).1;
        assert!(shown != Visibility::Hidden, "{region} stays");
        let said = status(workspace, cx).unwrap_or_default();
        let named = format!("Refused: the {region} cannot be closed, split or collapsed; ");
        assert!(said.starts_with(&named), "{said}");
        assert!(said.ends_with(" hides it"), "{said}");
    }
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::OpenLog);
    for region in [Region::Bottom, Region::Left] {
        if region == Region::Left {
            run(cx, actions::OpenNavigator);
        }
        refused(&workspace, cx, region, |cx| press(cx, "secondary-w"));
        refused(&workspace, cx, region, |cx| press(cx, "P-v"));
        refused(&workspace, cx, region, |cx| press(cx, "P-s"));
        refused(&workspace, cx, region, |cx| run(cx, actions::CloseGroup));
        refused(&workspace, cx, region, |cx| run(cx, actions::CloseOthers));
        refused(&workspace, cx, region, |cx| {
            run(cx, actions::CloseOtherTabs);
        });
        refused(&workspace, cx, region, |cx| run(cx, actions::SplitOutRight));
        refused(&workspace, cx, region, |cx| run(cx, actions::SplitOutDown));
        refused(&workspace, cx, region, |cx| run(cx, actions::Collapse));
    }
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
    // In the centre the same key closes.
    run(cx, actions::FocusGroup { group: 2 });
    press(cx, "secondary-w");
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
}

/// What D160 leaves a dock: its tabs are switched, zoomed, moved in and out,
/// resized and closed by name, and it is hidden; and the keys of the
/// centre's groups are refused in it with several tabs, auto-hidden and
/// zoomed too.
#[gpui::test]
fn a_dock_still_does_the_rest(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let to = |region| actions::MoveToRegion { region };
    run(cx, actions::OpenLog);
    let log = focused(&workspace, cx).0;
    run(cx, actions::FocusGroup { group: 2 });
    run(cx, to(actions::RegionArg::Bottom));
    assert_eq!(groups(&workspace, cx), [vec![1, 2]], "a room moved in");
    assert_eq!(reading(&workspace, cx), Some(3));
    press(cx, "ctrl-tab");
    assert_eq!(focused(&workspace, cx).0, log, "the dock's other tab");
    let zoomed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.zoomed().is_some())
    };
    let refused = |cx: &mut VisualTestContext| {
        let before = focused(&workspace, cx);
        press(cx, "secondary-w");
        assert_eq!(focused(&workspace, cx), before);
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.starts_with("Refused: the bottom dock"), "{said}");
    };
    refused(cx);
    run(cx, actions::ToggleZoom);
    assert!(zoomed(cx));
    refused(cx);
    run(cx, actions::ToggleZoom);
    assert!(!zoomed(cx));
    let lines = dock(&workspace, Region::Bottom, cx).0;
    run(cx, actions::Taller);
    assert!(dock(&workspace, Region::Bottom, cx).0 > lines);
    run(cx, actions::ToggleDockAutoHide { side: Side::Bottom });
    assert_eq!(dock(&workspace, Region::Bottom, cx).1, Visibility::AutoHide);
    refused(cx);
    run(cx, panel::Close { panel: log });
    assert_eq!(reading(&workspace, cx), Some(3), "the tab beside it");
    run(cx, to(actions::RegionArg::Centre));
    assert_eq!(groups(&workspace, cx).concat().len(), 3, "and moved out");
}

/// `panel::Close` closes the panel it names, a dock's too, whatever has the
/// focus; the navigator's hides its dock, and a number no panel has is
/// refused.
#[gpui::test]
fn a_named_panel_closes_wherever_it_is(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::OpenLog);
    let (log, count) = focused(&workspace, cx);
    let third = panel_of(&workspace, 3, cx).raw();
    run(cx, panel::Close { panel: third });
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
    run(cx, panel::Close { panel: log });
    assert_eq!(focused(&workspace, cx).1, count - 2);
    assert_eq!(
        dock(&workspace, Region::Bottom, cx).1,
        Visibility::Hidden,
        "a dock that empties is hidden"
    );
    run(cx, actions::OpenNavigator);
    let (navigator, count) = focused(&workspace, cx);
    run(cx, panel::Close { panel: navigator });
    assert_eq!(dock(&workspace, Region::Left, cx).1, Visibility::Hidden);
    assert_eq!(focused(&workspace, cx).1, count, "it is only hidden");
    run(cx, panel::Close { panel: 9999 });
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
}

/// The bottom dock has a button that hides it in place of an X, and shown
/// again it has the same panel.
#[gpui::test]
fn a_dock_is_hidden_by_its_button(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenLog);
    let log = focused(&workspace, cx).0;
    let hide = drawn(cx, "kyubi.dock.bottom.hide.", "");
    click(cx, hide);
    assert_eq!(dock(&workspace, Region::Bottom, cx).1, Visibility::Hidden);
    run(cx, actions::OpenLog);
    assert_eq!(focused(&workspace, cx).0, log, "the same panel");
}

/// A right click on a room selects it and opens its menu; an entry does
/// with it what its key does.
#[gpui::test]
fn a_rooms_menu_opens_it(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    let second = entry_of(&workspace, 2, cx);
    let at = drawn(cx, "kyubi.panel.navigator.", &format!(".entry.{second}"));
    right_click(cx, at);
    assert_eq!(
        menu(&workspace, cx),
        Some((
            vec![
                "open",
                "open_tab",
                "open_right",
                "open_below",
                "mark",
                "members",
                "invite",
                "manage",
                "search",
                "info",
                "map",
                "levels",
                "mute",
                "why",
                "settings",
                "reset_settings",
                "leave"
            ],
            0
        ))
    );
    let beside = bounds(cx, "context-menu");
    let gap = beside.left() - at.x;
    assert!(
        gap > px(18.) && gap < px(28.),
        "{gap:?} for the pointer and the tip"
    );
    assert!(beside.top() < at.y && at.y < beside.top() + px(30.));
    assert_eq!(groups(&workspace, cx), [vec![1]], "nothing opened yet");
    // A right click elsewhere opens the menu of what is there instead.
    let third = entry_of(&workspace, 3, cx);
    let other = drawn(cx, "kyubi.panel.navigator.", &format!(".entry.{third}"));
    right_click(cx, other - point(px(60.), px(0.)));
    pick(cx, "open_tab");
    assert_eq!(groups(&workspace, cx), [vec![1, 3]]);
    let at = drawn(cx, "kyubi.panel.navigator.", &format!(".entry.{second}"));
    right_click(cx, at);
    pick(cx, "open_right");
    assert_eq!(menu(&workspace, cx), None);
    assert_eq!(groups(&workspace, cx), [vec![1, 3], vec![2]]);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// The bounds of the one pressable part whose ID starts and ends so.
fn whole(cx: &mut VisualTestContext, start: &str, end: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx).into_iter();
        let mut of = all.filter(|d| d.id.starts_with(start) && d.id.ends_with(end));
        of.next().expect("it is drawn").bounds
    })
}

/// D705: a menu stands clear of what it is for, wherever on it the pointer
/// was, and is at the same place when it was opened by key: under a tab,
/// and beside an account's picture.
#[gpui::test]
fn a_menu_stands_at_its_thing_not_at_the_pointer(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let first = panel_of(&workspace, 1, cx).raw();
    let tab = whole(cx, "kyubi.tab", &format!(".{first}"));
    let face = whole(cx, "kyubi.panel.navigator.", ".account.1");
    for (thing, under) in [(tab, true), (face, false)] {
        let corners = [
            thing.origin + point(px(3.), px(3.)),
            thing.center(),
            thing.bottom_right() - point(px(3.), px(3.)),
        ];
        let places = corners.map(|at| {
            right_click(cx, at);
            let menu = bounds(cx, "context-menu");
            press(cx, "escape");
            menu
        });
        let [menu, ..] = places;
        assert_eq!(places, [menu; 3], "the pointer's place does not matter");
        let gap = if under {
            menu.top() - thing.bottom()
        } else {
            menu.left() - thing.right()
        };
        assert!(gap > px(8.) && gap < px(16.), "{gap:?} for the tip");
        let middle = thing.center();
        if under {
            assert!(menu.left() < middle.x && middle.x < menu.right());
        } else {
            assert!(menu.top() < middle.y && middle.y < menu.bottom());
        }
    }
}

/// D705: letting go of the right button does nothing, even where the menu
/// has no place but under the pointer.
#[gpui::test]
fn letting_go_of_the_right_button_presses_no_entry(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let second = entry_of(&workspace, 2, cx);
    let at = drawn(cx, "kyubi.panel.navigator.", &format!(".entry.{second}"));
    right_click(cx, at);
    let entry = bounds(cx, "context-menu").center();
    cx.simulate_mouse_up(entry, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    assert!(menu(&workspace, cx).is_some(), "the menu stays open");
    assert!(groups(&workspace, cx).concat().is_empty(), "nothing opened");
}

/// The interned key of room `room` of the first account.
fn entry_of(workspace: &Entity<Workspace>, room: u64, cx: &mut VisualTestContext) -> u64 {
    workspace.update(cx, |ws, _| ws.timeline_context(0, RoomKey(room)).raw())
}

/// `.`, `shift-f10` and the menu key open the menu of what is selected; the
/// arrows move in it and wrap, `enter` runs the entry, and `escape` leaves
/// everything as it was, the focus too.
#[gpui::test]
fn a_menu_is_used_by_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let navigator = focused(&workspace, cx);
    for keys in [".", "shift-f10", "menu"] {
        press(cx, keys);
        assert_eq!(menu(&workspace, cx).map(|m| m.1), Some(0), "{keys}");
        press(cx, "escape");
        assert_eq!(menu(&workspace, cx), None, "{keys}");
        assert_eq!(focused(&workspace, cx), navigator);
    }
    // Opened over itself it is one menu, and one `escape` leaves it.
    press(cx, "shift-f10 shift-f10");
    assert!(menu(&workspace, cx).is_some());
    press(cx, "escape");
    assert_eq!(menu(&workspace, cx), None);
    // The navigator has the keys again.
    press(cx, "j .");
    press(cx, "up");
    let (entries, selected) = menu(&workspace, cx).expect("the menu");
    assert_eq!(selected + 1, entries.len(), "wraps");
    press(cx, "down down enter");
    assert_eq!(menu(&workspace, cx), None);
    assert_eq!(open(&workspace, cx), [(2, false)], "in a new tab");
    // In a composer `.` is typed, and a menu gives it the keys back.
    press(cx, "i .");
    assert_eq!(menu(&workspace, cx), None);
    run(cx, Open::default());
    assert!(menu(&workspace, cx).is_some());
    press(cx, "escape");
    cx.simulate_input("x");
    cx.run_until_parked();
    let panel = panel_of(&workspace, 2, cx).raw();
    let draft = cx.update(|_, cx| {
        let composer = &workspace.read(cx).composers[&panel];
        composer.read(cx).value().to_string()
    });
    assert_eq!(draft, ".x", "the composer has the keys back");
}

/// A message's menu is of the message under the pointer, whatever was
/// selected, and its entries act on it.
#[gpui::test]
fn a_messages_menu_acts_on_it(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = messages(cx);
    run(cx, crate::accounts::SelectRow { row: 7 });
    let at = drawn(cx, "kyubi.panel.timeline.", ".row.6");
    right_click(cx, at);
    let shown = entries(&workspace, cx);
    for id in ["reply", "react", "quote", "copy", "link", "source"] {
        assert!(shown.contains(&id), "{id} in {shown:?}");
    }
    // The modules that pin and report are not linked here, and the palette
    // offers none of their actions either.
    assert!(!shown.contains(&"pin"), "{shown:?}");
    assert_eq!(selected_row(&workspace, panel, cx), Some(RowKey(6)));
    pick(cx, "copy");
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some("message 6"));
}

/// A subject that is gone when an entry is chosen is said to be gone, and
/// nothing is done to what took its place.
#[gpui::test]
fn a_menu_of_what_is_gone_does_nothing(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let first = entry_of(&workspace, 1, cx);
    let at = drawn(cx, "kyubi.panel.navigator.", &format!(".entry.{first}"));
    right_click(cx, at);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        model.rooms.remove(0);
        model.tab_rooms.remove(0);
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(menu(&workspace, cx), None);
    assert_eq!(open(&workspace, cx), []);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
    // One that is gone before has no menu at all.
    let on = Some(Subject::Room {
        entry: first,
        under: None,
    });
    run(cx, Open { on, at: None });
    assert_eq!(menu(&workspace, cx), None);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
}

/// A tab's menu closes and moves that tab, not the active one. In the centre
/// it splits; in a dock it does not, and hides the dock.
#[gpui::test]
fn a_tabs_menu_follows_where_it_is(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let first = panel_of(&workspace, 1, cx).raw();
    let at = drawn(cx, "kyubi.tab", &format!(".{first}"));
    right_click(cx, at);
    assert_eq!(
        entries(&workspace, cx),
        [
            "pin_tab",
            "unread",
            "mark_read",
            "search",
            "info",
            "map",
            "close",
            "close_others",
            "close_group",
            "reopen",
            "split_right",
            "split_down",
            "zoom",
            "collapse",
            "save_layout",
            "layouts",
            "to_right",
            "to_bottom",
            "members",
            "invite",
            "manage",
            "leave"
        ]
    );
    assert_eq!(reading(&workspace, cx), Some(2), "it is not shown yet");
    pick(cx, "to_bottom");
    assert_eq!(groups(&workspace, cx), [vec![2], vec![3]]);
    assert_eq!(reading(&workspace, cx), Some(1), "in the bottom dock");
    let on = Some(Subject::Panel { panel: first });
    run(cx, Open { on, at: None });
    assert_eq!(
        entries(&workspace, cx),
        [
            "unread",
            "mark_read",
            "search",
            "info",
            "map",
            "close",
            "save_layout",
            "layouts",
            "to_centre",
            "to_right",
            "toggle",
            "auto_hide",
            "members",
            "invite",
            "manage",
            "leave"
        ]
    );
    pick(cx, "close");
    assert_eq!(open(&workspace, cx).len(), 2);
    assert_eq!(groups(&workspace, cx), [vec![2], vec![3]]);
}

/// A narrow room header leaves buttons out, the splits first, and never the
/// one that closes it. A button in their place has them all in its menu,
/// and so has the header's.
#[gpui::test]
fn a_narrow_header_has_the_rest_in_its_menu(cx: &mut TestAppContext) {
    fn buttons(cx: &mut VisualTestContext, panel: u64) -> Vec<String> {
        let start = format!("kyubi.panel.timeline.{panel}.");
        let names = [
            "search",
            "info",
            "members",
            "split_right",
            "split_down",
            "more",
            "close",
        ];
        cx.update(|window, cx| {
            Pressables::drawn(window, cx)
                .iter()
                .filter_map(|d| d.id.strip_prefix(&start))
                .filter(|id| names.contains(id))
                .map(str::to_owned)
                .collect()
        })
    }
    let (workspace, cx, panel) = messages(cx);
    // The dock beside it would give way first.
    run(cx, actions::ToggleDock { side: Side::Left });
    let resize = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.run_until_parked();
    };
    resize(700., cx);
    let all = [
        "search",
        "info",
        "members",
        "split_right",
        "split_down",
        "close",
    ];
    assert_eq!(buttons(cx, panel), all);
    resize(450., cx);
    assert_eq!(
        buttons(cx, panel),
        ["search", "info", "members", "more", "close"]
    );
    resize(300., cx);
    assert_eq!(buttons(cx, panel), ["more", "close"]);
    let at = drawn(cx, "kyubi.panel.timeline.", ".more");
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    let shown = entries(&workspace, cx);
    for id in ["search", "info", "members", "split_right", "split_down"] {
        assert!(shown.contains(&id), "{id} in {shown:?}");
    }
    pick(cx, "split_right");
    assert_eq!(groups(&workspace, cx).len(), 2);
}

/// The navigator's menu only shows and hides it, a dock's button in the
/// window bar has the dock's menu, and an account's names the account.
#[gpui::test]
fn docks_and_accounts_have_menus(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let (navigator, _) = focused(&workspace, cx);
    let on = Some(Subject::Panel { panel: navigator });
    run(cx, Open { on, at: None });
    assert_eq!(entries(&workspace, cx), ["toggle", "auto_hide"]);
    press(cx, "escape");
    let at = drawn(cx, "kyubi.bar.dock", ".left");
    right_click(cx, at);
    assert_eq!(entries(&workspace, cx), ["toggle", "auto_hide"]);
    pick(cx, "auto_hide");
    assert_eq!(dock(&workspace, Region::Left, cx).1, Visibility::AutoHide);
    let on = Some(Subject::Dock { side: Side::Left });
    run(cx, Open { on, at: None });
    // Hidden, and still by itself when it is not in use (D491).
    pick(cx, "toggle");
    assert_eq!(dock(&workspace, Region::Left, cx).1, Visibility::AutoHide);
    assert!(!workspace.read_with(cx, |ws, _| ws.dock_is_drawn(Region::Left)));
    run(cx, actions::OpenNavigator);
    let at = drawn(cx, "kyubi.panel.navigator.", ".account.1");
    right_click(cx, at);
    let direct = [
        "browse",
        "pause",
        "connection",
        "devices",
        "verify",
        "settings",
        "mute",
        "rail",
        "manage",
        "remove",
    ];
    assert_eq!(entries(&workspace, cx), direct);
    press(cx, "escape");
    // The status bar has the same menu, and an account over Tor a new
    // circuit in it. Neither ends an account on its homeserver (D540).
    workspace.update(cx, |ws, cx| {
        ws.accounts[0].policy = kyubi_core::egress::NetworkPolicy::Tor;
        cx.notify();
    });
    cx.run_until_parked();
    let mut over_tor = direct.to_vec();
    over_tor.insert(2, "circuit");
    over_tor.insert(3, "new_circuit");
    for (start, end) in [
        ("kyubi.panel.navigator.", ".account.1"),
        ("kyubi.status", ".account.1"),
    ] {
        let at = drawn(cx, start, end);
        right_click(cx, at);
        assert_eq!(entries(&workspace, cx), over_tor, "{start}");
        press(cx, "escape");
    }
    // An account that is not there has none.
    let on = Some(Subject::Account { account: 9 });
    run(cx, Open { on, at: None });
    assert_eq!(menu(&workspace, cx), None);
}

/// The two pinned tabs of the navigator's strip are shown from their menus,
/// and neither is a space to browse (D176).
#[gpui::test]
fn the_pinned_tabs_are_no_spaces(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    for tab in ["direct", "outside"] {
        let at = drawn(cx, "kyubi.panel.navigator.", &format!(".tab.{tab}"));
        right_click(cx, at);
        assert_eq!(entries(&workspace, cx), ["show"], "{tab}");
        pick(cx, "show");
        let shown = cx.update(|_, cx| tab_key(workspace.read(cx).nav.tab));
        assert_eq!(shown, tab);
    }
}

/// A member's menu is of the member under the pointer.
#[gpui::test]
fn a_member_has_a_menu(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, super::members::actions::OpenMembers);
    let mut read = members_two();
    let MembersEvent::List { rights, .. } = &mut read;
    *rights = Some(ordinary());
    workspace.update(cx, |ws, cx| ws.members_event(0, read, cx));
    cx.run_until_parked();
    let (panel, _) = focused(&workspace, cx);
    let at = drawn(cx, "kyubi.panel.", ".member.42");
    right_click(cx, at);
    assert_eq!(
        entries(&workspace, cx),
        [
            "profile",
            "profile_right",
            "map",
            "chat",
            "verify",
            "share_history",
            "role"
        ]
    );
    // The role is only said here: the keys go past it.
    press(cx, "k");
    assert_eq!(menu(&workspace, cx).map(|(_, at)| at), Some(5));
    press(cx, "j");
    assert_eq!(menu(&workspace, cx).map(|(_, at)| at), Some(0));
    let selected = cx.update(|_, cx| workspace.read(cx).members_selected(panel));
    assert_eq!(selected.map(|m| m.0), Some(42));
}

/// A tooltip that waits when the menu opens is not drawn over it.
#[gpui::test]
fn no_tooltip_covers_a_menu(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let at = drawn(cx, "kyubi.bar.dock", ".left");
    let rest = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.debug_bounds("tip").is_some()
    };
    cx.simulate_mouse_move(at, None, Modifiers::default());
    right_click(cx, at);
    assert!(menu(&workspace, cx).is_some());
    assert!(!rest(cx));
    press(cx, "escape");
    cx.simulate_mouse_move(point(px(600.), px(400.)), None, Modifiers::default());
    assert!(!rest(cx));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    assert!(rest(cx), "without a menu it is drawn");
}

/// A press outside closes the menu, opening the palette closes it, and a
/// menu that would pass the window's edge is moved inside.
#[gpui::test]
fn a_menu_closes_and_stays_in_the_window(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = messages(cx);
    let window = cx.update(|window, _| window.viewport_size());
    let on = Some(Subject::Row { panel, row: 7 });
    let corner = At {
        x: f32::from(window.width) - 3.,
        y: f32::from(window.height) - 3.,
    };
    run(
        cx,
        Open {
            on: on.clone(),
            at: Some(corner),
        },
    );
    let menu_at = bounds(cx, "context-menu");
    assert!(menu_at.right() < window.width, "{menu_at:?}");
    assert!(menu_at.bottom() < window.height, "{menu_at:?}");
    click(cx, menu_at.origin - point(px(20.), px(20.)));
    assert_eq!(menu(&workspace, cx), None);
    run(cx, Open { on, at: None });
    assert!(menu(&workspace, cx).is_some());
    run(cx, actions::palette::Open);
    assert_eq!(menu(&workspace, cx), None);
    assert!(cx.update(|_, cx| workspace.read(cx).palette.is_some()));
}

/// A menu taller than the window scrolls with the keys: the selected entry
/// is drawn inside the window, whichever way the keys go (B498).
#[gpui::test]
fn a_tall_menu_scrolls_with_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let first = panel_of(&workspace, 1, cx).raw();
    let low = px(300.);
    cx.simulate_resize(gpui::size(px(1000.), low));
    let at = drawn(cx, "kyubi.tab", &format!(".{first}"));
    right_click(cx, at);
    let (items, _) = menu(&workspace, cx).expect("the menu");
    let mut steps = vec!["down"; items.len()];
    steps.extend(vec!["up"; items.len()]);
    for step in steps {
        press(cx, step);
        let (items, selected) = menu(&workspace, cx).expect("the menu");
        let id = format!("kyubi.menu.item.{}", items[selected]);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let row = cx.update(|window, cx| {
            let mut all = Pressables::drawn(window, cx).into_iter();
            all.find(|p| p.id.as_ref() == id).expect("drawn").bounds
        });
        assert!(row.top() >= px(0.) && row.bottom() <= low, "{id}: {row:?}");
    }
}
