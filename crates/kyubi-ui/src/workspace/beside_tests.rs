// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the one view beside a room (D961): with
//! `interface.tabs.keep_previews = "when-asked"`, room info, search, the members, a
//! person, the threads and a message's source share one place beside their
//! room, whoever opens the next, until the user asks to keep one. The core
//! decides the place (LT-61 to LT-64); these ask that the shell calls it
//! from each view, by keys and by the mouse, and settles what is left when
//! a room goes.

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Layout, NodeView, PanelId, Region, SidePlace};
use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::threads::ThreadKey;

use super::context_menu_tests::{pick, right_click};
use super::drag_tests::{press, rooms, run};
use super::one_place_tests::only_when_asked;
use super::open_by_mouse_tests::{BACK, click_room, room, side_button};
use super::{PanelKind, Workspace};
use crate::actions;
use crate::views::ViewKind;

/// What a panel of these tests shows, by its room, with a star when it
/// makes way for the next.
fn name(kind: PanelKind) -> String {
    match kind {
        PanelKind::Timeline(_, room) => format!("room {}", room.0),
        PanelKind::RoomInfo(_, room) => format!("info {}", room.0),
        PanelKind::Members(_, room) => format!("members {}", room.0),
        PanelKind::Search(_, room) => format!("search {}", room.map_or(0, |r| r.0)),
        PanelKind::Person(_, whom) => format!("person {}", whom.user.0),
        PanelKind::ThreadList(_, room) => format!("threads {}", room.0),
        PanelKind::Thread(_, _, thread) => format!("thread {}", thread.0),
        other => format!("{other:?}"),
    }
}

/// The centre's tab groups in reading order, each as its panels.
fn centre(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let groups = ws.layout.reading_order(Region::Centre).into_iter();
        let panels = groups.filter_map(|g| match ws.layout.node(g)? {
            NodeView::TabGroup { panels, .. } => Some(panels),
            NodeView::Split { .. } => None,
        });
        let shown = |p: PanelId| {
            let star = if ws.gives_way(p) { "*" } else { "" };
            format!("{}{star}", name(ws.panel_kind(p)))
        };
        panels
            .map(|group| group.into_iter().map(shown).collect::<Vec<_>>().join(", "))
            .collect()
    })
}

/// What the focused panel shows.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        name(ws.panel_kind(ws.layout.focused_panel()))
    })
}

/// Puts the focus on the panel that shows `what`.
fn go_to(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, what: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        let mut panels = ws.layout.panels().into_iter();
        let panel = panels
            .find(|p| name(ws.panel_kind(*p)) == what)
            .expect("it is open");
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.run_until_parked();
}

fn info(cx: &mut VisualTestContext) {
    run(cx, super::room_info::actions::Open);
}

fn members(cx: &mut VisualTestContext) {
    run(cx, super::members::actions::OpenMembers);
}

fn search(cx: &mut VisualTestContext) {
    run(cx, super::search::actions::InRoom);
}

/// Opens user 42's view from the focused panel, as a click on them does.
fn person(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel().raw();
        ws.open_person((Some(from), Some(42)), false, window, cx);
    });
    cx.run_until_parked();
}

/// Opens `thread` of room 1 from the focused panel.
fn thread(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, thread: u64) {
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(thread), window, cx);
    });
    cx.run_until_parked();
}

/// Each view opened from the room, or from the view before, stands in the
/// place of the one before, beside the room; none becomes a tab.
#[gpui::test]
fn a_room_has_one_view_beside_it(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    info(cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1*"]);
    assert_eq!(focused(&workspace, cx), "info 1");
    members(cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "members 1*"]);
    person(&workspace, cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "person 42*"]);
    go_to(&workspace, cx, "room 1");
    search(cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "search 1*"]);
    go_to(&workspace, cx, "room 1");
    thread(&workspace, cx, 7);
    assert_eq!(centre(&workspace, cx), ["room 1*", "thread 7*"]);
    go_to(&workspace, cx, "room 1");
    info(cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1*"]);
}

