// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a file gives away, with its values, read from files built here and
//! from the corpus (D580;
//! [verification.md §125](../../../docs/verification.md#125-what-a-file-gives-away)).
//! Every place, name and number is made up.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use img_parts::jpeg::{Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::{Bytes, ImageEXIF};
use kyubi_core::exposure::TraceKind;
use kyubi_media::traces::VALUE_CHARS;
use kyubi_media::{Traces, traces};

/// A value of an EXIF field.
#[derive(Clone)]
enum Is {
    Text(&'static str),
    Short(u16),
    Fractions(Vec<(u32, u32)>),
    Bytes(Vec<u8>),
}

/// The three directories of a synthetic EXIF block, each a list of tags in
/// ascending order, and one for a small copy.
#[derive(Default)]
struct Block {
    image: Vec<(u16, Is)>,
    exif: Vec<(u16, Is)>,
    gps: Vec<(u16, Is)>,
    copy: Vec<(u16, Is)>,
}

impl Block {
    /// The block, big-endian.
    fn bytes(&self) -> Vec<u8> {
        let mut image = self.image.clone();
        // The first directory is there even when it holds nothing but the
        // pointers to the others.
        let exif_at = 8 + size(&image).max(6) + pointers(self) * 12;
        let gps_at = exif_at + size(&self.exif);
        let copy_at = gps_at + size(&self.gps);
        let mut out = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
        image.sort_by_key(|field| field.0);
        let mut links = Vec::new();
        if !self.exif.is_empty() {
            links.push((0x8769, exif_at));
        }
        if !self.gps.is_empty() {
            links.push((0x8825, gps_at));
        }
        let next = if self.copy.is_empty() { 0 } else { copy_at };
        directory(&mut out, &image, &links, next);
        if !self.exif.is_empty() {
            directory(&mut out, &self.exif, &[], 0);
        }
        if !self.gps.is_empty() {
            directory(&mut out, &self.gps, &[], 0);
        }
        if !self.copy.is_empty() {
            directory(&mut out, &self.copy, &[], 0);
        }
        out
    }
}

fn pointers(block: &Block) -> usize {
    usize::from(!block.exif.is_empty()) + usize::from(!block.gps.is_empty())
}

/// The type, the count and the bytes of a value.
fn raw(value: &Is) -> (u16, usize, Vec<u8>) {
    match value {
        Is::Text(text) => {
            let mut bytes = text.as_bytes().to_vec();
            bytes.push(0);
            (2, bytes.len(), bytes)
        }
        Is::Short(number) => (3, 1, number.to_be_bytes().to_vec()),
        Is::Fractions(all) => {
            let bytes = all
                .iter()
                .flat_map(|(n, d)| [n.to_be_bytes(), d.to_be_bytes()].concat())
                .collect();
            (5, all.len(), bytes)
        }
        Is::Bytes(bytes) => (7, bytes.len(), bytes.clone()),
    }
}

/// How many bytes a directory and its values take.
fn size(fields: &[(u16, Is)]) -> usize {
    if fields.is_empty() {
        return 0;
    }
    let values: usize = fields
        .iter()
        .map(|(_, value)| raw(value).2.len())
        .filter(|len| *len > 4)
        .map(|len| len + len % 2)
        .sum();
    2 + fields.len() * 12 + 4 + values
}

fn directory(out: &mut Vec<u8>, fields: &[(u16, Is)], links: &[(u16, usize)], next: usize) {
    let long = |n: usize| u32::try_from(n).expect("small").to_be_bytes();
    let count = fields.len() + links.len();
    let mut values_at = out.len() + 2 + count * 12 + 4;
    let mut entries: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut values = Vec::new();
    for (tag, value) in fields {
        let (kind, count, bytes) = raw(value);
        let mut entry = kind.to_be_bytes().to_vec();
        entry.extend(long(count));
        if bytes.len() <= 4 {
            let mut inline = bytes;
            inline.resize(4, 0);
            entry.extend(inline);
        } else {
            entry.extend(long(values_at));
            values_at += bytes.len() + bytes.len() % 2;
            values.extend_from_slice(&bytes);
            if bytes.len() % 2 == 1 {
                values.push(0);
            }
        }
        entries.push((*tag, entry));
    }
    for (tag, at) in links {
        let mut entry = 4u16.to_be_bytes().to_vec();
        entry.extend(long(1));
        entry.extend(long(*at));
        entries.push((*tag, entry));
    }
    entries.sort_by_key(|entry| entry.0);
    out.extend(u16::try_from(count).expect("few").to_be_bytes());
    for (tag, entry) in entries {
        out.extend(tag.to_be_bytes());
        out.extend(entry);
    }
    out.extend(long(next));
    out.extend(values);
}

/// A JPEG without anything but its picture.
fn plain_jpeg() -> Vec<u8> {
    let mut plain = Vec::new();
    JpegEncoder::new_with_quality(&mut plain, 90)
        .write_image(&[200, 10, 10, 10, 10, 200], 2, 1, ExtendedColorType::Rgb8)
        .expect("it encodes");
    plain
}

/// A JPEG with the EXIF block `exif`.
fn jpeg_with(exif: Vec<u8>) -> Vec<u8> {
    let mut file = Jpeg::from_bytes(Bytes::from(plain_jpeg())).expect("it parses");
    file.set_exif(Some(Bytes::from(exif)));
    file.encoder().bytes().to_vec()
}

/// A JPEG with one more segment.
fn jpeg_with_segment(marker: u8, data: &'static [u8]) -> Vec<u8> {
    let mut file = Jpeg::from_bytes(Bytes::from(plain_jpeg())).expect("it parses");
    file.segments_mut().insert(
        1,
        JpegSegment::new_with_contents(marker, Bytes::from_static(data)),
    );
    file.encoder().bytes().to_vec()
}

fn read(bytes: &[u8]) -> Traces {
    traces(bytes).expect("kyubi reads this type")
}

fn values(traces: &Traces, kind: TraceKind) -> Option<Vec<&str>> {
    traces
        .found
        .iter()
        .find(|trace| trace.kind == kind)
        .map(|trace| trace.values.iter().map(String::as_str).collect())
}

/// A made-up place south of the equator and west of Greenwich, in the sea.
fn place() -> Vec<(u16, Is)> {
    vec![
        (0x0, Is::Bytes(vec![2, 3, 0, 0])),
        (0x1, Is::Text("S")),
        (0x2, Is::Fractions(vec![(12, 1), (30, 1), (0, 1)])),
        (0x3, Is::Text("W")),
        (0x4, Is::Fractions(vec![(20, 1), (15, 1), (0, 1)])),
    ]
}

#[test]
fn a_photo_says_everything_it_holds() {
    let block = Block {
        image: vec![
            (0x10f, Is::Text("Example")),
            (0x110, Is::Text("Example Model 5")),
            (0x112, Is::Short(6)),
            (0x131, Is::Text("Editor 2.0")),
            (0x13b, Is::Text("A. Person")),
        ],
        exif: vec![
            (0x829a, Is::Fractions(vec![(1, 125)])),
            (0x829d, Is::Fractions(vec![(28, 10)])),
            (0x8827, Is::Short(200)),
            (0x9003, Is::Text("2026:01:02 03:04:05")),
            (0x9011, Is::Text("+00:00")),
            (0x920a, Is::Fractions(vec![(35, 1)])),
            (0x927c, Is::Bytes(vec![1, 2, 3, 4, 5, 6])),
            (0xa431, Is::Text("SN-0001")),
            (0xa434, Is::Text("Example 35 mm")),
        ],
        gps: place(),
        copy: vec![(0x103, Is::Short(6)), (0x201, Is::Short(1))],
    };
    let found = read(&jpeg_with(block.bytes()));
    assert_eq!(
        found.kinds(),
        [
            TraceKind::Place,
            TraceKind::Person,
            TraceKind::Serial,
            TraceKind::Time,
            TraceKind::Software,
            TraceKind::Thumbnail,
            TraceKind::Other,
            TraceKind::Camera,
            TraceKind::Lens,
            TraceKind::Exposure,
        ]
    );
    let says = |kind| values(&found, kind).expect("it is there");
    assert_eq!(says(TraceKind::Place), ["-12.50000, -20.25000"]);
    assert_eq!(says(TraceKind::Person), ["A. Person"]);
    assert_eq!(says(TraceKind::Serial), ["camera SN-0001"]);
    assert_eq!(says(TraceKind::Time), ["2026-01-02 03:04:05 +00:00"]);
    assert_eq!(says(TraceKind::Software), ["Editor 2.0"]);
    assert_eq!(says(TraceKind::Camera), ["Example Model 5"]);
    assert_eq!(says(TraceKind::Lens), ["Example 35 mm"]);
    assert_eq!(
        says(TraceKind::Exposure),
        ["1/125 s", "f/2.8", "ISO 200", "35 mm"]
    );
    // The maker's note is named and not read.
    assert!(found.unread);
}

#[test]
fn a_picture_that_says_nothing_of_anybody_is_clean() {
    assert_eq!(
        read(&plain_jpeg()),
        Traces {
            found: Vec::new(),
            unread: false
        }
    );
    let technical = Block {
        image: vec![
            (0x112, Is::Short(3)),
            (0x11a, Is::Fractions(vec![(72, 1)])),
            (0x128, Is::Short(2)),
        ],
        exif: vec![
            (0x9000, Is::Bytes(b"0232".to_vec())),
            (0xa001, Is::Short(1)),
        ],
        ..Block::default()
    };
    assert_eq!(read(&jpeg_with(technical.bytes())).kinds(), []);
}

/// Phones write the GPS directory without a place, and blank fields.
#[test]
fn a_field_without_a_value_is_not_there() {
    let block = Block {
        image: vec![(0x10f, Is::Text("   ")), (0x13b, Is::Text(""))],
        gps: vec![
            (0x0, Is::Bytes(vec![2, 3, 0, 0])),
            (0x2, Is::Fractions(vec![(0, 0), (0, 0), (0, 0)])),
            (0x4, Is::Fractions(vec![(0, 0), (0, 0), (0, 0)])),
        ],
        ..Block::default()
    };
    assert_eq!(read(&jpeg_with(block.bytes())).kinds(), []);
    let nowhere = Block {
        gps: vec![
            (0x2, Is::Fractions(vec![(0, 1), (0, 1), (0, 1)])),
            (0x4, Is::Fractions(vec![(0, 1), (0, 1), (0, 1)])),
        ],
        ..Block::default()
    };
    assert_eq!(read(&jpeg_with(nowhere.bytes())).kinds(), []);
}

/// One coordinate alone is still something of a place, with no value to show.
#[test]
fn half_a_place_is_named() {
    let block = Block {
        gps: vec![(0x2, Is::Fractions(vec![(12, 1), (30, 1), (0, 1)]))],
        ..Block::default()
    };
    let found = read(&jpeg_with(block.bytes()));
    assert_eq!(values(&found, TraceKind::Place), Some(Vec::new()));
}

#[test]
fn a_value_is_cleaned_and_cut() {
    let sly = Block {
        image: vec![(0x10f, Is::Text("A\u{202e}B\u{200f}\r\n\tC\u{2028}D\u{7}"))],
        ..Block::default()
    };
    let found = read(&jpeg_with(sly.bytes()));
    assert_eq!(values(&found, TraceKind::Camera), Some(vec!["AB C D"]));

    let long: &'static str = Box::leak("x".repeat(5000).into_boxed_str());
    let long = Block {
        image: vec![(0x110, Is::Text(long))],
        ..Block::default()
    };
    let found = read(&jpeg_with(long.bytes()));
    let camera = values(&found, TraceKind::Camera).expect("it is there")[0];
    assert_eq!(camera.chars().count(), VALUE_CHARS + 1);
    assert!(camera.ends_with('…'));
}

/// What is not read is named as other data, and may hold more.
#[test]
fn other_parts_are_named_and_not_read() {
    for (marker, data, name) in [
        (0xfe, &b"hello"[..], "a comment"),
        (0xe1, &b"http://ns.adobe.com/xap/1.0/\0<x/>"[..], "XMP data"),
        (0xed, &b"Photoshop 3.0\0"[..], "Photoshop or IPTC data"),
        (0xe5, &b"something"[..], "data kyubi does not know"),
    ] {
        let found = read(&jpeg_with_segment(marker, data));
        assert_eq!(values(&found, TraceKind::Other), Some(vec![name]));
        assert!(found.unread);
    }
    let icc = read(&jpeg_with_segment(0xe2, b"ICC_PROFILE\0\x01\x01profile"));
    assert_eq!(icc.kinds(), []);
    let mut motion = plain_jpeg();
    motion.extend_from_slice(b"a video");
    assert_eq!(
        values(&read(&motion), TraceKind::Other),
        Some(vec!["data after the end of the picture"])
    );
}

#[test]
fn a_block_that_cannot_be_read_is_not_a_clean_file() {
    let found = read(&jpeg_with(b"MM\x00\x2a\xff\xff\xff\xff".to_vec()));
    assert_eq!(found.kinds(), [TraceKind::Other]);
    assert!(found.unread);
    // A picture that ends in the middle still says what its block does.
    let block = Block {
        image: vec![(0x10f, Is::Text("Example"))],
        ..Block::default()
    };
    let whole = jpeg_with(block.bytes());
    let found = read(&whole[..whole.len() - 20]);
    assert!(found.unread);
    assert!(found.kinds().contains(&TraceKind::Other));
}

#[test]
fn a_png_tells_its_time_and_its_text() {
    let mut plain = Vec::new();
    PngEncoder::new(&mut plain)
        .write_image(&[1, 2, 3, 128], 1, 1, ExtendedColorType::Rgba8)
        .expect("it encodes");
    assert_eq!(read(&plain).kinds(), []);
    let mut file = Png::from_bytes(Bytes::from(plain)).expect("it parses");
    file.chunks_mut().insert(
        1,
        PngChunk::new(*b"tIME", Bytes::from_static(&[0x07, 0xea, 1, 2, 3, 4, 5])),
    );
    file.chunks_mut().insert(
        2,
        PngChunk::new(*b"tEXt", Bytes::from_static(b"Comment\0a note")),
    );
    let found = read(&file.encoder().bytes());
    assert_eq!(
        values(&found, TraceKind::Time),
        Some(vec!["2026-01-02 03:04:05 UTC"])
    );
    assert_eq!(values(&found, TraceKind::Other), Some(vec!["text"]));
}

#[test]
fn a_type_kyubi_does_not_read_gives_no_answer() {
    assert_eq!(traces(b"A note.\n"), None);
    assert_eq!(traces(b""), None);
    assert_eq!(traces(include_bytes!("corpus/song.mp3")), None);
    assert_eq!(traces(include_bytes!("corpus/document.pdf")), None);
}

/// The corpus's files were written by ffmpeg and `ExifTool`, and
/// `scripts/media-corpus.sh` says what is in them.
#[test]
fn the_corpus_says_what_its_script_put_in() {
    let photo = read(include_bytes!("corpus/photo-camera.jpg"));
    for kind in [
        TraceKind::Place,
        TraceKind::Person,
        TraceKind::Serial,
        TraceKind::Time,
        TraceKind::Software,
        TraceKind::Thumbnail,
        TraceKind::Other,
        TraceKind::Camera,
    ] {
        assert!(values(&photo, kind).is_some(), "{kind:?}");
    }
    assert_eq!(
        values(&photo, TraceKind::Place),
        Some(vec!["12.34560, 65.43210"])
    );
    assert_eq!(
        values(&photo, TraceKind::Person),
        Some(vec!["Corpus Person"])
    );
    assert_eq!(read(include_bytes!("corpus/plain.png")).kinds(), []);
    for clip in [
        &include_bytes!("corpus/clip.mp4")[..],
        &include_bytes!("corpus/clip.mov")[..],
    ] {
        let clip = read(clip);
        assert!(clip.unread);
        let place = values(&clip, TraceKind::Place).expect("it has a place");
        assert!(place[0].starts_with("12.34") && place[0].contains("65.43"));
        let camera = values(&clip, TraceKind::Camera).expect("it has a camera");
        assert!(camera[0].starts_with("CorpusCam"));
    }
}

/// No value may be printed, by a log or a failed assertion elsewhere.
#[test]
fn debug_output_holds_no_value() {
    let block = Block {
        image: vec![(0x13b, Is::Text("A. Person"))],
        ..Block::default()
    };
    let printed = format!("{:?}", read(&jpeg_with(block.bytes())));
    assert!(printed.contains("Person"), "the kind is named");
    assert!(!printed.contains("A. Person"));
}

/// A log that keeps every field of every record as text.
#[derive(Clone, Default)]
struct Log {
    text: Arc<Mutex<String>>,
    spans: Arc<AtomicUsize>,
}

impl tracing::field::Visit for Log {
    fn record_debug(&mut self, _field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let mut text = self.text.lock().expect("no test panicked with it");
        writeln!(text, "{value:?}").expect("a string takes it");
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut self.clone());
        let last = self.spans.fetch_add(1, Ordering::Relaxed);
        tracing::span::Id::from_u64(u64::try_from(last).expect("small") + 1)
    }

