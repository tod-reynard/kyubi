// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! FFmpeg, through the few calls of `c/player.h` (D851). Only the confined
//! process calls this: nothing here makes a file safe to read, it only keeps
//! the sizes FFmpeg gives from being believed.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;

use kyubi_player::wire::{About, CHANNELS, Size};

const INTERRUPTED: i32 = -2;
const PICTURE: i32 = 1;
const SOUND: i32 = 2;
const END: i32 = 0;

type Read = extern "C" fn(*mut c_void, i64, *mut u8, i32) -> i32;

#[repr(C)]
#[derive(Default)]
struct RawAbout {
    duration: i64,
    pictures: i32,
    sound: i32,
    width: i32,
    height: i32,
    turns: i32,
}

#[repr(C)]
struct RawItem {
    at: i64,
    width: i32,
    height: i32,
    stride: i32,
    frames: i32,
    data: *const u8,
}

// The declarations are those of c/player.h.
#[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
unsafe extern "C" {
    fn ky_open(
        read: Read,
        context: *mut c_void,
        size: i64,
        threads: i32,
        about: *mut RawAbout,
        interrupted: *mut i32,
    ) -> *mut c_void;
    fn ky_fit(media: *mut c_void, width: i32, height: i32);
    fn ky_next(media: *mut c_void, item: *mut RawItem) -> i32;
    fn ky_seek(media: *mut c_void, at: i64) -> i32;
    fn ky_close(media: *mut c_void);
}

/// What a file's bytes come from.
pub(crate) trait Source {
    /// Bytes of the file from `at`, at most `most` of them, and none at its
    /// end.
    ///
    /// # Errors
    ///
    /// [`Interrupted`], when they are wanted no more.
    fn read(&mut self, at: u64, most: usize) -> Result<Vec<u8>, Interrupted>;
}

/// The bytes a call waited for were called off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Interrupted;

/// The next of a file. Pictures are BGRX, row after row.
#[derive(Debug, PartialEq)]
pub(crate) enum Item<'a> {
    Picture {
        at: i64,
        size: Size,
        /// Bytes from one row to the next.
        stride: usize,
        rows: &'a [u8],
    },
    /// [`CHANNELS`] samples for each frame.
    Sound {
        at: i64,
        samples: &'a [f32],
    },
    End,
    Interrupted,
    /// Nothing more comes of this file.
    Broken,
}

/// Where a jump went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sought {
    There,
    Nowhere,
    Interrupted,
}

struct Reader {
    source: Box<dyn Source>,
}

/// A file that is open. It stays where it was made: FFmpeg calls back with
/// the address of `reader`.
pub(crate) struct Media {
    raw: NonNull<c_void>,
    reader: NonNull<Reader>,
}

extern "C" fn read(context: *mut c_void, at: i64, to: *mut u8, len: i32) -> i32 {
    let (Ok(at), Ok(room)) = (u64::try_from(at), usize::try_from(len)) else {
        return END;
    };
    if room == 0 {
        return END;
    }
    let reader: NonNull<Reader> = match NonNull::new(context.cast()) {
        Some(reader) => reader,
        None => return END,
    };
    // SAFETY: `context` is what `Media::open` passed, a `Reader` that lives
    // until after `ky_close`. FFmpeg reads from the thread that called into
    // it, inside that call, and nothing else holds the reader then.
    #[expect(unsafe_code, reason = "called back by FFmpeg (D851)")]
    let reader = unsafe { &mut *reader.as_ptr() };
    // A panic must not pass through C.
    let read = catch_unwind(AssertUnwindSafe(|| reader.source.read(at, room)));
    let bytes = match read {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(Interrupted)) => return INTERRUPTED,
        Err(_) => return END,
    };
    let got = bytes.len().min(room);
    // Only as much as there is: FFmpeg may still use what its buffer held
    // after a read that gave nothing.
    // SAFETY: `to` has room for `len` bytes, by c/player.h, of which these
    // are no more, and `bytes` is a buffer of its own.
    #[expect(unsafe_code, reason = "called back by FFmpeg (D851)")]
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, got);
    }
    i32::try_from(got).unwrap_or(END)
}

