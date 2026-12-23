// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The inbox: the unread rooms and the messages that notified, over every
//! account of a window's profile (D430, D431).
//!
//! Component 110 of [verification.md](../../../docs/verification.md),
//! properties IB-1 to IB-14. The shell keeps the messages in memory and hands
//! them over with the rooms of the accounts' room lists; the core decides:
//!
//! - whether a message is listed at all ([`listed`]) and what the list holds
//!   once it is ([`note_added`], [`note_done`], [`room_done`],
//!   [`receipt_seen`], [`note_removed`], [`account_removed`]);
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
use crate::notify::{self, EventFacts, NotifyAnswer, NotifySettings, Shown};
#[cfg(verus_only)]
use crate::notify::{EventModel, lemma_nt1_what_a_first_event_shows, spec_notify};
#[cfg(verus_only)]
use cases::{
    lemma_inbox_at, lemma_inbox_in_words, lemma_listed_is_unread, lemma_newer_grows,
    lemma_notes_upto, lemma_reselected_in_words, lemma_same_at, lemma_sorted_is_the_inbox,
    lemma_to_mark, lemma_unread_at, spec_counted,
};
use scan::{in_order, is_unread, made_groups, place_of};
use vstd::prelude::*;

verus! {

mod cases;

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

/// IB-2. The list once `new` arrived. Where it holds the event, the list
/// changes only if `new` is a mention and the held message is none; the first
/// place that holds the event decides. A mention of the same account takes the
/// held one's place, done if that was. One of another account goes before the
/// list, and the held one goes out, done or not. Where the list does not hold
/// the event, `new` goes before it, cut to the newest `MAX_NOTES`.
pub closed spec fn spec_added(notes: Seq<Note>, new: Note) -> Seq<Note> {
    match spec_held_from(notes, new.event, 0) {
        Some(at) => if !new.mention || notes[at].mention {
            notes
        } else if notes[at].account == new.account {
            notes.update(at, Note { done: notes[at].done, ..new })
        } else {
            seq![new] + notes.remove(at)
        },
        None => {
            let all = seq![new] + notes;
            if all.len() <= MAX_NOTES {
                all
            } else {
                all.take(MAX_NOTES as int)
            }
        },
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
        if note.account == account && note.room == room && note.thread is None {
            before + 1
        } else {
            before
        }
    }
}

/// IB-4. Whether the message at place `i` is unread: it is not done, its room
/// is in `rooms`, and it is a thread reply or has fewer newer messages of its
/// room, thread replies left out, than the room has unread ones that notify.
pub closed spec fn spec_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int) -> bool {
    &&& 0 <= i < notes.len()
    &&& !notes[i].done
    &&& exists|r: int| #[trigger]
        spec_place_of(rooms, notes[i].account, notes[i].room, r) && (notes[i].thread is Some
            || spec_newer(notes, notes[i].account, notes[i].room, i as nat) < rooms[r].notifying)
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
    &&& filter is Threads ==> notes[i].thread is Some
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
/// its account counts an unread message, notifying or not, or a mention in
/// it, or a message of it is unread, whatever the filter.
pub closed spec fn spec_room_unread(rooms: Seq<InboxRoom>, notes: Seq<Note>, r: int) -> bool {
    &&& !rooms[r].invited
    &&& rooms[r].unread > 0 || rooms[r].notifying > 0 || rooms[r].mentions > 0 || exists|i: int|
     #[trigger]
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
/// counts for its room, neither its account nor the room itself is muted, and
/// the filter lists it.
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
    &&& !room.muted && !room.silenced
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

/// One message the inbox holds. Lists of them are newest arrival first, by
/// when the event arrived at the account it is under.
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
    /// The root of the thread it is a reply in, interned as events are;
    /// `None` for a message that is no thread reply.
    pub thread: Option<u64>,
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
    /// Whether the account is muted.
    pub muted: bool,
    /// Whether the room itself is, by the account's push rules.
    pub silenced: bool,
    /// The unread messages the account counts in it, its threads' too.
    pub unread: u64,
    /// The unread events outside threads that notify by the account's push
    /// rules; an edit can be one, so it can exceed `unread`.
    pub notifying: u64,
    /// The unread mentions the account counts in it, its threads' too.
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
    let shown: Vec<Shown> = Vec::new();
    let on = NotifySettings { enabled: true, do_not_disturb: false, ..settings };
    proof {
        lemma_nt1_what_a_first_event_shows(ev@, on, own@);
    }
    matches!(notify::decide_notification(ev, on, own, shown.as_slice()), NotifyAnswer::Show(_))
}

/// The list once a message arrived.
///
/// IB-2: an event the list does not hold goes first, the others keep their
/// order, and the oldest past [`MAX_NOTES`] go. Where the list holds the event
/// without a mention and `new` is one of another account, the held one goes out
/// and `new` goes first, also where the held one was done: the reading of an
/// account that is not mentioned does not read the mention. It goes first, and
/// not where the held one was, because IB-4 counts an account's messages in
/// the order that account received them. For that reason a mention of the same
/// account, which hears of an event again once it can read it, takes the held
/// one's place, and is done if that was. Otherwise the list stays as it is. So a message is under the first
/// account that it mentions, and without a mention under the first that
/// received it. The list holds an event at most once; in one that held it
/// twice, its first place would decide, and no other would go out.
pub fn note_added(notes: Vec<Note>, new: Note) -> (list: Vec<Note>)
    ensures
        list@ == spec_added(notes@, new),
        // IB-2, in numbers. An event that is not held goes first.
        (forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).event != new.event) ==> {
            &&& list@.len() == if notes@.len() < 500 {
                notes@.len() + 1
            } else {
                500
            }
            &&& list@[0] == new
            &&& forall|k: int| 1 <= k < list@.len() ==> #[trigger] list@[k] == notes@[k - 1]
        },
        // Of one that is held, only its first message can go, and only for a
        // mention where it is none.
        forall|p: int|
            0 <= p < notes@.len() && (#[trigger] notes@[p]).event == new.event && (forall|i: int|
                0 <= i < p ==> (#[trigger] notes@[i]).event != new.event) ==> {
                &&& !new.mention || notes@[p].mention ==> list@ == notes@
                &&& new.mention && !notes@[p].mention && notes@[p].account == new.account ==> {
                    &&& list@.len() == notes@.len()
                    &&& list@[p] == Note { done: notes@[p].done, ..new }
                    &&& forall|k: int|
                        0 <= k < list@.len() && k != p ==> #[trigger] list@[k] == notes@[k]
                }
                &&& new.mention && !notes@[p].mention && notes@[p].account != new.account ==> {
                    &&& list@.len() == notes@.len()
                    &&& list@[0] == new
                    &&& forall|k: int| 1 <= k <= p ==> #[trigger] list@[k] == notes@[k - 1]
                    &&& forall|k: int| p < k < list@.len() ==> #[trigger] list@[k] == notes@[k]
                }
            },
        // After a mention the list holds one, this account's or another's.
        new.mention ==> exists|i: int|
            0 <= i < list@.len() && (#[trigger] list@[i]).event == new.event && list@[i].mention,
{
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] notes@[i]).event != new.event,
            spec_held_from(notes@, new.event, 0) == spec_held_from(notes@, new.event, at as int),
        decreases notes@.len() - at,
    {
        let held = notes[at];
        if held.event == new.event {
            if held.mention || !new.mention {
                return notes;
            }
            let mut list = notes;
            if held.account.same(new.account) {
                list[at] = Note { done: held.done, ..new };
                assert(list@[at as int].event == new.event && list@[at as int].mention);
                return list;
            }
            list.remove(at);
            list.insert(0, new);
            assert(list@ =~= seq![new] + notes@.remove(at as int));
            assert(list@[0].event == new.event && list@[0].mention);
            return list;
        }
        at += 1;
    }
    let mut list = notes;
    list.insert(0, new);
    if list.len() > MAX_NOTES {
        list.truncate(MAX_NOTES);
    }
    list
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
    let ghost given = notes@;
    let mut list = notes;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            list@.len() == given.len(),
            forall|i: int|
                0 <= i < at ==> #[trigger] list@[i] == spec_marked(
                    given[i],
                    given[i].event == event,
                ),
            forall|i: int| at <= i < list@.len() ==> #[trigger] list@[i] == given[i],
        decreases list@.len() - at,
    {
        let note = list[at];
        if note.event == event {
            list[at] = Note { done: true, ..note };
        }
        at += 1;
    }
    list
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
    let list = receipt_seen(notes, account, room, Receipt::Whole, u64::MAX);
    proof {
        assert(list@ =~= notes@.map_values(
            |note: Note| spec_marked(note, note.account == account && note.room == room),
        ));
    }
    list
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

