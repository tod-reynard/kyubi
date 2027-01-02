// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding an account: what a stopped or failed add undoes and leaves behind,
//! which accounts are the user who logs in, which login through the browser is
//! taken and what kyubi does with its page, and what the form warns of about a
//! proxy.
//!
//! Component 98 of [verification.md](../../../docs/verification.md),
//! properties AA-1 to AA-11 (D310, D311;
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#adding-an-account)).
//! The shell carries the add out and keeps how far it got as a [`Reached`]:
//!
//! - `Stores` from before it makes the store key, so that a key without its
//!   directories is undone too;
//! - `Sent` from before the login request leaves. An add that waits for the
//!   user to come back from the browser has sent no login: it is at `Stores`;
//! - `Accepted` once it has read an answer that holds a session;
//! - `Recorded` once the registry entry is written;
//! - `Published` from before the first request that may publish a
//!   cross-signing identity or a key backup. Until then the shell publishes
//!   nothing but the device.
//!
//! A press of Stop asks [`may_drop`]. An add that stopped or failed asks
//! [`undo`], and carries the answer out in the order of its fields: the
//! sign-out needs the session, and an entry without its stores would be a
//! broken account, where stores without an entry are an orphan. It then says
//! what [`left_behind`] answers. From `Published` on nothing is undone and the
//! account stays: its stores hold the only private keys of an identity that
//! may be published.
//!
//! The form asks [`held_as`] before a login, and the login [`same_user`] after
//! it (D96). A login through the browser asks [`browser_method`] which one it
//! is and [`login_page`] about its page, and the field for a proxy's address
//! asks [`hop_warnings`].
//!
//! User IDs, server names and proxy hosts pass through here and are never in
//! a `Debug` output: no type of this module holds one.
use crate::egress::NetworkPolicy;
#[cfg(verus_only)]
use crate::egress::{
    Destination, EgressSettings, LinkAction, LinkModel, OsFetch, Stage, Transport,
    lemma_la6_confirm_agrees_with_the_route, lemma_la7_the_answer_is_a_function_of_the_link,
    spec_allowed, spec_link_action, spec_permit,
};
use crate::ids::{decimal_at, digit, ipv6_char};
#[cfg(verus_only)]
use crate::ids::{decimal_value, ipv4_split, ipv6_literal_ok, is_digit, is_ipv6_char, octet_ok};
use crate::network::{Environment, UrlParts, eq_folded, is_http, is_https, is_same_host, utf8};
#[cfg(verus_only)]
use crate::network::{
    UrlModel, dotless, fold, http, https, lemma_np1_comparison_is_an_equivalence,
    lemma_np1_comparison_is_ascii_case_insensitive, lemma_np1_same_host_is_an_equivalence,
    lemma_np1_trailing_dots_are_ignored, lemma_np1_words_are_their_ascii_bytes, same_folded,
    same_host,
};
use crate::settings::bytes_eq;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// AA-1, AA-2. The place of a stage in the order an add goes through them.
pub closed spec fn spec_stage(reached: Reached) -> int {
    match reached {
        Reached::Nothing => 0,
        Reached::Stores => 1,
        Reached::Sent => 2,
        Reached::Accepted => 3,
        Reached::Recorded => 4,
        Reached::Published => 5,
    }
}

/// AA-1. Whether an add may be dropped at once: its login has not been sent.
pub closed spec fn spec_may_drop(reached: Reached) -> bool {
    spec_stage(reached) < spec_stage(Reached::Sent)
}

/// AA-2. What an add that stopped or failed undoes: each thing from the stage
/// on that made it, and nothing at all from the point of no return on.
pub closed spec fn spec_undo(reached: Reached) -> Undo {
    let undone = spec_stage(reached) < spec_stage(Reached::Published);
    Undo {
        sign_out: undone && spec_stage(reached) >= spec_stage(Reached::Accepted),
        remove_entry: undone && spec_stage(reached) >= spec_stage(Reached::Recorded),
        delete_stores: undone && spec_stage(reached) >= spec_stage(Reached::Stores),
    }
}

/// AA-3. Whether the answer to a login refuses it: a Matrix error whose HTTP
/// status is of the class 4xx, and is not 408, which says that the server
/// gave up waiting. No answer, and any other, says nothing of the login.
pub closed spec fn spec_refused(answer: Option<u16>) -> bool {
    match answer {
        Some(status) => status / 100 == 4 && status != 408,
        None => false,
    }
}

/// AA-3. What is left of an add that stopped or failed. `answer` is read of a
/// login that was sent and not accepted, and `signed_out` of one that was
/// accepted and undone.
pub closed spec fn spec_left_behind(
    reached: Reached,
    answer: Option<u16>,
    signed_out: bool,
) -> Left {
    match reached {
        Reached::Nothing | Reached::Stores => Left::Nothing,
        Reached::Sent => if spec_refused(answer) {
            Left::Nothing
        } else {
            Left::Unknown
        },
        Reached::Accepted | Reached::Recorded => if signed_out {
            Left::Nothing
        } else {
            Left::Device
        },
        Reached::Published => Left::Kept,
    }
}

/// AA-5. Whether two user IDs, as UTF-8 bytes, are one user: they are equal
/// ASCII case-insensitively, as a whole.
pub closed spec fn spec_same_user(typed: Seq<u8>, given: Seq<u8>) -> bool {
    same_folded(typed, given)
}

/// AA-6. The first place from `from` on in `held` that is known to hold the
/// user `typed`.
pub closed spec fn spec_held_from(typed: Seq<u8>, held: Seq<Option<Seq<u8>>>, from: int) -> Option<
    int,
>
    decreases held.len() - from,
{
    if from < 0 || from >= held.len() {
        None
    } else if held[from] is Some && spec_same_user(typed, held[from]->0) {
        Some(from)
    } else {
        spec_held_from(typed, held, from + 1)
    }
}

/// AA-6. The first of the accounts whose user ID is known to be the user
/// `typed`.
pub closed spec fn spec_held_as(typed: Seq<u8>, held: Seq<Option<Seq<u8>>>) -> Option<int> {
    spec_held_from(typed, held, 0)
}

