// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Animated GIF, WebP and APNG files, decoded a frame at a time
//! ([D751](../../../docs/architecture.md#decision-records)).
//!
//! The file is a stranger's, and it says how many frames there are, how
//! large and how fast. So this runs in the decoding process alone (D841),
//! one process for each file that plays, and nothing here runs ahead: a
//! [`Film`] decodes a frame when it is asked for one, however many the file
//! holds. The core says how large a picture may be (`kyubi_core::animation`,
//! AM-7).
//!
//! A short file is decoded once and not again in every round: its frames are
//! kept as they were drawn, within `KEPT` and `KEPT_WORK`.
//!
//! Every frame comes out whole: `image` lays the part a frame changes over
//! the ones before it. It is then shrunk to the size it is drawn at, so that
//! the GPU does not have to (D143).

use std::io::Cursor;
use std::sync::Arc;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::{LoopCount, Orientation};
use image::{AnimationDecoder, Delay, DynamicImage, Frames, ImageDecoder, RgbaImage};
use kyubi_core::animation::admitted;

use crate::MediaError;
use crate::decode::{Bounds, ImageFormat, MAX_PNG_EXTRA, dimensions, to_srgb};
use crate::process::animated;
use crate::sized::{DRAWN, shrunk};
use crate::sniff::sniff;

/// What one decoder may take: four pictures of the largest size the core
/// admits, which is what an APNG's holds while it lays a frame over the last
/// ones, and a little beside them. The core's own limit on the pixels is
/// asked first.
const BOUNDS: Bounds = Bounds {
    side: 65_535,
    alloc: 160 * 1024 * 1024,
};

/// The most bytes of drawn frames that are kept of one file: a hundred of 320
/// by 240 pixels.
const KEPT: usize = 32 * 1024 * 1024;

/// The most pixels that the kept frames have in the file. They are decoded
/// again, all at once, when the picture is drawn in another size.
const KEPT_WORK: u64 = 64 * 1024 * 1024;

/// Whether the file in `bytes` holds more than one picture, by its headers.
#[must_use]
pub fn moves(bytes: &[u8]) -> bool {
    animated(sniff(bytes).mime, bytes)
}

/// A file that holds more than one picture. It decodes a frame each time it
/// is asked, and keeps the last one.
pub struct Film {
    bytes: Arc<[u8]>,
    format: ImageFormat,
    size: (u32, u32),
    round: Option<Round>,
    /// How many times the file is to be shown, if it says.
    rounds: Option<u32>,
    /// The rounds that were begun.
    begun: u32,
    /// The frames shown of the round at hand.
    shown: u32,
    /// The last frame, at its own size and in the file's own colours, and
    /// how long the file says it lasts.
    last: Option<(RgbaImage, u32)>,
    /// What was drawn of the round at hand, or of every round.
    kept: Kept,
}

/// The frames of a round as they were drawn, all in one size.
#[derive(Default)]
struct Kept {
    size: (u32, u32),
    frames: Vec<Shown>,
    bytes: usize,
    /// Whether they are all there are, and which of them is shown.
    whole: Option<usize>,
}

impl Kept {
    /// Keeps `shown`, the frame after `before` others of its round, if all of
    /// those are here in the same size and there is room.
    fn keep(&mut self, shown: &Shown, size: (u32, u32), before: usize, pixels: u64) {
        if before == 0 {
            *self = Self {
                size,
                ..Self::default()
            };
        }
        let bytes = self.bytes.saturating_add(shown.bgra.as_raw().len());
        let work = pixels.saturating_mul(before as u64 + 1);
        if size == self.size && before == self.frames.len() && bytes <= KEPT && work <= KEPT_WORK {
            self.bytes = bytes;
            self.frames.push(shown.clone());
        } else {
            *self = Self::default();
        }
    }
}

