// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Talking to the process that plays a received video or sound: what it may be
//! asked, which of its answers are believed, and which bytes of the file it
//! gets.
//!
//! Component 168 of [verification.md](../../../docs/verification.md), "The
//! playing process", properties VP-1 to VP-9, for D841 and D851 of
//! [architecture.md](../../../docs/architecture.md#decision-records). The
//! process is confined as the decoding process is
//! ([`decoding`](crate::decoding)), and hostile once it has seen a byte of the
//! file. Unlike that one it lives as long as its file plays, and it asks for
//! the bytes it wants. The shell holds the process, its pipes and what of the
//! file has arrived, and asks:
//!
//! - [`Playing::new`] with the [`DecodePermit`] that
//!   [`started`](crate::decoding::started) gave for the process.
//! - [`Playing::ask`] before each question, for a picture with
//!   sides from [`side_to_ask`]. `false` means that it isn't sent.
//! - [`Playing::heard`] with the fixed part of each answer, before anything
//!   that follows it is read or room is made for it. [`Step::Wrong`] ends the
//!   process.
//! - [`share`] for the bytes that [`Step::Give`] lets it have, and
//!   [`Playing::given`] once it was told of them.
//! - [`Playing::interrupt`] in place of that when those bytes are not there and
//!   nobody wants to wait for them any more.
//! - [`Playing::gone`] when it ended or broke off, and
//!   [`Playing::is_over`] after an answer. A process whose talk is over is
//!   ended.
//! - [`Patience`] for when a process that doesn't answer is ended.
//!
//! What becomes of a file that is still being fetched is in [`arriving`], and
//! the time of a file that plays in [`clock`]. Which files are offered to play
//! is in [`claim`], and where a video and its bar are drawn in [`view`].
#![expect(
    clippy::manual_clamp,
    clippy::manual_map,
    clippy::manual_range_contains,
    reason = "Verus has no specification of `clamp`, `contains` for a range, or a closure's result \
              without one written out"
)]
pub mod arriving;
pub mod claim;
pub mod clock;
pub mod fetching;
pub mod view;

use vstd::prelude::*;

use crate::decoding::DecodePermit;
#[cfg(verus_only)]
use crate::decoding::PROTOCOL;

verus! {

/// VP-2. The smallest side a picture may be asked for with. The player makes
/// none for a narrower room.
pub const LEAST_SIDE: u32 = 2;

/// VP-2. The largest side a picture may be asked for with.
pub const MOST_SIDE: u32 = 8_192;

/// VP-5. The most moments of sound in one answer: ten seconds at 48000 a
/// second.
pub const MOST_SOUND_FRAMES: u32 = 480_000;

/// VP-6. The most bytes of the file that are given at once: 1 MiB.
pub const MOST_SHARE: u32 = 1_048_576;

/// VP-9. How long a process may work on one answer, without the time it waits
/// for bytes: ten seconds. The next picture after a jump can take a while, as
/// all from the last whole one are decoded.
pub const MOST_WORK_MS: u64 = 10_000;

/// What a process is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// To open its file.
    Open,
    /// The next picture, no larger than this, or the next sound.
    Next {
        /// Pixels in a row, at most.
        width: u32,
        /// Rows, at most.
        height: u32,
    },
    /// To go on from another moment.
    Seek,
}

/// VP-2. A side to ask with for a room of `side` pixels.
pub closed spec fn spec_side(side: u32) -> u32 {
    if side < LEAST_SIDE {
        LEAST_SIDE
    } else if side > MOST_SIDE {
        MOST_SIDE
    } else {
        side
    }
}

/// The side to ask for a picture with, for a room of `side` pixels.
///
/// - VP-2: a side under 2 or over 8192 is asked for as the nearest one that may
///   be, so that a tiny or a huge panel stops no video.
/// - VP-8: no precondition, never panics.
#[must_use]
pub fn side_to_ask(side: u32) -> (r: u32)
    ensures
        r == spec_side(side),
        // VP-2. In literal terms.
        2 <= r <= 8_192,
        2 <= side <= 8_192 ==> r == side,
        side < 2 ==> r == 2,
        side > 8_192 ==> r == 8_192,
{
    if side < LEAST_SIDE {
        LEAST_SIDE
    } else if side > MOST_SIDE {
        MOST_SIDE
    } else {
        side
    }
}

/// The fixed part of what a process sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// It needs bytes of the file, no more than so many.
    Need {
        /// How many it has room for.
        len: u32,
    },
    /// The file is open.
    Opened,
    /// The file can't be played, or not from there.
    Refused,
    /// A picture of this size.
    Picture {
        /// Pixels in a row.
        width: u32,
        /// Rows.
        height: u32,
    },
    /// Sound of so many moments.
    Sound {
        /// Each has a left and a right sample.
        frames: u32,
    },
    /// The file has no more.
    End,
    /// It goes on from where it was sent.
    There,
    /// It gave up what it was asked for, as it was told to.
    Interrupted,
}

