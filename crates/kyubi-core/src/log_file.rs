// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted log files: which frame of a `KYL1` file is read next and when the
//! file is over, what a run does with its file, when a file is full and which
//! old ones go (D74, D635).
//!
//! Component 137 of [verification.md](../../../docs/verification.md), "Log
//! files", properties LE-1 to LE-9. The shell reads and writes the bytes and
//! seals and opens each frame; it asks:
//!
//! - [`LogReader::frame`] at each place where a frame would start, with the
//!   bytes that are left and the frame's head. The answer
//!   [`FrameStep::Take`] holds the reader until the shell has opened the
//!   frame's seal, so nothing after a frame that did not open can be read;
//! - [`log_file_step`] whenever it has records to write, or the setting or the
//!   key changed;
//! - [`file_is_full`] after each frame it wrote, and [`files_to_delete`] once
//!   it has begun a file.
//!
//! No key, no record and no file name comes here.
use vstd::prelude::*;

verus! {

/// The bytes before a frame's ciphertext: its kind, length, number and nonce.
pub const FRAME_HEAD_BYTES: u64 = 37;

/// The bytes of a frame's tag, and so the least length one can say.
pub const FRAME_TAG_BYTES: u32 = 16;

/// The greatest length a frame can say, its ciphertext with the tag: 1 MiB.
pub const LONGEST_FRAME_BYTES: u32 = 1_048_576;

/// The kind of a frame that holds records and has another after it.
pub const FRAME_DATA: u8 = 1;

/// The kind of the frame that ends a file.
pub const FRAME_LAST: u8 = 2;

/// The bytes at which a file is ended and another begun: 8 MiB.
pub const FULL_FILE_BYTES: u64 = 8_388_608;

/// How many log files are kept.
pub const FILES_KEPT: usize = 10;

/// LE-5. A reader as the specification follows it.
pub ghost struct ReaderModel {
    /// The number the next frame must have.
    pub next: int,
    /// Whether the frame that ends the file was read.
    pub closed: bool,
}

/// LE-2. A frame that may be opened, as the specification follows it.
pub ghost struct FrameModel {
    /// Its number.
    pub seq: int,
    /// The bytes of its ciphertext, with the tag.
    pub len: int,
    /// Whether it ends the file.
    pub last: bool,
}

/// LE-1 to LE-4. The answer to one step, as the specification follows it.
pub ghost enum StepModel {
    /// This frame is next.
    Take(FrameModel),
    /// The file is over.
    End(LogEnd),
    /// The file is refused.
    Refuse(FrameRefusal),
}

/// LE-5. What a file's reading begins with: frame 0 is next.
pub closed spec fn spec_reader_start() -> ReaderModel {
    ReaderModel { next: 0, closed: false }
}

/// LE-1 to LE-4. What a reader makes of the place where the next frame would
/// start: the file is over where no byte is left; anything after the last
/// frame is refused; what is too short for a head is cut; a head whose kind,
/// number or length is wrong is refused, in that order; a frame that has not
/// all its bytes is cut; and any other is taken.
pub closed spec fn spec_frame_step(
    reader: ReaderModel,
    left: u64,
    head: Option<FrameHead>,
) -> StepModel {
    if left == 0 {
        StepModel::End(
            if reader.closed {
                LogEnd::Closed
            } else {
                LogEnd::NotClosed
            },
        )
    } else if reader.closed {
        StepModel::Refuse(FrameRefusal::AfterTheLast)
    } else {
        match head {
            Some(head) if left >= FRAME_HEAD_BYTES => if head.kind != FRAME_DATA && head.kind
                != FRAME_LAST {
                StepModel::Refuse(FrameRefusal::Kind)
            } else if head.seq != reader.next || head.seq == u64::MAX {
                StepModel::Refuse(FrameRefusal::Number)
            } else if !(FRAME_TAG_BYTES <= head.len <= LONGEST_FRAME_BYTES) {
                StepModel::Refuse(FrameRefusal::Length)
            } else if left - FRAME_HEAD_BYTES < head.len {
                StepModel::End(LogEnd::CutShort)
            } else {
                StepModel::Take(
                    FrameModel {
                        seq: head.seq as int,
                        len: head.len as int,
                        last: head.kind == FRAME_LAST,
                    },
                )
            },
            _ => StepModel::End(LogEnd::CutShort),
        }
    }
}

/// LE-5. The reader once a frame's seal opened.
pub closed spec fn spec_opened(frame: FrameModel) -> ReaderModel {
    ReaderModel { next: frame.seq + 1, closed: frame.last }
}

/// LE-5. One question of the shell's: what was left of the file, and the head
/// there.
pub ghost struct Asked {
    /// The bytes from there to the file's end.
    pub left: u64,
    /// The head, where there were bytes enough for one.
    pub head: Option<FrameHead>,
}

/// LE-5. The reader after a run of questions, each of which was answered with a
/// frame whose seal then opened; `None` if one was not.
pub open spec fn spec_run(asked: Seq<Asked>) -> Option<ReaderModel>
    decreases asked.len(),
{
    if asked.len() == 0 {
        Some(spec_reader_start())
    } else {
        match spec_run(asked.drop_last()) {
            None => None,
            Some(reader) => match spec_frame_step(reader, asked.last().left, asked.last().head) {
                StepModel::Take(frame) => Some(spec_opened(frame)),
                _ => None,
            },
        }
    }
}

/// LE-6. What a run does with its log file: it writes only where the setting
/// wants a file and the key is there, into the open file or a new one; it
/// closes an open file where either is missing; and without a file it keeps
/// the records where the setting wants them.
pub closed spec fn spec_log_file_step(to_file: bool, key: bool, open: bool) -> LogFileStep {
    match (to_file && key, open) {
        (true, true) => LogFileStep::Write,
        (true, false) => LogFileStep::Begin,
        (false, true) => LogFileStep::Close,
        (false, false) => if to_file {
            LogFileStep::Hold
        } else {
            LogFileStep::Nothing
        },
    }
}

/// LE-6. Whether a file is open once a step was carried out.
pub open spec fn spec_open_after(step: LogFileStep, open: bool) -> bool {
    match step {
        LogFileStep::Begin => true,
        LogFileStep::Close => false,
        LogFileStep::Write | LogFileStep::Hold | LogFileStep::Nothing => open,
    }
}

/// LE-7. Whether a file is ended before more is written.
pub closed spec fn spec_file_is_full(written: u64) -> bool {
    written >= FULL_FILE_BYTES
}

/// LE-8. How many of the oldest files are deleted.
pub closed spec fn spec_files_to_delete(there_are: nat) -> nat {
    if there_are > FILES_KEPT {
        (there_are - FILES_KEPT) as nat
    } else {
        0
    }
}

/// The first bytes of a frame, as they stand in the file, before its seal says
/// that they are true.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FrameHead {
    /// Its kind.
    pub kind: u8,
    /// The length it says: of its ciphertext with the tag.
    pub len: u32,
    /// Its number.
    pub seq: u64,
}

