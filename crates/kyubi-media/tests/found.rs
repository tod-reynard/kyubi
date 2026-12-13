// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of which parts of an image are findings (component
//! 17 of verification.md, AT-24 and AT-25), written by neither Verus role
//! ([D77](../../../docs/architecture.md#decision-records)). The expected
//! values come from privacy-and-security.md (Images: what leaks and what a
//! strip drops), the owner's answer to Q187 (D80: every part a strip leaves
//! out is a finding, but a benign header such as JFIF's `APP0` is not, and
//! the re-encode runs the keep list over its own output) and the JFIF
//! header's layout, written out by hand; never from the specification's
//! functions.
//!
//! Left out until [Q297](../../../docs/open-questions.md#for-the-user) is
//! answered: a JFIF header of another version or density than real encoders
//! write, a second benign header in one file, and a benign header after the
//! end of the image. No test here puts any of them to the core.

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, Rgb, RgbImage};
use kyubi_core::attachment::{
    GifBlock, Verdict, found_places, gif_verdict, jpeg_benign, jpeg_verdict, kept_places,
    png_verdict, webp_verdict,
};

/// One part of a JPEG file: a marker and its segment's data, without the
/// two length bytes, or (`None`) the bytes after the end-of-image marker.
type Part<'a> = (Option<u8>, &'a [u8]);

/// The parts of a JPEG file, read by the layout of the JPEG standard: the
/// start-of-image marker, then marker segments, the entropy-coded data after
/// a start-of-scan segment, and the end-of-image marker. The start of image
/// is not a part; whatever follows the end of image is one more.
fn jpeg_parts(bytes: &[u8]) -> Vec<Part<'_>> {
    assert_eq!(bytes[..2], [0xFF, 0xD8], "a JPEG starts with SOI");
    let mut parts = Vec::new();
    let mut at = 2;
    while at < bytes.len() {
        assert_eq!(bytes[at], 0xFF, "a marker at {at}");
        while bytes[at] == 0xFF {
            at += 1;
        }
        let marker = bytes[at];
        at += 1;
        if marker == 0xD9 {
            parts.push((Some(marker), &[][..]));
            if at < bytes.len() {
                parts.push((None, &bytes[at..]));
            }
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            parts.push((Some(marker), &[][..]));
            continue;
        }
        let length = usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]));
        parts.push((Some(marker), &bytes[at + 2..at + length]));
        at += length;
        if marker == 0xDA {
            // Entropy-coded data runs to the next marker that is neither a
            // stuffed zero nor a restart marker.
            while !(bytes[at] == 0xFF
                && bytes[at + 1] != 0x00
                && !(0xD0..=0xD7).contains(&bytes[at + 1]))
            {
                at += 1;
            }
        }
    }
    parts
}

