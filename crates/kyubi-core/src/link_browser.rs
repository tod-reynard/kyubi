// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which browser a link in a message opens in (D900, D901, D902).
//!
//! Component 158 of [verification.md](../../../docs/verification.md), "Which
//! browser a link opens in", properties LB-1 to LB-14. The user chooses the
//! browser under every connection. Kyubi says what a browser shows of them,
//! and without a question it opens nothing outside Tor or beside the account's
//! proxy, unless they agreed to that.
//!
//! - [`decide`]: what a click on a link does: open it at once, ask, or what
//!   component 13 says of a link that no browser takes;
//! - [`leaves_behind`]: what a link leaves behind when a browser opens it;
//! - [`offered`]: the browsers the panel offers;
//! - [`may_open`]: whether the link may be opened, asked again when the user
//!   presses;
//! - [`may_set_for_profile`]: whether "Don't ask again" offers the whole
//!   profile;
//! - [`consent_after`]: what "Don't ask again" makes of the consent;
//! - [`names_another_site`]: whether a link's text passes one site off as
//!   another;
//! - [`start`]: whether the browser is started, or the link copied since a Tor
//!   Browser runs that takes none.
//!
//! The shell finds the browsers and starts them, and gives each a number of
//! its own, its key. Where two entries have one key, the first counts and the
//! others are as if they were not there (LB-11).
use crate::egress::{LinkFacts, NetworkPolicy, PanelPolicy, is_file, is_ftp, is_magnet, is_mailto};
#[cfg(verus_only)]
use crate::egress::{LinkModel, file, ftp, magnet, mailto, spec_link_action};
use crate::network::{eq_folded, is_http, is_https, utf8};
#[cfg(verus_only)]
use crate::network::{fold, http, https, same_folded};
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// What a link is handed to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Whatever the system opens such a link with.
    System,
    /// The browser with this key.
    Browser(u64),
}

/// A browser the shell found on the computer or the user added.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Browser {
    /// The shell's own number for it.
    pub key: u64,
    /// Whether it is Tor Browser, known by its files (D901).
    pub tor: bool,
    /// Whether the panel offers it. The user can hide a browser.
    pub shown: bool,
}

/// The resolved `general.links.open_with`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Ask each time.
    Ask,
    /// The browser last used.
    Last,
    /// Whatever the system opens links with.
    System,
    /// The browser with this key.
    Browser(u64),
}

/// What a link leaves behind when a browser other than Tor Browser opens it;
/// and what the user agreed that it may leave behind, the resolved
/// `general.links.leave_unasked`: `never`, `proxy` or `tor` (D902).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Leaves {
    /// Nothing: the account connects directly, as the browser does.
    Nothing,
    /// The account's proxy.
    Proxy,
    /// Tor. Also said where the connection is not known.
    Tor,
}

/// What the shell knows when a link is clicked, besides the link and the
/// browsers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Click {
    /// The network policy of the panel's account, as it is now.
    pub policy: PanelPolicy,
    /// The browser the system opens links with, if the shell knows which.
    pub system: Option<u64>,
    /// The resolved `general.links.open_with` in the panel's room.
    pub rule: Rule,
    /// The resolved `general.links.leave_unasked` in the panel's room: what a link may
    /// leave behind without a question. `Nothing` where it cannot be read.
    pub agreed: Leaves,
    /// The browser last used in this profile.
    pub last: Option<u64>,
    /// Whether the address may pass one site off as another
    /// ([`names_another_site`]).
    pub doubtful: bool,
    /// Whether the user asked for the panel.
    pub ask: bool,
    /// Whether the message is one that only another account could read (D46).
    pub pooled: bool,
}

/// What a click on a link does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Show in Kyubi what the Matrix link names.
    InApp,
    /// Do nothing but say so.
    Refuse,
    /// Offer to copy the link, and never open it.
    CopyOnly,
    /// Ask before the system's program for the link's scheme gets it. No
    /// browser is offered, and nothing is marked.
    AskSystem {
        /// What the panel warns of.
        leaves: Leaves,
    },
    /// Open the link now.
    Open {
        /// In this browser.
        with: Target,
    },
    /// Ask which browser, among those of [`offered`].
    Ask {
        /// What `enter` opens. With `None` it opens nothing.
        marked: Option<Target>,
        /// What the panel warns of.
        leaves: Leaves,
    },
}

/// What the shell knows of a browser's program that may run already.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Running {
    /// It does not run.
    No,
    /// It runs, and was started to take links (`--allow-remote`).
    TakesLinks,
    /// It runs, and was not.
    TakesNone,
    /// Whether it runs, or how it was started, cannot be told.
    Unknown,
}

/// How a link gets to the browser it may be opened with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Start the browser with the link, Tor Browser always with
    /// `--allow-remote`: one started without it takes no later link.
    Launch,
    /// Start nothing: copy the link and say so.
    CopyInstead,
}

/// What a link's scheme and flags make of it.
pub ghost enum LinkKind {
    /// A link the Matrix URI parser accepted.
    Matrix,
    /// A local path: a UNC path or a `file` URL.
    Local,
    /// A `magnet` link.
    Magnet,
    /// An `http` or `https` link, which a browser opens.
    Web,
    /// An `ftp` or `mailto` link, which another program may open.
    Program,
    /// Any other link.
    Other,
}

/// LB-1. What a link is: the first row that fits, in the order of component
/// 13.
pub closed spec fn spec_kind(link: LinkModel) -> LinkKind {
    if link.matrix {
        LinkKind::Matrix
    } else if link.unc_path || same_folded(link.scheme, file()) {
        LinkKind::Local
    } else if same_folded(link.scheme, magnet()) {
        LinkKind::Magnet
    } else if same_folded(link.scheme, http()) || same_folded(link.scheme, https()) {
        LinkKind::Web
    } else if same_folded(link.scheme, ftp()) || same_folded(link.scheme, mailto()) {
        LinkKind::Program
    } else {
        LinkKind::Other
    }
}

/// LB-2. What a link opened in a browser leaves behind.
pub closed spec fn spec_leaves(policy: PanelPolicy) -> Leaves {
    match policy {
        PanelPolicy::Unknown => Leaves::Tor,
        PanelPolicy::Known { policy, require_tor } => if require_tor || policy is Tor
            || policy is TorExternal {
            Leaves::Tor
        } else if policy is Proxy {
            Leaves::Proxy
        } else {
            Leaves::Nothing
        },
    }
}

/// LB-11. Whether the entry at `i` counts: no earlier one has its key.
pub open spec fn counts(browsers: Seq<Browser>, i: int) -> bool {
    &&& 0 <= i < browsers.len()
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] browsers[j]).key != browsers[i].key
}

/// LB-11. The browser with a key: the first entry that has it.
pub closed spec fn spec_find(browsers: Seq<Browser>, key: u64) -> Option<Browser>
    decreases browsers.len(),
{
    if browsers.len() == 0 {
        None
    } else if browsers[0].key == key {
        Some(browsers[0])
    } else {
        spec_find(browsers.drop_first(), key)
    }
}

/// LB-5. Whether a target is Tor Browser. The system's handler never counts
/// as one, whatever browser it is said to be.
pub closed spec fn spec_is_tor(browsers: Seq<Browser>, target: Target) -> bool {
    target matches Target::Browser(key) && spec_find(browsers, key) matches Some(b) && b.tor
}

/// LB-7. The browsers that are shown, in the order given.
pub closed spec fn spec_shown(browsers: Seq<Browser>) -> Seq<Browser>
    decreases browsers.len(),
{
    if browsers.len() == 0 {
        Seq::empty()
    } else {
        let before = browsers.drop_last();
        let b = browsers.last();
        if b.shown && spec_find(before, b.key) is None {
            spec_shown(before).push(b)
        } else {
            spec_shown(before)
        }
    }
}

/// LB-7. What the panel offers.
pub closed spec fn spec_offered(browsers: Seq<Browser>) -> Seq<Target> {
    if spec_shown(browsers).len() == 0 {
        seq![Target::System]
    } else {
        spec_shown(browsers).map_values(|b: Browser| Target::Browser(b.key))
    }
}

/// LB-6. The first Tor Browser of a list.
pub closed spec fn spec_first_tor(shown: Seq<Browser>) -> Option<Target>
    decreases shown.len(),
{
    if shown.len() == 0 {
        None
    } else if shown[0].tor {
        Some(Target::Browser(shown[0].key))
    } else {
        spec_first_tor(shown.drop_first())
    }
}

/// LB-6. Whether a key is one of a browser that is shown.
pub closed spec fn spec_is_shown(browsers: Seq<Browser>, key: Option<u64>) -> bool {
    key matches Some(k) && spec_find(browsers, k) matches Some(b) && b.shown
}

/// LB-6. What `enter` opens in the panel.
pub closed spec fn spec_marked(browsers: Seq<Browser>, click: Click) -> Option<Target> {
    if click.doubtful {
        None
    } else if spec_leaves(click.policy) is Tor {
        spec_first_tor(spec_shown(browsers))
    } else if spec_is_shown(browsers, click.last) {
        Some(Target::Browser(click.last->0))
    } else if spec_is_shown(browsers, click.system) {
        Some(Target::Browser(click.system->0))
    } else {
        Some(spec_offered(browsers)[0])
    }
}

/// LB-4. What `general.links.open_with` names, if it is there.
pub closed spec fn spec_named(browsers: Seq<Browser>, click: Click) -> Option<Target> {
    let key = match click.rule {
        Rule::Ask => None,
        Rule::System => None,
        Rule::Last => click.last,
        Rule::Browser(key) => Some(key),
    };
    if click.rule is System {
        Some(Target::System)
    } else if key is Some && spec_find(browsers, key->0) is Some {
        Some(Target::Browser(key->0))
    } else {
        None
    }
}

/// LB-5 and LB-8. Whether what a panel warned of, or what the user agreed to,
/// covers what a browser leaves behind now.
pub closed spec fn spec_covers(given: Leaves, now: Leaves) -> bool {
    now is Nothing || given is Tor || given == now
}

/// LB-5. Whether a target may be opened without asking, as far as what it
/// leaves behind goes.
pub closed spec fn spec_unasked(browsers: Seq<Browser>, click: Click, target: Target) -> bool {
    spec_covers(click.agreed, spec_leaves(click.policy)) || spec_is_tor(browsers, target)
}

/// LB-1, LB-3 to LB-6. What a click on a link does.
pub closed spec fn spec_decide(link: LinkModel, browsers: Seq<Browser>, click: Click) -> Decision {
    let leaves = spec_leaves(click.policy);
    if click.pooled {
        Decision::Refuse
    } else {
        match spec_kind(link) {
            LinkKind::Matrix => Decision::InApp,
            LinkKind::Local | LinkKind::Other => Decision::Refuse,
            LinkKind::Magnet => Decision::CopyOnly,
            LinkKind::Program => Decision::AskSystem { leaves },
            LinkKind::Web => match spec_named(browsers, click) {
                Some(with) if !click.doubtful && !click.ask && spec_unasked(
                    browsers,
                    click,
                    with,
                ) => Decision::Open { with },
                _ => Decision::Ask { marked: spec_marked(browsers, click), leaves },
            },
        }
    }
}

