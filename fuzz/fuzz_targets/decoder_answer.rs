// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the decoding process writes, as kyubi reads it (D850;
//! docs/testing-and-automation.md, 8. Fuzzing): its report, and the answer to
//! a file. A process that a crafted file took over writes whatever it likes
//! here. The first three bytes choose what was asked for, a picture of one of
//! the kinds, a drawing or a font, and the rest is what the process wrote.
//!
//! The target asserts no panic, that a process gets a permit only by the one
//! report that says it reached nothing, and that a picture that is accepted
//! has the size it says, within what was asked for, with every pixel written.
//! No file answers for a picture, and no picture for a font of a theme (D1005).
//! A drawing has exactly the longer side that was asked for (D931).

#![no_main]

use kyubi_core::decoding::drawing::request_drawing;
use kyubi_core::decoding::{ProcessReport, Starts, request, started};
use kyubi_core::media_limits::MediaLimits;
use kyubi_decoder::wire::{Head, Hello, Wanted, read_file, read_pixels};
use kyubi_decoder::{Kind, Palette};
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
    let side = side(low, high);
    let wanted = match kind % 5 {
        0 => Wanted::Picture(Kind::Avatar, side),
        1 => Wanted::Picture(Kind::Thumbnail, side),
        2 => Wanted::Picture(Kind::Preview, side),
        3 => Wanted::Font(side),
        _ => Wanted::Drawing(side, Palette::PAPER),
    };
    let fit: ProcessReport = Hello::of(Reach::default()).report();
    let (_starts, permit) = started(Starts::none(), Some(fit), 0);
    let Ok(permit) = permit else {
        return;
    };
    let Ok(head) = Head::read(&mut written) else {
        return;
    };
    let Some(bound) = wanted.bound() else {
        let Some(asked) = request_drawing(permit, side, 1, &MediaLimits::defaults()) else {
            return;
        };
        if let Head::Drawing(width, height, _) = head
            && let Some(longer) = whole(
                &mut written,
                asked.answer_bytes(width, height),
                (width, height),
            )
        {
            // A side of nothing still gives a drawing of one pixel.
            assert_eq!(longer.1, side.max(1), "a drawing of another size");
        }
        return;
    };
    let Some(asked) = request(permit, bound, 1) else {
        return;
    };
    match head {
        Head::Picture { width, height, .. } => {
            let bytes = asked.answer_bytes(width, height);
            let Some((shorter, longer)) = whole(&mut written, bytes, (width, height)) else {
                return;
            };
            let side = side.max(1);
            let most = match wanted {
                Wanted::Picture(Kind::Avatar | Kind::Thumbnail, _) => (side, 8 * side),
                Wanted::Picture(Kind::Preview, _) => (side, side),
                Wanted::Drawing(..) | Wanted::Font(_) => panic!("a picture for something else"),
            };
            assert!(shorter >= 1 && shorter <= most.0 && longer <= most.1);
        }
        Head::File(length) => {
            if let Ok(file) = read_file(&mut written, &asked, length) {
                assert!(matches!(wanted, Wanted::Font(_)), "a file for a picture");
                assert!(!file.is_empty() && file.len() as u64 == length);
            }
        }
        Head::Drawing(..) | Head::Refused => {}
    }
});

/// The shorter and the longer side of a picture that is accepted, which has the
/// size it says and every pixel.
fn whole(
    written: &mut &[u8],
    bytes: Option<u64>,
    (width, height): (u32, u32),
) -> Option<(u32, u32)> {
    let image = read_pixels(written, bytes, width, height).ok()?;
    assert_eq!(image.dimensions(), (width, height));
    assert_eq!(
        image.as_raw().len() as u64,
        4 * u64::from(width) * u64::from(height)
    );
    Some((width.min(height), width.max(height)))
}

fn side(low: u8, high: u8) -> u32 {
    u16::from_le_bytes([low, high]).into()
}
