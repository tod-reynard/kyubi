// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Being removed or banned from a room (component 110 of
//! [verification.md](../../../../docs/verification.md), IB-26 to IB-29; D438).
//!
//! Many clients say nothing when their user is put out of a room. Here it
//! stands in the inbox, and in the panel that shows the room. The shell hears
//! of each change of an account's own membership and keeps one list an
//! account; the core decides:
//!
//! - what such a change is: one that is told, a ban that ends, the way back in,
//!   or nothing; what the list holds after it, and whether a desktop
//!   notification goes with it ([`step`]);
//! - what the list holds once the user has seen a room's entry ([`seen`]);
//! - which entry a panel of a room says ([`notice`]), and whether it offers to
//!   join again ([`rejoins`]);
//! - after connecting, whether the homeserver is asked which rooms the account
//!   is in ([`check_due`]), and of which the account's own membership is asked
//!   then ([`to_ask`]).
//!
//! Rooms and events are interned keys of one account. Who did it and why is
//! not here: the shell keeps both with the event.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// IB-26. How a change of the own membership puts the account out of the room,
/// where that is told: `None` for every other change. What the account itself
/// or another account of its profile did never is. A ban is, unless the account
/// was banned before or the client does not know the room. Without a ban it is
/// where the account was in the room.
pub open(super) spec fn spec_put_out(heard: Heard) -> Option<How> {
    match (heard.now, heard.before, heard.by) {
        (_, _, Hand::Own) | (_, _, Hand::Profile) => None,
        (Membership::Banned, Some(Membership::Banned), _) => None,
        (Membership::Banned, Some(_), _) => Some(How::Banned),
        (Membership::Left, Some(Membership::Joined), Hand::Other) => Some(How::Removed),
        (Membership::Left, Some(Membership::Joined), Hand::Unknown) => Some(How::Ended),
        _ => None,
    }
}

/// IB-26. Whether a change lifts a ban: the account was banned and now is not,
/// whoever did it and whatever it is now.
pub open(super) spec fn spec_lifts(heard: Heard) -> bool {
    heard.before == Some(Membership::Banned) && !(heard.now is Banned)
}

/// IB-26. Whether a change makes the room's entry void: the account itself, or
/// another account of its profile, took it out of the room or banned it. What
/// was told before is then no longer why the account is not there.
pub open(super) spec fn spec_voids(heard: Heard) -> bool {
    &&& heard.by is Own || heard.by is Profile
    &&& heard.now is Banned || heard.now is Left && heard.before != Some(Membership::Banned)
}

/// IB-27. Whether an entry of the room is of this very change.
pub open(super) spec fn spec_has(list: Seq<Removal>, room: u64, event: u64) -> bool {
    exists|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).room == room && list[i].event == event
}

/// IB-26 and IB-27. Whether a change is told: it is one that is, and the list
/// does not have it already.
pub open(super) spec fn spec_told(list: Seq<Removal>, heard: Heard) -> bool {
    spec_put_out(heard) is Some && !spec_has(list, heard.room, heard.event)
}

/// IB-27. The list without the room's entries.
pub open(super) spec fn spec_without(list: Seq<Removal>, room: u64) -> Seq<Removal> {
    list.filter(|entry: Removal| entry.room != room)
}

/// IB-27. The last place before `upto` whose entry is seen.
pub closed spec fn spec_last_seen(list: Seq<Removal>, upto: int) -> Option<int>
    decreases upto,
{
    if upto <= 0 || upto > list.len() {
        None
    } else if list[upto - 1].seen {
        Some(upto - 1)
    } else {
        spec_last_seen(list, upto - 1)
    }
}

/// IB-27. The list cut to `MAX_REMOVALS`: as long as it is longer, its last
/// entry that is seen goes, and its last entry where none is.
pub open(super) spec fn spec_cut(list: Seq<Removal>) -> Seq<Removal>
    decreases list.len(),
{
    if list.len() <= MAX_REMOVALS {
        list
    } else {
        match spec_last_seen(list, list.len() as int) {
            Some(p) => if 0 <= p < list.len() {
                spec_cut(list.remove(p))
            } else {
                list
            },
            None => spec_cut(list.drop_last()),
        }
    }
}

/// IB-27. The entry of a change that is told.
pub open(super) spec fn spec_entry(heard: Heard, how: How) -> Removal {
    Removal { room: heard.room, event: heard.event, at: heard.at, how, seen: false, lifted: false }
}

/// IB-26 and IB-27. The list once the user has seen the room's entry.
pub open(super) spec fn spec_seen(list: Seq<Removal>, room: u64) -> Seq<Removal> {
    Seq::new(
        list.len(),
        |i: int|
            if list[i].room == room {
                Removal { seen: true, ..list[i] }
            } else {
                list[i]
            },
    )
}

/// IB-26 and IB-27. The list once the room's ban was lifted.
pub open(super) spec fn spec_lifted(list: Seq<Removal>, room: u64) -> Seq<Removal> {
    Seq::new(
        list.len(),
        |i: int|
            if list[i].room == room && list[i].how is Banned {
                Removal { lifted: true, ..list[i] }
            } else {
                list[i]
            },
    )
}

/// IB-26 and IB-27. The list after a change. One that is told goes first and
/// takes the place of what the room had; one that the list has already changes
/// nothing; one that is the user's own doing takes the room's entry out; a ban
/// that is lifted and the way back in mark it; and anything else changes
/// nothing.
pub open(super) spec fn spec_stepped(list: Seq<Removal>, heard: Heard) -> Seq<Removal> {
    match spec_put_out(heard) {
        Some(how) => if spec_has(list, heard.room, heard.event) {
            list
        } else {
            spec_cut(seq![spec_entry(heard, how)] + spec_without(list, heard.room))
        },
        None => if spec_voids(heard) {
            spec_without(list, heard.room)
        } else {
            let freed = if spec_lifts(heard) {
                spec_lifted(list, heard.room)
            } else {
                list
            };
            if heard.now is Joined {
                spec_seen(freed, heard.room)
            } else {
                freed
            }
        },
    }
}

/// IB-27, in literal terms, for the clauses of [`step`] and [`seen`]: no two
/// entries are of one room.
pub open(super) spec fn spec_one_a_room(list: Seq<Removal>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < list.len() ==> (#[trigger] list[i]).room != (#[trigger] list[j]).room
}

/// IB-27, in literal terms, for a clause of [`step`]: `one` stands somewhere
/// before `other`.
pub closed spec fn spec_stands_before(list: Seq<Removal>, one: Removal, other: Removal) -> bool {
    exists|i: int, j: int|
        0 <= i < j < list.len() && #[trigger] list[i] == one && #[trigger] list[j] == other
}

/// IB-28. The first place from `from` on that holds an entry of the room.
pub closed spec fn spec_first(list: Seq<Removal>, room: u64, from: int) -> Option<usize>
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        None
    } else if list[from].room == room {
        Some(from as usize)
    } else {
        spec_first(list, room, from + 1)
    }
}

/// IB-28. The place of the entry that a panel of the room says: the room's
/// first, where the client does not know the room, or the account left it or is
/// banned from it.
pub closed spec fn spec_notice(
    list: Seq<Removal>,
    room: u64,
    membership: Option<Membership>,
) -> Option<usize> {
    match membership {
        None | Some(Membership::Left) | Some(Membership::Banned) => spec_first(list, room, 0),
        _ => None,
    }
}

