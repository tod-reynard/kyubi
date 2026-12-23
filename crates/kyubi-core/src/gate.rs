// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Gate evaluation: whether a feature module is active for a context.
//!
//! Component 8 of [verification.md](../../../docs/verification.md),
//! properties GT-1 to GT-7, GT-8 to GT-13 and GT-15 in its `wiring`
//! submodule, GT-14 in its `rooms` submodule, GT-16 in its `install`
//! submodule and GT-17 in its `answers` submodule. A
//! module is active for a context only when four
//! checks pass, in order: build, flag, server and room (D10). The build check
//! happened at compile time, because only linked modules are evaluated. The
//! other three are decided here, over plain data (D15).
//!
//! A module declares its gate as data, and the shell converts it to a
//! [`CoreGate`]. For a context the shell gathers the resolved value of
//! `features.<id>`, the account's [`ServerFacts`] and, for a room context,
//! the room's [`RoomFacts`], and asks [`resolve`]. The answer says whether
//! the module is active, which server tier it runs at, and the first check
//! that failed. [`identifier_use`] then says which identifiers the module
//! receives and sends at that tier.
//!
//! The checks, in the order of the flowchart in
//! [features-and-mscs.md](../../../docs/features-and-mscs.md#the-gate):
//!
//! 1. the flag is on;
//! 2. the module's transport is allowed by the account's network policy:
//!    a module that needs media outside HTTP or a webview is never active
//!    on a `tor` or `tor-external` account;
//! 3. the server tier is not `Unsupported`;
//! 4. the capability the module names, if any, is not advertised as
//!    disabled;
//! 5. for a room context, the module's room predicate holds.
use crate::egress::NetworkPolicy;
use vstd::prelude::*;

mod answers;
mod install;
mod rooms;
mod wiring;

pub use answers::answer_kept;
pub use install::browser_installs;
pub use rooms::{RoomDrop, ShownRoom, rooms_dropped};
pub use wiring::{
    Arrivals, FlagRead, GateChange, GateScope, ReadyStep, SettingsMemo, SyncPhase, flag_value,
    gate_change, ready_step, refresh_due, room_ready, status_counts,
};

