// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The time of a file that plays: where it is, which picture is on screen, and
//! how far the process works ahead.
//!
//! Part of component 168 of
//! [verification.md](../../../../docs/verification.md), "The playing process",
//! properties VP-14 to VP-19, VP-24, VP-25, VP-28 and VP-29, for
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
//! - [`asks`] whether to ask the process for more, [`goes_silent`] whether to go
//!   on without sound, and [`is_done`] whether the file is over.
//! - [`plays`] what the sound card gets each time it has room, and
//!   [`silent_until`] how far it gets silence where no sound waits.
//! - [`jump`] and [`tenth`] where a key leads, [`picture_before`] where a step
//!   back does, and [`way_back`] where to go after a jump that failed.
//! - [`is_short`] whether to say that the file loads.
use vstd::prelude::*;

verus! {

/// VP-17. So many waiting pictures are enough.
pub const ENOUGH_PICTURES: usize = 4;

/// VP-17. No more pictures are asked for once those that wait have so many
/// bytes: 128 MiB.
pub const MOST_WAITING_BYTES: u64 = 134_217_728;

/// VP-17. No more pictures are asked for once so many wait, however small they
/// are: each costs kyubi more than its bytes.
pub const MOST_WAITING_PICTURES: usize = 1024;

/// VP-17. So much waiting sound is enough: half a second.
pub const ENOUGH_SOUND: u64 = 500_000;

/// VP-17. No more sound is asked for once so much waits: 30 seconds.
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

    /// VP-15. Where the file is at a time: as far on as the time that went by,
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
    pub fn at_start() -> (r: Clock)
        ensures
            r.at() == 0,
            r.until() == 0,
            r.since() is None,
    {
        Clock { at: 0, until: 0, since: None }
    }

    /// Where the file is.
    ///
    /// - VP-15: it stands while it doesn't run and where nothing is there yet.
    /// - VP-14: no precondition, never panics, never overflows.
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
    /// - VP-15: from where it is.
    /// - VP-14: no precondition, never panics.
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
    /// - VP-15: where it is.
    /// - VP-14: no precondition, never panics.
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
    /// - VP-15: it goes on from where it is, so the time it stood for want of
    ///   something is not made up for.
    /// - VP-14: no precondition, never panics.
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

    /// The sound card plays the moment `from` now, and was given everything up
    /// to `until`. It is given sound ahead of time, so `from` is what it had
    /// before, less what it says it is behind.
    ///
    /// - VP-15: the sound leads: the file is where it is heard, and no farther
    ///   than what the card was given.
    /// - VP-14: no precondition, never panics.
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
    /// - VP-15: it stands there until something is, and runs then if it ran.
    /// - VP-14: no precondition, never panics.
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

/// VP-15. A clock never goes back by itself, and one that runs and has
/// something before it goes exactly as fast as the system's.
pub proof fn lemma_vp15_it_goes_as_time_does(clock: Clock, now: u64, later: u64)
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

/// VP-15. A clock in values: it runs from second 5 of the system's time, at the
/// file's start, with two seconds there. At second 6 it is at 1, from second 7
/// on it stands at 2. More comes at second 9, and at second 10 it is at 3.
pub proof fn lemma_vp15_a_clock_in_values(first: Clock, second: Clock)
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

/// VP-16. Whether a picture for the moment `at` may be seen where the file is.
/// A damaged file has moments before its start.
pub open spec fn spec_is_due(at: i64, position: u64) -> bool {
    at <= position
}

/// Decides which of the waiting pictures, whose moments are `times` in the
/// order they came, is shown now. Those before it are dropped, and `None`
/// leaves what is on screen. `shown` says whether something of this file is on
/// screen since it was opened or last jumped.
///
/// - VP-16: the last one whose moment has come, so that a slow computer skips
///   pictures and stays with the sound. After a jump the first is shown even
///   before its moment, since a file seldom has a picture for exactly the
///   moment asked for.
/// - VP-14: no precondition, never panics.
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
    if !shown && !times.is_empty() {
        Some(0)
    } else {
        None
    }
}

