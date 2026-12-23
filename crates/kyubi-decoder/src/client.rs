// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's side of the decoding process: starting it, handing it files and
//! reading what it answers.
//!
//! One process serves a whole profile, on the threads of whoever asks: each
//! question blocks until its answer, so callers ask from a thread that may
//! wait. The process starts with the first question and ends with the last
//! [`Decoder`].
//!
//! What may happen is `kyubi_core::decoding`'s to say; this keeps the
//! process, its pipes and its permit together in one value, so that a permit
//! is never used for another process.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, PipeReader, PipeWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use image::RgbaImage;
use kyubi_core::decoding::{
    Again, DecodePermit, NextStep, ProcessReport, Request, Starts, Unanswered, Unfit,
    after_unanswered, may_hand_over, request, request_again, started, wait_ms,
};
use kyubi_platform::{Confined, spawn_confined};

use crate::wire::{Head, Hello, Kind, Question, read_pixels};
use crate::{MEMORY, log_events};

/// How long a process may take from its start to its report.
const TO_REPORT: Duration = Duration::from_secs(10);

/// How long a picture may take, from being handed over to its last pixel.
/// A photo of 50 megapixels takes one or two seconds.
const TO_ANSWER: Duration = Duration::from_secs(15);

/// A file's bytes, shared with the thread that writes them to the process.
type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotDecoded {
    /// The file is no picture kyubi shows: it was refused, or ended the
    /// process or kept it too long twice. Asking again gives the same.
    #[error("the file is no picture kyubi shows")]
    Refused,
    /// There is no decoding process now. Asking later may work.
    #[error("the decoding process is not running")]
    Unavailable,
}

/// The program a [`Decoder`] starts.
#[derive(Clone, Debug)]
pub struct Program {
    path: PathBuf,
    args: Vec<OsString>,
    to_answer: Duration,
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
            to_answer: TO_ANSWER,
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
    pub const fn with_limit(mut self, to_answer: Duration) -> Self {
        self.to_answer = to_answer;
        self
    }
}

/// Decodes received pictures in a confined process. Clones share it.
#[derive(Clone)]
pub struct Decoder {
    way: Way,
}

#[derive(Clone)]
enum Way {
    /// No picture is decoded.
    Absent,
    /// A process of this program.
    Process(Arc<Shared>),
    /// This process itself, in tests that are not about the process.
    #[cfg(feature = "in-process")]
    InProcess,
}

impl fmt::Debug for Decoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder").finish_non_exhaustive()
    }
}

impl Decoder {
    /// A decoder that starts `program` with its first question.
    #[must_use]
    pub fn new(program: Program) -> Self {
        Self {
            way: Way::Process(Arc::new(Shared {
                program,
                since: Instant::now(),
                hands: Mutex::default(),
                hands_changed: Condvar::new(),
                state: Mutex::new(State {
                    starts: Starts::none(),
                    live: None,
                    next_id: 0,
                }),
            })),
        }
    }

    /// A decoder without a program: every answer is
    /// [`NotDecoded::Unavailable`].
    #[must_use]
    pub const fn absent() -> Self {
        Self { way: Way::Absent }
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
    pub fn picture(
        &self,
        kind: Kind,
        side: u32,
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<RgbaImage, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Process(shared) => shared.picture(kind, side, &(Arc::new(bytes) as Bytes)),
            #[cfg(feature = "in-process")]
            Way::InProcess => crate::decode(kind, side, bytes.as_ref()).ok_or(NotDecoded::Refused),
        }
    }
}

struct Shared {
    program: Program,
    since: Instant,
    hands: Mutex<Hands>,
    hands_changed: Condvar,
    state: Mutex<State>,
}

/// What is handed over at the moment.
#[derive(Default)]
struct Hands {
    held: u32,
    /// Whether what is held is a second try.
    again: bool,
    /// How many second tries wait for the others to finish. First ones let
    /// them go before.
    again_waiting: u32,
}

/// One place among what is handed over, until it is dropped.
struct Hand<'a> {
    shared: &'a Shared,
    again: bool,
}

impl Drop for Hand<'_> {
    fn drop(&mut self) {
        let mut hands = lock(&self.shared.hands);
        hands.held = hands.held.saturating_sub(1);
        if self.again {
            hands.again = false;
        }
        drop(hands);
        self.shared.hands_changed.notify_all();
    }
}

struct State {
    starts: Starts,
    live: Option<Live>,
    next_id: u64,
}

/// A process that may be handed files, and all that belongs to it.
struct Live {
    permit: DecodePermit,
    link: Arc<Link>,
    to_write: mpsc::Sender<(Question, Bytes)>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.link.end(None);
    }
}

