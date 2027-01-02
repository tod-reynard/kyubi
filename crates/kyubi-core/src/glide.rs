// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How a scroll glides instead of jumping (D1040, D1041): what a notch of the
//! wheel adds to a glide, how much of it each frame scrolls, when it ends,
//! and how much of the way to a message is shown.
//!
//! Component 179 of [verification.md](../../../docs/verification.md),
//! properties GL-1 to GL-10. The clock is the caller's: every time is given.
//!
//! - [`turned`]: a turn of the wheel, or a jump, which starts a glide, is added
//!   to one, or passes as it is;
//! - [`step`]: what one frame scrolls;
//! - [`Glide::moving`]: whether another frame is needed;
//! - [`arrival`]: how much of the way to a message is shown.
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::lemma_div_is_ordered;
#[cfg(verus_only)]
use vstd::math::{abs, min};
use vstd::prelude::*;

verus! {

/// How long a glide takes, in microseconds, counted from the last turn that
/// was added to it.
pub const LASTS: u64 = 150_000;

/// How many units a line of the wheel has, or a pixel of a jump.
pub const UNIT: i64 = 1024;

/// A way to scroll, in units ([`UNIT`]), signed as the wheel gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Way {
    /// Sideways.
    pub across: i64,
    /// Up or down.
    pub down: i64,
}

/// A turn of the wheel, or a jump.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// When, in microseconds of the caller's clock.
    pub now: u64,
    /// What is under the pointer, as a number of the caller's.
    pub over: u64,
    /// How far.
    pub by: Way,
    /// `controls.mouse.smooth_scrolling`.
    pub asked: bool,
    /// Whether the system asks for less motion.
    pub less_motion: bool,
}

/// A list that goes to a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Jump {
    /// When, in microseconds of the caller's clock.
    pub now: u64,
    /// When a list went to a message before, if one did.
    pub last: Option<u64>,
    /// Where the list stood, in units.
    pub from: i64,
    /// Where it stands now.
    pub to: i64,
    /// How high its view is.
    pub view: i64,
    /// Whether the heights of all rows on the way are known, so that `from`
    /// and `to` are true.
    pub measured: bool,
    /// `controls.mouse.smooth_scrolling`.
    pub asked: bool,
    /// Whether the system asks for less motion.
    pub less_motion: bool,
}

/// A scroll under way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Glide {
    /// When the last turn was added.
    pub(crate) began: u64,
    /// What it scrolls.
    pub(crate) over: u64,
    /// What was left to scroll at that moment.
    pub(crate) whole: Way,
    /// What is left to scroll now.
    pub(crate) owed: Way,
}

/// What becomes of a turn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Turned {
    /// The glide from now on.
    pub glide: Glide,
    /// Whether the turn is to scroll at once, as it came. Otherwise it is in
    /// the glide.
    pub passes: bool,
}

/// What one frame does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stepped {
    /// The glide from now on.
    pub glide: Glide,
    /// What to scroll in this frame.
    pub way: Way,
}

/// No way at all.
pub open spec fn spec_none() -> Way {
    Way { across: 0, down: 0 }
}

/// The glide that scrolls nothing.
pub closed spec fn spec_still() -> Glide {
    Glide { began: 0, over: 0, whole: spec_none(), owed: spec_none() }
}

impl Glide {
    /// What is left to scroll.
    pub closed spec fn spec_owed(self) -> Way {
        self.owed
    }

    /// What was left when the last turn was added.
    pub closed spec fn spec_whole(self) -> Way {
        self.whole
    }

    /// When the last turn was added.
    pub closed spec fn spec_began(self) -> u64 {
        self.began
    }

    /// What it scrolls.
    pub closed spec fn spec_over(self) -> u64 {
        self.over
    }

    /// The glide that scrolls nothing: the first, and the one after a key or
    /// a mouse button ended it.
    pub fn still() -> (glide: Glide)
        ensures
            glide == spec_still(),
            glide.spec_owed() == spec_none(),
    {
        let none = Way { across: 0, down: 0 };
        Glide { began: 0, over: 0, whole: none, owed: none }
    }

