// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Redirect hops: whether a client follows a redirect.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md),
//! "Redirect hops", properties EG-16 to EG-20 with EG-25, EG-26 and EG-28,
//! which state egress property 7 of privacy-and-security.md. reqwest follows
//! redirects inside the client, where neither matrix-sdk nor `kyubi-net`
//! sees the hop. So every client
//! gets a custom redirect policy whose closure asks [`redirect_hop`] and
//! follows the hop exactly when the answer says so. The closure keeps the
//! [`EgressPermit`] the client was built with and passes, for each attempt:
//!
//! - `from`, the URL that answered with the redirect: the last of the URLs
//!   the chain has requested;
//! - `to`, the URL the redirect names;
//! - `chain_len`, how many URLs the chain has requested, the first one
//!   included.
//!
//! A URL library splits each URL into scheme, host and port (EX-5), and the
//! shell passes the parts as they come: it lowercases nothing and strips
//! nothing. A URL that does not split, because it has no host, is passed as
//! `None`, and so is a `from` that does not exist.
//!
//! A hop is followed exactly when it fails none of six rules. Each has its
//! flag in [`HopRefusals`], and a hop that fails several has several set:
//!
//! 1. EG-16: a hop from `https` to `http` is refused, unless the next host
//!    ends in `.onion`. Over Tor to a clear-web host such a hop would send
//!    the request to the exit in plain text; an onion service is reached over
//!    `http` and encrypted by Tor.
//! 2. EG-25: a hop from `http` on a host that ends in `.onion` to `http` on
//!    another host is refused. The request to the onion service was
//!    encrypted by Tor; the next one would be plain HTTP to a host the
//!    service chose.
//! 3. EG-17 as EG-26 reads it: on an isolated slot, the route
//!    `Tor(PerDestination)`, a hop to another host is refused, and there a
//!    host that differs in a trailing dot is another host. The slot's
//!    credentials and circuit belong to one destination host, and a second
//!    host must not be reached on them.
//! 4. EG-18: a hop is refused once the chain has requested more than
//!    [`MAX_REDIRECT_HOPS`] URLs, so a chain follows at most that many hops.
//! 5. EG-19: a hop one of whose URLs did not split is refused.
//! 6. EG-28: a hop from or to an onion host written with trailing dots is
//!    refused, on every route and whatever the schemes (D822).
//!
//! Schemes and hosts are compared as the account policy compares them
//! (NP-1): as UTF-8 bytes with `A` to `Z` folded to `a` to `z`, a host
//! without its trailing dots. So `Example.ORG.` and `example.org` are one
//! host, and `name.onion.` ends in `.onion`: rules 1 and 2 still read it as
//! an onion host, and rule 6 refuses the hop. The rule of an isolated slot
//! alone counts the trailing dots (EG-26): to it `example.org.` and
//! `example.org` are two hosts, and `Example.ORG` and `example.org` one.
use super::{EgressPermit, Route, Slot};
#[cfg(verus_only)]
use super::{PermitFacts, permit_safe};
#[cfg(verus_only)]
use crate::network::{UrlModel, dotted_onion, http, https, onion_host, same_folded, same_host};
use crate::network::{
    UrlParts, eq_folded, is_dotted_onion, is_http, is_https, is_onion, is_same_host, utf8,
};
use vstd::prelude::*;

