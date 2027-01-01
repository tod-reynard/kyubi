// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An M4A, MP4 or `QuickTime` file: boxes of a length, a name and data, some of
//! which hold boxes again (ISO/IEC 14496-12, and Apple's `QuickTime` File Format).
//!
//! The file holds the places of its samples counted from its beginning, so
//! nothing in it may move. A box that goes becomes an empty `free` box of the
//! same length, which says that there is nothing.
//!
//! A video has tracks of pictures beside its sound, and often one that a camera
//! fills second by second: where it was, which way it was held. Such a track
//! goes (AT-60), and with it its samples, which lie among the others: every byte
//! that belongs to no sample that stays is written over (AT-63).
//!
//! What is not read is the pictures themselves. An encoder can write its name
//! and settings beside them, and a camcorder the time.

use std::collections::HashSet;
use std::ops::Range;

use kyubi_core::attachment::{
    BoxVerdict, FindingKind, TrackVerdict, apart, box_verdict, brand_known, edit_follows,
    entry_verdict, flac_in_box_verdict, format_known, hidden_pictures, hidden_sound, inside,
    other_track, picture_entry_verdict, picture_format_known, plain_frame, sound_len,
    track_verdict, unnamed_bytes, unnamed_parts, video_box_verdict, video_sound_known,
};

use super::{Cleaned, be32};

/// How deep boxes may lie in each other. A sound's lie seven deep.
const DEPTH: usize = 16;

/// The speed of an edit that is played as it is, 1.0.
const NORMAL_SPEED: u32 = 0x0001_0000;

/// How often a chunk is compared with an `mdat` box at most. A video has one of
/// them, or a few, and an hour of it some ten thousand chunks.
const LOOKS: usize = 1 << 28;

/// `und`, the code for a language that is not said.
const NO_LANGUAGE: [u8; 2] = [0x55, 0xc4];

/// `soun`, the kind of a track of sound.
const SOUND: u32 = u32::from_be_bytes(*b"soun");

/// `vide`, the kind of a track of pictures.
const PICTURES: u32 = u32::from_be_bytes(*b"vide");

/// A box: its name, all of it, and its data.
struct Boxed {
    code: u32,
    whole: Range<usize>,
    data: Range<usize>,
}

/// A track of the file: where its box stands, its kind and what becomes of it.
struct Track {
    data: Range<usize>,
    kind: Option<u32>,
    verdict: TrackVerdict,
}

/// What the boxes in a span belong to, which says what is asked about them.
#[derive(Clone, Copy)]
enum Place {
    /// The file, or a track of this kind.
    File(Option<u32>),
    /// The description of a sound.
    Sound,
    /// The description of pictures.
    Pictures,
}

/// One walk of a file.
struct Walk<'a> {
    bytes: &'a [u8],
    /// Whether it is a video, and not a file that holds a sound alone.
    video: bool,
    /// In the order they stand in.
    tracks: Vec<Track>,
    /// Whether one of them stays as it is.
    left: bool,
    /// Whether it is known where the samples lie. Where it is not, one can lie in
    /// a box beside `moov` that would go, so those are left alone too.
    placed: bool,
    out: Cleaned,
}

/// Whether a file of boxes holds a film, as one of pictures does that move.
pub(super) fn has_film(bytes: &[u8]) -> bool {
    child(bytes, &(0..bytes.len()), *b"moov").is_some()
}

