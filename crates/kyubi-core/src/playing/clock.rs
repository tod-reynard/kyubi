// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The time of a file that plays: where it is, which picture is on screen, and
//! how far the process works ahead.
//!
//! Part of component 168 of
//! [verification.md](../../../../docs/verification.md), "The playing process",
//! properties PL-14 to PL-18, for
//! [video-playback.md](../../../../docs/plans/video-playback.md#picture-sound-and-time).
//! Moments of the file and of the system's clock are in microseconds, each
//! from a start of its own. The shell holds the pictures and the sound that the
//! process gave and nobody saw or heard yet, and asks:
//!
//! - [`Clock`] where the file is. The sound card tells it what it plays
//!   ([`Clock::heard`]); without sound the pictures say how far there is
//!   something to show ([`Clock::there`]).
//! - [`due`] which of the waiting pictures is shown now. Those before it are
//!   dropped.
//! - [`ahead`] whether to ask the process for more.
//! - [`jump`] and [`tenth`] where a key leads.
use vstd::prelude::*;

verus! {

/// PL-17. So many waiting pictures are enough.
pub const ENOUGH_PICTURES: usize = 4;

/// PL-17. No more pictures are asked for once those that wait have so many
/// bytes: 128 MiB.
pub const MOST_WAITING_BYTES: u64 = 134_217_728;

/// PL-17. So much waiting sound is enough: half a second.
pub const ENOUGH_SOUND: u64 = 500_000;

/// PL-17. No more sound is asked for once so much waits: 30 seconds.
pub const MOST_WAITING_SOUND: u64 = 30_000_000;

/// Where a file is while it plays. It goes on by the system's clock, but never
/// past what there is to see or hear, so that it stands while the file loads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// Where it was when it was last told of something.
    at: u64,
    /// How far there is something to see or hear.
    until: u64,
    /// The system's time then, if it runs.
    since: Option<u64>,
}

impl Clock {
    /// Where it was when it was last told of something.
    pub closed spec fn at(self) -> u64 {
        self.at
    }

    /// How far it may go.
    pub closed spec fn until(self) -> u64 {
        self.until
    }

    /// Since when it runs, if it does.
    pub closed spec fn since(self) -> Option<u64> {
        self.since
    }

    /// It is never past what there is.
    #[verifier::type_invariant]
    pub closed spec fn fits(self) -> bool {
        self.at <= self.until
    }

    /// PL-15. Where the file is at a time: as far on as the time that went by,
    /// if it runs, and no farther than there is something.
    pub open spec fn spec_position(self, now: u64) -> int {
        let gone = if self.since() is Some && now > self.since()->0 {
            now - self.since()->0
        } else {
            0
        };
        if self.at() + gone > self.until() {
            self.until() as int
        } else {
            self.at() + gone
        }
    }

    /// A file at its start that doesn't run and of which nothing is there.
    pub fn new() -> (r: Clock)
        ensures
            r.at() == 0,
            r.until() == 0,
            r.since() is None,
    {
        Clock { at: 0, until: 0, since: None }
    }

    /// Where the file is.
    ///
    /// - PL-15: it stands while it doesn't run and where nothing is there yet.
    /// - PL-14: no precondition, never panics, never overflows.
    pub fn position(&self, now: u64) -> (r: u64)
        ensures
            r == self.spec_position(now),
            self.at() <= r <= self.until(),
            self.since() is None ==> r == self.at(),
    {
        proof {
            use_type_invariant(&*self);
        }
        let gone = match self.since {
            Some(since) if now > since => now - since,
            _ => 0,
        };
        if gone > self.until - self.at {
            self.until
        } else {
            self.at + gone
        }
    }

    /// Whether it runs.
    pub fn runs(&self) -> (r: bool)
        ensures
            r == self.since() is Some,
    {
        self.since.is_some()
    }

    /// It goes on.
    ///
    /// - PL-15: from where it is.
    /// - PL-14: no precondition, never panics.
    pub fn run(&mut self, now: u64)
        ensures
            final(self).until() == old(self).until(),
            final(self).since() == Some(now),
            final(self).at() == old(self).spec_position(now),
    {
        let at = self.position(now);
        *self = Clock { at, until: self.until, since: Some(now) };
    }

    /// It stops.
    ///
    /// - PL-15: where it is.
    /// - PL-14: no precondition, never panics.
    pub fn pause(&mut self, now: u64)
        ensures
            final(self).until() == old(self).until(),
            final(self).since() is None,
            final(self).at() == old(self).spec_position(now),
    {
        let at = self.position(now);
        *self = Clock { at, until: self.until, since: None };
    }

