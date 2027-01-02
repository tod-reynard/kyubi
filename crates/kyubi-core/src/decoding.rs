// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The decoding process: when it may be handed a file that somebody else made,
//! which answers of it are believed, and what follows when it fails.
//!
//! Component 153 of [verification.md](../../../docs/verification.md), "The
//! decoding process", properties DC-1 to DC-13 and DC-19, for D841, D850,
//! D1005 and D1201 of
//! [architecture.md](../../../docs/architecture.md#decision-records). All
//! received media is hostile, and so is a font file that a theme brings, so
//! each is read in a confined process, and that process counts as hostile too
//! once it has a file. It answers a received file with a picture, and a font
//! with a cleaned font, which is a file again. Each file gets a new one,
//! which ends with its answer, and a few wait ready. The shell holds the
//! processes and their pipes, and asks:
//!
//! - [`wait_ms`] before each start.
//! - [`started`] once for each start, with what the process reported of itself,
//!   before it is given anything. The [`DecodePermit`] stays with the process.
//!   Starts may overlap: each result is counted in the one [`Starts`], under a
//!   lock, in the order they end.
//! - [`request`] for the [`Request`] of a file, which spends the permit. Only
//!   that is sent. The process gets no other file, and after this one nothing,
//!   or, where it is an animation that plays, only which frame of it is wanted
//!   and how large.
//! - [`Request::answer_bytes`] with the size of a picture that an answer names,
//!   or [`Request::file_fits`] with the length of a file that it names, before a
//!   byte of either is read or room is made for it. `None` or `false` ends the
//!   process. The two never agree to answers of one request.
//!   An animation names its size once, when it is opened. After that kyubi
//!   says how large a frame is to be, asks here how many bytes that has, and
//!   reads so many: a frame names no size.
//! - [`after_unanswered`] when a request ends without a whole answer. It takes
//!   the request, and its [`Again`] is the only way to a second one
//!   ([`request_again`]). It is not asked for an animation, which keeps its
//!   last frame and gets no second process.
//!
//! A [`Bound`] is a value of its own, so that one frame of an animation can be
//! asked for under the same rule as a picture.
//!
//! An SVG picture is asked for apart, once and with less time: [`drawing`],
//! component 161. [`code_block`] has the rules for one in a message's code, and
//! for how large any is in the timeline.
use vstd::prelude::*;

pub mod code_block;
pub mod drawing;

