// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The recorder of freezes and panics (D1160;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#reports-of-freezes-and-crashes)).
//!
//! - **The clock**, a thread, asks the window's thread a question about once a
//!   second: a number down a channel that a task of GPUI's answers. What a
//!   silence means is the core's answer (`kyubi_core::freeze`, FZ-1 to FZ-4).
//!   It takes no lock that the window's thread could hold.
//! - **The writer**, another thread, has the file: it names the functions,
//!   which may take seconds, and writes what is known line by line, so that a
//!   report is there even if kyubi is ended meanwhile.
//! - **The panic hook** hands the writer what it knows and waits until that is
//!   written, since the process may be over a moment later. Whether a panic
//!   is written is the core's answer too (FZ-5).
//!
//! What is written is made of types that have no place for a log record's
//! values, a path or an account (`file.rs`).

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use gpui::AppContext as _;
use kyubi_core::freeze::{self, TICK, Tick};
use kyubi_matrix::log_events;
use kyubi_matrix::storage::StateKey;
use kyubi_matrix::storage::log_stream::{LogKey, LogWriter};
use kyubi_platform::stack::{self, Watched};
use kyubi_ui::logs::LogRing;
use kyubi_ui::reports::{Report, ReportKind};
use tokio::sync::mpsc as channel;

use self::file::Line;
use crate::log_files;

pub(crate) mod command;
mod file;

/// The reports' folder in `<cache>`.
const FOLDER: &str = "reports";
/// What the name of a report ends with that the user was not told of yet.
const UNTOLD: &str = ".new";
/// How many of the last log records a report names.
const RECORDS: usize = 100;
/// The writer's name, by which the panic hook knows it.
const WRITER: &str = "kyubi-reports";
/// How long a thread that panicked waits for its report.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the end of kyubi waits for the writer.
const LAST: Duration = Duration::from_secs(3);

/// What the threads, the hook and the window share.
struct Shared {
    folder: PathBuf,
    key: Mutex<Option<LogKey>>,
    /// `advanced.logs.reports`, as it is in force.
    wanted: AtomicBool,
    /// Kyubi is ending: the clock stops.
    ending: Mutex<bool>,
    ended: Condvar,
    /// The number of the last question that the window answered.
    answered: AtomicU64,
    /// The window's thread.
    window: ThreadId,
    /// That thread panicked and waits for its report, so it is not stuck.
    panicking: AtomicBool,
    /// When this run began, in Unix milliseconds.
    began_ms: u64,
    panics: Mutex<Panics>,
    to_writer: Mutex<Option<mpsc::Sender<Told>>>,
    /// The reports that are being written. Held as well while the folder is
    /// read or changed, so that no name changes meanwhile.
    writing: Mutex<Vec<PathBuf>>,
}

/// The panics of this run.
#[derive(Default)]
struct Panics {
    /// The places that were logged.
    seen: HashSet<Place>,
    /// Those that have a report, or get one now.
    reported: HashSet<Place>,
    /// How many that are.
    written: u32,
}

/// What the writer is told.
enum Told {
    /// The window is silent, for the first time or still.
    Silent {
        first: bool,
        /// For how long.
        after_ms: u64,
        calls: Looked,
    },
    /// The window answers again.
    Over { ms: u64 },
    /// Some code panicked. The sender is told once it is written, or not.
    Panicked {
        place: Place,
        message: Option<&'static str>,
        calls: Vec<usize>,
        write: bool,
        /// It waits until the functions are named too: the window's thread,
        /// whose panic may end kyubi. Any other may hold a lock that the
        /// window needs, and goes on once the rest is written.
        whole: bool,
        done: mpsc::Sender<()>,
    },
}

/// Where a panic was.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Place {
    file: String,
    line: u32,
    column: u32,
}

/// The calls of the window's thread, or why they are not known.
enum Looked {
    Calls(Vec<usize>),
    /// It answered while it was looked at, so what it does now is not what
    /// held it up.
    JustOver,
    /// It gave no answer, as inside a call of the system.
    Nothing,
}

