// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the core is told of the themes, and what is made of its answer
//! (D880, D881, D885).

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui::AssetSource as _;
use kyubi_core::appearance::ThemeMode;
use kyubi_core::rich_text::Rgb;
use kyubi_core::system_looks::Desktop;
use kyubi_core::theme::{Need, meets};
use kyubi_settings::Setting as _;
use kyubi_settings::groups::{AppearanceCustom, AppearanceFrom, PartFrom};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::theme::{Colour, NewTheme, Part, SchemeKind, Taken, Token, save_theme};

use super::draft::Draft;
use super::library::{KYUBI, Library, Wish, bundled};
use super::system_colours::made;
use super::{Look, Mark, Tokens, drawn, to_rgb};
use crate::assets::{Assets, Icon};
use crate::os_window::pretend_desktop;

const LIGHT: Look = Look {
    mode: ThemeMode::Light,
    high_contrast: false,
};
const DARK: Look = Look {
    mode: ThemeMode::Dark,
    high_contrast: false,
};

/// A directory of settings with the themes given, removed when dropped.
struct Config(PathBuf);

impl Config {
    fn with(name: &str, themes: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-ui-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let config = Self(dir);
        for (id, text) in themes {
            config.write(id, text);
        }
        config
    }

    fn write(&self, id: &str, text: &str) {
        let dir = self.0.join("themes").join(id);
        std::fs::create_dir_all(&dir).expect("created");
        std::fs::write(dir.join("theme.toml"), text).expect("written");
    }

    /// Puts a drawing of one line, `length` long, among the icons of `id`.
    fn draw(&self, id: &str, icon: &str, length: u8) {
        let dir = self.0.join("themes").join(id).join("icons");
        std::fs::create_dir_all(&dir).expect("created");
        let svg = format!(
            "<svg viewBox=\"0 0 24 24\" stroke=\"red\" stroke-width=\"2\"><path d=\"M4 4h{length}\"/></svg>"
        );
        std::fs::write(dir.join(format!("{icon}.svg")), svg).expect("written");
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

fn rgb(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();
    Rgb { red, green, blue }
}

/// The colour of `token` as `wish` has it in `look`, as `0xRRGGBB`.
fn colour(library: &Library, wish: &Wish<'_>, look: Look, token: Token) -> u32 {
    let (colours, _) = library.colours(wish, look);
    super::rgb_hex(colours.of(token))
}

/// Every bundled theme is read without a remark, has a name of its own and
/// whole schemes, both ordinary ones among them, and extends nothing (D885),
/// but for the one that is another theme on each system (D1224). Kyubi's sets
/// every value, so that a look is always whole (TV-5).
#[test]
fn the_bundled_themes_are_whole() {
    let library = bundled();
    let names: Vec<&str> = library.listed().iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Kyubi",
            "Adwaita",
            "Aizome",
            "Breeze",
            "Catppuccin",
            "Clear Sight",
            "Dracula",
            "Dusk",
            "Floating Cards",
            "Fluent",
            "Gruvbox",
            "Iron 98",
            "macOS",
            "Nord",
            "Rosé Pine",
            "Solarized",
            "Sumi",
            "System",
            "Terminal",
            "Tideline",
            "Tokyo Night",
            "Trine",
            "Washi",
        ]
    );
    for theme in library.listed() {
        assert!(!theme.own);
        assert_eq!(theme.mistakes, [], "{}", theme.id);
        assert_eq!(library.troubles(&theme.id), Vec::<String>::new());
        let read = theme.theme();
        if theme.id == "system" {
            assert!(read.extends.is_some() && read.schemes.is_empty());
            assert!(read.settings.is_empty());
            continue;
        }
        assert_eq!(read.extends, None, "{}", theme.id);
        // One theme shows a shape and leaves every colour to Kyubi's own.
        if theme.id == "floating-cards" {
            assert!(read.schemes.is_empty() && !read.settings.is_empty());
            continue;
        }
        for kind in SchemeKind::ALL {
            let scheme = read.schemes.get(&kind);
            let strong = matches!(
                kind,
                SchemeKind::LightHighContrast | SchemeKind::DarkHighContrast
            );
            if strong && scheme.is_none() && theme.id != KYUBI {
                continue;
            }
            let scheme = scheme.expect("the scheme is there");
            // Whole also on a system that has no colours of its own.
            let plain = |token: &Token| match scheme.recipes.get(token) {
                Some(recipe) => made(recipe, None).is_some(),
                None => scheme.colours.contains_key(token),
            };
            assert!(Token::ALL.iter().all(plain), "{}", theme.id);
            assert!(theme.id != KYUBI || scheme.recipes.is_empty());
            assert_eq!(scheme.identity.as_ref().map(|i| i.len() >= 7), Some(true));
        }
    }
    let growth = library.named(KYUBI).expect("bundled").theme().growth;
    assert_eq!(growth.grow, Some(true));
    assert!(growth.lightness_band.is_some() && growth.chroma_band.is_some());
    assert!(growth.gap.is_some());
}

