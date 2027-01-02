// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The supervisor of the `kyubi-tor` helper
//! ([privacy-and-security.md, The kyubi-tor helper](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! It decides nothing (D15, D18). It turns what the helper does (its
//! `listening` and `bootstrap` lines, its exit) into
//! [`kyubi_core::network::HelperEvent`]s with a time, calls
//! [`restart_step`], keeps the state it gets back and carries out the
//! [`Command`]s in order: close the gates, spawn after the delay given,
//! resend `configure` and every `add_client`, tell clients the port moved,
//! open the gates, give up. Spawning, waiting and the connect gate are
//! async control flow, EX-4; reading the helper's lines is EX-5.
//!
//! The feeding contract of `restart_step`: an instance's lines are fed
//! before its `Exited`, exactly one `Exited` is fed per instance the helper
//! ended itself, none for an instance the supervisor stopped, and lines of
//! an instance that is no longer current are dropped.
//!
//! Each [`TorLease`] is one account's pair of slots, its own and the
//! throwaway slot of its onboarding attempt, with random credentials kept
//! in memory for the life of the process and registered again with every
//! new helper instance, and the account's [`ConnectGate`].
//!
//! The core also answers the supervisor's smaller questions: whether a new
//! lease's `add_client` goes out now and whether its gate is scheduled to
//! open ([`lease_admission`], RS-8), and how long each account's gate waits
//! before it opens, from a fresh random seed per account and opening
//! ([`gate_open_delay`], TM-10), so a helper restart never reopens every
//! Tor account in the same instant (D11). A spawn that fails is fed as
//! [`HelperEvent::SpawnFailed`] (RS-7). Whether a helper is needed at all
//! is [`kyubi_core::network::helper_needed`] (RS-9), which the supervisor's
//! owner asks.
//!
//! What the supervisor does not do yet (TODO.md, "The kyubi-tor helper"):
//! `dormant` is never sent, and a new port is announced through
//! [`TorLease::access`], but nothing rebuilds a running account's client
//! yet.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::network::{
    Command, GateOpening, HelperEvent, Phase, SupervisorState, lease_admission, opening_port,
    restart_step, schedule_opening,
};
use kyubi_core::timing::gate_open_delay;
use secrecy::ExposeSecret;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::gate::ConnectGate;
use crate::log_events;
use crate::socks::{RandomError, SocksCredentials, SocksEndpoint, SocksSlots};

mod line;

pub use line::Hop;
use line::{HelperLine, percent};

/// The helper's file name, next to the `kyubi` executable.
#[cfg(windows)]
const HELPER_FILE: &str = "kyubi-tor.exe";
#[cfg(not(windows))]
const HELPER_FILE: &str = "kyubi-tor";

/// How long a stopped helper has to exit on EOF before it is killed.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// How to start the helper: always the binary next to the running
/// executable, with no extra argument. Its path is not configurable. Only a
/// build with the `helper-override` feature, which only the dev-only
/// `kyubi-e2e` crate enables, can name another binary and add arguments,
/// for the harness's fake helper and its private Tor network (D44, D45).
#[derive(Clone, Debug)]
pub struct HelperCommand {
    program: PathBuf,
    extra: Vec<OsString>,
}

/// Why the supervisor could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum SupervisorError {
    /// The running executable's directory is unknown.
    #[error("the running executable's directory is unknown")]
    NoExecutableDir,
}

impl HelperCommand {
    /// `kyubi-tor` next to the running executable.
    ///
    /// # Errors
    ///
    /// [`SupervisorError::NoExecutableDir`] when the running executable's
    /// path is unknown.
    pub fn beside_executable() -> Result<Self, SupervisorError> {
        let exe = std::env::current_exe().map_err(|_io| SupervisorError::NoExecutableDir)?;
        let dir = exe.parent().ok_or(SupervisorError::NoExecutableDir)?;
        Ok(Self {
            program: dir.join(HELPER_FILE),
            extra: Vec::new(),
        })
    }

    /// Another binary with extra arguments: the harness's fake helper, or
    /// the real helper built with `test-network` and its network file.
    #[cfg(feature = "helper-override")]
    #[must_use]
    pub fn harness(program: PathBuf, extra: Vec<OsString>) -> Self {
        Self { program, extra }
    }
}

/// Where the helper keeps arti's state and cache: `<data>/tor/state` and
/// `<cache>/tor`.
#[derive(Clone, Debug)]
pub struct TorDirs {
    /// `--state-dir`.
    pub state: PathBuf,
    /// `--cache-dir`.
    pub cache: PathBuf,
}

