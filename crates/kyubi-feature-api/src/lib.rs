// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract every feature module implements: [`FeatureModule`], its
//! [`Gate`] and the registries
//! ([features-and-mscs.md](../../docs/features-and-mscs.md); D10).
//!
//! A module is a `kyubi-feature-<name>` crate. It implements
//! [`FeatureModule`] on a unit struct, registers it with
//! `inventory::submit!(ModuleRegistration(&Module))`, and declares its flag
//! with [`feature_flag!`]. At startup `kyubi` freezes every linked module
//! into [`registry::Modules`]. `kyubi-ui` asks `kyubi-core` which modules
//! are active for each context and wires in only those: their action
//! handlers on panels, their services on the account actor, their hooks.
//!
//! A module's decisions are not made here or in its crate. Its gate is data
//! that `kyubi_core::gate::resolve` evaluates, and every rule it applies
//! over plain data is a `kyubi-core` function it calls (D15).
//!
//! - [`gate`]: the declared gate and its conversion to the core's;
//! - [`events`]: the module's event types, under every name;
//! - [`render`]: renderer keys and the renderer registry;
//! - [`dispatch`]: what draws a timeline row, as the core decides it;
//! - [`actions`]: actions with palette entries and handlers;
//! - [`keys`]: default key binding fragments;
//! - [`flag`]: the `labs.<id>` flag;
//! - [`composer`]: slash commands;
//! - [`hooks`]: account lifecycle hooks and background services;
//! - [`host`]: the bridge from action handlers to the views `kyubi-ui` hosts;
//! - [`widgets`]: the widget kit `kyubi-ui` implements for renderers;
//! - [`registry`]: the frozen registries and the per-context resolution.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::missing_errors_doc)]
#![warn(clippy::iter_over_hash_type)]

pub mod actions;
pub mod command_line;
pub mod composer;
pub mod declaration;
pub mod dispatch;
pub mod events;
pub mod flag;
pub mod gate;
pub mod hooks;
pub mod host;
pub mod keys;
pub mod registry;
pub mod render;
pub mod widgets;

use kyubi_settings::SettingGroup;

use crate::actions::ActionRegistry;
use crate::composer::SlashCommand;
use crate::events::EventTypeSpec;
use crate::gate::Gate;
use crate::hooks::{AccountHooks, ServiceSpec};
use crate::keys::{KeyBindingSpec, KeyGroupSpec};
use crate::render::RendererRegistry;

// Planned dependencies not used yet: modules parse content with ruma types
// and derive action arguments with serde.
use ruma as _;
use serde as _;

/// A module's stable `snake_case` identifier: `threads`, `polls`,
/// `image_packs`. It names the flag (`labs.<id>`), the action namespace
/// (`<id>::Name`) and, as their `feature`, the groups of its settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(&'static str);

impl ModuleId {
    /// The ID `id`.
    pub const fn new(id: &'static str) -> Self {
        Self(id)
    }

    /// The ID as written.
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The key of the module's flag, `labs.<id>`.
    pub fn flag_key(self) -> String {
        format!("labs.{}", self.0)
    }
}

/// What the settings editor, the Labs view and the palette say about
/// a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    /// The title, such as "Polls".
    pub title: &'static str,
    /// One line describing it.
    pub description: &'static str,
    /// The MSC numbers it implements, if any.
    pub mscs: &'static [u32],
    /// The anchor of its section in features-and-mscs.md, such as
    /// `threads`.
    pub docs: &'static str,
}

/// What the events a module's renderers draw are called, for the row that
/// stands in their place where the module is not active (D650).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemName {
    /// One of them, with its article: "a poll".
    pub one: &'static str,
    /// Several, as a sentence starts: "Polls".
    pub many: &'static str,
}