/// What the shell does with what a process sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Give it bytes of the file, at most so many, or say that there are none.
    /// The question is still open.
    Give {
        /// Never more than [`MOST_SHARE`], and never none.
        most: u32,
    },
    /// The question is answered. So many bytes follow, which are read.
    Done {
        /// The bytes of a picture or a sound, or none.
        follows: u64,
    },
    /// The process is ended, and nothing more is read of it.
    Wrong,
}

/// What a question that is open waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// For the process, which works.
    Its,
    /// For kyubi, which was asked for bytes.
    Ours,
    /// For the process to say that it stopped, as it was told to.
    CalledOff,
}

/// Where the talk with a process is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// It was asked nothing yet.
    New,
    /// It was asked, and has not answered.
    Waiting {
        /// What for.
        asked: Asked,
        /// Whether its place in the file was known when it was asked.
        placed: bool,
        /// Who has to say something.
        turn: Turn,
    },
    /// Its file is open, and it answered the last question.
    Ready {
        /// Whether its place in the file is known. It isn't after a question
        /// that was called off, until it goes somewhere.
        placed: bool,
    },
    /// It is asked nothing more.
    Over,
}

/// VP-2, VP-7. Whether a question may be asked at a phase: first to open the
/// file, once, and after that one question at a time. The next picture is asked
/// for with a size, and only where it is known what is next.
pub closed spec fn spec_may_ask(phase: Phase, asked: Asked) -> bool {
    match asked {
        Asked::Open => phase == Phase::New,
        Asked::Next { width, height } => {
            &&& phase == (Phase::Ready { placed: true })
            &&& LEAST_SIDE <= width <= MOST_SIDE
            &&& LEAST_SIDE <= height <= MOST_SIDE
        },
        Asked::Seek => phase is Ready,
    }
}

/// VP-2. The phase once a question was asked.
pub closed spec fn spec_asked(phase: Phase, asked: Asked) -> Phase {
    Phase::Waiting { asked, placed: phase == (Phase::Ready { placed: true }), turn: Turn::Its }
}

/// VP-3, VP-4, VP-5. What follows from what the process says to a question that
/// is open.
pub closed spec fn spec_answered(asked: Asked, turn: Turn, heard: Heard) -> Step {
    match (turn, asked, heard) {
        // It asked for bytes, and says something else before it has them.
        (Turn::Ours, _, _) => Step::Wrong,
        (Turn::CalledOff, _, Heard::Interrupted) => Step::Done { follows: 0 },
        (Turn::CalledOff, _, _) => Step::Wrong,
        (Turn::Its, _, Heard::Need { len }) => if len == 0 {
            Step::Wrong
        } else if len <= MOST_SHARE {
            Step::Give { most: len }
        } else {
            Step::Give { most: MOST_SHARE }
        },
        (Turn::Its, Asked::Open, Heard::Opened) => Step::Done { follows: 0 },
        (Turn::Its, Asked::Seek, Heard::There) => Step::Done { follows: 0 },
        (Turn::Its, _, Heard::Refused) => Step::Done { follows: 0 },
        (Turn::Its, Asked::Next { .. }, Heard::End) => Step::Done { follows: 0 },
        (Turn::Its, Asked::Next { width: w, height: h }, Heard::Picture { width, height }) => if 1
            <= width <= w && 1 <= height <= h {
            Step::Done { follows: (4 * width * height) as u64 }
        } else {
            Step::Wrong
        },
        (Turn::Its, Asked::Next { .. }, Heard::Sound { frames }) => if 1 <= frames
            <= MOST_SOUND_FRAMES {
            Step::Done { follows: (8 * frames) as u64 }
        } else {
            Step::Wrong
        },
        _ => Step::Wrong,
    }
}

/// VP-3, VP-7. The phase after what the process says to a question that is open.
pub closed spec fn spec_after(asked: Asked, placed: bool, turn: Turn, heard: Heard) -> Phase {
    match spec_answered(asked, turn, heard) {
        Step::Give { .. } => Phase::Waiting { asked, placed, turn: Turn::Ours },
        Step::Wrong => Phase::Over,
        Step::Done { .. } => match (heard, asked) {
            (Heard::Interrupted, _) => Phase::Ready { placed: false },
            // One that can't go to a moment is where it was.
            (Heard::Refused, Asked::Seek) => Phase::Ready { placed },
            // A file that can't be opened, or not be read on, is done with.
            (Heard::Refused, _) => Phase::Over,
            _ => Phase::Ready { placed: true },
        },
    }
}

/// VP-2, VP-3. The phase after a run of messages, each a question that kyubi
/// wanted to ask, a word of the process, bytes, or a word that nobody waits.
pub closed spec fn spec_run(messages: Seq<Message>) -> Phase
    decreases messages.len(),
{
    if messages.len() == 0 {
        Phase::New
    } else {
        spec_next(spec_run(messages.drop_last()), messages.last())
    }
}

