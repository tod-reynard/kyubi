// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Restarting an account in place: with another connection, or on new Tor
//! circuits ([D541, D542](../../../docs/architecture.md#decision-records);
//! [verification.md §121](../../../docs/verification.md#121-editing-an-account)).
//!
//! The order is what keeps the two connections apart. The old actor is
//! stopped and its runtime, with every socket of it, ended; then the
//! registry is written; then what it holds is read back, and the core says
//! whether the account starts with that. A write that failed never brings
//! an account back to a connection that shows the address.
//!
//! The next actor goes on with the table of keys of the last, so that the
//! window's panels keep what they are about.
//!
//! A profile may be disconnected while one of its accounts restarts, by a
//! window that knows only the account's old handle. The manager sees to it
//! that nothing starts in a profile that is left, and that what was started
//! just before is stopped with the rest.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::account_edit::{
    AfterStop, RestartAnswer, RestartAsk, RestartRefusal, after_stop, may_restart,
};
use kyubi_core::network::policy_check;
use tokio::sync::{OwnedRwLockReadGuard, RwLock, oneshot};

use super::actor::{AccountHandle, ActorHandle, Command, KeyTable};
use super::manager::{ClientSettings, Listing, Manager, Only, RestoreInputs, Seeds, restore_all};
use super::{DEFAULT_POLICY_DEFAULT, endpoint, url_parts};
use crate::log_events;
use crate::storage::{AcctId, NetworkPolicy, RegistryEntry};

/// Why an account is not restarted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRestart {
    /// The core's reason.
    Refused(RestartRefusal),
    /// The address of the proxy or of the SOCKS server is none.
    BadAddress,
    /// The registry has no such account, or cannot be read.
    NoAccount,
}

/// The accounts that are restarted, for the one manager of the process.
#[derive(Default)]
pub(super) struct Restarts {
    state: Mutex<State>,
    /// Told when a restart ends.
    ended: Condvar,
    /// Held for reading by each restart until its new actor is known here.
    running: Arc<RwLock<()>>,
}

#[derive(Default)]
struct State {
    busy: HashSet<AcctId>,
    /// Those of them that `network.require_tor` came on for since they
    /// began.
    tor_required: HashSet<AcctId>,
    /// The profiles that are being disconnected.
    leaving: HashSet<String>,
    /// The actor each account was last given by a restart, and its profile.
    started: HashMap<AcctId, (String, ActorHandle)>,
}

/// That a profile is being disconnected, until this is dropped.
pub(super) struct Leaving {
    restarts: Arc<Restarts>,
    profile: String,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        self.restarts.state().leaving.remove(&self.profile);
    }
}

/// One restart under way, until this is dropped.
struct Running {
    restarts: Arc<Restarts>,
    acct: AcctId,
    _held: OwnedRwLockReadGuard<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut state = self.restarts.state();
        state.busy.remove(&self.acct);
        state.tor_required.remove(&self.acct);
        drop(state);
        self.restarts.ended.notify_all();
    }
}

impl Restarts {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// From now on nothing starts in `profile`.
    pub(super) fn leave(self: &Arc<Self>, profile: &str) -> Leaving {
        self.state().leaving.insert(profile.to_owned());
        Leaving {
            restarts: Arc::clone(self),
            profile: profile.to_owned(),
        }
    }

    /// Waits for the restarts under way, then stops what restarts have
    /// started in `profile`, which [`Self::leave`] was called for.
    pub(super) async fn stop_started(&self, profile: &str) {
        let _none_runs = self.running.write().await;
        let started: Vec<ActorHandle> = {
            let mut state = self.state();
            let of_it = state.started.extract_if(|_acct, (of, _)| of == profile);
            of_it.map(|(_acct, (_, handle))| handle).collect()
        };
        for handle in started {
            stop(&handle).await;
        }
    }

    /// Waits until no restart runs, for at most `limit`. Blocks the thread.
    pub(super) fn wait(&self, limit: Duration) {
        let runs = |state: &mut State| !state.busy.is_empty();
        let ended = self.ended.wait_timeout_while(self.state(), limit, runs);
        drop(ended);
    }

    /// Lets a restart of `acct` begin, unless one runs or a profile is just
    /// being left.
    fn begin(self: &Arc<Self>, acct: AcctId) -> Option<Running> {
        let held = Arc::clone(&self.running).try_read_owned().ok()?;
        if !self.state().busy.insert(acct) {
            return None;
        }
        Some(Running {
            restarts: Arc::clone(self),
            acct,
            _held: held,
        })
    }
}

/// Tells the actor of `handle` to stop, and waits for its end.
async fn stop(handle: &dyn AccountHandle) {
    let (done, stopped) = oneshot::channel();
    let _sent = handle.command(Command::Stop { done });
    // A gone actor drops the question, which means the same.
    let _answered_or_gone = stopped.await;
}