/// The `configure` message: `network.tor.bridges` and
/// `network.tor.transports`.
#[derive(Clone, Debug, Default)]
pub struct TorConfig {
    /// Bridge lines.
    pub bridges: Vec<String>,
    /// Transport name to executable path.
    pub transports: BTreeMap<String, String>,
}

/// What the supervisor reports, for the status bar and for clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TorStatus {
    /// No helper has reported ready since the gates last closed.
    Waiting {
        /// The last bootstrap percentage, if any.
        percent: Option<u8>,
        /// Whether arti said it is blocked.
        blocked: bool,
    },
    /// The gates are open, on this port.
    Ready {
        /// The helper's SOCKS port on `127.0.0.1`.
        port: u16,
    },
    /// The supervisor gave up after repeated exits.
    GaveUp {
        /// Whether to say kyubi's Tor component may be out of date.
        maybe_outdated: bool,
    },
}

/// What a client of a `tor` account needs: the helper's endpoint and the
/// account's gate.
#[derive(Clone, Debug)]
pub struct HelperAccess {
    /// `127.0.0.1:<port>`.
    pub endpoint: SocksEndpoint,
    /// The account's gate.
    pub gate: ConnectGate,
}

/// The helper is not available: the supervisor gave up or is gone.
#[derive(Debug, thiserror::Error)]
pub enum TorUnavailable {
    /// The supervisor gave up after repeated exits.
    #[error("Tor gave up after repeated exits of the helper")]
    GaveUp,
    /// The supervisor has stopped.
    #[error("the Tor supervisor has stopped")]
    Stopped,
}

/// The supervisor. Dropping every handle stops the helper.
#[derive(Clone)]
pub struct Supervisor {
    tx: mpsc::UnboundedSender<Msg>,
    status: watch::Receiver<TorStatus>,
}

impl std::fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervisor").finish_non_exhaustive()
    }
}

impl Supervisor {
    /// Spawns the first helper instance, with port hint 0, and supervises
    /// it on the current tokio runtime. The caller starts a supervisor only
    /// while [`kyubi_core::network::helper_needed`] says one is needed (RS-9).
    /// Each account's gate waits a delay of up to `gate_delay_max_secs`
    /// seconds before it opens (TM-10): the resolved
    /// `privacy.timing.startup_delay_max_secs`, or 0 in tests.
    #[must_use]
    pub fn start(
        command: HelperCommand,
        dirs: TorDirs,
        config: TorConfig,
        gate_delay_max_secs: u32,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let (status_tx, status) = watch::channel(TorStatus::Waiting {
            percent: None,
            blocked: false,
        });
        let actor = Actor {
            command,
            dirs,
            config,
            gate_delay_max_secs,
            core: SupervisorState::started(),
            started: Instant::now(),
            instance: 0,
            child: None,
            events: mpsc::unbounded_channel(),
            spawn_at: None,
            port_hint: 0,
            leases: BTreeMap::new(),
            pending_opens: Vec::new(),
            percent: None,
            blocked: false,
            status: status_tx,
            asked: 0,
            asking: BTreeMap::new(),
        };
        tokio::spawn(actor.run(rx));
        Self { tx, status }
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> TorStatus {
        self.status.borrow().clone()
    }

    /// Registers one account's slots, its own and its onboarding attempt's
    /// throwaway slot, each with fresh random credentials, and its gate.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system's random source fails.
    pub fn lease(&self) -> Result<TorLease, RandomError> {
        self.lease_with(false)
    }

    /// Registers one account's slots as [`Supervisor::lease`] does, for a
    /// login the user has just asked for: its gate opens without the random
    /// delay the first time, since the user's own press set its time. Each
    /// later opening, after the helper started again, is delayed like any
    /// other account's (TM-10).
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system's random source fails.
    pub fn lease_for_login(&self) -> Result<TorLease, RandomError> {
        self.lease_with(true)
    }

    fn lease_with(&self, prompt: bool) -> Result<TorLease, RandomError> {
        let slots = Arc::new(SocksSlots::random()?);
        let id = random_u64()?;
        let account_slot = random_u64()?;
        let throwaway_slot = random_u64()?;
        let (gate_tx, gate_rx) = watch::channel(None);
        let _sent = self.tx.send(Msg::Lease {
            id,
            slots: Arc::clone(&slots),
            account_slot,
            throwaway_slot,
            gate: gate_tx,
            prompt,
        });
        Ok(TorLease {
            id,
            slots,
            throwaway_slot: Mutex::new(Some(throwaway_slot)),
            gate: gate_rx,
            handed: Mutex::new(None),
            status: self.status.clone(),
            tx: self.tx.clone(),
        })
    }

    /// The status as it changes, for the window.
    #[must_use]
    pub fn watch_status(&self) -> watch::Receiver<TorStatus> {
        self.status.clone()
    }

    /// The user's "Restart Tor" action.
    pub fn user_restart(&self) {
        let _sent = self.tx.send(Msg::UserRestart);
    }
}

/// One account's slots and gate. Dropping it removes both slots from the
/// helper and drops the gate.
pub struct TorLease {
    id: u64,
    slots: Arc<SocksSlots>,
    throwaway_slot: Mutex<Option<u64>>,
    /// The account's gate: the port it is open on, or `None` while closed.
    gate: watch::Receiver<Option<u16>>,
    /// The port of the last access handed out by [`TorLease::ready`].
    handed: Mutex<Option<u16>>,
    status: watch::Receiver<TorStatus>,
    tx: mpsc::UnboundedSender<Msg>,
}

impl std::fmt::Debug for TorLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TorLease").finish_non_exhaustive()
    }
}

