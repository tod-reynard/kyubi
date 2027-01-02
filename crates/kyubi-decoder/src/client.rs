// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's side of the decoding process: starting it, handing it a file and
//! reading what it answers.
//!
//! Every file gets a process of its own, which ends with its answer, so
//! nothing a file leaves behind is there for the next one. Starting one
//! takes a moment, so a few wait ready, confined and judged, for as long as
//! the [`Tuning`] says.
//!
//! A question blocks until its answer, so callers ask from a thread that may
//! wait. What may happen is `kyubi_core::decoding`'s to say. A process and
//! its permit are one value here, and the core spends the permit on one
//! file.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, PipeReader, PipeWriter, Write as _};
use std::panic::catch_unwind;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

#[cfg(feature = "in-process")]
use image::RgbaImage;
use kyubi_core::decoding::drawing::request_drawing;
use kyubi_core::decoding::{
    DecodePermit, MOST_IN_HAND, NextStep, Request, Starts, Unanswered, Unfit, after_unanswered,
    request, request_again, started, wait_ms,
};
use kyubi_core::media_limits::MediaLimits;

use crate::drawing::Drawing;
use crate::process::Process;
use crate::theme::Palette;
use crate::wire::{Head, Kind, Question, Wanted, read_file, read_pixels};
use crate::{Decoded, FILM, FILM_MEMORY, MEMORY, log_events};

/// How many processes work and how many wait ready, which the user may set
/// (D1201).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// As many files are decoded at once, of all kinds and over all accounts.
    /// 0 counts as 1.
    pub at_once: u32,
    /// As many processes of each program wait for a file.
    pub ready: u32,
    /// How long they wait after the last question; for ever without it.
    pub ready_for: Option<Duration>,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            at_once: MOST_IN_HAND,
            ready: MOST_IN_HAND,
            ready_for: None,
        }
    }
}

/// Why there is no picture, or no font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotDecoded {
    /// The file is no picture kyubi shows, or no font it can clean: it was
    /// refused, or ended its process or kept it too long, a drawing once and
    /// any other twice. Asking again gives the same.
    #[error("the file is not one kyubi can show or use")]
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
    pub(crate) limit: Option<Duration>,
    /// How much memory a process of it may take, in bytes, but for one that
    /// plays an animation.
    memory: u64,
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
            memory: MEMORY,
        }
    }

    /// The same whose processes may take `memory` bytes.
    #[must_use]
    pub const fn with_memory(mut self, memory: u64) -> Self {
        self.memory = memory;
        self
    }

    /// The same with one more argument.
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
    Processes {
        own: Arc<Shared>,
        /// Those of the one for HEIC and AVIF pictures.
        stills: Option<Arc<Shared>>,
    },
    /// This process itself, in tests that are not about the processes.
    #[cfg(feature = "in-process")]
    InProcess(Stills),
    /// A program of another version, in tests of what is said of one.
    #[cfg(feature = "in-process")]
    OtherVersion,
}

