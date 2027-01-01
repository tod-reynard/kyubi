// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The badge of the log's button (D814): how many warnings and errors the log
//! took since it was last on screen, and whether an error is among them.
//!
//! Component 151 of [verification.md](../../../docs/verification.md),
//! properties LU-1 to LU-5.
//!
//! - [`LogCounts::counted`]: the counts since the start of the run, one record
//!   further;
//! - [`log_badge`]: what the button shows of them;
//! - [`seen_after`]: what counts as seen from now on.
use crate::log_filter::Level;
use vstd::prelude::*;

verus! {

/// How many warnings and errors the log took since the start of the run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LogCounts {
    /// Records of level `warn`.
    pub warnings: u64,
    /// Records of level `error`.
    pub errors: u64,
}

/// What the log's button shows while something is unseen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LogBadge {
    /// The unseen warnings.
    pub warnings: u64,
    /// The unseen errors.
    pub errors: u64,
    /// The number on the badge: both together.
    pub count: u64,
    /// Whether an error is among them, so that the badge is in the danger
    /// colour and has an exclamation mark.
    pub loud: bool,
}

/// `n` as a `u64`: 0 for less, and the largest there is for more.
closed spec fn spec_held(n: int) -> u64 {
    if n < 0 {
        0
    } else if n > u64::MAX {
        u64::MAX
    } else {
        n as u64
    }
}

/// LU-1. The counts after one more record: a warning and an error each add one
/// to their own count, and no other level adds anything.
pub closed spec fn spec_counted(counts: LogCounts, level: Level) -> LogCounts {
    match level {
        Level::Warn => LogCounts { warnings: spec_held(counts.warnings + 1), ..counts },
        Level::Error => LogCounts { errors: spec_held(counts.errors + 1), ..counts },
        Level::Info | Level::Debug | Level::Trace => counts,
    }
}

/// LU-2, LU-3. The badge of a window: none while a log panel is on screen in it
/// or nothing is unseen, and else what is unseen of each level and of both.
pub closed spec fn spec_log_badge(all: LogCounts, seen: LogCounts, on_screen: bool) -> Option<
    LogBadge,
> {
    let warnings = spec_held(all.warnings - seen.warnings);
    let errors = spec_held(all.errors - seen.errors);
    if on_screen || warnings + errors == 0 {
        None
    } else {
        Some(LogBadge { warnings, errors, count: spec_held(warnings + errors), loud: errors > 0 })
    }
}

/// LU-4. What counts as seen: all it is given while a log panel is on screen in
/// the window that asks, and else what did before.
pub closed spec fn spec_seen_after(all: LogCounts, seen: LogCounts, on_screen: bool) -> LogCounts {
    if on_screen {
        all
    } else {
        seen
    }
}

/// LU-5. One thing that happens in a run.
pub ghost enum Moment {
    /// The log stores a record of this level.
    Stored(Level),
    /// A window asks [`seen_after`], with a log panel on screen in it or not. It
    /// stands where the window read `all`: a record stored between that and the
    /// call comes after it.
    Looked(bool),
}

/// LU-5. The counts and what is seen of them after a run, by the functions of
/// this module.
pub closed spec fn spec_run(run: Seq<Moment>) -> (LogCounts, LogCounts)
    decreases run.len(),
{
    if run.len() == 0 {
        (LogCounts { warnings: 0, errors: 0 }, LogCounts { warnings: 0, errors: 0 })
    } else {
        let (all, seen) = spec_run(run.drop_last());
        match run.last() {
            Moment::Stored(level) => (spec_counted(all, level), seen),
            Moment::Looked(on_screen) => (all, spec_seen_after(all, seen, on_screen)),
        }
    }
}

/// LU-5. How many records of a level a run stored since the log was last on
/// screen, in whichever window, or since its start where it never was. It reads
/// the run backwards and knows no counts.
pub closed spec fn spec_stored_since(run: Seq<Moment>, level: Level) -> nat
    decreases run.len(),
{
    if run.len() == 0 || run.last() == Moment::Looked(true) {
        0
    } else {
        spec_stored_since(run.drop_last(), level) + if run.last() == Moment::Stored(level) {
            1nat
        } else {
            0
        }
    }
}