/// One step of [`spec_run`].
pub closed spec fn spec_next(phase: Phase, message: Message) -> Phase {
    match (message, phase) {
        (Message::Ask(asked), _) => if spec_may_ask(phase, asked) {
            spec_asked(phase, asked)
        } else {
            phase
        },
        (Message::Hear(heard), Phase::Waiting { asked, placed, turn }) => spec_after(
            asked,
            placed,
            turn,
            heard,
        ),
        (Message::Hear(_), _) => Phase::Over,
        (Message::Given, Phase::Waiting { asked, placed, turn: Turn::Ours }) => Phase::Waiting {
            asked,
            placed,
            turn: Turn::Its,
        },
        (Message::Given, _) => phase,
        (Message::Interrupt, Phase::Waiting { asked, placed, turn: Turn::Ours }) => if asked
            == Asked::Open {
            phase
        } else {
            Phase::Waiting { asked, placed, turn: Turn::CalledOff }
        },
        (Message::Interrupt, _) => phase,
        (Message::Gone, _) => Phase::Over,
    }
}

/// What can happen in a talk, for [`spec_run`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Kyubi wants to ask this.
    Ask(Asked),
    /// The process sent this.
    Hear(Heard),
    /// Kyubi wants to say which bytes there are.
    Given,
    /// Kyubi wants to say that nobody waits.
    Interrupt,
    /// The process is gone.
    Gone,
}

/// VP-2, VP-3. What is over stays over, whatever is asked, sent or called off.
pub proof fn lemma_vp3_over_is_over(before: Seq<Message>, after: Seq<Message>)
    requires
        spec_run(before) == Phase::Over,
    ensures
        spec_run(before + after) == Phase::Over,
    decreases after.len(),
{
    if after.len() == 0 {
        assert(before + after =~= before);
    } else {
        lemma_vp3_over_is_over(before, after.drop_last());
        assert((before + after).drop_last() =~= before + after.drop_last());
        assert((before + after).last() == after.last());
    }
}

/// VP-2, VP-3. A file that played was opened: the talk gets to no other
/// question before the process said that the file is open.
pub proof fn lemma_vp2_opened_before_it_plays(messages: Seq<Message>)
    requires
        match spec_run(messages) {
            Phase::Ready { .. } => true,
            Phase::Waiting { asked, .. } => asked != Asked::Open,
            _ => false,
        },
    ensures
        exists|i: int| 0 <= i < messages.len() && messages[i] == Message::Hear(Heard::Opened),
    decreases messages.len(),
{
    if messages.len() > 0 {
        let before = messages.drop_last();
        match spec_run(before) {
            Phase::New => {},
            Phase::Waiting { asked: Asked::Open, .. } => {
                lemma_vp7_opening_is_not_called_off(before);
                assert(messages[messages.len() - 1] == Message::Hear(Heard::Opened));
            },
            Phase::Over => {},
            _ => {
                lemma_vp2_opened_before_it_plays(before);
                let i = choose|i: int|
                    0 <= i < before.len() && before[i] == Message::Hear(Heard::Opened);
                assert(messages[i] == Message::Hear(Heard::Opened));
            },
        }
    }
}

/// VP-7. The opening of a file is never called off, and the next picture is
/// open as a question only where it is known what is next.
pub proof fn lemma_vp7_opening_is_not_called_off(messages: Seq<Message>)
    ensures
        spec_run(messages) matches Phase::Waiting { asked, placed, turn } ==> {
            &&& asked == Asked::Open ==> turn != Turn::CalledOff
            &&& asked is Next ==> placed
        },
    decreases messages.len(),
{
    if messages.len() > 0 {
        lemma_vp7_opening_is_not_called_off(messages.drop_last());
    }
}

/// VP-7. What can be called off is a question for which the process waits for
/// bytes, and after that no picture is asked for before a jump.
pub proof fn lemma_vp7_after_a_call_off_it_jumps(messages: Seq<Message>, width: u32, height: u32)
    requires
        spec_run(messages) is Ready,
        messages.len() > 0,
        messages.last() == Message::Hear(Heard::Interrupted),
    ensures
        !spec_may_ask(spec_run(messages), Asked::Next { width, height }),
        spec_may_ask(spec_run(messages), Asked::Seek),
{
}

/// VP-2. Questions in values: what may be asked at which phase.
pub proof fn lemma_vp2_questions_in_values()
    ensures
        ({
            let ready = Phase::Ready { placed: true };
            let astray = Phase::Ready { placed: false };
            let waiting = Phase::Waiting { asked: Asked::Seek, placed: true, turn: Turn::Its };
            &&& spec_may_ask(Phase::New, Asked::Open)
            &&& !spec_may_ask(Phase::New, Asked::Seek)
            &&& !spec_may_ask(Phase::New, Asked::Next { width: 640, height: 360 })
            &&& !spec_may_ask(ready, Asked::Open)
            &&& spec_may_ask(ready, Asked::Seek)
            &&& spec_may_ask(ready, Asked::Next { width: 2, height: 2 })
            &&& spec_may_ask(ready, Asked::Next { width: 8_192, height: 8_192 })
            &&& !spec_may_ask(ready, Asked::Next { width: 8_193, height: 2 })
            &&& !spec_may_ask(ready, Asked::Next { width: 2, height: 8_193 })
            &&& !spec_may_ask(ready, Asked::Next { width: 1, height: 360 })
            &&& !spec_may_ask(ready, Asked::Next { width: 640, height: 0 })
            &&& !spec_may_ask(astray, Asked::Next { width: 640, height: 360 })
            &&& !spec_may_ask(astray, Asked::Open)
            &&& spec_may_ask(astray, Asked::Seek)
            &&& !spec_may_ask(waiting, Asked::Seek)
            &&& !spec_may_ask(waiting, Asked::Next { width: 640, height: 360 })
            &&& !spec_may_ask(Phase::Over, Asked::Open)
            &&& !spec_may_ask(Phase::Over, Asked::Seek)
        }),
{
}

