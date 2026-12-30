// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decoding through the decoder kyubi names, orientation and conversion to
//! sRGB (steps 2 to 4 of the image pipeline,
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#images)),
//! and encoding to a target the caller gives (steps 5 and 6).
//!
//! `gpui` turns on `image`'s TIFF, EXR, DDS, HDR, BMP, ICO, PNM, QOI, TGA
//! and farbfeld decoders, and feature unification gives them to this crate
//! too ([dependencies.md](../../../docs/dependencies.md#kyubi-media-attachments),
//! Q52). So nothing here asks `image` what a file is: [`ImageFormat`] has the
//! four formats of the allow-list, each constructs its own codec's decoder,
//! and every other type has no `ImageFormat` at all.
//!
//! The size an image is scaled to and the format it becomes are the core's
//! decisions (AT-20 to AT-23 and AT-32), which `process` asks for;
//! [`encode`] takes them as an [`EncodeTarget`] and decides neither.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{PngDecoder, PngEncoder};
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, Limits, RgbImage, RgbaImage};
use kyubi_core::attachment::{MimeKey, Transform, orientation_transform};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};

use crate::MediaError;
use crate::parts::webp_claims_fit;
use crate::sized::{Filter, shrunk};

/// The largest width or height kyubi decodes, in pixels.
const MAX_SIDE: u32 = 16_384;

/// The most memory a decoder may allocate, in bytes: `image`'s own default.
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// The most memory the PNG decoder may take beside the pixels, in bytes: an
/// ICC profile is stored compressed and unpacked before anything can ask its
/// size, a thousand times larger than in the file at worst (B140). A printer's
/// profile takes a few megabytes.
pub(crate) const MAX_PNG_EXTRA: u64 = 16 * 1024 * 1024;

/// What a decoder may take of the machine.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    /// The largest width or height, in pixels.
    pub side: u32,
    /// The most memory the decoded pixels may take, in bytes, and what the
    /// decoder may allocate where it can be told.
    pub alloc: u64,
}

impl Bounds {
    /// The bounds as `image` takes them, with `alloc` bytes to allocate.
    pub(crate) fn limits(self, alloc: u64) -> Limits {
        let mut limits = Limits::default();
        limits.max_image_width = Some(self.side);
        limits.max_image_height = Some(self.side);
        limits.max_alloc = Some(alloc);
        limits
    }
}

/// An image format kyubi decodes itself: the four raster formats of AT-1's
/// allow-list. HEIC and AVIF have no decoder here (D852).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    /// JPEG, through `image`'s JPEG decoder.
    Jpeg,
    /// PNG and APNG, through `image`'s PNG decoder.
    Png,
    /// GIF, through `image`'s GIF decoder.
    Gif,
    /// WebP, through `image`'s WebP decoder.
    Webp,
}

impl ImageFormat {
    /// The format of a sniffed type, or `None` for every type kyubi does not
    /// decode itself.
    #[must_use]
    pub const fn of(mime: Option<MimeKey>) -> Option<Self> {
        match mime {
            Some(MimeKey::Jpeg) => Some(Self::Jpeg),
            Some(MimeKey::Png) => Some(Self::Png),
            Some(MimeKey::Gif) => Some(Self::Gif),
            Some(MimeKey::Webp) => Some(Self::Webp),
            _ => None,
        }
    }
}

/// What [`encode`] is to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodeTarget {
    /// The output width in pixels.
    pub width: u32,
    /// The output height in pixels.
    pub height: u32,
    /// The output format.
    pub format: OutputFormat,
}

/// The formats a re-encode writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    /// JPEG at the given quality, 1 to 100.
    Jpeg {
        /// The encoder's quality.
        quality: u8,
    },
    /// PNG, which the interface's own pictures are made as. An attachment is
    /// never sent as one (D85).
    Png,
    /// Lossless WebP.
    Webp,
}

/// Decodes `bytes` with `format`'s own decoder under kyubi's limits, applies
/// the orientation the core names for the file's EXIF `Orientation` value,
/// and converts an embedded ICC profile to sRGB. The result carries no
/// metadata: a `DynamicImage` holds pixels only.
///
/// # Errors
///
/// [`MediaError::Decode`] when the bytes are not an image of `format` or
/// exceed the limits, [`MediaError::Colour`] when the profile cannot be
/// converted.
pub fn prepare(format: ImageFormat, bytes: &[u8]) -> Result<DynamicImage, MediaError> {
    let bounds = Bounds {
        side: MAX_SIDE,
        alloc: MAX_ALLOC,
    };
    prepare_within(format, bytes, bounds)
}