/// Each value by itself: the user's own, then the theme the colours are
/// taken from, then the chosen theme with what it extends, then Kyubi's.
#[test]
fn a_value_comes_from_the_first_that_has_it() {
    let config = Config::with(
        "order",
        &[
            (
                "one",
                "name = \"One\"\nextends = \"base\"\n[dark]\naccent = \"#010101\"\n",
            ),
            (
                "base",
                "name = \"Base\"\n[dark]\naccent = \"#020202\"\nlink = \"#020202\"\n[light]\nlink = \"#020203\"\n",
            ),
            (
                "other",
                "name = \"Other\"\n[dark]\nlink = \"#030303\"\nhover = \"#030303\"\n",
            ),
        ],
    );
    let library = Library::read(&config.0, None);
    let one = Wish::only("one");
    let dark = |wish: &Wish<'_>, token| colour(&library, wish, DARK, token);
    assert_eq!(dark(&one, Token::Accent), 0x01_0101);
    assert_eq!(dark(&one, Token::Link), 0x02_0202);
    let kyubis = colour(&bundled(), &Wish::only(KYUBI), DARK, Token::Text);
    assert_eq!(dark(&one, Token::Text), kyubis);

    let custom: AppearanceCustom = AppearanceCustom {
        dark: serde_json::from_value(serde_json::json!({ "hover": "#040404" })).expect("a scheme"),
        ..AppearanceCustom::default()
    };
    let from = AppearanceFrom {
        dark_colours: PartFrom::try_from("other".to_owned()).expect("a theme"),
        ..AppearanceFrom::default()
    };
    let mixed = Wish {
        theme: "one",
        from: Some(&from),
        custom: Some(&custom),
        draft: None,
        system: None,
    };
    assert_eq!(dark(&mixed, Token::Hover), 0x04_0404);
    assert_eq!(dark(&mixed, Token::Link), 0x03_0303);
    assert_eq!(dark(&mixed, Token::Accent), 0x01_0101);
    // The dark colours of another theme leave the light ones alone.
    assert_eq!(colour(&library, &mixed, LIGHT, Token::Link), 0x02_0203);
}

