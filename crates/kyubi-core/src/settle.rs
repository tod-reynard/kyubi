// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The idle settle rule: whether a running app has settled, from the
//! observations `kyubi-ctl` polls it for.
//!
//! Component 33 of [verification.md](../../../docs/verification.md),
//! properties IS-1 to IS-6. A live app has no `run_until_parked`, so
//! `kyubi-ctl wait idle` and the settle of `do`, `keys` and `type` poll the
//! app's `idle` request
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#waiting-for-idle)).
//! The app answers each poll after drawing a frame, with its busy counter
//! and its two revisions. Whether those answers show a settled app is a
//! decision over plain data (D15), written as a synchronous step (D18):
//!
//! - [`Settle::start`] begins a wait with its quiet period;
//! - [`Settle::observe`] takes one [`Observation`] and says whether the app
//!   has settled: nothing is busy, and neither revision has moved between
//!   two observations at least the quiet period apart.
//!
//! The clock is the caller's: an observation carries the time it was made
//! at, in milliseconds, and the rule never reads one. Nothing here holds a
//! Matrix identifier.
use vstd::prelude::*;

verus! {

/// IS-2. Whether two observations show the same state of the app: neither
/// revision differs.
pub closed spec fn spec_same_state(a: Observation, b: Observation) -> bool {
    a.revision == b.revision && a.data_revision == b.data_revision
}

/// IS-1, IS-2. Whether an observation continues the still run that ends at
/// `last`: nothing was busy at it, and it shows `last`'s state.
pub closed spec fn spec_still_with(seen: Observation, last: Observation) -> bool {
    seen.busy == 0 && spec_same_state(seen, last)
}

/// IS-2. Where the still run that ends at the last observation starts: the
/// earliest observation from which on nothing was busy and no revision
/// differs from the last one's. For a history whose last observation is busy
/// the answer has no meaning.
pub closed spec fn spec_run_start(history: Seq<Observation>) -> int
    decreases history.len(),
{
    if history.len() <= 1 {
        0
    } else if spec_still_with(history[history.len() - 2], history.last()) {
        spec_run_start(history.drop_last())
    } else {
        history.len() - 1
    }
}

/// The time between two observations as the rule counts it: nothing when
/// the later one carries the earlier time, as a clock that was set back
/// gives.
pub closed spec fn spec_elapsed(from_ms: u64, to_ms: u64) -> int {
    if to_ms >= from_ms {
        to_ms - from_ms
    } else {
        0
    }
}

/// IS-1 to IS-4. Whether the app has settled after a history of
/// observations: nothing is busy at the last one, the still run that ends
/// there holds an earlier observation, and the run's first observation was
/// made at least the quiet period before the last.
pub closed spec fn spec_settled(quiet_ms: u64, history: Seq<Observation>) -> bool {
    &&& history.len() > 0
    &&& history.last().busy == 0
    &&& spec_run_start(history) < history.len() - 1
    &&& spec_elapsed(history[spec_run_start(history)].at_ms, history.last().at_ms) >= quiet_ms
}

/// Whether the times of a history never go back.
pub open spec fn spec_clock_never_goes_back(history: Seq<Observation>) -> bool {
    forall|i: int, j: int|
        #![trigger history[i], history[j]]
        0 <= i <= j < history.len() ==> history[i].at_ms <= history[j].at_ms
}

/// One answer to an `idle` poll, which the app gives after it drew a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    /// When the observation was made, in milliseconds on the caller's
    /// clock.
    pub at_ms: u64,
    /// The app's busy counter: the work the interface is waiting for.
    pub busy: u64,
    /// The state revision, which every change of a view model or of core
    /// state raises.
    pub revision: u64,
    /// The data revision.
    pub data_revision: u64,
}

/// The still run a wait is in: the state it shows and when it began.
#[derive(Clone, Copy)]
struct Still {
    /// The state revision of the run.
    revision: u64,
    /// The data revision of the run.
    data_revision: u64,
    /// When the run's first observation was made.
    since_ms: u64,
}

/// One wait for idle: the quiet period, and what the rule keeps of the
/// observations made so far. Its fields are private: a wait begins with
/// [`Settle::start`] and moves only by [`Settle::observe`].
pub struct Settle {
    /// How long the revisions must stay still.
    quiet_ms: u64,
    /// The still run that ends at the last observation, when nothing was
    /// busy at it.
    still: Option<Still>,
    /// Every observation made so far, in order. It is ghost state, erased
    /// from the built code; the underscore tells rustc the field is unread
    /// there on purpose.
    _seen: Ghost<Seq<Observation>>,
}

