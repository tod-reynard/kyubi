// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaning up after a wave of spam: whose messages are deleted once people were
//! removed or banned, and who came into a room in the last minutes (D1261,
//! D1262).
//!
//! Component 209 of [verification.md](../../../docs/verification.md),
//! properties CU-1 to CU-13. The shell
//!
//! - asks [`offers_to_delete`] whether the question about a removal or a ban has
//!   the choice to delete their messages;
//! - hands what came of each pair of room and person to [`follow`] as an
//!   [`Acted`], with the messages it found, each as a [`Wrote`], and deletes
//!   those whose places come back and no others;
//! - begins an [`Arrivals`] for each room that `--joined` is asked of, shows it
//!   the room's member events from the newest back, each as a [`Change`] with
//!   what the event itself says, stops when [`Arrivals::over`] says so or nothing
//!   older is there, and then asks [`Arrivals::newcomers`] whom a removal or a
//!   ban takes.
//!
//! How far back either goes is [`sweep`](crate::sweep)'s (DL-1, DL-3), and so is
//! which messages are looked for and whether one is deleted (DL-4 to DL-8).
//! Whether somebody is removed or banned is
//! [`moderation`](crate::moderation)'s, which is asked about each newcomer as
//! about anybody else. Nothing here names a person or a room but by the shell's
//! own numbers.
use std::collections::{BTreeMap, BTreeSet};

use vstd::prelude::*;

use crate::moderation::{Act, Power, Refusal};
#[cfg(verus_only)]
use crate::moderation::{Needs, Own, Person, lemma_mo3_who_is_out_already, spec_act_refusal};
#[cfg(verus_only)]
use crate::room_list::Membership;
#[cfg(verus_only)]
use crate::sweep::{
    Fact, lemma_dl6_when_a_run_is_over, spec_after, spec_aged, spec_old_stretch, spec_over,
};
use crate::sweep::{OLD_IN_A_ROW, Range, RangeModel};

verus! {

/// What came of the act on one person in one room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// The homeserver did it.
    Done,
    /// Nothing was sent, for this reason of [`moderation`](crate::moderation)'s.
    Refused(Refusal),
    /// It was not done, or nobody knows whether it was: it failed, was
    /// cancelled, held back, or only asked about.
    Not,
}

/// One person in one room that was acted on, and what came of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Acted {
    /// The shell's number of the room.
    pub room: u64,
    /// The shell's number of the person, the same in every room.
    pub user: u64,
    /// What came of it.
    pub came: Came,
}

/// Where a message that was found stands, and who wrote it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Wrote {
    /// The shell's number of the room.
    pub room: u64,
    /// The shell's number of the sender.
    pub user: u64,
}

/// What a member event's `prev_content` says of the person.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Before {
    /// The event has none.
    Absent,
    /// It is there and its `membership` cannot be read.
    Unreadable,
    /// They were in the room: they had joined.
    In,
    /// They were not in the room: invited, asking to join, gone or banned.
    NotIn,
}

/// What a member event of a room says, and who it is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The shell's number of the person it is about.
    pub user: u64,
    /// When it was sent, by its own word (`origin_server_ts`).
    pub at_ms: u64,
    /// Whether they are in the room after it: they have joined. Invited, asking
    /// to join, gone and banned are not in.
    pub in_now: bool,
    /// What its `prev_content` says.
    pub before: Before,
    /// Whether it names an event that it replaced (`replaces_state`).
    pub replaces: bool,
    /// Whether the person is the account itself.
    pub own: bool,
    /// The person's effective power in the room now.
    pub power: Power,
    /// Whether the command is about them: one of its names or patterns is
    /// theirs, or it has neither.
    pub named: bool,
}

/// What the core makes of a [`Change`] once the whole reading is known. The
/// shell has no use for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// [`Change::user`].
    pub user: u64,
    /// [`Change::at_ms`].
    pub at_ms: u64,
    /// [`Change::in_now`].
    pub in_now: bool,
    /// Whether they were in the room before it; `None` where that is not known.
    pub was_in: Option<bool>,
    /// Whether they are in neither list, whatever else is so: they are spared, or
    /// the command is not about them.
    pub kept_out: bool,
}

/// CU-1. Whether the act on one person in one room reached them, as a removal or
/// a ban does that was done or had nothing to do.
pub closed spec fn spec_reached(act: Act, came: Came) -> bool {
    match (act, came) {
        (Act::Remove | Act::Ban, Came::Done) => true,
        (Act::Remove, Came::Refused(Refusal::NotThere | Refusal::IsBanned)) => true,
        (Act::Ban, Came::Refused(Refusal::AlreadyBanned)) => true,
        _ => false,
    }
}

/// CU-1. What became of a person in a room, by the first `n` pairs: `None` where
/// none of them is that person in that room, and else whether each that is
/// reached them.
pub closed spec fn spec_fate(act: Act, pairs: Seq<Acted>, n: int, room: u64, user: u64) -> Option<
    bool,
>
    decreases n,
{
    if n <= 0 {
        None
    } else {
        let before = spec_fate(act, pairs, n - 1, room, user);
        let pair = pairs[n - 1];
        if pair.room != room || pair.user != user {
            before
        } else {
            Some(before != Some(false) && spec_reached(act, pair.came))
        }
    }
}

/// CU-2 and CU-3. The places of those of the first `n` messages that are
/// deleted.
pub closed spec fn spec_follow(
    act: Act,
    delete: bool,
    pairs: Seq<Acted>,
    found: Seq<Wrote>,
    n: int,
) -> Seq<usize>
    decreases n,
{
    if n <= 0 || !delete {
        Seq::empty()
    } else {
        let before = spec_follow(act, delete, pairs, found, n - 1);
        let message = found[n - 1];
        if spec_fate(act, pairs, pairs.len() as int, message.room, message.user) == Some(true) {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// CU-4. Whether an event is somebody's coming in, from the first millisecond of
/// the span on.
pub closed spec fn spec_entry(since_ms: u64, change: Seen) -> bool {
    change.in_now && change.was_in == Some(false) && change.at_ms >= since_ms
}

/// CU-6. Whether an event in the span may be somebody's coming in, and the
/// homeserver does not say.
pub closed spec fn spec_unsure(since_ms: u64, change: Seen) -> bool {
    change.in_now && change.was_in is None && change.at_ms >= since_ms
}

/// What a room's member events say of one person.
pub ghost struct Story {
    /// Whether they are in the room, by their newest event; `None` without one.
    pub stays: Option<bool>,
    /// Whether one of them says that they are kept out of both lists.
    pub kept_out: bool,
    /// Whether one of them is their coming in, in the span.
    pub entered: bool,
    /// Whether one of them may be, and the homeserver does not say.
    pub unsure: bool,
}

/// CU-4 to CU-7. What the first `n` events say of a person, the newest first.
pub closed spec fn spec_story(since_ms: u64, events: Seq<Seen>, n: int, user: u64) -> Story
    decreases n,
{
    if n <= 0 {
        Story { stays: None, kept_out: false, entered: false, unsure: false }
    } else {
        let before = spec_story(since_ms, events, n - 1, user);
        let change = events[n - 1];
        if change.user != user {
            before
        } else {
            Story {
                stays: if before.stays is Some {
                    before.stays
                } else {
                    Some(change.in_now)
                },
                kept_out: before.kept_out || change.kept_out,
                entered: before.entered || spec_entry(since_ms, change),
                unsure: before.unsure || spec_unsure(since_ms, change),
            }
        }
    }
}

/// CU-5, CU-7 and CU-12. Whether an act is for a person at all: a removal for who
/// is still there, a ban also for who left again, neither for who is spared or
/// not named, and no other act for anybody.
pub closed spec fn spec_meant(act: Act, story: Story) -> bool {
    !story.kept_out && match act {
        Act::Remove => story.stays == Some(true),
        Act::Ban => story.stays is Some,
        _ => false,
    }
}

/// CU-4 to CU-7 and CU-9. Who came in by the first `n` events, each at the place
/// of the newest event that says so.
pub closed spec fn spec_entered(act: Act, since_ms: u64, events: Seq<Seen>, n: int) -> Seq<u64>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_entered(act, since_ms, events, n - 1);
        let user = events[n - 1].user;
        if spec_entry(since_ms, events[n - 1]) && !spec_story(since_ms, events, n - 1, user).entered
            && spec_meant(act, spec_story(since_ms, events, events.len() as int, user)) {
            before.push(user)
        } else {
            before
        }
    }
}

/// CU-5 to CU-7 and CU-9. Of whom the first `n` events leave open whether they
/// came in and no event of all says it, each at the place of the newest event
/// that leaves it open.
pub closed spec fn spec_unclear(act: Act, since_ms: u64, events: Seq<Seen>, n: int) -> Seq<u64>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_unclear(act, since_ms, events, n - 1);
        let user = events[n - 1].user;
        let story = spec_story(since_ms, events, events.len() as int, user);
        if spec_unsure(since_ms, events[n - 1]) && !spec_story(since_ms, events, n - 1, user).unsure
            && !story.entered && spec_meant(act, story) {
            before.push(user)
        } else {
            before
        }
    }
}

/// CU-8. How many events in a row are older than the span, back from the last.
pub closed spec fn spec_old_run(since_ms: u64, events: Seq<Change>) -> nat
    decreases events.len(),
{
    if events.len() == 0 || events.last().at_ms >= since_ms {
        0
    } else {
        1 + spec_old_run(since_ms, events.drop_last())
    }
}

/// CU-8. Whether enough was read: [`OLD_IN_A_ROW`] events in a row, wherever
/// they stand, are older than the span.
pub closed spec fn spec_read_enough(since_ms: u64, events: Seq<Change>) -> bool
    decreases events.len(),
{
    events.len() > 0 && (spec_read_enough(since_ms, events.drop_last()) || spec_old_run(
        since_ms,
        events,
    ) >= OLD_IN_A_ROW)
}

/// CU-11. Whether the homeserver is known to say what an event replaced, by the
/// flag and the first `n` events.
pub closed spec fn spec_tells(reading: ArrivalsModel, n: int) -> bool
    decreases n,
{
    if n <= 0 {
        reading.names_replaced
    } else {
        reading.events[n - 1].replaces || spec_tells(reading, n - 1)
    }
}

/// CU-11. Whether the person was in the room before an event; `None` where that is
/// not known.
pub closed spec fn spec_before(tells: bool, change: Change) -> Option<bool> {
    match change.before {
        Before::In => Some(true),
        Before::NotIn => Some(false),
        Before::Unreadable => None,
        Before::Absent => if tells && !change.replaces {
            Some(false)
        } else {
            None
        },
    }
}

/// CU-7. Whether the person is never taken for a newcomer, whatever the command
/// names.
pub closed spec fn spec_spared(everybody: i64, change: Change) -> bool {
    change.own || match change.power {
        Power::Creator => true,
        Power::Level(level) => level > everybody,
    }
}

/// CU-7, CU-11 and CU-12. What the first `n` events of a reading are taken for.
pub closed spec fn spec_seen(reading: ArrivalsModel, n: int) -> Seq<Seen>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let change = reading.events[n - 1];
        spec_seen(reading, n - 1).push(
            Seen {
                user: change.user,
                at_ms: change.at_ms,
                in_now: change.in_now,
                was_in: spec_before(spec_tells(reading, reading.events.len() as int), change),
                kept_out: spec_spared(reading.everybody, change) || !change.named,
            },
        )
    }
}

/// CU-4 to CU-7, CU-9, CU-11 and CU-12. Whom an act takes, by a whole reading:
/// nobody without a span.
pub closed spec fn spec_taken(act: Act, reading: ArrivalsModel) -> Seq<u64> {
    let n = reading.events.len() as int;
    match reading.range.since {
        Some(since_ms) => spec_entered(act, since_ms, spec_seen(reading, n), n),
        None => Seq::empty(),
    }
}

