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
use std::num::NonZeroU32;
use std::time::Duration;

use kyubi_core::gate::SettingsMemo;
use matrix_sdk::Client;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior};
use tracing::Instrument as _;

use super::space_settings::SpaceWatch;
use super::{AccountEvent, Actor, Stepped};
use crate::account::crypto::Incoming;
use crate::account::facts::{self, SendType, ServerFactsData};
use crate::account::levels::{LevelWatch, Levels};
use crate::account::room_settings::{self, RoomInputs, RoomSettingValues, RoomSettingsLookups};
use crate::account::room_upgrade;
use crate::account::rows::Keys;
use crate::account::rows::RoomKey;
use crate::account::services::{ServiceCtx, ServiceStart};
use crate::log_events;
use crate::storage::StoreError;
use crate::storage::secrets::AcctId;

/// How often an account's actor reads its server facts again, in seconds:
/// one day, the lifetime matrix-sdk gives its cached `/versions` answer
/// (`TtlValue::STALE_THRESHOLD` in matrix-sdk-common 0.20.0, `ttl.rs`
/// L47, read 2026-12-07). Suggested, not decided: the period is open as
/// [Q235](../../../../../docs/open-questions.md#for-the-user)
/// ([features-and-mscs.md, When the gate is re-evaluated](../../../../../docs/features-and-mscs.md#when-the-gate-is-re-evaluated)).
pub const SERVER_FACTS_PERIOD: NonZeroU32 = NonZeroU32::new(86_400).expect("a day is not zero");

/// An account's timer for reading its server facts again: a seed drawn for
/// that account and that timer, and the period. The first reading comes
/// `kyubi_core::timing::phase_in(seed, period)` seconds after the actor
/// starts, and one more each period after it (TM-7, D11): no other
/// account's timer enters its phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactsTimer {
    /// The seed the phase is computed from.
    pub seed: u64,
    /// The period, in seconds: [`SERVER_FACTS_PERIOD`] except in a test.
    pub period: NonZeroU32,
}

impl FactsTimer {
    /// The timer of [`SERVER_FACTS_PERIOD`] with a fresh seed from the OS
    /// random number generator.
    ///
    /// # Errors
    ///
    /// [`StoreError::Random`] when the OS gives no randomness. No fixed seed
    /// takes its place, which would give every account the same phase.
    pub fn draw() -> Result<Self, StoreError> {
        Ok(Self::with_seed(crate::storage::keys::random_seed()?))
    }

    /// The timer of [`SERVER_FACTS_PERIOD`] with `seed`.
    #[must_use]
    pub fn with_seed(seed: u64) -> Self {
        Self {
            seed,
            period: SERVER_FACTS_PERIOD,
        }
    }

    /// The interval that fires at the timer's phase, counted from now, and
    /// then once a period. A tick that comes late moves the next ones with
    /// it rather than firing the missed ones at once.
    fn interval(self) -> Interval {
        let period = self.period.get();
        let phase = kyubi_core::timing::phase_in(self.seed, period);
        let mut interval = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_secs(u64::from(phase)),
            Duration::from_secs(u64::from(period)),
        );
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        interval
    }
}

/// Waits for the periodic reading's next tick (`GateInputs::timer`);
/// without a timer, never ends.
pub(super) async fn facts_due(timer: &mut Option<Interval>) {
    match timer {
        Some(timer) => {
            let _at = timer.tick().await;
        }
        None => std::future::pending().await,
    }
}

/// One running service.
struct Running {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

/// What the actor keeps for the gate and the services.
pub(super) struct GateInputs {
    /// The steps, from the sync-state tasks, at which sync recovered.
    pub(super) recovered: mpsc::UnboundedReceiver<Stepped>,
    /// The timer of the periodic reading; none, and the facts are read only
    /// on the other triggers.
    pub(super) timer: Option<Interval>,
    /// The inputs of the last [`super::Command::RefreshServerFacts`]: no
    /// facts are read before the UI has sent one.
    facts_inputs: Option<(kyubi_core::egress::NetworkPolicy, Vec<String>)>,
    /// The facts last sent, so an unchanged reading sends nothing.
    last_facts: Option<ServerFactsData>,
    /// The reading of the facts under way, and how many were begun.
    reading: Option<JoinHandle<()>>,
    readings: u64,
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
    /// The watch of a setting in every space (D450).
    spaces: Option<SpaceWatch>,
    /// The watch of every room's notification level (D500).
    levels: Option<LevelWatch>,
}

impl GateInputs {
    /// Nothing read and nothing running yet.
    pub(super) fn new(
        recovered: mpsc::UnboundedReceiver<Stepped>,
        acct: AcctId,
        lookups: Option<RoomSettingsLookups>,
        timer: Option<FactsTimer>,
    ) -> Self {
        Self {
            recovered,
            timer: timer.map(FactsTimer::interval),
            facts_inputs: None,
            last_facts: None,
            reading: None,
            readings: 0,
            room_watches: HashMap::new(),
            services: HashMap::new(),
            lookups: lookups.map(|l| (acct.to_string(), l)),
            refresh: watch::Sender::new(0),
            spaces: None,
            levels: None,
        }
    }

