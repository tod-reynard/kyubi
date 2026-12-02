// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connect gate: fail-closed rule 7
//! ([privacy-and-security.md](../../docs/privacy-and-security.md#fail-closed-rules)).
//!
//! A `tor` client gets a reqwest `connector_layer` that refuses every new
//! connection while its account's gate is closed. reqwest 0.13.5 wraps its
//! inner connector, which holds the proxy loop, in the user's layers
//! (`ConnectorBuilder::build` in `src/connect.rs`), so a closed gate stops
//! proxied and direct connections alike. The layer only reads the state the
//! supervisor set from `kyubi-core`'s answer: async control flow, EX-4. A
//! closed gate refuses at once rather than waiting, so nothing queues up to
//! leave the moment Tor returns.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::sync::watch;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// One account's gate, as its clients read it. Only the supervisor opens
/// and closes it.
#[derive(Clone, Debug)]
pub struct ConnectGate {
    open: watch::Receiver<bool>,
}

impl ConnectGate {
    pub(crate) fn new(open: watch::Receiver<bool>) -> Self {
        Self { open }
    }

    /// A gate that never opens, for clients whose supervisor is gone.
    #[must_use]
    pub fn closed() -> Self {
        Self {
            open: watch::channel(false).1,
        }
    }

    /// Whether connections may be made now.
    #[must_use]
    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    /// Waits until the gate is open. Errors when the supervisor is gone.
    pub(crate) async fn opened(&mut self) -> Result<(), watch::error::RecvError> {
        self.open.wait_for(|open| *open).await.map(|_open| ())
    }
}

/// The connection was refused because the account's gate is closed.
#[derive(Debug, thiserror::Error)]
#[error("the account's Tor connect gate is closed")]
pub struct GateClosed;

/// The `connector_layer` for one gate.
#[derive(Clone, Debug)]
pub(crate) struct GateLayer(pub(crate) ConnectGate);

impl<S> tower_layer::Layer<S> for GateLayer {
    type Service = Gated<S>;

    fn layer(&self, inner: S) -> Gated<S> {
        Gated {
            inner,
            gate: self.0.clone(),
        }
    }
}

/// The inner connector behind a gate.
#[derive(Clone, Debug)]
pub(crate) struct Gated<S> {
    inner: S,
    gate: ConnectGate,
}

impl<S, R> tower_service::Service<R> for Gated<S>
where
    S: tower_service::Service<R, Error = BoxError>,
    S::Response: Send + 'static,
    S::Future: Send + 'static,
{
    type Response = S::Response;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<S::Response, BoxError>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: R) -> Self::Future {
        if self.gate.is_open() {
            Box::pin(self.inner.call(req))
        } else {
            Box::pin(std::future::ready(Err(Box::new(GateClosed) as BoxError)))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kyubi_core::egress::{Destination, EgressSettings, NetworkPolicy, Stage, Transport};
    use tokio::io::AsyncReadExt as _;
    use tokio::net::TcpListener;

    use super::*;
    use crate::{ClientInputs, SocksEndpoint, SocksSlots, TorAccess, make_http_client};

    /// A `tor` client whose gate is closed opens no connection at all, not
    /// even to its SOCKS server; once the gate opens, it reaches the server
    /// (fail-closed rule 7).
    #[tokio::test]
    async fn a_closed_gate_opens_no_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let endpoint = SocksEndpoint::helper(listener.local_addr().expect("addr").port());
        let slots = SocksSlots::random().expect("randomness");
        let (open, gate) = watch::channel(false);
        let permit = kyubi_core::egress::route(
            NetworkPolicy::Tor,
            Destination::Homeserver,
            Transport::Tcp,
            Stage::Account,
            false,
            EgressSettings {
                third_party_on: false,
                require_tor: false,
                ipv4_only: false,
            },
        )
        .expect("allowed");
        let client = make_http_client(
            permit,
            ClientInputs {
                tor: Some(TorAccess {
                    endpoint: &endpoint,
                    slots: &slots,
                }),
                os_revocation: None,
                gate: Some(ConnectGate::new(gate)),
            },
        )
        .expect("a tor client builds")
        .into_reqwest();

        let refused = client.get("http://hs.test/").send().await;
        let err = refused.expect_err("the gate is closed");
        let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&err);
        let mut gate_seen = false;
        while let Some(e) = source {
            gate_seen |= e.is::<GateClosed>();
            source = e.source();
        }
        assert!(gate_seen, "the request failed at the gate");
        let accepted = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
        assert!(accepted.is_err(), "nothing reached the SOCKS server");

        open.send_replace(true);
        let request = tokio::spawn(async move { client.get("http://hs.test/").send().await });
        let (mut conn, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("the open gate lets the client reach its SOCKS server")
            .expect("accept");
        let mut greeting = [0u8; 3];
        conn.read_exact(&mut greeting).await.expect("greeting");
        assert_eq!(greeting, [5, 1, 2]);
        drop(conn);
        let _failed = request.await;
    }
}