/// What stands in for the program that decodes HEIC and AVIF, in a test.
#[cfg(feature = "in-process")]
pub type Stills = fn(&[u8]) -> Option<RgbaImage>;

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
            way: Way::Processes {
                own: Shared::of(program, Arc::default()),
                stills: None,
            },
        }
    }

    /// The same, which hands HEIC and AVIF pictures to `program` (D856).
    /// As many files as before are decoded at once, of both kinds together.
    /// One without a program stays without.
    #[must_use]
    pub fn with_stills(self, program: Program) -> Self {
        let Way::Processes { own, .. } = &self.way else {
            return self;
        };
        let stills = Some(Shared::of(program, Arc::clone(&own.hands)));
        let own = Arc::clone(own);
        Self {
            way: Way::Processes { own, stills },
        }
    }

    /// Works as `tuning` says from now on, and has processes ready for the
    /// first picture before anyone asks for it. Those for HEIC and AVIF, which
    /// many people never get, are kept only once there was one.
    pub fn tune(&self, tuning: Tuning) {
        if let Way::Processes { own, stills } = &self.way {
            own.hands.tune(tuning);
            own.keep_ready(&mut lock(&own.state));
            if let Some(stills) = stills {
                let mut state = lock(&stills.state);
                if state.keeper.is_some() {
                    stills.keep_ready(&mut state);
                }
            }
        }
    }

    /// As many files are decoded at once, at least one.
    #[must_use]
    pub fn at_once(&self) -> u32 {
        match &self.way {
            Way::Processes { own, .. } => lock(&own.hands.places).tuning.at_once,
            Way::Absent => MOST_IN_HAND,
            #[cfg(feature = "in-process")]
            Way::InProcess(_) | Way::OtherVersion => MOST_IN_HAND,
        }
    }

    /// How many processes wait for a file at the moment.
    #[must_use]
    pub fn waiting(&self) -> usize {
        match &self.way {
            Way::Processes { own, stills } => {
                let programs = std::iter::once(own).chain(stills);
                programs.map(|shared| lock(&shared.state).ready.len()).sum()
            }
            Way::Absent => 0,
            #[cfg(feature = "in-process")]
            Way::InProcess(_) | Way::OtherVersion => 0,
        }
    }

    /// Whether it decodes HEIC and AVIF pictures.
    #[must_use]
    pub const fn has_stills(&self) -> bool {
        matches!(
            self.way,
            Way::Processes {
                stills: Some(_),
                ..
            }
        )
    }

    /// Decodes in this process, for tests that are not about the decoding
    /// process. No program kyubi ships has the feature.
    #[cfg(feature = "in-process")]
    #[must_use]
    pub const fn in_process() -> Self {
        Self::in_process_with(|_| None)
    }

    /// The same with `stills` for a HEIC or AVIF file.
    #[cfg(feature = "in-process")]
    #[must_use]
    pub const fn in_process_with(stills: Stills) -> Self {
        Self {
            way: Way::InProcess(stills),
        }
    }

    /// As one whose program was replaced by another version of it, for tests
    /// of what is said then.
    #[cfg(feature = "in-process")]
    #[must_use]
    pub const fn of_another_version() -> Self {
        Self {
            way: Way::OtherVersion,
        }
    }

    /// Whether the program is of another version than this kyubi, as after
    /// an update that replaced both files while kyubi ran (D1130): nothing
    /// is decoded then until kyubi is started again. Known once a process
    /// has started, and until one fits again.
    #[must_use]
    pub fn is_of_another_version(&self) -> bool {
        match &self.way {
            Way::Absent => false,
            Way::Processes { own, stills } => {
                let mut programs = std::iter::once(own).chain(stills);
                programs.any(|shared| lock(&shared.state).other_version)
            }
            #[cfg(feature = "in-process")]
            Way::InProcess(_) => false,
            #[cfg(feature = "in-process")]
            Way::OtherVersion => true,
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
            Way::Processes { own, stills } => {
                let still = kyubi_media::is_decoded_apart(kyubi_media::sniff(bytes).mime);
                let shared = stills.as_ref().filter(|_| still).unwrap_or(own);
                shared.answer(Wanted::Picture(kind, side), bytes, picture)
            }
            #[cfg(feature = "in-process")]
            Way::InProcess(stills) => picture_here(*stills, kind, side, bytes),
            #[cfg(feature = "in-process")]
            Way::OtherVersion => Err(NotDecoded::Unavailable),
        }
    }

    /// The SVG in `bytes`, drawn with `side` pixels on its longer side (D931),
    /// and in the colours of `palette` where it asks for the reader's (D933).
    /// Blocks until it is there. A file that ends its process, or takes
    /// longer than `limits` give it, is not tried again.
    ///
    /// # Errors
    ///
    /// [`NotDecoded`].
    pub fn drawing(
        &self,
        side: u32,
        palette: Palette,
        limits: &MediaLimits,
        bytes: &[u8],
    ) -> Result<Drawing, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes { own, .. } => own.drawing(side, palette, limits, bytes),
            #[cfg(feature = "in-process")]
            Way::InProcess(_) => drawing_here(side, &palette, limits, bytes),
            #[cfg(feature = "in-process")]
            Way::OtherVersion => Err(NotDecoded::Unavailable),
        }
    }

    /// The font in `file`, which a theme brings, as the system may read it:
    /// cleaned, and called [`kyubi_fonts::family`] of `number` (D1005).
    /// Blocks until it is there. Not for a file that somebody sent.
    ///
    /// A font can take over the process that cleans it, so what comes back
    /// is looked at here again.
    ///
    /// # Errors
    ///
    /// [`NotDecoded`].
    pub fn font(&self, file: &[u8], number: u32) -> Result<Vec<u8>, NotDecoded> {
        match &self.way {
            Way::Absent => Err(NotDecoded::Unavailable),
            Way::Processes { own, .. } => {
                own.answer(Wanted::Font(number), file, |output, request, head| {
                    font(output, request, head, number)
                })
            }
            #[cfg(feature = "in-process")]
            Way::InProcess(_) => crate::clean_font(file, number).ok_or(NotDecoded::Refused),
            #[cfg(feature = "in-process")]
            Way::OtherVersion => Err(NotDecoded::Unavailable),
        }
    }
}

