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

use gpui::{App, KeyBinding, KeyBindingContextPredicate};

/// One default binding of a module's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBindingSpec {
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
