// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How a file that plays while it arrives is asked for, and how a piece from
//! its middle is decrypted.
//!
//! Part of component 168 of
//! [verification.md](../../../../docs/verification.md), "The playing process",
//! properties VP-20 to VP-22. The shell asks:
//!
//! - [`judged`] what an answer's HTTP status means.
//! - [`Tries::after`] each time an answer failed, for what to do then. A file
//!   is asked for whole again each time, since a server need not answer for a
//!   part of one (Q1140).
//! - [`counter_at`] for each piece that is decrypted, since what arrived stays
//!   in memory as it came.
use vstd::prelude::*;

verus! {

/// How often a file is asked for in all. A server that breaks off each time
/// could otherwise have it sent for ever.
pub const MOST_TRIES: u8 = 10;

/// How many answers in a row may fail without anything new.
pub const MOST_FAILED: u8 = 5;

/// The longest that a server can have us wait, in milliseconds: a minute.
pub const MOST_WAIT_MS: u64 = 60_000;

/// Why an answer didn't give the rest of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// There was no connection, it broke off or fell silent, or the server
    /// had an error of its own.
    Broke,
    /// The server is asked too often, and says how long to wait, if it does.
    Busy {
        /// In milliseconds.
        wait_ms: Option<u64>,
    },
    /// The access token is not accepted any more.
    Token,
    /// The server won't give the file.
    Refused,
}

/// What the HTTP status of an answer means for the file: `None` that it is the
/// file. `wait_ms` is how long a server that is asked too often says to wait.
///
/// - VP-20: a server's own errors and time-outs pass, and a refusal doesn't.
/// - VP-22: no precondition, never panics.
pub fn judged(status: u16, wait_ms: Option<u64>) -> (r: Option<Trouble>)
    ensures
        r is None <==> status == 200,
        r == Some(Trouble::Token) <==> status == 401,
        r == Some(Trouble::Busy { wait_ms }) <==> status == 429,
        r == Some(Trouble::Broke) <==> status == 408 || 500 <= status <= 599,
        r is Some ==> (r->0 == Trouble::Refused <==> !(status == 401 || status == 429 || status
            == 408 || 500 <= status <= 599)),
{
    match status {
        200 => None,
        401 => Some(Trouble::Token),
        429 => Some(Trouble::Busy { wait_ms }),
        408 => Some(Trouble::Broke),
        _ => if 500 <= status && status <= 599 {
            Some(Trouble::Broke)
        } else {
            Some(Trouble::Refused)
        },
    }
}

/// What to do about it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// Ask again after so many milliseconds.
    Wait {
        /// So many.
        ms: u64,
    },
    /// Get a new access token and ask again.
    Refresh,
    /// The rest won't come.
    GiveUp,
}

/// How often a file was asked for in vain.
pub struct Tries {
    /// Answers that failed.
    all: u8,
    /// Those of them since anything new came.
    failed: u8,
    /// Whether a new access token was asked for already.
    refreshed: bool,
}

/// VP-20. How long to wait after so many answers in a row that gave nothing
/// new: a second, and twice as long each time.
pub open spec fn spec_wait_ms(failed: int) -> int {
    if failed <= 1 {
        1_000
    } else if failed == 2 {
        2_000
    } else if failed == 3 {
        4_000
    } else {
        8_000
    }
}

impl Tries {
    /// How many answers failed.
    pub closed spec fn all(self) -> int {
        self.all as int
    }

    /// How many of them in a row gave nothing new.
    pub closed spec fn failed(self) -> int {
        self.failed as int
    }

    /// Whether a new token was asked for.
    pub closed spec fn refreshed(self) -> bool {
        self.refreshed
    }

    /// Nothing is counted past its limit.
    #[verifier::type_invariant]
    pub closed spec fn fits(self) -> bool {
        self.failed <= self.all <= MOST_TRIES
    }

    /// VP-20. Whether nothing is asked any more after this.
    pub open spec fn spec_ends(self, trouble: Trouble, gained: bool) -> bool {
        ||| trouble == Trouble::Refused
        ||| trouble == Trouble::Token && self.refreshed()
        ||| self.all() + 1 >= 10
        ||| !gained && self.failed() + 1 >= 5
    }

    /// Nothing was asked yet.
    pub fn none() -> (r: Tries)
        ensures
            r.all() == 0,
            r.failed() == 0,
            !r.refreshed(),
    {
        Tries { all: 0, failed: 0, refreshed: false }
    }

