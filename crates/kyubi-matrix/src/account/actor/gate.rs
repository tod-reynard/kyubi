// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The actor's part in the feature-module gate: reading the account's
//! server facts and watched rooms' facts for the UI, and running the
//! modules' background services
//! ([features-and-mscs.md, The gate](../../../../docs/features-and-mscs.md#the-gate)).
//!
//! The actor knows nothing about modules: it reads facts when asked and
//! runs the functions the UI hands it. The UI converts the facts into
//! `kyubi-core`'s types and asks the core which modules are active (D15).

use std::collections::HashMap;

use kyubi_core::gate::SettingsMemo;
use matrix_sdk::Client;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::{AccountEvent, Actor};
use crate::account::facts::{self, SendType, ServerFactsData};
use crate::account::room_settings::{self, RoomInputs, RoomSettingValues, RoomSettingsLookups};
use crate::account::rows::RoomKey;
use crate::account::services::{ServiceCtx, ServiceStart};
use crate::log_events;
use crate::storage::secrets::AcctId;

/// One running service.
struct Running {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

/// What the actor keeps for the gate and the services.
pub(super) struct GateInputs {
    /// Signals from the sync-state task that sync recovered.
    pub(super) recovered: mpsc::UnboundedReceiver<()>,
    /// The inputs of the last [`super::Command::RefreshServerFacts`]: no
    /// facts are read before the UI has sent one.
    facts_inputs: Option<(kyubi_core::egress::NetworkPolicy, Vec<String>)>,
    /// The facts last sent, so an unchanged reading sends nothing.
    last_facts: Option<ServerFactsData>,
    /// The room-facts watch of each watched room.
    room_watches: HashMap<RoomKey, JoinHandle<()>>,
    /// Each module's running services.
    services: HashMap<&'static str, Vec<Running>>,
    /// The account and the route its room-scope settings lookups take
    /// (D54); none, and no watch resolves settings.
    lookups: Option<(String, RoomSettingsLookups)>,
    /// Bumped when the UI says the settings changed: every room watch
    /// resolves its settings again.
    refresh: watch::Sender<u64>,
}

impl GateInputs {
    /// Nothing read and nothing running yet.
    pub(super) fn new(
        recovered: mpsc::UnboundedReceiver<()>,
        acct: AcctId,
        lookups: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            recovered,
            facts_inputs: None,
            last_facts: None,
            room_watches: HashMap::new(),
            services: HashMap::new(),
            lookups: lookups.map(|l| (acct.to_string(), l)),
            refresh: watch::Sender::new(0),
        }
    }

    /// The settings changed: every room watch resolves its settings again.
    pub(super) fn refresh_room_settings(&self) {
        self.refresh.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Keeps the inputs of a [`super::Command::RefreshServerFacts`].
    pub(super) fn set_facts_inputs(
        &mut self,
        policy: kyubi_core::egress::NetworkPolicy,
        capabilities: Vec<String>,
    ) {
        self.facts_inputs = Some((policy, capabilities));
    }

    /// The account's network policy, as the last
    /// [`super::Command::RefreshServerFacts`] gave it; none before the
    /// first.
    pub(super) fn policy(&self) -> Option<kyubi_core::egress::NetworkPolicy> {
        self.facts_inputs.as_ref().map(|(policy, _)| *policy)
    }

    /// Stops watching a room's facts.
    pub(super) fn unwatch(&mut self, room: RoomKey) {
        if let Some(task) = self.room_watches.remove(&room) {
            task.abort();
        }
    }

    /// Stops a module's services: each is asked to stop and then aborted,
    /// so one that never looks at its stop signal still ends.
    pub(super) fn stop_services(&mut self, module: &'static str) {
        if let Some(running) = self.services.remove(module) {
            for service in running {
                let _asked = service.stop.send(true);
                service.task.abort();
            }
            tracing::info!(name: log_events::ACCOUNT_SERVICES_STOPPED, module);
        }
    }

    /// Stops every service and every room watch, when the actor stops.
    pub(super) fn stop_all(&mut self) {
        let modules: Vec<&'static str> = self.services.keys().copied().collect();
        for module in modules {
            self.stop_services(module);
        }
        for (_, task) in self.room_watches.drain() {
            task.abort();
        }
    }
}

impl Actor {
    /// Reads the server facts with the last inputs the UI sent, and sends
    /// them if they differ from the last ones sent.
    pub(super) async fn refresh_server_facts(&mut self) {
        let Some((policy, keys)) = &self.gate.facts_inputs else {
            return;
        };
        let read = facts::server_facts(&self.client, *policy, keys).await;
        if self.gate.last_facts.as_ref() == Some(&read) {
            return;
        }
        tracing::info!(
            name: log_events::ACCOUNT_SERVER_FACTS,
            versions = read.versions.len(),
            flags = read.flags.len(),
            capabilities = read.capabilities.len()
        );
        let _sent = self.events.send(AccountEvent::ServerFacts(read.clone()));
        self.gate.last_facts = Some(read);
    }

