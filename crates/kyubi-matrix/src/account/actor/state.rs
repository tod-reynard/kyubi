// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's published state
//! ([accounts-and-crypto.md, States](../../../../docs/accounts-and-crypto.md#states);
//! [verification.md §18](../../../../docs/verification.md#18-account-state)).
//!
//! The actor holds one state, in a [`StateCell`] its tasks share, and
//! changes it only by one of the core's steps
//! (`kyubi_core::account_state`): `after_sync` for a report of the sync
//! service, `after_sync_response` when a sync response arrived (AS-16),
//! `after_unknown_token` for a rejected access token and `after_stop` at
//! shutdown. A restored account's cell starts where
//! `kyubi_core::connect_when` says, and takes `after_bridge` and `after_server_check`
//! (AS-9, AS-11, AS-13) as the restore learns of them. A step reads the state, asks the core, keeps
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
    BridgeReport, SyncReport, after_bridge, after_server_check, after_stop, after_sync,
    after_sync_response, after_unknown_token, at_start, sync_phase,
};
use kyubi_core::gate::{SyncPhase, refresh_due};
use kyubi_core::poll::sync_returned;
use kyubi_core::send_queue::switches_on;
use matrix_sdk::HttpError;
use matrix_sdk_ui::sync_service::{Error as SyncError, State as SyncState};
use matrix_sdk_ui::{encryption_sync_service, room_list_service};
use tokio::sync::mpsc;

use super::AccountEvent;
use crate::fault::Fault;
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
/// the same name, without the error an `Error` carries, except that an
/// `Error` whose cause is a failed transport is `Offline` (D107; the
/// service's own offline mode is not used, D73).
pub(super) fn report_of(state: &SyncState) -> SyncReport {
    match state {
        SyncState::Idle => SyncReport::Idle,
        SyncState::Running => SyncReport::Running,
        SyncState::Offline => SyncReport::Offline,
        SyncState::Error(error) if transport_failed(error) => SyncReport::Offline,
        SyncState::Error(_) => SyncReport::Error,
        SyncState::Terminated => SyncReport::Terminated,
    }
}

/// Whether a sync ended because a request got no answer (D107): its cause
/// is matrix-sdk's `HttpError::Reqwest`, which the SDK's own retry logic
/// calls a network failure (`RetryKind::NetworkFailure`, matrix-sdk 0.20.0
/// `error.rs`, read 2026-12-18), of a kind that comes before any answer.
/// Any other cause, an answer of the server among them, is not.
fn transport_failed(error: &SyncError) -> bool {
    match error {
        SyncError::RoomList(room_list_service::Error::SlidingSync(sdk))
        | SyncError::EncryptionSync(encryption_sync_service::Error::SlidingSync(sdk)) => {
            matches!(sdk, matrix_sdk::Error::Http(http) if http_transport_failed(http))
        }
        _ => false,
    }
}

/// [`transport_failed`] for the SDK's HTTP error, through its cached form.
fn http_transport_failed(error: &HttpError) -> bool {
    match error {
        HttpError::Reqwest(error) => no_answer(error),
        HttpError::Cached(inner) => http_transport_failed(inner),
        _ => false,
    }
}

