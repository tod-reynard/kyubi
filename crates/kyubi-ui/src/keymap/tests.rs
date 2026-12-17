// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the default keymap's three presets: every row loads, binding a
//! preset adds exactly its rows, the `standard` preset has no bare-key or
//! `space` binding and has D50's chords, and each preset's rows are free
//! of duplicates in the startup check.

use gpui::{Action as _, TestAppContext};
use kyubi_feature_api::FeatureModule;
use kyubi_feature_api::registry::Modules;
use kyubi_settings::groups::KeymapPreset;

use super::{DefaultFailures, bind_preset, defaults, texts};
use crate::accounts;

const PRESETS: [KeymapPreset; 3] = [
    KeymapPreset::Kyubi,
    KeymapPreset::VimLike,
    KeymapPreset::Standard,
];

/// Every row of each preset loads, and binding a preset adds exactly its
/// rows to the keymap: nothing is bound beside the table.
#[gpui::test]
fn every_row_of_each_preset_loads(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for preset in PRESETS {
            cx.clear_key_bindings();
            bind_preset(cx, preset);
            let failures: Vec<String> = cx
                .global::<DefaultFailures>()
                .0
                .iter()
                .map(|(name, e)| format!("{name}: {e}"))
                .collect();
            assert_eq!(failures, Vec::<String>::new(), "{preset:?}");
            assert_eq!(
                cx.key_bindings().borrow().bindings().len(),
                defaults(preset).len(),
                "{preset:?}"
            );
        }
    });
}

/// No binding of the `standard` preset starts with a bare printable key
/// or `space`, as GPUI parses it: a key that types a character, with no
/// `ctrl`, `alt`, `cmd` or `fn` (shift types one too).
#[gpui::test]
fn the_standard_preset_has_no_bare_key_or_space_binding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        bind_preset(cx, KeymapPreset::Standard);
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let bare: Vec<String> = keymap
            .bindings()
            .filter_map(|binding| {
                let first = binding.keystrokes().first()?.inner();
                let m = &first.modifiers;
                let chord = m.control || m.alt || m.platform || m.function;
                let types = first.key == "space" || first.key.chars().count() == 1;
                (!chord && types).then(|| first.key.clone())
            })
            .collect();
        assert_eq!(bare, Vec::<String>::new());
    });
}

/// The `standard` preset has D50's chords, with their actions, and the
/// vim-like preset has none of them.
#[test]
fn the_standard_preset_has_the_chords_of_d50() {
    let chords = [
        ("secondary-shift-h", "workspace::FocusDock"),
        ("secondary-shift-l", "workspace::FocusDock"),
        ("secondary-shift-j", "workspace::FocusDock"),
        ("secondary-shift-e", "workspace::OpenNavigator"),
        ("secondary-shift-o", "workspace::OpenLayout"),
        ("secondary-,", "workspace::OpenSettings"),
    ];
    let rows = |preset: KeymapPreset| -> Vec<(&'static str, &'static str)> {
        defaults(preset)
            .iter()
            .filter(|d| d.context == "Workspace")
            .map(|d| (d.keystrokes, d.action.name()))
            .collect()
    };
    let standard = rows(KeymapPreset::Standard);
    let vim = rows(KeymapPreset::VimLike);
    for chord in chords {
        assert!(standard.contains(&chord), "{chord:?}");
        assert!(!vim.contains(&chord), "{chord:?}");
    }
}

