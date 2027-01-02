// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Looking for the messages that wait after a start (component 110 of
//! [verification.md](../../../../docs/verification.md), IB-15 to IB-18 and
//! IB-22; D434).
//!
//! The first sync of a session brings each room's newest event and its counts.
//! So the account then walks through the rooms that may hold a message that
//! notifies and is unread, each from its newest event back. The shell fetches
//! the events and hands over what is known of each; the core decides:
//!
//! - which rooms, in which order, and which are left for the user to ask for
//!   ([`to_look`]), and what the homeserver's counts of a room are worth under
//!   the room's level ([`trusted_count`]; D500);
//! - which events of a walk are unread, and whether all that lies further back
//!   is read ([`unread_events`]);
//! - whether to ask for more of a room, stop, or say that there may be more
//!   ([`look_on`]);
//! - when a receipt takes that back ([`further_after`]).
//!
//! Which of the unread events notify is the notification decision's
//! ([`super::listed`]).
use super::Receipt;
#[cfg(verus_only)]
use super::{Note, spec_covered};
use crate::levels::Level;
use crate::quiet::RoomMode;
use vstd::prelude::*;

verus! {

/// IB-15. Whether the homeserver counts for this account at all: it counts
/// something in one of its rooms. One that never does sends 0 for each.
pub closed spec fn spec_counting(rooms: Seq<LookRoom>) -> bool {
    exists|r: int|
        0 <= r < rooms.len() && ((#[trigger] rooms[r]).counted > 0 || rooms[r].mentions > 0)
}

/// IB-15. What the homeserver says of how many events are unread and notify in
/// the room at place `r`: its count of what notifies where the room's level and
/// the homeserver both let every message through; its count of the mentions
/// where the level is for mentions and the homeserver counts those, unless it
/// counts more events than are mentions and one of these may notify here: it
/// counts mentions alone, or something else than its mentions notifies at such a
/// level. `None` where it cannot say: anywhere else, in an encrypted room, and
/// where it counts nothing in any room.
pub closed spec fn spec_counted(rooms: Seq<LookRoom>, r: int) -> Option<RoomCount> {
    if 0 <= r < rooms.len() && !rooms[r].encrypted && spec_counting(rooms) {
        let room = rooms[r];
        match (room.level, room.homeserver) {
            (Some(Level::All), Some(RoomMode::Every)) => Some(RoomCount::Notifying(room.counted)),
            (Some(Level::Mentions), Some(RoomMode::Every))
            | (Some(Level::Quiet), Some(RoomMode::Every)) => if room.beyond_mentions && room.counted
                > room.mentions {
                None
            } else {
                Some(RoomCount::Mentions(room.mentions))
            },
            (Some(Level::Mentions), Some(RoomMode::Mentions))
            | (Some(Level::Quiet), Some(RoomMode::Mentions)) => if room.counted > room.mentions {
                None
            } else {
                Some(RoomCount::Mentions(room.mentions))
            },
            _ => None,
        }
    } else {
        None
    }
}

/// IB-15. The number a count gives.
pub closed spec fn spec_number(count: RoomCount) -> u64 {
    match count {
        RoomCount::Notifying(number) => number,
        RoomCount::Mentions(number) => number,
    }
}

/// IB-15. Whether a room is muted: the shell says so of it or of its account,
/// or its level is `Mute`.
pub closed spec fn spec_muted(room: LookRoom) -> bool {
    room.muted || room.level == Some(Level::Mute)
}

/// IB-15. Whether something may wait in a room by its newest event alone: that
/// event is unread, or what is outside threads further back is not known to be
/// read, both by the rules of a walk that holds this one event. Of a room whose
/// newest event is not known nothing is.
pub closed spec fn spec_behind(newest: Option<Walked>) -> bool {
    match newest {
        Some(event) => !spec_read(seq![event], 0) || !spec_main_read(seq![event]),
        None => true,
    }
}

/// IB-15. Whether the room at place `r` may hold a message that notifies and
/// is unread: the homeserver counts one, or cannot say and the newest event
/// leaves it open.
pub closed spec fn spec_may_wait(rooms: Seq<LookRoom>, r: int) -> bool {
    match spec_counted(rooms, r) {
        Some(count) => spec_number(count) > 0,
        None => spec_behind(rooms[r].newest),
    }
}

/// IB-15. The places, among the first `n`, of the rooms where a message may
/// wait, of those that are `muted`, or else not, and where the homeserver
/// counts a mention, or, not `mentioned`, counts none; in the order given.
pub closed spec fn spec_places(rooms: Seq<LookRoom>, muted: bool, mentioned: bool, n: nat) -> Seq<
    usize,
>
    decreases n,
{
    if n == 0 || n > rooms.len() {
        Seq::empty()
    } else {
        let before = spec_places(rooms, muted, mentioned, (n - 1) as nat);
        let room = rooms[n - 1];
        if spec_may_wait(rooms, n - 1) && muted == spec_muted(room) && mentioned == (room.mentions
            > 0) {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// IB-15. The rooms where a message may wait of those that are `muted`, or else
/// not, the ones with a mention first.
pub closed spec fn spec_waiting_rooms(rooms: Seq<LookRoom>, muted: bool) -> Seq<usize> {
    spec_places(rooms, muted, true, rooms.len()) + spec_places(rooms, muted, false, rooms.len())
}

/// IB-15. The rooms to look through now: the first `LOOK_ROOMS` that are not
/// muted.
pub closed spec fn spec_look_now(rooms: Seq<LookRoom>) -> Seq<usize> {
    let all = spec_waiting_rooms(rooms, false);
    if all.len() <= LOOK_ROOMS {
        all
    } else {
        all.take(LOOK_ROOMS as int)
    }
}

/// IB-15. The rooms left: the others that are not muted, then the muted ones.
pub closed spec fn spec_look_left(rooms: Seq<LookRoom>) -> Seq<usize> {
    spec_waiting_rooms(rooms, false).skip(spec_look_now(rooms).len() as int) + spec_waiting_rooms(
        rooms,
        true,
    )
}

/// IB-15, in literal terms, for the clauses of [`to_look`]: whether the newest
/// event of a room is known and says that nothing waits. It bears the receipt
/// for the whole room; or it is outside threads and bears the receipt for the
/// main timeline or is the account's own; or it is a reply that bears the
/// receipt for the main timeline and is read in its thread, by that thread's
/// receipt or as the account's own.
pub closed spec fn spec_nothing_waits(newest: Option<Walked>) -> bool {
    newest matches Some(event) && (event.whole || if event.thread is None {
        event.main || event.own
    } else {
        event.main && (event.thread_read || event.own)
    })
}

/// IB-15, in literal terms, for the clauses of [`to_look`]: whether the
/// homeserver's counts of a room are of no use by what the room is. It is
/// encrypted; it is muted by its level, or its level is not known; what the
/// homeserver lets through in it is nothing, or not known; every message
/// notifies and the homeserver counts mentions alone; or mentions notify,
/// something the homeserver counts is none, and that may notify too, since the
/// homeserver counts no ordinary message or since more than its mentions
/// notifies here.
pub closed spec fn spec_count_is_silent(room: LookRoom) -> bool {
    ||| room.encrypted
    ||| room.level is None || room.level == Some(Level::Mute)
    ||| room.homeserver is None || room.homeserver == Some(RoomMode::Nothing)
    ||| room.level == Some(Level::All) && room.homeserver == Some(RoomMode::Mentions)
    ||| room.level != Some(Level::All) && room.counted > room.mentions && (room.homeserver == Some(
        RoomMode::Mentions,
    ) || room.beyond_mentions)
}

/// IB-16. Whether what is known at `mark` reads `event`, where `mark` is the
/// event itself or a newer one: the receipt for the whole room reads
/// everything; the one for the main timeline, wherever it stands, and a
/// message of the account's own outside threads read what is outside threads;
/// and the receipt for a thread and the account's own reply in it read what is
/// in that thread.
pub closed spec fn spec_reads(mark: Walked, event: Walked) -> bool {
    mark.whole || match event.thread {
        None => mark.main || mark.own && mark.thread is None,
        Some(root) => mark.thread == Some(root) && (mark.thread_read || mark.own),
    }
}

/// IB-16. Whether the event at place `i` of a walk is read: by what is known
/// at it or at a newer one.
pub closed spec fn spec_read(walked: Seq<Walked>, i: int) -> bool {
    exists|j: int| 0 <= j <= i && #[trigger] spec_reads(walked[j], walked[i])
}

/// IB-16. The places of the unread events among the first `n`, the newest
/// first.
pub closed spec fn spec_unread_upto(walked: Seq<Walked>, n: nat) -> Seq<usize>
    decreases n,
{
    if n == 0 || n > walked.len() {
        Seq::empty()
    } else {
        let before = spec_unread_upto(walked, (n - 1) as nat);
        if spec_read(walked, n - 1) {
            before
        } else {
            before.push((n - 1) as usize)
        }
    }
}

/// IB-17. Whether everything further back than a walk is read: it met the
/// receipt for the whole room.
pub closed spec fn spec_whole_read(walked: Seq<Walked>) -> bool {
    exists|j: int| 0 <= j < walked.len() && (#[trigger] walked[j]).whole
}

/// IB-17. Whether everything outside threads further back than a walk is read:
/// it met the receipt for the whole room or for the main timeline, or a message
/// of the account's own outside threads.
pub closed spec fn spec_main_read(walked: Seq<Walked>) -> bool {
    exists|j: int|
        0 <= j < walked.len() && ((#[trigger] walked[j]).whole || walked[j].main || walked[j].own
            && walked[j].thread is None)
}

/// IB-18. Whether a look found as many messages as the homeserver counts:
/// messages that notify against a count of those, and mentions against a count
/// of mentions.
pub closed spec fn spec_all_found(look: Look) -> bool {
    match look.counted {
        Some(RoomCount::Notifying(count)) => look.found >= count,
        Some(RoomCount::Mentions(count)) => look.mentions >= count,
        None => false,
    }
}

/// IB-18. What comes next in a look through a room, in this order: nothing
/// where its start was reached or the whole of it is read further back;
/// nothing where what is outside threads is and the client does not keep
/// threads apart, so that this is the whole; nothing where as many messages are
/// found as the homeserver counts, each count by its kind; nothing where it
/// cannot say and what is outside threads is read further back; the user's word
/// where a request failed or all are used up; and else one more request.
pub closed spec fn spec_look_on(look: Look) -> LookNext {
    if look.start_reached || look.whole_read {
        LookNext::Done
    } else if look.main_read && !look.threads_apart {
        LookNext::Done
    } else if spec_all_found(look) {
        LookNext::Done
    } else if look.main_read && look.counted is None {
        LookNext::Done
    } else if look.failed || look.requests >= look.budget {
        LookNext::Further
    } else {
        LookNext::Ask
    }
}

/// IB-22. Whether older messages of a room may still be unread that were not
/// looked for, once a receipt of the account's own came for a message of the
/// time `at`: not where they may not have been before; and not where the
/// receipt is for the whole room or for the main timeline and its message is no
/// older than the one of the time `from`, from which the look would go on.
pub closed spec fn spec_further_after(further: bool, from: u64, receipt: Receipt, at: u64) -> bool {
    further && !((receipt is Whole || receipt is Main) && at >= from)
}

/// The most rooms looked through after a start.
pub const LOOK_ROOMS: usize = 50;

/// The most requests for one room after a start: [`Look::budget`] of the first
/// look.
pub const LOOK_REQUESTS: u32 = 3;

/// The most requests for one room each time the user asks to look further
/// back: [`Look::budget`] of such a look.
pub const LOOK_FURTHER: u32 = 10;

/// What is known of a joined room before anything is asked of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LookRoom {
    /// Whether its account is muted, or it or its account is for a while
    /// (D340). Whether its level mutes it is `level`'s to say: either is
    /// enough.
    pub muted: bool,
    /// How much it notifies (D500), as [`crate::levels::room_level`] answers;
    /// `None` where that could not be read.
    pub level: Option<Level>,
    /// What the homeserver's push rules let through in it, and so what the two
    /// counts below hold: by the rule of the room's own while it is on, or else
    /// by the default rules for ordinary messages, the first one that is on and
    /// matches in such a room. `None` where that is not known; where an override
    /// for this room alone lets every message through, since a mention is then
    /// not counted as one; and where something that notifies here is not counted
    /// at all. That is so where a rule of the room kind for this room keeps
    /// ordinary messages out and the user has a rule for a sender or of the
    /// underride kind that notifies, which the homeserver asks only after it;
    /// and where `messages.threads.notify` is `all` and the homeserver leaves replies in
    /// threads out, by such a mode or by MSC4306's rule for the threads not
    /// subscribed to.
    pub homeserver: Option<RoomMode>,
    /// Whether something notifies in it at `Mentions` and `Quiet` that the
    /// homeserver counts and does not highlight, so that `mentions` lacks it: a
    /// message that a rule names without a highlight, as many keywords' rules
    /// do, or a reply in a thread that `messages.threads.notify` lets through. Says
    /// nothing at the other levels.
    pub beyond_mentions: bool,
    /// Whether it is encrypted, or not known not to be.
    pub encrypted: bool,
    /// The room's newest event, `None` where none is known.
    pub newest: Option<Walked>,
    /// The homeserver's count of the unread events that notify by its push
    /// rules, as it came: 0 where it sent none. What it is worth is
    /// [`trusted_count`]'s to say.
    pub counted: u64,
    /// Its count of the unread mentions, as it came: the events that its push
    /// rules highlight. Also where [`trusted_count`] says nothing, a room with
    /// one goes before those without.
    pub mentions: u64,
}

/// A count of the homeserver's that says how much waits in a room, and what it
/// is a count of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomCount {
    /// The unread events that notify, where every message does.
    Notifying(u64),
    /// The unread mentions, in a room that notifies of mentions and keywords and
    /// where nothing that notifies besides is counted.
    Mentions(u64),
}

/// The rooms to look through after a start, as places in the rooms given.
#[derive(Clone, PartialEq, Eq)]
pub struct ToLook {
    /// Those looked through now, one after another.
    pub now: Vec<usize>,
    /// Those that may hold older unread messages too and are looked through
    /// when the user asks: the ones past [`LOOK_ROOMS`], in the order they
    /// would have followed, and then the muted ones. A muted room is not in the
    /// inbox; once its mute has ended it is, and says that older messages may
    /// wait.
    pub left: Vec<usize>,
}

/// One event of a walk through a room from its newest event back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Walked {
    /// Whether the account's receipt for the whole room names it.
    pub whole: bool,
    /// Whether the account's receipt for the main timeline names it.
    pub main: bool,
    /// Whether the account's receipt for the thread it is in names it. Says
    /// nothing of an event outside threads.
    pub thread_read: bool,
    /// Whether the account sent it, and it is message-like: a message, a
    /// sticker, a poll, a reaction. A state event of the account's, as the
    /// change of its own profile that a client sends to every room, says
    /// nothing of what was read, and is `false` here.
    pub own: bool,
    /// The root of the thread it is in: that it is a reply in, or that the
    /// event is in that it is a reaction to or an edit of. `None` outside
    /// threads, and for every event where the client does not keep threads
    /// apart.
    pub thread: Option<u64>,
}

/// What a walk says of its events and of what lies further back.
#[derive(Clone, PartialEq, Eq)]
pub struct Unread {
    /// The events not read, as places in the walk, the newest first.
    pub events: Vec<usize>,
    /// Whether everything outside threads further back is read.
    pub main_read: bool,
    /// Whether everything further back is.
    pub whole_read: bool,
}

/// What is known when a look through a room may go on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The requests this look made.
    pub requests: u32,
    /// The most it may make: [`LOOK_REQUESTS`] or [`LOOK_FURTHER`].
    pub budget: u32,
    /// Whether the last of them failed.
    pub failed: bool,
    /// Whether the room's first event was reached.
    pub start_reached: bool,
    /// [`Unread::whole_read`] of the walk so far.
    pub whole_read: bool,
    /// [`Unread::main_read`] of the walk so far.
    pub main_read: bool,
    /// Whether the client keeps threads apart. Where it does not, no event has
    /// a [`Walked::thread`], and `main_read` speaks of the whole room.
    pub threads_apart: bool,
    /// [`trusted_count`] of the room when its walk started, the newest event
    /// then being the walk's first; it stays as it was through the walk, also
    /// where the look goes on later. It can be more than is ever found, where
    /// the homeserver counts what kyubi does not report, such as a reply in a
    /// thread that the user does not follow: the look then ends in
    /// [`LookNext::Further`], or at the end of what is unread.
    pub counted: Option<RoomCount>,
    /// How many messages the whole walk found that are unread and that
    /// [`super::listed`] lists. Compared with [`RoomCount::Notifying`].
    pub found: u64,
    /// How many of these the push rules highlight, and of the unread messages
    /// to everyone that are ordinary ones here (D506) and highlighted by the
    /// homeserver. Compared with [`RoomCount::Mentions`], which holds nothing
    /// else: no reply in a thread
    /// that the user follows, and no keyword whose rule does not highlight.
    pub mentions: u64,
}

/// What comes next in a look through a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LookNext {
    /// One more request for older events.
    Ask,
    /// Nothing: no older message is waited for.
    Done,
    /// Nothing until the user asks: older messages may be unread, and
    /// [`super::InboxRoom::further`] says so.
    Further,
}

/// Whether the homeserver counts something in one of the rooms.
fn counting(rooms: &[LookRoom]) -> (answer: bool)
    ensures
        answer == spec_counting(rooms@),
        rooms@.len() <= usize::MAX,
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|r: int|
                0 <= r < at ==> (#[trigger] rooms@[r]).counted == 0 && rooms@[r].mentions == 0,
        decreases rooms@.len() - at,
    {
        if rooms[at].counted > 0 || rooms[at].mentions > 0 {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the newest event of a room, where it is known, leaves nothing that
/// may wait behind it.
fn nothing_waits(newest: Option<Walked>) -> (answer: bool)
    ensures
        answer == spec_nothing_waits(newest),
{
    match newest {
        Some(event) => event.whole || if event.thread.is_none() {
            event.main || event.own
        } else {
            event.main && (event.thread_read || event.own)
        },
        None => false,
    }
}

/// What the homeserver's counts of the room at place `at` say (IB-15), given in
/// `counting` whether it counts for this account at all.
fn count_of(rooms: &[LookRoom], counting: bool, at: usize) -> (count: Option<RoomCount>)
    requires
        counting == spec_counting(rooms@),
        at < rooms@.len(),
    ensures
        count == spec_counted(rooms@, at as int),
{
    let room = &rooms[at];
    if room.encrypted || !counting {
        return None;
    }
    let more_may_notify = match (room.level, room.homeserver) {
        (Some(Level::All), Some(RoomMode::Every)) => {
            return Some(RoomCount::Notifying(room.counted));
        },
        (Some(Level::Mentions | Level::Quiet), Some(RoomMode::Every)) => room.beyond_mentions,
        (Some(Level::Mentions | Level::Quiet), Some(RoomMode::Mentions)) => true,
        _ => return None,
    };
    if more_may_notify && room.counted > room.mentions {
        None
    } else {
        Some(RoomCount::Mentions(room.mentions))
    }
}

/// Puts the places of the rooms where a message may wait at the end of `list`,
/// those that are `muted`, or else not, and with a mention where `mentioned`,
/// or else without one.
fn places(rooms: &[LookRoom], counting: bool, muted: bool, mentioned: bool, list: &mut Vec<usize>)
    requires
        counting == spec_counting(rooms@),
    ensures
        final(list)@ == old(list)@ + spec_places(rooms@, muted, mentioned, rooms@.len()),
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            counting == spec_counting(rooms@),
            list@ == old(list)@ + spec_places(rooms@, muted, mentioned, at as nat),
        decreases rooms@.len() - at,
    {
        let room = &rooms[at];
        let waits = match count_of(rooms, counting, at) {
            Some(RoomCount::Notifying(count) | RoomCount::Mentions(count)) => count > 0,
            None => !nothing_waits(room.newest),
        };
        let silenced = room.muted || matches!(room.level, Some(Level::Mute));
        proof {
            lemma_behind(room.newest);
        }
        if waits && muted == silenced && mentioned == (room.mentions > 0) {
            list.push(at);
        }
        at += 1;
        assert(list@ =~= old(list)@ + spec_places(rooms@, muted, mentioned, at as nat));
    }
}

/// Whether a list holds a number.
fn holds(list: &[u64], of: u64) -> (answer: bool)
    ensures
        answer == list@.contains(of),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] list@[k] != of,
        decreases list@.len() - at,
    {
        if list[at] == of {
            return true;
        }
        at += 1;
    }
    false
}

/// What the homeserver's counts of the room at place `at` say of how much
/// notifies there and is unread, for [`Look::counted`]. `rooms` holds all
/// joined rooms of the account.
///
/// - IB-15: at `All`, where the homeserver lets every message through too, its
///   count of what notifies; at `Mentions` and `Quiet`, where it counts
///   mentions, the number of those. `None` where it cannot say: the level and
///   the homeserver's rules do not agree so, or one of them is not known; the
///   room is muted by its level; at `Mentions` and `Quiet` it counts an event
///   that is no mention and may notify here all the same, since it counts no
///   ordinary messages, or since a keyword that does not highlight or a reply
///   in a thread would ([`LookRoom::beyond_mentions`]); the room is encrypted,
///   where it cannot see a mention; and it counts nothing in any of the rooms,
///   as one that sends 0 for each does. `None` for a place that is no room's.
/// - IB-13: the function has no precondition and never panics.
pub fn trusted_count(rooms: &[LookRoom], at: usize) -> (count: Option<RoomCount>)
    ensures
        count == spec_counted(rooms@, at as int),
        // IB-15, case by case. Where it cannot say.
        at >= rooms@.len() ==> count is None,
        at < rooms@.len() && spec_count_is_silent(rooms@[at as int]) ==> count is None,
        (forall|r: int|
            0 <= r < rooms@.len() ==> (#[trigger] rooms@[r]).counted == 0 && rooms@[r].mentions
                == 0) ==> count is None,
        // Where it can, for a room of each kind. What it counts in any room,
        // whatever that one's level, says that it counts for the account.
        forall|r: int|
            0 <= r < rooms@.len() && ((#[trigger] rooms@[r]).counted > 0 || rooms@[r].mentions > 0)
                && at < rooms@.len() && !rooms@[at as int].encrypted ==> {
                let room = rooms@[at as int];
                &&& room.level == Some(Level::All) && room.homeserver == Some(RoomMode::Every)
                    ==> count == Some(
                    RoomCount::Notifying(room.counted),
                )
                // Mentions, where nothing else notifies, or nothing else is
                // counted.
                &&& (room.level == Some(Level::Mentions) || room.level == Some(Level::Quiet)) && (
                room.homeserver == Some(RoomMode::Every) && !room.beyond_mentions || (
                room.homeserver == Some(RoomMode::Every) || room.homeserver == Some(
                    RoomMode::Mentions,
                )) && room.counted <= room.mentions) ==> count == Some(
                    RoomCount::Mentions(room.mentions),
                )
            },
{
    if at >= rooms.len() {
        return None;
    }
    count_of(rooms, counting(rooms), at)
}

/// Decides which of an account's joined rooms, given the latest first, are
/// looked through after a start, and in which order. `rooms` holds all of them,
/// the muted ones too, since the homeserver's counts are judged by all.
///
/// - IB-15: a room is where the homeserver counts an unread event that
///   notifies at the room's level ([`trusted_count`]), or cannot say and the
///   room's newest event leaves open that one waits. Those where it counts a
///   mention come first, then the others, each in the order given. The first
///   [`LOOK_ROOMS`] that are not muted, by `muted` or by their level, are
///   looked through now; the others are left, and after them the muted ones, in
///   the same order.
/// - IB-13: the function has no precondition and never panics.
pub fn to_look(rooms: &[LookRoom]) -> (answer: ToLook)
    ensures
        answer.now@ == spec_look_now(rooms@),
        answer.left@ == spec_look_left(rooms@),
        // IB-15, case by case. At most fifty now, none of them muted in either
        // way, and none that is not muted is left before that.
        answer.now@.len() <= 50,
        forall|k: int|
            0 <= k < answer.now@.len() ==> (#[trigger] answer.now@[k]) < rooms@.len()
                && !rooms@[answer.now@[k] as int].muted && rooms@[answer.now@[k] as int].level
                != Some(Level::Mute),
        forall|k: int|
            0 <= k < answer.left@.len() ==> (#[trigger] answer.left@[k]) < rooms@.len() && (
            rooms@[answer.left@[k] as int].muted || rooms@[answer.left@[k] as int].level == Some(
                Level::Mute,
            ) || answer.now@.len() == 50),
        // In each the homeserver counts something that notifies there, or it
        // cannot say and nothing says that the room is read.
        forall|r: int|
            0 <= r < rooms@.len() && (answer.now@.contains(r as usize) || answer.left@.contains(
                r as usize,
            )) ==> {
                let room = #[trigger] rooms@[r];
                let nowhere = forall|q: int|
                    0 <= q < rooms@.len() ==> (#[trigger] rooms@[q]).counted == 0
                        && rooms@[q].mentions == 0;
                &&& spec_count_is_silent(room) || nowhere ==> !spec_nothing_waits(room.newest)
                &&& !spec_count_is_silent(room) && room.level == Some(Level::All) && room.counted
                    == 0 ==> nowhere
                &&& !spec_count_is_silent(room) && room.level != Some(Level::All) && room.mentions
                    == 0 ==> nowhere
            },
        // And no such room is passed over: one where every message notifies
        // and is counted, one where mentions do and are, and one of which the
        // homeserver cannot say.
        forall|r: int|
            0 <= r < rooms@.len() && !spec_count_is_silent(#[trigger] rooms@[r]) && rooms@[r].level
                == Some(Level::All) && rooms@[r].counted >= 1 ==> answer.now@.contains(r as usize)
                || answer.left@.contains(r as usize),
        forall|r: int|
            0 <= r < rooms@.len() && !spec_count_is_silent(#[trigger] rooms@[r]) && rooms@[r].level
                != Some(Level::All) && rooms@[r].mentions >= 1 ==> answer.now@.contains(r as usize)
                || answer.left@.contains(r as usize),
        forall|r: int|
            0 <= r < rooms@.len() && !spec_nothing_waits((#[trigger] rooms@[r]).newest) && (
            spec_count_is_silent(rooms@[r]) || forall|q: int|
                0 <= q < rooms@.len() ==> (#[trigger] rooms@[q]).counted == 0 && rooms@[q].mentions
                    == 0) ==> answer.now@.contains(r as usize) || answer.left@.contains(r as usize),
        // A room without a mention goes before none with one, and of two
        // alike the first given goes first; so none is there twice. The muted
        // ones come last.
        forall|j: int, k: int|
            0 <= j < k < answer.now@.len() ==> {
                let first = rooms@[(#[trigger] answer.now@[j]) as int];
                let second = rooms@[(#[trigger] answer.now@[k]) as int];
                &&& second.mentions > 0 ==> first.mentions > 0
                &&& (first.mentions > 0 <==> second.mentions > 0) ==> answer.now@[j]
                    < answer.now@[k]
            },
        forall|j: int, k: int|
            0 <= j < answer.now@.len() && 0 <= k < answer.left@.len() ==> {
                let first = rooms@[(#[trigger] answer.now@[j]) as int];
                let second = rooms@[(#[trigger] answer.left@[k]) as int];
                !spec_muted(second) ==> {
                    &&& second.mentions > 0 ==> first.mentions > 0
                    &&& (first.mentions > 0 <==> second.mentions > 0) ==> answer.now@[j]
                        < answer.left@[k]
                }
            },
        forall|j: int, k: int|
            0 <= j < k < answer.left@.len() ==> {
                let first = rooms@[(#[trigger] answer.left@[j]) as int];
                let second = rooms@[(#[trigger] answer.left@[k]) as int];
                &&& spec_muted(first) ==> spec_muted(second)
                &&& spec_muted(first) == spec_muted(second) ==> {
                    &&& second.mentions > 0 ==> first.mentions > 0
                    &&& (first.mentions > 0 <==> second.mentions > 0) ==> answer.left@[j]
                        < answer.left@[k]
                }
            },
{
    let counting = counting(rooms);
    let mut now: Vec<usize> = Vec::new();
    places(rooms, counting, false, true, &mut now);
    places(rooms, counting, false, false, &mut now);
    let mut left: Vec<usize> = Vec::new();
    if now.len() > LOOK_ROOMS {
        left = now.split_off(LOOK_ROOMS);
    }
    places(rooms, counting, true, true, &mut left);
    places(rooms, counting, true, false, &mut left);
    proof {
        assert(now@ =~= spec_look_now(rooms@));
        assert(left@ =~= spec_look_left(rooms@));
        lemma_to_look(rooms@);
        assert forall|r: int| 0 <= r < rooms@.len() implies spec_behind(
            (#[trigger] rooms@[r]).newest,
        ) == !spec_nothing_waits(rooms@[r].newest) && (r as usize) as int == r by {
            lemma_behind(rooms@[r].newest);
        }
        assert forall|r: int|
            #![trigger rooms@[r]]
            0 <= r < rooms@.len() && spec_may_wait(rooms@, r) implies now@.contains(r as usize)
            || left@.contains(r as usize) by {
            assert(spec_may_wait(rooms@, (r as usize) as int));
        }
    }
    ToLook { now, left }
}

/// Decides which events of a walk are unread, and whether what lies further
/// back is read. `walked` holds a room's events from the newest back, without
/// a gap. The function is asked again as the walk goes on.
///
/// - IB-16: an event is read where it or a newer one bears the receipt for the
///   whole room; where it is outside threads, and it or a newer one bears the
///   receipt for the main timeline, or is the account's own and outside
///   threads; and where it is in a thread, and it or a newer one of that thread
///   bears the thread's receipt or is the account's own.
/// - IB-17: whether everything further back is read, and whether everything
///   outside threads is.
/// - IB-13: the function has no precondition and never panics.
pub fn unread_events(walked: &[Walked]) -> (answer: Unread)
    ensures
        answer.events@ == spec_unread_upto(walked@, walked@.len()),
        answer.main_read == spec_main_read(walked@),
        answer.whole_read == spec_whole_read(walked@),
        // IB-16. The newest first, each once, none the account's own and none
        // that a receipt names.
        forall|k: int|
            0 <= k < answer.events@.len() ==> {
                let event = walked@[(#[trigger] answer.events@[k]) as int];
                &&& answer.events@[k] < walked@.len()
                &&& k > 0 ==> answer.events@[k - 1] < answer.events@[k]
                &&& !event.own && !event.whole
                &&& event.thread is None ==> !event.main
                &&& event.thread is Some ==> !event.thread_read
            },
        // What a newer event reads is not among them, one case a line.
        forall|k: int, j: int|
            0 <= k < answer.events@.len() && 0 <= j < answer.events@[k] ==> {
                let event = walked@[(#[trigger] answer.events@[k]) as int];
                let newer = #[trigger] walked@[j];
                &&& !newer.whole
                &&& event.thread is None ==> !newer.main
                &&& event.thread is None && newer.thread is None ==> !newer.own
                &&& event.thread is Some && newer.thread == event.thread ==> !newer.thread_read
                    && !newer.own
            },
        // And nothing else is left out: an event outside threads is among
        // them, unless one up to it says otherwise, and so is a reply.
        forall|i: int|
            0 <= i < walked@.len() && (#[trigger] walked@[i]).thread is None && (forall|j: int|
                0 <= j <= i ==> !(#[trigger] walked@[j]).whole && !walked@[j].main && (
                walked@[j].own ==> walked@[j].thread is Some)) ==> answer.events@.contains(
                i as usize,
            ),
        forall|i: int|
            0 <= i < walked@.len() && (#[trigger] walked@[i]).thread is Some && (forall|j: int|
                0 <= j <= i ==> !(#[trigger] walked@[j]).whole && (walked@[j].thread
                    == walked@[i].thread ==> !walked@[j].thread_read && !walked@[j].own))
                ==> answer.events@.contains(i as usize),
        // IB-17, where nothing was walked, and where the newest event says it.
        walked@.len() == 0 ==> !answer.main_read && !answer.whole_read,
        answer.whole_read ==> answer.main_read,
        walked@.len() > 0 && walked@[0].whole ==> answer.whole_read && answer.events@.len() == 0,
        walked@.len() > 0 && walked@[0].main ==> answer.main_read,
        walked@.len() > 0 && walked@[0].own && walked@[0].thread is None ==> answer.main_read,
{
    let mut events: Vec<usize> = Vec::new();
    let mut whole = false;
    let mut main = false;
    let mut threads: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < walked.len()
        invariant
            at <= walked@.len(),
            events@ == spec_unread_upto(walked@, at as nat),
            whole <==> exists|j: int| 0 <= j < at && (#[trigger] walked@[j]).whole,
            main <==> exists|j: int|
                0 <= j < at && ((#[trigger] walked@[j]).main || walked@[j].own
                    && walked@[j].thread is None),
            forall|root: u64| #[trigger]
                threads@.contains(root) <==> exists|j: int|
                    0 <= j < at && (#[trigger] walked@[j]).thread == Some(root) && (
                    walked@[j].thread_read || walked@[j].own),
        decreases walked@.len() - at,
    {
        let event = walked[at];
        let ghost newer = threads@;
        whole = whole || event.whole;
        let read = match event.thread {
            None => {
                main = main || event.main || event.own;
                main
            },
            Some(root) => {
                main = main || event.main;
                let known = holds(threads.as_slice(), root);
                if !known && (event.thread_read || event.own) {
                    threads.push(root);
                }
                known || event.thread_read || event.own
            },
        };
        proof {
            lemma_read_so_far(walked@, at as int);
            assert(walked@[at as int] == event);
            assert forall|root: u64| #[trigger]
                threads@.contains(root) <==> exists|j: int|
                    0 <= j < at + 1 && (#[trigger] walked@[j]).thread == Some(root) && (
                    walked@[j].thread_read || walked@[j].own) by {
                if newer.contains(root) {
                    let k = choose|k: int| 0 <= k < newer.len() && newer[k] == root;
                    assert(threads@[k] == root);
                } else if event.thread == Some(root) && (event.thread_read || event.own) {
                    assert(threads@[newer.len() as int] == root);
                    assert(walked@[at as int].thread == Some(root));
                }
            }
        }
        if !whole && !read {
            events.push(at);
        }
        at += 1;
    }
    proof {
        lemma_unread_upto(walked@, walked@.len());
        assert forall|k: int, j: int|
            0 <= k < events@.len() && 0 <= j <= events@[k] implies !spec_reads(
            #[trigger] walked@[j],
            walked@[(#[trigger] events@[k]) as int],
        ) by {
            assert(!spec_read(walked@, events@[k] as int));
        }
        assert forall|i: int|
            0 <= i < walked@.len() && !spec_read(walked@, i) implies events@.contains(
            #[trigger] (i as usize),
        ) by {
            assert(!spec_read(walked@, (i as usize) as int));
        }
        if events@.len() > 0 {
            assert(!spec_reads(walked@[0], walked@[events@[0] as int]));
        }
    }
    Unread { events, main_read: whole || main, whole_read: whole }
}

/// Decides whether a look through a room asks for older events.
///
/// - IB-18: it is done where the room's start was reached, where everything
///   further back is read, where as many messages are found as the homeserver
///   counts ([`Look::found`] against a count of what notifies and
///   [`Look::mentions`] against one of mentions), and, where that cannot say or
///   the client does not keep threads apart, where everything outside threads
///   further back is read. Otherwise it asks as long as it has requests left,
///   and leaves the rest to the user once it has none or one failed.
/// - IB-13: the function has no precondition and never panics.
pub fn look_on(look: Look) -> (next: LookNext)
    ensures
        next == spec_look_on(look),
        // IB-18, each answer by itself.
        next is Done <==> look.start_reached || look.whole_read || (look.main_read && (
        look.counted is None || !look.threads_apart)) || (look.counted matches Some(
            RoomCount::Notifying(count),
        ) && count <= look.found) || (look.counted matches Some(RoomCount::Mentions(count)) && count
            <= look.mentions),
        next is Ask ==> look.requests < look.budget && !look.failed,
        next is Further ==> look.requests >= look.budget || look.failed,
{
    let all_found = match look.counted {
        Some(RoomCount::Notifying(count)) => look.found >= count,
        Some(RoomCount::Mentions(count)) => look.mentions >= count,
        None => false,
    };
    let read = look.whole_read || look.main_read && (!look.threads_apart || look.counted.is_none());
    if look.start_reached || read || all_found {
        LookNext::Done
    } else if look.failed || look.requests >= look.budget {
        LookNext::Further
    } else {
        LookNext::Ask
    }
}

/// Whether older messages of a room may still be unread that were not looked
/// for, once a read receipt of the account's own came, from here or from
/// another device: what [`super::InboxRoom::further`] is from then on. `at` is
/// the time of the message the receipt names, as [`super::receipt_seen`] takes
/// it, and `from` that of the oldest event the look went over, or, of a room
/// that was not looked through, of its newest event at the start.
///
/// - IB-22: a receipt for the whole room or for the main timeline takes it back
///   where its message is no older than `from`, since all that was not looked
///   for lies further back. A reply in a thread that was never looked for is
///   then not offered any more. A receipt for a thread, or for an older
///   message, takes nothing back, and none brings it up.
/// - IB-13: the function has no precondition and never panics.
pub fn further_after(further: bool, from: u64, receipt: Receipt, at: u64) -> (stays: bool)
    ensures
        stays == spec_further_after(further, from, receipt, at),
        // IB-22, case by case.
        !further ==> !stays,
        receipt is Whole && from <= at ==> !stays,
        receipt is Main && from <= at ==> !stays,
        receipt is Thread ==> stays == further,
        at < from ==> stays == further,
{
    further && (at < from || matches!(receipt, Receipt::Thread(_)))
}

/// The newest event leaves something behind it exactly where it does not say
/// that nothing waits (IB-15).
proof fn lemma_behind(newest: Option<Walked>)
    ensures
        spec_behind(newest) == !spec_nothing_waits(newest),
{
    if let Some(event) = newest {
        let walked = seq![event];
        assert(walked[0] == event);
        assert(spec_read(walked, 0) == spec_reads(walked[0], walked[0]));
    }
}

/// Whether a room is among the places of one kind.
spec fn spec_placed(rooms: Seq<LookRoom>, muted: bool, mentioned: bool, r: int) -> bool {
    &&& spec_may_wait(rooms, r)
    &&& muted == spec_muted(rooms[r])
    &&& mentioned == (rooms[r].mentions > 0)
}

/// The places of one kind: each such room, in order, and no other (IB-15).
proof fn lemma_places(rooms: Seq<LookRoom>, muted: bool, mentioned: bool, n: nat)
    requires
        n <= rooms.len() <= usize::MAX,
    ensures
        ({
            let list = spec_places(rooms, muted, mentioned, n);
            &&& forall|k: int|
                0 <= k < list.len() ==> (#[trigger] list[k]) < n && spec_placed(
                    rooms,
                    muted,
                    mentioned,
                    list[k] as int,
                )
            &&& forall|j: int, k: int|
                0 <= j < k < list.len() ==> (#[trigger] list[j]) < (#[trigger] list[k])
            &&& forall|r: usize|
                r < n && #[trigger] spec_placed(rooms, muted, mentioned, r as int)
                    ==> list.contains(r)
        }),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_places(rooms, muted, mentioned, m);
        let before = spec_places(rooms, muted, mentioned, m);
        let list = spec_places(rooms, muted, mentioned, n);
        assert forall|r: usize|
            r < n && #[trigger] spec_placed(
                rooms,
                muted,
                mentioned,
                r as int,
            ) implies list.contains(r) by {
            if r < m {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == r;
                assert(list[k] == r);
            } else {
                assert(list.last() == r);
            }
        }
    }
}

/// Whether the room at place `a` goes before the one at place `b` among those
/// that are muted, or among the others: one with a mention before one without,
/// and else the first given (IB-15).
spec fn spec_ahead(rooms: Seq<LookRoom>, a: usize, b: usize) -> bool {
    &&& rooms[b as int].mentions > 0 ==> rooms[a as int].mentions > 0
    &&& (rooms[a as int].mentions > 0 <==> rooms[b as int].mentions > 0) ==> a < b
}

/// The rooms where a message may wait, of those that are muted or of the
/// others (IB-15).
proof fn lemma_waiting_rooms(rooms: Seq<LookRoom>, muted: bool)
    requires
        rooms.len() <= usize::MAX,
    ensures
        ({
            let list = spec_waiting_rooms(rooms, muted);
            &&& forall|k: int|
                0 <= k < list.len() ==> (#[trigger] list[k]) < rooms.len() && spec_may_wait(
                    rooms,
                    list[k] as int,
                ) && spec_muted(rooms[list[k] as int]) == muted
            &&& forall|j: int, k: int|
                0 <= j < k < list.len() ==> spec_ahead(
                    rooms,
                    #[trigger] list[j],
                    #[trigger] list[k],
                )
            &&& forall|r: usize|
                r < rooms.len() && #[trigger] spec_may_wait(rooms, r as int) && spec_muted(
                    rooms[r as int],
                ) == muted ==> list.contains(r)
        }),
{
    let list = spec_waiting_rooms(rooms, muted);
    let first = spec_places(rooms, muted, true, rooms.len());
    let rest = spec_places(rooms, muted, false, rooms.len());
    lemma_places(rooms, muted, true, rooms.len());
    lemma_places(rooms, muted, false, rooms.len());
    assert forall|r: usize|
        r < rooms.len() && #[trigger] spec_may_wait(rooms, r as int) && spec_muted(rooms[r as int])
            == muted implies list.contains(r) by {
        let mentioned = rooms[r as int].mentions > 0;
        assert(spec_placed(rooms, muted, mentioned, r as int));
        if mentioned {
            let k = choose|k: int| 0 <= k < first.len() && first[k] == r;
            assert(list[k] == r);
        } else {
            let k = choose|k: int| 0 <= k < rest.len() && rest[k] == r;
            assert(list[first.len() + k] == r);
        }
    }
}

/// The rooms looked through now and those left: every room where a message may
/// wait and no other, each kind in its order (IB-15).
proof fn lemma_to_look(rooms: Seq<LookRoom>)
    requires
        rooms.len() <= usize::MAX,
    ensures
        ({
            let now = spec_look_now(rooms);
            let left = spec_look_left(rooms);
            &&& now.len() <= 50
            &&& forall|k: int|
                0 <= k < now.len() ==> (#[trigger] now[k]) < rooms.len() && spec_may_wait(
                    rooms,
                    now[k] as int,
                ) && !spec_muted(rooms[now[k] as int])
            &&& forall|k: int|
                0 <= k < left.len() ==> (#[trigger] left[k]) < rooms.len() && spec_may_wait(
                    rooms,
                    left[k] as int,
                ) && (spec_muted(rooms[left[k] as int]) || now.len() == 50)
            &&& forall|r: usize|
                r < rooms.len() && #[trigger] spec_may_wait(rooms, r as int) ==> now.contains(r)
                    || left.contains(r)
            &&& forall|j: int, k: int|
                0 <= j < k < now.len() ==> spec_ahead(rooms, #[trigger] now[j], #[trigger] now[k])
            &&& forall|j: int, k: int|
                0 <= j < now.len() && 0 <= k < left.len() && !spec_muted(rooms[left[k] as int])
                    ==> spec_ahead(rooms, #[trigger] now[j], #[trigger] left[k])
            &&& forall|j: int, k: int|
                0 <= j < k < left.len() ==> {
                    let first = rooms[(#[trigger] left[j]) as int];
                    let second = rooms[(#[trigger] left[k]) as int];
                    &&& spec_muted(first) ==> spec_muted(second)
                    &&& spec_muted(first) == spec_muted(second) ==> spec_ahead(
                        rooms,
                        left[j],
                        left[k],
                    )
                }
        }),
{
    let all = spec_waiting_rooms(rooms, false);
    let muted = spec_waiting_rooms(rooms, true);
    let now = spec_look_now(rooms);
    let left = spec_look_left(rooms);
    let n = now.len() as int;
    let others = all.len() - n;
    lemma_waiting_rooms(rooms, false);
    lemma_waiting_rooms(rooms, true);
    assert(forall|k: int| 0 <= k < n ==> #[trigger] now[k] == all[k]);
    assert(left.len() == others + muted.len());
    assert forall|k: int| 0 <= k < left.len() implies #[trigger] left[k] == if k < others {
        all[n + k]
    } else {
        muted[k - others]
    } by {}
    assert forall|r: usize|
        r < rooms.len() && #[trigger] spec_may_wait(rooms, r as int) implies now.contains(r)
        || left.contains(r) by {
        if spec_muted(rooms[r as int]) {
            let k = choose|k: int| 0 <= k < muted.len() && muted[k] == r;
            assert(left[others + k] == r);
        } else {
            let k = choose|k: int| 0 <= k < all.len() && all[k] == r;
            if k < n {
                assert(now[k] == r);
            } else {
                assert(left[k - n] == r);
            }
        }
    }
}

/// The unread events of a walk up to a place: each, in order, and no other
/// (IB-16).
proof fn lemma_unread_upto(walked: Seq<Walked>, n: nat)
    requires
        n <= walked.len() <= usize::MAX,
    ensures
        ({
            let list = spec_unread_upto(walked, n);
            &&& forall|k: int|
                0 <= k < list.len() ==> (#[trigger] list[k]) < n && !spec_read(
                    walked,
                    list[k] as int,
                )
            &&& forall|j: int, k: int|
                0 <= j < k < list.len() ==> (#[trigger] list[j]) < (#[trigger] list[k])
            &&& forall|i: usize|
                i < n && !#[trigger] spec_read(walked, i as int) ==> list.contains(i)
        }),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_unread_upto(walked, m);
        let before = spec_unread_upto(walked, m);
        let list = spec_unread_upto(walked, n);
        assert forall|i: usize|
            i < n && !#[trigger] spec_read(walked, i as int) implies list.contains(i) by {
            if i < m {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(list[k] == i);
            } else {
                assert(list.last() == i);
            }
        }
    }
}

/// Whether an event is read by what is known of it and of the newer ones, the
/// receipt for the whole room apart (IB-16).
spec fn spec_read_here(walked: Seq<Walked>, at: int) -> bool {
    exists|j: int|
        0 <= j <= at && match walked[at].thread {
            None => (#[trigger] walked[j]).main || walked[j].own && walked[j].thread is None,
            Some(root) => walked[j].thread == Some(root) && (walked[j].thread_read
                || walked[j].own),
        }
}

/// An event is read by the receipt for the whole room, or as
/// [`spec_read_here`] says (IB-16).
proof fn lemma_read_so_far(walked: Seq<Walked>, at: int)
    requires
        0 <= at < walked.len(),
    ensures
        spec_read(walked, at) <==> spec_read_here(walked, at) || exists|j: int|
            0 <= j <= at && (#[trigger] walked[j]).whole,
{
    let event = walked[at];
    if spec_read_here(walked, at) {
        let j = choose|j: int|
            0 <= j <= at && match walked[at].thread {
                None => (#[trigger] walked[j]).main || walked[j].own && walked[j].thread is None,
                Some(root) => walked[j].thread == Some(root) && (walked[j].thread_read
                    || walked[j].own),
            };
        assert(spec_reads(walked[j], event));
    }
    if exists|j: int| 0 <= j <= at && (#[trigger] walked[j]).whole {
        let j = choose|j: int| 0 <= j <= at && (#[trigger] walked[j]).whole;
        assert(spec_reads(walked[j], event));
    }
}

/// The answers for an event depend on it and the newer ones alone (IB-16).
proof fn lemma_read_prefix(one: Seq<Walked>, other: Seq<Walked>, i: int)
    requires
        0 <= i < one.len(),
        i < other.len(),
        forall|j: int| 0 <= j <= i ==> #[trigger] one[j] == other[j],
    ensures
        spec_read(one, i) == spec_read(other, i),
{
    if spec_read(one, i) {
        let j = choose|j: int| 0 <= j <= i && #[trigger] spec_reads(one[j], one[i]);
        assert(spec_reads(other[j], other[i]));
    }
    if spec_read(other, i) {
        let j = choose|j: int| 0 <= j <= i && #[trigger] spec_reads(other[j], other[i]);
        assert(one[j] == other[j]);
        assert(spec_reads(one[j], one[i]));
    }
}

/// A walk that begins like another has the same unread events up to there, and
/// after them only ones further back (IB-16).
proof fn lemma_unread_prefix(one: Seq<Walked>, other: Seq<Walked>, m: nat)
    requires
        one.len() <= other.len() <= usize::MAX,
        m <= other.len(),
        forall|j: int| 0 <= j < one.len() ==> #[trigger] one[j] == other[j],
    ensures
        m <= one.len() ==> spec_unread_upto(other, m) == spec_unread_upto(one, m),
        m >= one.len() ==> {
            let short = spec_unread_upto(one, one.len());
            let long = spec_unread_upto(other, m);
            &&& short.len() <= long.len()
            &&& long.take(short.len() as int) =~= short
            &&& forall|k: int| short.len() <= k < long.len() ==> one.len() <= #[trigger] long[k]
        },
    decreases m,
{
    if m > 0 {
        lemma_unread_prefix(one, other, (m - 1) as nat);
        if m <= one.len() {
            lemma_read_prefix(one, other, m - 1);
        }
    }
}

/// IB-15 in values, eight rooms of an account that the homeserver counts for,
/// in all of which every message notifies, here and by the homeserver: the one
/// with a mention goes first; then the one with a count, an encrypted one whose
/// newest event is unread, one of which no event is known, and one whose newest
/// event is the account's own reply in a thread, which reads nothing outside
/// it. One that is encrypted and read up to its newest event and one that is
/// counted 0 are left out, and a muted one is left for later. Where the
/// homeserver counts nothing in any room, its 0 says nothing.
pub proof fn lemma_ib15_in_values()
    ensures
        ({
            let new = spec_heard(None);
            let seen = Walked { main: true, ..new };
            let replied = Walked { own: true, ..spec_heard(Some(1)) };
            let of = |encrypted: bool, newest: Option<Walked>, counted: u64, mentions: u64|
                LookRoom {
                    muted: false,
                    level: Some(Level::All),
                    homeserver: Some(RoomMode::Every),
                    beyond_mentions: false,
                    encrypted,
                    newest,
                    counted,
                    mentions,
                };
            let rooms = seq![
                of(false, Some(new), 2, 0),
                of(true, Some(new), 0, 0),
                of(false, Some(new), 1, 1),
                of(true, Some(seen), 0, 0),
                of(false, Some(new), 0, 0),
                LookRoom { muted: true, ..of(false, Some(new), 5, 5) },
                of(true, None, 0, 0),
                of(true, Some(replied), 0, 0),
            ];
            let uncounted = seq![
                of(false, Some(new), 0, 0),
                of(false, Some(seen), 0, 0),
                LookRoom { muted: true, ..of(false, Some(new), 0, 0) },
                of(false, None, 0, 0),
            ];
            &&& spec_look_now(rooms) == seq![2usize, 0, 1, 6, 7]
            &&& spec_look_left(rooms) == seq![5usize]
            &&& spec_counted(rooms, 0) == Some(RoomCount::Notifying(2))
            &&& spec_counted(rooms, 4) == Some(RoomCount::Notifying(0))
            &&& spec_counted(rooms, 1) is None
            &&& spec_look_now(uncounted) == seq![0usize, 3]
            &&& spec_look_left(uncounted) == seq![2usize]
            &&& spec_counted(uncounted, 0) is None
        }),
{
    let new = spec_heard(None);
    let seen = Walked { main: true, ..new };
    let replied = Walked { own: true, ..spec_heard(Some(1)) };
    let of = |encrypted: bool, newest: Option<Walked>, counted: u64, mentions: u64|
        LookRoom {
            muted: false,
            level: Some(Level::All),
            homeserver: Some(RoomMode::Every),
            beyond_mentions: false,
            encrypted,
            newest,
            counted,
            mentions,
        };
    let rooms = seq![
        of(false, Some(new), 2, 0),
        of(true, Some(new), 0, 0),
        of(false, Some(new), 1, 1),
        of(true, Some(seen), 0, 0),
        of(false, Some(new), 0, 0),
        LookRoom { muted: true, ..of(false, Some(new), 5, 5) },
        of(true, None, 0, 0),
        of(true, Some(replied), 0, 0),
    ];
    let uncounted = seq![
        of(false, Some(new), 0, 0),
        of(false, Some(seen), 0, 0),
        LookRoom { muted: true, ..of(false, Some(new), 0, 0) },
        of(false, None, 0, 0),
    ];
    lemma_behind(Some(new));
    lemma_behind(Some(seen));
    lemma_behind(Some(replied));
    lemma_behind(None);
    assert(rooms[0].counted == 2);
    assert(spec_counting(rooms));
    assert(!spec_counting(uncounted));
    reveal_with_fuel(spec_places, 9);
    assert(spec_waiting_rooms(rooms, false) =~= seq![2usize, 0, 1, 6, 7]);
    assert(spec_waiting_rooms(rooms, true) =~= seq![5usize]);
    assert(spec_waiting_rooms(uncounted, false) =~= seq![0usize, 3]);
    assert(spec_waiting_rooms(uncounted, true) =~= seq![2usize]);
    assert(spec_look_left(rooms) =~= seq![5usize]);
    assert(spec_look_left(uncounted) =~= seq![2usize]);
}

/// IB-15 in values, eighteen rooms whose levels and whose homeserver's rules
/// differ. In a busy one where only mentions notify, 200 events are counted and
/// no mention: it is passed over, also where it is the account's only room.
/// Where a keyword without a highlight notifies there too, one of the 200 may
/// hold it, so the newest event decides, and so it does with a mention among
/// what is counted; where nothing but mentions is, their number is right again;
/// and where every message notifies, a keyword changes nothing. A room with a
/// mention among five events is looked through for that one; one where every
/// message notifies, for all three counted. Where another client set a room to
/// mentions alone and every message notifies here, or muted it there, the counts
/// say nothing and the newest event decides, as it does where the level is not
/// known. Where mentions alone are counted, nothing counted is nothing waiting,
/// and two events of which one is a mention leave it to the newest event. A room
/// that is muted by its level is never looked through now, whatever `muted`
/// says.
pub proof fn lemma_ib15_the_levels_in_values()
    ensures
        ({
            let new = Some(spec_heard(None));
            let seen = Some(Walked { main: true, ..spec_heard(None) });
            let of = |
                level: Level,
                homeserver: RoomMode,
                newest: Option<Walked>,
                counted: u64,
                mentions: u64,
            |
                LookRoom {
                    muted: false,
                    level: Some(level),
                    homeserver: Some(homeserver),
                    beyond_mentions: false,
                    encrypted: false,
                    newest,
                    counted,
                    mentions,
                };
            let busy = of(Level::Mentions, RoomMode::Every, new, 200, 0);
            let rooms = seq![
                busy,
                of(Level::Mentions, RoomMode::Every, seen, 5, 1),
                of(Level::All, RoomMode::Every, seen, 3, 0),
                of(Level::All, RoomMode::Mentions, new, 0, 0),
                of(Level::All, RoomMode::Nothing, seen, 0, 0),
                of(Level::Mentions, RoomMode::Mentions, new, 0, 0),
                of(Level::Quiet, RoomMode::Mentions, new, 2, 1),
                of(Level::Mute, RoomMode::Every, new, 5, 5),
                LookRoom { encrypted: true, ..of(Level::Mentions, RoomMode::Every, new, 0, 0) },
                LookRoom { muted: true, ..busy },
                LookRoom { muted: true, ..of(Level::All, RoomMode::Every, new, 4, 0) },
                LookRoom { level: None, ..of(Level::All, RoomMode::Every, new, 7, 0) },
                of(Level::Quiet, RoomMode::Every, new, 60, 0),
                LookRoom { beyond_mentions: true, ..busy },
                LookRoom { beyond_mentions: true, newest: seen, ..busy },
                LookRoom { beyond_mentions: true, ..of(Level::Quiet, RoomMode::Every, new, 9, 1) },
                LookRoom { beyond_mentions: true, ..of(Level::Quiet, RoomMode::Every, seen, 2, 2) },
                LookRoom { beyond_mentions: true, ..of(Level::All, RoomMode::Every, seen, 8, 1) },
            ];
            &&& spec_look_now(rooms) == seq![1usize, 6, 15, 16, 17, 2, 3, 8, 11, 13]
            &&& spec_look_left(rooms) == seq![7usize, 10]
            &&& spec_counted(rooms, 0) == Some(RoomCount::Mentions(0))
            &&& spec_counted(rooms, 1) == Some(RoomCount::Mentions(1))
            &&& spec_counted(rooms, 2) == Some(RoomCount::Notifying(3))
            &&& spec_counted(rooms, 3) is None
            &&& spec_counted(rooms, 5) == Some(RoomCount::Mentions(0))
            &&& spec_counted(rooms, 6) is None
            &&& spec_counted(rooms, 7) is None
            &&& spec_counted(rooms, 12) == Some(RoomCount::Mentions(0))
            &&& spec_counted(rooms, 13) is None
            &&& spec_counted(rooms, 14) is None
            &&& spec_counted(rooms, 15) is None
            &&& spec_counted(rooms, 16) == Some(RoomCount::Mentions(2))
            &&& spec_counted(rooms, 17) == Some(RoomCount::Notifying(8))
            &&& spec_counted(seq![busy], 0) == Some(RoomCount::Mentions(0))
            &&& spec_look_now(seq![busy]) == Seq::<usize>::empty()
            &&& spec_look_left(seq![busy]) == Seq::<usize>::empty()
        }),
{
    let new = Some(spec_heard(None));
    let seen = Some(Walked { main: true, ..spec_heard(None) });
    let of = |
        level: Level,
        homeserver: RoomMode,
        newest: Option<Walked>,
        counted: u64,
        mentions: u64,
    |
        LookRoom {
            muted: false,
            level: Some(level),
            homeserver: Some(homeserver),
            beyond_mentions: false,
            encrypted: false,
            newest,
            counted,
            mentions,
        };
    let busy = of(Level::Mentions, RoomMode::Every, new, 200, 0);
    let rooms = seq![
        busy,
        of(Level::Mentions, RoomMode::Every, seen, 5, 1),
        of(Level::All, RoomMode::Every, seen, 3, 0),
        of(Level::All, RoomMode::Mentions, new, 0, 0),
        of(Level::All, RoomMode::Nothing, seen, 0, 0),
        of(Level::Mentions, RoomMode::Mentions, new, 0, 0),
        of(Level::Quiet, RoomMode::Mentions, new, 2, 1),
        of(Level::Mute, RoomMode::Every, new, 5, 5),
        LookRoom { encrypted: true, ..of(Level::Mentions, RoomMode::Every, new, 0, 0) },
        LookRoom { muted: true, ..busy },
        LookRoom { muted: true, ..of(Level::All, RoomMode::Every, new, 4, 0) },
        LookRoom { level: None, ..of(Level::All, RoomMode::Every, new, 7, 0) },
        of(Level::Quiet, RoomMode::Every, new, 60, 0),
        LookRoom { beyond_mentions: true, ..busy },
        LookRoom { beyond_mentions: true, newest: seen, ..busy },
        LookRoom { beyond_mentions: true, ..of(Level::Quiet, RoomMode::Every, new, 9, 1) },
        LookRoom { beyond_mentions: true, ..of(Level::Quiet, RoomMode::Every, seen, 2, 2) },
        LookRoom { beyond_mentions: true, ..of(Level::All, RoomMode::Every, seen, 8, 1) },
    ];
    lemma_behind(new);
    lemma_behind(seen);
    assert(spec_counting(rooms));
    assert(spec_counting(seq![busy]));
    reveal_with_fuel(spec_places, 19);
    assert(spec_places(rooms, false, true, 18) =~= seq![1usize, 6, 15, 16, 17]);
    assert(spec_places(rooms, false, false, 18) =~= seq![2usize, 3, 8, 11, 13]);
    assert(spec_places(rooms, true, true, 18) =~= seq![7usize]);
    assert(spec_places(rooms, true, false, 18) =~= seq![10usize]);
    assert(spec_waiting_rooms(rooms, false) =~= seq![1usize, 6, 15, 16, 17, 2, 3, 8, 11, 13]);
    assert(spec_waiting_rooms(rooms, true) =~= seq![7usize, 10]);
}

/// IB-15, against what the counts are of (D500, NL-3). Of a room's unread
/// messages `ordinary` notify at `All` alone; `named` at `Mentions` too, without
/// a highlight, as a keyword's rule may have it or a reply in a thread that
/// `messages.threads.notify` lets through; `mentions` are highlighted; and `unreported`
/// are counted by the homeserver and notify nowhere here, as a reply in a thread
/// that the user does not follow. Given that the shell tells the room's mode and
/// that there may be `named` ones, a count that is trusted is the number of
/// those that notify at the room's level, at `All` with the unreported ones; and
/// a room is passed over by a count only where nothing that notifies waits.
pub proof fn lemma_ib15_the_count_is_of_what_notifies(
    rooms: Seq<LookRoom>,
    r: int,
    level: Level,
    mode: RoomMode,
    ordinary: nat,
    named: nat,
    mentions: nat,
    unreported: nat,
)
    requires
        0 <= r < rooms.len(),
        !rooms[r].encrypted,
        rooms[r].level == Some(level),
        rooms[r].homeserver == Some(mode),
        named > 0 ==> rooms[r].beyond_mentions,
        rooms[r].counted == match mode {
            RoomMode::Every => ordinary + named + mentions + unreported,
            RoomMode::Mentions => named + mentions + unreported,
            RoomMode::Nothing => 0,
        },
        rooms[r].mentions == match mode {
            RoomMode::Every | RoomMode::Mentions => mentions,
            RoomMode::Nothing => 0,
        },
    ensures
        ({
            let notifies = match level {
                Level::All => ordinary + named + mentions,
                Level::Mentions | Level::Quiet => named + mentions,
                Level::Mute => 0,
            };
            &&& spec_counted(rooms, r) matches Some(count) ==> {
                &&& spec_number(count) == notifies + if level is All {
                    unreported
                } else {
                    0
                }
                &&& count is Mentions ==> spec_number(count) == mentions
                &&& count is Notifying ==> level is All
                &&& !spec_may_wait(rooms, r) ==> notifies == 0
            }
            // And where the homeserver counts for the account, it is trusted
            // wherever it counts all that notifies and that can be told.
            &&& spec_counting(rooms) && match level {
                Level::All => mode is Every,
                Level::Mentions | Level::Quiet => mode is Every && !rooms[r].beyond_mentions || !(
                mode is Nothing) && rooms[r].counted == mentions,
                Level::Mute => false,
            } ==> spec_counted(rooms, r) is Some
        }),
{
}

/// IB-15, against IB-16 to IB-18: a room that the homeserver cannot count is
/// passed over exactly where a look through it would end at its newest event
/// with nothing found, whether the client keeps threads apart or not. And the
/// newest event says so in the literal terms of [`to_look`].
pub proof fn lemma_ib15_as_a_look_would_say(
    rooms: Seq<LookRoom>,
    r: int,
    event: Walked,
    threads_apart: bool,
)
    requires
        0 <= r < rooms.len(),
        rooms[r].newest == Some(event),
        spec_counted(rooms, r) is None,
    ensures
        ({
            let walked = seq![event];
            let look = Look {
                requests: 0,
                budget: LOOK_REQUESTS,
                failed: false,
                start_reached: false,
                whole_read: spec_whole_read(walked),
                main_read: spec_main_read(walked),
                threads_apart,
                counted: None,
                found: 0,
                mentions: 0,
            };
            &&& !spec_may_wait(rooms, r) <==> spec_unread_upto(walked, 1).len() == 0
                && spec_look_on(look) is Done
            &&& spec_nothing_waits(Some(event)) <==> !spec_behind(Some(event))
        }),
{
    let walked = seq![event];
    lemma_behind(Some(event));
    assert(walked[0] == event);
    reveal_with_fuel(spec_unread_upto, 2);
}

/// IB-15, what it may miss: in a room that is passed over by its newest event,
/// every event of any walk that begins with it is read, but for replies in
/// threads; and those too, where the newest event bears the receipt for the
/// whole room.
pub proof fn lemma_ib15_only_replies_are_passed_over(
    rooms: Seq<LookRoom>,
    r: int,
    walked: Seq<Walked>,
    i: int,
)
    requires
        0 <= r < rooms.len(),
        0 <= i < walked.len(),
        rooms[r].newest == Some(walked[0]),
        spec_counted(rooms, r) is None,
        !spec_may_wait(rooms, r),
    ensures
        walked[i].thread is None || walked[0].whole ==> spec_read(walked, i),
        i == 0 ==> spec_read(walked, i),
{
    lemma_behind(rooms[r].newest);
    if walked[i].thread is None || walked[0].whole || i == 0 {
        assert(spec_reads(walked[0], walked[i]));
    }
}

/// IB-16, over time: a longer walk changes no earlier answer. Its answer
/// starts with that of the shorter one, and what follows is further back.
pub proof fn lemma_ib16_a_longer_walk_changes_nothing(walked: Seq<Walked>, more: Seq<Walked>)
    requires
        walked.len() + more.len() <= usize::MAX,
    ensures
        ({
            let short = spec_unread_upto(walked, walked.len());
            let long = spec_unread_upto(walked + more, (walked + more).len());
            &&& short.len() <= long.len()
            &&& long.take(short.len() as int) == short
            &&& forall|k: int| short.len() <= k < long.len() ==> walked.len() <= #[trigger] long[k]
        }),
{
    lemma_unread_prefix(walked, walked + more, (walked + more).len());
}

/// IB-16, as a relation: of two events outside threads, or in one thread, the
/// older is read if the newer is.
pub proof fn lemma_ib16_what_is_read_is_read_further_back(walked: Seq<Walked>, i: int, k: int)
    requires
        0 <= i <= k < walked.len(),
        walked[i].thread == walked[k].thread,
        spec_read(walked, i),
    ensures
        spec_read(walked, k),
{
    let j = choose|j: int| 0 <= j <= i && #[trigger] spec_reads(walked[j], walked[i]);
    assert(spec_reads(walked[j], walked[k]));
}

/// An event of a walk that no receipt names and the account did not send, for
/// the examples below.
pub closed spec fn spec_heard(thread: Option<u64>) -> Walked {
    Walked { whole: false, main: false, thread_read: false, own: false, thread }
}

/// Which of the first five events of a walk are read, spelled out.
proof fn lemma_five(walked: Seq<Walked>)
    ensures
        forall|i: int|
            0 <= i < 5 && i < walked.len() ==> (#[trigger] spec_read(walked, i) <==> spec_reads(
                walked[0],
                walked[i],
            ) || i >= 1 && spec_reads(walked[1], walked[i]) || i >= 2 && spec_reads(
                walked[2],
                walked[i],
            ) || i >= 3 && spec_reads(walked[3], walked[i]) || i >= 4 && spec_reads(
                walked[4],
                walked[i],
            )),
{
}

/// IB-16 in values, each walk from the newest event: what the receipt for the
/// main timeline, for a thread and for the whole room read, and the account's
/// own message outside threads and in one.
pub proof fn lemma_ib16_in_values()
    ensures
        ({
            let said = spec_heard(None);
            let reply = spec_heard(Some(1));
            let other = spec_heard(Some(2));
            let unread = |walked: Seq<Walked>| spec_unread_upto(walked, walked.len());
            &&& unread(seq![said, reply, Walked { main: true, ..said }, said, reply]) == seq![
                0usize,
                1,
                4,
            ]
            // The main timeline's receipt on a reply: the reply is unread, and
            // what is outside threads further back is read.
            &&& unread(seq![said, Walked { main: true, ..reply }, said, reply]) == seq![
                0usize,
                1,
                3,
            ]
            &&& unread(seq![reply, Walked { thread_read: true, ..reply }, reply, other, said])
                == seq![0usize, 3, 4]
            &&& unread(seq![said, reply, Walked { whole: true, ..said }, said, reply]) == seq![
                0usize,
                1,
            ]
            &&& unread(seq![said, Walked { own: true, ..said }, said, reply]) == seq![0usize, 3]
            &&& unread(seq![reply, Walked { own: true, ..reply }, reply, other, said]) == seq![
                0usize,
                3,
                4,
            ]
            &&& unread(Seq::empty()) == Seq::<usize>::empty()
        }),
{
    let said = spec_heard(None);
    let reply = spec_heard(Some(1));
    let other = spec_heard(Some(2));
    reveal_with_fuel(spec_unread_upto, 6);
    let walked = seq![said, reply, Walked { main: true, ..said }, said, reply];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 5) =~= seq![0usize, 1, 4]);
    let walked = seq![said, Walked { main: true, ..reply }, said, reply];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 4) =~= seq![0usize, 1, 3]);
    let walked = seq![reply, Walked { thread_read: true, ..reply }, reply, other, said];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 5) =~= seq![0usize, 3, 4]);
    let walked = seq![said, reply, Walked { whole: true, ..said }, said, reply];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 5) =~= seq![0usize, 1]);
    let walked = seq![said, Walked { own: true, ..said }, said, reply];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 4) =~= seq![0usize, 3]);
    let walked = seq![reply, Walked { own: true, ..reply }, reply, other, said];
    lemma_five(walked);
    assert(spec_unread_upto(walked, 5) =~= seq![0usize, 3, 4]);
}

/// IB-17, what it promises: whatever the walk brings after the whole is read
/// is read, and what it brings outside threads after the main timeline is.
pub proof fn lemma_ib17_what_is_further_back_is_read(walked: Seq<Walked>, more: Seq<Walked>, i: int)
    requires
        walked.len() <= i < walked.len() + more.len(),
    ensures
        spec_whole_read(walked) ==> spec_read(walked + more, i),
        spec_main_read(walked) && (walked + more)[i].thread is None ==> spec_read(walked + more, i),
{
    let all = walked + more;
    if spec_whole_read(walked) {
        let j = choose|j: int| 0 <= j < walked.len() && (#[trigger] walked[j]).whole;
        assert(spec_reads(all[j], all[i]));
    }
    if spec_main_read(walked) && all[i].thread is None {
        let j = choose|j: int|
            0 <= j < walked.len() && ((#[trigger] walked[j]).whole || walked[j].main
                || walked[j].own && walked[j].thread is None);
        assert(spec_reads(all[j], all[i]));
    }
}

/// IB-17, and no sooner: where it is not so, the next event would be unread, if
/// nothing is known of it: one outside threads, or a reply in a thread that the
/// walk did not meet.
pub proof fn lemma_ib17_and_no_sooner(walked: Seq<Walked>, thread: Option<u64>)
    requires
        forall|j: int|
            0 <= j < walked.len() && thread is Some ==> (#[trigger] walked[j]).thread != thread,
    ensures
        ({
            let read = spec_read(walked.push(spec_heard(thread)), walked.len() as int);
            &&& thread is None ==> read == spec_main_read(walked)
            &&& thread is Some ==> read == spec_whole_read(walked)
        }),
{
    let last = spec_heard(thread);
    let all = walked.push(last);
    let n = walked.len() as int;
    lemma_read_so_far(all, n);
    assert(all[n] == last);
    assert(forall|j: int| 0 <= j < n ==> #[trigger] all[j] == walked[j]);
    if spec_main_read(walked) {
        let j = choose|j: int|
            0 <= j < walked.len() && ((#[trigger] walked[j]).whole || walked[j].main
                || walked[j].own && walked[j].thread is None);
        assert(all[j] == walked[j]);
    }
    if spec_whole_read(walked) {
        let j = choose|j: int| 0 <= j < walked.len() && (#[trigger] walked[j]).whole;
        assert(all[j] == walked[j]);
    }
}

/// IB-18 in values: a room with a count of two goes on after one is found, also
/// past the main timeline's receipt, since the other may be in a thread, and
/// is done with two; one that cannot be counted is done at that receipt, and so
/// is one that is counted where the client does not keep threads apart; and
/// after three requests, or ten of the user's, or one that failed, the rest is
/// left to the user. One with a count of one mention is not done with three
/// messages that are none, as replies in a thread that the user follows, and is
/// with the mention.
pub proof fn lemma_ib18_in_values()
    ensures
        ({
            let first = Look {
                requests: 1,
                budget: LOOK_REQUESTS,
                failed: false,
                start_reached: false,
                whole_read: false,
                main_read: false,
                threads_apart: true,
                counted: Some(RoomCount::Notifying(2)),
                found: 1,
                mentions: 1,
            };
            let mention = Look {
                counted: Some(RoomCount::Mentions(1)),
                found: 3,
                mentions: 0,
                ..first
            };
            &&& spec_look_on(first) is Ask
            &&& spec_look_on(Look { main_read: true, ..first }) is Ask
            &&& spec_look_on(Look { main_read: true, threads_apart: false, ..first }) is Done
            &&& spec_look_on(Look { threads_apart: false, ..first }) is Ask
            &&& spec_look_on(Look { failed: true, ..first }) is Further
            &&& spec_look_on(Look { failed: true, found: 2, ..first }) is Done
            &&& spec_look_on(Look { found: 2, ..first }) is Done
            &&& spec_look_on(Look { whole_read: true, ..first }) is Done
            &&& spec_look_on(Look { start_reached: true, ..first }) is Done
            &&& spec_look_on(Look { counted: None, ..first }) is Ask
            &&& spec_look_on(Look { counted: None, main_read: true, ..first }) is Done
            &&& spec_look_on(Look { requests: 2, ..first }) is Ask
            &&& spec_look_on(Look { requests: 3, ..first }) is Further
            &&& spec_look_on(Look { requests: 3, found: 2, ..first }) is Done
            &&& spec_look_on(Look { requests: 9, budget: LOOK_FURTHER, ..first }) is Ask
            &&& spec_look_on(Look { requests: 10, budget: LOOK_FURTHER, ..first }) is Further
            &&& spec_look_on(mention) is Ask
            &&& spec_look_on(Look { requests: 3, ..mention }) is Further
            &&& spec_look_on(Look { main_read: true, ..mention }) is Ask
            &&& spec_look_on(Look { found: 4, mentions: 1, ..mention }) is Done
            &&& spec_look_on(Look { counted: Some(RoomCount::Mentions(0)), ..mention }) is Done
            &&& spec_look_on(Look { mentions: 9, ..first }) is Ask
        }),
{
}

/// IB-18, it ends: with nothing else changed but the requests made, a look
/// that asks does so for at most its budget, and never after one that failed,
/// and one that is done was so before them.
pub proof fn lemma_ib18_requests_only_end_it(look: Look, requests: u32, failed: bool)
    ensures
        spec_look_on(Look { requests, failed, ..look }) is Done <==> spec_look_on(look) is Done,
        requests >= look.budget || failed ==> !(spec_look_on(
            Look { requests, failed, ..look },
        ) is Ask),
{
}

/// IB-18, by the kind of the count: where mentions are counted, no other message
/// that is found changes what comes next; where everything that notifies is, it
/// does not matter which of them are mentions.
pub proof fn lemma_ib18_each_count_by_its_kind(look: Look, number: u64)
    ensures
        look.counted matches Some(RoomCount::Mentions(_)) ==> spec_look_on(
            Look { found: number, ..look },
        ) == spec_look_on(look),
        !(look.counted matches Some(RoomCount::Mentions(_))) ==> spec_look_on(
            Look { mentions: number, ..look },
        ) == spec_look_on(look),
{
}

/// IB-22 in values, a look that went back to the time 5: a receipt for the main
/// timeline or the whole room at that time or later takes back that older
/// messages may wait; one for a message of the time 4 does not, nor does one
/// for a thread; and what was not so stays so.
pub proof fn lemma_ib22_in_values()
    ensures
        !spec_further_after(true, 5, Receipt::Main, 5),
        !spec_further_after(true, 5, Receipt::Whole, 9),
        spec_further_after(true, 5, Receipt::Main, 4),
        spec_further_after(true, 5, Receipt::Whole, 4),
        spec_further_after(true, 5, Receipt::Thread(1), 9),
        !spec_further_after(false, 5, Receipt::Thread(1), 4),
{
}

/// IB-22, against IB-3: a receipt that takes it back covers every message of
/// the room outside threads that lies further back than the look went, so none
/// of those would be unread if it were held. An entry that stands is no message
/// that a look finds (IB-37).
pub proof fn lemma_ib22_what_lies_further_back_is_covered(
    note: Note,
    from: u64,
    receipt: Receipt,
    at: u64,
)
    requires
        !spec_further_after(true, from, receipt, at),
        note.at <= from,
        note.thread is None,
        !note.stands,
    ensures
        spec_covered(note, note.account, note.room, receipt, at),
{
}

} // verus!
