// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Switching the account's send queue on again, so that what it kept after
//! a failure goes out (D320, bug B39; "Kept sends", component 99 of
//! [verification.md](../../../../../docs/verification.md)).
//!
//! matrix-sdk 0.20.1 switches a room's send queue off when a request fails
//! with an error it calls recoverable, and keeps the request
//! (`send_queue/mod.rs`, `RoomSendQueueUpdate::SendError`). When the queue
//! is switched on again is the core's (`kyubi_core::send_queue`): this file
//! keeps the core's count and the one timer the core's plans set (D15,
//! D18).
//!
//! The order of the steps, which the core's contracts assume:
//!
//! 1. The subscription to the client's updates is made before the sync
//!    service starts, so no failure of a request an earlier run left is
//!    missed. [`Resend::take`] converts each update and asks
//!    `after_send_report`, with whether the timer is pending read from the
//!    timer itself.
//! 2. A step of the account's state that leads into `Syncing` asks for a
//!    switch ([`super::state::Stepped::switch_queue`]), which the command
//!    loop comes to on its own.
//! 3. When the timer ends it is cleared first. Then, as after an ask, the
//!    state is read and `switch_due` says whether the queue is switched on
//!    ([`super::Actor::switch_queue_if_due`]).
//!
//! A switch before the room list is complete for the run waits for that
//! moment. To the core's model that is a switch the actor has still to
//! come to.
//!
//! The timer lives in the command loop, so it ends with the actor. A switch
//! is `SendQueue::set_enabled(true)` on the account's own `Client`: it
//! builds nothing and changes no route (D6).

use std::pin::Pin;
use std::time::Duration;

use kyubi_core::send_queue::{ResendPlan, Resends, SendReport, after_send_report, switch_due};
use kyubi_core::sync_restart::{RESTART_BOUNDS, RestartBounds};
use matrix_sdk::send_queue::{RoomSendQueueUpdate, SendQueueUpdate};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::time::Sleep;

use crate::log_events;

/// The account's kept sends: the core's count, the bounds of its delays,
/// the one pending timer, and what the command loop hears.
pub(super) struct Resend {
    resends: Resends,
    bounds: RestartBounds,
    /// The timer the core's last plan started; none when no try waits.
    pub(super) timer: Option<Pin<Box<Sleep>>>,
    /// The updates of every room's queue. None once the queue is gone.
    pub(super) updates: Option<broadcast::Receiver<SendQueueUpdate>>,
    /// One message for each step that asked for a switch.
    pub(super) asked: mpsc::UnboundedReceiver<()>,
    /// Whether the room list was complete once in this run.
    rooms_known: bool,
    /// Whether a switch waits for that.
    waits: bool,
}

impl Resend {
    /// No failure counted and no timer, with `bounds`, or the core's
    /// [`RESTART_BOUNDS`] for none.
    pub(super) fn new(
        bounds: Option<RestartBounds>,
        updates: broadcast::Receiver<SendQueueUpdate>,
        asked: mpsc::UnboundedReceiver<()>,
    ) -> Self {
        Self {
            resends: Resends::new(),
            bounds: bounds.unwrap_or(RESTART_BOUNDS),
            timer: None,
            updates: Some(updates),
            asked,
            rooms_known: false,
            waits: false,
        }
    }

    /// The room list is complete for this run. Whether a switch waited for
    /// it, which the actor comes to now.
    pub(super) fn rooms_are_known(&mut self) -> bool {
        self.rooms_known = true;
        std::mem::take(&mut self.waits)
    }

    /// Hands one report to the core, keeps its count and carries out its
    /// plan.
    pub(super) fn take(&mut self, report: SendReport) {
        let (resends, plan) = after_send_report(
            self.resends,
            report,
            self.timer.is_some(),
            super::restart::seed(),
            self.bounds,
        );
        self.resends = resends;
        match plan {
            ResendPlan::Keep => {}
            ResendPlan::After { ms } => {
                tracing::debug!(name: log_events::ACCOUNT_RESEND_ARMED, ms, failures = self.resends.failures());
                self.timer = Some(Box::pin(tokio::time::sleep(Duration::from_millis(
                    u64::from(ms),
                ))));
            }
        }
    }
}

impl super::Actor {
    /// The timer ended, or a step into `Syncing` asked: every room's queue
    /// is switched on if the core says so for the state the account holds
    /// now (SQ-5). A signed-out, paused, stopped or bridge-less account
    /// sends nothing.
    ///
    /// Until the room list is complete once in this run
    /// (`super::super::saved::list_complete`), the switch waits: what an
    /// earlier run left would otherwise go out by the encryption and the
    /// members its rooms had then.
    pub(super) async fn switch_queue_if_due(&mut self) {
        if !self.resend.rooms_known {
            self.resend.waits = true;
            return;
        }
        let state = self.state.get();
        if switch_due(state) {
            tracing::debug!(name: log_events::ACCOUNT_SEND_QUEUE_ENABLED, state = super::state_name(state));
            self.client.send_queue().set_enabled(true).await;
            self.uploads.look();
        }
    }
}

/// Waits for the next report of the send queue; once the queue is gone, never
/// ends. Cancel safe, as `broadcast::Receiver::recv` is.
pub(super) async fn heard(
    updates: &mut Option<broadcast::Receiver<SendQueueUpdate>>,
) -> SendReport {
    if let Some(receiver) = updates {
        match receiver.recv().await {
            Ok(update) => return report_of(&update.update),
            Err(RecvError::Lagged(_)) => return SendReport::Missed,
            Err(RecvError::Closed) => *updates = None,
        }
    }
    std::future::pending().await
}

/// An update of the send queue as the core reads it, without the room, the
/// request and the error.
fn report_of(update: &RoomSendQueueUpdate) -> SendReport {
    match update {
        RoomSendQueueUpdate::SentEvent { .. } => SendReport::Sent,
        RoomSendQueueUpdate::SendError { is_recoverable, .. } => SendReport::Failed {
            recoverable: *is_recoverable,
        },
        RoomSendQueueUpdate::NewLocalEvent(_)
        | RoomSendQueueUpdate::CancelledLocalEvent { .. }
        | RoomSendQueueUpdate::ReplacedLocalEvent { .. }
        | RoomSendQueueUpdate::RetryEvent { .. }
        | RoomSendQueueUpdate::MediaUpload { .. } => SendReport::Other,
    }
}
