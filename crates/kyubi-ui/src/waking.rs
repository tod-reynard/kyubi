// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Looks that are due at a time, and a computer that slept past it.
//!
//! When the computer wakes, the times of several accounts and profiles are
//! over at once, and acting on them in that moment would show that they
//! belong together (D11). Each then waits a random time of its own first, as
//! an account's sync does (D107), whatever asks for the look: the timer, or
//! an event that the waking brought, such as the end of a connection.

use std::time::{Duration, Instant};

use gpui::Task;
use kyubi_core::sync_restart::RESTART_BOUNDS;
use kyubi_core::timing::delay_in;

/// A look that comes later than this was held up, most likely because the
/// computer slept.
const LATE: Duration = Duration::from_secs(1);

/// A look at something once its time has come.
pub(crate) struct Look {
    due: Instant,
    /// Whether this is the wait after a sleep.
    woke: bool,
    /// Looks when it is due.
    _task: Task<()>,
}

/// What a look that is asked for has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Look now.
    Now,
    /// Nothing: the wait after a sleep goes on.
    Waits,
    /// Wait for [`after_waking`] first.
    HeldUp,
}

impl Look {
    /// `task` looks at `due`.
    pub(crate) const fn new(due: Instant, woke: bool, task: Task<()>) -> Self {
        Self {
            due,
            woke,
            _task: task,
        }
    }

    /// Something asks for the look at `now`.
    pub(crate) fn asked(&self, now: Instant) -> Asked {
        if self.woke && now < self.due {
            Asked::Waits
        } else if now.saturating_duration_since(self.due) > LATE {
            Asked::HeldUp
        } else {
            Asked::Now
        }
    }
}

/// How long to wait after a sleep, drawn from `seed`: never no time at all,
/// which would be the moment the computer wakes.
pub(crate) fn after_waking(seed: u64) -> Duration {
    Duration::from_millis(u64::from(delay_in(seed, 0, RESTART_BOUNDS.wake_ms)).max(1))
}

/// A computer that sleeps for `time`: the clock goes on and nothing runs, so
/// every timer that came due is late when it wakes.
/// `BackgroundExecutor::advance_clock` instead runs each at its own time.
#[cfg(test)]
pub(crate) fn sleep_through(cx: &mut gpui::VisualTestContext, time: Duration) {
    cx.dispatcher.scheduler().clock().advance(time);
    cx.run_until_parked();
}
