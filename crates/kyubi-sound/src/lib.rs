// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sound card, for what kyubi plays
//! ([D853](../../../docs/architecture.md#decision-records)).
//!
//! [`speakers`] opens the system's own output and asks a
//! [`kyubi_player::Feed`] for samples: 32-bit floats, two channels, 48000 a
//! second, which the system turns into what the card takes. Which samples
//! those are is decided in `kyubi-core` (VP-19). On Linux they go to the sound
//! server of the user's session, `PulseAudio` or `PipeWire`, over its socket, and
//! elsewhere through `cpal`. Nothing is ever recorded.
//!
//! Where nothing opens, the file plays without sound, and one that has
//! nothing else says so.

use kyubi_player::Speakers;

#[cfg(target_os = "linux")]
#[path = "pulse.rs"]
mod system;
#[cfg(any(windows, target_os = "macos"))]
#[path = "card.rs"]
mod system;

/// The system's output, opened once a file turns out to have sound and closed
/// with it.
pub fn speakers() -> Speakers {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    return Box::new(system::open);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    return Box::new(|_feed| None);
}

/// A [`kyubi_player::Feed`] that says so when nobody asks it any more: the
/// system drops it when the card or the sound server is gone.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
struct Asked(kyubi_player::Feed);

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
impl Drop for Asked {
    fn drop(&mut self) {
        self.0.gone();
    }
}
