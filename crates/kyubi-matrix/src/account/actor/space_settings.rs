// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The watch of one setting in every space the account has joined (D450),
//! [`super::Command::WatchSpaceSetting`]: the navigator lists a space's
//! rooms in the space's own order, and needs it before the space is shown.
//!
//! It reads the client's local state and asks the settings store; no server
//! is asked anything.

use std::sync::Arc;

use kyubi_core::gate::SettingsMemo;
use matrix_sdk::Client;
use matrix_sdk::sync::RoomUpdates;
use tokio::sync::{Mutex, broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::AccountEvent;
use crate::account::room_settings::{RoomSettingsLookups, SpaceInputs, read_space_inputs};
use crate::account::rows::Keys;
use crate::log_events;

/// The watch, and the task that keeps it up to date.
pub(super) struct SpaceWatch {
    reporter: Arc<Reporter>,
    task: JoinHandle<()>,
}

/// What a report takes.
struct Reporter {
    account: String,
    lookups: RoomSettingsLookups,
    key: String,
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The settings generation, bumped when the settings changed.
    refresh: watch::Receiver<u64>,
    /// Held while a report is made, so that reports are sent in the order
    /// the store answered them: an older one never follows a newer.
    last: Mutex<Last>,
}

/// What the last report was made of.
struct Last {
    inputs: Option<SpaceInputs>,
    /// The generation it was made at, as the core keeps it (GT-10).
    memo: SettingsMemo,
}

impl Reporter {
    /// Reports the setting in every space when the core's memo says a lookup
    /// is due (GT-10): what decides it, or the settings, changed since the
    /// last report. Whether anyone still hears it.
    async fn report(&self) -> bool {
        let mut last = self.last.lock().await;
        let generation = *self.refresh.borrow();
        let inputs = read_space_inputs(&self.client).await;
        let same_inputs = last.inputs.as_ref() == Some(&inputs);
        if !last.memo.lookup_due(same_inputs, generation) {
            return !self.events.is_closed();
        }
        let answer = self
            .lookups
            .ask_spaces(&self.account, &inputs, &self.key)
            .await;
        last.memo.after_lookup(answer.is_some(), generation);
        let Some(values) = answer else {
            return !self.events.is_closed();
        };
        let values = inputs
            .spaces()
            .map(|id| self.keys.room(id))
            .zip(values)
            .collect();
        last.inputs = Some(inputs);
        tracing::debug!(name: log_events::ACCOUNT_ROOM_SETTINGS, keys = 1_usize);
        self.events
            .send(AccountEvent::SpaceSettings {
                key: self.key.clone(),
                values,
            })
            .is_ok()
    }

    /// Whether a sync's changes may be to a space, or to which spaces the
    /// account has joined.
    fn concerns(&self, updates: &RoomUpdates) -> bool {
        !updates.left.is_empty()
            || updates
                .joined
                .keys()
                .any(|id| self.client.get_room(id).is_some_and(|r| r.is_space()))
    }
}

impl SpaceWatch {
    /// Reports `key` in every joined space now, when `refresh` says that the
    /// settings changed, and when a sync changes what decides it.
    pub(super) fn start(
        (account, lookups): (String, RoomSettingsLookups),
        key: String,
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        mut refresh: watch::Receiver<u64>,
    ) -> Self {
        let mut updates = client.subscribe_to_all_room_updates();
        let reporter = Arc::new(Reporter {
            account,
            lookups,
            key,
            client,
            keys,
            events,
            refresh: refresh.clone(),
            last: Mutex::new(Last {
                inputs: None,
                memo: SettingsMemo::unasked(),
            }),
        });
        let watching = Arc::clone(&reporter);
        let task = tokio::spawn(
            async move {
                refresh.mark_unchanged();
                let mut heard = watching.report().await;
                while heard {
                    heard = tokio::select! {
                        changed = refresh.changed() => {
                            changed.is_ok() && watching.report().await
                        }
                        update = updates.recv() => match update {
                            Ok(update) if watching.concerns(&update) => {
                                watching.report().await
                            }
                            Ok(_) => true,
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                watching.report().await
                            }
                            Err(broadcast::error::RecvError::Closed) => false,
                        },
                    };
                }
            }
            .in_current_span(),
        );
        Self { reporter, task }
    }

    /// Reports now, unless the task has since the last change: the
    /// interface has the report of a change before the change is answered.
    pub(super) async fn report(&self) {
        let _heard = self.reporter.report().await;
    }

    /// Ends the watch and waits until its task has let go of the client.
    pub(super) async fn stop(mut self) {
        self.task.abort();
        let _aborted = (&mut self.task).await;
    }
}

impl Drop for SpaceWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
