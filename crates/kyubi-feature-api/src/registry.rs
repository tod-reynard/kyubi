// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The frozen registries: every linked module's contributions, collected
//! once at startup
//! ([features-and-mscs.md, The `FeatureModule` trait](../../../docs/features-and-mscs.md#the-featuremodule-trait)).
//!
//! The registries are immutable after [`Modules::freeze`]. The gate changes
//! which entries are *active*; it never adds or removes one. Every list
//! keeps all entries, in module-ID order and then registration order, so
//! that the order modules link in changes nothing. Finding duplicates
//! (module IDs, event-type claims, renderer keys, action names, slash
//! commands, default bindings) is a `kyubi-core` decision that is not
//! written yet (TODO.md, the registry duplicate check); [`Modules::claims`]
//! gives it its inputs as plain data.

use std::sync::Arc;

use gpui::{Div, Stateful};
use kyubi_core::gate::{CoreGate, Resolution};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::SettingGroup;

use crate::actions::{ActionCx, ActionEntry, ActionRegistry};
use crate::composer::SlashCommand;
use crate::events::{EventRole, EventTypeSpec};
use crate::keys::KeyBindingSpec;
use crate::render::{RendererEntry, RendererKey, RendererRegistry};
use crate::{FeatureModule, ModuleId, ModuleRegistration};

/// One linked module, with what the registries derive from it.
pub struct ModuleEntry {
    /// The module.
    pub module: &'static dyn FeatureModule,
    /// Its ID.
    pub id: ModuleId,
    /// Its flag's key, `features.<id>`.
    pub flag_key: String,
    /// Its gate in the core's types, converted once.
    pub core_gate: CoreGate,
    /// The types its room predicate asks "may the user send" about.
    pub send_types: Vec<SendType>,
}

impl std::fmt::Debug for ModuleEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleEntry")
            .field("id", &self.id)
            .field("flag_key", &self.flag_key)
            .finish_non_exhaustive()
    }
}

/// The registries' entries as plain data: the inputs of the core's
/// startup duplicate check, each with the ID of the module that claims it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    /// Every module ID, once per module.
    pub ids: Vec<&'static str>,
    /// Every name, stable and unstable, of every `EventRole::Item` type.
    pub item_types: Vec<(&'static str, &'static str)>,
    /// Every name of every `EventRole::Aggregation` type: the deny list's
    /// module part (features-and-mscs.md, Timeline filter composition).
    pub aggregation_types: Vec<(&'static str, &'static str)>,
    /// Every renderer key.
    pub renderer_keys: Vec<(&'static str, RendererKey)>,
    /// Every action name.
    pub actions: Vec<(&'static str, &'static str)>,
    /// Every slash command name.
    pub commands: Vec<(&'static str, &'static str)>,
    /// Every default binding, as (context, keystrokes).
    pub bindings: Vec<(&'static str, (&'static str, &'static str))>,
}

/// Every linked module's contributions, frozen.
pub struct Modules {
    modules: Vec<ModuleEntry>,
    event_types: Vec<(ModuleId, EventTypeSpec)>,
    renderers: Vec<RendererEntry>,
    actions: Vec<ActionEntry>,
    bindings: Vec<(ModuleId, KeyBindingSpec)>,
    settings: Vec<(ModuleId, &'static SettingGroup)>,
    commands: Vec<(ModuleId, SlashCommand)>,
}

impl std::fmt::Debug for Modules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Modules")
            .field("modules", &self.modules)
            .finish_non_exhaustive()
    }
}

impl Modules {
    /// The registries of every module linked into the binary.
    pub fn collect() -> Self {
        Self::freeze(
            inventory::iter::<ModuleRegistration>
                .into_iter()
                .map(|r| r.0),
        )
    }

    /// The registries of the given modules, for tests and tools.
    pub fn freeze(modules: impl IntoIterator<Item = &'static dyn FeatureModule>) -> Self {
        let mut modules: Vec<&'static dyn FeatureModule> = modules.into_iter().collect();
        modules.sort_by_key(|m| m.id().as_str());
        let mut out = Self {
            modules: Vec::new(),
            event_types: Vec::new(),
            renderers: Vec::new(),
            actions: Vec::new(),
            bindings: Vec::new(),
            settings: Vec::new(),
            commands: Vec::new(),
        };
        for module in modules {
            let id = module.id();
            let gate = module.gate();
            out.modules.push(ModuleEntry {
                module,
                id,
                flag_key: id.flag_key(),
                core_gate: gate.to_core(),
                send_types: gate
                    .send_types()
                    .into_iter()
                    .map(|(event_type, state)| SendType {
                        event_type: event_type.to_owned(),
                        state,
                    })
                    .collect(),
            });
            out.event_types
                .extend(module.event_types().iter().map(|s| (id, *s)));
            let mut renderers = RendererRegistry::new(id);
            module.renderers(&mut renderers);
            out.renderers.extend(renderers.into_entries());
            let mut actions = ActionRegistry::new(id);
            module.actions(&mut actions);
            out.actions.extend(actions.into_entries());
            out.bindings
                .extend(module.keybindings().iter().map(|b| (id, *b)));
            out.settings
                .extend(module.settings().iter().map(|g| (id, *g)));
            out.commands
                .extend(module.composer_commands().iter().map(|c| (id, *c)));
        }
        out
    }

