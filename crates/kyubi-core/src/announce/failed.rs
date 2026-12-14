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
        // the batch carries as something else is heard at the first place
        // after it that carries it as failed.
        forall|i: usize, j: int|
            #![trigger heard@.contains(i), carried@[j]]
            i < carried@.len() && 0 <= j < i && carried@[j].key == carried@[i as int].key && !(
            carried@[j].origin is Failed) && carried@[i as int].origin is Failed && (forall|k: int|
                j < k < i ==> (#[trigger] carried@[k]).key != carried@[i as int].key) && (forall|
                k: int,
            |
                0 <= k < j && (#[trigger] carried@[k]).key == carried@[i as int].key ==> !(
                carried@[k].origin is Failed)) ==> heard@.contains(i),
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
    // A stub (D71): the verus-prover writes the body. It hears nothing,
    // which the contract refuses for a held row the batch carries as failed.
    // It reads its arguments so that the build without Verus has no unused
    // one.
    let _ = (held, carried);
    Vec::new()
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
}

} // verus!
