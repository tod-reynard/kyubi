// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The decoding process: when received media may be handed to it, which
//! answers of it are believed, and what follows when it fails.
//!
//! Component 153 of [verification.md](../../../docs/verification.md), "The
//! decoding process", properties DC-1 to DC-9, for D841 and D850 of
//! [architecture.md](../../../docs/architecture.md#decision-records). All
//! received media is hostile, so it is decoded in a confined process, and that
//! process counts as hostile too from the first file on. The shell holds the
//! process and its pipes, and asks:
//!
//! - [`decode_permit`] with what the process reported of itself, once, before
//!   it is given anything. The [`DecodePermit`] stays with the process and is
//!   dropped with it.
//! - [`request`] before a file is handed over. Only its [`Request`] is sent.
//! - [`answer_bytes`] with the size an answer names, before a byte of its
//!   pixels is read or room is made for them. `None` ends the process.
//! - [`after_unanswered`] when a request ends without a whole answer.
//! - [`after_start`] once for each start, and [`wait_ms`] before the next.
//!
//! A [`Bound`] is a value of its own, so that one frame of an animation can be
//! asked for under the same rule as a picture.
use vstd::prelude::*;

verus! {

/// DC-1. The version of the messages between kyubi and the decoding process.
/// Both programs read it here, and a change of the messages raises it.
pub const PROTOCOL: u32 = 1;

/// DC-3. The most bytes of a file that are handed over: 512 MiB.
pub const MOST_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// DC-5. The most bytes of pixels that one answer may have, whatever was
/// asked: 256 MiB.
pub const MOST_PIXEL_BYTES: u64 = 256 * 1024 * 1024;

/// DC-7. The wait after one failed start: a second.
pub const FIRST_WAIT_MS: u64 = 1_000;

/// DC-7. The longest wait after failed starts: 64 seconds.
pub const LONGEST_WAIT_MS: u64 = 64_000;

/// DC-1. Whether a process reported that it could do none of what it tried.
pub closed spec fn spec_confined(report: ProcessReport) -> bool {
    !(report.reads_files || report.writes_files || report.network || report.programs
        || report.parent || report.new_code)
}

/// DC-1, DC-2. What is wrong with a process, if anything. The version comes
/// first: what a process that speaks another one reports may mean something
/// else.
pub closed spec fn spec_unfit(report: ProcessReport) -> Option<Unfit> {
    if report.protocol != PROTOCOL {
        Some(Unfit::OtherProtocol)
    } else if !spec_confined(report) {
        Some(Unfit::NotConfined)
    } else {
        None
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

/// DC-4. Whether a size of at least one pixel each way is within a bound.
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

/// DC-6. What follows a request that ended without an answer.
pub closed spec fn spec_after_unanswered(why: Unanswered, asked_before: bool) -> NextStep {
    match why {
        Unanswered::Refused => NextStep::GiveUp,
        Unanswered::Ended | Unanswered::TookTooLong => if asked_before {
            NextStep::GiveUp
        } else {
            NextStep::AskAgain
        },
    }
}

/// DC-6. How often a file is handed over in all, when it was `asked` so often
/// already and what is still to come ends as `ends` say, one after the other.
/// Where they run out, the request was answered.
pub closed spec fn spec_times_asked(ends: Seq<Unanswered>, asked: nat) -> nat
    decreases ends.len(),
{
    if ends.len() == 0 {
        asked
    } else if spec_after_unanswered(ends[0], asked > 1) is AskAgain {
        spec_times_asked(ends.drop_first(), asked + 1)
    } else {
        asked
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

/// DC-7. How much of that wait is left at `now`, where the last failure was at
/// `last`. A time before it counts as that time itself.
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

/// DC-8. The count after a run of starts, the oldest first, each of which got a
/// permit or did not.
pub closed spec fn spec_count_of_run(permitted: Seq<bool>) -> nat
    decreases permitted.len(),
{
    if permitted.len() == 0 {
        0
    } else {
        spec_counted(spec_count_of_run(permitted.drop_last()), permitted.last())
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
}

/// The permission to hand received media to one process. Only
/// [`decode_permit`] makes one, and it cannot be copied. The shell keeps it
/// with the process it was issued for, and drops it when that ends.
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
        spec_unfit(self._report@) is None
    }
}

/// How large the picture may be that is asked for. A picture is never made
/// larger, so an answer may be of any size below it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// The shorter side is at most so many pixels, and the longer at most eight
    /// times as many: an avatar or a sticker.
    Shorter(u32),
    /// Neither side is over so many pixels: a preview, the viewer's picture, or
    /// one frame of an animation.
    Longer(u32),
}

/// One file to be decoded, and how large its picture may be. Only [`request`]
/// makes one, it cannot be copied, and the shell's function that writes to a
/// process takes it by value.
pub struct Request {
    bound: Bound,
    bytes: u64,
}

impl Request {
    /// DC-3. How large the picture may be.
    pub closed spec fn spec_bound(self) -> Bound {
        self.bound
    }

    /// DC-3. How many bytes the file has.
    pub closed spec fn spec_bytes(self) -> u64 {
        self.bytes
    }

    /// DC-3. No request is for more than is handed over.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        self.bytes <= MOST_FILE_BYTES
    }

    /// How large the picture may be. The answer is judged by it
    /// ([`answer_bytes`]).
    ///
    /// DC-3: the bound that was asked for. DC-9: no precondition, never panics.
    pub fn bound(&self) -> (bound: Bound)
        ensures
            bound == self.spec_bound(),
    {
        self.bound
    }

    /// How many bytes the file has, and so how many are written after the
    /// request.
    ///
    /// DC-3: the length that was asked for, and never more than 512 MiB. DC-9:
    /// no precondition, never panics.
    pub fn bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_bytes(),
            bytes <= 536_870_912,
    {
        proof {
            use_type_invariant(self);
        }
        self.bytes
    }
}

/// How a request ended that got no whole answer. An answer is whole once the
/// last byte of its pixels was read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// The process ended first, or the shell ended it: for an answer that did
    /// not fit, for bytes that are no answer, or for another request.
    Ended,
    /// It took too long, and the shell ended the process.
    TookTooLong,
    /// The process answered that this is no picture kyubi decodes.
    Refused,
}

/// What follows such a request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NextStep {
    /// The file is handed over once more, to a new process.
    AskAgain,
    /// It is not decoded.
    GiveUp,
}

