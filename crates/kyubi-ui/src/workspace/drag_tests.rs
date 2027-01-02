// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of previews (D99), of dragging (D100, D102) and of the actions the
//! `kyubi` preset brought (D101), each through the action a key, a click or
//! a drop dispatches, and two drags by the mouse. Which zone a point is in
//! and where a drop lands are the core's, proved there (DP-1 and on).

use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext,
    point, px,
};
use kyubi_core::layout::{PanelId, Region};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_settings::groups::KeymapPreset;

use super::preset_tests::workspace_with;
use super::{PanelKind, Workspace};
use crate::accounts::navigator;
use crate::actions::panel::{Drop, KeepOpen, Place, What};
use crate::actions::{self, Towards};

pub(super) fn entry(key: u64, space: bool) -> RoomEntry {
    RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(key),
        name: format!("room {key}"),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        space,
        encrypted: true,
        topic: None,
        face: Face::default(),
        address: format!("#room{key}:example.org"),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// A workspace with the `kyubi` preset and an account whose navigator lists
/// rooms 1, 2 and 3, with focus on the navigator and room 1 selected.
pub(super) fn rooms(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        model.rooms.clear();
        for key in 1..=3 {
            model.rooms.push_back(entry(key, false));
            model.tab_rooms.push_back(entry(key, false));
        }
        cx.notify();
    });
    run(cx, actions::OpenNavigator);
    (workspace, cx)
}

pub(super) fn run(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

/// Types `keys`, each `P-` in them the panel modifier of the host system
/// (D119).
pub(super) fn press(cx: &mut VisualTestContext, keys: &str) {
    let keys = keys.replace(
        "P-",
        crate::keymap::panel_modifier(crate::keymap::host_os()),
    );
    cx.simulate_keystrokes(&keys);
    cx.run_until_parked();
}

/// The open rooms in the layout's order of panels, each with whether it is
/// a preview.
pub(super) fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(u64, bool)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter_map(|p| match ws.panel_kind(p) {
                PanelKind::Timeline(_, room) => Some((room.0, ws.layout.is_preview(p))),
                _ => None,
            })
            .collect()
    })
}

/// The room of the focused panel.
pub(super) fn reading(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_kind(ws.layout.focused_panel()) {
            PanelKind::Timeline(_, room) => Some(room.0),
            _ => None,
        }
    })
}

/// The panel that shows `room`.
pub(super) fn panel_of(
    workspace: &Entity<Workspace>,
    room: u64,
    cx: &mut VisualTestContext,
) -> PanelId {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::Timeline(0, RoomKey(room)))
            .expect("the room is open")
    })
}

/// The centre's groups in reading order, each with the rooms of its tabs.
pub(super) fn groups(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Vec<u64>> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .reading_order(Region::Centre)
            .into_iter()
            .filter_map(|g| match ws.layout.node(g)? {
                kyubi_core::layout::NodeView::TabGroup { panels, .. } => Some(
                    panels
                        .into_iter()
                        .filter_map(|p| match ws.panel_kind(p) {
                            PanelKind::Timeline(_, room) => Some(room.0),
                            _ => None,
                        })
                        .collect(),
                ),
                kyubi_core::layout::NodeView::Split { .. } => None,
            })
            .collect()
    })
}

/// The status line's text.
pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// `p` and `enter` open a preview, which the next one replaces; `p` leaves
/// focus in the navigator and `enter` goes to the room, which stays a
/// preview. `shift-enter` keeps it.
#[gpui::test]
fn a_preview_is_replaced_until_it_is_kept(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "p");
    assert_eq!(open(&workspace, cx), [(1, true)]);
    assert_eq!(reading(&workspace, cx), None, "focus stays");
    press(cx, "j enter");
    assert_eq!(open(&workspace, cx), [(2, true)]);
    assert_eq!(reading(&workspace, cx), Some(2));
    // Reading it does not keep it (D99).
    run(cx, actions::OpenNavigator);
    press(cx, "j p");
    assert_eq!(open(&workspace, cx), [(3, true)]);
    press(cx, "shift-enter");
    assert_eq!(open(&workspace, cx), [(3, false)]);
    assert_eq!(reading(&workspace, cx), Some(3));
    run(cx, actions::OpenNavigator);
    press(cx, "k p");
    assert_eq!(open(&workspace, cx), [(3, false), (2, true)]);
}