/// On each system its own table of a theme goes before the rest of it, and
/// that before the theme it extends, which can be another one there (D1221).
#[test]
fn a_theme_has_values_of_its_own_for_a_system() {
    let config = Config::with(
        "systems",
        &[
            (
                "one",
                "name = \"One\"\nextends = \"two\"\n\
                 [dark]\naccent = \"#010101\"\nlink = \"#010101\"\n[shape]\ncorners = 1\n\
                 [platform.linux]\nextends = \"three\"\n\
                 [platform.linux.dark]\nlink = \"#050505\"\nhover = \"#050505\"\n\
                 [platform.linux.shape]\ncorners = 5\n\
                 [platform.gnome.dark]\nhover = \"#060606\"\n\
                 [platform.macos]\nextends = \"three\"\n",
            ),
            ("two", "name = \"Two\"\n[dark]\nborder = \"#020202\"\n"),
            (
                "three",
                "name = \"Three\"\n[dark]\nborder = \"#030303\"\nlink = \"#030303\"\n\
                 [platform.gnome.dark]\nborder = \"#070707\"\n",
            ),
        ],
    );
    let corners = "appearance.shape.corners";
    for (desktop, colours, round) in [
        (Desktop::Windows, [0x01_0101, 0x01_0101, 0x02_0202], 1),
        (Desktop::MacOs, [0x01_0101, 0x01_0101, 0x03_0303], 1),
        (Desktop::Linux, [0x01_0101, 0x05_0505, 0x03_0303], 5),
        (Desktop::Gnome, [0x01_0101, 0x05_0505, 0x07_0707], 5),
    ] {
        pretend_desktop(desktop);
        let library = Library::read(&config.0, None);
        let one = Wish::only("one");
        let found = [Token::Accent, Token::Link, Token::Border]
            .map(|token| colour(&library, &one, DARK, token));
        assert_eq!(found, colours);
        let (settings, _) = library.settings(&Wish::only("one"));
        assert_eq!(settings[corners], serde_json::json!(round));
        let hover = colour(&library, &one, DARK, Token::Hover);
        assert_eq!(hover == 0x06_0606, desktop == Desktop::Gnome);
        assert_eq!(hover == 0x05_0505, desktop == Desktop::Linux);
    }
}

/// The theme "System" is on each desktop the theme of that system, in every
/// colour (D1224), and any of them can be chosen anywhere. Of what it sets
/// beside colours `shape_tests` has the same test.
#[test]
fn the_system_theme_is_the_desktops_own() {
    for (desktop, id) in [
        (Desktop::Windows, "fluent"),
        (Desktop::MacOs, "macos"),
        (Desktop::Gnome, "adwaita"),
        (Desktop::Kde, "breeze"),
        (Desktop::Linux, "adwaita"),
    ] {
        pretend_desktop(desktop);
        let library = Library::read(&PathBuf::from("no-such-folder"), None);
        for look in [LIGHT, DARK].into_iter().flat_map(|look| {
            [false, true].map(|high_contrast| Look {
                high_contrast,
                ..look
            })
        }) {
            let [system, own] = ["system", id].map(|id| {
                let (colours, faults) = library.colours(&Wish::only(id), look);
                assert_eq!(faults, []);
                Token::ALL
                    .iter()
                    .map(|token| super::rgb_hex(colours.of(*token)))
                    .collect::<Vec<_>>()
            });
            assert_eq!(system, own, "{id}");
        }
    }
}

/// A high-contrast scheme that no theme gives is made from the ordinary one
/// (D1003): what a theme does give of it counts, each brightness is by
/// itself, and Kyubi's own scheme is used where there is nothing to make one
/// from.
#[test]
fn a_missing_high_contrast_scheme_is_made() {
    const STRONG: Look = Look {
        high_contrast: true,
        ..DARK
    };
    const STRONG_LIGHT: Look = Look {
        high_contrast: true,
        ..LIGHT
    };
    let config = Config::with(
        "made",
        &[
            (
                "half",
                "name = \"Half\"\n[dark]\nsurface = \"#303060\"\n[dark_high_contrast]\nlink = \"#00ffff\"\n",
            ),
            (
                "child",
                "name = \"Child\"\nextends = \"half\"\n[dark]\naccent = \"#ff0000\"\n",
            ),
        ],
    );
    let library = Library::read(&config.0, None);
    let half = Wish::only("half");
    let kyubi = Wish::only(KYUBI);
    // A third of the surface is left on the way to black.
    assert_eq!(colour(&library, &half, STRONG, Token::Surface), 0x10_1020);
    assert_eq!(colour(&library, &half, STRONG, Token::Link), 0x00_ffff);
    // The user's own theme and the one it extends make one scheme.
    let child = Wish::only("child");
    assert_eq!(colour(&library, &child, STRONG, Token::Surface), 0x10_1020);
    assert_ne!(
        colour(&library, &child, STRONG, Token::Accent),
        colour(&library, &half, STRONG, Token::Accent)
    );
    // There is nothing to make a light one from.
    for token in [Token::Surface, Token::Accent, Token::Text] {
        assert_eq!(
            colour(&library, &half, STRONG_LIGHT, token),
            colour(&library, &kyubi, STRONG_LIGHT, token)
        );
    }
    // Names are made with the rest, and none are grown from them.
    let (colours, _) = library.colours(&child, STRONG);
    assert!(!colours.grow && colours.identity.len() >= 7);
    let (colours, _) = library.colours(&kyubi, STRONG);
    assert!(colours.grow);
}

