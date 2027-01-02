// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Account policy and accepted URLs: which homeserver and proxy URLs an
//! account accepts, which network policies it may have, whether it may start,
//! and whether kyubi runs on Tails or Whonix.
//!
//! Component 13 of [verification.md](../../../docs/verification.md), "Account
//! policy and accepted URLs", properties NP-1 to NP-10. The shell splits each
//! URL into scheme, host and port with a URL library (EX-5) and passes them as
//! [`UrlParts`]; it reads the marker files and passes what it found as
//! [`EnvFindings`]. It calls [`policy_check`] and [`classify_environment`] and
//! carries out their answers.
//!
//! The system the markers name counts only while
//! `network.tor.detect_environment` is on (NP-9). [`policy_check`] takes the
//! resolved setting beside the classified system and reads a plain system
//! while it is off; [`env_in_force`] gives the same answer to any other code
//! that asks which system kyubi runs on.
//!
//! A port is the one the URL names. The shell passes what the URL library
//! reports and supplies no default: `None` for a URL that names no port. A
//! `tor-external` account's SOCKS URL must name one (NP-8), because kyubi
//! connects to that endpoint itself and no scheme default says where it
//! listens.
//!
//! Schemes and hosts are compared as UTF-8 bytes with `A` to `Z` folded to
//! `a` to `z`, which is ASCII case-insensitive comparison of the strings. A
//! host is read without its trailing dots, so `name.onion.` is the host
//! `name.onion` for every rule but one: NP-10 refuses a homeserver whose
//! host is an onion host written with trailing dots, whatever the policy
//! (D822). Nothing takes the dots off. The other rules still read such a
//! host as an onion host, so none of them grows laxer by it.
//!
//! The submodule `restart` holds the section's "Tor helper restart",
//! properties RS-1 to RS-10: [`restart_step`] says what the supervisor does
//! about each event of the `kyubi-tor` helper, a failed spawn included,
//! [`lease_admission`] what it does with a lease an account takes,
//! [`opening_port`] whether a gate whose delay has run out is still to open,
//! and [`helper_needed`] whether there is to be a helper at all.
use crate::egress::NetworkPolicy;
use vstd::prelude::*;

mod restart;

pub use restart::{
    BACKOFF_MAX_SECS, BACKOFF_STEPS, Command, EXIT_LIMIT, EXIT_WINDOW_SECS, ExitRecord,
    GATE_ROUND_LIMIT, GateOpening, HELPER_OUTDATED_WINDOW_SECS, HelperEvent, LeaseAdmission, Phase,
    SupervisorModel, SupervisorState, helper_needed, lease_admission, opening_port, restart_step,
    schedule_opening,
};

verus! {

/// A byte with `A` to `Z` folded to `a` to `z`. Every other byte is itself.
pub closed spec fn fold(byte: u8) -> u8 {
    if 0x41 <= byte <= 0x5a {
        (byte + 0x20) as u8
    } else {
        byte
    }
}

/// NP-1. Whether two byte strings are equal ASCII case-insensitively.
pub closed spec fn same_folded(a: Seq<u8>, b: Seq<u8>) -> bool {
    &&& a.len() == b.len()
    &&& forall|i: int|
        #![trigger a[i]]
        #![trigger b[i]]
        0 <= i < a.len() ==> fold(a[i]) == fold(b[i])
}

/// NP-1. Whether `a` ends in `suffix`, compared ASCII case-insensitively.
pub closed spec fn ends_folded(a: Seq<u8>, suffix: Seq<u8>) -> bool {
    &&& a.len() >= suffix.len()
    &&& same_folded(a.subrange(a.len() - suffix.len(), a.len() as int), suffix)
}

/// The bytes of `https`.
pub closed spec fn https() -> Seq<u8> {
    seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8]
}

/// The bytes of `http`.
pub closed spec fn http() -> Seq<u8> {
    seq![0x68u8, 0x74u8, 0x74u8, 0x70u8]
}

/// The bytes of `socks5h`.
pub closed spec fn socks5h() -> Seq<u8> {
    seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8, 0x68u8]
}

/// The bytes of `socks5`.
pub closed spec fn socks5() -> Seq<u8> {
    seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8]
}

/// The bytes of `socks4`.
pub closed spec fn socks4() -> Seq<u8> {
    seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x34u8]
}

/// The bytes of `.onion`.
pub closed spec fn dot_onion() -> Seq<u8> {
    seq![0x2eu8, 0x6fu8, 0x6eu8, 0x69u8, 0x6fu8, 0x6eu8]
}

/// NP-1. A host without its trailing dots: its longest prefix that does not
/// end in `.`. Every rule reads a host in this form.
pub closed spec fn dotless(host: Seq<u8>) -> Seq<u8>
    decreases host.len(),
{
    if host.len() > 0 && host.last() == 0x2eu8 {
        dotless(host.drop_last())
    } else {
        host
    }
}

/// NP-1, NP-2. Whether a host, without its trailing dots, ends in `.onion`.
pub closed spec fn onion_host(host: Seq<u8>) -> bool {
    ends_folded(dotless(host), dot_onion())
}

/// NP-10, EG-28. Whether a host is an onion host written with one or more
/// trailing dots: `name.onion.`, not `name.onion`. Kyubi's rules read it as
/// an onion host, while C tor reads it as an ordinary name for an exit relay
/// (D822), so it is refused rather than read.
pub closed spec fn dotted_onion(host: Seq<u8>) -> bool {
    onion_host(host) && host.last() == 0x2eu8
}

/// NP-1. The port of a URL: the one it names, or else its scheme's default,
/// 443 for `https` and 80 for `http`. A URL of another scheme that names no
/// port has none.
pub closed spec fn spec_port(url: UrlModel) -> Option<u16> {
    match url.port {
        Some(port) => Some(port),
        None => if same_folded(url.scheme, https()) {
            Some(443u16)
        } else if same_folded(url.scheme, http()) {
            Some(80u16)
        } else {
            None
        },
    }
}

/// NP-1. Whether two URLs name the same server: equal schemes and hosts,
/// ASCII case-insensitively and without the hosts' trailing dots, and equal
/// ports.
pub closed spec fn same_server(a: UrlModel, b: UrlModel) -> bool {
    &&& same_folded(a.scheme, b.scheme)
    &&& same_folded(dotless(a.host), dotless(b.host))
    &&& spec_port(a) == spec_port(b)
}

/// NP-1, EG-17. Whether two hosts are the same host: equal ASCII
/// case-insensitively, without their trailing dots. It is the comparison of
/// hosts in [`same_server`], and the one the redirect rule tells an isolated
/// slot's host from another host with.
pub closed spec fn same_host(a: Seq<u8>, b: Seq<u8>) -> bool {
    same_folded(dotless(a), dotless(b))
}

/// NP-1. Whether a scheme is one a harness entry may have: `http` or `https`.
pub closed spec fn web_scheme(scheme: Seq<u8>) -> bool {
    same_folded(scheme, http()) || same_folded(scheme, https())
}

/// NP-1. Whether a harness entry accepts a homeserver: the entry's scheme is
/// `http` or `https`, and the two name the same server. An entry of any other
/// scheme accepts nothing.
pub closed spec fn entry_accepts(entry: UrlModel, homeserver: UrlModel) -> bool {
    web_scheme(entry.scheme) && same_server(entry, homeserver)
}

