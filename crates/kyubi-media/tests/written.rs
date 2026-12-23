// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of what a re-encoded picture is written with
//! (component 96 of verification.md), written by neither Verus role
//! ([D77](../../../docs/architecture.md#decision-records)). Every expected
//! value comes from the text of
//! [D290](../../../docs/architecture.md#decision-records) and the brief this
//! test was written from, never from the specification's functions.
//!
//! D290 asks that a pixel of alpha 0 be written as transparent black, that a
//! pixel is transparent when its alpha is below 255, and that a kept name say
//! the format that is sent. The brief adds what counts as an image extension,
//! that samples of an incomplete pixel stay, and that an empty name stays
//! empty. The inputs are random but from a fixed seed, so a run repeats.

use std::path::Path;

use kyubi_core::attachment::{MimeKey, clear_hidden, kept_name};

/// The splitmix64 generator.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        let bound = u64::try_from(bound).expect("a small bound");
        usize::try_from(self.next() % bound).expect("below a usize bound")
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from.get(self.below(from.len())).expect("an index in range")
    }
}

/// What D290 asks of the samples: every whole pixel of alpha 0 becomes four
/// zeros and nothing else changes; the answer is whether any whole pixel's
/// alpha is below 255.
fn expected_samples(samples: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(samples.len());
    let mut transparent = false;
    let (pixels, rest) = samples.as_chunks::<4>();
    for pixel in pixels {
        let [.., alpha] = *pixel;
        transparent |= alpha < 255;
        if alpha == 0 {
            out.extend_from_slice(&[0; 4]);
        } else {
            out.extend_from_slice(pixel);
        }
    }
    out.extend_from_slice(rest);
    (out, transparent)
}

#[test]
fn only_pixels_of_alpha_zero_are_blanked_and_any_alpha_below_255_is_transparent() {
    let mut random = Random(1);
    for round in 0..20_000 {
        let count = random.below(9);
        // Some pictures are opaque throughout, so that the answer "no" is
        // met as often as it needs to be.
        let opaque = round % 4 == 0;
        let mut samples = Vec::new();
        for _ in 0..count {
            let alpha = if opaque {
                255
            } else {
                match random.below(5) {
                    0 => 0,
                    1 => 1,
                    2 => 254,
                    3 => 255,
                    _ => random.byte(),
                }
            };
            samples.extend_from_slice(&[random.byte(), random.byte(), random.byte(), alpha]);
        }
        for _ in 0..random.below(4) {
            // A zero among the spare samples would hide a wrong clearing.
            samples.push(random.byte().max(1));
        }
        let (wanted, transparent) = expected_samples(&samples);
        let before = samples.clone();
        let answer = clear_hidden(&mut samples);
        assert_eq!(samples, wanted, "from {before:?}");
        assert_eq!(answer, transparent, "from {before:?}");
    }
}

/// The formats a re-encode writes, with the extension a replaced or added
/// name gets and the extensions that already name the format.
const SENT: [(MimeKey, &str, &[&str]); 2] = [
    (MimeKey::Jpeg, "jpg", &["jpg", "jpeg", "jpe", "jfif"]),
    (MimeKey::Webp, "webp", &["webp"]),
];

/// The extensions of image formats.
const IMAGE: [&str; 12] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "heic", "heif", "avif", "JPG",
];

/// Endings that are not an image extension.
const OTHER: [&str; 12] = [
    "bmp",
    "zip",
    "txt",
    "2",
    "png ",
    " png",
    "jpgx",
    "jp",
    "tiff",
    "",
    "pn\u{261}",
    "webp~",
];

/// What D290 asks of a kept name whose stem is not empty and which holds no
/// path separator, where `std` and the design agree on what an extension is.
fn expected_name(original: &str, added: &str, same: &[&str]) -> String {
    let path = Path::new(original);
    let extension = path.extension().and_then(|e| e.to_str());
    if let Some(extension) = extension {
        let lower = extension.to_ascii_lowercase();
        if same.contains(&lower.as_str()) {
            return original.to_owned();
        }
        if IMAGE.contains(&lower.as_str()) {
            let stem = original
                .strip_suffix(extension)
                .expect("the name ends in its extension");
            return format!("{stem}{added}");
        }
    }
    format!("{original}.{added}")
}

