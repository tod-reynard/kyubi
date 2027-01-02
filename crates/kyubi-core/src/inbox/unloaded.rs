// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How far back Kyubi has looked for unread messages, as the inbox says it
//! (verification.md, component 110, the inbox; IB-42 to IB-44,
//! [D1244](../../../docs/architecture.md#decision-records)).
//!
//! After a start an account counts unread messages that it has not loaded, and
//! has rooms it did not look through at all. The first have a row under their
//! room that says how many they are, the second one line at the end of the tab.
//!
//! - [`missing`]: how many messages a room counts and has not loaded;
//! - [`not_loaded`]: the number on the row under a room;
//! - [`unchecked`]: the rooms that the last line is about.
use vstd::prelude::*;

use super::number::Heard;
#[cfg(verus_only)]
use super::number::{spec_all, spec_larger, spec_number_of};
use super::{Filter, InboxRoom};
use crate::levels::Level;
use crate::thread_rules::RoomBadge;

verus! {

/// The messages of a room that its account counts and has not heard.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Missing {
    /// Those that notify at the room's level.
    pub messages: u64,
    /// The mentions among them.
    pub mentions: u64,
}

/// How much larger `a` is than `b`, or 0.
pub open spec fn spec_over(a: int, b: int) -> int {
    if a > b {
        a - b
    } else {
        0
    }
}

/// IB-42. How many messages that notify are counted in a room, `badge`, and
/// not among those heard there outside of its threads, where nothing is
/// counted: at `all` of every message, and else of the mentions.
pub open spec fn spec_missing(level: Option<Level>, badge: RoomBadge, h: Heard) -> int {
    match level {
        Some(Level::Mute) => 0,
        Some(Level::All) => spec_over(
            spec_larger(badge.count as int, badge.mentions as int),
            spec_all(h.main),
        ),
        _ => spec_over(badge.mentions as int, h.main.mentions as int),
    }
}

/// IB-42. What of a room's messages was heard and notifies at its level.
pub open spec fn spec_heard_at(level: Option<Level>, h: Heard) -> int {
    match level {
        Some(Level::Mute) => 0,
        Some(Level::Mentions) | Some(Level::Quiet) => h.main.mentions + h.main.named
            + h.threads.mentions + h.threads.named,
        Some(Level::All) | None => spec_all(h.main) + spec_all(h.threads),
    }
}

/// IB-43. Whether unread messages of a room are counted and not loaded, and the
/// look back through it can go on.
pub open spec fn spec_stops_short(room: InboxRoom) -> bool {
    !room.invited && !room.silenced && room.further
}

/// IB-43. The number on the row under a room.
pub open spec fn spec_not_loaded(room: InboxRoom, filter: Filter) -> u64 {
    if spec_stops_short(room) {
        match filter {
            Filter::All | Filter::Direct => room.missing,
            Filter::Mentions => if room.missing > 0 {
                room.missing_mentions
            } else {
                0
            },
            Filter::Threads | Filter::Invites => 0,
        }
    } else {
        0
    }
}

/// IB-44. Whether the last line of the tab is about a room: it was not looked
/// through to where the user stopped reading, and no row under it says so,
/// since nothing that the filter wants is counted there and not loaded.
pub open spec fn spec_unchecked(room: InboxRoom, filter: Filter) -> bool {
    &&& spec_stops_short(room) && spec_not_loaded(room, filter) == 0 && !room.muted
    &&& match filter {
        Filter::All | Filter::Mentions | Filter::Threads => true,
        Filter::Direct => room.direct,
        Filter::Invites => false,
    }
}

/// How much larger `a` is than `b`, or 0.
fn over(a: u64, b: u64) -> (r: u64)
    ensures
        r == spec_over(a as int, b as int),
{
    a.saturating_sub(b)
}