/// Reads the picture that `head` announces, or none where the file was
/// refused.
fn picture(output: &mut PipeReader, request: &Request, head: Head) -> io::Result<Option<Decoded>> {
    match head {
        Head::Picture {
            width,
            height,
            moves,
        } => {
            let fits = request.answer_bytes(width, height);
            let image = read_pixels(output, fits, width, height)?;
            Ok(Some(Decoded { image, moves }))
        }
        Head::Refused => Ok(None),
        Head::Drawing(..) | Head::File(_) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Reads the font that `head` announces, or none where the file was refused,
/// by the process or by kyubi's own look at what came back.
fn font(
    output: &mut PipeReader,
    request: &Request,
    head: Head,
    number: u32,
) -> io::Result<Option<Vec<u8>>> {
    match head {
        Head::File(length) => {
            let font = read_file(output, request, length)?;
            // What reads it is safe Rust, which a crafted answer may still
            // bring to a panic.
            let clean = catch_unwind(|| kyubi_fonts::is_clean(&font, number)).unwrap_or(false);
            Ok(clean.then_some(font))
        }
        Head::Refused => Ok(None),
        Head::Picture { .. } | Head::Drawing(..) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The picture a decoding process would give, without one.
#[cfg(feature = "in-process")]
#[expect(
    clippy::disallowed_methods,
    reason = "only tests that are not about the decoding process ask for it"
)]
fn picture_here(
    stills: Stills,
    kind: Kind,
    side: u32,
    bytes: &[u8],
) -> Result<Decoded, NotDecoded> {
    let decoded = if kyubi_media::is_decoded_apart(kyubi_media::sniff(bytes).mime) {
        let image = stills(bytes).and_then(|pixels| crate::sized(kind, side, pixels, 1, None));
        image.map(|image| Decoded {
            image,
            moves: false,
        })
    } else {
        crate::decode(kind, side, bytes)
    };
    decoded.ok_or(NotDecoded::Refused)
}

/// The drawing a decoding process would give, without one.
#[cfg(feature = "in-process")]
#[expect(
    clippy::disallowed_methods,
    reason = "only tests that are not about the decoding process ask for it"
)]
fn drawing_here(
    side: u32,
    palette: &Palette,
    limits: &MediaLimits,
    bytes: &[u8],
) -> Result<Drawing, NotDecoded> {
    if bytes.len() as u64 > limits.svg_bytes() {
        return Err(NotDecoded::Refused);
    }
    crate::draw(side, palette, bytes).ok_or(NotDecoded::Refused)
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
    hands: Arc<Hands>,
    state: Mutex<State>,
}

struct State {
    starts: Starts,
    /// Processes that wait for a file.
    ready: Vec<Fit>,
    /// The thread that keeps them ready, while there is one. It is woken
    /// only under the lock of this.
    keeper: Option<mpsc::Sender<()>>,
    /// Whether the last process that reported was of another version.
    other_version: bool,
}

/// The files that are handed over, to all programs of a [`Decoder`].
#[derive(Default)]
struct Hands {
    places: Mutex<Places>,
    /// There is one file less, or a place more.
    one_less: Condvar,
}

#[derive(Default)]
struct Places {
    /// How many files there are at the moment.
    in_hand: u32,
    tuning: Tuning,
}

