// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How many device pixels a picture covers, and how large a thumbnail is
//! drawn (EX-1, floating-point pixel geometry; D143).
//!
//! Plain numbers only and no other crate, so that Kani builds it in
//! `kyubi-media`, which includes this file under `cfg(kani)`: Kani cannot
//! build GPUI (testing-and-automation.md §9). Its harnesses are below.

/// `value` rounded to a whole number, a half towards zero, as GPUI rounds
/// an edge to a device pixel (its `round_half_toward_zero`, gpui 0.3.0's
/// `util.rs`).
fn round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

/// The device pixels between the edges at logical `start` and
/// `start + length` on a display scaled by `scale`: each edge rounded as
/// GPUI rounds it when it paints an image, so a picture of this many pixels
/// is drawn one to one. Zero for a span of no pixels, a negative one, or
/// any input that is not finite.
pub(crate) fn device_span(start: f32, length: f32, scale: f32) -> u32 {
    let near = round_half_toward_zero(start * scale);
    let far = round_half_toward_zero((start + length) * scale);
    let span = far - near;
    if span.is_finite() && span > 0. {
        whole(span)
    } else {
        0
    }
}

/// A positive whole number of pixels as a count.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a positive whole number; past u32::MAX the cast saturates, and no \
              picture is that large"
)]
fn whole(pixels: f32) -> u32 {
    pixels as u32
}

/// The logical size a thumbnail of `width` by `height` pixels is drawn at:
/// one logical pixel per pixel, shrunk where needed to fit `most` by `most`
/// with its proportions kept, as `img()` drew it with that maximum width
/// and height. A side of no pixels counts as one.
#[expect(
    clippy::cast_precision_loss,
    reason = "exact for every side up to 2^24; a decoded picture has none over 4096"
)]
pub(crate) fn thumbnail_size(width: u32, height: u32, most: f32) -> (f32, f32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let most = if most.is_finite() && most > 0. {
        most
    } else {
        0.
    };
    if width <= most && height <= most {
        (width, height)
    } else if width >= height {
        // The width is the bound; the height shrinks with it, and never past
        // `most`, since it is at most the width.
        (most, height * most / width)
    } else {
        (width * most / height, most)
    }
}

/// Kani's bounded model checks (testing-and-automation.md §9).
#[cfg(kani)]
mod model_check {
    use super::{device_span, thumbnail_size};

    /// A span never panics, for every start, length and scale; a span of
    /// a finite length at a finite place on a finite scale, all within a
    /// million, is within one pixel of its length times the scale on each
    /// side.
    #[kani::proof]
    fn every_span_is_within_a_pixel_of_its_length() {
        let (start, length, scale): (f32, f32, f32) = (kani::any(), kani::any(), kani::any());
        let span = device_span(start, length, scale);
        let bounded = |v: f32| v.is_finite() && v.abs() <= 1_000.;
        if bounded(start) && bounded(length) && scale.is_finite() && (0. ..=8.).contains(&scale) {
            let exact = length * scale;
            assert!((span as f32) <= exact.max(0.) + 2.);
            assert!((span as f32) >= exact - 2.);
        }
    }

    /// A thumbnail's size never panics, is never larger than its picture
    /// nor than `most` on either side, and is never negative.
    #[kani::proof]
    fn a_thumbnail_fits_its_bound() {
        let (width, height, most): (u32, u32, f32) = (kani::any(), kani::any(), kani::any());
        kani::assume(width <= 4096 && height <= 4096);
        let (w, h) = thumbnail_size(width, height, most);
        assert!(w >= 0. && h >= 0.);
        assert!(w <= width.max(1) as f32 && h <= height.max(1) as f32);
        if most.is_finite() && most > 0. {
            assert!(w <= most && h <= most);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{device_span, thumbnail_size};

    #[test]
    fn a_span_counts_the_pixels_between_rounded_edges() {
        assert_eq!(device_span(0., 28., 1.), 28);
        assert_eq!(device_span(10., 28., 1.25), 35);
        assert_eq!(device_span(0.3, 13., 1.5), 20);
        assert_eq!(device_span(5., 16., 2.), 32);
    }

    #[test]
    fn a_span_of_nothing_is_no_pixels() {
        assert_eq!(device_span(0., 0., 1.), 0);
        assert_eq!(device_span(4., -3., 1.), 0);
        assert_eq!(device_span(f32::NAN, 10., 1.), 0);
        assert_eq!(device_span(0., f32::INFINITY, 1.), 0);
        assert_eq!(device_span(0., 10., f32::NAN), 0);
    }

    #[test]
    fn a_thumbnail_shrinks_to_its_bound_and_never_grows() {
        assert_eq!(thumbnail_size(480, 240, 240.), (240., 120.));
        assert_eq!(thumbnail_size(100, 400, 240.), (60., 240.));
        assert_eq!(thumbnail_size(100, 50, 240.), (100., 50.));
        assert_eq!(thumbnail_size(0, 0, 240.), (1., 1.));
        assert_eq!(thumbnail_size(100, 50, f32::NAN), (0., 0.));
        assert_eq!(thumbnail_size(400, 100, 240.), (240., 60.));
        let (width, height) = thumbnail_size(4096, 4095, 240.);
        assert!(width <= 240. && height <= 240.);
    }
}
