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
    let modules = Modules::collect().for_keys(keys);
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

    /// The names of the actions that `keys`, typed one after the other in the
    /// key-context stack `stack`, run: the first of them GPUI has a complete
    /// binding for, none where the sequence leads nowhere.
    fn typed(cx: &gpui::App, stack: &[&str], keys: &str) -> Option<&'static str> {
        let stack: Vec<_> = stack
            .iter()
            .map(|c| gpui::KeyContext::parse(c).expect("a context"))
            .collect();
        let os = cx.platform_info().os;
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let mut input = Vec::new();
        for key in keys.split(' ') {
            input.push(gpui::Keystroke::parse_with_os(key, os).expect("a keystroke"));
            let (bindings, pending) = keymap.bindings_for_input(&input, &stack);
            if let Some(binding) = bindings.first() {
                return Some(binding.action().name());
            }
            if !pending {
                return None;
            }
        }
        None
    }

    /// D564. A key sequence that starts with `space` is Vim's alone, a
    /// module's as much as the core's (D119, D50), and every keymap has keys
    /// for the answers and the end of a poll and for the browser of a space,
    /// which nothing shorter takes and which write in text.
    #[gpui::test]
    fn space_leads_in_vims_keys_alone(cx: &mut gpui::TestAppContext) {
        const TIMELINE: [&str; 3] = ["Workspace", "TabGroup", "Timeline"];
        const THREAD: [&str; 3] = ["Workspace", "TabGroup", "ThreadPanel"];
        const NAVIGATOR: [&str; 3] = ["Workspace", "TabGroup", "Navigation Navigator"];
        const COMPOSER: [&str; 5] = ["Workspace", "TabGroup", "Timeline", "Composer", "Input"];
        for (keys, poll, browse) in [
            (Keymap::plain(KeymapPreset::Kyubi), "v", "b"),
            (
                Keymap::plain(KeymapPreset::Standard),
                "secondary-shift-v",
                "secondary-shift-b",
            ),
            (Keymap::vim(KeymapPreset::Kyubi), "space v", "space o b"),
            (Keymap::vim(KeymapPreset::Standard), "space v", "space o b"),
        ] {
            cx.update(|cx| {
                cx.clear_key_bindings();
                kyubi_ui::keymap::bind_preset(cx, keys);
                let modules = super::modules(true, keys).expect("no registration clashes");
                kyubi_ui::features::install(modules, cx);
                let space = gpui::Keystroke::parse("space").expect("a keystroke");
                let led = cx.key_bindings().borrow().bindings().any(|binding| {
                    match binding.keystrokes() {
                        [first, _, ..] => *first.inner() == space,
                        _ => false,
                    }
                });
                assert_eq!(led, keys.vim_everywhere(), "{keys:?}");
                for stack in [&TIMELINE[..], &THREAD] {
                    let runs = |last: &str| typed(cx, stack, &format!("{poll} {last}"));
                    assert_eq!(runs("1"), Some("polls::Vote"), "{keys:?}: {stack:?}");
                    assert_eq!(runs("9"), Some("polls::Vote"), "{keys:?}: {stack:?}");
                    assert_eq!(runs("e"), Some("polls::End"), "{keys:?}: {stack:?}");
                }
                let opens = Some("spaces::OpenBrowser");
                assert_eq!(typed(cx, &NAVIGATOR, browse), opens, "{keys:?}");
                assert_ne!(
                    typed(cx, &COMPOSER, &format!("{poll} 1")),
                    Some("polls::Vote")
                );
            });
        }
    }

    /// D651. A module has a switch while it is an experiment, and only then.
    /// The switch is off by default and its description says what off means.
    /// A module that draws events names them, for the row that stands in
    /// their place where it is not active.
    #[test]
    fn only_an_experiment_has_a_switch_and_it_is_off() {
        let modules = super::Modules::collect();
        let experiments = modules.experimental();
        for entry in modules.modules() {
            let id = entry.id.as_str();
            let experiment = experiments.contains(&id);
            assert_eq!(entry.flag_key.is_some(), experiment, "{id}");
            let Some(key) = &entry.flag_key else {
                continue;
            };
            let mut metas = entry.module.settings().iter().flat_map(|g| g.metas);
            let flag = metas.find(|meta| meta.key == key).expect("its flag");
            let says = flag.description;
            assert!(
                says.contains("When off"),
                "{key} says what off means: {says}"
            );
            let default = (flag.default_value)().expect("a default");
            assert_eq!(default, serde_json::Value::Bool(false), "{key}");
        }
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
