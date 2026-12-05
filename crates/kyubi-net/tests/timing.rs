// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the schedules of `kyubi_core::timing` (component 11 of
//! verification.md, TM-1 to TM-7), kept here because the verified core holds
//! no tests ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, against a
//! reference written from the prose of accounts-and-crypto.md's timing
//! table: many seeds, every delay in its bounds, every account once, the
//! accounts of a fan-out apart, and the same answer whatever order the
//! accounts are listed in.

use std::collections::BTreeSet;

use kyubi_core::key_pool::AcctId;
use kyubi_core::timing::{
    Draw, FAN_OUT_MIN_GAP, GapBounds, Step, delay_in, fan_out_schedule, phase_in, startup_schedule,
};

/// A small generator of pseudo-random numbers, so the cases are the same on
/// every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 ^ (self.0 >> 29)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
}

/// Up to seven draws for accounts out of five, so that some lists name an
/// account twice, with seeds that are sometimes close together.
fn draws(numbers: &mut Numbers) -> Vec<Draw> {
    let count = numbers.below(8);
    (0..count)
        .map(|_| Draw {
            account: AcctId::new(u128::from(numbers.below(5)) << 100 | 7),
            seed: if numbers.below(4) == 0 {
                numbers.below(3)
            } else {
                numbers.next()
            },
        })
        .collect()
}

fn accounts_of(draws: &[Draw]) -> BTreeSet<u128> {
    draws.iter().map(|draw| draw.account.raw()).collect()
}

/// The same draws in other orders.
fn other_orders(draws: &[Draw]) -> Vec<Vec<Draw>> {
    let mut reversed = draws.to_vec();
    reversed.reverse();
    let mut rotated = draws.to_vec();
    if !rotated.is_empty() {
        rotated.rotate_left(1);
    }
    let mut doubled = draws.to_vec();
    doubled.extend_from_slice(draws);
    vec![reversed, rotated, doubled]
}

fn same_steps(a: &[Step], b: &[Step]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.account.raw() == y.account.raw() && x.wait == y.wait)
}

/// TM-1, TM-2, TM-4, TM-9: a start lists every account once, with the least
/// delay its own seeds give, in the order of the delays, whatever order the
/// draws are listed in.
#[test]
fn a_start_gives_every_account_its_own_delay_once() {
    let mut numbers = Numbers(0x2545_f491_4f6c_dd1d);
    for round in 0..4000 {
        let draws = draws(&mut numbers);
        let max_secs = match round % 4 {
            0 => 0,
            1 => 1,
            2 => 30,
            _ => u32::MAX,
        };
        let steps = startup_schedule(&draws, max_secs);
        // TM-2: the accounts of the draws, each once.
        let listed: Vec<u128> = steps.iter().map(|step| step.account.raw()).collect();
        let once: BTreeSet<u128> = listed.iter().copied().collect();
        assert_eq!(once.len(), listed.len());
        assert_eq!(once, accounts_of(&draws));
        for step in &steps {
            // TM-1, TM-9: the least delay of the account's own seeds.
            let own = draws
                .iter()
                .filter(|draw| draw.account.raw() == step.account.raw())
                .map(|draw| delay_in(draw.seed, 0, max_secs))
                .min();
            assert_eq!(Some(step.wait), own);
            assert!(step.wait <= max_secs);
        }
        // The order the accounts start in.
        assert!(
            steps
                .windows(2)
                .all(|pair| (pair[0].wait, pair[0].account.raw())
                    < (pair[1].wait, pair[1].account.raw()))
        );
        // TM-4: the order of the list does not matter.
        for other in other_orders(&draws) {
            assert!(same_steps(&startup_schedule(&other, max_secs), &steps));
        }
    }
}

/// TM-1 to TM-4: a fan-out lists every account once, in the order of the
/// accounts' least seeds, with a gap of at least one unit before each, so
/// that no two accounts act in the same instant.
#[test]
fn a_fan_out_keeps_its_accounts_apart() {
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    let all_bounds = [
        GapBounds { min: 0, max: 0 },
        GapBounds { min: 0, max: 5 },
        GapBounds { min: 2, max: 9 },
        GapBounds { min: 7, max: 3 },
        GapBounds {
            min: u32::MAX,
            max: u32::MAX,
        },
    ];
    for round in 0..4000 {
        let draws = draws(&mut numbers);
        let bounds = all_bounds[round % all_bounds.len()];
        let floor = bounds.min.max(FAN_OUT_MIN_GAP);
        let steps = fan_out_schedule(&draws, bounds);
        // TM-2.
        let listed: Vec<u128> = steps.iter().map(|step| step.account.raw()).collect();
        let once: BTreeSet<u128> = listed.iter().copied().collect();
        assert_eq!(once.len(), listed.len());
        assert_eq!(once, accounts_of(&draws));
        // The seed that counts for each account: its least.
        let seed_of = |account: u128| {
            draws
                .iter()
                .filter(|draw| draw.account.raw() == account)
                .map(|draw| draw.seed)
                .min()
                .expect("a listed account has a draw")
        };
        let mut time: u128 = 0;
        let mut times = Vec::new();
        for step in &steps {
            // TM-1: the gap its own seed gives, within the bounds.
            let seed = seed_of(step.account.raw());
            assert_eq!(step.wait, delay_in(seed, floor, bounds.max));
            assert!(step.wait >= floor);
            assert!(floor > bounds.max || step.wait <= bounds.max);
            time += u128::from(step.wait);
            times.push(time);
        }
        // TM-3: every account acts later than the one before it.
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(times.first().is_none_or(|first| *first >= 1));
        // The order: by the seeds.
        assert!(steps.windows(2).all(|pair| {
            let (a, b) = (pair[0].account.raw(), pair[1].account.raw());
            (seed_of(a), a) < (seed_of(b), b)
        }));
        // TM-4.
        for other in other_orders(&draws) {
            assert!(same_steps(&fan_out_schedule(&other, bounds), &steps));
        }
    }
}

/// TM-7: a phase is the seed's remainder by the period, so within the
/// period, and every phase of a period is some seed's.
#[test]
fn a_phase_is_within_its_period() {
    let mut numbers = Numbers(0x0123_4567_89ab_cdef);
    for _ in 0..4000 {
        let seed = numbers.next();
        assert_eq!(phase_in(seed, 0), 0);
        for period in [1, 2, 7, 604_800, u32::MAX] {
            let phase = phase_in(seed, period);
            assert!(phase < period);
            assert_eq!(u64::from(phase), seed % u64::from(period));
            assert_eq!(phase, delay_in(seed, 0, period - 1));
        }
    }
    let reached: BTreeSet<u32> = (0..7).map(|seed| phase_in(seed, 7)).collect();
    assert_eq!(reached.len(), 7);
}
