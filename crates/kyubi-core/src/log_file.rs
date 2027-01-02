// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted log files: what a log file is by its first bytes, which frame of a
//! `KYL1` file is read next and when the file is over, what a run does with its
//! file, when a file is full and which old ones go (D74, D635).
//!
//! Component 137 of [verification.md](../../../docs/verification.md), "Log
//! files", properties LE-1 to LE-10. The shell reads and writes the bytes and
//! seals and opens each frame; it asks:
//!
//! - [`log_file_kind`] of a file it is to show, with the file's first bytes;
//! - [`LogReader::frame`] at each place where a frame would start, with the
//!   bytes that are left and the frame's head. The answer
//!   [`FrameStep::Take`] holds the reader until the shell has opened the
//!   frame's seal, so nothing after a frame that did not open can be read;
//! - [`log_file_step`] whenever it has records to write, the setting or the key
//!   changed, or the run is ending;
//! - [`file_is_full`] after each frame it wrote, and [`files_to_delete`] once
//!   it has begun a file.
//!
//! No key, no record and no file name comes here.
use vstd::prelude::*;

verus! {

/// The bytes of a file's header: its mark, then 32 that are random.
pub const LOG_HEADER_BYTES: usize = 40;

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

/// LE-6. What a run does with its log file. While it is ending it only closes
/// an open file. Before that it writes only where the setting wants a file and
/// the key is there, into the open file or a new one; it closes an open file
/// where either is missing; and without a file it keeps the records where the
/// setting wants them.
pub closed spec fn spec_log_file_step(
    to_file: bool,
    key: bool,
    open: bool,
    ending: bool,
) -> LogFileStep {
    match (to_file && key && !ending, open) {
        (true, true) => LogFileStep::Write,
        (true, false) => LogFileStep::Begin,
        (false, true) => LogFileStep::Close,
        (false, false) => if to_file && !ending {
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

/// LE-6. One time that the shell asks what to do with the file, but for whether
/// one is open, which follows from what it did before.
pub ghost struct RunAsked {
    /// The setting then.
    pub to_file: bool,
    /// Whether the key is there then.
    pub key: bool,
    /// Whether the run is ending then.
    pub ending: bool,
}

/// LE-6. Whether a file is open once each step of a run was carried out, one
/// after another, where `open` says whether one was at first.
pub open spec fn spec_open_through(open: bool, asked: Seq<RunAsked>) -> bool
    decreases asked.len(),
{
    if asked.len() == 0 {
        open
    } else {
        let now = asked.last();
        let before = spec_open_through(open, asked.drop_last());
        spec_open_after(spec_log_file_step(now.to_file, now.key, before, now.ending), before)
    }
}

/// LE-10. The four letters that every version of the format begins with.
pub open spec fn spec_log_letters() -> Seq<u8> {
    seq![0x4bu8, 0x59u8, 0x4cu8, 0x31u8]
}

/// LE-10. The mark of the version and mode that kyubi writes and reads: the
/// letters, 1, 1 and two zeros.
pub open spec fn spec_log_mark() -> Seq<u8> {
    spec_log_letters() + seq![1u8, 1u8, 0u8, 0u8]
}

/// LE-10. What a log file is by its first bytes: one that kyubi reads where a
/// whole header is there and begins with the mark; another of the format where
/// its bytes agree with the letters as far as either goes; and plain text else,
/// as where there is no byte.
pub closed spec fn spec_log_file_kind(start: Seq<u8>) -> LogFileKind {
    if start.len() >= LOG_HEADER_BYTES && spec_log_mark().is_prefix_of(start) {
        LogFileKind::Known
    } else if start.len() > 0 && (spec_log_letters().is_prefix_of(start) || start.is_prefix_of(
        spec_log_letters(),
    )) {
        LogFileKind::Unknown
    } else {
        LogFileKind::Plain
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

/// What a log file is, by its first bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogFileKind {
    /// Lines of text, not sealed.
    Plain,
    /// An encrypted log of the version this kyubi reads, its header whole.
    Known,
    /// An encrypted log that this kyubi does not read: of another version or
    /// mode, or cut inside its header.
    Unknown,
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
        if left == 0 {
            return FrameStep::End(
                if self.closed {
                    LogEnd::Closed
                } else {
                    LogEnd::NotClosed
                },
            );
        }
        if self.closed {
            return FrameStep::Refuse(FrameRefusal::AfterTheLast);
        }
        let Some(head) = head else {
            return FrameStep::End(LogEnd::CutShort);
        };
        if left < FRAME_HEAD_BYTES {
            return FrameStep::End(LogEnd::CutShort);
        }
        if head.kind != FRAME_DATA && head.kind != FRAME_LAST {
            return FrameStep::Refuse(FrameRefusal::Kind);
        }
        if head.seq != self.next || head.seq == u64::MAX {
            return FrameStep::Refuse(FrameRefusal::Number);
        }
        if head.len < FRAME_TAG_BYTES || head.len > LONGEST_FRAME_BYTES {
            return FrameStep::Refuse(FrameRefusal::Length);
        }
        if left - FRAME_HEAD_BYTES < u64::from(head.len) {
            return FrameStep::End(LogEnd::CutShort);
        }
        FrameStep::Take(FrameTicket { seq: head.seq, len: head.len, last: head.kind == FRAME_LAST })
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
        proof {
            use_type_invariant(&self);
        }
        LogReader { next: self.seq + 1, closed: self.last }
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
/// `advanced.logs.to_file` as it is in force, `key` whether the shell has the
/// key that log files are sealed with, `open` whether a file of this run is
/// open, and `ending` whether the run is ending; once it is, it stays so. After
/// `Begin` and `Close` the shell asks again.
///
/// LE-6: a run that is ending closes an open file and does nothing else, so
/// that what comes in late begins no second file. Before that it writes or
/// begins a file only where the setting wants one and the key is there; closes
/// an open one where either is gone; and keeps the records in memory where the
/// setting wants them, there is no key and no file. LE-9: no precondition,
/// never panics.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the setting, the key, the file or the run"
)]
pub fn log_file_step(to_file: bool, key: bool, open: bool, ending: bool) -> (r: LogFileStep)
    ensures
        r == spec_log_file_step(to_file, key, open, ending),
        // LE-6. Each answer, over the arguments.
        r == LogFileStep::Write <==> !ending && to_file && key && open,
        r == LogFileStep::Begin <==> !ending && to_file && key && !open,
        r == LogFileStep::Close <==> open && (ending || !to_file || !key),
        r == LogFileStep::Hold <==> !ending && to_file && !key && !open,
        r == LogFileStep::Nothing <==> !open && (ending || !to_file),
{
    let wanted = to_file && !ending;
    match (wanted && key, open) {
        (true, true) => LogFileStep::Write,
        (true, false) => LogFileStep::Begin,
        (false, true) => LogFileStep::Close,
        (false, false) => if wanted {
            LogFileStep::Hold
        } else {
            LogFileStep::Nothing
        },
    }
}

/// Says what a log file is, for the shell that is to show it. `start` is the
/// file's first bytes, [`LOG_HEADER_BYTES`] of them or all there are; more
/// change nothing.
///
/// LE-10: `Known` exactly where a whole header is there that begins with
/// `KYL1`, 1, 1 and two zeros; `Unknown` exactly where that is not so and the
/// bytes begin with `KYL1`, or are the beginning of it and at least one; and
/// `Plain` for every other start, an empty one among them. LE-9: no
/// precondition, never panics.
pub fn log_file_kind(start: &[u8]) -> (r: LogFileKind)
    ensures
        r == spec_log_file_kind(start@),
        // LE-10. Byte by byte: 75, 89, 76, 49 are `KYL1`.
        r == LogFileKind::Known <==> start@.len() >= 40 && start@[0] == 75 && start@[1] == 89
            && start@[2] == 76 && start@[3] == 49 && start@[4] == 1 && start@[5] == 1 && start@[6]
            == 0 && start@[7] == 0,
        r == LogFileKind::Plain <==> {
            ||| start@.len() == 0
            ||| start@[0] != 75
            ||| start@.len() >= 2 && start@[1] != 89
            ||| start@.len() >= 3 && start@[2] != 76
            ||| start@.len() >= 4 && start@[3] != 49
        },
{
    let mark: [u8; 8] = [0x4b, 0x59, 0x4c, 0x31, 1, 1, 0, 0];
    let mut agree: usize = 0;
    while agree < mark.len() && agree < start.len() && start[agree] == mark[agree]
        invariant
            agree <= 8,
            agree <= start@.len(),
            mark@ == spec_log_mark(),
            forall|k: int| 0 <= k < agree ==> #[trigger] start@[k] == spec_log_mark()[k],
        ensures
            agree <= 8,
            agree <= start@.len(),
            forall|k: int| 0 <= k < agree ==> #[trigger] start@[k] == spec_log_mark()[k],
            agree < 8 && agree < start@.len() ==> start@[agree as int]
                != spec_log_mark()[agree as int],
        decreases 8 - agree,
    {
        agree += 1;
    }
    if agree == mark.len() && start.len() >= LOG_HEADER_BYTES {
        LogFileKind::Known
    } else if agree >= 4 || agree > 0 && agree == start.len() {
        LogFileKind::Unknown
    } else {
        LogFileKind::Plain
    }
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
    written >= FULL_FILE_BYTES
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
    there_are.saturating_sub(FILES_KEPT)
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

/// LE-5 for one run, with what the induction needs besides: each frame is of one
/// of the two kinds, and the reader's own flag says whether the newest is a last
/// one.
proof fn lemma_run_by_frame(asked: Seq<Asked>)
    requires
        spec_run(asked) is Some,
    ensures
        ({
            let reader = spec_run(asked)->0;
            &&& reader.next == asked.len()
            &&& reader.closed <==> asked.len() > 0 && asked.last().head->0.kind == FRAME_LAST
            &&& forall|i: int|
                0 <= i < asked.len() ==> (#[trigger] asked[i]).head is Some && asked[i].head->0.seq
                    == i && (asked[i].head->0.kind == FRAME_DATA || i == asked.len() - 1
                    && asked[i].head->0.kind == FRAME_LAST)
        }),
    decreases asked.len(),
{
    if asked.len() > 0 {
        let before = asked.drop_last();
        lemma_run_by_frame(before);
        assert forall|i: int| 0 <= i < asked.len() implies (#[trigger] asked[i]).head is Some
            && asked[i].head->0.seq == i && (asked[i].head->0.kind == FRAME_DATA || i == asked.len()
            - 1 && asked[i].head->0.kind == FRAME_LAST) by {
            assert(i < before.len() ==> before[i] == asked[i]);
        }
    }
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
    lemma_run_by_frame(asked);
}

/// LE-6. What a run does with its file, in values.
pub proof fn lemma_le6_each_step_in_values(to_file: bool, key: bool)
    ensures
// The setting, the key, an open file, and a run that is not ending.

        spec_log_file_step(true, true, true, false) == LogFileStep::Write,
        spec_log_file_step(true, true, false, false) == LogFileStep::Begin,
        spec_log_file_step(true, false, true, false) == LogFileStep::Close,
        spec_log_file_step(true, false, false, false) == LogFileStep::Hold,
        spec_log_file_step(false, true, true, false) == LogFileStep::Close,
        spec_log_file_step(false, true, false, false) == LogFileStep::Nothing,
        spec_log_file_step(false, false, true, false) == LogFileStep::Close,
        spec_log_file_step(false, false, false, false) == LogFileStep::Nothing,
        // One that is, whatever the setting and the key.
        spec_log_file_step(to_file, key, true, true) == LogFileStep::Close,
        spec_log_file_step(to_file, key, false, true) == LogFileStep::Nothing,
{
}

/// LE-6. Asking again leads somewhere: once a file was begun or closed, the
/// next answer is neither, and each other answer stands until something
/// changes.
pub proof fn lemma_le6_asking_again_comes_to_rest(
    to_file: bool,
    key: bool,
    open: bool,
    ending: bool,
)
    ensures
        ({
            let step = spec_log_file_step(to_file, key, open, ending);
            let next = spec_log_file_step(to_file, key, spec_open_after(step, open), ending);
            &&& next != LogFileStep::Begin
            &&& next != LogFileStep::Close
            &&& step == LogFileStep::Begin ==> next == LogFileStep::Write
            &&& step != LogFileStep::Begin && step != LogFileStep::Close ==> next == step
        }),
{
}

/// LE-6. Over the end of a run. From the first time the shell asks with the run
/// ending, however often it asks and however the setting and the key change
/// meanwhile, a file that was open is closed by the first step, and nothing is
/// done after it: no file is begun, written to, or closed twice, and no record
/// is kept.
pub proof fn lemma_le6_an_ending_run_begins_nothing(open: bool, asked: Seq<RunAsked>)
    requires
        forall|i: int| 0 <= i < asked.len() ==> (#[trigger] asked[i]).ending,
    ensures
        asked.len() > 0 ==> !spec_open_through(open, asked),
        forall|i: int|
            0 <= i < asked.len() ==> spec_log_file_step(
                (#[trigger] asked[i]).to_file,
                asked[i].key,
                spec_open_through(open, asked.take(i)),
                asked[i].ending,
            ) == if i == 0 && open {
                LogFileStep::Close
            } else {
                LogFileStep::Nothing
            },
    decreases asked.len(),
{
}

/// LE-10. The kind of a file byte by byte, for its first bytes in values.
proof fn lemma_kind_by_byte(start: Seq<u8>)
    ensures
        spec_log_file_kind(start) == LogFileKind::Known <==> start.len() >= 40 && start[0] == 75
            && start[1] == 89 && start[2] == 76 && start[3] == 49 && start[4] == 1 && start[5] == 1
            && start[6] == 0 && start[7] == 0,
        spec_log_file_kind(start) == LogFileKind::Plain <==> {
            ||| start.len() == 0
            ||| start[0] != 75
            ||| start.len() >= 2 && start[1] != 89
            ||| start.len() >= 3 && start[2] != 76
            ||| start.len() >= 4 && start[3] != 49
        },
{
    let letters = spec_log_letters();
    let mark = spec_log_mark();
    if start.len() >= 8 {
        let same = start.subrange(0, 8);
        assert(forall|i: int| 0 <= i < 8 ==> same[i] == #[trigger] start[i]);
        if start[0] == 75 && start[1] == 89 && start[2] == 76 && start[3] == 49 && start[4] == 1
            && start[5] == 1 && start[6] == 0 && start[7] == 0 {
            assert(mark =~= same);
        }
    }
    if start.len() >= 4 {
        let same = start.subrange(0, 4);
        assert(forall|i: int| 0 <= i < 4 ==> same[i] == #[trigger] start[i]);
        if start[0] == 75 && start[1] == 89 && start[2] == 76 && start[3] == 49 {
            assert(letters =~= same);
        }
    } else {
        let same = letters.subrange(0, start.len() as int);
        if start.len() > 0 && start[0] == 75 && (start.len() >= 2 ==> start[1] == 89) && (
        start.len() >= 3 ==> start[2] == 76) {
            assert(start =~= same);
        }
    }
}

/// LE-10. First bytes in values: a header with any 32 random bytes, and with a
/// frame behind it; the same cut anywhere, of another version or mode, and with
/// something in the two bytes that are zero; no byte; a line of JSON, whatever
/// follows its brace; and letters that are nearly the format's.
pub proof fn lemma_le10_first_bytes_in_values(random: Seq<u8>, more: Seq<u8>)
    requires
        random.len() == 32,
    ensures
        ({
            let header = seq![75u8, 89, 76, 49, 1, 1, 0, 0] + random;
            &&& spec_log_file_kind(header) == LogFileKind::Known
            &&& spec_log_file_kind(header + more) == LogFileKind::Known
            &&& forall|cut: int|
                0 < cut < 40 ==> spec_log_file_kind(#[trigger] header.take(cut))
                    == LogFileKind::Unknown
            &&& spec_log_file_kind(header.update(4, 2)) == LogFileKind::Unknown
            &&& spec_log_file_kind(header.update(5, 2)) == LogFileKind::Unknown
            &&& spec_log_file_kind(header.update(6, 1)) == LogFileKind::Unknown
            &&& spec_log_file_kind(header.update(7, 1)) == LogFileKind::Unknown
            &&& spec_log_file_kind(header.update(3, 50)) == LogFileKind::Plain
        }),
        spec_log_file_kind(Seq::empty()) == LogFileKind::Plain,
        spec_log_file_kind(seq![123u8] + more) == LogFileKind::Plain,
        spec_log_file_kind(seq![75u8]) == LogFileKind::Unknown,
        spec_log_file_kind(seq![75u8, 89, 76, 49]) == LogFileKind::Unknown,
        spec_log_file_kind(seq![75u8, 89, 76, 50]) == LogFileKind::Plain,
        spec_log_file_kind(seq![75u8, 10]) == LogFileKind::Plain,
        spec_log_file_kind(seq![107u8, 121, 108, 49]) == LogFileKind::Plain,
{
    let header = seq![75u8, 89, 76, 49, 1, 1, 0, 0] + random;
    lemma_kind_by_byte(header);
    lemma_kind_by_byte(header + more);
    assert forall|cut: int| 0 < cut < 40 implies spec_log_file_kind(#[trigger] header.take(cut))
        == LogFileKind::Unknown by {
        lemma_kind_by_byte(header.take(cut));
    }
    lemma_kind_by_byte(header.update(4, 2));
    lemma_kind_by_byte(header.update(5, 2));
    lemma_kind_by_byte(header.update(6, 1));
    lemma_kind_by_byte(header.update(7, 1));
    lemma_kind_by_byte(header.update(3, 50));
    lemma_kind_by_byte(Seq::empty());
    lemma_kind_by_byte(seq![123u8] + more);
    lemma_kind_by_byte(seq![75u8]);
    lemma_kind_by_byte(seq![75u8, 89, 76, 49]);
    lemma_kind_by_byte(seq![75u8, 89, 76, 50]);
    lemma_kind_by_byte(seq![75u8, 10]);
    lemma_kind_by_byte(seq![107u8, 121, 108, 49]);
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
