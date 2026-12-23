// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sync restarts: when an account whose sync service stopped on an error
//! starts it again (D107).
//!
//! Component 45 of [verification.md](../../../docs/verification.md), "Sync
//! restarts", properties SY-1 to SY-10. matrix-sdk-ui 0.20.0's `SyncService`
//! ends its loop on any error and must be started again by its caller. The
//! account's actor keeps one [`Restarts`], which starts as
//! [`Restarts::new`] says, and one pending timer, and asks:
//!
//! - [`after_report`] for each state the sync service reports, converted to
//!   a [`SyncReport`] (an `Error` whose cause is a failed transport is
//!   reported as `Offline`). An answer [`RestartPlan::After`] replaces the
//!   pending timer; [`RestartPlan::Keep`] leaves it.
//! - [`after_response`] with each state the room list reports. The count
//!   is reset only by `Running`, which the list stores after its second
//!   response since a start. The timer is left. ([`responded`] of the same
//!   state says whether the account's state is stepped with
//!   `after_sync_response`.)
//! - [`after_wake`] on a resume from sleep or a network change. Its answer
//!   replaces the timer.
//! - [`restart_due`] with the account's state at the moment the timer ends;
//!   when it answers `true`, the actor calls `SyncService::start` on the
//!   account's own service, which does nothing while the service runs.
//!
//! Each delay is in milliseconds and comes from a seed the shell draws from
//! the operating system for that delay alone, so accounts that lose one
//! network together come back at independent times (D11). A restart builds
//! no client and changes no route (D6): the core only says when.
use crate::account_state::{AccountState, SyncReport};
#[cfg(verus_only)]
use crate::account_state::{spec_sync_phase, spec_syncs_or_sends};
use crate::notify::ListState;
use crate::timing::delay_in;
#[cfg(verus_only)]
use crate::timing::spec_delay_in;
#[cfg(verus_only)]
use vstd::arithmetic::power2::pow2;
use vstd::prelude::*;

verus! {

/// SY-2, SY-4, SY-7. The bounds of D107, in milliseconds: the first
/// failure's window is 1 to 2 s, each later one doubles up to 30 to 60 s,
/// and a wake restarts within 0 to 5 s.
pub const RESTART_BOUNDS: RestartBounds = RestartBounds {
    first_ms: 2_000,
    cap_ms: 60_000,
    wake_ms: 5_000,
};

/// SY-10. The least top of a failure's window, in milliseconds: 2, so that
/// its bottom, half the top, is at least 1 and no failure restarts at once,
/// whatever bounds the shell passes.
pub const RESTART_TOP_FLOOR_MS: u32 = 2;

/// SY-1. Whether a report of the sync service is a failure: `Error`, or
/// `Offline`, which the shell reports for an error whose cause is a failed
/// transport.
pub closed spec fn spec_failed(report: SyncReport) -> bool {
    report is Error || report is Offline
}

/// SY-2. `first_ms` doubled once for each of `failures` counted failures,
/// and never more than `cap_ms`.
pub closed spec fn spec_doubled(failures: nat, bounds: RestartBounds) -> u32 {
    if bounds.first_ms as nat * pow2(failures) <= bounds.cap_ms as nat {
        (bounds.first_ms as nat * pow2(failures)) as u32
    } else {
        bounds.cap_ms
    }
}

/// SY-2, SY-10. The top of the window of a failure that follows `failures`
/// others: [`spec_doubled`], and never less than [`RESTART_TOP_FLOOR_MS`],
/// so that the window's bottom is never none, whatever the bounds.
pub closed spec fn spec_top(failures: nat, bounds: RestartBounds) -> u32 {
    if spec_doubled(failures, bounds) < RESTART_TOP_FLOOR_MS {
        RESTART_TOP_FLOOR_MS
    } else {
        spec_doubled(failures, bounds)
    }
}

/// SY-2. The bottom of that window: half its top, rounded down.
pub closed spec fn spec_bottom(failures: nat, bounds: RestartBounds) -> u32 {
    spec_top(failures, bounds) / 2
}

/// SY-2. The delay before the restart a failure arms: drawn by `delay_in`'s
/// rule (TM-9) from the window when the shell has a seed, and the window's
/// top when the operating system gave none, so never sooner.
pub closed spec fn spec_failure_delay(
    failures: nat,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> u32 {
    match seed {
        Some(s) => spec_delay_in(s, spec_bottom(failures, bounds), spec_top(failures, bounds)),
        None => spec_top(failures, bounds),
    }
}

/// SY-3. The count after one more failure, held at `u32::MAX`.
pub closed spec fn spec_counted(failures: u32) -> u32 {
    if failures == u32::MAX {
        failures
    } else {
        (failures + 1) as u32
    }
}

/// SY-4. The delay before the restart a wake arms: drawn between none and
/// `wake_ms` by `delay_in`'s rule, and `wake_ms` without a seed.
pub closed spec fn spec_wake_delay(seed: Option<u64>, bounds: RestartBounds) -> u32 {
    match seed {
        Some(s) => spec_delay_in(s, 0, bounds.wake_ms),
        None => bounds.wake_ms,
    }
}

/// SY-5. Whether an account in `state` is started again when its timer
/// ends: it is syncing, offline or stopped on an error. A starting account
/// is being started by its actor, a Tor account waiting for its bridge must
/// not reach the network (D6), and every other state does not sync.
pub closed spec fn spec_restart_due(state: AccountState) -> bool {
    state is Syncing || state is Offline || state is Error
}

/// SY-3. Whether a state of the room list resets the count of failures:
/// `Running`, which matrix-sdk-ui 0.20.0 stores only after a response that
/// follows one already taken in since the sync started (after `SettingUp`
/// or `Recovering`). A loop that fails right after its first response
/// keeps its count.
pub closed spec fn spec_resets(list: ListState) -> bool {
    list is Running
}

/// SY-6. Whether a state of the room list shows that a sync response
/// arrived: `SettingUp`, `Recovering` and `Running` are stored only after a
/// successful response.
pub closed spec fn spec_responded(list: ListState) -> bool {
    list is SettingUp || list is Recovering || list is Running
}

/// The bounds of the restart delays, in milliseconds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RestartBounds {
    /// The top of the first failure's window.
    pub first_ms: u32,
    /// The highest top of a window.
    pub cap_ms: u32,
    /// The top of a wake's window, whose bottom is none.
    pub wake_ms: u32,
}

/// What one account remembers between its restarts: the failures counted
/// since its room list last reported `Running`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Restarts {
    failures: u32,
}

