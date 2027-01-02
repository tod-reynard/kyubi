// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the interface zoom and of the keys in button tooltips
//! (D170): the keys of every preset change the zoom, from the composer too;
//! a press is kept where the zoom is set (D1311), in the application's
//! settings file where no profile sets one; a zoom something else holds is refused and nothing
//! is written; what the window draws grows with it; and a button's tooltip
//! has the key in force where the button acts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, px};
use gpui_component::Root;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{Keymap, KeymapPreset};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::Workspace;
use super::preset_tests::account_one;
use super::stage_tests::{Config, show, staged};
use crate::accounts::navigator;
use crate::actions;
use crate::settings::SettingsGlobal;

const PRESETS: [KeymapPreset; 3] = [
    KeymapPreset::Kyubi,
    KeymapPreset::Standard,
    KeymapPreset::Vim,
];

/// An empty configuration directory of this test's own, with `user` as the
/// application's settings file.
fn config(name: &str, user: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kyubi-zoom-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), user).expect("the user file");
    dir
}

fn load(dir: &Path) -> Settings {
    Settings::load(Options {
        config: dir.to_owned(),
        machine_policy: Some(dir.join("machine")),
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts()
}

/// A workspace under gpui-component's `Root`, which sets the text size each
/// frame as in the app, with `settings`, `preset`'s keys and one account.
fn workspace(
    cx: &mut TestAppContext,
    preset: impl Into<Keymap>,
    settings: Settings,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, preset);
        cx.set_global(SettingsGlobal(settings));
    });
    let mut made = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = gpui::AppContext::new(cx, |cx| Workspace::new(window, cx));
        made = Some(ws.clone());
        Root::new(ws, window, cx)
    });
    let ws = made.expect("the window made its workspace");
    ws.update(cx, |ws, _| ws.accounts.push(account_one()));
    cx.run_until_parked();
    (ws, cx)
}

fn open_room(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

fn zoom(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> u32 {
    cx.update(|_, cx| ws.read(cx).zoom.get())
}

fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let status = ws.read(cx).status.as_ref();
        status.map_or_else(String::new, |s| s.text().to_string())
    })
}

/// What the default profile's settings file holds, or nothing.
fn profile_file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("profiles/default/settings.jsonc")).unwrap_or_default()
}

