// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the layout presets and their actions
//! ([ui-and-keyboard.md, Layout presets and saved layouts](../../../../docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)):
//! each preset loads through the core's loader, a new window starts with
//! `classic`, `space w o` lists the layouts, opening one
//! keeps the room being read and its draft and no state of a replaced
//! panel, `space w r` resets to `classic`, and an unknown name is refused.

use gpui::{Entity, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::{Layout, OpenKind, PanelId, ProfileRef, Region, Visibility};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{Keymap, KeymapPreset};

use super::layouts::{NAVIGATOR_EM, Preset};
use super::preset_tests::workspace_with;
use super::{PanelKind, Workspace, node_name};
use crate::actions;
use crate::views::ViewKind;

/// What the panels of `region` show, in the order of their numbers.
fn kinds(
    workspace: &Entity<Workspace>,
    region: Region,
    cx: &mut VisualTestContext,
) -> Vec<PanelKind> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter(|p| ws.layout.group_of(*p).and_then(|g| ws.layout.region_of(g)) == Some(region))
            .map(|p| ws.panel_kind(p))
            .collect()
    })
}

/// The centre's tab groups, in reading order.
fn centre_groups(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        workspace
            .read(cx)
            .layout
            .reading_order(Region::Centre)
            .len()
    })
}

/// The focused panel.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// The draft of `panel`'s composer, if it has one.
fn draft(
    workspace: &Entity<Workspace>,
    panel: PanelId,
    cx: &mut VisualTestContext,
) -> Option<String> {
    cx.update(|_, cx| {
        workspace
            .read(cx)
            .composers
            .get(&panel.raw())
            .map(|c| c.read(cx).value().to_string())
    })
}

/// Opens room 1 of account 1 and types `text` into its composer; returns
/// the timeline panel.
fn open_room_with_draft(
    workspace: &Entity<Workspace>,
    text: &str,
    cx: &mut VisualTestContext,
) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let timeline = focused(workspace, cx);
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).panel_kind(timeline)),
        PanelKind::Timeline(0, RoomKey(1)),
        "the room is open and focused"
    );
    let typed = text.to_owned();
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&timeline.raw()).cloned();
        if let Some(composer) = composer {
            composer.update(cx, |state, cx| state.set_value(typed, window, cx));
        }
    });
    cx.run_until_parked();
    assert_eq!(draft(workspace, timeline, cx).as_deref(), Some(text));
    timeline
}

/// Each preset is a well-formed description: the core's loader takes it.
#[test]
fn each_preset_loads_through_the_core() {
    for preset in Preset::ALL {
        let loaded = Layout::from_nested(&preset.desc(), ViewKind::Start.key(), ProfileRef::new(0));
        assert!(loaded.is_ok(), "{preset:?}");
    }
}

/// A new window starts with `classic`: the start panel alone in the
/// centre, the navigator focused in the shown left dock, and the right and
/// bottom docks empty and hidden.
#[gpui::test]
fn a_new_window_starts_with_the_classic_preset(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, Keymap::vim(KeymapPreset::Standard));
    assert_eq!(
        kinds(&workspace, Region::Centre, cx),
        [PanelKind::View(ViewKind::Start)]
    );
    assert_eq!(
        kinds(&workspace, Region::Left, cx),
        [PanelKind::View(ViewKind::Navigator)]
    );
    assert_eq!(
        kinds(&workspace, Region::Right, cx),
        Vec::<PanelKind>::new()
    );
    assert_eq!(
        kinds(&workspace, Region::Bottom, cx),
        Vec::<PanelKind>::new()
    );
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.layout.dock_visibility(Region::Left), Visibility::Shown);
        assert_eq!(ws.layout.dock_size(Region::Left), NAVIGATOR_EM);
        assert_eq!(ws.layout.dock_visibility(Region::Right), Visibility::Hidden);
        assert_eq!(
            ws.layout.dock_visibility(Region::Bottom),
            Visibility::Hidden
        );
        assert_eq!(ws.layout.region_of(ws.layout.focus()), Some(Region::Left));
        assert!(ws.status.is_none(), "the preset loaded");
    });
}

/// `space w o` lists the layouts; its "two chats" entry
/// replaces the workspace, carrying the room being read, with its draft,
/// into the first centre group, and no other panel keeps a composer. Then
/// `space w r` resets to `classic`, carrying the room again.
#[gpui::test]
fn opening_a_layout_keeps_the_room_being_read_and_its_draft(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, Keymap::vim(KeymapPreset::Standard));
    let before = open_room_with_draft(&workspace, "a draft", cx);

    cx.simulate_keystrokes("space w o");
    cx.run_until_parked();
    let list = cx
        .update(|_, cx| workspace.read(cx).layout_list.clone())
        .expect("space w o opens the list");
    let shown = cx.update(|_, cx| list.read(cx).shown());
    assert_eq!(shown, ["Classic", "Two chats"]);
    // "two chats" is the second entry.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| workspace.read(cx).layout_list.is_none()),
        "the list closed"
    );

    assert_eq!(centre_groups(&workspace, cx), 2, "two chats");
    let carried = focused(&workspace, cx);
    assert_ne!(
        carried, before,
        "the loaded workspace numbers its panels afresh"
    );
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).panel_kind(carried)),
        PanelKind::Timeline(0, RoomKey(1)),
        "the room being read is carried and focused"
    );
    assert_eq!(draft(&workspace, carried, cx).as_deref(), Some("a draft"));
    let composers: Vec<u64> =
        cx.update(|_, cx| workspace.read(cx).composers.keys().copied().collect());
    assert_eq!(
        composers,
        [carried.raw()],
        "no other panel keeps a composer"
    );

    cx.simulate_keystrokes("space w r");
    cx.run_until_parked();
    assert_eq!(centre_groups(&workspace, cx), 1, "classic");
    let reset = focused(&workspace, cx);
    assert_eq!(
        kinds(&workspace, Region::Centre, cx),
        [PanelKind::Timeline(0, RoomKey(1))]
    );
    assert_eq!(
        kinds(&workspace, Region::Left, cx),
        [PanelKind::View(ViewKind::Navigator)]
    );
    assert_eq!(draft(&workspace, reset, cx).as_deref(), Some("a draft"));
}

