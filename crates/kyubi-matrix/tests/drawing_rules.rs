// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what the core decides about received SVG pictures (component 161
//! of verification.md, DS-1 to DS-3, DS-6 and DS-7, and PI-10 of component
//! 82), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The expected values come from D930 and D931, by neither Verus role and by
//! somebody who had read the contracts and not the specification functions
//! (D77). DS-4 is held by the types, and its doctests stand beside them.

use kyubi_core::decoding::drawing::{
    DrawingRequest, declares_drawing, is_drawing, request_drawing,
};
use kyubi_core::decoding::{DecodePermit, PROTOCOL, ProcessReport, Starts, started};
use kyubi_core::egress::{
    PreviewFetch, PreviewFile, PreviewImage, PreviewOver, SenderThumbnail, preview_fetch,
    preview_limit, preview_over,
};
use kyubi_core::media_limits::MediaLimits;

const MIB: u64 = 1_048_576;
const ITSELF: PreviewFetch = PreviewFetch::Fetch(PreviewFile::Drawing);

/// The permit for a process that could do nothing it tried.
fn permit() -> DecodePermit {
    let report = ProcessReport {
        protocol: PROTOCOL,
        reads_files: false,
        writes_files: false,
        network: false,
        programs: false,
        parent: false,
        new_code: false,
    };
    let (_, permit) = started(Starts::none(), Some(report), 0);
    permit.expect("a confined process gets one")
}

fn asked(side: u32) -> DrawingRequest {
    request_drawing(permit(), side, 1, &MediaLimits::defaults())
        .expect("a small file may be asked for")
}

/// "At most 1 MiB", at the sides a picture may be asked for.
#[test]
fn a_file_of_at_most_one_mebibyte_may_be_drawn() {
    for (side, bytes, may) in [
        (640, 0, true),
        (640, 452_000, true),
        (640, MIB - 1, true),
        (640, MIB, true),
        (640, MIB + 1, false),
        (640, 5 * MIB, false),
        (640, u64::MAX, false),
        (2560, MIB, true),
        (8192, MIB, true),
        (8193, 1, false),
        (u32::MAX, 1, false),
    ] {
        let request = request_drawing(permit(), side, bytes, &MediaLimits::defaults());
        assert_eq!(request.is_some(), may, "{side} px, {bytes} bytes");
        if let Some(request) = request {
            assert_eq!((request.side(), request.bytes()), (side, bytes));
        }
    }
}

/// "The longer side is what was asked for ... and an answer of another size
/// is not believed". Four bytes follow for each pixel.
#[test]
fn an_answer_has_the_side_that_was_asked_for() {
    for (side, width, height, fits) in [
        (640, 640, 640, true),
        (640, 640, 480, true),
        (640, 480, 640, true),
        (640, 640, 1, true),
        (640, 1, 640, true),
        (640, 640, 0, false),
        (640, 0, 640, false),
        (640, 0, 0, false),
        (640, 639, 639, false),
        (640, 24, 24, false),
        (640, 641, 640, false),
        (640, 640, 641, false),
        (640, u32::MAX, u32::MAX, false),
        (2560, 2560, 1440, true),
        (2560, 640, 480, false),
        (8192, 8192, 8192, true),
        (1, 1, 1, true),
    ] {
        let expected = fits.then(|| 4 * u64::from(width) * u64::from(height));
        let bytes = asked(side).answer_bytes(width, height);
        assert_eq!(bytes, expected, "{side} px: {width} by {height}");
    }
}

/// "It allows two seconds".
#[test]
fn a_drawing_has_two_seconds() {
    for side in [1, 640, 2560] {
        assert_eq!(asked(side).limit_ms(), 2_000);
    }
}

/// "`image/svg+xml`, in any letter case and with or without parameters".
#[test]
fn the_declared_type_says_that_an_image_is_a_drawing() {
    for (declared, is) in [
        ("image/svg+xml", true),
        ("IMAGE/SVG+XML", true),
        ("Image/Svg+Xml", true),
        ("image/svg+xml;charset=utf-8", true),
        ("image/svg+xml ; charset=\"utf-8\"; q=1", true),
        ("", false),
        ("image/svg", false),
        ("image/svg+xm", false),
        ("image/svg+xmlx", false),
        ("image/svg-xml", false),
        ("image/ svg+xml", false),
        ("ximage/svg+xml", false),
        ("image/png", false),
        ("image/png;image/svg+xml", false),
        ("text/xml", false),
        ("application/svg+xml", false),
        // A letter that is an s only when case is folded by Unicode.
        ("image/\u{17f}vg+xml", false),
    ] {
        assert_eq!(declares_drawing(declared), is, "{declared:?}");
    }
}

