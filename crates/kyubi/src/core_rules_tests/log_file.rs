// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading and writing log files (D74, D635; the format `KYL1` of
//! [the plan, 6.1](../../../../docs/plans/on-device-data-security.md); LE-1 to
//! LE-10). The files are made and taken apart here byte by byte. Their seal
//! is a stand-in: a hash over all that the format's seal covers, and the
//! frame's nonce with it.

use kyubi_core::log_file::{
    FrameHead, FrameRefusal, FrameStep, LogEnd, LogFileKind, LogFileStep, LogReader, file_is_full,
    files_to_delete, log_file_kind, log_file_step,
};

use super::{BOTH, Draw};

/// The sizes of the format's table.
const HEADER: usize = 40;
const HEAD: usize = 37;
const TAG: usize = 16;
const LONGEST: u32 = 1_048_576;

const DATA: u8 = 1;
const LAST: u8 = 2;

/// The tag over the header, the frame's head and its text.
fn seal(header: &[u8], head: &[u8], text: &[u8]) -> [u8; TAG] {
    let mut hash = blake3::Hasher::new();
    hash.update(header).update(head).update(text);
    let mut tag = [0; TAG];
    tag.copy_from_slice(&hash.finalize().as_bytes()[..TAG]);
    tag
}

/// A log file in its parts.
#[derive(Clone)]
struct File {
    header: Vec<u8>,
    frames: Vec<Vec<u8>>,
    /// What each frame says.
    texts: Vec<Vec<u8>>,
    /// Whether the last frame is of the kind that ends a file.
    closed: bool,
}

impl File {
    fn drawn(draw: &mut Draw, frames: usize, closed: bool) -> Self {
        let mut header = b"KYL1\x01\x01\0\0".to_vec();
        header.resize_with(HEADER, || draw.byte());
        let mut file = Self {
            header,
            frames: Vec::new(),
            texts: Vec::new(),
            closed: closed && frames > 0,
        };
        for number in 0..frames {
            let len = draw.of(&[0, 0, 1, 7, 40]);
            let text: Vec<u8> = (0..len).map(|_| draw.byte()).collect();
            let last = file.closed && number + 1 == frames;
            let sealed = u32::try_from(text.len() + TAG).expect("a short frame");
            let mut frame = vec![if last { LAST } else { DATA }];
            frame.extend(sealed.to_le_bytes());
            frame.extend(u64::try_from(number).expect("a number").to_le_bytes());
            frame.resize_with(HEAD, || draw.byte());
            let tag = seal(&file.header, &frame, &text);
            frame.extend(&text);
            frame.extend(tag);
            file.frames.push(frame);
            file.texts.push(text);
        }
        file
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.header.clone();
        bytes.extend(self.frames.concat());
        bytes
    }

    /// How a file ends that holds the first `frames` of these and no more.
    fn end_after(&self, frames: usize) -> LogEnd {
        if self.closed && frames == self.frames.len() {
            LogEnd::Closed
        } else {
            LogEnd::NotClosed
        }
    }
}

/// How the reading of a file came to its end.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    End(LogEnd),
    Refused(FrameRefusal),
    /// A frame was there whose seal does not open.
    Damaged,
}

fn whole<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes.try_into().expect("as many bytes")
}

/// Reads `file` as `kyubi logs` does, round by round. Gives what the frames
/// said that opened, and why it stopped.
fn read(file: &[u8]) -> (Vec<Vec<u8>>, Stop) {
    let (header, mut rest) = file.split_at(HEADER);
    let mut reader = LogReader::start();
    let mut texts = Vec::new();
    loop {
        let left = u64::try_from(rest.len()).expect("a length");
        let head = rest.get(..HEAD);
        let ticket = match reader.frame(
            left,
            head.map(|head| FrameHead {
                kind: head[0],
                len: u32::from_le_bytes(whole(&head[1..5])),
                seq: u64::from_le_bytes(whole(&head[5..13])),
            }),
        ) {
            FrameStep::Take(ticket) => ticket,
            FrameStep::End(end) => return (texts, Stop::End(end)),
            FrameStep::Refuse(why) => return (texts, Stop::Refused(why)),
        };
        let end = HEAD + usize::try_from(ticket.bytes()).expect("a length");
        let head = head.expect("a frame is taken only with its head");
        let body = rest
            .get(HEAD..end)
            .expect("and only when all of it is there");
        let (text, tag) = body.split_at(body.len().checked_sub(TAG).expect("a tag"));
        if tag != seal(header, head, text) {
            return (texts, Stop::Damaged);
        }
        texts.push(text.to_vec());
        rest = &rest[end..];
        reader = ticket.opened();
    }
}