verus! {

/// DC-1. The version of the messages between kyubi and the decoding process.
/// Both programs read it here, and a change of the messages raises it.
pub const PROTOCOL: u32 = 4;

/// DC-3. The most bytes of a file that are handed over: 512 MiB.
pub const MOST_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// DC-3. The largest side that [`Bound::Longer`] may ask for. A picture of so
/// many pixels each way has [`MOST_PIXEL_BYTES`].
pub const MOST_LONGER_SIDE: u32 = 8_192;

/// DC-3. The largest side that [`Bound::Shorter`] may ask for. A picture that
/// is so high and eight times as wide has just under [`MOST_PIXEL_BYTES`].
pub const MOST_SHORTER_SIDE: u32 = 2_896;

/// DC-11. The most bytes of a file that are handed over to be answered with
/// another file: 32 MiB. The largest fonts of one style are near 20 MiB.
pub const MOST_TO_CLEAN_BYTES: u64 = 32 * 1024 * 1024;

/// DC-11. The largest file that [`Bound::File`] may ask for: 64 MiB. A font that
/// came compressed is larger once it is cleaned.
pub const MOST_CLEAN_BYTES: u64 = 64 * 1024 * 1024;

/// DC-5. The most bytes of pixels that one answer may have, whatever was
/// asked: 256 MiB.
pub const MOST_PIXEL_BYTES: u64 = 256 * 1024 * 1024;

/// How many processes work on a file at once where the setting
/// `advanced.decoding.at_once` says nothing (D1201), beside the animations that are
/// open already. No decision here reads it: [`of_one_account`] is given the number
/// that holds.
pub const MOST_IN_HAND: u32 = 3;

/// DC-7. The wait after one failed start: a second.
pub const FIRST_WAIT_MS: u64 = 1_000;

/// DC-7. The longest wait after failed starts: 64 seconds.
pub const LONGEST_WAIT_MS: u64 = 64_000;

/// DC-1. Whether a process reported that it could do none of what it tried.
pub closed spec fn spec_confined(report: ProcessReport) -> bool {
    !(report.reads_files || report.writes_files || report.network || report.programs
        || report.parent || report.new_code)
}

/// DC-1, DC-2. What is wrong with a start, if anything. Without a report there
/// is nothing to go by. Then the version comes first: what a process that
/// speaks another one reports may mean something else.
pub closed spec fn spec_unfit(report: Option<ProcessReport>) -> Option<Unfit> {
    match report {
        None => Some(Unfit::NoReport),
        Some(report) => if report.protocol != PROTOCOL {
            Some(Unfit::OtherProtocol)
        } else if !spec_confined(report) {
            Some(Unfit::NotConfined)
        } else {
            None
        },
    }
}

/// DC-3, DC-11. Whether an answer within `bound` may be asked for, of a file of
/// so many bytes.
pub closed spec fn spec_askable(bound: Bound, bytes: u64) -> bool {
    &&& bytes <= MOST_FILE_BYTES
    &&& match bound {
        Bound::Shorter(side) => side <= MOST_SHORTER_SIDE,
        Bound::Longer(side) => side <= MOST_LONGER_SIDE,
        Bound::File(most) => most <= MOST_CLEAN_BYTES && bytes <= MOST_TO_CLEAN_BYTES,
    }
}

/// DC-4. The side a bound counts with. None counts as one pixel, as in the
/// functions that make a picture smaller, since no picture is less.
pub closed spec fn spec_side(side: u32) -> int {
    if side == 0 {
        1
    } else {
        side as int
    }
}

/// DC-4, DC-13. Whether a size of at least one pixel each way is within a bound.
/// No picture is within the bound of a file.
pub closed spec fn spec_within(bound: Bound, width: int, height: int) -> bool {
    let shorter = if width <= height {
        width
    } else {
        height
    };
    let longer = if width <= height {
        height
    } else {
        width
    };
    &&& shorter >= 1
    &&& match bound {
        Bound::Shorter(side) => shorter <= spec_side(side) && longer <= 8 * spec_side(side),
        Bound::Longer(side) => longer <= spec_side(side),
        Bound::File(_) => false,
    }
}

/// DC-5. How many bytes the pixels of a size have: red, green, blue and alpha.
pub closed spec fn spec_pixel_bytes(width: int, height: int) -> int {
    4 * width * height
}

/// DC-4, DC-5. How many bytes of pixels follow an answer, or none when it does
/// not fit what was asked.
pub closed spec fn spec_answer_bytes(bound: Bound, width: int, height: int) -> Option<int> {
    if spec_within(bound, width, height) && spec_pixel_bytes(width, height) <= MOST_PIXEL_BYTES {
        Some(spec_pixel_bytes(width, height))
    } else {
        None
    }
}

/// DC-12, DC-13. Whether an answer that is a file of so many bytes fits what was
/// asked. None fits a request for a picture.
pub closed spec fn spec_file_fits(bound: Bound, length: int) -> bool {
    bound is File && 0 < length && length <= bound->File_0
}

/// DC-6. Whether a file is asked for once more, after a request that ended so
/// and was the second one, `again`, or the first.
pub closed spec fn spec_asked_again(why: Unanswered, again: bool) -> bool {
    match why {
        Unanswered::Refused => false,
        Unanswered::Ended | Unanswered::TookTooLong => !again,
    }
}

/// DC-6. How many requests there are from one on, which is the second one,
/// `again`, or the first, when they end as `ends` say, one after the other.
/// Where these run out, the request was answered.
pub closed spec fn spec_times_asked(ends: Seq<Unanswered>, again: bool) -> nat
    decreases ends.len(),
{
    if ends.len() > 0 && spec_asked_again(ends[0], again) {
        1 + spec_times_asked(ends.drop_first(), true)
    } else {
        1
    }
}

/// DC-7. How long after the last of so many failed starts in a row the next
/// one waits: a second after the first, twice as long after each further one,
/// and never more than 64 seconds.
pub closed spec fn spec_delay_ms(failures: nat) -> int
    decreases failures,
{
    if failures == 0 {
        0
    } else if failures == 1 {
        FIRST_WAIT_MS as int
    } else if 2 * spec_delay_ms((failures - 1) as nat) <= LONGEST_WAIT_MS {
        2 * spec_delay_ms((failures - 1) as nat)
    } else {
        LONGEST_WAIT_MS as int
    }
}

/// DC-7. How much of that wait is left at `now`, where the last failure was
/// counted at `last`. A time before it counts as that time itself.
pub closed spec fn spec_wait_ms(failures: nat, last: int, now: int) -> int {
    let passed = if now <= last {
        0
    } else {
        now - last
    };
    if passed >= spec_delay_ms(failures) {
        0
    } else {
        spec_delay_ms(failures) - passed
    }
}

/// DC-8. The count of failed starts after one more start, which got a permit or
/// did not. It stays at `u32::MAX` once there.
pub closed spec fn spec_counted(failures: nat, permitted: bool) -> nat {
    if permitted {
        0
    } else if failures < u32::MAX {
        failures + 1
    } else {
        failures
    }
}

/// DC-8. The count after a run of starts, each of which got a permit or did not,
/// in the order they were counted.
pub closed spec fn spec_count_of_run(permitted: Seq<bool>) -> nat
    decreases permitted.len(),
{
    if permitted.len() == 0 {
        0
    } else {
        spec_counted(spec_count_of_run(permitted.drop_last()), permitted.last())
    }
}

/// DC-19. How many of so many places one account may have.
pub closed spec fn spec_of_one_account(at_once: int) -> int {
    if at_once <= 1 {
        1
    } else {
        at_once - 1
    }
}

/// What a decoding process reported of itself once it had confined itself, and
/// before it read anything. Each flag says that something worked that must
/// not. The shell gives a flag it was not told as `true`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProcessReport {
    /// The version of the messages it speaks.
    pub protocol: u32,
    /// It opened a file or listed a directory.
    pub reads_files: bool,
    /// It made a file.
    pub writes_files: bool,
    /// It had a network.
    pub network: bool,
    /// It started a program.
    pub programs: bool,
    /// It reached the process that started it.
    pub parent: bool,
    /// It made memory it had written into code.
    pub new_code: bool,
}

/// Why a process gets nothing to decode, for the log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// It speaks another version than [`PROTOCOL`].
    OtherProtocol,
    /// It speaks this one, and could do something that it must not.
    NotConfined,
    /// It did not start, ended, or did not say in time what it could do.
    NoReport,
}

/// The permission to hand one file to one process. Only [`started`]
/// makes one, it cannot be copied, and [`request`] and [`request_again`] take
/// it, so that each permit leads to at most one request (DC-10). It does not
/// say which process it was issued for: the shell keeps it in the same value as
/// that process's pipes.
///
/// One permit, one request:
///
/// ```
/// use kyubi_core::decoding::{Again, Bound, DecodePermit, Request, request, request_again};
/// fn first(permit: DecodePermit) -> Option<Request> {
///     request(permit, Bound::Longer(640), 1)
/// }
/// fn second(permit: DecodePermit, again: Again) -> Request {
///     request_again(permit, again)
/// }
/// ```
///
/// Not two, since the first took the permit:
///
/// ```compile_fail,E0382
/// use kyubi_core::decoding::{Bound, DecodePermit, Request, request};
/// fn twice(permit: DecodePermit) -> Option<Request> {
///     request(permit, Bound::Longer(640), 1);
///     request(permit, Bound::Longer(640), 1)
/// }
/// ```
///
/// Nor one of a file asked for again, after another's:
///
/// ```compile_fail,E0382
/// use kyubi_core::decoding::{Again, Bound, DecodePermit, Request, request, request_again};
/// fn twice(permit: DecodePermit, again: Again) -> Request {
///     request(permit, Bound::Longer(640), 1);
///     request_again(permit, again)
/// }
/// ```
///
/// And there is no second permit:
///
/// ```compile_fail,E0599
/// use kyubi_core::decoding::DecodePermit;
/// fn copy(permit: &DecodePermit) -> DecodePermit {
///     DecodePermit::clone(permit)
/// }
/// ```
pub struct DecodePermit {
    /// What the process had reported. It is ghost state, erased from the built
    /// code; the underscore tells rustc the field is unread there on purpose.
    _report: Ghost<ProcessReport>,
}

