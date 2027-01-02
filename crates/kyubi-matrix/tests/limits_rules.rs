// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the limits of received media that the user sets (component 197
//! of verification.md, and what components 82, 97, 124, 145, 153, 161 and 111
//! take from it), kept here because the verified core holds no tests. The
//! expected values come from the table of D1202, D1201 and D1204, by the one
//! who finished the proofs: an independent reading is still due (D77,
//! TODO.md).

use kyubi_core::animation::{FileFacts, FileStep, Motion, file_step};
use kyubi_core::decoding::drawing::{is_drawing, is_packed};
use kyubi_core::decoding::of_one_account;
use kyubi_core::egress::{
    PreviewFetch, PreviewFile, PreviewImage, PreviewOver, SenderThumbnail, preview_fetch,
    preview_limit, preview_over,
};
use kyubi_core::media_limits::{MediaLimits, MediaNumbers};
use kyubi_core::person::{Cause, OthersAsk, others_asked};
use kyubi_core::received::{ReceivedImage, WholeFetch, image_fetch, image_kept};
use kyubi_core::text_file::{SentText, TextFetch, text_fetch, text_kept};
use proptest::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const WHOLE: PreviewFetch = PreviewFetch::Fetch(PreviewFile::Image);

/// A number a setting may have, one that is out of bounds among them.
fn number() -> impl Strategy<Value = u32> {
    prop_oneof![
        0_u32..40,
        200_u32..300,
        4_000_u32..4_200,
        Just(u32::MAX),
        any::<u32>()
    ]
}

fn numbers() -> impl Strategy<Value = MediaNumbers> {
    (number(), number(), number(), number(), number(), number()).prop_map(
        |(auto_mb, largest_mb, svg_mb, svg_seconds, text_preview_kb, text_mb)| MediaNumbers {
            auto_mb,
            largest_mb,
            svg_mb,
            svg_seconds,
            text_preview_kb,
            text_mb,
        },
    )
}

/// What the table makes of `numbers`: each within its bounds, and what loads
/// by itself no larger than what loads at all.
struct Table {
    auto: u64,
    largest: u64,
    svg: u64,
    svg_ms: u64,
    text_preview: u64,
    text: u64,
}

fn table(numbers: &MediaNumbers) -> Table {
    let within = |number: u32, most: u32| u64::from(number.clamp(1, most));
    let largest = within(numbers.largest_mb, 256) * MIB;
    let text = within(numbers.text_mb, 64) * MIB;
    Table {
        auto: largest.min(within(numbers.auto_mb, 256) * MIB),
        largest,
        svg: within(numbers.svg_mb, 16) * MIB,
        svg_ms: within(numbers.svg_seconds, 30) * 1000,
        text_preview: text.min(within(numbers.text_preview_kb, 4096) * KIB),
        text,
    }
}

/// A size near one of `limits`, or any.
fn size(table: &Table, pick: u8, off: i8) -> u64 {
    let limits = [
        table.auto,
        table.largest,
        table.svg,
        table.text_preview,
        table.text,
        8 * MIB,
        0,
        u64::MAX,
    ];
    limits[usize::from(pick) % limits.len()].saturating_add_signed(off.into())
}

#[test]
fn without_settings_the_limits_are_those_of_before() {
    let limits = MediaLimits::defaults();
    assert_eq!(limits.auto_bytes(), 8 * MIB);
    assert_eq!(limits.largest_bytes(), 64 * MIB);
    assert_eq!(limits.svg_bytes(), MIB);
    assert_eq!(limits.svg_ms(), 2_000);
    assert_eq!(limits.text_preview_bytes(), 256 * KIB);
    assert_eq!(limits.text_bytes(), 4 * MIB);
}