impl Hands {
    /// Waits until fewer files are handed over than may be at once.
    fn hand(&self) -> Hand<'_> {
        let mut places = self
            .one_less
            .wait_while(lock(&self.places), |places| {
                places.in_hand >= places.tuning.at_once
            })
            .unwrap_or_else(PoisonError::into_inner);
        places.in_hand += 1;
        Hand(self)
    }

    fn tune(&self, tuning: Tuning) {
        let at_once = tuning.at_once.max(1);
        lock(&self.places).tuning = Tuning { at_once, ..tuning };
        self.one_less.notify_all();
    }
}

/// One place among what is handed over, until it is dropped.
pub(crate) struct Hand<'a>(&'a Hands);

impl Drop for Hand<'_> {
    fn drop(&mut self) {
        let mut places = lock(&self.0.places);
        places.in_hand = places.in_hand.saturating_sub(1);
        drop(places);
        self.0.one_less.notify_one();
    }
}

/// A process that may be handed one file, with the permit for it. Dropping
/// it ends the process.
pub(crate) struct Fit {
    pub(crate) permit: DecodePermit,
    pub(crate) process: Process,
}

impl Shared {
    fn of(program: Program, hands: Arc<Hands>) -> Arc<Self> {
        Arc::new(Self {
            program,
            since: Instant::now(),
            hands,
            state: Mutex::new(State {
                starts: Starts::none(),
                ready: Vec::new(),
                keeper: None,
                other_version: false,
            }),
        })
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// What `read` makes of a process's answer to `wanted` of the file
    /// `bytes`, where that is a picture or a font.
    fn answer<T>(
        self: &Arc<Self>,
        wanted: Wanted,
        bytes: &[u8],
        read: impl Fn(&mut PipeReader, &Request, Head) -> io::Result<Option<T>>,
    ) -> Result<T, NotDecoded> {
        let _hand = self.hand();
        let len = bytes.len() as u64;
        let (bound, usual) = wanted
            .bound()
            .zip(wanted.limit())
            .ok_or(NotDecoded::Refused)?;
        let question = Question { wanted, bytes: len };
        let limit = self.program.limit.unwrap_or(usual);
        let mut again = None;
        loop {
            let Fit { permit, process } = self.fit()?;
            let request = match again.take() {
                Some(again) => request_again(permit, again),
                None => request(permit, bound, len).ok_or(NotDecoded::Refused)?,
            };
            let read = |output: &mut PipeReader, head| read(output, &request, head);
            match hand_over(process, question, bytes, limit, read, request.again())? {
                Ok(answer) => return Ok(answer),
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
        limits: &MediaLimits,
        bytes: &[u8],
    ) -> Result<Drawing, NotDecoded> {
        let _hand = self.hand();
        let len = bytes.len() as u64;
        let question = Question {
            wanted: Wanted::Drawing(side, palette),
            bytes: len,
        };
        let Fit { permit, process } = self.fit()?;
        let request = request_drawing(permit, side, len, limits).ok_or(NotDecoded::Refused)?;
        let own = Duration::from_millis(request.limit_ms());
        let limit = self.program.limit.unwrap_or(own);
        let read = |output: &mut PipeReader, head| match head {
            Head::Drawing(width, height, says) => {
                let fits = request.answer_bytes(width, height);
                let image = read_pixels(output, fits, width, height)?;
                Ok(Some(Drawing { image, says }))
            }
            Head::Refused => Ok(None),
            Head::Picture { .. } | Head::File(_) => Err(io::ErrorKind::InvalidData.into()),
        };
        // The core has no second request for a drawing (DS-4).
        hand_over(process, question, bytes, limit, read, false)?.map_err(|_why| NotDecoded::Refused)
    }

    /// Waits until fewer files are handed over than may be at once.
    pub(crate) fn hand(&self) -> Hand<'_> {
        self.hands.hand()
    }

    /// A process that waits ready, or a new one. Others are made ready for
    /// the pictures that follow.
    fn fit(self: &Arc<Self>) -> Result<Fit, NotDecoded> {
        let ready = {
            let mut state = lock(&self.state);
            // One that ended while it waited has not had the file, and may
            // have waited for days.
            let ready = std::iter::from_fn(|| state.ready.pop()).find(|fit| fit.process.runs());
            self.keep_ready(&mut state);
            ready
        };
        ready
            .or_else(|| self.start(Work::Picture))
            .ok_or(NotDecoded::Unavailable)
    }

    /// Starts a process and has it judged, if it is time for one.
    pub(crate) fn start(&self, work: Work) -> Option<Fit> {
        if wait_ms(lock(&self.state).starts, self.now_ms()) > 0 {
            return None;
        }
        let from = Instant::now();
        let mut args: Vec<&OsStr> = self.program.args.iter().map(OsString::as_os_str).collect();
        let memory = match work {
            Work::Picture => self.program.memory,
            Work::Film => {
                args.push(FILM.as_ref());
                FILM_MEMORY
            }
        };
        let mut new = Process::start(&self.program.path, &args, memory);
        let report = new.as_mut().ok().and_then(Process::report);
        let (permit, failures) = {
            let mut state = lock(&self.state);
            let (starts, permit) = started(state.starts, report, self.now_ms());
            state.starts = starts;
            match &permit {
                Ok(_) => state.other_version = false,
                Err(Unfit::OtherProtocol) => state.other_version = true,
                Err(Unfit::NotConfined | Unfit::NoReport) => {}
            }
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

    fn tuning(&self) -> Tuning {
        lock(&self.hands.places).tuning
    }

    /// Starts as many processes as are to wait for a file, or ends those that
    /// are too many.
    fn make_ready(&self) {
        loop {
            let wanted = self.tuning().ready as usize;
            let mut state = lock(&self.state);
            if state.ready.len() >= wanted {
                let too_many = state.ready.split_off(wanted);
                drop(state);
                drop(too_many);
                return;
            }
            drop(state);
            let Some(fit) = self.start(Work::Picture) else {
                return;
            };
            lock(&self.state).ready.push(fit);
        }
    }

    /// Tells the thread that keeps processes ready that one was taken, or
    /// that there may be more or fewer, and starts it if there is none.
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
/// it: `read` makes that of the answer, or nothing where the file was refused.
/// The process ends either way. `again` is whether the file was asked for
/// before.
fn hand_over<T>(
    mut process: Process,
    question: Question,
    bytes: &[u8],
    limit: Duration,
    read: impl FnOnce(&mut PipeReader, Head) -> io::Result<Option<T>>,
    again: bool,
) -> Result<Result<T, Unanswered>, NotDecoded> {
    let exchange = |input: &mut PipeWriter, output: &mut PipeReader| {
        question.write(input)?;
        input.write_all(bytes)?;
        let head = Head::read(output)?;
        read(output, head)
    };
    // Kyubi's own lack of a thread or of memory says nothing of the file.
    let (answer, late) = process
        .within(limit, exchange)
        .map_err(|_no_watch| NotDecoded::Unavailable)?;
    let (why, reason) = match answer {
        Ok(Some(answer)) => return Ok(Ok(answer)),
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

/// Keeps processes ready until nobody has asked for as long as the tuning
/// says, or the [`Decoder`] is gone.
fn keep_ready(shared: &Weak<Shared>, woken: &mpsc::Receiver<()>) {
    // Whoever started the thread has woken it already.
    while let Some(ready_for) = shared.upgrade().map(|shared| shared.tuning().ready_for) {
        let late = match ready_for {
            Some(limit) => woken.recv_timeout(limit).is_err(),
            None => woken.recv().is_err(),
        };
        let Some(shared) = shared.upgrade() else {
            return;
        };
        if late {
            let mut state = lock(&shared.state);
            if woken.try_recv().is_err() {
                state.keeper = None;
                let idle = std::mem::take(&mut state.ready);
                drop(state);
                drop(idle);
                return;
            }
        }
        shared.make_ready();
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::{Arc, Decoder, PathBuf, Program, Way};

    /// Files for the two programs share the places: at 2 GiB a process, no
    /// more of them work at once than of one.
    #[test]
    fn both_programs_share_the_places() {
        let program = Program::at(PathBuf::from("no-such-program"));
        let decoder = Decoder::new(program.clone()).with_stills(program);
        let Way::Processes { own, stills } = decoder.way else {
            panic!("it has programs");
        };
        let stills = stills.expect("it has one for them");
        assert!(Arc::ptr_eq(&own.hands, &stills.hands));
    }
}
