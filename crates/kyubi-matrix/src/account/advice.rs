// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the form for a new account asks before anything is sent (D310):
//! which connections the core allows for what is typed so far (NP-2, NP-4,
//! NP-5), the address it fills in for the user's own Tor, and the warnings
//! about a typed proxy (AA-9). Input conversion only: the core decides, and
//! nothing here contacts anything.

use kyubi_core::add_account::{HopWarnings, hop_warnings};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::{PolicySet, UrlParts, env_in_force, policy_check};

use super::manager::Manager;
use super::{first_contact, url_parts};
use crate::storage::AcctId;

/// The connections a new account may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Those the core allows.
    pub allowed: PolicySet,
    /// The one the form starts with; it is always allowed (NP-5).
    pub preselected: NetworkPolicy,
}

impl Offer {
    /// Whether the core allows `policy`.
    #[must_use]
    pub fn allows(self, policy: NetworkPolicy) -> bool {
        match policy {
            NetworkPolicy::Tor => self.allowed.tor,
            NetworkPolicy::TorExternal => self.allowed.tor_external,
            NetworkPolicy::Proxy => self.allowed.proxy,
            NetworkPolicy::Direct => self.allowed.direct,
        }
    }
}

impl Manager {
    /// What an account of `profile` on `server`, the server name or address
    /// typed so far, may be offered. `default` is the resolved
    /// `network.connections.default_policy`. Text that names no server yet counts as a
    /// server that is no onion service.
    #[must_use]
    pub fn offer(&self, profile: &str, server: &str, default: NetworkPolicy) -> Offer {
        let homeserver = first_contact(server).unwrap_or_else(|_none| UrlParts {
            scheme: "https".to_owned(),
            host: String::new(),
            port: None,
        });
        let answer = policy_check(
            &homeserver,
            default,
            None,
            self.shared.profile_settings(profile).require_tor,
            self.shared.env,
            self.shared.detect_environment,
            default,
            &self.shared.harness,
        );
        Offer {
            allowed: answer.allowed,
            preselected: answer.preselection,
        }
    }

    /// What account `acct` may change its connection to, as [`Self::offer`]
    /// says for its homeserver; none where the registry cannot be read.
    #[must_use]
    pub fn offer_to(&self, acct: AcctId, default: NetworkPolicy) -> Option<Offer> {
        let entry = self.entry(acct)?;
        Some(self.offer(&entry.profile, &entry.homeserver, default))
    }

    /// The address the form fills in for the user's own Tor
    /// ([`kyubi_net::suggested_socks`]), which the user sees and can change
    /// (D20).
    #[must_use]
    pub fn suggested_socks(&self) -> Option<String> {
        kyubi_net::suggested_socks(env_in_force(
            self.shared.env,
            self.shared.detect_environment,
        ))
    }

    /// What the form warns of about `address`, the proxy or the user's own
    /// Tor typed for an account under `policy`; `None` while it is no
    /// address. `unchanged` says that it is still the one filled in.
    #[must_use]
    pub fn hop_warnings(
        &self,
        policy: NetworkPolicy,
        address: &str,
        unchanged: bool,
    ) -> Option<HopWarnings> {
        let parts = url_parts(address, "proxy").ok()?;
        let env = env_in_force(self.shared.env, self.shared.detect_environment);
        Some(hop_warnings(policy, &parts, env, unchanged))
    }
}
