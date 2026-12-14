// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rooms the gate drops once no panel shows them, and what each drop
//! does.
//!
//! Component 8 of [verification.md](../../../../docs/verification.md),
//! property GT-14. `kyubi-ui`'s feature state holds three things by room
//! for an account: the rooms whose facts its actor was asked to watch, the
//! rooms whose live timeline it opened with a claim set, and the rooms
//! that have resolutions. When the open panels change, the shell lists the
//! (account, room) pairs its panels still show and asks [`rooms_dropped`]
//! for each account (D15): the answer names every room the account holds
//! something for that no panel of the account shows, once, and says of
//! each what the drop does. The shell carries the answer out and forgets
//! everything it held for a named room.
//!
//! Nothing here holds a Matrix identifier: accounts and rooms are the
//! shell's numbers.
use vstd::prelude::*;

verus! {

/// GT-14. Whether a panel of `account` shows `room`: the list of shown
/// pairs holds that pair. A pair of another account does not show the
/// room for this one.
pub closed spec fn spec_shown(shown: Seq<ShownRoom>, account: u64, room: u64) -> bool {
    exists|i: int|
        0 <= i < shown.len() && (#[trigger] shown[i]).account == account && shown[i].room == room
}

/// GT-14. Whether the account holds something for `room`: it watches the
/// room's facts, or opened its live timeline, or has resolutions for it.
pub closed spec fn spec_held(
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    room: u64,
) -> bool {
    watched.contains(room) || claimed.contains(room) || resolved.contains(room)
}

/// GT-14. Whether `room` is dropped: the account holds something for it
/// and none of the account's panels shows it.
pub closed spec fn spec_room_dropped(
    shown: Seq<ShownRoom>,
    account: u64,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    room: u64,
) -> bool {
    spec_held(watched, claimed, resolved, room) && !spec_shown(shown, account, room)
}

/// GT-14. What dropping `room` does: the watch of its facts ends exactly
/// when it was watched, the modules' hooks hear of the drop exactly when it
/// had resolutions, and its live timeline is closed exactly when it had
/// been opened.
pub closed spec fn spec_drop_of(
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    room: u64,
) -> RoomDrop {
    RoomDrop {
        room,
        unwatch: watched.contains(room),
        tell_hooks: resolved.contains(room),
        close: claimed.contains(room),
    }
}

/// One (account, room) pair a panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShownRoom {
    /// The account, as the shell numbers it.
    pub account: u64,
    /// The room, as the shell's interned key.
    pub room: u64,
}

/// One room the gate drops, and what the drop does (GT-14).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomDrop {
    /// The room, as the shell's interned key.
    pub room: u64,
    /// The actor is told to stop watching the room's facts.
    pub unwatch: bool,
    /// Every module's `on_room_dropped` hook hears that the room's
    /// resolutions are gone.
    pub tell_hooks: bool,
    /// The actor is told to close the room's live timeline.
    pub close: bool,
}

/// Decides which rooms of one account the gate drops, and what each drop
/// does. `shown` holds the (account, room) pair of every open panel that
/// shows a room, for every account; `account` is the account asked about;
/// `watched`, `claimed` and `resolved` hold the rooms whose facts its actor
/// was asked to watch, whose live timeline was opened, and that have
/// resolutions. No list need be sorted, and each may name a room twice.
///
/// GT-14: the answer names exactly the rooms that one of the three lists
/// names and no shown pair of this account names, each once, in ascending
/// order of the room's number. For each, `unwatch` holds exactly when the
/// room was watched, `tell_hooks` exactly when it had resolutions and
/// `close` exactly when its timeline had been opened. A room a panel of
/// the account shows is never named, and a pair of another account keeps
/// nothing. The function has no precondition and never panics.
pub fn rooms_dropped(
    account: u64,
    shown: &[ShownRoom],
    watched: &[u64],
    claimed: &[u64],
    resolved: &[u64],
) -> (drops: Vec<RoomDrop>)
    ensures