    /// There is something to see up to `until` now.
    ///
    /// - PL-15: it goes on from where it is, so the time it stood for want of
    ///   something is not made up for.
    /// - PL-14: no precondition, never panics.
    pub fn there(&mut self, until: u64, now: u64)
        ensures
            final(self).at() == old(self).spec_position(now),
            final(self).until() == (if until > old(self).spec_position(now) {
                until as int
            } else {
                old(self).spec_position(now)
            }),
            final(self).since() == (if old(self).since() is Some {
                Some(now)
            } else {
                None
            }),
    {
        let at = self.position(now);
        let until = if until > at {
            until
        } else {
            at
        };
        let since = if self.since.is_some() {
            Some(now)
        } else {
            None
        };
        *self = Clock { at, until, since };
    }

    /// The sound card plays the moments from `from` to `until` now, or nothing
    /// if the two are the same.
    ///
    /// - PL-15: the sound leads: the file is where it is heard, and no farther
    ///   than what the card was given.
    /// - PL-14: no precondition, never panics.
    pub fn heard(&mut self, from: u64, until: u64, now: u64)
        ensures
            final(self).at() == from,
            final(self).until() == (if until > from {
                until
            } else {
                from
            }),
            final(self).since() == (if old(self).since() is Some {
                Some(now)
            } else {
                None
            }),
    {
        let until = if until > from {
            until
        } else {
            from
        };
        let since = if self.since.is_some() {
            Some(now)
        } else {
            None
        };
        *self = Clock { at: from, until, since };
    }

    /// The file goes on from `to`, of which nothing is there yet.
    ///
    /// - PL-15: it stands there until something is, and runs then if it ran.
    /// - PL-14: no precondition, never panics.
    pub fn jumped(&mut self, to: u64, now: u64)
        ensures
            final(self).at() == to,
            final(self).until() == to,
            final(self).since() == (if old(self).since() is Some {
                Some(now)
            } else {
                None
            }),
    {
        self.heard(to, to, now);
    }
}

/// PL-15. A clock never goes back by itself, and one that runs and has
/// something before it goes exactly as fast as the system's.
pub proof fn lemma_pl15_it_goes_as_time_does(clock: Clock, now: u64, later: u64)
    requires
        now <= later,
    ensures
        clock.spec_position(now) <= clock.spec_position(later),
        clock.spec_position(later) - clock.spec_position(now) <= later - now,
        clock.since() is Some && clock.since()->0 <= now && clock.at() + later - clock.since()->0
            <= clock.until() ==> clock.spec_position(later) - clock.spec_position(now) == later
            - now,
{
}

/// PL-15. A clock in values: it runs from second 5 of the system's time, at the
/// file's start, with two seconds there. At second 6 it is at 1, from second 7
/// on it stands at 2. More comes at second 9, and at second 10 it is at 3.
pub proof fn lemma_pl15_a_clock_in_values(first: Clock, second: Clock)
    requires
        first.at() == 0 && first.until() == 2_000_000 && first.since() == Some(5_000_000u64),
        second.at() == first.spec_position(9_000_000) && second.until() == 4_000_000
            && second.since() == Some(9_000_000u64),
    ensures
        first.spec_position(0) == 0,
        first.spec_position(6_000_000) == 1_000_000,
        first.spec_position(7_000_000) == 2_000_000,
        first.spec_position(9_000_000) == 2_000_000,
        second.spec_position(10_000_000) == 3_000_000,
        second.spec_position(60_000_000) == 4_000_000,
{
}

/// PL-16. Whether a picture for the moment `at` may be seen where the file is.
/// A damaged file has moments before its start.
pub open spec fn spec_is_due(at: i64, position: u64) -> bool {
    at <= position
}

