// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of an audio file or a video, walked by kyubi itself and judged by the core's
//! keep lists (AT-47 to AT-51, D796;
//! [verification.md §17](../../../docs/verification.md#17-attachment-decisions)).
//!
//! `lofty` removes the tags it knows and reads no other part, so what it does
//! not know would pass unseen: a recorder's `bext` chunk in a WAV file, the
//! time of a recording in an M4A file. One walk of a file answers both
//! questions about it. [`clean`] gives the file without the parts that go, and
//! what kinds of thing went or stayed unread. A cleaned file is walked again,
//! and is clean only when that walk finds nothing (and `lofty` neither).
//!
//! What the walk cannot read, it leaves as it is and reports, so the user is
//! asked: it never guesses where a sound ends and cuts there.
//!
//! An MP4 or `QuickTime` video goes the same way as an M4A file, which is the same
//! format (AT-60 to AT-64, D855).
//!
//! What it does not look into is the sound itself. An encoder leaves traces in
//! how it writes samples, and many MP3 and AAC encoders write their name into
//! a frame; in an MP3's first one, players need it for playing without gaps.

mod flac;
mod mp3;
mod mp4;
pub(crate) mod ogg;
mod wav;

use std::ops::Range;

use kyubi_core::attachment::{FindingKind, MimeKey};

/// A file without what goes, and what was found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Cleaned {
    /// The file. It is the one given where nothing was found.
    pub bytes: Vec<u8>,
    /// The kinds of what was taken out, blanked or left unread, each once.
    pub found: Vec<FindingKind>,
}

impl Cleaned {
    fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            found: Vec::new(),
        }
    }

    fn add(&mut self, kind: FindingKind) {
        if !self.found.contains(&kind) {
            self.found.push(kind);
        }
    }

    /// Writes `value` over every byte of `span`, and notes `kind` where that
    /// changes something.
    fn blank(&mut self, span: Range<usize>, value: u8, kind: FindingKind) {
        if let Some(place) = self.bytes.get_mut(span)
            && place.iter().any(|b| *b != value)
        {
            place.fill(value);
            self.add(kind);
        }
    }
}

/// Whether a HEIC or AVIF file moves.
pub(crate) fn has_film(bytes: &[u8]) -> bool {
    mp4::has_film(bytes)
}

/// Walks `bytes` as an audio file or a video of type `mime`; `None` when it is none, or
/// its structure cannot be read from the start.
pub(crate) fn clean(mime: Option<MimeKey>, bytes: &[u8]) -> Option<Cleaned> {
    match mime? {
        MimeKey::Wav => wav::clean(bytes),
        MimeKey::Flac => flac::clean(bytes),
        MimeKey::M4a => mp4::clean(bytes, false),
        MimeKey::Mp4 | MimeKey::QuickTime => mp4::clean(bytes, true),
        MimeKey::Ogg => ogg::clean(bytes),
        MimeKey::Mp3 => mp3::clean(bytes),
        _ => None,
    }
}

/// The big-endian number at `at`.
fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

/// The little-endian number at `at`.
fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    be32(bytes, at).map(u32::swap_bytes)
}

/// The little-endian number at `at` as a length.
fn le_len(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(le32(bytes, at)?).ok()
}

/// Where the tags at the end of an MP3 or FLAC file begin: `ID3v1` of 128
/// bytes and APE tags, which end with a footer that says their size.
fn tags_at_end(bytes: &[u8]) -> usize {
    let mut end = bytes.len();
    loop {
        let rest = &bytes[..end];
        if let Some(at) = end.checked_sub(128)
            && rest[at..].starts_with(b"TAG")
        {
            end = at;
        } else if let Some(at) = end.checked_sub(32)
            && rest[at..].starts_with(b"APETAGEX")
            // The size counts the footer, and the header only by a flag.
            && let Some(size) = le_len(rest, at + 12)
            && let Some(start) = end.checked_sub(size)
            && start <= at
        {
            end = match start.checked_sub(32) {
                Some(head) if rest[head..].starts_with(b"APETAGEX") => head,
                _ => start,
            };
        } else {
            return end;
        }
    }
}

/// Where the `ID3v2` tags at the beginning end.
fn tags_at_start(bytes: &[u8]) -> usize {
    let mut at = 0;
    while let Some(head) = bytes.get(at..at + 10)
        && head.starts_with(b"ID3")
        && head[6..].iter().all(|b| b & 0x80 == 0)
    {
        let size = head[6..]
            .iter()
            .fold(0_usize, |size, b| (size << 7) | usize::from(*b));
        // A flag says that a footer of ten bytes follows.
        let footer = if head[5] & 0x10 == 0 { 0 } else { 10 };
        at = (at + 10 + size + footer).min(bytes.len());
    }
    at
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod video_tests;
