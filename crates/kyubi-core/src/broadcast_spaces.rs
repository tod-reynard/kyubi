// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rooms a space keeps out of messages to several rooms: every room it
//! lists, and every room listed by the spaces it lists, also one that does not
//! name the space as its parent (D237).
//!
//! Component 49 of [verification.md](../../../docs/verification.md), "Sending
//! to several rooms", property BR-21. The rest of the component is
//! [`crate::broadcast`]'s. For each room an account has joined, the shell
//!
//! - reads `writing.several_rooms.keep_out` as every setting of a room is read, which knows
//!   only the spaces the room names as its parents;
//! - asks [`read_with_spaces`] what that read comes to with the spaces that list
//!   the room;
//! - gives the answer's [`WithSpaces::read`] to [`crate::broadcast::keeps_out`],
//!   and tells the window of it, in place of the first read.
//!
//! Rooms and spaces are the shell's numbers for them, one account's at a time:
//! never a Matrix identifier.
use crate::send::PrivacyRead;
use vstd::prelude::*;

verus! {

/// BR-21. Whether a space lists a room, or another space, as its child.
pub closed spec fn spec_lists_child(listings: Seq<Listing>, space: u64, child: u64) -> bool {
    listings.contains(Listing { space, child })
}

/// BR-21. Whether a space itself keeps out what is in it. Of several entries for
/// the space, one that says so is enough.
pub closed spec fn spec_says_keep_out(says: Seq<SpaceSays>, space: u64) -> bool {
    says.contains(SpaceSays { space, keep_out: true })
}

/// BR-21. Whether a space has no value of its own, neither on nor off.
pub closed spec fn spec_says_nothing(says: Seq<SpaceSays>, space: u64) -> bool {
    forall|i: int| 0 <= i < says.len() ==> (#[trigger] says[i]).space != space
}

/// BR-21. One step of a way up: what stands at `i` is listed by what comes next.
pub closed spec fn spec_step_up(listings: Seq<Listing>, way: Seq<u64>, i: int) -> bool {
    spec_lists_child(listings, way[i + 1], way[i])
}

/// BR-21. Whether `way` leads up from a room to a space that keeps it out: it
/// starts at the room, each entry is listed by the next, the last one says that
/// it keeps out what is in it, and the spaces between the two say nothing.
pub closed spec fn spec_way_up(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    way: Seq<u64>,
) -> bool {
    &&& way.len() >= 2
    &&& way[0] == room
    &&& forall|i: int| 0 <= i < way.len() - 1 ==> #[trigger] spec_step_up(listings, way, i)
    &&& forall|i: int| 1 <= i < way.len() - 1 ==> spec_says_nothing(says, #[trigger] way[i])
    &&& spec_says_keep_out(says, way[way.len() - 1])
}

/// BR-21. Whether some space keeps a room out: there is a way up to one.
pub closed spec fn spec_kept_out_by_a_space(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
) -> bool {
    exists|way: Seq<u64>| #[trigger] spec_way_up(listings, says, room, way)
}

/// A way up from a room to `to`, over spaces that all say nothing. The room by
/// itself is one.
spec fn spec_silent_way(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    way: Seq<u64>,
    to: u64,
) -> bool {
    &&& way.len() >= 1
    &&& way[0] == room
    &&& way[way.len() - 1] == to
    &&& forall|i: int| 0 <= i < way.len() - 1 ==> #[trigger] spec_step_up(listings, way, i)
    &&& forall|i: int| 1 <= i < way.len() ==> spec_says_nothing(says, #[trigger] way[i])
}

/// Whether some silent way leads up from a room to `to`.
spec fn spec_reached(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64, to: u64) -> bool {
    exists|way: Seq<u64>| #[trigger] spec_silent_way(listings, says, room, way, to)
}

/// Whether a space needs no further look: it does not keep out, and it is either
/// among those reached or has a value that ends the way.
spec fn spec_passed(says: Seq<SpaceSays>, reached: Seq<u64>, space: u64) -> bool {
    !spec_says_keep_out(says, space) && (reached.contains(space) || !spec_says_nothing(says, space))
}

/// Whether, of the first `n` listings, each that lists `child` names a space that
/// needs no further look.
spec fn spec_looked_up(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    reached: Seq<u64>,
    child: u64,
    n: int,
) -> bool {
    forall|i: int|
        0 <= i < n && (#[trigger] listings[i]).child == child ==> spec_passed(
            says,
            reached,
            listings[i].space,
        )
}

/// Whether a number is the room, or a space that lists something.
spec fn spec_room_or_lister(listings: Seq<Listing>, room: u64, one: u64) -> bool {
    one == room || exists|i: int| 0 <= i < listings.len() && (#[trigger] listings[i]).space == one
}

/// That a joined space lists a room, or another space, as its child.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Listing {
    /// The space.
    pub space: u64,
    /// What it lists.
    pub child: u64,
}

/// What a joined space's own value of `writing.several_rooms.keep_out` is. A space without
/// one has no entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceSays {
    /// The space.
    pub space: u64,
    /// Whether the value keeps out what is in the space.
    pub keep_out: bool,
}

/// What reading `writing.several_rooms.keep_out` for a room comes to, once the spaces that
/// list the room are counted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WithSpaces {
    /// What [`crate::broadcast::keeps_out`] is asked with.
    pub read: PrivacyRead,
    /// It is a space that lists the room, or one above it, that keeps the room
    /// out, where the room's own read would not have.
    pub by_space: bool,
}

/// BR-21. What a space's own value says, if it has one. Of several, one that keeps
/// out counts.
fn word_of(says: &[SpaceSays], space: u64) -> (word: Option<bool>)
    ensures
        word == Some(true) <==> spec_says_keep_out(says@, space),
        word is None <==> spec_says_nothing(says@, space),
{
    let mut word = None;
    let mut at: usize = 0;
    while at < says.len()
        invariant
            at <= says@.len(),
            word != Some(true),
            word is None <==> forall|j: int| 0 <= j < at ==> (#[trigger] says@[j]).space != space,
            forall|j: int|
                0 <= j < at && (#[trigger] says@[j]).space == space ==> !says@[j].keep_out,
        decreases says.len() - at,
    {
        let one = says[at];
        if one.space == space {
            if one.keep_out {
                proof {
                    assert(says@[at as int] == SpaceSays { space, keep_out: true });
                }
                return Some(true);
            }
            word = Some(false);
        }
        at += 1;
    }
    word
}

/// Whether any space keeps out what is in it.
fn any_keeps_out(says: &[SpaceSays]) -> (any: bool)
    ensures
        any <==> exists|j: int| 0 <= j < says@.len() && (#[trigger] says@[j]).keep_out,
{
    let mut at: usize = 0;
    while at < says.len()
        invariant
            at <= says@.len(),
            forall|j: int| 0 <= j < at ==> !(#[trigger] says@[j]).keep_out,
        decreases says.len() - at,
    {
        if says[at].keep_out {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a number is among some.
fn among(numbers: &[u64], one: u64) -> (found: bool)
    ensures
        found == numbers@.contains(one),
{
    let mut at: usize = 0;
    while at < numbers.len()
        invariant
            at <= numbers@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] numbers@[k] != one,
        decreases numbers.len() - at,
    {
        if numbers[at] == one {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-21. Whether some space keeps a room out. Goes up from the room, through each
/// space without a value once, so spaces that list each other end it too.
fn kept_out_by_a_space(listings: &[Listing], says: &[SpaceSays], room: u64) -> (kept: bool)
    ensures
        kept == spec_kept_out_by_a_space(listings@, says@, room),
{
    if !any_keeps_out(says) {
        proof {
            lemma_no_space_keeps_out(listings@, says@, room);
        }
        return false;
    }
    let mut reached: Vec<u64> = Vec::new();
    reached.push(room);
    proof {
        lemma_the_room_is_reached(listings@, says@, room);
    }
    let mut next: usize = 0;
    while next < reached.len()
        invariant
            next <= reached@.len(),
            reached@.len() >= 1,
            reached@[0] == room,
            reached@.no_duplicates(),
            reached@.len() <= listings@.len() + 1,
            forall|k: int|
                0 <= k < reached@.len() ==> spec_room_or_lister(
                    listings@,
                    room,
                    #[trigger] reached@[k],
                ),
            forall|k: int|
                0 <= k < reached@.len() ==> spec_reached(
                    listings@,
                    says@,
                    room,
                    #[trigger] reached@[k],
                ),
            forall|k: int|
                0 <= k < next ==> spec_looked_up(
                    listings@,
                    says@,
                    reached@,
                    #[trigger] reached@[k],
                    listings@.len() as int,
                ),
        decreases listings@.len() + 1 - next,
    {
        let child = reached[next];
        let mut at: usize = 0;
        while at < listings.len()
            invariant
                at <= listings@.len(),
                next < reached@.len(),
                child == reached@[next as int],
                reached@[0] == room,
                reached@.no_duplicates(),
                reached@.len() <= listings@.len() + 1,
                forall|k: int|
                    0 <= k < reached@.len() ==> spec_room_or_lister(
                        listings@,
                        room,
                        #[trigger] reached@[k],
                    ),
                forall|k: int|
                    0 <= k < reached@.len() ==> spec_reached(
                        listings@,
                        says@,
                        room,
                        #[trigger] reached@[k],
                    ),
                forall|k: int|
                    0 <= k < next ==> spec_looked_up(
                        listings@,
                        says@,
                        reached@,
                        #[trigger] reached@[k],
                        listings@.len() as int,
                    ),
                spec_looked_up(listings@, says@, reached@, child, at as int),
            decreases listings.len() - at,
        {
            let listing = listings[at];
            if listing.child == child {
                let space = listing.space;
                proof {
                    assert(listings@[at as int] == Listing { space, child });
                    assert(spec_lists_child(listings@, space, child));
                    lemma_one_space_further(listings@, says@, room, child, space);
                }
                match word_of(says, space) {
                    Some(true) => return true,
                    Some(false) => {},
                    None => {
                        if !among(reached.as_slice(), space) {
                            let ghost before = reached@;
                            let ghost more = before.push(space);
                            proof {
                                lemma_reaching_one_more(listings@, says@, before, space);
                                assert(spec_room_or_lister(listings@, room, space));
                                assert forall|k: int| 0 <= k < more.len() implies {
                                    &&& spec_room_or_lister(listings@, room, #[trigger] more[k])
                                    &&& spec_reached(listings@, says@, room, more[k])
                                } by {
                                    if k < before.len() {
                                        assert(more[k] == before[k]);
                                    }
                                }
                                assert forall|k: int| 0 <= k < next implies spec_looked_up(
                                    listings@,
                                    says@,
                                    more,
                                    #[trigger] more[k],
                                    listings@.len() as int,
                                ) by {
                                    assert(more[k] == before[k]);
                                }
                                lemma_no_more_than_the_listers(listings@, room, more);
                                assert(more[before.len() as int] == space);
                            }
                            reached.push(space);
                        }
                    },
                }
                assert(spec_passed(says@, reached@, space));
            }
            at += 1;
        }
        next += 1;
    }
    proof {
        lemma_all_looked_up(listings@, says@, room, reached@);
    }
    false
}

/// Says what reading `writing.several_rooms.keep_out` for a room comes to with the spaces the
/// room is in. `read` is what reading the room's setting gave, and `own` whether
/// the room itself, or a policy, sets it.
///
/// - BR-21: a value of the room's own, one that keeps it out, a read that failed
///   and one without settings stand. A room whose value is off by anything wider
///   is kept out exactly when a way leads up from it, from each space to one that
///   lists it, to a space that keeps out what is in it, past spaces that have no
///   value of their own.
/// - BR-12: the function has no precondition and never panics.
pub fn read_with_spaces(
    read: PrivacyRead,
    own: bool,
    listings: &[Listing],
    says: &[SpaceSays],
    room: u64,
) -> (answer: WithSpaces)
    ensures
        answer.by_space <==> !own && read == PrivacyRead::Value(false) && spec_kept_out_by_a_space(
            listings@,
            says@,
            room,
        ),
        answer.by_space ==> answer.read == PrivacyRead::Value(true),
        !answer.by_space ==> answer.read == read,
        // BR-21. What stands, in the values.
        own || read != PrivacyRead::Value(false) ==> answer.read == read && !answer.by_space,
        // BR-21. A read is never loosened: all that changes is off to on.
        answer.read == read || read == PrivacyRead::Value(false) && answer.read
            == PrivacyRead::Value(true),
        // BR-21. Where no space keeps anything out, or none lists the room, the
        // read stands.
        (forall|j: int| 0 <= j < says@.len() ==> !(#[trigger] says@[j]).keep_out) ==> answer.read
            == read && !answer.by_space,
        (forall|i: int| 0 <= i < listings@.len() ==> (#[trigger] listings@[i]).child != room)
            ==> answer.read == read && !answer.by_space,
        // BR-21. A space that lists the room and says so keeps it out, whatever
        // else is said of it and of the other spaces.
        forall|i: int, j: int|
            #![trigger listings@[i], says@[j]]
            !own && read == PrivacyRead::Value(false) && 0 <= i < listings@.len() && 0 <= j
                < says@.len() && listings@[i].child == room && says@[j].space == listings@[i].space
                && says@[j].keep_out ==> answer.by_space && answer.read == PrivacyRead::Value(true),
{
    proof {
        lemma_kept_out_in_the_entries(listings@, says@, room);
    }
    if !own && matches!(read, PrivacyRead::Value(false)) && kept_out_by_a_space(
        listings,
        says,
        room,
    ) {
        return WithSpaces { read: PrivacyRead::Value(true), by_space: true };
    }
    WithSpaces { read, by_space: false }
}

/// The room by itself is a silent way.
proof fn lemma_the_room_is_reached(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    ensures
        spec_reached(listings, says, room, room),
{
    let way = Seq::<u64>::empty().push(room);
    assert(spec_silent_way(listings, says, room, way, room));
}

/// A silent way goes on to a space that lists where it ends: to the end, where
/// that space keeps out, and as a silent way, where it says nothing.
proof fn lemma_one_space_further(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    child: u64,
    space: u64,
)
    requires
        spec_reached(listings, says, room, child),
        spec_lists_child(listings, space, child),
    ensures
        spec_says_keep_out(says, space) ==> spec_kept_out_by_a_space(listings, says, room),
        spec_says_nothing(says, space) ==> spec_reached(listings, says, room, space),
{
    let way = choose|way: Seq<u64>| #[trigger] spec_silent_way(listings, says, room, way, child);
    let on = way.push(space);
    assert(on[0] == room);
    assert(on[on.len() - 1] == space);
    assert forall|i: int| 0 <= i < on.len() - 1 implies #[trigger] spec_step_up(
        listings,
        on,
        i,
    ) by {
        if i < way.len() - 1 {
            assert(spec_step_up(listings, way, i));
            assert(on[i] == way[i] && on[i + 1] == way[i + 1]);
        } else {
            assert(on[i] == child && on[i + 1] == space);
        }
    }
    assert forall|i: int| 1 <= i < way.len() implies spec_says_nothing(says, #[trigger] on[i]) by {
        assert(on[i] == way[i]);
    }
    if spec_says_keep_out(says, space) {
        assert(spec_way_up(listings, says, room, on));
    }
    if spec_says_nothing(says, space) {
        assert(spec_silent_way(listings, says, room, on, space));
    }
}

/// Reaching one more space leaves what was looked up looked up.
proof fn lemma_reaching_one_more(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    reached: Seq<u64>,
    space: u64,
)
    ensures
        forall|child: u64, n: int| #[trigger]
            spec_looked_up(listings, says, reached, child, n) ==> spec_looked_up(
                listings,
                says,
                reached.push(space),
                child,
                n,
            ),
{
    let more = reached.push(space);
    assert forall|one: u64| reached.contains(one) implies #[trigger] more.contains(one) by {
        let k = choose|k: int| 0 <= k < reached.len() && reached[k] == one;
        assert(more[k] == one);
    }
    assert forall|child: u64, n: int| #[trigger]
        spec_looked_up(listings, says, reached, child, n) implies spec_looked_up(
        listings,
        says,
        more,
        child,
        n,
    ) by {
        assert forall|i: int|
            0 <= i < n && (#[trigger] listings[i]).child == child implies spec_passed(
            says,
            more,
            listings[i].space,
        ) by {
            assert(spec_passed(says, reached, listings[i].space));
        }
    }
}

/// The spaces reached are no more than the listings, and the room one more.
proof fn lemma_no_more_than_the_listers(listings: Seq<Listing>, room: u64, reached: Seq<u64>)
    requires
        reached.no_duplicates(),
        forall|k: int|
            0 <= k < reached.len() ==> spec_room_or_lister(listings, room, #[trigger] reached[k]),
    ensures
        reached.len() <= listings.len() + 1,
{
    let known = Seq::new(
        (listings.len() + 1) as nat,
        |i: int|
            if i < listings.len() {
                listings[i].space
            } else {
                room
            },
    );
    assert forall|one: u64| #[trigger]
        reached.to_set().contains(one) implies known.to_set().contains(one) by {
        reached.to_set_ensures();
        known.to_set_ensures();
        let k = choose|k: int| 0 <= k < reached.len() && reached[k] == one;
        assert(spec_room_or_lister(listings, room, reached[k]));
        if one == room {
            assert(known[listings.len() as int] == one);
        } else {
            let i = choose|i: int| 0 <= i < listings.len() && (#[trigger] listings[i]).space == one;
            assert(known[i] == one);
        }
    }
    reached.unique_seq_to_set();
    known.lemma_cardinality_of_set();
    vstd::set_lib::lemma_len_subset(reached.to_set(), known.to_set());
}

/// Once every space reached is looked up, no space keeps the room out.
proof fn lemma_all_looked_up(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    reached: Seq<u64>,
)
    requires
        reached.len() >= 1,
        reached[0] == room,
        forall|k: int|
            0 <= k < reached.len() ==> spec_looked_up(
                listings,
                says,
                reached,
                #[trigger] reached[k],
                listings.len() as int,
            ),
    ensures
        !spec_kept_out_by_a_space(listings, says, room),
{
    let within = ISet::new(|one: u64| reached.contains(one));
    assert(reached.contains(room));
    assert forall|i: int|
        0 <= i < listings.len() && within.contains((#[trigger] listings[i]).child) implies {
        &&& forall|j: int|
            0 <= j < says.len() && (#[trigger] says[j]).space == listings[i].space
                ==> !says[j].keep_out
        &&& within.contains(listings[i].space) || exists|j: int|
            0 <= j < says.len() && (#[trigger] says[j]).space == listings[i].space
    } by {
        let space = listings[i].space;
        let k = choose|k: int| 0 <= k < reached.len() && reached[k] == listings[i].child;
        assert(spec_looked_up(listings, says, reached, reached[k], listings.len() as int));
        assert(spec_passed(says, reached, space));
        assert forall|j: int|
            0 <= j < says.len() && (#[trigger] says[j]).space
                == space implies !says[j].keep_out by {
            if says[j].keep_out {
                assert(says[j] == SpaceSays { space, keep_out: true });
                assert(says.contains(says[j]));
            }
        }
    }
    lemma_br21_no_way_leads_out_of(listings, says, room, within);
}

/// Where no space keeps anything out, no way ends at one that does.
proof fn lemma_no_space_keeps_out(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    requires
        forall|j: int| 0 <= j < says.len() ==> !(#[trigger] says[j]).keep_out,
    ensures
        !spec_kept_out_by_a_space(listings, says, room),
{
    if spec_kept_out_by_a_space(listings, says, room) {
        let way = choose|way: Seq<u64>| #[trigger] spec_way_up(listings, says, room, way);
        let last = SpaceSays { space: way[way.len() - 1], keep_out: true };
        assert(says.contains(last));
        let j = choose|j: int| 0 <= j < says.len() && says[j] == last;
        assert(says[j].keep_out);
    }
}

/// A space that lists a room and keeps it out, each by its entry.
proof fn lemma_kept_out_by_its_lister(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    i: int,
    j: int,
)
    requires
        0 <= i < listings.len(),
        0 <= j < says.len(),
        listings[i].child == room,
        says[j].space == listings[i].space,
        says[j].keep_out,
    ensures
        spec_kept_out_by_a_space(listings, says, room),
{
    assert(says[j] == SpaceSays { space: listings[i].space, keep_out: true });
    assert(spec_says_keep_out(says, listings[i].space));
    lemma_br21_one_step_up(listings, says, room);
}

/// A space that lists a room, says nothing and would be kept out itself, by its
/// entry.
proof fn lemma_kept_out_from_above(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64, i: int)
    requires
        0 <= i < listings.len(),
        listings[i].child == room,
        spec_says_nothing(says, listings[i].space),
        spec_kept_out_by_a_space(listings, says, listings[i].space),
    ensures
        spec_kept_out_by_a_space(listings, says, room),
{
    lemma_br21_one_step_up(listings, says, room);
}

/// What the clauses of [`read_with_spaces`] say in the entries' own values.
proof fn lemma_kept_out_in_the_entries(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    ensures
        (forall|j: int| 0 <= j < says.len() ==> !(#[trigger] says[j]).keep_out)
            ==> !spec_kept_out_by_a_space(listings, says, room),
        (forall|i: int| 0 <= i < listings.len() ==> (#[trigger] listings[i]).child != room)
            ==> !spec_kept_out_by_a_space(listings, says, room),
        forall|i: int, j: int|
            #![trigger listings[i], says[j]]
            0 <= i < listings.len() && 0 <= j < says.len() && listings[i].child == room
                && says[j].space == listings[i].space && says[j].keep_out
                ==> spec_kept_out_by_a_space(listings, says, room),
{
    if forall|j: int| 0 <= j < says.len() ==> !(#[trigger] says[j]).keep_out {
        lemma_no_space_keeps_out(listings, says, room);
    }
    lemma_br21_one_step_up(listings, says, room);
    assert forall|i: int, j: int|
        #![trigger listings[i], says[j]]
        0 <= i < listings.len() && 0 <= j < says.len() && listings[i].child == room && says[j].space
            == listings[i].space && says[j].keep_out implies spec_kept_out_by_a_space(
        listings,
        says,
        room,
    ) by {
        lemma_kept_out_by_its_lister(listings, says, room, i, j);
    }
}

/// Where no space that lists anything says on, nothing is kept out.
proof fn lemma_no_lister_keeps_out(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    requires
        forall|i: int, j: int|
            #![trigger listings[i], says[j]]
            0 <= i < listings.len() && 0 <= j < says.len() && says[j].space == listings[i].space
                ==> !says[j].keep_out,
    ensures
        !spec_kept_out_by_a_space(listings, says, room),
{
    lemma_br21_no_way_leads_out_of(listings, says, room, ISet::full());
}

/// Where every space that lists the room says off, and none on, it is let in.
proof fn lemma_every_lister_says_off(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    requires
        forall|i: int|
            0 <= i < listings.len() && (#[trigger] listings[i]).child == room
                ==> !spec_says_keep_out(says, listings[i].space) && !spec_says_nothing(
                says,
                listings[i].space,
            ),
    ensures
        !spec_kept_out_by_a_space(listings, says, room),
{
    lemma_br21_one_step_up(listings, says, room);
}

/// Every entry of a way up but the last stands in a set such as
/// [`lemma_br21_no_way_leads_out_of`] asks for.
proof fn lemma_a_way_stays_within(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    within: ISet<u64>,
    way: Seq<u64>,
    at: int,
)
    requires
        within.contains(room),
        forall|i: int|
            0 <= i < listings.len() && within.contains((#[trigger] listings[i]).child) ==> (
            within.contains(listings[i].space) || exists|j: int|
                0 <= j < says.len() && (#[trigger] says[j]).space == listings[i].space),
        spec_way_up(listings, says, room, way),
        0 <= at < way.len() - 1,
    ensures
        within.contains(way[at]),
    decreases at,
{
    if at > 0 {
        lemma_a_way_stays_within(listings, says, room, within, way, at - 1);
        assert(spec_step_up(listings, way, at - 1));
        let step = Listing { space: way[at], child: way[at - 1] };
        assert(listings.contains(step));
        let i = choose|i: int| 0 <= i < listings.len() && listings[i] == step;
        assert(within.contains(listings[i].child));
        assert(spec_says_nothing(says, way[at]));
    }
}

/// BR-21 in values, from D237's own cases. The room is 1 and 2 is another room;
/// 10 and 11 are spaces that may list it, and 20 is one that may list these.
pub proof fn lemma_br21_spaces_in_values()
    ensures
        ({
            let near = Listing { space: 10, child: 1 };
            let beside = Listing { space: 11, child: 1 };
            let above_near = Listing { space: 20, child: 10 };
            let above_beside = Listing { space: 20, child: 11 };
            let near_on = SpaceSays { space: 10, keep_out: true };
            let near_off = SpaceSays { space: 10, keep_out: false };
            let beside_off = SpaceSays { space: 11, keep_out: false };
            let above_on = SpaceSays { space: 20, keep_out: true };
            let above_off = SpaceSays { space: 20, keep_out: false };
            // A space that lists the room.
            &&& spec_kept_out_by_a_space(seq![near], seq![near_on], 1)
            &&& !spec_kept_out_by_a_space(seq![near], seq![near_off], 1)
            &&& !spec_kept_out_by_a_space(
                seq![near],
                seq![],
                1,
            )
            // One that lists the space that lists it.
            &&& spec_kept_out_by_a_space(seq![near, above_near], seq![above_on], 1)
            &&& spec_kept_out_by_a_space(
                seq![above_near, near],
                seq![above_on],
                1,
            )
            // The nearer space decides, whichever it says.
            &&& !spec_kept_out_by_a_space(seq![near, above_near], seq![above_on, near_off], 1)
            &&& spec_kept_out_by_a_space(
                seq![near, above_near],
                seq![above_off, near_on],
                1,
            )
            // Off ends the way through that space, and not through another one.
            &&& spec_kept_out_by_a_space(
                seq![near, above_near, beside, above_beside],
                seq![near_off, above_on],
                1,
            )
            &&& !spec_kept_out_by_a_space(
                seq![near, above_near, beside, above_beside],
                seq![near_off, above_on, beside_off],
                1,
            )
            &&& spec_kept_out_by_a_space(
                seq![beside, near],
                seq![beside_off, near_on],
                1,
            )
            // Said twice, on wins, in either order.
            &&& spec_kept_out_by_a_space(seq![near], seq![near_on, near_off], 1)
            &&& spec_kept_out_by_a_space(
                seq![near],
                seq![near_off, near_on],
                1,
            )
            // A space that does not list the room keeps nothing out: one that
            // lists another room, one the room lists, one below a space that does.
            &&& !spec_kept_out_by_a_space(seq![Listing { space: 10, child: 2 }], seq![near_on], 1)
            &&& !spec_kept_out_by_a_space(seq![Listing { space: 1, child: 10 }], seq![near_on], 1)
            &&& !spec_kept_out_by_a_space(
                seq![beside, Listing { space: 11, child: 10 }],
                seq![near_on],
                1,
            )
            // Spaces that list each other: a way out of the circle counts.
            &&& !spec_kept_out_by_a_space(
                seq![near, above_near, Listing { space: 10, child: 20 }],
                seq![SpaceSays { space: 11, keep_out: true }],
                1,
            )
            &&& spec_kept_out_by_a_space(
                seq![
                    near,
                    above_near,
                    Listing { space: 10, child: 20 },
                    above_beside,
                    Listing { space: 11, child: 20 },
                ],
                seq![SpaceSays { space: 11, keep_out: true }],
                1,
            )
            // What is said of the room itself is no space's word on it.
            &&& spec_kept_out_by_a_space(
                seq![near],
                seq![SpaceSays { space: 1, keep_out: false }, near_on],
                1,
            )
            &&& !spec_kept_out_by_a_space(
                seq![near],
                seq![SpaceSays { space: 1, keep_out: true }],
                1,
            )
        }),
{
    hide(spec_kept_out_by_a_space);
    let near = Listing { space: 10, child: 1 };
    let beside = Listing { space: 11, child: 1 };
    let above_near = Listing { space: 20, child: 10 };
    let above_beside = Listing { space: 20, child: 11 };
    let near_on = SpaceSays { space: 10, keep_out: true };
    let near_off = SpaceSays { space: 10, keep_out: false };
    let beside_off = SpaceSays { space: 11, keep_out: false };
    let above_on = SpaceSays { space: 20, keep_out: true };
    let above_off = SpaceSays { space: 20, keep_out: false };
    assert(spec_kept_out_by_a_space(seq![near], seq![near_on], 1)) by {
        let listings = seq![near];
        let says = seq![near_on];
        lemma_kept_out_by_its_lister(listings, says, 1, 0, 0);
    }
    assert(!spec_kept_out_by_a_space(seq![near], seq![near_off], 1)) by {
        let listings = seq![near];
        let says = seq![near_off];
        lemma_no_lister_keeps_out(listings, says, 1);
    }
    assert(!spec_kept_out_by_a_space(seq![near], seq![], 1)) by {
        let listings = seq![near];
        let says = seq![];
        lemma_no_lister_keeps_out(listings, says, 1);
    }
    assert(spec_kept_out_by_a_space(seq![near, above_near], seq![above_on], 1)) by {
        let listings = seq![near, above_near];
        let says = seq![above_on];
        lemma_kept_out_by_its_lister(listings, says, 10, 1, 0);
        lemma_kept_out_from_above(listings, says, 1, 0);
    }
    assert(spec_kept_out_by_a_space(seq![above_near, near], seq![above_on], 1)) by {
        let listings = seq![above_near, near];
        let says = seq![above_on];
        lemma_kept_out_by_its_lister(listings, says, 10, 0, 0);
        lemma_kept_out_from_above(listings, says, 1, 1);
    }
    assert(!spec_kept_out_by_a_space(seq![near, above_near], seq![above_on, near_off], 1)) by {
        let listings = seq![near, above_near];
        let says = seq![above_on, near_off];
        assert(says[1].space == 10);
        lemma_every_lister_says_off(listings, says, 1);
    }
    assert(spec_kept_out_by_a_space(seq![near, above_near], seq![above_off, near_on], 1)) by {
        let listings = seq![near, above_near];
        let says = seq![above_off, near_on];
        lemma_kept_out_by_its_lister(listings, says, 1, 0, 1);
    }
    assert(spec_kept_out_by_a_space(
        seq![near, above_near, beside, above_beside],
        seq![near_off, above_on],
        1,
    )) by {
        let listings = seq![near, above_near, beside, above_beside];
        let says = seq![near_off, above_on];
        lemma_kept_out_by_its_lister(listings, says, 11, 3, 1);
        lemma_kept_out_from_above(listings, says, 1, 2);
    }
    assert(!spec_kept_out_by_a_space(
        seq![near, above_near, beside, above_beside],
        seq![near_off, above_on, beside_off],
        1,
    )) by {
        let listings = seq![near, above_near, beside, above_beside];
        let says = seq![near_off, above_on, beside_off];
        assert(says[0].space == 10);
        assert(says[2].space == 11);
        lemma_every_lister_says_off(listings, says, 1);
    }
    assert(spec_kept_out_by_a_space(seq![beside, near], seq![beside_off, near_on], 1)) by {
        let listings = seq![beside, near];
        let says = seq![beside_off, near_on];
        lemma_kept_out_by_its_lister(listings, says, 1, 1, 1);
    }
    assert(spec_kept_out_by_a_space(seq![near], seq![near_on, near_off], 1)) by {
        let listings = seq![near];
        let says = seq![near_on, near_off];
        lemma_kept_out_by_its_lister(listings, says, 1, 0, 0);
    }
    assert(spec_kept_out_by_a_space(seq![near], seq![near_off, near_on], 1)) by {
        let listings = seq![near];
        let says = seq![near_off, near_on];
        lemma_kept_out_by_its_lister(listings, says, 1, 0, 1);
    }
    assert(!spec_kept_out_by_a_space(seq![Listing { space: 10, child: 2 }], seq![near_on], 1)) by {
        let listings = seq![Listing { space: 10, child: 2 }];
        let says = seq![near_on];
        lemma_every_lister_says_off(listings, says, 1);
    }
    assert(!spec_kept_out_by_a_space(seq![Listing { space: 1, child: 10 }], seq![near_on], 1)) by {
        let listings = seq![Listing { space: 1, child: 10 }];
        let says = seq![near_on];
        lemma_every_lister_says_off(listings, says, 1);
    }
    assert(!spec_kept_out_by_a_space(
        seq![beside, Listing { space: 11, child: 10 }],
        seq![near_on],
        1,
    )) by {
        let listings = seq![beside, Listing { space: 11, child: 10 }];
        let says = seq![near_on];
        lemma_no_lister_keeps_out(listings, says, 1);
    }
    assert(!spec_kept_out_by_a_space(
        seq![near, above_near, Listing { space: 10, child: 20 }],
        seq![SpaceSays { space: 11, keep_out: true }],
        1,
    )) by {
        let listings = seq![near, above_near, Listing { space: 10, child: 20 }];
        let says = seq![SpaceSays { space: 11, keep_out: true }];
        lemma_no_lister_keeps_out(listings, says, 1);
    }
    assert(spec_kept_out_by_a_space(
        seq![
            near,
            above_near,
            Listing { space: 10, child: 20 },
            above_beside,
            Listing { space: 11, child: 20 },
        ],
        seq![SpaceSays { space: 11, keep_out: true }],
        1,
    )) by {
        let listings = seq![
            near,
            above_near,
            Listing { space: 10, child: 20 },
            above_beside,
            Listing { space: 11, child: 20 },
        ];
        let says = seq![SpaceSays { space: 11, keep_out: true }];
        lemma_kept_out_by_its_lister(listings, says, 20, 4, 0);
        lemma_kept_out_from_above(listings, says, 10, 1);
        lemma_kept_out_from_above(listings, says, 1, 0);
    }
    assert(spec_kept_out_by_a_space(
        seq![near],
        seq![SpaceSays { space: 1, keep_out: false }, near_on],
        1,
    )) by {
        let listings = seq![near];
        let says = seq![SpaceSays { space: 1, keep_out: false }, near_on];
        lemma_kept_out_by_its_lister(listings, says, 1, 0, 1);
    }
    assert(!spec_kept_out_by_a_space(seq![near], seq![SpaceSays { space: 1, keep_out: true }], 1))
        by {
        let listings = seq![near];
        let says = seq![SpaceSays { space: 1, keep_out: true }];
        lemma_no_lister_keeps_out(listings, says, 1);
    }
}

/// BR-21, one step at a time and without ways: a room is kept out exactly when a
/// space that lists it says so, or says nothing and would be kept out itself.
pub proof fn lemma_br21_one_step_up(listings: Seq<Listing>, says: Seq<SpaceSays>, room: u64)
    ensures
        spec_kept_out_by_a_space(listings, says, room) <==> exists|i: int|
            0 <= i < listings.len() && (#[trigger] listings[i]).child == room && (
            spec_says_keep_out(says, listings[i].space) || spec_says_nothing(
                says,
                listings[i].space,
            ) && spec_kept_out_by_a_space(listings, says, listings[i].space)),
{
    if spec_kept_out_by_a_space(listings, says, room) {
        let way = choose|way: Seq<u64>| #[trigger] spec_way_up(listings, says, room, way);
        let space = way[1];
        assert(spec_step_up(listings, way, 0));
        let step = Listing { space, child: room };
        assert(listings.contains(step));
        let i = choose|i: int| 0 <= i < listings.len() && listings[i] == step;
        if way.len() > 2 {
            let rest = way.skip(1);
            assert(spec_says_nothing(says, way[1]));
            assert forall|k: int| 0 <= k < rest.len() - 1 implies #[trigger] spec_step_up(
                listings,
                rest,
                k,
            ) by {
                assert(spec_step_up(listings, way, k + 1));
                assert(rest[k] == way[k + 1] && rest[k + 1] == way[k + 2]);
            }
            assert forall|k: int| 1 <= k < rest.len() - 1 implies spec_says_nothing(
                says,
                #[trigger] rest[k],
            ) by {
                assert(rest[k] == way[k + 1]);
            }
            assert(rest[rest.len() - 1] == way[way.len() - 1]);
            assert(spec_way_up(listings, says, space, rest));
        }
        assert(listings[i].child == room && listings[i].space == space);
    }
    assert forall|i: int|
        0 <= i < listings.len() && (#[trigger] listings[i]).child == room && (spec_says_keep_out(
            says,
            listings[i].space,
        ) || spec_says_nothing(says, listings[i].space) && spec_kept_out_by_a_space(
            listings,
            says,
            listings[i].space,
        )) implies spec_kept_out_by_a_space(listings, says, room) by {
        let space = listings[i].space;
        assert(listings[i] == Listing { space, child: room });
        assert(spec_lists_child(listings, space, room));
        if spec_says_keep_out(says, space) {
            lemma_the_room_is_reached(listings, says, room);
            lemma_one_space_further(listings, says, room, room, space);
        } else {
            let rest = choose|way: Seq<u64>| #[trigger] spec_way_up(listings, says, space, way);
            let way = Seq::<u64>::empty().push(room) + rest;
            assert(way[0] == room);
            assert(way[way.len() - 1] == rest[rest.len() - 1]);
            assert forall|k: int| 0 <= k < way.len() - 1 implies #[trigger] spec_step_up(
                listings,
                way,
                k,
            ) by {
                assert(way[k + 1] == rest[k]);
                if k > 0 {
                    assert(spec_step_up(listings, rest, k - 1));
                    assert(way[k] == rest[k - 1]);
                }
            }
            assert forall|k: int| 1 <= k < way.len() - 1 implies spec_says_nothing(
                says,
                #[trigger] way[k],
            ) by {
                assert(way[k] == rest[k - 1]);
            }
            assert(spec_way_up(listings, says, room, way));
        }
    }
}

/// BR-21, when a room is let in, in the entries' own values: some set holds the
/// room and, of each room or space in it, every space that lists it, but for
/// those that say off; and none of the spaces that list one of them says on.
/// So neither a circle of spaces nor a way that ends keeps a room out.
pub proof fn lemma_br21_no_way_leads_out_of(
    listings: Seq<Listing>,
    says: Seq<SpaceSays>,
    room: u64,
    within: ISet<u64>,
)
    requires
        within.contains(room),
        forall|i: int|
            0 <= i < listings.len() && within.contains((#[trigger] listings[i]).child) ==> {
                &&& forall|j: int|
                    0 <= j < says.len() && (#[trigger] says[j]).space == listings[i].space
                        ==> !says[j].keep_out
                &&& within.contains(listings[i].space) || exists|j: int|
                    0 <= j < says.len() && (#[trigger] says[j]).space == listings[i].space
            },
    ensures
        !spec_kept_out_by_a_space(listings, says, room),
{
    if spec_kept_out_by_a_space(listings, says, room) {
        let way = choose|way: Seq<u64>| #[trigger] spec_way_up(listings, says, room, way);
        let last = way.len() - 1;
        lemma_a_way_stays_within(listings, says, room, within, way, last - 1);
        assert(spec_step_up(listings, way, last - 1));
        let step = Listing { space: way[last], child: way[last - 1] };
        assert(listings.contains(step));
        let i = choose|i: int| 0 <= i < listings.len() && listings[i] == step;
        assert(within.contains(listings[i].child));
        let word = SpaceSays { space: way[last], keep_out: true };
        assert(says.contains(word));
        let j = choose|j: int| 0 <= j < says.len() && says[j] == word;
        assert(says[j].space == listings[i].space);
    }
}

/// BR-21, what a space's administrators can do (D237): what the spaces list more
/// only keeps more rooms out. Taken both ways it says that the order of the
/// entries, and how often one stands there, change nothing.
pub proof fn lemma_br21_listing_more_lets_no_room_in(
    fewer: Seq<Listing>,
    more: Seq<Listing>,
    says: Seq<SpaceSays>,
    again: Seq<SpaceSays>,
    room: u64,
)
    requires
        forall|listing: Listing| #[trigger] fewer.contains(listing) ==> more.contains(listing),
        forall|one: SpaceSays|
            #![trigger says.contains(one)]
            #![trigger again.contains(one)]
            says.contains(one) <==> again.contains(one),
    ensures
        spec_kept_out_by_a_space(fewer, says, room) ==> spec_kept_out_by_a_space(more, again, room),
{
    if spec_kept_out_by_a_space(fewer, says, room) {
        let way = choose|way: Seq<u64>| #[trigger] spec_way_up(fewer, says, room, way);
        assert forall|i: int| 0 <= i < way.len() - 1 implies #[trigger] spec_step_up(
            more,
            way,
            i,
        ) by {
            assert(spec_step_up(fewer, way, i));
            assert(fewer.contains(Listing { space: way[i + 1], child: way[i] }));
        }
        assert forall|i: int| 1 <= i < way.len() - 1 implies spec_says_nothing(
            again,
            #[trigger] way[i],
        ) by {
            assert(spec_says_nothing(says, way[i]));
            assert forall|j: int| 0 <= j < again.len() implies (#[trigger] again[j]).space
                != way[i] by {
                assert(again.contains(again[j]));
                assert(says.contains(again[j]));
                let k = choose|k: int| 0 <= k < says.len() && says[k] == again[j];
                assert(says[k].space != way[i]);
            }
        }
        assert(says.contains(SpaceSays { space: way[way.len() - 1], keep_out: true }));
        assert(spec_way_up(more, again, room, way));
    }
}

} // verus!
