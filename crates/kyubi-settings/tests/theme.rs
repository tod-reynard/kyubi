// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading theme files (D880, D882): the colours a file may write, what is
//! said of a mistake and where, and that one mistake costs one value.

use kyubi_settings::groups::{AppearanceCustom, PartFrom, ThemeId};
use kyubi_settings::read::Severity;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::theme::{
    Colour, ColourError, ReadTheme, Scheme, SchemeKind, Token, own_themes, read_theme, theme_schema,
};
use serde_json::{Value, json};

fn toml(text: &str) -> ReadTheme {
    read_theme(text, FileFormat::Toml)
}

/// Each mistake as its line, its severity and its code.
fn mistakes(read: &ReadTheme) -> Vec<(usize, Severity, &'static str)> {
    read.diagnostics
        .iter()
        .map(|d| (d.start.line, d.severity, d.code))
        .collect()
}

fn scheme(read: &ReadTheme, kind: SchemeKind) -> &Scheme {
    let theme = read.theme.as_ref().expect("the file is read");
    theme.schemes.get(&kind).expect("the scheme is there")
}

#[test]
fn a_colour_has_three_forms() {
    for (text, expected) in [
        ("#5bc7c5", [0x5b, 0xc7, 0xc5]),
        ("#5BC7C5", [0x5b, 0xc7, 0xc5]),
        ("#0fa", [0x00, 0xff, 0xaa]),
        ("oklch(1 0 0)", [255, 255, 255]),
        ("oklch(0 0 0)", [0, 0, 0]),
        // The three primaries, from CSS Color 4's own examples of Oklch.
        ("oklch(62.796% 0.25768 29.234)", [255, 0, 0]),
        ("oklch(86.644% 0.29483 142.495)", [0, 255, 0]),
        ("oklch(0.45201 0.31321 264.052deg)", [0, 0, 255]),
    ] {
        assert_eq!(text.parse(), Ok(Colour(expected)), "{text}");
    }
    for (text, why) in [
        ("red", ColourError::NotAColour),
        ("", ColourError::NotAColour),
        ("https://example.org/a.png", ColourError::NotAColour),
        ("#12345", ColourError::Hex),
        ("#12345678", ColourError::Hex),
        ("#+12345", ColourError::Hex),
        ("#ééé", ColourError::Hex),
        ("oklch(0.5 0.1)", ColourError::Oklch),
        ("oklch(0.5 0.1 200 / 0.5)", ColourError::Oklch),
        ("oklch(NaN 0.1 200)", ColourError::Oklch),
        ("oklch(2 0.1 200)", ColourError::Oklch),
        ("oklch(0.5 0.1 200", ColourError::Oklch),
    ] {
        assert_eq!(text.parse::<Colour>(), Err(why), "{text}");
    }
}

/// A colour that no screen of sRGB has keeps its lightness and hue: the
/// answer is a real blue-green and not a channel cut off.
#[test]
fn a_colour_outside_srgb_loses_only_chroma() {
    let far: Colour = "oklch(0.7 0.4 200)".parse().expect("a colour");
    let near: Colour = "oklch(0.7 0.12 200)".parse().expect("a colour");
    let Colour([r, g, b]) = far;
    assert!(r < 30 && g > 160 && b > 160, "{far}");
    let Colour([_, near_g, near_b]) = near;
    assert!(
        g.abs_diff(near_g) < 12 && b.abs_diff(near_b) < 12,
        "{far} {near}"
    );
}

/// The same theme in the three formats, with a palette that is named before
/// it stands in the file.
#[test]
fn the_three_formats_say_the_same() {
    let expected = toml(
        r##"
name = "Test"
extends = "nord"
[light]
accent = "sea"
identity = ["sea", "#123456"]
[palette]
sea = "#0fa"
[identity]
grow = false
gap = 0.05
"##,
    );
    assert_eq!(mistakes(&expected), []);
    let light = scheme(&expected, SchemeKind::Light);
    let sea = Colour([0, 255, 170]);
    assert_eq!(light.colours.get(&Token::Accent), Some(&sea));
    assert_eq!(light.identity, Some(vec![sea, Colour([0x12, 0x34, 0x56])]));
    let theme = expected.theme.expect("read");
    assert_eq!(theme.extends.as_deref(), Some("nord"));
    assert_eq!(
        (theme.growth.grow, theme.growth.gap),
        (Some(false), Some(50_000))
    );

    let jsonc = r##"{
  // A comment.
  "$schema": "../../schemas/theme.schema.json",
  "name": "Test", "extends": "nord",
  "palette": { "sea": "#0fa" },
  "light": { "accent": "sea", "identity": ["sea", "#123456"] },
  "identity": { "grow": false, "gap": 0.05 },
}"##;
    let yaml = r##"
name: Test
extends: nord
palette: { sea: "#0fa" }
light:
  accent: sea
  identity: [sea, "#123456"]
identity: { grow: false, gap: 0.05 }
"##;
    for (text, format) in [(jsonc, FileFormat::Jsonc), (yaml, FileFormat::Yaml)] {
        let read = read_theme(text, format);
        assert_eq!(mistakes(&read), [], "{format:?}");
        assert_eq!(read.theme.as_ref(), Some(&theme), "{format:?}");
    }
}

