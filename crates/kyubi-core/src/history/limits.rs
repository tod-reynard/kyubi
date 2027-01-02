// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Letting go of old messages: what the message index deletes because of its age
//! or to make room, how far back is still fetched then, and what may be claimed
//! of a room whose old messages were deleted (D894).
//!
//! Component 191 of [verification.md](../../../../docs/verification.md),
//! properties HL-1 to HL-10.
//!
//! Each room has a *cut*, a moment on record: what is older was let go of, and
//! nothing says any more what it was. It stands beside the [`super::Record`] of the
//! room's gaps, which is left as it is. [`cut_by_age`] and [`cut_to_fit`] say
//! where the cut is to be, [`limit`] what the index does about it, and
//! [`floor_above`] and [`cover_above`] what the cut changes of the fetching and of
//! the claim. [`shrink_to`] shares the space of a profile among its accounts.
use super::{Cover, DAY_MS, Floor, Happening, MONTH_MS, Room};
#[cfg(verus_only)]
use super::{
    GapAt, lemma_hf1_nothing_is_missing_unnoticed, lemma_hf2_the_claim_is_true, spec_above,
    spec_can, spec_can_run, spec_clock_right, spec_clock_right_run, spec_covers, spec_due,
    spec_followed, spec_in_order, spec_missing, spec_on_record, spec_run, spec_step,
};
use vstd::prelude::*;

verus! {

/// The messages of one day in an account's index.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Day {
    /// When the day begins, in milliseconds.
    pub since_ms: u64,
    /// How many there are.
    pub messages: u64,
}

/// The cut that an account makes to keep to its space, for all its rooms.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceCut {
    /// The moment; 0 for none.
    pub cut_ms: u64,
    /// What `messages.search.max_disk` allowed when it was made.
    pub limit: u64,
}

/// What the index does so that a room's cut is where it is to be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// Nothing: the cut stays.
    Stays,
    /// The cut moves on, and what is older is deleted.
    Moves,
    /// Older messages are wanted again: the room is followed anew, with the
    /// earlier cut, and fetched from its newest messages down.
    Anew,
}

/// HL-1. The cut of an age: so many days ago; 0 for none.
pub open spec fn spec_cut_by_age(days: Option<u32>, now_ms: u64) -> u64 {
    match days {
        Some(days) if days * DAY_MS <= now_ms => (now_ms - days * DAY_MS) as u64,
        _ => 0,
    }
}

/// HL-2. Whether messages from before `moment` are to be fetched.
pub closed spec fn spec_goes_below(floor: Floor, moment: u64) -> bool {
    match floor {
        Floor::Nothing => false,
        Floor::Since(since) => since < moment,
        Floor::All => true,
    }
}

/// HL-2. What becomes of a cut.
pub closed spec fn spec_limit(was_ms: u64, wanted_ms: u64, floor: Floor) -> Limit {
    if wanted_ms > was_ms {
        Limit::Moves
    } else if was_ms - wanted_ms > MONTH_MS && spec_goes_below(floor, was_ms) {
        Limit::Anew
    } else {
        Limit::Stays
    }
}

/// HL-2. The cut for the space after a look at it. `fit` is where it would have to
/// be, if the account has to give way.
pub closed spec fn spec_space_cut(was: SpaceCut, limit: u64, fit: Option<u64>) -> SpaceCut {
    let stood: u64 = if limit > was.limit {
        0
    } else {
        was.cut_ms
    };
    match fit {
        Some(fit) if fit > stood => SpaceCut { cut_ms: fit, limit },
        _ => if limit > was.limit {
            SpaceCut { cut_ms: 0, limit }
        } else {
            was
        },
    }
}

/// HL-3. Down to where a room with a cut is fetched.
pub open spec fn spec_floor_above(floor: Floor, cut_ms: u64) -> Floor {
    match floor {
        Floor::Nothing => Floor::Nothing,
        Floor::Since(since) => Floor::Since(
            if since >= cut_ms {
                since
            } else {
                cut_ms
            },
        ),
        Floor::All => if cut_ms == 0 {
            Floor::All
        } else {
            Floor::Since(cut_ms)
        },
    }
}

/// HL-4. What may be claimed of a room with a cut.
pub open spec fn spec_cover_above(cover: Cover, cut_ms: u64) -> Cover {
    match cover {
        Cover::Whole => if cut_ms == 0 {
            Cover::Whole
        } else {
            Cover::Since(cut_ms)
        },
        Cover::Since(since) => Cover::Since(
            if since >= cut_ms {
                since
            } else {
                cut_ms
            },
        ),
    }
}

/// HL-5. What indexes of these sizes take once none is larger than `level`.
pub open spec fn spec_levelled(sizes: Seq<u64>, level: int) -> int
    decreases sizes.len(),
{
    if sizes.len() == 0 {
        0
    } else {
        spec_levelled(sizes.drop_last(), level) + if sizes.last() <= level {
            sizes.last() as int
        } else {
            level
        }
    }
}