/// Walks a file of boxes; `video` when it may hold more than a sound.
pub(super) fn clean(bytes: &[u8], video: bool) -> Option<Cleaned> {
    if bytes.get(4..8)? != b"ftyp" {
        return None;
    }
    let all = 0..bytes.len();
    let fragments = child(bytes, &all, *b"moof").is_some();
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    let moov = child(bytes, &all, *b"moov");
    for track in moov.map_or_else(Vec::new, |moov| children(bytes, &moov.data, *b"trak")) {
        let kind = handler(bytes, &track.data);
        let verdict = if video {
            let unshown = seen.contains(&kind) || switched_off(bytes, &track.data, kind);
            track_verdict(kind, fragments, unshown)
        } else if other_track(kind) {
            TrackVerdict::Leave
        } else {
            TrackVerdict::Clean
        };
        seen.insert(kind);
        tracks.push(Track {
            data: track.data,
            kind,
            verdict,
        });
    }
    // An old file can hold its `moov` compressed, which is not read.
    if video && tracks.is_empty() {
        return None;
    }
    let leftovers = if video && !fragments {
        leftovers(bytes, &all, &tracks)
    } else {
        Some(Vec::new())
    };
    if leftovers.is_none() {
        // A track that went would leave its samples behind, and a second look
        // at the file would see nothing of either.
        for track in &mut tracks {
            if track.verdict == TrackVerdict::Remove {
                track.verdict = TrackVerdict::Leave;
            }
        }
    }
    let mut walk = Walk {
        bytes,
        video,
        left: tracks.iter().any(|t| t.verdict == TrackVerdict::Leave),
        placed: leftovers.is_some(),
        tracks,
        out: Cleaned::of(bytes),
    };
    // Samples stand beside `moov` and not in it, and the first box alone says
    // what the file is.
    if children(bytes, &all, *b"ftyp").len() > 1 {
        walk.out.add(FindingKind::Unknown);
    }
    // `None` where a table that says so cannot be read.
    if walk.holds_more(&all, fragments).unwrap_or(true) {
        walk.out.add(FindingKind::Unknown);
    }
    if walk.boxes(all.clone(), 0, Place::File(None)).is_none() {
        walk.out.add(FindingKind::Unknown);
    }
    match leftovers {
        Some(parts) => {
            for part in parts {
                walk.out.blank(part, 0, FindingKind::Embedded);
            }
        }
        None => walk.out.add(FindingKind::Unknown),
    }
    Some(walk.out)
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

/// Whether a track's header says that it is not played: its flag is not set, or
/// it is a sound without any volume.
fn switched_off(bytes: &[u8], track: &Range<usize>, kind: Option<u32>) -> bool {
    let Some(header) = child(bytes, track, *b"tkhd") else {
        return false;
    };
    let start = header.data.start;
    let volume = match bytes.get(start) {
        Some(0) => start + 36,
        _ => start + 48,
    };
    let silent = volume + 2 <= header.data.end && bytes.get(volume..volume + 2) == Some(&[0, 0]);
    be32(bytes, start).is_some_and(|flags| flags & 1 == 0) || (kind == Some(SOUND) && silent)
}

/// The number a track's header gives it.
fn number(bytes: &[u8], track: &Range<usize>) -> Option<u32> {
    let start = child(bytes, track, *b"tkhd")?.data.start;
    match bytes.get(start)? {
        0 => be32(bytes, start + 12),
        _ => be32(bytes, start + 20),
    }
}

/// Whether every fragment holds samples of a track in `tracks` alone.
fn fragments_named(bytes: &[u8], all: &Range<usize>, tracks: &[Track]) -> Option<bool> {
    let known: HashSet<_> = tracks
        .iter()
        .filter_map(|t| number(bytes, &t.data))
        .collect();
    for fragment in children(bytes, all, *b"moof") {
        for part in children(bytes, &fragment.data, *b"traf") {
            let header = child(bytes, &part.data, *b"tfhd")?;
            if !known.contains(&be32(bytes, header.data.start + 4)?) {
                return Some(false);
            }
        }
    }
    Some(true)
}

impl Walk<'_> {
    /// Whether the file holds sound or pictures that are not played, or, where
    /// it holds a sound alone, bytes among its samples that belong to none. In
    /// a file of `fragments` the samples are listed in each of them, which is
    /// not read, so it cannot be said whether an edit list shows them all.
    fn holds_more(&self, all: &Range<usize>, fragments: bool) -> Option<bool> {
        let bytes = self.bytes;
        let moov = child(bytes, all, *b"moov")?;
        let (movie, _) = duration(bytes, &child(bytes, &moov.data, *b"mvhd")?)?;
        if fragments && !fragments_named(bytes, all, &self.tracks)? {
            return Some(true);
        }
        let mut named = 0_u64;
        for track in &self.tracks {
            if !matches!(track.verdict, TrackVerdict::Clean | TrackVerdict::Second) {
                // It goes, or the walk says that it stays.
                continue;
            }
            let (scale, media) =
                duration(bytes, &descend(bytes, &track.data, &[b"mdia", b"mdhd"])?)?;
            if let Some(list) = descend(bytes, &track.data, &[b"edts", b"elst"]) {
                let Edits { first, shown } = edits(bytes, &list, scale, movie)?;
                let hidden = if track.kind == Some(PICTURES) {
                    let start = first_shown(bytes, track)?;
                    hidden_pictures(media, scale, start, first, shown, movie)
                } else {
                    hidden_sound(media, scale, first, shown, movie)
                };
                if hidden || (fragments && shown != 0) {
                    return Some(true);
                }
            }
            if !self.video {
                let table = descend(bytes, &track.data, &[b"mdia", b"minf", b"stbl", b"stsz"])?;
                named = named.checked_add(sizes(bytes, &table)?)?;
            }
        }
        // What belongs to no sample of a video is written over.
        if fragments || self.video {
            return Some(false);
        }
        let held = children(bytes, all, *b"mdat")
            .iter()
            .map(|data| u64::try_from(data.data.len()).unwrap_or(u64::MAX))
            .fold(0, u64::saturating_add);
        Some(unnamed_bytes(held, named))
    }
}

