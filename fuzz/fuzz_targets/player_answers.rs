// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the process that plays a file writes, as kyubi reads it (D851;
//! docs/testing-and-automation.md, 8. Fuzzing): its answers to an opening, and
//! then to one question after another. A process that a crafted file took over
//! writes whatever it likes here. The first two bytes are the room for
//! pictures, and the rest is what the process wrote, with a byte before each
//! answer that chooses the question.
//!
//! The target asserts no panic, that a picture that is accepted fits the room
//! with every pixel written, that a sound holds only what a speaker takes, and
//! that nothing is asked once an answer was wrong.

#![no_main]

use kyubi_core::decoding::{Starts, started};
use kyubi_core::playing::{Asked, Playing, Step, side_to_ask};
use kyubi_decoder::wire::Hello;
use kyubi_platform::Reach;
use kyubi_player::wire::{CHANNELS, Reply, body, samples};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&[width, height], mut written)) = data.split_first_chunk() else {
        return;
    };
    let fit = Hello::of(Reach::default()).report();
    let Ok(permit) = started(Starts::none(), Some(fit), 0).1 else {
        return;
    };
    let room = (side_to_ask(width.into()), side_to_ask(height.into()));
    let mut talk = Playing::new(permit);
    let mut asked = Asked::Open;
    while talk.ask(asked) {
        // The answer, after as many calls for the file's bytes as there are.
        let step = loop {
            let Ok(reply) = Reply::read(&mut written) else {
                return;
            };
            match talk.heard(reply.heard()) {
                Step::Give { most } => {
                    assert!(most > 0, "a call for no byte");
                    assert!(talk.given(), "the bytes that were asked for");
                }
                step => break (reply, step),
            }
        };
        let (reply, Step::Done { follows }) = step else {
            assert!(talk.is_over() && !talk.ask(Asked::Seek));
            return;
        };
        let Ok(body) = body(&mut written, follows) else {
            return;
        };
        match reply {
            Reply::Picture { size, .. } => {
                assert!(size.width <= room.0 && size.height <= room.1);
                let pixels = u64::from(size.width) * u64::from(size.height);
                assert_eq!(body.len() as u64, 4 * pixels);
            }
            Reply::Sound { frames, .. } => {
                let samples = samples(&body);
                assert_eq!(samples.len() as u64, CHANNELS as u64 * u64::from(frames));
                assert!(samples.iter().all(|sample| sample.abs() <= 1.0));
            }
            _ => assert!(body.is_empty()),
        }
        let Some((&next, rest)) = written.split_first() else {
            return;
        };
        written = rest;
        asked = if next % 4 == 0 {
            Asked::Seek
        } else {
            Asked::Next {
                width: room.0,
                height: room.1,
            }
        };
    }
});