/// HL-5. What indexes of these sizes take.
pub open spec fn spec_total(sizes: Seq<u64>) -> int
    decreases sizes.len(),
{
    if sizes.len() == 0 {
        0
    } else {
        spec_total(sizes.drop_last()) + sizes.last()
    }
}

/// HL-5. Whether `level` is the largest size that every index may have so that
/// they take no more than `limit` together.
pub open spec fn spec_level(sizes: Seq<u64>, limit: u64, level: int) -> bool {
    spec_levelled(sizes, level) <= limit < spec_levelled(sizes, level + 1)
}

/// HL-5. The size an index is brought down to below the level: a twentieth less.
pub open spec fn spec_below(level: int) -> int {
    level - level / 20
}

/// HL-6. How many messages the days from the one at `at` on have.
pub open spec fn spec_from(days: Seq<Day>, at: int) -> int
    decreases days.len() - at,
{
    if at < 0 || at >= days.len() {
        0
    } else {
        days[at].messages + spec_from(days, at + 1)
    }
}

/// HL-6. Whether the cut goes to the beginning of the day at `at`: the messages
/// from there on are few enough, or it is the newest day, which always stays; and
/// with those of the day before they would be too many.
pub open spec fn spec_fits_from(days: Seq<Day>, most: u64, at: int) -> bool {
    &&& 0 <= at < days.len()
    &&& spec_from(days, at) <= most || at == days.len() - 1
    &&& at > 0 ==> spec_from(days, at - 1) > most
}

/// HL-7. A room whose old messages may be let go of.
pub ghost struct Limited {
    /// The room as [component 187](super) has it. What it says is held did come
    /// to the index.
    pub room: Room,
    /// The cut.
    pub cut_ms: u64,
    /// Which of the events that came were deleted again. One that is brought
    /// once more is still counted here, so the index may have more than is said.
    pub gone: spec_fn(int) -> bool,
    /// The place of the message that an event belongs to: an edit's is that of the
    /// message it changes, any other's its own.
    pub of: spec_fn(int) -> int,
}

/// HL-7. What can happen to it.
pub ghost enum Limiting {
    /// What can happen to any room.
    Goes(Happening),
    /// The cut moves to `cut_ms` or stays there, and those of the older events
    /// that `which` names are deleted.
    Moves {
        /// The new cut.
        cut_ms: u64,
        /// The events that are deleted.
        which: spec_fn(int) -> bool,
    },
    /// The room is followed anew, with an earlier cut. What the index has of it
    /// is in no line any more.
    Anew {
        /// The new cut.
        cut_ms: u64,
        /// The clock.
        now_ms: u64,
    },
}

/// HL-7. A room that is followed from now on, of which nothing was deleted.
pub open spec fn spec_limited(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    of: spec_fn(int) -> int,
) -> Limited {
    Limited { room: spec_followed(times, seen, now_ms), cut_ms: 0, gone: |place: int| false, of }
}

/// HL-7. Whether an event is older than a moment: by its own time, or by that of the
/// message it belongs to.
pub open spec fn spec_older(limited: Limited, moment: u64, place: int) -> bool {
    let times = limited.room.times;
    let of = (limited.of)(place);
    ||| 0 <= place < times.len() && times[place] < moment
    ||| 0 <= of < times.len() && times[of] < moment
}

/// HL-7. Whether a step can follow. A cut only moves on; and what is deleted is
/// older than it.
pub open spec fn spec_limiting_can(limited: Limited, step: Limiting) -> bool {
    match step {
        Limiting::Goes(happening) => spec_can(limited.room, happening),
        Limiting::Moves { cut_ms, which } => {
            &&& cut_ms >= limited.cut_ms
            &&& forall|place: int| #[trigger] which(place) ==> spec_older(limited, cut_ms, place)
        },
        Limiting::Anew { .. } => true,
    }
}

/// HL-7. The room after one more step.
pub open spec fn spec_limiting_step(limited: Limited, step: Limiting) -> Limited {
    match step {
        Limiting::Goes(happening) => Limited {
            room: spec_step(limited.room, happening),
            ..limited
        },
        Limiting::Moves { cut_ms, which } => Limited {
            cut_ms,
            gone: |place: int| (limited.gone)(place) || which(place),
            ..limited
        },
        Limiting::Anew { cut_ms, now_ms } => Limited {
            room: spec_followed(limited.room.times, limited.room.seen, now_ms),
            cut_ms,
            gone: |place: int| false,
            ..limited
        },
    }
}

/// HL-7. The room after a run of steps.
pub open spec fn spec_limiting_run(start: Limited, steps: Seq<Limiting>) -> Limited
    decreases steps.len(),
{
    if steps.len() == 0 {
        start
    } else {
        spec_limiting_step(spec_limiting_run(start, steps.drop_last()), steps.last())
    }
}

/// HL-7. Whether a run of steps can happen.
pub open spec fn spec_limiting_can_run(start: Limited, steps: Seq<Limiting>) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> spec_limiting_can_run(start, steps.drop_last()) && spec_limiting_can(
        spec_limiting_run(start, steps.drop_last()),
        steps.last(),
    )
}

