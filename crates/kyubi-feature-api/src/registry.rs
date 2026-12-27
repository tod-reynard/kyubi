// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The frozen registries: every linked module's contributions, collected
//! once at startup
//! ([features-and-mscs.md, The `FeatureModule` trait](../../../docs/features-and-mscs.md#the-featuremodule-trait)).
//!
//! The registries are immutable after [`Modules::freeze`]. The gate changes
//! which entries are *active*; it never adds or removes one. Every list
//! keeps all entries, in module-ID order and then registration order, so
//! that the order modules link in changes nothing.
//!
//! Before startup uses them, [`Modules::check`] asks `kyubi-core` which
//! registrations name the same thing (`kyubi_core::registry`, RG-1 to
//! RG-8) and carries out its answer: the registries as they are, the first
//! registration of each key alone, or a refusal to start. The keys it
//! passes are module IDs, the names of item and aggregation event types,
//! action names, renderer keys, slash command names and default bindings
//! (keystrokes in a key context, RG-11), in [`Modules::registrations`]
//! order. Ahead of them it passes the core's own slash commands and
//! default bindings, which `kyubi-ui` gives as [`CoreDefaults`]: the
//! core's are the first of their keys, so a module that registers one of
//! them again is the one reported. Bindings are compared as text there;
//! two spellings of one keystroke, or two predicates that match one panel,
//! are the keymap conflict checker's to find (ui-and-keyboard.md, Conflict
//! detection).

use std::sync::Arc;

use gpui::{Div, Stateful};
use kyubi_core::gate::{CoreGate, Resolution};
use kyubi_core::registry::{KeyKind, RegistryKey, RegistryOutcome, RendererSlot};
use kyubi_core::timeline::{ClaimSet, EventTypeEntry};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::SettingGroup;
use kyubi_settings::groups::Keymap;

use crate::actions::{ActionCx, ActionEntry, ActionRegistry};
use crate::composer::SlashCommand;
use crate::events::{EventKind, EventRole, EventTypeSpec};
use crate::gate::Maturity;
use crate::keys::{KeyBindingSpec, KeyGroupSpec};
use crate::render::{RendererEntry, RendererKey, RendererRegistry};
use crate::{FeatureModule, ModuleId, ModuleRegistration};

/// One linked module, with what the registries derive from it.
pub struct ModuleEntry {
    /// The module.
    pub module: &'static dyn FeatureModule,
    /// Its ID.
    pub id: ModuleId,
    /// The key of its switch, `features.<id>`, when it registers one. A
    /// module without one is a part Kyubi is not whole without: nothing
    /// turns it off, and a value left under that key in a settings file is
    /// no setting (D650).
    pub flag_key: Option<String>,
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

/// One name of one event type a module declares: what the timeline filter
/// and the duplicate check read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventName {
    /// The declaring module.
    pub module: ModuleId,
    /// The type's kind.
    pub kind: EventKind,
    /// The name, stable or unstable.
    pub name: &'static str,
    /// The type's role.
    pub role: EventRole,
}

/// What one registration names, for the duplicate check and its
/// diagnostics. Every name is one kyubi's code declares, never a Matrix
/// identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registered {
    /// The module's ID.
    Module,
    /// A name of an item or aggregation event type.
    EventType {
        /// The type's kind.
        kind: EventKind,
        /// The name.
        name: &'static str,
    },
    /// An action name.
    Action(&'static str),
    /// A renderer key.
    Renderer(RendererKey),
    /// A slash command, by its name without the slash.
    Command(&'static str),
    /// A default binding: keystrokes in a key context, each as the
    /// module's fragment writes it.
    Binding {
        /// The key-context predicate.
        context: &'static str,
        /// The keystrokes.
        keystrokes: &'static str,
    },
}

/// Who made a registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// The core: one of [`CoreDefaults`]. Its registrations are never
    /// dropped from the registries, which do not hold them.
    Core,
    /// A feature module.
    Module(ModuleId),
}

