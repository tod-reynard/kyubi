// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what a theme shapes beside its colours (D1223): tabs, the
//! marks of what is chosen and of the focus, the navigator, the header in the
//! window's bar, and the window's own buttons. What is drawn where comes from
//! `kyubi_core::window_chrome`, whose cases `tests/core` has.

use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};
use kyubi_core::layout::{NodeView, Region};
use kyubi_core::settings::DEFAULT_PROFILE;
use kyubi_core::system_looks::Desktop;
use kyubi_core::window_chrome::Stands;

use super::Workspace;
use super::drag_tests::{press, rooms, run, two_and_one};
use super::stage_tests::Config;
use super::tab_row_tests::set;
use crate::a11y::Pressables;
use crate::actions;
use crate::os_window::pretend_desktop;
use crate::settings::SettingsGlobal;
use crate::theme::Wanted;
use crate::theme::draft::Draft;

/// Has `text` as the profile's settings and draws the window by them.
fn with(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        set(cx, text);
        ws.read_settings_again(window, cx);
    });
    cx.run_until_parked();
}

/// Where the control of accessibility ID `id` was drawn.
fn control(cx: &mut VisualTestContext, id: &str) -> Option<Bounds<Pixels>> {
    cx.update(|window, cx| {
        let mut all = Pressables::drawn(window, cx).into_iter();
        all.find(|d| d.id == id).map(|d| d.bounds)
    })
}

/// The number of the first panel of the centre, and its tab group's name.
fn first(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> (u64, String) {
    workspace.read_with(cx, |ws, _| {
        let group = ws.layout.reading_order(Region::Centre)[0];
        let Some(NodeView::TabGroup { panels, .. }) = ws.layout.node(group) else {
            panic!("a tab group");
        };
        (panels[0].raw(), super::node_name(group))
    })
}

/// The theme "System" shapes the window on each desktop as the theme of that
/// system does, and another way than Kyubi's (D1224).
#[gpui::test]
fn the_system_theme_has_the_desktops_own_shape(cx: &mut TestAppContext) {
    for (desktop, id) in [
        (Desktop::Windows, "fluent"),
        (Desktop::MacOs, "macos"),
        (Desktop::Gnome, "adwaita"),
        (Desktop::Kde, "breeze"),
        (Desktop::Linux, "adwaita"),
    ] {
        pretend_desktop(desktop);
        let [system, own, kyubis] = ["system", id, "kyubi"].map(|theme| {
            let config = Config::new(&[]);
            let text = format!(r#"{{ "appearance.colours.theme": "{theme}" }}"#);
            config.write("settings.jsonc", &text);
            let settings = config.load();
            cx.update(|cx| {
                cx.set_global(SettingsGlobal(settings));
                let (wanted, faults) = Wanted::with_theme(DEFAULT_PROFILE, &Draft::default(), cx);
                assert_eq!(faults, []);
                let Wanted { shape, window, .. } = wanted;
                (shape, window, wanted.fonts, wanted.icons, wanted.panels)
            })
        });
        assert_eq!(system, own, "{id}");
        assert_ne!(system, kyubis, "{id}");
    }
}

/// A tab closes at the end asked for, in every look, and by default where
/// that look has it.
#[gpui::test]
fn a_tab_closes_where_its_look_has_it(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let (p, _) = first(&workspace, cx);
    let at_left = |cx: &mut VisualTestContext| {
        let close = control(cx, &format!("kyubi.tab.{p}.close")).expect("it closes");
        let tab = control(cx, &format!("kyubi.tab.{p}")).expect("a tab");
        close.center().x < tab.center().x
    };
    for (style, own) in [
        ("kyubi", false),
        ("fluent", false),
        ("macos", true),
        ("adwaita", false),
        ("breeze", false),
    ] {
        for (side, left) in [("auto", own), ("left", true), ("right", false)] {
            let text = format!(
                r#"{{ "appearance.shape.tab_style": "{style}",
                    "appearance.shape.tab_close_side": "{side}" }}"#
            );
            with(&workspace, cx, &text);
            assert_eq!(at_left(cx), left, "{style}, {side}");
        }
    }
}

