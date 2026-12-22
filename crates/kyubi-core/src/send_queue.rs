// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Kept sends: when an account's send queue is switched on again, so that
//! what it kept after a failure goes out (D320, bug B39).
//!
//! Component 99 of [verification.md](../../../docs/verification.md), "Kept
//! sends", properties SQ-1 to SQ-9. When a request fails with an error it
//! calls recoverable, matrix-sdk 0.20.1 switches the room's send queue off,
//! keeps the request and leaves the rest to its caller. The account's actor
//! keeps one [`Resends`], which starts as [`Resends::new`] says, and one
//! timer of its own, apart from the sync restart's, and asks:
//!
//! - [`after_send_report`] for each update of the client's one stream
//!   `SendQueue::subscribe`, converted to a [`SendReport`], and with
//!   [`SendReport::Missed`] when the stream skipped some. An answer
//!   [`ResendPlan::After`] replaces the pending timer; [`ResendPlan::Keep`]
//!   leaves it.
//! - [`switches_on`] with the account's state before and after each step
//!   that may lead into `Syncing`, both read under the lock the step is
//!   taken under.
//! - [`switch_due`] with the account's state at the moment the timer ends.
//!
//! When either of the last two answers `true`, the actor calls
//! `SendQueue::set_enabled(true)` on the account's own `Client`, which
//! switches every room's queue on and wakes the rooms the store holds
//! unsent requests of. It builds nothing and changes no route (D6).
//!
//! Each delay comes from the window of the sync restarts (SY-2, SY-10) and a
//! seed drawn from the operating system for that delay alone, so accounts
//! that lose one network together do not send again together (D11).
use crate::account_state::AccountState;
use crate::sync_restart::RestartBounds;
#[cfg(verus_only)]
use crate::sync_restart::{RESTART_BOUNDS, spec_bottom, spec_failure_delay, spec_top};
use vstd::prelude::*;

verus! {

/// SQ-1. Whether a report arms the timer: a request failed and was kept to
/// be sent again, or reports were missed, which may hide such a failure.
pub closed spec fn spec_arms(report: SendReport) -> bool {
    match report {
        SendReport::Failed { recoverable } => recoverable,
        SendReport::Missed => true,
        SendReport::Sent | SendReport::Other => false,
    }
}

/// SQ-3. The count after a report: one more after one that arms the timer,
/// held at `u32::MAX`; none after a request that was sent; and as it was
/// otherwise.
pub closed spec fn spec_count_after(failures: u32, report: SendReport) -> u32 {
    if spec_arms(report) {
        if failures == u32::MAX {
            failures
        } else {
            (failures + 1) as u32
        }
    } else if report is Sent {
        0
    } else {
        failures
    }
}

/// SQ-1, SQ-2. The plan for a report: after one that arms the timer, the
/// delay of a sync that failed as often (SY-2), from the count before the
/// report; nothing for any other.
pub closed spec fn spec_plan_after(
    failures: u32,
    report: SendReport,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> ResendPlan {
    if spec_arms(report) {
        ResendPlan::After { ms: spec_failure_delay(failures as nat, seed, bounds) }
    } else {
        ResendPlan::Keep
    }
}

/// SQ-4. Whether a step of the account's state switches its send queue on:
/// the step leads into `Syncing` from any other state. Open, so that
/// `account_state` can say which of its steps do.
pub open spec fn spec_switches_on(before: AccountState, after: AccountState) -> bool {
    after is Syncing && !(before is Syncing)
}

/// SQ-5. Whether the send queue is switched on when the timer ends: the
/// account syncs at that moment.
pub closed spec fn spec_switch_due(state: AccountState) -> bool {
    state is Syncing
}

/// What the account's send queue reported: matrix-sdk 0.20.1's
/// `RoomSendQueueUpdate`, as `SendQueue::subscribe` hands it over for every
/// room, without the room, the request and the error.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SendReport {
    /// `SentEvent`: the homeserver took a request.
    Sent,
    /// `SendError`: a request failed.
    Failed {
        /// The update's `is_recoverable`. When it is set, the room's queue
        /// was switched off and keeps the request.
        recoverable: bool,
    },
    /// The stream skipped updates (`RecvError::Lagged`), however many.
    Missed,
    /// Every other update: `NewLocalEvent`, `CancelledLocalEvent`,
    /// `ReplacedLocalEvent`, `RetryEvent` and `MediaUpload`.
    Other,
}

/// What one account remembers of its failed sends: the failures counted
/// since a request was last sent.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Resends {
    failures: u32,
}

/// What the actor does with the one pending timer of its send queue.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResendPlan {
    /// Leave the timer as it is, pending or not.
    Keep,
    /// Replace the timer by one that ends after `ms` milliseconds.
    After {
        /// The delay, in milliseconds.
        ms: u32,
    },
}

