// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The Tor helper's supervision rule: whether the `kyubi-tor` helper is
//! needed, what the supervisor does when it exits, cannot be started,
//! listens, bootstraps, or the user restarts it, and what it does with a
//! lease an account takes.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md), "Tor
//! helper restart", properties RS-1 to RS-10. The supervisor in `kyubi-net`
//! turns stdout EOF, child exits, failed spawns and helper messages into
//! [`HelperEvent`]s with timestamps, calls [`restart_step`] with its
//! [`SupervisorState`], keeps the state it gets back, and carries out the
//! [`Command`]s in order. It asks [`lease_admission`] what to do with a new
//! lease, and its owner asks [`helper_needed`] whether there is to be a
//! helper at all. It decides nothing itself (D15, D18).
//!
//! The state starts as [`SupervisorState::started`], when the shell has
//! spawned the first helper instance with port hint 0, or has tried to. Every
//! later spawn is a [`Command::Spawn`]. A spawn that fails is fed as
//! `SpawnFailed`, the first one too. The shell feeds an instance's events
//! before that instance's `Exited`, feeds no `Exited` for a helper it stopped
//! itself, and feeds one `Exited` or one `SpawnFailed` for a spawn, never
//! both.
//!
//! What each event gets, by [`Phase`]:
//!
//! | Event | `Starting` | `Listening` | `Ready` | `GaveUp` |
//! |---|---|---|---|---|
//! | `Exited` | `CloseGates`, then `Spawn`, or `GiveUp` on the fifth exit within ten minutes | the same | the same | `CloseGates` |
//! | `SpawnFailed` | as `Exited` without a code | the same | the same | `CloseGates` |
//! | `Listening` | `Resend`, and `RebuildClients` for a new port | the same | `CloseGates` first, then the same | nothing |
//! | `Bootstrap`, ready | nothing; the time is kept | `OpenGates` | nothing | nothing |
//! | `Bootstrap`, not ready | nothing | nothing | nothing | nothing |
//! | `UserRestart` | nothing | nothing | nothing | `Spawn` at once |
//!
//! A lease taken in `Listening` or `Ready` is sent to the helper at once, and
//! one taken in `Starting` or `GaveUp` waits for the `Resend` of the next
//! instance that listens. Only a lease taken in `Ready` has an opening of its
//! gate scheduled at once; the others wait for `OpenGates`.
//!
//! An opening waits out a delay of its own (D11), and the gates may close
//! before the delay ends. So what the shell keeps for a gate it is to open is
//! a [`GateOpening`], which [`schedule_opening`] gives it, and when the delay
//! has run out it asks [`opening_port`] with the state it holds then.
//! `CloseGates` makes every opening scheduled before it void, for good: the
//! next `OpenGates` begins a new round, and the old openings are not of it.
//!
//! Times are seconds on one clock of the shell's choosing. A time earlier
//! than one already seen counts as within every window, so a clock that runs
//! backwards makes the supervisor give up sooner, never later. Both windows
//! include their last second.
use crate::egress::NetworkPolicy;
#[cfg(verus_only)]
use vstd::arithmetic::power2::{lemma_pow2_strictly_increases, lemma2_to64, pow2};
use vstd::prelude::*;

