// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading theme files (D880, D882): the colours a file may write, what is
//! said of a mistake and where, and that one mistake costs one value.

use kyubi_core::network::EnvFindings;
use kyubi_settings::groups::{AppearanceCustom, PartFrom, ThemeId};
use kyubi_settings::read::Severity;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::shape::Shape;
use kyubi_settings::store::{Context, Options, Settings, parse};
use kyubi_settings::theme::{
    Change, Colour, ColourError, Given, NewTheme, PICTURE, Part, Platform, ReadTheme, SaveError,
    Scheme, SchemeKind, Taken, Token, changed, free_theme_id, own_themes, read_icon, read_theme,
    save_theme, set_aside, theme_schema, valid_theme_id,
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

/// The editor's sliders take a colour apart and put it together again.
#[test]
fn a_colour_survives_being_taken_apart() {
    for red in (0..=255).step_by(15) {
        for green in (0..=255).step_by(15) {
            for blue in (0..=255).step_by(15) {
                let colour = Colour([red, green, blue]);
                assert_eq!(Colour::from_oklch(colour.oklch()), colour);
            }
        }
    }
    let [lightness, chroma, hue] = Colour([128; 3]).oklch();
    assert!((lightness - 0.6).abs() < 0.001);
    assert_eq!((chroma, hue), (0., 0.));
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
        let mut found = keys(&format!("/$defs/{}/properties", kind.name()));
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
    for part in Part::ALL {
        let mut expected: Vec<&str> = Given::of(part).map(|g| g.name).collect();
        if part == Part::Shape {
            // The former name of `focus_mark`.
            expected.push("focus_border");
        }
        expected.sort_unstable();
        let mut found = keys(&format!("/$defs/{}/properties", part.name()));
        found.sort_unstable();
        assert_eq!(found, expected);
    }
}

/// Every setting a theme can give is one that there is (D886).
#[test]
fn what_a_theme_gives_is_a_setting() {
    for given in Given::ALL {
        assert!(given.setting().is_some(), "{}", given.key);
    }
}

/// `[shape]` and `[icons]` take what their settings take, and a bad value
/// costs itself alone.
#[test]
fn a_theme_gives_settings_within_their_bounds() {
    let read = toml(
        r#"
name = "Test"
[shape]
corners = 0
spacing = 40
lines = 1.5
raised = true
focus_mark = "dim"
zoom = 200
[icons]
lines = 130
emoji = "smoke-signals"
"#,
    );
    let expected = [
        (5, Severity::Error, "type"),
        (6, Severity::Error, "type"),
        (9, Severity::Warning, "unknown"),
        (12, Severity::Error, "type"),
    ];
    assert_eq!(mistakes(&read), expected);
    let settings = read.theme.expect("a theme").settings;
    let expected = [
        ("interface.panels.focus_mark", json!("dim")),
        ("appearance.icons.stroke", json!(130)),
        ("appearance.shape.corners", json!(0)),
        ("appearance.shape.raised", json!(true)),
    ];
    assert_eq!(settings, expected.into_iter().collect());
}

/// What a theme gives stands below everything the user, the session and a
/// policy say, in its own profile alone, and reaches no other setting.
#[test]
fn a_themes_value_takes_the_place_of_the_default() {
    let config = std::env::temp_dir().join(format!("kyubi-themed-{}", std::process::id()));
    std::fs::create_dir_all(&config).expect("created");
    std::fs::write(
        config.join("settings.toml"),
        "[appearance.shape]\nspacing = 90\n",
    )
    .expect("written");
    let mut settings = Settings::load(Options {
        config,
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Toml,
    })
    .expect("loaded");
    let values = [
        ("appearance.shape.corners", json!(12)),
        ("appearance.shape.spacing", json!(140)),
        ("appearance.shape.lines", json!(9)),
        ("appearance.shape.focus_line", json!(0)),
        ("appearance.window.overlays_opacity", json!(70)),
        ("appearance.size.zoom", json!(300)),
    ];
    settings.set_theme_values("default", values.into_iter().collect());
    let get = |settings: &Settings, profile: &str, key: &str| {
        let stack = settings.stack(&Context::Window { profile });
        let stack = stack.expect("a stack");
        (stack.inspect(key).expect("a setting"), stack.is_themed(key))
    };
    let (corners, themed) = get(&settings, "default", "appearance.shape.corners");
    assert_eq!((corners.value, themed), (json!(12), true));
    let (spacing, _) = get(&settings, "default", "appearance.shape.spacing");
    assert_eq!((spacing.value, spacing.default), (json!(90), json!(140)));
    for (key, given) in [
        ("appearance.shape.focus_line", json!(0)),
        ("appearance.window.overlays_opacity", json!(70)),
    ] {
        let (found, themed) = get(&settings, "default", key);
        assert_eq!((found.value, themed), (given, true));
    }
    // Out of bounds, and not a theme's to give.
    let (lines, themed) = get(&settings, "default", "appearance.shape.lines");
    assert_eq!((lines.value, themed), (json!(1), false));
    let (zoom, themed) = get(&settings, "default", "appearance.size.zoom");
    assert_eq!((zoom.value, themed), (json!(100), false));
    // Another profile has another theme.
    let (other, themed) = get(&settings, "other", "appearance.shape.corners");
    assert_eq!((other.value, themed), (json!(5), false));
}

/// An icon as editors write it is read, painted in the text's colour alone,
/// and its lines take the thickness asked for.
#[test]
fn an_icon_is_written_anew() {
    let icon = read_icon(
        r##"<?xml version="1.0"?>
        <!-- made by hand -->
        <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"
             fill="none" stroke="#ff0000" stroke-width="2" stroke-linecap="round" class="icon">
          <title>Look</title>
          <g opacity=".5"><circle cx="11" cy="11" r="8"/></g>
          <path d="m21 21-4.34-.5A2 2 0 013 4Z" stroke-width="1.5"/>
        </svg>"##,
    )
    .expect("an icon");
    assert_eq!(
        icon.svg(50),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" \
         stroke=\"currentColor\" stroke-width=\"1\" stroke-linecap=\"round\">\
         <g opacity=\"0.5\"><circle cx=\"11\" cy=\"11\" r=\"8\"></circle></g>\
         <path d=\"m 21 21 -4.34 -0.5A 2 2 0 0 1 3 4Z\" stroke-width=\"0.75\"></path></svg>",
    );
}

/// What could reach a file, grow without bound or stop the library that
/// draws it is refused, and so is whatever an icon has no use for (D887).
#[test]
fn an_icon_with_anything_else_is_refused() {
    let refused = |inside: &str| {
        let text = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" \
             xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 24 24\">{inside}</svg>"
        );
        assert!(
            read_icon(&text).is_err(),
            "{}",
            inside.chars().take(80).collect::<String>()
        );
    };
    refused("<image href=\"/etc/hostname\"/>");
    refused("<use xlink:href=\"#a\"/>");
    refused("<style>* { fill: url(#a) }</style>");
    refused("<script>1</script>");
    refused("<text>a</text>");
    refused("<filter id=\"a\"/>");
    refused("<path d=\"M0 0h1\" style=\"stroke:red\"/>");
    refused("<path d=\"M0 0h1\" onload=\"a()\"/>");
    refused("<path d=\"M0 0h1\" transform=\"scale(9)\"/>");
    refused("<path d=\"M0 0h1\" stroke-width=\"-1\"/>");
    refused("<path d=\"M0 0h1\" stroke-width=\"@\"/>");
    refused("<path d=\"M0 0h1\" stroke-linecap=\"&quot;&gt;\"/>");
    for path in [
        "",
        "h1",
        "M0",
        "M0 0h",
        "M0 0z1",
        "M1e9 0",
        "M9999 0",
        "M0 0a1 1 0 2 0 1 1",
        "MNaN 0",
    ] {
        refused(&format!("<path d=\"{path}\"/>"));
    }
    refused(&"<circle r=\"1\"/>".repeat(65));
    refused(&format!("<path d=\"M0 0{}\"/>", "h1".repeat(4000)));
    refused(&format!("{}{}", "<g>".repeat(6), "</g>".repeat(6)));
    refused(&format!("{}{}", "<g>".repeat(2000), "</g>".repeat(2000)));

    for text in [
        "",
        "not an icon",
        "<html viewBox=\"0 0 1 1\"/>",
        "<svg/>",
        "<svg viewBox=\"0 0 24\"/>",
        "<svg viewBox=\"0 0 0 0\"/>",
        "<!DOCTYPE svg [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;&a;\">]><svg viewBox=\"0 0 1 1\">&b;</svg>",
    ] {
        assert!(read_icon(text).is_err(), "{text}");
    }
}

