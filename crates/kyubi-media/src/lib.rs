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
//!   the decoder kyubi names, and encodes at the size and in the format it is
//!   told, which for an attachment the core decides;
//! - [`mod@avatar`] makes an avatar the homeserver sent small, and a PNG of it;
//! - [`sized`] makes pictures the exact size the interface draws them at
//!   (D143), and decodes a module's thumbnail for it;
//! - [`animation`] decodes an animated GIF, WebP or APNG a frame at a time
//!   (D751);
//! - [`ffmpeg`] runs the user's ffmpeg for HEIC, AVIF and video, with the
//!   arguments that limit it.
//!
//! Not built yet ([TODO.md](../../TODO.md)): thumbnails and blurhash.

#![forbid(unsafe_code)]

pub mod animation;
mod audio_parts;
pub mod avatar;
pub mod decode;
mod exif_block;
pub mod ffmpeg;
pub mod inventory;
mod item;
mod metadata;
mod parts;
pub mod process;
pub mod sized;
pub mod sniff;
pub mod traces;

// `kyubi-ui`'s placement of a restored window (D121), built here for Kani
// alone: it holds plain numbers only, and Kani cannot build `kyubi-ui`,
// whose GPUI pulls in `backtrace`, which Kani's nightly rejects
// (testing-and-automation.md §9). `kyubi-ui` builds and tests it as usual.
#[cfg(kani)]
#[path = "../../kyubi-ui/src/workspace/window_place.rs"]
mod window_place;
// `kyubi-ui`'s device pixels of a picture and a thumbnail's size (D143),
// built here for Kani alone for the same reason.
#[cfg(kani)]
#[path = "../../kyubi-ui/src/device_px.rs"]
mod device_px;
// Where `kyubi-ui`'s media viewer draws its image (D301), for the same
// reason.
#[cfg(kani)]
#[path = "../../kyubi-ui/src/workspace/view_place.rs"]
mod view_place;
// `kyubi-ui`'s 2D profile network-map physics and curve geometry (D1070,
// D109), built here for Kani alone for the same reason.
#[cfg(kani)]
#[path = "../../kyubi-ui/src/workspace/network_map/sim.rs"]
mod network_map_sim;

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

pub use avatar::avatar_png;
pub use decode::{EncodeTarget, ImageFormat, OutputFormat, dimensions, encode, prepare};
pub use ffmpeg::Ffmpeg;
pub use inventory::inventory;
pub use item::{Done, Prepared, TextType};
pub use process::{Examined, Outcome, Settings, examine, process};
pub use sniff::{mime_type, sniff};
pub use traces::{Trace, Traces, traces};

/// Runs `read` with no log to write to. The parsers' own records can quote
/// what a file holds: nom-exif 3.8.0 writes a video's coordinates at `debug`
/// (`mov.rs`; B582). Every call that hands a file to them goes through here.
pub(crate) fn unlogged<T>(read: impl FnOnce() -> T) -> T {
    tracing::dispatcher::with_default(&tracing::Dispatch::none(), read)
}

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
    /// The core gives the image no size it may be sent at (AT-23): it has no
    /// pixels, or its bound is 0.
    #[error("the image has no size it may be sent at")]
    Size,
    /// The action runs the user's ffmpeg, and none was given.
    #[error("no ffmpeg was given for an action that runs it")]
    NoFfmpeg,
    /// ffmpeg did not start, failed, wrote nothing, wrote too much or took
    /// too long. Its own messages are never read: they can quote the file.
    #[error("ffmpeg could not convert the file")]
    Ffmpeg,
    /// ffmpeg was asked to run for a `tor` or `tor-external` account, which
    /// it never does while Q107 is open.
    #[error("ffmpeg does not run for a Tor account")]
    FfmpegRefused,
    /// The action names work this step has none of for the item's type.
    #[error("the processing step has no work for this action and type")]
    NoStep,
}
