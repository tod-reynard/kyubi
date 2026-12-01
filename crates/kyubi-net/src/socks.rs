// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The SOCKS side of a Tor route: where the SOCKS server listens and the
//! credentials that select an account's slot on it
//! ([privacy-and-security.md](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! The core's permit says *that* a client takes a Tor slot and which kind
//! (account or throwaway); these types carry *where* the server is and the
//! random credentials of each slot. They carry no routing choice of their
//! own: [`crate::make_http_client`] refuses a Tor permit without them and
//! never falls back to another route (D6).

use std::fmt;

use secrecy::{ExposeSecret, SecretString};

/// Where a SOCKS5 server listens: the `kyubi-tor` helper on
/// `127.0.0.1:<port>`, or the user's own Tor for `tor-external`.
#[derive(Clone, PartialEq, Eq)]
pub struct SocksEndpoint {
    host: String,
    port: u16,
}

impl SocksEndpoint {
    /// The endpoint `host:port`. An IPv6 literal is given without brackets.
    #[must_use]
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            host: host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned(),
            port,
        }
    }

    /// The embedded helper's endpoint: it binds only `127.0.0.1`.
    #[must_use]
    pub fn helper(port: u16) -> Self {
        Self::new("127.0.0.1", port)
    }

    /// The host, without brackets.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The host as it goes into a URL: an IPv6 literal in brackets.
    fn url_host(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }
}

impl fmt::Debug for SocksEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The port is not secret, and the host is a loopback address or the
        // user's own Tor; neither names a homeserver or an account.
        f.debug_struct("SocksEndpoint")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// One slot's SOCKS5 username and password: 128 random bits each, written
/// as 32 lowercase hex characters, inside RFC 1929's 255-byte limits. They
/// live in memory only and never appear in a log line, an error or
/// `Debug` output.
pub struct SocksCredentials {
    user: SecretString,
    pass: SecretString,
}

/// The operating system's random source failed, so no credentials exist.
#[derive(Debug, thiserror::Error)]
#[error("the operating system's random source failed")]
pub struct RandomError;

impl SocksCredentials {
    /// Fresh random credentials for one slot.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system's random source fails.
    pub fn random() -> Result<Self, RandomError> {
        Ok(Self {
            user: random_hex()?,
            pass: random_hex()?,
        })
    }

    /// The username, for the helper's `add_client` message and for tests
    /// that compare slots. Expose it only where it is sent.
    #[must_use]
    pub fn user(&self) -> &SecretString {
        &self.user
    }

    /// The password, for the helper's `add_client` message.
    #[must_use]
    pub fn pass(&self) -> &SecretString {
        &self.pass
    }
}

impl fmt::Debug for SocksCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SocksCredentials").finish_non_exhaustive()
    }
}

/// 16 random bytes as 32 lowercase hex characters.
fn random_hex() -> Result<SecretString, RandomError> {
    let mut raw = zeroize::Zeroizing::new([0u8; 16]);
    getrandom::fill(raw.as_mut_slice()).map_err(|_os| RandomError)?;
    let mut text = String::with_capacity(32);
    for byte in raw.iter() {
        text.push(hex_digit(byte >> 4));
        text.push(hex_digit(byte & 0x0f));
    }
    Ok(SecretString::from(text))
}

fn hex_digit(nibble: u8) -> char {
    char::from(if nibble < 10 {
        b'0' + nibble
    } else {
        b'a' + nibble - 10
    })
}

/// The credentials of the slots one account uses: its own slot, for the
/// running account, and a throwaway slot for one onboarding attempt
/// (discovery and login), so a failed attempt is not linked to the account
/// that is later created (inventory row 2). The isolated per-destination
/// slots of third-party features are not built.
#[derive(Debug)]
pub struct SocksSlots {
    /// The account's own slot.
    pub account: SocksCredentials,
    /// The throwaway slot of one onboarding attempt.
    pub throwaway: SocksCredentials,
}

impl SocksSlots {
    /// Fresh random credentials for both slots.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system's random source fails.
    pub fn random() -> Result<Self, RandomError> {
        Ok(Self {
            account: SocksCredentials::random()?,
            throwaway: SocksCredentials::random()?,
        })
    }
}

/// What a Tor permit needs to be carried out: the SOCKS server, and the
/// credentials of the account's slots on it.
#[derive(Clone, Copy, Debug)]
pub struct TorAccess<'a> {
    /// Where the SOCKS server listens.
    pub endpoint: &'a SocksEndpoint,
    /// The account's slots.
    pub slots: &'a SocksSlots,
}

/// The `socks5h://user:pass@host:port` URL of one slot. `socks5h`, so names
/// resolve at the proxy (D6). The credentials are hex, so nothing needs
/// escaping. The text is zeroed when dropped.
pub(crate) fn socks5h_url(
    endpoint: &SocksEndpoint,
    slot: &SocksCredentials,
) -> zeroize::Zeroizing<String> {
    zeroize::Zeroizing::new(format!(
        "socks5h://{}:{}@{}:{}",
        slot.user.expose_secret(),
        slot.pass.expose_secret(),
        endpoint.url_host(),
        endpoint.port
    ))
}
