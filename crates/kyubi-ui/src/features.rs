// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Feature modules in the window
//! ([features-and-mscs.md, The gate](../../docs/features-and-mscs.md#the-gate)).
//!
//! `kyubi` freezes the linked modules into [`Modules`] at startup and
//! installs them with [`install`]. For each account this module keeps the
//! facts the account actor sends, asks `kyubi-core` which modules are
//! active for the account and for each watched room
//! (`kyubi_core::gate::resolve`, through [`Modules::resolve`]), and carries
//! out the answer: it starts and stops the modules' services, calls their
//! hooks, and installs their action handlers on the panels where they are
//! active. It decides nothing itself (D15, D18).
//!
//! The gate is evaluated again when its inputs change, as
//! features-and-mscs.md's *When the gate is re-evaluated* lists: a settings
//! write ([`FeatureState::settings_changed`]), new server facts or room
//! facts from the actor ([`FeatureState::before_event`]). A change of
//! network policy restarts the account, which starts over.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Div, Global, KeyBinding, Stateful, Window};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::Resolution;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::keys::BindingError;
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, Command};
use kyubi_matrix::account::facts::{RoomFactsData, ServerFactsData};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::services::ServiceStart;
use kyubi_settings::store::{Context as SettingsContext, Place};

use crate::settings::SettingsGlobal;

/// The frozen modules, as a GPUI global.
pub struct ModulesGlobal(pub Rc<Modules>);

impl Global for ModulesGlobal {}