    fn record(&self, _span: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut self.clone());
    }

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut self.clone());
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

/// Whatever the log takes, no parser writes to it (B582): neither where a
/// received file is looked at nor where one to be sent is examined.
#[test]
fn nothing_of_a_file_is_logged() {
    let log = Log::default();
    tracing::subscriber::with_default(log.clone(), || {
        tracing::debug!(probe = "the log works");
        for file in [
            &include_bytes!("corpus/clip.mp4")[..],
            include_bytes!("corpus/clip.mov"),
            include_bytes!("corpus/photo-camera.jpg"),
            include_bytes!("corpus/song.mp3"),
            include_bytes!("corpus/document.pdf"),
            include_bytes!("corpus/archive.zip"),
        ] {
            let _traces = traces(file);
            let _inventory = kyubi_media::inventory(kyubi_media::sniff(file).mime, file);
        }
    });
    let text = log.text.lock().expect("no test panicked with it");
    assert_eq!(text.as_str(), "\"the log works\"\n");
}

/// A block of `count` entries that all name one text of zeros after them.
fn swollen(count: u16) -> Vec<u8> {
    let mut raw = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
    raw.extend(count.to_be_bytes());
    for _ in 0..count {
        raw.extend(0x10e_u16.to_be_bytes());
        raw.extend(2_u16.to_be_bytes());
        raw.extend(30_000_u32.to_be_bytes());
        raw.extend((10 + 12 * u32::from(count)).to_be_bytes());
    }
    raw.resize(raw.len() + 30_004, 0);
    raw
}