/// What cannot be followed is told in words, and the look is whole all the
/// same (D881).
#[test]
fn a_fault_is_told_and_leaves_a_whole_look() {
    let config = Config::with(
        "faults",
        &[
            ("lost", "name = \"Lost\"\nextends = \"nowhere\"\n"),
            ("a", "name = \"A\"\nextends = \"b\"\n"),
            ("b", "name = \"B\"\nextends = \"a\"\n"),
            (
                "nord",
                "name = \"My Nord\"\nextends = \"nord\"\n[dark]\naccent = \"#abcdef\"\n",
            ),
        ],
    );
    let library = Library::read(&config.0, None);
    let kyubis = colour(&bundled(), &Wish::only(KYUBI), DARK, Token::Text);
    for (id, words) in [
        ("gone", "There is no theme called gone"),
        (
            "lost",
            "The theme Lost extends nowhere, and there is no such theme",
        ),
        ("a", "The theme B extends a, which extends it in turn"),
    ] {
        let (colours, faults) = library.colours(&Wish::only(id), DARK);
        let said: Vec<&str> = faults.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(said, [words]);
        assert_eq!(super::rgb_hex(colours.of(Token::Text)), kyubis);
    }
    // The user's own copy of a bundled theme is used in its place, and takes
    // the rest from it.
    let (colours, faults) = library.colours(&Wish::only("nord"), DARK);
    assert!(faults.is_empty(), "{faults:?}");
    assert_eq!(super::rgb_hex(colours.of(Token::Accent)), 0xab_cdef);
    let nords = colour(&bundled(), &Wish::only("nord"), DARK, Token::Text);
    assert_eq!(super::rgb_hex(colours.of(Token::Text)), nords);
    assert_eq!(
        library.listed().iter().filter(|t| t.id == "nord").count(),
        1
    );
}

/// A mistake on the way to several parts is told once, also where another
/// one is told in between.
#[test]
fn each_mistake_is_told_once() {
    let lost = "name = \"Lost\"\nextends = \"nowhere\"\n[from]\nshape = \"gone\"\n";
    let config = Config::with("once", &[("lost", lost)]);
    let library = Library::read(&config.0, None);
    let (_, faults) = library.settings(&Wish::only("lost"));
    let said: Vec<&str> = faults.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.iter().any(|words| words.contains("gone")), "{said:?}");
}

/// A theme of the user's own that calls itself `kyubi` changes the
/// interface and never the security marks, whatever it sets (D885).
#[test]
fn no_theme_changes_a_security_mark() {
    let config = Config::with(
        "marks",
        &[(
            "kyubi",
            "name = \"Not Kyubi\"\n[dark]\nsuccess = \"#ff0000\"\nwarning = \"#00ff00\"\ndanger = \"#00ff00\"\n",
        )],
    );
    let library = Library::read(&config.0, None);
    for (theme, look) in [(KYUBI, DARK), ("gruvbox", DARK), ("nord", LIGHT)] {
        let (colours, _) = library.colours(&Wish::only(theme), look);
        let own = Tokens::for_look(look);
        assert_eq!(
            colours.marks.map(Rgb::from).map(super::rgb_hex),
            [own.success, own.warning, own.danger].map(|c| super::rgb_hex(to_rgb(c)))
        );
    }
    let (colours, _) = library.colours(&Wish::only(KYUBI), DARK);
    assert_eq!(super::rgb_hex(colours.of(Token::Success)), 0xff_0000);
}

