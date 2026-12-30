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

use std::collections::VecDeque;

use image::RgbaImage;

use crate::MediaError;
use crate::avatar::{BOUNDS, fit};
use crate::decode::{Bounds, ImageFormat, prepare_within};
use crate::sniff::sniff;

/// The filter a picture is made with for drawing: a cubic whose support
/// covers every source pixel under a screen pixel, sharper than a tent and
/// without Lanczos's ringing at a hard edge.
pub(crate) const DRAWN: Filter = Filter::CatmullRom;

/// What decoding a message's image for its preview may take: a photo of 50
/// megapixels, which an encrypted room's sender gives without a thumbnail,
/// is 8160 by 6120 pixels and 143 MiB. More than an avatar's
/// ([`crate::avatar`]), since no server could be asked for a smaller one.
/// Until it is shrunk a picture is held twice, once as RGBA (up to 256 MiB).
const PREVIEW_BOUNDS: Bounds = Bounds {
    side: 8192,
    alloc: 192 * 1024 * 1024,
};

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
    decoded_within(bytes, BOUNDS).map(|image| fitted(image, side))
}

/// `image` no larger than [`picture`] gives one.
#[must_use]
pub fn fitted(image: RgbaImage, side: u32) -> RgbaImage {
    let (width, height) = fit(image.width(), image.height(), side);
    shrunk(image, width, height, DRAWN)
}

/// [`picture`] for the image of a message, which may be a whole photo: a
/// side may be up to 8192 pixels. It is shrunk so that neither side is over
/// `side` pixels.
///
/// # Errors
///
/// As [`picture`]'s, for a side over 8192 pixels.
pub fn preview(bytes: &[u8], side: u32) -> Result<RgbaImage, MediaError> {
    decoded_within(bytes, PREVIEW_BOUNDS).map(|image| previewed(image, side))
}

/// `image` no larger than [`preview`] gives one.
#[must_use]
pub fn previewed(image: RgbaImage, side: u32) -> RgbaImage {
    let (width, height) = inside(image.width(), image.height(), side);
    shrunk(image, width, height, DRAWN)
}

/// `width` and `height` scaled down so that the longer is at most `side`,
/// and neither is nothing.
pub(crate) fn inside(width: u32, height: u32, side: u32) -> (u32, u32) {
    let (long, side) = (width.max(height).max(1), side.max(1));
    if long <= side {
        return (width.max(1), height.max(1));
    }
    let scale = |edge: u32| {
        let scaled = u64::from(edge) * u64::from(side) / u64::from(long);
        u32::try_from(scaled).unwrap_or(side).clamp(1, side)
    };
    (scale(width), scale(height))
}

/// The picture in `bytes`, decoded under `bounds`.
fn decoded_within(bytes: &[u8], bounds: Bounds) -> Result<RgbaImage, MediaError> {
    let format = ImageFormat::of(sniff(bytes).mime).ok_or(MediaError::Decode)?;
    Ok(prepare_within(format, bytes, bounds)?.into_rgba8())
}

/// `image` at `width` by `height` pixels (each at least 1, and no more than
/// its own), in premultiplied alpha. What is more than twice the target is
/// averaged down first, which is quicker.
pub(crate) fn shrunk(image: RgbaImage, width: u32, height: u32, filter: Filter) -> RgbaImage {
    let times = (image.width() / width.max(1)).min(image.height() / height.max(1));
    let image = if times > 1 {
        averaged(&image, times)
    } else {
        image
    };
    resample(&image, width, height, filter, Fit::Exact)
}

/// `image` with each square of `times` by `times` pixels made one, their
/// mean weighed by alpha. The rows and columns past the last whole square
/// are cut off, fewer than `times` of them. `times` is at least 1, and at
/// most each side.
#[must_use]
pub fn averaged(image: &RgbaImage, times: u32) -> RgbaImage {
    let count = u64::from(times) * u64::from(times);
    RgbaImage::from_fn(image.width() / times, image.height() / times, |x, y| {
        let mut sums = [0_u64; 3];
        let mut alphas = 0_u64;
        for row in y * times..(y + 1) * times {
            for column in x * times..(x + 1) * times {
                let [red, green, blue, alpha] = image.get_pixel(column, row).0.map(u64::from);
                for (sum, colour) in sums.iter_mut().zip([red, green, blue]) {
                    *sum += colour * alpha;
                }
                alphas += alpha;
            }
        }
        let mean = |sum: u64, of: u64| {
            let of = of.max(1);
            u8::try_from((sum + of / 2) / of).unwrap_or(u8::MAX)
        };
        let [red, green, blue] = sums.map(|sum| mean(sum, alphas));
        image::Rgba([red, green, blue, mean(alphas, count)])
    })
}

