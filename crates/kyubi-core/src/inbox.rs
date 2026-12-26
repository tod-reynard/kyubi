// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The inbox: the messages that would have notified, by room, on one tab, and
//! the invitations on another, over every account of a window's profile (D430,
//! D431, D433, D437), with the rooms an account was put out of (D438) and those
//! it was banned from without ever having been in them (D439).
//!
//! Component 110 of [verification.md](../../../docs/verification.md),
//! properties IB-1 to IB-31. The shell keeps the messages in memory and hands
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
//!   ([`invites_waiting`]), and what the status bar's button makes of the tabs
//!   ([`waiting_in_all`]);
//! - which rooms "Mark all read" covers ([`to_mark`]) and which unread room
//!   is next ([`next_unread`]);
//! - where the selection stands once the rows have changed ([`reselect`]);
//! - after a start, which rooms are looked through for messages that wait,
//!   how far, what is unread there, and when a room no longer says that older
//!   messages may wait ([`look`], D434);
//! - which change of an account's own membership is told as a removal or a ban,
//!   what the list of these holds, what a panel of the room says of it, and
//!   what the homeserver is asked after connecting ([`removal`], D438);
//! - which bans are listed quietly instead, and which of these the folded line
//!   at the end of the Notifications tab covers ([`other_bans`], D439).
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

pub mod look;

pub mod other_bans;

pub mod removal;

mod scan;

mod sorting;

/// IB-1. Whether the inbox lists an event: the notification decision (NT-1 to
/// NT-9) would show it as a new notification, were `notifications.enabled` on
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
/// the room the receipt is for.
pub closed spec fn spec_covered(
    note: Note,
    account: AcctRef,
    room: u64,
    receipt: Receipt,
    at: u64,
) -> bool {
    &&& note.account == account && note.room == room
    &&& note.at <= at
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
    room.unread > 0 || room.notifying > 0 || room.mentions > 0
}