/// The icons lie beside the theme's file. A file that is no icon is named,
/// and one whose name could be no icon's is passed over.
#[test]
fn a_themes_icons_lie_beside_its_file() {
    let config = std::env::temp_dir().join(format!("kyubi-icons-{}", std::process::id()));
    let icons = config.join("themes/mine/icons");
    std::fs::create_dir_all(&icons).expect("created");
    std::fs::write(config.join("themes/mine/theme.toml"), "name = \"Mine\"\n").expect("written");
    let good = "<svg viewBox=\"0 0 24 24\"><path d=\"M4 4h16\"/></svg>";
    for (name, text) in [
        ("search.svg", good),
        ("bell.svg", "<svg/>"),
        ("Bad Name.svg", good),
        ("search.png", good),
        ("x.svg", &" ".repeat(17 * 1024)),
    ] {
        std::fs::write(icons.join(name), text).expect("written");
    }
    let themes = own_themes(&config).expect("read");
    std::fs::remove_dir_all(&config).expect("removed");
    let read = &themes.first().expect("a theme").icons;
    let names: Vec<&str> = read.icons.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["search"]);
    assert_eq!(
        read.mistakes,
        [
            "icons/bell.svg: it has no viewBox",
            "icons/x.svg: the file is larger than 16 KiB"
        ]
    );
}

