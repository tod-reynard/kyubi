// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the window marks by what is on screen and by what was
//! used last ([D491, D493 to D495](../../../../../docs/architecture.md#decision-records)):
//! a dock's button, the panels beside the focused one, the title bar's way
//! back and forward, the row the keys are on and a text field's outline.

use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use kyubi_core::layout::{Axis, OpenKind, Region, Side, Visibility};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::FocusBorder;

use super::super::{Workspace, node_name};
use super::click;
use super::navigator::{browsing, hearing};
use crate::actions;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Whether the element `name` is in the frame.
fn drawn(cx: &mut VisualTestContext, name: String) -> bool {
    cx.debug_bounds(name.leak()).is_some()
}

/// Opens room `room` as `kind` says.
fn open(ws: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64, kind: OpenKind) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(room), kind, window, cx);
    });
    draw(cx);
}

/// In a window of any width, each press of the left dock's button changes
/// whether the dock is on screen, and the button is lit exactly while it is:
/// in a small window too, where a dock without the focus gives way, and with
/// auto-hide, which no press ends (D491).
#[gpui::test]
fn a_dock_s_button_shows_and_hides_it_at_any_width(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let mut gave_way = false;
    for auto_hide in [false, true] {
        if auto_hide {
            cx.dispatch_action(actions::ToggleDockAutoHide {
                side: actions::Side::Left,
            });
        }
        for width in [1600., 900., 600., 480., 400.] {
            cx.simulate_resize(size(px(width), px(700.)));
            open(&workspace, cx, 1, OpenKind::Target);
            let stored = |ws: &Workspace| ws.layout.dock_visibility(Region::Left);
            let mut before = drawn(cx, "region-left".to_owned());
            gave_way |= !before && workspace.read_with(cx, |ws, _| stored(ws)) == Visibility::Shown;
            for press in 0..4 {
                click(cx, "bar.dock.left");
                draw(cx);
                let now = drawn(cx, "region-left".to_owned());
                assert_ne!(now, before, "press {press} at {width}, {auto_hide}");
                before = now;
                workspace.read_with(cx, |ws, _| {
                    assert_eq!(ws.dock_is_drawn(Region::Left), now, "lit at {width}");
                    assert_eq!(stored(ws) == Visibility::AutoHide, auto_hide);
                });
            }
        }
    }
    assert!(gave_way, "a window was too small for the dock");
}

/// `dim` lays a veil over the panels beside the focused one, and over none
/// while the focus is in a dock; `off` draws nothing. A high-contrast theme
/// has a frame for `dim`, and no veil (D493).
#[gpui::test]
fn the_other_panels_are_dimmed(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
    open(&workspace, cx, 2, beside);
    let veils = |cx: &mut VisualTestContext, border: FocusBorder, high: bool| {
        let (focus, groups) = workspace.update(cx, |ws, cx| {
            ws.focus_border = border;
            ws.tokens.high_contrast = high;
            cx.notify();
            let centre = ws.layout.reading_order(Region::Centre);
            (ws.layout.focus(), centre)
        });
        draw(cx);
        assert_eq!(groups.len(), 2, "the centre is split");
        let mut veiled = |id| drawn(cx, format!("group-{}-veil", node_name(id)));
        let veiled: Vec<_> = groups.iter().copied().filter(|id| veiled(*id)).collect();
        assert!(!veiled.contains(&focus), "never the focused one");
        let framed = workspace.read_with(cx, |ws, _| {
            ws.group_frame(focus, None) != gpui::transparent_black()
        });
        (veiled.len(), framed)
    };
    assert_eq!(veils(cx, FocusBorder::Dim, false), (1, false));
    assert_eq!(veils(cx, FocusBorder::Dim, true), (0, true));
    assert_eq!(veils(cx, FocusBorder::Off, false), (0, false));
    assert_eq!(veils(cx, FocusBorder::Off, true), (0, false));
    assert_eq!(veils(cx, FocusBorder::Accent, false), (0, true));
    cx.dispatch_action(actions::FocusDock {
        side: actions::Side::Left,
    });
    draw(cx);
    assert_eq!(veils(cx, FocusBorder::Dim, false), (0, false));
}

