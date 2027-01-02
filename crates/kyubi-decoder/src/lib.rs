// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decoding what somebody else made in a process that can reach nothing
//! ([privacy-and-security.md, Received media](../../docs/privacy-and-security.md#received-media),
//! D841, D850).
//!
//! [`Decoder`] is kyubi's side: it starts the program `kyubi-decoder`, which
//! is this crate's other half (`src/main.rs`), once for every file, hands
//! it the file and checks what comes back. [`wire`] is what the two say to each other. The rules,
//! such as when a process may be handed a file and which answer is believed,
//! are `kyubi_core::decoding`'s.
//!
//! HEIC and AVIF pictures go to another program, which has FFmpeg:
//! `kyubi-player`, started so that it speaks the same messages (D856).
//!
//! The font files that a theme brings are cleaned there too, by
//! `kyubi-fonts` (D1005).
//!
//! No received file is decoded in kyubi's own process: a new format or a new
//! place that shows one goes through here.

#![forbid(unsafe_code)]

mod client;
mod drawing;
pub mod film;
pub mod log_events;
pub mod process;
mod serve;
mod theme;
pub mod wire;

use std::sync::Arc;

use image::{DynamicImage, RgbaImage};
use kyubi_media::MediaError;
use kyubi_media::animation::Film;

#[cfg(feature = "in-process")]
pub use client::Stills;
pub use client::{Decoder, NotDecoded, Program, Tuning};
pub use drawing::Drawing;
pub use serve::{Answer, serve};
pub use theme::{Palette, Rgb};
pub use wire::{Kind, Says};

/// The memory a decoding process may take (D850). A photo of 50 megapixels
/// that is turned and has a colour profile fits in it, and a test holds
/// that. macOS enforces none.
pub const MEMORY: u64 = 768 * 1024 * 1024;

/// What the decoding process may take. The processor's time is more than any
/// picture or drawing has until kyubi ends it, and an end where kyubi itself
/// is gone.
pub const ALLOWANCE: kyubi_platform::Allowance = kyubi_platform::Allowance {
    memory: MEMORY,
    processor: std::time::Duration::from_secs(60),
    threads: false,
};

/// The argument that starts the program for an animation ([`mod@film`]).
pub const FILM: &str = "film";

/// The memory the process of an animation may take: its file of up to 256 MiB,
/// what laying the largest frames over each other takes, and the frame that
/// is handed over. Many may play at once, so it is less than a picture's.
pub const FILM_MEMORY: u64 = 576 * 1024 * 1024;

/// What the process of an animation may take. One that plays all day in the
/// corner of a window needs less of the processor's time; one that a crafted
/// file took over has an end.
pub const FILM_ALLOWANCE: kyubi_platform::Allowance = kyubi_platform::Allowance {
    memory: FILM_MEMORY,
    processor: std::time::Duration::from_hours(1),
    threads: false,
};

/// A picture that was decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// Its pixels.
    pub image: RgbaImage,
    /// Whether its file holds more pictures than this one. Said of a
    /// [`Kind::Preview`] alone.
    pub moves: bool,
}

/// Draws the SVG in `bytes` in this process, `side` pixels on its longer side
/// (D931). Only the decoding process calls this, and tests that have none:
/// a file made for it runs without end or aborts the process.
#[must_use]
pub fn draw(side: u32, palette: &Palette, bytes: &[u8]) -> Option<Drawing> {
    drawing::drawing(bytes, side, palette)
}

/// Decodes `bytes` in this process. Only the decoding process calls this,
/// and tests that have none.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where these run (D850)"
)]
pub fn decode(kind: Kind, side: u32, bytes: &[u8]) -> Option<Decoded> {
    let image = match kind {
        Kind::Avatar => kyubi_media::avatar::avatar(bytes, side),
        Kind::Thumbnail => kyubi_media::sized::picture(bytes, side),
        Kind::Preview => kyubi_media::sized::preview(bytes, side),
    };
    Some(Decoded {
        image: image.ok()?,
        moves: kind == Kind::Preview && kyubi_media::animation::moves(bytes),
    })
}

/// Opens `bytes` in this process as a file that plays: nothing where it
/// stands still. Only the decoding process calls this, and tests that have
/// none.
///
/// # Errors
///
/// As [`Film::open`].
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where this runs (D850)"
)]
pub fn film(bytes: Arc<[u8]>) -> Result<Option<Film>, MediaError> {
    Film::open(bytes)
}

/// The picture whose decoded pixels are `pixels`, as [`decode`] gives one: turned
/// as `turn` says, a value of EXIF's `Orientation`, converted to sRGB from the
/// colours of `icc`, and no larger than `kind` allows at `side`. For the
/// confined process that decodes a format this one doesn't (D856).
#[must_use]
pub fn sized(
    kind: Kind,
    side: u32,
    pixels: RgbaImage,
    turn: u16,
    icc: Option<&[u8]>,
) -> Option<RgbaImage> {
    let pixels = DynamicImage::ImageRgba8(pixels);
    let picture = kyubi_media::decode::finished(pixels, turn, icc)
        .ok()?
        .into_rgba8();
    Some(match kind {
        Kind::Avatar => kyubi_media::avatar::fitted(&picture, side),
        Kind::Thumbnail => kyubi_media::sized::fitted(picture, side),
        Kind::Preview => kyubi_media::sized::previewed(picture, side),
    })
}

/// The font in `file`, cleaned and called [`kyubi_fonts::family`] of
/// `number`, in this process. Only the decoding process calls this, and
/// tests that have none.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where the C++ of the sanitizer runs (D1005)"
)]
pub fn clean_font(file: &[u8], number: u32) -> Option<Vec<u8>> {
    kyubi_fonts::clean(file, number)
}
