// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Talking to the process that plays a received video or sound: what it may be
//! asked, which of its answers are believed, and which bytes of the file it
//! gets.
//!
//! Component 168 of [verification.md](../../../docs/verification.md), "The
//! playing process", properties PL-1 to PL-8, for D841 and D851 of
//! [architecture.md](../../../docs/architecture.md#decision-records). The
//! process is confined as the decoding process is
//! ([`decoding`](crate::decoding)), and hostile once it has seen a byte of the
//! file. Unlike that one it lives as long as its file plays, and it asks for
//! the bytes it wants. The shell holds the process, its pipes and what of the
//! file has arrived, and asks:
//!
//! - [`Playing::new`] with the [`DecodePermit`] that
//!   [`started`](crate::decoding::started) gave for the process.
//! - [`Playing::ask`] before each question. `false` means that it isn't sent.
//! - [`Playing::heard`] with the fixed part of each answer, before anything
//!   that follows it is read or room is made for it. [`Step::Wrong`] ends the
//!   process.
//! - [`share`] for the bytes that [`Step::Give`] lets it have.
//! - [`Playing::interrupt`] when those bytes are not there and nobody wants to
//!   wait for them any more.
#![expect(
    clippy::manual_range_contains,
    reason = "Verus has no specification of `contains` for a range"
)]
use vstd::prelude::*;

use crate::decoding::DecodePermit;
#[cfg(verus_only)]
use crate::decoding::PROTOCOL;

verus! {

/// PL-2. The largest side a picture may be asked for with.
pub const MOST_SIDE: u32 = 8_192;

/// PL-5. The most moments of sound in one answer: ten seconds at 48000 a
/// second.
pub const MOST_SOUND_FRAMES: u32 = 480_000;

/// PL-6. The most bytes of the file that are given at once: 1 MiB.
pub const MOST_SHARE: u32 = 1_048_576;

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

/// Where the talk with a process is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// It was asked nothing yet.
    New,
    /// It was asked, and has not answered.
    Waiting {
        /// What for.
        asked: Asked,
        /// Whether it was told that nobody waits any more.
        interrupted: bool,
    },
    /// Its file is open, and it answered the last question.
    Ready,
    /// It is asked nothing more.
    Over,
}

/// PL-2. Whether a question may be asked at a phase: first to open the file,
/// once, and after that one question at a time, for pictures that have a size.
pub closed spec fn spec_may_ask(phase: Phase, asked: Asked) -> bool {
    match asked {
        Asked::Open => phase == Phase::New,
        Asked::Next { width, height } => {
            &&& phase == Phase::Ready
            &&& 1 <= width <= MOST_SIDE
            &&& 1 <= height <= MOST_SIDE
        },
        Asked::Seek => phase == Phase::Ready,
    }
}

/// PL-3, PL-4, PL-5. What follows from an answer to a question that is open.
pub closed spec fn spec_answered(asked: Asked, interrupted: bool, heard: Heard) -> Step {
    match (asked, heard) {
        (_, Heard::Interrupted) => if interrupted {
            Step::Done { follows: 0 }
        } else {
            Step::Wrong
        },
        // It was told that nobody waits, and has nothing else to say.
        _ if interrupted => Step::Wrong,
        (_, Heard::Need { len }) => if len == 0 {
            Step::Wrong
        } else if len <= MOST_SHARE {
            Step::Give { most: len }
        } else {
            Step::Give { most: MOST_SHARE }
        },
        (Asked::Open, Heard::Opened) => Step::Done { follows: 0 },
        (Asked::Seek, Heard::There) => Step::Done { follows: 0 },
        (_, Heard::Refused) => Step::Done { follows: 0 },
        (Asked::Next { .. }, Heard::End) => Step::Done { follows: 0 },
        (Asked::Next { width: w, height: h }, Heard::Picture { width, height }) => if 1 <= width
            <= w && 1 <= height <= h {
            Step::Done { follows: (4 * width * height) as u64 }
        } else {
            Step::Wrong
        },
        (Asked::Next { .. }, Heard::Sound { frames }) => if 1 <= frames <= MOST_SOUND_FRAMES {
            Step::Done { follows: (8 * frames) as u64 }
        } else {
            Step::Wrong
        },
        _ => Step::Wrong,
    }
}