    /// Decides what follows an answer that failed. `gained` says whether it
    /// gave anything that no answer before it had.
    ///
    /// - VP-20: at most ten answers, and at most five in a row that give
    ///   nothing new; none after a server refused the file, or a second new
    ///   token. Between two there is a pause, which grows while nothing comes,
    ///   and which a server can make longer, up to a minute.
    /// - VP-22: no precondition, never panics, never overflows.
    pub fn after(&mut self, trouble: Trouble, gained: bool) -> (r: Then)
        ensures
            r == Then::GiveUp <==> old(self).spec_ends(trouble, gained),
            r == Then::Refresh <==> trouble == Trouble::Token && !old(self).spec_ends(
                trouble,
                gained,
            ),
            r matches Then::Wait { ms } ==> {
                let least = spec_wait_ms(
                    if gained {
                        1
                    } else {
                        old(self).failed() + 1
                    },
                );
                &&& trouble == Trouble::Broke || trouble == (Trouble::Busy { wait_ms: None }) ==> ms
                    == least
                &&& trouble matches Trouble::Busy { wait_ms: Some(wait) } ==> ms == (if wait
                    < least {
                    least
                } else if wait > 60_000 {
                    60_000
                } else {
                    wait as int
                })
            },
            old(self).all() < 10 ==> final(self).all() == old(self).all() + 1,
            old(self).all() < 10 ==> final(self).failed() == (if gained {
                1
            } else {
                old(self).failed() + 1
            }),
            final(self).refreshed() == (old(self).refreshed() || r == Then::Refresh),
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.all >= MOST_TRIES {
            return Then::GiveUp;
        }
        let all = self.all + 1;
        let failed = if gained {
            1
        } else {
            self.failed + 1
        };
        *self = Tries { all, failed, refreshed: self.refreshed };
        if all >= MOST_TRIES || failed >= MOST_FAILED && !gained {
            return Then::GiveUp;
        }
        let least: u64 = match failed {
            0 | 1 => 1_000,
            2 => 2_000,
            3 => 4_000,
            _ => 8_000,
        };
        match trouble {
            Trouble::Refused => Then::GiveUp,
            Trouble::Token => if self.refreshed {
                Then::GiveUp
            } else {
                *self = Tries { all, failed, refreshed: true };
                Then::Refresh
            },
            Trouble::Broke | Trouble::Busy { wait_ms: None } => Then::Wait { ms: least },
            Trouble::Busy { wait_ms: Some(wait) } => Then::Wait {
                ms: if wait < least {
                    least
                } else if wait > MOST_WAIT_MS {
                    MOST_WAIT_MS
                } else {
                    wait
                },
            },
        }
    }
}

/// Where the cipher stands at some byte of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Counter {
    /// The number of its block, which stands in place of the file's first.
    pub block: u128,
    /// How many bytes of that block lie before the one asked for.
    pub skip: usize,
}

/// Where the cipher of a file whose first block has the number `first` stands
/// at its byte `at`. Matrix encrypts files with AES in counter mode
/// (AES-CTR), which numbers its blocks of 16 bytes one after the other and
/// goes on from zero after the largest number.
///
/// - VP-21: exactly there.
/// - VP-22: no precondition, never panics, never overflows.
pub fn counter_at(first: u128, at: u64) -> (r: Counter)
    ensures
        r.skip < 16,
        first + at / 16 <= u128::MAX ==> r.block == first + at / 16,
        first + at / 16 > u128::MAX ==> r.block == first + at / 16 - u128::MAX - 1,
        at == at / 16 * 16 + r.skip,
{
    let blocks = u128::from(at / 16);
    let left = u128::MAX - first;
    let block = if blocks <= left {
        first + blocks
    } else {
        blocks - left - 1
    };
    Counter { block, skip: (at % 16) as usize }
}

/// VP-21. Places in values.
pub proof fn lemma_vp21_places_in_values(zero: Counter, next: Counter, far: Counter)
    requires
        call_ensures(counter_at, (7, 15), zero),
        call_ensures(counter_at, (7, 16), next),
        call_ensures(counter_at, (u128::MAX, 40), far),
    ensures
        zero == (Counter { block: 7, skip: 15 }),
        next == (Counter { block: 8, skip: 0 }),
        far == (Counter { block: 1, skip: 8 }),
{
}

/// VP-20. A server that never answers is asked five times within 15 seconds of
/// waiting, and one that breaks off after something new each time, ten times.
pub proof fn lemma_vp20_waits_in_values()
    ensures
        spec_wait_ms(1) + spec_wait_ms(2) + spec_wait_ms(3) + spec_wait_ms(4) == 15_000,
        9 * spec_wait_ms(1) == 9_000,
{
}

} // verus!
