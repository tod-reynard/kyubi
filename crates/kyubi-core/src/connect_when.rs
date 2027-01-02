// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When an account is connected (D594 to D596): how it starts with its
//! profile, what connects one that rests, when one pauses by itself, and,
//! in [`apart`], which profiles never run at the same time and how long one
//! waits for another.
//!
//! Component 146 of [verification.md](../../../docs/verification.md),
//! properties CW-1 to CW-18.
//!
//! - [`begin`]: how an account starts when its profile is connected, and
//!   [`Begin::state`], the state that is;
//! - [`connects`]: whether a paused account connects upon a cause;
//! - [`after_act`]: an account's next state and what the registry holds, after
//!   a pause, a connect or a login;
//! - [`after_restart`]: an account's next state after a restart in its place;
//! - [`idle`]: whether an account pauses by itself, or when to look again;
//! - [`apart::Connections`]: the profiles that run, the one that waits, and
//!   the steps that never let two of one group run together.
//!
//! No name and no identifier enters: an account is the one the shell asks
//! about, and a profile is a [`ProfileRef`](crate::layout::ProfileRef), a
//! number the shell interns. The core reads no clock and draws nothing. Where
//! something is not known, nothing connects.
pub mod apart;

use crate::account_state::{
    AccountState, EdgeModel, after_pause, after_resume, after_sign_in, after_stop, at_restore,
};
#[cfg(verus_only)]
use crate::account_state::{
    lemma_an_edge_neither_rests_nor_starts, lemma_as9_where_an_account_starts,
    lemma_as12_pause_and_resume, lemma_as14_the_store_is_kept_only_after_a_soft_sign_out,
    lemma_states_told_apart, spec_after_pause, spec_after_resume, spec_after_sign_in,
    spec_after_stop, spec_at_restore, spec_edge, spec_syncs_or_sends,
};
use crate::profiles::Phase;
use vstd::prelude::*;

verus! {

/// CW-6. How long until the next look at an account that would pause but for
/// what is under way, in milliseconds: a minute.
pub const BUSY_LOOK_MS: u64 = 60_000;

/// CW-1. How an account starts when its profile is connected: one the user
/// paused rests whatever its mode is, one of another mode than `auto` rests
/// for that mode, and the others start or are locked by their keys.
pub closed spec fn spec_begin(enabled: bool, mode: StartMode, keys: bool) -> Begin {
    if !enabled {
        Begin::Rests(Resting::ByHand)
    } else {
        match mode {
            StartMode::Auto => if keys {
                Begin::Starts
            } else {
                Begin::Locked
            },
            StartMode::Paused => Begin::Rests(Resting::EachTime),
            StartMode::OnDemand => Begin::Rests(Resting::UntilTurnedTo),
            StartMode::Unread => Begin::Rests(Resting::ModeUnread),
        }
    }
}

/// CW-2. The state an account begins in.
pub closed spec fn spec_first_state(begin: Begin) -> AccountState {
    match begin {
        Begin::Starts => AccountState::Starting,
        Begin::Locked => AccountState::Locked,
        Begin::Rests(_) => AccountState::Paused,
    }
}

/// CW-3. Whether the user turned to the account: moved the focus into one of
/// its panels, opened one, or chose it.
pub open spec fn spec_turned_to(cause: Cause) -> bool {
    cause is FocusMoved || cause is PanelOpened || cause is Chosen
}

/// CW-3. Whether a paused account connects upon a cause.
pub closed spec fn spec_connects(
    phase: Phase,
    state: AccountState,
    enabled: bool,
    mode: StartMode,
    cause: Cause,
) -> bool {
    &&& phase is Active
    &&& state is Paused
    &&& cause is Connect || (enabled && mode is OnDemand && spec_turned_to(cause))
}

/// CW-4. An account's state, and what the registry's `enabled` is, after an
/// act. The state follows component 18's own edge for it.
pub closed spec fn spec_after_act(state: AccountState, enabled: bool, act: Act) -> Standing {
    match act {
        Act::PausedByHand => Standing { state: spec_after_pause(state), enabled: false },
        Act::PausedByItself => Standing { state: spec_after_pause(state), enabled },
        Act::Connected { keys } => Standing {
            state: spec_after_resume(state, keys),
            enabled: true,
        },
        Act::SignedIn { same_device } => {
            let next = spec_after_sign_in(state, same_device);
            Standing { state: next, enabled: enabled || next != state }
        },
    }
}

/// CW-18. An account's state after it was restarted in its place: one that
/// ran, or had stopped, starts again where its profile runs, and every other
/// is as its actor's stop leaves it.
pub closed spec fn spec_after_restart(
    phase: Phase,
    state: AccountState,
    keys: bool,
) -> AccountState {
    let stopped = spec_after_stop(state);
    if phase is Active && stopped is Stopped {
        spec_at_restore(true, keys)
    } else {
        stopped
    }
}

/// CW-6. Whether an account in a state may pause by itself: it syncs or
/// sends, or it is locked and would once its keys are unlocked.
pub open spec fn spec_may_pause(state: AccountState) -> bool {
    spec_syncs_or_sends(state) || state is Locked
}

/// CW-6. The time without use before which the account does not pause, in
/// milliseconds, or none when it never does by itself.
pub closed spec fn spec_limit_ms(facts: IdleFacts) -> Option<int> {
    match facts.limit_minutes {
        Some(minutes) => if spec_may_pause(facts.state) && facts.mode is OnDemand && minutes > 0 {
            Some(minutes * 60_000)
        } else {
            None
        },
        None => None,
    }
}

/// CW-6. What is added to a limit, in milliseconds: the seed's place between
/// nothing and a quarter of it.
pub closed spec fn spec_extra_ms(seed: u64, limit: int) -> int {
    seed as int % (limit / 4 + 1)
}

/// CW-6. How long the account was not used: nothing when the clock is before
/// its last use.
pub closed spec fn spec_unused_ms(facts: IdleFacts) -> int {
    if facts.now >= facts.last_use {
        facts.now - facts.last_use
    } else {
        0
    }
}

/// CW-6. Whether an account pauses by itself, or when to look again.
pub closed spec fn spec_idle(facts: IdleFacts) -> IdleStep {
    match spec_limit_ms(facts) {
        None => IdleStep::Never,
        Some(limit) => {
            let after = limit + spec_extra_ms(facts.seed, limit);
            if facts.focused {
                IdleStep::LookIn(limit as u64)
            } else if spec_unused_ms(facts) < after {
                IdleStep::LookIn((after - spec_unused_ms(facts)) as u64)
            } else if facts.busy {
                IdleStep::LookIn(BUSY_LOOK_MS)
            } else {
                IdleStep::Pause
            }
        },
    }
}

/// The value of `accounts.connection.start_mode` for an account (D595).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StartMode {
    /// It connects with its profile.
    Auto,
    /// It starts paused each time.
    Paused,
    /// It starts paused and connects when the user turns to it.
    OnDemand,
    /// The setting could not be read.
    Unread,
}

