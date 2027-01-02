// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the theme editor (`theme_editor.rs`, D889): a change is
//! drawn at once and in no file until it is saved, saving a built-in theme
//! makes a copy of the user's own that holds only what was changed and wins
//! over the user's own value, and the editor can be used with the mouse
//! alone and with the keys alone.

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, point, px,
    size,
};
use kyubi_core::layout::Region;
use kyubi_settings::theme::{Colour, Token};

use super::context_menu_tests::{bounds, click, drag, drawn};
use super::drag_tests::{press, run, status};
use super::stage_tests::{Config, show, staged};
use super::theme_editor::ThemeEditorSnap;
use super::theme_editor::actions::{
    Open, PointAt, PutAside, Save, SaveAsNew, Select, Set, ShowTab, Slide, SliderArg, TabArg,
    UndoAll,
};
use super::{PanelKind, Workspace};
use crate::a11y::Pressables;
use crate::settings_editor;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// How wide the right dock is before anyone moves its edge, in em.
const WIDTH: u32 = 32;
const PROFILE: &str =
    r#"{ "appearance.colours.mode": "dark", "appearance.colours.theme": "nord" }"#;
/// The file that saving Nord writes.
const OWN: &str = "themes/nord/theme.jsonc";

/// A window in the dark Nord with the editor open.
fn editor<'a>(
    config: &Config,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (stage, cx) = staged(cx, config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let ws = show(&stage, cx, "default");
    run(cx, Open);
    (ws, cx)
}

fn snap(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> ThemeEditorSnap {
    cx.update(|_, cx| ws.read(cx).theme_editor_snap(cx))
}

fn colour(ws: &Entity<Workspace>, token: Token, cx: &mut VisualTestContext) -> Colour {
    ws.read_with(cx, |ws, _| ws.colour_now(token))
}

fn typed(hex: &str) -> Colour {
    hex.parse().expect("a colour")
}

fn select(row: &str) -> Select {
    Select {
        row: row.to_owned(),
    }
}

fn set(row: &str, value: &str) -> Set {
    Set {
        row: row.to_owned(),
        value: value.to_owned(),
    }
}

/// The editor opens once, in the right dock as wide as that is, from the button beside the theme in the settings too.
#[gpui::test]
fn the_editor_opens_beside_what_it_changes(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let open = |cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, _| {
            let layout = &ws.layout;
            let kind = PanelKind::View(ViewKind::ThemeEditor);
            let panels = layout.panels().into_iter();
            let panels = panels.filter(|p| ws.panel_kind(*p) == kind);
            let regions = panels.map(|p| layout.group_of(p).and_then(|g| layout.region_of(g)));
            (regions.collect::<Vec<_>>(), layout.dock_size(Region::Right))
        })
    };
    assert_eq!(open(cx), (vec![Some(Region::Right)], WIDTH));
    run(cx, crate::actions::OpenSettings);
    run(
        cx,
        settings_editor::Select {
            key: "appearance.colours.theme".to_owned(),
        },
    );
    let at = drawn(
        cx,
        "kyubi.panel.settings.",
        ".setting.appearance.colours.theme.edit",
    );
    click(cx, at);
    assert_eq!(open(cx).0, vec![Some(Region::Right)]);
    let model = ws.read_with(cx, |ws, cx| ws.panel_model(ws.layout.focused_panel(), cx));
    assert!(matches!(model, Some(ModelSnap::ThemeEditor(_))));
}