/// The connection's name in the registry's file for its own endpoint: the
/// address of the proxy or the SOCKS server.
fn address(network: &NetworkPolicy) -> Option<&str> {
    match network {
        NetworkPolicy::Direct | NetworkPolicy::Tor => None,
        NetworkPolicy::Proxy { url } => Some(url),
        NetworkPolicy::TorExternal { external_socks } => Some(external_socks),
    }
}

/// What the core is asked for: `to`, or without one new circuits.
fn ask(entry: &RegistryEntry, to: Option<&NetworkPolicy>) -> RestartAsk {
    to.map_or(RestartAsk::NewCircuit, |to| RestartAsk::Change {
        to: to.kind(),
        same_endpoint: address(to) == address(&entry.network),
    })
}

impl Manager {
    pub(super) fn entry(&self, acct: AcctId) -> Option<RegistryEntry> {
        let accounts = self.shared.book.registry().ok()?.accounts;
        accounts.into_iter().find(|entry| entry.acct == acct)
    }

    /// The connection the registry has for `acct`, with the address it goes
    /// through, for the user to change; none where it cannot be read.
    #[must_use]
    pub fn network_of(&self, acct: AcctId) -> Option<NetworkPolicy> {
        self.entry(acct).map(|entry| entry.network)
    }

    /// Whether `acct` may be restarted, with the connection `to` or else on
    /// new circuits (AE-1, AE-2), and whether the registry is written for
    /// it. `settings` are the account's own, `busy` says that another act on
    /// the account is under way. Nothing is changed or sent.
    ///
    /// # Errors
    ///
    /// Why not.
    pub fn may_restart(
        &self,
        acct: AcctId,
        to: Option<&NetworkPolicy>,
        settings: ClientSettings,
        busy: bool,
    ) -> Result<bool, NoRestart> {
        let entry = self.entry(acct).ok_or(NoRestart::NoAccount)?;
        let busy = busy || self.restarts.state().busy.contains(&acct);
        self.may_restart_entry(&entry, to, settings, busy)
    }

    fn may_restart_entry(
        &self,
        entry: &RegistryEntry,
        to: Option<&NetworkPolicy>,
        settings: ClientSettings,
        busy: bool,
    ) -> Result<bool, NoRestart> {
        let with = to.unwrap_or(&entry.network);
        let homeserver =
            url_parts(&entry.homeserver, "homeserver").map_err(|_none| NoRestart::BadAddress)?;
        let proxy = endpoint(with).map_err(|_none| NoRestart::BadAddress)?;
        let check = policy_check(
            &homeserver,
            with.kind(),
            proxy.as_ref(),
            settings.require_tor,
            self.shared.env,
            self.shared.detect_environment,
            DEFAULT_POLICY_DEFAULT,
            &self.shared.harness,
        );
        match may_restart(entry.network.kind(), ask(entry, to), check, busy) {
            RestartAnswer::Restart { write } => Ok(write),
            RestartAnswer::Refused(why) => Err(NoRestart::Refused(why)),
        }
    }

    /// Restarts the account of `handle` with the connection `to`, or without
    /// one on new Tor circuits: stops its actor and waits for its end,
    /// writes the registry, and starts it again as the registry then says.
    /// The new actor keeps the old one's keys. `inputs` hold the account's
    /// settings; its start waits for no random delay (D541).
    ///
    /// The answer comes once the account starts again. It is `None` when it
    /// does not: its connection could not be written and the one it has
    /// would show the address (AE-3), or its profile is no longer active.
    ///
    /// # Errors
    ///
    /// As [`Self::may_restart`]; nothing was stopped then.
    pub fn restart(
        &self,
        handle: Arc<dyn AccountHandle>,
        to: Option<NetworkPolicy>,
        busy: bool,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let acct = handle.acct();
        let entry = self.entry(acct).ok_or(NoRestart::NoAccount)?;
        let settings = inputs
            .accounts
            .get(&acct)
            .copied()
            .unwrap_or_else(|| self.shared.profile_settings(&entry.profile));
        let write = self.may_restart_entry(&entry, to.as_ref(), settings, busy)?;
        let asked = ask(&entry, to.as_ref());
        // Written exactly when the core says so.
        let network = to.filter(|_| write);
        self.again(handle, entry, Some(asked), network, inputs, seeds)
    }

    /// Starts the account of `handle`, which a restart left stopped, with
    /// the connection the registry has for it. The user asks for this by
    /// itself, told which connection that is.
    ///
    /// # Errors
    ///
    /// When it has no entry, or is just being restarted.
    pub fn start_stopped(
        &self,
        handle: Arc<dyn AccountHandle>,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let entry = self.entry(handle.acct()).ok_or(NoRestart::NoAccount)?;
        self.again(handle, entry, None, None, inputs, seeds)
    }