impl TorLease {
    /// The account's slot credentials.
    #[must_use]
    pub fn slots(&self) -> &SocksSlots {
        &self.slots
    }

    /// The helper's endpoint and a gate for a client built for it, if the
    /// account's gate is open now. The gate is tied to that port: if the
    /// helper later moves to another port, the client stays shut and must
    /// be rebuilt from a new `access`.
    #[must_use]
    pub fn access(&self) -> Option<HelperAccess> {
        let port = (*self.gate.borrow())?;
        Some(HelperAccess {
            endpoint: SocksEndpoint::helper(port),
            gate: ConnectGate::new(self.gate.clone(), port),
        })
    }

    /// Waits until the account's gate is open, and returns the helper's
    /// endpoint and a gate for a client built for it.
    ///
    /// # Errors
    ///
    /// [`TorUnavailable`] when the supervisor gives up or stops.
    pub async fn ready(&self) -> Result<HelperAccess, TorUnavailable> {
        let mut status = self.status.clone();
        let mut gate = self.gate.clone();
        loop {
            if let TorStatus::GaveUp { .. } = *status.borrow_and_update() {
                return Err(TorUnavailable::GaveUp);
            }
            if let Some(access) = self.access() {
                *self.handed.lock().unwrap() = Some(access.endpoint.port());
                return Ok(access);
            }
            tokio::select! {
                changed = status.changed() => changed.map_err(|_gone| TorUnavailable::Stopped)?,
                changed = gate.changed() => changed.map_err(|_gone| TorUnavailable::Stopped)?,
            }
        }
    }

    /// Waits as [`TorLease::ready`] does, also while the supervisor has
    /// given up: the user can start Tor again, and an account that waits
    /// for it then goes on. Answers whether the gate is open; not so once
    /// the supervisor has stopped.
    pub async fn opened(&self) -> bool {
        self.gate.clone().wait_for(Option::is_some).await.is_ok()
    }

    /// Waits until the supervisor has not given up: the start of a login,
    /// which has just asked it to try again ([`Supervisor::user_restart`]).
    /// A supervisor that stopped is left for [`TorLease::ready`] to report.
    pub async fn trying(&self) {
        let mut status = self.status.clone();
        let _gone = status
            .wait_for(|status| !matches!(status, TorStatus::GaveUp { .. }))
            .await;
    }

    /// Whether the client built last from [`TorLease::ready`] may connect:
    /// the account's gate is open on the port that client was built for.
    #[must_use]
    pub fn serves_client(&self) -> bool {
        let handed = *self.handed.lock().unwrap();
        handed.is_some() && *self.gate.borrow() == handed
    }

    /// Waits until the answer of [`TorLease::serves_client`] is no longer
    /// `served`, and gives the new one; `None` once the supervisor stopped.
    pub async fn served_changed(&self, served: bool) -> Option<bool> {
        let mut gate = self.gate.clone();
        loop {
            gate.borrow_and_update();
            let now = self.serves_client();
            if now != served {
                return Some(now);
            }
            gate.changed().await.ok()?;
        }
    }

    /// Asks the helper which circuits the account's open connections use, as
    /// arti has them in its memory: nothing goes over the network (D1351).
    /// Each is its hops in order, that of the newest connection first. The
    /// answer is dropped without one when no helper runs or it ends first.
    #[must_use]
    pub fn circuits(&self) -> oneshot::Receiver<Vec<Vec<Hop>>> {
        let (done, answer) = oneshot::channel();
        self.circuit_asker().ask(done);
        answer
    }

    /// What asks as [`TorLease::circuits`] does where the lease itself is
    /// out of reach. It does not keep the slots.
    #[must_use]
    pub fn circuit_asker(&self) -> CircuitAsker {
        CircuitAsker {
            lease: self.id,
            tx: self.tx.clone(),
        }
    }

