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
//!
//! An account the user pauses or connects takes the same way (D594): its
//! actor ends, the registry learns what it is to hold, and the account is
//! listed again in its place, at rest or starting. What it is then is the
//! core's (`kyubi_core::connect_when`), asked with the state its last actor
//! left it in.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::account_edit::{
    AfterStop, RestartAnswer, RestartAsk, RestartRefusal, after_stop, may_restart,
};
use kyubi_core::connect_when::{self, Act, Cause};
use kyubi_core::egress::NetworkPolicy as Policy;
use kyubi_core::network::policy_check;
use kyubi_core::profiles::Phase;
use tokio::sync::{OwnedRwLockReadGuard, RwLock, oneshot};

use super::actor::{AccountHandle, ActorHandle, Command, KeyTable};
use super::manager::{
    ClientSettings, Listing, Manager, Only, Opening, RestoreInputs, Seeds, restore_all,
};
use super::{DEFAULT_POLICY_DEFAULT, endpoint, url_parts};
use crate::log_events;
use crate::storage::exits::Seeker;
use crate::storage::{AcctId, NetworkPolicy, RegistryEntry};

/// Why an account is not restarted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRestart {
    /// The core's reason.
    Refused(RestartRefusal),
    /// The address of the proxy or of the SOCKS server is none.
    BadAddress,
    /// Another account has the VPN exit by now, or it is held for another
    /// (D1390).
    ExitTaken,
    /// The registry has no such account, or cannot be read.
    NoAccount,
    /// A change of its connection left it stopped (AE-3).
    Held,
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
    /// Those of them that `network.tor.required` came on for since they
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
        NetworkPolicy::Proxy { url, .. } => Some(url),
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
        // Asked again when it is written; here nothing was stopped yet.
        if let Some(to) = to
            && self.shared.book.exit_is_taken(entry.acct, to)
        {
            return Err(NoRestart::ExitTaken);
        }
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
        self.again(handle, entry, Why::Change { asked, network }, inputs, seeds)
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
        self.again(handle, entry, Why::AsBefore, inputs, seeds)
    }

    /// Pauses the account of `handle` (D594): stops its actor and waits for
    /// its end, and lists the account again, at rest. `by_hand` says that
    /// the user asked for it, which the registry then keeps; an account
    /// that paused by itself is connected again when the user turns to it.
    ///
    /// The answer comes once nothing of the account runs. Its
    /// [`Listed::unsaved`](super::manager::Listed::unsaved) says that the
    /// registry could not be written: the account then rests for this run
    /// only.
    ///
    /// # Errors
    ///
    /// When it has no entry, or is just being restarted; nothing was
    /// stopped then.
    pub fn pause(
        &self,
        handle: Arc<dyn AccountHandle>,
        by_hand: bool,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let entry = self.entry(handle.acct()).ok_or(NoRestart::NoAccount)?;
        self.again(handle, entry, Why::Pause { by_hand }, inputs, seeds)
    }

    /// Connects the account of `handle`, which rests, in its place (D594,
    /// D595): the registry holds it as enabled from then on. One that does
    /// not rest stays what it is. Its start waits for no random delay.
    ///
    /// # Errors
    ///
    /// As [`Self::pause`], and when a change of its connection left it
    /// stopped: that one starts through [`Self::start_stopped`] only.
    pub fn connect(
        &self,
        handle: Arc<dyn AccountHandle>,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let acct = handle.acct();
        if self.shared.held().contains(&acct) {
            return Err(NoRestart::Held);
        }
        let entry = self.entry(acct).ok_or(NoRestart::NoAccount)?;
        self.again(handle, entry, Why::Connect, inputs, seeds)
    }

    /// `network.tor.required` came on for `acct`, which may be restarted just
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
        why: Why,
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
            why,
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

/// What an account's actor is replaced for.
enum Why {
    /// Another connection or new circuits: what the core is asked with, and
    /// what the registry is to hold, where that is something else.
    Change {
        asked: RestartAsk,
        network: Option<NetworkPolicy>,
    },
    /// The user asked for a start with the connection it has, after a change
    /// left it stopped.
    AsBefore,
    /// The user paused it, or it paused by itself.
    Pause { by_hand: bool },
    /// It is to be connected after a rest.
    Connect,
}