/// Writes which functions `calls` are, some at a time: the first ones take
/// seconds, and kyubi may be ended meanwhile.
fn name_calls(open: &mut LogWriter, after_ms: u64, calls: &[usize]) -> io::Result<()> {
    for (n, some) in calls.chunks(file::NAMED_AT_ONCE).enumerate() {
        let from = n * file::NAMED_AT_ONCE;
        open.add(&file::texts(&[Line::names(after_ms, from, some)]))?;
    }
    Ok(())
}

/// What the window is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    Froze { seconds: u64 },
    Panicked,
}

/// What the rest of kyubi has of the recorder.
#[derive(Clone)]
pub(crate) struct Recorder(Arc<Shared>);

/// The threads, for the end of the process.
pub(crate) struct Recording {
    recorder: Recorder,
    window: Option<Watched>,
    notices: Option<channel::UnboundedReceiver<Notice>>,
    clock: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Recorder {
    /// Gives the recorder the key, once the state key is there. Nothing is
    /// written before.
    pub(crate) fn unlocked(&self, state: &StateKey) {
        *held(&self.0.key) = Some(LogKey::of(state));
    }

    /// Applies `advanced.logs.reports`.
    pub(crate) fn set_wanted(&self, wanted: bool) {
        self.0.wanted.store(wanted, Ordering::Release);
    }

    /// Ends the clock: what the window's thread does from here on is the end
    /// of kyubi.
    pub(crate) fn stop_watching(&self) {
        *held(&self.0.ending) = true;
        self.0.ended.notify_all();
    }

    /// The panic hook's part. It may run on any thread, which may hold any of
    /// kyubi's locks but those of this file.
    fn panicked(&self, info: &std::panic::PanicHookInfo<'_>) {
        if std::thread::current().name() == Some(WRITER) {
            return;
        }
        let place = Place {
            file: info
                .location()
                .map_or_else(String::new, |at| file_name(at.file())),
            line: info.location().map_or(0, std::panic::Location::line),
            column: info.location().map_or(0, std::panic::Location::column),
        };
        let (write, new) = {
            let mut panics = held(&self.0.panics);
            let write = freeze::panic_is_written(
                self.0.wanted.load(Ordering::Acquire),
                held(&self.0.key).is_some(),
                panics.written,
                panics.reported.contains(&place),
            );
            if write {
                // The writer takes it back if nothing comes of it.
                panics.reported.insert(place.clone());
                panics.written += 1;
            }
            (write, panics.seen.insert(place.clone()))
        };
        if !write && !new {
            return;
        }
        let window = std::thread::current().id() == self.0.window;
        let (done, written) = mpsc::channel();
        let told = Told::Panicked {
            place,
            // A text made from values is a `String`.
            message: info.payload().downcast_ref::<&'static str>().copied(),
            calls: if write {
                stack::calls_here()
            } else {
                Vec::new()
            },
            write,
            whole: window,
            done,
        };
        let sent = held(&self.0.to_writer)
            .as_ref()
            .is_some_and(|writer| writer.send(told).is_ok());
        if sent && write {
            if window {
                self.0.panicking.store(true, Ordering::Release);
            }
            let _late = written.recv_timeout(PATIENCE);
            if window {
                self.0.panicking.store(false, Ordering::Release);
            }
        }
    }

    /// What the untold reports of earlier runs are of.
    fn left(&self) -> Vec<ReportKind> {
        let Some(key) = held(&self.0.key).clone() else {
            return Vec::new();
        };
        untold(&self.0.folder)
            .iter()
            .map(|name| file::read(&self.0.folder.join(name), plain(name), &key))
            .filter(|report| report.at_ms.is_some_and(|at| at < self.0.began_ms))
            .map(|report| report.kind)
            .collect()
    }

    /// Has the user told of every report that is whole.
    fn told(&self) {
        let writing = held(&self.0.writing);
        for name in untold(&self.0.folder) {
            let path = self.0.folder.join(&name);
            if writing.contains(&path) {
                continue;
            }
            let to = self.0.folder.join(plain(&name));
            if !to.exists() {
                // One that keeps its name is told of again.
                let _kept = fs::rename(path, to);
            }
        }
    }
}

/// The last part of a path that the compiler wrote, of either system.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// A report's name as the list has it, which stays as it is once the user was
/// told of it.
fn plain(name: &OsStr) -> String {
    name.to_string_lossy().replace(UNTOLD, "")
}

/// The names of the reports that the user was not told of.
fn untold(folder: &Path) -> Vec<OsString> {
    let all = log_files::list(folder).unwrap_or_default();
    all.into_iter()
        .filter(|name| name.to_str().is_some_and(|name| name.contains(UNTOLD)))
        .collect()
}

impl Recording {
    /// Starts the writer and the panic hook, and lets the calling thread, which
    /// is the window's, be looked at. Nothing is written before there is a key.
    ///
    /// # Errors
    ///
    /// When the system starts no thread.
    pub(crate) fn start(ring: LogRing, cache: &Path) -> io::Result<Self> {
        let (to_writer, from_all) = mpsc::channel();
        let (say, notices) = channel::unbounded_channel();
        let recorder = Recorder(Arc::new(Shared {
            folder: cache.join(FOLDER),
            key: Mutex::default(),
            wanted: AtomicBool::new(false),
            ending: Mutex::default(),
            ended: Condvar::new(),
            answered: AtomicU64::new(0),
            window: std::thread::current().id(),
            panicking: AtomicBool::new(false),
            began_ms: file::now_ms(),
            panics: Mutex::default(),
            to_writer: Mutex::new(Some(to_writer)),
            writing: Mutex::default(),
        }));
        let mut writer = Writer {
            shared: Arc::clone(&recorder.0),
            ring,
            say,
            open: None,
        };
        let writer = std::thread::Builder::new()
            .name(WRITER.to_owned())
            .spawn(move || {
                for told in from_all {
                    writer.take(told);
                }
            })?;
        Ok(Self {
            recorder,
            // Without it a report has all but the functions.
            window: stack::watch_this_thread().ok(),
            notices: Some(notices),
            clock: None,
            writer: Some(writer),
        })
    }

