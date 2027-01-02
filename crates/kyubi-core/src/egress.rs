// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The egress route: whether a request may leave the machine, and by which
//! route (D16).
//!
//! Component 13 of [verification.md](../../../docs/verification.md), "The
//! egress route", properties EG-1 to EG-15 and EG-29. The shell converts a
//! request into plain data: the account's [`NetworkPolicy`], the [`Destination`] class, the
//! [`Transport`], the [`Stage`], whether the request follows an explicit user
//! action, and the [`EgressSettings`] in force. It calls [`route`] and carries
//! out the answer. `kyubi-net` takes the [`EgressPermit`] by value and reads
//! the route and the address family from [`EgressPermit::facts`], never from
//! a second argument.
//!
//! EG-8 is a fact about [`route`]'s signature: the policy is a required
//! argument, so no request can be put to the decision before the account has
//! one.
//!
//! The submodule `redirect` holds the section's "Redirect hops", properties
//! EG-16 to EG-20 with EG-25 and EG-26: [`redirect_hop`] says whether a
//! client follows a redirect, under the permit it was built with.
//!
//! The submodule `link` holds the section's "Link actions", properties LA-1
//! to LA-7: [`link_action`] says what a click on a link does. The submodule
//! `open` holds LA-8 to LA-12: [`link_opens`] says what a Matrix link
//! opens, and [`link_action_for`] what a click does in a panel whose
//! network policy the shell may not know.
//!
//! The submodule `slots` holds the section's "Isolated slots", EG-21:
//! [`isolated_slot`] says which isolated slot a third party's request takes
//! over Tor. The submodule `ice` holds "ICE servers", EG-22: [`ice_kept`]
//! says which ICE server URIs a calls module hands to libwebrtc. The
//! submodule `media` holds "Previews and media", EG-23, EG-24 and EG-27:
//! [`preview_requested`] says whether a URL preview is asked of the
//! homeserver, [`media_loads`] whether one media item is fetched, and
//! [`own_media_server`] whether an item's server is the account's own.
//!
//! The submodule `preview` holds a component of its own, 82, "Image
//! previews", properties PI-1 to PI-10: [`preview_fetch`] says which file an
//! image message's preview is made from, [`preview_limit`] how large that
//! file may be, and [`preview_over`] what the preview is when it is larger.
use vstd::prelude::*;

mod ice;
mod link;
mod media;
mod open;
mod preview;
mod redirect;
mod slots;

pub use ice::{IceUri, ice_keeps, ice_kept};
pub use link::{LinkAction, LinkFacts, LinkModel, link_action};
#[cfg(verus_only)]
pub(crate) use link::{file, ftp, lemma_la5_words_are_their_ascii_bytes, magnet, mailto};
pub(crate) use link::{is_file, is_ftp, is_magnet, is_mailto};
#[cfg(verus_only)]
pub use link::{
    lemma_la6_confirm_agrees_with_the_route, lemma_la7_the_answer_is_a_function_of_the_link,
    spec_link_action,
};
pub use media::{
    LinkLookUp, MediaItem, MediaKind, link_looked_up, media_loads, own_media_server,
    preview_requested,
};
pub use open::{
    HeldRoom, LinkOpens, LinkShows, PanelPolicy, link_action_for, link_opens, link_shows,
};
pub use preview::{
    PREVIEW_AUTO_BYTES, PREVIEW_CLICK_BYTES, PreviewFetch, PreviewFile, PreviewImage, PreviewOver,
    SenderThumbnail, preview_fetch, preview_limit, preview_over,
};
pub use redirect::{HopAnswer, HopRefusals, MAX_REDIRECT_HOPS, redirect_hop};
pub use slots::{HeldSlot, SlotChoice, isolated_slot};

verus! {

/// Whether `policy` sends the account's traffic through Tor: `tor` or
/// `tor-external`.
pub closed spec fn tor_policy(policy: NetworkPolicy) -> bool {
    policy is Tor || policy is TorExternal
}

/// EG-9. Whether a destination is the operating system asked for a
/// certificate revocation or issuer fetch (inventory row 8).
pub closed spec fn revocation_fetch(dest: Destination) -> bool {
    dest == Destination::OperatingSystem(OsFetch::Revocation)
}

/// EG-2, EG-3, EG-6, EG-7, EG-9, EG-11, EG-12, EG-14, EG-29. Every rule a request
/// can fail, one flag for each, set exactly when its rule fails. The rules are
/// independent: a request that fails several has several flags set (EG-10).
pub closed spec fn spec_denial(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
) -> Denial {
    Denial {
        tor_udp: tor_policy(policy) && transport is Udp,
        third_party_off: dest is ThirdParty && !settings.third_party_on,
        no_user_action: dest is ThirdParty && !user_action,
        proxy_udp: policy is Proxy && transport is Udp,
        require_tor: settings.require_tor && !tor_policy(policy),
        tor_operating_system: tor_policy(policy) && dest is OperatingSystem,
        proxy_revocation: policy is Proxy && revocation_fetch(dest),
        ipv4_only_revocation: policy is Direct && settings.ipv4_only && revocation_fetch(dest),
        direct_udp: policy is Direct && transport is Udp && !(dest is ThirdParty),
        onboarding_destination: stage is Onboarding && (dest is OtherHomeserver
            || dest is ThirdParty),
        onboarding_udp: stage is Onboarding && transport is Udp,
    }
}

/// Whether `denial` names at least one failed rule.
pub closed spec fn denies(denial: Denial) -> bool {
    denial.tor_udp || denial.third_party_off || denial.no_user_action || denial.proxy_udp
        || denial.require_tor || denial.tor_operating_system || denial.proxy_revocation
        || denial.ipv4_only_revocation || denial.direct_udp || denial.onboarding_destination
        || denial.onboarding_udp
}

/// EG-10. A request is allowed exactly when it fails no rule of
/// [`spec_denial`]. verification.md states only the denials; that nothing else
/// is denied is this function's reading.
pub closed spec fn spec_allowed(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
) -> bool {
    !denies(spec_denial(policy, dest, transport, stage, user_action, settings))
}

/// EG-4, EG-5, EG-12. The Tor slot of a destination at a stage: a third party
/// gets a slot of its own; anything else gets the throwaway slot during
/// onboarding and the account's slot afterwards. Another homeserver is reached
/// through the account's own, so it shares the account's slot (inventory row
/// 29).
pub closed spec fn spec_slot(dest: Destination, stage: Stage) -> Slot {
    if dest is ThirdParty {
        Slot::PerDestination
    } else if stage is Onboarding {
        Slot::Throwaway
    } else {
        Slot::Account
    }
}

/// EG-1, EG-6. The route of a policy: Tor for `tor` and `tor-external`, the
/// user's proxy for `proxy`, direct for `direct`. A `proxy` permit never says
/// `Direct`, whatever the transport and destination.
pub closed spec fn spec_route(policy: NetworkPolicy, dest: Destination, stage: Stage) -> Route {
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => Route::Tor(spec_slot(dest, stage)),
        NetworkPolicy::Proxy => Route::UserProxy,
        NetworkPolicy::Direct => Route::Direct,
    }
}

