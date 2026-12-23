// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Timed delays: how long kyubi waits before something an account does, from
//! random bits the shell draws, so that accounts are not linked by acting at
//! the same moment (D11).
//!
//! Component 11 of [verification.md](../../../docs/verification.md), "Timing
//! schedule", properties TM-1 to TM-7 and TM-9 to TM-20. TM-8, which bounded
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
//!   no list of them exists beforehand (D332).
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

/// TM-13, TM-14, TM-18. The greatest gap under `bounds`: `bounds.max`, and
/// the least gap when the bounds are the wrong way round.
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
    /// The turns given and not forgotten, one an account at most, in the
    /// order they were given, which is the order of their times.
    pub turns: Seq<Turn>,
    /// The latest time the queue was asked at, 0 before the first ask.
    pub clock: u64,
    /// The bounds of the gap between two accounts' turns.
    pub bounds: GapBounds,
}

/// One ask of a [`TurnQueue`]: when, and the account with its seed.
pub ghost struct TurnAsk {
    /// The time of the ask, as the shell's clock gave it.
    pub now: u64,
    /// The account that asks, and the seed drawn for this ask.
    pub draw: Draw,
}

/// TM-11. The time an ask counts as made at: `now`, and the queue's clock
/// when `now` is earlier than that.
pub open spec fn spec_ask_time(clock: u64, now: u64) -> u64 {
    if now < clock {
        clock
    } else {
        now
    }
}

/// TM-12. The turn of `account` among `turns` that has not passed at `time`,
/// if it has one: the latest given to it.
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

