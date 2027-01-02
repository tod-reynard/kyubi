// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The application's one `kyubi-tor` helper, started for the accounts that
//! need it (D312,
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! The supervisor (`kyubi_net::tor`) runs one helper and gives each account
//! its slots. This file owns the supervisor: the first [`AccountTor`]
//! starts it, and it stops a little after the last one is gone, so a login
//! that failed and is tried again finds Tor still connected. Whether a
//! helper is needed is the core's answer
//! (`kyubi_core::network::helper_needed`, RS-9), asked at both ends.
//!
//! A lease is asked for only after the core admitted the account
//! (`super::may_start`), so Tails and Whonix, where the `tor` policy is
//! refused, never start a helper (NP-5).

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::helper_needed;
use kyubi_net::RandomError;
pub use kyubi_net::tor::{CircuitAsker, Hop, TorStatus};
use kyubi_net::tor::{HelperCommand, Supervisor, TorConfig, TorDirs, TorLease};
use tokio::sync::watch;

/// How long the helper stays after its last account is gone.
pub const LINGER: Duration = Duration::from_secs(60);

/// What the helper is started with.
#[derive(Clone, Debug)]
pub struct TorSetup {
    /// The helper's program.
    pub command: HelperCommand,
    /// Where it keeps its state and cache.
    pub dirs: TorDirs,
    /// The bridges and transports.
    pub config: TorConfig,
    /// The resolved `privacy.timing.startup_delay_max_secs`, the bound of
    /// each account's delay before its gate opens (TM-10).
    pub gate_delay_max_secs: u32,
    /// How long the helper stays after its last account is gone:
    /// [`LINGER`], or less in a test.
    pub linger: Duration,
}

/// The one supervisor of the application, started when an account needs it.
/// Cheap to clone; all clones are one service.
#[derive(Clone)]
pub struct TorService(Arc<Service>);

struct Service {
    setup: TorSetup,
    runtime: tokio::runtime::Handle,
    running: Mutex<Running>,
    /// `None` while no helper runs.
    status: watch::Sender<Option<TorStatus>>,
}

#[derive(Default)]
struct Running {
    supervisor: Option<Supervisor>,
    /// How many [`AccountTor`]s there are.
    held: usize,
    /// Counts the changes of `held`, so that a stop that was planned before
    /// a newer one does nothing.
    changes: u64,
}

impl Running {
    /// Whether the accounts that hold a lease need a helper.
    fn needed(&self) -> bool {
        helper_needed(&vec![NetworkPolicy::Tor; self.held])
    }
}

impl std::fmt::Debug for TorService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TorService").finish_non_exhaustive()
    }
}

impl TorService {
    /// A service that starts its helper with `setup` on `runtime`, once an
    /// account needs it.
    #[must_use]
    pub fn new(runtime: tokio::runtime::Handle, setup: TorSetup) -> Self {
        Self(Arc::new(Service {
            setup,
            runtime,
            running: Mutex::default(),
            status: watch::channel(None).0,
        }))
    }

    fn lock(&self) -> MutexGuard<'_, Running> {
        // Plain data, changed in whole steps.
        self.0
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The slots and gate of one account, and with them the helper, which
    /// starts now if it does not run. `asked_for` says that the user has
    /// just asked for this login or this restart, so the gate opens without
    /// a random delay.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system's random source fails.
    pub fn lease(&self, asked_for: bool) -> Result<AccountTor, RandomError> {
        let hold = self.hold();
        let supervisor = self.supervisor();
        let lease = if asked_for {
            // A start the user asked for tries again after the supervisor
            // gave up; an account that only starts does not.
            if matches!(supervisor.status(), TorStatus::GaveUp { .. }) {
                supervisor.user_restart();
            }
            supervisor.lease_for_login()
        } else {
            supervisor.lease()
        }?;
        Ok(AccountTor { lease, _hold: hold })
    }

    /// Counts one more account.
    fn hold(&self) -> Hold {
        let mut running = self.lock();
        running.held += 1;
        running.changes += 1;
        Hold(self.clone())
    }

    /// The running supervisor, started if there is none.
    fn supervisor(&self) -> Supervisor {
        let mut running = self.lock();
        if let Some(supervisor) = &running.supervisor {
            return supervisor.clone();
        }
        // The supervisor spawns its task on the current runtime.
        let _entered = self.0.runtime.enter();
        let setup = &self.0.setup;
        let supervisor = Supervisor::start(
            setup.command.clone(),
            setup.dirs.clone(),
            setup.config.clone(),
            setup.gate_delay_max_secs,
        );
        running.supervisor = Some(supervisor.clone());
        drop(running);
        // Passes its status on until it stops, which ends the channel.
        let mut status = supervisor.watch_status();
        let service = self.clone();
        self.0.status.send_replace(Some(supervisor.status()));
        self.0.runtime.spawn(async move {
            while status.changed().await.is_ok() {
                let now = status.borrow_and_update().clone();
                let running = service.lock();
                if running.supervisor.is_some() {
                    service.0.status.send_replace(Some(now));
                }
                drop(running);
            }
        });
        supervisor
    }

    /// The helper's status as it changes, for the window: `None` while no
    /// helper runs.
    #[must_use]
    pub fn status(&self) -> watch::Receiver<Option<TorStatus>> {
        self.0.status.subscribe()
    }

    /// The user's "Restart Tor". It does nothing while no account uses Tor.
    pub fn restart(&self) {
        if let Some(supervisor) = &self.lock().supervisor {
            supervisor.user_restart();
        }
    }

    /// One account fewer. When none needs the helper any more, it stops
    /// after [`TorSetup::linger`], unless an account came in between.
    fn let_go(&self) {
        let mut running = self.lock();
        running.held -= 1;
        running.changes += 1;
        if running.needed() {
            return;
        }
        let planned = running.changes;
        drop(running);
        let service = self.clone();
        self.0.runtime.spawn(async move {
            tokio::time::sleep(service.0.setup.linger).await;
            let mut running = service.lock();
            if running.changes == planned {
                // Dropping the last handle stops the helper.
                running.supervisor = None;
                service.0.status.send_replace(None);
            }
        });
    }
}

/// Counts one account that needs the helper, until it is dropped.
struct Hold(TorService);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.let_go();
    }
}

/// One account's slots and gate, which keep the helper running. Dropping it
/// removes the slots from the helper.
pub struct AccountTor {
    // Dropped before the hold: the supervisor still takes the slots back.
    lease: TorLease,
    _hold: Hold,
}

impl std::fmt::Debug for AccountTor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountTor").finish_non_exhaustive()
    }
}

impl AccountTor {
    /// The account's lease, for its client.
    #[must_use]
    pub fn lease(&self) -> &TorLease {
        &self.lease
    }
}