/// What the actor does with its one pending restart timer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestartPlan {
    /// Leave the timer as it is, pending or not.
    Keep,
    /// Replace the timer by one that ends after `ms` milliseconds.
    After {
        /// The delay, in milliseconds.
        ms: u32,
    },
}

impl Restarts {
    /// SY-3. The failures counted since the room list last reported `Running`.
    pub closed spec fn spec_failures(self) -> u32 {
        self.failures
    }

    /// What an account's actor starts with: no failure counted.
    ///
    /// SY-3: the count is 0. SY-9: no precondition, never panics.
    pub fn new() -> (restarts: Restarts)
        ensures
            restarts.spec_failures() == 0,
    {
        Restarts { failures: 0 }
    }

    /// The failures counted since the room list last reported `Running`, for
    /// the shell's tests and logs.
    ///
    /// SY-3: the count [`after_report`] and [`after_response`] keep. SY-9: no
    /// precondition, never panics.
    pub fn failures(self) -> (n: u32)
        ensures
            n == self.spec_failures(),
    {
        self.failures
    }
}

/// Decides what a report of the account's sync service does to its restart
/// timer, from the failures counted before it, a seed the shell drew from
/// the operating system for this delay (`None` when it gave none) and the
/// bounds ([`RESTART_BOUNDS`]).
///
/// - SY-1: the answer is [`RestartPlan::After`] exactly when the report is
///   `Error` or `Offline`; `Idle`, `Running` and `Terminated` answer
///   [`RestartPlan::Keep`] and leave the count as it was.
/// - SY-2: the delay of a failure that follows `n` counted ones lies in the
///   window from `hi / 2` to `hi`, where `hi` is `first_ms * 2^n`, at most
///   `cap_ms` and at least 2 (SY-10). With a seed it is
///   `delay_in(seed, hi / 2, hi)`, the window's bottom plus the seed modulo
///   its width (TM-9); without one it is `hi`. There is no count at which a
///   failure answers `Keep`: an account never stops trying (Q364).
/// - SY-3: a failure raises the count by one, and the count stays at
///   `u32::MAX` once there.
/// - SY-10: the window's top is never less than 2 ms, so a failure's delay
///   is at least 1 ms whatever the bounds.
/// - SY-9: no precondition, never panics, never overflows, for any count
///   and any bounds.
pub fn after_report(
    restarts: Restarts,
    report: SyncReport,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> (r: (Restarts, RestartPlan))
    ensures
        r.1 is After <==> spec_failed(report),
        // SY-1. A failure arms a restart, and nothing else does.
        spec_failed(report) <==> report == SyncReport::Error || report == SyncReport::Offline,
        // SY-1, SY-3. Every other report changes nothing.
        !spec_failed(report) ==> r.0 == restarts && r.1 == RestartPlan::Keep,
        // SY-2. The delay of a failure.
        spec_failed(report) ==> r.1 == (RestartPlan::After {
            ms: spec_failure_delay(restarts.spec_failures() as nat, seed, bounds),
        }),
        // SY-2, told by its window: within it, the seed picking the place by
        // TM-9's formula, and the top without a seed.
        spec_failed(report) ==> ({
            let lo = spec_bottom(restarts.spec_failures() as nat, bounds);
            let hi = spec_top(restarts.spec_failures() as nat, bounds);
            &&& seed is Some ==> lo <= r.1->ms <= hi && r.1->ms - lo == seed->0 as int % (hi - lo
                + 1)
            &&& seed is None ==> r.1->ms == hi
        }),
        // SY-10. A failure never restarts at once, whatever the bounds.
        spec_failed(report) ==> r.1->ms >= 1,
        // SY-3. The count of a failure.
        spec_failed(report) ==> r.0.spec_failures() == spec_counted(restarts.spec_failures()),
        spec_failed(report) && restarts.spec_failures() < u32::MAX ==> r.0.spec_failures()
            == restarts.spec_failures() + 1,
        spec_failed(report) && restarts.spec_failures() == u32::MAX ==> r.0.spec_failures()
            == u32::MAX,
{
    match report {
        SyncReport::Error | SyncReport::Offline => {
            let ms = failure_delay(restarts.failures, seed, bounds);
            proof {
                let lo = spec_bottom(restarts.failures as nat, bounds);
                let hi = spec_top(restarts.failures as nat, bounds);
                if let Some(s) = seed {
                    crate::timing::lemma_tm1_delay_is_within_its_bounds(s, lo, hi);
                    crate::timing::lemma_tm9_delay_is_the_seed_modulo_the_span(s, lo, hi);
                }
            }
            (Restarts { failures: restarts.failures.saturating_add(1) }, RestartPlan::After { ms })
        },
        SyncReport::Idle | SyncReport::Running | SyncReport::Terminated => (
            restarts,
            RestartPlan::Keep,
        ),
    }
}

/// Decides the count after the account's room list reported `list`. The
/// shell asks for every state the list reports.
///
/// SY-3: the count is 0 exactly when `list` is `Running`, which the list
/// stores only after its second response since the sync started, and is
/// as it was for every other state. So a sync that fails right after its
/// first response keeps the count, and its window grows (changed
/// 2026-12-18 after the audit). The timer is the actor's to leave as it
/// is. SY-9: no precondition, never panics.
pub fn after_response(restarts: Restarts, list: ListState) -> (r: Restarts)
    ensures
        r.spec_failures() == (if spec_resets(list) {
            0
        } else {
            restarts.spec_failures()
        }),
        // SY-3, told by states.
        list == ListState::Running ==> r.spec_failures() == 0,
        list != ListState::Running ==> r == restarts,
{
    match list {
        ListState::Running => Restarts { failures: 0 },
        ListState::Init
        | ListState::SettingUp
        | ListState::Recovering
        | ListState::Error
        | ListState::Terminated => restarts,
    }
}

/// Decides what a wake does to the account's restart timer: a resume from
/// sleep or a change of network, with a seed the shell drew for this delay
/// (`None` when the operating system gave none) and the bounds.
///
/// - SY-4: the answer is always [`RestartPlan::After`], with the delay
///   `delay_in(seed, 0, wake_ms)` (TM-9), or `wake_ms` without a seed, and
///   the count is as it was. The restart that follows starts a service that
///   stopped, and does nothing to one that runs.
/// - SY-9: no precondition, never panics.
pub fn after_wake(restarts: Restarts, seed: Option<u64>, bounds: RestartBounds) -> (r: (
    Restarts,
    RestartPlan,
))
    ensures
        r.0 == restarts,
        r.1 == (RestartPlan::After { ms: spec_wake_delay(seed, bounds) }),
        // SY-4, told by its window.
        r.1 is After,
        seed is Some ==> r.1->ms <= bounds.wake_ms && r.1->ms == seed->0 as int % (bounds.wake_ms
            + 1),
        seed is None ==> r.1->ms == bounds.wake_ms,
{
    let ms = match seed {
        Some(s) => delay_in(s, 0, bounds.wake_ms),
        None => bounds.wake_ms,
    };
    (restarts, RestartPlan::After { ms })
}

/// Decides whether an account is started again when its restart timer
/// ends, from its state at that moment.
///
/// - SY-5: `true` exactly for `Syncing`, `Offline` and `Error`. Never for
///   `Starting`, `WaitingForTor` (a Tor account waiting for its bridge, D6),
///   `Locked`, `Paused`, `Unsupported`, the two signed-out states or
///   `Stopped`, so a restart never starts an account that does not sync or
///   send (AS-2). `Syncing` is there because a response handled before an
///   `Error` it followed can show `Syncing` while the service is stopped;
///   starting a service that runs does nothing.
/// - SY-9: no precondition, never panics.
pub fn restart_due(state: AccountState) -> (due: bool)
    ensures
        due == spec_restart_due(state),
        due <==> state == AccountState::Syncing || state == AccountState::Offline || state
            == AccountState::Error,
        // SY-5, told by the gate's phases (GT-13, AS-7).
        due <==> spec_sync_phase(state) is Syncing || spec_sync_phase(state) is Offline
            || spec_sync_phase(state) is Error,
        // SY-5. A restart never starts an account that does not sync or send.
        due ==> spec_syncs_or_sends(state),
{
    proof {
        crate::account_state::lemma_as2_never_syncs_or_sends(state, false);
        crate::account_state::lemma_as7_phase(state);
    }
    matches!(state, AccountState::Syncing | AccountState::Offline | AccountState::Error)
}

/// Decides whether a state of the account's room list shows that a sync
/// response arrived.
///
/// - SY-6: `true` exactly for `SettingUp`, `Recovering` and `Running`,
///   which matrix-sdk-ui 0.20.0 stores only after a successful response;
///   `false` for `Init`, `Error` and `Terminated`. The same three states
///   follow a completed sync for the notification path (NT-10).
/// - SY-9: no precondition, never panics.
pub fn responded(list: ListState) -> (r: bool)
    ensures
        r == spec_responded(list),
        r <==> list == ListState::SettingUp || list == ListState::Recovering || list
            == ListState::Running,
        !r <==> list == ListState::Init || list == ListState::Error || list
            == ListState::Terminated,
{
    matches!(list, ListState::SettingUp | ListState::Recovering | ListState::Running)
}

/// SY-2. The top of a failure's window before the floor (`spec_doubled`):
/// the first top or the cap, doubled once a failure until it is none or the
/// cap, where it stays. So the loop runs at most 32 times whatever the
/// count.
fn doubled(failures: u32, bounds: RestartBounds) -> (d: u32)
    ensures
        d == spec_doubled(failures as nat, bounds),
{
    proof {
        lemma_sy2_the_window_doubles_up_to_the_cap(0, bounds);
    }
    let cap = bounds.cap_ms;
    let mut d = if bounds.first_ms <= cap {
        bounds.first_ms
    } else {
        cap
    };
    let mut i: u32 = 0;
    while i < failures && 0 < d && d < cap
        invariant
            i <= failures,
            cap == bounds.cap_ms,
            d == spec_doubled(i as nat, bounds),
        decreases failures - i,
    {
        proof {
            lemma_sy2_the_window_doubles_up_to_the_cap(i as nat, bounds);
        }
        d =
        if d <= cap / 2 {
            2 * d
        } else {
            cap
        };
        i += 1;
    }
    proof {
        lemma_doubled_at_most_the_cap(i as nat, bounds);
        if i < failures {
            lemma_doubled_stays(i as nat, failures as nat, bounds);
        }
    }
    d
}

/// SY-2, SY-10. The delay before the restart a failure arms
/// (`spec_failure_delay`). A failed send asks it too, for the delay before
/// the account's send queue is switched on again (SQ-2, D320).
pub(crate) fn failure_delay(failures: u32, seed: Option<u64>, bounds: RestartBounds) -> (ms: u32)
    ensures
        ms == spec_failure_delay(failures as nat, seed, bounds),
{
    let d = doubled(failures, bounds);
    let top = if d < RESTART_TOP_FLOOR_MS {
        RESTART_TOP_FLOOR_MS
    } else {
        d
    };
    let bottom = top / 2;
    match seed {
        Some(s) => delay_in(s, bottom, top),
        None => top,
    }
}

/// SY-2. The top before the floor is never above the cap.
proof fn lemma_doubled_at_most_the_cap(failures: nat, bounds: RestartBounds)
    ensures
        spec_doubled(failures, bounds) <= bounds.cap_ms,
{
}

/// SY-2. Once the top before the floor is none or the cap, it stays there.
proof fn lemma_doubled_stays(i: nat, j: nat, bounds: RestartBounds)
    requires
        i <= j,
        spec_doubled(i, bounds) == 0 || spec_doubled(i, bounds) == bounds.cap_ms,
    ensures
        spec_doubled(j, bounds) == spec_doubled(i, bounds),
    decreases j - i,
{
    if i < j {
        lemma_doubled_stays(i, (j - 1) as nat, bounds);
        lemma_sy2_the_window_doubles_up_to_the_cap((j - 1) as nat, bounds);
    }
}

/// SY-2, SY-10. The window doubles up to the cap: before the floor, the
/// first top is `first_ms` or `cap_ms`, whichever is less, and each next
/// top is twice the one before or `cap_ms`, whichever is less; the top is
/// that or 2, whichever is more; and each bottom is half its top.
pub proof fn lemma_sy2_the_window_doubles_up_to_the_cap(failures: nat, bounds: RestartBounds)
    ensures
        spec_doubled(0, bounds) == (if bounds.first_ms <= bounds.cap_ms {
            bounds.first_ms
        } else {
            bounds.cap_ms
        }),
        spec_doubled((failures + 1) as nat, bounds) as int == (if 2 * spec_doubled(
            failures,
            bounds,
        ) as int <= bounds.cap_ms as int {
            2 * spec_doubled(failures, bounds) as int
        } else {
            bounds.cap_ms as int
        }),
        spec_top(failures, bounds) == (if spec_doubled(failures, bounds) >= 2 {
            spec_doubled(failures, bounds)
        } else {
            2
        }),
        spec_bottom(failures, bounds) == spec_top(failures, bounds) / 2,
        spec_bottom(failures, bounds) <= spec_top(failures, bounds),
        bounds.cap_ms >= 2 ==> spec_top(failures, bounds) <= bounds.cap_ms,
{
    let f = bounds.first_ms as nat;
    let p = pow2(failures);
    let q = pow2((failures + 1) as nat);
    vstd::arithmetic::power2::lemma2_to64();
    vstd::arithmetic::power2::lemma_pow2_unfold((failures + 1) as nat);
    assert(f * pow2(0) == f) by (nonlinear_arith)
        requires
            pow2(0) == 1,
    ;
    assert(f * q == 2 * (f * p)) by (nonlinear_arith)
        requires
            q == 2 * p,
    ;
}

/// SY-2. The window never shrinks as failures are counted.
pub proof fn lemma_sy2_the_window_never_shrinks(n: nat, m: nat, bounds: RestartBounds)
    requires
        n <= m,
    ensures
        spec_top(n, bounds) <= spec_top(m, bounds),
        spec_bottom(n, bounds) <= spec_bottom(m, bounds),
{
    let f = bounds.first_ms as nat;
    let pn = pow2(n);
    let pm = pow2(m);
    if n < m {
        vstd::arithmetic::power2::lemma_pow2_strictly_increases(n, m);
    }
    assert(f * pn <= f * pm) by (nonlinear_arith)
        requires
            pn <= pm,
            f >= 0,
    ;
}

/// SY-2. The window reaches the cap: from the 32nd counted failure on, the
/// top is `cap_ms` (or the floor of 2 for a cap below it) for any
/// `first_ms` above none, since `2^32` is more than any `u32`. So the count
/// held at `u32::MAX` loses nothing.
pub proof fn lemma_sy2_the_window_reaches_the_cap(failures: nat, bounds: RestartBounds)
    requires
        bounds.first_ms > 0,
        failures >= 32,
    ensures
        spec_top(failures, bounds) == (if bounds.cap_ms >= 2 {
            bounds.cap_ms
        } else {
            2
        }),
{
    let f = bounds.first_ms as nat;
    let p = pow2(failures);
    vstd::arithmetic::power2::lemma2_to64();
    if failures > 32 {
        vstd::arithmetic::power2::lemma_pow2_strictly_increases(32, failures);
    }
    assert(f * p >= p) by (nonlinear_arith)
        requires
            f >= 1,
            p >= 0,
    ;
}

/// SY-2. Every delay of a window is some seed's: the seed `delay - bottom`
/// gets `delay`. So a rule that always answered the bottom or the top would
/// not do.
pub proof fn lemma_sy2_every_delay_of_the_window_is_some_seeds(
    failures: nat,
    bounds: RestartBounds,
    delay: u32,
)
    requires
        spec_bottom(failures, bounds) <= delay <= spec_top(failures, bounds),
    ensures
        spec_failure_delay(failures, Some((delay - spec_bottom(failures, bounds)) as u64), bounds)
            == delay,
{
    crate::timing::lemma_tm9_every_delay_within_the_bounds_is_reached(
        spec_bottom(failures, bounds),
        spec_top(failures, bounds),
        delay,
    );
}

/// SY-2. A seed's place in the window, for a module that cannot unfold the
/// rule (`send_queue`, SQ-2): the bottom plus the seed modulo the window's
/// width, so the delay lies within the window.
pub proof fn lemma_sy2_a_seeds_place_in_the_window(failures: nat, seed: u64, bounds: RestartBounds)
    ensures
        spec_bottom(failures, bounds) <= spec_failure_delay(failures, Some(seed), bounds)
            <= spec_top(failures, bounds),
        spec_failure_delay(failures, Some(seed), bounds) - spec_bottom(failures, bounds)
            == seed as int % (spec_top(failures, bounds) - spec_bottom(failures, bounds) + 1),
{
    let lo = spec_bottom(failures, bounds);
    let hi = spec_top(failures, bounds);
    crate::timing::lemma_tm1_delay_is_within_its_bounds(seed, lo, hi);
    crate::timing::lemma_tm9_delay_is_the_seed_modulo_the_span(seed, lo, hi);
}

/// SY-2, SY-4. Without a seed a restart is never sooner than with one.
pub proof fn lemma_sy2_without_a_seed_never_sooner(failures: nat, seed: u64, bounds: RestartBounds)
    ensures
        spec_bottom(failures, bounds) <= spec_failure_delay(failures, Some(seed), bounds)
            <= spec_failure_delay(failures, None, bounds),
        spec_failure_delay(failures, None, bounds) == spec_top(failures, bounds),
        spec_wake_delay(Some(seed), bounds) <= spec_wake_delay(None, bounds),
        spec_wake_delay(None, bounds) == bounds.wake_ms,
{
    crate::timing::lemma_tm1_delay_is_within_its_bounds(
        seed,
        spec_bottom(failures, bounds),
        spec_top(failures, bounds),
    );
    crate::timing::lemma_tm1_delay_is_within_its_bounds(seed, 0, bounds.wake_ms);
}

/// SY-4. Every wake delay from none to `wake_ms` is some seed's.
pub proof fn lemma_sy4_every_wake_delay_is_some_seeds(bounds: RestartBounds, delay: u32)
    requires
        delay <= bounds.wake_ms,
    ensures
        spec_wake_delay(Some(delay as u64), bounds) == delay,
{
    crate::timing::lemma_tm9_every_delay_within_the_bounds_is_reached(0, bounds.wake_ms, delay);
}

/// SY-7. D107's windows, in values: 1 to 2 s for the first failure, 2 to 4,
/// 4 to 8, 8 to 16, 16 to 32, and 30 to 60 s from the sixth on.
pub proof fn lemma_sy7_the_windows_of_d106()
    ensures
        spec_bottom(0, RESTART_BOUNDS) == 1_000 && spec_top(0, RESTART_BOUNDS) == 2_000,
        spec_bottom(1, RESTART_BOUNDS) == 2_000 && spec_top(1, RESTART_BOUNDS) == 4_000,
        spec_bottom(2, RESTART_BOUNDS) == 4_000 && spec_top(2, RESTART_BOUNDS) == 8_000,
        spec_bottom(3, RESTART_BOUNDS) == 8_000 && spec_top(3, RESTART_BOUNDS) == 16_000,
        spec_bottom(4, RESTART_BOUNDS) == 16_000 && spec_top(4, RESTART_BOUNDS) == 32_000,
        forall|n: nat|
            n >= 5 ==> spec_bottom(n, RESTART_BOUNDS) == 30_000 && #[trigger] spec_top(
                n,
                RESTART_BOUNDS,
            ) == 60_000,
{
    vstd::arithmetic::power2::lemma2_to64();
    assert forall|n: nat| n >= 5 implies spec_bottom(n, RESTART_BOUNDS) == 30_000
        && #[trigger] spec_top(n, RESTART_BOUNDS) == 60_000 by {
        if n > 5 {
            vstd::arithmetic::power2::lemma_pow2_strictly_increases(5, n);
        }
    }
}