/// SQ-6. An account and its send queue, as the specification follows them.
pub ghost struct KeptModel {
    /// The account's state.
    pub state: AccountState,
    /// Whether a room's queue may be switched off, or the store may hold
    /// unsent requests of a room whose queue nobody opened yet.
    pub kept: bool,
    /// Whether a request failed whose report the actor has not heard.
    pub unheard: bool,
    /// Whether the timer is pending.
    pub timer: bool,
}

/// SQ-6. What happens to them.
pub ghost enum KeptEvent {
    /// A request fails with a recoverable error: its room's queue is
    /// switched off, and a report of it is on its way.
    Fails,
    /// The actor hears a report.
    Hears(SendReport),
    /// The account's state steps to this one.
    Steps(AccountState),
    /// The pending timer ends.
    TimerEnds,
}

/// SQ-6. One event, carried out as the actor does it. What reaches the actor
/// of a failure is its report, or that reports were missed; a request that
/// was sent, or any other report, says nothing of one.
pub open spec fn spec_kept_step(model: KeptModel, event: KeptEvent) -> KeptModel {
    match event {
        KeptEvent::Fails => KeptModel { kept: true, unheard: true, ..model },
        KeptEvent::Hears(report) => KeptModel {
            unheard: model.unheard && report != (SendReport::Failed { recoverable: true }) && report
                != SendReport::Missed,
            timer: model.timer || spec_arms(report),
            ..model
        },
        KeptEvent::Steps(next) => KeptModel {
            state: next,
            kept: model.kept && !spec_switches_on(model.state, next),
            ..model
        },
        KeptEvent::TimerEnds => KeptModel {
            kept: model.kept && !(model.timer && spec_switch_due(model.state)),
            timer: false,
            ..model
        },
    }
}

/// SQ-6. A run of events from `start`.
pub open spec fn spec_kept_run(start: KeptModel, events: Seq<KeptEvent>) -> KeptModel
    decreases events.len(),
{
    if events.len() == 0 {
        start
    } else {
        spec_kept_step(spec_kept_run(start, events.drop_last()), events.last())
    }
}

/// SQ-6. Whether nothing kept is forgotten: while something is kept, either
/// a report of it is still to come, or the timer is pending, or the account
/// is not `Syncing`, so that its next step into `Syncing` is still to come.
pub open spec fn spec_covered(model: KeptModel) -> bool {
    model.kept ==> model.unheard || model.timer || !(model.state is Syncing)
}

impl Resends {
    /// SQ-3. The failures counted since a request was last sent.
    pub closed spec fn spec_failures(self) -> u32 {
        self.failures
    }

    /// What an account's actor starts with: no failure counted.
    ///
    /// SQ-3: the count is 0. SQ-9: no precondition, never panics.
    pub fn new() -> (resends: Resends)
        ensures
            resends.spec_failures() == 0,
    {
        Resends { failures: 0 }
    }

    /// The failures counted since a request was last sent, for the shell's
    /// tests and logs.
    ///
    /// SQ-3: the count [`after_send_report`] keeps. SQ-9: no precondition,
    /// never panics.
    pub fn failures(self) -> (n: u32)
        ensures
            n == self.spec_failures(),
    {
        self.failures
    }
}

