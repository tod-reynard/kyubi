// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the key badges (D861) and of the wheel with a modifier held
//! (D862): what is on screen while a modifier is held, after which delay,
//! and what ends it; and how far a scroll goes and what it zooms.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    Entity, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    point, px,
};
use gpui_component::Root;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::Workspace;
use super::preset_tests::account_one;
use crate::actions;
use crate::settings::SettingsGlobal;

/// A configuration directory of a test's own, removed at its end.
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _clean = std::fs::remove_dir_all(&self.0);
    }
}

/// A window with `user` as the settings file, the navigator, and rooms 1
/// and 2 open as tabs, the second in view.
fn window<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
    user: &str,
) -> (Dir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = std::env::temp_dir().join(format!("kyubi-badges-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), user).expect("the user file");
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: Some(dir.join("machine")),
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Kyubi);
        cx.set_global(SettingsGlobal(settings));
        crate::os_window::pretend_less_motion(true, cx);
    });
    let mut made = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = gpui::AppContext::new(cx, |cx| Workspace::new(window, cx));
        made = Some(ws.clone());
        Root::new(ws, window, cx)
    });
    let ws = made.expect("the window made its workspace");
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    ws.update_in(cx, |ws, window, cx| {
        let mut account = account_one();
        super::walk_tests::fill(&mut account);
        ws.accounts.push(account);
        ws.browse_tab(Tab::Outside, cx);
        for room in [1, 2] {
            // From the navigator both open in one group.
            ws.open_view(crate::views::ViewKind::Navigator, window, cx);
            ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
        }
    });
    cx.run_until_parked();
    (Dir(dir), ws, cx)
}

/// The badges on screen, as the snapshot has them.
fn badges(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.run_until_parked();
    let mut words: Vec<String> = cx.update(|_, cx| {
        let drawn = ws.read(cx).badges.snap();
        drawn.into_iter().map(|badge| badge.label).collect()
    });
    words.sort();
    words
}

fn hold(cx: &mut VisualTestContext, held: Modifiers) {
    cx.simulate_modifiers_change(held);
    cx.run_until_parked();
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// The modifiers of the panels' keys: `alt`, and with `ctrl` on macOS.
fn panel_keys() -> Modifiers {
    Modifiers {
        alt: true,
        control: crate::keymap::host_os() == gpui::OperatingSystem::Mac,
        ..Modifiers::default()
    }
}

/// The modifiers of a tab's digit: `alt`, and `cmd` on macOS.
fn tab_keys() -> Modifiers {
    if crate::keymap::host_os() == gpui::OperatingSystem::Mac {
        Modifiers::command()
    } else {
        Modifiers::alt()
    }
}

const NONE: [&str; 0] = [];
/// No delay, so a test that is about something else needs no clock.
const AT_ONCE: &str = "{ \"controls.keyboard.key_badges_delay_ms\": 0 }";

#[gpui::test]
fn badges_come_after_the_delay_and_go_with_the_modifier(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "delay", "{}");
    hold(cx, tab_keys());
    wait(cx, 499);
    assert_eq!(badges(&ws, cx), NONE, "not before the delay is over");
    wait(cx, 1);
    let shown = badges(&ws, cx);
    for tab in ["1", "2"] {
        assert!(shown.iter().any(|b| b == tab), "{tab} in {shown:?}");
    }
    hold(cx, Modifiers::default());
    assert_eq!(badges(&ws, cx), NONE, "gone with the modifier");
    // A shorter hold leaves no delay behind that ends in the next.
    hold(cx, tab_keys());
    wait(cx, 300);
    hold(cx, Modifiers::default());
    hold(cx, tab_keys());
    wait(cx, 300);
    assert_eq!(badges(&ws, cx), NONE);
    wait(cx, 200);
    assert_ne!(badges(&ws, cx), NONE);
}

#[gpui::test]
fn the_delay_can_be_zero_and_the_badges_off(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "zero", AT_ONCE);
    hold(cx, tab_keys());
    assert_ne!(badges(&ws, cx), NONE, "at once");
    // Shift alone brings none: it writes capitals.
    hold(cx, Modifiers::default());
    hold(cx, Modifiers::shift());
    wait(cx, 5000);
    assert_eq!(badges(&ws, cx), NONE);
}

#[gpui::test]
fn badges_that_are_off_never_come(cx: &mut TestAppContext) {
    let user =
        "{ \"controls.keyboard.key_badges\": false, \"controls.keyboard.key_badges_delay_ms\": 0 }";
    let (_dir, ws, cx) = window(cx, "off", user);
    hold(cx, tab_keys());
    wait(cx, 5000);
    assert_eq!(badges(&ws, cx), NONE);
}

