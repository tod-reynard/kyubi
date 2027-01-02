// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one HTTP client constructor, which carries out `kyubi-core`'s egress
//! decisions (D16, D20;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-one-http-client-constructor)).
//!
//! [`make_http_client`] takes the core's [`EgressPermit`] by value and reads
//! the route from [`EgressPermit::facts`], never from another argument, so no
//! client exists that the core did not allow. Its recipe mirrors the client
//! matrix-sdk 0.21.0 builds for itself (`HttpSettings::make_client` in
//! `src/http_client/native.rs`): the same User-Agent, TLS 1.2 at least, the
//! pings of a quiet HTTP/2 connection at the same times ([`pings`], D1170)
//! and reqwest's defaults otherwise, so a homeserver sees a plain
//! matrix-rust-sdk client (D23), but for the key exchange its TLS handshakes
//! offer first ([`KeyExchange`], D720). Kyubi adds what D20 and the privacy
//! design require: exactly one `.no_proxy()` for a direct route, so reqwest
//! never reads a proxy from the environment or the OS, no `Referer`, and a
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
//! The user-proxy route is carried out through the URL the user entered for
//! the account ([`ClientInputs::proxy`]): exactly one `Proxy::all` with it,
//! never a proxy from the environment or the OS (D20). A permit for a route
//! without what carries it out is refused, never served by a direct client
//! (D6).

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]
#![expect(
    clippy::disallowed_types,
    reason = "kyubi-net is the one crate that builds and names reqwest::Client (architecture boundary 3)"
)]

mod downloads;
pub mod failure;
mod gate;
#[cfg(feature = "leak-harness")]
pub mod leak_harness;
pub mod log_events;
mod loopback;
pub mod pings;
mod redirect;
mod socks;
mod tls;
pub mod tor;

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};

use kyubi_core::egress::{AddressFamily, Destination, EgressPermit, OsFetch, Route, Slot};
use kyubi_core::network::{EnvFindings, Environment};

pub use downloads::{DownloadError, Downloads};
pub use gate::{ConnectGate, GateClosed};
pub use loopback::LoopbackListener;
pub use redirect::HopRefused;
pub use socks::{RandomError, SocksCredentials, SocksEndpoint, SocksSlots, TorAccess};
pub use tls::KeyExchange;

/// The User-Agent matrix-sdk 0.21.0 sends when it builds its own HTTP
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

/// The SOCKS endpoint to fill into the visible address field of a new
/// `tor-external` account, as a `socks5h` URL
/// ([privacy-and-security.md](../../docs/privacy-and-security.md#tails-and-whonix)):
/// `127.0.0.1:9050` on Tails and Whonix, and what `TOR_SOCKS_HOST` and
/// `TOR_SOCKS_PORT` say on any other system. `env` is the system in force
/// (`kyubi_core::network::env_in_force`). It is a suggestion the user sees
/// and can change, and never the route of an account (D20).
#[must_use]
pub fn suggested_socks(env: Environment) -> Option<String> {
    let variable = |name| std::env::var(name).ok();
    match env {
        Environment::Tails | Environment::Whonix => Some("socks5h://127.0.0.1:9050".to_owned()),
        Environment::Plain => {
            socks_from_variables(variable("TOR_SOCKS_HOST"), variable("TOR_SOCKS_PORT"))
        }
    }
}

/// The endpoint the two variables name, if both do: a host without a colon
/// or an IPv6 literal, and a port.
fn socks_from_variables(host: Option<String>, port: Option<String>) -> Option<String> {
    let host = host?;
    let host = host.trim();
    let port: u16 = port?.trim().parse().ok().filter(|port| *port != 0)?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(address) = bare.parse::<std::net::Ipv6Addr>() {
        return Some(format!("socks5h://[{address}]:{port}"));
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    (!host.is_empty() && host.chars().all(plain)).then(|| format!("socks5h://{host}:{port}"))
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

    /// The same client for reading a file in pieces: same route, same
    /// connections, same redirect policy. matrix-sdk gives a file only as a
    /// whole, however long it is.
    pub fn downloads(&self) -> Downloads {
        Downloads {
            inner: self.inner.clone(),
        }
    }

    /// The reqwest client, for `matrix_sdk::ClientBuilder::http_client`.
    /// Consuming `self` keeps one permit to one client.
    pub fn into_reqwest(self) -> reqwest::Client {
        self.inner
    }
}

/// What [`make_http_client`] needs besides the permit. No field chooses a
/// route.
#[derive(Default)]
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
    /// For a user-proxy permit: the proxy URL the user entered for the
    /// account, which the core accepted (NP-3). It may hold a user name and
    /// a password, so it is in no `Debug` output. Ignored for any other
    /// route.
    pub proxy: Option<&'a str>,
    /// The resolved `network.connections.key_exchange` (D720): which key exchange the
    /// client's TLS handshakes offer first, on every route.
    pub key_exchange: KeyExchange,
    /// Whether the client follows no redirect at all. Otherwise the core is
    /// asked at every hop.
    pub no_redirects: bool,
}

