// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The inbox: the unread rooms and the messages that notified, over every
//! account of a window's profile (D430, D431).
//!
//! Component 110 of [verification.md](../../../docs/verification.md),
//! properties IB-1 to IB-13. The shell keeps the messages in memory and hands
//! them over with the rooms of the accounts' room lists; the core decides:
//!
//! - whether a message is listed at all ([`listed`]) and what the list holds
//!   once it is ([`note_added`], [`note_done`], [`room_done`]);
//! - whether a message counts as read ([`note_read`]);
//! - the groups under a filter, their messages and their order
//!   ([`inbox_groups`]), and the filter after a step ([`next_filter`]);
//! - which rooms "Mark all read" covers ([`to_mark`]) and which unread room
//!   is next ([`next_unread`]);
//! - where the selection stands once the rows have changed ([`reselect`]).
//!
//! Accounts, rooms and events are interned keys, as [`crate::notify`] has
//! them: an event is one number for the whole profile, and a room is one only
//! together with its account.
use crate::layout::AcctRef;
use crate::notify::{EventFacts, NotifySettings};
#[cfg(verus_only)]
use crate::notify::{EventModel, spec_notify};
use vstd::prelude::*;

verus! {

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

/// IB-2. Whether the list holds a message of the event, whichever account it
/// is under.
pub closed spec fn spec_held(notes: Seq<Note>, event: u64) -> bool {
    exists|i: int| 0 <= i < notes.len() && (#[trigger] notes[i]).event == event
}

/// IB-2. The list once `new` arrived: as it was where it holds the event, and
/// otherwise `new` before it, cut to the newest `MAX_NOTES`.
pub closed spec fn spec_added(notes: Seq<Note>, new: Note) -> Seq<Note> {
    let all = seq![new] + notes;
    if spec_held(notes, new.event) {
        notes
    } else if all.len() <= MAX_NOTES {
        all
    } else {
        all.take(MAX_NOTES as int)
    }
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

/// IB-4. How many of the first `n` messages are of this room of this account
/// and no thread replies, done or not.
pub closed spec fn spec_newer(notes: Seq<Note>, account: AcctRef, room: u64, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > notes.len() {
        0
    } else {
        let before = spec_newer(notes, account, room, (n - 1) as nat);
        let note = notes[n - 1];
        if note.account == account && note.room == room && !note.thread {
            before + 1
        } else {
            before
        }
    }
}

/// IB-4. Whether the message at place `i` is unread: it is not done, its room
/// is in `rooms`, and it is a thread reply or has fewer newer messages of its
/// room, thread replies left out, than the room has unread ones.
pub closed spec fn spec_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int) -> bool {
    &&& 0 <= i < notes.len()
    &&& !notes[i].done
    &&& exists|r: int| #[trigger]
        spec_place_of(rooms, notes[i].account, notes[i].room, r) && (notes[i].thread || spec_newer(
            notes,
            notes[i].account,
            notes[i].room,
            i as nat,
        ) < rooms[r].unread)
}

/// IB-5. Whether the message at place `i` is of the room at place `r`, as the
/// inbox has it: an invited room has no messages.
pub closed spec fn spec_of_room(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int, i: int) -> bool {
    &&& 0 <= i < notes.len()
    &&& !rooms[r].invited
    &&& notes[i].account == rooms[r].account && notes[i].room == rooms[r].room
}

/// IB-5. Whether the filter and "Show read" let a message of the room at
/// place `r` be listed.
pub closed spec fn spec_wanted(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
    i: int,
) -> bool {
    &&& spec_of_room(rooms, notes, r, i)
    &&& show_read || spec_unread(rooms, notes, i)
    &&& filter is Mentions ==> notes[i].mention
    &&& filter is Threads ==> notes[i].thread
}

/// IB-5. The first `GROUP_NOTES` wanted messages of the room at place `r`
/// among the first `n`, in the list's order.
pub closed spec fn spec_notes_upto(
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
        let before = spec_notes_upto(rooms, notes, filter, show_read, r, (n - 1) as nat);
        if before.len() < GROUP_NOTES && spec_wanted(rooms, notes, filter, show_read, r, n - 1) {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// IB-5. The messages listed under the room at place `r`.
pub closed spec fn spec_notes(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    filter: Filter,
    show_read: bool,
    r: int,
) -> Seq<usize> {
    spec_notes_upto(rooms, notes, filter, show_read, r, notes.len())
}

/// IB-6. Whether the room at place `r` is unread: it is no invitation, and
/// its account counts an unread message or mention in it, or a message of it
/// is unread, whatever the filter.
pub closed spec fn spec_room_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    &&& !rooms[r].invited
    &&& rooms[r].unread > 0 || rooms[r].mentions > 0 || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i)
}

/// IB-6. Whether the room at place `r` has an unread mention: it is no
/// invitation, and its account counts one in it, or an unread message of it
/// is one, whatever the filter.
pub closed spec fn spec_room_mention(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    &&& !rooms[r].invited
    &&& rooms[r].mentions > 0 || exists|i: int| #[trigger]
        spec_of_room(rooms, notes, r, i) && spec_unread(rooms, notes, i) && notes[i].mention
}

/// IB-7. Whether the room at place `r` has a group: it is the place that
/// counts for its room, it is not muted, and the filter lists it.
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
    &&& !room.muted
    &&& match filter {
        Filter::All => room.invited || spec_room_unread(rooms, notes, r) || some,
        Filter::Mentions => !room.invited && (spec_room_mention(rooms, notes, r) || some),
        Filter::Direct => !room.invited && room.direct && (spec_room_unread(rooms, notes, r)
            || some),
        Filter::Threads => !room.invited && some,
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

/// IB-8. Which part of the inbox the room at place `r` stands in: the
/// invitations, the rooms with an unread mention, the other unread rooms, and
/// the rest.
pub closed spec fn spec_part(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> int {
    if rooms[r].invited {
        0
    } else if spec_room_mention(rooms, notes, r) {
        1
    } else if spec_room_unread(rooms, notes, r) {
        2
    } else {
        3
    }
}

/// IB-8. Whether the group of the room at place `p` stands before that of the
/// room at place `q`: by the part; in one part the later first, by the room's
/// own time and its listed messages'; and else as `rooms` has them.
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
    let time_p = spec_latest(notes, spec_notes(rooms, notes, filter, show_read, p), rooms[p].at);
    let time_q = spec_latest(notes, spec_notes(rooms, notes, filter, show_read, q), rooms[q].at);
    ||| part_p < part_q
    ||| part_p == part_q && time_p > time_q
    ||| part_p == part_q && time_p == time_q && p < q
}

/// IB-5 to IB-8. Whether `groups` is the inbox: each group is that of a room
/// that has one, with its marks and messages; every room that has one is
/// there; and each group stands before every later one.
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
            &&& groups[k].notes@ == spec_notes(rooms, notes, filter, show_read, r)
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

/// IB-10. Whether the room at place `r` can be the next unread one: it has a
/// group under `All` without the read messages, it is unread, and it is not
/// the focused one.
pub closed spec fn spec_awaits(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    r: int,
) -> bool {
    &&& spec_grouped(rooms, notes, Filter::All, false, r)
    &&& spec_room_unread(rooms, notes, r)
    &&& focused != Some((rooms[r].account, rooms[r].room))
}

/// IB-10. Whether `next` is the next unread room: of those that can be, the
/// one that stands before every other, and none where there is none.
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
                spec_awaits(rooms, notes, focused, q) && q != r ==> spec_before(
                    rooms,
                    notes,
                    Filter::All,
                    false,
                    r as int,
                    q,
                )
        },
        None => forall|q: int| !#[trigger] spec_awaits(rooms, notes, focused, q),
    }
}