/// Opening a room to stay leaves the preview of another room where it is:
/// `v` makes a group beside it.
#[gpui::test]
fn a_kept_room_leaves_the_preview(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "p j v");
    assert_eq!(open(&workspace, cx), [(1, true), (2, false)]);
    assert_eq!(groups(&workspace, cx), [vec![1], vec![2]]);
}

/// `shift-p` keeps the focused preview, and the navigator's from the
/// navigator; with none there is nothing to keep.
#[gpui::test]
fn shift_p_keeps_a_preview(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "p shift-p");
    assert_eq!(open(&workspace, cx), [(1, false)]);
    press(cx, "j enter shift-p");
    assert_eq!(open(&workspace, cx), [(1, false), (2, false)]);
    press(cx, "shift-p");
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
}

/// A draft typed in a preview keeps it, and the draft is not interrupted.
#[gpui::test]
fn a_draft_keeps_a_preview(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "enter i");
    assert_eq!(open(&workspace, cx), [(1, true)]);
    cx.simulate_input("hi");
    cx.run_until_parked();
    assert_eq!(open(&workspace, cx), [(1, false)]);
    let panel = panel_of(&workspace, 1, cx);
    let (typing, draft) = cx.update(|window, cx| {
        let composer = workspace.read(cx).composers[&panel.raw()].read(cx);
        (
            composer.focus_handle(cx).is_focused(window),
            composer.value().to_string(),
        )
    });
    assert!(typing, "the composer keeps focus");
    assert_eq!(draft, "hi");
}

/// A room of the navigator is dropped on the start panel, on an edge and on
/// a group's middle; a panel is dropped from one group into another; and a
/// space is not dropped anywhere.
#[gpui::test]
fn a_drop_opens_a_room_or_moves_a_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let (start, keys) = cx.update(|_, cx| {
        workspace.update(cx, |ws, _| {
            let group = ws.layout.reading_order(Region::Centre)[0];
            let start = ws
                .layout
                .panels()
                .into_iter()
                .find(|p| ws.layout.group_of(*p) == Some(group))
                .expect("the start panel");
            let keys: Vec<u64> = [1, 2, 3, 4]
                .map(|room| ws.timeline_context(0, RoomKey(room)).raw())
                .to_vec();
            let space = entry(4, true);
            ws.accounts[0].rooms.push_back(space);
            (start.raw(), keys)
        })
    });
    let entry = |room: usize| What::Entry(keys[room - 1]);
    run(
        cx,
        Drop {
            what: entry(1),
            onto: start,
            place: Place::Right,
        },
    );
    assert_eq!(
        groups(&workspace, cx),
        [vec![1]],
        "a start panel is replaced"
    );
    assert_eq!(open(&workspace, cx), [(1, false)], "a drop keeps");
    assert_eq!(reading(&workspace, cx), Some(1), "and focuses");
    let first = panel_of(&workspace, 1, cx).raw();
    run(
        cx,
        Drop {
            what: entry(2),
            onto: first,
            place: Place::Left,
        },
    );
    assert_eq!(groups(&workspace, cx), [vec![2], vec![1]]);
    run(
        cx,
        Drop {
            what: entry(3),
            onto: first,
            place: Place::Tab(0),
        },
    );
    assert_eq!(groups(&workspace, cx), [vec![2], vec![3, 1]]);
    assert_eq!(reading(&workspace, cx), Some(3));
    // A panel moves, and the group it leaves empty goes.
    let second = panel_of(&workspace, 2, cx).raw();
    run(
        cx,
        Drop {
            what: What::Panel(second),
            onto: first,
            place: Place::Centre,
        },
    );
    assert_eq!(groups(&workspace, cx), [vec![3, 1, 2]]);
    // A room that is open already moves too, rather than open twice.
    run(
        cx,
        Drop {
            what: entry(3),
            onto: first,
            place: Place::Bottom,
        },
    );
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
    run(
        cx,
        Drop {
            what: entry(4),
            onto: first,
            place: Place::Centre,
        },
    );
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "a space: {said}");
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
}

/// Nothing is dropped on the navigator, and it is not moved (D94).
#[gpui::test]
fn the_navigator_is_neither_dragged_nor_dropped_on(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let navigator = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    press(cx, "shift-enter");
    let room = panel_of(&workspace, 1, cx).raw();
    for (what, onto) in [(room, navigator), (navigator, room)] {
        run(
            cx,
            Drop {
                what: What::Panel(what),
                onto,
                place: Place::Centre,
            },
        );
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.starts_with("Refused"), "{said}");
    }
}

