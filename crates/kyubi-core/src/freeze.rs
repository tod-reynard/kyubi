// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When the window counts as frozen, and when it is looked at meanwhile
//! (D1160).
//!
//! Component 194 of [verification.md](../../../docs/verification.md),
//! properties FZ-1 to FZ-5.
//!
//! - [`tick`]: what one more look at the clock means: nothing, a look at what
//!   the window is stuck in, or the end of a freeze;
//! - [`panic_is_written`]: whether a panic gets a report of its own.
//!
//! Times are milliseconds.
use vstd::prelude::*;

verus! {

/// How long the recorder sleeps between two ticks.
pub const TICK: u64 = 1_000;

/// The longest that one tick may have taken to count: in a longer one the
/// recorder did not run, since the computer slept or had no time for it, and
/// then the window did not either.
pub const MOST_TICK: u64 = 2_000;

/// How long the window has to be silent to count as frozen.
pub const FREEZE: u64 = 5_000;

/// How often one freeze is looked at, at most.
pub const MOST_LOOKS: u32 = 8;

/// How many panics of one run get a report, at most.
pub const MOST_PANICS: u32 = 5;

/// What is known of the question that the window was asked last.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// For how long it has been without an answer, as far as that is sure.
    pub silent: u64,
    /// How often the window was looked at meanwhile.
    pub looks: u32,
}

/// What one tick means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Nothing.
    Quiet,
    /// Look at what the window is stuck in; the first time in a freeze, that
    /// it has begun.
    Look {
        /// Whether it is the first look.
        first: bool,
    },
    /// The freeze is over; it lasted at least this long.
    Over(u64),
}

/// A question that was just asked.
pub closed spec fn spec_asked() -> Waiting {
    Waiting { silent: 0, looks: 0 }
}

/// FZ-2. When the window is looked at again after `looks` looks: after five
/// seconds, and then each time after twice as long.
pub closed spec fn spec_look_at(looks: nat) -> nat
    decreases looks,
{
    if looks == 0 {
        FREEZE as nat
    } else {
        2 * spec_look_at((looks - 1) as nat)
    }
}

/// What one tick adds to the silence.
pub closed spec fn spec_counted(passed: u64) -> u64 {
    if passed > MOST_TICK {
        0
    } else {
        passed
    }
}

/// `n` as a `u64`, or the largest there is for more.
closed spec fn spec_silence(n: int) -> u64 {
    if n > u64::MAX {
        u64::MAX
    } else {
        n as u64
    }
}

/// FZ-1 to FZ-3. What is known after a tick, and what it means.
pub closed spec fn spec_tick(waiting: Waiting, passed: u64, answered: bool, watched: bool) -> (
    Waiting,
    Tick,
) {
    if answered || !watched {
        (
            spec_asked(),
            if waiting.looks > 0 {
                Tick::Over(waiting.silent)
            } else {
                Tick::Quiet
            },
        )
    } else {
        let silent = spec_silence(waiting.silent + spec_counted(passed));
        if waiting.looks < MOST_LOOKS && silent >= spec_look_at(waiting.looks as nat) {
            (
                Waiting { silent, looks: (waiting.looks + 1) as u32 },
                Tick::Look { first: waiting.looks == 0 },
            )
        } else {
            (Waiting { silent, looks: waiting.looks }, Tick::Quiet)
        }
    }
}

/// A question that was just asked.
pub fn asked() -> (waiting: Waiting)
    ensures
        waiting == spec_asked(),
        waiting.silent == 0 && waiting.looks == 0,
{
    Waiting { silent: 0, looks: 0 }
}

/// When the window is looked at again after `looks` looks.
fn look_at(looks: u32) -> (at: u64)
    requires
        looks < MOST_LOOKS,
    ensures
        at == spec_look_at(looks as nat),
{
    let mut at = FREEZE;
    let mut done = 0;
    proof {
        lemma_fz2_looks_in_values();
    }
    while done < looks
        invariant
            done <= looks < MOST_LOOKS,
            at == spec_look_at(done as nat),
            at <= 640_000,
            spec_look_at(7) == 640_000,
        decreases looks - done,
    {
        proof {
            lemma_look_at_grows((done + 1) as nat, 7);
        }
        done += 1;
        at *= 2;
    }
    at
}

