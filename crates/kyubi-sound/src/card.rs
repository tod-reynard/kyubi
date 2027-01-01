// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The system's default output on Windows and macOS.

use std::any::Any;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{BufferSize, ErrorKind, OutputCallbackInfo, StreamConfig};
use kyubi_player::Feed;
use kyubi_player::wire::{CHANNELS, RATE};

use crate::Asked;

pub(crate) fn open(feed: Feed) -> Option<Box<dyn Any + Send>> {
    let device = cpal::default_host().default_output_device()?;
    let config = StreamConfig {
        channels: u16::try_from(CHANNELS).ok()?,
        sample_rate: RATE,
        buffer_size: BufferSize::Default,
    };
    let lost = feed.clone();
    let asked = Asked(feed);
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], info: &OutputCallbackInfo| {
                let at = info.timestamp();
                asked.0.fill(out, at.playback.duration_since(at.callback));
            },
            move |error: cpal::Error| {
                // It goes on with another card, or after a hitch, by itself.
                let on = matches!(
                    error.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
                );
                if !on {
                    lost.gone();
                }
            },
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(Box::new(stream))
}
