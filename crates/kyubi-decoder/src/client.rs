// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's side of the decoding process: starting it, handing it a file and
//! reading what it answers.
//!
//! Every file gets a process of its own, which ends with its answer, so
//! nothing a file leaves behind is there for the next one. Starting one
//! takes a moment, so while pictures are being shown a few wait ready,
//! confined and judged; a [`Decoder`] nobody asks for a while has none.
//!
//! A question blocks until its answer, so callers ask from a thread that may
//! wait. What may happen is `kyubi_core::decoding`'s to say. A process and
//! its permit are one value here, and the core spends the permit on one
//! file.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, PipeReader, PipeWriter, Write as _};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

use kyubi_core::decoding::{
    Again, DecodePermit, MOST_IN_HAND, NextStep, ProcessReport, Request, Starts, Unanswered, Unfit,
    after_unanswered, request, request_again, started, wait_ms,
};
use kyubi_platform::{Confined, spawn_confined};

use crate::wire::{Head, Hello, Kind, Question, read_pixels};
use crate::{Decoded, FILM, FILM_MEMORY, MEMORY, log_events};

/// How long a process may take from its start to its report.
const TO_REPORT: Duration = Duration::from_secs(10);

/// How long processes wait ready after the last question.
const READY_FOR: Duration = Duration::from_secs(20);

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotDecoded {
    /// The file is no picture kyubi shows: it was refused, or ended its
    /// process or kept it too long twice. Asking again gives the same.
    #[error("the file is no picture kyubi shows")]
    Refused,
    /// No decoding process starts now. Asking later may work.
    #[error("no decoding process starts")]
    Unavailable,
}

/// The program a [`Decoder`] starts.
#[derive(Clone, Debug)]
pub struct Program {
    path: PathBuf,
    args: Vec<OsString>,
    /// Instead of [`Kind::limit`].
    pub(crate) limit: Option<Duration>,
}

impl Program {
    /// `kyubi-decoder` in the directory of kyubi's own executable, where it
    /// is installed. Nothing else is looked at: no `PATH`, no setting.
    ///
    /// # Errors
    ///
    /// When the directory of the executable is unknown.
    pub fn beside_executable() -> io::Result<Self> {
        let own = std::env::current_exe()?;
        let name = format!("kyubi-decoder{}", std::env::consts::EXE_SUFFIX);
        Ok(Self::at(own.with_file_name(name)))
    }

    /// The program at `path`.
    #[must_use]
    pub const fn at(path: PathBuf) -> Self {
        Self {
            path,
            args: Vec::new(),
            limit: None,
        }
    }

    /// The same with one more argument, for a test's stand-in.
    #[must_use]
    pub fn with_arg(mut self, arg: &str) -> Self {
        self.args.push(arg.into());
        self
    }

    /// The same with another limit on how long a picture may take, for a
    /// test that waits for it.
    #[must_use]
    pub const fn with_limit(mut self, limit: Duration) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Decodes received pictures, each in a confined process of its own. Clones
/// share the limit on how many are decoded at once.
#[derive(Clone, Default)]
pub struct Decoder {
    pub(crate) way: Way,
}

#[derive(Clone, Default)]
pub(crate) enum Way {
    /// No picture is decoded.
    #[default]
    Absent,
    /// Processes of a program.
    Processes(Arc<Shared>),
    /// This process itself, in tests that are not about the processes.
    #[cfg(feature = "in-process")]
    InProcess,
}

impl fmt::Debug for Decoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder").finish_non_exhaustive()
    }
}

impl Decoder {
    /// A decoder that starts `program` once it is asked for a picture. The
    /// default one has no program, and every answer of it is
    /// [`NotDecoded::Unavailable`].
    #[must_use]
    pub fn new(program: Program) -> Self {
        Self {
            way: Way::Processes(Arc::new(Shared {
                program,
                since: Instant::now(),
                in_hand: Mutex::new(0),
                one_less: Condvar::new(),
                state: Mutex::new(State {
                    starts: Starts::none(),
                    ready: Vec::new(),
                    keeper: None,
                }),
            })),
        }
    }

    /// Decodes in this process, for tests that are not about the decoding
    /// process. No program kyubi ships has the feature.
    #[cfg(feature = "in-process")]
    #[must_use]
    pub const fn in_process() -> Self {
        Self {
            way: Way::InProcess,
        }
    }

    /// The picture in `bytes`, no larger than `kind` allows at `side`.
    /// Blocks until it is there.
    ///
    /// # Errors
    ///
    /// [`NotDecoded`].
    pub fn picture(&self, kind: Kind, side: u32, bytes: &[u8]) -> Result<Decoded, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes(shared) => shared.picture(kind, side, bytes),
            #[cfg(feature = "in-process")]
            Way::InProcess => crate::decode(kind, side, bytes).ok_or(NotDecoded::Refused),
        }
    }
}

