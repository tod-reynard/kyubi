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
use image::{
    AnimationDecoder, ExtendedColorType, ImageDecoder, ImageEncoder, Limits, Rgba, RgbaImage,
};
use img_parts::jpeg::{Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::{Bytes, ImageEXIF};
use kyubi_core::attachment::{
    FindingKind, Inventory, MimeKey, Naming, Stem, Transform, Unstrippable, Upload, UploadDest,
    attachment_permit, orientation_exif,
};
use kyubi_core::key_pool::AcctId;
use kyubi_media::{
    Done, EncodeTarget, ImageFormat, MediaError, Outcome, OutputFormat, Pixels, Prepared, Settings,
    examine, inventory, prepare, process, sniff,
};

/// `privacy.attachments.strip` on, with original quality asked for or not.
fn settings(strip: bool, original_quality: bool) -> Settings {
    Settings {
        strip,
        original_quality,
        unstrippable: Unstrippable::Ask,
        max_dimension: 2048,
        jpeg_quality: 85,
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
/// asked about (Q186), with or without the strip setting.
#[test]
fn a_tiff_file_is_asked_about_and_never_decoded() {
    let tiff = tiff_fixture();
    assert_eq!(
        image::guess_format(&tiff).ok(),
        Some(image::ImageFormat::Tiff)
    );
    let sniffed = sniff(&tiff);
    assert!(sniffed.mime.is_none());
    assert!(matches!(sniffed.stem, Stem::File));
    assert!(ImageFormat::of(sniffed.mime).is_none());
    assert_eq!(
        kinds(&inventory(sniffed.mime, &tiff)),
        [FindingKind::Unknown]
    );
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
        assert!(matches!(outcome, Outcome::Ask { .. }));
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
        naming: Naming::Neutral,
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
    let mut decoder =
        PngDecoder::with_limits(Cursor::new(&out), Limits::default()).expect("decodes");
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

/// The item says whether what is uploaded moves, so that the review dialog
/// can say that its picture is a still.
#[test]
fn an_item_says_whether_it_moves() {
    let prepared = |bytes: Vec<u8>| Prepared::new(bytes, &settings(true, false)).expect("prepared");
    let moving = prepared(gif_fixture());
    assert!(moving.animated());
    assert_eq!(moving.done(), Done::Processed);
    let still = prepared(png_of(&RgbaImage::new(3, 2)));
    assert!(!still.animated());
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

/// The default action for a still image is a re-encode: the phone's photo,
/// with its place, its comment and what follows its end, becomes a JPEG of
/// its pixels alone, turned as its orientation says.
#[test]
fn a_photo_is_re_encoded_by_default() {
    let bytes = jpeg_fixture();
    let prepared = Prepared::new(bytes, &settings(true, false)).expect("re-encoded");
    assert_eq!(prepared.done(), Done::ReEncoded);
    assert_eq!(prepared.mime_type(), "image/jpeg");
    assert_eq!(
        prepared.dimensions(),
        Some((1, 2)),
        "orientation 6 turns 2 by 1 into 1 by 2"
    );
    assert!(clean(prepared.inventory()));
    assert!(clean(&inventory(Some(MimeKey::Jpeg), prepared.bytes())));
    assert!(
        !markers(prepared.bytes())
            .iter()
            .any(|m| (0xe0..=0xef).contains(m) || *m == 0xfe),
        "no APP segment and no comment, not even the encoder's own JFIF header"
    );
    assert_eq!(prepared.kept_name("IMG_1.HEIC"), "IMG_1.jpg");
}

/// The marker codes of a JPEG up to its first scan.
fn markers(bytes: &[u8]) -> Vec<u8> {
    Jpeg::from_bytes(Bytes::copy_from_slice(bytes))
        .expect("a JPEG")
        .segments()
        .iter()
        .map(JpegSegment::marker)
        .collect()
}

/// A PNG of `pixels`.
fn png_of(pixels: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(
            pixels.as_raw(),
            pixels.width(),
            pixels.height(),
            ExtendedColorType::Rgba8,
        )
        .expect("a PNG encodes");
    out
}

/// The pixels of an item that was re-encoded.
fn pixels_of(prepared: &Prepared) -> RgbaImage {
    let format = ImageFormat::of(prepared.sniffed().mime).expect("an image");
    prepare(format, prepared.bytes())
        .expect("decodes")
        .into_rgba8()
}

/// A picture with an alpha channel of which every pixel is opaque, as most
/// screenshots are, is sent as a JPEG; one transparent pixel makes it a
/// lossless WebP (AT-32, D85). A kept name says which.
#[test]
fn transparency_decides_the_format() {
    let opaque = RgbaImage::from_pixel(4, 3, Rgba([200, 30, 30, 255]));
    let item = Prepared::new(png_of(&opaque), &settings(true, false)).expect("re-encoded");
    assert_eq!(item.mime_type(), "image/jpeg");
    assert_eq!(item.kept_name("screen.png"), "screen.jpg");
    assert_eq!(item.dimensions(), Some((4, 3)));

    let mut seen_through = opaque;
    seen_through.put_pixel(2, 1, Rgba([1, 2, 3, 254]));
    let item = Prepared::new(png_of(&seen_through), &settings(true, false)).expect("re-encoded");
    assert_eq!(item.mime_type(), "image/webp");
    assert_eq!(item.kept_name("screen.png"), "screen.webp");
    assert_eq!(pixels_of(&item), seen_through, "WebP loses nothing");
    assert!(clean(item.inventory()));
}

/// What was erased stays erased: the colour an editor left under a pixel of
/// alpha 0 is not in the file that is sent (D290).
#[test]
fn a_colour_nobody_can_see_is_not_sent() {
    let mut erased = RgbaImage::from_pixel(4, 4, Rgba([90, 90, 90, 255]));
    for x in 0..4 {
        erased.put_pixel(x, 2, Rgba([250, 10, 20, 0]));
    }
    let item = Prepared::new(png_of(&erased), &settings(true, false)).expect("re-encoded");
    let sent = pixels_of(&item);
    for pixel in sent.pixels() {
        assert!(pixel.0[3] == 255 || pixel.0 == [0; 4], "{pixel:?}");
    }
    assert_eq!(sent.get_pixel(0, 0).0, [90, 90, 90, 255]);
}

/// The longer edge is brought down to the bound, and a picture within it
/// keeps its size. With a bound of 0 there is no size, and nothing is sent.
#[test]
fn the_longest_edge_is_bounded() {
    let wide = png_of(&RgbaImage::from_pixel(90, 30, Rgba([9, 99, 199, 255])));
    let at = |max_dimension| {
        let settings = Settings {
            max_dimension,
            ..settings(true, false)
        };
        Prepared::new(wide.clone(), &settings)
    };
    assert_eq!(at(45).expect("smaller").dimensions(), Some((45, 15)));
    assert_eq!(at(90).expect("as it is").dimensions(), Some((90, 30)));
    assert_eq!(at(0).err(), Some(MediaError::Size));
}

/// A shrunk picture has no dark fringe where it turns transparent: the
/// colour of the pixels that are drawn does not mix with the black under
/// the ones that are not.
#[test]
fn a_shrunk_transparent_edge_keeps_its_colour() {
    let white = RgbaImage::from_fn(99, 99, |x, _| {
        if x < 50 {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    let settings = Settings {
        max_dimension: 33,
        ..settings(true, false)
    };
    let item = Prepared::new(png_of(&white), &settings).expect("re-encoded");
    let sent = pixels_of(&item);
    assert_eq!(sent.dimensions(), (33, 33));
    for pixel in sent.pixels() {
        let [red, green, blue, alpha] = pixel.0;
        assert!(
            alpha == 0 || red.min(green).min(blue) >= 254,
            "{pixel:?} is darker than white"
        );
    }
}

/// `jpeg_quality` reaches the encoder.
#[test]
fn a_lower_quality_makes_a_smaller_photo() {
    let noise = RgbaImage::from_fn(64, 64, |x, y| {
        let v = |n: u32| (x * 37 + y * 101 + x * y * n).to_le_bytes()[0];
        Rgba([v(3), v(5), v(7), 255])
    });
    let len = |jpeg_quality| {
        let settings = Settings {
            jpeg_quality,
            ..settings(true, false)
        };
        Prepared::new(png_of(&noise), &settings)
            .expect("re-encoded")
            .len()
    };
    assert!(len(30) < len(95));
}

/// A greyscale picture with a profile of its own is converted and sent: its
/// profile describes one channel, not three (D290).
#[test]
fn a_greyscale_profile_is_converted() {
    let icc = moxcms::ColorProfile::new_gray_with_gamma(1.0)
        .encode()
        .expect("a profile encodes");
    let mut bytes = Vec::new();
    let mut encoder = PngEncoder::new(&mut bytes);
    encoder.set_icc_profile(icc).expect("a PNG takes a profile");
    encoder
        .write_image(&[0, 64, 128, 255], 4, 1, ExtendedColorType::L8)
        .expect("a PNG encodes");
    let image = prepare(ImageFormat::Png, &bytes)
        .expect("converted")
        .into_rgba8();
    let grey: Vec<u8> = image.pixels().map(|p| p.0[0]).collect();
    assert_eq!((grey[0], grey[3]), (0, 255));
    assert!(
        grey[1] > 120 && grey[2] > 170,
        "linear light is lighter in sRGB: {grey:?}"
    );
    let item = Prepared::new(bytes, &settings(true, false)).expect("re-encoded");
    assert_eq!(item.mime_type(), "image/jpeg");
}

/// The size a file declares is the one it is drawn at, read from its header:
/// turned for the four orientations that lie on their side, and for a file
/// that is only stripped, whose orientation block stays.
#[test]
fn dimensions_are_the_ones_drawn() {
    for (orientation, drawn) in [
        (1, (2, 1)),
        (2, (2, 1)),
        (3, (2, 1)),
        (4, (2, 1)),
        (5, (1, 2)),
        (6, (1, 2)),
        (7, (1, 2)),
        (8, (1, 2)),
    ] {
        let mut jpeg = Jpeg::from_bytes(jpeg_fixture().into()).expect("a JPEG");
        jpeg.set_exif(Some(exif_block(orientation, false).into()));
        let bytes = jpeg.encoder().bytes().to_vec();
        assert_eq!(
            kyubi_media::dimensions(ImageFormat::Jpeg, &bytes),
            Some(drawn),
            "orientation {orientation}"
        );
        for original_quality in [false, true] {
            let item =
                Prepared::new(bytes.clone(), &settings(true, original_quality)).expect("processed");
            assert_eq!(item.dimensions(), Some(drawn), "orientation {orientation}");
        }
    }
    assert_eq!(
        kyubi_media::dimensions(ImageFormat::Png, b"no picture"),
        None
    );
    let text = Prepared::new(b"plain text".to_vec(), &settings(true, false)).expect("as it is");
    assert_eq!(text.dimensions(), None);
    assert_eq!(text.kept_name("notes.png"), "notes.png");
}

/// The interface's own pictures are written as PNG, with nothing beside the
/// pixels.
#[test]
fn a_png_written_for_the_interface_is_clean() {
    let image = prepare(ImageFormat::Jpeg, &jpeg_fixture()).expect("decodes");
    let target = EncodeTarget {
        width: 1,
        height: 2,
        format: OutputFormat::Png,
    };
    let out = kyubi_media::encode(&image, target).expect("encodes");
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

/// A sound of each kind comes out clean, and what `lofty` does not know in it
/// is found before and gone after (D796, B807).
#[test]
fn every_kind_of_sound_comes_out_clean() {
    let mut recorder = wav_fixture();
    recorder.extend_from_slice(b"bext\x08\0\0\0MadeUpBy");
    let size = u32::try_from(recorder.len() - 8).expect("small");
    recorder[4..8].copy_from_slice(&size.to_le_bytes());
    let song = include_bytes!("corpus/song.m4a");
    let time = song.windows(4).position(|w| w == b"mvhd").expect("there") + 8;
    let mut timed = song.to_vec();
    timed[time..time + 8].copy_from_slice(b"MadeUpBy");
    assert!(kinds(&examine(&timed).inventory).contains(&FindingKind::Time));
    for bytes in [
        recorder.as_slice(),
        &timed,
        include_bytes!("corpus/sound.wav"),
        include_bytes!("corpus/song.flac"),
        include_bytes!("corpus/song.mp3"),
        include_bytes!("corpus/song.ogg"),
        song,
    ] {
        let given = examine(bytes);
        assert!(!clean(&given.inventory));
        let (_, outcome) = process(bytes, &settings(true, false)).expect("stripped");
        let Outcome::Processed {
            bytes: out,
            inventory,
        } = outcome
        else {
            panic!("a sound is stripped");
        };
        assert!(clean(&inventory), "{:?}", given.sniffed.mime);
        assert!(!out.windows(8).any(|w| w == b"MadeUpBy"));
    }
}

/// A video comes out as long as it was, with nothing left to find but what may
/// stand between its pictures, for which every video is asked about (D80, D855).
#[test]
fn a_video_comes_out_with_its_pictures_alone() {
    for bytes in [
        &include_bytes!("corpus/clip.mp4")[..],
        include_bytes!("corpus/clip.mov"),
    ] {
        let given = examine(bytes);
        for kind in [
            FindingKind::Location,
            FindingKind::Device,
            FindingKind::Time,
            FindingKind::Software,
        ] {
            assert!(kinds(&given.inventory).contains(&kind));
        }
        let (sniffed, outcome) = process(bytes, &settings(true, false)).expect("stripped");
        assert_eq!(sniffed.mime, given.sniffed.mime);
        let Outcome::Processed {
            bytes: out,
            inventory,
        } = outcome
        else {
            panic!("a video is stripped");
        };
        assert_eq!(kinds(&inventory), [FindingKind::Pictures]);
        assert_eq!(out.len(), bytes.len());
    }
}

/// Plain text has nothing to find and is sent as it is. A `WebM` video and a
/// type kyubi does not know, for which it has no parser, are asked about
/// whole, and refused where the setting says so (Q186).
#[test]
fn text_is_as_is_and_what_has_no_parser_is_asked_about() {
    let (_, text) = process(b"a line of text\n", &settings(true, false)).expect("an answer");
    assert!(matches!(text, Outcome::AsIs { .. }));
    let webm = b"\x1a\x45\xdf\xa3\x9f\x42\x82\x84webm\x42\x87\x81\x04";
    let strange = b"\x07\x00\x01 no type that kyubi knows";
    for (bytes, mime) in [(&webm[..], Some(MimeKey::Webm)), (&strange[..], None)] {
        for strip in [true, false] {
            let asks = settings(strip, false);
            let (sniffed, outcome) = process(bytes, &asks).expect("an answer");
            assert_eq!(sniffed.mime, mime);
            let Outcome::Ask { inventory, .. } = outcome else {
                panic!("it is asked about");
            };
            assert_eq!(kinds(&inventory), [FindingKind::Unknown]);
            let refuses = Settings {
                unstrippable: Unstrippable::Refuse,
                ..asks
            };
            let (_, outcome) = process(bytes, &refuses).expect("an answer");
            assert!(matches!(outcome, Outcome::Refused { .. }));
        }
    }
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

/// What kyubi reads only a part of is never called clean: a HEIC image with
/// no EXIF may hold a place in XMP, a PDF without an Info dictionary an
/// earlier revision with one, and an archive files that name their author.
/// Each gets an `Unknown` finding for the user to confirm (AT-4 of the
/// audit of 2026-12-16).
#[test]
fn a_partly_read_file_is_asked_about() {
    use lopdf::{Document, Object, dictionary};
    let mut document = Document::with_version("1.5");
    let pages = document.add_object(dictionary! {
        "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0,
    });
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    let mut pdf = Vec::new();
    document.save_to(&mut pdf).expect("written");

    let mut heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    // A `meta` box without an EXIF item: its handler and an empty item list.
    heic.extend(b"\0\0\0\x1ameta\0\0\0\0\0\0\0\x0eiinf\0\0\0\0\0\0");

    for (bytes, what) in [(pdf, "a PDF"), (heic, "a HEIC image")] {
        let found = examine(&bytes).inventory;
        assert!(found.parse_ok, "{what} reads");
        let kinds: Vec<FindingKind> = found.findings.iter().map(|f| f.kind).collect();
        assert!(kinds == [FindingKind::Unknown], "{what}");
        let (_, asked) = process(&bytes, &settings(true, false)).expect("an answer");
        assert!(matches!(asked, Outcome::Ask { .. }), "{what}");
    }
}

/// A HEIC picture that was decoded goes out as a JPEG or, where one can see
/// through it, as a WebP image, of the room's size and with nothing the file
/// said (D856). Pixels given beside any other file are not used, and with
/// cleaning off the file stays what it is.
#[test]
fn a_decoded_heic_picture_is_written_anew() {
    let mut heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    heic.extend(b"\0\0\0\x1ameta\0\0\0\0\0\0\0\x0eiinf\0\0\0\0\0\0");
    heic.extend(b"\0\0\0\x0efreeStreet");
    let red = |alpha| Pixels {
        image: RgbaImage::from_pixel(3000, 1500, Rgba([200, 30, 30, alpha])),
        own_side: None,
    };

    for (alpha, mime) in [(255, MimeKey::Jpeg), (128, MimeKey::Webp)] {
        for (original, size) in [(false, (2048, 1024)), (true, (3000, 1500))] {
            let clean = settings(true, original);
            let item = Prepared::with(heic.clone(), &clean, Some(red(alpha))).expect("made");
            assert_eq!(item.done(), Done::ReEncoded);
            assert_eq!(item.sniffed().mime, Some(mime));
            assert_eq!(item.dimensions(), Some(size));
            assert!(item.inventory().parse_ok && item.inventory().findings.is_empty());
            assert!(!item.bytes().windows(6).any(|part| part == b"Street"));
        }
    }

    let clean = settings(true, false);
    let asked = Prepared::with(heic.clone(), &clean, None).expect("an answer");
    assert_eq!(asked.done(), Done::Ask);
    // One that moves isn't made a still without a word.
    let moving = [heic.as_slice(), b"\0\0\0\x08moov"].concat();
    let asked = Prepared::with(moving, &clean, Some(red(255))).expect("an answer");
    assert_eq!(asked.done(), Done::Ask);
    let kept = Prepared::with(heic.clone(), &settings(false, false), Some(red(255)));
    assert_eq!(kept.expect("an answer").bytes(), heic);
    let other = Prepared::with(b"%PDF-1.7 hello".to_vec(), &clean, Some(red(255)));
    assert_eq!(other.expect("an answer").bytes(), b"%PDF-1.7 hello");
}