    /// The account and the route of its settings lookups.
    pub(super) fn lookups(&self) -> Option<(String, RoomSettingsLookups)> {
        self.lookups.clone()
    }

    /// Changes when the settings did.
    pub(super) fn refreshed(&self) -> watch::Receiver<u64> {
        self.refresh.subscribe()
    }

    /// The settings changed: every room watch resolves its settings again.
    pub(super) fn refresh_room_settings(&self) {
        self.refresh.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Watches the notification level of every joined room (D500).
    pub(super) fn watch_levels(
        &mut self,
        levels: Levels,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
    ) {
        let refresh = self.refresh.subscribe();
        self.levels = Some(LevelWatch::start(levels, keys, events, refresh));
    }

    /// Reports the notification levels, if what was last reported is out of
    /// date.
    pub(super) async fn report_levels(&self) {
        if let Some(watch) = &self.levels {
            watch.report().await;
        }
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
            tracing::debug!(name: log_events::ACCOUNT_SERVICES_STOPPED, module);
        }
    }

    /// Reports the watched setting of every space, if one is watched and what
    /// was last reported is out of date.
    pub(super) async fn report_spaces(&self) {
        if let Some(watch) = &self.spaces {
            watch.report().await;
        }
    }

    /// Stops every service and every watch, when the actor stops.
    pub(super) async fn stop_all(&mut self) {
        if let Some(reading) = self.reading.take() {
            reading.abort();
            // It holds the client, which has to be gone before the stop is
            // answered.
            let _ended = reading.await;
        }
        if let Some(watch) = self.spaces.take() {
            watch.stop().await;
        }
        if let Some(watch) = self.levels.take() {
            watch.stop().await;
        }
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
    /// Reads the server facts with the last inputs the UI sent, on a task of
    /// its own, so that a homeserver that does not answer holds no command
    /// back (B1262). [`Actor::server_facts_read`] takes them. A reading still
    /// under way ends: it was asked for with older inputs, or before what
    /// made this one due.
    pub(super) fn refresh_server_facts(&mut self) {
        let Some((policy, keys)) = self.gate.facts_inputs.clone() else {
            return;
        };
        if let Some(older) = self.gate.reading.take() {
            older.abort();
        }
        self.gate.readings += 1;
        let number = self.gate.readings;
        let client = self.client.clone();
        let incoming = self.incoming.clone();
        self.gate.reading = Some(tokio::spawn(
            async move {
                let read = facts::server_facts(&client, policy, &keys).await;
                let _taken = incoming.send(Incoming::ServerFacts(number, read));
            }
            .in_current_span(),
        ));
    }

    /// Takes the server facts reading `number` gave, unless a later one was
    /// begun, and sends them if they differ from the last ones sent.
    pub(super) fn server_facts_read(&mut self, number: u64, read: ServerFactsData) {
        if number != self.gate.readings || self.gate.last_facts.as_ref() == Some(&read) {
            return;
        }
        tracing::debug!(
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
        let keys = self.keys.clone();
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
                    let mut read = facts::room_facts(&sdk_room, &send).await;
                    read.linked = room_upgrade::linked(&keys, &sdk_room).await;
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
                        if let Some((values, in_thread)) =
                            watch.resolve(&sdk_room, generation).await
                            && events
                                .send(AccountEvent::RoomSettings {
                                    room,
                                    values,
                                    in_thread,
                                })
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

    /// Watches the setting `key` in every joined space (D450), in the place
    /// of the one watched before. Nothing without a lookup route.
    pub(super) fn watch_space_setting(&mut self, key: String) {
        let Some(lookups) = self.gate.lookups.clone() else {
            return;
        };
        self.gate.spaces = Some(SpaceWatch::start(
            lookups,
            key,
            self.client.clone(),
            self.keys.clone(),
            self.events.clone(),
            self.gate.refresh.subscribe(),
        ));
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
        tracing::debug!(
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
    /// Resolves the settings, for the room and for its threads, when the core's memo says a lookup is due
    /// (GT-10): the room's inputs or the settings generation changed since
    /// the last lookup that answered, or none has. `None` when nothing is
    /// due or nothing answered; a lookup that did not answer is made again
    /// at the next call.
    async fn resolve(
        &mut self,
        room: &matrix_sdk::Room,
        generation: u64,
    ) -> Option<(RoomSettingValues, RoomSettingValues)> {
        let inputs = room_settings::read_inputs(&self.client, room).await;
        let same_inputs = self.last.as_ref() == Some(&inputs);
        if !self.memo.lookup_due(same_inputs, generation) {
            return None;
        }
        let (account, lookups) = &self.lookups;
        let room = lookups.ask(account, &inputs, &self.keys).await;
        let thread = lookups.ask(account, &inputs.in_thread(), &self.keys).await;
        let answer = room.zip(thread);
        self.memo.after_lookup(answer.is_some(), generation);
        let (values, in_thread) = answer?;
        self.last = Some(inputs);
        tracing::debug!(
            name: log_events::ACCOUNT_ROOM_SETTINGS,
            keys = self.keys.len()
        );
        let named = |values: Vec<Option<serde_json::Value>>| {
            RoomSettingValues(self.keys.iter().cloned().zip(values).collect())
        };
        Some((named(values), named(in_thread)))
    }
}
