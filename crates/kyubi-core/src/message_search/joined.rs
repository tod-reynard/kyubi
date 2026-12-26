// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The results of several accounts, put together (D892).
//!
//! Part of component 103 of
//! [verification.md](../../../../docs/verification.md), properties MS-19 to
//! MS-21. Each account searches its own index and answers a list of its own.
//! [`joined`] makes one list of them in which a message that several accounts
//! found stands once, [`found_by`] says which accounts found a message, and
//! [`found_together`] how many messages there are. The shell gives a message
//! the same number in every account that has it alike.
use super::Hit;
#[cfg(verus_only)]
use super::{spec_first, spec_hit};
use vstd::prelude::*;

verus! {

/// How many messages an account found, and how many of them it listed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Those found.
    pub found: usize,
    /// Those in its list, its newest.
    pub listed: usize,
}

/// How many messages several accounts found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Total {
    /// How many there are at most.
    pub most: usize,
    /// Whether there are exactly as many.
    pub exact: bool,
}

/// The results of several accounts as one list.
#[derive(Clone, PartialEq, Eq)]
pub struct Joined {
    /// The newest, the newest first.
    pub hits: Vec<Hit>,
    /// How many different messages the lists have in all.
    pub different: usize,
}

/// MS-19. Whether list `i` has a place `j`.
pub open spec fn spec_at(lists: Seq<Vec<Hit>>, i: int, j: int) -> bool {
    0 <= i < lists.len() && 0 <= j < lists[i]@.len()
}

/// MS-19. Whether one place of the lists comes before another: it is in an
/// earlier list, or earlier in the same one.
pub open spec fn spec_sooner(one: (int, int), other: (int, int)) -> bool {
    one.0 < other.0 || one.0 == other.0 && one.1 < other.1
}

/// MS-19. Whether a message stands in the lists first at this place.
pub closed spec fn spec_stands_first(lists: Seq<Vec<Hit>>, message: u64, at: (int, int)) -> bool {
    &&& spec_at(lists, at.0, at.1)
    &&& lists[at.0]@[at.1].message == message
    &&& forall|i: int, j: int| #[trigger]
        spec_at(lists, i, j) && spec_sooner((i, j), at) ==> lists[i]@[j].message != message
}

/// MS-19. Whether a hit is what the lists have where its message stands first.
pub closed spec fn spec_is_first(lists: Seq<Vec<Hit>>, hit: Hit) -> bool {
    exists|at: (int, int)| #[trigger]
        spec_stands_first(lists, hit.message, at) && lists[at.0]@[at.1] == hit
}