#[track_caller]
fn assert_read(bytes: &[u8], file: &File, frames: usize, stop: &Stop, case: &str) {
    let (texts, stopped) = read(bytes);
    assert_eq!(stopped, *stop, "{case}");
    assert!(
        texts == file.texts[..frames],
        "{case}: {} frames read, not {frames}",
        texts.len()
    );
}

/// Files of up to six frames, closed and not.
fn files(seed: u64) -> (Draw, Vec<File>) {
    let mut draw = Draw(seed);
    let mut files = Vec::new();
    for _ in 0..12 {
        for frames in 0..=6 {
            for closed in BOTH {
                files.push(File::drawn(&mut draw, frames, closed));
            }
        }
    }
    (draw, files)
}

#[test]
fn le5_a_whole_file_is_read_back() {
    let (mut draw, mut files) = files(1);
    // One long enough that a number takes more than one byte.
    files.push(File::drawn(&mut draw, 700, true));
    for file in files {
        let all = file.frames.len();
        let stop = Stop::End(file.end_after(all));
        assert_read(&file.bytes(), &file, all, &stop, "whole");
    }
}

/// A file cut short is read up to the cut, and never called damaged.
#[test]
fn le4_a_file_cut_at_every_byte() {
    for file in files(2).1 {
        let bytes = file.bytes();
        // Where each frame ends, the header's end first.
        let mut ends = vec![HEADER];
        for frame in &file.frames {
            ends.push(ends.last().expect("one") + frame.len());
        }
        for cut in HEADER..=bytes.len() {
            let frames = ends.iter().filter(|end| **end <= cut).count() - 1;
            let stop = Stop::End(if ends.contains(&cut) {
                file.end_after(frames)
            } else {
                LogEnd::CutShort
            });
            let case = format!("cut at {cut} of {}", bytes.len());
            assert_read(&bytes[..cut], &file, frames, &stop, &case);
        }
    }
}

/// What a frame with a changed head has to come to, by the format: `kind`,
/// `len` and `seq` as the head says them now, `number` the one that is next
/// and `left` the bytes from the frame's start to the file's end.
fn stop_at(kind: u8, len: u32, seq: u64, number: u64, left: usize) -> Stop {
    if kind != DATA && kind != LAST {
        Stop::Refused(FrameRefusal::Kind)
    } else if seq != number {
        Stop::Refused(FrameRefusal::Number)
    } else if !(16..=LONGEST).contains(&len) {
        Stop::Refused(FrameRefusal::Length)
    } else if left - HEAD < usize::try_from(len).expect("a length") {
        Stop::End(LogEnd::CutShort)
    } else {
        Stop::Damaged
    }
}

/// One byte of one head changed: the frames before are read, and neither that
/// one nor any after it.
#[test]
fn le3_a_byte_of_a_head_changed() {
    let (mut draw, files) = files(3);
    let mut stops = [0; 5];
    for file in files {
        let mut start = HEADER;
        for (number, frame) in file.frames.iter().enumerate() {
            for at in 0..HEAD {
                for to in [
                    0,
                    1,
                    2,
                    3,
                    frame[at] ^ 1,
                    frame[at] ^ 0x80,
                    draw.byte(),
                    0xFF,
                ] {
                    if to == frame[at] {
                        continue;
                    }
                    let mut bytes = file.bytes();
                    bytes[start + at] = to;
                    let head = &bytes[start..start + HEAD];
                    let stop = stop_at(
                        head[0],
                        u32::from_le_bytes(whole(&head[1..5])),
                        u64::from_le_bytes(whole(&head[5..13])),
                        u64::try_from(number).expect("a number"),
                        bytes.len() - start,
                    );
                    stops[match stop {
                        Stop::Refused(FrameRefusal::Kind) => 0,
                        Stop::Refused(FrameRefusal::Number) => 1,
                        Stop::Refused(FrameRefusal::Length) => 2,
                        Stop::End(_) => 3,
                        Stop::Damaged | Stop::Refused(FrameRefusal::AfterTheLast) => 4,
                    }] += 1;
                    let case = format!("byte {at} of head {number} is {to}");
                    assert_read(&bytes, &file, number, &stop, &case);
                }
            }
            start += frame.len();
        }
    }
    assert!(stops.iter().all(|n| *n > 50), "{stops:?}");
}

