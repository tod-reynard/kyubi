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
//!   [`MediaError::Undecided`]. The core decides the size it is scaled to
//!   and whether it is written as JPEG or PNG (AT-20 to AT-23), but D85,
//!   the owner's answer to
//!   [Q260](../../../docs/open-questions.md#for-the-user), changes AT-22
//!   and AT-23 first, so the step returns an error rather than choose
//!   (TODO.md, "Attachments: what is left").
//! - `ReEncode` of HEIC or AVIF converts it to one PNG frame through the
//!   user's ffmpeg ([`crate::ffmpeg::Ffmpeg::still_to_png`], D52), and that
//!   PNG goes through the same steps as a still PNG: decoded, oriented,
//!   converted to sRGB, then stopped with [`MediaError::Undecided`].
//! - `Strip` of MP4 or `QuickTime` video copies its streams without
//!   metadata or chapters through the user's ffmpeg
//!   ([`crate::ffmpeg::Ffmpeg::remux`]), and the output is parsed again
//!   from its bytes, as a strip of an image is.
//!
//! ffmpeg runs only where the core's action says, and only the one
//! [`Settings::ffmpeg`] names. The core gives a `tor` or `tor-external`
//! account no ffmpeg action (AT-9), and the run refuses one too.

use kyubi_core::attachment::{
    Action, ActionFacts, Inventory, MimeKey, Sniffed, Unstrippable, attachment_action,
    orientation_block,
};
use kyubi_core::egress::NetworkPolicy;

use crate::MediaError;
use crate::decode::{ImageFormat, prepare};
use crate::ffmpeg::{Container, Ffmpeg};
use crate::{inventory, metadata, parts, sniff};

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
    /// The ffmpeg kyubi may run: the one `privacy.attachments.ffmpeg_path`
    /// names, or one on `PATH` the user approved; `None` when there is
    /// none. The core is told whether there is one.
    pub ffmpeg: Option<Ffmpeg>,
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
/// [`MediaError::Undecided`] for a re-encode; [`MediaError::Ffmpeg`] or
/// [`MediaError::FfmpegRefused`] when ffmpeg's run fails or is refused;
/// [`MediaError::Decode`], [`MediaError::Colour`] or [`MediaError::Parts`]
/// when the item cannot be processed as the action says;
/// [`MediaError::NoStep`] for an action this step has no work for.
pub fn process(bytes: &[u8], settings: &Settings) -> Result<(Sniffed, Outcome), MediaError> {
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
        ffmpeg: settings.ffmpeg.is_some(),
        policy: settings.policy,
    };
    let outcome = match attachment_action(facts, &inventory) {
        Action::AsIs => Outcome::AsIs { inventory },
        Action::Ask => Outcome::Ask { inventory },
        Action::Refuse => Outcome::Refused { inventory },
        Action::Strip => strip(sniffed.mime, bytes, settings)?,
        Action::ReEncode => return Err(re_encode(sniffed.mime, bytes, settings)),
    };
    Ok((sniffed, outcome))
}

fn strip(mime: Option<MimeKey>, bytes: &[u8], settings: &Settings) -> Result<Outcome, MediaError> {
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
        Some(MimeKey::Mp4 | MimeKey::QuickTime) => {
            let container = if mime == Some(MimeKey::Mp4) {
                Container::Mp4
            } else {
                Container::QuickTime
            };
            let ffmpeg = settings.ffmpeg.as_ref().ok_or(MediaError::NoFfmpeg)?;
            let out = ffmpeg.remux(container, bytes, settings.policy)?;
            let inventory = inventory(mime, &out);
            Ok(Outcome::Processed {
                bytes: out,
                inventory,
            })
        }
        _ => Err(MediaError::NoStep),
    }
}

/// Decodes, orients and converts the image, a HEIC or AVIF one after
/// ffmpeg converted it to PNG, then stops before the size and the format,
/// which wait on AT-22 and AT-23 changing for D85.
fn re_encode(mime: Option<MimeKey>, bytes: &[u8], settings: &Settings) -> MediaError {
    let prepared = match (ImageFormat::of(mime), mime) {
        (Some(format), _) => prepare(format, bytes),
        (None, Some(MimeKey::Heic | MimeKey::Avif)) => match settings.ffmpeg.as_ref() {
            Some(ffmpeg) => ffmpeg
                .still_to_png(bytes, settings.policy)
                .and_then(|png| prepare(ImageFormat::Png, &png)),
            None => Err(MediaError::NoFfmpeg),
        },
        (None, _) => Err(MediaError::NoStep),
    };
    match prepared {
        Ok(_pixels) => MediaError::Undecided,
        Err(e) => e,
    }
}
