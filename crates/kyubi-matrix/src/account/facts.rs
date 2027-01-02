// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The facts the feature-module gate reads, gathered from an account's
//! client and converted into plain values
//! ([features-and-mscs.md, The gate](../../../docs/features-and-mscs.md#the-gate)).
//!
//! [`ServerFactsData`] and [`RoomFactsData`] mirror `kyubi_core::gate`'s
//! `ServerFacts` and `RoomFacts`, which carry no `Clone` or `Debug` because
//! they are verified types; the mirrors cross the actor's channel and
//! convert into the core's types where `kyubi_core::gate::resolve` is
//! called. Nothing here decides whether a module is active: the core does,
//! from these facts (D15).
//!
//! The room facts are read from local state: the room's synced state and
//! its power levels from the state store. The server facts come from the
//! SDK's `/versions` cache, which matrix-sdk 0.20 fills only from an
//! authenticated request: when it is empty, as it is right after session
//! restore, one `/versions` request fills it, the request the SDK makes
//! itself on its first authenticated use. `/capabilities` is requested
//! only when a compiled-in module's gate names a capability. Every request
//! goes to the account's own homeserver through its own client.

use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::discovery::get_capabilities;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevels;
use matrix_sdk::ruma::events::{MessageLikeEventType, StateEventType};

use kyubi_core::egress::NetworkPolicy;

use super::encrypted_state;
use super::room_upgrade::Linked;

/// A type a module may send, whose required power level the room facts
/// carry (GT-6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SendType {
    /// The event type, as the module sends it.
    pub event_type: String,
    /// Whether it is sent as a state event.
    pub state: bool,
}

/// What an account's server advertises, and the account's network policy:
/// the plain mirror of `kyubi_core::gate::ServerFacts`.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerFactsData {
    /// The advertised spec versions, as (major, minor).
    pub versions: Vec<(u64, u64)>,
    /// The advertised `unstable_features`, by name, with their values. The
    /// SDK keeps only those advertised as `true`.
    pub flags: Vec<(String, bool)>,
    /// The `/capabilities` entries the gates ask about, by key, with
    /// whether the server says each is enabled. A key the server does not
    /// list is absent.
    pub capabilities: Vec<(String, bool)>,
    /// The account's network policy.
    pub policy: NetworkPolicy,
}

impl ServerFactsData {
    /// Facts with nothing advertised: what an account has before its
    /// cached `/versions` response is read.
    pub fn none(policy: NetworkPolicy) -> Self {
        Self {
            versions: Vec::new(),
            flags: Vec::new(),
            capabilities: Vec::new(),
            policy,
        }
    }

    /// The core's type, for `kyubi_core::gate::resolve`.
    pub fn to_core(&self) -> kyubi_core::gate::ServerFacts {
        kyubi_core::gate::ServerFacts {
            versions: self
                .versions
                .iter()
                .map(|&(major, minor)| kyubi_core::gate::SpecVersion { major, minor })
                .collect(),
            unstable_features: self
                .flags
                .iter()
                .map(|(name, enabled)| kyubi_core::gate::AdvertisedFlag {
                    name: name.clone(),
                    enabled: *enabled,
                })
                .collect(),
            capabilities: self
                .capabilities
                .iter()
                .map(|(key, enabled)| kyubi_core::gate::Capability {
                    key: key.clone(),
                    enabled: *enabled,
                })
                .collect(),
            policy: self.policy,
        }
    }
}

impl std::fmt::Debug for ServerFactsData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerFactsData")
            .field("versions", &self.versions)
            .field("flags", &self.flags)
            .field("capabilities", &self.capabilities)
            .field("policy", &policy_name(self.policy))
            .finish()
    }
}

/// A network policy's name (glossary), for `Debug`.
pub fn policy_name(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => "direct",
        NetworkPolicy::Proxy => "proxy",
        NetworkPolicy::Tor => "tor",
        NetworkPolicy::TorExternal => "tor-external",
    }
}

/// The facts of a room that the gate's room predicates read: the plain
/// mirror of `kyubi_core::gate::RoomFacts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomFactsData {
    /// Whether the room's version gives creators unlimited power (version
    /// 12, MSC4289).
    pub creators_unlimited: bool,
    /// Whether the account's user is one of the room's creators.
    pub is_creator: bool,
    /// The user's power level by the room's power levels, as an integer;
    /// a creator's unlimited power is `creators_unlimited` and
    /// `is_creator`, not this number.
    pub power: i64,
    /// The level the room requires for each type the gates ask about.
    pub levels: Vec<(SendType, i64)>,
    /// Whether the room's version uses extensible events. No room version
    /// ruma 0.18 knows does, so it is always `false` until one does.
    pub extensible_events: bool,
    /// Whether the room is encrypted.
    pub encrypted: bool,
    /// Whether the room is a space.
    pub is_space: bool,
    /// The room before it and the one after it (D1266). No gate asks for
    /// them, and only the facts of a watched room have them.
    pub linked: Linked,
}

