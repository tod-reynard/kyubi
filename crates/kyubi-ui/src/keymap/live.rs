// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The default keymap follows its settings while kyubi runs (D565;
//! [ui-and-keyboard.md, A keymap that changes](../../../../docs/ui-and-keyboard.md#a-keymap-that-changes)).
//!
//! GPUI's keymap only grows or is emptied, so [`change`] empties it and binds
//! everything again in the order of the start: the libraries' bindings, the
//! default keymap of the settings, those of the feature modules, and the
//! user's own.

use gpui::{App, Global, KeyBinding};
use kyubi_settings::groups::{Keymap, KeymapPreset};
use kyubi_settings::store::{Context, Settings};

use crate::features::{self, InForce};
use crate::settings::SettingsGlobal;

/// The bindings that `gpui_component::init` made, which come first.
struct Libraries(Vec<KeyBinding>);

impl Global for Libraries {}

/// Keeps the bindings made so far as the libraries'. To call before
/// [`super::bind_preset`].
pub(crate) fn keep_libraries(cx: &mut App) {
    let bindings = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(Libraries(bindings));
}

/// The `keymap` settings as the store resolves them, application-scope
/// settings (D101). The default, the `kyubi` preset, for a value that does
/// not resolve: a keymap decides nothing the user's privacy rests on.
pub fn resolved(settings: &Settings) -> Keymap {
    settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<Keymap>())
        .unwrap_or_default()
}

/// The preset in force.
pub(crate) fn preset(cx: &App) -> KeymapPreset {
    cx.try_global::<InForce>()
        .map_or_default(|keys| keys.0.preset)
}

/// Has the default keymap follow its settings, now and as they change. To
/// call once the settings store, the default keymap and the feature modules
/// are in place.
pub fn follow(cx: &mut App) {
    let apply = |cx: &mut App| {
        let keys = resolved(&cx.global::<SettingsGlobal>().0);
        change(keys, cx);
    };
    apply(cx);
    cx.observe_global::<SettingsGlobal>(apply).detach();
}

/// Binds the default keymap of `keys` in place of the one in force. The
/// composers' modes follow in the next frame.
fn change(keys: Keymap, cx: &mut App) {
    if cx.global::<InForce>().0 == keys {
        return;
    }
    // Which of them clash hangs on the keymap. One that a start would refuse
    // in every build was refused at this one.
    let Ok(modules) = features::linked(false, keys) else {
        return;
    };
    let libraries = cx.global::<Libraries>().0.clone();
    cx.clear_key_bindings();
    cx.bind_keys(libraries);
    super::bind_preset(cx, keys);
    features::install(modules, cx);
    super::user::rebind(cx);
}

#[cfg(test)]
pub(crate) mod tests;