/// CU-4 to CU-7, CU-9, CU-11 and CU-12. Of whom a whole reading leaves open
/// whether they came in.
pub closed spec fn spec_left_open(act: Act, reading: ArrivalsModel) -> Seq<u64> {
    let n = reading.events.len() as int;
    match reading.range.since {
        Some(since_ms) => spec_unclear(act, since_ms, spec_seen(reading, n), n),
        None => Seq::empty(),
    }
}

/// CU-8. Whether a reading has nothing more to read: at once without a span, and
/// else when enough was read.
pub closed spec fn spec_done(reading: ArrivalsModel) -> bool {
    match reading.range.since {
        Some(since_ms) => spec_read_enough(since_ms, reading.events),
        None => true,
    }
}

/// CU-13. Whether the question about an act offers to delete messages.
pub closed spec fn spec_offers(act: Act, answers: bool, may_delete: Seq<bool>) -> bool {
    (act is Remove || act is Ban) && !answers && may_delete.contains(true)
}

/// CU-1. What became of a person in a room, by the pairs themselves.
proof fn lemma_fate(act: Act, pairs: Seq<Acted>, n: int, room: u64, user: u64)
    requires
        0 <= n <= pairs.len(),
    ensures
        ({
            let fate = spec_fate(act, pairs, n, room, user);
            &&& fate is Some <==> exists|i: int|
                0 <= i < n && (#[trigger] pairs[i]).room == room && pairs[i].user == user
            &&& fate != Some(false) <==> forall|i: int|
                0 <= i < n && (#[trigger] pairs[i]).room == room && pairs[i].user == user
                    ==> spec_reached(act, pairs[i].came)
        }),
    decreases n,
{
    if n > 0 {
        lemma_fate(act, pairs, n - 1, room, user);
    }
}

/// CU-1 to CU-3. Whether a message goes where the user chose it, as
/// [`follow`]'s literal clause has it.
spec fn spec_goes(act: Act, pairs: Seq<Acted>, message: Wrote) -> bool {
    &&& act is Remove || act is Ban
    &&& exists|i: int|
        0 <= i < pairs.len() && (#[trigger] pairs[i]).room == message.room && pairs[i].user
            == message.user
    &&& forall|i: int|
        0 <= i < pairs.len() && (#[trigger] pairs[i]).room == message.room && pairs[i].user
            == message.user ==> {
            ||| pairs[i].came is Done
            ||| act is Remove && pairs[i].came == Came::Refused(Refusal::NotThere)
            ||| act is Remove && pairs[i].came == Came::Refused(Refusal::IsBanned)
            ||| act is Ban && pairs[i].came == Came::Refused(Refusal::AlreadyBanned)
        }
}

/// CU-1 to CU-3. That is where its sender was reached in its own room.
proof fn lemma_goes(act: Act, pairs: Seq<Acted>, message: Wrote)
    ensures
        spec_goes(act, pairs, message) <==> spec_fate(
            act,
            pairs,
            pairs.len() as int,
            message.room,
            message.user,
        ) == Some(true),
{
    let n = pairs.len() as int;
    lemma_fate(act, pairs, n, message.room, message.user);
    if spec_goes(act, pairs, message) {
        match spec_fate(act, pairs, n, message.room, message.user) {
            Some(true) => {},
            Some(false) => {},
            None => {},
        }
    }
}

/// CU-2, CU-3 and CU-9. Which of the first `n` messages are deleted, and in what
/// order.
proof fn lemma_follow(act: Act, delete: bool, pairs: Seq<Acted>, found: Seq<Wrote>, n: int)
    requires
        0 <= n <= found.len() <= usize::MAX,
    ensures
        ({
            let places = spec_follow(act, delete, pairs, found, n);
            &&& forall|at: usize| #[trigger]
                places.contains(at) <==> delete && at < n && spec_fate(
                    act,
                    pairs,
                    pairs.len() as int,
                    found[at as int].room,
                    found[at as int].user,
                ) == Some(true)
            &&& forall|i: int, j: int| 0 <= i < j < places.len() ==> places[i] < places[j]
        }),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 && delete {
        lemma_follow(act, delete, pairs, found, n - 1);
        let before = spec_follow(act, delete, pairs, found, n - 1);
        assert forall|i: int| 0 <= i < before.len() implies #[trigger] before[i] < n - 1 by {
            assert(before.contains(before[i]));
        }
    }
}

/// Whether `fates` holds what became of everybody by the first `n` pairs.
spec fn spec_fates(act: Act, pairs: Seq<Acted>, n: int, fates: BTreeMap<(u64, u64), bool>) -> bool {
    &&& vstd::std_specs::btree::btree_map_wf(&fates)
    &&& forall|room: u64, user: u64|
        #![trigger fates@.contains_key((room, user))]
        #![trigger spec_fate(act, pairs, n, room, user)]
        spec_fate(act, pairs, n, room, user) == if fates@.contains_key((room, user)) {
            Some(fates@[(room, user)])
        } else {
            None
        }
}

/// CU-1. Whether the act on one person in one room reached them.
fn reached(act: Act, came: Came) -> (r: bool)
    ensures
        r == spec_reached(act, came),
{
    matches!(
        (act, came),
        (Act::Remove | Act::Ban, Came::Done)
            | (Act::Remove, Came::Refused(Refusal::NotThere | Refusal::IsBanned))
            | (Act::Ban, Came::Refused(Refusal::AlreadyBanned))
    )
}

/// CU-1. What became of each person in each room that the act was asked for, in
/// one pass.
fn fates_of(act: Act, pairs: &[Acted]) -> (fates: BTreeMap<(u64, u64), bool>)
    ensures
        spec_fates(act, pairs@, pairs@.len() as int, fates),
{
    let mut fates: BTreeMap<(u64, u64), bool> = BTreeMap::new();
    let mut i: usize = 0;
    while i < pairs.len()
        invariant
            i <= pairs.len(),
            spec_fates(act, pairs@, i as int, fates),
        decreases pairs.len() - i,
    {
        broadcast use vstd::laws_cmp::group_laws_cmp;

        let pair = pairs[i];
        let key = (pair.room, pair.user);
        let before = match fates.get(&key) {
            Some(before) => *before,
            None => true,
        };
        fates.insert(key, before && reached(act, pair.came));
        i += 1;
    }
    fates
}

/// Says which of the messages that were found are deleted after people were
/// removed or banned, by their places in `found`.
///
/// `pairs` holds every person in every room that the act was asked for, with
/// what came of it, and `delete` is whether the user chose, in the question
/// about the act, to delete messages as well.
///
/// - CU-1: a person was reached in a room where the act was done, or where a
///   removal found them gone or banned and a ban found them banned. Where a pair
///   stands in the list twice, each time has to have reached them.
/// - CU-2: a message is deleted exactly where its sender was reached in its own
///   room. What came of the act in another room, or on somebody else, has no
///   say.
/// - CU-3: nothing is deleted without the user's choice, or after another act
///   than a removal or a ban.
/// - CU-9: the messages stay in the order they were found, each once.
/// - CU-10: the function has no precondition and never panics.
///
/// The body should not go through all the pairs for each message: there may be
/// thousands of both.
pub fn follow(act: Act, delete: bool, pairs: &[Acted], found: &[Wrote]) -> (places: Vec<usize>)
    ensures
        places@ == spec_follow(act, delete, pairs@, found@, found@.len() as int),
        // CU-1 to CU-3. What is deleted, by the lists themselves.
        forall|at: usize| #[trigger]
            places@.contains(at) <==> {
                &&& delete
                &&& act is Remove || act is Ban
                &&& at < found@.len()
                &&& exists|i: int|
                    0 <= i < pairs@.len() && (#[trigger] pairs@[i]).room == found@[at as int].room
                        && pairs@[i].user == found@[at as int].user
                &&& forall|i: int|
                    0 <= i < pairs@.len() && (#[trigger] pairs@[i]).room == found@[at as int].room
                        && pairs@[i].user == found@[at as int].user ==> {
                        ||| pairs@[i].came is Done
                        ||| act is Remove && pairs@[i].came == Came::Refused(Refusal::NotThere)
                        ||| act is Remove && pairs@[i].came == Came::Refused(Refusal::IsBanned)
                        ||| act is Ban && pairs@[i].came == Came::Refused(Refusal::AlreadyBanned)
                    }
            },
        // CU-9. In the order they were found, and so each once.
        forall|i: int, j: int| 0 <= i < j < places@.len() ==> places@[i] < places@[j],
{
    let mut places: Vec<usize> = Vec::new();
    if delete {
        let fates = fates_of(act, pairs);
        let mut i: usize = 0;
        while i < found.len()
            invariant
                i <= found.len(),
                delete,
                spec_fates(act, pairs@, pairs@.len() as int, fates),
                places@ == spec_follow(act, delete, pairs@, found@, i as int),
            decreases found.len() - i,
        {
            broadcast use vstd::laws_cmp::group_laws_cmp;

            let message = found[i];
            if let Some(true) = fates.get(&(message.room, message.user)) {
                places.push(i);
            }
            i += 1;
        }
    }
    proof {
        assert(found.len() <= usize::MAX);
        lemma_follow(act, delete, pairs@, found@, found@.len() as int);
        assert forall|at: usize| #[trigger]
            places@.contains(at) <==> {
                &&& delete
                &&& at < found@.len()
                &&& spec_goes(act, pairs@, found@[at as int])
            } by {
            if at < found@.len() {
                lemma_goes(act, pairs@, found@[at as int]);
            }
        }
    }
    places
}

/// CU-8. The events that are older than the span, back from the last, are what
/// they are called, and the one before them is in the span.
proof fn lemma_old_run(since_ms: u64, events: Seq<Change>)
    ensures
        ({
            let old = spec_old_run(since_ms, events);
            &&& old <= events.len()
            &&& forall|i: int|
                events.len() - old <= i < events.len() ==> (#[trigger] events[i]).at_ms < since_ms
            &&& old < events.len() ==> events[events.len() - old - 1].at_ms >= since_ms
        }),
    decreases events.len(),
{
    if events.len() > 0 {
        let less = events.drop_last();
        lemma_old_run(since_ms, less);
        let old = spec_old_run(since_ms, events);
        assert forall|i: int| events.len() - old <= i < events.len() implies (
        #[trigger] events[i]).at_ms < since_ms by {
            assert(i < less.len() ==> less[i].at_ms < since_ms);
        }
    }
}

/// CU-8. Enough was read where 200 events in a row are older than the span.
proof fn lemma_read_enough(since_ms: u64, events: Seq<Change>)
    ensures
        spec_read_enough(since_ms, events) <==> exists|from: int|
            0 <= from <= events.len() - 200 && #[trigger] spec_all_old(since_ms, events, from),
    decreases events.len(),
{
    if events.len() > 0 {
        let less = events.drop_last();
        lemma_read_enough(since_ms, less);
        lemma_old_run(since_ms, events);
        let old = spec_old_run(since_ms, events);
        if spec_read_enough(since_ms, less) {
            let from = choose|from: int|
                0 <= from <= less.len() - 200 && #[trigger] spec_all_old(since_ms, less, from);
            assert forall|i: int| from <= i < from + 200 implies (#[trigger] events[i]).at_ms
                < since_ms by {
                assert(less[i].at_ms < since_ms);
            }
            assert(spec_all_old(since_ms, events, from));
        } else if old >= 200 {
            assert(spec_all_old(since_ms, events, events.len() - 200));
        } else {
            assert forall|from: int|
                0 <= from <= events.len() - 200 implies !#[trigger] spec_all_old(
                since_ms,
                events,
                from,
            ) by {
                if spec_all_old(since_ms, events, from) {
                    if from < events.len() - 200 {
                        assert forall|i: int| from <= i < from + 200 implies (
                        #[trigger] less[i]).at_ms < since_ms by {
                            assert(events[i].at_ms < since_ms);
                        }
                        assert(spec_all_old(since_ms, less, from));
                    } else {
                        assert(events[events.len() - old - 1].at_ms < since_ms);
                    }
                }
            }
        }
    }
}

/// CU-4 to CU-7. What the first `n` events say of a person, by the events
/// themselves.
proof fn lemma_story(since_ms: u64, events: Seq<Seen>, n: int, user: u64)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let story = spec_story(since_ms, events, n, user);
            &&& story.stays is Some <==> exists|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user
            &&& story.stays == Some(true) <==> exists|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user && events[i].in_now && forall|
                    newer: int,
                |
                    0 <= newer < i ==> (#[trigger] events[newer]).user != user
            &&& !story.kept_out <==> forall|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user ==> !events[i].kept_out
            &&& story.entered <==> exists|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user && spec_entry(since_ms, events[i])
            &&& story.unsure <==> exists|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user && spec_unsure(
                    since_ms,
                    events[i],
                )
        }),
    decreases n,
{
    if n > 0 {
        lemma_story(since_ms, events, n - 1, user);
    }
}

/// CU-4, CU-5, CU-7 and CU-9. Who came in by the first `n` events, and in what
/// order.
proof fn lemma_entered(act: Act, since_ms: u64, events: Seq<Seen>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let entered = spec_entered(act, since_ms, events, n);
            &&& forall|user: u64| #[trigger]
                entered.contains(user) <==> spec_story(since_ms, events, n, user).entered
                    && spec_meant(act, spec_story(since_ms, events, events.len() as int, user))
            &&& entered.no_duplicates()
            &&& forall|i: int, j: int|
                0 <= i < j < entered.len() ==> spec_sooner(
                    since_ms,
                    events,
                    Some(false),
                    #[trigger] entered[i],
                    #[trigger] entered[j],
                )
        }),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_entered(act, since_ms, events, n - 1);
        let before = spec_entered(act, since_ms, events, n - 1);
        let entered = spec_entered(act, since_ms, events, n);
        let user = events[n - 1].user;
        if entered != before {
            lemma_story(since_ms, events, n - 1, user);
            assert forall|i: int| 0 <= i < before.len() implies spec_sooner(
                since_ms,
                events,
                Some(false),
                #[trigger] before[i],
                user,
            ) by {
                assert(before.contains(before[i]));
                lemma_story(since_ms, events, n - 1, before[i]);
            }
        }
    }
}

/// CU-5 to CU-7 and CU-9. Who is unclear by the first `n` events, and in what
/// order.
proof fn lemma_unclear(act: Act, since_ms: u64, events: Seq<Seen>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let unclear = spec_unclear(act, since_ms, events, n);
            &&& forall|user: u64| #[trigger]
                unclear.contains(user) <==> {
                    let story = spec_story(since_ms, events, events.len() as int, user);
                    spec_story(since_ms, events, n, user).unsure && !story.entered && spec_meant(
                        act,
                        story,
                    )
                }
            &&& unclear.no_duplicates()
            &&& forall|i: int, j: int|
                0 <= i < j < unclear.len() ==> spec_sooner(
                    since_ms,
                    events,
                    None,
                    #[trigger] unclear[i],
                    #[trigger] unclear[j],
                )
        }),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_unclear(act, since_ms, events, n - 1);
        let before = spec_unclear(act, since_ms, events, n - 1);
        let unclear = spec_unclear(act, since_ms, events, n);
        let user = events[n - 1].user;
        if unclear != before {
            lemma_story(since_ms, events, n - 1, user);
            assert forall|i: int| 0 <= i < before.len() implies spec_sooner(
                since_ms,
                events,
                None,
                #[trigger] before[i],
                user,
            ) by {
                assert(before.contains(before[i]));
                lemma_story(since_ms, events, n - 1, before[i]);
            }
        }
    }
}

