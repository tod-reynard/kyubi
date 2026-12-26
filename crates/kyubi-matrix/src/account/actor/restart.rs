// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Starting the account's sync again after it stopped on an error (D107;
//! [verification.md §45](../../../../../docs/verification.md#45-sync-restarts)).
//!
//! matrix-sdk-ui 0.20.0's `SyncService` ends its loop on any error and must
//! be started again by its caller (`sync_service.rs`, module docs). When,
//! and whether, is the core's (`kyubi_core::sync_restart`): this file keeps
//! the core's count and the one timer the core's plans set, and asks again
//! when the timer ends (D15, D18).
//!
//! The order of the steps, which the core's contracts assume:
//!
//! 1. The sync-state task steps the account's state with each report of the
//!    service, then forwards the report here: [`Restart::take`] asks
//!    `after_report` with a fresh seed, and a plan to start again after a
//!    delay replaces the pending timer.
//! 2. The list-state task steps the state when a sync response arrived,
//!    then forwards the room list's state here: `after_response`.
//! 3. A wake ([`super::Command::Wake`]) asks `after_wake`.
//! 4. When the timer ends it is cleared, and the actor's command loop starts
//!    the service again if `restart_due` says so for the state the account
//!    holds then ([`super::Actor::restart_if_due`]).
//!
//! 5. While a reset of the identity offers new keys, sync rests, and a start
//!    that comes due waits for the end of that call
//!    ([`super::Actor::resume_sync`]).
//!
//! The timer and that end live in the command loop, which ends before the service is
//! stopped at shutdown, so no start follows a stop. A start always starts
//! the account's own `SyncService` on its own `Client`: it builds nothing
//! and changes no route (D6).

use std::pin::Pin;
use std::time::Duration;

use kyubi_core::account_state::{AccountState, SyncReport};
use kyubi_core::notify::ListState;
use kyubi_core::sync_restart::{
    RESTART_BOUNDS, RestartBounds, RestartPlan, Restarts, after_report, after_response, after_wake,
};
use tokio::sync::mpsc;
use tokio::time::Sleep;

use crate::log_events;

/// What the actor's tasks forward to the command loop about its sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SyncSignal {
    /// The sync service reported its state, as the core reads it.
    Report(SyncReport),
    /// The room list reported its state.
    List(ListState),
}

/// The account's restarts: the core's count, the bounds of its delays and
/// the one pending timer.
pub(super) struct Restart {
    restarts: Restarts,
    bounds: RestartBounds,
    /// The timer the core's last plan set; none when no start waits.
    pub(super) timer: Option<Pin<Box<Sleep>>>,
    /// What the sync-state and list-state tasks forward.
    pub(super) signals: mpsc::UnboundedReceiver<SyncSignal>,
}

impl Restart {
    /// No failure counted and no timer, with `bounds`, or the core's
    /// [`RESTART_BOUNDS`] for none.
    pub(super) fn new(
        bounds: Option<RestartBounds>,
        signals: mpsc::UnboundedReceiver<SyncSignal>,
    ) -> Self {
        Self {
            restarts: Restarts::new(),
            bounds: bounds.unwrap_or(RESTART_BOUNDS),
            timer: None,
            signals,
        }
    }

    /// Hands one forwarded signal to the core and keeps its answer.
    pub(super) fn take(&mut self, signal: SyncSignal) {
        match signal {
            SyncSignal::Report(report) => {
                let (restarts, plan) = after_report(self.restarts, report, seed(), self.bounds);
                self.restarts = restarts;
                self.plan(plan);
            }
            SyncSignal::List(list) => self.restarts = after_response(self.restarts, list),
        }
    }

    /// A wake: the machine resumed or its network changed.
    pub(super) fn wake(&mut self) {
        let (restarts, plan) = after_wake(self.restarts, seed(), self.bounds);
        self.restarts = restarts;
        self.plan(plan);
    }

    /// Carries out a plan: a delay replaces the pending timer, and `Keep`
    /// leaves it.
    fn plan(&mut self, plan: RestartPlan) {
        match plan {
            RestartPlan::Keep => {}
            RestartPlan::After { ms } => {
                tracing::debug!(name: log_events::ACCOUNT_SYNC_RESTART_ARMED, ms, failures = self.restarts.failures());
                self.timer = Some(Box::pin(tokio::time::sleep(Duration::from_millis(
                    u64::from(ms),
                ))));
            }
        }
    }
}

impl super::Actor {
    /// The restart timer ended: the service starts again if the core says
    /// so for the state the account holds now (SY-5). A signed-out, paused,
    /// stopped or bridge-less account is left as it is. `start()` on a
    /// service that runs does nothing (matrix-sdk-ui 0.20.0,
    /// `SyncService::start`).
    pub(super) async fn restart_if_due(&mut self) {
        let state = self.state.get();
        if kyubi_core::sync_restart::restart_due(state) {
            if self.start_waits() {
                return;
            }
            tracing::debug!(name: log_events::ACCOUNT_SYNC_RESTARTED, state = super::state_name(state));
            // An answer from before the failure may have shown the account
            // syncing again already, and the next one then changes nothing.
            if self.sync.is_down() {
                self.asking.sync_resumes();
            }
            self.sync.start().await;
        }
    }
}

impl super::Actor {
    /// Whether a start of sync must wait, since sync rests; it then starts
    /// when the call it rests for has ended ([`Self::resume_sync`]).
    pub(super) const fn start_waits(&mut self) -> bool {
        if let Some(starts) = &mut self.sync_rests {
            *starts = true;
            return true;
        }
        false
    }

    /// Starts sync again after it rested while a reset offered new keys to
    /// the server (`super::super::identity_reset::carry_out`), if it ran
    /// before or a start came due meanwhile, and the account may still be
    /// started (SY-5) or waits for its first response. Resting changes no
    /// state: the service's `Idle` leaves it as it was.
    pub(super) async fn resume_sync(&mut self) {
        let starts = self.sync_rests.take() == Some(true);
        let state = self.state.get();
        if starts
            && (kyubi_core::sync_restart::restart_due(state) || state == AccountState::Starting)
        {
            self.asking.sync_resumes();
            self.sync.start().await;
        }
    }
}

/// Waits for the pending timer to end; without one, never ends.
pub(super) async fn due(timer: &mut Option<Pin<Box<Sleep>>>) {
    match timer {
        Some(timer) => timer.as_mut().await,
        None => std::future::pending().await,
    }
}

/// A fresh seed from the OS for one delay (D11), or none when the OS gives
/// no randomness: the core then takes the longest delay of the window, and
/// no fixed seed stands in.
pub(super) fn seed() -> Option<u64> {
    crate::storage::keys::random_seed().ok()
}