/// A mark can be read on any one surface, and on several at once or on a
/// ground of its own. On Kyubi's own surfaces it keeps its colour.
#[test]
fn a_mark_can_be_read_wherever_it_is() {
    let marks = [Mark::Safe, Mark::Careful, Mark::Broken];
    for theme in bundled().listed() {
        for look in [LIGHT, DARK] {
            let (colours, _) = bundled().colours(&Wish::only(&theme.id), look);
            let t = Tokens::of(&colours, look, false);
            for mark in marks {
                for backs in [&t.grounds()[..], &t.row_grounds()] {
                    let (ink, ground) = t.mark_over(mark, backs);
                    let on = ground.map_or_else(|| backs.to_vec(), |g| vec![g]);
                    for back in on {
                        assert!(meets(to_rgb(ink), to_rgb(back), Need::Text), "{mark:?}");
                    }
                }
            }
        }
    }
    let t = Tokens::for_look(DARK);
    assert_eq!(t.mark(Mark::Safe, t.surface), t.success);
    assert_eq!(
        t.mark_over(Mark::Broken, &t.row_grounds()),
        (t.danger, None)
    );
    // Black, white and the greys between, where one colour alone would fail.
    for grey in [0x00_0000, 0x55_5555, 0x77_7777, 0xaa_aaaa, 0xff_ffff] {
        for mark in marks {
            let ink = t.mark(mark, drawn(rgb(grey)));
            assert!(
                meets(to_rgb(ink), rgb(grey), Need::Text),
                "{mark:?} on {grey:x}"
            );
        }
    }
    // A grey has 4.5:1 on black and on white, and no colour has 7:1 on both.
    let far = [drawn(rgb(0)), drawn(rgb(0xff_ffff))];
    let strict = Tokens::for_look(Look {
        high_contrast: true,
        ..DARK
    });
    assert!(t.mark_over(Mark::Safe, &far).1.is_none());
    assert_eq!(strict.mark_over(Mark::Safe, &far).1, Some(far[0]));
}

/// Read again with a mistake in it, a theme keeps the values it had, and
/// says which line is wrong. Once the mistake is gone the new ones count.
#[test]
fn a_mistake_keeps_the_last_good_version() {
    let config = Config::with(
        "reload",
        &[("sea", "name = \"Sea\"\n[dark]\nlink = \"#010203\"\n")],
    );
    let first = Library::read(&config.0, None);
    config.write(
        "sea",
        "name = \"Sea\"\n[dark]\nlink = \"#0a0b0c\"\naccent = \"#12\"\n",
    );
    let second = Library::read(&config.0, Some(&first));
    let sea = Wish::only("sea");
    assert_eq!(colour(&second, &sea, DARK, Token::Link), 0x01_0203);
    let troubles = second.troubles("sea");
    let first_trouble = troubles.first().expect("a mistake");
    assert!(
        first_trouble.starts_with("line 4: accent: "),
        "{first_trouble}"
    );
    config.write("sea", "name = \"Sea\"\n[dark]\nlink = \"#0a0b0c\"\n");
    let third = Library::read(&config.0, Some(&second));
    assert_eq!(colour(&third, &sea, DARK, Token::Link), 0x0a_0b0c);
}

/// A pair of colours that cannot be read is named, with its scheme.
#[test]
fn colours_that_are_hard_to_read_are_named() {
    let config = Config::with(
        "faint",
        &[("fog", "name = \"Fog\"\n[light]\ntext = \"#cccccc\"\n")],
    );
    let troubles = Library::read(&config.0, None).troubles("fog");
    assert!(
        troubles.contains(&"light: text has less than 4.5:1 on surface".to_owned()),
        "{troubles:?}"
    );
}