/// A theme names its fonts, one visible line each.
#[test]
fn a_theme_names_its_fonts() {
    let read = toml(
        "name = \"Mine\"\n[fonts]\ninterface = \"Atkinson Hyperlegible\"\nmessages = \"Example Serif\"\ncode = \"\"\n",
    );
    assert_eq!(mistakes(&read).len(), 1);
    let settings = read.theme.expect("a theme").settings;
    let interface = ("appearance.fonts.interface", json!("Atkinson Hyperlegible"));
    let messages = ("appearance.fonts.messages", json!("Example Serif"));
    assert_eq!(settings, [interface, messages].into_iter().collect());
}

/// The themes that parts are taken from stand in a table of their own, each
/// by its id, or empty for nobody (D1210). They are written and taken out
/// like the other values, in each format.
#[test]
fn a_theme_names_the_themes_it_takes_parts_from() {
    let read = toml(
        "name = \"Mine\"\n[from]\nshape = \"nord\"\nlight_colours = \"\"\nicons = \"No Id\"\nsounds = \"nord\"\n",
    );
    assert_eq!(mistakes(&read).len(), 2, "{:?}", read.diagnostics);
    let from = read.theme.expect("a theme").from;
    let said = [
        (Taken::LightColours, String::new()),
        (Taken::Of(Part::Shape), "nord".to_owned()),
    ];
    assert_eq!(from, said.into_iter().collect());

    for (text, format) in [
        (
            "name = \"Mine\"\n\n[light]\nidentity = [\"#102030\"]\n",
            FileFormat::Toml,
        ),
        (
            "{ \"name\": \"Mine\", \"light\": { \"identity\": [\"#102030\"] } }\n",
            FileFormat::Jsonc,
        ),
        (
            "name: Mine\nlight:\n  identity: ['#102030']\n",
            FileFormat::Yaml,
        ),
    ] {
        let takes = [
            Change::NoIdentity(SchemeKind::Light),
            Change::From(Taken::LightColours, Some("nord".to_owned())),
            Change::From(Taken::Of(Part::Window), Some(String::new())),
        ];
        let new = changed(text, format, &takes, &[]).expect("changed");
        let theme = read_theme(&new, format).theme.expect("a theme");
        assert_eq!(theme.from.len(), 2, "{new}");
        assert!(!new.contains("identity"), "{new}");
        let none = Taken::ALL.map(|taken| Change::From(taken, None));
        let without = changed(&new, format, &none, &[]).expect("changed");
        assert!(!without.contains("from"), "{without}");
    }
}