/// [`prepare`] under `bounds`.
#[expect(clippy::disallowed_methods, reason = "the decoders' one home (D850)")]
pub(crate) fn prepare_within(
    format: ImageFormat,
    bytes: &[u8],
    bounds: Bounds,
) -> Result<DynamicImage, MediaError> {
    let cursor = Cursor::new(bytes);
    let decoded = match format {
        ImageFormat::Jpeg => decode(JpegDecoder::new(cursor), bounds),
        // The PNG decoder reads the chunks before the pixels as it is made,
        // so it is told its limits then and not after (B140).
        ImageFormat::Png => {
            let limits = bounds.limits(bounds.alloc.min(MAX_PNG_EXTRA));
            decode(PngDecoder::with_limits(cursor, limits), bounds)
        }
        ImageFormat::Gif => decode(GifDecoder::new(cursor), bounds),
        ImageFormat::Webp if !webp_claims_fit(bytes) => Err(MediaError::Decode),
        ImageFormat::Webp => decode(WebPDecoder::new(cursor), bounds),
    }?;
    finished(decoded.image, decoded.tag, decoded.icc.as_deref())
}

/// The picture whose decoded pixels are `image`, turned as `tag` says, a value
/// of EXIF's `Orientation`, and converted to sRGB from the colours of `icc`.
///
/// # Errors
///
/// [`MediaError::Colour`] when the profile cannot be converted.
pub fn finished(
    mut image: DynamicImage,
    tag: u16,
    icc: Option<&[u8]>,
) -> Result<DynamicImage, MediaError> {
    image.apply_orientation(orientation(orientation_transform(tag)));
    match icc {
        Some(icc) => to_srgb(&image, icc),
        None => Ok(image),
    }
}

/// The width and height an image file is drawn at: its own, turned as its
/// EXIF `Orientation` says. `None` when `bytes` is not an image of `format`.
/// Only the header is read, not the pixels.
#[must_use]
#[expect(clippy::disallowed_methods, reason = "the decoders' one home (D850)")]
pub fn dimensions(format: ImageFormat, bytes: &[u8]) -> Option<(u32, u32)> {
    let cursor = Cursor::new(bytes);
    match format {
        ImageFormat::Jpeg => drawn_size(JpegDecoder::new(cursor)),
        ImageFormat::Png => drawn_size(png_header(bytes)),
        ImageFormat::Gif => drawn_size(GifDecoder::new(cursor)),
        ImageFormat::Webp if !webp_claims_fit(bytes) => None,
        ImageFormat::Webp => drawn_size(WebPDecoder::new(cursor)),
    }
}

/// A PNG file's decoder, for what its chunks before the pixels say: made
/// with its limits, since making it unpacks a profile (B140).
#[expect(clippy::disallowed_methods, reason = "the decoders' one home (D850)")]
pub(crate) fn png_header(bytes: &[u8]) -> image::ImageResult<PngDecoder<Cursor<&[u8]>>> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PNG_EXTRA);
    PngDecoder::with_limits(Cursor::new(bytes), limits)
}

fn drawn_size<D: ImageDecoder>(decoder: image::ImageResult<D>) -> Option<(u32, u32)> {
    let mut decoder = decoder.ok()?;
    let (width, height) = decoder.dimensions();
    let tag = decoder
        .exif_metadata()
        .ok()?
        .as_deref()
        .map_or(0, crate::metadata::orientation_value);
    Some(match orientation_transform(tag) {
        Transform::Upright
        | Transform::FlipHorizontal
        | Transform::Rotate180
        | Transform::FlipVertical => (width, height),
        Transform::Rotate90FlipH
        | Transform::Rotate90
        | Transform::Rotate270FlipH
        | Transform::Rotate270 => (height, width),
    })
}

/// Encodes `image` at the target's size and in its format. The encoders
/// write no ICC profile and no EXIF unless told to, and are told nothing.
///
/// # Errors
///
/// [`MediaError::Encode`] when the encoder fails.
pub fn encode(image: &DynamicImage, target: EncodeTarget) -> Result<Vec<u8>, MediaError> {
    if (image.width(), image.height()) == (target.width, target.height) {
        write(image, target.format)
    } else {
        write(
            &resized(image.clone(), target.width, target.height),
            target.format,
        )
    }
}

/// `image` at `width` by `height` pixels. One with an alpha channel is
/// resized in premultiplied alpha, so that a transparent pixel's colour does
/// not bleed into the edge it borders (B92).
pub(crate) fn resized(image: DynamicImage, width: u32, height: u32) -> DynamicImage {
    if (image.width(), image.height()) == (width, height) {
        image
    } else if image.color().has_alpha() {
        let sized = shrunk(image.into_rgba8(), width, height, Filter::Lanczos3);
        DynamicImage::ImageRgba8(sized)
    } else {
        image.resize_exact(width, height, FilterType::Lanczos3)
    }
}

/// Writes the pixels of `image` in `format`, at their own size. JPEG has no
/// alpha channel and drops it.
pub(crate) fn write(image: &DynamicImage, format: OutputFormat) -> Result<Vec<u8>, MediaError> {
    let mut out = Vec::new();
    let written = match format {
        OutputFormat::Jpeg { quality } => {
            let rgb = image.to_rgb8();
            JpegEncoder::new_with_quality(&mut out, quality).write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
        }
        OutputFormat::Png => {
            let rgba = image.to_rgba8();
            PngEncoder::new(&mut out).write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
        }
        OutputFormat::Webp => {
            let rgba = image.to_rgba8();
            WebPEncoder::new_lossless(&mut out).write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
        }
    };
    written.map_err(|_encode| MediaError::Encode)?;
    Ok(out)
}

