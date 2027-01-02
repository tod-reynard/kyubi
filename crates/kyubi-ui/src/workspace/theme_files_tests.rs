// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the user's themes read again when a file of theirs is saved
//! (`theme/live.rs`). A report of the watch is made by hand, as in
//! `live_files_tests.rs`.

use std::path::Path;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::rich_text::Rgb;
use kyubi_settings::theme::{Colour, Token};

use super::Workspace;
use super::drag_tests::{self, run};
use super::stage_tests::{Config, show, staged};
use super::theme_editor::actions::{Open, Save, Set};
use crate::file_watch::Changed;
use crate::theme::live::{heard, look_again};

const PROFILE: &str =
    r#"{ "appearance.colours.mode": "dark", "appearance.colours.theme": "mine" }"#;
const MINE: &str = "themes/mine/theme.toml";
const READ: &str = "Read your themes again";

fn theme(accent: &str) -> String {
    format!("name = \"Mine\"\nextends = \"nord\"\n[dark]\naccent = \"{accent}\"\n")
}

fn status(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    drag_tests::status(ws, cx).unwrap_or_default()
}

fn accent(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Colour {
    ws.read_with(cx, |ws, _| ws.colour_now(Token::Accent))
}

fn colour(hex: &str) -> Colour {
    hex.parse().expect("a colour")
}

fn reported(cx: &mut VisualTestContext) {
    cx.update(|_, cx| look_again(cx));
    cx.run_until_parked();
}

fn a_second_later(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

/// A saved theme is drawn at once and said. A mistake keeps the last good
/// version and is said with its line; a report without news says nothing.
#[gpui::test]
fn a_saved_theme_is_drawn_at_once(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    config.write(MINE, &theme("#88c0d0"));
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    assert_eq!(accent(&ws, cx), colour("#88c0d0"));
    let before = status(&ws, cx);
    reported(cx);
    assert_eq!(status(&ws, cx), before);

    config.write(MINE, &theme("#a3be8c"));
    reported(cx);
    assert_eq!(accent(&ws, cx), colour("#a3be8c"));
    assert_eq!(status(&ws, cx), READ);

    config.write(MINE, "name = \"Mine\"\n[dark\n");
    reported(cx);
    assert_eq!(accent(&ws, cx), colour("#a3be8c"));
    let said = status(&ws, cx);
    assert!(said.starts_with("The theme Mine has a mistake"), "{said}");

    // Another theme, which nobody uses yet, is there to choose.
    config.write("themes/second/theme.toml", "extends = \"nord\"\n");
    reported(cx);
    assert!(crate::theme::library::library().named("second").is_some());
}

/// A file that is gone or empty may be one that is being saved: its theme
/// stays until it is still so a second later.
#[gpui::test]
fn a_theme_stays_while_its_file_is_saved(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    config.write(MINE, &theme("#88c0d0"));
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    let file = config.path().join(MINE);

    for empty in [true, false] {
        if empty {
            config.write(MINE, "");
        } else {
            std::fs::remove_file(&file).expect("removed");
        }
        reported(cx);
        assert_eq!(accent(&ws, cx), colour("#88c0d0"));
        config.write(MINE, &theme("#88c0d0"));
        a_second_later(cx);
        assert_eq!(accent(&ws, cx), colour("#88c0d0"));
        assert_ne!(status(&ws, cx), READ);
    }

    std::fs::remove_file(&file).expect("removed");
    reported(cx);
    a_second_later(cx);
    assert_ne!(accent(&ws, cx), colour("#88c0d0"));
    assert!(crate::theme::library::library().named("mine").is_none());
}

/// What the theme editor saves is known already when the watch reports it.
#[gpui::test]
fn a_save_of_the_editor_is_no_news(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    config.write(MINE, &theme("#88c0d0"));
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    run(cx, Open);
    run(
        cx,
        Set {
            row: "accent".to_owned(),
            value: "#a3be8c".to_owned(),
        },
    );
    run(cx, Save);
    let said = status(&ws, cx);
    assert!(said.starts_with("Saved in your theme Mine"), "{said}");
    reported(cx);
    assert_eq!(status(&ws, cx), said);
    assert_eq!(accent(&ws, cx), colour("#a3be8c"));
}

/// The bytes of a picture in one colour.
fn png([red, green, blue]: [u8; 3]) -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([red, green, blue]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a PNG encodes");
    png.into_inner()
}

/// A theme's picture that is saved again is shown as soon as it is decoded,
/// with the one before it until then. One that is no picture is told, and
/// leaves what there was. The theme's own file doesn't have it read again.
#[gpui::test]
fn a_saved_picture_is_shown_at_once(cx: &mut TestAppContext) {
    const PICTURE: &str = "themes/mine/images/sky.png";
    const FAULT: &str = "The picture behind the window";
    crate::picture::decode_in_process();
    let config = Config::new(&[("default", PROFILE)]);
    let file = config.put(PICTURE, &png([20, 40, 60]));
    let named = format!("{}[window]\npicture = \"sky.png\"\n", theme("#88c0d0"));
    config.write(MINE, &named);
    let (stage, cx) = staged(cx, &config, None);
    // The picture is made as large as the window, slowly without optimization.
    cx.simulate_resize(gpui::size(gpui::px(320.), gpui::px(240.)));
    let ws = show(&stage, cx, "default");
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        let shades = ws.read_with(cx, |ws, _| ws.behind.shades());
        let Rgb { red, green, blue } = shades.expect("a picture").darkest;
        [red, green, blue]
    };
    let faults =
        |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| format!("{:?}", ws.theme_faults));
    let saved = |path: &Path, cx: &mut VisualTestContext| {
        let real = path.canonicalize().expect("the file is there");
        cx.update(|_, cx| heard(&Changed::Paths([real].into()), cx));
        // Before anything is decoded there is still a picture.
        let bare = ws.read_with(cx, |ws, _| ws.behind.shades().is_none());
        assert!(!bare);
        cx.run_until_parked();
    };
    assert_eq!(shown(cx), [20, 40, 60]);

    config.put(PICTURE, &png([60, 20, 40]));
    saved(&file, cx);
    assert_eq!((shown(cx), faults(cx).as_str()), ([60, 20, 40], "[]"));

    config.put(PICTURE, b"half a picture");
    saved(&file, cx);
    assert_eq!(shown(cx), [60, 20, 40]);
    assert!(faults(cx).contains(FAULT), "{}", faults(cx));

    config.put(PICTURE, &png([5, 5, 5]));
    saved(&config.file(MINE), cx);
    assert_eq!(shown(cx), [60, 20, 40]);
    saved(&file, cx);
    assert_eq!((shown(cx), faults(cx).as_str()), ([5, 5, 5], "[]"));
}