/// How a file ends that was not refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogEnd {
    /// With its last frame: nothing is missing.
    Closed,
    /// After a whole frame, but without a last one: kyubi stopped, or runs
    /// still, or the end was cut off between two frames.
    NotClosed,
    /// Inside a frame.
    CutShort,
}

/// Why a file is refused at a place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameRefusal {
    /// There are bytes after the last frame.
    AfterTheLast,
    /// The frame is of no kind there is.
    Kind,
    /// It has another number than the one that is next, or the greatest there
    /// is, after which none could come.
    Number,
    /// It is shorter than its tag or longer than any frame.
    Length,
}

/// Where the reading of one log file stands: which number the next frame must
/// have, and whether the last one came. It cannot be copied, and only
/// [`FrameTicket::opened`] moves it on.
pub struct LogReader {
    /// The number the next frame must have.
    next: u64,
    /// Whether the last frame came.
    closed: bool,
}

/// One frame that may be read: the whole of it is in the file and its head is
/// as it must be. It holds the reader it came from, so that reading goes on
/// only through [`FrameTicket::opened`]. Only [`LogReader::frame`] makes one,
/// and it cannot be copied.
pub struct FrameTicket {
    /// The frame's number.
    seq: u64,
    /// The bytes of its ciphertext with the tag.
    len: u32,
    /// Whether it ends the file.
    last: bool,
}

