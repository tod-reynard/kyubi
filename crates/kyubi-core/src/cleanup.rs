// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaning up after a wave of spam: whose messages are deleted once people were
//! removed or banned, and who came into a room in the last minutes (D1261,
//! D1262).
//!
//! Component 209 of [verification.md](../../../docs/verification.md),
//! properties CU-1 to CU-10. The shell
//!
//! - hands what came of each pair of room and person to [`follow`] as an
//!   [`Acted`], with the messages it found, each as a [`Wrote`], and deletes
//!   those whose places come back and no others;
//! - begins an [`Arrivals`] for each room that `--joined` is asked of, shows it
//!   the room's member events from the newest back, each as a [`Change`], stops
//!   when [`Arrivals::over`] says so or nothing older is there, and then asks
//!   [`Arrivals::newcomers`] whom a removal or a ban takes.
//!
//! How far back either goes is [`sweep`](crate::sweep)'s (DL-1, DL-3), and so is
//! which messages are looked for and whether one is deleted (DL-4 to DL-8).
//! Whether somebody is removed or banned is
//! [`moderation`](crate::moderation)'s, which is asked about each newcomer as
//! about anybody else. Nothing here names a person or a room but by the shell's
//! own numbers.
use vstd::prelude::*;

use crate::moderation::{Act, Refusal};
#[cfg(verus_only)]
use crate::moderation::{
    Needs, Own, Person, Power, lemma_mo3_who_is_out_already, spec_act_refusal,
};
#[cfg(verus_only)]
use crate::room_list::Membership;
#[cfg(verus_only)]
use crate::sweep::{Fact, OLD_IN_A_ROW, RangeModel, spec_after, spec_over};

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

/// What a member event of a room says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The shell's number of the person it is about.
    pub user: u64,
    /// When it was sent, by its own word (`origin_server_ts`).
    pub at_ms: u64,
    /// Whether they are in the room after it: they have joined. Invited, asking
    /// to join, gone and banned are not in.
    pub in_now: bool,
    /// Whether they were in the room before it; `None` where the homeserver does
    /// not say.
    pub was_in: Option<bool>,
    /// Whether nobody takes them for a newcomer: they are the account itself, or
    /// have more power than everybody in the room.
    pub spared: bool,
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
pub closed spec fn spec_entry(since_ms: u64, change: Change) -> bool {
    change.in_now && change.was_in == Some(false) && change.at_ms >= since_ms
}

/// CU-6. Whether an event in the span may be somebody's coming in, and the
/// homeserver does not say.
pub closed spec fn spec_unsure(since_ms: u64, change: Change) -> bool {
    change.in_now && change.was_in is None && change.at_ms >= since_ms
}

/// What a room's member events say of one person.
pub ghost struct Story {
    /// Whether they are in the room, by their newest event; `None` without one.
    pub stays: Option<bool>,
    /// Whether one of them says that they are spared.
    pub spared: bool,
    /// Whether one of them is their coming in, in the span.
    pub entered: bool,
    /// Whether one of them may be, and the homeserver does not say.
    pub unsure: bool,
}

/// CU-4 to CU-7. What the first `n` events say of a person, the newest first.
pub closed spec fn spec_story(since_ms: u64, events: Seq<Change>, n: int, user: u64) -> Story
    decreases n,
{
    if n <= 0 {
        Story { stays: None, spared: false, entered: false, unsure: false }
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
                spared: before.spared || change.spared,
                entered: before.entered || spec_entry(since_ms, change),
                unsure: before.unsure || spec_unsure(since_ms, change),
            }
        }
    }
}

/// CU-5 and CU-7. Whether an act is for a person at all: a removal for who is
/// still there, a ban also for who left again, neither for who is spared, and
/// no other act for anybody.
pub closed spec fn spec_meant(act: Act, story: Story) -> bool {
    !story.spared && match act {
        Act::Remove => story.stays == Some(true),
        Act::Ban => story.stays is Some,
        _ => false,
    }
}

/// CU-4 to CU-7 and CU-9. Who came in by the first `n` events, each at the place
/// of the newest event that says so.
pub closed spec fn spec_entered(act: Act, since_ms: u64, events: Seq<Change>, n: int) -> Seq<u64>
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
pub closed spec fn spec_unclear(act: Act, since_ms: u64, events: Seq<Change>, n: int) -> Seq<u64>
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
    Vec::new()
}

/// Who came into a room in the span.
pub struct Newcomers {
    /// Whom the act takes, each once, who came last first.
    pub entered: Vec<u64>,
    /// Of whom the homeserver does not say whether they came in, so that the act
    /// does not take them, each once. The question says how many they are.
    pub unclear: Vec<u64>,
}