impl Film {
    /// Opens `bytes`: `None` for an image that stands still. Only the headers
    /// are read, and of a GIF where its pictures lie.
    ///
    /// # Errors
    ///
    /// [`MediaError::Decode`] when the bytes are no image kyubi decodes
    /// itself, and [`MediaError::Size`] when the core admits no animation
    /// this large, even alone.
    #[expect(clippy::disallowed_methods, reason = "the decoders' one home (D850)")]
    pub fn open(bytes: Arc<[u8]>) -> Result<Option<Self>, MediaError> {
        let mime = sniff(&bytes).mime;
        let format = ImageFormat::of(mime).ok_or(MediaError::Decode)?;
        if !animated(mime, &bytes) {
            return Ok(None);
        }
        let size = dimensions(format, &bytes).ok_or(MediaError::Decode)?;
        if !admitted(0, 0, size.0, size.1) {
            return Err(MediaError::Size);
        }
        Ok(Some(Self {
            bytes,
            format,
            size,
            round: None,
            rounds: None,
            begun: 0,
            shown: 0,
            last: None,
            kept: Kept::default(),
        }))
    }

    /// The width and height of its pictures, turned as the file says.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The frame `which` of `width` by `height` pixels, or the file's own
    /// size where that is smaller: nothing is scaled up here.
    pub fn frame(&mut self, which: Which, (width, height): (u32, u32)) -> Answer {
        let size = (
            width.clamp(1, self.size.0.max(1)),
            height.clamp(1, self.size.1.max(1)),
        );
        if let Some(at) = self.kept.whole {
            if size == self.kept.size {
                return self.replayed(which, at);
            }
            // Drawn in another size now: back to the decoder, at the same
            // frame.
            self.kept = Kept::default();
            // Its round is begun anew, and was counted.
            self.begun = self.begun.saturating_sub(1);
            if !(0..=at).all(|_| matches!(self.step(), Step::Frame)) {
                return Answer::Failed;
            }
        }
        let step = match which {
            Which::Again if self.last.is_some() => Step::Frame,
            Which::Again | Which::Next => self.step(),
        };
        match step {
            Step::Frame => self.drawn(size).map_or(Answer::Failed, |shown| {
                if which == Which::Next {
                    let pixels = u64::from(self.size.0) * u64::from(self.size.1);
                    let before = (self.shown as usize).saturating_sub(1);
                    self.kept.keep(&shown, size, before, pixels);
                }
                Answer::Frame(shown)
            }),
            Step::Kept => self.frame(which, size),
            Step::Ended => Answer::Ended,
            Step::Failed => Answer::Failed,
        }
    }

    /// The answer from the kept frames, of which the one at `at` is shown.
    fn replayed(&mut self, which: Which, at: usize) -> Answer {
        let next = match which {
            Which::Again => at,
            Which::Next if at + 1 < self.kept.frames.len() => at + 1,
            Which::Next if self.over() => return Answer::Ended,
            Which::Next => {
                self.begun = self.begun.saturating_add(1);
                0
            }
        };
        self.kept.whole = Some(next);
        let shown = self.kept.frames.get(next).cloned();
        shown.map_or(Answer::Failed, Answer::Frame)
    }

    /// Whether the file has been shown as often as it asks to be.
    fn over(&self) -> bool {
        self.rounds.is_some_and(|rounds| self.begun >= rounds)
    }

    /// A decoder at the file's first frame.
    #[expect(clippy::disallowed_methods, reason = "the decoders' one home (D850)")]
    fn reel(&self) -> Result<Round, MediaError> {
        let bytes = Cursor::new(Arc::clone(&self.bytes));
        match self.format {
            ImageFormat::Gif => round(GifDecoder::new(bytes)),
            ImageFormat::Webp => round(WebPDecoder::new(bytes)),
            // The PNG decoder unpacks a profile while it is made, so it is
            // told that limit then (B140) and the one of its pictures after.
            ImageFormat::Png => {
                let mut decoder = PngDecoder::with_limits(bytes, BOUNDS.limits(MAX_PNG_EXTRA))
                    .map_err(|_decode| MediaError::Decode)?;
                let about = About::read(&mut decoder)?;
                let frames = decoder.apng().map_err(|_decode| MediaError::Decode)?;
                Ok(about.with(frames))
            }
            ImageFormat::Jpeg => Err(MediaError::Decode),
        }
    }