    /// Every module, by ID.
    pub fn modules(&self) -> &[ModuleEntry] {
        &self.modules
    }

    /// The module with this ID, the first if two claim it.
    pub fn get(&self, id: &str) -> Option<&ModuleEntry> {
        self.modules.iter().find(|m| m.id.as_str() == id)
    }

    /// Every event type, with its module.
    pub fn event_types(&self) -> &[(ModuleId, EventTypeSpec)] {
        &self.event_types
    }

    /// Every renderer.
    pub fn renderers(&self) -> &[RendererEntry] {
        &self.renderers
    }

    /// Every action.
    pub fn actions(&self) -> &[ActionEntry] {
        &self.actions
    }

    /// The registered action with this name, if a module registered it.
    pub fn action(&self, name: &str) -> Option<&ActionEntry> {
        self.actions.iter().find(|a| a.name == name)
    }

    /// Every default binding, with its module.
    pub fn bindings(&self) -> &[(ModuleId, KeyBindingSpec)] {
        &self.bindings
    }

    /// Every setting group a module listed, with its module.
    pub fn settings(&self) -> &[(ModuleId, &'static SettingGroup)] {
        &self.settings
    }

    /// Every slash command, with its module.
    pub fn commands(&self) -> &[(ModuleId, SlashCommand)] {
        &self.commands
    }

    /// The `/capabilities` keys the gates name, each once.
    pub fn capability_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for m in &self.modules {
            if let Some(key) = m.module.gate().capability
                && !keys.iter().any(|k| k == key)
            {
                keys.push(key.to_owned());
            }
        }
        keys
    }

    /// The types every room predicate asks about, each once: what a room
    /// watch asks the actor for.
    pub fn send_types(&self) -> Vec<SendType> {
        let mut all: Vec<SendType> = Vec::new();
        for send in self.modules.iter().flat_map(|m| &m.send_types) {
            if !all.contains(send) {
                all.push(send.clone());
            }
        }
        all
    }

    /// The registries' entries as plain data, for the core's duplicate
    /// check.
    pub fn claims(&self) -> Claims {
        let mut claims = Claims {
            ids: self.modules.iter().map(|m| m.id.as_str()).collect(),
            ..Claims::default()
        };
        for (id, spec) in &self.event_types {
            let list = match spec.role {
                EventRole::Item => &mut claims.item_types,
                EventRole::Aggregation => &mut claims.aggregation_types,
                EventRole::Hidden => continue,
            };
            list.extend(spec.names().map(|n| (id.as_str(), n)));
        }
        claims.renderer_keys = self
            .renderers
            .iter()
            .map(|r| (r.module.as_str(), r.key))
            .collect();
        claims.actions = self
            .actions
            .iter()
            .map(|a| (a.module.as_str(), a.name))
            .collect();
        claims.commands = self
            .commands
            .iter()
            .map(|(id, c)| (id.as_str(), c.name))
            .collect();
        claims.bindings = self
            .bindings
            .iter()
            .map(|(id, b)| (id.as_str(), (b.context, b.keystrokes)))
            .collect();
        claims
    }

    /// Asks `kyubi-core` for every module's resolution in one context:
    /// `flag` gives each module's resolved `features.<id>`, `server` the
    /// account's facts and `room` the room's, for a room context. The
    /// shell converts and calls; the core decides (GT-1 to GT-7).
    pub fn resolve(
        &self,
        flag: &mut dyn FnMut(&ModuleEntry) -> bool,
        server: &ServerFactsData,
        room: Option<&RoomFactsData>,
    ) -> Vec<(ModuleId, Resolution)> {
        let server = server.to_core();
        let room = room.map(RoomFactsData::to_core);
        self.modules
            .iter()
            .map(|m| {
                let on = flag(m);
                (
                    m.id,
                    kyubi_core::gate::resolve(&m.core_gate, on, &server, room.as_ref()),
                )
            })
            .collect()
    }

    /// Installs, on a panel's element, the handlers of every action of
    /// the modules that `resolutions` says are active there.
    pub fn install_actions(
        &self,
        mut element: Stateful<Div>,
        resolutions: &[(ModuleId, Resolution)],
        account: &Arc<dyn AccountHandle>,
        room: Option<RoomKey>,
        panel: u64,
    ) -> Stateful<Div> {
        for (id, resolution) in resolutions {
            if !resolution.active {
                continue;
            }
            for action in self.actions.iter().filter(|a| a.module == *id) {
                element = (action.install)(
                    element,
                    ActionCx {
                        account: Arc::clone(account),
                        room,
                        resolution: *resolution,
                        panel,
                    },
                );
            }
        }
        element
    }
}