/// The same with the default setting: the views stand beside each other as
/// tabs, as before.
#[gpui::test]
fn by_default_the_views_are_tabs(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    info(cx);
    members(cx);
    let shown = centre(&workspace, cx).join(" | ");
    assert!(shown.contains("info 1") && shown.contains("members 1"));
    assert!(!shown.contains("info 1*") && !shown.contains("members 1*"));
}

/// A view that the user keeps, by the key or by its tab's menu, is a tab
/// from then on, and the next stands beside it.
#[gpui::test]
fn a_kept_view_is_a_tab(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    info(cx);
    press(cx, "shift-p");
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1"]);
    go_to(&workspace, cx, "room 1");
    members(cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1, members 1*"]);
    person(&workspace, cx);
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1, person 42*"]);
    let tab = tab_of(&workspace, cx, "person 42");
    right_click(cx, tab);
    pick(cx, "keep");
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1, person 42"]);
}

/// The middle of the tab, or of the header, of the panel that shows `what`.
fn tab_of(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    what: &str,
) -> gpui::Point<gpui::Pixels> {
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        let mut panels = ws.layout.panels().into_iter();
        let raw = panels
            .find(|p| name(ws.panel_kind(*p)) == what)
            .expect("it is open")
            .raw();
        let id = format!("kyubi.tab.{raw}");
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        let tab = drawn.iter().find(|d| d.id == id).expect("a tab");
        tab.bounds.center()
    })
}

/// A thread's panel can be kept too, whichever the setting (B991).
#[gpui::test]
fn a_threads_panel_can_be_kept(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    thread(&workspace, cx, 7);
    run(cx, actions::panel::KeepOpen { panel: None });
    go_to(&workspace, cx, "room 1");
    thread(&workspace, cx, 8);
    let shown = centre(&workspace, cx).join(" | ");
    assert!(shown.contains("thread 7") && shown.contains("thread 8"));
}

/// Back and forward bring a view back beside its room, not in its place.
#[gpui::test]
fn back_brings_a_view_beside_the_room(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    members(cx);
    person(&workspace, cx);
    side_button(cx, BACK);
    assert_eq!(centre(&workspace, cx), ["room 1*", "members 1*"]);
    press(cx, "alt-right");
    assert_eq!(centre(&workspace, cx), ["room 1*", "person 42*"]);
    press(cx, "alt-left alt-left");
    assert_eq!(focused(&workspace, cx), "room 1");
    assert_eq!(centre(&workspace, cx), ["room 1*", "members 1*"]);
}

/// The next room takes the last one's place under the view that stands
/// beside it, whose place the next view of the new room takes.
#[gpui::test]
fn the_next_room_takes_over_the_place_beside(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    info(cx);
    click_room(cx, 1);
    members(cx);
    assert_eq!(centre(&workspace, cx), ["room 2*", "members 2*"]);
}

/// Two rooms side by side have a view each.
#[gpui::test]
fn each_room_has_its_own_view(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    let at = room(cx, 1).bounds.center();
    right_click(cx, at);
    pick(cx, "open_right");
    for (of, open) in [
        ("room 1", info as fn(&mut VisualTestContext)),
        ("room 2", members),
    ] {
        go_to(&workspace, cx, of);
        open(cx);
    }
    let shown = centre(&workspace, cx).join(" | ");
    assert!(
        shown.contains("info 1*") && shown.contains("members 2*"),
        "{shown}"
    );
    go_to(&workspace, cx, "room 2");
    info(cx);
    let shown = centre(&workspace, cx).join(" | ");
    assert!(
        shown.contains("info 1*") && shown.contains("info 2*"),
        "{shown}"
    );
    assert!(!shown.contains("members"), "{shown}");
}

