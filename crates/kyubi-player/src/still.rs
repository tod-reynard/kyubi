// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One HEIC or AVIF picture instead of a film (D856): the program speaks
//! `kyubi-decoder`'s messages then, reads one file, answers and ends. FFmpeg
//! decodes it, through the two calls of `c/still.h`. Like [`crate::ffmpeg`]
//! this makes no file safe to read.

use std::ffi::c_void;
use std::io;
use std::ptr::NonNull;

use image::RgbaImage;
use kyubi_decoder::wire::Wanted;
use kyubi_decoder::{Answer, Decoded, sized};
use kyubi_player::items::{Meant, rewritten};

/// How many threads decode a picture that is not made of tiles.
const THREADS: i32 = 4;

#[repr(C)]
struct RawStill {
    width: i32,
    height: i32,
    stride: i32,
    turn: i32,
    rgba: *const u8,
    icc: *const u8,
    icc_length: i32,
    cut: i32,
    see_through: i32,
}

// The declarations are those of c/still.h.
#[expect(unsafe_code, reason = "FFmpeg, through c/still.c (D856)")]
unsafe extern "C" {
    fn ky_still_open(file: *const u8, size: i64, threads: i32, still: *mut RawStill)
    -> *mut c_void;
    fn ky_still_close(stills: *mut c_void);
}

/// Reads the one file and answers.
pub(crate) fn serve() -> io::Result<()> {
    kyubi_decoder::serve(|wanted, file| match wanted {
        Wanted::Picture(kind, side) => {
            let still = decoded(file)?;
            let image = sized(kind, side, still.pixels, still.turn, still.icc.as_deref())?;
            let moves = false;
            Some(Answer::Picture(Decoded { image, moves }))
        }
        Wanted::Drawing(..) | Wanted::Font(_) => None,
    })
}

/// A picture as its file holds it: not turned yet, and in its own colours.
struct Still {
    pixels: RgbaImage,
    /// What EXIF's `Orientation` would say of it.
    turn: u16,
    /// The profile of its colours.
    icc: Option<Vec<u8>>,
}

/// The picture that `file` is about, or none where FFmpeg would show it in
/// another way than the file means. FFmpeg never reads `file` itself.
fn decoded(file: &[u8]) -> Option<Still> {
    let (meant, file) = rewritten(file)?;
    let size = i64::try_from(file.len()).ok()?;
    let mut raw = RawStill {
        width: 0,
        height: 0,
        stride: 0,
        turn: 0,
        rgba: std::ptr::null(),
        icc: std::ptr::null(),
        icc_length: 0,
        cut: 0,
        see_through: 0,
    };
    // SAFETY: `file` has `size` bytes and outlives the call to
    // `ky_still_close` below, and `raw` is valid for the call.
    #[expect(unsafe_code, reason = "FFmpeg, through c/still.c (D856)")]
    let open = unsafe { ky_still_open(file.as_ptr(), size, THREADS, &raw mut raw) };
    let open = NonNull::new(open)?;
    let done = Meant {
        see_through: raw.see_through != 0,
        cut: raw.cut != 0,
    };
    let still = (done == meant).then(|| copied(&raw)).flatten();
    // SAFETY: it is open, and nothing of `raw` is used after this.
    #[expect(unsafe_code, reason = "FFmpeg, through c/still.c (D856)")]
    unsafe {
        ky_still_close(open.as_ptr());
    }
    still
}

/// What `raw` points at, while the picture is open.
fn copied(raw: &RawStill) -> Option<Still> {
    let width = u32::try_from(raw.width).ok().filter(|side| *side > 0)?;
    let height = u32::try_from(raw.height).ok().filter(|side| *side > 0)?;
    let stride = usize::try_from(raw.stride).ok()?;
    let row = usize::try_from(width).ok()?.checked_mul(4)?;
    let rows = usize::try_from(height).ok()?;
    // The last row may end where its pixels do.
    let len = stride.checked_mul(rows - 1)?.checked_add(row)?;
    if stride < row || raw.rgba.is_null() {
        return None;
    }
    // SAFETY: c/still.c gives a frame it allocated itself, of this size and
    // with this distance between rows, all of it written.
    #[expect(unsafe_code, reason = "FFmpeg, through c/still.c (D856)")]
    let from = unsafe { std::slice::from_raw_parts(raw.rgba, len) };
    let mut pixels = Vec::with_capacity(row.checked_mul(rows)?);
    for line in from.chunks(stride) {
        pixels.extend_from_slice(line.get(..row)?);
    }
    let icc = usize::try_from(raw.icc_length).ok()?;
    let icc = (!raw.icc.is_null() && icc > 0).then(|| {
        // SAFETY: c/still.c gives a profile of this length, which FFmpeg
        // holds until the picture is closed.
        #[expect(unsafe_code, reason = "FFmpeg, through c/still.c (D856)")]
        unsafe { std::slice::from_raw_parts(raw.icc, icc) }.to_vec()
    });
    Some(Still {
        pixels: RgbaImage::from_raw(width, height, pixels)?,
        turn: u16::try_from(raw.turn).unwrap_or(1),
        icc,
    })
}