/// What a file's question comes to, with the question where it has no
/// answer.
type Answer = Result<RgbaImage, (Unanswered, Request)>;

struct Waiting {
    request: Request,
    done: mpsc::Sender<Answer>,
}

/// What the thread that reads a process's answers shares with those who ask.
struct Link {
    process: Mutex<Confined>,
    waiting: Mutex<InHand>,
}

#[derive(Default)]
struct InHand {
    ended: bool,
    by_id: HashMap<u64, Waiting>,
}

impl Link {
    /// Ends the process and tells everyone who waits for it. `why` is
    /// logged, for an end nobody wanted.
    fn end(&self, why: Option<&'static str>) {
        lock(&self.process).kill();
        let mut waiting = lock(&self.waiting);
        if waiting.ended {
            return;
        }
        waiting.ended = true;
        let left = std::mem::take(&mut waiting.by_id);
        drop(waiting);
        if let Some(reason) = why {
            tracing::warn!(
                name: log_events::DECODER_ENDED,
                reason,
                in_hand = left.len(),
            );
        }
        for (_, waiting) in left {
            let _gone = waiting.done.send(Err((Unanswered::Ended, waiting.request)));
        }
    }

    fn has_ended(&self) -> bool {
        lock(&self.waiting).ended
    }

    /// Takes in one answer.
    fn take_one(&self, from: &mut PipeReader) -> io::Result<()> {
        let head = Head::read(from)?;
        // An answer nobody waits for is a lie: a question leaves only with
        // its answer or with the process.
        let Waiting { request, done } = lock(&self.waiting)
            .by_id
            .remove(&head.id)
            .ok_or(io::ErrorKind::InvalidData)?;
        let Some((width, height)) = head.size else {
            let _gone = done.send(Err((Unanswered::Refused, request)));
            return Ok(());
        };
        match read_pixels(from, &request, width, height) {
            Ok(image) => {
                let _gone = done.send(Ok(image));
                Ok(())
            }
            Err(e) => {
                let _gone = done.send(Err((Unanswered::Ended, request)));
                Err(e)
            }
        }
    }
}

impl Shared {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn picture(&self, kind: Kind, side: u32, bytes: &Bytes) -> Result<RgbaImage, NotDecoded> {
        let mut again = None;
        loop {
            let _hand = self.hand(again.is_some());
            match self.ask(kind, side, bytes, again.take())? {
                Ok(image) => return Ok(image),
                Err((why, request)) => match after_unanswered(why, request) {
                    NextStep::AskAgain(asks) => again = Some(asks),
                    NextStep::GiveUp => return Err(NotDecoded::Refused),
                },
            }
        }
    }

    /// Waits until a file may be handed over.
    fn hand(&self, again: bool) -> Hand<'_> {
        let mut hands = lock(&self.hands);
        if again {
            hands.again_waiting += 1;
        }
        while !may_hand_over(hands.held, hands.again, again) || (!again && hands.again_waiting > 0)
        {
            hands = self
                .hands_changed
                .wait(hands)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if again {
            hands.again_waiting -= 1;
            hands.again = true;
        }
        hands.held += 1;
        Hand {
            shared: self,
            again,
        }
    }

    /// Hands a file over and waits for what comes of it.
    fn ask(
        &self,
        kind: Kind,
        side: u32,
        bytes: &Bytes,
        again: Option<Again>,
    ) -> Result<Answer, NotDecoded> {
        let (done, answer) = mpsc::channel();
        let len = bytes.as_ref().as_ref().len() as u64;
        let link = {
            // Whoever asks while a process starts waits for it here.
            let mut state = lock(&self.state);
            let live = self.live(&mut state)?;
            let request = match again {
                Some(again) => request_again(&live.permit, again),
                None => request(&live.permit, kind.bound(side), len).ok_or(NotDecoded::Refused)?,
            };
            let id = state.next_id;
            state.next_id += 1;
            let live = state.live.as_ref().ok_or(NotDecoded::Unavailable)?;
            {
                let mut waiting = lock(&live.link.waiting);
                if waiting.ended {
                    // It ended since `live` looked. The file was not to
                    // blame, but counting it as handed over only costs its
                    // second try.
                    return Ok(Err((Unanswered::Ended, request)));
                }
                waiting.by_id.insert(id, Waiting { request, done });
            }
            let question = Question {
                id,
                kind,
                side,
                bytes: len,
            };
            // Where the writer has ended, so has the process, and the link
            // tells.
            let _ended = live.to_write.send((question, Arc::clone(bytes)));
            Arc::clone(&live.link)
        };
        if let Ok(answer) = answer.recv_timeout(self.program.to_answer) {
            return Ok(answer);
        }
        link.end(Some("took_too_long"));
        // Told by now, or as soon as the reader finds its pipe closed.
        match answer.recv() {
            Ok(Err((Unanswered::Ended, request))) => Ok(Err((Unanswered::TookTooLong, request))),
            Ok(answer) => Ok(answer),
            Err(_) => Err(NotDecoded::Unavailable),
        }
    }