impl DecodePermit {
    /// DC-1. The report this permit was issued for.
    pub closed spec fn report(self) -> ProcessReport {
        self._report@
    }

    /// DC-1. A permit exists only for a process with nothing wrong.
    #[verifier::type_invariant]
    spec fn issued_for_a_fit_process(self) -> bool {
        spec_unfit(Some(self._report@)) is None
    }

    /// DC-1. What a permit says of its process, for the modules that take one.
    pub proof fn lemma_fit(tracked &self)
        ensures
            self.report().protocol == PROTOCOL,
            !self.report().reads_files,
            !self.report().writes_files,
            !self.report().network,
            !self.report().programs,
            !self.report().parent,
            !self.report().new_code,
    {
        use_type_invariant(self);
    }
}

/// What is asked for, a picture or a file, and how large it may be. A picture is
/// never made larger, so an answer may be of any size below it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// The shorter side is at most so many pixels, and the longer at most eight
    /// times as many: an avatar or a sticker.
    Shorter(u32),
    /// Neither side is over so many pixels: a preview, the viewer's picture, or
    /// an animation with its frames.
    Longer(u32),
    /// Not a picture: a file of at most so many bytes. Only a cleaned font is
    /// asked for so (D1005), and the system reads it afterwards, so this is not
    /// for received media.
    File(u64),
}

/// One file to be decoded or cleaned, how large the answer may be, and whether
/// it is asked for the second time. Only [`request`] and [`request_again`] make one,
/// and it cannot be copied. The shell sends it once, keeps it while the process
/// has the file in hand, and gives it to [`after_unanswered`] when no whole
/// answer came to a picture.
///
/// ```compile_fail,E0599
/// use kyubi_core::decoding::Request;
/// fn copy(request: &Request) -> Request {
///     Request::clone(request)
/// }
/// ```
pub struct Request {
    bound: Bound,
    bytes: u64,
    again: bool,
}

impl Request {
    /// DC-3, DC-11. What may answer it, and how large that may be.
    pub closed spec fn spec_bound(self) -> Bound {
        self.bound
    }

    /// DC-3, DC-11. How many bytes the file has.
    pub closed spec fn spec_bytes(self) -> u64 {
        self.bytes
    }

    /// DC-6. Whether this is the second request for the file.
    pub closed spec fn spec_again(self) -> bool {
        self.again
    }

    /// DC-3, DC-11. No request is for more than may be asked.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        spec_askable(self.bound, self.bytes)
    }

    /// What may answer it, for the message to the process.
    ///
    /// DC-3, DC-11: the bound that was asked for, and never one over 8192 pixels,
    /// 2896 for the shorter side, or 64 MiB for a file. DC-9: no precondition,
    /// never panics.
    pub fn bound(&self) -> (bound: Bound)
        ensures
            bound == self.spec_bound(),
            match bound {
                Bound::Shorter(side) => side <= 2_896,
                Bound::Longer(side) => side <= 8_192,
                Bound::File(most) => most <= 67_108_864,
            },
    {
        proof {
            use_type_invariant(self);
        }
        self.bound
    }

    /// How many bytes the file has, and so how many are written after the
    /// request.
    ///
    /// DC-3, DC-11: the length that was asked for, and never more than 512 MiB, or
    /// 32 MiB where the answer is a file. DC-9: no precondition, never panics.
    pub fn bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_bytes(),
            bytes <= 536_870_912,
            self.spec_bound() is File ==> bytes <= 33_554_432,
    {
        proof {
            use_type_invariant(self);
        }
        self.bytes
    }

    /// Whether this is the second request for the file, for the log.
    ///
    /// DC-6: true exactly for what [`request_again`] made. DC-9: no
    /// precondition, never panics.
    pub fn again(&self) -> (again: bool)
        ensures
            again == self.spec_again(),
    {
        self.again
    }

    /// Decides whether a picture of `width` by `height` pixels answers what was
    /// asked, and how many bytes of pixels then follow it. For an animation it
    /// is asked with the size the process names, and then with each size kyubi
    /// wants a frame at.
    ///
    /// - DC-4: it fits exactly when both sides are at least 1 and the bound of
    ///   this request holds, where a side of 0 counts as 1.
    /// - DC-5: there follow four bytes for each pixel, never more than
    ///   [`MOST_PIXEL_BYTES`]. That refuses no answer within the bound, since
    ///   DC-3 lets no larger bound be asked for.
    /// - DC-13: no picture answers a request for a file.
    /// - DC-9: no precondition, never panics, never overflows.
    pub fn answer_bytes(&self, width: u32, height: u32) -> (r: Option<u64>)
        ensures
            match r {
                Some(bytes) => spec_answer_bytes(self.spec_bound(), width as int, height as int)
                    == Some(bytes as int),
                None => spec_answer_bytes(self.spec_bound(), width as int, height as int) is None,
            },
            // DC-4. Each side by itself, and nothing about the pixels.
            r is Some <==> {
                &&& width >= 1
                &&& height >= 1
                &&& match self.spec_bound() {
                    Bound::Shorter(0) => (width == 1 || height == 1) && width <= 8 && height <= 8,
                    Bound::Shorter(side) => {
                        &&& width <= side || height <= side
                        &&& width as int <= 8 * (side as int)
                        &&& height as int <= 8 * (side as int)
                    },
                    Bound::Longer(0) => width == 1 && height == 1,
                    Bound::Longer(side) => width <= side && height <= side,
                    Bound::File(_) => false,
                }
            },
            // DC-5. The number itself, and the most of it.
            r is Some ==> r->0 as int == 4 * (width as int) * (height as int) && r->0
                <= 268_435_456,
    {
        proof {
            use_type_invariant(self);
        }
        let (shorter, longer) = if width <= height {
            (width, height)
        } else {
            (height, width)
        };
        let (most_shorter, most_longer) = match self.bound {
            Bound::Shorter(0) => (1, 8),
            Bound::Shorter(side) => (side, 8 * side),
            Bound::Longer(0) => (1, 1),
            Bound::Longer(side) => (side, side),
            Bound::File(_) => return None,
        };
        if shorter >= 1 && shorter <= most_shorter && longer <= most_longer {
            proof {
                let (w, h) = (width as int, height as int);
                assert(4 * w * h <= 268_435_456) by (nonlinear_arith)
                    requires
                        1 <= w,
                        1 <= h,
                        w <= 2_896 && h <= 23_168 || w <= 23_168 && h <= 2_896 || w <= 8_192 && h
                            <= 8_192,
                ;
            }
            Some(4 * u64::from(width) * u64::from(height))
        } else {
            None
        }
    }

    /// Decides whether a file of `length` bytes answers what was asked, so that
    /// so many bytes are read after it.
    ///
    /// - DC-12: it does exactly when a file was asked for and it has at least one
    ///   byte and at most as many as the bound of this request, so never more
    ///   than [`MOST_CLEAN_BYTES`].
    /// - DC-13: no file answers a request for a picture, whatever its length.
    /// - DC-9: no precondition, never panics.
    ///
    /// It says nothing of what the bytes are.
    pub fn file_fits(&self, length: u64) -> (fits: bool)
        ensures
            fits == spec_file_fits(self.spec_bound(), length as int),
            // DC-12, DC-13. Each sort of request by itself.
            match self.spec_bound() {
                Bound::Shorter(_) => !fits,
                Bound::Longer(_) => !fits,
                Bound::File(most) => fits <==> length != 0 && !(length > most),
            },
            // DC-12. The most of it, whatever was asked.
            fits ==> 1 <= length <= 67_108_864,
    {
        proof {
            use_type_invariant(self);
        }
        match self.bound {
            Bound::File(most) => length != 0 && length <= most,
            Bound::Shorter(_) | Bound::Longer(_) => false,
        }
    }
}

