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
use kyubi_core::system_looks::mixed;
use kyubi_core::theme::{Need, meets};
use kyubi_core::theme_lookup::{Contrast, readable};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::AccountRail;
use kyubi_settings::theme::Colour;

use super::Workspace;
use super::identity::Element;
use super::session_tests::quiet;
use super::stage_tests::{Config, show, staged};
use super::view_tests::model;
use crate::actions;
use crate::os_window::{SystemWindow, report};
use crate::settings::SettingsGlobal;
use crate::theme::{Mark, Place, Tokens, tinted, to_rgb};
use crate::views::ViewKind;

/// A system that can blur and draw Mica, with a yellow accent that
/// is hard to read on a light ground.
fn system() -> SystemWindow {
    SystemWindow {
        transparency: Transparency::On,
        can: Can {
            mica: true,
            blur: true,
            clear: false,
        },
        accent: Some(Rgb {
            red: 0xff,
            green: 0xb9,
            blue: 0,
        }),
        ..SystemWindow::default()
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
        let place = ws.place_of(navigator.expect("a navigator"));
        place == Place::Navigator && !ws.tokens.made.is_solid(place)
    })
}

/// A window in the theme whose file `theme` is, with `more` settings of the
/// user. The settings' folder lives as long as what is given.
fn themed<'a>(
    theme: &str,
    more: &str,
    says: SystemWindow,
    cx: &'a mut TestAppContext,
) -> (Config, Entity<Workspace>, &'a mut VisualTestContext) {
    let settings = format!(r#"{{ "appearance.colours.theme": "sample", {more} }}"#);
    let config = Config::new(&[("default", &settings)]);
    config.write("themes/sample/theme.toml", theme);
    let (stage, cx) = staged(cx, &config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    cx.update(|_, cx| report(says, cx));
    cx.run_until_parked();
    (config, ws, cx)
}

/// Each effect is drawn as far as the system can, and not in high contrast.
/// One that the user chose is drawn whatever the system's own setting says.
#[gpui::test]
fn the_system_and_the_settings_decide_what_shows_through(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "mica" }"#;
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
            mica: false,
            blur: true,
            clear: false,
        },
        ..system()
    };
    assert_eq!(drawn(blurs, cx), Drawn::Blurred);
    let off = SystemWindow {
        transparency: Transparency::Off,
        ..system()
    };
    assert_eq!(drawn(off, cx), Drawn::MicaBackdrop);
    drawn(system(), cx);
    cx.update(|_, cx| crate::os_contrast::report(kyubi_core::appearance::OsContrast::High, cx));
    cx.run_until_parked();
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
}

/// A theme's effect gives way to the system's setting for transparency, and
/// is there in high contrast where the theme or the user says so (D1008).
#[gpui::test]
fn a_themes_effect_gives_way_to_the_system(cx: &mut TestAppContext) {
    let theme = "name = \"Sample\"\n[window]\neffect = \"blur\"\n";
    let light = r#""appearance.colours.mode": "light""#;
    let (_config, ws, cx) = themed(theme, light, system(), cx);
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Blurred);
    let off = SystemWindow {
        transparency: Transparency::Off,
        ..system()
    };
    cx.update(|_, cx| report(off, cx));
    cx.run_until_parked();
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);

    let high = r#""appearance.colours.contrast": "high""#;
    let (_config, ws, cx) = themed(theme, high, system(), cx);
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
    let theme = format!("{theme}in_high_contrast = true\nopacity = 0\n");
    let (_config, ws, cx) = themed(&theme, high, system(), cx);
    let t = tokens(&ws, cx);
    assert_eq!(t.made.window(), Drawn::Blurred);
    let ground = t.through(Place::Bars, t.background);
    assert!(ground.a > 0. && ground.a < 1., "{}", ground.a);
    let mark = t.mark(Mark::Careful, t.background);
    for ink in [t.text, t.text_muted, t.link, mark] {
        for behind in [gpui::black(), gpui::white()] {
            let seen = to_rgb(tinted(behind, t.background, ground.a));
            // Not changed, since it can be read at 7:1 as it is.
            let ink = to_rgb(ink);
            assert!(readable(ink, &[seen], Contrast::Seven).is_some_and(|read| read == ink));
        }
    }
    let more = format!(r#"{high}, "appearance.window.in_high_contrast": false"#);
    let (_config, ws, cx) = themed(&theme, &more, system(), cx);
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
}