/// SY-7. With D107's bounds a failure's restart is never at once and never
/// later than a minute, and a wake's within five seconds.
pub proof fn lemma_sy7_a_restart_of_d106_is_never_at_once(failures: nat, seed: Option<u64>)
    ensures
        1_000 <= spec_failure_delay(failures, seed, RESTART_BOUNDS) <= 60_000,
        spec_wake_delay(seed, RESTART_BOUNDS) <= 5_000,
{
    lemma_sy7_the_windows_of_d106();
    lemma_sy2_the_window_never_shrinks(0, failures, RESTART_BOUNDS);
    lemma_sy2_the_window_doubles_up_to_the_cap(failures, RESTART_BOUNDS);
    if let Some(s) = seed {
        crate::timing::lemma_tm1_delay_is_within_its_bounds(
            s,
            spec_bottom(failures, RESTART_BOUNDS),
            spec_top(failures, RESTART_BOUNDS),
        );
        crate::timing::lemma_tm1_delay_is_within_its_bounds(s, 0, RESTART_BOUNDS.wake_ms);
    }
}

/// SY-10. Whatever the bounds, a failure's restart is never at once: its
/// delay is at least 1 ms, and at most `cap_ms` or 2, whichever is more.
/// Bounds of none give the window 1 to 2 ms.
pub proof fn lemma_sy10_a_failure_never_restarts_at_once(
    failures: nat,
    seed: Option<u64>,
    bounds: RestartBounds,
)
    ensures
        1 <= spec_failure_delay(failures, seed, bounds),
        spec_failure_delay(failures, seed, bounds) <= (if bounds.cap_ms >= 2 {
            bounds.cap_ms
        } else {
            2
        }),
        spec_bottom(failures, RestartBounds { first_ms: 0, cap_ms: 0, wake_ms: 0 }) == 1,
        spec_top(failures, RestartBounds { first_ms: 0, cap_ms: 0, wake_ms: 0 }) == 2,
{
    lemma_doubled_at_most_the_cap(failures, bounds);
    lemma_doubled_at_most_the_cap(failures, RestartBounds { first_ms: 0, cap_ms: 0, wake_ms: 0 });
    if let Some(s) = seed {
        crate::timing::lemma_tm1_delay_is_within_its_bounds(
            s,
            spec_bottom(failures, bounds),
            spec_top(failures, bounds),
        );
    }
}

