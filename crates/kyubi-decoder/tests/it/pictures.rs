// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The decoding process itself, confined, on the pictures of
//! `kyubi-media`'s corpus: it answers what the same decoders give here.

use std::path::Path;

use kyubi_decoder::{Decoder, Kind, NotDecoded, Program, decode};

fn decoder() -> Decoder {
    Decoder::new(Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into()))
}

fn corpus(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kyubi-media/tests/corpus");
    std::fs::read(dir.join(name)).expect("a file of the corpus")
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
            let here = decode(kind, side, &file).expect("the corpus decodes");
            let there = decoder.picture(kind, side, file.clone());
            assert!(there == Ok(here), "{name} as {kind:?}");
        }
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
            decoder.picture(Kind::Preview, 640, file),
            Err(NotDecoded::Refused)
        );
    }
    decoder
        .picture(Kind::Preview, 640, corpus("plain.png"))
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
                let here = decode(Kind::Avatar, 96, &file).expect("the corpus decodes");
                let there = decoder.picture(Kind::Avatar, 96, file);
                let size = there.as_ref().map(image::RgbaImage::dimensions);
                assert!(there == Ok(here), "{name} came as {size:?}");
            });
        }
    });
}