/// Whether an event in the span has a person in the room, with this said of
/// before.
spec fn spec_has(since_ms: u64, events: Seq<Seen>, was_in: Option<bool>, user: u64) -> bool {
    exists|i: int|
        0 <= i < events.len() && (#[trigger] events[i]).user == user && events[i].in_now
            && events[i].was_in == was_in && since_ms <= events[i].at_ms
}

/// CU-4 to CU-7. What all events say of a person, as the literal clauses of
/// [`newcomers_by`] have it.
proof fn lemma_has(act: Act, since_ms: u64, events: Seq<Seen>, user: u64)
    ensures
        ({
            let story = spec_story(since_ms, events, events.len() as int, user);
            &&& story.entered <==> spec_has(since_ms, events, Some(false), user)
            &&& story.unsure <==> spec_has(since_ms, events, None, user)
            &&& story.entered || story.unsure ==> (spec_meant(act, story) <==> spec_for(
                act,
                events,
                user,
            ))
        }),
{
    lemma_story(since_ms, events, events.len() as int, user);
}

/// What the events read so far say of one person, as [`Story`] has it.
#[derive(Clone, Copy)]
struct Told {
    /// Whether they are in the room, by their newest event.
    stays: bool,
    /// Whether an event says that they are kept out of both lists.
    kept_out: bool,
    /// Whether an event is their coming in, in the span.
    entered: bool,
    /// Whether an event may be, and the homeserver does not say.
    unsure: bool,
}

impl Told {
    /// What it says.
    spec fn story(self) -> Story {
        Story {
            stays: Some(self.stays),
            kept_out: self.kept_out,
            entered: self.entered,
            unsure: self.unsure,
        }
    }
}

/// Whether `told` holds what the first `n` events say, of everybody they are
/// about.
spec fn spec_told(since_ms: u64, events: Seq<Seen>, n: int, told: BTreeMap<u64, Told>) -> bool {
    &&& vstd::std_specs::btree::btree_map_wf(&told)
    &&& forall|user: u64|
        #![trigger told@.contains_key(user)]
        #![trigger spec_story(since_ms, events, n, user)]
        spec_story(since_ms, events, n, user) == if told@.contains_key(user) {
            told@[user].story()
        } else {
            Story { stays: None, kept_out: false, entered: false, unsure: false }
        }
}

/// CU-4. Whether an event is somebody's coming in.
fn is_entry(since_ms: u64, change: Seen) -> (r: bool)
    ensures
        r == spec_entry(since_ms, change),
{
    change.in_now && matches!(change.was_in, Some(false)) && change.at_ms >= since_ms
}

/// CU-6. Whether an event may be somebody's coming in, and the homeserver does
/// not say.
fn is_unsure(since_ms: u64, change: Seen) -> (r: bool)
    ensures
        r == spec_unsure(since_ms, change),
{
    change.in_now && change.was_in.is_none() && change.at_ms >= since_ms
}

/// CU-5 and CU-7. Whether an act is for a person.
fn is_meant(act: Act, told: Told) -> (r: bool)
    ensures
        r == spec_meant(act, told.story()),
{
    !told.kept_out && match act {
        Act::Remove => told.stays,
        Act::Ban => true,
        _ => false,
    }
}

/// CU-4 to CU-7. What a room's member events say of everybody, in one pass.
fn told_by(since_ms: u64, events: &[Seen]) -> (told: BTreeMap<u64, Told>)
    ensures
        spec_told(since_ms, events@, events@.len() as int, told),
{
    let mut told: BTreeMap<u64, Told> = BTreeMap::new();
    let mut i: usize = 0;
    while i < events.len()
        invariant
            i <= events.len(),
            spec_told(since_ms, events@, i as int, told),
        decreases events.len() - i,
    {
        broadcast use vstd::laws_cmp::group_laws_cmp;

        let change = events[i];
        let before = match told.get(&change.user) {
            Some(before) => *before,
            None => Told { stays: change.in_now, kept_out: false, entered: false, unsure: false },
        };
        told.insert(
            change.user,
            Told {
                stays: before.stays,
                kept_out: before.kept_out || change.kept_out,
                entered: before.entered || is_entry(since_ms, change),
                unsure: before.unsure || is_unsure(since_ms, change),
            },
        );
        i += 1;
    }
    told
}

/// Who came into a room in the span.
pub struct Newcomers {
    /// Whom the act takes, each once, who came last first.
    pub entered: Vec<u64>,
    /// Of whom the homeserver does not say whether they came in, so that the act
    /// does not take them, each once. The question says how many they are.
    pub unclear: Vec<u64>,
}

/// Whom an act takes of those who came in, and who is unclear, by what the events
/// of a reading are taken for.
///
/// - CU-4 to CU-7, CU-9 and CU-12: as [`Arrivals::newcomers`] has them.
fn newcomers_by(act: Act, since_ms: u64, events: &[Seen]) -> (newcomers: Newcomers)
    ensures
        newcomers.entered@ == spec_entered(act, since_ms, events@, events@.len() as int),
        newcomers.unclear@ == spec_unclear(act, since_ms, events@, events@.len() as int),
        forall|user: u64| #[trigger]
            newcomers.entered@.contains(user) <==> spec_for(act, events@, user) && spec_has(
                since_ms,
                events@,
                Some(false),
                user,
            ),
        forall|user: u64| #[trigger]
            newcomers.unclear@.contains(user) <==> spec_for(act, events@, user) && spec_has(
                since_ms,
                events@,
                None,
                user,
            ) && !spec_has(since_ms, events@, Some(false), user),
        newcomers.entered@.no_duplicates(),
        newcomers.unclear@.no_duplicates(),
        forall|i: int, j: int|
            0 <= i < j < newcomers.entered@.len() ==> spec_sooner(
                since_ms,
                events@,
                Some(false),
                #[trigger] newcomers.entered@[i],
                #[trigger] newcomers.entered@[j],
            ),
        forall|i: int, j: int|
            0 <= i < j < newcomers.unclear@.len() ==> spec_sooner(
                since_ms,
                events@,
                None,
                #[trigger] newcomers.unclear@[i],
                #[trigger] newcomers.unclear@[j],
            ),
{
    let told = told_by(since_ms, events);
    let mut entered: Vec<u64> = Vec::new();
    let mut unclear: Vec<u64> = Vec::new();
    // Who came in, and who may have, by the events before the next.
    let mut came: BTreeSet<u64> = BTreeSet::new();
    let mut open: BTreeSet<u64> = BTreeSet::new();
    let ghost all = events@.len() as int;
    let mut i: usize = 0;
    while i < events.len()
        invariant
            i <= events.len(),
            all == events@.len(),
            spec_told(since_ms, events@, all, told),
            vstd::std_specs::btree::btree_set_wf(&came),
            vstd::std_specs::btree::btree_set_wf(&open),
            forall|user: u64| #[trigger]
                came@.contains(user) <==> spec_story(since_ms, events@, i as int, user).entered,
            forall|user: u64| #[trigger]
                open@.contains(user) <==> spec_story(since_ms, events@, i as int, user).unsure,
            entered@ == spec_entered(act, since_ms, events@, i as int),
            unclear@ == spec_unclear(act, since_ms, events@, i as int),
        decreases events.len() - i,
    {
        broadcast use vstd::laws_cmp::group_laws_cmp;

        let change = events[i];
        proof {
            lemma_story(since_ms, events@, all, change.user);
        }
        if let Some(story) = told.get(&change.user) {
            let meant = is_meant(act, *story);
            if is_entry(since_ms, change) && came.insert(change.user) && meant {
                entered.push(change.user);
            }
            if is_unsure(since_ms, change) && open.insert(change.user) && meant && !story.entered {
                unclear.push(change.user);
            }
        }
        i += 1;
    }
    proof {
        lemma_entered(act, since_ms, events@, all);
        lemma_unclear(act, since_ms, events@, all);
        assert forall|user: u64| #[trigger]
            entered@.contains(user) <==> spec_for(act, events@, user) && spec_has(
                since_ms,
                events@,
                Some(false),
                user,
            ) by {
            lemma_has(act, since_ms, events@, user);
        }
        assert forall|user: u64| #[trigger]
            unclear@.contains(user) <==> spec_for(act, events@, user) && spec_has(
                since_ms,
                events@,
                None,
                user,
            ) && !spec_has(since_ms, events@, Some(false), user) by {
            lemma_has(act, since_ms, events@, user);
        }
    }
    Newcomers { entered, unclear }
}

/// The reading of one room's member events, from the newest back. Its fields are
/// private, so that it only moves on by [`Arrivals::read`].
pub struct Arrivals {
    /// How far back it goes.
    range: Range,
    /// The power level of whoever has none of their own in the room.
    everybody: i64,
    /// Whether the homeserver promises to say what an event replaced.
    names_replaced: bool,
    /// The events that were read, the newest first.
    events: Vec<Change>,
    /// How many of them in a row, back from the last, are older than the span.
    old: u32,
}

/// A reading, as the specification sees it.
pub ghost struct ArrivalsModel {
    /// How far back it goes. How many messages a range is limited to has no say
    /// here.
    pub range: RangeModel,
    /// The power level of whoever has none of their own in the room.
    pub everybody: i64,
    /// Whether the homeserver promises to say what an event replaced.
    pub names_replaced: bool,
    /// The events that were read, the newest first.
    pub events: Seq<Change>,
}

impl View for Arrivals {
    type V = ArrivalsModel;

    closed spec fn view(&self) -> ArrivalsModel {
        ArrivalsModel {
            range: self.range@,
            everybody: self.everybody,
            names_replaced: self.names_replaced,
            events: self.events@,
        }
    }
}

/// CU-11. Whether the person was in the room before an event.
fn was_before(tells: bool, change: Change) -> (was_in: Option<bool>)
    ensures
        was_in == spec_before(tells, change),
{
    match change.before {
        Before::In => Some(true),
        Before::NotIn => Some(false),
        Before::Unreadable => None,
        Before::Absent => if tells && !change.replaces {
            Some(false)
        } else {
            None
        },
    }
}

/// CU-7. Whether the person is never taken for a newcomer.
fn is_spared(everybody: i64, change: Change) -> (spared: bool)
    ensures
        spared == spec_spared(everybody, change),
{
    change.own || match change.power {
        Power::Creator => true,
        Power::Level(level) => level > everybody,
    }
}

/// CU-11. Whether the homeserver says what an event replaced, by the first `n`
/// events themselves.
proof fn lemma_tells(reading: ArrivalsModel, n: int)
    requires
        0 <= n <= reading.events.len(),
    ensures
        spec_tells(reading, n) <==> reading.names_replaced || exists|i: int|
            0 <= i < n && (#[trigger] reading.events[i]).replaces,
    decreases n,
{
    if n > 0 {
        lemma_tells(reading, n - 1);
    }
}

/// CU-7, CU-11 and CU-12. What each of the first `n` events is taken for.
proof fn lemma_seen(reading: ArrivalsModel, n: int)
    requires
        0 <= n <= reading.events.len(),
    ensures
        ({
            let seen = spec_seen(reading, n);
            let tells = spec_tells(reading, reading.events.len() as int);
            &&& seen.len() == n
            &&& forall|i: int|
                0 <= i < n ==> {
                    let change = reading.events[i];
                    #[trigger] seen[i] == Seen {
                        user: change.user,
                        at_ms: change.at_ms,
                        in_now: change.in_now,
                        was_in: spec_before(tells, change),
                        kept_out: spec_spared(reading.everybody, change) || !change.named,
                    }
                }
        }),
    decreases n,
{
    if n > 0 {
        lemma_seen(reading, n - 1);
    }
}

/// Whether an event in the span has somebody in the room, with this said of
/// before.
spec fn spec_says(since_ms: u64, change: Seen, was_in: Option<bool>) -> bool {
    change.in_now && change.was_in == was_in && since_ms <= change.at_ms
}

/// CU-4, CU-6 and CU-11. An event is somebody's coming in, or may be, by the
/// events themselves where it is by what they are taken for.
proof fn lemma_judged(reading: ArrivalsModel, since_ms: u64, i: int)
    requires
        reading.range.since == Some(since_ms),
        0 <= i < reading.events.len(),
    ensures
        ({
            let seen = spec_seen(reading, reading.events.len() as int);
            &&& seen.len() == reading.events.len()
            &&& seen[i].user == reading.events[i].user
            &&& spec_came(reading, i) <==> spec_says(since_ms, seen[i], Some(false))
            &&& spec_may_have_come(reading, i) <==> spec_says(since_ms, seen[i], None)
        }),
{
    let n = reading.events.len() as int;
    lemma_seen(reading, n);
    lemma_tells(reading, n);
}

/// CU-5, CU-7 and CU-12. An act is for a person by the events themselves where it
/// is by what they are taken for.
proof fn lemma_is_for(act: Act, reading: ArrivalsModel, user: u64)
    ensures
        spec_is_for(act, reading, user) <==> spec_for(
            act,
            spec_seen(reading, reading.events.len() as int),
            user,
        ),
{
    let events = reading.events;
    let seen = spec_seen(reading, events.len() as int);
    lemma_seen(reading, events.len() as int);
    assert forall|i: int| 0 <= i < events.len() implies (#[trigger] events[i]).user == seen[i].user
        && events[i].in_now == seen[i].in_now && (seen[i].kept_out <==> !{
        &&& events[i].named
        &&& !events[i].own
        &&& events[i].power matches Power::Level(level) && level <= reading.everybody
    }) by {}
    if exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).user == user && seen[i].in_now && forall|
            newer: int,
        |
            0 <= newer < i ==> (#[trigger] seen[newer]).user != user {
        let i = choose|i: int|
            0 <= i < seen.len() && (#[trigger] seen[i]).user == user && seen[i].in_now && forall|
                newer: int,
            |
                0 <= newer < i ==> (#[trigger] seen[newer]).user != user;
        assert(spec_newest_of(events, i, user));
    }
}

/// CU-4 to CU-7, CU-11 and CU-12. Who is taken and who is unclear, by the events
/// themselves.
proof fn lemma_listed(act: Act, reading: ArrivalsModel, user: u64)
    ensures
        ({
            let came = exists|i: int| #[trigger]
                spec_came(reading, i) && reading.events[i].user == user;
            let open = exists|i: int| #[trigger]
                spec_may_have_come(reading, i) && reading.events[i].user == user;
            &&& spec_taken(act, reading).contains(user) <==> spec_is_for(act, reading, user) && came
            &&& spec_left_open(act, reading).contains(user) <==> spec_is_for(act, reading, user)
                && open && !came
        }),
{
    if let Some(since_ms) = reading.range.since {
        let n = reading.events.len() as int;
        let seen = spec_seen(reading, n);
        lemma_seen(reading, n);
        lemma_entered(act, since_ms, seen, n);
        lemma_unclear(act, since_ms, seen, n);
        lemma_has(act, since_ms, seen, user);
        lemma_is_for(act, reading, user);
        assert forall|i: int| 0 <= i < n implies {
            &&& (#[trigger] seen[i]).user == reading.events[i].user
            &&& spec_came(reading, i) <==> spec_says(since_ms, seen[i], Some(false))
            &&& spec_may_have_come(reading, i) <==> spec_says(since_ms, seen[i], None)
        } by {
            lemma_judged(reading, since_ms, i);
        }
        assert forall|i: int| #[trigger] spec_came(reading, i) implies spec_says(
            since_ms,
            seen[i],
            Some(false),
        ) by {}
        assert forall|i: int| #[trigger] spec_may_have_come(reading, i) implies spec_says(
            since_ms,
            seen[i],
            None,
        ) by {}
    }
}

/// CU-9. Who stands before another among those who came in came later, by the
/// events themselves.
proof fn lemma_came_later(reading: ArrivalsModel, since_ms: u64, one: u64, other: u64)
    requires
        reading.range.since == Some(since_ms),
        spec_sooner(
            since_ms,
            spec_seen(reading, reading.events.len() as int),
            Some(false),
            one,
            other,
        ),
    ensures
        spec_came_later(reading, one, other),
{
    let seen = spec_seen(reading, reading.events.len() as int);
    assert forall|at: int| #[trigger]
        spec_came(reading, at) && reading.events[at].user == other implies exists|newer: int|
        newer < at && #[trigger] spec_came(reading, newer) && reading.events[newer].user == one by {
        lemma_judged(reading, since_ms, at);
        let newer = choose|sooner: int|
            0 <= sooner < at && (#[trigger] seen[sooner]).user == one && seen[sooner].in_now
                && seen[sooner].was_in == Some(false) && since_ms <= seen[sooner].at_ms;
        lemma_judged(reading, since_ms, newer);
    }
}

/// CU-9. The same among those who are unclear.
proof fn lemma_open_later(reading: ArrivalsModel, since_ms: u64, one: u64, other: u64)
    requires
        reading.range.since == Some(since_ms),
        spec_sooner(since_ms, spec_seen(reading, reading.events.len() as int), None, one, other),
    ensures
        spec_open_later(reading, one, other),
{
    let seen = spec_seen(reading, reading.events.len() as int);
    assert forall|at: int| #[trigger]
        spec_may_have_come(reading, at) && reading.events[at].user == other implies exists|
        newer: int,
    |
        newer < at && #[trigger] spec_may_have_come(reading, newer) && reading.events[newer].user
            == one by {
        lemma_judged(reading, since_ms, at);
        let newer = choose|sooner: int|
            0 <= sooner < at && (#[trigger] seen[sooner]).user == one && seen[sooner].in_now
                && seen[sooner].was_in == None::<bool> && since_ms <= seen[sooner].at_ms;
        lemma_judged(reading, since_ms, newer);
    }
}

impl Arrivals {
    /// CU-8. The count is that of the events, and nothing was read behind the
    /// end.
    #[verifier::type_invariant]
    spec fn counts_what_it_read(self) -> bool {
        match self.range@.since {
            Some(since_ms) => {
                &&& self.old == spec_old_run(since_ms, self.events@)
                &&& self.old <= OLD_IN_A_ROW
                &&& self.events@.len() > 0 ==> !spec_read_enough(since_ms, self.events@.drop_last())
            },
            None => self.events@.len() == 0 && self.old == 0,
        }
    }

    /// A reading that has met no event yet.
    ///
    /// `range` is what [`range`](crate::sweep::range) makes of the text behind
    /// `--joined`, `everybody` the room's `users_default`, and `names_replaced`
    /// whether the homeserver advertises version 1.19 of the specification or a
    /// later one, which promises `replaces_state` with every event that replaced
    /// another.
    ///
    /// - CU-7, CU-8 and CU-11: it keeps the three as they are.
    /// - CU-10: the function has no precondition and never panics.
    pub fn begin(range: Range, everybody: i64, names_replaced: bool) -> (arrivals: Arrivals)
        ensures
            arrivals@ == (ArrivalsModel {
                range: range@,
                everybody,
                names_replaced,
                events: Seq::empty(),
            }),
    {
        Arrivals { range, everybody, names_replaced, events: Vec::new(), old: 0 }
    }

    /// Takes the next member event. They come from the newest to the oldest, each
    /// once.
    ///
    /// - CU-8: behind the end nothing is taken any more, so that the answer does
    ///   not depend on how many events the homeserver puts on a page. Without a
    ///   span nothing is taken at all.
    /// - CU-10: the function has no precondition and never panics, however many
    ///   events there are.
    pub fn read(&mut self, change: Change)
        ensures
            final(self)@ == if spec_done(old(self)@) {
                old(self)@
            } else {
                ArrivalsModel { events: old(self)@.events.push(change), ..old(self)@ }
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        match self.range.since() {
            Some(since_ms) if self.old < OLD_IN_A_ROW => {
                let old = if change.at_ms < since_ms {
                    self.old + 1
                } else {
                    0
                };
                let range = self.range;
                let everybody = self.everybody;
                let names_replaced = self.names_replaced;
                let mut read = Arrivals::begin(range, everybody, names_replaced);
                core::mem::swap(self, &mut read);
                let mut events = read.events;
                let ghost before = events@;
                events.push(change);
                assert(events@.drop_last() =~= before);
                *self = Arrivals { range, everybody, names_replaced, events, old };
            },
            _ => {},
        }
    }

    /// Whether enough was read.
    ///
    /// - CU-8: it was after 200 events in a row that are older than the span,
    ///   whomever they are about and whatever they say, also over several pages.
    ///   One in the span starts the count anew. Without a span it was before the
    ///   first. The end of the room's history is the shell's to see.
    /// - CU-10: the function has no precondition and never panics.
    pub fn over(&self) -> (over: bool)
        ensures
            over == spec_done(self@),
            // CU-8. By the events themselves.
            over <==> match self@.range.since {
                Some(since_ms) => exists|from: int|
                    0 <= from <= self@.events.len() - 200 && #[trigger] spec_all_old(
                        since_ms,
                        self@.events,
                        from,
                    ),
                None => true,
            },
    {
        proof {
            use_type_invariant(self);
            if let Some(since_ms) = self.range@.since {
                lemma_read_enough(since_ms, self.events@);
            }
        }
        self.range.since().is_none() || self.old >= OLD_IN_A_ROW
    }

    /// CU-11. Whether the homeserver is known to say what an event replaced.
    fn tells(&self) -> (tells: bool)
        ensures
            tells == spec_tells(self@, self@.events.len() as int),
    {
        let mut tells = self.names_replaced;
        let mut i: usize = 0;
        while i < self.events.len()
            invariant
                i <= self.events.len(),
                tells == spec_tells(self@, i as int),
            decreases self.events.len() - i,
        {
            tells = tells || self.events[i].replaces;
            i += 1;
        }
        tells
    }

    /// CU-7, CU-11 and CU-12. What the events are taken for.
    fn seen(&self) -> (seen: Vec<Seen>)
        ensures
            seen@ == spec_seen(self@, self@.events.len() as int),
    {
        let tells = self.tells();
        let mut seen: Vec<Seen> = Vec::new();
        let mut i: usize = 0;
        while i < self.events.len()
            invariant
                i <= self.events.len(),
                tells == spec_tells(self@, self@.events.len() as int),
                seen@ == spec_seen(self@, i as int),
            decreases self.events.len() - i,
        {
            let change = self.events[i];
            seen.push(
                Seen {
                    user: change.user,
                    at_ms: change.at_ms,
                    in_now: change.in_now,
                    was_in: was_before(tells, change),
                    kept_out: is_spared(self.everybody, change) || !change.named,
                },
            );
            i += 1;
        }
        seen
    }

    /// Says whom an act takes of those who came in, by what was read. The shell
    /// asks it once the reading is over, for the act that the command names.
    ///
    /// - CU-4: somebody came in where an event from the first millisecond of the
    ///   span on says that they are in the room, and they were not before.
    ///   Nothing else is coming in: not a change of name, and not an event whose
    ///   before is not known.
    /// - CU-5: a removal takes only who is in the room by their newest event, and
    ///   a ban also who left again. Any other act takes nobody.
    /// - CU-6: `unclear` holds whom the act would take if an event in the span
    ///   were their coming in, of which it is not known what was before, where no
    ///   other event says that they came in.
    /// - CU-7: the account itself, a creator and whoever has a higher level than
    ///   everybody are in neither list.
    /// - CU-9: each person is in one list at most, and once. They stand in the
    ///   order of the newest event that puts them there.
    /// - CU-11: what was before is what `prev_content` says. Where there is none
    ///   and the event names none that it replaced, they were not in the room,
    ///   but only where the homeserver is known to name one: it promises to, or
    ///   an event of this reading has one. Anything else is not known.
    /// - CU-12: whom the command is not about is in neither list.
    /// - CU-10: the function has no precondition and never panics.
    ///
    /// The body should take time in the number of the events, and not in its
    /// square: a busy room may have tens of thousands.
    pub fn newcomers(&self, act: Act) -> (newcomers: Newcomers)
        ensures
            newcomers.entered@ == spec_taken(act, self@),
            newcomers.unclear@ == spec_left_open(act, self@),
            // CU-4, CU-5, CU-7, CU-11 and CU-12. Who is taken, by the events
            // themselves.
            forall|user: u64| #[trigger]
                newcomers.entered@.contains(user) <==> {
                    &&& spec_is_for(act, self@, user)
                    &&& exists|i: int| #[trigger]
                        spec_came(self@, i) && self@.events[i].user == user
                },
            // CU-5 to CU-7, CU-11 and CU-12. Who is unclear, by the events
            // themselves.
            forall|user: u64| #[trigger]
                newcomers.unclear@.contains(user) <==> {
                    &&& spec_is_for(act, self@, user)
                    &&& exists|i: int| #[trigger]
                        spec_may_have_come(self@, i) && self@.events[i].user == user
                    &&& !exists|i: int| #[trigger]
                        spec_came(self@, i) && self@.events[i].user == user
                },
            // CU-9. Each once.
            newcomers.entered@.no_duplicates(),
            newcomers.unclear@.no_duplicates(),
            // CU-9. In which order: by the newest event that puts each there.
            forall|i: int, j: int|
                0 <= i < j < newcomers.entered@.len() ==> spec_came_later(
                    self@,
                    #[trigger] newcomers.entered@[i],
                    #[trigger] newcomers.entered@[j],
                ),
            forall|i: int, j: int|
                0 <= i < j < newcomers.unclear@.len() ==> spec_open_later(
                    self@,
                    #[trigger] newcomers.unclear@[i],
                    #[trigger] newcomers.unclear@[j],
                ),
    {
        let newcomers = match self.range.since() {
            Some(since_ms) => {
                let seen = self.seen();
                let newcomers = newcomers_by(act, since_ms, seen.as_slice());
                proof {
                    lemma_seen(self@, self@.events.len() as int);
                    assert forall|one: u64, other: u64| #[trigger]
                        spec_sooner(
                            since_ms,
                            seen@,
                            Some(false),
                            one,
                            other,
                        ) implies spec_came_later(self@, one, other) by {
                        lemma_came_later(self@, since_ms, one, other);
                    }
                    assert forall|one: u64, other: u64| #[trigger]
                        spec_sooner(since_ms, seen@, None, one, other) implies spec_open_later(
                        self@,
                        one,
                        other,
                    ) by {
                        lemma_open_later(self@, since_ms, one, other);
                    }
                }
                newcomers
            },
            None => Newcomers { entered: Vec::new(), unclear: Vec::new() },
        };
        proof {
            assert forall|user: u64| #[trigger]
                newcomers.entered@.contains(user) <==> {
                    &&& spec_is_for(act, self@, user)
                    &&& exists|i: int| #[trigger]
                        spec_came(self@, i) && self@.events[i].user == user
                } by {
                lemma_listed(act, self@, user);
            }
            assert forall|user: u64| #[trigger]
                newcomers.unclear@.contains(user) <==> {
                    &&& spec_is_for(act, self@, user)
                    &&& exists|i: int| #[trigger]
                        spec_may_have_come(self@, i) && self@.events[i].user == user
                    &&& !exists|i: int| #[trigger]
                        spec_came(self@, i) && self@.events[i].user == user
                } by {
                lemma_listed(act, self@, user);
            }
        }
        newcomers
    }
}

/// Says whether the question about an act on people has the choice to delete
/// their messages as well.
///
/// `answers` is whether the act turns down who asked to join, and `may_delete`
/// whether the account may delete what others wrote, for each room that the
/// question is about.
///
/// - CU-13: it has the choice for a removal and a ban that turn down no request,
///   where the account may delete others' messages in one of the rooms at least.
/// - CU-10: the function has no precondition and never panics.
pub fn offers_to_delete(act: Act, answers: bool, may_delete: &[bool]) -> (offers: bool)
    ensures
        offers == spec_offers(act, answers, may_delete@),
        // CU-13. By the rooms themselves.
        offers <==> {
            &&& act is Remove || act is Ban
            &&& !answers
            &&& exists|i: int| 0 <= i < may_delete@.len() && #[trigger] may_delete@[i]
        },
{
    matches!(act, Act::Remove | Act::Ban) && !answers && allowed_somewhere(may_delete)
}

/// CU-13. Whether one of the rooms at least allows it.
fn allowed_somewhere(may_delete: &[bool]) -> (allowed: bool)
    ensures
        allowed == may_delete@.contains(true),
{
    let mut i: usize = 0;
    while i < may_delete.len()
        invariant
            i <= may_delete.len(),
            forall|j: int| 0 <= j < i ==> !#[trigger] may_delete@[j],
        decreases may_delete.len() - i,
    {
        if may_delete[i] {
            return true;
        }
        i += 1;
    }
    false
}

/// CU-11, by the events alone: whether the homeserver is known to say what an
/// event replaced. It promises to, or some event that was read has it, whomever
/// that is about and however old it is.
pub open spec fn spec_says_replaced(reading: ArrivalsModel) -> bool {
    reading.names_replaced || exists|i: int|
        0 <= i < reading.events.len() && (#[trigger] reading.events[i]).replaces
}

/// CU-4 and CU-11, by the events alone: whether the event at a place is
/// somebody's coming in, in the span.
pub open spec fn spec_came(reading: ArrivalsModel, i: int) -> bool {
    let change = reading.events[i];
    &&& 0 <= i < reading.events.len()
    &&& change.in_now
    &&& reading.range.since matches Some(since_ms) && since_ms <= change.at_ms
    &&& change.before is NotIn || change.before is Absent && !change.replaces && spec_says_replaced(
        reading,
    )
}

/// CU-6 and CU-11, by the events alone: whether the event at a place may be
/// somebody's coming in, in the span, and nobody knows.
pub open spec fn spec_may_have_come(reading: ArrivalsModel, i: int) -> bool {
    let change = reading.events[i];
    &&& 0 <= i < reading.events.len()
    &&& change.in_now
    &&& reading.range.since matches Some(since_ms) && since_ms <= change.at_ms
    &&& change.before is Unreadable || change.before is Absent && (change.replaces
        || !spec_says_replaced(reading))
}

/// CU-9, by the events alone: whether one person came in later than another.
/// Before every coming in of the other, the newest event being the first, stands
/// one of the one.
pub open spec fn spec_came_later(reading: ArrivalsModel, one: u64, other: u64) -> bool {
    forall|at: int| #[trigger]
        spec_came(reading, at) && reading.events[at].user == other ==> exists|newer: int|
            newer < at && #[trigger] spec_came(reading, newer) && reading.events[newer].user == one
}

/// CU-9, by the events alone: the same of two of whom nobody knows whether they
/// came in.
pub open spec fn spec_open_later(reading: ArrivalsModel, one: u64, other: u64) -> bool {
    forall|at: int| #[trigger]
        spec_may_have_come(reading, at) && reading.events[at].user == other ==> exists|newer: int|
            newer < at && #[trigger] spec_may_have_come(reading, newer)
                && reading.events[newer].user == one
}

/// CU-5, by the events alone: whether the event at a place is the newest about a
/// person.
pub open spec fn spec_newest_of(events: Seq<Change>, i: int, user: u64) -> bool {
    &&& 0 <= i < events.len()
    &&& events[i].user == user
    &&& forall|newer: int| 0 <= newer < i ==> (#[trigger] events[newer]).user != user
}

/// CU-5, CU-7 and CU-12, by the events alone: whether an act is for a person.
/// Every event of theirs says that the command is about them, that they are not
/// the account and that their level is at most everybody's; and the act is a ban,
/// or a removal and the newest of their events has them in the room.
pub open spec fn spec_is_for(act: Act, reading: ArrivalsModel, user: u64) -> bool {
    let events = reading.events;
    &&& forall|i: int|
        0 <= i < events.len() && (#[trigger] events[i]).user == user ==> {
            &&& events[i].named
            &&& !events[i].own
            &&& events[i].power matches Power::Level(level) && level <= reading.everybody
        }
    &&& act is Ban || act is Remove && exists|i: int| #[trigger]
        spec_newest_of(events, i, user) && events[i].in_now
}

/// CU-8. Whether the 200 events from a place on are all older than the span.
pub open spec fn spec_all_old(since_ms: u64, events: Seq<Change>, from: int) -> bool {
    forall|i: int| from <= i < from + 200 ==> (#[trigger] events[i]).at_ms < since_ms
}

/// CU-9, by what the events are taken for: whether one person stands before
/// another. Before every event in the span that has the other in the room, with
/// this said of before, stands such an event of the one.
spec fn spec_sooner(
    since_ms: u64,
    events: Seq<Seen>,
    was_in: Option<bool>,
    one: u64,
    other: u64,
) -> bool {
    forall|later: int|
        0 <= later < events.len() && (#[trigger] events[later]).user == other
            && events[later].in_now && events[later].was_in == was_in && since_ms
            <= events[later].at_ms ==> exists|sooner: int|
            0 <= sooner < later && (#[trigger] events[sooner]).user == one && events[sooner].in_now
                && events[sooner].was_in == was_in && since_ms <= events[sooner].at_ms
}

/// CU-5, CU-7 and CU-12, by what the events are taken for: whether an act is for a
/// person. No event says that they are kept out, and the act is a ban, or a removal and the newest
/// of their events has them in the room.
spec fn spec_for(act: Act, events: Seq<Seen>, user: u64) -> bool {
    &&& forall|i: int|
        0 <= i < events.len() && (#[trigger] events[i]).user == user ==> !events[i].kept_out
    &&& act is Ban || act is Remove && exists|i: int|
        0 <= i < events.len() && (#[trigger] events[i]).user == user && events[i].in_now && forall|
            newer: int,
        |
            0 <= newer < i ==> (#[trigger] events[newer]).user != user
}

/// CU-1. What counts as reached although nothing was sent is exactly what
/// [`moderation`](crate::moderation) says of somebody else who is out of the room
/// already: of a removal, who was never there, left or is banned, and of a ban,
/// who is banned. Every other reason it gives, for these two acts, leaves the
/// messages.
pub proof fn lemma_cu1_who_was_out_already(own: Own, needs: Needs, person: Person)
    ensures
        ({
            let reached = |act: Act|
                spec_act_refusal(act, own, needs, person) matches Some(why) && spec_reached(
                    act,
                    Came::Refused(why),
                );
            let other = own.joined && !person.own && person.power is Level;
            &&& reached(Act::Remove) <==> other && (person.membership is None || person.membership
                == Some(Membership::Left) || person.membership == Some(Membership::Banned))
            &&& reached(Act::Ban) <==> other && person.membership == Some(Membership::Banned)
        }),
{
    lemma_mo3_who_is_out_already(own, needs, person);
}

/// CU-1 and CU-2. One more pair changes nothing for a person in a room that it is
/// not about; about them, one that did not reach them keeps their messages
/// whatever the others say, and one that did never brings back what another
/// kept.
pub proof fn lemma_cu2_each_pair_speaks_for_itself(
    act: Act,
    pairs: Seq<Acted>,
    more: Acted,
    room: u64,
    user: u64,
)
    ensures
        ({
            let before = spec_fate(act, pairs, pairs.len() as int, room, user);
            let after = spec_fate(act, pairs.push(more), (pairs.len() + 1) as int, room, user);
            &&& more.room != room || more.user != user ==> after == before
            &&& more.room == room && more.user == user && more.came is Not ==> after == Some(false)
            &&& before == Some(false) ==> after == Some(false)
            &&& more.room == room && more.user == user && more.came is Done && (act is Ban
                || act is Remove) && before != Some(false) ==> after == Some(true)
        }),
{
    lemma_fate_of_the_first(act, pairs, more, pairs.len() as int, room, user);
}

/// CU-1. One more pair says nothing about the pairs before it.
proof fn lemma_fate_of_the_first(
    act: Act,
    pairs: Seq<Acted>,
    more: Acted,
    n: int,
    room: u64,
    user: u64,
)
    requires
        0 <= n <= pairs.len(),
    ensures
        spec_fate(act, pairs.push(more), n, room, user) == spec_fate(act, pairs, n, room, user),
    decreases n,
{
    if n > 0 {
        lemma_fate_of_the_first(act, pairs, more, n - 1, room, user);
    }
}

/// A pair, for the values below.
pub open spec fn spec_pair(room: u64, user: u64, came: Came) -> Acted {
    Acted { room, user, came }
}

/// CU-1 to CU-3, in values: D1261's rule. Person 7 was banned in room 1, and in
/// room 2 the ban failed; 8 was banned in room 1 before, and nobody asked for
/// them in room 2; 9 outranks the account; 10 was banned in the one of two
/// requests, and nobody knows what came of the other. Of their messages in both
/// rooms those of 7 and 8 in room 1 go.
pub proof fn lemma_cu2_messages_in_values()
    ensures
        ({
            let pairs = seq![
                spec_pair(1, 7, Came::Done),
                spec_pair(2, 7, Came::Not),
                spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
                spec_pair(1, 9, Came::Refused(Refusal::Rank)),
                spec_pair(1, 10, Came::Done),
                spec_pair(1, 10, Came::Not),
            ];
            let found = seq![
                Wrote { room: 2, user: 7 },
                Wrote { room: 1, user: 8 },
                Wrote { room: 1, user: 9 },
                Wrote { room: 1, user: 7 },
                Wrote { room: 2, user: 8 },
                Wrote { room: 1, user: 10 },
                Wrote { room: 1, user: 11 },
                Wrote { room: 1, user: 8 },
            ];
            &&& spec_follow(Act::Ban, true, pairs, found, 8) =~= seq![
                1usize,
                3,
                7,
            ]
            // A removal has no such reason as that somebody is banned already.
            &&& spec_follow(Act::Remove, true, pairs, found, 8) =~= seq![3usize]
            &&& spec_follow(Act::Ban, false, pairs, found, 8) =~= Seq::<usize>::empty()
            &&& spec_follow(Act::Unban, true, pairs, found, 8) =~= Seq::<usize>::empty()
            &&& spec_follow(Act::Invite, true, pairs, found, 8) =~= Seq::<usize>::empty()
            &&& spec_follow(Act::SetLevel(0), true, pairs, found, 8) =~= Seq::<usize>::empty()
        }),
{
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::Ban, true, pairs, found, 8) =~= seq![1usize, 3, 7]
    }) by (compute);
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::Remove, true, pairs, found, 8) =~= seq![3usize]
    }) by (compute);
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::Ban, false, pairs, found, 8) =~= Seq::<usize>::empty()
    }) by (compute);
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::Unban, true, pairs, found, 8) =~= Seq::<usize>::empty()
    }) by (compute);
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::Invite, true, pairs, found, 8) =~= Seq::<usize>::empty()
    }) by (compute);
    assert({
        let pairs = seq![
            spec_pair(1, 7, Came::Done),
            spec_pair(2, 7, Came::Not),
            spec_pair(1, 8, Came::Refused(Refusal::AlreadyBanned)),
            spec_pair(1, 9, Came::Refused(Refusal::Rank)),
            spec_pair(1, 10, Came::Done),
            spec_pair(1, 10, Came::Not),
        ];
        let found = seq![
            Wrote { room: 2, user: 7 },
            Wrote { room: 1, user: 8 },
            Wrote { room: 1, user: 9 },
            Wrote { room: 1, user: 7 },
            Wrote { room: 2, user: 8 },
            Wrote { room: 1, user: 10 },
            Wrote { room: 1, user: 11 },
            Wrote { room: 1, user: 8 },
        ];
        spec_follow(Act::SetLevel(0), true, pairs, found, 8) =~= Seq::<usize>::empty()
    }) by (compute);
}

