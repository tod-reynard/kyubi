// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The processing step: sniff an item, parse it into an inventory, ask the
//! core's `attachment_action`, and do what it answers and nothing else
//! (AT-9, AT-10;
//! [verification.md §17](../../../docs/verification.md#17-attachment-decisions)).
//!
//! - `AsIs`, `Ask` and `Refuse` leave the bytes alone and hand back the
//!   inventory the action read, which is the one `attachment_permit` is to
//!   read too, so the two answers agree (AT-10).
//! - `Strip` of a JPEG, PNG, WebP or GIF image writes the parts the keep lists
//!   keep and, for a JPEG, PNG or WebP file, the orientation block
//!   `orientation_block` gives for its EXIF `Orientation` value (the private
//!   `parts` module); `Strip` of audio removes its tags with `lofty`. Either
//!   way the output is parsed again from its bytes, and that inventory is the
//!   one the permit reads (AT-6).
//! - `ReEncode` of a JPEG, PNG, WebP or GIF image decodes it with the
//!   decoder kyubi names, orients it and converts it to sRGB
//!   ([`crate::decode::prepare`]), scales it to the size the core answers
//!   (`scaled_size`, AT-20 to AT-23), clears the colours nobody can see
//!   (`clear_hidden`), and writes it in the format the core answers
//!   (`image_encoding`, AT-32). The encoder's output then goes through the
//!   keep list of its format, which drops the JFIF header `image` writes
//!   (D80), and is parsed again as any stripped file is
//!   ([D290](../../../docs/architecture.md#decision-records)).
//!
//! HEIC and AVIF are decoded in the confined process of `kyubi-player`, and
//! [`process_with`] is given the pixels
//! ([D856](../../../docs/architecture.md#decision-records)). The core is told
//! whether there are any ([`ActionFacts::decoder`]).
//!
//! An SVG the user sends is drawn in the same process, from [`to_draw`], and
//! sent as that picture, always a lossless WebP on white, or at original
//! quality as a cleaned SVG ([D1375](../../../docs/architecture.md#decision-records)).

use std::borrow::Cow;

use image::{DynamicImage, Rgba, RgbaImage};
use kyubi_core::attachment::{
    Action, ActionFacts, Encoding, Inventory, MimeKey, Sniffed, Stem, Unstrippable,
    attachment_action, clear_hidden, encoded_as, image_encoding, orientation_block, scaled_size,
};

use crate::MediaError;
use crate::decode::{ImageFormat, OutputFormat, png_header, prepare, resized, write};
use crate::{audio_parts, inventory, metadata, parts, sniff, svg};

/// The resolved settings and facts the action takes beside the item.
#[derive(Clone, Debug)]
pub struct Settings {
    /// `privacy.attachments.strip`.
    pub strip: bool,
    /// `privacy.attachments.original_quality`, or the review panel's toggle
    /// for this send.
    pub original_quality: bool,
    /// `privacy.attachments.unstrippable`.
    pub unstrippable: Unstrippable,
    /// `writing.images.max_dimension`: the longest edge, in pixels, of
    /// an image that is re-encoded without original quality.
    pub max_dimension: u32,
    /// `writing.images.jpeg_quality`, 1 to 100.
    pub jpeg_quality: u8,
}

/// An item as the user gave it: its sniffed type, whether it is animated,
/// and what its parse found.
pub struct Examined {
    /// The type sniffed from the bytes.
    pub sniffed: Sniffed,
    /// Whether it is an image with more than one frame.
    pub animated: bool,
    /// What its parse found.
    pub inventory: Inventory,
}

/// Sniffs and parses `bytes`, which the user sends.
#[must_use]
pub fn examine(bytes: &[u8]) -> Examined {
    let sniffed = sniff::sniff_to_send(bytes);
    Examined {
        sniffed,
        animated: animated(sniffed.mime, bytes),
        inventory: inventory(sniffed.mime, bytes),
    }
}

/// Whether an image has more than one frame, as its decoder or, for a GIF,
/// the count of its image blocks says. A HEIC or AVIF file that moves has a
/// film beside its picture.
#[expect(clippy::disallowed_methods, reason = "a file the user sends (D850)")]
pub(crate) fn animated(mime: Option<MimeKey>, bytes: &[u8]) -> bool {
    use image::codecs::webp::WebPDecoder;
    use std::io::Cursor;

    if is_decoded_apart(mime) {
        return audio_parts::has_film(bytes);
    }
    match ImageFormat::of(mime) {
        Some(ImageFormat::Png) => png_header(bytes)
            .and_then(|decoder| decoder.is_apng())
            .unwrap_or(false),
        Some(ImageFormat::Webp) => {
            WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|decoder| decoder.has_animation())
        }
        Some(ImageFormat::Gif) => {
            parts::list(ImageFormat::Gif, bytes).is_some_and(|l| l.images > 1)
        }
        Some(ImageFormat::Jpeg) | None => false,
    }
}

