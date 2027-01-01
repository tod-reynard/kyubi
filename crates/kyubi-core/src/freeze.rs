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

/// The most that one tick counts for, however much time has passed: a computer
/// that slept, or had no time for the recorder, had none for the window.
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
        MOST_TICK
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
pub closed spec fn spec_tick(waiting: Waiting, passed: u64, answered: bool) -> (Waiting, Tick) {
    if answered {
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
    vstd::pervasive::unreached()
}

/// Decides what it means that `passed` went by since the last tick, and whether
/// the window has `answered` the last question since.
///
/// The caller asks the window anew after a tick at which it had answered, and
/// only then. The function has no precondition and never panics.
pub fn tick(waiting: Waiting, passed: u64, answered: bool) -> (after: (Waiting, Tick))
    ensures
        after == spec_tick(waiting, passed, answered),
        // FZ-1: a freeze begins only with a silence of five seconds, and with
        // the first tick that makes it so long.
        after.1 == (Tick::Look { first: true }) <==> !answered && waiting.looks == 0
            && waiting.silent + spec_counted(passed) >= 5_000,
        // FZ-1: however long the tick was, it counts for two seconds at most.
        !answered && waiting.silent <= u64::MAX - 2_000 ==> after.0.silent <= waiting.silent + 2_000
            && after.0.silent <= waiting.silent + passed && (passed <= 2_000 ==> after.0.silent
            == waiting.silent + passed),
        // FZ-2.
        after.1 is Look ==> after.0.looks == waiting.looks + 1 && after.0.looks <= 8,
        after.1 is Look ==> after.1->first == (waiting.looks == 0),
        !answered && !(after.1 is Look) ==> after.0.looks == waiting.looks,
        // FZ-3.
        answered ==> after.0.silent == 0 && after.0.looks == 0,
        after.1 is Over <==> answered && waiting.looks > 0,
        after.1 is Over ==> after.1->Over_0 == waiting.silent,
{
    vstd::pervasive::unreached()
}

/// FZ-5. Whether a panic gets a report: one for each `known` place in the code,
/// and for so many in one run that they never push out every other report.
pub fn panic_is_written(written: u32, known: bool) -> (write: bool)
    ensures
        write <==> !known && written < 5,
        MOST_PANICS < crate::log_file::FILES_KEPT,
{
    vstd::pervasive::unreached()
}

/// FZ-2. A later look comes later.
proof fn lemma_look_at_grows(few: nat, many: nat)
    requires
        few <= many,
    ensures
        0 < spec_look_at(few) <= spec_look_at(many),
    decreases many,
{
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
            waiting.looks >= 8 ==> !(#[trigger] spec_tick(waiting, passed, false).1 is Look),
{
}

/// FZ-1. A night's sleep in values: a window that had just been asked when the
/// lid was closed for eight hours, and answers within two ticks after, was
/// never frozen.
pub proof fn lemma_fz1_a_night_in_values()
    ensures
        ({
            let (asleep, woke) = spec_tick(spec_asked(), 28_800_000, false);
            let (still, second) = spec_tick(asleep, 1_000, false);
            &&& woke is Quiet && asleep.silent == 2_000
            &&& second is Quiet && still.silent == 3_000
            &&& spec_tick(still, 1_000, true).1 is Quiet
        }),
{
}

/// FZ-4. One tick of a run.
pub struct Ticked {
    /// How much time had passed.
    pub passed: u64,
    /// Whether the window had answered.
    pub answered: bool,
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
        let (after, tick) = spec_tick(waiting, run.last().passed, run.last().answered);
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
/// still lasts; and one that lasts has been silent for five seconds or more.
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
        }),
    decreases run.len(),
{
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
}

/// How much time has passed in a run since the window last answered, or since
/// its beginning.
pub open spec fn spec_since_answer(run: Seq<Ticked>) -> nat
    decreases run.len(),
{
    if run.len() == 0 || run.last().answered {
        0
    } else {
        spec_since_answer(run.drop_last()) + run.last().passed as nat
    }
}

} // verus!
