// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a video and its bar are: VP-26 and VP-27 of component 168 of
//! [verification.md](../../../../docs/verification.md). Lengths are in whole
//! device pixels.
use vstd::prelude::*;

verus! {

/// VP-26. The larger of 1 and a side cut to whole pixels.
pub open spec fn spec_side(long: int, of: int, by: int) -> int {
    if long * of / by < 1 {
        1
    } else {
        long * of / by
    }
}

/// The size to draw a video of `video` pixels at in a room of `room` pixels.
///
/// - VP-26: as large as the room holds, in the video's own shape: as wide as
///   the room where the video is the wider of the two in shape, and otherwise as
///   high. The other side is cut to whole pixels, and none is less than one. A
///   video or a room without a pixel gives a size without one.
/// - VP-14: no precondition, never panics, never overflows.
pub fn filled(video: (u32, u32), room: (u32, u32)) -> (r: (u32, u32))
    ensures
        ({
            let empty = video.0 == 0 || video.1 == 0 || room.0 == 0 || room.1 == 0;
            let wide = room.0 * video.1 <= room.1 * video.0;
            &&& empty ==> r == (0u32, 0u32)
            &&& !empty && wide ==> r.0 == room.0 && r.1 == spec_side(
                room.0 as int,
                video.1 as int,
                video.0 as int,
            )
            &&& !empty && !wide ==> r.1 == room.1 && r.0 == spec_side(
                room.1 as int,
                video.0 as int,
                video.1 as int,
            )
        }),
        r.0 <= room.0 && r.1 <= room.1,
{
    if video.0 == 0 || video.1 == 0 || room.0 == 0 || room.1 == 0 {
        return (0, 0);
    }
    let high = product(room.0, video.1);
    let wide = product(room.1, video.0);
    if high <= wide {
        let side = high / u64::from(video.0);
        proof {
            lemma_cut(high as int, video.0 as int, room.1 as int);
        }
        (room.0, least_one(side))
    } else {
        let side = wide / u64::from(video.1);
        proof {
            lemma_cut(wide as int, video.1 as int, room.0 as int);
        }
        (least_one(side), room.1)
    }
}

/// `side`, and at least one.
fn least_one(side: u64) -> (r: u32)
    requires
        side <= 0xffff_ffff,
    ensures
        r == if side < 1 {
            1
        } else {
            side as int
        },
{
    #[expect(clippy::cast_possible_truncation, reason = "it is one of a `u32`")]
    if side == 0 {
        1
    } else {
        side as u32
    }
}

fn product(a: u32, b: u32) -> (r: u64)
    ensures
        r == a * b,
{
    assert(a * b <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
        requires
            a <= 0xffff_ffff,
            b <= 0xffff_ffff,
    ;
    u64::from(a) * u64::from(b)
}

proof fn lemma_cut(whole: int, by: int, most: int)
    requires
        by > 0,
        0 <= whole <= most * by,
    ensures
        0 <= whole / by <= most,
{
    assert(0 <= whole / by <= most) by (nonlinear_arith)
        requires
            by > 0,
            0 <= whole <= most * by,
    ;
}

/// The moment that a press at the pixel `at` of a bar of `width` pixels means,
/// in a file of `length`.
///
/// - VP-27: as far into the file as the pixel is along the bar, cut to whole
///   microseconds: the start at its first pixel, and the end from the first
///   place behind its last one on. A bar without a pixel means the start.
/// - VP-14: no precondition, never panics, never overflows.
pub fn moment_on_bar(at: u32, width: u32, length: u64) -> (r: u64)
    ensures
        width == 0 ==> r == 0,
        width > 0 && at >= width ==> r == length,
        width > 0 && at < width ==> r == length * at / (width as int),
        r <= length,
{
    if width == 0 {
        return 0;
    }
    if at >= width {
        return length;
    }
    assert(length * at <= length * width <= 0xffff_ffff_ffff_ffff * 0xffff_ffff)
        by (nonlinear_arith)
        requires
            at <= width,
            length <= 0xffff_ffff_ffff_ffff,
            width <= 0xffff_ffff,
    ;
    #[expect(clippy::cast_lossless, reason = "Verus has no `u128::from`")]
    let far = length as u128 * at as u128 / width as u128;
    proof {
        lemma_cut(length * at, width as int, length as int);
    }
    #[expect(clippy::cast_possible_truncation, reason = "at most `length`")]
    let far = far as u64;
    far
}

/// VP-26, VP-27 in values: a wide, a high and a very flat video in a room of
/// 1280 by 720, and the middle and the end of a bar of 200 pixels in a file of a
/// minute.
pub proof fn lemma_vp26_sizes_in_values()
    ensures
        spec_side(1280, 1080, 1920) == 720,
        spec_side(1280, 800, 1920) == 533,
        spec_side(720, 1080, 1920) == 405,
        spec_side(1280, 1, 4000) == 1,
        60_000_000int * 100 / 200 == 30_000_000,
{
}

} // verus!