/// HL-7. Whether an event is missing: it is due, and it never came to the index in
/// line, or was deleted.
pub open spec fn spec_not_there(limited: Limited, place: int) -> bool {
    spec_due(limited.room, place) && (!(limited.room.held)(place) || (limited.gone)(place))
}

/// HL-8. Whether the clock was right all through a run, and the events' times
/// were in order.
pub open spec fn spec_limiting_clock_right(start: Limited, steps: Seq<Limiting>) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> spec_limiting_clock_right(start, steps.drop_last()) && {
        let room = spec_limiting_run(start, steps.drop_last()).room;
        match steps.last() {
            Limiting::Goes(happening) => spec_clock_right(room, happening),
            Limiting::Moves { .. } => true,
            Limiting::Anew { now_ms, .. } => forall|place: int|
                0 <= place < room.times.len() ==> #[trigger] room.times[place] <= now_ms,
        }
    }
}

/// HL-10. How far the clock may run ahead of the time that passed: an hour.
pub const CLOCK_SLACK_MS: u64 = 3_600_000;

/// Says whether the clock is taken for right, so that something may be deleted
/// for its age. `answered_ms` is what it said at the answer of the homeserver that
/// vouches for it ([`vouching`]), for which the certificate had to be valid; `None`
/// before.
/// `passed_ms` is how much time has passed since, by a clock that nobody sets.
///
/// HL-10: exactly where there was an answer and the clock has gone on by no more
/// than that time and an hour. HL-9: the function has no precondition and never
/// panics.
pub fn clock_holds(answered_ms: Option<u64>, passed_ms: u64, now_ms: u64) -> (holds: bool)
    ensures
        answered_ms is None ==> !holds,
        answered_ms matches Some(at) ==> (holds <==> now_ms <= at + passed_ms + 3_600_000),
{
    match answered_ms {
        Some(at) => now_ms.saturating_sub(at).saturating_sub(passed_ms) <= CLOCK_SLACK_MS,
        None => false,
    }
}

/// What becomes of the moment that vouches for the clock ([`vouching`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vouching {
    /// It stays as it is, or stays missing.
    Stays,
    /// It counts no longer.
    Ends,
    /// It is now.
    Begins,
}

/// Says what the state of the sync makes of the moment that vouches for the
/// clock: `vouched` says that there is one, `answers` that the homeserver
/// answers, and `woke` that the computer slept or its network changed since the
/// moment began.
///
/// HL-10: an answer after a mere error can come over the connection that stood
/// before, for which nobody looked at the certificate again. So the moment stays
/// over errors, and only one after a sleep or a change of the network, which no
/// connection outlives, ends it. HL-9: the function has no precondition and never
/// panics.
pub fn vouching(vouched: bool, answers: bool, woke: bool) -> (becomes: Vouching)
    ensures
        becomes is Begins <==> !vouched && answers,
        becomes is Ends <==> vouched && woke && !answers,
{
    match (vouched, answers) {
        (false, true) => Vouching::Begins,
        (true, false) if woke => Vouching::Ends,
        _ => Vouching::Stays,
    }
}

/// Says what an age makes the cut: `days` is what `messages.search.delete_after` allows, or
/// nothing where messages are never deleted for their age.
///
/// HL-1: what was sent that many days ago or earlier is older than the cut, but
/// for the very moment; 0, which nothing is older than, for never. HL-9: the
/// function has no precondition and never panics.
pub fn cut_by_age(days: Option<u32>, now_ms: u64) -> (cut_ms: u64)
    ensures
        cut_ms == spec_cut_by_age(days, now_ms),
        days is None ==> cut_ms == 0,
        days matches Some(days) ==> (days * DAY_MS <= now_ms ==> cut_ms + days * DAY_MS == now_ms)
            && (days * DAY_MS > now_ms ==> cut_ms == 0),
{
    proof {
        vstd::arithmetic::mul::lemma_mul_upper_bound(
            days.unwrap_or(0) as int,
            u32::MAX as int,
            DAY_MS as int,
            DAY_MS as int,
        );
    }
    match days {
        Some(days) => now_ms.saturating_sub(u64::from(days) * DAY_MS),
        None => 0,
    }
}

/// Says what the index does about a room's cut: `was_ms` is where it is, `wanted_ms`
/// the later of what the room's age and the account's space ask for, and `floor`
/// down to where the room is to be fetched.
///
/// HL-2: a later cut moves it. An earlier one has the room followed anew only
/// where messages from before the cut would be fetched then, and where it is earlier
/// by more than 30 days: a clock that was set back a little has nothing fetched
/// twice. `floor` is what [`super::floor`] says for a room that is first followed at
/// this moment, so *only what arrives* has nothing fetched again. HL-9: the function
/// has no precondition and never panics.
pub fn limit(was_ms: u64, wanted_ms: u64, floor: Floor) -> (limit: Limit)
    ensures
        limit == spec_limit(was_ms, wanted_ms, floor),
        limit is Moves <==> was_ms < wanted_ms,
        limit is Anew <==> wanted_ms + 2_592_000_000 < was_ms && (floor is All || (
        floor matches Floor::Since(since) && since < was_ms)),
{
    if wanted_ms > was_ms {
        Limit::Moves
    } else {
        let below = match floor {
            Floor::Nothing => false,
            Floor::Since(since) => since < was_ms,
            Floor::All => true,
        };
        if was_ms - wanted_ms > MONTH_MS && below {
            Limit::Anew
        } else {
            Limit::Stays
        }
    }
}

