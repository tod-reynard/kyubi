// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The corpus test of section 17
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions);
//! its row of the shell tests): photos, video, audio and documents with
//! known metadata, through the real parsers, the processing step and the
//! send permit.
//!
//! The files in `tests/corpus/` were written by real tools, not by kyubi:
//! ffmpeg encoded them and `ExifTool`, Python's zipfile and the shell added
//! the metadata, as `scripts/media-corpus.sh` records. [`CORPUS`] lists what
//! that script put into each file, and the expectations come from that
//! list, never from what `kyubi-media` reads back:
//!
//! - every file the script put metadata into is found not clean when it is
//!   sent as it is, so it gets no permit without the user's confirmation,
//!   and each kind of thing the script wrote is among what was found;
//! - a file whose parse failed gets no permit, whatever was confirmed
//!   ([Q141](../../../docs/open-questions.md#for-the-user), read fail closed);
//! - what a strip writes holds none of the strings the script wrote;
//! - under every setting, the permit is issued exactly when the core's rule
//!   says, over the inventory of the bytes that would be uploaded, and a
//!   confirmation of every finding is what `ask` needs.

use kyubi_core::attachment::{
    FindingKind, Inventory, MimeKey, NotClean, Unstrippable, Upload, UploadDest, attachment_permit,
    orientation_block,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::key_pool::AcctId;
use kyubi_media::{Done, Prepared, Settings, examine};

/// The strings `scripts/media-corpus.sh` writes into the files' metadata.
const SEEDS: [&[u8]; 6] = [
    b"CorpusCam",
    b"Corpus Person",
    b"SERIAL-CORPUS",
    b"CorpusSoft",
    b"Corpus comment",
    b"Corpus title",
];

/// How a file's parse of the item as given ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Parse {
    /// It reads, and finds at least these kinds.
    Finds(&'static [FindingKind]),
    /// It reads and finds nothing: the script added no metadata.
    Clean,
    /// It does not read: no parser, or no allow-list entry (Q186).
    Fails,
}

/// One file of the corpus: its name, the type it sniffs as, what the script
/// put into it, and whether a still image (whose re-encode has no core
/// decision yet).
struct Entry {
    file: &'static str,
    mime: Option<MimeKey>,
    parse: Parse,
    still_image: bool,
}

const fn entry(file: &'static str, mime: Option<MimeKey>, parse: Parse, still: bool) -> Entry {
    Entry {
        file,
        mime,
        parse,
        still_image: still,
    }
}

use FindingKind::{Device, Embedded, Location, Person, Software, Thumbnail, Time, Unknown};

/// What `scripts/media-corpus.sh` wrote. The kinds are those of the
/// metadata it added: a place (`Location`), the camera and its serial
/// number (`Device`), the author or artist (`Person`), the times and offsets
/// (`Time`), the software (`Software`), the EXIF thumbnail (`Thumbnail`),
/// and the comments, text chunks, XMP packets, tags and appended video
/// (`Embedded`).
const CORPUS: [Entry; 20] = [
    entry(
        "photo-camera.jpg",
        Some(MimeKey::Jpeg),
        Parse::Finds(&[
            Location, Device, Person, Time, Software, Thumbnail, Embedded,
        ]),
        true,
    ),
    entry(
        "photo-motion.jpg",
        Some(MimeKey::Jpeg),
        Parse::Finds(&[Device, Time, Embedded]),
        true,
    ),
    // ffmpeg's JFIF segment and its encoder comment (Q187).
    entry(
        "photo-encoder.jpg",
        Some(MimeKey::Jpeg),
        Parse::Finds(&[Embedded]),
        true,
    ),
    entry(
        "screenshot.png",
        Some(MimeKey::Png),
        Parse::Finds(&[Device, Embedded]),
        true,
    ),
    entry(
        "still.webp",
        Some(MimeKey::Webp),
        Parse::Finds(&[Device, Person, Time, Embedded]),
        true,
    ),
    entry(
        "animated.webp",
        Some(MimeKey::Webp),
        Parse::Finds(&[Device, Embedded]),
        false,
    ),
    entry(
        "animated.gif",
        Some(MimeKey::Gif),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "clip.mp4",
        Some(MimeKey::Mp4),
        Parse::Finds(&[Location, Device]),
        false,
    ),
    entry(
        "clip.mov",
        Some(MimeKey::QuickTime),
        Parse::Finds(&[Location, Device]),
        false,
    ),
    entry("clip.webm", Some(MimeKey::Webm), Parse::Fails, false),
    entry(
        "song.mp3",
        Some(MimeKey::Mp3),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "song.flac",
        Some(MimeKey::Flac),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "song.ogg",
        Some(MimeKey::Ogg),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "song.m4a",
        Some(MimeKey::M4a),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "sound.wav",
        Some(MimeKey::Wav),
        Parse::Finds(&[Embedded]),
        false,
    ),
    entry(
        "document.pdf",
        Some(MimeKey::Pdf),
        Parse::Finds(&[Person, Software, Time, Embedded, Unknown]),
        false,
    ),
    entry(
        "archive.zip",
        Some(MimeKey::Zip),
        Parse::Finds(&[Time, Embedded, Unknown]),
        false,
    ),
    entry("notes.txt", Some(MimeKey::Text), Parse::Clean, false),
    entry("scan.tiff", None, Parse::Fails, false),
    // ffmpeg's PNG as written: what it holds beyond the image is not
    // listed, so only the generic rules below apply to it.
    entry("plain.png", Some(MimeKey::Png), Parse::Finds(&[]), true),
];

fn read(file: &str) -> Vec<u8> {
    let path = format!("{}/tests/corpus/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("a file of the corpus")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn clean(inventory: &Inventory) -> bool {
    inventory.parse_ok && inventory.findings.is_empty()
}

fn upload(prepared: &Prepared) -> Upload<'static> {
    Upload {
        acct: AcctId::new(1),
        dest: UploadDest::Room(2),
        item: prepared.item(),
        sniffed: prepared.sniffed(),
        caption: None,
        keep_name: false,
        original: "IMG_20010203_040506.jpg",
    }
}

/// Every combination of the settings the processing step takes, without
/// ffmpeg (whose routes `ffmpeg.rs` tests) on a `direct` account.
fn every_setting() -> Vec<Settings> {
    let mut all = Vec::new();
    for strip in [true, false] {
        for original_quality in [true, false] {
            for unstrippable in [Unstrippable::Ask, Unstrippable::Refuse] {
                all.push(Settings {
                    strip,
                    original_quality,
                    unstrippable,
                    max_dimension: 2048,
                    jpeg_quality: 85,
                    ffmpeg: None,
                    policy: NetworkPolicy::Direct,
                });
            }
        }
    }
    all
}

/// Each file sniffs as the type it is, and its parse as given finds what
/// the script put into it, or fails where kyubi has no parser.
#[test]
fn the_parse_of_each_file_finds_what_was_put_into_it() {
    for e in &CORPUS {
        let bytes = read(e.file);
        let examined = examine(&bytes);
        assert!(examined.sniffed.mime == e.mime, "{}: sniffed type", e.file);
        let inventory = &examined.inventory;
        match e.parse {
            Parse::Fails => assert!(!inventory.parse_ok, "{}: no parser", e.file),
            Parse::Clean => assert!(clean(inventory), "{}: nothing to find", e.file),
            Parse::Finds(kinds) => {
                assert!(inventory.parse_ok, "{}: the parse reads it", e.file);
                for kind in kinds {
                    assert!(
                        inventory.findings.iter().any(|f| f.kind == *kind),
                        "{}: a finding of kind {}",
                        e.file,
                        kind_name(*kind)
                    );
                }
            }
        }
    }
}

/// The batch's corpus rule: an item the script put metadata into, sent as
/// it is, gets no permit without the user's confirmation; an item whose
/// parse failed gets none at all; under `ask` a confirmation of every
/// finding gets one, and under `refuse` nothing does.
#[test]
fn no_permit_for_an_unclean_or_unparsable_item_without_a_confirmation() {
    for e in &CORPUS {
        for settings in every_setting() {
            let prepared = Prepared::new(read(e.file), &settings).expect("the step runs");
            assert_eq!(
                prepared.done() == Done::ReEncoded,
                e.still_image && settings.strip && !settings.original_quality,
                "{}: a still image is re-encoded, and nothing else",
                e.file
            );
            let inventory = prepared.inventory();
            let upload = upload(&prepared);
            let policy = settings.unstrippable;
            let as_is = !matches!(prepared.done(), Done::Processed | Done::ReEncoded);
            let seeded = matches!(e.parse, Parse::Finds(kinds) if !kinds.is_empty());
            let unconfirmed = attachment_permit(&upload, inventory, &[], policy);

            if as_is && (seeded || e.parse == Parse::Fails) {
                assert!(
                    unconfirmed.is_err(),
                    "{}: sent as it is, its metadata needs a confirmation",
                    e.file
                );
            }
            if !inventory.parse_ok {
                assert!(matches!(unconfirmed, Err(NotClean::ParseFailed)));
                assert_eq!(prepared.done(), Done::Refused, "{}", e.file);
            }
            assert_eq!(
                unconfirmed.is_ok(),
                clean(inventory),
                "{}: unconfirmed, the permit is issued exactly for a clean item",
                e.file
            );

            let every: Vec<u64> = inventory.findings.iter().map(|f| f.id).collect();
            let confirmed = attachment_permit(&upload, inventory, &every, policy);
            let wanted = inventory.parse_ok
                && (inventory.findings.is_empty() || policy == Unstrippable::Ask);
            assert_eq!(
                confirmed.is_ok(),
                wanted,
                "{}: every finding confirmed gets the permit exactly under ask",
                e.file
            );
            if let Ok(permit) = confirmed {
                assert_eq!(permit.item(), prepared.item());
                assert_eq!(
                    permit.name(),
                    format!("{}.{}", stem(e), ext(prepared.sniffed().mime))
                );
            }
        }
    }
}

/// What a strip writes holds none of the strings the script wrote, and its
/// re-parse is what the permit reads.
#[test]
fn a_strip_leaves_none_of_the_seeded_metadata() {
    let strip = Settings {
        strip: true,
        original_quality: true,
        unstrippable: Unstrippable::Refuse,
        max_dimension: 2048,
        jpeg_quality: 85,
        ffmpeg: None,
        policy: NetworkPolicy::Direct,
    };
    let mut stripped = 0;
    for e in &CORPUS {
        let Ok(prepared) = Prepared::new(read(e.file), &strip) else {
            continue;
        };
        if prepared.done() != Done::Processed {
            continue;
        }
        stripped += 1;
        let bytes = prepared.into_bytes();
        for seed in SEEDS {
            assert!(
                !contains(&bytes, seed),
                "{}: {} survives the strip",
                e.file,
                String::from_utf8_lossy(seed)
            );
        }
        let again = examine(&bytes);
        assert!(again.inventory.parse_ok, "{}: the output reads", e.file);
    }
    // The images and the audio files are stripped under original quality.
    assert!(stripped >= 12, "{stripped} files were stripped");
}

/// Under the default settings every still image of the corpus is sent as a
/// JPEG or a WebP of its pixels alone: none of the strings the script wrote,
/// nothing for the re-parse to find, a size within the bound, and a permit
/// under `refuse`.
#[test]
fn a_re_encode_leaves_the_pixels_alone() {
    let settings = Settings {
        strip: true,
        original_quality: false,
        unstrippable: Unstrippable::Refuse,
        max_dimension: 40,
        jpeg_quality: 85,
        ffmpeg: None,
        policy: NetworkPolicy::Direct,
    };
    for e in CORPUS.iter().filter(|e| e.still_image) {
        let prepared = Prepared::new(read(e.file), &settings).expect("re-encoded");
        assert_eq!(prepared.done(), Done::ReEncoded, "{}", e.file);
        assert!(clean(prepared.inventory()), "{}", e.file);
        assert!(
            attachment_permit(
                &upload(&prepared),
                prepared.inventory(),
                &[],
                Unstrippable::Refuse
            )
            .is_ok(),
            "{}: a clean picture needs no confirmation",
            e.file
        );
        let (width, height) = prepared.dimensions().expect("an image has a size");
        assert!(width.max(height) <= 40, "{}: {width} by {height}", e.file);
        let bytes = prepared.into_bytes();
        for seed in SEEDS {
            assert!(
                !contains(&bytes, seed),
                "{}: {} survives the re-encode",
                e.file,
                String::from_utf8_lossy(seed)
            );
        }
        assert!(clean(&examine(&bytes).inventory), "{}", e.file);
    }
}

/// The camera photo, stripped under original quality, keeps its
/// orientation as kyubi's own block, and its re-parse is clean: it gets the
/// permit under `refuse`.
#[test]
fn the_stripped_camera_photo_keeps_its_orientation_and_is_clean() {
    let settings = Settings {
        strip: true,
        original_quality: true,
        unstrippable: Unstrippable::Refuse,
        max_dimension: 2048,
        jpeg_quality: 85,
        ffmpeg: None,
        policy: NetworkPolicy::Direct,
    };
    let prepared = Prepared::new(read("photo-camera.jpg"), &settings).expect("stripped");
    assert_eq!(prepared.done(), Done::Processed);
    assert!(clean(prepared.inventory()), "the re-parse finds nothing");
    let upload = upload(&prepared);
    assert!(
        attachment_permit(&upload, prepared.inventory(), &[], Unstrippable::Refuse).is_ok(),
        "a clean strip needs no confirmation"
    );
    let block = orientation_block(6).expect("6 names a transform");
    let bytes = prepared.into_bytes();
    assert!(contains(&bytes, &block), "the orientation block is in");
    assert!(bytes.ends_with(&[0xff, 0xd9]), "nothing after the end");
}

/// Each run of the step gives a new handle, and the item's debug output
/// shows no byte of the file.
#[test]
fn each_item_has_its_own_handle_and_hides_its_bytes() {
    let settings = Settings {
        strip: false,
        original_quality: false,
        unstrippable: Unstrippable::Ask,
        max_dimension: 2048,
        jpeg_quality: 85,
        ffmpeg: None,
        policy: NetworkPolicy::Direct,
    };
    let a = Prepared::new(read("notes.txt"), &settings).expect("as is");
    let b = Prepared::new(read("notes.txt"), &settings).expect("as is");
    assert_ne!(a.item(), b.item());
    assert_ne!(a.item(), 0);
    assert_eq!(a.done(), Done::AsIs);
    assert_eq!(a.mime_type(), "text/plain");
    let shown = format!("{a:?}");
    assert!(!shown.contains("note"), "{shown}");
    assert_eq!(
        a.into_bytes(),
        read("notes.txt"),
        "as is, the bytes are the file"
    );
}

fn stem(e: &Entry) -> &'static str {
    match e.mime {
        Some(
            MimeKey::Jpeg
            | MimeKey::Png
            | MimeKey::Gif
            | MimeKey::Webp
            | MimeKey::Heic
            | MimeKey::Avif,
        ) => "image",
        Some(MimeKey::Mp4 | MimeKey::Webm | MimeKey::QuickTime) => "video",
        Some(MimeKey::Ogg | MimeKey::Mp3 | MimeKey::M4a | MimeKey::Flac | MimeKey::Wav) => "audio",
        _ => "file",
    }
}