/// The settings say beside the effect what is drawn instead, and why, and
/// nothing where it is the one asked for (D1222).
#[gpui::test]
fn the_settings_say_what_is_drawn_instead(cx: &mut TestAppContext) {
    let (ws, cx) = window(
        r#"{ "appearance.window.effect": "vibrancy" }"#,
        system(),
        cx,
    );
    let said = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            let notes = ws.editor_notes(None, cx).said;
            let of = |(key, said)| (key == crate::theme::EFFECT).then_some(said);
            notes.into_iter().find_map(of)
        })
    };
    assert_eq!(said(cx), Some("This can't be drawn here, so you see Mica"));
    let blurs = SystemWindow {
        can: Can {
            mica: false,
            blur: true,
            clear: false,
        },
        ..system()
    };
    cx.update(|_, cx| report(blurs, cx));
    cx.run_until_parked();
    assert_eq!(said(cx), None);
    cx.update(|_, cx| report(SystemWindow::default(), cx));
    cx.run_until_parked();
    let solid = "This can't be drawn here, so the window is solid";
    assert_eq!(said(cx), Some(solid));
    cx.update(|_, cx| crate::os_contrast::report(kyubi_core::appearance::OsContrast::High, cx));
    cx.run_until_parked();
    assert_eq!(said(cx), Some("Not drawn in high contrast"));
}

/// What is behind the window is shown as it is where the system can and the
/// user or the theme asks for just that.
#[gpui::test]
fn a_clear_window_is_asked_for_by_name(cx: &mut TestAppContext) {
    let (ws, cx) = window(r#"{ "appearance.window.effect": "clear" }"#, system(), cx);
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
    let mut says = system();
    says.can.clear = true;
    cx.update(|_, cx| report(says, cx));
    cx.run_until_parked();
    assert_eq!(tokens(&ws, cx).made.window(), Drawn::Transparent);
}

/// Messages and what lies on them are as see-through as they are asked to be:
/// as text allows, or just so where the text is not to be kept readable. No
/// pixel has two grounds, nor none.
#[gpui::test]
fn messages_and_cards_let_through_what_is_asked(cx: &mut TestAppContext) {
    let asked = r#""appearance.window.effect": "blur", "appearance.window.opacity": 60,
        "appearance.window.navigator_opacity": 50, "appearance.window.messages_opacity": 40,
        "appearance.window.cards_opacity": 20, "appearance.colours.mode": "dark""#;
    let (ws, cx) = window(&format!("{{ {asked} }}"), system(), cx);
    let t = tokens(&ws, cx);
    let panel = t.through(Place::Panel, t.surface).a;
    assert!(panel > 0.6 && panel < 1., "{panel}");
    let grounds = [t.hover, t.selection, t.surface_raised, t.code_background];
    for card in grounds {
        assert!(card.a >= 0.2, "{}", card.a);
        for behind in [gpui::black(), gpui::white()] {
            let on_panel = tinted(behind, t.surface, panel);
            let seen = to_rgb(tinted(on_panel, card, card.a));
            for ink in [t.text, t.text_muted, t.link, t.danger] {
                assert!(meets(to_rgb(ink), seen, Need::Text));
            }
        }
    }
    assert!((covers(cx)(1000., 500.) - panel).abs() < 0.01);

    for gaps in [0, 10] {
        let exact = format!(
            r#"{{ {asked}, "appearance.window.keep_readable": false,
                "appearance.shape.gaps": {gaps}, "appearance.shape.panel_shadows": 10 }}"#
        );
        let (ws, cx) = window(&exact, system(), cx);
        let t = tokens(&ws, cx);
        assert!((t.hover.a - 0.2).abs() < 0.001);
        let navigator = cx.debug_bounds("region-left").expect("it is drawn");
        let covered = covers(cx);
        assert!((covered(1000., 500.) - 0.4).abs() < 0.01);
        assert!((covered(150., 900.) - 0.5).abs() < 0.01);
        if gaps > 0 {
            let edge = f32::from(navigator.right());
            for (x, y) in [(edge + 5., 500.), (5., 500.), (1395., 500.), (700., 41.)] {
                let covered = covered(x, y);
                assert!((covered - 0.6).abs() < 0.01, "{x}, {y}: {covered}");
            }
        }
        // Nowhere less than the least that was asked for on a panel.
        for x in (1_u8..200).step_by(3) {
            for y in (1_u8..142).step_by(5) {
                let (x, y) = (f32::from(x) * 7., f32::from(y) * 7.);
                assert!(covered(x, y) > 0.39, "{x}, {y}: {}", covered(x, y));
            }
        }
    }
}

