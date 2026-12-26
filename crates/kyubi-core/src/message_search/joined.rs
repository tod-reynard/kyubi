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
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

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
    let mut hits = whole(lists);
    let different = hits.len();
    let ghost all = hits@;
    hits.truncate(most);
    proof {
        assert(hits@ =~= spec_first(all, most as nat));
        assert forall|i: int, j: int| #[trigger] spec_at(lists@, i, j) implies spec_lists(
            hits@,
            lists@[i]@[j].message,
        ) || (hits@.len() == most && forall|k: int, at: (int, int)|
            0 <= k < hits@.len() && #[trigger] spec_stands_first(lists@, lists@[i]@[j].message, at)
                ==> (#[trigger] hits@[k]).time >= lists@[at.0]@[at.1].time) by {
            let message = lists@[i]@[j].message;
            let m = choose|m: int| 0 <= m < all.len() && (#[trigger] all[m]).message == message;
            if m < hits@.len() {
                assert(hits@[m] == all[m]);
            } else {
                assert(spec_is_first(lists@, all[m]));
                let first = choose|at: (int, int)| #[trigger]
                    spec_stands_first(lists@, message, at) && lists@[at.0]@[at.1] == all[m];
                assert forall|k: int, at: (int, int)|
                    0 <= k < hits@.len() && #[trigger] spec_stands_first(
                        lists@,
                        message,
                        at,
                    ) implies (#[trigger] hits@[k]).time >= lists@[at.0]@[at.1].time by {
                    lemma_one_first(lists@, message, at, first);
                    assert(hits@[k] == all[k]);
                }
            }
        }
    }
    Joined { hits, different }
}