/// TM-13. Whether no account but `account` has a turn that waits at `time` or
/// went within the greatest gap before it.
pub closed spec fn spec_others_quiet(
    turns: Seq<Turn>,
    account: AcctId,
    time: u64,
    bounds: GapBounds,
) -> bool {
    forall|i: int|
        0 <= i < turns.len() && (#[trigger] turns[i]).account != account ==> turns[i].at
            + spec_gap_most(bounds) < time
}

/// TM-14. The latest of `time` and the times of `turns`.
pub closed spec fn spec_latest(turns: Seq<Turn>, time: u64) -> u64
    decreases turns.len(),
{
    if turns.len() == 0 {
        time
    } else {
        let before = spec_latest(turns.drop_last(), time);
        if turns.last().at > before {
            turns.last().at
        } else {
            before
        }
    }
}

/// TM-12 to TM-14. The time of the turn an ask at `time` gets, where `turns`
/// were given before it: the account's own turn that has not passed; else
/// `time` itself where the others are quiet; else a gap after the latest
/// turn, or after `time` when that is later. A time past the last one a
/// `u64` holds is that last one (TM-20).
pub closed spec fn spec_turn_at(turns: Seq<Turn>, time: u64, draw: Draw, bounds: GapBounds) -> u64 {
    match spec_own_turn(turns, draw.account, time) {
        Some(at) => at,
        None => if spec_others_quiet(turns, draw.account, time, bounds) {
            time
        } else {
            let at = spec_latest(turns, time) + spec_gap(draw.seed, bounds);
            if at > u64::MAX {
                u64::MAX
            } else {
                at as u64
            }
        },
    }
}

/// TM-18. The turns of `turns` still held after an ask at `time`: those that
/// wait or went no longer ago than the greatest gap.
pub closed spec fn spec_recent(turns: Seq<Turn>, time: u64, bounds: GapBounds) -> Seq<Turn> {
    turns.filter(|turn: Turn| turn.at + spec_gap_most(bounds) >= time)
}

/// TM-11 to TM-18. The queue after an ask at `now`: its clock is the ask's
/// time, the turns that went longer ago than the greatest gap are forgotten,
/// and an account that got a new turn has that one in place of its old one.
pub closed spec fn spec_asked(queue: QueueModel, now: u64, draw: Draw) -> QueueModel {
    let time = spec_ask_time(queue.clock, now);
    let recent = spec_recent(queue.turns, time, queue.bounds);
    QueueModel {
        turns: if spec_own_turn(queue.turns, draw.account, time) is Some {
            recent
        } else {
            recent.filter(|turn: Turn| turn.account != draw.account).push(
                Turn {
                    account: draw.account,
                    at: spec_turn_at(queue.turns, time, draw, queue.bounds),
                },
            )
        },
        clock: time,
        bounds: queue.bounds,
    }
}

/// TM-15, TM-17, TM-18. What holds of a queue at all times: no account has
/// two turns; a later turn stands at least the least gap after each earlier
/// one, or at the last time a `u64` holds; and no turn stands further than
/// the greatest gap after the one before it, or after the clock when that is
/// later.
pub closed spec fn queue_ok(queue: QueueModel) -> bool {
    &&& forall|i: int, k: int|
        0 <= i < k < queue.turns.len() ==> (#[trigger] queue.turns[i]).account != (
        #[trigger] queue.turns[k]).account && (queue.turns[i].at + spec_gap_floor(queue.bounds)
            <= queue.turns[k].at || queue.turns[k].at == u64::MAX)
    &&& forall|k: int|
        0 <= k < queue.turns.len() ==> (#[trigger] queue.turns[k]).at <= spec_latest(
            queue.turns.take(k),
            queue.clock,
        ) + spec_gap_most(queue.bounds)
}

/// TM-17. The turns of accounts other than `account` that wait at `time`:
/// theirs is still to come.
pub open spec fn others_waiting(turns: Seq<Turn>, account: AcctId, time: u64) -> Seq<Turn> {
    turns.filter(|turn: Turn| turn.account != account && turn.at > time)
}

/// TM-15 to TM-18. The queue after a whole run of asks, from an empty one.
pub closed spec fn spec_run(bounds: GapBounds, asks: Seq<TurnAsk>) -> QueueModel
    decreases asks.len(),
{
    if asks.len() == 0 {
        QueueModel { turns: Seq::empty(), clock: 0, bounds }
    } else {
        spec_asked(spec_run(bounds, asks.drop_last()), asks.last().now, asks.last().draw)
    }
}

/// TM-15 to TM-18. When ask `k` of a run goes, given what the queue holds by
/// then.
pub closed spec fn spec_given(bounds: GapBounds, asks: Seq<TurnAsk>, k: int) -> u64 {
    let queue = spec_run(bounds, asks.take(k));
    spec_turn_at(queue.turns, spec_ask_time(queue.clock, asks[k].now), asks[k].draw, queue.bounds)
}

/// TM-11. When ask `k` of a run counts as made: at the latest of the times of
/// the asks up to it, itself included.
pub open spec fn asked_at(asks: Seq<TurnAsk>, k: int) -> u64
    decreases k + 1,
{
    if k < 0 {
        0
    } else if asks[k].now > asked_at(asks, k - 1) {
        asks[k].now
    } else {
        asked_at(asks, k - 1)
    }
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

/// The turn of an account in a [`TurnQueue`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// The account.
    pub account: AcctId,
    /// When its requests go, on the clock the queue is asked with.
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
/// for all its turns and a turn is forgotten only when no later ask could
/// count it.
pub struct TurnQueue {
    turns: Vec<Turn>,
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
        QueueModel { turns: self.turns@, clock: self.clock, bounds: self.bounds }
    }
}

impl TurnQueue {
    /// A queue that has given no turn. The gap between two accounts' turns
    /// will lie within `bounds`, in the unit of the clock the queue is asked
    /// with; it is at least one unit, and `bounds.min` when the bounds are
    /// the wrong way round, as in [`fan_out_schedule`] (TM-3).
    pub fn new(bounds: GapBounds) -> (queue: TurnQueue)
        ensures
            queue@ == spec_run(bounds, Seq::empty()),
            // In literal terms: no turn, and a clock that has not started.
            queue@.turns.len() == 0,
            queue@.clock == 0,
            queue@.bounds == bounds,
    {
        TurnQueue { turns: Vec::new(), clock: 0, bounds }
    }

    /// Decides when the requests of `draw`'s account go that a step asks for
    /// at `now`, and notes the turn. The answer is how long to wait from
    /// `now`, in the unit of the clock: none for at once.
    ///
    /// The shell reads `now` from a monotonic clock and draws a fresh seed
    /// for each ask; it asks at each request, waits as told and then sends.
    /// A turn stands whether or not anything is sent at it.
    ///
    /// - TM-11: the turn is never before its ask. A `now` earlier than one
    ///   the queue was asked with before counts as that one.
    /// - TM-12: an account whose turn has not passed goes with that turn and
    ///   gets no second one.
    /// - TM-13: it goes at once exactly when no other account's turn waits or
    ///   went within the greatest gap.
    /// - TM-14: otherwise its turn is a gap after the latest turn, or after
    ///   the ask when that is later: `delay_in` of its own seed between the
    ///   least gap and `bounds.max`, as in a fan-out (TM-1, TM-3).
    /// - TM-15: its turn is at least the least gap away from every other
    ///   account's.
    /// - TM-16: no other turn changes.
    /// - TM-17: it waits at most the greatest gap for each other account that
    ///   waits, and one more.
    /// - TM-18: turns that went longer ago than the greatest gap are
    ///   forgotten, which changes no later answer; an account has one turn.
    /// - TM-20: the function has no precondition and never panics. A turn
    ///   that would lie past the last time a `u64` holds is at that time.
    pub fn ask(&mut self, now: u64, draw: Draw) -> (wait: u64)
        ensures
            final(self)@ == spec_asked(old(self)@, now, draw),
            now + wait == spec_turn_at(
                old(self)@.turns,
                spec_ask_time(old(self)@.clock, now),
                draw,
                old(self)@.bounds,
            ),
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
            // TM-13. Without one it goes at once exactly when every other
            // account's turn went longer ago than the greatest gap.
            ({
                let before = old(self)@.turns;
                let time = final(self)@.clock;
                (forall|i: int|
                    0 <= i < before.len() && (#[trigger] before[i]).account == draw.account
                        ==> before[i].at < time) && time < u64::MAX ==> (now + wait == time
                    <==> forall|i: int|
                    0 <= i < before.len() && (#[trigger] before[i]).account != draw.account ==> time
                        - before[i].at > spec_gap_most(old(self)@.bounds))
            }),
            // TM-14. Without one, and not at once, it goes a gap of its own
            // seed after the latest of its ask and the turns.
            ({
                let before = old(self)@.turns;
                let time = final(self)@.clock;
                let bounds = old(self)@.bounds;
                let base = now + wait - spec_delay_in(
                    draw.seed,
                    spec_gap_floor(bounds),
                    bounds.max,
                );
                (forall|i: int|
                    0 <= i < before.len() && (#[trigger] before[i]).account == draw.account
                        ==> before[i].at < time) && time < now + wait < u64::MAX ==> {
                    &&& base >= time
                    &&& forall|i: int| 0 <= i < before.len() ==> base >= (#[trigger] before[i]).at
                    &&& base == time || exists|i: int|
                        0 <= i < before.len() && base == (#[trigger] before[i]).at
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
            // were, exactly those that wait or went within the greatest gap;
            // its account has the turn given and no other.
            ({
                let before = old(self)@.turns;
                let after = final(self)@.turns;
                let most = spec_gap_most(old(self)@.bounds);
                &&& after.contains(Turn { account: draw.account, at: (now + wait) as u64 })
                &&& forall|turn: Turn|
                    turn.account != draw.account ==> (#[trigger] after.contains(turn)
                        <==> before.contains(turn) && final(self)@.clock - turn.at <= most)
                &&& forall|i: int, k: int|
                    0 <= i < k < after.len() ==> (#[trigger] after[i]).account != (
                    #[trigger] after[k]).account
            }),
            // TM-17. The bound on the wait.
            ({
                let time = final(self)@.clock;
                let others = others_waiting(old(self)@.turns, draw.account, time).len();
                now + wait - time <= (others + 1) * spec_gap_most(old(self)@.bounds)
            }),
    {
        // Unproved: the frozen spec of D332 (TODO.md, "The timeline list's
        // fan-out spans frames through one schedule in the core").
        let _unread = (now, draw, self.turns.len(), self.clock, self.bounds);
        0
    }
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

/// TM-12 to TM-14, TM-18. A run of asks answered from everything that went
/// before, in literal terms: each ask is judged by the turns of all the asks
/// before it, however long ago, and none is left out because the queue forgot
/// it.
///
/// Ask `k` goes with a turn of its account's that has not passed. Without
/// one it goes at once when every other account's turn went longer ago than
/// the greatest gap, and otherwise its gap after the latest of its own time
/// and all the turns.
pub proof fn lemma_tm18_nothing_forgotten_would_change_an_answer(
    bounds: GapBounds,
    asks: Seq<TurnAsk>,
    k: int,
)
    requires
        0 <= k < asks.len(),
    ensures
        forall|i: int|
            0 <= i < k && asks[i].draw.account == asks[k].draw.account && #[trigger] spec_given(
                bounds,
                asks,
                i,
            ) >= asked_at(asks, k) ==> spec_given(bounds, asks, k) == spec_given(bounds, asks, i),
        (forall|i: int|
            0 <= i < k && asks[i].draw.account == asks[k].draw.account ==> #[trigger] spec_given(
                bounds,
                asks,
                i,
            ) < asked_at(asks, k)) ==> {
            let quiet = forall|i: int|
                0 <= i < k && asks[i].draw.account != asks[k].draw.account
                    ==> #[trigger] spec_given(bounds, asks, i) + spec_gap_most(bounds) < asked_at(
                    asks,
                    k,
                );
            &&& quiet ==> spec_given(bounds, asks, k) == asked_at(asks, k)
            &&& !quiet ==> {
                let at = spec_given(bounds, asks, k);
                let gap = spec_delay_in(asks[k].draw.seed, spec_gap_floor(bounds), bounds.max);
                &&& at < u64::MAX ==> {
                    &&& at - gap >= asked_at(asks, k)
                    &&& forall|i: int|
                        0 <= i < k ==> at - gap >= #[trigger] spec_given(bounds, asks, i)
                    &&& at - gap == asked_at(asks, k) || exists|i: int|
                        0 <= i < k && at - gap == #[trigger] spec_given(bounds, asks, i)
                }
                &&& at == u64::MAX ==> asked_at(asks, k) + gap >= u64::MAX || exists|i: int|
                    0 <= i < k && #[trigger] spec_given(bounds, asks, i) + gap >= u64::MAX
            }
        },
{
}

/// TM-15. Separation, over a whole run: of any two asks of different
/// accounts, in whatever order and in however many frames they came, one
/// goes at least the least gap after the other. The one exception is a turn
/// at the last time a `u64` holds (TM-20).
pub proof fn lemma_tm15_turns_of_different_accounts_are_apart(
    bounds: GapBounds,
    asks: Seq<TurnAsk>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < asks.len(),
        asks[i].draw.account != asks[k].draw.account,
    ensures
        ({
            let one = spec_given(bounds, asks, i);
            let other = spec_given(bounds, asks, k);
            ||| other >= one + spec_gap_floor(bounds)
            ||| one >= other + spec_gap_floor(bounds)
            ||| one == u64::MAX
            ||| other == u64::MAX
        }),
        spec_gap_floor(bounds) >= bounds.min,
        spec_gap_floor(bounds) >= 1,
{
}

/// TM-16. A turn once given does not move, over a whole run: every later ask
/// of its account up to its time gets that time, whatever other accounts
/// asked in between.
pub proof fn lemma_tm16_a_turn_stands_until_it_comes(
    bounds: GapBounds,
    asks: Seq<TurnAsk>,
    i: int,
    k: int,
)
    requires
        0 <= i < k < asks.len(),
        asks[i].draw.account == asks[k].draw.account,
        asked_at(asks, k) <= spec_given(bounds, asks, i),
    ensures
        spec_given(bounds, asks, k) == spec_given(bounds, asks, i),
{
}

/// TM-17. An account that no other asked beside never waits: while every ask
/// of a run is its own, each goes at the time it is asked.
pub proof fn lemma_tm17_an_account_alone_never_waits(bounds: GapBounds, asks: Seq<TurnAsk>, k: int)
    requires
        0 <= k < asks.len(),
        forall|i: int| 0 <= i < k ==> (#[trigger] asks[i]).draw.account == asks[k].draw.account,
    ensures
        spec_given(bounds, asks, k) == asked_at(asks, k),
{
}

/// TM-19. A seed is read only where a gap is drawn: an ask that goes with a
/// turn of its account's, or at once, is answered the same with any seed.
/// Where a gap is drawn, two seeds move the turn by the difference of their
/// own gaps and by nothing else.
pub proof fn lemma_tm19_a_seed_moves_its_own_gap_alone(
    turns: Seq<Turn>,
    time: u64,
    draw: Draw,
    seed: u64,
    bounds: GapBounds,
)
    ensures
        ({
            let other = Draw { account: draw.account, seed };
            let at = spec_turn_at(turns, time, draw, bounds);
            let at_other = spec_turn_at(turns, time, other, bounds);
            &&& at == time ==> at_other == time
            &&& turns.contains(Turn { account: draw.account, at }) && at >= time ==> at_other == at
            &&& at != at_other && at < u64::MAX && at_other < u64::MAX ==> at - at_other
                == spec_delay_in(draw.seed, spec_gap_floor(bounds), bounds.max) - spec_delay_in(
                seed,
                spec_gap_floor(bounds),
                bounds.max,
            )
        }),
{
}

/// TM-11 to TM-18 in values, with the gaps of the timeline list, 1000 to 5000
/// milliseconds: three accounts whose panels ask in different frames of one
/// drag (B55), and what comes after it.
pub proof fn lemma_tm11_to_tm18_a_drag_in_values(a: AcctId, b: AcctId, c: AcctId)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let asks = seq![
            // The first account goes at once.

                TurnAsk { now: 100_000, draw: Draw { account: a, seed: 9 } },
                // A second panel of the same account in the same frame goes
                // with it.
                TurnAsk { now: 100_000, draw: Draw { account: a, seed: 10 } },
                // Another account, one frame later: its gap, 1500, after now.
                TurnAsk { now: 100_016, draw: Draw { account: b, seed: 500 } },
                // The first account again, just after its own turn went: it
                // waits its gap, 1000, after the second's turn.
                TurnAsk { now: 100_032, draw: Draw { account: a, seed: 0 } },
                // A third: its gap, 5000, after that.
                TurnAsk { now: 100_032, draw: Draw { account: c, seed: 4000 } },
                // The second again before its turn, and at its turn.
                TurnAsk { now: 100_048, draw: Draw { account: b, seed: 77 } },
                TurnAsk { now: 101_516, draw: Draw { account: b, seed: 78 } },
                // The greatest gap after the last turn still waits, 1000.
                TurnAsk { now: 112_516, draw: Draw { account: a, seed: 0 } },
                // Longer after the last turn than that goes at once.
                TurnAsk { now: 118_517, draw: Draw { account: b, seed: 5 } },
                // The third, within the greatest gap of it: 1000 after now.
                TurnAsk { now: 118_600, draw: Draw { account: c, seed: 0 } },
                // A clock that went back counts as it stood: the second's
                // turn has passed, and it waits its gap after the third's.
                TurnAsk { now: 118_500, draw: Draw { account: b, seed: 0 } },
            ];
            &&& spec_given(bounds, asks, 0) == 100_000
            &&& spec_given(bounds, asks, 1) == 100_000
            &&& spec_given(bounds, asks, 2) == 101_516
            &&& spec_given(bounds, asks, 3) == 102_516
            &&& spec_given(bounds, asks, 4) == 107_516
            &&& spec_given(bounds, asks, 5) == 101_516
            &&& spec_given(bounds, asks, 6) == 101_516
            &&& spec_given(bounds, asks, 7) == 113_516
            &&& spec_given(bounds, asks, 8) == 118_517
            &&& spec_given(bounds, asks, 9) == 119_600
            &&& spec_given(bounds, asks, 10) == 120_600
        }),
{
}

/// TM-20. The end of the clock in values: the last time a `u64` holds is
/// where a turn past it stands, and nothing overflows.
pub proof fn lemma_tm20_the_end_of_the_clock_in_values(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        ({
            let bounds = GapBounds { min: 1000, max: 5000 };
            let asks = seq![
                TurnAsk { now: (u64::MAX - 1200) as u64, draw: Draw { account: a, seed: 3 } },
                TurnAsk { now: (u64::MAX - 1200) as u64, draw: Draw { account: b, seed: 0 } },
                TurnAsk { now: (u64::MAX - 1100) as u64, draw: Draw { account: a, seed: 0 } },
                TurnAsk { now: u64::MAX, draw: Draw { account: b, seed: 0 } },
            ];
            &&& spec_given(bounds, asks, 0) == u64::MAX - 1200
            &&& spec_given(bounds, asks, 1) == u64::MAX - 200
            &&& spec_given(bounds, asks, 2) == u64::MAX
            &&& spec_given(bounds, asks, 3) == u64::MAX
        }),
{
}

} // verus!