/// The permission to ask for a file once more. Only [`after_unanswered`] makes
/// one, for a first request, and it cannot be copied. [`request_again`] takes
/// it.
///
/// ```compile_fail,E0599
/// use kyubi_core::decoding::Again;
/// fn copy(again: &Again) -> Again {
///     Again::clone(again)
/// }
/// ```
pub struct Again {
    bound: Bound,
    bytes: u64,
}

impl Again {
    /// DC-6. What may answer it, as in the first request.
    pub closed spec fn spec_bound(self) -> Bound {
        self.bound
    }

    /// DC-6. How many bytes the file has, as in the first request.
    pub closed spec fn spec_bytes(self) -> u64 {
        self.bytes
    }

    /// DC-3, DC-11. What was asked for once may be asked for again.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        spec_askable(self.bound, self.bytes)
    }
}

/// How a request ended that got no whole answer. An answer is whole once the
/// last byte of its pixels, or of its file, was read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// The process ended first, or the shell ended it: for an answer that did
    /// not fit, or for bytes that are no answer.
    Ended,
    /// It took too long, and the shell ended the process.
    TookTooLong,
    /// The process answered that this is no picture kyubi decodes, or no font it
    /// can clean.
    Refused,
}

/// What follows such a request.
pub enum NextStep {
    /// The file is handed over once more, to a new process.
    AskAgain(Again),
    /// There is no answer.
    GiveUp,
}

/// The starts of decoding processes that failed since the last one that got a
/// permit, and when the last of them did, in the order [`started`] counted them.
/// The shell keeps one for all the processes it starts of one program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Starts {
    failures: u32,
    last_ms: u64,
}

impl Starts {
    /// DC-8. How many starts in a row failed.
    pub closed spec fn spec_failures(self) -> u32 {
        self.failures
    }

    /// DC-8. When the last of them did, by the shell's clock.
    pub closed spec fn spec_last_ms(self) -> u64 {
        self.last_ms
    }

    /// What the shell begins with: no start failed.
    ///
    /// DC-8: the count is 0. DC-9: no precondition, never panics.
    pub fn none() -> (starts: Starts)
        ensures
            starts.spec_failures() == 0,
            starts.spec_last_ms() == 0,
    {
        Starts { failures: 0, last_ms: 0 }
    }

    /// How many starts in a row failed, for the log.
    ///
    /// DC-8: the count [`started`] keeps. DC-9: no precondition, never
    /// panics.
    pub fn failures(self) -> (failures: u32)
        ensures
            failures == self.spec_failures(),
    {
        self.failures
    }
}

/// Says how many of the `at_once` files that are worked on at once, over all
/// accounts, may be one account's (D1201). `at_once` is the setting
/// `advanced.decoding.at_once` as it holds now, or [`MOST_IN_HAND`].
///
/// - DC-19: one fewer than there are, so that the others have a place left
///   whatever this account was sent; and the one place where there is only one,
///   since an account with none would never see a picture. 0 places count as one.
/// - DC-9: no precondition, never panics, never overflows.
pub fn of_one_account(at_once: u32) -> (most: u32)
    ensures
        most == spec_of_one_account(at_once as int),
        // DC-19. What it is for: each account has a place, and leaves one.
        most >= 1,
        at_once >= 2 ==> most < at_once,
        // DC-19. And not fewer than it has to.
        most + 1 >= at_once,
        at_once <= 1 ==> most == 1,
{
    if at_once <= 2 {
        1
    } else {
        at_once - 1
    }
}

/// DC-19, in values: the default, where one account has two of three places as
/// before; the ends of the setting's range; and what no setting says.
pub proof fn lemma_dc19_places_in_values()
    ensures
        MOST_IN_HAND == 3,
        spec_of_one_account(3) == 2,
        spec_of_one_account(1) == 1,
        spec_of_one_account(2) == 1,
        spec_of_one_account(16) == 15,
        spec_of_one_account(0) == 1,
        spec_of_one_account(u32::MAX as int) == 4_294_967_294,
{
}