/// `image` resized to `width` by `height` (each at least 1) with `filter`,
/// in premultiplied alpha.
pub(crate) fn resample(
    image: &RgbaImage,
    width: u32,
    height: u32,
    filter: Filter,
    fit: Fit,
) -> RgbaImage {
    let (width, height) = (width.max(1), height.max(1));
    if image.dimensions() == (width, height) {
        return image.clone();
    }
    let (from_width, from_height) = image.dimensions();
    if from_width == 0 || from_height == 0 {
        return RgbaImage::new(width, height);
    }
    match fit {
        Fit::Exact => stretched(image, width, height, filter),
        Fit::Cover => {
            let (over_width, over_height) = covering((from_width, from_height), (width, height));
            let mut sized = stretched(image, over_width, over_height, filter);
            let (x, y) = ((over_width - width) / 2, (over_height - height) / 2);
            image::imageops::crop(&mut sized, x, y, width, height).to_image()
        }
    }
}

/// The smallest size of `from`'s proportions with no side below `to`'s.
fn covering(from: (u32, u32), to: (u32, u32)) -> (u32, u32) {
    let wide = u64::from(to.0) * u64::from(from.1) >= u64::from(to.1) * u64::from(from.0);
    // `edge` scaled by `of` over `by`, rounded, and at least `least`.
    let scaled = |edge: u32, of: u32, by: u32, least: u32| {
        let by = u64::from(by);
        let size = (u64::from(edge) * u64::from(of) + by / 2) / by;
        u32::try_from(size).unwrap_or(u32::MAX).max(least)
    };
    if wide {
        (to.0, scaled(from.1, to.0, from.0, to.1))
    } else {
        (scaled(from.0, to.1, from.1, to.0), to.1)
    }
}

/// The filters pictures are resized with.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Filter {
    /// The cubic of Catmull and Rom.
    CatmullRom,
    /// A sinc cut off by a wider one, three pixels to each side.
    Lanczos3,
}

impl Filter {
    /// How far from its middle it reaches, in target pixels.
    const fn support(self) -> f64 {
        match self {
            Self::CatmullRom => 2.,
            Self::Lanczos3 => 3.,
        }
    }

    /// Its weight at `x` target pixels from its middle.
    fn at(self, x: f64) -> f64 {
        let x = x.abs();
        if x >= self.support() {
            return 0.;
        }
        match self {
            Self::CatmullRom if x < 1. => (1.5 * x - 2.5) * x * x + 1.,
            Self::CatmullRom => ((-0.5 * x + 2.5) * x - 4.) * x + 2.,
            Self::Lanczos3 => {
                let sinc = |x: f64| {
                    let x = x * std::f64::consts::PI;
                    if x == 0. { 1. } else { x.sin() / x }
                };
                sinc(x) * sinc(x / 3.)
            }
        }
    }
}

/// What one target pixel takes of a row or a column: the first source pixel
/// and the weights from it on, whose sum is 1.
struct Taken {
    first: usize,
    weights: Vec<f32>,
}

/// What each of `to` target pixels takes of `from` source pixels, both at
/// least 1. `first` never falls from one to the next.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a place within `from`, which is a u32; a weight loses digits alone"
)]
fn takes(from: u32, to: u32, filter: Filter) -> Vec<Taken> {
    let ratio = f64::from(from) / f64::from(to);
    // Enlarging, a target pixel still takes what the filter spans.
    let spread = ratio.max(1.);
    let reach = filter.support() * spread;
    (0..to)
        .map(|at| {
            let middle = (f64::from(at) + 0.5) * ratio;
            let first = ((middle - reach).floor().max(0.) as u32).min(from - 1);
            let last = ((middle + reach).ceil() as u32).clamp(first + 1, from);
            let weights: Vec<f64> = (first..last)
                .map(|source| filter.at((f64::from(source) + 0.5 - middle) / spread))
                .collect();
            let sum: f64 = weights.iter().sum();
            Taken {
                first: first as usize,
                weights: weights.iter().map(|w| (w / sum) as f32).collect(),
            }
        })
        .collect()
}

/// The weighed sum of what `pixels` gives.
fn sum<'a>(weights: &[f32], pixels: impl Iterator<Item = &'a [f32; 4]>) -> [f32; 4] {
    let mut sums = [0_f32; 4];
    for (weight, pixel) in weights.iter().zip(pixels) {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += value * weight;
        }
    }
    sums
}