/// VP-3 to VP-7. Answers in values, to a question for a picture of at most 640
/// by 360 pixels.
pub proof fn lemma_pl_answers_in_values()
    ensures
        ({
            let asked = Asked::Next { width: 640, height: 360 };
            let answered = |heard: Heard| spec_answered(asked, Turn::Its, heard);
            &&& answered(Heard::Picture { width: 640, height: 360 }) == (Step::Done {
                follows: 921_600,
            })
            &&& answered(Heard::Picture { width: 1, height: 1 }) == (Step::Done { follows: 4 })
            &&& answered(Heard::Picture { width: 641, height: 1 }) == Step::Wrong
            &&& answered(Heard::Picture { width: 360, height: 640 }) == Step::Wrong
            &&& answered(Heard::Picture { width: 0, height: 0 }) == Step::Wrong
            &&& answered(Heard::Sound { frames: 1_024 }) == (Step::Done { follows: 8_192 })
            &&& answered(Heard::Sound { frames: 480_001 }) == Step::Wrong
            &&& answered(Heard::Sound { frames: 0 }) == Step::Wrong
            &&& answered(Heard::End) == (Step::Done { follows: 0 })
            &&& answered(Heard::Opened) == Step::Wrong
            &&& answered(Heard::There) == Step::Wrong
            &&& answered(Heard::Interrupted) == Step::Wrong
            &&& answered(Heard::Need { len: 65_536 }) == (Step::Give { most: 65_536 })
            &&& answered(Heard::Need { len: 5_000_000 }) == (Step::Give { most: 1_048_576 })
            &&& answered(Heard::Need { len: 0 }) == Step::Wrong
            &&& spec_answered(asked, Turn::Ours, Heard::End) == Step::Wrong
            &&& spec_answered(asked, Turn::CalledOff, Heard::Interrupted) == (Step::Done {
                follows: 0,
            })
            &&& spec_answered(asked, Turn::CalledOff, Heard::Need { len: 1 }) == Step::Wrong
            &&& spec_answered(asked, Turn::CalledOff, Heard::End) == Step::Wrong
        }),
{
}

/// VP-3, VP-7. Whole talks in values.
pub proof fn lemma_vp3_talks_in_values()
    ensures
        ({
            let next = Message::Ask(Asked::Next { width: 640, height: 360 });
            let need = Message::Hear(Heard::Need { len: 16 });
            let opened = seq![Message::Ask(Asked::Open), Message::Hear(Heard::Opened)];
            let refused = Message::Hear(Heard::Refused);
            let seek = Message::Ask(Asked::Seek);
            let called_off = opened.push(next).push(need).push(Message::Interrupt).push(
                Message::Hear(Heard::Interrupted),
            );
            &&& spec_run(opened) == (Phase::Ready { placed: true })
            &&& spec_run(seq![Message::Ask(Asked::Open), refused]) == Phase::Over
            &&& spec_run(opened.push(next).push(refused)) == Phase::Over
            &&& spec_run(opened.push(seek).push(refused)) == (Phase::Ready { placed: true })
            &&& spec_run(called_off) == (Phase::Ready { placed: false })
            &&& spec_run(called_off.push(seek).push(refused)) == (Phase::Ready { placed: false })
            &&& spec_run(called_off.push(seek).push(Message::Hear(Heard::There))) == (Phase::Ready {
                placed: true,
            })
        }),
{
    reveal_with_fuel(spec_run, 10);
    let next = Message::Ask(Asked::Next { width: 640, height: 360 });
    let need = Message::Hear(Heard::Need { len: 16 });
    let empty = Seq::<Message>::empty();
    let one = seq![Message::Ask(Asked::Open)];
    let opened = seq![Message::Ask(Asked::Open), Message::Hear(Heard::Opened)];
    let refused = Message::Hear(Heard::Refused);
    let seek = Message::Ask(Asked::Seek);
    assert(one.drop_last() =~= empty);
    assert(opened.drop_last() =~= one);
    assert(seq![Message::Ask(Asked::Open), refused].drop_last() =~= one);
    assert(opened.push(next).drop_last() =~= opened);
    assert(opened.push(next).push(refused).drop_last() =~= opened.push(next));
    assert(opened.push(seek).drop_last() =~= opened);
    assert(opened.push(seek).push(refused).drop_last() =~= opened.push(seek));
    let asked = opened.push(next).push(need);
    assert(asked.drop_last() =~= opened.push(next));
    let told = asked.push(Message::Interrupt);
    assert(told.drop_last() =~= asked);
    let called_off = told.push(Message::Hear(Heard::Interrupted));
    assert(called_off.drop_last() =~= told);
    assert(called_off.push(seek).drop_last() =~= called_off);
    assert(called_off.push(seek).push(refused).drop_last() =~= called_off.push(seek));
    assert(called_off.push(seek).push(Message::Hear(Heard::There)).drop_last() =~= called_off.push(
        seek,
    ));
}