/// LB-14. What the user agreed to once "Don't ask again" was pressed.
pub closed spec fn spec_consent_after(agreed: Leaves, warned: Leaves, tor: bool) -> Leaves {
    if tor || spec_covers(agreed, warned) {
        agreed
    } else {
        warned
    }
}

/// LB-8. Whether a link may be opened with a target.
pub closed spec fn spec_may_open(
    link: LinkModel,
    target: Target,
    browsers: Seq<Browser>,
    warned: Leaves,
    policy: PanelPolicy,
    pooled: bool,
) -> bool {
    &&& !pooled
    &&& match target {
        Target::System => spec_kind(link) is Web || spec_kind(link) is Program,
        Target::Browser(key) => spec_kind(link) is Web && spec_find(browsers, key) is Some,
    }
    &&& spec_covers(warned, spec_leaves(policy)) || spec_is_tor(browsers, target)
}

/// LB-13. How a link gets to a browser.
pub closed spec fn spec_start(tor: bool, running: Running) -> Start {
    match running {
        Running::TakesNone if tor => Start::CopyInstead,
        _ => Start::Launch,
    }
}

/// The bytes of `www.`.
pub closed spec fn www() -> Seq<u8> {
    seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8]
}

/// LB-10. A host without the one dot it may end in.
pub closed spec fn spec_undotted(host: Seq<u8>) -> Seq<u8> {
    if host.len() > 0 && host.last() == 0x2eu8 {
        host.drop_last()
    } else {
        host
    }
}

/// LB-10. The site a host is of: the host without the one dot it may end in,
/// and then without the one `www.` it may begin with.
pub closed spec fn spec_site(host: Seq<u8>) -> Seq<u8> {
    let name = spec_undotted(host);
    if name.len() >= 4 && same_folded(name.take(4), www()) {
        name.skip(4)
    } else {
        name
    }
}

/// LB-10. Whether a link passes one site off as another.
pub closed spec fn spec_names_another_site(
    shown: Option<Seq<u8>>,
    host: Seq<u8>,
    credentials: bool,
) -> bool {
    credentials || (shown matches Some(named) && !same_folded(spec_site(named), spec_site(host)))
}

/// The bytes of a host a link's text names, if it names one.
pub open spec fn shown_bytes(shown: Option<&str>) -> Option<Seq<u8>> {
    match shown {
        Some(text) => Some(vstd::utf8::encode_utf8(text@)),
        None => None,
    }
}

/// Whether `key` is the key of a browser that is shown.
pub open spec fn shows(browsers: Seq<Browser>, key: Option<u64>) -> bool {
    exists|i: int| #[trigger]
        counts(browsers, i) && browsers[i].shown && key == Some(browsers[i].key)
}

/// The policy under which a browser connects as the account does: `direct`,
/// with `network.tor.required` off.
pub open spec fn like_a_browser(policy: PanelPolicy) -> bool {
    policy == (PanelPolicy::Known { policy: NetworkPolicy::Direct, require_tor: false })
}

/// Whether `given`, what a panel warned of or what the user agreed to, says
/// all that a browser other than Tor Browser leaves behind under `policy`.
pub open spec fn says_enough(given: Leaves, policy: PanelPolicy) -> bool {
    match given {
        Leaves::Tor => true,
        Leaves::Proxy => like_a_browser(policy) || policy == (PanelPolicy::Known {
            policy: NetworkPolicy::Proxy,
            require_tor: false,
        }),
        Leaves::Nothing => like_a_browser(policy),
    }
}

/// LB-4 to LB-6. What a click on a web link does, in a message that is not
/// pooled.
closed spec fn spec_decide_web(browsers: Seq<Browser>, click: Click) -> Decision {
    match spec_named(browsers, click) {
        Some(with) if !click.doubtful && !click.ask && spec_unasked(
            browsers,
            click,
            with,
        ) => Decision::Open { with },
        _ => Decision::Ask {
            marked: spec_marked(browsers, click),
            leaves: spec_leaves(click.policy),
        },
    }
}

/// LB-7. The places of the browsers that are shown, in the order given.
closed spec fn shown_places(browsers: Seq<Browser>) -> Seq<int>
    decreases browsers.len(),
{
    if browsers.len() == 0 {
        Seq::empty()
    } else {
        let before = browsers.drop_last();
        let b = browsers.last();
        if b.shown && spec_find(before, b.key) is None {
            shown_places(before).push(browsers.len() - 1)
        } else {
            shown_places(before)
        }
    }
}

/// LB-7. The place of the browser with a key, if it counts and is shown.
closed spec fn choose_shown(browsers: Seq<Browser>, key: u64) -> Option<int> {
    if exists|i: int| #[trigger]
        counts(browsers, i) && browsers[i].key == key && browsers[i].shown {
        Some(
            choose|i: int| #[trigger]
                counts(browsers, i) && browsers[i].key == key && browsers[i].shown,
        )
    } else {
        None
    }
}

/// Says what a link opened in a browser other than Tor Browser leaves behind,
/// for a panel whose network policy is `policy`.
///
/// LB-2: Tor under `tor` and `tor-external`, under every policy while
/// `network.tor.required` is on, and where the policy is not known; else the
/// proxy under `proxy`; else nothing. LB-12: no precondition and no panic.
pub fn leaves_behind(policy: PanelPolicy) -> (r: Leaves)
    ensures
        r == spec_leaves(policy),
        // LB-2. Each answer, exactly when.
        r is Tor <==> policy is Unknown || policy->require_tor || policy->policy is Tor
            || policy->policy is TorExternal,
        r is Proxy <==> policy == (PanelPolicy::Known {
            policy: NetworkPolicy::Proxy,
            require_tor: false,
        }),
        r is Nothing <==> like_a_browser(policy),
{
    match policy {
        PanelPolicy::Unknown => Leaves::Tor,
        PanelPolicy::Known { policy, require_tor } => {
            if require_tor {
                return Leaves::Tor;
            }
            match policy {
                NetworkPolicy::Tor | NetworkPolicy::TorExternal => Leaves::Tor,
                NetworkPolicy::Proxy => Leaves::Proxy,
                NetworkPolicy::Direct => Leaves::Nothing,
            }
        },
    }
}

