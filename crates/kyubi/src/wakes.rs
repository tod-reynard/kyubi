// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The platform's reports of a resume from sleep and of a network change,
//! passed to every account of every connected profile
//! ([D107](../../../docs/architecture.md#decision-records)), so that an
//! account whose sync stopped tries again within a few seconds instead of
//! waiting out a delay of up to a minute.
//!
//! `kyubi_platform::watch_wakes` calls its sink on a thread of the
//! system's; the sink only sends the report into a channel. A task on the
//! GPUI main thread takes each report, reads the account handles
//! and hands both to `kyubi_matrix::account::wake::wake_all`, which sends
//! every account `Command::Wake`. Each actor then draws its own delay from
//! the core (SY-4, SY-8), so the accounts do not start syncing at one
//! instant (D11), and restarts only its own service on its own route (D6).
//! The registrations live as long as the app, in a global. On Linux and
//! FreeBSD the reports come over the system bus instead (`system_bus`).

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use gpui::Global;
use gpui::{App, AsyncApp, Entity};
use kyubi_matrix::account::wake::{self, WakeCause};
use kyubi_matrix::log_events;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_platform::{WakeSink, WakeWatch};
use kyubi_ui::Stage;
use tokio::sync::mpsc;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod system_bus;

/// The platform's registrations, kept until the app quits.
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
struct WakeWatchGlobal {
    _watch: WakeWatch,
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
impl Global for WakeWatchGlobal {}

/// Registers for the platform's wake reports and passes each to every
/// account `stage` runs, those of a profile behind the one shown too. When the platform refuses, the accounts keep
/// their own delays, and the refusal is logged.
pub(crate) fn watch(stage: &Entity<Stage>, cx: &mut App) {
    let (reports, mut received) = mpsc::unbounded_channel::<WakeCause>();
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let _asking = gpui_tokio::Tokio::handle(cx).spawn(async move {
        // Without a system bus nothing is reported.
        let watch = system_bus::watch(reports).await.unwrap_or_default();
        log(watch.resume, watch.network);
    });
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    if !register(reports, cx) {
        return;
    }
    let stage = stage.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(cause) = received.recv().await {
            let Ok(handles) = stage.read_with(cx, Stage::account_handles) else {
                break;
            };
            let _woken = wake::wake_all(handles.iter().map(AsRef::as_ref), cause);
        }
    })
    .detach();
}

/// Logs what the system reports here.
fn log(resume: bool, network: bool) {
    tracing::debug!(name: log_events::ACCOUNTS_WAKE_WATCH, resume = resume, network = network);
}

/// Registers with the platform, and says whether it took the registrations.
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn register(reports: mpsc::UnboundedSender<WakeCause>, cx: &mut App) -> bool {
    let sink: WakeSink = Box::new(move |cause| {
        // The app may be quitting.
        let _closed = reports.send(cause);
    });
    match kyubi_platform::watch_wakes(sink) {
        Ok(watch) => {
            log(watch.reports_resume(), watch.reports_network());
            cx.set_global(WakeWatchGlobal { _watch: watch });
            true
        }
        Err(e) => {
            tracing::warn!(
                name: log_events::ACCOUNTS_WAKE_WATCH_FAILED,
                os_error = e.raw_os_error().map_or(-1, i64::from)
            );
            false
        }
    }
}
