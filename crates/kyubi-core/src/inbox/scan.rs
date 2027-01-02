// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the inbox's groups are made from (component 110 of
//! [verification.md](../../../../docs/verification.md)): each message's room
//! and whether it is unread, found once for all groups (IB-4); which rooms
//! stand twice, found by a sort (IB-7); and one room's group (IB-5 to IB-7)
//! with the time and the part it stands by (IB-8).
#[cfg(verus_only)]
use super::cases::{
    lemma_first_mention_push, lemma_made_with, lemma_made_without, lemma_sorted_is_the_inbox,
    lemma_wanted_places, spec_alike, spec_keyed, spec_made, spec_ordered, spec_ordered_by,
    spec_right,
};
use super::sorting::{Key, sorted};
#[cfg(verus_only)]
use super::sorting::{spec_ascending, spec_key_before};
use super::{Filter, GROUP_NOTES, Group, InboxRoom, Note};
#[cfg(verus_only)]
use super::{
    spec_all_wanted, spec_first_mention, spec_further, spec_grouped, spec_inbox, spec_latest,
    spec_mentions, spec_more, spec_notes, spec_notifies, spec_of_room, spec_opens, spec_place_of,
    spec_room_mention, spec_room_unread, spec_unread, spec_unread_time, spec_wanted_upto,
};
use crate::layout::AcctRef;
use vstd::prelude::*;