/// An edit in the theme editor changes the lines of its values and nothing
/// else, in each format: comments, order and names of the palette stay
/// (D889).
#[test]
fn a_saved_change_keeps_the_rest_of_the_file() {
    let toml = "# Mine\nname = \"Mine\"\n\n[palette]\nsea = \"#003366\"\n\n[light]\n# the sea\nlink = \"sea\"\naccent = \"#aa0000\" # red\n";
    let changes = [
        Change::Colour(SchemeKind::Light, Token::Accent, Some(Colour([0, 0xaa, 0]))),
        Change::Colour(SchemeKind::Dark, Token::Text, Some(Colour([255; 3]))),
        Change::Setting("appearance.shape.corners", Some(json!(9))),
        Change::Setting("interface.panels.focus_mark", Some(json!("dim"))),
    ];
    assert_eq!(
        changed(toml, FileFormat::Toml, &changes, &[]).expect("changed"),
        "# Mine\nname = \"Mine\"\n\n[palette]\nsea = \"#003366\"\n\n[light]\n# the sea\nlink = \"sea\"\naccent = \"#00aa00\" # red\n\n[dark]\ntext = \"#ffffff\"\n\n[shape]\ncorners = 9\nfocus_mark = \"dim\"\n"
    );
    let jsonc = "{\n  // Mine\n  \"name\": \"Mine\",\n  \"light\": {\n    \"accent\": \"#aa0000\" // red\n  }\n}\n";
    let new = changed(jsonc, FileFormat::Jsonc, &changes, &[]).expect("changed");
    assert!(new.starts_with("{\n  // Mine\n  \"name\": \"Mine\",\n  \"light\": {\n    \"accent\": \"#00aa00\" // red\n  }"), "{new}");
    let yaml = "# Mine\nname: Mine\nlight:\n  accent: '#aa0000' # red\n";
    let new = changed(yaml, FileFormat::Yaml, &changes, &[]).expect("changed");
    assert!(
        new.contains("# Mine\nname: Mine\nlight:\n  accent: '#00aa00' # red\n"),
        "{new}"
    );

    // Taking the values out again leaves no empty tables behind.
    let without = [
        Change::Colour(SchemeKind::Light, Token::Accent, None),
        Change::Colour(SchemeKind::Dark, Token::Text, None),
    ];
    let new = changed(toml, FileFormat::Toml, &without, &[]).expect("changed");
    assert!(!new.contains("accent") && new.contains("link") && !new.contains("dark"));
}

