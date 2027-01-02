// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the fonts that a theme brings (`theme_fonts.rs`, D1006):
//! Kyubi's own are drawn until the user said yes to those very files, the
//! question is answered with the mouse or with a named action, and an
//! answer can be taken back.

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};

use super::Workspace;
use super::context_menu_tests::{click, drawn};
use super::drag_tests::{run, status};
use super::stage_tests::{Config, show, staged};
use crate::actions::appearance::{KeepOwnFonts, ReloadThemes, UseThemeFonts};
use crate::theme::live::assets_again;
use crate::theme::{Wanted, fonts};

const PROFILE: &str = r#"{ "appearance.colours.theme": "harbour" }"#;
const THEME: &str = "name = \"Harbour\"\n[fonts]\ninterface = \"house\"\ncode = \"house\"\n";
/// No font is asked about.
const NONE: [&str; 0] = [];
/// The file that keeps the answers.
const ANSWERS: &str = "settings.jsonc";
const UPRIGHT: &[u8] = include_bytes!("../../assets/fonts/SourceSans3-Regular.ttf");
const SLANTED: &[u8] = include_bytes!("../../assets/fonts/SourceSans3-It.ttf");

/// The settings of a user whose theme brings the font `house`, one file of
/// which holds `bytes`.
fn harbour(bytes: &[u8]) -> Config {
    crate::picture::decode_in_process();
    let config = Config::new(&[("default", PROFILE)]);
    config.write("themes/harbour/theme.toml", THEME);
    config.write("themes/harbour/fonts/house/LICENCE.txt", "Free to use");
    config.put("themes/harbour/fonts/house/upright.ttf", bytes);
    config
}

fn window<'a>(
    config: &Config,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (stage, cx) = staged(cx, config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    cx.run_until_parked();
    (ws, cx)
}

/// The fonts asked about.
fn asked(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let question = ws.read_with(cx, |ws, cx| ws.snapshot(cx).theme_fonts);
    question.map_or_else(Vec::new, |question| question.fonts)
}

/// Whether the interface is drawn in a theme's font.
fn is_drawn() -> bool {
    fonts::interface().starts_with("Kyubi theme font ")
}

fn faults(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, _| format!("{:?}", ws.theme_faults))
}

/// Nothing of the theme's is drawn before the button is pressed. The
/// answer goes into the application's file, and other files in the same
/// folder are asked about again.
#[gpui::test]
fn a_theme_s_font_is_drawn_after_a_yes_to_its_files(cx: &mut TestAppContext) {
    let config = harbour(UPRIGHT);
    let (ws, cx) = window(&config, cx);
    assert_eq!(asked(&ws, cx), ["house"]);
    assert!(!is_drawn());
    assert_eq!(config.read(ANSWERS), "");

    let button = drawn(cx, "kyubi.theme_fonts.use", "");
    click(cx, button);
    assert!(is_drawn(), "{}", faults(&ws, cx));
    assert_eq!(asked(&ws, cx), NONE);
    assert_eq!(config.read(ANSWERS).matches(": true").count(), 1);

    config.put("themes/harbour/fonts/house/slanted.ttf", SLANTED);
    run(cx, ReloadThemes);
    assert_eq!(asked(&ws, cx), ["house"]);
    assert!(!is_drawn());
    run(cx, UseThemeFonts);
    assert!(is_drawn(), "{}", faults(&ws, cx));
    assert_eq!(config.read(ANSWERS).matches(": true").count(), 2);

    // The window that asks for the passphrase has none of it.
    cx.update(|_, cx| Wanted::of("default", cx).draw_fonts_locked(cx));
    assert!(!is_drawn());
}

/// A font that is saved again is asked about by itself, since nobody said
/// yes to these bytes, and the old ones are drawn again without a question.
#[gpui::test]
fn a_saved_font_is_looked_at_again(cx: &mut TestAppContext) {
    const FILE: &str = "themes/harbour/fonts/house/upright.ttf";
    let config = harbour(UPRIGHT);
    let (ws, cx) = window(&config, cx);
    run(cx, UseThemeFonts);
    assert!(is_drawn(), "{}", faults(&ws, cx));
    let first = fonts::interface();

    for (bytes, question, drawn) in [
        (UPRIGHT, &NONE[..], true),
        (SLANTED, &["house"][..], false),
        (UPRIGHT, &NONE[..], true),
    ] {
        config.put(FILE, bytes);
        cx.update(|_, cx| assets_again(cx));
        cx.run_until_parked();
        assert_eq!(asked(&ws, cx), question);
        assert_eq!(is_drawn(), drawn, "{}", faults(&ws, cx));
    }
    assert_eq!(fonts::interface(), first);
}

/// A no is not asked again and is no fault, and either answer can be taken
/// back.
#[gpui::test]
fn an_answer_can_be_taken_back(cx: &mut TestAppContext) {
    let config = harbour(UPRIGHT);
    let (ws, cx) = window(&config, cx);
    let button = drawn(cx, "kyubi.theme_fonts.keep", "");
    click(cx, button);
    run(cx, ReloadThemes);
    assert_eq!(asked(&ws, cx), NONE);
    assert!(!is_drawn());
    assert_eq!(faults(&ws, cx), "[]");

    run(cx, UseThemeFonts);
    assert!(is_drawn(), "{}", faults(&ws, cx));
    run(cx, KeepOwnFonts);
    assert!(!is_drawn());
    run(cx, UseThemeFonts);
    assert!(is_drawn());
    let kept = config.read(ANSWERS);
    assert_eq!(
        (
            kept.matches(": true").count(),
            kept.matches(": false").count()
        ),
        (1, 0)
    );
    run(cx, UseThemeFonts);
    let said = status(&ws, cx).expect("a message");
    assert_eq!(said, "The theme's fonts are in use already");
}

/// A file that is no font is said to be none once the user has said yes,
/// and Kyubi's own stays.
#[gpui::test]
fn what_is_no_font_is_told(cx: &mut TestAppContext) {
    let config = harbour(b"not a font");
    let (ws, cx) = window(&config, cx);
    assert_eq!(asked(&ws, cx), ["house"]);
    assert_eq!(faults(&ws, cx), "[]");
    run(cx, UseThemeFonts);
    assert!(!is_drawn());
    let told = faults(&ws, cx);
    assert!(
        told.contains("The font house of the theme Harbour"),
        "{told}"
    );
}

/// A policy that holds the answers is told, and nothing is written.
#[gpui::test]
fn a_policy_holds_the_answer(cx: &mut TestAppContext) {
    let config = harbour(UPRIGHT);
    config.write(
        "machine/policy.jsonc",
        r#"{ "appearance.fonts.files": { "aa": false } }"#,
    );
    let (ws, cx) = window(&config, cx);
    run(cx, UseThemeFonts);
    let said = status(&ws, cx).expect("a message");
    assert!(said.starts_with("Refused: a policy holds"), "{said}");
    assert!(!is_drawn());
    assert_eq!(config.read(ANSWERS), "");
}
