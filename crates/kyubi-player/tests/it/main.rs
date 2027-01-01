// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tests of `kyubi-player`, in one program.

#[cfg(ffmpeg)]
mod files;
mod hostile;
mod hostile_play;
mod items;
mod log_events;
#[cfg(ffmpeg)]
mod playback;
#[cfg(ffmpeg)]
mod stills;