/// The verdict on each part and whether it is benign, as the shell is to
/// ask them: `jpeg_verdict` and `jpeg_benign` for each segment, and a drop,
/// never benign, for the bytes after the end.
fn ask(parts: &[Part<'_>]) -> (Vec<Verdict>, Vec<bool>) {
    parts
        .iter()
        .map(|(marker, data)| match marker {
            Some(marker) => (jpeg_verdict(*marker, data), jpeg_benign(*marker, data)),
            None => (Verdict::Drop, false),
        })
        .unzip()
}

/// The JFIF header without a thumbnail, as the JFIF specification lays it
/// out: `JFIF` and a zero byte, the version (two bytes), the density unit,
/// the horizontal and vertical densities (two bytes each), and the width and
/// the height of a thumbnail, both 0.
fn is_jfif_header(marker: Option<u8>, data: &[u8]) -> bool {
    marker == Some(0xE0) && data.len() == 14 && data.starts_with(b"JFIF\0") && data[12..] == [0, 0]
}

/// The findings of a real JPEG file, written by hand from the design: every
/// application segment (`APP0` to `APP15`) but the JFIF header and an
/// `APP14` "Adobe" segment, every comment, and everything after the end of
/// the image. The files this is used on hold at most one `APP0`.
fn findings_by_hand(parts: &[Part<'_>]) -> Vec<usize> {
    let mut ended = false;
    let mut found = Vec::new();
    for (place, (marker, data)) in parts.iter().enumerate() {
        let finding = match marker {
            _ if ended => true,
            Some(0xE0) => !is_jfif_header(*marker, data),
            Some(0xEE) => !data.starts_with(b"Adobe"),
            None | Some(0xE1..=0xEF | 0xFE) => true,
            Some(_) => false,
        };
        if finding {
            found.push(place);
        }
        if *marker == Some(0xD9) {
            ended = true;
        }
    }
    found
}

fn corpus(file: &str) -> Vec<u8> {
    let path = format!("{}/tests/corpus/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("the corpus file is there")
}

/// The JFIF header as real encoders write it is benign, and a JPEG that
/// carries nothing else a strip leaves out has no finding: with stripping
/// off it is not asked about (Q187). The encoders: `image`'s, which the
/// re-encode uses, and ffmpeg's (the corpus's `photo-encoder.jpg`, which also
/// holds ffmpeg's comment). The corpus's camera photo and motion photo,
/// which `ExifTool` and the shell filled, have their findings listed by hand.
#[test]
fn at24_at25_jfif_headers_as_real_encoders_write_them() {
    // `image`'s encoder, at the default quality of D85.
    let picture = RgbImage::from_fn(17, 9, |x, y| {
        let byte = |value: u32| u8::try_from(value).expect("below 256");
        Rgb([byte(x * 15), byte(y * 28), byte((x + y) * 9)])
    });
    let mut written = Vec::new();
    DynamicImage::ImageRgb8(picture)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut written, 85))
        .expect("image's encoder writes the picture");
    let parts = jpeg_parts(&written);
    let headers: Vec<_> = parts.iter().filter(|(m, _)| *m == Some(0xE0)).collect();
    assert_eq!(headers.len(), 1, "image's encoder writes one APP0");
    let (marker, data) = headers[0];
    assert!(is_jfif_header(*marker, data), "a JFIF header: {data:?}");
    assert!(jpeg_benign(0xE0, data), "image's JFIF header is benign");
    let (verdicts, benign) = ask(&parts);
    assert!(
        verdicts.contains(&Verdict::Drop),
        "the strip drops the header"
    );
    assert_eq!(found_places(&verdicts, &benign), Vec::<usize>::new());

    // ffmpeg's encoder: its JFIF header passes, its comment is a finding.
    let bytes = corpus("photo-encoder.jpg");
    let parts = jpeg_parts(&bytes);
    let jfif = parts
        .iter()
        .position(|(m, d)| is_jfif_header(*m, d))
        .expect("ffmpeg writes a JFIF header");
    assert!(jpeg_benign(0xE0, parts[jfif].1), "ffmpeg's JFIF header");
    let comments: Vec<usize> = (0..parts.len())
        .filter(|&i| parts[i].0 == Some(0xFE))
        .collect();
    assert_eq!(comments.len(), 1, "ffmpeg's comment");
    let (verdicts, benign) = ask(&parts);
    assert_eq!(found_places(&verdicts, &benign), comments);
    assert_eq!(findings_by_hand(&parts), comments);

    // The camera photo: EXIF with a thumbnail, XMP and a comment, beside
    // ffmpeg's JFIF header; each of them but the header is a finding.
    for (file, after_end) in [("photo-camera.jpg", false), ("photo-motion.jpg", true)] {
        let bytes = corpus(file);
        let parts = jpeg_parts(&bytes);
        let app0 = parts.iter().filter(|(m, _)| *m == Some(0xE0)).count();
        assert!(app0 <= 1, "{file}: no second APP0 (Q297)");
        let (verdicts, benign) = ask(&parts);
        let found = found_places(&verdicts, &benign);
        let by_hand = findings_by_hand(&parts);
        assert!(!by_hand.is_empty(), "{file} has findings");
        assert_eq!(found, by_hand, "{file}");
        if let Some(jfif) = parts.iter().position(|(m, d)| is_jfif_header(*m, d)) {
            assert!(!found.contains(&jfif), "{file}: the JFIF header");
        }
        // The video after the motion photo's end is a finding.
        assert_eq!(
            parts.last().is_some_and(|(m, _)| m.is_none()),
            after_end,
            "{file}"
        );
        if after_end {
            assert_eq!(found.last(), Some(&(parts.len() - 1)), "{file}");
        }
    }
}

/// AT-24 against segments written out by hand: the JFIF header the JFIF
/// specification lays out (version 1.02, no density unit, a 1:1 aspect)
/// is benign; a header that holds a thumbnail, a JFXX thumbnail extension,
/// and the EXIF, XMP, ICC, IPTC and comment segments the design names among
/// what leaks are not.
#[test]
fn at24_jfif_headers_and_other_segments_written_by_hand() {
    let header: [u8; 14] = [
        b'J', b'F', b'I', b'F', 0, // identifier
        1, 2, // version 1.02
        0, // no unit: the densities are an aspect ratio
        0, 1, 0, 1, // 1:1
        0, 0, // no thumbnail
    ];
    assert!(jpeg_benign(0xE0, &header));
    // `image`'s and ffmpeg's settings for the same header, by hand: 1.01
    // with 72 dots an inch, the libjpeg default.
    let libjpeg: [u8; 14] = [b'J', b'F', b'I', b'F', 0, 1, 1, 1, 0, 72, 0, 72, 0, 0];
    assert!(jpeg_benign(0xE0, &libjpeg));

    // A 2x2 thumbnail of RGB bytes after the header: a picture, which may
    // show what a crop took away.
    let mut thumbnail = header.to_vec();
    thumbnail[12] = 2;
    thumbnail[13] = 2;
    thumbnail.extend_from_slice(&[0x80; 12]);
    assert!(!jpeg_benign(0xE0, &thumbnail));

    // A JFXX extension holding a JPEG thumbnail.
    let mut jfxx = b"JFXX\0\x10".to_vec();
    jfxx.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xD9]);
    assert!(!jpeg_benign(0xE0, &jfxx));

    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08".to_vec();
    exif.extend_from_slice(&[0, 0]);
    let xmp = b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>".to_vec();
    let icc = b"ICC_PROFILE\0\x01\x01profile".to_vec();
    let iptc = b"Photoshop 3.0\08BIM\x04\x04\0\0\0\0\0\0".to_vec();
    let comment = b"Corpus comment".to_vec();
    for (marker, data) in [
        (0xE1, &exif),
        (0xE1, &xmp),
        (0xE2, &icc),
        (0xED, &iptc),
        (0xFE, &comment),
    ] {
        assert!(!jpeg_benign(marker, data), "{marker:#04x}");
    }
    // The header's bytes under another marker than APP0 are not the
    // header: an EXIF segment or a comment that holds them is still a
    // finding.
    assert!(!jpeg_benign(0xE1, &header));
    assert!(!jpeg_benign(0xFE, &header));
}

