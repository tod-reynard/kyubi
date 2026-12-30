// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Animated pictures that play
//! ([D752](../../../docs/architecture.md#decision-records)).
//!
//! Each has a confined process of its own for as long as it is open, which
//! is handed the file once and after that only asked for one frame of it at a
//! time. Nothing is decoded ahead, however many frames the file holds. What
//! the process says is believed as far as the core allows: how large the
//! pictures are decides `kyubi_core::animation::admitted`, how long a frame
//! lasts `frame_time`, and how many bytes a frame has follows from the size
//! kyubi asked for, which the answer does not repeat.
//!
//! A process that lies, ends or takes too long is not started again: the
//! frame it gave last stays.

use std::io::{self, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::time::Duration;

use image::RgbaImage;
use kyubi_core::animation::{admitted, cost, frame_time};
use kyubi_core::decoding::{Bound, MOST_LONGER_SIDE, Request, request};
use kyubi_platform::Confined;

pub use kyubi_media::animation::Which;

use crate::NotDecoded;
use crate::client::{Decoder, Fit, Process, Shared, Way, Work, lock};
use crate::log_events;
use crate::wire::{FilmOpened, FrameHead, FrameQuestion, read_pixels};

/// How long a file may take to be opened, from being handed over.
const TO_OPEN: Duration = Duration::from_secs(8);

/// How long one frame may take. The largest there is takes a fraction of a
/// second; what takes longer keeps others waiting.
const A_FRAME: Duration = Duration::from_secs(4);

/// How many frames are decoded at once in all of kyubi, and so how many
/// processor cores all that plays may take. Two, so that one file that is
/// slow on purpose does not stop the others.
const AT_ONCE: u32 = 2;

/// The frames that are being decoded.
static DECODING: (Mutex<u32>, Condvar) = (Mutex::new(0), Condvar::new());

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
    /// There is no such frame, and no other will come.
    Failed,
}

/// What a file proved to be.
#[derive(Debug)]
pub enum Opening {
    /// It moves, and hands out its frames.
    Plays(Player),
    /// It stands still.
    Still,
    /// Its pictures are larger than any that plays.
    TooLarge,
}

struct Ask {
    which: Which,
    size: (u32, u32),
    done: Box<dyn FnOnce(Answer) + Send>,
}

