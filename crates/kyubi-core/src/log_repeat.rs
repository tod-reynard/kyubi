// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When the log writes a library's warning or error that says the same thing
//! again (D774): the first at once, those that follow as a count.
//!
//! Component 147 of [verification.md](../../../docs/verification.md),
//! properties LP-1 to LP-4.
//!
//! - [`heard`]: whether one more such record is written or held back;
//! - [`due`]: when what was held back is said, and when a record is forgotten.
//!
//! Times are milliseconds of one clock that never goes back.
use vstd::prelude::*;

verus! {

/// How long the same record is held back after it was first written.
pub const SHORTEST: u64 = 10_000;

/// The longest that a record is held back, and how long it has to stay away
/// after that to be forgotten.
pub const LONGEST: u64 = 3_600_000;

/// What is known of one record that was written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Said {
    /// Until when the same record is held back.
    pub until: u64,
    /// How long that is, from the last time something was written of it.
    pub window: u64,
    /// How many were held back since then.
    pub held: u64,
}

/// What is to be done about one record at some time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Nothing yet.
    Wait,
    /// Say that it came this many times more, and go on with this.
    Say(u64, Said),
    /// Forget it: the next one is a first one again.
    Forget,
}

/// `n` as a `u64`, or the largest there is for more.
closed spec fn spec_held(n: int) -> u64 {
    if n > u64::MAX {
        u64::MAX
    } else {
        n as u64
    }
}

/// LP-3. The window after `window`: four times as long, but never shorter than
/// [`SHORTEST`] nor longer than [`LONGEST`].
pub closed spec fn spec_longer(window: u64) -> u64 {
    if window * 4 < SHORTEST {
        SHORTEST
    } else if window * 4 > LONGEST {
        LONGEST
    } else {
        (window * 4) as u64
    }
}

/// What is known of a record that was written at `now`, to be held back for
/// `window` from then on.
pub closed spec fn spec_written(now: u64, window: u64) -> Said {
    Said { until: spec_held(now + window), window, held: 0 }
}

/// LP-2. Whether a record is a first one again at `now`: nothing is held back,
/// and none came in its window nor for [`LONGEST`] after it.
pub closed spec fn spec_forgotten(said: Said, now: u64) -> bool {
    said.held == 0 && now - said.until >= LONGEST
}

/// LP-1. What is known after one more record at `now`, and whether it is
/// written: the first is, and one that comes when its window has passed with
/// nothing held back. Any other is counted.
pub closed spec fn spec_heard(said: Option<Said>, now: u64) -> (Said, bool) {
    match said {
        None => (spec_written(now, SHORTEST), true),
        Some(said) => if spec_forgotten(said, now) {
            (spec_written(now, SHORTEST), true)
        } else if said.held == 0 && now >= said.until {
            (spec_written(now, spec_longer(said.window)), true)
        } else {
            (Said { held: spec_held(said.held + 1), ..said }, false)
        },
    }
}

/// LP-2. What is due at `now`: nothing within the window; after it the count of
/// what was held back; and once nothing came for [`LONGEST`] after it, to forget
/// the record.
pub closed spec fn spec_due(said: Said, now: u64) -> Due {
    if now < said.until {
        Due::Wait
    } else if said.held > 0 {
        Due::Say(said.held, spec_written(now, spec_longer(said.window)))
    } else if spec_forgotten(said, now) {
        Due::Forget
    } else {
        Due::Wait
    }
}

/// LP-4. One thing that happens to a record in a run.
pub ghost enum Moment {
    /// It came, at this time.
    Came(u64),
    /// It was asked what is due, at this time.
    Asked(u64),
}

/// LP-4. What the log says of a record over a run: what is known of it at the
/// end, how many were written as they are, and how many the counts name.
pub closed spec fn spec_run(run: Seq<Moment>) -> (Option<Said>, nat, nat)
    decreases run.len(),
{
    if run.len() == 0 {
        (None, 0, 0)
    } else {
        let (said, written, counted) = spec_run(run.drop_last());
        match run.last() {
            Moment::Came(now) => {
                let (after, write) = spec_heard(said, now);
                (
                    Some(after),
                    written + if write {
                        1nat
                    } else {
                        0
                    },
                    counted,
                )
            },
            Moment::Asked(now) => match said {
                None => (said, written, counted),
                Some(known) => match spec_due(known, now) {
                    Due::Wait => (said, written, counted),
                    Due::Say(count, after) => (Some(after), written, counted + count as nat),
                    Due::Forget => (None, written, counted),
                },
            },
        }
    }
}

/// LP-4. How many times the record came in a run.
pub closed spec fn spec_came(run: Seq<Moment>) -> nat
    decreases run.len(),
{
    if run.len() == 0 {
        0
    } else {
        spec_came(run.drop_last()) + if run.last() is Came {
            1nat
        } else {
            0
        }
    }
}