/// Decides what a report of the account's send queue does to its timer and
/// its count, from the failures counted before it, a seed the shell drew
/// from the operating system for this delay (`None` when it gave none) and
/// the bounds (`sync_restart::RESTART_BOUNDS`, whose `wake_ms` is not read).
///
/// - SQ-1: the answer is [`ResendPlan::After`] exactly for a recoverable
///   failure and for missed reports. A failure that is not recoverable, a
///   request that was sent and every other report answer
///   [`ResendPlan::Keep`], which leaves a pending timer pending.
/// - SQ-2: the delay is the one of a sync restart after as many counted
///   failures (SY-2, SY-10): in the window from `hi / 2` to `hi`, where `hi`
///   is `first_ms * 2^n`, at most `cap_ms` and at least 2, with `n` the
///   count before this report. With a seed it is the window's bottom plus
///   the seed modulo its width; without one it is `hi`. No count makes a
///   recoverable failure answer `Keep`: an account never stops trying.
/// - SQ-3: a report that arms the timer raises the count by one, held at
///   `u32::MAX`; a request that was sent sets it to 0; every other report
///   leaves it.
/// - SQ-9: no precondition, never panics, never overflows, for any count
///   and any bounds.
pub fn after_send_report(
    resends: Resends,
    report: SendReport,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> (r: (Resends, ResendPlan))
    ensures
        r.0.spec_failures() == spec_count_after(resends.spec_failures(), report),
        r.1 == spec_plan_after(resends.spec_failures(), report, seed, bounds),
        // SQ-1, told by reports. What arms the timer, and nothing else does.
        r.1 is After <==> report == (SendReport::Failed { recoverable: true }) || report
            == SendReport::Missed,
        // SQ-1, SQ-3. What changes nothing.
        report == (SendReport::Failed { recoverable: false }) || report == SendReport::Other ==> r.0
            == resends && r.1 == ResendPlan::Keep,
        // SQ-1, SQ-3. A request that was sent: no failure counted, and a
        // pending timer stays, for what another room keeps.
        report == SendReport::Sent ==> r.0.spec_failures() == 0 && r.1 == ResendPlan::Keep,
        // SQ-2, told by its window: the window of as many failures as were
        // counted before, the seed picking the place, and the top without one.
        r.1 is After ==> ({
            let lo = spec_bottom(resends.spec_failures() as nat, bounds);
            let hi = spec_top(resends.spec_failures() as nat, bounds);
            &&& seed is Some ==> lo <= r.1->ms <= hi && r.1->ms - lo == seed->0 as int % (hi - lo
                + 1)
            &&& seed is None ==> r.1->ms == hi
        }),
        // SQ-2. Never at once, whatever the bounds.
        r.1 is After ==> r.1->ms >= 1,
        // SQ-3. The count of a report that arms the timer.
        r.1 is After && resends.spec_failures() < u32::MAX ==> r.0.spec_failures()
            == resends.spec_failures() + 1,
        r.1 is After && resends.spec_failures() == u32::MAX ==> r.0.spec_failures() == u32::MAX,
{
    let _ = (report, seed, bounds);
    (resends, ResendPlan::Keep)
}

/// Decides whether a step of the account's state from `before` to `after`
/// switches its send queue on.
///
/// - SQ-4: `true` exactly when `after` is `Syncing` and `before` is any
///   other state: the first step into `Syncing` of a run, which also sends
///   what an earlier run left in the store, and each return from `Offline`
///   or `Error`. A step that stays in `Syncing`, or leaves it, switches
///   nothing on. So a signed-out, paused, stopped, locked or unsupported
///   account, and a Tor account waiting for its bridge (D6), sends nothing
///   again.
/// - SQ-9: no precondition, never panics.
pub fn switches_on(before: AccountState, after: AccountState) -> (on: bool)
    ensures
        on == spec_switches_on(before, after),
        // SQ-4, told by states.
        after == AccountState::Syncing ==> (on <==> before == AccountState::Locked || before
            == AccountState::Starting || before == AccountState::WaitingForTor || before
            == AccountState::Offline || before == AccountState::Error || before
            == AccountState::Paused || before == AccountState::Unsupported || before
            == AccountState::SoftLoggedOut || before == AccountState::SignedOut || before
            == AccountState::Stopped),
        after != AccountState::Syncing ==> !on,
        before == after ==> !on,
{
    let _ = (before, after);
    false
}

/// Decides whether the account's send queue is switched on when its timer
/// ends, from the account's state at that moment.
///
/// - SQ-5: `true` exactly for `Syncing`. An account that is starting,
///   offline or stopped on an error sends nothing: its next step into
///   `Syncing` switches the queue on (SQ-4). Nor does one that waits for
///   its Tor bridge (D6), is locked, paused, unsupported, signed out or
///   stopped.
/// - SQ-9: no precondition, never panics.
pub fn switch_due(state: AccountState) -> (due: bool)
    ensures
        due == spec_switch_due(state),
        // SQ-5, told by states.
        due <==> state == AccountState::Syncing,
        // SQ-4, SQ-5. What is not due now is due at the step into `Syncing`
        // that comes next.
        !due <==> spec_switches_on(state, AccountState::Syncing),
{
    let _ = state;
    false
}

/// SQ-1, SQ-3, SQ-7. A run of reports with D107's bounds, in values. The
/// first failure waits 1 to 2 s and is counted, the next one 2 to 4 s, and
/// from the sixth on 30 to 60 s; missed reports count as a failure; one that
/// is not recoverable changes nothing; and after a request that was sent the
/// next failure waits 1 to 2 s again.
pub proof fn lemma_sq7_reports_in_values()
    ensures
        spec_plan_after(0, SendReport::Failed { recoverable: true }, None, RESTART_BOUNDS) == (
        ResendPlan::After { ms: 2_000 }),
        spec_plan_after(0, SendReport::Failed { recoverable: true }, Some(0), RESTART_BOUNDS) == (
        ResendPlan::After { ms: 1_000 }),
        spec_plan_after(0, SendReport::Failed { recoverable: true }, Some(500), RESTART_BOUNDS) == (
        ResendPlan::After { ms: 1_500 }),
        spec_count_after(0, SendReport::Failed { recoverable: true }) == 1,
        spec_plan_after(1, SendReport::Failed { recoverable: true }, None, RESTART_BOUNDS) == (
        ResendPlan::After { ms: 4_000 }),
        spec_count_after(1, SendReport::Missed) == 2,
        spec_plan_after(2, SendReport::Missed, None, RESTART_BOUNDS) == (ResendPlan::After {
            ms: 8_000,
        }),
        spec_plan_after(5, SendReport::Failed { recoverable: true }, None, RESTART_BOUNDS) == (
        ResendPlan::After { ms: 60_000 }),
        spec_plan_after(5, SendReport::Failed { recoverable: true }, Some(0), RESTART_BOUNDS) == (
        ResendPlan::After { ms: 30_000 }),
        spec_plan_after(5, SendReport::Failed { recoverable: false }, None, RESTART_BOUNDS)
            == ResendPlan::Keep,
        spec_count_after(5, SendReport::Failed { recoverable: false }) == 5,
        spec_count_after(5, SendReport::Other) == 5,
        spec_count_after(5, SendReport::Sent) == 0,
        spec_plan_after(
            spec_count_after(5, SendReport::Sent),
            SendReport::Failed { recoverable: true },
            None,
            RESTART_BOUNDS,
        ) == (ResendPlan::After { ms: 2_000 }),
        spec_count_after(u32::MAX, SendReport::Failed { recoverable: true }) == u32::MAX,
{
}

/// SQ-7. With D107's bounds the timer never ends at once and never later
/// than a minute after the report that armed it, for any count.
pub proof fn lemma_sq7_between_one_second_and_a_minute(
    failures: u32,
    report: SendReport,
    seed: Option<u64>,
)
    ensures
        spec_plan_after(failures, report, seed, RESTART_BOUNDS) matches ResendPlan::After { ms }
            ==> 1_000 <= ms <= 60_000,
{
}

/// SQ-6. Nothing kept is forgotten. Over any run of events from an account
/// that does not sync yet, whatever an earlier run left in its store: while
/// something is kept, a report of it is still to come, or the timer is
/// pending, or the account is not `Syncing`.
pub proof fn lemma_sq6_nothing_kept_is_forgotten(start: KeptModel, events: Seq<KeptEvent>)
    requires
        !(start.state is Syncing),
    ensures
        spec_covered(spec_kept_run(start, events)),
    decreases events.len(),
{
}

/// SQ-6. What is said to be coming does it. Once the reports are heard,
/// something kept goes out when the timer ends, for an account that is
/// `Syncing`, whose timer is then pending; and at the next step into
/// `Syncing` for any other, whether its timer ended in between or not.
pub proof fn lemma_sq6_what_is_kept_goes_out(model: KeptModel)
    requires
        spec_covered(model),
        model.kept,
        !model.unheard,
    ensures
        model.state is Syncing ==> model.timer && !spec_kept_step(model, KeptEvent::TimerEnds).kept,
        !(model.state is Syncing) ==> !spec_kept_step(
            model,
            KeptEvent::Steps(AccountState::Syncing),
        ).kept,
        !(model.state is Syncing) ==> !spec_kept_step(
            spec_kept_step(model, KeptEvent::TimerEnds),
            KeptEvent::Steps(AccountState::Syncing),
        ).kept,
{
}

/// SQ-6. Nothing goes out otherwise (D6): an event that switches the queue
/// on leaves the account `Syncing`, so not signed out, paused, stopped,
/// locked, unsupported, offline or waiting for its Tor bridge. A report
/// never switches it on by itself.
pub proof fn lemma_sq6_only_a_syncing_account_sends_again(model: KeptModel, event: KeptEvent)
    ensures
        model.kept && !spec_kept_step(model, event).kept ==> {
            &&& spec_kept_step(model, event).state == AccountState::Syncing
            &&& event is Steps || event is TimerEnds
        },
{
}

/// SQ-8. Accounts send again apart (D11): of two accounts with the same
/// count, seeds fewer than the window's width apart give different delays.
/// Each delay is a function of the account's own count, its own seed and
/// the bounds, and of nothing another account holds.
pub proof fn lemma_sq8_near_seeds_send_again_apart(
    failures: u32,
    a: u64,
    b: u64,
    bounds: RestartBounds,
)
    requires
        a < b,
        b - a < spec_top(failures as nat, bounds) - spec_bottom(failures as nat, bounds) + 1,
    ensures
        spec_plan_after(failures, SendReport::Failed { recoverable: true }, Some(a), bounds)
            != spec_plan_after(failures, SendReport::Failed { recoverable: true }, Some(b), bounds),
{
}

} // verus!