/// VP-17. What waits of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// Whether the process said that no more comes.
    pub over: bool,
    /// Whether the file has pictures.
    pub video: bool,
    /// How many wait.
    pub pictures: usize,
    /// Their bytes together.
    pub picture_bytes: u64,
    /// Whether the file has sound, and there is a sound card to play it.
    pub audio: bool,
    /// How much sound waits, in microseconds.
    pub sound: u64,
    /// Whether the file went on in silence, and no sound came since.
    pub silent: bool,
}

/// VP-17. Whether no more pictures are needed.
pub open spec fn spec_pictures_enough(w: Waiting) -> bool {
    !w.video || w.pictures >= 4 || w.picture_bytes >= 134_217_728
}

/// VP-17. Whether no more sound is needed.
pub open spec fn spec_sound_enough(w: Waiting) -> bool {
    !w.audio || w.sound >= 500_000
}

/// VP-17. Whether as many pictures wait as may.
pub open spec fn spec_pictures_most(w: Waiting) -> bool {
    w.pictures >= 1_024 || w.picture_bytes >= 134_217_728
}

/// VP-17. Whether the file goes on where no sound waits.
pub open spec fn spec_goes_silent(w: Waiting) -> bool {
    w.over || spec_pictures_most(w) || w.silent && w.pictures > 0
}

/// VP-17. Whether the process is asked for more.
pub open spec fn spec_asks(w: Waiting) -> bool {
    &&& !w.over
    &&& !(spec_pictures_enough(w) && spec_sound_enough(w))
    &&& !spec_pictures_most(w)
    &&& w.sound < 30_000_000
}

/// Decides whether the process is asked for more. It gives pictures and sound
/// in the order of their moments, so that wanting one brings both.
///
/// - VP-17: it is asked while pictures or sound are short, but never once as
///   much of either waits as may, nor once the file is over.
/// - VP-14: no precondition, never panics.
pub fn asks(waiting: &Waiting) -> (r: bool)
    ensures
        r <==> spec_asks(*waiting),
        // In literal terms: what kyubi holds of a process that lies has an end.
        r ==> waiting.pictures < 1_024 && waiting.picture_bytes < 134_217_728 && waiting.sound
            < 30_000_000,
{
    let short = waiting.video && waiting.pictures < ENOUGH_PICTURES || waiting.audio
        && waiting.sound < ENOUGH_SOUND;
    short && !waiting.over && !as_many_as_may(waiting) && waiting.sound < MOST_WAITING_SOUND
}

fn as_many_as_may(waiting: &Waiting) -> (r: bool)
    ensures
        r <==> spec_pictures_most(*waiting),
{
    waiting.pictures >= MOST_WAITING_PICTURES || waiting.picture_bytes >= MOST_WAITING_BYTES
}

/// Decides whether the file goes on although no sound for it waits.
///
/// - VP-17: it does once no sound can come before pictures are seen: when the
///   file is over, or as many pictures wait as may. Without that, pictures
///   that wait for sound would wait for ever where the sound ends before them.
///   From then on, until sound comes, each picture that waits is enough: sound
///   comes before its pictures, so none is missing for them, and a file that
///   stood until as many wait again would go slower than time does.
/// - VP-14: no precondition, never panics.
pub fn goes_silent(waiting: &Waiting) -> (r: bool)
    ensures
        r <==> waiting.sound == 0 && spec_goes_silent(*waiting),
        // In literal terms: only the first silence after sound needs more than
        // one picture.
        waiting.sound == 0 && waiting.silent && waiting.pictures > 0 ==> r,
        !waiting.silent && !waiting.over && waiting.pictures < 1_024 && waiting.picture_bytes
            < 134_217_728 ==> !r,
{
    waiting.sound == 0 && (waiting.over || as_many_as_may(waiting) || waiting.silent
        && waiting.pictures > 0)
}

/// VP-17. A file whose sound is heard never waits for ever: where no sound is
/// there, either more is asked for or it goes on in silence.
pub proof fn lemma_vp17_it_never_waits_for_nothing(w: Waiting)
    requires
        w.audio && w.sound == 0 && !w.over,
    ensures
        spec_asks(w) || spec_pictures_most(w),
{
}