/// CU-1, in values: of a removal, who left by themselves or was banned was
/// reached, and who is a creator, is the account itself or could not be reached
/// for want of power was not.
pub proof fn lemma_cu1_reasons_in_values()
    ensures
        ({
            let removal = |why: Refusal| spec_reached(Act::Remove, Came::Refused(why));
            let ban = |why: Refusal| spec_reached(Act::Ban, Came::Refused(why));
            &&& removal(Refusal::NotThere)
            &&& removal(Refusal::IsBanned)
            &&& ban(Refusal::AlreadyBanned)
            &&& !removal(Refusal::NotInRoom) && !ban(Refusal::NotInRoom)
            &&& !removal(Refusal::Yourself) && !ban(Refusal::Yourself)
            &&& !removal(Refusal::Creator) && !ban(Refusal::Creator)
            &&& !removal(Refusal::Level(50)) && !ban(Refusal::Level(50))
            &&& !removal(Refusal::Rank) && !ban(Refusal::Rank)
            &&& !spec_reached(Act::Remove, Came::Not) && !spec_reached(Act::Ban, Came::Not)
        }),
{
}

/// What a member event is taken for, for the values below.
pub open spec fn spec_change(user: u64, at_ms: u64, was_in: Option<bool>, in_now: bool) -> Seen {
    Seen { user, at_ms, in_now, was_in, kept_out: false }
}