verus! {

/// EG-18. The most redirect hops one request follows. It is reqwest's own
/// default, `redirect::Policy::limited(10)`, which a custom policy replaces
/// and which matrix-sdk's own HTTP client keeps. With the same limit a kyubi
/// client follows a chain exactly as far as any other matrix-rust-sdk client
/// does, so a server cannot tell it apart by the length of a chain (D23).
pub const MAX_REDIRECT_HOPS: usize = 10;

/// EG-17. Whether a route is an isolated slot: Tor, on a slot of its own for
/// one destination host.
pub closed spec fn isolated(route: Route) -> bool {
    route == Route::Tor(Slot::PerDestination)
}

/// EG-16. Whether a hop is a downgrade: from `https` to `http`, to a host
/// that does not end in `.onion`.
pub closed spec fn spec_downgrade(from: UrlModel, to: UrlModel) -> bool {
    same_folded(from.scheme, https()) && same_folded(to.scheme, http()) && !onion_host(to.host)
}

/// EG-25. Whether a hop leaves an onion host in plain HTTP: from `http` on a
/// host that ends in `.onion` to `http` on another host, the two hosts
/// compared as NP-1 compares them, without their trailing dots.
pub closed spec fn spec_off_onion(from: UrlModel, to: UrlModel) -> bool {
    same_folded(from.scheme, http()) && onion_host(from.host) && same_folded(to.scheme, http())
        && !same_host(from.host, to.host)
}

/// EG-26. Whether two hosts are one host to an isolated slot: the same
/// bytes with `A` to `Z` folded, every trailing dot counted.
pub closed spec fn same_slot_host(a: Seq<u8>, b: Seq<u8>) -> bool {
    same_folded(a, b)
}

/// EG-28. Whether a hop touches an onion host written with trailing dots:
/// the current host, the next one or both. The schemes play no part.
pub closed spec fn spec_onion_trailing_dot(from: UrlModel, to: UrlModel) -> bool {
    dotted_onion(from.host) || dotted_onion(to.host)
}

/// EG-16 to EG-19, EG-25, EG-26, EG-28. Every rule a hop can fail, one flag
/// for each, set exactly when its rule fails. `route` is the route of the
/// client's permit, `from` and `to` are the current and the next URL, `None`
/// where the URL did not split, and `chain_len` is the number of URLs the
/// chain has requested.
pub closed spec fn spec_hop_refusals(
    route: Route,
    from: Option<UrlModel>,
    to: Option<UrlModel>,
    chain_len: int,
) -> HopRefusals {
    HopRefusals {
        unsplit: from is None || to is None,
        downgrade: from is Some && to is Some && spec_downgrade(from->0, to->0),
        off_onion: from is Some && to is Some && spec_off_onion(from->0, to->0),
        other_host: isolated(route) && from is Some && to is Some && !same_slot_host(
            from->0.host,
            to->0.host,
        ),
        too_many: chain_len > MAX_REDIRECT_HOPS,
        onion_trailing_dot: from is Some && to is Some && spec_onion_trailing_dot(from->0, to->0),
    }
}

/// Whether `refusals` names at least one failed rule.
pub closed spec fn refuses_hop(refusals: HopRefusals) -> bool {
    refusals.unsplit || refusals.downgrade || refusals.off_onion || refusals.other_host
        || refusals.too_many || refusals.onion_trailing_dot
}

/// EG-16 to EG-20, EG-25, EG-26, EG-28. The whole answer: the hop is followed
/// exactly when no rule of [`spec_hop_refusals`] fails.
/// privacy-and-security.md states only the refusals; that nothing else is
/// refused is this function's reading, and the owner's answer to Q119 names
/// two hops that stay followed.
pub closed spec fn spec_hop(
    route: Route,
    from: Option<UrlModel>,
    to: Option<UrlModel>,
    chain_len: int,
) -> HopAnswer {
    let refusals = spec_hop_refusals(route, from, to, chain_len);
    HopAnswer { follow: !refuses_hop(refusals), refusals }
}

/// A URL of a hop as the decision sees it: `None` for one that did not split.
pub open spec fn hop_url(url: Option<&UrlParts>) -> Option<UrlModel> {
    match url {
        Some(parts) => Some(parts@),
        None => None,
    }
}

/// Whether the hop from `urls[i]` to `urls[i + 1]` is followed on `route`,
/// when the shell passes the count it must: by then the chain has requested
/// `i + 1` URLs.
pub closed spec fn spec_hop_at(route: Route, urls: Seq<UrlModel>, i: int) -> bool {
    spec_hop(route, Some(urls[i]), Some(urls[i + 1]), i + 1).follow
}

/// EG-17, EG-18. A redirect chain every hop of which was followed on `route`:
/// `urls[0]` is the URL the request began with, and each later one is the
/// next URL of a hop that [`spec_hop`] follows.
pub closed spec fn spec_chain_followed(route: Route, urls: Seq<UrlModel>) -> bool {
    forall|i: int| 0 <= i && i + 1 < urls.len() ==> #[trigger] spec_hop_at(route, urls, i)
}

/// Why a redirect hop is not followed: one flag for each rule, set exactly
/// when the hop fails that rule (EG-20).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HopRefusals {
    /// EG-19. The current or the next URL did not split into a scheme and a
    /// host, or there is no current URL.
    pub unsplit: bool,
    /// EG-16. The hop goes from `https` to `http`, and the next host does not
    /// end in `.onion`.
    pub downgrade: bool,
    /// EG-25. The hop goes from `http` on a host that ends in `.onion` to
    /// `http` on another host.
    pub off_onion: bool,
    /// EG-17, EG-26. The client is on an isolated slot and the next host is
    /// another host than the current one, a trailing dot counted.
    pub other_host: bool,
    /// EG-18. The chain has requested more than [`MAX_REDIRECT_HOPS`] URLs.
    pub too_many: bool,
    /// EG-28. The current or the next host ends in `.onion` and one or more
    /// dots after it.
    pub onion_trailing_dot: bool,
}

