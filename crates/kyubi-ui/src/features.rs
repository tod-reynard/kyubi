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
//! values of every module flag, of the `timeline` settings and of
//! `writing.composer.markdown`; the actor resolves them through the settings store
//! and reports them by `RoomKey` ([`AccountEvent::RoomSettings`]), now, when the room's inputs
//! change and after a settings write. Until a room's values arrive the
//! room has no resolutions, as before its facts arrive: no module is
//! active there on the strength of another scope's value. An answer for a
//! room the account does not watch, such as one the actor sent before it
//! heard that no panel shows the room any more, is dropped whole, as the
//! core's `answer_kept` says (GT-17): nothing is kept for an unwatched
//! room.
//!
//! Each open timeline is built with the claim set of the modules active
//! for its (account, room) (`kyubi_core::timeline::claim_set`, through
//! [`Modules::claim_set`]). When a re-evaluation changes which modules are
//! active in a room whose timeline is open, the timeline is opened again
//! with a new claim set, and the actor builds it again
//! ([features-and-mscs.md, Timeline filter composition](../../docs/features-and-mscs.md#timeline-filter-composition)).
//!
//! The Labs view ([`diagnostics`]) shows, for each account, every
//! module with its account-level resolution and the last status word each
//! of its services reported (`AccountEvent::ServiceStatus`), which this
//! module keeps until the services stop. Whether a word counts when it
//! arrives is the core's `status_counts` (GT-15): a word that was on its
//! way when the services stopped is dropped.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Div, Global, KeyBinding, KeyBindingContextPredicate, Stateful, Window};
use kyubi_core::animation::AnimatedImages;
use kyubi_core::changes::{DeletedBy, DeletedShown, Deletion, Look, LookRead, deleted_look, look};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{
    Arrivals, FlagRead, GateScope, Resolution, ShownRoom, answer_kept, flag_value, gate_change,
    ready_step, room_ready, rooms_dropped, status_counts,
};
use kyubi_core::renderer::{UnsupportedEvents, UnsupportedRead};
use kyubi_core::switch::{offered_in_room, switch_value};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::keys::BindingError;
use kyubi_feature_api::registry::{CoreDefaults, ModuleEntry, Modules};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, Command};
use kyubi_matrix::account::changes::{Change, Deleter, What};
use kyubi_matrix::account::facts::{RoomFactsData, ServerFactsData};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::{LookupFor, RoomSettingValues};
use kyubi_matrix::account::room_upgrade::Linked;
use kyubi_matrix::account::rows::{RoomKey, RowThread, TimelineRow};
use kyubi_matrix::account::send_as::MARKDOWN;
use kyubi_matrix::account::services::ServiceStart;
use kyubi_matrix::log_events;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::Keymap;
use kyubi_settings::store::{Context as SettingsContext, Place};

use crate::paste_check::PASTE_CHECK;
use crate::settings::SettingsGlobal;
use crate::workspace::link_settings::{LEAVE_UNASKED, OPEN_WITH};
use crate::workspace::{NOTIFY_ON_REPLY, SEND_KEY};

pub mod diagnostics;

/// The Labs view's action
/// ([features-and-mscs.md, The gate](../../docs/features-and-mscs.md#the-gate)).
pub mod actions {
    gpui::actions!(
        features,
        [
            /// Open the Labs view: each account's feature modules,
            /// whether each is active for the account and why, and what
            /// its services last reported.
            Open,
        ]
    );
}

/// The frozen modules, as a GPUI global.
pub struct ModulesGlobal(pub Rc<Modules>);

impl Global for ModulesGlobal {}