    /// Whether there is anything left to scroll, so that another frame is
    /// needed.
    ///
    /// GL-5: a glide asks for no frame once it has ended. The function has no
    /// precondition and never panics.
    pub fn moving(&self) -> (moving: bool)
        ensures
            moving <==> self.spec_owed() != spec_none(),
    {
        self.owed.across != 0 || self.owed.down != 0
    }
}

/// GL-1. Whether a way is shorter than a line, or a pixel, both ways: a
/// device that sends such ways is smooth by itself.
pub open spec fn spec_short(by: Way) -> bool {
    abs(by.across as int) < UNIT && abs(by.down as int) < UNIT
}

/// The nearest `i64` to a sum.
pub open spec fn spec_held(sum: int) -> int {
    if sum > i64::MAX {
        i64::MAX as int
    } else if sum < i64::MIN {
        i64::MIN as int
    } else {
        sum
    }
}

/// GL-2. What is left to scroll one way when `by` is added to what is owed:
/// the two together, but `by` alone where it turns back.
pub open spec fn spec_joined(owed: int, by: int) -> int {
    if (owed > 0 && by < 0) || (owed < 0 && by > 0) {
        by
    } else {
        spec_held(owed + by)
    }
}

/// GL-1, GL-2, GL-9. What becomes of a turn.
pub closed spec fn spec_turn(glide: Glide, turn: Turn) -> Turned {
    let here = if glide.over == turn.over {
        glide
    } else {
        spec_still()
    };
    if !turn.asked || turn.less_motion {
        Turned { glide: spec_still(), passes: true }
    } else if turn.by == spec_none() || (here.owed == spec_none() && spec_short(turn.by)) {
        Turned { glide: here, passes: true }
    } else {
        let whole = Way {
            across: spec_joined(here.owed.across as int, turn.by.across as int) as i64,
            down: spec_joined(here.owed.down as int, turn.by.down as int) as i64,
        };
        Turned {
            glide: Glide { began: turn.now, over: turn.over, whole, owed: whole },
            passes: false,
        }
    }
}

/// GL-6. How much of a way of `whole` units is left `since` microseconds
/// after its start: the speed falls evenly, so the rest is the square of the
/// share of the time that is left.
pub open spec fn spec_rest(whole: nat, since: nat) -> nat {
    if since >= LASTS {
        0
    } else {
        ((whole * ((LASTS - since) * (LASTS - since))) / (LASTS * LASTS)) as nat
    }
}

/// GL-4, GL-6. What is owed one way at `since`, never more than was owed and
/// never the other way.
pub open spec fn spec_left(whole: int, owed: int, since: nat) -> int {
    let rest = min(spec_rest(abs(whole), since) as int, abs(owed) as int);
    if owed < 0 {
        -rest
    } else {
        rest
    }
}

/// How long after `began` it is, 0 for a clock that went back.
pub open spec fn spec_since(began: u64, now: u64) -> nat {
    if now > began {
        (now - began) as nat
    } else {
        0
    }
}

/// GL-3 to GL-6, GL-9. What one frame does.
pub closed spec fn spec_step(glide: Glide, now: u64, over: u64) -> Stepped {
    if glide.over != over {
        Stepped { glide: spec_still(), way: spec_none() }
    } else {
        let since = spec_since(glide.began, now);
        let across = spec_left(glide.whole.across as int, glide.owed.across as int, since);
        let down = spec_left(glide.whole.down as int, glide.owed.down as int, since);
        Stepped {
            glide: Glide { owed: Way { across: across as i64, down: down as i64 }, ..glide },
            way: Way {
                across: (glide.owed.across - across) as i64,
                down: (glide.owed.down - down) as i64,
            },
        }
    }
}

/// GL-3. The glide after frames at `times`, over what it scrolls.
pub closed spec fn spec_run(glide: Glide, times: Seq<u64>) -> Glide
    decreases times.len(),
{
    if times.len() == 0 {
        glide
    } else {
        spec_step(spec_run(glide, times.drop_last()), times.last(), glide.over).glide
    }
}

/// GL-3. What those frames scrolled up or down together.
pub closed spec fn spec_run_down(glide: Glide, times: Seq<u64>) -> int
    decreases times.len(),
{
    if times.len() == 0 {
        0
    } else {
        spec_run_down(glide, times.drop_last()) + spec_step(
            spec_run(glide, times.drop_last()),
            times.last(),
            glide.over,
        ).way.down
    }
}