/// `image`, which has pixels, at exactly `width` by `height`, each at least
/// one. It goes row by row and keeps only the rows one target row takes: the
/// 16 bytes a pixel it works in are, for a whole photo, more than the
/// decoding process has (B862).
fn stretched(image: &RgbaImage, width: u32, height: u32, filter: Filter) -> RgbaImage {
    let across = takes(image.width(), width, filter);
    let down = takes(image.height(), height, filter);
    let mut source = image.rows();
    let mut weighed: Vec<[f32; 4]> = Vec::with_capacity(image.width() as usize);
    // The rows from `top` on, as wide as the target.
    let mut rows: VecDeque<Vec<[f32; 4]>> = VecDeque::new();
    let mut top = 0;
    let mut out = Vec::with_capacity(4 * width as usize * height as usize);
    for Taken { first, weights } in &down {
        while top < *first {
            // A target row may take none of what lies between it and the one
            // before.
            if rows.pop_front().is_none() {
                let _unused = source.next();
            }
            top += 1;
        }
        while rows.len() < weights.len()
            && let Some(row) = source.next()
        {
            weighed.clear();
            weighed.extend(row.map(|pixel| weigh(*pixel)));
            let narrow = across
                .iter()
                .map(|Taken { first, weights }| sum(weights, weighed.iter().skip(*first)));
            rows.push_back(narrow.collect());
        }
        for x in 0..width as usize {
            let column = rows.iter().filter_map(|row| row.get(x));
            out.extend(unweigh(sum(weights, column)).0);
        }
    }
    RgbaImage::from_raw(width, height, out).unwrap_or_else(|| RgbaImage::new(width, height))
}

/// A pixel in premultiplied alpha, each part a fraction.
fn weigh(pixel: image::Rgba<u8>) -> [f32; 4] {
    let [red, green, blue, alpha] = pixel.0.map(|part| f32::from(part) / 255.);
    [red * alpha, green * alpha, blue * alpha, alpha]
}

/// A premultiplied pixel back to a straight 8-bit one. A cubic overshoots at
/// an edge, so alpha is clamped to `0..=1` and each colour to at most its
/// alpha before dividing.
fn unweigh(pixel: [f32; 4]) -> image::Rgba<u8> {
    let [red, green, blue, alpha] = pixel;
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

/// Kani's bounded model checks (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani), as `avatar::fit` has them.
#[cfg(kani)]
mod model_check {
    use super::inside;

    /// For every image a decoder accepts, a preview's size is no larger than
    /// the image and its bound, and neither side is nothing, so the division
    /// after it never fails.
    #[kani::proof]
    fn a_preview_is_no_larger_than_its_bound() {
        let width: u32 = kani::any_where(|&w| w <= 8192);
        let height: u32 = kani::any_where(|&h| h <= 8192);
        let (w, h) = inside(width, height, 640);
        assert!((1..=640).contains(&w) && (1..=640).contains(&h));
        assert!(w <= width.max(1) && h <= height.max(1));
    }
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "the test decodes a picture it made"
)]
mod tests {
    use image::imageops::FilterType;
    use image::{DynamicImage, ImageFormat as Codec, Rgba, RgbaImage};

    use super::{Filter, Fit, averaged, cover, inside, picture, preview, resample};
    use crate::MediaError;
    use crate::decode::{Bounds, ImageFormat, dimensions, prepare_within};
    use crate::parts::webp_claims_fit;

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

