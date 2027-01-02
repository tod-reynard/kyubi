// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Fetching a room's old messages into the message index: which gap is asked
//! for next and when, what an answer changes, and since when nothing is
//! missing (D893).
//!
//! Component 187 of [verification.md](../../../docs/verification.md),
//! properties HF-1 to HF-18.
//!
//! A *line* is a stretch of a room's events that came to the index one after the
//! other, by syncs that left nothing out and by pages that went on below it.
//! Lines are numbered as they begin, so a newer one has the greater number, and
//! what a sync brings goes into the newest, the *top line*. A *gap* lies right
//! below the line whose number it has. [`Record`] keeps the open gaps of one
//! room: [`Record::synced`] opens one, [`Record::paged`] moves one and closes
//! those that a page shows, [`Record::wanted`] names the one to fetch, and
//! [`Record::covers`] says since when nothing is missing.
//!
//! What the record is worth is said over whole runs: [`Room`] is a room as its
//! homeserver has it beside what the index holds, [`Happening`] is what can
//! happen to it, and `lemma_hf1_nothing_is_missing_unnoticed` and
//! `lemma_hf2_the_claim_is_true` hold after every run of them.
//!
//! [`next_room`], [`pace`], [`again_in`], [`gathers`], [`not_before`], [`trouble`]
//! and [`space_left`] decide which request leaves next, and when.
pub mod limits;
pub mod shared;

#[cfg(verus_only)]
use crate::timing::spec_delay_in;
use vstd::prelude::*;

verus! {

/// HF-5. How many events at the end of a page have to be old for the page to
/// count as having reached so far back. A page of fewer says nothing about it.
pub const TAIL: usize = 5;

/// A day in milliseconds.
pub const DAY_MS: u64 = 86_400_000;

/// HF-10. What counts as a month in the order of the rooms: 30 days.
pub const MONTH_MS: u64 = 2_592_000_000;

/// HF-10. How many pages in a run put a room as far back in the order as a month
/// does.
pub const PAGES_A_MONTH: u32 = 100;

/// HF-11. The shortest pause after an answer.
pub const PAUSE_LEAST_MS: u32 = 3_000;

/// HF-11. The longest pause after an answer that came quickly.
pub const PAUSE_MOST_MS: u32 = 5_000;

/// HF-11. The longest pause of all.
pub const PAUSE_LONGEST_MS: u64 = 60_000;

/// HF-11. How long nothing is fetched after the user loaded messages.
pub const AFTER_USER_MS: u64 = 5_000;

/// HF-12. How long a room waits after its first failure.
pub const AGAIN_FIRST_MS: u64 = 30_000;

/// HF-12. The longest a room waits after a failure: six hours.
pub const AGAIN_MOST_MS: u64 = 21_600_000;

/// HF-16. How long a gap that a sync has just left waits, so that one page
/// closes several of them.
pub const GATHER_MS: u64 = 60_000;

/// The setting `messages.search.history` as it resolves for a room. `None` stands beside
/// it for a setting that was never chosen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Nothing is kept of the room.
    Off,
    /// Only what arrives, that which a sync left out included.
    Arriving,
    /// What is at most this many days old.
    Days(u32),
    /// Everything.
    Everything,
}

/// Down to where a room's old messages are to be fetched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Floor {
    /// None are.
    Nothing,
    /// Those since this moment, in milliseconds.
    Since(u64),
    /// All.
    All,
}

/// An open gap: something may be missing right below line `line`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GapAt {
    /// The line above the gap.
    pub line: u64,
    /// The moment down to which that line reaches, in milliseconds.
    pub reached_ms: u64,
}

/// How what a sync brought of a room stands to the room's top line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Top {
    /// The top line holds no event yet.
    Blank,
    /// One of the events that came is in the top line already.
    Met,
    /// The top line holds events, and none of them came.
    Apart,
}

/// Which token an answer names to go on from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// None.
    None,
    /// The one that the request named.
    Same,
    /// Another one.
    Other,
}

/// What an answer did to the gap it was for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// The gap is still open, and goes on from the token of the answer.
    GoesOn,
    /// The page shows an older line: the gap is closed.
    Joined,
    /// The page reached the beginning of the room: the gap is closed.
    Began,
    /// The answer names no token to go on from, and shows neither an older line
    /// nor the beginning of the room. The gap is still open. It is not asked for
    /// again in this run; the next one asks once more.
    Edge,
    /// The gap was no longer on record. Nothing changed.
    NoSuchGap,
}

/// Since when nothing is missing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    /// Nothing is.
    Whole,
    /// Of what is later than this moment, in milliseconds, nothing is.
    Since(u64),
}

/// A room with a wanted gap, as the order of the rooms sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    /// The `reached_ms` of the gap.
    pub reached_ms: u64,
    /// Whether it is a direct message or an encrypted room.
    pub first: bool,
    /// The time of the room's newest message.
    pub active_ms: u64,
    /// The moment before which it is not asked for, after a failure or since a
    /// sync has just left the gap; else 0.
    pub not_before_ms: u64,
    /// How many pages of it were asked for in this run.
    pub pages: u32,
}

/// What the fetching of an account does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// It asks for the room at this place.
    Fetch(usize),
    /// No room may be asked for before so many milliseconds have passed.
    Wait(u64),
    /// Nothing is left to fetch.
    Rest,
}

/// When the user last opened a room or loaded older messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum User {
    /// Not in this run.
    Never,
    /// It is under way.
    Now,
    /// It ended at this moment.
    Until(u64),
}

/// The latest answer to a request for old messages, a failure included.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Answered {
    /// When it came.
    pub at_ms: u64,
    /// How long it took.
    pub took_ms: u64,
}

/// The requests for a room that failed one after the other, the latest last.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Failed {
    /// When the latest failed.
    pub at_ms: u64,
    /// How many there were.
    pub failures: u32,
}

/// What a request asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// A page from a token that a sync or an earlier page gave.
    Given,
    /// A page without a token, or from one that `/context` has just given.
    Fresh,
    /// A token for an event of the line: `/context` itself.
    Context,
}

/// What follows from a request that failed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The homeserver refuses the room: it is finished for this run.
    Refused,
    /// The homeserver no longer takes the token: the gap needs a new one.
    Token,
    /// The room is tried again after [`again_in`].
    Later,
}

/// HF-8. Whether the index may hold text of a room.
pub closed spec fn spec_keeps(depth: Option<Depth>) -> bool {
    !(depth matches Some(Depth::Off))
}

/// HF-8. Down to where a room's old messages are fetched.
pub closed spec fn spec_floor(depth: Option<Depth>, now_ms: u64, from_ms: u64) -> Floor {
    match depth {
        Some(Depth::Everything) => Floor::All,
        Some(Depth::Days(days)) => Floor::Since(
            if now_ms >= days * DAY_MS {
                (now_ms - days * DAY_MS) as u64
            } else {
                0
            },
        ),
        Some(Depth::Arriving) => Floor::Since(from_ms),
        Some(Depth::Off) | None => Floor::Nothing,
    }
}

/// HF-8. Whether a gap is to be fetched: its line does not reach the floor.
pub closed spec fn spec_above(gap: GapAt, floor: Floor) -> bool {
    match floor {
        Floor::Nothing => false,
        Floor::Since(moment) => gap.reached_ms > moment,
        Floor::All => true,
    }
}

/// HF-8. The first of these gaps that is to be fetched.
pub closed spec fn spec_wanted(gaps: Seq<GapAt>, floor: Floor) -> Option<GapAt>
    decreases gaps.len(),
{
    if gaps.len() == 0 {
        None
    } else if spec_above(gaps.first(), floor) {
        Some(gaps.first())
    } else {
        spec_wanted(gaps.drop_first(), floor)
    }
}

/// HF-9. Since when nothing is missing in two places together.
pub closed spec fn spec_both(one: Cover, other: Cover) -> Cover {
    match (one, other) {
        (Cover::Whole, _) => other,
        (_, Cover::Whole) => one,
        (Cover::Since(a), Cover::Since(b)) => Cover::Since(
            if a >= b {
                a
            } else {
                b
            },
        ),
    }
}

/// HF-9. Since when nothing is missing in all of these.
pub closed spec fn spec_covers_all(covers: Seq<Cover>) -> Cover
    decreases covers.len(),
{
    if covers.len() == 0 {
        Cover::Whole
    } else {
        spec_both(spec_covers_all(covers.drop_last()), covers.last())
    }
}

/// HF-9. Since when nothing is missing in a room with these gaps.
pub closed spec fn spec_covers(gaps: Seq<GapAt>) -> Cover {
    spec_covers_all(gaps.map_values(|gap: GapAt| Cover::Since(gap.reached_ms)))
}

/// What a [`Record`] holds, as the specification reads it.
pub ghost struct RecordModel {
    /// The number of the top line.
    pub top: u64,
    /// The open gaps, the newest line's first.
    pub gaps: Seq<GapAt>,
}