/// PL-3. The phase after an answer to a question that is open.
pub closed spec fn spec_after(asked: Asked, interrupted: bool, heard: Heard) -> Phase {
    match spec_answered(asked, interrupted, heard) {
        Step::Give { .. } => Phase::Waiting { asked, interrupted },
        Step::Wrong => Phase::Over,
        // A file that can't be opened, or not be read on, is done with. One
        // that can't go on from a moment can from where it was.
        Step::Done { .. } => if heard == Heard::Refused && asked != Asked::Seek {
            Phase::Over
        } else {
            Phase::Ready
        },
    }
}

/// PL-2, PL-3. The phase after a run of messages, each a question that kyubi
/// wanted to ask, an answer, or a word that nobody waits.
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
            Phase::Waiting { asked, interrupted: false }
        } else {
            phase
        },
        (Message::Hear(heard), Phase::Waiting { asked, interrupted }) => spec_after(
            asked,
            interrupted,
            heard,
        ),
        (Message::Hear(_), _) => Phase::Over,
        (Message::Interrupt, Phase::Waiting { asked, interrupted: false }) => if asked
            == Asked::Open {
            phase
        } else {
            Phase::Waiting { asked, interrupted: true }
        },
        (Message::Interrupt, _) => phase,
    }
}

/// What can happen in a talk, for [`spec_run`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Kyubi wants to ask this.
    Ask(Asked),
    /// The process sent this.
    Hear(Heard),
    /// Kyubi wants to say that nobody waits.
    Interrupt,
}

/// PL-2, PL-3. What is over stays over, whatever is asked, sent or called off.
pub proof fn lemma_pl3_over_is_over(before: Seq<Message>, after: Seq<Message>)
    requires
        spec_run(before) == Phase::Over,
    ensures
        spec_run(before + after) == Phase::Over,
    decreases after.len(),
{
    if after.len() == 0 {
        assert(before + after =~= before);
    } else {
        lemma_pl3_over_is_over(before, after.drop_last());
        assert((before + after).drop_last() =~= before + after.drop_last());
        assert((before + after).last() == after.last());
    }
}

/// PL-2, PL-3. A file that played was opened: nothing but its opening comes
/// before the phase in which it can be read.
pub proof fn lemma_pl2_opened_before_it_plays(messages: Seq<Message>)
    requires
        match spec_run(messages) {
            Phase::Ready => true,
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
                lemma_pl7_opening_is_not_called_off(before);
                assert(messages[messages.len() - 1] == Message::Hear(Heard::Opened));
            },
            Phase::Over => {},
            _ => {
                lemma_pl2_opened_before_it_plays(before);
                let i = choose|i: int|
                    0 <= i < before.len() && before[i] == Message::Hear(Heard::Opened);
                assert(messages[i] == Message::Hear(Heard::Opened));
            },
        }
    }
}

/// PL-7. The opening of a file is never called off.
pub proof fn lemma_pl7_opening_is_not_called_off(messages: Seq<Message>)
    ensures
        spec_run(messages) != (Phase::Waiting { asked: Asked::Open, interrupted: true }),
    decreases messages.len(),
{
    if messages.len() > 0 {
        lemma_pl7_opening_is_not_called_off(messages.drop_last());
    }
}

