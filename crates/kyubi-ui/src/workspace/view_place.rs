// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the media viewer draws its image (EX-1, floating-point pixel
//! geometry; D301): the scale that fits it, its size at a scale, and how far
//! it may be moved. Which scale a key, a turn of the wheel or a click goes
//! to is the core's (`kyubi_core::received`).
//!
//! A scale is in thousandths of a device pixel for each pixel of the image,
//! as the core counts it. Lengths are in logical pixels, of which a display
//! scaled by `display` has that many device pixels each, and an offset is
//! from the middle of the stage, the part of the window the image is drawn
//! in, to the middle of the image.
//!
//! Plain numbers only and no other crate, so that Kani builds it in
//! `kyubi-media`, as it does `device_px.rs`. Its harnesses are below.

/// A width and a height, or the two parts of an offset.
pub(crate) type Pair = (f32, f32);

/// The scale at which the whole of an image of `image` pixels is as large as
/// `stage` holds, and never more than one device pixel for each of its
/// pixels. At least 1.
pub(crate) fn fit(image: (u32, u32), stage: Pair, display: f32) -> u32 {
    let (width, height) = sides(image);
    let held = (stage.0 * display / width).min(stage.1 * display / height);
    if held.is_finite() {
        whole((held * 1000.).clamp(1., 1000.))
    } else {
        1000
    }
}

/// The longest side the viewer gets of an image, which is shrunk to it
/// (`kyubi_matrix`'s `downloads.rs`).
const LONGEST: u32 = 4096;

/// A preview this wide or this high was most likely shrunk: no side of one
/// is longer than 640 pixels, and the thumbnail homeservers are asked for is
/// no higher than 600 (`kyubi_matrix`'s `previews.rs`).
const SHRUNK: (u32, u32) = (640, 600);

/// The pixels an image most likely has, of which there is only a `preview`
/// yet, so that the preview stands where the image will be: as many as its
/// sender `declared`, also where they named its sides before it was turned
/// upright. Where they declared none, or a size of another shape, it is taken
/// to be larger than any stage if the preview is a shrunk one, and the
/// preview's own size otherwise.
pub(crate) fn expected(declared: Option<(u32, u32)>, preview: (u32, u32)) -> (u32, u32) {
    let shaped = |of: (u32, u32)| {
        // Rounded once by the server and once here, each side of a thumbnail
        // is up to two pixels off: is there a scale that gives both?
        let (is, said) = (sides(preview), sides(of));
        let least = ((is.0 - 2.) / said.0).max((is.1 - 2.) / said.1);
        let most = ((is.0 + 2.) / said.0).min((is.1 + 2.) / said.1);
        least <= most
    };
    let turned = declared.map(|(width, height)| (height, width));
    match [declared, turned]
        .into_iter()
        .flatten()
        .find(|of| shaped(*of))
    {
        Some(size) if size.0.max(size.1) > LONGEST => longest(size),
        Some(size) => size,
        None if preview.0 >= SHRUNK.0 || preview.1 >= SHRUNK.1 => longest(preview),
        None => preview,
    }
}

/// `width` by `height` with [`LONGEST`] as the longer side.
fn longest((width, height): (u32, u32)) -> (u32, u32) {
    let long = u64::from(width.max(height).max(1));
    let scaled = |side: u32| {
        let side = u64::from(side) * u64::from(LONGEST) / long;
        u32::try_from(side).unwrap_or(LONGEST).max(1)
    };
    (scaled(width), scaled(height))
}

/// The size an image of `image` pixels is drawn at `scale`.
pub(crate) fn drawn((width, height): (u32, u32), scale: u32, display: f32) -> Pair {
    let display = if display.is_finite() && display > 0. {
        display
    } else {
        1.
    };
    let (width, height) = sides((width, height));
    let by = count(scale) / 1000. / display;
    (width * by, height * by)
}

/// The nearest offset to `offset` that shows no gap a `drawn` image of that
/// size could fill: none along a side the stage holds, and along a longer
/// one no further than its edge.
pub(crate) fn kept(offset: Pair, drawn: Pair, stage: Pair) -> Pair {
    let along = |offset: f32, drawn: f32, stage: f32| {
        let most = (drawn - stage) / 2.;
        if most > 0. && offset.is_finite() {
            offset.max(-most).min(most)
        } else {
            0.
        }
    };
    (
        along(offset.0, drawn.0, stage.0),
        along(offset.1, drawn.1, stage.1),
    )
}

