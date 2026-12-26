// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's side of the process that plays a file: starting it, asking it for
//! one thing after another, and handing it the bytes it needs for that.
//!
//! A question blocks until its answer, so each file is played from a thread
//! of its own. What may be asked, believed and handed over is
//! `kyubi_core::playing`'s to say.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::decoding::{Starts, Unfit, started, wait_ms};
use kyubi_core::playing::{Asked, Heard, Playing, Step};
use kyubi_decoder::process::Process;

use crate::wire::{About, Ask, CHANNELS, Reply, Size};
use crate::{ALLOWANCE, log_events};

/// How long the process may work on one answer, without the time it waits for
/// bytes of its file. The next picture after a jump can take a while: all from
/// the last whole one are decoded.
const TO_ANSWER: Duration = Duration::from_secs(10);

/// Why a file doesn't play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotPlayed {
    /// The file holds nothing kyubi plays, or it ended its process, or kept
    /// it too long.
    #[error("the file can't be played")]
    Refused,
    /// No process starts now. Asking later may work.
    #[error("no process starts to play it")]
    Unavailable,
}

/// The bytes of a file.
pub trait Bytes: Send {
    /// The bytes from `at`, at most `most` of them, once they are there. Their
    /// number is `kyubi_core::playing::share`'s to say.
    fn give(&mut self, at: u64, most: u32) -> Given;
}

/// What a file gave.
#[derive(Debug)]
pub enum Given {
    /// These, never none.
    Bytes(Vec<u8>),
    /// It ends before.
    NoMore,
    /// Nothing, since nobody waits for them any more.
    Interrupted,
}

/// The next of a file that plays.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// A picture.
    Picture(Picture),
    /// A sound.
    Sound(Sound),
    /// There is no more.
    End,
    /// It stopped, since its bytes gave [`Given::Interrupted`].
    Interrupted,
}

/// One picture of a video.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// When it is shown, in microseconds from the start.
    pub at: i64,
    /// Its size, never more than asked for.
    pub size: Size,
    /// Blue, green, red and one byte more for each pixel, row after row.
    pub pixels: Vec<u8>,
}

/// A piece of sound.
#[derive(Clone, PartialEq)]
pub struct Sound {
    /// When it is heard, in microseconds from the start.
    pub at: i64,
    /// Left and right, [`crate::wire::RATE`] times a second. Each is a number
    /// from -1 to 1.
    pub samples: Vec<f32>,
}

// What was seen or heard is the user's: neither says more than how much.
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sound").finish_non_exhaustive()
    }
}

/// Where a jump went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jumped {
    /// There: what comes next is from there.
    There,
    /// Nowhere: the file can't go there, and goes on from where it was.
    Nowhere,
    /// It stopped, since its bytes gave [`Given::Interrupted`]. Where it is
    /// now is unknown until the next jump.
    Interrupted,
}

/// Starts `kyubi-player`, once for each file. Clones share how long to wait
/// after it did not start.
#[derive(Clone, Debug)]
pub struct Players {
    program: PathBuf,
    args: Vec<OsString>,
    to_answer: Duration,
    since: Instant,
    starts: Arc<Mutex<Starts>>,
}

impl Players {
    /// `kyubi-player` in the directory of kyubi's own executable, where it is
    /// installed. Nothing else is looked at: no `PATH`, no setting.
    ///
    /// # Errors
    ///
    /// When the directory of the executable is unknown.
    pub fn beside_executable() -> io::Result<Self> {
        let own = std::env::current_exe()?;
        let name = format!("kyubi-player{}", std::env::consts::EXE_SUFFIX);
        Ok(Self::at(own.with_file_name(name)))
    }

    /// The program at `path`.
    #[must_use]
    pub fn at(path: PathBuf) -> Self {
        Self {
            program: path,
            args: Vec::new(),
            to_answer: TO_ANSWER,
            since: Instant::now(),
            starts: Arc::new(Mutex::new(Starts::none())),
        }
    }

    /// The same with one more argument, for a test's stand-in.
    #[must_use]
    pub fn with_arg(mut self, arg: &str) -> Self {
        self.args.push(arg.into());
        self
    }

    /// The same with another limit on how long an answer may take, for a test
    /// that waits for it.
    #[must_use]
    pub const fn with_limit(mut self, limit: Duration) -> Self {
        self.to_answer = limit;
        self
    }

    /// Opens a file in a new process. `size` is its length in bytes as far as
    /// anybody said. A wrong one stops no file, but without the right one an
    /// MP4 can't start before the whole file is there: FFmpeg looks for more
    /// behind its pictures.
    ///
    /// # Errors
    ///
    /// [`NotPlayed`].
    pub fn open(
        &self,
        bytes: Box<dyn Bytes>,
        size: Option<u64>,
    ) -> Result<(Player, About), NotPlayed> {
        let (process, talk) = self.start().ok_or(NotPlayed::Unavailable)?;
        // Kyubi's own lack of a thread says nothing of the file.
        let watch =
            Watch::over(&process, self.to_answer).map_err(|_none| NotPlayed::Unavailable)?;
        let mut player = Player {
            process,
            talk,
            bytes,
            watch,
        };
        match player.ask(Asked::Open, Ask::Open { size })? {
            Answer::Opened(about) => Ok((player, about)),
            _ => Err(NotPlayed::Refused),
        }
    }