/// IB-4. Whether a message is one that its room is set to notify of: a muted
/// room does so of nothing, and one that is set to mentions alone of what is
/// loud.
pub closed spec fn spec_notifies(room: InboxRoom, note: Note) -> bool {
    !room.silenced && (note.loud || !room.mentions_only)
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

/// IB-6. Whether the room at place `r` may hold older unread messages that
/// were not looked for: the shell says that it was not looked through, and it
/// is no invitation.
pub closed spec fn spec_further(rooms: Seq<InboxRoom>, r: int) -> bool {
    !rooms[r].invited && rooms[r].further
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
/// unread message of it is one, or one is counted and may be among the older
/// ones; whatever the filter.
pub closed spec fn spec_room_mention(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    spec_further(rooms, r) && rooms[r].mentions > 0 || exists|i: int| #[trigger]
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
/// a message or for older messages that were not looked for, which an invited
/// room has none of, and only where neither its account nor the room itself is
/// muted.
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
    &&& filter is Invites || !room.muted && !room.silenced
    &&& match filter {
        Filter::All => some || spec_further(rooms, r),
        Filter::Mentions => some || spec_further(rooms, r),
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

/// IB-10. Whether the room at place `r` can be the next unread one: it is the
/// place that counts for its room, it is not muted, no invitation and not the
/// focused one, and its account counts something unread in it, notifying or
/// not, or a message of it is unread. It need not have a group, and a room that
/// was merely not looked through is none.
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
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
}

/// IB-10. Whether a mention waits in the room at place `r`: its account counts
/// one, or an unread message of it is one.
pub closed spec fn spec_calls(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    rooms[r].mentions > 0 || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && notes[i].mention
}

/// IB-10. The later of the own time of the room at place `r` and the times of
/// its unread messages among the first `n`.
pub closed spec fn spec_unread_time(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int, n: nat) -> u64
    decreases n,
{
    if n == 0 || n > notes.len() {
        rooms[r].at
    } else {
        let before = spec_unread_time(rooms, notes, r, (n - 1) as nat);
        if spec_of_room(rooms, notes, r, n - 1) && spec_unread(rooms, notes, n - 1) && notes[n
            - 1].at > before {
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

/// IB-11. The filters, in the order the head of the Notifications tab shows
/// them. `Invites` is none of them.
pub closed spec fn spec_filters() -> Seq<Filter> {
    seq![Filter::All, Filter::Mentions, Filter::Direct, Filter::Threads]
}

/// IB-23. The tabs, in the order they are shown. A new tab goes in here at its
/// place, and [`spec_turned`] then says of it what it says of these.
pub closed spec fn spec_tabs() -> Seq<Tab> {
    seq![Tab::Notifications, Tab::Invites]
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
/// itself; a filter by name brings its tab with it; and the steps through the
/// filters and "Show read" are the Notifications tab's own.
pub closed spec fn spec_turned(view: View, turn: Turn) -> View {
    let filters = view.tab is Notifications;
    match turn {
        Turn::Tab(tab) => View { tab, ..view },
        Turn::NextTab => View { tab: spec_stepped(spec_tabs(), view.tab, false), ..view },
        Turn::PrevTab => View { tab: spec_stepped(spec_tabs(), view.tab, true), ..view },
        Turn::Filter(filter) => if filter is Invites {
            View { tab: Tab::Invites, ..view }
        } else {
            View { tab: Tab::Notifications, filter, ..view }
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
        Turn::ShowRead => if filters {
            View { show_read: !view.show_read, ..view }
        } else {
            view
        },
    }
}

/// IB-25. The filter and "Show read" that the list of a view is made with.
pub closed spec fn spec_listed_by(view: View) -> (Filter, bool) {
    match view.tab {
        Tab::Notifications => (view.filter, view.show_read),
        Tab::Invites => (Filter::Invites, false),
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

/// IB-20. What the first `n` groups count for on the Notifications tab: each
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
    /// thread that `threads.notify` lets through.
    pub loud: bool,
    /// The root of the thread it is a reply in, interned as events are;
    /// `None` for a message that is no thread reply.
    pub thread: Option<u64>,
    /// Its time, in milliseconds.
    pub at: u64,
    /// Whether the user is done with it: a read receipt covers it.
    pub done: bool,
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
    pub silenced: bool,
    /// Whether the room is set to notify of mentions alone, by its level
    /// (`Mentions` or `Quiet`). What is held of it and is not [`Note::loud`] is
    /// then out of the inbox, read or not.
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
    /// The unread messages that notify at the room's level, as
    /// [`crate::levels::notifying`] has them; while that is not known, the events
    /// that notify by the account's push rules, which can exceed `unread`, since
    /// an edit can be one.
    pub notifying: u64,
    /// The unread mentions, counted as `unread` is.
    pub mentions: u64,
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

/// A tab of the inbox (D437).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The messages that would have notified, under one of the head's filters.
    Notifications,
    /// The invitations: the groups under [`Filter::Invites`].
    Invites,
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
    /// the Notifications tab does not offer it, and no other filter lists an
    /// invitation.
    Invites,
}

/// What the inbox shows: its tab, and what the Notifications tab stands at,
/// which it keeps while another tab is shown (D437).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct View {
    /// The tab that is shown.
    pub tab: Tab,
    /// The filter of the Notifications tab. Never [`Filter::Invites`], as long
    /// as [`turned`] alone changes it.
    pub filter: Filter,
    /// Whether the Notifications tab lists the read messages too.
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
    /// This filter, on the Notifications tab. [`Filter::Invites`] is none of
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
    /// Whether one of these is a mention, or, where older ones may be unread,
    /// one is counted.
    pub mention: bool,
    /// How many unread mentions are held of the room that the filter lets
    /// through, listed or not: the number beside `@`.
    pub mentions: usize,
    /// The messages listed, as places in the messages given, in their order.
    pub notes: Vec<usize>,
    /// How many more the filter wants: the number of the row "N more".
    pub more: usize,
    /// Whether older messages may be unread that were not looked for: whether
    /// the row "Look for older unread messages" stands under the room.
    pub further: bool,
    /// The message the heading opens, as a place in the messages given: the
    /// first unread mention, listed or not, or else the first message.
    pub opens: Option<usize>,
}

/// What a tab of the inbox says, or the button in the status bar for them all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// How many wait: unread messages on the Notifications tab, invitations on
    /// the Invites tab.
    pub count: usize,
    /// Whether an unread mention is among them. An invitation is none.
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
    /// The row that shows a room's further messages, or five again.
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
}

/// Decides whether the inbox lists an event one account received. `settings`
/// holds the settings resolved for the event's (account, room), and `own` the
/// users of the profile's local accounts, as
/// [`decide_notification`](crate::notify::decide_notification) takes them.
///
/// - IB-1: what that decision would show, were `notifications.enabled` on and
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
    note.room == room && note.at <= at && note.account.same(account) && match receipt {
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
/// outside every thread, or all where it names neither.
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
                    && notes@[i].room == room && notes@[i].at <= at
                &&& notes@[i].account == account && notes@[i].room == room && notes@[i].at <= at
                    ==> match (receipt, notes@[i].thread) {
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
/// does not notify of. Neither another message nor what the account counts in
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
                &&& room.silenced ==> read
                &&& !room.silenced && note.loud ==> !read
                &&& !room.silenced && !room.mentions_only ==> !read
                &&& !note.loud && room.mentions_only ==> read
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
///   under every other filter none of these and none that is muted.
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
                &&& room.mentions_only ==> notes@[i].loud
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
                    &&& !room.mentions_only || note.loud
                    &&& show_read || !note.done
                    &&& filter is Mentions ==> note.mention
                    &&& filter is Threads ==> note.thread is Some
                }) ==> groups@[k].notes@.contains(i as usize) || groups@[k].more > 0
                    && groups@[k].notes@[4] < i
            },
        // IB-6. Unread by a message of the room that is not done, listed or
        // not, or by what was not looked for; and never by a count alone.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& group.further <==> room.further && !room.invited
                &&& group.unread <==> group.further || !room.invited && exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && !notes@[i].done && (notes@[i].loud
                        || !room.mentions_only)
                &&& group.mention <==> group.further && room.mentions > 0 || !room.invited
                    && exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && !notes@[i].done && notes@[i].mention && (
                    notes@[i].loud || !room.mentions_only)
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
                    &&& !room.mentions_only || note.loud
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
        // not looked for, of a room that is not muted.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& room.invited <==> filter is Invites
                &&& !room.invited ==> !room.muted && !room.silenced
                &&& !room.invited ==> group.notes@.len() > 0 || group.further
                &&& filter is Direct ==> room.direct
                &&& filter is Threads ==> group.notes@.len() > 0
                &&& !show_read && !room.invited ==> group.unread
            },
        // IB-7. No (account, room) has two groups.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() ==> rooms@[(#[trigger] groups@[j]).room as int].account
                != rooms@[(#[trigger] groups@[k]).room as int].account
                || rooms@[groups@[j].room as int].room != rooms@[groups@[k].room as int].room,
        // IB-7. No invitation is left out, also where its account or its room
        // is muted, and no room that was not looked through.
        forall|r: int|
            #![trigger rooms@[r]]
            0 <= r < rooms@.len() && spec_place_of(rooms@, rooms@[r].account, rooms@[r].room, r)
                && {
                let older = !rooms@[r].invited && rooms@[r].further && !rooms@[r].muted
                    && !rooms@[r].silenced;
                match filter {
                    Filter::All | Filter::Mentions => older,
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
                &&& !room.muted && !room.silenced && !room.invited
                &&& !room.mentions_only || note.loud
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

/// What the Notifications tab says, for the groups of [`inbox_groups`] under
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

/// What the inbox's button in the status bar says, for what each of the tabs
/// says ([`waiting`], [`invites_waiting`]), in any order.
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
        // on any one of them, and the two numbers together where there are two.
        answer.count == 0 <==> forall|k: int|
            0 <= k < tabs@.len() ==> (#[trigger] tabs@[k]).count == 0,
        forall|k: int| 0 <= k < tabs@.len() ==> answer.count >= (#[trigger] tabs@[k]).count,
        tabs@.len() == 2 && tabs@[0].count + tabs@[1].count <= usize::MAX ==> answer.count
            == tabs@[0].count + tabs@[1].count,
        tabs@.len() == 2 && tabs@[0].count + tabs@[1].count > usize::MAX ==> answer.count
            == usize::MAX,
        tabs@.len() == 2 ==> answer.mention == (tabs@[0].mention || tabs@[1].mention),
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
        if tabs@.len() == 2 {
            assert(spec_sum(tabs@, 0) == 0);
            assert(spec_sum(tabs@, 1) == tabs@[0].count);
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

/// The room to open next, as a place in `rooms`: an unread one of any account
/// that is not the focused one, whether or not the inbox lists it.
///
/// IB-10: a room can be next where its account counts anything unread in it,
/// notifying or not, or where a message held of it is unread, and it is not
/// muted, no invitation and not `focused`. That a room was not looked through
/// (`further`) alone does not make it next. Those where a mention waits go
/// first, then the latest, by the room's time and its unread messages', then
/// the one given first. None where there is none.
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
            &&& room.unread > 0 || room.notifying > 0 || room.mentions > 0 || exists|i: int|
                0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                    && notes@[i].room == room.room && !notes@[i].done && (notes@[i].loud
                    || !room.mentions_only)
        },
        // Nothing that its account counts is passed over: there is a next
        // room; a mention that is counted is passed over only for another;
        // and a later room only for a mention or a later message.
        forall|q: int|
            #![trigger rooms@[q]]
            0 <= q < rooms@.len() && spec_place_of(rooms@, rooms@[q].account, rooms@[q].room, q)
                && !rooms@[q].muted && !rooms@[q].silenced && !rooms@[q].invited && focused != Some(
                (rooms@[q].account, rooms@[q].room),
            ) && (rooms@[q].unread > 0 || rooms@[q].notifying > 0 || rooms@[q].mentions > 0) ==> {
                &&& next is Some
                &&& rooms@[q].mentions > 0 && rooms@[next->0 as int].mentions == 0 ==> exists|
                    i: int,
                |
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account
                        == rooms@[next->0 as int].account && notes@[i].room
                        == rooms@[next->0 as int].room && notes@[i].mention && !notes@[i].done
                &&& rooms@[next->0 as int].mentions > 0 || rooms@[next->0 as int].at >= rooms@[q].at
                    || exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account
                        == rooms@[next->0 as int].account && notes@[i].room
                        == rooms@[next->0 as int].room && !notes@[i].done && (notes@[i].mention
                        || notes@[i].at >= rooms@[q].at)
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
            let calls = room.mentions > 0 || held.mention;
            let sooner = next.is_none() || if calls == next_calls {
                held.time > next_time
            } else {
                calls
            };
            proof {
                assert(calls == spec_calls(rooms@, notes@, r as int));
                assert(spec_awaits(rooms@, notes@, focused, r as int) <==> room.unread > 0
                    || room.notifying > 0 || calls || held.some);
            }
            if (room.unread > 0 || room.notifying > 0 || calls || held.some) && sooner {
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
/// - IB-23: the tabs go round, `Notifications`, `Invites`, one step on or back.
///   A tab, by name or by a step, changes the tab alone.
/// - IB-11: the filters go round, `All`, `Mentions`, `Direct`, `Threads`. A
///   filter by name shows the Notifications tab with it, and `Invites` by name
///   the Invites tab. A step through the filters and "Show read" change the
///   Notifications tab, and nothing where another tab is shown.
pub fn turned(view: View, turn: Turn) -> (next: View)
    ensures
        next == spec_turned(view, turn),
        // IB-23. A tab by name, and the steps, one by one.
        turn matches Turn::Tab(tab) ==> next.tab == tab,
        turn is NextTab && view.tab is Notifications ==> next.tab is Invites,
        turn is NextTab && view.tab is Invites ==> next.tab is Notifications,
        turn is PrevTab && view.tab is Notifications ==> next.tab is Invites,
        turn is PrevTab && view.tab is Invites ==> next.tab is Notifications,
        // IB-11. A filter by name.
        turn matches Turn::Filter(filter) ==> if filter is Invites {
            next.tab is Invites && next.filter == view.filter
        } else {
            next.tab is Notifications && next.filter == filter
        },
        // IB-11. The steps through the filters, one by one.
        view.tab is Notifications && turn is NextFilter ==> match view.filter {
            Filter::All => next.filter is Mentions,
            Filter::Mentions => next.filter is Direct,
            Filter::Direct => next.filter is Threads,
            Filter::Threads => next.filter is All,
            Filter::Invites => next.filter is All,
        },
        view.tab is Notifications && turn is PrevFilter ==> match view.filter {
            Filter::All => next.filter is Threads,
            Filter::Threads => next.filter is Direct,
            Filter::Direct => next.filter is Mentions,
            Filter::Mentions => next.filter is All,
            Filter::Invites => next.filter is All,
        },
        // IB-11. On another tab they do nothing, and "Show read" neither.
        !(view.tab is Notifications) && (turn is NextFilter || turn is PrevFilter
            || turn is ShowRead) ==> next == view,
        // What each turn leaves alone.
        next.tab != view.tab ==> turn is Tab || turn is NextTab || turn is PrevTab
            || turn is Filter,
        next.filter != view.filter ==> next.tab is Notifications && (turn is Filter
            || turn is NextFilter || turn is PrevFilter),
        next.show_read != view.show_read <==> turn is ShowRead && view.tab is Notifications,
        // IB-11. No turn makes the Notifications tab stand at `Invites`.
        !(view.filter is Invites) ==> !(next.filter is Invites),
{
    proof {
        lemma_stepped_in_words(view);
    }
    let (tab, filter, show_read) = (view.tab, view.filter, view.show_read);
    let shown = matches!(tab, Tab::Notifications);
    match turn {
        Turn::Tab(tab) => View { tab, filter, show_read },
        // Of two tabs each step, on or back, leads to the other.
        Turn::NextTab | Turn::PrevTab => View {
            tab: match tab {
                Tab::Notifications => Tab::Invites,
                Tab::Invites => Tab::Notifications,
            },
            filter,
            show_read,
        },
        Turn::Filter(Filter::Invites) => View { tab: Tab::Invites, filter, show_read },
        Turn::Filter(filter) => View { tab: Tab::Notifications, filter, show_read },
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
        Turn::ShowRead if shown => View { tab, filter, show_read: !show_read },
        Turn::NextFilter | Turn::PrevFilter | Turn::ShowRead => view,
    }
}

/// What [`inbox_groups`] is to be asked for a view: the filter, and whether the
/// read messages are listed too.
///
/// IB-25: the Invites tab lists the invitations, and the Notifications tab what
/// its own filter and "Show read" say.
pub fn listed_by(view: View) -> (by: (Filter, bool))
    ensures
        by == spec_listed_by(view),
        view.tab is Invites ==> by.0 is Invites && !by.1,
        view.tab is Notifications ==> by.0 == view.filter && by.1 == view.show_read,
{
    match view.tab {
        Tab::Notifications => (view.filter, view.show_read),
        Tab::Invites => (Filter::Invites, false),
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
        (Row::Bans, Row::Bans) => true,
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
    ensures
        spec_room_unread(one, notes, r) == spec_room_unread(other, notes, r),
        one[r].mentions == other[r].mentions ==> spec_room_mention(one, notes, r)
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
        spec_counts(rooms[n]) || spec_some_unread(rooms[n], notes, false),
{
    lemma_some_unread(rooms, notes, n, false);
}

/// What the next room `n` has before another that its account counts something
/// in, in literal terms (IB-10).
spec fn spec_goes_first(rooms: Seq<InboxRoom>, notes: Seq<Note>, n: int, q: int) -> bool {
    &&& rooms[q].mentions > 0 && rooms[n].mentions == 0 ==> exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[n].account && notes[i].room
            == rooms[n].room && notes[i].mention && !notes[i].done
    &&& rooms[n].mentions > 0 || rooms[n].at >= rooms[q].at || exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).account == rooms[n].account && notes[i].room
            == rooms[n].room && !notes[i].done && (notes[i].mention || notes[i].at >= rooms[q].at)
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
        if spec_calls(rooms, notes, n) && rooms[n].mentions == 0 {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, n, i) && spec_unread(rooms, notes, i)
                    && notes[i].mention;
            assert(notes[i].account == rooms[n].account);
        }
        if time >= rooms[q].at && time != rooms[n].at {
            let i = choose|i: int| #[trigger]
                spec_of_room(rooms, notes, n, i) && spec_unread(rooms, notes, i) && time
                    == notes[i].at;
            assert(notes[i].account == rooms[n].account);
        }
    }
}

/// IB-10, beside the inbox. A group under `All` without the read messages, not
/// the focused room, is passed over only for another where a message is listed
/// under it or its account counts something in its room, and one with a mention
/// only for another where one waits. A room that is there because it was not
/// looked through, and for nothing else, is never next.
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
    ensures
        groups[k].notes@.len() > 0 || spec_counts(rooms[groups[k].room as int]) ==> next is Some,
        groups[k].mention ==> next is Some && spec_calls(rooms, notes, next->0 as int),
        groups[k].notes@.len() == 0 && !spec_counts(rooms[groups[k].room as int]) ==> next != Some(
            groups[k].room,
        ),
{
    let r = groups[k].room as int;
    lemma_some_wanted(rooms, notes, Filter::All, false, r, notes.len());
    if groups[k].notes@.len() > 0 {
        let i = choose|i: int|
            0 <= i < notes.len() && #[trigger] spec_wanted(rooms, notes, Filter::All, false, r, i);
        assert(spec_of_room(rooms, notes, r, i));
        assert(spec_awaits(rooms, notes, focused, r));
    }
    if spec_counts(rooms[r]) || groups[k].mention {
        assert(spec_awaits(rooms, notes, focused, r));
    }
    if groups[k].notes@.len() == 0 && spec_awaits(rooms, notes, focused, r) && !spec_counts(
        rooms[r],
    ) {
        let i = choose|i: int| #[trigger]
            spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i);
        lemma_unread_at(rooms, notes, i, r);
        assert(spec_wanted(rooms, notes, Filter::All, false, r, i));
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
                    ==> time >= notes[i].at
            &&& time == rooms[r].at || exists|i: int|
                i < n && #[trigger] spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
                    && time == notes[i].at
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
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) ==> time
                    >= notes[i].at
            &&& time == rooms[r].at || exists|i: int| #[trigger]
                spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && time
                    == notes[i].at
        }),
{
    lemma_unread_time(rooms, notes, r, notes.len());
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
    assert(spec_tabs()[0] is Notifications && spec_tabs()[1] is Invites);
}

/// Where each step leads from the tab and from the filter of a view (IB-11,
/// IB-23).
proof fn lemma_stepped_in_words(view: View)
    ensures
        spec_stepped(spec_tabs(), view.tab, false) == if view.tab is Notifications {
            Tab::Invites
        } else {
            Tab::Notifications
        },
        spec_stepped(spec_tabs(), view.tab, true) == if view.tab is Notifications {
            Tab::Invites
        } else {
            Tab::Notifications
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
    assert(tabs[0] is Notifications && tabs[1] is Invites);
    assert(filters[0] is All && filters[1] is Mentions && filters[2] is Direct
        && filters[3] is Threads);
}

/// IB-11, IB-23. A step back undoes a step on, and a step on a step back,
/// through the tabs and through the filters, on either tab.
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
        spec_listed_by(spec_turned(view, Turn::Filter(filter))).0 == filter,
        spec_listed_by(spec_turned(view, Turn::Filter(filter))).1 == (view.show_read && !(
        filter is Invites)),
{
}

/// IB-25. What is listed under a tab is that tab's: invitations and nothing
/// else on the Invites tab, and none on the Notifications tab.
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
        spec_inbox(rooms, notes, spec_listed_by(view).0, spec_listed_by(view).1, groups),
        0 <= k < groups.len(),
    ensures
        groups[k].room < rooms.len(),
        rooms[groups[k].room as int].invited <==> view.tab is Invites,
{
    let by = spec_listed_by(view);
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
        notifying: unread,
        mentions: 0,
        at,
    }
}

/// A message without marks, for the examples below.
pub closed spec fn spec_said(event: u64, account: AcctRef, room: u64, at: u64) -> Note {
    Note { event, account, room, mention: false, loud: false, thread: None, at, done: false }
}

/// The rooms of the example: a direct room with two unread messages; one with
/// an unread mention; the direct room's number under another account, all
/// read; an invitation; a muted room; a read one; the direct room again; one
/// that is set to mentions alone, with four messages that do not notify; and
/// one that was not looked through, with three unread ones.
pub closed spec fn spec_example_rooms(ana: AcctRef, ben: AcctRef) -> Seq<InboxRoom> {
    seq![
        InboxRoom { direct: true, ..spec_plain(ana, 1, 2, 40) },
        InboxRoom { mentions: 1, ..spec_plain(ana, 2, 1, 30) },
        spec_plain(ben, 1, 0, 20),
        InboxRoom { invited: true, ..spec_plain(ben, 3, 0, 10) },
        InboxRoom { muted: true, ..spec_plain(ana, 4, 9, 70) },
        spec_plain(ana, 5, 0, 5),
        spec_plain(ana, 1, 0, 90),
        InboxRoom { mentions_only: true, notifying: 0, ..spec_plain(ben, 6, 4, 80) },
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
/// messages of it are unread, and the same older ones may be. What reads a
/// message is a receipt that covers it (IB-3).
pub proof fn lemma_ib4_the_counts_have_no_say(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    r: int,
    i: int,
    unread: u64,
    notifying: u64,
    mentions: u64,
)
    requires
        0 <= r < rooms.len(),
    ensures
        ({
            let counted = rooms.update(r, InboxRoom { unread, notifying, mentions, ..rooms[r] });
            &&& spec_unread(counted, notes, i) == spec_unread(rooms, notes, i)
            &&& spec_room_unread(counted, notes, r) == spec_room_unread(rooms, notes, r)
        }),
{
    let counted = rooms.update(r, InboxRoom { unread, notifying, mentions, ..rooms[r] });
    assert(spec_same_homes(rooms, counted));
    lemma_same_unread(rooms, counted, notes, i);
    lemma_same_marks(rooms, counted, notes, r);
}

/// IB-4 and IB-5 in values, a room set to mentions alone, with an ordinary
/// message, a mention, two replies in a thread of which `threads.notify` lets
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
/// looked through is unread though nothing is counted in it.
pub proof fn lemma_ib6_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            let counted = InboxRoom { mentions: 1, ..spec_plain(ana, 1, 1, 10) };
            let unlooked = InboxRoom { further: true, ..counted };
            let uncounted = InboxRoom { further: true, ..spec_plain(ana, 1, 0, 10) };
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
            &&& spec_room_unread(seq![uncounted], Seq::empty(), 0)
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
/// the read room alone. The room that was not looked through is there under
/// `Mentions` too, since one may be among what was not looked for. The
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
            &&& spec_grouped(rooms, notes, Filter::Mentions, true, r) <==> r == 1 || r == 8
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
            let rooms = seq![InboxRoom { further: true, mentions: 9, ..spec_plain(ana, 1, 9, 10) }];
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
    let rooms = seq![InboxRoom { further: true, mentions: 9, ..spec_plain(ana, 1, 9, 10) }];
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

} // verus!