/// `tab-only` shades the bar of the groups without the focus and nothing
/// else, and is a frame in high contrast.
#[gpui::test]
fn a_paler_bar_marks_the_others(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let groups: Vec<String> = workspace.read_with(cx, |ws, _| {
        let all = ws.layout.reading_order(Region::Centre).into_iter();
        all.map(super::node_name).collect()
    });
    let focus = workspace.read_with(cx, |ws, _| super::node_name(ws.layout.focus()));
    let veils = |cx: &mut VisualTestContext, what: &'static str| {
        let all = groups.iter().filter(|g| {
            let name: &'static str = Box::leak(format!("group-{g}-{what}").into_boxed_str());
            cx.debug_bounds(name).is_some()
        });
        all.cloned().collect::<Vec<_>>()
    };
    let others: Vec<String> = groups.iter().filter(|g| **g != focus).cloned().collect();
    assert_eq!(others.len(), 1);
    with(
        &workspace,
        cx,
        r#"{ "interface.panels.focus_mark": "tab-only" }"#,
    );
    assert_eq!(veils(cx, "bar-veil"), others);
    assert_eq!(veils(cx, "veil"), Vec::<String>::new());
    assert!(!workspace.read_with(cx, |ws, _| ws.can_frame()));
    with(
        &workspace,
        cx,
        r#"{ "interface.panels.focus_mark": "tab-only", "appearance.colours.contrast": "high" }"#,
    );
    assert_eq!(veils(cx, "bar-veil"), Vec::<String>::new());
    assert!(workspace.read_with(cx, |ws, _| ws.can_frame()));
    with(
        &workspace,
        cx,
        r#"{ "interface.panels.focus_mark": "dim" }"#,
    );
    assert_eq!(veils(cx, "veil"), others);
    assert_eq!(veils(cx, "bar-veil"), Vec::<String>::new());
}

/// The header of a room stands in the window's bar where it is alone in a
/// window with room for it, and comes back to its panel otherwise.
#[gpui::test]
fn a_lone_rooms_header_stands_in_the_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    press(cx, "enter");
    let merged = |cx: &mut VisualTestContext| {
        let drawn = cx.debug_bounds("bar-header").is_some();
        let held = workspace.read_with(cx, |ws, _| ws.merged.is_some());
        assert_eq!(drawn, held);
        drawn
    };
    assert!(!merged(cx), "by default each panel has its own");
    let wanted = r#"{ "appearance.window.header_merge": "unified" }"#;
    with(&workspace, cx, wanted);
    assert!(merged(cx));
    let bar = cx.debug_bounds("window-bar").expect("the bar");
    let header = cx.debug_bounds("bar-header").expect("the header");
    assert!(bar.contains(&header.center()));

    cx.simulate_resize(size(px(700.), px(900.)));
    cx.run_until_parked();
    assert!(!merged(cx), "a narrow bar has no room for it");
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.run_until_parked();
    assert!(merged(cx));
    run(cx, actions::OpenNavigator);
    press(cx, "j shift-enter");
    assert!(!merged(cx), "two tabs");
}

/// The navigator stands as it is asked to, and nothing else does.
#[gpui::test]
fn the_navigator_stands_as_asked(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    press(cx, "enter");
    for (style, want) in [
        ("panel", Stands::Panel),
        ("embedded", Stands::Embedded),
        ("floating", Stands::Floating),
    ] {
        for gaps in [0, 8] {
            let text = format!(
                r#"{{ "appearance.shape.navigator_style": "{style}",
                    "appearance.shape.gaps": {gaps} }}"#
            );
            with(&workspace, cx, &text);
            workspace.read_with(cx, |ws, _| {
                let navigator = ws.layout.reading_order(Region::Left)[0];
                let centre = ws.layout.reading_order(Region::Centre)[0];
                assert!(ws.group_stands(navigator) == want, "{style}");
                assert!(ws.group_stands(centre) == Stands::Panel);
                let apart = match want {
                    Stands::Panel => gaps > 0,
                    Stands::Embedded => false,
                    Stands::Floating => true,
                };
                assert_eq!(ws.stands_apart(navigator), apart, "{style}, {gaps}");
                // On the window itself no line of the panels' colour is left
                // where its frame would be.
                if want == Stands::Embedded {
                    let Some(NodeView::TabGroup { panels, .. }) = ws.layout.node(navigator) else {
                        panic!("a group");
                    };
                    let frame = ws.group_frame(navigator, panels.first().copied());
                    assert_eq!(frame, ws.tokens.background, "{gaps}");
                }
            });
        }
    }
}

