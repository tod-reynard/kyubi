// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one HTTP client constructor, which carries out `kyubi-core`'s egress
//! decisions (D16, D20;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-one-http-client-constructor)).
//!
//! [`make_http_client`] takes the core's [`EgressPermit`] by value and reads
//! the route from [`EgressPermit::facts`], never from another argument, so no
//! client exists that the core did not allow. Its recipe mirrors the client
//! matrix-sdk 0.20.0 builds for itself (`HttpSettings::make_client` in
//! `src/http_client/native.rs`): the same User-Agent, TLS 1.2 at least and
//! reqwest's defaults otherwise, so a homeserver sees a plain
//! matrix-rust-sdk client (D23). Kyubi adds what D20 and the privacy design
//! require: exactly one `.no_proxy()` for a direct route, so reqwest never
//! reads a proxy from the environment or the OS, and no `Referer`.
//!
//! The Tor and user-proxy routes are refused with
//! [`ClientError::RouteNotWired`] until the SOCKS endpoint and the user's
//! proxy URL reach this crate (milestone M4): a refusal, never a fallback to
//! a direct client (D6).

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]
#![expect(
    clippy::disallowed_types,
    reason = "kyubi-net is the one crate that builds and names reqwest::Client (architecture boundary 3)"
)]

use std::fmt;

use kyubi_core::egress::{EgressPermit, Route};
use kyubi_core::network::{EnvFindings, Environment};

// Linked for the Tor supervisor and its credentials (M4).
use secrecy as _;
use tokio as _;
use tracing as _;
use zeroize as _;

/// The User-Agent matrix-sdk 0.20.0 sends when it builds its own HTTP
/// client: the literal in `HttpSettings::make_client`
/// (`src/http_client/native.rs`). `ClientBuilder::http_client(..)` bypasses
/// the SDK's default and reqwest sends none of its own, so kyubi sets it
/// here (D23). A test in `kyubi-e2e` compares it with the literal in the
/// matrix-sdk source that `cargo metadata` resolves, and with what a plain
/// matrix-sdk client actually sends.
pub const SDK_DEFAULT_USER_AGENT: &str = "matrix-rust-sdk";

/// Looks for the Tails and Whonix markers
/// ([privacy-and-security.md](../../docs/privacy-and-security.md#tails-and-whonix))
/// and asks the core which system this is (NP-6). Whether `TOR_SOCKS_HOST`
/// or `TOR_SOCKS_PORT` is set is reported, never used to classify; their
/// values may only prefill onboarding (D20).
pub fn detect_environment() -> Environment {
    kyubi_core::network::classify_environment(environment_findings())
}

/// The Tails and Whonix markers as found, before the core classifies them:
/// what the settings store's derived policy values read (SR-15).
pub fn environment_findings() -> EnvFindings {
    let exists = |path: &str| std::path::Path::new(path).exists();
    EnvFindings {
        whonix_workstation_file: exists("/usr/share/anon-ws-base-files/workstation"),
        whonix_marker_file: exists("/usr/share/whonix/marker"),
        tails_version_file: exists("/etc/amnesia/version"),
        tor_socks_vars: std::env::var_os("TOR_SOCKS_HOST").is_some()
            || std::env::var_os("TOR_SOCKS_PORT").is_some(),
    }
}

/// An HTTP client built by [`make_http_client`], for one route the core
/// allowed. Only this crate constructs one, so `kyubi_matrix::account`'s
/// `build_client`, which takes it, cannot be handed a client built
/// anywhere else.
pub struct HttpClient {
    inner: reqwest::Client,
    route: Route,
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClient").finish_non_exhaustive()
    }
}

impl HttpClient {
    /// The route the client was built for, from its permit.
    pub fn route(&self) -> Route {
        self.route
    }

    /// The reqwest client, for `matrix_sdk::ClientBuilder::http_client`.
    /// Consuming `self` keeps one permit to one client.
    pub fn into_reqwest(self) -> reqwest::Client {
        self.inner
    }
}

/// Why no client was built.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The permit's route is one this build cannot carry out yet. Nothing
    /// is built, and nothing falls back to another route (D6).
    #[error("the {0} route is not wired yet; no client was built")]
    RouteNotWired(&'static str),
    /// reqwest refused the configuration.
    #[error("the HTTP client could not be built")]
    Build(#[source] reqwest::Error),
}

/// Builds the HTTP client for one permit. The route comes from
/// `permit.facts().route` alone:
///
/// - `Direct`: exactly one `.no_proxy()`, so neither the environment nor
///   the OS supplies a proxy (D20);
/// - `UserProxy` and `Tor(_)`: [`ClientError::RouteNotWired`] until M4.
///
/// Every client sends [`SDK_DEFAULT_USER_AGENT`], requires TLS 1.2 or later
/// (as matrix-sdk's own client does), sends no `Referer`, and uses rustls,
/// the only TLS backend the workspace enables. No client-wide timeout is
/// set: matrix-sdk applies each request's `RequestConfig::timeout` to a
/// custom client itself (Q41).
///
/// # Errors
///
/// [`ClientError::RouteNotWired`] for a route not wired yet;
/// [`ClientError::Build`] if reqwest refuses the configuration.
#[expect(
    clippy::disallowed_methods,
    reason = "the one sanctioned reqwest::Client constructor (architecture boundary 3)"
)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "the permit is consumed on purpose: one permit, one client (EG-13)"
)]
pub fn make_http_client(permit: EgressPermit) -> Result<HttpClient, ClientError> {
    let route = permit.facts().route;
    let builder = reqwest::Client::builder()
        .user_agent(SDK_DEFAULT_USER_AGENT)
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .referer(false);
    let builder = match route {
        Route::Direct => builder.no_proxy(),
        Route::UserProxy => return Err(ClientError::RouteNotWired("user proxy")),
        Route::Tor(_) => return Err(ClientError::RouteNotWired("Tor")),
    };
    let inner = builder.build().map_err(ClientError::Build)?;
    Ok(HttpClient { inner, route })
}