/// Decides what a click on a link does, from what the shell read of the link,
/// the browsers it found in the user's order, and `click`.
///
/// - LB-1: every link of a pooled message is refused, a Matrix link too (D46,
///   D902). Else a Matrix link opens in Kyubi, a local path and an unknown
///   scheme are refused, and a `magnet` link is only copied, under every
///   policy.
/// - LB-3: for `mailto` and `ftp` it always asks.
/// - LB-4: a web link opens at once exactly when `general.links.open_with` names a
///   browser that is there, the address raises no doubt, the user did not ask
///   for the panel, and LB-5 allows it. Else it asks.
/// - LB-5: where a browser leaves Tor or the proxy behind, only Tor Browser
///   opens unasked, unless `general.links.leave_unasked` covers what is left behind:
///   `tor` covers everything, `proxy` the proxy (D902). A policy that is not
///   known counts as Tor. What `general.links.open_with` names, and where it was set,
///   changes nothing here.
/// - LB-6: the browser marked in the panel.
///
/// LB-12: no precondition and no panic.
pub fn decide(link: &LinkFacts, browsers: &[Browser], click: Click) -> (r: Decision)
    ensures
        r == spec_decide(link@, browsers@, click),
        ({
            let scheme = link@.scheme;
            let local = link.unc_path || same_folded(scheme, file());
            let magnet_link = same_folded(scheme, magnet());
            let web = same_folded(scheme, http()) || same_folded(scheme, https());
            let program = same_folded(scheme, ftp()) || same_folded(scheme, mailto());
            // LB-1. What no browser takes, whatever else is given.
            &&& r is InApp <==> !click.pooled && link.matrix
            &&& r is Refuse <==> click.pooled || (!link.matrix && (local || !(magnet_link || web
                || program)))
            &&& r is CopyOnly <==> !click.pooled && !link.matrix && !local
                && magnet_link
            // LB-3. The system's program is asked for, and warned of.
            &&& r is AskSystem <==> !click.pooled && !link.matrix && !local && program
            &&& r matches Decision::AskSystem { leaves } ==> leaves == spec_leaves(
                click.policy,
            )
            // LB-4 and LB-5. A web link opens at once exactly when.
            &&& r is Open <==> !click.pooled && !link.matrix && !local && web && !click.doubtful
                && !click.ask && match click.rule {
                Rule::Ask => false,
                Rule::System => says_enough(click.agreed, click.policy),
                Rule::Browser(key) => exists|i: int| #[trigger]
                    counts(browsers@, i) && browsers@[i].key == key && (browsers@[i].tor
                        || says_enough(click.agreed, click.policy)),
                Rule::Last => exists|i: int| #[trigger]
                    counts(browsers@, i) && click.last == Some(browsers@[i].key) && (
                    browsers@[i].tor || says_enough(click.agreed, click.policy)),
            }
            // LB-4. In what the rule names.
            &&& r matches Decision::Open { with } ==> match click.rule {
                Rule::Ask => false,
                Rule::System => with is System,
                Rule::Browser(key) => with == Target::Browser(key),
                Rule::Last => click.last is Some && with == Target::Browser(click.last->0),
            }
            // LB-6. What is marked.
            &&& r matches Decision::Ask { marked, leaves } ==> {
                &&& leaves == spec_leaves(click.policy)
                &&& click.doubtful ==> marked is None
                &&& leaves is Tor && marked is Some ==> exists|i: int| #[trigger]
                    counts(browsers@, i) && marked == Some(Target::Browser(browsers@[i].key))
                        && browsers@[i].tor && browsers@[i].shown
                &&& leaves is Tor && marked is None && !click.doubtful ==> forall|i: int|
                 #[trigger]
                    counts(browsers@, i) ==> !(browsers@[i].tor && browsers@[i].shown)
                &&& !(leaves is Tor) && !click.doubtful ==> marked is Some
                &&& !(leaves is Tor) && !click.doubtful ==> forall|i: int| #[trigger]
                    counts(browsers@, i) && browsers@[i].shown && click.last == Some(
                        browsers@[i].key,
                    ) ==> marked == Some(
                        Target::Browser(browsers@[i].key),
                    )
                // LB-6. Where the last one used is not shown, the system's; and
                // where that is not either, the first that is shown.
                &&& !(leaves is Tor) && !click.doubtful && !shows(browsers@, click.last) && shows(
                    browsers@,
                    click.system,
                ) ==> marked == Some(Target::Browser(click.system->0))
                &&& !(leaves is Tor) && !click.doubtful && !shows(browsers@, click.last) && !shows(
                    browsers@,
                    click.system,
                ) ==> forall|i: int| #[trigger]
                    counts(browsers@, i) && browsers@[i].shown && (forall|j: int|
                        0 <= j < i && #[trigger] counts(browsers@, j) ==> !browsers@[j].shown)
                        ==> marked == Some(Target::Browser(browsers@[i].key))
                &&& marked == Some(Target::System) <==> !(leaves is Tor) && !click.doubtful
                    && forall|i: int| #[trigger] counts(browsers@, i) ==> !browsers@[i].shown
            }
        }),
{
    proof {
        lemma_schemes_are_told_apart(link@.scheme);
        lemma_what_is_found(browsers@);
        lemma_what_is_shown(browsers@);
        lemma_the_first_shown(browsers@);
    }
    if click.pooled {
        return Decision::Refuse;
    }
    if link.matrix {
        return Decision::InApp;
    }
    let scheme = utf8(link.scheme.as_str());
    if link.unc_path || is_file(scheme) {
        return Decision::Refuse;
    }
    if is_magnet(scheme) {
        return Decision::CopyOnly;
    }
    if is_http(scheme) || is_https(scheme) {
        return decide_web(browsers, click);
    }
    if is_ftp(scheme) || is_mailto(scheme) {
        return Decision::AskSystem { leaves: leaves_behind(click.policy) };
    }
    Decision::Refuse
}

/// LB-4 to LB-6. What a click on a web link does, in a message that is not
/// pooled.
fn decide_web(browsers: &[Browser], click: Click) -> (r: Decision)
    ensures
        r == spec_decide_web(browsers@, click),
{
    let leaves = leaves_behind(click.policy);
    let at_once = !click.doubtful && !click.ask;
    let unasked = covers(click.agreed, leaves);
    match named(browsers, click) {
        Some(with) if at_once && (unasked || is_tor(browsers, with)) => Decision::Open { with },
        _ => Decision::Ask { marked: mark(browsers, click, leaves), leaves },
    }
}

/// LB-4. What `general.links.open_with` names, if it is there.
fn named(browsers: &[Browser], click: Click) -> (r: Option<Target>)
    ensures
        r == spec_named(browsers@, click),
{
    let key = match click.rule {
        Rule::Ask => None,
        Rule::System => return Some(Target::System),
        Rule::Last => click.last,
        Rule::Browser(key) => Some(key),
    };
    match key {
        Some(key) if find(browsers, key).is_some() => Some(Target::Browser(key)),
        _ => None,
    }
}

/// LB-6. What `enter` opens in the panel, for a link that leaves `leaves`
/// behind.
fn mark(browsers: &[Browser], click: Click, leaves: Leaves) -> (r: Option<Target>)
    requires
        leaves == spec_leaves(click.policy),
    ensures
        r == spec_marked(browsers@, click),
{
    if click.doubtful {
        return None;
    }
    let shown = shown_browsers(browsers);
    if matches!(leaves, Leaves::Tor) {
        return first_tor(shown.as_slice());
    }
    if let Some(key) = shown_key(browsers, click.last) {
        return Some(Target::Browser(key));
    }
    if let Some(key) = shown_key(browsers, click.system) {
        return Some(Target::Browser(key));
    }
    if shown.is_empty() {
        Some(Target::System)
    } else {
        Some(Target::Browser(shown[0].key))
    }
}

/// LB-6. The key, if it is one of a browser that is shown.
fn shown_key(browsers: &[Browser], key: Option<u64>) -> (r: Option<u64>)
    ensures
        r == if spec_is_shown(browsers@, key) {
            key
        } else {
            None
        },
{
    match key {
        Some(sought) => match find(browsers, sought) {
            Some(b) if b.shown => key,
            _ => None,
        },
        None => None,
    }
}

/// LB-6. The first Tor Browser of a list.
fn first_tor(shown: &[Browser]) -> (r: Option<Target>)
    ensures
        r == spec_first_tor(shown@),
{
    assert(shown@.skip(0) =~= shown@);
    let mut at: usize = 0;
    while at < shown.len()
        invariant
            at <= shown@.len(),
            spec_first_tor(shown@.skip(at as int)) == spec_first_tor(shown@),
        decreases shown@.len() - at,
    {
        if shown[at].tor {
            return Some(Target::Browser(shown[at].key));
        }
        assert(shown@.skip(at as int).drop_first() =~= shown@.skip(at + 1));
        at += 1;
    }
    None
}

/// LB-11. The browser with a key: the first entry that has it.
fn find(browsers: &[Browser], key: u64) -> (r: Option<Browser>)
    ensures
        r == spec_find(browsers@, key),
{
    assert(browsers@.skip(0) =~= browsers@);
    let mut at: usize = 0;
    while at < browsers.len()
        invariant
            at <= browsers@.len(),
            spec_find(browsers@.skip(at as int), key) == spec_find(browsers@, key),
        decreases browsers@.len() - at,
    {
        if browsers[at].key == key {
            return Some(browsers[at]);
        }
        assert(browsers@.skip(at as int).drop_first() =~= browsers@.skip(at + 1));
        at += 1;
    }
    None
}

/// LB-5. Whether a target is Tor Browser.
fn is_tor(browsers: &[Browser], target: Target) -> (r: bool)
    ensures
        r == spec_is_tor(browsers@, target),
{
    match target {
        Target::System => false,
        Target::Browser(key) => match find(browsers, key) {
            Some(b) => b.tor,
            None => false,
        },
    }
}

/// LB-5 and LB-8. Whether what a panel warned of, or what the user agreed to,
/// covers what a browser leaves behind now.
fn covers(given: Leaves, now: Leaves) -> (r: bool)
    ensures
        r == spec_covers(given, now),
{
    matches!(
        (given, now),
        (_, Leaves::Nothing) | (Leaves::Tor, _) | (Leaves::Proxy, Leaves::Proxy)
    )
}

/// LB-7. The browsers that are shown, in the order given.
fn shown_browsers(browsers: &[Browser]) -> (r: Vec<Browser>)
    ensures
        r@ == spec_shown(browsers@),
{
    let mut shown: Vec<Browser> = Vec::new();
    let mut at: usize = 0;
    while at < browsers.len()
        invariant
            at <= browsers@.len(),
            shown@ == spec_shown(browsers@.take(at as int)),
        decreases browsers@.len() - at,
    {
        let b = browsers[at];
        assert(browsers@.take(at + 1).drop_last() =~= browsers@.take(at as int));
        if b.shown && find(slice_subrange(browsers, 0, at), b.key).is_none() {
            shown.push(b);
        }
        at += 1;
    }
    assert(browsers@.take(at as int) =~= browsers@);
    shown
}

/// Lists what the panel offers for a web link.
///
/// LB-7: the browsers that are shown, in the order given, each once. Where
/// none is shown, whatever the system opens the link with, alone. So there is
/// always something to press. LB-12: no precondition and no panic.
pub fn offered(browsers: &[Browser]) -> (r: Vec<Target>)
    ensures
        r@ == spec_offered(browsers@),
        // LB-7. Which browsers.
        forall|key: u64| #[trigger]
            r@.contains(Target::Browser(key)) <==> exists|i: int| #[trigger]
                counts(browsers@, i) && browsers@[i].key == key && browsers@[i].shown,
        // LB-7. In the order given, so each once.
        forall|a: int, b: int|
            0 <= a < b < r@.len() ==> exists|i: int, j: int|
                i < j && #[trigger] counts(browsers@, i) && #[trigger] counts(browsers@, j)
                    && #[trigger] r@[a] == Target::Browser(browsers@[i].key) && #[trigger] r@[b]
                    == Target::Browser(browsers@[j].key),
        // LB-7. The system's handler alone, exactly where none is shown.
        r@.contains(Target::System) <==> forall|i: int| #[trigger]
            counts(browsers@, i) ==> !browsers@[i].shown,
        r@.contains(Target::System) ==> r@.len() == 1,
        r@.len() > 0,
{
    proof {
        lemma_what_is_shown(browsers@);
    }
    let shown = shown_browsers(browsers);
    let mut targets: Vec<Target> = Vec::new();
    if shown.is_empty() {
        targets.push(Target::System);
        assert(targets@[0] == Target::System);
        return targets;
    }
    let mut at: usize = 0;
    while at < shown.len()
        invariant
            at <= shown@.len(),
            targets@ == shown@.take(at as int).map_values(|b: Browser| Target::Browser(b.key)),
        decreases shown@.len() - at,
    {
        targets.push(Target::Browser(shown[at].key));
        at += 1;
    }
    proof {
        let places = shown_places(browsers@);
        assert forall|key: u64| #[trigger]
            targets@.contains(Target::Browser(key)) <==> exists|i: int| #[trigger]
                counts(browsers@, i) && browsers@[i].key == key && browsers@[i].shown by {
            if targets@.contains(Target::Browser(key)) {
                let a = targets@.index_of(Target::Browser(key));
                assert(counts(browsers@, places[a]));
            }
            if let Some(i) = choose_shown(browsers@, key) {
                let a = places.index_of(i);
                assert(targets@[a] == Target::Browser(key));
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < targets@.len() implies exists|i: int, j: int|
            i < j && #[trigger] counts(browsers@, i) && #[trigger] counts(browsers@, j)
                && #[trigger] targets@[a] == Target::Browser(browsers@[i].key)
                && #[trigger] targets@[b] == Target::Browser(browsers@[j].key) by {
            assert(counts(browsers@, places[a]) && counts(browsers@, places[b]));
        }
    }
    targets
}

/// Decides whether a link may be opened with `target`, asked when the user
/// presses in a panel that warned of `warned`, with the browsers and the
/// policy as they are then. Before a link opens at once, `warned` is the
/// consent [`decide`] was given, [`Click::agreed`], so that a connection that
/// changed since is seen (D902). `pooled` is whether the message is one that
/// only another account could read (D46), as in [`Click::pooled`].
///
/// LB-8: no link of a pooled message is opened, and the target must be there.
/// A browser gets only `http` and `https` links, so an address is never read as
/// an option (D901); the system's handler gets `mailto` and `ftp` links as
/// well; and nothing else is opened. Where the browser would now leave more
/// behind than the panel said, only Tor Browser opens, and the shell asks anew.
/// The answer never depends on anything else, so what the user was told of,
/// they may open. LB-12: no precondition and no panic.
pub fn may_open(
    link: &LinkFacts,
    target: Target,
    browsers: &[Browser],
    warned: Leaves,
    policy: PanelPolicy,
    pooled: bool,
) -> (r: bool)
    ensures
        r == spec_may_open(link@, target, browsers@, warned, policy, pooled),
        // LB-8. Nothing of a pooled message.
        pooled ==> !r,
        ({
            let scheme = link@.scheme;
            let local = link.unc_path || same_folded(scheme, file());
            let web = !link.matrix && !local && (same_folded(scheme, http()) || same_folded(
                scheme,
                https(),
            ));
            let program = !link.matrix && !local && (same_folded(scheme, ftp()) || same_folded(
                scheme,
                mailto(),
            ));
            let told = says_enough(warned, policy);
            // LB-8. A browser gets a web link only.
            &&& target is Browser && r
                ==> web
            // LB-8. Exactly when, for each kind of target.
            &&& target matches Target::Browser(key) ==> (r <==> !pooled && web && exists|i: int|
             #[trigger]
                counts(browsers@, i) && browsers@[i].key == key && (told || browsers@[i].tor))
            &&& target is System ==> (r <==> !pooled && (web || program) && told)
        }),
{
    proof {
        lemma_schemes_are_told_apart(link@.scheme);
        lemma_what_is_found(browsers@);
    }
    if pooled || link.matrix {
        return false;
    }
    let scheme = utf8(link.scheme.as_str());
    if link.unc_path || is_file(scheme) {
        return false;
    }
    let web = is_http(scheme) || is_https(scheme);
    let told = covers(warned, leaves_behind(policy));
    match target {
        Target::System => (web || is_ftp(scheme) || is_mailto(scheme)) && told,
        Target::Browser(key) => match find(browsers, key) {
            Some(b) => web && (told || b.tor),
            None => false,
        },
    }
}

/// Decides whether "Don't ask again" offers to set the browser for the whole
/// profile, in a panel whose network policy is `policy`.
///
/// LB-9: exactly where a browser leaves nothing behind, so that a choice made
/// where the panel warns is one for that account or room. LB-12: no
/// precondition and no panic.
pub fn may_set_for_profile(policy: PanelPolicy) -> (r: bool)
    ensures
        r <==> spec_leaves(policy) is Nothing,
        // LB-9. Under `direct` alone, and not while `network.tor.required` is
        // on.
        r <==> like_a_browser(policy),
{
    matches!(leaves_behind(policy), Leaves::Nothing)
}

/// Decides what the user agreed to once they pressed "Don't ask again" in a
/// panel that warned of `warned`: the `general.links.leave_unasked` to store. `agreed`
/// is what it resolves to for the account or room that is set, and `tor`
/// whether the browser they chose is Tor Browser.
///
/// LB-14: the consent is raised to what the panel warned of, and never
/// lowered. It stays as it was where the panel warned of nothing, and where Tor
/// Browser was chosen, which needs none (D902). LB-12: no precondition and no
/// panic.
pub fn consent_after(agreed: Leaves, warned: Leaves, tor: bool) -> (r: Leaves)
    ensures
        r == spec_consent_after(agreed, warned, tor),
        // LB-14. Left alone.
        warned is Nothing || tor ==> r == agreed,
        // LB-14. Else the greater of the two: Tor where either is, and else
        // the proxy, of which the panel then warned.
        !(warned is Nothing) && !tor ==> (r is Tor <==> agreed is Tor || warned is Tor),
        !(warned is Nothing) && !tor ==> (r is Proxy <==> !(agreed is Tor) && warned is Proxy),
        // LB-14. Never less than before.
        agreed is Tor ==> r is Tor,
        agreed is Proxy ==> !(r is Nothing),
{
    if tor || covers(agreed, warned) {
        agreed
    } else {
        warned
    }
}

/// Decides whether a link may pass one site off as another. `shown` is the
/// host the link's text names, where the text reads as an address, `host` the
/// one the link goes to, both in the ASCII form of the URL library (EX-5), and
/// `credentials` whether the address holds a user name or a password.
///
/// LB-10: it may where it holds a user name or a password, or where the two
/// hosts differ, compared ASCII case-insensitively, without the one dot each
/// may end in and then the one `www.` each may begin with. LB-12: no
/// precondition and no panic.
pub fn names_another_site(shown: Option<&str>, host: &str, credentials: bool) -> (r: bool)
    ensures
        r == spec_names_another_site(
            shown_bytes(shown),
            vstd::utf8::encode_utf8(host@),
            credentials,
        ),
        // LB-10. A user name or a password always raises doubt.
        credentials ==> r,
        // LB-10. A text that names no host does not, nor one that names the
        // host the link goes to.
        shown is None ==> r == credentials,
        shown matches Some(named) && named@ == host@ ==> r == credentials,
{
    if credentials {
        return true;
    }
    match shown {
        Some(named) => {
            let named = utf8(named);
            let host = utf8(host);
            proof {
                crate::network::lemma_np1_comparison_is_an_equivalence(
                    spec_site(host@),
                    spec_site(host@),
                    spec_site(host@),
                );
            }
            !eq_folded(site(named), site(host))
        },
        None => false,
    }
}

/// LB-10. The site a host is of: the host without the one dot it may end in,
/// and then without the one `www.` it may begin with.
fn site(host: &[u8]) -> (r: &[u8])
    ensures
        r@ == spec_site(host@),
{
    let len = host.len();
    let end = if len > 0 && host[len - 1] == 0x2e {
        len - 1
    } else {
        len
    };
    let name = slice_subrange(host, 0, end);
    assert(name@ =~= spec_undotted(host@));
    let prefix: [u8; 4] = [0x77, 0x77, 0x77, 0x2e];
    if end >= 4 && eq_folded(slice_subrange(name, 0, 4), prefix.as_slice()) {
        slice_subrange(name, 4, end)
    } else {
        name
    }
}

/// Decides how a link gets to the browser it may be opened with: `tor` is
/// whether that is Tor Browser, and `running` what the shell knows of its
/// program that may run already.
///
/// LB-13: a Tor Browser that runs and was not started to take links would show
/// an error of its own (D901), so the link is copied and Kyubi says so. In
/// every other case the browser is started with the link, also where the shell
/// cannot tell (D902). LB-12: no precondition and no panic.
pub fn start(tor: bool, running: Running) -> (r: Start)
    ensures
        r == spec_start(tor, running),
        // LB-13. Each answer, exactly when.
        r is CopyInstead <==> tor && running is TakesNone,
        r is Launch <==> !tor || running is No || running is TakesLinks || running is Unknown,
{
    if tor && matches!(running, Running::TakesNone) {
        Start::CopyInstead
    } else {
        Start::Launch
    }
}

/// LB-1, LB-3. No scheme is of two kinds: the six words are told apart by the
/// comparison.
proof fn lemma_schemes_are_told_apart(scheme: Seq<u8>)
    ensures
        ({
            let web = same_folded(scheme, http()) || same_folded(scheme, https());
            let program = same_folded(scheme, ftp()) || same_folded(scheme, mailto());
            &&& same_folded(scheme, file()) ==> !same_folded(scheme, magnet()) && !web && !program
            &&& same_folded(scheme, magnet()) ==> !web && !program
            &&& web ==> !program
        }),
{
    let link = LinkModel { scheme, matrix: false, unc_path: false };
    crate::egress::lemma_la7_the_answer_is_a_function_of_the_link(
        link,
        NetworkPolicy::Direct,
        false,
    );
    lemma_words(scheme);
}

/// What it takes for a scheme to equal one of the six words: their bytes and
/// what the comparison reads.
proof fn lemma_words(scheme: Seq<u8>)
    ensures
        http() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8],
        https() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8],
        magnet() == seq![0x6du8, 0x61u8, 0x67u8, 0x6eu8, 0x65u8, 0x74u8],
        file() == seq![0x66u8, 0x69u8, 0x6cu8, 0x65u8],
        ftp() == seq![0x66u8, 0x74u8, 0x70u8],
        mailto() == seq![0x6du8, 0x61u8, 0x69u8, 0x6cu8, 0x74u8, 0x6fu8],
        forall|word: Seq<u8>| #[trigger]
            same_folded(scheme, word) <==> scheme.len() == word.len() && forall|i: int|
                0 <= i < scheme.len() ==> fold(#[trigger] scheme[i]) == fold(word[i]),
        forall|byte: u8| #[trigger]
            fold(byte) == if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            },
{
    crate::network::lemma_np1_words_are_their_ascii_bytes();
    crate::egress::lemma_la5_words_are_their_ascii_bytes();
    assert forall|word: Seq<u8>| #[trigger]
        same_folded(scheme, word) <==> scheme.len() == word.len() && forall|i: int|
            0 <= i < scheme.len() ==> fold(#[trigger] scheme[i]) == fold(word[i]) by {
        crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, word);
    }
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(scheme, scheme);
}