/// IB-28. Whether an entry offers to join again: unless it is a ban that still
/// holds.
pub open(super) spec fn spec_rejoins(entry: Removal) -> bool {
    entry.how is Banned ==> entry.lifted
}

/// IB-29. The places, among the first `n` of `held`, of the rooms that are not
/// in `named`, each room at its first place.
pub closed spec fn spec_unnamed(held: Seq<u64>, named: Seq<u64>, n: nat) -> Seq<usize>
    decreases n,
{
    if n == 0 || n > held.len() {
        Seq::empty()
    } else {
        let before = spec_unnamed(held, named, (n - 1) as nat);
        let room = held[n - 1];
        if named.contains(room) || held.take(n - 1).contains(room) {
            before
        } else {
            before.push((n - 1) as usize)
        }
    }
}

/// IB-29. The first `MAX_ASKED` of these.
pub closed spec fn spec_to_ask(held: Seq<u64>, named: Seq<u64>) -> Seq<usize> {
    let all = spec_unnamed(held, named, held.len());
    if all.len() <= MAX_ASKED {
        all
    } else {
        all.take(MAX_ASKED as int)
    }
}

/// IB-29, in literal terms, for a clause of [`to_ask`]: one of the places
/// answered, no later than `r`, holds the room at place `r` of `held`.
pub closed spec fn spec_is_asked(held: Seq<u64>, asked: Seq<usize>, r: int) -> bool {
    exists|k: int|
        0 <= k < asked.len() && #[trigger] asked[k] <= r && held[asked[k] as int] == held[r]
}

/// IB-29. Whether the homeserver is asked which rooms the account is in: it was
/// not yet, or `CHECK_GAP` ago at least, or later than now, the clock having
/// been set back.
pub closed spec fn spec_check_due(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(at) => now < at || now - at >= CHECK_GAP,
    }
}

/// The most entries kept of an account.
pub const MAX_REMOVALS: usize = 100;

/// The most rooms whose own membership is asked for after one answer of the
/// homeserver's.
pub const MAX_ASKED: usize = 50;

/// The least time between two questions which rooms the account is in, in
/// milliseconds.
pub const CHECK_GAP: u64 = 60_000;

/// Whose act a change of the own membership was.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// The account's own, from any of its devices.
    Own,
    /// That of another account of the same profile.
    Profile,
    /// Somebody else's.
    Other,
    /// Nobody says whose.
    Unknown,
}

/// How an account was put out of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Somebody removed it.
    Removed,
    /// Somebody banned it.
    Banned,
    /// It is not in the room any more, and the homeserver does not say by whom.
    Ended,
}

/// A change of an account's own membership of a room, as the shell heard of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// The room.
    pub room: u64,
    /// The membership event. No other change of the room has its number, also
    /// where the homeserver gives no event.
    pub event: u64,
    /// When it was sent, in milliseconds.
    pub at: u64,
    /// What the client had as the membership until then; `None` for a room that
    /// it did not know.
    pub before: Option<Membership>,
    /// What the membership is now.
    pub now: Membership,
    /// Whose act it was.
    pub by: Hand,
    /// Whether it was sent since the session started and heard after its first
    /// sync, so that a notification is still worth it.
    pub recent: bool,
}

/// An entry of the inbox: the account was put out of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Removal {
    /// The room.
    pub room: u64,
    /// The membership event that did it.
    pub event: u64,
    /// When it was sent, in milliseconds.
    pub at: u64,
    /// How.
    pub how: How,
    /// Whether the user has seen the entry, or joined the room again.
    pub seen: bool,
    /// Whether the ban was lifted since. The core sets it for nothing but a ban.
    pub lifted: bool,
}

/// What follows from a change.
#[derive(Clone, PartialEq, Eq)]
pub struct Stepped {
    /// The entries now, the one told last first.
    pub list: Vec<Removal>,
    /// Whether the change is told: its entry is new and stands first.
    pub told: bool,
    /// Whether a desktop notification is asked for, too. Whether one is shown is
    /// the settings' to say.
    pub notifies: bool,
}