/// Every list of up to five parts in which every part is kept, dropped or
/// ends the file, against the design's rule written out apart: a part is a
/// finding exactly when it stands after the part that ends the file, or a
/// strip drops it and it is not the benign header. At most one part is
/// flagged benign, and only before the end (a second one, or one after the
/// end, is Q297's).
#[test]
fn at25_every_list_of_up_to_five_parts() {
    const VERDICTS: [Verdict; 3] = [Verdict::Keep, Verdict::Drop, Verdict::End];
    let mut lists: Vec<Vec<Verdict>> = vec![Vec::new()];
    let mut all = vec![Vec::new()];
    for _ in 0..5 {
        lists = lists
            .iter()
            .flat_map(|list| {
                VERDICTS.iter().map(move |verdict| {
                    let mut longer = list.clone();
                    longer.push(*verdict);
                    longer
                })
            })
            .collect();
        all.extend(lists.iter().cloned());
    }
    assert_eq!(all.len(), 1 + 3 + 9 + 27 + 81 + 243);

    let mut with_findings = 0_u32;
    for verdicts in &all {
        let end = verdicts
            .iter()
            .position(|v| *v == Verdict::End)
            .unwrap_or(verdicts.len());
        // No part flagged, or one part before the end.
        let flagged = std::iter::once(None).chain((0..end).map(Some));
        for flag in flagged {
            let benign: Vec<bool> = (0..verdicts.len()).map(|i| Some(i) == flag).collect();
            let expected: Vec<usize> = (0..verdicts.len())
                .filter(|&i| i > end || (verdicts[i] == Verdict::Drop && Some(i) != flag))
                .collect();
            let found = found_places(verdicts, &benign);
            assert_eq!(found, expected, "{} flagged {flag:?}", show(verdicts));
            if !found.is_empty() {
                with_findings += 1;
            }
        }
    }
    assert!(with_findings > 500, "{with_findings}");
}