/// The starts of a decoding process that failed since the last one that got a
/// permit, and when the last of them did. The shell keeps one for each process
/// it starts again.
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
    /// DC-8: the count [`after_start`] keeps. DC-9: no precondition, never
    /// panics.
    pub fn failures(self) -> (failures: u32)
        ensures
            failures == self.spec_failures(),
    {
        self.failures
    }
}

/// Decides whether received media may be handed to a process, from what it
/// reported of itself.
///
/// - DC-1: a permit is given exactly when the process speaks [`PROTOCOL`] and
///   could do none of the six things it tried.
/// - DC-9: no precondition, never panics.
///
/// # Errors
///
/// DC-2: [`Unfit::OtherProtocol`] exactly when it speaks another version,
/// whatever else it reported, and [`Unfit::NotConfined`] exactly when it speaks
/// this one and one of the six worked.
pub fn decode_permit(report: ProcessReport) -> (r: Result<DecodePermit, Unfit>)
    ensures
        match r {
            Ok(permit) => spec_unfit(report) is None && permit.report() == report,
            Err(unfit) => spec_unfit(report) == Some(unfit),
        },
        // DC-1. Nothing worked, one by one, and the version is kyubi's.
        r is Ok <==> {
            &&& report.protocol == PROTOCOL
            &&& !report.reads_files
            &&& !report.writes_files
            &&& !report.network
            &&& !report.programs
            &&& !report.parent
            &&& !report.new_code
        },
        // DC-2. Each reason, exactly when.
        r == Err::<DecodePermit, Unfit>(Unfit::OtherProtocol) <==> report.protocol != PROTOCOL,
        r == Err::<DecodePermit, Unfit>(Unfit::NotConfined) <==> {
            &&& report.protocol == PROTOCOL
            &&& {
                ||| report.reads_files
                ||| report.writes_files
                ||| report.network
                ||| report.programs
                ||| report.parent
                ||| report.new_code
            }
        },
{
    let _ = report;
    Err(Unfit::NotConfined)
}

