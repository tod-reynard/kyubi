// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Animations that play from a process of their own (D752): what the real
//! one gives, and what kyubi makes of one that lies, hangs or falls over
//! ([verification.md §153](../../../../docs/verification.md), the shell's
//! half of DC-3 to DC-5 and DC-10).

use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::png::PngEncoder;
use image::{Delay, ExtendedColorType, Frame, ImageEncoder as _, Rgba, RgbaImage};
use kyubi_core::animation::frame_time;
use kyubi_decoder::film::{Answer, Opening, Player, Which};
use kyubi_decoder::{Decoder, NotDecoded, Program};
use kyubi_media::animation::Answer as Decoded;

fn decoder() -> Decoder {
    Decoder::new(Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into()))
}

fn hostile() -> Decoder {
    let program = Program::at(env!("CARGO_BIN_EXE_kyubi-decoder-hostile").into())
        .with_arg("honest")
        .with_limit(Duration::from_secs(2));
    Decoder::new(program)
}

fn plays(decoder: &Decoder, file: &[u8]) -> Player {
    match decoder.film(file) {
        Ok(Opening::Plays(player)) => player,
        other => panic!("it plays, and is not {other:?}"),
    }
}

/// The answer, or nothing where no more come.
fn answer(player: &Player, which: Which, size: (u32, u32)) -> Option<Answer> {
    let (done, answered) = channel();
    player.ask(which, size, move |answer| {
        done.send(answer).expect("the test waits");
    });
    match answered.recv_timeout(Duration::from_secs(60)) {
        Ok(answer) => Some(answer),
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => panic!("the player hangs"),
    }
}

/// The size and the time of a frame.
fn frame(answer: Option<Answer>) -> Option<((u32, u32), u32)> {
    match answer {
        Some(Answer::Frame(shown)) => Some((shown.bgra.dimensions(), shown.lasts)),
        _ => None,
    }
}

fn gif(size: (u32, u32), shades: &[u8], repeat: Repeat) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = GifEncoder::new(&mut file);
    encoder.set_repeat(repeat).expect("a GIF takes a count");
    for &shade in shades {
        let pixels = RgbaImage::from_pixel(size.0, size.1, Rgba([shade, 0, 0, 255]));
        let frame = Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(70, 1));
        encoder.encode_frame(frame).expect("a frame encodes");
    }
    drop(encoder);
    file
}

fn corpus(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kyubi-media/tests/corpus");
    std::fs::read(dir.join(name)).expect("a file of the corpus")
}

/// A real file plays in its confined process as it does in this one, frame by
/// frame, over its end and in every size.
#[test]
fn it_plays_as_it_would_here() {
    let decoder = decoder();
    for file in [
        gif((8, 6), &[40, 120, 200], Repeat::Infinite),
        corpus("animated.gif"),
        corpus("animated.webp"),
    ] {
        let there = plays(&decoder, &file);
        let mut here = kyubi_decoder::film(file.clone().into())
            .expect("the file opens")
            .expect("the file moves");
        assert_eq!(there.size(), here.size());
        let (width, height) = here.size();
        for size in [
            (width, height),
            (3, 2),
            (1, 1),
            (u32::MAX, u32::MAX),
            (0, 0),
        ] {
            for which in [Which::Next, Which::Again, Which::Next] {
                match (answer(&there, which, size), here.frame(which, size)) {
                    (Some(Answer::Frame(a)), Decoded::Frame(b)) => {
                        assert_eq!(a.lasts, frame_time(b.stated_ms));
                        assert!(a.bgra == b.bgra);
                    }
                    (Some(Answer::Ended), Decoded::Ended) => {}
                    _ => panic!("the two differ"),
                }
            }
        }
    }
}

