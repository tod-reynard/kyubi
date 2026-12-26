// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The system's own lock and its sleep, handed to the stage, which asks the
//! core whether kyubi locks too
//! ([D636](../../../docs/architecture.md#decision-records)).
//!
//! Windows and macOS report both through `kyubi_platform::watch_session`. On
//! Linux and FreeBSD logind is asked over the system bus: a screen locker
//! sets the session's `LockedHint`, or runs because of the session's `Lock`
//! signal, and `PrepareForSleep` comes before sleep, which waits while a
//! "delay" inhibitor is held (five seconds by default). Where there is no
//! logind, neither is reported.
//! (<https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html>,
//! read 2026-12-23)

use gpui::{AnyWindowHandle, App, AsyncApp, Entity};
use kyubi_core::lock::LockCause;
use kyubi_matrix::log_events;
use kyubi_platform::{SessionEvent, SessionWatch};
use kyubi_ui::Stage;
use tokio::sync::mpsc;

/// Hands every report to `stage`, for as long as the app runs. Only for a
/// start that can lock at all.
pub(crate) fn watch(window: AnyWindowHandle, stage: &Entity<Stage>, cx: &mut App) {
    if !cx.has_global::<kyubi_ui::at_rest::KeysGlobal>() {
        return;
    }
    let (reports, mut received) = mpsc::unbounded_channel::<SessionEvent>();
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let _asking = gpui_tokio::Tokio::handle(cx).spawn(async move {
            log(logind::watch(reports).await.unwrap_or_default());
        });
    }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    log(kyubi_platform::watch_session(Box::new(move |event| {
        // The app may be quitting.
        let _closed = reports.send(event);
    }))
    .unwrap_or_default());
    let stage = stage.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(event) = received.recv().await {
            let cause = match &event {
                SessionEvent::ScreenLocked => LockCause::ScreenLocked,
                SessionEvent::Sleeping(_) => LockCause::Sleeping,
            };
            let locks = window.update(cx, |_, window, cx| {
                stage.update(cx, |stage, cx| stage.lock_for(cause, window, cx))
            });
            if matches!(locks, Ok(Ok(true))) {
                // Sleep waits until this process has ended, which is what
                // takes the keys out of memory. The system closes the hold.
                let _held: &'static mut SessionEvent = Box::leak(Box::new(event));
            }
        }
    })
    .detach();
}

/// Logs what the system reports here.
fn log(watch: SessionWatch) {
    tracing::info!(
        name: log_events::SESSION_WATCH,
        lock = watch.lock,
        sleep = watch.sleep
    );
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod logind {
    use futures_util::StreamExt as _;
    use kyubi_platform::{SessionEvent, SessionWatch, SleepHold};
    use tokio::sync::mpsc::UnboundedSender;
    use zbus::zvariant::{OwnedFd, OwnedObjectPath};
    use zbus::{Connection, Proxy};

    const SERVICE: &str = "org.freedesktop.login1";
    const MANAGER: &str = "org.freedesktop.login1.Manager";
    const SESSION: &str = "org.freedesktop.login1.Session";

    /// Starts both reports and answers which of them come. Each ends when the
    /// app has quit or logind has gone.
    pub(super) async fn watch(
        reports: UnboundedSender<SessionEvent>,
    ) -> zbus::Result<SessionWatch> {
        let bus = Connection::system().await?;
        let manager = Proxy::new(&bus, SERVICE, "/org/freedesktop/login1", MANAGER).await?;
        let sleep = watch_sleep(manager.clone(), reports.clone()).await.is_ok();
        let lock = watch_lock(&bus, &manager, reports).await.is_ok();
        Ok(SessionWatch { lock, sleep })
    }

    /// Has sleep wait until what this answers is dropped.
    async fn inhibit(manager: &Proxy<'_>) -> zbus::Result<OwnedFd> {
        let how = ("sleep", "Kyubi", "Locking", "delay");
        manager.call("Inhibit", &how).await
    }

    async fn watch_sleep(
        manager: Proxy<'static>,
        reports: UnboundedSender<SessionEvent>,
    ) -> zbus::Result<()> {
        let mut signals = manager.receive_signal("PrepareForSleep").await?;
        // Without one, sleep is reported and does not wait.
        let mut hold = inhibit(&manager).await.ok();
        let _until_the_end = tokio::spawn(async move {
            while let Some(signal) = signals.next().await {
                let Ok(begins) = signal.body().deserialize::<bool>() else {
                    continue;
                };
                if begins {
                    let held = hold.take().map_or(SleepHold::none(), SleepHold::new);
                    if reports.send(SessionEvent::Sleeping(held)).is_err() {
                        break;
                    }
                } else {
                    hold = inhibit(&manager).await.ok();
                }
            }
        });
        Ok(())
    }

    async fn watch_lock(
        bus: &Connection,
        manager: &Proxy<'_>,
        reports: UnboundedSender<SessionEvent>,
    ) -> zbus::Result<()> {
        // The caller's session, or for one started outside of it, as a
        // desktop's services are, the session on the user's display.
        let path: OwnedObjectPath = manager.call("GetSession", &("auto",)).await?;
        let session = Proxy::new(bus, SERVICE, path, SESSION).await?;
        let mut asked = session.receive_signal("Lock").await?;
        let mut hints = session.receive_property_changed::<bool>("LockedHint").await;
        let _until_the_end = tokio::spawn(async move {
            // The first is the property as it is, not a change.
            let mut was = true;
            loop {
                let locked = tokio::select! {
                    signal = asked.next() => match signal {
                        Some(_) => true,
                        None => break,
                    },
                    hint = hints.next() => match hint {
                        Some(hint) => {
                            let now = hint.get().await.unwrap_or(false);
                            let begins = now && !was;
                            was = now;
                            begins
                        }
                        None => break,
                    },
                };
                if locked && reports.send(SessionEvent::ScreenLocked).is_err() {
                    break;
                }
            }
        });
        Ok(())
    }
}