/// Decides whether a file of `bytes` bytes may be handed to the process that
/// `permit` was issued for, to be made a picture within `bound`.
///
/// - DC-3: there is a request exactly when the file has at most
///   [`MOST_FILE_BYTES`] bytes, for what was asked and nothing else; and there
///   is none without a permit, so none for a process that is not confined or
///   speaks another version. `None` means that the file is not decoded at all.
/// - DC-9: no precondition, never panics.
pub fn request(permit: &DecodePermit, bound: Bound, bytes: u64) -> (r: Option<Request>)
    ensures
        r is Some <==> bytes <= 536_870_912,
        r is Some ==> r->0.spec_bound() == bound && r->0.spec_bytes() == bytes,
        // DC-1, DC-3. Whatever is asked is asked of a process that could do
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
    let _ = (permit, bound, bytes);
    None
}

/// Decides whether an answer of `width` by `height` pixels fits what was asked,
/// and how many bytes of pixels then follow it.
///
/// - DC-4: it fits exactly when both sides are at least 1 and the bound holds,
///   where a side of 0 counts as 1, and DC-5 allows its pixels.
/// - DC-5: there follow four bytes for each pixel, and an answer with more than
///   [`MOST_PIXEL_BYTES`] of them does not fit, whatever the bound.
/// - DC-9: no precondition, never panics, never overflows.
pub fn answer_bytes(bound: Bound, width: u32, height: u32) -> (r: Option<u64>)
    ensures
        match r {
            Some(bytes) => spec_answer_bytes(bound, width as int, height as int) == Some(
                bytes as int,
            ),
            None => spec_answer_bytes(bound, width as int, height as int) is None,
        },
        // DC-4, DC-5. Each side by itself, and the pixels.
        r is Some <==> {
            &&& width >= 1
            &&& height >= 1
            &&& 4 * (width as int) * (height as int) <= 268_435_456
            &&& match bound {
                Bound::Shorter(0) => (width == 1 || height == 1) && width <= 8 && height <= 8,
                Bound::Shorter(side) => {
                    &&& width <= side || height <= side
                    &&& width as int <= 8 * (side as int)
                    &&& height as int <= 8 * (side as int)
                },
                Bound::Longer(0) => width == 1 && height == 1,
                Bound::Longer(side) => width <= side && height <= side,
            }
        },
        // DC-5. The number itself.
        r is Some ==> r->0 as int == 4 * (width as int) * (height as int),
{
    let _ = (bound, width, height);
    None
}

/// Decides what follows a request that ended without a whole answer.
/// `asked_before` says that this was the second time the file was handed over.
///
/// - DC-6: it is handed over once more exactly when the process ended or took
///   too long, and this was the first time. What a process refused is never
///   asked again.
/// - DC-9: no precondition, never panics.
pub fn after_unanswered(why: Unanswered, asked_before: bool) -> (next: NextStep)
    ensures
        next == spec_after_unanswered(why, asked_before),
        // DC-6. Each step, exactly when.
        next == NextStep::AskAgain <==> !asked_before && (why == Unanswered::Ended || why
            == Unanswered::TookTooLong),
        next == NextStep::GiveUp <==> asked_before || why == Unanswered::Refused,
{
    let _ = (why, asked_before);
    NextStep::GiveUp
}