/// `P-shift-l` and `P-shift-h` move the focused panel: out of its
/// group into a new one at that edge, and into the group that lies there.
#[gpui::test]
fn a_panel_moves_by_key(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenNavigator);
    press(cx, "j shift-enter");
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
    press(cx, "P-shift-l");
    assert_eq!(groups(&workspace, cx), [vec![1], vec![2]]);
    press(cx, "P-shift-h");
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
    run(
        cx,
        actions::MovePanel {
            direction: Towards::Down,
        },
    );
    assert_eq!(groups(&workspace, cx), [vec![1], vec![2]]);
    // The n-th group is the palette's since D119; `alt-1` is the focused
    // group's first tab (D860).
    run(cx, actions::FocusGroup { group: 1 });
    assert_eq!(reading(&workspace, cx), Some(1));
    run(cx, actions::FocusGroup { group: 2 });
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// Rooms 1 and 2 in one group, 2 a preview and active, and room 3 in a
/// group to its right.
pub(super) fn two_and_one(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenNavigator);
    press(cx, "j j shift-enter P-shift-l P-h");
    run(cx, actions::OpenNavigator);
    press(cx, "k enter");
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
    assert_eq!(
        sorted(open(&workspace, cx)),
        [(1, false), (2, true), (3, false)],
        "the group's active tab is a preview"
    );
    (workspace, cx)
}

/// The rooms of `open` by number.
fn sorted(mut rooms: Vec<(u64, bool)>) -> Vec<(u64, bool)> {
    rooms.sort_unstable();
    rooms
}

/// Drops the group that holds panel `group` onto the one that holds `onto`.
fn drop_group(cx: &mut VisualTestContext, group: u64, onto: u64, place: Place) {
    let what = What::Group(group);
    run(cx, Drop { what, onto, place });
}

/// A group is dropped with all its tabs. On itself nothing happens, on an
/// edge it is a group there, and in another group its tabs join in their
/// order, last or where they were dropped. The tab that was active stays so
/// and has focus, and its preview is kept (D102).
#[gpui::test]
fn a_group_is_dropped_with_its_tabs(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let [first, second, third] = [1, 2, 3].map(|room| panel_of(&workspace, room, cx).raw());
    for place in [Place::Centre, Place::Left, Place::Tab(2)] {
        drop_group(cx, first, second, place);
        assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]], "on itself");
        assert_eq!(
            sorted(open(&workspace, cx))[1],
            (2, true),
            "and changes nothing"
        );
        assert_eq!(status(&workspace, cx), None);
    }
    drop_group(cx, first, third, Place::Right);
    assert_eq!(groups(&workspace, cx), [vec![3], vec![1, 2]]);
    assert_eq!(
        sorted(open(&workspace, cx)),
        [(1, false), (2, false), (3, false)],
        "what is dropped is kept"
    );
    assert_eq!(reading(&workspace, cx), Some(2));
    drop_group(cx, second, third, Place::Tab(0));
    assert_eq!(groups(&workspace, cx), [vec![1, 2, 3]]);
    assert_eq!(reading(&workspace, cx), Some(2), "the same tab is active");
    drop_group(cx, 9999, third, Place::Centre);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
}

/// The middle of another group takes the tabs last, also from a dock into
/// the centre, where a dock's panels are.
#[gpui::test]
fn a_group_joins_one_in_another_region(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let [first, third] = [1, 3].map(|room| panel_of(&workspace, room, cx).raw());
    run(
        cx,
        actions::MoveGroupToRegion {
            region: actions::RegionArg::Right,
        },
    );
    assert_eq!(
        groups(&workspace, cx),
        [vec![3]],
        "the group is in the dock"
    );
    drop_group(cx, first, third, Place::Centre);
    assert_eq!(groups(&workspace, cx), [vec![3, 1, 2]]);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// The navigator's group is not dragged, and no group is dropped on it
/// (D94).
#[gpui::test]
fn the_navigators_group_stays(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(cx, actions::OpenNavigator);
    let navigator = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let first = panel_of(&workspace, 1, cx).raw();
    for (group, onto) in [(first, navigator), (navigator, first)] {
        drop_group(cx, group, onto, Place::Centre);
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.starts_with("Refused"), "{said}");
    }
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
}

