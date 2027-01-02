// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account registry, `<data>/accounts.enc`: each `acct-id` with its
//! label, homeserver, network policy, order and `enabled`, and nothing else,
//! sealed under the state key (D32;
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#the-account-registry-and-acct-ids)).
//!
//! This module reads and writes the file. It does not choose labels, order
//! or which entries exist; the caller does, from the core's decisions.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::exits::ExitMark;
use super::keys::StateKey;
use super::sealed::{Purpose, SealError, read_sealed, write_sealed};
use super::secrets::AcctId;

/// The registry's file name under `<data>`.
pub const REGISTRY_FILE: &str = "accounts.enc";

/// The registry document's format version.
const VERSION: u32 = 1;

/// An account's network policy (D6, D20), with the field each policy
/// needs. Field names follow accounts-and-crypto.md and are provisional.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "kebab-case")]
pub enum NetworkPolicy {
    /// No proxy: `no_proxy()`.
    Direct,
    /// The user's proxy, by the URL the user entered.
    Proxy {
        /// `network.proxy.url`.
        url: String,
        /// Which exit of a kept list it is, for one that was drawn (D1390).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<ExitMark>,
    },
    /// The embedded Tor helper.
    Tor,
    /// The user's own Tor SOCKS endpoint.
    TorExternal {
        /// `network.tor.external_socks`.
        external_socks: String,
    },
}

impl NetworkPolicy {
    /// The policy's kind as the core names it, without its URL: what the
    /// settings store's derived policy values read (SR-15).
    pub fn kind(&self) -> kyubi_core::egress::NetworkPolicy {
        match self {
            Self::Direct => kyubi_core::egress::NetworkPolicy::Direct,
            Self::Proxy { .. } => kyubi_core::egress::NetworkPolicy::Proxy,
            Self::Tor => kyubi_core::egress::NetworkPolicy::Tor,
            Self::TorExternal { .. } => kyubi_core::egress::NetworkPolicy::TorExternal,
        }
    }
}

impl NetworkPolicy {
    /// A proxy by its address, which is no exit of a list.
    #[must_use]
    pub fn proxy(url: impl Into<String>) -> Self {
        Self::Proxy {
            url: url.into(),
            exit: None,
        }
    }

    /// The exit it is, where it was drawn from a kept list.
    #[must_use]
    pub fn exit(&self) -> Option<&ExitMark> {
        match self {
            Self::Proxy { exit, .. } => exit.as_ref(),
            _ => None,
        }
    }
}

impl fmt::Debug for NetworkPolicy {
    // The URLs can name the user's proxy host; Debug shows the policy only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Direct => "Direct",
            Self::Proxy { .. } => "Proxy",
            Self::Tor => "Tor",
            Self::TorExternal { .. } => "TorExternal",
        })
    }
}

/// One account in the registry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// The display label, "Account N" unless the user typed one.
    pub label: String,
    /// The homeserver URL resolved at login.
    pub homeserver: String,
    /// How the account's traffic leaves.
    pub network: NetworkPolicy,
    /// Position in account lists.
    pub order: u32,
    /// `false` pauses the account: its actor is not started.
    pub enabled: bool,
    /// The profile the account belongs to (D37). A registry written before
    /// the field existed reads every account into [`DEFAULT_PROFILE`].
    #[serde(default = "default_profile")]
    pub profile: String,
}

/// The profile every installation has, and the one an account joins when
/// it is added from a window of that profile (D37).
pub const DEFAULT_PROFILE: &str = "default";

fn default_profile() -> String {
    DEFAULT_PROFILE.to_owned()
}

impl fmt::Debug for RegistryEntry {
    // The label and homeserver can identify the user; Debug shows neither.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryEntry")
            .field("acct", &self.acct)
            .field("network", &self.network)
            .field("order", &self.order)
            .field("enabled", &self.enabled)
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

/// The registry document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    /// The accounts, in no particular order; `order` sorts them.
    pub accounts: Vec<RegistryEntry>,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    #[serde(flatten)]
    registry: Registry,
}

/// Reading or writing the registry failed.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    /// The file exists but does not open under the state key, or is not a
    /// registry of a version this build reads. The caller keeps it
    /// untouched beside a fresh one.
    #[error("the account registry is unreadable")]
    Unreadable,
    /// The seal or the file system failed.
    #[error("the account registry could not be sealed or stored")]
    Seal(#[source] SealError),
}

impl Registry {
    /// Reads `<data>/accounts.enc`; `None` when there is no registry yet.
    ///
    /// # Errors
    ///
    /// [`RegistryError::Unreadable`] when the file does not open or parse.
    pub fn load(data_dir: &Path, key: &StateKey) -> Result<Option<Self>, RegistryError> {
        let path = data_dir.join(REGISTRY_FILE);
        let Some(plain) =
            read_sealed(&path, key.as_bytes(), Purpose::Registry).map_err(|e| match e {
                SealError::Unreadable => RegistryError::Unreadable,
                other => RegistryError::Seal(other),
            })?
        else {
            return Ok(None);
        };
        let document: Document =
            serde_json::from_slice(&plain).map_err(|_json| RegistryError::Unreadable)?;
        if document.version != VERSION {
            return Err(RegistryError::Unreadable);
        }
        Ok(Some(document.registry))
    }

    /// Seals the registry under the state key and replaces
    /// `<data>/accounts.enc` atomically.
    ///
    /// # Errors
    ///
    /// When it cannot be sealed or written.
    pub fn save(&self, data_dir: &Path, key: &StateKey) -> Result<(), RegistryError> {
        let document = Document {
            version: VERSION,
            registry: self.clone(),
        };
        let plain = zeroize::Zeroizing::new(
            serde_json::to_vec(&document).map_err(|_json| RegistryError::Unreadable)?,
        );
        write_sealed(
            &data_dir.join(REGISTRY_FILE),
            key.as_bytes(),
            Purpose::Registry,
            &plain,
        )
        .map_err(RegistryError::Seal)
    }
}