/// The answer of [`redirect_hop`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HopAnswer {
    /// Whether the client follows the hop: exactly when no flag of
    /// `refusals` is set.
    pub follow: bool,
    /// EG-20. Every rule the hop fails.
    pub refusals: HopRefusals,
}

/// Decides whether a client follows a redirect. `permit` is the permit the
/// client was built with, `from` the URL that answered with the redirect,
/// `to` the URL it names, each `None` when it did not split into a scheme and
/// a host, and `chain_len` the number of URLs the chain has requested, the
/// first included: the length of reqwest's `Attempt::previous()`.
///
/// - EG-16: a hop from `https` to `http` is refused unless the next host
///   ends in `.onion`.
/// - EG-25: a hop from `http` on a host that ends in `.onion` to `http` on
///   another host is refused, on every route.
/// - EG-17, EG-26: on an isolated slot, the permit's route
///   `Tor(PerDestination)`, a hop to another host is refused, and a host
///   that differs in a trailing dot is another host. With EG-4, a `tor` or
///   `tor-external` client built for a third party never follows a hop to
///   another host.
/// - EG-18: a hop is refused when `chain_len` is more than
///   [`MAX_REDIRECT_HOPS`], so the eleventh hop of a chain is refused and the
///   first ten are not, as under reqwest's default policy.
/// - EG-19: a hop with a URL that did not split is refused.
/// - EG-20: the function has no precondition and never panics, its answer
///   depends only on its arguments, the hop is followed exactly when no
///   refusal flag is set, and each flag is set exactly when its rule fails.
/// - EG-28: a hop from or to a host that ends in `.onion` and one or more
///   dots after it is refused, on every route and whatever the schemes.
/// - Q119, as answered, less what EG-28 refuses: within the hop limit and off
///   an isolated slot, a hop to a host that ends in `.onion` from one that
///   does not is followed, and so is a hop from `http` to `http` that starts
///   on a host that does not end in `.onion`, to another host too.
///
/// Schemes and hosts compare ASCII case-insensitively, a host without its
/// trailing dots, but for the rule of an isolated slot, which counts them.
/// The ports play no part.
pub fn redirect_hop(
    permit: &EgressPermit,
    from: Option<&UrlParts>,
    to: Option<&UrlParts>,
    chain_len: usize,
) -> (r: HopAnswer)
    ensures
        r == spec_hop(permit@.route, hop_url(from), hop_url(to), chain_len as int),
        ({
            let facts = permit@;
            let split = from is Some && to is Some;
            // EG-19. A URL that did not split.
            &&& r.refusals.unsplit
                <==> !split
            // EG-16. No hop from `https` to `http`, except to an onion host.
            &&& r.refusals.downgrade <==> split && same_folded(from->0@.scheme, https())
                && same_folded(to->0@.scheme, http()) && !onion_host(
                to->0@.host,
            )
            // EG-25. No plain hop off an onion host.
            &&& r.refusals.off_onion <==> split && same_folded(from->0@.scheme, http())
                && onion_host(from->0@.host) && same_folded(to->0@.scheme, http()) && !same_host(
                from->0@.host,
                to->0@.host,
            )
            // EG-17, EG-26. An isolated slot stays on its host, and a
            // trailing dot makes another host.
            &&& r.refusals.other_host <==> facts.route == Route::Tor(Slot::PerDestination) && split
                && !same_folded(
                from->0@.host,
                to->0@.host,
            )
            // EG-17 and EG-26 with EG-4. A third party's client over Tor is
            // on an isolated slot.
            &&& (facts.policy is Tor || facts.policy is TorExternal) && facts.dest is ThirdParty
                && r.follow ==> same_folded(
                from->0@.host,
                to->0@.host,
            )
            // EG-18. The hop limit.
            &&& r.refusals.too_many <==> chain_len
                > MAX_REDIRECT_HOPS
            // EG-28. No onion host written with trailing dots, before the hop
            // or after it, on any route.
            &&& r.refusals.onion_trailing_dot <==> split && ((onion_host(from->0@.host)
                && from->0@.host.last() == 0x2eu8) || (onion_host(to->0@.host) && to->0@.host.last()
                == 0x2eu8))
            // EG-20. Followed exactly when no rule refuses.
            &&& r.follow <==> !(r.refusals.unsplit || r.refusals.downgrade || r.refusals.off_onion
                || r.refusals.other_host || r.refusals.too_many || r.refusals.onion_trailing_dot)
            &&& r.follow ==> split && chain_len
                <= MAX_REDIRECT_HOPS
            // Q119, as answered. A hop to an onion host from another kind
            // of host stays followed off an isolated slot, unless the onion
            // host is written with trailing dots (EG-28).
            &&& split && chain_len <= MAX_REDIRECT_HOPS && facts.route != Route::Tor(
                Slot::PerDestination,
            ) && onion_host(to->0@.host) && !onion_host(from->0@.host) && to->0@.host.last()
                != 0x2eu8
                ==> r.follow
            // Q119, as answered. So does a hop from `http` to `http` that
            // does not start on an onion host.
            &&& split && chain_len <= MAX_REDIRECT_HOPS && facts.route != Route::Tor(
                Slot::PerDestination,
            ) && same_folded(from->0@.scheme, http()) && same_folded(to->0@.scheme, http())
                && !onion_host(from->0@.host) && !(onion_host(to->0@.host) && to->0@.host.last()
                == 0x2eu8) ==> r.follow
        }),
{
    let facts = permit.facts();
    let on_isolated_slot = matches!(facts.route, Route::Tor(Slot::PerDestination));
    let (unsplit, downgrade, off_onion, other_host, onion_trailing_dot) = match from {
        Some(current) => match to {
            Some(next) => {
                let current_scheme = utf8(current.scheme.as_str());
                let current_host = utf8(current.host.as_str());
                let next_scheme = utf8(next.scheme.as_str());
                let next_host = utf8(next.host.as_str());
                (
                    false,
                    is_https(current_scheme) && is_http(next_scheme) && !is_onion(next_host),
                    is_http(current_scheme) && is_onion(current_host) && is_http(next_scheme)
                        && !is_same_host(current_host, next_host),
                    on_isolated_slot && !eq_folded(current_host, next_host),
                    is_dotted_onion(current_host) || is_dotted_onion(next_host),
                )
            },
            None => (true, false, false, false, false),
        },
        None => (true, false, false, false, false),
    };
    let too_many = chain_len > MAX_REDIRECT_HOPS;
    proof {
        // `http` and `https` differ in length, so no scheme is both.
        crate::network::lemma_np1_words_are_their_ascii_bytes();
        if let Some(current) = from {
            crate::network::lemma_np1_comparison_is_ascii_case_insensitive(current@.scheme, http());
            crate::network::lemma_np1_comparison_is_ascii_case_insensitive(
                current@.scheme,
                https(),
            );
            crate::network::lemma_dotted_onion(current@.host);
        }
        if let Some(next) = to {
            crate::network::lemma_dotted_onion(next@.host);
        }
    }
    HopAnswer {
        follow: !(unsplit || downgrade || off_onion || other_host || too_many
            || onion_trailing_dot),
        refusals: HopRefusals {
            unsplit,
            downgrade,
            off_onion,
            other_host,
            too_many,
            onion_trailing_dot,
        },
    }
}