/// GL-3. What those frames scrolled sideways together.
pub closed spec fn spec_run_across(glide: Glide, times: Seq<u64>) -> int
    decreases times.len(),
{
    if times.len() == 0 {
        0
    } else {
        spec_run_across(glide, times.drop_last()) + spec_step(
            spec_run(glide, times.drop_last()),
            times.last(),
            glide.over,
        ).way.across
    }
}

/// GL-10. Whether a jump may be shown at all.
pub open spec fn spec_shows(jump: Jump) -> bool {
    jump.asked && !jump.less_motion && jump.measured && (jump.last is None || spec_since(
        jump.last->Some_0,
        jump.now,
    ) >= LASTS)
}

/// GL-7. How much of the way from `from` to `to` is shown in a view of
/// `view` units: the last screenful at most.
pub open spec fn spec_arrival(from: int, to: int, view: int) -> int {
    if view <= 0 {
        0
    } else if to - from > view {
        view
    } else if to - from < -view {
        -view
    } else {
        to - from
    }
}

/// The nearest `i64` to a sum.
#[expect(clippy::cast_possible_truncation, reason = "the sum is within an i64 where it is cast")]
fn held(sum: i128) -> (held: i64)
    ensures
        held == spec_held(sum as int),
{
    if sum > i128::from(i64::MAX) {
        i64::MAX
    } else if sum < i128::from(i64::MIN) {
        i64::MIN
    } else {
        sum as i64
    }
}

/// Whether a way is shorter than a line, or a pixel, in one direction.
fn short(by: i64) -> (short: bool)
    ensures
        short <==> abs(by as int) < UNIT,
{
    -UNIT < by && by < UNIT
}

/// What is left to scroll one way when `by` is added to `owed` (GL-2).
fn joined(owed: i64, by: i64) -> (joined: i64)
    ensures
        joined == spec_joined(owed as int, by as int),
{
    if (owed > 0 && by < 0) || (owed < 0 && by > 0) {
        by
    } else {
        held(i128::from(owed) + i128::from(by))
    }
}

/// What is owed one way `since` microseconds after the start (GL-4, GL-6).
fn left(whole: i64, owed: i64, since: u64) -> (left: i64)
    ensures
        left == spec_left(whole as int, owed as int, since as nat),
{
    if since >= LASTS {
        return 0;
    }
    let time = i128::from(LASTS - since);
    let lasts = i128::from(LASTS);
    let way = if whole < 0 {
        -i128::from(whole)
    } else {
        i128::from(whole)
    };
    proof {
        assert(0 <= time * time <= lasts * lasts) by (nonlinear_arith)
            requires
                0 <= time <= lasts,
        ;
        assert(0 <= way * (time * time) <= 0x8000_0000_0000_0000 * 22_500_000_000)
            by (nonlinear_arith)
            requires
                0 <= way <= 0x8000_0000_0000_0000,
                0 <= time * time <= 22_500_000_000,
        ;
    }
    let rest = way * (time * time) / (lasts * lasts);
    if owed < 0 {
        held(
            if -rest < i128::from(owed) {
                i128::from(owed)
            } else {
                -rest
            },
        )
    } else {
        held(
            if rest > i128::from(owed) {
                i128::from(owed)
            } else {
                rest
            },
        )
    }
}