/// The talk with one process, from its first question to its end. It cannot be
/// copied, and the shell keeps it in the same value as the process's pipes.
///
/// ```compile_fail,E0599
/// use kyubi_core::playing::Playing;
/// fn copy(playing: &Playing) -> Playing {
///     Playing::clone(playing)
/// }
/// ```
pub struct Playing {
    phase: Phase,
}

impl Playing {
    /// Where the talk is.
    pub closed spec fn phase(self) -> Phase {
        self.phase
    }

    /// VP-2. No open question is for a picture larger than may be asked for.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        self.phase matches Phase::Waiting { asked: Asked::Next { width, height }, .. } ==> {
            &&& LEAST_SIDE <= width <= MOST_SIDE
            &&& LEAST_SIDE <= height <= MOST_SIDE
        }
    }

    /// Begins the talk with the process that `permit` was issued for.
    ///
    /// - VP-1: only a process that could do none of what it tried is asked
    ///   anything, and each permit is for one talk.
    /// - VP-8: no precondition, never panics.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the permit is what makes it one talk"
    )]
    pub fn new(permit: DecodePermit) -> (r: Playing)
        ensures
            r.phase() == Phase::New,
            ({
                let report = permit.report();
                &&& report.protocol == PROTOCOL
                &&& !report.reads_files
                &&& !report.writes_files
                &&& !report.network
                &&& !report.programs
                &&& !report.parent
                &&& !report.new_code
            }),
    {
        proof {
            permit.lemma_fit();
        }
        let _ = permit;
        Playing { phase: Phase::New }
    }

    /// Decides whether the process is asked for `asked` now. If so, the
    /// question is open until [`Playing::heard`] says that it is answered.
    ///
    /// - VP-2: opening the file comes first and once, and no question is asked
    ///   while another is open, or after the end. A picture is asked for with
    ///   2 to 8192 pixels each way.
    /// - VP-7: after a question that was called off, only a jump.
    /// - VP-8: no precondition, never panics.
    pub fn ask(&mut self, asked: Asked) -> (r: bool)
        ensures
            r == spec_may_ask(old(self).phase(), asked),
            final(self).phase() == if r {
                spec_asked(old(self).phase(), asked)
            } else {
                old(self).phase()
            },
            final(self).phase() == spec_next(old(self).phase(), Message::Ask(asked)),
            // VP-2, VP-7. In literal terms.
            r <==> match (old(self).phase(), asked) {
                (Phase::New, Asked::Open) => true,
                (Phase::Ready { .. }, Asked::Seek) => true,
                (Phase::Ready { placed: true }, Asked::Next { width, height }) => width >= 2
                    && height >= 2 && width <= 8_192 && height <= 8_192,
                _ => false,
            },
            r ==> (final(self).phase() matches Phase::Waiting { asked: open, turn: Turn::Its, .. }
                && open == asked),
    {
        let (may, placed) = match (self.phase, asked) {
            (Phase::New, Asked::Open) => (true, false),
            (Phase::Ready { placed }, Asked::Seek) => (true, placed),
            (Phase::Ready { placed }, Asked::Next { width, height }) => (
                placed && LEAST_SIDE <= width && width <= MOST_SIDE && LEAST_SIDE <= height
                    && height <= MOST_SIDE,
                placed,
            ),
            _ => (false, false),
        };
        if may {
            self.phase = Phase::Waiting { asked, placed, turn: Turn::Its };
        }
        may
    }

    /// Decides what follows from the fixed part of what the process sent.
    ///
    /// - VP-3: it is believed only as the answer to the question that is open,
    ///   and only when it is the process's turn. Anything else ends the talk,
    ///   and what is over stays over.
    /// - VP-4: a picture is no larger than asked for, each way, and has four
    ///   bytes a pixel, never more than 256 MiB.
    /// - VP-5: a sound has 1 to 480000 moments of eight bytes.
    /// - VP-6: it gets no more bytes at once than it asked for, nor than 1 MiB.
    /// - VP-7: once it was told that nobody waits, it can only say that it
    ///   stopped, and it can say so only then.
    /// - VP-8: no precondition, never panics, never overflows.
    pub fn heard(&mut self, heard: Heard) -> (r: Step)
        ensures
            match old(self).phase() {
                Phase::Waiting { asked, placed, turn } => {
                    &&& r == spec_answered(asked, turn, heard)
                    &&& final(self).phase() == spec_after(asked, placed, turn, heard)
                },
                _ => r == Step::Wrong && final(self).phase() == Phase::Over,
            },
            // VP-3. In literal terms: what each question may be answered with.
            r is Done ==> match (old(self).phase(), heard) {
                (Phase::Waiting { turn: Turn::CalledOff, .. }, Heard::Interrupted) => true,
                (
                    Phase::Waiting { asked: Asked::Open, turn: Turn::Its, .. },
                    Heard::Opened
                    | Heard::Refused,
                ) => true,
                (
                    Phase::Waiting { asked: Asked::Seek, turn: Turn::Its, .. },
                    Heard::There
                    | Heard::Refused,
                ) => true,
                (
                    Phase::Waiting { asked: Asked::Next { .. }, turn: Turn::Its, .. },
                    Heard::Picture { .. }
                    | Heard::Sound { .. }
                    | Heard::End
                    | Heard::Refused,
                ) => true,
                _ => false,
            },
            r is Wrong ==> final(self).phase() == Phase::Over,
            r is Give ==> (final(self).phase() matches Phase::Waiting { turn: Turn::Ours, .. }),
            // The model of a whole talk makes the same step.
            final(self).phase() == spec_next(old(self).phase(), Message::Hear(heard)),
            // VP-4, VP-5. What follows, in literal terms, and that nothing
            // else is followed by anything.
            r is Done ==> r->follows as int == match heard {
                Heard::Picture { width, height } => 4 * (width as int) * (height as int),
                Heard::Sound { frames } => 8 * (frames as int),
                _ => 0,
            },
            r is Done ==> r->follows <= 268_435_456,
    {
        proof {
            use_type_invariant(&*self);
        }
        if let Phase::Waiting { asked, placed, turn } = self.phase {
            let step = answered(asked, turn, heard);
            self.phase = match step {
                Step::Give { .. } => Phase::Waiting { asked, placed, turn: Turn::Ours },
                Step::Wrong => Phase::Over,
                Step::Done { .. } => match (heard, asked) {
                    (Heard::Interrupted, _) => Phase::Ready { placed: false },
                    (Heard::Refused, Asked::Seek) => Phase::Ready { placed },
                    (Heard::Refused, _) => Phase::Over,
                    _ => Phase::Ready { placed: true },
                },
            };
            step
        } else {
            self.phase = Phase::Over;
            Step::Wrong
        }
    }

    /// Notes that the process was told which bytes there are, or that there are
    /// no more. `false` means that it waits for none, and is told nothing.
    ///
    /// - VP-6: only one that asked for bytes gets any, and once for each time.
    /// - VP-8: no precondition, never panics.
    pub fn given(&mut self) -> (r: bool)
        ensures
            r <==> (old(self).phase() matches Phase::Waiting { turn: Turn::Ours, .. }),
            final(self).phase() == match (r, old(self).phase()) {
                (true, Phase::Waiting { asked, placed, .. }) => Phase::Waiting {
                    asked,
                    placed,
                    turn: Turn::Its,
                },
                (_, phase) => phase,
            },
            final(self).phase() == spec_next(old(self).phase(), Message::Given),
    {
        proof {
            use_type_invariant(&*self);
        }
        match self.phase {
            Phase::Waiting { asked, placed, turn: Turn::Ours } => {
                self.phase = Phase::Waiting { asked, placed, turn: Turn::Its };
                true
            },
            _ => false,
        }
    }

    /// Decides whether the process is told that nobody waits any more for the
    /// question that is open. The shell calls it in place of giving bytes.
    ///
    /// - VP-7: only while it waits for bytes, and not while the file is being
    ///   opened, when there is nothing to go back to: the shell ends that
    ///   process.
    /// - VP-8: no precondition, never panics.
    pub fn interrupt(&mut self) -> (r: bool)
        ensures
            r <==> match old(self).phase() {
                Phase::Waiting { asked, turn: Turn::Ours, .. } => asked != Asked::Open,
                _ => false,
            },
            final(self).phase() == match (r, old(self).phase()) {
                (true, Phase::Waiting { asked, placed, .. }) => Phase::Waiting {
                    asked,
                    placed,
                    turn: Turn::CalledOff,
                },
                (_, phase) => phase,
            },
            final(self).phase() == spec_next(old(self).phase(), Message::Interrupt),
    {
        proof {
            use_type_invariant(&*self);
        }
        match self.phase {
            Phase::Waiting {
                asked: asked @ (Asked::Next { .. }
                | Asked::Seek),
                placed,
                turn: Turn::Ours,
            } => {
                self.phase = Phase::Waiting { asked, placed, turn: Turn::CalledOff };
                true
            },
            _ => false,
        }
    }

    /// Notes that the process is gone: it ended, broke off an answer, or was
    /// ended for taking too long.
    ///
    /// - VP-3: the talk is over, wherever it was.
    /// - VP-8: no precondition, never panics.
    pub fn gone(&mut self)
        ensures
            final(self).phase() == Phase::Over,
            final(self).phase() == spec_next(old(self).phase(), Message::Gone),
    {
        self.phase = Phase::Over;
    }

    /// Whether nothing more comes of this process, which is then ended.
    ///
    /// - VP-3: exactly when the talk is over.
    pub fn is_over(&self) -> (r: bool)
        ensures
            r <==> self.phase() == Phase::Over,
    {
        matches!(self.phase, Phase::Over)
    }
}