/// What is at the place where a frame would start.
pub enum FrameStep {
    /// A frame: read it, open its seal, and go on with
    /// [`FrameTicket::opened`].
    Take(FrameTicket),
    /// The file's end; what was read stands.
    End(LogEnd),
    /// Something that does not fit: the file was changed, or is none of
    /// kyubi's.
    Refuse(FrameRefusal),
}

/// What a run does with its log file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogFileStep {
    /// Seal the records into the open file.
    Write,
    /// Begin a file, then ask again.
    Begin,
    /// Keep the records in memory: they are written once there is a key.
    Hold,
    /// Write the open file's last frame and close it, then ask again.
    Close,
    /// Write nothing and keep nothing for a file.
    Nothing,
}

impl LogReader {
    /// LE-5. What the specification knows of this reader.
    pub closed spec fn model(self) -> ReaderModel {
        ReaderModel { next: self.next as int, closed: self.closed }
    }

    /// LE-5. A file is closed by a frame, so never before the first.
    #[verifier::type_invariant]
    spec fn closed_by_a_frame(self) -> bool {
        self.closed ==> self.next >= 1
    }

    /// The reader of a file whose header was read and accepted.
    ///
    /// LE-5: frame 0 is next, and the file is not closed. LE-9: no
    /// precondition, never panics.
    pub fn start() -> (r: LogReader)
        ensures
            r.model() == spec_reader_start(),
            r.model().next == 0,
            !r.model().closed,
    {
        LogReader { next: 0, closed: false }
    }

    /// Decides what is at the place where the next frame would start. `left` is
    /// the number of bytes from there to the file's end, and `head` what the
    /// first [`FRAME_HEAD_BYTES`] of them say, `None` where there are fewer.
    /// The reader is used up: a file that is over or refused is not read on,
    /// and one with a frame only once that opened.
    ///
    /// LE-1: with no byte left the file is over, `Closed` exactly when its last
    /// frame was read; with some left after that frame it is refused. LE-2: a
    /// frame is taken exactly when its head is of a kind there is, with the
    /// number that is next and a length a frame can have, and it is all there.
    /// LE-3: a wrong kind, number or length is refused, also in a frame that is
    /// cut short, and the first of them is named. LE-4: `CutShort` is a file
    /// that ends inside a head, or inside a frame whose head is right. LE-9: no
    /// precondition, never panics.
    pub fn frame(self, left: u64, head: Option<FrameHead>) -> (r: FrameStep)
        ensures
            r.model() == spec_frame_step(self.model(), left, head),
            // LE-1. The file's end.
            r == FrameStep::End(LogEnd::Closed) <==> left == 0 && self.model().closed,
            r == FrameStep::End(LogEnd::NotClosed) <==> left == 0 && !self.model().closed,
            r == FrameStep::Refuse(FrameRefusal::AfterTheLast) <==> left != 0
                && self.model().closed,
            // LE-2. What is taken, in the numbers of the format.
            r is Take <==> {
                &&& !self.model().closed
                &&& head is Some
                &&& head->0.kind == 1 || head->0.kind == 2
                &&& head->0.seq == self.model().next
                &&& head->0.seq < 0xffff_ffff_ffff_ffff
                &&& 16 <= head->0.len <= 1024 * 1024
                &&& left >= 37 + head->0.len
            },
            match r {
                FrameStep::Take(ticket) => {
                    &&& ticket.model().seq == head->0.seq
                    &&& ticket.model().len == head->0.len
                    &&& ticket.model().last <==> head->0.kind == 2
                },
                // LE-3. What is named is so, and the head is whole.
                FrameStep::Refuse(FrameRefusal::Kind) => left >= 37 && head is Some && head->0.kind
                    != 1 && head->0.kind != 2,
                FrameStep::Refuse(FrameRefusal::Number) => left >= 37 && head is Some && (
                head->0.seq != self.model().next || head->0.seq == 0xffff_ffff_ffff_ffff),
                FrameStep::Refuse(FrameRefusal::Length) => left >= 37 && head is Some && (
                head->0.len < 16 || head->0.len > 1024 * 1024),
                // LE-4. A cut is inside a head, or inside a frame that would
                // have been taken.
                FrameStep::End(LogEnd::CutShort) => left != 0 && (left < 37 || head is None || left
                    < 37 + head->0.len),
                _ => true,
            },
    {
        let _ = (self.next, self.closed, left, head);
        FrameStep::Refuse(FrameRefusal::AfterTheLast)
    }
}