/// CU-4 to CU-7 and CU-9, in values: a wave of spam that began at 1,000, with the
/// newest event first. 1 came and changed their name since, 2 came and left, 3 is
/// there and nobody knows since when, 4 came and is a moderator, 5 came in the
/// first millisecond, 6 in the one before, 7 only changed their name, 8 came, and
/// of a later event of theirs the before is not known, 9 left, and nobody knows
/// whether they came, and 10 was invited.
pub proof fn lemma_cu4_a_wave_in_values()
    ensures
        ({
            let events = seq![
                spec_change(1, 1_900, Some(true), true),
                spec_change(2, 1_800, Some(true), false),
                spec_change(3, 1_700, None, true),
                spec_change(2, 1_600, Some(false), true),
                spec_change(1, 1_500, Some(false), true),
                Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
                spec_change(5, 1_000, Some(false), true),
                spec_change(6, 999, Some(false), true),
                spec_change(7, 1_300, Some(true), true),
                spec_change(8, 1_200, None, true),
                spec_change(8, 1_100, Some(false), true),
                spec_change(9, 1_080, Some(true), false),
                spec_change(9, 1_070, None, true),
                spec_change(10, 1_050, Some(false), false),
            ];
            &&& spec_entered(Act::Ban, 1_000, events, 14) =~= seq![2u64, 1, 5, 8]
            &&& spec_unclear(Act::Ban, 1_000, events, 14) =~= seq![3u64, 9]
            &&& spec_entered(Act::Remove, 1_000, events, 14) =~= seq![1u64, 5, 8]
            &&& spec_unclear(Act::Remove, 1_000, events, 14) =~= seq![3u64]
            &&& spec_entered(Act::Invite, 1_000, events, 14) =~= Seq::<u64>::empty()
            &&& spec_unclear(Act::Unban, 1_000, events, 14) =~= Seq::<u64>::empty()
        }),
{
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_entered(Act::Ban, 1_000, events, 14) =~= seq![2u64, 1, 5, 8]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_unclear(Act::Ban, 1_000, events, 14) =~= seq![3u64, 9]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_entered(Act::Remove, 1_000, events, 14) =~= seq![1u64, 5, 8]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_unclear(Act::Remove, 1_000, events, 14) =~= seq![3u64]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_entered(Act::Invite, 1_000, events, 14) =~= Seq::<u64>::empty()
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(true), true),
            spec_change(2, 1_800, Some(true), false),
            spec_change(3, 1_700, None, true),
            spec_change(2, 1_600, Some(false), true),
            spec_change(1, 1_500, Some(false), true),
            Seen { kept_out: true, ..spec_change(4, 1_400, Some(false), true) },
            spec_change(5, 1_000, Some(false), true),
            spec_change(6, 999, Some(false), true),
            spec_change(7, 1_300, Some(true), true),
            spec_change(8, 1_200, None, true),
            spec_change(8, 1_100, Some(false), true),
            spec_change(9, 1_080, Some(true), false),
            spec_change(9, 1_070, None, true),
            spec_change(10, 1_050, Some(false), false),
        ];
        spec_unclear(Act::Unban, 1_000, events, 14) =~= Seq::<u64>::empty()
    }) by (compute);
}