/// PL-3 to PL-7. Answers in values, to a question for a picture of at most 640
/// by 360 pixels.
pub proof fn lemma_pl_answers_in_values()
    ensures
        ({
            let asked = Asked::Next { width: 640, height: 360 };
            &&& spec_answered(asked, false, Heard::Picture { width: 640, height: 360 })
                == Step::Done { follows: 921_600 }
            &&& spec_answered(asked, false, Heard::Picture { width: 1, height: 1 }) == Step::Done {
                follows: 4,
            }
            &&& spec_answered(asked, false, Heard::Picture { width: 641, height: 1 }) == Step::Wrong
            &&& spec_answered(asked, false, Heard::Picture { width: 360, height: 640 })
                == Step::Wrong
            &&& spec_answered(asked, false, Heard::Picture { width: 0, height: 0 }) == Step::Wrong
            &&& spec_answered(asked, false, Heard::Sound { frames: 1_024 }) == Step::Done {
                follows: 8_192,
            }
            &&& spec_answered(asked, false, Heard::Sound { frames: 480_001 }) == Step::Wrong
            &&& spec_answered(asked, false, Heard::Sound { frames: 0 }) == Step::Wrong
            &&& spec_answered(asked, false, Heard::End) == Step::Done { follows: 0 }
            &&& spec_answered(asked, false, Heard::Opened) == Step::Wrong
            &&& spec_answered(asked, false, Heard::There) == Step::Wrong
            &&& spec_answered(asked, false, Heard::Need { len: 65_536 }) == Step::Give {
                most: 65_536,
            }
            &&& spec_answered(asked, false, Heard::Need { len: 5_000_000 }) == Step::Give {
                most: 1_048_576,
            }
            &&& spec_answered(asked, false, Heard::Interrupted) == Step::Wrong
            &&& spec_answered(asked, true, Heard::Interrupted) == Step::Done { follows: 0 }
            &&& spec_answered(asked, true, Heard::Need { len: 1 }) == Step::Wrong
            &&& spec_after(asked, false, Heard::Refused) == Phase::Over
            &&& spec_after(Asked::Open, false, Heard::Refused) == Phase::Over
            &&& spec_after(Asked::Seek, false, Heard::Refused) == Phase::Ready
            &&& spec_after(Asked::Open, false, Heard::Opened) == Phase::Ready
            &&& spec_after(asked, true, Heard::Interrupted) == Phase::Ready
        }),
{
}