impl std::fmt::Display for Owner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core => f.write_str("the core"),
            Self::Module(id) => write!(f, "`{}`", id.as_str()),
        }
    }
}

/// The core's own slash commands and default bindings, as text: what
/// [`Modules::check`] passes to the core's check ahead of every module's
/// registrations. `kyubi-ui` gives them, for the keymap preset in force.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreDefaults {
    /// Every slash command name of the composer's own, without the slash,
    /// and every other name one answers to.
    pub commands: Vec<&'static str>,
    /// Every default binding, as (context, keystrokes), each as the
    /// default keymap writes it.
    pub bindings: Vec<(&'static str, &'static str)>,
}

/// One registration, with who made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registration {
    /// The core or the module.
    pub owner: Owner,
    /// What it names.
    pub what: Registered,
    /// Its position in its own list: the module's in [`Modules::modules`],
    /// the name's in [`Modules::event_names`], the action's in
    /// [`Modules::actions`], the renderer's in [`Modules::renderers`], the
    /// command's in [`Modules::commands`], the binding's in
    /// [`Modules::bindings`]; for the core's, the command's or binding's in
    /// [`CoreDefaults`].
    at: usize,
}

impl std::fmt::Display for Registration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let owner = self.owner;
        match self.what {
            Registered::Module => match owner {
                Owner::Core => f.write_str("the core"),
                Owner::Module(id) => write!(f, "module `{}`", id.as_str()),
            },
            Registered::EventType { name, .. } => write!(f, "event type `{name}` of {owner}"),
            Registered::Action(name) => write!(f, "action `{name}` of {owner}"),
            Registered::Renderer(key) => write!(f, "renderer `{}` of {owner}", key.name()),
            Registered::Command(name) => write!(f, "slash command `/{name}` of {owner}"),
            Registered::Binding {
                context,
                keystrokes,
            } => write!(f, "binding `{keystrokes}` in `{context}` of {owner}"),
        }
    }
}

impl Registration {
    /// The registration as the core's check takes it.
    fn key(&self) -> RegistryKey {
        let module = match self.owner {
            Owner::Core => "",
            Owner::Module(id) => id.as_str(),
        };
        // Only a binding has a context; the core reads it for no other
        // kind (RG-11).
        let (kind, name, context) = match self.what {
            Registered::Module => (KeyKind::Module, module, ""),
            Registered::EventType { kind, name } => (KeyKind::Event(kind.to_core()), name, ""),
            Registered::Action(name) => (KeyKind::Action, name, ""),
            Registered::Renderer(key) => (KeyKind::Renderer(key.slot()), key.name(), ""),
            Registered::Command(name) => (KeyKind::Command, name, ""),
            Registered::Binding {
                context,
                keystrokes,
            } => (KeyKind::Binding, keystrokes, context),
        };
        RegistryKey {
            kind,
            name: name.to_owned(),
            context: context.to_owned(),
        }
    }
}

/// A registration the check dropped, and the one it lost to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Duplicated {
    /// The registration that is dropped.
    pub dropped: Registration,
    /// The first registration of the same key, which is kept.
    pub kept: Registration,
}

impl std::fmt::Display for Duplicated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is already registered as {}", self.dropped, self.kept)
    }
}

/// kyubi does not start: the core refused the registries (RG-6, RG-7).
#[derive(Debug, thiserror::Error)]
#[error("{} feature-module registrations clash: {}", .0.len(), list(.0))]
pub struct Refused(pub Vec<Duplicated>);