// The rule, by its specification functions.

        forall|room: u64|
            #![trigger spec_room_dropped(shown@, account, watched@, claimed@, resolved@, room)]
            spec_room_dropped(shown@, account, watched@, claimed@, resolved@, room) <==> exists|
                i: int,
            |
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room,
        forall|i: int|
            0 <= i < drops@.len() ==> (#[trigger] drops@[i]) == spec_drop_of(
                watched@,
                claimed@,
                resolved@,
                drops@[i].room,
            ),
        // GT-14 again, in literal terms. Each room once, in ascending order.
        forall|a: int, b: int|
            0 <= a < b < drops@.len() ==> (#[trigger] drops@[a]).room < (#[trigger] drops@[b]).room,
        // No panel of the account shows a dropped room.
        forall|i: int, s: int|
            0 <= i < drops@.len() && 0 <= s < shown@.len() ==> !((#[trigger] shown@[s]).account
                == account && shown@[s].room == (#[trigger] drops@[i]).room),
        // What a drop does follows what the room held, and it held something.
        forall|i: int|
            0 <= i < drops@.len() ==> {
                let d = #[trigger] drops@[i];
                &&& d.unwatch <==> (exists|w: int|
                    0 <= w < watched@.len() && #[trigger] watched@[w] == d.room)
                &&& d.close <==> (exists|c: int|
                    0 <= c < claimed@.len() && #[trigger] claimed@[c] == d.room)
                &&& d.tell_hooks <==> (exists|r: int|
                    0 <= r < resolved@.len() && #[trigger] resolved@[r] == d.room)
                &&& d.unwatch || d.close || d.tell_hooks
            },
        // Every watched room is shown by a panel of the account, or its
        // watch ends; so for an opened timeline and its close, and for a
        // room with resolutions and the hooks.
        forall|w: int|
            0 <= w < watched@.len() ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == watched@[w]) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == #[trigger] watched@[w]
                    && drops@[i].unwatch),
        forall|c: int|
            0 <= c < claimed@.len() ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == claimed@[c]) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == #[trigger] claimed@[c]
                    && drops@[i].close),
        forall|r: int|
            0 <= r < resolved@.len() ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == resolved@[r]) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == #[trigger] resolved@[r]
                    && drops@[i].tell_hooks),
{
    // A stub (D71): the verus-prover writes the body. It names no room,
    // which the contract refuses wherever a held room is not shown. It reads
    // its arguments so that the build without Verus has no unused one.
    let _ = (account, shown, watched, claimed, resolved);
    Vec::new()
}

/// GT-14, in values. Account 1 watches rooms 5 and 6, opened room 6's
/// timeline and has resolutions for rooms 5 and 7; one of its panels shows
/// room 5, and a panel of account 2 shows room 6. Room 5 is kept, rooms 6
/// and 7 are dropped, room 6 with its watch ended and its timeline closed
/// and no hook, room 7 with the hooks alone; a room nothing is held for is
/// not dropped; and for account 2, which holds room 6 too, its panel keeps
/// the room.
pub proof fn lemma_gt14_cases()
    ensures
        ({
            let shown = seq![ShownRoom { account: 1, room: 5 }, ShownRoom { account: 2, room: 6 }];
            let watched = seq![5u64, 6u64];
            let claimed = seq![6u64];
            let resolved = seq![5u64, 7u64];
            &&& !spec_room_dropped(shown, 1, watched, claimed, resolved, 5)
            &&& spec_room_dropped(shown, 1, watched, claimed, resolved, 6)
            &&& spec_room_dropped(shown, 1, watched, claimed, resolved, 7)
            &&& !spec_room_dropped(shown, 1, watched, claimed, resolved, 8)
            &&& !spec_room_dropped(shown, 2, watched, claimed, resolved, 6)
            &&& spec_room_dropped(shown, 2, watched, claimed, resolved, 5)
            &&& spec_drop_of(watched, claimed, resolved, 6) == RoomDrop {
                room: 6,
                unwatch: true,
                tell_hooks: false,
                close: true,
            }
            &&& spec_drop_of(watched, claimed, resolved, 7) == RoomDrop {
                room: 7,
                unwatch: false,
                tell_hooks: true,
                close: false,
            }
        }),
{
}

/// GT-14. A room a panel of the account shows keeps everything, whatever
/// is held for it; and with no panel open at all every held room is
/// dropped.
pub proof fn lemma_gt14_shown_rooms_are_kept_and_no_other(
    shown: Seq<ShownRoom>,
    account: u64,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    room: u64,
    at: int,
)
    ensures
        0 <= at < shown.len() && shown[at] == (ShownRoom { account, room }) ==> !spec_room_dropped(
            shown,
            account,
            watched,
            claimed,
            resolved,
            room,
        ),
        shown.len() == 0 && (watched.contains(room) || claimed.contains(room) || resolved.contains(
            room,
        )) ==> spec_room_dropped(shown, account, watched, claimed, resolved, room),
        !watched.contains(room) && !claimed.contains(room) && !resolved.contains(room)
            ==> !spec_room_dropped(shown, account, watched, claimed, resolved, room),
{
}

/// GT-14. A second call drops nothing: once the shell has forgotten every
/// dropped room, each room it still holds is one a panel of the account
/// shows, and with the panels as they were no room is named again.
pub proof fn lemma_gt14_a_second_call_drops_nothing(
    shown: Seq<ShownRoom>,
    account: u64,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    kept_watched: Seq<u64>,
    kept_claimed: Seq<u64>,
    kept_resolved: Seq<u64>,
    room: u64,
)
    requires
        forall|r: u64|
            #![trigger kept_watched.contains(r)]
            kept_watched.contains(r) <==> watched.contains(r) && !spec_room_dropped(
                shown,
                account,
                watched,
                claimed,
                resolved,
                r,
            ),
        forall|r: u64|
            #![trigger kept_claimed.contains(r)]
            kept_claimed.contains(r) <==> claimed.contains(r) && !spec_room_dropped(
                shown,
                account,
                watched,
                claimed,
                resolved,
                r,
            ),
        forall|r: u64|
            #![trigger kept_resolved.contains(r)]
            kept_resolved.contains(r) <==> resolved.contains(r) && !spec_room_dropped(
                shown,
                account,
                watched,
                claimed,
                resolved,
                r,
            ),
    ensures
        !spec_room_dropped(shown, account, kept_watched, kept_claimed, kept_resolved, room),
{
}

} // verus!
