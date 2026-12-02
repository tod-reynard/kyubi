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
//! reads a proxy from the environment or the OS, no `Referer`, and a
//! redirect policy that asks the core on every hop (EG-16 to EG-20).
//!
//! A Tor permit is carried out through the SOCKS server and slot
//! credentials the caller passes in [`ClientInputs::tor`]: exactly one
//! `Proxy::all(socks5h://user:pass@host:port)`, with the credentials of the
//! slot the permit names (D6, D20). They say where the server is, never
//! which route to take; a Tor permit without them is refused.
//!
//! Whether the client may leave certificate checks to the operating
//! system, which fetches revocation data outside any proxy, is a second
//! answer of the core's. Without a permit for that fetch
//! ([`ClientInputs::os_revocation`]) the client verifies against the
//! bundled Mozilla roots of `webpki-root-certs` with rustls's own verifier,
//! which fetches nothing (inventory row 8,
//! [Q76](../../docs/open-questions.md#settled-by-a-test-or-prototype)).
//!
//! The user-proxy route is still refused with [`ClientError::RouteNotWired`]:
//! a refusal, never a fallback to a direct client (D6).

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]
#![expect(
    clippy::disallowed_types,
    reason = "kyubi-net is the one crate that builds and names reqwest::Client (architecture boundary 3)"
)]

mod gate;
#[cfg(feature = "leak-harness")]
pub mod leak_harness;
pub mod log_events;
mod redirect;
mod socks;
pub mod tor;

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};

use kyubi_core::egress::{AddressFamily, Destination, EgressPermit, OsFetch, Route, Slot};
use kyubi_core::network::{EnvFindings, Environment};

pub use gate::{ConnectGate, GateClosed};
pub use redirect::HopRefused;
pub use socks::{RandomError, SocksCredentials, SocksEndpoint, SocksSlots, TorAccess};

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
    verifier: Verifier,
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClient").finish_non_exhaustive()
    }
}

/// Which certificate verifier a client uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verifier {
    /// The operating system's, through `rustls-platform-verifier`, which
    /// may fetch revocation data itself. Only with the core's permit for
    /// that fetch.
    Platform,
    /// rustls's `WebPKI` verifier over the bundled Mozilla roots: no fetch.
    BundledRoots,
}

impl HttpClient {
    /// The route the client was built for, from its permit.
    pub fn route(&self) -> Route {
        self.route
    }

    /// The certificate verifier the client was built with.
    pub fn verifier(&self) -> Verifier {
        self.verifier
    }

    /// The reqwest client, for `matrix_sdk::ClientBuilder::http_client`.
    /// Consuming `self` keeps one permit to one client.
    pub fn into_reqwest(self) -> reqwest::Client {
        self.inner
    }
}

/// What [`make_http_client`] needs besides the permit. Neither field
/// chooses a route.
#[derive(Debug, Default)]
pub struct ClientInputs<'a> {
    /// For a Tor permit: the SOCKS server and the account's slot
    /// credentials. Ignored for any other route.
    pub tor: Option<TorAccess<'a>>,
    /// The core's permit for the operating system's revocation and issuer
    /// fetches (`Destination::OperatingSystem(OsFetch::Revocation)`) under
    /// the same policy, if it gave one. With it the client uses the
    /// platform verifier; without it, the bundled roots.
    pub os_revocation: Option<EgressPermit>,
    /// For a Tor permit: the account's connect gate from the supervisor
    /// (fail-closed rule 7). A `tor` account's client always has one;
    /// `kyubi_matrix::account::build_client` refuses to build one without
    /// it. `tor-external` has no supervisor, so no gate.
    pub gate: Option<ConnectGate>,
}