/// Counts one start of the process. `permit` is the one it got, and `None` when
/// it did not start, was not confined, spoke another version or said nothing in
/// time; `now_ms` is the shell's monotonic clock then.
///
/// - DC-8: a permit takes the count back to none. Without one it is one more,
///   held at `u32::MAX`, and the wait runs from `now_ms`.
/// - DC-9: no precondition, never panics, never overflows.
pub fn after_start(starts: Starts, permit: Option<&DecodePermit>, now_ms: u64) -> (r: Starts)
    ensures
        r.spec_failures() == spec_counted(starts.spec_failures() as nat, permit is Some),
        // DC-8. In literal terms.
        permit is Some ==> r.spec_failures() == 0 && r.spec_last_ms() == 0,
        permit is None ==> r.spec_last_ms() == now_ms,
        permit is None && starts.spec_failures() < u32::MAX ==> r.spec_failures()
            == starts.spec_failures() + 1,
        permit is None && starts.spec_failures() == u32::MAX ==> r.spec_failures() == u32::MAX,
{
    let _ = (permit, now_ms);
    starts
}

/// Says for how many milliseconds the process is not to be started yet; 0 when
/// it may be started now.
///
/// - DC-7: none without a failed start. After `n` in a row it is what is left at
///   `now_ms` of a wait that began with the last of them, and lasts a second
///   doubled `n - 1` times, at most 64 seconds. A time before that failure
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
    let _ = (starts, now_ms);
    64_000
}

/// DC-1, DC-2. Reports, in values: a process that could do nothing is fit, each
/// thing alone makes it unfit, and any other version, older or newer, is named
/// before anything else.
pub proof fn lemma_dc1_each_report_in_values(other: u32)
    requires
        other != PROTOCOL,
    ensures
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
            &&& spec_unfit(good) == None::<Unfit>
            // Each alone.
            &&& spec_unfit(ProcessReport { reads_files: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(ProcessReport { writes_files: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(ProcessReport { network: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(ProcessReport { programs: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(ProcessReport { parent: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(ProcessReport { new_code: true, ..good }) == Some(Unfit::NotConfined)
            &&& spec_unfit(free) == Some(
                Unfit::NotConfined,
            )
            // Another version, alone and with all the rest.
            &&& spec_unfit(ProcessReport { protocol: other, ..good }) == Some(Unfit::OtherProtocol)
            &&& spec_unfit(ProcessReport { protocol: other, ..free }) == Some(Unfit::OtherProtocol)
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

/// DC-5. The most pixels, in values: 8192 pixels each way are just 256 MiB, and
/// a larger side in the question lets no more through.
pub proof fn lemma_dc5_the_most_in_values()
    ensures
        MOST_PIXEL_BYTES == 268_435_456,
        MOST_FILE_BYTES == 536_870_912,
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
}

/// DC-5. The most pixels never stand in the way of an honest answer to a
/// question kyubi asks: with neither side over 8192 pixels, or the shorter one
/// not over 2896, what is within the bound fits.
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
}

/// DC-6. However its requests end, a file is handed over at most twice, and
/// twice exactly when the first one ended without an answer and without a
/// refusal.
pub proof fn lemma_dc6_a_file_is_asked_at_most_twice(ends: Seq<Unanswered>)
    ensures
        1 <= spec_times_asked(ends, 1) <= 2,
        spec_times_asked(ends, 1) == 2 <==> ends.len() > 0 && ends[0] != Unanswered::Refused,
{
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
}

/// DC-7. From the seventh failure on the wait is 64 seconds, however many
/// follow, and it is never shorter after more failures.
pub proof fn lemma_dc7_the_waits_never_shrink(fewer: nat, more: nat)
    requires
        fewer <= more,
    ensures
        spec_delay_ms(fewer) <= spec_delay_ms(more) <= 64_000,
        more >= 7 ==> spec_delay_ms(more) == 64_000,
{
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

/// DC-8. The count is that of the failures since the last start that got a
/// permit, or since the first start: where the last `failed` starts got none and
/// the one before them, if there is one, did, it is `failed`.
pub proof fn lemma_dc8_only_failures_in_a_row_count(permitted: Seq<bool>, failed: nat)
    requires
        failed <= permitted.len(),
        failed <= u32::MAX,
        forall|i: int| permitted.len() - failed <= i < permitted.len() ==> !#[trigger] permitted[i],
        failed < permitted.len() ==> permitted[permitted.len() - failed - 1],
    ensures
        spec_count_of_run(permitted) == failed,
{
}

} // verus!