/// Decides what becomes of a turn of the wheel, or of a jump, while `glide`
/// is under way.
///
/// GL-1: it passes as it came where gliding is off or the system asks for
/// less motion, which also ends a glide; where it goes nowhere; and where it
/// is shorter than a line and nothing glides here, since a device with such
/// turns is smooth already.
///
/// GL-2: any other is added to what is left, and turning back drops what is
/// left, so that the wheel is answered at once. The time starts anew.
///
/// GL-9: what is left over something else is dropped. The function has no
/// precondition and never panics.
pub fn turned(glide: Glide, turn: Turn) -> (answer: Turned)
    ensures
        answer == spec_turn(glide, turn),
        // GL-1. When it passes, and when a glide goes on without it.
        !turn.asked || turn.less_motion ==> answer.passes && answer.glide.spec_owed()
            == spec_none(),
        turn.asked && !turn.less_motion ==> (answer.passes <==> turn.by == spec_none() || (
        spec_short(turn.by) && (glide.spec_owed() == spec_none() || glide.spec_over()
            != turn.over))),
        answer.passes && turn.asked && !turn.less_motion && glide.spec_over() == turn.over
            ==> answer.glide == glide,
        // GL-2. What is in the glide otherwise.
        !answer.passes ==> answer.glide.spec_began() == turn.now && answer.glide.spec_over()
            == turn.over && answer.glide.spec_whole() == answer.glide.spec_owed(),
        !answer.passes && glide.spec_over() == turn.over ==> answer.glide.spec_owed().down
            == spec_joined(glide.spec_owed().down as int, turn.by.down as int)
            && answer.glide.spec_owed().across == spec_joined(
            glide.spec_owed().across as int,
            turn.by.across as int,
        ),
        // GL-9. Nothing of a glide over something else is left.
        !answer.passes && glide.spec_over() != turn.over ==> answer.glide.spec_owed() == turn.by,
        answer.passes && glide.spec_over() != turn.over ==> answer.glide.spec_owed() == spec_none(),
{
    if !turn.asked || turn.less_motion {
        return Turned { glide: Glide::still(), passes: true };
    }
    let here = if glide.over == turn.over {
        glide
    } else {
        Glide::still()
    };
    let nowhere = turn.by.across == 0 && turn.by.down == 0;
    if nowhere || (!here.moving() && short(turn.by.across) && short(turn.by.down)) {
        return Turned { glide: here, passes: true };
    }
    let whole = Way {
        across: joined(here.owed.across, turn.by.across),
        down: joined(here.owed.down, turn.by.down),
    };
    Turned { glide: Glide { began: turn.now, over: turn.over, whole, owed: whole }, passes: false }
}

/// Decides what a frame at `now` scrolls, with the pointer over `over`.
///
/// GL-3: what it scrolls and what is left are together what was left before.
/// GL-4: it never scrolls back nor past the end. GL-5: once [`LASTS`] is
/// over, nothing is left. GL-6: how much is left follows from the time
/// alone, not from the frames there were. GL-9: with the pointer over
/// something else the glide ends and scrolls nothing. The function has no
/// precondition and never panics.
pub fn step(glide: Glide, now: u64, over: u64) -> (answer: Stepped)
    ensures
        answer == spec_step(glide, now, over),
        // GL-3.
        glide.spec_over() == over ==> answer.way.down + answer.glide.spec_owed().down
            == glide.spec_owed().down && answer.way.across + answer.glide.spec_owed().across
            == glide.spec_owed().across,
        // GL-4.
        glide.spec_owed().down >= 0 ==> 0 <= answer.way.down <= glide.spec_owed().down,
        glide.spec_owed().down <= 0 ==> glide.spec_owed().down <= answer.way.down <= 0,
        glide.spec_owed().across >= 0 ==> 0 <= answer.way.across <= glide.spec_owed().across,
        glide.spec_owed().across <= 0 ==> glide.spec_owed().across <= answer.way.across <= 0,
        // GL-5.
        now >= glide.spec_began() + LASTS ==> answer.glide.spec_owed() == spec_none(),
        // GL-9.
        glide.spec_over() != over ==> answer.way == spec_none() && answer.glide.spec_owed()
            == spec_none(),
        // What a glide is of does not change under way.
        glide.spec_over() == over ==> answer.glide.spec_over() == over && answer.glide.spec_began()
            == glide.spec_began() && answer.glide.spec_whole() == glide.spec_whole(),
{
    if glide.over != over {
        return Stepped { glide: Glide::still(), way: Way { across: 0, down: 0 } };
    }
    let since = now.saturating_sub(glide.began);
    let across = left(glide.whole.across, glide.owed.across, since);
    let down = left(glide.whole.down, glide.owed.down, since);
    Stepped {
        glide: Glide { owed: Way { across, down }, ..glide },
        way: Way { across: glide.owed.across - across, down: glide.owed.down - down },
    }
}