/// Two hosts that are one host to an isolated slot are one host as NP-1
/// compares them: equal bytes with `A` to `Z` folded end in a dot together,
/// so they keep their equality once their trailing dots are gone.
proof fn lemma_same_folded_is_same_host(a: Seq<u8>, b: Seq<u8>)
    requires
        same_folded(a, b),
    ensures
        same_host(a, b),
{
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(a, b);
    crate::network::lemma_np1_trailing_dots_are_ignored(a);
    crate::network::lemma_np1_trailing_dots_are_ignored(b);
    crate::network::lemma_np1_same_host_is_an_equivalence(a, b, b);
    let da = crate::network::dotless(a);
    let db = crate::network::dotless(b);
    // A byte folds to a dot exactly when it is a dot.
    assert forall|i: int| 0 <= i < a.len() implies (#[trigger] a[i] == 0x2eu8) == (b[i]
        == 0x2eu8) by {
        assert(crate::network::fold(a[i]) == crate::network::fold(b[i]));
    }
    if da.len() < db.len() {
        assert(db.last() == b[db.len() - 1]);
        assert(a[db.len() - 1] == 0x2eu8);
    }
    if db.len() < da.len() {
        assert(da.last() == a[da.len() - 1]);
        assert(b[da.len() - 1] == 0x2eu8);
    }
    assert(da.len() == db.len());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(da, db);
    assert forall|i: int| 0 <= i < da.len() implies crate::network::fold(#[trigger] da[i])
        == crate::network::fold(db[i]) by {
        assert(da[i] == a[i]);
        assert(db[i] == b[i]);
    }
}

/// EG-16. No downgrade except to an onion host: a hop from `https` to `http`
/// whose next host does not end in `.onion` is refused, on every route and
/// wherever it stands in its chain, and the refusal says so. The rule refuses
/// nothing else: a hop to an onion host, a hop that does not start at
/// `https`, and a hop that does not go to `http` are no downgrade. So a hop
/// from `http` to `http` is not one, and neither is one from `https` to
/// `https`.
pub proof fn lemma_eg16_no_downgrade_except_to_onion(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, Some(from), Some(to), chain_len);
            let down = same_folded(from.scheme, https()) && same_folded(to.scheme, http());
            &&& answer.refusals.downgrade <==> down && !onion_host(to.host)
            &&& down && !onion_host(to.host) ==> !answer.follow
            &&& onion_host(to.host) ==> !answer.refusals.downgrade
            &&& same_folded(from.scheme, http()) ==> !answer.refusals.downgrade
            &&& same_folded(to.scheme, https()) ==> !answer.refusals.downgrade
        }),
{
    // `http` and `https` differ in length, so no scheme is both.
    crate::network::lemma_np1_words_are_their_ascii_bytes();
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, https());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, https());
}

