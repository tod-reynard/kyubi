// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The decoding process itself, confined, on the pictures of
//! `kyubi-media`'s corpus: it answers what the same decoders give here.

use std::path::Path;

use image::ImageEncoder as _;
use kyubi_decoder::{Decoder, Kind, NotDecoded, Program};

fn decoder() -> Decoder {
    Decoder::new(Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into()))
}

fn corpus(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kyubi-media/tests/corpus");
    std::fs::read(dir.join(name)).expect("a file of the corpus")
}

/// A picture of the corpus, decoded in this process.
#[expect(clippy::disallowed_methods, reason = "kyubi-media's corpus")]
fn decode(kind: Kind, side: u32, file: &[u8]) -> kyubi_decoder::Decoded {
    kyubi_decoder::decode(kind, side, file).expect("the corpus decodes")
}

#[test]
fn it_shows_every_format_as_it_is() {
    let decoder = decoder();
    for name in [
        "photo-camera.jpg",
        "plain.png",
        "animated.gif",
        "still.webp",
        "animated.webp",
    ] {
        let file = corpus(name);
        for (kind, side) in [
            (Kind::Avatar, 96),
            (Kind::Thumbnail, 720),
            (Kind::Preview, 640),
        ] {
            let here = decode(kind, side, &file);
            let there = decoder.picture(kind, side, &file);
            let moves = kind == Kind::Preview && name.starts_with("animated");
            assert_eq!(here.moves, moves, "{name} as {kind:?}");
            assert!(there == Ok(here), "{name} as {kind:?}");
        }
    }
}

/// Noise that no format makes small: `width` by `height` pixels of
/// `channels` bytes.
fn noise(width: u32, height: u32, channels: u32) -> Vec<u8> {
    let mut state = 1_u32;
    (0..width * height * channels)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        })
        .collect()
}

/// A camera's photos fit in the memory a process has, at the largest side
/// kyubi asks for: the viewer's, from `kyubi_matrix::account::downloads`
/// (B862). They are turned and carry a colour profile, both of which take a
/// copy.
#[test]
fn large_photos_are_shown_in_the_viewer() {
    const VIEWER: u32 = 4096;
    // For a build without optimisation. That one with it is quick enough is
    // the cost example's to show.
    let decoder = Decoder::new(
        Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into())
            .with_limit(std::time::Duration::from_secs(120)),
    );
    let turned =
        [b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".as_slice()].concat();
    let colours = moxcms::ColorProfile::new_display_p3()
        .encode()
        .expect("a profile encodes");
    for (width, height) in [(5200, 3900), (8160, 6120)] {
        let mut file = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 60);
        encoder
            .set_exif_metadata(turned.clone())
            .expect("JPEG has Exif");
        encoder
            .set_icc_profile(colours.clone())
            .expect("JPEG has a profile");
        encoder
            .encode(
                &noise(width, height, 3),
                width,
                height,
                image::ExtendedColorType::Rgb8,
            )
            .expect("a JPEG encodes");
        let shown = decoder
            .picture(Kind::Preview, VIEWER, &file)
            .map(|decoded| decoded.image.dimensions());
        assert_eq!(shown, Ok((3072, VIEWER)), "{width} by {height}");
    }
}

#[test]
fn it_refuses_what_is_no_picture_and_goes_on() {
    let decoder = decoder();
    let cut = {
        let mut file = corpus("plain.png");
        file.truncate(file.len() / 2);
        file
    };
    for file in [Vec::new(), corpus("notes.txt"), corpus("clip.mp4"), cut] {
        assert_eq!(
            decoder.picture(Kind::Preview, 640, &file),
            Err(NotDecoded::Refused)
        );
    }
    decoder
        .picture(Kind::Preview, 640, &corpus("plain.png"))
        .expect("the next file is shown");
}

/// Many at once, more than may be in hand.
#[test]
fn everyone_who_asks_gets_their_own() {
    let decoder = decoder();
    std::thread::scope(|scope| {
        for name in ["photo-camera.jpg", "plain.png", "still.webp"].repeat(6) {
            let decoder = decoder.clone();
            scope.spawn(move || {
                let file = corpus(name);
                let here = decode(Kind::Avatar, 96, &file);
                let there = decoder.picture(Kind::Avatar, 96, &file);
                let size = there.as_ref().map(|decoded| decoded.image.dimensions());
                assert!(there == Ok(here), "{name} came as {size:?}");
            });
        }
    });
}
