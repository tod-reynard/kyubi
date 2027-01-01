// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reports of a resume from sleep and of a network change, so that each
//! account's sync tries again soon instead of waiting out its delay
//! ([D107, D111](../../../docs/architecture.md#decision-records); the
//! account actors' `Command::Wake`).
//!
//! What is reported, per platform:
//!
//! - Windows: a resume, from `RegisterSuspendResumeNotification` with
//!   `DEVICE_NOTIFY_CALLBACK` (Windows 8 and later), on
//!   `PBT_APMRESUMEAUTOMATIC`, which Windows sends on every resume; and a
//!   network change, from `NotifyNetworkConnectivityHintChange`, on every
//!   change of the aggregate connectivity level or cost hint. That call
//!   exists from Windows 10, version 2004 (build 19041); it is looked up
//!   when the watch starts, so on an older build only resumes are
//!   reported.
//! - On Linux and FreeBSD nothing here: `kyubi`'s `wakes` asks the system
//!   bus (D795).
//! - Elsewhere (macOS, the other BSDs): nothing yet (`TODO.md`, "The
//!   platform's wake hooks beyond Windows").
//!
//! It decides nothing and reads nothing it reports: the connectivity hint
//! is dropped unread, so no proxy, resolver or route is ever read from the
//! system (D20), and a report only asks for an early retry over the
//! account's own route (D6). The one choice made here is which power event
//! is a resume: the event's number is compared with
//! `PBT_APMRESUMEAUTOMATIC` alone, a comparison of a name with a literal,
//! which a test pins (verification.md, "Left in the shell without a
//! class", D88).

use std::io;

#[cfg(windows)]
mod windows;

/// What the system reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeCause {
    /// The machine resumed from sleep or hibernation.
    Resumed,
    /// The machine's network connectivity changed.
    NetworkChanged,
}

impl WakeCause {
    /// The cause's name, for logs.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Resumed => "resumed",
            Self::NetworkChanged => "network_changed",
        }
    }
}

/// What receives the reports. It is called on a thread of the operating
/// system's, so it must return at once (a channel's send) and never block;
/// a panic in it is caught and dropped.
pub type WakeSink = Box<dyn Fn(WakeCause) + Send + Sync + 'static>;

/// The registrations [`watch_wakes`] made; dropping it ends them.
#[derive(Debug)]
pub struct WakeWatch {
    #[cfg(windows)]
    _registrations: windows::Watch,
    resume: bool,
    network: bool,
}

impl WakeWatch {
    /// Whether a resume from sleep is reported.
    #[must_use]
    pub fn reports_resume(&self) -> bool {
        self.resume
    }

    /// Whether a network change is reported.
    #[must_use]
    pub fn reports_network(&self) -> bool {
        self.network
    }
}

/// Starts reporting resumes and network changes to `sink` until the
/// returned [`WakeWatch`] drops. Where the platform reports nothing, it
/// succeeds and reports nothing ([`WakeWatch::reports_resume`] and
/// [`WakeWatch::reports_network`] say which).
///
/// # Errors
///
/// When the operating system refuses a registration; nothing stays
/// registered then.
pub fn watch_wakes(sink: WakeSink) -> io::Result<WakeWatch> {
    watch(sink, false)
}

/// [`watch_wakes`], with `initial` asking Windows for a report of the
/// network's state at once (`InitialNotification`), which the tests use to
/// see a report arrive. Elsewhere `initial` changes nothing.
#[cfg_attr(
    not(windows),
    expect(
        clippy::unnecessary_wraps,
        reason = "only Windows registers anything that can be refused"
    )
)]
fn watch(sink: WakeSink, initial: bool) -> io::Result<WakeWatch> {
    #[cfg(windows)]
    {
        windows::watch(sink, initial).map(|registrations| WakeWatch {
            resume: true,
            network: registrations.reports_network(),
            _registrations: registrations,
        })
    }
    #[cfg(not(windows))]
    {
        drop((sink, initial));
        Ok(WakeWatch {
            resume: false,
            network: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::{WakeCause, WakeSink};

    /// A sink that forwards every report to a channel.
    fn channel() -> (WakeSink, mpsc::Receiver<WakeCause>) {
        let (tx, rx) = mpsc::channel();
        let sink: WakeSink = Box::new(move |cause| {
            let _gone = tx.send(cause);
        });
        (sink, rx)
    }

    #[test]
    fn causes_have_their_log_names() {
        assert_eq!(WakeCause::Resumed.name(), "resumed");
        assert_eq!(WakeCause::NetworkChanged.name(), "network_changed");
    }

    /// The registrations succeed, say what they report, and end on drop.
    /// The Windows runners are newer than build 19041, so there both kinds
    /// are reported.
    #[test]
    fn the_watch_registers_and_ends() {
        let (sink, _rx) = channel();
        let watch = super::watch_wakes(sink).expect("the system takes the registrations");
        assert_eq!(watch.reports_resume(), cfg!(windows));
        assert_eq!(watch.reports_network(), cfg!(windows));
        // The watch ends here, as it goes out of scope.
    }

    /// On Windows, the network registration reports through the sink: with
    /// `InitialNotification` the system reports the current hint at once,
    /// which arrives as a network change.
    #[cfg(windows)]
    #[test]
    fn a_network_report_reaches_the_sink() {
        use std::time::Duration;

        let (sink, rx) = channel();
        let watch = super::watch(sink, true).expect("the system takes the registrations");
        let cause = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("the initial hint arrives");
        assert_eq!(cause, WakeCause::NetworkChanged);
        drop(watch);
    }
}