/// EG-16. What the downgrade rule reads: the two schemes and the next host,
/// and nothing else. The route, the place in the chain, the current host and
/// both ports play no part.
pub proof fn lemma_eg16_downgrade_reads_schemes_and_next_host(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
    other_route: Route,
    other_from: UrlModel,
    other_to: UrlModel,
    other_chain_len: int,
)
    requires
        other_from.scheme == from.scheme,
        other_to.scheme == to.scheme,
        other_to.host == to.host,
    ensures
        spec_hop(route, Some(from), Some(to), chain_len).refusals.downgrade == spec_hop(
            other_route,
            Some(other_from),
            Some(other_to),
            other_chain_len,
        ).refusals.downgrade,
{
}

/// EG-17, EG-26. An isolated slot stays on its host: on the route
/// `Tor(PerDestination)` a hop to another host is refused, whatever the
/// schemes and wherever the hop stands in its chain, and the refusal says so.
/// Two hosts are one host here exactly when they are the same bytes with `A`
/// to `Z` folded. A hop to the same host is not refused by this rule, and on
/// every other route the rule refuses nothing.
pub proof fn lemma_eg17_isolated_slot_stays_on_its_host(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, Some(from), Some(to), chain_len);
            &&& answer.refusals.other_host <==> route == Route::Tor(Slot::PerDestination)
                && !same_folded(from.host, to.host)
            &&& route == Route::Tor(Slot::PerDestination) && !same_folded(from.host, to.host)
                ==> !answer.follow
            &&& same_folded(from.host, to.host) ==> !answer.refusals.other_host
            &&& route != Route::Tor(Slot::PerDestination) ==> !answer.refusals.other_host
            &&& isolated(route) <==> route == Route::Tor(Slot::PerDestination)
            &&& same_slot_host(from.host, to.host) <==> same_folded(from.host, to.host)
        }),
{
}

/// EG-26. The rule of an isolated slot refuses every hop it refused before
/// trailing dots counted, and one kind more. Two hosts that are one host to
/// an isolated slot are one host as NP-1 compares them, so a hop to what
/// NP-1 calls another host is still refused; and a host is another host than
/// itself with a dot added at its end, on which the two comparisons differ.
pub proof fn lemma_eg26_a_trailing_dot_is_another_host(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    ensures
        same_slot_host(from.host, to.host) ==> same_host(from.host, to.host),
        route == Route::Tor(Slot::PerDestination) && !same_host(from.host, to.host) ==> spec_hop(
            route,
            Some(from),
            Some(to),
            chain_len,
        ).refusals.other_host,
        ({
            let dotted = UrlModel {
                scheme: to.scheme,
                host: from.host.push(0x2eu8),
                port: to.port,
            };
            let there = spec_hop(route, Some(from), Some(dotted), chain_len);
            let back = spec_hop(route, Some(dotted), Some(from), chain_len);
            &&& same_host(from.host, dotted.host)
            &&& !same_slot_host(from.host, dotted.host)
            &&& there.refusals.other_host <==> route == Route::Tor(Slot::PerDestination)
            &&& back.refusals.other_host <==> route == Route::Tor(Slot::PerDestination)
            &&& route == Route::Tor(Slot::PerDestination) ==> !there.follow && !back.follow
        }),
{
    if same_slot_host(from.host, to.host) {
        lemma_same_folded_is_same_host(from.host, to.host);
    }
    if route == Route::Tor(Slot::PerDestination) && !same_host(from.host, to.host) {
        crate::network::lemma_np1_comparison_is_an_equivalence(from.host, to.host, to.host);
        if same_folded(from.host, to.host) {
            lemma_same_folded_is_same_host(from.host, to.host);
        }
    }
    let dotted = from.host.push(0x2eu8);
    crate::network::lemma_np1_same_host_is_an_equivalence(from.host, from.host, from.host);
    crate::network::lemma_np1_same_host_is_an_equivalence(from.host, dotted, from.host);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.host, dotted);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(dotted, from.host);
}

