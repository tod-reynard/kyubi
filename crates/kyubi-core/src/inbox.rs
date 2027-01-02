// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The inbox: the messages that would have notified, by room, on one tab, the
//! invitations on another, and the requests to join on a third, over every
//! account of a window's profile (D430, D431, D433, D437, D742), with the rooms
//! an account was put out of (D438), those it was banned from without ever
//! having been in them (D439), and its own messages that somebody else deleted
//! (D1081).
//!
//! Component 110 of [verification.md](../../../docs/verification.md),
//! properties IB-1 to IB-40. The shell keeps the messages in memory and hands
//! them over with the rooms of the accounts' room lists; the core decides:
//!
//! - whether a message is listed at all ([`listed`]) and what the list holds
//!   once it is ([`note_added`], [`receipt_seen`], [`note_removed`],
//!   [`account_removed`]);
//! - whether a message counts as read ([`note_read`]);
//! - the groups under a filter, their messages, what their heading opens and
//!   their order ([`inbox_groups`]); the tab, the filter and "Show read" after
//!   a key or a click ([`turned`]), and what is listed then ([`listed_by`]);
//! - how many messages wait ([`waiting`]), how many invitations
//!   ([`invites_waiting`]), how many requests to join ([`requests_waiting`]),
//!   and what the status bar's button makes of the tabs ([`waiting_in_all`]);
//! - under which of the profile's accounts a room's requests stand
//!   ([`who_answers`]), and whether a press that lets somebody in is taken so
//!   soon after the rows moved or the press before ([`settles`]);
//! - which marking of rooms is listed among the tasks at once
//!   ([`marks_listed`]);
//! - which rooms "Mark all read" covers ([`to_mark`]), for which of them a
//!   receipt is sent ([`takes_receipt`]), and which unread room is next
//!   ([`next_unread`]);
//! - where the selection stands once the rows have changed ([`reselect`]);
//! - after a start, which rooms are looked through for messages that wait,
//!   how far, what is unread there, and when a room no longer says that older
//!   messages may wait ([`look`], D434);
//! - which change of an account's own membership is told as a removal or a ban,
//!   what the list of these holds, what a panel of the room says of it, and
//!   what the homeserver is asked after connecting ([`removal`], D438);
//! - which bans are listed quietly instead, and which of these the folded line
//!   at the end of the Messages tab covers ([`other_bans`], D439);
//! - which deletion of one's own message is listed, what the list of them holds,
//!   and which of them make one entry together ([`deletions`], D1081), and how
//!   these entries stand among the messages, of whose list they are no part
//!   ([`standing`]).
//!
//! Accounts, rooms and events are interned keys, as [`crate::notify`] has
//! them: an event is one number for the whole profile, and a room is one only
//! together with its account.
use crate::layout::AcctRef;
use crate::notify::{self, EventFacts, NotifyAnswer, NotifySettings, Shown};
#[cfg(verus_only)]
use crate::notify::{EventModel, lemma_nt1_what_a_first_event_shows, spec_notify};
use arrivals::{cut, held_at, placed};
#[cfg(verus_only)]
use arrivals::{
    lemma_added_by_time, lemma_added_held, lemma_added_new, lemma_added_once, lemma_arrives_again,
    lemma_arrives_again_held, lemma_arrives_again_new, lemma_arrives_first, lemma_filter_by_time,
    lemma_mention_is_held, lemma_new_in_full, lemma_new_with_room, lemma_placed_twice,
    lemma_slot_is, lemma_takes_over, lemma_unread_stays, spec_first_held, spec_is_last,
    spec_is_slot, spec_no_such, spec_stays,
};
#[cfg(verus_only)]
use cases::{
    lemma_all_are_grouped, lemma_all_are_listed, lemma_first_messages_in_order,
    lemma_inbox_in_words, lemma_none_is_passed_over, lemma_reselected_in_words, lemma_same_at,
    lemma_same_first, lemma_same_place, lemma_same_unread, lemma_same_wanted, lemma_some_unread,
    lemma_some_wanted, lemma_to_mark, lemma_unread_at, spec_same_homes, spec_some_unread,
};
#[cfg(verus_only)]
use scan::spec_found;
use scan::{first_places, held_of, is_unread, place_of, read_notes, sorted_groups};
use vstd::prelude::*;
// The inbox's own `View` hides the trait's name, by which `@` is read.
#[cfg(verus_only)]
use vstd::view::View as _;