/// Counts one start of a process, and decides whether a file may be handed to
/// it. `report` is what it reported of itself, and `None` when it did
/// not start, ended or did not report in time; `now_ms` is the shell's
/// monotonic clock then. It is asked once for each start, when that has ended,
/// so starts that overlap are counted in the order they end.
///
/// - DC-1: a permit is given exactly when there is a report, the process speaks
///   [`PROTOCOL`] and it could do none of the six things it tried.
/// - DC-8: a permit takes the count of failed starts back to none. Without one
///   it is one more, held at `u32::MAX`, and the wait runs from `now_ms`.
/// - DC-9: no precondition, never panics, never overflows.
///
/// The second value says in place of a permit why there is none.
/// DC-2: [`Unfit::NoReport`] exactly when there is no report,
/// [`Unfit::OtherProtocol`] exactly when the process speaks another version,
/// whatever else it reported, and [`Unfit::NotConfined`] exactly when it speaks
/// this one and one of the six worked.
pub fn started(starts: Starts, report: Option<ProcessReport>, now_ms: u64) -> (r: (
    Starts,
    Result<DecodePermit, Unfit>,
))
    ensures
        match r.1 {
            Ok(permit) => spec_unfit(report) is None && report == Some(permit.report()),
            Err(unfit) => spec_unfit(report) == Some(unfit),
        },
        r.0.spec_failures() == spec_counted(starts.spec_failures() as nat, r.1 is Ok),
        // DC-1. Nothing worked, one by one, and the version is kyubi's.
        r.1 is Ok <==> {
            &&& report is Some
            &&& report->0.protocol == PROTOCOL
            &&& !report->0.reads_files
            &&& !report->0.writes_files
            &&& !report->0.network
            &&& !report->0.programs
            &&& !report->0.parent
            &&& !report->0.new_code
        },
        // DC-2. Each reason, exactly when.
        r.1 == Err::<DecodePermit, Unfit>(Unfit::NoReport) <==> report is None,
        r.1 == Err::<DecodePermit, Unfit>(Unfit::OtherProtocol) <==> report is Some
            && report->0.protocol != PROTOCOL,
        r.1 == Err::<DecodePermit, Unfit>(Unfit::NotConfined) <==> {
            &&& report is Some
            &&& report->0.protocol == PROTOCOL
            &&& {
                ||| report->0.reads_files
                ||| report->0.writes_files
                ||| report->0.network
                ||| report->0.programs
                ||| report->0.parent
                ||| report->0.new_code
            }
        },
        // DC-8. In literal terms.
        r.1 is Ok ==> r.0.spec_failures() == 0 && r.0.spec_last_ms() == 0,
        r.1 is Err ==> r.0.spec_last_ms() == now_ms,
        r.1 is Err && starts.spec_failures() < u32::MAX ==> r.0.spec_failures()
            == starts.spec_failures() + 1,
        r.1 is Err && starts.spec_failures() == u32::MAX ==> r.0.spec_failures() == u32::MAX,
{
    let unfit = match report {
        None => Unfit::NoReport,
        Some(report) => if report.protocol != PROTOCOL {
            Unfit::OtherProtocol
        } else if report.reads_files || report.writes_files || report.network || report.programs
            || report.parent || report.new_code {
            Unfit::NotConfined
        } else {
            return (Starts::none(), Ok(DecodePermit { _report: Ghost(report) }));
        },
    };
    let failures = starts.failures.saturating_add(1);
    (Starts { failures, last_ms: now_ms }, Err(unfit))
}

/// Decides whether a file of `bytes` bytes may be asked for at all, from the
/// process that `permit` was issued for, to be made a picture or another file
/// within `bound`. The request is a first one. The permit is spent, also where there is none.
///
/// - DC-3: for a picture there is a request exactly when the file has at most
///   [`MOST_FILE_BYTES`] bytes and the side in `bound` is at most
///   [`MOST_LONGER_SIDE`] or [`MOST_SHORTER_SIDE`], for what was asked and
///   nothing else; and there is none without a permit, so none for a process
///   that is not confined or speaks another version. `None` means that the file
///   is not decoded.
/// - DC-11: for a file there is one exactly when the file handed over has at
///   most [`MOST_TO_CLEAN_BYTES`] bytes and the one asked for may have at most
///   [`MOST_CLEAN_BYTES`]. All else is as for a picture.
/// - DC-10: the permit is taken, so there is no second request under it.
/// - DC-9: no precondition, never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the permission is spent, so that the process gets one file"
)]
pub fn request(permit: DecodePermit, bound: Bound, bytes: u64) -> (r: Option<Request>)
    ensures
        r is Some <==> spec_askable(bound, bytes),
        // DC-3, DC-11. In literal terms, and nothing else than what was asked.
        r is Some <==> match bound {
            Bound::Shorter(side) => side <= 2_896 && bytes <= 536_870_912,
            Bound::Longer(side) => side <= 8_192 && bytes <= 536_870_912,
            Bound::File(most) => most <= 67_108_864 && bytes <= 33_554_432,
        },
        r is Some ==> r->0.spec_bound() == bound && r->0.spec_bytes() == bytes
            && !r->0.spec_again(),
        // DC-1, DC-3, DC-11. Whatever is asked is asked of a process that could do
        // nothing.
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
        use_type_invariant(&permit);
    }
    let _ = permit;
    let fits = match bound {
        Bound::Shorter(side) => side <= MOST_SHORTER_SIDE && bytes <= MOST_FILE_BYTES,
        Bound::Longer(side) => side <= MOST_LONGER_SIDE && bytes <= MOST_FILE_BYTES,
        Bound::File(most) => most <= MOST_CLEAN_BYTES && bytes <= MOST_TO_CLEAN_BYTES,
    };
    if fits {
        Some(Request { bound, bytes, again: false })
    } else {
        None
    }
}

/// Makes the second request for a file, to the process that `permit` was issued
/// for. It cannot fail.
///
/// - DC-6: it asks for what the first one did, and says that it is the second.
/// - DC-10: both permissions are taken, so there is no other request under
///   either.
/// - DC-9: no precondition, never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "both permissions are spent, so that they make one second request"
)]
pub fn request_again(permit: DecodePermit, again: Again) -> (r: Request)
    ensures
        r.spec_bound() == again.spec_bound(),
        r.spec_bytes() == again.spec_bytes(),
        r.spec_again(),
        // DC-1, DC-3, DC-11. This too is asked of a process that could do nothing.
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
        use_type_invariant(&permit);
        use_type_invariant(&again);
    }
    let _ = permit;
    Request { bound: again.bound, bytes: again.bytes, again: true }
}