impl FrameTicket {
    /// LE-2. What the specification knows of this frame.
    pub closed spec fn model(self) -> FrameModel {
        FrameModel { seq: self.seq as int, len: self.len as int, last: self.last }
    }

    /// LE-2, LE-5. A ticket is made only for a frame that another number can
    /// follow, with a length a frame can have.
    #[verifier::type_invariant]
    spec fn issued_for_a_frame(self) -> bool {
        &&& self.seq < u64::MAX
        &&& FRAME_TAG_BYTES <= self.len <= LONGEST_FRAME_BYTES
    }

    /// How many bytes to read after the frame's head: its ciphertext with the
    /// tag.
    ///
    /// LE-2: what the head said, from 16 to 1,048,576. LE-9: no precondition,
    /// never panics.
    pub fn bytes(&self) -> (r: u32)
        ensures
            r == self.model().len,
            16 <= r <= 1_048_576,
    {
        proof {
            use_type_invariant(self);
        }
        self.len
    }

    /// Goes on after the frame. The shell calls it once the frame's seal
    /// opened, and drops the ticket where it did not: the file is damaged then
    /// and is not read on.
    ///
    /// LE-5: the next frame must have the next number, and the file is closed
    /// exactly when this frame was its last. LE-9: no precondition, never
    /// panics.
    pub fn opened(self) -> (r: LogReader)
        ensures
            r.model() == spec_opened(self.model()),
            r.model().next == self.model().seq + 1,
            r.model().closed == self.model().last,
    {
        let _ = (self.seq, self.last);
        LogReader::start()
    }
}

impl FrameStep {
    /// LE-1 to LE-4. What the specification knows of this answer.
    pub closed spec fn model(self) -> StepModel {
        match self {
            FrameStep::Take(ticket) => StepModel::Take(ticket.model()),
            FrameStep::End(end) => StepModel::End(end),
            FrameStep::Refuse(refusal) => StepModel::Refuse(refusal),
        }
    }
}

/// Decides what a run does with its log file. `to_file` is
/// `privacy.logs.to_file` as it is in force, `key` whether the shell has the
/// key that log files are sealed with, and `open` whether a file of this run is
/// open. After `Begin` and `Close` the shell asks again.
///
/// LE-6: it writes or begins a file only where the setting wants one and the
/// key is there; closes an open one where either is gone; and keeps the records
/// in memory where the setting wants them, there is no key and no file. LE-9:
/// no precondition, never panics.
pub fn log_file_step(to_file: bool, key: bool, open: bool) -> (r: LogFileStep)
    ensures
        r == spec_log_file_step(to_file, key, open),
        // LE-6. Each answer, over the arguments.
        r == LogFileStep::Write <==> to_file && key && open,
        r == LogFileStep::Begin <==> to_file && key && !open,
        r == LogFileStep::Close <==> open && (!to_file || !key),
        r == LogFileStep::Hold <==> to_file && !key && !open,
        r == LogFileStep::Nothing <==> !to_file && !open,
{
    let _ = (to_file, key, open);
    LogFileStep::Nothing
}

/// Whether a file is ended before more is written: `written` is the number of
/// its bytes, header and frames.
///
/// LE-7: from 8 MiB on. LE-9: no precondition, never panics.
pub fn file_is_full(written: u64) -> (r: bool)
    ensures
        r == spec_file_is_full(written),
        r <==> written >= 8 * 1024 * 1024,
{
    let _ = written;
    true
}

/// How many log files are deleted, the oldest first. `there_are` is how many
/// there are, the one just begun among them.
///
/// LE-8: all but the newest ten. LE-9: no precondition, never panics.
pub fn files_to_delete(there_are: usize) -> (r: usize)
    ensures
        r == spec_files_to_delete(there_are as nat),
        there_are <= 10 ==> r == 0,
        there_are > 10 ==> there_are - r == 10,
{
    let _ = there_are;
    0
}

