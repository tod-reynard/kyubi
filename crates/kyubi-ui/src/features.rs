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
//!
//! A module's flag in a room is a room-scope setting, resolved with the
//! room's ID, condition facts and space graph, which only the account
//! actor holds (D54). The watch of a room asks the actor for the room's
//! values of every module flag and `timeline.unsupported_events`; the
//! actor resolves them through the settings store and reports them by
//! `RoomKey` ([`AccountEvent::RoomSettings`]), now, when the room's inputs
//! change and after a settings write. Until a room's values arrive the
//! room has no resolutions, as before its facts arrive: no module is
//! active there on the strength of another scope's value.
//!
//! Each open timeline is built with the claim set of the modules active
//! for its (account, room) (`kyubi_core::timeline::claim_set`, through
//! [`Modules::claim_set`]). When a re-evaluation changes which modules are
//! active in a room whose timeline is open, the timeline is opened again
//! with a new claim set, and the actor builds it again
//! ([features-and-mscs.md, Timeline filter composition](../../docs/features-and-mscs.md#timeline-filter-composition)).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Div, Global, KeyBinding, Stateful, Window};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::Resolution;
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::keys::BindingError;
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, Command};
use kyubi_matrix::account::facts::{RoomFactsData, ServerFactsData};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::room_settings::RoomSettingValues;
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
/// binding fragments of every compiled-in module, after the core defaults
/// and before any user keymap (features-and-mscs.md, Key binding
/// fragments). A fragment acts only where its module's handlers are
/// installed, which is where the core's resolution, flag tier included,
/// says the module is active; elsewhere the key goes on to the next
/// binding or to text input. So a flag that changes needs no rebinding.
/// Call after [`crate::init`].
pub fn install(modules: Modules, cx: &mut App) {
    let modules = Rc::new(modules);
    let mut bindings: Vec<KeyBinding> = Vec::new();
    let mut failures = Vec::new();
    for (_, spec) in modules.bindings() {
        match spec.load(cx) {
            Ok(binding) => bindings.push(binding),
            Err(e) => failures.push((spec.action, e)),
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(BindingFailures(failures));
    cx.set_global(ModulesGlobal(modules));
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
    /// The room-scope settings of each watched room, as its actor resolved
    /// them (D54).
    room_settings: HashMap<RoomKey, RoomSettingValues>,
    /// The account-level resolutions: what services follow.
    account: Vec<(ModuleId, Resolution)>,
    /// Each watched room's resolutions: what panels install handlers by.
    room: HashMap<RoomKey, Vec<(ModuleId, Resolution)>>,
    /// The rooms whose facts the actor was asked to watch.
    watched: BTreeSet<RoomKey>,
    /// Each open timeline's claim set, with which modules were active when
    /// it was made.
    claims: HashMap<RoomKey, (Vec<bool>, TimelineClaims)>,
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

/// The resolved flag of each module for one account, at account scope: the
/// account-level resolution, which starts services. A room's flags come
/// from its actor ([`room_flags`]). A flag that cannot be read counts as
/// off: a failed read is never replaced by a default.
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

    /// Opens `room`'s timeline through account `index`: asks its actor to
    /// stream the timeline with the claim set of the modules active for
    /// the room, and to watch the room's facts, for the types the modules'
    /// room predicates ask about. A room whose facts have not arrived has
    /// no active module yet; its timeline is opened again when they make
    /// one active.
    pub fn open_timeline(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        room: RoomKey,
        cx: &App,
    ) {
        let modules = modules(cx);
        let existing = self
            .gate(index)
            .claims
            .get(&room)
            .map(|(_, claims)| claims.clone());
        let claims = if let Some(claims) = existing {
            claims
        } else {
            let (active, claims) = match &modules {
                Some(modules) => {
                    let resolutions = self.resolutions(index, Some(room));
                    (
                        modules.active(resolutions),
                        TimelineClaims::new(modules.claim_set(resolutions)),
                    )
                }
                None => (Vec::new(), TimelineClaims::none()),
            };
            self.gate(index)
                .claims
                .insert(room, (active, claims.clone()));
            claims
        };
        let _sent = handle.command(Command::OpenTimeline { room, claims });
        let Some(modules) = modules else {
            return;
        };
        if modules.modules().is_empty() || !self.gate(index).watched.insert(room) {
            return;
        }
        let _sent = handle.command(Command::WatchRoomFacts {
            room,
            send: modules.send_types(),
            settings: room_setting_keys(&modules),
        });
    }

    /// Stops watching the rooms no timeline panel shows any more: `shown`
    /// lists the (account index, room) of every open timeline panel, and
    /// `handle` gives an account's handle by index. A stopped room's facts,
    /// resolutions and claim set are dropped, so nothing evaluates it
    /// again; opening it again starts over.
    pub fn keep_rooms(
        &mut self,
        shown: &[(usize, RoomKey)],
        handle: &dyn Fn(usize) -> Option<Arc<dyn AccountHandle>>,
    ) {
        for (index, gate) in self.accounts.iter_mut().enumerate() {
            let open: BTreeSet<RoomKey> = gate
                .watched
                .iter()
                .chain(gate.claims.keys())
                .copied()
                .collect();
            for room in open {
                if shown.contains(&(index, room)) {
                    continue;
                }
                if gate.watched.remove(&room)
                    && let Some(handle) = handle(index)
                {
                    let _sent = handle.command(Command::UnwatchRoomFacts { room });
                }
                gate.rooms.remove(&room);
                gate.room_settings.remove(&room);
                gate.room.remove(&room);
                gate.claims.remove(&room);
            }
        }
    }

    /// Whether module `id` is active for account `index` as a whole, by
    /// its account-level resolution; `None` before the account's server
    /// facts arrived. The settings editor of an account marks a module's
    /// settings "inactive here" by it.
    pub fn account_active(&self, index: usize, id: &str) -> Option<bool> {
        let gate = self.accounts.get(index)?;
        gate.server.as_ref()?;
        Some(
            gate.account
                .iter()
                .any(|(m, r)| m.as_str() == id && r.active),
        )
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
                    self.resolve_room(index, handle, room, cx);
                }
            }
            AccountEvent::RoomFacts { room, facts } => {
                self.gate(index).rooms.insert(*room, facts.clone());
                self.resolve_room(index, handle, *room, cx);
            }
            AccountEvent::RoomSettings { room, values } => {
                self.gate(index).room_settings.insert(*room, values.clone());
                self.resolve_room(index, handle, *room, cx);
            }
            AccountEvent::State(new) => {
                self.maybe_ready(index, handle, *new, cx);
            }
            _ => {}
        }
    }

    /// A setting changed: every account is evaluated again, and every
    /// account with watched rooms asks its actor for their room-scope
    /// values again; each room is evaluated when its answer arrives, and
    /// keeps its resolutions until then. `accounts` gives each account's
    /// `acct-id`, handle and state, by index.
    pub fn settings_changed(
        &mut self,
        accounts: &[(String, Arc<dyn AccountHandle>, AccountState)],
        cx: &mut App,
    ) {
        for (index, (acct, handle, state)) in accounts.iter().enumerate() {
            self.resolve_account(index, acct, handle, *state, cx);
            if self
                .accounts
                .get(index)
                .is_some_and(|g| !g.watched.is_empty())
            {
                let _sent = handle.command(Command::RefreshRoomSettings);
            }
        }
    }

    /// `timeline.unsupported_events` for a timeline panel's room: the
    /// room's own value once its actor resolved it, else the account's,
    /// since the setting governs only how a row looks.
    pub fn unsupported_events(
        &self,
        index: usize,
        room: RoomKey,
        acct: &str,
        cx: &App,
    ) -> UnsupportedEvents {
        let value = self
            .accounts
            .get(index)
            .and_then(|g| g.room_settings.get(&room))
            .and_then(|values| values.get(UNSUPPORTED_EVENTS))
            .and_then(|v| v.as_str().map(str::to_owned));
        match value {
            Some(value) => unsupported_from(Some(&value)),
            None => unsupported_events(acct, cx),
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

    /// Evaluates a watched room once its facts and its room-scope settings
    /// have both arrived; until then it keeps what it had, which for a new
    /// room is nothing.
    fn resolve_room(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        room: RoomKey,
        cx: &mut App,
    ) {
        let Some(modules) = modules(cx) else {
            return;
        };
        let gate = self.gate(index);
        let (Some(server), Some(facts), Some(values)) = (
            gate.server.clone(),
            gate.rooms.get(&room).cloned(),
            gate.room_settings.get(&room).cloned(),
        ) else {
            return;
        };
        let flags = room_flags(&values, &modules);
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
        // An open timeline whose active modules changed is opened again
        // with the new claim set.
        let active = modules.active(&now);
        if let Some((built_with, claims)) = self.gate(index).claims.get_mut(&room)
            && *built_with != active
        {
            *claims = TimelineClaims::new(modules.claim_set(&now));
            *built_with = active;
            let _sent = handle.command(Command::OpenTimeline {
                room,
                claims: claims.clone(),
            });
        }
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

/// The room-scope setting that says how an unsupported event looks.
const UNSUPPORTED_EVENTS: &str = "timeline.unsupported_events";

/// The room-scope settings a room watch asks its actor to resolve: every
/// module's flag and `timeline.unsupported_events`.
fn room_setting_keys(modules: &Modules) -> Vec<String> {
    modules
        .modules()
        .iter()
        .map(|m| m.flag_key.clone())
        .chain(std::iter::once(UNSUPPORTED_EVENTS.to_owned()))
        .collect()
}

/// Each module's flag in a room, from the room's resolved values. A flag
/// the lookup could not resolve counts as off: a failed read is never
/// replaced by a default or by another scope's value.
fn room_flags(values: &RoomSettingValues, modules: &Modules) -> HashMap<ModuleId, bool> {
    modules
        .modules()
        .iter()
        .map(|m| {
            let on = values
                .get(&m.flag_key)
                .is_some_and(|v| v.as_bool() == Some(true));
            (m.id, on)
        })
        .collect()
}

fn unsupported_from(value: Option<&str>) -> UnsupportedEvents {
    match value {
        Some("stub") => UnsupportedEvents::Stub,
        Some("hide") => UnsupportedEvents::Hide,
        _ => UnsupportedEvents::Show,
    }
}

/// The resolved `timeline.unsupported_events` for account `acct`, at
/// account scope; a room's own value comes through
/// [`FeatureState::unsupported_events`]. A value that cannot be read is
/// the default, `show`: the setting governs only how an unsupported event
/// looks, never whether anything is sent.
pub fn unsupported_events(acct: &str, cx: &App) -> UnsupportedEvents {
    let value = cx.try_global::<SettingsGlobal>().and_then(|settings| {
        settings
            .0
            .stack(&SettingsContext::Account {
                account: acct,
                place: Place::Account,
            })
            .and_then(|stack| stack.get(UNSUPPORTED_EVENTS))
            .ok()
            .and_then(|r| r.value.as_str().map(str::to_owned))
    });
    unsupported_from(value.as_deref())
}

#[cfg(test)]
mod tests;
