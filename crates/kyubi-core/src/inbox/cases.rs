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
    Filter, Group, InboxRoom, Note, Row, lemma_ib8_the_time_of_a_group, spec_all_wanted,
    spec_before, spec_by_time, spec_first_mention, spec_further, spec_gone, spec_group_time,
    spec_grouped, spec_inbox, spec_kept_before, spec_kept_from, spec_mentions, spec_more,
    spec_notes, spec_notifies, spec_of_room, spec_opens, spec_part, spec_place_of, spec_reselected,
    spec_room_mention, spec_room_unread, spec_to_mark, spec_unread, spec_wanted, spec_wanted_upto,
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
    &&& group.mentions == spec_mentions(rooms, notes, filter, r, notes.len())
    &&& group.notes@ == spec_notes(rooms, notes, filter, show_read, r)
    &&& group.more == spec_more(rooms, notes, filter, show_read, r)
    &&& group.further == spec_further(rooms, r)
    &&& group.opens == spec_opens(rooms, notes, filter, show_read, r)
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
    spec_group_time(notes, spec_notes(rooms, notes, filter, show_read, r), rooms[r].at)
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
    &&& one.mentions == other.mentions
    &&& one.notes@ == other.notes@
    &&& one.more == other.more
    &&& one.further == other.further
    &&& one.opens == other.opens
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

/// What is wanted of a room up to a place: each such message, in order, and no
/// other (IB-5).
pub(super) proof fn lemma_wanted_places(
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
            let list = spec_wanted_upto(rooms, notes, filter, show_read, r, n);
            &&& list.len() <= n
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
                    ==> list.contains(i)
        }),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_wanted_places(rooms, notes, filter, show_read, r, m);
        let before = spec_wanted_upto(rooms, notes, filter, show_read, r, m);
        let list = spec_wanted_upto(rooms, notes, filter, show_read, r, n);
        assert forall|i: usize|
            i < n && #[trigger] spec_wanted(
                rooms,
                notes,
                filter,
                show_read,
                r,
                i as int,
            ) implies list.contains(i) by {
            if i < m {
                let a = choose|a: int| 0 <= a < before.len() && before[a] == i;
                assert(list[a] == i);
            } else {
                assert(list.last() == i);
            }
        }
    }
}

/// One message more at the end changes the first mention only where there was
/// none (IB-19).
pub(super) proof fn lemma_first_mention_push(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    list: Seq<usize>,
    more: usize,
    from: int,
)
    requires
        0 <= from <= list.len(),
    ensures
        spec_first_mention(rooms, notes, list.push(more), from) == match spec_first_mention(
            rooms,
            notes,
            list,
            from,
        ) {
            Some(i) => Some(i),
            None => if notes[more as int].mention && spec_unread(rooms, notes, more as int) {
                Some(more)
            } else {
                None
            },
        },
    decreases list.len() - from,
{
    reveal_with_fuel(spec_first_mention, 2);
    if from < list.len() {
        assert(list.push(more)[from] == list[from]);
        lemma_first_mention_push(rooms, notes, list, more, from + 1);
    }
}

/// Whether a message is unread, by the place that counts for its room (IB-4).
pub(super) proof fn lemma_unread_at(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int, r: int)
    requires
        0 <= i < notes.len(),
        spec_place_of(rooms, notes[i].account, notes[i].room, r),
    ensures
        spec_unread(rooms, notes, i) <==> !notes[i].done && spec_notifies(rooms[r], notes[i]),
{
    assert forall|q: int| spec_place_of(rooms, notes[i].account, notes[i].room, q) implies q
        == r by {
        lemma_place_once(rooms, notes[i].account, notes[i].room, q, r);
    }
}

/// Something of a room is wanted up to a place exactly where a message is
/// (IB-5).
pub(super) proof fn lemma_some_wanted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
)
    requires
        n <= notes.len(),
    ensures
        spec_wanted_upto(rooms, notes, filter, show_read, r, n).len() > 0 <==> exists|i: int|
            0 <= i < n && #[trigger] spec_wanted(rooms, notes, filter, show_read, r, i),
    decreases n,
{
    if n > 0 {
        lemma_some_wanted(rooms, notes, filter, show_read, r, (n - 1) as nat);
    }
}