/// AA-6. Whether the user ID of one of the accounts is not known.
pub closed spec fn spec_some_unknown(held: Seq<Option<Seq<u8>>>) -> bool {
    exists|i: int| 0 <= i < held.len() && (#[trigger] held[i]) is None
}

/// The accounts' user IDs as the decision sees them: the UTF-8 bytes of each
/// that is known.
pub open spec fn held_model(held: Seq<Option<String>>) -> Seq<Option<Seq<u8>>> {
    held.map_values(
        |id: Option<String>|
            match id {
                Some(text) => Some(encode_utf8(text@)),
                None => None,
            },
    )
}

/// AA-7. What kyubi does with the address of a login page: nothing with one
/// that is no web page; else what the policy allows of the browser, and
/// `network.tor.required` allows none. Where the user takes the address to Tor
/// Browser, a new identity there is advised when another account has logged in
/// through a browser.
pub closed spec fn spec_login_page(
    policy: NetworkPolicy,
    require_tor: bool,
    other_browser_login: bool,
    page: UrlModel,
) -> PageStep {
    if !same_folded(page.scheme, https()) && !same_folded(page.scheme, http()) {
        PageStep::Refuse
    } else if require_tor {
        PageStep::ShowOnly { new_identity: other_browser_login }
    } else {
        match policy {
            NetworkPolicy::Tor | NetworkPolicy::TorExternal => PageStep::ShowOnly {
                new_identity: other_browser_login,
            },
            NetworkPolicy::Proxy => PageStep::AskFirst,
            NetworkPolicy::Direct => PageStep::Open,
        }
    }
}

/// The bytes of `localhost`.
pub closed spec fn localhost() -> Seq<u8> {
    seq![0x6cu8, 0x6fu8, 0x63u8, 0x61u8, 0x6cu8, 0x68u8, 0x6fu8, 0x73u8, 0x74u8]
}

/// AA-9. Whether `h` is four decimal numbers from 0 to 255 with a `.` at each
/// of `a`, `b` and `c`, none of them written with a zero it does not need.
pub closed spec fn quad_at(h: Seq<u8>, a: int, b: int, c: int) -> bool {
    &&& ipv4_split(h, a, b, c)
    &&& a == 1 || h[0] != 0x30u8
    &&& b == a + 2 || h[a + 1] != 0x30u8
    &&& c == b + 2 || h[b + 1] != 0x30u8
    &&& h.len() == c + 2 || h[c + 1] != 0x30u8
}

/// AA-9. Whether a host is an IPv4 literal: a dotted quad.
pub closed spec fn spec_quad(h: Seq<u8>) -> bool {
    exists|a: int, b: int, c: int| #[trigger] quad_at(h, a, b, c)
}

/// AA-9. Whether a host is a dotted quad in 127.0.0.0/8: its first number is
/// 127.
pub closed spec fn spec_loopback_quad(h: Seq<u8>) -> bool {
    exists|a: int, b: int, c: int| #[trigger]
        quad_at(h, a, b, c) && decimal_value(h.subrange(0, a)) == 127
}

/// AA-9. Whether a host is an IP literal, which no resolver is asked for: a
/// dotted quad, or an IPv6 literal in brackets. Every other host is a name.
pub closed spec fn spec_address(h: Seq<u8>) -> bool {
    spec_quad(h) || ipv6_literal_ok(h)
}

/// AA-9. Whether a host is this machine: a dotted quad in 127.0.0.0/8,
/// `[::1]`, or `localhost`, compared ASCII case-insensitively and without
/// trailing dots.
pub closed spec fn spec_on_machine(h: Seq<u8>) -> bool {
    ||| spec_loopback_quad(h)
    ||| h =~= seq![0x5bu8, 0x3au8, 0x3au8, 0x31u8, 0x5du8]
    ||| same_host(h, localhost())
}

/// AA-9. What the form warns of about the endpoint of a `tor-external` or
/// `proxy` account: a name goes to the system resolver, and the hop to an
/// endpoint off the machine is in clear unless a `proxy` account reaches it by
/// `https`. The second is not said of the endpoint kyubi filled in for a
/// `tor-external` account on Tails or Whonix, while it is unchanged.
pub closed spec fn spec_hop_warnings(
    policy: NetworkPolicy,
    proxy: UrlModel,
    env: Environment,
    unchanged: bool,
) -> HopWarnings {
    let encrypted = policy is Proxy && same_folded(proxy.scheme, https());
    let exempt = policy is TorExternal && !(env is Plain) && unchanged;
    if policy is TorExternal || policy is Proxy {
        HopWarnings {
            resolves_name: !spec_address(proxy.host),
            clear_hop: !spec_on_machine(proxy.host) && !encrypted && !exempt,
        }
    } else {
        HopWarnings { resolves_name: false, clear_hop: false }
    }
}

/// AA-11. Which login through the browser an add takes, of those the server
/// offers: single sign-on before OAuth, and OAuth only with the user's
/// agreement, which is asked for where it is missing.
pub closed spec fn spec_browser_method(sso: bool, oauth: bool, agreed: bool) -> BrowserMethod {
    if sso {
        BrowserMethod::Sso
    } else if oauth {
        if agreed {
            BrowserMethod::OAuth
        } else {
            BrowserMethod::AskOAuth
        }
    } else {
        BrowserMethod::Nothing
    }
}

/// A URL of which only the scheme matters, for the lemmas in values.
pub open spec fn scheme_only(scheme: Seq<u8>) -> UrlModel {
    UrlModel { scheme, host: Seq::<u8>::empty(), port: None }
}

/// A URL of a scheme and a host that names no port, for the lemmas in values.
pub open spec fn no_port(scheme: Seq<u8>, host: Seq<u8>) -> UrlModel {
    UrlModel { scheme, host, port: None }
}

/// How far an add got.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    /// Nothing is made.
    Nothing,
    /// The store key and the store directories are made, or being made. No
    /// login is sent.
    Stores,
    /// The login request is sent, or being sent, and no answer that accepts it
    /// is read.
    Sent,
    /// The server accepted the login: it holds a new device.
    Accepted,
    /// The registry entry is written, too. Nothing but the device is
    /// published.
    Recorded,
    /// A cross-signing identity or a key backup is published, or may be: the
    /// first request that can publish one is sent, or being sent. From here on
    /// the account stays.
    Published,
}

/// What an add that stopped or failed undoes, in the order it is done.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Undo {
    /// Sign the new device out.
    pub sign_out: bool,
    /// Remove the account's registry entry.
    pub remove_entry: bool,
    /// Delete the store directories, the store key and the stored session.
    pub delete_stores: bool,
}

/// What is left of an add that stopped or failed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// No device is left on the server. It may still have seen the attempt.
    Nothing,
    /// Possibly a device: the login was sent, and whether it was accepted is
    /// not known.
    Unknown,
    /// A device: the login was accepted, and its sign-out was not confirmed.
    Device,
    /// The account itself: it is in the list, signed in, and its device and
    /// what it published are the account's. Nothing was undone.
    Kept,
}

/// What the accounts kyubi has say of a user ID typed for a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeldAs {
    /// The account at this place in the list is that user, and none before it
    /// is known to be.
    At(usize),
    /// No account is that user.
    NotHeld,
    /// No account is known to be that user, and the user ID of at least one is
    /// not known.
    CannotTell,
}

/// What kyubi does with the address of a login page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageStep {
    /// Hand it to the system browser at once: the user has just asked for a
    /// login through the browser.
    Open,
    /// Show it, warn that the browser bypasses the proxy, and hand it over on
    /// a press.
    AskFirst,
    /// Show it to be copied, and never hand it over.
    ShowOnly {
        /// Advise "New Identity" in Tor Browser before the address is opened
        /// there, so that this login shares no cookies and no circuit with
        /// that of another account.
        new_identity: bool,
    },
    /// Neither open nor show it: it is no web page.
    Refuse,
}

/// What the form warns of about a proxy's address.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HopWarnings {
    /// The system resolver learns the endpoint's name.
    pub resolves_name: bool,
    /// The way to the endpoint is not encrypted, so the network it crosses can
    /// read which homeserver the account uses.
    pub clear_hop: bool,
}

/// Which login through the browser an add takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserMethod {
    /// The server's single sign-on, `m.login.sso`.
    Sso,
    /// The server's OAuth 2.0 authorization server, with which kyubi registers.
    OAuth,
    /// None yet: OAuth is the only one offered, and the user is asked first,
    /// since registering tells the server's operator that they run Kyubi.
    AskOAuth,
    /// None: the server offers no login through the browser.
    Nothing,
}

/// Says whether a stop by the user may drop an add at once, at the stage it
/// reached.
///
/// AA-1: it may exactly while no login has been sent. From then on the answer
/// may be a new device, which must be waited for and signed out, and from
/// `Published` on the account stays. AA-10: the function has no precondition
/// and never panics.
pub fn may_drop(reached: Reached) -> (drops: bool)
    ensures
        drops == spec_may_drop(reached),
        drops <==> reached is Nothing || reached is Stores,
{
    matches!(reached, Reached::Nothing | Reached::Stores)
}

/// Says what an add undoes that stopped or failed at the stage it reached.
///
/// AA-2: before `Published`, the sign-out exactly when the server accepted the
/// login, the registry entry's removal exactly when it was written, and the
/// deletion of stores and secrets exactly when they were made. From
/// `Published` on nothing at all: undoing would delete the only private keys
/// of a published identity. AA-10: the function has no precondition and never
/// panics.
pub fn undo(reached: Reached) -> (steps: Undo)
    ensures
        steps == spec_undo(reached),
        reached is Nothing ==> !steps.sign_out && !steps.remove_entry && !steps.delete_stores,
        reached is Stores ==> !steps.sign_out && !steps.remove_entry && steps.delete_stores,
        reached is Sent ==> !steps.sign_out && !steps.remove_entry && steps.delete_stores,
        reached is Accepted ==> steps.sign_out && !steps.remove_entry && steps.delete_stores,
        reached is Recorded ==> steps.sign_out && steps.remove_entry && steps.delete_stores,
        reached is Published ==> !steps.sign_out && !steps.remove_entry && !steps.delete_stores,
{
    match reached {
        Reached::Nothing | Reached::Published => Undo {
            sign_out: false,
            remove_entry: false,
            delete_stores: false,
        },
        Reached::Stores | Reached::Sent => Undo {
            sign_out: false,
            remove_entry: false,
            delete_stores: true,
        },
        Reached::Accepted => Undo { sign_out: true, remove_entry: false, delete_stores: true },
        Reached::Recorded => Undo { sign_out: true, remove_entry: true, delete_stores: true },
    }
}

/// Says what is left of an add that stopped or failed, once [`undo`]'s steps
/// are over. `answer` is the HTTP status of the answer to the login when that
/// answer carried a Matrix error (`errcode`), and `None` when there was no
/// answer or any other. A token endpoint's answers carry none: for an OAuth
/// login, an error that RFC 6749, section 5.2, names is given as 400, and any
/// other as `None`. `signed_out` says whether the server confirmed the
/// sign-out.
///
/// AA-3: the account itself exactly from `Published` on; a device exactly when
/// the login was accepted, the add was undone and the sign-out not confirmed;
/// possibly one exactly when the login was sent, not accepted and not refused;
/// else no device. A refusal is a Matrix error with a status from 400 to 499
/// other than 408. It rests on the login having been sent once: a refusal
/// says nothing of an earlier try. AA-10: the function has no precondition and
/// never panics.
pub fn left_behind(reached: Reached, answer: Option<u16>, signed_out: bool) -> (left: Left)
    ensures
        left == spec_left_behind(reached, answer, signed_out),
        left is Kept <==> reached is Published,
        left is Unknown <==> reached is Sent && (answer is None || answer->0 < 400 || answer->0
            == 408 || answer->0 > 499),
        left is Device <==> (reached is Accepted || reached is Recorded) && !signed_out,
{
    match reached {
        Reached::Nothing | Reached::Stores => Left::Nothing,
        Reached::Sent => if refused(answer) {
            Left::Nothing
        } else {
            Left::Unknown
        },
        Reached::Accepted | Reached::Recorded => if signed_out {
            Left::Nothing
        } else {
            Left::Device
        },
        Reached::Published => Left::Kept,
    }
}

