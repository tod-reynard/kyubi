// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One run at a time: when a piece of work that reads what keeps changing
//! runs again (D1274).
//!
//! Component 211 of [verification.md](../../../docs/verification.md), "One run
//! at a time", properties RU-1 to RU-7. The network map reads an account's
//! rooms and members anew when something changed. Changes come faster than a
//! reading ends, so a reading that each change started again would never
//! end, and one that ignored them would leave the map wrong.
//!
//! The shell keeps one [`Reruns`] for each thing that runs, an account's
//! reading for one, and carries out the [`Act`] of each answer:
//!
//! - [`Reruns::changed`] when what the work reads has changed;
//! - [`Reruns::asked`] when the user waits for it: the view opened, or reads
//!   something else from now on;
//! - [`Reruns::pause_ended`] when the timer of an [`Act::Pause`] ends;
//! - [`Reruns::ended`] when a run ended, with a result or without one;
//! - [`Reruns::closed`] when nobody looks any more. Nothing but ends is told
//!   from then on, until somebody looks again and asks.
use vstd::prelude::*;

verus! {

/// Where the work stands, and what is owed after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reruns {
    /// Nothing runs, and nothing changed since the last run started.
    #[default]
    Idle,
    /// Nothing runs; something changed, and a run starts when the pause ends.
    Pausing,
    /// A run is on its way, and nothing changed since it started.
    Running,
    /// A run is on its way, and something changed since: a pause follows it,
    /// and then another run.
    RunningThenPause,
    /// A run is on its way, and the user waits for another: it follows at
    /// once.
    RunningThenRun,
}

/// What the shell does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing. A pause that goes on is left alone.
    Nothing,
    /// Start the pause, and tell its end to [`Reruns::pause_ended`].
    Pause,
    /// Start a run, and end the pause if there is one. The run's end is told
    /// to [`Reruns::ended`], also where it could not start.
    Run,
}

/// What the shell can tell, for the statements over a whole history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// [`Reruns::changed`].
    Changed,
    /// [`Reruns::asked`].
    Asked,
    /// [`Reruns::pause_ended`].
    PauseEnded,
    /// [`Reruns::ended`].
    Ended,
    /// [`Reruns::closed`].
    Closed,
}

impl Reruns {
    /// Whether a run is on its way.
    pub open spec fn spec_runs(self) -> bool {
        self is Running || self is RunningThenPause || self is RunningThenRun
    }

    /// Whether another run is owed: something changed, or was asked for,
    /// since the last run started.
    pub open spec fn spec_owes(self) -> bool {
        self is Pausing || self is RunningThenPause || self is RunningThenRun
    }

    /// Whether a run is on its way, for the shell to say that it reads.
    pub fn runs(self) -> (r: bool)
        ensures
            r == self.spec_runs(),
            r <==> self != Reruns::Idle && self != Reruns::Pausing,
    {
        matches!(self, Reruns::Running | Reruns::RunningThenPause | Reruns::RunningThenRun)
    }

    /// What the work reads has changed.
    ///
    /// - RU-1: no run starts beside another, and none at all here.
    /// - RU-2: another run is owed from now on.
    /// - RU-3: a pause starts only where nothing runs and none goes on, so
    ///   changes that keep coming never put a run off.
    pub fn changed(self) -> (r: (Reruns, Act))
        ensures
            r.0.spec_owes(),
            r.0.spec_runs() == self.spec_runs(),
            r.1 == Act::Pause <==> self == Reruns::Idle,
            r.1 != Act::Run,
            self == Reruns::Idle ==> r.0 == Reruns::Pausing,
            self == Reruns::Running ==> r.0 == Reruns::RunningThenPause,
            self != Reruns::Idle && self != Reruns::Running ==> r.0 == self,
    {
        match self {
            Reruns::Idle => (Reruns::Pausing, Act::Pause),
            Reruns::Running => (Reruns::RunningThenPause, Act::Nothing),
            Reruns::Pausing | Reruns::RunningThenPause | Reruns::RunningThenRun => (
                self,
                Act::Nothing,
            ),
        }
    }

    /// The user waits for a run.
    ///
    /// - RU-1, RU-4: it starts now exactly where none is on its way, and
    ///   else as soon as that one ends, without a pause.
    pub fn asked(self) -> (r: (Reruns, Act))
        ensures
            r.1 == Act::Run <==> !self.spec_runs(),
            r.1 != Act::Pause,
            !self.spec_runs() ==> r.0 == Reruns::Running,
            self.spec_runs() ==> r.0 == Reruns::RunningThenRun,
    {
        match self {
            Reruns::Idle | Reruns::Pausing => (Reruns::Running, Act::Run),
            Reruns::Running | Reruns::RunningThenPause | Reruns::RunningThenRun => (
                Reruns::RunningThenRun,
                Act::Nothing,
            ),
        }
    }

