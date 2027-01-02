// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Link actions: which action a clicked link gets.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md), "Link
//! actions", properties LA-1 to LA-7. The shell splits the URL with a URL
//! library (EX-5) and runs the Matrix URI parser on `matrix:` and
//! `https://matrix.to/#/` links. It passes the scheme, whether that parser
//! accepted the link, and whether the link is a UNC path as [`LinkFacts`],
//! calls [`link_action`] with the account's network policy and the resolved
//! `network.tor.required`, and carries out the answer: it navigates in the
//! app, shows the confirmation with the full URL, copies the link, or does
//! nothing.
//!
//! The answer is a table over the link alone, in this order:
//!
//! 1. a Matrix link is opened in the app (LA-1);
//! 2. a UNC path or a `file` URL is refused (LA-4);
//! 3. a `magnet` link is copied (LA-3);
//! 4. an `https`, `http`, `ftp` or `mailto` link is confirmed where the
//!    account may hand a link to the system browser, and copied elsewhere
//!    (LA-2, LA-5, LA-6);
//! 5. a link of any other scheme is refused (LA-5).
//!
//! The policy and `network.tor.required` are read in row 4 alone, so they
//! only ever turn a confirmation into a copy.
use super::NetworkPolicy;
#[cfg(verus_only)]
use super::{Destination, EgressSettings, OsFetch, Stage, Transport};
use crate::network::{eq_folded, is_http, is_https, utf8};
#[cfg(verus_only)]
use crate::network::{fold, http, https, same_folded};
use vstd::prelude::*;

verus! {

/// The bytes of `magnet`.
pub closed spec fn magnet() -> Seq<u8> {
    seq![0x6du8, 0x61u8, 0x67u8, 0x6eu8, 0x65u8, 0x74u8]
}

/// The bytes of `file`.
pub closed spec fn file() -> Seq<u8> {
    seq![0x66u8, 0x69u8, 0x6cu8, 0x65u8]
}

/// The bytes of `ftp`.
pub closed spec fn ftp() -> Seq<u8> {
    seq![0x66u8, 0x74u8, 0x70u8]
}

/// The bytes of `mailto`.
pub closed spec fn mailto() -> Seq<u8> {
    seq![0x6du8, 0x61u8, 0x69u8, 0x6cu8, 0x74u8, 0x6fu8]
}

/// LA-4. Whether a link is a local path: the shell found a UNC path, or the
/// scheme is `file`. The core tests the scheme itself, so a `file` URL is a
/// local path whatever the shell's flag says.
pub closed spec fn local_path(link: LinkModel) -> bool {
    link.unc_path || same_folded(link.scheme, file())
}

/// LA-5. Whether a scheme is one whose links the system browser, or the
/// program the operating system picks, may be handed after a confirmation:
/// `https`, `http`, `ftp` or `mailto`, the schemes HS-2 keeps, less `magnet`.
pub closed spec fn confirmable_scheme(scheme: Seq<u8>) -> bool {
    same_folded(scheme, https()) || same_folded(scheme, http()) || same_folded(scheme, ftp())
        || same_folded(scheme, mailto())
}

/// LA-2, LA-6. Whether an account may hand a link to the operating system:
/// its policy is `proxy` or `direct`, and `network.tor.required` is off.
pub closed spec fn may_reach_browser(policy: NetworkPolicy, require_tor: bool) -> bool {
    (policy is Proxy || policy is Direct) && !require_tor
}

/// LA-1 to LA-6. The action of a link, as the table in the module's
/// description: the first row that fits decides.
pub closed spec fn spec_link_action(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
) -> LinkAction {
    if link.matrix {
        LinkAction::OpenInApp
    } else if local_path(link) {
        LinkAction::Refuse
    } else if same_folded(link.scheme, magnet()) {
        LinkAction::CopyOnly
    } else if confirmable_scheme(link.scheme) {
        if may_reach_browser(policy, require_tor) {
            LinkAction::Confirm { bypasses_proxy: policy is Proxy }
        } else {
            LinkAction::CopyOnly
        }
    } else {
        LinkAction::Refuse
    }
}

/// A clicked link as the decision sees it: the UTF-8 bytes of its scheme and
/// the two flags.
pub ghost struct LinkModel {
    /// The scheme's bytes, without the colon.
    pub scheme: Seq<u8>,
    /// Whether the Matrix URI parser accepted the link.
    pub matrix: bool,
    /// Whether the link is a UNC path.
    pub unc_path: bool,
}

/// What the shell found out about a clicked link. The scheme comes from a
/// message, so the type's `Debug` output omits it.
pub struct LinkFacts {
    /// The scheme a URL library split off (EX-5), without the colon. Compared
    /// ASCII case-insensitively. A UNC path has none; pass the empty string.
    pub scheme: String,
    /// Whether the Matrix URI parser accepted the link as a `matrix:` URI or
    /// an `https://matrix.to/#/` link. A `matrix.to` link the parser rejects
    /// is an ordinary `https` link (HS-3).
    pub matrix: bool,
    /// Whether the link is a UNC path, `\\host\share`. A `file` URL needs no
    /// flag: the decision reads its scheme.
    pub unc_path: bool,
}

impl View for LinkFacts {
    type V = LinkModel;

    open spec fn view(&self) -> LinkModel {
        LinkModel {
            scheme: vstd::utf8::encode_utf8(self.scheme@),
            matrix: self.matrix,
            unc_path: self.unc_path,
        }
    }
}

/// What a click on a link does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkAction {
    /// Navigate in the app to what the Matrix link names. Nothing is fetched.
    OpenInApp,
    /// Show the confirmation with the full URL, and hand the link to the
    /// operating system if the user agrees.
    Confirm {
        /// Whether the browser's traffic will miss the account's proxy, so
        /// that the confirmation can warn: set exactly for a `proxy` account.
        bypasses_proxy: bool,
    },
    /// Offer to copy the link, and never open it.
    CopyOnly,
    /// Do nothing.
    Refuse,
}

