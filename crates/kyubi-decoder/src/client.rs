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

use image::RgbaImage;
#[cfg(feature = "in-process")]
use kyubi_core::decoding::drawing::MOST_DRAWING_BYTES;
use kyubi_core::decoding::drawing::request_drawing;
use kyubi_core::decoding::{
    DecodePermit, MOST_IN_HAND, NextStep, ProcessReport, Starts, Unanswered, Unfit,
    after_unanswered, request, request_again, started, wait_ms,
};
use kyubi_platform::{Confined, spawn_confined};

use crate::drawing::Drawing;
use crate::theme::Palette;
#[cfg(feature = "in-process")]
use crate::wire::Says;
use crate::wire::{Head, Hello, Kind, Question, Wanted, read_pixels};
use crate::{MEMORY, log_events};

/// How long a process may take from its start to its report.
const TO_REPORT: Duration = Duration::from_secs(10);

/// How long processes wait ready after the last question.
const READY_FOR: Duration = Duration::from_secs(20);

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotDecoded {
    /// The file is no picture kyubi shows: it was refused, or ended its
    /// process or kept it too long, a drawing once and any other twice.
    /// Asking again gives the same.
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
    /// Instead of [`Kind::limit`] and a drawing's own.
    limit: Option<Duration>,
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
    way: Way,
}

#[derive(Clone, Default)]
enum Way {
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
    pub fn picture(&self, kind: Kind, side: u32, bytes: &[u8]) -> Result<RgbaImage, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes(shared) => shared.picture(kind, side, bytes),
            #[cfg(feature = "in-process")]
            Way::InProcess => {
                in_this_process(Wanted::Picture(kind), side, bytes).map(|drawn| drawn.image)
            }
        }
    }

    /// The SVG in `bytes`, drawn with `side` pixels on its longer side (D931),
    /// and in the colours of `palette` where it asks for the reader's (D933).
    /// Blocks until it is there. A file that ends its process, or takes
    /// longer than the core gives it, is not tried again.
    ///
    /// # Errors
    ///
    /// [`NotDecoded`].
    pub fn drawing(
        &self,
        side: u32,
        palette: Palette,
        bytes: &[u8],
    ) -> Result<Drawing, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes(shared) => shared.drawing(side, palette, bytes),
            #[cfg(feature = "in-process")]
            Way::InProcess => in_this_process(Wanted::Drawing(palette), side, bytes),
        }
    }
}

/// What a decoding process would answer, without one.
#[cfg(feature = "in-process")]
#[expect(
    clippy::disallowed_methods,
    reason = "only tests that are not about the decoding process ask for it"
)]
fn in_this_process(wanted: Wanted, side: u32, bytes: &[u8]) -> Result<Drawing, NotDecoded> {
    match wanted {
        Wanted::Picture(kind) => crate::decode(kind, side, bytes).map(|image| Drawing {
            image,
            says: Says::default(),
        }),
        Wanted::Drawing(_) if bytes.len() as u64 > MOST_DRAWING_BYTES => None,
        Wanted::Drawing(palette) => crate::draw(side, &palette, bytes),
    }
    .ok_or(NotDecoded::Refused)
}

/// What came of a file that was handed over: its picture with what the process
/// said of the file, or why there is none.
type Answer = Result<Drawing, Unanswered>;

struct Shared {
    program: Program,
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
struct Hand<'a>(&'a Shared);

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
struct Fit {
    permit: DecodePermit,
    process: Process,
}

struct Process {
    /// Shared with the watch over how long it takes.
    confined: Arc<Mutex<Confined>>,
    input: PipeWriter,
    output: PipeReader,
}

impl Drop for Process {
    fn drop(&mut self) {
        lock(&self.confined).kill();
    }
}