impl Settle {
    /// The quiet period of this wait, in milliseconds.
    pub closed spec fn quiet_ms(self) -> u64 {
        self.quiet_ms
    }

    /// The observations this wait has taken, in order.
    pub closed spec fn seen(self) -> Seq<Observation> {
        self._seen@
    }

    /// What the rule keeps is the still run of the observations it took: no
    /// run when there is none yet or something was busy at the last one,
    /// and otherwise the last observation's state with the time of the
    /// run's first observation.
    #[verifier::type_invariant]
    spec fn keeps_the_still_run(self) -> bool {
        let history = self._seen@;
        match self.still {
            None => history.len() == 0 || history.last().busy != 0,
            Some(still) => {
                &&& history.len() > 0
                &&& history.last().busy == 0
                &&& still.revision == history.last().revision
                &&& still.data_revision == history.last().data_revision
                &&& still.since_ms == history[spec_run_start(history)].at_ms
            },
        }
    }

    /// Begins a wait for idle with the quiet period `quiet_ms`, in
    /// milliseconds: no observation has been made.
    ///
    /// IS-6: the function has no precondition and never panics.
    pub fn start(quiet_ms: u64) -> (wait: Settle)
        ensures
            wait.quiet_ms() == quiet_ms,
            wait.seen() == Seq::<Observation>::empty(),
    {
        Settle { quiet_ms, still: None, _seen: Ghost(Seq::empty()) }
    }

    /// Takes one observation, made after the app drew a frame, and says
    /// whether the app has settled. The answer is for the observations
    /// taken so far, this one included.
    ///
    /// - IS-1: never while something is busy, and a busy observation ends
    ///   the still run.
    /// - IS-2: only when nothing was busy and neither revision moved between
    ///   two observations at least the quiet period apart.
    /// - IS-3: with a clock that never goes back, whenever that holds.
    /// - IS-4: never on the first observation of a still run, whatever the
    ///   quiet period.
    /// - IS-5: a clock that went back counts as no time passed.
    /// - IS-6: the function has no precondition and never panics.
    pub fn observe(self, seen: Observation) -> (r: (Settle, bool))
        ensures
            r.0.quiet_ms() == self.quiet_ms(),
            r.0.seen() == self.seen().push(seen),
            r.1 == spec_settled(self.quiet_ms(), self.seen().push(seen)),
    {
        proof {
            use_type_invariant(&self);
        }
        let ghost before = self._seen@;
        let ghost after = before.push(seen);
        proof {
            assert(after.drop_last() =~= before);
        }
        let quiet_ms = self.quiet_ms;
        if seen.busy != 0 {
            return (Settle { quiet_ms, still: None, _seen: Ghost(after) }, false);
        }
        match self.still {
            Some(still) if still.revision == seen.revision && still.data_revision
                == seen.data_revision => {
                proof {
                    // The run goes on, from where it started.
                    lemma_run(before);
                }
                // A clock that was set back counts as no time passed (IS-5).
                let elapsed = seen.at_ms.saturating_sub(still.since_ms);
                let settled = elapsed >= quiet_ms;
                (Settle { quiet_ms, still: Some(still), _seen: Ghost(after) }, settled)
            },
            _ => {
                // A new run starts at this observation.
                let still = Still {
                    revision: seen.revision,
                    data_revision: seen.data_revision,
                    since_ms: seen.at_ms,
                };
                (Settle { quiet_ms, still: Some(still), _seen: Ghost(after) }, false)
            },
        }
    }
}

/// The still run of a history whose last observation is not busy: it starts
/// at an observation of the history, every observation from there on is not
/// busy and shows the last one's state, and the observation before it, if
/// there is one, does not.
proof fn lemma_run(history: Seq<Observation>)
    requires
        history.len() > 0,
        history.last().busy == 0,
    ensures
        0 <= spec_run_start(history) < history.len(),
        forall|j: int|
            spec_run_start(history) <= j < history.len() ==> spec_still_with(
                #[trigger] history[j],
                history.last(),
            ),
        spec_run_start(history) > 0 ==> !spec_still_with(
            history[spec_run_start(history) - 1],
            history.last(),
        ),
    decreases history.len(),
{
    if history.len() > 1 && spec_still_with(history[history.len() - 2], history.last()) {
        let earlier = history.drop_last();
        lemma_run(earlier);
        assert forall|j: int| spec_run_start(history) <= j < history.len() implies spec_still_with(
            #[trigger] history[j],
            history.last(),
        ) by {
            if j < earlier.len() {
                assert(spec_still_with(earlier[j], earlier.last()));
            }
        }
    }
}

