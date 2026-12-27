// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An M4A file: boxes of a length, a name and data, some of which hold boxes
//! again (ISO/IEC 14496-12).
//!
//! The file holds the places of its samples counted from its beginning, so
//! nothing in it may move. A box that goes becomes an empty `free` box of the
//! same length, which says that there is nothing.

use std::ops::Range;

use kyubi_core::attachment::{
    BoxVerdict, FindingKind, box_verdict, entry_verdict, flac_in_box_verdict, format_known,
    hidden_sound, other_track, unnamed_bytes,
};

use super::{Cleaned, be32};

/// How deep boxes may lie in each other. A sound's lie seven deep.
const DEPTH: usize = 16;

/// `und`, the code for a language that is not said.
const NO_LANGUAGE: [u8; 2] = [0x55, 0xc4];

/// A box: its name, all of it, and its data.
struct Boxed {
    code: u32,
    whole: Range<usize>,
    data: Range<usize>,
}

pub(super) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let mut out = Cleaned::of(bytes);
    if bytes.get(4..8)? != b"ftyp" {
        return None;
    }
    let all = 0..bytes.len();
    let others = child(bytes, &all, *b"moov").is_some_and(|moov| {
        children(bytes, &moov.data, *b"trak")
            .iter()
            .any(|track| other_track(handler(bytes, &track.data)))
    });
    // Samples stand beside `moov` and not in it, and the first box alone says
    // what the file is.
    if children(bytes, &all, *b"ftyp").len() > 1 {
        out.add(FindingKind::Unknown);
    }
    // `None` where a table that says so cannot be read.
    if holds_more(bytes, &all).unwrap_or(true) {
        out.add(FindingKind::Unknown);
    }
    let judge = |code| box_verdict(code, others);
    if walk(bytes, all, 0, &judge, &mut out).is_none() {
        out.add(FindingKind::Unknown);
    }
    Some(out)
}

/// The boxes named `name` in `span`, up to the first thing that is no box.
fn children(bytes: &[u8], span: &Range<usize>, name: [u8; 4]) -> Vec<Boxed> {
    let mut at = span.start;
    let mut found = Vec::new();
    while at < span.end
        && let Some(one) = boxed(bytes, at, span.end)
    {
        at = one.whole.end;
        if one.code == u32::from_be_bytes(name) {
            found.push(one);
        }
    }
    found
}

fn child(bytes: &[u8], span: &Range<usize>, name: [u8; 4]) -> Option<Boxed> {
    children(bytes, span, name).into_iter().next()
}

/// The box at the end of the path `names`, from `span` on.
fn descend(bytes: &[u8], span: &Range<usize>, names: &[&[u8; 4]]) -> Option<Boxed> {
    let (first, rest) = names.split_first()?;
    let one = child(bytes, span, **first)?;
    if rest.is_empty() {
        Some(one)
    } else {
        descend(bytes, &one.data, rest)
    }
}

/// The kind of samples a track's handler names.
fn handler(bytes: &[u8], track: &Range<usize>) -> Option<u32> {
    let one = descend(bytes, track, &[b"mdia", b"hdlr"])?;
    (one.data.len() >= 12).then(|| be32(bytes, one.data.start + 8))?
}

/// Whether the file holds sound that is not played, or bytes among its samples
/// that belong to none. In a file of fragments the samples are listed in each
/// of them, which is not read.
fn holds_more(bytes: &[u8], all: &Range<usize>) -> Option<bool> {
    let moov = child(bytes, all, *b"moov")?;
    let (movie, _) = duration(bytes, &child(bytes, &moov.data, *b"mvhd")?)?;
    let mut named = 0_u64;
    for track in children(bytes, &moov.data, *b"trak") {
        if other_track(handler(bytes, &track.data)) {
            // Said by the walk.
            continue;
        }
        let (scale, media) = duration(bytes, &descend(bytes, &track.data, &[b"mdia", b"mdhd"])?)?;
        if let Some(list) = descend(bytes, &track.data, &[b"edts", b"elst"]) {
            let (first, shown) = edits(bytes, &list)?;
            if hidden_sound(media, scale, first, shown, movie) {
                return Some(true);
            }
        }
        let table = descend(bytes, &track.data, &[b"mdia", b"minf", b"stbl", b"stsz"])?;
        named = named.checked_add(sizes(bytes, &table)?)?;
    }
    if child(bytes, all, *b"moof").is_some() {
        return Some(false);
    }
    let held = children(bytes, all, *b"mdat")
        .iter()
        .map(|data| u64::try_from(data.data.len()).unwrap_or(u64::MAX))
        .fold(0, u64::saturating_add);
    Some(unnamed_bytes(held, named))
}