/// LB-11. Where the browser with a key stands, or that no entry has it.
proof fn lemma_place_found(browsers: Seq<Browser>, key: u64) -> (at: int)
    ensures
        match spec_find(browsers, key) {
            Some(b) => counts(browsers, at) && browsers[at] == b && b.key == key,
            None => forall|j: int| 0 <= j < browsers.len() ==> (#[trigger] browsers[j]).key != key,
        },
    decreases browsers.len(),
{
    if browsers.len() == 0 {
        0
    } else if browsers[0].key == key {
        0
    } else {
        let rest = browsers.drop_first();
        let at = lemma_place_found(rest, key);
        assert forall|j: int| 0 < j < browsers.len() implies #[trigger] browsers[j] == rest[j
            - 1] by {}
        at + 1
    }
}

/// LB-11. The entries that count are the ones the search finds.
proof fn lemma_what_is_found(browsers: Seq<Browser>)
    ensures
        forall|i: int| #[trigger]
            counts(browsers, i) ==> spec_find(browsers, browsers[i].key) == Some(browsers[i]),
        forall|key: u64|
            (#[trigger] spec_find(browsers, key)) is Some ==> exists|i: int| #[trigger]
                counts(browsers, i) && browsers[i] == spec_find(browsers, key)->0 && browsers[i].key
                    == key,
{
    assert forall|i: int| #[trigger] counts(browsers, i) implies spec_find(
        browsers,
        browsers[i].key,
    ) == Some(browsers[i]) by {
        lemma_place_found(browsers, browsers[i].key);
    }
    assert forall|key: u64| (#[trigger] spec_find(browsers, key)) is Some implies exists|i: int|
     #[trigger]
        counts(browsers, i) && browsers[i] == spec_find(browsers, key)->0 && browsers[i].key
            == key by {
        lemma_place_found(browsers, key);
    }
}

/// LB-7. What the list of shown browsers holds, by the places it takes them
/// from: the entries that count and are shown, in the order given.
proof fn lemma_shown_places(browsers: Seq<Browser>)
    ensures
        ({
            let shown = spec_shown(browsers);
            let places = shown_places(browsers);
            &&& shown.len() == places.len()
            &&& forall|k: int|
                0 <= k < places.len() ==> counts(browsers, #[trigger] places[k])
                    && browsers[places[k]].shown && shown[k] == browsers[places[k]]
            &&& forall|a: int, b: int|
                0 <= a < b < places.len() ==> #[trigger] places[a] < #[trigger] places[b]
            &&& forall|i: int| #[trigger]
                counts(browsers, i) && browsers[i].shown ==> places.contains(i)
        }),
    decreases browsers.len(),
{
    if browsers.len() > 0 {
        let before = browsers.drop_last();
        let last = browsers.len() - 1;
        let b = browsers.last();
        lemma_shown_places(before);
        assert forall|i: int| 0 <= i < last implies #[trigger] counts(before, i) == counts(
            browsers,
            i,
        ) by {
            assert forall|j: int| 0 <= j < last implies before[j] == #[trigger] browsers[j] by {}
        }
        lemma_place_found(before, b.key);
        if spec_find(before, b.key) is None {
            assert forall|j: int| 0 <= j < last implies (#[trigger] browsers[j]).key != b.key by {
                assert(before[j].key != b.key);
            }
        }
        let old_places = shown_places(before);
        let places = shown_places(browsers);
        assert forall|i: int| #[trigger]
            counts(browsers, i) && browsers[i].shown implies places.contains(i) by {
            if i < last {
                assert(counts(before, i));
                let k = old_places.index_of(i);
                assert(places[k] == i);
            } else {
                assert(places.last() == i);
            }
        }
    }
}

/// LB-6, LB-7. What the list of shown browsers and its first Tor Browser say
/// of the entries that count.
proof fn lemma_what_is_shown(browsers: Seq<Browser>)
    ensures
        ({
            let shown = spec_shown(browsers);
            let places = shown_places(browsers);
            &&& shown.len() == places.len()
            &&& forall|k: int|
                0 <= k < places.len() ==> counts(browsers, #[trigger] places[k])
                    && browsers[places[k]].shown && shown[k] == browsers[places[k]]
            &&& forall|a: int, b: int|
                0 <= a < b < places.len() ==> #[trigger] places[a] < #[trigger] places[b]
            &&& forall|i: int| #[trigger]
                counts(browsers, i) && browsers[i].shown ==> places.contains(i)
            &&& shown.len() == 0 <==> forall|i: int| #[trigger]
                counts(browsers, i) ==> !browsers[i].shown
            &&& match spec_first_tor(shown) {
                Some(target) => exists|i: int| #[trigger]
                    counts(browsers, i) && target == Target::Browser(browsers[i].key)
                        && browsers[i].tor && browsers[i].shown,
                None => forall|i: int| #[trigger]
                    counts(browsers, i) ==> !(browsers[i].tor && browsers[i].shown),
            }
        }),
{
    let shown = spec_shown(browsers);
    let places = shown_places(browsers);
    lemma_shown_places(browsers);
    if shown.len() > 0 {
        assert(counts(browsers, places[0]));
    }
    let k = lemma_first_tor(shown);
    if spec_first_tor(shown) is Some {
        assert(counts(browsers, places[k]));
    }
}

/// LB-6. The first browser that is shown leads what the panel offers.
proof fn lemma_the_first_shown(browsers: Seq<Browser>)
    ensures
        forall|i: int| #[trigger]
            counts(browsers, i) && browsers[i].shown && (forall|j: int|
                0 <= j < i && #[trigger] counts(browsers, j) ==> !browsers[j].shown)
                ==> spec_offered(browsers)[0] == Target::Browser(browsers[i].key),
{
    lemma_shown_places(browsers);
    let places = shown_places(browsers);
    assert forall|i: int| #[trigger]
        counts(browsers, i) && browsers[i].shown && (forall|j: int|
            0 <= j < i && #[trigger] counts(browsers, j)
                ==> !browsers[j].shown) implies spec_offered(browsers)[0] == Target::Browser(
        browsers[i].key,
    ) by {
        assert(counts(browsers, places[0]));
    }
}

/// LB-6. Where the first Tor Browser of a list stands, or that there is none.
proof fn lemma_first_tor(shown: Seq<Browser>) -> (at: int)
    ensures
        match spec_first_tor(shown) {
            Some(target) => 0 <= at < shown.len() && target == Target::Browser(shown[at].key)
                && shown[at].tor,
            None => forall|j: int| 0 <= j < shown.len() ==> !(#[trigger] shown[j]).tor,
        },
    decreases shown.len(),
{
    if shown.len() == 0 || shown[0].tor {
        0
    } else {
        let rest = shown.drop_first();
        let at = lemma_first_tor(rest);
        assert forall|j: int| 0 < j < shown.len() implies #[trigger] shown[j] == rest[j - 1] by {}
        at + 1
    }
}

/// LB-7. A browser that is offered is one that is shown, and so one that is
/// found.
proof fn lemma_what_is_offered(browsers: Seq<Browser>, target: Target)
    requires
        spec_offered(browsers).contains(target),
    ensures
        match target {
            Target::System => spec_shown(browsers).len() == 0,
            Target::Browser(key) => spec_find(browsers, key) is Some,
        },
{
    lemma_what_is_shown(browsers);
    lemma_what_is_found(browsers);
    if spec_shown(browsers).len() > 0 {
        let k = spec_offered(browsers).index_of(target);
        assert(counts(browsers, shown_places(browsers)[k]));
    }
}

/// The browsers of [`example`], as the search, the panel's list and the mark
/// see them.
proof fn lemma_example()
    ensures
        ({
            let all = example();
            &&& forall|key: u64| #[trigger]
                spec_find(all, key) == if 1 <= key <= 4 {
                    Some(all[key - 1])
                } else {
                    None
                }
            &&& spec_shown(all) == seq![all[0], all[1], all[3]]
            &&& spec_first_tor(spec_shown(all)) == Some(Target::Browser(2))
        }),
{
    let all = example();
    lemma_what_is_found(all);
    assert forall|key: u64| #[trigger]
        spec_find(all, key) == if 1 <= key <= 4 {
            Some(all[key - 1])
        } else {
            None
        } by {
        if 1 <= key <= 4 {
            assert(counts(all, key - 1));
        }
    }
    lemma_shown_of_example();
    reveal_with_fuel(spec_first_tor, 3);
}

/// LB-7. The shown browsers of [`example`], one entry after another.
proof fn lemma_shown_of_example()
    ensures
        spec_shown(example()) == seq![example()[0], example()[1], example()[3]],
{
    let all = example();
    lemma_place_found(all.take(3), 4);
    reveal_with_fuel(spec_find, 2);
    reveal_with_fuel(spec_shown, 5);
}

/// Lists of none and of one browser, as the search, the panel's list and the
/// mark see them.
proof fn lemma_short_lists(b: Browser)
    ensures
        spec_shown(Seq::empty()) == Seq::<Browser>::empty(),
        spec_first_tor(Seq::empty()) is None,
        spec_shown(seq![b]) == if b.shown {
            seq![b]
        } else {
            Seq::empty()
        },
        spec_first_tor(seq![b]) == if b.tor {
            Some(Target::Browser(b.key))
        } else {
            None
        },
        forall|key: u64| #[trigger]
            spec_find(seq![b], key) == if key == b.key {
                Some(b)
            } else {
                None
            },
{
    reveal_with_fuel(spec_find, 2);
    assert(seq![b].drop_last() =~= Seq::empty());
    assert(seq![b].drop_first() =~= Seq::empty());
}

/// LB-7. A list of two browsers, as the panel's list sees it.
proof fn lemma_two_browsers(a: Browser, b: Browser)
    ensures
        spec_shown(seq![a, b]) == if b.shown && a.key != b.key {
            spec_shown(seq![a]).push(b)
        } else {
            spec_shown(seq![a])
        },
        spec_find(seq![a, b], a.key) == Some(a),
{
    lemma_short_lists(a);
    assert(seq![a, b].drop_last() =~= seq![a]);
}

/// LB-10. What the comparison with `www.` reads.
proof fn lemma_www(name: Seq<u8>)
    ensures
        name.len() >= 4 ==> (same_folded(name.take(4), www()) <==> fold(name[0]) == 0x77 && fold(
            name[1],
        ) == 0x77 && fold(name[2]) == 0x77 && fold(name[3]) == 0x2e),
        forall|byte: u8| #[trigger]
            fold(byte) == if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            },
{
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(name.take(4), www());
    if name.len() >= 4 {
        let head = name.take(4);
        assert(head[0] == name[0] && head[1] == name[1] && head[2] == name[2] && head[3]
            == name[3]);
    }
}

/// LB-10. The site of a name with `www.` before it, in any case.
proof fn lemma_site_with_www(prefix: Seq<u8>, site: Seq<u8>)
    requires
        prefix.len() == 4,
        fold(prefix[0]) == 0x77,
        fold(prefix[1]) == 0x77,
        fold(prefix[2]) == 0x77,
        prefix[3] == 0x2eu8,
        site.len() > 0,
    ensures
        site.last() != 0x2eu8 ==> spec_site(prefix + site) == site,
        spec_site(prefix + site + seq![0x2eu8]) == site,
{
    let name = prefix + site;
    let dotted = name + seq![0x2eu8];
    lemma_www(name);
    assert(dotted.drop_last() =~= name);
}

/// LB-10. The site of a name without `www.` before it and without a final dot,
/// as it is and with one dot after it.
proof fn lemma_site_without_www(site: Seq<u8>)
    requires
        site.len() > 0,
        site.last() != 0x2eu8,
        !(site.len() >= 4 && same_folded(site.take(4), www())),
    ensures
        spec_site(site) == site,
        spec_site(site + seq![0x2eu8]) == site,
{
    assert((site + seq![0x2eu8]).drop_last() =~= site);
}

/// LB-10. Of two dots after a name without `www.` before it, one is dropped.
proof fn lemma_site_with_two_dots(site: Seq<u8>)
    requires
        site.len() >= 4,
        !same_folded(site.take(4), www()),
    ensures
        spec_site(site + seq![0x2eu8] + seq![0x2eu8]) == site + seq![0x2eu8],
{
    let once = site + seq![0x2eu8];
    assert((once + seq![0x2eu8]).drop_last() =~= once);
    assert(once.take(4) =~= site.take(4));
}

/// LB-10. Of two `www.` before a name, one is dropped.
proof fn lemma_site_with_two_www(prefix: Seq<u8>, site: Seq<u8>)
    requires
        prefix.len() == 4,
        fold(prefix[0]) == 0x77,
        fold(prefix[1]) == 0x77,
        fold(prefix[2]) == 0x77,
        prefix[3] == 0x2eu8,
        site.len() > 0,
        site.last() != 0x2eu8,
    ensures
        spec_site(prefix + prefix + site) == prefix + site,
{
    lemma_site_with_www(prefix, prefix + site);
    assert(prefix + prefix + site =~= prefix + (prefix + site));
}

/// LB-10. The site of a name that begins with another letter than `w` and has
/// no final dot.
proof fn lemma_site_of_another_letter(host: Seq<u8>)
    requires
        host.len() > 0,
        host[0] != 0x77u8,
        host[0] != 0x57u8,
        host.last() != 0x2eu8,
    ensures
        spec_site(host) == host,
{
    lemma_www(host);
}

/// LB-10. Two names of another length, or with another byte at `i`, are not
/// the same, whichever comes first.
proof fn lemma_told_apart(a: Seq<u8>, b: Seq<u8>, i: int)
    requires
        a.len() != b.len() || (0 <= i < a.len() && fold(a[i]) != fold(b[i])),
    ensures
        !same_folded(a, b),
        !same_folded(b, a),
{
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(a, b);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(b, a);
}

/// LB-1. A pooled message's links are all refused. For every other message,
/// component 13 and this one agree on every link, whatever the policy: the
/// same links open in Kyubi and the same are refused; and the links that
/// component 13 confirms for a `direct` account are the ones that open or ask
/// here, for every account, so that all others are copied, as there.
pub proof fn lemma_lb1_as_component_13_says(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
    policy: NetworkPolicy,
    require_tor: bool,
)
    ensures
        click.pooled ==> spec_decide(link, browsers, click) is Refuse,
        !click.pooled ==> (spec_decide(link, browsers, click) is InApp <==> spec_link_action(
            link,
            policy,
            require_tor,
        ) is OpenInApp),
        !click.pooled ==> (spec_decide(link, browsers, click) is Refuse <==> spec_link_action(
            link,
            policy,
            require_tor,
        ) is Refuse),
        !click.pooled ==> (spec_decide(link, browsers, click) is CopyOnly <==> spec_link_action(
            link,
            NetworkPolicy::Direct,
            false,
        ) is CopyOnly),
{
    crate::egress::lemma_la7_the_answer_is_a_function_of_the_link(link, policy, require_tor);
    crate::egress::lemma_la7_the_answer_is_a_function_of_the_link(
        link,
        NetworkPolicy::Direct,
        false,
    );
}

/// LB-1 and LB-3, on addresses written out: `HTTPS:`, `http:`, `mailto:`,
/// `FTP:`, `magnet:`, `File:`, `ssh:` and none, whatever the browsers and the
/// click are, for a message that is not pooled. A Matrix link opens in Kyubi
/// and a UNC path is refused under every scheme.
pub proof fn lemma_lb1_lb3_by_example(browsers: Seq<Browser>, click: Click)
    requires
        !click.pooled,
    ensures
        ({
            let of = |scheme: Seq<u8>|
                spec_decide(LinkModel { scheme, matrix: false, unc_path: false }, browsers, click);
            &&& of(seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8]) is Open || of(
                seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8],
            ) is Ask
            &&& of(seq![0x68u8, 0x74u8, 0x74u8, 0x70u8]) is Open || of(
                seq![0x68u8, 0x74u8, 0x74u8, 0x70u8],
            ) is Ask
            &&& of(seq![0x6du8, 0x61u8, 0x69u8, 0x6cu8, 0x74u8, 0x6fu8]) is AskSystem
            &&& of(seq![0x46u8, 0x54u8, 0x50u8]) is AskSystem
            &&& of(seq![0x6du8, 0x61u8, 0x67u8, 0x6eu8, 0x65u8, 0x74u8]) is CopyOnly
            &&& of(seq![0x46u8, 0x69u8, 0x6cu8, 0x65u8]) is Refuse
            &&& of(seq![0x73u8, 0x73u8, 0x68u8]) is Refuse
            &&& of(Seq::<u8>::empty()) is Refuse
        }),
        forall|scheme: Seq<u8>, unc_path: bool|
            #![trigger spec_kind(LinkModel { scheme, matrix: true, unc_path })]
            spec_decide(LinkModel { scheme, matrix: true, unc_path }, browsers, click) is InApp,
        forall|scheme: Seq<u8>|
            #![trigger spec_kind(LinkModel { scheme, matrix: false, unc_path: true })]
            spec_decide(
                LinkModel { scheme, matrix: false, unc_path: true },
                browsers,
                click,
            ) is Refuse,
{
    let upper_https = seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8];
    let plain_http = seq![0x68u8, 0x74u8, 0x74u8, 0x70u8];
    let plain_mailto = seq![0x6du8, 0x61u8, 0x69u8, 0x6cu8, 0x74u8, 0x6fu8];
    let upper_ftp = seq![0x46u8, 0x54u8, 0x50u8];
    let plain_magnet = seq![0x6du8, 0x61u8, 0x67u8, 0x6eu8, 0x65u8, 0x74u8];
    let mixed_file = seq![0x46u8, 0x69u8, 0x6cu8, 0x65u8];
    let ssh = seq![0x73u8, 0x73u8, 0x68u8];
    let none = Seq::<u8>::empty();
    lemma_words(upper_https);
    lemma_words(plain_http);
    lemma_words(plain_mailto);
    lemma_words(upper_ftp);
    lemma_words(plain_magnet);
    lemma_words(mixed_file);
    lemma_words(ssh);
    lemma_words(none);
}