/// CU-4, CU-6 and CU-7, in values: somebody who was there long before, left and
/// came back in the span came in; one of whom a single event says that they are
/// kept out is in neither list; and who came twice is listed once, at the later
/// time.
pub proof fn lemma_cu9_who_comes_twice_in_values()
    ensures
        ({
            let events = seq![
                spec_change(1, 1_900, Some(false), true),
                spec_change(2, 1_800, Some(false), true),
                spec_change(1, 1_700, Some(true), false),
                spec_change(1, 1_600, Some(false), true),
                Seen { kept_out: true, ..spec_change(3, 1_500, Some(true), true) },
                spec_change(3, 1_400, Some(false), true),
                spec_change(4, 1_350, None, true),
                Seen { kept_out: true, ..spec_change(4, 1_300, None, true) },
                spec_change(5, 1_200, Some(false), true),
                spec_change(5, 1_100, Some(true), false),
                spec_change(5, 200, Some(false), true),
            ];
            &&& spec_entered(Act::Remove, 1_000, events, 11) =~= seq![1u64, 2, 5]
            &&& spec_entered(Act::Ban, 1_000, events, 11) =~= seq![1u64, 2, 5]
            &&& spec_unclear(Act::Ban, 1_000, events, 11) =~= Seq::<u64>::empty()
        }),
{
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(false), true),
            spec_change(2, 1_800, Some(false), true),
            spec_change(1, 1_700, Some(true), false),
            spec_change(1, 1_600, Some(false), true),
            Seen { kept_out: true, ..spec_change(3, 1_500, Some(true), true) },
            spec_change(3, 1_400, Some(false), true),
            spec_change(4, 1_350, None, true),
            Seen { kept_out: true, ..spec_change(4, 1_300, None, true) },
            spec_change(5, 1_200, Some(false), true),
            spec_change(5, 1_100, Some(true), false),
            spec_change(5, 200, Some(false), true),
        ];
        spec_entered(Act::Remove, 1_000, events, 11) =~= seq![1u64, 2, 5]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(false), true),
            spec_change(2, 1_800, Some(false), true),
            spec_change(1, 1_700, Some(true), false),
            spec_change(1, 1_600, Some(false), true),
            Seen { kept_out: true, ..spec_change(3, 1_500, Some(true), true) },
            spec_change(3, 1_400, Some(false), true),
            spec_change(4, 1_350, None, true),
            Seen { kept_out: true, ..spec_change(4, 1_300, None, true) },
            spec_change(5, 1_200, Some(false), true),
            spec_change(5, 1_100, Some(true), false),
            spec_change(5, 200, Some(false), true),
        ];
        spec_entered(Act::Ban, 1_000, events, 11) =~= seq![1u64, 2, 5]
    }) by (compute);
    assert({
        let events = seq![
            spec_change(1, 1_900, Some(false), true),
            spec_change(2, 1_800, Some(false), true),
            spec_change(1, 1_700, Some(true), false),
            spec_change(1, 1_600, Some(false), true),
            Seen { kept_out: true, ..spec_change(3, 1_500, Some(true), true) },
            spec_change(3, 1_400, Some(false), true),
            spec_change(4, 1_350, None, true),
            Seen { kept_out: true, ..spec_change(4, 1_300, None, true) },
            spec_change(5, 1_200, Some(false), true),
            spec_change(5, 1_100, Some(true), false),
            spec_change(5, 200, Some(false), true),
        ];
        spec_unclear(Act::Ban, 1_000, events, 11) =~= Seq::<u64>::empty()
    }) by (compute);
}