impl LogCounts {
    /// The counts at the start of a run.
    pub fn none() -> (counts: LogCounts)
        ensures
            counts.warnings == 0,
            counts.errors == 0,
    {
        LogCounts { warnings: 0, errors: 0 }
    }

    /// Counts one more record of the log.
    ///
    /// LU-1: a warning adds one to the warnings, an error one to the errors,
    /// and any other level nothing. A count stops at the largest there is. The
    /// function has no precondition and never panics.
    #[must_use]
    pub fn counted(self, level: Level) -> (counts: LogCounts)
        ensures
            counts == spec_counted(self, level),
            level is Warn && self.warnings < u64::MAX ==> counts.warnings == self.warnings + 1,
            !(level is Warn) ==> counts.warnings == self.warnings,
            level is Error && self.errors < u64::MAX ==> counts.errors == self.errors + 1,
            !(level is Error) ==> counts.errors == self.errors,
            counts.warnings >= self.warnings && counts.errors >= self.errors,
    {
        match level {
            Level::Warn => LogCounts { warnings: self.warnings.saturating_add(1), ..self },
            Level::Error => LogCounts { errors: self.errors.saturating_add(1), ..self },
            Level::Info | Level::Debug | Level::Trace => self,
        }
    }
}

/// Decides the badge of the log's button in one window, from the counts since
/// the start of the run, those that were seen in any window ([`seen_after`]),
/// and whether that window's own layout has a log panel on screen. A look in
/// another window reaches this one through `seen` alone.
///
/// LU-2: there is none exactly while such a panel is on screen or nothing is
/// unseen. LU-3: it says how many warnings and how many errors are unseen, the
/// number of both, and is loud exactly when an error is among them. The
/// function has no precondition and never panics.
pub fn log_badge(all: LogCounts, seen: LogCounts, on_screen: bool) -> (badge: Option<LogBadge>)
    ensures
        badge == spec_log_badge(all, seen, on_screen),
        // LU-2.
        badge is None <==> on_screen || (all.warnings <= seen.warnings && all.errors
            <= seen.errors),
        // LU-3.
        badge is Some && all.warnings >= seen.warnings ==> seen.warnings + badge->0.warnings
            == all.warnings,
        badge is Some && all.warnings < seen.warnings ==> badge->0.warnings == 0,
        badge is Some && all.errors >= seen.errors ==> seen.errors + badge->0.errors == all.errors,
        badge is Some && all.errors < seen.errors ==> badge->0.errors == 0,
        badge is Some && badge->0.warnings + badge->0.errors <= u64::MAX ==> badge->0.count
            == badge->0.warnings + badge->0.errors,
        badge is Some && badge->0.warnings + badge->0.errors > u64::MAX ==> badge->0.count
            == u64::MAX,
        badge is Some ==> (badge->0.loud <==> all.errors > seen.errors),
{
    let warnings = all.warnings.saturating_sub(seen.warnings);
    let errors = all.errors.saturating_sub(seen.errors);
    if on_screen || (warnings == 0 && errors == 0) {
        None
    } else {
        Some(
            LogBadge { warnings, errors, count: warnings.saturating_add(errors), loud: errors > 0 },
        )
    }
}

/// Decides which counts are seen from now on, in every window, when one window
/// is drawn. `on_screen` is whether that window's own layout has a log panel on
/// screen.
///
/// LU-4: all of `all` while one is, and else those that were before. So `all`
/// is what the window read before its log panels read the log, never a later
/// count, which could hold a record that no panel has read. The function has no
/// precondition and never panics.
pub fn seen_after(all: LogCounts, seen: LogCounts, on_screen: bool) -> (now: LogCounts)
    ensures
        now == spec_seen_after(all, seen, on_screen),
        on_screen ==> now == all,
        !on_screen ==> now == seen,
{
    if on_screen {
        all
    } else {
        seen
    }
}