    /// Removes the throwaway slot once the login it served is over
    /// (privacy-and-security.md, Onboarding).
    pub fn remove_throwaway(&self) {
        let slot = self.throwaway_slot.lock().unwrap().take();
        if let Some(slot) = slot {
            let _sent = self.tx.send(Msg::RemoveSlot {
                lease: self.id,
                slot,
            });
        }
    }
}

/// Asks which circuits a lease's account uses, for as long as the lease
/// lasts.
#[derive(Clone)]
pub struct CircuitAsker {
    lease: u64,
    tx: mpsc::UnboundedSender<Msg>,
}

impl std::fmt::Debug for CircuitAsker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CircuitAsker").finish_non_exhaustive()
    }
}

impl CircuitAsker {
    /// Has the helper answer `done` as [`TorLease::circuits`] says. Once
    /// the lease is gone, `done` is dropped.
    pub fn ask(&self, done: oneshot::Sender<Vec<Vec<Hop>>>) {
        let _sent = self.tx.send(Msg::Circuits {
            lease: self.lease,
            done,
        });
    }
}

impl Drop for TorLease {
    fn drop(&mut self) {
        let _sent = self.tx.send(Msg::Unlease { id: self.id });
    }
}

fn random_u64() -> Result<u64, RandomError> {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).map_err(|_os| RandomError)?;
    Ok(u64::from_le_bytes(raw))
}

enum Msg {
    Lease {
        id: u64,
        slots: Arc<SocksSlots>,
        account_slot: u64,
        throwaway_slot: u64,
        gate: watch::Sender<Option<u16>>,
        prompt: bool,
    },
    RemoveSlot {
        lease: u64,
        slot: u64,
    },
    Circuits {
        lease: u64,
        done: oneshot::Sender<Vec<Vec<Hop>>>,
    },
    Unlease {
        id: u64,
    },
    UserRestart,
}

/// One lease, as the supervisor keeps it.
struct Held {
    slots: Arc<SocksSlots>,
    account_slot: u64,
    throwaway_slot: Option<u64>,
    gate: watch::Sender<Option<u16>>,
    /// Whether the next opening of the gate waits no random delay: the
    /// first one of a login the user asked for.
    prompt: bool,
}

/// What the helper's reader tasks report.
enum Event {
    Line {
        instance: u64,
        line: HelperLine,
    },
    Exited {
        instance: u64,
        code: Option<i32>,
    },
    /// The instance could not be started.
    SpawnFailed {
        instance: u64,
    },
}

/// The running helper instance.
struct Running {
    stdin: ChildStdin,
    kill: oneshot::Sender<()>,
}

struct Actor {
    command: HelperCommand,
    dirs: TorDirs,
    config: TorConfig,
    gate_delay_max_secs: u32,
    core: SupervisorState,
    started: Instant,
    instance: u64,
    child: Option<Running>,
    events: (mpsc::UnboundedSender<Event>, mpsc::UnboundedReceiver<Event>),
    spawn_at: Option<Instant>,
    port_hint: u16,
    leases: BTreeMap<u64, Held>,
    /// Gates to open, each at its time, with the opening the core scheduled
    /// it as (RS-10). Closing the gates voids every one, so they are dropped
    /// then.
    pending_opens: Vec<(Instant, u64, GateOpening)>,
    percent: Option<u8>,
    blocked: bool,
    status: watch::Sender<TorStatus>,
    /// The number of the last question about circuits, of any instance.
    asked: u64,
    /// The questions about circuits that the current instance has not
    /// answered, by their numbers.
    asking: BTreeMap<u64, oneshot::Sender<Vec<Vec<Hop>>>>,
}