/// Makes the whole list.
fn whole(lists: &[Vec<Hit>]) -> (all: Vec<Hit>)
    ensures
        spec_joined(lists@, all@),
        lists@.len() == 1 && (forall|j: int, k: int|
            0 <= j < k < lists@[0]@.len() ==> (#[trigger] lists@[0]@[j]).time >= (
            #[trigger] lists@[0]@[k]).time && lists@[0]@[j].message != lists@[0]@[k].message)
            ==> all@ == lists@[0]@,
{
    let mut all: Vec<Hit> = Vec::new();
    let ghost mut places: Seq<(int, int)> = Seq::empty();
    let mut i: usize = 0;
    while i < lists.len()
        invariant
            i <= lists@.len(),
            spec_joined_to(lists@, all@, places, (i as int, 0)),
        decreases lists@.len() - i,
    {
        let list = &lists[i];
        let mut j: usize = 0;
        while j < list.len()
            invariant
                i < lists@.len(),
                *list == lists@[i as int],
                j <= list@.len(),
                spec_joined_to(lists@, all@, places, (i as int, j as int)),
            decreases list@.len() - j,
        {
            let hit = list[j];
            assert(spec_at(lists@, i as int, j as int));
            if lists_message(&all, hit.message) {
                proof {
                    lemma_again(lists@, all@, places, (i as int, j as int));
                }
            } else {
                let mut at = all.len();
                while at > 0 && all[at - 1].time < hit.time
                    invariant
                        at <= all@.len(),
                        forall|k: int|
                            at <= k < all@.len() ==> (#[trigger] all@[k]).time < hit.time,
                    decreases at,
                {
                    at -= 1;
                }
                proof {
                    lemma_new(lists@, all@, places, (i as int, j as int), at as int);
                    places = places.insert(at as int, (i as int, j as int));
                }
                all.insert(at, hit);
            }
            j += 1;
        }
        proof {
            lemma_next_list(lists@, all@, places, i as int);
        }
        i += 1;
    }
    proof {
        lemma_joined(lists@, all@, places);
    }
    all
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
    let mut places: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < lists.len()
        invariant
            i <= lists@.len(),
            forall|j: int, k: int|
                0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
            forall|k: int|
                0 <= k < places@.len() ==> (#[trigger] places@[k]) < i && spec_lists(
                    lists@[places@[k] as int]@,
                    message,
                ),
            forall|l: int|
                0 <= l < i && spec_lists((#[trigger] lists@[l])@, message) ==> exists|k: int|
                    0 <= k < places@.len() && #[trigger] places@[k] == l,
        decreases lists@.len() - i,
    {
        let ghost before = places@;
        if lists_message(&lists[i], message) {
            places.push(i);
            assert(places@[before.len() as int] == i);
        }
        proof {
            assert forall|l: int|
                0 <= l < i + 1 && spec_lists((#[trigger] lists@[l])@, message) implies exists|
                k: int,
            |
                0 <= k < places@.len() && #[trigger] places@[k] == l by {
                if l < i {
                    let k = choose|k: int| 0 <= k < before.len() && #[trigger] before[k] == l;
                    assert(places@[k] == l);
                }
            }
        }
        i += 1;
    }
    places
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
    let mut most = different;
    let mut all_listed = true;
    let mut one_found = true;
    // Whether an account before this one found any.
    let mut found = false;
    let mut k: usize = 0;
    proof {
        reveal_with_fuel(spec_unlisted, 2);
        assert(tallies@.subrange(0, 0) =~= Seq::empty());
    }
    while k < tallies.len()
        invariant
            k <= tallies@.len(),
            spec_unlisted(tallies@.subrange(0, k as int)) >= 0,
            most == if different + spec_unlisted(tallies@.subrange(0, k as int)) > usize::MAX {
                usize::MAX as int
            } else {
                different + spec_unlisted(tallies@.subrange(0, k as int))
            },
            all_listed <==> spec_all_listed(tallies@.subrange(0, k as int)),
            all_listed ==> most == different,
            found <==> exists|i: int| 0 <= i < k && (#[trigger] tallies@[i]).found > 0,
            one_found <==> spec_one_found(tallies@.subrange(0, k as int)),
        decreases tallies@.len() - k,
    {
        let tally = tallies[k];
        proof {
            let before = tallies@.subrange(0, k as int);
            let now = tallies@.subrange(0, k + 1);
            assert(now.drop_last() =~= before);
            assert(now.last() == tally);
            assert forall|i: int| 0 <= i < k implies #[trigger] before[i] == tallies@[i] && now[i]
                == tallies@[i] by {}
            if spec_all_listed(now) {
                assert forall|i: int| 0 <= i < k implies (#[trigger] before[i]).found
                    <= before[i].listed by {
                    assert(now[i] == before[i]);
                }
                assert(now[k as int].found <= now[k as int].listed);
            }
            if spec_one_found(now) {
                assert forall|i: int, j: int| 0 <= i < j < k implies (#[trigger] before[i]).found
                    == 0 || (#[trigger] before[j]).found == 0 by {
                    assert(now[i] == before[i] && now[j] == before[j]);
                }
                if found && tally.found > 0 {
                    let i = choose|i: int| 0 <= i < k && (#[trigger] tallies@[i]).found > 0;
                    assert(now[i].found == 0 || now[k as int].found == 0);
                }
            }
            if spec_one_found(before) && !(found && tally.found > 0) {
                assert forall|i: int, j: int| 0 <= i < j < k + 1 implies (#[trigger] now[i]).found
                    == 0 || (#[trigger] now[j]).found == 0 by {
                    assert(now[i] == tallies@[i]);
                    if j < k {
                        assert(before[i].found == 0 || before[j].found == 0);
                    }
                }
            }
        }
        if tally.found > tally.listed {
            all_listed = false;
            let more = tally.found - tally.listed;
            most =
            if more > usize::MAX - most {
                usize::MAX
            } else {
                most + more
            };
        }
        if tally.found > 0 {
            if found {
                one_found = false;
            }
            found = true;
        }
        k += 1;
    }
    proof {
        assert(tallies@.subrange(0, tallies@.len() as int) =~= tallies@);
        if tallies@.len() == 1 {
            assert(tallies@.drop_last() =~= Seq::empty());
        }
    }
    Total { most, exact: all_listed || one_found }
}

/// Whether a list has a message.
#[expect(clippy::ptr_arg, reason = "the list is the `Vec` that `joined` is building")]
fn lists_message(list: &Vec<Hit>, message: u64) -> (has: bool)
    ensures
        has == spec_lists(list@, message),
{
    let mut j: usize = 0;
    while j < list.len()
        invariant
            j <= list@.len(),
            forall|k: int| 0 <= k < j ==> (#[trigger] list@[k]).message != message,
        decreases list@.len() - j,
    {
        if list[j].message == message {
            return true;
        }
        j += 1;
    }
    false
}

/// What [`joined`] has made of the places before `to`: `places` are where its
/// hits stand first.
spec fn spec_joined_to(
    lists: Seq<Vec<Hit>>,
    all: Seq<Hit>,
    places: Seq<(int, int)>,
    to: (int, int),
) -> bool {
    &&& places.len() == all.len()
    &&& forall|k: int|
        0 <= k < all.len() ==> spec_stands_first(lists, (#[trigger] all[k]).message, places[k])
            && lists[places[k].0]@[places[k].1] == all[k] && spec_sooner(places[k], to)
    &&& forall|i: int, j: int| #[trigger]
        spec_at(lists, i, j) && spec_sooner((i, j), to) ==> spec_lists(all, lists[i]@[j].message)
    &&& spec_in_order(all, places)
}

/// A message that the list has already changes nothing.
proof fn lemma_again(lists: Seq<Vec<Hit>>, all: Seq<Hit>, places: Seq<(int, int)>, at: (int, int))
    requires
        spec_joined_to(lists, all, places, at),
        spec_at(lists, at.0, at.1),
        spec_lists(all, lists[at.0]@[at.1].message),
    ensures
        spec_joined_to(lists, all, places, (at.0, at.1 + 1)),
{
}

/// A message that the list lacks stands first where it is found.
proof fn lemma_first_here(
    lists: Seq<Vec<Hit>>,
    all: Seq<Hit>,
    places: Seq<(int, int)>,
    at: (int, int),
)
    requires
        spec_joined_to(lists, all, places, at),
        spec_at(lists, at.0, at.1),
        !spec_lists(all, lists[at.0]@[at.1].message),
    ensures
        spec_stands_first(lists, lists[at.0]@[at.1].message, at),
{
    assert forall|i: int, j: int| #[trigger]
        spec_at(lists, i, j) && spec_sooner((i, j), at) implies lists[i]@[j].message
        != lists[at.0]@[at.1].message by {
        assert(spec_lists(all, lists[i]@[j].message));
    }
}

/// A list with one hit more has the messages it had, and that hit's.
proof fn lemma_one_more(all: Seq<Hit>, place: int, hit: Hit)
    requires
        0 <= place <= all.len(),
    ensures
        spec_lists(all.insert(place, hit), hit.message),
        forall|m: u64| spec_lists(all, m) ==> #[trigger] spec_lists(all.insert(place, hit), m),
{
    let more = all.insert(place, hit);
    assert(more[place] == hit);
    assert forall|m: u64| spec_lists(all, m) implies #[trigger] spec_lists(more, m) by {
        let j = choose|j: int| 0 <= j < all.len() && (#[trigger] all[j]).message == m;
        if j < place {
            assert(more[j] == all[j]);
        } else {
            assert(more[j + 1] == all[j]);
        }
    }
}

/// Whether the hits of a list are apart and in order.
spec fn spec_in_order(all: Seq<Hit>, places: Seq<(int, int)>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < all.len() ==> (#[trigger] all[j]).message != (#[trigger] all[k]).message && (
        all[j].time > all[k].time || all[j].time == all[k].time && spec_sooner(
            places[j],
            places[k],
        ))
}

/// One hit more, right after those that are not older, leaves them so.
proof fn lemma_still_in_order(
    all: Seq<Hit>,
    places: Seq<(int, int)>,
    place: int,
    hit: Hit,
    at: (int, int),
)
    requires
        places.len() == all.len(),
        spec_in_order(all, places),
        0 <= place <= all.len(),
        !spec_lists(all, hit.message),
        forall|k: int| 0 <= k < places.len() ==> spec_sooner(#[trigger] places[k], at),
        place > 0 ==> all[place - 1].time >= hit.time,
        forall|k: int| place <= k < all.len() ==> (#[trigger] all[k]).time < hit.time,
    ensures
        spec_in_order(all.insert(place, hit), places.insert(place, at)),
{
    let more = all.insert(place, hit);
    let there = places.insert(place, at);
    assert forall|j: int, k: int| 0 <= j < k < more.len() implies (#[trigger] more[j]).message != (
    #[trigger] more[k]).message && (more[j].time > more[k].time || more[j].time == more[k].time
        && spec_sooner(there[j], there[k])) by {
        let from = if j < place {
            j
        } else {
            j - 1
        };
        let to = if k < place {
            k
        } else {
            k - 1
        };
        if j == place {
            assert(more[k] == all[to]);
        } else if k == place {
            assert(more[j] == all[j]);
            assert(there[j] == places[j]);
            if j < place - 1 {
                assert(all[j].time >= all[place - 1].time);
            }
        } else {
            assert(more[j] == all[from] && more[k] == all[to]);
            assert(there[j] == places[from] && there[k] == places[to]);
        }
    }
}

/// A message that the list lacks goes right after those that are not older.
proof fn lemma_new(
    lists: Seq<Vec<Hit>>,
    all: Seq<Hit>,
    places: Seq<(int, int)>,
    at: (int, int),
    place: int,
)
    requires
        spec_joined_to(lists, all, places, at),
        spec_at(lists, at.0, at.1),
        !spec_lists(all, lists[at.0]@[at.1].message),
        0 <= place <= all.len(),
        place > 0 ==> all[place - 1].time >= lists[at.0]@[at.1].time,
        forall|k: int|
            place <= k < all.len() ==> (#[trigger] all[k]).time < lists[at.0]@[at.1].time,
    ensures
        spec_joined_to(
            lists,
            all.insert(place, lists[at.0]@[at.1]),
            places.insert(place, at),
            (at.0, at.1 + 1),
        ),
{
    let hit = lists[at.0]@[at.1];
    let more = all.insert(place, hit);
    let there = places.insert(place, at);
    let to = (at.0, at.1 + 1);
    lemma_first_here(lists, all, places, at);
    lemma_one_more(all, place, hit);
    assert forall|k: int| 0 <= k < places.len() implies spec_sooner(#[trigger] places[k], at) by {
        assert(spec_stands_first(lists, all[k].message, places[k]));
    }
    lemma_still_in_order(all, places, place, hit, at);
    assert forall|k: int| 0 <= k < more.len() implies spec_stands_first(
        lists,
        (#[trigger] more[k]).message,
        there[k],
    ) && lists[there[k].0]@[there[k].1] == more[k] && spec_sooner(there[k], to) by {
        if k < place {
            assert(more[k] == all[k] && there[k] == places[k]);
        } else if k > place {
            assert(more[k] == all[k - 1] && there[k] == places[k - 1]);
        }
    }
}

/// The places before the end of a list are those before the next one.
proof fn lemma_next_list(lists: Seq<Vec<Hit>>, all: Seq<Hit>, places: Seq<(int, int)>, i: int)
    requires
        0 <= i < lists.len(),
        spec_joined_to(lists, all, places, (i, lists[i]@.len() as int)),
    ensures
        spec_joined_to(lists, all, places, (i + 1, 0)),
{
}

/// A message stands first at one place alone.
proof fn lemma_one_first(lists: Seq<Vec<Hit>>, message: u64, one: (int, int), other: (int, int))
    requires
        spec_stands_first(lists, message, one),
        spec_stands_first(lists, message, other),
    ensures
        one == other,
{
    if spec_sooner(one, other) {
        assert(spec_at(lists, one.0, one.1));
    } else if spec_sooner(other, one) {
        assert(spec_at(lists, other.0, other.1));
    }
}

/// What [`joined`] says of the whole of the lists.
proof fn lemma_joined(lists: Seq<Vec<Hit>>, all: Seq<Hit>, places: Seq<(int, int)>)
    requires
        spec_joined_to(lists, all, places, (lists.len() as int, 0)),
    ensures
        spec_joined(lists, all),
        lists.len() == 1 && (forall|j: int, k: int|
            0 <= j < k < lists[0]@.len() ==> (#[trigger] lists[0]@[j]).time >= (
            #[trigger] lists[0]@[k]).time && lists[0]@[j].message != lists[0]@[k].message) ==> all
            == lists[0]@,
{
    assert forall|k: int| 0 <= k < all.len() implies spec_is_first(lists, #[trigger] all[k]) by {
        assert(spec_stands_first(lists, all[k].message, places[k]));
    }
    assert forall|j: int, k: int| 0 <= j < k < all.len() implies {
        ||| (#[trigger] all[j]).time > (#[trigger] all[k]).time
        ||| all[j].time == all[k].time && forall|one: (int, int), other: (int, int)| #[trigger]
            spec_stands_first(lists, all[j].message, one) && #[trigger] spec_stands_first(
                lists,
                all[k].message,
                other,
            ) ==> spec_sooner(one, other)
    } by {
        if all[j].time <= all[k].time {
            assert forall|one: (int, int), other: (int, int)| #[trigger]
                spec_stands_first(lists, all[j].message, one) && #[trigger] spec_stands_first(
                    lists,
                    all[k].message,
                    other,
                ) implies spec_sooner(one, other) by {
                lemma_one_first(lists, all[j].message, one, places[j]);
                lemma_one_first(lists, all[k].message, other, places[k]);
            }
        }
    }
    if lists.len() == 1 && forall|j: int, k: int|
        0 <= j < k < lists[0]@.len() ==> (#[trigger] lists[0]@[j]).time >= (
        #[trigger] lists[0]@[k]).time && lists[0]@[j].message != lists[0]@[k].message {
        lemma_one_list(lists, all, places, all.len() as int);
        let list = lists[0]@;
        if all.len() < list.len() {
            let m = all.len() as int;
            assert(spec_at(lists, 0, m));
            assert(spec_lists(all, list[m].message));
            let k = choose|k: int|
                0 <= k < all.len() && (#[trigger] all[k]).message == list[m].message;
            assert(places[k] == (0int, k));
            assert(lists[0]@[k].message != lists[0]@[m].message);
        }
        assert(all.len() <= list.len()) by {
            if all.len() > 0 {
                assert(places[all.len() - 1] == (0int, all.len() - 1));
            }
        }
        assert forall|k: int| 0 <= k < all.len() implies all[k] == list[k] by {
            assert(places[k] == (0int, k));
        }
        assert(all =~= list);
    }
}

/// The first hits made of one list that is in order are its own first.
proof fn lemma_one_list(lists: Seq<Vec<Hit>>, all: Seq<Hit>, places: Seq<(int, int)>, count: int)
    requires
        lists.len() == 1,
        spec_joined_to(lists, all, places, (1, 0)),
        forall|j: int, k: int|
            0 <= j < k < lists[0]@.len() ==> (#[trigger] lists[0]@[j]).time >= (
            #[trigger] lists[0]@[k]).time && lists[0]@[j].message != lists[0]@[k].message,
        0 <= count <= all.len(),
    ensures
        forall|k: int|
            0 <= k < count ==> #[trigger] places[k] == (0int, k) && k < lists[0]@.len() && all[k]
                == lists[0]@[k],
    decreases count,
{
    if count > 0 {
        let list = lists[0]@;
        let k = count - 1;
        lemma_one_list(lists, all, places, k);
        let at = places[k].1;
        assert(spec_stands_first(lists, all[k].message, places[k]));
        assert(spec_at(lists, places[k].0, at));
        assert(places[k].0 == 0);
        if at < k {
            assert(places[at] == (0int, at));
            assert(all[at].message != all[k].message);
        }
        if at > k {
            // What stands at `k` in the list has to stand after `k` in all.
            assert(spec_at(lists, 0, k));
            assert(spec_lists(all, list[k].message));
            let m = choose|m: int|
                0 <= m < all.len() && (#[trigger] all[m]).message == list[k].message;
            if m < k {
                assert(all[m] == list[m]);
            }
            if m == k {
                assert(all[k] == list[at]);
            }
            assert(m > k);
            assert(spec_stands_first(lists, list[k].message, (0int, k)));
            lemma_one_first(lists, all[m].message, places[m], (0int, k));
            assert(all[k].time >= all[m].time);
        }
    }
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
    assert(spec_at(lists, 0, 0) && spec_at(lists, 0, 1) && spec_at(lists, 1, 0));
    assert forall|k: int| 0 <= k < all.len() implies (#[trigger] all[k]) == spec_hit(9, 1) || all[k]
        == spec_hit(7, 3) || all[k] == spec_hit(5, 2) by {
        assert(spec_is_first(lists, all[k]));
    }
    let a = choose|k: int| 0 <= k < all.len() && (#[trigger] all[k]).message == 1;
    let b = choose|k: int| 0 <= k < all.len() && (#[trigger] all[k]).message == 3;
    let c = choose|k: int| 0 <= k < all.len() && (#[trigger] all[k]).message == 2;
    assert(all[a] == spec_hit(9, 1) && all[b] == spec_hit(7, 3) && all[c] == spec_hit(5, 2));
    assert(a < b < c);
    if all.len() > 3 {
        assert(all[0].message != all[1].message && all[0].message != all[2].message
            && all[0].message != all[3].message && all[1].message != all[2].message
            && all[1].message != all[3].message && all[2].message != all[3].message);
    }
    assert(all =~= seq![spec_hit(9, 1), spec_hit(7, 3), spec_hit(5, 2)]);
}

} // verus!
