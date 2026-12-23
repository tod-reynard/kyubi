// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What follows from the inbox's specification (component 110 of
//! [verification.md](../../../../docs/verification.md)), for the clauses of
//! [`super`]'s functions that say it in literal terms, and for its lemmas.
//! Proofs only.
#[cfg(verus_only)]
use super::scan::lemma_place_once;
#[cfg(verus_only)]
use super::sorting::{Key, spec_ascending, spec_key_before};
#[cfg(verus_only)]
use super::{
    Filter, Group, InboxRoom, Note, Row, spec_before, spec_gone, spec_grouped, spec_inbox,
    spec_kept_before, spec_kept_from, spec_latest, spec_newer, spec_notes, spec_notes_upto,
    spec_of_room, spec_part, spec_place_of, spec_reselected, spec_room_mention, spec_room_unread,
    spec_to_mark, spec_unread, spec_wanted,
};
#[cfg(verus_only)]
use crate::layout::AcctRef;
use vstd::prelude::*;

verus! {

/// Whether a group is that of its room, with its marks and messages.
pub(super) open spec fn spec_right(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
) -> bool {
    let r = group.room as int;
    &&& spec_grouped(rooms, notes, filter, show_read, r)
    &&& group.unread == spec_room_unread(rooms, notes, r)
    &&& group.mention == spec_room_mention(rooms, notes, r)
    &&& group.notes@ == spec_notes(rooms, notes, filter, show_read, r)
}

/// Whether `made` holds the groups of the rooms before place `upto`, in the
/// order of the rooms.
pub(super) open spec fn spec_made(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    made: Seq<Group>,
    upto: int,
) -> bool {
    &&& forall|k: int|
        0 <= k < made.len() ==> (#[trigger] made[k]).room < upto && spec_right(
            rooms,
            notes,
            filter,
            show_read,
            made[k],
        )
    &&& forall|j: int, k: int|
        0 <= j < k < made.len() ==> (#[trigger] made[j]).room < (#[trigger] made[k]).room
    &&& forall|r: int|
        0 <= r < upto && #[trigger] spec_grouped(rooms, notes, filter, show_read, r) ==> exists|
            k: int,
        |
            0 <= k < made.len() && (#[trigger] made[k]).room == r
}

/// The time the group of the room at place `r` stands by (IB-8).
pub(super) open spec fn spec_time(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> u64 {
    spec_latest(notes, spec_notes(rooms, notes, filter, show_read, r), rooms[r].at)
}

/// Whether `keys` sort the groups `made` as IB-8 has them: by the part, then
/// the later time, and then as they were made.
pub(super) open spec fn spec_keyed(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    made: Seq<Group>,
    keys: Seq<Key>,
) -> bool {
    &&& keys.len() == made.len()
    &&& forall|k: int|
        0 <= k < keys.len() ==> {
            let r = made[k].room as int;
            &&& (#[trigger] keys[k]).high == spec_part(rooms, notes, r)
            &&& keys[k].low == u64::MAX - spec_time(rooms, notes, filter, show_read, r)
            &&& keys[k].place == k
        }
}

/// A room without a group changes nothing of what is made.
pub(super) proof fn lemma_made_without(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    made: Seq<Group>,
    r: int,
)
    requires
        spec_made(rooms, notes, filter, show_read, made, r),
        !spec_grouped(rooms, notes, filter, show_read, r),
    ensures
        spec_made(rooms, notes, filter, show_read, made, r + 1),
{
}

/// The next room's group, and its key, come last.
pub(super) proof fn lemma_made_with(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    made: Seq<Group>,
    keys: Seq<Key>,
    group: Group,
    key: Key,
)
    requires
        spec_made(rooms, notes, filter, show_read, made, group.room as int),
        spec_keyed(rooms, notes, filter, show_read, made, keys),
        spec_right(rooms, notes, filter, show_read, group),
        key.high == spec_part(rooms, notes, group.room as int),
        key.low == u64::MAX - spec_time(rooms, notes, filter, show_read, group.room as int),
        key.place == made.len(),
    ensures
        spec_made(rooms, notes, filter, show_read, made.push(group), group.room + 1),
        spec_keyed(rooms, notes, filter, show_read, made.push(group), keys.push(key)),
{
    let more = made.push(group);
    assert forall|q: int|
        0 <= q < group.room + 1 && #[trigger] spec_grouped(
            rooms,
            notes,
            filter,
            show_read,
            q,
        ) implies exists|k: int| 0 <= k < more.len() && (#[trigger] more[k]).room == q by {
        if q < group.room {
            let k = choose|k: int| 0 <= k < made.len() && (#[trigger] made[k]).room == q;
            assert(more[k].room == q);
        } else {
            assert(more[made.len() as int].room == q);
        }
    }
}

/// Whether two groups say the same.
pub(super) open spec fn spec_alike(one: Group, other: Group) -> bool {
    &&& one.room == other.room
    &&& one.unread == other.unread
    &&& one.mention == other.mention
    &&& one.notes@ == other.notes@
}

/// Whether `groups` are those of `made` in the ascending order of `keys`.
pub(super) open spec fn spec_ordered(made: Seq<Group>, keys: Seq<Key>, groups: Seq<Group>) -> bool {
    exists|order: Seq<Key>| #[trigger] spec_ordered_by(made, keys, order, groups)
}

/// Whether `order` holds `keys` in ascending order, and `groups` the groups
/// at the places of `order`.
pub(super) open spec fn spec_ordered_by(
    made: Seq<Group>,
    keys: Seq<Key>,
    order: Seq<Key>,
    groups: Seq<Group>,
) -> bool {
    &&& forall|k: int| 0 <= k < order.len() ==> keys.contains(#[trigger] order[k])
    &&& forall|i: int| 0 <= i < keys.len() ==> order.contains(#[trigger] keys[i])
    &&& spec_ascending(order)
    &&& groups.len() == order.len()
    &&& forall|k: int|
        0 <= k < groups.len() ==> spec_alike(#[trigger] groups[k], made[order[k].place as int])
}

/// Whether a room that is not muted has a group by its own facts alone,
/// whatever messages are held (IB-7).
pub(super) open spec fn spec_counted(filter: Filter, room: InboxRoom) -> bool {
    match filter {
        Filter::All => room.invited || room.unread > 0 || room.notifying > 0 || room.mentions > 0,
        Filter::Mentions => !room.invited && room.mentions > 0,
        Filter::Direct => !room.invited && room.direct && room.unread > 0,
        Filter::Threads => false,
        Filter::Invites => room.invited,
    }
}

/// The groups in the order of their sorted keys are the inbox.
pub(super) proof fn lemma_sorted_is_the_inbox(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    made: Seq<Group>,
    keys: Seq<Key>,
    groups: Seq<Group>,
)
    requires
        spec_made(rooms, notes, filter, show_read, made, rooms.len() as int),
        spec_keyed(rooms, notes, filter, show_read, made, keys),
        spec_ordered(made, keys, groups),
    ensures
        spec_inbox(rooms, notes, filter, show_read, groups),
{
    let order = choose|order: Seq<Key>| #[trigger] spec_ordered_by(made, keys, order, groups);
    assert forall|k: int| 0 <= k < order.len() implies {
        let place = (#[trigger] order[k]).place as int;
        0 <= place < made.len() && order[k] == keys[place]
    } by {
        let i = choose|i: int| 0 <= i < keys.len() && keys[i] == order[k];
        assert(keys[i].place == i);
    }
    assert forall|r: int| #[trigger]
        spec_grouped(rooms, notes, filter, show_read, r) implies exists|k: int|
        0 <= k < groups.len() && (#[trigger] groups[k]).room == r by {
        let i = choose|i: int| 0 <= i < made.len() && (#[trigger] made[i]).room == r;
        assert(order.contains(keys[i]));
        let k = choose|k: int| 0 <= k < order.len() && order[k] == keys[i];
        assert(spec_alike(groups[k], made[order[k].place as int]));
        assert(groups[k].room == r);
    }
    assert forall|j: int, k: int| 0 <= j < k < groups.len() implies spec_before(
        rooms,
        notes,
        filter,
        show_read,
        (#[trigger] groups[j]).room as int,
        (#[trigger] groups[k]).room as int,
    ) by {
        assert(spec_key_before(order[j], order[k]));
        let a = order[j].place as int;
        let b = order[k].place as int;
        assert(keys[a] == order[j] && keys[b] == order[k]);
        assert(spec_alike(groups[j], made[a]) && spec_alike(groups[k], made[b]));
    }
}

/// What a group lists, up to a place: at most five messages, in order, each
/// wanted, and no wanted one passed over.
pub(super) proof fn lemma_notes_upto(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
)
    requires
        n <= notes.len() <= usize::MAX,
    ensures
        ({
            let list = spec_notes_upto(rooms, notes, filter, show_read, r, n);
            &&& list.len() <= 5
            &&& forall|a: int|
                0 <= a < list.len() ==> (#[trigger] list[a]) < n && spec_wanted(
                    rooms,
                    notes,
                    filter,
                    show_read,
                    r,
                    list[a] as int,
                )
            &&& forall|a: int, b: int|
                0 <= a < b < list.len() ==> (#[trigger] list[a]) < (#[trigger] list[b])
            &&& forall|i: usize|
                i < n && #[trigger] spec_wanted(rooms, notes, filter, show_read, r, i as int)
                    ==> list.contains(i) || list.len() == 5 && forall|a: int|
                    0 <= a < 5 ==> (#[trigger] list[a]) < i
        }),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_notes_upto(rooms, notes, filter, show_read, r, m);
        let before = spec_notes_upto(rooms, notes, filter, show_read, r, m);
        let list = spec_notes_upto(rooms, notes, filter, show_read, r, n);
        assert forall|i: usize|
            i < n && #[trigger] spec_wanted(
                rooms,
                notes,
                filter,
                show_read,
                r,
                i as int,
            ) implies list.contains(i) || list.len() == 5 && forall|a: int|
            0 <= a < 5 ==> (#[trigger] list[a]) < i by {
            if i < m {
                if before.contains(i) {
                    let a = choose|a: int| 0 <= a < before.len() && before[a] == i;
                    assert(list[a] == i);
                }
            } else if before.len() < 5 {
                assert(list.last() == i);
            }
        }
    }
}

/// How many newer messages a room has only grows further down the list, by
/// at most one a message.
pub(super) proof fn lemma_newer_grows(notes: Seq<Note>, account: AcctRef, room: u64, n: nat, m: nat)
    requires
        n <= m <= notes.len(),
    ensures
        spec_newer(notes, account, room, n) <= spec_newer(notes, account, room, m),
        spec_newer(notes, account, room, m) <= m,
    decreases m,
{
    if n < m {
        lemma_newer_grows(notes, account, room, n, (m - 1) as nat);
    } else if m > 0 {
        lemma_newer_grows(notes, account, room, (m - 1) as nat, (m - 1) as nat);
    }
}

/// Whether a message is unread, by the place that counts for its room.
pub(super) proof fn lemma_unread_at(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int, r: int)
    requires
        0 <= i < notes.len(),
        spec_place_of(rooms, notes[i].account, notes[i].room, r),
    ensures
        spec_unread(rooms, notes, i) <==> !notes[i].done && (notes[i].thread is Some || spec_newer(
            notes,
            notes[i].account,
            notes[i].room,
            i as nat,
        ) < rooms[r].notifying),
{
    assert forall|q: int| spec_place_of(rooms, notes[i].account, notes[i].room, q) implies q
        == r by {
        lemma_place_once(rooms, notes[i].account, notes[i].room, q, r);
    }
}

/// A room is unread by its counts, or by a thread reply that is not done.
pub(super) proof fn lemma_unread_in_words(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int)
    requires
        0 <= r < rooms.len(),
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
    ensures
        spec_room_unread(rooms, notes, r) <==> !rooms[r].invited && (rooms[r].unread > 0
            || rooms[r].notifying > 0 || rooms[r].mentions > 0 || exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[r].account
                && notes[i].room == rooms[r].room && notes[i].thread is Some && !notes[i].done),
        spec_room_mention(rooms, notes, r) ==> spec_room_unread(rooms, notes, r),
        spec_room_mention(rooms, notes, r) && rooms[r].mentions == 0 ==> exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[r].account
                && notes[i].room == rooms[r].room && notes[i].mention && !notes[i].done,
{
    let room = rooms[r];
    if !room.invited {
        if exists|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i);
            lemma_unread_at(rooms, notes, i, r);
            assert(notes[i].account == room.account);
        }
        if exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
                == room.room && notes[i].thread is Some && !notes[i].done {
            let i = choose|i: int|
                0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account
                    && notes[i].room == room.room && notes[i].thread is Some && !notes[i].done;
            lemma_unread_at(rooms, notes, i, r);
            assert(spec_of_room(rooms, notes, r, i));
        }
        if spec_room_mention(rooms, notes, r) && room.mentions == 0 {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
                    && notes[i].mention;
            assert(notes[i].account == room.account);
        }
    }
}

/// What holds of one group (IB-5 to IB-7).
pub(super) open spec fn spec_worded(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
) -> bool {
    let room = rooms[group.room as int];
    &&& group.room < rooms.len()
    &&& group.notes@.len() <= 5
    &&& room.invited ==> group.notes@.len() == 0
    &&& forall|a: int|
        0 <= a < group.notes@.len() ==> {
            let i = (#[trigger] group.notes@[a]) as int;
            &&& i < notes.len()
            &&& notes[i].account == room.account
            &&& notes[i].room == room.room
            &&& a > 0 ==> group.notes@[a - 1] < i
            &&& !show_read ==> !notes[i].done
            &&& filter is Mentions ==> notes[i].mention
            &&& filter is Threads ==> notes[i].thread is Some
        }
    &&& group.unread <==> !room.invited && (room.unread > 0 || room.notifying > 0 || room.mentions
        > 0 || exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
            == room.room && notes[i].thread is Some && !notes[i].done)
    &&& group.mention ==> group.unread
    &&& room.mentions > 0 && !room.invited ==> group.mention
    &&& group.mention && room.mentions == 0 ==> exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
            == room.room && notes[i].mention && !notes[i].done
    &&& !room.muted && !room.silenced
    &&& filter is Invites ==> room.invited
    &&& filter is Mentions || filter is Direct || filter is Threads ==> !room.invited
    &&& filter is Direct ==> room.direct
    &&& filter is Threads ==> group.notes@.len() > 0
    &&& filter is Mentions && !show_read ==> group.mention
    &&& !show_read ==> room.invited || group.unread
}

/// A group is what [`spec_worded`] says.
pub(super) proof fn lemma_group_in_words(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
)
    requires
        notes.len() <= usize::MAX,
        spec_right(rooms, notes, filter, show_read, group),
    ensures
        spec_worded(rooms, notes, filter, show_read, group),
{
    let r = group.room as int;
    let list = group.notes@;
    lemma_notes_upto(rooms, notes, filter, show_read, r, notes.len());
    lemma_unread_in_words(rooms, notes, r);
    if list.len() > 0 {
        assert(spec_wanted(rooms, notes, filter, show_read, r, list[0] as int));
        assert(spec_of_room(rooms, notes, r, list[0] as int));
    }
}

/// What holds of a group and a later one (IB-7, IB-8).
pub(super) open spec fn spec_apart(rooms: Seq<InboxRoom>, first: Group, second: Group) -> bool {
    let one = rooms[first.room as int];
    let other = rooms[second.room as int];
    &&& one.account != other.account || one.room != other.room
    &&& other.invited ==> one.invited && one.at >= other.at
    &&& second.mention ==> one.invited || first.mention
    &&& second.unread ==> one.invited || first.unread
}

/// A group that stands before another is of another room, and in no later
/// part. Of an invitation, which lists nothing, the time is its own.
pub(super) proof fn lemma_order_in_words(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    first: Group,
    second: Group,
)
    requires
        notes.len() <= usize::MAX,
        spec_right(rooms, notes, filter, show_read, first),
        spec_right(rooms, notes, filter, show_read, second),
        spec_before(rooms, notes, filter, show_read, first.room as int, second.room as int),
    ensures
        spec_apart(rooms, first, second),
{
    let p = first.room as int;
    let q = second.room as int;
    lemma_group_in_words(rooms, notes, filter, show_read, first);
    lemma_group_in_words(rooms, notes, filter, show_read, second);
    if rooms[p].account == rooms[q].account && rooms[p].room == rooms[q].room {
        lemma_place_once(rooms, rooms[p].account, rooms[p].room, p, q);
    }
}

/// The inbox in literal terms: each group, and each two.
pub(super) proof fn lemma_inbox_in_words(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
)
    requires
        notes.len() <= usize::MAX,
        spec_inbox(rooms, notes, filter, show_read, groups),
    ensures
        forall|k: int|
            0 <= k < groups.len() ==> spec_worded(
                rooms,
                notes,
                filter,
                show_read,
                #[trigger] groups[k],
            ),
        forall|j: int, k: int|
            0 <= j < k < groups.len() ==> spec_apart(
                rooms,
                #[trigger] groups[j],
                #[trigger] groups[k],
            ),
{
    assert forall|k: int| 0 <= k < groups.len() implies spec_worded(
        rooms,
        notes,
        filter,
        show_read,
        #[trigger] groups[k],
    ) by {
        lemma_group_in_words(rooms, notes, filter, show_read, groups[k]);
    }
    assert forall|j: int, k: int| 0 <= j < k < groups.len() implies spec_apart(
        rooms,
        #[trigger] groups[j],
        #[trigger] groups[k],
    ) by {
        lemma_order_in_words(rooms, notes, filter, show_read, groups[j], groups[k]);
    }
}

/// Without the read messages, a room that has a group and is no invitation is
/// unread: a message listed under it is.
pub(super) proof fn lemma_listed_is_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int)
    requires
        spec_grouped(rooms, notes, Filter::All, false, r),
        !rooms[r].invited,
    ensures
        spec_room_unread(rooms, notes, r),
{
    lemma_first_is_wanted(rooms, notes, Filter::All, false, r, notes.len());
}

/// Where a room lists messages up to a place, one of them is wanted.
proof fn lemma_first_is_wanted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
)
    ensures
        spec_notes_upto(rooms, notes, filter, show_read, r, n).len() > 0 ==> exists|i: int|
         #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_wanted(rooms, notes, filter, show_read, r, i),
    decreases n,
{
    if 0 < n <= notes.len() {
        lemma_first_is_wanted(rooms, notes, filter, show_read, r, (n - 1) as nat);
        if spec_wanted(rooms, notes, filter, show_read, r, n - 1) {
            assert(spec_of_room(rooms, notes, r, n - 1));
        }
    }
}

/// Where the inbox has the group of a room that has one.
pub(super) proof fn lemma_inbox_at(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
    r: int,
) -> (k: int)
    requires
        spec_inbox(rooms, notes, filter, show_read, groups),
        spec_grouped(rooms, notes, filter, show_read, r),
    ensures
        0 <= k < groups.len(),
        groups[k].room == r,
{
    choose|k: int| 0 <= k < groups.len() && (#[trigger] groups[k]).room == r
}

/// Two inboxes of the same have the same group at place `k`, where each has
/// one, if all before are the same; and if one has a group there, so has the
/// other.
pub(super) proof fn lemma_same_at(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    one: Seq<Group>,
    other: Seq<Group>,
    k: int,
)
    requires
        spec_inbox(rooms, notes, filter, show_read, one),
        spec_inbox(rooms, notes, filter, show_read, other),
        0 <= k < one.len(),
    ensures
        k < other.len(),
        one[k].room == other[k].room,
    decreases k,
{
    assert forall|j: int| 0 <= j < k implies j < other.len() && (#[trigger] one[j]).room
        == other[j].room by {
        lemma_same_at(rooms, notes, filter, show_read, one, other, j);
    }
    let r = one[k].room as int;
    let m = lemma_inbox_at(rooms, notes, filter, show_read, other, r);
    if m < k {
        assert(one[m].room == r);
        assert(spec_before(rooms, notes, filter, show_read, r, r));
    }
    if m > k {
        let q = other[k].room as int;
        assert(spec_before(rooms, notes, filter, show_read, q, r));
        assert(spec_grouped(rooms, notes, filter, show_read, q));
        let n = lemma_inbox_at(rooms, notes, filter, show_read, one, q);
        if n < k {
            assert(other[n].room == q);
            assert(spec_before(rooms, notes, filter, show_read, q, q));
        }
        if n > k {
            assert(spec_before(rooms, notes, filter, show_read, r, q));
        }
    }
}

/// What "Mark all read" covers, up to a group (IB-9).
pub(super) proof fn lemma_to_mark(rooms: Seq<InboxRoom>, groups: Seq<Group>, n: nat)
    requires
        n <= groups.len(),
    ensures
        ({
            let places = spec_to_mark(rooms, groups, n);
            &&& places.len() <= n
            &&& forall|k: int|
                0 <= k < places.len() ==> (#[trigger] places[k]) < rooms.len()
                    && !rooms[places[k] as int].invited && exists|j: int|
                    0 <= j < n && (#[trigger] groups[j]).room == places[k] && groups[j].unread
            &&& forall|j: int|
                0 <= j < n && (#[trigger] groups[j]).unread && groups[j].room < rooms.len()
                    && !rooms[groups[j].room as int].invited ==> places.contains(groups[j].room)
        }),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_to_mark(rooms, groups, m);
        let before = spec_to_mark(rooms, groups, m);
        let places = spec_to_mark(rooms, groups, n);
        let last = groups[n - 1];
        assert forall|k: int| 0 <= k < places.len() implies (#[trigger] places[k]) < rooms.len()
            && !rooms[places[k] as int].invited && exists|j: int|
            0 <= j < n && (#[trigger] groups[j]).room == places[k] && groups[j].unread by {
            if k < before.len() {
                assert(places[k] == before[k]);
            } else {
                assert(groups[n - 1].room == places[k]);
            }
        }
        assert forall|j: int|
            0 <= j < n && (#[trigger] groups[j]).unread && groups[j].room < rooms.len()
                && !rooms[groups[j].room as int].invited implies places.contains(
            groups[j].room,
        ) by {
            if j < m {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == groups[j].room;
                assert(places[k] == groups[j].room);
            } else {
                assert(places.last() == last.room);
            }
        }
    }
}

/// The first row that is still there, from a place on (IB-12).
pub(super) proof fn lemma_kept_from(before: Seq<Row>, after: Seq<Row>, from: int)
    requires
        0 <= from,
    ensures
        spec_kept_from(before, after, from) matches Some(j) ==> from <= j < before.len()
            && after.contains(before[j]) && spec_gone(before, after, from, j),
        spec_kept_from(before, after, from) is None ==> spec_gone(
            before,
            after,
            from,
            before.len() as int,
        ),
    decreases before.len() - from,
{
    if from < before.len() && !after.contains(before[from]) {
        lemma_kept_from(before, after, from + 1);
    }
}

/// The last row that is still there, before a place (IB-12).
pub(super) proof fn lemma_kept_before(before: Seq<Row>, after: Seq<Row>, upto: int)
    requires
        0 <= upto <= before.len(),
    ensures
        spec_kept_before(before, after, upto) matches Some(j) ==> 0 <= j < upto && after.contains(
            before[j],
        ) && spec_gone(before, after, j + 1, upto),
        spec_kept_before(before, after, upto) is None ==> spec_gone(before, after, 0, upto),
    decreases upto,
{
    if 0 < upto && !after.contains(before[upto - 1]) {
        lemma_kept_before(before, after, upto - 1);
    }
}

/// Where the selection stands, one clause a case (IB-12).
pub(super) proof fn lemma_reselected_in_words(
    before: Seq<Row>,
    at: int,
    after: Seq<Row>,
    to: Option<usize>,
)
    requires
        0 <= at,
        spec_reselected(before, at, after, to),
    ensures
        to is None <==> after.len() == 0,
        to matches Some(p) ==> p < after.len(),
        at < before.len() && after.contains(before[at]) ==> to is Some && after[to->0 as int]
            == before[at],
        forall|j: int|
            at < j < before.len() && after.contains(#[trigger] before[j]) && spec_gone(
                before,
                after,
                at,
                j,
            ) ==> to is Some && after[to->0 as int] == before[j],
        forall|j: int|
            0 <= j < at < before.len() && after.contains(#[trigger] before[j]) && spec_gone(
                before,
                after,
                j + 1,
                before.len() as int,
            ) ==> to is Some && after[to->0 as int] == before[j],
        at >= before.len() && after.len() > 0 ==> to == Some(0usize),
        spec_gone(before, after, 0, before.len() as int) && after.len() > 0 ==> to == Some(0usize),
{
    lemma_kept_from(before, after, at);
    if at < before.len() {
        lemma_kept_before(before, after, at);
    }
}

} // verus!