/// The window after `window` (LP-3).
fn longer(window: u64) -> (next: u64)
    ensures
        next == spec_longer(window),
        SHORTEST <= next <= LONGEST,
{
    window.saturating_mul(4).clamp(SHORTEST, LONGEST)
}

/// What is known of a record that was written at `now`.
fn written(now: u64, window: u64) -> (said: Said)
    ensures
        said == spec_written(now, window),
{
    Said { until: now.saturating_add(window), window, held: 0 }
}

/// Decides whether a record that came at `now` is written, from what is known
/// of the same one, and says what is known of it from then on.
///
/// LP-1: the first is written, always, and so is one that comes after its
/// window with nothing held back; any other adds one to the count. The function
/// has no precondition and never panics.
pub fn heard(said: Option<Said>, now: u64) -> (after: (Said, bool))
    ensures
        after == spec_heard(said, now),
        // LP-1.
        said is None ==> after.1,
        said is Some ==> (after.1 <==> said->0.held == 0 && now >= said->0.until),
        after.1 ==> after.0.held == 0,
        !after.1 && said->0.held < u64::MAX ==> after.0.held == said->0.held + 1,
        !after.1 ==> after.0.until == said->0.until && after.0.window == said->0.window,
        // LP-2: whether or not `due` was asked meanwhile, one that stayed away
        // is a first one again.
        said is Some && said->0.held == 0 && now >= said->0.until + LONGEST ==> after == spec_heard(
            None,
            now,
        ),
        // LP-3.
        after.1 && now <= u64::MAX - LONGEST ==> now + SHORTEST <= after.0.until <= now + LONGEST,
{
    match said {
        None => (written(now, SHORTEST), true),
        Some(said) => if said.held == 0 && now >= said.until {
            if now - said.until >= LONGEST {
                (written(now, SHORTEST), true)
            } else {
                (written(now, longer(said.window)), true)
            }
        } else {
            (Said { held: said.held.saturating_add(1), ..said }, false)
        },
    }
}

/// Decides what is due of a record at `now`.
///
/// LP-2: what was held back is said, whole, as soon as its window has passed,
/// and a record of which something is held back is never forgotten. The function
/// has no precondition and never panics.
pub fn due(said: Said, now: u64) -> (due: Due)
    ensures
        due == spec_due(said, now),
        // LP-2.
        due is Say <==> now >= said.until && said.held > 0,
        due is Say ==> due->Say_0 == said.held && due->Say_1.held == 0,
        due is Forget <==> said.held == 0 && now >= said.until + LONGEST,
        // LP-3.
        due is Say && now <= u64::MAX - LONGEST ==> now + SHORTEST <= due->Say_1.until <= now
            + LONGEST,
{
    if now < said.until {
        Due::Wait
    } else if said.held > 0 {
        Due::Say(said.held, written(now, longer(said.window)))
    } else if now - said.until >= LONGEST {
        Due::Forget
    } else {
        Due::Wait
    }
}

/// LP-3. The windows in values: 10 s, 40 s, 160 s, 640 s, 2,560 s and then an
/// hour for good.
pub proof fn lemma_lp3_windows_in_values()
    ensures
        spec_heard(None, 0).0.window == 10_000,
        spec_longer(10_000) == 40_000,
        spec_longer(40_000) == 160_000,
        spec_longer(160_000) == 640_000,
        spec_longer(640_000) == 2_560_000,
        spec_longer(2_560_000) == 3_600_000,
        spec_longer(3_600_000) == 3_600_000,
{
}

/// LP-1, LP-2. A burst in values: of 58 records within a second the first is
/// written, and ten seconds after it the log says that 57 more came.
pub proof fn lemma_lp2_a_burst_in_values()
    ensures
        ({
            let (first, write) = spec_heard(None, 5_000);
            let (second, again) = spec_heard(Some(first), 5_400);
            let burst = Said { held: 57, ..first };
            &&& write && !again && second.held == 1
            &&& spec_due(burst, 14_999) is Wait
            &&& spec_due(burst, 15_000) == Due::Say(
                57,
                Said { until: 55_000, window: 40_000, held: 0 },
            )
        }),
{
}

/// LP-4. No record is lost, over any run: each that came was written, or is in a
/// count that was said, or in the one still held back.
pub proof fn lemma_lp4_none_is_lost(run: Seq<Moment>)
    requires
        run.len() <= u64::MAX,
    ensures
        ({
            let (said, written, counted) = spec_run(run);
            let held = match said {
                Some(said) => said.held as nat,
                None => 0,
            };
            &&& written + counted + held == spec_came(run)
            &&& spec_came(run) <= run.len()
            &&& spec_came(run) > 0 || said is Some ==> written > 0
        }),
    decreases run.len(),
{
    if run.len() > 0 {
        lemma_lp4_none_is_lost(run.drop_last());
    }
}

} // verus!