impl fmt::Debug for ClientInputs<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientInputs")
            .field("tor", &self.tor)
            .field("gate", &self.gate)
            .field("proxy", &self.proxy.is_some())
            .field("key_exchange", &self.key_exchange)
            .field("no_redirects", &self.no_redirects)
            .finish_non_exhaustive()
    }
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
    /// A user-proxy permit came without the proxy's URL, or with text that
    /// is no proxy URL. Nothing is built (D6).
    #[error("a proxy route needs its proxy URL")]
    NoProxy,
    /// The revocation permit is not one for the operating system's
    /// revocation fetches under the client's policy and address family.
    #[error("the revocation permit does not match the client's permit")]
    MismatchedPermit,
    /// The bundled roots make no certificate verifier.
    #[error("the bundled certificate roots could not be used")]
    Roots(#[source] rustls::client::VerifierBuilderError),
    /// rustls refused the TLS configuration, or the platform's certificate
    /// verifier could not be made.
    #[error("the TLS configuration could not be made")]
    Tls(#[source] rustls::Error),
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
/// - `UserProxy`: exactly one `Proxy::all` with [`ClientInputs::proxy`], so
///   every request takes the user's proxy, whatever its host.
///
/// The address family comes from `permit.facts().family` alone: an
/// `Ipv4` permit, which the core issues only for `direct` with
/// `network.connections.ipv4_only` on (EG-15, D43), binds every connection to
/// the IPv4 wildcard, so the client connects over IPv4 or not at all.
///
/// Every client sends [`SDK_DEFAULT_USER_AGENT`], requires TLS 1.2 or later
/// (as matrix-sdk's own client does), sends no `Referer`, and uses rustls,
/// the only TLS backend the workspace enables, with the key exchange order
/// of [`ClientInputs::key_exchange`] (D720). On HTTP/2 it pings a quiet
/// connection when matrix-sdk's own client does, and waits longer for the
/// answer ([`pings`], D1170). No client-wide timeout is set: matrix-sdk
/// applies each request's `RequestConfig::timeout` to a custom client itself
/// (Q41).
///
/// # Errors
///
/// [`ClientError::RouteNotWired`] for a route not wired yet;
/// [`ClientError::NoSocksEndpoint`] for a Tor permit without
/// [`ClientInputs::tor`]; [`ClientError::NoProxy`] for a user-proxy permit
/// without a usable [`ClientInputs::proxy`]; [`ClientError::MismatchedPermit`] for a
/// revocation permit of another kind, policy or address family;
/// [`ClientError::Roots`], [`ClientError::Tls`] or [`ClientError::Build`] if
/// rustls or reqwest refuses the configuration.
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
    let redirect = if inputs.no_redirects {
        reqwest::redirect::Policy::none()
    } else {
        redirect::policy(permit)
    };
    let verifier = match &inputs.os_revocation {
        Some(revocation) => {
            let r = revocation.facts();
            if r.dest != Destination::OperatingSystem(OsFetch::Revocation)
                || r.policy != facts.policy
                || r.family != facts.family
            {
                return Err(ClientError::MismatchedPermit);
            }
            Verifier::Platform
        }
        None => Verifier::BundledRoots,
    };
    let builder = reqwest::Client::builder()
        .user_agent(SDK_DEFAULT_USER_AGENT)
        .tls_backend_preconfigured(tls::config(inputs.key_exchange, verifier)?)
        .referer(false)
        .redirect(redirect);
    let builder = pings::with_pings(builder, route);
    let builder = match route {
        Route::Direct => builder.no_proxy(),
        Route::UserProxy => {
            let url = inputs.proxy.ok_or(ClientError::NoProxy)?;
            // The error would name the URL, so it is not kept.
            let proxy = reqwest::Proxy::all(url).map_err(|_named| ClientError::NoProxy)?;
            let builder = builder.proxy(proxy);
            #[cfg(feature = "leak-harness")]
            let builder = builder.dns_resolver(std::sync::Arc::new(leak_harness::Tripwire));
            builder
        }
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

/// What the tests of the pings start from: a client that speaks HTTP/2
/// without TLS, which no client of an account does. It stands here so that
/// this file alone names the constructor.
#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "a test's client, for a server of the test on this machine"
)]
fn cleartext_http2() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .http2_prior_knowledge()
}

#[cfg(test)]
mod tests {
    use super::socks_from_variables;

    /// The two variables fill the field in only when both make an address:
    /// anything else leaves it to the user (D20).
    #[test]
    fn only_a_whole_endpoint_is_suggested() {
        let suggested = |host: &str, port: &str| {
            socks_from_variables(Some(host.to_owned()), Some(port.to_owned()))
        };
        assert_eq!(
            suggested("127.0.0.1", "9150").as_deref(),
            Some("socks5h://127.0.0.1:9150")
        );
        assert_eq!(
            suggested("::1", " 9050 ").as_deref(),
            Some("socks5h://[::1]:9050")
        );
        assert_eq!(
            suggested("tor.example", "9050").as_deref(),
            Some("socks5h://tor.example:9050")
        );
        for (host, port) in [
            ("", "9050"),
            ("127.0.0.1", ""),
            ("127.0.0.1", "0"),
            ("127.0.0.1", "70000"),
            ("user:pass@example.org", "9050"),
            ("example.org/path", "9050"),
        ] {
            assert_eq!(suggested(host, port), None, "{host} {port}");
        }
        assert_eq!(
            socks_from_variables(Some("127.0.0.1".to_owned()), None),
            None
        );
        assert_eq!(socks_from_variables(None, Some("9050".to_owned())), None);
    }
}