/// Says where the cut for the space of an account is after a look at it: `was` is
/// the one on record, `limit` what `messages.search.max_disk` allows now, and `fit` where
/// [`cut_to_fit`] puts it if the account has to give way.
///
/// HL-2: it only ever moves on, until the setting allows more than when it was made;
/// then it is given up. HL-9: the function has no precondition and never panics.
pub fn space_cut(was: SpaceCut, limit: u64, fit: Option<u64>) -> (cut: SpaceCut)
    ensures
        cut == spec_space_cut(was, limit, fit),
        limit <= was.limit ==> cut.cut_ms >= was.cut_ms,
        limit <= was.limit && cut.cut_ms == was.cut_ms ==> cut == was,
        limit > was.limit ==> cut.limit == limit && cut.cut_ms == (match fit {
            Some(fit) => fit,
            None => 0,
        }),
        fit matches Some(fit) ==> cut.cut_ms >= fit && (cut.cut_ms == fit || cut == was),
        fit is None && limit <= was.limit ==> cut == was,
        cut != was ==> cut.limit == limit,
{
    let stood = if limit > was.limit {
        0
    } else {
        was.cut_ms
    };
    match fit {
        Some(fit) if fit > stood => SpaceCut { cut_ms: fit, limit },
        _ => if limit > was.limit {
            SpaceCut { cut_ms: 0, limit }
        } else {
            was
        },
    }
}

/// Says where a room's cut is wanted: `age_ms` is what [`cut_by_age`] says for it,
/// and `space_ms` the account's [`SpaceCut`].
///
/// HL-2: the later of the two. HL-9: the function has no precondition and never
/// panics.
pub fn wanted_cut(age_ms: u64, space_ms: u64) -> (cut_ms: u64)
    ensures
        cut_ms >= age_ms,
        cut_ms >= space_ms,
        cut_ms == age_ms || cut_ms == space_ms,
{
    if age_ms >= space_ms {
        age_ms
    } else {
        space_ms
    }
}

/// Says down to where a room with a cut is fetched.
///
/// HL-3: a gap is wanted that was wanted without the cut, and whose line does not
/// reach the cut; so nothing is fetched to be deleted at once. HL-9: the function
/// has no precondition and never panics.
pub fn floor_above(floor: Floor, cut_ms: u64) -> (above: Floor)
    ensures
        above == spec_floor_above(floor, cut_ms),
        forall|gap: GapAt| #[trigger]
            spec_above(gap, above) <==> spec_above(gap, floor) && (cut_ms == 0 || gap.reached_ms
                > cut_ms),
{
    match floor {
        Floor::Nothing => Floor::Nothing,
        Floor::Since(since) => Floor::Since(
            if since >= cut_ms {
                since
            } else {
                cut_ms
            },
        ),
        Floor::All => if cut_ms == 0 {
            Floor::All
        } else {
            Floor::Since(cut_ms)
        },
    }
}

/// Says what may be claimed of a room with a cut, where `cover` is what its record
/// claims.
///
/// HL-4: nothing earlier than the cut, and nothing that the record doesn't. A room
/// is whole only without a cut. HL-9: the function has no precondition and never
/// panics.
pub fn cover_above(cover: Cover, cut_ms: u64) -> (above: Cover)
    ensures
        above == spec_cover_above(cover, cut_ms),
        above is Whole <==> cover is Whole && cut_ms == 0,
        above matches Cover::Since(moment) ==> {
            &&& moment >= cut_ms
            &&& cover matches Cover::Since(since) ==> moment >= since
            &&& moment == cut_ms || cover == Cover::Since(moment)
        },
{
    match cover {
        Cover::Whole => if cut_ms == 0 {
            Cover::Whole
        } else {
            Cover::Since(cut_ms)
        },
        Cover::Since(since) => Cover::Since(
            if since >= cut_ms {
                since
            } else {
                cut_ms
            },
        ),
    }
}

