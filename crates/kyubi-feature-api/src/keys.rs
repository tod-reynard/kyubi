// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Key binding fragments: a module's layer of the default keymap
//! ([features-and-mscs.md, Key binding fragments](../../../docs/features-and-mscs.md#key-binding-fragments)).
//!
//! The layers are core defaults, then module defaults, then the user
//! keymap. Fragments are loaded with the fallible `KeyBinding::load`, which
//! resolves `secondary-` for the OS. A fragment takes effect only where the
//! module's handler is installed, so gating per account and room needs
//! nothing here.

use std::rc::Rc;

use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};
use kyubi_settings::groups::{Keymap, KeymapPreset};

/// A name for a keystroke prefix in the which-key overlay: the module's
/// part of the key-group registry
/// ([ui-and-keyboard.md, Feature-module bindings](../../../docs/ui-and-keyboard.md#feature-module-bindings)).
/// The core's groups come first, so where a module names a prefix the core
/// names too, the core's name is the one shown (KT-3 takes the first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyGroupSpec {
    /// The prefix, written as a binding's keystrokes are: `space p`.
    pub keystrokes: &'static str,
    /// The group's name, such as "Polls".
    pub name: &'static str,
}

impl KeyGroupSpec {
    /// The prefix's keystrokes, each spelled for `os` as the which-key
    /// overlay spells a pending keystroke, with `secondary-` resolved.
    ///
    /// # Errors
    ///
    /// When a keystroke does not parse.
    pub fn prefix(&self, os: OperatingSystem) -> Result<Vec<String>, BindingError> {
        self.keystrokes
            .split_whitespace()
            .map(|k| {
                Keystroke::parse_with_os(k, os)
                    .map(|k| k.unparse(os))
                    .map_err(BindingError::Keystrokes)
            })
            .collect()
    }
}

/// Which keymaps have a binding (D564), as the core's own table marks its
/// rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layer {
    /// Every one: a chord, or a key that types nothing, such as `enter`,
    /// that is in nobody's way.
    #[default]
    Every,
    /// The `kyubi` and the `vim` preset: a bare key that types a character,
    /// or a sequence that starts with one. In `standard` such a key is for
    /// writing (D568).
    Bare,
    /// The `kyubi` preset: a bare key that Vim gives another meaning, or has
    /// a `space` sequence for.
    Kyubi,
    /// The `standard` preset: a chord or a named key, never a sequence.
    Standard,
    /// The `vim` preset. A sequence that starts with `space` goes here, for
    /// no other preset has a leader (D119, D50).
    Vim,
}

impl Layer {
    /// Whether `keys` has the bindings of this layer.
    pub fn is_in(self, keys: Keymap) -> bool {
        match self {
            Self::Every => true,
            Self::Bare => keys.preset != KeymapPreset::Standard,
            Self::Kyubi => keys.preset == KeymapPreset::Kyubi,
            Self::Standard => keys.preset == KeymapPreset::Standard,
            Self::Vim => keys.preset == KeymapPreset::Vim,
        }
    }
}

/// One default binding of a module's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBindingSpec {
    /// The keymaps that have it.
    pub layer: Layer,
    /// The key-context predicate, such as `Composer`.
    pub context: &'static str,
    /// The keystrokes, such as `secondary-shift-p`.
    pub keystrokes: &'static str,
    /// The action's name, in the module's own namespace: `polls::Create`.
    pub action: &'static str,
    /// The action's arguments as JSON, for actions with arguments.
    pub args: Option<&'static str>,
}

/// Why a fragment did not load. The messages name the part, never a key.
#[derive(Debug, thiserror::Error)]
pub enum BindingError {
    /// The arguments are not JSON.
    #[error("the binding's arguments are not JSON")]
    Args(#[source] serde_json::Error),
    /// No action of that name is registered, or its arguments do not fit.
    #[error("the binding's action does not build")]
    Action(#[source] gpui::ActionBuildError),
    /// The context predicate does not parse.
    #[error("the binding's key context does not parse")]
    Context(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The keystrokes do not parse.
    #[error("the binding's keystrokes do not parse")]
    Keystrokes(#[source] gpui::InvalidKeystrokeError),
}

impl KeyBindingSpec {
    /// The binding, for `App::bind_keys`.
    ///
    /// # Errors
    ///
    /// When the arguments, the action, the context or the keystrokes do
    /// not parse.
    pub fn load(&self, cx: &App) -> Result<KeyBinding, BindingError> {
        let args = self
            .args
            .map(serde_json::from_str)
            .transpose()
            .map_err(BindingError::Args)?;
        let action = cx
            .build_action(self.action, args)
            .map_err(BindingError::Action)?;
        let context = KeyBindingContextPredicate::parse(self.context)
            .map_err(|e| BindingError::Context(e.into()))?;
        KeyBinding::load(
            self.keystrokes,
            action,
            Some(Rc::new(context)),
            false,
            self.args.map(gpui::SharedString::from),
            cx,
        )
        .map_err(BindingError::Keystrokes)
    }
}