/// The list once a message was deleted.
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
/// IB-4: it is done; or its room is not in `rooms`; or it is no thread reply
/// and at least as many newer messages of its room, thread replies left out,
/// are held as the room has unread ones that notify. A place that is no message's is read.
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
                &&& notes@[at as int].thread is Some ==> !read
                &&& notes@[at as int].thread is None && rooms@[r].notifying == 0 ==> read
                &&& at < rooms@[r].notifying ==> !read
            },
{
    if at >= notes.len() {
        return true;
    }
    let home = place_of(rooms, notes[at].account, notes[at].room);
    proof {
        let note = notes@[at as int];
        lemma_newer_grows(notes@, note.account, note.room, at as nat, at as nat);
    }
    !is_unread(rooms, notes, at, home)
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
                &&& filter is Threads ==> notes@[i].thread is Some
            },
        // IB-6. Unread by the account's counts, or by a thread reply that is
        // not done, which the counts leave out.
        forall|k: int|
            0 <= k < groups@.len() ==> {
                let room = rooms@[(#[trigger] groups@[k]).room as int];
                &&& groups@[k].unread <==> !room.invited && (room.unread > 0 || room.notifying > 0
                    || room.mentions > 0 || exists|i: int|
                    0 <= i < notes@.len() && (#[trigger] notes@[i]).account == room.account
                        && notes@[i].room == room.room && notes@[i].thread is Some
                        && !notes@[i].done)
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
                &&& !room.muted && !room.silenced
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
            0 <= r < rooms@.len() && spec_place_of(rooms@, rooms@[r].account, rooms@[r].room, r)
                && !rooms@[r].muted && !rooms@[r].silenced && (match filter {
                Filter::All => rooms@[r].invited || rooms@[r].unread > 0 || rooms@[r].notifying > 0
                    || rooms@[r].mentions > 0,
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
    let (made, keys) = made_groups(rooms, notes, filter, show_read);
    let groups = in_order(made.as_slice(), keys.as_slice());
    proof {
        lemma_sorted_is_the_inbox(rooms@, notes@, filter, show_read, made@, keys@, groups@);
        lemma_inbox_in_words(rooms@, notes@, filter, show_read, groups@);
        assert forall|r: int|
            #![trigger rooms@[r]]
            0 <= r < rooms@.len() && spec_place_of(rooms@, rooms@[r].account, rooms@[r].room, r)
                && !rooms@[r].muted && !rooms@[r].silenced && spec_counted(
                filter,
                rooms@[r],
            ) implies spec_grouped(rooms@, notes@, filter, show_read, r) by {}
    }
    groups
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
            &&& !rooms@[r as int].muted && !rooms@[r as int].silenced && !rooms@[r as int].invited
            &&& focused matches Some(at) ==> at.0 != rooms@[r as int].account || at.1
                != rooms@[r as int].room
        },
{
    let groups = inbox_groups(rooms, notes, Filter::All, false);
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            at <= groups@.len(),
            spec_inbox(rooms@, notes@, Filter::All, false, groups@),
            forall|k: int| 0 <= k < groups@.len() ==> (#[trigger] groups@[k]).room < rooms@.len(),
            forall|k: int|
                0 <= k < at ==> !spec_awaits(
                    rooms@,
                    notes@,
                    focused,
                    (#[trigger] groups@[k]).room as int,
                ),
        decreases groups@.len() - at,
    {
        let r = groups[at].room;
        let room = rooms[r];
        let here = match focused {
            Some((account, of)) => of == room.room && account.same(room.account),
            None => false,
        };
        if groups[at].unread && !here {
            return Some(r);
        }
        at += 1;
    }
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
    if back {
        match filter {
            Filter::All => Filter::Invites,
            Filter::Mentions => Filter::All,
            Filter::Direct => Filter::Mentions,
            Filter::Threads => Filter::Direct,
            Filter::Invites => Filter::Threads,
        }
    } else {
        match filter {
            Filter::All => Filter::Mentions,
            Filter::Mentions => Filter::Direct,
            Filter::Direct => Filter::Threads,
            Filter::Threads => Filter::Invites,
            Filter::Invites => Filter::All,
        }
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
        (Row::Room { account, room }, Row::Room { account: other, room: of }) => room == of
            && account.same(other),
        (Row::Note { event }, Row::Note { event: other }) => event == other,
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

/// IB-2, over time: from a list that holds no event twice and no more than
/// 500 messages, an arrival makes another such list. A second arrival of the
/// event changes nothing, whichever account it comes from, unless it is the
/// first that is a mention; then, for another account, the list is as though
/// the one before had never come. For the same account it is so too where both
/// come with the same `done`.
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
        new.mention || !again.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            new,
        ),
        again.mention && !new.mention && (again.account != new.account || again.done == new.done)
            ==> spec_added(spec_added(notes, new), again) == spec_added(notes, again),
{
    lemma_held_from(notes, new.event, 0);
    let added = spec_added(notes, new);
    lemma_held_from(added, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(at) => {
            if new.mention && !notes[at].mention && notes[at].account != new.account {
                assert(added[0] == new);
                assert(forall|k: int| 1 <= k <= at ==> #[trigger] added[k] == notes[k - 1]);
                assert(forall|k: int| at < k < added.len() ==> #[trigger] added[k] == notes[k]);
            } else if new.mention && !notes[at].mention {
                assert(added[at].event == new.event && added[at].mention);
                assert(forall|k: int| 0 <= k < at ==> #[trigger] added[k] == notes[k]);
            }
        },
        None => {
            assert(added[0] == new);
            assert(forall|k: int| 1 <= k < added.len() ==> #[trigger] added[k] == notes[k - 1]);
            if again.mention && !new.mention && (again.account != new.account || again.done
                == new.done) {
                assert(spec_held_from(added, new.event, 0) == Some(0int));
                assert(Note { done: new.done, ..again }.done == new.done);
                assert(spec_added(added, again) =~= spec_added(notes, again));
            }
        },
    }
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
        notes[i].thread is None && notes[j].thread is None && spec_unread(rooms, notes, j)
            ==> spec_unread(rooms, notes, i),
        notes[i].thread is Some && spec_unread(rooms, notes, j) ==> spec_unread(rooms, notes, i),
{
    if spec_unread(rooms, notes, j) {
        lemma_newer_grows(notes, notes[i].account, notes[i].room, i as nat, j as nat);
    }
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
    lemma_notes_upto(rooms, notes, filter, show_read, r, notes.len());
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
    let r = groups[k].room as int;
    lemma_listed_is_unread(rooms, notes, r);
    assert(spec_awaits(rooms, notes, focused, r));
    if let Some(p) = next {
        if p != r {
            let m = lemma_inbox_at(rooms, notes, Filter::All, false, groups, p as int);
        }
    }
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
        &&& one[k].notes@ == other[k].notes@
    } by {
        lemma_same_at(rooms, notes, filter, show_read, one, other, k);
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
        unread,
        notifying: unread,
        mentions: 0,
        at,
    }
}

/// A message without marks, for the examples below.
pub closed spec fn spec_said(event: u64, account: AcctRef, room: u64, at: u64) -> Note {
    Note { event, account, room, mention: false, thread: None, at, done: false }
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
        Note { thread: Some(1), ..spec_said(8, ben, 1, 60) },
        spec_said(7, ana, 1, 40),
        Note { mention: true, ..spec_said(6, ana, 2, 30) },
        spec_said(5, ana, 1, 25),
        spec_said(4, ana, 1, 15),
        spec_said(3, ana, 5, 5),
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
            &&& spec_place_of(rooms, ana, 5, 5)
            &&& !spec_place_of(rooms, ana, 1, 6)
            &&& spec_unread(rooms, notes, 0)
            &&& spec_unread(rooms, notes, 1)
            &&& spec_unread(rooms, notes, 2)
            &&& spec_unread(rooms, notes, 3)
            &&& !spec_unread(rooms, notes, 4)
            &&& !spec_unread(rooms, notes, 5)
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    reveal_with_fuel(spec_newer, 7);
    lemma_unread_at(rooms, notes, 0, 2);
    lemma_unread_at(rooms, notes, 2, 1);
    lemma_unread_at(rooms, notes, 3, 0);
}

/// Which messages of the example are of which room, and which rooms are
/// unread or have an unread mention.
proof fn lemma_example_marks(ana: AcctRef, ben: AcctRef)
    requires
        ana != ben,
    ensures
        ({
            let rooms = spec_example_rooms(ana, ben);
            let notes = spec_example_notes(ana, ben);
            &&& spec_room_unread(rooms, notes, 0) && !spec_room_mention(rooms, notes, 0)
            &&& spec_room_unread(rooms, notes, 1) && spec_room_mention(rooms, notes, 1)
            &&& spec_room_unread(rooms, notes, 2) && !spec_room_mention(rooms, notes, 2)
            &&& !spec_room_unread(rooms, notes, 3) && !spec_room_mention(rooms, notes, 3)
            &&& !spec_room_unread(rooms, notes, 5) && !spec_room_mention(rooms, notes, 5)
        }),
{
    let rooms = spec_example_rooms(ana, ben);
    let notes = spec_example_notes(ana, ben);
    lemma_example(ana, ben);
    assert(spec_of_room(rooms, notes, 2, 0));
}

/// IB-2 in values, one event two accounts received, held between two others
/// under the one that it does not mention, who has read it. A mention of the
/// other account goes first in its stead, unread; then a mention of the first
/// changes nothing, and neither does an arrival without one. A mention of the
/// first account alone stays where the message is, done as that was. Without a
/// mention the other account's arrival changes nothing. In a list that holds
/// the event twice, the first place decides.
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
            &&& spec_added(seq![newer, read, older], hers) == seq![hers, newer, older]
            &&& spec_added(seq![hers, newer, older], his) == seq![hers, newer, older]
            &&& spec_added(seq![hers, newer, older], read) == seq![hers, newer, older]
            &&& spec_added(seq![newer, read, older], his) == seq![
                newer,
                Note { done: true, ..his },
                older,
            ]
            &&& spec_added(seq![newer, read, older], plain) == seq![newer, read, older]
            &&& spec_added(seq![read, plain], hers) == seq![hers, plain]
            &&& spec_added(seq![his, plain], hers) == seq![his, plain]
        }),
{
    reveal_with_fuel(spec_held_from, 4);
    let newer = spec_said(3, ben, 4, 9);
    let read = Note { done: true, ..spec_said(2, ben, 4, 8) };
    let older = spec_said(1, ben, 4, 7);
    let hers = Note { mention: true, ..spec_said(2, ana, 6, 8) };
    let his = Note { mention: true, ..spec_said(2, ben, 4, 8) };
    let plain = spec_said(2, ana, 6, 8);
    assert(spec_added(seq![newer, read, older], his) =~= seq![
        newer,
        Note { done: true, ..his },
        older,
    ]);
    assert(spec_added(seq![newer, read, older], hers) =~= seq![hers, newer, older]);
    assert(spec_added(seq![read, plain], hers) =~= seq![hers, plain]);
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
    lemma_example(ana, ben);
}

/// IB-4 in values, what is counted: in a room with one unread message, a newer
/// thread reply does not take the place of the unread one, and a newer message
/// that is done does.
pub proof fn lemma_ib4_what_is_counted(ana: AcctRef)
    ensures
        ({
            let rooms = seq![spec_plain(ana, 1, 1, 10)];
            let reply = Note { thread: Some(1), ..spec_said(3, ana, 1, 9) };
            let done = Note { done: true, ..spec_said(3, ana, 1, 9) };
            let older = spec_said(2, ana, 1, 8);
            let oldest = spec_said(1, ana, 1, 7);
            &&& spec_unread(rooms, seq![reply, older, oldest], 1)
            &&& !spec_unread(rooms, seq![reply, older, oldest], 2)
            &&& !spec_unread(rooms, seq![done, older, oldest], 1)
        }),
{
    let rooms = seq![spec_plain(ana, 1, 1, 10)];
    let reply = Note { thread: Some(1), ..spec_said(3, ana, 1, 9) };
    let older = spec_said(2, ana, 1, 8);
    let oldest = spec_said(1, ana, 1, 7);
    reveal_with_fuel(spec_newer, 4);
    lemma_unread_at(rooms, seq![reply, older, oldest], 1, 0);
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

/// IB-4 in values, an ordinary message: in a room that notifies of mentions
/// alone, a mention that was read stays read when a message comes that does
/// not notify, though the room has an unread message again.
pub proof fn lemma_ib4_an_ordinary_message_brings_nothing_back(ana: AcctRef)
    ensures
        ({
            let rooms = seq![InboxRoom { notifying: 0, ..spec_plain(ana, 1, 1, 10) }];
            let notes = seq![Note { mention: true, ..spec_said(1, ana, 1, 5) }];
            &&& !spec_unread(rooms, notes, 0)
            &&& spec_room_unread(rooms, notes, 0)
            &&& !spec_room_mention(rooms, notes, 0)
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
    lemma_example(ana, ben);
    reveal_with_fuel(spec_notes_upto, 7);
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
    lemma_example(ana, ben);
    lemma_example_marks(ana, ben);
    lemma_ib5_in_values(ana, ben);
    reveal_with_fuel(spec_notes_upto, 7);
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
    lemma_example(ana, ben);
    lemma_example_marks(ana, ben);
    lemma_ib5_in_values(ana, ben);
    reveal_with_fuel(spec_notes_upto, 7);
    reveal_with_fuel(spec_latest, 4);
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
    reveal_with_fuel(spec_to_mark, 6);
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

} // verus!