verus! {

/// RS-3. How long after a helper instance's first `ready` event an exit with
/// code 1 still counts as a sign of an outdated Tor component, in seconds.
pub const HELPER_OUTDATED_WINDOW_SECS: u64 = 120;

/// RS-3. The window in which [`EXIT_LIMIT`] exits make the supervisor give
/// up, in seconds: ten minutes.
pub const EXIT_WINDOW_SECS: u64 = 600;

/// RS-3. The number of exits within [`EXIT_WINDOW_SECS`] at which the
/// supervisor gives up. RS-6: the state keeps one exit fewer.
pub const EXIT_LIMIT: usize = 5;

/// RS-2. The longest wait before a restart, in seconds.
pub const BACKOFF_MAX_SECS: u32 = 60;

/// RS-2. The number of consecutive restarts the state counts. From the
/// seventh on, the wait is [`BACKOFF_MAX_SECS`] whatever the number, so
/// nothing is lost by counting no further.
pub const BACKOFF_STEPS: u8 = 7;

/// RS-10. The number of rounds of open gates the state counts. The round
/// with this number opens no gate, so that a round is never taken for an
/// earlier one of the same number. A round a second reaches it after more
/// than 500,000 million years.
pub const GATE_ROUND_LIMIT: u64 = u64::MAX;

/// RS-2. Backoff: the wait before the `n`-th consecutive restart, in seconds,
/// `min(2^(n-1), 60)`. There is no restart before the first, and `n == 0` has
/// no wait.
pub closed spec fn spec_backoff(n: nat) -> nat {
    if n == 0 {
        0
    } else if pow2((n - 1) as nat) < BACKOFF_MAX_SECS {
        pow2((n - 1) as nat)
    } else {
        BACKOFF_MAX_SECS as nat
    }
}

/// RS-2. The count of consecutive restarts after one more, counted up to
/// [`BACKOFF_STEPS`].
pub closed spec fn spec_counted(restarts: nat) -> nat {
    if restarts < BACKOFF_STEPS {
        restarts + 1
    } else {
        BACKOFF_STEPS as nat
    }
}

/// RS-3. Whether `later` comes within ten minutes of `earlier`: at most
/// [`EXIT_WINDOW_SECS`] seconds after it. A time before `earlier` is within.
pub closed spec fn spec_within_window(earlier: u64, later: u64) -> bool {
    later <= earlier + EXIT_WINDOW_SECS
}

/// RS-3. Whether an exit came early in its helper instance's life: before the
/// instance's first `Bootstrap { ready: true }` event, or at most
/// [`HELPER_OUTDATED_WINDOW_SECS`] seconds after it.
pub closed spec fn spec_early_exit(exit: ExitRecord) -> bool {
    match exit.first_ready_secs {
        Some(ready) => exit.at_secs <= ready + HELPER_OUTDATED_WINDOW_SECS,
        None => true,
    }
}

/// RS-3. Whether an exit looks like arti leaving because the consensus calls
/// its version obsolete: the exit code is 1, and the exit came early. An exit
/// without a code is not one with code 1.
pub closed spec fn spec_outdated_like(exit: ExitRecord) -> bool {
    exit.code == Some(1i32) && spec_early_exit(exit)
}

/// RS-3. Whether an exit at `at_secs` is the fifth within ten minutes: the
/// history holds the four exits before it, and the oldest of those is within
/// the window. "Five exits within ten minutes" is read as: this exit comes at
/// most ten minutes after the fourth exit before it.
pub closed spec fn spec_gives_up(exits: Seq<ExitRecord>, at_secs: u64) -> bool {
    &&& exits.len() + 1 >= EXIT_LIMIT
    &&& spec_within_window(exits[exits.len() - (EXIT_LIMIT - 1)].at_secs, at_secs)
}

/// RS-3. Whether every exit of a run looks like an outdated Tor component.
pub closed spec fn spec_maybe_outdated(run: Seq<ExitRecord>) -> bool {
    forall|i: int| 0 <= i < run.len() ==> spec_outdated_like(#[trigger] run[i])
}

/// RS-6. The exits the state keeps of a history: the last `EXIT_LIMIT - 1`,
/// which are all an exit can need to be the fifth.
pub closed spec fn spec_keep(all: Seq<ExitRecord>) -> Seq<ExitRecord> {
    if all.len() >= EXIT_LIMIT {
        all.subrange(all.len() - (EXIT_LIMIT - 1), all.len() as int)
    } else {
        all
    }
}

/// RS-4. The port hint of a spawn: the last port a helper listened on, or 0
/// when none has listened yet.
pub closed spec fn spec_port_hint(port: Option<u16>) -> u16 {
    match port {
        Some(port) => port,
        None => 0,
    }
}

/// RS-6. What every [`SupervisorState`] satisfies: the exit history is
/// shorter than [`EXIT_LIMIT`]; the restart count is at most
/// [`BACKOFF_STEPS`]; a helper that listens has a port; one whose gates are
/// open has been ready and ended the run of restarts; and a supervisor that
/// gave up keeps no history. RS-10: the count of rounds is at most
/// [`GATE_ROUND_LIMIT`].
pub closed spec fn supervisor_ok(s: SupervisorModel) -> bool {
    &&& s.exits.len() < EXIT_LIMIT
    &&& s.restarts <= BACKOFF_STEPS
    &&& (s.phase is Listening || s.phase is Ready) ==> s.port is Some
    &&& s.phase is Ready ==> s.first_ready is Some && s.restarts == 0
    &&& s.phase is GaveUp ==> s.exits.len() == 0 && s.restarts == 0 && s.first_ready is None
    &&& s.round <= GATE_ROUND_LIMIT
}

/// RS-10. The count of rounds of open gates after one more, counted up to
/// [`GATE_ROUND_LIMIT`].
pub closed spec fn spec_next_round(round: nat) -> nat {
    if round < GATE_ROUND_LIMIT {
        round + 1
    } else {
        GATE_ROUND_LIMIT as nat
    }
}

/// RS-10. The port an opening that was scheduled in the round `round` opens
/// its gate on, when its delay has run out in state `s`: the port the helper
/// listens on, while the gates are open and have not closed since that
/// round began. Otherwise the opening is void.
pub closed spec fn spec_opening_port(s: SupervisorModel, round: nat) -> Option<u16> {
    if s.phase is Ready && round == s.round && round < GATE_ROUND_LIMIT {
        s.port
    } else {
        None
    }
}

/// The supervisor when the shell has spawned the first helper instance with
/// port hint 0: no exit, no restart, no port and no `ready` event yet.
pub closed spec fn spec_started() -> SupervisorModel {
    SupervisorModel {
        phase: Phase::Starting,
        exits: Seq::empty(),
        restarts: 0,
        port: None,
        first_ready: None,
        round: 0,
    }
}

/// RS-1, RS-2, RS-3, RS-4, RS-7. An exit, or with no code a spawn that
/// failed. The gates close first. A supervisor that gave up does nothing
/// more. Otherwise the fifth exit within ten minutes makes it give up, and
/// any other is followed by a spawn after the backoff of this restart, with
/// the last port as its hint. The exit is recorded with the time its instance
/// was first ready, and the next instance has none yet.
pub closed spec fn spec_exited(s: SupervisorModel, code: Option<i32>, at_secs: u64) -> (
    SupervisorModel,
    Seq<Command>,
) {
    if s.phase is GaveUp {
        (s, seq![Command::CloseGates])
    } else {
        let record = ExitRecord { at_secs, code, first_ready_secs: s.first_ready };
        if spec_gives_up(s.exits, at_secs) {
            (
                SupervisorModel {
                    phase: Phase::GaveUp,
                    exits: Seq::empty(),
                    restarts: 0,
                    port: s.port,
                    first_ready: None,
                    round: s.round,
                },
                seq![
                    Command::CloseGates,
                    Command::GiveUp { maybe_outdated: spec_maybe_outdated(s.exits.push(record)) },
                ],
            )
        } else {
            (
                SupervisorModel {
                    phase: Phase::Starting,
                    exits: spec_keep(s.exits.push(record)),
                    restarts: spec_counted(s.restarts),
                    port: s.port,
                    first_ready: None,
                    round: s.round,
                },
                seq![
                    Command::CloseGates,
                    Command::Spawn {
                        after_secs: spec_backoff(s.restarts + 1) as u32,
                        port_hint: spec_port_hint(s.port),
                    },
                ],
            )
        }
    }
}

/// RS-4, RS-5. A helper reports its port. A supervisor that gave up ignores
/// it. Otherwise the gates close if they were open, `configure` and every
/// `add_client` are sent again, the clients are rebuilt exactly when the port
/// is not the last one, and the supervisor waits for a `ready` event.
pub closed spec fn spec_listening(s: SupervisorModel, port: u16) -> (
    SupervisorModel,
    Seq<Command>,
) {
    if s.phase is GaveUp {
        (s, Seq::empty())
    } else {
        let first = if s.phase is Ready {
            seq![Command::CloseGates, Command::Resend]
        } else {
            seq![Command::Resend]
        };
        let commands = if s.port == Some(port) {
            first
        } else {
            first.push(Command::RebuildClients)
        };
        (SupervisorModel { phase: Phase::Listening, port: Some(port), ..s }, commands)
    }
}

/// RS-2, RS-3, RS-5. A bootstrap event. One that is not ready, and any while
/// the supervisor has given up, changes nothing. A ready one ends the run of
/// consecutive restarts and is kept as the instance's first if it has none.
/// It opens the gates exactly when the helper has reported its port and has
/// not been seen ready since. RS-10: that begins a new round.
pub closed spec fn spec_bootstrap(s: SupervisorModel, ready: bool, at_secs: u64) -> (
    SupervisorModel,
    Seq<Command>,
) {
    if s.phase is GaveUp || !ready {
        (s, Seq::empty())
    } else {
        let first_ready = if s.first_ready is None {
            Some(at_secs)
        } else {
            s.first_ready
        };
        if s.phase is Listening {
            (
                SupervisorModel {
                    phase: Phase::Ready,
                    restarts: 0,
                    first_ready,
                    round: spec_next_round(s.round),
                    ..s
                },
                seq![Command::OpenGates],
            )
        } else {
            (SupervisorModel { restarts: 0, first_ready, ..s }, Seq::empty())
        }
    }
}

/// RS-3. The user restarts Tor. After the supervisor gave up, a helper is
/// spawned at once with the last port as its hint, and a new run begins with
/// no exit and no restart counted. At any other time a helper is running or
/// about to be spawned, and nothing changes.
pub closed spec fn spec_user_restart(s: SupervisorModel) -> (SupervisorModel, Seq<Command>) {
    if s.phase is GaveUp {
        (
            SupervisorModel {
                phase: Phase::Starting,
                exits: Seq::empty(),
                restarts: 0,
                port: s.port,
                first_ready: None,
                round: s.round,
            },
            seq![Command::Spawn { after_secs: 0, port_hint: spec_port_hint(s.port) }],
        )
    } else {
        (s, Seq::empty())
    }
}

/// RS-1 to RS-7. The whole rule: the next state and the commands, in order,
/// of one event. RS-7: a spawn that failed is answered as an exit without a
/// code at that time.
pub closed spec fn spec_step(s: SupervisorModel, ev: HelperEvent) -> (
    SupervisorModel,
    Seq<Command>,
) {
    match ev {
        HelperEvent::Exited { code, at_secs } => spec_exited(s, code, at_secs),
        HelperEvent::SpawnFailed { at_secs } => spec_exited(s, None, at_secs),
        HelperEvent::Listening { port } => spec_listening(s, port),
        HelperEvent::Bootstrap { ready, at_secs } => spec_bootstrap(s, ready, at_secs),
        HelperEvent::UserRestart => spec_user_restart(s),
    }
}

/// RS-6. Whether `next` and `commands` are the answer to `ev` in state `s`.
/// The answer is a function of the two, so there is exactly one.
pub closed spec fn restart_ok(
    s: SupervisorModel,
    ev: HelperEvent,
    next: SupervisorModel,
    commands: Seq<Command>,
) -> bool {
    next == spec_step(s, ev).0 && commands == spec_step(s, ev).1
}

/// The state after a run of events from `s`, each answered by [`spec_step`].
pub closed spec fn spec_run(s: SupervisorModel, events: Seq<HelperEvent>) -> SupervisorModel
    decreases events.len(),
{
    if events.len() == 0 {
        s
    } else {
        spec_step(spec_run(s, events.drop_last()), events.last()).0
    }
}

/// The commands the `i`-th event of a run from `s` gets.
pub closed spec fn spec_commands_at(s: SupervisorModel, events: Seq<HelperEvent>, i: int) -> Seq<
    Command,
> {
    spec_step(spec_run(s, events.take(i)), events[i]).1
}

/// Whether event `j` is a `Listening` event the supervisor acted on, with no
/// `Listening`, no `Exited` and no `SpawnFailed` event after it.
spec fn listening_since(s: SupervisorModel, events: Seq<HelperEvent>, j: int) -> bool {
    &&& 0 <= j < events.len()
    &&& events[j] is Listening
    &&& !(spec_run(s, events.take(j)).phase is GaveUp)
    &&& forall|k: int|
        j < k < events.len() ==> !((#[trigger] events[k]) is Listening) && !(events[k] is Exited)
            && !(events[k] is SpawnFailed)
}

/// RS-7. When an event that counts as an exit happened: when the helper
/// exited, or when the spawn failed. Other events count as no exit, and have
/// the time 0 here.
pub closed spec fn spec_exit_time(ev: HelperEvent) -> u64 {
    match ev {
        HelperEvent::Exited { at_secs, .. } => at_secs,
        HelperEvent::SpawnFailed { at_secs } => at_secs,
        _ => 0,
    }
}

/// RS-7. The event a failed spawn is answered as: an exit without a code at
/// the same time. Every other event is itself.
pub closed spec fn spec_as_exit(ev: HelperEvent) -> HelperEvent {
    match ev {
        HelperEvent::SpawnFailed { at_secs } => HelperEvent::Exited { code: None, at_secs },
        _ => ev,
    }
}

/// RS-7. A run of events with every failed spawn replaced by an exit without
/// a code at the same time.
pub closed spec fn spec_as_exits(events: Seq<HelperEvent>) -> Seq<HelperEvent> {
    Seq::new(events.len(), |k: int| spec_as_exit(events[k]))
}

/// RS-8. What the supervisor does with a lease an account takes. Its
/// `add_client` messages are sent at once exactly when a helper instance has
/// reported its port: that instance has been sent `configure` and every
/// earlier lease, and a later one gets this lease with its own `Resend`. An
/// opening of the lease's gate is scheduled at once exactly when the gates
/// are open.
pub closed spec fn spec_lease_admission(s: SupervisorModel) -> LeaseAdmission {
    LeaseAdmission {
        send_now: s.phase is Listening || s.phase is Ready,
        schedule_open: s.phase is Ready,
    }
}

/// RS-9. Whether the helper is needed: at least one account has the network
/// policy `tor`. A `tor-external` account uses the user's own Tor, and
/// `proxy` and `direct` accounts use none.
pub closed spec fn spec_helper_needed(policies: Seq<NetworkPolicy>) -> bool {
    exists|i: int| 0 <= i < policies.len() && (#[trigger] policies[i]) is Tor
}

/// The supervisor as the rule sees it.
pub ghost struct SupervisorModel {
    /// What the supervisor waits for.
    pub phase: Phase,
    /// The last exits of the current run, oldest first: at most
    /// `EXIT_LIMIT - 1`.
    pub exits: Seq<ExitRecord>,
    /// The consecutive restarts so far, counted up to [`BACKOFF_STEPS`].
    pub restarts: nat,
    /// The port of the last `Listening` event the supervisor acted on.
    pub port: Option<u16>,
    /// The time of the current helper instance's first
    /// `Bootstrap { ready: true }` event.
    pub first_ready: Option<u64>,
    /// How many times the gates have been opened, counted up to
    /// [`GATE_ROUND_LIMIT`]: the round they are open in, or were last.
    pub round: nat,
}

/// What the supervisor waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A helper instance has been spawned, or will be after the backoff, and
    /// has not reported its port. The gates are closed.
    Starting,
    /// The instance has reported its port and has not been seen ready since.
    /// The gates are closed.
    Listening,
    /// The instance has reported its port and was ready after that. The gates
    /// are open.
    Ready,
    /// The supervisor gave up: no instance runs, and none is spawned until
    /// the user restarts Tor. The gates are closed.
    GaveUp,
}

/// One exit of the helper, as the state keeps it.
#[derive(Clone, Copy)]
pub struct ExitRecord {
    /// When the helper exited.
    pub at_secs: u64,
    /// Its exit code, or `None` when it had none.
    pub code: Option<i32>,
    /// When that helper instance was first ready, or `None` if it never was.
    pub first_ready_secs: Option<u64>,
}

/// What happened to the helper.
#[derive(Clone, Copy)]
pub enum HelperEvent {
    /// The helper exited, or its stdout reached EOF.
    Exited {
        /// The exit code, or `None` when the helper had none, as after a
        /// signal.
        code: Option<i32>,
        /// When the supervisor noticed.
        at_secs: u64,
    },
    /// RS-7. The supervisor could not start the helper instance it was to
    /// spawn: the binary did not start, or its pipes could not be had. No
    /// instance ran, so there is no exit code.
    SpawnFailed {
        /// When the spawn failed.
        at_secs: u64,
    },
    /// The helper's `listening` event: it accepts SOCKS connections.
    Listening {
        /// The port it bound.
        port: u16,
    },
    /// The helper's `bootstrap` event.
    Bootstrap {
        /// Whether the helper is ready for traffic.
        ready: bool,
        /// When the event arrived.
        at_secs: u64,
    },
    /// The user's "Restart Tor" action.
    UserRestart,
}

/// What the supervisor must do, in the order given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Close every Tor account's connect gate and mark those accounts
    /// "waiting for Tor". Every opening scheduled before it is void (RS-10).
    CloseGates,
    /// Spawn a helper instance.
    Spawn {
        /// How long to wait first, in seconds.
        after_secs: u32,
        /// The `--port-hint` argument: the last port, or 0.
        port_hint: u16,
    },
    /// Send `configure` and every `add_client` to the instance that reported
    /// its port.
    Resend,
    /// Rebuild each Tor account's clients for the port just reported.
    RebuildClients,
    /// Open each Tor account's connect gate, each after its own delay (D11):
    /// one [`schedule_opening`] a gate.
    OpenGates,
    /// Stop retrying, and show the exit status and the "Restart Tor" action.
    GiveUp {
        /// Whether to say that kyubi's Tor component may be out of date.
        maybe_outdated: bool,
    },
}

/// RS-8. What the supervisor does with a lease an account takes: one
/// account's slots, with their credentials, and its connect gate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LeaseAdmission {
    /// Send the lease's `add_client` messages to the helper now. When this is
    /// not set, the next `Resend` carries them.
    pub send_now: bool,
    /// Schedule an opening of the lease's gate now, after its own delay
    /// (D11). When this is not set, the gates are closed and the next
    /// `OpenGates` schedules it.
    pub schedule_open: bool,
}

/// RS-10. An opening of one gate that waits out its delay. Its field is
/// private and it cannot be copied: only [`schedule_opening`] makes one,
/// while the gates are open, and [`opening_port`] takes it when the delay
/// has run out.
pub struct GateOpening {
    /// The round of open gates it was scheduled in.
    round: u64,
}

impl View for GateOpening {
    type V = nat;

    closed spec fn view(&self) -> nat {
        self.round as nat
    }
}

/// The supervisor's state between two events. Only [`SupervisorState::started`]
/// and [`restart_step`] make one.
pub struct SupervisorState {
    /// What the supervisor waits for.
    phase: Phase,
    /// The last exits of the current run, oldest first.
    exits: Vec<ExitRecord>,
    /// The consecutive restarts so far, counted up to [`BACKOFF_STEPS`].
    restarts: u8,
    /// The port of the last `Listening` event the supervisor acted on.
    port: Option<u16>,
    /// When the current helper instance was first ready.
    first_ready: Option<u64>,
    /// How many times the gates have been opened, counted up to
    /// [`GATE_ROUND_LIMIT`].
    round: u64,
}

impl View for SupervisorState {
    type V = SupervisorModel;

    closed spec fn view(&self) -> SupervisorModel {
        SupervisorModel {
            phase: self.phase,
            exits: self.exits@,
            restarts: self.restarts as nat,
            port: self.port,
            first_ready: self.first_ready,
            round: self.round as nat,
        }
    }
}

impl SupervisorState {
    /// RS-6. The state is well formed, so its exit history is bounded.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        supervisor_ok(self@)
    }

    /// The state of a supervisor that has just spawned its first helper
    /// instance, with port hint 0.
    pub fn started() -> (s: SupervisorState)
        ensures
            s@ == spec_started(),
            supervisor_ok(s@),
            s@.phase is Starting,
            s@.exits.len() == 0,
            s@.restarts == 0,
            s@.port is None,
            s@.first_ready is None,
            s@.round == 0,
    {
        SupervisorState {
            phase: Phase::Starting,
            exits: Vec::new(),
            restarts: 0,
            port: None,
            first_ready: None,
            round: 0,
        }
    }

    /// What the supervisor waits for.
    pub fn phase(&self) -> (phase: Phase)
        ensures
            phase == self@.phase,
    {
        self.phase
    }

    /// Whether the Tor accounts' connect gates are open: exactly in
    /// [`Phase::Ready`].
    pub fn gates_open(&self) -> (open: bool)
        ensures
            open == (self@.phase is Ready),
    {
        matches!(self.phase, Phase::Ready)
    }

    /// The port of the last `Listening` event the supervisor acted on.
    pub fn port(&self) -> (port: Option<u16>)
        ensures
            port == self@.port,
    {
        self.port
    }

    /// RS-6. The number of exits the state keeps: fewer than [`EXIT_LIMIT`].
    pub fn kept_exits(&self) -> (kept: usize)
        ensures
            kept == self@.exits.len(),
            kept < EXIT_LIMIT,
            supervisor_ok(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.exits.len()
    }

    /// The consecutive restarts so far, counted up to [`BACKOFF_STEPS`].
    pub fn restarts(&self) -> (restarts: u8)
        ensures
            restarts == self@.restarts,
            restarts <= BACKOFF_STEPS,
    {
        proof {
            use_type_invariant(self);
        }
        self.restarts
    }

    /// A copy of the state.
    fn copy(&self) -> (copy: SupervisorState)
        ensures
            copy@ == self@,
    {
        proof {
            use_type_invariant(self);
        }
        SupervisorState {
            phase: self.phase,
            exits: copy_exits(self.exits.as_slice()),
            restarts: self.restarts,
            port: self.port,
            first_ready: self.first_ready,
            round: self.round,
        }
    }
}

/// A copy of a list of exits.
fn copy_exits(exits: &[ExitRecord]) -> (copy: Vec<ExitRecord>)
    ensures
        copy@ == exits@,
{
    let mut copy: Vec<ExitRecord> = Vec::new();
    let mut at: usize = 0;
    while at < exits.len()
        invariant
            at <= exits@.len(),
            copy@ == exits@.subrange(0, at as int),
        decreases exits@.len() - at,
    {
        copy.push(exits[at]);
        at += 1;
    }
    copy
}

/// The exits to keep once `record` joins `exits`: the last `EXIT_LIMIT - 1`
/// of them.
fn keep_with(exits: &[ExitRecord], record: ExitRecord) -> (kept: Vec<ExitRecord>)
    ensures
        kept@ == spec_keep(exits@.push(record)),
{
    let len = exits.len();
    let mut at: usize = if len >= EXIT_LIMIT - 1 {
        len - (EXIT_LIMIT - 2)
    } else {
        0
    };
    let ghost start = at as int;
    let mut kept: Vec<ExitRecord> = Vec::new();
    while at < len
        invariant
            len == exits@.len(),
            0 <= start <= at <= len,
            kept@ == exits@.subrange(start, at as int),
        decreases len - at,
    {
        kept.push(exits[at]);
        at += 1;
    }
    kept.push(record);
    kept
}

/// Whether `later` comes within ten minutes of `earlier`.
fn within_window(earlier: u64, later: u64) -> (r: bool)
    ensures
        r == spec_within_window(earlier, later),
{
    later <= earlier || later - earlier <= EXIT_WINDOW_SECS
}

/// Whether an exit at `at_secs` is the fifth within ten minutes.
fn gives_up(exits: &[ExitRecord], at_secs: u64) -> (r: bool)
    ensures
        r == spec_gives_up(exits@, at_secs),
{
    let len = exits.len();
    if len < EXIT_LIMIT - 1 {
        return false;
    }
    within_window(exits[len - (EXIT_LIMIT - 1)].at_secs, at_secs)
}

/// Whether an exit looks like an outdated Tor component.
fn outdated_like(exit: ExitRecord) -> (r: bool)
    ensures
        r == spec_outdated_like(exit),
{
    let early = match exit.first_ready_secs {
        Some(ready) => exit.at_secs <= ready || exit.at_secs - ready <= HELPER_OUTDATED_WINDOW_SECS,
        None => true,
    };
    matches!(exit.code, Some(1)) && early
}

/// Whether every exit of a list looks like an outdated Tor component.
fn all_outdated_like(exits: &[ExitRecord]) -> (r: bool)
    ensures
        r == spec_maybe_outdated(exits@),
{
    let mut at: usize = 0;
    while at < exits.len()
        invariant
            at <= exits@.len(),
            forall|i: int| 0 <= i < at ==> spec_outdated_like(#[trigger] exits@[i]),
        decreases exits@.len() - at,
    {
        if !outdated_like(exits[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// The wait before the `restart`-th consecutive restart, in seconds.
fn backoff_secs(restart: u8) -> (secs: u32)
    ensures
        secs == spec_backoff(restart as nat),
        secs <= BACKOFF_MAX_SECS,
{
    proof {
        lemma_rs2_backoff_table(restart as nat);
    }
    match restart {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        5 => 16,
        6 => 32,
        _ => 60,
    }
}

/// The count of consecutive restarts after one more.
fn counted(restarts: u8) -> (r: u8)
    ensures
        r == spec_counted(restarts as nat),
{
    if restarts < BACKOFF_STEPS {
        restarts + 1
    } else {
        BACKOFF_STEPS
    }
}

/// The answer to an exit.
fn exited(s: &SupervisorState, code: Option<i32>, at_secs: u64) -> (r: (
    SupervisorState,
    Vec<Command>,
))
    ensures
        r.0@ == spec_exited(s@, code, at_secs).0,
        r.1@ == spec_exited(s@, code, at_secs).1,
{
    proof {
        use_type_invariant(s);
    }
    let mut commands: Vec<Command> = Vec::new();
    commands.push(Command::CloseGates);
    if matches!(s.phase, Phase::GaveUp) {
        return (s.copy(), commands);
    }
    let record = ExitRecord { at_secs, code, first_ready_secs: s.first_ready };
    let exits = s.exits.as_slice();
    if gives_up(exits, at_secs) {
        let maybe_outdated = all_outdated_like(exits) && outdated_like(record);
        proof {
            lemma_rs3_outdated_run_with(exits@, record);
        }
        commands.push(Command::GiveUp { maybe_outdated });
        let next = SupervisorState {
            phase: Phase::GaveUp,
            exits: Vec::new(),
            restarts: 0,
            port: s.port,
            first_ready: None,
            round: s.round,
        };
        return (next, commands);
    }
    let after_secs = backoff_secs(s.restarts + 1);
    commands.push(Command::Spawn { after_secs, port_hint: s.port.unwrap_or(0) });
    let next = SupervisorState {
        phase: Phase::Starting,
        exits: keep_with(exits, record),
        restarts: counted(s.restarts),
        port: s.port,
        first_ready: None,
        round: s.round,
    };
    (next, commands)
}

/// The answer to a helper reporting its port.
fn listening(s: &SupervisorState, port: u16) -> (r: (SupervisorState, Vec<Command>))
    ensures
        r.0@ == spec_listening(s@, port).0,
        r.1@ == spec_listening(s@, port).1,
{
    proof {
        use_type_invariant(s);
    }
    let mut commands: Vec<Command> = Vec::new();
    if matches!(s.phase, Phase::GaveUp) {
        return (s.copy(), commands);
    }
    if matches!(s.phase, Phase::Ready) {
        commands.push(Command::CloseGates);
    }
    commands.push(Command::Resend);
    if !matches!(s.port, Some(last) if last == port) {
        commands.push(Command::RebuildClients);
    }
    let next = SupervisorState {
        phase: Phase::Listening,
        exits: copy_exits(s.exits.as_slice()),
        restarts: s.restarts,
        port: Some(port),
        first_ready: s.first_ready,
        round: s.round,
    };
    (next, commands)
}

/// The answer to a bootstrap event.
fn bootstrap(s: &SupervisorState, ready: bool, at_secs: u64) -> (r: (SupervisorState, Vec<Command>))
    ensures
        r.0@ == spec_bootstrap(s@, ready, at_secs).0,
        r.1@ == spec_bootstrap(s@, ready, at_secs).1,
{
    proof {
        use_type_invariant(s);
    }
    let mut commands: Vec<Command> = Vec::new();
    if matches!(s.phase, Phase::GaveUp) || !ready {
        return (s.copy(), commands);
    }
    let first_ready = Some(s.first_ready.unwrap_or(at_secs));
    let (phase, round) = if matches!(s.phase, Phase::Listening) {
        commands.push(Command::OpenGates);
        (Phase::Ready, s.round.saturating_add(1))
    } else {
        (s.phase, s.round)
    };
    let next = SupervisorState {
        phase,
        exits: copy_exits(s.exits.as_slice()),
        restarts: 0,
        port: s.port,
        first_ready,
        round,
    };
    (next, commands)
}

/// The answer to the user's restart.
fn user_restart(s: &SupervisorState) -> (r: (SupervisorState, Vec<Command>))
    ensures
        r.0@ == spec_user_restart(s@).0,
        r.1@ == spec_user_restart(s@).1,
{
    let mut commands: Vec<Command> = Vec::new();
    if !matches!(s.phase, Phase::GaveUp) {
        return (s.copy(), commands);
    }
    commands.push(Command::Spawn { after_secs: 0, port_hint: s.port.unwrap_or(0) });
    let next = SupervisorState {
        phase: Phase::Starting,
        exits: Vec::new(),
        restarts: 0,
        port: s.port,
        first_ready: None,
        round: s.round,
    };
    (next, commands)
}

/// Decides what the supervisor does about one event of the helper: the state
/// to keep and the commands to carry out, in order.
///
/// - RS-1: on `Exited` the first command is `CloseGates`, before any spawn,
///   and the gates stay closed.
/// - RS-2: the spawn after an exit waits `min(2^(n-1), 60)` seconds, where
///   `n` counts the restarts since the helper was last ready.
/// - RS-3: the fifth exit within ten minutes gets `GiveUp` and no `Spawn`,
///   and no `Spawn` follows until `UserRestart`. `maybe_outdated` is set
///   exactly when each of those five exits had code 1 and came before its
///   instance's first `ready` event or at most
///   [`HELPER_OUTDATED_WINDOW_SECS`] seconds after it.
/// - RS-4: every `Spawn` carries the last port as its hint, or 0 before any
///   helper listened. A `Listening` event with the last port gets no
///   `RebuildClients`, one with another port gets it exactly once, and no
///   other event gets it.
/// - RS-5: `OpenGates` is issued only for a `Bootstrap { ready: true }` event
///   while the helper has reported its port and has not been seen ready
///   since.
/// - RS-6: the function has no precondition, never panics, its answer
///   depends only on its arguments, and the state it returns keeps fewer than
///   [`EXIT_LIMIT`] exits.
/// - RS-7: a `SpawnFailed` event is answered as an `Exited` event without a
///   code at that time. So the gates close first, it counts as one of the
///   five exits, and the spawn after it waits the same backoff. It is never
///   reported as outdated: its own `GiveUp` has `maybe_outdated` unset, and
///   so has every later one whose five exits include it.
/// - RS-8: every `Listening` event the supervisor acts on gets `Resend`, and
///   only such an event brings it to a phase where [`lease_admission`] sends
///   a lease at once.
/// - RS-10: every `OpenGates` begins a new round of open gates, and nothing
///   else does; `CloseGates` leaves the gates closed, so [`opening_port`]
///   gives no port for an opening scheduled before it.
pub fn restart_step(s: &SupervisorState, ev: HelperEvent) -> (r: (SupervisorState, Vec<Command>))
    ensures
        restart_ok(s@, ev, r.0@, r.1@),
        // RS-6. The state stays well formed, and its exit history bounded.
        supervisor_ok(r.0@),
        r.0@.exits.len() < EXIT_LIMIT,
        r.1@.len() <= 3,
        // RS-1, RS-7. Gates close at once, and neither an exit nor a failed
        // spawn leaves them open.
        ev is Exited || ev is SpawnFailed ==> r.1@.len() >= 1 && r.1@[0] == Command::CloseGates
            && !(r.0@.phase is Ready),
        // RS-1, RS-2, RS-4, RS-7. A spawn is never the first command of an
        // exit or of a failed spawn. After either it waits the backoff of
        // this restart, and after the user's restart nothing. It carries the
        // last port as its hint.
        forall|i: int|
            0 <= i < r.1@.len() && (#[trigger] r.1@[i]) is Spawn ==> {
                &&& ev is Exited || ev is SpawnFailed ==> i >= 1
                &&& r.1@[i]->after_secs == (if ev is Exited || ev is SpawnFailed {
                    spec_backoff(s@.restarts + 1)
                } else {
                    0nat
                })
                &&& r.1@[i]->port_hint == (match s@.port {
                    Some(port) => port,
                    None => 0u16,
                })
            },
        // RS-3. An exit makes the supervisor give up exactly when it is the
        // fifth within ten minutes, and is followed by a spawn otherwise.
        // `maybe_outdated` is set exactly when each of the five exits had
        // code 1 and came before its instance's first `ready` event or at
        // most `HELPER_OUTDATED_WINDOW_SECS` seconds after it.
        ev is Exited && !(s@.phase is GaveUp) ==> {
            let fifth = s@.exits.len() == EXIT_LIMIT - 1 && ev->Exited_at_secs
                <= s@.exits[0].at_secs + EXIT_WINDOW_SECS;
            let run = s@.exits.push(
                ExitRecord {
                    at_secs: ev->Exited_at_secs,
                    code: ev->code,
                    first_ready_secs: s@.first_ready,
                },
            );
            &&& r.1@.len() == 2
            &&& r.1@[1] is GiveUp <==> fifth
            &&& r.1@[1] is Spawn <==> !fifth
            &&& r.0@.phase is GaveUp <==> fifth
            &&& fifth ==> (r.1@[1]->maybe_outdated <==> forall|i: int|
                0 <= i < EXIT_LIMIT ==> (#[trigger] run[i]).code == Some(1i32) && (
                run[i].first_ready_secs matches Some(ready) ==> run[i].at_secs <= ready
                    + HELPER_OUTDATED_WINDOW_SECS))
        },
        // RS-7. A failed spawn counts as an exit without a code. It makes the
        // supervisor give up exactly when it is the fifth within ten minutes,
        // and is followed by a spawn otherwise. Its give-up is never reported
        // as outdated.
        ev is SpawnFailed && !(s@.phase is GaveUp) ==> {
            let fifth = s@.exits.len() == EXIT_LIMIT - 1 && ev->SpawnFailed_at_secs
                <= s@.exits[0].at_secs + EXIT_WINDOW_SECS;
            &&& r.1@.len() == 2
            &&& r.1@[1] == Command::GiveUp { maybe_outdated: false } <==> fifth
            &&& r.1@[1] is Spawn <==> !fifth
            &&& r.0@.phase is GaveUp <==> fifth
        },
        ev is SpawnFailed ==> !r.1@.contains(Command::GiveUp { maybe_outdated: true }),
        // RS-3. A supervisor that gave up stays so until the user restarts
        // Tor, and spawns nothing.
        s@.phase is GaveUp && !(ev is UserRestart) ==> r.0@ == s@ && forall|i: int|
            0 <= i < r.1@.len() ==> !((#[trigger] r.1@[i]) is Spawn),
        // RS-3, RS-7. Only an exit or a failed spawn makes it give up.
        r.1@.contains(Command::GiveUp { maybe_outdated: true }) || r.1@.contains(
            Command::GiveUp { maybe_outdated: false },
        ) ==> (ev is Exited || ev is SpawnFailed) && r.0@.phase is GaveUp,
        // RS-4. The clients are rebuilt exactly for a new port.
        ev is Listening && !(s@.phase is GaveUp) ==> r.0@.port == Some(ev->port) && (r.1@.contains(
            Command::RebuildClients,
        ) <==> s@.port != Some(ev->port)),
        !(ev is Listening) ==> r.0@.port == s@.port && !r.1@.contains(Command::RebuildClients),
        // RS-5. Gates open only when ready, after the helper reported its
        // port, and never without the command.
        r.1@.contains(Command::OpenGates) ==> ev is Bootstrap && ev->ready && s@.phase is Listening
            && r.0@.phase is Ready,
        r.0@.phase is Ready ==> s@.phase is Ready || r.1@.contains(Command::OpenGates),
        // They are open exactly in `Ready`: leaving it closes them first.
        s@.phase is Ready && !(r.0@.phase is Ready) ==> r.1@.len() >= 1 && r.1@[0]
            == Command::CloseGates,
        // RS-8. Every `Listening` event the supervisor acts on gets `Resend`,
        // and a helper comes to take leases only by such an event. So a lease
        // that `lease_admission` did not send is sent by the next `Resend`.
        ev is Listening && !(s@.phase is GaveUp) ==> r.1@.contains(Command::Resend),
        (r.0@.phase is Listening || r.0@.phase is Ready) && !(s@.phase is Listening
            || s@.phase is Ready) ==> r.1@.contains(Command::Resend),
        // RS-10. A round of open gates begins with each `OpenGates`, and only
        // with one. `CloseGates` ends it.
        r.1@.contains(Command::OpenGates) && s@.round < GATE_ROUND_LIMIT ==> r.0@.round == s@.round
            + 1,
        r.1@.contains(Command::OpenGates) && s@.round == GATE_ROUND_LIMIT ==> r.0@.round
            == GATE_ROUND_LIMIT,
        !r.1@.contains(Command::OpenGates) ==> r.0@.round == s@.round,
        r.1@.contains(Command::CloseGates) ==> !(r.0@.phase is Ready),
{
    let r = match ev {
        HelperEvent::Exited { code, at_secs } => exited(s, code, at_secs),
        HelperEvent::SpawnFailed { at_secs } => exited(s, None, at_secs),
        HelperEvent::Listening { port } => listening(s, port),
        HelperEvent::Bootstrap { ready, at_secs } => bootstrap(s, ready, at_secs),
        HelperEvent::UserRestart => user_restart(s),
    };
    proof {
        use_type_invariant(s);
        lemma_rs2_spawn_waits_the_backoff(s@, ev);
        lemma_rs4_rebuild_exactly_for_a_new_port(s@, ev);
        if ev is SpawnFailed {
            lemma_rs7_failed_spawn_is_never_reported_outdated(s@, ev->SpawnFailed_at_secs);
        }
    }
    r
}

/// Decides what the supervisor does with a lease an account takes: whether
/// its `add_client` messages are sent to the helper now, and whether an
/// opening of its gate is scheduled now.
///
/// RS-8: the messages are sent now exactly when a helper instance has
/// reported its port, in [`Phase::Listening`] and [`Phase::Ready`]. Otherwise
/// no instance could take them, and the `Resend` that every later `Listening`
/// event gets carries them, before any gate opens. An opening is scheduled
/// now exactly when the gates are open, in [`Phase::Ready`], and the helper
/// then has a port to open the gate on. Otherwise the gates are closed, and
/// they open only by `OpenGates`, which schedules every lease. The function
/// has no precondition and never panics.
pub fn lease_admission(s: &SupervisorState) -> (r: LeaseAdmission)
    ensures
        r == spec_lease_admission(s@),
        // RS-8. Sent now exactly when a helper instance has reported its
        // port.
        r.send_now <==> s@.phase is Listening || s@.phase is Ready,
        // RS-8. An opening is scheduled now exactly when the gates are open.
        r.schedule_open <==> s@.phase is Ready,
        // RS-8. A gate is scheduled only for a lease that is sent, and both
        // only while the helper has a port.
        r.schedule_open ==> r.send_now,
        r.send_now ==> s@.port is Some,
{
    proof {
        use_type_invariant(s);
    }
    LeaseAdmission {
        send_now: matches!(s.phase, Phase::Listening | Phase::Ready),
        schedule_open: matches!(s.phase, Phase::Ready),
    }
}

/// Schedules an opening of one gate: what the shell keeps, with the gate
/// and the time its delay runs out, for each gate that `OpenGates` or
/// [`LeaseAdmission::schedule_open`] has it open. `s` is the state that
/// answer was given with.
///
/// RS-10: there is an opening exactly while the gates are open, and it is of
/// the round they are open in. The function has no precondition and never
/// panics.
pub fn schedule_opening(s: &SupervisorState) -> (opening: Option<GateOpening>)
    ensures
        opening is Some <==> s@.phase is Ready,
        opening is Some <==> spec_lease_admission(s@).schedule_open,
        opening matches Some(o) ==> o@ == s@.round,
{
    if matches!(s.phase, Phase::Ready) {
        Some(GateOpening { round: s.round })
    } else {
        None
    }
}

/// Decides what becomes of an opening whose delay has run out: the port to
/// open its gate on, or nothing. `s` is the state the supervisor holds then,
/// not the one the opening was scheduled in.
///
/// RS-10: a port is given exactly while the gates are open and have not
/// closed since the opening was scheduled, and it is the port the helper
/// listens on now. So `CloseGates` makes every opening scheduled before it
/// void, and one stays void when the gates open again, on the same port or
/// on another: the account's gate then waits for the delay of its new
/// opening. A void opening opens nothing and is dropped. The function has no
/// precondition and never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the opening is spent, so that one opening opens one gate"
)]
pub fn opening_port(s: &SupervisorState, opening: GateOpening) -> (port: Option<u16>)
    ensures
        port == spec_opening_port(s@, opening@),
        // RS-10. Only while the gates are open, in the opening's own round.
        port is Some <==> s@.phase is Ready && opening@ == s@.round && opening@ < GATE_ROUND_LIMIT,
        // RS-10. The port the helper listens on now, and no other.
        port is Some ==> port == s@.port,
{
    proof {
        use_type_invariant(s);
    }
    if matches!(s.phase, Phase::Ready) && opening.round == s.round && opening.round
        < GATE_ROUND_LIMIT {
        s.port
    } else {
        None
    }
}

/// Decides whether the `kyubi-tor` helper is needed, from the network policy
/// of every account: one entry an account, in any order.
///
/// RS-9: the helper is needed exactly when at least one account has the
/// policy `tor`. So it is not needed with no account, nor for `tor-external`,
/// `proxy` and `direct` accounts alone, and it stops being needed when the
/// last `tor` account goes away. The function has no precondition and never
/// panics.
pub fn helper_needed(policies: &[NetworkPolicy]) -> (needed: bool)
    ensures
        needed == spec_helper_needed(policies@),
        // RS-9. Needed exactly when some account has the policy `tor`.
        needed <==> exists|i: int| 0 <= i < policies@.len() && (#[trigger] policies@[i]) is Tor,
{
    let mut at: usize = 0;
    while at < policies.len()
        invariant
            at <= policies@.len(),
            forall|i: int| 0 <= i < at ==> !((#[trigger] policies@[i]) is Tor),
        decreases policies@.len() - at,
    {
        if matches!(policies[at], NetworkPolicy::Tor) {
            return true;
        }
        at += 1;
    }
    false
}

/// RS-2. The values of the backoff: 1, 2, 4, 8, 16 and 32 seconds for the
/// first six consecutive restarts, and 60 from the seventh on.
proof fn lemma_rs2_backoff_table(n: nat)
    ensures
        spec_backoff(n) == if n == 0 {
            0nat
        } else if n == 1 {
            1nat
        } else if n == 2 {
            2nat
        } else if n == 3 {
            4nat
        } else if n == 4 {
            8nat
        } else if n == 5 {
            16nat
        } else if n == 6 {
            32nat
        } else {
            60nat
        },
{
    lemma2_to64();
    if n > 7 {
        lemma_pow2_strictly_increases(6, (n - 1) as nat);
    }
}

/// RS-3. A run with one more exit looks outdated exactly when the run did and
/// the exit does.
proof fn lemma_rs3_outdated_run_with(exits: Seq<ExitRecord>, record: ExitRecord)
    ensures
        spec_maybe_outdated(exits.push(record)) <==> spec_maybe_outdated(exits)
            && spec_outdated_like(record),
{
    let run = exits.push(record);
    if spec_maybe_outdated(run) {
        assert forall|i: int| 0 <= i < exits.len() implies spec_outdated_like(
            #[trigger] exits[i],
        ) by {
            assert(run[i] == exits[i]);
        }
        assert(run[exits.len() as int] == record);
    }
}

/// RS-6. A run is its steps: the state after the first `i + 1` events of a
/// run is one step from the state after the first `i`. The run lemmas of RS-3
/// and RS-5 rest on it.
proof fn lemma_rs6_run_is_its_steps(s: SupervisorModel, events: Seq<HelperEvent>, i: int)
    requires
        0 <= i < events.len(),
    ensures
        spec_run(s, events.take(i + 1)) == spec_step(spec_run(s, events.take(i)), events[i]).0,
        spec_run(s, events.take(0)) == s,
{
    assert(events.take(i + 1).drop_last() =~= events.take(i));
}

/// RS-3. A supervisor that gave up is unchanged by a run without
/// `UserRestart`.
proof fn lemma_rs3_gave_up_is_absorbing(s: SupervisorModel, events: Seq<HelperEvent>)
    requires
        s.phase is GaveUp,
        forall|k: int| 0 <= k < events.len() ==> !((#[trigger] events[k]) is UserRestart),
    ensures
        spec_run(s, events) == s,
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_rs3_gave_up_is_absorbing(s, events.drop_last());
    }
}

/// RS-5. A supervisor that waits for a `ready` event after a `Listening`
/// event got there by a `Listening` event it acted on, with no `Listening`,
/// no `Exited` and no `SpawnFailed` event since.
proof fn lemma_rs5_listening_phase_follows_a_listening_event(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
)
    requires
        !(s.phase is Listening),
    ensures
        spec_run(s, events).phase is Listening ==> exists|j: int| #[trigger]
            listening_since(s, events, j),
    decreases events.len(),
{
    if events.len() > 0 && spec_run(s, events).phase is Listening {
        let before = events.drop_last();
        let last = events.last();
        lemma_rs5_listening_phase_follows_a_listening_event(s, before);
        if last is Listening {
            let j = events.len() - 1;
            assert(listening_since(s, events, j));
        } else {
            let j = choose|j: int| #[trigger] listening_since(s, before, j);
            assert(before.take(j) =~= events.take(j));
            assert forall|k: int| j < k < events.len() implies !((
            #[trigger] events[k]) is Listening) && !(events[k] is Exited) && !(
            events[k] is SpawnFailed) by {
                if k < before.len() {
                    assert(before[k] == events[k]);
                }
            }
            assert(listening_since(s, events, j));
        }
    }
}

/// RS-1. Gates close at once: on `Exited` the first command is `CloseGates`,
/// in every state, and any `Spawn` comes after it. The whole answer is
/// `CloseGates` alone for a supervisor that gave up, and otherwise
/// `CloseGates` and then one `Spawn` or one `GiveUp`. The gates are not open
/// afterwards. RS-7: the same holds on `SpawnFailed`.
pub proof fn lemma_rs1_gates_close_first(s: SupervisorModel, ev: HelperEvent)
    ensures
        ev is Exited || ev is SpawnFailed ==> ({
            let (next, commands) = spec_step(s, ev);
            &&& commands.len() >= 1
            &&& commands[0] == Command::CloseGates
            &&& forall|i: int|
                0 <= i < commands.len() && (#[trigger] commands[i]) is Spawn ==> i >= 1
            &&& s.phase is GaveUp ==> commands == seq![Command::CloseGates]
            &&& !(s.phase is GaveUp) ==> commands.len() == 2 && (commands[1] is Spawn
                || commands[1] is GiveUp)
            &&& !(next.phase is Ready)
            &&& !(next.phase is Listening)
        }),
{
}

/// RS-2. Backoff: the `n`-th consecutive restart waits `min(2^(n-1), 60)`
/// seconds. The wait is 1, 2, 4, 8, 16 and 32 seconds for the first six, it
/// doubles while it is under 60, and it is 60 from the seventh on, so the
/// state loses nothing by counting only to [`BACKOFF_STEPS`].
pub proof fn lemma_rs2_backoff_doubles_to_sixty(n: nat)
    ensures
        n >= 1 ==> spec_backoff(n) == vstd::math::min(pow2((n - 1) as nat) as int, 60),
        spec_backoff(1) == 1,
        spec_backoff(2) == 2,
        spec_backoff(3) == 4,
        spec_backoff(4) == 8,
        spec_backoff(5) == 16,
        spec_backoff(6) == 32,
        spec_backoff(7) == 60,
        n >= BACKOFF_STEPS ==> spec_backoff(n) == BACKOFF_MAX_SECS,
        n >= 2 && spec_backoff(n) < BACKOFF_MAX_SECS ==> spec_backoff(n) == 2 * spec_backoff(
            (n - 1) as nat,
        ),
        1 <= n ==> 1 <= spec_backoff(n) <= BACKOFF_MAX_SECS,
{
    lemma_rs2_backoff_table(n);
    lemma_rs2_backoff_table(1);
    lemma_rs2_backoff_table(2);
    lemma_rs2_backoff_table(3);
    lemma_rs2_backoff_table(4);
    lemma_rs2_backoff_table(5);
    lemma_rs2_backoff_table(6);
    lemma_rs2_backoff_table(7);
}

/// RS-2. Every spawn waits what the rule says: the spawn after an exit waits
/// the backoff of this restart, one more than the restarts the state has
/// counted, and the spawn the user asks for waits nothing. RS-7: the spawn
/// after a failed spawn waits the same backoff as the one after an exit.
pub proof fn lemma_rs2_spawn_waits_the_backoff(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            forall|i: int|
                0 <= i < commands.len() && (#[trigger] commands[i]) is Spawn
                    ==> commands[i]->after_secs == (if ev is Exited || ev is SpawnFailed {
                    spec_backoff(s.restarts + 1)
                } else {
                    0nat
                })
        }),
{
    lemma_rs2_backoff_table(s.restarts + 1);
}

/// RS-2. The `n + 1`-th consecutive restart waits `min(2^n, 60)` seconds:
/// whenever the state has counted `n` consecutive restarts, up to
/// [`BACKOFF_STEPS`], an exit that is followed by a spawn waits the backoff
/// of the true number, and the state then has counted `n + 1`.
pub proof fn lemma_rs2_nth_consecutive_restart_waits(
    s: SupervisorModel,
    code: Option<i32>,
    at_secs: u64,
    n: nat,
)
    requires
        !(s.phase is GaveUp),
        !spec_gives_up(s.exits, at_secs),
        s.restarts == vstd::math::min(n as int, BACKOFF_STEPS as int),
    ensures
        ({
            let (next, commands) = spec_step(s, HelperEvent::Exited { code, at_secs });
            &&& commands.len() == 2
            &&& commands[1] is Spawn
            &&& commands[1]->after_secs == spec_backoff(n + 1)
            &&& commands[1]->after_secs == vstd::math::min(pow2(n) as int, 60)
            &&& next.restarts == vstd::math::min((n + 1) as int, BACKOFF_STEPS as int)
        }),
{
    lemma_rs2_backoff_doubles_to_sixty(n + 1);
    lemma_rs2_backoff_doubles_to_sixty(s.restarts + 1);
}

/// RS-2. What ends a run of consecutive restarts: a `Bootstrap { ready: true }`
/// event, giving up, and the user's restart after that. Every other event
/// leaves the count as it is, and only an exit that is followed by a spawn
/// raises it. RS-7: a failed spawn counts as an exit here.
pub proof fn lemma_rs2_ready_ends_the_run_of_restarts(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            let spawned_for_an_exit = (ev is Exited || ev is SpawnFailed) && commands.len() == 2
                && commands[1] is Spawn;
            &&& !(s.phase is GaveUp) && ev is Bootstrap && ev->ready ==> next.restarts == 0
            &&& (ev is Exited || ev is SpawnFailed) && !(s.phase is GaveUp) && !spawned_for_an_exit
                ==> next.phase is GaveUp && next.restarts == 0
            &&& s.phase is GaveUp && ev is UserRestart ==> next.restarts == 0
            &&& spawned_for_an_exit ==> next.restarts == spec_counted(s.restarts)
            &&& ev is Listening || (ev is Bootstrap && !ev->ready) || (ev is UserRestart && !(
            s.phase is GaveUp)) || (s.phase is GaveUp && !(ev is UserRestart)) ==> next.restarts
                == s.restarts
        }),
{
}

/// RS-3. Giving up: an exit makes the supervisor give up exactly when it is
/// the fifth within ten minutes, which is when the history holds four exits
/// and this one comes at most [`EXIT_WINDOW_SECS`] seconds after the oldest
/// of them. The answer is then `CloseGates` and `GiveUp`, with no `Spawn`.
/// `maybe_outdated` is set exactly when each of the five exits, the four kept
/// and this one, had code 1 and came before its helper instance's first
/// `ready` event or at most [`HELPER_OUTDATED_WINDOW_SECS`] seconds after it.
/// Any other exit is followed by a spawn and joins the history, which keeps
/// its last four.
pub proof fn lemma_rs3_gives_up_on_the_fifth_exit(
    s: SupervisorModel,
    code: Option<i32>,
    at_secs: u64,
)
    requires
        supervisor_ok(s),
        !(s.phase is GaveUp),
    ensures
        ({
            let (next, commands) = spec_step(s, HelperEvent::Exited { code, at_secs });
            let record = ExitRecord { at_secs, code, first_ready_secs: s.first_ready };
            let run = s.exits.push(record);
            let fifth = s.exits.len() == EXIT_LIMIT - 1 && at_secs <= s.exits[0].at_secs
                + EXIT_WINDOW_SECS;
            &&& spec_gives_up(s.exits, at_secs) <==> fifth
            &&& fifth ==> {
                &&& run.len() == EXIT_LIMIT
                &&& next.phase is GaveUp
                &&& next.exits.len() == 0
                &&& commands == seq![
                    Command::CloseGates,
                    Command::GiveUp { maybe_outdated: spec_maybe_outdated(run) },
                ]
                &&& spec_maybe_outdated(run) <==> forall|i: int|
                    0 <= i < EXIT_LIMIT ==> (#[trigger] run[i]).code == Some(1i32) && (
                    run[i].first_ready_secs matches Some(ready) ==> run[i].at_secs <= ready
                        + HELPER_OUTDATED_WINDOW_SECS)
            }
            &&& !fifth ==> {
                &&& next.phase is Starting
                &&& next.exits == if s.exits.len() == EXIT_LIMIT - 1 {
                    run.subrange(1, EXIT_LIMIT as int)
                } else {
                    run
                }
                &&& commands.len() == 2
                &&& commands[0] == Command::CloseGates
                &&& commands[1] is Spawn
            }
        }),
{
}

/// RS-3. An exit without a code, or with any code but 1, never looks like an
/// outdated Tor component, and neither does one that came more than
/// [`HELPER_OUTDATED_WINDOW_SECS`] seconds after its instance was first
/// ready. An exit with code 1 from an instance that never was ready does.
pub proof fn lemma_rs3_outdated_needs_code_one_and_an_early_exit(exit: ExitRecord)
    ensures
        spec_outdated_like(exit) <==> exit.code == Some(1i32) && (
        exit.first_ready_secs matches Some(ready) ==> exit.at_secs <= ready
            + HELPER_OUTDATED_WINDOW_SECS),
        exit.code is None ==> !spec_outdated_like(exit),
        exit.code == Some(1i32) && exit.first_ready_secs is None ==> spec_outdated_like(exit),
        forall|run: Seq<ExitRecord>, i: int|
            0 <= i < run.len() && !spec_outdated_like(#[trigger] run[i]) ==> !spec_maybe_outdated(
                run,
            ),
{
}

/// RS-3. A supervisor that gave up answers no event but `UserRestart`: the
/// state is unchanged, an `Exited` gets `CloseGates` alone, and every other
/// event gets nothing. So it issues no `Spawn` and never opens the gates.
/// RS-7: a `SpawnFailed` gets what an `Exited` gets, here `CloseGates` alone,
/// and it is the only other event that can make the supervisor give up.
pub proof fn lemma_rs3_gave_up_until_user_restart(s: SupervisorModel, ev: HelperEvent)
    ensures
        s.phase is GaveUp && !(ev is UserRestart) ==> ({
            let (next, commands) = spec_step(s, ev);
            &&& next == s
            &&& commands == if ev is Exited || ev is SpawnFailed {
                seq![Command::CloseGates]
            } else {
                Seq::<Command>::empty()
            }
            &&& forall|i: int| 0 <= i < commands.len() ==> !((#[trigger] commands[i]) is Spawn)
        }),
        ({
            let (next, commands) = spec_step(s, ev);
            commands.contains(Command::GiveUp { maybe_outdated: true }) || commands.contains(
                Command::GiveUp { maybe_outdated: false },
            ) ==> (ev is Exited || ev is SpawnFailed) && next.phase is GaveUp && !(
            s.phase is GaveUp)
        }),
{
}

/// RS-3. No `Spawn` follows until `UserRestart`: in a run from a supervisor
/// that gave up, as long as no event is `UserRestart` the state stays as it
/// was, and no event gets a `Spawn` or an `OpenGates`. RS-7: a `SpawnFailed`
/// gets `CloseGates` alone there, as an `Exited` does.
pub proof fn lemma_rs3_no_spawn_until_user_restart(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
)
    requires
        s.phase is GaveUp,
        0 <= i < events.len(),
        forall|k: int| 0 <= k <= i ==> !((#[trigger] events[k]) is UserRestart),
    ensures
        spec_run(s, events.take(i)) == s,
        spec_run(s, events.take(i + 1)) == s,
        spec_commands_at(s, events, i) == if events[i] is Exited || events[i] is SpawnFailed {
            seq![Command::CloseGates]
        } else {
            Seq::<Command>::empty()
        },
        forall|j: int|
            0 <= j < spec_commands_at(s, events, i).len() ==> !((#[trigger] spec_commands_at(
                s,
                events,
                i,
            )[j]) is Spawn) && spec_commands_at(s, events, i)[j] != Command::OpenGates,
{
    lemma_rs3_gave_up_is_absorbing(s, events.take(i));
    lemma_rs6_run_is_its_steps(s, events, i);
}

/// RS-3. After the supervisor gave up, the user's restart spawns a helper at
/// once, with the last port as its hint, and begins a new run: no exit and no
/// restart is counted, so the next four exits are each followed by a spawn.
pub proof fn lemma_rs3_user_restart_begins_a_new_run(s: SupervisorModel)
    requires
        s.phase is GaveUp,
    ensures
        ({
            let (next, commands) = spec_step(s, HelperEvent::UserRestart);
            &&& commands == seq![
                Command::Spawn { after_secs: 0, port_hint: spec_port_hint(s.port) },
            ]
            &&& next.phase is Starting
            &&& next.exits.len() == 0
            &&& next.restarts == 0
            &&& next.port == s.port
            &&& next.first_ready is None
        }),
        forall|other: SupervisorModel|
            !(other.phase is GaveUp) ==> #[trigger] spec_step(other, HelperEvent::UserRestart) == (
                other,
                Seq::<Command>::empty(),
            ),
{
}

/// RS-3. Five exits within ten minutes: in a run of five exits from a state
/// with no exit in its history, each of the first four is followed by a
/// spawn, and the fifth makes the supervisor give up exactly when it comes at
/// most [`EXIT_WINDOW_SECS`] seconds after the first. When it comes later it
/// is followed by a spawn too.
pub proof fn lemma_rs3_five_exits_within_ten_minutes(s: SupervisorModel, events: Seq<HelperEvent>)
    requires
        !(s.phase is GaveUp),
        s.exits.len() == 0,
        events.len() == EXIT_LIMIT,
        forall|k: int| 0 <= k < events.len() ==> (#[trigger] events[k]) is Exited,
    ensures
        forall|k: int|
            0 <= k < EXIT_LIMIT - 1 ==> (#[trigger] spec_commands_at(s, events, k)).len() == 2
                && spec_commands_at(s, events, k)[0] == Command::CloseGates && spec_commands_at(
                s,
                events,
                k,
            )[1] is Spawn,
        spec_commands_at(s, events, EXIT_LIMIT - 1).len() == 2,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[0] == Command::CloseGates,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[1] is GiveUp <==> events[EXIT_LIMIT
            - 1]->Exited_at_secs <= events[0]->Exited_at_secs + EXIT_WINDOW_SECS,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[1] is Spawn <==> events[EXIT_LIMIT
            - 1]->Exited_at_secs > events[0]->Exited_at_secs + EXIT_WINDOW_SECS,
{
    lemma_rs6_run_is_its_steps(s, events, 0);
    lemma_rs6_run_is_its_steps(s, events, 1);
    lemma_rs6_run_is_its_steps(s, events, 2);
    lemma_rs6_run_is_its_steps(s, events, 3);
}

/// RS-4. Port: every `Spawn` carries the last port as its hint, or 0 when no
/// helper has listened yet. The last port is the port of the last `Listening`
/// event the supervisor acted on, and no other event changes it.
pub proof fn lemma_rs4_spawn_carries_the_last_port(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            &&& forall|i: int|
                0 <= i < commands.len() && (#[trigger] commands[i]) is Spawn
                    ==> commands[i]->port_hint == spec_port_hint(s.port)
            &&& spec_port_hint(s.port) == match s.port {
                Some(port) => port,
                None => 0u16,
            }
            &&& ev is Listening && !(s.phase is GaveUp) ==> next.port == Some(ev->port)
            &&& !(ev is Listening) || s.phase is GaveUp ==> next.port == s.port
        }),
{
}

/// RS-4. A `Listening` event with the last port issues no `RebuildClients`.
/// One with a different port, or the first ever, issues it exactly once, as
/// the last command and after `Resend`. No other event issues it, and a
/// supervisor that gave up issues none. The port is then the last port, so
/// the same event again issues none.
pub proof fn lemma_rs4_rebuild_exactly_for_a_new_port(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            &&& !(ev is Listening) || s.phase is GaveUp ==> !commands.contains(
                Command::RebuildClients,
            )
            &&& ev is Listening && !(s.phase is GaveUp) ==> {
                let changed = s.port != Some(ev->port);
                &&& commands.contains(Command::RebuildClients) <==> changed
                &&& changed ==> commands.last() == Command::RebuildClients && forall|i: int|
                    0 <= i < commands.len() - 1 ==> #[trigger] commands[i]
                        != Command::RebuildClients
                &&& commands.contains(Command::Resend)
                &&& commands.len() <= 3
                &&& next.phase is Listening
                &&& !spec_step(next, ev).1.contains(Command::RebuildClients)
            }
        }),
{
    let (next, commands) = spec_step(s, ev);
    if ev is Listening && !(s.phase is GaveUp) {
        if s.phase is Ready {
            assert(commands[1] == Command::Resend);
        } else {
            assert(commands[0] == Command::Resend);
        }
    }
}

/// RS-5. Gates open only when ready: `OpenGates` is issued only for a
/// `Bootstrap { ready: true }` event that finds the supervisor waiting for
/// one after a `Listening` event, and it is then the whole answer. The gates
/// are open afterwards, and they never become open without the command. They
/// are open exactly in [`Phase::Ready`]: an event that ends it gets
/// `CloseGates` as its first command, and only an `Exited` or a `Listening`
/// event ends it. RS-7: a `SpawnFailed` ends it too, as an `Exited` does, and
/// leaves no helper that listens.
pub proof fn lemma_rs5_gates_open_only_when_ready(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            &&& commands.contains(Command::OpenGates) <==> ev is Bootstrap && ev->ready
                && s.phase is Listening
            &&& commands.contains(Command::OpenGates) ==> commands == seq![Command::OpenGates]
                && next.phase is Ready
            &&& next.phase is Ready ==> s.phase is Ready || commands.contains(Command::OpenGates)
            &&& next.phase is Listening ==> ev is Listening || (s.phase is Listening && !(
            ev is Exited) && !(ev is SpawnFailed))
            &&& s.phase is Ready && !(next.phase is Ready) ==> (ev is Exited || ev is SpawnFailed
                || ev is Listening) && commands.len() >= 1 && commands[0] == Command::CloseGates
            &&& s.phase is Ready && (ev is Exited || ev is SpawnFailed || ev is Listening) ==> !(
            next.phase is Ready)
        }),
{
    let (next, commands) = spec_step(s, ev);
    if ev is Bootstrap && ev->ready && s.phase is Listening {
        assert(commands[0] == Command::OpenGates);
    }
}

/// RS-5. `OpenGates` comes only after the last `Listening` event and, when
/// the port changed, after `RebuildClients`: in a run from a state that does
/// not wait for a `ready` event, an event that gets `OpenGates` is a
/// `Bootstrap { ready: true }` event, and before it there is a `Listening`
/// event with no `Listening` and no `Exited` event in between. That
/// `Listening` event got `RebuildClients` exactly when its port was not the
/// last one. RS-7: no `SpawnFailed` event lies in between either.
pub proof fn lemma_rs5_open_gates_follows_listening(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
)
    requires
        !(s.phase is Listening),
        0 <= i < events.len(),
        spec_commands_at(s, events, i).contains(Command::OpenGates),
    ensures
        events[i] is Bootstrap,
        events[i]->ready,
        exists|j: int|
            {
                &&& 0 <= j < i
                &&& (#[trigger] events[j]) is Listening
                &&& forall|k: int|
                    j < k < i ==> !((#[trigger] events[k]) is Listening) && !(events[k] is Exited)
                        && !(events[k] is SpawnFailed)
                &&& spec_commands_at(s, events, j).contains(Command::RebuildClients) <==> spec_run(
                    s,
                    events.take(j),
                ).port != Some(events[j]->port)
            },
{
    let before = events.take(i);
    lemma_rs5_gates_open_only_when_ready(spec_run(s, before), events[i]);
    lemma_rs5_listening_phase_follows_a_listening_event(s, before);
    let j = choose|j: int| #[trigger] listening_since(s, before, j);
    assert(before.take(j) =~= events.take(j));
    assert forall|k: int| j < k < i implies !((#[trigger] events[k]) is Listening) && !(
    events[k] is Exited) && !(events[k] is SpawnFailed) by {
        assert(before[k] == events[k]);
    }
    assert(events[j] == before[j]);
    lemma_rs4_rebuild_exactly_for_a_new_port(spec_run(s, events.take(j)), events[j]);
}

/// RS-6. Determinism and totality: an event in a state has exactly one
/// answer, and it keeps the state well formed. The history then holds fewer
/// than [`EXIT_LIMIT`] exits and the answer at most three commands.
pub proof fn lemma_rs6_step_is_bounded(s: SupervisorModel, ev: HelperEvent)
    ensures
        supervisor_ok(s) ==> supervisor_ok(spec_step(s, ev).0) && spec_step(s, ev).0.exits.len()
            < EXIT_LIMIT,
        spec_step(s, ev).1.len() <= 3,
        forall|next: SupervisorModel, commands: Seq<Command>|
            #![trigger restart_ok(s, ev, next, commands)]
            restart_ok(s, ev, next, commands) <==> next == spec_step(s, ev).0 && commands
                == spec_step(s, ev).1,
        supervisor_ok(spec_started()),
        spec_started().phase is Starting && spec_started().exits.len() == 0
            && spec_started().restarts == 0 && spec_started().port is None
            && spec_started().first_ready is None,
{
}

/// RS-6. The exit history the supervisor keeps is bounded: after any run of
/// events from a well-formed state, the started one included, the state is
/// well formed and holds fewer than [`EXIT_LIMIT`] exits.
pub proof fn lemma_rs6_history_stays_bounded(s: SupervisorModel, events: Seq<HelperEvent>)
    requires
        supervisor_ok(s),
    ensures
        supervisor_ok(spec_run(s, events)),
        spec_run(s, events).exits.len() < EXIT_LIMIT,
        spec_run(s, events).restarts <= BACKOFF_STEPS,
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_rs6_history_stays_bounded(s, events.drop_last());
    }
}

/// RS-7. Failed spawns: a `SpawnFailed` event is answered exactly as an
/// `Exited` event without a code at the same time, in every state. So what
/// RS-1 to RS-6 say of an exit, they say of a failed spawn: the gates close
/// first, it counts as one of the five exits within ten minutes, and the
/// spawn after it waits the backoff of that restart.
pub proof fn lemma_rs7_failed_spawn_is_an_exit_without_a_code(s: SupervisorModel, at_secs: u64)
    ensures
        spec_step(s, HelperEvent::SpawnFailed { at_secs }) == spec_step(
            s,
            HelperEvent::Exited { code: None, at_secs },
        ),
        spec_exit_time(HelperEvent::SpawnFailed { at_secs }) == at_secs,
        forall|code: Option<i32>| #[trigger]
            spec_exit_time(HelperEvent::Exited { code, at_secs }) == at_secs,
{
}

/// RS-7. A failed spawn is never reported as outdated. When it is the fifth
/// exit within ten minutes, its `GiveUp` has `maybe_outdated` unset, whatever
/// the four exits before it were. When it is not, the exit it leaves in the
/// history has no code.
pub proof fn lemma_rs7_failed_spawn_is_never_reported_outdated(s: SupervisorModel, at_secs: u64)
    ensures
        ({
            let (next, commands) = spec_step(s, HelperEvent::SpawnFailed { at_secs });
            &&& !commands.contains(Command::GiveUp { maybe_outdated: true })
            &&& !(s.phase is GaveUp) && spec_gives_up(s.exits, at_secs) ==> commands == seq![
                Command::CloseGates,
                Command::GiveUp { maybe_outdated: false },
            ]
            &&& !(s.phase is GaveUp) && !spec_gives_up(s.exits, at_secs) ==> next.exits.len() >= 1
                && next.exits.last().code is None && next.exits.last().at_secs == at_secs
        }),
{
    let record = ExitRecord { at_secs, code: None, first_ready_secs: s.first_ready };
    let run = s.exits.push(record);
    assert(run[s.exits.len() as int] == record);
}

/// RS-7. A run of exits that holds a failed spawn is never reported as
/// outdated: while the history the state keeps holds an exit without a code,
/// as a failed spawn leaves one, no event gets a `GiveUp` with
/// `maybe_outdated` set, whatever the code of the exit that makes the
/// supervisor give up.
pub proof fn lemma_rs7_run_with_a_failed_spawn_is_not_outdated(
    s: SupervisorModel,
    ev: HelperEvent,
    k: int,
)
    requires
        0 <= k < s.exits.len(),
        s.exits[k].code is None,
    ensures
        !spec_step(s, ev).1.contains(Command::GiveUp { maybe_outdated: true }),
{
    if ev is Exited {
        let record = ExitRecord {
            at_secs: ev->Exited_at_secs,
            code: ev->code,
            first_ready_secs: s.first_ready,
        };
        assert(s.exits.push(record)[k] == s.exits[k]);
    } else if ev is SpawnFailed {
        lemma_rs7_failed_spawn_is_never_reported_outdated(s, ev->SpawnFailed_at_secs);
    }
}

/// RS-7. A run reaches the state that the run with each failed spawn
/// replaced by an exit without a code reaches.
proof fn lemma_rs7_run_reaches_the_state_of_its_exits(s: SupervisorModel, events: Seq<HelperEvent>)
    ensures
        spec_run(s, events) == spec_run(s, spec_as_exits(events)),
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_rs7_run_reaches_the_state_of_its_exits(s, events.drop_last());
        assert(spec_as_exits(events).drop_last() =~= spec_as_exits(events.drop_last()));
    }
}

/// RS-7. Failed spawns over a run: replacing every `SpawnFailed` event of a
/// run by an `Exited` event without a code at the same time changes neither
/// the state the run reaches nor the commands any of its events gets. So
/// what RS-1 to RS-6 say of runs with exits, they say of runs with failed
/// spawns.
pub proof fn lemma_rs7_run_with_failed_spawns_is_a_run_of_exits(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
)
    requires
        0 <= i < events.len(),
    ensures
        spec_as_exits(events).len() == events.len(),
        forall|k: int|
            0 <= k < events.len() ==> #[trigger] spec_as_exits(events)[k] == (
            if events[k] is SpawnFailed {
                HelperEvent::Exited { code: None, at_secs: events[k]->SpawnFailed_at_secs }
            } else {
                events[k]
            }),
        spec_run(s, events) == spec_run(s, spec_as_exits(events)),
        spec_commands_at(s, events, i) == spec_commands_at(s, spec_as_exits(events), i),
{
    lemma_rs7_run_reaches_the_state_of_its_exits(s, events);
    lemma_rs7_run_reaches_the_state_of_its_exits(s, events.take(i));
    assert(spec_as_exits(events).take(i) =~= spec_as_exits(events.take(i)));
}

/// RS-7. Five exits within ten minutes, failed spawns among them: in a run of
/// five events from a state with no exit in its history, each an exit or a
/// failed spawn and at least one a failed spawn, each of the first four is
/// followed by a spawn. The fifth makes the supervisor give up exactly when
/// it comes at most [`EXIT_WINDOW_SECS`] seconds after the first, and that
/// `GiveUp` has `maybe_outdated` unset.
pub proof fn lemma_rs7_five_exits_with_a_failed_spawn(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    failed: int,
)
    requires
        !(s.phase is GaveUp),
        s.exits.len() == 0,
        events.len() == EXIT_LIMIT,
        forall|k: int|
            0 <= k < events.len() ==> (#[trigger] events[k]) is Exited || events[k] is SpawnFailed,
        0 <= failed < EXIT_LIMIT,
        events[failed] is SpawnFailed,
    ensures
        forall|k: int|
            0 <= k < EXIT_LIMIT - 1 ==> (#[trigger] spec_commands_at(s, events, k)).len() == 2
                && spec_commands_at(s, events, k)[0] == Command::CloseGates && spec_commands_at(
                s,
                events,
                k,
            )[1] is Spawn,
        spec_commands_at(s, events, EXIT_LIMIT - 1).len() == 2,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[0] == Command::CloseGates,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[1] == (Command::GiveUp {
            maybe_outdated: false,
        }) <==> spec_exit_time(events[EXIT_LIMIT - 1]) <= spec_exit_time(events[0])
            + EXIT_WINDOW_SECS,
        spec_commands_at(s, events, EXIT_LIMIT - 1)[1] is Spawn <==> spec_exit_time(
            events[EXIT_LIMIT - 1],
        ) > spec_exit_time(events[0]) + EXIT_WINDOW_SECS,
{
    // The run of exits answers alike, and holds an exit without a code. The
    // call to RS-3's lemma for that run is a hint the proof can do without,
    // at six times the cost.
    let exits = spec_as_exits(events);
    assert forall|k: int| 0 <= k < EXIT_LIMIT implies #[trigger] spec_commands_at(s, events, k)
        == spec_commands_at(s, exits, k) by {
        lemma_rs7_run_with_failed_spawns_is_a_run_of_exits(s, events, k);
    }
    lemma_rs3_five_exits_within_ten_minutes(s, exits);
    lemma_rs6_run_is_its_steps(s, exits, 0);
    lemma_rs6_run_is_its_steps(s, exits, 1);
    lemma_rs6_run_is_its_steps(s, exits, 2);
    lemma_rs6_run_is_its_steps(s, exits, 3);
    let fourth = spec_run(s, exits.take(EXIT_LIMIT - 1));
    if failed < EXIT_LIMIT - 1 {
        lemma_rs7_run_with_a_failed_spawn_is_not_outdated(fourth, exits[EXIT_LIMIT - 1], failed);
    } else {
        lemma_rs7_failed_spawn_is_never_reported_outdated(
            fourth,
            events[EXIT_LIMIT - 1]->SpawnFailed_at_secs,
        );
    }
}

/// RS-8. Lease admission, for one event. A lease is sent at once exactly
/// while a helper instance has reported its port, and has an opening
/// scheduled at once exactly while the gates are open. The supervisor comes
/// to send leases at once only by an event that gets `Resend`, and every
/// `Listening` event it acts on gets `Resend`: so a lease that was not sent
/// at once is carried by a `Resend` to the first instance that could take
/// it, and every later instance is sent every lease again. An exit and a
/// failed spawn leave no instance to send to. The gates come to be open only
/// by `OpenGates`, which schedules every lease.
pub proof fn lemma_rs8_lease_is_sent_now_or_by_the_next_resend(s: SupervisorModel, ev: HelperEvent)
    ensures
        ({
            let (next, commands) = spec_step(s, ev);
            let before = spec_lease_admission(s);
            let after = spec_lease_admission(next);
            &&& before.send_now <==> s.phase is Listening || s.phase is Ready
            &&& before.schedule_open <==> s.phase is Ready
            &&& before.schedule_open ==> before.send_now
            &&& !before.send_now && after.send_now ==> commands.contains(Command::Resend)
            &&& ev is Listening && !(s.phase is GaveUp) ==> commands.contains(Command::Resend)
                && after.send_now && !after.schedule_open
            &&& ev is Exited || ev is SpawnFailed ==> !after.send_now && !after.schedule_open
            &&& !before.schedule_open && after.schedule_open ==> commands.contains(
                Command::OpenGates,
            ) && before.send_now
        }),
{
    lemma_rs4_rebuild_exactly_for_a_new_port(s, ev);
}

/// RS-8. No lease is left out, over a run. From a state that does not wait
/// for a `ready` event, which is every state where a lease is not sent at
/// once and the one where the gates are open, an event that gets `OpenGates`
/// comes after an event that got `Resend`, with no `Exited`, no `SpawnFailed`
/// and no other `Listening` event in between. So the helper instance whose
/// readiness opens the gates is the one that `Resend` went to, and it was
/// sent every lease the supervisor held then. In the remaining state, where
/// the supervisor waits for a `ready` event, a lease is sent at once.
pub proof fn lemma_rs8_gates_open_only_after_a_resend(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
)
    requires
        !spec_lease_admission(s).send_now || spec_lease_admission(s).schedule_open,
        0 <= i < events.len(),
        spec_commands_at(s, events, i).contains(Command::OpenGates),
    ensures
        exists|j: int|
            {
                &&& 0 <= j < i
                &&& (#[trigger] events[j]) is Listening
                &&& spec_commands_at(s, events, j).contains(Command::Resend)
                &&& forall|k: int|
                    j < k < i ==> !((#[trigger] events[k]) is Listening) && !(events[k] is Exited)
                        && !(events[k] is SpawnFailed)
            },
{
    let before = events.take(i);
    lemma_rs5_listening_phase_follows_a_listening_event(s, before);
    let j = choose|j: int| #[trigger] listening_since(s, before, j);
    assert(before.take(j) =~= events.take(j));
    assert forall|k: int| j < k < i implies !((#[trigger] events[k]) is Listening) && !(
    events[k] is Exited) && !(events[k] is SpawnFailed) by {
        assert(before[k] == events[k]);
    }
    lemma_rs4_rebuild_exactly_for_a_new_port(spec_run(s, events.take(j)), events[j]);
}

/// RS-9. The helper is needed exactly when at least one account has the
/// policy `tor`: not with no account at all, and not for `tor-external`,
/// `proxy` and `direct` accounts alone.
pub proof fn lemma_rs9_helper_is_needed_exactly_for_a_tor_account(policies: Seq<NetworkPolicy>)
    ensures
        spec_helper_needed(policies) <==> exists|i: int|
            0 <= i < policies.len() && (#[trigger] policies[i]) is Tor,
        spec_helper_needed(policies) <==> policies.contains(NetworkPolicy::Tor),
        !spec_helper_needed(Seq::<NetworkPolicy>::empty()),
        (forall|i: int|
            0 <= i < policies.len() ==> (#[trigger] policies[i]) is TorExternal
                || policies[i] is Proxy || policies[i] is Direct) ==> !spec_helper_needed(policies),
{
}

/// RS-9. The helper is started with the first `tor` account and stopped with
/// the last. With one more account it is needed exactly when it was needed
/// before or the new account's policy is `tor`. When the only `tor` account
/// goes away, it is needed no longer.
pub proof fn lemma_rs9_helper_starts_with_the_first_tor_account_and_stops_with_the_last(
    policies: Seq<NetworkPolicy>,
    policy: NetworkPolicy,
    k: int,
)
    ensures
        spec_helper_needed(policies.push(policy)) <==> spec_helper_needed(policies)
            || policy is Tor,
        0 <= k < policies.len() && policies[k] is Tor && (forall|i: int|
            0 <= i < policies.len() && i != k ==> !((#[trigger] policies[i]) is Tor))
            ==> spec_helper_needed(policies) && !spec_helper_needed(policies.remove(k)),
{
    let more = policies.push(policy);
    if spec_helper_needed(policies) {
        let i = choose|i: int| 0 <= i < policies.len() && (#[trigger] policies[i]) is Tor;
        assert(more[i] is Tor);
    }
    if policy is Tor {
        assert(more[policies.len() as int] is Tor);
    }
}

/// A run of events is a run of its first part and then of the rest.
proof fn lemma_rs6_run_in_two_parts(
    s: SupervisorModel,
    first: Seq<HelperEvent>,
    rest: Seq<HelperEvent>,
)
    ensures
        spec_run(s, first + rest) == spec_run(spec_run(s, first), rest),
    decreases rest.len(),
{
    if rest.len() == 0 {
        assert(first + rest =~= first);
    } else {
        lemma_rs6_run_in_two_parts(s, first, rest.drop_last());
        assert((first + rest).drop_last() =~= first + rest.drop_last());
    }
}

/// RS-10. Whether an event closes gates that are open.
spec fn closes_gates(ev: HelperEvent) -> bool {
    ev is Exited || ev is SpawnFailed || ev is Listening
}

/// RS-10. The rounds of a run only grow. Gates that are closed at its start
/// are open at its end only in a later round, unless the count has reached
/// its limit.
proof fn lemma_rs10_closed_gates_open_in_a_later_round(s: SupervisorModel, events: Seq<HelperEvent>)
    requires
        supervisor_ok(s),
    ensures
        spec_run(s, events).round >= s.round,
        !(s.phase is Ready) && spec_run(s, events).phase is Ready ==> spec_run(s, events).round
            > s.round || s.round == GATE_ROUND_LIMIT,
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_rs10_closed_gates_open_in_a_later_round(s, events.drop_last());
        lemma_rs6_history_stays_bounded(s, events.drop_last());
    }
}

/// RS-10. A run in which no event closes the gates leaves open gates open,
/// in their round and on their port.
proof fn lemma_rs10_open_gates_stay_until_closed(s: SupervisorModel, events: Seq<HelperEvent>)
    requires
        s.phase is Ready,
        forall|k: int| 0 <= k < events.len() ==> !closes_gates(#[trigger] events[k]),
    ensures
        spec_run(s, events).phase is Ready,
        spec_run(s, events).round == s.round,
        spec_run(s, events).port == s.port,
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_rs10_open_gates_stay_until_closed(s, events.drop_last());
        assert(!closes_gates(events[events.len() - 1]));
    }
}

/// RS-10. Once event `i` of a run has left the gates closed, no opening of
/// the round before that event, or of an earlier one, is due at the end.
proof fn lemma_rs10_a_closing_voids_earlier_rounds(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
    round: nat,
)
    requires
        supervisor_ok(s),
        0 <= i < events.len(),
        !(spec_run(s, events.take(i + 1)).phase is Ready),
        round <= spec_run(s, events.take(i)).round,
    ensures
        spec_opening_port(spec_run(s, events), round) is None,
{
    lemma_rs6_history_stays_bounded(s, events.take(i));
    lemma_rs6_run_is_its_steps(s, events, i);
    lemma_rs10_closed_gates_open_in_a_later_round(
        spec_run(s, events.take(i + 1)),
        events.skip(i + 1),
    );
    lemma_rs6_run_in_two_parts(s, events.take(i + 1), events.skip(i + 1));
    assert(events.take(i + 1) + events.skip(i + 1) =~= events);
}

/// RS-10. Which openings are still due, by the events alone. An opening
/// scheduled in state `s`, whose gates are open, still opens its gate after
/// a run of events exactly when none of them is an `Exited`, a `SpawnFailed`
/// or a `Listening` event: those are the ones that close the gates. It then
/// opens on the port of `s`. What came after a closing changes nothing, a
/// new `OpenGates` included.
pub proof fn lemma_rs10_an_opening_is_due_until_the_gates_close(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
)
    requires
        supervisor_ok(s),
        s.phase is Ready,
        s.round < GATE_ROUND_LIMIT,
    ensures
        spec_opening_port(spec_run(s, events), s.round) is Some <==> forall|k: int|
            0 <= k < events.len() ==> !((#[trigger] events[k]) is Exited) && !(
            events[k] is SpawnFailed) && !(events[k] is Listening),
        spec_opening_port(spec_run(s, events), s.round) is Some ==> spec_opening_port(
            spec_run(s, events),
            s.round,
        ) == s.port && s.port is Some && spec_run(s, events).phase is Ready,
{
    if forall|k: int| 0 <= k < events.len() ==> !closes_gates(#[trigger] events[k]) {
        lemma_rs10_open_gates_stay_until_closed(s, events);
    } else {
        let i = choose|i: int| 0 <= i < events.len() && closes_gates(#[trigger] events[i]);
        lemma_rs6_run_is_its_steps(s, events, i);
        lemma_rs10_closed_gates_open_in_a_later_round(s, events.take(i));
        lemma_rs10_a_closing_voids_earlier_rounds(s, events, i, s.round);
    }
}

/// RS-10. What `CloseGates` does to the openings that wait, by the commands
/// alone: once an event of a run got `CloseGates`, no opening scheduled
/// before it, in the round open then or in an earlier one, opens a gate at
/// that event or at any time after it.
pub proof fn lemma_rs10_close_gates_voids_every_opening_before_it(
    s: SupervisorModel,
    events: Seq<HelperEvent>,
    i: int,
    round: nat,
)
    requires
        supervisor_ok(s),
        0 <= i < events.len(),
        spec_commands_at(s, events, i).contains(Command::CloseGates),
        round <= spec_run(s, events.take(i)).round,
    ensures
        spec_opening_port(spec_run(s, events.take(i + 1)), round) is None,
        spec_opening_port(spec_run(s, events), round) is None,
{
    lemma_rs6_run_is_its_steps(s, events, i);
    lemma_rs10_a_closing_voids_earlier_rounds(s, events, i, round);
}

/// RS-10, in values. The first helper listens on `port` and is ready: the
/// first round, and its openings open on `port`, also after a bootstrap
/// event and a user's restart. The helper exits before a delay has run out:
/// the opening is void while the next instance starts, while it listens and
/// once it is ready, on the same port as on another, where only the
/// openings of the second round open a gate, and on the new port. The same
/// holds when the helper reports another port without an exit.
pub proof fn lemma_rs10_a_delay_that_outlasts_the_helper(port: u16, other: u16)
    requires
        port != other,
    ensures
        ({
            let listens = |p: u16| HelperEvent::Listening { port: p };
            let ready = |at_secs: u64| HelperEvent::Bootstrap { ready: true, at_secs };
            let exit = HelperEvent::Exited { code: Some(1i32), at_secs: 5 };
            let failed = HelperEvent::SpawnFailed { at_secs: 5 };
            let after = |events: Seq<HelperEvent>, round: nat|
                spec_opening_port(
                    spec_run(
                        spec_started(),
                        seq![HelperEvent::Listening { port }, ready(0)] + events,
                    ),
                    round,
                );
            let calm = seq![
                HelperEvent::Bootstrap { ready: false, at_secs: 1 },
                ready(2),
                HelperEvent::UserRestart,
            ];
            &&& after(Seq::empty(), 1) == Some(port)
            &&& after(calm, 1) == Some(port)
            &&& after(seq![exit], 1) is None
            &&& after(seq![failed], 1) is None
            &&& after(seq![exit, listens(port)], 1) is None
            &&& after(seq![exit, listens(port), ready(20)], 1) is None
            &&& after(seq![exit, listens(port), ready(20)], 2) == Some(port)
            &&& after(seq![exit, listens(other), ready(20)], 1) is None
            &&& after(seq![exit, listens(other), ready(20)], 2) == Some(other)
            &&& after(seq![listens(other)], 1) is None
            &&& after(seq![listens(other), ready(8)], 1) is None
            &&& after(seq![listens(other), ready(8)], 2) == Some(other)
        }),
{
    let ready = |at_secs: u64| HelperEvent::Bootstrap { ready: true, at_secs };
    let exit = HelperEvent::Exited { code: Some(1i32), at_secs: 5 };
    let failed = HelperEvent::SpawnFailed { at_secs: 5 };
    let same = HelperEvent::Listening { port };
    let moved = HelperEvent::Listening { port: other };
    let calm = seq![
        HelperEvent::Bootstrap { ready: false, at_secs: 1 },
        ready(2),
        HelperEvent::UserRestart,
    ];
    let first = seq![same, ready(0)];
    let open = spec_run(spec_started(), first);
    lemma_run_of_up_to_three(spec_started(), same, ready(0), exit);
    assert(open.phase is Ready && open.round == 1 && open.port == Some(port));
    // Each run goes on from the state in which the gates first opened.
    lemma_rs6_run_in_two_parts(spec_started(), first, calm);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![exit]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![failed]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![exit, same]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![exit, same, ready(20)]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![exit, moved, ready(20)]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![moved]);
    lemma_rs6_run_in_two_parts(spec_started(), first, seq![moved, ready(8)]);
    lemma_run_of_up_to_three(open, calm[0], calm[1], calm[2]);
    lemma_run_of_up_to_three(open, exit, same, ready(20));
    lemma_run_of_up_to_three(open, exit, moved, ready(20));
    lemma_run_of_up_to_three(open, failed, same, ready(20));
    lemma_run_of_up_to_three(open, moved, ready(8), exit);
}

/// A run of no, one, two or three events, step by step.
proof fn lemma_run_of_up_to_three(
    s: SupervisorModel,
    a: HelperEvent,
    b: HelperEvent,
    c: HelperEvent,
)
    ensures
        spec_run(s, Seq::empty()) == s,
        spec_run(s, seq![a]) == spec_step(s, a).0,
        spec_run(s, seq![a, b]) == spec_step(spec_step(s, a).0, b).0,
        spec_run(s, seq![a, b, c]) == spec_step(spec_step(spec_step(s, a).0, b).0, c).0,
{
    reveal_with_fuel(spec_run, 2);
    assert(seq![a].drop_last() =~= Seq::empty());
    assert(seq![a, b].drop_last() =~= seq![a]);
    assert(seq![a, b, c].drop_last() =~= seq![a, b]);
}

} // verus!
