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
//!   ([`crate::decode::prepare`]), then stops with
//!   [`MediaError::Undecided`]: the size it is scaled to and whether it is
//!   written as JPEG or PNG have no core decision yet, so the step returns
//!   an error rather than choose (the TODO.md item of the
//!   privacy-and-security batch).
//! - `ReEncode` of HEIC or AVIF and `Strip` of MP4 or `QuickTime` video run
//!   the user's ffmpeg, which is not built: [`MediaError::FfmpegNotBuilt`].

use kyubi_core::attachment::{
    Action, ActionFacts, Inventory, MimeKey, Sniffed, Unstrippable, attachment_action,
    orientation_block,
};
use kyubi_core::egress::NetworkPolicy;

use crate::MediaError;
use crate::decode::{ImageFormat, prepare};
use crate::{inventory, metadata, parts, sniff};

/// The resolved settings and facts the action takes beside the item.
#[derive(Clone, Copy)]
pub struct Settings {
    /// `privacy.attachments.strip`.
    pub strip: bool,
    /// `privacy.attachments.original_quality`, or the review panel's toggle
    /// for this send.
    pub original_quality: bool,
    /// `privacy.attachments.unstrippable`.
    pub unstrippable: Unstrippable,
    /// Whether there is an ffmpeg kyubi may run. Nothing runs one yet, so a
    /// caller that passes `true` gets [`MediaError::FfmpegNotBuilt`] where
    /// the action needs it.
    pub ffmpeg: bool,
    /// The network policy of the account that uploads.
    pub policy: NetworkPolicy,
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

/// Sniffs and parses `bytes`.
#[must_use]
pub fn examine(bytes: &[u8]) -> Examined {
    let sniffed = sniff(bytes);
    Examined {
        sniffed,
        animated: animated(sniffed.mime, bytes),
        inventory: inventory(sniffed.mime, bytes),
    }
}

/// Whether an image has more than one frame, as its decoder or, for a GIF,
/// the count of its image blocks says.
fn animated(mime: Option<MimeKey>, bytes: &[u8]) -> bool {
    use image::codecs::png::PngDecoder;
    use image::codecs::webp::WebPDecoder;
    use std::io::Cursor;

    match ImageFormat::of(mime) {
        Some(ImageFormat::Png) => PngDecoder::new(Cursor::new(bytes))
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

/// Runs the processing step on `bytes` under `settings`, and says what it
/// did. The sniffed type is the item's; a strip keeps the format.
///
/// # Errors
///
/// [`MediaError::Undecided`] for a re-encode; [`MediaError::FfmpegNotBuilt`]
/// where the action needs ffmpeg; [`MediaError::Decode`],
/// [`MediaError::Colour`] or [`MediaError::Parts`] when the item cannot be
/// processed as the action says; [`MediaError::NoStep`] for an action this
/// step has no work for.
pub fn process(bytes: &[u8], settings: Settings) -> Result<(Sniffed, Outcome), MediaError> {
    let Examined {
        sniffed,
        animated,
        inventory,
    } = examine(bytes);
    let facts = ActionFacts {
        mime: sniffed.mime,
        animated,
        strip: settings.strip,
        original_quality: settings.original_quality,
        unstrippable: settings.unstrippable,
        ffmpeg: settings.ffmpeg,
        policy: settings.policy,
    };
    let outcome = match attachment_action(facts, &inventory) {
        Action::AsIs => Outcome::AsIs { inventory },
        Action::Ask => Outcome::Ask { inventory },
        Action::Refuse => Outcome::Refused { inventory },
        Action::Strip => strip(sniffed.mime, bytes)?,
        Action::ReEncode => return Err(re_encode(sniffed.mime, bytes)),
    };
    Ok((sniffed, outcome))
}

fn strip(mime: Option<MimeKey>, bytes: &[u8]) -> Result<Outcome, MediaError> {
    if let Some(format) = ImageFormat::of(mime) {
        let listing = parts::list(format, bytes).ok_or(MediaError::Parts)?;
        let block = match format {
            ImageFormat::Gif => None,
            _ => orientation_block(metadata::file_orientation_value(bytes)),
        };
        let out = parts::strip(format, bytes, &listing, block).ok_or(MediaError::Parts)?;
        let inventory = inventory::image(format, &out);
        return Ok(Outcome::Processed {
            bytes: out,
            inventory,
        });
    }
    match mime {
        Some(MimeKey::Ogg | MimeKey::Mp3 | MimeKey::M4a | MimeKey::Flac | MimeKey::Wav) => {
            let out = inventory::strip_audio(mime, bytes).ok_or(MediaError::Tags)?;
            let inventory = inventory::audio(mime, &out);
            Ok(Outcome::Processed {
                bytes: out,
                inventory,
            })
        }
        Some(MimeKey::Mp4 | MimeKey::QuickTime) => Err(MediaError::FfmpegNotBuilt),
        _ => Err(MediaError::NoStep),
    }
}

/// Decodes, orients and converts the image, then stops where the core has
/// no decision yet.
fn re_encode(mime: Option<MimeKey>, bytes: &[u8]) -> MediaError {
    match (ImageFormat::of(mime), mime) {
        (Some(format), _) => match prepare(format, bytes) {
            Ok(_pixels) => MediaError::Undecided,
            Err(e) => e,
        },
        (None, Some(MimeKey::Heic | MimeKey::Avif)) => MediaError::FfmpegNotBuilt,
        (None, _) => MediaError::NoStep,
    }
}
