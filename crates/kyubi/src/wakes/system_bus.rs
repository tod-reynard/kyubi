// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Linux and FreeBSD say of a resume and of the network, over the
//! system bus ([D795](../../../../docs/architecture.md#decision-records)).
//!
//! logind sends `PrepareForSleep` with `false` once the system has resumed
//! (<https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html>).
//! `NetworkManager` says in `State` how far the network reaches and in
//! `PrimaryConnection` which connection has the default route
//! (<https://networkmanager.dev/docs/api/latest/nm-dbus-types.html>, both read
//! 2026-12-23). Which change is a wake is the core's (SY-11). Neither is asked
//! for a route, a proxy or a resolver, and nothing they say is logged (D20).
//! Where one of them does not run, its part is not reported.

use futures_util::StreamExt as _;
use kyubi_core::sync_restart::{NetworkReport, Reach, after_network};
use kyubi_matrix::account::wake::WakeCause;
use tokio::sync::mpsc::UnboundedSender;
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, Proxy};

/// Which reports come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reports {
    pub resume: bool,
    pub network: bool,
}

/// Starts both reports on the system bus. Each ends when the app has quit or
/// the bus has gone.
pub(super) async fn watch(reports: UnboundedSender<WakeCause>) -> zbus::Result<Reports> {
    // A connection of its own: a shared one belongs to the runtime that
    // opened it (B814).
    Ok(watch_on(&Connection::system().await?, &reports).await)
}

async fn watch_on(bus: &Connection, reports: &UnboundedSender<WakeCause>) -> Reports {
    Reports {
        resume: watch_resume(bus, reports.clone()).await.is_ok(),
        network: watch_network(bus, reports.clone()).await.is_ok(),
    }
}

async fn watch_resume(bus: &Connection, reports: UnboundedSender<WakeCause>) -> zbus::Result<()> {
    let manager = Proxy::new(
        bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    // Fails where there is no logind, which a subscription alone does not.
    let _preparing: bool = manager.get_property("PreparingForSleep").await?;
    let mut signals = manager.receive_signal("PrepareForSleep").await?;
    let _until_the_end = tokio::spawn(async move {
        while let Some(signal) = signals.next().await {
            let resumed = matches!(signal.body().deserialize::<bool>(), Ok(false));
            if resumed && reports.send(WakeCause::Resumed).is_err() {
                break;
            }
        }
    });
    Ok(())
}

async fn watch_network(bus: &Connection, reports: UnboundedSender<WakeCause>) -> zbus::Result<()> {
    let manager = Proxy::new(
        bus,
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
    )
    .await?;
    let state = NetworkReport::State(manager.get_property("State").await?);
    let (mut reach, _at_the_start) = after_network(Reach::Nowhere, state);
    let mut over: OwnedObjectPath = manager.get_property("PrimaryConnection").await?;
    let mut states = manager.receive_property_changed::<u32>("State").await;
    let mut connections = manager
        .receive_property_changed::<OwnedObjectPath>("PrimaryConnection")
        .await;
    let _until_the_end = tokio::spawn(async move {
        loop {
            let report = tokio::select! {
                state = states.next() => match state {
                    Some(state) => state.get().await.map(NetworkReport::State),
                    None => break,
                },
                connection = connections.next() => match connection {
                    Some(connection) => connection.get().await.map(|connection| {
                        // "/" is none.
                        let another = connection.as_str() != "/" && connection != over;
                        if another {
                            over = connection;
                        }
                        NetworkReport::Connection { another }
                    }),
                    None => break,
                },
            };
            // Without a value `NetworkManager` has ended, and the network may
            // be as it was.
            let Ok(report) = report else { continue };
            let (now, wakes) = after_network(reach, report);
            reach = now;
            if wakes && reports.send(WakeCause::NetworkChanged).is_err() {
                break;
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests;
