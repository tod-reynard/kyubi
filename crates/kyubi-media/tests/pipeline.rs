// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the processing step through the real parsers
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions);
//! TODO.md, "Attachment decoding names its format" and the
//! privacy-and-security batch). Every fixture is built here from synthetic
//! data: no photo, name or place of anyone's.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{PngDecoder, PngEncoder};
use image::codecs::webp::WebPEncoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, ExtendedColorType, ImageDecoder, ImageEncoder};
use img_parts::jpeg::{Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::{Bytes, ImageEXIF};
use kyubi_core::attachment::{
    FindingKind, Inventory, MimeKey, Stem, Transform, Unstrippable, Upload, UploadDest,
    attachment_permit, orientation_exif,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::key_pool::AcctId;
use kyubi_media::{
    EncodeTarget, ImageFormat, MediaError, Outcome, OutputFormat, Settings, examine, inventory,
    prepare, process, sniff,
};

/// `privacy.attachments.strip` on, with original quality asked for or not.
fn settings(strip: bool, original_quality: bool) -> Settings {
    Settings {
        strip,
        original_quality,
        unstrippable: Unstrippable::Ask,
        ffmpeg: None,
        policy: NetworkPolicy::Direct,
    }
}

/// One IFD entry of a big-endian TIFF structure, its value inline.
fn entry(tag: u16, kind: u16, count: u32, value: [u8; 4]) -> Vec<u8> {
    let mut e = Vec::with_capacity(12);
    e.extend_from_slice(&tag.to_be_bytes());
    e.extend_from_slice(&kind.to_be_bytes());
    e.extend_from_slice(&count.to_be_bytes());
    e.extend_from_slice(&value);
    e
}

/// A synthetic EXIF block: `Make`, `Orientation`, `Software`, and with
/// `gps` a GPS directory holding its version.
fn exif_block(orientation: u8, gps: bool) -> Vec<u8> {
    let entries: u16 = if gps { 4 } else { 3 };
    let mut b = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
    b.extend_from_slice(&entries.to_be_bytes());
    b.extend(entry(0x010f, 2, 4, *b"Cam\0"));
    b.extend(entry(0x0112, 3, 1, [0, orientation, 0, 0]));
    b.extend(entry(0x0131, 2, 4, *b"Ed1\0"));
    let gps_at = 8 + 2 + u32::from(entries) * 12 + 4;
    if gps {
        b.extend(entry(0x8825, 4, 1, gps_at.to_be_bytes()));
    }
    b.extend_from_slice(&[0, 0, 0, 0]);
    if gps {
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend(entry(0x0000, 1, 4, [2, 3, 0, 0]));
        b.extend_from_slice(&[0, 0, 0, 0]);
    }
    b
}

/// A 2 by 1 JPEG with EXIF (orientation 6, a GPS directory), a comment, and
/// bytes after its end, as a phone's motion photo has.
fn jpeg_fixture() -> Vec<u8> {
    let mut plain = Vec::new();
    JpegEncoder::new_with_quality(&mut plain, 90)
        .write_image(&[200, 10, 10, 10, 10, 200], 2, 1, ExtendedColorType::Rgb8)
        .expect("encode");
    let mut file = Jpeg::from_bytes(Bytes::from(plain)).expect("parse");
    file.set_exif(Some(Bytes::from(exif_block(6, true))));
    file.segments_mut().insert(
        0,
        JpegSegment::new_with_contents(0xfe, Bytes::from_static(b"a comment")),
    );
    let mut bytes = file.encoder().bytes().to_vec();
    bytes.extend_from_slice(b"TRAILING VIDEO");
    bytes
}

/// A 1 by 1 PNG with alpha, a text chunk, EXIF (orientation 3) and bytes
/// after `IEND`.
fn png_fixture() -> Vec<u8> {
    let mut plain = Vec::new();
    PngEncoder::new(&mut plain)
        .write_image(&[1, 2, 3, 128], 1, 1, ExtendedColorType::Rgba8)
        .expect("encode");
    let mut file = Png::from_bytes(Bytes::from(plain)).expect("parse");
    file.chunks_mut().insert(
        1,
        PngChunk::new(*b"tEXt", Bytes::from_static(b"Comment\0a note")),
    );
    file.set_exif(Some(Bytes::from(exif_block(3, false))));
    let mut bytes = file.encoder().bytes().to_vec();
    bytes.extend_from_slice(b"TRAILING");
    bytes
}

/// A two-frame 1 by 1 GIF with the loop extension, a comment and bytes
/// after the trailer.
fn gif_fixture() -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    b.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
    b.extend_from_slice(b"\x21\xfe\x09a comment\x00");
    for _ in 0..2 {
        b.extend_from_slice(&[0x21, 0xf9, 4, 0, 10, 0, 0, 0]);
        b.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0]);
    }
    b.push(0x3b);
    b.extend_from_slice(b"TRAILING");
    b
}