impl Actor {
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        // `SupervisorState::started()` is the state after the first spawn,
        // with port hint 0.
        self.spawn();
        loop {
            let next_open = self.pending_opens.iter().map(|(at, ..)| *at).min();
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(msg) => self.message(msg).await,
                    None => break,
                },
                Some(event) = self.events.1.recv() => self.event(event).await,
                () = sleep_until(self.spawn_at), if self.spawn_at.is_some() => {
                    self.spawn_at = None;
                    self.spawn();
                }
                () = sleep_until(next_open), if next_open.is_some() => self.open_due(),
            }
        }
        self.stop();
    }

    fn now_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// Feeds one event to the core and carries out its commands in order.
    async fn feed(&mut self, ev: HelperEvent) {
        let (next, commands) = restart_step(&self.core, ev);
        self.core = next;
        for command in commands {
            match command {
                Command::CloseGates => self.close_gates(),
                Command::Spawn {
                    after_secs,
                    port_hint,
                } => {
                    self.port_hint = port_hint;
                    self.spawn_at = Some(Instant::now() + Duration::from_secs(after_secs.into()));
                }
                Command::Resend => self.resend().await,
                // Gates reopen on the new port only, so a client built for
                // the old one stays shut (`ConnectGate`) until it is rebuilt
                // from a new `TorLease::access`; nothing rebuilds running
                // clients yet (TODO.md).
                Command::RebuildClients => {}
                Command::OpenGates => self.schedule_opens(),
                Command::GiveUp { maybe_outdated } => {
                    tracing::error!(name: log_events::TOR_GAVE_UP, maybe_outdated);
                    self.status
                        .send_replace(TorStatus::GaveUp { maybe_outdated });
                }
            }
        }
        self.publish();
    }

    fn publish(&self) {
        let status = match (self.core.phase(), self.core.port()) {
            (Phase::GaveUp, _) => return,
            (Phase::Ready, Some(port)) => TorStatus::Ready { port },
            _ => TorStatus::Waiting {
                percent: self.percent,
                blocked: self.blocked,
            },
        };
        self.status.send_if_modified(|old| {
            if *old == status {
                false
            } else {
                *old = status;
                true
            }
        });
    }

    fn close_gates(&mut self) {
        self.pending_opens.clear();
        for held in self.leases.values() {
            held.gate.send_replace(None);
        }
        tracing::info!(name: log_events::TOR_GATES, open = false);
    }

    fn schedule_opens(&mut self) {
        let ids: Vec<u64> = self.leases.keys().copied().collect();
        for id in ids {
            self.schedule_open(id);
        }
    }

    /// Schedules one account's gate to open after its own delay, drawn from
    /// a fresh seed (TM-10, D11), as an opening of the round the gates are
    /// open in (RS-10). Without a seed the gate stays closed: the fail-closed
    /// answer, which the next opening retries.
    fn schedule_open(&mut self, id: u64) {
        let Some(opening) = schedule_opening(&self.core) else {
            return;
        };
        let Ok(seed) = random_u64() else {
            tracing::warn!(name: log_events::TOR_GATE_KEPT_CLOSED, reason = "seed");
            return;
        };
        let prompt = self.leases.get(&id).is_some_and(|held| held.prompt);
        let max_secs = if prompt { 0 } else { self.gate_delay_max_secs };
        let secs = gate_open_delay(seed, max_secs);
        self.pending_opens.push((
            Instant::now() + Duration::from_secs(secs.into()),
            id,
            opening,
        ));
    }

    fn open_due(&mut self) {
        let now = Instant::now();
        let mut opened = false;
        let (due, waiting) = std::mem::take(&mut self.pending_opens)
            .into_iter()
            .partition(|(at, ..)| *at <= now);
        self.pending_opens = waiting;
        for (_, id, opening) in due {
            // Whether an opening still opens its gate, and on which port, is
            // the core's, asked of the state now (RS-10).
            let Some(port) = opening_port(&self.core, opening) else {
                continue;
            };
            if let Some(held) = self.leases.get_mut(&id) {
                held.prompt = false;
                held.gate.send_replace(Some(port));
                opened = true;
            }
        }
        if opened {
            tracing::info!(name: log_events::TOR_GATES, open = true);
        }
    }

    async fn message(&mut self, msg: Msg) {
        match msg {
            Msg::Lease {
                id,
                slots,
                account_slot,
                throwaway_slot,
                gate,
                prompt,
            } => {
                let held = Held {
                    slots,
                    account_slot,
                    throwaway_slot: Some(throwaway_slot),
                    gate,
                    prompt,
                };
                // RS-8: a helper that has listened was configured already
                // and gets the lease now; one that has not gets it in its
                // `Resend`. The lease is held before any other event.
                let admission = lease_admission(&self.core);
                let lines = admission.send_now.then(|| held_lines(&held));
                self.leases.insert(id, held);
                if let Some(lines) = lines {
                    self.write_lines(lines).await;
                }
                if admission.schedule_open {
                    self.schedule_open(id);
                }
            }
            Msg::RemoveSlot { lease, slot } => {
                if let Some(held) = self.leases.get_mut(&lease)
                    && held.throwaway_slot == Some(slot)
                {
                    held.throwaway_slot = None;
                    self.write_lines(vec![remove_line(slot)]).await;
                }
            }
            Msg::Circuits { lease, done } => {
                self.asking.retain(|_, done| !done.is_closed());
                if let (Some(held), Some(_)) = (self.leases.get(&lease), &self.child) {
                    self.asked += 1;
                    let line = circuits_line(self.asked, held.account_slot);
                    self.asking.insert(self.asked, done);
                    self.write_lines(vec![line]).await;
                }
            }
            Msg::Unlease { id } => {
                self.pending_opens.retain(|(_, open, _)| *open != id);
                if let Some(held) = self.leases.remove(&id) {
                    let mut lines = vec![remove_line(held.account_slot)];
                    lines.extend(held.throwaway_slot.map(remove_line));
                    self.write_lines(lines).await;
                }
            }
            Msg::UserRestart => self.feed(HelperEvent::UserRestart).await,
        }
    }

    async fn event(&mut self, event: Event) {
        match event {
            Event::Line {
                instance,
                line: HelperLine::Circuits { ask, circuits },
            } if instance == self.instance => {
                if let Some(done) = self.asking.remove(&ask) {
                    let _gone = done.send(circuits);
                }
            }
            Event::Line { instance, line } if instance == self.instance => {
                match &line {
                    HelperLine::Listening { port, protocol } => {
                        if *protocol != 1 {
                            tracing::warn!(name: log_events::TOR_HELPER_ERROR, kind = "protocol");
                        }
                        tracing::debug!(
                            name: log_events::TOR_HELPER_LISTENING,
                            new_port = self.core.port() != Some(*port)
                        );
                    }
                    HelperLine::Bootstrap {
                        frac,
                        ready,
                        blocked,
                        ..
                    } => {
                        self.percent = Some(percent(*frac));
                        let percent = self.percent.unwrap_or(0);
                        if blocked.is_some() && !self.blocked {
                            tracing::warn!(name: log_events::TOR_BLOCKED, percent);
                        }
                        self.blocked = blocked.is_some();
                        if *ready {
                            tracing::info!(name: log_events::TOR_BOOTSTRAP, percent, ready);
                        } else {
                            tracing::debug!(name: log_events::TOR_BOOTSTRAP, percent, ready);
                        }
                    }
                    // Answered above.
                    HelperLine::Circuits { .. } => {}
                    HelperLine::Error { kind, .. } => {
                        tracing::warn!(name: log_events::TOR_HELPER_ERROR, kind = kind.as_str());
                    }
                }
                if let Some(ev) = line.event(self.now_secs()) {
                    self.feed(ev).await;
                }
            }
            Event::Exited { instance, code } if instance == self.instance => {
                tracing::warn!(
                    name: log_events::TOR_HELPER_EXITED,
                    code = code.unwrap_or(0),
                    has_code = code.is_some()
                );
                self.child = None;
                self.asking.clear();
                let at_secs = self.now_secs();
                self.feed(HelperEvent::Exited { code, at_secs }).await;
            }
            Event::SpawnFailed { instance } if instance == self.instance => {
                self.child = None;
                let at_secs = self.now_secs();
                self.feed(HelperEvent::SpawnFailed { at_secs }).await;
            }
            // An instance that is no longer current.
            Event::Line { .. } | Event::Exited { .. } | Event::SpawnFailed { .. } => {}
        }
    }

    /// Starts a helper instance with the current port hint. A binary that
    /// cannot be started is fed as `SpawnFailed` (RS-7).
    fn spawn(&mut self) {
        self.instance += 1;
        // No other instance answers them.
        self.asking.clear();
        let instance = self.instance;
        let mut cmd = tokio::process::Command::new(&self.command.program);
        cmd.arg("--state-dir")
            .arg(&self.dirs.state)
            .arg("--cache-dir")
            .arg(&self.dirs.cache)
            .arg("--port-hint")
            .arg(self.port_hint.to_string())
            .args(&self.command.extra)
            // D20: the helper inherits no proxy or other variable from this
            // process. Windows needs SystemRoot to load its socket provider.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        #[cfg(windows)]
        {
            /// `CREATE_NO_WINDOW`: no console window for the helper.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        // In a statement of its own: the guard goes once it has started.
        let started = {
            let _alone = kyubi_platform::starting();
            cmd.spawn()
        };
        match started {
            Ok(mut child) => {
                tracing::info!(name: log_events::TOR_HELPER_SPAWNED, port_hint = self.port_hint);
                let (Some(stdin), Some(stdout), Some(stderr)) =
                    (child.stdin.take(), child.stdout.take(), child.stderr.take())
                else {
                    let _killed = child.start_kill();
                    return self.spawn_failed(instance, "pipes");
                };
                let (kill, kill_rx) = oneshot::channel();
                tokio::spawn(read_stdout(
                    instance,
                    child,
                    stdout,
                    kill_rx,
                    self.events.0.clone(),
                ));
                tokio::spawn(read_stderr(stderr));
                self.child = Some(Running { stdin, kill });
            }
            Err(_io) => self.spawn_failed(instance, "spawn"),
        }
    }

    fn spawn_failed(&self, instance: u64, reason: &'static str) {
        tracing::warn!(name: log_events::TOR_HELPER_SPAWN_FAILED, reason);
        let _sent = self.events.0.send(Event::SpawnFailed { instance });
    }

    /// `configure`, then `add_client` for every slot held.
    async fn resend(&mut self) {
        let mut lines = vec![configure_line(&self.config)];
        for held in self.leases.values() {
            lines.extend(held_lines(held));
        }
        self.write_lines(lines).await;
    }

    /// Writes protocol lines to the current instance. A write that fails is
    /// left to the instance's exit, which follows.
    async fn write_lines(&mut self, lines: Vec<zeroize::Zeroizing<String>>) {
        let Some(running) = self.child.as_mut() else {
            return;
        };
        for line in lines {
            if running.stdin.write_all(line.as_bytes()).await.is_err() {
                return;
            }
        }
        let _flushed = running.stdin.flush().await;
    }

    /// Stops the current instance: EOF on its stdin, then a kill if it has
    /// not exited after a grace period. Its exit is not fed to the core.
    fn stop(&mut self) {
        if let Some(running) = self.child.take() {
            // Later lines and the exit of this instance are not fed.
            self.instance += 1;
            drop(running.stdin);
            let kill = running.kill;
            tokio::spawn(async move {
                tokio::time::sleep(STOP_GRACE).await;
                let _killed = kill.send(());
            });
        }
    }
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Reads the helper's stdout until EOF, then waits for its exit, and
/// reports both. A line that is not protocol v1 is skipped.
async fn read_stdout(
    instance: u64,
    mut child: Child,
    stdout: tokio::process::ChildStdout,
    kill: oneshot::Receiver<()>,
    events: mpsc::UnboundedSender<Event>,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        match line::parse(&line) {
            Ok(line) => {
                let _sent = events.send(Event::Line { instance, line });
            }
            Err(_parse) => {
                tracing::warn!(name: log_events::TOR_HELPER_ERROR, kind = "unparsed_line");
            }
        }
    }
    let code = tokio::select! {
        status = child.wait() => status.ok().and_then(|s| s.code()),
        _killed = kill => {
            let _done = child.kill().await;
            None
        }
    };
    let _sent = events.send(Event::Exited { instance, code });
}