    /// The process that runs, or a new one if it is time for one.
    fn live<'a>(&self, state: &'a mut State) -> Result<&'a Live, NotDecoded> {
        if state.live.as_ref().is_some_and(|l| l.link.has_ended()) {
            state.live = None;
        }
        if state.live.is_none() {
            if wait_ms(state.starts, self.now_ms()) > 0 {
                return Err(NotDecoded::Unavailable);
            }
            let from = Instant::now();
            let new = New::start(&self.program);
            let report = new.as_ref().ok().and_then(New::report);
            let (starts, permit) = started(state.starts, report, self.now_ms());
            state.starts = starts;
            match (new, permit) {
                (Ok(new), Ok(permit)) => {
                    let took_ms = u64::try_from(from.elapsed().as_millis()).unwrap_or(u64::MAX);
                    tracing::info!(name: log_events::DECODER_STARTED, took_ms);
                    state.live = Some(new.live(permit));
                }
                (new, permit) => {
                    let reason = match (&new, permit) {
                        (Err(_), _) => "not_started",
                        (_, Err(Unfit::OtherProtocol)) => "other_protocol",
                        (_, Err(Unfit::NotConfined)) => "not_confined",
                        (_, Err(Unfit::NoReport) | Ok(_)) => "no_report",
                    };
                    if let Ok(new) = new {
                        new.link.end(None);
                    }
                    tracing::error!(
                        name: log_events::DECODER_START_FAILED,
                        reason,
                        failures = starts.failures(),
                    );
                }
            }
        }
        state.live.as_ref().ok_or(NotDecoded::Unavailable)
    }
}

/// A process that has started and was judged by nobody yet.
struct New {
    link: Arc<Link>,
    hello: mpsc::Receiver<Hello>,
    to_write: mpsc::Sender<(Question, Bytes)>,
}

impl New {
    fn start(program: &Program) -> io::Result<Self> {
        let args: Vec<&OsStr> = program.args.iter().map(OsString::as_os_str).collect();
        let (process, pipes) = spawn_confined(Path::new(&program.path), &args, MEMORY)?;
        let link = Arc::new(Link {
            process: Mutex::new(process),
            waiting: Mutex::default(),
        });
        let (say, hello) = mpsc::channel();
        let (to_write, questions) = mpsc::channel();
        let reads = Arc::clone(&link);
        let output = pipes.output;
        std::thread::Builder::new()
            .name("decoder-answers".to_owned())
            .spawn(move || read_answers(&reads, output, &say))
            .and_then(|_detached| {
                std::thread::Builder::new()
                    .name("decoder-files".to_owned())
                    .spawn(move || write_files(pipes.input, &questions))
            })
            .inspect_err(|_| link.end(None))?;
        Ok(Self {
            link,
            hello,
            to_write,
        })
    }

    /// What it says of itself, once it does.
    fn report(&self) -> Option<ProcessReport> {
        self.hello.recv_timeout(TO_REPORT).ok().map(Hello::report)
    }

    fn live(self, permit: DecodePermit) -> Live {
        Live {
            permit,
            link: self.link,
            to_write: self.to_write,
        }
    }
}

/// Reads what the process writes until it ends or lies, and ends it then.
fn read_answers(link: &Link, mut output: PipeReader, hello: &mpsc::Sender<Hello>) {
    let Ok(says) = Hello::read(&mut output) else {
        // Nobody waits but the starter, who sees the sender dropped.
        link.end(None);
        return;
    };
    let _gone = hello.send(says);
    let end = loop {
        if let Err(e) = link.take_one(&mut output) {
            break e;
        }
    };
    link.end(Some(match end.kind() {
        io::ErrorKind::InvalidData => "bad_answer",
        _ => "ended",
    }));
}

/// Writes the files to the process until it or its [`Live`] ends.
fn write_files(mut input: PipeWriter, questions: &mpsc::Receiver<(Question, Bytes)>) {
    while let Ok((question, bytes)) = questions.recv() {
        let sent = question
            .write(&mut input)
            .and_then(|()| input.write_all(bytes.as_ref().as_ref()));
        if sent.is_err() {
            return;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