    /// Has the recorder hear of every panic from here on, before whatever
    /// heard of them so far.
    pub(crate) fn hook_panics(&self) {
        let recorder = self.recorder.clone();
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            recorder.panicked(info);
            before(info);
        }));
    }

    /// What the start hands the recorder's orders to.
    pub(crate) fn recorder(&self) -> Recorder {
        self.recorder.clone()
    }

    /// Starts to ask the window's thread, which answers with the task that is
    /// handed out: to be called on it once it has a loop.
    ///
    /// # Errors
    ///
    /// When the system starts no thread.
    fn watch(&mut self) -> io::Result<impl Future<Output = ()> + use<>> {
        let (ask, mut asked) = channel::unbounded_channel::<u64>();
        let shared = Arc::clone(&self.recorder.0);
        let window = self.window.take();
        self.clock = Some(
            std::thread::Builder::new()
                .name("kyubi-freezes".to_owned())
                .spawn(move || clock(&shared, window.as_ref(), &ask))?,
        );
        let shared = Arc::clone(&self.recorder.0);
        Ok(async move {
            while let Some(question) = asked.recv().await {
                shared.answered.store(question, Ordering::Release);
            }
        })
    }

    /// Ends both threads, waits for what they were told to be written, and
    /// drops the key. Once it has, there is nothing more to do.
    pub(crate) fn end(&mut self) {
        self.end_within(LAST);
    }

    /// [`Self::end`], with so long for the writer. One that takes longer is
    /// left behind: what it wrote so far stays, and the system may be waiting
    /// to sleep.
    fn end_within(&mut self, patience: Duration) {
        self.recorder.stop_watching();
        if let Some(clock) = self.clock.take() {
            let _panicked = clock.join();
        }
        drop(held(&self.recorder.0.to_writer).take());
        if let Some(writer) = self.writer.take() {
            let until = Instant::now() + patience;
            while !writer.is_finished() && Instant::now() < until {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            if writer.is_finished() {
                let _panicked = writer.join();
            }
        }
        *held(&self.recorder.0.key) = None;
    }
}

