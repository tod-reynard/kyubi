// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a theme file says of the system: its colours (D1221) and what it has
//! of its own on some systems (D1221).

use kyubi_settings::groups::AppearanceCustom;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::theme::{
    Change, Colour, Platform, SchemeKind, Theme, Token, changed, read_theme, theme_schema,
};
use serde_json::{Value, json};

const FILE: &str = r##"name = "Mine"

[palette]
ours = "system(accent, #005fb8)"

[light]
accent = "ours"
link = "#003e92"
selection = "mix(ours, #ffffff, 16%)"
divider = "mix(#000000, #ffffff, 6%)"

[shape]
corners = 4

[platform.linux]
extends = "nord"

[platform.linux.shape]
corners = 9

[platform.gnome.light]
link = "#1c71d8"
"##;

fn read(text: &str) -> Theme {
    let read = read_theme(text, FileFormat::Toml);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    read.theme.expect("a theme")
}

fn wrong(text: &str) -> Vec<(usize, String)> {
    let read = read_theme(text, FileFormat::Toml);
    let lines = read.diagnostics.iter();
    lines.map(|d| (d.start.line, d.message.clone())).collect()
}

/// A colour that is the same everywhere is one, and the others say how they
/// are made, with the palette's names filled in.
#[test]
fn a_scheme_says_how_its_colours_are_made() {
    let theme = read(FILE);
    let light = &theme.schemes[&SchemeKind::Light];
    assert_eq!(light.colours[&Token::Divider], Colour([240; 3]));
    let recipe = |token| light.recipes[&token].to_string();
    assert_eq!(recipe(Token::Accent), "system(accent, #005fb8)");
    assert_eq!(
        recipe(Token::Selection),
        "mix(system(accent, #005fb8), #ffffff, 16%)"
    );
    assert!(light.sets(Token::Accent) && !light.sets(Token::Text));
}

/// What a theme has for one system stands beside the rest, not in it.
#[test]
fn a_theme_differs_by_system() {
    let theme = read(FILE);
    assert_eq!(theme.extends, None);
    let corners = "appearance.shape.corners";
    assert_eq!(theme.settings[corners], json!(4));
    let linux = &theme.platforms[&Platform::Linux];
    assert_eq!(linux.extends.as_deref(), Some("nord"));
    assert_eq!(linux.settings[corners], json!(9));
    let gnome = &theme.platforms[&Platform::Gnome];
    assert!(gnome.schemes[&SchemeKind::Light].sets(Token::Link));
    assert_eq!(theme.platforms.len(), 2);
}

/// A mistake in one of the new forms costs its value and is told by its line.
#[test]
fn mistakes_are_told_where_they_are() {
    let text = "name = \"a\"\n[light]\naccent = \"system(red)\"\nlink = \"mix(#fff, #000)\"\nidentity = [\"system(accent, #fff)\"]\n[platform.beos]\n[platform.kde]\ncolours = 1\n";
    let wrong = wrong(text);
    let said: Vec<(usize, &str)> = wrong.iter().map(|(l, m)| (*l, m.as_str())).collect();
    assert_eq!(
        said,
        [
            (3, "accent: system has no colour called \"red\""),
            (
                4,
                "link: mix wants two colours and how much of the first: mix(#000000, #ffffff, 6%)"
            ),
            (5, "identity can't be a colour of the system's"),
            (6, "Kyubi knows no system called \"beos\""),
            (8, "platform.kde has no value called \"colours\""),
        ]
    );
}

/// A change in the theme editor goes where it is seen: into the first table
/// for this system that has the value, and else outside them.
#[test]
fn a_change_goes_where_the_value_is() {
    let blue = Some(Colour([0, 0, 255]));
    let changes = [
        Change::Colour(SchemeKind::Light, Token::Link, blue),
        Change::Colour(SchemeKind::Light, Token::Accent, blue),
        Change::Setting("appearance.shape.corners", Some(json!(2))),
    ];
    let saved = |here: &[Platform]| {
        read(&changed(FILE, FileFormat::Toml, &changes, here).expect("changed"))
    };
    let link = |theme: &Theme| theme.schemes[&SchemeKind::Light].colours[&Token::Link];
    let corners = "appearance.shape.corners";

    let gnome = saved(&[Platform::Gnome, Platform::Linux]);
    let own = &gnome.platforms[&Platform::Gnome].schemes[&SchemeKind::Light];
    assert_eq!(own.colours.get(&Token::Link).copied(), blue);
    assert_eq!(link(&gnome), Colour([0, 0x3e, 0x92]));
    assert_eq!(
        gnome.platforms[&Platform::Linux].settings[corners],
        json!(2)
    );
    assert_eq!(gnome.settings[corners], json!(4));
    // A colour of the system's makes way for one that was chosen.
    let light = &gnome.schemes[&SchemeKind::Light];
    assert_eq!(light.colours.get(&Token::Accent).copied(), blue);
    assert!(!light.recipes.contains_key(&Token::Accent));

    let windows = saved(&[Platform::Windows]);
    assert_eq!(Some(link(&windows)), blue);
    assert_eq!(windows.settings[corners], json!(2));
    assert_eq!(windows.platforms, read(FILE).platforms);

    let none = [Change::Setting(corners, None)];
    let here = [Platform::Gnome, Platform::Linux];
    let text = changed(FILE, FileFormat::Toml, &none, &here).expect("changed");
    assert!(!text.contains("corners"), "{text}");
}

/// An editor takes what the reader takes, and marks what it doesn't.
#[test]
fn the_schema_knows_the_new_forms() {
    let schema = jsonschema::validator_for(&theme_schema()).expect("a schema");
    let colours = |accent: &str| json!({ "accent": accent, "link": "#fff", "text": "ours" });
    let file = |accent: &str| {
        json!({
            "name": "Mine",
            "palette": { "ours": "system(accent, #005fb8)" },
            "light": colours(accent),
            "platform": { "kde": { "extends": "nord", "dark": colours(accent) } },
        })
    };
    for good in [
        "system(accent)",
        "system( text , oklch(1 0 0))",
        "mix(ours, #fff, 6%)",
        "mix(system(accent, #000), mix(#000, #fff, 1%), 100%)",
    ] {
        assert!(schema.is_valid(&file(good)), "{good}");
    }
    for bad in ["system()", "mix(#fff, #000)", "mix(#fff, #000, 6)", "#ffff"] {
        assert!(!schema.is_valid(&file(bad)), "{bad}");
    }
    let beos = json!({ "name": "Mine", "platform": { "beos": {} } });
    assert!(!schema.is_valid(&beos));
}

/// The user's own colours can be the system's too, and are written back as
/// they were.
#[test]
fn own_colours_can_be_the_systems() {
    let light = json!({ "accent": "system(accent)", "text": "#101010" });
    let custom = AppearanceCustom {
        light: serde_json::from_value(light.clone()).expect("read"),
        ..AppearanceCustom::default()
    };
    assert!(custom.light.recipes.contains_key(&Token::Accent));
    let back: Value = serde_json::to_value(&custom.light).expect("written");
    assert_eq!(back, light);
}