/// Says to what size an account brings its index down, if it has to: `own` is the
/// size of its own, `sizes` those of all accounts of the profile, and `limit` what
/// `messages.search.max_disk` allows, all in bytes.
///
/// HL-5: none has to while they take no more than the limit together. Else there is
/// one level that none may be above, the highest that keeps to the limit, so the
/// largest give way first, and an account is asked for nothing for the sake of one
/// that is paused and larger. What is above it goes a twentieth below, so that the
/// next message doesn't begin it again. HL-9: the function has no precondition and
/// never panics.
pub fn shrink_to(own: u64, sizes: &[u64], limit: u64) -> (to: Option<u64>)
    ensures
        spec_total(sizes@) <= limit ==> to is None,
        spec_total(sizes@) > limit ==> exists|level: int| #[trigger]
            spec_level(sizes@, limit, level) && 0 <= level && match to {
                Some(to) => own > level && to == spec_below(level),
                None => own <= level,
            },
{
    if fits(sizes, u64::MAX, limit) {
        proof {
            lemma_all(sizes@, u64::MAX as int);
        }
        return None;
    }
    proof {
        lemma_all(sizes@, u64::MAX as int);
        lemma_none(sizes@);
    }
    // The first keeps to the limit, the second does not.
    let mut level: u64 = 0;
    let mut over: u64 = u64::MAX;
    while over - level > 1
        invariant
            level < over,
            spec_levelled(sizes@, level as int) <= limit < spec_levelled(sizes@, over as int),
        decreases over - level,
    {
        let middle = level + (over - level) / 2;
        if fits(sizes, middle, limit) {
            level = middle;
        } else {
            over = middle;
        }
    }
    assert(spec_level(sizes@, limit, level as int));
    if own > level {
        Some(level - level / 20)
    } else {
        None
    }
}

/// Says how many of an account's messages fit into `to` bytes, where `messages` of
/// them take `size`.
///
/// HL-6: in proportion, rounded down; all of them where they fit already. HL-9: the
/// function has no precondition and never panics.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the share is at most `messages`, a `u64`, which the proof shows"
)]
pub fn may_keep(messages: u64, size: u64, to: u64) -> (most: u64)
    ensures
        size <= to ==> most == messages,
        size > to ==> most * size <= messages * to < (most + 1) * size,
{
    if size <= to {
        return messages;
    }
    assert(messages as int * to as int <= u64::MAX * u64::MAX) by (nonlinear_arith)
        requires
            messages <= u64::MAX,
            to <= u64::MAX,
    ;
    let all = u128::from(messages) * u128::from(to);
    let most = all / u128::from(size);
    proof {
        let (m, t, z) = (messages as int, to as int, size as int);
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(m * t, z);
        vstd::arithmetic::div_mod::lemma_mod_bound(m * t, z);
        assert(most * z <= m * t < (most + 1) * z) by (nonlinear_arith)
            requires
                m * t == z * (most as int) + (m * t) % z,
                0 <= (m * t) % z < z,
        ;
        assert(most <= m) by (nonlinear_arith)
            requires
                most * z <= m * t,
                0 <= t < z,
                0 <= m,
        ;
    }
    most as u64
}

/// Says where the cut goes for an account to keep at most so many messages: at the
/// beginning of a day. `days` are the days that it has messages of, the oldest
/// first.
///
/// HL-6: the messages from there on are no more than that, and with those of the
/// day before they would be. The newest day always stays. 0 without a day. HL-9:
/// the function has no precondition and never panics.
pub fn cut_to_fit(days: &[Day], most: u64) -> (cut_ms: u64)
    ensures
        days@.len() == 0 ==> cut_ms == 0,
        days@.len() > 0 ==> exists|at: int| #[trigger]
            spec_fits_from(days@, most, at) && cut_ms == days@[at].since_ms,
{
    if days.is_empty() {
        return 0;
    }
    let mut at = days.len() - 1;
    let mut have = days[at].messages;
    proof {
        assert(spec_from(days@, at + 1) == 0);
    }
    while at > 0 && have <= most && days[at - 1].messages <= most - have
        invariant
            at < days@.len(),
            have == spec_from(days@, at as int),
            have <= most || at == days@.len() - 1,
        decreases at,
    {
        at -= 1;
        have += days[at].messages;
    }
    proof {
        if at > 0 {
            assert(spec_from(days@, at - 1) == days@[at - 1].messages + have);
        }
        assert(spec_fits_from(days@, most, at as int));
    }
    days[at].since_ms
}

/// HL-2. What was decided once is not decided again: after a cut moved, or a room
/// was followed anew with the wanted one, it stays there. And while a room's age
/// and the setting of the space stay the same and the clock goes on, no look has
/// it followed anew, whatever the sizes of the files are.
pub proof fn lemma_hl2_settles(
    days: Option<u32>,
    then_ms: u64,
    now_ms: u64,
    space: SpaceCut,
    limit: u64,
    fit: Option<u64>,
    was_ms: u64,
    wanted_ms: u64,
    floor: Floor,
)
    requires
        then_ms <= now_ms,
        limit <= space.limit,
        // What the look before made of the cut on record.
        was_ms <= spec_cut_by_age(days, then_ms) || was_ms <= space.cut_ms,
        // What this one wants.
        wanted_ms >= spec_cut_by_age(days, now_ms),
        wanted_ms >= spec_space_cut(space, limit, fit).cut_ms,
    ensures
        !(spec_limit(was_ms, wanted_ms, floor) is Anew),
        spec_limit(wanted_ms, wanted_ms, floor) is Stays,
{
}

