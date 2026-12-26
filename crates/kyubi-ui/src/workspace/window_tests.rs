// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the window is made of (`theme/window.rs`, D884,
//! D1000 to D1002): what the settings and the system say together decide
//! what shows through, text and marks stay readable there, and the system's
//! accent colour is taken where the user asked for it and chose none.

use gpui::{
    Entity, TestAppContext, VisualTestContext, WindowBackgroundAppearance as Drawn, px, size,
};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::{Can, Transparency};
use kyubi_core::theme::{Need, meets};

use super::Workspace;
use super::stage_tests::{Config, show, staged};
use crate::os_window::{SystemWindow, report};
use crate::theme::{Mark, Tokens, tinted, to_rgb};
use crate::views::ViewKind;

/// A system that can blur and draw the wallpaper, with a yellow accent that
/// is hard to read on a light ground.
fn system() -> SystemWindow {
    SystemWindow {
        transparency: Transparency::On,
        can: Can {
            wallpaper: true,
            blur: true,
        },
        accent: Some(Rgb {
            red: 0xff,
            green: 0xb9,
            blue: 0,
        }),
    }
}

fn window<'a>(
    profile: &str,
    says: SystemWindow,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let config = Config::new(&[("default", profile)]);
    let (stage, cx) = staged(cx, &config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    cx.update(|_, cx| report(says, cx));
    cx.run_until_parked();
    (ws, cx)
}

fn tokens(ws: &Entity<Workspace>, cx: &VisualTestContext) -> Tokens {
    ws.read_with(cx, |ws, _| ws.tokens.clone())
}

/// Whether something shows through the navigator.
fn navigator_is_through(ws: &Entity<Workspace>, cx: &VisualTestContext) -> bool {
    ws.read_with(cx, |ws, _| {
        let navigator = ws.layout.find(ViewKind::Navigator.key());
        ws.shows_through(navigator.expect("a navigator"))
    })
}

/// Each effect is drawn as far as the system can and wants to, and never in
/// high contrast.
#[gpui::test]
fn the_system_and_the_settings_decide_what_shows_through(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "wallpaper" }"#;
    let (ws, cx) = window(profile, SystemWindow::default(), cx);
    let drawn = |says: SystemWindow, cx: &mut VisualTestContext| {
        cx.update(|_, cx| report(says, cx));
        cx.run_until_parked();
        tokens(&ws, cx).made.window()
    };
    assert_eq!(drawn(SystemWindow::default(), cx), Drawn::Opaque);
    assert!(!navigator_is_through(&ws, cx));
    assert_eq!(drawn(system(), cx), Drawn::MicaBackdrop);
    assert!(navigator_is_through(&ws, cx));
    let blurs = SystemWindow {
        can: Can {
            wallpaper: false,
            blur: true,
        },
        ..system()
    };
    assert_eq!(drawn(blurs, cx), Drawn::Blurred);
    let off = SystemWindow {
        transparency: Transparency::Off,
        ..system()
    };
    assert_eq!(drawn(off, cx), Drawn::Opaque);
    drawn(system(), cx);
    cx.update(|_, cx| crate::os_contrast::report(kyubi_core::appearance::OsContrast::High, cx));
    cx.run_until_parked();
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
}

/// Panels with gaps between them stay solid, the navigator among them.
#[gpui::test]
fn gaps_keep_the_navigator_solid(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "blur", "appearance.shape.gaps": 8 }"#;
    let (ws, cx) = window(profile, system(), cx);
    assert!(tokens(&ws, cx).made.is_through());
    assert!(!navigator_is_through(&ws, cx));
}

/// The little opacity asked for is raised until text is read over black and
/// white, and a mark is read there too.
#[gpui::test]
fn text_stays_readable_over_whatever_is_behind(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "blur", "appearance.window.opacity": 30,
        "appearance.mode": "dark" }"#;
    let (ws, cx) = window(profile, system(), cx);
    let t = tokens(&ws, cx);
    let ground = t.through(t.background);
    assert!(ground.a > 0.5 && ground.a < 1., "{}", ground.a);
    let mark = t.mark(Mark::Careful, t.background);
    for ink in [t.text, t.text_muted, t.link, mark] {
        for behind in [gpui::black(), gpui::white()] {
            let seen = tinted(behind, t.background, ground.a);
            assert!(meets(to_rgb(ink), to_rgb(seen), Need::Text));
        }
    }
}

/// Where the user says so the opacity is obeyed, and a mark that nothing
/// makes readable there gets a ground of its own.
#[gpui::test]
fn the_user_can_have_less_than_is_readable(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "blur", "appearance.window.opacity": 30,
        "appearance.window.keep_readable": false, "appearance.window.grain": 20 }"#;
    let (ws, cx) = window(profile, system(), cx);
    let t = tokens(&ws, cx);
    assert!((t.through(t.background).a - 0.3).abs() < 0.001);
    let (_, ground) = t.mark_over(Mark::Careful, &[t.background]);
    assert_eq!(ground, Some(t.background));
}

/// The accent colour of the system is made readable; a colour of the user's
/// own wins over it.
#[gpui::test]
fn the_systems_accent_is_taken_where_the_user_chose_none(cx: &mut TestAppContext) {
    let taken = r#"{ "appearance.window.system_accent": true, "appearance.mode": "light" }"#;
    let (ws, cx) = window(taken, SystemWindow::default(), cx);
    let own = tokens(&ws, cx);
    cx.update(|_, cx| report(system(), cx));
    cx.run_until_parked();
    let t = tokens(&ws, cx);
    assert!(t.accent != own.accent && t.link != own.link);
    for ground in t.grounds() {
        assert!(meets(to_rgb(t.accent), to_rgb(ground), Need::NonText));
        assert!(meets(to_rgb(t.link), to_rgb(ground), Need::Text));
    }
    assert!(meets(to_rgb(t.on_accent), to_rgb(t.accent), Need::Text));
}

/// The user's own accent stays.
#[gpui::test]
fn the_users_own_accent_stays(cx: &mut TestAppContext) {
    let own = r##"{ "appearance.window.system_accent": true, "appearance.mode": "light",
        "appearance.custom.light": { "accent": "#0d6a6d" } }"##;
    let (ws, cx) = window(own, system(), cx);
    let accent = to_rgb(tokens(&ws, cx).accent);
    assert_eq!((accent.red, accent.green, accent.blue), (0x0d, 0x6a, 0x6d));
}