/// Whether nothing of the file is left to see or hear.
///
/// - VP-17: once the process said so and nothing waits.
pub fn is_done(waiting: &Waiting) -> (r: bool)
    ensures
        r <==> waiting.over && waiting.pictures == 0 && waiting.sound == 0,
{
    waiting.over && waiting.pictures == 0 && waiting.sound == 0
}

/// VP-19. How far sound may be from its moment before that is mended: 960
/// moments of sound, 20 milliseconds. Moments are rounded, and to mend each
/// rounding would be heard.
pub const LEAST_GAP: u64 = 960;

/// A piece of sound that waits, in moments of sound.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// Its first moment.
    pub from: u64,
    /// The moment after its last.
    pub end: u64,
}

/// What the sound card gets next. All numbers count moments of sound, of which
/// a second has 48000.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Played {
    /// This much of the first piece that waits, after so much of it that is
    /// thrown away.
    Sound {
        /// Thrown away.
        skip: u64,
        /// Given to the card.
        len: u64,
    },
    /// The first piece that waits is over already, and is thrown away.
    Late,
    /// Silence of this length, which counts as time of the file.
    Silence {
        /// Its length.
        len: u64,
    },
    /// Silence in which the file stands.
    Nothing,
}

/// Decides what the sound card gets that was given everything up to the moment
/// `at` and has room for `room`. `next` is the first piece of sound that waits,
/// `silent` is what [`goes_silent`] says, and
/// `until` what [`silent_until`] says of the last picture that waits.
///
/// - VP-19: each piece is heard at its moment. Where the next one is later,
///   there is silence up to it, in which pictures go on; where it is earlier,
///   the part that is past is not heard, so that the file never goes back.
///   Without sound the file goes on in silence as far as there are pictures,
///   if it may, and else it stands.
/// - VP-14: no precondition, never panics, never overflows.
pub fn plays(at: u64, next: Option<Piece>, silent: bool, until: u64, room: u64) -> (r: Played)
    ensures
// What is late, or has nothing in it.

        r == Played::Late <==> next is Some && (next->0.end <= at || next->0.end <= next->0.from),
        r matches Played::Sound { skip, len } ==> {
            &&& next is Some
            &&& next->0.from <= at + 960
            &&& next->0.from + skip + len <= next->0.end
            &&& len <= room
            &&& len == room || next->0.from + skip + len == next->0.end
            &&& skip == (if at > next->0.from + 960 {
                at - next->0.from
            } else {
                0
            })
        },
        r matches Played::Silence { len } ==> {
            &&& len <= room
            &&& match next {
                Some(Piece { from, .. }) => from > at + 960 && (len == room || at + len == from),
                None => silent && until > at && (len == room || at + len == until),
            }
        },
        r == Played::Nothing <==> next is None && !(silent && until > at),
{
    match next {
        Some(Piece { from, end }) => if end <= at || end <= from {
            Played::Late
        } else if from > at && from - at > LEAST_GAP {
            Played::Silence { len: least(from - at, room) }
        } else {
            let skip = if at > from && at - from > LEAST_GAP {
                at - from
            } else {
                0
            };
            Played::Sound { skip, len: least(end - from - skip, room) }
        },
        None => if silent && until > at {
            Played::Silence { len: least(until - at, room) }
        } else {
            Played::Nothing
        },
    }
}

fn least(a: u64, b: u64) -> (r: u64)
    ensures
        r == (if a < b {
            a
        } else {
            b
        }),
{
    if a < b {
        a
    } else {
        b
    }
}

/// VP-19. The moment of sound that a moment of the file is.
pub open spec fn spec_sound_at(us: int) -> int {
    us * 6 / 125
}

/// The number of moments of sound up to a moment of the file, and none for one
/// before its start.
///
/// - VP-19: 48000 a second, rounded down.
/// - VP-14: no precondition, never panics, never overflows.
pub fn sound_at(us: i64) -> (r: u64)
    ensures
        us <= 0 ==> r == 0,
        us > 0 ==> r == spec_sound_at(us as int),
{
    if us <= 0 {
        0
    } else {
        #[expect(clippy::cast_sign_loss, reason = "it is not negative there")]
        let us = us as u64;
        us / 125 * 6 + us % 125 * 6 / 125
    }
}