/// EG-6. Whether the traffic a permit allows misses the user's proxy: under
/// `proxy`, a request the operating system carries out (inventory rows 5, 9
/// and 15). EG-9 leaves a `proxy` account only the browser among the
/// operating system's fetches. A `proxy` account gets no permit for UDP at
/// all (D48), so the transport plays no part.
pub closed spec fn spec_bypasses_proxy(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
) -> bool {
    policy is Proxy && dest is OperatingSystem
}

/// EG-15. The address family of a permit: IPv4 alone under `direct` with
/// `network.connections.ipv4_only` on, and any family in every other case. `tor`,
/// `tor-external` and `proxy` connect only to their configured endpoint, so
/// the setting says nothing about them.
pub closed spec fn spec_family(policy: NetworkPolicy, ipv4_only: bool) -> AddressFamily {
    if policy is Direct && ipv4_only {
        AddressFamily::Ipv4
    } else {
        AddressFamily::Any
    }
}

/// The facts of the permit an allowed request gets: the request as asked, its
/// route, whether it bypasses the proxy, and its address family. Of the
/// settings only `ipv4_only`, the resolved `network.connections.ipv4_only`, is
/// read, and only for the family (EG-15). The other settings and the user
/// action decide whether a permit is issued, never what it says. That setting
/// also decides whether a revocation fetch gets a permit at all (EG-29).
pub closed spec fn spec_permit(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    ipv4_only: bool,
) -> PermitFacts {
    PermitFacts {
        policy,
        dest,
        transport,
        stage,
        route: spec_route(policy, dest, stage),
        bypasses_proxy: spec_bypasses_proxy(policy, dest, transport),
        family: spec_family(policy, ipv4_only),
    }
}

/// EG-13. What every [`EgressPermit`] satisfies: the request it records fails
/// none of the rules that depend only on the policy, destination, transport
/// and stage (EG-2, EG-6, EG-9, EG-12, EG-14), and its route and proxy flag
/// are the ones those facts give (EG-1, EG-4, EG-5, EG-6, EG-12). EG-15: only
/// a `direct` permit is bound to IPv4. The setting that binds it is not
/// recorded, so the invariant cannot say which `direct` permits are bound.
/// EG-29: none for a revocation fetch is.
pub closed spec fn permit_safe(facts: PermitFacts) -> bool {
    &&& !(tor_policy(facts.policy) && facts.transport is Udp)
    &&& !(tor_policy(facts.policy) && facts.dest is OperatingSystem)
    &&& !(facts.policy is Proxy && facts.transport is Udp)
    &&& !(facts.policy is Proxy && revocation_fetch(facts.dest))
    &&& !(facts.policy is Direct && facts.transport is Udp && !(facts.dest is ThirdParty))
    &&& !(facts.stage is Onboarding && (facts.dest is OtherHomeserver || facts.dest is ThirdParty))
    &&& !(facts.stage is Onboarding && facts.transport is Udp)
    &&& facts.route == spec_route(facts.policy, facts.dest, facts.stage)
    &&& facts.bypasses_proxy == spec_bypasses_proxy(facts.policy, facts.dest, facts.transport)
    &&& facts.family is Ipv4 ==> facts.policy is Direct
    &&& !(facts.family is Ipv4 && revocation_fetch(facts.dest))
}

/// An account's network policy (glossary). Every account has exactly one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NetworkPolicy {
    /// `tor`: through the embedded `kyubi-tor` helper.
    Tor,
    /// `tor-external`: through the user's own Tor, at a SOCKS endpoint.
    TorExternal,
    /// `proxy`: through the proxy the user entered. Not anonymous.
    Proxy,
    /// `direct`: no proxy.
    Direct,
}

/// The class of host a request goes to (D16).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// The account's own homeserver, and the hosts it names during discovery
    /// and login.
    Homeserver,
    /// Another homeserver, reached through the account's own.
    OtherHomeserver,
    /// A third party that kyubi contacts itself for a feature. The class
    /// carries no feature: [`EgressSettings::third_party_on`] is the setting of
    /// whichever feature asks.
    ThirdParty,
    /// The operating system, asked to fetch from the network. The [`OsFetch`]
    /// says what it is asked for.
    OperatingSystem(OsFetch),
}

/// What the operating system is asked to fetch from the network.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OsFetch {
    /// A URL handed to the system browser, which then contacts its host: a
    /// link the user opens, or the OAuth or SSO page at login (inventory rows
    /// 5 and 9).
    Browser,
    /// A certificate revocation or issuer fetch that the platform's
    /// certificate verifier makes on its own while a TLS connection is set up
    /// (inventory row 8).
    Revocation,
}

/// The transport of a request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

/// When a request is made.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// During onboarding, before the account exists: discovery and login.
    Onboarding,
    /// By a running account.
    Account,
}

/// Which Tor credentials a route uses, and so which circuits it shares.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The account's own slot.
    Account,
    /// A slot used for one onboarding attempt and then discarded.
    Throwaway,
    /// A slot of its own for one destination host.
    PerDestination,
}

/// The route a permitted request takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// No proxy.
    Direct,
    /// The proxy the user entered.
    UserProxy,
    /// Tor, on the given slot.
    Tor(Slot),
}