/// A feature module (glossary). Every method but [`Self::id`],
/// [`Self::info`] and [`Self::gate`] has an empty default.
///
/// | Contribution | Runs on | Called when |
/// |---|---|---|
/// | `event_types`, `gate`, `keybindings`, `key_groups`, `key_contexts`, `settings`, `start_settings`, `composer_commands`, `renderers`, `actions` | main thread, once | startup, to build the registries |
/// | renderers | main thread | each frame a row is visible |
/// | action handlers | main thread | on dispatch, where the module is active |
/// | account hooks | main thread | account ready, gate change, removal |
/// | services | tokio, owned by the account actor | while the module is active for that account |
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a feature module",
    note = "implement FeatureModule and register it with register_module! (docs/features-and-mscs.md, Adding a module)"
)]
pub trait FeatureModule: Send + Sync + 'static {
    /// The module's ID.
    fn id(&self) -> ModuleId;

    /// Its title, description, MSC numbers and docs anchor.
    fn info(&self) -> &ModuleInfo;

    /// Its gate, as data. `kyubi-core` evaluates it.
    fn gate(&self) -> &Gate;

    /// Every event type it reads or writes, with all its names.
    fn event_types(&self) -> &'static [EventTypeSpec] {
        &[]
    }

    /// Registers renderers for the rows it claims.
    fn renderers(&self, _reg: &mut RendererRegistry) {}

    /// What the events its renderers draw are called. A module with
    /// renderers names them, so that a row of theirs still says what it is
    /// where the module is off.
    fn item_name(&self) -> Option<ItemName> {
        None
    }

    /// Registers its actions, with palette entries and handlers.
    fn actions(&self, _reg: &mut ActionRegistry) {}

    /// Its default key binding fragments.
    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &[]
    }

    /// Its names for key prefixes, which the which-key overlay shows after
    /// the core's.
    fn key_groups(&self) -> &'static [KeyGroupSpec] {
        &[]
    }

    /// The key-context identifiers its views set and its fragments name
    /// that the core does not define, such as `PollDialog`.
    fn key_contexts(&self) -> &'static [&'static str] {
        &[]
    }

    /// Its setting groups: its flag, from [`feature_flag!`], and the groups
    /// of its other settings, from `#[derive(Setting)]` with
    /// `feature = "<id>"`. Their keys stand where their topic belongs
    /// (docs/configuration.md, "Where a setting goes").
    fn settings(&self) -> &'static [&'static SettingGroup] {
        &[]
    }

    /// The keys of its settings that are read when an account's client is
    /// built, its flag among them when the flag is: a change takes effect
    /// at the account's next start, and the settings editor says so
    /// (features-and-mscs.md, Flag tier).
    fn start_settings(&self) -> &'static [&'static str] {
        &[]
    }

    /// Its composer slash commands.
    fn composer_commands(&self) -> &'static [SlashCommand] {
        &[]
    }

    /// Its per-account lifecycle callbacks.
    fn account_hooks(&self) -> Option<&dyn AccountHooks> {
        None
    }

    /// Its long-running per-account tasks.
    fn services(&self) -> &'static [ServiceSpec] {
        &[]
    }
}

/// The item `inventory` collects: one per linked module.
pub struct ModuleRegistration(pub &'static dyn FeatureModule);

inventory::collect!(ModuleRegistration);

/// What [`feature_flag!`] expands to. Not API.
#[doc(hidden)]
pub mod __private {
    pub use inventory;
    pub use kyubi_settings::{GroupRef, Scope, SettingGroup, Tag};
}

/// Registers a module with `inventory`, so `kyubi` finds it at startup:
/// `register_module!(Polls);` for a unit struct `Polls` implementing
/// [`FeatureModule`]. It is `inventory::submit!(ModuleRegistration(&Polls))`
/// without a direct `inventory` dependency in the module crate.
#[macro_export]
macro_rules! register_module {
    ($module:expr) => {
        $crate::__private::inventory::submit! { $crate::ModuleRegistration(&$module) }
    };
}