/// With no room on screen a view is the navigator's preview, whose place
/// the next room takes.
#[gpui::test]
fn without_a_room_a_view_is_the_preview(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    let whom = (
        0,
        PersonIn {
            room: RoomKey(1),
            user: UserKey(42),
        },
    );
    click_room(cx, 0);
    person(&workspace, cx);
    go_to(&workspace, cx, "room 1");
    run(cx, actions::Close);
    assert_eq!(centre(&workspace, cx), ["person 42*"]);
    workspace.update_in(cx, |ws, _, _| {
        assert_eq!(ws.layout.focused_panel(), ws.layout.panels()[1]);
        let kind = ws.panel_kind(ws.layout.focused_panel());
        assert_eq!(kind, PanelKind::Person(whom.0, whom.1));
    });
    click_room(cx, 1);
    assert_eq!(centre(&workspace, cx), ["room 2*"]);
}

/// A room whose place something else takes, such as the settings, closes
/// with its view; one undo brings both back.
#[gpui::test]
fn a_view_closes_with_a_room_that_makes_way(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    info(cx);
    run(cx, actions::OpenSettings);
    let shown = centre(&workspace, cx);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(!shown[0].contains("info") && !shown[0].contains("room"));
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, Layout::undo);
    });
    cx.run_until_parked();
    assert_eq!(centre(&workspace, cx), ["room 1*", "info 1*"]);
}

/// Threads that open as tabs share one tab of the room's group. They have
/// one each where `messages.threads.tab_replaces` is off, since that asks for them;
/// so here, where the threads module and its settings are not linked in.
#[gpui::test]
fn a_threads_tab_is_the_rooms_one_view(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    for of in [7, 8] {
        go_to(&workspace, cx, "room 1");
        workspace.update_in(cx, |ws, window, cx| {
            let facts = ws.thread_facts(0, RoomKey(1), ThreadKey(of));
            let from = ws.layout.focused_panel();
            let facts = facts.expect("account 1");
            assert!(ws.open_beside(from, facts, SidePlace::OwnGroup, window, cx));
        });
        cx.run_until_parked();
    }
    assert_eq!(centre(&workspace, cx), ["room 1*, thread 8*"]);
    for of in [9, 10] {
        go_to(&workspace, cx, "room 1");
        workspace.update_in(cx, |ws, window, cx| {
            let from = ws.layout.focused_panel();
            ws.open_thread_in(true, from, 0, RoomKey(1), ThreadKey(of), window, cx);
        });
        cx.run_until_parked();
    }
    let shown = centre(&workspace, cx).join(" | ");
    assert!(shown.contains("thread 9") && shown.contains("thread 10"));
}

/// Without the setting too a thread takes the place of the room's thread
/// before it, also of one that was written in.
#[gpui::test]
fn a_used_thread_makes_way_for_the_next(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    for of in [7, 8] {
        go_to(&workspace, cx, "room 1");
        workspace.update_in(cx, |ws, window, cx| {
            let from = ws.layout.focused_panel();
            let facts = ws.thread_facts(0, RoomKey(1), ThreadKey(of));
            let facts = facts.expect("account 1");
            ws.edit(window, cx, |l| l.open_thread_tab(from, facts, true));
            ws.keep_used(ws.layout.focused_panel().raw(), cx);
        });
        cx.run_until_parked();
    }
    let shown = centre(&workspace, cx).join(" | ");
    assert!(
        shown.contains("thread 8") && !shown.contains("thread 7"),
        "{shown}"
    );
}

/// The members opened from the navigator stand in the preview's place, as a
/// room does.
#[gpui::test]
fn from_the_navigator_a_view_takes_the_previews_place(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.layout.find(ViewKind::Navigator.key()).is_some());
    });
    run(cx, actions::OpenNavigator);
    members(cx);
    let shown = centre(&workspace, cx);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].starts_with("members"), "{shown:?}");
}
