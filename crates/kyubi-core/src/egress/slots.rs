// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The isolated slot of a destination: which Tor slot a request to a third
//! party takes (D16).
//!
//! Component 13 of [verification.md](../../../../docs/verification.md),
//! "Isolated slots", property EG-21. Under `tor` and `tor-external` a third
//! party never rides the account's slot (EG-4): it gets an isolated slot,
//! one for each pair of an account and a destination host, with credentials
//! and a reqwest client of its own
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#isolation-between-accounts-over-tor)).
//! The shell draws a new slot's ID and credentials, because randomness is
//! I/O, and registers it with the helper as `per_destination`.
//!
//! When the shell asks. `kyubi-net` keeps one list of the isolated slots it
//! has opened or is opening, each with its ID and the account and the host
//! it was opened for. Before every request under a permit whose route is
//! `Tor(PerDestination)` it asks [`isolated_slot`] with the list as it
//! stands, and acts on the answer in the same synchronous step, before any
//! await. On `Open` it draws the slot's ID and credentials and adds the
//! entry at once, so that the next question finds it, also when it comes
//! before the helper has registered the slot. On `Reuse` it takes the slot
//! with that ID. A request on a slot whose registration is still under way
//! waits for it, and fails when it fails or when the list holds no slot of
//! that ID any more; it never goes out on another slot. An entry leaves the
//! list when its registration failed and when the view that needed the slot
//! closes, and only then.
//!
//! Hosts are compared as the redirect rule compares them (EG-17): as UTF-8
//! bytes, ASCII case-insensitively and without their trailing dots.
use super::{EgressPermit, Route, Slot};
use crate::key_pool::AcctId;
#[cfg(verus_only)]
use crate::network::{dotless, lemma_np1_same_host_is_an_equivalence, same_host};
use crate::network::{dotless_len, is_same_host};
use vstd::prelude::*;

verus! {

/// EG-21. Whether a route is the isolated one: Tor, on a slot of the
/// destination's own.
pub closed spec fn spec_isolated_route(route: Route) -> bool {
    route == Route::Tor(Slot::PerDestination)
}

/// EG-21. Whether a held slot is the slot of an account and a host: it was
/// opened for that account and for the same host.
pub closed spec fn spec_slot_serves(slot: HeldSlot<'_>, acct: AcctId, host: Seq<u8>) -> bool {
    slot.acct == acct && same_host(slot.host@, host)
}

/// EG-21. The place of the first of the first `count` held slots that
/// serves an account and a host, or none.
pub closed spec fn spec_first_serving(
    held: Seq<HeldSlot<'_>>,
    acct: AcctId,
    host: Seq<u8>,
    count: nat,
) -> Option<int>
    decreases count,
{
    if count == 0 || count > held.len() {
        None
    } else {
        match spec_first_serving(held, acct, host, (count - 1) as nat) {
            Some(place) => Some(place),
            None => if spec_slot_serves(held[count - 1], acct, host) {
                Some(count - 1)
            } else {
                None
            },
        }
    }
}

/// One isolated slot `kyubi-net` has opened or is opening: its ID, and the
/// account and the destination host it was opened for. The slot's
/// credentials stay in the shell.
#[derive(Clone, Copy)]
pub struct HeldSlot<'a> {
    /// The slot's ID, the random number it is registered with the helper
    /// under.
    pub id: u64,
    /// The account whose request opened the slot.
    pub acct: AcctId,
    /// The destination host, as the URL library gave it, in UTF-8.
    pub host: &'a [u8],
}

/// Which isolated slot a request takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SlotChoice {
    /// The permit's route is not the isolated one, so the request takes no
    /// isolated slot: its route is the permit's.
    NotIsolated,
    /// The destination has no host, so there is nothing to isolate by and
    /// the request is not made.
    NoHost,
    /// A held slot was opened for this account and this host: the request
    /// takes the slot with this ID.
    Reuse(u64),
    /// No held slot serves this account and this host: a new one is to be
    /// opened for the pair, with an ID and credentials of its own.
    Open,
}