    /// The pause ended.
    ///
    /// - RU-2: the run that was owed starts.
    /// - RU-1: the end of a pause that was given up changes nothing.
    pub fn pause_ended(self) -> (r: (Reruns, Act))
        ensures
            r.1 == Act::Run <==> self == Reruns::Pausing,
            r.1 != Act::Pause,
            self == Reruns::Pausing ==> r.0 == Reruns::Running,
            self != Reruns::Pausing ==> r.0 == self,
    {
        match self {
            Reruns::Pausing => (Reruns::Running, Act::Run),
            _ => (self, Act::Nothing),
        }
    }

    /// The run ended.
    ///
    /// - RU-2, RU-4: what was asked for meanwhile runs now, and what changed
    ///   meanwhile after a pause.
    /// - RU-5: where neither happened, nothing runs again by itself.
    pub fn ended(self) -> (r: (Reruns, Act))
        ensures
            r.1 == Act::Run <==> self == Reruns::RunningThenRun,
            r.1 == Act::Pause <==> self == Reruns::RunningThenPause,
            self == Reruns::RunningThenRun ==> r.0 == Reruns::Running,
            self == Reruns::RunningThenPause ==> r.0 == Reruns::Pausing,
            self == Reruns::Running ==> r.0 == Reruns::Idle,
            !self.spec_runs() ==> r.0 == self,
    {
        match self {
            Reruns::Running => (Reruns::Idle, Act::Nothing),
            Reruns::RunningThenPause => (Reruns::Pausing, Act::Pause),
            Reruns::RunningThenRun => (Reruns::Running, Act::Run),
            Reruns::Idle | Reruns::Pausing => (self, Act::Nothing),
        }
    }

    /// Nobody looks any more. The shell ends the pause, if there is one, and
    /// lets a run that is on its way end by itself.
    ///
    /// - RU-6: nothing is owed, and a run on its way is still known, so that
    ///   a view that opens again starts none beside it.
    #[must_use]
    pub fn closed(self) -> (r: Reruns)
        ensures
            !r.spec_owes(),
            r.spec_runs() == self.spec_runs(),
            self.spec_runs() ==> r == Reruns::Running,
            !self.spec_runs() ==> r == Reruns::Idle,
    {
        match self {
            Reruns::Idle | Reruns::Pausing => Reruns::Idle,
            Reruns::Running | Reruns::RunningThenPause | Reruns::RunningThenRun => Reruns::Running,
        }
    }
}

/// One step of a history: the state after `told`, and what the shell did.
/// Stated apart from the functions; [`step`]
/// joins the two.
pub open spec fn spec_step(s: Reruns, told: Told) -> (Reruns, Act) {
    match told {
        Told::Changed => match s {
            Reruns::Idle => (Reruns::Pausing, Act::Pause),
            Reruns::Running => (Reruns::RunningThenPause, Act::Nothing),
            _ => (s, Act::Nothing),
        },
        Told::Asked => if s.spec_runs() {
            (Reruns::RunningThenRun, Act::Nothing)
        } else {
            (Reruns::Running, Act::Run)
        },
        Told::PauseEnded => if s is Pausing {
            (Reruns::Running, Act::Run)
        } else {
            (s, Act::Nothing)
        },
        Told::Ended => match s {
            Reruns::Running => (Reruns::Idle, Act::Nothing),
            Reruns::RunningThenPause => (Reruns::Pausing, Act::Pause),
            Reruns::RunningThenRun => (Reruns::Running, Act::Run),
            _ => (s, Act::Nothing),
        },
        Told::Closed => (
            if s.spec_runs() {
                Reruns::Running
            } else {
                Reruns::Idle
            },
            Act::Nothing,
        ),
    }
}

/// The state after the first `n` of `history`, from [`Reruns::Idle`].
pub open spec fn spec_state(history: Seq<Told>, n: nat) -> Reruns
    decreases n,
{
    if n == 0 || n > history.len() {
        Reruns::Idle
    } else {
        spec_step(spec_state(history, (n - 1) as nat), history[n - 1]).0
    }
}

/// What the shell did at step `i` of `history`.
pub open spec fn spec_act(history: Seq<Told>, i: int) -> Act {
    spec_step(spec_state(history, i as nat), history[i]).1
}

/// How many runs were started in the first `n` steps, less the ends told
/// while one was on its way.
pub open spec fn spec_on_their_way(history: Seq<Told>, n: nat) -> int
    decreases n,
{
    if n == 0 || n > history.len() {
        0
    } else {
        let before = spec_on_their_way(history, (n - 1) as nat);
        let ended: int = if history[n - 1] is Ended && before > 0 {
            1
        } else {
            0
        };
        let started: int = if spec_act(history, n - 1) is Run {
            1
        } else {
            0
        };
        before - ended + started
    }
}