fn ext(mime: Option<MimeKey>) -> &'static str {
    match mime {
        Some(MimeKey::Jpeg) => "jpg",
        Some(MimeKey::Png) => "png",
        Some(MimeKey::Gif) => "gif",
        Some(MimeKey::Webp) => "webp",
        Some(MimeKey::Heic) => "heic",
        Some(MimeKey::Avif) => "avif",
        Some(MimeKey::Mp4) => "mp4",
        Some(MimeKey::Webm) => "webm",
        Some(MimeKey::QuickTime) => "mov",
        Some(MimeKey::Ogg) => "ogg",
        Some(MimeKey::Mp3) => "mp3",
        Some(MimeKey::M4a) => "m4a",
        Some(MimeKey::Flac) => "flac",
        Some(MimeKey::Wav) => "wav",
        Some(MimeKey::Pdf) => "pdf",
        Some(MimeKey::Zip) => "zip",
        Some(MimeKey::Text) => "txt",
        None => "bin",
    }
}

const fn kind_name(kind: FindingKind) -> &'static str {
    match kind {
        Location => "Location",
        Device => "Device",
        Person => "Person",
        Time => "Time",
        Software => "Software",
        Thumbnail => "Thumbnail",
        Embedded => "Embedded",
        Unknown => "Unknown",
    }
}