/// Every part of a video's `mdat` boxes that no sample of a track that stays
/// holds. `None` where it cannot say which those are.
fn leftovers(bytes: &[u8], all: &Range<usize>, tracks: &[Track]) -> Option<Vec<Range<usize>>> {
    let mut every = Vec::new();
    let mut kept = Vec::new();
    for track in tracks {
        let chunks = chunks(bytes, track)?;
        if track.verdict != TrackVerdict::Remove {
            kept.extend_from_slice(&chunks);
        }
        every.extend(chunks);
    }
    every.sort_unstable();
    kept.sort_unstable();
    let mut held = Vec::new();
    for data in children(bytes, all, *b"mdat") {
        held.push((
            u64::try_from(data.data.start).ok()?,
            u64::try_from(data.data.end).ok()?,
        ));
    }
    let looks = held.len().saturating_mul(kept.len());
    if looks > LOOKS || !apart(&every) || !inside(&kept, &held) {
        return None;
    }
    let mut parts = Vec::new();
    for data in held {
        for (from, to) in unnamed_parts(data, &kept)? {
            parts.push(usize::try_from(from).ok()?..usize::try_from(to).ok()?);
        }
    }
    Some(parts)
}

/// Where the chunks of a track stand, each a run of samples: its first byte and
/// the one behind its last. `None` where the tables cannot be read or do not
/// fit each other.
fn chunks(bytes: &[u8], track: &Track) -> Option<Vec<(u64, u64)>> {
    let table = descend(bytes, &track.data, &[b"mdia", b"minf", b"stbl"])?;
    let (places, wide) = match child(bytes, &table.data, *b"stco") {
        Some(places) => (places, 4),
        None => (child(bytes, &table.data, *b"co64")?, 8),
    };
    let runs = child(bytes, &table.data, *b"stsc")?;
    let sizes = child(bytes, &table.data, *b"stsz")?;
    let each = be32(bytes, sizes.data.start + 4)?;
    let mut left = be32(bytes, sizes.data.start + 8)?;
    let mut size = sizes.data.start + 12;
    let packing = if each != 0 && track.kind == Some(SOUND) {
        packing(bytes, &table)?
    } else {
        Packing::default()
    };

    let mut run = runs.data.start + 8;
    let run_end = list_end(bytes, &runs, 12)?;
    let mut in_chunk = 0;
    let mut found = Vec::new();
    for (chunk, at) in
        (1_u32..).zip((places.data.start + 8..list_end(bytes, &places, wide)?).step_by(wide))
    {
        // A run begins at the chunk it names, and lasts until the next one does.
        while run < run_end && be32(bytes, run)? <= chunk {
            in_chunk = be32(bytes, run + 4)?;
            run += 12;
        }
        left = left.checked_sub(in_chunk)?;
        let len = if each == 0 {
            let mut len = 0_u64;
            for _ in 0..in_chunk {
                if size + 4 > sizes.data.end {
                    return None;
                }
                len += u64::from(be32(bytes, size)?);
                size += 4;
            }
            len
        } else {
            sound_len(
                in_chunk,
                each,
                packing.samples,
                packing.bytes,
                packing.plain,
            )?
        };
        let from = if wide == 4 {
            u64::from(be32(bytes, at)?)
        } else {
            be64(bytes, at)?
        };
        if len > 0 {
            found.push((from, from.checked_add(len)?));
        }
    }
    (left == 0).then_some(found)
}