/// Whether a held slot serves an account and a host.
fn slot_serves(slot: HeldSlot<'_>, acct: AcctId, host: &[u8]) -> (r: bool)
    ensures
        r == spec_slot_serves(slot, acct, host@),
{
    slot.acct.same(acct) && is_same_host(slot.host, host)
}

/// Decides which isolated slot a request to a destination host takes, for
/// the account that makes it. `permit` is the permit the request was given,
/// `held` the isolated slots `kyubi-net` has opened or is opening, and
/// `host` the destination's host in UTF-8, as the URL library gave it.
///
/// EG-21: under a permit whose route is not `Tor(PerDestination)` the answer
/// is `NotIsolated`, so no isolated slot is used or opened but for a third
/// party over Tor (EG-4). A host that is empty once its trailing dots are
/// gone gets `NoHost`. Otherwise the answer is `Reuse` with the ID of the
/// first held slot that was opened for this account and for the same host,
/// compared ASCII case-insensitively and without trailing dots, and `Open`
/// exactly when there is none. So a request never takes a slot opened for
/// another account or for another host, and no second slot is opened for a
/// pair that holds one. EG-10: the function has no precondition and never
/// panics.
pub fn isolated_slot(
    permit: &EgressPermit,
    held: &[HeldSlot<'_>],
    acct: AcctId,
    host: &[u8],
) -> (choice: SlotChoice)
    ensures
        choice is NotIsolated <==> !spec_isolated_route(permit@.route),
        choice is NoHost <==> spec_isolated_route(permit@.route) && dotless(host@).len() == 0,
        choice matches SlotChoice::Reuse(id) ==> ({
            &&& spec_isolated_route(permit@.route)
            &&& dotless(host@).len() > 0
            &&& spec_first_serving(held@, acct, host@, held@.len()) matches Some(place) && 0
                <= place < held@.len() && held@[place].id == id && held@[place].acct == acct
                && same_host(held@[place].host@, host@)
        }),
        choice is Open <==> spec_isolated_route(permit@.route) && dotless(host@).len() > 0
            && spec_first_serving(held@, acct, host@, held@.len()) is None,
{
    let isolated = match permit.facts().route {
        Route::Tor(slot) => matches!(slot, Slot::PerDestination),
        Route::Direct | Route::UserProxy => false,
    };
    if !isolated {
        return SlotChoice::NotIsolated;
    }
    if dotless_len(host) == 0 {
        return SlotChoice::NoHost;
    }
    let count = held.len();
    let mut at: usize = 0;
    while at < count
        invariant
            count == held@.len(),
            at <= count,
            spec_isolated_route(permit@.route),
            dotless(host@).len() > 0,
            spec_first_serving(held@, acct, host@, at as nat) is None,
        decreases count - at,
    {
        if slot_serves(held[at], acct, host) {
            proof {
                lemma_first_serving_stays(held@, acct, host@, (at + 1) as nat, held@.len());
            }
            return SlotChoice::Reuse(held[at].id);
        }
        at += 1;
    }
    SlotChoice::Open
}

/// EG-21. What the first serving slot is: a slot of the list that serves the
/// account and the host, before which none does; and there is none exactly
/// when no slot of the list serves them.
pub proof fn lemma_eg21_the_slot_of_an_account_and_a_host(
    held: Seq<HeldSlot<'_>>,
    acct: AcctId,
    host: Seq<u8>,
)
    ensures
        spec_first_serving(held, acct, host, held.len()) matches Some(place) ==> 0 <= place
            < held.len() && held[place].acct == acct && same_host(held[place].host@, host)
            && forall|j: int| 0 <= j < place ==> !spec_slot_serves(#[trigger] held[j], acct, host),
        spec_first_serving(held, acct, host, held.len()) is None <==> forall|j: int|
            0 <= j < held.len() ==> !spec_slot_serves(#[trigger] held[j], acct, host),
        forall|slot: HeldSlot<'_>| #[trigger]
            spec_slot_serves(slot, acct, host) <==> slot.acct == acct && same_host(
                slot.host@,
                host,
            ),
{
    lemma_first_serving_among(held, acct, host, held.len());
}

/// EG-21. A slot serves one account and one host. Two requests that are
/// answered with the same held slot come from the same account and name the
/// same host, so a slot never carries a second account's traffic or a second
/// destination's; and a host that differs only in the case of its ASCII
/// letters or in trailing dots is the same destination.
pub proof fn lemma_eg21_a_slot_serves_one_account_and_one_host(
    held: Seq<HeldSlot<'_>>,
    acct: AcctId,
    host: Seq<u8>,
    other_acct: AcctId,
    other_host: Seq<u8>,
)
    ensures
        spec_first_serving(held, acct, host, held.len()) is Some && spec_first_serving(
            held,
            acct,
            host,
            held.len(),
        ) == spec_first_serving(held, other_acct, other_host, held.len()) ==> acct == other_acct
            && same_host(host, other_host),
        same_host(host, other_host) ==> spec_first_serving(held, acct, host, held.len())
            == spec_first_serving(held, acct, other_host, held.len()),
{
    lemma_first_serving_among(held, acct, host, held.len());
    lemma_first_serving_among(held, other_acct, other_host, held.len());
    if let Some(place) = spec_first_serving(held, acct, host, held.len()) {
        let found = held[place].host@;
        lemma_np1_same_host_is_an_equivalence(found, host, other_host);
        lemma_np1_same_host_is_an_equivalence(host, found, other_host);
    }
    if same_host(host, other_host) {
        lemma_first_serving_same_host(held, acct, host, other_host, held.len());
    }
}

/// EG-21. Opening a slot when told to keeps one slot for each pair: once the
/// slot opened for an account and a host stands at the end of the list, the
/// same account's next request to that host reuses a slot, and every other
/// request is answered as before unless it is for that pair.
pub proof fn lemma_eg21_an_opened_slot_is_reused(
    held: Seq<HeldSlot<'_>>,
    opened: HeldSlot<'_>,
    acct: AcctId,
    host: Seq<u8>,
)
    ensures
        spec_slot_serves(opened, acct, host) ==> spec_first_serving(
            held.push(opened),
            acct,
            host,
            held.len() + 1,
        ) is Some,
        spec_first_serving(held, acct, host, held.len()) is Some ==> spec_first_serving(
            held.push(opened),
            acct,
            host,
            held.len() + 1,
        ) == spec_first_serving(held, acct, host, held.len()),
        !spec_slot_serves(opened, acct, host) ==> spec_first_serving(
            held.push(opened),
            acct,
            host,
            held.len() + 1,
        ) == spec_first_serving(held, acct, host, held.len()),
{
    lemma_first_serving_of_a_prefix(held, opened, acct, host, held.len());
}

/// Once one of the first `count` held slots serves an account and a host,
/// the first serving slot among any longer prefix is the same one.
proof fn lemma_first_serving_stays(
    held: Seq<HeldSlot<'_>>,
    acct: AcctId,
    host: Seq<u8>,
    count: nat,
    longer: nat,
)
    requires
        count <= longer <= held.len(),
        spec_first_serving(held, acct, host, count) is Some,
    ensures
        spec_first_serving(held, acct, host, longer) == spec_first_serving(held, acct, host, count),
    decreases longer - count,
{
    if longer > count {
        lemma_first_serving_stays(held, acct, host, count, (longer - 1) as nat);
    }
}

/// EG-21's clauses for the first `count` held slots: the first serving slot
/// among them serves, and none before it does; and there is none exactly
/// when none of them serves.
proof fn lemma_first_serving_among(held: Seq<HeldSlot<'_>>, acct: AcctId, host: Seq<u8>, count: nat)
    requires
        count <= held.len(),
    ensures
        spec_first_serving(held, acct, host, count) matches Some(place) ==> 0 <= place < count
            && spec_slot_serves(held[place], acct, host) && forall|j: int|
            0 <= j < place ==> !spec_slot_serves(#[trigger] held[j], acct, host),
        spec_first_serving(held, acct, host, count) is None <==> forall|j: int|
            0 <= j < count ==> !spec_slot_serves(#[trigger] held[j], acct, host),
    decreases count,
{
    if count > 0 {
        lemma_first_serving_among(held, acct, host, (count - 1) as nat);
    }
}

/// Two hosts that are the same host have the same first serving slot.
proof fn lemma_first_serving_same_host(
    held: Seq<HeldSlot<'_>>,
    acct: AcctId,
    host: Seq<u8>,
    other_host: Seq<u8>,
    count: nat,
)
    requires
        same_host(host, other_host),
    ensures
        spec_first_serving(held, acct, host, count) == spec_first_serving(
            held,
            acct,
            other_host,
            count,
        ),
    decreases count,
{
    if count > 0 && count <= held.len() {
        lemma_first_serving_same_host(held, acct, host, other_host, (count - 1) as nat);
        let found = held[count - 1].host@;
        lemma_np1_same_host_is_an_equivalence(host, other_host, found);
        lemma_np1_same_host_is_an_equivalence(found, host, other_host);
        lemma_np1_same_host_is_an_equivalence(found, other_host, host);
    }
}

/// A slot added at the end of the list changes no first serving slot among
/// the slots before it.
proof fn lemma_first_serving_of_a_prefix(
    held: Seq<HeldSlot<'_>>,
    opened: HeldSlot<'_>,
    acct: AcctId,
    host: Seq<u8>,
    count: nat,
)
    requires
        count <= held.len(),
    ensures
        spec_first_serving(held.push(opened), acct, host, count) == spec_first_serving(
            held,
            acct,
            host,
            count,
        ),
    decreases count,
{
    if count > 0 {
        lemma_first_serving_of_a_prefix(held, opened, acct, host, (count - 1) as nat);
    }
}

} // verus!
