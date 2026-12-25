// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which browser a link in a message opens in (D900, D901, D902).
//!
//! Component 158 of [verification.md](../../../docs/verification.md), "Which
//! browser a link opens in", properties LB-1 to LB-13. The user chooses the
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
//! - [`names_another_site`]: whether a link's text passes one site off as
//!   another;
//! - [`start`]: whether the browser is started, or the link copied since a Tor
//!   Browser runs that takes none.
//!
//! The shell finds the browsers and starts them, and gives each a number of
//! its own, its key. Where two entries have one key, the first counts and the
//! others are as if they were not there (LB-11).
use crate::egress::{LinkFacts, PanelPolicy};
#[cfg(verus_only)]
use crate::egress::{LinkModel, NetworkPolicy, file, ftp, magnet, mailto, spec_link_action};
#[cfg(verus_only)]
use crate::network::{http, https, same_folded};
use vstd::prelude::*;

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

/// The resolved `links.open_with`.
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
/// `links.leave_unasked`: `never`, `proxy` or `tor` (D902).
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
    /// The resolved `links.open_with` in the panel's room.
    pub rule: Rule,
    /// The resolved `links.leave_unasked` in the panel's room: what a link may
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
    /// Start the browser with the link.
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

/// LB-4. What `links.open_with` names, if it is there.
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

/// LB-8. Whether a link may be opened with a target.
pub closed spec fn spec_may_open(
    link: LinkModel,
    target: Target,
    browsers: Seq<Browser>,
    warned: Leaves,
    policy: PanelPolicy,
) -> bool {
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

/// The policy under which a browser connects as the account does: `direct`,
/// with `network.require_tor` off.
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

/// Says what a link opened in a browser other than Tor Browser leaves behind,
/// for a panel whose network policy is `policy`.
///
/// LB-2: Tor under `tor` and `tor-external`, under every policy while
/// `network.require_tor` is on, and where the policy is not known; else the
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
    // Stub of the frozen spec: nothing is ever left behind. The prover writes the body.
    let _ = policy;
    Leaves::Nothing
}

/// Decides what a click on a link does, from what the shell read of the link,
/// the browsers it found in the user's order, and `click`.
///
/// - LB-1: every link of a pooled message is refused, a Matrix link too (D46,
///   D902). Else a Matrix link opens in Kyubi, a local path and an unknown
///   scheme are refused, and a `magnet` link is only copied, under every
///   policy.
/// - LB-3: for `mailto` and `ftp` it always asks.
/// - LB-4: a web link opens at once exactly when `links.open_with` names a
///   browser that is there, the address raises no doubt, the user did not ask
///   for the panel, and LB-5 allows it. Else it asks.
/// - LB-5: where a browser leaves Tor or the proxy behind, only Tor Browser
///   opens unasked, unless `links.leave_unasked` covers what is left behind:
///   `tor` covers everything, `proxy` the proxy (D902). A policy that is not
///   known counts as Tor. What `links.open_with` names, and where it was set,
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
                    ) ==> marked == Some(Target::Browser(browsers@[i].key))
                &&& marked == Some(Target::System) <==> !(leaves is Tor) && !click.doubtful
                    && forall|i: int| #[trigger] counts(browsers@, i) ==> !browsers@[i].shown
            }
        }),
{
    // Stub of the frozen spec: every link is refused. The prover writes the body.
    let _ = (link, browsers, click);
    Decision::Refuse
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
    // Stub of the frozen spec: offers nothing. The prover writes the body.
    let _ = browsers;
    Vec::new()
}