/// The address family the connections of a permitted request may use (EG-15,
/// D43).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AddressFamily {
    /// IPv4 alone: `kyubi-net` binds the client to IPv4, so that nothing
    /// leaves over IPv6 beside a VPN that tunnels only IPv4.
    Ipv4,
    /// Any family: the client is not bound.
    Any,
}

/// The settings in force for the context of a request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EgressSettings {
    /// The resolved setting of the feature that asks, for the context: whether
    /// it may contact its third party. Read only for a
    /// [`Destination::ThirdParty`].
    pub third_party_on: bool,
    /// The resolved `network.tor.required`.
    pub require_tor: bool,
    /// The resolved `network.connections.ipv4_only` (EG-15, D43). It decides the
    /// address family of a `direct` permit, and it denies a `direct` account
    /// the operating system's revocation fetches, which kyubi cannot bind to
    /// IPv4 (EG-29). It changes no other allow or deny answer, and no other
    /// policy reads it.
    pub ipv4_only: bool,
}

/// Why a request may not leave: one flag for each rule, set exactly when the
/// request fails that rule (EG-10). At least one is set in every denial.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Denial {
    /// EG-2. The policy is `tor` or `tor-external` and the transport is UDP.
    pub tor_udp: bool,
    /// EG-3. The destination is a third party and its setting is off.
    pub third_party_off: bool,
    /// EG-11. The destination is a third party and the request follows no
    /// explicit user action.
    pub no_user_action: bool,
    /// EG-6. The policy is `proxy`, the transport is UDP and the destination
    /// is not a third party.
    pub proxy_udp: bool,
    /// EG-7. `network.tor.required` is on and the policy is `direct` or
    /// `proxy`.
    pub require_tor: bool,
    /// EG-9. The policy is `tor` or `tor-external` and the operating system
    /// would do the fetching.
    pub tor_operating_system: bool,
    /// EG-9. The policy is `proxy` and the operating system would make a
    /// revocation fetch.
    pub proxy_revocation: bool,
    /// EG-29. The policy is `direct`, `network.connections.ipv4_only` is on and the
    /// operating system would make a revocation fetch, which could leave over
    /// IPv6.
    pub ipv4_only_revocation: bool,
    /// EG-14. The policy is `direct`, the transport is UDP and the
    /// destination is not a third party.
    pub direct_udp: bool,
    /// EG-12. The request is made during onboarding to another homeserver or
    /// a third party.
    pub onboarding_destination: bool,
    /// EG-12. The request is made during onboarding over UDP.
    pub onboarding_udp: bool,
}

/// What an [`EgressPermit`] records: the request it was issued for, the route
/// that request takes, whether its traffic misses the user's proxy, and the
/// address family its connections may use.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PermitFacts {
    /// The account's network policy.
    pub policy: NetworkPolicy,
    /// The destination class.
    pub dest: Destination,
    /// The transport.
    pub transport: Transport,
    /// The stage.
    pub stage: Stage,
    /// The route `kyubi-net` must use for every connection it makes under the
    /// permit.
    pub route: Route,
    /// Whether the traffic the permit allows misses the user's proxy, so that
    /// the UI can warn: set exactly for a `proxy` account's UDP request and
    /// for one the system browser carries out.
    pub bypasses_proxy: bool,
    /// EG-15. The address family `kyubi-net` must bind the client to:
    /// [`AddressFamily::Ipv4`] exactly for a `direct` permit issued with
    /// `network.connections.ipv4_only` on.
    pub family: AddressFamily,
}

/// The permission to let one request leave by one route. Only [`route`]
/// issues one, it cannot be copied, and `kyubi-net`'s client constructor and
/// request functions take it by value (EG-13).
pub struct EgressPermit {
    /// The request the permit was issued for and its route.
    facts: PermitFacts,
}

impl View for EgressPermit {
    type V = PermitFacts;

    closed spec fn view(&self) -> PermitFacts {
        self.facts
    }
}

impl EgressPermit {
    /// EG-13. The route agrees with the facts the permit records.
    #[verifier::type_invariant]
    spec fn route_agrees_with_facts(self) -> bool {
        permit_safe(self.facts)
    }

    /// The request this permit was issued for, its route, its proxy flag and
    /// its address family.
    ///
    /// EG-13: the facts are the ones [`route`] recorded, and they satisfy the
    /// permit's invariant.
    pub fn facts(&self) -> (facts: PermitFacts)
        ensures
            facts == self@,
            permit_safe(facts),
    {
        proof {
            use_type_invariant(self);
        }
        self.facts
    }
}

/// Whether the policy is `tor` or `tor-external`.
fn over_tor(policy: NetworkPolicy) -> (r: bool)
    ensures
        r == tor_policy(policy),
{
    matches!(policy, NetworkPolicy::Tor | NetworkPolicy::TorExternal)
}

/// The Tor slot of a destination at a stage.
fn slot_for(dest: Destination, stage: Stage) -> (r: Slot)
    ensures
        r == spec_slot(dest, stage),
{
    match dest {
        Destination::ThirdParty => Slot::PerDestination,
        Destination::Homeserver
        | Destination::OtherHomeserver
        | Destination::OperatingSystem(_) => {
            match stage {
                Stage::Onboarding => Slot::Throwaway,
                Stage::Account => Slot::Account,
            }
        },
    }
}