/// PL-2. Questions in values: what may be asked at which phase.
pub proof fn lemma_pl2_questions_in_values()
    ensures
        spec_may_ask(Phase::New, Asked::Open),
        !spec_may_ask(Phase::New, Asked::Seek),
        !spec_may_ask(Phase::New, Asked::Next { width: 640, height: 360 }),
        !spec_may_ask(Phase::Ready, Asked::Open),
        spec_may_ask(Phase::Ready, Asked::Seek),
        spec_may_ask(Phase::Ready, Asked::Next { width: 1, height: 1 }),
        spec_may_ask(Phase::Ready, Asked::Next { width: 8_192, height: 8_192 }),
        !spec_may_ask(Phase::Ready, Asked::Next { width: 8_193, height: 1 }),
        !spec_may_ask(Phase::Ready, Asked::Next { width: 1, height: 8_193 }),
        !spec_may_ask(Phase::Ready, Asked::Next { width: 0, height: 360 }),
        !spec_may_ask(Phase::Ready, Asked::Next { width: 640, height: 0 }),
        !spec_may_ask(Phase::Waiting { asked: Asked::Seek, interrupted: false }, Asked::Seek),
        !spec_may_ask(Phase::Waiting { asked: Asked::Seek, interrupted: true }, Asked::Seek),
        !spec_may_ask(Phase::Over, Asked::Open),
        !spec_may_ask(Phase::Over, Asked::Seek),
{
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

    /// PL-2. No open question is for a picture larger than may be asked for.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        self.phase matches Phase::Waiting { asked: Asked::Next { width, height }, .. } ==> {
            &&& 1 <= width <= MOST_SIDE
            &&& 1 <= height <= MOST_SIDE
        }
    }

    /// Begins the talk with the process that `permit` was issued for.
    ///
    /// - PL-1: only a process that could do none of what it tried is asked
    ///   anything, and each permit is for one talk.
    /// - PL-8: no precondition, never panics.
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
    /// - PL-2: opening the file comes first and once, and no question is asked
    ///   while another is open, or after the end. A picture is asked for with
    ///   1 to 8192 pixels each way.
    /// - PL-8: no precondition, never panics.
    pub fn ask(&mut self, asked: Asked) -> (r: bool)
        ensures
            r == spec_may_ask(old(self).phase(), asked),
            final(self).phase() == if r {
                Phase::Waiting { asked, interrupted: false }
            } else {
                old(self).phase()
            },
            final(self).phase() == spec_next(old(self).phase(), Message::Ask(asked)),
            // PL-2. In literal terms.
            r <==> match (old(self).phase(), asked) {
                (Phase::New, Asked::Open) => true,
                (Phase::Ready, Asked::Seek) => true,
                (Phase::Ready, Asked::Next { width, height }) => width != 0 && height != 0 && width
                    <= 8_192 && height <= 8_192,
                _ => false,
            },
    {
        let may = match (self.phase, asked) {
            (Phase::New, Asked::Open) | (Phase::Ready, Asked::Seek) => true,
            (Phase::Ready, Asked::Next { width, height }) => 1 <= width && width <= MOST_SIDE && 1
                <= height && height <= MOST_SIDE,
            _ => false,
        };
        if may {
            self.phase = Phase::Waiting { asked, interrupted: false };
        }
        may
    }

    /// Decides what follows from the fixed part of what the process sent.
    ///
    /// - PL-3: it is believed only as the answer to the question that is open.
    ///   Anything else ends the talk, and what is over stays over.
    /// - PL-4: a picture is no larger than asked for, each way, and has four
    ///   bytes a pixel, never more than 256 MiB.
    /// - PL-5: a sound has 1 to 480000 moments of eight bytes.
    /// - PL-6: it gets no more bytes at once than it asked for, nor than 1 MiB.
    /// - PL-7: once it was told that nobody waits, it can only say that it
    ///   stopped, and it can say so only then.
    /// - PL-8: no precondition, never panics, never overflows.
    pub fn heard(&mut self, heard: Heard) -> (r: Step)
        ensures
            match old(self).phase() {
                Phase::Waiting { asked, interrupted } => {
                    &&& r == spec_answered(asked, interrupted, heard)
                    &&& final(self).phase() == spec_after(asked, interrupted, heard)
                },
                _ => r == Step::Wrong && final(self).phase() == Phase::Over,
            },
            // PL-3. In literal terms: what each question may be answered with.
            r is Done ==> match (old(self).phase(), heard) {
                (Phase::Waiting { interrupted: true, .. }, Heard::Interrupted) => true,
                (
                    Phase::Waiting { asked: Asked::Open, interrupted: false },
                    Heard::Opened
                    | Heard::Refused,
                ) => true,
                (
                    Phase::Waiting { asked: Asked::Seek, interrupted: false },
                    Heard::There
                    | Heard::Refused,
                ) => true,
                (
                    Phase::Waiting { asked: Asked::Next { .. }, interrupted: false },
                    Heard::Picture { .. }
                    | Heard::Sound { .. }
                    | Heard::End
                    | Heard::Refused,
                ) => true,
                _ => false,
            },
            r is Wrong ==> final(self).phase() == Phase::Over,
            r is Give ==> final(self).phase() == old(self).phase(),
            // The model of a whole talk makes the same step.
            final(self).phase() == spec_next(old(self).phase(), Message::Hear(heard)),
            // PL-4, PL-5. What follows, in literal terms, and that nothing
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
        if let Phase::Waiting { asked, interrupted } = self.phase {
            let step = answered(asked, interrupted, heard);
            self.phase = match step {
                Step::Give { .. } => Phase::Waiting { asked, interrupted },
                Step::Wrong => Phase::Over,
                Step::Done { .. } => match (heard, asked) {
                    (Heard::Refused, Asked::Open | Asked::Next { .. }) => Phase::Over,
                    _ => Phase::Ready,
                },
            };
            step
        } else {
            self.phase = Phase::Over;
            Step::Wrong
        }
    }

    /// Decides whether the process is told that nobody waits any more for the
    /// question that is open. The shell calls it in place of giving bytes.
    ///
    /// - PL-7: once for a question, and not while the file is being opened,
    ///   when there is nothing to go back to: the shell ends that process.
    /// - PL-8: no precondition, never panics.
    pub fn interrupt(&mut self) -> (r: bool)
        ensures
            r <==> match old(self).phase() {
                Phase::Waiting { asked, interrupted } => !interrupted && asked != Asked::Open,
                _ => false,
            },
            final(self).phase() == match (r, old(self).phase()) {
                (true, Phase::Waiting { asked, .. }) => Phase::Waiting { asked, interrupted: true },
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
                interrupted: false,
            } => {
                self.phase = Phase::Waiting { asked, interrupted: true };
                true
            },
            _ => false,
        }
    }
}

