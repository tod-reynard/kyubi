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
//!   [`SendReport::Missed`] when the stream skipped some; and with whether
//!   its timer is pending, read from the timer itself. An answer
//!   [`ResendPlan::After`], which only comes when none is, starts the timer;
//!   [`ResendPlan::Keep`] leaves it as it is.
//! - [`switches_on`] with the account's state before and after each step
//!   that may lead into `Syncing`, both read under the lock the step is
//!   taken under. An answer `true` asks for a switch and makes none.
//! - [`switch_due`] with the account's state at the moment a switch would be
//!   made: when the timer ends, and when a switch that a step asked for is
//!   carried out.
//!
//! When [`switch_due`] answers `true`, the actor calls
//! `SendQueue::set_enabled(true)` on the account's own `Client`, which
//! switches every room's queue on and wakes the rooms the store holds
//! unsent requests of. It builds nothing and changes no route (D6).
//!
//! Each delay comes from the window of the sync restarts (SY-2, SY-10) and a
//! seed drawn from the operating system for that delay alone, so accounts
//! that lose one network together do not send again together (D11).
use crate::account_state::AccountState;
#[cfg(verus_only)]
use crate::account_state::{lemma_as2_never_syncs_or_sends, spec_syncs_or_sends};
#[cfg(verus_only)]
use crate::sync_restart::{
    RESTART_BOUNDS, lemma_sy2_a_seeds_place_in_the_window, lemma_sy2_without_a_seed_never_sooner,
    lemma_sy7_a_restart_of_d106_is_never_at_once, lemma_sy7_the_windows_of_d106,
    lemma_sy10_a_failure_never_restarts_at_once, spec_bottom, spec_failure_delay, spec_top,
};
use crate::sync_restart::{RestartBounds, failure_delay};
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_mod_equivalence, lemma_small_mod};
use vstd::prelude::*;

