// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A running `tor` account's connect gate (AS-11, D312).
//!
//! While the gate is shut the account's client reaches nothing (fail-closed
//! rule 7), and the account waits for Tor. When it opens again for that
//! client, sync starts again. The gate opens on the helper's port, and a
//! client only passes a gate that is open on the port it was built for. A
//! helper that came back on another port therefore leaves the account
//! waiting: building its client again is not built yet (TODO.md, the
//! `kyubi-tor` helper). The helper asks for its old port first, so that
//! takes another program that took the port in between.

use kyubi_core::account_state::{AccountState, BridgeReport};
use kyubi_core::egress::NetworkPolicy;
use tokio::sync::oneshot;

use super::super::tor_service::{AccountTor, Hop};

/// The account's gate, and what it last said.
pub(super) struct Bridge {
    tor: Option<AccountTor>,
    open: bool,
}

impl Bridge {
    /// The gate of an account whose client was just built, so it was open:
    /// if it has shut since, that is the first change.
    pub(super) fn new(tor: Option<AccountTor>) -> Self {
        Self { tor, open: true }
    }

    /// Has the helper answer `done` with the circuits the account's open
    /// connections use (D1350), and nothing else: no request is made. An
    /// account without kyubi's own Tor gives no answer.
    pub(super) fn tell_circuits(&self, done: oneshot::Sender<Vec<Vec<Hop>>>) {
        if let Some(tor) = &self.tor {
            let answer = tor.lease().circuits();
            tokio::spawn(async move {
                if let Ok(circuits) = answer.await {
                    let _gone = done.send(circuits);
                }
            });
        }
    }

    /// Waits until the gate opens or shuts for the account's client.
    /// Without a gate, and once the supervisor is gone, never ends.
    pub(super) async fn changed(&mut self) -> bool {
        if let Some(tor) = &self.tor
            && let Some(open) = tor.lease().served_changed(self.open).await
        {
            self.open = open;
            return open;
        }
        std::future::pending().await
    }
}

impl super::Actor {
    /// Reports the gate to the account's state, and starts sync again when
    /// the core says the account is starting.
    pub(super) async fn bridge_changed(&mut self, open: bool) {
        let report = if open {
            BridgeReport::Ready
        } else {
            BridgeReport::Down
        };
        let stepped = self.state.bridge_reported(NetworkPolicy::Tor, report);
        if stepped.next == AccountState::Starting && !self.start_waits() {
            // The gate may have shut on a request for the own user's keys.
            self.asking.sync_resumes();
            self.sync.start().await;
        }
    }
}