/// Decides how much of the way is shown when a list goes to a message: the
/// caller puts the list that far before `to` and lets it glide the rest. 0
/// is a list that is there at once.
///
/// GL-7: all of the way where it is at most a screenful, and otherwise the
/// last screenful, from the side it comes from. GL-10: nothing where gliding
/// is off, the system asks for less motion, a height on the way is not
/// known, or a list went somewhere less than [`LASTS`] ago, as when a key
/// repeats. The function has no precondition and never panics.
pub fn arrival(jump: Jump) -> (shown: i64)
    ensures
        spec_shows(jump) ==> shown == spec_arrival(
            jump.from as int,
            jump.to as int,
            jump.view as int,
        ),
        // GL-10.
        !jump.asked || jump.less_motion || !jump.measured ==> shown == 0,
        jump.last is Some && jump.now < jump.last->Some_0 + LASTS ==> shown == 0,
        // GL-7. Never more than a screenful or than there is, and never from
        // the wrong side.
        jump.view > 0 ==> -jump.view <= shown <= jump.view,
        jump.view <= 0 ==> shown == 0,
        jump.from <= jump.to ==> 0 <= shown <= jump.to - jump.from,
        jump.from >= jump.to ==> jump.to - jump.from <= shown <= 0,
        // GL-7. All of it where it fits, and something where it does not.
        spec_shows(jump) && jump.view > 0 && -jump.view <= jump.to - jump.from <= jump.view
            ==> jump.from + shown == jump.to,
        spec_shows(jump) && jump.view > 0 && jump.from != jump.to ==> shown != 0,
{
    let again = match jump.last {
        Some(last) => jump.now.saturating_sub(last) < LASTS,
        None => false,
    };
    if !jump.asked || jump.less_motion || !jump.measured || again || jump.view <= 0 {
        return 0;
    }
    let way = i128::from(jump.to) - i128::from(jump.from);
    if way > i128::from(jump.view) {
        jump.view
    } else if way < -i128::from(jump.view) {
        -jump.view
    } else {
        held(way)
    }
}

/// The longer it is, the less is left.
proof fn lemma_rest_falls(whole: nat, first: nat, then: nat)
    requires
        first <= then,
    ensures
        spec_rest(whole, then) <= spec_rest(whole, first),
{
    if then < LASTS {
        let long = (LASTS - first) * (LASTS - first);
        let short = (LASTS - then) * (LASTS - then);
        assert(whole * short <= whole * long) by (nonlinear_arith)
            requires
                0 <= whole,
                short == (LASTS - then) * (LASTS - then),
                long == (LASTS - first) * (LASTS - first),
                0 < LASTS - then <= LASTS - first,
        ;
        lemma_div_is_ordered(whole * short, whole * long, LASTS * LASTS);
    }
}

/// Frames change neither what a glide scrolls nor when it began.
proof fn lemma_run_keeps(glide: Glide, times: Seq<u64>)
    ensures
        spec_run(glide, times).over == glide.over,
        spec_run(glide, times).began == glide.began,
    decreases times.len(),
{
    if times.len() > 0 {
        lemma_run_keeps(glide, times.drop_last());
    }
}

/// GL-3, GL-5. However many frames there are and whenever they come, what
/// they scroll and what is left are together what was owed; and after one
/// frame at the end of the time, all of it was scrolled and no more.
pub proof fn lemma_gl3_nothing_is_lost(glide: Glide, times: Seq<u64>)
    ensures
        spec_run_down(glide, times) + spec_run(glide, times).spec_owed().down
            == glide.spec_owed().down,
        spec_run_across(glide, times) + spec_run(glide, times).spec_owed().across
            == glide.spec_owed().across,
        times.len() > 0 && times.last() >= glide.spec_began() + LASTS ==> spec_run_down(
            glide,
            times,
        ) == glide.spec_owed().down && spec_run_across(glide, times) == glide.spec_owed().across,
    decreases times.len(),
{
    if times.len() > 0 {
        lemma_gl3_nothing_is_lost(glide, times.drop_last());
        lemma_run_keeps(glide, times.drop_last());
    }
}