/// "where its first byte is `<`, after a UTF-8 byte order mark and XML's
/// white space if there are any". A packed one is tested in `limits_rules`.
#[test]
fn the_first_byte_says_that_a_file_is_a_drawing() {
    let cases: [(&[u8], bool); 22] = [
        (b"<svg/>", true),
        (b"<", true),
        (b"<?xml version=\"1.0\"?><svg/>", true),
        (b" \t\r\n<svg/>", true),
        (b"\xef\xbb\xbf<svg/>", true),
        (b"\xef\xbb\xbf\n <svg/>", true),
        (b"<\0\xff", true),
        (b"", false),
        (b" ", false),
        (b"\xef\xbb\xbf", false),
        (b"\xef\xbb<svg/>", false),
        (b"\n\xef\xbb\xbf<svg/>", false),
        (b"\xef\xbb\xbf\xef\xbb\xbf<svg/>", false),
        (b"\x0c<svg/>", false),
        (b"\0<svg/>", false),
        (b"\xc2\xa0<svg/>", false),
        (b"\xff\xfe<\0s\0", false),
        (b"svg <svg/>", false),
        (b"\x89PNG\r\n\x1a\n", false),
        (b"GIF89a<", false),
        (b"\xff\xd8\xff<", false),
        (b"\x1f\x8b<", false),
    ];
    for (file, is) in cases {
        for fetch in [
            ITSELF,
            PreviewFetch::Fetch(PreviewFile::Image),
            PreviewFetch::Fetch(PreviewFile::SenderThumbnail),
            PreviewFetch::Stored,
        ] {
            assert_eq!(is_drawing(fetch, file), is, "{:?}", file.escape_ascii());
        }
        // "What a homeserver sends as its thumbnail is never drawn".
        let served = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
        assert!(!is_drawing(served, file), "{:?}", file.escape_ascii());
    }
}

/// "Everything else goes the way of pictures": every other first byte, and
/// every one after a byte order mark.
#[test]
fn no_other_first_byte_is_a_drawings() {
    for first in 0..=u8::MAX {
        let space = matches!(first, b' ' | b'\t' | b'\n' | b'\r');
        for before in [b"".as_slice(), b"\xef\xbb\xbf"] {
            let file = [before, &[first, b'?']].concat();
            assert_eq!(is_drawing(ITSELF, &file), first == b'<', "{first:#x}");
            let file = [before, &[first, b'<']].concat();
            assert_eq!(
                is_drawing(ITSELF, &file),
                first == b'<' || space,
                "{first:#x}"
            );
        }
    }
}

/// "The drawing itself is fetched, encrypted or not and whatever thumbnail
/// there is", unless it is declared larger than 1 MiB, "and a click changes
/// nothing". The account's own upload is read from its store.
#[test]
fn a_drawing_is_fetched_itself_or_is_too_large() {
    let thumbnails = [
        SenderThumbnail::Absent,
        SenderThumbnail::Plain,
        SenderThumbnail::Encrypted { size: None },
        SenderThumbnail::Encrypted { size: Some(1000) },
        SenderThumbnail::Encrypted {
            size: Some(9 * MIB),
        },
        SenderThumbnail::Encrypted {
            size: Some(u64::MAX),
        },
    ];
    let sizes = [
        (None, ITSELF),
        (Some(0), ITSELF),
        (Some(300), ITSELF),
        (Some(MIB), ITSELF),
        (Some(MIB + 1), PreviewFetch::TooLarge),
        (Some(9 * MIB), PreviewFetch::TooLarge),
        (Some(u64::MAX), PreviewFetch::TooLarge),
    ];
    for thumbnail in thumbnails {
        for (size, expected) in sizes {
            for (encrypted, clicked) in [(false, false), (false, true), (true, false), (true, true)]
            {
                let image = PreviewImage {
                    pending: false,
                    encrypted,
                    thumbnail,
                    size,
                    drawing: true,
                    clicked,
                };
                assert_eq!(
                    preview_fetch(&image, &MediaLimits::defaults()),
                    expected,
                    "{image:?}"
                );
                let pending = PreviewImage {
                    pending: true,
                    ..image
                };
                assert_eq!(
                    preview_fetch(&pending, &MediaLimits::defaults()),
                    PreviewFetch::Stored,
                    "{pending:?}"
                );
            }
        }
    }
}

/// "One whose body is larger is refused", and no click is asked for.
#[test]
fn a_body_over_one_mebibyte_is_refused() {
    for clicked in [false, true] {
        assert_eq!(
            preview_limit(ITSELF, clicked, &MediaLimits::defaults()),
            MIB
        );
        for body in [MIB + 1, 9 * MIB, u64::MAX] {
            assert_eq!(
                preview_over(ITSELF, clicked, body, &MediaLimits::defaults()),
                PreviewOver::TooLarge
            );
        }
    }
}
