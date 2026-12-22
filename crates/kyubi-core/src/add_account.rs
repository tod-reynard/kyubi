// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding an account: what a stopped or failed add undoes and leaves behind,
//! which accounts are the user who logs in, what kyubi does with the page of a
//! login through the browser, and what the form warns of about a proxy.
//!
//! Component 98 of [verification.md](../../../docs/verification.md),
//! properties AA-1 to AA-10 (D310;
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
//! it (D96). A login through the browser asks [`login_page`], and the field
//! for a proxy's address [`hop_warnings`].
//!
//! User IDs, server names and proxy hosts pass through here and are never in
//! a `Debug` output: no type of this module holds one.
use crate::egress::NetworkPolicy;
#[cfg(verus_only)]
use crate::egress::{
    Destination, EgressSettings, LinkAction, LinkModel, OsFetch, Stage, Transport, spec_allowed,
    spec_link_action, spec_permit,
};
#[cfg(verus_only)]
use crate::ids::{decimal_value, ipv4_split, ipv6_literal_ok};
use crate::network::{Environment, UrlParts};
#[cfg(verus_only)]
use crate::network::{UrlModel, http, https, same_folded, same_host};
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
pub closed spec fn spec_held_from(
    typed: Seq<u8>,
    held: Seq<Option<Seq<u8>>>,
    from: int,
) -> Option<int>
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
/// `network.require_tor` allows none. Where the user takes the address to Tor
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
    // A stub (D71): the verus-prover writes the body. No add may be dropped,
    // which AA-1 refuses before the login is sent.
    let _ = reached;
    false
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
    // A stub (D71): the verus-prover writes the body. Nothing is undone, which
    // AA-2 refuses once anything is made.
    let _ = reached;
    Undo { sign_out: false, remove_entry: false, delete_stores: false }
}

/// Says what is left of an add that stopped or failed, once [`undo`]'s steps
/// are over. `answer` is the HTTP status of the answer to the login when that
/// answer carried a Matrix error (`errcode`), and `None` when there was no
/// answer or any other. `signed_out` says whether the server confirmed the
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
    // A stub (D71): the verus-prover writes the body. Nothing is ever left,
    // which AA-3 refuses of a login with no answer.
    let _ = (reached, answer, signed_out);
    Left::Nothing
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
    // A stub (D71): the verus-prover writes the body. No two are one user,
    // which AA-5 refuses of an ID and itself.
    let _ = (typed, given);
    false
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
    // A stub (D71): the verus-prover writes the body. It can never tell, which
    // AA-6 refuses where an account is held, and where all are known.
    let _ = (typed, held);
    HeldAs::CannotTell
}

/// Says what kyubi does with the address of the page a login through the
/// browser leads to, for an add under `policy` while the resolved
/// `network.require_tor` is `require_tor`. `other_browser_login` says whether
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
    // A stub (D71): the verus-prover writes the body. Every page is refused,
    // which AA-7 refuses of a web page.
    let _ = (policy, require_tor, other_browser_login, page);
    PageStep::Refuse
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
    // A stub (D71): the verus-prover writes the body. It warns of nothing,
    // which AA-9 refuses of a name.
    let _ = (policy, proxy, env, unchanged);
    HopWarnings { resolves_name: false, clear_hop: false }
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
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'2', b'5', b'6'], false, false),
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'1'], false, false),
        host_is(seq![b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1', b'.'], false, false),
        // IPv6 literals.
        host_is(seq![b'[', b':', b':', b'1', b']'], true, true),
        host_is(seq![b'[', b':', b':', b']'], true, false),
        host_is(seq![b'[', b'0', b':', b'0', b':', b'0', b':', b'0', b':', b'0', b':', b'0', b':', b'0', b':', b'1', b']'], true, false),
        // `localhost`, which is a name.
        host_is(seq![b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't'], false, true),
        host_is(seq![b'L', b'o', b'c', b'a', b'l', b'H', b'o', b's', b't', b'.'], false, true),
        // Names.
        host_is(seq![b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g'], false, false),
        host_is(seq![b'1', b'2', b'7', b'.', b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g'], false, false),
        host_is(seq![b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't', b'.', b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g'], false, false),
        host_is(Seq::<u8>::empty(), false, false),
{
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
            let here = seq![
                0x31u8,
                0x32u8,
                0x37u8,
                0x2eu8,
                0x30u8,
                0x2eu8,
                0x30u8,
                0x2eu8,
                0x31u8,
            ];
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
}

} // verus!