/// MS-19. Whether a list has a message.
pub closed spec fn spec_lists(list: Seq<Hit>, message: u64) -> bool {
    exists|j: int| 0 <= j < list.len() && (#[trigger] list[j]).message == message
}

/// MS-19. Whether `all` is the lists made one: every message of them once and
/// nothing else, each as it stands first in the lists, the newest first and of
/// one time as in the lists.
pub closed spec fn spec_joined(lists: Seq<Vec<Hit>>, all: Seq<Hit>) -> bool {
    &&& forall|i: int, j: int| #[trigger]
        spec_at(lists, i, j) ==> spec_lists(all, lists[i]@[j].message)
    &&& forall|j: int, k: int|
        0 <= j < k < all.len() ==> (#[trigger] all[j]).message != (#[trigger] all[k]).message
    &&& forall|k: int| 0 <= k < all.len() ==> spec_is_first(lists, #[trigger] all[k])
    &&& forall|j: int, k: int|
        0 <= j < k < all.len() ==> {
            ||| (#[trigger] all[j]).time > (#[trigger] all[k]).time
            ||| all[j].time == all[k].time && forall|one: (int, int), other: (int, int)| #[trigger]
                spec_stands_first(lists, all[j].message, one) && #[trigger] spec_stands_first(
                    lists,
                    all[k].message,
                    other,
                ) ==> spec_sooner(one, other)
        }
}

/// MS-21. How many more messages were found than listed, in all.
pub closed spec fn spec_unlisted(tallies: Seq<Tally>) -> int
    decreases tallies.len(),
{
    if tallies.len() == 0 {
        0
    } else {
        let last = tallies.last();
        spec_unlisted(tallies.drop_last()) + if last.found > last.listed {
            last.found - last.listed
        } else {
            0
        }
    }
}

/// Makes one list of the lists of several accounts, and cuts it.
///
/// - MS-19: every message of the lists stands in the whole list once, and
///   nothing else does. Each has the time it has where it stands first in the
///   lists, taken in their order. The newest comes first, and of messages of
///   one time the one that stands first in the lists. The answer is the first
///   `most` of it, and how long the whole is.
/// - MS-11: the function has no precondition and never panics.
pub fn joined(lists: &[Vec<Hit>], most: usize) -> (joined: Joined)
    ensures
        exists|all: Seq<Hit>| #[trigger]
            spec_joined(lists@, all) && joined.hits@ == spec_first(all, most as nat)
                && joined.different == all.len(),
        // Each message once, as it stands first in the lists, newest first.
        forall|j: int, k: int|
            0 <= j < k < joined.hits@.len() ==> (#[trigger] joined.hits@[j]).message != (
            #[trigger] joined.hits@[k]).message && joined.hits@[j].time >= joined.hits@[k].time,
        forall|k: int|
            0 <= k < joined.hits@.len() ==> spec_is_first(lists@, #[trigger] joined.hits@[k]),
        // As many as there are, up to the limit.
        joined.hits@.len() == if joined.different < most {
            joined.different
        } else {
            most
        },
        // One that is left out is no newer than any that is not, and nothing
        // is left out of a list that is not full.
        forall|i: int, j: int| #[trigger]
            spec_at(lists@, i, j) ==> spec_lists(joined.hits@, lists@[i]@[j].message) || (
            joined.hits@.len() == most && forall|k: int, at: (int, int)|
                0 <= k < joined.hits@.len() && #[trigger] spec_stands_first(
                    lists@,
                    lists@[i]@[j].message,
                    at,
                ) ==> (#[trigger] joined.hits@[k]).time >= lists@[at.0]@[at.1].time),
        // One account's list, newest first and with each message once, is
        // answered as it is, up to the limit.
        lists@.len() == 1 && (forall|j: int, k: int|
            0 <= j < k < lists@[0]@.len() ==> (#[trigger] lists@[0]@[j]).time >= (
            #[trigger] lists@[0]@[k]).time && lists@[0]@[j].message != lists@[0]@[k].message)
            ==> joined.hits@ == spec_first(lists@[0]@, most as nat) && joined.different
            == lists@[0]@.len(),
{
    Joined { hits: Vec::new(), different: 0 }
}

/// Names the accounts that found a message, by the places of their lists.
///
/// - MS-20: the places rise, and are those of all lists that have the message.
/// - MS-11: the function has no precondition and never panics.
pub fn found_by(lists: &[Vec<Hit>], message: u64) -> (places: Vec<usize>)
    ensures
        forall|j: int, k: int|
            0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) < lists@.len() && spec_lists(
                lists@[places@[k] as int]@,
                message,
            ),
        forall|i: int|
            0 <= i < lists@.len() && spec_lists((#[trigger] lists@[i])@, message) ==> exists|k: int|

                0 <= k < places@.len() && #[trigger] places@[k] == i,
{
    Vec::new()
}

/// MS-21. Whether every account listed all it found.
pub open spec fn spec_all_listed(tallies: Seq<Tally>) -> bool {
    forall|k: int| 0 <= k < tallies.len() ==> (#[trigger] tallies[k]).found <= tallies[k].listed
}

/// MS-21. Whether no two accounts found any.
pub open spec fn spec_one_found(tallies: Seq<Tally>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < tallies.len() ==> (#[trigger] tallies[j]).found == 0 || (
        #[trigger] tallies[k]).found == 0
}

/// Counts what several accounts found. `tallies` are their counts, and
/// `different` is [`joined`]'s of their lists.
///
/// - MS-21: the messages in the whole list, and every one that an account
///   found and did not list. Such a one can be a message that another account
///   found too, so there are at most as many. There are exactly as many when
///   each account listed all it found, or when no more than one found any. A
///   sum too large for the type is the largest it holds.
/// - MS-11: the function has no precondition and never panics.
pub fn found_together(tallies: &[Tally], different: usize) -> (total: Total)
    ensures
        total.most == if different + spec_unlisted(tallies@) > usize::MAX {
            usize::MAX as int
        } else {
            different + spec_unlisted(tallies@)
        },
        total.exact <==> spec_all_listed(tallies@) || spec_one_found(tallies@),
        // MS-21. Every message found is in the list: as many as it has.
        (forall|k: int|
            0 <= k < tallies@.len() ==> (#[trigger] tallies@[k]).found <= tallies@[k].listed)
            ==> total.exact && total.most == different,
        // MS-21. Two accounts found some, and one of them more than it lists:
        // nobody knows how many there are.
        (exists|j: int, k: int|
            0 <= j < tallies@.len() && 0 <= k < tallies@.len() && j != k && (
            #[trigger] tallies@[j]).found > tallies@[j].listed && (#[trigger] tallies@[k]).found
                > 0) ==> !total.exact,
        // MS-21. One account: what it found, where its list has each once.
        tallies@.len() == 1 && tallies@[0].found >= tallies@[0].listed && tallies@[0].listed
            == different ==> total.exact && total.most == tallies@[0].found,
{
    Total { most: 0, exact: false }
}

/// MS-19. Two accounts that found one message each, and one together: it
/// stands once, and the newest first.
pub proof fn lemma_ms19_two_lists_in_values(lists: Seq<Vec<Hit>>, all: Seq<Hit>)
    requires
        lists.len() == 2,
        lists[0]@ == seq![spec_hit(9, 1), spec_hit(5, 2)],
        lists[1]@ == seq![spec_hit(7, 3), spec_hit(5, 2)],
        spec_joined(lists, all),
    ensures
        all == seq![spec_hit(9, 1), spec_hit(7, 3), spec_hit(5, 2)],
{
}

} // verus!