    /// Every pixel is what the `image` crate's resize gives over the whole
    /// picture in premultiplied alpha, which takes 16 bytes a pixel (B862).
    #[test]
    fn it_resizes_as_the_image_crate_does() {
        let mut state = 1_u32;
        let mut any = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        };
        // Half of it opaque, and the rest anything but nearly transparent,
        // where one step of alpha is many of a colour.
        let noise = RgbaImage::from_fn(97, 61, |x, _| {
            let alpha = if x % 2 == 0 { 255 } else { any() | 0x40 };
            Rgba([any(), any(), any(), alpha])
        });
        let mut weighed = DynamicImage::ImageRgba8(noise.clone()).into_rgba32f();
        for pixel in weighed.pixels_mut() {
            let [red, green, blue, alpha] = pixel.0;
            pixel.0 = [red * alpha, green * alpha, blue * alpha, alpha];
        }
        let weighed = DynamicImage::ImageRgba32F(weighed);
        for (ours, theirs) in [
            (Filter::CatmullRom, FilterType::CatmullRom),
            (Filter::Lanczos3, FilterType::Lanczos3),
        ] {
            for (width, height) in [
                (96, 60),
                (50, 40),
                (13, 47),
                (7, 5),
                (1, 1),
                (97, 3),
                (150, 20),
                (201, 133),
            ] {
                for (fit, theirs) in [
                    (Fit::Exact, weighed.resize_exact(width, height, theirs)),
                    (Fit::Cover, weighed.resize_to_fill(width, height, theirs)),
                ] {
                    let ours = resample(&noise, width, height, ours, fit);
                    let theirs = theirs.into_rgba32f();
                    assert_eq!(ours.dimensions(), theirs.dimensions());
                    for (ours, theirs) in ours.pixels().zip(theirs.pixels()) {
                        let [red, green, blue, alpha] = theirs.0;
                        let alpha = alpha.clamp(0., 1.);
                        for (ours, theirs) in ours.0.into_iter().zip([red, green, blue]) {
                            let theirs = theirs.clamp(0., alpha) / alpha.max(0.01) * 255.;
                            assert!(
                                (f32::from(ours) - theirs).abs() <= 1.5,
                                "{width}x{height}: {ours} for {theirs}"
                            );
                        }
                        assert!((f32::from(ours.0[3]) - alpha * 255.).abs() <= 1.);
                    }
                }
            }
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

    /// A large photo is averaged down before the cubic shrinks it: an even
    /// tone stays, and so do the proportions.
    #[test]
    fn a_large_photo_is_shrunk_to_its_side() {
        let lines = RgbaImage::from_fn(4200, 900, |x, _| {
            if x % 2 == 0 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([200, 200, 200, 255])
            }
        });
        assert!(matches!(picture(&png(&lines), 90), Err(MediaError::Decode)));
        let small = preview(&png(&lines), 90).expect("a preview may be this large");
        assert_eq!(small.dimensions(), (90, 19));
        assert!(small.pixels().all(|p| (99..=101).contains(&p.0[0])));
    }

    /// Neither side of a preview is over its bound, whatever the shape, and
    /// a small image keeps its size.
    #[test]
    fn a_preview_is_inside_its_square() {
        for ((width, height), fitted) in [
            ((8192, 2559), (640, 199)),
            ((600, 900), (426, 640)),
            ((8192, 1), (640, 1)),
            ((1, 8192), (1, 640)),
            ((640, 640), (640, 640)),
            ((30, 20), (30, 20)),
            ((0, 0), (1, 1)),
        ] {
            assert_eq!(inside(width, height, 640), fitted, "{width}x{height}");
        }
    }