/// The browsers of the examples below, by their keys: 1, any browser; 2, Tor
/// Browser; 3, another one, which the user hid; 4, a second Tor Browser.
pub open spec fn example() -> Seq<Browser> {
    seq![
        Browser { key: 1, tor: false, shown: true },
        Browser { key: 2, tor: true, shown: true },
        Browser { key: 3, tor: false, shown: false },
        Browser { key: 4, tor: true, shown: true },
    ]
}

/// A click under `policy` with nothing else set: no rule, no consent, nothing
/// used last, the system's browser not known, and no pooled message.
pub open spec fn plain_click(policy: PanelPolicy) -> Click {
    Click {
        policy,
        system: None,
        rule: Rule::Ask,
        agreed: Leaves::Nothing,
        last: None,
        doubtful: false,
        ask: false,
        pooled: false,
    }
}

/// LB-4 and LB-5, on the cases of D900 and D902, for a web link and the
/// browsers of [`example`]: under `direct`, `proxy`, `tor`, `direct` with
/// `network.tor.required` on, and a policy that is not known.
pub proof fn lemma_lb4_lb5_by_example(link: LinkModel)
    requires
        spec_kind(link) is Web,
    ensures
        ({
            let known = |policy: NetworkPolicy|
                plain_click(PanelPolicy::Known { policy, require_tor: false });
            let direct = known(NetworkPolicy::Direct);
            let proxy = known(NetworkPolicy::Proxy);
            let tor = known(NetworkPolicy::Tor);
            let required = plain_click(
                PanelPolicy::Known { policy: NetworkPolicy::Direct, require_tor: true },
            );
            let unknown = plain_click(PanelPolicy::Unknown);
            let opens = |click: Click, with: Target|
                spec_decide(link, example(), click) == Decision::Open { with };
            let asks = |click: Click| spec_decide(link, example(), click) is Ask;
            // A choice of browser is enough where nothing is left behind, for
            // a hidden browser too, and never for one that is gone.
            &&& asks(direct)
            &&& opens(Click { rule: Rule::Browser(1), ..direct }, Target::Browser(1))
            &&& opens(Click { rule: Rule::Browser(3), ..direct }, Target::Browser(3))
            &&& asks(Click { rule: Rule::Browser(9), ..direct })
            &&& opens(Click { rule: Rule::System, ..direct }, Target::System)
            &&& opens(Click { rule: Rule::Last, last: Some(3), ..direct }, Target::Browser(3))
            &&& asks(Click { rule: Rule::Last, ..direct })
            &&& asks(
                Click { rule: Rule::Last, last: Some(9), ..direct },
            )
            // Doubt and the user's own wish for the panel win over it.
            &&& asks(Click { rule: Rule::Browser(1), doubtful: true, ..direct })
            &&& asks(
                Click { rule: Rule::Browser(1), ask: true, ..direct },
            )
            // It does not leave Tor or the proxy by itself, so a choice made
            // under `direct` asks once the account is over Tor,
            &&& asks(Click { rule: Rule::Browser(1), ..tor })
            &&& asks(Click { rule: Rule::System, ..tor })
            &&& asks(Click { rule: Rule::Browser(1), ..proxy })
            &&& asks(Click { rule: Rule::System, ..proxy })
            &&& asks(Click { rule: Rule::Browser(1), ..required })
            &&& asks(
                Click { rule: Rule::Browser(1), ..unknown },
            )
            // but Tor Browser opens everywhere.
            &&& opens(Click { rule: Rule::Browser(2), ..tor }, Target::Browser(2))
            &&& opens(Click { rule: Rule::Browser(2), ..proxy }, Target::Browser(2))
            &&& opens(
                Click { rule: Rule::Browser(2), ..unknown },
                Target::Browser(2),
            )
            // Consent for Tor covers Tor, the proxy, and a connection that is
            // not known.
            &&& opens(
                Click { rule: Rule::Browser(1), agreed: Leaves::Tor, ..tor },
                Target::Browser(1),
            )
            &&& opens(Click { rule: Rule::System, agreed: Leaves::Tor, ..tor }, Target::System)
            &&& opens(
                Click { rule: Rule::Browser(1), agreed: Leaves::Tor, ..required },
                Target::Browser(1),
            )
            &&& opens(
                Click { rule: Rule::Browser(1), agreed: Leaves::Tor, ..proxy },
                Target::Browser(1),
            )
            &&& opens(
                Click { rule: Rule::Browser(1), agreed: Leaves::Tor, ..unknown },
                Target::Browser(1),
            )
            // Consent for the proxy covers the proxy alone.
            &&& opens(
                Click { rule: Rule::Browser(1), agreed: Leaves::Proxy, ..proxy },
                Target::Browser(1),
            )
            &&& opens(Click { rule: Rule::System, agreed: Leaves::Proxy, ..proxy }, Target::System)
            &&& asks(Click { rule: Rule::Browser(1), agreed: Leaves::Proxy, ..tor })
            &&& asks(Click { rule: Rule::Browser(1), agreed: Leaves::Proxy, ..required })
            &&& asks(
                Click { rule: Rule::Browser(1), agreed: Leaves::Proxy, ..unknown },
            )
            // Consent chooses no browser, and does not win over doubt or the
            // user's own wish for the panel.
            &&& asks(Click { agreed: Leaves::Tor, ..tor })
            &&& asks(Click { rule: Rule::Browser(9), agreed: Leaves::Tor, ..tor })
            &&& asks(Click { rule: Rule::Browser(1), agreed: Leaves::Tor, doubtful: true, ..tor })
            &&& asks(
                Click { rule: Rule::Browser(1), agreed: Leaves::Tor, ask: true, ..tor },
            )
            // The browser last used is no different.
            &&& asks(Click { rule: Rule::Last, last: Some(1), ..tor })
            &&& asks(Click { rule: Rule::Last, last: Some(1), ..proxy })
            &&& opens(Click { rule: Rule::Last, last: Some(2), ..tor }, Target::Browser(2))
            &&& opens(Click { rule: Rule::Last, last: Some(2), ..unknown }, Target::Browser(2))
            &&& opens(
                Click { rule: Rule::Last, last: Some(1), agreed: Leaves::Tor, ..tor },
                Target::Browser(1),
            )
            &&& opens(
                Click { rule: Rule::Last, last: Some(1), agreed: Leaves::Proxy, ..proxy },
                Target::Browser(1),
            )
            // The system's handler is never taken for Tor Browser.
            &&& asks(Click { rule: Rule::System, system: Some(2), ..tor })
        }),
{
    lemma_example();
}

