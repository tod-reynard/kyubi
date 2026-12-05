// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The idle engine behind `wait idle` and the settle of `do`, `keys` and
//! `type` ([testing-and-automation.md](../../../docs/testing-and-automation.md#waiting-for-idle)).
//!
//! The app answers each `idle` poll after drawing a frame, with its busy
//! counter and both revisions. Whether those answers show a settled app is
//! the core's decision (D15): `kyubi_core::settle::Settle` is a synchronous
//! step (D18) that takes each observation with the time it was made and
//! says whether the app has settled, which is when nothing is busy and
//! neither revision has moved between two observations at least the quiet
//! period apart (verification.md, component 33, IS-1 to IS-6). This module
//! polls, reads the clock and carries the answer out.

use std::time::{Duration, Instant};

use kyubi_automation_proto::{Request, Response};
use kyubi_core::settle::{Observation, Settle};

/// How long the revisions must stay still, by default.
pub(crate) const DEFAULT_QUIET: Duration = Duration::from_millis(50);

/// How long to sleep between polls.
const POLL: Duration = Duration::from_millis(25);

/// A duration in whole milliseconds, as the core's rule counts time.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// What a settled app looked like, and how long settling took.
pub(crate) struct Settled {
    pub(crate) revision: u64,
    pub(crate) data_revision: u64,
    pub(crate) waited_ms: u64,
}

/// Polls `idle` until [`Settle`] says the app has settled, or `timeout`
/// passes. `None` means it did not settle in time.
pub(crate) fn until_idle(
    root: &std::path::Path,
    quiet: Duration,
    timeout: Duration,
) -> Result<Option<Settled>, crate::Failure> {
    let started = Instant::now();
    let elapsed = || millis(started.elapsed());
    let mut rule = Settle::start(millis(quiet));
    loop {
        if let Response::Idle {
            busy,
            revision,
            data_revision,
        } = crate::call(root, &Request::Idle)?
        {
            // The core says whether this observation settles the wait.
            let (next, settled) = rule.observe(Observation {
                at_ms: elapsed(),
                busy: u64::try_from(busy).unwrap_or(u64::MAX),
                revision,
                data_revision,
            });
            rule = next;
            if settled {
                return Ok(Some(Settled {
                    revision,
                    data_revision,
                    waited_ms: elapsed(),
                }));
            }
        }
        if started.elapsed() > timeout {
            return Ok(None);
        }
        crate::pause(u64::try_from(POLL.as_millis()).unwrap_or(25));
    }
}

/// The shell's tests of the core's settle rule (IS-1 to IS-5): tested
/// here, verified in `kyubi-core`.
#[cfg(test)]
mod tests {
    use kyubi_core::settle::{Observation, Settle};

    /// Feeds `seen` as (time, busy, revision, data revision) to a wait with
    /// the quiet period `quiet_ms` and returns each answer.
    fn answers(quiet_ms: u64, seen: &[(u64, u64, u64, u64)]) -> Vec<bool> {
        let mut rule = Settle::start(quiet_ms);
        let mut out = Vec::new();
        for &(at_ms, busy, revision, data_revision) in seen {
            let (next, settled) = rule.observe(Observation {
                at_ms,
                busy,
                revision,
                data_revision,
            });
            rule = next;
            out.push(settled);
        }
        out
    }

    #[test]
    fn settles_only_after_the_quiet_period_with_nothing_busy() {
        // IS-2, IS-4: one observation is never enough, and 30 ms is not 50.
        assert_eq!(
            answers(50, &[(0, 0, 1, 1), (30, 0, 1, 1), (50, 0, 1, 1)]),
            [false, false, true]
        );
    }

    #[test]
    fn a_revision_bump_restarts_the_quiet_period() {
        // IS-2: the data revision counts too.
        assert_eq!(
            answers(
                50,
                &[
                    (0, 0, 1, 1),
                    (40, 0, 2, 1),
                    (80, 0, 2, 1),
                    (85, 0, 2, 2),
                    (135, 0, 2, 2)
                ]
            ),
            [false, false, false, false, true]
        );
    }

    #[test]
    fn busy_work_holds_it_off_however_long_it_is_still() {
        // IS-1: the quiet period starts when busy drops.
        assert_eq!(
            answers(
                50,
                &[(0, 1, 1, 1), (500, 1, 1, 1), (510, 0, 1, 1), (560, 0, 1, 1)]
            ),
            [false, false, false, true]
        );
        // A busy observation in the middle of a still run ends it.
        assert_eq!(
            answers(
                50,
                &[
                    (0, 0, 1, 1),
                    (40, 3, 1, 1),
                    (60, 0, 1, 1),
                    (100, 0, 1, 1),
                    (110, 0, 1, 1)
                ]
            ),
            [false, false, false, false, true]
        );
    }

    #[test]
    fn no_quiet_period_still_takes_two_observations_that_agree() {
        // IS-4.
        assert_eq!(
            answers(0, &[(0, 0, 1, 1), (0, 0, 1, 1), (1, 0, 2, 1), (1, 0, 2, 1)]),
            [false, true, false, true]
        );
    }

    #[test]
    fn a_clock_set_back_counts_as_no_time_passed() {
        // IS-5: the run began at 100, so 90 and 120 are not 50 ms later.
        assert_eq!(
            answers(
                50,
                &[
                    (100, 0, 1, 1),
                    (90, 0, 1, 1),
                    (120, 0, 1, 1),
                    (150, 0, 1, 1)
                ]
            ),
            [false, false, false, true]
        );
    }
}

/// The settle options of `do`, `keys` and `type`.
#[derive(clap::Args)]
pub(crate) struct Args {
    /// Answer as soon as the input is dispatched and a frame drawn, without
    /// waiting for idle.
    #[arg(long)]
    no_settle: bool,
    /// How long to wait for idle after dispatching, with a unit.
    #[arg(long, default_value = "30s")]
    timeout: String,
}

impl Args {
    /// Dispatches `request`, then waits for idle unless `--no-settle`.
    /// `out` gets `dispatched`, `revision_changed` and `settled`. A request
    /// that was dispatched but did not settle in time fails with
    /// `SettleTimeout` and `{dispatched: true, settled: false}`, so a caller
    /// never retries a send that already happened.
    pub(crate) fn run(
        &self,
        root: &std::path::Path,
        request: &Request,
        mut out: serde_json::Value,
    ) -> Result<serde_json::Value, crate::Failure> {
        let timeout = crate::parse_duration(&self.timeout)?;
        // The state before, so a change made after the frame the app answers
        // on (an async step the input started) still counts.
        let before = if self.no_settle {
            None
        } else {
            match crate::call(root, &Request::Idle)? {
                Response::Idle {
                    revision,
                    data_revision,
                    ..
                } => Some((revision, data_revision)),
                other => return Err(crate::unexpected(&other)),
            }
        };
        let changed = crate::dispatched(crate::call(root, request)?)?;
        out["dispatched"] = true.into();
        out["revision_changed"] = changed.into();
        out["settled"] = false.into();
        let Some(before) = before else {
            return Ok(out);
        };
        match until_idle(root, DEFAULT_QUIET, timeout)? {
            Some(s) => {
                out["revision_changed"] =
                    (changed || (s.revision, s.data_revision) != before).into();
                out["settled"] = true.into();
                out["waited_ms"] = s.waited_ms.into();
                Ok(out)
            }
            None => Err(crate::Failure::new(
                1,
                "SettleTimeout",
                "the input was dispatched, but the app did not settle in time",
            )
            .with_detail(serde_json::json!({ "dispatched": true, "settled": false }))),
        }
    }
}