/// Decides whether a link may be opened with `target`, asked when the user
/// presses in a panel that warned of `warned`, with the browsers and the
/// policy as they are then. Before a link opens at once, `warned` is the
/// consent [`decide`] was given, [`Click::agreed`], so that a connection that
/// changed since is seen (D902).
///
/// LB-8: the target must be there. A browser gets only `http` and `https`
/// links, so an address is never read as an option (D901); the system's
/// handler gets `mailto` and `ftp` links as well; and nothing else is opened.
/// Where the browser would now leave more behind than the panel said, only
/// Tor Browser opens, and the shell asks anew. The answer never depends on
/// anything else, so what the user was told of, they may open. LB-12: no
/// precondition and no panic.
pub fn may_open(
    link: &LinkFacts,
    target: Target,
    browsers: &[Browser],
    warned: Leaves,
    policy: PanelPolicy,
) -> (r: bool)
    ensures
        r == spec_may_open(link@, target, browsers@, warned, policy),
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
            &&& target matches Target::Browser(key) ==> (r <==> web && exists|i: int| #[trigger]
                counts(browsers@, i) && browsers@[i].key == key && (told || browsers@[i].tor))
            &&& target is System ==> (r <==> (web || program) && told)
        }),
{
    // Stub of the frozen spec: nothing may be opened. The prover writes the body.
    let _ = (link, target, browsers, warned, policy);
    false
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
        // LB-9. Under `direct` alone, and not while `network.require_tor` is
        // on.
        r <==> like_a_browser(policy),
{
    // Stub of the frozen spec: never offered. The prover writes the body.
    let _ = policy;
    false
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
    // Stub of the frozen spec: raises no doubt. The prover writes the body.
    let _ = (shown, host, credentials);
    false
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
    // Stub of the frozen spec: always copies. The prover writes the body.
    let _ = (tor, running);
    Start::CopyInstead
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
/// `network.require_tor` on, and a policy that is not known.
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
}

/// LB-5. "Don't ask again", as D902 has it: after a panel that raised no
/// doubt, the choice of a browser it offered, with consent to what it warned
/// of, opens the same link at once. Where it warned of nothing, the consent
/// stays as it was; so without one, a choice made under a plain `direct`
/// connection opens nothing but Tor Browser under any other.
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
            let agreed = if warned is Nothing {
                click.agreed
            } else {
                warned
            };
            let chosen = Click { rule: Rule::Browser(key), agreed, ask: false, ..click };
            let then = spec_decide(link, browsers, Click { policy: later, ..chosen });
            let opens = then == (Decision::Open { with: Target::Browser(key) });
            &&& spec_decide(link, browsers, chosen) == (Decision::Open {
                with: Target::Browser(key),
            })
            &&& opens || then is Ask
            &&& agreed is Nothing && !like_a_browser(later) && !(exists|i: int| #[trigger]
                counts(browsers, i) && browsers[i].key == key && browsers[i].tor) ==> !opens
            &&& warned is Tor ==> opens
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
}

/// LB-7, in values: the browsers of [`example`] but the hidden one, in their
/// order; and the system's handler where nothing is left to show.
pub proof fn lemma_lb7_by_example()
    ensures
        spec_offered(example()) == seq![Target::Browser(1), Target::Browser(2), Target::Browser(4)],
        spec_offered(seq![Browser { key: 3, tor: false, shown: false }]) == seq![Target::System],
        spec_offered(Seq::empty()) == seq![Target::System],
{
}

/// LB-8. Kyubi informs and does not prevent: while nothing changed since the
/// panel was drawn, every browser it offers opens the link, under every
/// connection, and so does the target of a link that opens at once, asked with
/// the consent it opens by. The system's program for `mailto` and `ftp` does
/// too. Any other link opens in nothing. That a message is pooled,
/// [`may_open`] is not told: no panel is drawn for its links.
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
                    ==> spec_may_open(link, target, browsers, leaves, click.policy),
                Decision::Open { with } => spec_may_open(
                    link,
                    with,
                    browsers,
                    click.agreed,
                    click.policy,
                ),
                Decision::AskSystem { leaves } => spec_may_open(
                    link,
                    Target::System,
                    browsers,
                    leaves,
                    click.policy,
                ),
                _ => click.pooled || !spec_may_open(link, target, browsers, now, click.policy),
            }
        }),
{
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
            spec_may_open(link, with, browsers, click.agreed, later) <==> spec_decide(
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
                spec_may_open(link, target, example(), warned, policy);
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
            &&& !opens(Target::Browser(9), Leaves::Tor, direct)
        }),
{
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
}

} // verus!
