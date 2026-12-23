// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asking for the account's own keys again when its device reads as
//! unverified although it could have signed itself (D393, bug B336;
//! [accounts-and-crypto.md](../../../../../docs/accounts-and-crypto.md#encryption)).
//!
//! `kyubi_core::identity_reset::own_keys_step` decides whether the account
//! asks and after which wait. This file reads the facts it takes, keeps its
//! state, its one timer and its one request, and carries out what it answers
//! (D15, D18). The actor tells it what happened:
//!
//! 1. [`watch`] reports a change of the device's or the recovery's state,
//!    which follows the private keys, and once the state at the start; a
//!    flow that ended and a `Recover` command are read after as well.
//! 2. A step of an identity reset is read before its call is made, so a
//!    request that is out has ended when the reset asks the server.
//! 3. The account is online again at the first answer of a run, when its
//!    state came back to `Syncing` (GT-13, the signal that refreshes the
//!    server's facts), and at the first answer after sync rested for a reset.

use std::pin::Pin;
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::identity_reset::{
    OwnDevice, OwnKeys, OwnKeysAction, OwnKeysFacts, OwnKeysInput, own_keys_step,
};
use matrix_sdk::Client;
use matrix_sdk::encryption::VerificationState;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Sleep;
use tracing::Instrument as _;

use super::restart::SyncSignal;
use crate::account::crypto::Incoming;
use crate::account::identity_reset;
use crate::log_events;

/// The account's requests for its own keys: the core's state, and what is
/// under way for it.
pub(super) struct Asking {
    state: OwnKeys,
    /// The timer the core's last wait set.
    pub(super) timer: Option<Pin<Box<Sleep>>>,
    /// The request that is out, and its number.
    request: Option<(u64, JoinHandle<()>)>,
    /// The number of the last request, by which the answer of one that was
    /// dropped is told from the next one's.
    last: u64,
    /// Whether sync has started, or started again after it rested for a
    /// reset, and nothing has answered it yet.
    unanswered: bool,
}

impl Asking {
    /// Nothing asked and nothing under way.
    pub(super) fn new() -> Self {
        Self {
            state: OwnKeys::start(),
            timer: None,
            request: None,
            last: 0,
            unanswered: true,
        }
    }

    /// Notes that sync starts again after a rest.
    pub(super) const fn sync_resumes(&mut self) {
        self.unanswered = true;
    }

    /// Ends the request that is out, and waits until it has ended.
    pub(super) async fn drop_request(&mut self) {
        if let Some((_, request)) = self.request.take() {
            request.abort();
            let _ended = request.await;
        }
    }
}

impl super::Actor {
    /// Tells the core what happened, with the facts as they read now, and
    /// carries out its answer.
    pub(super) async fn own_keys(&mut self, input: OwnKeysInput) {
        let encryption = self.client.encryption();
        let facts = OwnKeysFacts {
            device: match encryption.verification_state().get() {
                VerificationState::Unknown => OwnDevice::Unknown,
                VerificationState::Unverified => OwnDevice::Unverified,
                VerificationState::Verified => OwnDevice::Verified,
            },
            holds_key: encryption
                .cross_signing_status()
                .await
                .map(|status| status.has_self_signing),
            reset: self.reset.stage(),
        };
        let (state, action) = own_keys_step(self.asking.state, input, facts);
        self.asking.state = state;
        match action {
            None => {}
            Some(OwnKeysAction::Wait { ms }) => {
                self.asking.timer = Some(Box::pin(tokio::time::sleep(Duration::from_millis(
                    u64::from(ms),
                ))));
            }
            Some(OwnKeysAction::Ask) => self.ask_own_keys(),
            Some(OwnKeysAction::DropRequest) => self.asking.drop_request().await,
        }
    }

    /// Asks the homeserver for the account's own user's keys on a task of
    /// its own, which hands back [`Incoming::OwnKeysAnswered`] however the
    /// request ended. A device that the server has without a signature is
    /// signed, as recovering it should have.
    fn ask_own_keys(&mut self) {
        self.asking.last += 1;
        let number = self.asking.last;
        tracing::info!(name: log_events::ACCOUNT_OWN_KEYS_ASKED, number);
        let client = self.client.clone();
        let incoming = self.incoming.clone();
        let busy = self.busy.raise();
        let request = async move {
            // What it changed is read afterwards, from the store.
            if identity_reset::ask_and_sign(&client).await.is_err() {
                tracing::warn!(
                    name: log_events::ACCOUNT_COMMAND_FAILED,
                    command = "ask_own_keys"
                );
            }
            let _sent = incoming.send(Incoming::OwnKeysAnswered(number));
            drop(busy);
        };
        self.asking.request = Some((number, tokio::spawn(request.in_current_span())));
    }

    /// The request of `number` ended. One that was dropped before the actor
    /// heard of its end is not the one that is out.
    pub(super) async fn own_keys_answered(&mut self, number: u64) {
        if self
            .asking
            .request
            .take_if(|(out, _)| *out == number)
            .is_some()
        {
            self.own_keys(OwnKeysInput::Answered).await;
        }
    }

    /// Reads one forwarded sync signal: the first answer of a run, and the
    /// first after sync rested for a reset, bring the account online.
    pub(super) async fn own_keys_first_answer(&mut self, signal: SyncSignal) {
        if let SyncSignal::List(list) = signal
            && kyubi_core::sync_restart::responded(list)
            && std::mem::take(&mut self.asking.unanswered)
        {
            self.own_keys(OwnKeysInput::Online).await;
        }
    }
}

/// Tells the actor to read the facts: at the start, and at each change of the
/// device's or the recovery's state.
pub(super) async fn watch(client: Client, incoming: mpsc::UnboundedSender<Incoming>) {
    let encryption = client.encryption();
    let recovery = encryption.recovery();
    let mut device = encryption.verification_state();
    let mut recovery = std::pin::pin!(recovery.state_stream());
    while incoming.send(Incoming::OwnKeysMoved).is_ok() {
        tokio::select! {
            Some(_device) = device.next() => {}
            Some(_recovery) = recovery.next() => {}
            else => return,
        }
    }
}