/// NP-1. Whether `homeserver` is one of the harness homeservers.
pub closed spec fn on_harness(homeserver: UrlModel, harness: Seq<UrlModel>) -> bool {
    exists|i: int| 0 <= i < harness.len() && entry_accepts(#[trigger] harness[i], homeserver)
}

/// NP-1. Homeserver URLs. With an empty harness list a homeserver is accepted
/// exactly when its scheme is `https`, or its scheme is `http` and its host
/// ends in `.onion`. With a non-empty list it is accepted exactly when an
/// entry of scheme `http` or `https` names it. This is NP-1's rule alone; the
/// answer of [`policy_check`] accepts a homeserver only when NP-10 does too.
pub closed spec fn spec_homeserver_accepted(homeserver: UrlModel, harness: Seq<UrlModel>) -> bool {
    if harness.len() == 0 {
        same_folded(homeserver.scheme, https()) || (same_folded(homeserver.scheme, http())
            && onion_host(homeserver.host))
    } else {
        on_harness(homeserver, harness)
    }
}

/// NP-3. Whether a policy routes through a proxy URL the user entered:
/// `tor-external` and `proxy`. For `tor` and `direct` no proxy URL is read.
pub closed spec fn needs_proxy(policy: NetworkPolicy) -> bool {
    policy is TorExternal || policy is Proxy
}

/// NP-3. Proxy URLs. `tor-external` accepts only `socks5h`; `proxy` accepts
/// `http`, `https` and `socks5h`.
pub closed spec fn spec_proxy_scheme_accepted(policy: NetworkPolicy, scheme: Seq<u8>) -> bool {
    match policy {
        NetworkPolicy::TorExternal => same_folded(scheme, socks5h()),
        NetworkPolicy::Proxy => same_folded(scheme, http()) || same_folded(scheme, https())
            || same_folded(scheme, socks5h()),
        NetworkPolicy::Tor | NetworkPolicy::Direct => false,
    }
}

/// NP-2, NP-4, NP-5. The policies an account may have: only `tor` and
/// `tor-external` for an onion homeserver or when `network.tor.required` is
/// on, and never `tor` on Tails or Whonix.
pub closed spec fn spec_allowed_policies(
    host: Seq<u8>,
    require_tor: bool,
    env: Environment,
) -> PolicySet {
    let tor_only = onion_host(host) || require_tor;
    PolicySet { tor: env is Plain, tor_external: true, proxy: !tor_only, direct: !tor_only }
}

/// Whether `policy` is in `set`.
pub closed spec fn policy_in(set: PolicySet, policy: NetworkPolicy) -> bool {
    match policy {
        NetworkPolicy::Tor => set.tor,
        NetworkPolicy::TorExternal => set.tor_external,
        NetworkPolicy::Proxy => set.proxy,
        NetworkPolicy::Direct => set.direct,
    }
}

/// NP-5. What onboarding preselects: `tor-external` on Tails and Whonix;
/// elsewhere the resolved `network.connections.default_policy` when it is among the
/// allowed policies, and `tor` when it is not.
pub closed spec fn spec_preselection(
    env: Environment,
    default_policy: NetworkPolicy,
    allowed: PolicySet,
) -> NetworkPolicy {
    if !(env is Plain) {
        NetworkPolicy::TorExternal
    } else if policy_in(allowed, default_policy) {
        default_policy
    } else {
        NetworkPolicy::Tor
    }
}

/// NP-1 to NP-5, NP-7, NP-8, NP-10. Every rule that can refuse an account, one flag
/// for each, set exactly when its rule fails. The rules are independent: an
/// account that fails several has several flags set.
pub closed spec fn spec_refusals(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    harness: Seq<UrlModel>,
) -> PolicyRefusals {
    let over_tor = policy is Tor || policy is TorExternal;
    PolicyRefusals {
        homeserver_scheme: harness.len() == 0 && !spec_homeserver_accepted(homeserver, harness),
        not_on_harness: harness.len() > 0 && !spec_homeserver_accepted(homeserver, harness),
        onion_needs_tor: onion_host(homeserver.host) && !over_tor,
        proxy_missing: needs_proxy(policy) && proxy is None,
        proxy_scheme: needs_proxy(policy) && proxy is Some && !spec_proxy_scheme_accepted(
            policy,
            proxy->0.scheme,
        ),
        require_tor: require_tor && !over_tor,
        tor_over_tor: !(env is Plain) && policy is Tor,
        proxy_port: policy is TorExternal && proxy is Some && proxy->0.port is None,
        onion_trailing_dot: dotted_onion(homeserver.host),
    }
}

/// Whether `refusals` names at least one failed rule.
pub closed spec fn refuses(refusals: PolicyRefusals) -> bool {
    refusals.homeserver_scheme || refusals.not_on_harness || refusals.onion_needs_tor
        || refusals.proxy_missing || refusals.proxy_scheme || refusals.require_tor
        || refusals.tor_over_tor || refusals.proxy_port || refusals.onion_trailing_dot
}

/// NP-1 to NP-5, NP-7, NP-8, NP-10. The whole answer. The account may start exactly
/// when no rule of [`spec_refusals`] fails; verification.md states only the
/// refusals, and that nothing else refuses is this function's reading.
pub closed spec fn spec_policy(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
) -> PolicyAnswer {
    let refusals = spec_refusals(homeserver, policy, proxy, require_tor, env, harness);
    let allowed = spec_allowed_policies(homeserver.host, require_tor, env);
    PolicyAnswer {
        homeserver_accepted: spec_homeserver_accepted(homeserver, harness) && !dotted_onion(
            homeserver.host,
        ),
        allowed,
        may_start: !refuses(refusals),
        preselection: spec_preselection(env, default_policy, allowed),
        refusals,
    }
}

/// NP-6. Environment. `Whonix` exactly when a Whonix-Workstation marker was
/// found, `Tails` exactly when the Tails marker was found and no Whonix marker
/// was, and `Plain` otherwise. The `TOR_SOCKS_*` variables are not read.
pub closed spec fn spec_classify(found: EnvFindings) -> Environment {
    if found.whonix_workstation_file || found.whonix_marker_file {
        Environment::Whonix
    } else if found.tails_version_file {
        Environment::Tails
    } else {
        Environment::Plain
    }
}

/// NP-9. The system the network rules read: the one the markers classify as
/// while `network.tor.detect_environment` is on, and a plain system while it
/// is off, whatever the markers say.
pub open spec fn spec_env_in_force(env: Environment, detect_environment: bool) -> Environment {
    if detect_environment {
        env
    } else {
        Environment::Plain
    }
}

/// NP-1 to NP-5, NP-7 to NP-10. The answer of [`policy_check`]: the answer of
/// [`spec_policy`] for the system in force.
pub closed spec fn spec_policy_check(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    detect_environment: bool,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
) -> PolicyAnswer {
    spec_policy(
        homeserver,
        policy,
        proxy,
        require_tor,
        spec_env_in_force(env, detect_environment),
        default_policy,
        harness,
    )
}

/// The proxy URL as the decision sees it.
pub open spec fn proxy_model(proxy: Option<&UrlParts>) -> Option<UrlModel> {
    match proxy {
        Some(url) => Some(url@),
        None => None,
    }
}

/// The harness list as the decision sees it.
pub open spec fn harness_model(harness: Seq<UrlParts>) -> Seq<UrlModel> {
    harness.map_values(|url: UrlParts| url@)
}

/// A URL as the decision sees it: the UTF-8 bytes of its scheme and host, and
/// the port it names.
pub ghost struct UrlModel {
    /// The scheme's bytes, without the colon.
    pub scheme: Seq<u8>,
    /// The host's bytes.
    pub host: Seq<u8>,
    /// The port the URL names, if it names one.
    pub port: Option<u16>,
}

/// A URL split by a URL library (EX-5): a homeserver URL, a proxy URL or one
/// harness homeserver. The host is a homeserver or proxy name, so the type's
/// `Debug` output omits both strings.
pub struct UrlParts {
    /// The scheme, without the colon. Compared ASCII case-insensitively.
    pub scheme: String,
    /// The host, with the trailing dots it was written with. Compared ASCII
    /// case-insensitively, without its trailing dots; an onion homeserver
    /// written with any is refused (NP-10).
    pub host: String,
    /// The port the URL names, or `None` when it names none. The decision
    /// supplies the scheme's default for a homeserver or a harness entry
    /// (NP-1), and refuses a `tor-external` SOCKS URL that names none (NP-8).
    pub port: Option<u16>,
}

impl View for UrlParts {
    type V = UrlModel;

    open spec fn view(&self) -> UrlModel {
        UrlModel {
            scheme: vstd::utf8::encode_utf8(self.scheme@),
            host: vstd::utf8::encode_utf8(self.host@),
            port: self.port,
        }
    }
}

/// The system kyubi runs on, as far as the network decisions care.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    /// Neither Tails nor Whonix.
    Plain,
    /// Tails.
    Tails,
    /// A Whonix-Workstation.
    Whonix,
}

/// What the shell found when it looked for the Tails and Whonix markers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EnvFindings {
    /// Whether `/usr/share/anon-ws-base-files/workstation` exists.
    pub whonix_workstation_file: bool,
    /// Whether `/usr/share/whonix/marker` exists.
    pub whonix_marker_file: bool,
    /// Whether `/etc/amnesia/version` exists.
    pub tails_version_file: bool,
    /// Whether `TOR_SOCKS_HOST` or `TOR_SOCKS_PORT` is set. It never changes
    /// the classification (NP-6); the shell uses the values only to prefill a
    /// new account's endpoint field.
    pub tor_socks_vars: bool,
}

/// A set of network policies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PolicySet {
    /// Whether `tor` is in the set.
    pub tor: bool,
    /// Whether `tor-external` is in the set.
    pub tor_external: bool,
    /// Whether `proxy` is in the set.
    pub proxy: bool,
    /// Whether `direct` is in the set.
    pub direct: bool,
}

/// Why an account may not start: one flag for each rule, set exactly when the
/// account fails that rule (NP-7).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PolicyRefusals {
    /// NP-1. No harness list is in force, and the homeserver URL is neither
    /// `https` nor `http` with a host ending in `.onion`.
    pub homeserver_scheme: bool,
    /// NP-1. A harness list is in force, and no `http` or `https` entry of
    /// it names the homeserver.
    pub not_on_harness: bool,
    /// NP-2. The homeserver host ends in `.onion` and the policy is `proxy`
    /// or `direct`.
    pub onion_needs_tor: bool,
    /// NP-3. The policy is `tor-external` or `proxy` and there is no proxy
    /// URL.
    pub proxy_missing: bool,
    /// NP-3. The policy is `tor-external` or `proxy` and it does not accept
    /// the proxy URL's scheme.
    pub proxy_scheme: bool,
    /// NP-4. `network.tor.required` is on and the policy is `direct` or
    /// `proxy`.
    pub require_tor: bool,
    /// NP-5. The policy is `tor` on Tails or Whonix.
    pub tor_over_tor: bool,
    /// NP-8. The policy is `tor-external` and its SOCKS URL names no port.
    pub proxy_port: bool,
    /// NP-10. The homeserver host ends in `.onion` and one or more dots after
    /// it.
    pub onion_trailing_dot: bool,
}

