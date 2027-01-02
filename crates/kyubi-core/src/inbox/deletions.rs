// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Messages of the account's own that somebody else deleted (component 110 of
//! [verification.md](../../../../docs/verification.md), IB-35, IB-36 and
//! IB-40; D1081).
//!
//! A moderator who deletes a message gives a reason for the person who wrote it,
//! and most rooms are not open when it happens. The shell keeps one list an
//! account of such deletions; the core decides:
//!
//! - which deletion is listed, what the list holds after it, and with which
//!   others it makes one entry of the inbox ([`hear`]);
//! - what the list holds once the user has seen some of them ([`seen`]), and
//!   which these are where a room is marked read ([`unseen_in`]);
//! - the entries that the list makes ([`runs`]).
//!
//! [`standing`](super::standing) makes the inbox's entries of these. Rooms and
//! events are interned keys. A person and a reason are numbers too: a person's
//! is the same exactly for the same user ID, never for the same name, and a
//! reason's exactly for the same text. IDs and texts are the shell's.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::removal::Hand;
use vstd::prelude::*;

verus! {

/// IB-35. Whether a deletion is one that is listed: somebody else deleted a
/// message, or what can't be told from one, that the account is known to have
/// written and that was still there, and the room lists such deletions.
pub closed spec fn spec_is_told(heard: Deleted) -> bool {
    heard.by is Other && heard.own == Some(true) && !(heard.kind is Other) && !heard.already
        && heard.lists
}

/// IB-35. The time a deletion stands by: its own, or the present where its own is
/// yet to come.
pub closed spec fn spec_time(heard: Deleted, now: u64) -> u64 {
    if heard.at <= now {
        heard.at
    } else {
        now
    }
}

/// IB-35. Whether the list has the deletion of a message.
pub closed spec fn spec_has(list: Seq<Deletion>, event: u64) -> bool {
    exists|i: int| 0 <= i < list.len() && (#[trigger] list[i]).event == event
}

/// IB-35. Whether a full list has no place for a deletion of the time `at`: the
/// last entry it may hold is no older.
pub closed spec fn spec_too_old(list: Seq<Deletion>, at: u64) -> bool {
    list.len() >= MAX_DELETIONS && at <= list[MAX_DELETIONS - 1].at
}

/// IB-35. Whether a deletion goes into the list.
pub closed spec fn spec_goes_in(list: Seq<Deletion>, heard: Deleted, now: u64) -> bool {
    spec_is_told(heard) && !spec_has(list, heard.event) && !spec_too_old(
        list,
        spec_time(heard, now),
    )
}

/// IB-35. The place of a deletion of the time `at`: before the first entry,
/// from place `from` on, that is not later, or else last.
pub closed spec fn spec_slot(list: Seq<Deletion>, at: u64, from: int) -> int
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        list.len() as int
    } else if list[from].at <= at {
        from
    } else {
        spec_slot(list, at, from + 1)
    }
}

/// IB-36. The first entry of a room, from place `from` on: the room's newest.
pub closed spec fn spec_newest(list: Seq<Deletion>, room: u64, from: int) -> Option<int>
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        None
    } else if list[from].room == room {
        Some(from)
    } else {
        spec_newest(list, room, from + 1)
    }
}

/// IB-36. The run of a deletion that goes in: that of the room's newest entry,
/// where the user has not seen that one and the same person deleted it for the
/// same reason; or else one of its own, known by the event that deleted it.
pub closed spec fn spec_run(list: Seq<Deletion>, heard: Deleted) -> u64 {
    match spec_newest(list, heard.room, 0) {
        Some(n) => if !list[n].seen && list[n].person == heard.person && list[n].reason
            == heard.reason {
            list[n].run
        } else {
            heard.deletion
        },
        None => heard.deletion,
    }
}

/// IB-35. The entry of a deletion that goes in, for its time and its run.
pub closed spec fn spec_entry(heard: Deleted, at: u64, run: u64) -> Deletion {
    Deletion {
        room: heard.room,
        event: heard.event,
        deletion: heard.deletion,
        at,
        person: heard.person,
        reason: heard.reason,
        run,
        seen: false,
    }
}

/// IB-35. The first `MAX_DELETIONS` of a list.
pub closed spec fn spec_first_ones(list: Seq<Deletion>) -> Seq<Deletion> {
    if list.len() <= MAX_DELETIONS {
        list
    } else {
        list.take(MAX_DELETIONS as int)
    }
}

/// IB-35. The list with an entry put in by its time, cut to `MAX_DELETIONS`.
pub closed spec fn spec_put(list: Seq<Deletion>, new: Deletion) -> Seq<Deletion> {
    spec_first_ones(list.insert(spec_slot(list, new.at, 0), new))
}

/// IB-35. The list after a deletion that is heard at the time `now`.
pub closed spec fn spec_heard(list: Seq<Deletion>, heard: Deleted, now: u64) -> Seq<Deletion> {
    if spec_goes_in(list, heard, now) {
        spec_put(list, spec_entry(heard, spec_time(heard, now), spec_run(list, heard)))
    } else {
        list
    }
}

/// IB-35. The list once the user has seen the deletions of `events`.
pub closed spec fn spec_seen(list: Seq<Deletion>, events: Seq<u64>) -> Seq<Deletion> {
    list.map_values(
        |entry: Deletion| Deletion { seen: entry.seen || events.contains(entry.event), ..entry },
    )
}

/// IB-35, in literal terms: whether the list stands by its times, none before a
/// later one.
pub open(super) spec fn spec_by_time(list: Seq<Deletion>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < list.len() ==> (#[trigger] list[i]).at >= (#[trigger] list[j]).at
}

/// IB-35, in literal terms: whether no message is there twice.
pub closed spec fn spec_one_an_event(list: Seq<Deletion>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < list.len() ==> (#[trigger] list[i]).event != (#[trigger] list[j]).event
}

/// IB-36, in literal terms: whether the entries of each run are of one room, by
/// one person and for one reason.
pub open(super) spec fn spec_alike(list: Seq<Deletion>) -> bool {
    forall|i: int, j: int|
        0 <= i < list.len() && 0 <= j < list.len() && (#[trigger] list[i]).run == (
        #[trigger] list[j]).run ==> list[i].room == list[j].room && list[i].person == list[j].person
            && list[i].reason == list[j].reason
}

/// IB-36, in literal terms: whether a deletion whose event names a run already is
/// one that fits it. It is wherever one event deletes one message, since no run
/// has its name then before it is heard.
pub closed spec fn spec_fits(list: Seq<Deletion>, heard: Deleted) -> bool {
    forall|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).run == heard.deletion ==> list[i].room
            == heard.room && list[i].person == heard.person && list[i].reason == heard.reason
}

/// IB-36. Whether a run is right: it has the places of all entries of its key,
/// and no other, in the list's order; the room and the time of the first; and it
/// is seen where all of them are.
pub open(super) spec fn spec_right(list: Seq<Deletion>, run: Run) -> bool {
    let places = run.places@;
    &&& places.len() > 0
    &&& forall|a: int, b: int|
        0 <= a < b < places.len() ==> #[trigger] places[a] < #[trigger] places[b]
    &&& forall|q: usize| #[trigger]
        places.contains(q) <==> q < list.len() && list[q as int].run == run.key
    &&& run.room == list[places[0] as int].room
    &&& run.at == list[places[0] as int].at
    &&& run.seen <==> forall|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).run == run.key ==> list[i].seen
}

/// IB-36, in literal terms: whether one of `runs` has the key.
pub open(super) spec fn spec_named(runs: Seq<Run>, key: u64) -> bool {
    exists|k: int| 0 <= k < runs.len() && (#[trigger] runs[k]).key == key
}

/// IB-36. Whether `runs` are the runs of the list: each is right, every entry's
/// is there, and they stand in the order of their first entries.
/// [`lemma_ib36_one_answer`]: no other list of runs is.
pub open(super) spec fn spec_runs(list: Seq<Deletion>, runs: Seq<Run>) -> bool {
    &&& forall|k: int| 0 <= k < runs.len() ==> spec_right(list, #[trigger] runs[k])
    &&& forall|p: int| 0 <= p < list.len() ==> spec_named(runs, (#[trigger] list[p]).run)
    &&& forall|j: int, k: int|
        0 <= j < k < runs.len() ==> (#[trigger] runs[j]).places@[0] < (
        #[trigger] runs[k]).places@[0]
}

/// IB-40. The deleted messages of the entries of a room among the first `n` that
/// the user has not seen, in the list's order.
pub closed spec fn spec_unseen_in(list: Seq<Deletion>, room: u64, n: nat) -> Seq<u64>
    decreases n,
{
    if n == 0 || n > list.len() {
        Seq::empty()
    } else {
        let before = spec_unseen_in(list, room, (n - 1) as nat);
        if list[n - 1].room == room && !list[n - 1].seen {
            before.push(list[n - 1].event)
        } else {
            before
        }
    }
}

/// IB-40, in literal terms: whether one of the first `n` entries is of the room and
/// not seen, and says that the message `event` was deleted.
pub open(super) spec fn spec_waits_in(list: Seq<Deletion>, room: u64, event: u64, n: nat) -> bool {
    exists|i: int|
        0 <= i < n && i < list.len() && (#[trigger] list[i]).event == event && list[i].room == room
            && !list[i].seen
}

/// The most deletions kept of an account.
pub const MAX_DELETIONS: usize = 100;

/// What is known of something that was deleted, by what is left of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A message.
    Message,
    /// What was encrypted, or of a kind that can't be told any more. It counts as
    /// a message, though it may have been a vote or an edit.
    Unclear,
    /// Something else: a reaction, a vote, a call, an edit or a change of the
    /// room.
    Other,
}

/// A deletion in a room of the account's, as the shell heard of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Deleted {
    /// The room.
    pub room: u64,
    /// The message that is deleted.
    pub event: u64,
    /// The event that deleted it.
    pub deletion: u64,
    /// When that was sent, in milliseconds, by its sender's server.
    pub at: u64,
    /// Whose act it was.
    pub by: Hand,
    /// Whether the account wrote what is deleted, by the copy that this computer
    /// has; `None` where it has none.
    pub own: Option<bool>,
    /// What it was.
    pub kind: Kind,
    /// Whether another event had deleted it already, whoever sent that one.
    pub already: bool,
    /// Whether the room lists such deletions: its `messages.timeline.show_deleted_messages` is
    /// not `none`.
    pub lists: bool,
    /// Who did it, as a number: the same exactly for the same user ID. Two people
    /// of one name have two numbers, and one who changes their name keeps theirs.
    pub person: u64,
    /// The reason, as a number, the same exactly for the same text; `None` where
    /// none was given.
    pub reason: Option<u64>,
}

/// An entry of the list: somebody else deleted a message of the account's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Deletion {
    /// The room.
    pub room: u64,
    /// The message that is deleted.
    pub event: u64,
    /// The event that deleted it.
    pub deletion: u64,
    /// When that was sent, in milliseconds, or when it was heard, whichever is
    /// earlier.
    pub at: u64,
    /// Who did it, as a number: the same exactly for the same user ID, not for
    /// the same name.
    pub person: u64,
    /// The reason, as a number; `None` where none was given.
    pub reason: Option<u64>,
    /// The run it is of, set when it is heard and never changed: the event that
    /// deleted the first of them.
    pub run: u64,
    /// Whether the user has seen it.
    pub seen: bool,
}

/// What follows from a deletion.
#[derive(Clone, PartialEq, Eq)]
pub struct Told {
    /// The entries now, the newest first.
    pub list: Vec<Deletion>,
    /// Whether the deletion went in. Where it did not the list is as it was.
    pub new: bool,
}

/// Deletions that make one entry of the inbox together.
#[derive(Clone, PartialEq, Eq)]
pub struct Run {
    /// Their places in the list, the newest first. There is at least one, and
    /// how many there are is what the entry counts.
    pub places: Vec<usize>,
    /// Their room.
    pub room: u64,
    /// The time of the newest.
    pub at: u64,
    /// The event that made the first of them: what the entry is known by, however
    /// it grows and also once the list has let that first one go.
    pub key: u64,
    /// Whether the user has seen all of them.
    pub seen: bool,
}

/// Whether the list has the deletion of a message.
fn has(list: &[Deletion], event: u64) -> (answer: bool)
    ensures
        answer == spec_has(list@, event),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] list@[i]).event != event,
        decreases list@.len() - at,
    {
        if list[at].event == event {
            return true;
        }
        at += 1;
    }
    false
}

/// The run of a deletion that goes in.
fn run_of(list: &[Deletion], heard: &Deleted) -> (run: u64)
    ensures
        run == spec_run(list@, *heard),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            spec_newest(list@, heard.room, 0) == spec_newest(list@, heard.room, at as int),
        decreases list@.len() - at,
    {
        let entry = list[at];
        if entry.room == heard.room {
            let reason = match (entry.reason, heard.reason) {
                (None, None) => true,
                (Some(one), Some(other)) => one == other,
                _ => false,
            };
            return if !entry.seen && entry.person == heard.person && reason {
                entry.run
            } else {
                heard.deletion
            };
        }
        at += 1;
    }
    heard.deletion
}