/// A small picture whose metadata would take gigabytes is not read, is not
/// called clean, and is still drawn (B580).
#[test]
fn a_block_that_would_fill_the_memory_is_refused() {
    let picture = jpeg_with(swollen(2700));
    assert!(picture.len() < 65_536);
    let found = read(&picture);
    assert_eq!(found.kinds(), [TraceKind::Other]);
    assert!(found.unread);
    kyubi_media::sized::preview(&picture, 100).expect("the picture is whole");
    let mime = kyubi_media::sniff(&picture).mime;
    assert!(!kyubi_media::inventory(mime, &picture).parse_ok);
}

/// A file of very many small parts is read in one pass (B581). Were each
/// part compared with all others, this would take hours.
#[test]
fn a_file_of_many_parts_is_read_quickly() {
    let started = Instant::now();
    let plain = plain_jpeg();
    let mut comments = plain[..2].to_vec();
    comments.extend([0xff, 0xfe, 0, 2].repeat(500_000));
    comments.extend(&plain[2..]);
    assert_eq!(read(&comments).kinds(), [TraceKind::Other]);

    let mut chunks = include_bytes!("corpus/still.webp").to_vec();
    chunks.extend(b"JUNK\0\0\0\0EXIF\0\0\0\0".repeat(250_000));
    let size = u32::try_from(chunks.len() - 8).expect("small");
    chunks[4..8].copy_from_slice(&size.to_le_bytes());
    assert!(read(&chunks).unread);
    let mime = kyubi_media::sniff(&chunks).mime;
    let _inventory = kyubi_media::inventory(mime, &chunks);
    assert!(started.elapsed() < Duration::from_mins(1));
}