verus! {

/// Whether no room is this one of this account.
pub(super) open spec fn spec_absent(rooms: Seq<InboxRoom>, account: AcctRef, room: u64) -> bool {
    forall|q: int|
        0 <= q < rooms.len() ==> !((#[trigger] rooms[q]).account == account && rooms[q].room
            == room)
}

/// What is known of a message before the groups are made.
pub(super) struct Found {
    /// The place that counts for its room, or the number of rooms where its
    /// room is not among them.
    pub home: usize,
    /// Whether it is unread.
    pub unread: bool,
}

/// Whether `found` says of each message it has reached where its room is and
/// whether it is unread.
pub(super) open spec fn spec_found(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    found: Seq<Found>,
) -> bool {
    forall|i: int|
        0 <= i < found.len() ==> {
            &&& i < notes.len()
            &&& (#[trigger] found[i]).home < rooms.len() ==> spec_place_of(
                rooms,
                notes[i].account,
                notes[i].room,
                found[i].home as int,
            )
            &&& found[i].home >= rooms.len() ==> spec_absent(rooms, notes[i].account, notes[i].room)
            &&& found[i].unread == spec_unread(rooms, notes, i)
        }
}

/// The key a room is sorted by to stand beside its own earlier places.
spec fn spec_room_key(rooms: Seq<InboxRoom>, r: int) -> Key {
    Key { high: rooms[r].account.spec_raw() as u64, low: rooms[r].room, place: r as usize }
}

/// Whether `order` holds the key of every room, and no other, in order.
spec fn spec_rooms_sorted(rooms: Seq<InboxRoom>, order: Seq<Key>) -> bool {
    &&& rooms.len() <= usize::MAX
    &&& forall|k: int|
        0 <= k < order.len() ==> (#[trigger] order[k]).place < rooms.len() && order[k]
            == spec_room_key(rooms, order[k].place as int)
    &&& forall|r: int| 0 <= r < rooms.len() ==> order.contains(#[trigger] spec_room_key(rooms, r))
    &&& spec_ascending(order)
}

/// Whether the room at place `r` stands at an earlier place too.
spec fn spec_twice(rooms: Seq<InboxRoom>, r: int) -> bool {
    exists|q: int|
        0 <= q < r && (#[trigger] rooms[q]).account == rooms[r].account && rooms[q].room
            == rooms[r].room
}

/// The first place of a room of an account, or the number of rooms where it
/// is not among them.
pub(super) fn place_of(rooms: &[InboxRoom], account: AcctRef, room: u64) -> (place: usize)
    ensures
        place <= rooms@.len(),
        place < rooms@.len() ==> spec_place_of(rooms@, account, room, place as int),
        place == rooms@.len() ==> spec_absent(rooms@, account, room),
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|q: int|
                0 <= q < at ==> !((#[trigger] rooms@[q]).account == account && rooms@[q].room
                    == room),
        decreases rooms@.len() - at,
    {
        if rooms[at].room == room && rooms[at].account.same(account) {
            return at;
        }
        at += 1;
    }
    at
}

/// Whether a message is one that its room is set to notify of.
fn notifies(room: InboxRoom, note: Note) -> (answer: bool)
    ensures
        answer == spec_notifies(room, note),
{
    note.stands || !room.silenced && (note.loud || !room.mentions_only)
}

/// Whether the message at place `at`, whose room counts at place `home`, is
/// unread.
pub(super) fn is_unread(rooms: &[InboxRoom], notes: &[Note], at: usize, home: usize) -> (unread:
    bool)
    requires
        at < notes@.len(),
        home < rooms@.len() ==> spec_place_of(
            rooms@,
            notes@[at as int].account,
            notes@[at as int].room,
            home as int,
        ),
        home >= rooms@.len() ==> spec_absent(
            rooms@,
            notes@[at as int].account,
            notes@[at as int].room,
        ),
    ensures
        unread == spec_unread(rooms@, notes@, at as int),
{
    let note = notes[at];
    proof {
        if home < rooms@.len() {
            assert forall|r: int| spec_place_of(rooms@, note.account, note.room, r) implies r
                == home by {
                lemma_place_once(rooms@, note.account, note.room, r, home as int);
            }
        }
    }
    !note.done && home < rooms.len() && notifies(rooms[home], note)
}

/// Where each message's room is, and whether the message is unread.
pub(super) fn read_notes(rooms: &[InboxRoom], notes: &[Note]) -> (found: Vec<Found>)
    ensures
        notes@.len() <= usize::MAX,
        found@.len() == notes@.len(),
        spec_found(rooms@, notes@, found@),
{
    let mut found: Vec<Found> = Vec::with_capacity(notes.len());
    while found.len() < notes.len()
        invariant
            found@.len() <= notes@.len() <= usize::MAX,
            spec_found(rooms@, notes@, found@),
        decreases notes@.len() - found@.len(),
    {
        let at = found.len();
        let home = place_of(rooms, notes[at].account, notes[at].room);
        let unread = is_unread(rooms, notes, at, home);
        found.push(Found { home, unread });
    }
    found
}

/// Whether the room at place `at` of the sorted rooms stands earlier among
/// the rooms too. The keys beside its own answer: an equal room has an equal
/// key, and is met at the first step back.
fn twice(rooms: &[InboxRoom], order: &[Key], at: usize) -> (answer: bool)
    requires
        spec_rooms_sorted(rooms@, order@),
        at < order@.len(),
    ensures
        answer == spec_twice(rooms@, order@[at as int].place as int),
{
    let key = order[at];
    let room = rooms[key.place];
    let mut back: usize = at;
    while back > 0 && order[back - 1].high == key.high && order[back - 1].low == key.low
        invariant
            spec_rooms_sorted(rooms@, order@),
            back <= at < order@.len(),
            key == order@[at as int],
            room == rooms@[key.place as int],
            forall|k: int|
                back <= k < at ==> {
                    let other = rooms@[(#[trigger] order@[k]).place as int];
                    !(other.account == room.account && other.room == room.room)
                },
        decreases back,
    {
        back -= 1;
        let other = rooms[order[back].place];
        if other.room == room.room && other.account.same(room.account) {
            assert(spec_key_before(order@[back as int], order@[at as int]));
            assert(rooms@[order@[back as int].place as int].account == room.account);
            return true;
        }
    }
    proof {
        let r = key.place as int;
        if spec_twice(rooms@, r) {
            let q = choose|q: int|
                0 <= q < r && (#[trigger] rooms@[q]).account == rooms@[r].account && rooms@[q].room
                    == rooms@[r].room;
            let other = spec_room_key(rooms@, q);
            assert(order@.contains(other));
            let k = choose|k: int| 0 <= k < order@.len() && order@[k] == other;
            assert(spec_key_before(other, key));
            if k > at {
                assert(spec_key_before(order@[at as int], order@[k]));
            }
            assert(k < back);
            if k < back - 1 {
                assert(spec_key_before(order@[k], order@[back - 1]));
            }
            assert(spec_key_before(order@[back - 1], order@[at as int]));
        }
    }
    false
}

/// Which places are the first of their room, in O(n log n).
pub(super) fn first_places(rooms: &[InboxRoom]) -> (firsts: Vec<bool>)
    ensures
        firsts@.len() == rooms@.len(),
        forall|r: int|
            0 <= r < rooms@.len() ==> #[trigger] firsts@[r] == spec_place_of(
                rooms@,
                rooms@[r].account,
                rooms@[r].room,
                r,
            ),
{
    let mut keys: Vec<Key> = Vec::with_capacity(rooms.len());
    let mut firsts: Vec<bool> = Vec::with_capacity(rooms.len());
    while keys.len() < rooms.len()
        invariant
            keys@.len() == firsts@.len(),
            keys@.len() <= rooms@.len(),
            rooms@.len() <= usize::MAX,
            forall|k: int| 0 <= k < keys@.len() ==> #[trigger] keys@[k] == spec_room_key(rooms@, k),
        decreases rooms@.len() - keys@.len(),
    {
        let place = keys.len();
        let room = rooms[place];
        keys.push(Key { high: u64::from(room.account.raw()), low: room.room, place });
        firsts.push(false);
    }
    let order = sorted(keys.as_slice());
    proof {
        lemma_rooms_sorted(rooms@, keys@, order@);
    }
    let mut at: usize = 0;
    while at < order.len()
        invariant
            at <= order@.len(),
            firsts@.len() == rooms@.len(),
            spec_rooms_sorted(rooms@, order@),
            forall|k: int|
                0 <= k < at ==> firsts@[(#[trigger] order@[k]).place as int] == !spec_twice(
                    rooms@,
                    order@[k].place as int,
                ),
        decreases order@.len() - at,
    {
        let place = order[at].place;
        let again = twice(rooms, order.as_slice(), at);
        proof {
            assert forall|k: int| 0 <= k < at implies (#[trigger] order@[k]).place != place by {
                assert(spec_key_before(order@[k], order@[at as int]));
            }
        }
        firsts[place] = !again;
        at += 1;
    }
    proof {
        assert forall|r: int| 0 <= r < rooms@.len() implies #[trigger] firsts@[r] == spec_place_of(
            rooms@,
            rooms@[r].account,
            rooms@[r].room,
            r,
        ) by {
            let key = spec_room_key(rooms@, r);
            assert(order@.contains(key));
            let k = choose|k: int| 0 <= k < order@.len() && order@[k] == key;
            assert(order@[k].place == r);
        }
    }
    firsts
}

/// The later of a time and those of the messages listed.
pub(super) fn latest(notes: &[Note], list: &[usize], at: u64) -> (time: u64)
    requires
        forall|k: int| 0 <= k < list@.len() ==> (#[trigger] list@[k]) < notes@.len(),
    ensures
        time == spec_latest(notes@, list@, at),
{
    let mut time = at;
    let mut k: usize = 0;
    while k < list.len()
        invariant
            k <= list@.len(),
            forall|k: int| 0 <= k < list@.len() ==> (#[trigger] list@[k]) < notes@.len(),
            time == spec_latest(notes@, list@.take(k as int), at),
        decreases list@.len() - k,
    {
        let of = notes[list[k]].at;
        proof {
            assert(list@.take(k + 1).drop_last() =~= list@.take(k as int));
        }
        if of > time {
            time = of;
        }
        k += 1;
    }
    proof {
        assert(list@.take(k as int) =~= list@);
    }
    time
}

/// The part of the inbox a group stands in, as a number.
pub(super) fn part(group: &Group) -> (part: u64)
    ensures
        part == if group.mention {
            0int
        } else if group.unread {
            1
        } else {
            2
        },
{
    if group.mention {
        0
    } else if group.unread {
        1
    } else {
        2
    }
}

/// Whether the filter and "Show read" let a message be listed under its room,
/// where that notifies of it.
fn wanted(note: Note, unread: bool, filter: Filter, show_read: bool) -> (answer: bool)
    ensures
        answer == {
            &&& show_read || unread
            &&& filter is Mentions ==> note.mention
            &&& filter is Threads ==> note.thread is Some
        },
{
    (show_read || unread) && match filter {
        Filter::Mentions => note.mention,
        Filter::Threads => note.thread.is_some(),
        Filter::All | Filter::Direct | Filter::Invites => true,
    }
}

/// The group the room at place `r` would have, with its marks and messages.
pub(super) fn group_of(
    rooms: &[InboxRoom],
    notes: &[Note],
    found: &[Found],
    filter: Filter,
    show_read: bool,
    r: usize,
) -> (group: Group)
    requires
        r < rooms@.len(),
        notes@.len() <= usize::MAX,
        spec_place_of(rooms@, rooms@[r as int].account, rooms@[r as int].room, r as int),
        found@.len() == notes@.len(),
        spec_found(rooms@, notes@, found@),
    ensures
        group.room == r,
        group.unread == spec_room_unread(rooms@, notes@, r as int),
        group.mention == spec_room_mention(rooms@, notes@, r as int),
        group.mentions == spec_mentions(rooms@, notes@, filter, r as int, notes@.len()),
        group.notes@ == spec_notes(rooms@, notes@, filter, show_read, r as int),
        group.more == spec_more(rooms@, notes@, filter, show_read, r as int),
        group.further == spec_further(rooms@, r as int),
        group.opens == spec_opens(rooms@, notes@, filter, show_read, r as int),
{
    let room = rooms[r];
    let mut list: Vec<usize> = Vec::new();
    let mut called: Option<usize> = None;
    let mut unread = false;
    let mut mention = false;
    let mut mentions: usize = 0;
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len() <= usize::MAX,
            r < rooms@.len(),
            room == rooms@[r as int],
            spec_place_of(rooms@, room.account, room.room, r as int),
            found@.len() == notes@.len(),
            spec_found(rooms@, notes@, found@),
            list@ == spec_wanted_upto(rooms@, notes@, filter, show_read, r as int, at as nat),
            called == spec_first_mention(rooms@, notes@, list@, 0),
            mentions <= at,
            mentions == spec_mentions(rooms@, notes@, filter, r as int, at as nat),
            unread <==> exists|i: int|
                0 <= i < at && #[trigger] spec_of_room(rooms@, notes@, r as int, i) && spec_unread(
                    rooms@,
                    notes@,
                    i,
                ),
            mention <==> exists|i: int|
                0 <= i < at && #[trigger] spec_of_room(rooms@, notes@, r as int, i) && spec_unread(
                    rooms@,
                    notes@,
                    i,
                ) && notes@[i].mention,
        decreases notes@.len() - at,
    {
        proof {
            lemma_home(rooms@, notes@, found@, r as int, at as int);
        }
        if !room.invited && found[at].home == r {
            let note = notes[at];
            let new = found[at].unread;
            assert(spec_of_room(rooms@, notes@, r as int, at as int));
            if new {
                unread = true;
                if note.mention {
                    mention = true;
                    if !matches!(filter, Filter::Threads) || note.thread.is_some() {
                        mentions += 1;
                    }
                }
            }
            if notifies(room, note) && wanted(note, new, filter, show_read) {
                proof {
                    lemma_first_mention_push(rooms@, notes@, list@, at, 0);
                }
                if called.is_none() && new && note.mention {
                    called = Some(at);
                }
                list.push(at);
            }
        }
        at += 1;
    }
    let further = !room.invited && !room.silenced && room.further && room.missing > 0;
    let opens = if called.is_some() {
        called
    } else if list.is_empty() {
        None
    } else {
        Some(list[0])
    };
    let mut more: usize = 0;
    if !room.whole && list.len() > GROUP_NOTES {
        more = list.len() - GROUP_NOTES;
        list.truncate(GROUP_NOTES);
    }
    Group {
        room: r,
        unread: further || unread,
        mention: further && room.missing_mentions > 0 || mention,
        mentions,
        notes: list,
        more,
        further,
        opens,
    }
}

/// Whether a room has the group that [`group_of`] made for it.
pub(super) fn is_grouped(
    rooms: &[InboxRoom],
    group: &Group,
    filter: Filter,
    Ghost(notes): Ghost<Seq<Note>>,
    Ghost(show_read): Ghost<bool>,
) -> (answer: bool)
    requires
        group.room < rooms@.len(),
        spec_place_of(
            rooms@,
            rooms@[group.room as int].account,
            rooms@[group.room as int].room,
            group.room as int,
        ),
        group.further == spec_further(rooms@, group.room as int),
        group.notes@ == spec_notes(rooms@, notes, filter, show_read, group.room as int),
    ensures
        answer == spec_grouped(rooms@, notes, filter, show_read, group.room as int),
{
    let room = rooms[group.room];
    let some = !group.notes.is_empty();
    let heard = !room.muted;
    match filter {
        Filter::All => heard && (some || group.further),
        Filter::Mentions => heard && (some || group.further && room.missing_mentions > 0),
        Filter::Direct => heard && room.direct && (some || group.further),
        Filter::Threads => heard && some,
        Filter::Invites => room.invited,
    }
}

/// The groups of the rooms that have one, in the order of the rooms, and the
/// keys they are sorted by.
fn made_groups(rooms: &[InboxRoom], notes: &[Note], filter: Filter, show_read: bool) -> (answer: (
    Vec<Group>,
    Vec<Key>,
))
    ensures
        notes@.len() <= usize::MAX,
        spec_made(rooms@, notes@, filter, show_read, answer.0@, rooms@.len() as int),
        spec_keyed(rooms@, notes@, filter, show_read, answer.0@, answer.1@),
{
    let found = read_notes(rooms, notes);
    let firsts = first_places(rooms);
    let mut made: Vec<Group> = Vec::new();
    let mut keys: Vec<Key> = Vec::new();
    let mut r: usize = 0;
    while r < rooms.len()
        invariant
            r <= rooms@.len(),
            made@.len() <= r,
            notes@.len() <= usize::MAX,
            found@.len() == notes@.len(),
            spec_found(rooms@, notes@, found@),
            firsts@.len() == rooms@.len(),
            forall|q: int|
                0 <= q < rooms@.len() ==> #[trigger] firsts@[q] == spec_place_of(
                    rooms@,
                    rooms@[q].account,
                    rooms@[q].room,
                    q,
                ),
            spec_made(rooms@, notes@, filter, show_read, made@, r as int),
            spec_keyed(rooms@, notes@, filter, show_read, made@, keys@),
        decreases rooms@.len() - r,
    {
        proof {
            if !spec_grouped(rooms@, notes@, filter, show_read, r as int) {
                lemma_made_without(rooms@, notes@, filter, show_read, made@, r as int);
            }
        }
        if firsts[r] {
            let room = rooms[r];
            let group = group_of(rooms, notes, found.as_slice(), filter, show_read, r);
            if is_grouped(rooms, &group, filter, Ghost(notes@), Ghost(show_read)) {
                proof {
                    lemma_wanted_places(rooms@, notes@, filter, show_read, r as int, notes@.len());
                    assert(spec_right(rooms@, notes@, filter, show_read, group));
                }
                let time = if group.notes.is_empty() {
                    room.at
                } else {
                    latest(notes, group.notes.as_slice(), 0)
                };
                let key = Key { high: part(&group), low: u64::MAX - time, place: made.len() };
                proof {
                    lemma_made_with(rooms@, notes@, filter, show_read, made@, keys@, group, key);
                }
                keys.push(key);
                made.push(group);
            }
        }
        r += 1;
    }
    (made, keys)
}

/// What is held of a room that is unread, for the next room (IB-10).
pub(super) struct Held {
    /// Whether a message is.
    pub some: bool,
    /// Whether a mention is.
    pub mention: bool,
    /// The later of the room's own time and those of these messages.
    pub time: u64,
}

/// What is held of the room at place `r` that is unread, but for entries that
/// stand.
pub(super) fn held_of(rooms: &[InboxRoom], notes: &[Note], found: &[Found], r: usize) -> (held:
    Held)
    requires
        r < rooms@.len(),
        spec_place_of(rooms@, rooms@[r as int].account, rooms@[r as int].room, r as int),
        found@.len() == notes@.len(),
        spec_found(rooms@, notes@, found@),
    ensures
        held.some <==> exists|i: int| #[trigger]
            spec_of_room(rooms@, notes@, r as int, i) && spec_unread(rooms@, notes@, i)
                && !notes@[i].stands,
        held.mention <==> exists|i: int| #[trigger]
            spec_of_room(rooms@, notes@, r as int, i) && spec_unread(rooms@, notes@, i)
                && notes@[i].mention && !notes@[i].stands,
        held.time == spec_unread_time(rooms@, notes@, r as int, notes@.len()),
{
    let room = rooms[r];
    let mut some = false;
    let mut mention = false;
    let mut time = room.at;
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            r < rooms@.len(),
            room == rooms@[r as int],
            spec_place_of(rooms@, room.account, room.room, r as int),
            found@.len() == notes@.len(),
            spec_found(rooms@, notes@, found@),
            some <==> exists|i: int|
                0 <= i < at && #[trigger] spec_of_room(rooms@, notes@, r as int, i) && spec_unread(
                    rooms@,
                    notes@,
                    i,
                ) && !notes@[i].stands,
            mention <==> exists|i: int|
                0 <= i < at && #[trigger] spec_of_room(rooms@, notes@, r as int, i) && spec_unread(
                    rooms@,
                    notes@,
                    i,
                ) && notes@[i].mention && !notes@[i].stands,
            time == spec_unread_time(rooms@, notes@, r as int, at as nat),
        decreases notes@.len() - at,
    {
        proof {
            lemma_home(rooms@, notes@, found@, r as int, at as int);
        }
        if !room.invited && found[at].home == r && found[at].unread && !notes[at].stands {
            let note = notes[at];
            assert(spec_of_room(rooms@, notes@, r as int, at as int));
            some = true;
            mention = mention || note.mention;
            if note.at > time {
                time = note.at;
            }
        }
        at += 1;
    }
    Held { some, mention, time }
}

/// The same group again.
fn copy_of(group: &Group) -> (copy: Group)
    ensures
        spec_alike(copy, *group),
{
    let mut notes: Vec<usize> = Vec::with_capacity(group.notes.len());
    while notes.len() < group.notes.len()
        invariant
            notes@.len() <= group.notes@.len(),
            notes@ =~= group.notes@.take(notes@.len() as int),
        decreases group.notes@.len() - notes@.len(),
    {
        notes.push(group.notes[notes.len()]);
    }
    proof {
        assert(notes@ =~= group.notes@);
    }
    Group {
        room: group.room,
        unread: group.unread,
        mention: group.mention,
        mentions: group.mentions,
        notes,
        more: group.more,
        further: group.further,
        opens: group.opens,
    }
}

/// The groups in the order of their keys.
fn in_order(made: &[Group], keys: &[Key]) -> (groups: Vec<Group>)
    requires
        keys@.len() == made@.len(),
        forall|k: int| 0 <= k < keys@.len() ==> (#[trigger] keys@[k]).place == k,
    ensures
        spec_ordered(made@, keys@, groups@),
{
    let order = sorted(keys);
    let mut groups: Vec<Group> = Vec::with_capacity(order.len());
    while groups.len() < order.len()
        invariant
            groups@.len() <= order@.len(),
            keys@.len() == made@.len(),
            forall|k: int| 0 <= k < keys@.len() ==> (#[trigger] keys@[k]).place == k,
            forall|k: int| 0 <= k < order@.len() ==> keys@.contains(#[trigger] order@[k]),
            forall|k: int|
                0 <= k < groups@.len() ==> spec_alike(
                    #[trigger] groups@[k],
                    made@[order@[k].place as int],
                ),
        decreases order@.len() - groups@.len(),
    {
        let place = order[groups.len()].place;
        proof {
            assert(keys@.contains(order@[groups@.len() as int]));
        }
        groups.push(copy_of(&made[place]));
    }
    proof {
        assert(spec_ordered_by(made@, keys@, order@, groups@));
    }
    groups
}

/// The inbox's groups, in their order.
pub(super) fn sorted_groups(
    rooms: &[InboxRoom],
    notes: &[Note],
    filter: Filter,
    show_read: bool,
) -> (groups: Vec<Group>)
    ensures
        notes@.len() <= usize::MAX,
        spec_inbox(rooms@, notes@, filter, show_read, groups@),
{
    let (made, keys) = made_groups(rooms, notes, filter, show_read);
    let groups = in_order(made.as_slice(), keys.as_slice());
    proof {
        lemma_sorted_is_the_inbox(rooms@, notes@, filter, show_read, made@, keys@, groups@);
    }
    groups
}

/// One place counts for a room.
pub(super) proof fn lemma_place_once(
    rooms: Seq<InboxRoom>,
    account: AcctRef,
    room: u64,
    p: int,
    q: int,
)
    requires
        spec_place_of(rooms, account, room, p),
        spec_place_of(rooms, account, room, q),
    ensures
        p == q,
{
    assert(rooms[p].room == rooms[q].room);
}

/// The sorted keys of the rooms are those of all rooms and no other.
proof fn lemma_rooms_sorted(rooms: Seq<InboxRoom>, keys: Seq<Key>, order: Seq<Key>)
    requires
        rooms.len() <= usize::MAX,
        keys.len() == rooms.len(),
        forall|k: int| 0 <= k < keys.len() ==> #[trigger] keys[k] == spec_room_key(rooms, k),
        forall|k: int| 0 <= k < order.len() ==> keys.contains(#[trigger] order[k]),
        forall|i: int| 0 <= i < keys.len() ==> order.contains(#[trigger] keys[i]),
        spec_ascending(order),
    ensures
        spec_rooms_sorted(rooms, order),
{
    assert forall|k: int| 0 <= k < order.len() implies (#[trigger] order[k]).place < rooms.len()
        && order[k] == spec_room_key(rooms, order[k].place as int) by {
        let i = choose|i: int| 0 <= i < keys.len() && keys[i] == order[k];
        assert(keys[i] == spec_room_key(rooms, i));
    }
    assert forall|r: int| 0 <= r < rooms.len() implies order.contains(
        #[trigger] spec_room_key(rooms, r),
    ) by {
        assert(keys[r] == spec_room_key(rooms, r));
    }
}

/// A message is of the room at place `r` exactly where its home is there.
proof fn lemma_home(rooms: Seq<InboxRoom>, notes: Seq<Note>, found: Seq<Found>, r: int, i: int)
    requires
        0 <= r < rooms.len(),
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
        found.len() == notes.len(),
        spec_found(rooms, notes, found),
        0 <= i < notes.len(),
    ensures
        spec_of_room(rooms, notes, r, i) <==> !rooms[r].invited && found[i].home == r,
{
    let home = found[i].home as int;
    if home < rooms.len() {
        assert(rooms[home].account == notes[i].account && rooms[home].room == notes[i].room);
        if spec_of_room(rooms, notes, r, i) {
            lemma_place_once(rooms, rooms[r].account, rooms[r].room, r, home);
        }
    }
}

} // verus!