/// A mistake costs its own value and names its line; what is around it
/// counts.
#[test]
fn a_mistake_costs_one_value() {
    let read = toml(
        r##"name = "Test"
wings = 2
[dark]
accent = "#zzz"
text = "#fff"
lock = "#0f0"
link = "sea"
border = 7
identity = ["#fff", "sea"]
[identity]
gap = 3
"##,
    );
    assert_eq!(
        mistakes(&read),
        [
            (2, Severity::Warning, "unknown"),
            (4, Severity::Error, "colour"),
            (6, Severity::Warning, "unknown"),
            (7, Severity::Error, "colour"),
            (8, Severity::Error, "colour"),
            (9, Severity::Error, "colour"),
            (11, Severity::Error, "range"),
        ]
    );
    assert!(read.has_errors());
    let dark = scheme(&read, SchemeKind::Dark);
    assert_eq!(
        dark.colours.iter().collect::<Vec<_>>(),
        [(&Token::Text, &Colour([255; 3]))]
    );
    assert_eq!(dark.identity, None);
}

#[test]
fn a_text_that_is_no_file_of_its_format_gives_no_theme() {
    let read = toml("name = \"Test\"\n[dark\n");
    assert!(read.theme.is_none());
    assert_eq!(
        mistakes(&read).first().map(|m| (m.0, m.2)),
        Some((2, "syntax"))
    );
}

/// What a stranger's theme says of itself cannot turn round or hide what is
/// beside it, nor fill the list (D882).
#[test]
fn a_name_is_one_visible_line() {
    let long = "x".repeat(65);
    for name in ["a\\u202eb", "a\\nb", "a\\u200bb", long.as_str()] {
        let read = toml(&format!("name = \"{name}\"\n"));
        assert_eq!(mistakes(&read), [(1, Severity::Error, "name")], "{name}");
        assert_eq!(read.theme.map(|t| t.name), Some(String::new()));
    }
    let nameless = toml("[dark]\n");
    assert_eq!(mistakes(&nameless), [(1, Severity::Warning, "name")]);
}

/// The user's own themes are the directories with a theme file and a name
/// that can be an id. A file that is too large is refused unread.
#[test]
fn own_themes_are_the_folders_with_a_theme_file() {
    let config = std::env::temp_dir().join(format!("kyubi-themes-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&config);
    assert!(
        own_themes(&config)
            .expect("no folder is no theme")
            .is_empty()
    );
    let write = |id: &str, file: &str, text: &str| {
        let dir = config.join("themes").join(id);
        std::fs::create_dir_all(&dir).expect("created");
        std::fs::write(dir.join(file), text).expect("written");
    };
    write("sea", "theme.toml", "name = \"Sea\"\n");
    write("sea", "theme.jsonc", "{ \"name\": \"Not this one\" }");
    write("air", "theme.yaml", "name: Air\n");
    write("Not An Id", "theme.toml", "name = \"No\"\n");
    write("empty", "notes.txt", "");
    write(
        "huge",
        "theme.toml",
        &format!("# {}\n", "x".repeat(300_000)),
    );
    let read = own_themes(&config).expect("listed");
    let _removed = std::fs::remove_dir_all(&config);
    let names: Vec<_> = read
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.read.theme.as_ref().map(|t| t.name.as_str()),
            )
        })
        .collect();
    assert_eq!(
        names,
        [("air", Some("Air")), ("huge", None), ("sea", Some("Sea"))]
    );
    assert_eq!(
        read.iter().map(|t| t.read.has_errors()).collect::<Vec<_>>(),
        [false, true, false]
    );
}

/// The user's own colours are written with a theme's names, and read back as
/// they were.
#[test]
fn own_colours_keep_their_names() {
    let value = json!({ "accent": "#0d6a6d", "identity": ["#102030"] });
    let scheme: Scheme = serde_json::from_value(value.clone()).expect("a scheme");
    assert_eq!(serde_json::to_value(&scheme).expect("serializes"), value);
    for bad in [
        json!({ "lock": "#0f0" }),
        json!({ "accent": "teal" }),
        json!({ "accent": 3 }),
        json!({ "identity": [] }),
    ] {
        assert!(
            serde_json::from_value::<Scheme>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert_eq!(AppearanceCustom::default().dark, Scheme::default());
}

#[test]
fn a_theme_setting_is_an_id() {
    assert_eq!(ThemeId::default().as_str(), "kyubi");
    for bad in ["", "../up", "Nord", "a/b", "con."] {
        assert!(ThemeId::try_from(bad.to_owned()).is_err(), "{bad}");
    }
    assert_eq!(PartFrom::default().theme(), None);
    let from = PartFrom::try_from("nord".to_owned()).expect("an id");
    assert_eq!(from.theme(), Some("nord"));
}

/// The schema knows every key the reader does, and no key of a security
/// mark (D885).
#[test]
fn the_schema_has_what_the_reader_reads() {
    let schema = theme_schema();
    jsonschema::validator_for(&schema).expect("a schema");
    let keys = |pointer: &str| -> Vec<String> {
        let object = schema.pointer(pointer).and_then(Value::as_object);
        object.expect("an object").keys().cloned().collect()
    };
    for kind in SchemeKind::ALL {
        let mut expected: Vec<&str> = Token::ALL.iter().map(|t| t.name()).collect();
        expected.push("identity");
        expected.sort_unstable();
        let mut found = keys(&format!("/properties/{}/properties", kind.name()));
        found.sort_unstable();
        assert_eq!(found, expected);
        for key in found {
            assert!(!key.contains("shield") && !key.contains("lock"), "{key}");
        }
    }
    let every_key = r##"
name = "Test"
description = "One."
author = "Nobody"
licence = "MIT"
extends = "nord"
[palette]
sea = "#0fa"
[identity]
grow = true
lightness_band = 0.07
chroma_band = 0.05
gap = 0.04
"##;
    assert_eq!(mistakes(&toml(every_key)), []);
}