/// Decides which of the waiting pictures, whose moments are `times` in the
/// order they came, is shown now. Those before it are dropped, and `None`
/// leaves what is on screen. `shown` says whether something of this file is on
/// screen since it was opened or last jumped.
///
/// - PL-16: the last one whose moment has come, so that a slow computer skips
///   pictures and stays with the sound. After a jump the first is shown even
///   before its moment, since a file seldom has a picture for exactly the
///   moment asked for.
/// - PL-14: no precondition, never panics.
pub fn due(times: &[i64], position: u64, shown: bool) -> (r: Option<usize>)
    ensures
        r matches Some(i) ==> {
            &&& i < times@.len()
            &&& spec_is_due(times@[i as int], position) || !shown && i == 0
            &&& forall|j: int| i < j < times@.len() ==> !spec_is_due(#[trigger] times@[j], position)
        },
        r is None ==> {
            &&& forall|j: int|
                0 <= j < times@.len() ==> !spec_is_due(#[trigger] times@[j], position)
            &&& shown || times@.len() == 0
        },
{
    let mut i = times.len();
    while i > 0
        invariant
            i <= times@.len(),
            forall|j: int| i <= j < times@.len() ==> !spec_is_due(#[trigger] times@[j], position),
        decreases i,
    {
        i -= 1;
        let at = times[i];
        #[expect(clippy::cast_sign_loss, reason = "it is not negative there")]
        if at < 0 || at as u64 <= position {
            return Some(i);
        }
    }
    if !shown && times.len() > 0 {
        Some(0)
    } else {
        None
    }
}

/// What to do about more of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ahead {
    /// Ask the process for more.
    Ask,
    /// Enough waits.
    Rest,
    /// No sound comes although the pictures that wait are as many as there may
    /// be. The file goes on without, until some comes.
    Silent,
}

/// PL-17. What waits of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// Whether the file has pictures.
    pub video: bool,
    /// How many wait.
    pub pictures: usize,
    /// Their bytes together.
    pub picture_bytes: u64,
    /// Whether the file has sound.
    pub audio: bool,
    /// How much sound waits, in microseconds.
    pub sound: u64,
}

/// PL-17. Whether no more pictures are needed.
pub open spec fn spec_pictures_enough(w: Waiting) -> bool {
    !w.video || w.pictures >= 4 || w.picture_bytes >= 134_217_728
}

/// PL-17. Whether no more sound is needed.
pub open spec fn spec_sound_enough(w: Waiting) -> bool {
    !w.audio || w.sound >= 500_000
}

/// Decides whether the process is asked for more. It gives pictures and sound
/// in the order the file has them, so that wanting one brings both.
///
/// - PL-17: it is asked while pictures or sound are short, and never once as
///   much of either waits as may. Where that is so for the pictures and no
///   sound waits, the file goes on without sound, since pictures that wait for
///   sound would wait for ever if the sound is over before them.
/// - PL-14: no precondition, never panics.
pub fn ahead(waiting: &Waiting) -> (r: Ahead)
    ensures
        r == Ahead::Ask <==> {
            &&& !(spec_pictures_enough(*waiting) && spec_sound_enough(*waiting))
            &&& waiting.picture_bytes < 134_217_728
            &&& waiting.sound < 30_000_000
        },
        r == Ahead::Silent <==> {
            &&& waiting.video && waiting.picture_bytes >= 134_217_728
            &&& waiting.audio && waiting.sound == 0
        },
{
    let full = waiting.picture_bytes >= MOST_WAITING_BYTES;
    if waiting.video && full && waiting.audio && waiting.sound == 0 {
        return Ahead::Silent;
    }
    let pictures = !waiting.video || waiting.pictures >= ENOUGH_PICTURES || full;
    let sound = !waiting.audio || waiting.sound >= ENOUGH_SOUND;
    if (pictures && sound) || full || waiting.sound >= MOST_WAITING_SOUND {
        Ahead::Rest
    } else {
        Ahead::Ask
    }
}

/// PL-18. The least of a moment and the file's end, where that is known.
pub open spec fn spec_within(at: int, length: Option<u64>) -> int {
    if at < 0 {
        0
    } else if length is Some && at > length->0 {
        length->0 as int
    } else if at > u64::MAX {
        u64::MAX as int
    } else {
        at
    }
}

/// Where a jump by so much from here leads.
///
/// - PL-18: exactly so far, but never before the start nor past the end.
/// - PL-14: no precondition, never panics, never overflows.
pub fn jump(position: u64, by: i64, length: Option<u64>) -> (r: u64)
    ensures
        r == spec_within(position + by, length),
{
    let to = if by < 0 {
        #[expect(clippy::cast_sign_loss, reason = "it is not negative there")]
        let back = if by == i64::MIN {
            9_223_372_036_854_775_808
        } else {
            (-by) as u64
        };
        position.saturating_sub(back)
    } else {
        #[expect(clippy::cast_sign_loss, reason = "it is not negative there")]
        let by = by as u64;
        position.saturating_add(by)
    };
    match length {
        Some(length) if to > length => length,
        _ => to,
    }
}

/// Where the digit `tenths` leads in a file of `length`.
///
/// - PL-18: 0 to its start and each next one a tenth farther. More than nine
///   is nine.
/// - PL-14: no precondition, never panics, never overflows.
pub fn tenth(length: u64, tenths: u8) -> (r: u64)
    ensures
        tenths <= 9 ==> r == length / 10 * tenths,
        tenths > 9 ==> r == length / 10 * 9,
        r <= length,
{
    let tenths = if tenths > 9 {
        9
    } else {
        tenths
    };
    assert(length / 10 * tenths <= length) by (nonlinear_arith)
        requires
            tenths <= 9,
    ;
    length / 10 * tenths as u64
}

/// PL-18. Jumps in values, in a file of a minute.
pub proof fn lemma_pl18_jumps_in_values()
    ensures
        spec_within(20_000_000int + 5_000_000, Some(60_000_000)) == 25_000_000,
        spec_within(2_000_000int - 5_000_000, Some(60_000_000)) == 0,
        spec_within(58_000_000int + 5_000_000, Some(60_000_000)) == 60_000_000,
        spec_within(58_000_000int + 5_000_000, None) == 63_000_000,
{
}

} // verus!
