// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the parsers find in an item, converted into the plain inventory the
//! core decides on (AT-6, AT-9, AT-10;
//! [verification.md §17](../../../docs/verification.md#17-attachment-decisions)).
//!
//! Each format goes to its own parser:
//!
//! - a JPEG, PNG, WebP or GIF image: its parts, listed and judged by the core's
//!   keep lists (the private `parts` module), where every part a strip would
//!   leave out is a finding, and its EXIF block read by `kamadak-exif`, whose
//!   fields give the kinds of what it says;
//! - a HEIC or AVIF image: its EXIF block, read by `kamadak-exif`;
//! - an MP4 or `QuickTime` video: what it says of itself, read by `nom-exif`,
//!   and its parts, walked by kyubi as those of a sound are (D855);
//! - audio: its tags, read by `lofty`, and its parts, walked by kyubi and judged
//!   by the core's keep lists (the private `audio_parts` module, D796);
//! - a PDF: its Info dictionary and its catalogue's XMP stream, read by
//!   `lopdf`;
//! - a ZIP archive: its entries' times, extra fields and comments, read by
//!   `zip`;
//! - an SVG the user sends: what cleaning it leaves out (the private `svg`
//!   module, D1375);
//! - plain text: nothing to find, since it has no container.
//!
//! The inventory lists each kind of thing found once, in the order first
//! found, with IDs counted from 0. Three rules keep it from passing what it
//! did not read. A parser that fails gives `parse_ok: false`, never an empty
//! inventory. A parser that reads only a part of its format (HEIC, AVIF,
//! PDF, ZIP and the Office files that are ZIP archives) adds an `Unknown`
//! finding for the rest, so the user is asked. And a type kyubi has no
//! parser for ([`has_parser`]: `WebM`, every type without an allow-list
//! entry) is one `Unknown` finding and nothing else: the user may confirm
//! it where `privacy.attachments.unstrippable` is `ask`, and `refuse`
//! refuses it ([Q186](../../../docs/open-questions.md#for-the-user), D80).
//!
//! An EXIF block that is exactly one of the eight kyubi writes (AT-17) is
//! left out wherever it is read, as the core's `orientation_of_block`
//! recognises it; every other block is a finding.

use std::io::Cursor;