#[test]
fn le3_two_frames_swapped() {
    for file in files(4).1 {
        for first in 0..file.frames.len() {
            for second in first + 1..file.frames.len() {
                let mut swapped = file.clone();
                swapped.frames.swap(first, second);
                let case = format!("{first} and {second} swapped");
                let stop = Stop::Refused(FrameRefusal::Number);
                assert_read(&swapped.bytes(), &file, first, &stop, &case);
            }
        }
    }
}

#[test]
fn le3_a_frame_left_out_or_doubled() {
    for file in files(5).1 {
        let all = file.frames.len();
        for number in 0..all {
            let mut without = file.clone();
            without.frames.remove(number);
            // Without its newest frame a file looks like one that was cut there.
            let stop = if number + 1 == all {
                Stop::End(LogEnd::NotClosed)
            } else {
                Stop::Refused(FrameRefusal::Number)
            };
            let case = format!("without {number} of {all}");
            assert_read(&without.bytes(), &file, number, &stop, &case);

            let mut doubled = file.clone();
            doubled.frames.insert(number, file.frames[number].clone());
            let stop = Stop::Refused(if file.closed && number + 1 == all {
                FrameRefusal::AfterTheLast
            } else {
                FrameRefusal::Number
            });
            let case = format!("{number} of {all} twice");
            assert_read(&doubled.bytes(), &file, number + 1, &stop, &case);
        }
    }
}

/// Anything behind the last frame is refused, however little. Behind a file
/// that was not closed, less than a head is a cut, and zeros are no frame.
#[test]
fn le1_something_behind_the_last_frame() {
    let (mut draw, files) = files(6);
    for file in files {
        let all = file.frames.len();
        for more in [1, 2, HEAD - 1, HEAD, HEAD + 1, HEAD + TAG, 200] {
            for zeros in BOTH {
                let mut bytes = file.bytes();
                bytes.extend((0..more).map(|_| if zeros { 0 } else { draw.byte() }));
                let stop = if file.closed {
                    Stop::Refused(FrameRefusal::AfterTheLast)
                } else if more < HEAD {
                    Stop::End(LogEnd::CutShort)
                } else if zeros {
                    Stop::Refused(FrameRefusal::Kind)
                } else {
                    continue;
                };
                let case = format!("{more} bytes behind, zeros {zeros}");
                assert_read(&bytes, &file, all, &stop, &case);
            }
        }
        // A frame that would be next, behind one that ended the file.
        if file.closed {
            let mut longer = file.clone();
            let mut frame = file.frames[all - 1].clone();
            frame[5..13].copy_from_slice(&u64::try_from(all).expect("a number").to_le_bytes());
            longer.frames.push(frame);
            let stop = Stop::Refused(FrameRefusal::AfterTheLast);
            assert_read(&longer.bytes(), &file, all, &stop, "one more frame");
        }
    }
}