/// An icon comes from the first theme that brings it, as a colour does, and
/// can be taken from another theme than the colours. A file no icon of
/// Kyubi's is named like is told, and so is one that would take the place of
/// what says whether something is safe (D885, D887).
#[test]
fn a_theme_brings_icons() {
    let config = Config::with(
        "icons",
        &[
            ("mine", "name = \"Mine\"\nextends = \"base\"\n"),
            ("base", "name = \"Base\"\n"),
            ("other", "name = \"Other\"\n"),
        ],
    );
    config.draw("mine", "search", 1);
    config.draw("base", "search", 2);
    config.draw("base", "settings", 3);
    config.draw("other", "search", 4);
    config.draw("other", "lock", 5);
    config.draw("other", "no-such-icon", 6);
    let library = Library::read(&config.0, None);
    let lengths = |theme: &str, from: &AppearanceFrom| -> Vec<(Icon, String)> {
        let wish = Wish {
            from: Some(from),
            ..Wish::only(theme)
        };
        let found = library.icons(&wish);
        let length = |svg: String| svg.split("4h ").nth(1)?.chars().next().map(String::from);
        let found = found.into_iter();
        found
            .map(|(icon, svg)| (icon, length(svg.svg(100)).expect("a line")))
            .collect()
    };
    let own = AppearanceFrom::default();
    let mine = lengths("mine", &own);
    assert_eq!(
        mine,
        [
            (Icon::Search, "1".to_owned()),
            (Icon::Settings, "3".to_owned())
        ]
    );
    let from = AppearanceFrom {
        icons: PartFrom::try_from("other".to_owned()).expect("a theme"),
        ..AppearanceFrom::default()
    };
    // What that theme lacks still comes from the chosen one, as a colour does.
    assert_eq!(
        lengths("mine", &from),
        [
            (Icon::Search, "4".to_owned()),
            (Icon::Settings, "3".to_owned())
        ]
    );
    assert_eq!(lengths(KYUBI, &own), []);
    let troubles = library.troubles("other");
    assert_eq!(troubles.len(), 2, "{troubles:?}");
    assert!(troubles.iter().any(|t| t.contains("Kyubi keeps its own")));
    assert!(troubles.iter().any(|t| t.contains("no-such-icon")));

    // Drawn in its place at once, in the thickness of the setting, and gone
    // with the theme.
    let load = |icon: Icon| {
        let path = crate::assets::icon_path(icon);
        let svg = Assets.load(&path).expect("no error").expect("an icon");
        (path, String::from_utf8(svg.into_owned()).expect("a text"))
    };
    let (bundled, _) = load(Icon::Search);
    crate::assets::set_theme_icons(&library.icons(&Wish::only("mine")));
    let (path, svg) = load(Icon::Search);
    assert_ne!(path, bundled);
    assert!(
        svg.contains("M 4 4h 1") && svg.contains("stroke-width=\"2\""),
        "{svg}"
    );
    crate::assets::set_theme_icons(&[]);
    assert_eq!(load(Icon::Search).0, bundled);
}

#[test]
fn every_part_can_be_taken_from_any_theme_in_a_list() {
    for meta in AppearanceFrom::GROUP.metas {
        let choices = super::library::choices(meta.key).unwrap_or_default();
        let first = choices.first().map(|choice| choice.value.as_str());
        assert_eq!(
            first,
            Some(""),
            "{}: the chosen theme comes first",
            meta.key
        );
        assert_eq!(choices.len(), 1 + bundled().listed().len(), "{}", meta.key);
    }
}

/// What `wish` gives: the settings, and every colour of both ordinary looks.
fn looks(
    library: &Library,
    wish: &Wish<'_>,
) -> (BTreeMap<&'static str, serde_json::Value>, Vec<u32>) {
    let (settings, _) = library.settings(wish);
    let colours = [LIGHT, DARK].into_iter().flat_map(|look| {
        let (colours, _) = library.colours(wish, look);
        let all = Token::ALL.iter();
        let all = all.map(move |token| super::rgb_hex(colours.of(*token)));
        all.collect::<Vec<_>>()
    });
    (settings, colours.collect())
}