/// The rooms need `shift` too: dim beside the tabs' digits until it is held,
/// then bright and alone. On macOS `ctrl-alt` is theirs without it (D860).
#[gpui::test]
fn shift_brightens_the_rooms_and_takes_the_tabs_away(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "shift", AT_ONCE);
    let rooms = panel_keys();
    hold(cx, rooms);
    let shown = badges(&ws, cx);
    let dim = if rooms.control {
        ["1", "2", "3"]
    } else {
        ["⇧1", "⇧2", "⇧3"]
    };
    for room in dim {
        assert_eq!(shown.iter().filter(|b| *b == room).count(), 1, "{shown:?}");
    }
    if rooms.control {
        return;
    }
    hold(
        cx,
        Modifiers {
            shift: true,
            ..rooms
        },
    );
    let shown = badges(&ws, cx);
    for room in ["1", "2", "3"] {
        assert_eq!(shown.iter().filter(|b| *b == room).count(), 1, "{shown:?}");
    }
    assert!(!shown.iter().any(|b| b.starts_with('⇧')), "{shown:?}");
}

/// Whatever is on screen with a key for the modifier has a badge, on the
/// element that a click presses.
#[gpui::test]
fn buttons_have_the_badge_of_their_key(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "buttons", AT_ONCE);
    hold(cx, panel_keys());
    badges(&ws, cx);
    let drawn = cx.update(|_, cx| ws.read(cx).badges.snap());
    let dock = drawn.iter().find(|b| b.target == "kyubi.bar.dock.left");
    assert_eq!(dock.map(|b| b.label.as_str()), Some("n"), "{drawn:?}");
}

#[gpui::test]
fn a_used_modifier_brings_no_badges(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "used", "{}");
    let held = tab_keys();
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    };
    let one = if held.platform { "cmd-1" } else { "alt-1" };
    // Before the delay is over, and while badges are shown.
    for before in [100, 500] {
        hold(cx, held);
        wait(cx, before);
        press(cx, one);
        wait(cx, 5000);
        assert_eq!(badges(&ws, cx), NONE, "a key after {before} ms");
        hold(cx, Modifiers::default());
    }
    for used in 0..2 {
        hold(cx, held);
        wait(cx, 100);
        let at = point(px(800.), px(500.));
        if used == 0 {
            cx.simulate_mouse_down(at, gpui::MouseButton::Left, held);
            cx.simulate_mouse_up(at, gpui::MouseButton::Left, held);
        } else {
            scroll(cx, at, ScrollDelta::Lines(point(0., 1.)), held);
        }
        wait(cx, 5000);
        assert_eq!(badges(&ws, cx), NONE, "the mouse, {used}");
        hold(cx, Modifiers::default());
    }
}

#[gpui::test]
fn a_window_that_is_left_shows_no_badges(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "left", AT_ONCE);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    hold(cx, tab_keys());
    assert_ne!(badges(&ws, cx), NONE);
    cx.deactivate_window();
    assert_eq!(badges(&ws, cx), NONE);
}

/// Behind a dialog nothing of the workspace takes keys, so nothing there
/// has a badge.
#[gpui::test]
fn what_is_behind_the_palette_has_no_badge(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "palette", AT_ONCE);
    cx.dispatch_action(actions::palette::Open);
    cx.run_until_parked();
    hold(cx, tab_keys());
    let shown = badges(&ws, cx);
    assert!(!shown.iter().any(|b| b == "1"), "{shown:?}");
}

/// Sends a turn of the wheel, or a touchpad's scroll.
fn scroll(cx: &mut VisualTestContext, at: Point<Pixels>, delta: ScrollDelta, held: Modifiers) {
    cx.simulate_event(ScrollEvent {
        position: at,
        delta,
        modifiers: held,
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

fn zoom(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> u32 {
    cx.update(|_, cx| ws.read(cx).zoom.get())
}

#[gpui::test]
fn secondary_and_the_wheel_zoom_the_interface(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "zoom", "{}");
    let at = point(px(800.), px(500.));
    let held = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let lines = |y| ScrollDelta::Lines(point(0., y));
    let pixels = |y| ScrollDelta::Pixels(point(px(0.), px(y)));
    scroll(cx, at, lines(1.), held);
    assert_eq!(zoom(&ws, cx), 110, "a notch is a step");
    scroll(cx, at, lines(3.), held);
    assert_eq!(zoom(&ws, cx), 125, "however long the notch is");
    scroll(cx, at, lines(-1.), held);
    assert_eq!(zoom(&ws, cx), 110);
    // A touchpad's short ways add up to a step.
    for (way, now) in [(25., 110), (25., 110), (25., 125)] {
        scroll(cx, at, pixels(way), held);
        assert_eq!(zoom(&ws, cx), now);
    }
    scroll(cx, at, lines(1.), Modifiers::default());
    assert_eq!(zoom(&ws, cx), 125, "a plain scroll zooms nothing");
}

#[gpui::test]
fn the_wheel_can_be_kept_from_zooming(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = window(cx, "no-zoom", "{ \"controls.mouse.wheel_zoom\": false }");
    let delta = ScrollDelta::Lines(point(0., 1.));
    let held = cx.update(|_, cx| Modifiers::secondary_key(cx));
    scroll(cx, point(px(800.), px(500.)), delta, held);
    assert_eq!(zoom(&ws, cx), 100);
}