    /// Moves to the next frame, over the file's end to its start at most
    /// once. A frame that cannot be decoded ends its round, so that a file cut
    /// short goes round with what it has.
    fn step(&mut self) -> Step {
        for _ in 0..2 {
            if self.round.is_none() {
                let Ok(round) = self.reel() else {
                    return Step::Failed;
                };
                self.rounds = round.rounds;
                self.round = Some(round);
                self.begun = self.begun.saturating_add(1);
                self.shown = 0;
            }
            let Some(round) = self.round.as_mut() else {
                return Step::Failed;
            };
            if let Some(Ok(frame)) = round.frames.next() {
                let stated_ms = milliseconds(frame.delay());
                self.last = Some((frame.into_buffer(), stated_ms));
                self.shown = self.shown.saturating_add(1);
                return Step::Frame;
            }
            match self.shown {
                0 => return Step::Failed,
                // One frame is no movement, however often it is shown.
                1 => return Step::Ended,
                _ => {}
            }
            if self.over() {
                return Step::Ended;
            }
            self.round = None;
            if self.kept.frames.len() == self.shown as usize {
                // The decoder is let go with what it holds.
                self.last = None;
                self.kept.whole = Some(self.kept.frames.len() - 1);
                return Step::Kept;
            }
        }
        Step::Failed
    }

    /// The last frame, turned, in sRGB and of `size` pixels.
    fn drawn(&self, (width, height): (u32, u32)) -> Option<Shown> {
        let (pixels, stated_ms) = self.last.as_ref()?;
        let about = &self.round.as_ref()?.about;
        let on_its_side = matches!(
            about.turned,
            Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH
        );
        let (width, height) = if on_its_side {
            (height, width)
        } else {
            (width, height)
        };
        let small = shrunk(pixels.clone(), width, height, DRAWN);
        let mut image = DynamicImage::ImageRgba8(small);
        image.apply_orientation(about.turned);
        if let Some(icc) = &about.icc {
            // As a still image with such a profile, it is not shown at all.
            image = to_srgb(&image, icc).ok()?;
        }
        let mut bgra = image.into_rgba8();
        for pixel in bgra.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Shown {
            bgra,
            stated_ms: *stated_ms,
        })
    }
}

impl std::fmt::Debug for Film {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Film")
            .field("format", &self.format)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// What a file says of all its frames alike.
struct About {
    icc: Option<Vec<u8>>,
    turned: Orientation,
}

impl About {
    fn read(decoder: &mut impl ImageDecoder) -> Result<Self, MediaError> {
        decoder
            .set_limits(BOUNDS.limits(BOUNDS.alloc))
            .map_err(|_limits| MediaError::Decode)?;
        let icc = decoder.icc_profile().map_err(|_icc| MediaError::Decode)?;
        let turned = crate::decode::turned(decoder)?;
        Ok(Self { icc, turned })
    }

    fn with(self, decoder: impl AnimationDecoder<'static>) -> Round {
        Round {
            rounds: match decoder.loop_count() {
                LoopCount::Infinite => None,
                LoopCount::Finite(times) => Some(times.get()),
            },
            frames: decoder.into_frames(),
            about: self,
        }
    }
}

/// One pass through a file.
struct Round {
    frames: Frames<'static>,
    about: About,
    /// How many times the file is to be shown, if it says.
    rounds: Option<u32>,
}

fn round<D>(decoder: image::ImageResult<D>) -> Result<Round, MediaError>
where
    D: ImageDecoder + AnimationDecoder<'static>,
{
    let mut decoder = decoder.map_err(|_decode| MediaError::Decode)?;
    Ok(About::read(&mut decoder)?.with(decoder))
}

/// A frame as it is drawn.
#[derive(Clone)]
pub struct Shown {
    /// Its pixels, blue first as GPUI takes them.
    pub bgra: RgbaImage,
    /// How many milliseconds the file says it lasts. How long it is shown is
    /// the core's to say (`frame_time`, AM-6).
    pub stated_ms: u32,
}

/// What a [`Film`] answers.
pub enum Answer {
    /// The frame that was asked for.
    Frame(Shown),
    /// The file has been shown as often as it asks to be: the last frame
    /// stays.
    Ended,
    /// The file holds nothing that can be decoded.
    Failed,
}

/// Which frame is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The one after the last.
    Next,
    /// The last one once more, for another size.
    Again,
}

/// What the file gives next.
enum Step {
    Frame,
    /// Its first frame once more, and all of them are kept.
    Kept,
    Ended,
    Failed,
}

/// `delay` in milliseconds, rounded up: a time just over the shortest the
/// browsers keep is not to be taken for it (AM-6).
fn milliseconds(delay: Delay) -> u32 {
    let (numer, denom) = delay.numer_denom_ms();
    numer.div_ceil(denom.max(1))
}
