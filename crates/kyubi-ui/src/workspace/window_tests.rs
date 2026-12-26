// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the window is made of (`theme/window.rs`, D884,
//! D1000 to D1002): what the settings and the system say together decide
//! what shows through, text and marks stay readable there, and the system's
//! accent colour is taken where the user asked for it and chose none.

use gpui::{
    Entity, TestAppContext, VisualTestContext, WindowBackgroundAppearance as Drawn, point, px, size,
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

/// How much of what is behind the window is covered at a point, by what is
/// painted now.
fn covers(cx: &mut VisualTestContext) -> impl Fn(f32, f32) -> f32 + use<> {
    let (quads, _, scale) = crate::paint::redraw(cx);
    move |x: f32, y: f32| {
        let at = point(px(x), px(y)).scale(scale);
        let left: f32 = quads
            .iter()
            .filter(|q| q.bounds.contains(&at) && q.content_mask.bounds.contains(&at))
            .map(|q| {
                let (from, to) = (q.bounds.origin, q.bounds.bottom_right());
                let (x, y, w) = (at.x, at.y, &q.border_widths);
                let line = x < from.x + w.left
                    || y < from.y + w.top
                    || x >= to.x - w.right
                    || y >= to.y - w.bottom;
                let fill = q.background.as_solid().map_or(0., |fill| fill.a);
                (1. - fill) * (1. - if line { q.border_color.a } else { 0. })
            })
            .product();
        1. - left
    }
}

/// What is painted, and not only what the tokens say (B913): on a grid over
/// the whole window something shows through the window bar, the navigator and
/// the status bar, nothing through the panels, and nowhere more than the
/// opacity allows, where a ground was forgotten.
#[gpui::test]
fn what_is_behind_shows_where_it_should_and_nowhere_else(cx: &mut TestAppContext) {
    for (profile, through) in [
        (r#"{ "appearance.window.effect": "blur" }"#, true),
        (r#"{ "appearance.window.effect": "solid" }"#, false),
    ] {
        let (ws, cx) = window(profile, system(), cx);
        let t = tokens(&ws, cx);
        let least = t.through(t.background).a.min(t.through(t.surface).a);
        assert_eq!(least < 1., through);
        let covered = covers(cx);
        for x in (3_u8..200).step_by(7) {
            for y in (1_u8..142).step_by(3) {
                let (x, y) = (f32::from(x) * 7., f32::from(y) * 7.);
                assert!(covered(x, y) > least - 0.01, "{x}, {y}: {}", covered(x, y));
            }
        }
        // Pixel by pixel across every edge between two parts.
        let least_on = |along: &dyn Fn(f32) -> f32, to: u16| {
            (0..to * 2)
                .map(|at| along(f32::from(at) / 2. + 0.25))
                .fold(1., f32::min)
        };
        assert!(least_on(&|x| covered(x, 300.), 1400) > least - 0.01);
        assert!(least_on(&|y| covered(150., y), 1000) > least - 0.01);
        let bounds = |name: &'static str, cx: &mut VisualTestContext| {
            cx.debug_bounds(name).expect("it is drawn")
        };
        let navigator = bounds("region-left", cx);
        let bars = [
            point(navigator.right() + px(1.), px(3.)),
            point(px(2.), navigator.bottom() - px(40.)),
            point(px(700.), px(1000. - 3.)),
        ];
        for bar in bars {
            let covered = covered(bar.x.into(), bar.y.into());
            assert_eq!(covered < 0.999, through, "{bar:?}: {covered}");
        }
        assert!(covered(1000., 500.) > 0.999);
    }
    // A window that turned solid again has the library's ground back, which
    // is all there is while no profile is shown.
    let (_ws, cx) = window(r#"{ "appearance.window.effect": "blur" }"#, system(), cx);
    let clear = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            gpui_component::Theme::global(cx)
                .tokens
                .background
                .background
        })
        .is_transparent()
    };
    assert!(clear(cx));
    let off = SystemWindow {
        transparency: Transparency::Off,
        ..system()
    };
    cx.update(|_, cx| report(off, cx));
    cx.run_until_parked();
    assert!(!clear(cx));
}

/// A PNG of 64 by 64 pixels, its left half of the shade `darkest` and its
/// right half of `lightest`.
fn halves(darkest: u8, lightest: u8) -> Vec<u8> {
    let shade = |x| if x < 32 { darkest } else { lightest };
    let pixels = image::RgbImage::from_fn(64, 64, |x, _| image::Rgb([shade(x); 3]));
    let mut out = std::io::Cursor::new(Vec::new());
    pixels
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG encodes");
    out.into_inner()
}

