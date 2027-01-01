// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbers in the controls of the network map (D1293): how far one press
//! of − or + goes, which number a place on a slider stands for, and what a
//! typed number becomes.
//!
//! Component 215 of [verification.md](../../../docs/verification.md),
//! properties MC-1 to MC-4. Every number is whole and has a least and a
//! greatest value; the steps grow with the number, so that a limit of 20,000
//! people is as quick to reach as one of 20.
//!
//! - [`kept_within`]: a typed number, between the two;
//! - [`step_at`]: how far apart the marks of the scale are at a number;
//! - [`stepped`]: the number after one press of − or +;
//! - [`number_at`]: the number at a place of the slider;
//! - [`place_of`]: where on the slider a number is.
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_div_is_ordered, lemma_mod_multiples_basic};
#[cfg(verus_only)]
use vstd::arithmetic::mul::lemma_mul_inequality;
use vstd::prelude::*;

verus! {

/// Where a slider ends. It is a thousandth of it that a place counts.
pub const WHOLE: u32 = 1000;

/// MC-1. `n`, or the end it is beyond. `least` counts first, where the two are
/// the wrong way round.
pub open spec fn spec_kept_within(n: int, least: u32, most: u32) -> u32 {
    if n < least || most < least {
        least
    } else if n > most {
        most
    } else {
        n as u32
    }
}

/// MC-2. How far apart the marks are from `n` up to the next: 1 below 20, 5
/// below 100, 25 below 500, 100 below 2,000 and 500 from there on.
pub open spec fn spec_step_at(n: int) -> int {
    if n < 20 {
        1
    } else if n < 100 {
        5
    } else if n < 500 {
        25
    } else if n < 2000 {
        100
    } else {
        500
    }
}

/// MC-2. Whether the scale has a mark at `n`.
pub open spec fn spec_marked(n: int) -> bool {
    n % spec_step_at(n) == 0
}

/// MC-3. The number after one press: the next mark above or below it, or the
/// end that comes first.
pub open spec fn spec_stepped(now: u32, least: u32, most: u32, up: bool) -> u32 {
    let n = spec_kept_within(now as int, least, most) as int;
    if up {
        spec_kept_within((n / spec_step_at(n) + 1) * spec_step_at(n), least, most)
    } else if n == 0 {
        least
    } else {
        spec_kept_within(((n - 1) / spec_step_at(n - 1)) * spec_step_at(n - 1), least, most)
    }
}

/// MC-4. How much of the way from `least` to `most` a place is, in millionths:
/// as much as of the slider, or its square where the slider is `curved`.
pub open spec fn spec_share(place: int, curved: bool) -> int {
    if curved {
        place * place
    } else {
        place * 1000
    }
}

/// MC-4. The number at `place` of a slider: its ends are `least` and `most`,
/// and between them it is the mark at or below that much of the way, but never
/// less than `least`.
pub open spec fn spec_number_at(place: u32, least: u32, most: u32, curved: bool) -> u32 {
    if most <= least {
        least
    } else if place >= WHOLE {
        most
    } else {
        let raw = least + (most - least) * spec_share(place as int, curved) / 1_000_000;
        spec_kept_within((raw / spec_step_at(raw)) * spec_step_at(raw), least, most)
    }
}

/// MC-1. A typed number: itself between `least` and `most`, and else the end it
/// is beyond.
pub fn kept_within(n: u32, least: u32, most: u32) -> (kept: u32)
    ensures
        kept == spec_kept_within(n as int, least, most),
        least <= most ==> least <= kept <= most,
        least <= n <= most ==> kept == n,
        most < least ==> kept == least,
{
    if n < least || most < least {
        least
    } else if n > most {
        most
    } else {
        n
    }
}

/// MC-2. How far apart the marks of the scale are at `n`.
pub fn step_at(n: u32) -> (step: u32)
    ensures
        step == spec_step_at(n as int),
        1 <= step <= 500,
{
    if n < 20 {
        1
    } else if n < 100 {
        5
    } else if n < 500 {
        25
    } else if n < 2000 {
        100
    } else {
        500
    }
}

/// MC-3. The number after one press of + (`up`) or −. It moves unless it is at
/// that end already, goes no further than the step at where it was, and stops
/// at a mark or at the end.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the next mark is no more than `most` there"
)]
pub fn stepped(now: u32, least: u32, most: u32, up: bool) -> (next: u32)
    ensures
        next == spec_stepped(now, least, most, up),
        least <= most ==> least <= next <= most,
        least <= now < most && up ==> now < next <= now + spec_step_at(now as int) && (next == most
            || spec_marked(next as int)),
        least < now <= most && !up ==> now - spec_step_at(now - 1) <= next < now && (next == least
            || spec_marked(next as int)),
        now >= most >= least && up ==> next == most,
        now <= least <= most && !up ==> next == least,
{
    let n = kept_within(now, least, most);
    if up {
        let step = step_at(n);
        proof {
            lemma_next_mark(n as int);
        }
        let next = (u64::from(n) / u64::from(step) + 1) * u64::from(step);
        if next > u64::from(most) {
            if most < least {
                least
            } else {
                most
            }
        } else {
            kept_within(next as u32, least, most)
        }
    } else if n == 0 {
        least
    } else {
        let step = step_at(n - 1);
        proof {
            lemma_last_mark(n - 1);
        }
        kept_within(((n - 1) / step) * step, least, most)
    }
}