/// How many units a header box counts a second in, and how many it lasts.
fn duration(bytes: &[u8], one: &Boxed) -> Option<(u32, u64)> {
    let start = one.data.start;
    let (scale, length, end) = match bytes.get(start)? {
        0 => (start + 12, u64::from(be32(bytes, start + 16)?), start + 20),
        1 => (start + 20, be64(bytes, start + 24)?, start + 32),
        _ => return None,
    };
    (end <= one.data.end).then_some((be32(bytes, scale)?, length))
}

/// Where the first edit begins in the sound, and how long all of them last: 0
/// where one does not say so.
fn edits(bytes: &[u8], list: &Boxed) -> Option<(u64, u64)> {
    let start = list.data.start;
    let long = match bytes.get(start)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let count = usize::try_from(be32(bytes, start + 4)?).ok()?;
    let len = if long { 20 } else { 12 };
    let mut first = None;
    let mut shown = Some(0_u64);
    if start.checked_add(8)?.checked_add(count.checked_mul(len)?)? > list.data.end {
        return None;
    }
    for place in 0..count {
        let at = start + 8 + place * len;
        let (lasts, from, none) = if long {
            (be64(bytes, at)?, be64(bytes, at + 8)?, u64::MAX)
        } else {
            let lasts = u64::from(be32(bytes, at)?);
            (lasts, u64::from(be32(bytes, at + 4)?), u64::from(u32::MAX))
        };
        // An edit from -1 is silence.
        if from == none {
            continue;
        }
        first.get_or_insert(from);
        shown = shown
            .filter(|_| lasts != 0)
            .map(|shown| shown.saturating_add(lasts));
    }
    Some((first.unwrap_or(0), shown.unwrap_or(0)))
}

/// The length of all samples a table of sizes lists.
fn sizes(bytes: &[u8], table: &Boxed) -> Option<u64> {
    let start = table.data.start;
    let each = u64::from(be32(bytes, start + 4)?);
    let count = be32(bytes, start + 8)?;
    if each != 0 {
        return each.checked_mul(u64::from(count));
    }
    let count = usize::try_from(count).ok()?;
    let list = bytes.get(start + 12..start.checked_add(12)?.checked_add(count.checked_mul(4)?)?)?;
    let sum = list
        .as_chunks::<4>()
        .0
        .iter()
        .map(|size| u64::from(u32::from_be_bytes(*size)))
        .fold(0, u64::saturating_add);
    (start + 12 + list.len() <= table.data.end).then_some(sum)
}

/// The big-endian number of eight bytes at `at`.
fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(be32(bytes, at)?) << 32 | u64::from(be32(bytes, at + 4)?))
}

/// Judges each box in `span`; `None` when something there is no box.
fn walk(
    bytes: &[u8],
    span: Range<usize>,
    depth: usize,
    judge: &dyn Fn(u32) -> BoxVerdict,
    out: &mut Cleaned,
) -> Option<()> {
    if depth > DEPTH {
        return None;
    }
    let mut at = span.start;
    while at < span.end {
        let one = boxed(bytes, at, span.end)?;
        at = one.whole.end;
        let data = one.data.clone();
        if one.code == u32::from_be_bytes(*b"trak") && other_track(handler(bytes, &data)) {
            // It stays whole.
            out.add(FindingKind::Unknown);
            continue;
        }
        match judge(one.code) {
            BoxVerdict::Keep => {
                if depth > 0 && one.code == u32::from_be_bytes(*b"mdat") {
                    out.add(FindingKind::Unknown);
                }
            }
            BoxVerdict::Enter => walk(bytes, data, depth + 1, judge, out)?,
            BoxVerdict::Times => {
                times(bytes, &one, out)?;
            }
            BoxVerdict::Movie => {
                // The scale, the length, a rate, a volume, ten empty bytes and
                // a matrix, then six fields an editor may use.
                let at = times(bytes, &one, out)?.end + 52;
                if at + 24 > data.end {
                    return None;
                }
                out.blank(at..at + 24, 0, FindingKind::Embedded);
            }
            BoxVerdict::Media => {
                let at = times(bytes, &one, out)?.end;
                let language = out
                    .bytes
                    .get_mut(at..at + 2)
                    .filter(|_| at + 2 <= data.end)?;
                if language != NO_LANGUAGE {
                    language.copy_from_slice(&NO_LANGUAGE);
                    out.add(FindingKind::Embedded);
                }
            }
            BoxVerdict::Handler => {
                // Version and flags, a kind of component, the handler's
                // kind, twelve bytes that name a maker, and a name.
                let kind = data.start + 8..data.start + 12;
                if kind.end > data.end {
                    return None;
                }
                out.blank(data.start + 4..kind.start, 0, FindingKind::Software);
                out.blank(kind.end..data.end, 0, FindingKind::Software);
            }
            BoxVerdict::References => references(bytes, data, out)?,
            BoxVerdict::Blocks => blocks(bytes, data, out)?,
            BoxVerdict::Samples => samples(bytes, data, depth, out)?,
            BoxVerdict::Empty => out.blank(data, 0, FindingKind::Embedded),
            BoxVerdict::Drop => {
                out.bytes
                    .get_mut(one.whole.start + 4..one.whole.start + 8)?
                    .copy_from_slice(b"free");
                out.bytes.get_mut(data)?.fill(0);
                out.add(FindingKind::Embedded);
            }
        }
    }
    Some(())
}