/// A little-endian 1 by 1 greyscale TIFF: the header, one directory and
/// one pixel.
fn tiff_fixture() -> Vec<u8> {
    fn le(tag: u16, kind: u16, value: u32) -> Vec<u8> {
        let mut e = Vec::with_capacity(12);
        e.extend_from_slice(&tag.to_le_bytes());
        e.extend_from_slice(&kind.to_le_bytes());
        e.extend_from_slice(&1u32.to_le_bytes());
        e.extend_from_slice(&value.to_le_bytes());
        e
    }
    let entries = [
        le(0x0100, 3, 1),
        le(0x0101, 3, 1),
        le(0x0102, 3, 8),
        le(0x0103, 3, 1),
        le(0x0106, 3, 1),
        le(0x0111, 4, 8 + 2 + 8 * 12 + 4),
        le(0x0116, 3, 1),
        le(0x0117, 4, 1),
    ];
    let mut b = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
    b.extend_from_slice(&8u16.to_le_bytes());
    for e in entries {
        b.extend(e);
    }
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.push(0x80);
    b
}

/// A WAV file of four samples with a RIFF INFO tag naming its software.
fn wav_fixture() -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(b"fmt \x10\x00\x00\x00");
    body.extend_from_slice(&[1, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x40, 0x1f, 0, 0, 1, 0, 8, 0]);
    body.extend_from_slice(b"data\x04\x00\x00\x00\x80\x80\x80\x80");
    body.extend_from_slice(b"LIST\x10\x00\x00\x00INFOISFT\x04\x00\x00\x00Ed1\0");
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&u32::try_from(body.len()).expect("small").to_le_bytes());
    b.extend(body);
    b
}

fn kinds(inventory: &Inventory) -> Vec<FindingKind> {
    inventory.findings.iter().map(|f| f.kind).collect()
}

fn clean(inventory: &Inventory) -> bool {
    inventory.parse_ok && inventory.findings.is_empty()
}

/// W6: a TIFF file, which `image` itself recognises, has no entry on the
/// allow-list, is never decoded by any of kyubi's four decoders, and is
/// refused, with or without the strip setting.
#[test]
fn a_tiff_file_is_refused_and_never_decoded() {
    let tiff = tiff_fixture();
    assert_eq!(
        image::guess_format(&tiff).ok(),
        Some(image::ImageFormat::Tiff)
    );
    let sniffed = sniff(&tiff);
    assert!(sniffed.mime.is_none());
    assert!(matches!(sniffed.stem, Stem::File));
    assert!(ImageFormat::of(sniffed.mime).is_none());
    assert!(!inventory(sniffed.mime, &tiff).parse_ok);
    for format in [
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::Gif,
        ImageFormat::Webp,
    ] {
        assert!(
            matches!(prepare(format, &tiff), Err(MediaError::Decode)),
            "{format:?} refuses a TIFF"
        );
    }
    for strip in [true, false] {
        let (_, outcome) = process(&tiff, &settings(strip, false)).expect("an answer");
        assert!(matches!(outcome, Outcome::Refused { .. }));
    }
}