/// What is no animation is said to be none, and no process stays.
#[test]
fn what_does_not_move_is_said_not_to() {
    let decoder = decoder();
    for name in ["plain.png", "still.webp"] {
        let opened = decoder.film(&corpus(name));
        assert!(matches!(opened, Ok(Opening::Still)), "{name}: {opened:?}");
    }
    for name in ["notes.txt", "clip.mp4"] {
        let opened = decoder.film(&corpus(name));
        assert!(
            matches!(opened, Err(NotDecoded::Refused)),
            "{name}: {opened:?}"
        );
    }
    let mut large = gif((4, 4), &[1, 2], Repeat::Infinite);
    // The GIF's canvas, after its signature: 3841 by 2160.
    large[6..10].copy_from_slice(&[0x01, 0x0f, 0x70, 0x08]);
    let opened = decoder.film(&large);
    assert!(matches!(opened, Ok(Opening::TooLarge)), "{opened:?}");
    let opened = Decoder::default().film(&large);
    assert!(matches!(opened, Err(NotDecoded::Unavailable)));
}

/// A chunk of a PNG file.
fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = u32::MAX;
    for byte in kind.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    let len = u32::try_from(data.len()).expect("a short chunk");
    [&len.to_be_bytes()[..], &kind, data, &(!crc).to_be_bytes()].concat()
}

/// An APNG of the largest size that plays, whose frames are blended over each
/// other, in a file of almost 64 MiB.
fn largest() -> Vec<u8> {
    let (width, height) = (3840_u32, 2160_u32);
    let mut still = Vec::new();
    PngEncoder::new(&mut still)
        .write_image(
            RgbaImage::from_pixel(width, height, Rgba([9, 90, 200, 128])).as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        )
        .expect("a PNG encodes");
    let data = {
        let (mut at, mut data) = (8, Vec::new());
        while let Some(head) = still.get(at..at + 8) {
            let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            if &head[4..] == b"IDAT" {
                data.extend_from_slice(&still[at + 8..at + 8 + len]);
            }
            at += len + 12;
        }
        data
    };
    // Up to the end of IHDR.
    let mut file = still[..33].to_vec();
    file.extend(chunk(*b"acTL", &[0, 0, 0, 3, 0, 0, 0, 0]));
    file.extend(chunk(*b"IDAT", &data));
    let mut order = 0_u32;
    for _ in 0..3 {
        let mut control = Vec::new();
        for value in [order, width, height, 0, 0] {
            control.extend_from_slice(&value.to_be_bytes());
        }
        // A tenth of a second; put back what was there before, and blend.
        control.extend_from_slice(&[0, 1, 0, 10, 2, 1]);
        file.extend(chunk(*b"fcTL", &control));
        let pixels = [&(order + 1).to_be_bytes()[..], &data].concat();
        file.extend(chunk(*b"fdAT", &pixels));
        order += 2;
    }
    // The rest of the file is of no use, and held all the same.
    file.extend(chunk(*b"kyBu", &vec![7; 60 << 20]));
    file.extend(chunk(*b"IEND", &[]));
    file
}

/// The largest animation there may be fits in the memory its process has.
#[test]
fn the_largest_one_fits_in_its_memory() {
    let player = plays(&decoder(), &largest());
    assert_eq!(player.size(), (3840, 2160));
    let kept = [(2000, 1125); 7];
    let changing = [(3840, 2160), (1920, 1080), (3840, 2160), (320, 180)];
    for size in kept.into_iter().chain(changing) {
        let shown = frame(answer(&player, Which::Next, size));
        assert_eq!(shown, Some((size, 100)));
    }
}

/// A process that is opened as something no animation is hands out nothing.
#[test]
fn a_size_that_may_not_be_is_not_believed() {
    let decoder = hostile();
    for file in ["nothing", "endless", "many", "long", "large"] {
        let opened = decoder.film(file.as_bytes());
        assert!(
            matches!(opened, Ok(Opening::TooLarge)),
            "{file}: {opened:?}"
        );
    }
    let opened = decoder.film(b"still");
    assert!(matches!(opened, Ok(Opening::Still)), "{opened:?}");
    let opened = decoder.film(b"refuse");
    assert!(matches!(opened, Err(NotDecoded::Refused)), "{opened:?}");
    for file in ["babble", "end", "hang"] {
        let opened = decoder.film(file.as_bytes());
        assert!(
            matches!(opened, Err(NotDecoded::Unavailable)),
            "{file}: {opened:?}"
        );
    }
    assert_eq!(plays(&decoder, b"fine").size(), (4, 2));
}