/// EG-17 and EG-26 with EG-4. A permit's route is an isolated slot exactly
/// when it is a `tor` or `tor-external` permit for a third party. So the
/// client such a permit builds never follows a hop to another host, a
/// trailing dot counted, whichever way the shell reads the route.
pub proof fn lemma_eg17_third_party_over_tor_stays_on_its_host(
    facts: PermitFacts,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    requires
        permit_safe(facts),
    ensures
        isolated(facts.route) <==> (facts.policy is Tor || facts.policy is TorExternal)
            && facts.dest is ThirdParty,
        (facts.policy is Tor || facts.policy is TorExternal) && facts.dest is ThirdParty
            && spec_hop(facts.route, Some(from), Some(to), chain_len).follow ==> same_folded(
            from.host,
            to.host,
        ),
{
}

/// EG-17, EG-26. Along a chain every hop of which was followed on an
/// isolated slot, every URL is on the host of the first, a trailing dot
/// counted: the requests of one chain all go to the slot's one destination
/// host, under one spelling of its name but for the case of its letters.
pub proof fn lemma_eg17_followed_chain_stays_on_one_host(route: Route, urls: Seq<UrlModel>, j: int)
    requires
        route == Route::Tor(Slot::PerDestination),
        spec_chain_followed(route, urls),
        0 <= j < urls.len(),
    ensures
        same_folded(urls[0].host, urls[j].host),
        same_host(urls[0].host, urls[j].host),
    decreases j,
{
    if j == 0 {
        crate::network::lemma_np1_comparison_is_an_equivalence(
            urls[0].host,
            urls[0].host,
            urls[0].host,
        );
    } else {
        lemma_eg17_followed_chain_stays_on_one_host(route, urls, j - 1);
        assert(spec_hop_at(route, urls, j - 1));
        crate::network::lemma_np1_comparison_is_an_equivalence(
            urls[0].host,
            urls[j - 1].host,
            urls[j].host,
        );
    }
    lemma_same_folded_is_same_host(urls[0].host, urls[j].host);
}

/// EG-18. The hop limit: a hop is refused when the chain has requested more
/// than [`MAX_REDIRECT_HOPS`] URLs, which is ten, whatever the URLs and the
/// route, and the refusal says so. Up to ten the rule refuses nothing.
pub proof fn lemma_eg18_hop_limit(
    route: Route,
    from: Option<UrlModel>,
    to: Option<UrlModel>,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, from, to, chain_len);
            &&& MAX_REDIRECT_HOPS == 10
            &&& answer.refusals.too_many <==> chain_len > 10
            &&& chain_len > 10 ==> !answer.follow
        }),
{
}

/// EG-18. A chain follows at most ten hops: a chain every hop of which was
/// followed holds at most eleven URLs, the one the request began with and
/// ten more.
pub proof fn lemma_eg18_followed_chain_has_at_most_ten_hops(route: Route, urls: Seq<UrlModel>)
    requires
        spec_chain_followed(route, urls),
    ensures
        urls.len() <= MAX_REDIRECT_HOPS + 1,
{
    if urls.len() > MAX_REDIRECT_HOPS + 1 {
        // The eleventh hop, from `urls[10]`, is asked with eleven URLs
        // requested.
        assert(spec_hop_at(route, urls, MAX_REDIRECT_HOPS as int));
    }
}

/// EG-19. A URL that did not split: a hop whose current or next URL is
/// missing is refused on every route and wherever it stands in its chain, and
/// the refusal says so. The rules that read the URLs then say nothing.
pub proof fn lemma_eg19_unsplit_url_is_refused(
    route: Route,
    from: Option<UrlModel>,
    to: Option<UrlModel>,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, from, to, chain_len);
            &&& answer.refusals.unsplit <==> from is None || to is None
            &&& from is None || to is None ==> !answer.follow && !answer.refusals.downgrade
                && !answer.refusals.off_onion && !answer.refusals.other_host
                && !answer.refusals.onion_trailing_dot
        }),
{
}

