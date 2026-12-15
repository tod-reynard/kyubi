// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rows of a batch of timeline changes the announcer hears as failed
//! sends.
//!
//! Component 34 of [verification.md](../../../../docs/verification.md),
//! property AN-10. The shell gives the rows it held of a room's timeline
//! before a batch, and every row the batch carries, in the batch's order,
//! each as its key and where it comes from. [`newly_failed`] answers the
//! rows to step the announcer with as `Heard::SendFailed` (D15): the rows
//! whose send became failed in this batch, each row once. A row that was
//! failed already and is only drawn again is not among them, and neither is
//! a row that arrives failed without having been seen before, which a first
//! load and a timeline built again bring.
//!
//! Nothing here holds a Matrix identifier: a key is the shell's row key.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use super::RowOrigin;
use vstd::prelude::*;

verus! {

/// AN-10. Whether the shell held a row of `key` before the batch.
pub closed spec fn spec_held_row(held: Seq<SendRow>, key: u64) -> bool {
    exists|h: int| 0 <= h < held.len() && (#[trigger] held[h]).key == key
}

/// AN-10. Whether the shell held a row of `key` as a failed send before the
/// batch. Where it lists a key twice, one entry that says failed is enough.
pub closed spec fn spec_held_failed(held: Seq<SendRow>, key: u64) -> bool {
    exists|h: int|
        0 <= h < held.len() && (#[trigger] held[h]).key == key && held[h].origin is Failed
}

/// AN-10. Whether the row of `key` was seen, and not as a failed send, just
/// before the batch's row at place `at`: by the latest row of that key the
/// batch carries before that place, or, when it carries none, by the rows
/// the shell held. A row never seen was not seen unfailed.
pub closed spec fn spec_was_unfailed(
    held: Seq<SendRow>,
    carried: Seq<SendRow>,
    at: int,
    key: u64,
) -> bool
    decreases at,
{
    if at <= 0 || at > carried.len() {
        spec_held_row(held, key) && !spec_held_failed(held, key)
    } else if carried[at - 1].key == key {
        !(carried[at - 1].origin is Failed)
    } else {
        spec_was_unfailed(held, carried, at - 1, key)
    }
}

/// AN-10. Whether the row at place `at` of the batch shows its send become
/// failed: it is a failed send, and its row was seen unfailed just before.
pub closed spec fn spec_fails_at(held: Seq<SendRow>, carried: Seq<SendRow>, at: int) -> bool {
    0 <= at < carried.len() && carried[at].origin is Failed && spec_was_unfailed(
        held,
        carried,
        at,
        carried[at].key,
    )
}

/// AN-10. Whether the row at place `at` of the batch is heard as a failed
/// send: its send becomes failed there, and at no earlier place of the
/// batch did the same row's.
pub closed spec fn spec_newly_failed(held: Seq<SendRow>, carried: Seq<SendRow>, at: int) -> bool {
    spec_fails_at(held, carried, at) && forall|j: int|
        #![trigger carried[j]]
        0 <= j < at && carried[j].key == carried[at].key ==> !spec_fails_at(held, carried, j)
}

/// One timeline row as the failed-send rule reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SendRow {
    /// The row's key, which a row keeps while its send state changes.
    pub key: u64,
    /// Where the row comes from.
    pub origin: RowOrigin,
}

/// Decides which rows of a batch of changes to a room's timeline the
/// announcer hears as failed sends. `held` holds the rows the shell held of
/// that timeline before the batch; `carried` holds every row the batch's
/// diffs carry, in the batch's order. The answer holds the places in
/// `carried` of the rows heard, in order.
///
/// AN-10: a row is heard exactly when it is a failed send, the same row
/// (by its key) was last seen as something else, by an earlier row of the
/// batch or else by the rows held, and no earlier row of the batch was
/// heard for that key. So a send that fails is heard once; a failed row
/// drawn again is not heard; a row that arrives failed and was never seen
/// is not heard; and a failed send that is sent again and fails again is
/// heard again, in a later batch. The function has no precondition and
/// never panics.
pub fn newly_failed(held: &[SendRow], carried: &[SendRow]) -> (heard: Vec<usize>)
    ensures
// The rule, by its specification functions.

        forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> spec_newly_failed(held@, carried@, i as int),
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
        // AN-10 again, in literal terms. Only a failed send is heard.
        forall|a: int|
            0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < carried@.len()
                && carried@[heard@[a] as int].origin is Failed,
        // Once: no two rows heard are the same row.
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> carried@[(#[trigger] heard@[a]) as int].key != carried@[(
            #[trigger] heard@[b]) as int].key,
        // A row heard was seen before as something else than a failed send:
        // among the rows held, or earlier in the batch.
        forall|a: int|
            0 <= a < heard@.len() ==> {
                let at = #[trigger] heard@[a];
                let key = carried@[at as int].key;
                ||| exists|h: int|
                    0 <= h < held@.len() && (#[trigger] held@[h]).key == key && !(
                    held@[h].origin is Failed)
                ||| exists|j: int|
                    0 <= j < at && (#[trigger] carried@[j]).key == key && !(
                    carried@[j].origin is Failed)
            },
        // A send that fails is heard: a row held, and not as failed, is
        // heard at the first place the batch carries it as failed.
        forall|i: usize|
            #![trigger heard@.contains(i)]
            i < carried@.len() && carried@[i as int].origin is Failed && (exists|h: int|
                0 <= h < held@.len() && (#[trigger] held@[h]).key == carried@[i as int].key) && (
            forall|h: int|
                0 <= h < held@.len() && (#[trigger] held@[h]).key == carried@[i as int].key ==> !(
                held@[h].origin is Failed)) && (forall|j: int|
                0 <= j < i && (#[trigger] carried@[j]).key == carried@[i as int].key ==> !(
                carried@[j].origin is Failed)) ==> heard@.contains(i),
        // So is a local echo the batch itself brings and then fails: a row
        // the batch carries before as something else, and at no earlier
        // place as failed, is heard at the first place that carries it as
        // failed.
        forall|i: usize|
            #![trigger heard@.contains(i)]
            i < carried@.len() && carried@[i as int].origin is Failed && (exists|j: int|
                0 <= j < i && (#[trigger] carried@[j]).key == carried@[i as int].key) && (forall|
                j: int,
            |
                0 <= j < i && (#[trigger] carried@[j]).key == carried@[i as int].key ==> !(
                carried@[j].origin is Failed)) ==> heard@.contains(i),
        // A row that was failed already and is only drawn again is not
        // heard, and neither is a row never seen that arrives failed: where
        // the batch carries a row as failed at every place it carries it,
        // and the row was held as failed or not held, none of them is heard.
        forall|a: int|
            0 <= a < heard@.len() ==> !({
                let key = carried@[(#[trigger] heard@[a]) as int].key;
                &&& forall|j: int|
                    0 <= j < carried@.len() && (#[trigger] carried@[j]).key == key
                        ==> carried@[j].origin is Failed
                &&& (exists|h: int|
                    0 <= h < held@.len() && (#[trigger] held@[h]).key == key
                        && held@[h].origin is Failed) || !(exists|h: int|
                    0 <= h < held@.len() && (#[trigger] held@[h]).key == key)
            }),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    let mut heard: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < carried.len()
        invariant
            at <= carried@.len(),
            forall|a: int|
                0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < at && spec_newly_failed(
                    held@,
                    carried@,
                    heard@[a] as int,
                ),
            forall|a: int, b: int|
                0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
            forall|x: int|
                0 <= x < at && #[trigger] spec_newly_failed(held@, carried@, x) ==> heard@.contains(
                    x as usize,
                ),
            forall|j: int|
                0 <= j < at && #[trigger] spec_fails_at(held@, carried@, j) ==> exists|a: int|
                    0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                        == carried@[j].key,
        decreases carried@.len() - at,
    {
        let row = carried[at];
        let fails = is_failed(row.origin) && was_unfailed(held, carried, at, row.key);
        proof {
            assert(fails == spec_fails_at(held@, carried@, at as int));
        }
        if fails && !heard_key(carried, heard.as_slice(), row.key) {
            proof {
                assert forall|j: int|
                    #![trigger carried@[j]]
                    0 <= j < at && carried@[j].key
                        == carried@[at as int].key implies !spec_fails_at(held@, carried@, j) by {
                    if spec_fails_at(held@, carried@, j) {
                        let a = choose|a: int|
                            0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                                == carried@[j].key;
                        assert(heard@[a] < carried@.len());
                    }
                }
                assert(spec_newly_failed(held@, carried@, at as int));
                let next = heard@.push(at);
                assert(next[heard@.len() as int] == at);
                assert forall|x: int|
                    0 <= x < at + 1 && #[trigger] spec_newly_failed(
                        held@,
                        carried@,
                        x,
                    ) implies next.contains(x as usize) by {
                    if x < at {
                        let a = choose|a: int| 0 <= a < heard@.len() && heard@[a] == x as usize;
                        assert(next[a] == x as usize);
                    }
                }
                assert forall|j: int|
                    0 <= j < at + 1 && #[trigger] spec_fails_at(held@, carried@, j) implies exists|
                    a: int,
                |
                    0 <= a < next.len() && carried@[(#[trigger] next[a]) as int].key
                        == carried@[j].key by {
                    if j < at {
                        let a = choose|a: int|
                            0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                                == carried@[j].key;
                        assert(next[a] == heard@[a]);
                    }
                }
            }
            heard.push(at);
        } else {
            proof {
                if fails {
                    let a = choose|a: int|
                        0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                            == row.key;
                    let j = heard@[a] as int;
                    assert(spec_newly_failed(held@, carried@, j));
                    assert(spec_fails_at(held@, carried@, j));
                    assert(carried@[j].key == carried@[at as int].key);
                    assert(!spec_newly_failed(held@, carried@, at as int));
                }
                assert forall|j: int|
                    0 <= j < at + 1 && #[trigger] spec_fails_at(held@, carried@, j) implies exists|
                    a: int,
                |
                    0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                        == carried@[j].key by {
                    if j == at {
                        let a = choose|a: int|
                            0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key
                                == row.key;
                    }
                }
            }
        }
        at += 1;
    }
    proof {
        lemma_heard_exact(held@, carried@, heard@);
        lemma_heard_failed_once(held@, carried@, heard@);
        lemma_heard_was_seen(held@, carried@, heard@);
        lemma_heard_held_fails(held@, carried@, heard@);
        lemma_heard_echo_flat(held@, carried@, heard@);
        lemma_seen_rows(held@, carried@);
    }
    heard
}

/// Whether a row comes from a send that failed.
fn is_failed(origin: RowOrigin) -> (failed: bool)
    ensures
        failed == origin is Failed,
{
    matches!(origin, RowOrigin::Failed)
}

/// Whether the shell held a row of `key`, and none of them as a failed send.
fn held_unfailed(held: &[SendRow], key: u64) -> (unfailed: bool)
    ensures
        unfailed == (spec_held_row(held@, key) && !spec_held_failed(held@, key)),
{
    let mut seen = false;
    let mut i: usize = 0;
    while i < held.len()
        invariant
            i <= held@.len(),
            seen == exists|h: int| 0 <= h < i && (#[trigger] held@[h]).key == key,
            forall|h: int|
                0 <= h < i && (#[trigger] held@[h]).key == key ==> !(held@[h].origin is Failed),
        decreases held@.len() - i,
    {
        let row = held[i];
        if row.key == key {
            if is_failed(row.origin) {
                proof {
                    assert(held@[i as int].key == key && held@[i as int].origin is Failed);
                }
                return false;
            }
            seen = true;
        }
        i += 1;
    }
    seen
}

/// Whether the row of `key` was seen unfailed just before place `at` of the
/// batch.
fn was_unfailed(held: &[SendRow], carried: &[SendRow], at: usize, key: u64) -> (unfailed: bool)
    requires
        at <= carried@.len(),
    ensures
        unfailed == spec_was_unfailed(held@, carried@, at as int, key),
{
    let mut i = at;
    while i > 0
        invariant
            i <= at <= carried@.len(),
            spec_was_unfailed(held@, carried@, at as int, key) == spec_was_unfailed(
                held@,
                carried@,
                i as int,
                key,
            ),
        decreases i,
    {
        let row = carried[i - 1];
        if row.key == key {
            return !is_failed(row.origin);
        }
        i -= 1;
    }
    held_unfailed(held, key)
}

/// Whether a row heard so far has `key`.
fn heard_key(carried: &[SendRow], heard: &[usize], key: u64) -> (found: bool)
    requires
        forall|a: int| 0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < carried@.len(),
    ensures
        found == exists|a: int|
            0 <= a < heard@.len() && carried@[(#[trigger] heard@[a]) as int].key == key,
{
    let mut i: usize = 0;
    while i < heard.len()
        invariant
            i <= heard@.len(),
            forall|a: int| 0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < carried@.len(),
            forall|a: int| 0 <= a < i ==> carried@[(#[trigger] heard@[a]) as int].key != key,
        decreases heard@.len() - i,
    {
        let place = heard[i];
        if carried[place].key == key {
            return true;
        }
        i += 1;
    }
    false
}

/// AN-10. A row seen unfailed just before `at` was seen so by an earlier row
/// of the batch, or else by the rows held.
proof fn lemma_unfailed_seen(held: Seq<SendRow>, carried: Seq<SendRow>, at: int, key: u64)
    requires
        0 <= at <= carried.len(),
        spec_was_unfailed(held, carried, at, key),
    ensures
        (exists|j: int|
            0 <= j < at && (#[trigger] carried[j]).key == key && !(carried[j].origin is Failed))
            || (spec_held_row(held, key) && !spec_held_failed(held, key)),
    decreases at,
{
    if at > 0 {
        if carried[at - 1].key == key {
            assert(carried[at - 1].key == key && !(carried[at - 1].origin is Failed));
        } else {
            lemma_unfailed_seen(held, carried, at - 1, key);
        }
    }
}

/// AN-10. A row is seen unfailed just before `at` when no earlier row of the
/// batch shows it failed, and an earlier row of the batch, or else the rows
/// held, show it.
proof fn lemma_unfailed_when(held: Seq<SendRow>, carried: Seq<SendRow>, at: int, key: u64)
    requires
        0 <= at <= carried.len(),
        forall|j: int|
            0 <= j < at && (#[trigger] carried[j]).key == key ==> !(carried[j].origin is Failed),
        (exists|j: int| 0 <= j < at && (#[trigger] carried[j]).key == key) || (spec_held_row(
            held,
            key,
        ) && !spec_held_failed(held, key)),
    ensures
        spec_was_unfailed(held, carried, at, key),
    decreases at,
{
    if at > 0 && carried[at - 1].key != key {
        if exists|j: int| 0 <= j < at && (#[trigger] carried[j]).key == key {
            let j = choose|j: int| 0 <= j < at && (#[trigger] carried[j]).key == key;
            assert(j < at - 1);
        }
        lemma_unfailed_when(held, carried, at - 1, key);
    }
}

/// AN-10. Whether a row was seen unfailed before `at` does not depend on
/// rows after `at`.
proof fn lemma_unfailed_prefix(
    held: Seq<SendRow>,
    carried: Seq<SendRow>,
    more: Seq<SendRow>,
    at: int,
    key: u64,
)
    requires
        0 <= at <= carried.len(),
    ensures
        spec_was_unfailed(held, carried + more, at, key) == spec_was_unfailed(
            held,
            carried,
            at,
            key,
        ),
    decreases at,
{
    if at > 0 {
        assert((carried + more)[at - 1] == carried[at - 1]);
        lemma_unfailed_prefix(held, carried, more, at - 1, key);
    }
}

/// Whether a term was named; always. Asserting it puts the term before the
/// solver: a clause of the contract whose every mention of its bound
/// variable sits inside an `exists` is matched only once an entry of `held`
/// or `carried` has been named.
closed spec fn spec_seen<A>(x: A) -> bool {
    true
}

/// Names the first entry of `held` and of `carried` (see [`spec_seen`]).
proof fn lemma_seen_rows(held: Seq<SendRow>, carried: Seq<SendRow>)
    ensures
        spec_seen(held[0]),
        spec_seen(carried[0]),
{
}

/// AN-10. The rows heard are exactly the places newly failed.
proof fn lemma_heard_exact(held: Seq<SendRow>, carried: Seq<SendRow>, heard: Seq<usize>)
    requires
        forall|a: int|
            0 <= a < heard.len() ==> (#[trigger] heard[a]) < carried.len() && spec_newly_failed(
                held,
                carried,
                heard[a] as int,
            ),
        forall|x: int|
            0 <= x < carried.len() && #[trigger] spec_newly_failed(held, carried, x)
                ==> heard.contains(x as usize),
    ensures
        forall|i: usize|
            #![trigger heard.contains(i)]
            heard.contains(i) <==> spec_newly_failed(held, carried, i as int),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    assert forall|i: usize|
        #![trigger heard.contains(i)]
        heard.contains(i) <==> spec_newly_failed(held, carried, i as int) by {
        if heard.contains(i) {
            let a = choose|a: int| 0 <= a < heard.len() && heard[a] == i;
            assert(spec_newly_failed(held, carried, heard[a] as int));
        }
        if spec_newly_failed(held, carried, i as int) {
            assert(0 <= i < carried.len());
        }
    }
}

/// AN-10. Every row heard is a failed send, and no two have one key.
proof fn lemma_heard_failed_once(held: Seq<SendRow>, carried: Seq<SendRow>, heard: Seq<usize>)
    requires
        forall|a: int|
            0 <= a < heard.len() ==> (#[trigger] heard[a]) < carried.len() && spec_newly_failed(
                held,
                carried,
                heard[a] as int,
            ),
        forall|a: int, b: int|
            0 <= a < b < heard.len() ==> #[trigger] heard[a] < #[trigger] heard[b],
    ensures
        forall|a: int|
            0 <= a < heard.len() ==> (#[trigger] heard[a]) < carried.len()
                && carried[heard[a] as int].origin is Failed,
        forall|a: int, b: int|
            0 <= a < b < heard.len() ==> carried[(#[trigger] heard[a]) as int].key != carried[(
            #[trigger] heard[b]) as int].key,
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    assert forall|a: int| 0 <= a < heard.len() implies (#[trigger] heard[a]) < carried.len()
        && carried[heard[a] as int].origin is Failed by {
        assert(spec_fails_at(held, carried, heard[a] as int));
    }
    assert forall|a: int, b: int| 0 <= a < b < heard.len() implies carried[(
    #[trigger] heard[a]) as int].key != carried[(#[trigger] heard[b]) as int].key by {
        let x = heard[a] as int;
        let y = heard[b] as int;
        assert(spec_newly_failed(held, carried, y));
        assert(spec_newly_failed(held, carried, x));
        assert(spec_fails_at(held, carried, x));
        assert(x < y);
        if carried[x].key == carried[y].key {
            assert(!spec_fails_at(held, carried, x));
        }
    }
}

/// AN-10. A row heard was seen as something else than a failed send, among
/// the rows held or earlier in the batch; so it is not one the batch
/// carries as failed everywhere while it was held as failed or not held.
proof fn lemma_heard_was_seen(held: Seq<SendRow>, carried: Seq<SendRow>, heard: Seq<usize>)
    requires
        forall|a: int|
            0 <= a < heard.len() ==> (#[trigger] heard[a]) < carried.len() && spec_newly_failed(
                held,
                carried,
                heard[a] as int,
            ),
    ensures
        forall|a: int|
            0 <= a < heard.len() ==> {
                let at = #[trigger] heard[a];
                let key = carried[at as int].key;
                ||| exists|h: int|
                    0 <= h < held.len() && (#[trigger] held[h]).key == key && !(
                    held[h].origin is Failed)
                ||| exists|j: int|
                    0 <= j < at && (#[trigger] carried[j]).key == key && !(
                    carried[j].origin is Failed)
            },
        forall|a: int|
            0 <= a < heard.len() ==> !({
                let key = carried[(#[trigger] heard[a]) as int].key;
                &&& forall|j: int|
                    0 <= j < carried.len() && (#[trigger] carried[j]).key == key
                        ==> carried[j].origin is Failed
                &&& (exists|h: int|
                    0 <= h < held.len() && (#[trigger] held[h]).key == key
                        && held[h].origin is Failed) || !(exists|h: int|
                    0 <= h < held.len() && (#[trigger] held[h]).key == key)
            }),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    assert forall|a: int| 0 <= a < heard.len() implies {
        let at = #[trigger] heard[a];
        let key = carried[at as int].key;
        ||| exists|h: int|
            0 <= h < held.len() && (#[trigger] held[h]).key == key && !(held[h].origin is Failed)
        ||| exists|j: int|
            0 <= j < at && (#[trigger] carried[j]).key == key && !(carried[j].origin is Failed)
    } && !({
        let key = carried[(heard[a]) as int].key;
        &&& forall|j: int|
            0 <= j < carried.len() && (#[trigger] carried[j]).key == key
                ==> carried[j].origin is Failed
        &&& (exists|h: int|
            0 <= h < held.len() && (#[trigger] held[h]).key == key && held[h].origin is Failed)
            || !(exists|h: int| 0 <= h < held.len() && (#[trigger] held[h]).key == key)
    }) by {
        let at = heard[a] as int;
        let key = carried[at].key;
        assert(spec_newly_failed(held, carried, at));
        lemma_unfailed_seen(held, carried, at, key);
        if !(exists|j: int|
            0 <= j < at && (#[trigger] carried[j]).key == key && !(carried[j].origin is Failed)) {
            assert(spec_held_row(held, key) && !spec_held_failed(held, key));
            let h = choose|h: int| 0 <= h < held.len() && (#[trigger] held[h]).key == key;
            assert(!(held[h].origin is Failed));
        }
    }
    lemma_seen_rows(held, carried);
}

/// AN-10. A row held, and not as failed, is heard at the first place the
/// batch carries it as failed.
proof fn lemma_heard_held_fails(held: Seq<SendRow>, carried: Seq<SendRow>, heard: Seq<usize>)
    requires
        forall|x: int|
            0 <= x < carried.len() && #[trigger] spec_newly_failed(held, carried, x)
                ==> heard.contains(x as usize),
    ensures
        forall|i: usize|
            #![trigger heard.contains(i)]
            i < carried.len() && carried[i as int].origin is Failed && (exists|h: int|
                0 <= h < held.len() && (#[trigger] held[h]).key == carried[i as int].key) && (
            forall|h: int|
                0 <= h < held.len() && (#[trigger] held[h]).key == carried[i as int].key ==> !(
                held[h].origin is Failed)) && (forall|j: int|
                0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
                carried[j].origin is Failed)) ==> heard.contains(i),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    assert forall|i: usize|
        #![trigger heard.contains(i)]
        i < carried.len() && carried[i as int].origin is Failed && (exists|h: int|
            0 <= h < held.len() && (#[trigger] held[h]).key == carried[i as int].key) && (forall|
            h: int,
        |
            0 <= h < held.len() && (#[trigger] held[h]).key == carried[i as int].key ==> !(
            held[h].origin is Failed)) && (forall|j: int|
            0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
            carried[j].origin is Failed)) implies heard.contains(i) by {
        let key = carried[i as int].key;
        assert(spec_held_row(held, key));
        assert(!spec_held_failed(held, key));
        lemma_unfailed_when(held, carried, i as int, key);
        assert(spec_fails_at(held, carried, i as int));
        assert(spec_newly_failed(held, carried, i as int));
    }
}

/// AN-10. A failed row whose key the batch carried before, and never as
/// failed, is heard. Stated on `heard.contains(i)` alone with nothing
/// nested under a second place: a fact that also matched `carried[j]` would
/// meet, at every place, the rows its own `forall` names when it does not
/// hold, and match them again without end.
proof fn lemma_heard_echo_flat(held: Seq<SendRow>, carried: Seq<SendRow>, heard: Seq<usize>)
    requires
        forall|x: int|
            0 <= x < carried.len() && #[trigger] spec_newly_failed(held, carried, x)
                ==> heard.contains(x as usize),
    ensures
        forall|i: usize|
            #![trigger heard.contains(i)]
            i < carried.len() && carried[i as int].origin is Failed && (exists|j: int|
                0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key) && (forall|
                j: int,
            |
                0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
                carried[j].origin is Failed)) ==> heard.contains(i),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    assert forall|i: usize|
        #![trigger heard.contains(i)]
        i < carried.len() && carried[i as int].origin is Failed && (exists|j: int|
            0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key) && (forall|j: int|
            0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
            carried[j].origin is Failed)) implies heard.contains(i) by {
        let key = carried[i as int].key;
        lemma_unfailed_when(held, carried, i as int, key);
        assert(spec_fails_at(held, carried, i as int));
        assert(spec_newly_failed(held, carried, i as int));
    }
}

/// AN-10, in values. Row 7 is one row by its key; row 8 is another.
pub proof fn lemma_an10_cases()
    ensures
        ({
            let sending = SendRow { key: 7, origin: RowOrigin::Sending };
            let failed = SendRow { key: 7, origin: RowOrigin::Failed };
            let sent = SendRow { key: 7, origin: RowOrigin::Sent };
            let other = SendRow { key: 8, origin: RowOrigin::Failed };
            let none = Seq::<SendRow>::empty();
            // A send that fails is heard.
            &&& spec_newly_failed(seq![sending], seq![failed], 0)
            &&& spec_newly_failed(
                seq![sent],
                seq![failed],
                0,
            )
            // A failed row drawn again is not.
            &&& !spec_newly_failed(
                seq![failed],
                seq![failed],
                0,
            )
            // A row never seen that arrives failed is not: a first load, or
            // a timeline built again under new keys.
            &&& !spec_newly_failed(none, seq![failed], 0)
            &&& !spec_newly_failed(
                seq![sending],
                seq![other],
                0,
            )
            // A row drawn twice as failed in one batch is heard once.
            &&& spec_newly_failed(seq![sending], seq![failed, failed], 0)
            &&& !spec_newly_failed(
                seq![sending],
                seq![failed, failed],
                1,
            )
            // A local echo that arrives and fails within one batch is heard.
            &&& !spec_newly_failed(none, seq![sending, failed], 0)
            &&& spec_newly_failed(
                none,
                seq![sending, failed],
                1,
            )
            // A failed send sent again that fails again in one batch.
            &&& spec_newly_failed(
                seq![failed],
                seq![sending, failed],
                1,
            )
            // Failing, sent again and failing again in one batch: once.
            &&& spec_newly_failed(seq![sending], seq![failed, sending, failed], 0)
            &&& !spec_newly_failed(
                seq![sending],
                seq![failed, sending, failed],
                2,
            )
            // A row that is no failed send is never heard, and no place
            // outside the batch is.
            &&& !spec_newly_failed(seq![sending], seq![sent], 0)
            &&& !spec_newly_failed(
                seq![sending],
                seq![failed],
                1,
            )
            // Another row's failure does not stand in for this one's.
            &&& spec_newly_failed(seq![sending], seq![other, failed], 1)
            &&& !spec_newly_failed(seq![sending], seq![other, failed], 0)
        }),
{
    let sending = SendRow { key: 7, origin: RowOrigin::Sending };
    let failed = SendRow { key: 7, origin: RowOrigin::Failed };
    let sent = SendRow { key: 7, origin: RowOrigin::Sent };
    let other = SendRow { key: 8, origin: RowOrigin::Failed };
    let none = Seq::<SendRow>::empty();
    let h_sending = seq![sending];
    let h_sent = seq![sent];
    let h_failed = seq![failed];
    assert(h_sending[0] == sending && h_sent[0] == sent && h_failed[0] == failed);
    // What the rows held say of row 7.
    assert(spec_held_row(h_sending, 7) && !spec_held_failed(h_sending, 7));
    assert(spec_held_row(h_sent, 7) && !spec_held_failed(h_sent, 7));
    assert(spec_held_row(h_failed, 7) && spec_held_failed(h_failed, 7));
    assert(!spec_held_row(none, 7));
    // Batches of one row.
    let c_f = seq![failed];
    let c_o = seq![other];
    let c_s = seq![sent];
    assert(c_f[0] == failed && c_o[0] == other && c_s[0] == sent);
    assert(spec_fails_at(h_sending, c_f, 0));
    assert(spec_fails_at(h_sent, c_f, 0));
    assert(!spec_fails_at(h_failed, c_f, 0));
    assert(!spec_fails_at(none, c_f, 0));
    assert(!spec_held_row(h_sending, 8));
    assert(!spec_fails_at(h_sending, c_o, 0));
    assert(!spec_fails_at(h_sending, c_s, 0));
    // Batches of two rows.
    let c_ff = seq![failed, failed];
    assert(c_ff[0] == failed && c_ff[1] == failed);
    assert(spec_fails_at(h_sending, c_ff, 0));
    assert(!spec_was_unfailed(h_sending, c_ff, 1, 7));
    assert(!spec_fails_at(h_sending, c_ff, 1));
    assert(!spec_newly_failed(h_sending, c_ff, 1));
    let c_sf = seq![sending, failed];
    assert(c_sf[0] == sending && c_sf[1] == failed);
    assert(!spec_fails_at(none, c_sf, 0));
    assert(spec_was_unfailed(none, c_sf, 1, 7));
    assert(spec_fails_at(none, c_sf, 1));
    assert(spec_newly_failed(none, c_sf, 1));
    assert(spec_was_unfailed(h_failed, c_sf, 1, 7));
    assert(!spec_fails_at(h_failed, c_sf, 0));
    assert(spec_newly_failed(h_failed, c_sf, 1));
    let c_of = seq![other, failed];
    assert(c_of[0] == other && c_of[1] == failed);
    assert(!spec_fails_at(h_sending, c_of, 0));
    assert(spec_was_unfailed(h_sending, c_of, 0, 7));
    assert(spec_was_unfailed(h_sending, c_of, 1, 7));
    assert(spec_fails_at(h_sending, c_of, 1));
    assert(spec_newly_failed(h_sending, c_of, 1));
    // Three rows.
    let c_fsf = seq![failed, sending, failed];
    assert(c_fsf[0] == failed && c_fsf[1] == sending && c_fsf[2] == failed);
    assert(spec_fails_at(h_sending, c_fsf, 0));
    assert(spec_newly_failed(h_sending, c_fsf, 0));
    assert(!spec_newly_failed(h_sending, c_fsf, 2));
}

/// AN-10, in values, for a failed row the batch only draws again before
/// its send fails once more. Row 7 was held as a failed send, or was never
/// seen, and one batch carries it as failed, then as sending, then as
/// failed. The first place is no place where the send becomes failed: the
/// row was failed already, or arrives failed without having been seen. The
/// last place is one, since the row was sending just before, and no earlier
/// place of the batch is, so the row is heard there and nowhere else. With
/// the row held as failed this is a corner Q317 holds, that a row held as
/// failed which one batch carries as sending and then failed is heard,
/// with the row drawn once more in front. The reading stands as frozen,
/// and the never-seen row follows the same rule.
pub proof fn lemma_an10_a_row_drawn_failed_fails_again_later_in_the_batch()
    ensures
        ({
            let sending = SendRow { key: 7, origin: RowOrigin::Sending };
            let failed = SendRow { key: 7, origin: RowOrigin::Failed };
            let none = Seq::<SendRow>::empty();
            // Held as failed.
            &&& !spec_newly_failed(seq![failed], seq![failed, sending, failed], 0)
            &&& !spec_newly_failed(seq![failed], seq![failed, sending, failed], 1)
            &&& spec_newly_failed(
                seq![failed],
                seq![failed, sending, failed],
                2,
            )
            // Never seen.
            &&& !spec_newly_failed(none, seq![failed, sending, failed], 0)
            &&& !spec_newly_failed(none, seq![failed, sending, failed], 1)
            &&& spec_newly_failed(none, seq![failed, sending, failed], 2)
        }),
{
}

/// AN-10, in values, on three inputs `lemma_an10_cases` has none of. A key
/// the rows held list twice, once as failed and once as sending, in either
/// order, was held as failed: carried as failed, it is only drawn again.
/// Two rows held as sending that one batch carries as failed are both
/// heard, each at its own place. And a row never held that the batch
/// carries as sent and then as failed is heard at the failed place: an
/// earlier row of the batch that is no failed send counts, whether it is
/// sending or sent.
pub proof fn lemma_an10_cases_of_two_entries_two_sends_and_a_sent_row()
    ensures
        ({
            let sending = SendRow { key: 7, origin: RowOrigin::Sending };
            let failed = SendRow { key: 7, origin: RowOrigin::Failed };
            let sent = SendRow { key: 7, origin: RowOrigin::Sent };
            let other_sending = SendRow { key: 8, origin: RowOrigin::Sending };
            let other_failed = SendRow { key: 8, origin: RowOrigin::Failed };
            let none = Seq::<SendRow>::empty();
            // A key held twice, once as failed: drawn again, not heard.
            &&& !spec_newly_failed(seq![failed, sending], seq![failed], 0)
            &&& !spec_newly_failed(
                seq![sending, failed],
                seq![failed],
                0,
            )
            // Two sends that fail in one batch are both heard.
            &&& spec_newly_failed(seq![sending, other_sending], seq![failed, other_failed], 0)
            &&& spec_newly_failed(
                seq![sending, other_sending],
                seq![failed, other_failed],
                1,
            )
            // A row the batch brings as sent and then fails is heard.
            &&& !spec_newly_failed(none, seq![sent, failed], 0)
            &&& spec_newly_failed(none, seq![sent, failed], 1)
        }),
{
    let sending = SendRow { key: 7, origin: RowOrigin::Sending };
    let failed = SendRow { key: 7, origin: RowOrigin::Failed };
    let other_sending = SendRow { key: 8, origin: RowOrigin::Sending };
    let other_failed = SendRow { key: 8, origin: RowOrigin::Failed };
    // Row 8 fails at the second place. The batch's first row is another's,
    // so what row 8 was is read at the place before it, where the rows held
    // answer: one step more of the recursion than Verus unfolds by itself.
    assert(spec_was_unfailed(seq![sending, other_sending], seq![failed, other_failed], 0, 8));
}

/// AN-10. What is heard at a place depends on the rows held and on the
/// batch up to that place, and on nothing the batch carries after it: a
/// send that failed is heard although a later row of the batch shows it
/// being sent again.
pub proof fn lemma_an10_later_rows_change_nothing_earlier(
    held: Seq<SendRow>,
    carried: Seq<SendRow>,
    more: Seq<SendRow>,
    at: int,
)
    ensures
        0 <= at < carried.len() ==> spec_newly_failed(held, carried + more, at)
            == spec_newly_failed(held, carried, at),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    let all = carried + more;
    if 0 <= at < carried.len() {
        assert forall|j: int| #![trigger carried[j]] 0 <= j <= at implies all[j] == carried[j]
            && spec_fails_at(held, all, j) == spec_fails_at(held, carried, j) by {
            assert(all[j] == carried[j]);
            lemma_unfailed_prefix(held, carried, more, j, carried[j].key);
        }
        if spec_newly_failed(held, carried, at) {
            assert forall|j: int|
                #![trigger all[j]]
                0 <= j < at && all[j].key == all[at].key implies !spec_fails_at(held, all, j) by {
                assert(carried[j] == all[j]);
            }
        }
        if spec_newly_failed(held, all, at) {
            assert forall|j: int|
                #![trigger carried[j]]
                0 <= j < at && carried[j].key == carried[at].key implies !spec_fails_at(
                held,
                carried,
                j,
            ) by {
                assert(carried[j] == all[j]);
            }
        }
    }
}

/// AN-10. A batch that carries no failed send is heard as none, and so is
/// one whose every failed row was held as failed and is carried as nothing
/// else.
pub proof fn lemma_an10_no_failure_no_announcement(
    held: Seq<SendRow>,
    carried: Seq<SendRow>,
    at: int,
)
    ensures
        (forall|j: int| 0 <= j < carried.len() ==> !((#[trigger] carried[j]).origin is Failed))
            ==> !spec_newly_failed(held, carried, at),
        (forall|j: int|
            0 <= j < carried.len() ==> (#[trigger] carried[j]).origin is Failed && exists|h: int|
                0 <= h < held.len() && (#[trigger] held[h]) == carried[j]) ==> !spec_newly_failed(
            held,
            carried,
            at,
        ),
{
    // `spec_was_unfailed` is read only through the lemmas about it: opened
    // on a symbolic place it names the row before, whose place triggers
    // `spec_newly_failed`'s quantifier again, without end.
    hide(spec_was_unfailed);
    if 0 <= at < carried.len() && spec_newly_failed(held, carried, at) {
        let key = carried[at].key;
        lemma_unfailed_seen(held, carried, at, key);
        if forall|j: int| 0 <= j < carried.len() ==> !((#[trigger] carried[j]).origin is Failed) {
            assert(!(carried[at].origin is Failed));
        }
        if forall|j: int|
            0 <= j < carried.len() ==> (#[trigger] carried[j]).origin is Failed && exists|h: int|
                0 <= h < held.len() && (#[trigger] held[h]) == carried[j] {
            assert(carried[at].origin is Failed);
            let h = choose|h: int| 0 <= h < held.len() && (#[trigger] held[h]) == carried[at];
            assert(held[h].key == key && held[h].origin is Failed);
            assert(spec_held_failed(held, key));
            if exists|j: int|
                0 <= j < at && (#[trigger] carried[j]).key == key && !(
                carried[j].origin is Failed) {
                let j = choose|j: int|
                    0 <= j < at && (#[trigger] carried[j]).key == key && !(
                    carried[j].origin is Failed);
                assert(carried[j].origin is Failed);
            }
        }
    }
}

/// AN-10. The latest place before `at` at which the batch carries a row
/// of `key`, where it carries one.
proof fn lemma_latest_before(carried: Seq<SendRow>, at: int, key: u64) -> (j: int)
    requires
        0 <= at <= carried.len(),
        exists|j: int| 0 <= j < at && (#[trigger] carried[j]).key == key,
    ensures
        0 <= j < at,
        carried[j].key == key,
        forall|k: int| j < k < at ==> (#[trigger] carried[k]).key != key,
    decreases at,
{
    if carried[at - 1].key == key {
        at - 1
    } else {
        let seen = choose|j: int| 0 <= j < at && (#[trigger] carried[j]).key == key;
        assert(seen < at - 1);
        lemma_latest_before(carried, at - 1, key)
    }
}

/// AN-10, the restatement of 2026-12-14, one way. [`newly_failed`]'s
/// clause on a local echo was frozen over two places, a failed row and
/// the latest earlier row of its key, and stands over the failed row
/// alone now. Whatever the batch and the answer, the clause the contract
/// states (on the left) gives the clause over two places (on the right,
/// as it was frozen): where the latest earlier row of the key is no
/// failed send and none before it is, the batch carries the key before
/// and never as failed.
pub proof fn lemma_an10_echo_gives_the_latest_row_clause(carried: Seq<SendRow>, heard: Seq<usize>)
    ensures
        (forall|i: usize|
            #![trigger heard.contains(i)]
            i < carried.len() && carried[i as int].origin is Failed && (exists|j: int|
                0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key) && (forall|
                j: int,
            |
                0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
                carried[j].origin is Failed)) ==> heard.contains(i)) ==> (forall|i: usize, j: int|
            #![trigger heard.contains(i), carried[j]]
            i < carried.len() && 0 <= j < i && carried[j].key == carried[i as int].key && !(
            carried[j].origin is Failed) && carried[i as int].origin is Failed && (forall|k: int|
                j < k < i ==> (#[trigger] carried[k]).key != carried[i as int].key) && (forall|
                k: int,
            |
                0 <= k < j && (#[trigger] carried[k]).key == carried[i as int].key ==> !(
                carried[k].origin is Failed)) ==> heard.contains(i)),
{
}

/// AN-10, the restatement of 2026-12-14, the other way. For any place
/// `i` of the batch there is a place `latest` at which the clause over
/// two places said of `i` (on the left, with `latest` as its second
/// place) what the clause the contract states says of it (on the right):
/// the latest place before `i` that carries its key. Holding at every
/// place, this is that the clause over two places gives the contract's.
/// It is stated a place at a time because the clause over two places,
/// held as a fact, matches the rows its own `forall` names and matches
/// them again without end: the fault the restatement removes.
pub proof fn lemma_an10_latest_row_clause_gives_echo(
    carried: Seq<SendRow>,
    heard: Seq<usize>,
    i: usize,
) -> (latest: int)
    ensures
        (i < carried.len() && 0 <= latest < i && carried[latest].key == carried[i as int].key && !(
        carried[latest].origin is Failed) && carried[i as int].origin is Failed && (forall|k: int|
            latest < k < i ==> (#[trigger] carried[k]).key != carried[i as int].key) && (forall|
            k: int,
        |
            0 <= k < latest && (#[trigger] carried[k]).key == carried[i as int].key ==> !(
            carried[k].origin is Failed)) ==> heard.contains(i)) ==> (i < carried.len()
            && carried[i as int].origin is Failed && (exists|j: int|
            0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key) && (forall|j: int|
            0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
            carried[j].origin is Failed)) ==> heard.contains(i)),
{
    if i < carried.len() && carried[i as int].origin is Failed && (exists|j: int|
        0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key) && (forall|j: int|
        0 <= j < i && (#[trigger] carried[j]).key == carried[i as int].key ==> !(
        carried[j].origin is Failed)) {
        lemma_latest_before(carried, i as int, carried[i as int].key)
    } else {
        0
    }
}

} // verus!
