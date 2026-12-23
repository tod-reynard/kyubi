// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Timed delays: how long kyubi waits before something an account does, from
//! random bits the shell draws, so that accounts are not linked by acting at
//! the same moment (D11).
//!
//! Component 11 of [verification.md](../../../docs/verification.md), "Timing
//! schedule", properties TM-1 to TM-7 and TM-9 to TM-25. TM-8, which bounded
//! the batching window of D12's key shares, is withdrawn: the key pool that
//! replaced them (D46) sends nothing.
//!
//! - [`delay_in`] is one bounded delay, and [`gate_open_delay`] the delay
//!   before an account's connect gate opens once the Tor helper is ready.
//! - [`phase_in`] is the offset of a timer one account keeps.
//! - [`startup_schedule`] says when each of several accounts starts.
//! - [`fan_out_schedule`] puts several accounts one after another, with a gap
//!   before each, for an action the user asked of all of them.
//! - [`TurnQueue`] gives a turn to each request as it is asked for, where one
//!   gesture of the user's makes several accounts ask one after another and
//!   no list of them exists beforehand (D332), and says, when a wait has
//!   ended, whether the requests go now.
//!
//! The core draws nothing and reads no clock. The shell draws a seed from the
//! operating system's random source, a fresh one for every delay and every
//! account, passes it with the bounds, and waits as long as it is told. That
//! the seeds are random and independent is the shell's to get right. What the
//! core fixes is how a seed becomes a delay, `lo + seed mod (hi - lo + 1)`,
//! and which account of a schedule acts when. A schedule takes one seed for
//! each account, so that each account's delay is a function of its own seed
//! and of no other account's, and its answer depends on which accounts and
//! seeds it is given and not on the order they are listed in.
use crate::key_pool::AcctId;
#[cfg(verus_only)]
use crate::key_pool::lemma_acct_id_is_its_number;
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_mod_equivalence, lemma_small_mod};
use vstd::prelude::*;