/// MC-4. The number at `place` of a slider, in thousandths of its length. A
/// `curved` slider gives its first half to the lowest quarter of the way.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a share of a `u32` is no more than it (`lemma_part_of_the_way`)"
)]
pub fn number_at(place: u32, least: u32, most: u32, curved: bool) -> (number: u32)
    ensures
        number == spec_number_at(place, least, most, curved),
        least <= most ==> least <= number <= most,
        place == 0 ==> number == least,
        place >= WHOLE && least <= most ==> number == most,
        number == least || number == most || spec_marked(number as int),
{
    if most <= least {
        least
    } else if place >= WHOLE {
        most
    } else {
        proof {
            lemma_part_of_the_way(place as int, (most - least) as int, curved);
        }
        let share: u64 = if curved {
            u64::from(place) * u64::from(place)
        } else {
            u64::from(place) * 1000
        };
        let raw = least + (u64::from(most - least) * share / 1_000_000) as u32;
        let step = step_at(raw);
        proof {
            lemma_last_mark(raw as int);
            if place == 0 {
                assert((most - least) * 0 == 0) by (nonlinear_arith);
            }
        }
        kept_within((raw / step) * step, least, most)
    }
}

/// MC-4. Where on a slider `n` is: the first place that stands for it. A number
/// that no place stands for is at the first place beyond it.
pub fn place_of(n: u32, least: u32, most: u32, curved: bool) -> (place: u32)
    ensures
        place <= WHOLE,
        n <= least || most <= least ==> place == 0,
        least < most <= n ==> spec_number_at(place, least, most, curved) == most,
        least <= n <= most ==> n <= spec_number_at(place, least, most, curved),
        forall|p: u32|
            p < place ==> (#[trigger] spec_number_at(p, least, most, curved)) < spec_kept_within(
                n as int,
                least,
                most,
            ),
{
    let n = kept_within(n, least, most);
    let mut place: u32 = 0;
    while place < WHOLE && number_at(place, least, most, curved) < n
        invariant
            place <= WHOLE,
            n == spec_kept_within(n as int, least, most),
            n == least ==> place == 0,
            forall|p: u32| p < place ==> (#[trigger] spec_number_at(p, least, most, curved)) < n,
        decreases WHOLE - place,
    {
        place += 1;
    }
    place
}

/// The mark at or below `n`: it is one, and less than a step away.
proof fn lemma_last_mark(n: int)
    requires
        n >= 0,
    ensures
        ({
            let step = spec_step_at(n);
            let mark = (n / step) * step;
            &&& 0 <= mark <= n < mark + step
            &&& spec_marked(mark)
            &&& spec_step_at(mark) == step
        }),
{
    let step = spec_step_at(n);
    let mark = (n / step) * step;
    assert(mark == n - n % step) by (nonlinear_arith)
        requires
            mark == (n / step) * step,
            step > 0,
    ;
    lemma_mod_multiples_basic(n / step, step);
}

/// The first mark above `n`: it is one, also where the steps grow there.
proof fn lemma_next_mark(n: int)
    requires
        n >= 0,
    ensures
        ({
            let step = spec_step_at(n);
            let mark = (n / step + 1) * step;
            &&& n < mark <= n + step
            &&& spec_marked(mark)
        }),
{
    let step = spec_step_at(n);
    lemma_last_mark(n);
    assert((n / step + 1) * step == (n / step) * step + step) by (nonlinear_arith);
}

/// A share of `span` is no more than `span`, and fits.
proof fn lemma_part_of_the_way(place: int, span: int, curved: bool)
    requires
        0 <= place < 1000,
        0 <= span <= u32::MAX,
    ensures
        0 <= spec_share(place, curved) <= 1_000_000,
        0 <= span * spec_share(place, curved) <= u32::MAX * 1_000_000,
        0 <= span * spec_share(place, curved) / 1_000_000 <= span,
{
    let share = spec_share(place, curved);
    assert(0 <= place * place <= 1_000_000) by (nonlinear_arith)
        requires
            0 <= place < 1000,
    ;
    assert(0 <= span * share <= span * 1_000_000) by (nonlinear_arith)
        requires
            0 <= span,
            0 <= share <= 1_000_000,
    ;
}

/// MC-3 in values: the steps of a limit, and of a force in percent.
pub proof fn lemma_mc3_presses_in_values()
    ensures
        spec_stepped(50, 0, 5000, true) == 55,
        spec_stepped(50, 0, 5000, false) == 45,
        spec_stepped(1500, 0, 20_000, true) == 1600,
        spec_stepped(2000, 0, 20_000, true) == 2500,
        spec_stepped(2000, 0, 20_000, false) == 1900,
        spec_stepped(100, 20, 300, true) == 125,
        spec_stepped(100, 20, 300, false) == 95,
        // A number between two marks goes to the nearest in its direction.
        spec_stepped(97, 20, 300, true) == 100,
        spec_stepped(137, 20, 300, false) == 125,
        // The ends are reached also where they are no marks.
        spec_stepped(300, 20, 310, true) == 310,
        spec_stepped(23, 22, 300, false) == 22,
        spec_stepped(0, 0, 20, false) == 0,
{
}

/// MC-3. From a mark, − takes back what + did, also where the steps grow.
pub proof fn lemma_mc3_a_press_can_be_taken_back(now: u32, least: u32, most: u32)
    requires
        least <= now,
        now < most,
        spec_marked(now as int),
    ensures
        spec_stepped(spec_stepped(now, least, most, true), least, most, false) == now,
{
    let n = now as int;
    let step = spec_step_at(n);
    assert((n / step) * step == n) by (nonlinear_arith)
        requires
            n % step == 0,
            step > 0,
    ;
    assert((n / step + 1) * step == (n / step) * step + step) by (nonlinear_arith);
    let next = spec_stepped(now, least, most, true) as int;
    assert(n < next <= n + step);
    lemma_last_mark(next - 1);
    assert((next - 1) / step == n / step) by (nonlinear_arith)
        requires
            n < next <= n + step,
            n % step == 0,
            step > 0,
    ;
}

/// MC-4. Further along a slider never stands for a smaller number.
pub proof fn lemma_mc4_further_is_no_less(a: u32, b: u32, least: u32, most: u32, curved: bool)
    requires
        a <= b,
    ensures
        spec_number_at(a, least, most, curved) <= spec_number_at(b, least, most, curved),
{
    if most > least && b < WHOLE {
        let span = (most - least) as int;
        let (x, y) = (spec_share(a as int, curved), spec_share(b as int, curved));
        lemma_part_of_the_way(a as int, span, curved);
        lemma_part_of_the_way(b as int, span, curved);
        assert(a * a <= b * b) by (nonlinear_arith)
            requires
                0 <= a <= b,
        ;
        assert(span * x <= span * y) by (nonlinear_arith)
            requires
                x <= y,
                0 <= span,
        ;
        let (low, high) = (least + span * x / 1_000_000, least + span * y / 1_000_000);
        assert(low <= high);
        lemma_last_mark(low);
        lemma_last_mark(high);
        let (s, t) = (spec_step_at(low), spec_step_at(high));
        if s == t {
            lemma_div_is_ordered(low, high, s);
            lemma_mul_inequality(low / s, high / s, s);
        }
    } else if most > least && a < WHOLE {
        let span = (most - least) as int;
        lemma_part_of_the_way(a as int, span, curved);
        lemma_last_mark(least + span * spec_share(a as int, curved) / 1_000_000);
    }
}

/// MC-4. A press on the knob of a number that a place stands for leaves the
/// number as it is.
pub proof fn lemma_mc4_the_knob_is_at_its_number(
    n: u32,
    place: u32,
    some: u32,
    least: u32,
    most: u32,
    curved: bool,
)
    requires
        least <= most,
        // `place` is what `place_of` gives.
        place <= WHOLE,
        n <= spec_number_at(place, least, most, curved),
        forall|p: u32| p < place ==> (#[trigger] spec_number_at(p, least, most, curved)) < n,
        spec_number_at(some, least, most, curved) == n,
    ensures
        spec_number_at(place, least, most, curved) == n,
{
    if some >= place {
        lemma_mc4_further_is_no_less(place, some, least, most, curved);
    }
}

/// MC-4 in values: half of a curved slider is a quarter of the way, half of a
/// straight one half of it.
pub proof fn lemma_mc4_places_in_values()
    ensures
        spec_number_at(500, 0, 5000, true) == 1200,
        spec_number_at(100, 0, 5000, true) == 50,
        spec_number_at(500, 0, 20_000, true) == 5000,
        spec_number_at(500, 20, 300, false) == 150,
        spec_number_at(286, 20, 300, false) == 100,
        spec_number_at(250, 0, 20, false) == 5,
{
    assert(500 * 500 == 250_000 && 100 * 100 == 10_000) by (nonlinear_arith);
}

} // verus!