/// Whether the list has the room's entry of this event.
pub(super) fn has(list: &[Removal], room: u64, event: u64) -> (answer: bool)
    ensures
        answer == spec_has(list@, room, event),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|i: int|
                0 <= i < at ==> !((#[trigger] list@[i]).room == room && list@[i].event == event),
        decreases list@.len() - at,
    {
        if list[at].room == room && list[at].event == event {
            return true;
        }
        at += 1;
    }
    false
}

/// How a change puts the account out of the room, where that is told.
pub(super) fn put_out(heard: &Heard) -> (how: Option<How>)
    ensures
        how == spec_put_out(*heard),
{
    match (heard.now, heard.before, heard.by) {
        (_, _, Hand::Own | Hand::Profile)
        | (Membership::Banned, Some(Membership::Banned), _) => None,
        (Membership::Banned, Some(_), _) => Some(How::Banned),
        (Membership::Left, Some(Membership::Joined), Hand::Other) => Some(How::Removed),
        (Membership::Left, Some(Membership::Joined), Hand::Unknown) => Some(How::Ended),
        _ => None,
    }
}

/// Whether a change makes the room's entry void.
fn voids(heard: &Heard) -> (answer: bool)
    ensures
        answer == spec_voids(*heard),
{
    let own = matches!(heard.by, Hand::Own | Hand::Profile);
    match heard.now {
        Membership::Banned => own,
        Membership::Left => own && !matches!(heard.before, Some(Membership::Banned)),
        _ => false,
    }
}

/// Puts the entries of the other rooms after what `next` has.
pub(super) fn others(list: &[Removal], room: u64, next: &mut Vec<Removal>)
    ensures
        final(next)@ == old(next)@ + spec_without(list@, room),
{
    let mut at: usize = 0;
    proof {
        reveal(Seq::filter);
        assert(next@ =~= next@ + spec_without(list@.take(0), room));
    }
    while at < list.len()
        invariant
            at <= list@.len(),
            next@ =~= old(next)@ + spec_without(list@.take(at as int), room),
        decreases list@.len() - at,
    {
        proof {
            lemma_without_step(list@, room, at as int);
        }
        if list[at].room != room {
            next.push(list[at]);
        }
        at += 1;
    }
    proof {
        assert(list@.take(at as int) =~= list@);
    }
}

/// The list cut to its most entries.
fn cut(list: &mut Vec<Removal>)
    ensures
        final(list)@ == spec_cut(old(list)@),
{
    while list.len() > MAX_REMOVALS
        invariant
            spec_cut(list@) == spec_cut(old(list)@),
        ensures
            list@.len() <= MAX_REMOVALS,
        decreases list@.len(),
    {
        let mut at: usize = list.len();
        while at > 0 && !list[at - 1].seen
            invariant
                at <= list@.len(),
                spec_last_seen(list@, at as int) == spec_last_seen(list@, list@.len() as int),
            decreases at,
        {
            at -= 1;
        }
        if at == 0 {
            list.pop();
        } else {
            list.remove(at - 1);
        }
    }
}

/// What an account's entries are once its membership of a room has changed.
///
/// - IB-26: a change is told where somebody else, or nobody knows who, took the
///   account out of a room it was in, or banned it. A ban is told whatever the
///   account was before, only not where it was banned already or the client does
///   not know the room. A ban that ends is not told, nor
///   is anything else. Joining the room again is seeing its entry. Where the
///   account itself, or another of its profile, leaves the room or bans the
///   account, the room's entry goes. Of what is told a notification is asked for
///   where it is recent.
/// - IB-27: what is told goes first, in place of what the list had of the room,
///   and of a list that is full the last entry seen goes, or the last one where
///   none is. What the list has already is not told again.
/// - IB-13: the function has no precondition and never panics.
pub fn step(list: Vec<Removal>, heard: Heard) -> (answer: Stepped)
    ensures
        answer.list@ == spec_stepped(list@, heard),
        answer.told == spec_told(list@, heard),
        // IB-26, what is told, in one sentence.
        answer.told <==> (forall|i: int|
            0 <= i < list@.len() && (#[trigger] list@[i]).room == heard.room ==> list@[i].event
                != heard.event) && !(heard.by is Own) && !(heard.by is Profile) && (
        heard.now is Left && heard.before == Some(Membership::Joined) || heard.now is Banned
            && heard.before != Some(Membership::Banned) && heard.before is Some),
        answer.notifies <==> answer.told && heard.recent,
        // Its entry stands first and is new.
        answer.told ==> answer.list@.len() >= 1 && answer.list@[0].room == heard.room
            && answer.list@[0].event == heard.event && answer.list@[0].at == heard.at
            && !answer.list@[0].seen && !answer.list@[0].lifted,
        answer.told ==> (answer.list@[0].how is Banned <==> heard.now is Banned),
        answer.told && heard.now is Left ==> (answer.list@[0].how is Ended
            <==> heard.by is Unknown),
        // IB-27. The others are entries of other rooms, as they were and in
        // their order.
        answer.told ==> forall|k: int|
            1 <= k < answer.list@.len() ==> (#[trigger] answer.list@[k]).room != heard.room
                && list@.contains(answer.list@[k]),
        answer.told ==> forall|j: int, k: int|
            1 <= j < k < answer.list@.len() ==> spec_stands_before(
                list@,
                #[trigger] answer.list@[j],
                #[trigger] answer.list@[k],
            ),
        // None is missing but from a full list: an unseen one only where none
        // that is seen stays, and of those alike the last.
        answer.told ==> answer.list@.len() <= 100,
        answer.told && spec_one_a_room(list@) ==> forall|i: int|
            0 <= i < list@.len() && (#[trigger] list@[i]).room != heard.room
                && !answer.list@.contains(list@[i]) ==> answer.list@.len() == 100 && (list@[i].seen
                || forall|k: int| 0 <= k < 100 ==> !(#[trigger] answer.list@[k]).seen) && forall|
                j: int,
            |
                i < j < list@.len() && (#[trigger] list@[j]).seen == list@[i].seen
                    ==> !answer.list@.contains(list@[j]),
        // One's own doing, and that of another account of the profile, takes
        // the room's entry out, and leaves the others as they were.
        spec_voids(heard) <==> (heard.by is Own || heard.by is Profile) && (heard.now is Left
            && heard.before != Some(Membership::Banned) || heard.now is Banned),
        spec_voids(heard) ==> !answer.told && answer.list@ == list@.filter(
            |entry: Removal| entry.room != heard.room,
        ),
        // What else is not told adds and moves nothing. Joining sets `seen` of
        // the room's entry, the end of a ban `lifted` of a ban, and nothing
        // else.
        !answer.told && !spec_voids(heard) ==> answer.list@.len() == list@.len() && forall|i: int|
            0 <= i < list@.len() ==> #[trigger] answer.list@[i] == (Removal {
                seen: list@[i].seen || heard.now is Joined && list@[i].room == heard.room,
                lifted: list@[i].lifted || heard.before == Some(Membership::Banned) && !(
                heard.now is Banned) && list@[i].room == heard.room && list@[i].how is Banned,
                ..list@[i]
            }),
        // A list with one entry a room, and at most a hundred, stays one.
        spec_one_a_room(list@) ==> spec_one_a_room(answer.list@),
        list@.len() <= 100 ==> answer.list@.len() <= 100,
{
    let ghost before = list@;
    if let Some(how) = put_out(&heard) {
        if has(&list, heard.room, heard.event) {
            return Stepped { list, told: false, notifies: false };
        }
        let new = Removal {
            room: heard.room,
            event: heard.event,
            at: heard.at,
            how,
            seen: false,
            lifted: false,
        };
        let mut next: Vec<Removal> = Vec::new();
        next.push(new);
        assert(next@ =~= seq![new]);
        others(&list, heard.room, &mut next);
        proof {
            lemma_told_in_full(list@, heard, how);
        }
        cut(&mut next);
        return Stepped { list: next, told: true, notifies: heard.recent };
    }
    if voids(&heard) {
        let mut next: Vec<Removal> = Vec::new();
        others(&list, heard.room, &mut next);
        proof {
            lemma_without(list@, heard.room);
            assert(next@ =~= spec_without(list@, heard.room));
        }
        return Stepped { list: next, told: false, notifies: false };
    }
    let lifts = matches!(heard.before, Some(Membership::Banned))
        && !matches!(heard.now, Membership::Banned);
    let joined = matches!(heard.now, Membership::Joined);
    let mut list = list;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            list@.len() == before.len(),
            lifts == spec_lifts(heard),
            joined == (heard.now is Joined),
            forall|i: int| at <= i < before.len() ==> #[trigger] list@[i] == before[i],
            forall|i: int|
                0 <= i < at ==> #[trigger] list@[i] == (Removal {
                    seen: before[i].seen || joined && before[i].room == heard.room,
                    lifted: before[i].lifted || lifts && before[i].room == heard.room
                        && before[i].how is Banned,
                    ..before[i]
                }),
        decreases list@.len() - at,
    {
        let mut entry = list[at];
        if entry.room == heard.room {
            entry.seen = entry.seen || joined;
            entry.lifted = entry.lifted || lifts && matches!(entry.how, How::Banned);
        }
        list[at] = entry;
        at += 1;
    }
    proof {
        assert(list@ =~= spec_stepped(before, heard));
    }
    Stepped { list, told: false, notifies: false }
}

/// The entries once the user has seen the room's: opened it, looked at the
/// room's panel, or marked it or everything read.
///
/// - IB-27: `seen` of the room's entry is set, and nothing else changes.
/// - IB-13: the function has no precondition and never panics.
pub fn seen(list: Vec<Removal>, room: u64) -> (after: Vec<Removal>)
    ensures
        after@ == spec_seen(list@, room),
        // IB-27, field by field.
        after@.len() == list@.len(),
        forall|i: int|
            0 <= i < list@.len() ==> {
                let old = list@[i];
                let new = #[trigger] after@[i];
                &&& new.seen <==> old.seen || old.room == room
                &&& new.room == old.room && new.event == old.event && new.at == old.at
                &&& new.how == old.how && new.lifted == old.lifted
            },
        spec_one_a_room(list@) ==> spec_one_a_room(after@),
{
    let ghost before = list@;
    let mut list = list;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            list@.len() == before.len(),
            forall|i: int| at <= i < before.len() ==> #[trigger] list@[i] == before[i],
            forall|i: int| 0 <= i < at ==> #[trigger] list@[i] == spec_seen(before, room)[i],
        decreases list@.len() - at,
    {
        let mut entry = list[at];
        entry.seen = entry.seen || entry.room == room;
        list[at] = entry;
        at += 1;
    }
    proof {
        assert(list@ =~= spec_seen(before, room));
    }
    list
}

/// Which entry a panel of a room says in place of the message field, given the
/// account's membership of the room, `None` for a room the client does not know.
///
/// - IB-28: the room's first, and none while the account is in the room, is
///   invited to it or has asked to join.
/// - IB-13: the function has no precondition and never panics.
pub fn notice(list: &[Removal], room: u64, membership: Option<Membership>) -> (place: Option<usize>)
    ensures
        place == spec_notice(list@, room, membership),
        // IB-28, case by case.
        membership == Some(Membership::Joined) || membership == Some(Membership::Invited)
            || membership == Some(Membership::Knocked) ==> place is None,
        membership != Some(Membership::Joined) && membership != Some(Membership::Invited)
            && membership != Some(Membership::Knocked) ==> forall|i: int|
            0 <= i < list@.len() && (#[trigger] list@[i]).room == room ==> place is Some
                && place->Some_0 <= i,
        place matches Some(p) ==> p < list@.len() && list@[p as int].room == room,
{
    if matches!(membership, Some(Membership::Joined | Membership::Invited | Membership::Knocked)) {
        return None;
    }
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            !(membership matches Some(
                Membership::Joined
                | Membership::Invited
                | Membership::Knocked,
            )),
            spec_notice(list@, room, membership) == spec_first(list@, room, at as int),
            forall|i: int| 0 <= i < at ==> (#[trigger] list@[i]).room != room,
        decreases list@.len() - at,
    {
        if list[at].room == room {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether an entry offers to join the room again.
///
/// - IB-28: it does, unless it is a ban that was not lifted.
/// - IB-13: the function has no precondition and never panics.
pub fn rejoins(removal: &Removal) -> (offers: bool)
    ensures
        offers == spec_rejoins(*removal),
        // IB-28, how by how.
        removal.how is Removed || removal.how is Ended ==> offers,
        removal.how is Banned && removal.lifted ==> offers,
        removal.how is Banned && !removal.lifted ==> !offers,
{
    removal.lifted || !matches!(removal.how, How::Banned)
}

/// Whether a list holds a number among its first `n`.
fn holds(list: &[u64], n: usize, of: u64) -> (answer: bool)
    requires
        n <= list@.len(),
    ensures
        answer == list@.take(n as int).contains(of),
{
    let mut at: usize = 0;
    while at < n
        invariant
            at <= n <= list@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] list@[k] != of,
        decreases n - at,
    {
        if list[at] == of {
            assert(list@.take(n as int)[at as int] == of);
            return true;
        }
        at += 1;
    }
    false
}

/// Which rooms the account's own membership is asked for, as places in `held`,
/// the rooms the client has as joined. `named` are those that the homeserver
/// says the account is in.
///
/// - IB-29: those that the homeserver does not name, in the order given, each
///   room once, and the first [`MAX_ASKED`] of them.
/// - IB-13: the function has no precondition and never panics.
pub fn to_ask(held: &[u64], named: &[u64]) -> (places: Vec<usize>)
    ensures
        places@ == spec_to_ask(held@, named@),
        // IB-29. At most fifty, in order, no room twice and none that is named.
        places@.len() <= 50,
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) < held@.len() && !named@.contains(
                held@[places@[k] as int],
            ),
        forall|j: int, k: int|
            0 <= j < k < places@.len() ==> #[trigger] places@[j] < #[trigger] places@[k]
                && held@[places@[j] as int] != held@[places@[k] as int],
        // Each other one is among them, at its first place, or comes after
        // fifty.
        forall|r: int|
            0 <= r < held@.len() && !named@.contains(#[trigger] held@[r]) ==> spec_is_asked(
                held@,
                places@,
                r,
            ) || places@.len() == 50 && places@[49] < r,
{
    let mut places: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < held.len() && places.len() < MAX_ASKED
        invariant
            at <= held@.len(),
            places@ == spec_unnamed(held@, named@, at as nat),
            places@.len() <= MAX_ASKED,
        decreases held@.len() - at,
    {
        proof {
            assert(named@.take(named@.len() as int) =~= named@);
        }
        if !holds(named, named.len(), held[at]) && !holds(held, at, held[at]) {
            places.push(at);
        }
        at += 1;
    }
    proof {
        lemma_unnamed_grows(held@, named@, at as nat, held@.len());
        assert(places@ =~= spec_to_ask(held@, named@));
        lemma_unnamed(held@, named@, at as nat);
        assert forall|r: int|
            0 <= r < held@.len() && !named@.contains(#[trigger] held@[r]) implies spec_is_asked(
            held@,
            places@,
            r,
        ) || places@.len() == 50 && places@[49] < r by {}
    }
    places
}

/// Whether the homeserver is asked, once a connection's first sync is through,
/// which rooms the account is in; `last` is when it was asked last, by the same
/// clock as `now`, in milliseconds.
///
/// - IB-29: not again within a minute. A `last` that lies ahead says that the
///   clock was set back, and it is asked.
/// - IB-13: the function has no precondition and never panics.
pub fn check_due(last: Option<u64>, now: u64) -> (due: bool)
    ensures
        due == spec_check_due(last, now),
        // IB-29: not due exactly within the minute after the last time.
        due <==> !(last matches Some(at) && at <= now < at + 60_000),
{
    match last {
        None => true,
        Some(at) => now < at || now - at >= CHECK_GAP,
    }
}

/// A list without a room's entries, one place further.
proof fn lemma_without_step(list: Seq<Removal>, room: u64, at: int)
    requires
        0 <= at < list.len(),
    ensures
        spec_without(list.take(at + 1), room) == if list[at].room != room {
            spec_without(list.take(at), room).push(list[at])
        } else {
            spec_without(list.take(at), room)
        },
{
    reveal(Seq::filter);
    assert(list.take(at + 1).drop_last() =~= list.take(at));
}

/// What a list without a room's entries holds: the others, in their order.
proof fn lemma_without(list: Seq<Removal>, room: u64)
    ensures
        forall|k: int|
            0 <= k < spec_without(list, room).len() ==> (#[trigger] spec_without(
                list,
                room,
            )[k]).room != room && list.contains(spec_without(list, room)[k]),
        forall|i: int|
            0 <= i < list.len() && (#[trigger] list[i]).room != room ==> spec_without(
                list,
                room,
            ).contains(list[i]),
        forall|x: Removal, y: Removal| #[trigger]
            spec_stands_before(spec_without(list, room), x, y) ==> spec_stands_before(list, x, y),
        forall|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).room != room && (
            #[trigger] list[j]).room != room ==> spec_stands_before(
                spec_without(list, room),
                list[i],
                list[j],
            ),
        spec_one_a_room(list) ==> spec_one_a_room(spec_without(list, room)),
        spec_without(list, room).len() <= list.len(),
    decreases list.len(),
{
    let out = spec_without(list, room);
    if list.len() == 0 {
        reveal(Seq::filter);
        assert(out =~= Seq::<Removal>::empty());
    } else {
        let n = list.len() - 1;
        let less = list.take(n);
        lemma_without_step(list, room, n);
        assert(list.take(n + 1) =~= list);
        lemma_without(less, room);
        let kept = spec_without(less, room);
        assert forall|k: int| 0 <= k < out.len() implies (#[trigger] out[k]).room != room
            && list.contains(out[k]) by {
            if k < kept.len() {
                assert(out[k] == kept[k]);
                let i = choose|i: int| 0 <= i < less.len() && less[i] == kept[k];
                assert(list[i] == out[k]);
            } else {
                assert(out[k] == list[n]);
            }
        }
        assert forall|i: int|
            0 <= i < list.len() && (#[trigger] list[i]).room != room implies out.contains(
            list[i],
        ) by {
            if i < n {
                assert(less[i] == list[i]);
                let k = choose|k: int| 0 <= k < kept.len() && kept[k] == less[i];
                assert(out[k] == list[i]);
            } else {
                assert(out[kept.len() as int] == list[n]);
            }
        }
        assert forall|x: Removal, y: Removal| #[trigger]
            spec_stands_before(out, x, y) implies spec_stands_before(list, x, y) by {
            let (i, j) = choose|i: int, j: int|
                0 <= i < j < out.len() && #[trigger] out[i] == x && #[trigger] out[j] == y;
            assert(kept[i] == out[i]);
            if j < kept.len() {
                assert(kept[j] == out[j]);
                assert(spec_stands_before(kept, x, y));
                let (a, b) = choose|a: int, b: int|
                    0 <= a < b < less.len() && #[trigger] less[a] == x && #[trigger] less[b] == y;
                assert(list[a] == x && list[b] == y);
            } else {
                assert(less.contains(kept[i]));
                let a = choose|a: int| 0 <= a < less.len() && less[a] == kept[i];
                assert(list[a] == x && list[n] == y);
            }
        }
        assert forall|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).room != room && (
            #[trigger] list[j]).room != room implies spec_stands_before(out, list[i], list[j]) by {
            assert(less[i] == list[i]);
            if j < n {
                assert(less[j] == list[j]);
                assert(spec_stands_before(kept, less[i], less[j]));
                let (a, b) = choose|a: int, b: int|
                    0 <= a < b < kept.len() && #[trigger] kept[a] == less[i] && #[trigger] kept[b]
                        == less[j];
                assert(out[a] == list[i] && out[b] == list[j]);
            } else {
                assert(kept.contains(less[i]));
                let a = choose|a: int| 0 <= a < kept.len() && kept[a] == less[i];
                assert(out[a] == list[i] && out[kept.len() as int] == list[n]);
            }
        }
        if spec_one_a_room(list) {
            assert forall|i: int, j: int| 0 <= i < j < less.len() implies (#[trigger] less[i]).room
                != (#[trigger] less[j]).room by {
                assert(list[i].room != list[j].room);
            }
            assert forall|i: int, j: int| 0 <= i < j < out.len() implies (#[trigger] out[i]).room
                != (#[trigger] out[j]).room by {
                assert(kept[i] == out[i]);
                if j < kept.len() {
                    assert(kept[j] == out[j]);
                } else {
                    let a = choose|a: int| 0 <= a < less.len() && less[a] == kept[i];
                    assert(list[a].room != list[n].room);
                }
            }
        }
    }
}

/// Where the last seen entry stands.
proof fn lemma_last_seen(list: Seq<Removal>, upto: int)
    requires
        0 <= upto <= list.len(),
    ensures
        spec_last_seen(list, upto) matches Some(p) ==> 0 <= p < upto && list[p].seen && forall|
            i: int,
        |
            p < i < upto ==> !(#[trigger] list[i]).seen,
        spec_last_seen(list, upto) is None ==> forall|i: int|
            0 <= i < upto ==> !(#[trigger] list[i]).seen,
    decreases upto,
{
    if upto > 0 && !list[upto - 1].seen {
        lemma_last_seen(list, upto - 1);
    }
}

/// What a list that is cut keeps.
proof fn lemma_cut(list: Seq<Removal>)
    ensures
        spec_cut(list).len() == if list.len() <= 100 {
            list.len()
        } else {
            100
        },
        list.len() > 0 && !list[0].seen ==> spec_cut(list)[0] == list[0],
        forall|k: int|
            0 <= k < spec_cut(list).len() ==> list.contains(#[trigger] spec_cut(list)[k]),
        forall|x: Removal, y: Removal| #[trigger]
            spec_stands_before(spec_cut(list), x, y) ==> spec_stands_before(list, x, y),
        spec_one_a_room(list) ==> spec_one_a_room(spec_cut(list)),
        spec_one_a_room(list) ==> forall|i: int|
            0 <= i < list.len() && !spec_cut(list).contains(#[trigger] list[i]) ==> {
                &&& list[i].seen || forall|k: int|
                    0 <= k < 100 ==> !(#[trigger] spec_cut(list)[k]).seen
                &&& forall|j: int|
                    i < j < list.len() && (#[trigger] list[j]).seen == list[i].seen ==> !spec_cut(
                        list,
                    ).contains(list[j])
            },
    decreases list.len(),
{
    let out = spec_cut(list);
    if list.len() <= 100 {
        assert forall|i: int| 0 <= i < list.len() implies out.contains(#[trigger] list[i]) by {}
    } else {
        lemma_last_seen(list, list.len() as int);
        let p = match spec_last_seen(list, list.len() as int) {
            Some(p) => p,
            None => list.len() - 1,
        };
        let less = list.remove(p);
        assert(list.drop_last() =~= list.remove(list.len() - 1));
        assert(out == spec_cut(less));
        lemma_cut(less);
        assert forall|k: int| 0 <= k < out.len() implies list.contains(#[trigger] out[k]) by {
            let i = choose|i: int| 0 <= i < less.len() && less[i] == out[k];
            assert(list[if i < p {
                i
            } else {
                i + 1
            }] == out[k]);
        }
        assert forall|x: Removal, y: Removal| #[trigger]
            spec_stands_before(out, x, y) implies spec_stands_before(list, x, y) by {
            let (a, b) = choose|a: int, b: int|
                0 <= a < b < less.len() && #[trigger] less[a] == x && #[trigger] less[b] == y;
            assert(list[if a < p {
                a
            } else {
                a + 1
            }] == x);
            assert(list[if b < p {
                b
            } else {
                b + 1
            }] == y);
        }
        if spec_one_a_room(list) {
            assert forall|i: int, j: int| 0 <= i < j < less.len() implies (#[trigger] less[i]).room
                != (#[trigger] less[j]).room by {
                let a = if i < p {
                    i
                } else {
                    i + 1
                };
                let b = if j < p {
                    j
                } else {
                    j + 1
                };
                assert(list[a].room != list[b].room);
            }
            assert(!out.contains(list[p])) by {
                if out.contains(list[p]) {
                    let k = choose|k: int| 0 <= k < out.len() && out[k] == list[p];
                    let i = choose|i: int| 0 <= i < less.len() && less[i] == out[k];
                    assert(list[if i < p {
                        i
                    } else {
                        i + 1
                    }].room == list[p].room);
                }
            }
            assert forall|i: int| 0 <= i < list.len() && !out.contains(#[trigger] list[i]) implies (
            {
                &&& list[i].seen || forall|k: int| 0 <= k < 100 ==> !(#[trigger] out[k]).seen
                &&& forall|j: int|
                    i < j < list.len() && (#[trigger] list[j]).seen == list[i].seen
                        ==> !out.contains(list[j])
            }) by {
                if i == p {
                    if !list[p].seen {
                        assert forall|k: int| 0 <= k < 100 implies !(#[trigger] out[k]).seen by {
                            assert(list.contains(out[k]));
                        }
                    }
                } else {
                    let a = if i < p {
                        i
                    } else {
                        i - 1
                    };
                    assert(less[a] == list[i]);
                    assert forall|j: int|
                        i < j < list.len() && (#[trigger] list[j]).seen
                            == list[i].seen implies !out.contains(list[j]) by {
                        if j != p {
                            let b = if j < p {
                                j
                            } else {
                                j - 1
                            };
                            assert(less[b] == list[j]);
                        }
                    }
                }
            }
        }
    }
}

/// What the list is once a change is told.
pub(super) proof fn lemma_told_in_full(list: Seq<Removal>, heard: Heard, how: How)
    requires
        !spec_has(list, heard.room, heard.event),
    ensures
        ({
            let new = spec_entry(heard, how);
            let out = spec_cut(seq![new] + spec_without(list, heard.room));
            &&& 1 <= out.len() <= 100
            &&& out[0] == new
            &&& forall|k: int|
                1 <= k < out.len() ==> (#[trigger] out[k]).room != heard.room && list.contains(
                    out[k],
                )
            &&& forall|j: int, k: int|
                1 <= j < k < out.len() ==> spec_stands_before(
                    list,
                    #[trigger] out[j],
                    #[trigger] out[k],
                )
            &&& spec_one_a_room(list) ==> spec_one_a_room(out)
            &&& spec_one_a_room(list) ==> forall|i: int|
                0 <= i < list.len() && (#[trigger] list[i]).room != heard.room && !out.contains(
                    list[i],
                ) ==> out.len() == 100 && (list[i].seen || forall|k: int|
                    0 <= k < 100 ==> !(#[trigger] out[k]).seen) && forall|j: int|
                    i < j < list.len() && (#[trigger] list[j]).seen == list[i].seen
                        ==> !out.contains(list[j])
        }),
{
    let new = spec_entry(heard, how);
    let rest = spec_without(list, heard.room);
    let whole = seq![new] + rest;
    let out = spec_cut(whole);
    lemma_without(list, heard.room);
    lemma_cut(whole);
    assert(whole[0] == new);
    assert forall|k: int| 1 <= k < out.len() implies (#[trigger] out[k]).room != heard.room
        && list.contains(out[k]) by {
        assert(spec_stands_before(out, out[0], out[k]));
        let (a, b) = choose|a: int, b: int|
            0 <= a < b < whole.len() && #[trigger] whole[a] == out[0] && #[trigger] whole[b]
                == out[k];
        assert(whole[b] == rest[b - 1]);
    }
    assert forall|j: int, k: int| 1 <= j < k < out.len() implies spec_stands_before(
        list,
        #[trigger] out[j],
        #[trigger] out[k],
    ) by {
        assert(spec_stands_before(out, out[j], out[k]));
        let (a, b) = choose|a: int, b: int|
            0 <= a < b < whole.len() && #[trigger] whole[a] == out[j] && #[trigger] whole[b]
                == out[k];
        assert(a >= 1);
        assert(rest[a - 1] == out[j] && rest[b - 1] == out[k]);
        assert(spec_stands_before(rest, out[j], out[k]));
    }
    if spec_one_a_room(list) {
        assert forall|i: int, j: int| 0 <= i < j < whole.len() implies (#[trigger] whole[i]).room
            != (#[trigger] whole[j]).room by {
            assert(whole[j] == rest[j - 1]);
            if i > 0 {
                assert(whole[i] == rest[i - 1]);
            }
        }
        assert forall|i: int|
            0 <= i < list.len() && (#[trigger] list[i]).room != heard.room && !out.contains(
                list[i],
            ) implies out.len() == 100 && (list[i].seen || forall|k: int|
            0 <= k < 100 ==> !(#[trigger] out[k]).seen) && forall|j: int|
            i < j < list.len() && (#[trigger] list[j]).seen == list[i].seen ==> !out.contains(
                list[j],
            ) by {
            assert(rest.contains(list[i]));
            let a = choose|a: int| 0 <= a < rest.len() && rest[a] == list[i];
            assert(whole[a + 1] == list[i]);
            if whole.len() <= 100 {
                assert(out[a + 1] == list[i]);
            }
            assert forall|j: int|
                i < j < list.len() && (#[trigger] list[j]).seen
                    == list[i].seen implies !out.contains(list[j]) by {
                if list[j].room != heard.room {
                    assert(spec_stands_before(rest, list[i], list[j]));
                    let (c, d) = choose|c: int, d: int|
                        0 <= c < d < rest.len() && #[trigger] rest[c] == list[i]
                            && #[trigger] rest[d] == list[j];
                    assert(whole[c + 1] == list[i] && whole[d + 1] == list[j]);
                } else if out.contains(list[j]) {
                    let k = choose|k: int| 0 <= k < out.len() && out[k] == list[j];
                    assert(k == 0);
                }
            }
        }
    }
}

/// A change for the examples: the account was in room 7 and somebody removed
/// it.
pub closed spec fn spec_example() -> Heard {
    Heard {
        room: 7,
        event: 70,
        at: 1000,
        before: Some(Membership::Joined),
        now: Membership::Left,
        by: Hand::Other,
        recent: true,
    }
}

/// IB-26 in values, as D438 names the cases, each over an empty list. Told are:
/// removed, banned, and out without a word; a removal while kyubi was closed; a
/// ban after a removal, of one invited and of one who asked to join. Not told
/// are: a ban in a room not known, and a removal there; one's own doing, and that of another account of the profile; an
/// invitation taken back, a request turned down, a ban lifted, a ban said again
/// and a room left before; and an invitation and the way in.
pub proof fn lemma_ib26_in_values()
    ensures
        ({
            let joined = Some(Membership::Joined);
            let invited = Some(Membership::Invited);
            let knocked = Some(Membership::Knocked);
            let banned = Some(Membership::Banned);
            let left = Some(Membership::Left);
            let told = |before: Option<Membership>, now: Membership, by: Hand, recent: bool|
                spec_stepped(Seq::empty(), Heard { before, now, by, recent, ..spec_example() });
            let of = |how: How| seq![spec_entry(spec_example(), how)];
            &&& told(joined, Membership::Left, Hand::Other, true) == of(How::Removed)
            &&& told(joined, Membership::Banned, Hand::Other, true) == of(How::Banned)
            &&& told(joined, Membership::Left, Hand::Unknown, false) == of(How::Ended)
            &&& told(joined, Membership::Banned, Hand::Unknown, false) == of(How::Banned)
            &&& told(joined, Membership::Left, Hand::Other, false) == of(How::Removed)
            &&& told(left, Membership::Banned, Hand::Other, false) == of(How::Banned)
            &&& told(invited, Membership::Banned, Hand::Other, false) == of(How::Banned)
            &&& told(knocked, Membership::Banned, Hand::Other, false) == of(How::Banned)
            &&& told(None, Membership::Banned, Hand::Other, true).len() == 0
            &&& told(None, Membership::Left, Hand::Other, true).len() == 0
            &&& told(joined, Membership::Left, Hand::Own, true).len() == 0
            &&& told(joined, Membership::Left, Hand::Profile, true).len() == 0
            &&& told(joined, Membership::Banned, Hand::Profile, true).len() == 0
            &&& told(invited, Membership::Left, Hand::Other, true).len() == 0
            &&& told(knocked, Membership::Left, Hand::Other, true).len() == 0
            &&& told(banned, Membership::Left, Hand::Other, true).len() == 0
            &&& told(banned, Membership::Banned, Hand::Other, true).len() == 0
            &&& told(left, Membership::Left, Hand::Other, true).len() == 0
            &&& told(left, Membership::Invited, Hand::Other, true).len() == 0
            &&& told(None, Membership::Joined, Hand::Own, true).len() == 0
        }),
{
    let heard = |before: Option<Membership>, now: Membership, by: Hand, recent: bool|
        Heard { before, now, by, recent, ..spec_example() };
    let joined = Some(Membership::Joined);
    lemma_first_told(heard(joined, Membership::Left, Hand::Other, true));
    lemma_first_told(heard(joined, Membership::Banned, Hand::Other, true));
    lemma_first_told(heard(joined, Membership::Left, Hand::Unknown, false));
    lemma_first_told(heard(joined, Membership::Banned, Hand::Unknown, false));
    lemma_first_told(heard(joined, Membership::Left, Hand::Other, false));
    lemma_first_told(heard(Some(Membership::Left), Membership::Banned, Hand::Other, false));
    lemma_first_told(heard(Some(Membership::Invited), Membership::Banned, Hand::Other, false));
    lemma_first_told(heard(Some(Membership::Knocked), Membership::Banned, Hand::Other, false));
}

/// What an empty list holds once a change is told.
proof fn lemma_first_told(heard: Heard)
    requires
        spec_put_out(heard) is Some,
    ensures
        spec_stepped(Seq::empty(), heard) == seq![spec_entry(heard, spec_put_out(heard)->Some_0)],
{
    let new = seq![spec_entry(heard, spec_put_out(heard)->Some_0)];
    lemma_without(Seq::empty(), heard.room);
    assert(new + spec_without(Seq::empty(), heard.room) =~= new);
}

/// IB-27 in values, a list of three rooms: a second removal from the last of
/// them stands first and alone; the way back in marks one entry seen and the
/// end of a ban one lifted; that of a room with no ban does nothing, nor does a
/// removal that the list has; and leaving by oneself, or a ban by another
/// account of the profile, takes one entry out.
pub proof fn lemma_ib27_in_values()
    ensures
        ({
            let of = |room: u64, event: u64, how: How|
                Removal { room, event, at: 500, how, seen: false, lifted: false };
            let list = seq![
                of(3, 30, How::Banned),
                of(5, 50, How::Ended),
                Removal { seen: true, ..of(7, 60, How::Removed) },
            ];
            let back = Heard { now: Membership::Joined, by: Hand::Own, ..spec_example() };
            let freed = Heard { before: Some(Membership::Banned), ..spec_example() };
            &&& spec_stepped(list, spec_example()) == seq![
                Removal { at: 1000, ..of(7, 70, How::Removed) },
                list[0],
                list[1],
            ]
            &&& spec_stepped(list, Heard { room: 5, ..back }) == seq![
                list[0],
                Removal { seen: true, ..list[1] },
                list[2],
            ]
            &&& spec_stepped(list, Heard { room: 3, ..freed }) == seq![
                Removal { lifted: true, ..list[0] },
                list[1],
                list[2],
            ]
            &&& spec_stepped(list, Heard { room: 3, now: Membership::Invited, ..freed }) == seq![
                Removal { lifted: true, ..list[0] },
                list[1],
                list[2],
            ]
            &&& spec_stepped(list, Heard { room: 3, now: Membership::Joined, ..freed }) == seq![
                Removal { lifted: true, seen: true, ..list[0] },
                list[1],
                list[2],
            ]
            &&& spec_stepped(list, freed) == list
            &&& spec_stepped(list, Heard { event: 60, ..spec_example() }) == list
            &&& spec_stepped(list, Heard { by: Hand::Own, ..spec_example() }) == seq![
                list[0],
                list[1],
            ]
            &&& spec_stepped(
                list,
                Heard { room: 5, now: Membership::Banned, by: Hand::Profile, ..spec_example() },
            ) == seq![list[0], list[2]]
            &&& spec_seen(list, 3) == seq![Removal { seen: true, ..list[0] }, list[1], list[2]]
            &&& spec_seen(list, 4) == list
        }),
{
    let of = |room: u64, event: u64, how: How|
        Removal { room, event, at: 500, how, seen: false, lifted: false };
    let list = seq![
        of(3, 30, How::Banned),
        of(5, 50, How::Ended),
        Removal { seen: true, ..of(7, 60, How::Removed) },
    ];
    let back = Heard { now: Membership::Joined, by: Hand::Own, ..spec_example() };
    let freed = Heard { before: Some(Membership::Banned), ..spec_example() };
    lemma_without_step(list, 7, 0);
    lemma_without_step(list, 7, 1);
    lemma_without_step(list, 7, 2);
    assert(list.take(3) =~= list);
    assert(spec_without(list.take(0), 7) =~= Seq::empty()) by {
        reveal(Seq::filter);
    }
    assert(spec_without(list, 7) =~= seq![list[0], list[1]]);
    let new = Removal { at: 1000, ..of(7, 70, How::Removed) };
    assert(seq![new] + spec_without(list, 7) =~= seq![new, list[0], list[1]]);
    assert(!spec_has(list, 7, 70));
    assert(list[2].room == 7 && list[2].event == 60);
    assert(spec_has(list, 7, 60));
    assert(spec_stepped(list, Heard { room: 5, ..back }) =~= seq![
        list[0],
        Removal { seen: true, ..list[1] },
        list[2],
    ]);
    assert(spec_stepped(list, Heard { room: 3, ..freed }) =~= seq![
        Removal { lifted: true, ..list[0] },
        list[1],
        list[2],
    ]);
    assert(spec_stepped(list, Heard { room: 3, now: Membership::Invited, ..freed }) =~= seq![
        Removal { lifted: true, ..list[0] },
        list[1],
        list[2],
    ]);
    assert(spec_stepped(list, Heard { room: 3, now: Membership::Joined, ..freed }) =~= seq![
        Removal { lifted: true, seen: true, ..list[0] },
        list[1],
        list[2],
    ]);
    assert(spec_stepped(list, freed) =~= list);
    assert(spec_seen(list, 3) =~= seq![Removal { seen: true, ..list[0] }, list[1], list[2]]);
    assert(spec_seen(list, 4) =~= list);
    lemma_without_step(list, 5, 0);
    lemma_without_step(list, 5, 1);
    lemma_without_step(list, 5, 2);
    assert(spec_without(list.take(0), 5) =~= Seq::empty()) by {
        reveal(Seq::filter);
    }
    assert(spec_without(list, 5) =~= seq![list[0], list[2]]);
}

/// IB-27 over time: a change that was heard is not told when it is heard again,
/// and what was told then changes nothing.
pub proof fn lemma_ib27_a_change_is_told_once(list: Seq<Removal>, heard: Heard)
    ensures
        !spec_told(spec_stepped(list, heard), heard),
        spec_told(list, heard) ==> spec_stepped(spec_stepped(list, heard), heard) == spec_stepped(
            list,
            heard,
        ),
{
    if spec_told(list, heard) {
        lemma_told_in_full(list, heard, spec_put_out(heard)->Some_0);
        let after = spec_stepped(list, heard);
        assert(after[0].room == heard.room && after[0].event == heard.event);
    }
}

/// IB-28, against IB-26 and IB-27: right after a change was told, a panel of
/// the room says it and no other, and offers to join again exactly after what
/// was no ban. Once the ban is lifted it offers that too, and nothing is told.
pub proof fn lemma_ib28_what_was_told_is_said(list: Seq<Removal>, heard: Heard, lift: Heard)
    requires
        spec_told(list, heard),
        lift.room == heard.room,
        lift.before == Some(Membership::Banned),
        lift.now is Left,
    ensures
        ({
            let after = spec_stepped(list, heard);
            let freed = spec_stepped(after, lift);
            &&& spec_notice(after, heard.room, Some(heard.now)) == Some(0usize)
            &&& after[0].event == heard.event && !after[0].seen
            &&& spec_rejoins(after[0]) <==> heard.now is Left
            &&& heard.now is Banned ==> !spec_told(after, lift) && spec_notice(
                freed,
                heard.room,
                Some(lift.now),
            ) == Some(0usize) && freed[0].event == heard.event && !freed[0].seen && spec_rejoins(
                freed[0],
            )
        }),
{
    lemma_told_in_full(list, heard, spec_put_out(heard)->Some_0);
    let after = spec_stepped(list, heard);
    let freed = spec_stepped(after, lift);
    assert(after[0].room == heard.room);
    assert(freed.len() == after.len());
    assert(freed[0].room == heard.room);
}

/// IB-28 in values: the room's first entry of two, for each membership.
pub proof fn lemma_ib28_in_values()
    ensures
        ({
            let of = |room: u64|
                Removal { room, event: 1, at: 1, how: How::Removed, seen: true, lifted: false };
            let list = seq![of(3), of(5), of(5)];
            &&& spec_notice(list, 5, None) == Some(1usize)
            &&& spec_notice(list, 5, Some(Membership::Left)) == Some(1usize)
            &&& spec_notice(list, 5, Some(Membership::Banned)) == Some(1usize)
            &&& spec_notice(list, 5, Some(Membership::Joined)) is None
            &&& spec_notice(list, 5, Some(Membership::Invited)) is None
            &&& spec_notice(list, 5, Some(Membership::Knocked)) is None
            &&& spec_notice(list, 4, None) is None
        }),
{
    reveal_with_fuel(spec_first, 4);
}

/// IB-29 in values: of the rooms 4, 8, 4, 6, 9 and 8, the homeserver names 6
/// and one the client does not have; and the minute at both of its ends, and
/// with a clock that was set back.
pub proof fn lemma_ib29_in_values()
    ensures
        spec_to_ask(seq![4u64, 8, 4, 6, 9, 8], seq![6u64, 2]) == seq![0usize, 1, 4],
        spec_check_due(None, 0),
        !spec_check_due(Some(5), 5),
        !spec_check_due(Some(5), 60_004),
        spec_check_due(Some(5), 60_005),
        spec_check_due(Some(5), 4),
{
    let held = seq![4u64, 8, 4, 6, 9, 8];
    let named = seq![6u64, 2];
    assert(named[0] == 6 && named[1] == 2);
    assert(held.take(2)[0] == 4);
    assert(held.take(5)[1] == 8);
    reveal_with_fuel(spec_unnamed, 7);
    assert(spec_unnamed(held, named, 6) =~= seq![0usize, 1, 4]);
}

/// One place more of `held` adds at most one place, and never takes one.
proof fn lemma_unnamed_grows(held: Seq<u64>, named: Seq<u64>, a: nat, b: nat)
    requires
        a <= b <= held.len(),
    ensures
        spec_unnamed(held, named, a).len() <= spec_unnamed(held, named, b).len(),
        spec_unnamed(held, named, b).take(spec_unnamed(held, named, a).len() as int)
            =~= spec_unnamed(held, named, a),
    decreases b,
{
    if a < b {
        lemma_unnamed_grows(held, named, a, (b - 1) as nat);
    }
}

/// What the places of the rooms not named are.
proof fn lemma_unnamed(held: Seq<u64>, named: Seq<u64>, n: nat)
    requires
        n <= held.len(),
        held.len() <= usize::MAX,
    ensures
        forall|k: int|
            0 <= k < spec_unnamed(held, named, n).len() ==> (#[trigger] spec_unnamed(
                held,
                named,
                n,
            )[k]) < n && !named.contains(held[spec_unnamed(held, named, n)[k] as int]),
        forall|j: int, k: int|
            0 <= j < k < spec_unnamed(held, named, n).len() ==> #[trigger] spec_unnamed(
                held,
                named,
                n,
            )[j] < #[trigger] spec_unnamed(held, named, n)[k] && held[spec_unnamed(
                held,
                named,
                n,
            )[j] as int] != held[spec_unnamed(held, named, n)[k] as int],
        forall|r: int|
            0 <= r < n && !named.contains(#[trigger] held[r]) ==> spec_is_asked(
                held,
                spec_unnamed(held, named, n),
                r,
            ),
    decreases n,
{
    if n > 0 {
        let less = (n - 1) as nat;
        lemma_unnamed(held, named, less);
        let before = spec_unnamed(held, named, less);
        let all = spec_unnamed(held, named, n);
        assert forall|j: int| 0 <= j < before.len() implies #[trigger] held[before[j] as int]
            == held.take(n - 1)[before[j] as int] by {}
        assert forall|r: int|
            0 <= r < n && !named.contains(#[trigger] held[r]) implies spec_is_asked(
            held,
            all,
            r,
        ) by {
            if r < less {
                let k = choose|k: int|
                    0 <= k < before.len() && #[trigger] before[k] <= r && held[before[k] as int]
                        == held[r];
                assert(all[k] == before[k]);
            } else if held.take(n - 1).contains(held[r]) {
                let q = choose|q: int| 0 <= q < n - 1 && #[trigger] held.take(n - 1)[q] == held[r];
                assert(held[q] == held[r]);
                assert(spec_is_asked(held, before, q));
                let k = choose|k: int|
                    0 <= k < before.len() && #[trigger] before[k] <= q && held[before[k] as int]
                        == held[q];
                assert(all[k] == before[k]);
            } else {
                assert(all[before.len() as int] == r);
            }
        }
    }
}

} // verus!