/// LE-1, LE-2, LE-5. A file of three frames, read to its end in values: two
/// with records, the second as long as one can be, and the last with nothing
/// but its tag. The numbers of bytes left are those of 1,048,819 bytes behind
/// the header. With another byte behind it the file is refused, and its last
/// frame once more is.
pub proof fn lemma_le1_a_file_in_values()
    ensures
        ({
            let first = FrameHead { kind: 1, len: 116, seq: 0 };
            let second = FrameHead { kind: 1, len: 1_048_576, seq: 1 };
            let last = FrameHead { kind: 2, len: 16, seq: 2 };
            let after_first = ReaderModel { next: 1, closed: false };
            let after_second = ReaderModel { next: 2, closed: false };
            let after_last = ReaderModel { next: 3, closed: true };
            let one = FrameModel { seq: 0, len: 116, last: false };
            let two = FrameModel { seq: 1, len: 1_048_576, last: false };
            let three = FrameModel { seq: 2, len: 16, last: true };
            &&& spec_reader_start() == ReaderModel { next: 0, closed: false }
            &&& spec_frame_step(spec_reader_start(), 1_048_819, Some(first)) == StepModel::Take(one)
            &&& spec_opened(one) == after_first
            &&& spec_frame_step(after_first, 1_048_666, Some(second)) == StepModel::Take(two)
            &&& spec_opened(two) == after_second
            &&& spec_frame_step(after_second, 53, Some(last)) == StepModel::Take(three)
            &&& spec_opened(three) == after_last
            &&& spec_frame_step(after_last, 0, None) == StepModel::End(
                LogEnd::Closed,
            )
            // Without its last frame, and with nothing at all.
            &&& spec_frame_step(after_second, 0, None) == StepModel::End(LogEnd::NotClosed)
            &&& spec_frame_step(spec_reader_start(), 0, None) == StepModel::End(
                LogEnd::NotClosed,
            )
            // Something behind the last frame.
            &&& spec_frame_step(after_last, 1, None) == StepModel::Refuse(
                FrameRefusal::AfterTheLast,
            )
            &&& spec_frame_step(after_last, 53, Some(last)) == StepModel::Refuse(
                FrameRefusal::AfterTheLast,
            )
            &&& spec_frame_step(after_last, 53, Some(FrameHead { seq: 3, ..last }))
                == StepModel::Refuse(FrameRefusal::AfterTheLast)
        }),
{
}

/// LE-3. Heads that do not fit, in values, where frame 7 is next: another kind;
/// a frame left out, one that came twice, and another order; a length below the
/// tag's and one above the longest; of several the first; and each of them also
/// where the file ends inside the frame. No frame has the greatest number.
pub proof fn lemma_le3_wrong_heads_in_values()
    ensures
        ({
            let reader = ReaderModel { next: 7, closed: false };
            let kind = StepModel::Refuse(FrameRefusal::Kind);
            let number = StepModel::Refuse(FrameRefusal::Number);
            let length = StepModel::Refuse(FrameRefusal::Length);
            let at = |left: u64, kind: u8, seq: u64, len: u32|
                spec_frame_step(reader, left, Some(FrameHead { kind, len, seq }));
            &&& at(5000, 0, 7, 100) == kind
            &&& at(5000, 3, 7, 100) == kind
            &&& at(5000, 1, 8, 100) == number
            &&& at(5000, 1, 6, 100) == number
            &&& at(5000, 2, 0, 100) == number
            &&& at(5000, 1, 7, 15) == length
            &&& at(5000, 1, 7, 0) == length
            &&& at(2_000_000, 1, 7, 1_048_577)
                == length
            // Of several the first.
            &&& at(5000, 0, 0, 0) == kind
            &&& at(5000, 1, 0, 0)
                == number
            // In a frame that is not all there.
            &&& at(37, 0, 7, 100) == kind
            &&& at(37, 1, 8, 100) == number
            &&& at(37, 1, 7, 1_048_577) == length
            &&& at(37, 1, 7, u32::MAX) == length
        }),
        spec_frame_step(
            ReaderModel { next: u64::MAX as int, closed: false },
            5000,
            Some(FrameHead { kind: 2, len: 16, seq: u64::MAX }),
        ) == StepModel::Refuse(FrameRefusal::Number),
{
}