/// CU-5. A ban takes whom a removal takes, in the same order, and beside them
/// exactly those newcomers whose newest event has them out of the room.
pub proof fn lemma_cu5_a_ban_also_takes_who_left(since_ms: u64, events: Seq<Seen>, user: u64)
    ensures
        ({
            let n = events.len() as int;
            let removed = spec_entered(Act::Remove, since_ms, events, n);
            let banned = spec_entered(Act::Ban, since_ms, events, n);
            let stays = exists|i: int|
                0 <= i < n && (#[trigger] events[i]).user == user && events[i].in_now && forall|
                    newer: int,
                |
                    0 <= newer < i ==> (#[trigger] events[newer]).user != user;
            &&& removed.contains(user) <==> banned.contains(user) && stays
            &&& removed =~= banned.filter(
                |one: u64| spec_story(since_ms, events, n, one).stays == Some(true),
            )
        }),
{
    let n = events.len() as int;
    lemma_entered(Act::Remove, since_ms, events, n);
    lemma_entered(Act::Ban, since_ms, events, n);
    lemma_story(since_ms, events, n, user);
    lemma_removed_of_the_banned(
        since_ms,
        events,
        n,
        |one: u64| spec_story(since_ms, events, n, one).stays == Some(true),
    );
}

/// CU-5. By the first `n` events a removal takes those of whom a ban takes who
/// are still there.
proof fn lemma_removed_of_the_banned(
    since_ms: u64,
    events: Seq<Seen>,
    n: int,
    there: spec_fn(u64) -> bool,
)
    requires
        0 <= n <= events.len(),
        forall|one: u64| #[trigger]
            there(one) <==> spec_story(since_ms, events, events.len() as int, one).stays == Some(
                true,
            ),
    ensures
        spec_entered(Act::Remove, since_ms, events, n) =~= spec_entered(
            Act::Ban,
            since_ms,
            events,
            n,
        ).filter(there),
    decreases n,
{
    reveal(Seq::filter);
    if n > 0 {
        lemma_removed_of_the_banned(since_ms, events, n - 1, there);
        let before = spec_entered(Act::Ban, since_ms, events, n - 1);
        assert(before.push(events[n - 1].user).drop_last() =~= before);
    }
}

/// CU-8. A reading ends where DL-6 ends the search for messages over the same
/// span, with `--past` alone: after as many events of the same times, whatever
/// else either of them is told of them.
pub proof fn lemma_cu8_it_ends_as_a_deletion_does(
    since_ms: u64,
    events: Seq<Change>,
    facts: Seq<Fact>,
)
    requires
        facts.len() == events.len(),
        forall|i: int|
            0 <= i < events.len() ==> (#[trigger] facts[i]).at_ms == (#[trigger] events[i]).at_ms,
    ensures
        spec_read_enough(since_ms, events) <==> spec_over(
            spec_after(RangeModel { since: Some(since_ms), last: None }, facts, facts.len() as int),
        ),
{
    let range = RangeModel { since: Some(since_ms), last: None };
    let n = facts.len() as int;
    lemma_read_enough(since_ms, events);
    lemma_dl6_when_a_run_is_over(range, facts, n);
    if spec_read_enough(since_ms, events) {
        let from = choose|from: int|
            0 <= from <= n - 200 && #[trigger] spec_all_old(since_ms, events, from);
        assert forall|i: int| from <= i < from + 200 implies (#[trigger] facts[i]).at_ms
            < since_ms by {
            assert(events[i].at_ms < since_ms);
        }
        assert(spec_old_stretch(range, facts, from));
    }
    if spec_aged(range, facts, n) {
        let from = choose|from: int|
            0 <= from <= n - 200 && #[trigger] spec_old_stretch(range, facts, from);
        assert forall|i: int| from <= i < from + 200 implies (#[trigger] events[i]).at_ms
            < since_ms by {
            assert(facts[i].at_ms < since_ms);
        }
        assert(spec_all_old(since_ms, events, from));
    }
}

/// A member event as it is handed over, of somebody with the level of everybody,
/// for the values below.
pub open spec fn spec_said(
    user: u64,
    at_ms: u64,
    before: Before,
    replaces: bool,
    in_now: bool,
) -> Change {
    Change {
        user,
        at_ms,
        in_now,
        before,
        replaces,
        own: false,
        power: Power::Level(0),
        named: true,
    }
}

/// A reading from 1,000 on of a room where everybody has level 0, for the values
/// below.
pub open spec fn spec_reading(names_replaced: bool, events: Seq<Change>) -> ArrivalsModel {
    ArrivalsModel {
        range: RangeModel { since: Some(1_000), last: None },
        everybody: 0,
        names_replaced,
        events,
    }
}

/// CU-11 and CU-4, in values: a wave as a homeserver says it. 1 joins for the
/// first time, so the event says nothing of before; 2 was there for years and
/// changes their name; 3 does too, and the account may not see what was before; 4
/// has a `prev_content` that nobody can read; 5 takes up an invitation. A
/// homeserver that promises `replaces_state` names 1 and 5, and leaves 3 and 4
/// unclear. One that promises nothing names 5 alone as long as no event of the
/// reading has a `replaces_state`, and 1 as well once one has, be it somebody
/// else's, from before the span and about leaving.
pub proof fn lemma_cu11_a_wave_in_values()
    ensures
        ({
            let first = spec_said(1, 1_900, Before::Absent, false, true);
            let named = spec_said(2, 1_800, Before::In, true, true);
            let hidden = spec_said(3, 1_700, Before::Absent, true, true);
            let broken = spec_said(4, 1_600, Before::Unreadable, false, true);
            let invited = spec_said(5, 1_500, Before::NotIn, false, true);
            let quiet = spec_said(2, 1_800, Before::In, false, true);
            let gone = spec_said(6, 10, Before::In, true, false);
            let taken = |names: bool, events: Seq<Change>|
                spec_taken(Act::Ban, spec_reading(names, events));
            let open = |names: bool, events: Seq<Change>|
                spec_left_open(Act::Ban, spec_reading(names, events));
            let wave = seq![first, named, hidden, broken, invited];
            let silent = seq![first, quiet, broken, invited];
            &&& taken(true, wave) =~= seq![1u64, 5]
            &&& open(true, wave) =~= seq![3u64, 4]
            &&& taken(false, silent) =~= seq![5u64]
            &&& open(false, silent) =~= seq![1u64, 4]
            &&& taken(true, silent) =~= seq![1u64, 5]
            &&& taken(false, silent.push(gone)) =~= seq![1u64, 5]
            &&& open(false, silent.push(gone)) =~= seq![4u64]
        }),
{
    assert({
        let first = spec_said(1, 1_900, Before::Absent, false, true);
        let named = spec_said(2, 1_800, Before::In, true, true);
        let hidden = spec_said(3, 1_700, Before::Absent, true, true);
        let broken = spec_said(4, 1_600, Before::Unreadable, false, true);
        let invited = spec_said(5, 1_500, Before::NotIn, false, true);
        let quiet = spec_said(2, 1_800, Before::In, false, true);
        let gone = spec_said(6, 10, Before::In, true, false);
        let taken = |names: bool, events: Seq<Change>|
            spec_taken(Act::Ban, spec_reading(names, events));
        let open = |names: bool, events: Seq<Change>|
            spec_left_open(Act::Ban, spec_reading(names, events));
        let wave = seq![first, named, hidden, broken, invited];
        let silent = seq![first, quiet, broken, invited];
        &&& taken(true, wave) =~= seq![1u64, 5]
        &&& open(true, wave) =~= seq![3u64, 4]
        &&& taken(false, silent) =~= seq![5u64]
        &&& open(false, silent) =~= seq![1u64, 4]
        &&& taken(true, silent) =~= seq![1u64, 5]
        &&& taken(false, silent.push(gone)) =~= seq![1u64, 5]
        &&& open(false, silent.push(gone)) =~= seq![4u64]
    }) by (compute);
}

/// CU-11. What a homeserver is known to say moves people from `unclear` to
/// `entered` and does nothing else: the two together are the same people, and
/// nobody is taken only because less is known.
pub proof fn lemma_cu11_knowing_more_takes_the_unclear(act: Act, reading: ArrivalsModel, user: u64)
    ensures
        ({
            let less = ArrivalsModel { names_replaced: false, ..reading };
            let more = ArrivalsModel { names_replaced: true, ..reading };
            let listed = |one: ArrivalsModel|
                spec_taken(act, one).contains(user) || spec_left_open(act, one).contains(user);
            &&& listed(less) <==> listed(more)
            &&& spec_taken(act, less).contains(user) ==> spec_taken(act, more).contains(user)
            &&& spec_left_open(act, more).contains(user) ==> spec_left_open(act, less).contains(
                user,
            )
        }),
{
    let less = ArrivalsModel { names_replaced: false, ..reading };
    let more = ArrivalsModel { names_replaced: true, ..reading };
    lemma_listed(act, less, user);
    lemma_listed(act, more, user);
    assert forall|i: int|
        #![trigger spec_came(less, i)]
        #![trigger spec_came(more, i)]
        #![trigger spec_may_have_come(less, i)]
        #![trigger spec_may_have_come(more, i)]
        {
            &&& spec_came(less, i) ==> spec_came(more, i)
            &&& spec_may_have_come(more, i) ==> spec_may_have_come(less, i)
            &&& spec_came(less, i) || spec_may_have_come(less, i) <==> spec_came(more, i)
                || spec_may_have_come(more, i)
        } by {}
}

/// CU-7, in values: in a room where everybody has level 10. 1 is the account, 2 a
/// creator, 3 has level 11 and 4 level 10, 5 was silenced at level 0, and of 6 one
/// of two events says that they have level 50. All of them joined in the span,
/// and 4 and 5 are taken. Of whom nobody knows what was before, the same are
/// unclear.
pub proof fn lemma_cu7_who_is_spared_in_values()
    ensures
        ({
            let joins = |before: Before|
                {
                    let one = |user: u64, at_ms: u64| spec_said(user, at_ms, before, false, true);
                    ArrivalsModel {
                        everybody: 10,
                        ..spec_reading(
                            false,
                            seq![
                                Change { own: true, ..one(1, 1_900) },
                                Change { power: Power::Creator, ..one(2, 1_800) },
                                Change { power: Power::Level(11), ..one(3, 1_700) },
                                Change { power: Power::Level(10), ..one(4, 1_600) },
                                one(5, 1_500),
                                one(6, 1_400),
                                Change { power: Power::Level(50), ..one(6, 1_300) },
                            ],
                        )
                    }
                };
            &&& spec_taken(Act::Remove, joins(Before::NotIn)) =~= seq![4u64, 5]
            &&& spec_left_open(Act::Remove, joins(Before::NotIn)) =~= Seq::<u64>::empty()
            &&& spec_taken(Act::Ban, joins(Before::Unreadable)) =~= Seq::<u64>::empty()
            &&& spec_left_open(Act::Ban, joins(Before::Unreadable)) =~= seq![4u64, 5]
        }),
{
    assert({
        let joins = |before: Before|
            {
                let one = |user: u64, at_ms: u64| spec_said(user, at_ms, before, false, true);
                ArrivalsModel {
                    everybody: 10,
                    ..spec_reading(
                        false,
                        seq![
                            Change { own: true, ..one(1, 1_900) },
                            Change { power: Power::Creator, ..one(2, 1_800) },
                            Change { power: Power::Level(11), ..one(3, 1_700) },
                            Change { power: Power::Level(10), ..one(4, 1_600) },
                            one(5, 1_500),
                            one(6, 1_400),
                            Change { power: Power::Level(50), ..one(6, 1_300) },
                        ],
                    )
                }
            };
        &&& spec_taken(Act::Remove, joins(Before::NotIn)) =~= seq![4u64, 5]
        &&& spec_left_open(Act::Remove, joins(Before::NotIn)) =~= Seq::<u64>::empty()
        &&& spec_taken(Act::Ban, joins(Before::Unreadable)) =~= Seq::<u64>::empty()
        &&& spec_left_open(Act::Ban, joins(Before::Unreadable)) =~= seq![4u64, 5]
    }) by (compute);
}

/// CU-12. Names and patterns only narrow: with them an act takes exactly those of
/// whom it would take without any that it names, and so with who is unclear.
pub proof fn lemma_cu12_names_only_narrow(act: Act, reading: ArrivalsModel, user: u64)
    ensures
        ({
            let everyone = ArrivalsModel {
                events: reading.events.map_values(
                    |change: Change| Change { named: true, ..change },
                ),
                ..reading
            };
            let named = forall|i: int|
                0 <= i < reading.events.len() && (#[trigger] reading.events[i]).user == user
                    ==> reading.events[i].named;
            &&& spec_taken(act, reading).contains(user) <==> named && spec_taken(
                act,
                everyone,
            ).contains(user)
            &&& spec_left_open(act, reading).contains(user) <==> named && spec_left_open(
                act,
                everyone,
            ).contains(user)
        }),
{
    let everyone = ArrivalsModel {
        events: reading.events.map_values(|change: Change| Change { named: true, ..change }),
        ..reading
    };
    lemma_listed(act, reading, user);
    lemma_listed(act, everyone, user);
    assert forall|i: int|
        #![trigger everyone.events[i]]
        #![trigger reading.events[i]]
        0 <= i < reading.events.len() implies everyone.events[i] == (Change {
        named: true,
        ..reading.events[i]
    }) by {}
    assert forall|i: int|
        #![trigger spec_came(reading, i)]
        #![trigger spec_came(everyone, i)]
        spec_came(reading, i) <==> spec_came(everyone, i) by {}
    assert forall|i: int|
        #![trigger spec_may_have_come(reading, i)]
        #![trigger spec_may_have_come(everyone, i)]
        spec_may_have_come(reading, i) <==> spec_may_have_come(everyone, i) by {}
    assert forall|i: int|
        #![trigger spec_newest_of(reading.events, i, user)]
        #![trigger spec_newest_of(everyone.events, i, user)]
        spec_newest_of(reading.events, i, user) <==> spec_newest_of(everyone.events, i, user) by {}
}

/// CU-8 and CU-4, in values: without a span nobody is taken and nobody unclear,
/// and nothing is left to read, also where a number of messages is given.
pub proof fn lemma_cu8_without_a_span_in_values()
    ensures
        ({
            let events = seq![
                spec_said(1, 1_900, Before::NotIn, false, true),
                spec_said(2, 1_800, Before::Unreadable, false, true),
            ];
            let all = ArrivalsModel {
                range: RangeModel { since: None, last: None },
                ..spec_reading(true, events)
            };
            let some = ArrivalsModel { range: RangeModel { since: None, last: Some(5) }, ..all };
            let span = ArrivalsModel {
                range: RangeModel { since: Some(1_000), last: Some(1) },
                ..all
            };
            &&& spec_done(ArrivalsModel { events: Seq::empty(), ..all })
            &&& spec_done(some)
            &&& spec_taken(Act::Ban, all) =~= Seq::<u64>::empty()
            &&& spec_left_open(Act::Ban, all) =~= Seq::<u64>::empty()
            &&& spec_taken(Act::Ban, some) =~= Seq::<
                u64,
            >::empty()
            // Of a range with both the number has no say.
            &&& !spec_done(span)
            &&& spec_taken(Act::Ban, span) =~= seq![1u64]
            &&& spec_left_open(Act::Ban, span) =~= seq![2u64]
        }),
{
    assert({
        let events = seq![
            spec_said(1, 1_900, Before::NotIn, false, true),
            spec_said(2, 1_800, Before::Unreadable, false, true),
        ];
        let all = ArrivalsModel {
            range: RangeModel { since: None, last: None },
            ..spec_reading(true, events)
        };
        let some = ArrivalsModel { range: RangeModel { since: None, last: Some(5) }, ..all };
        let span = ArrivalsModel { range: RangeModel { since: Some(1_000), last: Some(1) }, ..all };
        &&& spec_done(ArrivalsModel { events: Seq::empty(), ..all })
        &&& spec_done(some)
        &&& spec_taken(Act::Ban, all) =~= Seq::<u64>::empty()
        &&& spec_left_open(Act::Ban, all) =~= Seq::<u64>::empty()
        &&& spec_taken(Act::Ban, some) =~= Seq::<
            u64,
        >::empty()
        // Of a range with both the number has no say.
        &&& !spec_done(span)
        &&& spec_taken(Act::Ban, span) =~= seq![1u64]
        &&& spec_left_open(Act::Ban, span) =~= seq![2u64]
    }) by (compute);
}

/// CU-13, in values: the choice is there where one of three rooms allows it, for a
/// removal and a ban, and not for another act, for a request that is turned
/// down, where no room allows it, or without a room.
pub proof fn lemma_cu13_the_choice_in_values()
    ensures
        ({
            let one = seq![false, true, false];
            let none = seq![false, false];
            &&& spec_offers(Act::Remove, false, one)
            &&& spec_offers(Act::Ban, false, one)
            &&& !spec_offers(Act::Remove, true, one)
            &&& !spec_offers(Act::Ban, true, one)
            &&& !spec_offers(Act::Invite, false, one)
            &&& !spec_offers(Act::Unban, false, one)
            &&& !spec_offers(Act::SetLevel(0), false, one)
            &&& !spec_offers(Act::Remove, false, none)
            &&& !spec_offers(Act::Ban, false, Seq::empty())
        }),
{
}

/// CU-8, in values: 199 events before the span, one in its first millisecond, and
/// 200 before it. The one starts the count anew, so the reading ends with the
/// last of them and not before.
pub proof fn lemma_cu8_two_hundred_in_values()
    ensures
        ({
            let events = Seq::new(
                400,
                |i: int|
                    spec_said(
                        i as u64,
                        if i == 199 {
                            1_000
                        } else {
                            999
                        },
                        Before::NotIn,
                        false,
                        true,
                    ),
            );
            &&& !spec_read_enough(1_000, events.take(199))
            &&& !spec_read_enough(1_000, events.take(200))
            &&& !spec_read_enough(1_000, events.take(399))
            &&& spec_read_enough(
                1_000,
                events,
            )
            // With times from the span on it has no end but the room's.
            &&& !spec_read_enough(999, events)
        }),
{
    let events = Seq::new(
        400,
        |i: int|
            spec_said(
                i as u64,
                if i == 199 {
                    1_000
                } else {
                    999
                },
                Before::NotIn,
                false,
                true,
            ),
    );
    lemma_read_enough(1_000, events.take(199));
    lemma_read_enough(1_000, events.take(200));
    lemma_read_enough(1_000, events.take(399));
    lemma_read_enough(1_000, events);
    lemma_read_enough(999, events);
    assert(events.take(200)[199].at_ms == 1_000);
    assert(events.take(399)[199].at_ms == 1_000);
    assert(spec_all_old(1_000, events, 200));
    assert forall|from: int| 0 <= from <= 200 implies !#[trigger] spec_all_old(
        999,
        events,
        from,
    ) by {
        assert(events[from].at_ms >= 999);
    }
}

} // verus!