    /// Starts a process and has it judged, if it is time for one.
    fn start(&self) -> Option<(Process, Playing)> {
        let now = || u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX);
        if wait_ms(*lock(&self.starts), now()) > 0 {
            return None;
        }
        let from = Instant::now();
        let args: Vec<&OsStr> = self.args.iter().map(OsString::as_os_str).collect();
        let mut new = Process::start(&self.program, &args, ALLOWANCE.memory);
        let report = new.as_mut().ok().and_then(Process::report);
        let (permit, failures) = {
            let mut starts = lock(&self.starts);
            let (counted, permit) = started(*starts, report, now());
            *starts = counted;
            (permit, starts.failures())
        };
        let reason = match (new, permit) {
            (Ok(process), Ok(permit)) => {
                let took_ms = u64::try_from(from.elapsed().as_millis()).unwrap_or(u64::MAX);
                tracing::debug!(name: log_events::PLAYER_STARTED, took_ms);
                return Some((process, Playing::new(permit)));
            }
            (Err(_), _) => "not_started",
            (_, Err(Unfit::OtherProtocol)) => "other_protocol",
            (_, Err(Unfit::NotConfined)) => "not_confined",
            (_, Err(Unfit::NoReport)) => "no_report",
        };
        tracing::error!(name: log_events::PLAYER_START_FAILED, reason, failures);
        None
    }
}

/// One file that is open, in a process of its own. Dropping it ends the
/// process.
pub struct Player {
    process: Process,
    talk: Playing,
    bytes: Box<dyn Bytes>,
    watch: Watch,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}

/// A whole answer.
enum Answer {
    Opened(About),
    Refused,
    There,
    Next(Next),
}

impl Player {
    /// The next picture, no larger than `fit`, or the next sound.
    ///
    /// # Errors
    ///
    /// [`NotPlayed::Refused`] once the process is gone. Nothing more comes of
    /// this one.
    pub fn next(&mut self, fit: Size) -> Result<Next, NotPlayed> {
        let asked = Asked::Next {
            width: fit.width,
            height: fit.height,
        };
        match self.ask(asked, Ask::Next { fit })? {
            Answer::Next(next) => Ok(next),
            _ => Err(NotPlayed::Refused),
        }
    }

    /// Goes on at `at`, in microseconds from the start.
    ///
    /// # Errors
    ///
    /// As [`Player::next`].
    pub fn seek(&mut self, at: u64) -> Result<Jumped, NotPlayed> {
        match self.ask(Asked::Seek, Ask::Seek { at })? {
            Answer::There => Ok(Jumped::There),
            Answer::Next(Next::Interrupted) => Ok(Jumped::Interrupted),
            _ => Ok(Jumped::Nowhere),
        }
    }

    /// Asks one question and gives the answer.
    fn ask(&mut self, asked: Asked, ask: Ask) -> Result<Answer, NotPlayed> {
        if !self.talk.ask(asked) {
            return Err(NotPlayed::Refused);
        }
        let answer = self.exchange(ask);
        let late = self.watch.rest();
        answer.map_err(|e| {
            let reason = if late {
                "took_too_long"
            } else if e.kind() == io::ErrorKind::InvalidData {
                "bad_answer"
            } else {
                "ended"
            };
            tracing::warn!(name: log_events::PLAYER_ENDED, reason);
            self.watch.end();
            NotPlayed::Refused
        })
    }

    /// Sends the question, hands over the bytes that are needed for it, and
    /// reads the answer.
    fn exchange(&mut self, ask: Ask) -> io::Result<Answer> {
        self.watch.start();
        ask.write(&mut self.process.input)?;
        loop {
            let reply = Reply::read(&mut self.process.output)?;
            match self.talk.heard(heard(reply)) {
                Step::Wrong => return Err(io::ErrorKind::InvalidData.into()),
                Step::Give { most } => {
                    let Reply::Need { at, .. } = reply else {
                        return Err(io::ErrorKind::InvalidData.into());
                    };
                    self.give(at, most)?;
                }
                Step::Done { follows } => {
                    let body = self.follows(follows)?;
                    return Ok(match reply {
                        Reply::Opened(about) => Answer::Opened(about),
                        Reply::Picture { at, size } => Answer::Next(Next::Picture(Picture {
                            at,
                            size,
                            pixels: body,
                        })),
                        Reply::Sound { at, .. } => Answer::Next(Next::Sound(Sound {
                            at,
                            samples: samples(&body),
                        })),
                        Reply::End => Answer::Next(Next::End),
                        Reply::Interrupted => Answer::Next(Next::Interrupted),
                        Reply::There => Answer::There,
                        Reply::Refused | Reply::Need { .. } => Answer::Refused,
                    });
                }
            }
        }
    }