/// A window over a picture from `darkest` to `lightest`, with more settings
/// of the window. The settings' folder lives as long as what is given.
fn over_a_picture<'a>(
    [darkest, lightest]: [u8; 2],
    more: &str,
    cx: &'a mut TestAppContext,
) -> (Config, Entity<Workspace>, &'a mut VisualTestContext) {
    crate::picture::decode_in_process();
    let config = Config::new(&[]);
    let picture = config.put("wall.png", &halves(darkest, lightest));
    let picture = serde_json::to_string(&picture).expect("a path as text");
    let settings = format!(
        r#"{{ "appearance.window.picture": {picture}, "appearance.mode": "dark", {more} }}"#
    );
    config.write("profiles/default/settings.jsonc", &settings);
    let (stage, cx) = staged(cx, &config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    cx.run_until_parked();
    (config, ws, cx)
}

/// A picture shows through every part of the window, once through each, and
/// text is read on all of them (D1004).
#[gpui::test]
fn a_picture_shows_through_everything(cx: &mut TestAppContext) {
    let less = r#""appearance.window.opacity": 30"#;
    for fit in ["fill", "tile"] {
        let more = format!(r#"{less}, "appearance.window.picture_fit": "{fit}""#);
        let (_config, ws, cx) = over_a_picture([10, 120], &more, cx);
        let t = tokens(&ws, cx);
        assert!(t.made.has_picture());
        assert_eq!(t.made.window(), Drawn::Opaque);
        let (bars, panels) = (t.through(t.background).a, t.through(t.surface).a);
        assert!(bars > 0.3 && panels > 0.3 && bars.max(panels) < 0.99);
        for ground in [t.background, t.surface] {
            for shade in [10, 120] {
                let behind = crate::theme::drawn(Rgb {
                    red: shade,
                    green: shade,
                    blue: shade,
                });
                let seen = to_rgb(tinted(behind, ground, t.through(ground).a));
                for ink in [t.text, t.text_muted, t.link, t.danger] {
                    assert!(meets(to_rgb(ink), seen, Need::Text));
                }
            }
        }
        let covered = covers(cx);
        for x in (3_u8..200).step_by(7) {
            for y in (1_u8..142).step_by(3) {
                let (x, y) = (f32::from(x) * 7., f32::from(y) * 7.);
                let covered = covered(x, y);
                assert!(covered > bars.min(panels) - 0.01, "{x}, {y}: {covered}");
            }
        }
        assert!((covered(1000., 900.) - panels).abs() < 0.01);
        // Below the window bar with its buttons only lines are solid there.
        let through = |y: &u16| covered(1390., f32::from(*y)) < 0.99;
        let solid: Vec<u16> = (40..1000).filter(|y| !through(y)).collect();
        assert!(solid.len() < 4, "{solid:?}");
    }
}

/// Between panels with gaps the picture is bare, and their corners are
/// square, since no one colour could cover them.
#[gpui::test]
fn a_picture_is_bare_between_panels(cx: &mut TestAppContext) {
    let gaps = r#""appearance.shape.gaps": 12"#;
    let (_config, ws, cx) = over_a_picture([10, 60], gaps, cx);
    let t = tokens(&ws, cx);
    let covered = covers(cx);
    let navigator = cx.debug_bounds("region-left").expect("it is drawn");
    let bare = |x: &u16| covered(f32::from(*x), 500.) < 0.01;
    let beside = f32::from(navigator.right());
    let gap = (0..1400).filter(bare).map(f32::from);
    assert!(gap.filter(|x| (x - beside).abs() < 13.).count() >= 12);
    let inside = covered(1000., 900.);
    assert!((inside - t.through(t.surface).a).abs() < 0.01, "{inside}");
}

/// High contrast has no picture, one that nothing could be read on is
/// covered whole, and one that cannot be shown is told of.
#[gpui::test]
fn a_picture_never_costs_readability(cx: &mut TestAppContext) {
    let high = r#""appearance.contrast": "high""#;
    let (_config, ws, cx) = over_a_picture([10, 60], high, cx);
    assert!(!tokens(&ws, cx).made.has_picture());

    let (_config, ws, cx) = over_a_picture([0, 255], r#""appearance.window.opacity": 30"#, cx);
    let t = tokens(&ws, cx);
    assert!(t.made.has_picture() && t.through(t.surface).a > 0.8);

    let config = Config::new(&[]);
    let file = config.put("wall.png", b"<svg/>");
    let file = serde_json::to_string(&file).expect("a path as text");
    let settings = format!(r#"{{ "appearance.window.picture": {file} }}"#);
    config.write("profiles/default/settings.jsonc", &settings);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    assert!(!tokens(&ws, cx).made.has_picture());
    ws.read_with(cx, |ws, _| {
        let told = |fault: &crate::theme::library::Fault| fault.0.contains("picture");
        assert!(ws.theme_faults.iter().any(told));
    });
}