/// IB-11. The filters, in the order the head shows them.
pub closed spec fn spec_filters() -> Seq<Filter> {
    seq![Filter::All, Filter::Mentions, Filter::Direct, Filter::Threads, Filter::Invites]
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

/// The most messages the inbox holds.
pub const MAX_NOTES: usize = 500;

/// The most messages one group lists.
pub const GROUP_NOTES: usize = 5;

/// One message the inbox holds. Lists of them are newest arrival first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// The event, as an identity interned for the profile.
    pub event: u64,
    /// The account it is listed under: the first that received it.
    pub account: AcctRef,
    /// The event's room as that account's interned key.
    pub room: u64,
    /// Whether the account's push rules highlight it.
    pub mention: bool,
    /// Whether it is a reply in a thread.
    pub thread: bool,
    /// Its time, in milliseconds.
    pub at: u64,
    /// Whether the user is done with it, whatever the room's counts say.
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
    /// Whether the inbox leaves it out.
    pub muted: bool,
    /// The unread messages the account counts in it, thread replies left out.
    pub unread: u64,
    /// The unread mentions the account counts in it.
    pub mentions: u64,
    /// The time of its latest activity, in milliseconds.
    pub at: u64,
}

/// What the inbox lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Everything.
    All,
    /// Mentions.
    Mentions,
    /// Direct rooms.
    Direct,
    /// Replies in threads.
    Threads,
    /// Invitations.
    Invites,
}