/// Decides what it means that `passed` went by since the last tick, and whether
/// the window has `answered` the last question since. It is `watched` while
/// reports are wanted, the keys are there and kyubi is not ending.
///
/// The caller asks the window anew after a tick at which it had answered, and
/// only then. The function has no precondition and never panics.
pub fn tick(waiting: Waiting, passed: u64, answered: bool, watched: bool) -> (after: (
    Waiting,
    Tick,
))
    ensures
        after == spec_tick(waiting, passed, answered, watched),
        // FZ-1: a freeze begins only with a silence of five seconds, and with
        // the first tick that makes it so long.
        after.1 == (Tick::Look { first: true }) <==> watched && !answered && waiting.looks == 0
            && waiting.silent + (if passed > 2_000 {
            0
        } else {
            passed as int
        }) >= 5_000,
        // FZ-1: a tick counts for what passed, or for nothing if it was long.
        watched && !answered && passed > 2_000 ==> after.0.silent == waiting.silent,
        watched && !answered && passed <= 2_000 && waiting.silent <= u64::MAX - 2_000
            ==> after.0.silent == waiting.silent + passed,
        // FZ-2.
        after.1 is Look ==> after.0.looks == waiting.looks + 1 && after.0.looks <= 8,
        after.1 is Look ==> after.1->first == (waiting.looks == 0),
        watched && !answered && !(after.1 is Look) ==> after.0.looks == waiting.looks,
        // FZ-3.
        answered || !watched ==> after.0.silent == 0 && after.0.looks == 0,
        after.1 is Over <==> (answered || !watched) && waiting.looks > 0,
        after.1 is Over ==> after.1->Over_0 == waiting.silent,
{
    if answered || !watched {
        let over = if waiting.looks > 0 {
            Tick::Over(waiting.silent)
        } else {
            Tick::Quiet
        };
        return (asked(), over);
    }
    let counted = if passed > MOST_TICK {
        0
    } else {
        passed
    };
    let silent = waiting.silent.saturating_add(counted);
    if waiting.looks < MOST_LOOKS && silent >= look_at(waiting.looks) {
        (Waiting { silent, looks: waiting.looks + 1 }, Tick::Look { first: waiting.looks == 0 })
    } else {
        (Waiting { silent, looks: waiting.looks }, Tick::Quiet)
    }
}

/// FZ-5. Whether a panic gets a report: while they are `wanted` and there is a
/// `key` to encrypt it with, each place in the code once, so unless it is
/// `known`, and only so many in one run that they never push out every other
/// report.
pub fn panic_is_written(wanted: bool, key: bool, written: u32, known: bool) -> (write: bool)
    ensures
        write <==> wanted && key && !known && written < 5,
        MOST_PANICS < crate::log_file::FILES_KEPT,
{
    wanted && key && !known && written < MOST_PANICS
}

/// FZ-2. A later look comes later.
proof fn lemma_look_at_grows(few: nat, many: nat)
    requires
        few <= many,
    ensures
        0 < spec_look_at(few) <= spec_look_at(many),
    decreases many,
{
    if many > 0 {
        if few < many {
            lemma_look_at_grows(few, (many - 1) as nat);
        } else {
            lemma_look_at_grows((few - 1) as nat, (many - 1) as nat);
        }
    }
}