/// The clock: asks, waits, and has the core say what the silence means.
fn clock(shared: &Shared, window: Option<&Watched>, ask: &channel::UnboundedSender<u64>) {
    let tell = |told: Told| {
        if let Some(writer) = held(&shared.to_writer).as_ref() {
            // The writer ends after the clock.
            let _ended = writer.send(told);
        }
    };
    let mut waiting = freeze::asked();
    let mut question = 1;
    let mut last = Instant::now();
    if ask.send(question).is_err() {
        return;
    }
    loop {
        let ending = {
            let ending = held(&shared.ending);
            let wait = Duration::from_millis(TICK);
            let (ending, _timed_out) = shared
                .ended
                .wait_timeout_while(ending, wait, |ending| !*ending)
                .unwrap_or_else(PoisonError::into_inner);
            *ending
        };
        let now = Instant::now();
        let passed = u64::try_from(now.duration_since(last).as_millis()).unwrap_or(u64::MAX);
        last = now;
        let has_answered = || shared.answered.load(Ordering::Acquire) == question;
        let answered = has_answered();
        let watched = !ending
            && !shared.panicking.load(Ordering::Acquire)
            && shared.wanted.load(Ordering::Acquire)
            && held(&shared.key).is_some();
        let (after, tick) = freeze::tick(waiting, passed, answered, watched);
        waiting = after;
        match tick {
            Tick::Quiet => {}
            Tick::Look { first } => {
                let calls = window.map(Watched::calls);
                let calls = match calls {
                    _ if has_answered() => Looked::JustOver,
                    Some(Ok(calls)) => Looked::Calls(calls),
                    Some(Err(_)) | None => Looked::Nothing,
                };
                tell(Told::Silent {
                    first,
                    after_ms: waiting.silent,
                    calls,
                });
            }
            Tick::Over(ms) => tell(Told::Over { ms }),
        }
        if ending {
            return;
        }
        if answered {
            question += 1;
            if ask.send(question).is_err() {
                return;
            }
        }
    }
}

/// The writer's own state.
struct Writer {
    shared: Arc<Shared>,
    ring: LogRing,
    say: channel::UnboundedSender<Notice>,
    /// The report of the freeze that lasts.
    open: Option<(LogWriter, PathBuf)>,
}