/// The offset after the scale goes from `from` to `to`, that leaves the part
/// of the image under `pointer`, itself from the middle of the stage, where
/// it is.
pub(crate) fn zoomed(offset: Pair, pointer: Pair, from: u32, to: u32) -> Pair {
    let by = count(to) / count(from.max(1));
    let along = |offset: f32, pointer: f32| pointer - (pointer - offset) * by;
    (along(offset.0, pointer.0), along(offset.1, pointer.1))
}

/// Whether `point`, from the middle of the stage, is on an image of `drawn`
/// size at `offset`.
pub(crate) fn on_image(point: Pair, offset: Pair, drawn: Pair) -> bool {
    (point.0 - offset.0).abs() <= drawn.0 / 2. && (point.1 - offset.1).abs() <= drawn.1 / 2.
}

/// An image's sides, one with no pixels counting as one.
fn sides((width, height): (u32, u32)) -> Pair {
    (count(width.max(1)), count(height.max(1)))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "exact up to 2^24; a decoded picture has no side over 4096, and a scale is at most 8000"
)]
fn count(of: u32) -> f32 {
    of as f32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "called with 1 to 1000"
)]
fn whole(scale: f32) -> u32 {
    scale as u32
}

/// Kani's bounded model checks (testing-and-automation.md §9). What the
/// scales and sizes are is checked by `tests` below, since Kani does not
/// finish a symbolic float division.
#[cfg(kani)]
mod model_check {
    use super::{kept, on_image};

    fn length() -> f32 {
        let length: f32 = kani::any();
        kani::assume((0. ..=1_000_000.).contains(&length));
        length
    }

    /// However far it is moved, an image leaves no gap it could fill, and
    /// one the stage holds stays in the middle.
    #[kani::proof]
    fn a_moved_image_leaves_no_gap() {
        let (offset, drawn, stage): (f32, f32, f32) = (kani::any(), length(), length());
        let (across, down) = kept((offset, 0.), (drawn, 0.), (stage, stage));
        assert!(down == 0.);
        if drawn <= stage {
            assert!(across == 0.);
        } else {
            assert!(across.abs() <= (drawn - stage) / 2.);
        }
    }

    /// Nothing about a place on the image panics.
    #[kani::proof]
    fn a_place_never_panics() {
        let _ = on_image(
            (length(), length()),
            (length(), length()),
            (length(), length()),
        );
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Pair, drawn, expected, fit, kept, on_image, zoomed};

    #[test]
    fn an_image_is_fitted_and_never_enlarged() {
        assert_eq!(fit((4000, 3000), (1000., 1000.), 1.), 250);
        assert_eq!(fit((4000, 3000), (1000., 1000.), 2.), 500);
        assert_eq!(fit((3000, 4000), (1000., 1000.), 1.), 250);
        assert_eq!(fit((40, 20), (1000., 1000.), 1.), 1000);
        assert_eq!(fit((4096, 1), (1., 1.), 1.), 1);
        assert_eq!(fit((0, 0), (1000., 1000.), 1.), 1000);
        assert_eq!(fit((10, 10), (0., 0.), 1.), 1);
        assert_eq!(fit((10, 10), (f32::NAN, f32::NAN), 1.), 1000);
    }

    #[test]
    fn one_image_pixel_covers_one_device_pixel_at_a_thousand() {
        assert_eq!(drawn((400, 200), 1000, 1.), (400., 200.));
        assert_eq!(drawn((400, 200), 1000, 2.), (200., 100.));
        assert_eq!(drawn((400, 200), 8000, 1.), (3200., 1600.));
        assert_eq!(drawn((400, 200), 1000, 0.), (400., 200.));
    }

    #[test]
    fn a_place_beside_the_image_is_not_on_it() {
        assert!(on_image((0., 0.), (0., 0.), (10., 10.)));
        assert!(on_image((104., 0.), (100., 0.), (10., 10.)));
        assert!(!on_image((106., 0.), (100., 0.), (10., 10.)));
        assert!(!on_image((0., 6.), (0., 0.), (10., 10.)));
    }

