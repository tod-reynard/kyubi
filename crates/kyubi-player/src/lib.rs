// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Playing videos and sounds that somebody else made, in a process that can
//! reach nothing
//! ([privacy-and-security.md, Received media](../../docs/privacy-and-security.md#received-media),
//! [plans/video-playback.md](../../docs/plans/video-playback.md), D841,
//! D851).
//!
//! The program `kyubi-player` (`src/main.rs`) holds FFmpeg's libraries. It
//! has no file and no address: kyubi hands it each range of bytes it asks for
//! and gets back pictures and samples. [`wire`] is what the two say to each
//! other, and [`Players`] is kyubi's side, on which a [`Playback`] plays one file.

mod client;
pub mod log_events;
mod playback;
pub mod wire;

use std::time::Duration;

pub use client::{Bytes, Given, Jumped, Next, NotPlayed, Picture, Player, Players, Sound};
pub use playback::{Feed, Part, Playback, Shown, Source, Speakers, Standing};

/// What the process that plays a file may take. Kyubi watches how long it
/// takes for each answer; the processor's time ends one that kyubi left
/// behind.
pub const ALLOWANCE: kyubi_platform::Allowance = kyubi_platform::Allowance {
    memory: 2 * 1024 * 1024 * 1024,
    processor: Duration::from_hours(4),
    threads: true,
};