/// What a process is started for.
#[derive(Clone, Copy)]
pub(crate) enum Work {
    /// One picture.
    Picture,
    /// An animation, for as long as it plays.
    Film,
}

pub(crate) struct Shared {
    pub(crate) program: Program,
    since: Instant,
    /// How many files are handed over at the moment.
    in_hand: Mutex<u32>,
    one_less: Condvar,
    state: Mutex<State>,
}

struct State {
    starts: Starts,
    /// Processes that wait for a file.
    ready: Vec<Fit>,
    /// The thread that keeps them ready, while there is one.
    keeper: Option<mpsc::Sender<()>>,
}

/// One place among what is handed over, until it is dropped.
pub(crate) struct Hand<'a>(&'a Shared);

impl Drop for Hand<'_> {
    fn drop(&mut self) {
        let mut in_hand = lock(&self.0.in_hand);
        *in_hand = in_hand.saturating_sub(1);
        drop(in_hand);
        self.0.one_less.notify_one();
    }
}

/// A process that may be handed one file, with the permit for it. Dropping
/// it ends the process.
pub(crate) struct Fit {
    pub(crate) permit: DecodePermit,
    pub(crate) process: Process,
}

pub(crate) struct Process {
    /// Shared with the watch over how long it takes.
    pub(crate) confined: Arc<Mutex<Confined>>,
    pub(crate) input: PipeWriter,
    pub(crate) output: PipeReader,
}

impl Drop for Process {
    fn drop(&mut self) {
        lock(&self.confined).kill();
    }
}

impl Process {
    fn start(program: &Program, work: Work) -> io::Result<Self> {
        let mut args: Vec<&OsStr> = program.args.iter().map(OsString::as_os_str).collect();
        let memory = match work {
            Work::Picture => MEMORY,
            Work::Film => {
                args.push(FILM.as_ref());
                FILM_MEMORY
            }
        };
        let (confined, pipes) = spawn_confined(&program.path, &args, memory)?;
        Ok(Self {
            confined: Arc::new(Mutex::new(confined)),
            input: pipes.input,
            output: pipes.output,
        })
    }

    /// Runs `exchange` over the pipes, which ends at the latest when `limit`
    /// is over: the process is ended then, and both pipes with it. Says also
    /// whether it was.
    ///
    /// # Errors
    ///
    /// When nothing could watch the time, and nothing was exchanged.
    fn within<T>(
        &mut self,
        limit: Duration,
        exchange: impl FnOnce(&mut PipeWriter, &mut PipeReader) -> io::Result<T>,
    ) -> io::Result<(io::Result<T>, bool)> {
        let (done, watched) = mpsc::channel::<()>();
        let confined = Arc::clone(&self.confined);
        let watch = std::thread::Builder::new()
            .name("decoder-watch".to_owned())
            .spawn(move || {
                let late = watched.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout);
                if late {
                    lock(&confined).kill();
                }
                late
            })?;
        let outcome = exchange(&mut self.input, &mut self.output);
        drop(done);
        Ok((outcome, watch.join().unwrap_or(false)))
    }

    /// What it says of itself, if it does in time.
    fn report(&mut self) -> Option<ProcessReport> {
        self.within(TO_REPORT, |_, output| Hello::read(output))
            .ok()?
            .0
            .ok()
            .map(Hello::report)
    }
}

impl Shared {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn picture(
        self: &Arc<Self>,
        kind: Kind,
        side: u32,
        bytes: &[u8],
    ) -> Result<Decoded, NotDecoded> {
        let _hand = self.hand();
        let mut again = None;
        loop {
            match self.ask(kind, side, bytes, again.take())? {
                Ok(image) => return Ok(image),
                Err((why, request)) => match after_unanswered(why, request) {
                    NextStep::AskAgain(asks) => again = Some(asks),
                    NextStep::GiveUp => return Err(NotDecoded::Refused),
                },
            }
        }
    }