/// A theme takes parts from others by itself (D1210): what it sets wins over
/// what it takes, and that over the rest of what it extends; it undoes what
/// the theme it extends takes with an empty text; the user's own setting
/// wins over both; and a take that can't be followed is told.
#[test]
fn a_theme_takes_parts_from_others() {
    let config = Config::with(
        "takes",
        &[
            (
                "mine",
                "name = \"Mine\"\nextends = \"base\"\n[dark]\naccent = \"#010101\"\n[from]\ndark_colours = \"other\"\nshape = \"\"\n",
            ),
            (
                "base",
                "name = \"Base\"\n[dark]\naccent = \"#020202\"\nlink = \"#020202\"\nhover = \"#020202\"\n[light]\nlink = \"#020203\"\n[from]\nshape = \"other\"\nfonts = \"gone\"\n",
            ),
            (
                "other",
                "name = \"Other\"\n[dark]\naccent = \"#030303\"\nlink = \"#030303\"\n[light]\nlink = \"#030304\"\n[shape]\ncorners = 21\n[from]\ndark_colours = \"mine\"\n",
            ),
        ],
    );
    let library = Library::read(&config.0, None);
    let mine = Wish::only("mine");
    let dark = |wish: &Wish<'_>, token| colour(&library, wish, DARK, token);
    assert_eq!(dark(&mine, Token::Accent), 0x01_0101);
    assert_eq!(dark(&mine, Token::Link), 0x03_0303);
    assert_eq!(dark(&mine, Token::Hover), 0x02_0202);
    assert_eq!(colour(&library, &mine, LIGHT, Token::Link), 0x02_0203);
    let corners = |wish: &Wish<'_>| {
        let (settings, _) = library.settings(wish);
        settings.get("appearance.shape.corners").cloned()
    };
    assert_eq!(corners(&mine), None);
    assert_eq!(corners(&Wish::only("base")), Some(21.into()));

    let from = |taken: &str, id: &str| -> AppearanceFrom {
        let id = PartFrom::try_from(id.to_owned()).expect("a theme");
        match taken {
            "shape" => AppearanceFrom {
                shape: id,
                ..AppearanceFrom::default()
            },
            _ => AppearanceFrom {
                dark_colours: id,
                ..AppearanceFrom::default()
            },
        }
    };
    let users = from("shape", "other");
    let users = Wish {
        from: Some(&users),
        ..Wish::only("mine")
    };
    assert_eq!(corners(&users), Some(21.into()));

    let told = |faults: Vec<super::library::Fault>| -> Vec<String> {
        faults.into_iter().map(|fault| fault.0).collect()
    };
    assert_eq!(
        told(library.colours(&mine, DARK).1),
        ["The theme Other takes the dark colours from mine, which leads back to it"]
    );
    assert_eq!(
        told(library.settings(&mine).1),
        ["The theme Base takes the fonts from gone, and there is no such theme"]
    );
}

/// Kyubi's own theme has every value, so a part that is taken from it has
/// none of the chosen theme's (B1574).
#[test]
fn a_part_taken_from_kyubis_own_is_kyubis() {
    let config = Config::with("kyubis", &[]);
    let library = Library::read(&config.0, None);
    let kyubis = || PartFrom::try_from(KYUBI.to_owned()).expect("a theme");
    let from = AppearanceFrom {
        light_colours: kyubis(),
        dark_colours: kyubis(),
        shape: kyubis(),
        fonts: kyubis(),
        icons: kyubis(),
        window: kyubis(),
    };
    for kept in library.listed() {
        let wish = Wish {
            from: Some(&from),
            ..Wish::only(&kept.id)
        };
        let (taken, own) = (looks(&library, &wish), looks(&library, &Wish::only(KYUBI)));
        assert_eq!(taken, own, "{}", kept.id);
        for look in [LIGHT, DARK] {
            let strong = Look {
                high_contrast: true,
                ..look
            };
            let link = |wish: &Wish<'_>| colour(&library, wish, strong, Token::Link);
            assert_eq!(link(&wish), link(&Wish::only(KYUBI)), "{}", kept.id);
        }
    }
}