/// Decides whether a request may leave the machine, and by which route.
/// `user_action` says whether the request follows an explicit action of the
/// user's, and `settings` holds the settings in force for the context.
///
/// A request is allowed exactly when it fails none of the rules below, and the
/// permit then records the request, its route, its proxy flag and its address
/// family.
///
/// - EG-1: under `tor` and `tor-external` every permit's route is `Tor`.
/// - EG-2: those policies never get a permit for UDP.
/// - EG-3 and EG-11: a third party needs its setting on and a user action.
/// - EG-4: over Tor a third party gets `Tor(PerDestination)`.
/// - EG-5: over Tor the homeserver gets `Tor(Account)`, and every onboarding
///   request `Tor(Throwaway)`. Another homeserver shares the account's slot.
/// - EG-6: under `proxy` every permit's route is `UserProxy`; no permit is
///   for UDP (D48), and the permit of a request the system browser carries
///   out has `bypasses_proxy` set.
/// - EG-7: with `require_tor`, `direct` and `proxy` get no permit.
/// - EG-8: the policy is a required argument.
/// - EG-9: `tor` and `tor-external` get no permit for the operating system,
///   and `proxy` gets none for a revocation fetch.
/// - EG-29: `direct` with `settings.ipv4_only` on gets none for a revocation
///   fetch either. The browser stays allowed.
/// - EG-10: the function has no precondition, never panics, and its answer
///   depends only on its arguments.
/// - EG-12: onboarding reaches only the homeserver and the operating system,
///   over TCP; a running account never gets `Tor(Throwaway)`.
/// - EG-13: the permit satisfies its invariant.
/// - EG-14: under `direct`, UDP is allowed only for a third party, so never
///   to a homeserver; with EG-3 and EG-11, only for one whose setting is on,
///   after a user action.
/// - EG-15: the permit's address family is `Ipv4` exactly under `direct` with
///   `settings.ipv4_only` on, and `Any` otherwise. The setting changes no
///   allow or deny answer but EG-29's.
///
/// # Errors
///
/// EG-10: a [`Denial`] with one flag set for every rule the request fails, and
/// at least one set.
pub fn route(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
) -> (r: Result<EgressPermit, Denial>)
    ensures
        r is Ok <==> spec_allowed(policy, dest, transport, stage, user_action, settings),
        ({
            let tor = policy is Tor || policy is TorExternal;
            let udp = transport is Udp;
            let third_party = dest is ThirdParty;
            let onboarding = stage is Onboarding;
            let revocation = dest == Destination::OperatingSystem(OsFetch::Revocation);
            // EG-10. Exactly these rules deny, each written over the arguments.
            &&& r is Ok <==> !(tor && udp) && !(third_party && !settings.third_party_on) && !(
            third_party && !user_action) && !(policy is Proxy && udp) && !(settings.require_tor && (
            policy is Direct || policy is Proxy)) && !(tor && dest is OperatingSystem) && !(
            policy is Proxy && revocation) && !(policy is Direct && settings.ipv4_only
                && revocation) && !(policy is Direct && udp && !third_party) && !(onboarding && (
            dest is OtherHomeserver || third_party)) && !(onboarding && udp)
            &&& match r {
                Ok(permit) => {
                    let facts = permit@;
                    &&& facts == spec_permit(
                        policy,
                        dest,
                        transport,
                        stage,
                        settings.ipv4_only,
                    )
                    // EG-13. The permit records the request and satisfies its
                    // invariant.
                    &&& permit_safe(facts)
                    &&& facts.policy == policy
                    &&& facts.dest == dest
                    &&& facts.transport == transport
                    &&& facts.stage == stage
                    // EG-1. Tor is never direct.
                    &&& tor
                        ==> facts.route is Tor
                    // EG-4. A third party is isolated over Tor.
                    &&& tor && third_party ==> facts.route == Route::Tor(
                        Slot::PerDestination,
                    )
                    // EG-5. The account's slot for its homeserver, and for
                    // another homeserver reached through it.
                    &&& tor && !onboarding && (dest is Homeserver || dest is OtherHomeserver)
                        ==> facts.route == Route::Tor(
                        Slot::Account,
                    )
                    // EG-5, EG-12. The throwaway slot for onboarding, and only
                    // then.
                    &&& tor && onboarding ==> facts.route == Route::Tor(Slot::Throwaway)
                    &&& !onboarding ==> facts.route != Route::Tor(
                        Slot::Throwaway,
                    )
                    // EG-6. A proxy account's route is the proxy, and the flag
                    // says when the traffic misses it.
                    &&& policy is Proxy ==> facts.route == Route::UserProxy
                    &&& facts.bypasses_proxy <==> policy is Proxy && dest is OperatingSystem
                    &&& policy is Proxy
                        ==> !udp
                    // EG-9. The operating system is asked only off Tor, and
                    // by a proxy account only for the browser.
                    &&& dest is OperatingSystem ==> !tor && (policy is Proxy ==> dest
                        == Destination::OperatingSystem(
                        OsFetch::Browser,
                    ))
                    // EG-29. Nor by a direct account for a revocation fetch
                    // while its setting keeps it to IPv4.
                    &&& revocation ==> policy is Direct && !settings.ipv4_only
                        && facts.family is Any
                    &&& policy is Direct ==> facts.route
                        == Route::Direct
                    // EG-2, EG-6, EG-14. UDP leaves only for a third party
                    // whose setting is on, after a user action, and never
                    // over Tor or during onboarding.
                    &&& udp ==> third_party && settings.third_party_on && user_action && !tor
                        && !onboarding
                    // EG-15. IPv4 alone exactly under `direct` with the
                    // setting on, and any family otherwise.
                    &&& facts.family is Ipv4 <==> policy is Direct && settings.ipv4_only
                    &&& facts.family is Any <==> !(policy is Direct && settings.ipv4_only)
                },
                Err(denial) => {
                    &&& denial == spec_denial(
                        policy,
                        dest,
                        transport,
                        stage,
                        user_action,
                        settings,
                    )
                    // EG-10. Every rule that failed is listed, and at least
                    // one is.
                    &&& denies(denial)
                    &&& denial.tor_udp || denial.third_party_off || denial.no_user_action
                        || denial.proxy_udp || denial.require_tor || denial.tor_operating_system
                        || denial.proxy_revocation || denial.ipv4_only_revocation
                        || denial.direct_udp || denial.onboarding_destination
                        || denial.onboarding_udp
                    // EG-2.
                    &&& denial.tor_udp <==> tor && udp
                    // EG-3.
                    &&& denial.third_party_off <==> third_party
                        && !settings.third_party_on
                    // EG-11.
                    &&& denial.no_user_action <==> third_party
                        && !user_action
                    // EG-6.
                    &&& denial.proxy_udp <==> policy is Proxy
                        && udp
                    // EG-7.
                    &&& denial.require_tor <==> settings.require_tor && (policy is Direct
                        || policy is Proxy)
                    // EG-9.
                    &&& denial.tor_operating_system <==> tor && dest is OperatingSystem
                    &&& denial.proxy_revocation <==> policy is Proxy
                        && revocation
                    // EG-29.
                    &&& denial.ipv4_only_revocation <==> policy is Direct && settings.ipv4_only
                        && revocation
                    // EG-14.
                    &&& denial.direct_udp <==> policy is Direct && udp
                        && !third_party
                    // EG-12.
                    &&& denial.onboarding_destination <==> onboarding && (dest is OtherHomeserver
                        || third_party)
                    &&& denial.onboarding_udp <==> onboarding && udp
                },
            }
        }),
{
    let tor = over_tor(policy);
    let udp = matches!(transport, Transport::Udp);
    let third_party = matches!(dest, Destination::ThirdParty);
    let other_homeserver = matches!(dest, Destination::OtherHomeserver);
    let operating_system = matches!(dest, Destination::OperatingSystem(_));
    let revocation = matches!(dest, Destination::OperatingSystem(OsFetch::Revocation));
    let onboarding = matches!(stage, Stage::Onboarding);
    let proxy = matches!(policy, NetworkPolicy::Proxy);
    let direct = matches!(policy, NetworkPolicy::Direct);
    let denial = Denial {
        tor_udp: tor && udp,
        third_party_off: third_party && !settings.third_party_on,
        no_user_action: third_party && !user_action,
        proxy_udp: proxy && udp,
        require_tor: settings.require_tor && !tor,
        tor_operating_system: tor && operating_system,
        proxy_revocation: proxy && revocation,
        ipv4_only_revocation: direct && settings.ipv4_only && revocation,
        direct_udp: direct && udp && !third_party,
        onboarding_destination: onboarding && (other_homeserver || third_party),
        onboarding_udp: onboarding && udp,
    };
    if denial.tor_udp || denial.third_party_off || denial.no_user_action || denial.proxy_udp
        || denial.require_tor || denial.tor_operating_system || denial.proxy_revocation
        || denial.ipv4_only_revocation || denial.direct_udp || denial.onboarding_destination
        || denial.onboarding_udp {
        return Err(denial);
    }
    let route = match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => Route::Tor(slot_for(dest, stage)),
        NetworkPolicy::Proxy => Route::UserProxy,
        NetworkPolicy::Direct => Route::Direct,
    };
    let family = if direct && settings.ipv4_only {
        AddressFamily::Ipv4
    } else {
        AddressFamily::Any
    };
    Ok(
        EgressPermit {
            facts: PermitFacts {
                policy,
                dest,
                transport,
                stage,
                route,
                bypasses_proxy: proxy && operating_system,
                family,
            },
        },
    )
}

