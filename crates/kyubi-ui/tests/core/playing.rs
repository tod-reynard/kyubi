// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the core says of files that play (component 168, VP-23, VP-26, VP-27,
//! and RF-7), against values written from the rules in
//! docs/ui-and-keyboard.md and not from the core.

use kyubi_core::playing::claim::{PlayClaim, play_claim};
use kyubi_core::playing::view::{filled, moment_on_bar};
use kyubi_core::received::{MessageFile, Opens, message_opens};
use proptest::prelude::*;

#[test]
fn a_plain_file_plays_by_its_type_or_its_name() {
    for (name, declared, claim) in [
        ("fox.mkv", "", PlayClaim::Video),
        ("fox.MKV", "application/octet-stream", PlayClaim::Video),
        ("a.b.WebM", "", PlayClaim::Video),
        ("fox", "video/x-matroska", PlayClaim::Video),
        ("fox", "VIDEO/mp4; codecs=avc1", PlayClaim::Video),
        ("rain.flac", "", PlayClaim::Sound),
        ("rain.mp4", "audio/mp4", PlayClaim::Sound),
        ("rain.Opus", "", PlayClaim::Sound),
        ("main.ts", "", PlayClaim::Nothing),
        ("mkv", "", PlayClaim::Nothing),
        ("fox.mkv.txt", "", PlayClaim::Nothing),
        ("fox.mkv ", "", PlayClaim::Nothing),
        ("notes", "text/video", PlayClaim::Nothing),
        ("", "", PlayClaim::Nothing),
    ] {
        assert_eq!(play_claim(name, declared), claim, "{name:?} {declared:?}");
    }
}

#[test]
fn what_opening_does_with_what_plays() {
    for link in [false, true] {
        assert_eq!(message_opens(MessageFile::Video, link), Opens::Viewer);
        assert_eq!(message_opens(MessageFile::Sound, link), Opens::Play);
    }
}

proptest! {
    /// A video touches two sides of its room, lies within it, and has its own
    /// shape to a pixel.
    #[test]
    fn a_video_fills_its_room(
        video in (1..5000_u32, 1..5000_u32),
        room in (1..5000_u32, 1..5000_u32),
    ) {
        let (width, height) = filled(video, room);
        prop_assert!(width <= room.0 && height <= room.1);
        prop_assert!(width == room.0 || height == room.1);
        let shape = f64::from(video.0) / f64::from(video.1);
        let wide = (f64::from(height) * shape - f64::from(width)).abs();
        let high = (f64::from(width) / shape - f64::from(height)).abs();
        prop_assert!(wide <= 1. || high <= 1., "{width} by {height}");
    }

    /// A press further along a bar never means an earlier moment, and its two
    /// ends mean the start and the end.
    #[test]
    fn a_bar_goes_from_the_start_to_the_end(
        width in 1..5000_u32,
        at in 0..5000_u32,
        length in 0..100_000_000_000_u64,
    ) {
        let moment = moment_on_bar(at, width, length);
        prop_assert!(moment <= moment_on_bar(at + 1, width, length));
        prop_assert_eq!(moment_on_bar(0, width, length), 0);
        prop_assert_eq!(moment_on_bar(width, width, length), length);
        if at < width {
            #[expect(clippy::cast_precision_loss, reason = "far below 2^52")]
            let wanted = length as f64 * f64::from(at) / f64::from(width);
            #[expect(clippy::cast_precision_loss, reason = "far below 2^52")]
            let off = (moment as f64 - wanted).abs();
            prop_assert!(off <= 1.);
        }
    }
}