/// The answer of [`policy_check`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PolicyAnswer {
    /// NP-1, NP-10. Whether the homeserver URL is accepted.
    pub homeserver_accepted: bool,
    /// NP-2, NP-4, NP-5. The policies the account may have, and so the ones
    /// onboarding offers.
    pub allowed: PolicySet,
    /// Whether the account may start with the policy it has: exactly when no
    /// flag of `refusals` is set.
    pub may_start: bool,
    /// NP-5. The policy onboarding preselects. It is always one of
    /// `allowed`.
    pub preselection: NetworkPolicy,
    /// NP-7. Every rule the account fails.
    pub refusals: PolicyRefusals,
}

/// A byte with `A` to `Z` folded to `a` to `z`.
fn fold_byte(byte: u8) -> (r: u8)
    ensures
        r == fold(byte),
{
    match byte {
        0x41..=0x5a => byte + 0x20,
        _ => byte,
    }
}

/// The UTF-8 bytes of a string, the form the decision compares.
pub(crate) fn utf8(text: &str) -> (bytes: &[u8])
    ensures
        bytes@ == vstd::utf8::encode_utf8(text@),
{
    text.as_bytes()
}

/// Whether two byte strings are equal ASCII case-insensitively.
pub(crate) fn eq_folded(a: &[u8], b: &[u8]) -> (r: bool)
    ensures
        r == same_folded(a@, b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < a.len()
        invariant
            a@.len() == b@.len(),
            at <= a@.len(),
            forall|t: int| 0 <= t < at ==> fold(#[trigger] a@[t]) == fold(b@[t]),
        decreases a@.len() - at,
    {
        if fold_byte(a[at]) != fold_byte(b[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether the first `a_len` bytes of `a` and the first `b_len` bytes of `b`
/// are equal ASCII case-insensitively.
fn eq_folded_prefixes(a: &[u8], a_len: usize, b: &[u8], b_len: usize) -> (r: bool)
    requires
        a_len <= a@.len(),
        b_len <= b@.len(),
    ensures
        r == same_folded(a@.subrange(0, a_len as int), b@.subrange(0, b_len as int)),
{
    if a_len != b_len {
        return false;
    }
    let ghost left = a@.subrange(0, a_len as int);
    let ghost right = b@.subrange(0, b_len as int);
    let mut at: usize = 0;
    while at < a_len
        invariant
            a_len == b_len,
            a_len <= a@.len(),
            b_len <= b@.len(),
            left == a@.subrange(0, a_len as int),
            right == b@.subrange(0, b_len as int),
            at <= a_len,
            forall|t: int| 0 <= t < at ==> fold(#[trigger] left[t]) == fold(right[t]),
        decreases a_len - at,
    {
        proof {
            assert(left[at as int] == a@[at as int]);
            assert(right[at as int] == b@[at as int]);
        }
        if fold_byte(a[at]) != fold_byte(b[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether the first `a_len` bytes of `a` end in `suffix`, compared ASCII
/// case-insensitively.
pub(crate) fn ends_with_folded(a: &[u8], a_len: usize, suffix: &[u8]) -> (r: bool)
    requires
        a_len <= a@.len(),
    ensures
        r == ends_folded(a@.subrange(0, a_len as int), suffix@),
{
    if a_len < suffix.len() {
        return false;
    }
    let start = a_len - suffix.len();
    let ghost head = a@.subrange(0, a_len as int);
    let ghost tail = head.subrange(start as int, a_len as int);
    let mut at: usize = 0;
    while at < suffix.len()
        invariant
            start + suffix@.len() == a_len,
            a_len <= a@.len(),
            head == a@.subrange(0, a_len as int),
            tail == head.subrange(start as int, a_len as int),
            at <= suffix@.len(),
            forall|t: int| 0 <= t < at ==> fold(#[trigger] tail[t]) == fold(suffix@[t]),
        decreases suffix@.len() - at,
    {
        proof {
            assert(tail[at as int] == a@[start + at]);
        }
        if fold_byte(a[start + at]) != fold_byte(suffix[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// The length of a host without its trailing dots.
pub(crate) fn dotless_len(host: &[u8]) -> (end: usize)
    ensures
        end <= host@.len(),
        host@.subrange(0, end as int) == dotless(host@),
{
    let mut end = host.len();
    proof {
        assert(host@.subrange(0, end as int) =~= host@);
    }
    while end > 0 && host[end - 1] == 0x2e
        invariant
            end <= host@.len(),
            dotless(host@.subrange(0, end as int)) == dotless(host@),
        decreases end,
    {
        proof {
            assert(host@.subrange(0, end as int).drop_last() =~= host@.subrange(0, end - 1));
        }
        end -= 1;
    }
    end
}

/// Whether a scheme is `https`.
pub(crate) fn is_https(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, https()),
{
    let word: [u8; 5] = [0x68, 0x74, 0x74, 0x70, 0x73];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `http`.
pub(crate) fn is_http(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, http()),
{
    let word: [u8; 4] = [0x68, 0x74, 0x74, 0x70];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `socks5h`.
fn is_socks5h(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, socks5h()),
{
    let word: [u8; 7] = [0x73, 0x6f, 0x63, 0x6b, 0x73, 0x35, 0x68];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `http` or `https`.
fn is_web_scheme(scheme: &[u8]) -> (r: bool)
    ensures
        r == web_scheme(scheme@),
{
    is_http(scheme) || is_https(scheme)
}

/// Whether a host, without its trailing dots, ends in `.onion`.
pub(crate) fn is_onion(host: &[u8]) -> (r: bool)
    ensures
        r == onion_host(host@),
{
    let word: [u8; 6] = [0x2e, 0x6f, 0x6e, 0x69, 0x6f, 0x6e];
    ends_with_folded(host, dotless_len(host), word.as_slice())
}

/// Whether a host is an onion host written with trailing dots.
pub(crate) fn is_dotted_onion(host: &[u8]) -> (r: bool)
    ensures
        r == dotted_onion(host@),
{
    !host.is_empty() && host[host.len() - 1] == 0x2e && is_onion(host)
}

/// Whether two hosts are the same host.
pub(crate) fn is_same_host(a: &[u8], b: &[u8]) -> (r: bool)
    ensures
        r == same_host(a@, b@),
{
    eq_folded_prefixes(a, dotless_len(a), b, dotless_len(b))
}

/// The port of a URL: the one it names, or else its scheme's default.
fn port_of(url: &UrlParts) -> (r: Option<u16>)
    ensures
        r == spec_port(url@),
{
    if let Some(port) = url.port {
        return Some(port);
    }
    let scheme = utf8(url.scheme.as_str());
    if is_https(scheme) {
        Some(443)
    } else if is_http(scheme) {
        Some(80)
    } else {
        None
    }
}

/// Whether two URLs name the same server.
fn is_same_server(a: &UrlParts, b: &UrlParts) -> (r: bool)
    ensures
        r == same_server(a@, b@),
{
    if !eq_folded(utf8(a.scheme.as_str()), utf8(b.scheme.as_str())) {
        return false;
    }
    let a_host = utf8(a.host.as_str());
    let b_host = utf8(b.host.as_str());
    if !eq_folded_prefixes(a_host, dotless_len(a_host), b_host, dotless_len(b_host)) {
        return false;
    }
    match (port_of(a), port_of(b)) {
        (Some(left), Some(right)) => left == right,
        (None, None) => true,
        (Some(_), None) | (None, Some(_)) => false,
    }
}

/// Whether the homeserver is one of the harness homeservers. The automation
/// gate asks it too (AG-1), so that it and NP-1 read one allowlist one way.
pub(crate) fn is_on_harness(homeserver: &UrlParts, harness: &[UrlParts]) -> (r: bool)
    ensures
        r == on_harness(homeserver@, harness_model(harness@)),
{
    let mut at: usize = 0;
    while at < harness.len()
        invariant
            at <= harness@.len(),
            forall|k: int|
                0 <= k < at ==> !entry_accepts(#[trigger] harness_model(harness@)[k], homeserver@),
        decreases harness@.len() - at,
    {
        proof {
            assert(harness_model(harness@)[at as int] == harness@[at as int]@);
        }
        if is_web_scheme(utf8(harness[at].scheme.as_str())) && is_same_server(
            &harness[at],
            homeserver,
        ) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides whether an account may start: whether its homeserver URL and its
/// proxy URL are accepted and whether it may have its network policy. It also
/// says which policies the account may have and what onboarding preselects.
/// `proxy` is the proxy URL of a `tor-external` or `proxy` account,
/// `require_tor` the resolved `network.tor.required`, `env` the system the
/// markers classify as, `detect_environment` the resolved
/// `network.tor.detect_environment`, `default_policy` the resolved
/// `network.connections.default_policy`, and `harness` the harness homeservers, empty
/// outside a development build under a data-root override with a harness
/// file.
///
/// - NP-1: with an empty `harness` the homeserver is accepted exactly when
///   its scheme is `https`, or `http` with a host ending in `.onion`. With a
///   non-empty one it is accepted exactly when its scheme, host and port equal
///   those of an entry whose scheme is `http` or `https`. A host is read
///   without its trailing dots. NP-10 refuses some of what this accepts.
/// - NP-2: a homeserver whose host ends in `.onion` may have only `tor` or
///   `tor-external`.
/// - NP-3: `tor-external` accepts only a `socks5h` proxy URL; `proxy` accepts
///   `http`, `https` and `socks5h`. Either needs one. `tor` and `direct` read
///   none.
/// - NP-4: with `require_tor`, only `tor` and `tor-external` are allowed.
/// - NP-5: on Tails and Whonix `tor` is refused and onboarding preselects
///   `tor-external`; elsewhere it preselects `default_policy` when that is
///   one of the allowed policies, and `tor` when it is not. So the
///   preselection is always an allowed policy.
/// - NP-9: Tails and Whonix count only while `detect_environment` is on.
///   While it is off the answer is the one for a plain system, whatever
///   `env` says: `tor` is allowed, and onboarding preselects by
///   `default_policy`.
/// - NP-7: the function has no precondition and never panics, its answer
///   depends only on its arguments, the account may start exactly when no
///   refusal flag is set, and each flag is set exactly when its rule fails.
/// - NP-8: a `tor-external` account whose SOCKS URL names no port is refused.
///   So a `tor-external` account that may start has a `socks5h` URL with a
///   port. No other policy's proxy URL is asked for one.
/// - NP-10: a homeserver whose host is an onion host written with one or more
///   trailing dots is not accepted and the account does not start, under
///   every policy, whatever the scheme and the harness list. Which policies
///   are allowed and which one is preselected do not change by the dots, and
///   a host that is no onion host is read without them as before.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one fact the rules NP-1 to NP-10 read, passed as the shell holds it"
)]
pub fn policy_check(
    homeserver: &UrlParts,
    policy: NetworkPolicy,
    proxy: Option<&UrlParts>,
    require_tor: bool,
    env: Environment,
    detect_environment: bool,
    default_policy: NetworkPolicy,
    harness: &[UrlParts],
) -> (r: PolicyAnswer)
    ensures
        r == spec_policy_check(
            homeserver@,
            policy,
            proxy_model(proxy),
            require_tor,
            env,
            detect_environment,
            default_policy,
            harness_model(harness@),
        ),
        // NP-9. The answer is the one for the system in force, and with
        // detection off that is a plain system.
        r == spec_policy(
            homeserver@,
            policy,
            proxy_model(proxy),
            require_tor,
            spec_env_in_force(env, detect_environment),
            default_policy,
            harness_model(harness@),
        ),
        !detect_environment ==> r == spec_policy(
            homeserver@,
            policy,
            proxy_model(proxy),
            require_tor,
            Environment::Plain,
            default_policy,
            harness_model(harness@),
        ),
        // NP-10. An onion host written with trailing dots is refused, under
        // every policy, with a flag of its own.
        r.refusals.onion_trailing_dot <==> onion_host(homeserver@.host) && homeserver@.host.last()
            == 0x2eu8,
        r.refusals.onion_trailing_dot ==> !r.homeserver_accepted && !r.may_start,
        // NP-1. Homeserver URLs, of those NP-10 does not refuse.
        harness@.len() == 0 && !r.refusals.onion_trailing_dot ==> (r.homeserver_accepted
            <==> same_folded(homeserver@.scheme, https()) || (same_folded(
            homeserver@.scheme,
            http(),
        ) && onion_host(homeserver@.host))),
        harness@.len() > 0 && !r.refusals.onion_trailing_dot ==> (r.homeserver_accepted <==> exists|
            i: int,
        |
            0 <= i < harness@.len() && (same_folded(harness@[i]@.scheme, http()) || same_folded(
                harness@[i]@.scheme,
                https(),
            )) && same_server(#[trigger] harness@[i]@, homeserver@)),
        // NP-1. A harness list accepts only `http` and `https` homeservers.
        harness@.len() > 0 && r.homeserver_accepted ==> same_folded(homeserver@.scheme, http())
            || same_folded(homeserver@.scheme, https()),
        // NP-2, NP-4, NP-5, NP-9. The policies the account may have.
        r.allowed.tor <==> env is Plain || !detect_environment,
        r.allowed.tor_external,
        r.allowed.proxy <==> !onion_host(homeserver@.host) && !require_tor,
        r.allowed.direct <==> !onion_host(homeserver@.host) && !require_tor,
        // NP-5, NP-9. The preselection, which is always one of the allowed
        // policies.
        detect_environment && (env is Tails || env is Whonix) ==> r.preselection is TorExternal,
        (env is Plain || !detect_environment) && (default_policy is Tor
            || default_policy is TorExternal || (!onion_host(homeserver@.host) && !require_tor))
            ==> r.preselection == default_policy,
        (env is Plain || !detect_environment) && (default_policy is Proxy
            || default_policy is Direct) && (onion_host(homeserver@.host) || require_tor)
            ==> r.preselection is Tor,
        match r.preselection {
            NetworkPolicy::Tor => r.allowed.tor,
            NetworkPolicy::TorExternal => r.allowed.tor_external,
            NetworkPolicy::Proxy => r.allowed.proxy,
            NetworkPolicy::Direct => r.allowed.direct,
        },
        policy_in(r.allowed, r.preselection),
        // NP-7. The account may start exactly when no rule refuses it.
        r.may_start <==> !(r.refusals.homeserver_scheme || r.refusals.not_on_harness
            || r.refusals.onion_needs_tor || r.refusals.proxy_missing || r.refusals.proxy_scheme
            || r.refusals.require_tor || r.refusals.tor_over_tor || r.refusals.proxy_port
            || r.refusals.onion_trailing_dot),
        // NP-1, NP-10. The homeserver is accepted exactly when none of the
        // three rules on its URL fails.
        r.refusals.homeserver_scheme <==> harness@.len() == 0 && !(same_folded(
            homeserver@.scheme,
            https(),
        ) || (same_folded(homeserver@.scheme, http()) && onion_host(homeserver@.host))),
        r.refusals.not_on_harness <==> harness@.len() > 0 && !exists|i: int|
            0 <= i < harness@.len() && (same_folded(harness@[i]@.scheme, http()) || same_folded(
                harness@[i]@.scheme,
                https(),
            )) && same_server(#[trigger] harness@[i]@, homeserver@),
        r.homeserver_accepted <==> !(r.refusals.homeserver_scheme || r.refusals.not_on_harness
            || r.refusals.onion_trailing_dot),
        // NP-2.
        r.refusals.onion_needs_tor <==> onion_host(homeserver@.host) && (policy is Proxy
            || policy is Direct),
        // NP-3.
        r.refusals.proxy_missing <==> (policy is TorExternal || policy is Proxy) && proxy is None,
        r.refusals.proxy_scheme <==> proxy is Some && match policy {
            NetworkPolicy::TorExternal => !same_folded(proxy->0@.scheme, socks5h()),
            NetworkPolicy::Proxy => !same_folded(proxy->0@.scheme, http()) && !same_folded(
                proxy->0@.scheme,
                https(),
            ) && !same_folded(proxy->0@.scheme, socks5h()),
            NetworkPolicy::Tor | NetworkPolicy::Direct => false,
        },
        // NP-4.
        r.refusals.require_tor <==> require_tor && (policy is Direct || policy is Proxy),
        // NP-5, NP-9.
        r.refusals.tor_over_tor <==> detect_environment && (env is Tails || env is Whonix)
            && policy is Tor,
        // NP-8. A `tor-external` SOCKS URL names its port.
        r.refusals.proxy_port <==> policy is TorExternal && proxy is Some && proxy->0@.port is None,
        r.may_start && policy is TorExternal ==> proxy is Some && proxy->0@.port is Some
            && same_folded(proxy->0@.scheme, socks5h()),
        // The account's own policy is among the allowed ones when it may start.
        r.may_start ==> r.homeserver_accepted && policy_in(r.allowed, policy),
{
    let scheme = utf8(homeserver.scheme.as_str());
    let host = utf8(homeserver.host.as_str());
    let onion = is_onion(host);
    let onion_trailing_dot = is_dotted_onion(host);
    let listed = harness.len();
    let url_accepted = if listed == 0 {
        is_https(scheme) || (is_http(scheme) && onion)
    } else {
        is_on_harness(homeserver, harness)
    };
    proof {
        // The entries the answer speaks of are the ones the caller passed.
        lemma_on_harness_over_entries(homeserver@, harness@);
        lemma_np1_harness_accepts_only_http_and_https(homeserver@, harness_model(harness@));
    }
    let over_tor = matches!(policy, NetworkPolicy::Tor | NetworkPolicy::TorExternal);
    let plain = matches!(env_in_force(env, detect_environment), Environment::Plain);
    let (proxy_missing, proxy_scheme, proxy_port) = match policy {
        NetworkPolicy::TorExternal => match proxy {
            Some(url) => (false, !is_socks5h(utf8(url.scheme.as_str())), url.port.is_none()),
            None => (true, false, false),
        },
        NetworkPolicy::Proxy => match proxy {
            Some(url) => {
                let proxy_bytes = utf8(url.scheme.as_str());
                (
                    false,
                    !(is_http(proxy_bytes) || is_https(proxy_bytes) || is_socks5h(proxy_bytes)),
                    false,
                )
            },
            None => (true, false, false),
        },
        NetworkPolicy::Tor | NetworkPolicy::Direct => (false, false, false),
    };
    let refusals = PolicyRefusals {
        homeserver_scheme: listed == 0 && !url_accepted,
        not_on_harness: listed > 0 && !url_accepted,
        onion_needs_tor: onion && !over_tor,
        proxy_missing,
        proxy_scheme,
        require_tor: require_tor && !over_tor,
        tor_over_tor: !plain && matches!(policy, NetworkPolicy::Tor),
        proxy_port,
        onion_trailing_dot,
    };
    let tor_only = onion || require_tor;
    let preselection = if plain {
        match default_policy {
            NetworkPolicy::Tor | NetworkPolicy::TorExternal => default_policy,
            NetworkPolicy::Proxy | NetworkPolicy::Direct => if tor_only {
                NetworkPolicy::Tor
            } else {
                default_policy
            },
        }
    } else {
        NetworkPolicy::TorExternal
    };
    PolicyAnswer {
        homeserver_accepted: url_accepted && !onion_trailing_dot,
        allowed: PolicySet { tor: plain, tor_external: true, proxy: !tor_only, direct: !tor_only },
        may_start: !(refusals.homeserver_scheme || refusals.not_on_harness
            || refusals.onion_needs_tor || refusals.proxy_missing || refusals.proxy_scheme
            || refusals.require_tor || refusals.tor_over_tor || refusals.proxy_port
            || refusals.onion_trailing_dot),
        preselection,
        refusals,
    }
}

/// Decides which system kyubi runs on from the markers the shell found.
///
/// NP-6: `Whonix` exactly when a Whonix-Workstation marker was found, `Tails`
/// exactly when the Tails marker was found and no Whonix marker was, and
/// `Plain` otherwise; the `TOR_SOCKS_*` variables never change the answer.
/// NP-7: the function has no precondition and never panics.
pub fn classify_environment(found: EnvFindings) -> (e: Environment)
    ensures
        e == spec_classify(found),
        e is Whonix <==> found.whonix_workstation_file || found.whonix_marker_file,
        e is Tails <==> found.tails_version_file && !(found.whonix_workstation_file
            || found.whonix_marker_file),
        e is Plain <==> !found.tails_version_file && !found.whonix_workstation_file
            && !found.whonix_marker_file,
{
    if found.whonix_workstation_file || found.whonix_marker_file {
        Environment::Whonix
    } else if found.tails_version_file {
        Environment::Tails
    } else {
        Environment::Plain
    }
}

/// Decides which system the network rules read, from the system the markers
/// classify as and the resolved `network.tor.detect_environment`.
///
/// NP-9: the answer is `env` while detection is on and `Plain` while it is
/// off, so with detection off no marker makes kyubi treat the system as
/// Tails or Whonix. NP-7: the function has no precondition and never panics.
pub fn env_in_force(env: Environment, detect_environment: bool) -> (r: Environment)
    ensures
        r == spec_env_in_force(env, detect_environment),
        detect_environment ==> r == env,
        !detect_environment ==> r is Plain,
{
    if detect_environment {
        env
    } else {
        Environment::Plain
    }
}

/// A harness homeserver matches in the model exactly when one of the entries
/// passed does.
proof fn lemma_on_harness_over_entries(homeserver: UrlModel, harness: Seq<UrlParts>)
    ensures
        on_harness(homeserver, harness_model(harness)) <==> exists|i: int|
            0 <= i < harness.len() && (same_folded(harness[i]@.scheme, http()) || same_folded(
                harness[i]@.scheme,
                https(),
            )) && same_server(#[trigger] harness[i]@, homeserver),
{
    let models = harness_model(harness);
    if exists|i: int|
        0 <= i < harness.len() && (same_folded(harness[i]@.scheme, http()) || same_folded(
            harness[i]@.scheme,
            https(),
        )) && same_server(#[trigger] harness[i]@, homeserver) {
        let i = choose|i: int|
            0 <= i < harness.len() && (same_folded(harness[i]@.scheme, http()) || same_folded(
                harness[i]@.scheme,
                https(),
            )) && same_server(#[trigger] harness[i]@, homeserver);
        assert(models[i] == harness[i]@);
    }
    if on_harness(homeserver, models) {
        let i = choose|i: int|
            0 <= i < models.len() && entry_accepts(#[trigger] models[i], homeserver);
        assert(models[i] == harness[i]@);
    }
}

/// What the harness comparison reads: a homeserver is on a harness list
/// exactly when an entry of scheme `http` or `https` names the same server,
/// and a list that is not empty accepts exactly those. For proofs in other
/// modules, which do not see the body of `on_harness` (AG-1).
pub(crate) proof fn lemma_on_harness(homeserver: UrlModel, harness: Seq<UrlModel>)
    ensures
        on_harness(homeserver, harness) <==> exists|i: int|
            0 <= i < harness.len() && (same_folded(harness[i].scheme, http()) || same_folded(
                harness[i].scheme,
                https(),
            )) && same_server(#[trigger] harness[i], homeserver),
        harness.len() > 0 ==> spec_homeserver_accepted(homeserver, harness) == on_harness(
            homeserver,
            harness,
        ),
{
}

/// NP-1. Scheme and host compare ASCII case-insensitively: two byte strings
/// are equal exactly when they have the same length and each pair of bytes is
/// equal once `A` to `Z` are folded to `a` to `z`. Every other byte, a
/// non-ASCII one included, must match exactly.
pub proof fn lemma_np1_comparison_is_ascii_case_insensitive(a: Seq<u8>, b: Seq<u8>)
    ensures
        same_folded(a, b) <==> a.len() == b.len() && forall|i: int|
            0 <= i < a.len() ==> fold(#[trigger] a[i]) == fold(b[i]),
        forall|byte: u8| #[trigger]
            fold(byte) == if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            },
{
}

/// NP-1. The comparison is an equivalence: reflexive, symmetric and
/// transitive. So a harness entry accepts itself, and which of two equal
/// spellings the shell passes makes no difference.
pub proof fn lemma_np1_comparison_is_an_equivalence(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    ensures
        same_folded(a, a),
        same_folded(a, b) ==> same_folded(b, a),
        same_folded(a, b) && same_folded(b, c) ==> same_folded(a, c),
{
}

/// What a suffix comparison reads: `a` ends in `suffix`, ASCII
/// case-insensitively, exactly when it is at least as long and its last
/// bytes compare equal to the suffix. For proofs in other modules, which do
/// not see the body of `ends_folded`.
pub(crate) proof fn lemma_ends_folded(a: Seq<u8>, suffix: Seq<u8>)
    ensures
        ends_folded(a, suffix) <==> a.len() >= suffix.len() && same_folded(
            a.subrange(a.len() - suffix.len(), a.len() as int),
            suffix,
        ),
{
}

/// NP-1, NP-3. The words the decision compares with, byte for byte: `https`,
/// `http`, `socks5h`, `socks5`, `socks4` and `.onion`.
pub proof fn lemma_np1_words_are_their_ascii_bytes()
    ensures
        https() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8],
        http() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8],
        socks5h() == seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8, 0x68u8],
        socks5() == seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8],
        socks4() == seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x34u8],
        dot_onion() == seq![0x2eu8, 0x6fu8, 0x6eu8, 0x69u8, 0x6fu8, 0x6eu8],
{
}

/// NP-1, NP-2. A host ends in `.onion` exactly when, without its trailing
/// dots, it has at least six bytes and its last six are `.onion`, compared
/// ASCII case-insensitively. So the host `.onion` itself counts, and a host
/// with a dot after the suffix counts exactly when the host without it does:
/// `name.onion.` is an onion host, and one that NP-10 refuses.
pub proof fn lemma_np1_onion_host_ends_in_dot_onion(host: Seq<u8>)
    ensures
        onion_host(host) <==> dotless(host).len() >= 6 && same_folded(
            dotless(host).subrange(dotless(host).len() - 6, dotless(host).len() as int),
            dot_onion(),
        ),
        onion_host(dot_onion()),
        onion_host(host.push(0x2eu8)) == onion_host(host),
{
    assert(host.push(0x2eu8).drop_last() =~= host);
}

/// NP-1. Trailing dots: every rule reads a host without its trailing dots.
/// That form is the host's longest prefix that does not end in `.`: it is a
/// prefix of the host, it ends in no dot, and only dots follow it. A host
/// that ends in no dot is read as it is, one more trailing dot changes
/// nothing, and the form of the form is itself.
pub proof fn lemma_np1_trailing_dots_are_ignored(host: Seq<u8>)
    ensures
        dotless(host).len() <= host.len(),
        dotless(host) == host.subrange(0, dotless(host).len() as int),
        dotless(host).len() == 0 || dotless(host).last() != 0x2eu8,
        forall|i: int| dotless(host).len() <= i < host.len() ==> #[trigger] host[i] == 0x2eu8,
        host.len() == 0 || host.last() != 0x2eu8 ==> dotless(host) == host,
        dotless(host.push(0x2eu8)) == dotless(host),
        dotless(dotless(host)) == dotless(host),
    decreases host.len(),
{
    if host.len() > 0 && host.last() == 0x2eu8 {
        let shorter = host.drop_last();
        lemma_np1_trailing_dots_are_ignored(shorter);
        assert(dotless(shorter) =~= host.subrange(0, dotless(shorter).len() as int));
        assert forall|i: int| dotless(host).len() <= i < host.len() implies #[trigger] host[i]
            == 0x2eu8 by {
            if i < shorter.len() {
                assert(shorter[i] == host[i]);
            }
        }
    } else {
        assert(host.subrange(0, host.len() as int) =~= host);
    }
    assert(host.push(0x2eu8).drop_last() =~= host);
}

/// NP-1, NP-10. One more trailing dot on a homeserver's host that is no onion
/// host changes no part of the answer, nor does one on an onion host that
/// ends in a dot already: `example.org.` is matched against the harness list
/// exactly as `example.org` is.
pub proof fn lemma_np1_trailing_dot_changes_no_other_answer(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    requires
        !onion_host(homeserver.host) || homeserver.host.last() == 0x2eu8,
    ensures
        spec_policy(
            UrlModel {
                scheme: homeserver.scheme,
                host: homeserver.host.push(0x2eu8),
                port: homeserver.port,
            },
            policy,
            proxy,
            require_tor,
            env,
            default_policy,
            harness,
        ) == spec_policy(homeserver, policy, proxy, require_tor, env, default_policy, harness),
{
    let dotted = UrlModel {
        scheme: homeserver.scheme,
        host: homeserver.host.push(0x2eu8),
        port: homeserver.port,
    };
    assert(dotted.host.drop_last() =~= homeserver.host);
    assert(dotless(dotted.host) == dotless(homeserver.host));
    assert(on_harness(dotted, harness) == on_harness(homeserver, harness));
}

/// NP-10. What the first trailing dot does to an onion homeserver: with the
/// dot the URL is not accepted and the account does not start, under every
/// policy and whatever the harness list says, and the refusal says so.
/// Nothing else of the answer moves: the policies the account may have, the
/// preselection and every other flag are those of the host without the dot.
pub proof fn lemma_np10_a_trailing_dot_refuses_an_onion_homeserver(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    requires
        onion_host(homeserver.host),
        homeserver.host.last() != 0x2eu8,
    ensures
        ({
            let dotted = UrlModel {
                scheme: homeserver.scheme,
                host: homeserver.host.push(0x2eu8),
                port: homeserver.port,
            };
            let plain = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            let refused = spec_policy(
                dotted,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& !plain.refusals.onion_trailing_dot
            &&& refused == PolicyAnswer {
                homeserver_accepted: false,
                may_start: false,
                refusals: PolicyRefusals { onion_trailing_dot: true, ..plain.refusals },
                ..plain
            }
        }),
{
    let dotted = UrlModel {
        scheme: homeserver.scheme,
        host: homeserver.host.push(0x2eu8),
        port: homeserver.port,
    };
    assert(dotted.host.drop_last() =~= homeserver.host);
    assert(dotless(dotted.host) == dotless(homeserver.host));
    assert(on_harness(dotted, harness) == on_harness(homeserver, harness));
}

/// NP-10, EG-28. The hosts themselves, byte for byte: a name of any length
/// with `.onion` in any case after it and one dot or two is what the rule
/// refuses. The same name without the dot is not, nor is a clear-web name
/// with a dot, `onion.` with no name and no dot before it, nor a name that
/// only holds `.onion` in the middle.
pub proof fn lemma_np10_dotted_onion_cases(name: Seq<u8>)
    ensures
// `<name>.onion.`, `<name>.onion..` and `<name>.ONION.`

        dotted_onion(name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e]),
        dotted_onion(name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e, 0x2e]),
        dotted_onion(name + seq![0x2eu8, 0x4f, 0x4e, 0x49, 0x4f, 0x4e, 0x2e]),
        // `<name>.onion`
        onion_host(name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e]),
        !dotted_onion(name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e]),
        // `<name>.org.`
        !dotted_onion(name + seq![0x2eu8, 0x6f, 0x72, 0x67, 0x2e]),
        // `<name>.onion.org.`
        !dotted_onion(
            name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e, 0x6f, 0x72, 0x67, 0x2e],
        ),
        // `onion.`
        !dotted_onion(seq![0x6fu8, 0x6e, 0x69, 0x6f, 0x6e, 0x2e]),
        // The empty host, and one of dots alone.
        !dotted_onion(Seq::<u8>::empty()),
        !dotted_onion(seq![0x2eu8, 0x2e]),
{
    reveal_with_fuel(dotless, 4);
    let onion = seq![0x2eu8, 0x6fu8, 0x6eu8, 0x69u8, 0x6fu8, 0x6eu8];
    let upper = seq![0x2eu8, 0x4fu8, 0x4eu8, 0x49u8, 0x4fu8, 0x4eu8];
    // Each host without its trailing dots, and the six bytes it then ends in.
    let bare = name + onion;
    let shout = name + upper;
    assert((name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e]).drop_last() =~= bare);
    assert((name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e, 0x2e]).drop_last() =~= name
        + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e]);
    assert((name + seq![0x2eu8, 0x4f, 0x4e, 0x49, 0x4f, 0x4e, 0x2e]).drop_last() =~= shout);
    assert(dotless(bare) == bare);
    assert(dotless(shout) == shout);
    assert(bare.subrange(bare.len() - 6, bare.len() as int) =~= onion);
    assert(shout.subrange(shout.len() - 6, shout.len() as int) =~= upper);
    // A clear-web name ends in another byte than the `n` of `.onion`.
    let org = name + seq![0x2eu8, 0x6f, 0x72, 0x67];
    let middle = name + seq![0x2eu8, 0x6f, 0x6e, 0x69, 0x6f, 0x6e, 0x2e, 0x6f, 0x72, 0x67];
    assert((name + seq![0x2eu8, 0x6f, 0x72, 0x67, 0x2e]).drop_last() =~= org);
    assert((name + seq![
        0x2eu8,
        0x6f,
        0x6e,
        0x69,
        0x6f,
        0x6e,
        0x2e,
        0x6f,
        0x72,
        0x67,
        0x2e,
    ]).drop_last() =~= middle);
    assert(dotless(org) == org);
    assert(dotless(middle) == middle);
    if onion_host(org) {
        let tail = org.subrange(org.len() - 6, org.len() as int);
        assert(fold(tail[5]) == fold(onion[5]));
        assert(tail[5] == 0x67u8);
    }
    if onion_host(middle) {
        let tail = middle.subrange(middle.len() - 6, middle.len() as int);
        assert(fold(tail[5]) == fold(onion[5]));
        assert(tail[5] == 0x67u8);
    }
    assert(seq![0x6fu8, 0x6e, 0x69, 0x6f, 0x6e, 0x2e].drop_last() =~= seq![
        0x6fu8,
        0x6e,
        0x69,
        0x6f,
        0x6e,
    ]);
    assert(seq![0x2eu8, 0x2e].drop_last() =~= seq![0x2eu8]);
    assert(seq![0x2eu8].drop_last() =~= Seq::<u8>::empty());
}

/// NP-10, EG-28. What the rule reads, for proofs in other modules, which do
/// not see its body: an onion host whose last byte is a dot.
pub(crate) proof fn lemma_dotted_onion(host: Seq<u8>)
    ensures
        dotted_onion(host) <==> onion_host(host) && host.last() == 0x2eu8,
{
}

/// NP-1. Homeserver URLs with no harness list: a homeserver is accepted
/// exactly when its scheme is `https`, or its scheme is `http` and its host
/// ends in `.onion`. The port plays no part. This is NP-1's rule; NP-10
/// refuses an onion host that ends in a dot after it.
pub proof fn lemma_np1_empty_harness_accepts_https_or_onion_http(homeserver: UrlModel)
    ensures
        spec_homeserver_accepted(homeserver, Seq::empty()) <==> same_folded(
            homeserver.scheme,
            https(),
        ) || (same_folded(homeserver.scheme, http()) && onion_host(homeserver.host)),
{
}

/// NP-1. Homeserver URLs with a harness list: a homeserver is accepted exactly
/// when its scheme, host and port equal those of an entry whose scheme is
/// `http` or `https`, so every other homeserver is refused, `https` and
/// `.onion` ones too.
pub proof fn lemma_np1_harness_accepts_exactly_its_entries(
    homeserver: UrlModel,
    harness: Seq<UrlModel>,
)
    requires
        harness.len() > 0,
    ensures
        spec_homeserver_accepted(homeserver, harness) <==> exists|i: int|
            0 <= i < harness.len() && (same_folded(harness[i].scheme, http()) || same_folded(
                harness[i].scheme,
                https(),
            )) && same_server(#[trigger] harness[i], homeserver),
        (forall|i: int| 0 <= i < harness.len() ==> !same_server(#[trigger] harness[i], homeserver))
            ==> !spec_homeserver_accepted(homeserver, harness),
{
}

/// NP-1. A harness list accepts only `http` and `https`: a homeserver of any
/// other scheme is refused even when an entry spells it out, and an entry of
/// another scheme accepts nothing, so a list of such entries refuses every
/// homeserver.
pub proof fn lemma_np1_harness_accepts_only_http_and_https(
    homeserver: UrlModel,
    harness: Seq<UrlModel>,
)
    ensures
        harness.len() > 0 && spec_homeserver_accepted(homeserver, harness) ==> same_folded(
            homeserver.scheme,
            http(),
        ) || same_folded(homeserver.scheme, https()),
        harness.len() > 0 && (forall|i: int|
            0 <= i < harness.len() ==> !same_folded((#[trigger] harness[i]).scheme, http())
                && !same_folded(harness[i].scheme, https())) ==> !spec_homeserver_accepted(
            homeserver,
            harness,
        ),
{
}

/// NP-1. Two URLs name the same server exactly when their schemes and hosts
/// are equal ASCII case-insensitively, the hosts without their trailing dots,
/// and their ports are equal, where a URL that names no port has its scheme's
/// default: 443 for `https`, 80 for `http`, none for any other scheme. So a
/// trailing dot on either host changes nothing.
pub proof fn lemma_np1_same_server_compares_scheme_host_and_port(a: UrlModel, b: UrlModel)
    ensures
        same_server(a, b) <==> same_folded(a.scheme, b.scheme) && same_folded(
            dotless(a.host),
            dotless(b.host),
        ) && spec_port(a) == spec_port(b),
        same_server(UrlModel { scheme: a.scheme, host: a.host.push(0x2eu8), port: a.port }, b)
            == same_server(a, b),
        same_server(a, UrlModel { scheme: b.scheme, host: b.host.push(0x2eu8), port: b.port })
            == same_server(a, b),
        a.port is Some ==> spec_port(a) == a.port,
        a.port is None && same_folded(a.scheme, https()) ==> spec_port(a) == Some(443u16),
        a.port is None && same_folded(a.scheme, http()) ==> spec_port(a) == Some(80u16),
        a.port is None && !same_folded(a.scheme, https()) && !same_folded(a.scheme, http())
            ==> spec_port(a) is None,
        same_server(a, a),
{
    assert(a.host.push(0x2eu8).drop_last() =~= a.host);
    assert(b.host.push(0x2eu8).drop_last() =~= b.host);
}

/// NP-1, EG-17. Two hosts are the same host exactly when they are equal
/// ASCII case-insensitively without their trailing dots, which is how
/// [`same_server`] compares hosts. A trailing dot on either changes nothing.
/// The comparison is an equivalence: reflexive, symmetric and transitive. So
/// a chain of hosts each the same as the next is one host throughout.
pub proof fn lemma_np1_same_host_is_an_equivalence(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    ensures
        same_host(a, b) <==> same_folded(dotless(a), dotless(b)),
        same_host(a.push(0x2eu8), b) == same_host(a, b),
        same_host(a, b.push(0x2eu8)) == same_host(a, b),
        same_host(a, a),
        same_host(a, b) ==> same_host(b, a),
        same_host(a, b) && same_host(b, c) ==> same_host(a, c),
        forall|x: UrlModel, y: UrlModel| #[trigger] same_server(x, y) ==> same_host(x.host, y.host),
{
    assert(a.push(0x2eu8).drop_last() =~= a);
    assert(b.push(0x2eu8).drop_last() =~= b);
}

/// NP-1. An `http` homeserver that is not an onion address is accepted only
/// from a harness list: with an empty list it is refused.
pub proof fn lemma_np1_plain_http_needs_the_harness(homeserver: UrlModel)
    requires
        same_folded(homeserver.scheme, http()),
        !onion_host(homeserver.host),
    ensures
        !spec_homeserver_accepted(homeserver, Seq::empty()),
{
    // `http` and `https` differ in length, so the scheme is not `https`.
}

/// NP-2. Onion homeservers: an account whose homeserver host ends in `.onion`
/// may have only `tor` or `tor-external`, and with any other policy it does
/// not start.
pub proof fn lemma_np2_onion_homeserver_only_over_tor(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    requires
        onion_host(homeserver.host),
    ensures
        ({
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& !answer.allowed.proxy
            &&& !answer.allowed.direct
            &&& policy is Proxy || policy is Direct ==> !answer.may_start
                && answer.refusals.onion_needs_tor
            &&& answer.may_start ==> policy is Tor || policy is TorExternal
        }),
{
}

/// NP-3. Proxy URLs: `tor-external` accepts only `socks5h`, and `proxy`
/// accepts `http`, `https` and `socks5h`. An account with either policy and
/// another scheme, or no proxy URL, does not start.
pub proof fn lemma_np3_proxy_url_schemes(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let refusals = spec_refusals(homeserver, policy, proxy, require_tor, env, harness);
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& policy is TorExternal && proxy is Some ==> (refusals.proxy_scheme <==> !same_folded(
                proxy->0.scheme,
                socks5h(),
            ))
            &&& policy is Proxy && proxy is Some ==> (refusals.proxy_scheme <==> !(same_folded(
                proxy->0.scheme,
                http(),
            ) || same_folded(proxy->0.scheme, https()) || same_folded(proxy->0.scheme, socks5h())))
            &&& refusals.proxy_missing <==> (policy is TorExternal || policy is Proxy)
                && proxy is None
            &&& policy is Tor || policy is Direct ==> !refusals.proxy_scheme
                && !refusals.proxy_missing
            &&& refusals.proxy_scheme || refusals.proxy_missing ==> !answer.may_start
            &&& answer.refusals == refusals
        }),
{
}

/// NP-3. `socks5` and `socks4` are never accepted, under either policy,
/// because they resolve names locally.
pub proof fn lemma_np3_socks5_and_socks4_never_accepted(policy: NetworkPolicy, scheme: Seq<u8>)
    requires
        same_folded(scheme, socks5()) || same_folded(scheme, socks4()),
    ensures
        !spec_proxy_scheme_accepted(policy, scheme),
{
    // Both are six bytes long; `http`, `https` and `socks5h` are not.
}

/// NP-4. Require Tor: with `network.tor.required` on, an account whose policy
/// is `direct` or `proxy` may not start, and only `tor` and `tor-external`
/// are offered.
pub proof fn lemma_np4_require_tor_refuses_direct_and_proxy(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let answer = spec_policy(homeserver, policy, proxy, true, env, default_policy, harness);
            &&& !answer.allowed.direct
            &&& !answer.allowed.proxy
            &&& policy is Direct || policy is Proxy ==> !answer.may_start
                && answer.refusals.require_tor
        }),
{
}

/// NP-4 and EG-7 agree: with `network.tor.required` on, a `direct` or `proxy`
/// account may not start, and no request of such an account is allowed to
/// leave, whatever the other settings say.
pub proof fn lemma_np4_matches_eg7(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
    dest: crate::egress::Destination,
    transport: crate::egress::Transport,
    stage: crate::egress::Stage,
    user_action: bool,
    third_party_on: bool,
    ipv4_only: bool,
)
    requires
        policy is Direct || policy is Proxy,
    ensures
        !spec_policy(homeserver, policy, proxy, true, env, default_policy, harness).may_start,
        !crate::egress::spec_allowed(
            policy,
            dest,
            transport,
            stage,
            user_action,
            crate::egress::EgressSettings { third_party_on, require_tor: true, ipv4_only },
        ),
{
    crate::egress::lemma_eg7_require_tor_denies_direct_and_proxy(
        policy,
        dest,
        transport,
        stage,
        user_action,
        crate::egress::EgressSettings { third_party_on, require_tor: true, ipv4_only },
    );
}

/// NP-5. Tails and Whonix: there `tor` is refused, because it would be Tor
/// over Tor, and onboarding preselects `tor-external`; elsewhere `tor` is
/// allowed.
pub proof fn lemma_np5_tails_and_whonix_refuse_tor(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& env is Tails || env is Whonix ==> !answer.allowed.tor
                && answer.preselection is TorExternal
            &&& (env is Tails || env is Whonix) && policy is Tor ==> !answer.may_start
                && answer.refusals.tor_over_tor
            &&& env is Plain ==> answer.allowed.tor && !answer.refusals.tor_over_tor
            &&& answer.allowed.tor_external
            &&& answer.preselection == spec_preselection(env, default_policy, answer.allowed)
        }),
{
}

/// NP-5. The preselection is always an allowed policy. Off Tails and Whonix
/// it is the default policy exactly when that is allowed, and `tor`
/// otherwise, which happens only for a `proxy` or `direct` default with an
/// onion homeserver or `network.tor.required`. So an account that takes the
/// preselected policy is refused by none of the rules on policies (NP-2,
/// NP-4, NP-5).
pub proof fn lemma_np5_preselection_is_an_allowed_policy(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            let tor_only = onion_host(homeserver.host) || require_tor;
            let taken = spec_refusals(
                homeserver,
                answer.preselection,
                proxy,
                require_tor,
                env,
                harness,
            );
            &&& policy_in(answer.allowed, answer.preselection)
            &&& match answer.preselection {
                NetworkPolicy::Tor => answer.allowed.tor,
                NetworkPolicy::TorExternal => answer.allowed.tor_external,
                NetworkPolicy::Proxy => answer.allowed.proxy,
                NetworkPolicy::Direct => answer.allowed.direct,
            }
            &&& policy_in(answer.allowed, default_policy) <==> match default_policy {
                NetworkPolicy::Tor => env is Plain,
                NetworkPolicy::TorExternal => true,
                NetworkPolicy::Proxy | NetworkPolicy::Direct => !tor_only,
            }
            &&& env is Tails || env is Whonix ==> answer.preselection is TorExternal
            &&& env is Plain && policy_in(answer.allowed, default_policy) ==> answer.preselection
                == default_policy
            &&& env is Plain && !policy_in(answer.allowed, default_policy)
                ==> answer.preselection is Tor && (default_policy is Proxy
                || default_policy is Direct) && tor_only
            &&& !taken.onion_needs_tor && !taken.require_tor && !taken.tor_over_tor
        }),
{
}

/// NP-5. What the preselection depends on: the environment, the default
/// policy, `network.tor.required` and whether the homeserver's host ends in
/// `.onion`, and nothing else. The account's own policy, its proxy URL and
/// the harness list play no part, and neither does the set of allowed
/// policies.
pub proof fn lemma_np5_preselection_depends_on_four_facts(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    harness: Seq<UrlModel>,
    other_homeserver: UrlModel,
    other_policy: NetworkPolicy,
    other_proxy: Option<UrlModel>,
    other_harness: Seq<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
)
    requires
        onion_host(homeserver.host) == onion_host(other_homeserver.host),
    ensures
        spec_policy(
            homeserver,
            policy,
            proxy,
            require_tor,
            env,
            default_policy,
            harness,
        ).preselection == spec_policy(
            other_homeserver,
            other_policy,
            other_proxy,
            require_tor,
            env,
            default_policy,
            other_harness,
        ).preselection,
        spec_policy(homeserver, policy, proxy, require_tor, env, default_policy, harness).allowed
            == spec_policy(
            other_homeserver,
            other_policy,
            other_proxy,
            require_tor,
            env,
            default_policy,
            other_harness,
        ).allowed,
{
}

/// NP-9. Detection decides whether the markers count. With
/// `network.tor.detect_environment` on, the answer of `policy_check` is the
/// one for the system the markers classify as. With it off, the answer is
/// the one for a plain system whatever the markers say: `tor` is among the
/// allowed policies, no account is refused as Tor over Tor, and the
/// preselection is the default policy when that is allowed and `tor` when
/// it is not. Nothing else of the answer reads the setting.
pub proof fn lemma_np9_detection_off_is_a_plain_system(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        spec_env_in_force(env, true) == env,
        spec_env_in_force(env, false) is Plain,
        spec_policy_check(
            homeserver,
            policy,
            proxy,
            require_tor,
            env,
            true,
            default_policy,
            harness,
        ) == spec_policy(homeserver, policy, proxy, require_tor, env, default_policy, harness),
        spec_policy_check(
            homeserver,
            policy,
            proxy,
            require_tor,
            env,
            false,
            default_policy,
            harness,
        ) == spec_policy(
            homeserver,
            policy,
            proxy,
            require_tor,
            Environment::Plain,
            default_policy,
            harness,
        ),
        ({
            let off = spec_policy_check(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                false,
                default_policy,
                harness,
            );
            &&& off.allowed.tor
            &&& !off.refusals.tor_over_tor
            &&& !(off.preselection is TorExternal) || default_policy is TorExternal
            &&& policy_in(off.allowed, default_policy) ==> off.preselection == default_policy
            &&& !policy_in(off.allowed, default_policy) ==> off.preselection is Tor
        }),
        env is Plain ==> spec_policy_check(
            homeserver,
            policy,
            proxy,
            require_tor,
            env,
            true,
            default_policy,
            harness,
        ) == spec_policy_check(
            homeserver,
            policy,
            proxy,
            require_tor,
            env,
            false,
            default_policy,
            harness,
        ),
{
}

/// NP-6. Environment: `Whonix` exactly when a Whonix-Workstation marker was
/// found, `Tails` exactly when the Tails marker was found and no Whonix marker
/// was, and `Plain` otherwise.
pub proof fn lemma_np6_classification(found: EnvFindings)
    ensures
        spec_classify(found) is Whonix <==> found.whonix_workstation_file
            || found.whonix_marker_file,
        spec_classify(found) is Tails <==> found.tails_version_file && !(
        found.whonix_workstation_file || found.whonix_marker_file),
        spec_classify(found) is Plain <==> !found.tails_version_file
            && !found.whonix_workstation_file && !found.whonix_marker_file,
{
}

/// NP-6. The `TOR_SOCKS_*` variables never change the classification.
pub proof fn lemma_np6_tor_socks_vars_never_change_classification(a: EnvFindings, b: EnvFindings)
    requires
        a.whonix_workstation_file == b.whonix_workstation_file,
        a.whonix_marker_file == b.whonix_marker_file,
        a.tails_version_file == b.tails_version_file,
    ensures
        spec_classify(a) == spec_classify(b),
{
}

/// NP-7. A refusal lists every rule that failed: each flag is set exactly
/// when its own rule fails, whatever the other rules say, and the account may
/// start exactly when no flag is set.
pub proof fn lemma_np7_refusal_lists_every_failed_rule(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            let refusals = answer.refusals;
            let accepted = spec_homeserver_accepted(homeserver, harness);
            &&& refusals == spec_refusals(homeserver, policy, proxy, require_tor, env, harness)
            &&& answer.homeserver_accepted <==> accepted && !refusals.onion_trailing_dot
            &&& refusals.onion_trailing_dot <==> onion_host(homeserver.host)
                && homeserver.host.last() == 0x2eu8
            &&& refusals.homeserver_scheme <==> harness.len() == 0 && !accepted
            &&& refusals.not_on_harness <==> harness.len() > 0 && !accepted
            &&& refusals.onion_needs_tor <==> onion_host(homeserver.host) && (policy is Proxy
                || policy is Direct)
            &&& refusals.proxy_missing <==> (policy is TorExternal || policy is Proxy)
                && proxy is None
            &&& refusals.proxy_scheme <==> (policy is TorExternal || policy is Proxy)
                && proxy is Some && !spec_proxy_scheme_accepted(policy, proxy->0.scheme)
            &&& refusals.require_tor <==> require_tor && (policy is Direct || policy is Proxy)
            &&& refusals.tor_over_tor <==> (env is Tails || env is Whonix) && policy is Tor
            &&& refusals.proxy_port <==> policy is TorExternal && proxy is Some
                && proxy->0.port is None
            &&& answer.may_start <==> !(refusals.homeserver_scheme || refusals.not_on_harness
                || refusals.onion_needs_tor || refusals.proxy_missing || refusals.proxy_scheme
                || refusals.require_tor || refusals.tor_over_tor || refusals.proxy_port
                || refusals.onion_trailing_dot)
            &&& answer.may_start ==> accepted && policy_in(answer.allowed, policy)
            &&& answer.allowed == spec_allowed_policies(homeserver.host, require_tor, env)
        }),
{
}

/// NP-7. The decision refuses nothing else: a `direct` account with an
/// accepted homeserver that is not an onion address starts unless
/// `network.tor.required` is on, whatever the environment and the proxy URL.
pub proof fn lemma_np7_direct_account_starts(
    homeserver: UrlModel,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    requires
        spec_homeserver_accepted(homeserver, harness),
        !onion_host(homeserver.host),
    ensures
        spec_policy(
            homeserver,
            NetworkPolicy::Direct,
            proxy,
            require_tor,
            env,
            default_policy,
            harness,
        ).may_start <==> !require_tor,
{
}

/// NP-8. A `tor-external` SOCKS URL names its port: an account with that
/// policy whose SOCKS URL names none does not start, whatever the URL's scheme
/// and host and whatever the other rules say. So a `tor-external` account
/// that may start has a `socks5h` URL with a port. The flag is never set for
/// another policy: `proxy` reads its URL's scheme alone, and `tor` and
/// `direct` read no proxy URL.
pub proof fn lemma_np8_tor_external_socks_url_names_its_port(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: Option<UrlModel>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let refusals = spec_refusals(homeserver, policy, proxy, require_tor, env, harness);
            let answer = spec_policy(
                homeserver,
                policy,
                proxy,
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& answer.refusals == refusals
            &&& refusals.proxy_port <==> policy is TorExternal && proxy is Some
                && proxy->0.port is None
            &&& refusals.proxy_port ==> !answer.may_start
            &&& policy is Tor || policy is Proxy || policy is Direct ==> !refusals.proxy_port
            &&& answer.may_start && policy is TorExternal ==> proxy is Some && proxy->0.port is Some
                && same_folded(proxy->0.scheme, socks5h())
        }),
{
}

/// NP-8. The port of a proxy URL decides that one flag and nothing else: two
/// proxy URLs that differ only in their port get the same answer but for
/// `proxy_port` and, through it, `may_start`. Which port a URL names plays no
/// part, only whether it names one, and under any policy but `tor-external`
/// not even that.
pub proof fn lemma_np8_port_decides_one_flag(
    homeserver: UrlModel,
    policy: NetworkPolicy,
    proxy: UrlModel,
    port: Option<u16>,
    require_tor: bool,
    env: Environment,
    default_policy: NetworkPolicy,
    harness: Seq<UrlModel>,
)
    ensures
        ({
            let other = UrlModel { scheme: proxy.scheme, host: proxy.host, port };
            let a = spec_policy(
                homeserver,
                policy,
                Some(proxy),
                require_tor,
                env,
                default_policy,
                harness,
            );
            let b = spec_policy(
                homeserver,
                policy,
                Some(other),
                require_tor,
                env,
                default_policy,
                harness,
            );
            &&& b.refusals == PolicyRefusals { proxy_port: b.refusals.proxy_port, ..a.refusals }
            &&& b.homeserver_accepted == a.homeserver_accepted
            &&& b.allowed == a.allowed
            &&& b.preselection == a.preselection
            &&& proxy.port is Some && port is Some ==> b == a
            &&& !(policy is TorExternal) ==> b == a
        }),
{
}

} // verus!
