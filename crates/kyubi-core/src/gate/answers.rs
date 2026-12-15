// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A room's answers: which of the facts and settings an account's actor
//! sends for a room the feature state keeps.
//!
//! Component 8 of [verification.md](../../../../docs/verification.md),
//! property GT-17. The feature state asks an account's actor to watch the
//! facts of a room a panel shows, and the actor answers with the room's facts
//! and its resolved room-scope settings, again whenever they change. Once no
//! panel shows the room it is dropped: its watch ends and what was kept for
//! it is forgotten (GT-14, [`rooms_dropped`](super::rooms_dropped)). An
//! answer travels from the actor to the feature state, so one the actor sent
//! before it heard of the drop can arrive after it. When an answer arrives
//! the feature state asks here (D15):
//!
//! - [`answer_kept`]: whether the answer is kept, which is exactly when the
//!   account watches the answer's room.
//!
//! Rooms are the shell's interned numbers. Nothing here holds a Matrix
//! identifier, a fact or a setting.
#[cfg(verus_only)]
use super::RoomDrop;
use vstd::prelude::*;

verus! {

/// GT-17. Whether an answer for `room` is kept: the room is one of the
/// account's watched rooms.
pub closed spec fn spec_answer_kept(room: u64, watched: Seq<u64>) -> bool {
    watched.contains(room)
}

/// GT-17. The rooms something is kept for once an answer for `room` has
/// arrived: `room` too when its answer is kept, and otherwise the rooms as
/// they were.
pub closed spec fn spec_kept_after(kept: Seq<u64>, room: u64, watched: Seq<u64>) -> Seq<u64> {
    if spec_answer_kept(room, watched) {
        kept.push(room)
    } else {
        kept
    }
}

/// Decides whether the feature state keeps an answer of an account's actor
/// for a room: the room's facts or its resolved room-scope settings. `room`
/// is the answer's room and `watched` the rooms whose facts the account's
/// actor was asked to watch and whose watch has not ended, as the feature
/// state holds them when the answer arrives, in any order.
///
/// GT-17: the answer is kept exactly when `watched` names the room. An
/// answer that is not kept is dropped whole: nothing is stored for the room
/// and the room is not evaluated. No precondition and no panic.
pub fn answer_kept(room: u64, watched: &[u64]) -> (kept: bool)
    ensures
        kept == spec_answer_kept(room, watched@),
        kept <==> exists|i: int| 0 <= i < watched@.len() && watched@[i] == room,
        watched@.len() == 0 ==> !kept,
{
    let mut at: usize = 0;
    while at < watched.len()
        invariant
            at <= watched@.len(),
            forall|t: int| 0 <= t < at ==> watched@[t] != room,
        decreases watched@.len() - at,
    {
        if watched[at] == room {
            return true;
        }
        at += 1;
    }
    false
}

/// GT-17, in values: with rooms 3 and 5 watched, an answer for either is
/// kept and one for room 4 is not; with no room watched none is kept; and a
/// room listed twice is watched like one listed once.
pub proof fn lemma_gt17_cases()
    ensures
        spec_answer_kept(3, seq![3u64, 5u64]),
        spec_answer_kept(5, seq![3u64, 5u64]),
        !spec_answer_kept(4, seq![3u64, 5u64]),
        !spec_answer_kept(3, Seq::<u64>::empty()),
        spec_answer_kept(5, seq![5u64, 3u64, 5u64]),
        spec_kept_after(seq![3u64], 5, seq![3u64, 5u64]) == seq![3u64, 5u64],
        spec_kept_after(seq![3u64], 4, seq![3u64, 5u64]) == seq![3u64],
{
}

/// GT-17. Nothing is kept for an unwatched room. If every room something is
/// kept for is watched, that still holds once an answer has arrived, for
/// whatever room: an answer for a watched room is kept, and one for any
/// other room leaves the kept rooms as they were.
pub proof fn lemma_gt17_nothing_is_kept_for_an_unwatched_room(
    kept: Seq<u64>,
    room: u64,
    watched: Seq<u64>,
)
    requires
        forall|r: u64|
            #![trigger kept.contains(r)]
            #![trigger watched.contains(r)]
            kept.contains(r) ==> watched.contains(r),
    ensures
        forall|r: u64| #[trigger]
            spec_kept_after(kept, room, watched).contains(r) ==> watched.contains(r),
        watched.contains(room) ==> spec_kept_after(kept, room, watched).contains(room),
        !watched.contains(room) ==> spec_kept_after(kept, room, watched) == kept,
        forall|r: u64| #[trigger]
            kept.contains(r) ==> spec_kept_after(kept, room, watched).contains(r),
{
    // What a sequence grown by one holds: what it held, and the new room.
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

}

/// GT-17 beside GT-14. An answer that arrives after its room's drop is not
/// kept, and the drop changes nothing for another room: `left` is the watched
/// rooms once the watch of `room` has ended. And with nothing kept for an
/// unwatched room, a room has resolutions only while it is watched, so no
/// drop tells the hooks without ending a watch: `dropped` is one of GT-14's
/// answers, read by its two literal clauses.
pub proof fn lemma_gt17_an_answer_after_a_drop_is_not_kept(
    kept: Seq<u64>,
    room: u64,
    watched: Seq<u64>,
    left: Seq<u64>,
    other: u64,
    resolved: Seq<u64>,
    dropped: RoomDrop,
)
    requires
        forall|r: u64|
            #![trigger left.contains(r)]
            #![trigger watched.contains(r)]
            left.contains(r) <==> watched.contains(r) && r != room,
        forall|r: u64|
            #![trigger kept.contains(r)]
            #![trigger watched.contains(r)]
            kept.contains(r) ==> watched.contains(r),
        forall|r: u64| #[trigger]
            resolved.contains(r) ==> spec_kept_after(kept, other, watched).contains(r),
        dropped.unwatch <==> watched.contains(dropped.room),
        dropped.tell_hooks <==> resolved.contains(dropped.room),
    ensures
        !spec_answer_kept(room, left),
        other != room ==> spec_answer_kept(other, left) == spec_answer_kept(other, watched),
        dropped.tell_hooks ==> dropped.unwatch,
{
}

} // verus!