verus! {

mod arrivals;

mod cases;

pub mod deletions;

pub mod handed;

pub mod look;

pub mod other_bans;

pub mod removal;

pub mod number;

mod scan;

mod sorting;

pub mod parts;

pub mod standing;

pub mod unloaded;

/// IB-1. Whether the inbox lists an event: the notification decision (NT-1 to
/// NT-9) would show it as a new notification, were `notifications.messages.enabled` on
/// and do-not-disturb off, with nothing shown before.
pub closed spec fn spec_lists(ev: EventModel, settings: NotifySettings, own: Seq<u64>) -> bool {
    spec_notify(
        ev,
        NotifySettings { enabled: true, do_not_disturb: false, ..settings },
        own,
        Seq::empty(),
    ) is Show
}

/// IB-2. The first place from `from` on that holds a message of the event,
/// whichever account it is under.
pub closed spec fn spec_held_from(notes: Seq<Note>, event: u64, from: int) -> Option<int>
    decreases notes.len() - from,
{
    if from < 0 || from >= notes.len() {
        None
    } else if notes[from].event == event {
        Some(from)
    } else {
        spec_held_from(notes, event, from + 1)
    }
}

/// IB-2. The place a message of the time `at` takes in the list: before the
/// first, from place `from` on, that is not later, or else last. So of
/// messages of one time the later arrival stands first.
pub closed spec fn spec_slot(notes: Seq<Note>, at: u64, from: int) -> int
    decreases notes.len() - from,
{
    if from < 0 || from >= notes.len() {
        notes.len() as int
    } else if notes[from].at <= at {
        from
    } else {
        spec_slot(notes, at, from + 1)
    }
}

/// IB-2. The list with `new` put in by its time, the others as they were.
pub closed spec fn spec_placed(notes: Seq<Note>, new: Note) -> Seq<Note> {
    notes.insert(spec_slot(notes, new.at, 0), new)
}

/// IB-2. The last place before `upto` whose message is done.
pub closed spec fn spec_last_done(notes: Seq<Note>, upto: int) -> Option<int>
    decreases upto,
{
    if upto <= 0 || upto > notes.len() {
        None
    } else if notes[upto - 1].done {
        Some(upto - 1)
    } else {
        spec_last_done(notes, upto - 1)
    }
}

/// IB-2. The list cut to `MAX_NOTES`: as long as it is longer, its last message
/// that is done goes, and its last message where none is.
pub closed spec fn spec_cut(notes: Seq<Note>) -> Seq<Note>
    decreases notes.len(),
{
    if notes.len() <= MAX_NOTES {
        notes
    } else {
        match spec_last_done(notes, notes.len() as int) {
            Some(p) => if 0 <= p < notes.len() {
                spec_cut(notes.remove(p))
            } else {
                notes
            },
            None => spec_cut(notes.drop_last()),
        }
    }
}

/// IB-2. The list once `new` arrived. Where it holds the event, the list
/// changes only if `new` is a mention and the held message is none; the first
/// place that holds the event decides. The held one then goes out, and the
/// mention goes in by its own time: as it is given where it is of another
/// account, done if the held one was where it is of the same. Where the list
/// does not hold the event, `new` goes in by its time, and the list is cut.
pub closed spec fn spec_added(notes: Seq<Note>, new: Note) -> Seq<Note> {
    match spec_held_from(notes, new.event, 0) {
        Some(at) => if !new.mention || notes[at].mention {
            notes
        } else if notes[at].account == new.account {
            spec_placed(notes.remove(at), Note { done: notes[at].done, ..new })
        } else {
            spec_placed(notes.remove(at), new)
        },
        None => spec_cut(spec_placed(notes, new)),
    }
}

/// IB-2. Whether the list stands by its messages' times, no message before a
/// later one.
pub closed spec fn spec_by_time(notes: Seq<Note>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < notes.len() ==> (#[trigger] notes[i]).at >= (#[trigger] notes[j]).at
}

/// IB-3. A message with `done` set where `which` says so, and as it was
/// otherwise.
pub closed spec fn spec_marked(note: Note, which: bool) -> Note {
    if which {
        Note { done: true, ..note }
    } else {
        note
    }
}

/// IB-3. Whether a receipt for a message of the time `at` in a room of an
/// account covers a message: it is of that room, no later, and in the part of
/// the room the receipt is for. It covers no entry that stands (IB-37).
pub closed spec fn spec_covered(
    note: Note,
    account: AcctRef,
    room: u64,
    receipt: Receipt,
    at: u64,
) -> bool {
    &&& note.account == account && note.room == room
    &&& note.at <= at
    &&& !note.stands
    &&& match receipt {
        Receipt::Whole => true,
        Receipt::Main => note.thread is None,
        Receipt::Thread(root) => note.thread == Some(root),
    }
}

/// IB-4. Whether `r` is the place that counts for a room of an account: the
/// first of `rooms` with that account and that room.
pub closed spec fn spec_place_of(
    rooms: Seq<InboxRoom>,
    account: AcctRef,
    room: u64,
    r: int,
) -> bool {
    &&& 0 <= r < rooms.len()
    &&& rooms[r].account == account && rooms[r].room == room
    &&& forall|q: int|
        0 <= q < r ==> !((#[trigger] rooms[q]).account == account && rooms[q].room == room)
}

/// IB-10. Whether the account counts anything unread in a room: a message, an
/// event that notifies, or a mention.
pub closed spec fn spec_counts(room: InboxRoom) -> bool {
    room.unread > 0 || room.missing > 0 || room.missing_mentions > 0
}

/// IB-4. Whether a message is one that its room is set to notify of: a muted
/// room does so of nothing, and one that is set to mentions alone of what is
/// loud. IB-37: every room lets an entry through that stands.
pub closed spec fn spec_notifies(room: InboxRoom, note: Note) -> bool {
    note.stands || !room.silenced && (note.loud || !room.mentions_only)
}

/// IB-4. Whether the message at place `i` is unread: it is not done, and its
/// room is in `rooms` and notifies of it. Neither another message nor what its
/// account counts in the room has a say.
pub closed spec fn spec_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int) -> bool {
    &&& 0 <= i < notes.len()
    &&& !notes[i].done
    &&& exists|r: int| #[trigger]
        spec_place_of(rooms, notes[i].account, notes[i].room, r) && spec_notifies(
            rooms[r],
            notes[i],
        )
}

/// IB-5. Whether the message at place `i` is of the room at place `r`, as the
/// inbox has it: an invited room has no messages.
pub closed spec fn spec_of_room(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int, i: int) -> bool {
    &&& 0 <= i < notes.len()
    &&& !rooms[r].invited
    &&& notes[i].account == rooms[r].account && notes[i].room == rooms[r].room
}

/// IB-5. Whether the message at place `i` is wanted under the room at place
/// `r`: it is one the room notifies of, and the filter and "Show read" let it
/// be listed.
pub closed spec fn spec_wanted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
) -> bool {
    &&& spec_of_room(rooms, notes, r, i)
    &&& spec_notifies(rooms[r], notes[i])
    &&& show_read || spec_unread(rooms, notes, i)
    &&& filter is Mentions ==> notes[i].mention
    &&& filter is Threads ==> notes[i].thread is Some
}

/// IB-5. The wanted messages of the room at place `r` among the first `n`, in
/// the list's order.
pub closed spec fn spec_wanted_upto(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    n: nat,
) -> Seq<usize>
    decreases n,
{
    if n == 0 || n > notes.len() {
        Seq::empty()
    } else {
        let before = spec_wanted_upto(rooms, notes, filter, show_read, r, (n - 1) as nat);
        if spec_wanted(rooms, notes, filter, show_read, r, n - 1) {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// IB-5. All wanted messages of the room at place `r`, listed or not.
pub closed spec fn spec_all_wanted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> Seq<usize> {
    spec_wanted_upto(rooms, notes, filter, show_read, r, notes.len())
}

/// IB-5. The messages listed under the room at place `r`: the first
/// `GROUP_NOTES` wanted ones, or all where the user asked to see the whole.
pub closed spec fn spec_notes(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> Seq<usize> {
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    if rooms[r].whole || all.len() <= GROUP_NOTES {
        all
    } else {
        all.take(GROUP_NOTES as int)
    }
}

/// IB-5. How many wanted messages of the room at place `r` are not listed.
pub closed spec fn spec_more(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> int {
    spec_all_wanted(rooms, notes, filter, show_read, r).len() - spec_notes(
        rooms,
        notes,
        filter,
        show_read,
        r,
    ).len()
}

/// IB-6. Whether the room at place `r` holds older messages for the inbox that
/// are not loaded: the shell says that it was not looked through, its account
/// counts messages there that notify and are not held, and it is no invitation
/// and not muted itself. That there may be older ones is no reason by itself: it
/// is
/// so of most rooms after a start.
pub closed spec fn spec_further(rooms: Seq<InboxRoom>, r: int) -> bool {
    !rooms[r].invited && !rooms[r].silenced && rooms[r].further && rooms[r].missing > 0
}

/// IB-6. Whether the group of the room at place `r` is unread: a message of
/// it is, or older ones may be. So the mark speaks of what the inbox has to
/// show, and not of what the room list counts; and of it all, whatever the
/// filter.
pub closed spec fn spec_room_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    spec_further(rooms, r) || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
}

/// IB-6. Whether the group of the room at place `r` has an unread mention: an
/// unread message of it is one, or one is counted and not loaded where such
/// are to be looked for; whatever the filter.
pub closed spec fn spec_room_mention(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    spec_further(rooms, r) && rooms[r].missing_mentions > 0 || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && notes[i].mention
}

/// IB-19. The first of the messages at the places `list`, from the one at
/// `from` on, that is an unread mention.
pub closed spec fn spec_first_mention(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    list: Seq<usize>,
    from: int,
) -> Option<usize>
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        None
    } else if notes[list[from] as int].mention && spec_unread(rooms, notes, list[from] as int) {
        Some(list[from])
    } else {
        spec_first_mention(rooms, notes, list, from + 1)
    }
}

/// IB-19. The message that the heading of the room at place `r` opens: of the
/// wanted ones, listed or not, the first that is an unread mention, or else
/// the first.
pub closed spec fn spec_opens(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> Option<usize> {
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    match spec_first_mention(rooms, notes, all, 0) {
        Some(i) => Some(i),
        None => if all.len() == 0 {
            None
        } else {
            Some(all[0])
        },
    }
}

/// IB-21. How many of the first `n` messages are unread mentions of the room at
/// place `r` that the filter lets through: under `Threads` those in a thread.
pub closed spec fn spec_mentions(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    r: int,
    n: nat,
) -> nat
    decreases n,
{
    if n == 0 || n > notes.len() {
        0
    } else {
        let note = notes[n - 1];
        let one = spec_of_room(rooms, notes, r, n - 1) && spec_unread(rooms, notes, n - 1)
            && note.mention && (filter is Threads ==> note.thread is Some);
        spec_mentions(rooms, notes, filter, r, (n - 1) as nat) + if one {
            1nat
        } else {
            0nat
        }
    }
}

/// IB-7. Whether the room at place `r` has a group: it is the place that
/// counts for its room, and the filter lists it. `Invites` lists each room that
/// its account is invited to, muted or not. Every other filter lists a room for
/// a message or for some that are not loaded and were not looked for, which an
/// invited room has none of, and only where its account is not muted;
/// `Mentions` for the latter only where a mention is among them, and `Threads`
/// never. Of a room that is muted itself only an entry that stands is such a
/// message (IB-37).
pub closed spec fn spec_grouped(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> bool {
    let room = rooms[r];
    let some = spec_notes(rooms, notes, filter, show_read, r).len() > 0;
    &&& spec_place_of(rooms, room.account, room.room, r)
    &&& filter is Invites || !room.muted
    &&& match filter {
        Filter::All => some || spec_further(rooms, r),
        Filter::Mentions => some || spec_further(rooms, r) && room.missing_mentions > 0,
        Filter::Direct => room.direct && (some || spec_further(rooms, r)),
        Filter::Threads => some,
        Filter::Invites => room.invited,
    }
}

/// IB-8. The later of the time `at` and the times of the messages at the
/// places `list`.
pub closed spec fn spec_latest(notes: Seq<Note>, list: Seq<usize>, at: u64) -> u64
    decreases list.len(),
{
    if list.len() == 0 {
        at
    } else {
        let before = spec_latest(notes, list.drop_last(), at);
        let last = notes[list.last() as int].at;
        if last > before {
            last
        } else {
            before
        }
    }
}

/// IB-8. The time a group stands by: that of the latest of the messages listed,
/// at the places `list`, and the room's own time `at` only where none is.
pub closed spec fn spec_group_time(notes: Seq<Note>, list: Seq<usize>, at: u64) -> u64 {
    if list.len() == 0 {
        at
    } else {
        spec_latest(notes, list, 0)
    }
}

/// IB-8. Which part of the inbox the room at place `r` stands in: the rooms
/// with an unread mention, the other unread rooms, and the rest. Invitations
/// have no marks, so they are all in one part.
pub closed spec fn spec_part(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> int {
    if spec_room_mention(rooms, notes, r) {
        0
    } else if spec_room_unread(rooms, notes, r) {
        1
    } else {
        2
    }
}

/// IB-8. Whether the group of the room at place `p` stands before that of the
/// room at place `q`: by the part; in one part the later first, by the listed
/// messages' times, or the room's own where none is listed; and else as `rooms`
/// has them.
pub closed spec fn spec_before(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    p: int,
    q: int,
) -> bool {
    let part_p = spec_part(rooms, notes, p);
    let part_q = spec_part(rooms, notes, q);
    let time_p = spec_group_time(
        notes,
        spec_notes(rooms, notes, filter, show_read, p),
        rooms[p].at,
    );
    let time_q = spec_group_time(
        notes,
        spec_notes(rooms, notes, filter, show_read, q),
        rooms[q].at,
    );
    ||| part_p < part_q
    ||| part_p == part_q && time_p > time_q
    ||| part_p == part_q && time_p == time_q && p < q
}

/// IB-5 to IB-8, IB-19 and IB-21. Whether `groups` is the inbox: each group is
/// that of a room that has one, with its marks and messages; every room that
/// has one is there; and each group stands before every later one.
pub closed spec fn spec_inbox(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
) -> bool {
    &&& forall|k: int|
        0 <= k < groups.len() ==> {
            let r = (#[trigger] groups[k]).room as int;
            &&& spec_grouped(rooms, notes, filter, show_read, r)
            &&& groups[k].unread == spec_room_unread(rooms, notes, r)
            &&& groups[k].mention == spec_room_mention(rooms, notes, r)
            &&& groups[k].mentions == spec_mentions(rooms, notes, filter, r, notes.len())
            &&& groups[k].notes@ == spec_notes(rooms, notes, filter, show_read, r)
            &&& groups[k].more == spec_more(rooms, notes, filter, show_read, r)
            &&& groups[k].further == spec_further(rooms, r)
            &&& groups[k].opens == spec_opens(rooms, notes, filter, show_read, r)
        }
    &&& forall|r: int| #[trigger]
        spec_grouped(rooms, notes, filter, show_read, r) ==> exists|k: int|
            0 <= k < groups.len() && (#[trigger] groups[k]).room == r
    &&& forall|j: int, k: int|
        0 <= j < k < groups.len() ==> spec_before(
            rooms,
            notes,
            filter,
            show_read,
            (#[trigger] groups[j]).room as int,
            (#[trigger] groups[k]).room as int,
        )
}

/// IB-9. The rooms of the first `n` groups that are unread and whose room is
/// in `rooms` and no invitation, in the groups' order.
pub closed spec fn spec_to_mark(rooms: Seq<InboxRoom>, groups: Seq<Group>, n: nat) -> Seq<usize>
    decreases n,
{
    if n == 0 || n > groups.len() {
        Seq::empty()
    } else {
        let before = spec_to_mark(rooms, groups, (n - 1) as nat);
        let group = groups[n - 1];
        if group.unread && group.room < rooms.len() && !rooms[group.room as int].invited {
            before.push(group.room)
        } else {
            before
        }
    }
}

/// IB-38. Whether something of the room at place `r` waits that a read receipt
/// reads: an unread message of it that is no entry that stands, or older ones
/// that were not looked for.
pub closed spec fn spec_takes_receipt(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    &&& 0 <= r < rooms.len()
    &&& spec_further(rooms, r) || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && !notes[i].stands
}

/// IB-10. Whether the room at place `r` can be the next unread one: it is the
/// place that counts for its room, it is not muted, no invitation and not the
/// focused one, and its account counts something unread in it, notifying or
/// not, or a message of it is unread. An entry that stands is no message (IB-37).
/// The room need not have a group, and one that was merely not looked through is
/// none.
pub closed spec fn spec_awaits(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    r: int,
) -> bool {
    let room = rooms[r];
    &&& spec_place_of(rooms, room.account, room.room, r)
    &&& !room.muted && !room.silenced && !room.invited
    &&& focused != Some((room.account, room.room))
    &&& spec_counts(room) || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && !notes[i].stands
}

/// IB-10. Whether a mention waits in the room at place `r`: its account counts
/// one that is not loaded, or an unread message of it is one.
pub closed spec fn spec_calls(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    rooms[r].missing_mentions > 0 || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && notes[i].mention
            && !notes[i].stands
}

/// IB-10. The later of the own time of the room at place `r` and the times of
/// its unread messages among the first `n`, of which an entry that stands is
/// none.
pub closed spec fn spec_unread_time(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int, n: nat) -> u64
    decreases n,
{
    if n == 0 || n > notes.len() {
        rooms[r].at
    } else {
        let before = spec_unread_time(rooms, notes, r, (n - 1) as nat);
        if spec_of_room(rooms, notes, r, n - 1) && spec_unread(rooms, notes, n - 1) && !notes[n
            - 1].stands && notes[n - 1].at > before {
            notes[n - 1].at
        } else {
            before
        }
    }
}

/// IB-10. Whether the room at place `p` is opened before that at place `q`:
/// one where a mention waits before one without; then the later first; and
/// else as `rooms` has them.
pub closed spec fn spec_sooner(rooms: Seq<InboxRoom>, notes: Seq<Note>, p: int, q: int) -> bool {
    let calls_p = spec_calls(rooms, notes, p);
    let calls_q = spec_calls(rooms, notes, q);
    let time_p = spec_unread_time(rooms, notes, p, notes.len());
    let time_q = spec_unread_time(rooms, notes, q, notes.len());
    ||| calls_p && !calls_q
    ||| calls_p == calls_q && time_p > time_q
    ||| calls_p == calls_q && time_p == time_q && p < q
}

/// IB-10. Whether `next` is the next unread room: of those that can be, the
/// one opened before every other, and none where there is none.
pub closed spec fn spec_next_unread(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    next: Option<usize>,
) -> bool {
    match next {
        Some(r) => {
            &&& spec_awaits(rooms, notes, focused, r as int)
            &&& forall|q: int| #[trigger]
                spec_awaits(rooms, notes, focused, q) && q != r ==> spec_sooner(
                    rooms,
                    notes,
                    r as int,
                    q,
                )
        },
        None => forall|q: int| !#[trigger] spec_awaits(rooms, notes, focused, q),
    }
}

/// IB-11. The filters, in the order the head of the Messages tab shows
/// them. `Invites` is none of them.
pub closed spec fn spec_filters() -> Seq<Filter> {
    seq![Filter::All, Filter::Mentions, Filter::Direct, Filter::Threads]
}

/// IB-23. The tabs, in the order they are shown. A new tab goes in here at its
/// place, and [`spec_turned`] then says of it what it says of these.
pub closed spec fn spec_tabs() -> Seq<Tab> {
    seq![Tab::Messages, Tab::Invites, Tab::Requests, Tab::Removals]
}

/// IB-11, IB-23. What stands after `held` in `round`, or, `back`, before it:
/// after the last the first, and before the first the last. The first of all
/// where `held` is not in it.
pub closed spec fn spec_stepped<T>(round: Seq<T>, held: T, back: bool) -> T {
    let at = round.index_of(held);
    if !round.contains(held) {
        round[0]
    } else if back {
        round[(at + round.len() - 1) % round.len() as int]
    } else {
        round[(at + 1) % round.len() as int]
    }
}

/// IB-11, IB-23. What the inbox shows after a turn. The tab is changed by
/// itself; a filter by name brings its tab with it; the steps through the
/// filters are the Messages tab's own, and "Show read" is its and the Removals
/// tab's.
pub closed spec fn spec_turned(view: View, turn: Turn) -> View {
    let filters = view.tab is Messages;
    match turn {
        Turn::Tab(tab) => View { tab, ..view },
        Turn::NextTab => View { tab: spec_stepped(spec_tabs(), view.tab, false), ..view },
        Turn::PrevTab => View { tab: spec_stepped(spec_tabs(), view.tab, true), ..view },
        Turn::Filter(filter) => if filter is Invites {
            View { tab: Tab::Invites, ..view }
        } else {
            View { tab: Tab::Messages, filter, ..view }
        },
        Turn::NextFilter => if filters {
            View { filter: spec_stepped(spec_filters(), view.filter, false), ..view }
        } else {
            view
        },
        Turn::PrevFilter => if filters {
            View { filter: spec_stepped(spec_filters(), view.filter, true), ..view }
        } else {
            view
        },
        Turn::ShowRead => if filters || view.tab is Removals {
            View { show_read: !view.show_read, ..view }
        } else {
            view
        },
    }
}

/// IB-25. The filter and "Show read" that the list of a view is made with, or
/// `None` where it is made of no groups at all.
pub closed spec fn spec_listed_by(view: View) -> Option<(Filter, bool)> {
    match view.tab {
        Tab::Messages => Some((view.filter, view.show_read)),
        Tab::Invites => Some((Filter::Invites, false)),
        Tab::Requests => None,
        Tab::Removals => Some((Filter::All, view.show_read)),
    }
}

/// IB-12. The first place from `from` on whose row of `before` is still in
/// `after`.
pub closed spec fn spec_kept_from(before: Seq<Row>, after: Seq<Row>, from: int) -> Option<int>
    decreases before.len() - from,
{
    if from < 0 || from >= before.len() {
        None
    } else if after.contains(before[from]) {
        Some(from)
    } else {
        spec_kept_from(before, after, from + 1)
    }
}

/// IB-12. The last place before `upto` whose row of `before` is still in
/// `after`.
pub closed spec fn spec_kept_before(before: Seq<Row>, after: Seq<Row>, upto: int) -> Option<int>
    decreases upto,
{
    if upto <= 0 || upto > before.len() {
        None
    } else if after.contains(before[upto - 1]) {
        Some(upto - 1)
    } else {
        spec_kept_before(before, after, upto - 1)
    }
}

/// IB-12. The place of the row of `before` the selection follows from place
/// `at`: that row or the first after it that is still there, else the last
/// before it that is.
pub closed spec fn spec_followed(before: Seq<Row>, at: int, after: Seq<Row>) -> Option<int> {
    if at < 0 || at >= before.len() {
        None
    } else {
        match spec_kept_from(before, after, at) {
            Some(j) => Some(j),
            None => spec_kept_before(before, after, at),
        }
    }
}

/// IB-12. Whether the selection stands at `to` once the rows `before`, with
/// the selection at `at`, have become `after`: at the first place of the row
/// it follows, else at the first row, and nowhere where there is none.
pub closed spec fn spec_reselected(
    before: Seq<Row>,
    at: int,
    after: Seq<Row>,
    to: Option<usize>,
) -> bool {
    match (spec_followed(before, at, after), to) {
        (Some(j), Some(p)) => {
            &&& p < after.len()
            &&& after[p as int] == before[j]
            &&& forall|q: int| 0 <= q < p ==> #[trigger] after[q] != before[j]
        },
        (Some(_), None) => false,
        (None, Some(p)) => after.len() > 0 && p == 0,
        (None, None) => after.len() == 0,
    }
}

/// IB-12. Whether none of the rows of `before` from place `from` up to and
/// without place `to` is still in `after`.
pub closed spec fn spec_gone(before: Seq<Row>, after: Seq<Row>, from: int, to: int) -> bool {
    forall|i: int| from <= i < to ==> !after.contains(#[trigger] before[i])
}

/// IB-20. What the first `n` groups count for on the Messages tab: each
/// its wanted messages, listed or not. So one of which only older messages may
/// wait counts nothing, since nobody knows of any.
pub closed spec fn spec_waiting(groups: Seq<Group>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > groups.len() {
        0
    } else {
        let group = groups[n - 1];
        spec_waiting(groups, (n - 1) as nat) + group.notes@.len() + group.more as nat
    }
}

/// IB-24. How many of the first `n` groups are invitations that count: the room
/// is in `rooms`, its account is invited to it, and neither the account nor the
/// room itself is muted.
pub closed spec fn spec_invites_waiting(rooms: Seq<InboxRoom>, groups: Seq<Group>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > groups.len() {
        0
    } else {
        let at = groups[n - 1].room as int;
        spec_invites_waiting(rooms, groups, (n - 1) as nat) + if at < rooms.len()
            && rooms[at].invited && !rooms[at].muted && !rooms[at].silenced {
            1nat
        } else {
            0nat
        }
    }
}

/// IB-24. The sum of what waits on the first `n` tabs.
pub closed spec fn spec_sum(tabs: Seq<Waiting>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > tabs.len() {
        0
    } else {
        spec_sum(tabs, (n - 1) as nat) + tabs[n - 1].count as nat
    }
}

/// IB-32. How many ask to join the first `n` rooms, listed or not.
pub closed spec fn spec_asking(totals: Seq<usize>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > totals.len() {
        0
    } else {
        spec_asking(totals, (n - 1) as nat) + totals[n - 1] as nat
    }
}

/// IB-33. How many of the three answers to a request an account may give.
pub closed spec fn spec_ways(may: Answers) -> nat {
    (if may.lets_in {
        1nat
    } else {
        0
    }) + (if may.turns_down {
        1nat
    } else {
        0
    }) + (if may.bans {
        1nat
    } else {
        0
    })
}

/// IB-33. Whether one account goes before another whatever their places are: it
/// is not off and the other is, or both are or neither is and it may give more
/// of the answers.
pub closed spec fn spec_goes_before(one: Answers, other: Answers) -> bool {
    ||| !one.off && other.off
    ||| one.off == other.off && spec_ways(one) > spec_ways(other)
}

/// IB-33. Whether a room's requests stand under the account at place `who`: it
/// goes before every account that stands before it in the accounts' order, and
/// none that stands after it goes before it. Under none exactly where there is
/// no account.
pub closed spec fn spec_answers(may: Seq<Answers>, who: Option<usize>) -> bool {
    match who {
        Some(p) => {
            &&& p < may.len()
            &&& forall|q: int| 0 <= q < p ==> spec_goes_before(may[p as int], #[trigger] may[q])
            &&& forall|q: int|
                p < q < may.len() ==> !spec_goes_before(#[trigger] may[q], may[p as int])
        },
        None => may.len() == 0,
    }
}

/// IB-34. From when a press that lets somebody in is counted after a turn, and
/// whether the turn is such a press and is taken.
pub closed spec fn spec_settles(from: Option<u64>, turn: Settle, now: u64) -> (Option<u64>, bool) {
    match turn {
        Settle::Moved => (Some(now), false),
        Settle::Chosen => (None, false),
        Settle::Pressed => (
            Some(now),
            match from {
                None => true,
                Some(from) => now - from >= SETTLE_MS,
            },
        ),
    }
}

/// IB-34. From when a press is counted after the first `n` turns of a run, each
/// with its time, that begins at `from`.
pub closed spec fn spec_settled(from: Option<u64>, run: Seq<(Settle, u64)>, n: nat) -> Option<u64>
    decreases n,
{
    if n == 0 || n > run.len() {
        from
    } else {
        spec_settles(spec_settled(from, run, (n - 1) as nat), run[n - 1].0, run[n - 1].1).0
    }
}

/// IB-34. Whether the turn at place `i` of such a run is a press that is taken.
pub closed spec fn spec_taken_at(from: Option<u64>, run: Seq<(Settle, u64)>, i: int) -> bool {
    spec_settles(spec_settled(from, run, i as nat), run[i].0, run[i].1).1
}

/// How many milliseconds have to pass after the rows of the requests to join
/// moved, and after each press that lets somebody in, before such a press is
/// taken.
pub const SETTLE_MS: u64 = 700;

/// From how many rooms on marking them read is listed among the tasks at once.
pub const MANY_ROOMS: usize = 20;

/// The most messages the inbox holds.
pub const MAX_NOTES: usize = 500;

/// The most messages one group lists, unless the user asked for all.
pub const GROUP_NOTES: usize = 5;

/// One message the inbox holds. The list of them is newest first, by the
/// messages' own times.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// The event, as an identity interned for the profile.
    pub event: u64,
    /// The account it is listed under: the first that received it, or the
    /// first that it mentions.
    pub account: AcctRef,
    /// The event's room as that account's interned key.
    pub room: u64,
    /// Whether the account's push rules highlight it.
    pub mention: bool,
    /// Whether it notifies in a room that is set to mentions alone too, by what
    /// was decided when it was heard: a mention does, a message that a push
    /// rule of the user's own on its words lets through, and a reply in a
    /// thread that `messages.threads.notify` lets through.
    pub loud: bool,
    /// The root of the thread it is a reply in, interned as events are;
    /// `None` for a message that is no thread reply.
    pub thread: Option<u64>,
    /// Its time, in milliseconds.
    pub at: u64,
    /// Whether the user is done with it: a read receipt covers it, or, where it
    /// `stands`, the user has seen to it.
    pub done: bool,
    /// Whether it is an entry about the user themself that stands until they
    /// have seen to it (D1081): no read receipt covers it, neither a room that is
    /// muted itself nor one that is set to mentions alone hides it, and
    /// [`next_unread`] does not go to a room for it. It is `false` for every
    /// message, and so for all that the shell holds: [`standing::notes_of`] alone
    /// makes an entry of which it is `true`, and [`standing::merged`] puts it
    /// among the messages where they are drawn.
    pub stands: bool,
    /// Whether it says that the account was put out of a room (D438), so that
    /// it is for the Removals tab (D1247).
    pub out: bool,
}

/// One (account, room) of the room lists, in the order given, each account's
/// by latest activity.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InboxRoom {
    /// The account.
    pub account: AcctRef,
    /// The room as that account's interned key.
    pub room: u64,
    /// Whether it is a direct room.
    pub direct: bool,
    /// Whether the account is invited to it and has not joined.
    pub invited: bool,
    /// Whether the account is muted, for good or for a while (D340).
    pub muted: bool,
    /// Whether the room itself is, by its level (D500) or for a while (D340).
    /// Nothing of it is in the inbox then but what [`Note::stands`].
    pub silenced: bool,
    /// Whether the room is set to notify of mentions alone, by its level
    /// (`Mentions` or `Quiet`). What is held of it and is neither
    /// [`Note::loud`] nor [`Note::stands`] is then out of the inbox, read or
    /// not.
    pub mentions_only: bool,
    /// Whether the user asked to see all of its messages.
    pub whole: bool,
    /// Whether it was not looked through back to where the user stopped
    /// reading (D434), so that older messages may be unread: the look ended in
    /// [`look::LookNext::Further`], or the room was answered as
    /// [`look::ToLook::left`], and no receipt took it back since
    /// ([`look::further_after`]).
    pub further: bool,
    /// The unread messages the account counts in it: the room's own number,
    /// which holds the replies in threads only where the account's client does
    /// not keep threads apart.
    pub unread: u64,
    /// How many of the messages that notify are counted and not loaded, as
    /// [`unloaded::missing`] says; so none of them is among the messages held.
    pub missing: u64,
    /// How many mentions are among these.
    pub missing_mentions: u64,
    /// The time of its latest activity, in milliseconds.
    pub at: u64,
}

/// What a read receipt of the account's own covers, up to one time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    /// The room with its threads: a receipt without a thread.
    Whole,
    /// The room without its threads.
    Main,
    /// The replies in the thread of this root.
    Thread(u64),
}

/// A tab of the inbox (D437, D742).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The messages that would have notified, under one of the head's filters.
    Messages,
    /// The invitations: the groups under [`Filter::Invites`].
    Invites,
    /// The requests to join a room that an account of the profile may answer.
    /// It lists no groups: its rows are the shell's lists of who asks.
    Requests,
    /// What others did to the user (D1247): the removals, the bans and the
    /// deletions of the user's messages, which [`parts::notes_on`] picks, and
    /// the bans from rooms that they were never in.
    Removals,
}

/// What the inbox lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Everything that would have notified.
    All,
    /// Mentions.
    Mentions,
    /// Direct rooms.
    Direct,
    /// Replies in threads.
    Threads,
    /// Invitations and nothing else: what the Invites tab lists. The head of
    /// the Messages tab does not offer it, and no other filter lists an
    /// invitation.
    Invites,
}

/// What the inbox shows: its tab, and what the Messages tab stands at,
/// which it keeps while another tab is shown (D437).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct View {
    /// The tab that is shown.
    pub tab: Tab,
    /// The filter of the Messages tab. Never [`Filter::Invites`], as long
    /// as [`turned`] alone changes it.
    pub filter: Filter,
    /// Whether the Messages tab lists the read messages too.
    pub show_read: bool,
}

/// What the user asks of the inbox's head, by a key, a click or the palette.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// This tab.
    Tab(Tab),
    /// The tab after this one.
    NextTab,
    /// The tab before this one.
    PrevTab,
    /// This filter, on the Messages tab. [`Filter::Invites`] is none of
    /// that tab's: it asks for the Invites tab.
    Filter(Filter),
    /// The filter after this one.
    NextFilter,
    /// The filter before this one.
    PrevFilter,
    /// The read messages too, or no longer.
    ShowRead,
}

/// A room of the inbox and the messages listed under it.
#[derive(Clone, PartialEq, Eq)]
pub struct Group {
    /// The room, as a place in the rooms given.
    pub room: usize,
    /// Whether a message of the room is unread, listed or not, or older ones
    /// may be.
    pub unread: bool,
    /// Whether one of these is a mention, loaded or not.
    pub mention: bool,
    /// How many unread mentions are held of the room that the filter lets
    /// through, listed or not: the number beside `@`.
    pub mentions: usize,
    /// The messages listed, as places in the messages given, in their order.
    pub notes: Vec<usize>,
    /// How many more the filter wants: the number of the row "N more".
    pub more: usize,
    /// Whether messages that notify are counted and not loaded, and were not
    /// looked for: whether the row that looks for them stands under the room.
    pub further: bool,
    /// The message the heading opens, as a place in the messages given: the
    /// first unread mention, listed or not, or else the first message.
    pub opens: Option<usize>,
}

/// What a tab of the inbox says, or the button in the status bar for them all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// How many wait: unread messages on the Messages tab, invitations on
    /// the Invites tab, and people who ask to join on the Requests tab.
    pub count: usize,
    /// Whether an unread mention is among them. An invitation is none, and
    /// neither is a request.
    pub mention: bool,
}

/// A row of the inbox, as the selection follows it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// A group's heading, or an invitation; or, below the open line of
    /// [`Row::Bans`], a room that the account was banned from.
    Room {
        /// The account.
        account: AcctRef,
        /// The room as that account's interned key.
        room: u64,
    },
    /// A message's line.
    Note {
        /// The event.
        event: u64,
    },
    /// The row that shows a room's further messages, or five again; or, on the
    /// Requests tab, below a room's people, what stands for those who are not
    /// listed.
    More {
        /// The account.
        account: AcctRef,
        /// The room as that account's interned key.
        room: u64,
    },
    /// The row that looks for a room's older messages.
    Older {
        /// The account.
        account: AcctRef,
        /// The room as that account's interned key.
        room: u64,
    },
    /// The folded line of the bans from rooms the accounts were never in
    /// ([`other_bans`]), open or not. There is one at most, for all accounts.
    Bans,
    /// The last line of the Messages tab, about the rooms that were not looked
    /// through ([`unloaded::unchecked`]). There is one at most, for all accounts.
    Unchecked,
    /// Somebody who asks to join a room, on the Requests tab. It names no
    /// account: whichever of the profile's accounts answers ([`who_answers`]),
    /// it is this row.
    Request {
        /// The room as the profile's number for it, which is the same for each
        /// of its accounts. It is no account's interned key.
        room: u64,
        /// Who asks, as the profile's number for them, likewise.
        user: u64,
    },
}

/// What one account may do about the requests to join a room, each `true` where
/// it may do so to anybody who is listed there, and whether it can do anything
/// now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Answers {
    /// It may let somebody in.
    pub lets_in: bool,
    /// It may turn somebody down.
    pub turns_down: bool,
    /// It may ban somebody.
    pub bans: bool,
    /// Nothing goes out as this account until the user starts it or signs it
    /// in. What it may do is said all the same.
    pub off: bool,
}

/// What happens to the list of requests to join, for [`settles`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Settle {
    /// The rows under the pointer or the selection changed, for whatever
    /// reason but the user's own choice: somebody was answered, a stranger
    /// asked and stands on top, one withdrew, or another account answers.
    Moved,
    /// The user moved the selection by hand.
    Chosen,
    /// The user pressed what lets somebody in without a question: a key, a
    /// button or a menu entry.
    Pressed,
}

/// Decides whether the inbox lists an event one account received. `settings`
/// holds the settings resolved for the event's (account, room), and `own` the
/// users of the profile's local accounts, as
/// [`decide_notification`](crate::notify::decide_notification) takes them.
///
/// - IB-1: what that decision would show, were `notifications.messages.enabled` on and
///   do-not-disturb off, with nothing shown before.
/// - IB-13: the function has no precondition and never panics.
pub fn listed(ev: &EventFacts<'_>, settings: NotifySettings, own: &[u64]) -> (list: bool)
    ensures
        list == spec_lists(ev@, settings, own@),
        // IB-1. Exactly what the push rules and the room's level let
        // through, from nobody's own account unless those notify, and in a
        // thread only a mention or where the room's threads, or this one,
        // are followed.
        list <==> {
            &&& ev.push_notify
            &&& settings.from_own_accounts || !own@.contains(ev.sender)
            &&& ev.thread matches Some(reply) ==> ev.push_highlight || reply.mode is All || (
            reply.mode is Subscribed && reply.subscription is Subscribed)
        },
{
    let shown: Vec<Shown> = Vec::new();
    let on = NotifySettings { enabled: true, do_not_disturb: false, ..settings };
    proof {
        lemma_nt1_what_a_first_event_shows(ev@, on, own@);
    }
    matches!(notify::decide_notification(ev, on, own, shown.as_slice()), NotifyAnswer::Show(_))
}

/// The list once a message arrived, from a sync or from looking further back.
///
/// IB-2: an event the list does not hold goes in by its own time, before the
/// first message that is not later, and the others keep their order. Of a list
/// that is then longer than [`MAX_NOTES`] the oldest message that is done goes,
/// and the oldest of all only where none is done: either can be the new one.
/// Where the list holds the event without a mention and `new` is one, the held
/// message goes out and `new` goes in by its time: as it is given where it is
/// of another account, also where the held one was done, since the reading of
/// an account that is not mentioned does not read the mention; and done if that
/// was where it is of the same account, which hears of an event again once it
/// can read it. Otherwise the list stays as it is. So a message is under the
/// first account that it mentions, and without a mention under the first that
/// received it. A list that stood by time does so afterwards. The list holds an
/// event at most once; in one that held it twice, its first place would decide,
/// and no other would go out.
pub fn note_added(notes: Vec<Note>, new: Note) -> (list: Vec<Note>)
    ensures
        list@ == spec_added(notes@, new),
        // IB-2, in numbers. An event that is not held goes in at the place
        // that has only later ones before it and none later at it.
        (forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != new.event)
            ==> list@.len() == if notes@.len() < 500 {
            notes@.len() + 1
        } else {
            500
        },
        forall|p: int|
            #![trigger notes@.insert(p, new)]
            0 <= p <= notes@.len() < 500 && (forall|i: int|
                0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != new.event) && (forall|
                i: int,
            |
                0 <= i < p ==> (#[trigger] notes@[i]).at > new.at) && (p < notes@.len()
                ==> notes@[p].at <= new.at) ==> list@ == notes@.insert(p, new),
        // From a full list the last message goes that is done, or else the
        // last of all, the new one counted among them.
        forall|p: int, d: int|
            #![trigger notes@.insert(p, new)[d]]
            0 <= p <= notes@.len() && notes@.len() == 500 && (forall|i: int|
                0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != new.event) && (forall|
                i: int,
            |
                0 <= i < p ==> (#[trigger] notes@[i]).at > new.at) && (p < notes@.len()
                ==> notes@[p].at <= new.at) && 0 <= d <= 500 && (forall|i: int|
                d < i <= 500 ==> !(#[trigger] notes@.insert(p, new)[i]).done) && (notes@.insert(
                p,
                new,
            )[d].done || d == 500 && forall|i: int|
                0 <= i <= 500 ==> !(#[trigger] notes@.insert(p, new)[i]).done) ==> list@
                == notes@.insert(p, new).remove(d),
        // So no unread message goes while one that is done is held.
        forall|i: int, j: int|
            0 <= i < notes@.len() <= 500 && 0 <= j < notes@.len() && !(#[trigger] notes@[i]).done
                && (#[trigger] notes@[j]).done && (forall|k: int|
                0 <= k < notes@.len() ==> (#[trigger] notes@[k]).event != new.event)
                ==> list@.contains(notes@[i]),
        // Of one that is held, only its first message can go, and only for a
        // mention where it is none.
        forall|p: int|
            0 <= p < notes@.len() && (#[trigger] notes@[p]).event == new.event && (forall|i: int|
                0 <= i < p ==> (#[trigger] notes@[i]).event != new.event) && (!new.mention
                || notes@[p].mention) ==> list@ == notes@,
        forall|p: int, q: int|
            #![trigger notes@.remove(p)[q]]
            0 <= p < notes@.len() && notes@[p].event == new.event && (forall|i: int|
                0 <= i < p ==> (#[trigger] notes@[i]).event != new.event) && new.mention
                && !notes@[p].mention && 0 <= q < notes@.len() && (forall|i: int|
                0 <= i < q ==> (#[trigger] notes@.remove(p)[i]).at > new.at) && (q < notes@.len()
                - 1 ==> notes@.remove(p)[q].at <= new.at) ==> {
                &&& list@.len() == notes@.len()
                &&& notes@[p].account == new.account ==> list@[q] == Note {
                    done: notes@[p].done,
                    ..new
                }
                &&& notes@[p].account != new.account ==> list@[q] == new
                &&& list@.remove(q) == notes@.remove(p)
            },
        // A list that stands by time does so afterwards.
        (forall|i: int, j: int|
            0 <= i < j < notes@.len() ==> (#[trigger] notes@[i]).at >= (#[trigger] notes@[j]).at)
            ==> (forall|i: int, j: int|
            0 <= i < j < list@.len() ==> (#[trigger] list@[i]).at >= (#[trigger] list@[j]).at),
        // After a mention the list holds one, this account's or another's,
        // unless it is full of later messages that are not done.
        new.mention && (notes@.len() < 500 || exists|i: int|
            0 <= i < notes@.len() && ((#[trigger] notes@[i]).event == new.event || notes@.len()
                == 500 && !new.done && (notes@[i].done || notes@[i].at <= new.at))) ==> exists|
            i: int,
        |
            0 <= i < list@.len() && (#[trigger] list@[i]).event == new.event && list@[i].mention,
{
    proof {
        lemma_held_from(notes@, new.event, 0);
        if spec_no_such(notes@, new.event) {
            lemma_new_with_room(notes@, new);
        }
        if spec_by_time(notes@) {
            lemma_added_by_time(notes@, new);
        }
        if new.mention && spec_stays(notes@, new) {
            lemma_mention_is_held(notes@, new);
        }
        assert forall|p: int|
            #![trigger notes@.insert(p, new)]
            spec_is_slot(notes@, new.at, p) && notes@.len() < 500 && spec_no_such(
                notes@,
                new.event,
            ) implies spec_added(notes@, new) == notes@.insert(p, new) by {}
        assert forall|p: int, d: int|
            #![trigger notes@.insert(p, new)[d]]
            spec_no_such(notes@, new.event) && notes@.len() == 500 && spec_is_slot(
                notes@,
                new.at,
                p,
            ) && spec_is_last(notes@.insert(p, new), d) implies spec_added(notes@, new)
            == notes@.insert(p, new).remove(d) by {
            lemma_new_in_full(notes@, new, p, d);
        }
        assert forall|i: int, j: int|
            0 <= i < notes@.len() <= 500 && 0 <= j < notes@.len() && !(#[trigger] notes@[i]).done
                && (#[trigger] notes@[j]).done && spec_no_such(
                notes@,
                new.event,
            ) implies spec_added(notes@, new).contains(notes@[i]) by {
            lemma_unread_stays(notes@, new, i, j);
        }
        assert forall|p: int|
            #![trigger notes@[p]]
            spec_first_held(notes@, new.event, p) && (!new.mention
                || notes@[p].mention) implies spec_added(notes@, new) == notes@ by {
            lemma_added_held(notes@, new, p);
        }
        assert forall|p: int, q: int|
            #![trigger notes@.remove(p)[q]]
            spec_first_held(notes@, new.event, p) && new.mention && !notes@[p].mention && 0 <= q
                && spec_is_slot(notes@.remove(p), new.at, q) implies {
            let list = spec_added(notes@, new);
            &&& list.len() == notes@.len()
            &&& notes@[p].account == new.account ==> list[q] == Note { done: notes@[p].done, ..new }
            &&& notes@[p].account != new.account ==> list[q] == new
            &&& list.remove(q) == notes@.remove(p)
        } by {
            lemma_takes_over(notes@, new, p, q);
        }
    }
    match held_at(notes.as_slice(), new.event) {
        Some(at) => {
            let held = notes[at];
            proof {
                lemma_held_from(notes@, new.event, 0);
            }
            if !new.mention || held.mention {
                return notes;
            }
            let mut list = notes;
            list.remove(at);
            let done = if held.account.same(new.account) {
                held.done
            } else {
                new.done
            };
            placed(list, Note { done, ..new })
        },
        None => cut(placed(notes, new)),
    }
}

/// Whether a receipt for a message of the time `at` in a room of an account
/// covers a message.
fn covered(note: Note, account: AcctRef, room: u64, receipt: Receipt, at: u64) -> (covers: bool)
    ensures
        covers == spec_covered(note, account, room, receipt, at),
{
    !note.stands && note.room == room && note.at <= at && note.account.same(account)
        && match receipt {
        Receipt::Whole => true,
        Receipt::Main => note.thread.is_none(),
        Receipt::Thread(root) => match note.thread {
            Some(of) => of == root,
            None => false,
        },
    }
}

/// The list once a read receipt of the account's own came, from here or from
/// another device, for a message of the time `at`.
///
/// IB-3: the messages it covers are done, and nothing else changes: those of
/// that room of that account, no later than `at`, in the thread it names, or
/// outside every thread, or all where it names neither. IB-37: none of them
/// covers an entry that stands.
///
/// A receipt is handed over once, when it comes, after the messages that came
/// before it or with it, and never again after an arrival: the times are those
/// of the senders' servers, so a message that comes later can have an earlier
/// time and is unread all the same. Whether a message is read that a look or a
/// gap found is [`look::unread_events`]' answer alone.
pub fn receipt_seen(
    notes: Vec<Note>,
    account: AcctRef,
    room: u64,
    receipt: Receipt,
    at: u64,
) -> (list: Vec<Note>)
    ensures
        list@ == notes@.map_values(
            |note: Note| spec_marked(note, spec_covered(note, account, room, receipt, at)),
        ),
        list@.len() == notes@.len(),
        forall|i: int|
            0 <= i < list@.len() ==> {
                &&& Note { done: notes@[i].done, ..#[trigger] list@[i] } == notes@[i]
                &&& notes@[i].done ==> list@[i].done
                &&& list@[i].done && !notes@[i].done ==> notes@[i].account == account
                    && notes@[i].room == room && notes@[i].at
                    <= at
                // IB-37: an entry that stands is as it was, whatever came.
                &&& notes@[i].stands ==> list@[i] == notes@[i]
                &&& notes@[i].account == account && notes@[i].room == room && notes@[i].at <= at
                    && !notes@[i].stands ==> match (receipt, notes@[i].thread) {
                    (Receipt::Whole, _) => list@[i].done,
                    (Receipt::Main, None) => list@[i].done,
                    (Receipt::Main, Some(_)) => list@[i].done == notes@[i].done,
                    (Receipt::Thread(_), None) => list@[i].done == notes@[i].done,
                    (Receipt::Thread(root), Some(of)) => list@[i].done == (notes@[i].done || root
                        == of),
                }
            },
{
    let ghost given = notes@;
    let mut list = notes;
    let mut place: usize = 0;
    while place < list.len()
        invariant
            place <= list@.len(),
            list@.len() == given.len(),
            forall|i: int|
                0 <= i < place ==> #[trigger] list@[i] == spec_marked(
                    given[i],
                    spec_covered(given[i], account, room, receipt, at),
                ),
            forall|i: int| place <= i < list@.len() ==> #[trigger] list@[i] == given[i],
        decreases list@.len() - place,
    {
        let note = list[place];
        if covered(note, account, room, receipt, at) {
            list[place] = Note { done: true, ..note };
        }
        place += 1;
    }
    list
}

/// The list once a message was deleted, or once an event was heard again, now
/// with its text, and [`listed`] does not list what it turned out to be: the
/// shell takes it out here, since [`note_added`] only puts in.
///
/// IB-14: the messages of the event are gone, and the others are as they were
/// and in their order.
pub fn note_removed(notes: Vec<Note>, event: u64) -> (list: Vec<Note>)
    ensures
        list@ == notes@.filter(|note: Note| note.event != event),
        list@.len() <= notes@.len(),
        forall|i: int| 0 <= i < list@.len() ==> (#[trigger] list@[i]).event != event,
        forall|i: int|
            0 <= i < notes@.len() && (#[trigger] notes@[i]).event != event ==> list@.contains(
                notes@[i],
            ),
        (forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != event) ==> list@
            == notes@,
{
    let ghost keeps = |note: Note| note.event != event;
    let mut list = notes;
    let mut kept: usize = 0;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            kept <= at <= list@.len(),
            list@.len() == notes@.len(),
            keeps == (|note: Note| note.event != event),
            list@.take(kept as int) == notes@.take(at as int).filter(keeps),
            forall|i: int| at <= i < list@.len() ==> #[trigger] list@[i] == notes@[i],
        decreases list@.len() - at,
    {
        let note = list[at];
        proof {
            lemma_filter_step(notes@, keeps, at as int);
        }
        if note.event != event {
            list[kept] = note;
            kept += 1;
        }
        at += 1;
    }
    list.truncate(kept);
    proof {
        assert(notes@.take(at as int) =~= notes@);
        lemma_kept(notes@, keeps);
    }
    list
}

/// The list once an account left the profile.
///
/// IB-14: the messages under that account are gone, and the others are as
/// they were and in their order.
pub fn account_removed(notes: Vec<Note>, account: AcctRef) -> (list: Vec<Note>)
    ensures
        list@ == notes@.filter(|note: Note| note.account != account),
        list@.len() <= notes@.len(),
        forall|i: int| 0 <= i < list@.len() ==> (#[trigger] list@[i]).account != account,
        forall|i: int|
            0 <= i < notes@.len() && (#[trigger] notes@[i]).account != account ==> list@.contains(
                notes@[i],
            ),
        (forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).account != account)
            ==> list@ == notes@,
{
    let ghost keeps = |note: Note| note.account != account;
    let mut list = notes;
    let mut kept: usize = 0;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            kept <= at <= list@.len(),
            list@.len() == notes@.len(),
            keeps == (|note: Note| note.account != account),
            list@.take(kept as int) == notes@.take(at as int).filter(keeps),
            forall|i: int| at <= i < list@.len() ==> #[trigger] list@[i] == notes@[i],
        decreases list@.len() - at,
    {
        let note = list[at];
        proof {
            lemma_filter_step(notes@, keeps, at as int);
        }
        if !note.account.same(account) {
            list[kept] = note;
            kept += 1;
        }
        at += 1;
    }
    list.truncate(kept);
    proof {
        assert(notes@.take(at as int) =~= notes@);
        lemma_kept(notes@, keeps);
    }
    list
}

/// Whether the message at place `at` counts as read.
///
/// IB-4: it is done; or its room is not in `rooms`; or it is one that its room
/// does not notify of, which an entry that stands never is (IB-37). Neither
/// another message nor what the account counts in
/// the room has a say. A place that is no message's is read.
pub fn note_read(rooms: &[InboxRoom], notes: &[Note], at: usize) -> (read: bool)
    ensures
        read == !spec_unread(rooms@, notes@, at as int),
        // IB-4, case by case.
        at >= notes@.len() ==> read,
        at < notes@.len() && notes@[at as int].done ==> read,
        at < notes@.len() && (forall|r: int|
            0 <= r < rooms@.len() ==> (#[trigger] rooms@[r]).account != notes@[at as int].account
                || rooms@[r].room != notes@[at as int].room) ==> read,
        forall|r: int|
            at < notes@.len() && !notes@[at as int].done && #[trigger] spec_place_of(
                rooms@,
                notes@[at as int].account,
                notes@[at as int].room,
                r,
            ) ==> {
                let room = rooms@[r];
                let note = notes@[at as int];
                &&& note.stands ==> !read
                &&& !note.stands && room.silenced ==> read
                &&& !room.silenced && note.loud ==> !read
                &&& !room.silenced && !room.mentions_only ==> !read
                &&& !note.stands && !note.loud && room.mentions_only ==> read
            },
{
    if at >= notes.len() {
        return true;
    }
    let home = place_of(rooms, notes[at].account, notes[at].room);
    !is_unread(rooms, notes, at, home)
}

/// Decides the inbox's groups, the first to draw first, from the rooms of the
/// room lists and the messages held, the newest first.
///
/// - IB-5: a group lists the first [`GROUP_NOTES`] messages of its room that
///   the filter and `show_read` want, or all where the user asked for the
///   whole, and says how many more there are.
/// - IB-6: a group is unread, and has a mention, by the messages the inbox
///   holds and the older ones it was not looked through for, whatever the
///   filter.
/// - IB-7: a room has at most one group, and the filter says which have one:
///   under `Invites` those that the account is invited to, muted or not, and
///   under every other filter none of these and none of a muted account.
/// - IB-37: a room that is muted itself has a group exactly where the filter and
///   `show_read` want an entry of it that stands, and lists such entries alone.
///   That it was not looked through, and what it counts, says nothing there.
/// - IB-8: rooms with an unread mention, then the other unread rooms, then the
///   rest; in each the latest first, by the messages listed, or by the room's
///   own time where none is. So invitations stand the latest first.
/// - IB-19: a heading opens the first unread mention under it, listed or not,
///   or else its first message.
/// - IB-21: a group counts the unread mentions held of its room that the filter
///   lets through, listed or not.
/// - IB-13: the function has no precondition and never panics, and the
///   contract allows one answer.
pub fn inbox_groups(
    rooms: &[InboxRoom],
    notes: &[Note],
    filter: Filter,
    show_read: bool,
) -> (groups: Vec<Group>)
    ensures
        spec_inbox(rooms@, notes@, filter, show_read, groups@),
        // IB-5. Five messages or all, and what is left of them counted.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& group.room < rooms@.len()
                &&& group.notes@.len() + group.more <= notes@.len()
                &&& room.whole ==> group.more == 0
                &&& !room.whole ==> group.notes@.len() <= 5
                &&& group.more > 0 ==> group.notes@.len() == 5
                &&& room.invited ==> group.notes@.len() == 0 && group.more == 0 && !group.further
                    && !group.unread && !group.mention
            },
        // Each listed is of the group's room and of the kind asked for, in
        // the list's order.
        forall|k: int, a: int|
            0 <= k < groups@.len() && 0 <= a < (#[trigger] groups@[k]).notes@.len() ==> {
                let i = (#[trigger] groups@[k].notes@[a]) as int;
                let room = rooms@[groups@[k].room as int];
                &&& i < notes@.len()
                &&& notes@[i].account == room.account
                &&& notes@[i].room == room.room
                &&& a > 0 ==> groups@[k].notes@[a - 1] < i
                &&& room.mentions_only ==> notes@[i].loud || notes@[i].stands
                &&& room.silenced ==> notes@[i].stands
                &&& !show_read ==> !notes@[i].done
                &&& filter is Mentions ==> notes@[i].mention
                &&& filter is Threads ==> notes@[i].thread is Some
            },
        // And each such message is listed, or is one of the "more" and older
        // than the five.
        forall|k: int, i: int|
            0 <= k < groups@.len() && 0 <= i < notes@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                let note = #[trigger] notes@[i];
                ({
                    &&& !room.invited && note.account == room.account && note.room == room.room
                    &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
                    &&& show_read || !note.done
                    &&& filter is Mentions ==> note.mention
                    &&& filter is Threads ==> note.thread is Some
                }) ==> groups@[k].notes@.contains(i as usize) || groups@[k].more > 0
                    && groups@[k].notes@[4] < i
            },
        // IB-6. Unread by a message of the room that is not done, listed or
        // not, or by a count of what notifies where older messages were not
        // looked for; and never by a count alone.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& group.further <==> room.further && room.missing > 0 && !room.invited
                    && !room.silenced
                &&& group.unread <==> group.further || !room.invited && exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && !notes@[i].done && (notes@[i].stands
                        || !room.silenced && (notes@[i].loud || !room.mentions_only))
                &&& group.mention <==> group.further && room.missing_mentions > 0 || !room.invited
                    && exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && !notes@[i].done && notes@[i].mention && (
                    notes@[i].stands || !room.silenced && (notes@[i].loud || !room.mentions_only))
            },
        // IB-19. A heading opens something exactly where a message is listed:
        // the first of these, or a mention that is not done, and never one
        // that stands after another such mention, listed or not.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& group.opens is None <==> group.notes@.len() == 0
                &&& group.opens matches Some(o) ==> {
                    &&& o < notes@.len()
                    &&& group.notes@[0] <= o
                    &&& o != group.notes@[0] ==> notes@[o as int].mention && !notes@[o as int].done
                    &&& group.notes@.contains(o) || group.more > 0
                }
            },
        forall|k: int, i: int|
            0 <= k < groups@.len() && 0 <= i < notes@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                let note = #[trigger] notes@[i];
                ({
                    &&& !room.invited && note.account == room.account && note.room == room.room
                    &&& note.mention && !note.done
                    &&& note.stands || !room.silenced && (!room.mentions_only || note.loud)
                    &&& filter is Threads ==> note.thread is Some
                }) ==> (groups@[k].opens matches Some(o) && o <= i && notes@[o as int].mention
                    && !notes@[o as int].done)
            },
        // IB-21. The mentions are among the group's messages, and there is one
        // exactly where the heading opens one. Under `Mentions` without the
        // read messages they are all of them.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                &&& group.mentions <= group.notes@.len() + group.more
                &&& group.mentions > 0 <==> (group.opens matches Some(o) && notes@[o as int].mention
                    && !notes@[o as int].done)
                &&& group.mentions > 0 ==> group.mention
                &&& group.mention && !group.further && !(filter is Threads) ==> group.mentions > 0
                &&& filter is Mentions && !show_read ==> group.mentions == group.notes@.len()
                    + group.more
            },
        // IB-7. What a group is of, under each filter: an invitation under
        // `Invites` and under no other, and else a message, or older messages
        // not looked for, of an account that is not muted. IB-37: of a room
        // that is muted itself, a message, which is one that stands.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& room.invited <==> filter is Invites
                &&& !room.invited ==> !room.muted
                &&& !room.invited ==> group.notes@.len() > 0 || group.further
                &&& !room.invited && room.silenced ==> group.notes@.len() > 0 && !group.further
                &&& filter is Direct ==> room.direct
                &&& filter is Threads ==> group.notes@.len() > 0
                &&& filter is Mentions ==> group.notes@.len() > 0 || room.missing_mentions > 0
                &&& !show_read && !room.invited ==> group.unread
            },
        // IB-7. No (account, room) has two groups.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() ==> rooms@[(#[trigger] groups@[j]).room as int].account
                != rooms@[(#[trigger] groups@[k]).room as int].account
                || rooms@[groups@[j].room as int].room != rooms@[groups@[k].room as int].room,
        // IB-7. No invitation is left out, also where its account or its room
        // is muted, and no room that was not looked through and counts what
        // the filter is for.
        forall|r: int|
            #![trigger rooms@[r]]
            0 <= r < rooms@.len() && spec_place_of(rooms@, rooms@[r].account, rooms@[r].room, r)
                && {
                let older = !rooms@[r].invited && rooms@[r].further && rooms@[r].missing > 0
                    && !rooms@[r].muted && !rooms@[r].silenced;
                match filter {
                    Filter::All => older,
                    Filter::Mentions => older && rooms@[r].missing_mentions > 0,
                    Filter::Direct => older && rooms@[r].direct,
                    Filter::Threads => false,
                    Filter::Invites => rooms@[r].invited,
                }
            } ==> exists|k: int| 0 <= k < groups@.len() && (#[trigger] groups@[k]).room == r,
        // IB-7. Nor is one with a message that the filter wants.
        forall|r: int, i: int|
            0 <= i < notes@.len() && #[trigger] spec_place_of(
                rooms@,
                notes@[i].account,
                notes@[i].room,
                r,
            ) && {
                let room = rooms@[r];
                let note = notes@[i];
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
            } ==> exists|k: int| 0 <= k < groups@.len() && (#[trigger] groups@[k]).room == r,
        // IB-8. No mention after a room without one, no unread room after a
        // read one, and of invitations the latest first.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() ==> {
                let first = rooms@[(#[trigger] groups@[j]).room as int];
                let second = rooms@[(#[trigger] groups@[k]).room as int];
                &&& filter is Invites ==> first.at >= second.at
                &&& groups@[k].mention ==> groups@[j].mention
                &&& groups@[k].unread ==> groups@[j].unread
            },
        // IB-8. Of two groups with the same marks the first has the newer first
        // message, whatever the times of their rooms, in a list that stands by
        // time; the room's time stands in where there is no message.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() && (#[trigger] groups@[j]).mention == (
            #[trigger] groups@[k]).mention && groups@[j].unread == groups@[k].unread && (forall|
                a: int,
                b: int,
            |
                0 <= a < b < notes@.len() ==> (#[trigger] notes@[a]).at >= (
                #[trigger] notes@[b]).at) ==> (if groups@[j].notes@.len() > 0 {
                notes@[groups@[j].notes@[0] as int].at
            } else {
                rooms@[groups@[j].room as int].at
            }) >= (if groups@[k].notes@.len() > 0 {
                notes@[groups@[k].notes@[0] as int].at
            } else {
                rooms@[groups@[k].room as int].at
            }),
{
    hide(spec_inbox);
    let groups = sorted_groups(rooms, notes, filter, show_read);
    proof {
        lemma_inbox_in_words(rooms@, notes@, filter, show_read, groups@);
        lemma_all_are_listed(rooms@, notes@, filter, show_read, groups@);
        lemma_all_are_grouped(rooms@, notes@, filter, show_read, groups@);
        if spec_by_time(notes@) {
            lemma_first_messages_in_order(rooms@, notes@, filter, show_read, groups@);
        }
    }
    groups
}

/// What the Messages tab says, for the groups of [`inbox_groups`] under
/// [`Filter::All`] without the read messages.
///
/// - IB-20: each group counts its messages, listed or not. A room of which only
///   older messages may wait counts nothing, since none is known, and neither
///   does a mention that is only counted. A sum past the largest number is that
///   number.
/// - IB-13: the function has no precondition and never panics.
pub fn waiting(groups: &[Group]) -> (answer: Waiting)
    ensures
        answer.count == if spec_waiting(groups@, groups@.len()) <= usize::MAX {
            spec_waiting(groups@, groups@.len()) as int
        } else {
            usize::MAX as int
        },
        answer.mention <==> exists|k: int|
            0 <= k < groups@.len() && (#[trigger] groups@[k]).mentions > 0,
        // IB-20. Nothing exactly where no group has a message, no fewer than
        // one group has or than there are groups with one, and exactly one a
        // group where each has one message.
        answer.count == 0 <==> forall|k: int|
            0 <= k < groups@.len() ==> (#[trigger] groups@[k]).notes@.len() == 0 && groups@[k].more
                == 0,
        forall|k: int|
            0 <= k < groups@.len() ==> answer.count >= (#[trigger] groups@[k]).notes@.len()
                && answer.count >= groups@[k].more,
        (forall|k: int| 0 <= k < groups@.len() ==> (#[trigger] groups@[k]).notes@.len() > 0)
            ==> answer.count >= groups@.len(),
        (forall|k: int|
            0 <= k < groups@.len() ==> (#[trigger] groups@[k]).notes@.len() + groups@[k].more == 1)
            ==> answer.count == groups@.len(),
        groups@.len() == 1 && groups@[0].notes@.len() + groups@[0].more <= usize::MAX
            ==> answer.count == groups@[0].notes@.len() + groups@[0].more,
{
    let mut count: usize = 0;
    let mut mention = false;
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            at <= groups@.len(),
            count == if spec_waiting(groups@, at as nat) <= usize::MAX {
                spec_waiting(groups@, at as nat) as int
            } else {
                usize::MAX as int
            },
            mention <==> exists|k: int| 0 <= k < at && (#[trigger] groups@[k]).mentions > 0,
        decreases groups@.len() - at,
    {
        let group = &groups[at];
        count = count.saturating_add(group.notes.len()).saturating_add(group.more);
        if group.mentions > 0 {
            mention = true;
        }
        at += 1;
    }
    proof {
        lemma_waiting_in_words(groups@, groups@.len());
        assert forall|k: int| 0 <= k < groups@.len() implies (#[trigger] groups@[k]).notes@.len()
            <= usize::MAX by {
            assert(groups@[k].notes.len() == groups@[k].notes@.len());
        }
        if groups@.len() == 1 {
            assert(spec_waiting(groups@, 0) == 0);
        }
    }
    Waiting { count, mention }
}

/// Decides whether a message in a direct chat is among those that
/// [`waiting`] counts, for the look of that number (NL-15). `rooms` are those
/// that the groups were made from.
///
/// The function has no precondition and never panics.
pub fn direct_waits(rooms: &[InboxRoom], groups: &[Group]) -> (waits: bool)
    ensures
        waits <==> exists|k: int|
            0 <= k < groups@.len() && (#[trigger] groups@[k]).room < rooms@.len()
                && rooms@[groups@[k].room as int].direct && groups@[k].notes@.len()
                + groups@[k].more > 0,
{
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            at <= groups@.len(),
            forall|k: int|
                0 <= k < at ==> !((#[trigger] groups@[k]).room < rooms@.len()
                    && rooms@[groups@[k].room as int].direct && groups@[k].notes@.len()
                    + groups@[k].more > 0),
        decreases groups@.len() - at,
    {
        let group = &groups[at];
        if group.room < rooms.len() && rooms[group.room].direct && (!group.notes.is_empty()
            || group.more > 0) {
            return true;
        }
        at += 1;
    }
    false
}

/// What the Invites tab says, for the groups of [`inbox_groups`] under
/// [`Filter::Invites`].
///
/// - IB-24: each group counts one whose room its account is invited to, where
///   neither the account nor the room itself is muted. A muted invitation is
///   listed and not counted, any other group counts nothing, and so does one
///   whose room is no place of `rooms`. An invitation is no mention.
/// - IB-13: the function has no precondition and never panics.
pub fn invites_waiting(rooms: &[InboxRoom], groups: &[Group]) -> (answer: Waiting)
    ensures
        answer.count == spec_invites_waiting(rooms@, groups@, groups@.len()),
        !answer.mention,
        // IB-24. No more than there are groups; nothing exactly where no group
        // is an invitation that is not muted, and all of them exactly where
        // each is one.
        answer.count <= groups@.len(),
        answer.count == 0 <==> forall|k: int|
            0 <= k < groups@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                groups@[k].room >= rooms@.len() || !room.invited || room.muted || room.silenced
            },
        answer.count == groups@.len() <==> forall|k: int|
            0 <= k < groups@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                groups@[k].room < rooms@.len() && room.invited && !room.muted && !room.silenced
            },
{
    let mut count: usize = 0;
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            count <= at <= groups@.len(),
            count == spec_invites_waiting(rooms@, groups@, at as nat),
        decreases groups@.len() - at,
    {
        let place = groups[at].room;
        if place < rooms.len() {
            let room = rooms[place];
            if room.invited && !room.muted && !room.silenced {
                count += 1;
            }
        }
        at += 1;
    }
    proof {
        lemma_invites_in_words(rooms@, groups@, groups@.len());
    }
    Waiting { count, mention: false }
}

/// What the Requests tab says. `totals` holds one number for each room in which
/// an account of the profile may answer requests to join: how many ask there,
/// those that are not listed included.
///
/// - IB-32: the sum of these numbers, or the largest number where the sum is
///   past it. No mute, no quiet hours and no "do not disturb" take a request
///   out of it: they drop its notification alone (D742). A request is no
///   mention.
/// - IB-13: the function has no precondition and never panics.
pub fn requests_waiting(totals: &[usize]) -> (answer: Waiting)
    ensures
        answer.count == if spec_asking(totals@, totals@.len()) <= usize::MAX {
            spec_asking(totals@, totals@.len()) as int
        } else {
            usize::MAX as int
        },
        !answer.mention,
        // IB-32. Nothing exactly where nobody asks, no fewer than ask to join
        // any one room, and the numbers together for one room and for two.
        answer.count == 0 <==> forall|k: int| 0 <= k < totals@.len() ==> #[trigger] totals@[k] == 0,
        forall|k: int| 0 <= k < totals@.len() ==> answer.count >= #[trigger] totals@[k],
        totals@.len() == 1 ==> answer.count == totals@[0],
        totals@.len() == 2 && totals@[0] + totals@[1] <= usize::MAX ==> answer.count == totals@[0]
            + totals@[1],
        totals@.len() == 2 && totals@[0] + totals@[1] > usize::MAX ==> answer.count == usize::MAX,
{
    let mut count: usize = 0;
    let mut at: usize = 0;
    while at < totals.len()
        invariant
            at <= totals@.len(),
            count == if spec_asking(totals@, at as nat) <= usize::MAX {
                spec_asking(totals@, at as nat) as int
            } else {
                usize::MAX as int
            },
        decreases totals@.len() - at,
    {
        count = count.saturating_add(totals[at]);
        at += 1;
    }
    proof {
        lemma_asking_in_words(totals@, totals@.len());
        if totals@.len() == 1 || totals@.len() == 2 {
            assert(spec_asking(totals@, 0) == 0);
            assert(spec_asking(totals@, 1) == totals@[0]);
        }
    }
    Waiting { count, mention: false }
}

/// How many of the three answers to a request an account may give.
fn ways(may: Answers) -> (n: u8)
    ensures
        n == spec_ways(may),
{
    let mut n: u8 = 0;
    if may.lets_in {
        n += 1;
    }
    if may.turns_down {
        n += 1;
    }
    if may.bans {
        n += 1;
    }
    n
}

/// Whether one account goes before another whatever their places are.
fn goes_before(one: Answers, other: Answers) -> (before: bool)
    ensures
        before == spec_goes_before(one, other),
{
    if one.off == other.off {
        ways(one) > ways(other)
    } else {
        other.off
    }
}

/// Under which account of the profile the requests to join a room stand, and so
/// which one answers them, as a place in `may`: one entry for each account that
/// has a list of them, in the accounts' order.
///
/// - IB-33: under an account that is not off, where there is one; among those
///   that are equally on or off under the one that may give the most of the
///   three answers, and among equals the first; under none exactly where no
///   account is given. How many people an account lists is no argument, on
///   purpose: a list that was read later, and is longer, says nothing about
///   what its account may do.
/// - IB-13: the function has no precondition and never panics.
pub fn who_answers(may: &[Answers]) -> (who: Option<usize>)
    ensures
        spec_answers(may@, who),
        who is None <==> may@.len() == 0,
        who matches Some(p) ==> p < may@.len(),
        // IB-33. One that is off answers only where all are.
        forall|q: int|
            0 <= q < may@.len() && !(#[trigger] may@[q]).off ==> !may@[who->0 as int].off,
        // Of those equally on or off, none that may do all three is passed over
        // for one that may not, none that may do two of them for one that may do
        // one, and none that may do any for one that may do nothing.
        forall|q: int|
            0 <= q < may@.len() && (#[trigger] may@[q]).off == may@[who->0 as int].off ==> {
                let best = may@[who->0 as int];
                let other = may@[q];
                &&& other.lets_in && other.turns_down && other.bans ==> best.lets_in
                    && best.turns_down && best.bans
                &&& other.lets_in && other.turns_down || other.lets_in && other.bans
                    || other.turns_down && other.bans ==> best.lets_in && best.turns_down
                    || best.lets_in && best.bans || best.turns_down && best.bans
                &&& other.lets_in || other.turns_down || other.bans ==> best.lets_in
                    || best.turns_down || best.bans
            },
        // The first of equals: each one before it that is equally on or off may
        // do fewer of the three.
        forall|q: int|
            0 <= q < may@.len() && q < who->0 && (#[trigger] may@[q]).off == may@[who->0 as int].off
                ==> {
                let best = may@[who->0 as int];
                let other = may@[q];
                &&& best.lets_in || best.turns_down || best.bans
                &&& other.lets_in || other.turns_down || other.bans ==> best.lets_in
                    && best.turns_down || best.lets_in && best.bans || best.turns_down && best.bans
                &&& other.lets_in && other.turns_down || other.lets_in && other.bans
                    || other.turns_down && other.bans ==> best.lets_in && best.turns_down
                    && best.bans && !(other.lets_in && other.turns_down && other.bans)
            },
        // One account answers, whatever it may do and be it off. Of two the one
        // that is not off does. Where that does not tell them apart, the second
        // does only where the first may not do all that it may, and always where
        // it may do that and more.
        may@.len() == 1 ==> who == Some(0usize),
        may@.len() == 2 && !may@[0].off && may@[1].off ==> who == Some(0usize),
        may@.len() == 2 && may@[0].off && !may@[1].off ==> who == Some(1usize),
        may@.len() == 2 && may@[0].off == may@[1].off && (may@[1].lets_in ==> may@[0].lets_in) && (
        may@[1].turns_down ==> may@[0].turns_down) && (may@[1].bans ==> may@[0].bans) ==> who
            == Some(0usize),
        may@.len() == 2 && may@[0].off == may@[1].off && may@[0] != may@[1] && (may@[0].lets_in
            ==> may@[1].lets_in) && (may@[0].turns_down ==> may@[1].turns_down) && (may@[0].bans
            ==> may@[1].bans) ==> who == Some(1usize),
{
    if may.is_empty() {
        return None;
    }
    let mut who: usize = 0;
    let mut at: usize = 1;
    while at < may.len()
        invariant
            who < at <= may@.len(),
            forall|q: int| 0 <= q < who ==> spec_goes_before(may@[who as int], #[trigger] may@[q]),
            forall|q: int| who < q < at ==> !spec_goes_before(#[trigger] may@[q], may@[who as int]),
        decreases may@.len() - at,
    {
        if goes_before(may[at], may[who]) {
            who = at;
        }
        at += 1;
    }
    Some(who)
}

/// One step of what holds back an answer to a request that asks no question,
/// "Let in". When the rows change, another person stands under the selection or
/// the pointer, so a press that was meant for the one before, the other half of
/// a double click or a key held down would let in somebody the user has not
/// looked at.
///
/// `from` is the time from which such a press is counted, `None` where nothing
/// holds it back, as in the beginning. `now` is the time of the turn. Both are
/// milliseconds of one clock of the shell. The answer is `from` after the turn,
/// and whether the turn is a press that is taken.
///
/// - IB-34: a press is taken exactly where nothing holds it back or it comes
///   [`SETTLE_MS`] or more after `from`; one at a time before `from` is not.
///   After each press, taken or not, and each time the rows moved, the count
///   starts anew. Where the user moved the selection by hand, nothing holds the
///   next press back.
/// - IB-13: the function has no precondition and never panics.
pub fn settles(from: Option<u64>, turn: Settle, now: u64) -> (next: (Option<u64>, bool))
    ensures
        next == spec_settles(from, turn, now),
        // IB-34. What a turn leaves behind.
        next.0 is None <==> turn == Settle::Chosen,
        next.0 is Some ==> next.0->0 == now,
        // Nothing but a press is ever taken, and which one is, in numbers.
        next.1 <==> turn == Settle::Pressed && (from is None || from->0 + 700 <= now),
        turn == Settle::Pressed ==> {
            &&& from is None ==> next.1
            &&& from == Some(now) ==> !next.1
            &&& from == Some(0u64) && now == 699 ==> !next.1
            &&& from == Some(0u64) && now == 700 ==> next.1
            &&& from == Some(0u64) && now == u64::MAX ==> next.1
            &&& from == Some(1000u64) && now == 100 ==> !next.1
            &&& from == Some(u64::MAX) ==> !next.1
        },
{
    match turn {
        Settle::Moved => (Some(now), false),
        Settle::Chosen => (None, false),
        Settle::Pressed => {
            let taken = match from {
                None => true,
                Some(from) => now.saturating_sub(from) >= SETTLE_MS,
            };
            (Some(now), taken)
        },
    }
}

/// Whether marking so many rooms read is listed among the tasks at once, and
/// stays there when it has ended until the user clears it. Fewer are listed only
/// if they take long, and are gone from there once they are done.
///
/// - IB-41: exactly from [`MANY_ROOMS`] rooms on.
/// - IB-13: the function has no precondition and never panics.
pub fn marks_listed(rooms: usize) -> (listed: bool)
    ensures
        listed <==> rooms >= MANY_ROOMS,
        // IB-41 in numbers.
        rooms <= 19 ==> !listed,
        rooms >= 20 ==> listed,
{
    rooms >= MANY_ROOMS
}

/// What the inbox's button in the status bar says, for what each of the tabs
/// says ([`waiting`], [`invites_waiting`], [`requests_waiting`]), in any order.
///
/// - IB-24: the sum of their numbers, or the largest number where the sum is
///   past it, and a mention where one of them has one.
/// - IB-13: the function has no precondition and never panics.
pub fn waiting_in_all(tabs: &[Waiting]) -> (answer: Waiting)
    ensures
        answer.count == if spec_sum(tabs@, tabs@.len()) <= usize::MAX {
            spec_sum(tabs@, tabs@.len()) as int
        } else {
            usize::MAX as int
        },
        answer.mention <==> exists|k: int| 0 <= k < tabs@.len() && (#[trigger] tabs@[k]).mention,
        // IB-24. Nothing exactly where nothing waits on any tab, no fewer than
        // on any one of them, and the numbers together where there are two tabs
        // or three.
        answer.count == 0 <==> forall|k: int|
            0 <= k < tabs@.len() ==> (#[trigger] tabs@[k]).count == 0,
        forall|k: int| 0 <= k < tabs@.len() ==> answer.count >= (#[trigger] tabs@[k]).count,
        tabs@.len() == 2 && tabs@[0].count + tabs@[1].count <= usize::MAX ==> answer.count
            == tabs@[0].count + tabs@[1].count,
        tabs@.len() == 2 && tabs@[0].count + tabs@[1].count > usize::MAX ==> answer.count
            == usize::MAX,
        tabs@.len() == 2 ==> answer.mention == (tabs@[0].mention || tabs@[1].mention),
        tabs@.len() == 3 && tabs@[0].count + tabs@[1].count + tabs@[2].count <= usize::MAX
            ==> answer.count == tabs@[0].count + tabs@[1].count + tabs@[2].count,
        tabs@.len() == 3 && tabs@[0].count + tabs@[1].count + tabs@[2].count > usize::MAX
            ==> answer.count == usize::MAX,
        tabs@.len() == 3 ==> answer.mention == (tabs@[0].mention || tabs@[1].mention
            || tabs@[2].mention),
{
    let mut count: usize = 0;
    let mut mention = false;
    let mut at: usize = 0;
    while at < tabs.len()
        invariant
            at <= tabs@.len(),
            count == if spec_sum(tabs@, at as nat) <= usize::MAX {
                spec_sum(tabs@, at as nat) as int
            } else {
                usize::MAX as int
            },
            mention <==> exists|k: int| 0 <= k < at && (#[trigger] tabs@[k]).mention,
        decreases tabs@.len() - at,
    {
        count = count.saturating_add(tabs[at].count);
        mention = mention || tabs[at].mention;
        at += 1;
    }
    proof {
        lemma_sum_in_words(tabs@, tabs@.len());
        if tabs@.len() == 2 || tabs@.len() == 3 {
            assert(spec_sum(tabs@, 0) == 0);
            assert(spec_sum(tabs@, 1) == tabs@[0].count);
            assert(spec_sum(tabs@, 2) == tabs@[0].count + tabs@[1].count);
        }
    }
    Waiting { count, mention }
}

/// The rooms "Mark all read" covers, as places in `rooms`, for the groups the
/// inbox shows.
///
/// IB-9: the room of every group that is unread and no invitation, in the
/// groups' order. A group whose room is no place of `rooms` gives none.
pub fn to_mark(rooms: &[InboxRoom], groups: &[Group]) -> (places: Vec<usize>)
    ensures
        places@ == spec_to_mark(rooms@, groups@, groups@.len()),
        // IB-9. Each is an unread group's, none is an invitation, and no
        // such group is left out.
        places@.len() <= groups@.len(),
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) < rooms@.len()
                && !rooms@[places@[k] as int].invited && exists|j: int|
                0 <= j < groups@.len() && (#[trigger] groups@[j]).room == places@[k]
                    && groups@[j].unread,
        forall|j: int|
            0 <= j < groups@.len() && (#[trigger] groups@[j]).unread && groups@[j].room
                < rooms@.len() && !rooms@[groups@[j].room as int].invited ==> places@.contains(
                groups@[j].room,
            ),
{
    let mut places: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            at <= groups@.len(),
            places@ == spec_to_mark(rooms@, groups@, at as nat),
        decreases groups@.len() - at,
    {
        let room = groups[at].room;
        if groups[at].unread && room < rooms.len() && !rooms[room].invited {
            places.push(room);
        }
        at += 1;
    }
    proof {
        lemma_to_mark(rooms@, groups@, groups@.len());
    }
    places
}

/// Whether marking the room at place `at` of `rooms` read, by itself or with all
/// others, sends receipts for it. Its entries that stand ([`Note::stands`]) are
/// seen by the marking either way, which the shell notes by itself.
///
/// - IB-38: where something waits there that a receipt reads: an unread message
///   that is no such entry, or older ones that were not looked for. So a room
///   that is listed for its entries alone, muted or not, is marked read and
///   nothing is sent. A place that is no room's takes none.
/// - The exception that the caller knows and this function does not: a room that
///   the account is out of, by its own leaving, a removal or a ban, takes no
///   receipt whatever is answered here, since the homeserver takes none for it.
///   Nothing in [`InboxRoom`] says so. The caller leaves these rooms out first.
/// - IB-13: the function has no precondition and never panics.
pub fn takes_receipt(rooms: &[InboxRoom], notes: &[Note], at: usize) -> (takes: bool)
    ensures
        takes == spec_takes_receipt(rooms@, notes@, at as int),
        // IB-38, in the rooms' and messages' own terms.
        at >= rooms@.len() ==> !takes,
        at < rooms@.len() && spec_place_of(
            rooms@,
            rooms@[at as int].account,
            rooms@[at as int].room,
            at as int,
        ) ==> {
            let room = rooms@[at as int];
            takes <==> !room.invited && !room.silenced && (room.further && room.missing > 0
                || exists|i: int|
                0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                    && notes@[i].room == room.room && !notes@[i].done && !notes@[i].stands && (
                notes@[i].loud || !room.mentions_only))
        },
{
    if at >= rooms.len() || rooms[at].invited {
        return false;
    }
    let room = rooms[at];
    if room.further && room.missing > 0 && !room.silenced {
        return true;
    }
    let home = place_of(rooms, room.account, room.room);
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            at < rooms@.len(),
            room == rooms@[at as int],
            !room.invited,
            home < rooms@.len(),
            spec_place_of(rooms@, room.account, room.room, home as int),
            !spec_further(rooms@, at as int),
            spec_place_of(rooms@, room.account, room.room, at as int) ==> home == at,
            forall|k: int|
                0 <= k < i && #[trigger] spec_of_room(rooms@, notes@, at as int, k)
                    ==> notes@[k].stands || !spec_unread(rooms@, notes@, k),
        decreases notes@.len() - i,
    {
        let note = notes[i];
        if !note.stands && note.room == room.room && note.account.same(room.account) && is_unread(
            rooms,
            notes,
            i,
            home,
        ) {
            proof {
                assert(spec_of_room(rooms@, notes@, at as int, i as int));
                lemma_unread_at(rooms@, notes@, i as int, home as int);
            }
            return true;
        }
        i += 1;
    }
    proof {
        if spec_place_of(rooms@, room.account, room.room, at as int) {
            assert forall|k: int|
                0 <= k < notes@.len() && (#[trigger] notes@[k]).account == room.account
                    && notes@[k].room == room.room && !notes@[k].done
                    && !notes@[k].stands implies room.silenced || room.mentions_only
                && !notes@[k].loud by {
                assert(spec_of_room(rooms@, notes@, at as int, k));
                lemma_unread_at(rooms@, notes@, k, at as int);
            }
        }
    }
    false
}

/// The room to open next, as a place in `rooms`: an unread one of any account
/// that is not the focused one, whether or not the inbox lists it.
///
/// IB-10: a room can be next where its account counts anything unread in it,
/// notifying or not, or where a message held of it is unread, and it is not
/// muted, no invitation and not `focused`. That a room was not looked through
/// (`further`) alone does not make it next. Those where a mention waits go
/// first, then the latest, by the room's time and its unread messages', then
/// the one given first. None where there is none.
///
/// IB-37: an entry that stands has no say here, neither in which rooms can be
/// next nor in their order: opening the room does not read it, so it would come
/// back for ever. The answer is the same whether `notes` holds such entries or
/// the messages alone.
pub fn next_unread(rooms: &[InboxRoom], notes: &[Note], focused: Option<(AcctRef, u64)>) -> (next:
    Option<usize>)
    ensures
        spec_next_unread(rooms@, notes@, focused, next),
        // IB-10. Never a room that is muted, only invited to, focused, or
        // read.
        next matches Some(r) ==> {
            let room = rooms@[r as int];
            &&& r < rooms@.len()
            &&& !room.muted && !room.silenced && !room.invited
            &&& focused matches Some(at) ==> at.0 != room.account || at.1 != room.room
            &&& room.unread > 0 || room.missing > 0 || room.missing_mentions > 0 || exists|i: int|
                0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                    && notes@[i].room == room.room && !notes@[i].done && !notes@[i].stands && (
                notes@[i].loud || !room.mentions_only)
        },
        // Nothing that its account counts is passed over: there is a next
        // room; a mention that is counted is passed over only for another;
        // and a later room only for a mention or a later message.
        forall|q: int|
            #![trigger rooms@[q]]
            0 <= q < rooms@.len() && spec_place_of(rooms@, rooms@[q].account, rooms@[q].room, q)
                && !rooms@[q].muted && !rooms@[q].silenced && !rooms@[q].invited && focused != Some(
                (rooms@[q].account, rooms@[q].room),
            ) && (rooms@[q].unread > 0 || rooms@[q].missing > 0 || rooms@[q].missing_mentions > 0)
                ==> {
                &&& next is Some
                &&& rooms@[q].missing_mentions > 0 && rooms@[next->0 as int].missing_mentions == 0
                    ==> exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account
                        == rooms@[next->0 as int].account && notes@[i].room
                        == rooms@[next->0 as int].room && notes@[i].mention && !notes@[i].done
                        && !notes@[i].stands
                &&& rooms@[next->0 as int].missing_mentions > 0 || rooms@[next->0 as int].at
                    >= rooms@[q].at || exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account
                        == rooms@[next->0 as int].account && notes@[i].room
                        == rooms@[next->0 as int].room && !notes@[i].done && !notes@[i].stands && (
                    notes@[i].mention || notes@[i].at >= rooms@[q].at)
            },
{
    let found = read_notes(rooms, notes);
    let firsts = first_places(rooms);
    let mut next: Option<usize> = None;
    let mut next_calls = false;
    let mut next_time: u64 = 0;
    let mut r: usize = 0;
    while r < rooms.len()
        invariant
            r <= rooms@.len(),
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
            next is None ==> forall|q: int|
                0 <= q < r ==> !#[trigger] spec_awaits(rooms@, notes@, focused, q),
            next matches Some(n) ==> {
                &&& n < r
                &&& spec_awaits(rooms@, notes@, focused, n as int)
                &&& next_calls == spec_calls(rooms@, notes@, n as int)
                &&& next_time == spec_unread_time(rooms@, notes@, n as int, notes@.len())
                &&& forall|q: int|
                    0 <= q < r && q != n && #[trigger] spec_awaits(rooms@, notes@, focused, q)
                        ==> spec_sooner(rooms@, notes@, n as int, q)
            },
        decreases rooms@.len() - r,
    {
        let room = rooms[r];
        let here = match focused {
            Some((account, of)) => of == room.room && account.same(room.account),
            None => false,
        };
        if firsts[r] && !room.muted && !room.silenced && !room.invited && !here {
            let held = held_of(rooms, notes, found.as_slice(), r);
            let calls = room.missing_mentions > 0 || held.mention;
            let sooner = next.is_none() || if calls == next_calls {
                held.time > next_time
            } else {
                calls
            };
            proof {
                assert(calls == spec_calls(rooms@, notes@, r as int));
                assert(spec_awaits(rooms@, notes@, focused, r as int) <==> room.unread > 0
                    || room.missing > 0 || calls || held.some);
            }
            if (room.unread > 0 || room.missing > 0 || calls || held.some) && sooner {
                next = Some(r);
                next_calls = calls;
                next_time = held.time;
            }
        }
        r += 1;
    }
    proof {
        if let Some(n) = next {
            lemma_next_in_words(rooms@, notes@, focused, n as int);
        }
        assert forall|q: int|
            #![trigger rooms@[q]]
            0 <= q < rooms@.len() && spec_place_of(rooms@, rooms@[q].account, rooms@[q].room, q)
                && !rooms@[q].muted && !rooms@[q].silenced && !rooms@[q].invited && focused != Some(
                (rooms@[q].account, rooms@[q].room),
            ) && spec_counts(rooms@[q]) implies next is Some && spec_goes_first(
            rooms@,
            notes@,
            next->0 as int,
            q,
        ) by {
            assert(spec_awaits(rooms@, notes@, focused, q));
            lemma_sooner_in_words(rooms@, notes@, focused, next->0 as int, q);
        }
    }
    next
}

/// What the inbox shows after a turn: a tab or a filter by name, a step through
/// either, or "Show read".
///
/// - IB-23: the tabs go round, `Messages`, `Invites`, `Requests`, `Removals`, one step
///   on or back. A tab, by name or by a step, changes the tab alone.
/// - IB-11: the filters go round, `All`, `Mentions`, `Direct`, `Threads`. A
///   filter by name shows the Messages tab with it, and `Invites` by name
///   the Invites tab. A step through the filters and "Show read" change the
///   Messages tab, and nothing where another tab is shown.
pub fn turned(view: View, turn: Turn) -> (next: View)
    ensures
        next == spec_turned(view, turn),
        // IB-23. A tab by name, and the steps, one by one.
        turn matches Turn::Tab(tab) ==> next.tab == tab,
        turn is NextTab && view.tab is Messages ==> next.tab is Invites,
        turn is NextTab && view.tab is Invites ==> next.tab is Requests,
        turn is NextTab && view.tab is Requests ==> next.tab is Removals,
        turn is NextTab && view.tab is Removals ==> next.tab is Messages,
        turn is PrevTab && view.tab is Messages ==> next.tab is Removals,
        turn is PrevTab && view.tab is Removals ==> next.tab is Requests,
        turn is PrevTab && view.tab is Requests ==> next.tab is Invites,
        turn is PrevTab && view.tab is Invites ==> next.tab is Messages,
        // IB-11. A filter by name.
        turn matches Turn::Filter(filter) ==> if filter is Invites {
            next.tab is Invites && next.filter == view.filter
        } else {
            next.tab is Messages && next.filter == filter
        },
        // IB-11. The steps through the filters, one by one.
        view.tab is Messages && turn is NextFilter ==> match view.filter {
            Filter::All => next.filter is Mentions,
            Filter::Mentions => next.filter is Direct,
            Filter::Direct => next.filter is Threads,
            Filter::Threads => next.filter is All,
            Filter::Invites => next.filter is All,
        },
        view.tab is Messages && turn is PrevFilter ==> match view.filter {
            Filter::All => next.filter is Threads,
            Filter::Threads => next.filter is Direct,
            Filter::Direct => next.filter is Mentions,
            Filter::Mentions => next.filter is All,
            Filter::Invites => next.filter is All,
        },
        // IB-11. On another tab they do nothing, and "Show read" nothing on
        // those that list nothing read.
        !(view.tab is Messages) && (turn is NextFilter || turn is PrevFilter) ==> next == view,
        (view.tab is Invites || view.tab is Requests) && turn is ShowRead ==> next == view,
        // What each turn leaves alone.
        next.tab != view.tab ==> turn is Tab || turn is NextTab || turn is PrevTab
            || turn is Filter,
        next.filter != view.filter ==> next.tab is Messages && (turn is Filter || turn is NextFilter
            || turn is PrevFilter),
        next.show_read != view.show_read <==> turn is ShowRead && (view.tab is Messages
            || view.tab is Removals),
        // IB-11. No turn makes the Messages tab stand at `Invites`.
        !(view.filter is Invites) ==> !(next.filter is Invites),
{
    proof {
        lemma_stepped_in_words(view);
    }
    let (tab, filter, show_read) = (view.tab, view.filter, view.show_read);
    let shown = matches!(tab, Tab::Messages);
    let reads = matches!(tab, Tab::Messages | Tab::Removals);
    match turn {
        Turn::Tab(tab) => View { tab, filter, show_read },
        Turn::NextTab => View {
            tab: match tab {
                Tab::Messages => Tab::Invites,
                Tab::Invites => Tab::Requests,
                Tab::Requests => Tab::Removals,
                Tab::Removals => Tab::Messages,
            },
            filter,
            show_read,
        },
        Turn::PrevTab => View {
            tab: match tab {
                Tab::Messages => Tab::Removals,
                Tab::Invites => Tab::Messages,
                Tab::Requests => Tab::Invites,
                Tab::Removals => Tab::Requests,
            },
            filter,
            show_read,
        },
        Turn::Filter(Filter::Invites) => View { tab: Tab::Invites, filter, show_read },
        Turn::Filter(filter) => View { tab: Tab::Messages, filter, show_read },
        Turn::NextFilter if shown => View {
            tab,
            filter: match filter {
                Filter::All => Filter::Mentions,
                Filter::Mentions => Filter::Direct,
                Filter::Direct => Filter::Threads,
                Filter::Threads | Filter::Invites => Filter::All,
            },
            show_read,
        },
        Turn::PrevFilter if shown => View {
            tab,
            filter: match filter {
                Filter::All => Filter::Threads,
                Filter::Mentions | Filter::Invites => Filter::All,
                Filter::Direct => Filter::Mentions,
                Filter::Threads => Filter::Direct,
            },
            show_read,
        },
        Turn::ShowRead if reads => View { tab, filter, show_read: !show_read },
        Turn::NextFilter | Turn::PrevFilter | Turn::ShowRead => view,
    }
}

/// What [`inbox_groups`] is to be asked for a view: the filter, and whether the
/// read messages are listed too. `None` where it is not to be asked, since the
/// tab lists no groups.
///
/// IB-25: the Invites tab lists the invitations, the Messages tab what its
/// own filter and "Show read" say, the Requests tab no group, and the Removals
/// tab all of its entries, the seen ones too at "Show read".
pub fn listed_by(view: View) -> (by: Option<(Filter, bool)>)
    ensures
        by == spec_listed_by(view),
        by is None <==> view.tab is Requests,
        view.tab is Invites ==> by == Some((Filter::Invites, false)),
        view.tab is Messages ==> by == Some((view.filter, view.show_read)),
        view.tab is Removals ==> by == Some((Filter::All, view.show_read)),
{
    match view.tab {
        Tab::Messages => Some((view.filter, view.show_read)),
        Tab::Invites => Some((Filter::Invites, false)),
        Tab::Requests => None,
        Tab::Removals => Some((Filter::All, view.show_read)),
    }
}

/// The first place of a row.
fn place_of_row(rows: &[Row], row: Row) -> (place: Option<usize>)
    ensures
        place is Some <==> rows@.contains(row),
        place matches Some(p) ==> p < rows@.len() && rows@[p as int] == row && forall|q: int|
            0 <= q < p ==> #[trigger] rows@[q] != row,
{
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows@.len(),
            forall|q: int| 0 <= q < at ==> #[trigger] rows@[q] != row,
        decreases rows@.len() - at,
    {
        if same_row(rows[at], row) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether two rows are one.
fn same_row(a: Row, b: Row) -> (same: bool)
    ensures
        same == (a == b),
{
    match (a, b) {
        (Row::Note { event }, Row::Note { event: other }) => event == other,
        (Row::Room { account, room }, Row::Room { account: other, room: of })
        | (Row::More { account, room }, Row::More { account: other, room: of })
        | (Row::Older { account, room }, Row::Older { account: other, room: of }) => room == of
            && account.same(other),
        (Row::Request { room, user }, Row::Request { room: of, user: who }) => user == who && room
            == of,
        (Row::Bans, Row::Bans) | (Row::Unchecked, Row::Unchecked) => true,
        _ => false,
    }
}

/// Where the selection stands once the rows `before`, with the selection at
/// `at`, have become `after`.
///
/// IB-12: at its own row where that is still there; else at the first row
/// after it that is; else at the last one before it that is; else at the
/// first row, as for a selection that was at no row. Nowhere exactly where
/// `after` holds none.
pub fn reselect(before: &[Row], at: usize, after: &[Row]) -> (to: Option<usize>)
    ensures
        spec_reselected(before@, at as int, after@, to),
        // IB-12. One clause for each of the cases.
        to is None <==> after@.len() == 0,
        to matches Some(p) ==> p < after@.len(),
        at < before@.len() && after@.contains(before@[at as int]) ==> to is Some
            && after@[to->0 as int] == before@[at as int],
        forall|j: int|
            at < j < before@.len() && after@.contains(#[trigger] before@[j]) && spec_gone(
                before@,
                after@,
                at as int,
                j,
            ) ==> to is Some && after@[to->0 as int] == before@[j],
        forall|j: int|
            0 <= j < at < before@.len() && after@.contains(#[trigger] before@[j]) && spec_gone(
                before@,
                after@,
                j + 1,
                before@.len() as int,
            ) ==> to is Some && after@[to->0 as int] == before@[j],
        at >= before@.len() && after@.len() > 0 ==> to == Some(0usize),
        spec_gone(before@, after@, 0, before@.len() as int) && after@.len() > 0 ==> to == Some(
            0usize,
        ),
{
    if at < before.len() {
        let mut from: usize = at;
        while from < before.len()
            invariant
                at <= from <= before@.len(),
                spec_kept_from(before@, after@, at as int) == spec_kept_from(
                    before@,
                    after@,
                    from as int,
                ),
            decreases before@.len() - from,
        {
            if let Some(place) = place_of_row(after, before[from]) {
                proof {
                    lemma_reselected_in_words(before@, at as int, after@, Some(place));
                }
                return Some(place);
            }
            from += 1;
        }
        let mut upto: usize = at;
        while upto > 0
            invariant
                upto <= at < before@.len(),
                spec_kept_before(before@, after@, at as int) == spec_kept_before(
                    before@,
                    after@,
                    upto as int,
                ),
                spec_kept_from(before@, after@, at as int) is None,
            decreases upto,
        {
            upto -= 1;
            if let Some(place) = place_of_row(after, before[upto]) {
                proof {
                    lemma_reselected_in_words(before@, at as int, after@, Some(place));
                }
                return Some(place);
            }
        }
    }
    let to = if after.is_empty() {
        None
    } else {
        Some(0)
    };
    proof {
        lemma_reselected_in_words(before@, at as int, after@, to);
    }
    to
}

/// One message more, kept or not.
proof fn lemma_filter_step(notes: Seq<Note>, keeps: spec_fn(Note) -> bool, at: int)
    requires
        0 <= at < notes.len(),
    ensures
        notes.take(at + 1).filter(keeps) == if keeps(notes[at]) {
            notes.take(at).filter(keeps).push(notes[at])
        } else {
            notes.take(at).filter(keeps)
        },
{
    reveal(Seq::filter);
    assert(notes.take(at + 1).drop_last() =~= notes.take(at));
}

/// What is left of a list (IB-14).
proof fn lemma_kept(notes: Seq<Note>, keeps: spec_fn(Note) -> bool)
    ensures
        notes.filter(keeps).len() <= notes.len(),
        forall|i: int|
            0 <= i < notes.filter(keeps).len() ==> keeps(#[trigger] notes.filter(keeps)[i]),
        forall|i: int|
            0 <= i < notes.len() && keeps(#[trigger] notes[i]) ==> notes.filter(keeps).contains(
                notes[i],
            ),
        (forall|i: int| 0 <= i < notes.len() ==> keeps(#[trigger] notes[i])) ==> notes.filter(keeps)
            == notes,
    decreases notes.len(),
{
    if notes.len() > 0 && (forall|i: int| 0 <= i < notes.len() ==> keeps(#[trigger] notes[i])) {
        let n = notes.len() - 1;
        lemma_filter_step(notes, keeps, n);
        assert(notes.take(n + 1) =~= notes);
        lemma_kept(notes.take(n), keeps);
    }
}

/// IB-2, over time: from a list by time that holds no event twice and no more
/// than 500 messages, an arrival makes another such list. A second arrival of
/// the event with the same time and the same `done` changes nothing, whichever
/// account it comes from, unless it is the first that is a mention; then the
/// list is as though the one before had never come. In a list that was not full
/// the second may come with another `done`, for a mention from another account.
pub proof fn lemma_ib2_an_event_is_held_once(notes: Seq<Note>, new: Note, again: Note)
    requires
        notes.len() <= 500,
        spec_by_time(notes),
        forall|i: int, j: int|
            0 <= i < j < notes.len() ==> (#[trigger] notes[i]).event != (#[trigger] notes[j]).event,
        again.event == new.event,
        again.at == new.at,
    ensures
        spec_added(notes, new).len() <= 500,
        spec_by_time(spec_added(notes, new)),
        forall|i: int, j: int|
            0 <= i < j < spec_added(notes, new).len() ==> (#[trigger] spec_added(
                notes,
                new,
            )[i]).event != (#[trigger] spec_added(notes, new)[j]).event,
        (new.mention || !again.mention) && (notes.len() < 500 || again.done == new.done)
            ==> spec_added(spec_added(notes, new), again) == spec_added(notes, new),
        again.mention && !new.mention && (again.done == new.done || again.account != new.account
            && notes.len() < 500) ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            again,
        ),
{
    lemma_added_by_time(notes, new);
    lemma_added_once(notes, new);
    lemma_held_from(notes, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(p) => lemma_arrives_again_held(notes, new, again, p),
        None => if notes.len() < 500 {
            lemma_arrives_again_new(notes, new, again);
        } else {
            lemma_arrives_again(notes, new, again);
        },
    }
}

/// IB-2, the order of arrival has no say: of two new messages of different
/// times, whichever comes first, the list is the same, also where it is full.
/// So a message that is found after a start stands where it would have stood
/// had it come when it was sent, and what a full list loses is the same.
pub proof fn lemma_ib2_the_order_of_arrival_has_no_say(notes: Seq<Note>, one: Note, other: Note)
    requires
        notes.len() <= 500,
        forall|i: int, j: int|
            0 <= i < j < notes.len() ==> (#[trigger] notes[i]).at >= (#[trigger] notes[j]).at,
        forall|i: int|
            0 <= i < notes.len() ==> (#[trigger] notes[i]).event != one.event && notes[i].event
                != other.event,
        one.event != other.event,
        one.at != other.at,
    ensures
        spec_added(spec_added(notes, one), other) == spec_added(spec_added(notes, other), one),
{
    lemma_arrives_first(notes, one, other);
    lemma_arrives_first(notes, other, one);
    lemma_placed_twice(notes, one, other);
}

/// IB-2, a mention that takes over a message of its own time, where no other
/// message has that time, stands where that one stood.
pub proof fn lemma_ib2_a_mention_takes_the_place(notes: Seq<Note>, new: Note, p: int)
    requires
        0 <= p < notes.len(),
        forall|i: int, j: int|
            0 <= i < j < notes.len() ==> (#[trigger] notes[i]).at > (#[trigger] notes[j]).at,
        forall|i: int| 0 <= i < notes.len() && i != p ==> (#[trigger] notes[i]).event != new.event,
        notes[p].event == new.event,
        notes[p].at == new.at,
        new.mention,
        !notes[p].mention,
    ensures
        notes[p].account != new.account ==> spec_added(notes, new) == notes.update(p, new),
        notes[p].account == new.account ==> spec_added(notes, new) == notes.update(
            p,
            Note { done: notes[p].done, ..new },
        ),
{
    let rest = notes.remove(p);
    lemma_added_held(notes, new, p);
    lemma_slot_is(rest, new.at, p);
    let done = Note { done: notes[p].done, ..new };
    assert(rest.insert(p, new) =~= notes.update(p, new));
    assert(rest.insert(p, done) =~= notes.update(p, done));
}

/// IB-2, a list that stands by time still does once messages of it are done
/// (IB-3) or some have left (IB-14).
pub proof fn lemma_ib2_the_order_is_kept(notes: Seq<Note>, which: spec_fn(Note) -> bool)
    requires
        spec_by_time(notes),
    ensures
        spec_by_time(notes.map_values(|note: Note| spec_marked(note, which(note)))),
        spec_by_time(notes.filter(which)),
{
    lemma_filter_by_time(notes, which);
}

/// What the first place that holds an event says of the places before it.
proof fn lemma_held_from(notes: Seq<Note>, event: u64, from: int)
    requires
        0 <= from <= notes.len(),
    ensures
        match spec_held_from(notes, event, from) {
            Some(at) => {
                &&& from <= at < notes.len()
                &&& notes[at].event == event
                &&& forall|i: int| from <= i < at ==> (#[trigger] notes[i]).event != event
            },
            None => forall|i: int| from <= i < notes.len() ==> (#[trigger] notes[i]).event != event,
        },
    decreases notes.len() - from,
{
    if from < notes.len() && notes[from].event != event {
        lemma_held_from(notes, event, from + 1);
    }
}

/// IB-4, as a relation: whether a message is unread depends on it and on the
/// rooms, and on no other message held.
pub proof fn lemma_ib4_no_other_message_has_a_say(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    i: int,
    other: Seq<Note>,
    j: int,
)
    requires
        0 <= i < notes.len(),
        0 <= j < other.len(),
        notes[i] == other[j],
    ensures
        spec_unread(rooms, notes, i) == spec_unread(rooms, other, j),
{
}

/// IB-5. No wanted message is passed over: one that a group does not list has
/// five before it that it lists, in a room of which the user did not ask for
/// the whole, and is counted among the further ones.
pub proof fn lemma_ib5_only_older_ones_are_left_out(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: usize,
)
    requires
        notes.len() <= usize::MAX,
        spec_wanted(rooms, notes, filter, show_read, r, i as int),
        !spec_notes(rooms, notes, filter, show_read, r).contains(i),
    ensures
        !rooms[r].whole,
        spec_more(rooms, notes, filter, show_read, r) > 0,
        spec_notes(rooms, notes, filter, show_read, r).len() == 5,
        forall|k: int|
            0 <= k < 5 ==> (#[trigger] spec_notes(rooms, notes, filter, show_read, r)[k]) < i,
{
    lemma_none_is_passed_over(rooms, notes, filter, show_read, r, i as int);
}

/// One place more, kept or not.
proof fn lemma_places_filter(n: nat, keeps: spec_fn(int) -> bool)
    ensures
        Seq::new(n + 1, |i: int| i).filter(keeps).len() == Seq::new(n, |i: int| i).filter(
            keeps,
        ).len() + if keeps(n as int) {
            1nat
        } else {
            0nat
        },
{
    reveal(Seq::filter);
    let more = Seq::new(n + 1, |i: int| i);
    assert(more.drop_last() =~= Seq::new(n, |i: int| i));
}

/// As many messages are wanted up to a place as there are such places (IB-5).
proof fn lemma_wanted_count(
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
        spec_wanted_upto(rooms, notes, filter, show_read, r, n).len() == Seq::new(
            n,
            |i: int| i,
        ).filter(|i: int| spec_wanted(rooms, notes, filter, show_read, r, i)).len(),
    decreases n,
{
    let keeps = |i: int| spec_wanted(rooms, notes, filter, show_read, r, i);
    if n == 0 {
        reveal(Seq::filter);
        assert(Seq::new(0, |i: int| i).filter(keeps).len() == 0);
    } else {
        lemma_wanted_count(rooms, notes, filter, show_read, r, (n - 1) as nat);
        lemma_places_filter((n - 1) as nat, keeps);
    }
}

/// As many mentions count up to a place as there are such places (IB-21).
proof fn lemma_mentions_count(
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
        spec_mentions(rooms, notes, filter, r, n) == Seq::new(n, |i: int| i).filter(
            |i: int|
                spec_wanted(rooms, notes, filter, show_read, r, i) && spec_unread(rooms, notes, i)
                    && notes[i].mention,
        ).len(),
    decreases n,
{
    let keeps = |i: int|
        spec_wanted(rooms, notes, filter, show_read, r, i) && spec_unread(rooms, notes, i)
            && notes[i].mention;
    if n == 0 {
        reveal(Seq::filter);
        assert(Seq::new(0, |i: int| i).filter(keeps).len() == 0);
    } else {
        lemma_mentions_count(rooms, notes, filter, show_read, r, (n - 1) as nat);
        lemma_places_filter((n - 1) as nat, keeps);
        if spec_of_room(rooms, notes, r, n - 1) {
            lemma_unread_at(rooms, notes, n - 1, r);
        }
    }
}

/// IB-5. The messages listed and the further ones are as many as the places
/// whose message is wanted.
pub proof fn lemma_ib5_the_rest_is_counted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
)
    ensures
        spec_notes(rooms, notes, filter, show_read, r).len() + spec_more(
            rooms,
            notes,
            filter,
            show_read,
            r,
        ) == Seq::new(notes.len(), |i: int| i).filter(
            |i: int| spec_wanted(rooms, notes, filter, show_read, r, i),
        ).len(),
{
    lemma_wanted_count(rooms, notes, filter, show_read, r, notes.len());
}

/// The same rooms are unread by the messages held, and have a mention (IB-6).
proof fn lemma_same_marks(one: Seq<InboxRoom>, other: Seq<InboxRoom>, notes: Seq<Note>, r: int)
    requires
        spec_same_homes(one, other),
        0 <= r < one.len(),
        one[r].further == other[r].further,
        one[r].further ==> (one[r].missing > 0 <==> other[r].missing > 0),
    ensures
        spec_room_unread(one, notes, r) == spec_room_unread(other, notes, r),
        one[r].missing_mentions == other[r].missing_mentions ==> spec_room_mention(one, notes, r)
            == spec_room_mention(other, notes, r),
{
    assert(one[r].account == other[r].account);
    assert forall|i: int| #[trigger]
        spec_of_room(one, notes, r, i) == spec_of_room(other, notes, r, i) && spec_unread(
            one,
            notes,
            i,
        ) == spec_unread(other, notes, i) by {
        lemma_same_unread(one, other, notes, i);
    }
    assert forall|i: int| #[trigger]
        spec_of_room(other, notes, r, i) == spec_of_room(one, notes, r, i) by {}
}

/// IB-5. To ask for the whole of a room lists its further messages and
/// changes nothing else of its group: not whether it has one, its marks, nor
/// what its heading opens. The five listed before are the first of them.
pub proof fn lemma_ib5_the_whole_changes_the_listing_alone(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
)
    requires
        0 <= r < rooms.len(),
        !rooms[r].whole,
    ensures
        ({
            let whole = rooms.update(r, InboxRoom { whole: true, ..rooms[r] });
            let five = spec_notes(rooms, notes, filter, show_read, r);
            let all = spec_notes(whole, notes, filter, show_read, r);
            &&& spec_more(whole, notes, filter, show_read, r) == 0
            &&& all.len() == five.len() + spec_more(rooms, notes, filter, show_read, r)
            &&& all.take(five.len() as int) == five
            &&& spec_grouped(whole, notes, filter, show_read, r) == spec_grouped(
                rooms,
                notes,
                filter,
                show_read,
                r,
            )
            &&& spec_room_unread(whole, notes, r) == spec_room_unread(rooms, notes, r)
            &&& spec_room_mention(whole, notes, r) == spec_room_mention(rooms, notes, r)
            &&& spec_mentions(whole, notes, filter, r, notes.len()) == spec_mentions(
                rooms,
                notes,
                filter,
                r,
                notes.len(),
            )
            &&& spec_opens(whole, notes, filter, show_read, r) == spec_opens(
                rooms,
                notes,
                filter,
                show_read,
                r,
            )
        }),
{
    let whole = rooms.update(r, InboxRoom { whole: true, ..rooms[r] });
    let all = spec_all_wanted(rooms, notes, filter, show_read, r);
    assert(spec_same_homes(rooms, whole));
    lemma_same_wanted(rooms, whole, notes, filter, show_read, r, notes.len());
    lemma_same_first(rooms, whole, notes, all, 0);
    lemma_same_place(rooms, whole, rooms[r].account, rooms[r].room, r);
    lemma_same_marks(rooms, whole, notes, r);
    assert(all.take(all.len() as int) =~= all);
}

/// IB-8. The latest of a time and those of the messages listed is no earlier
/// than any of them, and one of them.
pub proof fn lemma_ib8_the_latest_time(notes: Seq<Note>, list: Seq<usize>, at: u64)
    ensures
        spec_latest(notes, list, at) >= at,
        forall|k: int|
            0 <= k < list.len() ==> spec_latest(notes, list, at)
                >= notes[#[trigger] list[k] as int].at,
        spec_latest(notes, list, at) == at || exists|k: int|
            0 <= k < list.len() && spec_latest(notes, list, at)
                == notes[#[trigger] list[k] as int].at,
    decreases list.len(),
{
    if list.len() > 0 {
        let front = list.drop_last();
        lemma_ib8_the_latest_time(notes, front, at);
        assert forall|k: int| 0 <= k < list.len() implies spec_latest(notes, list, at)
            >= notes[#[trigger] list[k] as int].at by {
            if k < front.len() {
                assert(front[k] == list[k]);
            }
        }
    }
}

/// IB-8. A group with messages stands by the time of one of them that none of
/// them is later than, whatever its room's own time; one without stands by its
/// room's.
pub proof fn lemma_ib8_the_time_of_a_group(notes: Seq<Note>, list: Seq<usize>, at: u64)
    ensures
        ({
            let time = spec_group_time(notes, list, at);
            &&& list.len() == 0 ==> time == at
            &&& list.len() > 0 ==> exists|k: int|
                0 <= k < list.len() && time == notes[#[trigger] list[k] as int].at
            &&& forall|k: int| 0 <= k < list.len() ==> time >= notes[#[trigger] list[k] as int].at
        }),
{
    lemma_ib8_the_latest_time(notes, list, 0);
}

/// IB-21. The mentions of a room, at the place that counts for it, are as many
/// as the places whose message is wanted, unread and a mention.
pub proof fn lemma_ib21_the_mentions_are_counted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
)
    requires
        spec_place_of(rooms, rooms[r].account, rooms[r].room, r),
    ensures
        spec_mentions(rooms, notes, filter, r, notes.len()) == Seq::new(
            notes.len(),
            |i: int| i,
        ).filter(
            |i: int|
                spec_wanted(rooms, notes, filter, show_read, r, i) && spec_unread(rooms, notes, i)
                    && notes[i].mention,
        ).len(),
{
    lemma_mentions_count(rooms, notes, filter, show_read, r, notes.len());
}

/// What the next room is, in literal terms: something that is counted or held
/// is unread in it (IB-10).
proof fn lemma_next_in_words(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    n: int,
)
    requires
        spec_awaits(rooms, notes, focused, n),
    ensures
        spec_counts(rooms[n]) || exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[n].account
                && notes[i].room == rooms[n].room && !notes[i].done && !notes[i].stands && (
            notes[i].loud || !rooms[n].mentions_only),
{
    if !spec_counts(rooms[n]) {
        let i = choose|i: int| #[trigger]
            spec_of_room(rooms, notes, n, i) && spec_unread(rooms, notes, i) && !notes[i].stands;
        lemma_unread_at(rooms, notes, i, n);
        assert(notes[i].account == rooms[n].account);
    }
}

/// What the next room `n` has before another that its account counts something
/// in, in literal terms (IB-10).
spec fn spec_goes_first(rooms: Seq<InboxRoom>, notes: Seq<Note>, n: int, q: int) -> bool {
    &&& rooms[q].missing_mentions > 0 && rooms[n].missing_mentions == 0 ==> exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[n].account && notes[i].room
            == rooms[n].room && notes[i].mention && !notes[i].done && !notes[i].stands
    &&& rooms[n].missing_mentions > 0 || rooms[n].at >= rooms[q].at || exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[n].account && notes[i].room
            == rooms[n].room && !notes[i].done && !notes[i].stands && (notes[i].mention
            || notes[i].at >= rooms[q].at)
}

/// A room that is opened before another has what [`spec_goes_first`] says.
proof fn lemma_sooner_in_words(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    n: int,
    q: int,
)
    requires
        spec_awaits(rooms, notes, focused, n),
        q == n || spec_sooner(rooms, notes, n, q),
    ensures
        spec_goes_first(rooms, notes, n, q),
{
    if q != n {
        lemma_unread_time(rooms, notes, n, notes.len());
        lemma_unread_time(rooms, notes, q, notes.len());
        let time = spec_unread_time(rooms, notes, n, notes.len());
        if spec_calls(rooms, notes, n) && rooms[n].missing_mentions == 0 {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, n, i) && spec_unread(rooms, notes, i) && notes[i].mention
                    && !notes[i].stands;
            assert(notes[i].account == rooms[n].account);
        }
        if time >= rooms[q].at && time != rooms[n].at {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, n, i) && spec_unread(rooms, notes, i) && !notes[i].stands
                    && time == notes[i].at;
            assert(notes[i].account == rooms[n].account);
        }
    }
}

/// IB-10, beside the inbox. A group under `All` without the read messages, not
/// the focused room and not muted itself, is passed over only for another where
/// a message waits in it that is no entry that stands, or its account counts
/// something in its room; and one with a mention only for another where one waits.
/// One that is there for such entries alone, or because it was not looked through,
/// is never next.
pub proof fn lemma_ib10_what_is_listed_is_not_passed_over(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    groups: Seq<Group>,
    next: Option<usize>,
    k: int,
)
    requires
        spec_inbox(rooms, notes, Filter::All, false, groups),
        spec_next_unread(rooms, notes, focused, next),
        0 <= k < groups.len(),
        focused != Some((rooms[groups[k].room as int].account, rooms[groups[k].room as int].room)),
        forall|i: int| 0 <= i < notes.len() && (#[trigger] notes[i]).stands ==> !notes[i].mention,
    ensures
        ({
            let room = rooms[groups[k].room as int];
            let some = exists|i: int|
                0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account
                    && notes[i].room == room.room && !notes[i].done && !notes[i].stands && (
                notes[i].loud || !room.mentions_only);
            &&& !room.silenced && !room.invited && (some || spec_counts(room)) ==> next is Some
            &&& !room.silenced && groups[k].mention ==> next is Some && spec_calls(
                rooms,
                notes,
                next->0 as int,
            )
            &&& room.silenced ==> next != Some(groups[k].room)
            &&& !some && !spec_counts(room) ==> next != Some(groups[k].room)
        }),
{
    let r = groups[k].room as int;
    let room = rooms[r];
    if !room.silenced && !room.invited {
        if exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account && notes[i].room
                == room.room && !notes[i].done && !notes[i].stands && (notes[i].loud
                || !room.mentions_only) {
            let i = choose|i: int|
                0 <= i < notes.len() && (#[trigger] notes[i]).account == room.account
                    && notes[i].room == room.room && !notes[i].done && !notes[i].stands && (
                notes[i].loud || !room.mentions_only);
            lemma_unread_at(rooms, notes, i, r);
            assert(spec_of_room(rooms, notes, r, i));
            assert(spec_awaits(rooms, notes, focused, r));
        }
        if spec_counts(room) || groups[k].mention {
            assert(spec_awaits(rooms, notes, focused, r));
        }
    }
    if spec_awaits(rooms, notes, focused, r) {
        lemma_next_in_words(rooms, notes, focused, r);
    }
}

/// The time a room is taken by, up to a place (IB-10).
proof fn lemma_unread_time(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int, n: nat)
    requires
        n <= notes.len(),
    ensures
        ({
            let time = spec_unread_time(rooms, notes, r, n);
            &&& time >= rooms[r].at
            &&& forall|i: int|
                i < n && #[trigger] spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
                    && !notes[i].stands ==> time >= notes[i].at
            &&& time == rooms[r].at || exists|i: int|
                i < n && #[trigger] spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
                    && !notes[i].stands && time == notes[i].at
        }),
    decreases n,
{
    if n > 0 {
        lemma_unread_time(rooms, notes, r, (n - 1) as nat);
    }
}

/// IB-10. The time a room is taken by is the latest there is: no earlier than
/// its own or than that of an unread message of it, and one of these.
pub proof fn lemma_ib10_the_latest_time(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int)
    ensures
        ({
            let time = spec_unread_time(rooms, notes, r, notes.len());
            &&& time >= rooms[r].at
            &&& forall|i: int| #[trigger]
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && !notes[i].stands
                    ==> time >= notes[i].at
            &&& time == rooms[r].at || exists|i: int| #[trigger]
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && !notes[i].stands
                    && time == notes[i].at
        }),
{
    lemma_unread_time(rooms, notes, r, notes.len());
}

/// IB-10 and IB-37, as a relation: what is next is the same for two lists that
/// hold the same messages, whatever entries that stand are in either. So the
/// shell may ask with the messages alone or with the entries among them.
pub proof fn lemma_ib37_no_entry_has_a_say_in_what_is_next(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    other: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    next: Option<usize>,
)
    requires
        spec_same_messages(notes, other),
        spec_next_unread(rooms, notes, focused, next),
    ensures
        spec_next_unread(rooms, other, focused, next),
{
    assert forall|r: int| #[trigger]
        spec_awaits(rooms, other, focused, r) == spec_awaits(rooms, notes, focused, r) by {
        lemma_same_messages(rooms, notes, other, r);
    }
    if let Some(r) = next {
        lemma_same_messages(rooms, notes, other, r as int);
        assert forall|q: int| #[trigger]
            spec_awaits(rooms, other, focused, q) && q != r implies spec_sooner(
            rooms,
            other,
            r as int,
            q,
        ) by {
            assert(spec_awaits(rooms, notes, focused, q));
            lemma_same_messages(rooms, notes, other, q);
        }
    }
}

/// IB-37. Whether two lists hold the same messages, but for entries that stand.
pub closed spec fn spec_same_messages(notes: Seq<Note>, other: Seq<Note>) -> bool {
    &&& forall|i: int|
        0 <= i < notes.len() && !(#[trigger] notes[i]).stands ==> other.contains(notes[i])
    &&& forall|i: int|
        0 <= i < other.len() && !(#[trigger] other[i]).stands ==> notes.contains(other[i])
}

/// What waits in a room is the same in two lists of the same messages.
proof fn lemma_same_messages(rooms: Seq<InboxRoom>, notes: Seq<Note>, other: Seq<Note>, r: int)
    requires
        spec_same_messages(notes, other),
    ensures
        forall|focused: Option<(AcctRef, u64)>|
            spec_awaits(rooms, notes, focused, r) == #[trigger] spec_awaits(
                rooms,
                other,
                focused,
                r,
            ),
        spec_calls(rooms, notes, r) == spec_calls(rooms, other, r),
        spec_takes_receipt(rooms, notes, r) == spec_takes_receipt(rooms, other, r),
        spec_unread_time(rooms, notes, r, notes.len()) == spec_unread_time(
            rooms,
            other,
            r,
            other.len(),
        ),
{
    lemma_held_there(rooms, notes, other, r);
    lemma_held_there(rooms, other, notes, r);
    lemma_unread_time(rooms, notes, r, notes.len());
    lemma_unread_time(rooms, other, r, other.len());
}

/// A message that waits in a room does so in every list that holds it.
proof fn lemma_held_there(rooms: Seq<InboxRoom>, notes: Seq<Note>, other: Seq<Note>, r: int)
    requires
        forall|i: int|
            0 <= i < notes.len() && !(#[trigger] notes[i]).stands ==> other.contains(notes[i]),
    ensures
        forall|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && !notes[i].stands
                ==> exists|j: int| #[trigger]
                spec_of_room(rooms, other, r, j) && spec_unread(rooms, other, j) && other[j]
                    == notes[i],
{
    assert forall|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
            && !notes[i].stands implies exists|j: int| #[trigger]
        spec_of_room(rooms, other, r, j) && spec_unread(rooms, other, j) && other[j]
            == notes[i] by {
        let j = choose|j: int| 0 <= j < other.len() && other[j] == notes[i];
        assert(spec_of_room(rooms, other, r, j));
    }
}

/// IB-38, as a relation: whether a receipt is sent is the same for two lists that
/// hold the same messages, whatever entries that stand are in either.
pub proof fn lemma_ib38_no_entry_has_a_say(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    other: Seq<Note>,
    r: int,
)
    requires
        spec_same_messages(notes, other),
    ensures
        spec_takes_receipt(rooms, notes, r) == spec_takes_receipt(rooms, other, r),
{
    lemma_same_messages(rooms, notes, other, r);
}

/// IB-13. One answer: two inboxes of the same rooms and messages under the
/// same filter have the same groups in the same order.
pub proof fn lemma_ib13_the_answer_is_the_only_one(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    one: Seq<Group>,
    other: Seq<Group>,
)
    requires
        spec_inbox(rooms, notes, filter, show_read, one),
        spec_inbox(rooms, notes, filter, show_read, other),
    ensures
        one.len() == other.len(),
        forall|k: int|
            0 <= k < one.len() ==> {
                &&& (#[trigger] one[k]).room == other[k].room
                &&& one[k].unread == other[k].unread
                &&& one[k].mention == other[k].mention
                &&& one[k].mentions == other[k].mentions
                &&& one[k].notes@ == other[k].notes@
                &&& one[k].more == other[k].more
                &&& one[k].further == other[k].further
                &&& one[k].opens == other[k].opens
            },
{
    if one.len() > other.len() {
        lemma_same_at(rooms, notes, filter, show_read, one, other, other.len() as int);
    }
    if other.len() > one.len() {
        lemma_same_at(rooms, notes, filter, show_read, other, one, one.len() as int);
    }
    assert forall|k: int| 0 <= k < one.len() implies {
        &&& (#[trigger] one[k]).room == other[k].room
        &&& one[k].unread == other[k].unread
        &&& one[k].mention == other[k].mention
        &&& one[k].mentions == other[k].mentions
        &&& one[k].notes@ == other[k].notes@
        &&& one[k].more == other[k].more
        &&& one[k].further == other[k].further
        &&& one[k].opens == other[k].opens
    } by {
        lemma_same_at(rooms, notes, filter, show_read, one, other, k);
    }
}

/// What the first groups count for, in literal terms (IB-20).
proof fn lemma_waiting_in_words(groups: Seq<Group>, n: nat)
    requires
        n <= groups.len(),
    ensures
        spec_waiting(groups, n) == 0 <==> forall|k: int|
            0 <= k < n ==> (#[trigger] groups[k]).notes@.len() == 0 && groups[k].more == 0,
        forall|k: int|
            0 <= k < n ==> spec_waiting(groups, n) >= (#[trigger] groups[k]).notes@.len()
                + groups[k].more,
        (forall|k: int| 0 <= k < n ==> (#[trigger] groups[k]).notes@.len() > 0) ==> spec_waiting(
            groups,
            n,
        ) >= n,
        (forall|k: int| 0 <= k < n ==> (#[trigger] groups[k]).notes@.len() + groups[k].more == 1)
            ==> spec_waiting(groups, n) == n,
    decreases n,
{
    if n > 0 {
        lemma_waiting_in_words(groups, (n - 1) as nat);
        assert(groups[n - 1].more >= 0);
    }
}

/// How many of the first groups are invitations that count, in literal terms
/// (IB-24).
proof fn lemma_invites_in_words(rooms: Seq<InboxRoom>, groups: Seq<Group>, n: nat)
    requires
        n <= groups.len(),
    ensures
        spec_invites_waiting(rooms, groups, n) <= n,
        spec_invites_waiting(rooms, groups, n) == 0 <==> forall|k: int|
            0 <= k < n ==> {
                let room = rooms[(#[trigger] groups[k]).room as int];
                groups[k].room >= rooms.len() || !room.invited || room.muted || room.silenced
            },
        spec_invites_waiting(rooms, groups, n) == n <==> forall|k: int|
            0 <= k < n ==> {
                let room = rooms[(#[trigger] groups[k]).room as int];
                groups[k].room < rooms.len() && room.invited && !room.muted && !room.silenced
            },
    decreases n,
{
    if n > 0 {
        lemma_invites_in_words(rooms, groups, (n - 1) as nat);
        assert(groups[n - 1].room >= 0);
    }
}

/// What the first tabs come to, in literal terms (IB-24).
proof fn lemma_sum_in_words(tabs: Seq<Waiting>, n: nat)
    requires
        n <= tabs.len(),
    ensures
        spec_sum(tabs, n) == 0 <==> forall|k: int| 0 <= k < n ==> (#[trigger] tabs[k]).count == 0,
        forall|k: int| 0 <= k < n ==> spec_sum(tabs, n) >= (#[trigger] tabs[k]).count,
    decreases n,
{
    if n > 0 {
        lemma_sum_in_words(tabs, (n - 1) as nat);
        assert(tabs[n - 1].count >= 0);
    }
}

/// Groups that begin alike count alike up to there (IB-20).
proof fn lemma_waiting_prefix(one: Seq<Group>, other: Seq<Group>, n: nat)
    requires
        n <= one.len(),
        n <= other.len(),
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == other[k],
    ensures
        spec_waiting(one, n) == spec_waiting(other, n),
    decreases n,
{
    if n > 0 {
        lemma_waiting_prefix(one, other, (n - 1) as nat);
        assert(one[n - 1] == other[n - 1]);
    }
}

/// IB-20. The tab's number is a sum over the groups: that of two lists, one
/// after the other, is the sum of theirs, so the order of the groups has no
/// say.
pub proof fn lemma_ib20_the_number_is_a_sum(one: Seq<Group>, other: Seq<Group>)
    ensures
        spec_waiting(one + other, (one + other).len()) == spec_waiting(one, one.len())
            + spec_waiting(other, other.len()),
    decreases other.len(),
{
    let both = one + other;
    if other.len() == 0 {
        assert(both =~= one);
    } else {
        let front = other.drop_last();
        lemma_ib20_the_number_is_a_sum(one, front);
        lemma_waiting_prefix(both, one + front, (both.len() - 1) as nat);
        lemma_waiting_prefix(other, front, front.len());
        assert(both[both.len() - 1] == other[other.len() - 1]);
    }
}

/// IB-9 on the Invites tab: whatever is listed there, "Mark all read" covers
/// nothing.
pub proof fn lemma_ib9_no_invitation_is_marked(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    show_read: bool,
    groups: Seq<Group>,
    n: nat,
)
    requires
        spec_inbox(rooms, notes, Filter::Invites, show_read, groups),
    ensures
        spec_to_mark(rooms, groups, n) == Seq::<usize>::empty(),
    decreases n,
{
    if 0 < n <= groups.len() {
        lemma_ib9_no_invitation_is_marked(rooms, notes, show_read, groups, (n - 1) as nat);
        assert(spec_grouped(rooms, notes, Filter::Invites, show_read, groups[n - 1].room as int));
    }
}

/// IB-23. Each tab is one of those gone round, and stands there once. So
/// [`spec_turned`] says where a step from it leads, for a tab that is added too.
pub proof fn lemma_ib23_each_tab_stands_once(tab: Tab)
    ensures
        exists|at: int| 0 <= at < spec_tabs().len() && #[trigger] spec_tabs()[at] == tab,
        forall|i: int, j: int|
            0 <= i < j < spec_tabs().len() ==> #[trigger] spec_tabs()[i]
                != #[trigger] spec_tabs()[j],
{
    assert(spec_tabs()[0] is Messages && spec_tabs()[1] is Invites && spec_tabs()[2] is Requests
        && spec_tabs()[3] is Removals);
}

/// Where each step leads from the tab and from the filter of a view (IB-11,
/// IB-23).
proof fn lemma_stepped_in_words(view: View)
    ensures
        spec_stepped(spec_tabs(), view.tab, false) == match view.tab {
            Tab::Messages => Tab::Invites,
            Tab::Invites => Tab::Requests,
            Tab::Requests => Tab::Removals,
            Tab::Removals => Tab::Messages,
        },
        spec_stepped(spec_tabs(), view.tab, true) == match view.tab {
            Tab::Messages => Tab::Removals,
            Tab::Invites => Tab::Messages,
            Tab::Requests => Tab::Invites,
            Tab::Removals => Tab::Requests,
        },
        spec_stepped(spec_filters(), view.filter, false) == match view.filter {
            Filter::All => Filter::Mentions,
            Filter::Mentions => Filter::Direct,
            Filter::Direct => Filter::Threads,
            Filter::Threads | Filter::Invites => Filter::All,
        },
        spec_stepped(spec_filters(), view.filter, true) == match view.filter {
            Filter::All => Filter::Threads,
            Filter::Mentions | Filter::Invites => Filter::All,
            Filter::Direct => Filter::Mentions,
            Filter::Threads => Filter::Direct,
        },
{
    let tabs = spec_tabs();
    let filters = spec_filters();
    assert(tabs[0] is Messages && tabs[1] is Invites && tabs[2] is Requests && tabs[3] is Removals);
    assert(filters[0] is All && filters[1] is Mentions && filters[2] is Direct
        && filters[3] is Threads);
}

/// IB-11, IB-23. A step back undoes a step on, and a step on a step back,
/// through the tabs and through the filters, on any tab.
pub proof fn lemma_ib23_a_step_back_undoes_one_on(view: View)
    requires
        !(view.filter is Invites),
    ensures
        spec_turned(spec_turned(view, Turn::NextTab), Turn::PrevTab) == view,
        spec_turned(spec_turned(view, Turn::PrevTab), Turn::NextTab) == view,
        spec_turned(spec_turned(view, Turn::NextFilter), Turn::PrevFilter) == view,
        spec_turned(spec_turned(view, Turn::PrevFilter), Turn::NextFilter) == view,
        spec_turned(spec_turned(view, Turn::ShowRead), Turn::ShowRead) == view,
{
    lemma_stepped_in_words(view);
    lemma_stepped_in_words(spec_turned(view, Turn::NextTab));
    lemma_stepped_in_words(spec_turned(view, Turn::PrevTab));
    lemma_stepped_in_words(spec_turned(view, Turn::NextFilter));
    lemma_stepped_in_words(spec_turned(view, Turn::PrevFilter));
}

/// IB-25. A filter asked for by name is what the list is then made with,
/// whichever tab was shown, and `Invites` is too.
pub proof fn lemma_ib25_the_filter_named_is_listed(view: View, filter: Filter)
    ensures
        spec_listed_by(spec_turned(view, Turn::Filter(filter))) == Some(
            (filter, view.show_read && !(filter is Invites)),
        ),
{
}

/// IB-25. The groups listed under a tab are that tab's: invitations and nothing
/// else on the Invites tab, and none on the Messages and the Removals tab. The
/// Requests tab lists no groups.
pub proof fn lemma_ib25_a_tab_lists_its_own(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    view: View,
    groups: Seq<Group>,
    k: int,
)
    requires
        notes.len() <= usize::MAX,
        !(view.filter is Invites),
        spec_listed_by(view) matches Some(by) && spec_inbox(rooms, notes, by.0, by.1, groups),
        0 <= k < groups.len(),
    ensures
        !(view.tab is Requests),
        groups[k].room < rooms.len(),
        rooms[groups[k].room as int].invited <==> view.tab is Invites,
{
    let by = spec_listed_by(view)->0;
    lemma_inbox_in_words(rooms, notes, by.0, by.1, groups);
    assert(spec_grouped(rooms, notes, by.0, by.1, groups[k].room as int));
}

/// Whether the room at place `r` is an invitation that counts, said of the
/// rooms alone (IB-24).
pub closed spec fn spec_invite_counts(rooms: Seq<InboxRoom>, r: int) -> bool {
    &&& spec_place_of(rooms, rooms[r].account, rooms[r].room, r)
    &&& rooms[r].invited && !rooms[r].muted && !rooms[r].silenced
}

/// The places of the first groups that are invitations that count (IB-24).
spec fn spec_counting(rooms: Seq<InboxRoom>, groups: Seq<Group>, n: nat) -> Seq<int>
    decreases n,
{
    if n == 0 || n > groups.len() {
        Seq::empty()
    } else {
        let before = spec_counting(rooms, groups, (n - 1) as nat);
        let at = groups[n - 1].room as int;
        if at < rooms.len() && rooms[at].invited && !rooms[at].muted && !rooms[at].silenced {
            before.push(at)
        } else {
            before
        }
    }
}

/// These places: as many as are counted, each once.
proof fn lemma_counting(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    show_read: bool,
    groups: Seq<Group>,
    n: nat,
)
    requires
        spec_inbox(rooms, notes, Filter::Invites, show_read, groups),
        n <= groups.len(),
    ensures
        spec_counting(rooms, groups, n).len() == spec_invites_waiting(rooms, groups, n),
        spec_counting(rooms, groups, n).no_duplicates(),
        forall|r: int| #[trigger]
            spec_counting(rooms, groups, n).contains(r) <==> spec_invite_counts(rooms, r) && exists|
                k: int,
            |
                0 <= k < n && (#[trigger] groups[k]).room == r,
    decreases n,
{
    if n > 0 {
        let before = spec_counting(rooms, groups, (n - 1) as nat);
        let list = spec_counting(rooms, groups, n);
        let last = groups[n - 1].room as int;
        lemma_counting(rooms, notes, show_read, groups, (n - 1) as nat);
        assert(spec_grouped(rooms, notes, Filter::Invites, show_read, last));
        assert forall|k: int| 0 <= k < n - 1 implies (#[trigger] groups[k]).room != last by {
            assert(spec_before(
                rooms,
                notes,
                Filter::Invites,
                show_read,
                groups[k].room as int,
                groups[n - 1].room as int,
            ));
        }
        assert(!before.contains(last));
        assert forall|r: int| #[trigger]
            list.contains(r) <==> before.contains(r) || r == last && spec_invite_counts(
                rooms,
                last,
            ) by {
            if spec_invite_counts(rooms, last) {
                assert(list == before.push(last));
                assert(list[before.len() as int] == last);
                if before.contains(r) {
                    let i = choose|i: int| 0 <= i < before.len() && before[i] == r;
                    assert(list[i] == r);
                }
            }
        }
    }
}

/// The places before `n` that are kept.
spec fn spec_places_kept(n: nat, keeps: spec_fn(int) -> bool) -> Seq<int> {
    Seq::new(n, |i: int| i).filter(keeps)
}

/// Each of them is there once, and no other.
proof fn lemma_places_kept(n: nat, keeps: spec_fn(int) -> bool)
    ensures
        spec_places_kept(n, keeps).no_duplicates(),
        forall|r: int| #[trigger]
            spec_places_kept(n, keeps).contains(r) <==> 0 <= r < n && keeps(r),
    decreases n,
{
    reveal(Seq::filter);
    let list = spec_places_kept(n, keeps);
    if n > 0 {
        let before = spec_places_kept((n - 1) as nat, keeps);
        lemma_places_kept((n - 1) as nat, keeps);
        assert(Seq::new(n, |i: int| i).drop_last() =~= Seq::new((n - 1) as nat, |i: int| i));
        assert(!before.contains(n - 1));
        assert forall|r: int| #[trigger]
            list.contains(r) <==> before.contains(r) || r == n - 1 && keeps(r) by {
            if keeps(n - 1) {
                assert(list[before.len() as int] == n - 1);
                if before.contains(r) {
                    let i = choose|i: int| 0 <= i < before.len() && before[i] == r;
                    assert(list[i] == r);
                }
            }
        }
    }
}

/// IB-24. The number on the Invites tab, said of the rooms alone: it is that of
/// the (account, room)s with an invitation that is not muted, each once, by
/// whatever messages are held.
pub proof fn lemma_ib24_each_invitation_counts_once(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    show_read: bool,
    groups: Seq<Group>,
)
    requires
        spec_inbox(rooms, notes, Filter::Invites, show_read, groups),
    ensures
        spec_invites_waiting(rooms, groups, groups.len()) == Seq::new(
            rooms.len(),
            |i: int| i,
        ).filter(|r: int| spec_invite_counts(rooms, r)).len(),
{
    let list = spec_counting(rooms, groups, groups.len());
    let keeps = |r: int| spec_invite_counts(rooms, r);
    let kept = spec_places_kept(rooms.len(), keeps);
    lemma_counting(rooms, notes, show_read, groups, groups.len());
    lemma_places_kept(rooms.len(), keeps);
    assert forall|r: int| list.contains(r) <==> #[trigger] kept.contains(r) by {
        if spec_invite_counts(rooms, r) {
            assert(spec_grouped(rooms, notes, Filter::Invites, show_read, r));
        }
    }
    list.unique_seq_to_set();
    kept.unique_seq_to_set();
    assert(list.to_set() =~= kept.to_set());
}

/// IB-24. What waits is on one tab: under `Invites` no group has a message to
/// count, and under every other filter none is an invitation.
pub proof fn lemma_ib24_nothing_counts_twice(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
    n: nat,
)
    requires
        notes.len() <= usize::MAX,
        spec_inbox(rooms, notes, filter, show_read, groups),
    ensures
        filter is Invites ==> spec_waiting(groups, n) == 0,
        !(filter is Invites) ==> spec_invites_waiting(rooms, groups, n) == 0,
    decreases n,
{
    if 0 < n <= groups.len() {
        lemma_ib24_nothing_counts_twice(rooms, notes, filter, show_read, groups, (n - 1) as nat);
        lemma_inbox_in_words(rooms, notes, filter, show_read, groups);
        assert(groups[n - 1].room >= 0);
    }
}

/// Tabs that begin alike come to the same up to there (IB-24).
proof fn lemma_sum_prefix(one: Seq<Waiting>, other: Seq<Waiting>, n: nat)
    requires
        n <= one.len(),
        n <= other.len(),
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == other[k],
    ensures
        spec_sum(one, n) == spec_sum(other, n),
    decreases n,
{
    if n > 0 {
        lemma_sum_prefix(one, other, (n - 1) as nat);
        assert(one[n - 1] == other[n - 1]);
    }
}

/// IB-24. The button's number is a sum over the tabs: that of two lists, one
/// after the other, is the sum of theirs. So the order of the tabs has no say,
/// and one that is added adds its own number.
pub proof fn lemma_ib24_the_button_is_a_sum(one: Seq<Waiting>, other: Seq<Waiting>)
    ensures
        spec_sum(one + other, (one + other).len()) == spec_sum(one, one.len()) + spec_sum(
            other,
            other.len(),
        ),
    decreases other.len(),
{
    let both = one + other;
    if other.len() == 0 {
        assert(both =~= one);
    } else {
        let front = other.drop_last();
        lemma_ib24_the_button_is_a_sum(one, front);
        lemma_sum_prefix(both, one + front, (both.len() - 1) as nat);
        lemma_sum_prefix(other, front, front.len());
        assert(both[both.len() - 1] == other[other.len() - 1]);
    }
}

/// How many ask to join the first rooms, in literal terms (IB-32).
proof fn lemma_asking_in_words(totals: Seq<usize>, n: nat)
    requires
        n <= totals.len(),
    ensures
        spec_asking(totals, n) == 0 <==> forall|k: int| 0 <= k < n ==> #[trigger] totals[k] == 0,
        forall|k: int| 0 <= k < n ==> spec_asking(totals, n) >= #[trigger] totals[k],
    decreases n,
{
    if n > 0 {
        lemma_asking_in_words(totals, (n - 1) as nat);
        assert(totals[n - 1] >= 0);
    }
}

/// Rooms that begin alike come to the same up to there (IB-32).
proof fn lemma_asking_prefix(one: Seq<usize>, other: Seq<usize>, n: nat)
    requires
        n <= one.len(),
        n <= other.len(),
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == other[k],
    ensures
        spec_asking(one, n) == spec_asking(other, n),
    decreases n,
{
    if n > 0 {
        lemma_asking_prefix(one, other, (n - 1) as nat);
        assert(one[n - 1] == other[n - 1]);
    }
}

/// IB-32. The number is a sum over the rooms: that of two lists of rooms, one
/// after the other, is the sum of theirs. So the order of the rooms has no say,
/// and one that is added adds those who ask there.
pub proof fn lemma_ib32_the_number_is_a_sum(one: Seq<usize>, other: Seq<usize>)
    ensures
        spec_asking(one + other, (one + other).len()) == spec_asking(one, one.len()) + spec_asking(
            other,
            other.len(),
        ),
    decreases other.len(),
{
    let both = one + other;
    if other.len() == 0 {
        assert(both =~= one);
    } else {
        let front = other.drop_last();
        lemma_ib32_the_number_is_a_sum(one, front);
        lemma_asking_prefix(both, one + front, (both.len() - 1) as nat);
        lemma_asking_prefix(other, front, front.len());
        assert(both[both.len() - 1] == other[other.len() - 1]);
    }
}

/// A room without marks, all of whose messages notify, for the examples below.
pub closed spec fn spec_plain(account: AcctRef, room: u64, unread: u64, at: u64) -> InboxRoom {
    InboxRoom {
        account,
        room,
        direct: false,
        invited: false,
        muted: false,
        silenced: false,
        mentions_only: false,
        whole: false,
        further: false,
        unread,
        missing: unread,
        missing_mentions: 0,
        at,
    }
}

/// A message without marks, for the examples below.
pub closed spec fn spec_said(event: u64, account: AcctRef, room: u64, at: u64) -> Note {
    Note {
        event,
        account,
        room,
        mention: false,
        loud: false,
        thread: None,
        at,
        done: false,
        stands: false,
        out: false,
    }
}

/// The rooms of the example: a direct room with two unread messages; one with
/// an unread mention; the direct room's number under another account, all
/// read; an invitation; a muted room; a read one; the direct room again; one
/// that is set to mentions alone, with four messages that do not notify; and
/// one that was not looked through, with three unread ones.
pub closed spec fn spec_example_rooms(ana: AcctRef, ben: AcctRef) -> Seq<InboxRoom> {
    seq![
        InboxRoom { direct: true, ..spec_plain(ana, 1, 2, 40) },
        InboxRoom { missing_mentions: 1, ..spec_plain(ana, 2, 1, 30) },
        spec_plain(ben, 1, 0, 20),
        InboxRoom { invited: true, ..spec_plain(ben, 3, 0, 10) },
        InboxRoom { muted: true, ..spec_plain(ana, 4, 9, 70) },
        spec_plain(ana, 5, 0, 5),
        spec_plain(ana, 1, 0, 90),
        InboxRoom { mentions_only: true, missing: 0, ..spec_plain(ben, 6, 4, 80) },
        InboxRoom { further: true, ..spec_plain(ana, 7, 3, 3) },
    ]
}

/// The messages of the example, the newest first: a thread reply in the other
/// account's room 1; one in the room set to mentions alone, from before it was;
/// one in the direct room; the mention; two more in the direct room, the newer
/// of them done; and one in the read room, done.
pub closed spec fn spec_example_notes(ana: AcctRef, ben: AcctRef) -> Seq<Note> {
    seq![
        Note { thread: Some(1), loud: true, ..spec_said(8, ben, 1, 60) },
        spec_said(9, ben, 6, 50),
        spec_said(7, ana, 1, 40),
        Note { mention: true, loud: true, ..spec_said(6, ana, 2, 30) },
        Note { done: true, ..spec_said(5, ana, 1, 25) },
        spec_said(4, ana, 1, 15),
        Note { done: true, ..spec_said(3, ana, 5, 5) },
    ]
}

/// Which place counts for each room of the example, and which messages of it
/// are unread.
proof fn lemma_example(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_place_of(rooms, ana, 1, 0)
            &&& spec_place_of(rooms, ana, 2, 1)
            &&& spec_place_of(rooms, ben, 1, 2)
            &&& spec_place_of(rooms, ben, 3, 3)
            &&& spec_place_of(rooms, ana, 4, 4)
            &&& spec_place_of(rooms, ana, 5, 5)
            &&& !spec_place_of(rooms, ana, 1, 6)
            &&& spec_place_of(rooms, ben, 6, 7)
            &&& spec_place_of(rooms, ana, 7, 8)
            &&& spec_unread(rooms, notes, 0)
            &&& !spec_unread(rooms, notes, 1)
            &&& spec_unread(rooms, notes, 2)
            &&& spec_unread(rooms, notes, 3)
            &&& !spec_unread(rooms, notes, 4)
            &&& spec_unread(rooms, notes, 5)
            &&& !spec_unread(rooms, notes, 6)
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    assert(rooms[0].account == ana && rooms[0].room == 1);
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(rooms, ana, 2, 1));
    assert(spec_place_of(rooms, ben, 1, 2));
    assert(spec_place_of(rooms, ben, 6, 7));
    lemma_unread_at(rooms, notes, 0, 2);
    lemma_unread_at(rooms, notes, 1, 7);
    lemma_unread_at(rooms, notes, 2, 0);
    lemma_unread_at(rooms, notes, 3, 1);
    lemma_unread_at(rooms, notes, 5, 0);
}

/// IB-2 in values, one event two accounts received, held between two others
/// under the one that it does not mention, who has read it. A mention of the
/// other account takes its place, unread; then a mention of the first changes
/// nothing, and neither does an arrival without one. A mention of the first
/// account alone is done as the held one was. Without a mention the other
/// account's arrival changes nothing. In a list that holds the event twice,
/// the first place decides. A new event goes in by its time, before one of the
/// same time, and one older than all goes last.
pub proof fn lemma_ib2_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let newer = spec_said(3, ben, 4, 9);
            let read = Note { done: true, ..spec_said(2, ben, 4, 8) };
            let older = spec_said(1, ben, 4, 7);
            let hers = Note { mention: true, ..spec_said(2, ana, 6, 8) };
            let his = Note { mention: true, ..spec_said(2, ben, 4, 8) };
            let plain = spec_said(2, ana, 6, 8);
            let late = spec_said(5, ana, 6, 10);
            let tied = spec_said(5, ana, 6, 8);
            let found = spec_said(5, ana, 6, 6);
            &&& spec_added(seq![newer, read, older], hers) == seq![newer, hers, older]
            &&& spec_added(seq![newer, hers, older], his) == seq![newer, hers, older]
            &&& spec_added(seq![newer, hers, older], read) == seq![newer, hers, older]
            &&& spec_added(seq![newer, read, older], his) == seq![
                newer,
                Note { done: true, ..his },
                older,
            ]
            &&& spec_added(seq![newer, read, older], plain) == seq![newer, read, older]
            &&& spec_added(seq![read, plain], hers) == seq![hers, plain]
            &&& spec_added(seq![his, plain], hers) == seq![his, plain]
            &&& spec_added(seq![newer, read, older], late) == seq![late, newer, read, older]
            &&& spec_added(seq![newer, read, older], tied) == seq![newer, tied, read, older]
            &&& spec_added(seq![newer, read, older], found) == seq![newer, read, older, found]
        }),
{
    reveal_with_fuel(spec_held_from, 4);
    reveal_with_fuel(spec_slot, 4);

    let newer = spec_said(3, ben, 4, 9);
    let read = Note { done: true, ..spec_said(2, ben, 4, 8) };
    let older = spec_said(1, ben, 4, 7);
    let hers = Note { mention: true, ..spec_said(2, ana, 6, 8) };
    let his = Note { mention: true, ..spec_said(2, ben, 4, 8) };
    let plain = spec_said(2, ana, 6, 8);
    let late = spec_said(5, ana, 6, 10);
    let tied = spec_said(5, ana, 6, 8);
    let found = spec_said(5, ana, 6, 6);
    let list = seq![newer, read, older];
    let done = Note { done: true, ..his };
    lemma_added_held(list, hers, 1);
    lemma_added_held(list, his, 1);
    assert(list.remove(1) =~= seq![newer, older]);
    lemma_slot_is(list.remove(1), 8, 1);
    assert(spec_added(list, hers) =~= seq![newer, hers, older]);
    assert(spec_added(list, his) =~= seq![newer, done, older]);
    lemma_added_held(seq![read, plain], hers, 0);
    assert(seq![read, plain].remove(0) =~= seq![plain]);
    lemma_slot_is(seq![plain], 8, 0);
    assert(spec_added(seq![read, plain], hers) =~= seq![hers, plain]);
    lemma_added_new(list, late);
    lemma_added_new(list, tied);
    lemma_added_new(list, found);
    lemma_slot_is(list, 10, 0);
    lemma_slot_is(list, 8, 1);
    lemma_slot_is(list, 6, 3);
    assert(spec_added(list, late) =~= seq![late, newer, read, older]);
    assert(spec_added(list, tied) =~= seq![newer, tied, read, older]);
    assert(spec_added(list, found) =~= seq![newer, read, older, found]);
}

/// IB-4 in values: the thread reply is unread in a room without a count, both
/// messages of the direct room that are not done are, however many are newer,
/// and the mention is. The message of the room that is set to mentions alone
/// is not, though that room counts four, nor are the two that are done.
pub proof fn lemma_ib4_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_unread(rooms, notes, 0)
            &&& !spec_unread(rooms, notes, 1)
            &&& spec_unread(rooms, notes, 2)
            &&& spec_unread(rooms, notes, 3)
            &&& !spec_unread(rooms, notes, 4)
            &&& spec_unread(rooms, notes, 5)
            &&& !spec_unread(rooms, notes, 6)
        }),
{
    lemma_example(ana, ben);
}

/// IB-4 and IB-6, as a relation: whatever an account counts in a room, the same
/// messages of it are unread. What reads a message is a receipt that covers it
/// (IB-3). The room is as unread, unless it was not looked through: then it
/// matters whether something that notifies is counted, and no other number
/// does.
pub proof fn lemma_ib4_the_counts_have_no_say(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    r: int,
    i: int,
    unread: u64,
    missing: u64,
    missing_mentions: u64,
)
    requires
        0 <= r < rooms.len(),
    ensures
        ({
            let counted = rooms.update(
                r,
                InboxRoom { unread, missing, missing_mentions, ..rooms[r] },
            );
            &&& spec_unread(counted, notes, i) == spec_unread(rooms, notes, i)
            &&& (rooms[r].further ==> (missing > 0 <==> rooms[r].missing > 0)) ==> spec_room_unread(
                counted,
                notes,
                r,
            ) == spec_room_unread(rooms, notes, r)
        }),
{
    let counted = rooms.update(r, InboxRoom { unread, missing, missing_mentions, ..rooms[r] });
    assert(spec_same_homes(rooms, counted));
    lemma_same_unread(rooms, counted, notes, i);
    if rooms[r].further ==> (missing > 0 <==> rooms[r].missing > 0) {
        lemma_same_marks(rooms, counted, notes, r);
    }
}

/// IB-4 and IB-5 in values, a room set to mentions alone, with an ordinary
/// message, a mention, two replies in a thread of which `messages.threads.notify` lets
/// the second through, and a message with a word the user is told of, none of
/// them done: the mention, that reply and that message are unread and listed,
/// and the others neither, "Show read" or not. In a room set to every message
/// all five are, and in a muted one none.
pub proof fn lemma_ib4_mentions_alone(ana: AcctRef)
    ensures
        ({
            let room = spec_plain(ana, 1, 3, 10);
            let rooms = seq![InboxRoom { mentions_only: true, ..room }];
            let muted = seq![InboxRoom { silenced: true, ..room }];
            let notes = seq![
                spec_said(3, ana, 1, 9),
                Note { mention: true, loud: true, ..spec_said(2, ana, 1, 8) },
                Note { thread: Some(1), ..spec_said(4, ana, 1, 7) },
                Note { thread: Some(1), loud: true, ..spec_said(5, ana, 1, 6) },
                Note { loud: true, ..spec_said(6, ana, 1, 5) },
            ];
            &&& !spec_unread(rooms, notes, 0) && !spec_unread(rooms, notes, 2)
            &&& spec_unread(rooms, notes, 1) && spec_unread(rooms, notes, 3)
            &&& spec_unread(rooms, notes, 4)
            &&& spec_notes(rooms, notes, Filter::All, false, 0) == seq![1usize, 3, 4]
            &&& spec_notes(rooms, notes, Filter::All, true, 0) == seq![1usize, 3, 4]
            &&& spec_notes(rooms, notes, Filter::Mentions, true, 0) == seq![1usize]
            &&& spec_notes(rooms, notes, Filter::Threads, true, 0) == seq![3usize]
            &&& spec_notes(seq![room], notes, Filter::All, false, 0) == seq![0usize, 1, 2, 3, 4]
            &&& spec_notes(muted, notes, Filter::All, true, 0) == Seq::<usize>::empty()
            &&& !spec_unread(muted, notes, 1)
        }),
{
    let room = spec_plain(ana, 1, 3, 10);
    let rooms = seq![InboxRoom { mentions_only: true, ..room }];
    let muted = seq![InboxRoom { silenced: true, ..room }];
    let plain = seq![room];
    let notes = seq![
        spec_said(3, ana, 1, 9),
        Note { mention: true, loud: true, ..spec_said(2, ana, 1, 8) },
        Note { thread: Some(1), ..spec_said(4, ana, 1, 7) },
        Note { thread: Some(1), loud: true, ..spec_said(5, ana, 1, 6) },
        Note { loud: true, ..spec_said(6, ana, 1, 5) },
    ];
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(muted, ana, 1, 0));
    assert(spec_place_of(plain, ana, 1, 0));
    assert forall|i: int| 0 <= i < 5 implies notes[i].account == ana && #[trigger] notes[i].room
        == 1 && spec_unread(rooms, notes, i) == notes[i].loud && !spec_unread(muted, notes, i)
        && spec_unread(plain, notes, i) by {
        lemma_unread_at(rooms, notes, i, 0);
        lemma_unread_at(muted, notes, i, 0);
        lemma_unread_at(plain, notes, i, 0);
    }
    assert(notes[0].room == 1 && notes[1].room == 1 && notes[2].room == 1 && notes[3].room == 1
        && notes[4].room == 1);
    reveal_with_fuel(spec_wanted_upto, 6);
    assert(spec_notes(rooms, notes, Filter::All, false, 0) =~= seq![1usize, 3, 4]);
    assert(spec_notes(rooms, notes, Filter::All, true, 0) =~= seq![1usize, 3, 4]);
    assert(spec_notes(rooms, notes, Filter::Mentions, true, 0) =~= seq![1usize]);
    assert(spec_notes(rooms, notes, Filter::Threads, true, 0) =~= seq![3usize]);
    assert(spec_notes(plain, notes, Filter::All, false, 0) =~= seq![0usize, 1, 2, 3, 4]);
    assert(spec_notes(muted, notes, Filter::All, true, 0) =~= Seq::<usize>::empty());
}

/// IB-37, as a relation: how the room of an entry that stands is set has no say
/// in whether it is unread, and neither has whether it is loud. And in a room
/// that is muted itself nothing else is wanted, under any filter.
pub proof fn lemma_ib37_a_mute_hides_all_but_these(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
    silenced: bool,
    mentions_only: bool,
)
    requires
        0 <= r < rooms.len(),
    ensures
        ({
            let other = rooms.update(r, InboxRoom { silenced, mentions_only, ..rooms[r] });
            &&& 0 <= i < notes.len() && notes[i].stands ==> spec_unread(other, notes, i)
                == spec_unread(rooms, notes, i)
            &&& silenced && spec_wanted(other, notes, filter, show_read, r, i) ==> notes[i].stands
        }),
{
    let other = rooms.update(r, InboxRoom { silenced, mentions_only, ..rooms[r] });
    if 0 <= i < notes.len() && notes[i].stands {
        let (account, room) = (notes[i].account, notes[i].room);
        assert forall|q: int| #[trigger] spec_place_of(rooms, account, room, q) implies {
            spec_place_of(other, account, room, q)
        } by {
            assert forall|p: int| 0 <= p < q implies !((#[trigger] other[p]).account == account
                && other[p].room == room) by {
                assert(!(rooms[p].account == account && rooms[p].room == room));
            }
        }
        assert forall|q: int| #[trigger] spec_place_of(other, account, room, q) implies {
            spec_place_of(rooms, account, room, q)
        } by {
            assert forall|p: int| 0 <= p < q implies !((#[trigger] rooms[p]).account == account
                && rooms[p].room == room) by {
                assert(!(other[p].account == account && other[p].room == room));
            }
        }
    }
}

/// IB-37, over time: whatever receipt comes, an entry that stands is as it was.
/// It is unread until it is given as done.
pub proof fn lemma_ib37_no_receipt_reads_it(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    i: int,
    account: AcctRef,
    room: u64,
    receipt: Receipt,
    at: u64,
)
    requires
        0 <= i < notes.len(),
        notes[i].stands,
    ensures
        ({
            let read = notes.map_values(
                |note: Note| spec_marked(note, spec_covered(note, account, room, receipt, at)),
            );
            read[i] == notes[i] && spec_unread(rooms, read, i) == spec_unread(rooms, notes, i)
        }),
{
}

/// The messages of the example of IB-37, the newest first, all of one room: an
/// ordinary one, a mention, an entry that stands, such an entry that the user
/// has seen to, and an ordinary one that is read.
pub closed spec fn spec_example_standing(ana: AcctRef) -> Seq<Note> {
    seq![
        spec_said(5, ana, 1, 9),
        Note { mention: true, loud: true, ..spec_said(4, ana, 1, 8) },
        Note { stands: true, ..spec_said(3, ana, 1, 7) },
        Note { stands: true, done: true, ..spec_said(2, ana, 1, 6) },
        Note { done: true, ..spec_said(1, ana, 1, 5) },
    ]
}

/// IB-37 and IB-38 in values, a direct room that is muted itself and was not
/// looked through, and in which two mentions are counted. The one entry that
/// stands unread is listed under `All` and `Direct`, with "Show read" the one
/// seen to as well, and nothing under `Mentions` and `Threads`. The room is
/// unread and has no mention, offers no older messages, is not next, and is
/// marked read without a receipt. Without the entries it has no group, and
/// neither has it where its account is muted.
pub proof fn lemma_ib37_in_values(ana: AcctRef)
    ensures
        ({
            let room = InboxRoom {
                direct: true,
                further: true,
                missing_mentions: 2,
                silenced: true,
                ..spec_plain(ana, 1, 3, 10)
            };
            let muted = seq![room];
            let notes = spec_example_standing(ana);
            let without = seq![notes[0], notes[1], notes[4]];
            let off = seq![InboxRoom { muted: true, ..room }];
            &&& spec_notes(muted, notes, Filter::All, false, 0) == seq![2usize]
            &&& spec_notes(muted, notes, Filter::Direct, false, 0) == seq![2usize]
            &&& spec_notes(muted, notes, Filter::All, true, 0) == seq![2usize, 3]
            &&& spec_grouped(muted, notes, Filter::All, false, 0)
            &&& spec_grouped(muted, notes, Filter::Direct, false, 0)
            &&& !spec_grouped(muted, notes, Filter::Mentions, true, 0)
            &&& !spec_grouped(muted, notes, Filter::Threads, true, 0)
            &&& !spec_grouped(muted, notes, Filter::Invites, true, 0)
            &&& spec_room_unread(muted, notes, 0) && !spec_room_mention(muted, notes, 0)
            &&& !spec_further(muted, 0)
            &&& !spec_awaits(muted, notes, None, 0)
            &&& !spec_takes_receipt(muted, notes, 0)
            &&& !spec_grouped(muted, without, Filter::All, true, 0)
            &&& !spec_grouped(muted, without, Filter::Mentions, true, 0)
            &&& !spec_room_unread(muted, without, 0)
            &&& !spec_grouped(off, notes, Filter::All, true, 0)
        }),
{
    let room = InboxRoom {
        direct: true,
        further: true,
        missing_mentions: 2,
        silenced: true,
        ..spec_plain(ana, 1, 3, 10)
    };
    let muted = seq![room];
    let off = seq![InboxRoom { muted: true, ..room }];
    let notes = spec_example_standing(ana);
    let without = seq![notes[0], notes[1], notes[4]];
    assert(spec_place_of(muted, ana, 1, 0));
    assert forall|i: int| 0 <= i < 5 implies notes[i].account == ana && #[trigger] notes[i].room
        == 1 && spec_unread(muted, notes, i) == (i == 2) by {
        lemma_unread_at(muted, notes, i, 0);
    }
    assert(notes[0].room == 1 && notes[1].room == 1 && notes[2].room == 1 && notes[3].room == 1
        && notes[4].room == 1);
    assert(spec_of_room(muted, notes, 0, 2));
    reveal_with_fuel(spec_wanted_upto, 6);
    assert(spec_notes(muted, notes, Filter::All, false, 0) =~= seq![2usize]);
    assert(spec_notes(muted, notes, Filter::Direct, false, 0) =~= seq![2usize]);
    assert(spec_notes(muted, notes, Filter::All, true, 0) =~= seq![2usize, 3]);
    assert(spec_notes(muted, notes, Filter::Mentions, true, 0) =~= Seq::<usize>::empty());
    assert(spec_notes(muted, notes, Filter::Threads, true, 0) =~= Seq::<usize>::empty());
    assert(spec_notes(muted, without, Filter::All, true, 0) =~= Seq::<usize>::empty());
    assert(spec_notes(muted, without, Filter::Mentions, true, 0) =~= Seq::<usize>::empty());
}

/// IB-37 and IB-38 in values, the same messages in a room set to mentions
/// alone: the mention and the entry are listed, the ordinary message is not.
/// The mention takes a receipt, and once it is read nothing does, though the
/// entry is unread still. In a room set to every message nothing is left out.
/// The room is next for the mention, and by its time, not for the entry; and with
/// the messages read the entry leaves no room next, though its group is unread.
pub proof fn lemma_ib37_beside_messages_in_values(ana: AcctRef)
    ensures
        ({
            let room = spec_plain(ana, 1, 3, 10);
            let rooms = seq![InboxRoom { mentions_only: true, ..room }];
            let quiet = seq![spec_plain(ana, 1, 0, 1)];
            let notes = spec_example_standing(ana);
            let read = notes.map_values(
                |note: Note| spec_marked(note, spec_covered(note, ana, 1, Receipt::Whole, 20)),
            );
            &&& spec_notes(rooms, notes, Filter::All, false, 0) == seq![1usize, 2]
            &&& spec_notes(rooms, notes, Filter::Mentions, false, 0) == seq![1usize]
            &&& spec_notes(seq![room], notes, Filter::All, false, 0) == seq![0usize, 1, 2]
            &&& spec_takes_receipt(rooms, notes, 0)
            &&& spec_notes(rooms, read, Filter::All, false, 0) == seq![2usize]
            &&& spec_room_unread(rooms, read, 0) && !spec_room_mention(rooms, read, 0)
            &&& !spec_takes_receipt(rooms, read, 0)
            &&& spec_next_unread(quiet, notes, None, Some(0))
            &&& spec_unread_time(quiet, notes.subrange(2, 3), 0, 1) == 1
            &&& spec_room_unread(quiet, read, 0) && spec_next_unread(quiet, read, None, None)
        }),
{
    let room = spec_plain(ana, 1, 3, 10);
    let plain = seq![room];
    let rooms = seq![InboxRoom { mentions_only: true, ..room }];
    let quiet = seq![spec_plain(ana, 1, 0, 1)];
    let notes = spec_example_standing(ana);
    let read = notes.map_values(
        |note: Note| spec_marked(note, spec_covered(note, ana, 1, Receipt::Whole, 20)),
    );
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(plain, ana, 1, 0));
    assert(spec_place_of(quiet, ana, 1, 0));
    assert forall|i: int| 0 <= i < 5 implies notes[i].account == ana && #[trigger] notes[i].room
        == 1 && read[i].account == ana && read[i].room == 1 && spec_unread(rooms, notes, i) == (i
        == 1 || i == 2) && spec_unread(plain, notes, i) == (i <= 2) && spec_unread(rooms, read, i)
        == (i == 2) && spec_unread(quiet, notes, i) == (i <= 2) && spec_unread(quiet, read, i) == (i
        == 2) by {
        lemma_unread_at(quiet, notes, i, 0);
        lemma_unread_at(quiet, read, i, 0);
        lemma_unread_at(rooms, notes, i, 0);
        lemma_unread_at(plain, notes, i, 0);
        lemma_unread_at(rooms, read, i, 0);
    }
    assert(notes[0].room == 1 && notes[1].room == 1 && notes[2].room == 1 && notes[3].room == 1
        && notes[4].room == 1);
    assert(spec_of_room(rooms, notes, 0, 1));
    assert(spec_of_room(rooms, read, 0, 2));
    assert(spec_of_room(quiet, notes, 0, 1));
    assert(spec_of_room(quiet, read, 0, 2));
    reveal_with_fuel(spec_unread_time, 2);
    reveal_with_fuel(spec_wanted_upto, 6);
    assert(spec_notes(rooms, notes, Filter::All, false, 0) =~= seq![1usize, 2]);
    assert(spec_notes(rooms, notes, Filter::Mentions, false, 0) =~= seq![1usize]);
    assert(spec_notes(plain, notes, Filter::All, false, 0) =~= seq![0usize, 1, 2]);
    assert(spec_notes(rooms, read, Filter::All, false, 0) =~= seq![2usize]);
}

/// IB-38, beside IB-9: a room that "Mark all read" covers takes a receipt, or
/// holds an entry that stands unread. So a marking that sends nothing for a room
/// still has something to do there.
pub proof fn lemma_ib38_a_marking_has_something_to_do(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    groups: Seq<Group>,
    k: int,
)
    requires
        spec_inbox(rooms, notes, filter, show_read, groups),
        0 <= k < groups.len(),
        groups[k].unread,
    ensures
        spec_takes_receipt(rooms, notes, groups[k].room as int) || exists|i: int|
            0 <= i < notes.len() && (#[trigger] notes[i]).stands && !notes[i].done
                && notes[i].account == rooms[groups[k].room as int].account && notes[i].room
                == rooms[groups[k].room as int].room,
{
    let r = groups[k].room as int;
    assert(spec_grouped(rooms, notes, filter, show_read, r));
    if !spec_further(rooms, r) {
        let i = choose|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i);
        assert(notes[i].account == rooms[r].account);
    }
}

/// IB-3 in values, one message outside threads and one in the thread of 9,
/// both of the time 5: what a receipt for each part covers, and one that is
/// for an earlier message.
pub proof fn lemma_ib3_in_values(ana: AcctRef)
    ensures
        ({
            let main = spec_said(1, ana, 1, 5);
            let reply = Note { thread: Some(9), ..spec_said(2, ana, 1, 5) };
            &&& spec_covered(main, ana, 1, Receipt::Whole, 5)
            &&& spec_covered(reply, ana, 1, Receipt::Whole, 5)
            &&& spec_covered(main, ana, 1, Receipt::Main, 5)
            &&& !spec_covered(reply, ana, 1, Receipt::Main, 5)
            &&& !spec_covered(main, ana, 1, Receipt::Thread(9), 5)
            &&& spec_covered(reply, ana, 1, Receipt::Thread(9), 5)
            &&& !spec_covered(reply, ana, 1, Receipt::Thread(8), 5)
            &&& !spec_covered(main, ana, 1, Receipt::Whole, 4)
            &&& !spec_covered(main, ana, 2, Receipt::Whole, 5)
        }),
{
}

/// IB-5 in values: what the direct room, the other account's room 1, the read
/// room, the one set to mentions alone and the one not looked through list,
/// without the read messages and with them.
pub proof fn lemma_ib5_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_notes(rooms, notes, Filter::All, false, 0) == seq![2usize, 5]
            &&& spec_notes(rooms, notes, Filter::All, true, 0) == seq![2usize, 4, 5]
            &&& spec_notes(rooms, notes, Filter::All, false, 2) == seq![0usize]
            &&& spec_notes(rooms, notes, Filter::All, false, 5) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::All, true, 5) == seq![6usize]
            &&& spec_notes(rooms, notes, Filter::All, true, 7) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::All, true, 8) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::Mentions, true, 1) == seq![3usize]
            &&& spec_notes(rooms, notes, Filter::Mentions, true, 0) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::Threads, true, 2) == seq![0usize]
            &&& spec_notes(rooms, notes, Filter::Threads, true, 0) == Seq::<usize>::empty()
        }),
{
    lemma_example(ana, ben);
    reveal_with_fuel(spec_wanted_upto, 8);
}

/// What the example of [`lemma_ib5_seven_in_values`] lists and counts, with the
/// mention `last` done or not.
proof fn lemma_seven(ana: AcctRef, whole: bool, last: Note, show_read: bool)
    requires
        last.account == ana,
        last.room == 1,
        last.mention,
        show_read || !last.done,
    ensures
        ({
            let rooms = seq![InboxRoom { whole, ..spec_plain(ana, 1, 7, 10) }];
            let six = Seq::new(6, |i: int| spec_said((7 - i) as u64, ana, 1, (7 - i) as u64));
            let notes = six.push(last);
            &&& spec_all_wanted(rooms, notes, Filter::All, show_read, 0) == seq![
                0usize,
                1,
                2,
                3,
                4,
                5,
                6,
            ]
            &&& spec_opens(rooms, notes, Filter::All, show_read, 0) == Some(
                if last.done {
                    0usize
                } else {
                    6
                },
            )
            &&& spec_mentions(rooms, notes, Filter::All, 0, 7) == if last.done {
                0int
            } else {
                1
            }
            &&& spec_room_mention(rooms, notes, 0) == !last.done
        }),
{
    let rooms = seq![InboxRoom { whole, ..spec_plain(ana, 1, 7, 10) }];
    let six = Seq::new(6, |i: int| spec_said((7 - i) as u64, ana, 1, (7 - i) as u64));
    let notes = six.push(last);
    assert(rooms[0].account == ana && rooms[0].room == 1);
    assert(spec_place_of(rooms, ana, 1, 0));
    assert forall|i: int| 0 <= i < 7 implies #[trigger] spec_of_room(rooms, notes, 0, i)
        && notes[i].mention == (i == 6) && spec_unread(rooms, notes, i) == (i < 6
        || !last.done) by {
        lemma_unread_at(rooms, notes, i, 0);
    }
    assert(spec_of_room(rooms, notes, 0, 0) && spec_of_room(rooms, notes, 0, 1) && spec_of_room(
        rooms,
        notes,
        0,
        2,
    ) && spec_of_room(rooms, notes, 0, 3) && spec_of_room(rooms, notes, 0, 4) && spec_of_room(
        rooms,
        notes,
        0,
        5,
    ) && spec_of_room(rooms, notes, 0, 6));
    reveal_with_fuel(spec_wanted_upto, 8);
    reveal_with_fuel(spec_mentions, 8);
    reveal_with_fuel(spec_first_mention, 8);
    let all = spec_all_wanted(rooms, notes, Filter::All, show_read, 0);
    assert(all =~= seq![0usize, 1, 2, 3, 4, 5, 6]);
}

/// IB-5, IB-6, IB-19 and IB-21 in values, a room with seven unread messages of
/// which the seventh is a mention: five are listed and two more are said to be
/// there; the room has a mention, and its heading opens it. Asked for the
/// whole, it lists all seven, and nothing else changes. Once the mention is
/// done, the heading opens the first message.
pub proof fn lemma_ib5_seven_in_values(ana: AcctRef)
    ensures
        ({
            let room = spec_plain(ana, 1, 7, 10);
            let five = seq![room];
            let whole = seq![InboxRoom { whole: true, ..room }];
            let last = Note { mention: true, ..spec_said(1, ana, 1, 1) };
            let six = Seq::new(6, |i: int| spec_said((7 - i) as u64, ana, 1, (7 - i) as u64));
            let notes = six.push(last);
            let read = six.push(Note { done: true, ..last });
            &&& spec_notes(five, notes, Filter::All, false, 0) == seq![0usize, 1, 2, 3, 4]
            &&& spec_more(five, notes, Filter::All, false, 0) == 2
            &&& spec_room_mention(five, notes, 0)
            &&& spec_mentions(five, notes, Filter::All, 0, 7) == 1
            &&& spec_opens(five, notes, Filter::All, false, 0) == Some(6usize)
            &&& spec_notes(whole, notes, Filter::All, false, 0) == seq![0usize, 1, 2, 3, 4, 5, 6]
            &&& spec_more(whole, notes, Filter::All, false, 0) == 0
            &&& spec_opens(whole, notes, Filter::All, false, 0) == Some(6usize)
            &&& spec_more(five, read, Filter::All, false, 0) == 1
            &&& !spec_room_mention(five, read, 0)
            &&& spec_mentions(five, read, Filter::All, 0, 7) == 0
            &&& spec_opens(five, read, Filter::All, true, 0) == Some(0usize)
        }),
{
    let last = Note { mention: true, ..spec_said(1, ana, 1, 1) };
    let done = Note { done: true, ..last };
    let room = spec_plain(ana, 1, 7, 10);
    let six = Seq::new(6, |i: int| spec_said((7 - i) as u64, ana, 1, (7 - i) as u64));
    let read = six.push(done);
    let five = seq![room];
    lemma_seven(ana, false, last, false);
    lemma_seven(ana, true, last, false);
    lemma_seven(ana, false, done, true);
    assert(seq![InboxRoom { whole: false, ..room }] =~= five);
    assert(spec_place_of(five, ana, 1, 0));
    assert forall|i: int| 0 <= i < 7 implies #[trigger] spec_wanted(
        five,
        read,
        Filter::All,
        false,
        0,
        i,
    ) == (i < 6) by {
        lemma_unread_at(five, read, i, 0);
    }
    reveal_with_fuel(spec_wanted_upto, 8);
    assert(spec_all_wanted(five, read, Filter::All, false, 0) =~= seq![0usize, 1, 2, 3, 4, 5]);
}

/// IB-6 in values: the direct room, the mention's, the other account's room 1
/// and the one not looked through are unread; the one set to mentions alone,
/// which counts four, is not. A mention that is counted marks the room only
/// where it may be among messages not looked for, and a room that was not
/// looked through is not unread, and has no group, while nothing that notifies
/// is counted in it, whatever else is unread there.
pub proof fn lemma_ib6_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            let counted = InboxRoom { missing_mentions: 1, ..spec_plain(ana, 1, 1, 10) };
            let unlooked = InboxRoom { further: true, ..counted };
            let uncounted = InboxRoom { further: true, ..spec_plain(ana, 1, 0, 10) };
            let silent = InboxRoom { missing: 0, further: true, ..spec_plain(ana, 1, 5, 10) };
            &&& !spec_room_unread(seq![silent], Seq::empty(), 0)
            &&& !spec_grouped(seq![silent], Seq::empty(), Filter::All, true, 0)
            &&& !spec_grouped(seq![uncounted], Seq::empty(), Filter::All, true, 0)
            &&& spec_room_unread(rooms, notes, 0) && !spec_room_mention(rooms, notes, 0)
            &&& spec_room_unread(rooms, notes, 1) && spec_room_mention(rooms, notes, 1)
            &&& spec_room_unread(rooms, notes, 2) && !spec_room_mention(rooms, notes, 2)
            &&& !spec_room_unread(rooms, notes, 3) && !spec_room_mention(rooms, notes, 3)
            &&& !spec_room_unread(rooms, notes, 5) && !spec_room_mention(rooms, notes, 5)
            &&& !spec_room_unread(rooms, notes, 7) && !spec_room_mention(rooms, notes, 7)
            &&& spec_room_unread(rooms, notes, 8) && !spec_room_mention(rooms, notes, 8)
            &&& !spec_room_unread(seq![counted], Seq::empty(), 0)
            &&& !spec_room_mention(seq![counted], Seq::empty(), 0)
            &&& spec_room_unread(seq![unlooked], Seq::empty(), 0)
            &&& spec_room_mention(seq![unlooked], Seq::empty(), 0)
            &&& !spec_room_unread(seq![uncounted], Seq::empty(), 0)
            &&& !spec_room_mention(seq![uncounted], Seq::empty(), 0)
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    lemma_example(ana, ben);
    assert(spec_of_room(rooms, notes, 0, 2));
    assert(spec_of_room(rooms, notes, 1, 3));
    assert(spec_of_room(rooms, notes, 2, 0));
}

/// IB-7 in values: which of the example's nine places have a group. Under
/// `All` the invitation, the muted room, the read one, the second place of the
/// direct room and the one set to mentions alone have none, and "Show read" adds
/// the read room alone. The room that was not looked through is not there under
/// `Mentions`, since it counts none. The
/// invitation is there under `Invites`, alone.
pub proof fn lemma_ib7_in_values(ana: AcctRef, ben: AcctRef, r: int)
    requires
        ana != ben,
        0 <= r < 9,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_grouped(rooms, notes, Filter::All, false, r) <==> r == 0 || r == 1 || r == 2
                || r == 8
            &&& spec_grouped(rooms, notes, Filter::All, true, r) <==> r == 0 || r == 1 || r == 2
                || r == 5 || r == 8
            &&& spec_grouped(rooms, notes, Filter::Mentions, true, r) <==> r == 1
            &&& spec_grouped(rooms, notes, Filter::Direct, true, r) <==> r == 0
            &&& spec_grouped(rooms, notes, Filter::Threads, true, r) <==> r == 2
            &&& spec_grouped(rooms, notes, Filter::Invites, true, r) <==> r == 3
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    lemma_example(ana, ben);
    lemma_some_wanted(rooms, notes, Filter::All, false, r, 7);
    lemma_some_wanted(rooms, notes, Filter::All, true, r, 7);
    lemma_some_wanted(rooms, notes, Filter::Mentions, true, r, 7);
    lemma_some_wanted(rooms, notes, Filter::Direct, true, r, 7);
    lemma_some_wanted(rooms, notes, Filter::Threads, true, r, 7);
    assert(spec_wanted(rooms, notes, Filter::All, false, 0, 2));
    assert(spec_wanted(rooms, notes, Filter::All, false, 1, 3));
    assert(spec_wanted(rooms, notes, Filter::All, false, 2, 0));
    assert(spec_wanted(rooms, notes, Filter::All, true, 0, 2));
    assert(spec_wanted(rooms, notes, Filter::All, true, 1, 3));
    assert(spec_wanted(rooms, notes, Filter::All, true, 2, 0));
    assert(spec_wanted(rooms, notes, Filter::All, true, 5, 6));
    assert(spec_wanted(rooms, notes, Filter::Mentions, true, 1, 3));
    assert(spec_wanted(rooms, notes, Filter::Direct, true, 0, 2));
    assert(spec_wanted(rooms, notes, Filter::Threads, true, 2, 0));
}

/// IB-8 in values: the mention stands first; then the room of the other
/// account, whose own time is older than the direct room's and whose thread
/// reply is newer; then the direct room; then the one not looked through, the
/// oldest of all; and last, with "Show read", the read one.
pub proof fn lemma_ib8_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_before(rooms, notes, Filter::All, true, 1, 2)
            &&& spec_before(rooms, notes, Filter::All, true, 2, 0)
            &&& spec_before(rooms, notes, Filter::All, true, 0, 8)
            &&& spec_before(rooms, notes, Filter::All, true, 8, 5)
            &&& !spec_before(rooms, notes, Filter::All, true, 2, 1)
            &&& !spec_before(rooms, notes, Filter::All, true, 0, 2)
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    lemma_example(ana, ben);
    lemma_ib5_in_values(ana, ben);
    lemma_ib6_in_values(ana, ben);
    reveal_with_fuel(spec_wanted_upto, 8);
    reveal_with_fuel(spec_latest, 4);
    assert(spec_notes(rooms, notes, Filter::All, true, 1) =~= seq![3usize]);
    assert(spec_notes(rooms, notes, Filter::All, true, 2) =~= seq![0usize]);
}

/// The rooms of the example of invitations: one of the first account; one of
/// the second to a room of the same number, that account being muted; one of the
/// first to a room that is muted itself; a room it is in, with an unread
/// message; a fourth invitation, to a direct room; and the first one's room
/// again, muted.
pub closed spec fn spec_example_invites(ana: AcctRef, ben: AcctRef) -> Seq<InboxRoom> {
    seq![
        InboxRoom { invited: true, ..spec_plain(ana, 1, 0, 20) },
        InboxRoom { invited: true, muted: true, ..spec_plain(ben, 1, 0, 30) },
        InboxRoom { invited: true, silenced: true, ..spec_plain(ana, 2, 0, 10) },
        spec_plain(ana, 3, 1, 40),
        InboxRoom { invited: true, direct: true, ..spec_plain(ana, 4, 0, 50) },
        InboxRoom { invited: true, muted: true, ..spec_plain(ana, 1, 0, 60) },
    ]
}

/// IB-7, IB-8, IB-9 and IB-24 in values, what the Invites tab lists: four of
/// the five invitations, both accounts' to a room 1 and the two muted ones
/// among them, the latest first by their own times, "Show read" or not. The
/// second place of the first account's room 1 is not there. Nor is the room
/// with a message, which is alone under `All`. Two of the four count, and none
/// is marked read.
pub proof fn lemma_ib7_invitations_in_values(
    ana: AcctRef,
    ben: AcctRef,
    none: Vec<usize>,
    show_read: bool,
    r: int,
)
    requires
        ana != ben,
        0 <= r < 6,
    ensures
        ({
            let rooms = spec_example_invites(ana, ben);
            let notes = seq![spec_said(1, ana, 3, 40)];
            let of = |room: usize|
                Group {
                    room,
                    unread: false,
                    mention: false,
                    mentions: 0,
                    notes: none,
                    more: 0,
                    further: false,
                    opens: None,
                };
            let groups = seq![of(4), of(1), of(0), of(2)];
            &&& spec_grouped(rooms, notes, Filter::Invites, show_read, r) <==> r != 3 && r != 5
            &&& spec_grouped(rooms, notes, Filter::All, show_read, r) <==> r == 3
            &&& spec_before(rooms, notes, Filter::Invites, show_read, 4, 1)
            &&& spec_before(rooms, notes, Filter::Invites, show_read, 1, 0)
            &&& spec_before(rooms, notes, Filter::Invites, show_read, 0, 2)
            &&& spec_invites_waiting(rooms, groups, 4) == 2
            &&& spec_invites_waiting(rooms, groups, 2) == 1
            &&& spec_invites_waiting(rooms, seq![of(3), of(9)], 2) == 0
            &&& spec_to_mark(rooms, groups, 4) == Seq::<usize>::empty()
        }),
{
    let rooms = spec_example_invites(ana, ben);
    let notes = seq![spec_said(1, ana, 3, 40)];
    assert(rooms[0].account == ana && rooms[0].room == 1);
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(rooms, ben, 1, 1));
    assert(spec_place_of(rooms, ana, 2, 2));
    assert(spec_place_of(rooms, ana, 3, 3));
    assert(spec_place_of(rooms, ana, 4, 4));
    lemma_unread_at(rooms, notes, 0, 3);
    lemma_some_wanted(rooms, notes, Filter::All, show_read, r, 1);
    assert(spec_wanted(rooms, notes, Filter::All, show_read, 3, 0));
    reveal_with_fuel(spec_wanted_upto, 2);
    reveal_with_fuel(spec_invites_waiting, 5);
    reveal_with_fuel(spec_to_mark, 5);
}

/// IB-8 in values, three unread rooms: one whose own time is the latest and
/// whose message is the oldest, one with a newer message, and one that has none
/// and was not looked through, whose own time lies between the two messages.
/// The second stands first, then the third, then the first.
pub proof fn lemma_ib8_the_message_and_not_the_room(ana: AcctRef)
    ensures
        ({
            let rooms = seq![
                spec_plain(ana, 1, 1, 90),
                spec_plain(ana, 2, 1, 20),
                InboxRoom { further: true, ..spec_plain(ana, 3, 1, 12) },
            ];
            let notes = seq![spec_said(2, ana, 2, 15), spec_said(1, ana, 1, 10)];
            &&& spec_before(rooms, notes, Filter::All, false, 1, 2)
            &&& spec_before(rooms, notes, Filter::All, false, 2, 0)
            &&& !spec_before(rooms, notes, Filter::All, false, 0, 1)
        }),
{
    let rooms = seq![
        spec_plain(ana, 1, 1, 90),
        spec_plain(ana, 2, 1, 20),
        InboxRoom { further: true, ..spec_plain(ana, 3, 1, 12) },
    ];
    let notes = seq![spec_said(2, ana, 2, 15), spec_said(1, ana, 1, 10)];
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(rooms, ana, 2, 1));
    lemma_unread_at(rooms, notes, 0, 1);
    lemma_unread_at(rooms, notes, 1, 0);
    assert(spec_of_room(rooms, notes, 1, 0));
    assert(spec_of_room(rooms, notes, 0, 1));
    reveal_with_fuel(spec_wanted_upto, 3);
    reveal_with_fuel(spec_latest, 2);
    assert(spec_notes(rooms, notes, Filter::All, false, 0) =~= seq![1usize]);
    assert(spec_notes(rooms, notes, Filter::All, false, 1) =~= seq![0usize]);
    assert(spec_notes(rooms, notes, Filter::All, false, 2) =~= Seq::<usize>::empty());
}

/// IB-21 in values, a room with four mentions, one of them done and two in
/// threads: three are unread, and two of these under `Threads`. A mention that
/// its account only counts is not one.
pub proof fn lemma_ib21_in_values(ana: AcctRef)
    ensures
        ({
            let rooms = seq![
                InboxRoom { further: true, missing_mentions: 9, ..spec_plain(ana, 1, 9, 10) },
            ];
            let of = |event: u64, thread: Option<u64>, done: bool|
                Note { mention: true, loud: true, thread, done, ..spec_said(event, ana, 1, 5) };
            let notes = seq![
                of(1, None, false),
                of(2, Some(9), false),
                of(3, None, true),
                spec_said(4, ana, 1, 5),
                of(5, Some(8), false),
            ];
            &&& spec_mentions(rooms, notes, Filter::All, 0, 5) == 3
            &&& spec_mentions(rooms, notes, Filter::Threads, 0, 5) == 2
            &&& spec_mentions(rooms, Seq::empty(), Filter::All, 0, 0) == 0
            &&& spec_room_mention(rooms, Seq::empty(), 0)
        }),
{
    let rooms = seq![InboxRoom { further: true, missing_mentions: 9, ..spec_plain(ana, 1, 9, 10) }];
    let of = |event: u64, thread: Option<u64>, done: bool|
        Note { mention: true, loud: true, thread, done, ..spec_said(event, ana, 1, 5) };
    let notes = seq![
        of(1, None, false),
        of(2, Some(9), false),
        of(3, None, true),
        spec_said(4, ana, 1, 5),
        of(5, Some(8), false),
    ];
    assert(rooms[0].account == ana && rooms[0].room == 1);
    assert(spec_place_of(rooms, ana, 1, 0));
    lemma_unread_at(rooms, notes, 0, 0);
    lemma_unread_at(rooms, notes, 1, 0);
    lemma_unread_at(rooms, notes, 4, 0);
    reveal_with_fuel(spec_mentions, 6);
}

/// IB-8, ties: of two unread rooms of one time the one given first stands
/// first, however many messages each has unread.
pub proof fn lemma_ib8_ties_stand_as_given(ana: AcctRef, filter: Filter, show_read: bool)
    ensures
        ({
            let further = |room: u64, unread: u64|
                InboxRoom { further: true, ..spec_plain(ana, room, unread, 10) };
            let rooms = seq![further(1, 1), further(2, 5)];
            &&& spec_before(rooms, Seq::empty(), filter, show_read, 0, 1)
            &&& !spec_before(rooms, Seq::empty(), filter, show_read, 1, 0)
        }),
{
}

/// IB-9 in values: of an unread room, an invitation, a read room, a place past
/// the rooms and another unread room, the two unread rooms are marked, in the
/// groups' order and not the rooms'.
pub proof fn lemma_ib9_in_values(ana: AcctRef, ben: AcctRef, none: Vec<usize>)
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let of = |room: usize, unread: bool|
                Group {
                    room,
                    unread,
                    mention: false,
                    mentions: 0,
                    notes: none,
                    more: 0,
                    further: false,
                    opens: None,
                };
            let groups = seq![of(2, true), of(3, true), of(5, false), of(9, true), of(0, true)];
            spec_to_mark(rooms, groups, 5) == seq![2usize, 0]
        }),
{
    reveal_with_fuel(spec_to_mark, 6);
}

/// IB-10 in values: the mention's room is next; from there, the latest unread
/// one, which is the room set to mentions alone, though it has no group; and a
/// room of the same number under another account is not the focused one. Of a
/// muted room and two in which nothing is counted there is no next, and one of
/// them is next once a message held of it is unread, but not because it was not
/// looked through.
pub proof fn lemma_ib10_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            let unlooked = seq![InboxRoom { further: true, ..spec_plain(ana, 1, 0, 10) }];
            &&& spec_next_unread(unlooked, Seq::empty(), None, None)
            &&& spec_next_unread(rooms, notes, None, Some(1))
            &&& spec_next_unread(rooms, notes, Some((ana, 2)), Some(7))
            &&& spec_next_unread(rooms, notes, Some((ben, 2)), Some(1))
            &&& spec_next_unread(rooms.subrange(4, 7), Seq::empty(), None, None)
            &&& spec_next_unread(rooms.subrange(4, 7), notes, None, Some(2))
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    let some = rooms.subrange(4, 7);
    lemma_example(ana, ben);
    assert(spec_of_room(rooms, notes, 1, 3));
    assert forall|q: int| 0 <= q < 9 && q != 7 implies #[trigger] spec_unread_time(
        rooms,
        notes,
        q,
        7,
    ) < 80 || q == 4 || q == 6 by {
        lemma_ib10_the_latest_time(rooms, notes, q);
    }
    lemma_ib10_the_latest_time(rooms, notes, 7);
    assert(some =~= seq![rooms[4], rooms[5], rooms[6]]);
    assert(spec_place_of(some, ana, 1, 2));
    assert(spec_place_of(some, ana, 5, 1));
    lemma_unread_at(some, notes, 2, 2);
    assert(spec_of_room(some, notes, 2, 2));
}

/// IB-10, the order in values, two rooms and a message of the second: a
/// mention goes before a later room; without one, a room goes by the time of
/// its unread message where that is later than its own; and of one time the
/// room given first is next.
pub proof fn lemma_ib10_the_order_in_values(ana: AcctRef)
    ensures
        ({
            let rooms = seq![spec_plain(ana, 1, 1, 10), spec_plain(ana, 2, 1, 5)];
            let of = |mention: bool, at: u64| seq![Note { mention, ..spec_said(1, ana, 2, at) }];
            &&& spec_next_unread(rooms, of(true, 4), None, Some(1))
            &&& spec_next_unread(rooms, of(false, 4), None, Some(0))
            &&& spec_next_unread(rooms, of(false, 11), None, Some(1))
            &&& spec_next_unread(rooms, of(false, 10), None, Some(0))
        }),
{
    let rooms = seq![spec_plain(ana, 1, 1, 10), spec_plain(ana, 2, 1, 5)];
    let of = |mention: bool, at: u64| seq![Note { mention, ..spec_said(1, ana, 2, at) }];
    assert(spec_place_of(rooms, ana, 1, 0));
    assert(spec_place_of(rooms, ana, 2, 1));
    assert forall|mention: bool, at: u64| #[trigger]
        spec_unread(rooms, of(mention, at), 0) && spec_of_room(rooms, of(mention, at), 1, 0) by {
        lemma_unread_at(rooms, of(mention, at), 0, 1);
    }
    assert(spec_unread(rooms, of(true, 4), 0));
    assert(spec_unread(rooms, of(false, 4), 0));
    assert(spec_unread(rooms, of(false, 11), 0));
    assert(spec_unread(rooms, of(false, 10), 0));
    reveal_with_fuel(spec_unread_time, 2);
}

/// IB-12 in values, over the rows 1 to 4: the row itself where it moved; the
/// row after the ones that left, and not the one before; the one before where
/// none after is left; and the first where the rows are all new, or the
/// selection was at none.
pub proof fn lemma_ib12_in_values()
    ensures
        ({
            let row = |event: u64| Row::Note { event };
            let before = seq![row(1), row(2), row(3), row(4)];
            &&& spec_reselected(before, 1, seq![row(9), row(4), row(2)], Some(2))
            &&& spec_reselected(before, 1, seq![row(1), row(4)], Some(1))
            &&& spec_reselected(before, 3, seq![row(1), row(2)], Some(1))
            &&& spec_reselected(before, 2, seq![row(8), row(9)], Some(0))
            &&& spec_reselected(before, 4, seq![row(3), row(4)], Some(0))
            &&& spec_reselected(before, 0, Seq::empty(), None)
        }),
{
    reveal_with_fuel(spec_kept_from, 5);
    reveal_with_fuel(spec_kept_before, 5);
}

/// IB-12 in values, the rows of one room: its heading, a message, "more" and
/// "older" are four rows and no two are one. The selection on "more" stays
/// there when messages come in above it, goes on to "older" when it leaves,
/// and back to the message where that has left too.
pub proof fn lemma_ib12_the_rows_of_a_room(ana: AcctRef)
    ensures
        ({
            let room = Row::Room { account: ana, room: 1 };
            let note = Row::Note { event: 1 };
            let more = Row::More { account: ana, room: 1 };
            let older = Row::Older { account: ana, room: 1 };
            let before = seq![room, note, more, older];
            &&& spec_reselected(before, 2, seq![room, Row::Note { event: 2 }, note, more], Some(3))
            &&& spec_reselected(before, 2, seq![room, note, older], Some(2))
            &&& spec_reselected(before, 2, seq![room, note], Some(1))
            &&& spec_reselected(before, 3, seq![room, note, more], Some(2))
        }),
{
    let room = Row::Room { account: ana, room: 1 };
    let note = Row::Note { event: 1 };
    let more = Row::More { account: ana, room: 1 };
    let older = Row::Older { account: ana, room: 1 };
    reveal_with_fuel(spec_kept_from, 3);
    reveal_with_fuel(spec_kept_before, 4);
    assert(seq![room, Row::Note { event: 2 }, note, more][3] == more);
    assert(seq![room, note, older][2] == older);
    assert(seq![room, note][1] == note);
    assert(seq![room, note, more][2] == more);
}

/// IB-12 in values, the folded line of the bans, which is one row, also where
/// its count has changed, and no room's. Below a room stands the line, open, with
/// two rooms under it. When it is folded while the selection is on either, or
/// the first of them leaves with the second, the selection goes to the line;
/// when only the first leaves, to the second; and when the line leaves with
/// both, to the room before it.
pub proof fn lemma_ib12_the_line_of_bans(ana: AcctRef)
    ensures
        ({
            let of = |room: u64| Row::Room { account: ana, room };
            let before = seq![of(1), Row::Bans, of(2), of(3)];
            &&& spec_reselected(before, 1, seq![of(4), of(1), Row::Bans, of(3)], Some(2))
            &&& spec_reselected(before, 2, seq![of(1), Row::Bans], Some(1))
            &&& spec_reselected(before, 3, seq![of(1), Row::Bans], Some(1))
            &&& spec_reselected(before, 2, seq![of(1), Row::Bans, of(3)], Some(2))
            &&& spec_reselected(before, 1, seq![of(1)], Some(0))
        }),
{
    let of = |room: u64| Row::Room { account: ana, room };
    let before = seq![of(1), Row::Bans, of(2), of(3)];
    reveal_with_fuel(spec_kept_from, 4);
    reveal_with_fuel(spec_kept_before, 4);
    assert(seq![of(4), of(1), Row::Bans, of(3)][2] == before[1]);
    assert(seq![of(1), Row::Bans][1] == before[1]);
    assert(seq![of(1), Row::Bans, of(3)][2] == before[3]);
    assert(seq![of(1)][0] == before[0]);
}

/// IB-12 in values, who asks to join, by the profile's numbers for room and
/// person: 5 and 6 ask to join room 1, and 5 room 2 too. Whoever is answered
/// gives way to the next, also in another room; the last to the one before; a
/// row stays selected when others come above it or the rooms change places; and
/// one person in two rooms is two rows. A room's own line is none of them, also
/// where its key is the room's number.
pub proof fn lemma_ib12_the_rows_of_requests(ana: AcctRef)
    ensures
        ({
            let of = |room: u64, user: u64| Row::Request { room, user };
            let before = seq![of(1, 5), of(1, 6), of(2, 5)];
            let line = Row::Room { account: ana, room: 1 };
            &&& spec_reselected(before, 0, seq![before[2], before[1]], Some(1))
            &&& spec_reselected(before, 1, seq![before[0], before[2]], Some(1))
            &&& spec_reselected(before, 2, seq![before[0], before[1]], Some(1))
            &&& spec_reselected(before, 0, seq![of(1, 7), before[2], before[0]], Some(2))
            &&& spec_reselected(before, 0, seq![line, before[2]], Some(1))
        }),
{
    reveal_with_fuel(spec_kept_from, 4);
    reveal_with_fuel(spec_kept_before, 4);
}

/// IB-12 in values, the account that answers changes: room 1, which has 5 and 6,
/// with its line above them and "more" below, stands under another account
/// afterwards, for which the room and its two lines have another key. The
/// selection stays on the person. From the line it goes to the first person, and
/// from "more" to the last, since both are the account's own.
pub proof fn lemma_ib12_the_person_stays(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rows = |account: AcctRef, room: u64|
                seq![
                    Row::Room { account, room },
                    Row::Request { room: 1, user: 5 },
                    Row::Request { room: 1, user: 6 },
                    Row::More { account, room },
                ];
            &&& spec_reselected(rows(ana, 3), 1, rows(ben, 8), Some(1))
            &&& spec_reselected(rows(ana, 3), 2, rows(ben, 8), Some(2))
            &&& spec_reselected(rows(ana, 3), 0, rows(ben, 8), Some(1))
            &&& spec_reselected(rows(ana, 3), 3, rows(ben, 8), Some(2))
        }),
{
    reveal_with_fuel(spec_kept_from, 3);
    reveal_with_fuel(spec_kept_before, 3);
}

/// IB-20 in values: a room with one message, one with five messages listed and
/// seven more, one of which only older messages may wait, and one with five and
/// perhaps older ones make 18.
pub proof fn lemma_ib20_in_values(none: Vec<usize>, one: Vec<usize>, five: Vec<usize>)
    requires
        none@.len() == 0,
        one@.len() == 1,
        five@.len() == 5,
    ensures
        ({
            let of = |room: usize, notes: Vec<usize>, more: usize, further: bool|
                Group {
                    room,
                    unread: true,
                    mention: further,
                    mentions: 0,
                    notes,
                    more,
                    further,
                    opens: None,
                };
            let groups = seq![
                of(3, one, 0, false),
                of(0, five, 7, false),
                of(8, none, 0, true),
                of(2, five, 0, true),
            ];
            &&& spec_waiting(groups, 4) == 18
            &&& spec_waiting(groups, 3) == 13
            &&& spec_waiting(groups, 1) == 1
            &&& spec_waiting(Seq::empty(), 0) == 0
        }),
{
    reveal_with_fuel(spec_waiting, 5);
}

/// IB-24 in values, the button: seven messages, one of them a mention, and two
/// invitations make nine; a third tab with four more makes 13; and no tab is
/// nothing.
pub proof fn lemma_ib24_the_button_in_values()
    ensures
        ({
            let of = |count: usize, mention: bool| Waiting { count, mention };
            &&& spec_sum(seq![of(7, true), of(2, false)], 2) == 9
            &&& spec_sum(seq![of(7, true), of(2, false), of(4, false)], 3) == 13
            &&& spec_sum(seq![of(0, false), of(2, false)], 2) == 2
            &&& spec_sum(Seq::empty(), 0) == 0
        }),
{
    reveal_with_fuel(spec_sum, 4);
}

/// IB-32 in values: 700 who ask to join one room, of whom 500 are listed, one
/// in another and three in a third make 704, whatever order the rooms have; a
/// room nobody asks to join adds nothing; and no room is nothing.
pub proof fn lemma_ib32_in_values()
    ensures
        spec_asking(seq![700usize, 1, 3], 3) == 704,
        spec_asking(seq![3usize, 700, 1], 3) == 704,
        spec_asking(seq![0usize, 1], 2) == 1,
        spec_asking(Seq::empty(), 0) == 0,
{
    reveal_with_fuel(spec_asking, 4);
}

/// IB-33. No other account meets the contract of [`who_answers`].
pub proof fn lemma_ib33_one_answer(may: Seq<Answers>, one: Option<usize>, other: Option<usize>)
    requires
        spec_answers(may, one),
        spec_answers(may, other),
    ensures
        one == other,
{
    if let (Some(p), Some(q)) = (one, other) {
        assert(spec_ways(may[p as int]) == spec_ways(may[q as int]));
    }
}

/// IB-33. An account that comes last in the order takes a room's requests over
/// from the one that has them, or they stay there. It never does where it is off
/// and that one is not, and always the other way round. Where that does not tell
/// them apart, it never does where that one may do all that it may, and always
/// where it may do that and more.
pub proof fn lemma_ib33_who_takes_over(
    may: Seq<Answers>,
    held: usize,
    new: Answers,
    next: Option<usize>,
)
    requires
        spec_answers(may, Some(held)),
        spec_answers(may.push(new), next),
    ensures
        next is Some,
        next->0 == held || next->0 == may.len(),
        new.off && !may[held as int].off ==> next == Some(held),
        !new.off && may[held as int].off ==> next->0 == may.len(),
        new.off == may[held as int].off && (new.lets_in ==> may[held as int].lets_in) && (
        new.turns_down ==> may[held as int].turns_down) && (new.bans ==> may[held as int].bans)
            ==> next == Some(held),
        new.off == may[held as int].off && new != may[held as int] && (may[held as int].lets_in
            ==> new.lets_in) && (may[held as int].turns_down ==> new.turns_down) && (
        may[held as int].bans ==> new.bans) ==> next->0 == may.len(),
{
    let all = may.push(new);
    assert(all[may.len() as int] == new);
    assert(all[held as int] == may[held as int]);
}

/// IB-33. Where every account is off, the requests stand under the one that
/// would have them were none of them off.
pub proof fn lemma_ib33_all_off_as_none_off(off: Seq<Answers>, on: Seq<Answers>, who: Option<usize>)
    requires
        off.len() == on.len(),
        forall|q: int|
            #![trigger off[q]]
            #![trigger on[q]]
            0 <= q < off.len() ==> off[q].off && on[q] == (Answers { off: false, ..off[q] }),
    ensures
        spec_answers(off, who) <==> spec_answers(on, who),
{
}

/// IB-33 in values: a moderator, who may let in, turn down and ban, has a room's
/// requests before a member who may only let people in, whichever stands first;
/// so has one who may turn down and ban, or let in and turn down, before one who
/// may only do one thing, a ban too; of two moderators the first; and one who
/// may do nothing has them where there is nobody else. A moderator whose account
/// is off gives way to a member whose account is not, and to another moderator;
/// where both are off, the moderator has them again, and one alone keeps them.
pub proof fn lemma_ib33_in_values()
    ensures
        ({
            let of = |lets_in: bool, turns_down: bool, bans: bool|
                Answers { lets_in, turns_down, bans, off: false };
            let moderator = of(true, true, true);
            let member = of(true, false, false);
            let nobody = of(false, false, false);
            let moderator_off = Answers { off: true, ..moderator };
            let member_off = Answers { off: true, ..member };
            &&& spec_answers(seq![member, moderator], Some(1))
            &&& spec_answers(seq![moderator, member], Some(0))
            &&& spec_answers(seq![member, of(false, true, true)], Some(1))
            &&& spec_answers(seq![of(false, false, true), of(true, true, false)], Some(1))
            &&& spec_answers(seq![member, of(false, false, true)], Some(0))
            &&& spec_answers(seq![member, moderator, member, moderator], Some(1))
            &&& spec_answers(seq![nobody, member], Some(1))
            &&& spec_answers(seq![nobody], Some(0))
            &&& spec_answers(Seq::empty(), None)
            &&& spec_answers(seq![moderator_off, member], Some(1))
            &&& spec_answers(seq![member, moderator_off], Some(0))
            &&& spec_answers(seq![moderator_off, member, moderator], Some(2))
            &&& spec_answers(seq![member_off, moderator_off], Some(1))
            &&& spec_answers(seq![moderator_off, member_off, moderator_off], Some(0))
            &&& spec_answers(seq![moderator_off], Some(0))
        }),
{
}

/// IB-34. After the first turn of a run nothing but the turn before counts: a
/// press is taken exactly where the user had just moved the selection by hand,
/// or 700 ms or more after that turn, whatever it was.
pub proof fn lemma_ib34_the_turn_before_counts(from: Option<u64>, run: Seq<(Settle, u64)>, i: int)
    requires
        0 < i < run.len(),
    ensures
        spec_taken_at(from, run, i) <==> run[i].0 == Settle::Pressed && (run[i - 1].0
            == Settle::Chosen || run[i].1 >= run[i - 1].1 + 700),
{
}

/// IB-34. A key that is held, or pressed again and again, gets through at most
/// once, and not at all after the rows moved. Of any run in which the user
/// chooses no row by hand and each press comes less than 700 ms after the turn
/// before, a press or a move of the rows, however many there are and whenever
/// the rows move, no turn after the first is taken. The first is taken only if
/// it is itself a press that was due. The next press after the run is taken
/// exactly where it comes 700 ms or more after the last turn.
pub proof fn lemma_ib34_a_held_key_gets_through_once(from: Option<u64>, run: Seq<(Settle, u64)>)
    requires
        run.len() > 0,
        run[0].0 != Settle::Chosen,
        forall|i: int|
            0 < i < run.len() ==> (#[trigger] run[i]).0 != Settle::Chosen && (run[i].0
                == Settle::Pressed ==> run[i].1 < run[i - 1].1 + 700),
    ensures
        forall|i: int| 0 < i < run.len() ==> !#[trigger] spec_taken_at(from, run, i),
        run[0].0 == Settle::Moved ==> !spec_taken_at(from, run, 0),
        run[0].0 == Settle::Pressed ==> (spec_taken_at(from, run, 0) <==> from is None || run[0].1
            >= from->0 + 700),
        forall|next: u64|
            (#[trigger] spec_settles(spec_settled(from, run, run.len()), Settle::Pressed, next)).1
                <==> next >= run.last().1 + 700,
{
    assert forall|i: int| 0 < i < run.len() implies !#[trigger] spec_taken_at(from, run, i) by {
        lemma_ib34_the_turn_before_counts(from, run, i);
    }
}

/// IB-34 in values, over one run that nothing holds back in the beginning, with
/// the times in milliseconds. A press at 1000 is taken. The person goes at 1010,
/// so the second half of a double click at 1200 is not. A stranger asks at 1890
/// and stands on top: a press at 1900, 700 ms after the one before, is not taken,
/// nor is one 699 ms later, and one 700 ms after that is. The key is still held
/// at 3310, before any row has moved: not taken. The user chooses a row at 3311,
/// and a press in that millisecond is taken.
pub proof fn lemma_ib34_in_values()
    ensures
        ({
            let run = seq![
                (Settle::Pressed, 1000u64),
                (Settle::Moved, 1010),
                (Settle::Pressed, 1200),
                (Settle::Moved, 1890),
                (Settle::Pressed, 1900),
                (Settle::Pressed, 2599),
                (Settle::Pressed, 3299),
                (Settle::Pressed, 3310),
                (Settle::Chosen, 3311),
                (Settle::Pressed, 3311),
            ];
            &&& spec_taken_at(None, run, 0)
            &&& !spec_taken_at(None, run, 1)
            &&& !spec_taken_at(None, run, 2)
            &&& !spec_taken_at(None, run, 3)
            &&& !spec_taken_at(None, run, 4)
            &&& !spec_taken_at(None, run, 5)
            &&& spec_taken_at(None, run, 6)
            &&& !spec_taken_at(None, run, 7)
            &&& !spec_taken_at(None, run, 8)
            &&& spec_taken_at(None, run, 9)
        }),
{
    reveal_with_fuel(spec_settled, 10);
}

} // verus!