/// IS-1. Never while busy: the app has not settled when something is busy
/// at the last observation, and a busy observation ends the still run, so
/// that the next observation starts a new one and does not settle either.
pub proof fn lemma_is1_never_while_busy(
    quiet_ms: u64,
    history: Seq<Observation>,
    busy: Observation,
    next: Observation,
)
    requires
        busy.busy != 0,
    ensures
        history.len() > 0 && history.last().busy != 0 ==> !spec_settled(quiet_ms, history),
        !spec_settled(quiet_ms, history.push(busy)),
        !spec_settled(quiet_ms, history.push(busy).push(next)),
{
}

/// IS-2. Two observations a quiet period apart: when the app has settled,
/// there is an observation before the last one from which on nothing was
/// busy and neither revision differs from the last one's, made at least the
/// quiet period before the last.
pub proof fn lemma_is2_settled_only_after_a_quiet_period(quiet_ms: u64, history: Seq<Observation>)
    requires
        spec_settled(quiet_ms, history),
    ensures
        exists|i: int|
            #![trigger history[i]]
            {
                &&& 0 <= i < history.len() - 1
                &&& forall|j: int|
                    i <= j < history.len() ==> (#[trigger] history[j]).busy == 0
                        && history[j].revision == history.last().revision
                        && history[j].data_revision == history.last().data_revision
                &&& spec_elapsed(history[i].at_ms, history.last().at_ms) >= quiet_ms
                &&& quiet_ms > 0 ==> history.last().at_ms - history[i].at_ms >= quiet_ms
            },
{
    lemma_run(history);
    let i = spec_run_start(history);
    assert forall|j: int| i <= j < history.len() implies (#[trigger] history[j]).busy == 0
        && history[j].revision == history.last().revision && history[j].data_revision
        == history.last().data_revision by {}
}

/// IS-3. With a clock that never goes back the rule misses nothing: when
/// some observation before the last one was made at least the quiet period
/// before it, and from it on nothing was busy and neither revision differs
/// from the last one's, the app has settled.
pub proof fn lemma_is3_a_quiet_period_settles(quiet_ms: u64, history: Seq<Observation>, i: int)
    requires
        spec_clock_never_goes_back(history),
        0 <= i < history.len() - 1,
        forall|j: int|
            i <= j < history.len() ==> (#[trigger] history[j]).busy == 0 && history[j].revision
                == history.last().revision && history[j].data_revision
                == history.last().data_revision,
        history.last().at_ms - history[i].at_ms >= quiet_ms,
    ensures
        spec_settled(quiet_ms, history),
{
    // The observation before the run's start does not continue the run, so
    // the run starts at `i` or before it.
    lemma_run(history);
}

/// IS-4. One observation is never enough: the app has not settled after its
/// first observation, nor at an observation that shows another state than
/// the one before it or that follows a busy one, whatever the quiet period,
/// zero included.
pub proof fn lemma_is4_a_run_needs_two_observations(
    quiet_ms: u64,
    history: Seq<Observation>,
    seen: Observation,
)
    ensures
        history.len() == 0 ==> !spec_settled(quiet_ms, history.push(seen)),
        history.len() > 0 && !spec_same_state(history.last(), seen) ==> !spec_settled(
            quiet_ms,
            history.push(seen),
        ),
        history.len() > 0 && history.last().busy != 0 ==> !spec_settled(
            quiet_ms,
            history.push(seen),
        ),
        spec_settled(quiet_ms, history) ==> history.len() >= 2,
{
}

/// IS-5. A clock that went back counts as no time passed: an observation
/// that carries an earlier time than the first of its still run settles only
/// a wait whose quiet period is zero.
pub proof fn lemma_is5_a_clock_set_back_is_no_time(quiet_ms: u64, history: Seq<Observation>)
    requires
        history.len() > 0,
        history.last().at_ms < history[spec_run_start(history)].at_ms,
    ensures
        spec_settled(quiet_ms, history) ==> quiet_ms == 0,
{
}

/// IS-2. A quiet period of zero still asks for two observations that agree:
/// the app has then settled exactly when nothing is busy at the last
/// observation, nothing was at the one before it, and they show one state.
pub proof fn lemma_is2_no_quiet_period(history: Seq<Observation>)
    requires
        history.len() >= 2,
    ensures
        spec_settled(0, history) <==> history.last().busy == 0 && spec_still_with(
            history[history.len() - 2],
            history.last(),
        ),
{
    if history.last().busy == 0 {
        lemma_run(history);
    }
}

} // verus!