/// The mouse alone: a slider is dragged, the change is drawn at once and is
/// in no file, and the button saves it in a copy that holds nothing else.
/// The user's own value for that colour, which would hide it, goes; the one
/// for another colour stays. Another save writes into the same file.
#[gpui::test]
fn a_dragged_colour_is_drawn_at_once_and_saved_in_a_copy(cx: &mut TestAppContext) {
    let config = Config::new(&[(
        "default",
        r##"{
            "appearance.colours.mode": "dark",
            "appearance.colours.theme": "nord",
            "appearance.custom.dark": { "accent": "#ff0000", "link": "#00ffff" }
        }"##,
    )]);
    let (ws, cx) = editor(&config, cx);
    let before = colour(&ws, Token::Accent, cx);
    assert_eq!(before, typed("#ff0000"));
    let own_file = config.read("profiles/default/settings.jsonc");

    let hue = drawn(cx, "kyubi.panel.theme_editor.", ".slider.hue");
    drag(cx, hue, hue + point(px(40.), px(6.)));
    let after = colour(&ws, Token::Accent, cx);
    assert_ne!(after, before);
    // The button is up: the pointer moves nothing any more.
    cx.simulate_mouse_up(hue, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(hue, None, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(colour(&ws, Token::Accent, cx), after);
    let now = snap(&ws, cx);
    assert_eq!((now.unsaved, now.slider, now.own), (1, "hue", false));
    assert_eq!(config.read(OWN), "");
    assert_eq!(config.read("profiles/default/settings.jsonc"), own_file);

    let save = drawn(cx, "kyubi.panel.theme_editor.", ".save");
    click(cx, save);
    let now = snap(&ws, cx);
    assert_eq!((now.unsaved, now.own), (0, true));
    assert_eq!(colour(&ws, Token::Accent, cx), after);
    let file = config.read(OWN);
    assert!(file.contains(r#""extends": "nord""#), "{file}");
    assert!(file.contains(&format!(r#""accent": "{after}""#)), "{file}");
    assert!(!file.contains("link") && !file.contains("light"), "{file}");
    let own_file = config.read("profiles/default/settings.jsonc");
    assert!(!own_file.contains("accent"), "{own_file}");
    assert!(own_file.contains("#00ffff"), "{own_file}");

    run(cx, set("text", "#ffffff"));
    run(cx, Save);
    let file = config.read(OWN);
    assert!(
        file.contains("accent") && file.contains("#ffffff"),
        "{file}"
    );
}

/// The keys alone: a colour is found, moved step by step, typed, made
/// readable again, taken back and saved. A text that is no colour is
/// refused and stays in the field.
#[gpui::test]
fn the_keys_do_all_of_it(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let selected = |cx: &mut VisualTestContext| {
        let rows = snap(&ws, cx).rows;
        rows.into_iter().find(|row| row.selected).expect("a row")
    };
    assert_eq!(selected(cx).name, "accent");
    press(cx, "down");
    assert_eq!(selected(cx).name, "text");
    let before = colour(&ws, Token::Text, cx);
    press(cx, "left left right");
    assert_ne!(colour(&ws, Token::Text, cx), before);
    press(cx, "right");
    press(cx, "delete");
    assert_eq!(colour(&ws, Token::Text, cx), before);

    press(cx, "enter");
    assert_eq!(snap(&ws, cx).open, Some("field"));
    cx.simulate_input("red-ish");
    press(cx, "enter");
    assert_eq!(snap(&ws, cx).open, Some("field"));
    assert!(status(&ws, cx).expect("it is told").starts_with("Refused"));
    press(cx, "secondary-a");
    cx.simulate_input("#404855");
    press(cx, "enter");
    assert_eq!(snap(&ws, cx).open, None);
    assert_eq!(colour(&ws, Token::Text, cx), typed("#404855"));
    assert!(selected(cx).hard_to_read);
    run(cx, super::theme_editor::actions::Fix);
    assert!(!selected(cx).hard_to_read && selected(cx).changed);
    press(cx, "secondary-s");
    assert_eq!(snap(&ws, cx).unsaved, 0);
    assert!(config.read(OWN).contains("text"));

    // The other tabs hold numbers, choices and switches.
    press(cx, "pagedown");
    assert_eq!(snap(&ws, cx).tab, "shape");
    run(cx, select("appearance.shape.corners"));
    let radius = selected(cx).value;
    press(cx, "right");
    assert_ne!(selected(cx).value, radius);
    run(cx, UndoAll);
    assert_eq!(selected(cx).value, radius);
}

/// Changes can become a new theme, which is used then. Putting it aside
/// keeps its file and goes back to a theme that is there.
#[gpui::test]
fn changes_become_a_new_theme_that_can_be_put_aside(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    run(cx, set("accent", "#a0e0ff"));
    run(cx, SaveAsNew);
    cx.simulate_input("Cold Night");
    let at = drawn(cx, "kyubi.panel.theme_editor.", ".apply");
    click(cx, at);
    let now = snap(&ws, cx);
    assert_eq!((now.theme.as_str(), now.own), ("cold-night", true));
    assert_eq!(colour(&ws, Token::Accent, cx), typed("#a0e0ff"));
    assert_eq!(config.read(OWN), "");
    assert!(
        config
            .read("themes/cold-night/theme.jsonc")
            .contains("Cold Night")
    );

    run(cx, PutAside);
    assert_eq!(snap(&ws, cx).theme, "kyubi");
    assert_eq!(config.read("themes/cold-night/theme.jsonc"), "");
    assert!(
        config
            .read("themes/.aside/cold-night/theme.jsonc")
            .contains("Cold Night")
    );
    run(cx, PutAside);
    let said = status(&ws, cx);
    assert_eq!(said.as_deref(), Some("Refused: the theme is not your own"));
}

/// While the user points, a click selects the colour that is drawn there
/// and does nothing else. The editor itself keeps working, and escape ends
/// it.
#[gpui::test]
fn a_click_selects_the_colour_drawn_there(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    run(cx, ShowTab { tab: TabArg::Shape });
    run(cx, PointAt);
    assert!(snap(&ws, cx).pointing);
    press(cx, "escape");
    assert!(!snap(&ws, cx).pointing);

    run(cx, PointAt);
    let search = bounds(cx, "bar-search");
    let at = point(search.left() - px(30.), search.center().y);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
    crate::paint::paint_order(cx).expect("the frame is an overlay");
    let focused = ws.read_with(cx, |ws, _| ws.layout.focused_panel());
    click(cx, at);
    let now = snap(&ws, cx);
    assert!(!now.pointing);
    assert_eq!(now.tab, "colours");
    let selected = now.rows.iter().find(|row| row.selected).expect("a row");
    assert_eq!(selected.name, "background");
    assert_eq!(ws.read_with(cx, |ws, _| ws.layout.focused_panel()), focused);

    run(cx, PointAt);
    let tab = drawn(cx, "kyubi.panel.theme_editor.", ".tab.icons");
    click(cx, tab);
    let now = snap(&ws, cx);
    assert_eq!((now.tab, now.pointing), ("icons", true));

    // Once the editor is hidden it ends, or the next click would be lost.
    let hide = drawn(cx, "kyubi.dock.right.hide.", "");
    click(cx, hide);
    assert!(!snap(&ws, cx).pointing);
}

/// A slider that passes through grey comes back with the hue it had.
#[gpui::test]
fn a_grey_keeps_its_hue(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let slide = |slider, to| Slide {
        to,
        slider: Some(slider),
    };
    run(cx, slide(SliderArg::Hue, 120));
    run(cx, slide(SliderArg::Colourfulness, 40));
    let before = colour(&ws, Token::Accent, cx);
    run(cx, slide(SliderArg::Colourfulness, 0));
    assert_ne!(colour(&ws, Token::Accent, cx), before);
    run(cx, slide(SliderArg::Colourfulness, 40));
    assert_eq!(colour(&ws, Token::Accent, cx), before);
}

/// A picture is chosen in the system's dialog, with the mouse or the keys,
/// drawn at once, and copied into the theme when that is saved. Nothing the
/// editor tells names the folder it was in.
#[gpui::test]
fn a_picture_is_chosen_and_goes_into_the_theme(cx: &mut TestAppContext) {
    const PICTURE: &str = "appearance.window.picture";
    crate::picture::decode_in_process();
    let config = Config::new(&[("default", PROFILE)]);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([20, 40, 60]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a PNG encodes");
    let png = png.into_inner();
    let from = config.put("a person's folder/holiday.png", &png);
    let (ws, cx) = editor(&config, cx);
    run(
        cx,
        ShowTab {
            tab: TabArg::Window,
        },
    );
    let value = |cx: &mut VisualTestContext| {
        let rows = snap(&ws, cx).rows;
        let row = rows.into_iter().find(|row| row.name == PICTURE);
        row.expect("the row is there").value
    };
    let behind =
        |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.tokens.made.has_picture());
    assert_eq!(value(cx), "None");

    // Closing the dialog changes nothing.
    run(cx, select(PICTURE));
    press(cx, "enter");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!((value(cx).as_str(), behind(cx)), ("None", false));

    let button = drawn(cx, "kyubi.panel.theme_editor.", ".choose-picture");
    click(cx, button);
    cx.simulate_path_prompt_response(|_| Some(vec![from.clone()]));
    cx.run_until_parked();
    assert_eq!((value(cx).as_str(), behind(cx)), ("holiday.png", true));
    let all = format!("{:?}", snap(&ws, cx));
    assert!(!all.contains("folder"), "{all}");

    run(cx, Save);
    assert!(config.read(OWN).contains(r#""background.png""#));
    let copy = config.file("themes/nord/images/background.png");
    assert_eq!(std::fs::read(copy).ok(), Some(png));
    assert!(!config.read(OWN).contains("holiday"));
    assert_eq!((value(cx).as_str(), behind(cx)), ("background.png", true));

    let button = drawn(cx, "kyubi.panel.theme_editor.", ".no-picture");
    click(cx, button);
    assert_eq!((value(cx).as_str(), behind(cx)), ("None", false));
    assert_eq!(snap(&ws, cx).unsaved, 1);
}

/// A number that can be left to Kyubi is typed as one, set back to `auto` by
/// that word, and moves from where `auto` stands.
#[gpui::test]
fn a_number_can_be_left_to_kyubi(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let key = "appearance.window.cards_opacity";
    let value = |cx: &mut VisualTestContext| {
        let rows = snap(&ws, cx).rows;
        let row = rows.into_iter().find(|row| row.name == key);
        row.expect("the row").value
    };
    run(cx, set(key, "40"));
    assert_eq!(value(cx), "40");
    run(cx, set(key, "101"));
    assert_eq!(value(cx), "40");
    run(cx, set(key, "auto"));
    assert_eq!(value(cx), "auto");
    run(cx, super::theme_editor::actions::Adjust { by: -10 });
    assert_eq!(value(cx), "90");
}

/// Nothing beside or above a value moves when it is changed or put back,
/// whether by dragging its slider or with the button: a slider that moves
/// under the pointer takes another value (B1571).
#[gpui::test]
fn a_change_moves_no_slider(cx: &mut TestAppContext) {
    const KEY: &str = "appearance.shape.corners";
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let places = |cx: &mut VisualTestContext| -> Vec<(String, Bounds<Pixels>)> {
        let all = cx.update(|window, cx| Pressables::drawn(window, cx));
        let fixed = |id: &str| {
            [".slider.", ".value.", ".save", ".folder", ".tab."]
                .iter()
                .any(|part| id.contains(part))
        };
        let of_it = all.into_iter().filter(|drawn| {
            drawn.id.starts_with("kyubi.panel.theme_editor.") && fixed(drawn.id.as_ref())
        });
        let mut places: Vec<_> = of_it.map(|d| (d.id.to_string(), d.bounds)).collect();
        places.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(places.len() > 8, "{places:?}");
        places
    };
    // The width the editor gives the dock, and the least a dock has.
    for width in [WIDTH, 22] {
        ws.update_in(cx, |ws, window, cx| {
            let by = i64::from(width) - i64::from(ws.layout.dock_size(Region::Right));
            ws.edit(window, cx, |l| l.resize_dock(Region::Right, by));
        });
        cx.run_until_parked();
        for (row, slider) in [(KEY, KEY), ("accent", "lightness")] {
            run(cx, select(row));
            let before = places(cx);
            let at = drawn(
                cx,
                "kyubi.panel.theme_editor.",
                &format!(".slider.{slider}"),
            );
            drag(cx, at, at + point(px(20.), px(0.)));
            assert_eq!(snap(&ws, cx).unsaved, 1, "{row} at {width}");
            assert_eq!(places(cx), before, "{row} changed at {width}");
            let reset = drawn(cx, "kyubi.panel.theme_editor.", &format!(".reset.{row}"));
            click(cx, reset);
            assert_eq!(snap(&ws, cx).unsaved, 0, "{row} at {width}");
            assert_eq!(places(cx), before, "{row} put back at {width}");
        }
    }
}

/// The themes are one row until their list is opened, by the mouse or a key.
/// There one is found by typing or pressed, and the list closes.
#[gpui::test]
fn a_theme_is_chosen_from_a_list(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    let head = drawn(cx, "kyubi.panel.theme_editor.", ".tab.colours");
    let top = bounds(cx, "region-right").top();
    assert!(head.y - top < px(110.), "the head is {} high", head.y - top);

    press(cx, "t");
    assert_eq!(snap(&ws, cx).open, Some("themes"));
    cx.simulate_input("dracu");
    press(cx, "enter");
    let now = snap(&ws, cx);
    assert_eq!((now.theme.as_str(), now.open), ("dracula", None));

    let chooser = drawn(cx, "kyubi.panel.theme_editor.", ".themes");
    click(cx, chooser);
    assert_eq!(snap(&ws, cx).open, Some("themes"));
    let nord = drawn(cx, "kyubi.panel.theme_editor.", ".choice.nord");
    click(cx, nord);
    let now = snap(&ws, cx);
    assert_eq!((now.theme.as_str(), now.open), ("nord", None));

    press(cx, "t");
    press(cx, "escape");
    let now = snap(&ws, cx);
    assert_eq!((now.theme.as_str(), now.open), ("nord", None));
}

/// Every profile has the buttons of all docks beside the window's own, also
/// one that never had anything in them, and each brings in what belongs
/// there and puts it away again (B1572, D1211).
#[gpui::test]
fn every_profile_has_every_docks_button(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE), ("second", "")]);
    let (ws, cx) = editor(&config, cx);
    assert!(ws.read_with(cx, |ws, _| ws.dock_is_drawn(Region::Right)));
    let (stage, cx) = staged(cx, &config, None);
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let second = show(&stage, cx, "second");
    for (name, dock, view) in [
        ("right", Region::Right, ViewKind::ThemeEditor),
        ("bottom", Region::Bottom, ViewKind::Notifications),
    ] {
        let has = second.read_with(cx, |ws, _| ws.layout.root(dock).is_some());
        assert!(!has, "the {name} dock is empty");
        for shown in [true, false, true] {
            let button = drawn(cx, "kyubi.bar.dock.", name);
            click(cx, button);
            second.read_with(cx, |ws, _| {
                assert_eq!(ws.dock_is_drawn(dock), shown, "{name}");
                let panels = ws.layout.panels().into_iter();
                let of_it = panels.filter(|p| ws.panel_kind(*p) == PanelKind::View(view));
                assert_eq!(of_it.count(), 1, "{name}");
            });
        }
    }
}

/// Which theme a part comes from is a change like any other (D1210): drawn
/// at once, in no file until it is saved, taken back by the same button, and
/// then in the chosen theme's own file and in no setting.
#[gpui::test]
fn a_part_taken_from_another_theme_is_saved_in_the_theme(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", PROFILE)]);
    let (ws, cx) = editor(&config, cx);
    run(cx, ShowTab { tab: TabArg::Shape });
    let row = |name: &str, cx: &mut VisualTestContext| {
        let rows = snap(&ws, cx).rows;
        rows.into_iter()
            .find(|row| row.name == name)
            .expect("a row")
    };
    let corners = "appearance.shape.corners";
    let nords = row(corners, cx).value;
    let settings = config.read("profiles/default/settings.jsonc");
    run(cx, set("from", "iron-98"));
    assert_eq!(snap(&ws, cx).unsaved, 1);
    assert!(row("from", cx).changed);
    assert_eq!(row("from", cx).value, "iron-98");
    assert_ne!(row(corners, cx).value, nords);
    assert_eq!(config.read(OWN), "");
    let reset = drawn(cx, "kyubi.panel.theme_editor.", ".reset.from");
    click(cx, reset);
    assert_eq!(snap(&ws, cx).unsaved, 0);
    assert_eq!(row(corners, cx).value, nords);
    // The chosen theme itself is no other theme, and neither is one that is
    // not there.
    run(cx, set("from", "nord"));
    assert_eq!(snap(&ws, cx).unsaved, 0);
    run(cx, set("from", "nowhere"));
    assert!(status(&ws, cx).expect("it is told").contains("no theme"));

    run(cx, set("from", "iron-98"));
    let taken = row(corners, cx).value;
    run(cx, Save);
    let now = snap(&ws, cx);
    assert_eq!(
        (now.unsaved, now.own, now.theme.as_str()),
        (0, true, "nord")
    );
    assert_eq!(
        (row("from", cx).value, row(corners, cx).value),
        ("iron-98".into(), taken)
    );
    let file = config.read(OWN);
    assert!(file.contains(r#""shape": "iron-98""#), "{file}");
    assert_eq!(config.read("profiles/default/settings.jsonc"), settings);
    assert_eq!(config.read("themes/iron-98/theme.jsonc"), "");

    // Back to nobody, which leaves nothing in the file.
    run(cx, set("from", ""));
    assert_eq!(row(corners, cx).value, nords);
    run(cx, Save);
    assert!(!config.read(OWN).contains("iron-98"));
    assert_eq!(row(corners, cx).value, nords);
}

/// What only the user's settings took from another theme until now can be
/// saved without any other change, and is in the new theme and in no setting
/// then (D1210).
#[gpui::test]
fn a_part_that_the_settings_take_goes_into_the_theme(cx: &mut TestAppContext) {
    let config = Config::new(&[(
        "default",
        r#"{ "appearance.colours.mode": "dark", "appearance.colours.theme": "nord", "appearance.from.dark_colours": "dracula" }"#,
    )]);
    let (ws, cx) = editor(&config, cx);
    let before = colour(&ws, Token::Surface, cx);
    let now = snap(&ws, cx);
    assert_eq!((now.unsaved, now.theme.as_str()), (0, "nord"));
    assert_eq!(now.rows[0].value, "dracula");
    assert!(!now.rows[0].changed);
    run(cx, SaveAsNew);
    cx.simulate_input("Night");
    press(cx, "enter");
    let now = snap(&ws, cx);
    assert_eq!((now.theme.as_str(), now.own), ("night", true));
    assert_eq!(now.rows[0].value, "dracula");
    assert_eq!(colour(&ws, Token::Surface, cx), before);
    let file = config.read("themes/night/theme.jsonc");
    assert!(file.contains(r#""dark_colours": "dracula""#), "{file}");
    let settings = config.read("profiles/default/settings.jsonc");
    assert!(!settings.contains("appearance.from"), "{settings}");
    assert!(settings.contains("night"), "{settings}");
}