    /// `network.require_tor` came on for `acct`, which may be restarted just
    /// now with the settings it had: its next actor hears of it before it
    /// starts (NP-4).
    pub fn require_tor_of(&self, acct: AcctId) {
        let mut state = self.restarts.state();
        if state.busy.contains(&acct) {
            state.tor_required.insert(acct);
        }
    }

    fn again(
        &self,
        handle: Arc<dyn AccountHandle>,
        entry: RegistryEntry,
        asked: Option<RestartAsk>,
        network: Option<NetworkPolicy>,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let running = self
            .restarts
            .begin(entry.acct)
            .ok_or(NoRestart::Refused(RestartRefusal::Busy))?;
        let inputs = RestoreInputs {
            spread: HashSet::new(),
            ..inputs
        };
        let (done, answer) = oneshot::channel();
        let again = Again {
            asked,
            network,
            table: handle.table().unwrap_or_default(),
            profile: entry.profile,
            shared: self.shared.clone(),
            active: Arc::clone(&self.active),
            running,
        };
        self.runtime.spawn(async move {
            let listing = again.run(handle, inputs, seeds).await;
            if let Err(Some(unheard)) = done.send(listing) {
                // The window is gone, and with it who would stop the account.
                stop_unheard(unheard).await;
            }
        });
        Ok(answer)
    }
}

async fn stop_unheard(listing: Listing) {
    for row in listing.rows.await.unwrap_or_default() {
        stop(&row.handle).await;
    }
}

/// A restart that was let begin.
struct Again {
    /// What the core is asked with; none where the user asked for a start
    /// with the connection it has.
    asked: Option<RestartAsk>,
    network: Option<NetworkPolicy>,
    table: KeyTable,
    profile: String,
    shared: super::manager::Shared,
    active: Arc<Mutex<HashSet<String>>>,
    running: Running,
}

impl Again {
    async fn run(
        self,
        handle: Arc<dyn AccountHandle>,
        mut inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Option<Listing> {
        let acct = handle.acct();
        stop(handle.as_ref()).await;
        drop(handle);
        let changed = self.network.is_some();
        let mut written = false;
        if let Some(network) = self.network {
            let book = Arc::clone(&self.shared.book);
            written = tokio::task::spawn_blocking(move || book.set_network(acct, &network))
                .await
                .is_ok_and(|written| matches!(written, Ok(true)));
            // The address it shares with others may be another one now
            // (D590).
            self.shared.linked.touch();
        }
        // Read back, whatever became of the write.
        let holds = self.shared.book.registry().ok().and_then(|registry| {
            let mut accounts = registry.accounts.into_iter();
            accounts.find(|entry| entry.acct == acct)
        });
        let holds = holds.map(|entry| entry.network.kind());
        let next = match (self.asked, holds) {
            (Some(asked), holds) => after_stop(asked, written, holds),
            (None, Some(policy)) => AfterStop::Start(policy),
            (None, None) => AfterStop::StayStopped,
        };
        let restarts = Arc::clone(&self.running.restarts);
        let active = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&self.profile);
        let starts = matches!(next, AfterStop::Start(_))
            && active
            && !restarts.state().leaving.contains(&self.profile);
        tracing::info!(
            name: log_events::ACCOUNT_REROUTED,
            changed,
            written,
            started = starts
        );
        // Known here, since what lists or starts the account next may be
        // another window, or this one after the account has moved.
        if next == AfterStop::StayStopped {
            self.shared.held().insert(acct);
        }
        if !starts {
            return None;
        }
        self.shared.held().remove(&acct);
        if restarts.state().tor_required.contains(&acct) {
            let of_profile = self.shared.profile_settings(&self.profile);
            let settings = inputs.accounts.entry(acct).or_insert(of_profile);
            settings.require_tor = true;
        }
        let (rows_tx, rows) = oneshot::channel();
        let (read_tx, read) = oneshot::channel();
        tokio::spawn(restore_all(
            self.shared,
            self.profile.clone(),
            Some(Only {
                acct,
                again: Some(self.table.next()),
            }),
            inputs,
            seeds,
            rows_tx,
            read_tx,
        ));
        let rows = rows.await.ok()?;
        // Known here before the window hears of it, and before this restart
        // counts as ended.
        if let Some(row) = rows.first() {
            let started = (self.profile, row.handle.clone());
            restarts.state().started.insert(acct, started);
        }
        let (forward, forwarded) = oneshot::channel();
        let _kept = forward.send(rows);
        Some(Listing {
            rows: forwarded,
            read,
        })
    }
}