/// Decides how many messages a room's account counts that it has not loaded.
/// `level`, `badge` and `heard` are what [`super::number::room_number`] is
/// given.
///
/// IB-42: what is counted and not heard, so that the room's number is made of
/// the messages that the inbox lists and of these
/// (`lemma_ib42_the_number_is_both`). The function has no precondition and never
/// panics.
pub fn missing(level: Option<Level>, badge: RoomBadge, heard: Heard) -> (missing: Missing)
    ensures
        missing.messages == spec_missing(level, badge, heard),
        missing.mentions <= missing.messages,
        missing.mentions <= badge.mentions,
        // IB-42. Every mention that is counted and not heard is among them,
        // but where as many other messages were heard as are counted.
        missing.mentions == if spec_over(badge.mentions as int, heard.main.mentions as int)
            <= missing.messages {
            spec_over(badge.mentions as int, heard.main.mentions as int)
        } else {
            missing.messages as int
        },
        level == Some(Level::Mute) ==> missing.messages == 0,
        badge.count == 0 && badge.mentions == 0 ==> missing.messages == 0,
{
    let mentions = over(badge.mentions, heard.main.mentions);
    let messages = match level {
        Some(Level::Mute) => 0,
        Some(Level::All) => {
            let counted = if badge.count >= badge.mentions {
                badge.count
            } else {
                badge.mentions
            };
            over(over(over(counted, heard.main.mentions), heard.main.named), heard.main.ordinary)
        },
        Some(Level::Mentions | Level::Quiet) | None => mentions,
    };
    Missing {
        messages,
        mentions: if mentions <= messages {
            mentions
        } else {
            messages
        },
    }
}

/// Decides the number on the row "N unread messages not loaded" under a room,
/// which stands exactly where it is above 0.
///
/// IB-43: how many are missing of what the filter wants, while the look back
/// can go on; under `Threads` none, since no count holds replies in threads.
/// Where it is above 0 the filter has a group for the room, unless its account
/// is muted (IB-7). The function has no precondition and never panics.
pub fn not_loaded(room: &InboxRoom, filter: Filter) -> (count: u64)
    ensures
        count == spec_not_loaded(*room, filter),
        // IB-43, in the room's own terms.
        count > 0 ==> room.further && room.missing > 0 && !room.invited && !room.silenced,
        filter is All && room.further && !room.invited && !room.silenced ==> count == room.missing,
        filter is Mentions && count > 0 ==> room.missing_mentions > 0,
        filter is Threads ==> count == 0,
{
    if room.invited || room.silenced || !room.further {
        return 0;
    }
    match filter {
        Filter::All | Filter::Direct => room.missing,
        Filter::Mentions => if room.missing > 0 {
            room.missing_mentions
        } else {
            0
        },
        Filter::Threads | Filter::Invites => 0,
    }
}