/// Where the list of a box ends, whose entries take `len` bytes each and stand
/// behind their number.
fn list_end(bytes: &[u8], one: &Boxed, len: usize) -> Option<usize> {
    let start = one.data.start + 8;
    let count = usize::try_from(be32(bytes, one.data.start + 4)?).ok()?;
    let end = start.checked_add(count.checked_mul(len)?)?;
    (end <= one.data.end).then_some(end)
}

/// What the description of a sound says about its length, 0 where it says
/// nothing.
#[derive(Default)]
struct Packing {
    /// How many samples a packet holds.
    samples: u32,
    /// How many bytes a packet takes.
    bytes: u32,
    /// How many bytes a sample of its format takes.
    plain: u32,
}

/// How a sound is packed. `None` where it has several descriptions, which can
/// differ.
fn packing(bytes: &[u8], table: &Boxed) -> Option<Packing> {
    let described = child(bytes, &table.data, *b"stsd")?;
    let entry = boxed(bytes, described.data.start + 8, described.data.end)?;
    if entry.whole.end < described.data.end && described.data.end - entry.whole.end >= 8 {
        return None;
    }
    let at = entry.data.start;
    // The fields of version 0 are 28 bytes, 1 adds 16 and 2 adds 36.
    let version = be32(bytes, at + 8)? >> 16;
    let fields = match version {
        0 => 28,
        1 => 44,
        2 => 64,
        _ => return None,
    };
    if at + fields > entry.data.end {
        return None;
    }
    let half = |at| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    Some(if version == 2 {
        Packing {
            samples: be32(bytes, at + 60)?,
            bytes: be32(bytes, at + 56)?,
            plain: plain_frame(
                entry.code,
                u16::try_from(be32(bytes, at + 40)?).ok()?,
                u16::try_from(be32(bytes, at + 48)?).ok()?,
            ),
        }
    } else {
        let (samples, packet) = if version == 1 {
            (be32(bytes, at + 28)?, be32(bytes, at + 36)?)
        } else {
            (0, 0)
        };
        Packing {
            samples,
            bytes: packet,
            plain: plain_frame(entry.code, half(at + 16)?, half(at + 18)?),
        }
    })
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

/// What an edit list shows of a track.
struct Edits {
    /// Where the first edit begins.
    first: u64,
    /// How long all of them last, 0 where the only one does not say so.
    shown: u64,
}

/// Reads an edit list. `None` where its edits do not simply follow each other,
/// for then how long they last does not say what they leave out: one plays
/// faster or slower, goes back, or says no length beside others.
fn edits(bytes: &[u8], list: &Boxed, scale: u32, movie: u32) -> Option<Edits> {
    let start = list.data.start;
    let long = match bytes.get(start)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let count = usize::try_from(be32(bytes, start + 4)?).ok()?;
    let len = if long { 20 } else { 12 };
    if start.checked_add(8)?.checked_add(count.checked_mul(len)?)? > list.data.end {
        return None;
    }
    let mut first = None;
    let mut before = None;
    let mut shown = 0_u64;
    for place in 0..count {
        let at = start + 8 + place * len;
        let (lasts, from, none) = if long {
            (be64(bytes, at)?, be64(bytes, at + 8)?, u64::MAX)
        } else {
            let lasts = u64::from(be32(bytes, at)?);
            (lasts, u64::from(be32(bytes, at + 4)?), u64::from(u32::MAX))
        };
        // An edit from -1 is a wait.
        if from == none {
            continue;
        }
        if be32(bytes, at + len - 4)? != NORMAL_SPEED {
            return None;
        }
        if let Some((begun, lasted)) = before
            && (lasts == 0 || !edit_follows(begun, lasted, from, scale, movie))
        {
            return None;
        }
        before = Some((from, lasts));
        first.get_or_insert(from);
        shown = shown.saturating_add(lasts);
    }
    Some(Edits {
        first: first.unwrap_or(0),
        shown,
    })
}

/// When the first picture of a track is shown, in the track's own units. Pictures
/// stand in the order they are decoded in, and `ctts` says how much later than
/// that each is shown.
fn first_shown(bytes: &[u8], track: &Track) -> Option<u64> {
    let table = descend(bytes, &track.data, &[b"mdia", b"minf", b"stbl"])?;
    let Some(later) = child(bytes, &table.data, *b"ctts") else {
        return Some(0);
    };
    let lasts = child(bytes, &table.data, *b"stts")?;
    let (mut run, run_end) = (lasts.data.start + 8, list_end(bytes, &lasts, 8)?);
    let (mut left, mut each) = (0_u32, 0_u32);
    let mut decoded = 0_i64;
    let mut first = i64::MAX;
    for at in (later.data.start + 8..list_end(bytes, &later, 8)?).step_by(8) {
        let mut count = be32(bytes, at)?;
        if count == 0 {
            continue;
        }
        // Signed in version 1, and in some files of version 0 too.
        let after = i64::from(be32(bytes, at + 4)?.cast_signed());
        // The first of those that are as much later is shown before the rest.
        first = first.min(decoded.saturating_add(after));
        while count > 0 {
            if left == 0 {
                if run >= run_end {
                    break;
                }
                (left, each) = (be32(bytes, run)?, be32(bytes, run + 4)?);
                run += 8;
            }
            let step = count.min(left);
            decoded = decoded.saturating_add(i64::from(step).saturating_mul(i64::from(each)));
            count -= step;
            left -= step;
        }
    }
    Some(u64::try_from(first).unwrap_or(0))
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

impl Walk<'_> {
    /// What becomes of a box, by where it stands.
    fn verdict(&self, one: &Boxed, place: Place) -> BoxVerdict {
        match place {
            Place::File(_) if self.video => video_box_verdict(one.code, self.left),
            Place::File(_) => box_verdict(one.code, self.left),
            Place::Sound => entry_verdict(one.code),
            Place::Pictures => {
                let first = (one.data.len() >= 4)
                    .then(|| be32(self.bytes, one.data.start))
                    .flatten();
                picture_entry_verdict(one.code, first)
            }
        }
    }

    /// Judges each box in `span`; `None` when something there is no box.
    fn boxes(&mut self, span: Range<usize>, depth: usize, place: Place) -> Option<()> {
        if depth > DEPTH {
            return None;
        }
        let bytes = self.bytes;
        let mut at = span.start;
        while at < span.end {
            // `QuickTime` may end a list with an empty length.
            if depth > 0 && span.end - at == 4 && be32(bytes, at)? == 0 {
                break;
            }
            let one = boxed(bytes, at, span.end)?;
            at = one.whole.end;
            let data = one.data.clone();
            let mut inner = place;
            if one.code == u32::from_be_bytes(*b"trak") {
                let track = self
                    .tracks
                    .binary_search_by_key(&data.start, |track| track.data.start)
                    .ok()
                    .and_then(|place| self.tracks.get(place));
                match track.map(|track| track.verdict) {
                    Some(verdict @ (TrackVerdict::Clean | TrackVerdict::Second)) => {
                        if verdict == TrackVerdict::Second {
                            self.out.add(FindingKind::Unknown);
                        }
                        inner = Place::File(track.and_then(|track| track.kind));
                    }
                    Some(TrackVerdict::Remove) => {
                        self.remove(&one)?;
                        continue;
                    }
                    // It stays whole, and so does one outside the first `moov`.
                    Some(TrackVerdict::Leave) | None => {
                        self.out.add(FindingKind::Unknown);
                        continue;
                    }
                }
            }
            let verdict = self.verdict(&one, place);
            if depth == 0 && !self.placed && matches!(verdict, BoxVerdict::Empty | BoxVerdict::Drop)
            {
                if data.clone().any(|at| bytes.get(at) != Some(&0)) {
                    self.out.add(FindingKind::Embedded);
                }
                continue;
            }
            match verdict {
                BoxVerdict::Keep => {
                    if depth > 0 && one.code == u32::from_be_bytes(*b"mdat") {
                        self.out.add(FindingKind::Unknown);
                    }
                }
                BoxVerdict::Enter => self.boxes(data, depth + 1, inner)?,
                BoxVerdict::Times => {
                    times(bytes, &one, &mut self.out)?;
                }
                BoxVerdict::Movie => {
                    // The scale, the length, a rate, a volume, ten empty bytes
                    // and a matrix, then six fields an editor may use.
                    let at = times(bytes, &one, &mut self.out)?.end + 52;
                    if at + 24 > data.end {
                        return None;
                    }
                    self.out.blank(at..at + 24, 0, FindingKind::Embedded);
                }
                BoxVerdict::Media => {
                    let at = times(bytes, &one, &mut self.out)?.end;
                    let language = self
                        .out
                        .bytes
                        .get_mut(at..at + 2)
                        .filter(|_| at + 2 <= data.end)?;
                    if language != NO_LANGUAGE {
                        language.copy_from_slice(&NO_LANGUAGE);
                        self.out.add(FindingKind::Embedded);
                    }
                }
                BoxVerdict::Handler => self.handler(&data)?,
                BoxVerdict::Brands => self.brands(&data)?,
                BoxVerdict::References => references(bytes, data, &mut self.out)?,
                BoxVerdict::Blocks => blocks(bytes, data, &mut self.out)?,
                BoxVerdict::Samples => self.samples(&data, depth, place)?,
                BoxVerdict::Empty => self.out.blank(data, 0, FindingKind::Embedded),
                BoxVerdict::Drop => self.remove(&one)?,
            }
        }
        Some(())
    }

    /// Makes an empty `free` box of the same length of a box.
    fn remove(&mut self, one: &Boxed) -> Option<()> {
        self.out
            .bytes
            .get_mut(one.whole.start + 4..one.whole.start + 8)?
            .copy_from_slice(b"free");
        self.out.bytes.get_mut(one.data.clone())?.fill(0);
        self.out.add(FindingKind::Embedded);
        Some(())
    }

    /// Blanks the brands that name no version of the format. The first says what
    /// the file is, so another stands in its place.
    fn brands(&mut self, data: &Range<usize>) -> Option<()> {
        let bytes = self.bytes;
        let list = data.start + 8;
        if list > data.end {
            return None;
        }
        if !brand_known(be32(bytes, data.start)?) {
            self.out
                .bytes
                .get_mut(data.start..data.start + 4)?
                .copy_from_slice(b"isom");
            self.out.add(FindingKind::Software);
        }
        // A version that only the maker of the first brand can read.
        self.out
            .blank(data.start + 4..list, 0, FindingKind::Software);
        let mut at = list;
        while at < data.end {
            let end = data.end.min(at + 4);
            if end < at + 4 || !brand_known(be32(bytes, at)?) {
                self.out.blank(at..end, 0, FindingKind::Software);
            }
            at = end;
        }
        Some(())
    }

    /// Blanks what a handler says beside its kind.
    fn handler(&mut self, data: &Range<usize>) -> Option<()> {
        // Version and flags, a kind of component, the handler's kind, twelve
        // bytes that name a maker, and a name.
        let component = data.start + 4..data.start + 8;
        let kind = component.end..component.end + 4;
        if kind.end > data.end {
            return None;
        }
        // In a `QuickTime` file a reader may tell one by these two words, and
        // they are all the format allows there.
        let named = matches!(self.bytes.get(component.clone())?, b"mhlr" | b"dhlr");
        if !(self.video && named) {
            self.out.blank(component, 0, FindingKind::Software);
        }
        self.out.blank(kind.end..data.end, 0, FindingKind::Software);
        Some(())
    }

    /// Judges the boxes in each entry of a sample description.
    fn samples(&mut self, data: &Range<usize>, depth: usize, place: Place) -> Option<()> {
        let bytes = self.bytes;
        let pictures = matches!(place, Place::File(Some(PICTURES)));
        let mut at = data.start + 8;
        while at < data.end {
            let entry = boxed(bytes, at, data.end)?;
            at = entry.whole.end;
            let known = match (pictures, self.video) {
                (true, _) => picture_format_known(entry.code),
                (false, true) => video_sound_known(entry.code),
                (false, false) => format_known(entry.code),
            };
            if !known {
                self.out.add(FindingKind::Unknown);
                continue;
            }
            // Six empty bytes and a place, then a version.
            let start = entry.data.start;
            let (fields, says) = if pictures {
                // Eight bytes of a version, a revision and a maker, eight of
                // two qualities, a size and a resolution, and the name of the
                // encoder.
                (78, [start + 8..start + 24, start + 42..start + 74])
            } else {
                // The version says how much stands before the boxes. Six bytes
                // of a revision and a maker follow it.
                let fields = match bytes.get(start + 8..start + 10)? {
                    [0, 0] => 28,
                    [0, 1] => 44,
                    [0, 2] => 64,
                    _ => return None,
                };
                (fields, [start + 10..start + 16, start + 16..start + 16])
            };
            let inner = start + fields..entry.data.end;
            if inner.start > inner.end {
                return None;
            }
            for part in says {
                self.out.blank(part, 0, FindingKind::Software);
            }
            let place = if pictures {
                Place::Pictures
            } else {
                Place::Sound
            };
            self.boxes(inner, depth + 1, place)?;
        }
        Some(())
    }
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
