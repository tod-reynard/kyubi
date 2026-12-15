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
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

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
        forall|room: u64|
            #![trigger watched@.contains(room)]
            watched@.contains(room) ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == room) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room && drops@[i].unwatch),
        forall|room: u64|
            #![trigger claimed@.contains(room)]
            claimed@.contains(room) ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == room) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room && drops@[i].close),
        forall|room: u64|
            #![trigger resolved@.contains(room)]
            resolved@.contains(room) ==> (exists|s: int|
                0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account && shown@[s].room
                    == room) || (exists|i: int|
                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room
                    && drops@[i].tell_hooks),
{
    // Every room one of the three lists names and no panel of the account
    // shows, perhaps more than once.
    let mut held: Vec<u64> = Vec::new();
    collect_dropped(watched, account, shown, watched, claimed, resolved, &mut held);
    collect_dropped(claimed, account, shown, watched, claimed, resolved, &mut held);
    collect_dropped(resolved, account, shown, watched, claimed, resolved, &mut held);
    proof {
        assert forall|v: u64| #[trigger]
            held@.contains(v) <==> spec_room_dropped(
                shown@,
                account,
                watched@,
                claimed@,
                resolved@,
                v,
            ) by {
            if spec_room_dropped(shown@, account, watched@, claimed@, resolved@, v) {
                assert(spec_held(watched@, claimed@, resolved@, v));
            }
        }
    }
    // Take them out in ascending order: each step the least one above the
    // last taken.
    let mut drops: Vec<RoomDrop> = Vec::new();
    let mut above: Option<u64> = None;
    loop
        invariant
            forall|v: u64| #[trigger]
                held@.contains(v) <==> spec_room_dropped(
                    shown@,
                    account,
                    watched@,
                    claimed@,
                    resolved@,
                    v,
                ),
            forall|a: int, b: int|
                0 <= a < b < drops@.len() ==> (#[trigger] drops@[a]).room < (
                #[trigger] drops@[b]).room,
            forall|i: int|
                0 <= i < drops@.len() ==> {
                    let d = #[trigger] drops@[i];
                    &&& d == spec_drop_of(watched@, claimed@, resolved@, d.room)
                    &&& spec_held(watched@, claimed@, resolved@, d.room) && !spec_shown(
                        shown@,
                        account,
                        d.room,
                    )
                    &&& above matches Some(b) && d.room <= b
                },
            forall|v: u64|
                spec_room_dropped(shown@, account, watched@, claimed@, resolved@, v)
                    && !#[trigger] spec_above(v, above) ==> exists|i: int|
                    0 <= i < drops@.len() && (#[trigger] drops@[i]).room == v,
        decreases spec_rooms_left(above),
    {
        match least_above(held.as_slice(), above) {
            None => {
                proof {
                    assert forall|v: u64| #[trigger]
                        spec_room_dropped(
                            shown@,
                            account,
                            watched@,
                            claimed@,
                            resolved@,
                            v,
                        ) implies exists|i: int|
                        0 <= i < drops@.len() && (#[trigger] drops@[i]).room == v by {
                        assert(held@.contains(v));
                        let k = choose|k: int| 0 <= k < held@.len() && held@[k] == v;
                        assert(!spec_above(held@[k], above));
                        assert(!spec_above(v, above));
                    }
                    lemma_drops_answer(account, shown@, watched@, claimed@, resolved@, drops@);
                    assert forall|room: u64|
                        #![trigger watched@.contains(room)]
                        watched@.contains(room) implies (exists|s: int|
                        0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account
                            && shown@[s].room == room) || (exists|i: int|
                        0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room
                            && drops@[i].unwatch) by {
                        let at = choose|at: int| 0 <= at < watched@.len() && watched@[at] == room;
                        lemma_watched_one(
                            account,
                            shown@,
                            watched@,
                            claimed@,
                            resolved@,
                            drops@,
                            at,
                        );
                    }
                    assert forall|room: u64|
                        #![trigger claimed@.contains(room)]
                        claimed@.contains(room) implies (exists|s: int|
                        0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account
                            && shown@[s].room == room) || (exists|i: int|
                        0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room
                            && drops@[i].close) by {
                        let at = choose|at: int| 0 <= at < claimed@.len() && claimed@[at] == room;
                        lemma_claimed_one(
                            account,
                            shown@,
                            watched@,
                            claimed@,
                            resolved@,
                            drops@,
                            at,
                        );
                    }
                    assert forall|room: u64|
                        #![trigger resolved@.contains(room)]
                        resolved@.contains(room) implies (exists|s: int|
                        0 <= s < shown@.len() && (#[trigger] shown@[s]).account == account
                            && shown@[s].room == room) || (exists|i: int|
                        0 <= i < drops@.len() && (#[trigger] drops@[i]).room == room
                            && drops@[i].tell_hooks) by {
                        let at = choose|at: int| 0 <= at < resolved@.len() && resolved@[at] == room;
                        lemma_resolved_one(
                            account,
                            shown@,
                            watched@,
                            claimed@,
                            resolved@,
                            drops@,
                            at,
                        );
                    }
                }
                return drops;
            },
            Some(v) => {
                let d = RoomDrop {
                    room: v,
                    unwatch: holds(watched, v),
                    tell_hooks: holds(resolved, v),
                    close: holds(claimed, v),
                };
                proof {
                    let next = Some(v);
                    assert forall|r: u64|
                        spec_room_dropped(shown@, account, watched@, claimed@, resolved@, r)
                            && !#[trigger] spec_above(r, next) implies exists|i: int|
                        0 <= i < drops@.push(d).len() && (#[trigger] drops@.push(d)[i]).room
                            == r by {
                        if spec_above(r, above) {
                            assert(held@.contains(r));
                            let k = choose|k: int| 0 <= k < held@.len() && held@[k] == r;
                            assert(spec_above(held@[k], above));
                            assert(v <= held@[k]);
                            assert(drops@.push(d)[drops@.len() as int] == d);
                        } else {
                            let i = choose|i: int|
                                0 <= i < drops@.len() && (#[trigger] drops@[i]).room == r;
                            assert(drops@.push(d)[i] == drops@[i]);
                        }
                    }
                    assert forall|i: int| 0 <= i < drops@.len() implies (#[trigger] drops@[i]).room
                        < v by {
                        assert(!spec_above(drops@[i].room, above));
                    }
                }
                drops.push(d);
                above = Some(v);
            },
        }
    }
}

/// GT-14. Whether `v` lies above `above`: any room lies above nothing.
closed spec fn spec_above(v: u64, above: Option<u64>) -> bool {
    match above {
        Some(b) => v > b,
        None => true,
    }
}

/// GT-14. How many rooms could still lie above `above`; it falls with every
/// room taken.
closed spec fn spec_rooms_left(above: Option<u64>) -> int {
    match above {
        Some(b) => u64::MAX as int - b,
        None => u64::MAX as int + 1,
    }
}

/// Whether `list` names `room`.
fn holds(list: &[u64], room: u64) -> (found: bool)
    ensures
        found == list@.contains(room),
{
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|j: int| 0 <= j < i ==> list@[j] != room,
        decreases list@.len() - i,
    {
        if list[i] == room {
            proof {
                assert(list@[i as int] == room);
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether a panel of `account` shows `room`.
fn is_shown(shown: &[ShownRoom], account: u64, room: u64) -> (found: bool)
    ensures
        found == spec_shown(shown@, account, room),
{
    let mut i: usize = 0;
    while i < shown.len()
        invariant
            i <= shown@.len(),
            forall|j: int|
                0 <= j < i ==> !((#[trigger] shown@[j]).account == account && shown@[j].room
                    == room),
        decreases shown@.len() - i,
    {
        let s = shown[i];
        if s.account == account && s.room == room {
            proof {
                assert(shown@[i as int].account == account && shown@[i as int].room == room);
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Puts onto `out` every room of `list` that the gate drops.
fn collect_dropped(
    list: &[u64],
    account: u64,
    shown: &[ShownRoom],
    watched: &[u64],
    claimed: &[u64],
    resolved: &[u64],
    out: &mut Vec<u64>,
)
    ensures
        forall|v: u64| #[trigger]
            final(out)@.contains(v) <==> old(out)@.contains(v) || (list@.contains(v)
                && spec_room_dropped(shown@, account, watched@, claimed@, resolved@, v)),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let ghost base = out@;
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|v: u64| #[trigger]
                out@.contains(v) <==> base.contains(v) || (list@.take(i as int).contains(v)
                    && spec_room_dropped(shown@, account, watched@, claimed@, resolved@, v)),
        decreases list@.len() - i,
    {
        let v = list[i];
        let dropped = (holds(watched, v) || holds(claimed, v) || holds(resolved, v)) && !is_shown(
            shown,
            account,
            v,
        );
        proof {
            assert(list@.take(i as int + 1) =~= list@.take(i as int).push(v));
        }
        let ghost before = out@;
        if dropped {
            out.push(v);
        }
        proof {
            assert(dropped == spec_room_dropped(shown@, account, watched@, claimed@, resolved@, v));
            assert forall|x: u64| #[trigger]
                out@.contains(x) <==> base.contains(x) || (list@.take(i as int + 1).contains(x)
                    && spec_room_dropped(shown@, account, watched@, claimed@, resolved@, x)) by {
                vstd::seq_lib::lemma_seq_contains_after_push(list@.take(i as int), v, x);
                if dropped {
                    vstd::seq_lib::lemma_seq_contains_after_push(before, v, x);
                }
            }
        }
        i += 1;
    }
    proof {
        assert(list@.take(list@.len() as int) =~= list@);
    }
}

/// The least room of `held` that lies above `above`, if one does.
fn least_above(held: &[u64], above: Option<u64>) -> (least: Option<u64>)
    ensures
        least matches Some(v) ==> held@.contains(v) && spec_above(v, above) && forall|k: int|
            0 <= k < held@.len() && spec_above(#[trigger] held@[k], above) ==> v <= held@[k],
        least is None ==> forall|k: int|
            0 <= k < held@.len() ==> !spec_above(#[trigger] held@[k], above),
{
    let mut least: Option<u64> = None;
    let mut i: usize = 0;
    while i < held.len()
        invariant
            i <= held@.len(),
            least matches Some(v) ==> held@.contains(v) && spec_above(v, above) && forall|k: int|
                0 <= k < i && spec_above(#[trigger] held@[k], above) ==> v <= held@[k],
            least is None ==> forall|k: int| 0 <= k < i ==> !spec_above(#[trigger] held@[k], above),
        decreases held@.len() - i,
    {
        let v = held[i];
        let lies_above = match above {
            Some(b) => v > b,
            None => true,
        };
        let lower = match least {
            Some(l) => v < l,
            None => true,
        };
        if lies_above && lower {
            proof {
                assert(held@[i as int] == v);
            }
            least = Some(v);
        }
        i += 1;
    }
    least
}

/// GT-14. One room of `watched`: a panel of the account shows it, or its
/// drop is in the answer and unwatch is set.
proof fn lemma_watched_one(
    account: u64,
    shown: Seq<ShownRoom>,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
    w: int,
)
    requires
        0 <= w < watched.len(),
        forall|i: int|
            0 <= i < drops.len() ==> #[trigger] drops[i] == spec_drop_of(
                watched,
                claimed,
                resolved,
                drops[i].room,
            ),
        forall|v: u64|
            spec_room_dropped(shown, account, watched, claimed, resolved, v) ==> exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == v,
    ensures
        (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == watched[w]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == watched[w] && drops[i].unwatch),
{
    let room = watched[w];
    assert(watched.contains(room));
    if !spec_shown(shown, account, room) {
        assert(spec_held(watched, claimed, resolved, room));
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, room));
        let i = choose|i: int| 0 <= i < drops.len() && (#[trigger] drops[i]).room == room;
        assert(drops[i] == spec_drop_of(watched, claimed, resolved, room));
        assert(drops[i].room == room && drops[i].unwatch);
    }
}

/// GT-14. One room of `claimed`: a panel of the account shows it, or its
/// drop is in the answer and close is set.
proof fn lemma_claimed_one(
    account: u64,
    shown: Seq<ShownRoom>,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
    c: int,
)
    requires
        0 <= c < claimed.len(),
        forall|i: int|
            0 <= i < drops.len() ==> #[trigger] drops[i] == spec_drop_of(
                watched,
                claimed,
                resolved,
                drops[i].room,
            ),
        forall|v: u64|
            spec_room_dropped(shown, account, watched, claimed, resolved, v) ==> exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == v,
    ensures
        (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == claimed[c]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == claimed[c] && drops[i].close),
{
    let room = claimed[c];
    assert(claimed.contains(room));
    if !spec_shown(shown, account, room) {
        assert(spec_held(watched, claimed, resolved, room));
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, room));
        let i = choose|i: int| 0 <= i < drops.len() && (#[trigger] drops[i]).room == room;
        assert(drops[i] == spec_drop_of(watched, claimed, resolved, room));
        assert(drops[i].room == room && drops[i].close);
    }
}

/// GT-14. One room of `resolved`: a panel of the account shows it, or its
/// drop is in the answer and tell_hooks is set.
proof fn lemma_resolved_one(
    account: u64,
    shown: Seq<ShownRoom>,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
    r: int,
)
    requires
        0 <= r < resolved.len(),
        forall|i: int|
            0 <= i < drops.len() ==> #[trigger] drops[i] == spec_drop_of(
                watched,
                claimed,
                resolved,
                drops[i].room,
            ),
        forall|v: u64|
            spec_room_dropped(shown, account, watched, claimed, resolved, v) ==> exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == v,
    ensures
        (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == resolved[r]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == resolved[r]
                && drops[i].tell_hooks),
{
    let room = resolved[r];
    assert(resolved.contains(room));
    if !spec_shown(shown, account, room) {
        assert(spec_held(watched, claimed, resolved, room));
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, room));
        let i = choose|i: int| 0 <= i < drops.len() && (#[trigger] drops[i]).room == room;
        assert(drops[i] == spec_drop_of(watched, claimed, resolved, room));
        assert(drops[i].room == room && drops[i].tell_hooks);
    }
}

/// GT-14. The contract's clauses, from what the selection loop keeps: the
/// answer names exactly the dropped rooms, each by what its drop does.
proof fn lemma_drops_answer(
    account: u64,
    shown: Seq<ShownRoom>,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
)
    requires
        forall|i: int|
            0 <= i < drops.len() ==> {
                let d = #[trigger] drops[i];
                &&& d == spec_drop_of(watched, claimed, resolved, d.room)
                &&& spec_held(watched, claimed, resolved, d.room) && !spec_shown(
                    shown,
                    account,
                    d.room,
                )
            },
        forall|v: u64|
            spec_room_dropped(shown, account, watched, claimed, resolved, v) ==> exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == v,
    ensures
        forall|room: u64|
            #![trigger spec_room_dropped(shown, account, watched, claimed, resolved, room)]
            spec_room_dropped(shown, account, watched, claimed, resolved, room) <==> exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room,
        forall|i: int, s: int|
            0 <= i < drops.len() && 0 <= s < shown.len() ==> !((#[trigger] shown[s]).account
                == account && shown[s].room == (#[trigger] drops[i]).room),
        forall|i: int|
            0 <= i < drops.len() ==> {
                let d = #[trigger] drops[i];
                &&& d.unwatch <==> (exists|w: int|
                    0 <= w < watched.len() && #[trigger] watched[w] == d.room)
                &&& d.close <==> (exists|c: int|
                    0 <= c < claimed.len() && #[trigger] claimed[c] == d.room)
                &&& d.tell_hooks <==> (exists|r: int|
                    0 <= r < resolved.len() && #[trigger] resolved[r] == d.room)
                &&& d.unwatch || d.close || d.tell_hooks
            },
{
    assert forall|room: u64|
        #![trigger spec_room_dropped(shown, account, watched, claimed, resolved, room)]
        (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == room) implies spec_room_dropped(
        shown,
        account,
        watched,
        claimed,
        resolved,
        room,
    ) by {
        let i = choose|i: int| 0 <= i < drops.len() && (#[trigger] drops[i]).room == room;
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, drops[i].room));
    }
    assert forall|i: int, s: int| 0 <= i < drops.len() && 0 <= s < shown.len() implies !((
    #[trigger] shown[s]).account == account && shown[s].room == (#[trigger] drops[i]).room) by {
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, drops[i].room));
        assert(!spec_shown(shown, account, drops[i].room));
    }
    assert forall|i: int| 0 <= i < drops.len() implies {
        let d = #[trigger] drops[i];
        &&& d.unwatch <==> (exists|w: int|
            0 <= w < watched.len() && #[trigger] watched[w] == d.room)
        &&& d.close <==> (exists|c: int| 0 <= c < claimed.len() && #[trigger] claimed[c] == d.room)
        &&& d.tell_hooks <==> (exists|r: int|
            0 <= r < resolved.len() && #[trigger] resolved[r] == d.room)
        &&& d.unwatch || d.close || d.tell_hooks
    } by {
        let d = drops[i];
        assert(d == spec_drop_of(watched, claimed, resolved, d.room));
        assert(spec_room_dropped(shown, account, watched, claimed, resolved, d.room));
        assert(spec_held(watched, claimed, resolved, d.room));
    }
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
    let shown = seq![ShownRoom { account: 1, room: 5 }, ShownRoom { account: 2, room: 6 }];
    let watched = seq![5u64, 6u64];
    let claimed = seq![6u64];
    let resolved = seq![5u64, 7u64];
    assert(shown[0] == ShownRoom { account: 1, room: 5 });
    assert(shown[1] == ShownRoom { account: 2, room: 6 });
    assert(watched[0] == 5 && watched[1] == 6);
    assert(claimed[0] == 6);
    assert(resolved[0] == 5 && resolved[1] == 7);
    assert(spec_shown(shown, 1, 5));
    assert(spec_shown(shown, 2, 6));
    assert(!spec_shown(shown, 1, 6));
    assert(!spec_shown(shown, 1, 7));
    assert(!spec_shown(shown, 2, 5));
    assert(watched.contains(5));
    assert(watched.contains(6));
    assert(claimed.contains(6));
    assert(resolved.contains(7));
    assert(!watched.contains(7));
    assert(!claimed.contains(7));
    assert(!resolved.contains(6));
    assert(!watched.contains(8));
    assert(!claimed.contains(8));
    assert(!resolved.contains(8));
}

/// GT-14, in values, for rooms that one list alone names. No panel is
/// open. The account watches room 5 and nothing else is held for it; it
/// opened room 6's timeline and nothing else is held for it; and it has
/// resolutions for room 7 alone. Each is dropped, and each drop does the
/// one thing its list calls for: room 5's watch ends and no timeline is
/// closed, room 6's timeline is closed and no watch ends, and room 7's
/// drop is told to the hooks and does nothing else.
pub proof fn lemma_gt14_a_room_one_list_names()
    ensures
        ({
            let none = Seq::<ShownRoom>::empty();
            let watched = seq![5u64];
            let claimed = seq![6u64];
            let resolved = seq![7u64];
            &&& spec_room_dropped(none, 1, watched, claimed, resolved, 5)
            &&& spec_room_dropped(none, 1, watched, claimed, resolved, 6)
            &&& spec_room_dropped(none, 1, watched, claimed, resolved, 7)
            &&& spec_drop_of(watched, claimed, resolved, 5) == RoomDrop {
                room: 5,
                unwatch: true,
                tell_hooks: false,
                close: false,
            }
            &&& spec_drop_of(watched, claimed, resolved, 6) == RoomDrop {
                room: 6,
                unwatch: false,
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
    // `contains` is an `exists` over a list's places, so name the one place
    // of each list.
    let watched = seq![5u64];
    let claimed = seq![6u64];
    let resolved = seq![7u64];
    assert(watched[0] == 5 && claimed[0] == 6 && resolved[0] == 7);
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
    if 0 <= at < shown.len() && shown[at] == (ShownRoom { account, room }) {
        assert(shown[at].account == account && shown[at].room == room);
        assert(spec_shown(shown, account, room));
    }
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
    if kept_watched.contains(room) {
        assert(watched.contains(room));
        assert(spec_held(watched, claimed, resolved, room));
    }
    if kept_claimed.contains(room) {
        assert(claimed.contains(room));
        assert(spec_held(watched, claimed, resolved, room));
    }
    if kept_resolved.contains(room) {
        assert(resolved.contains(room));
        assert(spec_held(watched, claimed, resolved, room));
    }
}

/// GT-14, the restatement of 2026-12-14, one way. [`rooms_dropped`]'s
/// three clauses on the lists were frozen over the places of each list
/// and stand over its rooms now. Whatever the lists and the answer, the
/// clause over places (on the left, as it was frozen) gives the clause
/// the contract states (on the right): a room a list names stands at one
/// of its places.
pub proof fn lemma_gt14_by_place_gives_by_room(
    shown: Seq<ShownRoom>,
    account: u64,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
)
    ensures
        (forall|w: int|
            0 <= w < watched.len() ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == watched[w]) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] watched[w]
                    && drops[i].unwatch)) ==> (forall|room: u64|
            #![trigger watched.contains(room)]
            watched.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].unwatch)),
        (forall|c: int|
            0 <= c < claimed.len() ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == claimed[c]) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] claimed[c]
                    && drops[i].close)) ==> (forall|room: u64|
            #![trigger claimed.contains(room)]
            claimed.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].close)),
        (forall|r: int|
            0 <= r < resolved.len() ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == resolved[r]) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] resolved[r]
                    && drops[i].tell_hooks)) ==> (forall|room: u64|
            #![trigger resolved.contains(room)]
            resolved.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].tell_hooks)),
{
    if forall|w: int|
        0 <= w < watched.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == watched[w]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] watched[w]
                && drops[i].unwatch) {
        assert forall|room: u64| #![trigger watched.contains(room)] watched.contains(room) implies (
        exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == room) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].unwatch) by {
            let w = choose|w: int| 0 <= w < watched.len() && watched[w] == room;
            assert(watched[w] == room);
        }
    }
    if forall|c: int|
        0 <= c < claimed.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == claimed[c]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] claimed[c]
                && drops[i].close) {
        assert forall|room: u64| #![trigger claimed.contains(room)] claimed.contains(room) implies (
        exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == room) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].close) by {
            let c = choose|c: int| 0 <= c < claimed.len() && claimed[c] == room;
            assert(claimed[c] == room);
        }
    }
    if forall|r: int|
        0 <= r < resolved.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == resolved[r]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == #[trigger] resolved[r]
                && drops[i].tell_hooks) {
        assert forall|room: u64|
            #![trigger resolved.contains(room)]
            resolved.contains(room) implies (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == room) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].tell_hooks) by {
            let r = choose|r: int| 0 <= r < resolved.len() && resolved[r] == room;
            assert(resolved[r] == room);
        }
    }
}

