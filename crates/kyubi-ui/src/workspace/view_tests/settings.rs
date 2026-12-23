// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings editor in a window (D150): each setting can be reached and
//! seen, the search narrows them, and each widget writes through the same
//! actions from the keyboard and by a press.

use std::path::{Path, PathBuf};

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use kyubi_core::layout::PanelId;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::workspace_in;
use crate::a11y::Pressables;
use crate::actions;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{Select, Set, SetTarget, TargetArg};
use crate::snapshot::{ModelSnap, SettingRowSnap};
use crate::workspace::Workspace;

fn load(dir: &Path) -> Settings {
    Settings::load(Options {
        config: dir.to_owned(),
        machine_policy: None,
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

/// The window's settings editor over an empty configuration, with the
/// configuration's directory.
fn editor(
    cx: &mut TestAppContext,
    preset: KeymapPreset,
) -> (Entity<Workspace>, PathBuf, &mut VisualTestContext) {
    let name = std::thread::current().name().map(str::to_owned);
    let name = name.unwrap_or_default().replace(':', "-");
    let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    let settings = load(&dir);
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, cx) = workspace_in(cx, Vec::new(), preset);
    cx.simulate_resize(size(px(1100.), px(700.)));
    cx.dispatch_action(actions::OpenSettings);
    cx.run_until_parked();
    (workspace, dir, cx)
}

/// What the focused editor reports.
struct Shown {
    editing: bool,
    choosing: Option<String>,
    message: Option<(String, bool)>,
    rows: Vec<SettingRowSnap>,
    total: usize,
}

impl Shown {
    fn selected(&self) -> &'static str {
        self.rows.iter().find(|r| r.selected).map_or("", |r| r.key)
    }

    fn row(&self, key: &str) -> &SettingRowSnap {
        self.rows.iter().find(|r| r.key == key).expect("a row")
    }
}

fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Shown {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Settings {
                editing,
                choosing,
                message,
                rows,
                total,
                ..
            }) => Shown {
                editing,
                choosing,
                message,
                rows,
                total,
            },
            _ => panic!("the focused panel is no settings editor"),
        }
    })
}

fn panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Where the last frame drew the pressable element whose ID ends in `end`.
fn drawn(cx: &mut VisualTestContext, end: &str) -> Option<Bounds<Pixels>> {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .into_iter()
            .find(|p| p.id.ends_with(end))
            .map(|p| p.bounds)
    })
}

fn click(cx: &mut VisualTestContext, end: &str) {
    let bounds = drawn(cx, end).unwrap_or_else(|| panic!("{end} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn select(cx: &mut VisualTestContext, key: &str) {
    cx.dispatch_action(Select {
        key: key.to_owned(),
    });
    cx.run_until_parked();
}

/// What the file `name` holds.
fn file(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_default()
}

/// The whole row is inside the window, under the editor's header.
fn in_view(cx: &mut VisualTestContext, key: &str) -> bool {
    let window = cx.update(|window, _| window.viewport_size());
    let (Some(row), Some(tab)) = (
        drawn(cx, &format!(".setting.{key}")),
        drawn(cx, ".target.profile"),
    ) else {
        return false;
    };
    row.top() >= tab.bottom() - px(1.) && row.bottom() <= window.height
}

/// Every setting can be selected with `j`, and is then drawn whole inside
/// the panel; `k` from the end does the same on the way back (B100: the
/// settings past the panel's edge could not be reached).
#[gpui::test]
fn every_setting_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let all: Vec<&str> = shown(&workspace, cx).rows.iter().map(|r| r.key).collect();
    assert!(all.len() > 50, "the registry is linked: {}", all.len());
    assert_eq!(shown(&workspace, cx).total, all.len());
    for (i, key) in all.iter().enumerate() {
        if i > 0 {
            keys(cx, "j");
        }
        assert_eq!(shown(&workspace, cx).selected(), *key);
        assert!(in_view(cx, key), "{key} going down");
    }
    keys(cx, "g g");
    assert!(in_view(cx, all[0]), "g g");
    keys(cx, "shift-g");
    let last = all[all.len() - 1];
    assert_eq!(shown(&workspace, cx).selected(), last);
    assert!(in_view(cx, last), "shift-g");
    for key in all.iter().rev().skip(1) {
        keys(cx, "k");
        assert!(in_view(cx, key), "{key} going up");
    }
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `}` and `{` go from section to section, and a press on a section's name
/// goes to its first setting.
#[gpui::test]
fn sections_are_reached_by_key_and_by_press(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let first = shown(&workspace, cx).rows[0].section;
    keys(cx, "}");
    let now = shown(&workspace, cx);
    let second = now.row(now.selected()).section;
    assert_ne!(second, first);
    keys(cx, "{");
    let now = shown(&workspace, cx);
    assert_eq!(now.row(now.selected()).section, first);
    click(cx, ".section.composer");
    let now = shown(&workspace, cx);
    let key = now.selected();
    assert_eq!(now.row(key).section, "composer");
    assert!(in_view(cx, key));
    // The heading alone stands between the scope tabs and the row.
    let row = drawn(cx, ".setting.composer.confirm_send").expect("the row is drawn");
    let tab = drawn(cx, ".target.profile").expect("the tab is drawn");
    assert!(row.top() - tab.bottom() < px(60.), "{row:?} {tab:?}");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `/` goes to the search field, typing narrows the settings, `enter` goes
/// to them, and `escape` shows them all with the found one still selected.
#[gpui::test]
fn the_search_narrows_and_escape_clears_it(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    keys(cx, "/");
    // Keys that mean something among the rows are text here.
    cx.simulate_input("typing");
    cx.run_until_parked();
    let found = shown(&workspace, cx);
    assert!(found.rows.len() < found.total);
    assert_eq!(found.selected(), "privacy.typing.send");
    let searching = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| {
            ws.frame_keys
                .settings_searching(ws.layout.focused_panel().raw())
        })
    };
    assert!(searching(cx), "the field is drawn as holding the focus");
    keys(cx, "enter j");
    assert!(!searching(cx));
    let found = shown(&workspace, cx);
    assert!(found.rows.len() < found.total, "enter keeps the search");
    select(cx, "privacy.typing.send");
    keys(cx, "escape");
    let all = shown(&workspace, cx);
    assert_eq!(all.rows.len(), all.total);
    assert_eq!(all.selected(), "privacy.typing.send");
    assert!(in_view(cx, "privacy.typing.send"));
    keys(cx, "/");
    cx.simulate_input("no such setting");
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx).rows.len(), 0);
    // Nothing to act on, and nothing that breaks.
    keys(cx, "enter e x j escape");
    assert_eq!(shown(&workspace, cx).rows.len(), all.total);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A checkbox is switched by `enter` and by a press, in the profile's file,