verus! {

/// TM-10. The shortest wait before an account's connect gate opens once the
/// helper is ready, in seconds: none, as for the startup delay.
pub const GATE_OPEN_DELAY_MIN_SECS: u32 = 0;

/// TM-3. The least gap before an account of a fan-out, whatever the bounds
/// say: one unit, so that no two accounts act in the same instant.
pub const FAN_OUT_MIN_GAP: u32 = 1;

/// TM-9. How many delays lie within the bounds `lo` to `hi`, both included.
pub closed spec fn spec_span(lo: u32, hi: u32) -> int {
    hi - lo + 1
}

/// TM-1, TM-9. One bounded delay: with `lo <= hi`, the delay `lo` plus the
/// seed's remainder modulo the number of delays within the bounds. Bounds
/// given the wrong way round have the fixed answer `lo`.
pub closed spec fn spec_delay_in(seed: u64, lo: u32, hi: u32) -> u32 {
    if lo <= hi {
        (lo + seed as int % spec_span(lo, hi)) as u32
    } else {
        lo
    }
}

/// TM-10. The wait before one account's connect gate opens once the helper is
/// ready, in seconds: a delay between none and `max_secs`.
pub closed spec fn spec_gate_open_delay(seed: u64, max_secs: u32) -> u32 {
    spec_delay_in(seed, GATE_OPEN_DELAY_MIN_SECS, max_secs)
}

/// TM-7. The phase of a timer: the seed's remainder modulo the period, so
/// from 0 up to the period and never the period itself. A period of 0 has
/// the fixed answer 0.
pub closed spec fn spec_phase_in(seed: u64, period: u32) -> u32 {
    if period == 0 {
        0
    } else {
        (seed as int % period as int) as u32
    }
}

/// How many numbers an `acct-id` can be: two to the 128.
spec fn raw_span() -> int {
    u128::MAX as int + 1
}

/// A place in an order by a rank first and then by an account's number.
spec fn order_key(rank: int, account: AcctId) -> int {
    rank * raw_span() + account.spec_raw() as int
}

/// Where an entry stands in the order: by its rank first, then by its
/// account's number.
spec fn ranked_key(entry: Ranked) -> int {
    order_key(entry.rank as int, entry.account)
}

/// The least rank among the entries of `account`, if it has an entry.
spec fn least(entries: Seq<Ranked>, account: AcctId) -> Option<u64>
    decreases entries.len(),
{
    if entries.len() == 0 {
        None
    } else {
        let before = least(entries.drop_last(), account);
        let last = entries.last();
        if last.account == account {
            match before {
                Some(rank) => Some(
                    if last.rank < rank {
                        last.rank
                    } else {
                        rank
                    },
                ),
                None => Some(last.rank),
            }
        } else {
            before
        }
    }
}

/// Whether an entry of `entries` has `account`.
spec fn entered(entries: Seq<Ranked>, account: AcctId) -> bool {
    exists|j: int| 0 <= j < entries.len() && (#[trigger] entries[j]).account == account
}

/// Whether `chosen` is `entries` put in order: each account once, with its
/// least rank, by rank and then by the account's number.
spec fn selected(chosen: Seq<Ranked>, entries: Seq<Ranked>) -> bool {
    &&& forall|i: int|
        0 <= i < chosen.len() ==> least(entries, (#[trigger] chosen[i]).account) == Some(
            chosen[i].rank,
        )
    &&& forall|j: int| 0 <= j < entries.len() ==> entered(chosen, (#[trigger] entries[j]).account)
    &&& forall|i: int, k: int|
        0 <= i < k < chosen.len() ==> ranked_key(#[trigger] chosen[i]) < ranked_key(
            #[trigger] chosen[k],
        )
}

/// The entries of a start: each draw's account, ranked by its delay.
spec fn startup_ranks(draws: Seq<Draw>, max_secs: u32) -> Seq<Ranked> {
    Seq::new(
        draws.len(),
        |j: int|
            Ranked {
                rank: spec_delay_in(draws[j].seed, 0, max_secs) as u64,
                account: draws[j].account,
            },
    )
}

/// The entries of a fan-out: each draw's account, ranked by its seed.
spec fn fan_out_ranks(draws: Seq<Draw>) -> Seq<Ranked> {
    Seq::new(draws.len(), |j: int| Ranked { rank: draws[j].seed, account: draws[j].account })
}

/// Where a step of a start stands: by its delay, then by its account's
/// number.
spec fn start_key(step: Step) -> int {
    order_key(step.wait as int, step.account)
}

/// Where an account of a fan-out stands: by the seed that counts for it,
/// then by its number.
spec fn fan_out_key(draws: Seq<Draw>, account: AcctId) -> int {
    order_key(spec_fan_out_seed(draws, account)->0 as int, account)
}

/// TM-2. Whether `account` is one of the accounts `draws` names.
pub closed spec fn drawn(draws: Seq<Draw>, account: AcctId) -> bool {
    exists|j: int| 0 <= j < draws.len() && (#[trigger] draws[j]).account == account
}

/// TM-2. Whether a schedule has a step for `account`.
pub closed spec fn scheduled(steps: Seq<Step>, account: AcctId) -> bool {
    exists|i: int| 0 <= i < steps.len() && (#[trigger] steps[i]).account == account
}

/// TM-4. Whether two lists hold the same draws, in whatever order and
/// however often.
pub open spec fn same_draws(a: Seq<Draw>, b: Seq<Draw>) -> bool {
    forall|draw: Draw| a.contains(draw) <==> b.contains(draw)
}

/// TM-1, TM-2. The start delay of `account`, if `draws` names it: the least
/// of `delay_in(seed, 0, max_secs)` over the seeds drawn for it. An account
/// has one draw as the shell uses this; the least is what keeps the answer
/// independent of the order when a list names an account twice.
pub closed spec fn spec_start_delay(draws: Seq<Draw>, account: AcctId, max_secs: u32) -> Option<
    u32,
> {
    match least(startup_ranks(draws, max_secs), account) {
        Some(rank) => Some(rank as u32),
        None => None,
    }
}

/// TM-2, TM-4. The seed that counts for `account` in a fan-out, if `draws`
/// names it: the least seed drawn for it.
pub closed spec fn spec_fan_out_seed(draws: Seq<Draw>, account: AcctId) -> Option<u64> {
    least(fan_out_ranks(draws), account)
}

/// TM-3. The least gap a fan-out leaves under `bounds`: `bounds.min`, and
/// one unit when that is none.
pub closed spec fn spec_gap_floor(bounds: GapBounds) -> u32 {
    if bounds.min < FAN_OUT_MIN_GAP {
        FAN_OUT_MIN_GAP
    } else {
        bounds.min
    }
}

/// TM-1, TM-3. The gap before an account of a fan-out whose seed is `seed`:
/// one delay between the least gap and `bounds.max`.
pub closed spec fn spec_gap(seed: u64, bounds: GapBounds) -> u32 {
    spec_delay_in(seed, spec_gap_floor(bounds), bounds.max)
}

/// TM-1, TM-2, TM-4. Whether `steps` is the start of the accounts of `draws`:
/// every step is an account with its start delay, every account `draws`
/// names has a step, and the steps stand in the order of their delays,
/// accounts with one delay by their numbers. The order makes each account
/// stand once.
pub closed spec fn startup_ok(steps: Seq<Step>, draws: Seq<Draw>, max_secs: u32) -> bool {
    &&& forall|i: int|
        0 <= i < steps.len() ==> spec_start_delay(draws, (#[trigger] steps[i]).account, max_secs)
            == Some(steps[i].wait)
    &&& forall|j: int| 0 <= j < draws.len() ==> scheduled(steps, (#[trigger] draws[j]).account)
    &&& forall|i: int, k: int|
        0 <= i < k < steps.len() ==> start_key(#[trigger] steps[i]) < start_key(#[trigger] steps[k])
}

/// TM-1 to TM-4. Whether `steps` is the fan-out of the accounts of `draws`:
/// every step is an account with the gap its seed gives, every account
/// `draws` names has a step, and the steps stand in the order of the
/// accounts' seeds, accounts with one seed by their numbers.
pub closed spec fn fan_out_ok(steps: Seq<Step>, draws: Seq<Draw>, bounds: GapBounds) -> bool {
    &&& forall|i: int|
        0 <= i < steps.len() ==> (match spec_fan_out_seed(draws, (#[trigger] steps[i]).account) {
            Some(seed) => steps[i].wait == spec_gap(seed, bounds),
            None => false,
        })
    &&& forall|j: int| 0 <= j < draws.len() ==> scheduled(steps, (#[trigger] draws[j]).account)
    &&& forall|i: int, k: int|
        0 <= i < k < steps.len() ==> fan_out_key(draws, (#[trigger] steps[i]).account)
            < fan_out_key(draws, (#[trigger] steps[k]).account)
}

/// TM-3. When step `i` of a fan-out acts, counted from the start of the
/// schedule in the unit of its bounds: after its own wait and every wait
/// before it.
pub open spec fn spec_time(steps: Seq<Step>, i: int) -> int
    decreases i + 1,
{
    if i < 0 {
        0
    } else {
        spec_time(steps, i - 1) + steps[i].wait
    }
}

/// TM-17. The greatest gap under `bounds`: `bounds.max`, and the least gap
/// when the bounds are the wrong way round.
pub closed spec fn spec_gap_most(bounds: GapBounds) -> u32 {
    if bounds.max < spec_gap_floor(bounds) {
        spec_gap_floor(bounds)
    } else {
        bounds.max
    }
}

/// What a [`TurnQueue`] holds, as the specification reads it.
#[verifier::ext_equal]
pub ghost struct QueueModel {
    /// The latest turn of each account that has asked, in the order they
    /// were given, which is the order of their times.
    pub turns: Seq<Turn>,
    /// When each account that has sent last sent.
    pub sends: Seq<Turn>,
    /// The latest time the queue was called at, 0 before the first call.
    pub clock: u64,
    /// The bounds of the gap between two accounts' turns.
    pub bounds: GapBounds,
}

/// One call of a [`TurnQueue`].
pub ghost enum QueueCall {
    /// [`TurnQueue::ask`].
    Ask {
        /// The time on the shell's clock.
        now: u64,
        /// The account, and the seed drawn for this ask.
        draw: Draw,
    },
    /// [`TurnQueue::due`].
    Due {
        /// The time on the shell's clock.
        now: u64,
        /// The account.
        account: AcctId,
    },
    /// [`TurnQueue::sent`].
    Sent {
        /// The time on the shell's clock.
        now: u64,
        /// The account.
        account: AcctId,
    },
}

impl QueueCall {
    /// The time the call gives.
    pub open spec fn now(self) -> u64 {
        match self {
            QueueCall::Ask { now, .. } => now,
            QueueCall::Due { now, .. } => now,
            QueueCall::Sent { now, .. } => now,
        }
    }

    /// The account the call is about.
    pub open spec fn account(self) -> AcctId {
        match self {
            QueueCall::Ask { draw, .. } => draw.account,
            QueueCall::Due { account, .. } => account,
            QueueCall::Sent { account, .. } => account,
        }
    }
}

/// TM-11. The time a call counts as made at: `now`, and the queue's clock
/// when `now` is earlier than that.
pub open spec fn spec_call_time(clock: u64, now: u64) -> u64 {
    if now < clock {
        clock
    } else {
        now
    }
}

/// TM-12. The turn of `account` among `turns` that has not passed at `time`,
/// if it has one.
pub closed spec fn spec_own_turn(turns: Seq<Turn>, account: AcctId, time: u64) -> Option<u64>
    decreases turns.len(),
{
    if turns.len() == 0 {
        None
    } else if turns.last().account == account && turns.last().at >= time {
        Some(turns.last().at)
    } else {
        spec_own_turn(turns.drop_last(), account, time)
    }
}

/// TM-13, TM-14, TM-21. The first time from `time` on that lies `gap` after
/// each of `marks` that is not `account`'s: `time` itself, or `gap` after the
/// latest of them. A time past the last one a `u64` holds is that last one
/// (TM-20).
pub closed spec fn spec_free_at(marks: Seq<Turn>, account: AcctId, time: u64, gap: u32) -> u64
    decreases marks.len(),
{
    if marks.len() == 0 {
        time
    } else {
        let before = spec_free_at(marks.drop_last(), account, time, gap);
        let at = marks.last().at + gap;
        if marks.last().account == account || at <= before {
            before
        } else if at > u64::MAX {
            u64::MAX
        } else {
            at as u64
        }
    }
}

/// TM-12 to TM-14. The time of the turn an ask at `time` gets: the account's
/// own turn that has not passed; else the first time from `time` on that
/// lies the ask's gap after every other account's turn and last send.
pub closed spec fn spec_turn_at(queue: QueueModel, time: u64, draw: Draw) -> u64 {
    match spec_own_turn(queue.turns, draw.account, time) {
        Some(at) => at,
        None => spec_free_at(
            queue.turns + queue.sends,
            draw.account,
            time,
            spec_gap(draw.seed, queue.bounds),
        ),
    }
}

/// TM-18. `marks` with `mark` in place of what its account had there.
pub closed spec fn spec_put(marks: Seq<Turn>, mark: Turn) -> Seq<Turn> {
    marks.filter(|held: Turn| held.account != mark.account).push(mark)
}

/// TM-11 to TM-18. The queue after an ask at `now`.
pub closed spec fn spec_asked(queue: QueueModel, now: u64, draw: Draw) -> QueueModel {
    let time = spec_call_time(queue.clock, now);
    let turn = Turn { account: draw.account, at: spec_turn_at(queue, time, draw) };
    QueueModel {
        turns: if spec_own_turn(queue.turns, draw.account, time) is Some {
            queue.turns
        } else {
            spec_put(queue.turns, turn)
        },
        clock: time,
        ..queue
    }
}

/// TM-21. When an account whose wait ended by `time` may send: the first
/// time from `time` on that lies the least gap after every other account's
/// last send.
pub closed spec fn spec_send_at(queue: QueueModel, time: u64, account: AcctId) -> u64 {
    spec_free_at(queue.sends, account, time, spec_gap_floor(queue.bounds))
}

/// TM-22. The queue after a send of `account` at `now`.
pub closed spec fn spec_sent(queue: QueueModel, now: u64, account: AcctId) -> QueueModel {
    let time = spec_call_time(queue.clock, now);
    QueueModel { sends: spec_put(queue.sends, Turn { account, at: time }), clock: time, ..queue }
}

/// TM-21, TM-22. The queue after `account` asked at `now` whether to send: it
/// noted the send, or only the time.
pub closed spec fn spec_dued(queue: QueueModel, now: u64, account: AcctId) -> QueueModel {
    let time = spec_call_time(queue.clock, now);
    if spec_send_at(queue, time, account) == time {
        spec_sent(queue, now, account)
    } else {
        QueueModel { clock: time, ..queue }
    }
}

/// TM-15, TM-17, TM-18. What holds of a queue at all times: no account has
/// two turns or two last sends; a later turn stands at least the least gap
/// after each earlier one, or at the last time a `u64` holds; no turn stands
/// further than the greatest gap after the clock or the turn before it,
/// whichever is later; and no send is later than the clock.
pub closed spec fn queue_ok(queue: QueueModel) -> bool {
    &&& forall|i: int, k: int|
        0 <= i < k < queue.turns.len() ==> (#[trigger] queue.turns[i]).account != (
        #[trigger] queue.turns[k]).account && (queue.turns[i].at + spec_gap_floor(queue.bounds)
            <= queue.turns[k].at || queue.turns[k].at == u64::MAX)
    &&& queue.turns.len() > 0 ==> queue.turns[0].at <= queue.clock + spec_gap_most(queue.bounds)
    &&& forall|i: int, k: int|
        0 <= i && k == i + 1 && k < queue.turns.len() ==> (#[trigger] queue.turns[k]).at
            <= queue.clock + spec_gap_most(queue.bounds) || queue.turns[k].at <= (
        #[trigger] queue.turns[i]).at + spec_gap_most(queue.bounds)
    &&& forall|i: int, k: int|
        0 <= i < k < queue.sends.len() ==> (#[trigger] queue.sends[i]).account != (
        #[trigger] queue.sends[k]).account
    &&& forall|k: int| 0 <= k < queue.sends.len() ==> (#[trigger] queue.sends[k]).at <= queue.clock
}

/// TM-13, TM-14, TM-21, in literal terms: whether `time` lies `gap` or more
/// after each of `marks` that is not `account`'s.
pub open spec fn clear(marks: Seq<Turn>, account: AcctId, gap: u32, time: int) -> bool {
    forall|i: int|
        0 <= i < marks.len() && (#[trigger] marks[i]).account != account ==> marks[i].at + gap
            <= time
}

/// TM-16, TM-18, TM-22, in literal terms: whether `after` holds `mark` and
/// no other of its account, and of the other accounts exactly what `before`
/// held, one an account.
pub open spec fn noted(before: Seq<Turn>, after: Seq<Turn>, mark: Turn) -> bool {
    &&& after.contains(mark)
    &&& forall|held: Turn|
        held.account != mark.account ==> (#[trigger] after.contains(held) <==> before.contains(
            held,
        ))
    &&& forall|i: int, k: int|
        0 <= i < k < after.len() ==> (#[trigger] after[i]).account != (#[trigger] after[k]).account
}

/// TM-17. The turns of accounts other than `account` that wait at `time`:
/// theirs is still to come.
pub open spec fn others_waiting(turns: Seq<Turn>, account: AcctId, time: u64) -> Seq<Turn> {
    turns.filter(|turn: Turn| turn.account != account && turn.at > time)
}

/// TM-15 to TM-25. The queue after a whole run of calls, from an empty one.
pub closed spec fn spec_run(bounds: GapBounds, calls: Seq<QueueCall>) -> QueueModel
    decreases calls.len(),
{
    if calls.len() == 0 {
        QueueModel { turns: Seq::empty(), sends: Seq::empty(), clock: 0, bounds }
    } else {
        let queue = spec_run(bounds, calls.drop_last());
        match calls.last() {
            QueueCall::Ask { now, draw } => spec_asked(queue, now, draw),
            QueueCall::Due { now, account } => spec_dued(queue, now, account),
            QueueCall::Sent { now, account } => spec_sent(queue, now, account),
        }
    }
}

/// TM-15 to TM-25. The time call `k` of a run answers: an ask's turn; for
/// [`TurnQueue::due`] when the account may send, which is the time of the
/// call when it may send now; and for a send the time it counts at.
pub closed spec fn spec_answer(bounds: GapBounds, calls: Seq<QueueCall>, k: int) -> u64 {
    let queue = spec_run(bounds, calls.take(k));
    let time = spec_call_time(queue.clock, calls[k].now());
    match calls[k] {
        QueueCall::Ask { draw, .. } => spec_turn_at(queue, time, draw),
        QueueCall::Due { account, .. } => spec_send_at(queue, time, account),
        QueueCall::Sent { .. } => time,
    }
}

/// TM-11. When call `k` of a run counts as made: at the latest of the times
/// of the calls up to it, itself included.
pub open spec fn called_at(calls: Seq<QueueCall>, k: int) -> u64
    decreases k + 1,
{
    if k < 0 {
        0
    } else if calls[k].now() > called_at(calls, k - 1) {
        calls[k].now()
    } else {
        called_at(calls, k - 1)
    }
}

/// TM-22. Whether requests go at call `k` of a run: at every send without a
/// turn, and at every [`TurnQueue::due`] that is answered with no wait.
pub open spec fn goes(bounds: GapBounds, calls: Seq<QueueCall>, k: int) -> bool {
    match calls[k] {
        QueueCall::Ask { .. } => false,
        QueueCall::Due { .. } => spec_answer(bounds, calls, k) == called_at(calls, k),
        QueueCall::Sent { .. } => true,
    }
}

/// TM-18, in literal terms: whether `time` lies `gap` or more after each send
/// that calls before `k` made for other accounts, however long ago, and with
/// `turns` after each turn they were given too.
pub open spec fn clear_of_run(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    turns: bool,
    gap: u32,
    time: int,
) -> bool {
    forall|i: int|
        0 <= i < k && calls[i].account() != calls[k].account() && (goes(bounds, calls, i) || turns
            && calls[i] is Ask) ==> #[trigger] spec_answer(bounds, calls, i) + gap <= time
}

/// TM-24. Whether call `k` of a run comes at a turn its account was given, or
/// no more than `late` after it.
pub open spec fn on_time(bounds: GapBounds, calls: Seq<QueueCall>, k: int, late: u32) -> bool {
    exists|i: int|
        0 <= i < k && calls[i] is Ask && calls[i].account() == calls[k].account()
            && #[trigger] spec_answer(bounds, calls, i) <= called_at(calls, k) <= spec_answer(
            bounds,
            calls,
            i,
        ) + late
}

/// A seed the shell drew for one account's delay.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    /// The account.
    pub account: AcctId,
    /// The seed, fresh from the operating system's random source.
    pub seed: u64,
}

/// One step of a schedule: an account and how long it waits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// The account.
    pub account: AcctId,
    /// The wait. In a start it is counted from the start of the schedule; in
    /// a fan-out it is counted from the step before, and from the start of
    /// the schedule for the first step.
    pub wait: u32,
}

/// The bounds of the gap before each account of a fan-out, in the unit the
/// shell waits in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GapBounds {
    /// The least gap. A gap is at least one unit even when this is none.
    pub min: u32,
    /// The greatest gap.
    pub max: u32,
}

/// The turn of an account in a [`TurnQueue`], or its last send.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// The account.
    pub account: AcctId,
    /// When its requests go or went, on the clock the queue is called with.
    pub at: u64,
}

/// The turns of the accounts whose requests one gesture of the user's
/// causes, such as the older rows that several panels ask for while the
/// window is dragged: each request gets its turn as it is asked for, in
/// whatever frame that is (D11, D332).
///
/// There is one queue for all the accounts that may ask together (a
/// workspace, which holds one profile's), and it lives as long as they do.
/// Its bounds are given once and stay, so that the least gap means one thing
/// for all its turns. It holds one turn and one last send an account.
pub struct TurnQueue {
    turns: Vec<Turn>,
    sends: Vec<Turn>,
    clock: u64,
    bounds: GapBounds,
}

impl TurnQueue {
    #[verifier::type_invariant]
    spec fn wf(&self) -> bool {
        queue_ok(self@)
    }
}

impl View for TurnQueue {
    type V = QueueModel;

    closed spec fn view(&self) -> QueueModel {
        QueueModel {
            turns: self.turns@,
            sends: self.sends@,
            clock: self.clock,
            bounds: self.bounds,
        }
    }
}

impl TurnQueue {
    /// A queue that has given no turn. The gap between two accounts' turns
    /// will lie within `bounds`, in the unit of the clock the queue is called
    /// with; it is at least one unit, and `bounds.min` when the bounds are
    /// the wrong way round, as in [`fan_out_schedule`] (TM-3).
    pub fn new(bounds: GapBounds) -> (queue: TurnQueue)
        ensures
            queue@ == spec_run(bounds, Seq::empty()),
            // In literal terms: no turn, no send, and a clock that has not
            // started.
            queue@.turns.len() == 0,
            queue@.sends.len() == 0,
            queue@.clock == 0,
            queue@.bounds == bounds,
    {
        TurnQueue { turns: Vec::new(), sends: Vec::new(), clock: 0, bounds }
    }

    /// Decides when the requests of `draw`'s account go that are asked for at
    /// `now`, and notes the turn. The answer is how long to wait from `now`,
    /// in the unit of the clock: none for at once. When the wait has ended,
    /// [`TurnQueue::due`] says whether to send.
    ///
    /// The shell reads `now` from a monotonic clock, once for all the asks
    /// of one frame, and draws a fresh seed for each ask. A turn stands
    /// whether or not anything is sent at it.
    ///
    /// - TM-11: the turn is never before its ask. A `now` earlier than one
    ///   the queue was called with before counts as that one.
    /// - TM-12: an account whose turn has not passed goes with that turn and
    ///   gets no second one.
    /// - TM-13: otherwise it goes at once exactly when every other account's
    ///   turn and last send is its gap ago or more, or none is known. Its
    ///   own past turn never matters.
    /// - TM-14: otherwise its turn is its gap after the latest of those: the
    ///   gap is `delay_in` of its own seed between the least gap and
    ///   `bounds.max`, as in a fan-out (TM-1, TM-3).
    /// - TM-15: its turn is at least the least gap away from every other
    ///   account's.
    /// - TM-16: no other turn changes, and no send.
    /// - TM-17: it waits at most the greatest gap for each other account that
    ///   waits, and one more.
    /// - TM-18: an account has one turn, the latest given to it.
    /// - TM-20: the function has no precondition and never panics. A turn
    ///   that would lie past the last time a `u64` holds is at that time.
    pub fn ask(&mut self, now: u64, draw: Draw) -> (wait: u64)
        ensures
            final(self)@ == spec_asked(old(self)@, now, draw),
            now + wait == spec_turn_at(old(self)@, spec_call_time(old(self)@.clock, now), draw),
            // TM-11. The clock is the later of the two, the turn is not
            // before it, and the bounds stay.
            ({
                let before = old(self)@;
                let after = final(self)@;
                &&& now <= before.clock ==> after.clock == before.clock
                &&& now >= before.clock ==> after.clock == now
                &&& now + wait >= after.clock
                &&& after.bounds == before.bounds
            }),
            // TM-12. A turn of its account's that has not passed is the
            // answer.
            ({
                let before = old(self)@.turns;
                forall|i: int|
                    0 <= i < before.len() && (#[trigger] before[i]).account == draw.account
                        && before[i].at >= final(self)@.clock ==> now + wait == before[i].at
            }),
            // TM-13, TM-14. Without one its turn is the first time from the
            // ask on that lies the gap of its own seed after every other
            // account's turn and last send, or the last time of a `u64`.
            ({
                let before = old(self)@;
                let time = final(self)@.clock;
                let least = spec_gap_floor(before.bounds);
                let gap = spec_delay_in(draw.seed, least, before.bounds.max);
                let at = now + wait;
                (forall|i: int|
                    0 <= i < before.turns.len() && (#[trigger] before.turns[i]).account
                        == draw.account ==> before.turns[i].at < time) ==> {
                    // TM-13.
                    &&& time < u64::MAX ==> (at == time <==> clear(
                        before.turns,
                        draw.account,
                        gap,
                        time as int,
                    ) && clear(
                        before.sends,
                        draw.account,
                        gap,
                        time as int,
                    ))
                    // TM-14.
                    &&& at > time ==> {
                        &&& !clear(before.turns, draw.account, gap, at - 1) || !clear(
                            before.sends,
                            draw.account,
                            gap,
                            at - 1,
                        )
                        &&& at == u64::MAX || clear(before.turns, draw.account, gap, at) && clear(
                            before.sends,
                            draw.account,
                            gap,
                            at,
                        )
                    }
                }
            }),
            // TM-15. Apart from each other account's turn.
            ({
                let before = old(self)@.turns;
                let least = spec_gap_floor(old(self)@.bounds);
                forall|i: int|
                    0 <= i < before.len() && (#[trigger] before[i]).account != draw.account ==> {
                        ||| now + wait >= before[i].at + least
                        ||| before[i].at >= now + wait + least
                        ||| now + wait == u64::MAX
                        ||| before[i].at == u64::MAX
                    }
            }),
            // TM-16, TM-18. The turns of the other accounts are held as they
            // were, and its account's is the one given; no send changes.
            ({
                let before = old(self)@;
                let after = final(self)@;
                let turn = Turn { account: draw.account, at: (now + wait) as u64 };
                noted(before.turns, after.turns, turn) && after.sends == before.sends
            }),
            // TM-17. The bound on the wait.
            ({
                let time = final(self)@.clock;
                let others = others_waiting(old(self)@.turns, draw.account, time).len();
                now + wait - time <= (others + 1) * spec_gap_most(old(self)@.bounds)
            }),
    {
        hide(queue_ok);
        proof {
            use_type_invariant(&*self);
            let time = spec_call_time(self@.clock, now);
            lemma_turn_at(self@, time, draw);
            lemma_turn_is_apart(self@, time, draw);
            lemma_wait_is_bounded(self@, time, draw);
            lemma_asked(self@, now, draw);
            lemma_free_at_of_both(
                self@.turns,
                self@.sends,
                draw.account,
                time,
                spec_gap(draw.seed, self@.bounds),
            );
        }
        self.clock = later(self.clock, now);
        let own = own_turn(self.turns.as_slice(), draw.account, self.clock);
        if let Some(at) = own {
            return at - now;
        }
        let gap = delay_in(draw.seed, gap_floor(self.bounds), self.bounds.max);
        let clear_of_turns = free_at(self.turns.as_slice(), draw.account, self.clock, gap);
        let at = free_at(self.sends.as_slice(), draw.account, clear_of_turns, gap);
        self.turns = put(self.turns.as_slice(), Turn { account: draw.account, at });
        at - now
    }

    /// Decides whether the requests of `account` go at `now`, when the wait
    /// for its turn has ended. With no wait they go now, and the send is
    /// noted. Otherwise another account sent less than the least gap ago, as
    /// after a stall that ended several timers late: nothing is noted, and
    /// the shell waits as told and only then, with a new reading of the
    /// clock, calls [`TurnQueue::ask`] for a new turn, which keeps the others
    /// off again.
    ///
    /// It does not ask whether the account has a turn, nor whether that has
    /// come: waiting for the turn is the shell's.
    ///
    /// - TM-11: a `now` earlier than one the queue was called with before
    ///   counts as that one.
    /// - TM-21: it answers a wait exactly when another account's last send
    ///   lies less than the least gap ago, and then until that gap is over.
    /// - TM-22: with no wait the send is noted. No turn moves.
    /// - TM-20: no precondition, no panic. At the last time a `u64` holds it
    ///   answers no wait.
    pub fn due(&mut self, now: u64, account: AcctId) -> (wait: u64)
        ensures
            final(self)@ == spec_dued(old(self)@, now, account),
            ({
                let time = spec_call_time(old(self)@.clock, now);
                let at = spec_send_at(old(self)@, time, account);
                if at == time {
                    wait == 0
                } else {
                    wait > 0 && now + wait == at
                }
            }),
            // TM-11. The clock.
            now <= old(self)@.clock ==> final(self)@.clock == old(self)@.clock,
            now >= old(self)@.clock ==> final(self)@.clock == now,
            // TM-21. A wait exactly when another account sent less than the
            // least gap ago, and then to the first time none has.
            ({
                let sends = old(self)@.sends;
                let time = final(self)@.clock;
                let least = spec_gap_floor(old(self)@.bounds);
                let at = now + wait;
                &&& wait == 0 <==> clear(sends, account, least, time as int) || time == u64::MAX
                &&& wait > 0 ==> {
                    &&& time < at <= time + least
                    &&& !clear(sends, account, least, at - 1)
                    &&& clear(sends, account, least, at) || at == u64::MAX
                }
            }),
            // TM-22. The send is noted when there is no wait, and nothing
            // else changes.
            ({
                let before = old(self)@;
                let after = final(self)@;
                &&& after.turns == before.turns && after.bounds == before.bounds
                &&& wait == 0 ==> noted(
                    before.sends,
                    after.sends,
                    Turn { account, at: after.clock },
                )
                &&& wait > 0 ==> after.sends == before.sends
            }),
    {
        proof {
            use_type_invariant(&*self);
            lemma_sent(self@, now, account);
            lemma_free_at(
                self@.sends,
                account,
                spec_call_time(self@.clock, now),
                spec_gap_floor(self@.bounds),
            );
        }
        self.clock = later(self.clock, now);
        let at = free_at(self.sends.as_slice(), account, self.clock, gap_floor(self.bounds));
        if at > self.clock {
            return at - now;
        }
        self.sends = put(self.sends.as_slice(), Turn { account, at });
        0
    }

    /// Notes that requests of `account` go at `now` without a turn: those
    /// made in the handler of a key press or a click itself, and none made
    /// after an answer. They are not held back, and the others keep their
    /// distance from them, those that ask later (TM-13, TM-14) and those
    /// whose wait ends (TM-21).
    ///
    /// - TM-22: the send is noted. No turn moves, the account's own
    ///   included.
    /// - TM-11, TM-20: as for [`TurnQueue::due`].
    pub fn sent(&mut self, now: u64, account: AcctId)
        ensures
            final(self)@ == spec_sent(old(self)@, now, account),
            // TM-11. The clock.
            now <= old(self)@.clock ==> final(self)@.clock == old(self)@.clock,
            now >= old(self)@.clock ==> final(self)@.clock == now,
            // TM-22. The send is noted, and nothing else changes.
            ({
                let before = old(self)@;
                let after = final(self)@;
                &&& after.turns == before.turns && after.bounds == before.bounds
                &&& noted(before.sends, after.sends, Turn { account, at: after.clock })
            }),
    {
        proof {
            use_type_invariant(&*self);
            lemma_sent(self@, now, account);
        }
        self.clock = later(self.clock, now);
        self.sends = put(self.sends.as_slice(), Turn { account, at: self.clock });
    }
}

/// The later of the queue's clock and `now`.
fn later(clock: u64, now: u64) -> (time: u64)
    ensures
        time == spec_call_time(clock, now),
{
    if now < clock {
        clock
    } else {
        now
    }
}

/// The least gap under `bounds`.
fn gap_floor(bounds: GapBounds) -> (floor: u32)
    ensures
        floor == spec_gap_floor(bounds),
{
    if bounds.min < FAN_OUT_MIN_GAP {
        FAN_OUT_MIN_GAP
    } else {
        bounds.min
    }
}

/// The turn of `account` among `turns` that has not passed at `time`.
fn own_turn(turns: &[Turn], account: AcctId, time: u64) -> (own: Option<u64>)
    ensures
        own == spec_own_turn(turns@, account, time),
{
    let mut own = None;
    let mut i: usize = 0;
    while i < turns.len()
        invariant
            i <= turns@.len(),
            own == spec_own_turn(turns@.take(i as int), account, time),
        decreases turns@.len() - i,
    {
        let turn = turns[i];
        proof {
            lemma_acct_id_is_its_number(turn.account, account);
            assert(turns@.take(i + 1).drop_last() =~= turns@.take(i as int));
        }
        if turn.account.raw() == account.raw() && turn.at >= time {
            own = Some(turn.at);
        }
        i += 1;
    }
    proof {
        assert(turns@.take(i as int) =~= turns@);
    }
    own
}

/// The first time from `time` on that lies `gap` after each of `marks` that
/// is not `account`'s.
fn free_at(marks: &[Turn], account: AcctId, time: u64, gap: u32) -> (at: u64)
    ensures
        at == spec_free_at(marks@, account, time, gap),
{
    let mut at = time;
    let mut i: usize = 0;
    while i < marks.len()
        invariant
            i <= marks@.len(),
            at == spec_free_at(marks@.take(i as int), account, time, gap),
        decreases marks@.len() - i,
    {
        let mark = marks[i];
        proof {
            lemma_acct_id_is_its_number(mark.account, account);
            assert(marks@.take(i + 1).drop_last() =~= marks@.take(i as int));
        }
        let clear = mark.at.saturating_add(u64::from(gap));
        if mark.account.raw() != account.raw() && clear > at {
            at = clear;
        }
        i += 1;
    }
    proof {
        assert(marks@.take(i as int) =~= marks@);
    }
    at
}

/// `marks` with `mark` in place of what its account had there.
fn put(marks: &[Turn], mark: Turn) -> (after: Vec<Turn>)
    ensures
        after@ == spec_put(marks@, mark),
{
    let ghost others = |held: Turn| held.account != mark.account;
    let mut after: Vec<Turn> = Vec::new();
    let mut i: usize = 0;
    while i < marks.len()
        invariant
            i <= marks@.len(),
            others == (|held: Turn| held.account != mark.account),
            after@ == marks@.take(i as int).filter(others),
        decreases marks@.len() - i,
    {
        let held = marks[i];
        proof {
            lemma_acct_id_is_its_number(held.account, mark.account);
            assert(marks@.take(i + 1) =~= marks@.take(i as int).push(held));
            marks@.take(i as int).lemma_filter_push(held, others);
        }
        if held.account.raw() != mark.account.raw() {
            after.push(held);
        }
        i += 1;
    }
    proof {
        assert(marks@.take(i as int) =~= marks@);
    }
    after.push(mark);
    after
}

/// An account and the number it is ranked by.
#[derive(Clone, Copy)]
struct Ranked {
    rank: u64,
    account: AcctId,
}

/// Decides one bounded delay from a seed the shell drew, in the unit of the
/// bounds.
///
/// - TM-1: with `lo <= hi` the delay is at least `lo` and at most `hi`. With
///   `lo > hi` it is `lo`.
/// - TM-4: the delay depends on the seed and the bounds alone.
/// - TM-5: the function has no precondition, never panics and never
///   overflows, whatever the bounds. It counts the delays within them in
///   `u64`: for the bounds 0 and `u32::MAX` there is one more than a `u32`
///   holds.
/// - TM-9: with `lo <= hi` the delay is `lo + seed mod (hi - lo + 1)`, so the
///   seed decides it, and every delay within the bounds is some seed's.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the remainder is at most `hi - lo`, which the proof shows"
)]
pub fn delay_in(seed: u64, lo: u32, hi: u32) -> (r: u32)
    ensures
        r == spec_delay_in(seed, lo, hi),
        // TM-1. Bounds.
        lo <= hi ==> lo <= r <= hi,
        // TM-1. Bounds the wrong way round have a fixed answer.
        lo > hi ==> r == lo,
        // TM-9. The seed picks the place within the bounds.
        lo <= hi ==> r - lo == seed as int % (hi - lo + 1),
{
    if lo > hi {
        return lo;
    }
    let span = u64::from(hi - lo) + 1;
    let offset = seed % span;
    lo + offset as u32
}

/// Decides how long one account's connect gate waits before it opens once the
/// Tor helper is ready again, in seconds, from a seed the shell drew for that
/// account and that opening. `max_secs` is the resolved
/// `privacy.timing.startup_delay_max_secs`.
///
/// TM-10: the wait is `delay_in(seed, 0, max_secs)`, the startup delay's
/// bounds, so at most `max_secs` seconds, and none when `max_secs` is 0. The
/// function has no precondition and never panics.
pub fn gate_open_delay(seed: u64, max_secs: u32) -> (secs: u32)
    ensures
        secs == spec_gate_open_delay(seed, max_secs),
        // TM-10. Within the startup delay's bounds.
        GATE_OPEN_DELAY_MIN_SECS <= secs <= max_secs,
        // TM-9, TM-10. The seed picks the second.
        secs as int == seed as int % (max_secs + 1),
{
    delay_in(seed, GATE_OPEN_DELAY_MIN_SECS, max_secs)
}

/// Decides the phase of a timer one account keeps, such as its weekly
/// rotation of a dehydrated device or its refresh of the server's facts,
/// from a seed the shell drew for that account and that timer, in the unit
/// of the period.
///
/// - TM-7: the phase is `seed mod period`, so at least 0 and less than the
///   period, and it depends on this seed and this period alone: no other
///   account's timer enters it. A period of 0 has the fixed answer 0.
/// - TM-5: the function has no precondition and never panics.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the remainder is less than the period, which the proof shows"
)]
pub fn phase_in(seed: u64, period: u32) -> (phase: u32)
    ensures
        phase == spec_phase_in(seed, period),
        // TM-7. Within the period.
        period > 0 ==> phase < period,
        period == 0 ==> phase == 0,
        // TM-7. The seed picks the phase.
        period > 0 ==> phase as int == seed as int % period as int,
{
    if period == 0 {
        return 0;
    }
    (seed % u64::from(period)) as u32
}

/// Whether `a` stands before `b` in the order.
fn precedes(a: Ranked, b: Ranked) -> (r: bool)
    ensures
        r == (ranked_key(a) < ranked_key(b)),
{
    proof {
        lemma_order_key(a.rank as int, a.account, b.rank as int, b.account);
    }
    a.rank < b.rank || (a.rank == b.rank && a.account.raw() < b.account.raw())
}

/// Whether an entry of `entries` has `account`.
fn is_entered(entries: &[Ranked], account: AcctId) -> (r: bool)
    ensures
        r == entered(entries@, account),
{
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|t: int| 0 <= t < i ==> (#[trigger] entries@[t]).account != account,
        decreases entries@.len() - i,
    {
        proof {
            lemma_acct_id_is_its_number(entries@[i as int].account, account);
        }
        if entries[i].account.raw() == account.raw() {
            return true;
        }
        i += 1;
    }
    false
}

/// The entry that stands first among those of `entries` whose account
/// `chosen` does not hold yet, if there is one.
fn next_entry(entries: &[Ranked], chosen: &[Ranked]) -> (best: Option<Ranked>)
    ensures
        match best {
            Some(best) => {
                &&& entries@.contains(best)
                &&& !entered(chosen@, best.account)
                &&& forall|t: int|
                    0 <= t < entries@.len() && !entered(chosen@, (#[trigger] entries@[t]).account)
                        ==> ranked_key(best) <= ranked_key(entries@[t])
            },
            None => forall|t: int|
                0 <= t < entries@.len() ==> entered(chosen@, (#[trigger] entries@[t]).account),
        },
{
    let mut best: Option<Ranked> = None;
    let mut j: usize = 0;
    while j < entries.len()
        invariant
            j <= entries@.len(),
            match best {
                Some(best) => {
                    &&& entries@.contains(best)
                    &&& !entered(chosen@, best.account)
                    &&& forall|t: int|
                        0 <= t < j && !entered(chosen@, (#[trigger] entries@[t]).account)
                            ==> ranked_key(best) <= ranked_key(entries@[t])
                },
                None => forall|t: int|
                    0 <= t < j ==> entered(chosen@, (#[trigger] entries@[t]).account),
            },
        decreases entries@.len() - j,
    {
        let entry = entries[j];
        if !is_entered(chosen, entry.account) {
            let better = match best {
                Some(held) => precedes(entry, held),
                None => true,
            };
            if better {
                best = Some(entry);
            }
        }
        j += 1;
    }
    best
}

/// Puts `entries` in order: each account once, with its least rank, by rank
/// and then by the account's number.
fn select(entries: &[Ranked]) -> (chosen: Vec<Ranked>)
    ensures
        selected(chosen@, entries@),
{
    let mut chosen: Vec<Ranked> = Vec::new();
    loop
        invariant
            forall|i: int|
                0 <= i < chosen@.len() ==> entries@.contains(#[trigger] chosen@[i]) && forall|
                    t: int,
                |
                    0 <= t < entries@.len() && (#[trigger] entries@[t]).account
                        == chosen@[i].account ==> chosen@[i].rank <= entries@[t].rank,
            forall|i: int, k: int|
                0 <= i < k < chosen@.len() ==> ranked_key(#[trigger] chosen@[i]) < ranked_key(
                    #[trigger] chosen@[k],
                ),
            forall|t: int|
                0 <= t < entries@.len() && !entered(chosen@, (#[trigger] entries@[t]).account)
                    ==> chosen@.len() == 0 || ranked_key(chosen@.last()) < ranked_key(entries@[t]),
        decreases
                (u64::MAX as int + 2) * raw_span() - (if chosen@.len() == 0 {
                    -1
                } else {
                    ranked_key(chosen@.last())
                }),
    {
        let ghost before = chosen@;
        let next = next_entry(entries, chosen.as_slice());
        if let Some(best) = next {
            proof {
                let after = before.push(best);
                let at = entries@.index_of(best);
                assert(entries@[at] == best);
                assert forall|t: int|
                    0 <= t < entries@.len() && (#[trigger] entries@[t]).account
                        == best.account implies best.rank <= entries@[t].rank by {
                    assert(ranked_key(best) <= ranked_key(entries@[t]));
                    lemma_order_key(
                        best.rank as int,
                        best.account,
                        entries@[t].rank as int,
                        entries@[t].account,
                    );
                }
                assert forall|i: int, k: int| 0 <= i < k < after.len() implies ranked_key(
                    #[trigger] after[i],
                ) < ranked_key(#[trigger] after[k]) by {
                    if k == before.len() && before.len() > 0 {
                        assert(ranked_key(before.last()) < ranked_key(entries@[at]));
                    }
                }
                assert forall|t: int|
                    0 <= t < entries@.len() && !entered(
                        after,
                        (#[trigger] entries@[t]).account,
                    ) implies ranked_key(after.last()) < ranked_key(entries@[t]) by {
                    let other = entries@[t];
                    assert(after[before.len() as int].account == best.account);
                    assert(other.account != best.account);
                    assert(!entered(before, other.account)) by {
                        if entered(before, other.account) {
                            let i = choose|i: int|
                                0 <= i < before.len() && (#[trigger] before[i]).account
                                    == other.account;
                            assert(after[i].account == other.account);
                        }
                    }
                    lemma_order_key(
                        best.rank as int,
                        best.account,
                        other.rank as int,
                        other.account,
                    );
                    assert(ranked_key(best) <= ranked_key(other));
                }
                lemma_order_key(best.rank as int, best.account, u64::MAX as int + 1, best.account);
                assert(ranked_key(best) < order_key(u64::MAX as int + 1, best.account));
                assert(order_key(u64::MAX as int + 1, best.account) < (u64::MAX as int + 2)
                    * raw_span()) by (nonlinear_arith)
                    requires
                        order_key(u64::MAX as int + 1, best.account) == (u64::MAX as int + 1)
                            * raw_span() + best.account.spec_raw() as int,
                        (best.account.spec_raw() as int) < raw_span(),
                ;
                assert(after.last() == best);
            }
            chosen.push(best);
        } else {
            proof {
                assert forall|i: int| 0 <= i < chosen@.len() implies least(
                    entries@,
                    (#[trigger] chosen@[i]).account,
                ) == Some(chosen@[i].rank) by {
                    let entry = chosen@[i];
                    let at = entries@.index_of(entry);
                    assert(entries@[at] == entry);
                    lemma_least(entries@, entry.account);
                }
            }
            return chosen;
        }
    }
}

/// Decides when each of several accounts starts, from one seed for each: at
/// application start, and when several paused accounts are resumed at once.
/// `max_secs` is the resolved `privacy.timing.startup_delay_max_secs`.
///
/// Every step is an account and its delay in seconds from now, and the steps
/// stand in the order the accounts start in. The delays are independent: two
/// accounts may get the same second.
///
/// - TM-1: every delay is `delay_in(seed, 0, max_secs)` for a seed drawn for
///   its account, so at most `max_secs`.
/// - TM-2: every account `draws` names has exactly one step, and no other
///   account has one.
/// - TM-4: the answer depends on which draws it is given, and not on the
///   order they are listed in.
/// - TM-5: the function has no precondition and never panics.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a rank is a delay of at most `max_secs`, which the proof shows"
)]
pub fn startup_schedule(draws: &[Draw], max_secs: u32) -> (steps: Vec<Step>)
    ensures
        startup_ok(steps@, draws@, max_secs),
{
    let mut ranked: Vec<Ranked> = Vec::new();
    let mut j: usize = 0;
    while j < draws.len()
        invariant
            j <= draws@.len(),
            ranked@ == startup_ranks(draws@, max_secs).subrange(0, j as int),
        decreases draws@.len() - j,
    {
        let draw = draws[j];
        ranked.push(
            Ranked { rank: u64::from(delay_in(draw.seed, 0, max_secs)), account: draw.account },
        );
        proof {
            let all = startup_ranks(draws@, max_secs);
            assert(ranked@ =~= all.subrange(0, j + 1));
        }
        j += 1;
    }
    let ghost entries = startup_ranks(draws@, max_secs);
    proof {
        assert(ranked@ =~= entries);
    }
    let chosen = select(ranked.as_slice());
    let mut steps: Vec<Step> = Vec::new();
    let mut i: usize = 0;
    while i < chosen.len()
        invariant
            i <= chosen@.len(),
            entries == startup_ranks(draws@, max_secs),
            selected(chosen@, entries),
            steps@.len() == i,
            forall|t: int|
                0 <= t < i ==> (#[trigger] steps@[t]).account == chosen@[t].account
                    && steps@[t].wait as int == chosen@[t].rank,
        decreases chosen@.len() - i,
    {
        let entry = chosen.as_slice()[i];
        proof {
            lemma_least(entries, entry.account);
        }
        steps.push(Step { account: entry.account, wait: entry.rank as u32 });
        i += 1;
    }
    proof {
        assert forall|t: int| 0 <= t < draws@.len() implies scheduled(
            steps@,
            (#[trigger] draws@[t]).account,
        ) by {
            assert(entries[t].account == draws@[t].account);
            let at = choose|at: int|
                0 <= at < chosen@.len() && (#[trigger] chosen@[at]).account == entries[t].account;
            assert(steps@[at].account == draws@[t].account);
        }
        assert forall|a: int, b: int| 0 <= a < b < steps@.len() implies start_key(
            #[trigger] steps@[a],
        ) < start_key(#[trigger] steps@[b]) by {
            assert(ranked_key(chosen@[a]) < ranked_key(chosen@[b]));
        }
    }
    steps
}

/// Decides the order and the gaps of an action several accounts take one
/// after another, from one seed for each: an action the user asked of all of
/// them, the halves of a mutual cross-verification, or their pending
/// settings-sync uploads.
///
/// The steps are run one at a time. Before each step, the first included,
/// the shell waits that step's `wait`, in the unit of the bounds, and then
/// lets its account act.
///
/// - TM-1: every gap is `delay_in(seed, lo, bounds.max)` for the least seed
///   drawn for its account, where `lo` is `bounds.min`, or one unit when
///   that is none. So a gap is at least `lo`, and at most `bounds.max` when
///   the bounds are the right way round.
/// - TM-2: every account `draws` names has exactly one step, and no other
///   account has one.
/// - TM-3: every gap is at least one unit, so each account acts later than
///   the one before it and no two act in the same instant.
/// - TM-4: the answer depends on which draws it is given, and not on the
///   order they are listed in. The accounts stand in the order of their
///   seeds.
/// - TM-5: the function has no precondition and never panics.
pub fn fan_out_schedule(draws: &[Draw], bounds: GapBounds) -> (steps: Vec<Step>)
    ensures
        fan_out_ok(steps@, draws@, bounds),
{
    let mut ranked: Vec<Ranked> = Vec::new();
    let mut j: usize = 0;
    while j < draws.len()
        invariant
            j <= draws@.len(),
            ranked@ == fan_out_ranks(draws@).subrange(0, j as int),
        decreases draws@.len() - j,
    {
        let draw = draws[j];
        ranked.push(Ranked { rank: draw.seed, account: draw.account });
        proof {
            let all = fan_out_ranks(draws@);
            assert(ranked@ =~= all.subrange(0, j + 1));
        }
        j += 1;
    }
    let ghost entries = fan_out_ranks(draws@);
    proof {
        assert(ranked@ =~= entries);
    }
    let chosen = select(ranked.as_slice());
    let floor = if bounds.min < FAN_OUT_MIN_GAP {
        FAN_OUT_MIN_GAP
    } else {
        bounds.min
    };
    let mut steps: Vec<Step> = Vec::new();
    let mut i: usize = 0;
    while i < chosen.len()
        invariant
            i <= chosen@.len(),
            floor == spec_gap_floor(bounds),
            steps@.len() == i,
            forall|t: int|
                0 <= t < i ==> (#[trigger] steps@[t]).account == chosen@[t].account
                    && steps@[t].wait == spec_gap(chosen@[t].rank, bounds),
        decreases chosen@.len() - i,
    {
        let entry = chosen.as_slice()[i];
        steps.push(Step { account: entry.account, wait: delay_in(entry.rank, floor, bounds.max) });
        i += 1;
    }
    proof {
        assert forall|t: int| 0 <= t < draws@.len() implies scheduled(
            steps@,
            (#[trigger] draws@[t]).account,
        ) by {
            assert(entries[t].account == draws@[t].account);
            let at = choose|at: int|
                0 <= at < chosen@.len() && (#[trigger] chosen@[at]).account == entries[t].account;
            assert(steps@[at].account == draws@[t].account);
        }
        assert forall|a: int, b: int| 0 <= a < b < steps@.len() implies fan_out_key(
            draws@,
            (#[trigger] steps@[a]).account,
        ) < fan_out_key(draws@, (#[trigger] steps@[b]).account) by {
            assert(ranked_key(chosen@[a]) < ranked_key(chosen@[b]));
        }
    }
    steps
}

/// What the least rank of an account is: none when no entry has the account,
/// and otherwise the rank of one of its entries that none of them is below.
proof fn lemma_least(entries: Seq<Ranked>, account: AcctId)
    ensures
        match least(entries, account) {
            Some(rank) => {
                &&& exists|j: int|
                    0 <= j < entries.len() && (#[trigger] entries[j]).account == account
                        && entries[j].rank == rank
                &&& forall|j: int|
                    0 <= j < entries.len() && (#[trigger] entries[j]).account == account ==> rank
                        <= entries[j].rank
            },
            None => forall|j: int|
                0 <= j < entries.len() ==> (#[trigger] entries[j]).account != account,
        },
    decreases entries.len(),
{
    if entries.len() > 0 {
        let front = entries.drop_last();
        let last = entries.last();
        lemma_least(front, account);
        assert forall|j: int| 0 <= j < front.len() implies front[j] == entries[j] by {}
        match least(front, account) {
            Some(rank) => {
                let j = choose|j: int|
                    0 <= j < front.len() && (#[trigger] front[j]).account == account
                        && front[j].rank == rank;
                assert(entries[j].account == account && entries[j].rank == rank);
                if last.account == account && last.rank < rank {
                    assert(entries[entries.len() - 1] == last);
                }
                assert forall|t: int|
                    0 <= t < entries.len() && (#[trigger] entries[t]).account
                        == account implies least(entries, account)->0 <= entries[t].rank by {
                    if t < front.len() {
                        assert(front[t].account == account);
                    }
                }
            },
            None => {
                if last.account == account {
                    assert(entries[entries.len() - 1] == last);
                    assert forall|t: int|
                        0 <= t < entries.len() && (#[trigger] entries[t]).account
                            == account implies last.rank <= entries[t].rank by {
                        if t < front.len() {
                            assert(front[t].account != account);
                        }
                    }
                } else {
                    assert forall|t: int| 0 <= t < entries.len() implies (
                    #[trigger] entries[t]).account != account by {
                        if t < front.len() {
                            assert(front[t].account != account);
                        }
                    }
                }
            },
        }
    }
}

/// The least rank of an account depends on which entries a list holds, and
/// not on their order.
proof fn lemma_least_of_the_same_entries(a: Seq<Ranked>, b: Seq<Ranked>, account: AcctId)
    requires
        forall|entry: Ranked| a.contains(entry) <==> b.contains(entry),
    ensures
        least(a, account) == least(b, account),
{
    lemma_least(a, account);
    lemma_least(b, account);
    match least(a, account) {
        Some(rank) => {
            let j = choose|j: int|
                0 <= j < a.len() && (#[trigger] a[j]).account == account && a[j].rank == rank;
            assert(a.contains(a[j]));
            let k = b.index_of(a[j]);
            assert(b[k].account == account);
            let other = least(b, account)->0;
            let k2 = choose|k2: int|
                0 <= k2 < b.len() && (#[trigger] b[k2]).account == account && b[k2].rank == other;
            assert(b.contains(b[k2]));
            let j2 = a.index_of(b[k2]);
            assert(a[j2].account == account);
        },
        None => {
            if least(b, account) is Some {
                let other = least(b, account)->0;
                let k = choose|k: int|
                    0 <= k < b.len() && (#[trigger] b[k]).account == account && b[k].rank == other;
                assert(b.contains(b[k]));
                let j = a.index_of(b[k]);
                assert(a[j].account == account);
            }
        },
    }
}

/// How two places in the order compare: by the ranks, and by the accounts'
/// numbers when the ranks are the same. Two places are the same only when
/// the rank and the account are.
proof fn lemma_order_key(rank: int, account: AcctId, other_rank: int, other: AcctId)
    ensures
        order_key(rank, account) < order_key(other_rank, other) <==> rank < other_rank || (rank
            == other_rank && account.spec_raw() < other.spec_raw()),
        order_key(rank, account) == order_key(other_rank, other) <==> rank == other_rank && account
            == other,
{
    let span = raw_span();
    let low = account.spec_raw() as int;
    let other_low = other.spec_raw() as int;
    lemma_acct_id_is_its_number(account, other);
    assert(rank < other_rank ==> rank * span + low < other_rank * span + other_low)
        by (nonlinear_arith)
        requires
            0 <= low < span,
            0 <= other_low < span,
    ;
    assert(other_rank < rank ==> other_rank * span + other_low < rank * span + low)
        by (nonlinear_arith)
        requires
            0 <= low < span,
            0 <= other_low < span,
    ;
}

/// Two lists that stand in one strict order and hold the same things agree
/// on their first `n` places.
proof fn lemma_ordered_lists_agree_so_far<A>(a: Seq<A>, b: Seq<A>, key: spec_fn(A) -> int, n: int)
    requires
        forall|i: int, k: int| 0 <= i < k < a.len() ==> key(#[trigger] a[i]) < key(#[trigger] a[k]),
        forall|i: int, k: int| 0 <= i < k < b.len() ==> key(#[trigger] b[i]) < key(#[trigger] b[k]),
        forall|i: int| 0 <= i < a.len() ==> b.contains(#[trigger] a[i]),
        forall|k: int| 0 <= k < b.len() ==> a.contains(#[trigger] b[k]),
        0 <= n <= a.len(),
    ensures
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> #[trigger] a[i] == b[i],
    decreases n,
{
    if n > 0 {
        let at = n - 1;
        lemma_ordered_lists_agree_so_far(a, b, key, at);
        // Where `a[at]` stands in `b`: not before `at`, where `b` is `a`.
        assert(b.contains(a[at]));
        let k = b.index_of(a[at]);
        if k < at {
            assert(a[k] == b[k]);
            assert(key(a[k]) < key(a[at]));
        }
        // Where `b[at]` stands in `a`: not before `at` either.

        assert(a.contains(b[at]));
        let m = a.index_of(b[at]);
        if m < at {
            assert(a[m] == b[m]);
            assert(key(b[m]) < key(b[at]));
        }
        if k > at {
            assert(key(b[at]) < key(b[k]));
            if m > at {
                assert(key(a[at]) < key(a[m]));
            }
        }
    }
}

/// Two lists that stand in one strict order and hold the same things are the
/// same list.
proof fn lemma_ordered_lists_agree<A>(a: Seq<A>, b: Seq<A>, key: spec_fn(A) -> int)
    requires
        forall|i: int, k: int| 0 <= i < k < a.len() ==> key(#[trigger] a[i]) < key(#[trigger] a[k]),
        forall|i: int, k: int| 0 <= i < k < b.len() ==> key(#[trigger] b[i]) < key(#[trigger] b[k]),
        forall|i: int| 0 <= i < a.len() ==> b.contains(#[trigger] a[i]),
        forall|k: int| 0 <= k < b.len() ==> a.contains(#[trigger] b[k]),
    ensures
        a == b,
{
    lemma_ordered_lists_agree_so_far(a, b, key, a.len() as int);
    lemma_ordered_lists_agree_so_far(b, a, key, b.len() as int);
    assert(a =~= b);
}

/// TM-1. Bounds: a delay lies within its bounds, both included. Bounds given
/// the wrong way round have the fixed answer `lo`.
pub proof fn lemma_tm1_delay_is_within_its_bounds(seed: u64, lo: u32, hi: u32)
    ensures
        lo <= hi ==> lo <= spec_delay_in(seed, lo, hi) <= hi,
        lo > hi ==> spec_delay_in(seed, lo, hi) == lo,
{
}

/// TM-9. A delay is `lo + seed mod (hi - lo + 1)`: the seed's remainder
/// modulo the number of delays within the bounds, counted from `lo`.
pub proof fn lemma_tm9_delay_is_the_seed_modulo_the_span(seed: u64, lo: u32, hi: u32)
    requires
        lo <= hi,
    ensures
        spec_span(lo, hi) == hi - lo + 1,
        spec_delay_in(seed, lo, hi) == lo + seed as int % (hi - lo + 1),
{
}

/// TM-9. Every delay within the bounds is some seed's: the seed `delay - lo`
/// gets `delay`. So no delay within the bounds is left out, and a function
/// that always answered `lo` would not do.
pub proof fn lemma_tm9_every_delay_within_the_bounds_is_reached(lo: u32, hi: u32, delay: u32)
    requires
        lo <= delay <= hi,
    ensures
        spec_delay_in((delay - lo) as u64, lo, hi) == delay,
{
    lemma_small_mod((delay - lo) as nat, spec_span(lo, hi) as nat);
}

/// TM-9. Two seeds get the same delay exactly when they differ by a multiple
/// of the number of delays within the bounds. So each delay belongs to every
/// `hi - lo + 1`-th seed, and seeds drawn evenly give delays spread evenly,
/// up to what is left over at the end of the seeds' range.
pub proof fn lemma_tm9_same_delay_exactly_a_multiple_of_the_span_apart(
    a: u64,
    b: u64,
    lo: u32,
    hi: u32,
)
    requires
        lo <= hi,
    ensures
        spec_delay_in(a, lo, hi) == spec_delay_in(b, lo, hi) <==> (a - b) % (hi - lo + 1) == 0,
{
    lemma_mod_equivalence(a as int, b as int, spec_span(lo, hi));
}

/// TM-9. Two different seeds fewer than `hi - lo + 1` apart get different
/// delays: any run of that many seeds in a row gets every delay within the
/// bounds exactly once.
pub proof fn lemma_tm9_near_seeds_get_different_delays(a: u64, b: u64, lo: u32, hi: u32)
    requires
        lo <= hi,
        a < b,
        b - a <= hi - lo,
    ensures
        spec_delay_in(a, lo, hi) != spec_delay_in(b, lo, hi),
{
    lemma_tm9_same_delay_exactly_a_multiple_of_the_span_apart(b, a, lo, hi);
    lemma_small_mod((b - a) as nat, spec_span(lo, hi) as nat);
}

/// TM-10. A connect gate opens within the startup delay's bounds: its wait is
/// `delay_in(seed, 0, max_secs)`, at most `max_secs` seconds, and none when
/// `max_secs` is 0. Every whole second from none to `max_secs` is some seed's
/// wait.
pub proof fn lemma_tm10_gate_opens_within_the_startup_bounds(seed: u64, max_secs: u32)
    ensures
        spec_gate_open_delay(seed, max_secs) == spec_delay_in(
            seed,
            GATE_OPEN_DELAY_MIN_SECS,
            max_secs,
        ),
        GATE_OPEN_DELAY_MIN_SECS == 0,
        spec_gate_open_delay(seed, max_secs) <= max_secs,
        spec_gate_open_delay(seed, 0) == 0,
        forall|secs: u32|
            secs <= max_secs ==> #[trigger] spec_gate_open_delay(secs as u64, max_secs) == secs,
{
    assert forall|secs: u32| secs <= max_secs implies #[trigger] spec_gate_open_delay(
        secs as u64,
        max_secs,
    ) == secs by {
        lemma_tm9_every_delay_within_the_bounds_is_reached(
            GATE_OPEN_DELAY_MIN_SECS,
            max_secs,
            secs,
        );
    }
}

/// TM-7. Phases: a phase is the seed's remainder modulo the period, so it
/// lies from 0 up to the period and is never the period, it is a function of
/// its own seed and period alone, and with a period above 0 it is the delay
/// `delay_in(seed, 0, period - 1)`. A period of 0 has the phase 0.
pub proof fn lemma_tm7_phase_is_within_its_period(seed: u64, period: u32)
    ensures
        period > 0 ==> spec_phase_in(seed, period) < period,
        period > 0 ==> spec_phase_in(seed, period) as int == seed as int % period as int,
        period > 0 ==> spec_phase_in(seed, period) == spec_delay_in(seed, 0, (period - 1) as u32),
        period == 0 ==> spec_phase_in(seed, period) == 0,
{
}

/// TM-7. Every phase of a period is some seed's: the seed `phase` gets
/// `phase`. So a timer's phases are not bunched at the start of the period.
pub proof fn lemma_tm7_every_phase_is_reached(period: u32, phase: u32)
    requires
        phase < period,
    ensures
        spec_phase_in(phase as u64, period) == phase,
{
    lemma_small_mod(phase as nat, period as nat);
}

/// TM-1. Bounds of a start: every delay of a start is at most `max_secs`.
pub proof fn lemma_tm1_start_delays_are_within_bounds(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    max_secs: u32,
)
    requires
        startup_ok(steps, draws, max_secs),
    ensures
        forall|i: int| 0 <= i < steps.len() ==> (#[trigger] steps[i]).wait <= max_secs,
{
    assert forall|i: int| 0 <= i < steps.len() implies (#[trigger] steps[i]).wait <= max_secs by {
        lemma_start_delay(draws, steps[i].account, max_secs);
    }
}

/// What the start delay of an account is: none when `draws` does not name it,
/// and otherwise the delay of one of its seeds that none of them is below.
proof fn lemma_start_delay(draws: Seq<Draw>, account: AcctId, max_secs: u32)
    ensures
        match spec_start_delay(draws, account, max_secs) {
            Some(delay) => {
                &&& exists|j: int|
                    0 <= j < draws.len() && (#[trigger] draws[j]).account == account && delay
                        == spec_delay_in(draws[j].seed, 0, max_secs)
                &&& forall|j: int|
                    0 <= j < draws.len() && (#[trigger] draws[j]).account == account ==> delay
                        <= spec_delay_in(draws[j].seed, 0, max_secs)
                &&& delay <= max_secs
            },
            None => !drawn(draws, account),
        },
{
    let entries = startup_ranks(draws, max_secs);
    lemma_least(entries, account);
    match least(entries, account) {
        Some(rank) => {
            let j = choose|j: int|
                0 <= j < entries.len() && (#[trigger] entries[j]).account == account
                    && entries[j].rank == rank;
            assert(draws[j].account == account);
            assert forall|t: int|
                0 <= t < draws.len() && (#[trigger] draws[t]).account == account implies rank
                <= spec_delay_in(draws[t].seed, 0, max_secs) by {
                assert(entries[t].account == account);
            }
        },
        None => {
            assert forall|t: int| 0 <= t < draws.len() implies (#[trigger] draws[t]).account
                != account by {
                assert(entries[t].account != account);
            }
        },
    }
}

/// TM-2. Permutation, for a start: every step's account is one `draws`
/// names, every account `draws` names has a step, and no account has two.
pub proof fn lemma_tm2_a_start_lists_each_account_once(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    max_secs: u32,
)
    requires
        startup_ok(steps, draws, max_secs),
    ensures
        forall|i: int| 0 <= i < steps.len() ==> drawn(draws, (#[trigger] steps[i]).account),
        forall|j: int| 0 <= j < draws.len() ==> scheduled(steps, (#[trigger] draws[j]).account),
        forall|i: int, k: int|
            0 <= i < k < steps.len() ==> (#[trigger] steps[i]).account != (
            #[trigger] steps[k]).account,
{
    assert forall|i: int| 0 <= i < steps.len() implies drawn(
        draws,
        (#[trigger] steps[i]).account,
    ) by {
        lemma_start_delay(draws, steps[i].account, max_secs);
    }
    assert forall|i: int, k: int| 0 <= i < k < steps.len() implies (#[trigger] steps[i]).account
        != (#[trigger] steps[k]).account by {
        assert(start_key(steps[i]) < start_key(steps[k]));
        lemma_start_delay(draws, steps[i].account, max_secs);
        lemma_start_delay(draws, steps[k].account, max_secs);
    }
}

/// TM-9, for a start: the delay of an account is
/// `delay_in(seed, 0, max_secs)` for a seed drawn for that account, the least
/// such delay when it has several draws. So an account's delay is a function
/// of its own seeds, and of no other account's.
pub proof fn lemma_tm9_a_start_delay_comes_from_the_accounts_own_seed(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    max_secs: u32,
    i: int,
)
    requires
        startup_ok(steps, draws, max_secs),
        0 <= i < steps.len(),
    ensures
        exists|j: int|
            0 <= j < draws.len() && (#[trigger] draws[j]).account == steps[i].account
                && steps[i].wait == spec_delay_in(draws[j].seed, 0, max_secs),
        forall|j: int|
            0 <= j < draws.len() && (#[trigger] draws[j]).account == steps[i].account
                ==> steps[i].wait <= spec_delay_in(draws[j].seed, 0, max_secs),
{
    lemma_start_delay(draws, steps[i].account, max_secs);
}

/// The start delay of an account depends on which draws a list holds.
proof fn lemma_start_delay_of_the_same_draws(
    a: Seq<Draw>,
    b: Seq<Draw>,
    account: AcctId,
    max_secs: u32,
)
    requires
        same_draws(a, b),
    ensures
        spec_start_delay(a, account, max_secs) == spec_start_delay(b, account, max_secs),
        drawn(a, account) == drawn(b, account),
{
    let ea = startup_ranks(a, max_secs);
    let eb = startup_ranks(b, max_secs);
    assert forall|entry: Ranked| ea.contains(entry) <==> eb.contains(entry) by {
        if ea.contains(entry) {
            let j = ea.index_of(entry);
            assert(a.contains(a[j]));
            let k = b.index_of(a[j]);
            assert(eb[k] == entry);
        }
        if eb.contains(entry) {
            let k = eb.index_of(entry);
            assert(b.contains(b[k]));
            let j = a.index_of(b[k]);
            assert(ea[j] == entry);
        }
    }
    lemma_least_of_the_same_entries(ea, eb, account);
    lemma_start_delay(a, account, max_secs);
    lemma_start_delay(b, account, max_secs);
}

/// TM-4. Determinism, for a start: the schedule is a function of the draws
/// it is given and of the bound, whatever order the draws are listed in.
/// Two starts of lists that hold the same draws are the same schedule.
pub proof fn lemma_tm4_a_start_depends_on_the_draws_alone(
    first: Seq<Step>,
    second: Seq<Step>,
    a: Seq<Draw>,
    b: Seq<Draw>,
    max_secs: u32,
)
    requires
        startup_ok(first, a, max_secs),
        startup_ok(second, b, max_secs),
        same_draws(a, b),
    ensures
        first == second,
{
    assert forall|i: int| 0 <= i < first.len() implies second.contains(#[trigger] first[i]) by {
        let step = first[i];
        lemma_start_delay_of_the_same_draws(a, b, step.account, max_secs);
        lemma_start_delay(a, step.account, max_secs);
        let j = choose|j: int| 0 <= j < b.len() && (#[trigger] b[j]).account == step.account;
        let k = choose|k: int|
            0 <= k < second.len() && (#[trigger] second[k]).account == b[j].account;
        assert(second[k] == step);
    }
    assert forall|k: int| 0 <= k < second.len() implies first.contains(#[trigger] second[k]) by {
        let step = second[k];
        lemma_start_delay_of_the_same_draws(a, b, step.account, max_secs);
        lemma_start_delay(b, step.account, max_secs);
        let j = choose|j: int| 0 <= j < a.len() && (#[trigger] a[j]).account == step.account;
        let i = choose|i: int|
            0 <= i < first.len() && (#[trigger] first[i]).account == a[j].account;
        assert(first[i] == step);
    }
    lemma_ordered_lists_agree(first, second, |step: Step| start_key(step));
}

/// What the seed that counts for an account in a fan-out is: none when
/// `draws` does not name the account, and otherwise the least seed drawn for
/// it.
proof fn lemma_fan_out_seed(draws: Seq<Draw>, account: AcctId)
    ensures
        match spec_fan_out_seed(draws, account) {
            Some(seed) => {
                &&& exists|j: int|
                    0 <= j < draws.len() && (#[trigger] draws[j]).account == account
                        && draws[j].seed == seed
                &&& forall|j: int|
                    0 <= j < draws.len() && (#[trigger] draws[j]).account == account ==> seed
                        <= draws[j].seed
            },
            None => !drawn(draws, account),
        },
{
    let entries = fan_out_ranks(draws);
    lemma_least(entries, account);
    match least(entries, account) {
        Some(rank) => {
            let j = choose|j: int|
                0 <= j < entries.len() && (#[trigger] entries[j]).account == account
                    && entries[j].rank == rank;
            assert(draws[j].account == account);
            assert forall|t: int|
                0 <= t < draws.len() && (#[trigger] draws[t]).account == account implies rank
                <= draws[t].seed by {
                assert(entries[t].account == account);
            }
        },
        None => {
            assert forall|t: int| 0 <= t < draws.len() implies (#[trigger] draws[t]).account
                != account by {
                assert(entries[t].account != account);
            }
        },
    }
}

/// TM-1. Bounds of a fan-out: every gap is at least the least gap, which is
/// `bounds.min` or one unit when that is none, and at most `bounds.max` when
/// the least gap is. Bounds the wrong way round give the least gap.
pub proof fn lemma_tm1_gaps_are_within_bounds(steps: Seq<Step>, draws: Seq<Draw>, bounds: GapBounds)
    requires
        fan_out_ok(steps, draws, bounds),
    ensures
        spec_gap_floor(bounds) >= FAN_OUT_MIN_GAP,
        spec_gap_floor(bounds) >= bounds.min,
        forall|i: int|
            0 <= i < steps.len() ==> spec_gap_floor(bounds) <= (#[trigger] steps[i]).wait,
        forall|i: int|
            0 <= i < steps.len() && spec_gap_floor(bounds) <= bounds.max ==> (
            #[trigger] steps[i]).wait <= bounds.max,
        forall|i: int|
            0 <= i < steps.len() && spec_gap_floor(bounds) > bounds.max ==> (
            #[trigger] steps[i]).wait == spec_gap_floor(bounds),
{
}

/// TM-2. Permutation, for a fan-out: every step's account is one `draws`
/// names, every account `draws` names has a step, and no account has two.
pub proof fn lemma_tm2_a_fan_out_lists_each_account_once(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    bounds: GapBounds,
)
    requires
        fan_out_ok(steps, draws, bounds),
    ensures
        forall|i: int| 0 <= i < steps.len() ==> drawn(draws, (#[trigger] steps[i]).account),
        forall|j: int| 0 <= j < draws.len() ==> scheduled(steps, (#[trigger] draws[j]).account),
        forall|i: int, k: int|
            0 <= i < k < steps.len() ==> (#[trigger] steps[i]).account != (
            #[trigger] steps[k]).account,
{
    assert forall|i: int| 0 <= i < steps.len() implies drawn(
        draws,
        (#[trigger] steps[i]).account,
    ) by {
        lemma_fan_out_seed(draws, steps[i].account);
    }
    assert forall|i: int, k: int| 0 <= i < k < steps.len() implies (#[trigger] steps[i]).account
        != (#[trigger] steps[k]).account by {
        assert(fan_out_key(draws, steps[i].account) < fan_out_key(draws, steps[k].account));
    }
}

/// TM-3. Separation: in a fan-out, a later step acts later than an earlier
/// one by at least the least gap for every step between them, the later one
/// included. The least gap is at least one unit, so no two accounts act in
/// the same instant, consecutive or not.
pub proof fn lemma_tm3_fan_out_steps_are_apart(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    bounds: GapBounds,
    i: int,
    k: int,
)
    requires
        fan_out_ok(steps, draws, bounds),
        0 <= i < k < steps.len(),
    ensures
        spec_time(steps, k) - spec_time(steps, i) >= (k - i) * spec_gap_floor(bounds),
        spec_time(steps, k) > spec_time(steps, i),
    decreases k - i,
{
    let floor = spec_gap_floor(bounds) as int;
    lemma_tm1_gaps_are_within_bounds(steps, draws, bounds);
    assert(steps[k].wait >= floor);
    assert(spec_time(steps, k) == spec_time(steps, k - 1) + steps[k].wait);
    let count = k - i;
    let before = spec_time(steps, k - 1) - spec_time(steps, i);
    if k - 1 > i {
        lemma_tm3_fan_out_steps_are_apart(steps, draws, bounds, i, k - 1);
        assert(k - 1 - i == count - 1);
        assert(before >= (count - 1) * floor);
    } else {
        assert(before == 0);
        assert((count - 1) * floor == 0) by (nonlinear_arith)
            requires
                count - 1 == 0,
        ;
    }
    lemma_one_more_gap(before, steps[k].wait as int, count, floor);
}

/// One more gap of at least `floor` after `count - 1` of them.
proof fn lemma_one_more_gap(before: int, gap: int, count: int, floor: int)
    requires
        count >= 1,
        floor >= 1,
        gap >= floor,
        before >= (count - 1) * floor,
    ensures
        before + gap >= count * floor,
        count * floor >= 1,
{
    assert(count * floor == (count - 1) * floor + floor) by (nonlinear_arith);
    assert((count - 1) * floor >= 0) by (nonlinear_arith)
        requires
            count >= 1,
            floor >= 1,
    ;
}

/// TM-9, for a fan-out: the gap before an account is
/// `delay_in(seed, lo, bounds.max)` for the least seed drawn for that
/// account, where `lo` is the least gap. So the gap before an account is a
/// function of its own seeds, and of no other account's.
pub proof fn lemma_tm9_a_gap_comes_from_the_accounts_own_seed(
    steps: Seq<Step>,
    draws: Seq<Draw>,
    bounds: GapBounds,
    i: int,
)
    requires
        fan_out_ok(steps, draws, bounds),
        0 <= i < steps.len(),
    ensures
        exists|j: int|
            0 <= j < draws.len() && (#[trigger] draws[j]).account == steps[i].account
                && steps[i].wait == spec_delay_in(draws[j].seed, spec_gap_floor(bounds), bounds.max)
                && forall|t: int|
                0 <= t < draws.len() && (#[trigger] draws[t]).account == steps[i].account
                    ==> draws[j].seed <= draws[t].seed,
{
    lemma_fan_out_seed(draws, steps[i].account);
    let seed = spec_fan_out_seed(draws, steps[i].account)->0;
    let j = choose|j: int|
        0 <= j < draws.len() && (#[trigger] draws[j]).account == steps[i].account && draws[j].seed
            == seed;
    assert(draws[j].account == steps[i].account && steps[i].wait == spec_delay_in(
        draws[j].seed,
        spec_gap_floor(bounds),
        bounds.max,
    ));
}

/// The seed that counts for an account depends on which draws a list holds.
proof fn lemma_fan_out_seed_of_the_same_draws(a: Seq<Draw>, b: Seq<Draw>, account: AcctId)
    requires
        same_draws(a, b),
    ensures
        spec_fan_out_seed(a, account) == spec_fan_out_seed(b, account),
        drawn(a, account) == drawn(b, account),
{
    let ea = fan_out_ranks(a);
    let eb = fan_out_ranks(b);
    assert forall|entry: Ranked| ea.contains(entry) <==> eb.contains(entry) by {
        if ea.contains(entry) {
            let j = ea.index_of(entry);
            assert(a.contains(a[j]));
            let k = b.index_of(a[j]);
            assert(eb[k] == entry);
        }
        if eb.contains(entry) {
            let k = eb.index_of(entry);
            assert(b.contains(b[k]));
            let j = a.index_of(b[k]);
            assert(ea[j] == entry);
        }
    }
    lemma_least_of_the_same_entries(ea, eb, account);
    lemma_fan_out_seed(a, account);
    lemma_fan_out_seed(b, account);
}

/// TM-4. Determinism, for a fan-out: the schedule is a function of the draws
/// it is given and of the bounds, whatever order the draws are listed in.
/// Two fan-outs of lists that hold the same draws are the same schedule.
pub proof fn lemma_tm4_a_fan_out_depends_on_the_draws_alone(
    first: Seq<Step>,
    second: Seq<Step>,
    a: Seq<Draw>,
    b: Seq<Draw>,
    bounds: GapBounds,
)
    requires
        fan_out_ok(first, a, bounds),
        fan_out_ok(second, b, bounds),
        same_draws(a, b),
    ensures
        first == second,
{
    assert forall|account: AcctId|
        spec_fan_out_seed(a, account) == spec_fan_out_seed(b, account) by {
        lemma_fan_out_seed_of_the_same_draws(a, b, account);
    }
    assert forall|i: int| 0 <= i < first.len() implies second.contains(#[trigger] first[i]) by {
        let step = first[i];
        lemma_fan_out_seed_of_the_same_draws(a, b, step.account);
        lemma_fan_out_seed(a, step.account);
        let j = choose|j: int| 0 <= j < b.len() && (#[trigger] b[j]).account == step.account;
        let k = choose|k: int|
            0 <= k < second.len() && (#[trigger] second[k]).account == b[j].account;
        assert(second[k] == step);
    }
    assert forall|k: int| 0 <= k < second.len() implies first.contains(#[trigger] second[k]) by {
        let step = second[k];
        lemma_fan_out_seed_of_the_same_draws(a, b, step.account);
        lemma_fan_out_seed(b, step.account);
        let j = choose|j: int| 0 <= j < a.len() && (#[trigger] a[j]).account == step.account;
        let i = choose|i: int|
            0 <= i < first.len() && (#[trigger] first[i]).account == a[j].account;
        assert(first[i] == step);
    }
    lemma_ordered_lists_agree(first, second, |step: Step| fan_out_key(a, step.account));
}

/// TM-14. The least and the greatest gap in values: the bounds as given;
/// one unit in place of none; and bounds the wrong way round.
pub proof fn lemma_tm14_gaps_in_values()
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            &&& spec_gap_floor(bounds) == 1000 && spec_gap_most(bounds) == 5000
            &&& spec_gap(0, bounds) == 1000 && spec_gap(4000, bounds) == 5000 && spec_gap(
                4001,
                bounds,
            ) == 1000
        }),
        ({
            let bounds = GapBounds { min: 0, max: 5 };
            spec_gap_floor(bounds) == 1 && spec_gap_most(bounds) == 5
        }),
        ({
            let bounds = GapBounds { min: 0, max: 0 };
            spec_gap_floor(bounds) == 1 && spec_gap_most(bounds) == 1
        }),
        ({
            let bounds = GapBounds { min: 7, max: 3 };
            spec_gap_floor(bounds) == 7 && spec_gap_most(bounds) == 7
        }),
{
}

/// What [`spec_free_at`] answers, by the marks: no time before `time`; clear
/// of every other account's mark, or the last time of a `u64`; and `time`, or
/// `gap` after such a mark and no later.
proof fn lemma_free_at(marks: Seq<Turn>, account: AcctId, time: u64, gap: u32)
    ensures
        ({
            let at = spec_free_at(marks, account, time, gap);
            &&& at >= time
            &&& at == u64::MAX || clear(marks, account, gap, at as int)
            &&& at == time || !clear(marks, account, gap, at - 1)
        }),
    decreases marks.len(),
{
    if marks.len() > 0 {
        let rest = marks.drop_last();
        let last = marks.len() - 1;
        lemma_free_at(rest, account, time, gap);
        let before = spec_free_at(rest, account, time, gap);
        assert forall|i: int|
            clear(rest, account, gap, before as int) && 0 <= i < last && (
            #[trigger] marks[i]).account != account implies marks[i].at + gap <= before by {
            assert(rest[i] == marks[i]);
        }
    }
}

/// The marks of two lists one after the other.
proof fn lemma_free_at_of_both(
    turns: Seq<Turn>,
    sends: Seq<Turn>,
    account: AcctId,
    time: u64,
    gap: u32,
)
    ensures
        spec_free_at(turns + sends, account, time, gap) == spec_free_at(
            sends,
            account,
            spec_free_at(turns, account, time, gap),
            gap,
        ),
    decreases sends.len(),
{
    if sends.len() > 0 {
        assert((turns + sends).drop_last() =~= turns + sends.drop_last());
        lemma_free_at_of_both(turns, sends.drop_last(), account, time, gap);
    }
}

/// What [`spec_own_turn`] answers, by the turns: with one an account, the one
/// that has not passed.
proof fn lemma_own_turn(turns: Seq<Turn>, account: AcctId, time: u64)
    ensures
        match spec_own_turn(turns, account, time) {
            Some(at) => at >= time && turns.contains(Turn { account, at }),
            None => forall|i: int|
                0 <= i < turns.len() && (#[trigger] turns[i]).account == account ==> turns[i].at
                    < time,
        },
        one_each(turns) ==> forall|i: int|
            0 <= i < turns.len() && (#[trigger] turns[i]).account == account && turns[i].at >= time
                ==> spec_own_turn(turns, account, time) == Some(turns[i].at),
    decreases turns.len(),
{
    if turns.len() > 0 {
        let rest = turns.drop_last();
        lemma_own_turn(rest, account, time);
        assert forall|i: int| 0 <= i < rest.len() implies #[trigger] turns[i] == rest[i] by {}
    }
}

/// Whether no account has two of `marks`.
spec fn one_each(marks: Seq<Turn>) -> bool {
    forall|i: int, k: int|
        0 <= i < k < marks.len() ==> (#[trigger] marks[i]).account != (#[trigger] marks[k]).account
}

/// A list without a mark of `account`: every mark is another's.
proof fn lemma_all_others(marks: Seq<Turn>, account: AcctId, others: spec_fn(Turn) -> bool)
    requires
        forall|i: int| 0 <= i < marks.len() ==> (#[trigger] marks[i]).account != account,
        others == (|held: Turn| held.account != account),
    ensures
        marks.filter(others) == marks,
    decreases marks.len(),
{
    reveal(Seq::filter);
    if marks.len() > 0 {
        lemma_all_others(marks.drop_last(), account, others);
        assert(marks =~= marks.drop_last().push(marks.last()));
    }
}

/// Where mark `j` is `account`'s, the others are the list without it.
proof fn lemma_others(marks: Seq<Turn>, j: int, others: spec_fn(Turn) -> bool)
    requires
        one_each(marks),
        0 <= j < marks.len(),
        others == (|held: Turn| held.account != marks[j].account),
    ensures
        marks.filter(others) == marks.remove(j),
    decreases marks.len(),
{
    reveal(Seq::filter);
    let rest = marks.drop_last();
    if j < rest.len() {
        lemma_others(rest, j, others);
        assert(marks.remove(j) =~= rest.remove(j).push(marks.last()));
    } else {
        lemma_all_others(rest, marks[j].account, others);
        assert(marks.remove(j) =~= rest);
    }
}

/// TM-16, TM-18, TM-22. What [`spec_put`] does to a list with one mark an
/// account.
proof fn lemma_put(marks: Seq<Turn>, mark: Turn)
    requires
        one_each(marks),
    ensures
        noted(marks, spec_put(marks, mark), mark),
{
    let others = |held: Turn| held.account != mark.account;
    let rest = marks.filter(others);
    let after = spec_put(marks, mark);
    assert(after[rest.len() as int] == mark);
    assert forall|held: Turn| held.account != mark.account implies (#[trigger] after.contains(held)
        <==> marks.contains(held)) by {
        if marks.contains(held) {
            marks.lemma_filter_contains(others, marks.index_of(held));
            assert(after[rest.index_of(held)] == held);
        }
        if after.contains(held) {
            marks.lemma_filter_contains_rev(others, held);
        }
    }
    if exists|j: int| 0 <= j < marks.len() && (#[trigger] marks[j]).account == mark.account {
        let j = choose|j: int|
            0 <= j < marks.len() && (#[trigger] marks[j]).account == mark.account;
        lemma_others(marks, j, others);
    } else {
        lemma_all_others(marks, mark.account, others);
    }
    assert(one_each(after));
}

/// TM-12 to TM-14. What [`spec_turn_at`] answers, by the turns and the
/// sends: the account's own turn that has not passed, or else the first time
/// clear of both.
proof fn lemma_turn_at(queue: QueueModel, time: u64, draw: Draw)
    ensures
        ({
            let at = spec_turn_at(queue, time, draw);
            let gap = spec_gap(draw.seed, queue.bounds);
            &&& at >= time
            &&& match spec_own_turn(queue.turns, draw.account, time) {
                Some(own) => at == own && queue.turns.contains(Turn { account: draw.account, at }),
                None => {
                    &&& forall|i: int|
                        0 <= i < queue.turns.len() && (#[trigger] queue.turns[i]).account
                            == draw.account ==> queue.turns[i].at < time
                    &&& at == u64::MAX || clear(queue.turns, draw.account, gap, at as int) && clear(
                        queue.sends,
                        draw.account,
                        gap,
                        at as int,
                    )
                    &&& at == time || !clear(queue.turns, draw.account, gap, at - 1) || !clear(
                        queue.sends,
                        draw.account,
                        gap,
                        at - 1,
                    )
                },
            }
        }),
{
    let marks = queue.turns + queue.sends;
    let gap = spec_gap(draw.seed, queue.bounds);
    lemma_own_turn(queue.turns, draw.account, time);
    lemma_free_at(marks, draw.account, time, gap);
    assert(forall|i: int| 0 <= i < queue.turns.len() ==> #[trigger] queue.turns[i] == marks[i]);
    assert(forall|i: int|
        0 <= i < queue.sends.len() ==> #[trigger] queue.sends[i] == marks[queue.turns.len() + i]);
}

/// TM-17. How far off a turn can stand: the greatest gap for each turn of
/// another account that waits before it, and one more.
proof fn lemma_turn_is_near(queue: QueueModel, account: AcctId, time: u64, k: int)
    requires
        queue_ok(queue),
        time >= queue.clock,
        0 <= k < queue.turns.len(),
        forall|i: int|
            0 <= i < k && (#[trigger] queue.turns[i]).account == account ==> queue.turns[i].at
                <= time,
    ensures
        queue.turns[k].at - time <= (others_waiting(queue.turns.take(k), account, time).len() + 1)
            * spec_gap_most(queue.bounds),
    decreases k,
{
    let most = spec_gap_most(queue.bounds) as int;
    let before = others_waiting(queue.turns.take(k), account, time).len() as int;
    assert(most <= (before + 1) * most) by (nonlinear_arith)
        requires
            before >= 0,
            most >= 0,
    ;
    if k > 0 && queue.turns[k - 1].at > time {
        lemma_turn_is_near(queue, account, time, k - 1);
        let earlier = others_waiting(queue.turns.take(k - 1), account, time).len() as int;
        lemma_one_more_waits(queue.turns, account, time, k - 1);
        assert((earlier + 1) * most + most == (before + 1) * most) by (nonlinear_arith)
            requires
                before == earlier + 1,
        ;
    }
}

/// How many wait up to turn `k`, itself included, and among all.
proof fn lemma_one_more_waits(turns: Seq<Turn>, account: AcctId, time: u64, k: int)
    requires
        0 <= k < turns.len(),
    ensures
        ({
            let waiting = others_waiting(turns.take(k + 1), account, time).len();
            &&& waiting == others_waiting(turns.take(k), account, time).len() + if turns[k].account
                != account && turns[k].at > time {
                1int
            } else {
                0
            }
            &&& waiting <= others_waiting(turns, account, time).len()
        }),
{
    let others = |turn: Turn| turn.account != account && turn.at > time;
    assert(turns.take(k + 1) =~= turns.take(k).push(turns[k]));
    turns.take(k).lemma_filter_push(turns[k], others);
    assert(turns =~= turns.take(k + 1) + turns.skip(k + 1));
}

/// TM-17. The wait of an ask is bounded.
proof fn lemma_wait_is_bounded(queue: QueueModel, time: u64, draw: Draw)
    requires
        queue_ok(queue),
        time >= queue.clock,
    ensures
        spec_turn_at(queue, time, draw) - time <= (others_waiting(
            queue.turns,
            draw.account,
            time,
        ).len() + 1) * spec_gap_most(queue.bounds),
{
    let at = spec_turn_at(queue, time, draw);
    let most = spec_gap_most(queue.bounds) as int;
    let all = others_waiting(queue.turns, draw.account, time).len() as int;
    lemma_turn_at(queue, time, draw);
    assert(most <= (all + 1) * most) by (nonlinear_arith)
        requires
            all >= 0,
            most >= 0,
    ;
    if at > time + most {
        // The turn that is its own, or that it stands a gap after.
        let own = spec_own_turn(queue.turns, draw.account, time) is Some;
        let k = if own {
            queue.turns.index_of(Turn { account: draw.account, at })
        } else {
            choose|k: int|
                0 <= k < queue.turns.len() && (#[trigger] queue.turns[k]).account != draw.account
                    && queue.turns[k].at + spec_gap(draw.seed, queue.bounds) > at - 1
        };
        lemma_turn_is_near(queue, draw.account, time, k);
        lemma_one_more_waits(queue.turns, draw.account, time, k);
        let before = others_waiting(queue.turns.take(k), draw.account, time).len() as int;
        assert((before + 1) * most + (if own {
            0
        } else {
            most
        }) <= (all + 1) * most) by (nonlinear_arith)
            requires
                before + (if own {
                    0int
                } else {
                    1
                }) <= all,
                most >= 0,
        ;
    }
}

/// TM-15, TM-17. What holds of a queue at all times still holds once turn
/// `j`, which has passed at `time`, is gone.
proof fn lemma_without_a_passed_turn(queue: QueueModel, j: int, time: u64)
    requires
        queue_ok(queue),
        time >= queue.clock,
        0 <= j < queue.turns.len(),
        queue.turns[j].at < time,
    ensures
        queue_ok(QueueModel { turns: queue.turns.remove(j), clock: time, ..queue }),
{
}

/// What holds of a queue at all times still holds when its clock goes on.
proof fn lemma_later(queue: QueueModel, time: u64)
    requires
        queue_ok(queue),
        time >= queue.clock,
    ensures
        queue_ok(QueueModel { clock: time, ..queue }),
{
}

/// The same, once the turn of `account`, which has passed, is gone.
proof fn lemma_kept_turns(
    queue: QueueModel,
    account: AcctId,
    time: u64,
    others: spec_fn(Turn) -> bool,
)
    requires
        queue_ok(queue),
        time >= queue.clock,
        forall|i: int|
            0 <= i < queue.turns.len() && (#[trigger] queue.turns[i]).account == account
                ==> queue.turns[i].at < time,
        others == (|held: Turn| held.account != account),
    ensures
        queue_ok(QueueModel { turns: queue.turns.filter(others), clock: time, ..queue }),
{
    let turns = queue.turns;
    if exists|j: int| 0 <= j < turns.len() && (#[trigger] turns[j]).account == account {
        let j = choose|j: int| 0 <= j < turns.len() && (#[trigger] turns[j]).account == account;
        lemma_others(turns, j, others);
        lemma_without_a_passed_turn(queue, j, time);
    } else {
        lemma_all_others(turns, account, others);
    }
}

/// TM-15, TM-17. What holds of a queue at all times still holds with one more
/// turn, apart from every other and not too far after the clock or turn `k`.
proof fn lemma_with_one_more_turn(queue: QueueModel, turn: Turn, k: int)
    requires
        queue_ok(queue),
        forall|i: int|
            0 <= i < queue.turns.len() ==> (#[trigger] queue.turns[i]).account != turn.account && (
            queue.turns[i].at + spec_gap_floor(queue.bounds) <= turn.at || turn.at == u64::MAX),
        turn.at <= queue.clock + spec_gap_most(queue.bounds) || 0 <= k < queue.turns.len()
            && turn.at <= queue.turns[k].at + spec_gap_most(queue.bounds),
    ensures
        queue_ok(QueueModel { turns: queue.turns.push(turn), ..queue }),
{
}

/// TM-18. No account has two turns or two last sends, and no send is later
/// than the clock.
proof fn lemma_one_each(queue: QueueModel)
    requires
        queue_ok(queue),
    ensures
        one_each(queue.turns),
        one_each(queue.sends),
        forall|i: int| 0 <= i < queue.sends.len() ==> (#[trigger] queue.sends[i]).at <= queue.clock,
{
}

/// TM-15. The turn an ask gets is apart from each other account's.
proof fn lemma_turn_is_apart(queue: QueueModel, time: u64, draw: Draw)
    requires
        queue_ok(queue),
    ensures
        ({
            let at = spec_turn_at(queue, time, draw);
            let least = spec_gap_floor(queue.bounds);
            forall|i: int|
                0 <= i < queue.turns.len() && (#[trigger] queue.turns[i]).account != draw.account
                    ==> {
                    ||| at >= queue.turns[i].at + least
                    ||| queue.turns[i].at >= at + least
                    ||| at == u64::MAX
                    ||| queue.turns[i].at == u64::MAX
                }
        }),
{
    lemma_turn_at(queue, time, draw);
}

/// TM-15 to TM-18. An ask keeps what holds of a queue at all times, and
/// notes its turn and nothing else.
proof fn lemma_asked(queue: QueueModel, now: u64, draw: Draw)
    requires
        queue_ok(queue),
    ensures
        queue_ok(QueueModel { clock: spec_call_time(queue.clock, now), ..queue }),
        queue_ok(spec_asked(queue, now, draw)),
        noted(
            queue.turns,
            spec_asked(queue, now, draw).turns,
            Turn {
                account: draw.account,
                at: spec_turn_at(queue, spec_call_time(queue.clock, now), draw),
            },
        ),
{
    hide(queue_ok);
    let time = spec_call_time(queue.clock, now);
    let turns = queue.turns;
    let at = spec_turn_at(queue, time, draw);
    lemma_turn_at(queue, time, draw);
    lemma_one_each(queue);
    lemma_later(queue, time);
    if spec_own_turn(turns, draw.account, time) is None {
        let turn = Turn { account: draw.account, at };
        let others = |held: Turn| held.account != draw.account;
        let rest = turns.filter(others);
        lemma_put(turns, turn);
        lemma_kept_turns(queue, draw.account, time, others);
        assert forall|i: int| 0 <= i < rest.len() implies (#[trigger] rest[i]).account
            != draw.account && (rest[i].at + spec_gap_floor(queue.bounds) <= at || at
            == u64::MAX) by {
            turns.lemma_filter_contains_rev(others, rest[i]);
        }
        // Where it is that far off, it stands a gap after a turn still held.
        let k = if at > time + spec_gap_most(queue.bounds) {
            let i = choose|i: int|
                0 <= i < turns.len() && (#[trigger] turns[i]).account != draw.account && turns[i].at
                    + spec_gap(draw.seed, queue.bounds) > at - 1;
            turns.lemma_filter_contains(others, i);
            rest.index_of(turns[i])
        } else {
            0
        };
        lemma_with_one_more_turn(QueueModel { turns: rest, clock: time, ..queue }, turn, k);
    }
}

/// TM-22. A send keeps what holds of a queue at all times, and is noted.
proof fn lemma_sent(queue: QueueModel, now: u64, account: AcctId)
    requires
        queue_ok(queue),
    ensures
        queue_ok(spec_sent(queue, now, account)),
        noted(
            queue.sends,
            spec_sent(queue, now, account).sends,
            Turn { account, at: spec_call_time(queue.clock, now) },
        ),
{
    let time = spec_call_time(queue.clock, now);
    let mark = Turn { account, at: time };
    lemma_put(queue.sends, mark);
    let after = spec_put(queue.sends, mark);
    assert forall|k: int| 0 <= k < after.len() implies (#[trigger] after[k]).at <= time by {
        assert(after.contains(after[k]));
    }
}

/// The queue call `k` of a run meets.
spec fn queue_at(bounds: GapBounds, calls: Seq<QueueCall>, k: int) -> QueueModel {
    spec_run(bounds, calls.take(k))
}

/// Whether call `i` of a run left a mark: a turn when `turns`, else a send.
spec fn marks_at(bounds: GapBounds, calls: Seq<QueueCall>, i: int, turns: bool) -> bool {
    if turns {
        calls[i] is Ask
    } else {
        goes(bounds, calls, i)
    }
}

/// Whether a call before `k` left `mark`.
spec fn left(bounds: GapBounds, calls: Seq<QueueCall>, k: int, turns: bool, mark: Turn) -> bool {
    exists|i: int|
        0 <= i < k && #[trigger] marks_at(bounds, calls, i, turns) && calls[i].account()
            == mark.account && spec_answer(bounds, calls, i) == mark.at
}

/// Whether `marks` hold `mark`, or a later one of its account where it was
/// before `clock`.
spec fn held(marks: Seq<Turn>, mark: Turn, clock: u64) -> bool {
    exists|kept: Turn| #[trigger]
        marks.contains(kept) && kept.account == mark.account && (kept.at == mark.at || mark.at
            < kept.at && mark.at < clock)
}

/// Whether `marks` are those the calls before `k` left, of each account the
/// latest.
spec fn held_marks(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    turns: bool,
    marks: Seq<Turn>,
    clock: u64,
) -> bool {
    &&& forall|mark: Turn| #[trigger] marks.contains(mark) ==> left(bounds, calls, k, turns, mark)
    &&& forall|i: int|
        0 <= i < k && #[trigger] marks_at(bounds, calls, i, turns) ==> held(
            marks,
            Turn { account: calls[i].account(), at: spec_answer(bounds, calls, i) },
            clock,
        )
}

/// One more call that leaves a mark, or none.
proof fn lemma_held_marks_step(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    turns: bool,
    before: Seq<Turn>,
    after: Seq<Turn>,
    clock: u64,
    time: u64,
)
    requires
        0 <= k,
        held_marks(bounds, calls, k, turns, before, clock),
        clock <= time,
        ({
            let mark = Turn { account: calls[k].account(), at: spec_answer(bounds, calls, k) };
            if marks_at(bounds, calls, k, turns) {
                &&& noted(before, after, mark)
                &&& before == after || mark.at >= time && forall|kept: Turn| #[trigger]
                    before.contains(kept) && kept.account == mark.account ==> kept.at < time
                        || kept.at == mark.at
            } else {
                before == after
            }
        }),
    ensures
        held_marks(bounds, calls, k + 1, turns, after, time),
{
    let mark = Turn { account: calls[k].account(), at: spec_answer(bounds, calls, k) };
    assert forall|i: int|
        0 <= i < k + 1 && #[trigger] marks_at(bounds, calls, i, turns) implies held(
        after,
        Turn { account: calls[i].account(), at: spec_answer(bounds, calls, i) },
        time,
    ) by {
        let old = Turn { account: calls[i].account(), at: spec_answer(bounds, calls, i) };
        if i < k {
            let kept = choose|kept: Turn| #[trigger]
                before.contains(kept) && kept.account == old.account && (kept.at == old.at || old.at
                    < kept.at && old.at < clock);
            if !marks_at(bounds, calls, k, turns) || kept.account != mark.account || before
                == after {
                assert(after.contains(kept));
            }
        }
    }
}

/// An empty queue holds what no call has left.
proof fn lemma_nothing_held(bounds: GapBounds, calls: Seq<QueueCall>)
    ensures
        queue_ok(queue_at(bounds, calls, 0)),
        forall|turns: bool| #[trigger] held_marks(bounds, calls, 0, turns, Seq::empty(), 0),
{
}

/// What the queue a call meets holds of all the calls before it.
proof fn lemma_history(bounds: GapBounds, calls: Seq<QueueCall>, k: int)
    requires
        0 <= k <= calls.len(),
    ensures
        ({
            let queue = queue_at(bounds, calls, k);
            &&& queue_ok(queue)
            &&& queue.bounds == bounds
            &&& queue.clock == called_at(calls, k - 1)
            &&& held_marks(bounds, calls, k, true, queue.turns, queue.clock)
            &&& held_marks(bounds, calls, k, false, queue.sends, queue.clock)
        }),
    decreases k,
{
    hide(queue_ok);
    hide(held_marks);
    if k == 0 {
        lemma_nothing_held(bounds, calls);
    } else {
        let last = k - 1;
        let before = queue_at(bounds, calls, last);
        let after = queue_at(bounds, calls, k);
        let call = calls[last];
        let time = spec_call_time(before.clock, call.now());
        lemma_history(bounds, calls, last);
        lemma_one_each(before);
        lemma_later(before, time);
        assert(calls.take(k).drop_last() =~= calls.take(last));
        match call {
            QueueCall::Ask { now, draw } => {
                lemma_asked(before, now, draw);
                lemma_turn_at(before, time, draw);
            },
            QueueCall::Due { now, account } => {
                lemma_sent(before, now, account);
            },
            QueueCall::Sent { now, account } => {
                lemma_sent(before, now, account);
            },
        }
        lemma_held_marks_step(
            bounds,
            calls,
            last,
            true,
            before.turns,
            after.turns,
            before.clock,
            time,
        );
        lemma_held_marks_step(
            bounds,
            calls,
            last,
            false,
            before.sends,
            after.sends,
            before.clock,
            time,
        );
    }
}

/// What a call of a run answers, by the queue it meets.
proof fn lemma_answer(bounds: GapBounds, calls: Seq<QueueCall>, k: int)
    requires
        0 <= k < calls.len(),
    ensures
        spec_answer(bounds, calls, k) == match calls[k] {
            QueueCall::Ask { draw, .. } => spec_turn_at(
                queue_at(bounds, calls, k),
                called_at(calls, k),
                draw,
            ),
            QueueCall::Due { account, .. } => spec_send_at(
                queue_at(bounds, calls, k),
                called_at(calls, k),
                account,
            ),
            QueueCall::Sent { .. } => called_at(calls, k),
        },
{
    lemma_history(bounds, calls, k);
}

/// A send goes at the time of its call.
proof fn lemma_goes_at_its_call(bounds: GapBounds, calls: Seq<QueueCall>, k: int)
    requires
        0 <= k < calls.len(),
        goes(bounds, calls, k),
    ensures
        spec_answer(bounds, calls, k) == called_at(calls, k),
{
    lemma_answer(bounds, calls, k);
}

/// TM-11. A later call counts as made no earlier.
proof fn lemma_called_in_order(calls: Seq<QueueCall>, i: int, k: int)
    requires
        i <= k,
    ensures
        called_at(calls, i) <= called_at(calls, k),
    decreases k - i,
{
    if i < k {
        lemma_called_in_order(calls, i, k - 1);
    }
}

/// Being clear of the marks a queue holds is being clear of all the calls
/// that left them.
proof fn lemma_clear_of_calls(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    turns: bool,
    marks: Seq<Turn>,
    clock: u64,
    gap: u32,
    time: int,
)
    requires
        held_marks(bounds, calls, k, turns, marks, clock),
    ensures
        clear(marks, calls[k].account(), gap, time) <==> forall|i: int|
            0 <= i < k && calls[i].account() != calls[k].account() && marks_at(
                bounds,
                calls,
                i,
                turns,
            ) ==> #[trigger] spec_answer(bounds, calls, i) + gap <= time,
{
    let account = calls[k].account();
    if !clear(marks, account, gap, time) {
        let t = choose|t: int|
            0 <= t < marks.len() && (#[trigger] marks[t]).account != account && marks[t].at + gap
                > time;
        assert(marks.contains(marks[t]));
    }
}

/// TM-12. The turn of its account that an ask meets, by the asks before it:
/// one that has not passed is held, and no other is found.
proof fn lemma_own_turn_of_calls(bounds: GapBounds, calls: Seq<QueueCall>, k: int, account: AcctId)
    requires
        0 <= k < calls.len(),
    ensures
        ({
            let time = called_at(calls, k);
            let own = spec_own_turn(queue_at(bounds, calls, k).turns, account, time);
            &&& forall|i: int|
                0 <= i < k && calls[i] is Ask && calls[i].account() == account
                    && #[trigger] spec_answer(bounds, calls, i) >= time ==> own == Some(
                    spec_answer(bounds, calls, i),
                )
            &&& own matches Some(at) ==> at >= time && exists|i: int|
                0 <= i < k && calls[i] is Ask && calls[i].account() == account
                    && #[trigger] spec_answer(bounds, calls, i) == at
        }),
{
    hide(queue_ok);
    let queue = queue_at(bounds, calls, k);
    let time = called_at(calls, k);
    lemma_history(bounds, calls, k);
    lemma_one_each(queue);
    lemma_own_turn(queue.turns, account, time);
    assert forall|i: int|
        0 <= i < k && calls[i] is Ask && calls[i].account() == account && #[trigger] spec_answer(
            bounds,
            calls,
            i,
        ) >= time implies spec_own_turn(queue.turns, account, time) == Some(
        spec_answer(bounds, calls, i),
    ) by {
        let turn = Turn { account, at: spec_answer(bounds, calls, i) };
        assert(marks_at(bounds, calls, i, true));
        assert(held(queue.turns, turn, queue.clock));
        assert(queue.turns[queue.turns.index_of(turn)] == turn);
    }
}

/// TM-12 to TM-14, TM-18, TM-21. A run of calls answered from everything
/// that went before, in literal terms: each is judged by all the turns ever
/// given and all the sends ever made, however long ago, and none is left out
/// because the queue holds only each account's last.
///
/// An ask goes with a turn of its account's that has not passed. Without
/// one, and for [`TurnQueue::due`], the answer is the first time from the
/// call on that lies the gap after all of the other accounts'.
pub proof fn lemma_tm18_nothing_forgotten_would_change_an_answer(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
)
    requires
        0 <= k < calls.len(),
    ensures
        spec_answer(bounds, calls, k) >= called_at(calls, k),
        calls[k] is Ask ==> {
            let account = calls[k].account();
            let at = spec_answer(bounds, calls, k);
            let time = called_at(calls, k);
            let gap = spec_delay_in(calls[k]->draw.seed, spec_gap_floor(bounds), bounds.max);
            &&& forall|i: int|
                0 <= i < k && calls[i] is Ask && calls[i].account() == account
                    && #[trigger] spec_answer(bounds, calls, i) >= time ==> at == spec_answer(
                    bounds,
                    calls,
                    i,
                )
            &&& (forall|i: int|
                0 <= i < k && calls[i] is Ask && calls[i].account() == account
                    ==> #[trigger] spec_answer(bounds, calls, i) < time) ==> {
                &&& at == u64::MAX || clear_of_run(bounds, calls, k, true, gap, at as int)
                &&& at == time || !clear_of_run(bounds, calls, k, true, gap, at - 1)
            }
        },
        calls[k] is Due ==> {
            let at = spec_answer(bounds, calls, k);
            let time = called_at(calls, k);
            let least = spec_gap_floor(bounds);
            &&& at == u64::MAX || clear_of_run(bounds, calls, k, false, least, at as int)
            &&& at == time || !clear_of_run(bounds, calls, k, false, least, at - 1)
        },
{
    let queue = queue_at(bounds, calls, k);
    let time = called_at(calls, k);
    let account = calls[k].account();
    let at = spec_answer(bounds, calls, k);
    lemma_history(bounds, calls, k);
    lemma_answer(bounds, calls, k);
    let gap = if calls[k] is Ask {
        spec_gap(calls[k]->draw.seed, bounds)
    } else {
        spec_gap_floor(bounds)
    };
    lemma_clear_of_calls(bounds, calls, k, true, queue.turns, queue.clock, gap, at as int);
    lemma_clear_of_calls(bounds, calls, k, true, queue.turns, queue.clock, gap, at - 1);
    lemma_clear_of_calls(bounds, calls, k, false, queue.sends, queue.clock, gap, at as int);
    lemma_clear_of_calls(bounds, calls, k, false, queue.sends, queue.clock, gap, at - 1);
    match calls[k] {
        QueueCall::Ask { draw, .. } => {
            lemma_turn_at(queue, time, draw);
            lemma_own_turn_of_calls(bounds, calls, k, account);
        },
        QueueCall::Due { .. } => {
            lemma_free_at(queue.sends, account, time, gap);
        },
        QueueCall::Sent { .. } => {},
    }
}

/// TM-15. Separation of turns, over a whole run: of any two asks of
/// different accounts, in whatever order and in however many frames they
/// came, one has its turn at least the least gap after the other. The one
/// exception is a turn at the last time a `u64` holds (TM-20).
pub proof fn lemma_tm15_turns_of_different_accounts_are_apart(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < calls.len(),
        calls[i] is Ask,
        calls[k] is Ask,
        calls[i].account() != calls[k].account(),
    ensures
        ({
            let one = spec_answer(bounds, calls, i);
            let other = spec_answer(bounds, calls, k);
            ||| other >= one + spec_gap_floor(bounds)
            ||| one >= other + spec_gap_floor(bounds)
            ||| one == u64::MAX
            ||| other == u64::MAX
        }),
        spec_gap_floor(bounds) >= bounds.min,
        spec_gap_floor(bounds) >= 1,
    decreases k,
{
    let account = calls[k].account();
    let at = spec_answer(bounds, calls, k);
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
    if exists|j: int|
        0 <= j < k && calls[j] is Ask && calls[j].account() == account && #[trigger] spec_answer(
            bounds,
            calls,
            j,
        ) >= called_at(calls, k) {
        // It goes with a turn it was given before.
        let j = choose|j: int|
            0 <= j < k && calls[j] is Ask && calls[j].account() == account
                && #[trigger] spec_answer(bounds, calls, j) >= called_at(calls, k);
        if j < i {
            lemma_tm15_turns_of_different_accounts_are_apart(bounds, calls, j, i);
        } else {
            lemma_tm15_turns_of_different_accounts_are_apart(bounds, calls, i, j);
        }
    }
}

/// TM-16. A turn once given does not move, over a whole run: every later ask
/// of its account up to its time gets that time, whatever was called in
/// between.
pub proof fn lemma_tm16_a_turn_stands_until_it_comes(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < calls.len(),
        calls[i] is Ask,
        calls[k] is Ask,
        calls[i].account() == calls[k].account(),
        called_at(calls, k) <= spec_answer(bounds, calls, i),
    ensures
        spec_answer(bounds, calls, k) == spec_answer(bounds, calls, i),
{
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
}

/// TM-17. An account that no other called beside never waits: while every
/// call of a run is its own, each ask gets the time it is made at, and each
/// send may go.
pub proof fn lemma_tm17_an_account_alone_never_waits(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
)
    requires
        0 <= k < calls.len(),
        forall|i: int| 0 <= i < k ==> (#[trigger] calls[i]).account() == calls[k].account(),
    ensures
        spec_answer(bounds, calls, k) == called_at(calls, k),
    decreases k,
{
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
    lemma_answer(bounds, calls, k);
    if spec_answer(bounds, calls, k) > called_at(calls, k) {
        // Only a turn of its own that waits would be later.
        let i = choose|i: int|
            0 <= i < k && calls[i] is Ask && calls[i].account() == calls[k].account()
                && #[trigger] spec_answer(bounds, calls, i) >= called_at(calls, k);
        lemma_tm17_an_account_alone_never_waits(bounds, calls, i);
        lemma_called_in_order(calls, i, k);
    }
}

/// TM-19. A seed is read only as the gap of its own ask. An ask that goes
/// with a turn of its account's, or beside no other account, is answered the
/// same with any seed; a seed with no greater gap never gives a later turn;
/// and where two seeds both make the ask wait, their turns differ by the
/// difference of their gaps and by nothing else.
pub proof fn lemma_tm19_a_seed_moves_its_own_gap_alone(
    queue: QueueModel,
    time: u64,
    draw: Draw,
    seed: u64,
)
    ensures
        ({
            let other = Draw { account: draw.account, seed };
            let at = spec_turn_at(queue, time, draw);
            let at_other = spec_turn_at(queue, time, other);
            let least = spec_gap_floor(queue.bounds);
            let gap = spec_delay_in(draw.seed, least, queue.bounds.max);
            let gap_other = spec_delay_in(seed, least, queue.bounds.max);
            &&& queue.turns.contains(Turn { account: draw.account, at }) && at >= time ==> at_other
                == at
            &&& (forall|i: int|
                0 <= i < queue.turns.len() ==> (#[trigger] queue.turns[i]).account == draw.account)
                && (forall|i: int|
                0 <= i < queue.sends.len() ==> (#[trigger] queue.sends[i]).account == draw.account)
                ==> at_other == at
            &&& gap_other <= gap ==> at_other <= at
            &&& at != at_other && time < at < u64::MAX && time < at_other < u64::MAX ==> at
                - at_other == gap - gap_other
        }),
{
    let other = Draw { account: draw.account, seed };
    lemma_turn_at(queue, time, draw);
    lemma_turn_at(queue, time, other);
}

/// TM-23. Separation of sends, over a whole run, by the clock the queue was
/// called with and whatever the timers did: requests that go because
/// [`TurnQueue::due`] said so go at least the least gap after every earlier
/// send of another account, one that went without a turn included. So any two
/// such sends of different accounts are that far apart. The one exception is
/// the last time a `u64` holds (TM-20).
pub proof fn lemma_tm23_sends_of_different_accounts_are_apart(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < calls.len(),
        calls[i].account() != calls[k].account(),
        goes(bounds, calls, i),
        calls[k] is Due,
        goes(bounds, calls, k),
    ensures
        called_at(calls, k) >= called_at(calls, i) + spec_gap_floor(bounds) || called_at(calls, k)
            == u64::MAX,
{
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
    lemma_goes_at_its_call(bounds, calls, i);
}

/// TM-24. Timers that end on time are not held back. Where the other
/// accounts' sends of the last least gap before it each went at a turn of its
/// account, or no more than `late` after it, a [`TurnQueue::due`] that itself
/// comes so waits no longer than `late` more, for any `late` below the least
/// gap; so not at all when they came at their turns. How an earlier send
/// went, a key press or a late timer, does not matter.
pub proof fn lemma_tm24_timers_on_time_are_not_held_back(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    late: u32,
)
    requires
        0 <= k < calls.len(),
        calls[k] is Due,
        late < spec_gap_floor(bounds),
        on_time(bounds, calls, k, late),
        forall|i: int|
            0 <= i < k && #[trigger] goes(bounds, calls, i) && calls[i].account()
                != calls[k].account() && called_at(calls, i) + spec_gap_floor(bounds) > called_at(
                calls,
                k,
            ) ==> on_time(bounds, calls, i, late),
    ensures
        spec_answer(bounds, calls, k) <= called_at(calls, k) + late,
        late == 0 ==> goes(bounds, calls, k),
{
    let least = spec_gap_floor(bounds);
    let time = called_at(calls, k);
    let at = spec_answer(bounds, calls, k);
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
    if at > time {
        // The send it waits for, and the turns the two came at.
        let i = choose|i: int|
            0 <= i < k && calls[i].account() != calls[k].account() && goes(bounds, calls, i)
                && #[trigger] spec_answer(bounds, calls, i) + least > at - 1;
        lemma_goes_at_its_call(bounds, calls, i);
        lemma_called_in_order(calls, i, k);
        let one = choose|j: int|
            0 <= j < i && calls[j] is Ask && calls[j].account() == calls[i].account()
                && #[trigger] spec_answer(bounds, calls, j) <= called_at(calls, i) <= spec_answer(
                bounds,
                calls,
                j,
            ) + late;
        let other = choose|j: int|
            0 <= j < k && calls[j] is Ask && calls[j].account() == calls[k].account()
                && #[trigger] spec_answer(bounds, calls, j) <= time <= spec_answer(bounds, calls, j)
                + late;
        if one < other {
            lemma_tm15_turns_of_different_accounts_are_apart(bounds, calls, one, other);
        } else {
            lemma_tm15_turns_of_different_accounts_are_apart(bounds, calls, other, one);
        }
    }
}

/// TM-25. Progress. An account held back is told a time no further off than
/// the least gap, and from that time on it is let through, unless another
/// account sent in between. The shell asks for a new turn at that time; this
/// says that the time named is the right one to wait for.
pub proof fn lemma_tm25_an_account_held_back_is_let_through(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < calls.len(),
        calls[i] is Due,
        calls[k] is Due,
        calls[i].account() == calls[k].account(),
        called_at(calls, k) >= spec_answer(bounds, calls, i),
        forall|j: int|
            i < j < k && #[trigger] goes(bounds, calls, j) ==> calls[j].account()
                == calls[k].account(),
    ensures
        spec_answer(bounds, calls, i) <= called_at(calls, i) + spec_gap_floor(bounds),
        goes(bounds, calls, k),
{
    let least = spec_gap_floor(bounds);
    let at = spec_answer(bounds, calls, i);
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, i);
    lemma_tm18_nothing_forgotten_would_change_an_answer(bounds, calls, k);
    if at > called_at(calls, i) {
        let m = choose|m: int|
            0 <= m < i && calls[m].account() != calls[i].account() && goes(bounds, calls, m)
                && #[trigger] spec_answer(bounds, calls, m) + least > at - 1;
        lemma_goes_at_its_call(bounds, calls, m);
        lemma_called_in_order(calls, m, i);
    }
}

/// Whether every mark of `marks` is of one of three accounts.
spec fn among(marks: Seq<Turn>, a: AcctId, b: AcctId, c: AcctId) -> bool {
    forall|i: int|
        0 <= i < marks.len() ==> (#[trigger] marks[i]).account == a || marks[i].account == b
            || marks[i].account == c
}

/// The time of `account`'s mark, or one longer ago than any gap where it has
/// none.
spec fn mark_of(marks: Seq<Turn>, account: AcctId) -> int {
    if exists|i: int| 0 <= i < marks.len() && (#[trigger] marks[i]).account == account {
        marks[choose|i: int|
            0 <= i < marks.len() && (#[trigger] marks[i]).account == account].at as int
    } else {
        -u32::MAX
    }
}

/// `from`, or `gap` after the mark of `other` where that is later and it is
/// not `account`.
spec fn spaced(from: int, marks: Seq<Turn>, account: AcctId, other: AcctId, gap: u32) -> int {
    if other != account && mark_of(marks, other) + gap > from {
        mark_of(marks, other) + gap
    } else {
        from
    }
}

/// `from`, or `gap` after the latest mark of the three that are not
/// `account`.
spec fn spaced_all(
    from: int,
    marks: Seq<Turn>,
    account: AcctId,
    a: AcctId,
    b: AcctId,
    c: AcctId,
    gap: u32,
) -> int {
    spaced(
        spaced(spaced(from, marks, account, a, gap), marks, account, b, gap),
        marks,
        account,
        c,
        gap,
    )
}

/// `at`, and no later than the last time a `u64` holds.
spec fn capped(at: int) -> int {
    if at > u64::MAX {
        u64::MAX as int
    } else {
        at
    }
}

/// Where a mark is held, [`mark_of`] is its time.
proof fn lemma_mark_of(marks: Seq<Turn>, mark: Turn)
    requires
        one_each(marks),
        marks.contains(mark),
    ensures
        mark_of(marks, mark.account) == mark.at,
{
}

/// [`spec_free_at`] where the marks are of three accounts.
proof fn lemma_free_at_among(
    marks: Seq<Turn>,
    account: AcctId,
    time: u64,
    gap: u32,
    a: AcctId,
    b: AcctId,
    c: AcctId,
)
    requires
        one_each(marks),
        among(marks, a, b, c),
    ensures
        spec_free_at(marks, account, time, gap) == capped(
            spaced_all(time as int, marks, account, a, b, c, gap),
        ),
{
    lemma_free_at(marks, account, time, gap);
}

/// [`mark_of`] after [`spec_put`].
proof fn lemma_put_among(marks: Seq<Turn>, mark: Turn, a: AcctId, b: AcctId, c: AcctId)
    requires
        one_each(marks),
        among(marks, a, b, c),
        mark.account == a || mark.account == b || mark.account == c,
    ensures
        among(spec_put(marks, mark), a, b, c),
        mark_of(spec_put(marks, mark), mark.account) == mark.at,
        forall|other: AcctId|
            other != mark.account ==> #[trigger] mark_of(spec_put(marks, mark), other) == mark_of(
                marks,
                other,
            ),
{
    let after = spec_put(marks, mark);
    lemma_put(marks, mark);
    assert forall|i: int| 0 <= i < after.len() implies (#[trigger] after[i]).account == a
        || after[i].account == b || after[i].account == c by {
        assert(after.contains(after[i]));
    }
    assert forall|other: AcctId| other != mark.account implies #[trigger] mark_of(after, other)
        == mark_of(marks, other) by {
        if exists|i: int| 0 <= i < marks.len() && (#[trigger] marks[i]).account == other {
            let i = choose|i: int| 0 <= i < marks.len() && (#[trigger] marks[i]).account == other;
            lemma_mark_of(after, marks[i]);
        } else if exists|i: int| 0 <= i < after.len() && (#[trigger] after[i]).account == other {
            let i = choose|i: int| 0 <= i < after.len() && (#[trigger] after[i]).account == other;
            assert(after.contains(after[i]));
        }
    }
}

/// The start of a run in values: no account has a mark.
proof fn lemma_run_starts(bounds: GapBounds, calls: Seq<QueueCall>, a: AcctId, b: AcctId, c: AcctId)
    ensures
        ({
            let queue = queue_at(bounds, calls, 0);
            &&& among(queue.turns, a, b, c) && among(queue.sends, a, b, c)
            &&& queue.clock == 0
            &&& forall|x: AcctId| #[trigger] mark_of(queue.turns, x) == -u32::MAX
            &&& forall|x: AcctId| #[trigger] mark_of(queue.sends, x) == -u32::MAX
        }),
{
}

/// One call of a run in values, with three accounts: its answer, by the marks
/// the three had, and the marks they have after it.
proof fn lemma_run_goes_on(
    bounds: GapBounds,
    calls: Seq<QueueCall>,
    k: int,
    a: AcctId,
    b: AcctId,
    c: AcctId,
)
    requires
        0 <= k < calls.len(),
        among(queue_at(bounds, calls, k).turns, a, b, c),
        among(queue_at(bounds, calls, k).sends, a, b, c),
        calls[k].account() == a || calls[k].account() == b || calls[k].account() == c,
    ensures
        ({
            let account = calls[k].account();
            let before = queue_at(bounds, calls, k);
            let after = queue_at(bounds, calls, k + 1);
            let time = spec_call_time(before.clock, calls[k].now());
            let at = spec_answer(bounds, calls, k);
            let own = mark_of(before.turns, account);
            &&& after.clock == time && called_at(calls, k) == time
            &&& among(after.turns, a, b, c) && among(after.sends, a, b, c)
            &&& calls[k] matches QueueCall::Ask { draw, .. } ==> {
                let gap = spec_gap(draw.seed, bounds);
                let free = spaced_all(time as int, before.turns, account, a, b, c, gap);
                &&& at == if own >= time {
                    own
                } else {
                    capped(spaced_all(free, before.sends, account, a, b, c, gap))
                }
                &&& mark_of(after.turns, account) == at
            }
            &&& calls[k] is Due ==> at == capped(
                spaced_all(time as int, before.sends, account, a, b, c, spec_gap_floor(bounds)),
            )
            &&& calls[k] is Sent ==> at == time
            &&& mark_of(after.sends, account) == if goes(bounds, calls, k) {
                time as int
            } else {
                mark_of(before.sends, account)
            }
            &&& !(calls[k] is Ask) ==> after.turns == before.turns
            &&& forall|other: AcctId|
                #![trigger mark_of(after.turns, other)]
                other != account ==> mark_of(after.turns, other) == mark_of(before.turns, other)
            &&& forall|other: AcctId|
                #![trigger mark_of(after.sends, other)]
                other != account ==> mark_of(after.sends, other) == mark_of(before.sends, other)
        }),
{
    let account = calls[k].account();
    let queue = queue_at(bounds, calls, k);
    let time = spec_call_time(queue.clock, calls[k].now());
    let at = spec_answer(bounds, calls, k);
    lemma_history(bounds, calls, k);
    assert(calls.take(k + 1).drop_last() =~= calls.take(k));
    if let QueueCall::Ask { draw, .. } = calls[k] {
        let gap = spec_gap(draw.seed, bounds);
        let free = spec_free_at(queue.turns, account, time, gap);
        lemma_free_at_of_both(queue.turns, queue.sends, account, time, gap);
        lemma_free_at_among(queue.turns, account, time, gap, a, b, c);
        lemma_free_at_among(queue.sends, account, free, gap, a, b, c);
        lemma_own_turn(queue.turns, account, time);
        if spec_own_turn(queue.turns, account, time) is Some {
            lemma_mark_of(queue.turns, Turn { account, at });
        }
        lemma_put_among(queue.turns, Turn { account, at }, a, b, c);
    } else {
        lemma_free_at_among(queue.sends, account, time, spec_gap_floor(bounds), a, b, c);
        lemma_put_among(queue.sends, Turn { account, at: time }, a, b, c);
    }
}

/// The gap of a small seed in values.
proof fn lemma_gap_of_a_small_seed(seed: u64)
    requires
        seed <= 4000,
    ensures
        spec_gap(seed, GapBounds { min: 1000, max: 5000 }) == 1000 + seed,
{
    lemma_small_mod(seed as nat, 4001);
}

/// An ask of a run in values.
spec fn ask(now: u64, account: AcctId, seed: u64) -> QueueCall {
    QueueCall::Ask { now, draw: Draw { account, seed } }
}

/// A `due` of a run in values.
spec fn due(now: u64, account: AcctId) -> QueueCall {
    QueueCall::Due { now, account }
}

/// TM-11 to TM-22 in values, with the gaps of the timeline list, 1000 to 5000
/// milliseconds: three accounts whose panels ask in different frames of one
/// drag (B55), and what comes after it.
pub proof fn lemma_tm11_to_tm22_a_drag_in_values(a: AcctId, b: AcctId, c: AcctId)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let calls = seq![
            // 0, 1. The first account goes at once.

                QueueCall::Ask { now: 100_000, draw: Draw { account: a, seed: 9 } },
                QueueCall::Due { now: 100_000, account: a },
                // 2. A second panel of the same account in the same frame
                // goes with it.
                QueueCall::Ask { now: 100_000, draw: Draw { account: a, seed: 10 } },
                // 3. Another account, one frame later: its gap, 1500, after
                // the first's turn.
                QueueCall::Ask { now: 100_016, draw: Draw { account: b, seed: 500 } },
                // 4. The first again, just after its own turn went: its gap,
                // 1000, after the second's turn.
                QueueCall::Ask { now: 100_032, draw: Draw { account: a, seed: 0 } },
                // 5. A third: its gap, 5000, after that.
                QueueCall::Ask { now: 100_032, draw: Draw { account: c, seed: 4000 } },
                // 6. The second again before its turn.
                QueueCall::Ask { now: 100_048, draw: Draw { account: b, seed: 77 } },
                // 7 to 9. Each turn comes, and its requests go.
                QueueCall::Due { now: 101_500, account: b },
                QueueCall::Due { now: 102_500, account: a },
                QueueCall::Due { now: 107_500, account: c },
                // 10. A gap of 5000 is not over 4999 after the last turn.
                QueueCall::Ask { now: 112_499, draw: Draw { account: a, seed: 4000 } },
                // 11. A gap of 1000 would be; it counts from the turn that
                // waits.
                QueueCall::Ask { now: 112_499, draw: Draw { account: b, seed: 0 } },
                QueueCall::Due { now: 112_500, account: a },
                // 13, 14. The user presses a key in the third's panel. The
                // second, due half a second later, is held back until the
                // least gap is over.
                QueueCall::Sent { now: 113_000, account: c },
                QueueCall::Due { now: 113_500, account: b },
                // 15. Asked for at once, a new turn is the old one.
                QueueCall::Ask { now: 113_500, draw: Draw { account: b, seed: 500 } },
                // 16, 17. After the wait it is a new one: its gap, 1500,
                // after the key press, which has no turn.
                QueueCall::Ask { now: 114_000, draw: Draw { account: b, seed: 500 } },
                QueueCall::Due { now: 114_500, account: b },
                // 18. The first asks: its gap, 1000, after that turn.
                QueueCall::Ask { now: 114_600, draw: Draw { account: a, seed: 0 } },
                // 19. A clock that went back counts as it stood: the second's
                // turn at 114,500 has passed.
                QueueCall::Ask { now: 113_000, draw: Draw { account: b, seed: 0 } },
            ];
            &&& spec_answer(bounds, calls, 0) == 100_000
            &&& goes(bounds, calls, 1)
            &&& spec_answer(bounds, calls, 2) == 100_000
            &&& spec_answer(bounds, calls, 3) == 101_500
            &&& spec_answer(bounds, calls, 4) == 102_500
            &&& spec_answer(bounds, calls, 5) == 107_500
            &&& spec_answer(bounds, calls, 6) == 101_500
            &&& goes(bounds, calls, 7)
            &&& goes(bounds, calls, 8)
            &&& goes(bounds, calls, 9)
            &&& spec_answer(bounds, calls, 10) == 112_500
            &&& spec_answer(bounds, calls, 11) == 113_500
            &&& goes(bounds, calls, 12)
            &&& spec_answer(bounds, calls, 14) == 114_000
            &&& !goes(bounds, calls, 14)
            &&& spec_answer(bounds, calls, 15) == 113_500
            &&& spec_answer(bounds, calls, 16) == 114_500
            &&& goes(bounds, calls, 17)
            &&& spec_answer(bounds, calls, 18) == 115_500
            &&& spec_answer(bounds, calls, 19) == 116_500
        }),
{
    hide(queue_at);
    hide(spec_answer);
    let bounds = GapBounds { min: 1000, max: 5000 };
    let calls = seq![
        ask(100_000, a, 9),
        due(100_000, a),
        ask(100_000, a, 10),
        ask(100_016, b, 500),
        ask(100_032, a, 0),
        ask(100_032, c, 4000),
        ask(100_048, b, 77),
        due(101_500, b),
        due(102_500, a),
        due(107_500, c),
        ask(112_499, a, 4000),
        ask(112_499, b, 0),
        due(112_500, a),
        QueueCall::Sent { now: 113_000, account: c },
        due(113_500, b),
        ask(113_500, b, 500),
        ask(114_000, b, 500),
        due(114_500, b),
        ask(114_600, a, 0),
        ask(113_000, b, 0),
    ];
    lemma_gap_of_a_small_seed(500);
    lemma_gap_of_a_small_seed(4000);
    lemma_run_starts(bounds, calls, a, b, c);
    lemma_run_goes_on(bounds, calls, 0, a, b, c);
    lemma_run_goes_on(bounds, calls, 1, a, b, c);
    lemma_run_goes_on(bounds, calls, 2, a, b, c);
    lemma_run_goes_on(bounds, calls, 3, a, b, c);
    lemma_run_goes_on(bounds, calls, 4, a, b, c);
    lemma_run_goes_on(bounds, calls, 5, a, b, c);
    lemma_run_goes_on(bounds, calls, 6, a, b, c);
    lemma_run_goes_on(bounds, calls, 7, a, b, c);
    lemma_run_goes_on(bounds, calls, 8, a, b, c);
    lemma_run_goes_on(bounds, calls, 9, a, b, c);
    lemma_run_goes_on(bounds, calls, 10, a, b, c);
    lemma_run_goes_on(bounds, calls, 11, a, b, c);
    lemma_run_goes_on(bounds, calls, 12, a, b, c);
    lemma_run_goes_on(bounds, calls, 13, a, b, c);
    lemma_run_goes_on(bounds, calls, 14, a, b, c);
    lemma_run_goes_on(bounds, calls, 15, a, b, c);
    lemma_run_goes_on(bounds, calls, 16, a, b, c);
    lemma_run_goes_on(bounds, calls, 17, a, b, c);
    lemma_run_goes_on(bounds, calls, 18, a, b, c);
    lemma_run_goes_on(bounds, calls, 19, a, b, c);
}

/// The second of two asks of different accounts, the first at 50 000.
proof fn lemma_second_ask(a: AcctId, b: AcctId, now: u64, seed: u64)
    requires
        a != b,
        50_000 <= now <= 60_000,
        seed <= 4000,
    ensures
        ({
            let first = QueueCall::Ask { now: 50_000, draw: Draw { account: a, seed: 0 } };
            let second = QueueCall::Ask { now, draw: Draw { account: b, seed } };
            let turn = 51_000 + seed;
            spec_answer(GapBounds { min: 1000, max: 5000 }, seq![first, second], 1) == if turn
                > now {
                turn
            } else {
                now as int
            }
        }),
{
    let bounds = GapBounds { min: 1000, max: 5000 };
    let calls = seq![ask(50_000, a, 0), ask(now, b, seed)];
    lemma_gap_of_a_small_seed(seed);
    lemma_run_goes_on(bounds, calls, 0, a, b, b);
    lemma_run_goes_on(bounds, calls, 1, a, b, b);
}

/// TM-13, TM-14 in values: how long after another account's turn an ask goes
/// at once. With a gap of 1000 from 1000 on; with one of 5000 from 5000 on,
/// and one unit earlier it waits that unit.
pub proof fn lemma_tm13_at_once_in_values(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let first = QueueCall::Ask { now: 50_000, draw: Draw { account: a, seed: 0 } };
            let after = |now: u64, seed: u64|
                spec_answer(
                    bounds,
                    seq![first, QueueCall::Ask { now, draw: Draw { account: b, seed } }],
                    1,
                );
            &&& after(50_000, 0) == 51_000
            &&& after(50_999, 0) == 51_000
            &&& after(51_000, 0) == 51_000
            &&& after(51_001, 0) == 51_001
            &&& after(54_999, 0) == 54_999
            &&& after(54_999, 4000) == 55_000
            &&& after(55_000, 4000) == 55_000
            &&& after(55_001, 4000) == 55_001
        }),
{
    lemma_second_ask(a, b, 50_000, 0);
    lemma_second_ask(a, b, 50_999, 0);
    lemma_second_ask(a, b, 51_000, 0);
    lemma_second_ask(a, b, 51_001, 0);
    lemma_second_ask(a, b, 54_999, 0);
    lemma_second_ask(a, b, 54_999, 4000);
    lemma_second_ask(a, b, 55_000, 4000);
    lemma_second_ask(a, b, 55_001, 4000);
}

/// TM-21 to TM-25 in values: a stall ends the timers of two accounts together
/// (the audit's finding 1). One sends; the other waits until the least gap is
/// over, asks for a new turn, and the first's next one counts from that.
pub proof fn lemma_tm21_to_tm25_a_stall_in_values(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let calls = seq![
                QueueCall::Ask { now: 100_000, draw: Draw { account: a, seed: 0 } },
                QueueCall::Due { now: 100_000, account: a },
                QueueCall::Ask { now: 100_010, draw: Draw { account: b, seed: 0 } },
                QueueCall::Ask { now: 100_020, draw: Draw { account: a, seed: 0 } },
                // 4, 5. Both timers end late. The second account sends, and
                // the first is held back.
                QueueCall::Due { now: 109_000, account: b },
                QueueCall::Due { now: 109_000, account: a },
                // 6. After the wait it asks: its gap, 1500, after that send.
                QueueCall::Ask { now: 110_000, draw: Draw { account: a, seed: 500 } },
                // 7. The second asks: its gap, 1000, after the new turn.
                QueueCall::Ask { now: 110_001, draw: Draw { account: b, seed: 0 } },
                QueueCall::Due { now: 110_500, account: a },
                // 9, 10. One millisecond early the second is held back, and
                // at the time it was told it is let through (TM-25).
                QueueCall::Due { now: 111_499, account: b },
                QueueCall::Due { now: 111_500, account: b },
            ];
            &&& spec_answer(bounds, calls, 2) == 101_000
            &&& spec_answer(bounds, calls, 3) == 102_000
            &&& goes(bounds, calls, 4)
            &&& spec_answer(bounds, calls, 5) == 110_000
            &&& !goes(bounds, calls, 5)
            &&& spec_answer(bounds, calls, 6) == 110_500
            &&& spec_answer(bounds, calls, 7) == 111_500
            &&& goes(bounds, calls, 8)
            &&& spec_answer(bounds, calls, 9) == 111_500
            &&& !goes(bounds, calls, 9)
            &&& goes(bounds, calls, 10)
        }),
{
    hide(mark_of);
    let bounds = GapBounds { min: 1000, max: 5000 };
    let calls = seq![
        ask(100_000, a, 0),
        due(100_000, a),
        ask(100_010, b, 0),
        ask(100_020, a, 0),
        due(109_000, b),
        due(109_000, a),
        ask(110_000, a, 500),
        ask(110_001, b, 0),
        due(110_500, a),
        due(111_499, b),
        due(111_500, b),
    ];
    lemma_gap_of_a_small_seed(500);
    lemma_run_starts(bounds, calls, a, b, b);
    lemma_run_goes_on(bounds, calls, 0, a, b, b);
    lemma_run_goes_on(bounds, calls, 1, a, b, b);
    lemma_run_goes_on(bounds, calls, 2, a, b, b);
    lemma_run_goes_on(bounds, calls, 3, a, b, b);
    lemma_run_goes_on(bounds, calls, 4, a, b, b);
    lemma_run_goes_on(bounds, calls, 5, a, b, b);
    lemma_run_goes_on(bounds, calls, 6, a, b, b);
    lemma_run_goes_on(bounds, calls, 7, a, b, b);
    lemma_run_goes_on(bounds, calls, 8, a, b, b);
    lemma_run_goes_on(bounds, calls, 9, a, b, b);
    lemma_run_goes_on(bounds, calls, 10, a, b, b);
}

/// TM-20. The end of the clock in values: the last time a `u64` holds is
/// where a turn past it stands, an account held back is let through there,
/// and nothing overflows.
pub proof fn lemma_tm20_the_end_of_the_clock_in_values(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let calls = seq![
                QueueCall::Ask {
                    now: (u64::MAX - 1200) as u64,
                    draw: Draw { account: a, seed: 3 },
                },
                QueueCall::Ask {
                    now: (u64::MAX - 1200) as u64,
                    draw: Draw { account: b, seed: 0 },
                },
                QueueCall::Ask {
                    now: (u64::MAX - 1100) as u64,
                    draw: Draw { account: a, seed: 0 },
                },
                QueueCall::Sent { now: (u64::MAX - 300) as u64, account: a },
                QueueCall::Due { now: (u64::MAX - 200) as u64, account: b },
                QueueCall::Due { now: u64::MAX, account: b },
            ];
            &&& spec_answer(bounds, calls, 0) == u64::MAX - 1200
            &&& spec_answer(bounds, calls, 1) == u64::MAX - 200
            &&& spec_answer(bounds, calls, 2) == u64::MAX
            &&& spec_answer(bounds, calls, 4) == u64::MAX
            &&& !goes(bounds, calls, 4)
            &&& goes(bounds, calls, 5)
        }),
{
    let bounds = GapBounds { min: 1000, max: 5000 };
    let calls = seq![
        ask((u64::MAX - 1200) as u64, a, 3),
        ask((u64::MAX - 1200) as u64, b, 0),
        ask((u64::MAX - 1100) as u64, a, 0),
        QueueCall::Sent { now: (u64::MAX - 300) as u64, account: a },
        due((u64::MAX - 200) as u64, b),
        due(u64::MAX, b),
    ];
    lemma_run_goes_on(bounds, calls, 0, a, b, b);
    lemma_run_goes_on(bounds, calls, 1, a, b, b);
    lemma_run_goes_on(bounds, calls, 2, a, b, b);
    lemma_run_goes_on(bounds, calls, 3, a, b, b);
    lemma_run_goes_on(bounds, calls, 4, a, b, b);
    lemma_run_goes_on(bounds, calls, 5, a, b, b);
}

} // verus!