/// Why an account rests, for the panel that says so.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resting {
    /// The user paused it, and the registry holds that (D594).
    ByHand,
    /// Its start mode is `paused`.
    EachTime,
    /// Its start mode is `on-demand`, and the user has not turned to it.
    UntilTurnedTo,
    /// Its start mode could not be read.
    ModeUnread,
}

/// How an account starts when its profile is connected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Begin {
    /// It connects.
    Starts,
    /// It would connect, and its store key or its session was not read.
    Locked,
    /// It rests. Its keys are not needed.
    Rests(Resting),
}

/// What happened that might connect a paused account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The user asked for it to be connected: its button, `account::Resume`
    /// by key, palette or menu.
    Connect,
    /// The user moved the focus into one of its panels.
    FocusMoved,
    /// The user opened one of its panels.
    PanelOpened,
    /// The user chose the account, in the navigator or a switcher.
    Chosen,
    /// The focus came to one of its panels by something else: the panel
    /// before it was closed, or its profile came into the window.
    FocusFell,
    /// A window came back with its panels.
    WindowRestored,
    /// A window got the focus from the system.
    WindowActivated,
    /// A notification came, or was pressed.
    Notification,
    /// The pointer passed over something of it.
    PointerOver,
    /// Time passed.
    Timer,
}

/// What was done to an account that its state and the registry both follow.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// The user paused it.
    PausedByHand,
    /// It paused by itself ([`idle`]).
    PausedByItself,
    /// It was connected, whatever [`connects`] allowed it for.
    Connected {
        /// Whether its store key and its session were read then.
        keys: bool,
    },
    /// The user signed in again, and the login succeeded.
    SignedIn {
        /// Whether the server gave the device the account had.
        same_device: bool,
    },
}

/// How an account stands: its state, and the registry's `enabled`, which a
/// restart of kyubi keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The account's state.
    pub state: AccountState,
    /// Whether the account starts with its profile, as far as the user's own
    /// pause is concerned.
    pub enabled: bool,
}

/// What [`idle`] is told of an account. The times are of one clock, in
/// milliseconds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IdleFacts {
    /// Its state.
    pub state: AccountState,
    /// Its start mode as it is now.
    pub mode: StartMode,
    /// `accounts.connection.idle_pause_minutes`: none, or 0, is off.
    pub limit_minutes: Option<u32>,
    /// When the user last used it: the last moment one of its panels had the
    /// focus, or when it was connected or chosen, whichever is later.
    pub last_use: u64,
    /// The seed of the random time that comes on top of the limit: drawn from
    /// the operating system's random source once for each stretch without
    /// use, when it begins, and the same at every look until it ends.
    pub seed: u64,
    /// Now.
    pub now: u64,
    /// Whether one of its panels has the focus.
    pub focused: bool,
    /// Whether it sends, uploads, verifies or recovers something.
    pub busy: bool,
}

/// Whether an account pauses by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IdleStep {
    /// Not by itself. The shell asks again when a setting changed and when
    /// the account starts.
    Never,
    /// Now.
    Pause,
    /// Not now: look again in so many milliseconds.
    LookIn(u64),
}

/// CW-1. Decides how an account starts when its profile is connected, from
/// the registry's `enabled`, its start mode and whether its store key and
/// session were read (`keys`).
///
/// An answer of `Rests` does not depend on `keys`, so the shell asks with
/// `keys` true first, and reads the keys of an account only when the answer
/// is `Starts`. The function has no precondition and never panics.
pub fn begin(enabled: bool, mode: StartMode, keys: bool) -> (begin: Begin)
    ensures
        begin == spec_begin(enabled, mode, keys),
        // The user's own word goes first, whatever the mode.
        begin == Begin::Rests(Resting::ByHand) <==> !enabled,
        begin == Begin::Rests(Resting::EachTime) <==> enabled && mode is Paused,
        begin == Begin::Rests(Resting::UntilTurnedTo) <==> enabled && mode is OnDemand,
        begin == Begin::Rests(Resting::ModeUnread) <==> enabled && mode is Unread,
        // Only `auto` connects with its profile, and only with its keys.
        begin is Starts <==> enabled && mode is Auto && keys,
        begin is Locked <==> enabled && mode is Auto && !keys,
{
    if !enabled {
        return Begin::Rests(Resting::ByHand);
    }
    match mode {
        StartMode::Auto => if keys {
            Begin::Starts
        } else {
            Begin::Locked
        },
        StartMode::Paused => Begin::Rests(Resting::EachTime),
        StartMode::OnDemand => Begin::Rests(Resting::UntilTurnedTo),
        StartMode::Unread => Begin::Rests(Resting::ModeUnread),
    }
}

impl Begin {
    /// CW-2. The state the account begins in: `Paused` for every reason to
    /// rest, and else what [`crate::account_state::at_restore`] gives.
    pub fn state(self) -> (state: AccountState)
        ensures
            state == spec_first_state(self),
            state is Paused <==> self is Rests,
            state is Starting <==> self is Starts,
            state is Locked <==> self is Locked,
            spec_syncs_or_sends(state) <==> self is Starts,
    {
        let state = match self {
            Begin::Starts => AccountState::Starting,
            Begin::Locked => AccountState::Locked,
            Begin::Rests(_) => AccountState::Paused,
        };
        proof {
            lemma_states_told_apart(state);
        }
        state
    }
}

/// CW-3. Decides whether an account connects upon `cause`, from the phase of
/// its profile, its state, the registry's `enabled` and its start mode as it
/// is now.
///
/// Nothing connects an account that is not paused, or whose profile does not
/// run. The user's own *Connect* connects any other. Turning to it connects
/// it only under `on-demand`, and never one the user paused. The function has
/// no precondition and never panics.
pub fn connects(
    phase: Phase,
    state: AccountState,
    enabled: bool,
    mode: StartMode,
    cause: Cause,
) -> (yes: bool)
    ensures
        yes == spec_connects(phase, state, enabled, mode, cause),
        cause is Connect ==> (yes <==> phase is Active && state is Paused),
        cause is FocusMoved || cause is PanelOpened || cause is Chosen ==> (yes <==> phase is Active
            && state is Paused && enabled && mode is OnDemand),
        cause is FocusFell || cause is WindowRestored || cause is WindowActivated
            || cause is Notification || cause is PointerOver || cause is Timer ==> !yes,
{
    if !matches!(phase, Phase::Active) || !matches!(state, AccountState::Paused) {
        return false;
    }
    match cause {
        Cause::Connect => true,
        Cause::FocusMoved | Cause::PanelOpened | Cause::Chosen => {
            enabled && matches!(mode, StartMode::OnDemand)
        },
        Cause::FocusFell
        | Cause::WindowRestored
        | Cause::WindowActivated
        | Cause::Notification
        | Cause::PointerOver
        | Cause::Timer => false,
    }
}