/// HL-7. After every run of steps, nothing is missing unnoticed: an event that is
/// due and not in the index lies below the line of an open gap, or is older than
/// the cut, or an edit of a message that is.
pub proof fn lemma_hl7_nothing_is_missing_unnoticed(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    of: spec_fn(int) -> int,
    steps: Seq<Limiting>,
)
    requires
        0 <= seen <= times.len(),
        steps.len() < u64::MAX - 1,
        spec_limiting_can_run(spec_limited(times, seen, now_ms, of), steps),
    ensures
        ({
            let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
            forall|place: int| #[trigger]
                spec_not_there(limited, place) ==> spec_on_record(limited.room, place)
                    || spec_older(limited, limited.cut_ms, place)
        }),
{
    lemma_run(times, seen, now_ms, of, steps);
    let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
    let (began, goes) = choose|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
        spec_since(limited.room, began, goes, steps.len() as int);
    lemma_hf1_nothing_is_missing_unnoticed(began.0, began.1, began.2, goes);
    assert forall|place: int| #[trigger] spec_not_there(limited, place) implies spec_on_record(
        limited.room,
        place,
    ) || spec_older(limited, limited.cut_ms, place) by {
        if !(limited.gone)(place) {
            assert(spec_missing(limited.room, place));
        }
    }
}

/// HL-8. After every run in which the clock was right and the events' times were in
/// their order, what is claimed is true: of the events later than the moment it
/// names, none is missing or deleted, but for edits of messages from before it; and
/// of a room called whole, none at all.
pub proof fn lemma_hl8_the_claim_is_true(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    of: spec_fn(int) -> int,
    steps: Seq<Limiting>,
)
    requires
        0 <= seen <= times.len(),
        steps.len() < u64::MAX - 1,
        spec_limiting_can_run(spec_limited(times, seen, now_ms, of), steps),
        spec_in_order(times),
        forall|place: int| 0 <= place < times.len() ==> #[trigger] times[place] <= now_ms,
        spec_limiting_clock_right(spec_limited(times, seen, now_ms, of), steps),
    ensures
        ({
            let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
            let claim = spec_cover_above(spec_covers(limited.room.record.gaps), limited.cut_ms);
            forall|place: int| #[trigger]
                spec_not_there(limited, place) ==> (claim matches Cover::Since(moment) && (
                limited.room.times[place] <= moment || spec_older(limited, moment, place)))
        }),
{
    lemma_run(times, seen, now_ms, of, steps);
    lemma_clock(times, seen, now_ms, of, steps);
    let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
    let (began, goes) = choose|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
        spec_since(limited.room, began, goes, steps.len() as int) && spec_clock_since(began, goes);
    lemma_hf2_the_claim_is_true(began.0, began.1, began.2, goes);
    let claim = spec_cover_above(spec_covers(limited.room.record.gaps), limited.cut_ms);
    assert forall|place: int| #[trigger] spec_not_there(limited, place) implies (
    claim matches Cover::Since(moment) && (limited.room.times[place] <= moment || spec_older(
        limited,
        moment,
        place,
    ))) by {
        if !(limited.gone)(place) {
            assert(spec_missing(limited.room, place));
        }
    }
}

/// HL-1 to HL-4 in values: a room of a year's age limit, from which the limit is
/// taken away.
pub proof fn lemma_hl2_a_year_in_values()
    ensures
// 100 days after the epoch nothing is a year old.

        spec_cut_by_age(Some(365), 8_640_000_000) == 0,
        // 2026-12-27 00:00 UTC, and a year earlier.
        spec_cut_by_age(Some(365), 1_798_329_600_000) == 1_766_793_600_000,
        spec_cut_by_age(None, 1_798_329_600_000) == 0,
        // The first time everything older goes, and an hour later an hour's.
        spec_limit(0, 1_766_793_600_000, Floor::All) is Moves,
        spec_limit(1_766_793_600_000, 1_766_797_200_000, Floor::All) is Moves,
        // The clock is set back by an hour, and by 30 days.
        spec_limit(1_766_793_600_000, 1_766_790_000_000, Floor::All) is Stays,
        spec_limit(1_766_793_600_000, 1_764_201_600_000, Floor::All) is Stays,
        // Never: all is fetched again, unless only 90 days are wanted anyway.
        spec_limit(1_766_793_600_000, 0, Floor::All) is Anew,
        spec_limit(1_766_793_600_000, 0, Floor::Since(1_790_553_600_000)) is Stays,
        spec_limit(1_766_793_600_000, 0, Floor::Nothing) is Stays,
        // Only what arrives: nothing is fetched again.
        spec_limit(
            1_766_793_600_000,
            0,
            super::spec_floor(Some(super::Depth::Arriving), 1_798_329_600_000, 1_798_329_600_000),
        ) is Stays,
        // Five years are wanted of a room that keeps one.
        spec_floor_above(Floor::Since(1_640_563_200_000), 1_766_793_600_000) == Floor::Since(
            1_766_793_600_000,
        ),
        spec_floor_above(Floor::All, 0) is All,
        spec_floor_above(Floor::Nothing, 1_766_793_600_000) is Nothing,
        // A room that had no gap is not whole any more.
        spec_cover_above(Cover::Whole, 1_766_793_600_000) == Cover::Since(1_766_793_600_000),
        spec_cover_above(Cover::Since(1_790_553_600_000), 1_766_793_600_000) == Cover::Since(
            1_790_553_600_000,
        ),
{
}