/// LB-5, over every link, list and click: a link opens unasked in nothing but
/// Tor Browser, unless the user agreed to leave Tor, or the account's proxy is
/// all that is left behind and they agreed to that, or nothing is.
pub proof fn lemma_lb5_nothing_is_left_without_consent(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
)
    requires
        spec_decide(link, browsers, click) is Open,
    ensures
        ({
            let with = spec_decide(link, browsers, click)->with;
            ||| exists|i: int| #[trigger]
                counts(browsers, i) && browsers[i].tor && with == Target::Browser(browsers[i].key)
            ||| click.agreed is Tor
            ||| click.agreed is Proxy && click.policy == (PanelPolicy::Known {
                policy: NetworkPolicy::Proxy,
                require_tor: false,
            })
            ||| like_a_browser(click.policy)
        }),
{
    lemma_what_is_found(browsers);
}

/// LB-5 and LB-14. "Don't ask again", as D902 has it: after a panel that
/// raised no doubt, the choice of a browser it offered, with the consent that
/// [`consent_after`] answers, opens the same link at once. What opened at once
/// by the consent there was still does. Where the panel warned of nothing, any
/// other browser than Tor Browser opens later only by the consent there was
/// before; and where Tor Browser was chosen, no other click changes.
pub proof fn lemma_lb5_dont_ask_again(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
    key: u64,
    later: PanelPolicy,
)
    requires
        spec_decide(link, browsers, click) is Ask,
        spec_offered(browsers).contains(Target::Browser(key)),
        !click.doubtful,
    ensures
        ({
            let warned = spec_decide(link, browsers, click)->Ask_leaves;
            let tor = exists|i: int| #[trigger]
                counts(browsers, i) && browsers[i].key == key && browsers[i].tor;
            let agreed = spec_consent_after(click.agreed, warned, tor);
            let chosen = Click { rule: Rule::Browser(key), agreed, ask: false, ..click };
            let then = spec_decide(link, browsers, Click { policy: later, ..chosen });
            let opens = then == (Decision::Open { with: Target::Browser(key) });
            &&& spec_decide(link, browsers, chosen) == (Decision::Open {
                with: Target::Browser(key),
            })
            &&& opens || then is Ask
            &&& tor || warned is Tor || says_enough(click.agreed, later) ==> opens
            &&& warned is Nothing && !tor && !says_enough(click.agreed, later)
                ==> !opens
            // The choice of Tor Browser agrees to nothing: whatever the rule
            // names in another room, a click there does what it did.
            &&& tor ==> forall|other: Click| #[trigger]
                spec_decide(link, browsers, Click { agreed, ..other }) == spec_decide(
                    link,
                    browsers,
                    Click { agreed: click.agreed, ..other },
                )
        }),
{
    lemma_what_is_found(browsers);
    lemma_what_is_offered(browsers, Target::Browser(key));
}

