// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Images made the size they are drawn at, so that the GPU never shrinks
//! them ([D143](../../../docs/architecture.md#decision-records)).
//!
//! GPUI uploads an image at its own size and samples it once per screen
//! pixel, bilinearly and without mipmaps. Drawn at less than half its size,
//! each screen pixel reads four of the many pixels it covers, and thin
//! lines and edges break up. So the interface hands GPUI pictures of
//! exactly the device pixels they cover, made here, and GPUI draws each
//! pixel once.
//!
//! Every resize here weighs the colours by their alpha first (premultiplied
//! alpha), so a transparent pixel's colour, usually black, does not bleed
//! a dark fringe into an edge it borders.

use image::imageops::FilterType;
use image::{DynamicImage, Rgba32FImage, RgbaImage};

use crate::MediaError;
use crate::avatar::{BOUNDS, fit};
use crate::decode::{ImageFormat, prepare_within};
use crate::sniff::sniff;

/// The filter a picture is made with for drawing: a cubic whose support
/// covers every source pixel under a screen pixel, sharper than a tent and
/// without Lanczos's ringing at a hard edge.
const DRAWN: FilterType = FilterType::CatmullRom;

/// How a resize treats a target whose proportions differ from the image's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Stretch to the target.
    Exact,
    /// Scale to cover the target, keeping the proportions, and cut off
    /// what lies outside it, evenly on both sides.
    Cover,
}

/// `image` resized to cover `width` by `height` pixels and cut to them, as
/// CSS's `object-fit: cover` draws it.
#[must_use]
pub fn cover(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    resample(image, width, height, DRAWN, Fit::Cover)
}

/// Decodes the image in `bytes` for drawing: the decoder its sniffed type
/// names, under the limits an avatar is decoded with, and then shrunk so
/// its shorter side is at most `side` pixels. An animated image gives its
/// first frame.
///
/// # Errors
///
/// [`MediaError::Decode`] when the bytes are no image kyubi decodes itself
/// or a side is over 4096 pixels, and what [`crate::decode::prepare`]
/// reports.
pub fn picture(bytes: &[u8], side: u32) -> Result<RgbaImage, MediaError> {
    let format = ImageFormat::of(sniff(bytes).mime).ok_or(MediaError::Decode)?;
    let image = prepare_within(format, bytes, BOUNDS)?.into_rgba8();
    let (width, height) = fit(image.width(), image.height(), side);
    Ok(resample(&image, width, height, DRAWN, Fit::Exact))
}

/// `image` resized to `width` by `height` (each at least 1) with `filter`,
/// in premultiplied alpha.
pub(crate) fn resample(
    image: &RgbaImage,
    width: u32,
    height: u32,
    filter: FilterType,
    fit: Fit,
) -> RgbaImage {
    let (width, height) = (width.max(1), height.max(1));
    if image.dimensions() == (width, height) {
        return image.clone();
    }
    let mut weighed = DynamicImage::ImageRgba8(image.clone()).into_rgba32f();
    for pixel in weighed.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        pixel.0 = [red * alpha, green * alpha, blue * alpha, alpha];
    }
    let weighed = DynamicImage::ImageRgba32F(weighed);
    let sized = match fit {
        Fit::Exact => weighed.resize_exact(width, height, filter),
        Fit::Cover => weighed.resize_to_fill(width, height, filter),
    };
    unweigh(&sized.into_rgba32f())
}

/// Premultiplied pixels back to straight 8-bit ones. A cubic overshoots at
/// an edge, so alpha is clamped to `0..=1` and each colour to at most its
/// alpha before dividing.
fn unweigh(image: &Rgba32FImage) -> RgbaImage {
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let [red, green, blue, alpha] = image.get_pixel(x, y).0;
        let alpha = if alpha.is_finite() {
            alpha.clamp(0., 1.)
        } else {
            0.
        };
        let colour = |weighed: f32| {
            if alpha <= 0. || !weighed.is_finite() {
                0
            } else {
                to_byte(weighed.clamp(0., alpha) / alpha)
            }
        };
        image::Rgba([colour(red), colour(green), colour(blue), to_byte(alpha)])
    })
}

/// A fraction in `0..=1` as a byte, rounded to the nearest.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "in 0.5..=255.5 after the clamp, so the cast drops only the fraction"
)]
fn to_byte(fraction: f32) -> u8 {
    (fraction.clamp(0., 1.) * 255. + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageFormat as Codec, Rgba, RgbaImage};

    use super::{cover, picture};
    use crate::MediaError;

    /// A PNG of `image`.
    fn png(image: &RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut out, Codec::Png)
            .expect("a PNG encodes");
        out.into_inner()
    }

    #[test]
    fn a_picture_covers_its_target_exactly() {
        let wide = RgbaImage::from_pixel(96, 48, Rgba([10, 200, 30, 255]));
        for (width, height) in [(28, 28), (13, 13), (40, 17), (1, 1), (96, 48), (200, 100)] {
            let sized = cover(&wide, width, height);
            assert_eq!(sized.dimensions(), (width, height));
            assert!(
                sized.pixels().all(|p| p.0 == [10, 200, 30, 255]),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn a_target_of_no_pixels_is_one() {
        let image = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 255]));
        assert_eq!(cover(&image, 0, 0).dimensions(), (1, 1));
    }

    /// A white disc on transparent black, shrunk, keeps a white edge: no
    /// pixel of it darkens towards the black of the transparent pixels
    /// around it, which a resize of straight alpha would draw as a dark
    /// ring (B92).
    #[test]
    fn a_transparent_edge_draws_no_dark_fringe() {
        let disc = RgbaImage::from_fn(96, 96, |x, y| {
            let (dx, dy) = (f64::from(x) - 47.5, f64::from(y) - 47.5);
            if dx.hypot(dy) <= 40. {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let small = cover(&disc, 28, 28);
        for pixel in small.pixels().filter(|p| p.0[3] > 0) {
            assert!(
                pixel.0[..3].iter().all(|&c| c >= 250),
                "an edge pixel darkened: {:?}",
                pixel.0
            );
        }
    }

    /// A one-pixel black line every third pixel, shrunk three times, is an
    /// even grey of a third black: every source pixel counts. Sampling one
    /// point under each screen pixel, as GPUI does, lands on a white pixel
    /// every time here and draws no line at all (B92). The outermost
    /// columns have a cut-off filter and are left out.
    #[test]
    fn thin_lines_shrink_to_an_even_tone() {
        let lines = RgbaImage::from_fn(96, 96, |x, _| {
            if x % 3 == 0 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let small = cover(&lines, 32, 32);
        for (x, y, pixel) in small.enumerate_pixels() {
            if (1..31).contains(&x) {
                let grey = pixel.0[0];
                assert!((166..=174).contains(&grey), "({x}, {y}) is {grey}");
            }
        }
    }

    #[test]
    fn a_picture_is_decoded_and_shrunk_to_its_side() {
        let image = RgbaImage::from_pixel(300, 200, Rgba([200, 40, 90, 255]));
        let decoded = picture(&png(&image), 96).expect("a PNG decodes");
        assert_eq!(decoded.dimensions(), (144, 96));
        let small = RgbaImage::from_pixel(30, 20, Rgba([1, 2, 3, 255]));
        let kept = picture(&png(&small), 96).expect("a PNG decodes");
        assert_eq!(kept.dimensions(), (30, 20), "nothing is scaled up");
    }

    #[test]
    fn bytes_that_are_no_image_are_no_picture() {
        for bytes in [&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..], b""] {
            assert!(matches!(picture(bytes, 96), Err(MediaError::Decode)));
        }
    }
}