/// An animation that decodes a frame each time it is asked. Dropping it ends
/// its process at once, in the middle of a frame too.
pub struct Player {
    asks: mpsc::Sender<Ask>,
    size: (u32, u32),
    file: u64,
    _ends: Option<Ends>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Player {
    /// One of `size` pictures from a file of `file` bytes, whose frames
    /// what `begin` makes gives, on a thread of its own, until it says that no
    /// more come.
    fn new<F>(
        size: (u32, u32),
        file: u64,
        ends: Option<Ends>,
        begin: impl FnOnce() -> F + Send + 'static,
    ) -> io::Result<Self>
    where
        F: FnMut(Which, (u32, u32)) -> Answer,
    {
        let (asks, asked) = mpsc::channel::<Ask>();
        std::thread::Builder::new()
            .name("animation".to_owned())
            .spawn(move || {
                let mut frames = begin();
                while let Ok(ask) = asked.recv() {
                    let turn = Turn::take();
                    let answer = frames(ask.which, ask.size);
                    drop(turn);
                    let over = matches!(answer, Answer::Failed);
                    (ask.done)(answer);
                    if over {
                        return;
                    }
                }
            })?;
        Ok(Self {
            asks,
            size,
            file,
            _ends: ends,
        })
    }

    /// The width and height of its pictures.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The bytes it is counted at in its window's limit: its pictures as the
    /// core counts them (AM-7), and its file, which its process keeps in
    /// memory.
    #[must_use]
    pub fn holds(&self) -> u64 {
        cost(self.size.0, self.size.1).saturating_add(self.file)
    }

    /// Asks for a frame of `width` by `height` pixels, or its own size where
    /// that is smaller: nothing is scaled up here. `done` is called on the
    /// animation's own thread. It is dropped uncalled once no more frames
    /// come.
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

/// A place among the frames that are decoded at once, until it is dropped.
struct Turn;

impl Turn {
    fn take() -> Self {
        let (decoding, one_less) = &DECODING;
        let mut decoding = one_less
            .wait_while(lock(decoding), |decoding| *decoding >= AT_ONCE)
            .unwrap_or_else(PoisonError::into_inner);
        *decoding += 1;
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let (decoding, one_less) = &DECODING;
        let mut decoding = lock(decoding);
        *decoding = decoding.saturating_sub(1);
        drop(decoding);
        one_less.notify_one();
    }
}

/// Ends a process when it is dropped, whatever its thread waits for. The
/// watch does it: whoever drops this, a window that draws, need not wait
/// until the system has taken the process down.
struct Ends {
    says: mpsc::Sender<Say>,
    given_up: Arc<AtomicBool>,
}

impl Drop for Ends {
    fn drop(&mut self) {
        self.given_up.store(true, Ordering::Release);
        // A watch that is gone has ended it, or its thread has let go of it.
        drop(self.says.send(Say::GivenUp));
    }
}

/// What the watch over a process is told.
enum Say {
    /// A frame is asked for, and may take this long.
    Asked(Duration),
    /// It came.
    Came,
    /// Nobody wants another.
    GivenUp,
}

/// Ends the process of an animation whose frame takes too long, or that is
/// given up. One thread for all its frames.
struct Watch {
    says: mpsc::Sender<Say>,
    late: Arc<AtomicBool>,
}

impl Watch {
    fn over(confined: Arc<Mutex<Confined>>) -> io::Result<Self> {
        let (says, said) = mpsc::channel();
        let late = Arc::new(AtomicBool::new(false));
        let was_late = Arc::clone(&late);
        std::thread::Builder::new()
            .name("animation-watch".to_owned())
            .spawn(move || {
                while let Ok(say) = said.recv() {
                    let next = match say {
                        Say::Asked(limit) => said.recv_timeout(limit),
                        say => Ok(say),
                    };
                    match next {
                        Ok(Say::Asked(_) | Say::Came) => {}
                        Ok(Say::GivenUp) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            was_late.store(true, Ordering::Release);
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                lock(&confined).kill();
            })?;
        Ok(Self { says, late })
    }

    /// Runs `exchange`, which ends at the latest when `limit` is over.
    fn within<T>(
        &self,
        limit: Duration,
        exchange: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        // Nobody watches any more once the process was ended for being late.
        self.says
            .send(Say::Asked(limit))
            .map_err(|_ended| io::ErrorKind::TimedOut)?;
        let outcome = exchange();
        let _nobody_watches = self.says.send(Say::Came);
        outcome
    }

    fn was_late(&self) -> bool {
        self.late.load(Ordering::Acquire)
    }
}

/// A process with one animation, and the request it was handed over under.
struct Reel {
    process: Process,
    request: Request,
    watch: Watch,
    given_up: Arc<AtomicBool>,
}

impl Reel {
    fn frame(&mut self, which: Which, size: (u32, u32)) -> Answer {
        let Self {
            process,
            request,
            watch,
            ..
        } = self;
        let answer = watch.within(A_FRAME, || {
            let (width, height) = size;
            FrameQuestion {
                which,
                width,
                height,
            }
            .write(&mut process.input)?;
            Ok(match FrameHead::read(&mut process.output)? {
                FrameHead::Frame { stated_ms } => Answer::Frame(Shown {
                    bgra: read_pixels(
                        &mut process.output,
                        request.answer_bytes(width, height),
                        width,
                        height,
                    )?,
                    lasts: frame_time(stated_ms),
                }),
                FrameHead::Ended => Answer::Ended,
                FrameHead::Failed => Answer::Failed,
            })
        });
        answer.unwrap_or_else(|error| {
            // Its own player ended it.
            if !self.given_up.load(Ordering::Acquire) {
                ended(&error, self.watch.was_late());
            }
            Answer::Failed
        })
    }
}

/// Says that a process ended without its answer.
fn ended(error: &io::Error, late: bool) {
    let reason = if late {
        "took_too_long"
    } else if error.kind() == io::ErrorKind::InvalidData {
        "bad_answer"
    } else {
        "ended"
    };
    tracing::warn!(name: log_events::DECODER_ENDED, reason, again = false);
}

impl Decoder {
    /// Opens the file in `bytes` as one that plays. Blocks until it is known
    /// what it is.
    ///
    /// # Errors
    ///
    /// [`NotDecoded::Refused`] when it is no picture kyubi shows, and
    /// [`NotDecoded::Unavailable`] when no process starts, or the one that
    /// did gave no answer.
    pub fn film(&self, bytes: &[u8]) -> Result<Opening, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes(shared) => shared.film(bytes),
            #[cfg(feature = "in-process")]
            Way::InProcess => in_process(bytes),
            #[cfg(feature = "in-process")]
            Way::OtherVersion => Err(NotDecoded::Unavailable),
        }
    }
}

impl Shared {
    fn film(&self, bytes: &[u8]) -> Result<Opening, NotDecoded> {
        // Opening one is work like a picture's. Playing it takes no place.
        let _hand = self.hand();
        let Fit {
            permit,
            mut process,
        } = self.start(Work::Film).ok_or(NotDecoded::Unavailable)?;
        let len = bytes.len() as u64;
        let request =
            request(permit, Bound::Longer(MOST_LONGER_SIDE), len).ok_or(NotDecoded::Refused)?;
        let watch = Watch::over(Arc::clone(&process.confined))
            .map_err(|_no_thread| NotDecoded::Unavailable)?;
        let limit = self.program.limit.unwrap_or(TO_OPEN);
        let opened = watch.within(limit, || {
            process.input.write_all(&len.to_le_bytes())?;
            process.input.write_all(bytes)?;
            FilmOpened::read(&mut process.output)
        });
        let size = match opened {
            Ok(FilmOpened::Plays { width, height }) => (width, height),
            Ok(FilmOpened::Still) => return Ok(Opening::Still),
            Ok(FilmOpened::TooLarge) => return Ok(Opening::TooLarge),
            Ok(FilmOpened::Refused) => return Err(NotDecoded::Refused),
            Err(error) => {
                ended(&error, watch.was_late());
                return Err(NotDecoded::Unavailable);
            }
        };
        if request.answer_bytes(size.0, size.1).is_none() || !admitted(0, 0, size.0, size.1) {
            return Ok(Opening::TooLarge);
        }
        let given_up = Arc::new(AtomicBool::new(false));
        let ends = Ends {
            says: watch.says.clone(),
            given_up: Arc::clone(&given_up),
        };
        let mut reel = Reel {
            process,
            request,
            watch,
            given_up,
        };
        let player = Player::new(size, len, Some(ends), move || {
            move |which, size| reel.frame(which, size)
        });
        player
            .map(Opening::Plays)
            .map_err(|_no_thread| NotDecoded::Unavailable)
    }
}

/// The same in this process, for tests that are not about the decoding
/// process.
#[cfg(feature = "in-process")]
fn in_process(bytes: &[u8]) -> Result<Opening, NotDecoded> {
    use kyubi_media::MediaError;
    use kyubi_media::animation::Answer as Decoded;

    let bytes: Arc<[u8]> = bytes.into();
    let size = match crate::film(Arc::clone(&bytes)) {
        Ok(Some(film)) => film.size(),
        Ok(None) => return Ok(Opening::Still),
        Err(MediaError::Size) => return Ok(Opening::TooLarge),
        Err(_) => return Err(NotDecoded::Refused),
    };
    // A film may not move between threads, so its own thread opens another.
    let player = Player::new(size, bytes.len() as u64, None, move || {
        let mut film = crate::film(bytes).ok().flatten();
        move |which, size| match film.as_mut().map(|film| film.frame(which, size)) {
            Some(Decoded::Frame(shown)) => Answer::Frame(Shown {
                bgra: shown.bgra,
                lasts: frame_time(shown.stated_ms),
            }),
            Some(Decoded::Ended) => Answer::Ended,
            Some(Decoded::Failed) | None => Answer::Failed,
        }
    });
    player
        .map(Opening::Plays)
        .map_err(|_no_thread| NotDecoded::Unavailable)
}
