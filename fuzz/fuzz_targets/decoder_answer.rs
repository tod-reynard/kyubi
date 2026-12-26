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
//! No file answers for a picture, and no picture for a font of a theme (D1005).

#![no_main]

use kyubi_core::decoding::{ProcessReport, Starts, request, started};
use kyubi_decoder::Kind;
use kyubi_decoder::wire::{Head, Hello, Wanted, read_file, read_pixels};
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
    let wanted = match kind % 4 {
        0 => Wanted::Picture(Kind::Avatar, side(low, high)),
        1 => Wanted::Picture(Kind::Thumbnail, side(low, high)),
        2 => Wanted::Picture(Kind::Preview, side(low, high)),
        _ => Wanted::Font(side(low, high)),
    };
    let fit: ProcessReport = Hello::of(Reach::default()).report();
    let (_starts, permit) = started(Starts::none(), Some(fit), 0);
    let Some(asked) = permit
        .ok()
        .and_then(|permit| request(permit, wanted.bound(), 1))
    else {
        return;
    };
    match Head::read(&mut written) {
        Ok(Head::Picture(width, height)) => {
            let Ok(image) = read_pixels(&mut written, &asked, width, height) else {
                return;
            };
            assert_eq!(image.dimensions(), (width, height));
            assert_eq!(
                image.as_raw().len() as u64,
                4 * u64::from(width) * u64::from(height)
            );
            let (shorter, longer) = (width.min(height), width.max(height));
            let most = match wanted {
                // A side of nothing still gives a picture of one pixel.
                Wanted::Picture(Kind::Avatar | Kind::Thumbnail, side) => {
                    (side.max(1), 8 * side.max(1))
                }
                Wanted::Picture(Kind::Preview, side) => (side.max(1), side.max(1)),
                Wanted::Font(_) => panic!("a picture for a font"),
            };
            assert!(shorter >= 1 && shorter <= most.0 && longer <= most.1);
        }
        Ok(Head::File(length)) => {
            if let Ok(file) = read_file(&mut written, &asked, length) {
                assert!(matches!(wanted, Wanted::Font(_)), "a file for a picture");
                assert!(!file.is_empty() && file.len() as u64 == length);
            }
        }
        _ => {}
    }
});

fn side(low: u8, high: u8) -> u32 {
    u16::from_le_bytes([low, high]).into()
}
