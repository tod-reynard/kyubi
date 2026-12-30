// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Avatars as the interface draws them. [`avatar`] decodes what the
//! homeserver sent, through the decoder [`crate::decode`] names for the
//! sniffed type and under kyubi's limits; it runs in the decoding process
//! (D850). [`avatar_png`] makes a PNG of the pixels in kyubi's own, so the
//! interface's decoder reads only kyubi's PNG.

use image::{DynamicImage, RgbaImage};

use crate::MediaError;
use crate::decode::{Bounds, EncodeTarget, ImageFormat, OutputFormat, encode, prepare_within};
use crate::sized::{Filter, Fit, resample};
use crate::sniff::sniff;

/// What decoding an avatar may take: far less than an attachment, since the
/// homeserver was asked for a thumbnail. One that sends the original
/// instead still has its usual sizes decoded. A module's thumbnail is
/// decoded under the same ([`crate::sized::picture`]).
pub(crate) const BOUNDS: Bounds = Bounds {
    side: 4096,
    alloc: 64 * 1024 * 1024,
};

/// Decodes the avatar in `bytes` and shrinks it so its shorter side is at
/// most `side` pixels, keeping its proportions. An animated image gives its
/// first frame.
///
/// # Errors
///
/// [`MediaError::Decode`] when the bytes are no image kyubi decodes itself
/// or a side is over 4096 pixels, and what [`crate::decode::prepare`]
/// reports.
pub fn avatar(bytes: &[u8], side: u32) -> Result<RgbaImage, MediaError> {
    let format = ImageFormat::of(sniff(bytes).mime).ok_or(MediaError::Decode)?;
    let image = prepare_within(format, bytes, BOUNDS)?.into_rgba8();
    Ok(fitted(&image, side))
}

/// `image` no larger than [`avatar`] gives one.
#[must_use]
pub fn fitted(image: &RgbaImage, side: u32) -> RgbaImage {
    let (width, height) = fit(image.width(), image.height(), side);
    // Shrunk here in premultiplied alpha, so a transparent edge keeps its
    // colour (B92).
    resample(image, width, height, Filter::Lanczos3, Fit::Exact)
}

/// A PNG of an [`avatar`], at its size.
///
/// # Errors
///
/// What [`encode`] reports.
pub fn avatar_png(avatar: RgbaImage) -> Result<Vec<u8>, MediaError> {
    let (width, height) = avatar.dimensions();
    encode(
        &DynamicImage::ImageRgba8(avatar),
        EncodeTarget {
            width,
            height,
            format: OutputFormat::Png,
        },
    )
}

/// `width` and `height` scaled down so the shorter is at most `side`; the
/// longer at most eight times that, so a sliver of an image stays small.
pub(crate) fn fit(width: u32, height: u32, side: u32) -> (u32, u32) {
    let short = width.min(height).max(1);
    let side = side.max(1);
    if short <= side && width.max(height) <= side.saturating_mul(8) {
        return (width.max(1), height.max(1));
    }
    let used = side.min(short);
    let scale = |edge: u32| {
        let scaled = u64::from(edge) * u64::from(used) / u64::from(short);
        u32::try_from(scaled)
            .unwrap_or(u32::MAX)
            .clamp(1, side.saturating_mul(8))
    };
    (scale(width), scale(height))
}

/// Kani's bounded model checks (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani). `fit` has no loop. Its sizes are a 64-bit
/// product over a quotient of symbolic numbers, which Kani did not finish
/// in 40 minutes for sides up to the decoder's limit of 4096 (2026-12-18,
/// with CaDiCaL and with Kissat), so the sizes are checked up to a smaller
/// side; panic freedom is checked for every `u32`.
#[cfg(kani)]
mod model_check {
    use super::fit;

    /// Fitting never panics or overflows, for every width, height and side.
    #[kani::proof]
    fn fitting_never_panics() {
        let (width, height, side): (u32, u32, u32) = (kani::any(), kani::any(), kani::any());
        let _ = fit(width, height, side);
    }

    /// For every width, height and side up to `LIMIT`, fitting never
    /// enlarges a side, leaves no side at zero, puts the shorter side at
    /// most at `side` and the longer at most at eight times that.
    fn fitting_shrinks_up_to<const LIMIT: u32>() {
        let width: u32 = kani::any_where(|&w| w <= LIMIT);
        let height: u32 = kani::any_where(|&h| h <= LIMIT);
        let side: u32 = kani::any_where(|&s| s <= LIMIT);
        let (w, h) = fit(width, height, side);
        let side = side.max(1);
        assert!(w >= 1 && h >= 1);
        assert!(w <= width.max(1) && h <= height.max(1));
        assert!(w.min(h) <= side);
        assert!(w.max(h) <= side.saturating_mul(8));
    }

    /// Sides up to 64 pixels.
    #[kani::proof]
    fn fitting_shrinks_up_to_64() {
        fitting_shrinks_up_to::<64>();
    }

    /// Sides up to 255 pixels.
    #[kani::proof]
    fn fitting_shrinks_up_to_255() {
        fitting_shrinks_up_to::<255>();
    }
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "the test decodes a picture it made"
)]
mod tests {
    use image::{DynamicImage, RgbImage};

    use super::{avatar, avatar_png, fit};
    use crate::MediaError;
    use crate::decode::{EncodeTarget, ImageFormat, OutputFormat, encode, prepare};

    #[test]
    fn the_shorter_side_is_the_one_asked_for() {
        assert_eq!(fit(960, 960, 96), (96, 96));
        assert_eq!(fit(192, 96, 96), (192, 96));
        assert_eq!(fit(400, 200, 96), (192, 96));
        assert_eq!(fit(32, 48, 96), (32, 48), "nothing is scaled up");
        assert_eq!(fit(16_000, 1, 96), (768, 1), "a sliver is clamped");
        assert_eq!(fit(0, 0, 96), (1, 1));
    }

    #[test]
    fn a_jpeg_becomes_a_small_png() {
        let source = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 200, [200, 40, 90].into()));
        let jpeg = encode(
            &source,
            EncodeTarget {
                width: 300,
                height: 200,
                format: OutputFormat::Jpeg { quality: 90 },
            },
        )
        .expect("a JPEG encodes");
        let small = avatar(&jpeg, 96).expect("the avatar is made");
        let png = avatar_png(small).expect("it encodes");
        let back = prepare(ImageFormat::Png, &png).expect("it is a PNG");
        assert_eq!((back.width(), back.height()), (144, 96));
    }

    #[test]
    fn an_image_far_larger_than_a_thumbnail_is_refused() {
        let source = DynamicImage::ImageRgb8(RgbImage::new(4097, 1));
        let png = encode(
            &source,
            EncodeTarget {
                width: 4097,
                height: 1,
                format: OutputFormat::Png,
            },
        )
        .expect("a PNG encodes");
        prepare(ImageFormat::Png, &png).expect("an attachment may be this large");
        assert!(matches!(avatar(&png, 96), Err(MediaError::Decode)));
    }

    #[test]
    fn bytes_that_are_no_image_are_refused() {
        for bytes in [&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..], b""] {
            assert!(matches!(avatar(bytes, 96), Err(MediaError::Decode)));
        }
    }
}