/// A decoded image with what the decoder read beside it.
struct Decoded {
    image: DynamicImage,
    icc: Option<Vec<u8>>,
    /// The EXIF `Orientation` value, or 0 when the file has none; the core
    /// reads any value outside 1 to 8 as no transform (AT-16).
    tag: u16,
}

fn decode<D: ImageDecoder>(
    decoder: image::ImageResult<D>,
    bounds: Bounds,
) -> Result<Decoded, MediaError> {
    let mut decoder = decoder.map_err(|_decode| MediaError::Decode)?;
    decoder
        .set_limits(bounds.limits(bounds.alloc))
        .map_err(|_limits| MediaError::Decode)?;
    // `DynamicImage::from_decoder` allocates the pixels without asking the
    // limits (image 0.25.10, `io/free_functions.rs`; B140).
    if decoder.total_bytes() > bounds.alloc {
        return Err(MediaError::Decode);
    }
    let icc = decoder.icc_profile().map_err(|_icc| MediaError::Decode)?;
    let exif = decoder
        .exif_metadata()
        .map_err(|_exif| MediaError::Decode)?;
    let tag = exif
        .as_deref()
        .map_or(0, crate::metadata::orientation_value);
    let image = DynamicImage::from_decoder(decoder).map_err(|_decode| MediaError::Decode)?;
    Ok(Decoded { image, icc, tag })
}

/// How the pictures of `decoder`'s file are to be turned, by its EXIF block.
pub(crate) fn turned(decoder: &mut impl ImageDecoder) -> Result<Orientation, MediaError> {
    let exif = decoder
        .exif_metadata()
        .map_err(|_exif| MediaError::Decode)?;
    let tag = exif
        .as_deref()
        .map_or(0, crate::metadata::orientation_value);
    Ok(orientation(orientation_transform(tag)))
}

/// `image`'s name for the core's transform. The eight correspond one to
/// one, both following the EXIF table.
const fn orientation(transform: Transform) -> Orientation {
    match transform {
        Transform::Upright => Orientation::NoTransforms,
        Transform::FlipHorizontal => Orientation::FlipHorizontal,
        Transform::Rotate180 => Orientation::Rotate180,
        Transform::FlipVertical => Orientation::FlipVertical,
        Transform::Rotate90FlipH => Orientation::Rotate90FlipH,
        Transform::Rotate90 => Orientation::Rotate90,
        Transform::Rotate270FlipH => Orientation::Rotate270FlipH,
        Transform::Rotate270 => Orientation::Rotate270,
    }
}

/// Converts `image` from the colour space `icc` describes to sRGB, in 8 bits
/// a channel, keeping alpha where the image has it. A profile of a greyscale
/// image is applied to its grey samples. A profile of inks describes samples
/// the decoder has already turned into RGB, so it says nothing of these
/// pixels, and they are taken as sRGB.
pub(crate) fn to_srgb(image: &DynamicImage, icc: &[u8]) -> Result<DynamicImage, MediaError> {
    let source = ColorProfile::new_from_slice(icc).map_err(|_icc| MediaError::Colour)?;
    let (width, height) = (image.width(), image.height());
    let grey = source.color_space == DataColorSpace::Gray;
    if source.color_space == DataColorSpace::Cmyk {
        return Ok(image.clone());
    }
    if image.color().has_alpha() {
        let out = if grey {
            let pixels = image.to_luma_alpha8();
            converted(&source, Layout::GrayAlpha, pixels.as_raw(), Layout::Rgba)?
        } else {
            let pixels = image.to_rgba8();
            converted(&source, Layout::Rgba, pixels.as_raw(), Layout::Rgba)?
        };
        RgbaImage::from_raw(width, height, out)
            .map(DynamicImage::ImageRgba8)
            .ok_or(MediaError::Colour)
    } else {
        let out = if grey {
            let pixels = image.to_luma8();
            converted(&source, Layout::Gray, pixels.as_raw(), Layout::Rgb)?
        } else {
            let pixels = image.to_rgb8();
            converted(&source, Layout::Rgb, pixels.as_raw(), Layout::Rgb)?
        };
        RgbImage::from_raw(width, height, out)
            .map(DynamicImage::ImageRgb8)
            .ok_or(MediaError::Colour)
    }
}

/// The samples of `pixels`, laid out as `from` in the colours of `source`,
/// in sRGB and laid out as `to`.
fn converted(
    source: &ColorProfile,
    from: Layout,
    pixels: &[u8],
    to: Layout,
) -> Result<Vec<u8>, MediaError> {
    let srgb = ColorProfile::new_srgb();
    let transform = source
        .create_transform_8bit(from, &srgb, to, TransformOptions::default())
        .map_err(|_icc| MediaError::Colour)?;
    let mut out = vec![0; pixels.len() / from.channels() * to.channels()];
    transform
        .transform(pixels, &mut out)
        .map_err(|_icc| MediaError::Colour)?;
    Ok(out)
}