/// CW-4. Decides how an account stands after an act: its next state, by
/// component 18's edge for it, and the registry's `enabled`.
///
/// The user's pause clears `enabled` whatever the state is: also of an account
/// that is signed out, whose state it leaves, of a locked one, and of one that
/// had paused by itself. So it rests until the user connects it, over a
/// restart too (D594). A pause by itself leaves `enabled`: the account still
/// connects when the user turns to it. A connect sets it, and so does a login
/// that starts the account, which is the user's own word as well. The
/// function has no precondition and never panics.
pub fn after_act(state: AccountState, enabled: bool, act: Act) -> (after: Standing)
    ensures
        after == spec_after_act(state, enabled, act),
        // The registry.
        act is PausedByHand ==> !after.enabled,
        act is PausedByItself ==> after.enabled == enabled,
        act is Connected ==> after.enabled,
        act matches Act::SignedIn { same_device } ==> (after.enabled <==> enabled
            || state is SignedOut || state is Locked || state is SoftLoggedOut && same_device),
        // The state. A pause leaves none that syncs or sends.
        act is PausedByHand || act is PausedByItself ==> {
            &&& !spec_syncs_or_sends(after.state)
            &&& state is SoftLoggedOut || state is SignedOut ==> after.state == state
            &&& !(state is SoftLoggedOut) && !(state is SignedOut) ==> after.state is Paused
        },
        act matches Act::Connected { keys } ==> {
            &&& state is Paused && keys ==> after.state is Starting
            &&& state is Paused && !keys ==> after.state is Locked
            &&& !(state is Paused) ==> after.state == state
        },
        act matches Act::SignedIn { same_device } ==> {
            &&& state is SignedOut || state is Locked || state is SoftLoggedOut && same_device
                ==> after.state is Starting
            &&& !(state is SignedOut) && !(state is Locked) && !(state is SoftLoggedOut
                && same_device) ==> after.state == state
        },
{
    proof {
        lemma_states_told_apart(state);
    }
    match act {
        Act::PausedByHand => Standing { state: after_pause(state), enabled: false },
        Act::PausedByItself => Standing { state: after_pause(state), enabled },
        Act::Connected { keys } => Standing { state: after_resume(state, keys), enabled: true },
        Act::SignedIn { same_device } => {
            proof {
                lemma_as14_the_store_is_kept_only_after_a_soft_sign_out(state, same_device);
            }
            // A login that is not refused starts an account that did not run.
            let starts = match state {
                AccountState::SignedOut | AccountState::Locked => true,
                AccountState::SoftLoggedOut => same_device,
                AccountState::Starting
                | AccountState::WaitingForTor
                | AccountState::Syncing
                | AccountState::Offline
                | AccountState::Error
                | AccountState::Paused
                | AccountState::Unsupported
                | AccountState::Stopped => false,
            };
            Standing { state: after_sign_in(state, same_device), enabled: enabled || starts }
        },
    }
}

/// CW-18. Decides the state of an account that is restarted in its place, once
/// its actor has ended: because its connection was changed (D541), or for new
/// Tor circuits (D542). `state` may be the one before the actor's stop or the
/// one after it.
///
/// The shell builds an actor only when the answer is `Starting`. An account
/// that rests goes on resting: the restart is no *Connect*. One that ran, or
/// had stopped, starts again, or is locked where its keys were not read; one
/// that is locked, unsupported or signed out stays so. Where its profile does
/// not run, none starts. An answer that is neither `Starting` nor `Locked`
/// does not depend on `keys`, so the shell asks with `keys` true first, as it
/// asks [`begin`]. The registry's `enabled` is as it was. The function has no
/// precondition and never panics.
pub fn after_restart(phase: Phase, state: AccountState, keys: bool) -> (next: AccountState)
    ensures
        next == spec_after_restart(phase, state, keys),
        // What rests, what is locked, and what has no session stays so.
        state is Paused || state is Locked || state is Unsupported || state is SoftLoggedOut
            || state is SignedOut ==> next == state,
        // What ran starts, only where its profile runs, and only with its
        // keys.
        spec_syncs_or_sends(state) || state is Stopped ==> {
            &&& next is Starting <==> phase is Active && keys
            &&& next is Locked <==> phase is Active && !keys
            &&& next is Stopped <==> !(phase is Active)
        },
        spec_syncs_or_sends(next) ==> next is Starting && phase is Active,
{
    let stopped = after_stop(state);
    let next = if matches!(phase, Phase::Active) && matches!(stopped, AccountState::Stopped) {
        at_restore(true, keys)
    } else {
        stopped
    };
    proof {
        lemma_states_told_apart(state);
        lemma_states_told_apart(next);
    }
    next
}

