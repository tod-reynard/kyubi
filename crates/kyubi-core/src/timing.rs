// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Timed delays: how long kyubi waits before something an account does, from
//! random bits the shell draws, so that accounts are not linked by acting at
//! the same moment (D11).
//!
//! Component 11 of [verification.md](../../../docs/verification.md), "Timing
//! schedule". This module holds the part of it that the Tor helper's
//! supervisor needs: one bounded delay ([`delay_in`], properties TM-1, TM-4,
//! TM-5 and TM-9) and the delay before an account's connect gate opens once
//! the helper is ready ([`gate_open_delay`], TM-10). The schedules over
//! several accounts and the timer phases (TM-2, TM-3, TM-6 and TM-7) are not
//! here yet. TM-8, which bounded the batching window of D12's key shares, is
//! withdrawn: the key pool that replaced them (D46) sends nothing.
//!
//! The core draws nothing and reads no clock. The shell draws a seed from the
//! operating system's random source, a fresh one for every delay, passes it
//! with the bounds, and waits as long as it is told. That the seeds are random
//! and independent is the shell's to get right. What the core fixes is how a
//! seed becomes a delay: `lo + seed mod (hi - lo + 1)`.
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_mod_equivalence, lemma_small_mod};
use vstd::prelude::*;

verus! {

/// TM-10. The shortest wait before an account's connect gate opens once the
/// helper is ready, in seconds: none, as for the startup delay.
pub const GATE_OPEN_DELAY_MIN_SECS: u32 = 0;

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

} // verus!