impl Writer {
    /// Does what it was told.
    fn take(&mut self, told: Told) {
        match told {
            Told::Silent {
                first,
                after_ms,
                calls,
            } => {
                if first {
                    self.open = self.begin(&Line::freeze()).inspect_err(Self::failed).ok();
                }
                let Some((mut open, path)) = self.open.take() else {
                    return;
                };
                let records = first.then(|| self.records());
                // `Line::stack` may wait for the loader's lock, which the
                // window's thread may hold.
                let seen = || match &calls {
                    Looked::Calls(calls) => Line::stack(after_ms, calls),
                    Looked::JustOver | Looked::Nothing => Line::NoStack {
                        after_ms,
                        answered: matches!(calls, Looked::JustOver),
                    },
                };
                let wrote = open
                    .add(&file::texts(records.as_slice()))
                    .and_then(|()| open.add(&file::texts(&[seen()])))
                    .and_then(|()| match &calls {
                        Looked::Calls(calls) => name_calls(&mut open, after_ms, calls),
                        Looked::JustOver | Looked::Nothing => Ok(()),
                    });
                match wrote {
                    Ok(()) => self.open = Some((open, path)),
                    Err(e) => {
                        self.ended(&path);
                        Self::failed(&e);
                    }
                }
            }
            Told::Over { ms } => {
                let reported = self.close(&Line::Over { ms });
                let seconds = ms / 1000;
                tracing::warn!(name: log_events::WINDOW_FROZE, seconds, reported);
                if reported {
                    let _ended = self.say.send(Notice::Froze { seconds });
                }
            }
            Told::Panicked {
                place,
                message,
                calls,
                write,
                whole,
                done,
            } => {
                let early = (!whole).then_some(&done);
                let wrote = write.then(|| self.panic(&place, message, &calls, early));
                if matches!(wrote, Some(Err(_))) {
                    let mut panics = held(&self.shared.panics);
                    panics.reported.remove(&place);
                    panics.written = panics.written.saturating_sub(1);
                }
                // The thread goes on before anything is logged: it may hold
                // the ring's lock.
                let _gone = done.send(());
                let reported = matches!(wrote, Some(Ok(())));
                if let Some(Err(e)) = wrote {
                    Self::failed(&e);
                }
                tracing::error!(
                    name: log_events::CODE_PANICKED,
                    file = place.file,
                    line = place.line,
                    reported
                );
                if reported {
                    let _ended = self.say.send(Notice::Panicked);
                }
            }
        }
    }

    /// Writes the report of a panic, and tells `early` once all but the names
    /// of the functions is written.
    fn panic(
        &self,
        place: &Place,
        message: Option<&'static str>,
        calls: &[usize],
        early: Option<&mpsc::Sender<()>>,
    ) -> io::Result<()> {
        let (mut open, path) = self.begin(&Line::panic(&place.file, place.line, message))?;
        let wrote = open
            .add(&file::texts(&[self.records()]))
            .and_then(|()| open.add(&file::texts(&[Line::stack(0, calls)])))
            .and_then(|()| {
                if let Some(early) = early {
                    let _gone = early.send(());
                }
                name_calls(&mut open, 0, calls)
            })
            .and_then(|()| open.close());
        self.ended(&path);
        wrote
    }

    /// The last records of the log, as far as it can be read now.
    fn records(&self) -> Line {
        Line::Records {
            records: self.ring.try_last(RECORDS, file::Event::of),
        }
    }

    /// Begins a report with its first line.
    fn begin(&self, head: &Line) -> io::Result<(LogWriter, PathBuf)> {
        let key = held(&self.shared.key)
            .clone()
            .ok_or(io::ErrorKind::NotFound)?;
        let (mut writer, path) = {
            let mut writing = held(&self.shared.writing);
            let begun = log_files::begin(&self.shared.folder, &key, UNTOLD)?;
            writing.push(begun.1.clone());
            begun
        };
        match writer.add(&file::texts(std::slice::from_ref(head))) {
            Ok(()) => Ok((writer, path)),
            Err(e) => {
                self.ended(&path);
                Err(e)
            }
        }
    }

    /// The report at `path` is written no further.
    fn ended(&self, path: &Path) {
        held(&self.shared.writing).retain(|other| other != path);
    }

    /// Ends the open report with `last`, and says whether there is one.
    fn close(&mut self, last: &Line) -> bool {
        let Some((mut open, path)) = self.open.take() else {
            return false;
        };
        let closed = open
            .add(&file::texts(std::slice::from_ref(last)))
            .and_then(|()| open.close());
        self.ended(&path);
        closed.inspect_err(Self::failed).is_ok()
    }

    /// Says that a report was not written.
    fn failed(e: &io::Error) {
        tracing::warn!(
            name: log_events::REPORT_NOT_WRITTEN,
            os_error = e.raw_os_error().unwrap_or(-1)
        );
    }
}

