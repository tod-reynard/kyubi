// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Rooms that several accounts of a profile are in: which of them fetches what is
//! older than the accounts' own following of the room and keeps it for the others,
//! what the others look up in its index, and since when nothing is missing for them
//! then (D895).
//!
//! Component 192 of [verification.md](../../../../docs/verification.md),
//! properties KR-1 to KR-13.
//!
//! Each account follows its rooms by its own syncs and fetches what these leave out.
//! Only the *bottom gap* of a room ([`bottom`]), all that is older than the account
//! has followed it, may be left to another one, and only where all members may read
//! all of the room ([`fetched_once`], [`leaves`]). Each account says what it wants of the room and
//! how far it has come ([`Stake`]), and finds in what all said its *keeper*, itself or
//! another ([`keeper`]). A search asks the own index first and the keeper's for what is
//! older than that can answer for ([`asks`], [`older_part`], [`takes`],
//! [`together`]).
use super::limits::cover_above;
#[cfg(verus_only)]
use super::limits::spec_cover_above;
use super::{Cover, Depth, GapAt};
use crate::message_index::Held;
use crate::message_search::Stretch;
#[cfg(verus_only)]
use crate::message_search::spec_within;
use vstd::prelude::*;

verus! {

/// How long an answer to a sync is under way at most: from when the homeserver makes it
/// until this computer notes that it came.
pub const TRANSIT_MS: u64 = 60_000;

/// KR-9. How long an account that is to run may take to say what it wants before
/// the others decide without it: ten minutes.
pub const HEARD_BY_MS: u64 = 600_000;

/// KR-10. How many failures in a row of one room's requests count as a homeserver
/// that doesn't give it.
pub const FAILURES: u32 = 5;

/// KR-10. How long a homeserver may answer nothing before another account does the
/// work: a day.
pub const SILENT_MS: u64 = 86_400_000;

/// KR-13. How many rooms more the room list asks for with each request.
pub const ROOMS_A_REQUEST: u64 = 100;

/// How far back an account wants a room fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// Nothing from before it followed the room.
    Nothing,
    /// The last so many days.
    Days(u32),
    /// Everything.
    All,
}

/// What an account of the profile says of a room that it is in.
pub struct Stake {
    /// The account's number, which no other has.
    pub acct: u128,
    /// How far back it wants the room.
    pub back: Back,
    /// After how many days it deletes messages; `None` for never.
    pub kept: Option<u32>,
    /// Whom it ignores, by numbers that all accounts of the profile share.
    pub ignored: Vec<u64>,
    /// Down to when the bottom gap was moved; 0 without one.
    pub oldest_ms: u64,
    /// Whether it can go on fetching the room ([`gives_more`]).
    pub able: bool,
    /// What [`fetched_once`] says, as far as this account knows.
    pub once: bool,
}

/// Who fetches what is below a room's bottom gap, for the account that asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    /// The account itself.
    Own,
    /// The account of this number.
    Other(u128),
    /// Not all have said what they want: nobody does it yet.
    Unknown,
}

/// KR-1. Whether `a` reaches back as far as `b` at least.
pub open spec fn spec_as_far(a: Back, b: Back) -> bool {
    match (a, b) {
        (_, Back::Nothing) => true,
        (Back::Days(a), Back::Days(b)) => a >= b,
        (Back::All, _) => true,
        _ => false,
    }
}

/// KR-1. Whether who deletes after `a` days keeps as long as who does after `b`.
pub open spec fn spec_as_long(a: Option<u32>, b: Option<u32>) -> bool {
    match (a, b) {
        (None, _) => true,
        (Some(a), Some(b)) => a >= b,
        (Some(_), None) => false,
    }
}