/// The first unread mention of a list, from a place on (IB-19).
pub(super) proof fn lemma_first_mention(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    list: Seq<usize>,
    from: int,
)
    requires
        0 <= from <= list.len(),
    ensures
        match spec_first_mention(rooms, notes, list, from) {
            Some(o) => exists|k: int|
                from <= k < list.len() && #[trigger] list[k] == o && notes[o as int].mention
                    && spec_unread(rooms, notes, o as int) && forall|j: int|
                    from <= j < k ==> !(notes[#[trigger] list[j] as int].mention && spec_unread(
                        rooms,
                        notes,
                        list[j] as int,
                    )),
            None => forall|j: int|
                from <= j < list.len() ==> !(notes[#[trigger] list[j] as int].mention
                    && spec_unread(rooms, notes, list[j] as int)),
        },
    decreases list.len() - from,
{
    if from < list.len() {
        if notes[list[from] as int].mention && spec_unread(rooms, notes, list[from] as int) {
            assert(list[from] == list[from]);
        } else {
            lemma_first_mention(rooms, notes, list, from + 1);
        }
    }
}

/// The unread mentions of a room up to a place, beside what is wanted of it
/// (IB-21).
pub(super) proof fn lemma_mentions(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
)
    requires
        n <= notes.len(),
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
    ensures
        ({
            let count = spec_mentions(rooms, notes, filter, r, n);
            let wanted = spec_wanted_upto(rooms, notes, filter, show_read, r, n);
            &&& count <= wanted.len()
            &&& count > 0 <==> exists|i: int|
                0 <= i < n && #[trigger] spec_wanted(rooms, notes, filter, show_read, r, i)
                    && spec_unread(rooms, notes, i) && notes[i].mention
            &&& filter is Mentions && !show_read ==> count == wanted.len()
        }),
    decreases n,
{
    if n > 0 {
        let i = n - 1;
        lemma_mentions(rooms, notes, filter, show_read, r, (n - 1) as nat);
        if spec_of_room(rooms, notes, r, i) {
            lemma_unread_at(rooms, notes, i, r);
        }
    }
}

/// What a group lists, message by message (IB-5).
pub(super) open spec fn spec_lists_right(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
) -> bool {
    let room = rooms[group.room as int];
    let list = group.notes@;
    &&& group.room < rooms.len()
    &&& list.len() + group.more <= notes.len()
    &&& room.whole ==> group.more == 0
    &&& !room.whole ==> list.len() <= 5
    &&& group.more > 0 ==> list.len() == 5
    &&& room.invited ==> list.len() == 0 && group.more == 0
    &&& forall|a: int|
        0 <= a < list.len() ==> {
            let i = (#[trigger] list[a]) as int;
            &&& i < notes.len()
            &&& notes[i].account == room.account
            &&& notes[i].room == room.room
            &&& a > 0 ==> list[a - 1] < i
            &&& room.mentions_only ==> notes[i].loud || notes[i].stands
            &&& room.silenced ==> notes[i].stands
            &&& !show_read ==> !notes[i].done
            &&& filter is Mentions ==> notes[i].mention
            &&& filter is Threads ==> notes[i].thread is Some
        }
}

/// A wanted message is listed, or is one of the further ones and behind the
/// five (IB-5).
pub(super) proof fn lemma_none_is_passed_over(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
)
    requires
        notes.len() <= usize::MAX,
        spec_wanted(rooms, notes, filter, show_read, r, i),
    ensures
        ({
            let list = spec_notes(rooms, notes, filter, show_read, r);
            list.contains(i as usize) || spec_more(rooms, notes, filter, show_read, r) > 0
                && !rooms[r].whole && list.len() == 5 && forall|k: int|
                0 <= k < 5 ==> (#[trigger] list[k]) < i
        }),
{
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    let list = spec_notes(rooms, notes, filter, show_read, r);
    lemma_wanted_places(rooms, notes, filter, show_read, r, notes.len());
    assert(spec_wanted(rooms, notes, filter, show_read, r, (i as usize) as int));
    let a = choose|a: int| 0 <= a < all.len() && all[a] == i as usize;
    if a < list.len() {
        assert(list[a] == i as usize);
    } else {
        assert forall|k: int| 0 <= k < 5 implies (#[trigger] list[k]) < i by {
            assert(all[k] < all[a]);
        }
    }
}

/// A group lists what it says it does.
pub(super) proof fn lemma_lists_right(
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
        spec_lists_right(rooms, notes, filter, show_read, group),
{
    let r = group.room as int;
    let room = rooms[r];
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    let list = group.notes@;
    lemma_wanted_places(rooms, notes, filter, show_read, r, notes.len());
    if all.len() > 0 {
        assert(spec_wanted(rooms, notes, filter, show_read, r, all[0] as int));
    }
    assert(forall|a: int| 0 <= a < list.len() ==> #[trigger] list[a] == all[a]);
    assert forall|a: int| 0 <= a < list.len() implies {
        let i = (#[trigger] list[a]) as int;
        &&& i < notes.len()
        &&& notes[i].account == room.account
        &&& notes[i].room == room.room
        &&& a > 0 ==> list[a - 1] < i
        &&& room.mentions_only ==> notes[i].loud || notes[i].stands
        &&& room.silenced ==> notes[i].stands
        &&& !show_read ==> !notes[i].done
        &&& filter is Mentions ==> notes[i].mention
        &&& filter is Threads ==> notes[i].thread is Some
    } by {
        assert(spec_wanted(rooms, notes, filter, show_read, r, all[a] as int));
        if a > 0 {
            assert(all[a - 1] < all[a]);
        }
    }
}

/// Whether some unread message of the room is held, and a mention where
/// `mention`, in literal terms.
pub(super) open spec fn spec_some_unread(room: InboxRoom, notes: Seq<Note>, mention: bool) -> bool {
    !room.invited && exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
            == room.room && !notes[i].done && (mention ==> notes[i].mention) && (notes[i].stands
            || !room.silenced && (notes[i].loud || !room.mentions_only))
}

/// What marks a room, or an invitation, in literal terms (IB-6).
pub(super) proof fn lemma_some_unread(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    r: int,
    mention: bool,
)
    requires
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
    ensures
        spec_some_unread(rooms[r], notes, mention) <==> exists|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && (mention
                ==> notes[i].mention),
{
    let room = rooms[r];
    if spec_some_unread(room, notes, mention) {
        let i = choose|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
                == room.room && !notes[i].done && (mention ==> notes[i].mention) && (notes[i].stands
                || !room.silenced && (notes[i].loud || !room.mentions_only));
        lemma_unread_at(rooms, notes, i, r);
        assert(spec_of_room(rooms, notes, r, i));
    }
    if exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && (mention
            ==> notes[i].mention) {
        let i = choose|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && (mention
                ==> notes[i].mention);
        lemma_unread_at(rooms, notes, i, r);
        assert(notes[i].account == room.account);
    }
}

/// The marks of a group, what it is of, what its heading opens and its number
/// of mentions, in literal terms (IB-6, IB-7, IB-19, IB-21).
pub(super) open spec fn spec_headed_right(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
) -> bool {
    let room = rooms[group.room as int];
    let list = group.notes@;
    &&& group.further <==> room.further && room.missing > 0 && !room.invited && !room.silenced
    &&& group.unread <==> group.further || spec_some_unread(room, notes, false)
    &&& group.mention <==> group.further && room.missing_mentions > 0 || spec_some_unread(
        room,
        notes,
        true,
    )
    &&& room.invited <==> filter is Invites
    &&& !room.invited ==> !room.muted
    &&& !room.invited ==> list.len() > 0 || group.further
    &&& !room.invited && room.silenced ==> list.len() > 0 && !group.further
    &&& filter is Direct ==> room.direct
    &&& filter is Mentions ==> list.len() > 0 || room.missing_mentions > 0
    &&& filter is Threads ==> list.len() > 0
    &&& !show_read && !room.invited ==> group.unread
}

/// A group is marked as [`spec_headed_right`] says.
pub(super) proof fn lemma_headed_right(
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
        spec_headed_right(rooms, notes, filter, show_read, group),
{
    let r = group.room as int;
    lemma_some_unread(rooms, notes, r, false);
    lemma_some_unread(rooms, notes, r, true);
    lemma_some_wanted(rooms, notes, filter, show_read, r, notes.len());
    if group.notes@.len() > 0 {
        let i = choose|i: int|
            0 <= i < notes.len() && #[trigger] spec_wanted(rooms, notes, filter, show_read, r, i);
        assert(spec_of_room(rooms, notes, r, i));
    }
}

/// What the heading of a group opens, in literal terms (IB-19).
pub(super) open spec fn spec_opens_right(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    group: Group,
) -> bool {
    let room = rooms[group.room as int];
    let list = group.notes@;
    &&& group.opens is None <==> list.len() == 0
    &&& group.opens matches Some(o) ==> {
        &&& o < notes.len()
        &&& list[0] <= o
        &&& o != list[0] ==> notes[o as int].mention && !notes[o as int].done
        &&& list.contains(o) || group.more > 0
    }
    &&& forall|i: int|
        0 <= i < notes.len() ==> {
            let note = #[trigger] notes[i];
            ({
                &&& !room.invited && note.account == room.account && note.room == room.room
                &&& note.mention && !note.done
                &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
                &&& filter is Threads ==> note.thread is Some
            }) ==> (group.opens matches Some(o) && o <= i && notes[o as int].mention
                && !notes[o as int].done)
        }
}

/// How many mentions a group counts, in literal terms (IB-21).
pub(super) open spec fn spec_counts_right(
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
) -> bool {
    &&& group.mentions <= group.notes@.len() + group.more
    &&& group.mentions > 0 <==> (group.opens matches Some(o) && notes[o as int].mention
        && !notes[o as int].done)
    &&& group.mentions > 0 ==> group.mention
    &&& group.mention && !group.further && !(filter is Threads) ==> group.mentions > 0
    &&& filter is Mentions && !show_read ==> group.mentions == group.notes@.len() + group.more
}

/// Whether a message is an unread mention that is wanted of the room.
spec fn spec_called(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
) -> bool {
    spec_wanted(rooms, notes, filter, show_read, r, i) && spec_unread(rooms, notes, i)
        && notes[i].mention
}

/// What is opened of a room: the first of its unread mentions, or else the
/// first of its messages (IB-19).
proof fn lemma_opened(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
)
    requires
        notes.len() <= usize::MAX,
    ensures
        ({
            let all = spec_all_wanted(rooms, notes, filter, show_read, r);
            let opens = spec_opens(rooms, notes, filter, show_read, r);
            &&& opens is None <==> all.len() == 0
            &&& opens matches Some(o) ==> {
                &&& all.contains(o)
                &&& all[0] <= o < notes.len()
                &&& spec_wanted(rooms, notes, filter, show_read, r, o as int)
                &&& o != all[0] ==> spec_called(rooms, notes, filter, show_read, r, o as int)
            }
            &&& forall|i: int| #[trigger]
                spec_called(rooms, notes, filter, show_read, r, i) ==> opens is Some && opens->0
                    <= i && spec_called(rooms, notes, filter, show_read, r, opens->0 as int)
        }),
{
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    let opens = spec_opens(rooms, notes, filter, show_read, r);
    lemma_wanted_places(rooms, notes, filter, show_read, r, notes.len());
    lemma_first_mention(rooms, notes, all, 0);
    if let Some(o) = opens {
        let a = choose|a: int| 0 <= a < all.len() && #[trigger] all[a] == o;
        assert(spec_wanted(rooms, notes, filter, show_read, r, all[a] as int));
        if a > 0 {
            assert(all[0] < all[a]);
        }
    }
    assert forall|i: int| #[trigger]
        spec_called(rooms, notes, filter, show_read, r, i) implies opens is Some && opens->0 <= i
        && spec_called(rooms, notes, filter, show_read, r, opens->0 as int) by {
        assert(spec_wanted(rooms, notes, filter, show_read, r, (i as usize) as int));
        let a = choose|a: int| 0 <= a < all.len() && all[a] == i as usize;
        assert(notes[all[a] as int].mention);
        let k = choose|k: int|
            0 <= k < all.len() && #[trigger] all[k] == opens->0 && forall|j: int|
                0 <= j < k ==> !(notes[#[trigger] all[j] as int].mention && spec_unread(
                    rooms,
                    notes,
                    all[j] as int,
                ));
        if k < a {
            assert(all[k] < all[a]);
        }
    }
}

/// Which messages are unread mentions wanted of a room, in literal terms.
proof fn lemma_called(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
)
    requires
        0 <= i < notes.len(),
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
    ensures
        spec_called(rooms, notes, filter, show_read, r, i) <==> {
            &&& !rooms[r].invited && notes[i].account == rooms[r].account && notes[i].room
                == rooms[r].room
            &&& notes[i].mention && !notes[i].done
            &&& notes[i].stands || !rooms[r].silenced && (!rooms[r].mentions_only || notes[i].loud)
            &&& filter is Threads ==> notes[i].thread is Some
        },
{
    if spec_of_room(rooms, notes, r, i) {
        lemma_unread_at(rooms, notes, i, r);
    }
}

/// A group opens and counts as [`spec_opens_right`] and [`spec_counts_right`]
/// say.
pub(super) proof fn lemma_opens_right(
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
        spec_opens_right(rooms, notes, filter, group),
        spec_counts_right(notes, filter, show_read, group),
{
    let r = group.room as int;
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    let list = group.notes@;
    lemma_opened(rooms, notes, filter, show_read, r);
    lemma_mentions(rooms, notes, filter, show_read, r, notes.len());
    lemma_some_unread(rooms, notes, r, true);
    assert forall|i: int| 0 <= i < notes.len() implies {
        let room = rooms[r];
        let note = #[trigger] notes[i];
        spec_called(rooms, notes, filter, show_read, r, i) <==> {
            &&& !room.invited && note.account == room.account && note.room == room.room
            &&& note.mention && !note.done
            &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
            &&& filter is Threads ==> note.thread is Some
        }
    } by {
        lemma_called(rooms, notes, filter, show_read, r, i);
    }
    if let Some(o) = group.opens {
        let a = choose|a: int| 0 <= a < all.len() && #[trigger] all[a] == o;
        if a < list.len() {
            assert(list[a] == o);
        }
        assert(list[0] == all[0]);
    }
}

/// What holds of a group and a later one (IB-7, IB-8).
pub(super) open spec fn spec_apart(rooms: Seq<InboxRoom>, first: Group, second: Group) -> bool {
    let one = rooms[first.room as int];
    let other = rooms[second.room as int];
    &&& one.account != other.account || one.room != other.room
    &&& other.invited ==> one.at >= other.at
    &&& second.mention ==> first.mention
    &&& second.unread ==> first.unread
}

/// The time of the first message a group lists, or its room's.
pub(super) open spec fn spec_first_time(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    group: Group,
) -> u64 {
    if group.notes@.len() > 0 {
        notes[group.notes@[0] as int].at
    } else {
        rooms[group.room as int].at
    }
}

/// In a list by time a group stands by its first message (IB-8).
pub(super) proof fn lemma_first_time(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    group: Group,
)
    requires
        notes.len() <= usize::MAX,
        spec_right(rooms, notes, filter, show_read, group),
        spec_by_time(notes),
    ensures
        spec_time(rooms, notes, filter, show_read, group.room as int) == spec_first_time(
            rooms,
            notes,
            group,
        ),
{
    let list = group.notes@;
    let at = rooms[group.room as int].at;
    lemma_wanted_places(rooms, notes, filter, show_read, group.room as int, notes.len());
    lemma_ib8_the_time_of_a_group(notes, list, at);
    if list.len() > 0 {
        let all = spec_all_wanted(rooms, notes, filter, show_read, group.room as int);
        let k = choose|k: int|
            0 <= k < list.len() && spec_group_time(notes, list, at)
                == notes[#[trigger] list[k] as int].at;
        assert(list[0] == all[0] && list[k] == all[k]);
        assert(notes[list[0] as int].at >= notes[list[k] as int].at);
    }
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
    lemma_headed_right(rooms, notes, filter, show_read, first);
    lemma_headed_right(rooms, notes, filter, show_read, second);
    lemma_lists_right(rooms, notes, filter, show_read, first);
    lemma_lists_right(rooms, notes, filter, show_read, second);
    if rooms[p].account == rooms[q].account && rooms[p].room == rooms[q].room {
        lemma_place_once(rooms, rooms[p].account, rooms[p].room, p, q);
    }
}

/// Of two groups with the same marks the first has the newer first message, in
/// a list by time (IB-8).
pub(super) proof fn lemma_first_messages_in_order(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
)
    requires
        notes.len() <= usize::MAX,
        spec_inbox(rooms, notes, filter, show_read, groups),
        spec_by_time(notes),
    ensures
        forall|j: int, k: int|
            0 <= j < k < groups.len() && (#[trigger] groups[j]).mention == (
            #[trigger] groups[k]).mention && groups[j].unread == groups[k].unread
                ==> spec_first_time(rooms, notes, groups[j]) >= spec_first_time(
                rooms,
                notes,
                groups[k],
            ),
{
    assert forall|j: int, k: int|
        0 <= j < k < groups.len() && (#[trigger] groups[j]).mention == (
        #[trigger] groups[k]).mention && groups[j].unread
            == groups[k].unread implies spec_first_time(rooms, notes, groups[j]) >= spec_first_time(
        rooms,
        notes,
        groups[k],
    ) by {
        lemma_first_time(rooms, notes, filter, show_read, groups[j]);
        lemma_first_time(rooms, notes, filter, show_read, groups[k]);
        assert(spec_before(
            rooms,
            notes,
            filter,
            show_read,
            groups[j].room as int,
            groups[k].room as int,
        ));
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
            0 <= k < groups.len() ==> {
                let group = #[trigger] groups[k];
                &&& spec_lists_right(rooms, notes, filter, show_read, group)
                &&& spec_headed_right(rooms, notes, filter, show_read, group)
                &&& spec_opens_right(rooms, notes, filter, group)
                &&& spec_counts_right(notes, filter, show_read, group)
            },
        forall|j: int, k: int|
            0 <= j < k < groups.len() ==> spec_apart(
                rooms,
                #[trigger] groups[j],
                #[trigger] groups[k],
            ),
{
    hide(spec_lists_right);
    hide(spec_headed_right);
    hide(spec_opens_right);
    hide(spec_counts_right);
    hide(spec_apart);
    assert forall|k: int| 0 <= k < groups.len() implies {
        let group = #[trigger] groups[k];
        &&& spec_lists_right(rooms, notes, filter, show_read, group)
        &&& spec_headed_right(rooms, notes, filter, show_read, group)
        &&& spec_opens_right(rooms, notes, filter, group)
        &&& spec_counts_right(notes, filter, show_read, group)
    } by {
        lemma_lists_right(rooms, notes, filter, show_read, groups[k]);
        lemma_headed_right(rooms, notes, filter, show_read, groups[k]);
        lemma_opens_right(rooms, notes, filter, show_read, groups[k]);
    }
    assert forall|j: int, k: int| 0 <= j < k < groups.len() implies spec_apart(
        rooms,
        #[trigger] groups[j],
        #[trigger] groups[k],
    ) by {
        lemma_order_in_words(rooms, notes, filter, show_read, groups[j], groups[k]);
    }
}

/// Every message a group's room should list is listed, or is one of the
/// further ones (IB-5).
pub(super) proof fn lemma_all_are_listed(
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
        forall|k: int, i: int|
            0 <= k < groups.len() && 0 <= i < notes.len() ==> {
                let room = rooms[(#[trigger] groups[k]).room as int];
                let note = #[trigger] notes[i];
                ({
                    &&& !room.invited && note.account == room.account && note.room == room.room
                    &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
                    &&& show_read || !note.done
                    &&& filter is Mentions ==> note.mention
                    &&& filter is Threads ==> note.thread is Some
                }) ==> groups[k].notes@.contains(i as usize) || groups[k].more > 0
                    && groups[k].notes@[4] < i
            },
{
    assert forall|k: int, i: int|
        0 <= k < groups.len() && 0 <= i < notes.len() && {
            let room = rooms[(#[trigger] groups[k]).room as int];
            let note = #[trigger] notes[i];
            &&& !room.invited && note.account == room.account && note.room == room.room
            &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
            &&& show_read || !note.done
            &&& filter is Mentions ==> note.mention
            &&& filter is Threads ==> note.thread is Some
        } implies groups[k].notes@.contains(i as usize) || groups[k].more > 0 && groups[k].notes@[4]
        < i by {
        let r = groups[k].room as int;
        assert(spec_grouped(rooms, notes, filter, show_read, r));
        lemma_unread_at(rooms, notes, i, r);
        lemma_none_is_passed_over(rooms, notes, filter, show_read, r, i);
    }
}

/// No room is left out: not one with a message that the filter wants, nor one
/// that is invited or was not looked through (IB-7).
pub(super) proof fn lemma_all_are_grouped(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
)
    requires
        spec_inbox(rooms, notes, filter, show_read, groups),
    ensures
        forall|r: int|
            #![trigger rooms[r]]
            0 <= r < rooms.len() && spec_place_of(rooms, rooms[r].account, rooms[r].room, r) && {
                let older = !rooms[r].invited && rooms[r].further && rooms[r].missing > 0
                    && !rooms[r].muted && !rooms[r].silenced;
                match filter {
                    Filter::All => older,
                    Filter::Mentions => older && rooms[r].missing_mentions > 0,
                    Filter::Direct => older && rooms[r].direct,
                    Filter::Threads => false,
                    Filter::Invites => rooms[r].invited,
                }
            } ==> exists|k: int| 0 <= k < groups.len() && (#[trigger] groups[k]).room == r,
        forall|r: int, i: int|
            0 <= i < notes.len() && #[trigger] spec_place_of(
                rooms,
                notes[i].account,
                notes[i].room,
                r,
            ) && {
                let room = rooms[r];
                let note = notes[i];
                &&& !room.muted && !room.invited
                &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
                &&& show_read || !note.done
                &&& match filter {
                    Filter::All => true,
                    Filter::Mentions => note.mention,
                    Filter::Direct => room.direct,
                    Filter::Threads => note.thread is Some,
                    Filter::Invites => false,
                }
            } ==> exists|k: int| 0 <= k < groups.len() && (#[trigger] groups[k]).room == r,
{
    assert forall|r: int|
        #![trigger rooms[r]]
        0 <= r < rooms.len() && spec_place_of(rooms, rooms[r].account, rooms[r].room, r) && {
            let older = !rooms[r].invited && rooms[r].further && rooms[r].missing > 0
                && !rooms[r].muted && !rooms[r].silenced;
            match filter {
                Filter::All => older,
                Filter::Mentions => older && rooms[r].missing_mentions > 0,
                Filter::Direct => older && rooms[r].direct,
                Filter::Threads => false,
                Filter::Invites => rooms[r].invited,
            }
        } implies exists|k: int| 0 <= k < groups.len() && (#[trigger] groups[k]).room == r by {
        assert(spec_grouped(rooms, notes, filter, show_read, r));
    }
    assert forall|r: int, i: int|
        0 <= i < notes.len() && #[trigger] spec_place_of(rooms, notes[i].account, notes[i].room, r)
            && {
            let room = rooms[r];
            let note = notes[i];
            &&& !room.muted && !room.invited
            &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
            &&& show_read || !note.done
            &&& match filter {
                Filter::All => true,
                Filter::Mentions => note.mention,
                Filter::Direct => room.direct,
                Filter::Threads => note.thread is Some,
                Filter::Invites => false,
            }
        } implies exists|k: int| 0 <= k < groups.len() && (#[trigger] groups[k]).room == r by {
        lemma_unread_at(rooms, notes, i, r);
        lemma_some_wanted(rooms, notes, filter, show_read, r, notes.len());
        assert(spec_wanted(rooms, notes, filter, show_read, r, i));
        assert(spec_grouped(rooms, notes, filter, show_read, r));
    }
}

/// Whether two lists of rooms are the same to the messages: the rooms stand at
/// the same places, and are set to notify of the same.
pub(super) open spec fn spec_same_homes(one: Seq<InboxRoom>, other: Seq<InboxRoom>) -> bool {
    &&& one.len() == other.len()
    &&& forall|q: int|
        0 <= q < one.len() ==> {
            &&& (#[trigger] one[q]).account == other[q].account
            &&& one[q].room == other[q].room
            &&& one[q].invited == other[q].invited
            &&& one[q].silenced == other[q].silenced
            &&& one[q].mentions_only == other[q].mentions_only
        }
}

/// The same place counts for a room in both.
pub(super) proof fn lemma_same_place(
    one: Seq<InboxRoom>,
    other: Seq<InboxRoom>,
    account: AcctRef,
    room: u64,
    r: int,
)
    requires
        spec_same_homes(one, other),
    ensures
        spec_place_of(one, account, room, r) == spec_place_of(other, account, room, r),
{
    if spec_place_of(one, account, room, r) {
        assert(one[r].account == account);
        assert forall|q: int| 0 <= q < r implies !((#[trigger] other[q]).account == account
            && other[q].room == room) by {
            assert(one[q].account == other[q].account);
        }
    }
    if spec_place_of(other, account, room, r) {
        assert(one[r].account == account);
    }
}

/// The same messages are unread in both.
pub(super) proof fn lemma_same_unread(
    one: Seq<InboxRoom>,
    other: Seq<InboxRoom>,
    notes: Seq<Note>,
    i: int,
)
    requires
        spec_same_homes(one, other),
    ensures
        spec_unread(one, notes, i) == spec_unread(other, notes, i),
{
    if 0 <= i < notes.len() {
        let note = notes[i];
        assert forall|r: int| #[trigger]
            spec_place_of(one, note.account, note.room, r) implies spec_place_of(
            other,
            note.account,
            note.room,
            r,
        ) && spec_notifies(one[r], note) == spec_notifies(other[r], note) by {
            lemma_same_place(one, other, note.account, note.room, r);
        }
        assert forall|r: int| #[trigger]
            spec_place_of(other, note.account, note.room, r) implies spec_place_of(
            one,
            note.account,
            note.room,
            r,
        ) by {
            lemma_same_place(one, other, note.account, note.room, r);
        }
    }
}

/// The same is wanted of a room, and the same mentions count, in both.
pub(super) proof fn lemma_same_wanted(
    one: Seq<InboxRoom>,
    other: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
)
    requires
        spec_same_homes(one, other),
        0 <= r < one.len(),
        n <= notes.len(),
    ensures
        spec_wanted_upto(one, notes, filter, show_read, r, n) == spec_wanted_upto(
            other,
            notes,
            filter,
            show_read,
            r,
            n,
        ),
        spec_mentions(one, notes, filter, r, n) == spec_mentions(other, notes, filter, r, n),
    decreases n,
{
    if n > 0 {
        assert(one[r].account == other[r].account);
        lemma_same_wanted(one, other, notes, filter, show_read, r, (n - 1) as nat);
        lemma_same_unread(one, other, notes, n - 1);
    }
}

/// The same mention of a list is the first in both.
pub(super) proof fn lemma_same_first(
    one: Seq<InboxRoom>,
    other: Seq<InboxRoom>,
    notes: Seq<Note>,
    list: Seq<usize>,
    from: int,
)
    requires
        spec_same_homes(one, other),
        0 <= from <= list.len(),
    ensures
        spec_first_mention(one, notes, list, from) == spec_first_mention(other, notes, list, from),
    decreases list.len() - from,
{
    if from < list.len() {
        lemma_same_unread(one, other, notes, list[from] as int);
        lemma_same_first(one, other, notes, list, from + 1);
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