/// An account's list once something in one of its rooms was deleted, which is
/// heard at the time `now`, in milliseconds.
///
/// - IB-35: the deletion goes in where somebody else did it, the account is
///   known to have written what is deleted, that was a message or can't be told
///   from one, nothing had deleted it before, and the room lists such deletions.
///   It is not seen, and stands by its own time, or by `now` where that is
///   earlier: before the first entry that is not later, whenever it is heard. A
///   message whose deletion the list has already is not listed again, and nothing
///   of its entry changes. Of a list that is longer than [`MAX_DELETIONS`] then
///   the oldest goes, seen or not; and a deletion that is no later than the last
///   entry of a full list does not go in. No other deletion changes anything.
/// - IB-36: it is of the run of the room's newest entry, where the user has not
///   seen that one and the same person deleted it for the same reason, or both
///   gave none; or else of a run of its own, which has the deletion's event as its
///   key. The run of an entry never changes.
/// - IB-13: the function has no precondition and never panics.
pub fn hear(list: Vec<Deletion>, heard: Deleted, now: u64) -> (answer: Told)
    ensures
        answer.list@ == spec_heard(list@, heard, now),
        answer.new == spec_goes_in(list@, heard, now),
        // IB-35, what goes in, in one sentence.
        answer.new <==> heard.by is Other && heard.own == Some(true) && (heard.kind is Message
            || heard.kind is Unclear) && !heard.already && heard.lists && (forall|i: int|
            0 <= i < list@.len() ==> (#[trigger] list@[i]).event != heard.event) && (list@.len()
            < 100 || heard.at > list@[99].at && now > list@[99].at),
        // Nothing else changes the list.
        !answer.new ==> answer.list@ == list@,
        // The new entry, field by field. Its time is no later than either, and
        // one of the two.
        forall|k: int|
            answer.new && 0 <= k < answer.list@.len() && (#[trigger] answer.list@[k]).event
                == heard.event ==> {
                let new = answer.list@[k];
                &&& new.room == heard.room && new.deletion == heard.deletion
                &&& new.person == heard.person && new.reason == heard.reason && !new.seen
                &&& new.at <= heard.at && new.at <= now
                &&& new.at == heard.at || new.at == now
            },
        // It goes to the place that has only later ones before it and none
        // later at it, and the others are as they were and in their order.
        forall|p: int|
            answer.new && 0 <= p < answer.list@.len() && (#[trigger] answer.list@[p]).event
                == heard.event ==> {
                &&& p <= list@.len()
                &&& forall|i: int| 0 <= i < p ==> (#[trigger] list@[i]).at > answer.list@[p].at
                &&& p < list@.len() ==> list@[p].at <= answer.list@[p].at
                &&& if list@.len() < 100 {
                    answer.list@.remove(p) == list@
                } else {
                    answer.list@.len() == 100 && answer.list@.remove(p) == list@.take(99)
                }
            },
        answer.new ==> exists|p: int|
            0 <= p < answer.list@.len() && (#[trigger] answer.list@[p]).event == heard.event,
        // IB-36, its run: that of the room's first entry, which is its newest,
        // or its own.
        forall|k: int, n: int|
            #![trigger answer.list@[k], list@[n]]
            answer.new && 0 <= k < answer.list@.len() && answer.list@[k].event == heard.event && 0
                <= n < list@.len() && list@[n].room == heard.room && (forall|i: int|
                0 <= i < n ==> (#[trigger] list@[i]).room != heard.room) ==> answer.list@[k].run
                == if list@[n].seen || list@[n].person != heard.person || list@[n].reason
                != heard.reason {
                heard.deletion
            } else {
                list@[n].run
            },
        forall|k: int|
            answer.new && 0 <= k < answer.list@.len() && (#[trigger] answer.list@[k]).event
                == heard.event && (forall|i: int|
                0 <= i < list@.len() ==> (#[trigger] list@[i]).room != heard.room)
                ==> answer.list@[k].run == heard.deletion,
        // Of what was there only the last of a full list goes, and nothing is
        // seen by it or no longer seen.
        forall|i: int|
            0 <= i < list@.len() && !answer.list@.contains(#[trigger] list@[i]) ==> answer.new && i
                >= 99,
        forall|k: int|
            0 <= k < answer.list@.len() ==> list@.contains(#[trigger] answer.list@[k]) || answer.new
                && answer.list@[k].event == heard.event && !answer.list@[k].seen,
        // What holds of a list that the core made stays so.
        spec_by_time(list@) ==> spec_by_time(answer.list@),
        spec_one_an_event(list@) ==> spec_one_an_event(answer.list@),
        spec_alike(list@) && spec_fits(list@, heard) ==> spec_alike(answer.list@),
        list@.len() <= 100 ==> answer.list@.len() <= 100,
{
    hide(spec_heard);
    hide(spec_goes_in);
    hide(spec_run);
    hide(spec_slot);
    hide(spec_by_time);
    hide(spec_one_an_event);
    hide(spec_alike);
    hide(spec_fits);
    let ghost given = list@;
    let answer = heard_of(list, heard, now);
    proof {
        lemma_what_goes_in(given, heard, now);
        if answer.new {
            lemma_where_it_goes(given, heard, now);
            lemma_its_run(given, heard);
            lemma_what_stays_so(given, heard, now);
        }
    }
    answer
}

/// The list once a deletion was heard.
fn heard_of(list: Vec<Deletion>, heard: Deleted, now: u64) -> (answer: Told)
    ensures
        answer.list@ == spec_heard(list@, heard, now),
        answer.new == spec_goes_in(list@, heard, now),
        !answer.new ==> answer.list@ == list@,
{
    let message = !matches!(heard.kind, Kind::Other);
    let told = matches!(heard.by, Hand::Other) && matches!(heard.own, Some(true)) && message
        && !heard.already && heard.lists;
    let time = if heard.at <= now {
        heard.at
    } else {
        now
    };
    if !told || has(&list, heard.event) || list.len() >= MAX_DELETIONS && time <= list[MAX_DELETIONS
        - 1].at {
        return Told { list, new: false };
    }
    let run = run_of(&list, &heard);
    let ghost given = list@;
    let mut list = list;
    let mut at: usize = 0;
    while at < list.len() && list[at].at > time
        invariant
            at <= list@.len(),
            list@ == given,
            spec_slot(given, time, at as int) == spec_slot(given, time, 0),
        decreases list@.len() - at,
    {
        at += 1;
    }
    let entry = Deletion {
        room: heard.room,
        event: heard.event,
        deletion: heard.deletion,
        at: time,
        person: heard.person,
        reason: heard.reason,
        run,
        seen: false,
    };
    list.insert(at, entry);
    list.truncate(MAX_DELETIONS);
    proof {
        assert(entry == spec_entry(heard, time, run));
        assert(list@ =~= spec_heard(given, heard, now));
    }
    Told { list, new: true }
}

/// Which deletion goes in, in one sentence.
proof fn lemma_what_goes_in(list: Seq<Deletion>, heard: Deleted, now: u64)
    ensures
        spec_goes_in(list, heard, now) <==> heard.by is Other && heard.own == Some(true) && (
        heard.kind is Message || heard.kind is Unclear) && !heard.already && heard.lists && (forall|
            i: int,
        |
            0 <= i < list.len() ==> (#[trigger] list[i]).event != heard.event) && (list.len() < 100
            || heard.at > list[99].at && now > list[99].at),
{
}

/// What holds of a list that the core made stays so when a deletion goes in.
proof fn lemma_what_stays_so(list: Seq<Deletion>, heard: Deleted, now: u64)
    requires
        spec_goes_in(list, heard, now),
    ensures
        spec_by_time(list) ==> spec_by_time(spec_heard(list, heard, now)),
        spec_one_an_event(list) ==> spec_one_an_event(spec_heard(list, heard, now)),
        spec_alike(list) && spec_fits(list, heard) ==> spec_alike(spec_heard(list, heard, now)),
{
    let new = spec_entry(heard, spec_time(heard, now), spec_run(list, heard));
    if spec_by_time(list) {
        lemma_stays_by_time(list, new);
    }
    if spec_one_an_event(list) {
        lemma_stays_once(list, new);
    }
    if spec_alike(list) && spec_fits(list, heard) {
        lemma_stays_alike(list, heard, now);
    }
}

/// The run of a deletion that goes in, by the room's first entry.
proof fn lemma_its_run(list: Seq<Deletion>, heard: Deleted)
    ensures
        forall|n: int|
            0 <= n < list.len() && (#[trigger] list[n]).room == heard.room && (forall|i: int|
                0 <= i < n ==> (#[trigger] list[i]).room != heard.room) ==> spec_run(list, heard)
                == if list[n].seen || list[n].person != heard.person || list[n].reason
                != heard.reason {
                heard.deletion
            } else {
                list[n].run
            },
        (forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).room != heard.room)
            ==> spec_run(list, heard) == heard.deletion,
{
    lemma_newest(list, heard.room, 0);
}

/// Where a deletion that goes in stands, and what is beside it.
proof fn lemma_where_it_goes(list: Seq<Deletion>, heard: Deleted, now: u64)
    requires
        spec_goes_in(list, heard, now),
    ensures
        ({
            let out = spec_heard(list, heard, now);
            let time = spec_time(heard, now);
            let p = spec_slot(list, time, 0);
            &&& 0 <= p <= list.len() && p < out.len()
            &&& out[p] == spec_entry(heard, time, spec_run(list, heard))
            &&& forall|k: int|
                0 <= k < out.len() && (#[trigger] out[k]).event == heard.event ==> k == p
            &&& forall|i: int| 0 <= i < p ==> (#[trigger] list[i]).at > time
            &&& p < list.len() ==> list[p].at <= time
            &&& if list.len() < 100 {
                out.remove(p) == list
            } else {
                out.len() == 100 && out.remove(p) == list.take(99)
            }
            &&& forall|i: int| 0 <= i < list.len() && !out.contains(#[trigger] list[i]) ==> i >= 99
            &&& forall|k: int| 0 <= k < out.len() && k != p ==> list.contains(#[trigger] out[k])
            &&& list.len() <= 100 ==> out.len() <= 100
        }),
{
    lemma_put(list, spec_entry(heard, spec_time(heard, now), spec_run(list, heard)));
}

/// The entries once the user has seen the deletions of the messages `events`:
/// opened the entry that covers them, or marked its room or everything read. Of
/// an entry of the inbox these are the messages at the places of its [`Run`], as
/// it was drawn, and of a room what [`unseen_in`] names; so a deletion that came
/// since is not seen with them.
///
/// - IB-35: `seen` of these entries is set, and nothing else changes. An event
///   that the list does not have changes nothing.
/// - IB-13: the function has no precondition and never panics.
pub fn seen(list: Vec<Deletion>, events: &[u64]) -> (after: Vec<Deletion>)
    ensures
        after@ == spec_seen(list@, events@),
        // IB-35, field by field.
        after@.len() == list@.len(),
        forall|i: int|
            0 <= i < list@.len() ==> {
                let old = list@[i];
                let new = #[trigger] after@[i];
                &&& new.seen <==> old.seen || exists|k: int|
                    0 <= k < events@.len() && #[trigger] events@[k] == old.event
                &&& new.room == old.room && new.event == old.event && new.deletion == old.deletion
                &&& new.at == old.at && new.person == old.person && new.reason == old.reason
                &&& new.run == old.run
            },
        spec_by_time(list@) ==> spec_by_time(after@),
        spec_one_an_event(list@) ==> spec_one_an_event(after@),
        spec_alike(list@) ==> spec_alike(after@),
{
    let ghost given = list@;
    let mut list = list;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            list@.len() == given.len(),
            forall|i: int| at <= i < given.len() ==> #[trigger] list@[i] == given[i],
            forall|i: int| 0 <= i < at ==> #[trigger] list@[i] == spec_seen(given, events@)[i],
        decreases list@.len() - at,
    {
        let mut entry = list[at];
        entry.seen = entry.seen || holds(events, entry.event);
        list[at] = entry;
        at += 1;
    }
    proof {
        assert(list@ =~= spec_seen(given, events@));
    }
    list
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

/// The messages whose deletions are seen where a room is marked read, by itself
/// or with all others: what [`seen`] is given then. `list` is the account's list
/// as the inbox was drawn from it, and where the user is asked first, as it was
/// when the question was: what came since is not seen.
///
/// - IB-40: those of the room's entries that are not seen, whether the inbox
///   lists them, and whatever run they are of; in the list's order. Of no other
///   room any, and none where the room has no such entry.
/// - IB-13: the function has no precondition and never panics.
pub fn unseen_in(list: &[Deletion], room: u64) -> (events: Vec<u64>)
    ensures
        events@ == spec_unseen_in(list@, room, list@.len()),
        // IB-40, in the entries' own terms.
        forall|event: u64| #[trigger]
            events@.contains(event) <==> spec_waits_in(list@, room, event, list@.len()),
        events@.len() <= list@.len(),
{
    let mut events: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            events@ == spec_unseen_in(list@, room, at as nat),
        decreases list@.len() - at,
    {
        let entry = list[at];
        if entry.room == room && !entry.seen {
            events.push(entry.event);
        }
        at += 1;
    }
    proof {
        lemma_unseen_in(list@, room, list@.len());
    }
    events
}

/// Whether no entry before place `at` is of the run of the entry there.
fn begins(list: &[Deletion], at: usize) -> (answer: bool)
    requires
        at < list@.len(),
    ensures
        answer <==> spec_begins(list@, at as int),
{
    let mut q: usize = 0;
    while q < at
        invariant
            q <= at < list@.len(),
            forall|i: int| 0 <= i < q ==> (#[trigger] list@[i]).run != list@[at as int].run,
        decreases at - q,
    {
        if list[q].run == list[at].run {
            return false;
        }
        q += 1;
    }
    true
}

/// The run that begins at place `from`.
fn run_from(list: &[Deletion], from: usize) -> (run: Run)
    requires
        from < list@.len(),
        spec_begins(list@, from as int),
    ensures
        spec_right(list@, run),
        run.places@[0] == from,
{
    let first = list[from];
    let mut places: Vec<usize> = Vec::new();
    let mut seen = true;
    let mut at: usize = from;
    while at < list.len()
        invariant
            from <= at <= list@.len(),
            first == list@[from as int],
            spec_begins(list@, from as int),
            at > from ==> places@.len() > 0 && places@[0] == from,
            at == from ==> places@.len() == 0,
            forall|a: int, b: int|
                0 <= a < b < places@.len() ==> #[trigger] places@[a] < #[trigger] places@[b],
            forall|q: usize| #[trigger]
                places@.contains(q) <==> q < at && list@[q as int].run == first.run,
            seen <==> forall|i: int|
                0 <= i < at && (#[trigger] list@[i]).run == first.run ==> list@[i].seen,
        decreases list@.len() - at,
    {
        let entry = list[at];
        if entry.run == first.run {
            let ghost had = places@;
            proof {
                assert forall|a: int| 0 <= a < had.len() implies #[trigger] had[a] < at by {
                    assert(had.contains(had[a]));
                }
            }
            places.push(at);
            seen = seen && entry.seen;
            proof {
                assert forall|q: usize| #[trigger]
                    places@.contains(q) <==> had.contains(q) || q == at by {
                    if had.contains(q) {
                        let a = choose|a: int| 0 <= a < had.len() && had[a] == q;
                        assert(places@[a] == q);
                    }
                    assert(places@[had.len() as int] == at);
                    if places@.contains(q) && q != at {
                        let a = choose|a: int| 0 <= a < places@.len() && places@[a] == q;
                        assert(had[a] == q);
                    }
                }
            }
        }
        at += 1;
    }
    Run { places, room: first.room, at: first.at, key: first.run, seen }
}

/// The entries of the inbox that an account's list makes, each with the places of
/// the deletions that it covers. `list` is as [`hear`] left it.
///
/// - IB-36: one for each run, with all of its deletions. The runs stand by their
///   newest entries, the latest first, and each has the room and the time of that
///   one. It is seen where the user has seen every deletion of it.
/// - IB-13: the function has no precondition and never panics.
pub fn runs(list: &[Deletion]) -> (runs: Vec<Run>)
    ensures
        spec_runs(list@, runs@),
        // IB-36, in the entries' own terms: at a run's places are the entries of
        // its key, and at no other place is one.
        forall|k: int, a: int|
            0 <= k < runs@.len() && 0 <= a < (#[trigger] runs@[k]).places@.len() ==> {
                let place = #[trigger] runs@[k].places@[a];
                place < list@.len() && list@[place as int].run == runs@[k].key
            },
        forall|k: int, i: int|
            #![trigger runs@[k], list@[i]]
            0 <= k < runs@.len() && 0 <= i < list@.len() && list@[i].run == runs@[k].key
                ==> runs@[k].places@.contains(i as usize),
        // Every entry's run is there, and no two have one key.
        forall|p: int| 0 <= p < list@.len() ==> spec_named(runs@, (#[trigger] list@[p]).run),
        forall|j: int, k: int|
            0 <= j < k < runs@.len() ==> (#[trigger] runs@[j]).key != (#[trigger] runs@[k]).key,
        // Each has the room and the time of its first, which in a list by time is
        // its latest, and is seen where all of it is.
        forall|k: int|
            0 <= k < runs@.len() ==> {
                let run = #[trigger] runs@[k];
                &&& run.places@.len() >= 1
                &&& run.room == list@[run.places@[0] as int].room
                &&& run.at == list@[run.places@[0] as int].at
                &&& run.seen <==> forall|a: int|
                    0 <= a < run.places@.len() ==> list@[(#[trigger] run.places@[a]) as int].seen
            },
        spec_by_time(list@) ==> forall|k: int, i: int|
            #![trigger runs@[k], list@[i]]
            0 <= k < runs@.len() && 0 <= i < list@.len() && list@[i].run == runs@[k].key
                ==> runs@[k].at >= list@[i].at,
        // In a list as the core makes it all of a run are of one room, by one
        // person and for one reason; and the latest run stands first.
        spec_alike(list@) ==> forall|k: int, a: int|
            0 <= k < runs@.len() && 0 <= a < (#[trigger] runs@[k]).places@.len() ==> {
                let newest = list@[runs@[k].places@[0] as int];
                let entry = list@[(#[trigger] runs@[k].places@[a]) as int];
                entry.room == runs@[k].room && entry.person == newest.person && entry.reason
                    == newest.reason
            },
        spec_by_time(list@) ==> forall|j: int, k: int|
            0 <= j < k < runs@.len() ==> (#[trigger] runs@[j]).at >= (#[trigger] runs@[k]).at,
        list@.len() == 0 <==> runs@.len() == 0,
{
    let runs = all_runs(list);
    proof {
        lemma_runs_in_words(list@, runs@);
        lemma_runs_apart(list@, runs@);
    }
    runs
}

/// The runs of the list, found one after another by where they begin.
fn all_runs(list: &[Deletion]) -> (runs: Vec<Run>)
    ensures
        list@.len() <= usize::MAX,
        spec_runs(list@, runs@),
{
    let mut runs: Vec<Run> = Vec::new();
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|k: int| 0 <= k < runs@.len() ==> spec_right(list@, #[trigger] runs@[k]),
            forall|k: int| 0 <= k < runs@.len() ==> (#[trigger] runs@[k]).places@[0] < at,
            forall|p: int| 0 <= p < at ==> spec_named(runs@, (#[trigger] list@[p]).run),
            forall|j: int, k: int|
                0 <= j < k < runs@.len() ==> (#[trigger] runs@[j]).places@[0] < (
                #[trigger] runs@[k]).places@[0],
        decreases list@.len() - at,
    {
        let ghost had = runs@;
        if begins(list, at) {
            let run = run_from(list, at);
            assert(run.places@.contains(run.places@[0]));
            runs.push(run);
        }
        proof {
            assert forall|p: int| 0 <= p <= at implies spec_named(
                runs@,
                (#[trigger] list@[p]).run,
            ) by {
                let q = if p == at && !spec_begins(list@, p) {
                    choose|q: int| 0 <= q < p && (#[trigger] list@[q]).run == list@[p].run
                } else {
                    p
                };
                if q < at {
                    assert(spec_named(had, list@[q].run));
                    let k = choose|k: int|
                        0 <= k < had.len() && (#[trigger] had[k]).key == list@[q].run;
                    assert(runs@[k] == had[k]);
                } else {
                    assert(runs@[had.len() as int].key == list@[at as int].run);
                }
            }
        }
        at += 1;
    }
    runs
}

/// Whether no entry before place `at` is of the run of the entry there.
closed spec fn spec_begins(list: Seq<Deletion>, at: int) -> bool {
    &&& 0 <= at < list.len()
    &&& forall|q: int| 0 <= q < at ==> (#[trigger] list[q]).run != list[at].run
}

/// What an entry that goes in finds and leaves.
proof fn lemma_put(list: Seq<Deletion>, new: Deletion)
    requires
        !spec_too_old(list, new.at),
        !spec_has(list, new.event),
    ensures
        ({
            let p = spec_slot(list, new.at, 0);
            let out = spec_put(list, new);
            &&& 0 <= p <= list.len() && p < 100
            &&& forall|i: int| 0 <= i < p ==> (#[trigger] list[i]).at > new.at
            &&& p < list.len() ==> list[p].at <= new.at
            &&& out.len() == if list.len() < 100 {
                list.len() + 1
            } else {
                100
            }
            &&& out[p] == new
            &&& out.remove(p) == if list.len() < 100 {
                list
            } else {
                list.take(99)
            }
            &&& forall|k: int|
                0 <= k < out.len() ==> #[trigger] out[k] == if k < p {
                    list[k]
                } else if k == p {
                    new
                } else {
                    list[k - 1]
                }
            &&& forall|k: int|
                0 <= k < out.len() && k != p ==> (#[trigger] out[k]).event != new.event
                    && list.contains(out[k])
            &&& forall|i: int| 0 <= i < list.len() && !out.contains(#[trigger] list[i]) ==> i >= 99
        }),
{
    lemma_slot(list, new.at, 0);
    let p = spec_slot(list, new.at, 0);
    let out = spec_put(list, new);
    let all = list.insert(p, new);
    assert(out =~= if list.len() < 100 {
        all
    } else {
        all.take(100)
    });
    assert(out.remove(p) =~= if list.len() < 100 {
        list
    } else {
        list.take(99)
    });
    assert forall|i: int| 0 <= i < list.len() && !out.contains(#[trigger] list[i]) implies i
        >= 99 by {
        if i < 99 {
            assert(out[if i < p {
                i
            } else {
                i + 1
            }] == list[i]);
        }
    }
    assert forall|k: int| 0 <= k < out.len() && k != p implies (#[trigger] out[k]).event
        != new.event && list.contains(out[k]) by {
        assert(list[if k < p {
            k
        } else {
            k - 1
        }] == out[k]);
    }
}

/// What is where once an entry is put in.
proof fn lemma_put_at(list: Seq<Deletion>, new: Deletion)
    ensures
        ({
            let p = spec_slot(list, new.at, 0);
            let out = spec_put(list, new);
            &&& 0 <= p <= list.len() && out.len() <= list.len() + 1
            &&& forall|i: int| 0 <= i < p ==> (#[trigger] list[i]).at > new.at
            &&& p < list.len() ==> list[p].at <= new.at
            &&& forall|k: int|
                0 <= k < out.len() ==> #[trigger] out[k] == if k < p {
                    list[k]
                } else if k == p {
                    new
                } else {
                    list[k - 1]
                }
        }),
{
    lemma_slot(list, new.at, 0);
}

/// A list by time stays one where an entry is put in.
proof fn lemma_stays_by_time(list: Seq<Deletion>, new: Deletion)
    requires
        spec_by_time(list),
    ensures
        spec_by_time(spec_put(list, new)),
{
    hide(spec_put);
    lemma_put_at(list, new);
    let p = spec_slot(list, new.at, 0);
    let out = spec_put(list, new);
    assert forall|i: int, j: int| 0 <= i < j < out.len() implies (#[trigger] out[i]).at >= (
    #[trigger] out[j]).at by {
        if i == p {
            assert(list[p].at >= list[j - 1].at);
        }
    }
}

/// A list with each message once stays one where the entry of another is put in.
proof fn lemma_stays_once(list: Seq<Deletion>, new: Deletion)
    requires
        spec_one_an_event(list),
        !spec_has(list, new.event),
    ensures
        spec_one_an_event(spec_put(list, new)),
{
    hide(spec_put);
    lemma_put_at(list, new);
}

/// The run of a deletion that goes in holds nothing that it does not fit.
proof fn lemma_stays_alike(list: Seq<Deletion>, heard: Deleted, now: u64)
    requires
        spec_goes_in(list, heard, now),
        spec_alike(list),
        spec_fits(list, heard),
    ensures
        spec_alike(spec_heard(list, heard, now)),
{
    let run = spec_run(list, heard);
    let new = spec_entry(heard, spec_time(heard, now), run);
    lemma_put_at(list, new);
    lemma_newest(list, heard.room, 0);
    assert forall|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).run == run implies list[i].room == new.room
        && list[i].person == new.person && list[i].reason == new.reason by {
        if run != heard.deletion {
            let n = spec_newest(list, heard.room, 0)->0;
            assert(list[n].run == run);
        }
    }
}

/// What the place of a time says of the entries before it.
proof fn lemma_slot(list: Seq<Deletion>, at: u64, from: int)
    requires
        0 <= from <= list.len(),
    ensures
        from <= spec_slot(list, at, from) <= list.len(),
        forall|i: int| from <= i < spec_slot(list, at, from) ==> (#[trigger] list[i]).at > at,
        spec_slot(list, at, from) < list.len() ==> list[spec_slot(list, at, from)].at <= at,
    decreases list.len() - from,
{
    if from < list.len() && list[from].at > at {
        lemma_slot(list, at, from + 1);
    }
}

/// What the newest entry of a room is: the first there is of it.
proof fn lemma_newest(list: Seq<Deletion>, room: u64, from: int)
    requires
        0 <= from <= list.len(),
    ensures
        match spec_newest(list, room, from) {
            Some(n) => from <= n < list.len() && list[n].room == room && forall|i: int|
                from <= i < n ==> (#[trigger] list[i]).room != room,
            None => forall|i: int| from <= i < list.len() ==> (#[trigger] list[i]).room != room,
        },
    decreases list.len() - from,
{
    if from < list.len() && list[from].room != room {
        lemma_newest(list, room, from + 1);
    }
}

/// What the messages of a room's unseen entries are, in literal terms.
proof fn lemma_unseen_in(list: Seq<Deletion>, room: u64, n: nat)
    requires
        n <= list.len(),
    ensures
        spec_unseen_in(list, room, n).len() <= n,
        forall|event: u64| #[trigger]
            spec_unseen_in(list, room, n).contains(event) <==> spec_waits_in(list, room, event, n),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_unseen_in(list, room, m);
        let before = spec_unseen_in(list, room, m);
        let after = spec_unseen_in(list, room, n);
        assert forall|event: u64| #[trigger]
            after.contains(event) <==> spec_waits_in(list, room, event, n) by {
            assert(after.contains(event) <==> before.contains(event) || after.len() > before.len()
                && event == list[n - 1].event) by {
                if before.contains(event) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == event;
                    assert(after[k] == event);
                }
                if after.len() > before.len() {
                    assert(after[before.len() as int] == list[n - 1].event);
                }
                if after.contains(event) {
                    let k = choose|k: int| 0 <= k < after.len() && after[k] == event;
                    if k < before.len() {
                        assert(before[k] == event);
                    }
                }
            }
            if spec_waits_in(list, room, event, n) && !spec_waits_in(list, room, event, m) {
                assert(list[n - 1].event == event);
            }
        }
    }
}

/// Two lists in ascending order that hold the same are the same.
proof fn lemma_ascending(one: Seq<usize>, other: Seq<usize>)
    requires
        forall|a: int, b: int| 0 <= a < b < one.len() ==> #[trigger] one[a] < #[trigger] one[b],
        forall|a: int, b: int|
            0 <= a < b < other.len() ==> #[trigger] other[a] < #[trigger] other[b],
        forall|q: usize| #[trigger] one.contains(q) <==> other.contains(q),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(one.contains(other[0]));
        }
    } else {
        let last = one.last();
        assert(one.contains(last));
        assert(one.contains(other.last()));
        let j = choose|j: int| 0 <= j < other.len() && other[j] == last;
        let i = choose|i: int| 0 <= i < one.len() && one[i] == other.last();
        assert(last == other.last()) by {
            if j < other.len() - 1 {
            }
            if i < one.len() - 1 {
            }
        }
        let less = one.drop_last();
        let fewer = other.drop_last();
        assert forall|q: usize| #[trigger] less.contains(q) <==> fewer.contains(q) by {
            if less.contains(q) {
                let a = choose|a: int| 0 <= a < less.len() && less[a] == q;
                assert(one.contains(q));
                let b = choose|b: int| 0 <= b < other.len() && other[b] == q;
                assert(fewer[b] == q);
            }
            if fewer.contains(q) {
                let a = choose|a: int| 0 <= a < fewer.len() && fewer[a] == q;
                assert(one.contains(q));
                let b = choose|b: int| 0 <= b < one.len() && one[b] == q;
                assert(less[b] == q);
            }
        }
        lemma_ascending(less, fewer);
        assert(other =~= fewer.push(last));
    }
}

/// What the runs are, in the entries' own terms.
proof fn lemma_runs_in_words(list: Seq<Deletion>, runs: Seq<Run>)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, runs),
    ensures
        forall|k: int, a: int|
            0 <= k < runs.len() && 0 <= a < (#[trigger] runs[k]).places@.len() ==> {
                let place = #[trigger] runs[k].places@[a];
                place < list.len() && list[place as int].run == runs[k].key
            },
        forall|k: int, i: int|
            #![trigger runs[k], list[i]]
            0 <= k < runs.len() && 0 <= i < list.len() && list[i].run == runs[k].key
                ==> runs[k].places@.contains(i as usize) && runs[k].places@[0] <= i,
        forall|k: int|
            0 <= k < runs.len() ==> {
                let run = #[trigger] runs[k];
                run.seen <==> forall|a: int|
                    0 <= a < run.places@.len() ==> list[(#[trigger] run.places@[a]) as int].seen
            },
{
    assert forall|k: int, a: int|
        0 <= k < runs.len() && 0 <= a < (#[trigger] runs[k]).places@.len() implies {
        let place = #[trigger] runs[k].places@[a];
        place < list.len() && list[place as int].run == runs[k].key
    } by {
        assert(runs[k].places@.contains(runs[k].places@[a]));
    }
    assert forall|k: int, i: int|
        #![trigger runs[k], list[i]]
        0 <= k < runs.len() && 0 <= i < list.len() && list[i].run
            == runs[k].key implies runs[k].places@.contains(i as usize) && runs[k].places@[0]
        <= i by {
        lemma_at_a_place(list, runs[k], i);
    }
    assert forall|k: int| 0 <= k < runs.len() implies {
        let run = #[trigger] runs[k];
        run.seen <==> forall|a: int|
            0 <= a < run.places@.len() ==> list[(#[trigger] run.places@[a]) as int].seen
    } by {
        let run = runs[k];
        if forall|a: int|
            0 <= a < run.places@.len() ==> list[(#[trigger] run.places@[a]) as int].seen {
            assert forall|i: int|
                0 <= i < list.len() && (#[trigger] list[i]).run == run.key implies list[i].seen by {
                lemma_at_a_place(list, run, i);
                let a = choose|a: int| 0 <= a < run.places@.len() && run.places@[a] == i as usize;
                assert(list[run.places@[a] as int].seen);
            }
        }
    }
}

/// An entry of a run's key is at one of its places, and none is before its first.
proof fn lemma_at_a_place(list: Seq<Deletion>, run: Run, i: int)
    requires
        list.len() <= usize::MAX,
        spec_right(list, run),
        0 <= i < list.len(),
        list[i].run == run.key,
    ensures
        run.places@.contains(i as usize),
        run.places@[0] <= i,
{
    let places = run.places@;
    assert(places.contains(i as usize));
    let a = choose|a: int| 0 <= a < places.len() && places[a] == i as usize;
    assert(places[0] <= places[a]);
}

/// What the runs are to each other, in the entries' own terms.
pub(super) proof fn lemma_runs_apart(list: Seq<Deletion>, runs: Seq<Run>)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, runs),
    ensures
        forall|j: int, k: int|
            0 <= j < k < runs.len() ==> (#[trigger] runs[j]).key != (#[trigger] runs[k]).key,
        spec_by_time(list) ==> forall|j: int, k: int|
            0 <= j < k < runs.len() ==> (#[trigger] runs[j]).at >= (#[trigger] runs[k]).at,
        list.len() == 0 <==> runs.len() == 0,
{
    lemma_runs_in_words(list, runs);
    assert forall|j: int, k: int| 0 <= j < k < runs.len() implies (#[trigger] runs[j]).key != (
    #[trigger] runs[k]).key by {
        if runs[j].key == runs[k].key {
            lemma_same_run(list, runs[j], runs[k]);
        }
    }
    if list.len() > 0 {
        assert(spec_named(runs, list[0].run));
    }
    if runs.len() > 0 {
        assert(runs[0].places@[0] < list.len());
    }
    if spec_by_time(list) {
        assert forall|j: int, k: int| 0 <= j < k < runs.len() implies (#[trigger] runs[j]).at >= (
        #[trigger] runs[k]).at by {
            assert(runs[k].places@[0] < list.len());
        }
    }
}

/// Two right runs of one list with one key are the same.
proof fn lemma_same_run(list: Seq<Deletion>, one: Run, other: Run)
    requires
        spec_right(list, one),
        spec_right(list, other),
        one.key == other.key,
    ensures
        one.places@ == other.places@,
        one.room == other.room,
        one.at == other.at,
        one.seen == other.seen,
{
    lemma_ascending(one.places@, other.places@);
}

/// IB-35, over time: once the deletion of a message is listed, hearing of it
/// again changes nothing, whatever is said of it then: who did it, when, or
/// that the room lists none any more. Neither does hearing the very same again
/// where it was not listed, at the same time.
pub proof fn lemma_ib35_heard_again(
    list: Seq<Deletion>,
    heard: Deleted,
    now: u64,
    again: Deleted,
    then: u64,
)
    requires
        spec_goes_in(list, heard, now) && again.event == heard.event || again == heard && then
            == now,
    ensures
        spec_heard(spec_heard(list, heard, now), again, then) == spec_heard(list, heard, now),
{
    if spec_goes_in(list, heard, now) {
        let new = spec_entry(heard, spec_time(heard, now), spec_run(list, heard));
        lemma_put(list, new);
        assert(spec_heard(list, heard, now)[spec_slot(list, new.at, 0)].event == again.event);
    }
}

/// IB-35, over time: what a full list let go does not come back, seen or not,
/// when it is heard again: another deletion later in time takes its place, and
/// the last entry then is no older than what went. That holds where the time that
/// its sender's server gave is no later than that of the last entry.
pub proof fn lemma_ib35_what_went_stays_away(
    list: Seq<Deletion>,
    heard: Deleted,
    now: u64,
    went: Deleted,
    then: u64,
)
    requires
        list.len() == 100,
        spec_by_time(list),
        went.at <= list[99].at,
    ensures
        spec_heard(list, heard, now).len() == 100,
        spec_heard(list, heard, now)[99].at >= list[99].at,
        spec_heard(spec_heard(list, heard, now), went, then) == spec_heard(list, heard, now),
{
    if spec_goes_in(list, heard, now) {
        let new = spec_entry(heard, spec_time(heard, now), spec_run(list, heard));
        lemma_put(list, new);
    }
}

/// IB-35, over time: no entry is later than the time it was heard at, so one
/// whose sender's server gave a time that is yet to come does not stay above all
/// that follows: what is heard later, with a later time of its own, stands before
/// it.
pub proof fn lemma_ib35_no_entry_is_of_the_future(
    list: Seq<Deletion>,
    ahead: Deleted,
    now: u64,
    next: Deleted,
    then: u64,
)
    requires
        list.len() < 99,
        spec_goes_in(list, ahead, now),
        spec_goes_in(spec_heard(list, ahead, now), next, then),
        forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).at <= now,
        now <= next.at <= then,
    ensures
        forall|i: int|
            0 <= i < spec_heard(list, ahead, now).len() ==> (#[trigger] spec_heard(
                list,
                ahead,
                now,
            )[i]).at <= now,
        spec_heard(spec_heard(list, ahead, now), next, then)[0].event == next.event,
{
    let one = spec_entry(ahead, spec_time(ahead, now), spec_run(list, ahead));
    lemma_put(list, one);
    let had = spec_heard(list, ahead, now);
    let two = spec_entry(next, spec_time(next, then), spec_run(had, next));
    lemma_put(had, two);
}

/// A list by time is the same whether it is cut before or after another
/// deletion is put in.
proof fn lemma_cut_first(list: Seq<Deletion>, new: Deletion)
    requires
        spec_by_time(list),
        forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).at != new.at,
    ensures
        ({
            let cut = spec_first_ones(list);
            spec_first_ones(cut.insert(spec_slot(cut, new.at, 0), new)) == spec_first_ones(
                list.insert(spec_slot(list, new.at, 0), new),
            )
        }),
{
    let cut = spec_first_ones(list);
    let (p, q) = (spec_slot(cut, new.at, 0), spec_slot(list, new.at, 0));
    lemma_slot(cut, new.at, 0);
    lemma_slot(list, new.at, 0);
    if q < cut.len() {
        if p < q {
            assert(cut[p] == list[p]);
        }
        if q < p {
            assert(cut[q] == list[q]);
        }
    } else if p < cut.len() {
        assert(cut[p] == list[p]);
    }
    assert(spec_first_ones(cut.insert(p, new)) =~= spec_first_ones(list.insert(q, new)));
}

/// IB-35. A list without what the order of arrival has a say in: which runs its
/// entries are of.
pub closed spec fn spec_bare(list: Seq<Deletion>) -> Seq<Deletion> {
    list.map_values(|entry: Deletion| Deletion { run: 0, ..entry })
}

/// Runs have no say in where a time stands.
proof fn lemma_slot_bare(list: Seq<Deletion>, at: u64, from: int)
    requires
        0 <= from <= list.len(),
    ensures
        spec_slot(spec_bare(list), at, from) == spec_slot(list, at, from),
    decreases list.len() - from,
{
    if from < list.len() {
        lemma_slot_bare(list, at, from + 1);
    }
}

/// What a deletion of a time of its own does to a list by time, put shortly.
proof fn lemma_heard_shortly(list: Seq<Deletion>, heard: Deleted, now: u64)
    requires
        list.len() <= 100,
        spec_by_time(list),
        spec_is_told(heard),
        heard.at <= now,
        !spec_has(list, heard.event),
        forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).at != heard.at,
    ensures
        spec_bare(spec_heard(list, heard, now)) == spec_put(
            spec_bare(list),
            spec_entry(heard, heard.at, 0),
        ),
{
    let bare = spec_bare(list);
    let new = spec_entry(heard, heard.at, 0);
    let p = spec_slot(list, heard.at, 0);
    lemma_slot(list, heard.at, 0);
    lemma_slot_bare(list, heard.at, 0);
    if spec_too_old(list, heard.at) {
        assert(p == 100);
        assert(spec_put(bare, new) =~= bare);
    } else {
        assert(spec_bare(spec_heard(list, heard, now)) =~= spec_put(bare, new));
    }
}

/// IB-35, as a relation: two deletions of different times, neither of them yet to
/// come, leave the same list in whichever order they are heard and whenever, also
/// where it is full, but for the runs they are of. So one that a look through a
/// gap finds later stands where it would have stood.
pub proof fn lemma_ib35_the_order_of_arrival_has_no_say(
    list: Seq<Deletion>,
    one: Deleted,
    other: Deleted,
    first: u64,
    second: u64,
)
    requires
        list.len() <= 100,
        spec_by_time(list),
        spec_is_told(one) && spec_is_told(other),
        one.event != other.event && one.at != other.at,
        one.at <= first && one.at <= second && other.at <= first && other.at <= second,
        !spec_has(list, one.event) && !spec_has(list, other.event),
        forall|i: int|
            0 <= i < list.len() ==> (#[trigger] list[i]).at != one.at && list[i].at != other.at,
    ensures
        spec_bare(spec_heard(spec_heard(list, one, first), other, second)) == spec_bare(
            spec_heard(spec_heard(list, other, first), one, second),
        ),
{
    let bare = spec_bare(list);
    let (a, b) = (spec_entry(one, one.at, 0), spec_entry(other, other.at, 0));
    lemma_two_heard(list, one, other, first, second);
    lemma_two_heard(list, other, one, first, second);
    if one.at > other.at {
        lemma_put_in_twice(bare, a, b);
    } else {
        lemma_put_in_twice(bare, b, a);
    }
}

/// Two entries that are put into a list by time leave the same list in either
/// order, `one` being the later.
proof fn lemma_put_in_twice(list: Seq<Deletion>, one: Deletion, other: Deletion)
    requires
        spec_by_time(list),
        one.at > other.at,
    ensures
        ({
            let l = list.insert(spec_slot(list, one.at, 0), one);
            let m = list.insert(spec_slot(list, other.at, 0), other);
            l.insert(spec_slot(l, other.at, 0), other) == m.insert(spec_slot(m, one.at, 0), one)
        }),
{
    lemma_slot(list, one.at, 0);
    lemma_slot(list, other.at, 0);
    lemma_slots(list, one, other);
}

/// Where two entries stand in a list by time, `one` being the later.
proof fn lemma_slots(list: Seq<Deletion>, one: Deletion, other: Deletion)
    requires
        spec_by_time(list),
        one.at > other.at,
    ensures
        ({
            let (p, q) = (spec_slot(list, one.at, 0), spec_slot(list, other.at, 0));
            &&& p <= q
            &&& spec_slot(list.insert(p, one), other.at, 0) == q + 1
            &&& spec_slot(list.insert(q, other), one.at, 0) == p
        }),
{
    let (p, q) = (spec_slot(list, one.at, 0), spec_slot(list, other.at, 0));
    lemma_slot(list, one.at, 0);
    lemma_slot(list, other.at, 0);
    if q < p {
    }
    let l = list.insert(p, one);
    let m = list.insert(q, other);
    let (r, s) = (spec_slot(l, other.at, 0), spec_slot(m, one.at, 0));
    lemma_slot(l, other.at, 0);
    lemma_slot(m, one.at, 0);
    assert(r == q + 1) by {
        if r < q + 1 {
            assert(l[r].at > other.at) by {
                if r < p {
                    assert(l[r] == list[r]);
                }
            }
        }
        if r > q + 1 {
            assert(l[q + 1] == list[q]);
        }
    }
    assert(s == p) by {
        if s < p {
        }
        if s > p {
            if p < q {
                assert(m[p] == list[p]);
            }
        }
    }
}

/// What two deletions of different times do to a list by time, put shortly.
proof fn lemma_two_heard(list: Seq<Deletion>, one: Deleted, other: Deleted, first: u64, second: u64)
    requires
        list.len() <= 100,
        spec_by_time(list),
        spec_is_told(one) && spec_is_told(other),
        one.at <= first && other.at <= second,
        one.event != other.event && one.at != other.at,
        !spec_has(list, one.event) && !spec_has(list, other.event),
        forall|i: int|
            0 <= i < list.len() ==> (#[trigger] list[i]).at != one.at && list[i].at != other.at,
    ensures
        ({
            let bare = spec_bare(list);
            let (a, b) = (spec_entry(one, one.at, 0), spec_entry(other, other.at, 0));
            let l = bare.insert(spec_slot(bare, one.at, 0), a);
            spec_bare(spec_heard(spec_heard(list, one, first), other, second)) == spec_first_ones(
                l.insert(spec_slot(l, other.at, 0), b),
            )
        }),
{
    let bare = spec_bare(list);
    let (a, b) = (spec_entry(one, one.at, 0), spec_entry(other, other.at, 0));
    let p = spec_slot(bare, one.at, 0);
    let l = bare.insert(p, a);
    let then = spec_heard(list, one, first);
    lemma_slot(bare, one.at, 0);
    lemma_heard_shortly(list, one, first);
    assert(spec_bare(then) == spec_first_ones(l));
    assert forall|i: int| 0 <= i < l.len() implies (#[trigger] l[i]).at != other.at && l[i].event
        != other.event by {
        if i != p {
            let j = if i < p {
                i
            } else {
                i - 1
            };
            assert(l[i] == bare[j]);
            assert(list[j].at != other.at);
        }
    }
    assert(spec_by_time(l)) by {
        assert forall|i: int, j: int| 0 <= i < j < l.len() implies (#[trigger] l[i]).at >= (
        #[trigger] l[j]).at by {
            let x = if i <= p {
                i
            } else {
                i - 1
            };
            if j > p {
                assert(l[j] == bare[j - 1]);
                assert(list[x].at >= list[j - 1].at);
                if i < p {
                } else if i == p {
                    assert(bare[p].at <= one.at);
                }
            } else if j < p {
                assert(list[i].at >= list[j].at);
            }
        }
    }
    assert forall|i: int| 0 <= i < then.len() implies (#[trigger] then[i]).at == l[i].at
        && then[i].event == l[i].event by {
        assert(spec_bare(then)[i] == l[i]);
    }
    assert(spec_by_time(then));
    lemma_heard_shortly(then, other, second);
    lemma_cut_first(l, b);
}

/// IB-36. No other runs than one list of them are a list's: the contract of
/// [`runs`] allows one answer.
pub proof fn lemma_ib36_one_answer(list: Seq<Deletion>, one: Seq<Run>, other: Seq<Run>)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, one),
        spec_runs(list, other),
    ensures
        one.len() == other.len(),
        forall|k: int|
            0 <= k < one.len() ==> {
                &&& (#[trigger] one[k]).places@ == other[k].places@ && one[k].key == other[k].key
                &&& one[k].room == other[k].room && one[k].at == other[k].at
                &&& one[k].seen == other[k].seen
            },
{
    let firsts = Seq::new(one.len(), |k: int| one[k].places@[0]);
    let others = Seq::new(other.len(), |k: int| other[k].places@[0]);
    assert forall|q: usize| #[trigger] firsts.contains(q) <==> others.contains(q) by {
        if firsts.contains(q) {
            lemma_same_first_place(list, one, other, q);
        }
        if others.contains(q) {
            lemma_same_first_place(list, other, one, q);
        }
    }
    lemma_ascending(firsts, others);
    assert forall|k: int| 0 <= k < one.len() implies {
        &&& (#[trigger] one[k]).places@ == other[k].places@ && one[k].key == other[k].key
        &&& one[k].room == other[k].room && one[k].at == other[k].at
        &&& one[k].seen == other[k].seen
    } by {
        assert(firsts[k] == others[k]);
        assert(one[k].places@.contains(one[k].places@[0]));
        assert(other[k].places@.contains(other[k].places@[0]));
        lemma_same_run(list, one[k], other[k]);
    }
}

/// Where one answer has a run with a first place, another has one too.
proof fn lemma_same_first_place(list: Seq<Deletion>, one: Seq<Run>, other: Seq<Run>, q: usize)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, one),
        spec_runs(list, other),
        Seq::new(one.len(), |k: int| one[k].places@[0]).contains(q),
    ensures
        Seq::new(other.len(), |k: int| other[k].places@[0]).contains(q),
{
    let firsts = Seq::new(one.len(), |k: int| one[k].places@[0]);
    let others = Seq::new(other.len(), |k: int| other[k].places@[0]);
    let k = choose|k: int| 0 <= k < firsts.len() && firsts[k] == q;
    assert(one[k].places@.contains(q));
    assert(spec_named(other, list[q as int].run));
    let j = choose|j: int| 0 <= j < other.len() && (#[trigger] other[j]).key == list[q as int].run;
    lemma_same_run(list, one[k], other[j]);
    assert(others[j] == q);
}

/// IB-36, over time: whatever is heard, an entry that the list still has is of
/// the run it was of, and a run of which one is left is still there under its
/// key: also in a full list, and also where the one that went is the first it had.
/// So the entry of the inbox stays the same one, however it grows or shrinks.
pub proof fn lemma_ib36_a_run_keeps_its_key(
    list: Seq<Deletion>,
    heard: Deleted,
    now: u64,
    one: Seq<Run>,
    other: Seq<Run>,
    a: int,
    i: int,
)
    requires
        list.len() < usize::MAX,
        spec_runs(list, one),
        spec_runs(spec_heard(list, heard, now), other),
        0 <= a < one.len(),
        one[a].places@.contains(i as usize) && 0 <= i < 99,
    ensures
        exists|b: int|
            0 <= b < other.len() && (#[trigger] other[b]).key == one[a].key
                && other[b].places@.len() > 0 && forall|j: int|
                0 <= j < 99 && #[trigger] one[a].places@.contains(j as usize) ==> exists|c: int|
                    0 <= c < other[b].places@.len() && spec_heard(
                        list,
                        heard,
                        now,
                    )[#[trigger] other[b].places@[c] as int] == list[j],
{
    let next = spec_heard(list, heard, now);
    if spec_goes_in(list, heard, now) {
        lemma_put(list, spec_entry(heard, spec_time(heard, now), spec_run(list, heard)));
    }
    assert(next.contains(list[i]));
    let t = choose|t: int| 0 <= t < next.len() && next[t] == list[i];
    assert(spec_named(other, next[t].run));
    let b = choose|b: int| 0 <= b < other.len() && (#[trigger] other[b]).key == next[t].run;
    assert forall|j: int|
        0 <= j < 99 && #[trigger] one[a].places@.contains(j as usize) implies exists|c: int|
        0 <= c < other[b].places@.len() && next[#[trigger] other[b].places@[c] as int]
            == list[j] by {
        assert(next.contains(list[j]));
        let u = choose|u: int| 0 <= u < next.len() && next[u] == list[j];
        assert(other[b].places@.contains(u as usize));
        let c = choose|c: int| 0 <= c < other[b].places@.len() && other[b].places@[c] == u as usize;
        assert(next[other[b].places@[c] as int] == list[j]);
    }
}

/// IB-36, over time: a run that the user has seen is over. Whatever is heard
/// then, nothing joins it, so all of it stays seen; the deletion that is heard
/// makes an entry of its own beside it. It holds for what an event did that did
/// not begin that run, as every event is that deletes one message.
pub proof fn lemma_ib36_a_run_that_was_read_is_over(
    list: Seq<Deletion>,
    heard: Deleted,
    now: u64,
    key: u64,
)
    requires
        forall|i: int| 0 <= i < list.len() && (#[trigger] list[i]).run == key ==> list[i].seen,
        heard.deletion != key,
    ensures
        forall|k: int|
            0 <= k < spec_heard(list, heard, now).len() && (#[trigger] spec_heard(
                list,
                heard,
                now,
            )[k]).run == key ==> spec_heard(list, heard, now)[k].seen && list.contains(
                spec_heard(list, heard, now)[k],
            ),
{
    if spec_goes_in(list, heard, now) {
        let new = spec_entry(heard, spec_time(heard, now), spec_run(list, heard));
        lemma_put(list, new);
        lemma_newest(list, heard.room, 0);
    }
}

/// IB-36, over time: where the newest entry of a room is seen, the next deletion
/// there makes an entry by itself, whoever did it and why, under its own event.
pub proof fn lemma_ib36_after_it_is_read_a_new_one_begins(
    list: Seq<Deletion>,
    heard: Deleted,
    now: u64,
    runs: Seq<Run>,
    n: int,
)
    requires
        list.len() < usize::MAX,
        spec_goes_in(list, heard, now),
        0 <= n < list.len() && list[n].room == heard.room && list[n].seen,
        forall|i: int| 0 <= i < n ==> (#[trigger] list[i]).room != heard.room,
        forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).run != heard.deletion,
        spec_runs(spec_heard(list, heard, now), runs),
    ensures
        exists|b: int|
            0 <= b < runs.len() && (#[trigger] runs[b]).key == heard.deletion && !runs[b].seen
                && runs[b].places@ == seq![spec_slot(list, spec_time(heard, now), 0) as usize],
{
    hide(spec_runs);
    hide(spec_put);
    let next = spec_heard(list, heard, now);
    let p = spec_slot(list, spec_time(heard, now), 0);
    lemma_newest(list, heard.room, 0);
    lemma_where_it_goes(list, heard, now);
    assert(next[p].run == heard.deletion);
    assert forall|q: int| 0 <= q < next.len() && q != p implies (#[trigger] next[q]).run
        != heard.deletion by {
        assert(list.contains(next[q]));
    }
    lemma_one_entry_alone(next, runs, p);
}

/// The run of an entry that no other entry shares.
proof fn lemma_one_entry_alone(list: Seq<Deletion>, runs: Seq<Run>, p: int)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, runs),
        0 <= p < list.len(),
        !list[p].seen,
        forall|q: int| 0 <= q < list.len() && q != p ==> (#[trigger] list[q]).run != list[p].run,
    ensures
        exists|b: int|
            0 <= b < runs.len() && (#[trigger] runs[b]).key == list[p].run && !runs[b].seen
                && runs[b].places@ == seq![p as usize],
{
    assert(spec_named(runs, list[p].run));
    let b = choose|b: int| 0 <= b < runs.len() && (#[trigger] runs[b]).key == list[p].run;
    let alone = seq![p as usize];
    assert(alone[0] == p as usize);
    lemma_ascending(runs[b].places@, alone);
}

/// IB-40, over time: once the user has seen what marking a room names, every
/// entry of the room is seen, and in a list that holds a message once every other
/// is as it was.
pub proof fn lemma_ib40_a_marking_sees_the_room_and_no_other(list: Seq<Deletion>, room: u64)
    ensures
        ({
            let after = spec_seen(list, spec_unseen_in(list, room, list.len()));
            &&& after.len() == list.len()
            &&& forall|i: int|
                0 <= i < list.len() && (#[trigger] list[i]).room == room ==> after[i].seen
            &&& spec_one_an_event(list) ==> forall|i: int|
                0 <= i < list.len() && (#[trigger] list[i]).room != room ==> after[i] == list[i]
        }),
{
    lemma_unseen_in(list, room, list.len());
    let events = spec_unseen_in(list, room, list.len());
    let after = spec_seen(list, events);
    assert forall|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).room == room implies after[i].seen by {
        assert(!list[i].seen ==> spec_waits_in(list, room, list[i].event, list.len()));
    }
    if spec_one_an_event(list) {
        assert forall|i: int|
            0 <= i < list.len() && (#[trigger] list[i]).room != room implies after[i]
            == list[i] by {
            assert(!events.contains(list[i].event));
        }
    }
}

/// A deletion as D1081 lists it, for the examples: Kenji, who is 1, deleted a
/// message that the account wrote, for the reason 7. The event that did it has
/// the message's number and 100.
pub closed spec fn spec_by_kenji(room: u64, event: u64, at: u64) -> Deleted {
    Deleted {
        room,
        event,
        deletion: (event + 100) as u64,
        at,
        by: Hand::Other,
        own: Some(true),
        kind: Kind::Message,
        already: false,
        lists: true,
        person: 1,
        reason: Some(7),
    }
}

/// The entry of such a deletion, unseen and of the run `run`.
pub open(super) spec fn spec_kenjis(room: u64, event: u64, at: u64, run: u64) -> Deletion {
    Deletion {
        room,
        event,
        deletion: (event + 100) as u64,
        at,
        person: 1,
        reason: Some(7),
        run,
        seen: false,
    }
}

/// IB-35 in values, D1081's cases one by one, on a list that has one deletion,
/// which the user has seen, at the time 1000. A later one goes first and an
/// earlier one last, whichever is heard first, and one of the same time first; one
/// of the time 5000 has the time 1000. What the account did itself, what another
/// account of its profile did and what nobody says who did is not listed; nor is
/// what somebody else wrote, what this computer has no copy of, what was neither a
/// message nor unclear, what had been deleted already, and what the room does not
/// list. One without a reason is, and so is what was encrypted.
pub proof fn lemma_ib35_in_values()
    ensures
        ({
            let had = Deletion { seen: true, ..spec_kenjis(1, 10, 50, 110) };
            let list = seq![had];
            let new = spec_by_kenji(2, 11, 60);
            let entry = spec_kenjis(2, 11, 60, 111);
            let far = spec_by_kenji(2, 11, 5000);
            &&& spec_heard(Seq::empty(), spec_by_kenji(1, 10, 50), 1000) == seq![
                spec_kenjis(1, 10, 50, 110),
            ]
            &&& spec_heard(list, new, 1000) == seq![entry, had]
            &&& spec_heard(list, new, 60) == seq![entry, had]
            &&& spec_heard(list, new, 40) == seq![had, spec_kenjis(2, 11, 40, 111)]
            &&& spec_heard(list, far, 1000) == seq![spec_kenjis(2, 11, 1000, 111), had]
            &&& spec_heard(list, spec_by_kenji(1, 12, 40), 1000) == seq![
                had,
                spec_kenjis(1, 12, 40, 112),
            ]
            &&& spec_heard(list, spec_by_kenji(1, 13, 50), 1000) == seq![
                spec_kenjis(1, 13, 50, 113),
                had,
            ]
            &&& spec_heard(list, Deleted { reason: None, ..new }, 1000) == seq![
                Deletion { reason: None, ..entry },
                had,
            ]
            &&& spec_heard(list, Deleted { kind: Kind::Unclear, ..new }, 1000) == seq![entry, had]
            &&& spec_heard(list, spec_by_kenji(1, 10, 70), 1000) == list
            &&& spec_heard(list, Deleted { by: Hand::Own, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { by: Hand::Profile, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { by: Hand::Unknown, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { own: Some(false), ..new }, 1000) == list
            &&& spec_heard(list, Deleted { own: None, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { kind: Kind::Other, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { already: true, ..new }, 1000) == list
            &&& spec_heard(list, Deleted { lists: false, ..new }, 1000) == list
            &&& spec_seen(seq![entry, had], seq![11u64, 5]) == seq![
                Deletion { seen: true, ..entry },
                had,
            ]
            &&& spec_seen(seq![entry, had], Seq::empty()) == seq![entry, had]
            &&& spec_seen(seq![entry, had], seq![111u64]) == seq![entry, had]
        }),
{
    let had = Deletion { seen: true, ..spec_kenjis(1, 10, 50, 110) };
    let list = seq![had];
    let entry = spec_kenjis(2, 11, 60, 111);
    let new = spec_by_kenji(2, 11, 60);
    reveal_with_fuel(spec_slot, 2);
    reveal_with_fuel(spec_newest, 2);
    assert(spec_heard(Seq::empty(), spec_by_kenji(1, 10, 50), 1000) =~= seq![
        spec_kenjis(1, 10, 50, 110),
    ]);
    assert(spec_heard(list, new, 1000) =~= seq![entry, had]);
    assert(spec_heard(list, new, 60) =~= seq![entry, had]);
    assert(spec_heard(list, new, 40) =~= seq![had, spec_kenjis(2, 11, 40, 111)]);
    assert(spec_heard(list, spec_by_kenji(2, 11, 5000), 1000) =~= seq![
        spec_kenjis(2, 11, 1000, 111),
        had,
    ]);
    assert(spec_heard(list, spec_by_kenji(1, 12, 40), 1000) =~= seq![
        had,
        spec_kenjis(1, 12, 40, 112),
    ]);
    assert(spec_heard(list, spec_by_kenji(1, 13, 50), 1000) =~= seq![
        spec_kenjis(1, 13, 50, 113),
        had,
    ]);
    assert(spec_heard(list, Deleted { reason: None, ..new }, 1000) =~= seq![
        Deletion { reason: None, ..entry },
        had,
    ]);
    assert(spec_heard(list, Deleted { kind: Kind::Unclear, ..new }, 1000) =~= seq![entry, had]);
    assert(list[0].event == 10);
    let events = seq![11u64, 5];
    assert(events[0] == 11 && events[1] == 5);
    assert(spec_seen(seq![entry, had], events) =~= seq![Deletion { seen: true, ..entry }, had]);
    assert(spec_seen(seq![entry, had], Seq::empty()) =~= seq![entry, had]);
    assert(spec_seen(seq![entry, had], seq![111u64]) =~= seq![entry, had]);
}

/// IB-35 in values, a full list of deletions at the times 1000, 999 and down to
/// 901, all of one run: a later one goes in and the oldest goes, seen or not; one
/// of the time 905 goes in between; and one of the time 901 or before does not, nor
/// any at the time 901. The run keeps its key, though its first is gone (IB-36).
pub proof fn lemma_ib35_a_full_list_in_values(list: Seq<Deletion>)
    requires
        list.len() == 100,
        forall|i: int|
            0 <= i < 100 ==> #[trigger] list[i] == spec_kenjis(
                1,
                (1099 - i) as u64,
                (1000 - i) as u64,
                1100,
            ),
    ensures
        ({
            let new = spec_kenjis(1, 1, 1001, 1100);
            let between = spec_kenjis(1, 1, 905, 1100);
            &&& spec_heard(list, spec_by_kenji(1, 1, 1001), 2000) == seq![new] + list.take(99)
            &&& spec_heard(list, spec_by_kenji(1, 1, 905), 2000) == list.take(95) + seq![between]
                + list.subrange(95, 99)
            &&& spec_heard(list, spec_by_kenji(1, 1, 901), 2000) == list
            &&& spec_heard(list, spec_by_kenji(1, 1, 5), 2000) == list
            &&& spec_heard(list, spec_by_kenji(1, 1, 1001), 901) == list
        }),
{
    lemma_slot(list, 905, 0);
    lemma_slot(list, 1001, 0);
    let p = spec_slot(list, 1001, 0);
    let q = spec_slot(list, 905, 0);
    assert(p == 0) by {
        if p > 0 {
            assert(list[0].at > 1001);
        }
    }
    assert(q == 95) by {
        if q > 95 {
            assert(list[95].at > 905);
        }
        if q < 95 {
            assert(list[q].at > 905);
        }
    }
    assert(list[0].room == 1);
    assert(list[99].at == 901);
    assert(spec_heard(list, spec_by_kenji(1, 1, 1001), 2000) =~= seq![spec_kenjis(1, 1, 1001, 1100)]
        + list.take(99));
    assert(spec_heard(list, spec_by_kenji(1, 1, 905), 2000) =~= list.take(95) + seq![
        spec_kenjis(1, 1, 905, 1100),
    ] + list.subrange(95, 99));
}

/// IB-36 in values, the list of the example: in room 1 Kenji deleted two messages
/// that the user has read of, with one in room 2 between them, then one more, and
/// one more that was sent long before and heard last.
pub open(super) spec fn spec_example() -> Seq<Deletion> {
    seq![
        spec_kenjis(1, 5, 50, 105),
        Deletion { seen: true, ..spec_kenjis(1, 4, 40, 101) },
        spec_kenjis(2, 3, 30, 103),
        Deletion { seen: true, ..spec_kenjis(1, 1, 10, 101) },
        spec_kenjis(1, 6, 5, 105),
    ]
}

/// IB-36 in values: how the list of [`spec_example`] comes about, one step after
/// another; and of what run the next in room 1 would be: of the last, or of its
/// own where another person did it, for another reason or for none.
pub proof fn lemma_ib36_step_by_step()
    ensures
        ({
            let first = seq![spec_kenjis(1, 1, 10, 101)];
            let two = seq![spec_kenjis(2, 3, 30, 103), first[0]];
            let three = seq![spec_kenjis(1, 4, 40, 101), two[0], two[1]];
            let read = spec_seen(three, seq![4u64, 1]);
            let four = seq![spec_kenjis(1, 5, 50, 105), read[0], read[1], read[2]];
            let next = spec_by_kenji(1, 7, 70);
            &&& spec_heard(Seq::empty(), spec_by_kenji(1, 1, 10), 1000) == first
            &&& spec_heard(first, spec_by_kenji(2, 3, 30), 1000) == two
            &&& spec_heard(two, spec_by_kenji(1, 4, 40), 1000) == three
            &&& spec_heard(read, spec_by_kenji(1, 5, 50), 1000) == four
            &&& spec_heard(four, spec_by_kenji(1, 6, 5), 1000) == spec_example()
            &&& spec_heard(spec_example(), next, 1000)[0] == spec_kenjis(1, 7, 70, 105)
            &&& spec_heard(spec_example(), Deleted { person: 2, ..next }, 1000)[0].run == 107
            &&& spec_heard(spec_example(), Deleted { reason: Some(8), ..next }, 1000)[0].run == 107
            &&& spec_heard(spec_example(), Deleted { reason: None, ..next }, 1000)[0].run == 107
            &&& spec_heard(spec_example(), Deleted { room: 3, ..next }, 1000)[0].run == 107
            &&& spec_heard(spec_example(), Deleted { room: 2, ..next }, 1000)[0].run == 103
        }),
{
    let first = seq![spec_kenjis(1, 1, 10, 101)];
    let two = seq![spec_kenjis(2, 3, 30, 103), first[0]];
    let three = seq![spec_kenjis(1, 4, 40, 101), two[0], two[1]];
    let events = seq![4u64, 1];
    let read = spec_seen(three, events);
    let four = seq![spec_kenjis(1, 5, 50, 105), read[0], read[1], read[2]];
    reveal_with_fuel(spec_slot, 6);
    reveal_with_fuel(spec_newest, 6);
    assert(events[0] == 4 && events[1] == 1);
    assert(three[0].event == 4 && three[1].event == 3 && three[2].event == 1);
    assert(read[0] == Deletion { seen: true, ..three[0] } && read[1] == three[1] && read[2]
        == Deletion { seen: true, ..three[2] });
    assert(spec_heard(Seq::empty(), spec_by_kenji(1, 1, 10), 1000) =~= first);
    assert(spec_heard(first, spec_by_kenji(2, 3, 30), 1000) =~= two);
    assert(spec_heard(two, spec_by_kenji(1, 4, 40), 1000) =~= three);
    assert(spec_heard(read, spec_by_kenji(1, 5, 50), 1000) =~= four);
    assert(spec_heard(four, spec_by_kenji(1, 6, 5), 1000) =~= spec_example());
    let list = spec_example();
    assert(list[0].event == 5 && list[1].event == 4 && list[2].event == 3 && list[3].event == 1
        && list[4].event == 6);
}

/// IB-36 in values: the runs of [`spec_example`], by their places. The one that
/// was read stays apart from what came after it, whatever stands between them and
/// wherever the late one stands. And IB-40: what marking each room sees.
pub proof fn lemma_ib36_in_values(runs: Seq<Run>)
    requires
        spec_runs(spec_example(), runs),
    ensures
        runs.len() == 3,
        runs[0].places@ == seq![0usize, 4] && runs[0].key == 105 && runs[0].at == 50,
        runs[1].places@ == seq![1usize, 3] && runs[1].key == 101 && runs[1].at == 40,
        runs[2].places@ == seq![2usize] && runs[2].key == 103 && runs[2].at == 30,
        runs[0].room == 1 && runs[1].room == 1 && runs[2].room == 2,
        !runs[0].seen && runs[1].seen && !runs[2].seen,
        spec_unseen_in(spec_example(), 1, 5) == seq![5u64, 6],
        spec_unseen_in(spec_example(), 2, 5) == seq![3u64],
        spec_unseen_in(spec_example(), 3, 5) == Seq::<u64>::empty(),
{
    hide(spec_right);
    lemma_the_three_runs(runs);
    let list = spec_example();
    assert(!list[0].seen && list[1].seen && !list[2].seen && list[3].seen && !list[4].seen);
    assert(list[0].room == 1 && list[1].room == 1 && list[2].room == 2 && list[3].room == 1
        && list[4].room == 1);
    reveal_with_fuel(spec_unseen_in, 6);
    assert(spec_unseen_in(list, 1, 5) =~= seq![5u64, 6]);
    assert(spec_unseen_in(list, 2, 5) =~= seq![3u64]);
}

/// The runs of the example.
proof fn lemma_the_three_runs(runs: Seq<Run>)
    requires
        spec_runs(spec_example(), runs),
    ensures
        runs.len() == 3,
        runs[0].places@ == seq![0usize, 4] && runs[0].key == 105 && runs[0].at == 50,
        runs[1].places@ == seq![1usize, 3] && runs[1].key == 101 && runs[1].at == 40,
        runs[2].places@ == seq![2usize] && runs[2].key == 103 && runs[2].at == 30,
        runs[0].room == 1 && runs[1].room == 1 && runs[2].room == 2,
        !runs[0].seen && runs[1].seen && !runs[2].seen,
{
    hide(spec_right);
    let list = spec_example();
    assert(list[0].run == 105 && list[1].run == 101 && list[2].run == 103);
    lemma_runs_apart(list, runs);
    let a = lemma_run_at(list, runs, 0);
    let b = lemma_run_at(list, runs, 1);
    let c = lemma_run_at(list, runs, 2);
    assert(spec_right(list, runs[a]) && spec_right(list, runs[b]) && spec_right(list, runs[c]));
    lemma_run_of_the_example(runs[a]);
    lemma_run_of_the_example(runs[b]);
    lemma_run_of_the_example(runs[c]);
    assert(a < b && b < c) by {
        assert(runs[a].places@[0] == 0 && runs[b].places@[0] == 1 && runs[c].places@[0] == 2);
    }
    if runs.len() > 3 {
        let k = if a != 0 {
            0
        } else if b != 1 {
            1
        } else if c != 2 {
            2
        } else {
            3
        };
        assert(spec_right(list, runs[k]));
        lemma_run_of_the_example(runs[k]);
        assert(runs[k].key == runs[a].key || runs[k].key == runs[b].key || runs[k].key
            == runs[c].key);
    }
}

/// What a run of the example is, by its key.
proof fn lemma_run_of_the_example(run: Run)
    requires
        spec_right(spec_example(), run),
    ensures
        run.key == 105 || run.key == 101 || run.key == 103,
        run.key == 105 ==> run.places@ == seq![0usize, 4] && run.room == 1 && run.at == 50
            && !run.seen,
        run.key == 101 ==> run.places@ == seq![1usize, 3] && run.room == 1 && run.at == 40
            && run.seen,
        run.key == 103 ==> run.places@ == seq![2usize] && run.room == 2 && run.at == 30
            && !run.seen,
{
    let list = spec_example();
    assert(list[0].run == 105 && list[1].run == 101 && list[2].run == 103 && list[3].run == 101
        && list[4].run == 105);
    assert(run.places@.contains(run.places@[0]));
    let right = if run.key == 105 {
        seq![0usize, 4]
    } else if run.key == 101 {
        seq![1usize, 3]
    } else {
        seq![2usize]
    };
    lemma_places_are(list, run, right);
}

/// The place of the run of an entry among the runs.
proof fn lemma_run_at(list: Seq<Deletion>, runs: Seq<Run>, p: int) -> (k: int)
    requires
        spec_runs(list, runs),
        0 <= p < list.len(),
    ensures
        0 <= k < runs.len(),
        runs[k].key == list[p].run,
{
    assert(spec_named(runs, list[p].run));
    choose|k: int| 0 <= k < runs.len() && (#[trigger] runs[k]).key == list[p].run
}

/// A run of the example has the places `right`.
proof fn lemma_places_are(list: Seq<Deletion>, run: Run, right: Seq<usize>)
    requires
        list == spec_example(),
        spec_right(list, run),
        right == seq![0usize, 4] && run.key == 105 || right == seq![1usize, 3] && run.key == 101
            || right == seq![2usize] && run.key == 103,
    ensures
        run.places@ == right,
{
    assert(list[0].run == 105 && list[1].run == 101 && list[2].run == 103 && list[3].run == 101
        && list[4].run == 105);
    assert(right.len() == 2 ==> right[1] == right[0] + if right[0] == 0 {
        4int
    } else {
        2
    });
    assert forall|q: usize| #[trigger] run.places@.contains(q) <==> right.contains(q) by {
        assert(right.contains(q) ==> q == right[0] || right.len() == 2 && q == right[1]);
        assert(right.contains(right[0]));
        assert(right.len() == 2 ==> right.contains(right[1]));
    }
    lemma_ascending(run.places@, right);
}

} // verus!