/// A theme saved before `focus_border` was called `focus_mark` keeps what it
/// says and passes the schema, and saving the value writes the new name
/// (B1570).
#[test]
fn a_former_name_is_still_read() {
    let validator = jsonschema::validator_for(&theme_schema()).expect("a schema");
    let old = r#"{ "name": "Mine", "shape": { "corners": 3, "focus_border": "dim" } }"#;
    let read = read_theme(old, FileFormat::Jsonc);
    assert_eq!(mistakes(&read), []);
    let settings = read.theme.expect("read").settings;
    assert_eq!(
        settings.get("interface.panels.focus_mark"),
        Some(&json!("dim"))
    );
    assert!(validator.is_valid(&serde_json::from_str(old).expect("JSON")));
    for (format, old) in [
        (FileFormat::Jsonc, old),
        (
            FileFormat::Toml,
            "name = \"Mine\"\n[shape]\nfocus_border = \"dim\"\n",
        ),
        (
            FileFormat::Yaml,
            "name: Mine\nshape:\n  focus_border: dim\n",
        ),
    ] {
        let to = |value| [Change::Setting("interface.panels.focus_mark", value)];
        let new = changed(old, format, &to(Some(json!("off"))), &[]).expect("changed");
        assert!(
            !new.contains("focus_border") && new.contains("focus_mark"),
            "{new}"
        );
        let new = changed(old, format, &to(None), &[]).expect("changed");
        assert!(!new.contains("focus"), "{new}");
    }
    // In what a theme has for one system too.
    let old = "name = \"Mine\"\n[platform.linux.shape]\nfocus_border = \"dim\"\n";
    let to = [Change::Setting(
        "interface.panels.focus_mark",
        Some(json!("off")),
    )];
    let new = changed(old, FileFormat::Toml, &to, &[Platform::Linux]).expect("changed");
    assert!(
        !new.contains("focus_border") && new.contains("[platform.linux.shape]\nfocus_mark"),
        "{new}"
    );
}

/// Whatever the theme editor can save passes the schema that Kyubi writes
/// for theme files: every value of a list, both ends of every number, and
/// every colour, in a new file and in each format (B1570).
#[test]
fn whatever_is_saved_passes_the_schema() {
    let validator = jsonschema::validator_for(&theme_schema()).expect("a schema");
    let values = |given: &Given| -> Vec<Value> {
        let meta = given.setting().expect("a setting");
        let shape = Shape::of(meta);
        let texts: Vec<String> = match &shape {
            Shape::Toggle => vec!["true".into(), "false".into()],
            Shape::Choice(choices) => choices.iter().map(|c| c.value.clone()).collect(),
            Shape::Number { min, max, auto } => {
                let ends = [min, max].map(|n| n.expect("a bound").to_string());
                let auto = auto.then(|| "auto".to_owned());
                ends.into_iter().chain(auto).collect()
            }
            Shape::Text => vec!["Example".into()],
            other => panic!("{} is {}", given.key, other.name()),
        };
        let values = texts.iter().map(|text| {
            let value = meta.value_from_text(&shape.typed(text));
            value.unwrap_or_else(|e| panic!("{} = {text}: {}", given.key, e.message))
        });
        values.collect()
    };
    let most = Given::ALL.iter().map(|given| values(given).len()).max();
    for format in [FileFormat::Toml, FileFormat::Jsonc, FileFormat::Yaml] {
        for turn in 0..most.expect("some") {
            let settings = Given::ALL.iter().map(|given| {
                let values = values(given);
                let value = values.iter().cycle().nth(turn).cloned();
                Change::Setting(given.key, value)
            });
            let colours = SchemeKind::ALL.into_iter().flat_map(|kind| {
                let all = Token::ALL.iter();
                all.map(move |token| Change::Colour(kind, *token, Some(Colour([1, 160, 255]))))
            });
            let changes: Vec<Change> = settings
                // Saving copies the picture, which is another test's.
                .filter(|change| !matches!(change, Change::Setting(PICTURE, _)))
                .chain(colours)
                .chain(Taken::ALL.map(|taken| {
                    let id = if turn == 0 { "" } else { "nord" };
                    Change::From(taken, Some(id.to_owned()))
                }))
                .collect();
            let config = std::env::temp_dir().join(format!(
                "kyubi-schema-{}-{turn}-{}",
                format.name(),
                std::process::id()
            ));
            let _clean = std::fs::remove_dir_all(&config);
            let new = NewTheme {
                name: "Mine",
                extends: Some("nord"),
                format,
            };
            let read = save_theme(&config, "mine", new, &changes, &[]).expect("saved");
            assert_eq!(mistakes(&read), []);
            let file = config.join(format!("themes/mine/theme.{}", format.name()));
            let text = std::fs::read_to_string(file).expect("the file");
            std::fs::remove_dir_all(&config).expect("removed");
            let Ok((root, _)) = parse(&text, format) else {
                panic!("the file is not read: {text}");
            };
            let value = root.to_json();
            let wrong: Vec<String> = validator
                .iter_errors(&value)
                .map(|e| format!("{}: {e}", e.instance_path()))
                .collect();
            assert!(wrong.is_empty(), "{wrong:?} in {text}");
        }
    }
}

