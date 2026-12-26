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
//! The registrations live as long as the app, in a global.

use gpui::{App, AsyncApp, Entity, Global};
use kyubi_matrix::account::wake::{self, WakeCause};
use kyubi_matrix::log_events;
use kyubi_platform::{WakeSink, WakeWatch};
use kyubi_ui::Stage;
use tokio::sync::mpsc;

/// The platform's registrations, kept until the app quits.
struct WakeWatchGlobal {
    _watch: WakeWatch,
}

impl Global for WakeWatchGlobal {}

/// Registers for the platform's wake reports and passes each to every
/// account `stage` runs, those of a profile behind the one shown too. When the platform refuses, the accounts keep
/// their own delays, and the refusal is logged.
pub(crate) fn watch(stage: &Entity<Stage>, cx: &mut App) {
    let (reports, mut received) = mpsc::unbounded_channel::<WakeCause>();
    let sink: WakeSink = Box::new(move |cause| {
        // The app may be quitting.
        let _closed = reports.send(cause);
    });
    match kyubi_platform::watch_wakes(sink) {
        Ok(watch) => {
            tracing::debug!(
                name: log_events::ACCOUNTS_WAKE_WATCH,
                resume = watch.reports_resume(),
                network = watch.reports_network()
            );
            cx.set_global(WakeWatchGlobal { _watch: watch });
        }
        Err(e) => {
            tracing::warn!(
                name: log_events::ACCOUNTS_WAKE_WATCH_FAILED,
                os_error = e.raw_os_error().map_or(-1, i64::from)
            );
            return;
        }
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