/// Decides what follows a request that ended without a whole answer. The
/// request is spent.
///
/// - DC-6: the file is asked for once more, with the same bound and length,
///   exactly when the process ended or took too long and `request` was a first
///   one. What a process refused is not asked again.
/// - DC-9: no precondition, never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the request is spent, so that nothing is asked of it again"
)]
pub fn after_unanswered(why: Unanswered, request: Request) -> (next: NextStep)
    ensures
        match next {
            NextStep::AskAgain(again) => {
                &&& spec_asked_again(why, request.spec_again())
                &&& again.spec_bound() == request.spec_bound()
                &&& again.spec_bytes() == request.spec_bytes()
            },
            NextStep::GiveUp => !spec_asked_again(why, request.spec_again()),
        },
        // DC-6. Each step, exactly when.
        next is AskAgain <==> !request.spec_again() && (why == Unanswered::Ended || why
            == Unanswered::TookTooLong),
        next is GiveUp <==> request.spec_again() || why == Unanswered::Refused,
{
    proof {
        use_type_invariant(&request);
    }
    match why {
        Unanswered::Refused => NextStep::GiveUp,
        Unanswered::Ended | Unanswered::TookTooLong => if request.again {
            NextStep::GiveUp
        } else {
            NextStep::AskAgain(Again { bound: request.bound, bytes: request.bytes })
        },
    }
}

/// Says for how many milliseconds no process is to be started yet; 0 when one
/// may be started now. It says nothing of starts already under way.
///
/// - DC-7: none without a failed start. After `n` in a row it is what is left at
///   `now_ms` of a wait that began when the last of them was counted, and lasts
///   a second doubled `n - 1` times, at most 64 seconds. A time before that
///   counts as no time passed.
/// - DC-9: no precondition, never panics, never overflows.
pub fn wait_ms(starts: Starts, now_ms: u64) -> (wait: u64)
    ensures
        wait as int == spec_wait_ms(
            starts.spec_failures() as nat,
            starts.spec_last_ms() as int,
            now_ms as int,
        ),
        // DC-7. In literal terms: at once, a second, 64 seconds, and never more.
        starts.spec_failures() == 0 ==> wait == 0,
        starts.spec_failures() == 1 && now_ms <= starts.spec_last_ms() ==> wait == 1_000,
        starts.spec_failures() >= 1 && now_ms >= starts.spec_last_ms() ==> now_ms + wait
            >= starts.spec_last_ms() + 1_000,
        starts.spec_failures() >= 7 && now_ms >= starts.spec_last_ms() ==> (wait == 0 <==> now_ms
            - starts.spec_last_ms() >= 64_000),
        wait <= 64_000,
{
    proof {
        lemma_dc7_the_waits_in_values();
        lemma_dc7_the_waits_never_shrink(0, starts.failures as nat);
    }
    let delay = match starts.failures {
        0 => 0,
        1 => FIRST_WAIT_MS,
        2 => 2_000,
        3 => 4_000,
        4 => 8_000,
        5 => 16_000,
        6 => 32_000,
        _ => LONGEST_WAIT_MS,
    };
    delay.saturating_sub(now_ms.saturating_sub(starts.last_ms))
}

/// DC-1, DC-2. Reports, in values: a process that could do nothing is fit, each
/// thing alone makes it unfit, any other version, older or newer, is named
/// before anything else, and one that said nothing is not fit. kyubi's version is
/// the fourth: the first knew of pictures only, the second of no drawings, and
/// the third of no animations.
pub proof fn lemma_dc1_each_report_in_values(other: u32)
    requires
        other != PROTOCOL,
    ensures
        PROTOCOL == 4,
        ({
            let good = ProcessReport {
                protocol: PROTOCOL,
                reads_files: false,
                writes_files: false,
                network: false,
                programs: false,
                parent: false,
                new_code: false,
            };
            let free = ProcessReport {
                protocol: PROTOCOL,
                reads_files: true,
                writes_files: true,
                network: true,
                programs: true,
                parent: true,
                new_code: true,
            };
            &&& spec_unfit(Some(good)) == None::<Unfit>
            &&& spec_unfit(None::<ProcessReport>) == Some(
                Unfit::NoReport,
            )
            // Each alone.
            &&& spec_unfit(Some(ProcessReport { reads_files: true, ..good })) == Some(
                Unfit::NotConfined,
            )
            &&& spec_unfit(Some(ProcessReport { writes_files: true, ..good })) == Some(
                Unfit::NotConfined,
            )
            &&& spec_unfit(Some(ProcessReport { network: true, ..good })) == Some(
                Unfit::NotConfined,
            )
            &&& spec_unfit(Some(ProcessReport { programs: true, ..good })) == Some(
                Unfit::NotConfined,
            )
            &&& spec_unfit(Some(ProcessReport { parent: true, ..good })) == Some(Unfit::NotConfined)
            &&& spec_unfit(Some(ProcessReport { new_code: true, ..good })) == Some(
                Unfit::NotConfined,
            )
            &&& spec_unfit(Some(free)) == Some(
                Unfit::NotConfined,
            )
            // Another version, alone and with all the rest.
            &&& spec_unfit(Some(ProcessReport { protocol: other, ..good })) == Some(
                Unfit::OtherProtocol,
            )
            &&& spec_unfit(Some(ProcessReport { protocol: other, ..free })) == Some(
                Unfit::OtherProtocol,
            )
        }),
{
}