/// What is chosen in the navigator has a bar only where that is asked for,
/// and it stands in its row.
#[gpui::test]
fn a_chosen_row_is_marked_as_asked(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "enter");
    for style in ["fill", "pill", "outline", "bar"] {
        let text = format!(r#"{{ "appearance.shape.selection_style": "{style}" }}"#);
        with(&workspace, cx, &text);
        let bar = cx.debug_bounds("chosen-bar");
        assert_eq!(bar.is_some(), style == "bar", "{style}");
        if let Some(bar) = bar {
            let navigator = cx.debug_bounds("region-left").expect("it is drawn");
            assert!(navigator.contains(&bar.center()));
            assert!(bar.size.height < px(40.), "in its row: {bar:?}");
        }
    }
}

/// A field with the keys has its second outline, white in a light look and
/// inside the first, where that is asked for, and no other field has one.
#[gpui::test]
fn a_field_has_two_outlines_where_asked(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenNavigator);
    // By a key: after a press of the mouse a field has no outline at all.
    press(cx, "/");
    let second = |cx: &mut VisualTestContext| {
        let (quads, _, _) = crate::paint::redraw(cx);
        // GPUI keeps an outline in several parts, each with its bounds.
        let mut white = Vec::new();
        for quad in &quads {
            let line = quad.border_widths.top.0 > 0. && quad.border_color == gpui::white();
            if line && !white.contains(&quad.bounds) {
                white.push(quad.bounds);
            }
        }
        white.len()
    };
    let light = r#""appearance.colours.mode": "light""#;
    with(&workspace, cx, &format!("{{ {light} }}"));
    let usual = second(cx);
    let asked = format!(r#"{{ {light}, "appearance.shape.focus_line_double": true }}"#);
    with(&workspace, cx, &asked);
    assert_eq!(second(cx), usual + 1);
}

#[cfg(target_os = "linux")]
mod buttons {
    //! The window's own buttons, which only Linux lets a test frame.

    use gpui::{Decorations, Tiling};

    use super::*;

    const IDS: [&str; 3] = [
        "kyubi.bar.close",
        "kyubi.bar.minimize",
        "kyubi.bar.maximize",
    ];

    fn framed(cx: &mut VisualTestContext, own: bool) {
        let window = gpui::VisualContext::window_handle(cx);
        let decorations = if own {
            Decorations::Client {
                tiling: Tiling::tiled(),
            }
        } else {
            Decorations::Server
        };
        cx.simulate_window_decorations_change(window, decorations);
    }

    /// In each look they stand at the end asked for, whole in the bar, one
    /// beside the other, the one that closes the window in its corner.
    #[gpui::test]
    fn they_stand_where_asked_in_every_look(cx: &mut TestAppContext) {
        let (workspace, cx) = rooms(cx);
        cx.simulate_resize(size(px(1400.), px(900.)));
        framed(cx, true);
        for style in ["theme", "system", "fluent", "macos", "adwaita", "breeze"] {
            for place in ["system", "left", "right", "none"] {
                let text = format!(
                    r#"{{ "appearance.window.controls_style": "{style}",
                        "appearance.window.controls_placement": "{place}" }}"#
                );
                with(&workspace, cx, &text);
                let drawn = IDS.map(|id| control(cx, id));
                let [Some(close), Some(minimize), Some(maximize)] = drawn else {
                    assert!(drawn.iter().all(Option::is_none), "{style}, {place}");
                    assert_eq!(place, "none", "{style}");
                    continue;
                };
                assert_ne!(place, "none", "{style}");
                let bar = cx.debug_bounds("window-bar").expect("the bar");
                for button in [close, minimize, maximize] {
                    assert_eq!(button.top(), px(0.), "{style}, {place}");
                    assert!(button.bottom() <= bar.bottom());
                }
                if place == "left" {
                    assert_eq!(close.left(), px(0.), "{style}");
                    assert_eq!(close.right(), minimize.left(), "{style}");
                    assert_eq!(minimize.right(), maximize.left(), "{style}");
                } else {
                    assert_eq!(close.right(), px(1400.), "{style}, {place}");
                    assert_eq!(maximize.right(), close.left(), "{style}, {place}");
                    assert_eq!(minimize.right(), maximize.left(), "{style}, {place}");
                }
            }
        }
    }

    /// Under a title bar of the system's Kyubi's own has none, whatever is
    /// asked for.
    #[gpui::test]
    fn a_framed_window_has_none_of_its_own(cx: &mut TestAppContext) {
        let (workspace, cx) = rooms(cx);
        framed(cx, false);
        for place in ["system", "left", "right"] {
            let text = format!(r#"{{ "appearance.window.controls_placement": "{place}" }}"#);
            with(&workspace, cx, &text);
            assert!(IDS.iter().all(|id| control(cx, id).is_none()), "{place}");
        }
    }
}