/// Whether reqwest failed before the server answered: a request that could
/// not be sent or whose connection closed first (`is_request`, connecting
/// among them) or that timed out (reqwest 0.13.5 `error.rs`, read
/// 2026-12-19). A redirect the egress policy refused, a body that failed to
/// read or decode, and a builder error all follow an answer or come before
/// any network, so they are not a lost network.
fn no_answer(error: &matrix_sdk::reqwest::Error) -> bool {
    error.is_request() || error.is_timeout()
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
    /// Whether the step asks for the account's send queue to be switched on
    /// (SQ-4, D320).
    pub switch_queue: bool,
    /// Whether sync came back after it was offline (PL-26).
    pub returned: bool,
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

    /// A cell for an account of the registry, in the `state` the core gives
    /// it as it is listed (CW-1, CW-4), published on `events`.
    #[must_use]
    pub fn restored(events: mpsc::UnboundedSender<AccountEvent>, state: AccountState) -> Self {
        tracing::info!(
            name: log_events::ACCOUNT_STATE_CHANGED,
            from = "none",
            state = state_name(state),
            cause = "restore"
        );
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

    /// The state as the core's rules about a return of sync read it.
    #[must_use]
    pub fn phase(&self) -> SyncPhase {
        sync_phase(self.get())
    }

    /// Logs why sync ended, if `report` says that it did: once for each
    /// reason, since an account that stays offline fails again at each
    /// restart. `failing` holds the reasons logged since sync worked last.
    pub(super) fn log_failure(&self, report: &SyncState, failing: &mut Vec<Fault>) {
        let fault = match report {
            SyncState::Error(error) => Some(Fault::of_sync(error)),
            _ => None,
        };
        let Some(fault) = told_anew(self.get(), fault, failing) else {
            return;
        };
        let Fault { why, status, code } = fault;
        tracing::warn!(name: log_events::ACCOUNT_SYNC_FAILED, why, status, code);
    }

    /// The sync service reported its state.
    pub fn sync_reported(&self, report: SyncReport) -> Stepped {
        self.step("sync", |current| after_sync(current, report))
    }

    /// A sync response arrived (AS-16). A step that leaves the state as it
    /// was publishes nothing and logs nothing: the room list reports each
    /// response, and `Syncing` is told once.
    pub fn responded(&self) -> Stepped {
        let mut state = self.state.lock().unwrap();
        let last = *state;
        let next = after_sync_response(last);
        if next == last {
            return Stepped {
                next,
                refresh_facts: false,
                switch_queue: false,
                returned: false,
                heard: !self.events.is_closed(),
            };
        }
        *state = next;
        tracing::info!(
            name: log_events::ACCOUNT_STATE_CHANGED,
            from = state_name(last),
            state = state_name(next),
            cause = "sync_answer"
        );
        let heard = self.events.send(AccountEvent::State(next)).is_ok();
        Stepped {
            next,
            refresh_facts: refresh_due(sync_phase(last), sync_phase(next)),
            switch_queue: switches_on(last, next),
            returned: sync_returned(sync_phase(last), sync_phase(next)),
            heard,
        }
    }

    /// The homeserver rejected the access token, with its `soft_logout`
    /// flag.
    pub fn token_rejected(&self, soft_logout: bool) -> Stepped {
        self.step("token", |current| after_unknown_token(current, soft_logout))
    }

    /// The actor was shut down.
    pub fn stopped(&self) -> Stepped {
        self.step("stop", after_stop)
    }

    /// The account's connect gate reported, for an account under `policy`
    /// (AS-11).
    pub fn bridge_reported(
        &self,
        policy: kyubi_core::egress::NetworkPolicy,
        report: BridgeReport,
    ) -> Stepped {
        self.step("tor", |current| after_bridge(current, policy, report))
    }

    /// The homeserver answered the check of D13: whether it offers
    /// simplified sliding sync (AS-13).
    pub fn server_checked(&self, supported: bool) -> Stepped {
        self.step("server", |current| after_server_check(current, supported))
    }

    /// One step: the state is read, the core is asked, and its answer is
    /// kept, logged where it is another state, and published before another
    /// step can read the state. `cause` names what reported, for the log.
    fn step(&self, cause: &'static str, ask: impl FnOnce(AccountState) -> AccountState) -> Stepped {
        let mut state = self.state.lock().unwrap();
        let last = *state;
        let next = ask(last);
        *state = next;
        if next != last {
            tracing::info!(
                name: log_events::ACCOUNT_STATE_CHANGED,
                from = state_name(last),
                state = state_name(next),
                cause
            );
        }
        let heard = self.events.send(AccountEvent::State(next)).is_ok();
        Stepped {
            next,
            refresh_facts: refresh_due(sync_phase(last), sync_phase(next)),
            switch_queue: switches_on(last, next),
            returned: sync_returned(sync_phase(last), sync_phase(next)),
            heard,
        }
    }
}

/// The reason to log of a report that came in `state`, if it is not among
/// `failing`, those logged already. An account that syncs has none. There
/// are as many as a [`Fault`] has words, statuses and codes.
fn told_anew(state: AccountState, fault: Option<Fault>, failing: &mut Vec<Fault>) -> Option<Fault> {
    if state == AccountState::Syncing {
        failing.clear();
    }
    let anew = fault.filter(|fault| !failing.contains(fault))?;
    failing.push(anew);
    Some(anew)
}

#[cfg(test)]
mod tests {
    use kyubi_core::account_state::AccountState;

    use super::told_anew;
    use crate::fault::Fault;

    #[test]
    fn a_reason_is_told_once_until_sync_works() {
        let lost = Some(Fault::plain("timeout"));
        let refused = Some(Fault::plain("connection_refused"));
        let mut failing = Vec::new();
        let mut told = |state, fault| told_anew(state, fault, &mut failing);
        assert_eq!(told(AccountState::Syncing, lost), lost);
        // The service reports in between that it starts again.
        assert_eq!(told(AccountState::Offline, None), None);
        assert_eq!(told(AccountState::Offline, lost), None);
        assert_eq!(told(AccountState::Offline, refused), refused);
        // A network that comes and goes gives the two in turns.
        assert_eq!(told(AccountState::Offline, lost), None);
        assert_eq!(told(AccountState::Offline, refused), None);
        assert_eq!(told(AccountState::Syncing, refused), refused);
    }
}