/// DC-4. Answers, in values: those the shell's own shrinking gives for a side
/// of 96 pixels, one pixel more each way, and the ends of the range.
pub proof fn lemma_dc4_answers_in_values()
    ensures
        ({
            let to = |bound: Bound, width: int, height: int|
                spec_answer_bytes(bound, width, height);
            // An avatar's: square, wide, a sliver, and smaller than asked for.
            &&& to(Bound::Shorter(96), 96, 96) == Some(36_864int)
            &&& to(Bound::Shorter(96), 192, 96) == Some(73_728int)
            &&& to(Bound::Shorter(96), 96, 192) == Some(73_728int)
            &&& to(Bound::Shorter(96), 768, 1) == Some(3_072int)
            &&& to(Bound::Shorter(96), 1, 768) == Some(3_072int)
            &&& to(Bound::Shorter(96), 32, 48) == Some(6_144int)
            &&& to(Bound::Shorter(96), 1, 1) == Some(4int)
            &&& to(Bound::Shorter(96), 97, 97) is None
            &&& to(Bound::Shorter(96), 769, 1) is None
            &&& to(Bound::Shorter(96), 1, 769) is None
            &&& to(Bound::Shorter(96), 0, 96) is None
            &&& to(Bound::Shorter(96), 96, 0) is None
            &&& to(Bound::Shorter(96), 0, 0) is None
            // A preview's.
            &&& to(Bound::Longer(640), 640, 640) == Some(1_638_400int)
            &&& to(Bound::Longer(640), 640, 1) == Some(2_560int)
            &&& to(Bound::Longer(640), 641, 1) is None
            &&& to(Bound::Longer(640), 1, 641) is None
            &&& to(Bound::Longer(640), 0, 640) is None
            &&& to(
                Bound::Longer(640),
                640,
                0,
            ) is None
            // A side of 0 counts as 1.
            &&& to(Bound::Shorter(0), 8, 1) == Some(32int)
            &&& to(Bound::Shorter(0), 9, 1) is None
            &&& to(Bound::Shorter(0), 2, 2) is None
            &&& to(Bound::Longer(0), 1, 1) == Some(4int)
            &&& to(Bound::Longer(0), 2, 1) is None
        }),
{
}

/// DC-3, DC-5. The limits, in values: 8192 pixels each way are just 256 MiB, so
/// are not quite 2896 by eight times that, and with one pixel more in the
/// question the largest honest answer would no longer fit. A larger side in the
/// question would let no more through.
pub proof fn lemma_dc5_the_most_in_values()
    ensures
        MOST_PIXEL_BYTES == 268_435_456,
        MOST_FILE_BYTES == 536_870_912,
        // What may be asked.
        spec_askable(Bound::Longer(8_192), 536_870_912),
        spec_askable(Bound::Shorter(2_896), 536_870_912),
        spec_askable(Bound::Longer(0), 0),
        spec_askable(Bound::Shorter(0), 0),
        !spec_askable(Bound::Longer(8_193), 1),
        !spec_askable(Bound::Shorter(2_897), 1),
        !spec_askable(Bound::Longer(1), 536_870_913),
        !spec_askable(Bound::Shorter(1), 536_870_913),
        // The largest answer to the largest question, and to one pixel more.
        spec_within(Bound::Shorter(2_896), 23_168, 2_896),
        spec_answer_bytes(Bound::Shorter(2_896), 23_168, 2_896) == Some(268_378_112int),
        spec_within(Bound::Shorter(2_897), 23_176, 2_897),
        spec_answer_bytes(Bound::Shorter(2_897), 23_176, 2_897) is None,
        spec_within(Bound::Longer(8_193), 8_193, 8_193),
        spec_answer_bytes(Bound::Longer(8_193), 8_193, 8_193) is None,
        spec_answer_bytes(Bound::Longer(8_192), 8_192, 8_192) == Some(268_435_456int),
        spec_answer_bytes(Bound::Longer(u32::MAX), 8_192, 8_192) == Some(268_435_456int),
        spec_answer_bytes(Bound::Longer(u32::MAX), 8_193, 8_192) is None,
        spec_answer_bytes(Bound::Longer(u32::MAX), 67_108_864, 1) == Some(268_435_456int),
        spec_answer_bytes(Bound::Longer(u32::MAX), 67_108_865, 1) is None,
        spec_answer_bytes(Bound::Longer(u32::MAX), u32::MAX as int, u32::MAX as int) is None,
        spec_answer_bytes(Bound::Shorter(u32::MAX), u32::MAX as int, u32::MAX as int) is None,
{
}

/// DC-4. Which side is the width does not matter, and a picture smaller than
/// one that fits, but not empty, fits too: the shell may be given less than it
/// asked for, never more.
pub proof fn lemma_dc4_a_smaller_answer_fits(
    bound: Bound,
    width: int,
    height: int,
    narrower: int,
    lower: int,
)
    requires
        1 <= narrower <= width,
        1 <= lower <= height,
    ensures
        spec_answer_bytes(bound, width, height) == spec_answer_bytes(bound, height, width),
        spec_answer_bytes(bound, width, height) is Some ==> spec_answer_bytes(
            bound,
            narrower,
            lower,
        ) is Some,
{
    assert(4 * width * height == 4 * height * width) by (nonlinear_arith);
    assert(4 * narrower * lower <= 4 * width * height) by (nonlinear_arith)
        requires
            1 <= narrower <= width,
            1 <= lower <= height,
    ;
}

/// DC-5. The most pixels never stand in the way of an honest answer to a
/// question that may be asked: with neither side over 8192 pixels, or the
/// shorter one not over 2896, what is within the bound fits.
pub proof fn lemma_dc5_the_most_is_out_of_the_way(side: u32, width: int, height: int)
    ensures
        side <= 8_192 && spec_within(Bound::Longer(side), width, height) ==> spec_answer_bytes(
            Bound::Longer(side),
            width,
            height,
        ) is Some,
        side <= 2_896 && spec_within(Bound::Shorter(side), width, height) ==> spec_answer_bytes(
            Bound::Shorter(side),
            width,
            height,
        ) is Some,
{
    if side <= 8_192 && spec_within(Bound::Longer(side), width, height) {
        assert(4 * width * height <= 268_435_456) by (nonlinear_arith)
            requires
                1 <= width <= 8192,
                1 <= height <= 8192,
        ;
    }
    if side <= 2_896 && spec_within(Bound::Shorter(side), width, height) {
        assert(4 * width * height <= 268_435_456) by (nonlinear_arith)
            requires
                1 <= width,
                1 <= height,
                (width <= 2896 && height <= 23168) || (width <= 23168 && height <= 2896),
        ;
    }
}

/// DC-11. What may be asked for a file, in values: the largest of both, one byte
/// more of either, and the least. A picture may still be asked of a file that is
/// too large to be cleaned.
pub proof fn lemma_dc11_files_in_values()
    ensures
        MOST_TO_CLEAN_BYTES == 33_554_432,
        MOST_CLEAN_BYTES == 67_108_864,
        spec_askable(Bound::File(67_108_864), 33_554_432),
        spec_askable(Bound::File(67_108_864), 0),
        spec_askable(Bound::File(1), 33_554_432),
        spec_askable(Bound::File(0), 0),
        !spec_askable(Bound::File(67_108_865), 33_554_432),
        !spec_askable(Bound::File(67_108_865), 0),
        !spec_askable(Bound::File(67_108_864), 33_554_433),
        !spec_askable(Bound::File(1), 33_554_433),
        !spec_askable(Bound::File(1), 536_870_912),
        !spec_askable(Bound::File(u64::MAX), u64::MAX),
        spec_askable(Bound::Longer(1), 33_554_433),
        spec_askable(Bound::Shorter(1), 33_554_433),
{
}

