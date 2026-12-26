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
//! for a route, a proxy or a resolver, and nothing they say is logged (D20):
//! each value is asked for by its name, never all of them. `NetworkManager`
//! sends its other values when they change, and those are not read.
//! Where one of them does not run, its part is not reported.

use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::sync_restart::{NetworkReport, Reach, after_network};
use kyubi_matrix::account::wake::WakeCause;
use tokio::sync::mpsc::UnboundedSender;
use zbus::fdo::PropertiesProxy;
use zbus::names::InterfaceName;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::{Connection, connection, proxy};

/// How long a service may take to answer at the start.
const ANSWER: Duration = Duration::from_secs(10);

const LOGIND: &str = "org.freedesktop.login1.Manager";
const NETWORK: &str = "org.freedesktop.NetworkManager";

/// Which reports come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reports {
    pub resume: bool,
    pub network: bool,
}

/// Starts both reports on the system bus. They end when the app has quit or
/// the bus has gone.
pub(super) async fn watch(reports: UnboundedSender<WakeCause>) -> zbus::Result<Reports> {
    // A connection of its own: a shared one belongs to the runtime that
    // opened it (B814).
    let bus = connection::Builder::system()?
        .method_timeout(ANSWER)
        .build()
        .await?;
    Ok(watch_on(&bus, &reports).await)
}

async fn watch_on(bus: &Connection, reports: &UnboundedSender<WakeCause>) -> Reports {
    let (resume, network) = tokio::join!(
        watch_resume(bus, reports.clone()),
        watch_network(bus, reports.clone())
    );
    let started = Reports {
        resume: resume.is_ok(),
        network: network.is_ok(),
    };
    let reports = reports.clone();
    let _until_the_end = tokio::spawn(async move {
        let resume = async {
            if let Ok(resume) = resume {
                resume.await;
            }
        };
        let network = async {
            if let Ok(network) = network {
                network.await;
            }
        };
        let _ended = tokio::join!(resume, network);
        if started != Reports::default() && !reports.is_closed() {
            // The bus has gone while the app runs.
            super::log(false, false);
        }
    });
    started
}

/// The values of `interface` at `path` of `service`, asked for one by one.
async fn values<'a>(
    bus: &Connection,
    service: &'a str,
    path: &'a str,
) -> zbus::Result<PropertiesProxy<'a>> {
    PropertiesProxy::builder(bus)
        .destination(service)?
        .path(path)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn watch_resume(
    bus: &Connection,
    reports: UnboundedSender<WakeCause>,
) -> zbus::Result<impl Future<Output = ()> + use<>> {
    let (service, path) = ("org.freedesktop.login1", "/org/freedesktop/login1");
    let manager: zbus::Proxy<'_> = proxy::Builder::new(bus)
        .destination(service)?
        .path(path)?
        .interface(LOGIND)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut signals = manager.receive_signal("PrepareForSleep").await?;
    // Fails where there is no logind, which a subscription alone does not.
    let _preparing = values(bus, service, path)
        .await?
        .get(InterfaceName::from_static_str(LOGIND)?, "PreparingForSleep")
        .await?;
    Ok(async move {
        while let Some(signal) = signals.next().await {
            let resumed = matches!(signal.body().deserialize::<bool>(), Ok(false));
            if resumed && reports.send(WakeCause::Resumed).is_err() {
                break;
            }
        }
    })
}

async fn watch_network(
    bus: &Connection,
    reports: UnboundedSender<WakeCause>,
) -> zbus::Result<impl Future<Output = ()> + use<>> {
    let interface = InterfaceName::from_static_str(NETWORK)?;
    let manager = values(bus, NETWORK, "/org/freedesktop/NetworkManager").await?;
    // First the changes, then the values, so that no change is missed.
    let mut changes = manager.receive_properties_changed().await?;
    let state = manager.get(interface.clone(), "State").await?;
    let state = NetworkReport::State(u32::try_from(state)?);
    let (mut reach, _at_the_start) = after_network(Reach::Nowhere, state);
    let over = manager.get(interface, "PrimaryConnection").await?;
    let mut over = OwnedObjectPath::try_from(over)?;
    Ok(async move {
        while let Some(change) = changes.next().await {
            let Ok(change) = change.args() else { continue };
            if change.interface_name() != NETWORK {
                continue;
            }
            let values = change.changed_properties();
            let connection = match values.get("PrimaryConnection") {
                Some(Value::ObjectPath(connection)) => {
                    // "/" is none.
                    let another = connection.as_str() != "/" && *connection != *over;
                    if another {
                        over = connection.clone().into();
                    }
                    Some(NetworkReport::Connection { another })
                }
                _ => None,
            };
            let state = match values.get("State") {
                Some(Value::U32(state)) => Some(NetworkReport::State(*state)),
                _ => None,
            };
            let mut wakes = false;
            for report in [state, connection].into_iter().flatten() {
                let (now, wake) = after_network(reach, report);
                reach = now;
                wakes |= wake;
            }
            if wakes && reports.send(WakeCause::NetworkChanged).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests;