/// The reading of one room's member events, from the newest back. Its fields are
/// private, so that it only moves on by [`Arrivals::read`].
pub struct Arrivals {
    /// The first millisecond of the span, by the homeservers' clocks.
    since_ms: u64,
    /// The events that were read, the newest first.
    events: Vec<Change>,
    /// How many of them in a row, back from the last, are older than the span.
    old: u32,
}

/// A reading, as the specification sees it.
pub ghost struct ArrivalsModel {
    /// The first millisecond of the span.
    pub since_ms: u64,
    /// The events that were read, the newest first.
    pub events: Seq<Change>,
}

impl View for Arrivals {
    type V = ArrivalsModel;

    closed spec fn view(&self) -> ArrivalsModel {
        ArrivalsModel { since_ms: self.since_ms, events: self.events@ }
    }
}

impl Arrivals {
    /// CU-8. The count is that of the events, and nothing was read behind the
    /// end.
    #[verifier::type_invariant]
    spec fn counts_what_it_read(self) -> bool {
        &&& self.old == spec_old_run(self.since_ms, self.events@)
        &&& self.old <= OLD_IN_A_ROW
        &&& self.events@.len() > 0 ==> !spec_read_enough(self.since_ms, self.events@.drop_last())
    }

    /// A reading that has met no event yet.
    ///
    /// - CU-8: it goes back to `since_ms`, and is not over.
    /// - CU-10: the function has no precondition and never panics.
    pub fn begin(since_ms: u64) -> (arrivals: Arrivals)
        ensures
            arrivals@.since_ms == since_ms,
            arrivals@.events == Seq::<Change>::empty(),
    {
        Arrivals { since_ms, events: Vec::new(), old: 0 }
    }

    /// Takes the next member event. They come from the newest to the oldest, each
    /// once.
    ///
    /// - CU-8: behind the end nothing is taken any more, so that the answer does
    ///   not depend on how many events the homeserver puts on a page.
    /// - CU-10: the function has no precondition and never panics, however many
    ///   events there are.
    pub fn read(&mut self, change: Change)
        ensures
            final(self)@.since_ms == old(self)@.since_ms,
            final(self)@.events == if spec_read_enough(old(self)@.since_ms, old(self)@.events) {
                old(self)@.events
            } else {
                old(self)@.events.push(change)
            },
    {
    }