/// The default bindings of modules that did not load, by action name, for
/// diagnostics. A fragment that fails to load is left out of the keymap.
#[derive(Debug, Default)]
pub struct BindingFailures(pub Vec<(&'static str, BindingError)>);

impl Global for BindingFailures {}

/// Installs the frozen modules: sets the global and binds the default key
/// binding fragments of every module whose flag is on for the window's
/// profile, after the core defaults and before any user keymap
/// (features-and-mscs.md, Key binding fragments). Call after
/// [`crate::init`] and after the settings global is set.
pub fn install(modules: Modules, cx: &mut App) {
    let modules = Rc::new(modules);
    let mut bindings: Vec<KeyBinding> = Vec::new();
    let mut failures = Vec::new();
    for (id, spec) in modules.bindings() {
        if !window_flag(&modules, *id, cx) {
            continue;
        }
        match spec.load(cx) {
            Ok(binding) => bindings.push(binding),
            Err(e) => failures.push((spec.action, e)),
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(BindingFailures(failures));
    cx.set_global(ModulesGlobal(modules));
}

/// A module's flag for the window's profile: the scope the keymap is
/// bound at. A flag that cannot be read counts as off.
fn window_flag(modules: &Modules, id: ModuleId, cx: &App) -> bool {
    let Some(entry) = modules.get(id.as_str()) else {
        return false;
    };
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return false;
    };
    settings
        .0
        .stack(&SettingsContext::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.get(&entry.flag_key))
        .is_ok_and(|r| r.value.as_bool() == Some(true))
}

/// What the palette does with an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteOffer {
    /// A core action: listed as before.
    Core,
    /// A module's action whose handler is available on the focused path:
    /// listed, with its palette entry's words.
    Module {
        /// The entry's title.
        title: &'static str,
        /// Its description.
        description: &'static str,
    },
    /// A module's action with no handler on the focused path: the module
    /// is inactive there, so it is not listed.
    Unavailable,
}

/// Whether and how the palette lists `name`. Called while the palette
/// opens, before focus moves into it, so availability is the focused
/// panel's.
pub fn palette_offer(name: &str, window: &Window, cx: &App) -> PaletteOffer {
    let Some(entry) = cx
        .try_global::<ModulesGlobal>()
        .and_then(|m| m.0.action(name).cloned())
    else {
        return PaletteOffer::Core;
    };
    match cx.build_action(name, None) {
        Ok(action) if window.is_action_available(action.as_ref(), cx) => PaletteOffer::Module {
            title: entry.palette.title,
            description: entry.palette.description,
        },
        _ => PaletteOffer::Unavailable,
    }
}

/// One account's gate inputs and answers.
#[derive(Default)]
struct AccountGate {
    /// The server facts the actor sent last.
    server: Option<ServerFactsData>,
    /// The facts of each watched room.
    rooms: BTreeMap<RoomKey, RoomFactsData>,
    /// The account-level resolutions: what services follow.
    account: Vec<(ModuleId, Resolution)>,
    /// Each watched room's resolutions: what panels install handlers by.
    room: HashMap<RoomKey, Vec<(ModuleId, Resolution)>>,
    /// Whether `on_ready` has run.
    ready: bool,
}

/// The gate state of a window's accounts, by their index in the
/// workspace's account list.
#[derive(Default)]
pub struct FeatureState {
    accounts: Vec<AccountGate>,
}

fn modules(cx: &App) -> Option<Rc<Modules>> {
    cx.try_global::<ModulesGlobal>().map(|m| Rc::clone(&m.0))
}

/// The resolved flag of each module for one account, at account scope.
/// Room-scope values wait for room contexts in settings lookups (TODO.md,
/// room-scope module flags). A flag that cannot be read counts as off: a
/// failed read is never replaced by a default.
fn flags_for(acct: &str, modules: &Modules, cx: &App) -> HashMap<ModuleId, bool> {
    let mut out = HashMap::new();
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return out;
    };
    let Ok(stack) = settings.0.stack(&SettingsContext::Account {
        account: acct,
        place: Place::Account,
    }) else {
        return out;
    };
    for m in modules.modules() {
        let on = stack
            .get(&m.flag_key)
            .is_ok_and(|r| r.value.as_bool() == Some(true));
        out.insert(m.id, on);
    }
    out
}

/// A module's resolution in an earlier answer, if it had one.
fn previous(before: &[(ModuleId, Resolution)], id: ModuleId) -> Option<Resolution> {
    before.iter().find(|(m, _)| *m == id).map(|(_, r)| *r)
}

impl FeatureState {
    fn gate(&mut self, index: usize) -> &mut AccountGate {
        if self.accounts.len() <= index {
            self.accounts.resize_with(index + 1, AccountGate::default);
        }
        // The resize above makes `index` valid.
        &mut self.accounts[index]
    }

    /// An account started: asks its actor for its server facts, with the
    /// capability keys the modules' gates name.
    pub fn account_added(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        policy: NetworkPolicy,
        cx: &App,
    ) {
        // A new account at this index starts unready.
        *self.gate(index) = AccountGate::default();
        let capabilities = modules(cx).map_or_else(Vec::new, |m| m.capability_keys());
        let _sent = handle.command(Command::RefreshServerFacts {
            policy,
            capabilities,
        });
    }

    /// A timeline of `room` opened: asks the actor to watch the room's
    /// facts, for the types the modules' room predicates ask about.
    pub fn room_opened(handle: &Arc<dyn AccountHandle>, room: RoomKey, cx: &App) {
        let Some(modules) = modules(cx) else {
            return;
        };
        if modules.modules().is_empty() {
            return;
        }
        let _sent = handle.command(Command::WatchRoomFacts {
            room,
            send: modules.send_types(),
        });
    }

    /// Takes what the gate needs from an actor event before the account's
    /// model applies it, and evaluates the gate again when it changed.
    pub fn before_event(
        &mut self,
        index: usize,
        acct: &str,
        handle: &Arc<dyn AccountHandle>,
        state: AccountState,
        event: &AccountEvent,
        cx: &mut App,
    ) {
        match event {
            AccountEvent::ServerFacts(facts) => {
                self.gate(index).server = Some(facts.clone());
                self.resolve_account(index, acct, handle, state, cx);
                // The server tier is part of every room's answer too.
                let rooms: Vec<RoomKey> = self.gate(index).rooms.keys().copied().collect();
                for room in rooms {
                    self.resolve_room(index, acct, handle, room, cx);
                }
            }
            AccountEvent::RoomFacts { room, facts } => {
                self.gate(index).rooms.insert(*room, facts.clone());
                self.resolve_room(index, acct, handle, *room, cx);
            }
            AccountEvent::State(new) => {
                self.maybe_ready(index, handle, *new, cx);
            }
            _ => {}
        }
    }

    /// A setting changed: every account and watched room is evaluated
    /// again. `accounts` gives each account's `acct-id`, handle and state,
    /// by index.
    pub fn settings_changed(
        &mut self,
        accounts: &[(String, Arc<dyn AccountHandle>, AccountState)],
        cx: &mut App,
    ) {
        for (index, (acct, handle, state)) in accounts.iter().enumerate() {
            self.resolve_account(index, acct, handle, *state, cx);
            let rooms: Vec<RoomKey> = self
                .accounts
                .get(index)
                .map_or_else(Vec::new, |g| g.rooms.keys().copied().collect());
            for room in rooms {
                self.resolve_room(index, acct, handle, room, cx);
            }
        }
    }

    /// The resolutions for a panel's context: the room's, once its facts
    /// arrived, else none (a module with a room predicate cannot be judged
    /// without them).
    pub fn resolutions(&self, index: usize, room: Option<RoomKey>) -> &[(ModuleId, Resolution)] {
        let Some(gate) = self.accounts.get(index) else {
            return &[];
        };
        match room {
            Some(room) => gate.room.get(&room).map_or(&[], Vec::as_slice),
            None => &gate.account,
        }
    }

    /// Installs the action handlers of the modules active for a panel's
    /// context on its element.
    pub fn install_actions(
        &self,
        element: Stateful<Div>,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        room: Option<RoomKey>,
        panel: u64,
        cx: &App,
    ) -> Stateful<Div> {
        let Some(modules) = cx.try_global::<ModulesGlobal>() else {
            return element;
        };
        modules
            .0
            .install_actions(element, self.resolutions(index, room), handle, room, panel)
    }

    fn resolve_account(
        &mut self,
        index: usize,
        acct: &str,
        handle: &Arc<dyn AccountHandle>,
        state: AccountState,
        cx: &mut App,
    ) {
        let Some(modules) = modules(cx) else {
            return;
        };
        let Some(server) = self.gate(index).server.clone() else {
            return;
        };
        let flags = flags_for(acct, &modules, cx);
        let now = modules.resolve(
            &mut |m: &ModuleEntry| flags.get(&m.id).copied().unwrap_or(false),
            &server,
            None,
        );
        let before = std::mem::replace(&mut self.gate(index).account, now.clone());
        for (id, resolution) in &now {
            let old = previous(&before, *id);
            if old == Some(*resolution) {
                continue;
            }
            let Some(entry) = modules.get(id.as_str()) else {
                continue;
            };
            let was_active = old.is_some_and(|r| r.active);
            if resolution.active && !was_active && !entry.module.services().is_empty() {
                let _sent = handle.command(Command::StartServices {
                    module: id.as_str(),
                    services: entry
                        .module
                        .services()
                        .iter()
                        .map(|s| ServiceStart {
                            name: s.name,
                            run: s.run,
                        })
                        .collect(),
                });
            }
            if !resolution.active && was_active {
                let _sent = handle.command(Command::StopServices {
                    module: id.as_str(),
                });
            }
            if let Some(hooks) = entry.module.account_hooks() {
                hooks.on_gate_changed(handle.as_ref(), None, *resolution, cx);
            }
        }
        self.maybe_ready(index, handle, state, cx);
    }

    fn resolve_room(
        &mut self,
        index: usize,
        acct: &str,
        handle: &Arc<dyn AccountHandle>,
        room: RoomKey,
        cx: &mut App,
    ) {
        let Some(modules) = modules(cx) else {
            return;
        };
        let gate = self.gate(index);
        let (Some(server), Some(facts)) = (gate.server.clone(), gate.rooms.get(&room).cloned())
        else {
            return;
        };
        let flags = flags_for(acct, &modules, cx);
        let now = modules.resolve(
            &mut |m: &ModuleEntry| flags.get(&m.id).copied().unwrap_or(false),
            &server,
            Some(&facts),
        );
        let before = self
            .gate(index)
            .room
            .insert(room, now.clone())
            .unwrap_or_default();
        for (id, resolution) in &now {
            if previous(&before, *id) == Some(*resolution) {
                continue;
            }
            if let Some(hooks) = modules
                .get(id.as_str())
                .and_then(|e| e.module.account_hooks())
            {
                hooks.on_gate_changed(handle.as_ref(), Some(room), *resolution, cx);
            }
        }
    }

    /// Runs every module's `on_ready` once, when the account has both its
    /// first account-level resolution and a first sync response.
    fn maybe_ready(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        state: AccountState,
        cx: &mut App,
    ) {
        let gate = self.gate(index);
        if gate.ready || gate.server.is_none() || state != AccountState::Syncing {
            return;
        }
        gate.ready = true;
        let Some(modules) = modules(cx) else {
            return;
        };
        for entry in modules.modules() {
            if let Some(hooks) = entry.module.account_hooks() {
                hooks.on_ready(handle.as_ref(), cx);
            }
        }
    }
}

#[cfg(test)]
mod tests;
