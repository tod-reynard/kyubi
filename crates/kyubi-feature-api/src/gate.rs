// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A module's gate as it declares it: data, never code
//! ([features-and-mscs.md, The gate](../../../docs/features-and-mscs.md#the-gate)).
//!
//! [`Gate::to_core`] converts it into `kyubi_core::gate::CoreGate`, which
//! `kyubi_core::gate::resolve` evaluates for a context (GT-1 to GT-7 in
//! [verification.md](../../../docs/verification.md#8-gate-evaluation)).
//! The conversion copies; it decides nothing.

use std::fmt;

use kyubi_core::egress::Transport;
use kyubi_core::gate::CoreGate;

/// How far along the standards track a module's identifiers are. It
/// documents what `features.<id>` defaults to (features-and-mscs.md, Flag
/// tier); the flag macro takes the default itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maturity {
    /// In a released spec version.
    Spec,
    /// FCP passed or merged, not yet in a released spec version.
    Accepted,
    /// In review, or kyubi-specific (D23).
    Experimental,
}

/// A Matrix spec version, `v<major>.<minor>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpecVersion {
    /// The major version.
    pub major: u64,
    /// The minor version.
    pub minor: u64,
}

impl SpecVersion {
    /// `v<major>.<minor>`.
    pub const fn new(major: u64, minor: u64) -> Self {
        Self { major, minor }
    }

    fn to_core(self) -> kyubi_core::gate::SpecVersion {
        kyubi_core::gate::SpecVersion {
            major: self.major,
            minor: self.minor,
        }
    }
}

/// What a module needs of the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerRequirement {
    /// Client-side event types alone: the server need not support them.
    ClientOnly {
        /// The spec version the types are stable in, if one is released.
        stable_since: Option<SpecVersion>,
    },
    /// A server API, found by spec version, then the `.stable` flag, then
    /// the unstable flag of `unstable_features`.
    Tiered {
        /// The spec version the API is in, if one is released.
        spec: Option<SpecVersion>,
        /// The flag that says the stable API is served early, such as
        /// `org.matrix.msc3440.stable`.
        stable_flag: Option<&'static str>,
        /// The flag that says the unstable API is served, such as
        /// `org.matrix.msc4306`.
        unstable_flag: Option<&'static str>,
    },
}

/// What a module's traffic needs beyond the account's HTTP path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportNeeds {
    /// HTTP requests only, over the account's route.
    HttpOnly,
    /// Media that does not travel over the HTTP path, as in a WebRTC call.
    MediaOutsideHttp,
    /// A webview, which makes its own requests.
    Webview,
}

/// Where a module's requests go, for the egress decision
/// ([features-and-mscs.md, Egress needs](../../../docs/features-and-mscs.md#egress-needs)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationClass {
    /// The account's own homeserver.
    Homeserver,
    /// Another homeserver, reached through the account's homeserver.
    OtherHomeserver,
    /// Any other host.
    ThirdParty,
    /// The operating system, or a program it starts, fetching on kyubi's
    /// behalf.
    OperatingSystem,
}

/// One destination class and transport a module's requests reach.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EgressNeed {
    /// Where the requests go.
    pub destination: DestinationClass,
    /// Over TCP or UDP: `kyubi-core::egress`'s own enum.
    pub transport: Transport,
    /// The setting that switches a `ThirdParty` path; `None` for every
    /// other class.
    pub switch: Option<&'static str>,
}

impl fmt::Debug for EgressNeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EgressNeed")
            .field("destination", &self.destination)
            .field(
                "transport",
                &match self.transport {
                    Transport::Tcp => "tcp",
                    Transport::Udp => "udp",
                },
            )
            .field("switch", &self.switch)
            .finish()
    }
}

/// A property of a room's version that a predicate can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomFeature {
    /// The room version uses extensible events.
    ExtensibleEvents,
    /// The room version gives creators unlimited power (version 12,
    /// MSC4289).
    PrivilegedCreators,
}