/// The moment of the file, in microseconds, up to which so much sound is.
///
/// - VP-19: 48000 a second, rounded down; the most there can be where it would
///   be more.
/// - VP-14: no precondition, never panics, never overflows.
pub fn time_of(sound: u64) -> (r: u64)
    ensures
        r == (if sound as int * 125 / 6 > u64::MAX {
            u64::MAX as int
        } else {
            sound as int * 125 / 6
        }),
{
    let (whole, rest) = (sound / 6, sound % 6);
    if whole > (u64::MAX - 105) / 125 {
        u64::MAX
    } else {
        whole * 125 + rest * 125 / 6
    }
}

/// VP-29. The fewest moments of sound that last as long as `us`.
pub open spec fn spec_sound_for(us: int) -> int {
    (us * 6 + 124) / 125
}

/// The fewest moments of sound that last as long as `us`.
#[expect(clippy::manual_div_ceil, reason = "Verus has no specification of div_ceil")]
fn sound_for(us: u64) -> (r: u64)
    ensures
        r == spec_sound_for(us as int),
        r <= us / 125 * 6 + 6,
{
    us / 125 * 6 + (us % 125 * 6 + 124) / 125
}

/// Decides up to which moment of sound a file goes on in silence, where no
/// sound waits and [`goes_silent`] lets it. `last` is the moment of the last
/// picture that waits, and `behind` how long after now the card is heard.
///
/// - VP-29: for as long as the card is behind past that picture, both rounded
///   up, whether the file is over or not. What is heard now is never past what
///   the card was given less what it is behind, so with less the clock could
///   stand before every picture that waits, and no more would be asked for.
/// - VP-14: no precondition, never panics, never overflows.
pub fn silent_until(last: u64, behind: u64) -> (r: u64)
    ensures
        r == spec_sound_for(last as int) + spec_sound_for(behind as int),
        // In literal terms: what is heard once the card was given all of it is
        // the last picture's moment or later, and less than two moments of sound
        // later.
        last <= r as int * 125 / 6 - behind < last + 42,
{
    sound_for(last) + sound_for(behind)
}

/// VP-29. Once the card was given its silence, the clock that is told so stands
/// at the last picture's moment or later, whatever time it is, and that picture
/// is due. The card may be less far behind by then than when its silence was
/// measured.
pub proof fn lemma_vp29_the_last_picture_is_seen(
    clock: Clock,
    last: i64,
    measured: u64,
    behind: u64,
    now: u64,
)
    requires
        last >= 0,
        behind <= measured,
        ({
            let given = spec_sound_for(last as int) + spec_sound_for(measured as int);
            &&& clock.at() == given * 125 / 6 - behind
            &&& clock.until() >= clock.at()
        }),
    ensures
        0 <= clock.spec_position(now) <= u64::MAX,
        spec_is_due(last, clock.spec_position(now) as u64),
{
}

/// VP-29. What keeps a file from standing before its pictures for ever, however
/// far the card is behind and however few of them may wait: where no more is
/// asked for and no sound waits, it may go on in silence, and once the card was
/// given the silence up to `last`, each picture of a moment `first` that is not
/// later is due. That the card is given all of it is `plays`'s to say.
pub proof fn lemma_vp29_it_never_stands_before_a_picture(
    w: Waiting,
    clock: Clock,
    first: i64,
    last: i64,
    measured: u64,
    behind: u64,
    now: u64,
)
    requires
        w.audio && w.sound == 0 && !spec_asks(w),
        first <= last && last >= 0,
        behind <= measured,
        ({
            let given = spec_sound_for(last as int) + spec_sound_for(measured as int);
            &&& clock.at() == given * 125 / 6 - behind
            &&& clock.until() >= clock.at()
        }),
    ensures
        spec_goes_silent(w),
        0 <= clock.spec_position(now) <= u64::MAX,
        spec_is_due(first, clock.spec_position(now) as u64),
        spec_is_due(last, clock.spec_position(now) as u64),
{
}