/// What follows from what the process says to a question that is open. A
/// picture was asked for with a size that may be asked for.
fn answered(asked: Asked, turn: Turn, heard: Heard) -> (r: Step)
    requires
        asked matches Asked::Next { width, height } ==> width <= MOST_SIDE && height <= MOST_SIDE,
    ensures
        r == spec_answered(asked, turn, heard),
        (r is Done && heard is Picture) ==> {
            &&& r->follows as int == 4 * (heard->width as int) * (heard->height as int)
            &&& r->follows <= 268_435_456
        },
{
    match turn {
        Turn::Ours => return Step::Wrong,
        Turn::CalledOff => return match heard {
            Heard::Interrupted => Step::Done { follows: 0 },
            _ => Step::Wrong,
        },
        Turn::Its => {},
    }
    match (asked, heard) {
        (_, Heard::Need { len }) => if len == 0 {
            Step::Wrong
        } else if len <= MOST_SHARE {
            Step::Give { most: len }
        } else {
            Step::Give { most: MOST_SHARE }
        },
        (Asked::Open, Heard::Opened)
        | (Asked::Seek, Heard::There)
        | (_, Heard::Refused)
        | (Asked::Next { .. }, Heard::End) => Step::Done { follows: 0 },
        (Asked::Next { width: w, height: h }, Heard::Picture { width, height }) => if 1 <= width
            && width <= w && 1 <= height && height <= h {
            assert(width * height <= 8_192 * 8_192) by (nonlinear_arith)
                requires
                    width <= 8_192,
                    height <= 8_192,
            ;
            assert(4 * width * height == 4 * (width * height)) by (nonlinear_arith);
            Step::Done { follows: 4 * u64::from(width) * u64::from(height) }
        } else {
            Step::Wrong
        },
        (Asked::Next { .. }, Heard::Sound { frames }) => if 1 <= frames && frames
            <= MOST_SOUND_FRAMES {
            Step::Done { follows: 8 * u64::from(frames) }
        } else {
            Step::Wrong
        },
        _ => Step::Wrong,
    }
}

