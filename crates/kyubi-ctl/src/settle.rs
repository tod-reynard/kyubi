// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The idle engine behind `wait idle` and the settle of `do`, `keys` and
//! `type` ([testing-and-automation.md](../../../docs/testing-and-automation.md#waiting-for-idle)).
//!
//! The app answers each `idle` poll after drawing a frame, with its busy
//! counter and both revisions. The rule is a synchronous step (D18): an
//! observation goes in with the time it was made, and the answer is
//! whether the app has settled. It has settled when the busy counter is
//! zero and neither revision has moved for the quiet period, measured
//! between two observations, each made after a frame. A decision over
//! plain data, so a candidate for `kyubi-core` (D15); it lives here until
//! the core has one (TODO.md, the automation endpoint).

use std::time::{Duration, Instant};

use kyubi_automation_proto::{Request, Response};

/// How long the revisions must stay still, by default.
pub(crate) const DEFAULT_QUIET: Duration = Duration::from_millis(50);

/// How long to sleep between polls.
const POLL: Duration = Duration::from_millis(25);

/// The settle rule's state: the revisions last seen with the busy counter at
/// zero, and since when, in milliseconds on the caller's clock.
#[derive(Debug, Default)]
pub(crate) struct Settle {
    quiet_ms: u64,
    still_since: Option<(u64, u64, u64)>,
}

impl Settle {
    pub(crate) fn new(quiet: Duration) -> Self {
        Self {
            quiet_ms: u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX),
            still_since: None,
        }
    }

    /// Takes one observation, made at `now_ms` after a frame, and says
    /// whether the app has settled.
    pub(crate) fn observe(
        &mut self,
        now_ms: u64,
        busy: usize,
        revision: u64,
        data_revision: u64,
    ) -> bool {
        if busy != 0 {
            self.still_since = None;
            return false;
        }
        match self.still_since {
            Some((r, d, since)) if r == revision && d == data_revision => {
                now_ms.saturating_sub(since) >= self.quiet_ms
            }
            _ => {
                self.still_since = Some((revision, data_revision, now_ms));
                false
            }
        }
    }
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
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut rule = Settle::new(quiet);
    loop {
        if let Response::Idle {
            busy,
            revision,
            data_revision,
        } = crate::call(root, &Request::Idle)?
            && rule.observe(elapsed(), busy, revision, data_revision)
        {
            return Ok(Some(Settled {
                revision,
                data_revision,
                waited_ms: elapsed(),
            }));
        }
        if started.elapsed() > timeout {
            return Ok(None);
        }
        crate::pause(u64::try_from(POLL.as_millis()).unwrap_or(25));
    }
}

#[cfg(test)]
mod tests {
    use super::Settle;
    use std::time::Duration;

    #[test]
    fn settles_only_after_the_quiet_period_with_nothing_busy() {
        let mut rule = Settle::new(Duration::from_millis(50));
        assert!(!rule.observe(0, 0, 1, 1), "one observation is never enough");
        assert!(!rule.observe(30, 0, 1, 1), "not yet quiet for 50 ms");
        assert!(rule.observe(50, 0, 1, 1));
    }

    #[test]
    fn a_revision_bump_restarts_the_quiet_period() {
        let mut rule = Settle::new(Duration::from_millis(50));
        assert!(!rule.observe(0, 0, 1, 1));
        assert!(!rule.observe(40, 0, 2, 1));
        assert!(!rule.observe(80, 0, 2, 1));
        assert!(!rule.observe(85, 0, 2, 2), "the data revision counts too");
        assert!(rule.observe(135, 0, 2, 2));
    }

    #[test]
    fn busy_work_holds_it_off_however_long_it_is_still() {
        let mut rule = Settle::new(Duration::from_millis(50));
        assert!(!rule.observe(0, 1, 1, 1));
        assert!(!rule.observe(500, 1, 1, 1));
        assert!(
            !rule.observe(510, 0, 1, 1),
            "the quiet period starts when busy drops"
        );
        assert!(rule.observe(560, 0, 1, 1));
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