/// What the theme editor draws for a part taken from another theme is what
/// the saved theme gives, whoever that other one is, in the chosen theme's
/// own file, in a copy of a built-in one and in a new theme (D1210).
#[test]
fn a_take_looks_the_same_once_it_is_saved() {
    pretend_desktop(Desktop::Linux);
    let themes = [
        (
            "mine",
            "name = \"Mine\"\nextends = \"nord\"\n[dark]\naccent = \"#010101\"\nlink = \"#010101\"\nidentity = [\"#010101\"]\n[shape]\ncorners = 30\nlines = 3\n[from]\ndark_colours = \"dracula\"\n\
             [platform.linux.dark]\nlink = \"#040404\"\nhover = \"#040404\"\n[platform.linux.shape]\nlines = 4\ncorners = 3\n",
        ),
        (
            "child",
            "name = \"Child\"\nextends = \"mine\"\n[dark]\nlink = \"#020202\"\n[shape]\nlines = 5\n",
        ),
        (
            "system",
            "name = \"System\"\n[platform.linux.dark]\nhover = \"#050505\"\n[platform.linux.shape]\nlines = 2\n",
        ),
        (
            "back",
            "name = \"Back\"\n[dark]\nlink = \"#030303\"\n[from]\ndark_colours = \"mine\"\nshape = \"mine\"\n",
        ),
    ];
    let corners = "appearance.shape.corners";
    for (chosen, name) in [
        ("mine", None),
        ("mine", Some("New")),
        ("child", None),
        ("nord", None),
        ("nord", Some("New")),
    ] {
        for other in [
            "",
            KYUBI,
            "floating-cards",
            "gruvbox",
            "system",
            "mine",
            "child",
            "back",
        ] {
            // What the editor draws is the chosen theme with the take in its
            // own file. A new theme leaves that file as it is, so the two
            // differ where the other theme leads back to the chosen one and
            // that one takes the part itself.
            let leads_back = chosen == "mine" && ["child", "back"].contains(&other);
            if other == chosen || (name.is_some() && leads_back) {
                continue;
            }
            let config = Config::with("same", &themes);
            let library = Library::read(&config.0, None);
            let mut draft = Draft::default();
            let takes = [Taken::DarkColours, Taken::Of(Part::Shape)];
            for taken in takes {
                draft.set_take(taken, Some(other.to_owned()));
            }
            draft.set_colour(SchemeKind::Dark, Token::Accent, Some(Colour([9, 9, 9])));
            draft.set(corners, Some(17.into()));
            let mut drawn = looks(&library, &Wish::only(chosen).with_draft(&draft));

            let takes = takes.map(|taken| (taken, other.to_owned()));
            let mut changes = library.taking(chosen, name.is_some(), &takes, &draft);
            changes.extend(draft.changes());
            let new = NewTheme {
                name: name.unwrap_or("Copy"),
                extends: Some(chosen),
                format: FileFormat::Toml,
            };
            let id = if name.is_some() { "new" } else { chosen };
            save_theme(&config.0, id, new, &changes, library.here()).expect("saved");
            let library = Library::read(&config.0, None);
            let (mut settings, mut colours) = looks(&library, &Wish::only(id));
            let what = format!("{other} in {chosen} as {id}");
            // What is changed one by one lies over both.
            assert_eq!(settings.remove(corners), Some(17.into()), "{what}");
            drawn.0.remove(corners);
            let accent = Token::ALL.iter().position(|token| *token == Token::Accent);
            let accent = Token::ALL.len() + accent.expect("a token");
            assert_eq!(colours[accent], 0x09_0909, "{what}");
            colours[accent] = drawn.1[accent];
            assert_eq!((settings, colours), drawn, "{what}");
        }
    }
}