/// What a process gets of its file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Share {
    /// So many bytes, from where it asked.
    Bytes {
        /// Never none.
        len: u32,
    },
    /// Nothing: the file ends there or before.
    NoMore,
    /// Nothing yet: those bytes have not arrived, or it may have none.
    Wait,
}

/// VP-6. Which bytes a process gets.
pub closed spec fn spec_share(arrived: u64, whole: bool, at: u64, most: u32) -> Share {
    if at >= arrived && whole {
        Share::NoMore
    } else if at >= arrived || most == 0 {
        Share::Wait
    } else {
        Share::Bytes {
            len: if arrived - at < most {
                (arrived - at) as u32
            } else {
                most
            },
        }
    }
}

/// VP-6. Shares in values, of a file of 100 bytes of which 40 have arrived,
/// and of all of it.
pub proof fn lemma_vp6_shares_in_values()
    ensures
        spec_share(40, false, 0, 16) == (Share::Bytes { len: 16 }),
        spec_share(40, false, 24, 16) == (Share::Bytes { len: 16 }),
        spec_share(40, false, 25, 16) == (Share::Bytes { len: 15 }),
        spec_share(40, false, 39, 16) == (Share::Bytes { len: 1 }),
        spec_share(40, false, 40, 16) == Share::Wait,
        spec_share(40, false, 99, 16) == Share::Wait,
        spec_share(100, true, 99, 16) == (Share::Bytes { len: 1 }),
        spec_share(100, true, 100, 16) == Share::NoMore,
        spec_share(100, true, u64::MAX, 16) == Share::NoMore,
        spec_share(40, false, 0, 0) == Share::Wait,
        spec_share(100, true, 0, 0) == Share::Wait,
        spec_share(0, false, 0, 16) == Share::Wait,
        spec_share(0, true, 0, 16) == Share::NoMore,
{
}

/// Decides which bytes a process gets that asked for them from `at` and may
/// have `most`, when the first `arrived` bytes of the file are here and `whole`
/// says whether that is all of it.
///
/// - VP-6: only bytes that have arrived, from exactly where it asked, as many
///   as there are up to `most`. It is told of the file's end only where that is
///   known, and never because it may have none.
/// - VP-8: no precondition, never panics, never overflows.
pub fn share(arrived: u64, whole: bool, at: u64, most: u32) -> (r: Share)
    ensures
        r == spec_share(arrived, whole, at, most),
        r == Share::NoMore <==> at >= arrived && whole,
        r == Share::Wait <==> (at >= arrived && !whole) || (at < arrived && most == 0),
        r is Bytes <==> most != 0 && at < arrived,
        r is Bytes ==> {
            &&& 0 < r->len <= most
            &&& at + r->len <= arrived
            &&& r->len == most || at + r->len == arrived
        },
{
    if at < arrived {
        if most == 0 {
            return Share::Wait;
        }
        let there = arrived - at;
        if there < u64::from(most) {
            #[expect(clippy::cast_possible_truncation, reason = "it is less than `most`")]
            let len = there as u32;
            Share::Bytes { len }
        } else {
            Share::Bytes { len: most }
        }
    } else if whole {
        Share::NoMore
    } else {
        Share::Wait
    }
}