/// The default bindings of modules that did not load, by action name, for
/// diagnostics. A fragment that fails to load is left out of the keymap.
#[derive(Debug, Default)]
pub struct BindingFailures(pub Vec<(&'static str, BindingError)>);

impl Global for BindingFailures {}

/// The keymap whose defaults [`crate::keymap::bind_preset`] bound.
pub(crate) struct InForce(pub(crate) Keymap);

impl Global for InForce {}

/// The key-group names the modules contribute, after the core's: each
/// prefix spelled for this OS as the which-key overlay spells pending
/// keystrokes, in module order; and, by group name, the groups whose
/// prefix did not parse, which the overlay leaves out
/// (ui-and-keyboard.md, Feature-module bindings).
#[derive(Debug, Default)]
pub struct ModuleKeyGroups {
    /// Each group's prefix and name.
    pub groups: Vec<(Vec<String>, &'static str)>,
    /// The groups left out, by name, with why.
    pub failures: Vec<(&'static str, BindingError)>,
}

impl Global for ModuleKeyGroups {}

/// The core's own slash commands and the default bindings of `keys`,
/// each as the core writes it: what [`Modules::check`] passes to the
/// core's duplicate check ahead of every module's registrations, so that a
/// module that registers one of them again is reported
/// (features-and-mscs.md, Composer slash commands and Key binding
/// fragments).
pub fn core_defaults(keys: impl Into<Keymap>) -> CoreDefaults {
    CoreDefaults {
        commands: crate::workspace::own_command_names(),
        bindings: crate::keymap::texts(keys),
    }
}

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
///
/// # Errors
///
/// When a module's gate and flag disagree, or when the core refuses.
pub fn linked(debug_build: bool, keys: impl Into<Keymap>) -> Result<Modules, String> {
    let keys = keys.into();
    let modules = Modules::collect().for_keys(keys);
    // Each module's gate and flag agree with the rules (RG-9, RG-10), or
    // kyubi does not start.
    modules
        .check_declarations()
        .map_err(|undeclared| undeclared.to_string())?;
    let checked = modules
        .check(&core_defaults(keys), debug_build)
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

/// Installs the frozen modules: sets the global, binds the default key
/// binding fragments of every compiled-in module, after the core defaults
/// and before any user keymap (features-and-mscs.md, Key binding
/// fragments), and spells the modules' key-group prefixes for the
/// which-key overlay ([`ModuleKeyGroups`]). A fragment that is not of the
/// keymap in force is left out (D564). One that is acts only where its module's handlers are
/// installed, which is where the core's resolution, flag tier included,
/// says the module is active; elsewhere the key goes on to the next
/// binding or to text input. So a flag that changes needs no rebinding.
/// Call after [`crate::init`].
pub fn install(modules: Modules, cx: &mut App) {
    let modules = Rc::new(match cx.try_global::<InForce>() {
        Some(keys) => modules.for_keys(keys.0),
        None => modules,
    });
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
    let os = cx.platform_info().os;
    let mut groups = ModuleKeyGroups::default();
    for (_, spec) in modules.key_groups() {
        match spec.prefix(os) {
            Ok(prefix) => groups.groups.push((prefix, spec.name)),
            Err(e) => groups.failures.push((spec.name, e)),
        }
    }
    cx.set_global(groups);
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
        /// The group it is listed under.
        category: &'static str,
    },
    /// A module's action with no handler on the focused path, or meant for
    /// another panel or another state of this one: it is not listed.
    Unavailable,
}

/// The feature modules' actions that kyubi's own views press by name: a
/// button of a module that is not linked is left out, so a wrong name here
/// or there would only make a button vanish. The app's tests check that
/// every one is registered.
pub const PRESSED_BY_NAME: [&str; 18] = [
    "polls::Create",
    "spaces::CancelEdit",
    "spaces::CancelJoin",
    "spaces::CancelLeave",
    "spaces::ClosePreview",
    "spaces::ConfirmEdit",
    "spaces::ConfirmJoin",
    "spaces::ConfirmLeave",
    "spaces::LoadMore",
    "spaces::NextEditor",
    "spaces::ToggleLeaveRoom",
    "threads::FocusParent",
    "threads::LoadMore",
    "threads::MarkRead",
    "threads::Open",
    "threads::OpenList",
    "threads::ToggleFilter",
    "threads::ToggleSubscription",
];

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
    let meant = KeyBindingContextPredicate::parse(entry.palette.when)
        .is_ok_and(|when| when.depth_of(&window.context_stack()).is_some());
    match cx.build_action(name, None) {
        Ok(action) if meant && window.is_action_available(action.as_ref(), cx) => {
            PaletteOffer::Module {
                title: entry.palette.title,
                description: entry.palette.description,
                category: entry.palette.category,
            }
        }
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
    /// The same settings for the room's threads, where `[thread]` blocks
    /// hold; kept and dropped with `room_settings`.
    thread_settings: HashMap<RoomKey, RoomSettingValues>,
    /// The rooms of `room_settings` whose values were resolved before a
    /// setting last changed. An actor that rests or is gone answers late or
    /// never, so they may be out of date for long.
    stale: BTreeSet<RoomKey>,
    /// The account-level resolutions: what services follow.
    account: Vec<(ModuleId, Resolution)>,
    /// Each watched room's resolutions: what panels install handlers by.
    room: HashMap<RoomKey, Vec<(ModuleId, Resolution)>>,
    /// The rooms whose facts the actor was asked to watch.
    watched: BTreeSet<RoomKey>,
    /// Each open timeline's claim set, with which modules were active when
    /// it was made: the gates the timeline's filter was built with.
    claims: HashMap<RoomKey, (Vec<bool>, TimelineClaims)>,
    /// The status word each running service reported last, by (module,
    /// service): what the Labs view shows. A module's are dropped when
    /// its services are stopped, and one that arrives while they do not run
    /// is not kept (GT-15).
    services: BTreeMap<(&'static str, &'static str), &'static str>,
    /// Whether `on_ready` has run.
    ready: bool,
    /// Whether the account has an actor that was told none of the
    /// resolutions held here: the next ones are to it as the first.
    restarted: bool,
}

impl AccountGate {
    /// Whether an answer of the account's actor for `room`, its facts or
    /// its room-scope settings, is kept. The core decides from the rooms
    /// watched now (GT-17); asked before anything of the answer is stored.
    fn keeps_answer(&self, room: RoomKey) -> bool {
        let watched: Vec<u64> = self.watched.iter().map(|r| r.0).collect();
        answer_kept(room.0, &watched)
    }
}

/// One module's line in the Labs view, for one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureLine {
    /// The module's ID.
    pub module: &'static str,
    /// Its title.
    pub title: &'static str,
    /// Whether it is an experiment with a switch, `labs.<id>`.
    pub switch: bool,
    /// Its account-level resolution; `None` before the account's server
    /// facts arrived, when nothing is resolved yet.
    pub resolution: Option<Resolution>,
    /// Each of its services that reported a status, with the status word
    /// it reported last, by service name.
    pub services: Vec<(&'static str, &'static str)>,
}

/// The gate state of a window's accounts, by their index in the
/// workspace's account list.
#[derive(Default)]
pub struct FeatureState {
    accounts: Vec<AccountGate>,
    /// The timelines asked to be built again since the workspace last took
    /// them ([`Self::take_rebuilt`]), by (account index, room).
    rebuilt: Vec<(usize, RoomKey)>,
    /// The accounts whose resolutions changed since the workspace last took
    /// them ([`Self::take_moved`]).
    moved: Vec<usize>,
}

fn modules(cx: &App) -> Option<Rc<Modules>> {
    cx.try_global::<ModulesGlobal>().map(|m| Rc::clone(&m.0))
}

/// What reading a flag gave, as the core's `flag_value` takes it (GT-8):
/// the boolean a value holds, a value that is no boolean, or nothing.
fn flag_read(value: Option<&serde_json::Value>) -> FlagRead {
    match value {
        Some(value) => value
            .as_bool()
            .map_or(FlagRead::NotBoolean, FlagRead::Value),
        None => FlagRead::Unresolved,
    }
}

/// The resolved flag of each module for one account, at account scope: the
/// account-level resolution, which starts services. A room's flags come
/// from its actor ([`room_flags`]). Whether a read counts as on is the
/// core's `switch_value` (SW-1): a flag that cannot be read is off, never a
/// default, and a module without one is on.
fn flags_for(acct: &str, modules: &Modules, cx: &App) -> HashMap<ModuleId, bool> {
    let stack = cx.try_global::<SettingsGlobal>().and_then(|settings| {
        settings
            .0
            .stack(&SettingsContext::Account {
                account: acct,
                place: Place::Account,
            })
            .ok()
    });
    modules
        .modules()
        .iter()
        .map(|m| {
            let resolved = stack
                .as_ref()
                .zip(m.flag_key.as_deref())
                .and_then(|(s, key)| s.get(key).ok());
            let read = flag_read(resolved.as_ref().map(|r| &r.value));
            (m.id, switch_value(m.flag_key.is_some(), read))
        })
        .collect()
}

/// An account's index in the workspace's account list, as the number the
/// core's `rooms_dropped` takes for it: one number per index, the same in
/// the shown pairs and in the call. An index past `u64` cannot occur.
fn account_number(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

/// A module's resolution in an answer the account holds, if it has one.
fn previous(before: &[(ModuleId, Resolution)], id: ModuleId) -> Option<Resolution> {
    before.iter().find(|(m, _)| *m == id).map(|(_, r)| *r)
}

/// Whether a module has background services: what the core's `gate_change`
/// (GT-11) and `status_counts` (GT-15) both ask of it.
fn has_services(entry: &ModuleEntry) -> bool {
    !entry.module.services().is_empty()
}

impl FeatureState {
    fn gate(&mut self, index: usize) -> &mut AccountGate {
        if self.accounts.len() <= index {
            self.accounts.resize_with(index + 1, AccountGate::default);
        }
        // The resize above makes `index` valid.
        &mut self.accounts[index]
    }

    /// The account at `index` was removed, its run finished: its gate state
    /// is dropped, and every module's `on_removed` hook runs once, whether
    /// or not the module was active for it (features-and-mscs.md, Account
    /// lifecycle hooks).
    pub fn account_removed(&mut self, index: usize, acct: AcctId, cx: &mut App) {
        if let Some(gate) = self.accounts.get_mut(index) {
            *gate = AccountGate::default();
        }
        let Some(modules) = modules(cx) else {
            return;
        };
        for entry in modules.modules() {
            if let Some(hooks) = entry.module.account_hooks() {
                hooks.on_removed(acct, cx);
            }
        }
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

    /// Account `index` goes on in place with another actor (D541), which
    /// was asked for nothing yet: it is asked for the server's facts, and
    /// told of every module that is on once they are here. What was resolved
    /// stands until then, so that no panel closes for it.
    pub fn account_again(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        policy: NetworkPolicy,
        cx: &App,
    ) {
        let gate = self.gate(index);
        gate.server = None;
        gate.watched.clear();
        gate.services.clear();
        gate.ready = false;
        gate.restarted = true;
        let capabilities = modules(cx).map_or_else(Vec::new, |m| m.capability_keys());
        let _sent = handle.command(Command::RefreshServerFacts {
            policy,
            capabilities,
        });
    }

    /// The rooms whose timeline account `index` was asked to open.
    pub fn opened(&self, index: usize) -> Vec<RoomKey> {
        self.accounts
            .get(index)
            .map_or_else(Vec::new, |gate| gate.claims.keys().copied().collect())
    }

    /// Opens `room`'s timeline through account `index`: asks its actor to
    /// stream the timeline with the claim set of the modules active for
    /// the room, and to watch the room's facts, for the types the modules'
    /// room predicates ask about. A room whose facts have not arrived has
    /// no active module yet; its timeline is opened again when they make
    /// one active. The rows are those of the account's store: the caller
    /// has the workspace's queue say when the homeserver is asked
    /// (`workspace/page_turns.rs`).
    pub(crate) fn open_timeline(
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

    /// The timelines asked to be built again since the last call, by
    /// (account index, room): their rows come back with new keys, and their
    /// panels page them with a new watch (verification.md §36).
    pub fn take_rebuilt(&mut self) -> Vec<(usize, RoomKey)> {
        std::mem::take(&mut self.rebuilt)
    }

    /// The accounts whose modules came or went since the last call, for the
    /// whole account where it has an open timeline, or for a room. The actor
    /// may have built timelines again (`ThreadCommand::HideThreaded`), or
    /// show polls whose votes it lacks (`PollCommand::Room`), and is to be
    /// told when to ask for what is missing (`Command::FetchTimelines`).
    pub fn take_moved(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.moved)
    }

    /// Drops the rooms no panel shows any more: `shown` lists the (account
    /// index, room) of every open panel that shows a room (timeline, thread
    /// and thread-list panels), and `handle` gives an account's handle by
    /// index. Which rooms are dropped, and what each drop does, is the
    /// core's `rooms_dropped` (GT-14), asked once for each account with the
    /// rooms it watches, the rooms whose live timeline it opened and the
    /// rooms that have resolutions: a watched room's watch ends, the
    /// modules' `on_room_dropped` hooks hear of a room that had
    /// resolutions, and the actor closes the live timeline of a room it
    /// opened. A dropped room's facts, room-scope settings, resolutions and
    /// claim set are forgotten, also for an account whose handle is gone,
    /// so nothing evaluates it again; opening it again starts over.
    ///
    /// Answers the accounts that had a timeline closed, whose room
    /// subscriptions are to follow (`Command::FetchTimelines`).
    pub fn keep_rooms(
        &mut self,
        shown: &[(usize, RoomKey)],
        handle: &dyn Fn(usize) -> Option<Arc<dyn AccountHandle>>,
        cx: &mut App,
    ) -> Vec<usize> {
        let mut closed = Vec::new();
        let modules = modules(cx);
        let shown: Vec<ShownRoom> = shown
            .iter()
            .map(|(index, room)| ShownRoom {
                account: account_number(*index),
                room: room.0,
            })
            .collect();
        for (index, gate) in self.accounts.iter_mut().enumerate() {
            let watched: Vec<u64> = gate.watched.iter().map(|r| r.0).collect();
            let claimed: Vec<u64> = gate.claims.keys().map(|r| r.0).collect();
            let resolved: Vec<u64> = gate.room.keys().map(|r| r.0).collect();
            let drops = rooms_dropped(account_number(index), &shown, &watched, &claimed, &resolved);
            for drop in drops {
                let room = RoomKey(drop.room);
                gate.watched.remove(&room);
                gate.rooms.remove(&room);
                gate.room_settings.remove(&room);
                gate.thread_settings.remove(&room);
                gate.stale.remove(&room);
                gate.room.remove(&room);
                gate.claims.remove(&room);
                let Some(handle) = handle(index) else {
                    continue;
                };
                if drop.unwatch {
                    let _sent = handle.command(Command::UnwatchRoomFacts { room });
                }
                if drop.tell_hooks
                    && let Some(modules) = &modules
                {
                    for entry in modules.modules() {
                        if let Some(hooks) = entry.module.account_hooks() {
                            hooks.on_room_dropped(handle.as_ref(), room, cx);
                        }
                    }
                }
                // A room with a claim set had its live timeline opened
                // through `open_timeline`: the actor closes it, and the
                // room's subscription with it once it is told to fetch.
                if drop.close {
                    let _sent = handle.command(Command::CloseTimeline { room });
                    if closed.last() != Some(&index) {
                        closed.push(index);
                    }
                }
            }
        }
        closed
    }

    /// Every module's line in the Labs view for account `index`, in
    /// module order: its account-level resolution, or none before the
    /// account's server facts arrived, and its services' last statuses.
    pub fn lines(&self, index: usize, cx: &App) -> Vec<FeatureLine> {
        let Some(modules) = modules(cx) else {
            return Vec::new();
        };
        let gate = self.accounts.get(index);
        let resolved = gate.is_some_and(|g| g.server.is_some());
        modules
            .modules()
            .iter()
            .map(|entry| {
                let id = entry.id.as_str();
                FeatureLine {
                    module: id,
                    title: entry.module.info().title,
                    switch: entry.flag_key.is_some(),
                    resolution: gate
                        .filter(|_| resolved)
                        .and_then(|g| previous(&g.account, entry.id)),
                    services: gate.map_or_default(|g| {
                        g.services
                            .iter()
                            .filter(|((m, _), _)| *m == id)
                            .map(|((_, service), status)| (*service, *status))
                            .collect()
                    }),
                }
            })
            .collect()
    }

    /// Sets account `index`'s account-level resolutions and marks its
    /// server facts as arrived, as the gate would have resolved them: for
    /// view tests of the Labs view.
    #[cfg(test)]
    pub(crate) fn set_account_resolutions(
        &mut self,
        index: usize,
        server: ServerFactsData,
        resolutions: Vec<(ModuleId, Resolution)>,
    ) {
        let gate = self.gate(index);
        gate.server = Some(server);
        gate.account = resolutions;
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

    /// Whether what module `id` shows in `room`, beyond acting there, is
    /// offered to account `index`: the core's answer from the account's
    /// resolution and the room's (SW-2). Whether the room lets the account
    /// act does not matter to it; a switch set off for the room does.
    pub fn offered(&self, index: usize, room: RoomKey, id: &str) -> bool {
        let of = |answers: &[(ModuleId, Resolution)]| {
            answers
                .iter()
                .find(|(m, _)| m.as_str() == id)
                .map(|(_, r)| *r)
        };
        offered_in_room(
            of(self.resolutions(index, None)),
            of(self.resolutions(index, Some(room))),
        )
    }

    /// Takes what the gate needs from an actor event before the account's
    /// model applies it, and evaluates the gate again when it changed. A
    /// room's facts and settings are taken only while the room is watched.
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
                let gate = self.gate(index);
                if gate.keeps_answer(*room) {
                    gate.rooms.insert(*room, facts.clone());
                    self.resolve_room(index, handle, *room, cx);
                }
            }
            AccountEvent::RoomSettings {
                room,
                values,
                in_thread,
            } => {
                let gate = self.gate(index);
                if gate.keeps_answer(*room) {
                    debug_assert!(
                        only_asked_for(values, cx) && only_asked_for(in_thread, cx),
                        "a room's answer holds a setting that no watch asks for",
                    );
                    gate.room_settings.insert(*room, values.clone());
                    gate.thread_settings.insert(*room, in_thread.clone());
                    gate.stale.remove(room);
                    self.resolve_room(index, handle, *room, cx);
                }
            }
            AccountEvent::State(new) => {
                self.maybe_ready(index, handle, *new, cx);
            }
            // A written-out word, never data (`ServiceCtx::report`): kept
            // for the Labs view while it counts, which is the core's to
            // say (GT-15) from the module's account-level resolution now. A
            // module the registry does not hold has neither a resolution
            // nor services.
            AccountEvent::ServiceStatus {
                module,
                service,
                status,
            } => {
                let modules = modules(cx);
                let entry = modules.as_ref().and_then(|m| m.get(module));
                let gate = self.gate(index);
                let resolution = entry.and_then(|e| previous(&gate.account, e.id));
                if status_counts(resolution, entry.is_some_and(has_services)) {
                    gate.services.insert((*module, *service), *status);
                }
            }
            _ => {}
        }
    }

    /// A setting changed: every account is evaluated again, and asks its
    /// actor for the values of its watched rooms and its spaces again; each
    /// room is evaluated when its answer arrives, and
    /// keeps its resolutions until then. `accounts` gives each account's
    /// `acct-id`, handle and state, by index.
    pub fn settings_changed(
        &mut self,
        accounts: &[(String, Arc<dyn AccountHandle>, AccountState)],
        cx: &mut App,
    ) {
        for (index, (acct, handle, state)) in accounts.iter().enumerate() {
            self.resolve_account(index, acct, handle, *state, cx);
            let gate = self.gate(index);
            gate.stale = gate.room_settings.keys().copied().collect();
            let _sent = handle.command(Command::RefreshRoomSettings);
        }
    }

    /// A watched room's settings as its actor resolved them, for the room's
    /// own panels or for its threads'.
    fn settings_for(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
    ) -> Option<&RoomSettingValues> {
        let gate = self.accounts.get(index)?;
        match target {
            LookupFor::Room => gate.room_settings.get(&room),
            LookupFor::Thread => gate.thread_settings.get(&room),
        }
    }

    /// `messages.timeline.unsupported_events` for a panel of a room or a thread: the
    /// room's own value once its actor resolved it, else the account's,
    /// since the setting governs only how a row looks.
    pub fn unsupported_events(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
        acct: &str,
        cx: &App,
    ) -> UnsupportedEvents {
        let room = self
            .settings_for(index, room, target)
            .and_then(|values| values.get(UNSUPPORTED_EVENTS))
            .and_then(serde_json::Value::as_str);
        // The room's value when it was read, else the account's: the core
        // decides (RN-11).
        kyubi_core::renderer::unsupported_events(
            unsupported_read(room),
            account_unsupported_read(acct, cx),
        )
    }

    /// Where a watched room leads: the one that replaced it, and the one it
    /// replaced (D1266).
    pub fn linked(&self, index: usize, room: RoomKey) -> Option<&Linked> {
        Some(&self.accounts.get(index)?.rooms.get(&room)?.linked)
    }

    /// `messages.media.animated_images` for a room, as its actor resolved it for a
    /// panel of the room or of a thread in it: `None` while it has not, or
    /// where it could not be read.
    pub fn animated_images(&self, index: usize, room: RoomKey) -> Option<AnimatedImages> {
        let value = [LookupFor::Room, LookupFor::Thread]
            .into_iter()
            .find_map(|target| self.room_value(index, room, target, ANIMATED_IMAGES))?;
        match value.as_str()? {
            "always" => Some(AnimatedImages::Always),
            "hover" => Some(AnimatedImages::Hover),
            "never" => Some(AnimatedImages::Never),
            _ => None,
        }
    }

    /// How the room's timeline or its threads show changes of the room and
    /// deleted messages (D1030, D1033): what reading the settings gave for
    /// the room, once its actor resolved them, and for the account, since
    /// they govern only how a row looks.
    pub(crate) fn looks(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
        acct: &str,
        cx: &App,
    ) -> Looks {
        let of_room = |key: &str| self.room_value(index, room, target, key).cloned();
        let of_account = |key: &str| account_value(acct, key, cx);
        Looks {
            room: LookValues::read(of_room),
            account: LookValues::read(of_account),
        }
    }

    /// Whether `writing.composer.markdown` is on for a room or its threads, so that its composer
    /// colours Markdown (D180). As for a module's flag, a value its actor has
    /// not resolved is off (GT-8): the actor reads the setting again at each
    /// send and sends nothing when it cannot, so no default stands in here.
    pub fn composer_markdown(&self, index: usize, room: RoomKey, target: LookupFor) -> bool {
        flag_value(flag_read(self.room_value(index, room, target, MARKDOWN)))
    }

    /// Whether `writing.composer.read_only` is on for a room or a thread of it, so
    /// that its panels say so in place of the composer (D350). A value its
    /// actor has not resolved shows the composer; the actor refuses what is
    /// sent from it for as long as it cannot read the setting.
    pub fn read_only(&self, index: usize, room: RoomKey, target: LookupFor) -> bool {
        flag_value(flag_read(self.room_value(index, room, target, READ_ONLY)))
    }

    /// The value of the room-scope setting `key` as account `index`'s actor
    /// last resolved it for `room`, or for a thread of it: one of
    /// `room_setting_keys`.
    pub fn room_value(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
        key: &str,
    ) -> Option<&serde_json::Value> {
        self.settings_for(index, room, target)
            .and_then(|values| values.get(key))
    }

    /// Whether the actor that answers for `room` has not resolved `key` there,
    /// or in a thread of it: not yet, or not at all.
    pub fn lacks_room_value(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
        key: &str,
    ) -> bool {
        let gate = self.accounts.get(index);
        gate.is_some_and(|gate| gate.watched.contains(&room))
            && self.room_value(index, room, target, key).is_none()
    }

    /// Whether [`Self::composer_markdown`] says what `room` of account
    /// `index` has: its settings have been read, or nothing reads them,
    /// since the room is not watched.
    pub fn knows_room_settings(&self, index: usize, room: RoomKey) -> bool {
        self.accounts.get(index).is_none_or(|gate| {
            gate.room_settings.contains_key(&room) || !gate.watched.contains(&room)
        })
    }

    /// [`Self::room_value`] where no setting has changed since it was
    /// resolved, for what must not go on by a consent that was taken back:
    /// an account that is paused answers only once it runs again.
    pub fn current_room_value(
        &self,
        index: usize,
        room: RoomKey,
        target: LookupFor,
        key: &str,
    ) -> Option<&serde_json::Value> {
        let gate = self.accounts.get(index)?;
        (!gate.stale.contains(&room))
            .then(|| self.room_value(index, room, target, key))
            .flatten()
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

    /// Has account `index` keep what its actor says of `room`, as opening
    /// its timeline does where there are modules.
    #[cfg(test)]
    pub(crate) fn watch(&mut self, index: usize, room: RoomKey) {
        self.gate(index).watched.insert(room);
    }

    /// Sets account `index`'s resolutions for `room`, as the gate would
    /// have resolved them: for view tests of what a module's handlers do,
    /// without the server facts and settings the gate reads.
    #[cfg(test)]
    pub(crate) fn set_room_resolutions(
        &mut self,
        index: usize,
        room: RoomKey,
        resolutions: Vec<(ModuleId, Resolution)>,
    ) {
        while self.accounts.len() <= index {
            self.accounts.push(AccountGate::default());
        }
        if let Some(gate) = self.accounts.get_mut(index) {
            gate.room.insert(room, resolutions);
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
        let now = modules.resolve(&mut |m: &ModuleEntry| flag_of(&flags, m), &server, None);
        let gate = self.gate(index);
        let held = std::mem::replace(&mut gate.account, now.clone());
        let before = if std::mem::take(&mut gate.restarted) {
            Vec::new()
        } else {
            held
        };
        for (id, resolution) in &now {
            let Some(entry) = modules.get(id.as_str()) else {
                continue;
            };
            // What the new resolution does is the core's (GT-11): services
            // follow the account-level resolution, and the hook hears of
            // every change.
            let change = gate_change(
                GateScope::Account,
                previous(&before, *id),
                *resolution,
                has_services(entry),
            );
            if change.start_services {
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
            if change.stop_services {
                let _sent = handle.command(Command::StopServices {
                    module: id.as_str(),
                });
                // A stopped service's last word no longer says anything.
                self.gate(index)
                    .services
                    .retain(|(module, _), _| *module != id.as_str());
            }
            if change.notify
                && let Some(hooks) = entry.module.account_hooks()
            {
                hooks.on_gate_changed(handle.as_ref(), None, *resolution, cx);
                if !self.gate(index).claims.is_empty() && self.moved.last() != Some(&index) {
                    self.moved.push(index);
                }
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
        // Whether the room is evaluated yet is the core's (GT-9): once its
        // server facts, room facts and room settings have all arrived.
        let arrived = Arrivals {
            server: gate.server.is_some(),
            room: gate.rooms.contains_key(&room),
            settings: gate.room_settings.contains_key(&room),
        };
        if !room_ready(arrived) {
            return;
        }
        let (Some(server), Some(facts), Some(values)) = (
            gate.server.clone(),
            gate.rooms.get(&room).cloned(),
            gate.room_settings.get(&room).cloned(),
        ) else {
            return;
        };
        let flags = room_flags(&values, &modules);
        let now = modules.resolve(
            &mut |m: &ModuleEntry| flag_of(&flags, m),
            &server,
            Some(&facts),
        );
        let before = self
            .gate(index)
            .room
            .insert(room, now.clone())
            .unwrap_or_default();
        // An open timeline is built again only when the filter it was
        // built with would answer differently under the new gates, which
        // is the core's to say (EF-11). The active modules may change
        // without that; the timeline then keeps the claim set it has.
        let active = modules.active(&now);
        if let Some((built_with, claims)) = self.gate(index).claims.get_mut(&room)
            && modules.rebuild_due(built_with, &active)
        {
            *claims = TimelineClaims::new(modules.claim_set(&now));
            *built_with = active;
            let _sent = handle.command(Command::OpenTimeline {
                room,
                claims: claims.clone(),
            });
            self.rebuilt.push((index, room));
        }
        for (id, resolution) in &now {
            // A room's resolution starts and stops nothing; its hook hears
            // of every change (GT-11).
            let change = gate_change(GateScope::Room, previous(&before, *id), *resolution, false);
            if !change.notify {
                continue;
            }
            if let Some(hooks) = modules
                .get(id.as_str())
                .and_then(|e| e.module.account_hooks())
            {
                hooks.on_gate_changed(handle.as_ref(), Some(room), *resolution, cx);
                // What the module shows of the room now may be missing.
                if self.moved.last() != Some(&index) {
                    self.moved.push(index);
                }
            }
        }
    }

    /// Runs every module's `on_ready` once, when the account has its first
    /// account-level resolution and its sync runs.
    fn maybe_ready(
        &mut self,
        index: usize,
        handle: &Arc<dyn AccountHandle>,
        state: AccountState,
        cx: &mut App,
    ) {
        let gate = self.gate(index);
        // When the hooks run is the core's (GT-12): once, at the first
        // step where the account is resolved and syncing.
        let step = ready_step(
            gate.ready,
            gate.server.is_some(),
            state == AccountState::Syncing,
        );
        gate.ready = step.ready;
        if !step.run_hooks {
            return;
        }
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
const UNSUPPORTED_EVENTS: &str = "messages.timeline.unsupported_events";
/// The one that lists the user's quick reactions (D515).
pub(crate) const QUICK_REACTIONS: &str = "messages.reactions.quick";
/// And how many of the most used stand behind them.
pub(crate) const MOST_USED: &str = "messages.reactions.most_used";
/// Whether the composer checks spelling (D1384).
pub(crate) const SPELLCHECK: &str = "writing.spelling.enabled";
/// And in which languages.
pub(crate) const SPELLING_LANGUAGES: &str = "writing.spelling.languages";

/// The room-scope setting that says when animated pictures play (D750).
const ANIMATED_IMAGES: &str = "messages.media.animated_images";

/// The room-scope setting that says whether joins, leaves and the like are
/// shown.
const MEMBERSHIP: &str = "messages.timeline.show_membership_events";

/// The room-scope setting that gives a type of state event its look.
const BY_TYPE: &str = "messages.timeline.event_visibility";

/// The room-scope setting that says which deleted messages leave a line.
const DELETED: &str = "messages.timeline.show_deleted_messages";

/// The settings [`Looks`] reads.
const ROW_LOOKS: [&str; 3] = [MEMBERSHIP, BY_TYPE, DELETED];

/// How a room's timeline shows changes of the room and deleted messages, as
/// the settings say for the room and for the account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Looks {
    room: LookValues,
    account: LookValues,
}

impl Looks {
    /// The look of `change`, which `row` holds: the core's `look` (CG-1,
    /// CG-2), and for a deleted message its `deleted_look` (CG-15).
    pub(crate) fn of(&self, row: &TimelineRow, change: &Change) -> Look {
        if let What::Message { by, .. } = &change.what {
            let deletion = Deletion {
                own: row.own,
                by: match by {
                    Deleter::Author => DeletedBy::Author,
                    Deleter::Other(_) => DeletedBy::Other,
                    Deleter::Unsaid => DeletedBy::Unsaid,
                    Deleter::Awaited => DeletedBy::Awaited,
                    Deleter::Refused => DeletedBy::Refused,
                },
                thread: matches!(row.thread, Some(RowThread::Root(_))),
            };
            return deleted_look(self.room.deleted, self.account.deleted, deletion);
        }
        look(
            change.is_member(),
            self.room.read_of(&change.event_type),
            self.account.read_of(&change.event_type),
        )
    }
}

/// What reading the three settings gave at one place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LookValues {
    /// `messages.timeline.show_membership_events`, if it was read.
    membership: Option<bool>,
    /// `messages.timeline.event_visibility`, if it was read: the types whose entry
    /// names a look. An entry that names none counts as no entry.
    by_type: Option<HashMap<String, Look>>,
    /// `messages.timeline.show_deleted_messages`, if it was read and names a choice.
    deleted: Option<DeletedShown>,
}

impl LookValues {
    fn read(of: impl Fn(&str) -> Option<serde_json::Value>) -> Self {
        Self {
            membership: of(MEMBERSHIP).and_then(|value| value.as_bool()),
            by_type: of(BY_TYPE).and_then(|value| match value {
                serde_json::Value::Object(types) => Some(
                    types
                        .into_iter()
                        .filter_map(|(event_type, value)| Some((event_type, look_named(&value)?)))
                        .collect(),
                ),
                _ => None,
            }),
            deleted: of(DELETED).and_then(|value| match value.as_str()? {
                "all" => Some(DeletedShown::All),
                "own" => Some(DeletedShown::Own),
                "none" => Some(DeletedShown::Nothing),
                _ => None,
            }),
        }
    }

    fn read_of(&self, event_type: &str) -> LookRead {
        LookRead {
            membership: self.membership,
            look: self
                .by_type
                .as_ref()
                .map(|types| types.get(event_type).copied()),
        }
    }
}

/// The look `value` names, if it names one.
fn look_named(value: &serde_json::Value) -> Option<Look> {
    match value.as_str()? {
        "shown" => Some(Look::Shown),
        "collapsed" => Some(Look::Collapsed),
        "hidden" => Some(Look::Hidden),
        _ => None,
    }
}

/// The value of the setting `key` for account `acct`, at account scope.
fn account_value(acct: &str, key: &str, cx: &App) -> Option<serde_json::Value> {
    let settings = cx.try_global::<SettingsGlobal>()?;
    settings
        .0
        .stack(&SettingsContext::Account {
            account: acct,
            place: Place::Account,
        })
        .and_then(|stack| stack.get(key))
        .ok()
        .map(|r| r.value)
}

/// The room-scope settings a room watch asks its actor to resolve: every
/// module's flag, and the settings the workspace reads itself.
fn room_setting_keys(modules: &Modules) -> Vec<String> {
    modules
        .modules()
        .iter()
        .filter_map(|m| m.flag_key.clone())
        .chain(ROW_LOOKS.map(str::to_owned))
        .chain([OPEN_WITH, LEAVE_UNASKED].map(str::to_owned))
        .chain(
            [
                UNSUPPORTED_EVENTS,
                MARKDOWN,
                READ_ONLY,
                PASTE_CHECK,
                NOTIFY_ON_REPLY,
                SEND_KEY,
            ]
            .map(str::to_owned),
        )
        .chain([QUICK_REACTIONS, MOST_USED, ANIMATED_IMAGES].map(str::to_owned))
        .chain([SPELLCHECK, SPELLING_LANGUAGES].map(str::to_owned))
        .collect()
}

/// Whether `values` holds only settings that a room watch asks for. An
/// actor answers with nothing else, so a test that hands the workspace
/// another one shows what never happens in the app (B1186).
fn only_asked_for(values: &RoomSettingValues, cx: &App) -> bool {
    cx.try_global::<ModulesGlobal>().is_none_or(|modules| {
        let asked = room_setting_keys(&modules.0);
        values.0.iter().all(|(key, _)| asked.contains(key))
    })
}

/// Each module's flag in a room, from the room's resolved values. Whether
/// a read counts as on is the core's `switch_value` (SW-1): a flag the
/// lookup could not resolve is off, never a default or another scope's
/// value, and a module without one is on.
fn room_flags(values: &RoomSettingValues, modules: &Modules) -> HashMap<ModuleId, bool> {
    modules
        .modules()
        .iter()
        .map(|m| {
            let read = flag_read(m.flag_key.as_deref().and_then(|key| values.get(key)));
            (m.id, switch_value(m.flag_key.is_some(), read))
        })
        .collect()
}

/// A module's flag from a list of flags. A module the list lacks was not
/// read, which the core counts as off when it has a switch (SW-1).
fn flag_of(flags: &HashMap<ModuleId, bool>, module: &ModuleEntry) -> bool {
    flags
        .get(&module.id)
        .copied()
        .unwrap_or_else(|| switch_value(module.flag_key.is_some(), FlagRead::Unresolved))
}

/// What reading `messages.timeline.unsupported_events` gave, by the text's name, as
/// the core's `unsupported_events` takes it (RN-11).
fn unsupported_read(value: Option<&str>) -> UnsupportedRead {
    match value {
        None => UnsupportedRead::Nothing,
        Some("show") => UnsupportedRead::Show,
        Some("stub") => UnsupportedRead::Stub,
        Some("hide") => UnsupportedRead::Hide,
        Some(_) => UnsupportedRead::Unknown,
    }
}

/// Whether the switch `key` is on for account `acct`, at account scope. One
/// that can't be read is off.
pub(crate) fn account_switch(key: &str, acct: &str, cx: &App) -> bool {
    let value = cx.try_global::<SettingsGlobal>().and_then(|settings| {
        let context = SettingsContext::Account {
            account: acct,
            place: Place::Account,
        };
        let stack = settings.0.stack(&context).ok()?;
        stack.get(key).ok()?.value.as_bool()
    });
    value == Some(true)
}

/// What reading `messages.timeline.unsupported_events` for account `acct` gave, at
/// account scope.
fn account_unsupported_read(acct: &str, cx: &App) -> UnsupportedRead {
    let value = account_value(acct, UNSUPPORTED_EVENTS, cx);
    unsupported_read(value.as_ref().and_then(serde_json::Value::as_str))
}

/// The resolved `messages.timeline.unsupported_events` for account `acct`, at
/// account scope; a room's own value comes through
/// [`FeatureState::unsupported_events`]. A value that cannot be read is
/// the default, `show` (the core's `unsupported_events`, RN-11): the
/// setting governs only how an unsupported event looks, never whether
/// anything is sent.
pub fn unsupported_events(acct: &str, cx: &App) -> UnsupportedEvents {
    kyubi_core::renderer::unsupported_events(
        UnsupportedRead::Nothing,
        account_unsupported_read(acct, cx),
    )
}

#[cfg(test)]
mod tests;