/// A press on a veiled panel reaches what is under the veil.
#[gpui::test]
fn a_dimmed_panel_takes_the_press(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let first = workspace.read_with(cx, |ws, _| ws.layout.focus());
    let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
    open(&workspace, cx, 2, beside);
    workspace.update(cx, |ws, cx| {
        ws.focus_border = FocusBorder::Dim;
        cx.notify();
    });
    draw(cx);
    let veil: &'static str = format!("group-{}-veil", node_name(first)).leak();
    let at = cx.debug_bounds(veil).expect("the first panel is dimmed");
    cx.simulate_click(at.center(), Modifiers::default());
    draw(cx);
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.layout.focus()),
        first,
        "the press focused it"
    );
    assert!(cx.debug_bounds(veil).is_none());
}

/// The row the keys are on has its wedge after a key, not after the mouse,
/// and not while the palette has the keys; a high-contrast theme outlines
/// the row instead, whatever was used last (D495).
#[gpui::test]
fn the_row_is_marked_while_keys_are_used(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.dispatch_action(actions::OpenNavigator);
    draw(cx);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let marks = |cx: &mut VisualTestContext| {
        // A room's row, and its row under a space of the tree.
        let keys: Vec<u64> = workspace.update(cx, |ws, _| {
            let key = |room| ws.timeline_context(0, RoomKey(room)).raw();
            (1..30).map(key).collect()
        });
        let under = |k: &u64| [10, 11, 20].map(|s: usize| format!("{k}.under.{}", keys[s - 1]));
        let mut places: Vec<_> = keys.iter().map(u64::to_string).collect();
        places.extend(keys.iter().flat_map(under));
        places.retain(|place| drawn(cx, format!("navigator-{panel}-keys-{place}")));
        places
    };
    cx.simulate_keystrokes("j");
    draw(cx);
    let first = marks(cx);
    assert_eq!(first.len(), 1, "one row is marked");
    cx.simulate_keystrokes("j");
    draw(cx);
    assert_eq!(marks(cx).len(), 1);
    assert_ne!(marks(cx), first, "the mark moves with the keys");
    cx.simulate_mouse_move(point(px(700.), px(400.)), None, Modifiers::default());
    draw(cx);
    assert!(marks(cx).is_empty(), "the mouse takes it away");
    cx.simulate_keystrokes("k");
    draw(cx);
    assert_eq!(marks(cx), first, "the next key brings it back");
    cx.dispatch_action(actions::palette::Open);
    cx.simulate_keystrokes("a");
    draw(cx);
    assert!(marks(cx).is_empty(), "the palette has the keys");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(marks(cx), first);
    workspace.update(cx, |ws, cx| {
        ws.tokens.high_contrast = true;
        cx.notify();
    });
    draw(cx);
    assert!(marks(cx).is_empty(), "the outline is enough");
}

/// A text field has its outline where a key put the focus there, and not
/// where the mouse did, whatever is typed then (D495).
#[gpui::test]
fn a_field_is_outlined_when_a_key_led_there(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let outlined = |cx: &mut VisualTestContext| {
        draw(cx);
        let (ring, border) =
            workspace.read_with(cx, |ws, _| (ws.tokens.focus_ring, ws.tokens.border));
        let now = cx.update(|_, cx| gpui_component::Theme::global(cx).colors.ring);
        assert!(now == ring || now == border);
        now == ring
    };
    let field = workspace.read_with(cx, |ws, _| {
        let panel = ws.layout.focused_panel().raw();
        ws.composers
            .get(&panel)
            .cloned()
            .expect("a room's composer")
    });
    let blur = |cx: &mut VisualTestContext| {
        cx.update(gpui::Window::blur);
        draw(cx);
    };
    let focus = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
    };
    blur(cx);
    cx.simulate_mouse_move(point(px(700.), px(300.)), None, Modifiers::default());
    focus(cx);
    assert!(!outlined(cx), "the mouse was used last");
    cx.simulate_keystrokes("a b");
    assert!(!outlined(cx), "typing does not bring the outline");
    blur(cx);
    cx.simulate_keystrokes("f20");
    focus(cx);
    assert!(outlined(cx), "a key was used last");
    cx.simulate_mouse_move(point(px(710.), px(300.)), None, Modifiers::default());
    assert!(outlined(cx), "the mouse passing by does not take it away");
}