/// Whether a scheme is `magnet`.
pub(crate) fn is_magnet(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, magnet()),
{
    let word: [u8; 6] = [0x6d, 0x61, 0x67, 0x6e, 0x65, 0x74];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `file`.
pub(crate) fn is_file(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, file()),
{
    let word: [u8; 4] = [0x66, 0x69, 0x6c, 0x65];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `ftp`.
pub(crate) fn is_ftp(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, ftp()),
{
    let word: [u8; 3] = [0x66, 0x74, 0x70];
    eq_folded(scheme, word.as_slice())
}

/// Whether a scheme is `mailto`.
pub(crate) fn is_mailto(scheme: &[u8]) -> (r: bool)
    ensures
        r == same_folded(scheme@, mailto()),
{
    let word: [u8; 6] = [0x6d, 0x61, 0x69, 0x6c, 0x74, 0x6f];
    eq_folded(scheme, word.as_slice())
}

/// Decides what a click on a link does, for an account with network policy
/// `policy` while the resolved `network.tor.required` is `require_tor`.
///
/// The first row that fits decides:
///
/// 1. LA-1: a link the Matrix URI parser accepted is opened in the app, under
///    every policy.
/// 2. LA-4: a UNC path or a `file` URL is refused, under every policy and
///    whatever `require_tor` says.
/// 3. LA-3: a `magnet` link is copied, under every policy.
/// 4. LA-5: an `https`, `http`, `ftp` or `mailto` link is confirmed under
///    `proxy` and `direct` with `require_tor` off, with `bypasses_proxy` set
///    exactly under `proxy`. LA-2, LA-6: under `tor` and `tor-external`, and
///    under any policy with `require_tor` on, it is copied.
/// 5. LA-5: a link of any other scheme is refused, under every policy and
///    whatever `require_tor` says.
///
/// Schemes compare ASCII case-insensitively. LA-7: the function has no
/// precondition, never panics, and its answer depends only on its arguments.
pub fn link_action(link: &LinkFacts, policy: NetworkPolicy, require_tor: bool) -> (r: LinkAction)
    ensures
        r == spec_link_action(link@, policy, require_tor),
        ({
            let scheme = link@.scheme;
            let local = link.unc_path || same_folded(scheme, file());
            let magnet_link = same_folded(scheme, magnet());
            let known = same_folded(scheme, https()) || same_folded(scheme, http()) || same_folded(
                scheme,
                ftp(),
            ) || same_folded(scheme, mailto());
            let browser = (policy is Proxy || policy is Direct) && !require_tor;
            // LA-1. Matrix links stay in the app.
            &&& r is OpenInApp
                <==> link.matrix
            // LA-5, LA-6. A known scheme is confirmed exactly where the
            // account may reach the browser.
            &&& r is Confirm <==> !link.matrix && !local && !magnet_link && known && browser
            &&& r is Confirm ==> (r->bypasses_proxy
                <==> policy is Proxy)
            // LA-3, and LA-2 and LA-6 for a known scheme.
            &&& r is CopyOnly <==> !link.matrix && !local && (magnet_link || (known
                && !browser))
            // LA-4, and LA-5 for every other scheme.
            &&& r is Refuse <==> !link.matrix && (local || (!magnet_link
                && !known))
            // LA-2. Tor accounts never reach the browser.
            &&& policy is Tor || policy is TorExternal ==> !(
            r is Confirm)
            // LA-6. Nor does any account while `network.tor.required` is on.
            &&& require_tor ==> !(r is Confirm)
        }),
{
    if link.matrix {
        return LinkAction::OpenInApp;
    }
    let scheme = utf8(link.scheme.as_str());
    if link.unc_path || is_file(scheme) {
        return LinkAction::Refuse;
    }
    if is_magnet(scheme) {
        return LinkAction::CopyOnly;
    }
    if !(is_https(scheme) || is_http(scheme) || is_ftp(scheme) || is_mailto(scheme)) {
        return LinkAction::Refuse;
    }
    if require_tor {
        return LinkAction::CopyOnly;
    }
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => LinkAction::CopyOnly,
        NetworkPolicy::Proxy => LinkAction::Confirm { bypasses_proxy: true },
        NetworkPolicy::Direct => LinkAction::Confirm { bypasses_proxy: false },
    }
}

/// LA-3 to LA-5. The six words the decision compares a scheme with are told
/// apart by the comparison: a scheme equals at most one of `file`, `magnet`,
/// `https`, `http`, `ftp` and `mailto`.
proof fn lemma_la5_scheme_words_are_distinct(scheme: Seq<u8>)
    ensures
        same_folded(scheme, file()) ==> !same_folded(scheme, magnet()) && !confirmable_scheme(
            scheme,
        ),
        same_folded(scheme, magnet()) ==> !confirmable_scheme(scheme),
        same_folded(scheme, https()) ==> !same_folded(scheme, http()) && !same_folded(scheme, ftp())
            && !same_folded(scheme, mailto()),
        same_folded(scheme, http()) ==> !same_folded(scheme, ftp()) && !same_folded(
            scheme,
            mailto(),
        ),
        same_folded(scheme, ftp()) ==> !same_folded(scheme, mailto()),
{
    crate::network::lemma_np1_words_are_their_ascii_bytes();
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, file());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, magnet());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, https());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, http());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, ftp());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, mailto());
    // `file` and `http` have four bytes and differ in the first; `magnet`
    // and `mailto` have six and differ in the third. Every other pair
    // differs in length.
    if same_folded(scheme, file()) && same_folded(scheme, http()) {
        assert(file()[0] == 0x66u8 && http()[0] == 0x68u8);
        assert(fold(scheme[0]) == fold(file()[0]));
        assert(fold(scheme[0]) == fold(http()[0]));
        assert(false);
    }
    if same_folded(scheme, magnet()) && same_folded(scheme, mailto()) {
        assert(magnet()[2] == 0x67u8 && mailto()[2] == 0x69u8);
        assert(fold(scheme[2]) == fold(magnet()[2]));
        assert(fold(scheme[2]) == fold(mailto()[2]));
        assert(false);
    }
}

