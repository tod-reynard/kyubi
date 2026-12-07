// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Attachment processing: sniffing, parsing into the core's inventory,
//! stripping by the core's keep lists, decoding, orientation and colour
//! conversion
//! ([privacy-and-security.md](../../docs/privacy-and-security.md#metadata-in-content),
//! [verification.md §17](../../docs/verification.md#17-attachment-decisions)).
//!
//! The decisions are `kyubi_core::attachment`'s: what to do with an item
//! (`attachment_action`), which parts of an image a strip keeps, the
//! orientation transform and the block kyubi writes, and the send permit.
//! This crate does the byte work they direct:
//!
//! - [`sniff()`] reads an item's type from its bytes;
//! - [`inventory()`] converts what the parsers find into the plain
//!   `Inventory` the core reads;
//! - [`process()`] asks `attachment_action` and carries out its answer;
//! - [`Prepared`] is one processed item under the handle the send permit
//!   names, built only by running the step;
//! - [`decode`] decodes the four image formats kyubi accepts, each through
//!   the decoder kyubi names, and encodes to a target the caller gives.
//!
//! Not built yet ([TODO.md](../../TODO.md)): the scaled size and output
//! format of a re-encode, which have no core decision; ffmpeg for HEIC,
//! AVIF and video; thumbnails and blurhash.

#![forbid(unsafe_code)]

pub mod decode;
pub mod inventory;
mod item;
mod metadata;
mod parts;
pub mod process;
pub mod sniff;

use vstd::prelude::*;

verus! {

// Trusted models of the libraries the crate's verified island calls live
// here, and nowhere else in the crate (docs/verification.md, Verified
// islands). Everything outside a verus!{} block is ordinary, unverified Rust.
#[verus::trusted]
mod trusted;

} // verus!

use blurhash as _;
use thiserror as _;
use tracing as _;

pub use decode::{EncodeTarget, ImageFormat, OutputFormat, encode, prepare};
pub use inventory::inventory;
pub use item::{Done, Prepared};
pub use process::{Examined, Outcome, Settings, examine, process};
pub use sniff::{mime_type, sniff};

/// Why the processing step could not finish. No variant carries a
/// parser's message: those can quote what the file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    /// The item is not an image of its sniffed format, or is larger than
    /// kyubi's decoding limits.
    #[error("the image could not be decoded")]
    Decode,
    /// The image's embedded colour profile could not be converted to sRGB.
    #[error("the image's colour profile could not be converted to sRGB")]
    Colour,
    /// The encoder failed.
    #[error("the image could not be encoded")]
    Encode,
    /// The image's parts could not be read or written again.
    #[error("the image's parts could not be read or rewritten")]
    Parts,
    /// The audio file's tags could not be removed.
    #[error("the audio tags could not be removed")]
    Tags,
    /// A re-encode needs the size the image is scaled to and whether it is
    /// written as JPEG or PNG, which have no core decision yet.
    #[error("the size and format of a re-encoded image are not decided yet")]
    Undecided,
    /// The action runs the user's ffmpeg, which kyubi does not run yet.
    #[error("converting through ffmpeg is not built")]
    FfmpegNotBuilt,
    /// The action names work this step has none of for the item's type.
    #[error("the processing step has no work for this action and type")]
    NoStep,
}