    /// Hands over bytes of the file. Waiting for them is not the process's
    /// time.
    fn give(&mut self, at: u64, most: u32) -> io::Result<()> {
        self.watch.pause();
        let given = self.bytes.give(at, most);
        self.watch.go_on();
        let input = &mut self.process.input;
        match given {
            Given::Bytes(bytes) => {
                let len = u32::try_from(bytes.len())
                    .ok()
                    .filter(|len| (1..=most).contains(len))
                    .ok_or(io::ErrorKind::InvalidInput)?;
                Ask::Bytes { len }.write(input)?;
                input.write_all(&bytes)
            }
            Given::NoMore => Ask::NoMore.write(input),
            Given::Interrupted if self.talk.interrupt() => Ask::Interrupt.write(input),
            // Nobody waits for the file to open: its process ends.
            Given::Interrupted => Err(io::ErrorKind::Interrupted.into()),
        }
    }

    /// What follows an answer, as much as the core said.
    fn follows(&mut self, len: u64) -> io::Result<Vec<u8>> {
        let whole = usize::try_from(len).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
        let mut body = Vec::new();
        body.try_reserve_exact(whole)
            .map_err(|_none| io::ErrorKind::OutOfMemory)?;
        (&mut self.process.output)
            .take(len)
            .read_to_end(&mut body)?;
        if body.len() == whole {
            Ok(body)
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }
}

/// The core's form of what the process sent.
const fn heard(reply: Reply) -> Heard {
    match reply {
        Reply::Need { len, .. } => Heard::Need { len },
        Reply::Opened(_) => Heard::Opened,
        Reply::Refused => Heard::Refused,
        Reply::Picture { size, .. } => Heard::Picture {
            width: size.width,
            height: size.height,
        },
        Reply::Sound { frames, .. } => Heard::Sound { frames },
        Reply::End => Heard::End,
        Reply::There => Heard::There,
        Reply::Interrupted => Heard::Interrupted,
    }
}

/// The samples in `bytes`, each a number a speaker takes: what is none
/// becomes silence, and what is too loud as loud as it goes.
fn samples(bytes: &[u8]) -> Vec<f32> {
    const { assert!(CHANNELS == 2) };
    let samples = bytes.as_chunks::<4>().0.iter();
    samples
        .map(|&sample| f32::from_le_bytes(sample))
        .map(|sample| {
            if sample.is_nan() {
                0.0
            } else {
                sample.clamp(-1.0, 1.0)
            }
        })
        .collect()
}

/// Ends a process that works too long on one answer. One thread watches for
/// as long as the file is open.
struct Watch {
    shared: Arc<(Mutex<Watched>, Condvar)>,
    limit: Duration,
}

/// What a [`Watch`] knows.
#[derive(Default)]
struct Watched {
    /// When the process must have answered, while it works.
    until: Option<Instant>,
    /// When the watch looks again by itself, if it does.
    wakes: Option<Instant>,
    /// What was left of its time when it began to wait for bytes.
    left: Duration,
    /// Whether it was ended for taking too long.
    late: bool,
    /// Whether the process is to be ended, and the watch with it.
    over: bool,
}

impl Watch {
    fn over(process: &Process, limit: Duration) -> io::Result<Self> {
        let shared = Arc::new((Mutex::new(Watched::default()), Condvar::new()));
        let (watched, kill) = (Arc::clone(&shared), process.killer());
        std::thread::Builder::new()
            .name("player-watch".to_owned())
            .spawn(move || {
                let (state, changed) = &*watched;
                let mut state = lock(state);
                while !state.over {
                    let now = Instant::now();
                    state.wakes = state.until;
                    state = match state.until {
                        Some(until) if until <= now => {
                            state.late = true;
                            state.over = true;
                            state
                        }
                        Some(until) => changed
                            .wait_timeout(state, until - now)
                            .map_or_else(|e| e.into_inner().0, |(state, _)| state),
                        None => changed.wait(state).unwrap_or_else(PoisonError::into_inner),
                    };
                }
                drop(state);
                kill();
            })?;
        Ok(Self { shared, limit })
    }

    /// The process works from now on. The watch looks again only when its
    /// time is up earlier than it thought, so that a picture costs no wake.
    fn work(&self, left: Duration) {
        let (state, changed) = &*self.shared;
        let mut state = lock(state);
        let until = Instant::now() + left;
        state.until = Some(until);
        let too_late = state.wakes.is_none_or(|wakes| wakes > until);
        drop(state);
        if too_late {
            changed.notify_one();
        }
    }

    fn start(&self) {
        self.work(self.limit);
    }

    /// The process waits.
    fn pause(&self) {
        let mut state = lock(&self.shared.0);
        state.left = state.until.map_or(Duration::ZERO, |until| {
            until.saturating_duration_since(Instant::now())
        });
        state.until = None;
    }

    fn go_on(&self) {
        let left = lock(&self.shared.0).left;
        self.work(left);
    }

    /// The process has answered, or is gone. Says whether it took too long.
    fn rest(&self) -> bool {
        let mut state = lock(&self.shared.0);
        state.until = None;
        state.late
    }

    /// Ends the process.
    fn end(&self) {
        lock(&self.shared.0).over = true;
        self.shared.1.notify_one();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.end();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