impl Media {
    /// Opens the file that `source` gives, of `size` bytes where that is
    /// known, for `threads` threads. `None` for one that can't be played.
    ///
    /// Beside it, how it says it is, and the quarter turns clockwise that show
    /// its pictures upright. The size it gives is before that.
    pub(crate) fn open(
        source: Box<dyn Source>,
        size: Option<u64>,
        threads: i32,
    ) -> Option<(Self, About, u8)> {
        let size = size.map_or(Some(-1), |size| i64::try_from(size).ok())?;
        let reader = NonNull::from(Box::leak(Box::new(Reader { source })));
        let mut about = RawAbout::default();
        let mut interrupted = 0;
        // SAFETY: `read` fits the declaration, `reader` outlives the medium,
        // and both out-pointers are valid for the call.
        #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
        let raw = unsafe {
            ky_open(
                read,
                reader.as_ptr().cast(),
                size,
                threads,
                &raw mut about,
                &raw mut interrupted,
            )
        };
        let Some(raw) = NonNull::new(raw) else {
            drop_reader(reader);
            return None;
        };
        let media = Self { raw, reader };
        let side = |side: i32| u32::try_from(side).unwrap_or(0);
        let turns = u8::try_from(about.turns).unwrap_or(0) % 4;
        let about = About {
            duration: u64::try_from(about.duration).ok(),
            picture: (about.pictures != 0).then(|| Size {
                width: side(about.width),
                height: side(about.height),
            }),
            sound: about.sound != 0,
        };
        Some((media, about, turns))
    }

    /// Gives no picture larger than `size` from now on.
    pub(crate) fn fit(&mut self, size: Size) {
        let side = |side: u32| i32::try_from(side).unwrap_or(i32::MAX);
        // SAFETY: `raw` is open; the call takes two numbers beside it.
        #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
        unsafe {
            ky_fit(self.raw.as_ptr(), side(size.width), side(size.height));
        }
    }

    pub(crate) fn next(&mut self) -> Item<'_> {
        let mut item = RawItem {
            at: 0,
            width: 0,
            height: 0,
            stride: 0,
            frames: 0,
            data: std::ptr::null(),
        };
        // SAFETY: `raw` is open and `item` valid for the call.
        #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
        let kind = unsafe { ky_next(self.raw.as_ptr(), &raw mut item) };
        match kind {
            PICTURE => picture(&item).unwrap_or(Item::Broken),
            SOUND => sound(&item).unwrap_or(Item::Broken),
            END => Item::End,
            INTERRUPTED => Item::Interrupted,
            _ => Item::Broken,
        }
    }

    /// Goes on at `at`, in microseconds from the start.
    pub(crate) fn seek(&mut self, at: i64) -> Sought {
        // SAFETY: `raw` is open.
        #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
        match unsafe { ky_seek(self.raw.as_ptr(), at) } {
            0 => Sought::There,
            INTERRUPTED => Sought::Interrupted,
            _ => Sought::Nowhere,
        }
    }
}

/// The picture in `item`, borrowed from the medium for as long as the caller
/// says, which [`Media::next`] ties to itself.
fn picture<'a>(item: &RawItem) -> Option<Item<'a>> {
    let width = u32::try_from(item.width).ok().filter(|w| *w > 0)?;
    let height = u32::try_from(item.height).ok().filter(|h| *h > 0)?;
    let stride = usize::try_from(item.stride).ok()?;
    let row = usize::try_from(width).ok()?.checked_mul(4)?;
    let rows = usize::try_from(height).ok()?;
    // The last row may end where its pixels do.
    let len = stride.checked_mul(rows - 1)?.checked_add(row)?;
    if stride < row || item.data.is_null() {
        return None;
    }
    // SAFETY: c/player.c gives a frame it allocated itself, of this size and
    // with this distance between rows, all of it written and untouched until
    // the next call.
    #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
    let rows = unsafe { std::slice::from_raw_parts(item.data, len) };
    Some(Item::Picture {
        at: item.at,
        size: Size { width, height },
        stride,
        rows,
    })
}

/// The sound in `item`, borrowed as [`picture`] does.
fn sound<'a>(item: &RawItem) -> Option<Item<'a>> {
    let samples = usize::try_from(item.frames).ok()?.checked_mul(CHANNELS)?;
    let data: *const f32 = item.data.cast();
    if data.is_null() || !data.is_aligned() {
        return None;
    }
    // SAFETY: c/player.c gives a buffer of floats it allocated itself, of
    // which it wrote this many, untouched until the next call.
    #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
    let samples = unsafe { std::slice::from_raw_parts(data, samples) };
    Some(Item::Sound {
        at: item.at,
        samples,
    })
}

impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: `raw` is open and used no more. Nothing reads after this.
        #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
        unsafe {
            ky_close(self.raw.as_ptr());
        }
        drop_reader(self.reader);
    }
}

fn drop_reader(reader: NonNull<Reader>) {
    // SAFETY: it came from `Box::leak` in `Media::open` and is freed once:
    // there when nothing was opened, else when the medium is closed.
    #[expect(unsafe_code, reason = "FFmpeg, through c/player.c (D851)")]
    drop(unsafe { Box::from_raw(reader.as_ptr()) });
}