/// HF-7. Whether a record is in order: the gaps go down by their lines, so no
/// line has two, and none is above the top line.
pub open spec fn spec_orderly(record: RecordModel) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < record.gaps.len() ==> (#[trigger] record.gaps[i]).line > (
        #[trigger] record.gaps[j]).line
    &&& forall|i: int| 0 <= i < record.gaps.len() ==> (#[trigger] record.gaps[i]).line <= record.top
}

/// HF-7. Whether a line has an open gap on record.
pub open spec fn spec_open(record: RecordModel, line: u64) -> bool {
    exists|i: int| 0 <= i < record.gaps.len() && (#[trigger] record.gaps[i]).line == line
}

/// HF-7. The record of a room that is followed from now on: one line without an
/// event, and everything below it missing.
pub closed spec fn spec_begin(now_ms: u64) -> RecordModel {
    RecordModel { top: 1, gaps: seq![GapAt { line: 1, reached_ms: now_ms }] }
}

/// HF-7. What is made of a stored top line and stored gaps, whatever they say:
/// an orderly record that forgets no line and claims no more than was stored.
pub closed spec fn spec_restored(top: u64, rows: Seq<GapAt>, record: RecordModel) -> bool {
    &&& spec_orderly(
        record,
    )
    // The top line is the greatest number there is.
    &&& record.top >= top
    &&& forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).line <= record.top
    &&& record.top == top || exists|i: int|
        0 <= i < rows.len() && (#[trigger] rows[i]).line
            == record.top
    // Each gap is a stored one.
    &&& forall|k: int|
        0 <= k < record.gaps.len() ==> rows.contains(
            #[trigger] record.gaps[k],
        )
    // Each line stored has its gap, and of two for one line the later moment
    // counts.
    &&& forall|i: int| 0 <= i < rows.len() ==> spec_noted(record.gaps, #[trigger] rows[i])
}

/// HF-7. Whether a stored gap is among these, or one of its line that claims
/// less.
pub open spec fn spec_noted(gaps: Seq<GapAt>, row: GapAt) -> bool {
    exists|k: int|
        0 <= k < gaps.len() && (#[trigger] gaps[k]).line == row.line && gaps[k].reached_ms
            >= row.reached_ms
}

/// HF-3. Whether what a sync brought begins a new line: something may be
/// missing before it, and it did not meet the top line.
pub closed spec fn spec_begins(top: Top, limited: bool, broken: bool) -> bool {
    !(top is Met) && (limited || broken)
}

/// HF-3. The record once a new line has begun. A top line that held nothing is
/// given up: the new gap says all that its gap said. So is one that has the
/// greatest number there is.
pub closed spec fn spec_begun(record: RecordModel, top: Top, now_ms: u64) -> RecordModel {
    let number = if record.top == u64::MAX {
        u64::MAX
    } else {
        (record.top + 1) as u64
    };
    let given_up = top is Blank || record.top == u64::MAX;
    let kept = if given_up && record.gaps.len() > 0 && record.gaps.first().line == record.top {
        record.gaps.drop_first()
    } else {
        record.gaps
    };
    RecordModel { top: number, gaps: seq![GapAt { line: number, reached_ms: now_ms }] + kept }
}

/// HF-3. The record after a sync.
pub closed spec fn spec_synced(
    record: RecordModel,
    top: Top,
    limited: bool,
    broken: bool,
    now_ms: u64,
) -> RecordModel {
    if spec_begins(top, limited, broken) {
        spec_begun(record, top, now_ms)
    } else {
        record
    }
}

/// HF-5. The latest of these times; 0 of none.
pub closed spec fn spec_latest(times: Seq<u64>) -> u64
    decreases times.len(),
{
    if times.len() == 0 {
        0
    } else {
        let before = spec_latest(times.drop_last());
        if times.last() > before {
            times.last()
        } else {
            before
        }
    }
}

/// HF-5. The times of the last five events of a page, or of all of fewer.
pub open spec fn spec_tail(times: Seq<u64>) -> Seq<u64> {
    if times.len() > TAIL {
        times.skip(times.len() - TAIL)
    } else {
        times
    }
}

/// HF-5. The moment down to which a line reaches after a page. `newest` is the
/// clock when the answer came to a request that named no token; such an answer
/// starts from the newest event, wherever the line stood before. A page of
/// fewer than five events moves nothing.
pub closed spec fn spec_reached(reached_ms: u64, times: Seq<u64>, newest: Option<u64>) -> u64 {
    let before = match newest {
        Some(now_ms) => now_ms,
        None => reached_ms,
    };
    if times.len() >= TAIL && spec_latest(spec_tail(times)) < before {
        spec_latest(spec_tail(times))
    } else {
        before
    }
}

/// HF-4. Whether a page shows a line older than `line`, among those in it.
pub open spec fn spec_shows_older(met: Seq<u64>, line: u64) -> bool {
    exists|i: int| 0 <= i < met.len() && #[trigger] met[i] < line
}

/// HF-4. Whether a page from the gap of `line` closes the gap of line `k`: it
/// shows line `k`, and what lies next below it as well, which is an older line
/// or the beginning of the room.
pub closed spec fn spec_closes(line: u64, met: Seq<u64>, created: bool, k: u64) -> bool {
    &&& k == line || k < line && met.contains(k)
    &&& created || spec_shows_older(met, k)
}

/// HF-4. What an answer means for the gap of `line`. The beginning of the room
/// comes first, then an older line, then the token.
pub closed spec fn spec_page_does(
    record: RecordModel,
    line: u64,
    met: Seq<u64>,
    created: bool,
    next: Next,
) -> After {
    if !spec_open(record, line) {
        After::NoSuchGap
    } else if created {
        After::Began
    } else if spec_shows_older(met, line) {
        After::Joined
    } else if next is Other {
        After::GoesOn
    } else {
        After::Edge
    }
}

/// HF-4. The record after an answer.
pub closed spec fn spec_paged(
    record: RecordModel,
    line: u64,
    times: Seq<u64>,
    met: Seq<u64>,
    created: bool,
    next: Next,
    newest: Option<u64>,
) -> RecordModel {
    match spec_page_does(record, line, met, created, next) {
        After::NoSuchGap => record,
        After::Joined | After::Began => RecordModel {
            gaps: record.gaps.filter(|gap: GapAt| !spec_closes(line, met, created, gap.line)),
            ..record
        },
        After::GoesOn | After::Edge => RecordModel {
            gaps: record.gaps.map_values(
                |gap: GapAt|
                    if gap.line == line {
                        GapAt { line, reached_ms: spec_reached(gap.reached_ms, times, newest) }
                    } else {
                        gap
                    },
            ),
            ..record
        },
    }
}

/// HF-10. How many whole months ago the time is that a gap's line reaches; none
/// for a time ahead of the clock.
pub closed spec fn spec_month(room: Waits, now_ms: u64) -> int {
    if room.reached_ms >= now_ms {
        0
    } else {
        (now_ms - room.reached_ms) / MONTH_MS as int
    }
}

/// HF-10. How far back a room stands in the order: the months, or the hundreds
/// of pages it took in this run where those are more.
pub closed spec fn spec_standing(room: Waits, now_ms: u64) -> int {
    let hundreds = room.pages as int / PAGES_A_MONTH as int;
    if hundreds > spec_month(room, now_ms) {
        hundreds
    } else {
        spec_month(room, now_ms)
    }
}

/// HF-10. Whether a room may be asked for.
pub open spec fn spec_ready(room: Waits, now_ms: u64) -> bool {
    room.not_before_ms <= now_ms
}

/// HF-10. Whether the room at place `i` goes before the one at place `k`.
pub closed spec fn spec_ahead(rooms: Seq<Waits>, now_ms: u64, i: int, k: int) -> bool {
    let (one, other) = (rooms[i], rooms[k]);
    if spec_standing(one, now_ms) != spec_standing(other, now_ms) {
        spec_standing(one, now_ms) < spec_standing(other, now_ms)
    } else if one.first != other.first {
        one.first
    } else if one.active_ms != other.active_ms {
        one.active_ms > other.active_ms
    } else {
        i < k
    }
}

/// HF-11. The pause after an answer: 3 to 5 seconds, or twice as long as the
/// answer took, and never more than a minute.
pub closed spec fn spec_pause(took_ms: u64, seed: u64) -> int {
    let drawn = spec_delay_in(seed, PAUSE_LEAST_MS, PAUSE_MOST_MS) as int;
    let slow = 2 * took_ms;
    let longer = if slow > drawn {
        slow
    } else {
        drawn
    };
    if longer > PAUSE_LONGEST_MS {
        PAUSE_LONGEST_MS as int
    } else {
        longer
    }
}

/// HF-11. What is left at `now_ms` of a pause that began at `from_ms`. Nothing
/// where the clock stands before its beginning, since it was set back then.
pub closed spec fn spec_left(now_ms: u64, from_ms: u64, pause: int) -> int {
    if from_ms <= now_ms < from_ms + pause {
        from_ms + pause - now_ms
    } else {
        0
    }
}

/// HF-11. How long the account waits before it asks again.
pub closed spec fn spec_pace(now_ms: u64, last: Option<Answered>, user: User, seed: u64) -> int {
    let after_answer = match last {
        Some(last) => spec_left(now_ms, last.at_ms, spec_pause(last.took_ms, seed)),
        None => 0,
    };
    let after_user = match user {
        User::Never => 0,
        User::Now => AFTER_USER_MS as int,
        User::Until(end_ms) => spec_left(now_ms, end_ms, AFTER_USER_MS as int),
    };
    if after_answer >= after_user {
        after_answer
    } else {
        after_user
    }
}

/// HF-12. How long a room waits after so many failures one after the other.
pub closed spec fn spec_again_in(failures: u32) -> u64
    decreases failures,
{
    if failures == 0 {
        0
    } else if failures == 1 {
        AGAIN_FIRST_MS
    } else {
        let before = spec_again_in((failures - 1) as u32);
        if 2 * before > AGAIN_MOST_MS {
            AGAIN_MOST_MS
        } else {
            (2 * before) as u64
        }
    }
}

/// HF-16. The moment `wait_ms` after `from_ms`, as far as a `u64` goes, or 0
/// where that is further ahead of the clock than the whole wait: the clock was
/// set back then.
pub open spec fn spec_until(now_ms: u64, from_ms: u64, wait_ms: u64) -> u64 {
    if from_ms > now_ms {
        0
    } else if from_ms + wait_ms > u64::MAX {
        u64::MAX
    } else {
        (from_ms + wait_ms) as u64
    }
}

/// HF-12. What follows from a request that failed.
pub closed spec fn spec_trouble(status: Option<u16>, asked: Asked) -> Trouble {
    match (status, asked) {
        (Some(403), _) => Trouble::Refused,
        // To `/context` it may mean the event alone.
        (Some(404), Asked::Given | Asked::Fresh) => Trouble::Refused,
        (Some(400), Asked::Given) => Trouble::Token,
        _ => Trouble::Later,
    }
}

/// HF-1. A room as its homeserver has it for the account, and what the index
/// holds of it. An event is named by its place in the room's order, the oldest
/// first; messages and other events alike have one.
pub ghost struct Room {
    /// The time that each event carries.
    pub times: Seq<u64>,
    /// Whether the event at a place came to the index with what a line has: a
    /// sync's part that went through [`Record::synced`], or a page that went
    /// through [`Record::paged`].
    pub held: spec_fn(int) -> bool,
    /// Whether the index has a note that the event at a place is in a line. It
    /// may note fewer events than it holds.
    pub noted: spec_fn(u64, int) -> bool,
    /// How many events the homeserver takes the syncs to have dealt with: they
    /// brought each, or said that they left some out.
    pub seen: int,
    /// Whether a sync went by of which the index does not know.
    pub lost: bool,
    /// The record.
    pub record: RecordModel,
    /// Where the gap of a line begins: the place of the oldest event that a sync
    /// or a page of the line brought. What the gap stands for is below it.
    pub lows: Map<u64, int>,
}

/// HF-1. What can happen to a room.
pub ghost enum Happening {
    /// Events arrive at the homeserver, with these times.
    Arrives {
        /// The times, the oldest event first.
        times: Seq<u64>,
    },
    /// A sync brings the events from place `from` up to `to`, and the index
    /// takes them in: [`Record::synced`].
    Synced {
        /// The place of the first event it brings.
        from: int,
        /// The place after the last one.
        to: int,
        /// Which of them the index notes in the top line.
        notes: spec_fn(int) -> bool,
        /// How what came stands to the top line.
        top: Top,
        /// Whether the homeserver says that it left some out before them.
        limited: bool,
        /// Whether the shell says that an update may have been missed.
        broken: bool,
        /// The clock.
        now_ms: u64,
    },
    /// A sync deals with the events up to `to`, and the index never hears of
    /// it: an update was dropped or put in no line, or the process crashed.
    Unheard {
        /// The place after the last event that the sync dealt with.
        to: int,
    },
    /// The shell calls [`Record::synced`] without a sync, with `broken`: at the
    /// start after a crash, or once an update was dropped or put in no line.
    Renewed {
        /// The clock.
        now_ms: u64,
    },
    /// An answer to the request for the gap of `line` holds the events from
    /// place `from` up to `to`, and the index takes them in:
    /// [`Record::paged`].
    Paged {
        /// The line whose gap it is for.
        line: u64,
        /// The place of its oldest event.
        from: int,
        /// The place after its newest one.
        to: int,
        /// Which of them the index notes in the line.
        notes: spec_fn(int) -> bool,
        /// The lines that its events are noted in already.
        met: Seq<u64>,
        /// Whether it reaches the event that created the room.
        created: bool,
        /// The token it names.
        next: Next,
        /// The clock, where the request named no token.
        newest: Option<u64>,
    },
}

/// HF-1. The room at the moment it is first followed: `seen` of its events went
/// by in syncs, and the index holds none in line.
pub open spec fn spec_followed(times: Seq<u64>, seen: int, now_ms: u64) -> Room {
    Room {
        times,
        held: |place: int| false,
        noted: |line: u64, place: int| false,
        seen,
        lost: false,
        record: spec_begin(now_ms),
        lows: Map::empty().insert(1, seen),
    }
}

/// HF-1. Whether no event is noted in a line.
pub open spec fn spec_blank(room: Room, line: u64) -> bool {
    forall|place: int| !#[trigger] (room.noted)(line, place)
}

/// HF-1. Whether one of the events from place `from` up to `to` is noted in a
/// line.
pub open spec fn spec_shares(room: Room, line: u64, from: int, to: int) -> bool {
    exists|place: int| from <= place < to && #[trigger] (room.noted)(line, place)
}

/// HF-1. The times of the events from place `from` up to `to`, the newest
/// first, as an answer has them.
pub open spec fn spec_times(room: Room, from: int, to: int) -> Seq<u64> {
    Seq::new((to - from) as nat, |i: int| room.times[to - 1 - i])
}

/// HF-1. What is asked of the homeserver: a sync that does not call itself
/// limited begins no later than where the one before ended, so that nothing is
/// left out between them, and a page is all that lies between its two ends. A
/// sync may also be an older one that comes late.
pub open spec fn spec_server_can(room: Room, step: Happening) -> bool {
    let end = room.times.len() as int;
    match step {
        Happening::Arrives { times } => true,
        Happening::Synced { from, to, limited, .. } => {
            &&& 0 <= from <= to <= end
            &&& !limited ==> from <= room.seen
        },
        Happening::Unheard { to } => room.seen <= to <= end,
        Happening::Renewed { .. } => true,
        Happening::Paged { from, to, created, .. } => {
            &&& 0 <= from <= to <= end
            &&& created ==> from == 0
        },
    }
}

/// HF-1. What is asked of the shell: it says truly how a sync stands to the top
/// line and which lines a page shows, it says `broken` after an update it
/// missed, it lets no sync that comes late speak for a blank top line or for an
/// update that was missed, and it goes on from a token at the lower end of the
/// gap's own line.
pub open spec fn spec_shell_can(room: Room, step: Happening) -> bool {
    match step {
        Happening::Arrives { .. } | Happening::Unheard { .. } | Happening::Renewed { .. } => true,
        Happening::Synced { from, to, top, limited, broken, .. } => {
            let line = room.record.top;
            &&& top is Blank <==> spec_blank(room, line)
            &&& top is Met ==> spec_shares(room, line, from, to)
            &&& room.lost ==> broken
            &&& top is Blank || room.lost ==> room.seen
                <= to
            // What goes into the top line reaches up to where its gap begins. Of
            // a sync and a request without a token whose answers cross, the older
            // one is taken in first, or reaches up to the newer one.
            &&& !spec_begins(top, limited, broken) && from < to && spec_open(room.record, line)
                ==> room.lows[line] <= to
        },
        Happening::Paged { line, from, to, notes, met, created, newest, .. } => spec_open(
            room.record,
            line,
        ) ==> {
            &&& room.lows[line]
                <= to
            // Its token is where the gap begins, or in the line above that.
            &&& newest is None && from < to ==> to <= room.lows[line] || exists|place: int|
                to <= place + 1 && #[trigger] (room.noted)(
                    line,
                    place,
                )
            // A request without a token is made for a blank line alone. The line
            // gets one of the page's events, unless others have them all.
            &&& newest is Some ==> {
                &&& spec_blank(room, line)
                &&& from < to ==> spec_closes(line, met, created, line) || exists|place: int|
                    from <= place < to && #[trigger] notes(place)
            }
            &&& forall|i: int|
                0 <= i < met.len() && #[trigger] met[i] < line ==> spec_shares(
                    room,
                    met[i],
                    from,
                    to,
                )
        },
    }
}

/// HF-1. Whether a step can follow.
pub open spec fn spec_can(room: Room, step: Happening) -> bool {
    spec_server_can(room, step) && spec_shell_can(room, step)
}

/// HF-1. The notes after those of the events from place `from` up to `to` that
/// `notes` names were put in a line. A note is never taken back.
pub open spec fn spec_noting(
    room: Room,
    line: u64,
    from: int,
    to: int,
    notes: spec_fn(int) -> bool,
) -> spec_fn(u64, int) -> bool {
    |k: u64, place: int| (room.noted)(k, place) || k == line && from <= place < to && notes(place)
}

/// HF-1. The lesser of two places.
pub open spec fn spec_lesser(a: int, b: int) -> int {
    if a <= b {
        a
    } else {
        b
    }
}

/// HF-1. The room after one more step.
pub open spec fn spec_step(room: Room, step: Happening) -> Room {
    match step {
        Happening::Arrives { times } => Room { times: room.times + times, ..room },
        Happening::Unheard { to } => Room { seen: to, lost: true, ..room },
        Happening::Synced { from, to, notes, top, limited, broken, now_ms } => {
            let record = spec_synced(room.record, top, limited, broken, now_ms);
            Room {
                times: room.times,
                held: |place: int| (room.held)(place) || from <= place < to,
                noted: spec_noting(room, record.top, from, to, notes),
                seen: if to > room.seen {
                    to
                } else {
                    room.seen
                },
                lost: false,
                record,
                lows: if spec_begins(top, limited, broken) {
                    room.lows.insert(record.top, from)
                } else if from < to {
                    room.lows.insert(record.top, spec_lesser(room.lows[record.top], from))
                } else {
                    room.lows
                },
            }
        },
        Happening::Renewed { now_ms } => {
            let top = if spec_blank(room, room.record.top) {
                Top::Blank
            } else {
                Top::Apart
            };
            let record = spec_synced(room.record, top, false, true, now_ms);
            Room { lost: false, record, lows: room.lows.insert(record.top, room.seen), ..room }
        },
        Happening::Paged { line, from, to, notes, met, created, next, newest } => if !spec_open(
            room.record,
            line,
        ) {
            // The shell puts these events in no line.
            room
        } else {
            Room {
                held: |place: int| (room.held)(place) || from <= place < to,
                noted: spec_noting(room, line, from, to, notes),
                record: spec_paged(
                    room.record,
                    line,
                    spec_times(room, from, to),
                    met,
                    created,
                    next,
                    newest,
                ),
                lows: if newest is Some && from < to {
                    room.lows.insert(line, from)
                } else {
                    room.lows.insert(line, spec_lesser(room.lows[line], from))
                },
                ..room
            }
        },
    }
}

/// HF-1. The room after a run of steps.
pub open spec fn spec_run(start: Room, steps: Seq<Happening>) -> Room
    decreases steps.len(),
{
    if steps.len() == 0 {
        start
    } else {
        spec_step(spec_run(start, steps.drop_last()), steps.last())
    }
}

/// HF-1. Whether a run of steps can happen.
pub open spec fn spec_can_run(start: Room, steps: Seq<Happening>) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> spec_can_run(start, steps.drop_last()) && spec_can(
        spec_run(start, steps.drop_last()),
        steps.last(),
    )
}

/// HF-1. Whether an event should be in a line of the index by now: the syncs
/// that the index knows of have dealt with it, or the index holds a newer one.
pub open spec fn spec_due(room: Room, place: int) -> bool {
    &&& 0 <= place
    &&& !room.lost && place < room.seen || exists|newer: int|
        place < newer && #[trigger] (room.held)(newer)
}

/// HF-1. Whether an event is missing: it is due, and came in no line.
pub open spec fn spec_missing(room: Room, place: int) -> bool {
    spec_due(room, place) && !(room.held)(place)
}

/// HF-1. Whether an open gap on record stands for an event: that of a line
/// which the event is below.
pub open spec fn spec_on_record(room: Room, place: int) -> bool {
    exists|i: int|
        0 <= i < room.record.gaps.len() && place < room.lows[(#[trigger] room.record.gaps[i]).line]
}

/// HF-2. Whether events carry times in the order they stand in.
pub open spec fn spec_in_order(times: Seq<u64>) -> bool {
    forall|i: int, j: int| 0 <= i <= j < times.len() ==> #[trigger] times[i] <= #[trigger] times[j]
}

/// HF-2. Whether the clock is right at a step: it does not stand before the
/// time of an event that the homeserver has.
pub open spec fn spec_clock_right(room: Room, step: Happening) -> bool {
    match step {
        Happening::Arrives { times } => spec_in_order(room.times + times),
        Happening::Unheard { .. } => true,
        Happening::Synced { now_ms, .. }
        | Happening::Renewed { now_ms }
        | Happening::Paged { newest: Some(now_ms), .. } => forall|place: int|
            0 <= place < room.times.len() ==> #[trigger] room.times[place] <= now_ms,
        Happening::Paged { newest: None, .. } => true,
    }
}

/// HF-2. Whether the clock was right all through a run, and the events' times
/// were in order.
pub open spec fn spec_clock_right_run(start: Room, steps: Seq<Happening>) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> spec_clock_right_run(start, steps.drop_last()) && spec_clock_right(
        spec_run(start, steps.drop_last()),
        steps.last(),
    )
}

/// HF-6. Whether a step is a page of at least one event that goes on where the
/// open gap of its line begins.
pub open spec fn spec_goes_down(room: Room, step: Happening) -> bool {
    step matches Happening::Paged { line, from, to, newest, .. } && spec_open(room.record, line)
        && newest is None && from < to && to == room.lows[line]
}

/// HF-6. Whether every one of these steps is such a page.
pub open spec fn spec_all_go_down(start: Room, steps: Seq<Happening>) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> spec_all_go_down(start, steps.drop_last()) && spec_goes_down(
        spec_run(start, steps.drop_last()),
        steps.last(),
    )
}

/// HF-6. How much is left to fetch at most: for each open gap the events below
/// it, and one more.
pub open spec fn spec_to_fetch(gaps: Seq<GapAt>, lows: Map<u64, int>) -> int
    decreases gaps.len(),
{
    if gaps.len() == 0 {
        0
    } else {
        spec_to_fetch(gaps.drop_last(), lows) + lows[gaps.last().line] + 1
    }
}

/// Decides whether the index may hold text of a room.
///
/// HF-8: not where the setting is `off`, and else always, a setting never
/// chosen included. HF-14: the function has no precondition and never panics.
pub fn keeps(depth: Option<Depth>) -> (may: bool)
    ensures
        may == spec_keeps(depth),
        may <==> depth != Some(Depth::Off),
{
    !matches!(depth, Some(Depth::Off))
}

/// Decides how far back a room is fetched for an account whose fetching the
/// user may have cancelled: `depth` is the room's setting and `account` that of
/// the account outside any room, which a cancel sets to `arriving`.
///
/// HF-17: after a cancel, while the account's own setting is still that, no room
/// is fetched further back than what arrives, one that has a setting of its own
/// included, and one that nothing is kept of stays so. Else the room's setting
/// stands. HF-14: the function has no precondition and never panics.
pub fn after_cancel(depth: Option<Depth>, account: Option<Depth>, cancelled: bool) -> (left: Option<
    Depth,
>)
    ensures
        !cancelled || account != Some(Depth::Arriving) ==> left == depth,
        cancelled && account == Some(Depth::Arriving) ==> {
            &&& depth == Some(Depth::Off) ==> left == Some(Depth::Off)
            &&& depth != Some(Depth::Off) ==> left == Some(Depth::Arriving)
        },
        spec_keeps(left) == spec_keeps(depth),
{
    if cancelled && matches!(account, Some(Depth::Arriving)) && !matches!(depth, Some(Depth::Off)) {
        Some(Depth::Arriving)
    } else {
        depth
    }
}

/// Decides down to where a room's old messages are to be fetched. `from_ms` is
/// the latest of three moments: since when what arrives counts
/// ([`arrives_from`], from the clock that [`Record::begin`] was given), when
/// *only what arrives* was chosen, and when the user last cancelled the
/// fetching.
///
/// HF-8: nothing until a depth was chosen; with *only what arrives*, what is
/// since `from_ms`, so that what a sync left out is fetched and nothing older;
/// for a number of days, what is since that many times 24 hours before now,
/// whatever `from_ms` says. HF-14: the function has no precondition and never
/// panics.
pub fn floor(depth: Option<Depth>, now_ms: u64, from_ms: u64) -> (floor: Floor)
    ensures
        floor == spec_floor(depth, now_ms, from_ms),
        floor is Nothing <==> depth is None || depth == Some(Depth::Off),
        depth == Some(Depth::Arriving) ==> floor == Floor::Since(from_ms),
        depth == Some(Depth::Everything) <==> floor is All,
        depth matches Some(Depth::Days(days)) ==> (floor matches Floor::Since(moment) && {
            &&& moment + days * 86_400_000 >= now_ms
            &&& moment > 0 ==> moment + days * 86_400_000 == now_ms
        }),
{
    match depth {
        None | Some(Depth::Off) => Floor::Nothing,
        Some(Depth::Arriving) => Floor::Since(from_ms),
        Some(Depth::Days(days)) => Floor::Since(now_ms.saturating_sub(u64::from(days) * DAY_MS)),
        Some(Depth::Everything) => Floor::All,
    }
}

/// Decides since when what arrives in a room counts, once a sync brought some of
/// it. `from_ms` is the moment so far, `top` how what came stands to the room's
/// top line, `oldest_ms` when the oldest event of the sync says that it was
/// sent, and `now_ms` the clock.
///
/// HF-18: with the first events of a line that held none, `now_ms` if the oldest
/// is from `from_ms` or before, for then all that was sent since came with it, and
/// what is missing before it is older. Else the moment stays. It never goes back.
/// HF-14: the function has no precondition and never panics.
pub fn arrives_from(from_ms: u64, top: Top, oldest_ms: Option<u64>, now_ms: u64) -> (from: u64)
    ensures
        from >= from_ms,
        from == from_ms || from == now_ms,
        !(top is Blank) || oldest_ms is None ==> from == from_ms,
        oldest_ms matches Some(oldest_ms) ==> {
            &&& oldest_ms > from_ms ==> from == from_ms
            &&& top is Blank && oldest_ms <= from_ms <= now_ms ==> from == now_ms
        },
{
    match (top, oldest_ms) {
        (Top::Blank, Some(oldest_ms)) if oldest_ms <= from_ms && from_ms <= now_ms => now_ms,
        _ => from_ms,
    }
}

/// Puts one more stored gap among these: into the row of its line, if that
/// claims more, or else into its place. It is looked for from the end, so that
/// rows that come in their order cost one look each.
fn note(gaps: &mut Vec<GapAt>, row: GapAt)
    requires
        spec_falling(old(gaps)@),
    ensures
        exists|at: int| #[trigger]
            spec_place(old(gaps)@, row, at) && final(gaps)@ == spec_put(old(gaps)@, row, at),
{
    let ghost was = gaps@;
    let mut at = gaps.len();
    while at > 0 && gaps[at - 1].line < row.line
        invariant
            at <= gaps.len(),
            gaps@ == was,
            forall|i: int| at <= i < was.len() ==> (#[trigger] was[i]).line < row.line,
        decreases at,
    {
        at -= 1;
    }
    if at > 0 && gaps[at - 1].line == row.line {
        assert(spec_place(was, row, at - 1));
        if gaps[at - 1].reached_ms < row.reached_ms {
            gaps.set(at - 1, row);
        }
    } else {
        assert(spec_place(was, row, at as int));
        gaps.insert(at, row);
    }
}

/// Whether one of these lines is older than `line`.
fn shows_older(met: &[u64], line: u64) -> (older: bool)
    ensures
        older == spec_shows_older(met@, line),
{
    let mut i = 0;
    while i < met.len()
        invariant
            i <= met.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] met[k] >= line,
        decreases met.len() - i,
    {
        if met[i] < line {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether a line is among these.
fn holds(met: &[u64], line: u64) -> (among: bool)
    ensures
        among == met@.contains(line),
{
    let mut i = 0;
    while i < met.len()
        invariant
            i <= met.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] met[k] != line,
        decreases met.len() - i,
    {
        if met[i] == line {
            return true;
        }
        i += 1;
    }
    false
}

/// HF-4. Whether a page from the gap of `line` closes the gap of line `k`.
fn closes(line: u64, met: &[u64], created: bool, k: u64) -> (shut: bool)
    ensures
        shut == spec_closes(line, met@, created, k),
{
    (k == line || k < line && holds(met, k)) && (created || shows_older(met, k))
}

/// HF-5. The moment down to which a line reaches after a page.
fn reached(reached_ms: u64, times: &[u64], newest: Option<u64>) -> (now_ms: u64)
    ensures
        now_ms == spec_reached(reached_ms, times@, newest),
{
    let before = match newest {
        Some(now_ms) => now_ms,
        None => reached_ms,
    };
    if times.len() < TAIL {
        return before;
    }
    let first = times.len() - TAIL;
    let ghost tail = spec_tail(times@);
    let mut latest = 0;
    let mut i = first;
    while i < times.len()
        invariant
            first <= i <= times.len(),
            tail == times@.skip(first as int),
            latest == spec_latest(tail.take(i - first)),
        decreases times.len() - i,
    {
        proof {
            assert(tail.take(i + 1 - first).drop_last() =~= tail.take(i - first));
        }
        if times[i] > latest {
            latest = times[i];
        }
        i += 1;
    }
    assert(tail.take(i - first) =~= tail);
    if latest < before {
        latest
    } else {
        before
    }
}

/// What the index knows to be missing of one room. It is kept in the index's
/// database: the number of the top line, and a row for each open gap.
pub struct Record {
    /// The number of the top line.
    top: u64,
    /// The open gaps, the newest line's first.
    gaps: Vec<GapAt>,
}

impl View for Record {
    type V = RecordModel;

    closed spec fn view(&self) -> RecordModel {
        RecordModel { top: self.top, gaps: self.gaps@ }
    }
}

impl Record {
    /// HF-7. A record is in order at all times.
    #[verifier::type_invariant]
    closed spec fn in_order(self) -> bool {
        spec_orderly(self@)
    }

    /// The record of a room that is followed from now on.
    ///
    /// HF-7: the top line is line 1, which holds no event yet, and all below it
    /// is missing, so nothing is claimed for the time before `now_ms`. HF-14:
    /// the function has no precondition and never panics.
    pub fn begin(now_ms: u64) -> (record: Record)
        ensures
            record@ == spec_begin(now_ms),
            record@.top == 1,
            record@.gaps == seq![GapAt { line: 1, reached_ms: now_ms }],
    {
        let gaps = vec![GapAt { line: 1, reached_ms: now_ms }];
        assert(gaps@ =~= seq![GapAt { line: 1, reached_ms: now_ms }]);
        Record { top: 1, gaps }
    }

    /// The record that the database holds, whatever it says.
    ///
    /// HF-7: what was written with [`Record::top`] and [`Record::gaps`] comes
    /// back as it was, in whatever order the rows are read. Of rows that no
    /// record has, none is dropped: of two for one line the later moment
    /// counts, and a line above the top becomes the top. HF-14: the function
    /// has no precondition and never panics.
    pub fn restored(top: u64, rows: &[GapAt]) -> (record: Record)
        ensures
            spec_restored(top, rows@, record@),
            spec_orderly(record@),
            // No line is forgotten, and none is made up.
            forall|line: u64|
                #![trigger spec_open(record@, line)]
                spec_open(record@, line) <==> exists|i: int|
                    0 <= i < rows.len() && (#[trigger] rows[i]).line == line,
            rows.len() == 0 ==> record@.gaps.len() == 0 && record@.top == top,
    {
        hide(spec_restored);
        let mut highest = top;
        let mut gaps: Vec<GapAt> = Vec::new();
        proof {
            lemma_restored_none(top);
        }
        assert(rows@.take(0) =~= seq![]);
        let mut i = 0;
        while i < rows.len()
            invariant
                i <= rows.len(),
                spec_restored(top, rows@.take(i as int), RecordModel { top: highest, gaps: gaps@ }),
            decreases rows.len() - i,
        {
            let row = rows[i];
            let ghost before = RecordModel { top: highest, gaps: gaps@ };
            proof {
                lemma_restored_is(top, rows@.take(i as int), before);
            }
            if row.line > highest {
                highest = row.line;
            }
            note(&mut gaps, row);
            proof {
                let at = choose|at: int| #[trigger]
                    spec_place(before.gaps, row, at) && gaps@ == spec_put(before.gaps, row, at);
                lemma_restored_step(
                    top,
                    rows@.take(i as int),
                    row,
                    before,
                    RecordModel { top: highest, gaps: gaps@ },
                    at,
                );
                assert(rows@.take(i + 1) =~= rows@.take(i as int).push(row));
            }
            i += 1;
        }
        proof {
            assert(rows@.take(i as int) =~= rows@);
            let record = RecordModel { top: highest, gaps: gaps@ };
            lemma_restored_lines(top, rows@, record);
            lemma_restored_is(top, rows@, record);
        }
        Record { top: highest, gaps }
    }

    /// The number of the top line, which what a sync brings belongs to.
    ///
    /// HF-7: it is written to the database beside the gaps.
    pub fn top(&self) -> (top: u64)
        ensures
            top == self@.top,
    {
        self.top
    }

    /// The open gaps, the newest line's first: the rows that the database is to
    /// hold.
    ///
    /// HF-7: they go down by their lines, and none is above the top line.
    pub fn gaps(&self) -> (gaps: &[GapAt])
        ensures
            gaps@ == self@.gaps,
            spec_orderly(self@),
            forall|i: int|
                #![trigger gaps[i]]
                0 < i < gaps.len() ==> gaps[i].line < gaps[i - 1].line,
            gaps.len() > 0 ==> gaps[0].line <= self@.top,
    {
        proof {
            use_type_invariant(self);
        }
        self.gaps.as_slice()
    }

    /// Takes in what a sync brought of the room and answers whether a new line
    /// begins. What came is in the top line then, old or new. For a new line,
    /// and for the first events of one that held none, the shell keeps the
    /// `prev_batch` of the sync as the token of the top line's gap.
    ///
    /// `limited` is what the homeserver says: it left some out before them.
    /// `broken` says that the index may have missed an update since the call
    /// before: one was dropped or put in no line, or the last run ended in a
    /// crash. After any of these the shell calls this at once for every room that
    /// it can concern, with nothing brought. `now_ms` is the clock.
    ///
    /// - HF-3: a new line begins exactly when something may be missing between
    ///   the top line and what came: it is limited or broken, and nothing of it
    ///   is in the top line already. Its gap is on record from then on, and
    ///   every other one stays as it was, but that of a top line that never
    ///   held an event, which the new one replaces.
    /// - HF-14: the function has no precondition and never panics. Once the
    ///   greatest number is reached, the top line is given up for a new one of
    ///   that number.
    pub fn synced(&mut self, top: Top, limited: bool, broken: bool, now_ms: u64) -> (begins: bool)
        ensures
            begins == spec_begins(top, limited, broken),
            final(self)@ == spec_synced(old(self)@, top, limited, broken, now_ms),
            // When it does.
            top is Met ==> !begins,
            !limited && !broken ==> !begins,
            limited && (top is Apart || top is Blank) ==> begins,
            broken && (top is Apart || top is Blank) ==> begins,
            // What it changes.
            !begins ==> final(self)@ == old(self)@,
            begins ==> final(self)@.gaps.len() > 0 && final(self)@.gaps[0] == (GapAt {
                line: final(self)@.top,
                reached_ms: now_ms,
            }),
            begins && old(self)@.top < u64::MAX ==> final(self)@.top == old(self)@.top + 1,
            begins && top is Apart && old(self)@.top < u64::MAX ==> final(self)@.gaps.skip(1)
                == old(self)@.gaps,
            begins && top is Blank && old(self)@.top < u64::MAX ==> !spec_open(
                final(self)@,
                old(self)@.top,
            ),
            forall|i: int|
                0 <= i < old(self)@.gaps.len() && (#[trigger] old(self)@.gaps[i]).line != old(
                    self,
                )@.top ==> final(self)@.gaps.contains(old(self)@.gaps[i]),
    {
        proof {
            use_type_invariant(&*self);
        }
        if matches!(top, Top::Met) || !(limited || broken) {
            return false;
        }
        let given_up = matches!(top, Top::Blank) || self.top == u64::MAX;
        let line = self.top.saturating_add(1);
        let mut first = 0;
        if given_up && !self.gaps.is_empty() && self.gaps[0].line == self.top {
            first = 1;
        }
        let mut gaps = Vec::new();
        gaps.push(GapAt { line, reached_ms: now_ms });
        let ghost kept = self@.gaps.skip(first as int);
        let mut i = first;
        while i < self.gaps.len()
            invariant
                first <= i <= self.gaps.len(),
                kept == self.gaps@.skip(first as int),
                gaps@ == seq![GapAt { line, reached_ms: now_ms }] + kept.take(i - first),
            decreases self.gaps.len() - i,
        {
            gaps.push(self.gaps[i]);
            i += 1;
        }
        proof {
            let after = spec_begun(self@, top, now_ms);
            assert(after.gaps =~= gaps@);
            assert forall|i: int|
                0 <= i < self@.gaps.len() && (#[trigger] self@.gaps[i]).line
                    != self@.top implies after.gaps.contains(self@.gaps[i]) by {
                assert(after.gaps[i + 1 - first] == self@.gaps[i]);
            }
        }
        *self = Record { top: line, gaps };
        true
    }

    /// Takes in one answer to the request for the gap of `line` and says what
    /// became of the gap. Its events belong to line `line` then, but those that
    /// were in a line already stay in that; after [`After::NoSuchGap`] they
    /// belong to no line.
    ///
    /// `times` are the times of all the page's events, of whatever kind, as the
    /// answer has them, the newest first. `met` are the lines that events of the
    /// page are noted in, in any order and as often as it comes. `created` says
    /// that the room's `m.room.create` is in the page, or in line `line`
    /// already. `newest` is the clock when the answer came where the request
    /// named no token, and `None` where it named one.
    ///
    /// - HF-4: a page is one unbroken run, so it closes the gaps that it shows
    ///   whole, and no other: that of `line` if an older line is in the page, and
    ///   that of each older line in it below which it has another one. With
    ///   `created` it closes the gap of `line` and of every older line in it. A
    ///   gap that it does not close stays as it was.
    /// - HF-4: an answer without a new token that shows neither an older line nor
    ///   the beginning closes nothing.
    /// - HF-5: while the gap is open, the line reaches down to the latest of the
    ///   page's last five times, and never less far than before; a page of fewer
    ///   than five events changes nothing about it. After a request without a
    ///   token the clock stands for how far it reached before.
    /// - HF-14: the function has no precondition and never panics.
    pub fn paged(
        &mut self,
        line: u64,
        times: &[u64],
        met: &[u64],
        created: bool,
        next: Next,
        newest: Option<u64>,
    ) -> (after: After)
        ensures
            after == spec_page_does(old(self)@, line, met@, created, next),
            final(self)@ == spec_paged(old(self)@, line, times@, met@, created, next, newest),
            // HF-4. Which of the five it is.
            after is NoSuchGap <==> !spec_open(old(self)@, line),
            after is Began <==> spec_open(old(self)@, line) && created,
            after is Joined <==> spec_open(old(self)@, line) && !created && exists|i: int|
                0 <= i < met.len() && #[trigger] met[i] < line,
            after is GoesOn ==> next is Other,
            after is Edge ==> next is None || next is Same,
            // HF-4. What becomes of the gap itself.
            final(self)@.top == old(self)@.top,
            after is NoSuchGap ==> final(self)@ == old(self)@,
            after is GoesOn || after is Edge <==> spec_open(final(self)@, line),
            after is GoesOn || after is Edge ==> final(self)@.gaps.len() == old(self)@.gaps.len(),
            // HF-4. What becomes of the others. None is made up, or changed.
            forall|gap: GapAt| #[trigger]
                final(self)@.gaps.contains(gap) && gap.line != line ==> old(self)@.gaps.contains(
                    gap,
                ),
            // One whose line is not in the page stays, and that of a newer line.
            forall|i: int|
                0 <= i < old(self)@.gaps.len() && (#[trigger] old(self)@.gaps[i]).line != line && (
                old(self)@.gaps[i].line > line || !met@.contains(old(self)@.gaps[i].line))
                    ==> final(self)@.gaps.contains(old(self)@.gaps[i]),
            // So does that of the oldest line in the page, short of the beginning.
            !created ==> forall|i: int|
                0 <= i < old(self)@.gaps.len() && (#[trigger] old(self)@.gaps[i]).line != line && (
                forall|j: int| 0 <= j < met.len() ==> #[trigger] met[j] >= old(self)@.gaps[i].line)
                    ==> final(self)@.gaps.contains(old(self)@.gaps[i]),
            // Every other line in it has none left.
            !(after is NoSuchGap) ==> forall|i: int, j: int|
                0 <= i < met.len() && 0 <= j < met.len() && #[trigger] met[i] < #[trigger] met[j]
                    && met[j] <= line ==> !spec_open(final(self)@, met[j]),
            after is Began ==> forall|j: int|
                0 <= j < met.len() && #[trigger] met[j] <= line ==> !spec_open(
                    final(self)@,
                    met[j],
                ),
            // HF-5. How far the line reaches.
            after is GoesOn || after is Edge ==> forall|i: int, k: int|
                #![trigger old(self)@.gaps[i], final(self)@.gaps[k]]
                0 <= i < old(self)@.gaps.len() && 0 <= k < final(self)@.gaps.len() && old(
                    self,
                )@.gaps[i].line == line && final(self)@.gaps[k].line == line ==> spec_page_reaches(
                    match newest {
                        Some(now_ms) => now_ms,
                        None => old(self)@.gaps[i].reached_ms,
                    },
                    times@,
                    final(self)@.gaps[k].reached_ms,
                ),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost was = self@;
        let mut at = 0;
        while at < self.gaps.len() && self.gaps[at].line != line
            invariant
                at <= self.gaps.len(),
                forall|i: int| 0 <= i < at ==> (#[trigger] self.gaps@[i]).line != line,
            decreases self.gaps.len() - at,
        {
            at += 1;
        }
        if at == self.gaps.len() {
            return After::NoSuchGap;
        }
        assert(was.gaps[at as int].line == line);
        let closing = created || shows_older(met, line);
        let ghost stays = |gap: GapAt| !spec_closes(line, met@, created, gap.line);
        let ghost moved = |gap: GapAt|
            if gap.line == line {
                GapAt { line, reached_ms: spec_reached(gap.reached_ms, times@, newest) }
            } else {
                gap
            };
        let mut gaps = Vec::new();
        let mut i = 0;
        while i < self.gaps.len()
            invariant
                i <= self.gaps.len(),
                was.gaps == self.gaps@,
                stays == |gap: GapAt| !spec_closes(line, met@, created, gap.line),
                moved == |gap: GapAt|
                    if gap.line == line {
                        GapAt { line, reached_ms: spec_reached(gap.reached_ms, times@, newest) }
                    } else {
                        gap
                    },
                closing ==> gaps@ == was.gaps.take(i as int).filter(stays),
                !closing ==> gaps@ == was.gaps.take(i as int).map_values(moved),
            decreases self.gaps.len() - i,
        {
            let gap = self.gaps[i];
            proof {
                lemma_filter_push(was.gaps, stays, i as int);
                assert(was.gaps.take(i + 1).map_values(moved) =~= was.gaps.take(
                    i as int,
                ).map_values(moved).push(moved(gap)));
            }
            if !closing && gap.line == line {
                gaps.push(GapAt { line, reached_ms: reached(gap.reached_ms, times, newest) });
            } else if !closing || !closes(line, met, created, gap.line) {
                gaps.push(gap);
            }
            i += 1;
        }
        proof {
            assert(was.gaps.take(i as int) =~= was.gaps);
            lemma_paged(was, line, times@, met@, created, next, newest);
            let now = spec_paged(was, line, times@, met@, created, next, newest);
            assert(now.gaps == gaps@);
            if closing {
                lemma_shut_all(was, now, line, met@, created);
            } else {
                assert forall|i: int|
                    0 <= i < was.gaps.len() && (#[trigger] was.gaps[i]).line
                        != line implies now.gaps.contains(was.gaps[i]) by {
                    assert(now.gaps[i] == was.gaps[i]);
                }
                assert forall|i: int, k: int|
                    #![trigger was.gaps[i], now.gaps[k]]
                    0 <= i < was.gaps.len() && 0 <= k < now.gaps.len() && was.gaps[i].line == line
                        && now.gaps[k].line == line implies spec_page_reaches(
                    match newest {
                        Some(now_ms) => now_ms,
                        None => was.gaps[i].reached_ms,
                    },
                    times@,
                    now.gaps[k].reached_ms,
                ) by {
                    assert(now.gaps[k] == moved(was.gaps[k]));
                    assert(i == k);
                    lemma_reaches(was.gaps[i].reached_ms, times@, newest);
                }
            }
        }
        *self = Record { top: self.top, gaps };
        if created {
            After::Began
        } else if closing {
            After::Joined
        } else if matches!(next, Next::Other) {
            After::GoesOn
        } else {
            After::Edge
        }
    }

    /// The gap to fetch: the newest whose line does not reach down to `floor`.
    ///
    /// HF-8: `None` exactly when there is none, so what lies below the floor is
    /// not fetched, and with [`Floor::Nothing`] nothing is. HF-14: the function
    /// has no precondition and never panics.
    pub fn wanted(&self, floor: Floor) -> (gap: Option<GapAt>)
        ensures
            gap == spec_wanted(self@.gaps, floor),
            floor is Nothing ==> gap is None,
            floor is All ==> (gap is None <==> self@.gaps.len() == 0),
            floor is All && self@.gaps.len() > 0 ==> gap == Some(self@.gaps[0]),
            floor matches Floor::Since(moment) ==> {
                &&& gap is None <==> forall|i: int|
                    0 <= i < self@.gaps.len() ==> (#[trigger] self@.gaps[i]).reached_ms <= moment
                &&& gap matches Some(gap) ==> gap.reached_ms > moment && forall|i: int|
                    0 <= i < self@.gaps.len() && (#[trigger] self@.gaps[i]).line > gap.line
                        ==> self@.gaps[i].reached_ms <= moment
            },
            gap matches Some(gap) ==> self@.gaps.contains(gap),
    {
        proof {
            use_type_invariant(self);
        }
        assert(self@.gaps.skip(0) =~= self@.gaps);
        let mut i = 0;
        while i < self.gaps.len()
            invariant
                i <= self.gaps.len(),
                spec_orderly(self@),
                self@.gaps == self.gaps@,
                spec_wanted(self@.gaps, floor) == spec_wanted(self@.gaps.skip(i as int), floor),
                forall|k: int| 0 <= k < i ==> !spec_above(#[trigger] self@.gaps[k], floor),
            decreases self.gaps.len() - i,
        {
            let gap = self.gaps[i];
            let above = match floor {
                Floor::Nothing => false,
                Floor::Since(moment) => gap.reached_ms > moment,
                Floor::All => true,
            };
            if above {
                return Some(gap);
            }
            proof {
                assert(self@.gaps.skip(i as int).drop_first() =~= self@.gaps.skip(i + 1));
            }
            i += 1;
        }
        None
    }

    /// Since when nothing of the room is missing, up to the latest sync that
    /// the index knows of.
    ///
    /// HF-9: `Whole` exactly when no gap is open, and else the latest moment
    /// that a gap's line reaches down to. That this is true is HF-2. HF-14: the
    /// function has no precondition and never panics.
    pub fn covers(&self) -> (cover: Cover)
        ensures
            cover == spec_covers(self@.gaps),
            cover is Whole <==> self@.gaps.len() == 0,
            cover matches Cover::Since(moment) ==> {
                &&& forall|i: int|
                    0 <= i < self@.gaps.len() ==> (#[trigger] self@.gaps[i]).reached_ms <= moment
                &&& exists|i: int|
                    0 <= i < self@.gaps.len() && (#[trigger] self@.gaps[i]).reached_ms == moment
            },
    {
        let ghost all = self@.gaps.map_values(|gap: GapAt| Cover::Since(gap.reached_ms));
        let mut cover = Cover::Whole;
        let mut i = 0;
        while i < self.gaps.len()
            invariant
                i <= self.gaps.len(),
                all == self.gaps@.map_values(|gap: GapAt| Cover::Since(gap.reached_ms)),
                cover == spec_covers_all(all.take(i as int)),
            decreases self.gaps.len() - i,
        {
            proof {
                assert(all.take(i + 1).drop_last() =~= all.take(i as int));
            }
            cover = both(cover, Cover::Since(self.gaps[i].reached_ms));
            i += 1;
        }
        proof {
            assert(all.take(i as int) =~= all);
            lemma_covers_all(all);
            if let Cover::Since(moment) = cover {
                assert forall|i: int| 0 <= i < self@.gaps.len() implies (
                #[trigger] self@.gaps[i]).reached_ms <= moment by {
                    assert(all[i] == Cover::Since(self@.gaps[i].reached_ms));
                }
            }
        }
        cover
    }
}

/// HF-5. How far a line reaches after a page, in terms of the times in it:
/// `now` against `before`.
pub open spec fn spec_page_reaches(before: u64, times: Seq<u64>, now: u64) -> bool {
    let tail = spec_tail(times);
    // Never less far than before, and by fewer than five events as far as
    // before.
    &&& now <= before
    &&& times.len() < 5 ==> now
        == before
    // Further only as far as one of the last five says and none contradicts, so
    // four that are forged change nothing; and further once all are older.
    &&& now < before ==> tail.contains(now) && forall|i: int|
        0 <= i < tail.len() ==> #[trigger] tail[i] <= now
    &&& times.len() >= 5 && (forall|i: int| 0 <= i < tail.len() ==> #[trigger] tail[i] < before)
        ==> now < before
}

/// HF-9. Since when nothing is missing in two places together.
fn both(one: Cover, other: Cover) -> (cover: Cover)
    ensures
        cover == spec_both(one, other),
{
    match (one, other) {
        (Cover::Whole, _) => other,
        (_, Cover::Whole) => one,
        (Cover::Since(a), Cover::Since(b)) => Cover::Since(
            if a > b {
                a
            } else {
                b
            },
        ),
    }
}

/// Since when nothing is missing in all of these rooms together.
///
/// HF-9: the latest moment that one of them has, and `Whole` exactly when each
/// is, so also of no room. HF-14: the function has no precondition and never
/// panics.
pub fn covers_all(rooms: &[Cover]) -> (cover: Cover)
    ensures
        cover == spec_covers_all(rooms@),
        cover is Whole <==> forall|i: int| 0 <= i < rooms.len() ==> #[trigger] rooms[i] is Whole,
        cover matches Cover::Since(moment) ==> {
            &&& exists|i: int| 0 <= i < rooms.len() && #[trigger] rooms[i] == cover
            &&& forall|i: int|
                0 <= i < rooms.len() ==> (#[trigger] rooms[i] matches Cover::Since(other) ==> other
                    <= moment)
        },
{
    let mut cover = Cover::Whole;
    let mut i = 0;
    while i < rooms.len()
        invariant
            i <= rooms.len(),
            cover == spec_covers_all(rooms@.take(i as int)),
        decreases rooms.len() - i,
    {
        proof {
            assert(rooms@.take(i + 1).drop_last() =~= rooms@.take(i as int));
        }
        cover = both(cover, rooms[i]);
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
        lemma_covers_all(rooms@);
    }
    cover
}

/// HF-10. How far back a room stands in the order.
fn standing(room: Waits, now_ms: u64) -> (months: u64)
    ensures
        months == spec_standing(room, now_ms),
{
    let months = now_ms.saturating_sub(room.reached_ms) / MONTH_MS;
    let hundreds = u64::from(room.pages / PAGES_A_MONTH);
    if hundreds > months {
        hundreds
    } else {
        months
    }
}

/// HF-10. Whether the room at place `i` goes before the one at place `k`.
fn ahead(rooms: &[Waits], now_ms: u64, i: usize, k: usize) -> (goes: bool)
    requires
        i < rooms.len(),
        k < rooms.len(),
    ensures
        goes == spec_ahead(rooms@, now_ms, i as int, k as int),
{
    let (one, other) = (rooms[i], rooms[k]);
    let (nearer, farther) = (standing(one, now_ms), standing(other, now_ms));
    if nearer != farther {
        nearer < farther
    } else if one.first != other.first {
        one.first
    } else if one.active_ms != other.active_ms {
        one.active_ms > other.active_ms
    } else {
        i < k
    }
}

/// Chooses the room that is asked for next, of those with a gap to fetch.
///
/// - HF-10: only a room whose `not_before_ms` has come is. Of these the one that
///   stands the least far back goes first: as many months as its gap is whole
///   spans of 30 days ago, or as many as it took hundreds of pages in this run,
///   where that is more. Then a direct message or an encrypted room; then the
///   one with the newer message; then the first in the list. So every room has
///   its last month before any gets the month before.
/// - HF-15: so no room is asked for without end while another one waits that may
///   be asked for: at most a hundred times for each month that the other one's
///   gap is back, and a hundred more, if the other one had no page yet.
/// - HF-10: where there are rooms and none may be asked for yet, the answer is
///   how long until the first may, which is never 0.
/// - HF-14: the function has no precondition and never panics.
pub fn next_room(rooms: &[Waits], now_ms: u64) -> (turn: Turn)
    ensures
        turn is Rest <==> rooms.len() == 0,
        turn matches Turn::Fetch(i) ==> i < rooms.len() && spec_ready(rooms[i as int], now_ms)
            && forall|k: int|
            #![trigger rooms[k]]
            0 <= k < rooms.len() && k != i && spec_ready(rooms[k], now_ms) ==> spec_ahead(
                rooms@,
                now_ms,
                i as int,
                k,
            ),
        turn matches Turn::Wait(wait_ms) ==> {
            &&& wait_ms > 0
            &&& forall|k: int|
                0 <= k < rooms.len() ==> now_ms + wait_ms <= (#[trigger] rooms[k]).not_before_ms
            &&& exists|k: int|
                0 <= k < rooms.len() && now_ms + wait_ms == (#[trigger] rooms[k]).not_before_ms
        },
        // The order once more, by the clock and by the pages.
        turn matches Turn::Fetch(i) ==> forall|k: int|
            #![trigger rooms[k]]
            0 <= k < rooms.len() && rooms[k].not_before_ms <= now_ms ==> {
                let (one, other) = (rooms[i as int], rooms[k]);
                // Its last month before the month before of any, and its first
                // hundred pages before the second hundred of any.
                &&& now_ms - other.reached_ms < 2_592_000_000 && other.pages < 100 ==> now_ms
                    - one.reached_ms < 2_592_000_000 && one.pages
                    < 100
                // Never a whole month further back than another, unless that one
                // took its hundreds of pages.
                &&& other.pages < 100 ==> one.reached_ms + 2_592_000_000 > other.reached_ms
                    || other.reached_ms
                    > now_ms
                // HF-15. Never a hundred pages more than another, unless that
                // one's gap is as many months back.
                &&& one.pages < other.pages + 100 || (one.pages / 100) * 2_592_000_000 <= now_ms
                    - other.reached_ms
                // Of two that reach equally far and took as many pages, by kind,
                // then by activity, then by place.
                &&& one.reached_ms == other.reached_ms && one.pages == other.pages ==> {
                    &&& other.first ==> one.first
                    &&& one.first == other.first ==> one.active_ms >= other.active_ms
                    &&& one.first == other.first && one.active_ms == other.active_ms ==> i <= k
                }
            },
{
    let mut next: Option<usize> = None;
    let mut soonest = u64::MAX;
    let mut i = 0;
    while i < rooms.len()
        invariant
            i <= rooms.len(),
            forall|k: int|
                0 <= k < i && !spec_ready(#[trigger] rooms[k], now_ms) ==> soonest
                    <= rooms[k].not_before_ms,
            soonest == u64::MAX || exists|k: int|
                0 <= k < i && (#[trigger] rooms[k]).not_before_ms == soonest,
            soonest > now_ms || i == 0 || next is Some,
            next is None ==> forall|k: int| 0 <= k < i ==> !spec_ready(#[trigger] rooms[k], now_ms),
            next matches Some(best) ==> best < i && spec_ready(rooms[best as int], now_ms)
                && forall|k: int|
                #![trigger rooms[k]]
                0 <= k < i && k != best && spec_ready(rooms[k], now_ms) ==> spec_ahead(
                    rooms@,
                    now_ms,
                    best as int,
                    k,
                ),
        decreases rooms.len() - i,
    {
        let room = rooms[i];
        if room.not_before_ms <= now_ms {
            let goes = match next {
                Some(best) => ahead(rooms, now_ms, i, best),
                None => true,
            };
            if goes {
                next = Some(i);
            }
        } else if room.not_before_ms < soonest {
            soonest = room.not_before_ms;
        }
        i += 1;
    }
    match next {
        Some(i) => { Turn::Fetch(i) },
        None => if rooms.is_empty() {
            Turn::Rest
        } else {
            assert(!spec_ready(rooms[0], now_ms));
            Turn::Wait(soonest - now_ms)
        },
    }
}

/// HF-11. What is left at `now_ms` of a pause that began at `from_ms`.
fn left(now_ms: u64, from_ms: u64, pause: u64) -> (wait_ms: u64)
    ensures
        wait_ms == spec_left(now_ms, from_ms, pause as int),
        wait_ms <= pause,
{
    if now_ms >= from_ms && now_ms - from_ms < pause {
        pause - (now_ms - from_ms)
    } else {
        0
    }
}

/// Decides how long the account waits before it asks for old messages again;
/// 0 is now. The shell asks before each request, and once more after the wait.
///
/// `last` is the latest answer, and `seed` is drawn once for each answer, so
/// that asking twice gives one pause. `user` is when the user last opened a room
/// or loaded messages.
///
/// - HF-11: 3 to 5 seconds pass after an answer, drawn from the seed by
///   [`delay_in`](crate::timing::delay_in), or twice
///   as long as it took if that is longer, and never more than a minute. While
///   the user loads messages nothing is asked for, nor for 5 seconds after.
/// - HF-11: the answer is never more than a minute. A clock that was set back
///   behind the answer or the user's load ends that pause, since what is left
///   of it cannot be told.
/// - HF-14: the function has no precondition and never panics.
pub fn pace(now_ms: u64, last: Option<Answered>, user: User, seed: u64) -> (wait_ms: u64)
    ensures
        wait_ms == spec_pace(now_ms, last, user, seed),
        wait_ms <= 60_000,
        // The user goes first.
        user is Now ==> wait_ms >= 5_000,
        user matches User::Until(end_ms) ==> (end_ms <= now_ms ==> now_ms + wait_ms >= end_ms
            + 5_000),
        // The pause itself, once an answer has just come.
        last matches Some(last) ==> (last.at_ms <= now_ms ==> now_ms + wait_ms >= last.at_ms
            + 3_000),
        last matches Some(last) ==> (last.at_ms == now_ms && user is Never ==> {
            &&& last.took_ms <= 1_500 ==> wait_ms == 3_000 + seed % 2_001
            &&& 2_500 <= last.took_ms <= 30_000 ==> wait_ms == 2 * last.took_ms
            &&& last.took_ms > 30_000 ==> wait_ms == 60_000
        }),
        // Nothing waits for ever.
        user is Never && last is None ==> wait_ms == 0,
        !(user is Now) && (last matches Some(last) ==> now_ms < last.at_ms || now_ms >= last.at_ms
            + 60_000) && (user matches User::Until(end_ms) ==> now_ms < end_ms || now_ms >= end_ms
            + 5_000) ==> wait_ms == 0,
{
    let after_answer = match last {
        Some(last) => {
            let drawn = u64::from(crate::timing::delay_in(seed, PAUSE_LEAST_MS, PAUSE_MOST_MS));
            let slow = last.took_ms.saturating_mul(2);
            let longer = if slow > drawn {
                slow
            } else {
                drawn
            };
            let pause = if longer > PAUSE_LONGEST_MS {
                PAUSE_LONGEST_MS
            } else {
                longer
            };
            left(now_ms, last.at_ms, pause)
        },
        None => 0,
    };
    let after_user = match user {
        User::Never => 0,
        User::Now => AFTER_USER_MS,
        User::Until(end_ms) => left(now_ms, end_ms, AFTER_USER_MS),
    };
    if after_answer > after_user {
        after_answer
    } else {
        after_user
    }
}

/// Decides how long a room waits after `failures` requests for it that failed
/// one after the other.
///
/// HF-12: 30 seconds after the first, twice as long after each one more, and
/// never more than six hours. HF-14: the function has no precondition and never
/// panics.
pub fn again_in(failures: u32) -> (wait_ms: u64)
    ensures
        wait_ms == spec_again_in(failures),
        failures == 0 ==> wait_ms == 0,
        failures == 1 ==> wait_ms == 30_000,
        failures == 2 ==> wait_ms == 60_000,
        failures == 3 ==> wait_ms == 120_000,
        failures == 10 ==> wait_ms == 15_360_000,
        failures >= 11 ==> wait_ms == 21_600_000,
{
    proof {
        lemma_again(failures);
    }
    if failures == 0 {
        return 0;
    }
    let mut wait_ms = AGAIN_FIRST_MS;
    let mut counted = 1;
    while counted < failures && wait_ms < AGAIN_MOST_MS
        invariant
            1 <= counted <= failures,
            wait_ms == spec_again_in(counted),
            wait_ms <= AGAIN_MOST_MS,
        decreases failures - counted,
    {
        let twice = 2 * wait_ms;
        wait_ms =
        if twice > AGAIN_MOST_MS {
            AGAIN_MOST_MS
        } else {
            twice
        };
        counted += 1;
    }
    proof {
        if counted < failures {
            lemma_again_most(counted, failures);
        }
    }
    wait_ms
}

/// Decides until when a gap waits that a sync has just begun, since more of them
/// often follow and one page then closes them all. `held` is what this function
/// said for the room before, from then until a page of the room was asked for.
///
/// HF-16: a minute from now, but a moment said before stays, so that syncs that
/// keep coming do not put the room off for ever. One further ahead than a minute
/// is from before the clock was set back and is not kept. HF-14: the function
/// has no precondition and never panics.
pub fn gathers(held: Option<u64>, now_ms: u64) -> (until_ms: u64)
    ensures
        held matches Some(before) ==> before <= now_ms + 60_000 ==> until_ms == before,
        !(held matches Some(before) && before <= now_ms + 60_000) ==> until_ms == (if now_ms
            + 60_000 > u64::MAX {
            u64::MAX as int
        } else {
            now_ms + 60_000
        }),
        until_ms <= now_ms + 60_000,
{
    let latest = now_ms.saturating_add(GATHER_MS);
    match held {
        Some(before) if before <= latest => before,
        _ => latest,
    }
}

/// Decides the moment before which a room is not asked for, its
/// [`Waits::not_before_ms`]: `failed` are its failures since the last answer,
/// and `gathered` is what [`gathers`] said, `None` where no sync began a gap of
/// the room since a page was last asked for.
///
/// HF-16: the later of the end of the wait after the latest failure and the end
/// of the gathering. Either counts for nothing where it lies further ahead of
/// the clock than its whole wait, so no room waits longer than six hours,
/// whatever the clock did. HF-14: the function has no precondition and never
/// panics.
pub fn not_before(now_ms: u64, failed: Option<Failed>, gathered: Option<u64>) -> (from_ms: u64)
    ensures
        failed is None && gathered is None ==> from_ms == 0,
        failed matches Some(f) ==> from_ms >= spec_until(
            now_ms,
            f.at_ms,
            spec_again_in(f.failures),
        ),
        gathered matches Some(until_ms) ==> until_ms <= now_ms + 60_000 ==> from_ms >= until_ms,
        from_ms > 0 ==> {
            ||| failed matches Some(f) && from_ms == spec_until(
                now_ms,
                f.at_ms,
                spec_again_in(f.failures),
            )
            ||| gathered == Some(from_ms) && from_ms <= now_ms + 60_000
        },
        // The first failure in values, and the most that a room can wait.
        failed matches Some(f) ==> f.failures == 1 && f.at_ms == now_ms && gathered is None
            && now_ms + 30_000 <= u64::MAX ==> from_ms == now_ms + 30_000,
        from_ms <= now_ms + 21_600_000,
{
    let after_failure = match failed {
        Some(f) if f.at_ms <= now_ms => f.at_ms.saturating_add(again_in(f.failures)),
        _ => 0,
    };
    let after_sync = match gathered {
        Some(until_ms) if until_ms <= now_ms.saturating_add(GATHER_MS) => until_ms,
        _ => 0,
    };
    proof {
        if let Some(f) = failed {
            lemma_again_at_most(f.failures);
        }
    }
    if after_failure > after_sync {
        after_failure
    } else {
        after_sync
    }
}

/// Decides what follows from a request for old messages that failed: `status` is
/// the HTTP status of the answer, `None` where there was none, and `asked` what
/// the request was for. A 429 does not come here: the pause that it asks for
/// holds for all bulk work of the account.
///
/// HF-12: a room that the homeserver refuses is finished for this run; a token
/// that a sync or a page gave and that it no longer takes is replaced; after
/// anything else the room is tried again later. A 404 to `/context` may mean the
/// event alone and does not finish the room. Each of these counts as a failure
/// for [`again_in`]. HF-14: the function has no precondition and never panics.
pub fn trouble(status: Option<u16>, asked: Asked) -> (trouble: Trouble)
    ensures
        trouble == spec_trouble(status, asked),
        trouble is Refused <==> status == Some(403u16) || status == Some(404u16) && !(
        asked is Context),
        trouble is Token <==> status == Some(400u16) && asked is Given,
{
    match (status, asked) {
        (Some(403), _) | (Some(404), Asked::Given | Asked::Fresh) => Trouble::Refused,
        (Some(400), Asked::Given) => Trouble::Token,
        _ => Trouble::Later,
    }
}

/// Decides whether there is room for more old messages: `used` is what the index
/// files of the profile's accounts take together, and `limit` what
/// `messages.search.max_disk` allows, both in bytes.
///
/// HF-13: until the limit is reached. HF-14: the function has no precondition
/// and never panics.
pub fn space_left(used: u64, limit: u64) -> (left: bool)
    ensures
        left <==> used < limit,
        used == limit ==> !left,
        limit == 0 ==> !left,
{
    used < limit
}

/// Whether gaps go down by their lines.
spec fn spec_falling(gaps: Seq<GapAt>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < gaps.len() ==> (#[trigger] gaps[i]).line > (#[trigger] gaps[j]).line
}

/// Two lists that go down by their lines and hold the same gaps are one list.
proof fn lemma_same_down(a: Seq<GapAt>, b: Seq<GapAt>)
    requires
        spec_falling(a),
        spec_falling(b),
        forall|gap: GapAt| a.contains(gap) <==> b.contains(gap),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
        }
    } else {
        assert(a.contains(a[0]));
        assert(b.contains(b[0]));
        let (c, d) = (a.drop_first(), b.drop_first());
        assert forall|gap: GapAt| c.contains(gap) <==> d.contains(gap) by {
            if c.contains(gap) {
                assert(b.contains(gap));
                let m = b.index_of(gap);
                assert(d[m - 1] == gap);
            }
            if d.contains(gap) {
                assert(a.contains(gap));
                let m = a.index_of(gap);
                assert(c[m - 1] == gap);
            }
        }
        lemma_same_down(c, d);
        assert(b =~= seq![b[0]] + d);
    }
}

/// A row is noted by any gap of its line that claims no less.
proof fn lemma_noted_by(gaps: Seq<GapAt>, row: GapAt, k: int)
    requires
        0 <= k < gaps.len(),
        gaps[k].line == row.line,
        gaps[k].reached_ms >= row.reached_ms,
    ensures
        spec_noted(gaps, row),
{
}

/// The gap by which a row is noted.
proof fn lemma_noting_gap(gaps: Seq<GapAt>, row: GapAt) -> (k: int)
    requires
        spec_noted(gaps, row),
    ensures
        0 <= k < gaps.len(),
        gaps[k].line == row.line,
        gaps[k].reached_ms >= row.reached_ms,
{
    choose|k: int|
        0 <= k < gaps.len() && (#[trigger] gaps[k]).line == row.line && gaps[k].reached_ms
            >= row.reached_ms
}

/// The gaps after one more row was put among them at its place.
spec fn spec_put(gaps: Seq<GapAt>, row: GapAt, at: int) -> Seq<GapAt> {
    if at < gaps.len() && gaps[at].line == row.line {
        if row.reached_ms > gaps[at].reached_ms {
            gaps.update(at, row)
        } else {
            gaps
        }
    } else {
        gaps.insert(at, row)
    }
}

/// What a row that has no gap of its line changes.
proof fn lemma_put_in(gaps: Seq<GapAt>, row: GapAt, at: int)
    requires
        spec_falling(gaps),
        0 <= at <= gaps.len(),
        forall|i: int| 0 <= i < at ==> (#[trigger] gaps[i]).line > row.line,
        at < gaps.len() ==> gaps[at].line < row.line,
    ensures
        spec_falling(gaps.insert(at, row)),
        forall|gap: GapAt| #[trigger]
            gaps.insert(at, row).contains(gap) ==> gap == row || gaps.contains(gap),
        spec_noted(gaps.insert(at, row), row),
        forall|old: GapAt| #[trigger]
            spec_noted(gaps, old) ==> spec_noted(gaps.insert(at, row), old),
{
    let new = gaps.insert(at, row);
    lemma_noted_by(new, row, at);
    assert forall|old: GapAt| #[trigger] spec_noted(gaps, old) implies spec_noted(new, old) by {
        let k = lemma_noting_gap(gaps, old);
        let n = if k < at {
            k
        } else {
            k + 1
        };
        lemma_noted_by(new, old, n);
    }
}

/// What a row that takes the place of the gap of its line changes.
proof fn lemma_put_over(gaps: Seq<GapAt>, row: GapAt, at: int)
    requires
        spec_falling(gaps),
        0 <= at < gaps.len(),
        gaps[at].line == row.line,
        gaps[at].reached_ms <= row.reached_ms,
    ensures
        spec_falling(gaps.update(at, row)),
        forall|gap: GapAt| #[trigger]
            gaps.update(at, row).contains(gap) ==> gap == row || gaps.contains(gap),
        spec_noted(gaps.update(at, row), row),
        forall|old: GapAt| #[trigger]
            spec_noted(gaps, old) ==> spec_noted(gaps.update(at, row), old),
{
    let new = gaps.update(at, row);
    lemma_noted_by(new, row, at);
    assert forall|old: GapAt| #[trigger] spec_noted(gaps, old) implies spec_noted(new, old) by {
        let k = lemma_noting_gap(gaps, old);
        lemma_noted_by(new, old, k);
    }
}

/// What one more row changes: the gaps still go down by their lines, none is
/// made up, and every row that was noted still is.
proof fn lemma_put(gaps: Seq<GapAt>, row: GapAt, at: int)
    requires
        spec_falling(gaps),
        spec_place(gaps, row, at),
    ensures
        spec_falling(spec_put(gaps, row, at)),
        forall|gap: GapAt| #[trigger]
            spec_put(gaps, row, at).contains(gap) ==> gap == row || gaps.contains(gap),
        spec_noted(spec_put(gaps, row, at), row),
        forall|old: GapAt| #[trigger]
            spec_noted(gaps, old) ==> spec_noted(spec_put(gaps, row, at), old),
{
    if at < gaps.len() && gaps[at].line == row.line {
        if row.reached_ms > gaps[at].reached_ms {
            lemma_put_over(gaps, row, at);
        }
    } else {
        lemma_put_in(gaps, row, at);
    }
}

/// HF-7. One more row among those that a record was restored from.
proof fn lemma_restored_step(
    top: u64,
    rows: Seq<GapAt>,
    row: GapAt,
    before: RecordModel,
    after: RecordModel,
    at: int,
)
    requires
        spec_restored(top, rows, before),
        spec_place(before.gaps, row, at),
        after.top == if row.line > before.top {
            row.line
        } else {
            before.top
        },
        after.gaps == spec_put(before.gaps, row, at),
    ensures
        spec_restored(top, rows.push(row), after),
{
    hide(spec_noted);
    hide(spec_put);
    let all = rows.push(row);
    lemma_put(before.gaps, row, at);
    assert(all[rows.len() as int] == row);
    assert forall|i: int| 0 <= i < rows.len() implies all[i] == rows[i] by {}
    assert forall|i: int| 0 <= i < all.len() implies (#[trigger] all[i]).line <= after.top by {
        if i < rows.len() {
            let _ = rows[i];
        }
    }
    if after.top != top {
        if row.line > before.top {
            assert(all[rows.len() as int].line == after.top);
        } else {
            let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).line == before.top;
            assert(all[i].line == after.top);
        }
    }
    assert forall|k: int| 0 <= k < after.gaps.len() implies all.contains(
        #[trigger] after.gaps[k],
    ) by {
        assert(after.gaps.contains(after.gaps[k]));
        if after.gaps[k] != row {
            let b = before.gaps.index_of(after.gaps[k]);
            assert(rows.contains(before.gaps[b]));
            let i = rows.index_of(before.gaps[b]);
            assert(all[i] == after.gaps[k]);
        }
    }
    assert forall|i: int| 0 <= i < all.len() implies spec_noted(after.gaps, #[trigger] all[i]) by {
        if i < rows.len() {
            assert(spec_noted(before.gaps, rows[i]));
        }
    }
    assert forall|i: int| 0 <= i < after.gaps.len() implies (#[trigger] after.gaps[i]).line
        <= after.top by {
        assert(all.contains(after.gaps[i]));
        let k = all.index_of(after.gaps[i]);
        assert(all[k].line <= after.top);
    }
}

/// HF-3. Whether the top line is given up when a new one begins.
spec fn spec_gives_way(record: RecordModel, top: Top) -> bool {
    top is Blank || record.top == u64::MAX
}

/// HF-3. The record after a new line began, by its gaps.
proof fn lemma_begun(record: RecordModel, top: Top, now_ms: u64)
    requires
        spec_orderly(record),
    ensures
        ({
            let after = spec_begun(record, top, now_ms);
            &&& spec_orderly(after)
            &&& after.gaps[0] == (GapAt { line: after.top, reached_ms: now_ms })
            &&& after.top == if record.top == u64::MAX {
                u64::MAX
            } else {
                (record.top + 1) as u64
            }
            &&& forall|k: u64| #[trigger]
                spec_open(after, k) <==> k == after.top || spec_open(record, k) && !(k == record.top
                    && spec_gives_way(record, top))
            &&& forall|gap: GapAt| #[trigger]
                after.gaps.contains(gap) ==> gap == after.gaps[0] || record.gaps.contains(gap)
        }),
{
    let after = spec_begun(record, top, now_ms);
    let drop = spec_gives_way(record, top) && record.gaps.len() > 0 && record.gaps.first().line
        == record.top;
    let d = if drop {
        1int
    } else {
        0int
    };
    assert forall|k: u64| #[trigger]
        spec_open(after, k) <==> k == after.top || spec_open(record, k) && !(k == record.top
            && spec_gives_way(record, top)) by {
        if k == after.top {
            assert(after.gaps[0].line == k);
        }
        if spec_open(record, k) && !(k == record.top && spec_gives_way(record, top)) {
            let i = choose|i: int|
                0 <= i < record.gaps.len() && (#[trigger] record.gaps[i]).line == k;
            assert(after.gaps[i + 1 - d].line == k);
        }
    }
}

/// What a filter makes of one gap more.
proof fn lemma_filter_push(gaps: Seq<GapAt>, keep: spec_fn(GapAt) -> bool, n: int)
    requires
        0 <= n < gaps.len(),
    ensures
        gaps.take(n + 1).filter(keep) == if keep(gaps[n]) {
            gaps.take(n).filter(keep).push(gaps[n])
        } else {
            gaps.take(n).filter(keep)
        },
{
    reveal(Seq::filter);
    assert(gaps.take(n + 1).drop_last() =~= gaps.take(n));
}

/// A filter leaves the gaps in their order, and those that pass it.
proof fn lemma_filter(gaps: Seq<GapAt>, keep: spec_fn(GapAt) -> bool)
    requires
        spec_falling(gaps),
    ensures
        spec_falling(gaps.filter(keep)),
        forall|gap: GapAt| #[trigger]
            gaps.filter(keep).contains(gap) <==> gaps.contains(gap) && keep(gap),
    decreases gaps.len(),
{
    reveal(Seq::filter);
    if gaps.len() > 0 {
        let (a, x) = (gaps.drop_last(), gaps.last());
        lemma_filter(a, keep);
        let f = a.filter(keep);
        let left = gaps.filter(keep);
        assert forall|i: int| 0 <= i < f.len() implies (#[trigger] f[i]).line > x.line by {
            assert(f.contains(f[i]));
            let k = a.index_of(f[i]);
            assert(gaps[k].line > x.line);
        }
        assert forall|gap: GapAt| #[trigger]
            left.contains(gap) <==> gaps.contains(gap) && keep(gap) by {
            if left.contains(gap) {
                let i = left.index_of(gap);
                if i < f.len() {
                    assert(f.contains(f[i]));
                    let k = a.index_of(gap);
                    assert(gaps[k] == gap);
                } else {
                    assert(gaps[gaps.len() - 1] == gap);
                }
            }
            if gaps.contains(gap) && keep(gap) {
                let k = gaps.index_of(gap);
                if k < a.len() {
                    assert(a[k] == gap);
                    assert(f.contains(gap));
                    let i = f.index_of(gap);
                    assert(left[i] == gap);
                } else {
                    assert(left[f.len() as int] == gap);
                }
            }
        }
    }
}

/// HF-4. Whether a page closes the gap that it was asked for.
spec fn spec_shuts(record: RecordModel, line: u64, met: Seq<u64>, created: bool) -> bool {
    spec_open(record, line) && (created || spec_shows_older(met, line))
}

/// HF-4. The record after a page, by its gaps.
proof fn lemma_paged(
    record: RecordModel,
    line: u64,
    times: Seq<u64>,
    met: Seq<u64>,
    created: bool,
    next: Next,
    newest: Option<u64>,
)
    requires
        spec_orderly(record),
    ensures
        ({
            let after = spec_paged(record, line, times, met, created, next, newest);
            let shut = spec_shuts(record, line, met, created);
            &&& spec_orderly(after)
            &&& after.top == record.top
            &&& forall|k: u64| #[trigger]
                spec_open(after, k) <==> spec_open(record, k) && !(shut && spec_closes(
                    line,
                    met,
                    created,
                    k,
                ))
            &&& shut ==> forall|gap: GapAt| #[trigger]
                after.gaps.contains(gap) <==> record.gaps.contains(gap) && !spec_closes(
                    line,
                    met,
                    created,
                    gap.line,
                )
            &&& !shut && spec_open(record, line) ==> after.gaps.len() == record.gaps.len()
                && forall|i: int|
                0 <= i < record.gaps.len() ==> #[trigger] after.gaps[i] == if record.gaps[i].line
                    == line {
                    GapAt {
                        line,
                        reached_ms: spec_reached(record.gaps[i].reached_ms, times, newest),
                    }
                } else {
                    record.gaps[i]
                }
        }),
{
    let after = spec_paged(record, line, times, met, created, next, newest);
    let shut = spec_shuts(record, line, met, created);
    if shut {
        let keep = |gap: GapAt| !spec_closes(line, met, created, gap.line);
        lemma_filter(record.gaps, keep);
        assert forall|i: int| 0 <= i < after.gaps.len() implies (#[trigger] after.gaps[i]).line
            <= after.top by {
            assert(after.gaps.contains(after.gaps[i]));
        }
        assert forall|k: u64| #[trigger]
            spec_open(after, k) <==> spec_open(record, k) && !spec_closes(
                line,
                met,
                created,
                k,
            ) by {
            if spec_open(after, k) {
                let i = choose|i: int|
                    0 <= i < after.gaps.len() && (#[trigger] after.gaps[i]).line == k;
                assert(after.gaps.contains(after.gaps[i]));
            }
            if spec_open(record, k) && !spec_closes(line, met, created, k) {
                let j = choose|i: int|
                    0 <= i < record.gaps.len() && (#[trigger] record.gaps[i]).line == k;
                assert(after.gaps.contains(record.gaps[j]));
            }
        }
    } else if spec_open(record, line) {
        assert forall|k: u64| #[trigger] spec_open(after, k) <==> spec_open(record, k) by {
            if spec_open(record, k) {
                let i = choose|i: int|
                    0 <= i < record.gaps.len() && (#[trigger] record.gaps[i]).line == k;
                assert(after.gaps[i].line == k);
            }
        }
    }
}

/// HF-4. What a page that closes its own gap leaves of the others, as the
/// contract of `paged` says it.
proof fn lemma_shut_all(was: RecordModel, now: RecordModel, line: u64, met: Seq<u64>, created: bool)
    requires
        spec_open(was, line),
        created || spec_shows_older(met, line),
        forall|k: u64| #[trigger]
            spec_open(now, k) <==> spec_open(was, k) && !spec_closes(line, met, created, k),
        forall|gap: GapAt| #[trigger]
            now.gaps.contains(gap) <==> was.gaps.contains(gap) && !spec_closes(
                line,
                met,
                created,
                gap.line,
            ),
    ensures
        forall|i: int, j: int|
            0 <= i < met.len() && 0 <= j < met.len() && #[trigger] met[i] < #[trigger] met[j]
                && met[j] <= line ==> !spec_open(now, met[j]),
        created ==> forall|j: int|
            0 <= j < met.len() && #[trigger] met[j] <= line ==> !spec_open(now, met[j]),
        forall|i: int|
            0 <= i < was.gaps.len() && (#[trigger] was.gaps[i]).line != line && (was.gaps[i].line
                > line || !met.contains(was.gaps[i].line)) ==> now.gaps.contains(was.gaps[i]),
        !created ==> forall|i: int|
            0 <= i < was.gaps.len() && (#[trigger] was.gaps[i]).line != line && (forall|j: int|
                0 <= j < met.len() ==> #[trigger] met[j] >= was.gaps[i].line) ==> now.gaps.contains(
                was.gaps[i],
            ),
{
}

/// HF-5. The latest of some times is one of them, and none is later.
proof fn lemma_latest(times: Seq<u64>)
    ensures
        forall|i: int| 0 <= i < times.len() ==> #[trigger] times[i] <= spec_latest(times),
        times.len() > 0 ==> times.contains(spec_latest(times)),
    decreases times.len(),
{
    if times.len() > 0 {
        let a = times.drop_last();
        lemma_latest(a);
        assert forall|i: int| 0 <= i < times.len() implies #[trigger] times[i] <= spec_latest(
            times,
        ) by {
            if i < a.len() {
                assert(a[i] == times[i]);
            }
        }
    }
}

/// HF-5. How far a line reaches after a page, by what the times hold.
proof fn lemma_reaches(reached_ms: u64, times: Seq<u64>, newest: Option<u64>)
    ensures
        spec_page_reaches(
            match newest {
                Some(now_ms) => now_ms,
                None => reached_ms,
            },
            times,
            spec_reached(reached_ms, times, newest),
        ),
{
    let tail = spec_tail(times);
    lemma_latest(tail);
}

/// HF-9. Since when nothing is missing in several places, by "each" and "one of
/// them".
proof fn lemma_covers_all(all: Seq<Cover>)
    ensures
        spec_covers_all(all) is Whole <==> forall|i: int|
            0 <= i < all.len() ==> #[trigger] all[i] is Whole,
        spec_covers_all(all) matches Cover::Since(moment) ==> {
            &&& exists|i: int| 0 <= i < all.len() && #[trigger] all[i] == spec_covers_all(all)
            &&& forall|i: int|
                0 <= i < all.len() ==> (#[trigger] all[i] matches Cover::Since(other) ==> other
                    <= moment)
        },
    decreases all.len(),
{
    if all.len() > 0 {
        let a = all.drop_last();
        lemma_covers_all(a);
        if spec_covers_all(all) is Whole {
            assert forall|i: int| 0 <= i < all.len() implies #[trigger] all[i] is Whole by {
                if i < a.len() {
                    assert(a[i] is Whole);
                }
            }
        }
        if let Cover::Since(moment) = spec_covers_all(all) {
            assert forall|i: int| 0 <= i < all.len() implies (
            #[trigger] all[i] matches Cover::Since(other) ==> other <= moment) by {
                if i < a.len() {
                    if spec_covers_all(a) is Whole {
                        assert(a[i] is Whole);
                    }
                }
            }
        }
    }
}

/// HF-12. The waits in values.
proof fn lemma_again(failures: u32)
    ensures
        failures == 2 ==> spec_again_in(failures) == 60_000,
        failures == 3 ==> spec_again_in(failures) == 120_000,
        failures == 10 ==> spec_again_in(failures) == 15_360_000,
        failures >= 11 ==> spec_again_in(failures) == 21_600_000,
    decreases failures,
{
    reveal_with_fuel(spec_again_in, 12);
    if failures > 11 {
        lemma_again((failures - 1) as u32);
    }
}

/// HF-16. No wait after a failure is longer than six hours.
proof fn lemma_again_at_most(failures: u32)
    ensures
        spec_again_in(failures) <= 21_600_000,
    decreases failures,
{
    if failures > 1 {
        lemma_again_at_most((failures - 1) as u32);
    }
}

/// HF-1. Whether an open gap of a line no newer than `n` stands for the event
/// at `m`. It is opaque, or its witnesses feed each other.
#[verifier::opaque]
spec fn spec_stands_for(room: Room, n: u64, m: int) -> bool {
    exists|k: u64| k <= n && #[trigger] spec_open(room.record, k) && m < room.lows[k]
}

/// HF-1. The gap of line `k` stands for an event below it.
proof fn lemma_stands(room: Room, n: u64, k: u64, m: int)
    requires
        k <= n,
        spec_open(room.record, k),
        m < room.lows[k],
    ensures
        spec_stands_for(room, n, m),
{
    reveal(spec_stands_for);
}

/// HF-1. The line whose gap stands for an event.
proof fn lemma_standing_gap(room: Room, n: u64, m: int) -> (k: u64)
    requires
        spec_stands_for(room, n, m),
    ensures
        k <= n,
        spec_open(room.record, k),
        m < room.lows[k],
{
    reveal(spec_stands_for);
    choose|k: u64| k <= n && #[trigger] spec_open(room.record, k) && m < room.lows[k]
}

/// HF-1. Whether a room is in order: every place in it is one that the
/// homeserver has, only an event that is held is noted, and an open gap begins
/// no higher than any event noted in its line, nor, for a blank top line, than
/// the syncs came.
spec fn spec_places_fit(room: Room) -> bool {
    &&& spec_orderly(room.record)
    &&& 0 <= room.seen <= room.times.len()
    &&& forall|e: int| #[trigger] (room.held)(e) ==> 0 <= e < room.times.len()
    &&& forall|n: u64, p: int| #[trigger]
        (room.noted)(n, p) ==> n <= room.record.top && (room.held)(p)
    &&& forall|k: u64| #[trigger]
        spec_open(room.record, k) ==> 0 <= room.lows[k] <= room.times.len()
    &&& forall|k: u64, p: int|
        spec_open(room.record, k) && #[trigger] (room.noted)(k, p) ==> room.lows[k] <= p
    &&& spec_blank(room, room.record.top) && spec_open(room.record, room.record.top)
        ==> room.lows[room.record.top] <= room.seen
}

/// HF-1. Whether an open gap stands for each event that the syncs dealt with
/// and that is not held.
spec fn spec_seen_is_covered(room: Room) -> bool {
    !room.lost ==> forall|m: int|
        0 <= m < room.seen && !#[trigger] (room.held)(m) ==> spec_stands_for(
            room,
            room.record.top,
            m,
        )
}

/// HF-1. Whether an open gap stands for each event that is not held and lies
/// below one that is.
spec fn spec_below_held_is_covered(room: Room) -> bool {
    forall|e: int, m: int|
        0 <= m < e && #[trigger] (room.held)(e) && !#[trigger] (room.held)(m) ==> spec_stands_for(
            room,
            room.record.top,
            m,
        )
}

/// HF-1. Whether for each event that is not held and lies below one noted in a
/// line there is such a gap of a line that is no newer.
spec fn spec_below_noted_is_covered(room: Room) -> bool {
    forall|n: u64, e: int, m: int|
        0 <= m < e && #[trigger] (room.noted)(n, e) && !#[trigger] (room.held)(m)
            ==> spec_stands_for(room, n, m)
}

/// HF-1. What is true of a room after every run of steps.
spec fn spec_sound(room: Room) -> bool {
    spec_places_fit(room) && spec_seen_is_covered(room) && spec_below_held_is_covered(room)
        && spec_below_noted_is_covered(room)
}

/// HF-1. In such a room every missing event is on record.
proof fn lemma_missing(room: Room, place: int)
    requires
        spec_sound(room),
        spec_missing(room, place),
    ensures
        spec_on_record(room, place),
        0 <= place < room.times.len(),
{
    lemma_standing_gap(room, room.record.top, place);
}

/// HF-1. A room is so when it is first followed.
proof fn lemma_sound_start(times: Seq<u64>, seen: int, now_ms: u64)
    requires
        0 <= seen <= times.len(),
    ensures
        spec_sound(spec_followed(times, seen, now_ms)),
        spec_followed(times, seen, now_ms).record.top == 1,
{
    let room = spec_followed(times, seen, now_ms);
    assert(room.record.gaps[0].line == 1);
    assert forall|m: int| 0 <= m < room.seen implies spec_stands_for(room, room.record.top, m) by {
        lemma_stands(room, 1, 1, m);
    }
}

/// HF-1. It stays so when a new line begins, by a sync or by none.
proof fn lemma_sound_new_line(room: Room, step: Happening)
    requires
        spec_sound(room),
        spec_can(room, step),
        room.record.top < u64::MAX,
        step is Renewed || (step matches Happening::Synced { top, limited, broken, .. }
            && spec_begins(top, limited, broken)),
    ensures
        spec_sound(spec_step(room, step)),
        spec_step(room, step).record.top == room.record.top + 1,
{
    let after = spec_step(room, step);
    let b = room.record.top;
    let t = after.record.top;
    let (top, now_ms, from, to) = match step {
        Happening::Synced { top, now_ms, from, to, .. } => (top, now_ms, from, to),
        Happening::Renewed { now_ms } => (
            if spec_blank(room, b) {
                Top::Blank
            } else {
                Top::Apart
            },
            now_ms,
            room.seen,
            room.seen,
        ),
        _ => arbitrary(),
    };
    lemma_begun(room.record, top, now_ms);
    // What an old gap stood for, one still does.
    assert forall|n: u64, m: int|
        0 <= m && n <= b && spec_stands_for(room, n, m) && !(after.held)(m) && (n == b
            ==> !spec_blank(room, b)) implies #[trigger] spec_stands_for(after, n, m) by {
        let k = lemma_standing_gap(room, n, m);
        lemma_stands(after, n, k, m);
    }
    assert forall|m: int|
        0 <= m && spec_stands_for(room, b, m) && !(after.held)(
            m,
        ) implies #[trigger] spec_stands_for(after, t, m) by {
        let k = lemma_standing_gap(room, b, m);
        if k == b && top is Blank {
            lemma_stands(after, t, t, m);
        } else {
            lemma_stands(after, t, k, m);
        }
    }
    assert forall|m: int| 0 <= m < to && !(after.held)(m) implies spec_stands_for(after, t, m) by {
        lemma_stands(after, t, t, m);
    }
}

/// HF-1. It stays so when a sync goes into the top line.
proof fn lemma_sound_in_the_top_line(room: Room, step: Happening)
    requires
        spec_sound(room),
        spec_can(room, step),
        step matches Happening::Synced { top, limited, broken, .. } && !spec_begins(
            top,
            limited,
            broken,
        ),
    ensures
        spec_sound(spec_step(room, step)),
        spec_step(room, step).record == room.record,
{
    let after = spec_step(room, step);
    let b = room.record.top;
    if let Happening::Synced { from, to, notes, top, limited, broken, .. } = step {
        // An old gap still stands for what it stood for.
        assert forall|n: u64, m: int|
            0 <= m && spec_stands_for(room, n, m) && !(after.held)(
                m,
            ) implies #[trigger] spec_stands_for(after, n, m) by {
            let k = lemma_standing_gap(room, n, m);
            lemma_stands(after, n, k, m);
        }
        assert(spec_places_fit(after)) by {
            if spec_blank(after, b) && spec_open(after.record, b) {
                assert(spec_blank(room, b)) by {
                    assert forall|p: int| !#[trigger] (room.noted)(b, p) by {
                        assert(!(after.noted)(b, p));
                    }
                }
            }
        }
    }
}

/// The oldest line among these that is no newer than the one at `i`.
proof fn lemma_oldest(met: Seq<u64>, i: int) -> (j: int)
    requires
        0 <= i < met.len(),
    ensures
        0 <= j < met.len(),
        met[j] <= met[i],
        !spec_shows_older(met, met[j]),
    decreases met[i],
{
    if spec_shows_older(met, met[i]) {
        let k = choose|k: int| 0 <= k < met.len() && #[trigger] met[k] < met[i];
        lemma_oldest(met, k)
    } else {
        i
    }
}

/// HF-1. What lies below a page, and below a gap that it closed, lies below one
/// that it did not close, of a line no newer.
proof fn lemma_shown(room: Room, step: Happening, k: u64, m: int)
    requires
        spec_sound(room),
        spec_can(room, step),
        step matches Happening::Paged { line, from, met, created, .. } && spec_open(
            room.record,
            line,
        ) && 0 <= m < from && !(room.held)(m) && spec_shuts(room.record, line, met, created)
            && spec_closes(line, met, created, k),
    ensures
        step matches Happening::Paged { line, met, created, .. } && exists|j: u64|
            j <= k && #[trigger] spec_open(room.record, j) && m < room.lows[j] && !spec_closes(
                line,
                met,
                created,
                j,
            ),
{
    if let Happening::Paged { line, from, to, met, created, .. } = step {
        let i = choose|i: int| 0 <= i < met.len() && #[trigger] met[i] < k;
        let o = lemma_oldest(met, i);
        lemma_standing_gap(room, met[o], m);
    }
}

/// HF-1. It stays so when a page is taken in.
proof fn lemma_sound_page(room: Room, step: Happening)
    requires
        spec_sound(room),
        spec_can(room, step),
        step is Paged,
    ensures
        spec_sound(spec_step(room, step)),
        spec_step(room, step).record.top == room.record.top,
{
    let after = spec_step(room, step);
    let b = room.record.top;
    if let Happening::Paged { line, from, to, notes, met, created, next, newest } = step {
        if spec_open(room.record, line) {
            let times = spec_times(room, from, to);
            lemma_paged(room.record, line, times, met, created, next, newest);
            let shut = spec_shuts(room.record, line, met, created);
            // What an old gap stood for, one no newer still does.
            assert forall|n: u64, m: int|
                0 <= m && spec_stands_for(room, n, m) && !(after.held)(
                    m,
                ) implies #[trigger] spec_stands_for(after, n, m) by {
                let k = lemma_standing_gap(room, n, m);
                if shut && spec_closes(line, met, created, k) {
                    lemma_shown(room, step, k, m);
                    let j = choose|j: u64|
                        j <= k && #[trigger] spec_open(room.record, j) && m < room.lows[j]
                            && !spec_closes(line, met, created, j);
                    lemma_stands(after, n, j, m);
                } else {
                    lemma_stands(after, n, k, m);
                }
            }
            // What the page brought has a gap for what is below it.
            assert forall|m: int|
                0 <= m < to && from < to && !(after.held)(m) implies spec_stands_for(
                after,
                line,
                m,
            ) by {
                if m < room.lows[line] {
                    lemma_stands(room, line, line, m);
                } else if newest is Some {
                    if shut {
                        lemma_shown(room, step, line, m);
                        let j = choose|j: u64|
                            j <= line && #[trigger] spec_open(room.record, j) && m < room.lows[j]
                                && !spec_closes(line, met, created, j);
                        lemma_stands(after, line, j, m);
                    } else {
                        lemma_stands(after, line, line, m);
                    }
                }
            }
            assert forall|e: int, m: int|
                0 <= m < e && #[trigger] (after.held)(e) && !#[trigger] (after.held)(
                    m,
                ) implies spec_stands_for(after, b, m) by {
                if !(room.held)(e) {
                    let k = lemma_standing_gap(after, line, m);
                    lemma_stands(after, b, k, m);
                }
            }
            assert(spec_places_fit(after)) by {
                if spec_blank(after, b) && spec_open(after.record, b) {
                    assert(spec_blank(room, b)) by {
                        assert forall|p: int| !#[trigger] (room.noted)(b, p) by {
                            assert(!(after.noted)(b, p));
                        }
                    }
                    if line == b && newest is Some && from < to {
                        let p = choose|p: int| from <= p < to && #[trigger] notes(p);
                        assert((after.noted)(b, p));
                    }
                }
            }
        }
    }
}

/// HF-1. It stays so with every step, and a step begins at most one line.
proof fn lemma_sound_step(room: Room, step: Happening)
    requires
        spec_sound(room),
        spec_can(room, step),
        room.record.top < u64::MAX,
    ensures
        spec_sound(spec_step(room, step)),
        room.record.top <= spec_step(room, step).record.top <= room.record.top + 1,
{
    let after = spec_step(room, step);
    match step {
        Happening::Paged { .. } => lemma_sound_page(room, step),
        Happening::Renewed { .. } => lemma_sound_new_line(room, step),
        Happening::Synced { top, limited, broken, .. } => if spec_begins(top, limited, broken) {
            lemma_sound_new_line(room, step)
        } else {
            lemma_sound_in_the_top_line(room, step)
        },
        _ => {
            assert forall|n: u64, m: int|
                spec_stands_for(room, n, m) implies #[trigger] spec_stands_for(after, n, m) by {
                let k = lemma_standing_gap(room, n, m);
                lemma_stands(after, n, k, m);
            }
            assert(spec_places_fit(after)) by {
                assert(spec_blank(after, after.record.top) ==> spec_blank(room, room.record.top))
                    by {
                    if spec_blank(after, after.record.top) {
                        assert forall|p: int| !#[trigger] (room.noted)(room.record.top, p) by {
                            assert(!(after.noted)(room.record.top, p));
                        }
                    }
                }
            }
        },
    }
}

/// HF-1. It is so after every run of steps.
proof fn lemma_sound_run(start: Room, steps: Seq<Happening>)
    requires
        spec_sound(start),
        start.record.top + steps.len() <= u64::MAX,
        spec_can_run(start, steps),
    ensures
        spec_sound(spec_run(start, steps)),
        spec_run(start, steps).record.top <= start.record.top + steps.len(),
    decreases steps.len(),
{
    if steps.len() > 0 {
        lemma_sound_run(start, steps.drop_last());
        lemma_sound_step(spec_run(start, steps.drop_last()), steps.last());
    }
}

/// HF-2. Whether each gap claims no more than is true: no event below it is
/// later than the moment that it has.
spec fn spec_claims_true(room: Room) -> bool {
    &&& spec_in_order(room.times)
    &&& forall|gap: GapAt, m: int| #[trigger]
        room.record.gaps.contains(gap) && 0 <= m < room.lows[gap.line] ==> #[trigger] room.times[m]
            <= gap.reached_ms
}

/// HF-2. The claims stay true with every step at which the clock is right.
proof fn lemma_claims_step(room: Room, step: Happening)
    requires
        spec_sound(room),
        spec_claims_true(room),
        spec_can(room, step),
        spec_clock_right(room, step),
        room.record.top < u64::MAX,
    ensures
        spec_claims_true(spec_step(room, step)),
{
    let after = spec_step(room, step);
    let r = room.record;
    assert forall|gap: GapAt| #[trigger] r.gaps.contains(gap) implies spec_open(r, gap.line) && 0
        <= room.lows[gap.line] <= room.times.len() by {
        let i = r.gaps.index_of(gap);
        assert(r.gaps[i].line == gap.line);
    }
    match step {
        Happening::Synced { top, limited, broken, now_ms, .. } => {
            if spec_begins(top, limited, broken) {
                lemma_begun(r, top, now_ms);
            }
        },
        Happening::Renewed { now_ms } => {
            lemma_begun(
                r,
                if spec_blank(room, r.top) {
                    Top::Blank
                } else {
                    Top::Apart
                },
                now_ms,
            );
        },
        Happening::Paged { line, from, to, met, created, next, newest, .. } => if spec_open(
            r,
            line,
        ) {
            let times = spec_times(room, from, to);
            lemma_paged(r, line, times, met, created, next, newest);
            let tail = spec_tail(times);
            lemma_latest(tail);
            assert forall|gap: GapAt, m: int| #[trigger]
                after.record.gaps.contains(gap) && 0 <= m
                    < after.lows[gap.line] implies #[trigger] after.times[m] <= gap.reached_ms by {
                let i = after.record.gaps.index_of(gap);
                if spec_shuts(r, line, met, created) {
                    assert(r.gaps.contains(gap));
                } else {
                    assert(r.gaps.contains(r.gaps[i]));
                    if gap.line == line {
                        if times.len() >= TAIL {
                            assert(tail[TAIL - 1] == room.times[from]);
                            assert(room.times[from] <= spec_latest(tail));
                            assert(room.times[m] <= room.times[from]);
                        }
                    }
                }
            }
        },
        Happening::Arrives { times } => {
            assert forall|gap: GapAt, m: int| #[trigger]
                after.record.gaps.contains(gap) && 0 <= m
                    < after.lows[gap.line] implies #[trigger] after.times[m] <= gap.reached_ms by {
                assert(after.times[m] == room.times[m]);
            }
        },
        _ => {},
    }
}

/// HF-2. The claims are true after every such run.
proof fn lemma_claims_run(start: Room, steps: Seq<Happening>)
    requires
        spec_sound(start),
        spec_claims_true(start),
        start.record.top + steps.len() <= u64::MAX,
        spec_can_run(start, steps),
        spec_clock_right_run(start, steps),
    ensures
        spec_claims_true(spec_run(start, steps)),
    decreases steps.len(),
{
    if steps.len() > 0 {
        lemma_claims_run(start, steps.drop_last());
        lemma_sound_run(start, steps.drop_last());
        lemma_claims_step(spec_run(start, steps.drop_last()), steps.last());
    }
}

/// HF-6. What is left to fetch is never less than nothing.
proof fn lemma_sum_not_less(gaps: Seq<GapAt>, lows: Map<u64, int>)
    requires
        forall|i: int| 0 <= i < gaps.len() ==> 0 <= lows[(#[trigger] gaps[i]).line],
    ensures
        spec_to_fetch(gaps, lows) >= 0,
    decreases gaps.len(),
{
    if gaps.len() > 0 {
        lemma_sum_not_less(gaps.drop_last(), lows);
    }
}

/// HF-6. A gap that is closed leaves less to fetch.
proof fn lemma_sum_filter(
    gaps: Seq<GapAt>,
    keep: spec_fn(GapAt) -> bool,
    lows: Map<u64, int>,
    now: Map<u64, int>,
)
    requires
        forall|i: int| 0 <= i < gaps.len() ==> 0 <= lows[(#[trigger] gaps[i]).line],
        forall|i: int|
            0 <= i < gaps.len() && keep(#[trigger] gaps[i]) ==> now[gaps[i].line]
                <= lows[gaps[i].line],
    ensures
        spec_to_fetch(gaps.filter(keep), now) <= spec_to_fetch(gaps, lows),
        (exists|i: int| 0 <= i < gaps.len() && !keep(#[trigger] gaps[i])) ==> spec_to_fetch(
            gaps.filter(keep),
            now,
        ) < spec_to_fetch(gaps, lows),
    decreases gaps.len(),
{
    reveal(Seq::filter);
    if gaps.len() > 0 {
        let a = gaps.drop_last();
        lemma_sum_filter(a, keep, lows, now);
        assert(a.filter(keep).push(gaps.last()).drop_last() =~= a.filter(keep));
        if exists|i: int| 0 <= i < gaps.len() && !keep(#[trigger] gaps[i]) {
            let i = choose|i: int| 0 <= i < gaps.len() && !keep(#[trigger] gaps[i]);
            if i < a.len() {
                assert(!keep(a[i]));
            }
        }
    }
}

/// HF-6. A gap that begins further down leaves less to fetch.
proof fn lemma_sum_moved(
    gaps: Seq<GapAt>,
    new: Seq<GapAt>,
    lows: Map<u64, int>,
    now: Map<u64, int>,
    line: u64,
)
    requires
        gaps.len() == new.len(),
        forall|i: int| 0 <= i < gaps.len() ==> (#[trigger] new[i]).line == gaps[i].line,
        forall|i: int| 0 <= i < gaps.len() ==> now[(#[trigger] gaps[i]).line] <= lows[gaps[i].line],
        now[line] < lows[line],
    ensures
        spec_to_fetch(new, now) <= spec_to_fetch(gaps, lows),
        (exists|i: int| 0 <= i < gaps.len() && (#[trigger] gaps[i]).line == line) ==> spec_to_fetch(
            new,
            now,
        ) < spec_to_fetch(gaps, lows),
    decreases gaps.len(),
{
    if gaps.len() > 0 {
        let (a, c) = (gaps.drop_last(), new.drop_last());
        lemma_sum_moved(a, c, lows, now, line);
        if exists|i: int| 0 <= i < gaps.len() && (#[trigger] gaps[i]).line == line {
            let i = choose|i: int| 0 <= i < gaps.len() && (#[trigger] gaps[i]).line == line;
            if i < a.len() {
                assert(a[i].line == line);
            }
        }
    }
}

/// HF-6. A page that goes on where its gap begins leaves less to fetch.
proof fn lemma_less(room: Room, page: Happening)
    requires
        spec_sound(room),
        spec_can(room, page),
        spec_goes_down(room, page),
    ensures
        0 <= spec_to_fetch(spec_step(room, page).record.gaps, spec_step(room, page).lows)
            < spec_to_fetch(room.record.gaps, room.lows),
{
    let after = spec_step(room, page);
    let r = room.record;
    lemma_sound_page(room, page);
    assert forall|i: int| 0 <= i < r.gaps.len() implies 0 <= room.lows[(
    #[trigger] r.gaps[i]).line] by {
        assert(spec_open(r, r.gaps[i].line));
    }
    assert forall|i: int| 0 <= i < after.record.gaps.len() implies 0 <= after.lows[(
    #[trigger] after.record.gaps[i]).line] by {
        assert(spec_open(after.record, after.record.gaps[i].line));
    }
    lemma_sum_not_less(after.record.gaps, after.lows);
    if let Happening::Paged { line, from, to, met, created, next, newest, .. } = page {
        if spec_shuts(r, line, met, created) {
            let keep = |gap: GapAt| !spec_closes(line, met, created, gap.line);
            lemma_sum_filter(r.gaps, keep, room.lows, after.lows);
        } else {
            lemma_sum_moved(r.gaps, after.record.gaps, room.lows, after.lows, line);
        }
    }
}

/// HF-6. Each page of several takes at least one from what is to be fetched.
proof fn lemma_all_less(room: Room, pages: Seq<Happening>)
    requires
        spec_sound(room),
        spec_can_run(room, pages),
        spec_all_go_down(room, pages),
    ensures
        spec_sound(spec_run(room, pages)),
        0 <= spec_to_fetch(spec_run(room, pages).record.gaps, spec_run(room, pages).lows)
            <= spec_to_fetch(room.record.gaps, room.lows) - pages.len(),
    decreases pages.len(),
{
    if pages.len() > 0 {
        lemma_all_less(room, pages.drop_last());
        lemma_less(spec_run(room, pages.drop_last()), pages.last());
        lemma_sound_page(spec_run(room, pages.drop_last()), pages.last());
    } else {
        assert forall|i: int| 0 <= i < room.record.gaps.len() implies 0 <= room.lows[(
        #[trigger] room.record.gaps[i]).line] by {
            assert(spec_open(room.record, room.record.gaps[i].line));
        }
        lemma_sum_not_less(room.record.gaps, room.lows);
    }
}

/// What a filter leaves, by what is in it.
proof fn lemma_left(gaps: Seq<GapAt>, keep: spec_fn(GapAt) -> bool, want: Seq<GapAt>)
    requires
        spec_falling(gaps),
        spec_falling(want),
        forall|i: int| 0 <= i < want.len() ==> gaps.contains(#[trigger] want[i]) && keep(want[i]),
        forall|i: int| 0 <= i < gaps.len() && keep(#[trigger] gaps[i]) ==> want.contains(gaps[i]),
    ensures
        gaps.filter(keep) == want,
{
    lemma_filter(gaps, keep);
    lemma_same_down(gaps.filter(keep), want);
}

/// HF-5. The latest of times whose first is no earlier than any other.
proof fn lemma_first_is_latest(times: Seq<u64>)
    requires
        times.len() > 0,
        forall|i: int| 0 <= i < times.len() ==> #[trigger] times[i] <= times[0],
    ensures
        spec_latest(times) == times[0],
{
    lemma_latest(times);
}

/// HF-9. The claim for a room whose newest gap has the latest moment.
proof fn lemma_covers_first(gaps: Seq<GapAt>)
    requires
        gaps.len() > 0,
        forall|i: int|
            0 <= i < gaps.len() ==> (#[trigger] gaps[i]).reached_ms <= gaps[0].reached_ms,
    ensures
        spec_covers(gaps) == Cover::Since(gaps[0].reached_ms),
{
    let all = gaps.map_values(|gap: GapAt| Cover::Since(gap.reached_ms));
    lemma_covers_all(all);
    assert(all[0] == Cover::Since(gaps[0].reached_ms));
}

/// HF-4. The gaps that are left after a page that closes some, by what is in
/// them.
proof fn lemma_page_leaves(
    record: RecordModel,
    line: u64,
    times: Seq<u64>,
    met: Seq<u64>,
    created: bool,
    next: Next,
    newest: Option<u64>,
    want: Seq<GapAt>,
)
    requires
        spec_orderly(record),
        spec_falling(want),
        spec_shuts(record, line, met, created),
        forall|i: int|
            0 <= i < want.len() ==> record.gaps.contains(#[trigger] want[i]) && !spec_closes(
                line,
                met,
                created,
                want[i].line,
            ),
        forall|i: int|
            0 <= i < record.gaps.len() && !spec_closes(
                line,
                met,
                created,
                (#[trigger] record.gaps[i]).line,
            ) ==> want.contains(record.gaps[i]),
    ensures
        spec_paged(record, line, times, met, created, next, newest) == (RecordModel {
            top: record.top,
            gaps: want,
        }),
{
    lemma_left(record.gaps, |gap: GapAt| !spec_closes(line, met, created, gap.line), want);
}

/// What a room looks like, event by event.
spec fn spec_looks(
    room: Room,
    times: Seq<u64>,
    seen: int,
    lost: bool,
    top: u64,
    gaps: Seq<GapAt>,
    held: spec_fn(int) -> bool,
    noted: spec_fn(u64, int) -> bool,
) -> bool {
    &&& room.times == times && room.seen == seen && room.lost == lost
    &&& room.record == (RecordModel { top, gaps })
    &&& forall|p: int| #[trigger] (room.held)(p) <==> held(p)
    &&& forall|n: u64, p: int| #[trigger] (room.noted)(n, p) <==> noted(n, p)
}

/// Every gap on record is that of an open line.
proof fn lemma_opens(record: RecordModel)
    ensures
        forall|i: int|
            0 <= i < record.gaps.len() ==> spec_open(record, (#[trigger] record.gaps[i]).line),
{
}

/// An event of a page that is noted in a line shows the line.
proof fn lemma_shares(room: Room, line: u64, from: int, to: int, place: int)
    requires
        from <= place < to,
        (room.noted)(line, place),
    ensures
        spec_shares(room, line, from, to),
        !spec_blank(room, line),
{
}

/// A line in a page that is older shows an older one.
proof fn lemma_older(met: Seq<u64>, line: u64, i: int)
    requires
        0 <= i < met.len(),
        met[i] < line,
    ensures
        spec_shows_older(met, line),
{
}

/// HF-5. A page of fewer than five that closes nothing leaves the record as it
/// was.
proof fn lemma_moved_is(
    record: RecordModel,
    line: u64,
    times: Seq<u64>,
    met: Seq<u64>,
    next: Next,
    newest: Option<u64>,
)
    requires
        spec_open(record, line),
        !spec_shows_older(met, line),
        times.len() < 5,
        newest is None,
    ensures
        spec_paged(record, line, times, met, false, next, newest) == record,
{
    assert(spec_paged(record, line, times, met, false, next, newest).gaps =~= record.gaps);
}

/// A gap, in short.
spec fn gap_at(line: u64, reached_ms: u64) -> GapAt {
    GapAt { line, reached_ms }
}

/// The first sync of the run in values: it leaves out the third event.
spec fn run_first() -> Happening {
    Happening::Synced {
        from: 3,
        to: 4,
        notes: |place: int| true,
        top: Top::Blank,
        limited: true,
        broken: false,
        now_ms: 60,
    }
}

/// The call at the start after the crash.
spec fn run_again() -> Happening {
    Happening::Renewed { now_ms: 90 }
}

/// The request without a token that fetches what was lost.
spec fn run_lost() -> Happening {
    Happening::Paged {
        line: 3,
        from: 3,
        to: 6,
        notes: |place: int| true,
        met: seq![2u64],
        created: false,
        next: Next::Other,
        newest: Some(95),
    }
}

/// The answer that names no token to go on from.
spec fn run_cut() -> Happening {
    Happening::Paged {
        line: 2,
        from: 2,
        to: 3,
        notes: |place: int| true,
        met: seq![],
        created: false,
        next: Next::None,
        newest: None,
    }
}

/// The answer that reaches the beginning.
spec fn run_rest() -> Happening {
    Happening::Paged {
        line: 2,
        from: 0,
        to: 2,
        notes: |place: int| true,
        met: seq![],
        created: true,
        next: Next::Same,
        newest: None,
    }
}

/// The times of the run's first four events.
spec fn run_times() -> Seq<u64> {
    seq![10u64, 20, 30, 40]
}

/// The times of all its six events.
spec fn run_all_times() -> Seq<u64> {
    run_times() + seq![70u64, 80]
}

/// Which events of the run are held: those from `lo` up to `hi`.
spec fn run_held(lo: int, hi: int) -> spec_fn(int) -> bool {
    |p: int| lo <= p < hi
}

/// Which events of the run are noted in which line: in line 2 those from `lo`
/// up to the fourth, and in line 3 the last three once `up`.
spec fn run_noted(lo: int, up: bool) -> spec_fn(u64, int) -> bool {
    |n: u64, p: int| n == 2 && lo <= p <= 3 || up && n == 3 && 3 <= p < 6
}

/// The first sync, as the run in values says it.
proof fn lemma_run_first(room: Room)
    requires
        room == spec_followed(run_times(), 2, 50),
    ensures
        spec_can(room, run_first()),
        spec_looks(
            spec_step(room, run_first()),
            run_times(),
            4,
            false,
            2,
            seq![gap_at(2, 60)],
            run_held(3, 4),
            run_noted(3, false),
        ),
        spec_step(room, run_first()).lows[2] == 3,
{
}

/// The two events that arrive, and the crash.
proof fn lemma_run_crash(room: Room)
    requires
        spec_looks(
            room,
            run_times(),
            4,
            false,
            2,
            seq![gap_at(2, 60)],
            run_held(3, 4),
            run_noted(3, false),
        ),
        room.lows[2] == 3,
    ensures
        ({
            let more = Happening::Arrives { times: seq![70u64, 80] };
            let crash = Happening::Unheard { to: 6 };
            &&& spec_can(room, more) && spec_can(spec_step(room, more), crash)
            &&& spec_looks(
                spec_step(spec_step(room, more), crash),
                run_all_times(),
                6,
                true,
                2,
                seq![gap_at(2, 60)],
                run_held(3, 4),
                run_noted(3, false),
            )
            &&& spec_step(spec_step(room, more), crash).lows[2] == 3
        }),
{
}

/// The next start.
proof fn lemma_run_again(room: Room)
    requires
        spec_looks(
            room,
            run_all_times(),
            6,
            true,
            2,
            seq![gap_at(2, 60)],
            run_held(3, 4),
            run_noted(3, false),
        ),
        room.lows[2] == 3,
    ensures
        spec_can(room, run_again()),
        spec_looks(
            spec_step(room, run_again()),
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(3, 90), gap_at(2, 60)],
            run_held(3, 4),
            run_noted(3, false),
        ),
        spec_step(room, run_again()).lows[2] == 3,
        spec_step(room, run_again()).lows[3] == 6,
{
    assert((room.noted)(2, 3));
    assert(seq![gap_at(3, 90), gap_at(2, 60)] =~= seq![gap_at(3, 90)] + seq![gap_at(2, 60)]);
}

/// What was lost is fetched, down to line 2.
proof fn lemma_run_lost(room: Room)
    requires
        spec_looks(
            room,
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(3, 90), gap_at(2, 60)],
            run_held(3, 4),
            run_noted(3, false),
        ),
        room.lows[2] == 3,
        room.lows[3] == 6,
    ensures
        spec_can(room, run_lost()),
        spec_looks(
            spec_step(room, run_lost()),
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(2, 60)],
            run_held(3, 6),
            run_noted(3, true),
        ),
        spec_step(room, run_lost()).lows[2] == 3,
{
    let met = seq![2u64];
    let want = seq![gap_at(2, 60)];
    lemma_older(met, 3, 0);
    lemma_shares(room, 2, 3, 6, 3);
    assert(room.record.gaps[1] == want[0]);
    lemma_page_leaves(
        room.record,
        3,
        spec_times(room, 3, 6),
        met,
        false,
        Next::Other,
        Some(95),
        want,
    );
}

/// An end without a token closes nothing.
proof fn lemma_run_cut(room: Room)
    requires
        spec_looks(
            room,
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(2, 60)],
            run_held(3, 6),
            run_noted(3, true),
        ),
        room.lows[2] == 3,
    ensures
        spec_can(room, run_cut()),
        spec_looks(
            spec_step(room, run_cut()),
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(2, 60)],
            run_held(2, 6),
            run_noted(2, true),
        ),
        spec_step(room, run_cut()).lows[2] == 2,
{
    let times = spec_times(room, 2, 3);
    let after = spec_step(room, run_cut());
    lemma_opens(room.record);
    assert(spec_open(room.record, room.record.gaps[0].line));
    lemma_moved_is(room.record, 2, times, seq![], Next::None, None);
    assert(after.record == room.record);
    assert forall|p: int| #[trigger] (after.held)(p) <==> run_held(2, 6)(p) by {
        assert((room.held)(p) <==> run_held(3, 6)(p));
    }
    assert forall|n: u64, p: int| #[trigger] (after.noted)(n, p) <==> run_noted(2, true)(n, p) by {
        assert((room.noted)(n, p) <==> run_noted(3, true)(n, p));
    }
}

/// The beginning of the room closes the last gap.
proof fn lemma_run_rest(room: Room)
    requires
        spec_looks(
            room,
            run_all_times(),
            6,
            false,
            3,
            seq![gap_at(2, 60)],
            run_held(2, 6),
            run_noted(2, true),
        ),
        room.lows[2] == 2,
    ensures
        spec_can(room, run_rest()),
        spec_looks(
            spec_step(room, run_rest()),
            run_all_times(),
            6,
            false,
            3,
            seq![],
            run_held(0, 6),
            run_noted(0, true),
        ),
{
    lemma_opens(room.record);
    assert(spec_open(room.record, room.record.gaps[0].line));
    lemma_page_leaves(
        room.record,
        2,
        spec_times(room, 0, 2),
        seq![],
        true,
        Next::Same,
        None,
        seq![],
    );
}

/// What a room that looks so says of its events: which are due, which are
/// missing, which are on record, and since when nothing is missing.
proof fn lemma_says(
    room: Room,
    times: Seq<u64>,
    seen: int,
    lost: bool,
    top: u64,
    gaps: Seq<GapAt>,
    held: spec_fn(int) -> bool,
    noted: spec_fn(u64, int) -> bool,
)
    requires
        spec_looks(room, times, seen, lost, top, gaps, held, noted),
    ensures
        room.record == (RecordModel { top, gaps }),
        room.lost == lost,
        gaps.len() > 0 && (forall|i: int|
            0 <= i < gaps.len() ==> (#[trigger] gaps[i]).reached_ms <= gaps[0].reached_ms)
            ==> spec_covers(gaps) == Cover::Since(gaps[0].reached_ms),
        gaps.len() == 0 ==> spec_covers(gaps) == Cover::Whole,
        !lost ==> forall|p: int| 0 <= p < seen ==> #[trigger] spec_due(room, p),
        forall|p: int| spec_due(room, p) && !#[trigger] held(p) ==> spec_missing(room, p),
        forall|p: int| #[trigger] held(p) ==> !spec_missing(room, p),
        forall|p: int, e: int| 0 <= p < e && #[trigger] held(e) ==> #[trigger] spec_due(room, p),
        (forall|p: int| 0 <= p < seen ==> #[trigger] held(p)) && (forall|p: int| #[trigger]
            held(p) ==> p < seen) ==> forall|p: int| !#[trigger] spec_missing(room, p),
        (forall|p: int| #[trigger] held(p) ==> p < 4) && lost ==> !spec_due(room, 4),
        gaps.len() > 0 ==> forall|p: int|
            p < room.lows[gaps[0].line] ==> #[trigger] spec_on_record(room, p),
        gaps.len() == 1 ==> forall|p: int|
            p >= room.lows[gaps[0].line] ==> !#[trigger] spec_on_record(room, p),
{
    if gaps.len() > 0 && (forall|i: int|
        0 <= i < gaps.len() ==> (#[trigger] gaps[i]).reached_ms <= gaps[0].reached_ms) {
        lemma_covers_first(gaps);
    }
    assert forall|p: int, e: int| 0 <= p < e && #[trigger] held(e) implies #[trigger] spec_due(
        room,
        p,
    ) by {
        assert((room.held)(e));
    }
    if gaps.len() > 0 {
        assert forall|p: int| p < room.lows[gaps[0].line] implies #[trigger] spec_on_record(
            room,
            p,
        ) by {
            assert(p < room.lows[room.record.gaps[0].line]);
        }
    }
}

/// The first sync of the run with a late one.
spec fn late_first() -> Happening {
    Happening::Synced {
        from: 0,
        to: 1,
        notes: |place: int| true,
        top: Top::Blank,
        limited: false,
        broken: false,
        now_ms: 16,
    }
}

/// Three more events arrive.
spec fn late_more() -> Happening {
    Happening::Arrives { times: seq![20u64, 30, 40] }
}

/// The room list's sync, which brings the newest event alone.
spec fn late_newest() -> Happening {
    Happening::Synced {
        from: 3,
        to: 4,
        notes: |place: int| true,
        top: Top::Apart,
        limited: true,
        broken: false,
        now_ms: 50,
    }
}

/// The older answer that comes after it, with the second event alone.
spec fn late_old() -> Happening {
    Happening::Synced {
        from: 1,
        to: 2,
        notes: |place: int| true,
        top: Top::Apart,
        limited: true,
        broken: false,
        now_ms: 55,
    }
}

/// The page from the gap of line 3, which meets line 1.
spec fn late_down() -> Happening {
    Happening::Paged {
        line: 3,
        from: 0,
        to: 1,
        notes: |place: int| true,
        met: seq![1u64],
        created: false,
        next: Next::Other,
        newest: None,
    }
}

/// The page from the gap of line 2, which shows the lines 3 and 1.
spec fn late_whole() -> Happening {
    Happening::Paged {
        line: 2,
        from: 0,
        to: 3,
        notes: |place: int| true,
        met: seq![3u64, 1, 1],
        created: false,
        next: Next::Other,
        newest: None,
    }
}

/// The times of that run's events.
spec fn late_times() -> Seq<u64> {
    seq![10u64] + seq![20u64, 30, 40]
}

/// Which of its events are held after the step of number `k`.
spec fn late_held(k: int) -> spec_fn(int) -> bool {
    |p: int| p == 0 || k >= 2 && p == 3 || k >= 3 && p == 1 || k >= 4 && p == 2
}

/// Which of its events are noted in which line after the step of number `k`.
spec fn late_noted(k: int) -> spec_fn(u64, int) -> bool {
    |n: u64, p: int|
        n == 1 && p == 0 || k >= 2 && n == 2 && p == 3 || k >= 3 && n == 3 && p == 1 || k >= 4 && n
            == 3 && p == 0 || k >= 5 && n == 2 && 0 <= p < 3
}

/// The first sync and the arrivals, as the run with a late sync says them.
proof fn lemma_late_first(room: Room)
    requires
        room == spec_followed(seq![10u64], 0, 15),
    ensures
        spec_can(room, late_first()),
        spec_can(spec_step(room, late_first()), late_more()),
        spec_looks(
            spec_step(spec_step(room, late_first()), late_more()),
            late_times(),
            1,
            false,
            1,
            seq![gap_at(1, 15)],
            late_held(1),
            late_noted(1),
        ),
        spec_step(spec_step(room, late_first()), late_more()).lows[1] == 0,
{
}

/// The newest event alone: line 2 begins.
proof fn lemma_late_newest(room: Room)
    requires
        spec_looks(
            room,
            late_times(),
            1,
            false,
            1,
            seq![gap_at(1, 15)],
            late_held(1),
            late_noted(1),
        ),
        room.lows[1] == 0,
    ensures
        spec_can(room, late_newest()),
        spec_looks(
            spec_step(room, late_newest()),
            late_times(),
            4,
            false,
            2,
            seq![gap_at(2, 50), gap_at(1, 15)],
            late_held(2),
            late_noted(2),
        ),
        spec_step(room, late_newest()).lows[1] == 0,
        spec_step(room, late_newest()).lows[2] == 3,
{
    assert((room.noted)(1, 0));
    assert(seq![gap_at(2, 50), gap_at(1, 15)] =~= seq![gap_at(2, 50)] + seq![gap_at(1, 15)]);
}

/// The late sync: line 3 begins below line 2.
proof fn lemma_late_old(room: Room)
    requires
        spec_looks(
            room,
            late_times(),
            4,
            false,
            2,
            seq![gap_at(2, 50), gap_at(1, 15)],
            late_held(2),
            late_noted(2),
        ),
        room.lows[1] == 0,
        room.lows[2] == 3,
    ensures
        spec_can(room, late_old()),
        spec_looks(
            spec_step(room, late_old()),
            late_times(),
            4,
            false,
            3,
            seq![gap_at(3, 55), gap_at(2, 50), gap_at(1, 15)],
            late_held(3),
            late_noted(3),
        ),
        spec_step(room, late_old()).lows[1] == 0,
        spec_step(room, late_old()).lows[2] == 3,
        spec_step(room, late_old()).lows[3] == 1,
{
    assert((room.noted)(2, 3));
    assert(seq![gap_at(3, 55), gap_at(2, 50), gap_at(1, 15)] =~= seq![gap_at(3, 55)] + seq![
        gap_at(2, 50),
        gap_at(1, 15),
    ]);
}

/// The page from line 3 closes its own gap and not that of line 2.
proof fn lemma_late_down(room: Room)
    requires
        spec_looks(
            room,
            late_times(),
            4,
            false,
            3,
            seq![gap_at(3, 55), gap_at(2, 50), gap_at(1, 15)],
            late_held(3),
            late_noted(3),
        ),
        room.lows[1] == 0,
        room.lows[2] == 3,
        room.lows[3] == 1,
    ensures
        spec_can(room, late_down()),
        spec_looks(
            spec_step(room, late_down()),
            late_times(),
            4,
            false,
            3,
            seq![gap_at(2, 50), gap_at(1, 15)],
            late_held(3),
            late_noted(4),
        ),
        spec_step(room, late_down()).lows[1] == 0,
        spec_step(room, late_down()).lows[2] == 3,
{
    let met = seq![1u64];
    let want = seq![gap_at(2, 50), gap_at(1, 15)];
    lemma_shares(room, 1, 0, 1, 0);
    lemma_older(met, 3, 0);
    lemma_page_leaves(room.record, 3, spec_times(room, 0, 1), met, false, Next::Other, None, want);
}

/// The page from line 2 closes that.
proof fn lemma_late_whole(room: Room)
    requires
        spec_looks(
            room,
            late_times(),
            4,
            false,
            3,
            seq![gap_at(2, 50), gap_at(1, 15)],
            late_held(3),
            late_noted(4),
        ),
        room.lows[1] == 0,
        room.lows[2] == 3,
    ensures
        spec_can(room, late_whole()),
        spec_looks(
            spec_step(room, late_whole()),
            late_times(),
            4,
            false,
            3,
            seq![gap_at(1, 15)],
            late_held(4),
            late_noted(5),
        ),
{
    let m = seq![3u64, 1, 1];
    let want = seq![gap_at(1, 15)];
    lemma_shares(room, 1, 0, 3, 0);
    assert(room.record.gaps[1] == want[0]);
    lemma_page_leaves(room.record, 2, spec_times(room, 0, 3), m, false, Next::Other, None, want);
}

/// HF-7. Rows in another order are the same rows.
proof fn lemma_same_rows(rows: Seq<GapAt>, gaps: Seq<GapAt>)
    requires
        rows.to_multiset() == gaps.to_multiset(),
    ensures
        forall|gap: GapAt| rows.contains(gap) <==> gaps.contains(gap),
{
    rows.to_multiset_ensures();
    gaps.to_multiset_ensures();
    assert forall|gap: GapAt| rows.contains(gap) <==> gaps.contains(gap) by {
        assert(gaps.contains(gap) <==> gaps.to_multiset().count(gap) > 0);
    }
}

/// HF-7. Whose gaps a restored record has: the last clauses of the contract.
proof fn lemma_restored_lines(top: u64, rows: Seq<GapAt>, record: RecordModel)
    requires
        spec_restored(top, rows, record),
    ensures
        forall|line: u64|
            #![trigger spec_open(record, line)]
            spec_open(record, line) <==> exists|i: int|
                0 <= i < rows.len() && (#[trigger] rows[i]).line == line,
        rows.len() == 0 ==> record.gaps.len() == 0 && record.top == top,
{
    if rows.len() == 0 && record.gaps.len() > 0 {
        assert(rows.contains(record.gaps[0]));
    }
}

/// HF-7. A restored record is in order.
proof fn lemma_restored_is(top: u64, rows: Seq<GapAt>, record: RecordModel)
    requires
        spec_restored(top, rows, record),
    ensures
        spec_orderly(record),
        spec_falling(record.gaps),
{
}

/// HF-7. The record that no row makes.
proof fn lemma_restored_none(top: u64)
    ensures
        spec_restored(top, seq![], RecordModel { top, gaps: seq![] }),
{
}

/// Whether `at` is where a row goes among gaps that go down by their lines:
/// behind all of newer lines, and at the one of its own line if there is one.
spec fn spec_place(gaps: Seq<GapAt>, row: GapAt, at: int) -> bool {
    &&& 0 <= at <= gaps.len()
    &&& forall|i: int| 0 <= i < at ==> (#[trigger] gaps[i]).line > row.line
    &&& at < gaps.len() ==> gaps[at].line <= row.line
}

/// HF-12. A wait that has come to its most stays there.
proof fn lemma_again_most(counted: u32, failures: u32)
    requires
        counted <= failures,
        spec_again_in(counted) == AGAIN_MOST_MS,
    ensures
        spec_again_in(failures) == AGAIN_MOST_MS,
    decreases failures,
{
    if counted < failures {
        lemma_again_most(counted, (failures - 1) as u32);
    }
}

/// HF-1. After every run of steps, nothing is missing that is not on record: a
/// missing event lies below the line of an open gap. So where no gap is open,
/// none is missing.
pub proof fn lemma_hf1_nothing_is_missing_unnoticed(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    steps: Seq<Happening>,
)
    requires
        0 <= seen <= times.len(),
        steps.len() < u64::MAX - 1,
        spec_can_run(spec_followed(times, seen, now_ms), steps),
    ensures
        ({
            let room = spec_run(spec_followed(times, seen, now_ms), steps);
            forall|place: int| #[trigger] spec_missing(room, place) ==> spec_on_record(room, place)
        }),
{
    let start = spec_followed(times, seen, now_ms);
    lemma_sound_start(times, seen, now_ms);
    lemma_sound_run(start, steps);
    let room = spec_run(start, steps);
    assert forall|place: int| #[trigger] spec_missing(room, place) implies spec_on_record(
        room,
        place,
    ) by {
        lemma_missing(room, place);
    }
}

/// HF-2. After every run in which the clock was right and the events' times were
/// in their order, what the record claims is true: of the events later than the
/// moment it names, none is missing.
pub proof fn lemma_hf2_the_claim_is_true(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    steps: Seq<Happening>,
)
    requires
        0 <= seen <= times.len(),
        steps.len() < u64::MAX - 1,
        spec_can_run(spec_followed(times, seen, now_ms), steps),
        spec_in_order(times),
        forall|place: int| 0 <= place < times.len() ==> #[trigger] times[place] <= now_ms,
        spec_clock_right_run(spec_followed(times, seen, now_ms), steps),
    ensures
        ({
            let room = spec_run(spec_followed(times, seen, now_ms), steps);
            forall|place: int| #[trigger]
                spec_missing(room, place) ==> (spec_covers(room.record.gaps) matches Cover::Since(
                    moment,
                ) && room.times[place] <= moment)
        }),
{
    let start = spec_followed(times, seen, now_ms);
    lemma_sound_start(times, seen, now_ms);
    lemma_sound_run(start, steps);
    lemma_claims_run(start, steps);
    let room = spec_run(start, steps);
    assert forall|place: int| #[trigger] spec_missing(room, place) implies (spec_covers(
        room.record.gaps,
    ) matches Cover::Since(moment) && room.times[place] <= moment) by {
        lemma_missing(room, place);
        let i = choose|i: int|
            0 <= i < room.record.gaps.len() && place < room.lows[(
            #[trigger] room.record.gaps[i]).line];
        let all = room.record.gaps.map_values(|gap: GapAt| Cover::Since(gap.reached_ms));
        lemma_covers_all(all);
        assert(all[i] == Cover::Since(room.record.gaps[i].reached_ms));
        assert(room.record.gaps.contains(room.record.gaps[i]));
    }
}

/// HF-6. A page of at least one event that goes on where its gap begins leaves
/// less to fetch, whatever it closes.
pub proof fn lemma_hf6_a_page_leaves_less(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    steps: Seq<Happening>,
    page: Happening,
)
    requires
        0 <= seen <= times.len(),
        steps.len() < u64::MAX - 1,
        spec_can_run(spec_followed(times, seen, now_ms), steps),
        spec_can(spec_run(spec_followed(times, seen, now_ms), steps), page),
        spec_goes_down(spec_run(spec_followed(times, seen, now_ms), steps), page),
    ensures
        ({
            let before = spec_run(spec_followed(times, seen, now_ms), steps);
            let after = spec_step(before, page);
            0 <= spec_to_fetch(after.record.gaps, after.lows) < spec_to_fetch(
                before.record.gaps,
                before.lows,
            )
        }),
{
    let start = spec_followed(times, seen, now_ms);
    lemma_sound_start(times, seen, now_ms);
    lemma_sound_run(start, steps);
    lemma_less(spec_run(start, steps), page);
}

/// HF-6. So the fetching of what is on record ends: no more such pages follow
/// each other than there is to fetch.
pub proof fn lemma_hf6_the_fetching_ends(
    times: Seq<u64>,
    seen: int,
    now_ms: u64,
    steps: Seq<Happening>,
    pages: Seq<Happening>,
)
    requires
        0 <= seen <= times.len(),
        steps.len() + pages.len() < u64::MAX - 1,
        spec_can_run(spec_followed(times, seen, now_ms), steps),
        spec_can_run(spec_run(spec_followed(times, seen, now_ms), steps), pages),
        spec_all_go_down(spec_run(spec_followed(times, seen, now_ms), steps), pages),
    ensures
        ({
            let room = spec_run(spec_followed(times, seen, now_ms), steps);
            pages.len() <= spec_to_fetch(room.record.gaps, room.lows)
        }),
{
    let start = spec_followed(times, seen, now_ms);
    lemma_sound_start(times, seen, now_ms);
    lemma_sound_run(start, steps);
    lemma_all_less(spec_run(start, steps), pages);
}

/// HF-7. What is written of a record comes back as the same record, in whatever
/// order the rows are read.
pub proof fn lemma_hf7_comes_back(record: RecordModel, rows: Seq<GapAt>, again: RecordModel)
    requires
        spec_orderly(record),
        rows.to_multiset() == record.gaps.to_multiset(),
        spec_restored(record.top, rows, again),
    ensures
        again == record,
{
    lemma_same_rows(rows, record.gaps);
    lemma_same_down(again.gaps, record.gaps);
}

/// HF-7. Rows that no record has: two of one line, and one above the top.
pub proof fn lemma_hf7_damaged_rows_in_values(again: RecordModel)
    requires
        spec_restored(
            2,
            seq![
                GapAt { line: 1, reached_ms: 50 },
                GapAt { line: 4, reached_ms: 90 },
                GapAt { line: 1, reached_ms: 70 },
            ],
            again,
        ),
    ensures
        again == (RecordModel {
            top: 4,
            gaps: seq![GapAt { line: 4, reached_ms: 90 }, GapAt { line: 1, reached_ms: 70 }],
        }),
{
    hide(spec_noted);
    let rows = seq![
        GapAt { line: 1, reached_ms: 50 },
        GapAt { line: 4, reached_ms: 90 },
        GapAt { line: 1, reached_ms: 70 },
    ];
    let want = seq![GapAt { line: 4, reached_ms: 90 }, GapAt { line: 1, reached_ms: 70 }];
    lemma_noting_gap(again.gaps, rows[1]);
    lemma_noting_gap(again.gaps, rows[2]);
    lemma_same_down(again.gaps, want);
}

/// HF-1 in a run written out: a room of four events is followed, of which two
/// went by in syncs. The first sync leaves out the third and brings the fourth.
/// Two more arrive, and the process crashes while a sync brings them. At the
/// next start nothing later than that moment is claimed, though the index was
/// told of no sync. One request without a token fetches what was lost. The next
/// answer brings the third event and names no token to go on from, which closes
/// nothing; and the one after that reaches the beginning.
pub proof fn lemma_hf1_a_run_in_values()
    ensures
        ({
            let start = spec_followed(seq![10u64, 20, 30, 40], 2, 50);
            let all = |place: int| true;
            let first = Happening::Synced {
                from: 3,
                to: 4,
                notes: all,
                top: Top::Blank,
                limited: true,
                broken: false,
                now_ms: 60,
            };
            let more = Happening::Arrives { times: seq![70u64, 80] };
            let crash = Happening::Unheard { to: 6 };
            let again = Happening::Renewed { now_ms: 90 };
            let lost = Happening::Paged {
                line: 3,
                from: 3,
                to: 6,
                notes: all,
                met: seq![2u64],
                created: false,
                next: Next::Other,
                newest: Some(95),
            };
            let cut = Happening::Paged {
                line: 2,
                from: 2,
                to: 3,
                notes: all,
                met: seq![],
                created: false,
                next: Next::None,
                newest: None,
            };
            let rest = Happening::Paged {
                line: 2,
                from: 0,
                to: 2,
                notes: all,
                met: seq![],
                created: true,
                next: Next::Same,
                newest: None,
            };
            let one = spec_step(start, first);
            let crashed = spec_step(spec_step(one, more), crash);
            let two = spec_step(crashed, again);
            let three = spec_step(two, lost);
            let four = spec_step(three, cut);
            let five = spec_step(four, rest);
            // Each step can happen.
            &&& spec_can(start, first)
            &&& spec_can(one, more)
            &&& spec_can(spec_step(one, more), crash)
            &&& spec_can(crashed, again)
            &&& spec_can(two, lost)
            &&& spec_can(three, cut)
            &&& spec_can(
                four,
                rest,
            )
            // What is missing, and what is on record of it.
            &&& spec_missing(one, 0) && spec_missing(one, 2) && !spec_missing(one, 3)
            &&& one.record.gaps == seq![GapAt { line: 2, reached_ms: 60 }]
            &&& spec_on_record(one, 2) && !spec_on_record(one, 3)
            &&& crashed.lost && !spec_due(crashed, 4)
            &&& spec_missing(two, 4) && spec_missing(two, 5)
            &&& two.record.gaps == seq![
                GapAt { line: 3, reached_ms: 90 },
                GapAt { line: 2, reached_ms: 60 },
            ]
            &&& spec_due(three, 5) && !spec_missing(three, 4) && !spec_missing(three, 5)
            &&& spec_missing(three, 2)
            &&& three.record.gaps == seq![GapAt { line: 2, reached_ms: 60 }]
            &&& !spec_missing(four, 2) && spec_missing(four, 1)
            &&& four.record.gaps == seq![GapAt { line: 2, reached_ms: 60 }]
            &&& five.record.gaps.len() == 0
            &&& forall|place: int|
                !#[trigger] spec_missing(
                    five,
                    place,
                )
                // HF-2. What is claimed: the events 4 and 5 carry the times 70
                // and 80, event 2 the time 30.
            &&& spec_covers(one.record.gaps) == Cover::Since(60)
            &&& spec_covers(two.record.gaps) == Cover::Since(90)
            &&& spec_covers(three.record.gaps) == Cover::Since(60)
            &&& spec_covers(four.record.gaps) == Cover::Since(60)
            &&& spec_covers(five.record.gaps) == Cover::Whole
        }),
{
    hide(spec_step);
    let start = spec_followed(seq![10u64, 20, 30, 40], 2, 50);
    let one = spec_step(start, run_first());
    let ready = spec_step(one, Happening::Arrives { times: seq![70u64, 80] });
    let crashed = spec_step(ready, Happening::Unheard { to: 6 });
    let two = spec_step(crashed, run_again());
    let three = spec_step(two, run_lost());
    let four = spec_step(three, run_cut());
    lemma_run_first(start);
    lemma_run_crash(one);
    lemma_run_again(crashed);
    lemma_run_lost(two);
    lemma_run_cut(three);
    lemma_run_rest(four);
    lemma_says(
        two,
        run_all_times(),
        6,
        false,
        3,
        seq![gap_at(3, 90), gap_at(2, 60)],
        run_held(3, 4),
        run_noted(3, false),
    );
    lemma_says(
        four,
        run_all_times(),
        6,
        false,
        3,
        seq![gap_at(2, 60)],
        run_held(2, 6),
        run_noted(2, true),
    );
}

/// HF-1 in a run in which a limited sync comes late: the room list's sync brings
/// the fourth event and says that it left some out, and an older answer of
/// another connection, taken in after it, brings the second alone. The lines
/// then do not lie in the order of their numbers: line 3 is below line 2. A page
/// from the gap of line 3 meets line 1. It does not show line 2, so the gap of
/// line 2 stays, below which the third event is missing still.
pub proof fn lemma_hf1_a_late_sync_in_values()
    ensures
        ({
            let start = spec_followed(seq![10u64], 0, 15);
            let all = |place: int| true;
            let first = Happening::Synced {
                from: 0,
                to: 1,
                notes: all,
                top: Top::Blank,
                limited: false,
                broken: false,
                now_ms: 16,
            };
            let more = Happening::Arrives { times: seq![20u64, 30, 40] };
            let newest = Happening::Synced {
                from: 3,
                to: 4,
                notes: all,
                top: Top::Apart,
                limited: true,
                broken: false,
                now_ms: 50,
            };
            let late = Happening::Synced {
                from: 1,
                to: 2,
                notes: all,
                top: Top::Apart,
                limited: true,
                broken: false,
                now_ms: 55,
            };
            let down = Happening::Paged {
                line: 3,
                from: 0,
                to: 1,
                notes: all,
                met: seq![1u64],
                created: false,
                next: Next::Other,
                newest: None,
            };
            let whole = Happening::Paged {
                line: 2,
                from: 0,
                to: 3,
                notes: all,
                met: seq![3u64, 1, 1],
                created: false,
                next: Next::Other,
                newest: None,
            };
            let one = spec_step(spec_step(start, first), more);
            let two = spec_step(one, newest);
            let three = spec_step(two, late);
            let four = spec_step(three, down);
            let five = spec_step(four, whole);
            &&& spec_can(start, first)
            &&& spec_can(spec_step(start, first), more)
            &&& spec_can(one, newest)
            &&& spec_can(two, late)
            &&& spec_can(three, down)
            &&& spec_can(four, whole)
            &&& three.record.gaps == seq![
                GapAt { line: 3, reached_ms: 55 },
                GapAt { line: 2, reached_ms: 50 },
                GapAt { line: 1, reached_ms: 15 },
            ]
            &&& spec_missing(three, 2) && !spec_missing(three, 1)
            &&& four.record.gaps == seq![
                GapAt { line: 2, reached_ms: 50 },
                GapAt { line: 1, reached_ms: 15 },
            ]
            &&& spec_missing(four, 2) && spec_on_record(four, 2)
            &&& spec_covers(four.record.gaps) == Cover::Since(50)
            &&& !spec_missing(five, 2)
            &&& five.record.gaps == seq![GapAt { line: 1, reached_ms: 15 }]
        }),
{
    hide(spec_step);
    let start = spec_followed(seq![10u64], 0, 15);
    let one = spec_step(spec_step(start, late_first()), late_more());
    let two = spec_step(one, late_newest());
    let three = spec_step(two, late_old());
    let four = spec_step(three, late_down());
    lemma_late_first(start);
    lemma_late_newest(one);
    lemma_late_old(two);
    lemma_late_down(three);
    lemma_late_whole(four);
    lemma_says(
        four,
        late_times(),
        4,
        false,
        3,
        seq![gap_at(2, 50), gap_at(1, 15)],
        late_held(3),
        late_noted(4),
    );
}

/// HF-3 and HF-4 in steps written out: a room is followed, its first sync is
/// limited, one brings only what is new, a second gap opens, a page of it goes
/// on, the next shows line 2, one from there has no token to go on from, and the
/// last one the beginning.
pub proof fn lemma_hf4_a_room_in_values()
    ensures
        ({
            // Line 1 held nothing, so its gap is not kept beside that of line 2.
            let one = spec_synced(spec_begin(1_000), Top::Blank, true, false, 2_000);
            let two = spec_synced(one, Top::Apart, false, false, 3_000);
            let three = spec_synced(two, Top::Apart, true, false, 9_000);
            let page = seq![8_900u64, 8_800, 8_700, 8_600, 8_500, 8_400];
            let old = seq![1_500u64, 1_400, 1_300, 1_200, 1_100];
            let four = spec_paged(three, 3, page, seq![], false, Next::Other, None);
            let five = spec_paged(four, 3, seq![3_000u64], seq![2u64], false, Next::Other, None);
            let six = spec_paged(five, 2, old, seq![], false, Next::None, None);
            let seven = spec_paged(six, 2, seq![900u64], seq![], true, Next::None, None);
            &&& one == (RecordModel { top: 2, gaps: seq![GapAt { line: 2, reached_ms: 2_000 }] })
            &&& two == one
            &&& three == (RecordModel {
                top: 3,
                gaps: seq![
                    GapAt { line: 3, reached_ms: 9_000 },
                    GapAt { line: 2, reached_ms: 2_000 },
                ],
            })
            &&& spec_covers(three.gaps) == Cover::Since(
                9_000,
            )
            // The fifth from the end, not the last.
            &&& four.gaps[0] == (GapAt { line: 3, reached_ms: 8_800 })
            &&& five == (RecordModel { top: 3, gaps: one.gaps })
            &&& spec_covers(five.gaps) == Cover::Since(
                2_000,
            )
            // No token closes nothing.
            &&& six.gaps == seq![GapAt { line: 2, reached_ms: 1_500 }]
            &&& seven.gaps.len() == 0
            &&& spec_covers(seven.gaps) == Cover::Whole
        }),
{
    let one = spec_synced(spec_begin(1_000), Top::Blank, true, false, 2_000);
    assert(one.gaps =~= seq![gap_at(2, 2_000)]);
    let three = spec_synced(one, Top::Apart, true, false, 9_000);
    assert(three.gaps =~= seq![gap_at(3, 9_000), gap_at(2, 2_000)]);
    lemma_covers_first(three.gaps);
    let page = seq![8_900u64, 8_800, 8_700, 8_600, 8_500, 8_400];
    let old = seq![1_500u64, 1_400, 1_300, 1_200, 1_100];
    assert(spec_tail(page) =~= seq![8_800u64, 8_700, 8_600, 8_500, 8_400]);
    lemma_first_is_latest(spec_tail(page));
    lemma_first_is_latest(old);
    assert(three.gaps[0].line == 3);
    let four = spec_paged(three, 3, page, seq![], false, Next::Other, None);
    assert(four.gaps =~= seq![gap_at(3, 8_800), gap_at(2, 2_000)]);
    assert(four.gaps[0].line == 3 && four.gaps[1].line == 2);
    let met = seq![2u64];
    assert(met[0] < 3);
    assert(one.gaps[0] == four.gaps[1]);
    lemma_page_leaves(four, 3, seq![3_000u64], met, false, Next::Other, None, one.gaps);
    lemma_covers_first(one.gaps);
    assert(one.gaps[0].line == 2);
    let five = spec_paged(four, 3, seq![3_000u64], met, false, Next::Other, None);
    let six = spec_paged(five, 2, old, seq![], false, Next::None, None);
    assert(six.gaps =~= seq![gap_at(2, 1_500)]);
    assert(six.gaps[0].line == 2);
    lemma_page_leaves(six, 2, seq![900u64], seq![], true, Next::None, None, seq![]);
}

/// HF-4. Which gaps a page closes, line by line.
pub proof fn lemma_hf4_shown_lines_in_values()
    ensures
        ({
            let four = GapAt { line: 4, reached_ms: 90 };
            let three = GapAt { line: 3, reached_ms: 70 };
            let two = GapAt { line: 2, reached_ms: 50 };
            let one = GapAt { line: 1, reached_ms: 30 };
            let record = RecordModel { top: 4, gaps: seq![four, three, two, one] };
            let times = seq![60u64, 40, 20];
            // It shows the lines 3 and 1: from 4 to 3 and from 3 to 1 nothing is
            // missing. Line 2 is not in it, and what is below line 1 is unknown.
            &&& spec_paged(record, 4, times, seq![1u64, 3, 1], false, Next::Other, None).gaps
                == seq![two, one]
            // Line 2 lies elsewhere.
            &&& spec_paged(record, 3, times, seq![1u64], false, Next::Other, None).gaps == seq![
                four,
                two,
                one,
            ]
            // A newer line in the page says nothing, nor does a missing token
            // beside an older one.
            &&& spec_paged(record, 3, times, seq![4u64, 2], false, Next::None, None).gaps == seq![
                four,
                two,
                one,
            ]
            // The beginning of the room closes what the page shows, and no more.
            &&& spec_paged(record, 4, times, seq![2u64], true, Next::None, None).gaps == seq![
                three,
                one,
            ]
            &&& spec_paged(record, 2, seq![], seq![], true, Next::Other, None).gaps == seq![
                four,
                three,
                one,
            ]
            // Neither: nothing closes, whatever the token.
            &&& spec_paged(record, 2, times, seq![], false, Next::None, None) == record
            &&& spec_paged(record, 2, times, seq![2u64, 3], false, Next::Same, None) == record
            &&& spec_paged(record, 5, times, seq![1u64], true, Next::None, None) == record
        }),
{
    let four = GapAt { line: 4, reached_ms: 90 };
    let three = GapAt { line: 3, reached_ms: 70 };
    let two = GapAt { line: 2, reached_ms: 50 };
    let one = GapAt { line: 1, reached_ms: 30 };
    let gaps = seq![four, three, two, one];
    let record = RecordModel { top: 4, gaps };
    let times = seq![60u64, 40, 20];
    let a = seq![1u64, 3, 1];
    let w = seq![two, one];
    lemma_page_leaves(record, 4, times, a, false, Next::Other, None, w);
    let b = seq![1u64];
    lemma_older(b, 3, 0);
    let w = seq![four, two, one];
    lemma_page_leaves(record, 3, times, b, false, Next::Other, None, w);
    let c = seq![4u64, 2];
    lemma_page_leaves(record, 3, times, c, false, Next::None, None, w);
    let d = seq![2u64];
    assert(d[0] == 2);
    let w = seq![three, one];
    lemma_page_leaves(record, 4, times, d, true, Next::None, None, w);
    let w = seq![four, three, one];
    lemma_page_leaves(record, 2, seq![], seq![], true, Next::Other, None, w);
    let e = seq![2u64, 3];
    assert(spec_paged(record, 2, times, e, false, Next::Same, None).gaps =~= gaps);
}

/// HF-5 in times written out.
pub proof fn lemma_hf5_reached_in_values()
    ensures
// The times are in order: the fifth from the end.

        spec_reached(100, seq![95u64, 90, 80, 70, 60, 50], None) == 90,
        // Four of the last five are forged, and the fifth holds.
        spec_reached(100, seq![95u64, 90, 1, 2, 3, 4], None) == 90,
        // All five are old.
        spec_reached(100, seq![95u64, 5, 1, 2, 3, 4], None) == 5,
        // Five are enough, and four are not.
        spec_reached(100, seq![90u64, 80, 70, 60, 50], None) == 90,
        spec_reached(100, seq![4u64, 3, 2, 1], None) == 100,
        // Never less far than before.
        spec_reached(100, seq![500u64, 400, 300, 200, 150], None) == 100,
        spec_reached(100, seq![], None) == 100,
        // Without a token, from the newest event at the time of the answer.
        spec_reached(100, seq![500u64, 400, 300, 200, 150], Some(600)) == 500,
        spec_reached(100, seq![500u64, 400], Some(600)) == 600,
{
    assert(spec_tail(seq![95u64, 90, 80, 70, 60, 50]) =~= seq![90u64, 80, 70, 60, 50]);
    assert(spec_tail(seq![95u64, 90, 1, 2, 3, 4]) =~= seq![90u64, 1, 2, 3, 4]);
    assert(spec_tail(seq![95u64, 5, 1, 2, 3, 4]) =~= seq![5u64, 1, 2, 3, 4]);
    lemma_first_is_latest(seq![90u64, 80, 70, 60, 50]);
    lemma_first_is_latest(seq![90u64, 1, 2, 3, 4]);
    lemma_first_is_latest(seq![5u64, 1, 2, 3, 4]);
    lemma_first_is_latest(seq![500u64, 400, 300, 200, 150]);
}

/// HF-8. Down to where is fetched, in moments written out: 90 days before a
/// moment in November 2023, a span that goes back before 1970, and *only what
/// arrives*.
pub proof fn lemma_hf8_floors_in_values()
    ensures
        spec_floor(Some(Depth::Days(90)), 1_700_000_000_000, 5) == Floor::Since(1_692_224_000_000),
        spec_floor(Some(Depth::Days(u32::MAX)), 1_700_000_000_000, 5) == Floor::Since(0),
        spec_wanted(
            seq![GapAt { line: 3, reached_ms: 40 }, GapAt { line: 2, reached_ms: 60 }],
            Floor::Since(50),
        ) == Some(GapAt { line: 2, reached_ms: 60 }),
        spec_wanted(seq![GapAt { line: 3, reached_ms: 50 }], Floor::Since(50)) == None::<GapAt>,
        // What was there before kyubi followed the room, at 1,000, is not
        // wanted; what a sync left out at 2,000 is; and after the user cancelled
        // at 3,000 that is not wanted either.
        ({
            let begun = spec_begin(1_000);
            let cut = spec_synced(begun, Top::Blank, true, false, 2_000);
            let arriving = Some(Depth::Arriving);
            &&& spec_wanted(begun.gaps, spec_floor(arriving, 9_000, 1_000)) is None
            &&& spec_wanted(cut.gaps, spec_floor(arriving, 9_000, 1_000)) == Some(
                GapAt { line: 2, reached_ms: 2_000 },
            )
            &&& spec_wanted(cut.gaps, spec_floor(arriving, 9_000, 3_000)) is None
        }),
{
    reveal_with_fuel(spec_wanted, 3);
}

/// HF-10. The order of the rooms is one: of two places, exactly one goes before
/// the other, and what goes before what goes before goes before.
pub proof fn lemma_hf10_one_order(rooms: Seq<Waits>, now_ms: u64)
    ensures
        forall|i: int, k: int|
            i != k ==> (#[trigger] spec_ahead(rooms, now_ms, i, k) <==> !spec_ahead(
                rooms,
                now_ms,
                k,
                i,
            )),
        forall|i: int, j: int, k: int| #[trigger]
            spec_ahead(rooms, now_ms, i, j) && #[trigger] spec_ahead(rooms, now_ms, j, k)
                ==> spec_ahead(rooms, now_ms, i, k),
{
}

/// HF-10 in rooms written out, 100 days after the clock began: 0, 1 and 2 months
/// back, by kind, by activity and by the pages they took.
pub proof fn lemma_hf10_rooms_in_values()
    ensures
        ({
            let now_ms = 8_640_000_000u64;
            let room = |reached_ms: u64, first: bool, active_ms: u64, pages: u32|
                Waits { reached_ms, first, active_ms, not_before_ms: 0, pages };
            let rooms =
                seq![
            // 40 days back, a direct message, active today.

                room(5_184_000_000, true, 8_640_000_000, 0),
                // 29 days back, a public room.
                room(6_134_400_000, false, 5, 0),
                // 1 day back, a public room, with an older message.
                room(8_553_600_000, false, 4, 99),
                // 2 days back, a direct message.
                room(8_467_200_000, true, 3, 7),
                // Exactly 30 days back.
                room(6_048_000_000, true, 9, 0),
                // Ahead of the clock, a public room.
                room(9_000_000_000, false, 5, 0),
                // 1 day back, a direct message, after a hundred pages.
                room(8_553_600_000, true, 8, 100),
                // 40 days back, active today, after 200 pages.
                room(5_184_000_000, true, 8_640_000_000, 200),
            ];
            // The direct message of this month, then the public rooms by their
            // newest message and their place, then the month before, with the
            // room that took a hundred pages, and last the one that took 200.
            &&& spec_ahead(rooms, now_ms, 3, 1)
            &&& spec_ahead(rooms, now_ms, 1, 5)
            &&& spec_ahead(rooms, now_ms, 5, 2)
            &&& spec_ahead(rooms, now_ms, 2, 0)
            &&& spec_ahead(rooms, now_ms, 0, 4)
            &&& spec_ahead(rooms, now_ms, 4, 6)
            &&& spec_ahead(rooms, now_ms, 6, 7)
        }),
{
}

/// HF-15. No room keeps the rest from their turn. One that took a hundred pages
/// for each month which another one's gap is back, and a hundred more, goes
/// behind that one, if it had no hundred pages yet. The pages of a room count
/// how often it was asked for, so that is how often it can be at most.
pub proof fn lemma_hf15_no_room_keeps_the_rest(
    rooms: Seq<Waits>,
    now_ms: u64,
    i: int,
    k: int,
    months: nat,
)
    requires
        i != k,
        rooms[k].reached_ms + (months + 1) * 2_592_000_000 > now_ms,
        rooms[k].pages < 100 * (months + 1),
        rooms[i].pages >= 100 * (months + 1),
    ensures
        !spec_ahead(rooms, now_ms, i, k),
        spec_ahead(rooms, now_ms, k, i),
{
}

} // verus!