/// What the processing step did with an item.
pub enum Outcome {
    /// Stripped: the new bytes and their re-parse, which the permit reads.
    Processed {
        /// The bytes to upload.
        bytes: Vec<u8>,
        /// What the re-parse of `bytes` found.
        inventory: Inventory,
    },
    /// Decoded and written again: pixels and nothing else.
    ReEncoded {
        /// The bytes to upload.
        bytes: Vec<u8>,
        /// What the parse of `bytes` found.
        inventory: Inventory,
    },
    /// Left as it is, with nothing found: uploaded without a question.
    AsIs {
        /// The item's inventory, which the permit reads.
        inventory: Inventory,
    },
    /// Left as it is, each finding to be confirmed before upload.
    Ask {
        /// The item's inventory, which the permit reads.
        inventory: Inventory,
    },
    /// Not to be uploaded.
    Refused {
        /// The item's inventory, for the review panel to say why.
        inventory: Inventory,
    },
}

/// Whether a file of this type is a picture that only the confined process of
/// `kyubi-player` decodes (D856). [`process_with`] takes its pixels.
#[must_use]
pub const fn is_decoded_apart(mime: Option<MimeKey>) -> bool {
    matches!(mime, Some(MimeKey::Heic | MimeKey::Avif))
}

/// Runs the processing step on `bytes` under `settings`, and says what it
/// did and the type of what is to be uploaded: the item's own, or after a
/// re-encode the one it was written as.
///
/// # Errors
///
/// [`MediaError::Size`] when the core gives an image no size;
/// [`MediaError::Decode`], [`MediaError::Colour`],
/// [`MediaError::Encode`] or [`MediaError::Parts`] when the item cannot be
/// processed as the action says;
/// [`MediaError::NoStep`] for an action this step has no work for.
pub fn process(bytes: &[u8], settings: &Settings) -> Result<(Sniffed, Outcome), MediaError> {
    process_with(bytes, settings, None)
}

/// The pixels of a file that the confined process decoded.
#[derive(Clone)]
pub struct Pixels {
    /// The picture, upright and in sRGB.
    pub image: RgbaImage,
    /// Of an SVG, the longer side it gives itself.
    pub own_side: Option<u32>,
}

/// What the confined process is to draw of `bytes`, where they are an SVG: the
/// file that would be sent at original quality, so that no picture shows more
/// than it, and whether the SVG has words that were left out of that, since no
/// drawing shows them. `None` for any other file, and for an SVG that can't be
/// read.
#[must_use]
pub fn to_draw(bytes: &[u8], strip: bool) -> Option<(Cow<'_, [u8]>, bool)> {
    if sniff::sniff_to_send(bytes).mime != Some(MimeKey::Svg) {
        return None;
    }
    if strip {
        return svg::clean(bytes).map(|cleaned| (Cow::Owned(cleaned.bytes), cleaned.missing_text));
    }
    // The decoding process says it of this one.
    Some((Cow::Borrowed(bytes), false))
}

/// [`process`] with the pixels of a file that [`is_decoded_apart`] or that
/// [`to_draw`] gave, upright and in sRGB. Without them the user is asked about it, as if nothing could
/// decode it. Those of any other file are not used.
///
/// # Errors
///
/// As [`process`].
pub fn process_with(
    bytes: &[u8],
    settings: &Settings,
    pixels: Option<Pixels>,
) -> Result<(Sniffed, Outcome), MediaError> {
    let Examined {
        mut sniffed,
        animated,
        inventory,
    } = examine(bytes);
    let is_drawing = sniffed.mime == Some(MimeKey::Svg);
    let decoded = pixels
        .filter(|pixels| is_decoded_apart(sniffed.mime) || is_drawing && pixels.own_side.is_some());
    if is_drawing && decoded.is_none() {
        // What kyubi can't draw is no picture to the one who gets it either.
        sniffed.stem = Stem::File;
    }
    let facts = ActionFacts {
        mime: sniffed.mime,
        animated,
        strip: settings.strip,
        original_quality: settings.original_quality,
        unstrippable: settings.unstrippable,
        decoder: decoded.is_some(),
    };
    let outcome = match attachment_action(facts, &inventory) {
        Action::AsIs => Outcome::AsIs { inventory },
        Action::Ask => Outcome::Ask { inventory },
        Action::Refuse => Outcome::Refused { inventory },
        Action::Strip => strip(sniffed.mime, bytes)?,
        Action::ReEncode => {
            let image = match decoded {
                Some(pixels) if is_drawing => on_white(pixels.image),
                Some(pixels) => DynamicImage::ImageRgba8(pixels.image),
                None => prepared(sniffed.mime, bytes)?,
            };
            return re_encode(image, settings, is_drawing);
        }
    };
    Ok((sniffed, outcome))
}