/// Passes each stderr line on as a log event, which kyubi's redactor
/// handles like any other (D22). The helper writes no host, credential or
/// slot there.
async fn read_stderr(stderr: tokio::process::ChildStderr) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::debug!(name: log_events::TOR_HELPER_LOG, line = line.as_str());
    }
}

fn configure_line(config: &TorConfig) -> zeroize::Zeroizing<String> {
    let mut line = serde_json::json!({
        "type": "configure",
        "bridges": config.bridges,
        "transports": config.transports,
    })
    .to_string();
    line.push('\n');
    zeroize::Zeroizing::new(line)
}

fn add_line(slot: u64, credentials: &SocksCredentials, kind: &str) -> zeroize::Zeroizing<String> {
    let mut line = serde_json::json!({
        "type": "add_client",
        "slot": slot,
        "user": credentials.user().expose_secret(),
        "pass": credentials.pass().expose_secret(),
        "kind": kind,
    })
    .to_string();
    line.push('\n');
    zeroize::Zeroizing::new(line)
}

fn remove_line(slot: u64) -> zeroize::Zeroizing<String> {
    zeroize::Zeroizing::new(format!("{{\"type\":\"remove_client\",\"slot\":{slot}}}\n"))
}

fn circuits_line(ask: u64, slot: u64) -> zeroize::Zeroizing<String> {
    zeroize::Zeroizing::new(format!(
        "{{\"type\":\"circuits\",\"ask\":{ask},\"slot\":{slot}}}\n"
    ))
}