/// HL-5 in values: three accounts of 100, 300 and 900 MB and a limit of 1,000. The
/// one of 900 may have 600 and goes to 570.
pub proof fn lemma_hl5_three_accounts_in_values()
    ensures
        spec_level(seq![100, 300, 900], 1000, 600),
        spec_below(600) == 570,
        // Two that are equal give way alike.
        spec_level(seq![800, 800], 1000, 500),
        // Of a limit of nothing, everybody has nothing.
        spec_level(seq![100, 300], 0, 0),
{
    reveal_with_fuel(spec_levelled, 4);
    let sizes = seq![100u64, 300, 900];
    assert(sizes.drop_last() =~= seq![100u64, 300]);
    assert(seq![100u64, 300].drop_last() =~= seq![100u64]);
    assert(seq![100u64].drop_last() =~= seq![]);
    assert(seq![800u64, 800].drop_last() =~= seq![800u64]);
    assert(seq![800u64].drop_last() =~= seq![]);
}

/// HL-6 in values: three days with 5, 7 and 4 messages.
pub proof fn lemma_hl6_three_days_in_values(days: Seq<Day>)
    requires
        days == seq![
            Day { since_ms: 0, messages: 5 },
            Day { since_ms: DAY_MS, messages: 7 },
            Day { since_ms: (2 * DAY_MS) as u64, messages: 4 },
        ],
    ensures
        forall|at: int| #[trigger] spec_fits_from(days, 16, at) <==> at == 0,
        forall|at: int| #[trigger] spec_fits_from(days, 15, at) <==> at == 1,
        forall|at: int| #[trigger] spec_fits_from(days, 11, at) <==> at == 1,
        forall|at: int| #[trigger] spec_fits_from(days, 10, at) <==> at == 2,
        // The newest day stays, however many there are.
        forall|at: int| #[trigger] spec_fits_from(days, 0, at) <==> at == 2,
{
    reveal_with_fuel(spec_from, 4);
    assert(spec_from(days, 0) == 16 && spec_from(days, 1) == 11 && spec_from(days, 2) == 4);
    assert(spec_fits_from(days, 16, 0) && spec_fits_from(days, 15, 1));
    assert(spec_fits_from(days, 11, 1) && spec_fits_from(days, 10, 2));
    assert(spec_fits_from(days, 0, 2));
}

/// Whether indexes of these sizes take no more than `limit` once none is larger
/// than `level`.
fn fits(sizes: &[u64], level: u64, limit: u64) -> (fits: bool)
    ensures
        fits <==> spec_levelled(sizes@, level as int) <= limit,
{
    // A `while` loop: clippy's `needless_range_loop` refuses a `for` over a
    // range that only indexes one slice.
    let mut left = limit;
    let mut at: usize = 0;
    while at < sizes.len()
        invariant
            at <= sizes@.len(),
            left + spec_levelled(sizes@.take(at as int), level as int) == limit,
        decreases sizes@.len() - at,
    {
        let size = sizes[at];
        let takes = if size <= level {
            size
        } else {
            level
        };
        proof {
            assert(sizes@.take(at + 1).drop_last() =~= sizes@.take(at as int));
            lemma_levelled_grows(sizes@, at + 1, level as int);
        }
        if takes > left {
            return false;
        }
        left -= takes;
        at += 1;
    }
    proof {
        assert(sizes@.take(sizes@.len() as int) =~= sizes@);
    }
    true
}

/// More indexes take no less.
proof fn lemma_levelled_grows(sizes: Seq<u64>, at: int, level: int)
    requires
        0 <= at <= sizes.len(),
        0 <= level,
    ensures
        spec_levelled(sizes.take(at), level) <= spec_levelled(sizes, level),
    decreases sizes.len() - at,
{
    if at == sizes.len() {
        assert(sizes.take(at) =~= sizes);
    } else {
        lemma_levelled_grows(sizes, at + 1, level);
        assert(sizes.take(at + 1).drop_last() =~= sizes.take(at));
    }
}

/// A level that no size is above changes nothing.
proof fn lemma_all(sizes: Seq<u64>, level: int)
    requires
        level >= u64::MAX,
    ensures
        spec_levelled(sizes, level) == spec_total(sizes),
    decreases sizes.len(),
{
    if sizes.len() > 0 {
        lemma_all(sizes.drop_last(), level);
    }
}

/// At the level 0 nothing is left.
proof fn lemma_none(sizes: Seq<u64>)
    ensures
        spec_levelled(sizes, 0) == 0,
    decreases sizes.len(),
{
    if sizes.len() > 0 {
        lemma_none(sizes.drop_last());
    }
}

