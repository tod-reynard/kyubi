// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sound server of the user's session, `PulseAudio` or `PipeWire` in its
//! place.

use std::any::Any;
use std::time::Duration;

use kyubi_player::Feed;
use kyubi_player::wire::{CHANNELS, RATE};
use pulseaudio::protocol::{
    ChannelMap, DEFAULT_SINK, PlaybackStreamParams, SampleFormat, SampleSpec,
};
use pulseaudio::{AsPlaybackSource as _, Client};

use crate::Asked;

/// How far ahead the server is given samples: enough for a busy computer, and
/// little enough that a pause is heard at once.
const AHEAD: Duration = Duration::from_millis(100);
/// The bytes of one moment.
const FRAME: usize = CHANNELS * size_of::<f32>();

/// The bytes of so much sound.
fn bytes(time: Duration) -> usize {
    let frames = time.as_millis() * u128::from(RATE) / 1000;
    usize::try_from(frames).unwrap_or(usize::MAX / FRAME) * FRAME
}

/// How long so many bytes play.
fn time(bytes: usize) -> Duration {
    Duration::from_secs((bytes / FRAME) as u64) / RATE
}

pub(crate) fn open(feed: Feed) -> Option<Box<dyn Any + Send>> {
    // The name the system's volume control shows.
    let client = Client::from_env(c"Kyubi").ok()?;
    let ahead = bytes(AHEAD);
    let mut params = PlaybackStreamParams {
        sample_spec: SampleSpec {
            format: SampleFormat::Float32Le,
            channels: u8::try_from(CHANNELS).ok()?,
            sample_rate: RATE,
        },
        channel_map: ChannelMap::stereo(),
        sink_name: Some(DEFAULT_SINK.to_owned()),
        ..PlaybackStreamParams::default()
    };
    params.buffer_attr.target_length = u32::try_from(ahead).ok()?;
    // The card's own delay is part of what it is ahead.
    params.flags.adjust_latency = true;
    let asked = Asked(feed);
    let mut samples = Vec::new();
    let source = move |out: &mut [u8]| {
        samples.clear();
        samples.resize(out.len() / size_of::<f32>(), 0.0);
        // The server asks for what is missing of what it is to have ahead.
        asked
            .0
            .fill(&mut samples, time(ahead.saturating_sub(out.len())));
        for (out, sample) in out.as_chunks_mut().0.iter_mut().zip(&samples) {
            *out = sample.to_le_bytes();
        }
        out.len()
    };
    #[expect(
        clippy::disallowed_methods,
        reason = "the thread that plays the file, which has no executor and nothing else to do"
    )]
    let stream = futures_executor::block_on(
        client.create_playback_stream(params, source.as_playback_source()),
    )
    .ok()?;
    Some(Box::new(stream))
}

#[cfg(test)]
mod tests {
    use super::{AHEAD, Duration, bytes, time};

    #[test]
    fn bytes_and_time_agree() {
        assert_eq!(bytes(AHEAD), 38_400);
        assert_eq!(time(38_400), AHEAD);
        assert_eq!(time(bytes(Duration::from_secs(3))), Duration::from_secs(3));
    }
}