/// The first frame of a file, by its head and what is left of the file: the
/// limits of a length, and which fault is named of several, also where the
/// file ends inside the frame.
#[test]
fn le2_to_le4_a_head_and_what_is_left() {
    let kinds = [0, 1, 2, 3, 255];
    let lens = [0, 15, 16, 17, LONGEST - 1, LONGEST, LONGEST + 1, u32::MAX];
    let seqs = [0, 1, 256, u64::MAX];
    let head_len = u64::try_from(HEAD).expect("a length");
    for kind in kinds {
        for len in lens {
            for seq in seqs {
                let head = FrameHead { kind, len, seq };
                let end = head_len + u64::from(len);
                for left in [0, 1, 36, 37, 38, end - 1, end, end + 1, u64::MAX] {
                    let case = format!("{head:?}, {left} left");
                    let step = LogReader::start().frame(left, Some(head));
                    let expected = if left == 0 {
                        Stop::End(LogEnd::NotClosed)
                    } else if left < head_len {
                        Stop::End(LogEnd::CutShort)
                    } else if ![DATA, LAST].contains(&kind) {
                        Stop::Refused(FrameRefusal::Kind)
                    } else if seq != 0 {
                        Stop::Refused(FrameRefusal::Number)
                    } else if !(16..=LONGEST).contains(&len) {
                        Stop::Refused(FrameRefusal::Length)
                    } else if left < end {
                        Stop::End(LogEnd::CutShort)
                    } else {
                        let FrameStep::Take(ticket) = step else {
                            panic!("not taken: {case}");
                        };
                        assert_eq!(ticket.bytes(), len, "{case}");
                        // Over now, and closed exactly by the last kind.
                        let FrameStep::End(over) = ticket.opened().frame(0, None) else {
                            panic!("not over: {case}");
                        };
                        assert_eq!(over == LogEnd::Closed, kind == LAST, "{case}");
                        assert_eq!(over == LogEnd::NotClosed, kind == DATA, "{case}");
                        continue;
                    };
                    let got = match step {
                        FrameStep::Take(_) => panic!("taken: {case}"),
                        FrameStep::End(end) => Stop::End(end),
                        FrameStep::Refuse(why) => Stop::Refused(why),
                    };
                    assert_eq!(got, expected, "{case}");
                }
            }
        }
    }
    // A head that was not read although there is room for one.
    for left in [1, 36, 37, 1_000, u64::MAX] {
        let step = LogReader::start().frame(left, None);
        assert!(
            matches!(step, FrameStep::End(LogEnd::CutShort)),
            "{left} left and no head: {step:?}"
        );
    }
}

/// D74 and D635 of a run: it writes while the setting wants a file and the
/// key is there, waits without the key, and once it ends only closes.
fn step_by_the_design([to_file, key, open, ending]: [bool; 4]) -> LogFileStep {
    match (ending, open, to_file, key) {
        (true, true, _, _) | (false, true, false, _) | (false, true, _, false) => {
            LogFileStep::Close
        }
        (true, false, _, _) | (false, false, false, _) => LogFileStep::Nothing,
        (false, true, true, true) => LogFileStep::Write,
        (false, false, true, true) => LogFileStep::Begin,
        (false, false, true, false) => LogFileStep::Hold,
    }
}

#[test]
fn le6_the_writers_sixteen_cases() {
    for to_file in BOTH {
        for key in BOTH {
            for open in BOTH {
                for ending in BOTH {
                    assert_eq!(
                        log_file_step(to_file, key, open, ending),
                        step_by_the_design([to_file, key, open, ending]),
                        "to a file {to_file}, key {key}, open {open}, ending {ending}"
                    );
                }
            }
        }
    }
}

/// Runs in which the setting and the key come and go, records come in, and
/// the run ends at some moment. The writer asks again after `Begin` and
/// `Close`, as the log thread does.
#[test]
fn le6_an_ended_run_begins_no_file() {
    let mut draw = Draw(7);
    let (mut begun, mut written, mut dropped) = (0, 0, 0);
    for _ in 0..5_000 {
        let (mut to_file, mut key, mut open) = (false, false, false);
        let mut waiting = 0_u32;
        let ends_at = draw.below(40);
        for now in 0..45 {
            let ending = now >= ends_at;
            match draw.below(4) {
                0 => to_file = !to_file,
                1 => key = !key,
                _ => waiting += 1,
            }
            let mut asked = 0;
            loop {
                asked += 1;
                assert!(asked <= 3, "the writer does not come to rest");
                match log_file_step(to_file, key, open, ending) {
                    LogFileStep::Write => {
                        assert!(to_file && key && open && !ending, "written unasked");
                        written += waiting;
                        waiting = 0;
                        break;
                    }
                    LogFileStep::Begin => {
                        assert!(to_file && key && !ending, "begun unasked");
                        assert!(!open, "two files at once");
                        open = true;
                        begun += 1;
                    }
                    LogFileStep::Close => {
                        assert!(open, "nothing to close");
                        open = false;
                    }
                    LogFileStep::Hold => {
                        assert!(to_file && !key && !ending, "held for nothing");
                        break;
                    }
                    LogFileStep::Nothing => {
                        assert!(ending || !to_file, "records dropped");
                        dropped += waiting;
                        waiting = 0;
                        break;
                    }
                }
            }
            assert_eq!(open, to_file && key && !ending, "open when it should be");
        }
    }
    assert!(
        begun > 1_000 && written > 1_000 && dropped > 1_000,
        "{begun} begun, {written} written, {dropped} dropped"
    );
}