/// EG-20. A refusal lists every rule that failed: each flag is set exactly
/// when its own rule fails, whatever the other rules say, and the hop is
/// followed exactly when no flag is set.
pub proof fn lemma_eg20_refusal_lists_every_failed_rule(
    route: Route,
    from: Option<UrlModel>,
    to: Option<UrlModel>,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, from, to, chain_len);
            let refusals = answer.refusals;
            let split = from is Some && to is Some;
            &&& refusals == spec_hop_refusals(route, from, to, chain_len)
            &&& refusals.unsplit <==> !split
            &&& refusals.downgrade <==> split && same_folded(from->0.scheme, https())
                && same_folded(to->0.scheme, http()) && !onion_host(to->0.host)
            &&& refusals.off_onion <==> split && same_folded(from->0.scheme, http()) && onion_host(
                from->0.host,
            ) && same_folded(to->0.scheme, http()) && !same_host(from->0.host, to->0.host)
            &&& refusals.other_host <==> route == Route::Tor(Slot::PerDestination) && split
                && !same_folded(from->0.host, to->0.host)
            &&& refusals.too_many <==> chain_len > MAX_REDIRECT_HOPS
            &&& refusals.onion_trailing_dot <==> split && ((onion_host(from->0.host)
                && from->0.host.last() == 0x2eu8) || (onion_host(to->0.host) && to->0.host.last()
                == 0x2eu8))
            &&& answer.follow <==> !(refusals.unsplit || refusals.downgrade || refusals.off_onion
                || refusals.other_host || refusals.too_many || refusals.onion_trailing_dot)
            &&& refuses_hop(refusals) <==> !answer.follow
        }),
{
    if let Some(a) = from {
        crate::network::lemma_dotted_onion(a.host);
    }
    if let Some(b) = to {
        crate::network::lemma_dotted_onion(b.host);
    }
}

/// EG-20. The decision refuses nothing else. Within the hop limit, a hop
/// between two `https` URLs is followed on every route but an isolated slot.
/// So is one between two `http` URLs, to another host too, unless it starts
/// on a host that ends in `.onion` and goes to another host (EG-25). On an
/// isolated slot each is followed exactly when it also stays on its host, a
/// trailing dot counted (EG-26). None is followed from or to an onion host
/// written with trailing dots (EG-28).
pub proof fn lemma_eg20_plain_hops_are_followed(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    requires
        chain_len <= MAX_REDIRECT_HOPS,
        same_folded(from.scheme, to.scheme),
        same_folded(to.scheme, https()) || same_folded(to.scheme, http()),
    ensures
        spec_hop(route, Some(from), Some(to), chain_len).follow <==> (route != Route::Tor(
            Slot::PerDestination,
        ) || same_folded(from.host, to.host)) && !(same_folded(to.scheme, http()) && onion_host(
            from.host,
        ) && !same_host(from.host, to.host)) && !(onion_host(from.host) && from.host.last()
            == 0x2eu8) && !(onion_host(to.host) && to.host.last() == 0x2eu8),
{
    crate::network::lemma_dotted_onion(from.host);
    crate::network::lemma_dotted_onion(to.host);
    lemma_eg16_no_downgrade_except_to_onion(route, from, to, chain_len);
    crate::network::lemma_np1_comparison_is_an_equivalence(from.scheme, to.scheme, http());
}

/// EG-25. No plain hop off an onion host: a hop from `http` on a host that
/// ends in `.onion` to `http` on another host is refused, on every route and
/// wherever it stands in its chain, and the refusal says so. The rule
/// refuses nothing else: a hop that starts on a host that does not end in
/// `.onion`, a hop that stays on its host, a hop that starts at `https` and
/// a hop that goes to `https` are none of its business.
pub proof fn lemma_eg25_no_plain_hop_off_an_onion_host(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    ensures
        ({
            let answer = spec_hop(route, Some(from), Some(to), chain_len);
            let plain = same_folded(from.scheme, http()) && same_folded(to.scheme, http());
            &&& answer.refusals.off_onion <==> plain && onion_host(from.host) && !same_host(
                from.host,
                to.host,
            )
            &&& plain && onion_host(from.host) && !same_host(from.host, to.host) ==> !answer.follow
            &&& !onion_host(from.host) ==> !answer.refusals.off_onion
            &&& same_host(from.host, to.host) ==> !answer.refusals.off_onion
            &&& same_folded(from.scheme, https()) ==> !answer.refusals.off_onion
            &&& same_folded(to.scheme, https()) ==> !answer.refusals.off_onion
        }),
{
    // `http` and `https` differ in length, so no scheme is both.
    crate::network::lemma_np1_words_are_their_ascii_bytes();
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, https());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, https());
}

/// EG-25. What the rule reads: the two schemes and the two hosts, and
/// nothing else. The route, the place in the chain and both ports play no
/// part, and neither does whether the next host ends in `.onion`: a hop from
/// one onion host to another in plain HTTP is refused as one to a clear-web
/// host is.
pub proof fn lemma_eg25_off_onion_reads_schemes_and_hosts(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
    other_route: Route,
    other_from: UrlModel,
    other_to: UrlModel,
    other_chain_len: int,
)
    requires
        other_from.scheme == from.scheme,
        other_from.host == from.host,
        other_to.scheme == to.scheme,
        other_to.host == to.host,
    ensures
        spec_hop(route, Some(from), Some(to), chain_len).refusals.off_onion == spec_hop(
            other_route,
            Some(other_from),
            Some(other_to),
            other_chain_len,
        ).refusals.off_onion,
        same_folded(from.scheme, http()) && same_folded(to.scheme, http()) && onion_host(from.host)
            && onion_host(to.host) && !same_host(from.host, to.host) ==> spec_hop(
            route,
            Some(from),
            Some(to),
            chain_len,
        ).refusals.off_onion,
{
}

