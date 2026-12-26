// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A FLAC file ([RFC 9639](https://www.rfc-editor.org/rfc/rfc9639)): `fLaC`,
//! metadata blocks, then frames to the end.

use kyubi_core::attachment::{FindingKind, Verdict, flac_verdict};

use super::{Cleaned, be32, tags_at_end, tags_at_start};

/// The longest a frame can be, and more: a block of 65,535 samples in eight
/// channels of 32 bits is 2 MiB.
const FRAME: usize = 1 << 21;

pub(super) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let start = tags_at_start(bytes);
    let end = tags_at_end(bytes);
    let mut at = start.checked_add(4)?;
    if bytes.get(start..at)? != b"fLaC" {
        return None;
    }
    let mut out = Cleaned {
        bytes: b"fLaC".to_vec(),
        found: Vec::new(),
    };
    if start > 0 || end < bytes.len() {
        out.add(FindingKind::Embedded);
    }
    let mut seen = Vec::new();
    let mut last_kept = None;
    loop {
        let head = be32(bytes, at)?;
        let [flags, _, _, _] = head.to_be_bytes();
        let kind = flags & 0x7f;
        let to = at + 4 + usize::try_from(head & 0x00ff_ffff).ok()?;
        let block = bytes.get(at..to).filter(|_| to <= end)?;
        match flac_verdict(kind, seen.contains(&kind)) {
            Verdict::Keep => {
                seen.push(kind);
                last_kept = Some(out.bytes.len());
                out.bytes.push(kind);
                out.bytes.extend_from_slice(&block[1..]);
            }
            Verdict::Drop | Verdict::End => out.add(FindingKind::Embedded),
        }
        at = to;
        if flags & 0x80 != 0 {
            break;
        }
    }
    // The first bit of a block says that it is the last.
    out.bytes[last_kept?] |= 0x80;
    let frames = &bytes[at..end];
    if !are_frames(frames) {
        out.add(FindingKind::Unknown);
    }
    out.bytes.extend_from_slice(frames);
    Some(out)
}

/// Whether the bytes are frames from the first to the last. A frame ends with
/// a checksum over all of it, so the checksum that runs along is 0 again where
/// the next one begins, and any byte that belongs to no frame changes that,
/// but for a 0, which says nothing.
fn are_frames(frames: &[u8]) -> bool {
    let mut sum = 0_u16;
    let mut began = None;
    for (at, byte) in frames.iter().enumerate() {
        if sum == 0 && *byte == 0xff && begins_a_frame(&frames[at..]) {
            began = Some(at);
        }
        if began.is_none_or(|began| at - began > FRAME) {
            return false;
        }
        sum = (sum << 8) ^ CRC16[usize::from(sum.to_be_bytes()[0] ^ byte)];
    }
    sum == 0
}

/// Whether a frame's header stands here, by its sync code and its checksum.
fn begins_a_frame(rest: &[u8]) -> bool {
    let [0xff, 0xf8 | 0xf9, sizes, _, number, ..] = *rest else {
        return false;
    };
    // The frame's number is coded like UTF-8, in up to seven bytes.
    let number = match number.leading_ones() {
        0 => 1,
        n @ 2..=7 => usize::try_from(n).unwrap_or(7),
        _ => return false,
    };
    let block_size = match sizes >> 4 {
        6 => 1,
        7 => 2,
        _ => 0,
    };
    let rate = match sizes & 0x0f {
        12 => 1,
        13 | 14 => 2,
        _ => 0,
    };
    rest.get(..=4 + number + block_size + rate)
        .is_some_and(|header| crc8(header) == 0)
}

fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, b| {
        (0..8).fold(crc ^ b, |c: u8, _| {
            if c & 0x80 == 0 {
                c << 1
            } else {
                (c << 1) ^ 0x07
            }
        })
    })
}

/// The checksum of each byte alone, by RFC 9639's polynomial for a frame.
const CRC16: [u16; 256] = {
    let mut table = [0; 256];
    let mut at = 0;
    while at < 256 {
        // Each number below 256 fits.
        #[expect(clippy::cast_possible_truncation, reason = "at is below 256")]
        let mut sum = (at as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            sum = if sum & 0x8000 == 0 {
                sum << 1
            } else {
                (sum << 1) ^ 0x8005
            };
            bit += 1;
        }
        table[at] = sum;
        at += 1;
    }
    table
};
