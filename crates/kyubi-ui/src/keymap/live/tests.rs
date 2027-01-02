// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use gpui::{App, BorrowAppContext as _, TestAppContext};
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use kyubi_settings::write::{Edit, Target};

use super::{follow, resolved};
use crate::settings::SettingsGlobal;

/// A settings store of a new directory called after `test`, and the
/// directory.
pub(crate) fn store(test: &str) -> (Settings, PathBuf) {
    let config = std::env::temp_dir().join(format!("kyubi-{test}-{}", std::process::id()));
    let _none = std::fs::remove_dir_all(&config);
    std::fs::create_dir_all(&config).expect("the config directory");
    let settings = Settings::load(Options {
        config: config.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load");
    (settings.with_memory_accounts(), config)
}

/// Chooses `preset`, as written in a file, as the settings view does.
pub(crate) fn choose(preset: &str, cx: &mut App) {
    let edit = Edit {
        target: Target::Application,
        condition: None,
        key: "controls.keyboard.preset".to_owned(),
        op: EditOp::Set(preset.into()),
    };
    let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
    written.expect("written");
}

/// Every binding in force, in order.
fn bound(cx: &App) -> Vec<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap.bindings().map(|b| format!("{b:?}")).collect()
}

/// What a start with `keys` binds.
fn at_start(keys: KeymapPreset, cx: &mut App) -> Vec<String> {
    cx.clear_key_bindings();
    crate::init(cx, crate::notify::Delivery::Withheld, keys.into());
    let modules = crate::features::linked(true, keys).expect("no module clashes");
    crate::features::install(modules, cx);
    bound(cx)
}

/// D565. After each change of the preset the bindings are those of a start
/// with it, in the same order: none is left of the preset before, and the
/// libraries' and the modules' are there.
#[gpui::test]
fn a_changed_preset_binds_what_a_start_binds(cx: &mut TestAppContext) {
    use KeymapPreset::{Kyubi, Standard, Vim};
    let (settings, config) = store("keymap-live");
    let steps = [
        ("standard", Standard),
        ("vim", Vim),
        ("standard", Standard),
        ("kyubi", Kyubi),
        ("vim", Vim),
        ("kyubi", Kyubi),
    ];
    let starts = cx.update(|cx| {
        let starts = [Kyubi, Standard, Vim].map(|preset| at_start(preset, cx));
        assert!(starts[0] != starts[1] && starts[1] != starts[2] && starts[0] != starts[2]);
        assert_eq!(at_start(Kyubi, cx), starts[0]);
        cx.set_global(SettingsGlobal(settings));
        follow(cx);
        assert!(bound(cx) == starts[0], "no change");
        starts
    });
    for (value, preset) in steps {
        cx.update(|cx| choose(value, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(resolved(&cx.global::<SettingsGlobal>().0).preset, preset);
            assert!(bound(cx) == starts[preset as usize], "{value}");
        });
    }
    let _gone = std::fs::remove_dir_all(&config);
}
