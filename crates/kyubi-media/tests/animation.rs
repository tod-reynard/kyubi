// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An animated file played frame by frame (D750, D751). The files are made
//! here with `image`'s GIF encoder, a small APNG writer and a WebP container
//! around `image`'s own lossless frames, so what each holds is known.

use std::io::Cursor;

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::webp::WebPEncoder;
use image::{Delay, ExtendedColorType, Frame, ImageEncoder, ImageFormat, Rgba, RgbaImage};
use kyubi_media::MediaError;
use kyubi_media::animation::{Answer, Film, Which};

const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
const GREEN: Rgba<u8> = Rgba([0, 255, 0, 255]);
const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);

fn plain(size: (u32, u32), colour: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_pixel(size.0, size.1, colour)
}

/// A GIF of `colours`, each `ms` long, shown again as `repeat` says.
fn gif(size: (u32, u32), colours: &[Rgba<u8>], ms: u32, repeat: Option<Repeat>) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).expect("a GIF takes a count");
        }
        for colour in colours {
            let delay = Delay::from_numer_denom_ms(ms, 1);
            encoder
                .encode_frame(Frame::from_parts(plain(size, *colour), 0, 0, delay))
                .expect("a frame encodes");
        }
    }
    out
}

/// The bytes of a PNG chunk.
fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = u32::MAX;
    for byte in kind.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    let len = u32::try_from(data.len()).expect("a short chunk");
    let mut out = len.to_be_bytes().to_vec();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&(!crc).to_be_bytes());
    out
}

/// The header and the pixel data of `image` as a PNG.
fn png_parts(image: &RgbaImage) -> (Vec<u8>, Vec<u8>) {
    let mut file = Cursor::new(Vec::new());
    image
        .write_to(&mut file, ImageFormat::Png)
        .expect("a PNG encodes");
    let file = file.into_inner();
    let (mut header, mut data) = (Vec::new(), Vec::new());
    let mut at = 8;
    while let Some(head) = file.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let body = &file[at + 8..at + 8 + len];
        match &head[4..] {
            b"IHDR" => header = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += len + 12;
    }
    (header, data)
}

/// An APNG whose still picture is `still`, which is no frame of it, and whose
/// frames are `colours`, each `delay` of a second, shown `plays` times.
fn apng(
    size: (u32, u32),
    still: Rgba<u8>,
    colours: &[Rgba<u8>],
    delay: (u16, u16),
    plays: u32,
) -> Vec<u8> {
    let (header, data) = png_parts(&plain(size, still));
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(png_chunk(*b"IHDR", &header));
    let count = u32::try_from(colours.len()).expect("few frames");
    let mut control = count.to_be_bytes().to_vec();
    control.extend_from_slice(&plays.to_be_bytes());
    out.extend(png_chunk(*b"acTL", &control));
    out.extend(png_chunk(*b"IDAT", &data));
    let mut order = 0_u32;
    for colour in colours {
        let mut frame = order.to_be_bytes().to_vec();
        for value in [size.0, size.1, 0, 0] {
            frame.extend_from_slice(&value.to_be_bytes());
        }
        frame.extend_from_slice(&delay.0.to_be_bytes());
        frame.extend_from_slice(&delay.1.to_be_bytes());
        frame.extend_from_slice(&[0, 0]);
        out.extend(png_chunk(*b"fcTL", &frame));
        let mut pixels = (order + 1).to_be_bytes().to_vec();
        pixels.extend(png_parts(&plain(size, *colour)).1);
        out.extend(png_chunk(*b"fdAT", &pixels));
        order += 2;
    }
    out.extend(png_chunk(*b"IEND", &[]));
    out
}

