// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rooms' member lists the network map holds, and which of them it
//! fetches through which account (D1270, D1271).
//!
//! Component 212 of [verification.md](../../../docs/verification.md),
//! "Member lists of the network map", properties ML-1 to ML-7.
//!
//! A homeserver tells an account only of those members of a room that say
//! something, so the client holds a part of most rooms' members until it
//! asks for the list. matrix-sdk marks a list as whole once it was fetched,
//! and takes the mark back whenever a sync left something out, though the
//! members stay in the store. So the mark alone forgets, with each start and
//! each pause, what the user had fetched.
//!
//! The shell asks [`coverage`] for each account's list of each room, then
//! [`of_room`] for each room with the lists of the accounts shown, and
//! [`to_fetch`] with all rooms when the user asks for the lists.
use vstd::prelude::*;

verus! {

/// How much of a room's member list is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// Members whom the client never heard of may be missing.
    Partial,
    /// The list was fetched whole once, and members have come or gone since
    /// that the client was not told of.
    Outdated,
    /// As far as the client can tell, it holds every member.
    Full,
}

/// Whether an account can fetch a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// It is paused, signed out or removed: nothing but the user changes that.
    Never,
    /// It has no connection now, and gets one again by itself.
    Later,
    /// It is connected.
    Now,
}

/// What an account's store knows of a room's member list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    /// The SDK's own mark: the list was fetched, and every sync since was
    /// whole.
    pub marked: bool,
    /// The list was fetched whole at some time, and the account was not seen
    /// out of the room since.
    pub fetched: bool,
    /// How many joined members the store holds.
    pub known: u64,
    /// How many the homeserver last counted, 0 where it has not said.
    pub joined: u64,
}

/// An account's list of one room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holder {
    /// How much of the list the account holds.
    pub coverage: Coverage,
    /// Whether the account can fetch it.
    pub reach: Reach,
}

/// One room over the accounts that are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// How much of its list the map holds.
    pub coverage: Coverage,
    /// Whether an account can fetch it.
    pub can: bool,
    /// How many members it has.
    pub members: u64,
}

/// What [`of_room`] says of a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// How much of its list the map holds.
    pub coverage: Coverage,
    /// The place of the account to fetch it through; none where nothing is
    /// to be fetched or nobody can.
    pub through: Option<usize>,
}

/// ML-1, ML-2. How much of a room's list an account holds.
pub open spec fn spec_coverage(list: List) -> Coverage {
    if list.marked || (list.joined > 0 && list.known == list.joined) {
        Coverage::Full
    } else if list.fetched {
        Coverage::Outdated
    } else {
        Coverage::Partial
    }
}

/// How much of a room's list an account holds.
///
/// - ML-1: whole where the SDK says so, or where the store holds exactly as
///   many joined members as the homeserver counted. A room it has not counted
///   is never whole by its number.
/// - ML-2: a list that was fetched once is at least outdated, and never
///   counts as one that was not fetched.
pub fn coverage(list: List) -> (held: Coverage)
    ensures
        held == spec_coverage(list),
        held == Coverage::Full <==> list.marked || (list.known == list.joined && list.joined != 0),
        held == Coverage::Partial <==> !list.marked && !list.fetched && (list.known != list.joined
            || list.joined == 0),
        list.fetched ==> held != Coverage::Partial,
{
    if list.marked || (list.joined > 0 && list.known == list.joined) {
        Coverage::Full
    } else if list.fetched {
        Coverage::Outdated
    } else {
        Coverage::Partial
    }
}