/// Why no client was built.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The permit's route is one this build cannot carry out yet. Nothing
    /// is built, and nothing falls back to another route (D6).
    #[error("the {0} route is not wired yet; no client was built")]
    RouteNotWired(&'static str),
    /// A Tor permit came without the SOCKS server and credentials that
    /// carry it out. Nothing is built (D6).
    #[error("a Tor route needs its SOCKS endpoint and slot credentials")]
    NoSocksEndpoint,
    /// The revocation permit is not one for the operating system's
    /// revocation fetches under the client's policy.
    #[error("the revocation permit does not match the client's permit")]
    MismatchedPermit,
    /// reqwest refused the configuration.
    #[error("the HTTP client could not be built")]
    Build(#[source] reqwest::Error),
}

/// Builds the HTTP client for one permit. The route comes from
/// `permit.facts().route` alone:
///
/// - `Direct`: exactly one `.no_proxy()`, so neither the environment nor
///   the OS supplies a proxy (D20);
/// - `Tor(Account)` and `Tor(Throwaway)`: exactly one
///   `Proxy::all(socks5h://..)` to [`ClientInputs::tor`]'s endpoint, with
///   the credentials of that slot; `Tor(PerDestination)` is not wired;
/// - `UserProxy`: [`ClientError::RouteNotWired`].
///
/// The address family comes from `permit.facts().family` alone: an
/// `Ipv4` permit, which the core issues only for `direct` with
/// `network.direct.ipv4_only` on (EG-15, D43), binds every connection to
/// the IPv4 wildcard, so the client connects over IPv4 or not at all.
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
/// [`ClientError::NoSocksEndpoint`] for a Tor permit without
/// [`ClientInputs::tor`]; [`ClientError::MismatchedPermit`] for a
/// revocation permit of another kind or policy; [`ClientError::Build`] if
/// reqwest refuses the configuration.
#[expect(
    clippy::disallowed_methods,
    reason = "the one sanctioned reqwest::Client constructor (architecture boundary 3)"
)]
pub fn make_http_client(
    permit: EgressPermit,
    inputs: ClientInputs<'_>,
) -> Result<HttpClient, ClientError> {
    let facts = permit.facts();
    let route = facts.route;
    // Every hop asks the core (EG-16 to EG-20); the permit moves into the
    // policy, which judges each hop against the route read above.
    let redirect = redirect::policy(permit);
    let verifier = match &inputs.os_revocation {
        Some(revocation) => {
            let r = revocation.facts();
            if r.dest != Destination::OperatingSystem(OsFetch::Revocation)
                || r.policy != facts.policy
            {
                return Err(ClientError::MismatchedPermit);
            }
            Verifier::Platform
        }
        None => Verifier::BundledRoots,
    };
    let builder = reqwest::Client::builder()
        .user_agent(SDK_DEFAULT_USER_AGENT)
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .referer(false)
        .redirect(redirect);
    let builder = match route {
        Route::Direct => builder.no_proxy(),
        Route::UserProxy => return Err(ClientError::RouteNotWired("user proxy")),
        Route::Tor(slot) => {
            let access = inputs.tor.ok_or(ClientError::NoSocksEndpoint)?;
            let credentials = match slot {
                Slot::Account => &access.slots.account,
                Slot::Throwaway => &access.slots.throwaway,
                Slot::PerDestination => return Err(ClientError::RouteNotWired("isolated slot")),
            };
            let url = socks::socks5h_url(access.endpoint, credentials);
            let proxy = reqwest::Proxy::all(url.as_str()).map_err(ClientError::Build)?;
            let builder = builder.proxy(proxy);
            let builder = match inputs.gate {
                Some(gate) => builder.connector_layer(gate::GateLayer(gate)),
                None => builder,
            };
            #[cfg(feature = "leak-harness")]
            let builder = builder.dns_resolver(std::sync::Arc::new(leak_harness::Tripwire));
            builder
        }
    };
    let builder = match verifier {
        Verifier::Platform => builder,
        Verifier::BundledRoots => builder.tls_certs_only(bundled_roots()?),
    };
    // EG-15, D43: an IPv4 permit binds every socket to the IPv4 wildcard.
    // With only an IPv4 local address, hyper-util 0.1.21 keeps only IPv4
    // destinations (`SocketAddrs::split_by_preference` in
    // `client/legacy/connect/dns.rs`), so an IPv6-only host fails instead of
    // leaving over IPv6.
    let builder = match facts.family {
        AddressFamily::Ipv4 => builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
        AddressFamily::Any => builder,
    };
    let inner = builder.build().map_err(ClientError::Build)?;
    Ok(HttpClient {
        inner,
        route,
        verifier,
    })
}

/// The Mozilla root store `webpki-root-certs` bundles, as reqwest
/// certificates.
fn bundled_roots() -> Result<Vec<reqwest::Certificate>, ClientError> {
    webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|der| reqwest::Certificate::from_der(der).map_err(ClientError::Build))
        .collect()
}