/// A module's room check, as data. The core evaluates it over the room's
/// facts (GT-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomPredicate {
    /// The user may send this message event type.
    CanSend(&'static str),
    /// The user may send this state event type.
    CanSendState(&'static str),
    /// The room's version has the feature.
    RoomVersionFeature(RoomFeature),
    /// The room is a space.
    IsSpace,
    /// The room is encrypted.
    Encrypted,
    /// Every part holds. An empty list holds.
    All(&'static [RoomPredicate]),
    /// At least one part holds. An empty list does not hold.
    Any(&'static [RoomPredicate]),
}

impl RoomPredicate {
    fn to_core(self) -> kyubi_core::gate::RoomPredicate {
        use kyubi_core::gate::RoomPredicate as Core;
        match self {
            Self::CanSend(t) => Core::CanSend(t.to_owned()),
            Self::CanSendState(t) => Core::CanSendState(t.to_owned()),
            Self::RoomVersionFeature(f) => Core::RoomVersionFeature(match f {
                RoomFeature::ExtensibleEvents => kyubi_core::gate::RoomFeature::ExtensibleEvents,
                RoomFeature::PrivilegedCreators => {
                    kyubi_core::gate::RoomFeature::PrivilegedCreators
                }
            }),
            Self::IsSpace => Core::IsSpace,
            Self::Encrypted => Core::Encrypted,
            Self::All(parts) => Core::All(parts.iter().map(|p| p.to_core()).collect()),
            Self::Any(parts) => Core::Any(parts.iter().map(|p| p.to_core()).collect()),
        }
    }

    /// Every (event type, state) pair the predicate asks "may the user
    /// send" about, in the order they appear, with repeats. The room facts
    /// carry the required power level of each.
    pub fn send_types(self, out: &mut Vec<(&'static str, bool)>) {
        match self {
            Self::CanSend(t) => out.push((t, false)),
            Self::CanSendState(t) => out.push((t, true)),
            Self::All(parts) | Self::Any(parts) => {
                for part in parts {
                    part.send_types(out);
                }
            }
            Self::RoomVersionFeature(_) | Self::IsSpace | Self::Encrypted => {}
        }
    }
}

/// What a module declares about where it may be active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    /// Its maturity, which documents its flag's default.
    pub maturity: Maturity,
    /// What it needs of the server.
    pub server: ServerRequirement,
    /// The `/capabilities` key it depends on, if any. The actor reads the
    /// key's `enabled` member from the server's response.
    pub capability: Option<&'static str>,
    /// What its traffic needs beyond HTTP.
    pub transport: TransportNeeds,
    /// Every destination class and transport its requests reach, the
    /// account's own homeserver included.
    pub egress: &'static [EgressNeed],
    /// Its room check, if it has one.
    pub room: Option<RoomPredicate>,
}

impl Gate {
    /// The gate in `kyubi-core`'s types: what `resolve` reads. Maturity
    /// and egress needs are not part of it; the flag's default carries the
    /// one, and `kyubi-core::egress` the other.
    pub fn to_core(self) -> CoreGate {
        CoreGate {
            server: match self.server {
                ServerRequirement::ClientOnly { stable_since } => {
                    kyubi_core::gate::ServerRequirement::ClientOnly {
                        stable_since: stable_since.map(SpecVersion::to_core),
                    }
                }
                ServerRequirement::Tiered {
                    spec,
                    stable_flag,
                    unstable_flag,
                } => kyubi_core::gate::ServerRequirement::Tiered {
                    version: spec.map(SpecVersion::to_core),
                    stable_flag: stable_flag.map(str::to_owned),
                    unstable_flag: unstable_flag.map(str::to_owned),
                },
            },
            capability: self.capability.map(str::to_owned),
            transport: match self.transport {
                TransportNeeds::HttpOnly => kyubi_core::gate::TransportNeeds::HttpOnly,
                TransportNeeds::MediaOutsideHttp => {
                    kyubi_core::gate::TransportNeeds::MediaOutsideHttp
                }
                TransportNeeds::Webview => kyubi_core::gate::TransportNeeds::Webview,
            },
            room: self.room.map(RoomPredicate::to_core),
        }
    }

    /// The (event type, state) pairs the room predicate asks about, each
    /// once, in the order they first appear.
    pub fn send_types(&self) -> Vec<(&'static str, bool)> {
        let mut all = Vec::new();
        if let Some(room) = self.room {
            room.send_types(&mut all);
        }
        let mut out: Vec<(&'static str, bool)> = Vec::new();
        for pair in all {
            if !out.contains(&pair) {
                out.push(pair);
            }
        }
        out
    }
}