/// VP-29. In values: of 3840 by 2160 five pictures are as many as may wait. At
/// 60 a second they span 66666 microseconds, and a card that is 200 milliseconds
/// behind, given silence up to the last of them, is heard 133355 before the
/// first. It needs 60800 moments, of which it plays the last picture's.
pub proof fn lemma_vp29_large_pictures_in_values(w: Waiting)
    requires
        w.video && w.audio && !w.over && !w.silent && w.sound == 0,
        w.picture_bytes == w.pictures * (3_840 * 2_160 * 4),
    ensures
        w.pictures == 4 ==> spec_asks(w) && !spec_goes_silent(w),
        w.pictures == 5 ==> !spec_asks(w) && spec_pictures_most(w),
        spec_sound_at(1_066_666) * 125 / 6 - 200_000 == 866_645,
        !spec_is_due(1_000_000, 866_645),
        spec_sound_for(1_066_666) + spec_sound_for(200_000) == 60_800,
        60_800int * 125 / 6 - 200_000 == 1_066_666,
        spec_is_due(1_066_666, 1_066_666),
{
}

/// VP-29. In values: a film's picture at 1958333 and a card that is 30
/// milliseconds behind need 95440 moments of sound, which the card plays up to
/// 1958333. Rounded down and without what it is behind they were 93999, of which
/// 1928312 is heard at most, and the picture never came.
pub proof fn lemma_vp29_a_film_in_values()
    ensures
        spec_sound_for(1_958_333) + spec_sound_for(30_000) == 95_440,
        95_440int * 125 / 6 - 30_000 == 1_958_333,
        spec_sound_at(1_958_333) == 93_999,
        93_999int * 125 / 6 - 30_000 == 1_928_312,
        !spec_is_due(1_958_333, 1_928_312),
{
}

/// VP-19. Moments of sound in values: 48000 for a second, and one for each 20.83
/// microseconds.
pub proof fn lemma_vp19_sound_in_values()
    ensures
        spec_sound_at(1_000_000) == 48_000,
        spec_sound_at(20) == 0,
        spec_sound_at(21) == 1,
{
}

/// VP-18. The least of a moment and the file's end, where that is known.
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
/// - VP-18: exactly so far, but never before the start nor past the end.
/// - VP-14: no precondition, never panics, never overflows.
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
/// - VP-18: 0 to its start and each next one a tenth farther. More than nine
///   is nine.
/// - VP-14: no precondition, never panics, never overflows.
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
    length / 10 * u64::from(tenths)
}

/// VP-18. Jumps in values, in a file of a minute.
pub proof fn lemma_vp18_jumps_in_values()
    ensures
        spec_within(20_000_000int + 5_000_000, Some(60_000_000)) == 25_000_000,
        spec_within(2_000_000int - 5_000_000, Some(60_000_000)) == 0,
        spec_within(58_000_000int + 5_000_000, Some(60_000_000)) == 60_000_000,
        spec_within(58_000_000int + 5_000_000, None) == 63_000_000,
{
}

/// VP-24. How far back a picture is where nothing says when the one before it
/// was: a 25th of a second.
pub const USUAL_GAP: u64 = 40_000;

/// VP-24. The longest pause between two pictures that is taken for the usual
/// one: a second.
pub const MOST_GAP: u64 = 1_000_000;

/// VP-24. How often in a row the way back is doubled at most.
pub const MOST_DOUBLED: u32 = 12;

/// VP-24. How far back a step goes that has nothing else to go by.
pub open spec fn spec_gap(at: u64, after: Option<u64>, failed: int) -> int {
    let next = if after is Some && at < after->0 <= at + 1_000_000 {
        after->0 - at
    } else {
        40_000
    };
    if failed <= 0 {
        next
    } else {
        (if next < 40_000 {
            40_000
        } else {
            next
        }) * vstd::arithmetic::power2::pow2(
            (if failed > 12 {
                12
            } else {
                failed
            }) as nat,
        )
    }
}

