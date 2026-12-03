// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Feature-module background services, as the account actor runs them
//! ([features-and-mscs.md, Background services](../../../docs/features-and-mscs.md#background-services)).
//!
//! The actor knows nothing about modules. `kyubi-ui` sends it
//! [`super::actor::Command::StartServices`] with the module's name and plain
//! functions when the module's account-level resolution becomes active, and
//! [`super::actor::Command::StopServices`] when it becomes inactive. Each
//! function gets a [`ServiceCtx`]: the account's client, a stop signal and a
//! way to report a status to the UI. The actor runs the futures on tokio and
//! cancels them on stop, and when the account stops.

use std::future::Future;
use std::pin::Pin;

use matrix_sdk::Client;
use tokio::sync::{mpsc, watch};

use super::actor::AccountEvent;

/// A service's future: it runs until it returns or the actor cancels it.
pub type ServiceFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// A service's entry point.
pub type ServiceFn = fn(ServiceCtx) -> ServiceFuture;

/// What a running service is given. It acts for one account only, and
/// never coordinates with the same service on another account (D11).
pub struct ServiceCtx {
    client: Client,
    stop: watch::Receiver<bool>,
    events: mpsc::UnboundedSender<AccountEvent>,
    module: &'static str,
    service: &'static str,
}

impl ServiceCtx {
    pub(crate) fn new(
        client: Client,
        stop: watch::Receiver<bool>,
        events: mpsc::UnboundedSender<AccountEvent>,
        module: &'static str,
        service: &'static str,
    ) -> Self {
        Self {
            client,
            stop,
            events,
            module,
            service,
        }
    }

    /// The account's client. A service makes its requests through it, so
    /// they take the account's route (D16, D20).
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Whether the service has been asked to stop.
    pub fn stopping(&self) -> bool {
        *self.stop.borrow()
    }

    /// Resolves once the service is asked to stop. A service that awaits
    /// other work selects on it; the actor also aborts the task after
    /// asking, so a service that never looks still ends.
    pub async fn stopped(&mut self) {
        let _changed = self.stop.wait_for(|stop| *stop).await;
    }

    /// Reports a status to the UI as [`AccountEvent::ServiceStatus`]. The
    /// status is a written-out word, never data: it may be shown and
    /// logged.
    pub fn report(&self, status: &'static str) {
        let _sent = self.events.send(AccountEvent::ServiceStatus {
            module: self.module,
            service: self.service,
            status,
        });
    }
}

impl std::fmt::Debug for ServiceCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceCtx")
            .field("module", &self.module)
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

/// One service of a module, as the UI hands it to the actor.
#[derive(Clone, Copy, Debug)]
pub struct ServiceStart {
    /// The service's name, unique within its module.
    pub name: &'static str,
    /// Its entry point.
    pub run: ServiceFn,
}