/// What follows from an answer to a question that is open. A picture was asked
/// for with a size that may be asked for.
fn answered(asked: Asked, interrupted: bool, heard: Heard) -> (r: Step)
    requires
        asked matches Asked::Next { width, height } ==> width <= MOST_SIDE && height <= MOST_SIDE,
    ensures
        r == spec_answered(asked, interrupted, heard),
        (r is Done && heard is Picture) ==> {
            &&& r->follows as int == 4 * (heard->width as int) * (heard->height as int)
            &&& r->follows <= 268_435_456
        },
{
    match (asked, heard) {
        (_, Heard::Interrupted) => if interrupted {
            Step::Done { follows: 0 }
        } else {
            Step::Wrong
        },
        _ if interrupted => Step::Wrong,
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
    /// Nothing yet: those bytes have not arrived.
    Wait,
}

/// PL-6. Which bytes a process gets.
pub closed spec fn spec_share(arrived: u64, whole: bool, at: u64, most: u32) -> Share {
    if most == 0 {
        Share::NoMore
    } else if at < arrived {
        Share::Bytes {
            len: if arrived - at < most {
                (arrived - at) as u32
            } else {
                most
            },
        }
    } else if whole {
        Share::NoMore
    } else {
        Share::Wait
    }
}

/// PL-6. Shares in values, of a file of 100 bytes of which 40 have arrived,
/// and of all of it.
pub proof fn lemma_pl6_shares_in_values()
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
        spec_share(0, false, 0, 16) == Share::Wait,
        spec_share(0, true, 0, 16) == Share::NoMore,
{
}

/// Decides which bytes a process gets that asked for them from `at` and may
/// have `most`, when the first `arrived` bytes of the file are here and `whole`
/// says whether that is all of it.
///
/// - PL-6: only bytes that have arrived, from exactly where it asked, as many
///   as there are up to `most`. It is told of the file's end only where that is
///   known.
/// - PL-8: no precondition, never panics, never overflows.
pub fn share(arrived: u64, whole: bool, at: u64, most: u32) -> (r: Share)
    ensures
        r == spec_share(arrived, whole, at, most),
        r == Share::NoMore <==> most == 0 || (at >= arrived && whole),
        r == Share::Wait <==> most != 0 && at >= arrived && !whole,
        r is Bytes <==> most != 0 && at < arrived,
        r is Bytes ==> {
            &&& 0 < r->len <= most
            &&& at + r->len <= arrived
            &&& r->len == most || at + r->len == arrived
        },
{
    if most == 0 {
        Share::NoMore
    } else if at < arrived {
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

} // verus!