/// A room of the inbox and the messages listed under it.
#[derive(Clone, PartialEq, Eq)]
pub struct Group {
    /// The room, as a place in the rooms given.
    pub room: usize,
    /// Whether the room is unread.
    pub unread: bool,
    /// Whether the room has an unread mention.
    pub mention: bool,
    /// The messages listed, as places in the messages given, newest arrival
    /// first.
    pub notes: Vec<usize>,
}

/// A row of the inbox, as the selection follows it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// A group's own line.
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
        // IB-1. Exactly what the push rules flag, for an account that is not
        // muted, from nobody's own account unless those notify, and in a
        // thread only a mention or where the room's threads, or this one,
        // are followed.
        list <==> {
            &&& ev.push_notify
            &&& !settings.muted
            &&& settings.from_own_accounts || !own@.contains(ev.sender)
            &&& ev.thread matches Some(reply) ==> ev.push_highlight || reply.mode is All || (
            reply.mode is Subscribed && reply.subscription is Subscribed)
        },
{
    let _ = (ev, settings, own);
    false
}

/// The list once a message arrived.
///
/// IB-2: a list that holds the event already stays as it is, so the account
/// that received it first keeps it (NT-4). Otherwise the message goes first,
/// the others keep their order, and the oldest past [`MAX_NOTES`] go.
pub fn note_added(notes: Vec<Note>, new: Note) -> (list: Vec<Note>)
    ensures
        list@ == spec_added(notes@, new),
        // IB-2, in numbers.
        (exists|i: int| 0 <= i < notes@.len() && (#[trigger] notes@[i]).event == new.event)
            ==> list@ == notes@,
        (forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != new.event) ==> {
            &&& list@.len() == if notes@.len() < 500 {
                notes@.len() + 1
            } else {
                500
            }
            &&& list@[0] == new
            &&& forall|k: int| 1 <= k < list@.len() ==> #[trigger] list@[k] == notes@[k - 1]
        },
{
    let _ = new;
    notes
}

/// The list once the user is done with one message.
///
/// IB-3: the messages of the event are done, and nothing else changes.
pub fn note_done(notes: Vec<Note>, event: u64) -> (list: Vec<Note>)
    ensures
        list@ == notes@.map_values(|note: Note| spec_marked(note, note.event == event)),
        list@.len() == notes@.len(),
        forall|i: int|
            0 <= i < list@.len() ==> {
                &&& (#[trigger] list@[i]).done <==> notes@[i].done || notes@[i].event == event
                &&& Note { done: notes@[i].done, ..list@[i] } == notes@[i]
            },
{
    let _ = event;
    notes
}

/// The list once the user is done with a room of an account.
///
/// IB-3: every message of that room of that account is done, thread replies
/// too, and nothing else changes.
pub fn room_done(notes: Vec<Note>, account: AcctRef, room: u64) -> (list: Vec<Note>)
    ensures
        list@ == notes@.map_values(
            |note: Note| spec_marked(note, note.account == account && note.room == room),
        ),
        list@.len() == notes@.len(),
        forall|i: int|
            0 <= i < list@.len() ==> {
                &&& (#[trigger] list@[i]).done <==> notes@[i].done || (notes@[i].account == account
                    && notes@[i].room == room)
                &&& Note { done: notes@[i].done, ..list@[i] } == notes@[i]
            },
{
    let _ = (account, room);
    notes
}

/// Whether the message at place `at` counts as read.
///
/// IB-4: it is done; or its room is not in `rooms`; or it is no thread reply
/// and at least as many newer messages of its room, thread replies left out,
/// are held as the room has unread. A place that is no message's is read.
pub fn note_read(rooms: &[InboxRoom], notes: &[Note], at: usize) -> (read: bool)
    ensures
        read == !spec_unread(rooms@, notes@, at as int),
        // IB-4, where no count is needed.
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
                &&& notes@[at as int].thread ==> !read
                &&& !notes@[at as int].thread && rooms@[r].unread == 0 ==> read
                &&& at < rooms@[r].unread ==> !read
            },
{
    let _ = (rooms, notes, at);
    true
}

/// Decides the inbox's groups, the first to draw first, from the rooms of the
/// room lists and the messages held, newest arrival first.
///
/// - IB-5: a group lists the newest [`GROUP_NOTES`] messages of its room that
///   the filter and `show_read` want.
/// - IB-6: a group is unread, and has a mention, whatever the filter.
/// - IB-7: a room has at most one group, a muted one none, and the filter
///   says which of the others have one.
/// - IB-8: invitations, then rooms with an unread mention, then the other
///   unread rooms, then the rest; in each the latest first.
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
        // IB-5. At most five messages, each of the group's room, in the
        // list's order, and of the kind asked for.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                &&& (#[trigger] groups@[k]).room < rooms@.len()
                &&& groups@[k].notes@.len() <= 5
                &&& rooms@[groups@[k].room as int].invited ==> groups@[k].notes@.len() == 0
            },
        forall|k: int, a: int|
            0 <= k < groups@.len() && 0 <= a < (#[trigger] groups@[k]).notes@.len() ==> {
                let i = (#[trigger] groups@[k].notes@[a]) as int;
                &&& i < notes@.len()
                &&& notes@[i].account == rooms@[groups@[k].room as int].account
                &&& notes@[i].room == rooms@[groups@[k].room as int].room
                &&& a > 0 ==> groups@[k].notes@[a - 1] < i
                &&& !show_read ==> !notes@[i].done
                &&& filter is Mentions ==> notes@[i].mention
                &&& filter is Threads ==> notes@[i].thread
            },
        // IB-6. Unread by the account's counts, or by a thread reply that is
        // not done, which the counts leave out.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                &&& groups@[k].unread <==> !room.invited && (room.unread > 0 || room.mentions > 0
                    || exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && notes@[i].thread && !notes@[i].done)
                &&& groups@[k].mention ==> groups@[k].unread
                &&& room.mentions > 0 && !room.invited ==> groups@[k].mention
                &&& groups@[k].mention && room.mentions == 0 ==> exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && notes@[i].mention && !notes@[i].done
            },
        // IB-7. What a group is of, under each filter.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let group = #[trigger] groups@[k];
                let room = rooms@[group.room as int];
                &&& !room.muted
                &&& filter is Invites ==> room.invited
                &&& filter is Mentions || filter is Direct || filter is Threads ==> !room.invited
                &&& filter is Direct ==> room.direct
                &&& filter is Threads ==> group.notes@.len() > 0
                &&& filter is Mentions && !show_read ==> group.mention
                &&& !show_read ==> room.invited || group.unread
            },
        // IB-7. No (account, room) has two groups.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() ==> rooms@[(#[trigger] groups@[j]).room as int].account
                != rooms@[(#[trigger] groups@[k]).room as int].account
                || rooms@[groups@[j].room as int].room != rooms@[groups@[k].room as int].room,
        // IB-7. No room is left out that its account's own list says is
        // unread, or invited.
        forall|r: int|
            #![trigger rooms@[r]]
            0 <= r < rooms@.len() && spec_place_of(rooms@, rooms@[r].account, rooms@[r].room, r) && !rooms@[r].muted && (
            match filter {
                Filter::All => rooms@[r].invited || rooms@[r].unread > 0 || rooms@[r].mentions > 0,
                Filter::Mentions => !rooms@[r].invited && rooms@[r].mentions > 0,
                Filter::Direct => !rooms@[r].invited && rooms@[r].direct && rooms@[r].unread > 0,
                Filter::Threads => false,
                Filter::Invites => rooms@[r].invited,
            }) ==> exists|k: int| 0 <= k < groups@.len() && (#[trigger] groups@[k]).room == r,
        // IB-8. No invitation after a room, no mention after a room without
        // one, no unread room after a read one, and of invitations the
        // latest first.
        forall|j: int, k: int|
            0 <= j < k < groups@.len() ==> {
                let first = rooms@[(#[trigger] groups@[j]).room as int];
                let second = rooms@[(#[trigger] groups@[k]).room as int];
                &&& second.invited ==> first.invited && first.at >= second.at
                &&& groups@[k].mention ==> first.invited || groups@[j].mention
                &&& groups@[k].unread ==> first.invited || groups@[j].unread
            },
{
    let _ = (rooms, notes, filter, show_read);
    Vec::new()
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
    let _ = (rooms, groups);
    Vec::new()
}

/// The room to open next, as a place in `rooms`: the first unread one of any
/// account that is not the focused one.
///
/// IB-10: the first group of [`inbox_groups`] under [`Filter::All`] without
/// the read messages that is unread, no invitation, and not of `focused`;
/// none where there is none.
pub fn next_unread(rooms: &[InboxRoom], notes: &[Note], focused: Option<(AcctRef, u64)>) -> (next:
    Option<usize>)
    ensures
        spec_next_unread(rooms@, notes@, focused, next),
        // IB-10. Never a room that is muted, only invited to, or focused.
        next matches Some(r) ==> {
            &&& r < rooms@.len()
            &&& !rooms@[r as int].muted && !rooms@[r as int].invited
            &&& focused matches Some(at) ==> at.0 != rooms@[r as int].account || at.1
                != rooms@[r as int].room
        },
{
    let _ = (rooms, notes, focused);
    None
}

/// The filter after a step to the next one, or, `back`, to the one before.
///
/// IB-11: `All`, `Mentions`, `Direct`, `Threads`, `Invites`, and round.
pub fn next_filter(filter: Filter, back: bool) -> (next: Filter)
    ensures
        forall|at: int|
            0 <= at < 5 && #[trigger] spec_filters()[at] == filter ==> next
                == spec_filters()[if back {
                (at + 4) % 5
            } else {
                (at + 1) % 5
            }],
        // IB-11, step by step.
        !back && filter is All ==> next is Mentions,
        !back && filter is Mentions ==> next is Direct,
        !back && filter is Direct ==> next is Threads,
        !back && filter is Threads ==> next is Invites,
        !back && filter is Invites ==> next is All,
        back && filter is All ==> next is Invites,
        back && filter is Invites ==> next is Threads,
        back && filter is Threads ==> next is Direct,
        back && filter is Direct ==> next is Mentions,
        back && filter is Mentions ==> next is All,
{
    let _ = back;
    filter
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
    let _ = (before, at, after);
    None
}

/// IB-2, over time: from a list that holds no event twice and no more than
/// 500 messages, an arrival makes another such list. An arrival of an event
/// the list has just taken changes nothing, whichever account it comes from.
pub proof fn lemma_ib2_an_event_is_held_once(notes: Seq<Note>, new: Note, again: Note)
    requires
        notes.len() <= 500,
        forall|i: int, j: int|
            0 <= i < j < notes.len() ==> (#[trigger] notes[i]).event != (#[trigger] notes[j]).event,
        again.event == new.event,
    ensures
        spec_added(notes, new).len() <= 500,
        forall|i: int, j: int|
            0 <= i < j < spec_added(notes, new).len() ==> (#[trigger] spec_added(
                notes,
                new,
            )[i]).event != (#[trigger] spec_added(notes, new)[j]).event,
        spec_added(spec_added(notes, new), again) == spec_added(notes, new),
{
}

/// IB-4, as a relation: of two messages of one room that are neither thread
/// replies nor done, the older is unread only if the newer is. A thread reply
/// that is not done is unread wherever an older message of its room is.
pub proof fn lemma_ib4_the_newest_are_the_unread_ones(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    i: int,
    j: int,
)
    requires
        0 <= i < j < notes.len(),
        notes[i].account == notes[j].account,
        notes[i].room == notes[j].room,
        !notes[i].done,
    ensures
        !notes[i].thread && !notes[j].thread && spec_unread(rooms, notes, j) ==> spec_unread(
            rooms,
            notes,
            i,
        ),
        notes[i].thread && spec_unread(rooms, notes, j) ==> spec_unread(rooms, notes, i),
{
}

/// IB-5. No wanted message is passed over: one that a group does not list has
/// five newer ones that it lists.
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
        spec_notes(rooms, notes, filter, show_read, r).len() == 5,
        forall|k: int|
            0 <= k < 5 ==> (#[trigger] spec_notes(rooms, notes, filter, show_read, r)[k]) < i,
{
}

/// IB-8. The time a group stands by is the latest there is: no earlier than
/// the room's own or than that of a message listed, and one of these.
pub proof fn lemma_ib8_the_latest_time(notes: Seq<Note>, list: Seq<usize>, at: u64)
    ensures
        spec_latest(notes, list, at) >= at,
        forall|k: int|
            0 <= k < list.len() ==> spec_latest(notes, list, at)
                >= notes[#[trigger] list[k] as int].at,
        spec_latest(notes, list, at) == at || exists|k: int|
            0 <= k < list.len() && spec_latest(notes, list, at)
                == notes[#[trigger] list[k] as int].at,
{
}

/// IB-10. The next unread room is read off the inbox itself: it is the room
/// of the first group, under `All` without the read messages, that is no
/// invitation and not the focused room; and where there is no next one, no
/// group is such a one.
pub proof fn lemma_ib10_next_is_the_first_group(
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
        !rooms[groups[k].room as int].invited,
        focused != Some((rooms[groups[k].room as int].account, rooms[groups[k].room as int].room)),
        forall|j: int|
            0 <= j < k ==> rooms[(#[trigger] groups[j]).room as int].invited || focused == Some(
                (rooms[groups[j].room as int].account, rooms[groups[j].room as int].room),
            ),
    ensures
        next == Some(groups[k].room),
        groups[k].unread,
{
}

/// IB-10. And where every group is an invitation or the focused room, there
/// is no next one.
pub proof fn lemma_ib10_none_is_next(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    focused: Option<(AcctRef, u64)>,
    groups: Seq<Group>,
    next: Option<usize>,
)
    requires
        spec_inbox(rooms, notes, Filter::All, false, groups),
        spec_next_unread(rooms, notes, focused, next),
        forall|j: int|
            0 <= j < groups.len() ==> rooms[(#[trigger] groups[j]).room as int].invited || focused
                == Some((rooms[groups[j].room as int].account, rooms[groups[j].room as int].room)),
    ensures
        next is None,
{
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
                &&& one[k].notes@ == other[k].notes@
            },
{
}

/// A room without marks, for the examples below.
pub closed spec fn spec_plain(account: AcctRef, room: u64, unread: u64, at: u64) -> InboxRoom {
    InboxRoom {
        account,
        room,
        direct: false,
        invited: false,
        muted: false,
        unread,
        mentions: 0,
        at,
    }
}

/// A message without marks, for the examples below.
pub closed spec fn spec_said(event: u64, account: AcctRef, room: u64, at: u64) -> Note {
    Note { event, account, room, mention: false, thread: false, at, done: false }
}

/// The rooms of the example: a direct room with two unread messages; one with
/// an unread mention; the direct room's number under another account, all
/// read; an invitation; a muted room; a read one; and the direct room again.
pub closed spec fn spec_example_rooms(ana: AcctRef, ben: AcctRef) -> Seq<InboxRoom> {
    seq![
        InboxRoom { direct: true, ..spec_plain(ana, 1, 2, 40) },
        InboxRoom { mentions: 1, ..spec_plain(ana, 2, 1, 30) },
        spec_plain(ben, 1, 0, 20),
        InboxRoom { invited: true, ..spec_plain(ben, 3, 0, 10) },
        InboxRoom { muted: true, ..spec_plain(ana, 4, 9, 70) },
        spec_plain(ana, 5, 0, 5),
        spec_plain(ana, 1, 0, 90),
    ]
}

/// The messages of the example, the newest first: a thread reply in the other
/// account's room 1; one in the direct room; the mention; two more in the
/// direct room; and one in the read room.
pub closed spec fn spec_example_notes(ana: AcctRef, ben: AcctRef) -> Seq<Note> {
    seq![
        Note { thread: true, ..spec_said(8, ben, 1, 60) },
        spec_said(7, ana, 1, 40),
        Note { mention: true, ..spec_said(6, ana, 2, 30) },
        spec_said(5, ana, 1, 25),
        spec_said(4, ana, 1, 15),
        spec_said(3, ana, 5, 5),
    ]
}

/// IB-4 in values: the thread reply is unread in a room without a count, the
/// newest two messages of the direct room are unread and its third is not,
/// the mention is, and the message of the read room is not.
pub proof fn lemma_ib4_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_unread(rooms, notes, 0)
            &&& spec_unread(rooms, notes, 1)
            &&& spec_unread(rooms, notes, 2)
            &&& spec_unread(rooms, notes, 3)
            &&& !spec_unread(rooms, notes, 4)
            &&& !spec_unread(rooms, notes, 5)
        }),
{
}

/// IB-4 in values, what is counted: in a room with one unread message, a newer
/// thread reply does not take the place of the unread one, and a newer message
/// that is done does.
pub proof fn lemma_ib4_what_is_counted(ana: AcctRef)
    ensures
        ({
            let rooms = seq![spec_plain(ana, 1, 1, 10)];
            let reply = Note { thread: true, ..spec_said(3, ana, 1, 9) };
            let done = Note { done: true, ..spec_said(3, ana, 1, 9) };
            let older = spec_said(2, ana, 1, 8);
            let oldest = spec_said(1, ana, 1, 7);
            &&& spec_unread(rooms, seq![reply, older, oldest], 1)
            &&& !spec_unread(rooms, seq![reply, older, oldest], 2)
            &&& !spec_unread(rooms, seq![done, older, oldest], 1)
        }),
{
}

/// IB-5 in values: what the direct room, the other account's room 1 and the
/// read room list, without the read messages and with them.
pub proof fn lemma_ib5_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_notes(rooms, notes, Filter::All, false, 0) == seq![1usize, 3]
            &&& spec_notes(rooms, notes, Filter::All, true, 0) == seq![1usize, 3, 4]
            &&& spec_notes(rooms, notes, Filter::All, false, 2) == seq![0usize]
            &&& spec_notes(rooms, notes, Filter::All, false, 5) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::All, true, 5) == seq![5usize]
            &&& spec_notes(rooms, notes, Filter::Mentions, true, 1) == seq![2usize]
            &&& spec_notes(rooms, notes, Filter::Mentions, true, 0) == Seq::<usize>::empty()
            &&& spec_notes(rooms, notes, Filter::Threads, true, 2) == seq![0usize]
            &&& spec_notes(rooms, notes, Filter::Threads, true, 0) == Seq::<usize>::empty()
        }),
{
}

/// IB-7 in values: which of the example's seven places have a group. Under
/// `All` the muted room, the read one and the second place of the direct room
/// have none, and "Show read" adds the read room alone.
pub proof fn lemma_ib7_in_values(ana: AcctRef, ben: AcctRef, r: int)
    requires
        ana != ben,
        0 <= r < 7,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_grouped(rooms, notes, Filter::All, false, r) <==> r == 0 || r == 1 || r == 2
                || r == 3
            &&& spec_grouped(rooms, notes, Filter::All, true, r) <==> r == 0 || r == 1 || r == 2
                || r == 3 || r == 5
            &&& spec_grouped(rooms, notes, Filter::Mentions, true, r) <==> r == 1
            &&& spec_grouped(rooms, notes, Filter::Direct, true, r) <==> r == 0
            &&& spec_grouped(rooms, notes, Filter::Threads, true, r) <==> r == 2
            &&& spec_grouped(rooms, notes, Filter::Invites, true, r) <==> r == 3
        }),
{
}

/// IB-8 in values: the invitation, the oldest of the unread ones, stands
/// first; then the mention; then the room of the other account, whose own
/// time is older than the direct room's and whose thread reply is newer; then
/// the direct room; and last, with "Show read", the read one.
pub proof fn lemma_ib8_in_values(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_before(rooms, notes, Filter::All, true, 3, 1)
            &&& spec_before(rooms, notes, Filter::All, true, 1, 2)
            &&& spec_before(rooms, notes, Filter::All, true, 2, 0)
            &&& spec_before(rooms, notes, Filter::All, true, 0, 5)
            &&& !spec_before(rooms, notes, Filter::All, true, 1, 3)
            &&& !spec_before(rooms, notes, Filter::All, true, 0, 2)
        }),
{
}

/// IB-8, ties: of two unread rooms of one time the one given first stands
/// first, however many messages each has unread.
pub proof fn lemma_ib8_ties_stand_as_given(ana: AcctRef, filter: Filter, show_read: bool)
    ensures
        ({
            let rooms = seq![spec_plain(ana, 1, 1, 10), spec_plain(ana, 2, 5, 10)];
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
                Group { room, unread, mention: false, notes: none };
            let groups = seq![of(2, true), of(3, true), of(5, false), of(7, true), of(0, true)];
            spec_to_mark(rooms, groups, 5) == seq![2usize, 0]
        }),
{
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
}

} // verus!