fn riff_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = kind.to_vec();
    out.extend_from_slice(&u32::try_from(data.len()).expect("short").to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A WebP of `colours`, each `ms` long, shown `plays` times (0 is for ever).
fn webp(size: (u32, u32), colours: &[Rgba<u8>], ms: u32, plays: u16) -> Vec<u8> {
    let three = |value: u32| value.to_le_bytes()[..3].to_vec();
    let mut body = b"WEBP".to_vec();
    // Animation (0x02) and alpha (0x10).
    let mut header = vec![0x12, 0, 0, 0];
    header.extend(three(size.0 - 1));
    header.extend(three(size.1 - 1));
    body.extend(riff_chunk(*b"VP8X", &header));
    let mut control = vec![0; 4];
    control.extend_from_slice(&plays.to_le_bytes());
    body.extend(riff_chunk(*b"ANIM", &control));
    for colour in colours {
        let mut file = Vec::new();
        WebPEncoder::new_lossless(&mut file)
            .write_image(
                plain(size, *colour).as_raw(),
                size.0,
                size.1,
                ExtendedColorType::Rgba8,
            )
            .expect("a WebP encodes");
        let mut frame = [three(0), three(0), three(size.0 - 1), three(size.1 - 1)].concat();
        frame.extend(three(ms));
        // In place of the last frame, not blended with it.
        frame.push(2);
        // What follows `RIFF`, the size and `WEBP`: the picture's own chunk.
        frame.extend_from_slice(&file[12..]);
        body.extend(riff_chunk(*b"ANMF", &frame));
    }
    riff_chunk(*b"RIFF", &body)
}

fn open(bytes: Vec<u8>) -> Film {
    Film::open(bytes.into())
        .expect("the file opens")
        .expect("the file moves")
}

/// The colour of the next frame's first pixel, red first, and its time.
/// `None` once the file has ended.
fn next(film: &mut Film) -> Option<([u8; 4], u32)> {
    match film.frame(Which::Next, (4096, 4096)) {
        Answer::Frame(frame) => {
            let [blue, green, red, alpha] = frame.bgra.get_pixel(0, 0).0;
            Some(([red, green, blue, alpha], frame.stated_ms))
        }
        other => {
            assert!(matches!(other, Answer::Ended), "the file plays");
            None
        }
    }
}

/// Each format gives its frames in order, whole and with their times, and
/// goes round.
#[test]
fn each_format_plays_and_goes_round() {
    let colours = [RED, GREEN, BLUE];
    let files = [
        ("gif", gif((8, 6), &colours, 70, Some(Repeat::Infinite)), 70),
        ("webp", webp((8, 6), &colours, 35, 0), 35),
        ("apng", apng((8, 6), RED, &colours, (1, 25), 0), 40),
    ];
    for (name, file, ms) in files {
        let mut film = open(file);
        assert_eq!(film.size(), (8, 6), "{name}");
        for round in 0..3 {
            for colour in colours {
                assert_eq!(
                    next(&mut film),
                    Some((colour.0, ms)),
                    "{name}, round {round}"
                );
            }
        }
    }
}

/// A file that asks to be shown twice is, and then ends on its last frame,
/// which can still be had in another size. Once ended it stays so.
#[test]
fn a_file_ends_after_its_rounds() {
    let files = [
        ("webp", webp((8, 8), &[RED, GREEN], 40, 2)),
        ("apng", apng((8, 8), BLUE, &[RED, GREEN], (1, 25), 2)),
    ];
    for (name, file) in files {
        let mut film = open(file);
        for colour in [RED, GREEN, RED, GREEN] {
            assert_eq!(next(&mut film).map(|f| f.0), Some(colour.0), "{name}");
        }
        for _ in 0..3 {
            assert_eq!(next(&mut film), None, "{name}");
        }
        let Answer::Frame(frame) = film.frame(Which::Again, (4, 4)) else {
            panic!("{name}: the last frame is kept");
        };
        assert_eq!(frame.bgra.dimensions(), (4, 4));
        assert_eq!(frame.bgra.get_pixel(1, 1).0, [0, 255, 0, 255], "{name}");
    }
}

/// An APNG's still picture is not one of its frames unless it says so.
#[test]
fn an_apngs_still_is_not_played() {
    let mut film = open(apng((4, 4), BLUE, &[RED, GREEN], (0, 0), 0));
    for colour in [RED, GREEN, RED] {
        assert_eq!(next(&mut film), Some((colour.0, 0)));
    }
}

/// The file's own time is passed on, rounded up: how long the frame is shown
/// is the core's to say (AM-6).
#[test]
fn a_frames_time_is_the_files() {
    let mut film = open(gif((4, 4), &[RED, GREEN], 0, Some(Repeat::Infinite)));
    assert_eq!(next(&mut film), Some((RED.0, 0)));
    assert_eq!(next(&mut film), Some((GREEN.0, 0)));
    // Just over the shortest time a browser keeps: 10.5 milliseconds.
    let mut film = open(apng((4, 4), RED, &[RED, GREEN], (21, 2000), 0));
    assert_eq!(next(&mut film), Some((RED.0, 11)));
}

/// A frame comes in the size asked for, and never larger than the file's.
#[test]
fn a_frame_is_shrunk_and_never_grown() {
    let mut film = open(gif((40, 20), &[RED, GREEN], 50, None));
    for (asked, given) in [((10, 5), (10, 5)), ((400, 200), (40, 20)), ((0, 0), (1, 1))] {
        let Answer::Frame(frame) = film.frame(Which::Next, asked) else {
            panic!("the file plays");
        };
        assert_eq!(frame.bgra.dimensions(), given);
    }
}

/// An image that stands still is said to, whatever its type could hold.
#[test]
fn a_still_image_is_no_animation() {
    let mut still = Vec::new();
    WebPEncoder::new_lossless(&mut still)
        .write_image(plain((4, 4), RED).as_raw(), 4, 4, ExtendedColorType::Rgba8)
        .expect("a WebP encodes");
    let mut png = Cursor::new(Vec::new());
    plain((4, 4), RED)
        .write_to(&mut png, ImageFormat::Png)
        .expect("a PNG encodes");
    for file in [still, png.into_inner(), gif((4, 4), &[RED], 50, None)] {
        assert!(Film::open(file.into()).expect("it opens").is_none());
    }
    for bytes in [&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..], b""] {
        assert_eq!(Film::open(bytes.into()).err(), Some(MediaError::Decode));
    }
}