    /// The bytes of a PNG chunk.
    fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut crc = u32::MAX;
        for byte in kind.iter().chain(data) {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
            }
        }
        let len = u32::try_from(data.len()).expect("a short chunk");
        let mut out = len.to_be_bytes().to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&(!crc).to_be_bytes());
        out
    }

    /// A PNG of one opaque white pixel, with `extra` after its header.
    fn pixel_with(extra: &[u8]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.extend(chunk(*b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        out.extend_from_slice(extra);
        // The row's filter byte and the pixel, stored, not compressed.
        let row = [
            0x78, 0x01, 1, 5, 0, 0xfa, 0xff, 0, 255, 255, 255, 255, 0x09, 0xfb, 0x03, 0xfd,
        ];
        out.extend(chunk(*b"IDAT", &row));
        out.extend(chunk(*b"IEND", &[]));
        out
    }

    /// A colour profile that unpacks to more than any profile takes is not
    /// unpacked, and pixels over the bound at sides within it are refused: a small file cannot take the machine's memory
    /// (B140).
    #[test]
    fn a_small_file_cannot_claim_the_memory() {
        // The PNG of a wide black image holds zeros packed small: its data
        // is a profile of 64 MiB in a file of a few hundred kilobytes.
        let black = DynamicImage::new_luma8(8192, 8192);
        let mut packed = std::io::Cursor::new(Vec::new());
        black
            .write_to(&mut packed, Codec::Png)
            .expect("a PNG encodes");
        let packed = packed.into_inner();
        let mut data = b"p\0\0".to_vec();
        let mut at = 8;
        while let Some(head) = packed.get(at..at + 8) {
            let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            if &head[4..] == b"IDAT" {
                data.extend_from_slice(&packed[at + 8..at + 8 + len]);
            }
            at += len + 12;
        }
        assert!(data.len() < 2 * 1024 * 1024, "{}", data.len());
        let white = preview(&pixel_with(&[]), 640).expect("the pixel decodes");
        assert_eq!(white.get_pixel(0, 0).0, [255; 4]);
        // The decoder leaves out a profile over its limit. Unpacked, the
        // zeros would be refused as a profile (`Colour`).
        let bombed = preview(&pixel_with(&chunk(*b"iCCP", &data)), 640);
        assert!(bombed.is_ok_and(|pixel| pixel == white));

        // 8 by 8 pixels of 8 bytes are 512 bytes.
        let mut deep = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba16(8, 8)
            .write_to(&mut deep, Codec::Png)
            .expect("a PNG encodes");
        let deep = deep.into_inner();
        let within = |alloc| prepare_within(ImageFormat::Png, &deep, Bounds { side: 8, alloc });
        within(512).expect("its pixels are within the bound");
        assert!(matches!(within(511), Err(MediaError::Decode)));
    }

    /// A WebP picture whose profile or EXIF block claims to be longer than
    /// the file, or whose frame claims to be larger than the picture, is
    /// refused before the decoder takes that much memory (B688).
    /// The first file is the fuzzer's, whose EXIF block claims 3.8 GB.
    #[test]
    fn a_webp_file_cannot_claim_the_memory() {
        let found = include_bytes!("../../../fuzz/seeds/attachment/exif-past-the-end.webp");
        assert!(!webp_claims_fit(found));
        assert!(matches!(preview(found, 640), Err(MediaError::Decode)));
        assert_eq!(dimensions(ImageFormat::Webp, found), None);

        // A picture of one pixel with one more chunk, 4 bytes of it there.
        let mut pixel = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgb8(1, 1)
            .write_to(&mut pixel, Codec::WebP)
            .expect("a WebP encodes");
        let with = |code: &[u8; 4], claimed: u32| {
            let mut file = pixel.get_ref().clone();
            let extended = [
                b'V', b'P', b'8', b'X', 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ];
            file.splice(12..12, extended);
            file.extend_from_slice(code);
            file.extend_from_slice(&claimed.to_le_bytes());
            file.extend_from_slice(&[0; 4]);
            let size = u32::try_from(file.len() - 8).expect("it is small");
            file[4..8].copy_from_slice(&size.to_le_bytes());
            file
        };
        for code in [b"ICCP", b"EXIF"] {
            assert!(webp_claims_fit(&with(code, 4)));
            for claimed in [5, 0x7fff_ffff, u32::MAX] {
                let file = with(code, claimed);
                assert!(!webp_claims_fit(&file));
                assert!(matches!(preview(&file, 640), Err(MediaError::Decode)));
            }
        }
        // A lossy frame larger than its picture, alone or in an animation.
        let still = include_bytes!("../tests/corpus/still.webp");
        let animated = include_bytes!("../tests/corpus/animated.webp");
        for file in [&still[..], animated] {
            preview(file, 640).expect("the picture is drawn");
            let frame = file.windows(4).position(|code| code == b"VP8 ");
            let size = frame.expect("a lossy frame") + 14;
            for side in [size, size + 2] {
                let mut file = file.to_vec();
                file[side..side + 2].copy_from_slice(&[0xff, 0x3f]);
                assert!(!webp_claims_fit(&file));
                assert!(matches!(preview(&file, 640), Err(MediaError::Decode)));
            }
        }
        // What the decoder does not read may claim what it likes.
        let drawn = preview(&with(b"junk", u32::MAX), 640).expect("it is drawn");
        assert_eq!(drawn.dimensions(), (1, 1));
        preview(&with(b"EXIF", 4), 640).expect("its EXIF block is whole");
    }

    /// The mean of a square counts a pixel's colour by its alpha.
    #[test]
    fn a_square_is_averaged_by_alpha() {
        let mut image = RgbaImage::from_pixel(5, 4, Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, Rgba([200, 100, 50, 255]));
        let small = averaged(&image, 2);
        assert_eq!(small.dimensions(), (2, 2));
        assert_eq!(small.get_pixel(0, 0).0, [200, 100, 50, 64]);
        assert_eq!(small.get_pixel(1, 1).0, [0, 0, 0, 0]);
    }

    #[test]
    fn bytes_that_are_no_image_are_no_picture() {
        for bytes in [&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..], b""] {
            assert!(matches!(picture(bytes, 96), Err(MediaError::Decode)));
        }
    }
}