fn text_size(cx: &mut VisualTestContext) -> Pixels {
    cx.update(|window, _| window.rem_size())
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// A press changes the zoom of a profile that has its own, and a switch of
/// profile brings that of the other (D145, D1311).
#[gpui::test]
fn each_profile_keeps_its_own_zoom(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{ \"appearance.size.zoom\": 150 }")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    assert_eq!(zoom(&ws, cx), 100);
    let ws = show(&stage, cx, "work");
    assert_eq!(zoom(&ws, cx), 150, "the other profile's zoom");
    cx.simulate_keystrokes("secondary-=");
    assert_eq!(zoom(&ws, cx), 175);
    let written = config.read("profiles/work/settings.jsonc");
    assert!(
        written.contains("\"appearance.size.zoom\": 175"),
        "{written}"
    );
    assert!(
        !config
            .read("profiles/default/settings.jsonc")
            .contains("zoom"),
        "the default's is left"
    );
    let ws = show(&stage, cx, "default");
    assert_eq!(zoom(&ws, cx), 100, "the default profile's again");
}

/// Where no profile sets a zoom, a press in one changes it in all. A
/// profile with its own keeps that until a reset takes it away, and follows
/// the others then (D1311).
#[gpui::test]
fn the_zoom_is_every_profiles_until_one_has_its_own(cx: &mut TestAppContext) {
    let own = "{ \"appearance.size.zoom\": 150 }";
    let config = Config::new(&[("plain", "{}"), ("work", own)]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    cx.simulate_keystrokes("secondary-= secondary-=");
    assert_eq!((zoom(&ws, cx), said(&ws, cx)), (125, "Zoom: 125 %".into()));
    assert!(
        config
            .read("settings.jsonc")
            .contains("\"appearance.size.zoom\": 125")
    );
    let ws = show(&stage, cx, "plain");
    assert_eq!(zoom(&ws, cx), 125, "one that sets none");

    let ws = show(&stage, cx, "work");
    assert_eq!(zoom(&ws, cx), 150, "one that has its own");
    cx.simulate_keystrokes("secondary--");
    assert_eq!(
        (zoom(&ws, cx), said(&ws, cx)),
        (125, "Zoom: 125 %, this profile's own".into())
    );
    cx.simulate_keystrokes("secondary--");
    cx.simulate_keystrokes("secondary-0");
    assert_eq!(
        (zoom(&ws, cx), said(&ws, cx)),
        (125, "Zoom: 125 %".into()),
        "its own is gone"
    );
    assert!(!config.read("profiles/work/settings.jsonc").contains("zoom"));
    cx.simulate_keystrokes("secondary-0");
    assert_eq!((zoom(&ws, cx), said(&ws, cx)), (100, "Zoom: 100 %".into()));
    let ws = show(&stage, cx, "plain");
    assert_eq!(zoom(&ws, cx), 100, "in all of them");
}

/// A zoom that a profile has from the one it extends is changed and taken
/// away there.
#[gpui::test]
fn the_zoom_of_an_extended_profile_is_changed_there(cx: &mut TestAppContext) {
    let config = Config::new(&[
        ("work", "{ \"appearance.size.zoom\": 150 }"),
        ("side", "{ \"extends\": \"work\" }"),
    ]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "side");
    cx.simulate_keystrokes("secondary-=");
    assert_eq!(
        said(&ws, cx),
        "Zoom: 175 %, from a profile this one extends"
    );
    let written = config.read("profiles/work/settings.jsonc");
    assert!(
        written.contains("\"appearance.size.zoom\": 175"),
        "{written}"
    );
    assert!(!config.read("profiles/side/settings.jsonc").contains("zoom"));
    cx.simulate_keystrokes("secondary-0");
    assert_eq!((zoom(&ws, cx), said(&ws, cx)), (100, "Zoom: 100 %".into()));
    assert!(!config.read("profiles/work/settings.jsonc").contains("zoom"));
}

/// The icons are drawn in the thickness of the profile the window shows, and
/// in a new one as soon as it is written (D600).
#[gpui::test]
fn the_icons_take_their_thickness_from_the_profile(cx: &mut TestAppContext) {
    let pin = || crate::assets::icon_path(crate::assets::Icon::Pin);
    let config = Config::new(&[("work", "{ \"appearance.icons.stroke\": 80 }")]);
    let (stage, cx) = staged(cx, &config, None);
    show(&stage, cx, "default");
    assert_eq!(pin(), "kyubi/lucide/pin.svg#100");
    show(&stage, cx, "work");
    assert_eq!(pin(), "kyubi/lucide/pin.svg#80");
    cx.dispatch_action(actions::OpenSettings);
    cx.dispatch_action(crate::settings_editor::Set {
        key: "appearance.icons.stroke".to_owned(),
        value: "160".to_owned(),
    });
    cx.run_until_parked();
    assert_eq!(pin(), "kyubi/lucide/pin.svg#160");
    show(&stage, cx, "default");
    assert_eq!(pin(), "kyubi/lucide/pin.svg#100");
}

#[gpui::test]
fn the_keys_of_every_preset_zoom_and_the_application_keeps_it(cx: &mut TestAppContext) {
    for (i, preset) in PRESETS.into_iter().enumerate() {
        let dir = config(&format!("keys-{i}"), "{ \"appearance.size.zoom\": 90 }");
        let (ws, cx) = workspace(cx, preset, load(&dir));
        assert_eq!(zoom(&ws, cx), 90, "the application's zoom");
        assert_eq!(text_size(cx), px(14.4));
        for (keys, now) in [
            ("secondary-=", 100),
            ("secondary-+", 110),
            ("secondary-=", 125),
            ("secondary--", 110),
        ] {
            cx.simulate_keystrokes(keys);
            assert_eq!(zoom(&ws, cx), now, "{preset:?} {keys}");
            assert_eq!(said(&ws, cx), format!("Zoom: {now} %"));
        }
        assert_eq!(text_size(cx), px(17.6));
        let written = std::fs::read_to_string(dir.join("settings.jsonc"));
        let written = written.expect("the application's file");
        assert!(
            written.contains("\"appearance.size.zoom\": 110"),
            "{written}"
        );
        assert_eq!(profile_file(&dir), "", "no profile has its own");
        // Reading the files afresh gives the zoom back.
        let again = load(&dir);
        cx.update(|_, cx| cx.set_global(SettingsGlobal(again)));
        ws.update_in(cx, Workspace::apply_appearance);
        assert_eq!(zoom(&ws, cx), 110);
        cx.simulate_keystrokes("secondary-0");
        assert_eq!((zoom(&ws, cx), text_size(cx)), (100, px(16.)));
        let _clean = std::fs::remove_dir_all(&dir);
    }
}

#[gpui::test]
fn the_zoom_keys_work_while_writing_a_message(cx: &mut TestAppContext) {
    for (i, preset) in PRESETS.into_iter().enumerate() {
        let dir = config(&format!("composer-{i}"), "{}");
        let (ws, cx) = workspace(cx, preset, load(&dir));
        open_room(&ws, cx);
        cx.dispatch_action(crate::accounts::FocusComposer);
        cx.run_until_parked();
        cx.simulate_input("hi");
        cx.simulate_keystrokes("secondary-+ secondary-+ secondary--");
        assert_eq!(zoom(&ws, cx), 110, "{preset:?}");
        let written = cx.update(|_, cx| {
            let ws = ws.read(cx);
            let p = ws.layout.focused_panel().raw();
            ws.composers.get(&p).map(|c| c.read(cx).value().to_string())
        });
        assert_eq!(written.as_deref(), Some("hi"), "no key typed anything");
        let _clean = std::fs::remove_dir_all(&dir);
    }
}

#[gpui::test]
fn the_zoom_stops_at_its_ends(cx: &mut TestAppContext) {
    let dir = config("ends", "{ \"appearance.size.zoom\": 290 }");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    cx.simulate_keystrokes("secondary-+");
    assert_eq!(said(&ws, cx), "Zoom: 300 %");
    cx.simulate_keystrokes("secondary-+");
    assert_eq!(
        (zoom(&ws, cx), said(&ws, cx)),
        (300, "Zoom: 300 %, the largest".into())
    );
    for _ in 0..12 {
        cx.simulate_keystrokes("secondary--");
    }
    assert_eq!((zoom(&ws, cx), said(&ws, cx)), (50, "Zoom: 50 %".into()));
    cx.simulate_keystrokes("secondary--");
    assert_eq!(
        (zoom(&ws, cx), said(&ws, cx)),
        (50, "Zoom: 50 %, the smallest".into())
    );
    let _clean = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn a_zoom_the_command_line_holds_is_refused_and_not_written(cx: &mut TestAppContext) {
    let dir = config("held", "{}");
    let mut settings = load(&dir);
    settings
        .set_command_line("appearance.size.zoom", serde_json::json!(150))
        .expect("the zoom can be set for one run");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, settings);
    assert_eq!(zoom(&ws, cx), 150);
    cx.simulate_keystrokes("secondary-+");
    assert_eq!(zoom(&ws, cx), 150);
    assert_eq!(
        said(&ws, cx),
        "Refused: the command line holds the zoom at 150 %"
    );
    assert_eq!(profile_file(&dir), "", "nothing is written");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// At twice the zoom, every part measured is twice its size, so nothing is
/// left at a fixed size beside text that grew. An avatar's picture is
/// resized for the bounds it is painted at (D143), so it follows these.
#[gpui::test]
fn what_is_drawn_grows_with_the_zoom(cx: &mut TestAppContext) {
    let dir = config("sizes", "{}");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    open_room(&ws, cx);
    cx.simulate_resize(gpui::size(px(3200.), px(2000.)));
    let (nav, room) = cx.update(|_, cx| {
        let ws = ws.read(cx);
        let nav = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| {
                ws.panel_kind(*p) == super::PanelKind::View(crate::views::ViewKind::Navigator)
            })
            .expect("the navigator is open");
        (nav.raw(), ws.layout.focused_panel().raw())
    });
    let parts: Vec<&'static str> = [
        format!("rail-{nav}-1-avatar"),
        format!("rail-{nav}-1"),
        format!("navtab-{nav}-outside-tile"),
        format!("timeline-header-{room}-avatar"),
        format!("composer-{room}-avatar"),
    ]
    .map(|s| &*s.leak())
    .to_vec();
    cx.run_until_parked();
    let at_100: Vec<_> = parts.iter().map(|part| bounds(cx, part).size).collect();
    for _ in 0..5 {
        cx.simulate_keystrokes("secondary-+");
    }
    assert_eq!(zoom(&ws, cx), 200);
    cx.run_until_parked();
    for (part, before) in parts.iter().zip(at_100) {
        let after = bounds(cx, part).size;
        for (after, before) in [(after.width, before.width), (after.height, before.height)] {
            assert!(
                (after - before * 2.).abs() <= px(1.),
                "{part}: {before} at 100 %, {after} at 200 %"
            );
        }
    }
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A theme mode the command line holds is refused, as a zoom is, rather than
/// written to a file that would not show (D165).
#[gpui::test]
fn a_theme_the_command_line_holds_is_refused_and_not_written(cx: &mut TestAppContext) {
    use actions::appearance::{Mode, SetMode};
    let dir = config("held-theme", "{}");
    let mut settings = load(&dir);
    settings
        .set_command_line("appearance.colours.mode", serde_json::json!("dark"))
        .expect("the mode can be set for one run");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, settings);
    cx.dispatch_action(SetMode { mode: Mode::Light });
    cx.run_until_parked();
    assert_eq!(said(&ws, cx), "Refused: the command line holds the theme");
    assert_eq!(profile_file(&dir), "", "nothing is written");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The open palette stays inside the window and keeps most of its width at
/// the largest zoom, in a small window too.
#[gpui::test]
fn the_palette_fits_the_window_at_the_largest_zoom(cx: &mut TestAppContext) {
    let dir = config("palette", "{ \"appearance.size.zoom\": 300 }");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    for (width, height) in [(1600., 1000.), (800., 500.)] {
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.dispatch_action(actions::palette::Open);
        cx.run_until_parked();
        let palette = bounds(cx, "palette");
        assert!(palette.bottom() <= px(height), "{palette:?}");
        assert!(palette.size.width >= px(width * 0.75), "{palette:?}");
        assert!(palette.right() <= px(width), "{palette:?}");
        cx.dispatch_action(actions::palette::Close);
        cx.run_until_parked();
    }
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The window bar's field keeps room for its words at the largest zoom,
/// where the bar's ends, measured in text units too, would leave it none,
/// and stays centred on the window. The window is as wide as that takes
/// beside those of three docks and the ones kyubi draws on Windows.
#[gpui::test]
fn the_bars_field_keeps_its_room_at_the_largest_zoom(cx: &mut TestAppContext) {
    let dir = config("bar", "{ \"appearance.size.zoom\": 300 }");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    cx.simulate_resize(gpui::size(px(2220.), px(1000.)));
    cx.run_until_parked();
    let field = bounds(cx, "bar-search");
    assert!(field.size.width >= px(630.), "{field:?}");
    assert!((field.center().x - px(1110.)).abs() <= px(1.), "{field:?}");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// In a window with no room to centre it, the field stands between the mark
/// and the buttons and covers neither.
#[gpui::test]
fn the_bars_field_covers_nothing_in_a_narrow_window(cx: &mut TestAppContext) {
    let dir = config("narrow-bar", "{ \"appearance.size.zoom\": 100 }");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    let window = gpui::VisualContext::window_handle(cx);
    cx.simulate_window_decorations_change(
        window,
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        },
    );
    for width in [320., 400., 480., 560., 640., 800., 1200.] {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let field = bounds(cx, "bar-search");
        let first = bounds(cx, "kyubi.bar.privacy");
        let mark = bounds(cx, "bar-mark");
        assert!(field.left() > mark.right(), "{width}: {field:?} {mark:?}");
        assert!(field.right() < first.left(), "{width}: {field:?}");
        assert!(field.size.width >= px(60.), "{width}: {field:?}");
    }
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The window's own buttons keep their shape beside the bar and its icons at
/// every step of the zoom (B123). Kyubi draws them on Windows, and on Linux
/// where it decorates the window itself.
#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn the_windows_own_buttons_keep_their_shape_at_every_zoom(cx: &mut TestAppContext) {
    let dir = config("buttons", "{ \"appearance.size.zoom\": 50 }");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    let window = gpui::VisualContext::window_handle(cx);
    cx.simulate_window_decorations_change(
        window,
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        },
    );
    cx.simulate_resize(gpui::size(px(2400.), px(1000.)));
    let near = |a: Pixels, b: f32| (a - px(b)).abs() <= px(1.);
    let mut seen = Vec::new();
    loop {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let at = zoom(&ws, cx);
        if seen.last() == Some(&at) {
            break;
        }
        seen.push(at);
        let times = f32::from(text_size(cx)) / 16.;
        let bar = bounds(cx, "window-bar");
        assert!(near(bar.size.height, 36. * times), "{at} %: {bar:?}");
        let mut right = bar.right();
        for part in [
            "kyubi.bar.close",
            "kyubi.bar.maximize",
            "kyubi.bar.minimize",
        ] {
            let button = bounds(cx, part);
            assert!(
                near(button.size.width, 34. * times),
                "{at} %, {part}: {button:?}"
            );
            // All but the bar's one-pixel line.
            assert!(
                near(button.size.height, 36. * times - 1.),
                "{at} %, {part}: {button:?}"
            );
            assert!((button.right() - right).abs() <= px(1.), "{at} %, {part}");
            right = button.left();
        }
        let settings = bounds(cx, "kyubi.bar.settings");
        assert!(settings.right() < right, "{at} %: {settings:?}");
        cx.simulate_keystrokes("secondary-+");
    }
    assert_eq!(seen.len(), 13, "every step: {seen:?}");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The close button kyubi draws on Linux quits through `app::Quit`, which
/// saves the layout, and does not take the window away unsaved (B124). The
/// test platform's quit does nothing, so the window stays.
#[cfg(target_os = "linux")]
#[gpui::test]
fn the_close_button_quits_through_the_save(cx: &mut TestAppContext) {
    let dir = config("close", "{}");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    let window = gpui::VisualContext::window_handle(cx);
    cx.simulate_window_decorations_change(
        window,
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        },
    );
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let at = bounds(cx, "kyubi.bar.close").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "the window is not removed");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The start panel keeps to its place where it is too low for what it shows:
/// its mark does not run over the window bar and its buttons (B111).
#[gpui::test]
fn the_start_panel_stays_under_the_window_bar(cx: &mut TestAppContext) {
    let dir = config("start", "{ \"appearance.size.zoom\": 200 }");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    for height in [300., 720., 1600.] {
        cx.simulate_resize(gpui::size(px(1024.), px(height)));
        cx.run_until_parked();
        let (bar, mark) = (bounds(cx, "window-bar"), bounds(cx, "start-mark"));
        assert!(mark.top() >= bar.bottom(), "{height}: {bar:?}, {mark:?}");
        assert_eq!(mark.size.height, px(144.), "{height}");
        if height > 1000. {
            assert!(mark.top() > bar.bottom() + px(100.), "centred: {mark:?}");
        }
    }
    let _clean = std::fs::remove_dir_all(&dir);
}

/// Rests the pointer on `part` until its tooltip opens.
fn rest_on(cx: &mut VisualTestContext, part: &'static str) {
    let at = bounds(cx, part).center();
    cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// [`rest_on`] the pressable element whose ID ends in `end`.
fn rest_on_pressable(cx: &mut VisualTestContext, end: &str) {
    let at = cx.update(|window, cx| {
        crate::a11y::Pressables::drawn(window, cx)
            .into_iter()
            .find(|p| p.id.ends_with(end))
            .map(|p| p.bounds.center())
    });
    let at = at.unwrap_or_else(|| panic!("{end} is drawn"));
    cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// The navigator's tabs that are no space's each name their own key.
#[gpui::test]
fn the_tabs_outside_the_spaces_name_their_own_keys(cx: &mut TestAppContext) {
    let dir = config("tabs", "{}");
    let tabs: [(&str, &dyn gpui::Action); 2] = [
        (".tab.outside", &navigator::ShowOutside),
        (".tab.direct", &navigator::ShowDirect),
    ];
    let mut shown = Vec::new();
    for (tab, action) in tabs {
        let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
        let keys = cx.update(|window, cx| {
            let ws = ws.read(cx);
            let p = ws.layout.focused_panel().raw();
            crate::a11y::shortcut(action, &ws.focus_handles[&p], window, cx)
        });
        let keys = keys.expect("the preset binds the tab");
        rest_on_pressable(cx, tab);
        let cap: &'static str = format!("tip-key-{keys}").leak();
        assert!(cx.debug_bounds(cap).is_some(), "{tab} names {keys}");
        shown.push(keys);
    }
    assert_ne!(shown[0], shown[1]);
    let _clean = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn a_buttons_tooltip_shows_its_key(cx: &mut TestAppContext) {
    let dir = config("tips", "{}");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    let key = |action: &dyn gpui::Action, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let ws = ws.read(cx);
            let p = ws.layout.focused_panel().raw();
            crate::a11y::shortcut(action, &ws.focus_handles[&p], window, cx)
        })
    };
    let toggle = actions::ToggleDock {
        side: actions::Side::Left,
    };
    let keys = key(&toggle, cx).expect("the preset binds the left dock");
    let cap: &'static str = format!("tip-key-{keys}").leak();
    assert!(cx.debug_bounds(cap).is_none(), "no tooltip yet");
    rest_on(cx, "kyubi.bar.dock.left");
    assert!(cx.debug_bounds(cap).is_some(), "the tooltip has {keys}");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A key bound while the button is on screen is the one its tooltip shows.
#[gpui::test]
fn a_tooltip_reads_the_keymap_when_it_opens(cx: &mut TestAppContext) {
    let dir = config("rebound", "{}");
    let (_ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    let toggle = actions::ToggleDock {
        side: actions::Side::Left,
    };
    cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new(
            "ctrl-alt-f9",
            toggle,
            Some("Workspace"),
        )]);
    });
    rest_on(cx, "kyubi.bar.dock.left");
    assert!(cx.debug_bounds("tip-key-ctrl-alt-f9").is_some());
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The settings editor grows with the zoom that is pressed in it, its rows
/// measured again so that none lies over the next, and a setting's reset
/// names its key.
#[gpui::test]
fn the_settings_editor_follows_the_zoom(cx: &mut TestAppContext) {
    use crate::a11y::Pressables;

    let dir = config("editor", "{}");
    // The editor opens on the profile's values, so the zoom is its own.
    let own = dir.join("profiles/default");
    std::fs::create_dir_all(&own).expect("the profile's directory");
    std::fs::write(
        own.join("settings.jsonc"),
        "{ \"appearance.size.zoom\": 100 }",
    )
    .expect("the profile's file");
    let (ws, cx) = workspace(cx, KeymapPreset::Kyubi, load(&dir));
    ws.update(cx, |ws, _| ws.accounts.clear());
    cx.simulate_resize(gpui::size(px(1600.), px(2400.)));
    cx.dispatch_action(actions::OpenSettings);
    cx.dispatch_action(crate::settings_editor::Select {
        key: "appearance.size.zoom".to_owned(),
    });
    cx.run_until_parked();
    let rows = |cx: &mut VisualTestContext| {
        let mut rows: Vec<_> = cx.update(|window, cx| {
            Pressables::drawn(window, cx)
                .into_iter()
                .filter(|p| p.id.contains(".setting.appearance."))
                .filter(|p| p.id.ends_with(".zoom") || p.id.ends_with(".fonts.interface"))
                .map(|p| p.bounds)
                .collect()
        });
        rows.sort_by(|a, b| f32::from(a.top()).total_cmp(&f32::from(b.top())));
        assert_eq!(rows.len(), 2, "both rows are drawn");
        assert!(rows[0].bottom() <= rows[1].top() + px(1.), "{rows:?}");
        rows
    };
    let before = rows(cx);
    for _ in 0..3 {
        cx.simulate_keystrokes("secondary-=");
    }
    assert_eq!(zoom(&ws, cx), 150);
    cx.run_until_parked();
    let after = rows(cx);
    for (a, b) in before.iter().zip(&after) {
        assert!(b.size.height > a.size.height * 1.3, "{a:?} {b:?}");
    }
    rest_on_pressable(cx, ".setting.appearance.size.zoom.reset");
    assert!(cx.debug_bounds("tip-key-delete").is_some());
    let _clean = std::fs::remove_dir_all(&dir);
}
