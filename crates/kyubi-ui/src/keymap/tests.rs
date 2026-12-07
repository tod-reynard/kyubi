// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the default keymap's two presets: every row loads, binding a
//! preset adds exactly its rows, the `standard` preset has no bare-key or
//! `space` binding and has D50's chords.

use gpui::TestAppContext;
use kyubi_settings::groups::KeymapPreset;

use super::{DefaultFailures, bind_preset, defaults};

const PRESETS: [KeymapPreset; 2] = [KeymapPreset::VimLike, KeymapPreset::Standard];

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
