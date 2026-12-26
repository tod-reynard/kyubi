// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reports that the system locks its screen or is about to sleep, so that
//! kyubi can lock itself
//! ([D636](../../../docs/architecture.md#decision-records)).
//!
//! What is reported, per platform:
//!
//! - Windows: both. The lock from `WTSRegisterSessionNotification`, to a
//!   window of its own that is never shown; sleep from
//!   `RegisterSuspendResumeNotification`, on `PBT_APMSUSPEND`. Windows waits
//!   about two seconds for that callback, and the callback waits as long as
//!   the [`SleepHold`] lives.
//! - macOS: both, from the notifications `com.apple.screenIsLocked`, which
//!   Apple does not document, and `NSWorkspaceWillSleepNotification`. They
//!   arrive on the main thread, which cannot wait for itself, so sleep is not
//!   held up.
//! - Elsewhere nothing. On Linux and FreeBSD the `kyubi` crate asks logind
//!   over the system bus, which needs no unsafe call.
//!
//! It decides nothing: whether kyubi locks is the core's answer.

use std::any::Any;
use std::io;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// What the system reported.
#[derive(Debug)]
pub enum SessionEvent {
    /// The screen of the user's session was locked.
    ScreenLocked,
    /// The machine goes to sleep once the hold is dropped, or when the system
    /// waits no longer.
    Sleeping(SleepHold),
}

/// Has the machine's sleep wait, for as long as the system allows.
pub struct SleepHold {
    _held: Option<Box<dyn Any + Send>>,
}

impl SleepHold {
    /// A hold that ends when `held` is dropped.
    pub fn new(held: impl Any + Send) -> Self {
        Self {
            _held: Some(Box::new(held)),
        }
    }

    /// One that holds nothing up.
    #[must_use]
    pub const fn none() -> Self {
        Self { _held: None }
    }
}

impl std::fmt::Debug for SleepHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SleepHold(..)")
    }
}

/// What receives the reports, on a thread of the system's: it must return at
/// once and never block. A panic in it is caught and dropped.
pub type SessionSink = Box<dyn Fn(SessionEvent) + Send + Sync + 'static>;

/// Which reports come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionWatch {
    /// The lock of the screen.
    pub lock: bool,
    /// Sleep.
    pub sleep: bool,
}

/// Starts reporting to `sink`, for as long as the process runs. Call it once,
/// on the main thread. What the system refuses to report is missing from the
/// answer.
///
/// # Errors
///
/// When no thread starts for the reports.
#[cfg_attr(
    not(windows),
    expect(clippy::unnecessary_wraps, reason = "only Windows starts a thread")
)]
pub fn watch_session(sink: SessionSink) -> io::Result<SessionWatch> {
    #[cfg(windows)]
    return windows::watch(sink);
    #[cfg(target_os = "macos")]
    return Ok(macos::watch(sink));
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        drop(sink);
        Ok(SessionWatch::default())
    }
}

/// Calls `sink`, and drops a panic of the sink's: the callers are the
/// system's, which must not be unwound into.
#[cfg(any(windows, target_os = "macos"))]
fn report(sink: &SessionSink, event: SessionEvent) {
    let _caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(event)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_ends_when_it_is_dropped() {
        let (held, released) = std::sync::mpsc::channel::<()>();
        let hold = SleepHold::new(held);
        assert_eq!(
            released.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        );
        drop(hold);
        assert_eq!(
            released.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }
}