/// Says whether two whole user IDs are one user: the one typed and the one the
/// server signed in (D96).
///
/// AA-5: they are exactly when they have as many bytes, and each byte of one
/// is the other's or the same ASCII letter in the other case. AA-10: the
/// function has no precondition and never panics.
pub fn same_user(typed: &str, given: &str) -> (same: bool)
    ensures
        same == spec_same_user(encode_utf8(typed@), encode_utf8(given@)),
        ({
            let a = encode_utf8(typed@);
            let b = encode_utf8(given@);
            same <==> a.len() == b.len() && forall|i: int|
                #![trigger a[i]]
                #![trigger b[i]]
                0 <= i < a.len() ==> {
                    ||| a[i] == b[i]
                    ||| 0x41 <= a[i] <= 0x5a && b[i] == a[i] + 0x20
                    ||| 0x41 <= b[i] <= 0x5a && a[i] == b[i] + 0x20
                }
        }),
{
    proof {
        lemma_np1_comparison_is_ascii_case_insensitive(encode_utf8(typed@), encode_utf8(given@));
    }
    eq_folded(utf8(typed), utf8(given))
}

/// Finds the account that is the user `typed` already, among the user IDs of
/// the accounts kyubi has, so that the form warns before a second login. An
/// account whose user ID cannot be read, as while it is locked, is `None` in
/// the list.
///
/// AA-6: the answer is the first place in `held` whose user ID is known and is
/// the same user ([`same_user`]), whatever is not known of the others. Without
/// one it is `NotHeld` exactly when every user ID is known, and `CannotTell`
/// when one is not. A place is one in the list as given: read it before the
/// list changes. AA-10: the function has no precondition and never panics.
pub fn held_as(typed: &str, held: &[Option<String>]) -> (answer: HeldAs)
    ensures
        match answer {
            HeldAs::At(i) => spec_held_as(encode_utf8(typed@), held_model(held@)) == Some(i as int),
            HeldAs::NotHeld => spec_held_as(encode_utf8(typed@), held_model(held@)) is None
                && !spec_some_unknown(held_model(held@)),
            HeldAs::CannotTell => spec_held_as(encode_utf8(typed@), held_model(held@)) is None
                && spec_some_unknown(held_model(held@)),
        },
        answer is At ==> {
            &&& answer->0 < held@.len()
            &&& held@[answer->0 as int] is Some
            &&& spec_same_user(encode_utf8(typed@), encode_utf8(held@[answer->0 as int]->0@))
            &&& forall|j: int|
                0 <= j < answer->0 && (#[trigger] held@[j]) is Some ==> !spec_same_user(
                    encode_utf8(typed@),
                    encode_utf8(held@[j]->0@),
                )
        },
        answer is NotHeld <==> forall|j: int|
            0 <= j < held@.len() ==> (#[trigger] held@[j]) is Some && !spec_same_user(
                encode_utf8(typed@),
                encode_utf8(held@[j]->0@),
            ),
        answer is CannotTell <==> (exists|j: int|
            0 <= j < held@.len() && (#[trigger] held@[j]) is None) && (forall|j: int|
            0 <= j < held@.len() && (#[trigger] held@[j]) is Some ==> !spec_same_user(
                encode_utf8(typed@),
                encode_utf8(held@[j]->0@),
            )),
{
    let ghost wanted = encode_utf8(typed@);
    let ghost model = held_model(held@);
    let mut at: usize = 0;
    let mut all_known = true;
    while at < held.len()
        invariant
            at <= held@.len(),
            wanted == encode_utf8(typed@),
            model == held_model(held@),
            spec_held_from(wanted, model, at as int) == spec_held_as(wanted, model),
            all_known <==> forall|j: int| 0 <= j < at ==> (#[trigger] held@[j]) is Some,
            forall|j: int|
                0 <= j < at && (#[trigger] held@[j]) is Some ==> !spec_same_user(
                    wanted,
                    encode_utf8(held@[j]->0@),
                ),
        decreases held@.len() - at,
    {
        match &held[at] {
            Some(id) => if same_user(typed, id.as_str()) {
                return HeldAs::At(at);
            },
            None => all_known = false,
        }
        at += 1;
    }
    proof {
        if !all_known {
            let unknown = choose|j: int| 0 <= j < held@.len() && (#[trigger] held@[j]) is None;
            assert(model[unknown] is None);
        }
    }
    if all_known {
        HeldAs::NotHeld
    } else {
        HeldAs::CannotTell
    }
}

/// Says what kyubi does with the address of the page a login through the
/// browser leads to, for an add under `policy` while the resolved
/// `network.tor.required` is `require_tor`. `other_browser_login` says whether
/// another account on this machine has already logged in through a browser;
/// say `true` when that is not known.
///
/// AA-7: it hands the page to the system browser at once only under `direct`,
/// and after a warning only under `proxy`. Under `tor` and `tor-external`, and
/// under every policy while `require_tor` is on, it shows the address and
/// never opens it, and advises "New Identity" in Tor Browser exactly when
/// `other_browser_login`. An address whose scheme is neither `https` nor `http`,
/// compared ASCII case-insensitively, is refused under every policy. Of `page`
/// only the scheme is read. AA-8: it hands over no page that a click on a link
/// to it could not. AA-10: the function has no precondition and never panics.
pub fn login_page(
    policy: NetworkPolicy,
    require_tor: bool,
    other_browser_login: bool,
    page: &UrlParts,
) -> (step: PageStep)
    ensures
        step == spec_login_page(policy, require_tor, other_browser_login, page@),
        ({
            let web = same_folded(page@.scheme, https()) || same_folded(page@.scheme, http());
            &&& step is Open <==> web && policy is Direct && !require_tor
            &&& step is AskFirst <==> web && policy is Proxy && !require_tor
            &&& step is ShowOnly <==> web && (policy is Tor || policy is TorExternal || require_tor)
            &&& step is Refuse <==> !web
        }),
        step is ShowOnly ==> (step->new_identity <==> other_browser_login),
{
    let scheme = utf8(&page.scheme);
    if !is_https(scheme) && !is_http(scheme) {
        PageStep::Refuse
    } else if require_tor {
        PageStep::ShowOnly { new_identity: other_browser_login }
    } else {
        match policy {
            NetworkPolicy::Tor | NetworkPolicy::TorExternal => PageStep::ShowOnly {
                new_identity: other_browser_login,
            },
            NetworkPolicy::Proxy => PageStep::AskFirst,
            NetworkPolicy::Direct => PageStep::Open,
        }
    }
}

/// Says what the form warns of about the address of a proxy, or of the user's
/// Tor, typed for an account under `policy`. `env` is the system in force
/// ([`crate::network::env_in_force`]), for which kyubi fills in the address of
/// its Tor, and `unchanged` says whether the address is still the one that was
/// filled in.
///
/// AA-9: under `tor-external` and `proxy` the system resolver learns the
/// endpoint exactly when its host is no IP literal, `localhost` included. The
/// hop to an endpoint that is not this machine is in clear under
/// `tor-external`, and under `proxy` unless the scheme is `https`. This
/// machine is an address in 127.0.0.0/8, `[::1]` or `localhost`. The address
/// filled in for a `tor-external` account on Tails or Whonix is exempt from
/// this warning while it is unchanged. Under `tor` and `direct` there is no
/// warning. The host is read here, whatever kind the URL library took it for,
/// and the port is not read. AA-10: the function has no precondition and never
/// panics.
pub fn hop_warnings(
    policy: NetworkPolicy,
    proxy: &UrlParts,
    env: Environment,
    unchanged: bool,
) -> (warnings: HopWarnings)
    ensures
        warnings == spec_hop_warnings(policy, proxy@, env, unchanged),
        // The policies that read no proxy's address.
        policy is Tor || policy is Direct ==> !warnings.resolves_name && !warnings.clear_hop,
        // The resolver, under the two that do.
        policy is TorExternal || policy is Proxy ==> (warnings.resolves_name <==> !spec_address(
            proxy@.host,
        )),
        // The hop off the machine.
        policy is TorExternal && (env is Tails || env is Whonix) && unchanged
            ==> !warnings.clear_hop,
        policy is TorExternal && (env is Plain || !unchanged) ==> (warnings.clear_hop
            <==> !spec_on_machine(proxy@.host)),
        policy is Proxy && same_folded(proxy@.scheme, https()) ==> !warnings.clear_hop,
        policy is Proxy && !same_folded(proxy@.scheme, https()) ==> (warnings.clear_hop
            <==> !spec_on_machine(proxy@.host)),
{
    let exempt = match policy {
        NetworkPolicy::Tor | NetworkPolicy::Direct => return HopWarnings {
            resolves_name: false,
            clear_hop: false,
        },
        NetworkPolicy::TorExternal => unchanged && !matches!(env, Environment::Plain),
        NetworkPolicy::Proxy => is_https(utf8(&proxy.scheme)),
    };
    let host = utf8(&proxy.host);
    let quad = is_quad(host);
    HopWarnings {
        resolves_name: !quad && !is_ipv6_literal(host),
        clear_hop: !exempt && !on_machine(host, quad),
    }
}

/// Says which login through the browser an add takes. `sso` and `oauth` say
/// whether the server offers single sign-on and an OAuth 2.0 authorization
/// server, and `agreed` whether the user agreed to OAuth for this server, told
/// that it tells the server's operator that they run Kyubi (D311).
///
/// AA-11: single sign-on exactly when the server offers it; OAuth exactly when
/// it is the only one offered and the user agreed to it; the question exactly
/// when it is the only one offered and the user has not agreed; and none
/// exactly when the server offers neither. Where single sign-on is offered,
/// `oauth` is not read, so the shell need not ask the server for it. AA-10: the
/// function has no precondition and never panics.
pub fn browser_method(sso: bool, oauth: bool, agreed: bool) -> (method: BrowserMethod)
    ensures
        method == spec_browser_method(sso, oauth, agreed),
        method is Sso <==> sso,
        method is OAuth <==> !sso && oauth && agreed,
        method is AskOAuth <==> !sso && oauth && !agreed,
        method is Nothing <==> !sso && !oauth,
{
    if sso {
        BrowserMethod::Sso
    } else if oauth && agreed {
        BrowserMethod::OAuth
    } else if oauth {
        BrowserMethod::AskOAuth
    } else {
        BrowserMethod::Nothing
    }
}

/// Whether the answer to a login refuses it.
fn refused(answer: Option<u16>) -> (r: bool)
    ensures
        r == spec_refused(answer),
{
    match answer {
        Some(status) => status / 100 == 4 && status != 408,
        None => false,
    }
}

/// Whether `h[start..end]` is one of a dotted quad's four numbers: 0 to 255 in
/// decimal, without a zero it does not need.
spec fn number_at(h: Seq<u8>, start: int, end: int) -> bool {
    octet_ok(h.subrange(start, end)) && (end == start + 1 || h[start] != 0x30u8)
}

/// Whether the digits that begin at `start` end at `end`, and are one of a
/// dotted quad's numbers.
spec fn number_ends(h: Seq<u8>, start: int, end: int) -> bool {
    &&& start < end <= h.len()
    &&& number_at(h, start, end)
    &&& end == h.len() || !is_digit(h[end])
}

/// Where the digits that begin at `start` end, if they are one of a dotted
/// quad's numbers.
fn number_end(h: &[u8], start: usize) -> (found: Option<usize>)
    requires
        start <= h@.len(),
    ensures
        found matches Some(end) ==> number_ends(h@, start as int, end as int),
        found is None ==> forall|end: int| !number_ends(h@, start as int, end),
{
    let mut end = start;
    while end < h.len() && digit(h[end])
        invariant
            start <= end <= h@.len(),
            forall|k: int| start <= k < end ==> is_digit(#[trigger] h@[k]),
        decreases h@.len() - end,
    {
        end += 1;
    }
    proof {
        assert forall|other: int| number_ends(h@, start as int, other) implies other == end by {
            lemma_digits_of(h@, start as int, other);
        }
    }
    if decimal_at(h, start, end, 3, 255).is_some() && (end - start == 1 || h[start] != b'0') {
        Some(end)
    } else {
        None
    }
}

/// Where the number that begins at `start` ends, if it is one of a dotted
/// quad's and a dot follows it.
fn number_and_dot(h: &[u8], start: usize) -> (found: Option<usize>)
    requires
        start <= h@.len(),
    ensures
        found matches Some(end) ==> number_ends(h@, start as int, end as int) && end < h@.len()
            && h@[end as int] == b'.',
        found is None ==> forall|end: int| #[trigger]
            number_ends(h@, start as int, end) && end < h@.len() ==> h@[end] != b'.',
{
    let found = number_end(h, start);
    proof {
        if let Some(end) = found {
            assert forall|other: int| #[trigger] number_ends(h@, start as int, other) implies other
                == end by {
                lemma_one_end(h@, start as int, end as int, other);
            }
        }
    }
    match found {
        Some(end) if end < h.len() && h[end] == b'.' => Some(end),
        _ => None,
    }
}

/// Whether a host is a dotted quad.
fn is_quad(h: &[u8]) -> (r: bool)
    ensures
        r == spec_quad(h@),
{
    proof {
        assert forall|a: int, b: int, c: int| #[trigger] quad_at(h@, a, b, c) implies number_ends(
            h@,
            0,
            a,
        ) && number_ends(h@, a + 1, b) && number_ends(h@, b + 1, c) && number_ends(
            h@,
            c + 1,
            h@.len() as int,
        ) by {}
    }
    let Some(a) = number_and_dot(h, 0) else {
        return false;
    };
    proof {
        assert forall|end: int| #[trigger] number_ends(h@, 0, end) implies end == a by {
            lemma_one_end(h@, 0, a as int, end);
        }
    }
    let Some(b) = number_and_dot(h, a + 1) else {
        return false;
    };
    proof {
        assert forall|end: int| #[trigger] number_ends(h@, a + 1, end) implies end == b by {
            lemma_one_end(h@, a + 1, b as int, end);
        }
    }
    let Some(c) = number_and_dot(h, b + 1) else {
        return false;
    };
    proof {
        assert forall|end: int| #[trigger] number_ends(h@, b + 1, end) implies end == c by {
            lemma_one_end(h@, b + 1, c as int, end);
        }
    }
    match number_end(h, c + 1) {
        Some(end) => {
            proof {
                if number_ends(h@, c + 1, h@.len() as int) {
                    lemma_one_end(h@, c + 1, end as int, h@.len() as int);
                }
                if end == h@.len() {
                    assert(quad_at(h@, a as int, b as int, c as int));
                }
            }
            end == h.len()
        },
        None => false,
    }
}