/// LE-4. A file cut short is read up to the cut. Where a frame would be taken,
/// the same file with fewer bytes is never refused and never closed: it is over
/// without a last frame where the cut is just before this one, cut short where
/// it is inside it, and otherwise the frame is taken as before.
pub proof fn lemma_le4_a_cut_is_never_refused(
    reader: ReaderModel,
    left: u64,
    head: FrameHead,
    cut: u64,
)
    requires
        spec_frame_step(reader, left, Some(head)) is Take,
        cut < left,
    ensures
        ({
            let now = spec_frame_step(
                reader,
                cut,
                if cut >= 37 {
                    Some(head)
                } else {
                    None
                },
            );
            &&& cut == 0 ==> now == StepModel::End(LogEnd::NotClosed)
            &&& 0 < cut < 37 + head.len ==> now == StepModel::End(LogEnd::CutShort)
            &&& cut >= 37 + head.len ==> now == spec_frame_step(reader, left, Some(head))
        }),
{
}

/// LE-5. Over a whole run. The frames that were read are numbered 0, 1, 2 and
/// so on without a gap; every one before the newest holds records; the file
/// counts as closed exactly when the newest is a last one, so one that was read
/// through without a last frame never does; and after a last one nothing is
/// taken.
pub proof fn lemma_le5_a_run_is_in_order_and_ends_once(asked: Seq<Asked>)
    requires
        spec_run(asked) is Some,
    ensures
        ({
            let reader = spec_run(asked)->0;
            &&& reader.next == asked.len()
            &&& forall|i: int|
                0 <= i < asked.len() ==> (#[trigger] asked[i]).head is Some && asked[i].head->0.seq
                    == i
            &&& forall|i: int| 0 <= i < asked.len() - 1 ==> (#[trigger] asked[i]).head->0.kind == 1
            &&& forall|left: u64, head: Option<FrameHead>| #[trigger]
                spec_frame_step(reader, left, head) == StepModel::End(LogEnd::Closed) <==> left == 0
                    && asked.len() > 0 && asked.last().head->0.kind == 2
            &&& asked.len() > 0 && asked.last().head->0.kind == 2 ==> forall|
                left: u64,
                head: Option<FrameHead>,
            |
                !(#[trigger] spec_frame_step(reader, left, head) is Take)
        }),
    decreases asked.len(),
{
}

/// LE-6. What a run does with its file, in values.
pub proof fn lemma_le6_each_step_in_values()
    ensures
// The setting, the key, an open file.

        spec_log_file_step(true, true, true) == LogFileStep::Write,
        spec_log_file_step(true, true, false) == LogFileStep::Begin,
        spec_log_file_step(true, false, true) == LogFileStep::Close,
        spec_log_file_step(true, false, false) == LogFileStep::Hold,
        spec_log_file_step(false, true, true) == LogFileStep::Close,
        spec_log_file_step(false, true, false) == LogFileStep::Nothing,
        spec_log_file_step(false, false, true) == LogFileStep::Close,
        spec_log_file_step(false, false, false) == LogFileStep::Nothing,
{
}

/// LE-6. Asking again leads somewhere: once a file was begun or closed, the
/// next answer is neither, and each other answer stands until something
/// changes.
pub proof fn lemma_le6_asking_again_comes_to_rest(to_file: bool, key: bool, open: bool)
    ensures
        ({
            let step = spec_log_file_step(to_file, key, open);
            let next = spec_log_file_step(to_file, key, spec_open_after(step, open));
            &&& next != LogFileStep::Begin
            &&& next != LogFileStep::Close
            &&& step == LogFileStep::Begin ==> next == LogFileStep::Write
            &&& step != LogFileStep::Begin && step != LogFileStep::Close ==> next == step
        }),
{
}

/// LE-7, LE-8. The two limits in values: 8 MiB, a byte below and none; and 0,
/// 10, 11 and 25 files. Once the files were deleted, none is left to delete.
pub proof fn lemma_le8_limits_in_values(there_are: nat)
    ensures
        !spec_file_is_full(0),
        !spec_file_is_full(8_388_607),
        spec_file_is_full(8_388_608),
        spec_file_is_full(u64::MAX),
        spec_files_to_delete(0) == 0,
        spec_files_to_delete(10) == 0,
        spec_files_to_delete(11) == 1,
        spec_files_to_delete(25) == 15,
        spec_files_to_delete(there_are) <= there_are,
        spec_files_to_delete((there_are - spec_files_to_delete(there_are)) as nat) == 0,
{
}

} // verus!
