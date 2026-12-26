// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An MP3 file: frames one behind another, each with a header of four bytes
//! that gives its length. Everything else in the file is no sound.

use kyubi_core::attachment::FindingKind;

use super::{Cleaned, be32, tags_at_end, tags_at_start};

pub(super) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let sound = &bytes[..tags_at_end(bytes)];
    let start = tags_at_start(bytes);
    // A frame right at the beginning needs no second one behind it.
    let first = match frame(sound, start) {
        Some(_) => start,
        None => next_run(sound, start)?,
    };
    let mut end = run_end(sound, first);
    let mut unread = false;
    // A gap with sound behind it: which side is the file's is not known, so
    // both stay.
    while let Some(again) = next_run(sound, end) {
        unread = true;
        end = run_end(sound, again);
    }
    let mut out = Cleaned::of(&sound[first..end]);
    if out.bytes.len() < bytes.len() {
        out.add(FindingKind::Embedded);
    }
    if unread {
        out.add(FindingKind::Unknown);
    }
    Some(out)
}

/// Where the next frames begin, from `from` on: two in a row of one kind, or
/// one that ends the file.
fn next_run(sound: &[u8], from: usize) -> Option<usize> {
    (from..sound.len()).find(|at| {
        frame(sound, *at).is_some_and(|(kind, to)| {
            to == sound.len() || frame(sound, to).is_some_and(|(next, _)| next == kind)
        })
    })
}

/// Where the frames that begin at `at` stop.
fn run_end(sound: &[u8], mut at: usize) -> usize {
    let first = frame(sound, at).map(|(kind, _)| kind);
    while let Some((kind, to)) = frame(sound, at)
        && Some(kind) == first
    {
        at = to;
    }
    at
}

/// The frame at `at`, where a whole one stands there: what all frames of a
/// file share (its version, layer and sample rate), and where it ends.
fn frame(sound: &[u8], at: usize) -> Option<(u32, usize)> {
    let head = be32(sound, at)?;
    if head >> 21 != 0x7ff {
        return None;
    }
    let field = |shift: u32, mask: u32| usize::try_from((head >> shift) & mask).ok();
    // 0 is version 2.5, 2 is version 2, 3 is version 1; 1 is none.
    let version = field(19, 3).filter(|v| *v != 1)?;
    // 1 is layer III, which is what an MP3 file holds.
    field(17, 3).filter(|layer| *layer == 1)?;
    let rate = *[44_100, 48_000, 32_000].get(field(10, 3)?)?;
    let rate = match version {
        3 => rate,
        2 => rate / 2,
        _ => rate / 4,
    };
    let kbits: [usize; 15] = if version == 3 {
        [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ]
    } else {
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]
    };
    // 0 leaves the length unsaid, which no walk can follow.
    let kbit = kbits.get(field(12, 15)?).copied().filter(|k| *k > 0)?;
    let per = if version == 3 { 144_000 } else { 72_000 };
    let to = at + per * kbit / rate + field(9, 1)?;
    (to <= sound.len()).then_some((head & 0xfffe_0c00, to))
}