/// LA-1. Matrix links stay in the app: a link the Matrix URI parser accepted
/// is opened in the app under every policy and whatever `network.tor.required`
/// says, and no other link is. Opening in the app is not a confirmation, so
/// nothing is handed to the operating system.
pub proof fn lemma_la1_matrix_links_stay_in_the_app(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    ensures
        link.matrix ==> spec_link_action(link, policy, require_tor) == LinkAction::OpenInApp,
        spec_link_action(link, policy, require_tor) is OpenInApp <==> link.matrix,
{
}

/// LA-2. Tor accounts never reach the browser: under `tor` and `tor-external`
/// every link that LA-1 does not open in the app is copied or refused, never
/// confirmed. It is copied exactly when it is no local path and its scheme is
/// `magnet` or one of the four a `proxy` or `direct` account confirms.
pub proof fn lemma_la2_tor_accounts_never_reach_the_browser(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    requires
        policy is Tor || policy is TorExternal,
    ensures
        !(spec_link_action(link, policy, require_tor) is Confirm),
        !link.matrix ==> spec_link_action(link, policy, require_tor) is CopyOnly
            || spec_link_action(link, policy, require_tor) is Refuse,
        spec_link_action(link, policy, require_tor) is CopyOnly <==> !link.matrix && !link.unc_path
            && !same_folded(link.scheme, file()) && (same_folded(link.scheme, magnet())
            || same_folded(link.scheme, https()) || same_folded(link.scheme, http()) || same_folded(
            link.scheme,
            ftp(),
        ) || same_folded(link.scheme, mailto())),
{
}

/// LA-3. `magnet:` is copied: a `magnet` link that is no Matrix link and no
/// UNC path is copied under every policy and whatever `network.tor.required`
/// says.
pub proof fn lemma_la3_magnet_is_copied(link: LinkModel, policy: NetworkPolicy, require_tor: bool)
    requires
        same_folded(link.scheme, magnet()),
        !link.matrix,
        !link.unc_path,
    ensures
        spec_link_action(link, policy, require_tor) == LinkAction::CopyOnly,
{
    lemma_la5_scheme_words_are_distinct(link.scheme);
}

/// LA-4. Local paths are refused: a `file` URL or a UNC path that LA-1 does
/// not open in the app is refused under every policy and whatever
/// `network.tor.required` says. A `file` URL is refused on its scheme alone,
/// whether or not the shell set the flag.
pub proof fn lemma_la4_local_paths_are_refused(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    requires
        !link.matrix,
        link.unc_path || same_folded(link.scheme, file()),
    ensures
        spec_link_action(link, policy, require_tor) == LinkAction::Refuse,
{
}

/// LA-5. Known schemes are confirmed: under `proxy` and `direct`, with
/// `network.tor.required` off, a link whose scheme is `https`, `http`, `ftp`
/// or `mailto` is confirmed, with `bypasses_proxy` set exactly under `proxy`.
/// A `magnet` link is copied (LA-3), and a link of every other scheme is
/// refused.
pub proof fn lemma_la5_known_schemes_are_confirmed(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    requires
        policy is Proxy || policy is Direct,
        !require_tor,
        !link.matrix,
        !link.unc_path,
    ensures
        same_folded(link.scheme, https()) || same_folded(link.scheme, http()) || same_folded(
            link.scheme,
            ftp(),
        ) || same_folded(link.scheme, mailto()) ==> spec_link_action(link, policy, require_tor) == (
        LinkAction::Confirm { bypasses_proxy: policy is Proxy }),
        same_folded(link.scheme, magnet()) ==> spec_link_action(link, policy, require_tor)
            == LinkAction::CopyOnly,
        !same_folded(link.scheme, https()) && !same_folded(link.scheme, http()) && !same_folded(
            link.scheme,
            ftp(),
        ) && !same_folded(link.scheme, mailto()) && !same_folded(link.scheme, magnet())
            ==> spec_link_action(link, policy, require_tor) == LinkAction::Refuse,
{
    lemma_la5_scheme_words_are_distinct(link.scheme);
}

/// LA-5. Every other scheme is refused, under every policy and whatever
/// `network.tor.required` says: a link that is no Matrix link and whose scheme
/// is none of `https`, `http`, `ftp`, `mailto` and `magnet` gets `Refuse`. So
/// `Refuse` is a function of the link alone.
pub proof fn lemma_la5_other_schemes_are_refused(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
    other_policy: NetworkPolicy,
    other_require_tor: bool,
)
    ensures
        !link.matrix && !same_folded(link.scheme, https()) && !same_folded(link.scheme, http())
            && !same_folded(link.scheme, ftp()) && !same_folded(link.scheme, mailto())
            && !same_folded(link.scheme, magnet()) ==> spec_link_action(link, policy, require_tor)
            == LinkAction::Refuse,
        spec_link_action(link, policy, require_tor) is Refuse <==> spec_link_action(
            link,
            other_policy,
            other_require_tor,
        ) is Refuse,
        spec_link_action(link, policy, require_tor) is OpenInApp <==> spec_link_action(
            link,
            other_policy,
            other_require_tor,
        ) is OpenInApp,
{
}

/// LA-5. Schemes compare ASCII case-insensitively: two links whose schemes
/// are equal up to the case of `A` to `Z`, with the same flags, get the same
/// action.
pub proof fn lemma_la5_schemes_compare_case_insensitively(
    link: LinkModel,
    other: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    requires
        same_folded(link.scheme, other.scheme),
        link.matrix == other.matrix,
        link.unc_path == other.unc_path,
    ensures
        spec_link_action(link, policy, require_tor) == spec_link_action(other, policy, require_tor),
{
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, file());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, file());
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, magnet());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, magnet());
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, https());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, https());
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, http());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, http());
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, ftp());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, ftp());
    crate::network::lemma_np1_comparison_is_an_equivalence(link.scheme, other.scheme, mailto());
    crate::network::lemma_np1_comparison_is_an_equivalence(other.scheme, link.scheme, mailto());
}