/// Decides which rooms the last line of the tab is about, "N rooms were not
/// checked further back", as places in `rooms`, in their order.
///
/// IB-44: each once, those whose account is muted and those with a row of
/// their own ([`not_loaded`]) left out. The function has no precondition and
/// never panics.
pub fn unchecked(rooms: &[InboxRoom], filter: Filter) -> (places: Vec<usize>)
    ensures
        forall|r: int|
            0 <= r < rooms@.len() ==> (places@.contains(r as usize) <==> spec_unchecked(
                #[trigger] rooms@[r],
                filter,
            )),
        forall|k: int| 0 <= k < places@.len() ==> (#[trigger] places@[k]) < rooms@.len(),
        forall|j: int, k: int| 0 <= j < k < places@.len() ==> places@[j] < places@[k],
        // IB-44. No room has both the line and a row, and one that the line
        // could be about has one of them.
        forall|r: int|
            0 <= r < rooms@.len() && (#[trigger] rooms@[r]).further && !rooms@[r].invited
                && !rooms@[r].silenced && !rooms@[r].muted && (filter is All || filter is Mentions
                || filter is Threads) ==> (places@.contains(r as usize) <==> spec_not_loaded(
                rooms@[r],
                filter,
            ) == 0),
        forall|k: int|
            0 <= k < places@.len() ==> spec_not_loaded(
                rooms@[(#[trigger] places@[k]) as int],
                filter,
            ) == 0,
{
    let mut places: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|r: int|
                0 <= r < at ==> (places@.contains(r as usize) <==> spec_unchecked(
                    #[trigger] rooms@[r],
                    filter,
                )),
            forall|k: int|
                0 <= k < places@.len() ==> (#[trigger] places@[k]) < at && spec_unchecked(
                    rooms@[places@[k] as int],
                    filter,
                ),
            forall|j: int, k: int| 0 <= j < k < places@.len() ==> places@[j] < places@[k],
        decreases rooms@.len() - at,
    {
        let room = &rooms[at];
        let wanted = match filter {
            Filter::All | Filter::Mentions | Filter::Threads => true,
            Filter::Direct => room.direct,
            Filter::Invites => false,
        };
        let stops = !room.invited && !room.silenced && room.further;
        let ghost before = places@;
        let named = stops && wanted && not_loaded(room, filter) == 0 && !room.muted;
        if named {
            places.push(at);
        }
        proof {
            if named {
                assert(places@[before.len() as int] == at);
                assert forall|r: int| 0 <= r < at implies #[trigger] places@.contains(r as usize)
                    == before.contains(r as usize) by {
                    if before.contains(r as usize) {
                        let k = choose|k: int| 0 <= k < before.len() && before[k] == r as usize;
                        assert(places@[k] == r as usize);
                    }
                }
            }
        }
        at += 1;
    }
    places
}

/// IB-42. A room's number (HN-2) is made of what was heard there and notifies,
/// which the inbox lists, and of what is missing.
pub proof fn lemma_ib42_the_number_is_both(level: Option<Level>, badge: RoomBadge, h: Heard)
    ensures
        spec_number_of(level, badge, h) == spec_heard_at(level, h) + spec_missing(level, badge, h),
{
}

/// IB-42 in values. Five unread messages of which one mentions the user, and
/// heard are that mention and one more: three are missing at `all`, and none at
/// `mentions`. With nothing heard it is five, one of them a mention, and one.
/// What was heard in threads says nothing of it.
pub proof fn lemma_ib42_in_values()
    ensures
        ({
            let badge = RoomBadge { unread: true, count: 5, mentions: 1, called: true };
            let waits = |mentions: u64, ordinary: u64|
                super::number::Waits { mentions, named: 0, ordinary };
            let heard = Heard { main: waits(1, 1), threads: waits(0, 0) };
            let none = Heard { main: waits(0, 0), threads: waits(4, 4) };
            &&& spec_missing(Some(Level::All), badge, heard) == 3
            &&& spec_missing(Some(Level::Mentions), badge, heard) == 0
            &&& spec_missing(Some(Level::All), badge, none) == 5
            &&& spec_missing(Some(Level::Quiet), badge, none) == 1
            &&& spec_missing(None, badge, none) == 1
            &&& spec_missing(Some(Level::Mute), badge, none) == 0
        }),
{
}

/// IB-43 and IB-44 in values. A direct room that was not looked through, with
/// three messages missing of which one is a mention: 3 stands under it, 1 under
/// `Mentions`. Where nothing is missing it is one of the rooms of the last line,
/// and not under `Invites`. Once it was looked through it is neither.
pub proof fn lemma_ib44_in_values(room: InboxRoom)
    requires
        room.direct && room.further && !room.invited && !room.silenced && !room.muted,
        room.missing == 3 && room.missing_mentions == 1,
    ensures
        spec_not_loaded(room, Filter::All) == 3,
        spec_not_loaded(room, Filter::Direct) == 3,
        spec_not_loaded(room, Filter::Mentions) == 1,
        !spec_unchecked(room, Filter::All),
        ({
            let held = InboxRoom { missing: 0, missing_mentions: 0, ..room };
            &&& spec_not_loaded(held, Filter::All) == 0
            &&& spec_unchecked(held, Filter::All) && spec_unchecked(held, Filter::Direct)
            &&& !spec_unchecked(held, Filter::Invites)
            &&& !spec_unchecked(InboxRoom { further: false, ..held }, Filter::All)
            &&& !spec_unchecked(InboxRoom { direct: false, ..held }, Filter::Direct)
        }),
{
}

} // verus!