verus! {

/// GT-2. Whether the spec version `have` is at or after `need`: a later
/// major version, or the same major version and no earlier a minor one.
pub closed spec fn spec_at_or_after(have: SpecVersion, need: SpecVersion) -> bool {
    have.major > need.major || (have.major == need.major && have.minor >= need.minor)
}

/// GT-2. Whether the advertised versions contain one at or after `need`.
pub closed spec fn spec_has_version(versions: Seq<SpecVersion>, need: SpecVersion) -> bool {
    exists|i: int| 0 <= i < versions.len() && spec_at_or_after(#[trigger] versions[i], need)
}

/// GT-2. Whether the flag `name` is advertised as `true`. A flag advertised
/// as `false` counts as absent, and so does one that is not listed. Where a
/// name is listed more than once, one entry that says `true` is enough,
/// whatever its position (GT-5).
pub closed spec fn spec_flag_on(flags: Seq<AdvertisedFlag>, name: Seq<char>) -> bool {
    exists|i: int| 0 <= i < flags.len() && (#[trigger] flags[i]).name@ == name && flags[i].enabled
}

/// GT-2. The spec version a requirement names, if it names one: the version
/// a client-only module became stable in, or the version a server API is in.
pub closed spec fn spec_required_version(need: ServerRequirement) -> Option<SpecVersion> {
    match need {
        ServerRequirement::ClientOnly { stable_since } => stable_since,
        ServerRequirement::Tiered { version, .. } => version,
    }
}

/// GT-2. Whether the requirement names a stable flag that is advertised as
/// `true`.
pub closed spec fn spec_stable_flag_on(
    need: ServerRequirement,
    flags: Seq<AdvertisedFlag>,
) -> bool {
    match need {
        ServerRequirement::Tiered { stable_flag: Some(name), .. } => spec_flag_on(flags, name@),
        _ => false,
    }
}

/// GT-2. Whether the requirement names an unstable flag that is advertised
/// as `true`.
pub closed spec fn spec_unstable_flag_on(
    need: ServerRequirement,
    flags: Seq<AdvertisedFlag>,
) -> bool {
    match need {
        ServerRequirement::Tiered { unstable_flag: Some(name), .. } => spec_flag_on(flags, name@),
        _ => false,
    }
}

/// GT-2. The server tier: `Spec` if the advertised versions contain one at
/// or after the required one; otherwise `StableFlag` if the stable flag is
/// advertised; otherwise `Unstable` if the unstable flag is advertised or the
/// module is client-only; otherwise `Unsupported`.
pub closed spec fn spec_tier(need: ServerRequirement, server: ServerFacts) -> ServerTier {
    if spec_required_version(need) matches Some(version) && spec_has_version(
        server.versions@,
        version,
    ) {
        ServerTier::Spec
    } else if spec_stable_flag_on(need, server.unstable_features@) {
        ServerTier::StableFlag
    } else if spec_unstable_flag_on(need, server.unstable_features@) || need is ClientOnly {
        ServerTier::Unstable
    } else {
        ServerTier::Unsupported
    }
}

/// GT-3. `transport_allowed`: false exactly when the module's transport is
/// media outside HTTP or a webview and the account's network policy is `tor`
/// or `tor-external`.
pub closed spec fn spec_transport_allowed(
    transport: TransportNeeds,
    policy: NetworkPolicy,
) -> bool {
    transport is HttpOnly || !(policy is Tor || policy is TorExternal)
}

/// GT-1. Whether the capability `key` is advertised as disabled. One that is
/// not listed is not disabled. Where a key is listed more than once, one
/// entry that says disabled is enough, whatever its position (GT-5).
pub closed spec fn spec_capability_off(capabilities: Seq<Capability>, key: Seq<char>) -> bool {
    exists|i: int|
        0 <= i < capabilities.len() && (#[trigger] capabilities[i]).key@ == key
            && !capabilities[i].enabled
}

/// GT-6. Whether a listed level is the one for sending `event_type` as a
/// state event (`state`) or as a message event.
pub closed spec fn spec_level_for(level: SendLevel, event_type: Seq<char>, state: bool) -> bool {
    level.event_type@ == event_type && level.state == state
}

/// GT-6. "Can send": a creator of a room whose version gives creators
/// unlimited power is above every level. Anyone else can send the type
/// exactly when the facts list a level for it and the user's power level
/// reaches every level listed for it. A type with no listed level cannot be
/// sent.
pub closed spec fn spec_can_send(room: RoomFacts, event_type: Seq<char>, state: bool) -> bool {
    ||| room.creators_unlimited && room.is_creator
    ||| {
        &&& exists|i: int|
            0 <= i < room.levels@.len() && spec_level_for(
                #[trigger] room.levels@[i],
                event_type,
                state,
            )
        &&& forall|i: int|
            0 <= i < room.levels@.len() && spec_level_for(
                #[trigger] room.levels@[i],
                event_type,
                state,
            ) ==> room.power >= room.levels@[i].level
    }
}

/// GT-6. The fact a room-version feature reads.
pub closed spec fn spec_room_feature(room: RoomFacts, feature: RoomFeature) -> bool {
    match feature {
        RoomFeature::ExtensibleEvents => room.extensible_events,
        RoomFeature::PrivilegedCreators => room.creators_unlimited,
    }
}

/// GT-6. Whether a room predicate holds, over the room's facts alone. `All`
/// is conjunction and `Any` disjunction, so an empty `All` holds and an empty
/// `Any` does not.
pub closed spec fn spec_predicate(predicate: RoomPredicate, room: RoomFacts) -> bool
    decreases predicate,
{
    match predicate {
        RoomPredicate::CanSend(event_type) => spec_can_send(room, event_type@, false),
        RoomPredicate::CanSendState(event_type) => spec_can_send(room, event_type@, true),
        RoomPredicate::RoomVersionFeature(feature) => spec_room_feature(room, feature),
        RoomPredicate::IsSpace => room.is_space,
        RoomPredicate::Encrypted => room.encrypted,
        RoomPredicate::All(parts) => forall|i: int|
            0 <= i < parts.len() ==> spec_predicate(#[trigger] parts[i], room),
        RoomPredicate::Any(parts) => exists|i: int|
            0 <= i < parts.len() && spec_predicate(#[trigger] parts[i], room),
    }
}

/// GT-1. Whether the gate names a capability that the server advertises as
/// disabled.
pub closed spec fn spec_capability_blocks(gate: CoreGate, server: ServerFacts) -> bool {
    gate.capability matches Some(key) && spec_capability_off(server.capabilities@, key@)
}

/// GT-1. Whether, for a room context, the gate's room predicate fails. A
/// gate without a predicate, and a context without a room, never fail it.
pub closed spec fn spec_room_blocks(gate: CoreGate, room: Option<&RoomFacts>) -> bool {
    room matches Some(facts) && gate.room matches Some(predicate) && !spec_predicate(
        predicate,
        *facts,
    )
}

/// GT-4. The reason: the first check that failed, in the flowchart's order
/// (flag, network policy, server, capability, room), or the tier when every
/// check passed.
pub closed spec fn spec_reason(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    room: Option<&RoomFacts>,
) -> GateReason {
    if !flag {
        GateReason::Flag
    } else if !spec_transport_allowed(gate.transport, server.policy) {
        GateReason::NetworkPolicy
    } else if spec_tier(gate.server, server) is Unsupported {
        GateReason::Server
    } else if spec_capability_blocks(gate, server) {
        GateReason::Capability
    } else if spec_room_blocks(gate, room) {
        GateReason::Room
    } else {
        GateReason::Active(spec_tier(gate.server, server))
    }
}

/// GT-1, GT-2, GT-4. The gate's answer for a context: active exactly when no
/// check failed, with the server tier and the reason.
pub closed spec fn spec_resolve(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    room: Option<&RoomFacts>,
) -> Resolution {
    Resolution {
        active: spec_reason(gate, flag, server, room) is Active,
        tier: spec_tier(gate.server, server),
        reason: spec_reason(gate, flag, server, room),
    }
}

/// GT-7. The identifiers a module uses at a resolution, by the table in
/// features-and-mscs.md: none when it is inactive or the tier is
/// `Unsupported`; otherwise it receives both names, sends the stable ones at
/// `Spec` and `StableFlag` and the unstable ones at `Unstable`, and migrates
/// unstable account data only where it writes the stable name.
pub closed spec fn spec_identifier_use(resolution: Resolution) -> IdentifierUse {
    if !resolution.active {
        IdentifierUse { receives: false, sends: None, migrates_unstable: false }
    } else {
        match resolution.tier {
            ServerTier::Spec | ServerTier::StableFlag => IdentifierUse {
                receives: true,
                sends: Some(NameSet::Stable),
                migrates_unstable: true,
            },
            ServerTier::Unstable => IdentifierUse {
                receives: true,
                sends: Some(NameSet::Unstable),
                migrates_unstable: false,
            },
            ServerTier::Unsupported => IdentifierUse {
                receives: false,
                sends: None,
                migrates_unstable: false,
            },
        }
    }
}

/// GT-5. Whether two accounts' server facts say the same thing in a
/// different order: the same network policy, and the same versions, flags and
/// capabilities as sets, each entry of one found in the other.
pub open spec fn spec_same_facts(a: ServerFacts, b: ServerFacts) -> bool {
    &&& a.policy == b.policy
    &&& forall|i: int|
        0 <= i < a.versions@.len() ==> b.versions@.contains(#[trigger] a.versions@[i])
    &&& forall|i: int|
        0 <= i < b.versions@.len() ==> a.versions@.contains(#[trigger] b.versions@[i])
    &&& forall|i: int|
        0 <= i < a.unstable_features@.len() ==> exists|j: int|
            0 <= j < b.unstable_features@.len() && (#[trigger] b.unstable_features@[j]).name@ == (
            #[trigger] a.unstable_features@[i]).name@ && b.unstable_features@[j].enabled
                == a.unstable_features@[i].enabled
    &&& forall|i: int|
        0 <= i < b.unstable_features@.len() ==> exists|j: int|
            0 <= j < a.unstable_features@.len() && (#[trigger] a.unstable_features@[j]).name@ == (
            #[trigger] b.unstable_features@[i]).name@ && a.unstable_features@[j].enabled
                == b.unstable_features@[i].enabled
    &&& forall|i: int|
        0 <= i < a.capabilities@.len() ==> exists|j: int|
            0 <= j < b.capabilities@.len() && (#[trigger] b.capabilities@[j]).key@ == (
            #[trigger] a.capabilities@[i]).key@ && b.capabilities@[j].enabled
                == a.capabilities@[i].enabled
    &&& forall|i: int|
        0 <= i < b.capabilities@.len() ==> exists|j: int|
            0 <= j < a.capabilities@.len() && (#[trigger] a.capabilities@[j]).key@ == (
            #[trigger] b.capabilities@[i]).key@ && a.capabilities@[j].enabled
                == b.capabilities@[i].enabled
}

/// A Matrix spec version, `v<major>.<minor>`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpecVersion {
    /// The major version.
    pub major: u64,
    /// The minor version.
    pub minor: u64,
}

/// What a module's traffic needs beyond the account's HTTP path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransportNeeds {
    /// HTTP requests only, which go over the account's route.
    HttpOnly,
    /// Media that does not travel over the HTTP path, as in a WebRTC call.
    MediaOutsideHttp,
    /// A webview, which makes its own requests.
    Webview,
}

/// What a module needs of the server.
pub enum ServerRequirement {
    /// Client-side event types alone: the server need not support them.
    ClientOnly {
        /// The spec version the types are stable in, if one is released.
        stable_since: Option<SpecVersion>,
    },
    /// A server API.
    Tiered {
        /// The spec version the API is in, if one is released.
        version: Option<SpecVersion>,
        /// The `unstable_features` flag that says the stable API is served
        /// before its spec version is advertised.
        stable_flag: Option<String>,
        /// The `unstable_features` flag that says the unstable API is
        /// served.
        unstable_flag: Option<String>,
    },
}

/// A property of a room's version that a predicate can ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomFeature {
    /// The room version uses extensible events.
    ExtensibleEvents,
    /// The room version gives creators unlimited power (version 12,
    /// MSC4289).
    PrivilegedCreators,
}

/// A module's room check, as data.
pub enum RoomPredicate {
    /// The user may send this message event type.
    CanSend(String),
    /// The user may send this state event type.
    CanSendState(String),
    /// The room's version has the feature.
    RoomVersionFeature(RoomFeature),
    /// The room is a space.
    IsSpace,
    /// The room is encrypted.
    Encrypted,
    /// Every part holds. An empty list holds.
    All(Vec<RoomPredicate>),
    /// At least one part holds. An empty list does not hold.
    Any(Vec<RoomPredicate>),
}

/// A module's declared gate, converted to core types. It holds what
/// [`resolve`] reads: the module's maturity decides only the default of its
/// flag, and its egress needs are put to `kyubi-core::egress`.
pub struct CoreGate {
    /// What the module needs of the server.
    pub server: ServerRequirement,
    /// The `/capabilities` key the module depends on, if any.
    pub capability: Option<String>,
    /// What the module's traffic needs beyond HTTP.
    pub transport: TransportNeeds,
    /// The module's room check, if it has one.
    pub room: Option<RoomPredicate>,
}

/// One entry of the server's `unstable_features`.
pub struct AdvertisedFlag {
    /// The flag's name, as the server spells it.
    pub name: String,
    /// The value the server gives it.
    pub enabled: bool,
}

/// One entry of the server's `/capabilities` response.
pub struct Capability {
    /// The capability's key.
    pub key: String,
    /// Whether the server says the capability is enabled.
    pub enabled: bool,
}

/// What an account's server advertises, and the account's network policy.
pub struct ServerFacts {
    /// The spec versions the server advertises.
    pub versions: Vec<SpecVersion>,
    /// The server's `unstable_features`, in any order.
    pub unstable_features: Vec<AdvertisedFlag>,
    /// The server's capabilities, in any order.
    pub capabilities: Vec<Capability>,
    /// The account's network policy.
    pub policy: NetworkPolicy,
}

/// The power level a room requires for sending one event type.
pub struct SendLevel {
    /// The event type.
    pub event_type: String,
    /// Whether the level is for sending the type as a state event.
    pub state: bool,
    /// The level the room's power levels require.
    pub level: i64,
}

/// The facts of a room that the predicates read.
pub struct RoomFacts {
    /// Whether the room's version gives creators unlimited power (version
    /// 12, MSC4289).
    pub creators_unlimited: bool,
    /// Whether the user is one of the room's creators.
    pub is_creator: bool,
    /// The user's power level by the room's power levels.
    pub power: i64,
    /// The levels required for the event types the module sends.
    pub levels: Vec<SendLevel>,
    /// Whether the room's version uses extensible events.
    pub extensible_events: bool,
    /// Whether the room is encrypted.
    pub encrypted: bool,
    /// Whether the room is a space.
    pub is_space: bool,
}

/// The tier a module runs at on an account's server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServerTier {
    /// The server advertises a spec version that has the feature.
    Spec,
    /// The server advertises the feature's stable flag.
    StableFlag,
    /// The server advertises the unstable flag, or the module is
    /// client-only.
    Unstable,
    /// The server offers none of these.
    Unsupported,
}

/// Why a gate gave its answer: the first check that failed, or the tier.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GateReason {
    /// `features.<id>` is off for the context.
    Flag,
    /// The account's network policy does not allow the module's transport.
    NetworkPolicy,
    /// The server tier is `Unsupported`.
    Server,
    /// The server advertises the module's capability as disabled.
    Capability,
    /// The module's room predicate does not hold in this room.
    Room,
    /// Every check passed, at this tier.
    Active(ServerTier),
}

/// The gate's answer for a context.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    /// Whether the module is active for the context.
    pub active: bool,
    /// The server tier, whatever the other checks say.
    pub tier: ServerTier,
    /// The first check that failed, or the tier.
    pub reason: GateReason,
}

/// Which of a module's two sets of names is meant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameSet {
    /// The stable identifiers.
    Stable,
    /// The unstable identifiers.
    Unstable,
}

/// Which identifiers a module uses at a resolution. For account data the
/// module reads both names exactly when `receives` is set and writes under
/// the names in `sends`. Nothing here asks for an unstable copy to be
/// deleted, at any tier.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IdentifierUse {
    /// Whether the module receives its events, under both names. When unset
    /// its items go to the fallback.
    pub receives: bool,
    /// The names the module sends and writes under, if it sends at all.
    pub sends: Option<NameSet>,
    /// Whether the module copies an unstable account-data value to the
    /// stable name where the stable one is absent.
    pub migrates_unstable: bool,
}

/// Whether two strings are the same. It compares their UTF-8 bytes: under
/// `-V check-api-safety` the pinned Verus panics on a call to `String`'s `==`
/// (verification-ledger.md, 2026-11-29, component 19).
fn same_text(left: &str, right: &str) -> (same: bool)
    ensures
        same == (left@ == right@),
{
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    if left_bytes.len() != right_bytes.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < left_bytes.len()
        invariant
            left_bytes@ == vstd::utf8::encode_utf8(left@),
            right_bytes@ == vstd::utf8::encode_utf8(right@),
            left_bytes@.len() == right_bytes@.len(),
            at <= left_bytes@.len(),
            forall|t: int| 0 <= t < at ==> left_bytes@[t] == right_bytes@[t],
        decreases left_bytes@.len() - at,
    {
        if left_bytes[at] != right_bytes[at] {
            return false;
        }
        at += 1;
    }
    proof {
        // Equal encodings decode to equal strings.
        assert(left_bytes@ =~= right_bytes@);
        vstd::utf8::encode_utf8_decode_utf8(left@);
        vstd::utf8::encode_utf8_decode_utf8(right@);
    }
    true
}

/// Whether the advertised versions contain one at or after `need` (GT-2).
fn has_version(versions: &[SpecVersion], need: SpecVersion) -> (found: bool)
    ensures
        found == spec_has_version(versions@, need),
{
    let mut at: usize = 0;
    while at < versions.len()
        invariant
            at <= versions@.len(),
            forall|i: int| 0 <= i < at ==> !spec_at_or_after(#[trigger] versions@[i], need),
        decreases versions@.len() - at,
    {
        let have = versions[at];
        if have.major > need.major || (have.major == need.major && have.minor >= need.minor) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the flag `name` is advertised as `true` (GT-2).
fn flag_on(flags: &[AdvertisedFlag], name: &str) -> (on: bool)
    ensures
        on == spec_flag_on(flags@, name@),
{
    let mut at: usize = 0;
    while at < flags.len()
        invariant
            at <= flags@.len(),
            forall|i: int|
                0 <= i < at ==> !((#[trigger] flags@[i]).name@ == name@ && flags@[i].enabled),
        decreases flags@.len() - at,
    {
        if flags[at].enabled && same_text(flags[at].name.as_str(), name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the capability `key` is advertised as disabled (GT-1).
fn capability_off(capabilities: &[Capability], key: &str) -> (off: bool)
    ensures
        off == spec_capability_off(capabilities@, key@),
{
    let mut at: usize = 0;
    while at < capabilities.len()
        invariant
            at <= capabilities@.len(),
            forall|i: int|
                0 <= i < at ==> !((#[trigger] capabilities@[i]).key@ == key@
                    && !capabilities@[i].enabled),
        decreases capabilities@.len() - at,
    {
        if !capabilities[at].enabled && same_text(capabilities[at].key.as_str(), key) {
            return true;
        }
        at += 1;
    }
    false
}

/// The server tier of a requirement on an account's server (GT-2).
fn tier_of(need: &ServerRequirement, server: &ServerFacts) -> (tier: ServerTier)
    ensures
        tier == spec_tier(*need, *server),
{
    let versions = server.versions.as_slice();
    let flags = server.unstable_features.as_slice();
    match need {
        ServerRequirement::ClientOnly { stable_since } => {
            let in_spec = match stable_since {
                Some(version) => has_version(versions, *version),
                None => false,
            };
            if in_spec {
                ServerTier::Spec
            } else {
                ServerTier::Unstable
            }
        },
        ServerRequirement::Tiered { version, stable_flag, unstable_flag } => {
            let in_spec = match version {
                Some(version) => has_version(versions, *version),
                None => false,
            };
            if in_spec {
                return ServerTier::Spec;
            }
            let stable = match stable_flag {
                Some(name) => flag_on(flags, name.as_str()),
                None => false,
            };
            if stable {
                return ServerTier::StableFlag;
            }
            let unstable = match unstable_flag {
                Some(name) => flag_on(flags, name.as_str()),
                None => false,
            };
            if unstable {
                ServerTier::Unstable
            } else {
                ServerTier::Unsupported
            }
        },
    }
}

/// Whether the user can send `event_type`, as a state event or a message
/// event (GT-6).
fn can_send(room: &RoomFacts, event_type: &str, state: bool) -> (can: bool)
    ensures
        can == spec_can_send(*room, event_type@, state),
{
    if room.creators_unlimited && room.is_creator {
        return true;
    }
    let levels = room.levels.as_slice();
    let mut found = false;
    let mut at: usize = 0;
    while at < levels.len()
        invariant
            !(room.creators_unlimited && room.is_creator),
            levels@ == room.levels@,
            at <= levels@.len(),
            found <==> exists|i: int|
                0 <= i < at && spec_level_for(#[trigger] levels@[i], event_type@, state),
            forall|i: int|
                0 <= i < at && spec_level_for(#[trigger] levels@[i], event_type@, state)
                    ==> room.power >= levels@[i].level,
        decreases levels@.len() - at,
    {
        if levels[at].state == state && same_text(levels[at].event_type.as_str(), event_type) {
            if room.power < levels[at].level {
                // A listed level the user does not reach.
                assert(spec_level_for(room.levels@[at as int], event_type@, state));
                return false;
            }
            assert(spec_level_for(levels@[at as int], event_type@, state));
            found = true;
        }
        at += 1;
    }
    found
}

/// Whether a room predicate holds over the room's facts (GT-6).
fn predicate_holds(predicate: &RoomPredicate, room: &RoomFacts) -> (holds: bool)
    ensures
        holds == spec_predicate(*predicate, *room),
    decreases predicate,
{
    match predicate {
        RoomPredicate::CanSend(event_type) => can_send(room, event_type.as_str(), false),
        RoomPredicate::CanSendState(event_type) => can_send(room, event_type.as_str(), true),
        RoomPredicate::RoomVersionFeature(feature) => match feature {
            RoomFeature::ExtensibleEvents => room.extensible_events,
            RoomFeature::PrivilegedCreators => room.creators_unlimited,
        },
        RoomPredicate::IsSpace => room.is_space,
        RoomPredicate::Encrypted => room.encrypted,
        RoomPredicate::All(parts) => {
            let list = parts.as_slice();
            let mut at: usize = 0;
            while at < list.len()
                invariant
                    predicate is All,
                    predicate->All_0 == *parts,
                    list@ == parts@,
                    at <= list@.len(),
                    forall|i: int| 0 <= i < at ==> spec_predicate(#[trigger] parts[i], *room),
                decreases list@.len() - at,
            {
                proof {
                    reveal_with_fuel(spec_predicate, 2);
                    // A part of a predicate is smaller than the predicate.
                    assert(list@[at as int] == parts[at as int]);
                    vstd::std_specs::vec::axiom_vec_index_decreases(*parts, at as int);
                }
                if !predicate_holds(&list[at], room) {
                    assert(!spec_predicate(parts[at as int], *room));
                    return false;
                }
                at += 1;
            }
            true
        },
        RoomPredicate::Any(parts) => {
            let list = parts.as_slice();
            let mut at: usize = 0;
            while at < list.len()
                invariant
                    predicate is Any,
                    predicate->Any_0 == *parts,
                    list@ == parts@,
                    at <= list@.len(),
                    forall|i: int| 0 <= i < at ==> !spec_predicate(#[trigger] parts[i], *room),
                decreases list@.len() - at,
            {
                proof {
                    reveal_with_fuel(spec_predicate, 2);
                    assert(list@[at as int] == parts[at as int]);
                    vstd::std_specs::vec::axiom_vec_index_decreases(*parts, at as int);
                }
                if predicate_holds(&list[at], room) {
                    assert(spec_predicate(parts[at as int], *room));
                    return true;
                }
                at += 1;
            }
            false
        },
    }
}

/// Decides whether a feature module is active for a context: an account,
/// or an account and a room when `room` is given.
///
/// - GT-1: active exactly when the flag is on, the module's transport is
///   allowed by the account's network policy, the server tier is not
///   `Unsupported`, the capability the module names is not advertised as
///   disabled and, for a room context, the room predicate holds.
/// - GT-2: the tier follows the order `Spec`, `StableFlag`, `Unstable`,
///   `Unsupported`, whatever the other checks say.
/// - GT-3: a module whose transport is not `HttpOnly` is never active for a
///   `tor` or `tor-external` account.
/// - GT-4: the reason is the first check that failed, in the order flag,
///   network policy, server, capability, room, or the tier.
/// - GT-5: the function has no precondition, never panics, and its answer
///   depends only on its arguments, not on the order of the server's flags,
///   capabilities and versions (`lemma_gt5_order_independent`).
/// - GT-6: the room predicate is evaluated over `room` alone.
pub fn resolve(gate: &CoreGate, flag: bool, server: &ServerFacts, room: Option<&RoomFacts>) -> (r:
    Resolution)
    ensures
        r == spec_resolve(*gate, flag, *server, room),
        // GT-1. The conjunction of the checks.
        r.active <==> flag && spec_transport_allowed(gate.transport, server.policy) && !(
        r.tier is Unsupported) && !spec_capability_blocks(*gate, *server) && !spec_room_blocks(
            *gate,
            room,
        ),
        // GT-2. The tier is the server tier.
        r.tier == spec_tier(gate.server, *server),
        // GT-3. No transport beyond HTTP on a Tor account.
        !(gate.transport is HttpOnly) && (server.policy is Tor || server.policy is TorExternal)
            ==> !r.active,
        // GT-1. Nothing is active with its flag off.
        !flag ==> !r.active && r.reason is Flag,
        // GT-4. The reason is the tier exactly when the module is active.
        r.active <==> r.reason == GateReason::Active(r.tier),
        // GT-1, GT-6. Without a room, or without a predicate, the room
        // check cannot fail.
        room is None || gate.room is None ==> !(r.reason is Room),
{
    let tier = tier_of(&gate.server, server);
    let transport_ok = match gate.transport {
        TransportNeeds::HttpOnly => true,
        TransportNeeds::MediaOutsideHttp
        | TransportNeeds::Webview => !matches!(
            server.policy,
            NetworkPolicy::Tor | NetworkPolicy::TorExternal
        ),
    };
    let reason = if !flag {
        GateReason::Flag
    } else if !transport_ok {
        GateReason::NetworkPolicy
    } else if matches!(tier, ServerTier::Unsupported) {
        GateReason::Server
    } else if capability_blocks(gate, server) {
        GateReason::Capability
    } else if room_blocks(gate, room) {
        GateReason::Room
    } else {
        GateReason::Active(tier)
    };
    Resolution { active: matches!(reason, GateReason::Active(_)), tier, reason }
}

/// Whether the gate names a capability the server advertises as disabled
/// (GT-1).
fn capability_blocks(gate: &CoreGate, server: &ServerFacts) -> (blocks: bool)
    ensures
        blocks == spec_capability_blocks(*gate, *server),
{
    match &gate.capability {
        Some(key) => capability_off(server.capabilities.as_slice(), key.as_str()),
        None => false,
    }
}

/// Whether, for a room context, the gate's room predicate fails (GT-1).
fn room_blocks(gate: &CoreGate, room: Option<&RoomFacts>) -> (blocks: bool)
    ensures
        blocks == spec_room_blocks(*gate, room),
{
    match room {
        Some(facts) => match &gate.room {
            Some(predicate) => !predicate_holds(predicate, facts),
            None => false,
        },
        None => false,
    }
}

/// Decides which identifiers a module uses at a resolution.
///
/// GT-7: an inactive module, and one at `Unsupported`, receives and sends
/// nothing and leaves its account data untouched. An active module receives
/// both names. It sends the stable names at `Spec` and `StableFlag`, where
/// it also migrates unstable account data, and the unstable names at
/// `Unstable`. No answer asks for an unstable copy to be deleted. The
/// function has no precondition and never panics.
pub fn identifier_use(resolution: Resolution) -> (r: IdentifierUse)
    ensures
        r == spec_identifier_use(resolution),
        // GT-7. Nothing when inactive or unsupported.
        !resolution.active || resolution.tier is Unsupported <==> !r.receives,
        !r.receives ==> r.sends is None && !r.migrates_unstable,
        // GT-7. Stable at Spec and StableFlag, unstable at Unstable.
        resolution.active && (resolution.tier is Spec || resolution.tier is StableFlag) <==> r.sends
            == Some(NameSet::Stable),
        resolution.active && resolution.tier is Unstable <==> r.sends == Some(NameSet::Unstable),
        // GT-7. Migration only where the stable name is written.
        r.migrates_unstable <==> r.sends == Some(NameSet::Stable),
{
    if !resolution.active {
        return IdentifierUse { receives: false, sends: None, migrates_unstable: false };
    }
    match resolution.tier {
        ServerTier::Spec | ServerTier::StableFlag => IdentifierUse {
            receives: true,
            sends: Some(NameSet::Stable),
            migrates_unstable: true,
        },
        ServerTier::Unstable => IdentifierUse {
            receives: true,
            sends: Some(NameSet::Unstable),
            migrates_unstable: false,
        },
        ServerTier::Unsupported => IdentifierUse {
            receives: false,
            sends: None,
            migrates_unstable: false,
        },
    }
}

/// GT-1. Conjunction: the gate is active exactly when the flag is on, the
/// transport is allowed by the network policy, the tier is not `Unsupported`,
/// the named capability is not advertised as disabled, and, for a room
/// context with a predicate, the predicate holds.
pub proof fn lemma_gt1_conjunction(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    room: Option<&RoomFacts>,
    name: Seq<char>,
)
    ensures
        spec_resolve(gate, flag, server, room).active <==> flag && spec_transport_allowed(
            gate.transport,
            server.policy,
        ) && !(spec_tier(gate.server, server) is Unsupported) && !(gate.capability matches Some(key)
            && spec_capability_off(server.capabilities@, key@)) && !(room matches Some(facts)
            && gate.room matches Some(predicate) && !spec_predicate(predicate, *facts)),
        spec_capability_off(server.capabilities@, name) <==> exists|i: int|
            0 <= i < server.capabilities@.len() && (#[trigger] server.capabilities@[i]).key@ == name
                && !server.capabilities@[i].enabled,
{
}

/// GT-2. Tier: `Spec` if the advertised versions contain one at or after the
/// required one; otherwise `StableFlag` if the stable flag is advertised as
/// `true`; otherwise `Unstable` if the unstable flag is advertised as `true`
/// or the module is client-only; otherwise `Unsupported`. A flag advertised
/// as `false` counts as absent.
pub proof fn lemma_gt2_tier(need: ServerRequirement, server: ServerFacts, name: Seq<char>)
    ensures
        spec_tier(need, server) is Spec <==> exists|i: int|
            0 <= i < server.versions@.len() && (spec_required_version(need) matches Some(version)
                && ((#[trigger] server.versions@[i]).major > version.major || (
            server.versions@[i].major == version.major && server.versions@[i].minor
                >= version.minor))),
        spec_tier(need, server) is StableFlag <==> !(spec_tier(need, server) is Spec)
            && spec_stable_flag_on(need, server.unstable_features@),
        spec_tier(need, server) is Unstable <==> !(spec_tier(need, server) is Spec)
            && !spec_stable_flag_on(need, server.unstable_features@) && (need is ClientOnly
            || spec_unstable_flag_on(need, server.unstable_features@)),
        spec_tier(need, server) is Unsupported <==> !(spec_tier(need, server) is Spec)
            && !spec_stable_flag_on(need, server.unstable_features@) && !(need is ClientOnly)
            && !spec_unstable_flag_on(need, server.unstable_features@),
        // The version and the flags a requirement names.
        spec_required_version(need) == (match need {
            ServerRequirement::ClientOnly { stable_since } => stable_since,
            ServerRequirement::Tiered { version, .. } => version,
        }),
        spec_stable_flag_on(need, server.unstable_features@) <==> (
        need matches ServerRequirement::Tiered { stable_flag: Some(flag), .. } && spec_flag_on(
            server.unstable_features@,
            flag@,
        )),
        spec_unstable_flag_on(need, server.unstable_features@) <==> (
        need matches ServerRequirement::Tiered { unstable_flag: Some(flag), .. } && spec_flag_on(
            server.unstable_features@,
            flag@,
        )),
        // A flag counts exactly when an entry gives it as `true`.
        spec_flag_on(server.unstable_features@, name) <==> exists|i: int|
            0 <= i < server.unstable_features@.len() && (
            #[trigger] server.unstable_features@[i]).name@ == name
                && server.unstable_features@[i].enabled,
{
}

/// GT-3. Network policy: a module whose transport is not `HttpOnly` is never
/// active for an account whose network policy is `tor` or `tor-external`,
/// and that is the only case `transport_allowed` refuses.
pub proof fn lemma_gt3_no_transport_beyond_http_over_tor(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    room: Option<&RoomFacts>,
)
    ensures
        spec_transport_allowed(gate.transport, server.policy) <==> !((
        gate.transport is MediaOutsideHttp || gate.transport is Webview) && (server.policy is Tor
            || server.policy is TorExternal)),
        !(gate.transport is HttpOnly) && (server.policy is Tor || server.policy is TorExternal)
            ==> !spec_resolve(gate, flag, server, room).active,
{
}

/// GT-4. Reason: the reason names the first check that failed, in the order
/// flag, network policy, server, capability, room, and the tier exactly when
/// the module is active.
pub proof fn lemma_gt4_reason_is_first_failed_check(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    room: Option<&RoomFacts>,
)
    ensures
        ({
            let r = spec_resolve(gate, flag, server, room);
            let transport = spec_transport_allowed(gate.transport, server.policy);
            let supported = !(spec_tier(gate.server, server) is Unsupported);
            let capability = !spec_capability_blocks(gate, server);
            &&& r.tier == spec_tier(gate.server, server)
            &&& r.reason is Flag <==> !flag
            &&& r.reason is NetworkPolicy <==> flag && !transport
            &&& r.reason is Server <==> flag && transport && !supported
            &&& r.reason is Capability <==> flag && transport && supported && !capability
            &&& r.reason is Room <==> flag && transport && supported && capability
                && spec_room_blocks(gate, room)
            &&& r.active <==> r.reason == GateReason::Active(r.tier)
            &&& r.active <==> r.reason is Active
        }),
{
}

/// GT-1, GT-4. The room predicate is the last check: without a room, a module
/// is active exactly when the checks before it pass, and that is exactly when
/// it is, in any room, active or stopped by the room predicate alone.
pub proof fn lemma_gt4_the_room_check_is_last(
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    facts: &RoomFacts,
)
    ensures
        ({
            let there = spec_resolve(gate, flag, server, Some(facts));
            let whole = spec_resolve(gate, flag, server, None);
            let checks = flag && spec_transport_allowed(gate.transport, server.policy) && !(
            spec_tier(gate.server, server) is Unsupported) && !spec_capability_blocks(gate, server);
            &&& whole.active <==> checks
            &&& there.active || there.reason is Room <==> checks
        }),
{
}

/// GT-5. Determinism: the answer does not depend on the order of the
/// entries in the server's versions, `unstable_features` and capabilities,
/// nor on an entry being listed twice.
pub proof fn lemma_gt5_order_independent(
    gate: CoreGate,
    flag: bool,
    a: ServerFacts,
    b: ServerFacts,
    room: Option<&RoomFacts>,
)
    requires
        spec_same_facts(a, b),
    ensures
        spec_tier(gate.server, a) == spec_tier(gate.server, b),
        spec_resolve(gate, flag, a, room) == spec_resolve(gate, flag, b, room),
{
}

/// GT-6. Room predicates: what each predicate reads. `CanSend` and
/// `CanSendState` hold for a creator of a room whose version gives creators
/// unlimited power, and for anyone else exactly when a level is listed for
/// the type and the user's power level reaches every level listed for it.
/// `IsSpace`, `Encrypted` and `RoomVersionFeature` read the matching fact.
/// `All` is conjunction and `Any` is disjunction.
pub proof fn lemma_gt6_room_predicates(
    room: RoomFacts,
    event_type: String,
    name: Seq<char>,
    state: bool,
    parts: Vec<RoomPredicate>,
)
    ensures
        spec_predicate(RoomPredicate::CanSend(event_type), room) <==> spec_can_send(
            room,
            event_type@,
            false,
        ),
        spec_predicate(RoomPredicate::CanSendState(event_type), room) <==> spec_can_send(
            room,
            event_type@,
            true,
        ),
        room.creators_unlimited && room.is_creator ==> spec_can_send(room, name, state),
        !(room.creators_unlimited && room.is_creator) ==> (spec_can_send(room, name, state) <==> (
        exists|i: int|
            0 <= i < room.levels@.len() && (#[trigger] room.levels@[i]).event_type@ == name
                && room.levels@[i].state == state) && (forall|i: int|
            0 <= i < room.levels@.len() && (#[trigger] room.levels@[i]).event_type@ == name
                && room.levels@[i].state == state ==> room.power >= room.levels@[i].level)),
        spec_predicate(RoomPredicate::IsSpace, room) <==> room.is_space,
        spec_predicate(RoomPredicate::Encrypted, room) <==> room.encrypted,
        spec_predicate(RoomPredicate::RoomVersionFeature(RoomFeature::ExtensibleEvents), room)
            <==> room.extensible_events,
        spec_predicate(RoomPredicate::RoomVersionFeature(RoomFeature::PrivilegedCreators), room)
            <==> room.creators_unlimited,
        spec_predicate(RoomPredicate::All(parts), room) <==> forall|i: int|
            0 <= i < parts.len() ==> spec_predicate(#[trigger] parts[i], room),
        spec_predicate(RoomPredicate::Any(parts), room) <==> exists|i: int|
            0 <= i < parts.len() && spec_predicate(#[trigger] parts[i], room),
        parts.len() == 0 ==> spec_predicate(RoomPredicate::All(parts), room) && !spec_predicate(
            RoomPredicate::Any(parts),
            room,
        ),
{
    let all = RoomPredicate::All(parts);
    let any = RoomPredicate::Any(parts);
    // One clause at a time: each unfolds the predicate once.
    assert(spec_predicate(all, room) <==> forall|i: int|
        0 <= i < parts.len() ==> spec_predicate(#[trigger] parts[i], room)) by {
        reveal_with_fuel(spec_predicate, 2);
        assert(all->All_0 == parts);
    }
    assert(spec_predicate(any, room) <==> exists|i: int|
        0 <= i < parts.len() && spec_predicate(#[trigger] parts[i], room)) by {
        reveal_with_fuel(spec_predicate, 2);
        assert(any->Any_0 == parts);
        if spec_predicate(any, room) {
            let i = choose|i: int|
                0 <= i < any->Any_0.len() && spec_predicate(#[trigger] any->Any_0[i], room);
            assert(0 <= i < parts.len() && spec_predicate(parts[i], room));
        }
        if exists|i: int| 0 <= i < parts.len() && spec_predicate(#[trigger] parts[i], room) {
            let i = choose|i: int|
                0 <= i < parts.len() && spec_predicate(#[trigger] parts[i], room);
            assert(spec_predicate(any->Any_0[i], room));
        }
    }
}

/// GT-7. Identifiers from the tier: the stable set for `Spec` and
/// `StableFlag`, the unstable set for `Unstable`, and none when the module
/// is inactive or the tier is `Unsupported`. Account data follows the same
/// table: both names are read whenever the module receives, the written name
/// is the sent one, and unstable data is migrated only where the stable name
/// is written.
pub proof fn lemma_gt7_identifiers_from_the_tier(resolution: Resolution)
    ensures
        !resolution.active || resolution.tier is Unsupported ==> spec_identifier_use(resolution)
            == (IdentifierUse { receives: false, sends: None, migrates_unstable: false }),
        resolution.active && (resolution.tier is Spec || resolution.tier is StableFlag)
            ==> spec_identifier_use(resolution) == (IdentifierUse {
            receives: true,
            sends: Some(NameSet::Stable),
            migrates_unstable: true,
        }),
        resolution.active && resolution.tier is Unstable ==> spec_identifier_use(resolution) == (
        IdentifierUse { receives: true, sends: Some(NameSet::Unstable), migrates_unstable: false }),
{
}

} // verus!
