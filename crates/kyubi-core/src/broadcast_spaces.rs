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
//! - reads `broadcast.keep_out` as every setting of a room is read, which knows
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

/// That a joined space lists a room, or another space, as its child.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Listing {
    /// The space.
    pub space: u64,
    /// What it lists.
    pub child: u64,
}

/// What a joined space's own value of `broadcast.keep_out` is. A space without
/// one has no entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceSays {
    /// The space.
    pub space: u64,
    /// Whether the value keeps out what is in the space.
    pub keep_out: bool,
}

/// What reading `broadcast.keep_out` for a room comes to, once the spaces that
/// list the room are counted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WithSpaces {
    /// What [`crate::broadcast::keeps_out`] is asked with.
    pub read: PrivacyRead,
    /// It is a space that lists the room, or one above it, that keeps the room
    /// out, where the room's own read would not have.
    pub by_space: bool,
}

/// Says what reading `broadcast.keep_out` for a room comes to with the spaces the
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
    let _ = (own, listings, says, room);
    WithSpaces { read, by_space: false }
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
            &&& !spec_kept_out_by_a_space(seq![near], seq![], 1)
            // One that lists the space that lists it.
            &&& spec_kept_out_by_a_space(seq![near, above_near], seq![above_on], 1)
            &&& spec_kept_out_by_a_space(seq![above_near, near], seq![above_on], 1)
            // The nearer space decides, whichever it says.
            &&& !spec_kept_out_by_a_space(seq![near, above_near], seq![above_on, near_off], 1)
            &&& spec_kept_out_by_a_space(seq![near, above_near], seq![above_off, near_on], 1)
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
            &&& spec_kept_out_by_a_space(seq![beside, near], seq![beside_off, near_on], 1)
            // Said twice, on wins, in either order.
            &&& spec_kept_out_by_a_space(seq![near], seq![near_on, near_off], 1)
            &&& spec_kept_out_by_a_space(seq![near], seq![near_off, near_on], 1)
            // A space that does not list the room keeps nothing out: one that
            // lists another room, one the room lists, one below a space that does.
            &&& !spec_kept_out_by_a_space(
                seq![Listing { space: 10, child: 2 }],
                seq![near_on],
                1,
            )
            &&& !spec_kept_out_by_a_space(
                seq![Listing { space: 1, child: 10 }],
                seq![near_on],
                1,
            )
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
                seq![near, above_near, Listing { space: 10, child: 20 }, above_beside, Listing {
                    space: 11,
                    child: 20,
                }],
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
        forall|listing: Listing| #[trigger]
            fewer.contains(listing) ==> more.contains(listing),
        forall|one: SpaceSays|
            #![trigger says.contains(one)]
            #![trigger again.contains(one)]
            says.contains(one) <==> again.contains(one),
    ensures
        spec_kept_out_by_a_space(fewer, says, room) ==> spec_kept_out_by_a_space(more, again, room),
{
}

} // verus!
