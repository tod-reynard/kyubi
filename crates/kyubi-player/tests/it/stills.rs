// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! HEIC and AVIF pictures through the real program, confined, in every build
//! that holds FFmpeg (D856). The files are synthetic: four colours in four
//! corners (tests/files/README.md).

use std::path::{Path, PathBuf};

use image::RgbaImage;
use kyubi_decoder::{Decoder, Kind, NotDecoded};

const RED: [u8; 4] = [200, 30, 30, 255];
const GREEN: [u8; 4] = [30, 160, 40, 255];
const BLUE: [u8; 4] = [40, 60, 200, 255];
const YELLOW: [u8; 4] = [230, 200, 40, 255];

fn decoder() -> Decoder {
    let program = kyubi_player::stills_at(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player")));
    Decoder::new(program.clone()).with_stills(program)
}

fn file(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/files/still")
        .join(name);
    std::fs::read(path).expect("the test's file")
}

fn decoded(bytes: &[u8]) -> Result<RgbaImage, NotDecoded> {
    let decoded = decoder().picture(Kind::Preview, 8192, bytes)?;
    Ok(decoded.image)
}

/// The colours at the top left, top right, bottom left and bottom right.
fn corners(picture: &RgbaImage) -> [[u8; 4]; 4] {
    let (width, height) = picture.dimensions();
    let at = |x: u32, y: u32| picture.get_pixel(width * x / 8, height * y / 8).0;
    [at(1, 1), at(7, 1), at(1, 7), at(7, 7)]
}

/// Compressing changes a colour a little.
fn is_near(found: [[u8; 4]; 4], wanted: [[u8; 4]; 4]) -> bool {
    let (found, wanted) = (found.as_flattened(), wanted.as_flattened());
    found.iter().zip(wanted).all(|(a, b)| a.abs_diff(*b) <= 3)
}

/// Turned, mirrored, cut and put together as the file says, in the order it
/// says.
#[test]
fn a_picture_stands_as_its_file_says() {
    let upright = [RED, GREEN, BLUE, YELLOW];
    for (name, size, wanted) in [
        ("plain.avif", (200, 120), upright),
        ("plain.heic", (200, 120), upright),
        ("irot1.avif", (120, 200), [GREEN, YELLOW, RED, BLUE]),
        ("irot2.avif", (200, 120), [YELLOW, BLUE, GREEN, RED]),
        ("irot3.avif", (120, 200), [BLUE, RED, YELLOW, GREEN]),
        ("imir0.avif", (200, 120), [BLUE, YELLOW, RED, GREEN]),
        ("imir1.avif", (200, 120), [GREEN, RED, YELLOW, BLUE]),
        ("irot1imir0.avif", (120, 200), [RED, BLUE, GREEN, YELLOW]),
        ("irot1imir1.avif", (120, 200), [YELLOW, GREEN, BLUE, RED]),
        ("clap.avif", (100, 60), [GREEN; 4]),
        ("gridcut.avif", (200, 120), upright),
        ("gridturned.avif", (192, 256), [GREEN, YELLOW, RED, BLUE]),
    ] {
        let picture = decoded(&file(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(picture.dimensions(), size, "{name}");
        let found = corners(&picture);
        assert!(is_near(found, wanted), "{name}: {found:?}");
    }
}

#[test]
fn what_can_be_seen_through_stays_so() {
    for name in ["alpha.avif", "alpha.heic"] {
        let picture = decoded(&file(name)).expect("it decodes");
        let alpha = |x: u32| picture.get_pixel(x, 60).0[3];
        assert_eq!((alpha(20), alpha(190)), (0, 255), "{name}");
        assert!(alpha(75).abs_diff(128) <= 2, "{name}: {}", alpha(75));
    }
}

/// The same numbers in wider colours are stronger colours in sRGB, and what
/// an HDR picture shows is within its range.
#[test]
fn wide_colours_are_brought_to_srgb() {
    let [red, green, ..] = corners(&decoded(&file("p3.avif")).expect("it decodes"));
    // By the matrices of Display P3 and sRGB: (218, 0, 16) and (0, 163, 25).
    assert!(red[0] > RED[0] + 8 && red[1] < 8, "{red:?}");
    assert!(green[0] < 8 && green[1] > GREEN[1], "{green:?}");
    let found = corners(&decoded(&file("hdr.avif")).expect("it decodes"));
    assert!(found[0][0] > 200 && found[0][1] < 80, "{found:?}");
    assert!(found[1][1] > 200 && found[1][0] < 80, "{found:?}");
}

/// Primaries with a number that stands for nothing are none (B1312).
#[test]
fn a_colour_number_nobody_uses_is_ignored() {
    let picture = decoded(&file("unused-colours.avif")).expect("it decodes");
    let found = corners(&picture);
    assert!(is_near(found, [RED, GREEN, BLUE, YELLOW]), "{found:?}");
}

/// What the preview of a room asks for is no larger than it asks.
#[test]
fn a_picture_is_made_as_small_as_asked() {
    let bytes = file("plain.heic");
    let size = |kind, side| {
        let picture = decoder().picture(kind, side, &bytes).expect("it decodes");
        let picture = picture.image;
        picture.dimensions()
    };
    assert_eq!(size(Kind::Preview, 50), (50, 30));
    assert_eq!(size(Kind::Thumbnail, 60), (100, 60));
    assert_eq!(size(Kind::Avatar, 60), (100, 60));
}

/// A file that is cut or no picture is refused, and the next one is decoded.
#[test]
fn a_broken_file_is_refused() {
    let whole = file("plain.avif");
    let half = &whole[..whole.len() / 2];
    let named = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";
    for bytes in [half, &named[..]] {
        assert_eq!(decoded(bytes), Err(NotDecoded::Refused));
    }
    decoded(&whole).expect("it decodes");
}

/// FFmpeg draws each of these: another picture than the main one, which isn't
/// there, and one that is to be mirrored first and turned then the other way
/// round. What else a file can say is in tests/it/items.rs.
#[test]
fn a_picture_ffmpeg_would_show_otherwise_is_refused() {
    for (name, from, to) in [
        (
            "plain.avif",
            &b"pitm\0\0\0\0\0\x01"[..],
            &b"pitm\0\0\0\0\0\x09"[..],
        ),
        ("irot1imir0.avif", b"\x85\x86", b"\x86\x85"),
    ] {
        let mut bytes = file(name);
        let found = |part: &[u8]| part == from;
        assert_eq!(bytes.windows(from.len()).filter(|p| found(p)).count(), 1);
        let at = bytes.windows(from.len()).position(found).expect("it is");
        bytes[at..at + to.len()].copy_from_slice(to);
        assert_eq!(decoded(&bytes), Err(NotDecoded::Refused), "{name}");
    }
}

/// These files go to this program and no others do.
#[test]
fn each_file_goes_to_its_own_program() {
    let real = kyubi_player::stills_at(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player")));
    let missing = kyubi_player::stills_at(PathBuf::from("no-such-program"));
    let heic = file("plain.heic");
    let ask = |decoder: Decoder, bytes| decoder.picture(Kind::Preview, 8192, bytes).is_ok();

    let one = Decoder::new(missing.clone()).with_stills(real.clone());
    assert!(ask(one, &heic));
    let other = Decoder::new(real.clone()).with_stills(missing);
    assert!(!ask(other, &heic));
    // Without a program for them they are the general one's to refuse.
    assert!(ask(Decoder::new(real), &heic));
}