use kyubi_core::attachment::{Finding, FindingKind, Inventory, MimeKey, orientation_of_block};
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{FileType, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{ItemKey, TagType};

use crate::audio_parts::{self, ogg};
use crate::decode::ImageFormat;
use crate::metadata::{self, Found};
use crate::parts;
use crate::svg;

/// The inventory of `bytes`, sniffed as `mime`.
#[must_use]
pub fn inventory(mime: Option<MimeKey>, bytes: &[u8]) -> Inventory {
    crate::unlogged(|| listed(mime, bytes))
}

/// Whether kyubi reads anything of a file sniffed as `mime`. Of another it
/// can't say what the file gives away, and takes nothing out of it.
#[must_use]
pub const fn has_parser(mime: Option<MimeKey>) -> bool {
    !matches!(mime, Some(MimeKey::Webm) | None)
}

fn listed(mime: Option<MimeKey>, bytes: &[u8]) -> Inventory {
    if let Some(format) = ImageFormat::of(mime) {
        return image(format, bytes);
    }
    match mime {
        Some(MimeKey::Heic | MimeKey::Avif) => exif_only(bytes),
        Some(MimeKey::Mp4 | MimeKey::QuickTime) => video(mime, bytes),
        Some(MimeKey::Ogg | MimeKey::Mp3 | MimeKey::M4a | MimeKey::Flac | MimeKey::Wav) => {
            audio(mime, bytes)
        }
        Some(MimeKey::Pdf) => pdf(bytes),
        Some(MimeKey::Zip) => archive(bytes),
        Some(MimeKey::Svg) => svg(bytes),
        Some(MimeKey::Text) => Kinds::default().inventory(),
        // No parser: nothing is known of what it holds (Q186).
        Some(MimeKey::Webm) | None => {
            let mut kinds = Kinds::default();
            kinds.add(FindingKind::Unknown);
            kinds.inventory()
        }
        // Images, which were listed above.
        Some(MimeKey::Jpeg | MimeKey::Png | MimeKey::Gif | MimeKey::Webp) => failed(),
    }
}

/// The kinds found so far, each once.
#[derive(Default)]
struct Kinds(Vec<FindingKind>);

impl Kinds {
    fn add(&mut self, kind: FindingKind) {
        if !self.0.contains(&kind) {
            self.0.push(kind);
        }
    }

    fn inventory(self) -> Inventory {
        Inventory {
            findings: self
                .0
                .into_iter()
                .zip(0..)
                .map(|(kind, id)| Finding { id, kind })
                .collect(),
            parse_ok: true,
        }
    }
}

const fn failed() -> Inventory {
    Inventory {
        findings: Vec::new(),
        parse_ok: false,
    }
}

/// An SVG: what a strip would leave out. Cleaning is how it is read, so the
/// two can't disagree.
fn svg(bytes: &[u8]) -> Inventory {
    svg::clean(bytes).map_or_else(failed, |cleaned| Kinds(cleaned.kinds).inventory())
}

/// A JPEG, PNG, WebP or GIF image: the parts a strip would leave out, and
/// what its EXIF block says.
pub(crate) fn image(format: ImageFormat, bytes: &[u8]) -> Inventory {
    let Some(listing) = parts::list(format, bytes) else {
        return failed();
    };
    let mut kinds = Kinds::default();
    for place in listing.dropped() {
        let own_block = parts::exif_payload(format, bytes, &listing, place)
            .is_some_and(|payload| orientation_of_block(&payload).is_some());
        if !own_block {
            kinds.add(FindingKind::Embedded);
        }
    }
    if listing.frame_drops() > 0 {
        kinds.add(FindingKind::Embedded);
    }
    if format != ImageFormat::Gif && !add_exif(bytes, &mut kinds) {
        return failed();
    }
    kinds.inventory()
}

/// Adds the kinds of the EXIF fields of `bytes`; `false` when the block is
/// there and cannot be read.
fn add_exif(bytes: &[u8], kinds: &mut Kinds) -> bool {
    match metadata::found(bytes) {
        Found::Nothing => true,
        Found::Kinds(found) => {
            for kind in found {
                kinds.add(kind);
            }
            true
        }
        Found::Unreadable => false,
    }
}

/// A HEIC or AVIF image, whose EXIF block is all kyubi reads of it: an XMP
/// item is not seen, so the image always holds something unread.
fn exif_only(bytes: &[u8]) -> Inventory {
    let mut kinds = Kinds::default();
    kinds.add(FindingKind::Unknown);
    if add_exif(bytes, &mut kinds) {
        kinds.inventory()
    } else {
        failed()
    }
}

/// An MP4 or `QuickTime` video: what nom-exif reads of its tracks. The
/// duration and the frame size are what the review panel shows anyway and
/// are not findings. What is written between the pictures is not read, and so
/// every video is asked about (D80). And every part that kyubi's own walk would take out or
/// cannot read, since `nom-exif` passes over what it does not know (D855).
pub(crate) fn video(mime: Option<MimeKey>, bytes: &[u8]) -> Inventory {
    use nom_exif::{MediaParser, MediaSource, TrackInfoTag};

    let Ok(source) = MediaSource::seekable(Cursor::new(bytes)) else {
        return failed();
    };
    let Ok(info) = MediaParser::new().parse_track(source) else {
        return failed();
    };
    let mut kinds = Kinds::default();
    for (tag, value) in info.iter() {
        match tag {
            TrackInfoTag::Make | TrackInfoTag::Model => kinds.add(FindingKind::Device),
            TrackInfoTag::Software => kinds.add(FindingKind::Software),
            // The container counts from 1904, and 0 is "not known".
            TrackInfoTag::CreateDate if value.to_string().starts_with("1904-01-01") => {}
            TrackInfoTag::CreateDate => kinds.add(FindingKind::Time),
            TrackInfoTag::GpsIso6709 => kinds.add(FindingKind::Location),
            TrackInfoTag::Author => kinds.add(FindingKind::Person),
            TrackInfoTag::DurationMs | TrackInfoTag::Width | TrackInfoTag::Height => {}
            _ => kinds.add(FindingKind::Unknown),
        }
    }
    if info.gps_info().is_some() {
        kinds.add(FindingKind::Location);
    }
    let Some(walked) = audio_parts::clean(mime, bytes) else {
        return failed();
    };
    for kind in walked.found {
        kinds.add(kind);
    }
    kinds.add(FindingKind::Pictures);
    kinds.inventory()
}

/// The `lofty` file types an audio type may be. `lofty` reads the file type
/// from the bytes; one outside this list is not the type kyubi sniffed.
fn audio_types(mime: Option<MimeKey>) -> &'static [FileType] {
    match mime {
        Some(MimeKey::Mp3) => &[FileType::Mpeg],
        Some(MimeKey::Flac) => &[FileType::Flac],
        Some(MimeKey::Wav) => &[FileType::Wav],
        Some(MimeKey::M4a) => &[FileType::Mp4],
        Some(MimeKey::Ogg) => &[FileType::Vorbis, FileType::Opus, FileType::Speex],
        _ => &[],
    }
}

/// Reads `bytes` with `lofty`, or `None` when it is not an audio file of
/// one of the sniffed type's file types.
pub(crate) fn read_audio(mime: Option<MimeKey>, bytes: &[u8]) -> Option<TaggedFile> {
    let probe = Probe::new(Cursor::new(bytes))
        .options(ParseOptions::new())
        .guess_file_type()
        .ok()?;
    if !probe
        .file_type()
        .is_some_and(|t| audio_types(mime).contains(&t))
    {
        return None;
    }
    probe.read().ok()
}