/// The times a process names are kept within what the core allows (AM-6), and
/// a frame has the size kyubi asked for.
#[test]
fn a_frame_lasts_and_measures_what_kyubi_says() {
    let player = plays(&hostile(), b"fine fine");
    let mut ask = |size| frame(answer(&player, Which::Next, size));
    assert_eq!(ask((400, 1)), Some(((4, 1), 100)));
    let (size, lasts) = ask((2, 2)).expect("a frame");
    assert_eq!(size, (2, 2));
    assert_eq!(lasts, frame_time(u32::MAX));
}

/// A file ends on its last frame, which can still be had in another size.
#[test]
fn an_animation_that_ended_keeps_its_last_frame() {
    let player = plays(&hostile(), b"fine ended");
    assert!(frame(answer(&player, Which::Next, (4, 2))).is_some());
    assert!(matches!(
        answer(&player, Which::Next, (4, 2)),
        Some(Answer::Ended)
    ));
    assert!(frame(answer(&player, Which::Again, (2, 1))).is_some());
}

/// A process that lies or ends in the middle gives no more frames, is not
/// started again, and costs the others nothing.
#[test]
fn a_process_that_fails_ends_its_own_animation() {
    let decoder = hostile();
    let good = plays(&decoder, b"fine fine");
    for second in ["failed", "short", "babble", "end", "hang"] {
        let player = plays(&decoder, format!("fine {second}").as_bytes());
        assert!(frame(answer(&player, Which::Next, (4, 2))).is_some());
        let from = Instant::now();
        assert!(
            matches!(answer(&player, Which::Next, (4, 2)), Some(Answer::Failed)),
            "{second}"
        );
        assert!(from.elapsed() < Duration::from_secs(30), "{second}");
        for which in [Which::Again, Which::Next] {
            assert!(answer(&player, which, (4, 2)).is_none(), "{second}");
        }
        assert!(frame(answer(&good, Which::Next, (4, 2))).is_some());
    }
}

/// An animation that is let go ends its process, also in the middle of a
/// frame that never comes.
#[test]
fn what_is_let_go_ends_at_once() {
    let player = plays(&hostile(), b"fine hang");
    assert!(frame(answer(&player, Which::Next, (4, 2))).is_some());
    let (done, answered) = channel();
    player.ask(Which::Next, (4, 2), move |answer| {
        let _nobody_waits = done.send(matches!(answer, Answer::Failed));
    });
    assert_eq!(
        answered.recv_timeout(Duration::from_millis(200)),
        Err(RecvTimeoutError::Timeout)
    );
    let from = Instant::now();
    drop(player);
    assert_eq!(answered.recv_timeout(Duration::from_secs(30)), Ok(true));
    assert!(from.elapsed() < Duration::from_secs(2), "it was ended");
}

/// More may play at once than are decoded at once, and pictures are still
/// decoded beside them.
#[test]
fn many_play_beside_pictures() {
    let decoder = decoder();
    let file = gif((8, 6), &[40, 200], Repeat::Infinite);
    let players: Vec<_> = (0..8).map(|_| plays(&decoder, &file)).collect();
    for _ in 0..5 {
        for player in &players {
            assert_eq!(
                frame(answer(player, Which::Next, (8, 6))),
                Some(((8, 6), 70))
            );
        }
    }
    decoder
        .picture(kyubi_decoder::Kind::Preview, 64, &corpus("plain.png"))
        .expect("a picture beside them");
}