    /// A preview stands where its image will be.
    #[test]
    fn a_preview_stands_where_its_image_will_be() {
        let thumbnail = (640, 427);
        assert_eq!(expected(Some((3000, 2000)), thumbnail), (3000, 2000));
        assert_eq!(expected(Some((400, 200)), (40, 20)), (400, 200));
        assert_eq!(
            expected(Some((2000, 3000)), thumbnail),
            (3000, 2000),
            "declared before it was turned"
        );
        assert_eq!(expected(Some((6000, 4000)), thumbnail), (4096, 2730));
        assert_eq!(expected(None, thumbnail), (4096, 2732));
        assert_eq!(expected(None, (40, 20)), (40, 20));
        assert_eq!(expected(Some((100, 100)), (40, 20)), (40, 20));
        assert_eq!(expected(Some((0, 0)), (0, 0)), (0, 0));
    }

    fn within(most: f32) -> impl Strategy<Value = Pair> {
        (-most..most, -most..most)
    }

    fn stage() -> impl Strategy<Value = Pair> {
        (50f32..5000., 50f32..5000.)
    }

    fn image() -> impl Strategy<Value = (u32, u32)> {
        (1u32..=4096, 1u32..=4096)
    }

    proptest! {
        /// The thumbnail of a declared image is drawn in the very place the
        /// image is, whichever way its sides were rounded.
        #[test]
        fn a_thumbnail_has_its_images_size(image in image(), up in any::<bool>()) {
            let long = image.0.max(image.1);
            let side = |side: u32| {
                let scaled = side * 640;
                let whole = if up { scaled.div_ceil(long) } else { scaled / long };
                whole.max(1)
            };
            prop_assume!(long > 640);
            prop_assert_eq!(expected(Some(image), (side(image.0), side(image.1))), image);
        }

        /// A fitted image is held by the stage, but for a sliver whose scale
        /// would be under a thousandth, and is as large as the stage or its
        /// own pixels let it be.
        #[test]
        fn a_fitted_image_fills_its_stage(image in image(), stage in stage(), display in 0.5f32..4.) {
            let scale = fit(image, stage, display);
            prop_assert!((1..=1000).contains(&scale));
            let size = drawn(image, scale, display);
            prop_assert!(size.0 <= stage.0 * 1.001 && size.1 <= stage.1 * 1.001, "{size:?} in {stage:?}");
            let next = drawn(image, scale + 1, display);
            prop_assert!(
                scale == 1000 || next.0 >= stage.0 * 0.999 || next.1 >= stage.1 * 0.999,
                "{next:?} would still be held by {stage:?}"
            );
        }

        /// What is under the pointer stays there when the scale changes.
        #[test]
        fn a_zoom_holds_what_the_pointer_is_on(
            offset in within(3000.), pointer in within(3000.), from in 50u32..=8000, to in 50u32..=8000,
        ) {
            let after = zoomed(offset, pointer, from, to);
            // The image point under the pointer, in image pixels from its middle.
            let point = |offset: f32, pointer: f32, scale: u32| {
                f64::from(pointer - offset) / f64::from(scale)
            };
            for (before, now) in [
                (point(offset.0, pointer.0, from), point(after.0, pointer.0, to)),
                (point(offset.1, pointer.1, from), point(after.1, pointer.1, to)),
            ] {
                prop_assert!((before - now).abs() < 0.01 * before.abs().max(1.), "{before} {now}");
            }
        }

        /// However far it is moved, an image leaves no gap it could fill, and
        /// is moved no more than that takes.
        #[test]
        fn a_moved_image_leaves_no_gap(
            offset in within(20_000.), size in (1f32..20_000., 1f32..20_000.), stage in stage(),
        ) {
            let after = kept(offset, size, stage);
            for (asked, got, drawn, stage) in [
                (offset.0, after.0, size.0, stage.0),
                (offset.1, after.1, size.1, stage.1),
            ] {
                if drawn <= stage {
                    prop_assert!(got.abs() < f32::EPSILON);
                } else {
                    let edge = (drawn - stage) / 2.;
                    prop_assert!(got.abs() <= edge);
                    prop_assert!(
                        (got - asked).abs() < 0.01 || (got.abs() - edge).abs() < 0.01
                    );
                }
            }
        }
    }
}