/// `P-shift-right` and `P-shift-left` move the focused group past the one
/// beside it, and with none there it stays.
#[gpui::test]
fn a_group_moves_by_key(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    press(cx, "P-shift-right");
    assert_eq!(groups(&workspace, cx), [vec![3], vec![1, 2]]);
    press(cx, "P-shift-right");
    assert_eq!(groups(&workspace, cx), [vec![3], vec![1, 2]]);
    assert_eq!(status(&workspace, cx), None);
    press(cx, "P-shift-left");
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// `secondary-w` closes the panel from its composer, `secondary-shift-t`
/// brings it back, and `alt-left` and `alt-right` walk the panels that had
/// focus.
#[gpui::test]
fn a_closed_panel_comes_back(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenNavigator);
    press(cx, "j shift-enter i secondary-w");
    assert_eq!(open(&workspace, cx), [(1, false)]);
    press(cx, "secondary-shift-t");
    assert_eq!(open(&workspace, cx), [(1, false), (2, false)]);
    assert_eq!(reading(&workspace, cx), Some(2));
    press(cx, "ctrl-tab");
    assert_eq!(reading(&workspace, cx), Some(1));
    press(cx, "alt-left");
    assert_eq!(reading(&workspace, cx), Some(2));
    press(cx, "alt-right");
    assert_eq!(reading(&workspace, cx), Some(1));
}

/// A drag by the mouse: the header of a room that has no tab is dragged
/// onto the middle of the group beside it, and the room joins that group.
#[gpui::test]
fn a_header_is_dragged_onto_another_group(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "shift-enter");
    run(cx, actions::OpenNavigator);
    press(cx, "j shift-enter P-shift-l");
    assert_eq!(groups(&workspace, cx), [vec![1], vec![2]]);
    // Below the window bar, in the left group's header, past its edge.
    drag_right(cx, |_| px(40.), 0.5);
    assert_eq!(groups(&workspace, cx), [vec![2, 1]]);
    assert_eq!(reading(&workspace, cx), Some(1));
}

/// Hides the left dock, so that the centre is the window's whole width, and
/// drags from 20 pixels below the window bar, at the place `from` gives for
/// the width, to the right group, `across` of the way over it.
fn drag_right(cx: &mut VisualTestContext, from: impl Fn(Pixels) -> Pixels, across: f32) {
    run(
        cx,
        actions::ToggleDock {
            side: actions::Side::Left,
        },
    );
    let size = cx.update(|window, _| window.viewport_size());
    let from = point(from(size.width), px(36. + 20.));
    let onto = point(size.width * (0.5 + across / 2.), size.height * 0.5);
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(-12.), px(4.)), MouseButton::Left, none);
    cx.simulate_mouse_move(onto, MouseButton::Left, none);
    cx.run_until_parked();
    cx.simulate_mouse_up(onto, MouseButton::Left, none);
    cx.run_until_parked();
    let dragging = cx.update(|_, cx| cx.has_active_drag());
    assert!(!dragging);
}

/// The X at the end of a lone room's header closes it. With tabs, the tab
/// has the X and the header none.
#[gpui::test]
fn a_lone_rooms_header_closes_it(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    run(
        cx,
        actions::ToggleDock {
            side: actions::Side::Left,
        },
    );
    let width = cx.update(|window, _| window.viewport_size()).width;
    // In the right group's header, 8 pixels of padding and half a button in.
    let close = point(width - px(8. + 13.), px(36. + 20.));
    cx.simulate_click(close, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(groups(&workspace, cx), [vec![1, 2]]);
}

/// A drag by the mouse: the free end of a tab bar drags the group, here
/// onto the right edge of the group beside it.
#[gpui::test]
fn a_group_is_dragged_by_its_tab_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    drag_right(cx, |width| width * 0.5 - px(24.), 0.9);
    assert_eq!(groups(&workspace, cx), [vec![3], vec![1, 2]]);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// A numbered `panel::KeepOpen`, as a double click on a tab sends it, keeps
/// that panel and no other, and a number no panel has is refused.
#[gpui::test]
fn a_tab_is_kept_by_its_number(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "p");
    run(cx, KeepOpen { panel: Some(9999) });
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
    assert_eq!(open(&workspace, cx), [(1, true)]);
    let panel = panel_of(&workspace, 1, cx).raw();
    run(cx, KeepOpen { panel: Some(panel) });
    assert_eq!(open(&workspace, cx), [(1, false)]);
    run(cx, navigator::SelectNext);
    press(cx, "p");
    assert_eq!(open(&workspace, cx), [(1, false), (2, true)]);
}
