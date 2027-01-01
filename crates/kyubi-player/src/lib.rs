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
pub mod items;
pub mod log_events;
mod playback;
pub mod wire;

use std::path::PathBuf;
use std::time::Duration;

use kyubi_decoder::Program;

pub use client::{Bytes, Given, Jumped, Next, NotPlayed, Picture, Player, Players, Sound};
pub use playback::{Feed, Part, Playback, Shown, Source, Speakers, Standing};

/// The argument that makes the program decode one HEIC or AVIF picture instead
/// of playing a file (D856).
pub const STILL: &str = "still";

/// The program that decodes HEIC and AVIF pictures for a
/// [`kyubi_decoder::Decoder`]: `kyubi-player` in the directory of kyubi's own
/// executable.
///
/// # Errors
///
/// When the directory of the executable is unknown.
pub fn stills() -> std::io::Result<Program> {
    let own = std::env::current_exe()?;
    let name = format!("kyubi-player{}", std::env::consts::EXE_SUFFIX);
    Ok(stills_at(own.with_file_name(name)))
}

/// The same for the `kyubi-player` at `path`.
#[must_use]
pub fn stills_at(path: PathBuf) -> Program {
    Program::at(path)
        .with_arg(STILL)
        .with_memory(STILL_ALLOWANCE.memory)
}

/// What the process that plays a file may take. Kyubi watches how long it
/// takes for each answer; the processor's time ends one that kyubi left
/// behind.
pub const ALLOWANCE: kyubi_platform::Allowance = kyubi_platform::Allowance {
    memory: 2 * 1024 * 1024 * 1024,
    processor: Duration::from_hours(4),
    threads: true,
};

/// What the process that decodes one picture may take: the memory of the one
/// that plays, for a picture of 8192 pixels a side with ten bits a colour, and
/// the time of [`kyubi_decoder::ALLOWANCE`].
pub const STILL_ALLOWANCE: kyubi_platform::Allowance = kyubi_platform::Allowance {
    processor: kyubi_decoder::ALLOWANCE.processor,
    ..ALLOWANCE
};