/// How long a process may still work on the answer to one question. It is told
/// of each turn of the talk, and says when the process is to be ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Patience {
    /// What is left, counted from `since` if it runs.
    left_ms: u64,
    since: Option<u64>,
}

impl Patience {
    /// What was left when it was last told of something.
    pub closed spec fn left_ms(self) -> u64 {
        self.left_ms
    }

    /// Since when the process works, if it does.
    pub closed spec fn since(self) -> Option<u64> {
        self.since
    }

    /// VP-9. What is left at a time: all that was, but for the time that the
    /// process worked since.
    pub closed spec fn spec_left(self, now_ms: u64) -> int {
        match self.since {
            Some(since) if now_ms > since => if now_ms - since >= self.left_ms {
                0
            } else {
                self.left_ms - (now_ms - since)
            },
            _ => self.left_ms as int,
        }
    }

    /// A question was asked at `now_ms`, for which the process may work for
    /// `limit_ms`: [`MOST_WORK_MS`], but in tests.
    ///
    /// - VP-9: each question starts anew.
    pub fn asked(limit_ms: u64, now_ms: u64) -> (r: Patience)
        ensures
            r.left_ms() == limit_ms,
            r.since() == Some(now_ms),
    {
        Patience { left_ms: limit_ms, since: Some(now_ms) }
    }

    /// The process waits for bytes from `now_ms` on.
    ///
    /// - VP-9: what it waits doesn't count, what it worked does.
    /// - VP-8: no precondition, never panics.
    #[must_use]
    pub fn waits(self, now_ms: u64) -> (r: Patience)
        ensures
            r.left_ms() == self.spec_left(now_ms),
            r.since() is None,
            r.left_ms() <= self.left_ms(),
    {
        let left_ms = match self.since {
            Some(since) if now_ms > since => self.left_ms.saturating_sub(now_ms - since),
            _ => self.left_ms,
        };
        Patience { left_ms, since: None }
    }

    /// The process got its bytes at `now_ms` and works on.
    ///
    /// - VP-9: with what it had left, not with more. One that works already
    ///   gains nothing.
    /// - VP-8: no precondition, never panics.
    #[must_use]
    pub fn works(self, now_ms: u64) -> (r: Patience)
        ensures
            r.left_ms() == self.left_ms(),
            r.since() == (if self.since() is None {
                Some(now_ms)
            } else {
                self.since()
            }),
    {
        match self.since {
            None => Patience { left_ms: self.left_ms, since: Some(now_ms) },
            Some(_) => self,
        }
    }

    /// When the process is ended if it has not answered by then: never while it
    /// waits for bytes.
    ///
    /// - VP-9: exactly once nothing is left.
    /// - VP-8: no precondition, never panics, never overflows.
    pub fn ends_at_ms(self) -> (r: Option<u64>)
        ensures
            r is None <==> self.since() is None,
            r matches Some(at) ==> {
                ||| at == self.since()->0 + self.left_ms()
                ||| at == u64::MAX && self.since()->0 + self.left_ms() > u64::MAX
            },
    {
        match self.since {
            Some(since) => Some(since.saturating_add(self.left_ms)),
            None => None,
        }
    }
}

/// VP-9. At the time that [`Patience::ends_at_ms`] names nothing is left, and
/// at each before it something is.
pub proof fn lemma_vp9_it_ends_when_nothing_is_left(patience: Patience, now_ms: u64)
    requires
        patience.since() is Some,
    ensures
        patience.spec_left(now_ms) == 0 <==> patience.left_ms() == 0 || now_ms
            >= patience.since()->0 + patience.left_ms(),
{
}

/// VP-9. Three questions in values, each allowed ten seconds and asked at
/// second 1. One works without a break. One works 4 seconds, waits a minute,
/// and may then work 6 more. One worked for longer than it may before it asked
/// for bytes, and gets no more time by it.
pub proof fn lemma_vp9_times_in_values(first: Patience, second: Patience, third: Patience)
    requires
        first.left_ms() == 10_000 && first.since() == Some(1_000u64),
        second.left_ms() == first.spec_left(5_000) && second.since() == Some(65_000u64),
        third.left_ms() == first.spec_left(12_000) && third.since() == Some(65_000u64),
    ensures
        first.spec_left(10_999) == 1,
        first.spec_left(11_000) == 0,
        second.spec_left(65_000) == 6_000,
        second.spec_left(71_000) == 0,
        third.spec_left(65_000) == 0,
{
}

} // verus!