/// LU-2, LU-3. The badge in values: three warnings are a quiet 3; two and an
/// error a loud 3; an error that was seen before the warning that was not
/// leaves the badge quiet; and nothing shows where nothing is new, or where
/// the log is on screen.
pub proof fn lemma_lu3_badges_in_values()
    ensures
        ({
            let start = LogCounts { warnings: 0, errors: 0 };
            let earlier = LogCounts { warnings: 5, errors: 1 };
            &&& spec_log_badge(LogCounts { warnings: 3, errors: 0 }, start, false) == Some(
                LogBadge { warnings: 3, errors: 0, count: 3, loud: false },
            )
            &&& spec_log_badge(LogCounts { warnings: 2, errors: 1 }, start, false) == Some(
                LogBadge { warnings: 2, errors: 1, count: 3, loud: true },
            )
            &&& spec_log_badge(LogCounts { warnings: 6, errors: 1 }, earlier, false) == Some(
                LogBadge { warnings: 1, errors: 0, count: 1, loud: false },
            )
            &&& spec_log_badge(start, start, false) is None
            &&& spec_log_badge(earlier, earlier, false) is None
            &&& spec_log_badge(LogCounts { warnings: 6, errors: 2 }, earlier, true) is None
        }),
{
}

/// LU-4. Once the log was on screen in one window nothing is unseen, whatever
/// was before, so the others (whose `on_screen` is false) show no badge either;
/// one more error is then a loud 1, one more warning a quiet 1, and a record of
/// another level nothing. A log that is not on screen changes no badge.
pub proof fn lemma_lu4_a_look_clears_the_badge(all: LogCounts, seen: LogCounts)
    ensures
        ({
            let now = spec_seen_after(all, seen, true);
            &&& spec_log_badge(all, now, false) is None
            &&& all.errors < u64::MAX ==> spec_log_badge(
                spec_counted(all, Level::Error),
                now,
                false,
            ) == Some(LogBadge { warnings: 0, errors: 1, count: 1, loud: true })
            &&& all.warnings < u64::MAX ==> spec_log_badge(
                spec_counted(all, Level::Warn),
                now,
                false,
            ) == Some(LogBadge { warnings: 1, errors: 0, count: 1, loud: false })
            &&& spec_log_badge(spec_counted(all, Level::Info), now, false) is None
        }),
        spec_log_badge(all, spec_seen_after(all, seen, false), false) == spec_log_badge(
            all,
            seen,
            false,
        ),
{
}

/// After any run each count is what is seen of it and what was stored since the
/// last look, and both counts together are at most the run's length, so that
/// neither of them was ever held.
proof fn lemma_run_counts_since_the_last_look(run: Seq<Moment>)
    requires
        run.len() <= u64::MAX,
    ensures
        ({
            let (all, seen) = spec_run(run);
            &&& all.warnings == seen.warnings + spec_stored_since(run, Level::Warn)
            &&& all.errors == seen.errors + spec_stored_since(run, Level::Error)
            &&& all.warnings + all.errors <= run.len()
        }),
    decreases run.len(),
{
    if run.len() > 0 {
        lemma_run_counts_since_the_last_look(run.drop_last());
    }
}

/// LU-5. D814's sentence over any run: the badge counts exactly the warnings
/// and the errors that were stored since the log was last on screen, also those
/// the full log has dropped.
pub proof fn lemma_lu5_the_badge_counts_what_came_since(run: Seq<Moment>)
    requires
        run.len() <= u64::MAX,
    ensures
        ({
            let (all, seen) = spec_run(run);
            let warnings = spec_stored_since(run, Level::Warn);
            let errors = spec_stored_since(run, Level::Error);
            &&& spec_log_badge(all, seen, true) is None
            &&& warnings + errors == 0 ==> spec_log_badge(all, seen, false) is None
            &&& warnings + errors > 0 ==> spec_log_badge(all, seen, false) == Some(
                LogBadge {
                    warnings: warnings as u64,
                    errors: errors as u64,
                    count: (warnings + errors) as u64,
                    loud: errors > 0,
                },
            )
        }),
{
    lemma_run_counts_since_the_last_look(run);
}

} // verus!