/// KR-1. Whether `a` can do the work of `b`: it is able to, wants all that `b` wants,
/// keeps it as long, and ignores nobody whom `b` doesn't.
pub open spec fn spec_does_for(a: Stake, b: Stake) -> bool {
    &&& a.able
    &&& spec_as_far(a.back, b.back)
    &&& spec_as_long(a.kept, b.kept)
    &&& forall|who: u64| #[trigger] a.ignored@.contains(who) ==> b.ignored@.contains(who)
}

/// KR-1. Whether `a` goes before `b` where both can do the work: it reaches further
/// back; or as far, and keeps longer; or as long, and ignores fewer; or as many, and
/// has come further; or as far, and has the lower number.
pub open spec fn spec_before(a: Stake, b: Stake) -> bool {
    if a.back != b.back {
        spec_as_far(a.back, b.back)
    } else if a.kept != b.kept {
        spec_as_long(a.kept, b.kept)
    } else if a.ignored@.len() != b.ignored@.len() {
        a.ignored@.len() < b.ignored@.len()
    } else if a.oldest_ms != b.oldest_ms {
        a.oldest_ms < b.oldest_ms
    } else {
        a.acct < b.acct
    }
}

/// KR-1. Whether the account at `at` is the first of those that can do the work of the
/// one at `own`, which is one of them where it is able to.
pub open spec fn spec_first(stakes: Seq<Stake>, own: int, at: int) -> bool {
    &&& 0 <= own < stakes.len()
    &&& 0 <= at < stakes.len()
    &&& spec_does_for(stakes[at], stakes[own])
    &&& forall|other: int|
        0 <= other < stakes.len() && spec_does_for(#[trigger] stakes[other], stakes[own])
            ==> !spec_before(stakes[other], stakes[at])
}

/// KR-5. Whether every account says that the room can be fetched once.
pub open spec fn spec_all_once(stakes: Seq<Stake>) -> bool {
    forall|at: int| 0 <= at < stakes.len() ==> (#[trigger] stakes[at]).once
}

/// KR-7. Whether a cover says that a message of the moment `time` is not missing.
pub open spec fn spec_covered(cover: Cover, time: u64) -> bool {
    match cover {
        Cover::Whole => true,
        Cover::Since(moment) => time > moment,
    }
}

/// KR-7. Whether the keeper's index goes on where the own one ends: `until_ms` is up
/// to when it took in all that was sent.
pub open spec fn spec_goes_on(own: Cover, until_ms: u64) -> bool {
    match own {
        Cover::Whole => true,
        Cover::Since(moment) => moment <= until_ms,
    }
}

/// Says whether a room can be fetched once, as far as one account knows: `encrypted`
/// says that it is encrypted now; `open` that its history is known to be readable by
/// every member or by everybody now; and `closed` that the account has ever seen that
/// it was once otherwise.
///
/// KR-5: exactly an unencrypted room whose whole known history is open. In any
/// other the accounts may not read the same, for want of a key or of the right to.
/// KR-8: the function has no precondition and never panics.
pub fn fetched_once(encrypted: bool, open: bool, closed: bool) -> (once: bool)
    ensures
        once <==> !encrypted && open && !closed,
{
    !encrypted && open && !closed
}

/// Says how far back an account wants a room fetched: `depth` is its `messages.search.history`,
/// after what the user cancelled.
///
/// KR-2: nothing for *only what arrives*, `off` and never chosen. KR-8: the function
/// has no precondition and never panics.
pub fn back(depth: Option<Depth>) -> (back: Back)
    ensures
        back is All <==> depth == Some(Depth::Everything),
        forall|days: u32| back == Back::Days(days) <==> depth == Some(Depth::Days(days)),
        back is Nothing <==> depth is None || depth == Some(Depth::Off) || depth == Some(
            Depth::Arriving,
        ),
{
    match depth {
        None | Some(Depth::Off | Depth::Arriving) => Back::Nothing,
        Some(Depth::Days(days)) => Back::Days(days),
        Some(Depth::Everything) => Back::All,
    }
}

/// Says which of a room's open gaps has all below it that is older than the account has
/// followed the room. `created` says that the room's creation is noted in a line of its
/// index, and `gaps` is every open gap on record.
///
/// KR-11: the gap of the lowest line, and none once the creation is there; all others
/// are left by syncs, and each account closes its own. KR-8: the function has no
/// precondition and never panics.
pub fn bottom(created: bool, gaps: &[GapAt]) -> (gap: Option<GapAt>)
    ensures
        gap is None <==> created || gaps@.len() == 0,
        gap matches Some(gap) ==> gaps@.contains(gap) && forall|at: int|
            0 <= at < gaps@.len() ==> gap.line <= (#[trigger] gaps@[at]).line,
{
    if created {
        return None;
    }
    let mut lowest: Option<GapAt> = None;
    let mut at = 0;
    while at < gaps.len()
        invariant
            at <= gaps@.len(),
            lowest is None <==> at == 0,
            lowest matches Some(lowest) ==> gaps@.contains(lowest) && forall|i: int|
                0 <= i < at ==> lowest.line <= (#[trigger] gaps@[i]).line,
        decreases gaps@.len() - at,
    {
        let gap = gaps[at];
        assert(gaps@.contains(gap));
        lowest =
        match lowest {
            Some(lowest) if lowest.line <= gap.line => Some(lowest),
            _ => Some(gap),
        };
        at += 1;
    }
    lowest
}

/// Says whether an account can go on fetching a room: `refused` says that its homeserver
/// refuses it the room; `ended` that it gives nothing more below the bottom gap;
/// `failures` how many requests for the room failed in a row; and `silent_ms` for how
/// long it has answered nothing at all, or since when the account runs.
///
/// KR-10: until it is refused or at the end, five requests failed, or a day went by
/// without an answer. KR-8: the function has no precondition and never panics.
pub fn gives_more(refused: bool, ended: bool, failures: u32, silent_ms: u64) -> (able: bool)
    ensures
        able <==> !refused && !ended && failures < 5 && silent_ms < 86_400_000,
{
    !refused && !ended && failures < FAILURES && silent_ms < SILENT_MS
}

/// Says who fetches what is below a room's bottom gap, for the account whose stake is
/// `stakes[own]`; `stakes` is what each account of the profile that is in the room has
/// said. `silent` says that an account that is to run has not said anything yet, and
/// `waited_ms` how long the one that asks has been running.
///
/// - KR-1: the first of those that can do its work, which it is itself, perhaps. Where
///   none can, itself.
/// - KR-5: where one of them says that the room can't be fetched once, each for itself.
/// - KR-9: nobody, before all have said something or ten minutes went by.
/// - KR-8: the function has no precondition and never panics.
pub fn keeper(stakes: &[Stake], own: usize, silent: bool, waited_ms: u64) -> (keeper: Keeper)
    ensures
        own >= stakes@.len() || !spec_all_once(stakes@) ==> keeper is Own,
        own < stakes@.len() && spec_all_once(stakes@) ==> {
            &&& keeper is Unknown <==> silent && waited_ms < 600_000
            &&& !(silent && waited_ms < 600_000) ==> {
                &&& (forall|at: int|
                    0 <= at < stakes@.len() ==> !spec_does_for(
                        #[trigger] stakes@[at],
                        stakes@[own as int],
                    )) ==> keeper is Own
                &&& (exists|at: int|
                    0 <= at < stakes@.len() && spec_does_for(
                        #[trigger] stakes@[at],
                        stakes@[own as int],
                    )) ==> exists|at: int| #[trigger]
                    spec_first(stakes@, own as int, at) && keeper == (if stakes@[at].acct
                        == stakes@[own as int].acct {
                        Keeper::Own
                    } else {
                        Keeper::Other(stakes@[at].acct)
                    })
            }
        },
{
    if own >= stakes.len() || !all_once(stakes) {
        return Keeper::Own;
    }
    if silent && waited_ms < HEARD_BY_MS {
        return Keeper::Unknown;
    }
    let mut first: Option<usize> = None;
    let mut at = 0;
    while at < stakes.len()
        invariant
            at <= stakes@.len(),
            own < stakes@.len(),
            first is None ==> forall|i: int|
                0 <= i < at ==> !spec_does_for(#[trigger] stakes@[i], stakes@[own as int]),
            first matches Some(first) ==> {
                &&& first < at
                &&& spec_does_for(stakes@[first as int], stakes@[own as int])
                &&& forall|i: int|
                    0 <= i < at && spec_does_for(#[trigger] stakes@[i], stakes@[own as int])
                        ==> !spec_before(stakes@[i], stakes@[first as int])
            },
        decreases stakes@.len() - at,
    {
        if does_for(&stakes[at], &stakes[own]) {
            let goes = match first {
                Some(first) => before(&stakes[at], &stakes[first]),
                None => true,
            };
            if goes {
                first = Some(at);
            }
        }
        at += 1;
    }
    match first {
        Some(first) => {
            assert(spec_first(stakes@, own as int, first as int));
            if stakes[first].acct == stakes[own].acct {
                Keeper::Own
            } else {
                Keeper::Other(stakes[first].acct)
            }
        },
        None => Keeper::Own,
    }
}

/// Says whether an account leaves the gap `gap` of a room to another one: `keeper` is
/// what [`keeper`] says for it, `lowest` what [`bottom`] says, and `since_ms` since when
/// what arrives in the room counts for it.
///
/// KR-11: only the bottom gap, only where it isn't its own keeper, and only once that
/// gap has all below it from before `since_ms`: what its syncs left out since then the
/// account fetches itself, also where that lies in the bottom gap. KR-8: the function
/// has no precondition and never panics.
pub fn leaves(keeper: Keeper, gap: GapAt, lowest: Option<GapAt>, since_ms: u64) -> (left: bool)
    ensures
        left <==> !(keeper is Own) && lowest == Some(gap) && gap.reached_ms <= since_ms,
{
    match (keeper, lowest) {
        (Keeper::Own, _) | (_, None) => false,
        (_, Some(lowest)) => lowest.line == gap.line && lowest.reached_ms == gap.reached_ms
            && gap.reached_ms <= since_ms,
    }
}

/// Says whether the room list has asked for all of an account's rooms since it began or
/// went on: `answers` is how many answers came since the first ones, which are for a few
/// rooms, and `rooms` how many rooms the account has.
///
/// KR-13: each answer is for 100 rooms more than the one before, and one is to spare.
/// Before that, what was sent in a room meanwhile may not have been heard of. KR-8: the
/// function has no precondition and never panics.
pub fn all_heard(answers: u32, rooms: u64) -> (all: bool)
    ensures
        all <==> rooms + 100 <= answers * 100,
{
    match rooms.checked_add(ROOMS_A_REQUEST) {
        Some(wanted) => wanted <= u64::from(answers) * ROOMS_A_REQUEST,
        None => false,
    }
}

/// Says whose index a search asks beside the own one, for a room: `joined` says that
/// the searching account is in it now, `kept` that its own index keeps the room at all,
/// and `keeper` what [`keeper`] says for it.
///
/// KR-12: only in a room that it is in and keeps, and only another's that is known.
/// KR-8: the function has no precondition and never panics.
pub fn asks(joined: bool, kept: bool, keeper: Keeper) -> (other: Option<u128>)
    ensures
        forall|acct: u128| other == Some(acct) <==> joined && kept && keeper == Keeper::Other(acct),
{
    match keeper {
        Keeper::Other(acct) if joined && kept => Some(acct),
        _ => None,
    }
}

/// Says what of a stretch is looked up in the keeper's index: `own` is since when the
/// searching account's own index misses nothing of the room, and `cut_ms` before when it
/// deletes messages for their age. `None` where there is nothing to ask for.
///
/// KR-6: exactly the moments of the stretch that the own index is not whole for, but
/// for those that the account would have deleted. KR-8: the function has no
/// precondition and never panics.
pub fn older_part(stretch: Stretch, own: Cover, cut_ms: u64) -> (older: Option<Stretch>)
    ensures
        older is None ==> forall|time: u64|
            #![trigger spec_within(time, stretch)]
            spec_within(time, stretch) && time >= cut_ms ==> spec_covered(own, time),
        older matches Some(older) ==> forall|time: u64|
            #![trigger spec_within(time, older)]
            spec_within(time, older) <==> spec_within(time, stretch) && time >= cut_ms
                && !spec_covered(own, time),
        // It is asked only where there is a moment to ask for.
        older matches Some(older) ==> exists|time: u64| spec_within(time, older),
        own is Whole ==> older is None,
{
    let Cover::Since(moment) = own else {
        return None;
    };
    let from = match stretch.from {
        Some(from) if from > cut_ms => from,
        _ => cut_ms,
    };
    let until = match stretch.until {
        // The own index is whole for what is later than the moment.
        Some(until) if until <= moment => Some(until),
        _ => moment.checked_add(1),
    };
    match until {
        Some(until) if until <= from => None,
        _ => {
            let older = Stretch { from: Some(from), until };
            assert(spec_within(from, older));
            Some(older)
        },
    }
}

/// Says whether a message that the keeper's index found is shown: `held` is what the
/// searching account's own index holds of it now, `since` that it has it only since it
/// was looked through itself, `edited` that it knows of an edit, or that an edit was
/// deleted, where the keeper's doesn't, and `encrypted` that the message or an edit of
/// it was sent encrypted.
///
/// KR-6: only one of which it held nothing when it was looked through. What it had then
/// it found itself, or has as another text; what it knows to be deleted or changed is
/// not brought back by a keeper that has not heard of it; and what is encrypted is not
/// read with the keeper's key. KR-8: the function has no precondition and never panics.
pub fn takes(held: Held, since: bool, edited: bool, encrypted: bool) -> (shown: bool)
    ensures
        shown <==> (held is Nothing || held is Read && since) && !edited && !encrypted,
        held is Gone || held is Unreadable || held is Read && !since ==> !shown,
{
    let had = match held {
        Held::Nothing => false,
        Held::Read => !since,
        Held::Unreadable | Held::Gone => true,
    };
    !had && !edited && !encrypted
}

/// Says up to when an index has taken in all that was sent in a room: `lacks` says that
/// something came that it could not take in, `synced_ms` is when a sync last brought
/// something of the room, `heard_ms` when the room list had last heard of every room, both
/// by this computer's clock as the answer came, and `transit_ms` how long an answer is
/// under way at most.
///
/// KR-7: up to the later of the two, less what an answer takes, for it can lack what was
/// sent after the homeserver made it; and not at all while something is missing that is
/// not on record. KR-8: the function has no precondition and never panics.
pub fn heard_until(lacks: bool, synced_ms: u64, heard_ms: u64, transit_ms: u64) -> (until: u64)
    ensures
        lacks ==> until == 0,
        !lacks ==> until + transit_ms == synced_ms || until + transit_ms == heard_ms || until == 0,
        !lacks && synced_ms >= transit_ms ==> until + transit_ms >= synced_ms,
        !lacks && heard_ms >= transit_ms ==> until + transit_ms >= heard_ms,
{
    if lacks {
        0
    } else if synced_ms >= heard_ms {
        synced_ms.saturating_sub(transit_ms)
    } else {
        heard_ms.saturating_sub(transit_ms)
    }
}

/// Says since when nothing of a room is missing for an account whose own index is
/// whole since `own` and deletes for its age what is before `cut_ms`, and that asks a
/// keeper's that is whole since `keeper` for all that was sent until `until_ms`.
///
/// KR-7: the earlier of the two where the keeper's goes on where the own one ends, and
/// no earlier than the cut; the own one's else. KR-8: the function has no precondition
/// and never panics.
pub fn together(own: Cover, keeper: Cover, until_ms: u64, cut_ms: u64) -> (cover: Cover)
    ensures
        !spec_goes_on(own, until_ms) ==> cover == own,
        spec_goes_on(own, until_ms) ==> forall|time: u64| #[trigger]
            spec_covered(cover, time) <==> spec_covered(own, time) || spec_covered(
                spec_cover_above(keeper, cut_ms),
                time,
            ),
        cover is Whole <==> own is Whole || spec_goes_on(own, until_ms) && keeper is Whole && cut_ms
            == 0,
{
    let Cover::Since(moment) = own else {
        return own;
    };
    if moment > until_ms {
        return own;
    }
    match cover_above(keeper, cut_ms) {
        Cover::Since(since) => if since <= moment {
            Cover::Since(since)
        } else {
            own
        },
        Cover::Whole => Cover::Whole,
    }
}

fn all_once(stakes: &[Stake]) -> (all: bool)
    ensures
        all == spec_all_once(stakes@),
{
    let mut at = 0;
    while at < stakes.len()
        invariant
            at <= stakes@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] stakes@[i]).once,
        decreases stakes@.len() - at,
    {
        if !stakes[at].once {
            return false;
        }
        at += 1;
    }
    true
}

fn does_for(a: &Stake, b: &Stake) -> (does: bool)
    ensures
        does == spec_does_for(*a, *b),
{
    let far = match (a.back, b.back) {
        (_, Back::Nothing) | (Back::All, _) => true,
        (Back::Days(a), Back::Days(b)) => a >= b,
        _ => false,
    };
    a.able && far && as_long(a.kept, b.kept) && no_other(&a.ignored, &b.ignored)
}

fn as_long(a: Option<u32>, b: Option<u32>) -> (long: bool)
    ensures
        long == spec_as_long(a, b),
{
    match (a, b) {
        (None, _) => true,
        (Some(a), Some(b)) => a >= b,
        (Some(_), None) => false,
    }
}

/// Whether `all` has everybody of `some`.
fn no_other(some: &[u64], all: &[u64]) -> (none: bool)
    ensures
        none <==> forall|who: u64| #[trigger] some@.contains(who) ==> all@.contains(who),
{
    let mut at = 0;
    while at < some.len()
        invariant
            at <= some@.len(),
            forall|i: int| 0 <= i < at ==> all@.contains(#[trigger] some@[i]),
        decreases some@.len() - at,
    {
        let mut there = 0;
        while there < all.len() && all[there] != some[at]
            invariant
                at < some@.len(),
                there <= all@.len(),
                forall|i: int| 0 <= i < there ==> all@[i] != some@[at as int],
            decreases all@.len() - there,
        {
            there += 1;
        }
        if there == all.len() {
            assert(some@.contains(some@[at as int]));
            return false;
        }
        assert(all@[there as int] == some@[at as int]);
        at += 1;
    }
    true
}

fn before(a: &Stake, b: &Stake) -> (goes: bool)
    ensures
        goes == spec_before(*a, *b),
{
    match (a.back, b.back) {
        (Back::All, Back::All) | (Back::Nothing, Back::Nothing) => {},
        (Back::Days(a), Back::Days(b)) => if a != b {
            return a > b;
        },
        (Back::All, _) | (_, Back::Nothing) => return true,
        _ => return false,
    }
    match (a.kept, b.kept) {
        (None, None) => {},
        (Some(a), Some(b)) => if a != b {
            return a > b;
        },
        (None, Some(_)) => return true,
        (Some(_), None) => return false,
    }
    if a.ignored.len() != b.ignored.len() {
        a.ignored.len() < b.ignored.len()
    } else if a.oldest_ms != b.oldest_ms {
        a.oldest_ms < b.oldest_ms
    } else {
        a.acct < b.acct
    }
}

/// KR-3. Whoever does the work of another does its own too: where an account leaves a
/// room to a second one, that leaves it to no third, by the same stakes.
pub proof fn lemma_kr3_the_keeper_does_it(stakes: Seq<Stake>, own: int, at: int)
    requires
        spec_first(stakes, own, at),
    ensures
        spec_first(stakes, at, at),
{
}

/// KR-3. The order in which the stakes are read makes no difference: the same account
/// finds the same keeper in the same stakes.
pub proof fn lemma_kr3_the_order_is_nothing(
    a: Seq<Stake>,
    b: Seq<Stake>,
    own_a: int,
    own_b: int,
    at_a: int,
    at_b: int,
)
    requires
        a.to_set() == b.to_set(),
        a[own_a] == b[own_b],
        spec_first(a, own_a, at_a),
        spec_first(b, own_b, at_b),
    ensures
        a[at_a].acct == b[at_b].acct,
{
    assert(a.to_set().contains(a[at_a]) && b.to_set().contains(b[at_b]));
    let in_b = choose|i: int| 0 <= i < b.len() && b[i] == a[at_a];
    let in_a = choose|i: int| 0 <= i < a.len() && a[i] == b[at_b];
    assert(b.contains(a[at_a]) && a.contains(b[at_b]));
    assert(!spec_before(b[in_b], b[at_b]));
    assert(!spec_before(a[in_a], a[at_a]));
}

/// KR-3. What the keeper has fetched since does not take the room from it: with a bottom
/// gap further down than when it was chosen it is still the keeper, while the others
/// stay as they were.
pub proof fn lemma_kr3_the_keeper_stays(stakes: Seq<Stake>, own: int, at: int, oldest_ms: u64)
    requires
        spec_first(stakes, own, at),
        oldest_ms <= stakes[at].oldest_ms,
    ensures
        spec_first(stakes.update(at, Stake { oldest_ms, ..stakes[at] }), own, at),
{
}

/// KR-4. Nobody goes short: a message that the account would fetch at `now_ms` the
/// keeper fetches too, and one that it would still have at `later_ms` the keeper has.
pub proof fn lemma_kr4_nobody_goes_short(
    stakes: Seq<Stake>,
    own: int,
    at: int,
    now_ms: u64,
    later_ms: u64,
    time: u64,
)
    requires
        spec_first(stakes, own, at),
    ensures
        stakes[own].back is All ==> stakes[at].back is All,
        stakes[own].back matches Back::Days(days) ==> time + days * 86_400_000 >= now_ms ==> (
        match stakes[at].back {
            Back::Nothing => false,
            Back::Days(days) => time + days * 86_400_000 >= now_ms,
            Back::All => true,
        }),
        stakes[at].kept matches Some(days) ==> time + days * 86_400_000 < later_ms ==> (
        stakes[own].kept matches Some(days) && time + days * 86_400_000 < later_ms),
        forall|who: u64|
            stakes[at].ignored@.contains(who) ==> #[trigger] stakes[own].ignored@.contains(who),
{
}

/// KR-7. The claim is true: a moment that it counts in is one that the own index is
/// whole for, or one that the keeper's is, that it was asked for, and that lies before
/// its latest sync.
pub proof fn lemma_kr7_the_claim_is_true(
    own: Cover,
    keeper: Cover,
    until_ms: u64,
    cut_ms: u64,
    claimed: Cover,
    stretch: Stretch,
    older: Option<Stretch>,
    time: u64,
)
    requires
        !spec_goes_on(own, until_ms) ==> claimed == own,
        spec_goes_on(own, until_ms) ==> forall|time: u64| #[trigger]
            spec_covered(claimed, time) <==> spec_covered(own, time) || spec_covered(
                spec_cover_above(keeper, cut_ms),
                time,
            ),
        older is None ==> forall|time: u64|
            #![trigger spec_within(time, stretch)]
            spec_within(time, stretch) && time >= cut_ms ==> spec_covered(own, time),
        older matches Some(older) ==> forall|time: u64|
            #![trigger spec_within(time, older)]
            spec_within(time, older) <==> spec_within(time, stretch) && time >= cut_ms
                && !spec_covered(own, time),
        spec_within(time, stretch),
        spec_covered(claimed, time),
    ensures
        spec_covered(own, time) || {
            &&& spec_covered(keeper, time)
            &&& time <= until_ms
            &&& older is Some
            &&& spec_within(time, older->Some_0)
        },
{
    if !spec_covered(own, time) {
        assert(spec_covered(spec_cover_above(keeper, cut_ms), time));
        assert(spec_within(time, stretch) && time >= cut_ms);
        match older {
            Some(older) => assert(spec_within(time, older)),
            None => {},
        }
    }
}

/// KR-1 and KR-5 in values. Of two that want everything and keep it, the one that has
/// come further does it for both, and for one that wants a year, though this has come
/// further. One that keeps for ever is not served by one that deletes after a year, nor
/// one that ignores nobody by one that ignores somebody. A refused one is served.
pub proof fn lemma_kr1_accounts_in_values(nobody: Vec<u64>, somebody: Vec<u64>)
    requires
        nobody@ == Seq::<u64>::empty(),
        somebody@ == seq![7u64],
    ensures
        ({
            let all = Stake {
                acct: 1,
                back: Back::All,
                kept: None,
                ignored: nobody,
                oldest_ms: 900,
                able: true,
                once: true,
            };
            let further = Stake { acct: 2, oldest_ms: 500, ..all };
            let year = Stake { acct: 3, back: Back::Days(365), oldest_ms: 0, ..all };
            let forgets = Stake { acct: 4, kept: Some(365), oldest_ms: 0, ..all };
            let ignores = Stake { acct: 5, ignored: somebody, oldest_ms: 0, ..all };
            let refused = Stake { acct: 6, able: false, oldest_ms: 0, ..all };
            let stakes = seq![all, further, year, forgets, ignores, refused];
            &&& forall|own: int| 0 <= own < 6 ==> #[trigger] spec_first(stakes, own, 1)
            &&& !spec_does_for(year, all)
            &&& !spec_does_for(forgets, all)
            &&& !spec_does_for(ignores, all)
            &&& !spec_does_for(refused, refused)
        }),
{
    let all = Stake {
        acct: 1,
        back: Back::All,
        kept: None,
        ignored: nobody,
        oldest_ms: 900,
        able: true,
        once: true,
    };
    let further = Stake { acct: 2, oldest_ms: 500, ..all };
    let year = Stake { acct: 3, back: Back::Days(365), oldest_ms: 0, ..all };
    let forgets = Stake { acct: 4, kept: Some(365), oldest_ms: 0, ..all };
    let ignores = Stake { acct: 5, ignored: somebody, oldest_ms: 0, ..all };
    let refused = Stake { acct: 6, able: false, oldest_ms: 0, ..all };
    let stakes = seq![all, further, year, forgets, ignores, refused];
    assert(somebody@[0] == 7);
    assert(somebody@.contains(7) && !nobody@.contains(7));
    assert(ignores.ignored@.contains(7) && !all.ignored@.contains(7));
    assert(!spec_does_for(ignores, all));
    assert forall|own: int| 0 <= own < 6 implies #[trigger] spec_first(stakes, own, 1) by {
        assert forall|other: int|
            0 <= other < stakes.len() && spec_does_for(
                #[trigger] stakes[other],
                stakes[own],
            ) implies !spec_before(stakes[other], stakes[1]) by {
            assert(other == 0 || other == 1 || other == 2 || other == 3 || other == 4 || other
                == 5);
        }
        assert(own == 0 || own == 1 || own == 2 || own == 3 || own == 4 || own == 5);
    }
}

} // verus!
