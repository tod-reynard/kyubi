// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the system wishes of every program (D1220): each
//! counts unless the user says otherwise, and the windows that are open
//! change with it.

use gpui::{
    Entity, TestAppContext, VisualTestContext, WindowBackgroundAppearance as Drawn, px, size,
};
use gpui_component::Theme;
use gpui_component::scroll::ScrollbarMode;
use kyubi_core::see_through::{Can, Transparency};
use kyubi_core::system_looks::Says;

use super::Workspace;
use super::stage_tests::{Config, show, staged};
use crate::os_window::{SystemWindow, report};

fn window<'a>(
    profile: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let config = Config::new(&[("default", profile)]);
    let (stage, cx) = staged(cx, &config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    (ws, cx)
}

fn says(says: SystemWindow, cx: &mut VisualTestContext) {
    cx.update(|_, cx| report(says, cx));
    cx.run_until_parked();
}

/// GPUI hears that less motion is wanted, which no platform of its tells it
/// (B1580), and that it no longer is. The setting wins over the system.
#[gpui::test]
fn less_motion_reaches_gpui(cx: &mut TestAppContext) {
    for (setting, asked, unasked) in [
        ("system", true, false),
        ("on", true, true),
        ("off", false, false),
    ] {
        let setting = format!(r#"{{ "appearance.accessibility.reduce_motion": "{setting}" }}"#);
        let (_ws, cx) = window(&setting, cx);
        for (less_motion, still) in [(Says::Yes, asked), (Says::No, unasked)] {
            let now = SystemWindow {
                less_motion,
                ..SystemWindow::default()
            };
            says(now, cx);
            assert_eq!(cx.update(|_, cx| cx.reduce_motion()), still, "{setting}");
        }
    }
}

/// The system's text size multiplies the zoom, in the text and in all that
/// is measured by it, and `follow_text_scale` leaves the zoom alone.
#[gpui::test]
fn everything_grows_with_the_system_s_text(cx: &mut TestAppContext) {
    let larger = || SystemWindow {
        text_size: Some(150),
        ..SystemWindow::default()
    };
    let drawn = |cx: &mut VisualTestContext| {
        let bar = cx.debug_bounds("status-bar").expect("it is drawn");
        cx.update(|window, _| (window.rem_size(), bar.size.height))
    };
    let (ws, cx) = window(r#"{ "appearance.size.zoom": 80 }"#, cx);
    says(SystemWindow::default(), cx);
    let (text, bar) = drawn(cx);
    assert_eq!(text, px(16. * 0.8));
    says(larger(), cx);
    let (grown, higher) = drawn(cx);
    assert_eq!(grown, px(16. * 1.2));
    assert!(higher > bar * 1.3, "{higher:?} after {bar:?}");
    assert_eq!(ws.read_with(cx, |ws, _| ws.zoom.get()), 80);

    let alone = r#"{ "appearance.accessibility.follow_text_scale": false }"#;
    let (_ws, cx) = window(alone, cx);
    says(larger(), cx);
    assert_eq!(drawn(cx).0, px(16.));
}

/// Less transparency that was asked for in Kyubi stops an effect of the
/// user's own too, and refused it lets a theme's be drawn (OW-2).
#[gpui::test]
fn less_transparency_counts_as_it_is_asked(cx: &mut TestAppContext) {
    let blurs = |transparency| SystemWindow {
        transparency,
        can: Can {
            wallpaper: false,
            blur: true,
            clear: true,
        },
        ..SystemWindow::default()
    };
    for (setting, drawn) in [("system", Drawn::Blurred), ("on", Drawn::Opaque)] {
        let profile = format!(
            r#"{{ "appearance.window.effect": "blur", "appearance.window.overlays_opacity": 30,
                "appearance.window.keep_readable": false,
                "appearance.accessibility.reduce_transparency": "{setting}" }}"#
        );
        let (ws, cx) = window(&profile, cx);
        says(blurs(Transparency::On), cx);
        let (made, menus) = ws.read_with(cx, |ws, _| (ws.tokens.made, ws.tokens.overlay.a));
        assert_eq!(made.window(), drawn, "{setting}");
        assert_eq!(menus < 1., setting == "system", "{setting}: {menus}");
    }
    let config = Config::new(&[(
        "default",
        r#"{ "appearance.colours.theme": "sample", "appearance.accessibility.reduce_transparency": "off" }"#,
    )]);
    let theme = "name = \"Sample\"\n[window]\neffect = \"blur\"\n";
    config.write("themes/sample/theme.toml", theme);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    says(blurs(Transparency::Off), cx);
    let made = ws.read_with(cx, |ws, _| ws.tokens.made);
    assert_eq!(made.window(), Drawn::Blurred);
}

/// Scroll bars stay where the user wants them to, and go where they don't.
#[gpui::test]
fn scroll_bars_show_as_they_are_wanted(cx: &mut TestAppContext) {
    let goes = if cfg!(windows) {
        ScrollbarMode::Hover
    } else {
        ScrollbarMode::Scrolling
    };
    for (setting, mode) in [("always", ScrollbarMode::Always), ("overlay", goes)] {
        let profile = format!(r#"{{ "appearance.accessibility.scrollbars": "{setting}" }}"#);
        let (_ws, cx) = window(&profile, cx);
        let drawn = cx.update(|_, cx| Theme::global(cx).scrollbar_mode);
        assert!(drawn == mode, "{setting}");
    }
}

/// A count with a mention among it says so without its colour where that is
/// wanted, and only such a count.
#[gpui::test]
fn a_mention_is_told_by_more_than_colour(cx: &mut TestAppContext) {
    let (ws, cx) = window("{}", cx);
    let text = |cx: &VisualTestContext| {
        ws.read_with(cx, |ws, _| [true, false].map(|m| ws.unread_text(3, m)))
    };
    assert_eq!(text(cx), ["3", "3"]);
    let now = SystemWindow {
        without_colour: Says::Yes,
        ..SystemWindow::default()
    };
    says(now, cx);
    assert_eq!(text(cx), ["@3", "3"]);
}