/// The reports as the list of them reads them.
impl kyubi_ui::reports::Reports for Recorder {
    fn all(&self) -> Option<Vec<Report>> {
        let key = held(&self.0.key).clone()?;
        let writing = held(&self.0.writing);
        let names = log_files::list(&self.0.folder).ok()?;
        Some(
            names
                .iter()
                .rev()
                .map(|name| (self.0.folder.join(name), plain(name)))
                // One that is being written is there once it is whole.
                .filter(|(path, _)| !writing.contains(path))
                .map(|(path, name)| file::read(&path, name, &key))
                .collect(),
        )
    }

    fn delete(&self, name: &str) -> bool {
        let _writing = held(&self.0.writing);
        // Only what is in the folder, and no name that leads out of it.
        let Ok(listed) = log_files::list(&self.0.folder) else {
            return false;
        };
        listed
            .iter()
            .filter(|known| plain(known) == name)
            .all(|known| fs::remove_file(self.0.folder.join(known)).is_ok())
    }
}

/// What the status bar says of `notice`.
fn words(notice: Notice) -> String {
    match notice {
        Notice::Froze { seconds } => format!(
            "Kyubi did not respond for {seconds} seconds. There is a report in the log view"
        ),
        Notice::Panicked => "A part of Kyubi failed. There is a report in the log view".to_owned(),
    }
}

/// What the status bar says at a start of what an earlier run left, if it left
/// anything.
fn earlier(left: &[ReportKind]) -> Option<&'static str> {
    if left
        .iter()
        .any(|kind| matches!(kind, ReportKind::Freeze { .. }))
    {
        Some("Kyubi did not respond when it ran last. There is a report in the log view")
    } else if left.contains(&ReportKind::Panic) {
        Some("A part of Kyubi failed when it ran last. There is a report in the log view")
    } else {
        None
    }
}

/// Starts to watch the window's thread, and has the recorder follow
/// `advanced.logs.reports`. To be called once the settings are there.
pub(crate) fn watch(recording: &mut Recording, cx: &mut gpui::App) {
    let recorder = recording.recorder();
    let following = recorder.clone();
    let apply = move |cx: &mut gpui::App| {
        let settings = &cx.global::<kyubi_ui::settings::SettingsGlobal>().0;
        // A value that does not resolve writes none.
        following.set_wanted(
            crate::application_group::<kyubi_settings::groups::Log>(settings)
                .is_ok_and(|logs| logs.reports),
        );
    };
    apply(cx);
    cx.observe_global::<kyubi_ui::settings::SettingsGlobal>(apply)
        .detach();
    cx.set_global(kyubi_ui::reports::ReportsGlobal(Arc::new(recorder.clone())));
    let stopping = recorder;
    cx.on_app_quit(move |_| {
        stopping.stop_watching();
        async {}
    })
    .detach();
    match recording.watch() {
        Ok(answering) => cx.spawn(async move |_| answering.await).detach(),
        Err(e) => tracing::warn!(
            name: log_events::REPORT_NOT_WRITTEN,
            os_error = e.raw_os_error().unwrap_or(-1)
        ),
    }
}

/// Has the window say when there is a report: one of an earlier run now, and
/// one of this run as it comes.
pub(crate) fn tell(
    recording: &mut Recording,
    stage: &gpui::Entity<kyubi_ui::Stage>,
    cx: &mut gpui::App,
) {
    let Some(mut notices) = recording.notices.take() else {
        return;
    };
    let recorder = recording.recorder();
    let stage = stage.downgrade();
    cx.spawn(async move |cx| {
        let reader = recorder.clone();
        let left = cx.background_spawn(async move { reader.left() }).await;
        let mut said = earlier(&left).map(str::to_owned);
        loop {
            if let Some(text) = said.take() {
                let shown = stage.update(cx, |stage, cx| {
                    stage
                        .workspace()
                        .clone()
                        .update(cx, |workspace, cx| workspace.say_report(text, cx));
                });
                if shown.is_err() {
                    return;
                }
                let telling = recorder.clone();
                cx.background_spawn(async move { telling.told() }).await;
            }
            let Some(notice) = notices.recv().await else {
                return;
            };
            said = Some(words(notice));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests;