/// CW-6. Decides whether an account pauses by itself, or when to look again.
///
/// Only an `on-demand` account with a limit does, one that syncs or sends or
/// is locked: an unlock would start a locked one, long after the user left
/// it. It pauses once it was not used for the limit and a random time of up to
/// a quarter of it on top, none of its panels has the focus and nothing is
/// under way. The random time is the seed's, so looking again changes
/// nothing. A clock that is before the last use counts as no time at all, so
/// it never pauses early. The function has no precondition, never panics and
/// never overflows.
pub fn idle(facts: IdleFacts) -> (step: IdleStep)
    ensures
        step == spec_idle(facts),
        // Off: another mode, no limit, or a limit of nothing; or an account
        // that would not connect anyway.
        step is Never <==> !(facts.mode is OnDemand) || facts.limit_minutes is None
            || facts.limit_minutes == Some(0u32) || facts.state is Paused || facts.state is Stopped
            || facts.state is Unsupported || facts.state is SoftLoggedOut
            || facts.state is SignedOut,
        // A pause, exactly.
        step is Pause <==> {
            &&& facts.mode is OnDemand
            &&& spec_may_pause(facts.state)
            &&& !facts.focused
            &&& !facts.busy
            &&& facts.limit_minutes is Some
            &&& facts.limit_minutes->0 > 0
            &&& facts.now - facts.last_use >= facts.limit_minutes->0 * 60_000 + facts.seed as int
                % (facts.limit_minutes->0 * 15_000 + 1)
        },
        // Else the time until a look can come to a pause: never at once, and
        // never later than the limit and a quarter of it.
        step matches IdleStep::LookIn(ms) ==> {
            let limit = facts.limit_minutes->0 * 60_000;
            let after = limit + facts.seed as int % (facts.limit_minutes->0 * 15_000 + 1);
            &&& 1 <= ms <= facts.limit_minutes->0 * 75_000
            &&& facts.focused ==> ms == limit
            &&& !facts.focused && facts.now < facts.last_use ==> ms == after
            &&& !facts.focused && 0 <= facts.now - facts.last_use < after ==> facts.now + ms
                == facts.last_use + after
            &&& !facts.focused && facts.now - facts.last_use >= after ==> ms == 60_000
        },
{
    proof {
        lemma_states_told_apart(facts.state);
    }
    let may_pause = match facts.state {
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Locked => true,
        AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => false,
    };
    let minutes = facts.limit_minutes.unwrap_or(0);
    if !may_pause || !matches!(facts.mode, StartMode::OnDemand) || minutes == 0 {
        return IdleStep::Never;
    }
    let limit = u64::from(minutes) * 60_000;
    let after = limit + facts.seed % (limit / 4 + 1);
    let unused = facts.now.saturating_sub(facts.last_use);
    if facts.focused {
        IdleStep::LookIn(limit)
    } else if unused < after {
        IdleStep::LookIn(after - unused)
    } else if facts.busy {
        IdleStep::LookIn(BUSY_LOOK_MS)
    } else {
        IdleStep::Pause
    }
}

// ---------------------------------------------------------------------------
// An account over a run (CW-5).
// ---------------------------------------------------------------------------
/// CW-5. An account as this component and component 18 keep it together: what
/// the registry holds, its state, and whether its profile runs.
#[verifier::ext_equal]
pub ghost struct Held {
    /// The registry's `enabled`, which a restart of kyubi keeps.
    pub enabled: bool,
    /// The account's state.
    pub state: AccountState,
    /// Whether its profile is connected.
    pub active: bool,
}

/// CW-5. What happens to an account.
pub ghost enum Event {
    /// Its profile was connected.
    ProfileConnected {
        /// Its start mode then.
        mode: StartMode,
        /// Whether its keys were read.
        keys: bool,
    },
    /// Its profile was disconnected, or kyubi was quit.
    ProfileDisconnected,
    /// Something happened that might connect it.
    Caused {
        /// Its start mode then.
        mode: StartMode,
        /// What.
        cause: Cause,
        /// Whether its keys were read then.
        keys: bool,
    },
    /// The user paused it.
    PausedByHand,
    /// It was looked at for a pause by itself. Its state is the one it has,
    /// whatever the facts say.
    Looked(IdleFacts),
    /// The user signed in again.
    SignedIn {
        /// Whether the server gave the device the account had.
        same_device: bool,
    },
    /// It was restarted in its place, for another connection or new circuits.
    Restarted {
        /// Whether its keys were read then.
        keys: bool,
    },
    /// Any other edge of component 18: its keys were unlocked, its sync
    /// service or its Tor bridge reported, a response came, its token was
    /// rejected, its server was checked, or its actor was stopped. The edges
    /// that have an event of their own above change nothing here.
    Moved(EdgeModel),
}

/// CW-5. An account after an act.
pub open spec fn spec_acted(held: Held, act: Act) -> Held {
    let after = spec_after_act(held.state, held.enabled, act);
    Held { state: after.state, enabled: after.enabled, ..held }
}

/// CW-5. The phase of the account's profile, as far as it is told apart here.
pub open spec fn spec_phase_of(held: Held) -> Phase {
    if held.active {
        Phase::Active
    } else {
        Phase::Inactive
    }
}

/// CW-5. An account after an event, as the answers here and the edges of
/// component 18 have it. An account whose profile does not run has no actor:
/// only the user's pause and the profile's own connecting reach it.
pub open spec fn spec_happens(held: Held, event: Event) -> Held {
    match event {
        Event::ProfileConnected { mode, keys } => if held.active {
            held
        } else {
            Held {
                state: spec_first_state(spec_begin(held.enabled, mode, keys)),
                active: true,
                ..held
            }
        },
        Event::ProfileDisconnected => Held {
            state: spec_after_stop(held.state),
            active: false,
            ..held
        },
        Event::Caused { mode, cause, keys } => if spec_connects(
            spec_phase_of(held),
            held.state,
            held.enabled,
            mode,
            cause,
        ) {
            spec_acted(held, Act::Connected { keys })
        } else {
            held
        },
        Event::PausedByHand => spec_acted(held, Act::PausedByHand),
        Event::Looked(facts) => if spec_idle(IdleFacts { state: held.state, ..facts }) is Pause {
            spec_acted(held, Act::PausedByItself)
        } else {
            held
        },
        Event::SignedIn { same_device } => if held.active {
            spec_acted(held, Act::SignedIn { same_device })
        } else {
            held
        },
        Event::Restarted { keys } => Held {
            state: spec_after_restart(spec_phase_of(held), held.state, keys),
            ..held
        },
        Event::Moved(edge) => if !held.active || edge is Pause || edge is Resume
            || edge is SignedIn {
            held
        } else {
            Held { state: spec_edge(held.state, edge), ..held }
        },
    }
}

/// CW-5. An account after a run of events.
pub open spec fn spec_happened(held: Held, events: Seq<Event>) -> Held
    decreases events.len(),
{
    if events.len() == 0 {
        held
    } else {
        spec_happens(spec_happened(held, events.drop_last()), events.last())
    }
}

/// CW-5. Whether an event is the user's own word that the account is to be
/// connected: *Connect*, or a login.
pub open spec fn spec_users_word(event: Event) -> bool {
    event is SignedIn || event matches Event::Caused { cause: Cause::Connect, .. }
}

/// CW-5. Whether an account's start mode, where an event asks for it, is
/// `paused` or cannot be read.
pub open spec fn spec_mode_rests(event: Event) -> bool {
    match event {
        Event::ProfileConnected { mode, .. } => mode is Paused || mode is Unread,
        Event::Caused { mode, .. } => mode is Paused || mode is Unread,
        _ => true,
    }
}