/// and `x` puts it back.
#[gpui::test]
fn a_checkbox_switches_its_setting(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let key = "timeline.show_membership_events";
    select(cx, key);
    let before = shown(&workspace, cx).row(key).value.clone();
    let flipped = if before == "true" { "false" } else { "true" };
    assert_eq!(shown(&workspace, cx).row(key).widget, "toggle");
    keys(cx, "enter");
    let row = shown(&workspace, cx);
    // Until the setting may be set on a profile (D145) it is one for all.
    let holder = row.row(key).set_in.clone().expect("a scope");
    let path = match holder.as_str() {
        "application" => "settings.jsonc",
        _ => "profiles/default/settings.jsonc",
    };
    assert_eq!(row.row(key).here.as_deref(), Some(flipped));
    assert!(file(&dir, path).contains(key), "{path}");
    click(cx, &format!(".setting.{key}.value"));
    assert_eq!(
        shown(&workspace, cx).row(key).here.as_deref(),
        Some(&*before)
    );
    keys(cx, "x");
    let row = shown(&workspace, cx);
    assert_eq!(row.row(key).here, None);
    assert_eq!(row.message.map(|m| m.1), Some(false));
    assert!(!file(&dir, path).contains(key));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The list of an enum's values opens with the current one selected, takes
/// the row's keys while it is open, and writes the one chosen, by key or by
/// press; a press outside it or `escape` leaves the setting alone.
#[gpui::test]
fn a_drop_down_list_chooses_a_value(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let key = "composer.send_key";
    select(cx, key);
    assert_eq!(shown(&workspace, cx).row(key).widget, "choice");
    keys(cx, "enter");
    let open = shown(&workspace, cx).choosing.expect("the list is open");
    assert_eq!(format!("\"{open}\""), shown(&workspace, cx).row(key).value);
    crate::paint::paint_order(cx).expect("the list is over the rows");
    keys(cx, "j");
    let other = shown(&workspace, cx).choosing.expect("still open");
    assert_ne!(other, open);
    assert_eq!(shown(&workspace, cx).selected(), key);
    keys(cx, "escape");
    let left = shown(&workspace, cx);
    assert_eq!(
        (left.choosing.as_deref(), &left.row(key).here),
        (None, &None)
    );
    keys(cx, "enter j enter");
    let chosen = shown(&workspace, cx);
    assert_eq!(chosen.choosing, None);
    assert_eq!(chosen.row(key).here, Some(format!("\"{other}\"")));

    let value = format!(".setting.{key}.value");
    click(cx, &value);
    assert_eq!(shown(&workspace, cx).choosing, Some(other.clone()));
    click(cx, &format!(".choice.{open}"));
    let chosen = shown(&workspace, cx);
    assert_eq!(chosen.choosing, None);
    assert_eq!(chosen.row(key).here, Some(format!("\"{open}\"")));
    // The press that closes the list goes no further.
    click(cx, &value);
    click(cx, &value);
    let closed = shown(&workspace, cx);
    assert_eq!((closed.choosing.as_deref(), closed.selected()), (None, key));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A set has a button for each of its values, which a press puts in or
/// takes out; `enter` types the set as words.
#[gpui::test]
fn a_sets_values_are_pressed_or_typed(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let key = "notifications.quiet_whole_days";
    select(cx, key);
    assert_eq!(shown(&workspace, cx).row(key).widget, "set");
    let here = |cx: &mut VisualTestContext| shown(&workspace, cx).row(key).here.clone();
    click(cx, &format!(".{key}.value.sunday"));
    click(cx, &format!(".{key}.value.saturday"));
    assert_eq!(here(cx).as_deref(), Some(r#"["saturday","sunday"]"#));
    click(cx, &format!(".{key}.value.sunday"));
    assert_eq!(here(cx).as_deref(), Some(r#"["saturday"]"#));
    click(cx, &format!(".{key}.value.saturday"));
    assert_eq!(here(cx).as_deref(), Some("[]"), "the last one off");
    keys(cx, "enter");
    assert!(shown(&workspace, cx).editing);
    cx.simulate_input("friday, monday");
    keys(cx, "enter");
    assert_eq!(here(cx).as_deref(), Some(r#"["friday","monday"]"#));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A number is typed in a field in its row: text that does not fit is
/// refused there and stays to be corrected, and the field has the keys
/// again when its panel does.
#[gpui::test]
fn a_field_keeps_a_refused_value(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let key = "privacy.attachments.jpeg_quality";
    select(cx, key);
    assert_eq!(shown(&workspace, cx).row(key).widget, "number");
    keys(cx, "enter");
    assert!(shown(&workspace, cx).editing);
    cx.simulate_input("lots");
    keys(cx, "enter");
    let refused = shown(&workspace, cx);
    assert!(refused.editing);
    assert!(refused.message.as_ref().is_some_and(|(_, error)| *error));
    assert_eq!(refused.row(key).here, None);

    // Another panel and back.
    let own = panel(&workspace, cx);
    cx.dispatch_action(actions::OpenNavigator);
    cx.run_until_parked();
    assert_ne!(panel(&workspace, cx), own);
    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(own.raw(), window, cx);
    });
    cx.run_until_parked();
    keys(cx, "secondary-a");
    cx.simulate_input("60");
    keys(cx, "enter");
    let saved = shown(&workspace, cx);
    assert!(!saved.editing);
    assert_eq!(saved.row(key).here.as_deref(), Some("60"));
    // The rows have the keys again.
    keys(cx, "j");
    assert_ne!(shown(&workspace, cx).selected(), key);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A setting that only all profiles share is set from the profile's tab,
/// in the shared file, and is never refused (D145).
#[gpui::test]
fn a_shared_setting_is_set_from_the_profiles_tab(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let key = "log.filter";
    assert_eq!(
        shown(&workspace, cx).row(key).set_in.as_deref(),
        Some("application")
    );
    cx.dispatch_action(Set {
        key: key.to_owned(),
        value: "debug".to_owned(),
    });
    cx.run_until_parked();
    let saved = shown(&workspace, cx);
    assert_eq!(
        saved.message,
        Some(("Saved Log filter for all profiles".to_owned(), false))
    );
    assert_eq!(saved.selected(), key);
    assert!(file(&dir, "settings.jsonc").contains("debug"));
    cx.dispatch_action(SetTarget {
        scope: TargetArg::Application,
        account: None,
    });
    cx.run_until_parked();
    keys(cx, "x");
    assert_eq!(shown(&workspace, cx).row(key).here, None);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The window bar's button opens the settings, as its key does, and a
/// panel too narrow for the list of sections leaves it out.
#[gpui::test]
fn the_window_bars_button_opens_the_settings(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Standard);
    let own = panel(&workspace, cx);
    keys(cx, "down");
    cx.dispatch_action(actions::OpenNavigator);
    cx.run_until_parked();
    assert_ne!(panel(&workspace, cx), own);
    cx.dispatch_action(actions::Close);
    cx.run_until_parked();
    click(cx, "kyubi.bar.settings");
    let _open = shown(&workspace, cx);
    assert!(drawn(cx, ".section.composer").is_some());
    cx.simulate_resize(size(px(560.), px(500.)));
    cx.run_until_parked();
    assert!(drawn(cx, ".section.composer").is_none());
    let key = shown(&workspace, cx).selected();
    assert!(in_view(cx, key));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A window that opens on settings that could not all be read says so in its
/// status line (D147), beside what the screen-capture setting had to say.
#[gpui::test]
fn a_window_says_that_settings_could_not_be_read(cx: &mut TestAppContext) {
    for (text, lost) in [("{", true), ("{}", false)] {
        let dir = std::env::temp_dir().join(format!("kyubi-ui-unread-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the config directory");
        std::fs::write(dir.join("settings.jsonc"), text).expect("the settings file");
        let settings = load(&dir);
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let (ws, cx) = workspace_in(cx, Vec::new(), KeymapPreset::Kyubi);
        let said = cx.update(|_, cx| ws.read(cx).notice.clone());
        let said = said.as_deref().unwrap_or_default();
        assert_eq!(said.contains("kyubi config check"), lost, "{said}");
    }
}