/// Menus and dialogs are solid until a theme or the user says otherwise, and
/// then also in a window that nothing shows through. A theme's gives way to
/// the system's setting and to high contrast, as its effect does (D1133).
#[gpui::test]
fn menus_let_through_what_is_asked(cx: &mut TestAppContext) {
    let opacity = |ws: &Entity<Workspace>, cx: &VisualTestContext| tokens(ws, cx).overlay.a;
    let near = |a: f32, b: f32| (a - b).abs() < 0.001;
    let off = SystemWindow {
        transparency: Transparency::Off,
        ..system()
    };
    let (ws, cx) = window("{}", system(), cx);
    assert!(near(opacity(&ws, cx), 1.));

    let theme = "name = \"Sample\"\n[window]\noverlays_opacity = 40\nkeep_readable = false\n";
    let light = r#""appearance.colours.mode": "light""#;
    // What the user says, how opaque a menu then is, and how opaque with the
    // system's own transparency off.
    let own = format!(r#"{light}, "appearance.window.overlays_opacity": 30"#);
    let high = r#""appearance.colours.contrast": "high""#;
    let there = format!(r#"{high}, "appearance.window.in_high_contrast": true"#);
    for (more, on, without) in [
        (light, 0.4, 1.),
        (&own, 0.3, 0.3),
        (high, 1., 1.),
        (&there, 0.4, 1.),
    ] {
        let (_config, ws, cx) = themed(theme, more, system(), cx);
        assert_eq!(tokens(&ws, cx).made.window(), Drawn::Opaque);
        assert!(near(opacity(&ws, cx), on), "{more}");
        cx.update(|_, cx| report(off.clone(), cx));
        cx.run_until_parked();
        assert!(near(opacity(&ws, cx), without), "{more}, off");
    }

    // Kept readable over whatever a message may show under the menu.
    let (_config, ws, cx) = themed(
        theme,
        &format!(r#"{light}, "appearance.window.keep_readable": true"#),
        system(),
        cx,
    );
    let t = tokens(&ws, cx);
    assert!(t.overlay.a > 0.4 && t.overlay.a < 1., "{}", t.overlay.a);
    let mark = t.mark(Mark::Careful, t.overlay);
    for behind in [gpui::black(), gpui::white()] {
        let seen = to_rgb(tinted(behind, t.overlay, t.overlay.a));
        for ink in [t.text, t.text_muted, t.link, t.danger, mark] {
            assert!(meets(to_rgb(ink), seen, Need::Text));
        }
    }
}

/// A mark on a menu can be read over whatever shows through it, also where
/// menus let more through than a dock in the surface's colour (B1326).
#[gpui::test]
fn marks_stay_readable_on_menus(cx: &mut TestAppContext) {
    // The muted text can just be read on the surface, and with room to spare
    // on the menu.
    let theme = "name = \"Sample\"\n[light]\nsurface = \"#e0e0e0\"\n\
        overlay = \"#ffffff\"\ntext_muted = \"#636363\"\n";
    let more = r#""appearance.colours.mode": "light", "appearance.window.overlays_opacity": 0"#;
    let (_config, ws, cx) = themed(theme, more, system(), cx);
    let t = tokens(&ws, cx);
    assert!(t.made.is_solid(Place::Over));
    assert!(t.overlay.a < 1., "{}", t.overlay.a);
    // One that can just be read on the menu's own colour, and the marks.
    let grey = Rgb {
        red: 0x76,
        green: 0x76,
        blue: 0x76,
    };
    assert!(meets(grey, to_rgb(t.overlay), Need::Text));
    let read = t.read_over(grey, &[t.overlay], Contrast::FourAndAHalf);
    let marks = [Mark::Safe, Mark::Careful, Mark::Broken];
    let marks = marks.map(|mark| to_rgb(t.mark(mark, t.overlay)));
    for ink in marks.into_iter().chain(read) {
        for behind in [gpui::black(), gpui::white()] {
            let seen = to_rgb(tinted(behind, t.overlay, t.overlay.a));
            assert!(meets(ink, seen, Need::Text), "{ink:?}");
        }
    }
    assert!(read.is_some());
}

/// A dock over the centre is as see-through as menus are, with one ground
/// under what is in it, in a window that is solid otherwise (D1133).
#[gpui::test]
fn a_dock_over_the_centre_lets_through_what_menus_do(cx: &mut TestAppContext) {
    let grounds = |more: &str, cx: &mut TestAppContext| {
        let profile = format!(
            r#"{{ "appearance.colours.mode": "light", "appearance.window.keep_readable": false {more} }}"#
        );
        let (_, cx) = window(&profile, system(), cx);
        let side = actions::Side::Left;
        cx.dispatch_action(actions::ToggleDockAutoHide { side });
        cx.dispatch_action(actions::FocusDock { side });
        cx.run_until_parked();
        let dock = cx.debug_bounds("region-left").expect("it is drawn");
        let (quads, _, scale) = crate::paint::redraw(cx);
        let at = point(dock.center().x, dock.bottom() - px(20.)).scale(scale);
        let fills: Vec<f32> = quads
            .iter()
            .filter(|q| crate::paint::lies_on(q, at).0)
            // What is under the dock reaches further than it does.
            .filter(|q| q.bounds.right() <= dock.right().scale(scale) + px(1.).scale(scale))
            .filter_map(|q| q.background.as_solid())
            .map(|fill| fill.a)
            .filter(|a| *a > 0.)
            .collect();
        1. - fills.iter().map(|a| 1. - a).product::<f32>()
    };
    assert!((grounds("", cx) - 1.).abs() < 0.001);
    let see_through = r#", "appearance.window.overlays_opacity": 40"#;
    for gaps in ["", r#", "appearance.shape.gaps": 10"#] {
        let covered = grounds(&format!("{see_through}{gaps}"), cx);
        assert!((covered - 0.4).abs() < 0.001, "{covered}");
    }
}

/// With lines of nothing no outline is painted, and the focus keeps its own
/// until that is nothing too (D1133).
#[gpui::test]
fn outlines_can_go(cx: &mut TestAppContext) {
    let outlines = |more: &str, cx: &mut TestAppContext| {
        let (ws, cx) = window(
            &format!(r#"{{ "appearance.colours.mode": "light" {more} }}"#),
            system(),
            cx,
        );
        ws.update(cx, |ws, cx| {
            ws.accounts.push(model(quiet(AcctId::new_random()), 0));
            cx.notify();
        });
        cx.dispatch_action(actions::OpenNavigator);
        cx.run_until_parked();
        // Its letters stand on a plain tile, which has an edge (B1480).
        ws.read_with(cx, |ws, _| {
            assert!(ws.account_identity(Element::Avatars, 0).is_none());
        });
        let (quads, _, _) = crate::paint::redraw(cx);
        let drawn = quads.iter().filter(|q| {
            let w = q.border_widths;
            let wide = [w.top, w.right, w.bottom, w.left].iter().any(|w| w.0 > 0.);
            wide && q.border_color.a > 0.
        });
        let t = tokens(&ws, cx);
        // The seam between two panels is no outline, but as thick as one.
        let seams = quads.iter().filter(|q| {
            let thin = q.bounds.size.width.min(q.bounds.size.height);
            thin.0 > 0. && thin.0 < 4. && q.background.as_solid() == Some(t.divider)
        });
        (drawn.count() + seams.count(), t.ring(true).a > 0.)
    };
    let (usual, ring) = outlines("", cx);
    assert!(usual > 0 && ring);
    let none = r#", "appearance.shape.lines": 0"#;
    assert_eq!(outlines(none, cx), (0, true));
    let focus = r#", "appearance.shape.focus_line": 0"#;
    assert_eq!(outlines(&format!("{none}{focus}"), cx), (0, false));
}

/// How see-through a part is doesn't depend on the shape things are drawn in:
/// gaps, corners, lines and shadows change no opacity (B919). At the corners
/// of a panel something shows through just as in the gap or on the panel, and
/// no pixel there has two grounds, nor none.
#[gpui::test]
fn the_shape_changes_no_opacity(cx: &mut TestAppContext) {
    let effects = [
        r#""appearance.window.effect": "blur""#,
        r#""appearance.window.effect": "mica", "appearance.window.opacity": 70"#,
        r#""appearance.window.effect": "blur", "appearance.window.keep_readable": false,
            "appearance.window.navigator_opacity": 20, "appearance.window.messages_opacity": 50"#,
    ];
    let shapes: [(u8, u8); 4] = [(8, 5), (20, 24), (12, 32), (10, 0)];
    let each = |t: &Tokens| {
        [Place::Bars, Place::Navigator, Place::Panel, Place::Over]
            .map(|place| t.through(place, t.surface).a)
    };
    let config = Config::new(&[]);
    let (ws, cx) = window("{}", system(), cx);
    let shaped = |settings: &str, cx: &mut VisualTestContext| {
        config.write("settings.jsonc", &format!("{{ {settings} }}"));
        let settings = config.load();
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        ws.update_in(cx, Workspace::apply_appearance);
        cx.run_until_parked();
        assert!(navigator_is_through(&ws, cx));
        tokens(&ws, cx)
    };
    for effect in effects {
        let plain = each(&shaped(effect, cx));
        for (gaps, corners) in shapes {
            let profile = format!(
                r#"{effect}, "appearance.shape.gaps": {gaps},
                    "appearance.shape.panel_corners": {corners}"#
            );
            let t = shaped(&profile, cx);
            assert_eq!(each(&t), plain, "{profile}");
            let gap = t.in_gaps().map_or(0., |colour| colour.a);
            let covered = covers(cx);
            let mut looked = 0;
            let groups = ws.read_with(cx, |ws, _| {
                ws.layout
                    .panels()
                    .into_iter()
                    .map(|panel| {
                        let group = ws.layout.group_of(panel).expect("it is in one");
                        let name = format!("group-{}", super::node_name(group));
                        (name, t.through(ws.place_of(panel), t.surface).a)
                    })
                    .collect::<Vec<_>>()
            });
            for (name, inside) in groups {
                let Some(card) = cx.debug_bounds(name.clone().leak()) else {
                    continue;
                };
                // Across each corner, half a pixel at a time.
                for (corner, across, down) in [
                    (card.origin, 1., 1.),
                    (card.top_right(), -1., 1.),
                    (card.bottom_left(), 1., -1.),
                    (card.bottom_right(), -1., -1.),
                ] {
                    let at = |inwards: f32| {
                        let (x, y) = (f32::from(corner.x), f32::from(corner.y));
                        covered(x + across * inwards, y + down * inwards)
                    };
                    for step in 0..(corners + 4) * 2 {
                        let there = at(f32::from(step) / 2. + 0.25);
                        let least = gap.min(inside) - 0.01;
                        assert!(there > least, "{profile} {name} {step}: {there}");
                    }
                    if corners > 12 {
                        // Outside the arc, where only the gap's ground is.
                        // The arc is 0.29 of its radius away from the corner.
                        for away in [2., f32::from(corners) * 0.29 - 1.5] {
                            let there = at(away);
                            assert!((there - gap).abs() < 0.01, "{profile} {name}: {there}");
                        }
                    }
                }
                looked += 1;
            }
            assert!(looked > 1, "the navigator and the centre are drawn");
        }
    }
}

/// Where the account rail, the space rail and the rooms meet, each pixel has
/// one ground and at most a line on it, with the account rail at the top or
/// at the bottom (D941), and so has each round corner, with nothing outside
/// of its arc.
#[gpui::test]
fn the_navigators_parts_meet_without_a_gap(cx: &mut TestAppContext) {
    for (side, gaps) in [
        (AccountRail::Top, 0),
        (AccountRail::Top, 10),
        (AccountRail::Bottom, 0),
        (AccountRail::Bottom, 10),
    ] {
        let profile = format!(
            r#"{{ "appearance.window.effect": "blur", "appearance.window.keep_readable": false,
                "appearance.window.opacity": 80, "appearance.window.navigator_opacity": 50,
                "appearance.shape.gaps": {gaps}, "appearance.shape.panel_corners": 24 }}"#
        );
        let (ws, cx) = window(&profile, system(), cx);
        let p = ws.update(cx, |ws, cx| {
            let mut account = model(quiet(AcctId::new_random()), 0);
            account.navigator.account_rail = side;
            ws.accounts.push(account);
            cx.notify();
            ws.layout.find(ViewKind::Navigator.key())
        });
        cx.run_until_parked();
        let p = p.expect("a navigator").raw();
        let t = tokens(&ws, cx);
        let strip = cx.debug_bounds(format!("rail-{p}-strip").leak());
        let strip = strip.expect("the account rail is drawn");
        let card = cx.debug_bounds("region-left").expect("it is drawn");
        let at_top = side == AccountRail::Top;
        assert_eq!(strip.center().y < card.center().y, at_top);
        let covered = covers(cx);
        let lined = 1. - 0.5 * (1. - t.divider.a);
        let look = |x: f32, y: f32| {
            let there = covered(x, y);
            let one = there > 0.49 && there < lined + 0.01;
            assert!(one, "{side:?} {gaps} at {x}, {y}: {there}");
        };
        let seam = f32::from(if at_top { strip.bottom() } else { strip.top() });
        let (left, right) = (f32::from(strip.left()), f32::from(strip.right()));
        for step in 0_u8..12 {
            let away = f32::from(step) / 2. - 2.75;
            look(right - 4., seam + away);
            // Across the line between the space rail and the rooms, next to
            // the account rail and as far from it as it goes.
            let (near, far) = if at_top {
                (seam + 1.5, f32::from(card.bottom()) - 1.5)
            } else {
                (seam - 1.5, f32::from(card.top()) + 1.5)
            };
            look(left + 48. + away, near);
            look(left + 48. + away, far);
        }
        if gaps > 0 {
            let gap = t.in_gaps().map_or(0., |colour| colour.a);
            for (corner, across, down) in [
                (card.origin, 1., 1.),
                (card.top_right(), -1., 1.),
                (card.bottom_left(), 1., -1.),
                (card.bottom_right(), -1., -1.),
            ] {
                let at = |inwards: f32| {
                    let (x, y) = (f32::from(corner.x), f32::from(corner.y));
                    covered(x + across * inwards, y + down * inwards)
                };
                for outside in [2., 5.] {
                    let there = at(outside);
                    let bare = (there - gap).abs() < 0.01;
                    assert!(bare, "{side:?} {outside} {corner:?}: {there}");
                }
                // An avatar may be there already.
                assert!(at(10.) > 0.49, "{side:?} {corner:?}");
            }
        }
    }
}

/// The little opacity asked for is raised until text is read over black and
/// white, and a mark is read there too.
#[gpui::test]
fn text_stays_readable_over_whatever_is_behind(cx: &mut TestAppContext) {
    let profile = r#"{ "appearance.window.effect": "blur", "appearance.window.opacity": 30,
        "appearance.colours.mode": "dark" }"#;
    let (ws, cx) = window(profile, system(), cx);
    let t = tokens(&ws, cx);
    let ground = t.through(Place::Bars, t.background);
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
    assert!((t.through(Place::Bars, t.background).a - 0.3).abs() < 0.001);
    let (_, ground) = t.mark_over(Mark::Careful, &[t.background]);
    assert_eq!(ground, Some(t.background));
}

/// The accent colour of the system is made readable; a colour of the user's
/// own wins over it.
#[gpui::test]
fn the_systems_accent_is_taken_where_the_user_chose_none(cx: &mut TestAppContext) {
    let taken = r#"{ "appearance.colours.system": "accent", "appearance.colours.mode": "light" }"#;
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

/// A theme gets the colours of the system's that it asks for, made readable,
/// and mixes them; the setting turns that off. What it has for one system is
/// seen there alone (D1221).
#[gpui::test]
fn a_theme_is_drawn_in_the_systems_colours(cx: &mut TestAppContext) {
    let theme = "name = \"Sample\"\n[light]\naccent = \"#123456\"\n\
        selection = \"mix(system(accent, #0d6a6d), #ffffff, 10%)\"\n\
        [platform.linux.light]\naccent = \"system(accent, #0d6a6d)\"\n\
        [platform.kde.light]\naccent = \"#654321\"\n";
    let light = r#""appearance.colours.mode": "light""#;
    let (_config, ws, cx) = themed(theme, light, system(), cx);
    let t = tokens(&ws, cx);
    let yellow = system().accent.expect("a colour");
    let white = to_rgb(gpui::white());
    let (selection, wanted) = (to_rgb(t.selection), mixed(yellow, white, 10));
    assert_eq!(Colour::from(selection), Colour::from(wanted));
    for ground in t.grounds() {
        assert!(meets(to_rgb(t.accent), to_rgb(ground), Need::NonText));
    }
    assert!(meets(to_rgb(t.on_accent), to_rgb(t.accent), Need::Text));
    assert_ne!(to_rgb(t.accent), yellow);

    let off = format!(r#"{light}, "appearance.colours.system": "off""#);
    let (_config, ws, cx) = themed(theme, &off, system(), cx);
    let accent = to_rgb(tokens(&ws, cx).accent);
    assert_eq!((accent.red, accent.green, accent.blue), (0x0d, 0x6a, 0x6d));
}

/// The user's own accent stays.
#[gpui::test]
fn the_users_own_accent_stays(cx: &mut TestAppContext) {
    let own = r##"{ "appearance.colours.system": "accent", "appearance.colours.mode": "light",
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
            .map(|q| {
                let (on_fill, on_line) = crate::paint::lies_on(q, at);
                let fill = q.background.as_solid().map_or(0., |fill| fill.a);
                let share = |on: bool, colour: f32| if on { 1. - colour } else { 1. };
                share(on_fill, fill) * share(on_line, q.border_color.a)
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
        let least = t
            .through(Place::Bars, t.background)
            .a
            .min(t.through(Place::Navigator, t.surface).a);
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
    let mut says = system();
    says.can.blur = false;
    cx.update(|_, cx| report(says, cx));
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
        r#"{{ "appearance.window.picture": {picture}, "appearance.colours.mode": "dark", {more} }}"#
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
        let (bars, panels) = (
            t.through(Place::Bars, t.background).a,
            t.through(Place::Navigator, t.surface).a,
        );
        assert!(bars > 0.3 && panels > 0.3 && bars.max(panels) < 0.99);
        for ground in [t.background, t.surface] {
            for shade in [10, 120] {
                let behind = crate::theme::drawn(Rgb {
                    red: shade,
                    green: shade,
                    blue: shade,
                });
                let seen = to_rgb(tinted(behind, ground, t.through(Place::Panel, ground).a));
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
    assert!(
        (inside - t.through(Place::Navigator, t.surface).a).abs() < 0.01,
        "{inside}"
    );
}

/// High contrast has no picture unless it is asked for there (D1008), one
/// that nothing could be read on is
/// covered whole, and one that cannot be shown is told of.
#[gpui::test]
fn a_picture_never_costs_readability(cx: &mut TestAppContext) {
    let high = r#""appearance.colours.contrast": "high""#;
    let (_config, ws, cx) = over_a_picture([10, 60], high, cx);
    assert!(!tokens(&ws, cx).made.has_picture());
    let high = format!(
        r#"{high}, "appearance.window.in_high_contrast": true, "appearance.window.grain": 60"#
    );
    let (_config, ws, cx) = over_a_picture([10, 60], &high, cx);
    let t = tokens(&ws, cx);
    assert!(t.made.has_picture());
    assert!(t.grain(Place::Panel, gpui::Corners::default()).is_some());

    let (_config, ws, cx) = over_a_picture([0, 255], r#""appearance.window.opacity": 30"#, cx);
    let t = tokens(&ws, cx);
    assert!(t.made.has_picture() && t.through(Place::Navigator, t.surface).a > 0.8);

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