/// RU-1. Over any history there is never more than one run on its way, by
/// counting the starts and the ends and not by the state's own word, and
/// the state says whether there is one.
pub proof fn lemma_ru1_never_two_runs(history: Seq<Told>, n: nat)
    requires
        n <= history.len(),
    ensures
        0 <= spec_on_their_way(history, n) <= 1,
        spec_on_their_way(history, n) == 1 <==> spec_state(history, n).spec_runs(),
    decreases n,
{
    if n > 0 {
        lemma_ru1_never_two_runs(history, (n - 1) as nat);
    }
}

/// RU-2. No change is lost: whatever was told at step `i`, a change or a
/// wish, either a run started at it or after it, or one is still owed, or
/// the view closed after it.
pub proof fn lemma_ru2_no_change_is_lost(history: Seq<Told>, i: int, n: nat)
    requires
        0 <= i < n <= history.len(),
        history[i] is Changed || history[i] is Asked,
    ensures
        ({
            ||| spec_state(history, n).spec_owes()
            ||| exists|j: int| i <= j < n && #[trigger] spec_act(history, j) is Run
            ||| exists|j: int| i < j < n && #[trigger] history[j] is Closed
        }),
    decreases n,
{
    if n == i + 1 {
        if history[i] is Asked && !spec_state(history, i as nat).spec_runs() {
            assert(spec_act(history, i) is Run);
        }
    } else {
        let m = (n - 1) as nat;
        lemma_ru2_no_change_is_lost(history, i, m);
        if spec_state(history, m).spec_owes() {
            if history[m as int] is Closed {
                assert(history[m as int] is Closed);
            } else if spec_act(history, m as int) is Run {
                assert(spec_act(history, m as int) is Run);
            }
        }
    }
}

/// RU-2. What is owed is never owed for nothing: a pause goes on, whose end
/// starts the run, or a run does, whose end starts the run or that pause.
pub proof fn lemma_ru2_what_is_owed_comes(s: Reruns)
    requires
        s.spec_owes(),
    ensures
        !s.spec_runs() ==> spec_step(s, Told::PauseEnded).1 is Run,
        s.spec_runs() ==> ({
            let after = spec_step(s, Told::Ended);
            after.1 is Run || (after.1 is Pause && spec_step(after.0, Told::PauseEnded).1 is Run)
        }),
{
}

/// RU-3. Changes alone never start a run and never start a pause again: of
/// any number of them in a row, only the first can start one.
pub proof fn lemma_ru3_changes_put_nothing_off(history: Seq<Told>, i: int)
    requires
        0 < i < history.len(),
        history[i - 1] is Changed,
        history[i] is Changed,
    ensures
        spec_act(history, i) is Nothing,
        spec_state(history, (i + 1) as nat) == spec_state(history, i as nat),
{
}

/// RU-3, RU-4. What changed during a run waits for a pause once that has
/// ended, and what was asked for during it does not, whichever came first.
pub proof fn lemma_ru3_only_a_change_waits(first: Told, second: Told)
    requires
        first is Changed || first is Asked,
        second is Changed || second is Asked,
    ensures
        ({
            let after = spec_step(spec_step(Reruns::Running, first).0, second).0;
            &&& first is Asked || second is Asked ==> spec_step(after, Told::Ended).1 is Run
            &&& first is Changed && second is Changed ==> spec_step(after, Told::Ended) == (
                Reruns::Pausing,
                Act::Pause,
            )
        }),
{
}

/// RU-6. After a view closed, wherever the work stood, no end of a pause or
/// of a run starts anything.
pub proof fn lemma_ru6_a_closed_view_ends_it(s: Reruns, told: Told)
    requires
        told is Ended || told is PauseEnded || told is Closed,
    ensures
        ({
            let closed = spec_step(s, Told::Closed);
            &&& closed.1 is Nothing
            &&& spec_step(closed.0, told).1 is Nothing
            &&& !spec_step(closed.0, told).0.spec_owes()
        }),
{
}

/// RU-5. A run starts only where somebody asked, or after a pause that a
/// change began: after a run that nothing followed, the ends of runs and of
/// pauses start nothing.
pub proof fn lemma_ru5_nothing_runs_by_itself(told: Told)
    requires
        told is Ended || told is PauseEnded || told is Closed,
    ensures
        spec_step(Reruns::Idle, told) == (Reruns::Idle, Act::Nothing),
        spec_step(Reruns::Running, told).1 is Nothing,
        !spec_step(Reruns::Running, told).0.spec_owes(),
{
}

/// RU-7. The steps of a history are the answers of the functions.
pub fn step(s: Reruns, told: Told) -> (r: (Reruns, Act))
    ensures
        r == spec_step(s, told),
{
    match told {
        Told::Changed => s.changed(),
        Told::Asked => s.asked(),
        Told::PauseEnded => s.pause_ended(),
        Told::Ended => s.ended(),
        Told::Closed => (s.closed(), Act::Nothing),
    }
}

} // verus!