    /// Whether enough was read.
    ///
    /// - CU-8: it was after 200 events in a row that are older than the span,
    ///   whomever they are about and whatever they say, also over several pages.
    ///   One in the span starts the count anew. The end of the room's history is
    ///   the shell's to see.
    /// - CU-10: the function has no precondition and never panics.
    pub fn over(&self) -> (over: bool)
        ensures
            over == spec_read_enough(self@.since_ms, self@.events),
            // CU-8. By the events themselves.
            over <==> exists|from: int|
                0 <= from <= self@.events.len() - 200 && #[trigger] spec_all_old(
                    self@.since_ms,
                    self@.events,
                    from,
                ),
    {
        false
    }

    /// Says whom an act takes of those who came in, by what was read. The shell
    /// asks it once the reading is over, for the act that the command names.
    ///
    /// - CU-4: somebody came in where an event from `since_ms` on says that they
    ///   are in the room and were not before. Nothing else is coming in: not a
    ///   change of name, and not an event whose before is not known.
    /// - CU-5: a removal takes only who is in the room by their newest event, and
    ///   a ban also who left again. Any other act takes nobody.
    /// - CU-6: `unclear` holds whom the act would take if an event in the span
    ///   were their coming in, of which the homeserver does not say what was
    ///   before, where no other event says that they came in.
    /// - CU-7: who is spared is in neither list.
    /// - CU-9: each person is in one list at most, and once. They stand in the
    ///   order of the newest event that puts them there.
    /// - CU-10: the function has no precondition and never panics.
    ///
    /// The body should take time in the number of the events, and not in its
    /// square: a busy room may have tens of thousands.
    pub fn newcomers(&self, act: Act) -> (newcomers: Newcomers)
        ensures
            newcomers.entered@ == spec_entered(
                act,
                self@.since_ms,
                self@.events,
                self@.events.len() as int,
            ),
            newcomers.unclear@ == spec_unclear(
                act,
                self@.since_ms,
                self@.events,
                self@.events.len() as int,
            ),
            // CU-4, CU-5 and CU-7. Who is taken, by the events themselves.
            forall|user: u64| #[trigger]
                newcomers.entered@.contains(user) <==> {
                    &&& spec_for(act, self@.events, user)
                    &&& exists|i: int|
                        0 <= i < self@.events.len() && (#[trigger] self@.events[i]).user == user
                            && self@.events[i].in_now && self@.events[i].was_in == Some(false)
                            && self@.since_ms <= self@.events[i].at_ms
                },
            // CU-5 to CU-7. Who is unclear, by the events themselves.
            forall|user: u64| #[trigger]
                newcomers.unclear@.contains(user) <==> {
                    &&& spec_for(act, self@.events, user)
                    &&& exists|i: int|
                        0 <= i < self@.events.len() && (#[trigger] self@.events[i]).user == user
                            && self@.events[i].in_now && self@.events[i].was_in is None
                            && self@.since_ms <= self@.events[i].at_ms
                    &&& !exists|i: int|
                        0 <= i < self@.events.len() && (#[trigger] self@.events[i]).user == user
                            && self@.events[i].in_now && self@.events[i].was_in == Some(false)
                            && self@.since_ms <= self@.events[i].at_ms
                },
            // CU-9. Each once.
            newcomers.entered@.no_duplicates(),
            newcomers.unclear@.no_duplicates(),
            // CU-9. In which order: by the newest event that puts each there.
            forall|i: int, j: int|
                0 <= i < j < newcomers.entered@.len() ==> spec_sooner(
                    self@.since_ms,
                    self@.events,
                    Some(false),
                    #[trigger] newcomers.entered@[i],
                    #[trigger] newcomers.entered@[j],
                ),
            forall|i: int, j: int|
                0 <= i < j < newcomers.unclear@.len() ==> spec_sooner(
                    self@.since_ms,
                    self@.events,
                    None,
                    #[trigger] newcomers.unclear@[i],
                    #[trigger] newcomers.unclear@[j],
                ),
    {
        Newcomers { entered: Vec::new(), unclear: Vec::new() }
    }
}

/// CU-8. Whether the 200 events from a place on are all older than the span.
pub open spec fn spec_all_old(since_ms: u64, events: Seq<Change>, from: int) -> bool {
    forall|i: int| from <= i < from + 200 ==> (#[trigger] events[i]).at_ms < since_ms
}

/// CU-9, by the events alone: whether one person stands before another. Before
/// every event in the span that has the other in the room, with this said of
/// before, stands such an event of the one.
pub open spec fn spec_sooner(
    since_ms: u64,
    events: Seq<Change>,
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

/// CU-5 and CU-7, by the events alone: whether an act is for a person. No event
/// says that they are spared, and the act is a ban, or a removal and the newest
/// of their events has them in the room.
pub open spec fn spec_for(act: Act, events: Seq<Change>, user: u64) -> bool {
    &&& forall|i: int|
        0 <= i < events.len() && (#[trigger] events[i]).user == user ==> !events[i].spared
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

/// A member event, for the values below.
pub open spec fn spec_change(user: u64, at_ms: u64, was_in: Option<bool>, in_now: bool) -> Change {
    Change { user, at_ms, in_now, was_in, spared: false }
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
                Change { spared: true, ..spec_change(4, 1_400, Some(false), true) },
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
}

/// CU-4, CU-6 and CU-7, in values: somebody who was there long before, left and
/// came back in the span came in; one of whom a single event says that they are
/// spared is in neither list; and who came twice is listed once, at the later
/// time.
pub proof fn lemma_cu9_who_comes_twice_in_values()
    ensures
        ({
            let events = seq![
                spec_change(1, 1_900, Some(false), true),
                spec_change(2, 1_800, Some(false), true),
                spec_change(1, 1_700, Some(true), false),
                spec_change(1, 1_600, Some(false), true),
                Change { spared: true, ..spec_change(3, 1_500, Some(true), true) },
                spec_change(3, 1_400, Some(false), true),
                spec_change(4, 1_350, None, true),
                Change { spared: true, ..spec_change(4, 1_300, None, true) },
                spec_change(5, 1_200, Some(false), true),
                spec_change(5, 1_100, Some(true), false),
                spec_change(5, 200, Some(false), true),
            ];
            &&& spec_entered(Act::Remove, 1_000, events, 11) =~= seq![1u64, 2, 5]
            &&& spec_entered(Act::Ban, 1_000, events, 11) =~= seq![1u64, 2, 5]
            &&& spec_unclear(Act::Ban, 1_000, events, 11) =~= Seq::<u64>::empty()
        }),
{
}

/// CU-5. A ban takes whom a removal takes, in the same order, and beside them
/// exactly those newcomers whose newest event has them out of the room.
pub proof fn lemma_cu5_a_ban_also_takes_who_left(since_ms: u64, events: Seq<Change>, user: u64)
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
                    spec_change(
                        i as u64,
                        if i == 199 {
                            1_000
                        } else {
                            999
                        },
                        Some(false),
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
}

} // verus!
