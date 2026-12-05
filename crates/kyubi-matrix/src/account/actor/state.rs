// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's published state
//! ([accounts-and-crypto.md, States](../../../../docs/accounts-and-crypto.md#states);
//! [verification.md §18](../../../../docs/verification.md#18-account-state)).
//!
//! The actor holds one state, in a [`StateCell`] its tasks share, and
//! changes it only by one of the core's steps
//! (`kyubi_core::account_state`): `after_sync` for a report of the sync
//! service, `after_unknown_token` for a rejected access token and
//! `after_stop` at shutdown. A step reads the state, asks the core, keeps
//! the answer and publishes it, all under one lock. So the steps of the
//! sync task, the session task and the shutdown happen one after another,
//! and the state the UI heard last is the state the cell holds. Whether a
//! step asks for the server facts again is the core's too
//! (`kyubi_core::gate::refresh_due`, GT-13).
//!
//! This file decides nothing (D15, D18): it converts the SDK's value, asks,
//! and carries out the answer.

use std::sync::{Arc, Mutex};

pub use kyubi_core::account_state::AccountState;
use kyubi_core::account_state::{
    SyncReport, after_stop, after_sync, after_unknown_token, at_start, sync_phase,
};
use kyubi_core::gate::refresh_due;
use matrix_sdk_ui::sync_service::State as SyncState;
use tokio::sync::mpsc;

use super::AccountEvent;
use crate::log_events;

/// The state's name, as logs, snapshots and the automation protocol give
/// it.
#[must_use]
pub fn state_name(state: AccountState) -> &'static str {
    match state {
        AccountState::Locked => "locked",
        AccountState::Starting => "starting",
        AccountState::WaitingForTor => "waiting_for_tor",
        AccountState::Syncing => "syncing",
        AccountState::Offline => "offline",
        AccountState::Error => "error",
        AccountState::Paused => "paused",
        AccountState::Unsupported => "unsupported",
        AccountState::SoftLoggedOut => "soft_logged_out",
        AccountState::SignedOut => "signed_out",
        AccountState::Stopped => "stopped",
    }
}

/// The sync service's state as the core's step reads it: the variant of
/// the same name, without the error an `Error` carries.
pub(super) fn report_of(state: &SyncState) -> SyncReport {
    match state {
        SyncState::Idle => SyncReport::Idle,
        SyncState::Running => SyncReport::Running,
        SyncState::Offline => SyncReport::Offline,
        SyncState::Error(_) => SyncReport::Error,
        SyncState::Terminated => SyncReport::Terminated,
    }
}

/// What one step of the account's state did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stepped {
    /// The state the core answered, which the cell now holds and has
    /// published.
    pub next: AccountState,
    /// Whether the step asks for the server facts to be read again
    /// (GT-13).
    pub refresh_facts: bool,
    /// Whether the receiver of the account's events is still there.
    pub heard: bool,
}

/// The account's one state, shared by the tasks that change it. Public so
/// tests can drive it without a running actor.
#[derive(Clone)]
pub struct StateCell {
    state: Arc<Mutex<AccountState>>,
    events: mpsc::UnboundedSender<AccountEvent>,
}

impl StateCell {
    /// A cell in the state an actor starts in, which it publishes on
    /// `events`.
    #[must_use]
    pub fn starting(events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        let state = at_start();
        let _sent = events.send(AccountEvent::State(state));
        Self {
            state: Arc::new(Mutex::new(state)),
            events,
        }
    }

    /// The state the cell holds.
    #[must_use]
    pub fn get(&self) -> AccountState {
        *self.state.lock().unwrap()
    }

    /// The sync service reported its state.
    pub fn sync_reported(&self, report: SyncReport) -> Stepped {
        self.step(|current| after_sync(current, report))
    }

    /// The homeserver rejected the access token, with its `soft_logout`
    /// flag.
    pub fn token_rejected(&self, soft_logout: bool) -> Stepped {
        self.step(|current| after_unknown_token(current, soft_logout))
    }

    /// The actor was shut down.
    pub fn stopped(&self) -> Stepped {
        self.step(after_stop)
    }

    /// One step: the state is read, the core is asked, and its answer is
    /// kept, logged and published before another step can read the state.
    fn step(&self, ask: impl FnOnce(AccountState) -> AccountState) -> Stepped {
        let mut state = self.state.lock().unwrap();
        let last = *state;
        let next = ask(last);
        *state = next;
        tracing::info!(name: log_events::ACCOUNT_STATE_CHANGED, state = state_name(next));
        let heard = self.events.send(AccountEvent::State(next)).is_ok();
        Stepped {
            next,
            refresh_facts: refresh_due(sync_phase(last), sync_phase(next)),
            heard,
        }
    }
}