fn list(duplicates: &[Duplicated]) -> String {
    duplicates
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// The core's answer on the registrations, in the shell's terms.
struct Report {
    /// Each dropped registration with the one it lost to.
    duplicates: Vec<Duplicated>,
    /// The registrations the core keeps, in registration order.
    kept: Vec<Registration>,
    /// What startup does.
    outcome: RegistryOutcome,
}

/// What the startup check left: the registries to use, and what it
/// dropped, for the diagnostic.
#[derive(Debug)]
pub struct Checked {
    /// The registries: as given, or the first registration of each key.
    pub modules: Modules,
    /// The registrations dropped, in registration order; empty when the
    /// registries were clean.
    pub duplicates: Vec<Duplicated>,
}

/// Every linked module's contributions, frozen.
pub struct Modules {
    modules: Vec<ModuleEntry>,
    event_types: Vec<(ModuleId, EventTypeSpec)>,
    event_names: Vec<EventName>,
    renderers: Vec<RendererEntry>,
    actions: Vec<ActionEntry>,
    bindings: Vec<(ModuleId, KeyBindingSpec)>,
    key_groups: Vec<(ModuleId, KeyGroupSpec)>,
    key_contexts: Vec<(ModuleId, &'static str)>,
    settings: Vec<(ModuleId, &'static SettingGroup)>,
    start_settings: Vec<(ModuleId, &'static str)>,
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
            event_names: Vec::new(),
            renderers: Vec::new(),
            actions: Vec::new(),
            bindings: Vec::new(),
            key_groups: Vec::new(),
            key_contexts: Vec::new(),
            settings: Vec::new(),
            start_settings: Vec::new(),
            commands: Vec::new(),
        };
        for module in modules {
            let id = module.id();
            let gate = module.gate();
            out.modules.push(ModuleEntry {
                module,
                id,
                flag_key: Some(id.flag_key()).filter(|key| {
                    let mut metas = module.settings().iter().flat_map(|g| g.metas);
                    metas.any(|meta| meta.key == key)
                }),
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
            out.key_groups
                .extend(module.key_groups().iter().map(|g| (id, *g)));
            out.key_contexts
                .extend(module.key_contexts().iter().map(|c| (id, *c)));
            out.settings
                .extend(module.settings().iter().map(|g| (id, *g)));
            out.start_settings
                .extend(module.start_settings().iter().map(|k| (id, *k)));
            out.commands
                .extend(module.composer_commands().iter().map(|c| (id, *c)));
        }
        out.event_names = out
            .event_types
            .iter()
            .flat_map(|(module, spec)| {
                spec.names().map(|name| EventName {
                    module: *module,
                    kind: spec.kind,
                    name,
                    role: spec.role,
                })
            })
            .collect();
        out
    }

    /// Every registration the startup check reads, in registration order
    /// within each kind: module IDs, the names of item and aggregation
    /// event types, action names, renderer keys, slash command names and
    /// default bindings. A type a module only reads (`EventRole::Hidden`)
    /// is not a registration: two modules may read the same state. The
    /// core timeline registers no renderer key: its renderers are for the
    /// content kinds outside `ContentKind`, which no module may claim.
    pub fn registrations(&self) -> Vec<Registration> {
        let mut out = Vec::new();
        for (at, m) in self.modules.iter().enumerate() {
            out.push(Registration {
                owner: Owner::Module(m.id),
                what: Registered::Module,
                at,
            });
        }
        for (at, e) in self.event_names.iter().enumerate() {
            if e.role != EventRole::Hidden {
                out.push(Registration {
                    owner: Owner::Module(e.module),
                    what: Registered::EventType {
                        kind: e.kind,
                        name: e.name,
                    },
                    at,
                });
            }
        }
        for (at, a) in self.actions.iter().enumerate() {
            out.push(Registration {
                owner: Owner::Module(a.module),
                what: Registered::Action(a.name),
                at,
            });
        }
        for (at, r) in self.renderers.iter().enumerate() {
            out.push(Registration {
                owner: Owner::Module(r.module),
                what: Registered::Renderer(r.key),
                at,
            });
        }
        for (at, (module, command)) in self.commands.iter().enumerate() {
            out.push(Registration {
                owner: Owner::Module(*module),
                what: Registered::Command(command.spec.name),
                at,
            });
        }
        for (at, (module, binding)) in self.bindings.iter().enumerate() {
            out.push(Registration {
                owner: Owner::Module(*module),
                what: Registered::Binding {
                    context: binding.context,
                    keystrokes: binding.keystrokes,
                },
                at,
            });
        }
        out
    }

    /// The core's slash commands and default bindings, then every
    /// registration of the modules ([`Self::registrations`]): the list the
    /// startup check reads, with the core's first of their keys.
    fn registrations_after(&self, core: &CoreDefaults) -> Vec<Registration> {
        let commands = core
            .commands
            .iter()
            .enumerate()
            .map(|(at, name)| Registration {
                owner: Owner::Core,
                what: Registered::Command(name),
                at,
            });
        let bindings = core
            .bindings
            .iter()
            .enumerate()
            .map(|(at, (context, keystrokes))| Registration {
                owner: Owner::Core,
                what: Registered::Binding {
                    context,
                    keystrokes,
                },
                at,
            });
        commands
            .chain(bindings)
            .chain(self.registrations())
            .collect()
    }

    /// The core's report on the registrations, the core's own defaults
    /// first: each dropped one with the one it lost to, the registrations
    /// it keeps, and what startup does.
    fn report(&self, core: &CoreDefaults, debug_build: bool) -> Report {
        let registrations = self.registrations_after(core);
        let keys: Vec<RegistryKey> = registrations.iter().map(Registration::key).collect();
        let check = kyubi_core::registry::check_registry(&keys);
        // The core's positions are in the list it was given.
        let duplicates = check
            .duplicates
            .iter()
            .filter_map(|d| {
                Some(Duplicated {
                    dropped: *registrations.get(d.index)?,
                    kept: *registrations.get(d.first)?,
                })
            })
            .collect();
        let kept = check
            .kept
            .iter()
            .filter_map(|at| registrations.get(*at).copied())
            .collect();
        Report {
            duplicates,
            kept,
            outcome: kyubi_core::registry::outcome(&check, debug_build),
        }
    }

    /// The startup duplicate check (features-and-mscs.md, The
    /// `FeatureModule` trait): asks `kyubi-core` which registrations name
    /// the same thing and what startup does (`check_registry` and
    /// `outcome`, RG-1 to RG-8), and carries the answer out. `debug_build`
    /// is whether the build has debug assertions on.
    ///
    /// `core` holds the core's own slash commands and default bindings,
    /// which go to the check ahead of every module's: each is the first
    /// of its key, so a module that registers one of them again is the
    /// registration reported, refused in a debug build and dropped in a
    /// release build. The core's own are never dropped: the registries do
    /// not hold them, and a duplicate among them is reported like any
    /// other.
    ///
    /// When startup goes on with the first registration of each key, the
    /// registries keep exactly the modules' registrations the core lists
    /// as kept and nothing else is dropped (RG-2, RG-6). A module whose ID
    /// was registered twice loses only that registration: its event types,
    /// actions and renderers stay when each is the first of its key, and
    /// belong from then on to the module that kept the ID.
    ///
    /// # Errors
    ///
    /// [`Refused`] when the core refuses to start: any duplicate in a debug
    /// build, and two renderers for one key in every build.
    pub fn check(self, core: &CoreDefaults, debug_build: bool) -> Result<Checked, Refused> {
        let Report {
            duplicates,
            kept,
            outcome,
        } = self.report(core, debug_build);
        match outcome {
            RegistryOutcome::Clean => Ok(Checked {
                modules: self,
                duplicates,
            }),
            RegistryOutcome::Refuse => Err(Refused(duplicates)),
            RegistryOutcome::FirstWins => Ok(Checked {
                modules: self.keep_only(&kept),
                duplicates,
            }),
        }
    }

    /// The registries with only the `kept` registrations among those the
    /// check reads. What the check does not read (event-type tables and
    /// settings) stays as it is. The core's registrations among `kept` are
    /// not the registries' and change nothing: their positions are in
    /// [`CoreDefaults`].
    fn keep_only(mut self, kept: &[Registration]) -> Self {
        let positions = |of: fn(&Registered) -> bool| -> Vec<usize> {
            kept.iter()
                .filter(|r| matches!(r.owner, Owner::Module(_)) && of(&r.what))
                .map(|r| r.at)
                .collect()
        };
        let modules = positions(|w| matches!(w, Registered::Module));
        let names = positions(|w| matches!(w, Registered::EventType { .. }));
        let actions = positions(|w| matches!(w, Registered::Action(_)));
        let renderers = positions(|w| matches!(w, Registered::Renderer(_)));
        let commands = positions(|w| matches!(w, Registered::Command(_)));
        let bindings = positions(|w| matches!(w, Registered::Binding { .. }));
        self.modules = keep_at(self.modules, &modules);
        // A type a module only reads is not a registration: it stays.
        self.event_names = self
            .event_names
            .into_iter()
            .enumerate()
            .filter(|(at, e)| e.role == EventRole::Hidden || names.contains(at))
            .map(|(_, e)| e)
            .collect();
        self.actions = keep_at(self.actions, &actions);
        self.renderers = keep_at(self.renderers, &renderers);
        self.commands = keep_at(self.commands, &commands);
        self.bindings = keep_at(self.bindings, &bindings);
        self
    }

    /// The registries with only the default bindings that `keys` has
    /// ([`Layer::is_in`](crate::keys::Layer::is_in)). Everything else stays.
    #[must_use]
    pub fn for_keys(mut self, keys: impl Into<Keymap>) -> Self {
        let keys = keys.into();
        self.bindings.retain(|(_, spec)| spec.layer.is_in(keys));
        self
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

    /// Every name of every event type, in registration order, as the
    /// startup check kept them.
    pub fn event_names(&self) -> &[EventName] {
        &self.event_names
    }

    /// The modules' event-type table as the core's timeline filter reads
    /// it: one entry for each name, in registration order, with its
    /// module's position in [`Self::modules`].
    pub fn event_table(&self) -> Vec<EventTypeEntry> {
        self.event_names
            .iter()
            .filter_map(|e| {
                Some(EventTypeEntry {
                    kind: e.kind.to_core(),
                    name: e.name.to_owned(),
                    role: e.role.to_core(),
                    module: self.modules.iter().position(|m| m.id == e.module)?,
                })
            })
            .collect()
    }

    /// Whether each module, in [`Self::modules`] order, is active in a
    /// context with these resolutions. A module the list does not name is
    /// not active.
    pub fn active(&self, resolutions: &[(ModuleId, Resolution)]) -> Vec<bool> {
        self.modules
            .iter()
            .map(|m| resolutions.iter().any(|(id, r)| *id == m.id && r.active))
            .collect()
    }

    /// The claim set of a timeline whose (account, room) has these
    /// resolutions: `kyubi_core::timeline::claim_set` over the event-type
    /// table (EF-1 to EF-3).
    pub fn claim_set(&self, resolutions: &[(ModuleId, Resolution)]) -> ClaimSet {
        kyubi_core::timeline::claim_set(&self.event_table(), &self.active(resolutions))
    }

    /// Whether a timeline whose filter was built for the gates
    /// `built_with` is built again now that its (account, room) resolves
    /// to `active`, each as [`Self::active`] gives it: the core's
    /// `kyubi_core::timeline::rebuild_due` over the event-type table
    /// (EF-11). Which modules are active may change without it.
    pub fn rebuild_due(&self, built_with: &[bool], active: &[bool]) -> bool {
        kyubi_core::timeline::rebuild_due(&self.event_table(), built_with, active)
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

    /// Every key-group name, with its module: the which-key overlay shows
    /// them after the core's.
    pub fn key_groups(&self) -> &[(ModuleId, KeyGroupSpec)] {
        &self.key_groups
    }

    /// Every key-context identifier a module defines, with its module.
    pub fn key_contexts(&self) -> &[(ModuleId, &'static str)] {
        &self.key_contexts
    }

    /// Every setting group a module listed, with its module.
    pub fn settings(&self) -> &[(ModuleId, &'static SettingGroup)] {
        &self.settings
    }

    /// Every setting key a module reads when an account's client is built,
    /// with its module: a change to one takes effect at the account's next
    /// start.
    pub fn start_settings(&self) -> &[(ModuleId, &'static str)] {
        &self.start_settings
    }

    /// The IDs of the modules whose maturity is `Experimental`: the
    /// settings editor lists their settings under "Experimental"
    /// (features-and-mscs.md, Flag tier).
    pub fn experimental(&self) -> Vec<&'static str> {
        self.modules
            .iter()
            .filter(|m| m.module.gate().maturity == Maturity::Experimental)
            .map(|m| m.id.as_str())
            .collect()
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
        for e in &self.event_names {
            let list = match e.role {
                EventRole::Item => &mut claims.item_types,
                EventRole::Aggregation => &mut claims.aggregation_types,
                EventRole::Hidden => continue,
            };
            list.push((e.module.as_str(), e.name));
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
            .map(|(id, c)| (id.as_str(), c.spec.name))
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
        element: Stateful<Div>,
        resolutions: &[(ModuleId, Resolution)],
        account: &Arc<dyn AccountHandle>,
        room: Option<RoomKey>,
        panel: u64,
    ) -> Stateful<Div> {
        self.install_actions_where(element, resolutions, account, room, panel, |_| true)
    }

    /// As [`Self::install_actions`], for the actions `keep` accepts alone:
    /// a panel that hosts one module's view takes that module's actions
    /// meant for it, and no others.
    pub fn install_actions_where(
        &self,
        mut element: Stateful<Div>,
        resolutions: &[(ModuleId, Resolution)],
        account: &Arc<dyn AccountHandle>,
        room: Option<RoomKey>,
        panel: u64,
        keep: impl Fn(&ActionEntry) -> bool,
    ) -> Stateful<Div> {
        for (id, resolution) in resolutions {
            if !resolution.active {
                continue;
            }
            for action in self.actions.iter().filter(|a| a.module == *id && keep(a)) {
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

/// `list` without the entries at `positions`.
fn keep_at<T>(list: Vec<T>, positions: &[usize]) -> Vec<T> {
    list.into_iter()
        .enumerate()
        .filter(|(at, _)| positions.contains(at))
        .map(|(_, item)| item)
        .collect()
}

impl EventKind {
    /// The kind in the core's types.
    pub fn to_core(self) -> kyubi_core::registry::EventKind {
        use kyubi_core::registry::EventKind as Core;
        match self {
            Self::MessageLike => Core::MessageLike,
            Self::State => Core::State,
            Self::RoomAccountData => Core::RoomAccountData,
            Self::GlobalAccountData => Core::GlobalAccountData,
            Self::ToDevice => Core::ToDevice,
            Self::Ephemeral => Core::Ephemeral,
        }
    }
}

impl EventRole {
    /// The role in the core's types.
    pub fn to_core(self) -> kyubi_core::timeline::EventRole {
        use kyubi_core::timeline::EventRole as Core;
        match self {
            Self::Item => Core::Item,
            Self::Aggregation => Core::Aggregation,
            Self::Hidden => Core::Hidden,
        }
    }
}

impl RendererKey {
    /// The key's slot in the core's types.
    pub fn slot(self) -> RendererSlot {
        match self {
            Self::Content(_) => RendererSlot::Content,
            Self::EventType(_) => RendererSlot::EventType,
            Self::MsgType(_) => RendererSlot::MsgType,
        }
    }

    /// The key's name: the content kind's name, the event type or the
    /// `msgtype`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Content(kind) => kind.name(),
            Self::EventType(name) | Self::MsgType(name) => name,
        }
    }
}