/// A short file goes round from the frames that were kept, and one that is
/// drawn in another size meanwhile goes on where it was, for as many rounds
/// as it asks for.
#[test]
fn a_change_of_size_loses_no_frame() {
    let colours = [RED, GREEN, BLUE];
    for (name, file) in [
        ("webp", webp((8, 8), &colours, 40, 4)),
        ("apng", apng((8, 8), RED, &colours, (1, 25), 4)),
    ] {
        // Every place in the four rounds where the size changes, for good or
        // for one frame.
        for change in 0..12 {
            for back in [change + 1, 99] {
                let mut film = open(file.clone());
                let size = |n: usize| {
                    if n >= change && n < back {
                        (3, 2)
                    } else {
                        (8, 8)
                    }
                };
                let is = |film: &mut Film, which, n: usize, colour: Rgba<u8>| {
                    let Answer::Frame(frame) = film.frame(which, size(n)) else {
                        panic!("{name}, {change} to {back}: frame {n} is there");
                    };
                    assert_eq!(frame.bgra.dimensions(), size(n));
                    let [blue, green, red, _] = frame.bgra.get_pixel(1, 1).0;
                    let given = [red, green, blue, 255];
                    assert_eq!(given, colour.0, "{name}, {change} to {back}: frame {n}");
                };
                for n in 0..12 {
                    is(&mut film, Which::Next, n, colours[n % 3]);
                    // The same once more in the size of the next.
                    is(&mut film, Which::Again, n + 1, colours[n % 3]);
                }
                for _ in 0..2 {
                    assert!(matches!(film.frame(Which::Next, (8, 8)), Answer::Ended));
                }
                is(&mut film, Which::Again, 0, BLUE);
            }
        }
    }
}

/// A file whose header claims more pixels than the core admits is refused
/// before a picture is decoded, however small the file is.
#[test]
fn a_picture_too_large_is_refused() {
    let mut file = gif((4, 4), &[RED, GREEN], 50, None);
    // The GIF's canvas, after its signature: 3841 by 2160.
    file[6..10].copy_from_slice(&[0x01, 0x0f, 0x70, 0x08]);
    assert_eq!(
        Film::open(file.clone().into()).err(),
        Some(MediaError::Size)
    );
    file[6..10].copy_from_slice(&[0x00, 0x0f, 0x70, 0x08]);
    let opened = Film::open(file.into()).expect("the largest size opens");
    assert_eq!(opened.map(|a| a.size()), Some((3840, 2160)));
}

/// A file cut short goes round with the frames it has, and one left with a
/// single frame ends on it. A GIF whose end is missing is not taken for one
/// that moves.
#[test]
fn a_file_cut_short_plays_what_it_has() {
    let of = |colours: &[Rgba<u8>]| apng((32, 32), BLUE, colours, (1, 20), 0);
    let whole = of(&[RED, GREEN, BLUE]);
    // Each frame is as long as the next, and the end of the file 12 bytes.
    let frame = of(&[RED, GREEN]).len() - of(&[RED]).len();
    let mut film = open(whole[..whole.len() - 12 - frame / 2].to_vec());
    for colour in [RED, GREEN, RED, GREEN, RED] {
        assert_eq!(next(&mut film).map(|f| f.0), Some(colour.0));
    }
    let mut film = open(whole[..whole.len() - 12 - frame - frame / 2].to_vec());
    assert_eq!(next(&mut film).map(|f| f.0), Some(RED.0));
    assert_eq!(next(&mut film), None);

    let mut cut = gif((8, 8), &[RED, GREEN], 50, None);
    cut.truncate(cut.len() - 4);
    assert!(Film::open(cut.into()).expect("it opens").is_none());
}

/// Every cut and many single wrong bytes of each format end in an answer:
/// no panic, no hang.
#[test]
fn broken_files_answer() {
    let files = [
        gif((8, 6), &[RED, GREEN], 50, Some(Repeat::Infinite)),
        webp((8, 6), &[RED, GREEN], 50, 0),
        apng((8, 6), BLUE, &[RED, GREEN], (1, 20), 0),
    ];
    let tried = |bytes: Vec<u8>| {
        let Ok(Some(mut film)) = Film::open(bytes.into()) else {
            return;
        };
        for _ in 0..4 {
            if !matches!(film.frame(Which::Next, (8, 6)), Answer::Frame(_)) {
                break;
            }
        }
    };
    for file in files {
        for at in 0..file.len() {
            tried(file[..at].to_vec());
            for wrong in [0x00, 0xff, file[at] ^ 0x01, file[at] ^ 0x80] {
                let mut bytes = file.clone();
                bytes[at] = wrong;
                tried(bytes);
            }
        }
    }
}
