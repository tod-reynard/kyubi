// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decoding what somebody else made in a process that can reach nothing
//! ([privacy-and-security.md, Received media](../../docs/privacy-and-security.md#received-media),
//! D841, D850).
//!
//! [`Decoder`] is kyubi's side: it starts the program `kyubi-decoder`, which
//! is this crate's other half (`src/main.rs`), once for every picture, hands
//! it the file and checks what comes back. [`wire`] is what the two say to each other. The rules,
//! such as when a process may be handed a file and which answer is believed,
//! are `kyubi_core::decoding`'s.
//!
//! No received file is decoded in kyubi's own process: a new format or a new
//! place that shows one goes through here.

#![forbid(unsafe_code)]

mod client;
pub mod log_events;
pub mod wire;

use image::RgbaImage;

pub use client::{Decoder, NotDecoded, Program};
pub use wire::Kind;

/// The memory a decoding process may take (D850): a photo of 50 megapixels
/// takes about 450 MB of it. macOS enforces none.
pub const MEMORY: u64 = 768 * 1024 * 1024;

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
