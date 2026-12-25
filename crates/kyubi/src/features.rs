// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The build tier of the feature-module gate
//! ([features-and-mscs.md, Build tier](../../../docs/features-and-mscs.md#build-tier)),
//! and the startup duplicate check
//! ([The `FeatureModule` trait](../../../docs/features-and-mscs.md#the-featuremodule-trait)).
//!
//! Each module is an optional dependency behind a Cargo feature
//! `feature-<name>`, and is named below under the matching `#[cfg]`, so
//! the linker keeps its `inventory` registration. Each module's task adds
//! its line here, its optional dependency and its feature in `Cargo.toml`,
//! and the feature to the default set when it is planned for the release.

use kyubi_feature_api::registry::Modules;
use kyubi_matrix::log_events;
use kyubi_settings::groups::Keymap;

/// Every linked module, frozen into the registries and checked for
/// duplicates by `kyubi-core` (`check_registry` and `outcome`, RG-1 to
/// RG-8), with the answer carried out: the registries as they are; in a
/// release build, exactly the registrations the core keeps (the first of
/// each key), with a diagnostic
/// for each one dropped; or a refusal to start, whose reason names every
/// clash. The core's own slash commands and the default bindings of
/// `keys` go to the check first, so a module that registers one of them
/// again is the one reported. `debug_build` is whether debug assertions
/// are on.
pub(crate) fn modules(debug_build: bool, keys: Keymap) -> Result<Modules, String> {
    let modules = Modules::collect();
    // Each module's gate and flag agree with the rules (RG-9, RG-10), or
    // kyubi does not start.
    modules
        .check_declarations()
        .map_err(|undeclared| undeclared.to_string())?;
    let checked = modules
        .check(&kyubi_ui::features::core_defaults(keys), debug_build)
        .map_err(|refused| refused.to_string())?;
    for duplicate in &checked.duplicates {
        // The names are ones kyubi's modules declare, never a Matrix
        // identifier.
        tracing::warn!(
            name: log_events::FEATURES_DUPLICATE,
            dropped = %duplicate.dropped,
            kept = %duplicate.kept,
        );
    }
    Ok(checked.modules)
}

// The bots module (features-and-mscs.md, Commands of bots).
#[cfg(feature = "feature-bots")]
use kyubi_feature_bots as _;

// The broadcast module (features-and-mscs.md, Sending to several rooms).
#[cfg(feature = "feature-broadcast")]
use kyubi_feature_broadcast as _;

// The pins module (features-and-mscs.md, Pinned events).
#[cfg(feature = "feature-pins")]
use kyubi_feature_pins as _;

// The polls module (features-and-mscs.md, Roadmap: MSC3381).
#[cfg(feature = "feature-polls")]
use kyubi_feature_polls as _;

// The reporting module (features-and-mscs.md, Reporting).
#[cfg(feature = "feature-reporting")]
use kyubi_feature_reporting as _;

// The spaces module (features-and-mscs.md, Spaces).
#[cfg(feature = "feature-spaces")]
use kyubi_feature_spaces as _;

// The threads module (features-and-mscs.md, Threads).
#[cfg(feature = "feature-threads")]
use kyubi_feature_threads as _;

#[cfg(test)]
mod tests {
    use kyubi_settings::groups::{Keymap, KeymapPreset};

    /// The modules this build links pass the startup duplicate check as a
    /// debug build, which refuses on any duplicate (RG-6), against the
    /// core's own slash commands and default bindings of each preset,
    /// without Vim's keys and with them.
    #[test]
    fn the_linked_modules_pass_the_startup_check() {
        for keys in [
            Keymap::plain(KeymapPreset::Kyubi),
            Keymap::vim(KeymapPreset::Kyubi),
            Keymap::plain(KeymapPreset::Standard),
            Keymap::vim(KeymapPreset::Standard),
        ] {
            let modules = super::modules(true, keys).expect("no registration clashes");
            assert_eq!(
                modules.modules().len(),
                super::Modules::collect().modules().len()
            );
        }
    }

    /// D650. Only what Kyubi is whole without has a switch: a new module
    /// without one is a decision, made by adding it here. Each switch's
    /// description says what off means, and a module that draws events names
    /// them, for the row that stands in their place while it is off.
    #[test]
    fn a_switch_says_what_off_means_and_basic_parts_have_none() {
        let modules = super::Modules::collect();
        let mut without = Vec::new();
        for entry in modules.modules() {
            let id = entry.id.as_str();
            let Some(key) = &entry.flag_key else {
                without.push(id);
                continue;
            };
            let mut metas = entry.module.settings().iter().flat_map(|g| g.metas);
            let flag = metas.find(|meta| meta.key == key).expect("its flag");
            let says = flag.description;
            assert!(
                says.contains("When off"),
                "{key} says what off means: {says}"
            );
        }
        assert_eq!(without, ["spaces"]);
        for renderer in modules.renderers() {
            let drawn_by = modules.get(renderer.module.as_str()).expect("its module");
            let id = drawn_by.id.as_str();
            assert!(
                drawn_by.module.item_name().is_some(),
                "{id} names its events"
            );
        }
    }

    /// Each module action that kyubi's own views press by name is
    /// registered.
    #[gpui::test]
    fn the_views_press_actions_that_exist(cx: &mut gpui::TestAppContext) {
        let names = cx.update(|cx| cx.all_action_names().to_vec());
        for pressed in kyubi_ui::features::PRESSED_BY_NAME {
            assert!(names.contains(&pressed), "{pressed} is registered");
        }
    }
}