fn held_lines(held: &Held) -> Vec<zeroize::Zeroizing<String>> {
    let mut lines = vec![add_line(held.account_slot, &held.slots.account, "account")];
    if let Some(slot) = held.throwaway_slot {
        lines.push(add_line(slot, &held.slots.throwaway, "throwaway"));
    }
    lines
}

/// Kani's bounded model check (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani) of the bootstrap percentage. It lives here and
/// not in `line.rs`, which the fuzz workspace includes by path and which
/// declares no `cfg(kani)`.
#[cfg(kani)]
mod model_check {
    use super::line::percent;

    /// Every `f32` the helper could send, NaN and the infinities included,
    /// becomes a percentage: never above 100, 0 for nothing done or no
    /// number, 100 for done.
    #[kani::proof]
    fn every_fraction_is_a_percentage() {
        let frac: f32 = kani::any();
        let p = percent(frac);
        assert!(p <= 100);
        if frac.is_nan() || frac <= 0.0 {
            assert!(p == 0);
        }
        if frac >= 1.0 {
            assert!(p == 100);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The helper is looked for in the running program's own directory,
    /// where every package and `just app-install` put it (D800), never on
    /// the PATH.
    #[test]
    fn the_helper_is_looked_for_beside_the_program() {
        let command = HelperCommand::beside_executable().expect("the test's own path");
        let test = std::env::current_exe().expect("the test's own path");
        assert_eq!(command.program.parent(), test.parent());
        assert!(command.program.is_absolute());
        let name = if cfg!(windows) {
            "kyubi-tor.exe"
        } else {
            "kyubi-tor"
        };
        assert_eq!(command.program.file_name(), Some(name.as_ref()));
    }

    /// The helper's lines in the fixture both workspaces read parse here,
    /// and the lines this side writes parse as the helper's input.
    #[test]
    fn the_shared_protocol_examples_parse() {
        let examples = include_str!("../../../tor/kyubi-tor/tests/protocol-v1.jsonl");
        let mut seen = 0;
        for raw in examples.lines().filter(|l| !l.trim().is_empty()) {
            let (dir, json) = raw.split_once(' ').expect("direction and line");
            if dir == "out" {
                line::parse(json).expect(json);
                seen += 1;
            }
        }
        assert!(seen >= 3);
        let inputs: Vec<String> = examples
            .lines()
            .filter_map(|l| l.strip_prefix("in "))
            .map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).expect("json");
                v["type"].as_str().expect("a type").to_owned()
            })
            .collect();
        let slots = SocksSlots::random().expect("randomness");
        for ours in [
            configure_line(&TorConfig::default()),
            add_line(7, &slots.account, "account"),
            add_line(8, &slots.throwaway, "throwaway"),
            remove_line(7),
            circuits_line(1, 7),
        ] {
            let v: serde_json::Value = serde_json::from_str(ours.trim_end()).expect("json");
            let kind = v["type"].as_str().expect("a type");
            assert!(inputs.iter().any(|t| t == kind), "{kind} is in the fixture");
            if kind == "add_client" {
                assert!(["account", "throwaway"].contains(&v["kind"].as_str().expect("kind")));
            }
        }
    }

    /// Each line kind reaches the core as its own event, with the time it
    /// is given, and an `error` line not at all.
    #[test]
    fn lines_become_the_events_they_name() {
        let event = |json: &str| line::parse(json).expect(json).event(42);
        assert!(matches!(
            event(r#"{"type":"listening","port":9150,"protocol":1}"#),
            Some(HelperEvent::Listening { port: 9150 })
        ));
        assert!(matches!(
            event(r#"{"type":"listening","port":9151,"protocol":2}"#),
            Some(HelperEvent::Listening { port: 9151 })
        ));
        assert!(matches!(
            event(r#"{"type":"bootstrap","frac":1.0,"ready":true,"blocked":null,"text":"done"}"#),
            Some(HelperEvent::Bootstrap {
                ready: true,
                at_secs: 42
            })
        ));
        assert!(
            event(r#"{"type":"error","kind":"add_client","text":"duplicate username"}"#).is_none()
        );
        let _too_large = line::parse(r#"{"type":"listening","port":70000,"protocol":1}"#)
            .expect_err("a port above 65535");
    }

    /// What the helper tells of a circuit is read whole and is in no text
    /// that could reach a log.
    #[test]
    fn circuits_are_read_and_stay_out_of_debug_texts() {
        let json = r#"{"type":"circuits","ask":4,"circuits":[[{"kind":"bridge"},
            {"kind":"relay","addresses":["192.0.2.1","2001:db8::1"]},{"kind":"onion"}]]}"#;
        let line = line::parse(json).expect("a line of the protocol");
        let text = format!("{line:?}");
        assert!(!text.contains("192.0.2") && !text.contains("2001"));
        assert!(line.event(1).is_none());
        let HelperLine::Circuits { ask: 4, circuits } = line else {
            panic!("another line");
        };
        let relay = Hop::Relay {
            addresses: vec![
                "192.0.2.1".parse().expect("an address"),
                "2001:db8::1".parse().expect("an address"),
            ],
        };
        assert_eq!(circuits, [[Hop::Bridge, relay, Hop::Onion]]);
    }

    #[test]
    fn percentages_are_clamped() {
        assert_eq!(percent(0.4375), 44);
        assert_eq!(percent(1.5), 100);
        assert_eq!(percent(-1.0), 0);
    }
}
