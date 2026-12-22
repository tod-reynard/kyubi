// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of `kyubi_core::received` (component 97 of
//! verification.md, RF-1 to RF-11), written by neither Verus role (D77), and
//! kept here because the verified core holds no tests. What it expects is
//! D301's: 64 MiB, what `enter` opens, and the steps of the zoom.

use kyubi_core::received::{
    MessageFile, Opens, ReceivedImage, ViewZoom, WholeFetch, image_fetch, image_kept,
    message_opens, zoom_clicked, zoom_stepped,
};
use proptest::prelude::*;

/// The steps of the zoom, in thousandths.
const STEPS: [u32; 13] = [
    50, 100, 250, 330, 500, 670, 1000, 1500, 2000, 3000, 4000, 6000, 8000,
];
const MIB_64: u64 = 64 << 20;

/// The scale `zoom` shows where `fit` is the one that fits.
fn shown(zoom: ViewZoom, fit: u32) -> u32 {
    match zoom {
        ViewZoom::Fit => fit,
        ViewZoom::Scale(scale) => scale,
    }
}

#[test]
fn rf1_to_rf5_an_image_over_64_mib_is_not_fetched() {
    let ask = |pending, size| image_fetch(&ReceivedImage { pending, size });
    for size in [
        None,
        Some(0),
        Some(MIB_64),
        Some(MIB_64 + 1),
        Some(u64::MAX),
    ] {
        assert_eq!(ask(true, size), WholeFetch::Stored);
        let small = size.is_none_or(|size| size <= MIB_64);
        assert_eq!((ask(false, size) == WholeFetch::Fetch), small);
        assert_ne!((ask(false, size) == WholeFetch::TooLarge), small);
        assert_eq!(size.is_none_or(image_kept), small);
    }
}

#[test]
fn rf7_a_file_opens_before_a_link() {
    for links in [false, true] {
        assert_eq!(message_opens(MessageFile::Image, links), Opens::Viewer);
        assert_eq!(message_opens(MessageFile::Other, links), Opens::Save);
    }
    assert_eq!(message_opens(MessageFile::None, true), Opens::Link);
    assert_eq!(message_opens(MessageFile::None, false), Opens::Nothing);
}

/// RF-8 to RF-10: held down, a key goes through the steps on its side of the
/// fit and through the fit itself, one after another, and stops at the last.
#[test]
fn rf10_a_walk_visits_every_step() {
    for fit in [1, 49, 50, 180, 250, 999, 1000] {
        for closer in [true, false] {
            let mut at = if closer { fit } else { 8000 };
            let mut visited = vec![at];
            for _ in 0..40 {
                let next = shown(zoom_stepped(at, fit, closer), fit);
                if next == at {
                    break;
                }
                at = next;
                visited.push(at);
            }
            let mut expected: Vec<u32> = STEPS.into_iter().chain([fit]).collect();
            expected.retain(|step| *step >= fit);
            expected.sort_unstable();
            expected.dedup();
            if !closer {
                expected.reverse();
            }
            assert_eq!(visited, expected, "fit {fit}, closer {closer}");
        }
    }
}

proptest! {
    /// From the fit or closer, a step goes strictly the way it was asked, or
    /// stays at the end, and skips no step between.
    #[test]
    fn rf8_rf9_a_step_goes_one_step(over in 0u32..=8000, fit in 1u32..=1000, closer: bool) {
        let at = fit + over;
        let next = shown(zoom_stepped(at, fit, closer), fit);
        let mut between = STEPS.into_iter().chain([fit]).filter(|step| {
            if closer { *step > at } else { *step < at && *step >= fit }
        });
        if next == at {
            // Farther than the fit there is nothing to go to.
            prop_assert!(between.next().is_none());
        } else {
            prop_assert!((next > at) == closer);
            let skipped = between.any(|step| if closer { step < next } else { step > next });
            prop_assert!(!skipped);
        }
    }

    /// A click goes between the fit and one for one.
    #[test]
    fn rf11_a_click_goes_there_and_back(at in 1u32..=8000, fit in 1u32..=1000) {
        prop_assert!(zoom_clicked(ViewZoom::Scale(at), fit) == ViewZoom::Fit);
        let there = zoom_clicked(ViewZoom::Fit, fit);
        prop_assert_eq!(shown(there, fit), 1000);
    }
}