/// FZ-2. The looks in values: after 5, 10, 20, 40, 80, 160, 320 and 640
/// seconds, and then no more.
pub proof fn lemma_fz2_looks_in_values()
    ensures
        spec_look_at(0) == 5_000,
        spec_look_at(1) == 10_000,
        spec_look_at(2) == 20_000,
        spec_look_at(3) == 40_000,
        spec_look_at(4) == 80_000,
        spec_look_at(5) == 160_000,
        spec_look_at(6) == 320_000,
        spec_look_at(7) == 640_000,
        forall|waiting: Waiting, passed: u64|
            waiting.looks >= 8 ==> !(#[trigger] spec_tick(waiting, passed, false, true).1 is Look),
{
    reveal_with_fuel(spec_look_at, 8);
}

/// FZ-1. A night's sleep in values: a window that had been silent for three
/// seconds when the lid was closed for eight hours has after it been silent for
/// three seconds, and has two more to answer.
pub proof fn lemma_fz1_a_night_in_values()
    ensures
        ({
            let (woke, first) = spec_tick(
                Waiting { silent: 3_000, looks: 0 },
                28_800_000,
                false,
                true,
            );
            let (still, second) = spec_tick(woke, 1_000, false, true);
            &&& first is Quiet && woke.silent == 3_000
            &&& second is Quiet && still.silent == 4_000
            &&& spec_tick(still, 1_000, true, true).1 is Quiet
            &&& spec_tick(still, 1_000, false, true).1 == Tick::Look { first: true }
        }),
{
}

/// FZ-4. One tick of a run.
pub struct Ticked {
    /// How much time had passed.
    pub passed: u64,
    /// Whether the window had answered.
    pub answered: bool,
    /// Whether it was watched.
    pub watched: bool,
}

/// FZ-4. What a run comes to, from a question on: what is known at its end, how
/// many freezes began, and how many were over.
pub closed spec fn spec_run(run: Seq<Ticked>) -> (Waiting, nat, nat)
    decreases run.len(),
{
    if run.len() == 0 {
        (spec_asked(), 0, 0)
    } else {
        let (waiting, begun, over) = spec_run(run.drop_last());
        let Ticked { passed, answered, watched } = run.last();
        let (after, tick) = spec_tick(waiting, passed, answered, watched);
        (
            after,
            begun + if tick == (Tick::Look { first: true }) {
                1nat
            } else {
                0
            },
            over + if tick is Over {
                1nat
            } else {
                0
            },
        )
    }
}

/// FZ-4. Over any run each freeze that began is over once, but for the one that
/// still lasts. And one that lasts was looked at after 5, 10, 20, 40, 80, 160,
/// 320 and 640 seconds, as far as it has come (FZ-2).
pub proof fn lemma_fz4_each_freeze_ends_once(run: Seq<Ticked>)
    ensures
        ({
            let (waiting, begun, over) = spec_run(run);
            &&& begun == over + if waiting.looks > 0 {
                1nat
            } else {
                0
            }
            &&& waiting.looks <= 8
            &&& waiting.looks > 0 <==> waiting.silent >= 5_000
            &&& waiting.looks > 1 <==> waiting.silent >= 10_000
            &&& waiting.looks > 2 <==> waiting.silent >= 20_000
            &&& waiting.looks > 3 <==> waiting.silent >= 40_000
            &&& waiting.looks > 4 <==> waiting.silent >= 80_000
            &&& waiting.looks > 5 <==> waiting.silent >= 160_000
            &&& waiting.looks > 6 <==> waiting.silent >= 320_000
            &&& waiting.looks > 7 <==> waiting.silent >= 640_000
        }),
    decreases run.len(),
{
    if run.len() > 0 {
        lemma_fz4_each_freeze_ends_once(run.drop_last());
        lemma_fz2_looks_in_values();
    }
}

/// FZ-1. A window that answers every question within five seconds of the
/// recorder's clock is never said to be frozen: in a run whose ticks since the
/// last answer never add up to that, no freeze begins.
pub proof fn lemma_fz1_prompt_windows_are_never_frozen(run: Seq<Ticked>)
    requires
        forall|n: int| 0 <= n <= run.len() ==> #[trigger] spec_since_answer(run.take(n)) < 5_000,
    ensures
        spec_run(run).1 == 0,
        spec_run(run).0.silent <= spec_since_answer(run),
    decreases run.len(),
{
    if run.len() > 0 {
        let before = run.drop_last();
        assert forall|n: int| 0 <= n <= before.len() implies #[trigger] spec_since_answer(
            before.take(n),
        ) < 5_000 by {
            assert(before.take(n) =~= run.take(n));
        }
        lemma_fz1_prompt_windows_are_never_frozen(before);
        lemma_fz4_each_freeze_ends_once(before);
        assert(run.take(run.len() as int) =~= run);
        assert(spec_since_answer(run) < 5_000);
    }
}

/// How much time has passed in a run since the window last answered, or since
/// its beginning.
pub open spec fn spec_since_answer(run: Seq<Ticked>) -> nat
    decreases run.len(),
{
    if run.len() == 0 || run.last().answered || !run.last().watched {
        0
    } else {
        spec_since_answer(run.drop_last()) + run.last().passed as nat
    }
}

} // verus!
