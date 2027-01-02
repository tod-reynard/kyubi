// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An attachment the user picked, through `kyubi-media`'s processing step
//! (docs/testing-and-automation.md, 8. Fuzzing; verification.md §17): the
//! sniff, the parse into the core's inventory (the metadata parsers: EXIF,
//! the image containers' parts, audio tags, PDF and ZIP), the core's
//! `attachment_action`, and then what it answers. Under original quality a
//! still JPEG, PNG, WebP or GIF image is stripped part by part with kyubi's
//! orientation block and re-parsed, and audio has its tags removed; without
//! it the image is decoded under kyubi's limits, oriented and converted to
//! sRGB, and the step stops where the re-encode has no core decision.
//!
//! What a received file of the same bytes gives away (`traces`, D580) is read
//! first.
//!
//! The target asserts no panic, and that a strip of an image keeps the
//! format: the stripped bytes sniff as the type the image was (process.rs),
//! so the re-parse the permit reads is the parse of that type. Audio is left
//! out of that assertion: `lofty` keeps any bytes between an MP3's ID3 tag
//! and its first frame, and kyubi's MP3 signature then no longer matches the
//! stripped file (Q255).
//!
//! Of an SVG (D1375) it asserts that the cleaned file is an SVG in which
//! nothing is left to find, and that cleaning it again changes no byte of it.

#![no_main]

use kyubi_core::attachment::{MimeKey, Unstrippable};
use kyubi_media::{ImageFormat, Outcome, Settings, inventory, process, sniff, sniff_to_send};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // What a received file gives away (D580) is read by the same parsers and
    // by walks of its own.
    let _traces = kyubi_media::traces(data);
    for original_quality in [true, false] {
        let settings = Settings {
            strip: true,
            original_quality,
            unstrippable: Unstrippable::Ask,
            max_dimension: 2048,
            jpeg_quality: 85,
        };
        let Ok((sniffed, outcome)) = process(data, &settings) else {
            continue;
        };
        let Outcome::Processed { bytes, .. } = outcome else {
            continue;
        };
        if sniffed.mime == Some(MimeKey::Svg) {
            let cleaned = sniff_to_send(&bytes);
            assert!(cleaned.mime == sniffed.mime, "a cleaned SVG is none");
            let left = inventory(cleaned.mime, &bytes);
            assert!(left.parse_ok && left.findings.is_empty(), "it isn't clean");
            let Ok((_, Outcome::Processed { bytes: again, .. })) = process(&bytes, &settings)
            else {
                panic!("a cleaned SVG isn't cleaned again");
            };
            assert!(again == bytes, "cleaning it again changes it");
        }
        if ImageFormat::of(sniffed.mime).is_some() {
            assert!(
                sniff(&bytes).mime == sniffed.mime,
                "a strip changed the image's type"
            );
        }
    }
});