/// The box at `at`, which ends at `end` or before.
fn boxed(bytes: &[u8], at: usize, end: usize) -> Option<Boxed> {
    let code = be32(bytes, at + 4)?;
    let (head, len) = match be32(bytes, at)? {
        // To the end of the file.
        0 => (8, end - at),
        // The length follows in eight bytes.
        1 => {
            let long: [u8; 8] = bytes.get(at + 8..at + 16)?.try_into().ok()?;
            (16, usize::try_from(u64::from_be_bytes(long)).ok()?)
        }
        len => (8, usize::try_from(len).ok()?),
    };
    let to = at.checked_add(len)?;
    (head <= len && to <= end).then_some(Boxed {
        code,
        whole: at..to,
        data: at + head..to,
    })
}

/// Blanks the times of a header box, and gives where its scale and its length
/// stand, or in a track's header its number and its length.
fn times(bytes: &[u8], one: &Boxed, out: &mut Cleaned) -> Option<Range<usize>> {
    let start = one.data.start + 4;
    // Two times, of eight bytes each in version 1 and else of four.
    let (end, then) = match bytes.get(one.data.start)? {
        0 => (start + 8, 8),
        1 => (start + 16, 12),
        _ => return None,
    };
    if end + then > one.data.end {
        return None;
    }
    out.blank(start..end, 0, FindingKind::Time);
    Some(end..end + then)
}

/// Blanks everything an entry says but whether the samples are in this file.
fn references(bytes: &[u8], data: Range<usize>, out: &mut Cleaned) -> Option<()> {
    let mut at = data.start + 8;
    while at < data.end {
        let entry = boxed(bytes, at, data.end)?;
        at = entry.whole.end;
        let place = entry.data.start + 4..entry.data.end;
        if place.start > place.end {
            return None;
        }
        // The flag of an entry that names no other file.
        if be32(bytes, entry.data.start)? & 1 == 0 {
            out.add(FindingKind::Unknown);
        }
        out.blank(place, 0, FindingKind::Embedded);
    }
    Some(())
}

/// Judges the metadata blocks of a FLAC file in a `dfLa` box, whose first four
/// bytes are a version and flags. One that goes becomes empty padding.
fn blocks(bytes: &[u8], data: Range<usize>, out: &mut Cleaned) -> Option<()> {
    let mut at = data.start + 4;
    let mut seen = Vec::new();
    while at < data.end {
        let head = be32(bytes, at)?;
        let [flags, ..] = head.to_be_bytes();
        let kind = flags & 0x7f;
        let to = at + 4 + usize::try_from(head & 0x00ff_ffff).ok()?;
        if to > data.end {
            return None;
        }
        match flac_in_box_verdict(kind, seen.contains(&kind)) {
            BoxVerdict::Keep => seen.push(kind),
            BoxVerdict::Empty => out.blank(at + 4..to, 0, FindingKind::Embedded),
            _ => {
                // Padding, and still the last block where it was.
                *out.bytes.get_mut(at)? = (flags & 0x80) | 1;
                out.bytes.get_mut(at + 4..to)?.fill(0);
                out.add(FindingKind::Embedded);
            }
        }
        at = to;
    }
    Some(())
}

/// Judges the boxes in each entry of a sample description.
fn samples(bytes: &[u8], data: Range<usize>, depth: usize, out: &mut Cleaned) -> Option<()> {
    let mut at = data.start + 8;
    while at < data.end {
        let entry = boxed(bytes, at, data.end)?;
        at = entry.whole.end;
        if !format_known(entry.code) {
            out.add(FindingKind::Unknown);
            continue;
        }
        // Six empty bytes, a place, then the version, which says how much
        // stands before the boxes, and six bytes of a revision and a maker.
        let version = bytes.get(entry.data.start + 8..entry.data.start + 10)?;
        let fields = match version {
            [0, 0] => 28,
            [0, 1] => 44,
            [0, 2] => 64,
            _ => return None,
        };
        let inner = entry.data.start + fields..entry.data.end;
        if inner.start > inner.end {
            return None;
        }
        out.blank(
            entry.data.start + 10..entry.data.start + 16,
            0,
            FindingKind::Software,
        );
        walk(bytes, inner, depth + 1, &entry_verdict, out)?;
    }
    Some(())
}
