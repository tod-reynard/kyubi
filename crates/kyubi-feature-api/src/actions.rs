// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The action registry: a module's GPUI actions, each with its palette
//! entry and its handler
//! ([features-and-mscs.md, Actions and palette entries](../../../docs/features-and-mscs.md#actions-and-palette-entries)).
//!
//! A module defines its actions in its own namespace (`actions!(polls,
//! [Create])`), so every name is `<id>::Name`. A module crate cannot reach
//! `kyubi-ui`'s panels, so it registers each action's handler here, and
//! `kyubi-ui` installs the handlers on a panel only where `kyubi-core`'s
//! resolution says the module is active. An inactive module's actions then
//! have no handler on the focused path and drop out of the palette and the
//! which-key overlay without bookkeeping.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Action, App, Div, InteractiveElement as _, KeyBindingContextPredicate, KeyContext, Stateful,
    Window,
};
use kyubi_core::gate::Resolution;
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::rows::RoomKey;

use crate::ModuleId;

/// An action's palette entry. The action's doc comment stays its
/// description in the keymap schema; the entry is what the palette shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteEntry {
    /// The title the palette lists, such as "Create poll".
    pub title: &'static str,
    /// One line under the title.
    pub description: &'static str,
    /// The palette's group, such as "Polls".
    pub category: &'static str,
    /// The GPUI key-context predicate it is meant for, such as
    /// `Composer || Timeline`: where a binding or menu should place it. The
    /// palette offers the action where this holds of the focused panel and
    /// its handler is available there.
    pub when: &'static str,
}

/// The context a handler runs in: the panel's account and room, and the
/// module's resolution there. A handler takes its account from here, never
/// from a "current account" (D11).
#[derive(Clone)]
pub struct ActionCx {
    /// The panel's account.
    pub account: Arc<dyn AccountHandle>,
    /// The panel's room, for a room context.
    pub room: Option<RoomKey>,
    /// The module's resolution for the context; always active, since
    /// handlers are installed only where it is.
    pub resolution: Resolution,
    /// The panel, by its `PanelId`'s raw value.
    pub panel: u64,
}

impl std::fmt::Debug for ActionCx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionCx")
            .field("room", &self.room)
            .field("panel", &self.panel)
            .finish_non_exhaustive()
    }
}

/// Installs one action's handler on a panel's element for a context.
pub type Install = Rc<dyn Fn(Stateful<Div>, ActionCx) -> Stateful<Div>>;

/// One registered action.
#[derive(Clone)]
pub struct ActionEntry {
    /// The module that registered it.
    pub module: ModuleId,
    /// The action's name, `<id>::Name`.
    pub name: &'static str,
    /// Its palette entry.
    pub palette: PaletteEntry,
    /// Puts its handler on a panel.
    pub install: Install,
}

impl ActionEntry {
    /// Whether the action is meant for a panel whose key context is
    /// `context`, as its palette entry's `when` predicate says. A predicate
    /// that does not parse is meant for nothing.
    pub fn meant_for(&self, context: &KeyContext) -> bool {
        KeyBindingContextPredicate::parse(self.palette.when)
            .is_ok_and(|p| p.eval(std::slice::from_ref(context)))
    }
}

impl std::fmt::Debug for ActionEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionEntry")
            .field("module", &self.module)
            .field("name", &self.name)
            .field("palette", &self.palette)
            .finish_non_exhaustive()
    }
}

/// What a module's [`crate::FeatureModule::actions`] fills.
#[derive(Debug)]
pub struct ActionRegistry {
    module: ModuleId,
    entries: Vec<ActionEntry>,
}

impl ActionRegistry {
    /// An empty registry for `module`'s actions.
    pub fn new(module: ModuleId) -> Self {
        Self {
            module,
            entries: Vec::new(),
        }
    }

    /// Registers the action `A` with its palette entry and its handler.
    /// The handler runs on the main thread when `A` is dispatched on a
    /// panel where the module is active.
    pub fn register<A: Action>(
        &mut self,
        palette: PaletteEntry,
        handler: impl Fn(&A, &ActionCx, &mut Window, &mut App) + 'static,
    ) {
        let handler = Rc::new(handler);
        let install: Install = Rc::new(move |element: Stateful<Div>, cx: ActionCx| {
            let handler = Rc::clone(&handler);
            element.on_action(move |action: &A, window, app| handler(action, &cx, window, app))
        });
        self.entries.push(ActionEntry {
            module: self.module,
            name: A::name_for_type(),
            palette,
            install,
        });
    }

    /// The entries, in registration order.
    pub fn into_entries(self) -> Vec<ActionEntry> {
        self.entries
    }
}