/// LA-6. Agreement with the route. `Confirm` hands the link to the operating
/// system, so `link_action` returns it only where `route` allows an
/// `OperatingSystem(Browser)` destination over `Tcp` for the same policy and
/// the same `network.tor.required`, at either stage and whatever the user
/// action and the other settings are. For a link of one of the four known
/// schemes the two agree exactly: it is confirmed when `route` allows the
/// browser and copied when `route` denies it. The `bypasses_proxy` flag of
/// the confirmation is the one the browser's permit carries.
pub proof fn lemma_la6_confirm_agrees_with_the_route(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
    stage: Stage,
    user_action: bool,
    third_party_on: bool,
    ipv4_only: bool,
)
    ensures
        ({
            let action = spec_link_action(link, policy, require_tor);
            let browser = Destination::OperatingSystem(OsFetch::Browser);
            let settings = EgressSettings { third_party_on, require_tor, ipv4_only };
            let allowed = super::spec_allowed(
                policy,
                browser,
                Transport::Tcp,
                stage,
                user_action,
                settings,
            );
            let known = same_folded(link.scheme, https()) || same_folded(link.scheme, http())
                || same_folded(link.scheme, ftp()) || same_folded(link.scheme, mailto());
            &&& action is Confirm ==> allowed
            &&& action is Confirm ==> action->bypasses_proxy == super::spec_permit(
                policy,
                browser,
                Transport::Tcp,
                stage,
                ipv4_only,
            ).bypasses_proxy
            &&& !link.matrix && !link.unc_path && known ==> (action is Confirm <==> allowed)
            &&& !link.matrix && !link.unc_path && known ==> (action is CopyOnly <==> !allowed)
            &&& allowed <==> (policy is Proxy || policy is Direct) && !require_tor
        }),
{
    lemma_la5_scheme_words_are_distinct(link.scheme);
}