/// Audio: every tag `lofty` reads is a finding, at least of kind `Embedded`,
/// since a tag whose frames `lofty` does not map still says something. And so
/// is every part that kyubi's own walk would take out or cannot read, since
/// `lofty` passes over what it does not know (D796).
pub(crate) fn audio(mime: Option<MimeKey>, bytes: &[u8]) -> Inventory {
    let Some(file) = read_audio(mime, bytes) else {
        return failed();
    };
    let mut kinds = Kinds::default();
    for tag in file.tags() {
        // An Ogg file always has a tag, for its writer's name. One with that
        // name blanked says nothing, and what `lofty` does not map of the
        // comments the walk below counts.
        let blank = mime == Some(MimeKey::Ogg)
            && tag.picture_count() == 0
            && tag.items().all(|item| {
                item.key() == ItemKey::EncoderSoftware
                    && item
                        .value()
                        .text()
                        .is_some_and(|name| name.trim().is_empty())
            });
        if blank {
            continue;
        }
        kinds.add(FindingKind::Embedded);
        for item in tag.items() {
            match item.key() {
                ItemKey::RecordingDate
                | ItemKey::Year
                | ItemKey::ReleaseDate
                | ItemKey::OriginalReleaseDate => kinds.add(FindingKind::Time),
                ItemKey::EncoderSoftware | ItemKey::EncoderSettings => {
                    kinds.add(FindingKind::Software);
                }
                _ => {}
            }
        }
    }
    let Some(walked) = audio_parts::clean(mime, bytes) else {
        return failed();
    };
    for kind in walked.found {
        kinds.add(kind);
    }
    kinds.inventory()
}

/// Removes from an audio file every part the core's keep lists do not name.
///
/// What takes a part out is not what then says that the file is clean: kyubi's
/// own walk cleans, and `lofty` reads the result too (D796). Only an Ogg
/// file's comments are `lofty`'s to remove, since the pages behind them have to
/// be written anew, and there the walk counts what is left. In an M4A file
/// `lofty` moves the samples and leaves the places that a file in fragments
/// gives for them.
pub(crate) fn strip_audio(mime: Option<MimeKey>, bytes: &[u8]) -> Option<Vec<u8>> {
    let _readable = read_audio(mime, bytes)?;
    let walked = audio_parts::clean(mime, bytes)?;
    // `lofty` drops an Ogg file's sound behind the first thing that is no page.
    if mime != Some(MimeKey::Ogg) || walked.found.contains(&FindingKind::Unknown) {
        return Some(walked.bytes);
    }
    let sound = ogg::sound_len(&walked.bytes)?;
    let mut file = Cursor::new(walked.bytes);
    TagType::VorbisComments
        .remove_from(&mut file, WriteOptions::default().preferred_padding(0))
        .ok()?;
    let file = file.into_inner();
    (ogg::sound_len(&file) == Some(sound))
        .then(|| audio_parts::clean(mime, &file))?
        .map(|walked| walked.bytes)
}

/// A PDF: each entry of its Info dictionary, and an XMP stream in its
/// catalogue. Earlier revisions an incremental update keeps, and what the
/// pictures and files inside it say, are not read, so it always holds
/// something unread.
fn pdf(bytes: &[u8]) -> Inventory {
    let Ok(document) = lopdf::Document::load_from(bytes) else {
        return failed();
    };
    let mut kinds = Kinds::default();
    kinds.add(FindingKind::Unknown);
    if let Ok(info) = document.trailer.get(b"Info") {
        let Ok((_, info)) = document.dereference(info) else {
            return failed();
        };
        let Ok(info) = info.as_dict() else {
            return failed();
        };
        for (key, _value) in info {
            kinds.add(match key.as_slice() {
                b"Author" => FindingKind::Person,
                b"Creator" | b"Producer" => FindingKind::Software,
                b"CreationDate" | b"ModDate" => FindingKind::Time,
                b"Title" | b"Subject" | b"Keywords" | b"Trapped" => FindingKind::Embedded,
                _ => FindingKind::Unknown,
            });
        }
    }
    if document
        .catalog()
        .is_ok_and(|catalog| catalog.has(b"Metadata"))
    {
        kinds.add(FindingKind::Embedded);
    }
    kinds.inventory()
}

/// A ZIP archive: an entry's MS-DOS time, which with the UTC times of an
/// extra field gives the timezone; its extra fields (times, the Info-ZIP
/// owner IDs); and the comments. The files inside are not read, an Office
/// document's author among them, so an archive with any holds something
/// unread.
fn archive(bytes: &[u8]) -> Inventory {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return failed();
    };
    let mut kinds = Kinds::default();
    if !archive.is_empty() {
        kinds.add(FindingKind::Unknown);
    }
    if !archive.comment().is_empty() {
        kinds.add(FindingKind::Embedded);
    }
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else {
            return failed();
        };
        if entry.last_modified().is_some() {
            kinds.add(FindingKind::Time);
        }
        if entry.extra_data().is_some_and(|extra| !extra.is_empty()) {
            kinds.add(FindingKind::Embedded);
        }
        if !entry.comment().is_empty() {
            kinds.add(FindingKind::Embedded);
        }
    }
    kinds.inventory()
}