/// EG-25, EG-26. The hops the owner's answer to Q119 keeps followed. Within
/// the hop limit and off an isolated slot, a hop to a host that ends in
/// `.onion` from a host that does not is followed, whatever the schemes: a
/// `direct` or `proxy` client's request then fails at resolution. And a hop
/// from `http` to `http` that starts on a host that does not end in `.onion`
/// is followed, to another host too, which the leak harness relies on. Since
/// D822 neither is, when the next host is an onion host written with trailing
/// dots (EG-28).
pub proof fn lemma_eg25_hops_the_answer_keeps_followed(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    requires
        chain_len <= MAX_REDIRECT_HOPS,
        route != Route::Tor(Slot::PerDestination),
    ensures
        onion_host(to.host) && to.host.last() != 0x2eu8 && !onion_host(from.host) ==> spec_hop(
            route,
            Some(from),
            Some(to),
            chain_len,
        ).follow,
        same_folded(from.scheme, http()) && same_folded(to.scheme, http()) && !onion_host(from.host)
            && !(onion_host(to.host) && to.host.last() == 0x2eu8) ==> spec_hop(
            route,
            Some(from),
            Some(to),
            chain_len,
        ).follow,
{
    crate::network::lemma_dotted_onion(from.host);
    crate::network::lemma_dotted_onion(to.host);
    // `http` and `https` differ in length, so no scheme is both.
    crate::network::lemma_np1_words_are_their_ascii_bytes();
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(from.scheme, https());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(to.scheme, https());
}

/// EG-28. No hop from or to an onion host written with trailing dots: put one
/// more dot after an onion host, and a hop to it and a hop from it are both
/// refused, whatever the other URL, the schemes, the route and the place in
/// the chain, and the refusal says so. The onion host without the dot is none
/// of the rule's business, going to a clear-web host, dots or not, or to an
/// onion host written without.
pub proof fn lemma_eg28_no_hop_touches_a_dotted_onion(
    route: Route,
    onion: UrlModel,
    other: UrlModel,
    chain_len: int,
)
    requires
        onion_host(onion.host),
    ensures
        ({
            let dotted = UrlModel {
                scheme: onion.scheme,
                host: onion.host.push(0x2eu8),
                port: onion.port,
            };
            let there = spec_hop(route, Some(other), Some(dotted), chain_len);
            let back = spec_hop(route, Some(dotted), Some(other), chain_len);
            &&& there.refusals.onion_trailing_dot && !there.follow
            &&& back.refusals.onion_trailing_dot && !back.follow
        }),
        onion.host.last() != 0x2eu8 && (!onion_host(other.host) || other.host.last() != 0x2eu8)
            ==> !spec_hop(route, Some(onion), Some(other), chain_len).refusals.onion_trailing_dot,
{
    crate::network::lemma_dotted_onion(onion.host);
    crate::network::lemma_dotted_onion(other.host);
    crate::network::lemma_dotted_onion(onion.host.push(0x2eu8));
    crate::network::lemma_np1_onion_host_ends_in_dot_onion(onion.host);
}

/// EG-28. The rule refuses more and changes nothing else: two hops that differ
/// only in a dot after the next host, an onion host, get the same downgrade,
/// off-onion, split and hop-limit flags. So a hop the rules refused with the
/// dots is still refused, and by the same rules.
pub proof fn lemma_eg28_a_dot_moves_no_other_onion_rule(
    route: Route,
    from: UrlModel,
    to: UrlModel,
    chain_len: int,
)
    requires
        onion_host(to.host),
    ensures
        ({
            let dotted = UrlModel { scheme: to.scheme, host: to.host.push(0x2eu8), port: to.port };
            let plain = spec_hop(route, Some(from), Some(to), chain_len).refusals;
            let hop = spec_hop(route, Some(from), Some(dotted), chain_len);
            &&& hop.refusals == HopRefusals {
                onion_trailing_dot: true,
                other_host: hop.refusals.other_host,
                ..plain
            }
            &&& !hop.follow
        }),
{
    crate::network::lemma_dotted_onion(to.host.push(0x2eu8));
    crate::network::lemma_np1_onion_host_ends_in_dot_onion(to.host);
    crate::network::lemma_np1_same_host_is_an_equivalence(from.host, to.host, to.host);
}

} // verus!