/// GT-14, the restatement of 2026-12-14, the other way. The clause the
/// contract states gives, at any place `at` of a list, what the clause
/// over places said of that place: the room at a place of a list is a
/// room the list names. Holding at every place, this is the clause over
/// places itself. It is stated a place at a time because that clause,
/// as a goal, names its place only inside its two `exists`, so a proof
/// of it has no term to start from: the fault the restatement removes.
pub proof fn lemma_gt14_by_room_gives_by_place(
    shown: Seq<ShownRoom>,
    account: u64,
    watched: Seq<u64>,
    claimed: Seq<u64>,
    resolved: Seq<u64>,
    drops: Seq<RoomDrop>,
    at: int,
)
    ensures
        (forall|room: u64|
            #![trigger watched.contains(room)]
            watched.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].unwatch))
            && 0 <= at < watched.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == watched[at]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == watched[at] && drops[i].unwatch),
        (forall|room: u64|
            #![trigger claimed.contains(room)]
            claimed.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].close)) && 0
            <= at < claimed.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == claimed[at]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == claimed[at] && drops[i].close),
        (forall|room: u64|
            #![trigger resolved.contains(room)]
            resolved.contains(room) ==> (exists|s: int|
                0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                    == room) || (exists|i: int|
                0 <= i < drops.len() && (#[trigger] drops[i]).room == room && drops[i].tell_hooks))
            && 0 <= at < resolved.len() ==> (exists|s: int|
            0 <= s < shown.len() && (#[trigger] shown[s]).account == account && shown[s].room
                == resolved[at]) || (exists|i: int|
            0 <= i < drops.len() && (#[trigger] drops[i]).room == resolved[at]
                && drops[i].tell_hooks),
{
    if 0 <= at < watched.len() {
        assert(watched.contains(watched[at]));
    }
    if 0 <= at < claimed.len() {
        assert(claimed.contains(claimed[at]));
    }
    if 0 <= at < resolved.len() {
        assert(resolved.contains(resolved[at]));
    }
}

} // verus!