/// Whether a host is an IPv6 literal in brackets.
fn is_ipv6_literal(h: &[u8]) -> (r: bool)
    ensures
        r == ipv6_literal_ok(h@),
{
    if h.len() < 4 || h.len() > 47 || h[0] != b'[' || h[h.len() - 1] != b']' {
        return false;
    }
    let mut at: usize = 1;
    while at < h.len() - 1
        invariant
            4 <= h@.len(),
            1 <= at <= h@.len() - 1,
            forall|k: int| 1 <= k < at ==> is_ipv6_char(#[trigger] h@[k]),
        decreases h@.len() - at,
    {
        if !ipv6_char(h[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether a host is this machine. `quad` says whether it is a dotted quad.
fn on_machine(h: &[u8], quad: bool) -> (r: bool)
    requires
        quad == spec_quad(h@),
    ensures
        r == spec_on_machine(h@),
{
    // `[::1]` and `localhost`.
    let v6: [u8; 5] = [0x5b, 0x3a, 0x3a, 0x31, 0x5d];
    let name: [u8; 9] = [0x6c, 0x6f, 0x63, 0x61, 0x6c, 0x68, 0x6f, 0x73, 0x74];
    proof {
        lemma_aa9_hosts_by_their_bytes(h@);
    }
    (quad && h[0] == b'1' && h[1] == b'2' && h[2] == b'7' && h[3] == b'.') || bytes_eq(
        h,
        v6.as_slice(),
    ) || is_same_host(h, name.as_slice())
}

/// AA-3, in values. A Matrix error with the status 400, 401, 403, 404, 429 or
/// 499 refuses the login. One with 408 or 500, a gateway's 502 or 503, an
/// error with a status that is none (200, 399, 600) and no answer do not.
pub proof fn lemma_aa3_answers_in_values()
    ensures
        spec_left_behind(Reached::Sent, Some(400u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(401u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(403u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(404u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(429u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(499u16), false) is Nothing,
        spec_left_behind(Reached::Sent, Some(408u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(500u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(502u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(503u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(200u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(399u16), false) is Unknown,
        spec_left_behind(Reached::Sent, Some(600u16), false) is Unknown,
        spec_left_behind(Reached::Sent, None, false) is Unknown,
{
}

/// AA-4. The three answers about a stage agree. An add may be dropped exactly
/// when no device could be left of it on the server, however the rest goes, and
/// then no sign-out is due. A device that is left is one that was to be signed
/// out, and one that was to be signed out is left exactly when that was not
/// confirmed. Whatever is undone on this side, the stores go with it. An add
/// that may not be dropped keeps its stores exactly when the account is kept,
/// and then nothing is undone, whatever was answered.
pub proof fn lemma_aa4_the_answers_about_a_stage_agree(
    reached: Reached,
    answer: Option<u16>,
    signed_out: bool,
)
    ensures
        spec_may_drop(reached) <==> spec_left_behind(reached, None, false) == Left::Nothing,
        spec_may_drop(reached) ==> !spec_undo(reached).sign_out && spec_left_behind(
            reached,
            answer,
            signed_out,
        ) == Left::Nothing,
        spec_left_behind(reached, answer, signed_out) is Device <==> spec_undo(reached).sign_out
            && !signed_out,
        spec_left_behind(reached, answer, signed_out) is Unknown ==> !spec_undo(reached).sign_out
            && !spec_may_drop(reached),
        spec_undo(reached).remove_entry ==> spec_undo(reached).sign_out,
        spec_undo(reached).sign_out ==> spec_undo(reached).delete_stores,
        spec_left_behind(reached, answer, signed_out) is Kept <==> !spec_may_drop(reached)
            && !spec_undo(reached).delete_stores,
        spec_left_behind(reached, answer, signed_out) is Kept ==> spec_undo(reached) == (Undo {
            sign_out: false,
            remove_entry: false,
            delete_stores: false,
        }),
{
}

/// AA-5, in values. `@Ann:x.org` and `@ann:X.ORG` are one user. Another
/// server, a shorter ID, a localpart alone and no ID at all are not that user.
/// Nor are bytes that differ as the two cases of a letter do and are no ASCII
/// letters: `@` and the grave accent, `[` and `{`, and the second bytes of
/// `É` and `é`.
pub proof fn lemma_aa5_user_ids_in_values()
    ensures
        ({
            // `@Ann:x.org`
            let ann = seq![
                0x40u8,
                0x41u8,
                0x6eu8,
                0x6eu8,
                0x3au8,
                0x78u8,
                0x2eu8,
                0x6fu8,
                0x72u8,
                0x67u8,
            ];
            // `@ann:X.ORG`
            &&& spec_same_user(
                ann,
                seq![
                    0x40u8,
                    0x61u8,
                    0x6eu8,
                    0x6eu8,
                    0x3au8,
                    0x58u8,
                    0x2eu8,
                    0x4fu8,
                    0x52u8,
                    0x47u8,
                ],
            )
            // `@Ann:y.org`
            &&& !spec_same_user(
                ann,
                seq![
                    0x40u8,
                    0x41u8,
                    0x6eu8,
                    0x6eu8,
                    0x3au8,
                    0x79u8,
                    0x2eu8,
                    0x6fu8,
                    0x72u8,
                    0x67u8,
                ],
            )
            // `@Ann:x.or`, `Ann` and nothing
            &&& !spec_same_user(
                ann,
                seq![0x40u8, 0x41u8, 0x6eu8, 0x6eu8, 0x3au8, 0x78u8, 0x2eu8, 0x6fu8, 0x72u8],
            )
            &&& !spec_same_user(ann, seq![0x41u8, 0x6eu8, 0x6eu8])
            &&& !spec_same_user(ann, Seq::<u8>::empty())
        }),
        !spec_same_user(seq![0x40u8], seq![0x60u8]),
        !spec_same_user(seq![0x5bu8], seq![0x7bu8]),
        !spec_same_user(seq![0xc3u8, 0x89u8], seq![0xc3u8, 0xa9u8]),
{
    let ann = seq![0x40u8, 0x41u8, 0x6eu8, 0x6eu8, 0x3au8, 0x78u8, 0x2eu8, 0x6fu8, 0x72u8, 0x67u8];
    let upper = seq![
        0x40u8,
        0x61u8,
        0x6eu8,
        0x6eu8,
        0x3au8,
        0x58u8,
        0x2eu8,
        0x4fu8,
        0x52u8,
        0x47u8,
    ];
    let other = seq![
        0x40u8,
        0x41u8,
        0x6eu8,
        0x6eu8,
        0x3au8,
        0x79u8,
        0x2eu8,
        0x6fu8,
        0x72u8,
        0x67u8,
    ];
    lemma_same_user_by_bytes(ann, upper);
    lemma_same_user_by_bytes(ann, other);
    lemma_same_user_by_bytes(
        ann,
        seq![0x40u8, 0x41u8, 0x6eu8, 0x6eu8, 0x3au8, 0x78u8, 0x2eu8, 0x6fu8, 0x72u8],
    );
    lemma_same_user_by_bytes(ann, seq![0x41u8, 0x6eu8, 0x6eu8]);
    lemma_same_user_by_bytes(ann, Seq::<u8>::empty());
    let at = seq![0x40u8];
    let bracket = seq![0x5bu8];
    let accented = seq![0xc3u8, 0x89u8];
    lemma_same_user_by_bytes(at, seq![0x60u8]);
    assert(fold(at[0]) != 0x60);
    lemma_same_user_by_bytes(bracket, seq![0x7bu8]);
    assert(fold(bracket[0]) != 0x7b);
    lemma_same_user_by_bytes(accented, seq![0xc3u8, 0xa9u8]);
}

/// AA-6, in values: of the accounts `@b`, one that is not known, `@A` and
/// `@a`, the user `@a` is the third, and so is `@A`; `@c` is none of those
/// known, and whether it is the second cannot be told. Without the second it is
/// none. Nobody is held where there are no accounts, and an account that is
/// not known is nobody's. (The IDs are cut to their localparts.)
pub proof fn lemma_aa6_accounts_in_values()
    ensures
        ({
            let at_a = Some(seq![0x40u8, 0x61u8]);
            let at_upper_a = Some(seq![0x40u8, 0x41u8]);
            let at_b = Some(seq![0x40u8, 0x62u8]);
            let held = seq![at_b, None, at_upper_a, at_a];
            let known = seq![at_b, at_upper_a, at_a];
            &&& spec_held_as(seq![0x40u8, 0x61u8], held) == Some(2int)
            &&& spec_held_as(seq![0x40u8, 0x41u8], held) == Some(2int)
            &&& spec_held_as(seq![0x40u8, 0x62u8], held) == Some(0int)
            &&& spec_held_as(seq![0x40u8, 0x63u8], held) is None
            &&& spec_some_unknown(held)
            &&& spec_held_as(seq![0x40u8, 0x61u8], known) == Some(1int)
            &&& spec_held_as(seq![0x40u8, 0x63u8], known) is None
            &&& !spec_some_unknown(known)
        }),
        spec_held_as(seq![0x40u8, 0x61u8], Seq::<Option<Seq<u8>>>::empty()) is None,
        !spec_some_unknown(Seq::<Option<Seq<u8>>>::empty()),
        spec_held_as(seq![0x40u8, 0x61u8], seq![None::<Seq<u8>>]) is None,
        spec_some_unknown(seq![None::<Seq<u8>>]),
{
    reveal_with_fuel(spec_held_from, 5);
    let at_a = Some(seq![0x40u8, 0x61u8]);
    let at_upper_a = Some(seq![0x40u8, 0x41u8]);
    let at_b = Some(seq![0x40u8, 0x62u8]);
    let held = seq![at_b, None, at_upper_a, at_a];
    let known = seq![at_b, at_upper_a, at_a];
    lemma_one_letter_ids(0x61, 0x62);
    lemma_one_letter_ids(0x61, 0x41);
    lemma_one_letter_ids(0x41, 0x62);
    lemma_one_letter_ids(0x41, 0x41);
    lemma_one_letter_ids(0x62, 0x62);
    lemma_one_letter_ids(0x63, 0x62);
    lemma_one_letter_ids(0x63, 0x41);
    lemma_one_letter_ids(0x63, 0x61);
}

/// AA-5 and AA-6. The warning before a login holds for the user it signs in:
/// of a user ID that the login's check accepts for the one typed, [`held_as`]
/// answers the same. Every ID is one user with itself, and which of two is
/// typed and which is given makes no difference.
pub proof fn lemma_aa6_the_warning_is_about_the_user_signed_in(
    typed: Seq<u8>,
    given: Seq<u8>,
    held: Seq<Option<Seq<u8>>>,
)
    ensures
        spec_same_user(typed, typed),
        spec_same_user(typed, given) <==> spec_same_user(given, typed),
        spec_same_user(typed, given) ==> spec_held_as(typed, held) == spec_held_as(given, held),
{
    lemma_np1_comparison_is_an_equivalence(typed, given, typed);
    lemma_np1_comparison_is_an_equivalence(given, typed, given);
    if spec_same_user(typed, given) {
        lemma_held_from_agrees(typed, given, held, 0);
    }
}

/// AA-7, in values, under `direct`: pages of `https`, `HTTPS` and `http` are
/// opened, and `ftp` and `file` addresses and one without a scheme are
/// refused, though a click confirms an `ftp` link. Under `tor` the first is
/// shown and the others are refused all the same. A new identity is advised
/// under `tor` after another account's login through a browser, and not before
/// one; under `direct` that login changes nothing.
pub proof fn lemma_aa7_pages_in_values()
    ensures
        ({
            let lower = scheme_only(seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8]);
            let upper = scheme_only(seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8]);
            let plain = scheme_only(seq![0x68u8, 0x74u8, 0x74u8, 0x70u8]);
            let ftp = scheme_only(seq![0x66u8, 0x74u8, 0x70u8]);
            let file = scheme_only(seq![0x66u8, 0x69u8, 0x6cu8, 0x65u8]);
            let none = scheme_only(Seq::<u8>::empty());
            &&& spec_login_page(NetworkPolicy::Direct, false, false, lower) is Open
            &&& spec_login_page(NetworkPolicy::Direct, false, false, upper) is Open
            &&& spec_login_page(NetworkPolicy::Direct, false, false, plain) is Open
            &&& spec_login_page(NetworkPolicy::Direct, false, false, ftp) is Refuse
            &&& spec_login_page(NetworkPolicy::Direct, false, false, file) is Refuse
            &&& spec_login_page(NetworkPolicy::Direct, false, false, none) is Refuse
            &&& spec_login_page(NetworkPolicy::Direct, false, true, lower) is Open
            &&& spec_login_page(NetworkPolicy::Tor, false, false, lower) == (PageStep::ShowOnly {
                new_identity: false,
            })
            &&& spec_login_page(NetworkPolicy::Tor, false, true, lower) == (PageStep::ShowOnly {
                new_identity: true,
            })
            &&& spec_login_page(NetworkPolicy::Tor, false, false, ftp) is Refuse
        }),
{
    let ftp = seq![0x66u8, 0x74u8, 0x70u8];
    let file = seq![0x66u8, 0x69u8, 0x6cu8, 0x65u8];
    lemma_scheme(seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8]);
    lemma_scheme(seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8]);
    lemma_scheme(seq![0x68u8, 0x74u8, 0x74u8, 0x70u8]);
    lemma_scheme(ftp);
    lemma_scheme(file);
    lemma_scheme(Seq::<u8>::empty());
}

/// AA-8. A login page and a link agree. Take a link to the page: no Matrix
/// link, no UNC path, and the page's scheme. A page that is not refused is
/// opened or asked about exactly when a click on that link is confirmed
/// (LA-5), and shown exactly when the link is copied (LA-2, LA-6). It is asked
/// about exactly when that confirmation warns that the browser bypasses the
/// proxy. And it is opened or asked about exactly when the egress decision
/// lets the system browser be reached during onboarding, on a user's action,
/// whatever the other settings are (inventory row 5).
pub proof fn lemma_aa8_a_page_opens_only_where_a_link_does(
    policy: NetworkPolicy,
    require_tor: bool,
    other_browser_login: bool,
    page: UrlModel,
    third_party_on: bool,
    ipv4_only: bool,
)
    ensures
        ({
            let step = spec_login_page(policy, require_tor, other_browser_login, page);
            let link = LinkModel { scheme: page.scheme, matrix: false, unc_path: false };
            let click = spec_link_action(link, policy, require_tor);
            let browser = Destination::OperatingSystem(OsFetch::Browser);
            let settings = EgressSettings { third_party_on, require_tor, ipv4_only };
            let allowed = spec_allowed(
                policy,
                browser,
                Transport::Tcp,
                Stage::Onboarding,
                true,
                settings,
            );
            let permit = spec_permit(policy, browser, Transport::Tcp, Stage::Onboarding, ipv4_only);
            &&& step is Open ==> click == (LinkAction::Confirm { bypasses_proxy: false })
            &&& step is AskFirst ==> click == (LinkAction::Confirm { bypasses_proxy: true })
            &&& step is ShowOnly ==> click == LinkAction::CopyOnly
            &&& step is Open || step is AskFirst ==> allowed
            &&& step is ShowOnly ==> !allowed
            &&& step is Open ==> !permit.bypasses_proxy
            &&& step is AskFirst ==> permit.bypasses_proxy
        }),
{
    let link = LinkModel { scheme: page.scheme, matrix: false, unc_path: false };
    lemma_la7_the_answer_is_a_function_of_the_link(link, policy, require_tor);
    lemma_la6_confirm_agrees_with_the_route(
        link,
        policy,
        require_tor,
        Stage::Onboarding,
        true,
        third_party_on,
        ipv4_only,
    );
}

/// Whether `h` is an IP literal exactly if `address`, and this machine exactly
/// if `on_machine`, for the lemma in values.
pub open spec fn host_is(h: Seq<u8>, address: bool, on_machine: bool) -> bool {
    spec_address(h) == address && spec_on_machine(h) == on_machine
}

/// AA-9, in values. Which hosts are IP literals, and which are this machine:
/// `127.0.0.1`, `127.255.0.9`, `10.0.0.1`, `128.0.0.1`, `12.7.0.1`, `0.0.0.0`,
/// `127.0.0.01`, `127.0.0.256`, `127.0.1`, `127.0.0.1.`, `[::1]`, `[::]`,
/// `[0:0:0:0:0:0:0:1]`, `localhost`, `LocalHost.`, `example.org`,
/// `127.example.org`, `localhost.example.org` and no host at all, in this
/// order.
pub proof fn lemma_aa9_hosts_in_values()
    ensures
// Dotted quads that are this machine.

        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1'], true, true),
        host_is(seq![b'1', b'2', b'7', b'.', b'2', b'5', b'5', b'.', b'0', b'.', b'9'], true, true),
        // Dotted quads that are not.
        host_is(seq![b'1', b'0', b'.', b'0', b'.', b'0', b'.', b'1'], true, false),
        host_is(seq![b'1', b'2', b'8', b'.', b'0', b'.', b'0', b'.', b'1'], true, false),
        host_is(seq![b'1', b'2', b'.', b'7', b'.', b'0', b'.', b'1'], true, false),
        host_is(seq![b'0', b'.', b'0', b'.', b'0', b'.', b'0'], true, false),
        // No dotted quad: a zero too many, a number too great, one too few, a dot
        // at the end.
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'0', b'1'], false, false),
        host_is(
            seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'2', b'5', b'6'],
            false,
            false,
        ),
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'1'], false, false),
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1', b'.'], false, false),
        // IPv6 literals.
        host_is(seq![b'[', b':', b':', b'1', b']'], true, true),
        host_is(seq![b'[', b':', b':', b']'], true, false),
        host_is(
            seq![
                b'[',
                b'0',
                b':',
                b'0',
                b':',
                b'0',
                b':',
                b'0',
                b':',
                b'0',
                b':',
                b'0',
                b':',
                b'0',
                b':',
                b'1',
                b']',
            ],
            true,
            false,
        ),
        // `localhost`, which is a name.
        host_is(seq![b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't'], false, true),
        host_is(seq![b'L', b'o', b'c', b'a', b'l', b'H', b'o', b's', b't', b'.'], false, true),
        // Names.
        host_is(
            seq![b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g'],
            false,
            false,
        ),
        host_is(
            seq![
                b'1',
                b'2',
                b'7',
                b'.',
                b'e',
                b'x',
                b'a',
                b'm',
                b'p',
                b'l',
                b'e',
                b'.',
                b'o',
                b'r',
                b'g',
            ],
            false,
            false,
        ),
        host_is(
            seq![
                b'l',
                b'o',
                b'c',
                b'a',
                b'l',
                b'h',
                b'o',
                b's',
                b't',
                b'.',
                b'e',
                b'x',
                b'a',
                b'm',
                b'p',
                b'l',
                b'e',
                b'.',
                b'o',
                b'r',
                b'g',
            ],
            false,
            false,
        ),
        host_is(Seq::<u8>::empty(), false, false),
{
    lemma_quad_from_its_bytes(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1'], 3, 5, 7);
    lemma_quad_from_its_bytes(
        seq![b'1', b'2', b'7', b'.', b'2', b'5', b'5', b'.', b'0', b'.', b'9'],
        3,
        7,
        9,
    );
    lemma_quad_from_its_bytes(seq![b'1', b'0', b'.', b'0', b'.', b'0', b'.', b'1'], 2, 4, 6);
    lemma_quad_from_its_bytes(seq![b'1', b'2', b'8', b'.', b'0', b'.', b'0', b'.', b'1'], 3, 5, 7);
    lemma_quad_from_its_bytes(seq![b'1', b'2', b'.', b'7', b'.', b'0', b'.', b'1'], 2, 4, 6);
    lemma_quad_from_its_bytes(seq![b'0', b'.', b'0', b'.', b'0', b'.', b'0'], 1, 3, 5);
    let zero = seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'0', b'1'];
    let great = seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'2', b'5', b'6'];
    let few = seq![b'1', b'2', b'7', b'.', b'0', b'.', b'1'];
    let dot = seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1', b'.'];
    // 256 is greater than 255.
    lemma_number_value(great, 8, 11);
    lemma_other_name(zero);
    lemma_other_name(great);
    lemma_other_name(few);
    lemma_other_name(dot);
    // IPv6 literals.
    let v6_here = seq![b'[', b':', b':', b'1', b']'];
    let v6_any = seq![b'[', b':', b':', b']'];
    let v6_long = seq![
        b'[',
        b'0',
        b':',
        b'0',
        b':',
        b'0',
        b':',
        b'0',
        b':',
        b'0',
        b':',
        b'0',
        b':',
        b'0',
        b':',
        b'1',
        b']',
    ];
    lemma_aa9_hosts_by_their_bytes(v6_here);
    lemma_aa9_hosts_by_their_bytes(v6_any);
    lemma_aa9_hosts_by_their_bytes(v6_long);
    // `localhost`.
    let local = seq![b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't'];
    let mixed = seq![b'L', b'o', b'c', b'a', b'l', b'H', b'o', b's', b't'];
    lemma_like_localhost(local);
    lemma_np1_trailing_dots_are_ignored(local);
    lemma_np1_comparison_is_ascii_case_insensitive(local, localhost());
    lemma_np1_trailing_dots_are_ignored(mixed);
    assert(mixed.push(b'.') =~= seq![b'L', b'o', b'c', b'a', b'l', b'H', b'o', b's', b't', b'.']);
    lemma_like_localhost(mixed.push(b'.'));
    lemma_np1_comparison_is_ascii_case_insensitive(mixed, localhost());
    // Names.
    let name = seq![b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g'];
    let digits_first = seq![
        b'1',
        b'2',
        b'7',
        b'.',
        b'e',
        b'x',
        b'a',
        b'm',
        b'p',
        b'l',
        b'e',
        b'.',
        b'o',
        b'r',
        b'g',
    ];
    let below = seq![
        b'l',
        b'o',
        b'c',
        b'a',
        b'l',
        b'h',
        b'o',
        b's',
        b't',
        b'.',
        b'e',
        b'x',
        b'a',
        b'm',
        b'p',
        b'l',
        b'e',
        b'.',
        b'o',
        b'r',
        b'g',
    ];
    lemma_other_name(name);
    lemma_other_name(digits_first);
    lemma_other_name(below);
    lemma_other_name(Seq::<u8>::empty());
}

/// AA-9. The kinds of host by their bytes, for every host. A dotted quad has 7
/// to 15 bytes, each a digit or a dot, with a digit first and last; it is a
/// loopback address exactly when it begins with `127.`. An IPv6 literal is in
/// brackets. So a host that begins with neither a digit nor a bracket is a
/// name, and so is one that begins with a digit and holds a byte that is
/// neither a digit nor a dot. And of the names only `localhost` is this
/// machine.
pub proof fn lemma_aa9_hosts_by_their_bytes(h: Seq<u8>)
    ensures
        spec_quad(h) ==> {
            &&& 7 <= h.len() <= 15
            &&& h[0] != 0x2eu8 && h.last() != 0x2eu8
            &&& forall|i: int|
                #![trigger h[i]]
                0 <= i < h.len() ==> 0x30 <= h[i] <= 0x39 || h[i] == 0x2eu8
        },
        spec_loopback_quad(h) <==> spec_quad(h) && h[0] == 0x31u8 && h[1] == 0x32u8 && h[2]
            == 0x37u8 && h[3] == 0x2eu8,
        spec_address(h) ==> (0x30 <= h[0] <= 0x39 && 0x30 <= h.last() <= 0x39) || (h[0] == 0x5bu8
            && h.last() == 0x5du8),
        spec_on_machine(h) && !spec_address(h) <==> same_host(h, localhost()),
{
    assert forall|a: int, b: int, c: int| #[trigger] quad_at(h, a, b, c) implies {
        &&& 7 <= h.len() <= 15
        &&& is_digit(h[0]) && is_digit(h.last())
        &&& forall|i: int| 0 <= i < h.len() ==> is_digit(#[trigger] h[i]) || h[i] == 0x2eu8
        &&& decimal_value(h.subrange(0, a)) == 127 <==> h[0] == 0x31u8 && h[1] == 0x32u8 && h[2]
            == 0x37u8 && h[3] == 0x2eu8
    } by {
        lemma_quad_bytes(h, a, b, c);
        lemma_number_value(h, 0, a);
    }
    lemma_like_localhost(h);
}

/// AA-9, in values. A `tor-external` account's `socks5h` endpoint: a name is
/// warned about twice, an address on the network once, one on the machine not
/// at all, and `localhost` only for the resolver. On Tails and Whonix the
/// address that was filled in is warned about only for its name, and one the
/// user changed as anywhere; on another system nothing is exempt. A `proxy`
/// account's `HTTPS` proxy is warned about for its name alone, and its `http`
/// one for the hop too, whatever was filled in.
pub proof fn lemma_aa9_hops_in_values()
    ensures
        ({
            let socks5h = seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8, 0x68u8];
            let https_upper = seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8];
            let http_lower = seq![0x68u8, 0x74u8, 0x74u8, 0x70u8];
            // `tor.lan`, `10.0.0.1`, `127.0.0.1` and `localhost`
            let name = seq![0x74u8, 0x6fu8, 0x72u8, 0x2eu8, 0x6cu8, 0x61u8, 0x6eu8];
            let address = seq![0x31u8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x31u8];
            let here = seq![0x31u8, 0x32u8, 0x37u8, 0x2eu8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x31u8];
            let host_here = seq![
                0x6cu8,
                0x6fu8,
                0x63u8,
                0x61u8,
                0x6cu8,
                0x68u8,
                0x6fu8,
                0x73u8,
                0x74u8,
            ];
            let tor = NetworkPolicy::TorExternal;
            let proxy = NetworkPolicy::Proxy;
            let plain = Environment::Plain;
            let tails = Environment::Tails;
            let whonix = Environment::Whonix;
            let none = HopWarnings { resolves_name: false, clear_hop: false };
            let resolver = HopWarnings { resolves_name: true, clear_hop: false };
            let hop = HopWarnings { resolves_name: false, clear_hop: true };
            let both = HopWarnings { resolves_name: true, clear_hop: true };
            &&& spec_hop_warnings(tor, no_port(socks5h, name), plain, false) == both
            &&& spec_hop_warnings(tor, no_port(socks5h, address), plain, false) == hop
            &&& spec_hop_warnings(tor, no_port(socks5h, here), plain, false) == none
            &&& spec_hop_warnings(tor, no_port(socks5h, host_here), plain, false) == resolver
            &&& spec_hop_warnings(tor, no_port(socks5h, address), tails, true) == none
            &&& spec_hop_warnings(tor, no_port(socks5h, address), whonix, true) == none
            &&& spec_hop_warnings(tor, no_port(socks5h, name), whonix, true) == resolver
            &&& spec_hop_warnings(tor, no_port(socks5h, address), tails, false) == hop
            &&& spec_hop_warnings(tor, no_port(socks5h, address), plain, true) == hop
            &&& spec_hop_warnings(proxy, no_port(https_upper, name), plain, false) == resolver
            &&& spec_hop_warnings(proxy, no_port(http_lower, name), plain, false) == both
            &&& spec_hop_warnings(proxy, no_port(http_lower, host_here), plain, false) == resolver
            &&& spec_hop_warnings(proxy, no_port(socks5h, address), tails, true) == hop
        }),
{
    let socks5h = seq![0x73u8, 0x6fu8, 0x63u8, 0x6bu8, 0x73u8, 0x35u8, 0x68u8];
    let https_upper = seq![0x48u8, 0x54u8, 0x54u8, 0x50u8, 0x53u8];
    let http_lower = seq![0x68u8, 0x74u8, 0x74u8, 0x70u8];
    let name = seq![0x74u8, 0x6fu8, 0x72u8, 0x2eu8, 0x6cu8, 0x61u8, 0x6eu8];
    lemma_scheme(socks5h);
    lemma_scheme(https_upper);
    lemma_scheme(http_lower);
    lemma_quad_from_its_bytes(
        seq![0x31u8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x31u8],
        2,
        4,
        6,
    );
    lemma_quad_from_its_bytes(
        seq![0x31u8, 0x32u8, 0x37u8, 0x2eu8, 0x30u8, 0x2eu8, 0x30u8, 0x2eu8, 0x31u8],
        3,
        5,
        7,
    );
    lemma_other_name(name);
    lemma_aa9_hosts_in_values();
}

/// AA-11. OAuth comes only of the user's agreement. Without it no server leads
/// to OAuth, whatever it offers. The agreement turns the question into OAuth and
/// changes no other answer. And offering OAuth beside single sign-on changes
/// nothing, agreed to or not.
pub proof fn lemma_aa11_oauth_only_by_agreement(sso: bool, oauth: bool, agreed: bool)
    ensures
        !(spec_browser_method(sso, oauth, false) is OAuth),
        spec_browser_method(sso, oauth, false) is AskOAuth <==> spec_browser_method(
            sso,
            oauth,
            true,
        ) is OAuth,
        !(spec_browser_method(sso, oauth, false) is AskOAuth) ==> spec_browser_method(
            sso,
            oauth,
            true,
        ) == spec_browser_method(sso, oauth, false),
        spec_browser_method(true, oauth, agreed) == spec_browser_method(true, false, false),
{
}

/// The digits of a dotted quad's number, read in the host.
proof fn lemma_digits_of(h: Seq<u8>, start: int, end: int)
    requires
        0 <= start < end <= h.len(),
        number_at(h, start, end),
    ensures
        end <= start + 3,
        forall|k: int| start <= k < end ==> is_digit(#[trigger] h[k]),
{
    assert forall|k: int| start <= k < end implies is_digit(#[trigger] h[k]) by {
        assert(h.subrange(start, end)[k - start] == h[k]);
    }
}

/// The digits that begin at a place end in one place only.
proof fn lemma_one_end(h: Seq<u8>, start: int, one: int, other: int)
    requires
        0 <= start,
        number_ends(h, start, one),
        number_ends(h, start, other),
    ensures
        one == other,
{
    lemma_digits_of(h, start, one);
    lemma_digits_of(h, start, other);
}

/// The number that one to three digits write.
spec fn number_value(h: Seq<u8>, start: int, end: int) -> int {
    if end == start + 1 {
        h[start] - 48
    } else if end == start + 2 {
        (h[start] - 48) * 10 + (h[start + 1] - 48)
    } else {
        (h[start] - 48) * 100 + (h[start + 1] - 48) * 10 + (h[start + 2] - 48)
    }
}

/// [`number_value`] is what `decimal_value` says of the digits.
proof fn lemma_number_value(h: Seq<u8>, start: int, end: int)
    requires
        0 <= start < end <= h.len(),
        end <= start + 3,
    ensures
        decimal_value(h.subrange(start, end)) == number_value(h, start, end),
{
    reveal_with_fuel(decimal_value, 4);
}

/// The dots of a dotted quad are its bytes at `a`, `b` and `c`, and every other
/// byte is a digit.
proof fn lemma_quad_bytes(h: Seq<u8>, a: int, b: int, c: int)
    requires
        quad_at(h, a, b, c),
    ensures
        0 < a <= 3,
        a + 1 < b <= a + 4,
        b + 1 < c <= b + 4,
        c + 1 < h.len() <= c + 4,
        h[a] == 0x2eu8 && h[b] == 0x2eu8 && h[c] == 0x2eu8,
        forall|k: int| 0 <= k < h.len() && k != a && k != b && k != c ==> is_digit(#[trigger] h[k]),
{
    lemma_digits_of(h, 0, a);
    lemma_digits_of(h, a + 1, b);
    lemma_digits_of(h, b + 1, c);
    lemma_digits_of(h, c + 1, h.len() as int);
}

/// A dotted quad, from its bytes.
proof fn lemma_quad_from_its_bytes(h: Seq<u8>, a: int, b: int, c: int)
    requires
        0 < a <= 3,
        a + 1 < b <= a + 4,
        b + 1 < c <= b + 4,
        c + 1 < h.len() <= c + 4,
        h[a] == 0x2eu8 && h[b] == 0x2eu8 && h[c] == 0x2eu8,
        forall|k: int| 0 <= k < h.len() && k != a && k != b && k != c ==> is_digit(#[trigger] h[k]),
        number_value(h, 0, a) <= 255 && (a == 1 || h[0] != 0x30u8),
        number_value(h, a + 1, b) <= 255 && (b == a + 2 || h[a + 1] != 0x30u8),
        number_value(h, b + 1, c) <= 255 && (c == b + 2 || h[b + 1] != 0x30u8),
        number_value(h, c + 1, h.len() as int) <= 255 && (h.len() == c + 2 || h[c + 1] != 0x30u8),
    ensures
        spec_quad(h),
        host_is(h, true, h[0] == 0x31u8 && h[1] == 0x32u8 && h[2] == 0x37u8 && h[3] == 0x2eu8),
{
    lemma_number_value(h, 0, a);
    lemma_number_value(h, a + 1, b);
    lemma_number_value(h, b + 1, c);
    lemma_number_value(h, c + 1, h.len() as int);
    assert(quad_at(h, a, b, c));
    lemma_like_localhost(h);
}

/// A host that is this machine by the name `localhost` begins with an `l`.
proof fn lemma_like_localhost(h: Seq<u8>)
    ensures
        same_host(h, localhost()) <==> same_folded(dotless(h), localhost()),
        same_host(h, localhost()) ==> h.len() >= 9 && (h[0] == 0x6cu8 || h[0] == 0x4cu8),
{
    lemma_np1_same_host_is_an_equivalence(h, localhost(), h);
    lemma_np1_trailing_dots_are_ignored(h);
    lemma_np1_trailing_dots_are_ignored(localhost());
    lemma_np1_comparison_is_ascii_case_insensitive(dotless(h), localhost());
    if same_host(h, localhost()) {
        assert(fold(dotless(h)[0]) == fold(localhost()[0]));
    }
}

/// A host that is neither a dotted quad nor in brackets, and has another length
/// than `localhost`, is a name of another machine.
proof fn lemma_other_name(h: Seq<u8>)
    requires
        !spec_quad(h),
        h.len() == 0 || h[0] != 0x5bu8 && (h[0] != 0x6cu8 && h[0] != 0x4cu8 || h.last() != 0x2eu8
            && h.len() != 9),
    ensures
        host_is(h, false, false),
{
    lemma_like_localhost(h);
    lemma_np1_trailing_dots_are_ignored(h);
    lemma_np1_comparison_is_ascii_case_insensitive(dotless(h), localhost());
}

/// AA-5. One user, with the letters' cases written out.
proof fn lemma_same_user_by_bytes(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_same_user(a, b) <==> a.len() == b.len() && forall|i: int|
            0 <= i < a.len() ==> fold(#[trigger] a[i]) == fold(b[i]),
        forall|byte: u8| #[trigger]
            fold(byte) == if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            },
{
    lemma_np1_comparison_is_ascii_case_insensitive(a, b);
}

/// The first account that is a user is the same for two spellings of the user.
proof fn lemma_held_from_agrees(
    typed: Seq<u8>,
    given: Seq<u8>,
    held: Seq<Option<Seq<u8>>>,
    from: int,
)
    requires
        spec_same_user(typed, given),
    ensures
        spec_held_from(typed, held, from) == spec_held_from(given, held, from),
    decreases held.len() - from,
{
    if 0 <= from < held.len() {
        if held[from] is Some {
            lemma_np1_comparison_is_an_equivalence(typed, given, held[from]->0);
            lemma_np1_comparison_is_an_equivalence(given, typed, held[from]->0);
        }
        lemma_held_from_agrees(typed, given, held, from + 1);
    }
}

/// Two one-letter user IDs are one user exactly when their letters are.
proof fn lemma_one_letter_ids(x: u8, y: u8)
    ensures
        spec_same_user(seq![0x40u8, x], seq![0x40u8, y]) <==> fold(x) == fold(y),
        fold(x) == if 0x41 <= x <= 0x5a {
            (x + 0x20) as u8
        } else {
            x
        },
        fold(y) == if 0x41 <= y <= 0x5a {
            (y + 0x20) as u8
        } else {
            y
        },
{
    let a = seq![0x40u8, x];
    let b = seq![0x40u8, y];
    lemma_same_user_by_bytes(a, b);
}

/// Which schemes of the lemmas in values are `https`, and which `http`.
proof fn lemma_scheme(scheme: Seq<u8>)
    ensures
        https() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8, 0x73u8],
        http() == seq![0x68u8, 0x74u8, 0x74u8, 0x70u8],
        same_folded(scheme, https()) <==> scheme.len() == 5 && forall|i: int|
            0 <= i < 5 ==> fold(#[trigger] scheme[i]) == fold(https()[i]),
        same_folded(scheme, http()) <==> scheme.len() == 4 && forall|i: int|
            0 <= i < 4 ==> fold(#[trigger] scheme[i]) == fold(http()[i]),
        forall|byte: u8| #[trigger]
            fold(byte) == if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            },
{
    lemma_np1_words_are_their_ascii_bytes();
    lemma_np1_comparison_is_ascii_case_insensitive(scheme, https());
    lemma_np1_comparison_is_ascii_case_insensitive(scheme, http());
}

} // verus!