/// A layout opened while no room is focused carries nothing, and the state
/// kept for the replaced timeline does not attach to the panel of the new
/// workspace that takes its number.
#[gpui::test]
fn a_loaded_layout_keeps_no_state_of_the_panels_it_replaced(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, Keymap::vim(KeymapPreset::Standard));
    let timeline = open_room_with_draft(&workspace, "a draft", cx);
    cx.dispatch_action(actions::FocusDock {
        side: actions::Side::Left,
    });
    cx.run_until_parked();
    let navigator = focused(&workspace, cx);
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).panel_kind(navigator)),
        PanelKind::View(ViewKind::Navigator)
    );
    cx.dispatch_action(actions::OpenLayout {
        name: Some("two chats".to_owned()),
        place: None,
    });
    cx.run_until_parked();
    assert_eq!(centre_groups(&workspace, cx), 2);
    assert!(
        !kinds(&workspace, Region::Centre, cx).contains(&PanelKind::Timeline(0, RoomKey(1))),
        "nothing is carried from the navigator"
    );
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.composers.len(), 0, "no composer is kept");
        assert_eq!(ws.timeline_ui.len(), 0, "no timeline state is kept");
        // The panel that now has the old timeline's number, if any, is no
        // timeline.
        if ws.layout.facts(timeline).is_some() {
            assert!(!matches!(ws.panel_kind(timeline), PanelKind::Timeline(..)));
        }
    });
}

/// A name that is no layout is refused: the workspace is unchanged and the
/// status line says so.
#[gpui::test]
fn an_unknown_layout_is_refused(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, Keymap::vim(KeymapPreset::Standard));
    let revision = cx.update(|_, cx| workspace.read(cx).revision());
    let panels = cx.update(|_, cx| workspace.read(cx).layout.panels());
    cx.dispatch_action(actions::OpenLayout {
        name: Some("no such layout".to_owned()),
        place: None,
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.revision(), revision);
        assert_eq!(ws.layout.panels(), panels);
        assert!(ws.status.is_some(), "the refusal is shown");
    });
}

/// A zoomed group is drawn alone from one side of the window to the other,
/// whatever its share of a split was, and in a dock too (D17, B432); a
/// second press brings the others back as they were.
#[gpui::test]
fn a_zoomed_group_fills_the_window(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    let two = Some("two chats".to_owned());
    cx.dispatch_action(actions::OpenLayout {
        name: two,
        place: None,
    });
    cx.run_until_parked();
    // The navigator has the focus, and its dock takes no split.
    workspace.update_in(cx, |ws, window, cx| {
        let start = ws.layout.panels().into_iter();
        let mut start = start.filter(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Start));
        let start = start.next().expect("a start panel in the centre");
        ws.activate_panel(start.raw(), window, cx);
    });
    cx.dispatch_action(actions::SplitDown);
    cx.dispatch_action(actions::NewTab);
    let region = actions::RegionArg::Right;
    cx.dispatch_action(actions::MoveToRegion { region });
    cx.run_until_parked();
    let groups: Vec<_> = cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        let regions = [Region::Centre, Region::Right].into_iter();
        regions.flat_map(|r| layout.reading_order(r)).collect()
    });
    assert_eq!(groups.len(), 4, "three in the centre and one in the dock");
    let drawn = |cx: &mut VisualTestContext| -> Vec<Option<_>> {
        let names = groups.iter().map(|g| format!("group-{}", node_name(*g)));
        names.map(|name| cx.debug_bounds(name.leak())).collect()
    };
    let before = drawn(cx);
    assert!(before.iter().all(Option::is_some), "{before:?}");
    let width = cx.update(|window, _| window.viewport_size().width);
    for (at, group) in groups.iter().enumerate() {
        let toggle = |cx: &mut VisualTestContext| {
            workspace.update_in(cx, |ws, _, cx| {
                ws.layout.toggle_zoom(*group).expect("a live group");
                cx.notify();
            });
            cx.run_until_parked();
        };
        toggle(cx);
        let zoomed = drawn(cx);
        for (other, bounds) in zoomed.iter().enumerate() {
            assert_eq!(bounds.is_some(), other == at, "{at}: {zoomed:?}");
        }
        let alone = zoomed[at].expect("drawn");
        assert_eq!((alone.left(), alone.right()), (px(0.), width), "{at}");
        assert!(alone.size.height > px(400.), "{at}: {alone:?}");
        toggle(cx);
        assert_eq!(drawn(cx), before, "{at}");
    }
}