/// A change that no theme can hold, or one of a file that can't be read, is
/// refused.
#[test]
fn a_change_that_cannot_be_kept_is_refused() {
    let change = |key, value| [Change::Setting(key, Some(value))];
    let text = "name = \"Mine\"\n";
    let refused =
        |text: &str, changes: &[Change]| changed(text, FileFormat::Toml, changes, &[]).is_err();
    assert!(refused(text, &change("appearance.size.zoom", json!(200))));
    assert!(refused(
        text,
        &change("appearance.shape.corners", json!(99))
    ));
    assert!(refused(
        "name = \n",
        &change("appearance.shape.corners", json!(1))
    ));
    assert!(refused(
        "name = \"a\"\nshape = 3\n",
        &change("appearance.shape.corners", json!(1))
    ));
    assert!(!refused(
        text,
        &change("appearance.shape.corners", json!(1))
    ));
}

/// The first change of a bundled theme makes the user's own of the same id,
/// which extends it; the next goes into that file (D880).
#[test]
fn a_theme_is_saved_in_its_directory() {
    for format in [FileFormat::Toml, FileFormat::Jsonc, FileFormat::Yaml] {
        let config = std::env::temp_dir().join(format!(
            "kyubi-saved-{}-{}",
            format.name(),
            std::process::id()
        ));
        let _clean = std::fs::remove_dir_all(&config);
        let new = NewTheme {
            name: "Nord",
            extends: Some("nord"),
            format,
        };
        let corners = |n: u8| [Change::Setting("appearance.shape.corners", Some(json!(n)))];
        save_theme(&config, "nord", new, &corners(3), &[]).expect("saved");
        let accent = Colour([1, 2, 3]);
        let change = Change::Colour(SchemeKind::Dark, Token::Accent, Some(accent));
        let read = save_theme(&config, "nord", new, &[change], &[]).expect("saved");
        let themes = own_themes(&config).expect("read");
        // Set aside it is no theme any more, and its file is still there.
        let aside = set_aside(&config, "nord").expect("moved");
        assert!(aside.join(format!("theme.{}", format.name())).is_file());
        assert!(own_themes(&config).expect("read").is_empty());
        save_theme(&config, "nord", new, &corners(4), &[]).expect("saved");
        assert_ne!(set_aside(&config, "nord").expect("moved"), aside);
        std::fs::remove_dir_all(&config).expect("removed");
        let theme = themes.first().and_then(|t| t.read.theme.clone());
        assert_eq!(theme, read.theme);
        let theme = theme.expect("a theme");
        assert_eq!(mistakes(&read), [], "{format:?}");
        assert_eq!(
            (theme.name.as_str(), theme.extends.as_deref()),
            ("Nord", Some("nord"))
        );
        assert_eq!(theme.settings["appearance.shape.corners"], json!(3));
        assert_eq!(
            theme.schemes[&SchemeKind::Dark].colours[&Token::Accent],
            accent
        );
    }
    let new = NewTheme {
        name: "x",
        extends: None,
        format: FileFormat::Toml,
    };
    let nowhere = std::path::Path::new("/nowhere");
    assert!(matches!(
        save_theme(nowhere, "../x", new, &[], &[]),
        Err(SaveError::Id)
    ));
}

#[test]
fn a_new_theme_gets_an_id_of_its_own() {
    assert_eq!(free_theme_id("My Theme!", &[]), "my-theme");
    assert_eq!(free_theme_id("Nord", &["nord", "nord-2"]), "nord-3");
    assert_eq!(free_theme_id("夜", &[]), "theme");
    let long = free_theme_id(&"a b".repeat(40), &[]);
    assert!(valid_theme_id(&long), "{long}");
}