/// Step 1: the type comes from the bytes alone.
#[test]
fn sniffing_reads_the_signature() {
    let cases: [(&[u8], Option<MimeKey>); 14] = [
        (b"\xff\xd8\xff\xe0", Some(MimeKey::Jpeg)),
        (b"\x89PNG\r\n\x1a\n", Some(MimeKey::Png)),
        (b"GIF89a", Some(MimeKey::Gif)),
        (b"RIFF\0\0\0\0WEBPVP8 ", Some(MimeKey::Webp)),
        (b"RIFF\0\0\0\0WAVEfmt ", Some(MimeKey::Wav)),
        (b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", Some(MimeKey::Heic)),
        (b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif", Some(MimeKey::Avif)),
        (b"\0\0\0\x14ftypqt  \0\0\0\0qt  ", Some(MimeKey::QuickTime)),
        (b"\0\0\0\x14ftypisom\0\0\0\0isom", Some(MimeKey::Mp4)),
        (b"\x1a\x45\xdf\xa3\x9f\x42\x82\x84webm", Some(MimeKey::Webm)),
        (b"OggS\0\x02", Some(MimeKey::Ogg)),
        (b"%PDF-1.7\n", Some(MimeKey::Pdf)),
        (b"PK\x03\x04", Some(MimeKey::Zip)),
        (b"plain words\n", Some(MimeKey::Text)),
    ];
    for (bytes, mime) in cases {
        assert!(sniff(bytes).mime == mime, "{bytes:?}");
    }
    assert!(sniff(b"\0\x01binary").mime.is_none());
    assert!(sniff(b"").mime.is_none());
}

/// The JPEG as given: the EXIF fields' kinds, and the comment, the JFIF
/// and EXIF segments and the trailing video as parts a strip leaves out.
#[test]
fn a_jpeg_inventory_lists_what_a_strip_would_remove() {
    let bytes = jpeg_fixture();
    let examined = examine(&bytes);
    assert!(matches!(examined.sniffed.mime, Some(MimeKey::Jpeg)));
    assert!(!examined.animated);
    assert!(examined.inventory.parse_ok);
    let found = kinds(&examined.inventory);
    for kind in [
        FindingKind::Embedded,
        FindingKind::Device,
        FindingKind::Software,
        FindingKind::Location,
    ] {
        assert!(found.contains(&kind));
    }
}

/// The batch item's §17 test: a stripped JPEG with an orientation passes
/// the permit with no finding. The comment, the EXIF fields and the bytes
/// after the end are gone; kyubi's own orientation block is in, and both
/// img-parts and `image` read it.
#[test]
fn a_stripped_jpeg_with_an_orientation_passes_the_permit() {
    let bytes = jpeg_fixture();
    let (sniffed, outcome) = process(&bytes, &settings(true, true)).expect("stripped");
    let Outcome::Processed {
        bytes: out,
        inventory,
    } = outcome
    else {
        panic!("original quality strips a still JPEG");
    };
    assert!(clean(&inventory), "the re-parse finds nothing");
    assert!(out.ends_with(&[0xff, 0xd9]), "nothing after the end");
    assert!(!out.windows(9).any(|w| w == b"a comment"));
    assert!(!out.windows(8).any(|w| w == b"TRAILING"));
    assert!(!out.windows(3).any(|w| w == b"Cam"));
    let exif = Jpeg::from_bytes(Bytes::from(out.clone()))
        .expect("parse")
        .exif()
        .expect("an EXIF block");
    assert_eq!(
        exif.as_ref(),
        orientation_exif(Transform::Rotate90).as_slice()
    );
    let mut decoder = JpegDecoder::new(Cursor::new(&out)).expect("decodes");
    assert_eq!(decoder.orientation().expect("reads"), Orientation::Rotate90);

    let upload = Upload {
        acct: AcctId::new(1),
        dest: UploadDest::Room(2),
        item: 3,
        sniffed,
        caption: None,
        keep_name: false,
        original: "IMG_0001.jpg",
    };
    let Ok(_permit) = attachment_permit(&upload, &inventory, &[], Unstrippable::Refuse) else {
        panic!("a clean re-parse gets the permit, even under refuse");
    };
}

/// A PNG under original quality: the text chunk, the EXIF fields and the
/// bytes after `IEND` go, the orientation block comes in as `eXIf`, and the
/// image still decodes.
#[test]
fn a_stripped_png_keeps_its_pixels_and_its_orientation() {
    let bytes = png_fixture();
    let given = examine(&bytes);
    assert!(given.inventory.parse_ok);
    assert!(kinds(&given.inventory).contains(&FindingKind::Embedded));
    let (_, outcome) = process(&bytes, &settings(true, true)).expect("stripped");
    let Outcome::Processed {
        bytes: out,
        inventory,
    } = outcome
    else {
        panic!("original quality strips a still PNG");
    };
    assert!(clean(&inventory));
    assert!(!out.windows(4).any(|w| w == b"tEXt"));
    assert!(!out.windows(8).any(|w| w == b"TRAILING"));
    let exif = Png::from_bytes(Bytes::from(out.clone()))
        .expect("parse")
        .exif()
        .expect("an EXIF block");
    assert_eq!(
        exif.as_ref(),
        orientation_exif(Transform::Rotate180).as_slice()
    );
    let mut decoder = PngDecoder::new(Cursor::new(&out)).expect("decodes");
    assert_eq!(
        decoder.orientation().expect("reads"),
        Orientation::Rotate180
    );
    assert_eq!(decoder.dimensions(), (1, 1));
}

/// An animated GIF is stripped by the block filter (AT-9, AT-14): the
/// comment and the bytes after the trailer go, both frames and the loop
/// extension stay.
#[test]
fn an_animated_gif_is_stripped_by_its_blocks() {
    let bytes = gif_fixture();
    let given = examine(&bytes);
    assert!(given.animated);
    assert!(kinds(&given.inventory).contains(&FindingKind::Embedded));
    let (_, outcome) = process(&bytes, &settings(true, false)).expect("stripped");
    let Outcome::Processed {
        bytes: out,
        inventory,
    } = outcome
    else {
        panic!("an animated GIF is stripped");
    };
    assert!(clean(&inventory));
    assert!(out.ends_with(&[0x3b]));
    assert!(!out.windows(9).any(|w| w == b"a comment"));
    assert!(out.windows(11).any(|w| w == b"NETSCAPE2.0"));
    let frames = GifDecoder::new(Cursor::new(&out))
        .expect("decodes")
        .into_frames()
        .collect_frames()
        .expect("frames");
    assert_eq!(frames.len(), 2);
}

/// A plain lossless WebP file holds nothing to find, and a strip writes it
/// back as a file `image` decodes.
#[test]
fn a_plain_webp_is_clean_and_survives_a_strip() {
    let mut bytes = Vec::new();
    WebPEncoder::new_lossless(&mut bytes)
        .write_image(&[9, 8, 7, 255], 1, 1, ExtendedColorType::Rgba8)
        .expect("encode");
    let given = examine(&bytes);
    assert!(matches!(given.sniffed.mime, Some(MimeKey::Webp)));
    assert!(!given.animated);
    assert!(clean(&given.inventory));
    let (_, outcome) = process(&bytes, &settings(true, true)).expect("stripped");
    let Outcome::Processed {
        bytes: out,
        inventory,
    } = outcome
    else {
        panic!("original quality strips a still WebP");
    };
    assert!(clean(&inventory));
    let decoded = image::codecs::webp::WebPDecoder::new(Cursor::new(&out)).expect("decodes");
    assert_eq!(decoded.dimensions(), (1, 1));
}

/// The default action for a still image is a re-encode. Decoding, the
/// orientation and the colour step run; the step then stops, since the
/// size and the output format have no core decision yet.
#[test]
fn a_re_encode_stops_where_the_core_has_no_decision() {
    let bytes = jpeg_fixture();
    assert!(matches!(
        process(&bytes, &settings(true, false)),
        Err(MediaError::Undecided)
    ));
    let prepared = prepare(ImageFormat::Jpeg, &bytes).expect("decodes");
    assert_eq!(
        (prepared.width(), prepared.height()),
        (1, 2),
        "orientation 6 turns 2 by 1 into 1 by 2"
    );
    let target = EncodeTarget {
        width: 1,
        height: 2,
        format: OutputFormat::Png,
    };
    let out = kyubi_media::encode(&prepared, target).expect("encodes");
    assert!(clean(&inventory(Some(MimeKey::Png), &out)));
}

/// With `privacy.attachments.strip` off nothing is processed, and the
/// item's own inventory decides (AT-10): asked about, or refused under
/// `refuse`.
#[test]
fn with_the_strip_off_the_inventory_decides() {
    let bytes = jpeg_fixture();
    let (_, asked) = process(&bytes, &settings(false, false)).expect("an answer");
    assert!(matches!(asked, Outcome::Ask { .. }));
    let refuse = Settings {
        unstrippable: Unstrippable::Refuse,
        ..settings(false, false)
    };
    let (_, refused) = process(&bytes, &refuse).expect("an answer");
    assert!(matches!(refused, Outcome::Refused { .. }));
}

/// Audio is stripped of its tags, and the re-parse finds none.
#[test]
fn audio_tags_are_removed() {
    let bytes = wav_fixture();
    let given = examine(&bytes);
    assert!(matches!(given.sniffed.mime, Some(MimeKey::Wav)));
    assert!(given.inventory.parse_ok);
    assert_ne!(given.inventory.findings.len(), 0);
    let (_, outcome) = process(&bytes, &settings(true, false)).expect("stripped");
    let Outcome::Processed {
        bytes: out,
        inventory,
    } = outcome
    else {
        panic!("audio is stripped");
    };
    assert!(clean(&inventory));
    assert!(!out.windows(4).any(|w| w == b"ISFT"));
}

/// Plain text has nothing to find and is sent as it is; `WebM`, for which
/// kyubi has no parser, is refused (Q186).
#[test]
fn text_is_as_is_and_webm_is_refused() {
    let (_, text) = process(b"a line of text\n", &settings(true, false)).expect("an answer");
    assert!(matches!(text, Outcome::AsIs { .. }));
    let webm = b"\x1a\x45\xdf\xa3\x9f\x42\x82\x84webm\x42\x87\x81\x04";
    let (sniffed, outcome) = process(webm, &settings(true, false)).expect("an answer");
    assert!(matches!(sniffed.mime, Some(MimeKey::Webm)));
    assert!(matches!(outcome, Outcome::Refused { .. }));
}

/// A PDF's Info dictionary names its author and the software, and a ZIP
/// entry carries a time: each is a finding to be asked about.
#[test]
fn documents_and_archives_are_inventoried() {
    use lopdf::{Document, Object, dictionary};

    let mut document = Document::with_version("1.5");
    let info = document.add_object(dictionary! {
        "Author" => Object::string_literal("An Author"),
        "Producer" => Object::string_literal("A Producer"),
    });
    let pages = document.add_object(dictionary! {
        "Type" => "Pages",
        "Kids" => Vec::<Object>::new(),
        "Count" => 0,
    });
    let catalog = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages,
    });
    document.trailer.set("Root", catalog);
    document.trailer.set("Info", info);
    let mut pdf = Vec::new();
    document.save_to(&mut pdf).expect("written");
    let found = examine(&pdf);
    assert!(matches!(found.sniffed.mime, Some(MimeKey::Pdf)));
    assert!(found.inventory.parse_ok);
    assert!(kinds(&found.inventory).contains(&FindingKind::Person));
    assert!(kinds(&found.inventory).contains(&FindingKind::Software));

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "a.txt",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .expect("entry");
    std::io::Write::write_all(&mut zip, b"words").expect("written");
    let archive = zip.finish().expect("finished").into_inner();
    let found = examine(&archive);
    assert!(matches!(found.sniffed.mime, Some(MimeKey::Zip)));
    assert!(found.inventory.parse_ok);
    assert!(kinds(&found.inventory).contains(&FindingKind::Time));
}