impl RoomFactsData {
    /// The core's type, for `kyubi_core::gate::resolve`.
    pub fn to_core(&self) -> kyubi_core::gate::RoomFacts {
        kyubi_core::gate::RoomFacts {
            creators_unlimited: self.creators_unlimited,
            is_creator: self.is_creator,
            power: self.power,
            levels: self
                .levels
                .iter()
                .map(|(send, level)| kyubi_core::gate::SendLevel {
                    event_type: send.event_type.clone(),
                    state: send.state,
                    level: *level,
                })
                .collect(),
            extensible_events: self.extensible_events,
            encrypted: self.encrypted,
            is_space: self.is_space,
        }
    }
}

/// A spec version string, `v<major>.<minor>`, as (major, minor). ruma's
/// `MatrixVersion` keeps its parts private, so its string form is read.
pub fn version_parts(text: &str) -> Option<(u64, u64)> {
    let rest = text.strip_prefix('v')?;
    let (major, minor) = rest.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The account's server facts, read from its client: the `/versions`
/// response, from the SDK's cache or else fetched once, and, when `capability_keys` is not empty, the
/// server's `/capabilities` for those keys. A reading that fails leaves its
/// part empty: the gate then sees nothing advertised for it, and a module
/// that needs it stays inactive.
pub async fn server_facts(
    client: &Client,
    policy: NetworkPolicy,
    capability_keys: &[String],
) -> ServerFactsData {
    let mut facts = ServerFactsData::none(policy);
    if let Ok(supported) = client.supported_versions().await {
        facts.versions = supported
            .versions
            .iter()
            .filter_map(|v| match v.as_str() {
                Some(text) => version_parts(text),
                // `v1.0` has no single string (ruma-common 0.21.0,
                // `MatrixVersion::as_str`).
                None => Some((1, 0)),
            })
            .collect();
        facts.flags = supported
            .features
            .iter()
            .map(|flag| (flag.as_str().to_owned(), true))
            .collect();
    }
    if !capability_keys.is_empty()
        && let Ok(response) = client.send(get_capabilities::v3::Request::new()).await
        && let Ok(serde_json::Value::Object(map)) = serde_json::to_value(&response.capabilities)
    {
        facts.capabilities = capability_keys
            .iter()
            .filter_map(|key| {
                let enabled = map.get(key)?.get("enabled")?.as_bool()?;
                Some((key.clone(), enabled))
            })
            .collect();
    }
    facts
}

/// The facts of `room` for the types in `send`, read from what the client
/// holds locally: the room's info and its power levels in the state store.
/// Nothing is fetched, so watching a room sends nothing.
pub async fn room_facts(room: &matrix_sdk::Room, send: &[SendType]) -> RoomFactsData {
    room_facts_under(room, send, &room.power_levels_or_default().await)
}

/// As [`room_facts`], with the room's power levels as the caller read them.
pub fn room_facts_under(
    room: &matrix_sdk::Room,
    send: &[SendType],
    power_levels: &RoomPowerLevels,
) -> RoomFactsData {
    let info = room.clone_info();
    let rules = info.room_version_rules_or_default();
    let own = room.own_user_id();
    let sealed = room.encryption_state().is_state_encrypted();
    let levels = send
        .iter()
        .map(|s| {
            let level = if s.state {
                let own = power_levels.for_state(StateEventType::from(s.event_type.as_str()));
                // The homeserver asks for the level of the encrypted event.
                if sealed && encrypted_state::is_sealed(&s.event_type) {
                    own.max(power_levels.for_state(encrypted_state::ENCRYPTED.into()))
                } else {
                    own
                }
            } else {
                power_levels.for_message(MessageLikeEventType::from(s.event_type.as_str()))
            };
            (s.clone(), i64::from(level))
        })
        .collect();
    RoomFactsData {
        creators_unlimited: rules.authorization.explicitly_privilege_room_creators,
        is_creator: room
            .creators()
            .is_some_and(|creators| creators.iter().any(|c| c == own)),
        power: i64::from(
            power_levels
                .users
                .get(own)
                .copied()
                .unwrap_or(power_levels.users_default),
        ),
        levels,
        extensible_events: false,
        encrypted: room.encryption_state().is_encrypted(),
        is_space: room.is_space(),
        linked: Linked::default(),
    }
}