/// The title bar's way back and forward is grey exactly where a jump would
/// go nowhere (D494).
#[gpui::test]
fn a_jump_that_leads_nowhere_is_grey(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    open(&workspace, cx, 2, OpenKind::Target);
    let leads = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| [true, false].map(|b| ws.layout.can_jump(b)))
    };
    assert_eq!(leads(cx), [true, false]);
    click(cx, "bar.back");
    draw(cx);
    assert!(leads(cx)[1], "forward leads back to where it was");
    for _ in 0..20 {
        click(cx, "bar.back");
    }
    assert!(!leads(cx)[0], "the first place has nothing behind it");
    let status = workspace.read_with(cx, |ws, _| ws.status.clone());
    assert_eq!(
        status.as_deref(),
        Some("Refused: there is no panel that way to go to")
    );
}

/// Where a group's tabs are of two accounts, each room's tab has the
/// account's avatar on the lower right corner of the room's, and the shown
/// one the room's colour over its first half and the account's over the
/// second. Where they are of one, the account is on neither (D496).
#[gpui::test]
fn a_tab_says_whose_the_room_is_where_accounts_mix(cx: &mut TestAppContext) {
    let (first, _) = hearing();
    let (second, _) = hearing();
    let (workspace, cx) = super::workspace_of(cx, vec![first, second]);
    workspace.update(cx, |ws, _| {
        for (model, id) in ws
            .accounts
            .iter_mut()
            .zip(["@ada:one.example", "@bea:two.example"])
        {
            model.user_id = Some(id.to_owned());
        }
    });
    let open = |cx: &mut VisualTestContext, account: usize, room: u64| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(room), OpenKind::Target, window, cx);
            // One opened from another stands beside it: into its group.
            let (group, first) = (
                ws.layout.focus(),
                ws.layout.reading_order(Region::Centre)[0],
            );
            if group != first {
                ws.edit(window, cx, |l| l.join_group(group, first, 1));
            }
        });
        draw(cx);
        workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw())
    };
    let one = open(cx, 0, 1);
    let two = open(cx, 0, 2);
    for (tab, shown) in [(one, false), (two, true)] {
        assert!(drawn(cx, format!("tab-{tab}-room")), "tab {tab}");
        assert_eq!(drawn(cx, format!("tab-{tab}-rule")), shown);
        assert!(!drawn(cx, format!("tab-{tab}-account")));
        assert!(!drawn(cx, format!("tab-{tab}-account-rule")));
    }
    let three = open(cx, 1, 1);
    let mut at = |name: String| cx.debug_bounds(name.leak()).expect("it is drawn");
    for tab in [one, two, three] {
        let (room, badge) = (
            at(format!("tab-{tab}-room")),
            at(format!("tab-{tab}-account")),
        );
        assert!(room.contains(&badge.origin), "it is on the room's");
        assert!(badge.right() > room.right() && badge.bottom() > room.bottom());
        assert!(badge.size.width < room.size.width);
    }
    let (rule, whose) = (
        at(format!("tab-{three}-rule")),
        at(format!("tab-{three}-account-rule")),
    );
    assert_eq!(rule.right(), whose.left(), "the room's half is first");
    assert!((rule.size.width - whose.size.width).abs() < px(1.));
}