fn strip(mime: Option<MimeKey>, bytes: &[u8]) -> Result<Outcome, MediaError> {
    if let Some(format) = ImageFormat::of(mime) {
        let out = strip_image(format, bytes)?;
        let inventory = inventory::image(format, &out);
        return Ok(Outcome::Processed {
            bytes: out,
            inventory,
        });
    }
    match mime {
        Some(MimeKey::Svg) => {
            let out = svg::clean(bytes).ok_or(MediaError::Parts)?.bytes;
            // Cleaning a clean file changes nothing: what was written is
            // read as it was meant.
            let again = svg::clean(&out).ok_or(MediaError::Parts)?;
            if again.bytes != out {
                return Err(MediaError::Parts);
            }
            let inventory = inventory(mime, &out);
            Ok(Outcome::Processed {
                bytes: out,
                inventory,
            })
        }
        Some(MimeKey::Ogg | MimeKey::Mp3 | MimeKey::M4a | MimeKey::Flac | MimeKey::Wav) => {
            let out = inventory::strip_audio(mime, bytes).ok_or(MediaError::Tags)?;
            let inventory = inventory::audio(mime, &out);
            Ok(Outcome::Processed {
                bytes: out,
                inventory,
            })
        }
        Some(MimeKey::Mp4 | MimeKey::QuickTime) => {
            let out = audio_parts::clean(mime, bytes)
                .ok_or(MediaError::Parts)?
                .bytes;
            let inventory = inventory::video(mime, &out);
            Ok(Outcome::Processed {
                bytes: out,
                inventory,
            })
        }
        _ => Err(MediaError::NoStep),
    }
}

/// An image's file with only the parts the keep list of its format keeps.
pub(crate) fn strip_image(format: ImageFormat, bytes: &[u8]) -> Result<Vec<u8>, MediaError> {
    let listing = parts::list(format, bytes).ok_or(MediaError::Parts)?;
    let block = match format {
        ImageFormat::Gif => None,
        _ => orientation_block(metadata::file_orientation_value(bytes)),
    };
    parts::strip(format, bytes, &listing, block).ok_or(MediaError::Parts)
}

/// Decodes, orients and converts an image of a format this crate decodes.
#[expect(clippy::disallowed_methods, reason = "a file the user sends (D850)")]
fn prepared(mime: Option<MimeKey>, bytes: &[u8]) -> Result<DynamicImage, MediaError> {
    let format = ImageFormat::of(mime).ok_or(MediaError::NoStep)?;
    prepare(format, bytes)
}

/// `image` on white paper, as most drawings are made for it (D1375).
pub(crate) fn on_white(mut image: RgbaImage) -> DynamicImage {
    for pixel in image.pixels_mut() {
        let Rgba([red, green, blue, alpha]) = *pixel;
        let on = |colour: u8| {
            let (colour, alpha) = (u16::from(colour), u16::from(alpha));
            let mixed = (colour * alpha + 255 * (255 - alpha) + 127) / 255;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        };
        *pixel = Rgba([on(red), on(green), on(blue), 255]);
    }
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(image).into_rgb8())
}

/// Writes the image again as the core says, and a drawing without loss, since
/// JPEG blurs lines and letters (D1375).
fn re_encode(
    image: DynamicImage,
    settings: &Settings,
    is_drawing: bool,
) -> Result<(Sniffed, Outcome), MediaError> {
    let size = scaled_size(
        image.width(),
        image.height(),
        Some(settings.max_dimension),
        settings.original_quality,
    )
    .map_err(|_refused| MediaError::Size)?;
    let sized = resized(image, size.width, size.height);
    // Nothing changes a sample between this look and the write.
    let (sized, transparent) = if sized.color().has_alpha() {
        let mut pixels = sized.into_rgba8();
        let transparent = clear_hidden(&mut pixels);
        (DynamicImage::ImageRgba8(pixels), transparent)
    } else {
        (sized, false)
    };
    let encoding = image_encoding(transparent, is_drawing);
    let (written, format) = match encoding {
        Encoding::Jpeg => (
            OutputFormat::Jpeg {
                quality: settings.jpeg_quality,
            },
            ImageFormat::Jpeg,
        ),
        Encoding::Webp => (OutputFormat::Webp, ImageFormat::Webp),
    };
    let out = write(&sized, written)?;
    // Kyubi's own output takes the keep list too: `image` gives a JPEG a
    // JFIF header, which the list drops (D80).
    let listing = parts::list(format, &out).ok_or(MediaError::Parts)?;
    let out = parts::strip(format, &out, &listing, None).ok_or(MediaError::Parts)?;
    let inventory = inventory::image(format, &out);
    Ok((
        encoded_as(encoding),
        Outcome::ReEncoded {
            bytes: out,
            inventory,
        },
    ))
}