/// LA-6. While `network.tor.required` is on, no link is confirmed under any
/// policy: a link that LA-1 does not open in the app is copied when it is no
/// local path and its scheme is `magnet` or one of the four known ones, and
/// refused otherwise, exactly as for a `tor` account.
pub proof fn lemma_la6_require_tor_copies_what_it_would_confirm(
    link: LinkModel,
    policy: NetworkPolicy,
)
    ensures
        !(spec_link_action(link, policy, true) is Confirm),
        spec_link_action(link, policy, true) == spec_link_action(link, NetworkPolicy::Tor, false),
        spec_link_action(link, policy, true) == spec_link_action(link, NetworkPolicy::Tor, true),
        spec_link_action(link, policy, false) is Confirm ==> spec_link_action(link, policy, true)
            == LinkAction::CopyOnly,
        !(spec_link_action(link, policy, false) is Confirm) ==> spec_link_action(link, policy, true)
            == spec_link_action(link, policy, false),
{
}

/// LA-7. Determinism and totality: the answer is a function of five facts
/// about the arguments, and every link gets exactly one of the four actions.
/// The facts are whether the link is a Matrix link, whether it is a local
/// path, whether its scheme is `magnet`, whether its scheme is one of the
/// four known ones, and whether the account may reach the browser.
pub proof fn lemma_la7_the_answer_is_a_function_of_the_link(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    ensures
        ({
            let action = spec_link_action(link, policy, require_tor);
            let local = link.unc_path || same_folded(link.scheme, file());
            let magnet_link = same_folded(link.scheme, magnet());
            let known = same_folded(link.scheme, https()) || same_folded(link.scheme, http())
                || same_folded(link.scheme, ftp()) || same_folded(link.scheme, mailto());
            let browser = (policy is Proxy || policy is Direct) && !require_tor;
            &&& action is OpenInApp <==> link.matrix
            &&& action is Confirm <==> !link.matrix && !local && !magnet_link && known && browser
            &&& action is Confirm ==> (action->bypasses_proxy <==> policy is Proxy)
            &&& action is CopyOnly <==> !link.matrix && !local && (magnet_link || (known
                && !browser))
            &&& action is Refuse <==> !link.matrix && (local || (!magnet_link
                && !known))
            // A local path is no `magnet` link and has none of the known
            // schemes unless the shell's flag says so, and `magnet` is none
            // of the known schemes: the rows do not overlap on the scheme.
            &&& same_folded(link.scheme, file()) ==> !magnet_link && !known
            &&& magnet_link ==> !known
        }),
{
    lemma_la5_scheme_words_are_distinct(link.scheme);
}

/// LA-3 to LA-5. The words the decision compares a scheme with, byte for
/// byte: `magnet`, `file`, `ftp` and `mailto`. `https` and `http` are the
/// account policy's (NP-1).
pub proof fn lemma_la5_words_are_their_ascii_bytes()
    ensures
        magnet() == seq![0x6du8, 0x61u8, 0x67u8, 0x6eu8, 0x65u8, 0x74u8],
        file() == seq![0x66u8, 0x69u8, 0x6cu8, 0x65u8],
        ftp() == seq![0x66u8, 0x74u8, 0x70u8],
        mailto() == seq![0x6du8, 0x61u8, 0x69u8, 0x6cu8, 0x74u8, 0x6fu8],
{
}

} // verus!