/// The `kyubi` preset has D101's chords, with their actions. Closing a panel
/// is bound in text too, under the input as well as beside it, and no
/// binding starts with `ctrl-w`, which would make that chord wait for a
/// second key.
#[test]
fn the_kyubi_preset_has_the_chords_of_d101() {
    let rows = defaults(KeymapPreset::Kyubi);
    let has = |keys: &str, action: &str| {
        rows.iter()
            .any(|d| d.keystrokes == keys && d.action.name() == action)
    };
    for (keys, action) in [
        ("secondary-shift-p", "palette::Open"),
        ("f4", "workspace::ToggleDock"),
        ("ctrl-b", "workspace::ToggleDock"),
        ("secondary-,", "workspace::OpenSettings"),
        ("secondary-w", "tab_group::Close"),
        ("secondary-shift-t", "workspace::ReopenClosed"),
        ("secondary-\\", "tab_group::SplitRight"),
        ("secondary-|", "tab_group::SplitDown"),
        ("secondary-1", "workspace::FocusGroup"),
        ("ctrl-tab", "tab_group::NextTab"),
        ("ctrl-h", "tab_group::FocusLeft"),
        ("ctrl-shift-l", "tab_group::MovePanel"),
        ("alt-shift-l", "tab_group::MoveGroup"),
        ("alt-left", "workspace::JumpBack"),
        ("alt-right", "workspace::JumpForward"),
        ("shift-p", "panel::KeepOpen"),
        ("shift-enter", "navigator::OpenTab"),
        ("enter", "timeline::Reply"),
        ("r", "timeline::PickReaction"),
        ("y", "timeline::CopyText"),
    ] {
        assert!(has(keys, action), "{keys}: {action}");
    }
    let sequences: Vec<&str> = rows
        .iter()
        .map(|d| d.keystrokes)
        .filter(|k| k.starts_with("ctrl-w"))
        .collect();
    assert_eq!(sequences, Vec::<&str>::new());
    let close: Vec<&str> = rows
        .iter()
        .filter(|d| d.keystrokes == "secondary-w")
        .map(|d| d.context)
        .collect();
    assert!(close.iter().any(|c| c.contains("> Input")), "{close:?}");
}

/// The keys that act on the selected message at once are bound in the
/// timeline, and not where text is typed, in the member list beside it, nor
/// while a question or a dialog waits.
#[test]
fn the_message_keys_rest_while_something_waits() {
    let rows: Vec<_> = defaults(KeymapPreset::Kyubi)
        .into_iter()
        .filter(|d| {
            let name = d.action.name();
            name == accounts::React::name_for_type()
                || name == accounts::ToggleNthReaction::name_for_type()
                || name == accounts::PickReaction::name_for_type()
                || (name == accounts::Reply::name_for_type() && d.keystrokes == "enter")
        })
        .collect();
    assert_eq!(rows.len(), 3 + 9 + 2 + 1);
    let bound = |context: &str, panel: &[&str]| {
        let stack: Vec<_> = panel
            .iter()
            .map(|c| gpui::KeyContext::parse(c).expect("a context"))
            .collect();
        gpui::KeyBindingContextPredicate::parse(context)
            .expect("a predicate")
            .eval(&stack)
    };
    for row in rows {
        assert!(
            bound(row.context, &["Workspace", "Timeline"]),
            "{}",
            row.keystrokes
        );
        for panel in [
            &["Workspace", "Timeline", "Composer", "Input"][..],
            &["Workspace", "Timeline", "MembersSidebar"],
            &["Workspace", "Timeline confirming"],
            &["Workspace", "Timeline send_confirming"],
            &["Workspace", "Timeline link_asking"],
            &["Workspace", "Timeline dialog_open"],
            &["Workspace", "ThreadPanel"],
        ] {
            assert!(!bound(row.context, panel), "{}: {panel:?}", row.keystrokes);
        }
    }
}

/// Each preset's rows, with the composer's own slash commands, pass the
/// startup duplicate check alone as a debug build, which refuses on any
/// duplicate (RG-6): the core's own registrations never clash with one
/// another.
#[test]
fn each_presets_defaults_pass_the_startup_check() {
    for preset in PRESETS {
        let core = crate::features::core_defaults(preset);
        assert_eq!(core.bindings, texts(preset));
        let none: [&'static dyn FeatureModule; 0] = [];
        if let Err(refused) = Modules::freeze(none).check(&core, true) {
            panic!("{preset:?}: {refused}");
        }
    }
}
