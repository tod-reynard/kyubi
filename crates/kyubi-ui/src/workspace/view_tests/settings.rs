// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings editor in a window (D150): each setting can be reached and
//! seen, the search narrows them, and each widget writes through the same
//! actions from the keyboard and by a press.

use std::path::{Path, PathBuf};

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px, size,
};
use kyubi_core::app_link::{AppLink, parse, setting_link};
use kyubi_core::layout::PanelId;
use kyubi_settings::groups::{Keymap, KeymapPreset, LinkBrowser};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::link_panel::Browsers;
use super::workspace_in;
use crate::a11y::Pressables;
use crate::actions;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{Select, SelectSection, Set, SetTarget, TargetArg};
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
    preset: impl Into<Keymap>,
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
    folded: Vec<&'static str>,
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
                folded,
                ..
            }) => Shown {
                editing,
                choosing,
                message,
                rows,
                total,
                folded,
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
/// settings past the panel's edge could not be reached). One pass only, as
/// [`the_list_of_sections_follows_the_wheel`].
#[test]
fn every_setting_is_scrolled_into_view() {
    let mut app = TestAppContext::single();
    let (workspace, dir, cx) = editor(&mut app, Keymap::vim(KeymapPreset::Standard));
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
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let first = shown(&workspace, cx).rows[0].section;
    keys(cx, "}");
    let now = shown(&workspace, cx);
    let second = now.row(now.selected()).section;
    assert_ne!(second, first);
    keys(cx, "{");
    let now = shown(&workspace, cx);
    assert_eq!(now.row(now.selected()).section, first);
    // One near the top, which stays in the window as sections are added.
    click(cx, ".section.general.links");
    let now = shown(&workspace, cx);
    let key = now.selected();
    assert_eq!(now.row(key).section, "general.links");
    assert!(in_view(cx, key));
    // The heading alone stands between the scope tabs and the row.
    let row = drawn(cx, ".setting.general.links.open_with").expect("the row is drawn");
    let tab = drawn(cx, ".target.profile").expect("the tab is drawn");
    assert!(row.top() - tab.bottom() < px(60.), "{row:?} {tab:?}");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The sections listed, in their order.
fn sections(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    let mut all: Vec<_> = shown(workspace, cx)
        .rows
        .iter()
        .map(|r| r.section)
        .collect();
    all.dedup();
    all
}

/// The section the list of sections marks.
fn marked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> &'static str {
    let marked = workspace.read_with(cx, |ws, _| {
        ws.editors[&ws.layout.focused_panel().raw()].marked()
    });
    marked.expect("a section is marked")
}

/// Turns the wheel over the settings: up the list for a positive `by`.
fn wheel(cx: &mut VisualTestContext, by: f32) {
    let position = over_the_rows(cx);
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

/// A page that is no list of messages scrolls as far by a notch as a room
/// does (D1310).
#[gpui::test]
fn a_notch_scrolls_the_settings_as_far_as_a_room(cx: &mut TestAppContext) {
    let (_workspace, dir, cx) = editor(cx, KeymapPreset::Standard);
    let row = |cx: &mut VisualTestContext| {
        drawn(cx, ".setting.controls.mouse.fast_scroll").expect("the row is drawn")
    };
    click(cx, ".section.controls.mouse");
    let before = row(cx);
    let position = over_the_rows(cx);
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 3.)),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
    let way = row(cx).top() - before.top();
    assert!((way - px(100.)).abs() < px(1.), "{way}");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A place over the settings, right of the list of sections.
fn over_the_rows(cx: &mut VisualTestContext) -> Point<Pixels> {
    let window = cx.update(|window, _| window.viewport_size());
    point(window.width - px(60.), window.height - px(120.))
}

/// The entry of `section` is drawn whole in the list of sections.
fn entry_in_view(cx: &mut VisualTestContext, section: &str) -> bool {
    let window = cx.update(|window, _| window.viewport_size());
    let (Some(entry), Some(tab)) = (
        drawn(cx, &format!(".section.{section}")),
        drawn(cx, ".target.profile"),
    ) else {
        return false;
    };
    entry.top() >= tab.bottom() - px(1.) && entry.bottom() <= window.height
}

/// D661: the wheel alone marks each section in its turn, down to the last
/// ones, which are too short to reach the top, and back. The marked entry
/// stays in view, and the selected setting stays selected.
///
/// Not a `gpui::test`, which CI repeats under 50 seeds: the walk through
/// the whole page grows with every setting, and no order of tasks changes
/// what it sees.
#[test]
fn the_list_of_sections_follows_the_wheel() {
    let mut app = TestAppContext::single();
    let (workspace, dir, cx) = editor(&mut app, KeymapPreset::Standard);
    let all = sections(&workspace, cx);
    let selected = shown(&workspace, cx).selected();
    let mut there = vec![marked(&workspace, cx)];
    let turn = |by: f32, until: &str, cx: &mut VisualTestContext| {
        let mut seen = vec![marked(&workspace, cx)];
        for _ in 0..1000 {
            if seen.last() == Some(&until) {
                break;
            }
            wheel(cx, by);
            let now = marked(&workspace, cx);
            if seen.last() != Some(&now) {
                assert!(entry_in_view(cx, now), "{now}");
                seen.push(now);
            }
        }
        seen
    };
    let (first, last) = (all[0], all[all.len() - 1]);
    // Less than the shortest section is high, so that none is passed over;
    // each turn draws the whole view, so not much less either.
    let step = 80.;
    there.extend(turn(-step, last, cx));
    there.dedup();
    assert_eq!(there, all, "down");
    let back = turn(step, first, cx);
    assert!(back.iter().eq(all.iter().rev()), "up: {back:?}");
    assert_eq!(shown(&workspace, cx).selected(), selected);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// D661: a section gone to is the one marked, at once and from then on,
/// also one of the last, which does not reach the top. The wheel then takes
/// the mark along, and a step by key goes on from the marked section, while
/// a step among the settings goes back to the selected one.
#[gpui::test]
fn a_section_gone_to_is_marked_until_a_scroll(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let all = sections(&workspace, cx);
    for section in all.iter().rev() {
        cx.dispatch_action(SelectSection {
            section: (*section).to_owned(),
        });
        assert_eq!(marked(&workspace, cx), *section, "in the first frame");
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            assert_eq!(marked(&workspace, cx), *section);
        }
        assert!(entry_in_view(cx, section), "{section}");
    }
    // By a press on the last but one, from the end of the list.
    let last = all.len() - 1;
    wheel(cx, -100_000.);
    assert_eq!(marked(&workspace, cx), all[last]);
    click(cx, &format!(".section.{}", all[last - 1]));
    assert_eq!(marked(&workspace, cx), all[last - 1]);

    // From the top again, away from the selected setting.
    keys(cx, "g g");
    assert_eq!(marked(&workspace, cx), all[0]);
    while marked(&workspace, cx) != all[4] {
        wheel(cx, -40.);
    }
    assert_eq!(
        shown(&workspace, cx).selected(),
        shown(&workspace, cx).rows[0].key
    );
    keys(cx, "}");
    assert_eq!(marked(&workspace, cx), all[5]);
    wheel(cx, -100_000.);
    assert_eq!(marked(&workspace, cx), all[last]);
    keys(cx, "j");
    let now = shown(&workspace, cx);
    let section = now.row(now.selected()).section;
    assert_eq!(marked(&workspace, cx), section, "the selected setting's");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The areas folded in the list of sections.
fn folded(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    shown(workspace, cx).folded
}

/// D1192: a press on an area's heading folds it in the list of sections, and
/// hides none of its settings. The mark goes to the heading, and back to the
/// section when the area opens again.
#[gpui::test]
fn an_area_folds_by_a_press_on_its_heading(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Standard);
    let all = shown(&workspace, cx).rows.len();
    assert!(drawn(cx, ".section.general.links").is_some());
    click(cx, ".area.general");
    assert_eq!(folded(&workspace, cx), ["general"]);
    assert!(drawn(cx, ".section.general.links").is_none());
    assert!(drawn(cx, ".area.general").is_some());
    assert!(drawn(cx, ".section.accounts.names").is_some());
    assert!(in_view(cx, "general.start.profile"));
    assert_eq!(shown(&workspace, cx).rows.len(), all);
    click(cx, ".area.general");
    assert_eq!(folded(&workspace, cx), [""; 0]);
    assert!(drawn(cx, ".section.general.links").is_some());
    let _removed = std::fs::remove_dir_all(&dir);
}

/// D1192 by key: `z` folds the area of the marked section, `shift-z` all of
/// them or none. A step to a section in a folded area goes there all the
/// same, a search shows what it finds, and the folds outlast it.
#[gpui::test]
fn areas_fold_by_key_and_a_search_shows_their_sections(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    keys(cx, "z");
    assert_eq!(folded(&workspace, cx), ["general"]);
    keys(cx, "}");
    assert_eq!(marked(&workspace, cx), "general.start");
    assert!(drawn(cx, ".section.general.start").is_none());
    keys(cx, "z");
    assert_eq!(folded(&workspace, cx), [""; 0]);

    keys(cx, "shift-z");
    let every: Vec<&str> = kyubi_settings::areas::AREAS
        .iter()
        .filter(|a| !a.sections.is_empty())
        .map(|a| a.name)
        .collect();
    assert_eq!(folded(&workspace, cx), every);
    assert!(drawn(cx, ".section.privacy.activity").is_none());

    keys(cx, "/");
    cx.simulate_input("typing");
    cx.run_until_parked();
    assert!(drawn(cx, ".section.privacy.activity").is_some());
    keys(cx, "enter z");
    assert_eq!(folded(&workspace, cx), every, "nothing folds in a search");
    assert!(
        shown(&workspace, cx)
            .message
            .is_some_and(|(_, error)| error)
    );
    keys(cx, "escape");
    assert!(drawn(cx, ".section.privacy.activity").is_none());
    keys(cx, "shift-z");
    assert_eq!(folded(&workspace, cx), [""; 0]);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// D661: the scroll bar takes the mark along too, although it goes further
/// in one move than the rows that were drawn. Where all settings found fit,
/// the selected one's section stays marked under the wheel.
#[gpui::test]
fn the_list_of_sections_follows_the_scroll_bar(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Standard);
    let all = sections(&workspace, cx);
    let last = all[all.len() - 1];
    let row = shown(&workspace, cx).selected();
    let row = drawn(cx, &format!(".setting.{row}")).expect("the row is drawn");
    let bottom = cx.update(|window, _| window.viewport_size().height);
    let edge = row.right() - px(6.);
    let (top, end) = (
        // The bar's handle starts beside the headings above the row.
        point(edge, row.top() - px(70.)),
        point(edge, bottom - px(40.)),
    );
    let drag = |cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>| {
        let none = Modifiers::default();
        cx.simulate_mouse_move(from, None, none);
        cx.simulate_mouse_down(from, MouseButton::Left, none);
        cx.simulate_mouse_move(from + (to - from) * 0.5, MouseButton::Left, none);
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.simulate_mouse_up(to, MouseButton::Left, none);
        cx.run_until_parked();
    };
    let below = end + point(px(0.), px(200.));
    drag(cx, top, below);
    let there = marked(&workspace, cx);
    let at = all.iter().position(|s| *s == there).expect("a section");
    assert!(at > all.len() / 2, "{there}");
    // A drag keeps the length the list had at its start, with a guess for
    // each row not drawn yet, so the end may take more than one.
    for _ in 0..4 {
        drag(cx, end, below);
    }
    assert_eq!(marked(&workspace, cx), last);
    drag(cx, end, top - point(px(0.), px(200.)));
    assert_eq!(marked(&workspace, cx), all[0]);

    keys(cx, "ctrl-f");
    cx.simulate_input("typing");
    cx.run_until_parked();
    let found = shown(&workspace, cx);
    let section = found.row(found.selected()).section;
    wheel(cx, -50.);
    assert_eq!(marked(&workspace, cx), section);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// `/` goes to the search field, typing narrows the settings, `enter` goes
/// to them, and `escape` shows them all with the found one still selected.
#[gpui::test]
fn the_search_narrows_and_escape_clears_it(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    keys(cx, "/");
    // Keys that mean something among the rows are text here.
    cx.simulate_input("typing");
    cx.run_until_parked();
    let found = shown(&workspace, cx);
    assert!(found.rows.len() < found.total);
    assert_eq!(found.selected(), "privacy.activity.typing_notices");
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
    select(cx, "privacy.activity.typing_notices");
    keys(cx, "escape");
    let all = shown(&workspace, cx);
    assert_eq!(all.rows.len(), all.total);
    assert_eq!(all.selected(), "privacy.activity.typing_notices");
    assert!(in_view(cx, "privacy.activity.typing_notices"));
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
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let key = "messages.timeline.show_membership_events";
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

/// Where the last frame drew `key`'s row.
fn row_at(cx: &mut VisualTestContext, key: &str) -> Bounds<Pixels> {
    drawn(cx, &format!(".setting.{key}")).unwrap_or_else(|| panic!("{key} is drawn"))
}

/// Scrolls by the wheel until `key`'s row, selected or not, lies at about
/// `at`, a share of the way down the rows.
fn wheel_to(cx: &mut VisualTestContext, key: &str, at: f32) -> Bounds<Pixels> {
    let window = cx.update(|window, _| window.viewport_size());
    let head = drawn(cx, ".target.profile")
        .expect("the tab is drawn")
        .bottom();
    let row = row_at(cx, key);
    let goal = head + (window.height - head - row.size.height) * at;
    wheel(cx, f32::from(goal - row.top()));
    let row = row_at(cx, key);
    assert!((row.top() - goal).abs() < px(2.), "{row:?} {goal:?}");
    row
}

/// B715: a setting in view stays where it is when it is changed, whatever
/// its widget, by a press, from the keyboard and by a reset. Its row then
/// says where the value is set, so its height is another, and in a narrow
/// window what the editor says takes a line above the rows.
#[gpui::test]
fn a_changed_setting_stays_where_it_is(cx: &mut TestAppContext) {
    stays(cx, 1100.);
}

#[gpui::test]
fn a_changed_setting_stays_where_it_is_in_a_narrow_window(cx: &mut TestAppContext) {
    stays(cx, 620.);
}

fn stays(cx: &mut TestAppContext, width: f32) {
    let (workspace, dir, cx) = editor(cx, Keymap::vim(KeymapPreset::Standard));
    cx.simulate_resize(size(px(width), px(700.)));
    cx.run_until_parked();
    let still = |cx: &mut VisualTestContext, key: &str, was: Bounds<Pixels>, what: &str| {
        for frame in 0..3 {
            let now = row_at(cx, key).top();
            assert!(
                (now - was.top()).abs() < px(1.),
                "{key} after {what}, frame {frame}: {now:?}, not {:?}",
                was.top()
            );
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
    };
    for (key, press) in [
        ("messages.timeline.show_membership_events", ".value"),
        ("writing.composer.send_key", ".value"),
        ("notifications.quiet.whole_days", ".value.sunday"),
        ("writing.images.jpeg_quality", ".value"),
    ] {
        let part = format!(".setting.{key}{press}");
        for at in [0.3, 0.7] {
            select(cx, key);
            let was = wheel_to(cx, key, at);
            // Another setting is the selected one, out of view, so that the
            // press selects this one too.
            let far = shown(&workspace, cx).rows[0].key;
            let editor = panel(&workspace, cx);
            workspace.update(cx, |ws, cx| {
                let state = ws.editors.get_mut(&editor.raw()).expect("an editor");
                state.selected = Some(far);
                cx.notify();
            });
            cx.run_until_parked();
            still(cx, key, was, "nothing");
            click(cx, &part);
            assert_eq!(shown(&workspace, cx).selected(), key);
            still(cx, key, was, "a press");
            match shown(&workspace, cx).row(key).widget {
                "choice" => keys(cx, "j enter"),
                "number" => {
                    keys(cx, "secondary-a");
                    cx.simulate_input("61");
                    keys(cx, "enter");
                }
                _ => {}
            }
            assert!(shown(&workspace, cx).row(key).here.is_some(), "{key}");
            still(cx, key, was, "a change");
            keys(cx, "x");
            assert_eq!(shown(&workspace, cx).row(key).here, None, "{key}");
            still(cx, key, was, "a reset");
        }
    }
    let key = "messages.timeline.show_membership_events";
    select(cx, key);
    let was = wheel_to(cx, key, 0.5);
    keys(cx, "enter");
    assert!(shown(&workspace, cx).row(key).here.is_some());
    still(cx, key, was, "enter");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// B715: a changed setting that the edge cuts off comes into view whole and
/// no further, at its new height.
#[gpui::test]
fn a_changed_setting_at_the_edge_comes_into_view(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, Keymap::vim(KeymapPreset::Standard));
    let key = "messages.timeline.show_membership_events";
    select(cx, key);
    let whole = wheel_to(cx, key, 0.7).size.height;
    while row_at(cx, key).size.height > whole * 0.7 {
        wheel(cx, 5.);
    }
    // What the edge cuts off isn't drawn, so this is where the edge is.
    let edge = row_at(cx, key).bottom();
    click(cx, &format!(".setting.{key}.value"));
    assert!(shown(&workspace, cx).row(key).here.is_some());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let now = row_at(cx, key);
    assert!(now.size.height > whole, "with where it is set: {now:?}");
    assert!((now.bottom() - edge).abs() < px(1.5), "{now:?} {edge:?}");
    assert!(in_view(cx, key), "{now:?}");
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The list of an enum's values opens with the current one selected, takes
/// the row's keys while it is open, and writes the one chosen, by key or by
/// press; a press outside it or `escape` leaves the setting alone.
#[gpui::test]
fn a_drop_down_list_chooses_a_value(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let key = "writing.composer.send_key";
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

/// A list of more values than fit a glance, such as the system's fonts, has
/// a field: what is typed leaves those that fit, the arrows still choose, and
/// the press of one still sets it (D888).
#[gpui::test]
fn a_long_list_is_searched_by_typing(cx: &mut TestAppContext) {
    let names: Vec<String> = (10..40).map(|n| format!("Example {n}")).collect();
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.push("Other Serif");
    crate::theme::fonts::pretend_installed(&names);
    let (workspace, dir, cx) = editor(cx, Keymap::vim(KeymapPreset::Standard));
    let key = "appearance.fonts.interface";
    select(cx, key);
    keys(cx, "enter");
    let choosing = |cx: &mut VisualTestContext| shown(&workspace, cx).choosing;
    assert_eq!(choosing(cx).as_deref(), Some("Source Sans 3"));
    // Letters that are keys of the rows are typed here.
    keys(cx, "e x a m p l e space 2");
    assert_eq!(choosing(cx).as_deref(), Some("Example 20"));
    keys(cx, "down");
    assert_eq!(choosing(cx).as_deref(), Some("Example 21"));
    assert!(drawn(cx, ".choice.Other Serif").is_none());
    crate::paint::paint_order(cx).expect("the list is over the rows");
    keys(cx, "enter");
    let chosen = shown(&workspace, cx);
    assert_eq!(chosen.choosing, None);
    assert_eq!(chosen.row(key).here.as_deref(), Some("\"Example 21\""));
    assert_eq!(&*crate::theme::fonts::interface(), "Example 21");
    // The keys are the rows' again.
    keys(cx, "j");
    assert_ne!(shown(&workspace, cx).selected(), key);

    click(cx, &format!(".setting.{key}.value"));
    keys(cx, "n o n e");
    assert_eq!(choosing(cx), None);
    keys(cx, "enter");
    assert_eq!(shown(&workspace, cx).row(key).here, chosen.row(key).here);
    keys(cx, "escape");
    click(cx, &format!(".setting.{key}.value"));
    keys(cx, "s e r i f");
    click(cx, ".choice.Other Serif");
    let chosen = shown(&workspace, cx);
    assert_eq!(chosen.row(key).here.as_deref(), Some("\"Other Serif\""));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A set has a button for each of its values, which a press puts in or
/// takes out; `enter` types the set as words.
#[gpui::test]
fn a_sets_values_are_pressed_or_typed(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let key = "notifications.quiet.whole_days";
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

/// A map of choices has a line for each entry, whose choice a press sets
/// and whose own button sets it back; `enter` types the map (D1032).
#[gpui::test]
fn a_maps_entries_are_pressed_or_typed(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, Keymap::vim(KeymapPreset::Standard));
    let key = "messages.timeline.event_visibility";
    select(cx, key);
    assert_eq!(shown(&workspace, cx).row(key).widget, "table");
    let here = |cx: &mut VisualTestContext| shown(&workspace, cx).row(key).here.clone();
    let clear = format!(".{key}.clear.m.room.topic");
    assert!(drawn(cx, &clear).is_none(), "nothing to set back");
    click(cx, &format!(".{key}.value.m.room.topic.shown"));
    assert_eq!(here(cx).as_deref(), Some(r#"{"m.room.topic":"shown"}"#));
    click(cx, &format!(".{key}.value.m.room.name.hidden"));
    let both = here(cx).expect("two entries");
    assert!(both.contains(r#""m.room.name":"hidden""#), "{both}");
    assert!(both.contains(r#""m.room.topic":"shown""#), "{both}");
    click(cx, &clear);
    assert_eq!(here(cx).as_deref(), Some(r#"{"m.room.name":"hidden"}"#));
    click(cx, &format!(".{key}.clear.m.room.name"));
    assert_eq!(here(cx), None, "the last one gone, so is the map");

    keys(cx, "enter");
    assert!(shown(&workspace, cx).editing);
    cx.simulate_input("org.example.door = hidden");
    keys(cx, "enter");
    assert_eq!(
        here(cx).as_deref(),
        Some(r#"{"org.example.door":"hidden"}"#)
    );
    // The type somebody typed has a line of its own, the last one, and a
    // press there leaves it where it is.
    let last = format!(".{key}.value.org.example.door.shown");
    for _ in 0..20 {
        if drawn(cx, &last).is_none() {
            wheel(cx, -60.);
        }
    }
    let at = drawn(cx, &last);
    click(cx, &last);
    assert_eq!(drawn(cx, &last), at);
    assert_eq!(here(cx).as_deref(), Some(r#"{"org.example.door":"shown"}"#));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// A number is typed in a field in its row: text that does not fit is
/// refused there and stays to be corrected, and the field has the keys
/// again when its panel does.
#[gpui::test]
fn a_field_keeps_a_refused_value(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let key = "writing.images.jpeg_quality";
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
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Vim);
    let key = "advanced.logs.filter";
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
    assert!(drawn(cx, ".section.general.links").is_some());
    cx.simulate_resize(size(px(560.), px(640.)));
    cx.run_until_parked();
    assert!(drawn(cx, ".section.general.links").is_none());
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

/// The search is emptied by the button in its field, and by the one where no
/// setting matches (D200).
#[gpui::test]
fn the_search_is_emptied_by_mouse(cx: &mut TestAppContext) {
    let (workspace, _dir, cx) = editor(cx, KeymapPreset::Kyubi);
    let all = shown(&workspace, cx).rows.len();
    super::super::mouse_alone_tests::empties(cx, "settings", ".search", true);
    assert_eq!(shown(&workspace, cx).rows.len(), all);
}

/// "Do not disturb" is turned on and off again from the menu of Kyubi as a
/// whole (D810).
#[gpui::test]
fn do_not_disturb_is_switched_by_mouse(cx: &mut TestAppContext) {
    use super::super::mouse_alone_tests::choose;
    use super::super::notifier::do_not_disturb;

    let (_workspace, _dir, cx) = editor(cx, KeymapPreset::Kyubi);
    for on in [true, false] {
        choose(cx, "quiet");
        assert_eq!(cx.update(|_, cx| do_not_disturb(cx)), on);
    }
}

/// The browsers that open links have a line each (D900): whether it is
/// offered, its private window and its place are written by a press, and one
/// that is not on this computer can be removed. `general.links.open_with` offers
/// them by name.
#[gpui::test]
fn the_browsers_for_links_are_a_list(cx: &mut TestAppContext) {
    let (workspace, _dir, cx) = editor(cx, KeymapPreset::Kyubi);
    let _browsers = Browsers::found(cx, true);
    select(cx, "general.links.browsers");
    cx.update(|window, cx| {
        window.refresh();
        cx.refresh_windows();
    });
    cx.run_until_parked();
    let has = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| -> Vec<String> {
        let value = shown(workspace, cx)
            .row("general.links.browsers")
            .value
            .clone();
        let list: Vec<LinkBrowser> = serde_json::from_str(&value).expect("the list");
        let line = |one: LinkBrowser| {
            let private = if one.private { " private" } else { "" };
            let show = if one.show { "" } else { " hidden" };
            one.browser + show + private
        };
        list.into_iter().map(line).collect()
    };
    assert_eq!(has(&workspace, cx), <[String; 0]>::default());
    click(cx, ".browser.1.show");
    assert_eq!(has(&workspace, cx), ["fox", "wolf hidden"]);
    click(cx, ".browser.0.private");
    assert_eq!(has(&workspace, cx), ["fox private", "wolf hidden"]);
    assert!(
        drawn(cx, ".browser.2.private").is_none(),
        "Tor Browser is always private"
    );
    click(cx, ".browser.2.up");
    assert_eq!(has(&workspace, cx), ["fox private", "tor", "wolf hidden"]);
    assert!(drawn(cx, ".browser.2.down").is_none(), "it is the last");
    assert!(drawn(cx, ".browser.0.remove").is_none(), "it is installed");

    let gone = r#"[{ "browser": "gone", "show": true, "private": false }, { "browser": "tor", "show": true, "private": false }]"#;
    cx.dispatch_action(Set {
        key: "general.links.browsers".to_owned(),
        value: gone.to_owned(),
    });
    cx.run_until_parked();
    // The list of settings takes the row's new height in the next frame.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, ".browser.0.remove");
    assert_eq!(has(&workspace, cx), ["tor"]);

    cx.dispatch_action(Set {
        key: "general.links.open_with".to_owned(),
        value: "wolf".to_owned(),
    });
    cx.run_until_parked();
    assert_eq!(
        shown(&workspace, cx).row("general.links.open_with").value,
        "\"wolf\""
    );
}

/// D710: `shift-y` and the button beside a setting's title copy a link that
/// names the setting alone, whatever its value; the button's own setting is
/// the one copied. Every setting has such a link.
#[gpui::test]
fn a_link_to_each_setting_can_be_copied(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::VimLike);
    let copied = |cx: &mut VisualTestContext| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default()
    };
    select(cx, "writing.composer.send_key");
    keys(cx, "shift-y");
    assert_eq!(copied(cx), "kyubi://settings/writing.composer.send_key");
    let said = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert_eq!(said.as_deref(), Some("Link copied"));
    // The setting below the selected one, which is drawn with it.
    let now = shown(&workspace, cx);
    let at = now.rows.iter().position(|r| r.selected).expect("a row");
    let other = now.rows[at + 1].key;
    click(cx, &format!(".setting.{other}.link"));
    assert_eq!(copied(cx), format!("kyubi://settings/{other}"));
    assert_eq!(shown(&workspace, cx).selected(), other);
    for row in shown(&workspace, cx).rows {
        let link = setting_link(row.key).unwrap_or_else(|| panic!("{} has no link", row.key));
        let read = match parse(&link) {
            Some(AppLink::Setting { key }) => key.as_str().to_owned(),
            _ => String::new(),
        };
        assert_eq!(read, row.key);
    }
    let _removed = std::fs::remove_dir_all(&dir);
}

/// Without a setting to name, nothing is copied and the reason is said.
#[gpui::test]
fn no_link_is_copied_where_no_setting_is_listed(cx: &mut TestAppContext) {
    let (workspace, dir, cx) = editor(cx, KeymapPreset::Standard);
    cx.dispatch_action(crate::settings_editor::FocusSearch);
    cx.simulate_input("no such setting");
    cx.run_until_parked();
    cx.dispatch_action(crate::settings_editor::CopyLink);
    cx.run_until_parked();
    assert!(cx.read_from_clipboard().is_none());
    let said = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert_eq!(said.as_deref(), Some("Refused: select a setting first"));
    let _removed = std::fs::remove_dir_all(&dir);
}