fn show(verdicts: &[Verdict]) -> String {
    verdicts
        .iter()
        .map(|v| match v {
            Verdict::Keep => 'K',
            Verdict::Drop => 'D',
            Verdict::End => 'E',
        })
        .collect()
}

/// The re-encode runs the keep list over its own output (Q187), so that
/// output holds no finding: for every list of up to five parts, the parts
/// `kept_places` names, in their order, have none. The list as given has
/// the findings the design's rule names.
#[test]
fn at25_the_keep_lists_output_has_no_finding() {
    const VERDICTS: [Verdict; 3] = [Verdict::Keep, Verdict::Drop, Verdict::End];
    let mut checked = 0_u32;
    for length in 0..=5_u32 {
        for code in 0..3_u32.pow(length) {
            let verdicts: Vec<Verdict> = (0..length)
                .map(|place| {
                    let digit = usize::try_from(code / 3_u32.pow(place) % 3).expect("0 to 2");
                    VERDICTS[digit]
                })
                .collect();
            let none = vec![false; verdicts.len()];
            let end = verdicts
                .iter()
                .position(|v| *v == Verdict::End)
                .unwrap_or(verdicts.len());
            let before: Vec<usize> = (0..verdicts.len())
                .filter(|&i| i > end || verdicts[i] == Verdict::Drop)
                .collect();
            assert_eq!(
                found_places(&verdicts, &none),
                before,
                "{}",
                show(&verdicts)
            );
            let output: Vec<Verdict> = kept_places(&verdicts)
                .into_iter()
                .map(|i| verdicts[i])
                .collect();
            let none = vec![false; output.len()];
            assert_eq!(
                found_places(&output, &none),
                Vec::<usize>::new(),
                "{} kept as {}",
                show(&verdicts),
                show(&output)
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 1 + 3 + 9 + 27 + 81 + 243);
}

/// Files of other formats, their parts named as the files hold them and
/// their findings listed by hand from the design's lists of what a strip
/// drops: no part of a PNG, a WebP or a GIF is benign.
#[test]
fn at25_png_webp_and_gif_files_of_known_parts() {
    // A screenshot: text chunks, EXIF, a time, a density and a profile
    // beside the image, and bytes after `IEND`.
    let png: [&[u8]; 11] = [
        b"IHDR", b"tEXt", b"iTXt", b"eXIf", b"sRGB", b"pHYs", b"tIME", b"iCCP", b"IDAT", b"IEND",
        b"IDAT",
    ];
    let verdicts: Vec<Verdict> = png.iter().copied().map(png_verdict).collect();
    let none = vec![false; png.len()];
    assert_eq!(found_places(&verdicts, &none), vec![1, 2, 3, 5, 6, 7, 10]);

    // A WebP with its extended header, a profile, an animation and EXIF and
    // XMP chunks.
    let webp: [&[u8]; 7] = [
        b"VP8X", b"ICCP", b"ANIM", b"ANMF", b"ALPH", b"EXIF", b"XMP ",
    ];
    let verdicts: Vec<Verdict> = webp.iter().copied().map(webp_verdict).collect();
    let none = vec![false; webp.len()];
    assert_eq!(found_places(&verdicts, &none), vec![1, 5, 6]);

    // An animated GIF: the loop extension, a comment, a graphic control
    // extension, an image, another application's extension, the trailer
    // and an image after it.
    let block = |introducer, label, application| GifBlock {
        introducer,
        label,
        application,
    };
    let gif = [
        block(0x21, 0xFF, b"NETSCAPE2.0"),
        block(0x21, 0xFE, b""),
        block(0x21, 0xF9, b""),
        block(0x2C, 0, b""),
        block(0x21, 0xFF, b"XMP DataXMP"),
        block(0x3B, 0, b""),
        block(0x2C, 0, b""),
    ];
    let verdicts: Vec<Verdict> = gif.iter().copied().map(gif_verdict).collect();
    let none = vec![false; gif.len()];
    assert_eq!(found_places(&verdicts, &none), vec![1, 4, 6]);
}