/// CW-1. Where the mode is `auto`, and where the user paused the account, it
/// starts as AS-9 has a registry entry start; every other mode starts it as
/// one that is not enabled.
pub proof fn lemma_cw1_auto_starts_as_an_entry_does(enabled: bool, mode: StartMode, keys: bool)
    ensures
        mode is Auto ==> spec_first_state(spec_begin(enabled, mode, keys)) == spec_at_restore(
            enabled,
            keys,
        ),
        !(mode is Auto) ==> spec_first_state(spec_begin(enabled, mode, keys)) == spec_at_restore(
            false,
            keys,
        ),
        // Two accounts that rest, one paused by hand and one under its mode,
        // are not told apart by their state, but by this answer.
        enabled ==> spec_begin(enabled, mode, keys) != Begin::Rests(Resting::ByHand),
{
    lemma_as9_where_an_account_starts(enabled, keys);
    lemma_as9_where_an_account_starts(false, keys);
}

/// CW-3. A paused account that connects starts as AS-12's resume starts it.
pub proof fn lemma_cw3_connecting_is_a_resume(
    phase: Phase,
    state: AccountState,
    enabled: bool,
    mode: StartMode,
    cause: Cause,
)
    ensures
        spec_connects(phase, state, enabled, mode, cause) ==> {
            &&& spec_after_resume(state, true) is Starting
            &&& spec_after_resume(state, false) is Locked
        },
        spec_syncs_or_sends(state) ==> !spec_connects(phase, state, enabled, mode, cause),
{
    lemma_states_told_apart(state);
    lemma_what_the_users_acts_give(state);
}

/// CW-18. A restart is a stop and then a start where the account ran. It
/// starts nothing that a stop leaves in any state but `Stopped`, and its
/// answer is the same whether it is asked before the stop of the actor or
/// after it.
pub proof fn lemma_cw18_a_restart_is_no_connect(phase: Phase, state: AccountState, keys: bool)
    ensures
        spec_after_restart(phase, spec_after_stop(state), keys) == spec_after_restart(
            phase,
            state,
            keys,
        ),
        // A pause by hand or by itself, and then a new connection.
        !spec_syncs_or_sends(spec_after_restart(phase, spec_after_pause(state), keys)),
        // In values.
        spec_after_restart(Phase::Active, AccountState::Paused, true) is Paused,
        spec_after_restart(Phase::Active, AccountState::Syncing, true) is Starting,
        spec_after_restart(Phase::Active, AccountState::WaitingForTor, true) is Starting,
        spec_after_restart(Phase::Active, AccountState::Error, false) is Locked,
        spec_after_restart(Phase::Active, AccountState::Stopped, true) is Starting,
        spec_after_restart(Phase::Active, AccountState::Locked, true) is Locked,
        spec_after_restart(Phase::Active, AccountState::SoftLoggedOut, true) is SoftLoggedOut,
        spec_after_restart(Phase::Active, AccountState::Unsupported, true) is Unsupported,
        spec_after_restart(Phase::Stopping, AccountState::Syncing, true) is Stopped,
{
    lemma_what_a_restart_gives(phase, state, keys);
    lemma_what_a_restart_gives(phase, spec_after_stop(state), keys);
    lemma_what_a_restart_gives(phase, spec_after_pause(state), keys);
    lemma_what_the_users_acts_give(state);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Paused, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Syncing, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::WaitingForTor, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Error, false);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Stopped, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Locked, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::SoftLoggedOut, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Unsupported, true);
    lemma_what_a_restart_gives(Phase::Stopping, AccountState::Syncing, true);
}

/// What the user's pause, *Connect* and login make of each state.
proof fn lemma_what_the_users_acts_give(state: AccountState)
    ensures
        spec_after_pause(state) == (if state is SoftLoggedOut || state is SignedOut {
            state
        } else {
            AccountState::Paused
        }),
        spec_after_resume(state, true) == (if state is Paused {
            AccountState::Starting
        } else {
            state
        }),
        spec_after_resume(state, false) == (if state is Paused {
            AccountState::Locked
        } else {
            state
        }),
{
    lemma_states_told_apart(state);
    lemma_as12_pause_and_resume(state, true);
    lemma_as12_pause_and_resume(state, false);
    lemma_as9_where_an_account_starts(true, true);
    lemma_as9_where_an_account_starts(true, false);
}

/// What a restart in its place makes of each state.
proof fn lemma_what_a_restart_gives(phase: Phase, state: AccountState, keys: bool)
    ensures
        spec_after_restart(phase, state, keys) == (if !spec_syncs_or_sends(state) && !(
        state is Stopped) {
            state
        } else if !(phase is Active) {
            AccountState::Stopped
        } else if keys {
            AccountState::Starting
        } else {
            AccountState::Locked
        }),
        !spec_syncs_or_sends(state) <==> state is Locked || state is Paused || state is Unsupported
            || state is SoftLoggedOut || state is SignedOut || state is Stopped,
{
    lemma_states_told_apart(state);
    lemma_as9_where_an_account_starts(true, keys);
}

/// CW-5. What one event does to an account, whichever it is: what starts it,
/// what brings it to rest, to be locked or stopped, and what the registry
/// holds then.
proof fn lemma_what_an_event_does(held: Held, event: Event)
    ensures
        ({
            let after = spec_happens(held, event);
            &&& after.active == (held.active && !(event is ProfileDisconnected)
                || event is ProfileConnected)
            // The registry.
            &&& after.enabled && !held.enabled ==> spec_users_word(event) && held.active
            &&& held.enabled && !after.enabled
                ==> event is PausedByHand
            // What starts it.
            &&& spec_syncs_or_sends(after.state) && !spec_syncs_or_sends(held.state) ==> {
                &&& after.active
                &&& match event {
                    Event::ProfileConnected { mode, keys } => !held.active && held.enabled
                        && mode is Auto && keys,
                    Event::Caused { mode, cause, keys } => held.state is Paused && keys && (
                    cause is Connect || held.enabled && mode is OnDemand && spec_turned_to(cause)),
                    Event::SignedIn { .. } => held.state is SignedOut || held.state is SoftLoggedOut
                        || held.state is Locked,
                    Event::Moved(edge) => edge is Unlocked && held.state is Locked,
                    Event::Restarted { keys } => held.state is Stopped && keys,
                    _ => false,
                }
            }
            // What brings one that did not run to be locked or stopped.
            &&& after.state is Stopped && !(held.state is Stopped) ==> spec_syncs_or_sends(
                held.state,
            )
            &&& after.state is Locked && !(held.state is Locked) ==> match event {
                Event::ProfileConnected { mode, .. } => held.enabled && mode is Auto,
                Event::Caused { mode, cause, .. } => cause is Connect || held.enabled
                    && mode is OnDemand,
                Event::Restarted { .. } => held.state is Stopped || spec_syncs_or_sends(held.state),
                _ => false,
            }
            // What starts one, or would, is on the registry.
            &&& after.active && (spec_may_pause(after.state) || after.state is Stopped)
                ==> after.enabled || held.active && !held.enabled && (spec_may_pause(held.state)
                || held.state is Stopped)
            // What brings one to rest, or changes it, while it runs.
            &&& spec_syncs_or_sends(held.state) && held.active ==> {
                &&& after.state is Paused ==> event is PausedByHand || event is Looked
                    && event->Looked_0.mode is OnDemand
                &&& after != held ==> event is PausedByHand || event is ProfileDisconnected
                    || event is Looked || event is Restarted || event is Moved
                &&& event matches Event::Restarted { keys: true } ==> after.state is Starting
            }
        }),
{
    let after = spec_happens(held, event);
    lemma_states_told_apart(held.state);
    lemma_states_told_apart(after.state);
    lemma_what_the_users_acts_give(held.state);
    match event {
        Event::SignedIn { same_device } => {
            lemma_as14_the_store_is_kept_only_after_a_soft_sign_out(held.state, same_device);
        },
        Event::Restarted { keys } => {
            lemma_what_a_restart_gives(spec_phase_of(held), held.state, keys);
        },
        Event::Moved(edge) => if !(edge is Pause || edge is Resume || edge is SignedIn) {
            lemma_an_edge_neither_rests_nor_starts(held.state, edge);
        },
        _ => {},
    }
}

