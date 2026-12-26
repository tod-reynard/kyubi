// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the decoding process writes, as kyubi reads it (D850;
//! docs/testing-and-automation.md, 8. Fuzzing): its report, and the answer to
//! a file. A process that a crafted file took over writes whatever it likes
//! here. The first three bytes choose what was asked for, and the rest is
//! what the process wrote.
//!
//! The target asserts no panic, that a process gets a permit only by the one
//! report that says it reached nothing, and that a picture that is accepted
//! has the size it says, within what was asked for, with every pixel written.

#![no_main]

use kyubi_core::decoding::{ProcessReport, Starts, request, started};
use kyubi_decoder::Kind;
use kyubi_decoder::wire::{Head, Hello, read_pixels};
use kyubi_platform::Reach;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(hello) = Hello::read(&mut &*data) {
        let (_starts, permit) = started(Starts::none(), Some(hello.report()), 0);
        assert!(
            permit.is_err() || hello == Hello::of(Reach::default()),
            "a permit for another report than the one of a confined process"
        );
    }

    let Some((&[kind, low, high], mut written)) = data.split_first_chunk() else {
        return;
    };
    let kind = match kind % 3 {
        0 => Kind::Avatar,
        1 => Kind::Thumbnail,
        _ => Kind::Preview,
    };
    let side = u32::from(u16::from_le_bytes([low, high]));
    let fit: ProcessReport = Hello::of(Reach::default()).report();
    let (_starts, permit) = started(Starts::none(), Some(fit), 0);
    let Some(asked) = permit
        .ok()
        .and_then(|permit| request(permit, kind.bound(side), 1))
    else {
        return;
    };
    let Ok(Head {
        size: Some((width, height)),
    }) = Head::read(&mut written)
    else {
        return;
    };
    if let Ok(image) = read_pixels(&mut written, &asked, width, height) {
        assert_eq!(image.dimensions(), (width, height));
        assert_eq!(
            image.as_raw().len() as u64,
            4 * u64::from(width) * u64::from(height)
        );
        let (shorter, longer) = (width.min(height), width.max(height));
        // A side of nothing still gives a picture of one pixel.
        let side = side.max(1);
        let most = match kind {
            Kind::Avatar | Kind::Thumbnail => (side, 8 * side),
            Kind::Preview => (side, side),
        };
        assert!(shorter >= 1 && shorter <= most.0 && longer <= most.1);
    }
});
