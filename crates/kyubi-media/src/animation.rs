// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Animated GIF, WebP and APNG files, decoded a frame at a time
//! ([D751](../../../docs/architecture.md#decision-records)).
//!
//! The file is a stranger's, and it says how many frames there are, how
//! large and how fast. So nothing here runs ahead: a [`Player`] decodes a
//! frame when it is asked for one and then waits, however many the file
//! holds. Each player has a thread of its own, since a decoder keeps its
//! place in the file and may not move between threads; all of them take
//! turns at decoding ([`TURN`]), so together they use one processor core at
//! most. The core says how large a picture may be and how long a frame
//! lasts (`kyubi_core::animation`, AM-6 and AM-7).
//!
//! Every frame comes out whole: `image` lays the part a frame changes over
//! the ones before it. It is then shrunk to the size it is drawn at, so that
//! the GPU does not have to (D143).

use std::io::Cursor;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::{LoopCount, Orientation};
use image::{AnimationDecoder, Delay, DynamicImage, Frames, ImageDecoder, RgbaImage};
use kyubi_core::animation::{admitted, cost, frame_time};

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

/// Whoever decodes a frame holds this, so one frame is decoded at a time in
/// the whole process.
static TURN: Mutex<()> = Mutex::new(());

/// Whether the file in `bytes` holds more than one picture, by its headers.
#[must_use]
pub fn moves(bytes: &[u8]) -> bool {
    animated(sniff(bytes).mime, bytes)
}

/// A file that holds more than one picture, opened and not yet decoded.
pub struct Animation {
    bytes: Arc<[u8]>,
    format: ImageFormat,
    size: (u32, u32),
}

impl Animation {
    /// Opens `bytes`: `None` for an image that stands still. Only the headers
    /// are read, and of a GIF where its pictures lie.
    ///
    /// # Errors
    ///
    /// [`MediaError::Decode`] when the bytes are no image kyubi decodes
    /// itself, and [`MediaError::Size`] when the core admits no animation
    /// this large, even alone.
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
        }))
    }

    /// The width and height of its pictures, turned as the file says.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Starts a thread that decodes its frames as they are asked for.
    ///
    /// # Errors
    ///
    /// [`MediaError::Decode`] when the system starts no thread.
    pub fn play(self) -> Result<Player, MediaError> {
        let size = self.size;
        let file = u64::try_from(self.bytes.len()).unwrap_or(u64::MAX);
        let (asks, asked) = channel();
        std::thread::Builder::new()
            .name("animation".to_owned())
            .spawn(move || Reel::new(self).run(&asked))
            .map_err(|_thread| MediaError::Decode)?;
        Ok(Player { asks, size, file })
    }

    /// A decoder at the file's first frame.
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
}

impl std::fmt::Debug for Animation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Animation")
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
pub struct Shown {
    /// Its pixels, blue first as GPUI takes them.
    pub bgra: RgbaImage,
    /// How many milliseconds it is shown (AM-6).
    pub lasts: u32,
}

/// What a [`Player`] answers.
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

struct Ask {
    which: Which,
    size: (u32, u32),
    done: Box<dyn FnOnce(Answer) + Send>,
}

/// An animation that decodes a frame each time it is asked. Dropping it ends
/// its thread and frees what it holds, after the frame at hand.
pub struct Player {
    asks: Sender<Ask>,
    size: (u32, u32),
    file: u64,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Player {
    /// The width and height of its pictures.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The bytes it is counted at in its window's limit: its pictures as the
    /// core counts them (AM-7), and its file, which it keeps in memory.
    #[must_use]
    pub fn holds(&self) -> u64 {
        cost(self.size.0, self.size.1).saturating_add(self.file)
    }

    /// Asks for a frame of `width` by `height` pixels, or its own size where
    /// that is smaller: nothing is scaled up here. `done` is called on the
    /// animation's own thread. It is dropped uncalled if that thread is gone.
    pub fn ask(
        &self,
        which: Which,
        (width, height): (u32, u32),
        done: impl FnOnce(Answer) + Send + 'static,
    ) {
        let size = (
            width.clamp(1, self.size.0.max(1)),
            height.clamp(1, self.size.1.max(1)),
        );
        let ask = Ask {
            which,
            size,
            done: Box::new(done),
        };
        // A thread that is gone drops the ask, and `done` with it.
        drop(self.asks.send(ask));
    }
}

/// The state of an animation's thread.
struct Reel {
    file: Animation,
    round: Option<Round>,
    /// The rounds that were begun.
    begun: u32,
    /// The frames shown of the round at hand.
    shown: u32,
    /// The last frame, at its own size and in the file's own colours, and
    /// how long it lasts.
    last: Option<(RgbaImage, u32)>,
}

/// What the file gives next.
enum Step {
    Frame,
    Ended,
    Failed,
}

impl Reel {
    const fn new(file: Animation) -> Self {
        Self {
            file,
            round: None,
            begun: 0,
            shown: 0,
            last: None,
        }
    }

    fn run(mut self, asked: &Receiver<Ask>) {
        while let Ok(ask) = asked.recv() {
            // A decoder that panicked left nothing in the lock to be wrong.
            let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = self.answer(ask.which, ask.size);
            drop(turn);
            (ask.done)(answer);
        }
    }

    fn answer(&mut self, which: Which, size: (u32, u32)) -> Answer {
        let step = match which {
            Which::Again if self.last.is_some() => Step::Frame,
            Which::Again | Which::Next => self.step(),
        };
        match step {
            Step::Frame => self.drawn(size).map_or(Answer::Failed, Answer::Frame),
            Step::Ended => Answer::Ended,
            Step::Failed => Answer::Failed,
        }
    }

    /// Moves to the next frame, over the file's end to its start at most
    /// once. A frame that cannot be decoded ends its round, so that a file cut
    /// short goes round with what it has.
    fn step(&mut self) -> Step {
        for _ in 0..2 {
            if self.round.is_none() {
                let Ok(round) = self.file.reel() else {
                    return Step::Failed;
                };
                self.round = Some(round);
                self.begun = self.begun.saturating_add(1);
                self.shown = 0;
            }
            let Some(round) = self.round.as_mut() else {
                return Step::Failed;
            };
            if let Some(Ok(frame)) = round.frames.next() {
                let lasts = frame_time(milliseconds(frame.delay()));
                self.last = Some((frame.into_buffer(), lasts));
                self.shown = self.shown.saturating_add(1);
                return Step::Frame;
            }
            match self.shown {
                0 => return Step::Failed,
                // One frame is no movement, however often it is shown.
                1 => return Step::Ended,
                _ => {}
            }
            if round.rounds.is_some_and(|rounds| self.begun >= rounds) {
                return Step::Ended;
            }
            self.round = None;
        }
        Step::Failed
    }

    /// The last frame, turned, in sRGB and of `size` pixels.
    fn drawn(&self, (width, height): (u32, u32)) -> Option<Shown> {
        let (pixels, lasts) = self.last.as_ref()?;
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
            lasts: *lasts,
        })
    }
}

/// `delay` in milliseconds, rounded up: a time just over the shortest the
/// browsers keep is not to be taken for it (AM-6).
fn milliseconds(delay: Delay) -> u32 {
    let (numer, denom) = delay.numer_denom_ms();
    numer.div_ceil(denom.max(1))
}