/// Where the picture before the one at the moment `at` is. `before` is the
/// moment of the picture that was on screen before it, and `after` that of the
/// next that waits, where they are known. `failed` says how many steps back in
/// a row have led from this picture to itself: the first picture from the place
/// they went to on was this one again, which happens in a file whose pictures
/// stand for long.
///
/// - VP-24: where `before` is earlier than `at`, there. Otherwise as far back
///   as the next picture is ahead, or a 25th of a second where there is none or
///   it is more than a second away; and twice as far for each step that led
///   nowhere. Never before the start.
/// - VP-14: no precondition, never panics, never overflows.
pub fn picture_before(at: u64, before: Option<u64>, after: Option<u64>, failed: u32) -> (r: u64)
    ensures
        before is Some && before->0 < at ==> r == before->0,
        !(before is Some && before->0 < at) ==> r as int == {
            let gap = spec_gap(at, after, failed as int);
            if gap <= at {
                at - gap
            } else {
                0
            }
        },
        at > 0 ==> r < at,
{
    proof {
        vstd::arithmetic::power2::lemma2_to64();
    }
    match before {
        Some(before) if before < at => return before,
        _ => {},
    }
    let mut gap = match after {
        Some(after) if after > at && after - at <= MOST_GAP => after - at,
        _ => USUAL_GAP,
    };
    if failed > 0 {
        if gap < USUAL_GAP {
            gap = USUAL_GAP;
        }
        let ghost least = gap;
        let doubled = if failed > MOST_DOUBLED {
            MOST_DOUBLED
        } else {
            failed
        };
        let mut i = 0;
        while i < doubled
            invariant
                i <= doubled <= 12,
                40_000 <= least <= 1_000_000,
                gap == least * vstd::arithmetic::power2::pow2(i as nat),
                least <= gap <= 1_000_000 * 4_096,
            decreases doubled - i,
        {
            proof {
                vstd::arithmetic::power2::lemma2_to64();
                vstd::arithmetic::power2::lemma_pow2_unfold((i + 1) as nat);
                vstd::arithmetic::power2::lemma_pow2_strictly_increases(i as nat, 12);
                lemma_twice(least as int, i as nat);
            }
            gap *= 2;
            i += 1;
        }
    }
    at.saturating_sub(gap)
}

proof fn lemma_twice(least: int, i: nat)
    requires
        0 <= least <= 1_000_000,
        i < 12,
    ensures
        least * vstd::arithmetic::power2::pow2(i + 1) == 2 * (least
            * vstd::arithmetic::power2::pow2(i)),
        2 * (least * vstd::arithmetic::power2::pow2(i)) <= 1_000_000 * 4_096,
{
    use vstd::arithmetic::power2::{
        lemma2_to64,
        lemma_pow2_strictly_increases,
        lemma_pow2_unfold,
        pow2,
    };
    lemma2_to64();
    lemma_pow2_unfold(i + 1);
    if i < 11 {
        lemma_pow2_strictly_increases(i, 11);
    }
    let p = pow2(i) as int;
    assert(least * (2 * p) == 2 * (least * p)) by (nonlinear_arith);
    assert(least * p <= 1_000_000 * 2_048) by (nonlinear_arith)
        requires
            0 <= least <= 1_000_000,
            0 <= p <= 2_048,
    ;
}

/// VP-24. Steps back in values, from a picture at one minute: by the next
/// picture's distance, by a 25th of a second where that is unknown or odd, then
/// twice, four times and in the end 4096 times as far.
pub proof fn lemma_vp24_steps_in_values()
    ensures
        spec_gap(60_000_000, Some(60_100_000), 0) == 100_000,
        spec_gap(60_000_000, Some(60_100_000), 1) == 200_000,
        spec_gap(60_000_000, Some(60_100_000), 2) == 400_000,
        spec_gap(60_000_000, Some(62_000_000), 0) == 40_000,
        spec_gap(60_000_000, None, 0) == 40_000,
        spec_gap(60_000_000, None, 1) == 80_000,
        spec_gap(60_000_000, None, 12) == 163_840_000,
        spec_gap(60_000_000, None, 4_000_000) == 163_840_000,
        spec_gap(60_000_000, Some(60_001_000), 0) == 1_000,
        spec_gap(60_000_000, Some(60_001_000), 1) == 80_000,
{
    vstd::arithmetic::power2::lemma2_to64();
}