/// LE-7: 8 MiB, counted in bytes.
#[test]
fn le7_a_file_is_full_at_8_mib() {
    for (written, full) in [
        (0, false),
        (40, false),
        (8_388_607, false),
        (8_388_608, true),
        (8_388_609, true),
        (u64::MAX, true),
    ] {
        assert_eq!(file_is_full(written), full, "{written} bytes");
    }
}

/// D635: "the newest ten are kept".
#[test]
fn le8_the_newest_ten_are_kept() {
    for there_are in 0..40 {
        let mut files: Vec<usize> = (0..there_are).collect();
        files.drain(..files_to_delete(there_are));
        let newest: Vec<usize> = (0..there_are).rev().take(10).rev().collect();
        assert_eq!(files, newest, "{there_are} files");
    }
    assert_eq!(files_to_delete(usize::MAX), usize::MAX - 10);
}

/// D635, "What a file is", with the standard library's `starts_with`: a log
/// of this version, one that kyubi does not know, or plain text.
fn kind_by_the_design(start: &[u8]) -> LogFileKind {
    let magic = b"KYL1";
    if start.starts_with(b"KYL1\x01\x01\x00\x00") && start.len() >= HEADER {
        LogFileKind::Known
    } else if start.starts_with(magic) || (!start.is_empty() && magic.starts_with(start)) {
        LogFileKind::Unknown
    } else {
        LogFileKind::Plain
    }
}

#[test]
fn le10_a_header_cut_and_changed() {
    let mut draw = Draw(8);
    let file = File::drawn(&mut draw, 3, true);
    let bytes = file.bytes();
    for cut in 0..=bytes.len() {
        let expected = match cut {
            0 => LogFileKind::Plain,
            1..40 => LogFileKind::Unknown,
            _ => LogFileKind::Known,
        };
        assert_eq!(log_file_kind(&bytes[..cut]), expected, "cut at {cut}");
    }
    for at in 0..HEADER {
        for to in 0..=u8::MAX {
            let mut header = file.header.clone();
            header[at] = to;
            let expected = match at {
                _ if to == file.header[at] => LogFileKind::Known,
                0..4 => LogFileKind::Plain,
                4..8 => LogFileKind::Unknown,
                _ => LogFileKind::Known,
            };
            assert_eq!(log_file_kind(&header), expected, "byte {at} is {to}");
        }
    }
}

#[test]
fn le10_text_and_random_bytes() {
    let line = br#"{"at":"2026-12-23T10:00:00Z","level":"INFO","event":"app.started"}"#;
    for cut in 0..=line.len() {
        assert_eq!(log_file_kind(&line[..cut]), LogFileKind::Plain);
    }
    let mut draw = Draw(9);
    let mut seen = [0; 3];
    for round in 0..200_000 {
        let mut start = Vec::new();
        if round % 2 == 0 {
            // As far into a right beginning as chance has it.
            let right = b"KYL1\x01\x01\x00\x00";
            start.extend(&right[..usize::try_from(draw.below(9)).expect("an index")]);
        }
        for _ in 0..draw.below(48) {
            start.push(if draw.one_in(2) {
                draw.of(b"KYL1\x01\x00{k")
            } else {
                draw.byte()
            });
        }
        let kind = log_file_kind(&start);
        assert_eq!(kind, kind_by_the_design(&start), "{start:?}");
        seen[match kind {
            LogFileKind::Plain => 0,
            LogFileKind::Known => 1,
            LogFileKind::Unknown => 2,
        }] += 1;
    }
    assert!(seen.iter().all(|n| *n > 500), "{seen:?}");
}