/// Whether a room is what steps of component 187 made of one that was first
/// followed with `began`: its events, how many of them went by in syncs, and the
/// clock.
spec fn spec_since(
    room: Room,
    began: (Seq<u64>, int, u64),
    goes: Seq<Happening>,
    most: int,
) -> bool {
    &&& 0 <= began.1 <= began.0.len()
    &&& goes.len() <= most
    &&& spec_can_run(spec_followed(began.0, began.1, began.2), goes)
    &&& room == spec_run(spec_followed(began.0, began.1, began.2), goes)
}

/// Whether the clock was right all through those steps.
spec fn spec_clock_since(began: (Seq<u64>, int, u64), goes: Seq<Happening>) -> bool {
    &&& spec_in_order(began.0)
    &&& forall|place: int| 0 <= place < began.0.len() ==> #[trigger] began.0[place] <= began.2
    &&& spec_clock_right_run(spec_followed(began.0, began.1, began.2), goes)
}

/// After every run the room is what component 187 made of it since it was last
/// followed anew, and what was deleted is older than the cut.
proof fn lemma_run(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    of: spec_fn(int) -> int,
    steps: Seq<Limiting>,
)
    requires
        0 <= seen <= times.len(),
        spec_limiting_can_run(spec_limited(times, seen, now_ms, of), steps),
    ensures
        ({
            let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
            &&& exists|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
                spec_since(limited.room, began, goes, steps.len() as int)
            &&& 0 <= limited.room.seen <= limited.room.times.len()
            &&& forall|place: int| #[trigger]
                (limited.gone)(place) ==> spec_older(limited, limited.cut_ms, place)
        }),
    decreases steps.len(),
{
    let start = spec_limited(times, seen, now_ms, of);
    if steps.len() == 0 {
        assert(spec_since(start.room, (times, seen, now_ms), seq![], 0));
        return;
    }
    let before = spec_limiting_run(start, steps.drop_last());
    lemma_run(times, seen, now_ms, of, steps.drop_last());
    let (began, goes) = choose|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
        spec_since(before.room, began, goes, steps.len() - 1);
    let after = spec_limiting_run(start, steps);
    match steps.last() {
        Limiting::Goes(happening) => {
            assert(goes.push(happening).drop_last() =~= goes);
            assert(spec_since(after.room, began, goes.push(happening), steps.len() as int));
        },
        Limiting::Moves { .. } => {
            assert(spec_since(after.room, began, goes, steps.len() as int));
        },
        Limiting::Anew { now_ms, .. } => {
            let anew = (before.room.times, before.room.seen, now_ms);
            assert(spec_since(after.room, anew, seq![], steps.len() as int));
        },
    }
}

/// The same, where the clock was right.
proof fn lemma_clock(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    of: spec_fn(int) -> int,
    steps: Seq<Limiting>,
)
    requires
        0 <= seen <= times.len(),
        spec_limiting_can_run(spec_limited(times, seen, now_ms, of), steps),
        spec_in_order(times),
        forall|place: int| 0 <= place < times.len() ==> #[trigger] times[place] <= now_ms,
        spec_limiting_clock_right(spec_limited(times, seen, now_ms, of), steps),
    ensures
        ({
            let limited = spec_limiting_run(spec_limited(times, seen, now_ms, of), steps);
            &&& exists|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
                spec_since(limited.room, began, goes, steps.len() as int) && spec_clock_since(
                    began,
                    goes,
                )
            &&& spec_in_order(limited.room.times)
        }),
    decreases steps.len(),
{
    let start = spec_limited(times, seen, now_ms, of);
    if steps.len() == 0 {
        let began = (times, seen, now_ms);
        assert(spec_since(start.room, began, seq![], 0) && spec_clock_since(began, seq![]));
        return;
    }
    let before = spec_limiting_run(start, steps.drop_last());
    lemma_run(times, seen, now_ms, of, steps.drop_last());
    lemma_clock(times, seen, now_ms, of, steps.drop_last());
    let (began, goes) = choose|began: (Seq<u64>, int, u64), goes: Seq<Happening>| #[trigger]
        spec_since(before.room, began, goes, steps.len() - 1) && spec_clock_since(began, goes);
    let after = spec_limiting_run(start, steps);
    match steps.last() {
        Limiting::Goes(happening) => {
            assert(goes.push(happening).drop_last() =~= goes);
            assert(spec_since(after.room, began, goes.push(happening), steps.len() as int));
            assert(spec_clock_since(began, goes.push(happening)));
        },
        Limiting::Moves { .. } => {
            assert(spec_since(after.room, began, goes, steps.len() as int));
        },
        Limiting::Anew { now_ms, .. } => {
            let anew = (before.room.times, before.room.seen, now_ms);
            assert(spec_since(after.room, anew, seq![], steps.len() as int));
            assert(spec_clock_since(anew, seq![]));
        },
    }
}

} // verus!