/// EG-1. Tor is never direct: under `tor` and `tor-external` every permit's
/// route is `Tor`, never `Direct` and never `UserProxy`.
pub proof fn lemma_eg1_tor_never_direct(facts: PermitFacts)
    requires
        permit_safe(facts),
        facts.policy is Tor || facts.policy is TorExternal,
    ensures
        facts.route is Tor,
        !(facts.route is Direct),
        !(facts.route is UserProxy),
{
}

/// EG-2. No UDP over Tor: under `tor` and `tor-external` a UDP request is
/// denied whatever the destination, the stage, the user action and the
/// settings, and the denial says so.
pub proof fn lemma_eg2_no_udp_over_tor(
    policy: NetworkPolicy,
    dest: Destination,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        policy is Tor || policy is TorExternal,
    ensures
        !spec_allowed(policy, dest, Transport::Udp, stage, user_action, settings),
        spec_denial(policy, dest, Transport::Udp, stage, user_action, settings).tor_udp,
{
}

/// EG-2. No permit of a `tor` or `tor-external` account is for UDP.
pub proof fn lemma_eg2_tor_permit_is_tcp(facts: PermitFacts)
    requires
        permit_safe(facts),
        facts.policy is Tor || facts.policy is TorExternal,
    ensures
        facts.transport is Tcp,
{
}

/// EG-3. Third parties only when their setting is on: with the setting off a
/// third-party request is denied under every policy, and the denial says so.
pub proof fn lemma_eg3_third_party_needs_its_setting(
    policy: NetworkPolicy,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        !settings.third_party_on,
    ensures
        !spec_allowed(policy, Destination::ThirdParty, transport, stage, user_action, settings),
        spec_denial(
            policy,
            Destination::ThirdParty,
            transport,
            stage,
            user_action,
            settings,
        ).third_party_off,
{
}

/// EG-4. Isolation per destination over Tor: under `tor` and `tor-external` a
/// permit for a third party has route `Tor(PerDestination)`, never the
/// account's slot.
pub proof fn lemma_eg4_third_party_isolated_over_tor(facts: PermitFacts)
    requires
        permit_safe(facts),
        facts.policy is Tor || facts.policy is TorExternal,
        facts.dest is ThirdParty,
    ensures
        facts.route == Route::Tor(Slot::PerDestination),
{
}

/// EG-5. Over Tor the homeserver's traffic uses the account's slot, another
/// homeserver reached through it shares that slot, and every onboarding
/// request uses the throwaway slot and goes to the homeserver.
pub proof fn lemma_eg5_homeserver_slot_over_tor(facts: PermitFacts)
    requires
        permit_safe(facts),
        facts.policy is Tor || facts.policy is TorExternal,
    ensures
        facts.stage is Account && (facts.dest is Homeserver || facts.dest is OtherHomeserver)
            ==> facts.route == Route::Tor(Slot::Account),
        facts.stage is Onboarding ==> facts.route == Route::Tor(Slot::Throwaway)
            && facts.dest is Homeserver,
{
}

/// EG-6. Proxy accounts: every permit of a `proxy` account has route
/// `UserProxy`, never `Direct`; none is for UDP (D48); and `bypasses_proxy`
/// is set exactly for a permit the operating system carries out, which under
/// `proxy` is the browser alone (EG-9).
pub proof fn lemma_eg6_proxy_never_direct(facts: PermitFacts)
    requires
        permit_safe(facts),
        facts.policy is Proxy,
    ensures
        facts.route == Route::UserProxy,
        !(facts.transport is Udp),
        facts.bypasses_proxy <==> facts.dest is OperatingSystem,
        facts.dest is OperatingSystem ==> facts.dest == Destination::OperatingSystem(
            OsFetch::Browser,
        ),
{
}

/// EG-6. Under `proxy` no UDP request is allowed, whatever its destination
/// and whatever the settings and the user did (D48): calls were a `proxy`
/// account's only use of UDP, and they are never offered to it. No other
/// policy's permit has `bypasses_proxy` set.
pub proof fn lemma_eg6_proxy_gets_no_udp(
    dest: Destination,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        !spec_allowed(NetworkPolicy::Proxy, dest, Transport::Udp, stage, user_action, settings),
        spec_denial(
            NetworkPolicy::Proxy,
            dest,
            Transport::Udp,
            stage,
            user_action,
            settings,
        ).proxy_udp,
        forall|facts: PermitFacts|
            #![trigger permit_safe(facts)]
            permit_safe(facts) && facts.bypasses_proxy ==> facts.policy is Proxy,
{
}

/// EG-7. Require Tor: with `network.tor.required` on, every request of a
/// `direct` or `proxy` account is denied, and the denial says so.
pub proof fn lemma_eg7_require_tor_denies_direct_and_proxy(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        settings.require_tor,
        policy is Direct || policy is Proxy,
    ensures
        !spec_allowed(policy, dest, transport, stage, user_action, settings),
        spec_denial(policy, dest, transport, stage, user_action, settings).require_tor,
{
}

/// EG-9. The operating system: under `tor` and `tor-external` a request that
/// makes the operating system fetch is denied, whatever it is asked to fetch,
/// and the denial says so.
pub proof fn lemma_eg9_tor_never_asks_the_operating_system(
    policy: NetworkPolicy,
    fetch: OsFetch,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        policy is Tor || policy is TorExternal,
    ensures
        !spec_allowed(
            policy,
            Destination::OperatingSystem(fetch),
            transport,
            stage,
            user_action,
            settings,
        ),
        spec_denial(
            policy,
            Destination::OperatingSystem(fetch),
            transport,
            stage,
            user_action,
            settings,
        ).tor_operating_system,
{
}

/// EG-9. Revocation fetches (inventory row 8): a request that makes the
/// operating system fetch revocation or issuer data is denied under `tor`,
/// `tor-external` and `proxy`, whatever the transport, the stage, the user
/// action and the settings, and under `proxy` the denial says so. Only a
/// `direct` account is allowed one, and since EG-29 only while
/// `network.connections.ipv4_only` is off.
pub proof fn lemma_eg9_revocation_fetch_only_under_direct(
    policy: NetworkPolicy,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        ({
            let dest = Destination::OperatingSystem(OsFetch::Revocation);
            &&& !(policy is Direct) ==> !spec_allowed(
                policy,
                dest,
                transport,
                stage,
                user_action,
                settings,
            )
            &&& policy is Proxy ==> spec_denial(
                policy,
                dest,
                transport,
                stage,
                user_action,
                settings,
            ).proxy_revocation
            &&& spec_denial(policy, dest, transport, stage, user_action, settings).proxy_revocation
                <==> policy is Proxy
            &&& spec_allowed(policy, dest, transport, stage, user_action, settings)
                ==> policy is Direct && !settings.ipv4_only
        }),
        forall|dest: Destination|
            #![trigger revocation_fetch(dest)]
            revocation_fetch(dest) <==> dest == Destination::OperatingSystem(OsFetch::Revocation),
{
}

/// EG-9. The decision denies nothing else of the operating system: over TCP a
/// link handed to the browser is allowed under `proxy` and `direct`, and a
/// revocation fetch under `direct` while `network.connections.ipv4_only` is off
/// (EG-29), at both stages, unless `network.tor.required` is on. So the browser
/// stays open to a `proxy` account, as LA-6 needs, and to a `direct` one
/// whatever its IPv4 setting says.
pub proof fn lemma_eg9_browser_is_allowed_off_tor(
    policy: NetworkPolicy,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        policy is Proxy || policy is Direct,
    ensures
        spec_allowed(
            policy,
            Destination::OperatingSystem(OsFetch::Browser),
            Transport::Tcp,
            stage,
            user_action,
            settings,
        ) <==> !settings.require_tor,
        spec_allowed(
            NetworkPolicy::Direct,
            Destination::OperatingSystem(OsFetch::Revocation),
            Transport::Tcp,
            stage,
            user_action,
            settings,
        ) <==> !settings.require_tor && !settings.ipv4_only,
{
}

/// EG-10. A denial lists every rule that failed: each flag is set exactly
/// when its own rule fails, whatever the other rules say, and a request is
/// allowed exactly when no flag is set.
pub proof fn lemma_eg10_denial_lists_every_failed_rule(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        ({
            let denial = spec_denial(policy, dest, transport, stage, user_action, settings);
            let tor = policy is Tor || policy is TorExternal;
            &&& denial.tor_udp <==> tor && transport is Udp
            &&& denial.third_party_off <==> dest is ThirdParty && !settings.third_party_on
            &&& denial.no_user_action <==> dest is ThirdParty && !user_action
            &&& denial.proxy_udp <==> policy is Proxy && transport is Udp
            &&& denial.require_tor <==> settings.require_tor && (policy is Direct
                || policy is Proxy)
            &&& denial.tor_operating_system <==> tor && dest is OperatingSystem
            &&& denial.proxy_revocation <==> policy is Proxy && dest
                == Destination::OperatingSystem(OsFetch::Revocation)
            &&& denial.ipv4_only_revocation <==> policy is Direct && settings.ipv4_only && dest
                == Destination::OperatingSystem(OsFetch::Revocation)
            &&& denial.direct_udp <==> policy is Direct && transport is Udp && !(dest is ThirdParty)
            &&& denial.onboarding_destination <==> stage is Onboarding && (dest is OtherHomeserver
                || dest is ThirdParty)
            &&& denial.onboarding_udp <==> stage is Onboarding && transport is Udp
            &&& spec_allowed(policy, dest, transport, stage, user_action, settings) <==> !(
            denial.tor_udp || denial.third_party_off || denial.no_user_action || denial.proxy_udp
                || denial.require_tor || denial.tor_operating_system || denial.proxy_revocation
                || denial.ipv4_only_revocation || denial.direct_udp || denial.onboarding_destination
                || denial.onboarding_udp)
            &&& denies(denial) <==> !spec_allowed(
                policy,
                dest,
                transport,
                stage,
                user_action,
                settings,
            )
        }),
{
}

/// EG-10. The decision denies nothing else: a TCP request to the account's
/// homeserver is allowed at both stages unless `network.tor.required` is on for
/// a `direct` or `proxy` account, and so is one to another homeserver from a
/// running account.
pub proof fn lemma_eg10_homeserver_tcp_is_allowed(
    policy: NetworkPolicy,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        spec_allowed(policy, Destination::Homeserver, Transport::Tcp, stage, user_action, settings)
            <==> !(settings.require_tor && (policy is Direct || policy is Proxy)),
        spec_allowed(
            policy,
            Destination::OtherHomeserver,
            Transport::Tcp,
            Stage::Account,
            user_action,
            settings,
        ) <==> !(settings.require_tor && (policy is Direct || policy is Proxy)),
{
}

/// EG-11. Third parties only on a user action: without one a third-party
/// request is denied under every policy and whatever its setting says. With
/// EG-3, an allowed third-party request has its setting on and follows a user
/// action.
pub proof fn lemma_eg11_third_party_needs_a_user_action(
    policy: NetworkPolicy,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        !user_action ==> !spec_allowed(
            policy,
            Destination::ThirdParty,
            transport,
            stage,
            user_action,
            settings,
        ) && spec_denial(
            policy,
            Destination::ThirdParty,
            transport,
            stage,
            user_action,
            settings,
        ).no_user_action,
        spec_allowed(policy, Destination::ThirdParty, transport, stage, user_action, settings)
            ==> user_action && settings.third_party_on,
{
}

/// EG-12. The stage: during onboarding, a request to another homeserver or a
/// third party and every UDP request is denied, and a TCP request to the
/// homeserver is decided as at any other stage.
pub proof fn lemma_eg12_onboarding_reaches_only_the_homeserver(
    policy: NetworkPolicy,
    dest: Destination,
    fetch: OsFetch,
    transport: Transport,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        dest is OtherHomeserver || dest is ThirdParty || transport is Udp ==> !spec_allowed(
            policy,
            dest,
            transport,
            Stage::Onboarding,
            user_action,
            settings,
        ),
        dest is OtherHomeserver || dest is ThirdParty ==> spec_denial(
            policy,
            dest,
            transport,
            Stage::Onboarding,
            user_action,
            settings,
        ).onboarding_destination,
        transport is Udp ==> spec_denial(
            policy,
            dest,
            transport,
            Stage::Onboarding,
            user_action,
            settings,
        ).onboarding_udp,
        spec_allowed(
            policy,
            Destination::Homeserver,
            Transport::Tcp,
            Stage::Onboarding,
            user_action,
            settings,
        ) <==> spec_allowed(
            policy,
            Destination::Homeserver,
            Transport::Tcp,
            Stage::Account,
            user_action,
            settings,
        ),
        // The operating system is decided by EG-9 as at any other stage.
        spec_allowed(
            policy,
            Destination::OperatingSystem(fetch),
            Transport::Tcp,
            Stage::Onboarding,
            user_action,
            settings,
        ) <==> spec_allowed(
            policy,
            Destination::OperatingSystem(fetch),
            Transport::Tcp,
            Stage::Account,
            user_action,
            settings,
        ),
{
}

/// EG-12. An onboarding permit is for TCP, to the homeserver or the operating
/// system, and under `tor` and `tor-external` its route is `Tor(Throwaway)`;
/// a running account's permit never has that route.
pub proof fn lemma_eg12_throwaway_slot_only_for_onboarding(facts: PermitFacts)
    requires
        permit_safe(facts),
    ensures
        facts.stage is Onboarding ==> facts.transport is Tcp && (facts.dest is Homeserver
            || facts.dest is OperatingSystem),
        facts.stage is Onboarding && (facts.policy is Tor || facts.policy is TorExternal)
            ==> facts.route == Route::Tor(Slot::Throwaway),
        facts.stage is Account ==> facts.route != Route::Tor(Slot::Throwaway),
        facts.route == Route::Tor(Slot::Throwaway) <==> facts.stage is Onboarding && (
        facts.policy is Tor || facts.policy is TorExternal),
{
}

/// EG-14. Direct accounts: under `direct` a UDP request is allowed only for a
/// third party whose setting is on, after a user action, from a running
/// account. To anything else it is denied, and the denial says so; so no UDP
/// request of a `direct` account reaches a homeserver.
pub proof fn lemma_eg14_direct_udp_only_for_enabled_third_party(
    dest: Destination,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    ensures
        spec_allowed(NetworkPolicy::Direct, dest, Transport::Udp, stage, user_action, settings)
            <==> dest is ThirdParty && settings.third_party_on && user_action && stage is Account
            && !settings.require_tor,
        !(dest is ThirdParty) ==> spec_denial(
            NetworkPolicy::Direct,
            dest,
            Transport::Udp,
            stage,
            user_action,
            settings,
        ).direct_udp,
        !spec_allowed(
            NetworkPolicy::Direct,
            Destination::Homeserver,
            Transport::Udp,
            stage,
            user_action,
            settings,
        ),
        !spec_allowed(
            NetworkPolicy::Direct,
            Destination::OtherHomeserver,
            Transport::Udp,
            stage,
            user_action,
            settings,
        ),
{
}

/// EG-2, EG-6, EG-14. UDP under every policy: a UDP request is allowed only
/// for a third party whose setting is on, after a user action, from a running
/// account whose policy is `direct` (D48 took `proxy` out). So no permit for
/// UDP names a homeserver or the operating system, and none is a Tor or a
/// proxy account's.
pub proof fn lemma_eg14_udp_only_for_a_third_party(
    policy: NetworkPolicy,
    dest: Destination,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
    facts: PermitFacts,
)
    ensures
        spec_allowed(policy, dest, Transport::Udp, stage, user_action, settings)
            <==> dest is ThirdParty && settings.third_party_on && user_action && stage is Account
            && policy is Direct && !settings.require_tor,
        permit_safe(facts) && facts.transport is Udp ==> facts.dest is ThirdParty
            && facts.stage is Account && facts.policy is Direct,
{
}

/// EG-13. The permit is the only route: the permit of an allowed request
/// records that request and satisfies the invariant every [`EgressPermit`]
/// carries.
pub proof fn lemma_eg13_issued_permit_is_safe(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
)
    requires
        spec_allowed(policy, dest, transport, stage, user_action, settings),
    ensures
        permit_safe(spec_permit(policy, dest, transport, stage, settings.ipv4_only)),
        spec_permit(policy, dest, transport, stage, settings.ipv4_only).policy == policy,
        spec_permit(policy, dest, transport, stage, settings.ipv4_only).dest == dest,
        spec_permit(policy, dest, transport, stage, settings.ipv4_only).transport == transport,
        spec_permit(policy, dest, transport, stage, settings.ipv4_only).stage == stage,
{
}

/// EG-13. The invariant is no wider than the decision: facts that satisfy it
/// are the permit of the request they record, issued with
/// `network.connections.ipv4_only` as their address family says, and that request
/// is allowed when its setting is on, it follows a user action and
/// `network.tor.required` is off. Its route is a function of the policy,
/// destination and stage.
pub proof fn lemma_eg13_safe_permit_is_issuable(facts: PermitFacts)
    requires
        permit_safe(facts),
    ensures
        facts == spec_permit(
            facts.policy,
            facts.dest,
            facts.transport,
            facts.stage,
            facts.family is Ipv4,
        ),
        spec_allowed(
            facts.policy,
            facts.dest,
            facts.transport,
            facts.stage,
            true,
            EgressSettings {
                third_party_on: true,
                require_tor: false,
                ipv4_only: facts.family is Ipv4,
            },
        ),
        facts.policy is Direct <==> facts.route is Direct,
        facts.policy is Proxy <==> facts.route is UserProxy,
        facts.policy is Tor || facts.policy is TorExternal <==> facts.route is Tor,
{
}

/// EG-15. IPv4 only: the permit of a request is bound to IPv4 exactly under
/// `direct` with `network.connections.ipv4_only` on, and to no family in every
/// other case: under `tor`, `tor-external` and `proxy` whatever the setting
/// says, and under `direct` with the setting off. The destination, the
/// transport and the stage play no part, and the setting changes the family
/// and nothing else of the permit.
pub proof fn lemma_eg15_ipv4_only_binds_direct_alone(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    ipv4_only: bool,
)
    ensures
        ({
            let facts = spec_permit(policy, dest, transport, stage, ipv4_only);
            &&& facts.family == spec_family(policy, ipv4_only)
            &&& facts.family is Ipv4 <==> policy is Direct && ipv4_only
            &&& facts.family is Any <==> !(policy is Direct && ipv4_only)
            &&& policy is Tor || policy is TorExternal || policy is Proxy ==> facts.family is Any
            &&& policy is Direct ==> (facts.family is Ipv4 <==> ipv4_only)
            &&& spec_permit(policy, dest, transport, stage, !ipv4_only) == PermitFacts {
                family: spec_family(policy, !ipv4_only),
                ..facts
            }
        }),
{
}

/// EG-15. Every permit bound to IPv4 is a `direct` account's, and its route
/// is `Direct`: no permit that goes through Tor or the user's proxy is bound.
pub proof fn lemma_eg15_only_direct_permits_are_bound(facts: PermitFacts)
    requires
        permit_safe(facts),
    ensures
        facts.family is Ipv4 ==> facts.policy is Direct && facts.route is Direct,
        facts.policy is Tor || facts.policy is TorExternal || facts.policy is Proxy
            ==> facts.family is Any,
{
}

/// EG-15, EG-29. The setting changes one allow or deny answer and no other:
/// two settings that differ only in `network.connections.ipv4_only` allow the same
/// requests and deny the others with the same flags, for every request but a
/// `direct` account's revocation fetch.
pub proof fn lemma_eg15_family_changes_no_other_answer(
    policy: NetworkPolicy,
    dest: Destination,
    transport: Transport,
    stage: Stage,
    user_action: bool,
    settings: EgressSettings,
    other: EgressSettings,
)
    requires
        settings.third_party_on == other.third_party_on,
        settings.require_tor == other.require_tor,
        !(policy is Direct) || dest != Destination::OperatingSystem(OsFetch::Revocation),
    ensures
        spec_allowed(policy, dest, transport, stage, user_action, settings) == spec_allowed(
            policy,
            dest,
            transport,
            stage,
            user_action,
            other,
        ),
        spec_denial(policy, dest, transport, stage, user_action, settings) == spec_denial(
            policy,
            dest,
            transport,
            stage,
            user_action,
            other,
        ),
{
}

/// EG-29. Under `network.connections.ipv4_only` a `direct` account is where a
/// `proxy` account is: the operating system fetches no revocation data for
/// it, whatever the transport, the stage, the user action and the other
/// settings, and the denial says so. Turning the setting on sets that flag
/// and no other, and it takes nothing else away: the browser is allowed as
/// before, and so is the homeserver.
pub proof fn lemma_eg29_ipv4_only_denies_the_revocation_fetch(
    transport: Transport,
    stage: Stage,
    user_action: bool,
    third_party_on: bool,
    require_tor: bool,
)
    ensures
        ({
            let policy = NetworkPolicy::Direct;
            let fetch = Destination::OperatingSystem(OsFetch::Revocation);
            let on = EgressSettings { third_party_on, require_tor, ipv4_only: true };
            let off = EgressSettings { third_party_on, require_tor, ipv4_only: false };
            let denied = spec_denial(policy, fetch, transport, stage, user_action, on);
            let before = spec_denial(policy, fetch, transport, stage, user_action, off);
            let browser = Destination::OperatingSystem(OsFetch::Browser);
            let home = Destination::Homeserver;
            &&& !spec_allowed(policy, fetch, transport, stage, user_action, on)
            &&& denied == Denial { ipv4_only_revocation: true, ..before }
            &&& !before.ipv4_only_revocation
            &&& spec_allowed(policy, fetch, Transport::Tcp, stage, user_action, off)
                <==> !require_tor
            &&& spec_allowed(policy, browser, Transport::Tcp, stage, user_action, on)
                <==> !require_tor
            &&& spec_allowed(policy, home, Transport::Tcp, stage, user_action, on) <==> !require_tor
        }),
{
}

} // verus!