fn random_case(random: &mut Random, text: &str) -> String {
    text.chars()
        .map(|c| {
            if random.below(2) == 0 {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

#[test]
fn a_kept_name_says_the_format_that_is_sent() {
    const PIECES: [&str; 14] = [
        "a",
        "Z",
        "7",
        "photo",
        " ",
        ".",
        "..",
        "_",
        "-",
        "\u{e9}",
        "\u{5199}",
        "\u{1f98a}",
        "png",
        ".jpg",
    ];
    let mut random = Random(2);
    for _ in 0..20_000 {
        let mut stem = random.pick(&PIECES).to_owned();
        for _ in 0..random.below(5) {
            stem.push_str(random.pick(&PIECES));
        }
        let name = match random.below(3) {
            // No ending added: the stem may still end in one of its own.
            0 => stem,
            kind => {
                let list: &[&str] = if kind == 1 { &IMAGE } else { &OTHER };
                let ending = random.pick(list);
                let ending = random_case(&mut random, ending);
                format!("{stem}.{ending}")
            }
        };
        // `..` is a path component to `std`, not a file name.
        if name == ".." || name == "." {
            continue;
        }
        // A name that is only an ending has no extension to `std`; the
        // exact cases below cover it.
        if name
            .rsplit_once('.')
            .is_some_and(|(before, _)| before.is_empty())
        {
            continue;
        }
        for (mime, added, same) in SENT {
            assert_eq!(
                kept_name(&name, mime),
                expected_name(&name, added, same),
                "{name:?} sent as {added}"
            );
        }
    }
}

#[test]
fn kept_names_written_out_come_out_as_the_design_says() {
    // The original, what it is called as JPEG, and as WebP.
    let cases = [
        ("", "", ""),
        ("screenshot.png", "screenshot.jpg", "screenshot.webp"),
        ("photo.jpeg", "photo.jpeg", "photo.webp"),
        ("photo.JpG", "photo.JpG", "photo.webp"),
        ("photo.jpe", "photo.jpe", "photo.webp"),
        ("photo.JFIF", "photo.JFIF", "photo.webp"),
        ("drawing.WebP", "drawing.jpg", "drawing.WebP"),
        ("moving.apng", "moving.jpg", "moving.webp"),
        ("moving.gif", "moving.jpg", "moving.webp"),
        ("shot.HEIC", "shot.jpg", "shot.webp"),
        ("shot.heif", "shot.jpg", "shot.webp"),
        ("shot.avif", "shot.jpg", "shot.webp"),
        ("scan.bmp", "scan.bmp.jpg", "scan.bmp.webp"),
        ("notes", "notes.jpg", "notes.webp"),
        ("png", "png.jpg", "png.webp"),
        ("jpg", "jpg.jpg", "jpg.webp"),
        ("name.", "name..jpg", "name..webp"),
        ("name.png.", "name.png..jpg", "name.png..webp"),
        ("name.png ", "name.png .jpg", "name.png .webp"),
        ("name.png.zip", "name.png.zip.jpg", "name.png.zip.webp"),
        ("name.zip.png", "name.zip.jpg", "name.zip.webp"),
        ("name.jpg.png", "name.jpg.jpg", "name.jpg.webp"),
        (".png", ".jpg", ".webp"),
        (".jpg", ".jpg", ".webp"),
        (".webp", ".jpg", ".webp"),
        (".hidden", ".hidden.jpg", ".hidden.webp"),
        (".", "..jpg", "..webp"),
        ("..", "...jpg", "...webp"),
    ];
    for (original, jpeg, webp) in cases {
        assert_eq!(kept_name(original, MimeKey::Jpeg), jpeg, "{original:?}");
        assert_eq!(kept_name(original, MimeKey::Webp), webp, "{original:?}");
    }
}