/// GL-6. A frame in between changes nothing about where the glide is at the
/// next one, so it looks the same at any frame rate.
pub proof fn lemma_gl6_frames_do_not_matter(glide: Glide, first: u64, then: u64, over: u64)
    requires
        first <= then,
    ensures
        spec_step(spec_step(glide, first, over).glide, then, over).glide == spec_step(
            glide,
            then,
            over,
        ).glide,
{
    let since = spec_since(glide.began, first);
    let later = spec_since(glide.began, then);
    lemma_rest_falls(abs(glide.whole.across as int), since, later);
    lemma_rest_falls(abs(glide.whole.down as int), since, later);
}

/// A way of `down` units up or down.
pub open spec fn spec_down(down: int) -> Way {
    Way { across: 0, down: down as i64 }
}

/// A turn up or down by `down` units over place 7, for the lemmas in values.
pub open spec fn spec_example(down: int, now: u64) -> Turn {
    Turn { now, over: 7, by: spec_down(down), asked: true, less_motion: false }
}

/// GL-1, GL-2 in values: three lines down (the wheel gives down as less than
/// 0) glide, half a line passes, half a line during a glide is added, and one
/// line up during it leaves one line up.
pub proof fn lemma_gl2_turns_in_values()
    ensures
        ({
            let first = spec_turn(spec_still(), spec_example(-3072, 1_000_000));
            let more = spec_turn(first.glide, spec_example(-3072, 1_000_000));
            let small = spec_turn(first.glide, spec_example(-512, 1_020_000));
            let back = spec_turn(first.glide, spec_example(1024, 1_020_000));
            &&& !first.passes && first.glide.spec_owed() == spec_down(-3072)
            &&& !more.passes && more.glide.spec_owed() == spec_down(-6144)
            &&& !small.passes && small.glide.spec_owed() == spec_down(-3584)
            &&& small.glide.spec_began() == 1_020_000
            &&& !back.passes && back.glide.spec_owed() == spec_down(1024)
            &&& spec_turn(spec_still(), spec_example(-512, 1_000_000)).passes
            &&& spec_turn(
                first.glide,
                Turn { less_motion: true, ..spec_example(-3072, 1_020_000) },
            ).passes
            &&& spec_turn(first.glide, Turn { over: 8, ..spec_example(-512, 1_020_000) }).passes
        }),
{
}

/// GL-4 to GL-6 in values: of three lines, 2,304 of 3,072 units are scrolled
/// at half of the time, a fifth of the time has scrolled more than a third
/// of the way, and all of it is scrolled at the end.
pub proof fn lemma_gl6_steps_in_values()
    ensures
        ({
            let whole = spec_down(-3072);
            let glide = spec_turn(spec_still(), spec_example(-3072, 1_000_000)).glide;
            &&& spec_step(glide, 1_000_000, 7).way == spec_none()
            &&& spec_step(glide, 999_999, 7).way == spec_none()
            &&& spec_step(glide, 1_030_000, 7).way == spec_down(-1106)
            &&& spec_step(glide, 1_075_000, 7).way == spec_down(-2304)
            &&& spec_step(glide, 1_150_000, 7).way == whole
            &&& spec_step(glide, 1_150_000, 7).glide.spec_owed() == spec_none()
            &&& spec_step(glide, u64::MAX, 7).way == whole
            &&& spec_step(glide, 1_030_000, 8).way == spec_none()
            &&& spec_step(glide, 1_030_000, 8).glide.spec_owed() == spec_none()
        }),
{
    assert(spec_rest(0, 0) == 0 && spec_rest(0, 30_000) == 0 && spec_rest(0, 75_000) == 0)
        by (compute);
}

/// GL-7 in values: in a view of 600 pixels, 200 pixels are shown whole, both
/// ways, and of 5,000 the last 600.
pub proof fn lemma_gl7_arrivals_in_values()
    ensures
        spec_arrival(1_024_000, 1_228_800, 614_400) == 204_800,
        spec_arrival(1_228_800, 1_024_000, 614_400) == -204_800,
        spec_arrival(0, 5_120_000, 614_400) == 614_400,
        spec_arrival(5_120_000, 0, 614_400) == -614_400,
        spec_arrival(5, 5, 614_400) == 0,
        spec_arrival(0, 5000, 0) == 0,
{
}

} // verus!