/// LB-14, over every connection: what the consent covered it still covers, and
/// it covers nothing more than that and, unless Tor Browser was chosen, what
/// the panel said.
pub proof fn lemma_lb14_raised_to_what_was_said(
    agreed: Leaves,
    warned: Leaves,
    tor: bool,
    policy: PanelPolicy,
)
    ensures
        says_enough(spec_consent_after(agreed, warned, tor), policy) <==> says_enough(
            agreed,
            policy,
        ) || (!tor && says_enough(warned, policy)),
{
}

/// LB-14, on cases of D902, for a web link and the browsers of [`example`].
/// `there` is a room whose rule names browser 1 from the time the account
/// connected directly; the account is over Tor by now, without a consent, or
/// has a proxy.
pub proof fn lemma_lb14_by_example(link: LinkModel)
    requires
        spec_kind(link) is Web,
    ensures
        ({
            let known = |policy: NetworkPolicy|
                plain_click(PanelPolicy::Known { policy, require_tor: false });
            let tor = known(NetworkPolicy::Tor);
            let proxy = known(NetworkPolicy::Proxy);
            let there = Rule::Browser(1);
            let warns = |click: Click, leaves: Leaves|
                spec_decide(link, example(), click) matches Decision::Ask { marked: _, leaves: w }
                    && w == leaves;
            let opens = |click: Click|
                spec_decide(link, example(), click) == Decision::Open { with: Target::Browser(1) };
            let asks = |click: Click| spec_decide(link, example(), click) is Ask;
            // In another room the panel warns of Tor. Tor Browser, chosen for
            // the account, leaves the click there asking;
            &&& warns(tor, Leaves::Tor)
            &&& spec_consent_after(Leaves::Nothing, Leaves::Tor, true) is Nothing
            &&& asks(
                Click {
                    rule: there,
                    agreed: spec_consent_after(Leaves::Nothing, Leaves::Tor, true),
                    ..tor
                },
            )
            // any other browser is agreed to with the warning.
            &&& opens(
                Click {
                    rule: there,
                    agreed: spec_consent_after(Leaves::Nothing, Leaves::Tor, false),
                    ..tor
                },
            )
            // A panel the user asked for, which warns of the proxy, does not
            // take back a consent for Tor;
            &&& warns(Click { rule: there, agreed: Leaves::Tor, ask: true, ..proxy }, Leaves::Proxy)
            &&& opens(
                Click {
                    rule: there,
                    agreed: spec_consent_after(Leaves::Tor, Leaves::Proxy, false),
                    ..tor
                },
            )
            // nor does one that warns of nothing.
            &&& spec_consent_after(Leaves::Tor, Leaves::Nothing, false) is Tor
            &&& spec_consent_after(
                Leaves::Proxy,
                Leaves::Nothing,
                false,
            ) is Proxy
            // Consent for the proxy is raised to Tor by a warning of Tor.
            &&& spec_consent_after(Leaves::Proxy, Leaves::Tor, false) is Tor
            &&& spec_consent_after(Leaves::Nothing, Leaves::Proxy, false) is Proxy
            &&& asks(
                Click {
                    rule: there,
                    agreed: spec_consent_after(Leaves::Nothing, Leaves::Proxy, false),
                    ..tor
                },
            )
        }),
{
}

/// LB-6, on D900's own cases, for the browsers of [`example`].
pub proof fn lemma_lb6_by_example(link: LinkModel)
    requires
        spec_kind(link) is Web,
    ensures
        ({
            let known = |policy: NetworkPolicy|
                plain_click(PanelPolicy::Known { policy, require_tor: false });
            let direct = known(NetworkPolicy::Direct);
            let proxy = known(NetworkPolicy::Proxy);
            let tor = known(NetworkPolicy::Tor);
            let unknown = plain_click(PanelPolicy::Unknown);
            let asks = |
                browsers: Seq<Browser>,
                click: Click,
                marked: Option<Target>,
                leaves: Leaves,
            |
                spec_decide(link, browsers, click) == Decision::Ask { marked, leaves };
            let all = example();
            let one = |key: u64| Some(Target::Browser(key));
            // The one last used; before there is one, or while it is hidden
            // or gone, the system's; and else the first.
            &&& asks(
                all,
                Click { last: Some(4), system: Some(2), ..direct },
                one(4),
                Leaves::Nothing,
            )
            &&& asks(all, Click { system: Some(2), ..direct }, one(2), Leaves::Nothing)
            &&& asks(
                all,
                Click { last: Some(3), system: Some(2), ..direct },
                one(2),
                Leaves::Nothing,
            )
            &&& asks(
                all,
                Click { last: Some(9), system: Some(3), ..direct },
                one(1),
                Leaves::Nothing,
            )
            &&& asks(
                all,
                direct,
                one(1),
                Leaves::Nothing,
            )
            // A proxy changes the warning alone.
            &&& asks(
                all,
                Click { last: Some(4), ..proxy },
                one(4),
                Leaves::Proxy,
            )
            // What the rule names is not marked when the user asked.
            &&& asks(
                all,
                Click { rule: Rule::Browser(2), last: Some(1), ask: true, ..direct },
                one(1),
                Leaves::Nothing,
            )
            // Over Tor the first Tor Browser, whatever was used last.
            &&& asks(all, Click { last: Some(1), system: Some(1), ..tor }, one(2), Leaves::Tor)
            &&& asks(all, Click { last: Some(4), ..tor }, one(2), Leaves::Tor)
            &&& asks(
                all,
                Click { last: Some(1), ..unknown },
                one(2),
                Leaves::Tor,
            )
            // Without a Tor Browser that is shown, none.
            &&& asks(all.take(1), Click { last: Some(1), ..tor }, None, Leaves::Tor)
            &&& asks(
                seq![
                    Browser { key: 1, tor: false, shown: true },
                    Browser { key: 2, tor: true, shown: false },
                ],
                Click { last: Some(2), ..tor },
                None,
                Leaves::Tor,
            )
            &&& asks(
                Seq::empty(),
                tor,
                None,
                Leaves::Tor,
            )
            // Nor where the address raises doubt.
            &&& asks(all, Click { last: Some(4), doubtful: true, ..direct }, None, Leaves::Nothing)
            &&& asks(
                all,
                Click { doubtful: true, ..tor },
                None,
                Leaves::Tor,
            )
            // Without any browser, the system's handler.
            &&& asks(Seq::empty(), direct, Some(Target::System), Leaves::Nothing)
        }),
{
    let all = example();
    let any = Browser { key: 1, tor: false, shown: true };
    let hidden = Browser { key: 2, tor: true, shown: false };
    lemma_example();
    lemma_short_lists(any);
    lemma_two_browsers(any, hidden);
    assert(all.take(1) =~= seq![any]);
}

/// LB-7. What is marked is always one of what the panel offers.
pub proof fn lemma_lb7_the_marked_one_is_offered(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
)
    ensures
        spec_decide(link, browsers, click) matches Decision::Ask { marked: Some(target), leaves: _ }
            ==> spec_offered(browsers).contains(target),
{
    lemma_what_is_found(browsers);
    lemma_what_is_shown(browsers);
    let offered = spec_offered(browsers);
    let places = shown_places(browsers);
    assert forall|i: int| #[trigger]
        counts(browsers, i) && browsers[i].shown implies offered.contains(
        Target::Browser(browsers[i].key),
    ) by {
        assert(offered[places.index_of(i)] == Target::Browser(browsers[i].key));
    }
}

/// LB-7, in values: the browsers of [`example`] but the hidden one, in their
/// order; and the system's handler where nothing is left to show.
pub proof fn lemma_lb7_by_example()
    ensures
        spec_offered(example()) == seq![Target::Browser(1), Target::Browser(2), Target::Browser(4)],
        spec_offered(seq![Browser { key: 3, tor: false, shown: false }]) == seq![Target::System],
        spec_offered(Seq::empty()) == seq![Target::System],
{
    lemma_example();
    lemma_short_lists(Browser { key: 3, tor: false, shown: false });
}