    /// Waits until fewer files are handed over than may be at once.
    pub(crate) fn hand(&self) -> Hand<'_> {
        let mut in_hand = self
            .one_less
            .wait_while(lock(&self.in_hand), |in_hand| *in_hand >= MOST_IN_HAND)
            .unwrap_or_else(PoisonError::into_inner);
        *in_hand += 1;
        Hand(self)
    }

    /// Hands the file to a process that has seen none, and gives what comes
    /// of it. The process ends either way.
    fn ask(
        self: &Arc<Self>,
        kind: Kind,
        side: u32,
        bytes: &[u8],
        again: Option<Again>,
    ) -> Result<Result<Decoded, (Unanswered, Request)>, NotDecoded> {
        let Fit {
            permit,
            mut process,
        } = self.fit()?;
        let len = bytes.len() as u64;
        let request = match again {
            Some(again) => request_again(permit, again),
            None => request(permit, kind.bound(side), len).ok_or(NotDecoded::Refused)?,
        };
        let question = Question {
            kind,
            side,
            bytes: len,
        };
        let exchange = |input: &mut PipeWriter, output: &mut PipeReader| {
            question.write(input)?;
            input.write_all(bytes)?;
            match Head::read(output)? {
                Head::Picture {
                    width,
                    height,
                    moves,
                } => {
                    let image = read_pixels(output, &request, width, height)?;
                    Ok(Some(Decoded { image, moves }))
                }
                Head::Refused => Ok(None),
            }
        };
        // Kyubi's own lack of a thread or of memory says nothing of the
        // file.
        let (answer, late) = process
            .within(self.program.limit.unwrap_or_else(|| kind.limit()), exchange)
            .map_err(|_no_watch| NotDecoded::Unavailable)?;
        let (why, reason) = match answer {
            Ok(Some(decoded)) => return Ok(Ok(decoded)),
            Ok(None) => (Unanswered::Refused, None),
            Err(e) if e.kind() == io::ErrorKind::OutOfMemory => {
                return Err(NotDecoded::Unavailable);
            }
            Err(_) if late => (Unanswered::TookTooLong, Some("took_too_long")),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                (Unanswered::Ended, Some("bad_answer"))
            }
            Err(_) => (Unanswered::Ended, Some("ended")),
        };
        if let Some(reason) = reason {
            tracing::warn!(name: log_events::DECODER_ENDED, reason, again = request.again());
        }
        Ok(Err((why, request)))
    }

    /// A process that waits ready, or a new one. Others are made ready for
    /// the pictures that follow.
    fn fit(self: &Arc<Self>) -> Result<Fit, NotDecoded> {
        let ready = {
            let mut state = lock(&self.state);
            let ready = state.ready.pop();
            self.keep_ready(&mut state);
            ready
        };
        match ready {
            // One that ended while it waited has not had the file.
            Some(fit) if lock(&fit.process.confined).runs() => Ok(fit),
            _ => self.start(Work::Picture).ok_or(NotDecoded::Unavailable),
        }
    }

    /// Starts a process and has it judged, if it is time for one.
    pub(crate) fn start(&self, work: Work) -> Option<Fit> {
        if wait_ms(lock(&self.state).starts, self.now_ms()) > 0 {
            return None;
        }
        let from = Instant::now();
        let mut new = Process::start(&self.program, work);
        let report = new.as_mut().ok().and_then(Process::report);
        let (permit, failures) = {
            let mut state = lock(&self.state);
            let (starts, permit) = started(state.starts, report, self.now_ms());
            state.starts = starts;
            (permit, starts.failures())
        };
        let reason = match (new, permit) {
            (Ok(process), Ok(permit)) => {
                let took_ms = u64::try_from(from.elapsed().as_millis()).unwrap_or(u64::MAX);
                tracing::debug!(name: log_events::DECODER_STARTED, took_ms);
                return Some(Fit { permit, process });
            }
            (Err(_), _) => "not_started",
            (_, Err(Unfit::OtherProtocol)) => "other_protocol",
            (_, Err(Unfit::NotConfined)) => "not_confined",
            (_, Err(Unfit::NoReport)) => "no_report",
        };
        tracing::error!(name: log_events::DECODER_START_FAILED, reason, failures);
        None
    }

    /// Tells the thread that keeps processes ready that one was taken, and
    /// starts it if there is none.
    fn keep_ready(self: &Arc<Self>, state: &mut State) {
        if state.keeper.as_ref().is_some_and(|k| k.send(()).is_ok()) {
            return;
        }
        let (taken, wakes) = mpsc::channel();
        let shared = Arc::downgrade(self);
        // Without the thread every picture waits for its own process.
        state.keeper = std::thread::Builder::new()
            .name("decoder-ready".to_owned())
            .spawn(move || keep_ready(&shared, &wakes))
            .ok()
            .and_then(|_detached| taken.send(()).ok().map(|()| taken));
    }
}

/// Keeps processes ready until nobody has asked for a while.
fn keep_ready(shared: &Weak<Shared>, taken: &mpsc::Receiver<()>) {
    while taken.recv_timeout(READY_FOR).is_ok() {
        while let Some(shared) = shared.upgrade() {
            if lock(&shared.state).ready.len() >= MOST_IN_HAND as usize {
                break;
            }
            let Some(fit) = shared.start(Work::Picture) else {
                break;
            };
            lock(&shared.state).ready.push(fit);
        }
    }
    if let Some(shared) = shared.upgrade() {
        let mut state = lock(&shared.state);
        state.keeper = None;
        let idle = std::mem::take(&mut state.ready);
        drop(state);
        drop(idle);
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