/// A restart that was let begin.
struct Again {
    why: Why,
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
        let last = self.shared.last_state(acct);
        // A pause leaves one that a change held back as it is (AE-3).
        let lets_go = !matches!(self.why, Why::Pause { .. });
        let opening = match self.why {
            Why::Change { asked, network } => {
                if !change(&self.shared, acct, asked, network).await {
                    return None;
                }
                Opening::Again(last)
            }
            Why::AsBefore => {
                let known = connection_of(&self.shared, acct).is_some();
                log_events::ended!(
                    known, info | warn,
                    name: log_events::ACCOUNT_REROUTED,
                    changed = false,
                    written = false,
                    started = known
                );
                if !known {
                    self.shared.held().insert(acct);
                    return None;
                }
                // For one that rests this is the user's own word to connect
                // it.
                let mode = inputs.mode_of(acct);
                if connect_when::connects(Phase::Active, last, false, mode, Cause::Connect) {
                    Opening::Act(last, Act::Connected { keys: true })
                } else {
                    Opening::Again(last)
                }
            }
            Why::Pause { by_hand: true } => Opening::Act(last, Act::PausedByHand),
            Why::Pause { by_hand: false } => Opening::Act(last, Act::PausedByItself),
            Why::Connect => Opening::Act(last, Act::Connected { keys: true }),
        };
        if let Opening::Act(last, act) = opening {
            keep_standing(&self.shared, acct, last, act).await;
        }
        let restarts = Arc::clone(&self.running.restarts);
        let active = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&self.profile);
        // Nothing starts, nor is listed, in a profile that is being left.
        if !active || restarts.state().leaving.contains(&self.profile) {
            return None;
        }
        if lets_go {
            self.shared.held().remove(&acct);
        }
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
                again: Some((self.table.next(), opening)),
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

/// The connection the registry has for `acct` now.
fn connection_of(shared: &super::manager::Shared, acct: AcctId) -> Option<Policy> {
    let mut accounts = shared.book.registry().ok()?.accounts.into_iter();
    accounts
        .find(|entry| entry.acct == acct)
        .map(|entry| entry.network.kind())
}

/// Writes the connection `network` for `acct`, whose actor has ended, and
/// answers whether the account may go on with what the registry then holds
/// (AE-3). One that may not is held back for as long as kyubi runs.
async fn change(
    shared: &super::manager::Shared,
    acct: AcctId,
    asked: RestartAsk,
    network: Option<NetworkPolicy>,
) -> bool {
    let changed = network.is_some();
    let mut written = false;
    if let Some(network) = network {
        let book = Arc::clone(&shared.book);
        let write = move || {
            let written = book.set_network(acct, &network);
            // An exit that was drawn for it and not written is nobody's.
            book.release_exit(Seeker::Account(acct));
            written
        };
        written = tokio::task::spawn_blocking(write)
            .await
            .is_ok_and(|written| matches!(written, Ok(true)));
        // The address it shares with others may be another one now
        // (D590).
        shared.linked.touch();
    }
    // Read back, whatever became of the write.
    let next = after_stop(asked, written, connection_of(shared, acct));
    let started = matches!(next, AfterStop::Start(_));
    log_events::ended!(
        started && written == changed, info | warn,
        name: log_events::ACCOUNT_REROUTED,
        changed,
        written,
        started
    );
    // Known here, since what lists or starts the account next may be
    // another window, or this one after the account has moved.
    if !started {
        shared.held().insert(acct);
    }
    started
}

/// Has the registry hold what `act` leaves of an account in state `last`
/// (CW-4). Where it cannot be written, this run goes by the answer all the
/// same.
async fn keep_standing(
    shared: &super::manager::Shared,
    acct: AcctId,
    last: super::actor::AccountState,
    act: Act,
) {
    let Some(before) = shared.enabled(acct) else {
        return;
    };
    let enabled = connect_when::after_act(last, before, act).enabled;
    let book = Arc::clone(&shared.book);
    let written = tokio::task::spawn_blocking(move || book.set_enabled(acct, enabled))
        .await
        .is_ok_and(|written| matches!(written, Ok(true)));
    shared.unsaved(acct, (!written).then_some(enabled));
    log_events::ended!(
        written, info | warn,
        name: log_events::ACCOUNT_RESTED,
        act = act_name(act),
        written
    );
}

/// The act's name in the log.
const fn act_name(act: Act) -> &'static str {
    match act {
        Act::PausedByHand => "paused_by_hand",
        Act::PausedByItself => "paused_by_itself",
        Act::Connected { .. } => "connected",
        Act::SignedIn { .. } => "signed_in",
    }
}
