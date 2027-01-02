// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a menu in a window of its own (D1225).

use std::cell::Cell;

use gpui::{AnyWindowHandle, Entity, Modifiers, TestAppContext, VisualTestContext};

use super::super::Workspace;
use super::super::context_menu::actions::{Open, Subject};
use super::super::drag_tests::two_and_one;
use super::super::tab_row_tests::set;
use crate::a11y::Pressables;

thread_local! {
    /// What [`super::can_lift`] answers in a test.
    pub(super) static CAN: Cell<Option<bool>> = const { Cell::new(None) };
}

const ON: &str = r#"{ "labs.native_menus": true }"#;

/// A window of three rooms on a system that can draw a menu's window or
/// can't, with `text` as its settings, and the number of its focused panel.
fn start<'a>(
    cx: &'a mut TestAppContext,
    can: bool,
    text: &str,
) -> (Entity<Workspace>, &'a mut VisualTestContext, u64) {
    CAN.set(Some(can));
    let (workspace, cx) = two_and_one(cx);
    workspace.update_in(cx, |ws, window, cx| {
        set(cx, text);
        ws.read_settings_again(window, cx);
    });
    cx.run_until_parked();
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    (workspace, cx, panel)
}

/// Opens the menu of the panel's tab. Returns the windows but the first.
fn open(cx: &mut VisualTestContext, panel: u64) -> Vec<AnyWindowHandle> {
    cx.dispatch_action(Open {
        on: Some(Subject::Panel { panel }),
        at: None,
    });
    cx.run_until_parked();
    others(cx)
}

fn others(cx: &mut VisualTestContext) -> Vec<AnyWindowHandle> {
    let own = cx.update(|window, _| window.window_handle());
    let all = cx.windows().into_iter();
    all.filter(|window| *window != own).collect()
}

/// The IDs of what can be pressed in the menu, as the window draws them.
fn entries(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx).into_iter();
        all.map(|drawn| drawn.id.to_string())
            .filter(|id| id.starts_with("kyubi.menu."))
            .collect()
    })
}

/// The menu's window lies over its place in the other, and both have the same
/// entries. Nothing of it is seen in the other, which keeps the keys.
#[gpui::test]
fn a_menu_has_a_window_of_its_own(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = start(cx, true, ON);
    let outside = open(cx, panel);
    assert_eq!(outside.len(), 1);
    let here = entries(cx);
    assert_ne!(here.len(), 0);
    let place = cx.debug_bounds("context-menu").expect("its place");
    let (quads, _, scale) = crate::paint::redraw(cx);
    let seen = quads.iter().filter(|quad| {
        let inside = place.scale(scale).contains(&quad.bounds.center());
        inside
            && quad.bounds.size == place.scale(scale).size
            && quad.background.as_solid().is_some_and(|c| c.a > 0.)
    });
    assert_eq!(seen.count(), 0);
    let mut small = VisualTestContext::from_window(outside[0], cx);
    small.update(|window, _| {
        assert_eq!(window.viewport_size(), place.size);
    });
    assert_eq!(entries(&mut small), here);
    cx.simulate_keystrokes("down");
    let selected = workspace.read_with(cx, |ws, cx| {
        ws.menu.as_ref().map(|menu| menu.read(cx).shown().1)
    });
    assert_eq!(selected, Some(1));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(workspace.read_with(cx, |ws, _| ws.menu.is_none()));
    assert_eq!(others(cx).len(), 0);
}

/// A press in the small window does what the entry says in the other, and
/// both the menu and its window are gone.
#[gpui::test]
fn a_press_in_it_acts_in_the_other(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = start(cx, true, ON);
    let count = |ws: &Workspace| ws.layout.panels().len();
    let before = workspace.read_with(cx, |ws, _| count(ws));
    let outside = open(cx, panel);
    let mut small = VisualTestContext::from_window(outside[0], cx);
    let close = small.update(|window, cx| {
        let all = Pressables::drawn(window, cx).into_iter();
        let mut close = all.filter(|drawn| drawn.id.ends_with(".close"));
        close.next().expect("a tab closes").bounds.center()
    });
    small.simulate_click(close, Modifiers::default());
    small.run_until_parked();
    assert_eq!(workspace.read_with(cx, |ws, _| count(ws)), before - 1);
    assert!(workspace.read_with(cx, |ws, _| ws.menu.is_none()));
    assert_eq!(others(cx).len(), 0);
}

/// It is closed with the window it is of losing the user's attention, which
/// a menu above all windows would otherwise lie over.
#[gpui::test]
fn it_goes_when_another_program_comes(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = start(cx, true, ON);
    assert_eq!(open(cx, panel).len(), 1);
    // The test platform gives every new window its attention.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(workspace.read_with(cx, |ws, _| ws.menu.is_none()));
    assert_eq!(others(cx).len(), 0);
}

/// Without the setting, or where the system can't, the menu is drawn in the
/// window it is of.
#[gpui::test]
fn it_is_an_experiment_and_windows_own(cx: &mut TestAppContext) {
    let (_workspace, cx, panel) = start(cx, true, "{}");
    assert_eq!(open(cx, panel).len(), 0);
    assert_ne!(entries(cx).len(), 0);
    cx.simulate_keystrokes("escape");
    CAN.set(Some(false));
    cx.update(|_, cx| set(cx, ON));
    assert_eq!(open(cx, panel).len(), 0);
    assert_ne!(entries(cx).len(), 0);
}