/// CW-5. An account the registry has as paused, and that neither runs nor
/// would once it is unlocked or restarted, stays so under every event but the
/// user's own word.
proof fn lemma_one_that_rests_rests_on(held: Held, event: Event)
    requires
        !held.enabled,
        !spec_syncs_or_sends(held.state) && !(held.state is Locked) && !(held.state is Stopped),
        !spec_users_word(event),
    ensures
        ({
            let after = spec_happens(held, event);
            &&& !after.enabled
            &&& !spec_syncs_or_sends(after.state)
            &&& !(after.state is Locked) && !(after.state is Stopped)
        }),
{
    lemma_what_an_event_does(held, event);
}

/// CW-5. What a run without the user's own word, and under modes that rest,
/// keeps of an account that rests: it does not run, and where its profile
/// does it is neither locked nor stopped.
proof fn lemma_no_event_connects_under_a_mode_that_rests(held: Held, events: Seq<Event>)
    requires
        !spec_syncs_or_sends(held.state),
        held.active ==> held.state is Paused,
        forall|i: int|
            0 <= i < events.len() ==> spec_mode_rests(#[trigger] events[i]) && !spec_users_word(
                events[i],
            ),
    ensures
        ({
            let after = spec_happened(held, events);
            &&& !spec_syncs_or_sends(after.state)
            &&& after.active ==> !(after.state is Locked) && !(after.state is Stopped)
        }),
    decreases events.len(),
{
    if events.len() > 0 {
        let before = events.drop_last();
        assert forall|i: int| 0 <= i < before.len() implies spec_mode_rests(#[trigger] before[i])
            && !spec_users_word(before[i]) by {
            assert(before[i] == events[i]);
        }
        lemma_no_event_connects_under_a_mode_that_rests(held, before);
        let last = events[events.len() - 1];
        assert(spec_mode_rests(last) && !spec_users_word(last));
        lemma_what_an_event_does(spec_happened(held, before), last);
    }
}

/// CW-5. An account the user paused neither syncs nor sends again before the
/// user's own word, *Connect* or a login, whatever its state was and whatever
/// happens meanwhile: restarts of kyubi and in its place, unlocked keys, a
/// new connection, changes of its start mode, and the user turning to it
/// among them.
pub proof fn lemma_cw5_a_pause_by_hand_lasts(held: Held, events: Seq<Event>)
    requires
        forall|i: int| 0 <= i < events.len() ==> !spec_users_word(#[trigger] events[i]),
    ensures
        ({
            let after = spec_happened(spec_happens(held, Event::PausedByHand), events);
            &&& !after.enabled
            &&& !spec_syncs_or_sends(
                after.state,
            )
            // Nor does it wait to be unlocked, or to be started in its place.
            &&& !(after.state is Locked) && !(after.state is Stopped)
        }),
    decreases events.len(),
{
    let paused = spec_happens(held, Event::PausedByHand);
    lemma_what_the_users_acts_give(held.state);
    lemma_states_told_apart(paused.state);
    if events.len() > 0 {
        let before = events.drop_last();
        assert forall|i: int| 0 <= i < before.len() implies !spec_users_word(
            #[trigger] before[i],
        ) by {
            assert(before[i] == events[i]);
        }
        lemma_cw5_a_pause_by_hand_lasts(held, before);
        assert(!spec_users_word(events[events.len() - 1]));
        lemma_one_that_rests_rests_on(spec_happened(paused, before), events.last());
    }
}

/// CW-5. An account whose mode is `paused`, or cannot be read, does not
/// connect before the user's own word, however often its profile does and
/// whatever else happens: from its first moment, before its profile was
/// connected, and from every moment at which it rests.
pub proof fn lemma_cw5_paused_waits_for_the_user(held: Held, events: Seq<Event>)
    requires
        !spec_syncs_or_sends(held.state),
        held.active ==> held.state is Paused,
        forall|i: int|
            0 <= i < events.len() ==> spec_mode_rests(#[trigger] events[i]) && !spec_users_word(
                events[i],
            ),
    ensures
        !spec_syncs_or_sends(spec_happened(held, events).state),
    decreases events.len(),
{
    lemma_no_event_connects_under_a_mode_that_rests(held, events);
}

/// CW-5. Everything that starts an account: its profile, under `auto` and
/// where the user did not pause it; the user's *Connect*; the user turning to
/// it, under `on-demand` and where the user did not pause it; a login; an
/// unlock of a locked one; and a restart in its place of one that had
/// stopped. And none starts but where its profile runs.
pub proof fn lemma_cw5_what_starts_an_account(held: Held, event: Event)
    requires
        !spec_syncs_or_sends(held.state),
        spec_syncs_or_sends(spec_happens(held, event).state),
    ensures
        spec_happens(held, event).active,
        match event {
            Event::ProfileConnected { mode, keys } => !held.active && held.enabled && mode is Auto
                && keys,
            Event::Caused { mode, cause, keys } => held.state is Paused && keys && (cause is Connect
                || held.enabled && mode is OnDemand && spec_turned_to(cause)),
            Event::SignedIn { .. } => held.state is SignedOut || held.state is SoftLoggedOut
                || held.state is Locked,
            Event::Moved(edge) => edge is Unlocked && held.state is Locked,
            Event::Restarted { keys } => held.state is Stopped && keys,
            _ => false,
        },
{
    lemma_what_an_event_does(held, event);
}

/// CW-5. The registry and the state agree: where a profile runs, an account
/// that syncs or sends, or would once it is unlocked or restarted in its
/// place, is one the registry has as enabled. So the next start of kyubi
/// finds no account paused that the user left connected, nor the reverse.
pub proof fn lemma_cw5_what_runs_is_enabled(held: Held, event: Event)
    requires
        held.active && (spec_may_pause(held.state) || held.state is Stopped) ==> held.enabled,
    ensures
        ({
            let after = spec_happens(held, event);
            after.active && (spec_may_pause(after.state) || after.state is Stopped)
                ==> after.enabled
        }),
{
    lemma_what_an_event_does(held, event);
    lemma_states_told_apart(spec_happens(held, event).state);
}

/// CW-5. One that runs under `paused`, `auto` or a mode that cannot be read
/// rests no sooner than the user pauses it or its profile is disconnected.
/// Under `on-demand` alone it may pause by itself. What the registry holds
/// changes by the user's pause alone. What else happens to one that runs is
/// component 18's: a restart in its place starts it again, and its own events
/// move it.
pub proof fn lemma_cw5_one_that_runs_stays(held: Held, event: Event)
    requires
        held.active,
        held.enabled,
        spec_syncs_or_sends(held.state),
        !(event is PausedByHand),
        !(event is ProfileDisconnected),
    ensures
        spec_happens(held, event).enabled,
        spec_happens(held, event).active,
        spec_happens(held, event).state is Paused ==> event is Looked
            && event->Looked_0.mode is OnDemand,
        spec_happens(held, event) != held ==> event is Looked || event is Restarted
            || event is Moved,
        event matches Event::Restarted { keys: true } ==> spec_happens(
            held,
            event,
        ).state is Starting,
{
    lemma_what_an_event_does(held, event);
}

/// CW-5. What an `on-demand` account does over a day, event by event.
pub proof fn lemma_cw5_a_day_in_values(quiet: IdleFacts)
    requires
        quiet.mode is OnDemand,
        quiet.limit_minutes == Some(15u32),
        quiet.last_use == 1_000,
        quiet.now == 901_000,
        quiet.seed == 0,
        !quiet.focused,
        !quiet.busy,
    ensures
        ({
            let mode = StartMode::OnDemand;
            let fresh = Held { enabled: true, state: AccountState::Stopped, active: false };
            let rests = Held { enabled: true, state: AccountState::Paused, active: true };
            let runs = Held { enabled: true, state: AccountState::Starting, active: true };
            let kept = Held { enabled: false, state: AccountState::Paused, active: true };
            let locked = Held { enabled: true, state: AccountState::Locked, active: true };
            let unlocks = Event::Moved(EdgeModel::Unlocked);
            // Its profile connects with the panels of the last session, one of
            // them in front, and a message is announced: it rests.
            &&& spec_happens(fresh, Event::ProfileConnected { mode, keys: true }) == rests
            &&& spec_happens(
                rests,
                Event::Caused { mode, cause: Cause::WindowRestored, keys: true },
            ) == rests
            &&& spec_happens(rests, Event::Caused { mode, cause: Cause::Notification, keys: true })
                == rests
            // The user goes into its panel, and leaves it for 15 minutes.
            &&& spec_happens(rests, Event::Caused { mode, cause: Cause::FocusMoved, keys: true })
                == runs
            &&& spec_happens(runs, Event::Looked(quiet)) == rests
            &&& spec_happens(runs, Event::Looked(IdleFacts { busy: true, ..quiet })) == runs
            &&& spec_happens(runs, Event::Looked(IdleFacts { now: 900_999, ..quiet }))
                == runs
            // The user pauses it: turning to it does nothing any more, and
            // Connect does.
            &&& spec_happens(runs, Event::PausedByHand) == kept
            &&& spec_happens(kept, Event::Caused { mode, cause: Cause::Chosen, keys: true }) == kept
            &&& spec_happens(kept, Event::Caused { mode, cause: Cause::Connect, keys: true })
                == runs
            // The user turns to it while the keyring is locked, and leaves it:
            // the unlock starts it before the look, and not after it.
            &&& spec_happens(rests, Event::Caused { mode, cause: Cause::FocusMoved, keys: false })
                == locked
            &&& spec_happens(locked, unlocks) == runs
            &&& spec_happens(locked, Event::Looked(quiet)) == rests
            &&& spec_happens(rests, unlocks) == rests
            &&& spec_happens(locked, Event::PausedByHand) == kept
            &&& spec_happens(kept, unlocks)
                == kept
            // It gets another connection, or new circuits.
            &&& spec_happens(rests, Event::Restarted { keys: true }) == rests
            &&& spec_happens(kept, Event::Restarted { keys: true }) == kept
            &&& spec_happens(runs, Event::Restarted { keys: true })
                == runs
            // The user pauses it by hand after it had paused by itself.
            &&& spec_happens(rests, Event::PausedByHand) == kept
        }),
{
    lemma_what_the_users_acts_give(AccountState::Paused);
    lemma_what_the_users_acts_give(AccountState::Starting);
    lemma_what_the_users_acts_give(AccountState::Locked);
    lemma_states_told_apart(AccountState::Starting);
    lemma_an_edge_neither_rests_nor_starts(AccountState::Locked, EdgeModel::Unlocked);
    lemma_an_edge_neither_rests_nor_starts(AccountState::Paused, EdgeModel::Unlocked);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Paused, true);
    lemma_what_a_restart_gives(Phase::Active, AccountState::Starting, true);
}

/// CW-4 and CW-5. An account that is signed out, event by event: a pause by
/// hand keeps it from starting with its profile, and a login is the user's
/// word that it is to run again.
pub proof fn lemma_cw4_signed_out_in_values()
    ensures
        ({
            let out = Held { enabled: true, state: AccountState::SoftLoggedOut, active: true };
            let kept = Held { enabled: false, state: AccountState::SoftLoggedOut, active: true };
            let gone = Held { enabled: false, state: AccountState::SoftLoggedOut, active: false };
            let mode = StartMode::Auto;
            &&& spec_happens(out, Event::PausedByHand) == kept
            &&& spec_happens(kept, Event::ProfileDisconnected) == gone
            &&& spec_happens(gone, Event::ProfileConnected { mode, keys: true }) == (Held {
                enabled: false,
                state: AccountState::Paused,
                active: true,
            })
            &&& spec_happens(kept, Event::Restarted { keys: true }) == kept
            &&& spec_happens(kept, Event::SignedIn { same_device: true }) == (Held {
                enabled: true,
                state: AccountState::Starting,
                active: true,
            })
            &&& spec_happens(kept, Event::SignedIn { same_device: false })
                == kept
            // Without the pause it starts with its profile, and is refused.
            &&& spec_happens(
                spec_happens(out, Event::ProfileDisconnected),
                Event::ProfileConnected { mode, keys: true },
            ) == (Held { enabled: true, state: AccountState::Starting, active: true })
        }),
{
    let out = AccountState::SoftLoggedOut;
    lemma_what_the_users_acts_give(out);
    lemma_states_told_apart(out);
    lemma_what_a_restart_gives(Phase::Active, out, true);
    lemma_as14_the_store_is_kept_only_after_a_soft_sign_out(out, true);
    lemma_as14_the_store_is_kept_only_after_a_soft_sign_out(out, false);
}

/// CW-6. A look on time finds it: an account that nobody used since, whose
/// panels have not the focus and that does nothing, pauses at the look that
/// was asked for, and at none before it.
pub proof fn lemma_cw6_the_next_look_is_on_time(facts: IdleFacts, sooner: u64)
    requires
        spec_idle(facts) is LookIn,
        !facts.focused,
        !facts.busy,
        facts.last_use <= facts.now,
        facts.now + spec_idle(facts)->LookIn_0 <= u64::MAX,
        facts.now <= sooner < facts.now + spec_idle(facts)->LookIn_0,
    ensures
        spec_idle(
            IdleFacts { now: (facts.now + spec_idle(facts)->LookIn_0) as u64, ..facts },
        ) is Pause,
        !(spec_idle(IdleFacts { now: sooner, ..facts }) is Pause),
{
}

/// CW-6. Whatever the seed is, an account does not pause before its limit, and
/// a look that comes once a quarter of the limit more has passed pauses it,
/// if nobody uses it and nothing is under way.
pub proof fn lemma_cw6_never_early_never_late(facts: IdleFacts)
    requires
        facts.limit_minutes is Some,
    ensures
        spec_idle(facts) is Pause ==> facts.now - facts.last_use >= facts.limit_minutes->0 * 60_000,
        ({
            &&& facts.mode is OnDemand
            &&& spec_may_pause(facts.state)
            &&& facts.limit_minutes->0 > 0
            &&& !facts.focused
            &&& !facts.busy
            &&& facts.now - facts.last_use >= facts.limit_minutes->0 * 75_000
        }) ==> spec_idle(facts) is Pause,
{
}

/// CW-6. Idle accounts in values.
pub proof fn lemma_cw6_idle_in_values(facts: IdleFacts)
    requires
        facts.state is Syncing,
        facts.mode is OnDemand,
        facts.limit_minutes == Some(30u32),
        facts.last_use == 5_000_000,
        facts.seed == 0,
        facts.now == 6_800_000,
        !facts.focused,
        !facts.busy,
    ensures
// 1,800 seconds are 30 minutes.

        spec_idle(facts) is Pause,
        spec_idle(IdleFacts { now: 6_799_999, ..facts }) == IdleStep::LookIn(1),
        spec_idle(IdleFacts { now: 5_600_000, ..facts }) == IdleStep::LookIn(1_200_000),
        // Another seed: up to 450 seconds more, to the millisecond, and the
        // same moment from every look.
        spec_idle(IdleFacts { seed: 1, ..facts }) == IdleStep::LookIn(1),
        spec_idle(IdleFacts { seed: 123_456, ..facts }) == IdleStep::LookIn(123_456),
        spec_idle(IdleFacts { seed: 123_456, now: 6_900_000, ..facts }) == IdleStep::LookIn(23_456),
        spec_idle(IdleFacts { seed: 123_456, now: 6_923_456, ..facts }) is Pause,
        spec_idle(IdleFacts { seed: 450_000, ..facts }) == IdleStep::LookIn(450_000),
        spec_idle(IdleFacts { seed: 450_001, ..facts }) is Pause,
        // The clock was put back an hour.
        spec_idle(IdleFacts { now: 1_400_000, ..facts }) == IdleStep::LookIn(1_800_000),
        spec_idle(IdleFacts { seed: 7, now: 1_400_000, ..facts }) == IdleStep::LookIn(1_800_007),
        // A panel has the focus, or something is under way.
        spec_idle(IdleFacts { focused: true, ..facts }) == IdleStep::LookIn(1_800_000),
        spec_idle(IdleFacts { busy: true, ..facts }) == IdleStep::LookIn(60_000),
        // A locked account pauses too, and one that rests or is signed out has
        // nothing to pause.
        spec_idle(IdleFacts { state: AccountState::Locked, ..facts }) is Pause,
        spec_idle(IdleFacts { state: AccountState::WaitingForTor, ..facts }) is Pause,
        spec_idle(IdleFacts { state: AccountState::Paused, ..facts }) is Never,
        spec_idle(IdleFacts { state: AccountState::SignedOut, ..facts }) is Never,
        // Off.
        spec_idle(IdleFacts { limit_minutes: None, ..facts }) is Never,
        spec_idle(IdleFacts { limit_minutes: Some(0u32), ..facts }) is Never,
        spec_idle(IdleFacts { mode: StartMode::Auto, ..facts }) is Never,
        spec_idle(IdleFacts { mode: StartMode::Paused, ..facts }) is Never,
        spec_idle(IdleFacts { mode: StartMode::Unread, ..facts }) is Never,
        // The longest there is.
        spec_idle(
            IdleFacts { limit_minutes: Some(u32::MAX), last_use: 0, now: u64::MAX, ..facts },
        ) is Pause,
{
    lemma_states_told_apart(AccountState::Syncing);
    lemma_states_told_apart(AccountState::WaitingForTor);
    lemma_states_told_apart(AccountState::Paused);
    lemma_states_told_apart(AccountState::SignedOut);
    assert(spec_extra_ms(1, 1_800_000) == 1) by (compute);
    assert(spec_extra_ms(7, 1_800_000) == 7) by (compute);
    assert(spec_extra_ms(123_456, 1_800_000) == 123_456) by (compute);
    assert(spec_extra_ms(450_000, 1_800_000) == 450_000) by (compute);
    assert(spec_extra_ms(450_001, 1_800_000) == 0) by (compute);
}

} // verus!