    /// Watches a room's facts: sends them now, and again each time the
    /// room's info changes and the facts with it. With `settings` named and
    /// a lookup route, it also resolves those settings for the room (D54):
    /// now, whenever the room's settings inputs change (its own info, or a
    /// sync that touches any room, which may change the space graph) and
    /// when the UI says the settings changed. A watch of the same room is
    /// replaced.
    pub(super) fn watch_room_facts(
        &mut self,
        room: RoomKey,
        send: Vec<SendType>,
        settings: Vec<String>,
    ) {
        if let Some(old) = self.gate.room_watches.remove(&room) {
            old.abort();
        }
        let Some(room_id) = self.keys.room_id(room) else {
            return;
        };
        let Some(sdk_room) = self.client.get_room(&room_id) else {
            return;
        };
        let events = self.events.clone();
        let lookups = self
            .gate
            .lookups
            .clone()
            .filter(|_| !settings.is_empty())
            .map(|lookups| SettingsWatch {
                lookups,
                keys: settings,
                client: self.client.clone(),
                last: None,
                memo: SettingsMemo::unasked(),
            });
        let mut refresh = self.gate.refresh.subscribe();
        let mut updates = self.client.subscribe_to_all_room_updates();
        let task = tokio::spawn(
            async move {
                let mut info = sdk_room.subscribe_info();
                let mut last = None;
                let mut settings = lookups;
                loop {
                    let read = facts::room_facts(&sdk_room, &send).await;
                    if last.as_ref() != Some(&read) {
                        let sent = events.send(AccountEvent::RoomFacts {
                            room,
                            facts: read.clone(),
                        });
                        if sent.is_err() {
                            break;
                        }
                        last = Some(read);
                    }
                    if let Some(watch) = &mut settings {
                        let generation = *refresh.borrow_and_update();
                        if let Some(values) = watch.resolve(&sdk_room, generation).await
                            && events
                                .send(AccountEvent::RoomSettings { room, values })
                                .is_err()
                        {
                            break;
                        }
                    }
                    tokio::select! {
                        changed = info.next() => if changed.is_none() { break },
                        changed = refresh.changed(), if settings.is_some() => {
                            if changed.is_err() { break }
                        }
                        update = updates.recv(), if settings.is_some() => {
                            if matches!(update, Err(broadcast::error::RecvError::Closed)) {
                                break;
                            }
                        }
                    }
                }
            }
            .in_current_span(),
        );
        self.gate.room_watches.insert(room, task);
    }

    /// Starts a module's services, unless they already run.
    pub(super) fn start_services(&mut self, module: &'static str, services: &[ServiceStart]) {
        if self.gate.services.contains_key(module) {
            return;
        }
        let running: Vec<Running> = services
            .iter()
            .map(|service| {
                let (stop, stop_rx) = watch::channel(false);
                let cx = ServiceCtx::new(
                    self.client.clone(),
                    stop_rx,
                    self.events.clone(),
                    module,
                    service.name,
                );
                let task = tokio::spawn((service.run)(cx).in_current_span());
                Running { stop, task }
            })
            .collect();
        tracing::info!(
            name: log_events::ACCOUNT_SERVICES_STARTED,
            module,
            services = running.len()
        );
        self.gate.services.insert(module, running);
    }
}

/// A room watch's settings part: what it asks for and what it asked last.
struct SettingsWatch {
    lookups: (String, RoomSettingsLookups),
    keys: Vec<String>,
    client: Client,
    /// The inputs of the last lookup that answered.
    last: Option<RoomInputs>,
    /// The settings generation of the last lookup that answered, as the
    /// core keeps it (GT-10).
    memo: SettingsMemo,
}

impl SettingsWatch {
    /// Resolves the settings when the core's memo says a lookup is due
    /// (GT-10): the room's inputs or the settings generation changed since
    /// the last lookup that answered, or none has. `None` when nothing is
    /// due or nothing answered; a lookup that did not answer is made again
    /// at the next call.
    async fn resolve(
        &mut self,
        room: &matrix_sdk::Room,
        generation: u64,
    ) -> Option<RoomSettingValues> {
        let inputs = room_settings::read_inputs(&self.client, room).await;
        let same_inputs = self.last.as_ref() == Some(&inputs);
        if !self.memo.lookup_due(same_inputs, generation) {
            return None;
        }
        let (account, lookups) = &self.lookups;
        let answer = lookups.ask(account, &inputs, &self.keys).await;
        self.memo.after_lookup(answer.is_some(), generation);
        let values = answer?;
        self.last = Some(inputs);
        tracing::info!(
            name: log_events::ACCOUNT_ROOM_SETTINGS,
            keys = self.keys.len()
        );
        Some(RoomSettingValues(
            self.keys.iter().cloned().zip(values).collect(),
        ))
    }
}
