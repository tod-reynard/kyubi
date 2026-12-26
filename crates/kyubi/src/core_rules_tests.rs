// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent tests of the core's rules for kyubi's folders and the
//! moves of its keys, the lock, and log files (components 20, 136 and 137 of
//! verification.md), written by neither Verus role and by somebody who has
//! not read the specification
//! ([D77](../../../docs/architecture.md#decision-records)): from D633 to
//! D636, the format `KYL1`, and the prose of the properties.

mod folders_and_keys;
mod lock;
mod log_file;

/// `SplitMix64`, so that every run draws the same inputs.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `end`.
    fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    fn of<T: Copy>(&mut self, from: &[T]) -> T {
        let len = u64::try_from(from.len()).expect("a short list");
        from[usize::try_from(self.below(len)).expect("an index")]
    }
}

const BOTH: [bool; 2] = [false, true];

/// Every value of a type, from `first` on. `next` names the one after each
/// through a `match` with no wildcard, so that a new variant does not compile
/// until it has its place in the list.
fn every<T: Copy>(first: T, next: impl Fn(T) -> Option<T>) -> Vec<T> {
    std::iter::successors(Some(first), |value| next(*value)).collect()
}
