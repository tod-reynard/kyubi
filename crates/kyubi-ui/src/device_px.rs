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

/// Kani's bounded model checks (testing-and-automation.md §9): no input
/// panics. What the results are is checked by `tests` below over every size
/// and a grid of places, since Kani did not finish a symbolic float division
/// in 150 minutes.
#[cfg(kani)]
mod model_check {
    use super::{device_span, thumbnail_size};

    /// A span never panics and computes no NaN, for every start and length
    /// within a million logical pixels and every scale up to 100. Outside
    /// them (an infinity times zero) a NaN may arise, which Kani reports and
    /// `device_span` answers with no pixels.
    #[kani::proof]
    fn a_span_never_panics() {
        let (start, length, scale): (f32, f32, f32) = (kani::any(), kani::any(), kani::any());
        kani::assume(start.abs() <= 1_000_000. && length.abs() <= 1_000_000.);
        kani::assume((0. ..=100.).contains(&scale));
        let _ = device_span(start, length, scale);
    }

    /// A thumbnail's size never panics, for every width, height and bound.
    #[kani::proof]
    fn a_thumbnail_size_never_panics() {
        let _ = thumbnail_size(kani::any(), kani::any(), kani::any());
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

    /// Every picture the decoder lets through, up to 4096 pixels a side: its
    /// drawn size is positive and exceeds neither the picture nor the bound.
    #[test]
    fn every_thumbnail_fits_its_bound() {
        for width in 1_u16..=4096 {
            for height in 1_u16..=4096 {
                let (w, h) = thumbnail_size(width.into(), height.into(), 240.);
                assert!(
                    w > 0. && w <= f32::from(width).min(240.),
                    "{width}x{height} is {w} wide"
                );
                assert!(
                    h > 0. && h <= f32::from(height).min(240.),
                    "{width}x{height} is {h} high"
                );
            }
        }
    }

    /// At every scale a display offers, from every eighth of a pixel, a span
    /// is within a pixel of its length times the scale: each rounded edge
    /// moves by half a pixel at most.
    #[test]
    fn every_span_is_within_a_pixel_of_its_length() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 2.5, 3., 4.] {
            for start in (-80_i16..4000).step_by(7) {
                for length in 1_i16..=400 {
                    let (start, length) = (f32::from(start) / 8., f32::from(length) / 4.);
                    let span = f64::from(device_span(start, length, scale));
                    let exact = f64::from(length) * f64::from(scale);
                    assert!(
                        (span - exact).abs() <= 1.001,
                        "{length} from {start} at {scale} is {span} pixels, not {exact}"
                    );
                }
            }
        }
    }
}