/// DC-12. Lengths, in values: none, one, the bound and one more, for the largest
/// bound and for small ones. A bound of 0 lets nothing through, unlike a side of
/// 0.
pub proof fn lemma_dc12_lengths_in_values()
    ensures
        spec_file_fits(Bound::File(67_108_864), 1),
        spec_file_fits(Bound::File(67_108_864), 67_108_864),
        !spec_file_fits(Bound::File(67_108_864), 67_108_865),
        !spec_file_fits(Bound::File(67_108_864), 0),
        !spec_file_fits(Bound::File(67_108_864), u64::MAX as int),
        spec_file_fits(Bound::File(1_000), 1_000),
        !spec_file_fits(Bound::File(1_000), 1_001),
        spec_file_fits(Bound::File(1), 1),
        !spec_file_fits(Bound::File(1), 2),
        !spec_file_fits(Bound::File(0), 0),
        !spec_file_fits(Bound::File(0), 1),
{
}

/// DC-13. No request can be answered with both a picture and a file, and each can
/// be answered with one of them, but for a file of at most no bytes: the least
/// picture answers every request for one, and a byte every other request.
pub proof fn lemma_dc13_one_sort_of_answer(bound: Bound, width: int, height: int, length: int)
    ensures
        !(spec_answer_bytes(bound, width, height) is Some && spec_file_fits(bound, length)),
        spec_answer_bytes(bound, 1, 1) is Some || spec_file_fits(bound, 1) || bound == Bound::File(
            0,
        ),
        // The two answers of 4096 bytes, and the 64 pixels each way as a length.
        spec_answer_bytes(Bound::Longer(64), 32, 32) == Some(4_096int),
        !spec_file_fits(Bound::Longer(64), 4_096),
        !spec_file_fits(Bound::Longer(64), 64),
        !spec_file_fits(Bound::Shorter(64), 1),
        spec_file_fits(Bound::File(4_096), 4_096),
        spec_answer_bytes(Bound::File(4_096), 32, 32) is None,
        spec_answer_bytes(Bound::File(4_096), 1, 1) is None,
{
}

/// DC-6. However its requests end, there are at most two for one question, and
/// two exactly when the first one ended without an answer and without a refusal.
/// A second request has none after it.
pub proof fn lemma_dc6_a_file_is_asked_at_most_twice(ends: Seq<Unanswered>)
    ensures
        1 <= spec_times_asked(ends, false) <= 2,
        spec_times_asked(ends, false) == 2 <==> ends.len() > 0 && ends[0] != Unanswered::Refused,
        spec_times_asked(ends, true) == 1,
{
    reveal_with_fuel(spec_times_asked, 2);
}

/// DC-7. The waits, in values.
pub proof fn lemma_dc7_the_waits_in_values()
    ensures
        spec_delay_ms(0) == 0,
        spec_delay_ms(1) == 1_000,
        spec_delay_ms(2) == 2_000,
        spec_delay_ms(3) == 4_000,
        spec_delay_ms(4) == 8_000,
        spec_delay_ms(5) == 16_000,
        spec_delay_ms(6) == 32_000,
        spec_delay_ms(7) == 64_000,
        spec_delay_ms(8) == 64_000,
        // The third failure at 10 s: four seconds, of which some have passed.
        spec_wait_ms(3, 10_000, 10_000) == 4_000,
        spec_wait_ms(3, 10_000, 13_999) == 1,
        spec_wait_ms(3, 10_000, 14_000) == 0,
        spec_wait_ms(3, 10_000, 9_000) == 4_000,
        spec_wait_ms(3, 10_000, 0) == 4_000,
        spec_wait_ms(0, 10_000, 10_000) == 0,
{
    reveal_with_fuel(spec_delay_ms, 7);
}

/// DC-7. From the seventh failure on the wait is 64 seconds, however many
/// follow, and it is never shorter after more failures.
pub proof fn lemma_dc7_the_waits_never_shrink(fewer: nat, more: nat)
    requires
        fewer <= more,
    ensures
        spec_delay_ms(fewer) <= spec_delay_ms(more) <= 64_000,
        more >= 7 ==> spec_delay_ms(more) == 64_000,
    decreases more,
{
    lemma_dc7_the_waits_in_values();
    if fewer < more {
        lemma_dc7_the_waits_never_shrink(fewer, (more - 1) as nat);
    } else if more > 0 {
        lemma_dc7_the_waits_never_shrink((more - 1) as nat, (more - 1) as nat);
    }
}

/// DC-7. Who waits as long as was said may start, and who waits less may not:
/// asked again after `later` more milliseconds, there is nothing left exactly
/// when those were at least the wait.
pub proof fn lemma_dc7_the_wait_is_enough_and_needed(failures: nat, last: int, now: int, later: int)
    requires
        last <= now,
        0 <= later,
    ensures
        spec_wait_ms(failures, last, now + later) == 0 <==> later >= spec_wait_ms(
            failures,
            last,
            now,
        ),
{
}

/// DC-8. In the order they were counted, the count is that of the failures since
/// the last start that got a permit, or since the first start: where the last `failed` starts got none and
/// the one before them, if there is one, did, it is `failed`.
pub proof fn lemma_dc8_only_failures_in_a_row_count(permitted: Seq<bool>, failed: nat)
    requires
        failed <= permitted.len(),
        failed <= u32::MAX,
        forall|i: int| permitted.len() - failed <= i < permitted.len() ==> !#[trigger] permitted[i],
        failed < permitted.len() ==> permitted[permitted.len() - failed - 1],
    ensures
        spec_count_of_run(permitted) == failed,
    decreases failed,
{
    if failed > 0 {
        lemma_dc8_only_failures_in_a_row_count(permitted.drop_last(), (failed - 1) as nat);
    }
}

} // verus!
