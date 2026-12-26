// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the user's themes read again when a file of theirs is saved
//! (`theme/live.rs`). A report of the watch is made by hand, as in
//! `live_files_tests.rs`.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_settings::theme::{Colour, Token};

use super::Workspace;
use super::drag_tests::{self, run};
use super::stage_tests::{Config, show, staged};
use super::theme_editor::actions::{Open, Save, Set};
use crate::theme::live::look_again;

const PROFILE: &str = r#"{ "appearance.mode": "dark", "appearance.theme": "mine" }"#;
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