/// ML-3. Whether one of the first `n` accounts holds so much of the list.
pub open spec fn spec_some(views: Seq<Holder>, held: Coverage, n: int) -> bool {
    exists|k: int| 0 <= k < n && (#[trigger] views[k]).coverage == held
}

/// ML-3. How much each coverage is, to compare two.
pub open spec fn spec_amount(held: Coverage) -> int {
    match held {
        Coverage::Partial => 0,
        Coverage::Outdated => 1,
        Coverage::Full => 2,
    }
}

/// ML-3. The most that one of the accounts holds.
pub open spec fn spec_best(views: Seq<Holder>) -> Coverage {
    if spec_some(views, Coverage::Full, views.len() as int) {
        Coverage::Full
    } else if spec_some(views, Coverage::Outdated, views.len() as int) {
        Coverage::Outdated
    } else {
        Coverage::Partial
    }
}

/// ML-4. Whether `at` is the first of the first `n` accounts that reaches
/// the homeserver so well.
pub open spec fn spec_first_with(views: Seq<Holder>, reach: Reach, at: int, n: int) -> bool {
    &&& 0 <= at < n
    &&& views[at].reach == reach
    &&& forall|k: int| 0 <= k < at ==> (#[trigger] views[k]).reach != reach
}

/// What the map holds of a room, and through whom its list is fetched.
///
/// - ML-3: the map draws every account's members together, so it holds what
///   the account with the most holds. Without an account it holds a part.
/// - ML-4: one account is enough. It is the first that is connected, or where
///   none is the first that will be again, and there is none exactly where
///   the list is whole or nobody can.
pub fn of_room(views: &[Holder]) -> (held: Held)
    ensures
        held.coverage == spec_best(views@),
        held.coverage == Coverage::Full <==> spec_some(views@, Coverage::Full, views@.len() as int),
        held.coverage == Coverage::Partial <==> !spec_some(
            views@,
            Coverage::Full,
            views@.len() as int,
        ) && !spec_some(views@, Coverage::Outdated, views@.len() as int),
        // ML-3 once more, as the most of all.
        forall|k: int|
            0 <= k < views@.len() ==> spec_amount((#[trigger] views@[k]).coverage) <= spec_amount(
                held.coverage,
            ),
        views@.len() == 0 ==> held.coverage == Coverage::Partial,
        views@.len() > 0 ==> spec_some(views@, held.coverage, views@.len() as int),
        held.through is None <==> held.coverage == Coverage::Full || forall|k: int|
            0 <= k < views@.len() ==> (#[trigger] views@[k]).reach == Reach::Never,
        held.through matches Some(at) ==> spec_first_with(
            views@,
            views@[at as int].reach,
            at as int,
            views@.len() as int,
        ),
        // Of those that can as well, the first, without the function.
        held.through matches Some(at) ==> forall|k: int|
            0 <= k < at ==> (#[trigger] views@[k]).reach != views@[at as int].reach,
        // One that is connected goes before every one that is not.
        held.through matches Some(at) ==> views@[at as int].reach == Reach::Now || (
        views@[at as int].reach == Reach::Later && forall|k: int|
            0 <= k < views@.len() ==> (#[trigger] views@[k]).reach != Reach::Now),
{
    let mut coverage = Coverage::Partial;
    let mut now: Option<usize> = None;
    let mut later: Option<usize> = None;
    let mut at: usize = 0;
    while at < views.len()
        invariant
            at <= views@.len(),
            coverage == Coverage::Full <==> spec_some(views@, Coverage::Full, at as int),
            coverage == Coverage::Partial <==> !spec_some(views@, Coverage::Full, at as int)
                && !spec_some(views@, Coverage::Outdated, at as int),
            now is None <==> forall|k: int|
                0 <= k < at ==> (#[trigger] views@[k]).reach != Reach::Now,
            now matches Some(one) ==> spec_first_with(views@, Reach::Now, one as int, at as int),
            later is None <==> forall|k: int|
                0 <= k < at ==> (#[trigger] views@[k]).reach != Reach::Later,
            later matches Some(one) ==> spec_first_with(
                views@,
                Reach::Later,
                one as int,
                at as int,
            ),
        decreases views@.len() - at,
    {
        let view = views[at];
        assert(views@[at as int] == view);
        coverage =
        match (coverage, view.coverage) {
            (Coverage::Full, _) | (_, Coverage::Full) => Coverage::Full,
            (Coverage::Outdated, _) | (_, Coverage::Outdated) => Coverage::Outdated,
            (Coverage::Partial, Coverage::Partial) => Coverage::Partial,
        };
        match view.reach {
            Reach::Now if now.is_none() => now = Some(at),
            Reach::Later if later.is_none() => later = Some(at),
            _ => {},
        }
        at += 1;
    }
    let through = if matches!(coverage, Coverage::Full) {
        None
    } else if now.is_some() {
        now
    } else {
        later
    };
    proof {
        if views@.len() > 0 && !spec_some(views@, coverage, views@.len() as int) {
            assert(views@[0].coverage != Coverage::Partial);
        }
    }
    Held { coverage, through }
}

/// ML-5. Whether a room's list is one of those that are fetched now: it can
/// be, and it is a part, or none that can be is a part and it is outdated.
pub open spec fn spec_wanted(rooms: Seq<Room>, at: int) -> bool {
    &&& 0 <= at < rooms.len()
    &&& rooms[at].can
    &&& rooms[at].coverage == Coverage::Partial || (rooms[at].coverage == Coverage::Outdated
        && !spec_part_left(rooms, rooms.len() as int))
}

/// ML-5. Whether one of the first `n` rooms is a part and can be fetched.
pub open spec fn spec_part_left(rooms: Seq<Room>, n: int) -> bool {
    exists|k: int| 0 <= k < n && (#[trigger] rooms[k]).can && rooms[k].coverage == Coverage::Partial
}

/// ML-6. Whether the room at place `a` is fetched before the one at `b`.
pub open spec fn spec_first(rooms: Seq<Room>, a: int, b: int) -> bool {
    rooms[a].members < rooms[b].members || (rooms[a].members == rooms[b].members && a < b)
}

/// The places of the rooms whose lists are fetched when the user asks for
/// all, in this order. The number the map's button shows is their number.
///
/// - ML-5: every list that is a part and can be fetched. Only where there is
///   none, those that are outdated. A whole list never, and no room twice.
/// - ML-6: the smallest rooms first, so that the map fills soonest; of two
///   alike the one with the lower place.
/// - ML-7: nothing is to be fetched exactly where each room that somebody can
///   fetch is whole.
pub fn to_fetch(rooms: &[Room]) -> (places: Vec<usize>)
    ensures
        forall|at: usize| #[trigger] places@.contains(at) <==> spec_wanted(rooms@, at as int),
        forall|p: int, q: int|
            #![trigger places@[p], places@[q]]
            0 <= p < q < places@.len() ==> spec_first(rooms@, places@[p] as int, places@[q] as int),
        // ML-5, without the functions: a whole list never, and all that are
        // fetched are alike.
        forall|p: int|
            0 <= p < places@.len() ==> (#[trigger] places@[p]) < rooms@.len()
                && rooms@[places@[p] as int].can && rooms@[places@[p] as int].coverage
                != Coverage::Full,
        forall|p: int, q: int|
            #![trigger places@[p], places@[q]]
            0 <= p < q < places@.len() ==> places@[p] != places@[q]
                && rooms@[places@[p] as int].coverage == rooms@[places@[q] as int].coverage,
        // ML-6, without the function: the smaller first, and of two alike the
        // one with the lower place.
        forall|p: int, q: int|
            #![trigger places@[p], places@[q]]
            0 <= p < q < places@.len() ==> rooms@[places@[p] as int].members
                <= rooms@[places@[q] as int].members && (rooms@[places@[p] as int].members
                == rooms@[places@[q] as int].members ==> places@[p] < places@[q]),
        // ML-7.
        places@.len() == 0 <==> forall|k: int|
            0 <= k < rooms@.len() && (#[trigger] rooms@[k]).can ==> rooms@[k].coverage
                == Coverage::Full,
{
    let level = level(rooms);
    let mut places: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            level == if spec_part_left(rooms@, rooms@.len() as int) {
                Coverage::Partial
            } else {
                Coverage::Outdated
            },
            spec_in_order(rooms@, places@),
            forall|x: usize| #[trigger]
                places@.contains(x) <==> x < at && spec_wanted(rooms@, x as int),
        decreases rooms@.len() - at,
    {
        let room = rooms[at];
        assert(rooms@[at as int] == room);
        let wanted = room.can && match (room.coverage, level) {
            (Coverage::Partial, Coverage::Partial) | (Coverage::Outdated, Coverage::Outdated) => {
                true
            },
            _ => false,
        };
        assert(wanted == spec_wanted(rooms@, at as int));
        if wanted {
            put_in(rooms, &mut places, at);
        }
        at += 1;
    }
    proof {
        assert forall|p: int| 0 <= p < places@.len() implies spec_wanted(
            rooms@,
            #[trigger] places@[p] as int,
        ) by {
            assert(places@.contains(places@[p]));
        }
        if places@.len() == 0 {
            if spec_part_left(rooms@, rooms@.len() as int) {
                let part = choose|k: int|
                    0 <= k < rooms@.len() && (#[trigger] rooms@[k]).can && rooms@[k].coverage
                        == Coverage::Partial;
                assert(places@.contains(part as usize));
            }
            assert forall|k: int|
                0 <= k < rooms@.len() && (#[trigger] rooms@[k]).can implies rooms@[k].coverage
                == Coverage::Full by {
                assert(!places@.contains(k as usize));
            }
        } else {
            assert(spec_wanted(rooms@, places@[0] as int));
        }
    }
    places
}

/// ML-5. Which lists are fetched: those that are a part, if one of them can
/// be, and else the outdated ones.
fn level(rooms: &[Room]) -> (level: Coverage)
    ensures
        level == if spec_part_left(rooms@, rooms@.len() as int) {
            Coverage::Partial
        } else {
            Coverage::Outdated
        },
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            !spec_part_left(rooms@, at as int),
        decreases rooms@.len() - at,
    {
        if rooms[at].can && matches!(rooms[at].coverage, Coverage::Partial) {
            return Coverage::Partial;
        }
        at += 1;
    }
    Coverage::Outdated
}

/// ML-6. Whether some places are of the rooms, each before every later one.
spec fn spec_in_order(rooms: Seq<Room>, places: Seq<usize>) -> bool {
    &&& forall|p: int| 0 <= p < places.len() ==> #[trigger] places[p] < rooms.len()
    &&& forall|p: int, q: int|
        #![trigger places[p], places[q]]
        0 <= p < q < places.len() ==> spec_first(rooms, places[p] as int, places[q] as int)
}

/// ML-6. Puts a place that is not there yet among some that are in order. It
/// looks for where by halves.
fn put_in(rooms: &[Room], places: &mut Vec<usize>, place: usize)
    requires
        spec_in_order(rooms@, old(places)@),
        !old(places)@.contains(place),
        place < rooms@.len(),
    ensures
        spec_in_order(rooms@, final(places)@),
        forall|x: usize| #[trigger]
            final(places)@.contains(x) <==> x == place || old(places)@.contains(x),
{
    let ghost was = places@;
    let mut low: usize = 0;
    let mut high: usize = places.len();
    while low < high
        invariant
            places@ == was,
            low <= high <= was.len(),
            place < rooms@.len(),
            !was.contains(place),
            spec_in_order(rooms@, was),
            forall|p: int|
                0 <= p < low ==> spec_first(rooms@, #[trigger] was[p] as int, place as int),
            forall|p: int|
                high <= p < was.len() ==> spec_first(
                    rooms@,
                    place as int,
                    #[trigger] was[p] as int,
                ),
        decreases high - low,
    {
        let middle = low + (high - low) / 2;
        let other = places[middle];
        assert(was[middle as int] == other && was.contains(other));
        if rooms[other].members < rooms[place].members || (rooms[other].members
            == rooms[place].members && other < place) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    proof {
        let now = was.insert(low as int, place);
        assert forall|x: usize| #[trigger] now.contains(x) <==> x == place || was.contains(x) by {
            if was.contains(x) {
                let p = choose|p: int| 0 <= p < was.len() && was[p] == x;
                assert(now[if p < low {
                    p
                } else {
                    p + 1
                }] == x);
            }
            if x == place {
                assert(now[low as int] == x);
            }
        }
    }
    places.insert(low, place);
}

/// ML-1 to ML-5, from the accounts' stores to what is fetched: a list that
/// the SDK marks as whole for one of the accounts shown is not fetched,
/// whatever the others hold, and one that was fetched before is not while
/// another that can be fetched never was.
proof fn lemma_fetched_is_done(
    lists: Seq<List>,
    views: Seq<Holder>,
    at: int,
    rooms: Seq<Room>,
    room: int,
)
    requires
        lists.len() == views.len(),
        forall|k: int|
            0 <= k < views.len() ==> (#[trigger] views[k]).coverage == spec_coverage(lists[k]),
        0 <= at < views.len(),
        0 <= room < rooms.len(),
        rooms[room].coverage == spec_best(views),
    ensures
        lists[at].marked ==> !spec_wanted(rooms, room),
        lists[at].fetched && spec_wanted(rooms, room) ==> !spec_part_left(
            rooms,
            rooms.len() as int,
        ),
{
    assert(views[at].coverage == spec_coverage(lists[at]));
}

} // verus!