/// SY-3. Only `Running` resets the count: of the room list's states, the
/// first response after a start (`SettingUp` or `Recovering`) does not, nor
/// do `Init`, `Error` and `Terminated`. Every state that resets also shows
/// a response (SY-6), and not the reverse.
pub proof fn lemma_sy3_only_running_resets_the_count(list: ListState)
    ensures
        spec_resets(list) <==> list == ListState::Running,
        spec_resets(list) ==> spec_responded(list),
        spec_responded(ListState::Recovering) && !spec_resets(ListState::Recovering),
        spec_responded(ListState::SettingUp) && !spec_resets(ListState::SettingUp),
{
}

/// SY-8. Accounts come back apart: of two accounts with the same count and
/// bounds, seeds fewer than the window's width apart give different delays.
/// Each delay is a function of the account's own count, its own seed and
/// the bounds, and of nothing another account holds.
pub proof fn lemma_sy8_near_seeds_come_back_apart(
    failures: nat,
    a: u64,
    b: u64,
    bounds: RestartBounds,
)
    requires
        a < b,
        b - a < spec_top(failures, bounds) - spec_bottom(failures, bounds) + 1,
    ensures
        spec_failure_delay(failures, Some(a), bounds) != spec_failure_delay(
            failures,
            Some(b),
            bounds,
        ),
{
    crate::timing::lemma_tm9_near_seeds_get_different_delays(
        a,
        b,
        spec_bottom(failures, bounds),
        spec_top(failures, bounds),
    );
}

} // verus!