/// Where the file goes after a jump that its process could not make.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WayBack {
    /// Nowhere: the process still is where it was, and goes on from there.
    GoesOn,
    /// To this moment, by another jump.
    To {
        /// The moment.
        at: u64,
    },
    /// The file plays no farther.
    Ends,
}

/// Decides what follows once the process said that it can't go to `refused`.
/// `placed` is whether its place was known before, which it isn't after a
/// question that was called off, and `last` the moment of the last thing it
/// gave. `asked` says that somebody wanted to go there, and that it isn't
/// itself a way back.
///
/// - VP-28: a jump that fails costs nothing: the file goes on from where it
///   was. Where the process doesn't know that any more, it is sent back to the
///   last moment it gave something from, then to the start, and only then is
///   the file given up.
/// - VP-14: no precondition, never panics.
pub fn way_back(placed: bool, refused: u64, asked: bool, last: u64) -> (r: WayBack)
    ensures
        r == WayBack::GoesOn <==> placed,
        !placed && asked && refused != last ==> r == (WayBack::To { at: last }),
        !placed && !(asked && refused != last) && refused != 0 ==> r == (WayBack::To { at: 0 }),
        // It ends: only the start itself has nothing after it, and a way back
        // to anywhere else is followed by the start.
        r == WayBack::Ends <==> !placed && refused == 0 && (!asked || last == 0),
        !asked && r is To ==> r == (WayBack::To { at: 0 }) && refused != 0,
{
    if placed {
        WayBack::GoesOn
    } else if asked && refused != last {
        WayBack::To { at: last }
    } else if refused != 0 {
        WayBack::To { at: 0 }
    } else {
        WayBack::Ends
    }
}

/// VP-25. Whether a file that runs goes on with what waits: the sound card has
/// something to play or may be silent, or, where no card leads, a picture
/// waits.
pub open spec fn spec_goes_on(w: Waiting) -> bool {
    if w.audio {
        w.sound > 0 || spec_goes_silent(w)
    } else {
        w.pictures > 0
    }
}

/// Decides whether the user is told that the file loads. `shown` says whether
/// something of this place is on screen.
///
/// - VP-25: only while the process is asked for more, and then exactly when the
///   file can't go on with what waits, or nothing of this place was seen yet of
///   a file with pictures.
/// - VP-14: no precondition, never panics.
pub fn is_short(waiting: &Waiting, shown: bool) -> (r: bool)
    ensures
        r <==> {
            &&& spec_asks(*waiting)
            &&& !spec_goes_on(*waiting) || waiting.video && !shown
        },
{
    let goes_on = if waiting.audio {
        waiting.sound > 0 || goes_silent(waiting)
    } else {
        waiting.pictures > 0
    };
    asks(waiting) && (!goes_on || waiting.video && !shown)
}

/// VP-25. When a file loads, in cases. Each has pictures and sound that is
/// heard, and is not over: it plays without a word where the sound waits though
/// the pictures have ended, where the sound has ended and as many pictures wait
/// as may, and from then on where one does; it loads where nothing waits.
pub proof fn lemma_vp25_loading_in_cases(w: Waiting)
    requires
        w.video && w.audio && !w.over,
    ensures
        w.pictures == 0 && w.sound > 0 ==> spec_goes_on(w),
        w.sound == 0 && w.picture_bytes == 134_217_728 ==> spec_goes_on(w),
        w.sound == 0 && w.pictures == 1_024 ==> spec_goes_on(w),
        w.sound == 0 && w.pictures == 3 && w.picture_bytes == 48 ==> (spec_goes_on(w)
            <==> w.silent),
        w.sound == 0 && w.pictures == 0 && w.picture_bytes == 0 ==> !spec_goes_on(w),
{
}

} // verus!