proptest! {
    #[test]
    fn every_number_counts_within_its_bounds(numbers in numbers()) {
        let (limits, table) = (MediaLimits::of(numbers), table(&numbers));
        prop_assert_eq!(limits.auto_bytes(), table.auto);
        prop_assert_eq!(limits.largest_bytes(), table.largest);
        prop_assert_eq!(limits.svg_bytes(), table.svg);
        prop_assert_eq!(limits.svg_ms(), table.svg_ms);
        prop_assert_eq!(limits.text_preview_bytes(), table.text_preview);
        prop_assert_eq!(limits.text_bytes(), table.text);
    }

    /// An encrypted image without a thumbnail, in the timeline and in the
    /// viewer, and one that plays.
    #[test]
    fn a_picture_has_the_limits_that_are_set(
        numbers in numbers(), pick in any::<u8>(), off in -2_i8..3, clicked in any::<bool>(),
    ) {
        let (limits, table) = (MediaLimits::of(numbers), table(&numbers));
        let bytes = size(&table, pick, off);
        let image = PreviewImage {
            pending: false,
            encrypted: true,
            thumbnail: SenderThumbnail::Absent,
            size: Some(bytes),
            drawing: false,
            clicked,
        };
        let expected = if bytes > table.largest {
            PreviewFetch::TooLarge
        } else if bytes > table.auto && !clicked {
            PreviewFetch::NeedsClick
        } else {
            WHOLE
        };
        prop_assert_eq!(preview_fetch(&image, &limits), expected);
        let most = if clicked { table.largest } else { table.auto };
        prop_assert_eq!(preview_limit(WHOLE, clicked, &limits), most);
        if bytes > most {
            let waits = preview_over(WHOLE, clicked, bytes, &limits) == PreviewOver::NeedsClick;
            prop_assert_eq!(waits, bytes <= table.largest);
        }

        let whole = ReceivedImage { pending: false, size: Some(bytes) };
        let fetched = image_fetch(&whole, &limits) == WholeFetch::Fetch;
        prop_assert_eq!(fetched, bytes <= table.largest);
        prop_assert_eq!(image_kept(bytes, &limits), bytes <= table.largest);

        let plays = FileFacts {
            motion: Motion::Plays,
            tried: true,
            pressed: clicked,
            rested: true,
            size: Some(bytes),
            loads: true,
            local: false,
        };
        let expected = if bytes > table.largest {
            FileStep::TooLarge
        } else if bytes > table.auto && !clicked {
            FileStep::WaitsForPress
        } else {
            FileStep::Fetch
        };
        prop_assert!(file_step(plays, &limits) == expected);
    }

    /// The homeserver's small copy has the limit without a click, also on
    /// one, and never over 8 MiB.
    #[test]
    fn a_click_lifts_nothing_for_a_small_copy(numbers in numbers(), clicked in any::<bool>()) {
        let served = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
        let limits = MediaLimits::of(numbers);
        let most = table(&numbers).auto.min(8 * MIB);
        prop_assert_eq!(preview_limit(served, clicked, &limits), most);
    }

    #[test]
    fn a_text_has_the_limits_that_are_set(
        numbers in numbers(), pick in any::<u8>(), off in -2_i8..3, opened in any::<bool>(),
    ) {
        let (limits, table) = (MediaLimits::of(numbers), table(&numbers));
        let bytes = size(&table, pick, off);
        let file = SentText {
            claimed: true,
            refused: false,
            pending: false,
            size: Some(bytes),
            opened,
        };
        let expected = if bytes > table.text {
            TextFetch::TooLarge
        } else if bytes > table.text_preview && !opened {
            TextFetch::NotLoaded
        } else {
            TextFetch::Fetch
        };
        prop_assert!(text_fetch(&file, &limits) == expected, "{bytes}, {opened}");
        let most = if opened { table.text } else { table.text_preview };
        prop_assert_eq!(text_kept(bytes, opened, &limits), bytes <= most);
    }
}

/// D1201: one place fewer than there are, and at least one.
#[test]
fn one_account_leaves_the_others_a_place() {
    let places = [1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    for (at_once, expected) in (0_u32..).zip(places) {
        assert_eq!(of_one_account(at_once), expected, "{at_once}");
    }
    assert_eq!(of_one_account(u32::MAX), u32::MAX - 1);
}

/// D1203: what begins as a gzip file does, by its first three bytes.
#[test]
fn a_packed_file_is_one_by_its_first_bytes() {
    let some = [0x1f, 0x8b, 0x08, 0x3c, 0x20, 0xef, 0xbb, 0xbf, 0x00];
    let mut files: Vec<Vec<u8>> = vec![Vec::new()];
    for length in 0..4 {
        let longer: Vec<Vec<u8>> = files
            .iter()
            .filter(|file| file.len() == length)
            .flat_map(|file| some.map(|byte| [file.as_slice(), &[byte]].concat()))
            .collect();
        files.extend(longer);
    }
    for file in &files {
        let packed = file.starts_with(&[0x1f, 0x8b, 8]);
        assert_eq!(is_packed(file), packed, "{file:x?}");
        let text = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);
        let opens = text.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<');
        for fetch in [WHOLE, PreviewFetch::Fetch(PreviewFile::Drawing)] {
            assert_eq!(is_drawing(fetch, file), packed || opens, "{file:x?}");
        }
        let served = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
        assert!(!is_drawing(served, file), "{file:x?}");
    }
}

/// D1204, as its list says it.
#[test]
fn the_other_accounts_ask_as_is_set() {
    for cause in [
        Cause::Opened,
        Cause::Refreshed,
        Cause::KeysAsked,
        Cause::Restored,
    ] {
        for met in [false, true] {
            assert!(!others_asked(cause, met, OthersAsk::Never));
            let refreshed = matches!(cause, Cause::Refreshed);
            assert_eq!(others_asked(cause, met, OthersAsk::OnRefresh), refreshed);
            let asks = match cause {
                Cause::Opened | Cause::KeysAsked => met,
                Cause::Refreshed => true,
                Cause::Restored => false,
            };
            assert_eq!(others_asked(cause, met, OthersAsk::Always), asks);
        }
    }
}