verus! {

/// SQ-1. Whether a report arms the timer: none is pending, and a request
/// failed and was kept to be sent again, or reports were missed, which may
/// hide such a failure.
pub closed spec fn spec_arms(report: SendReport, pending: bool) -> bool {
    !pending && match report {
        SendReport::Failed { recoverable } => recoverable,
        SendReport::Missed => true,
        SendReport::Sent | SendReport::Other => false,
    }
}

/// SQ-3. The count after a report: one more after one that arms the timer,
/// held at `u32::MAX`; none after a request that was sent; and as it was
/// otherwise, so also after a failure heard while the timer is pending.
pub closed spec fn spec_count_after(failures: u32, report: SendReport, pending: bool) -> u32 {
    if spec_arms(report, pending) {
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
    pending: bool,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> ResendPlan {
    if spec_arms(report, pending) {
        ResendPlan::After { ms: spec_failure_delay(failures as nat, seed, bounds) }
    } else {
        ResendPlan::Keep
    }
}

/// SQ-4. Whether a step of the account's state asks for a switch of its send
/// queue: the step leads into `Syncing` from any other state. Open, so that
/// `account_state` can say which of its steps do.
pub open spec fn spec_switches_on(before: AccountState, after: AccountState) -> bool {
    after is Syncing && !(before is Syncing)
}

/// SQ-5. Whether the send queue is switched on when it comes to that, at
/// the end of the timer or after a step that asked: at that moment the
/// account syncs, or its sync stopped on an error with its token still
/// accepted.
pub closed spec fn spec_switch_due(state: AccountState) -> bool {
    state is Syncing || state is Error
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

/// What one account remembers of its failed sends: how many timers were
/// armed since a request was last sent. Failures heard while a timer is
/// pending count with the one that armed it. Whether a timer is pending is
/// not part of it: only the timer itself knows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Resends {
    failures: u32,
}

/// What the actor does with the one pending timer of its send queue.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResendPlan {
    /// Leave the timer as it is, pending or not.
    Keep,
    /// Start the timer, which is not pending, to end after `ms`
    /// milliseconds.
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
    /// The count of the account's [`Resends`].
    pub failures: u32,
    /// Whether a step asked for a switch that the actor has not come to yet.
    pub asked: bool,
}

/// SQ-6. What happens to them.
pub ghost enum KeptEvent {
    /// A request fails with a recoverable error: its room's queue is
    /// switched off, and a report of it is on its way.
    Fails,
    /// The actor hears a report, with the seed and the bounds it asks with.
    Hears {
        /// The report.
        report: SendReport,
        /// The seed drawn for its delay.
        seed: Option<u64>,
        /// The bounds of the delay.
        bounds: RestartBounds,
    },
    /// The account's state steps to this one.
    Steps(AccountState),
    /// The actor comes to the switch that a step asked for: it reads the
    /// account's state and makes the switch or drops it.
    SwitchComes,
    /// The pending timer ends: the actor reads the account's state and makes
    /// the switch or drops it.
    TimerEnds,
}

/// SQ-6. One event, carried out as the actor does it. What reaches the actor
/// of a failure is its report, or that reports were missed; a request that
/// was sent, or any other report, says nothing of one. The timer is pending
/// after a report if it was before or the plan starts it. A step alone sends
/// nothing: it asks.
pub open spec fn spec_kept_step(model: KeptModel, event: KeptEvent) -> KeptModel {
    match event {
        KeptEvent::Fails => KeptModel { kept: true, unheard: true, ..model },
        KeptEvent::Hears { report, seed, bounds } => KeptModel {
            unheard: model.unheard && report != (SendReport::Failed { recoverable: true }) && report
                != SendReport::Missed,
            timer: model.timer || spec_plan_after(
                model.failures,
                report,
                model.timer,
                seed,
                bounds,
            ) is After,
            failures: spec_count_after(model.failures, report, model.timer),
            ..model
        },
        KeptEvent::Steps(next) => KeptModel {
            state: next,
            asked: model.asked || spec_switches_on(model.state, next),
            ..model
        },
        KeptEvent::SwitchComes => KeptModel {
            kept: model.kept && !(model.asked && spec_switch_due(model.state)),
            asked: false,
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
/// a report of it is still to come, or the timer is pending, or the actor
/// has still to come to a switch that a step asked for, or the account is
/// not `Syncing`, so that its next step into `Syncing` is still to come.
pub open spec fn spec_covered(model: KeptModel) -> bool {
    model.kept ==> model.unheard || model.timer || model.asked || !(model.state is Syncing)
}

impl Resends {
    /// SQ-3. The timers armed since a request was last sent.
    pub closed spec fn spec_failures(self) -> u32 {
        self.failures
    }

    /// What an account's actor starts with: no timer armed yet.
    ///
    /// SQ-3: the count is 0. SQ-9: no precondition, never panics.
    pub fn new() -> (resends: Resends)
        ensures
            resends.spec_failures() == 0,
    {
        Resends { failures: 0 }
    }

    /// The timers armed since a request was last sent, for the shell's tests
    /// and logs.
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
/// its count, from the timers armed before it, whether the timer is
/// `pending` at that moment (read from the timer itself, never remembered
/// beside it), a seed the shell drew from the operating system for this
/// delay (`None` when it gave none) and the bounds
/// (`sync_restart::RESTART_BOUNDS`, whose `wake_ms` is not read).
///
/// - SQ-1: the answer is [`ResendPlan::After`] exactly for a recoverable
///   failure or missed reports with no timer pending. While one is pending
///   every report answers [`ResendPlan::Keep`], since its end tries every
///   room again. A failure that is not recoverable, a request that was sent
///   and every other report always do.
/// - SQ-2: the delay is the one of a sync restart after as many counted
///   failures (SY-2, SY-10): in the window from `hi / 2` to `hi`, where `hi`
///   is `first_ms * 2^n`, at most `cap_ms` and at least 2, with `n` the
///   count before this report. With a seed it is the window's bottom plus
///   the seed modulo its width; without one it is `hi`. No count makes a
///   recoverable failure answer `Keep`: an account never stops trying.
/// - SQ-3: the count rises by one, held at `u32::MAX`, exactly when the
///   answer is `After`; a request that was sent sets it to 0, also while a
///   timer is pending; every other report leaves it.
/// - SQ-9: no precondition, never panics, never overflows, for any count
///   and any bounds.
pub fn after_send_report(
    resends: Resends,
    report: SendReport,
    pending: bool,
    seed: Option<u64>,
    bounds: RestartBounds,
) -> (r: (Resends, ResendPlan))
    ensures
        r.0.spec_failures() == spec_count_after(resends.spec_failures(), report, pending),
        r.1 == spec_plan_after(resends.spec_failures(), report, pending, seed, bounds),
        // SQ-1, told by reports. What arms the timer, and nothing else does.
        r.1 is After <==> !pending && (report == (SendReport::Failed { recoverable: true })
            || report == SendReport::Missed),
        // SQ-3. A request that was sent: the count starts again, and a
        // pending timer stays, for what another room keeps.
        report == SendReport::Sent ==> r.0.spec_failures() == 0 && r.1 == ResendPlan::Keep,
        // SQ-1, SQ-3. Everything else that arms nothing changes nothing: a
        // failure or missed reports while a timer is pending, a failure that
        // is not recoverable, and every other report.
        report != SendReport::Sent && (pending || report == (SendReport::Failed {
            recoverable: false,
        }) || report == SendReport::Other) ==> r.0 == resends && r.1 == ResendPlan::Keep,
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
        // SQ-3. The count and the timer go together: one more for each timer
        // armed, held at the most a `u32` holds, and never more without one.
        r.1 is After && resends.spec_failures() < u32::MAX ==> r.0.spec_failures()
            == resends.spec_failures() + 1,
        r.1 is After && resends.spec_failures() == u32::MAX ==> r.0.spec_failures() == u32::MAX,
        r.0.spec_failures() > resends.spec_failures() ==> r.1 is After,
{
    let arms = !pending && match report {
        SendReport::Failed { recoverable } => recoverable,
        SendReport::Missed => true,
        SendReport::Sent | SendReport::Other => false,
    };
    if arms {
        let ms = failure_delay(resends.failures, seed, bounds);
        proof {
            let n = resends.failures as nat;
            lemma_sy10_a_failure_never_restarts_at_once(n, seed, bounds);
            lemma_sy2_without_a_seed_never_sooner(n, 0, bounds);
            if let Some(s) = seed {
                lemma_sy2_a_seeds_place_in_the_window(n, s, bounds);
            }
        }
        (Resends { failures: resends.failures.saturating_add(1) }, ResendPlan::After { ms })
    } else if matches!(report, SendReport::Sent) {
        (Resends::new(), ResendPlan::Keep)
    } else {
        (resends, ResendPlan::Keep)
    }
}

/// Decides whether a step of the account's state from `before` to `after`
/// asks for its send queue to be switched on. It asks, and no more: the
/// account may have stepped on before the actor comes to it, so the actor
/// asks [`switch_due`] with the state it reads then.
///
/// - SQ-4: `true` exactly when `after` is `Syncing` and `before` is any
///   other state: the first step into `Syncing` of a run, which also sends
///   what an earlier run left in the store, and each return from `Offline`
///   or `Error`. A step that stays in `Syncing`, or leaves it, asks for
///   nothing.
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
        // SQ-4, SQ-5. What a step asks for is due while its state holds.
        on ==> spec_switch_due(after),
{
    matches!(after, AccountState::Syncing) && !matches!(before, AccountState::Syncing)
}

/// Decides whether the account's send queue is switched on, from the
/// account's state at the moment the switch would be made: when the timer
/// ends, and when the actor comes to a switch that a step asked for.
///
/// - SQ-5: `true` exactly for `Syncing` and `Error`. An account stopped on
///   an error counts because its server still accepts the token and may
///   take sends while the sync fails. One that is starting or offline sends
///   nothing: its next step into `Syncing` asks again (SQ-4). Nor does one
///   that waits for its Tor bridge (D6), is locked, paused, unsupported,
///   signed out or stopped.
/// - SQ-9: no precondition, never panics.
pub fn switch_due(state: AccountState) -> (due: bool)
    ensures
        due == spec_switch_due(state),
        // SQ-5, told by states: when it is due, and when it is not.
        due <==> state == AccountState::Syncing || state == AccountState::Error,
        !due <==> state == AccountState::Locked || state == AccountState::Starting || state
            == AccountState::WaitingForTor || state == AccountState::Offline || state
            == AccountState::Paused || state == AccountState::Unsupported || state
            == AccountState::SoftLoggedOut || state == AccountState::SignedOut || state
            == AccountState::Stopped,
        // SQ-5. Never for an account that neither syncs nor sends (AS-2).
        due ==> spec_syncs_or_sends(state),
        // SQ-4, SQ-5. What is not due now is asked for by the step into
        // `Syncing` that comes next.
        !due ==> spec_switches_on(state, AccountState::Syncing),
{
    proof {
        lemma_as2_never_syncs_or_sends(state, false);
    }
    matches!(state, AccountState::Syncing | AccountState::Error)
}

/// SQ-6. A run of one more event is that event after the run.
proof fn lemma_run_push(start: KeptModel, events: Seq<KeptEvent>, event: KeptEvent)
    ensures
        spec_kept_run(start, events.push(event)) == spec_kept_step(
            spec_kept_run(start, events),
            event,
        ),
{
    assert(events.push(event).drop_last() =~= events);
}

/// SQ-6. A run of two events is the one after the other.
proof fn lemma_run_two(start: KeptModel, a: KeptEvent, b: KeptEvent)
    ensures
        spec_kept_run(start, seq![a, b]) == spec_kept_step(spec_kept_step(start, a), b),
{
    lemma_run_push(start, seq![], a);
    lemma_run_push(start, seq![a], b);
    assert(seq![a, b] =~= seq![a].push(b));
}

/// SQ-1, SQ-3, SQ-7. A run of reports with D107's bounds, in values. The
/// first failure waits 1 to 2 s and is counted; one heard while its timer is
/// pending changes nothing; the next one after it ended waits 2 to 4 s, and
/// from the sixth timer on 30 to 60 s; missed reports count as a failure;
/// one that is not recoverable changes nothing; and after a request that was
/// sent the next timer is one of 1 to 2 s again, once a pending one has
/// ended.
pub proof fn lemma_sq7_reports_in_values()
    ensures
        ({
            let failed = SendReport::Failed { recoverable: true };
            let wedged = SendReport::Failed { recoverable: false };
            // The first failure, nothing pending.
            &&& spec_plan_after(0, failed, false, None, RESTART_BOUNDS) == (ResendPlan::After {
                ms: 2_000,
            })
            &&& spec_plan_after(0, failed, false, Some(0), RESTART_BOUNDS) == (ResendPlan::After {
                ms: 1_000,
            })
            &&& spec_plan_after(0, failed, false, Some(500), RESTART_BOUNDS) == (ResendPlan::After {
                ms: 1_500,
            })
            &&& spec_count_after(0, failed, false)
                == 1
            // Another room's, and missed reports, while its timer is pending.
            &&& spec_plan_after(1, failed, true, None, RESTART_BOUNDS) == ResendPlan::Keep
            &&& spec_count_after(1, failed, true) == 1
            &&& spec_plan_after(1, SendReport::Missed, true, None, RESTART_BOUNDS)
                == ResendPlan::Keep
            &&& spec_count_after(1, SendReport::Missed, true)
                == 1
            // After its end: the second timer, the third and the sixth.
            &&& spec_plan_after(1, failed, false, None, RESTART_BOUNDS) == (ResendPlan::After {
                ms: 4_000,
            })
            &&& spec_count_after(1, SendReport::Missed, false) == 2
            &&& spec_plan_after(2, SendReport::Missed, false, None, RESTART_BOUNDS) == (
            ResendPlan::After { ms: 8_000 })
            &&& spec_plan_after(5, failed, false, None, RESTART_BOUNDS) == (ResendPlan::After {
                ms: 60_000,
            })
            &&& spec_plan_after(5, failed, false, Some(0), RESTART_BOUNDS) == (ResendPlan::After {
                ms: 30_000,
            })
            // What is not kept to be sent again.
            &&& spec_plan_after(5, wedged, false, None, RESTART_BOUNDS) == ResendPlan::Keep
            &&& spec_count_after(5, wedged, false) == 5
            &&& spec_count_after(5, SendReport::Other, false)
                == 5
            // A request that was sent, with no timer pending.
            &&& spec_count_after(5, SendReport::Sent, false)
                == 0
            // One that was sent while an old timer is pending: a failure
            // right after it waits for that timer, and the next one after
            // the timer's end 1 to 2 s.
            &&& spec_plan_after(6, SendReport::Sent, true, None, RESTART_BOUNDS) == ResendPlan::Keep
            &&& spec_count_after(6, SendReport::Sent, true) == 0
            &&& spec_plan_after(0, failed, true, None, RESTART_BOUNDS) == ResendPlan::Keep
            &&& spec_count_after(0, failed, true) == 0
            &&& spec_count_after(u32::MAX, failed, false) == u32::MAX
        }),
{
    lemma_sy7_the_windows_of_d106();
    lemma_sy2_without_a_seed_never_sooner(0, 0, RESTART_BOUNDS);
    lemma_sy2_without_a_seed_never_sooner(1, 0, RESTART_BOUNDS);
    lemma_sy2_without_a_seed_never_sooner(2, 0, RESTART_BOUNDS);
    lemma_sy2_without_a_seed_never_sooner(5, 0, RESTART_BOUNDS);
    lemma_sy2_a_seeds_place_in_the_window(0, 0, RESTART_BOUNDS);
    lemma_sy2_a_seeds_place_in_the_window(0, 500, RESTART_BOUNDS);
    lemma_small_mod(500, 1_001);
    lemma_sy2_a_seeds_place_in_the_window(5, 0, RESTART_BOUNDS);
}

/// SQ-1, SQ-3, SQ-7. One outage, in values, with D107's bounds and any seed:
/// six rooms' failures heard together, with no timer pending and none armed
/// since a request was sent, start one timer of 1 to 2 s and are counted
/// once. The first failure after that timer's end starts the second, of 2 to
/// 4 s.
pub proof fn lemma_sq7_six_rooms_that_fail_together(start: KeptModel, seed: Option<u64>)
    requires
        start.failures == 0,
        !start.timer,
    ensures
        ({
            let failed = SendReport::Failed { recoverable: true };
            let heard = KeptEvent::Hears { report: failed, seed, bounds: RESTART_BOUNDS };
            let one = spec_kept_run(start, seq![heard]);
            let six = spec_kept_run(start, seq![heard, heard, heard, heard, heard, heard]);
            let ended = spec_kept_step(six, KeptEvent::TimerEnds);
            let seventh = spec_kept_step(ended, heard);
            &&& spec_plan_after(
                start.failures,
                failed,
                start.timer,
                seed,
                RESTART_BOUNDS,
            ) matches ResendPlan::After { ms } && 1_000 <= ms <= 2_000
            &&& one.timer && one.failures == 1
            &&& spec_plan_after(one.failures, failed, one.timer, seed, RESTART_BOUNDS)
                == ResendPlan::Keep
            &&& six == one
            &&& !ended.timer && ended.failures == 1
            &&& spec_plan_after(
                ended.failures,
                failed,
                ended.timer,
                seed,
                RESTART_BOUNDS,
            ) matches ResendPlan::After { ms } && 2_000 <= ms <= 4_000
            &&& seventh.timer && seventh.failures == 2
        }),
{
    let failed = SendReport::Failed { recoverable: true };
    let heard = KeptEvent::Hears { report: failed, seed, bounds: RESTART_BOUNDS };
    lemma_sy7_the_windows_of_d106();
    let s = seed.unwrap_or(0);
    lemma_sy2_without_a_seed_never_sooner(0, s, RESTART_BOUNDS);
    lemma_sy2_without_a_seed_never_sooner(1, s, RESTART_BOUNDS);
    let one = seq![heard];
    let two = one.push(heard);
    let three = two.push(heard);
    let four = three.push(heard);
    let five = four.push(heard);
    lemma_run_push(start, seq![], heard);
    lemma_run_push(start, one, heard);
    lemma_run_push(start, two, heard);
    lemma_run_push(start, three, heard);
    lemma_run_push(start, four, heard);
    lemma_run_push(start, five, heard);
    assert(seq![heard, heard, heard, heard, heard, heard] =~= five.push(heard));
}

/// SQ-3. Between two ends of the timer the count rises by at most one, and
/// only with the one timer that was armed, whatever is heard and however
/// often. A pending timer goes away by its end alone.
pub proof fn lemma_sq3_at_most_one_more_between_two_timer_ends(
    start: KeptModel,
    events: Seq<KeptEvent>,
)
    requires
        forall|i: int| 0 <= i < events.len() ==> !(#[trigger] events[i] is TimerEnds),
    ensures
        spec_kept_run(start, events).failures <= start.failures + 1,
        spec_kept_run(start, events).failures > start.failures ==> !start.timer && spec_kept_run(
            start,
            events,
        ).timer,
        start.timer ==> spec_kept_run(start, events).timer,
    decreases events.len(),
{
    if events.len() > 0 {
        let before = events.drop_last();
        assert(forall|i: int| 0 <= i < before.len() ==> !(#[trigger] before[i] is TimerEnds));
        lemma_sq3_at_most_one_more_between_two_timer_ends(start, before);
    }
}

/// SQ-7. With D107's bounds the timer never ends at once and never later
/// than a minute after the report that armed it, for any count.
pub proof fn lemma_sq7_between_one_second_and_a_minute(
    failures: u32,
    report: SendReport,
    pending: bool,
    seed: Option<u64>,
)
    ensures
        spec_plan_after(failures, report, pending, seed, RESTART_BOUNDS) matches ResendPlan::After {
            ms,
        } ==> 1_000 <= ms <= 60_000,
{
    lemma_sy7_a_restart_of_d106_is_never_at_once(failures as nat, seed);
}

/// SQ-6. Nothing kept is forgotten. Over any run of events from an account
/// that does not sync yet, whatever an earlier run left in its store: while
/// something is kept, a report of it is still to come, or the timer is
/// pending, or a switch that a step asked for is, or the account is not
/// `Syncing`.
pub proof fn lemma_sq6_nothing_kept_is_forgotten(start: KeptModel, events: Seq<KeptEvent>)
    requires
        !(start.state is Syncing),
    ensures
        spec_covered(spec_kept_run(start, events)),
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_sq6_nothing_kept_is_forgotten(start, events.drop_last());
    }
}

/// SQ-6. What is said to be coming does it. Once the reports are heard,
/// something kept goes out for an account that is `Syncing` when the actor
/// comes to the switch a step asked for, or else when the timer ends, which
/// is then pending; at the timer's end also for one in `Error`; and for any
/// account that is not `Syncing` when the actor comes to the switch that its
/// next step into `Syncing` asks for, whether its timer ended or an earlier
/// switch was dropped in between or not.
pub proof fn lemma_sq6_what_is_kept_goes_out(model: KeptModel)
    requires
        spec_covered(model),
        model.kept,
        !model.unheard,
    ensures
        model.state is Syncing && model.asked ==> !spec_kept_step(
            model,
            KeptEvent::SwitchComes,
        ).kept,
        model.state is Syncing && !model.asked ==> model.timer,
        (model.state is Syncing || model.state is Error) && model.timer ==> !spec_kept_step(
            model,
            KeptEvent::TimerEnds,
        ).kept,
        !(model.state is Syncing) ==> ({
            let back = seq![KeptEvent::Steps(AccountState::Syncing), KeptEvent::SwitchComes];
            &&& !spec_kept_run(model, back).kept
            &&& !spec_kept_run(spec_kept_step(model, KeptEvent::TimerEnds), back).kept
            &&& !spec_kept_run(spec_kept_step(model, KeptEvent::SwitchComes), back).kept
        }),
{
    let sync = KeptEvent::Steps(AccountState::Syncing);
    lemma_run_two(model, sync, KeptEvent::SwitchComes);
    lemma_run_two(spec_kept_step(model, KeptEvent::TimerEnds), sync, KeptEvent::SwitchComes);
    lemma_run_two(spec_kept_step(model, KeptEvent::SwitchComes), sync, KeptEvent::SwitchComes);
}

/// SQ-6. A failure is tried again, however often it failed before and
/// whether a timer was pending when it was heard or not: for an account that
/// is `Syncing` or in `Error`, what failed goes out once its report, or that
/// reports were missed, is heard and the timer that is then pending ends.
pub proof fn lemma_sq6_a_failure_is_tried_again(
    model: KeptModel,
    report: SendReport,
    seed: Option<u64>,
    bounds: RestartBounds,
)
    requires
        model.state is Syncing || model.state is Error,
        report == (SendReport::Failed { recoverable: true }) || report == SendReport::Missed,
    ensures
        ({
            let heard = spec_kept_run(
                model,
                seq![KeptEvent::Fails, KeptEvent::Hears { report, seed, bounds }],
            );
            &&& heard.kept && heard.timer && !heard.unheard
            &&& !spec_kept_step(heard, KeptEvent::TimerEnds).kept
        }),
{
    lemma_run_two(model, KeptEvent::Fails, KeptEvent::Hears { report, seed, bounds });
}

/// SQ-6. A switch that a step asked for and the actor dropped is not lost.
/// An account with something kept steps into `Syncing`, and on to another
/// state before the actor comes to it. In `Error` the switch is made. In any
/// other state, `Offline` and `WaitingForTor` among them, nothing goes out,
/// nothing is forgotten, and the next step into `Syncing` asks again.
pub proof fn lemma_sq6_a_dropped_switch_is_asked_for_again(model: KeptModel, away: AccountState)
    requires
        model.kept,
        !(model.state is Syncing),
        !(away is Syncing),
    ensures
        ({
            let back = seq![KeptEvent::Steps(AccountState::Syncing), KeptEvent::SwitchComes];
            let come = spec_kept_run(
                model,
                seq![
                    KeptEvent::Steps(AccountState::Syncing),
                    KeptEvent::Steps(away),
                    KeptEvent::SwitchComes,
                ],
            );
            &&& come.state == away && !come.asked
            &&& spec_covered(come)
            &&& come.kept <==> away != AccountState::Error
            &&& !spec_kept_run(come, back).kept
        }),
{
    let sync = KeptEvent::Steps(AccountState::Syncing);
    let step = KeptEvent::Steps(away);
    lemma_run_two(model, sync, step);
    lemma_run_push(model, seq![sync, step], KeptEvent::SwitchComes);
    assert(seq![sync, step, KeptEvent::SwitchComes] =~= seq![sync, step].push(
        KeptEvent::SwitchComes,
    ));
    let come = spec_kept_run(model, seq![sync, step, KeptEvent::SwitchComes]);
    lemma_run_two(come, sync, KeptEvent::SwitchComes);
}

/// SQ-6. An account that reaches `Error` from `Offline` with something kept,
/// its reports heard and no timer pending sends nothing for that step
/// (D320): what it keeps stays, still covered, until its next step into
/// `Syncing`, whose switch sends it.
pub proof fn lemma_sq6_an_error_after_an_outage_waits_for_syncing(model: KeptModel)
    requires
        model.state is Offline,
        model.kept,
        !model.unheard,
        !model.timer,
        !model.asked,
    ensures
        ({
            let error = spec_kept_step(model, KeptEvent::Steps(AccountState::Error));
            let back = seq![KeptEvent::Steps(AccountState::Syncing), KeptEvent::SwitchComes];
            &&& error.kept && !error.asked && !error.timer
            &&& spec_covered(error)
            &&& spec_kept_step(error, KeptEvent::SwitchComes).kept
            &&& spec_kept_step(error, KeptEvent::TimerEnds).kept
            &&& !spec_kept_run(error, back).kept
        }),
{
    lemma_run_two(
        spec_kept_step(model, KeptEvent::Steps(AccountState::Error)),
        KeptEvent::Steps(AccountState::Syncing),
        KeptEvent::SwitchComes,
    );
}

/// SQ-6. Nothing goes out otherwise (D6). The queue is switched on only when
/// a pending timer ends or when the actor comes to a switch a step asked
/// for, and only for an account that is `Syncing` or in `Error` at that
/// moment, so not one that is signed out, paused, stopped, locked,
/// unsupported, starting, offline or waiting for its Tor bridge. Neither a
/// report nor a step switches it on by itself.
pub proof fn lemma_sq6_only_syncing_or_error_sends_again(model: KeptModel, event: KeptEvent)
    ensures
        model.kept && !spec_kept_step(model, event).kept ==> {
            &&& model.state == AccountState::Syncing || model.state == AccountState::Error
            &&& spec_kept_step(model, event).state == model.state
            &&& event is SwitchComes && model.asked || event is TimerEnds && model.timer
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
        spec_plan_after(failures, SendReport::Failed { recoverable: true }, false, Some(a), bounds)
            != spec_plan_after(
            failures,
            SendReport::Failed { recoverable: true },
            false,
            Some(b),
            bounds,
        ),
{
    let n = failures as nat;
    let width = spec_top(n, bounds) - spec_bottom(n, bounds) + 1;
    lemma_sy2_a_seeds_place_in_the_window(n, a, bounds);
    lemma_sy2_a_seeds_place_in_the_window(n, b, bounds);
    lemma_mod_equivalence(b as int, a as int, width);
    lemma_small_mod((b - a) as nat, width as nat);
}

} // verus!