/// LB-8. Kyubi informs and does not prevent: while nothing changed since the
/// panel was drawn, every browser it offers opens the link, under every
/// connection, and so does the target of a link that opens at once, asked with
/// the consent it opens by. The system's program for `mailto` and `ftp` does
/// too. Any other link opens in nothing, and so does every link of a pooled
/// message.
pub proof fn lemma_lb8_what_was_offered_opens(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
    target: Target,
)
    ensures
        ({
            let now = spec_leaves(click.policy);
            match spec_decide(link, browsers, click) {
                Decision::Ask { marked: _, leaves } => spec_offered(browsers).contains(target)
                    ==> spec_may_open(link, target, browsers, leaves, click.policy, click.pooled),
                Decision::Open { with } => spec_may_open(
                    link,
                    with,
                    browsers,
                    click.agreed,
                    click.policy,
                    click.pooled,
                ),
                Decision::AskSystem { leaves } => spec_may_open(
                    link,
                    Target::System,
                    browsers,
                    leaves,
                    click.policy,
                    click.pooled,
                ),
                _ => !spec_may_open(link, target, browsers, now, click.policy, click.pooled),
            }
        }),
{
    if spec_offered(browsers).contains(target) {
        lemma_what_is_offered(browsers, target);
    }
}

/// LB-8. A link that opens at once goes by the connection there is when it
/// opens: asked with the consent the click was decided with, `may_open` says
/// yes exactly where the same click, decided anew, would open the link at once.
pub proof fn lemma_lb8_at_once_only_by_consent(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
    later: PanelPolicy,
)
    requires
        spec_decide(link, browsers, click) is Open,
    ensures
        ({
            let with = spec_decide(link, browsers, click)->with;
            spec_may_open(link, with, browsers, click.agreed, later, click.pooled) <==> spec_decide(
                link,
                browsers,
                Click { policy: later, ..click },
            ) == Decision::Open { with }
        }),
{
}

/// LB-8, in values, for a web link and the browsers of [`example`]: an
/// account that went over to Tor, or to its proxy, after the panel was drawn.
pub proof fn lemma_lb8_a_change_of_connection_by_example(link: LinkModel)
    requires
        spec_kind(link) is Web,
    ensures
        ({
            let direct = PanelPolicy::Known { policy: NetworkPolicy::Direct, require_tor: false };
            let proxy = PanelPolicy::Known { policy: NetworkPolicy::Proxy, require_tor: false };
            let tor = PanelPolicy::Known { policy: NetworkPolicy::TorExternal, require_tor: false };
            let opens = |target: Target, warned: Leaves, policy: PanelPolicy|
                spec_may_open(link, target, example(), warned, policy, false);
            // The panel said too little: only Tor Browser.
            &&& !opens(Target::Browser(1), Leaves::Nothing, tor)
            &&& !opens(Target::Browser(1), Leaves::Proxy, tor)
            &&& !opens(Target::Browser(1), Leaves::Nothing, proxy)
            &&& !opens(Target::Browser(1), Leaves::Proxy, PanelPolicy::Unknown)
            &&& !opens(Target::System, Leaves::Nothing, tor)
            &&& opens(
                Target::Browser(2),
                Leaves::Nothing,
                tor,
            )
            // It said enough, or more than is so by now.
            &&& opens(Target::Browser(1), Leaves::Tor, tor)
            &&& opens(Target::Browser(1), Leaves::Tor, PanelPolicy::Unknown)
            &&& opens(Target::Browser(1), Leaves::Tor, proxy)
            &&& opens(Target::Browser(1), Leaves::Proxy, proxy)
            &&& opens(Target::Browser(1), Leaves::Proxy, direct)
            &&& opens(
                Target::Browser(3),
                Leaves::Nothing,
                direct,
            )
            // A browser that is gone.
            &&& !opens(
                Target::Browser(9),
                Leaves::Tor,
                direct,
            )
            // A pooled message, whatever else would open it.
            &&& !spec_may_open(link, Target::Browser(2), example(), Leaves::Tor, direct, true)
            &&& !spec_may_open(link, Target::System, example(), Leaves::Tor, direct, true)
        }),
{
    lemma_example();
}

/// LB-9. Where "Don't ask again" offers the profile, a choice for the profile
/// takes effect without any consent, under the connection it was made under:
/// the same link opens at once with every target that is there. Where it does
/// not, such a choice of another browser than Tor Browser would ask all the
/// same, since consent is never set for the profile by a panel (D902).
pub proof fn lemma_lb9_a_choice_for_the_profile(
    link: LinkModel,
    browsers: Seq<Browser>,
    click: Click,
    key: u64,
)
    requires
        spec_kind(link) is Web,
        click.rule == Rule::Browser(key),
        click.agreed is Nothing,
        !click.pooled,
        !click.doubtful,
        !click.ask,
        exists|i: int| #[trigger] counts(browsers, i) && browsers[i].key == key && !browsers[i].tor,
    ensures
        spec_leaves(click.policy) is Nothing <==> spec_decide(link, browsers, click) == (
        Decision::Open { with: Target::Browser(key) }),
        spec_leaves(click.policy) is Nothing <==> !(spec_decide(link, browsers, click) is Ask),
{
    lemma_what_is_found(browsers);
}

/// LB-13, in values: Tor Browser and another one, in each state.
pub proof fn lemma_lb13_by_example()
    ensures
        spec_start(true, Running::TakesNone) == Start::CopyInstead,
        spec_start(true, Running::TakesLinks) == Start::Launch,
        spec_start(true, Running::No) == Start::Launch,
        spec_start(true, Running::Unknown) == Start::Launch,
        spec_start(false, Running::TakesNone) == Start::Launch,
        spec_start(false, Running::TakesLinks) == Start::Launch,
        spec_start(false, Running::No) == Start::Launch,
        spec_start(false, Running::Unknown) == Start::Launch,
{
}

/// LB-10, in every way a host can be written: a site's name, in any case, with
/// `www.` before it or not and a dot after it or not, is that site.
pub proof fn lemma_lb10_one_site_in_every_form(site: Seq<u8>)
    requires
        site.len() > 0,
        site.last() != 0x2eu8,
        !(site.len() >= 4 && same_folded(site.take(4), www())),
    ensures
        ({
            let dot = seq![0x2eu8];
            let small = seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8];
            let large = seq![0x57u8, 0x57u8, 0x57u8, 0x2eu8];
            &&& spec_site(site) == site
            &&& spec_site(site + dot) == site
            &&& spec_site(small + site) == site
            &&& spec_site(large + site) == site
            &&& spec_site(small + site + dot)
                == site
            // Only one of each is dropped.
            &&& spec_site(small + small + site) == small + site
            &&& site.len() > 3 ==> spec_site(site + dot + dot) == site + dot
        }),
{
    let small = seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8];
    let large = seq![0x57u8, 0x57u8, 0x57u8, 0x2eu8];
    lemma_www(small);
    lemma_site_without_www(site);
    lemma_site_with_www(small, site);
    lemma_site_with_www(large, site);
    lemma_site_with_two_www(small, site);
    if site.len() > 3 {
        lemma_site_with_two_dots(site);
    }
}

/// LB-10, on hosts written out: `Ab.c` against `ab.c`, `www.ab.c.` and `ab.c`,
/// which are one site; and against `ab.d`, `x.ab.c` and `ab.c.d`, which are
/// others. What the text names and where the link goes can change places.
pub proof fn lemma_lb10_by_example()
    ensures
        ({
            let named = seq![0x41u8, 0x62u8, 0x2eu8, 0x63u8];
            let other = |host: Seq<u8>|
                spec_names_another_site(Some(named), host, false) && spec_names_another_site(
                    Some(host),
                    named,
                    false,
                );
            let same = |host: Seq<u8>|
                !spec_names_another_site(Some(named), host, false) && !spec_names_another_site(
                    Some(host),
                    named,
                    false,
                );
            &&& same(seq![0x61u8, 0x62u8, 0x2eu8, 0x63u8])
            &&& same(seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8, 0x61u8, 0x62u8, 0x2eu8, 0x63u8, 0x2eu8])
            &&& other(seq![0x61u8, 0x62u8, 0x2eu8, 0x64u8])
            &&& other(seq![0x78u8, 0x2eu8, 0x61u8, 0x62u8, 0x2eu8, 0x63u8])
            &&& other(seq![0x61u8, 0x62u8, 0x2eu8, 0x63u8, 0x2eu8, 0x64u8])
        }),
{
    let named = seq![0x41u8, 0x62u8, 0x2eu8, 0x63u8];
    let bare = seq![0x61u8, 0x62u8, 0x2eu8, 0x63u8];
    let dotted = seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8, 0x61u8, 0x62u8, 0x2eu8, 0x63u8, 0x2eu8];
    let ends_in_d = seq![0x61u8, 0x62u8, 0x2eu8, 0x64u8];
    let below = seq![0x78u8, 0x2eu8, 0x61u8, 0x62u8, 0x2eu8, 0x63u8];
    let longer = seq![0x61u8, 0x62u8, 0x2eu8, 0x63u8, 0x2eu8, 0x64u8];
    lemma_www(named);
    lemma_site_of_another_letter(named);
    lemma_site_of_another_letter(bare);
    lemma_site_of_another_letter(ends_in_d);
    lemma_site_of_another_letter(below);
    lemma_site_of_another_letter(longer);
    let www = seq![0x77u8, 0x77u8, 0x77u8, 0x2eu8];
    lemma_site_with_www(www, bare);
    assert(www + bare + seq![0x2eu8] =~= dotted);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(named, bare);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(bare, named);
    lemma_told_apart(named, ends_in_d, 3);
    lemma_told_apart(named, below, 0);
    lemma_told_apart(named, longer, 0);
}

/// LB-11, in values: of two entries with one key the first counts, for
/// whether it is Tor Browser as for whether it is shown, and it is offered
/// once.
pub proof fn lemma_lb11_the_first_entry_counts(link: LinkModel)
    requires
        spec_kind(link) is Web,
    ensures
        ({
            let plain = Browser { key: 1, tor: false, shown: true };
            let as_tor = Browser { key: 1, tor: true, shown: true };
            let hidden = Browser { key: 1, tor: true, shown: false };
            let tor = Click {
                rule: Rule::Browser(1),
                ..plain_click(PanelPolicy::Known { policy: NetworkPolicy::Tor, require_tor: false })
            };
            &&& spec_decide(link, seq![plain, as_tor], tor) == (Decision::Ask {
                marked: None,
                leaves: Leaves::Tor,
            })
            &&& spec_decide(link, seq![as_tor, plain], tor) == (Decision::Open {
                with: Target::Browser(1),
            })
            &&& spec_offered(seq![plain, as_tor]) == seq![Target::Browser(1)]
            &&& spec_offered(seq![hidden, plain]) == seq![Target::System]
        }),
{
    let plain = Browser { key: 1, tor: false, shown: true };
    let as_tor = Browser { key: 1, tor: true, shown: true };
    let hidden = Browser { key: 1, tor: true, shown: false };
    lemma_short_lists(plain);
    lemma_short_lists(hidden);
    lemma_two_browsers(plain, as_tor);
    lemma_two_browsers(hidden, plain);
}

} // verus!
