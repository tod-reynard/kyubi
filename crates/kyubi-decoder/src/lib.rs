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
//! The font files that a theme brings are cleaned there too, by
//! `kyubi-fonts` (D1005).
//!
//! No received file is decoded in kyubi's own process: a new format or a new
//! place that shows one goes through here.

#![forbid(unsafe_code)]

mod client;
mod drawing;
pub mod log_events;
mod theme;
pub mod wire;

use image::RgbaImage;

pub use client::{Decoder, NotDecoded, Program};
pub use drawing::Drawing;
pub use theme::{Palette, Rgb};
pub use wire::{Kind, Says};

/// The memory a decoding process may take (D850). A photo of 50 megapixels
/// that is turned and has a colour profile fits in it, and a test holds
/// that. macOS enforces none.
pub const MEMORY: u64 = 768 * 1024 * 1024;

/// The processor time a decoding process may take: more than any picture has
/// until kyubi ends it, and an end where kyubi itself is gone.
pub const PROCESSOR: std::time::Duration = std::time::Duration::from_secs(30);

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
pub fn decode(kind: Kind, side: u32, bytes: &[u8]) -> Option<RgbaImage> {
    match kind {
        Kind::Avatar => kyubi_media::avatar::avatar(bytes, side),
        Kind::Thumbnail => kyubi_media::sized::picture(bytes, side),
        Kind::Preview => kyubi_media::sized::preview(bytes, side),
    }
    .ok()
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