impl Process {
    fn start(program: &Program) -> io::Result<Self> {
        let args: Vec<&OsStr> = program.args.iter().map(OsString::as_os_str).collect();
        let (confined, pipes) = spawn_confined(&program.path, &args, MEMORY)?;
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
    ) -> Result<RgbaImage, NotDecoded> {
        let _hand = self.hand();
        let len = bytes.len() as u64;
        let question = Question {
            wanted: Wanted::Picture(kind),
            side,
            bytes: len,
        };
        let limit = self.program.limit.unwrap_or_else(|| kind.limit());
        let mut again = None;
        loop {
            let Fit { permit, process } = self.fit()?;
            let request = match again.take() {
                Some(again) => request_again(permit, again),
                None => request(permit, kind.bound(side), len).ok_or(NotDecoded::Refused)?,
            };
            let fits = |width, height| request.answer_bytes(width, height);
            match hand_over(process, question, bytes, limit, fits, request.again())? {
                Ok(drawn) => return Ok(drawn.image),
                Err(why) => match after_unanswered(why, request) {
                    NextStep::AskAgain(asks) => again = Some(asks),
                    NextStep::GiveUp => return Err(NotDecoded::Refused),
                },
            }
        }
    }

    fn drawing(
        self: &Arc<Self>,
        side: u32,
        palette: Palette,
        bytes: &[u8],
    ) -> Result<Drawing, NotDecoded> {
        let _hand = self.hand();
        let len = bytes.len() as u64;
        let question = Question {
            wanted: Wanted::Drawing(palette),
            side,
            bytes: len,
        };
        let Fit { permit, process } = self.fit()?;
        let request = request_drawing(permit, side, len).ok_or(NotDecoded::Refused)?;
        let own = Duration::from_millis(request.limit_ms());
        let limit = self.program.limit.unwrap_or(own);
        let fits = |width, height| request.answer_bytes(width, height);
        // The core has no second request for a drawing (DS-4).
        hand_over(process, question, bytes, limit, fits, false)?.map_err(|_why| NotDecoded::Refused)
    }

    /// Waits until fewer files are handed over than may be at once.
    fn hand(&self) -> Hand<'_> {
        let mut in_hand = self
            .one_less
            .wait_while(lock(&self.in_hand), |in_hand| *in_hand >= MOST_IN_HAND)
            .unwrap_or_else(PoisonError::into_inner);
        *in_hand += 1;
        Hand(self)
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
            _ => self.start().ok_or(NotDecoded::Unavailable),
        }
    }

    /// Starts a process and has it judged, if it is time for one.
    fn start(&self) -> Option<Fit> {
        if wait_ms(lock(&self.state).starts, self.now_ms()) > 0 {
            return None;
        }
        let from = Instant::now();
        let mut new = Process::start(&self.program);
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

/// Hands the file to a process that has seen none, and gives what comes of
/// it. The process ends either way. `fits` is what the request says of an
/// answer's size, and `again` whether the file was asked for before.
fn hand_over(
    mut process: Process,
    question: Question,
    bytes: &[u8],
    limit: Duration,
    fits: impl Fn(u32, u32) -> Option<u64>,
    again: bool,
) -> Result<Answer, NotDecoded> {
    let exchange = |input: &mut PipeWriter, output: &mut PipeReader| {
        question.write(input)?;
        input.write_all(bytes)?;
        let Head { size, says } = Head::read(output)?;
        let Some((width, height)) = size else {
            return Ok(None);
        };
        let image = read_pixels(output, fits(width, height), width, height)?;
        Ok(Some(Drawing { image, says }))
    };
    // Kyubi's own lack of a thread or of memory says nothing of the file.
    let (answer, late) = process
        .within(limit, exchange)
        .map_err(|_no_watch| NotDecoded::Unavailable)?;
    let (why, reason) = match answer {
        Ok(Some(drawn)) => return Ok(Ok(drawn)),
        Ok(None) => (Unanswered::Refused, None),
        Err(e) if e.kind() == io::ErrorKind::OutOfMemory => {
            return Err(NotDecoded::Unavailable);
        }
        Err(_) if late => (Unanswered::TookTooLong, Some("took_too_long")),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => (Unanswered::Ended, Some("bad_answer")),
        Err(_) => (Unanswered::Ended, Some("ended")),
    };
    if let Some(reason) = reason {
        tracing::warn!(name: log_events::DECODER_ENDED, reason, again);
    }
    Ok(Err(why))
}

/// Keeps processes ready until nobody has asked for a while.
fn keep_ready(shared: &Weak<Shared>, taken: &mpsc::Receiver<()>) {
    while taken.recv_timeout(READY_FOR).is_ok() {
        while let Some(shared) = shared.upgrade() {
            if lock(&shared.state).ready.len() >= MOST_IN_HAND as usize {
                break;
            }
            let Some(fit) = shared.start() else { break };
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
