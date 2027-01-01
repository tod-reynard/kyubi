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

/// What the threads, the hook and the window share.
struct Shared {
    folder: PathBuf,
    key: Mutex<Option<LogKey>>,
    /// `privacy.logs.reports`, as it is in force.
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
    /// The file of the freeze that lasts.
    open: Mutex<Option<PathBuf>>,
}

/// The panics of this run that got a report.
#[derive(Default)]
struct Panics {
    places: HashSet<(String, u32, u32)>,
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
        done: mpsc::Sender<()>,
    },
}

/// Where a panic was.
struct Place {
    file: String,
    line: u32,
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

    /// Applies `privacy.logs.reports`.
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
        let (file, line, column) = info.location().map_or((String::new(), 0, 0), |at| {
            (file_name(at.file()), at.line(), at.column())
        });
        let at = (file.clone(), line, column);
        let (write, known) = {
            let mut panics = held(&self.0.panics);
            let known = panics.places.contains(&at);
            let write = freeze::panic_is_written(
                self.0.wanted.load(Ordering::Acquire),
                held(&self.0.key).is_some(),
                panics.written,
                known,
            );
            panics.places.insert(at);
            panics.written += u32::from(write);
            (write, known)
        };
        if known {
            return;
        }
        let (done, written) = mpsc::channel();
        let told = Told::Panicked {
            place: Place { file, line },
            // A text made from values is a `String`.
            message: info.payload().downcast_ref::<&'static str>().copied(),
            calls: if write {
                stack::calls_here()
            } else {
                Vec::new()
            },
            write,
            done,
        };
        let sent = held(&self.0.to_writer)
            .as_ref()
            .is_some_and(|writer| writer.send(told).is_ok());
        if sent && write {
            let window = std::thread::current().id() == self.0.window;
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
        let open = held(&self.0.open).clone();
        for name in untold(&self.0.folder) {
            let path = self.0.folder.join(&name);
            if Some(&path) == open.as_ref() {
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
            open: Mutex::default(),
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

    /// Ends both threads and waits until what they were told is written. Once
    /// it has, there is nothing more to do.
    pub(crate) fn end(&mut self) {
        self.recorder.stop_watching();
        if let Some(clock) = self.clock.take() {
            let _panicked = clock.join();
        }
        drop(held(&self.recorder.0.to_writer).take());
        if let Some(writer) = self.writer.take() {
            let _panicked = writer.join();
        }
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
    open: Option<LogWriter>,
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
                    let begun = self.begin(&Line::freeze());
                    *held(&self.shared.open) = begun.as_ref().map(|(_, path)| path.clone());
                    self.open = begun.map(|(writer, _)| writer);
                }
                let Some(mut open) = self.open.take() else {
                    return;
                };
                // First what is quick.
                let seen = match &calls {
                    Looked::Calls(calls) => Line::stack(after_ms, calls),
                    Looked::JustOver | Looked::Nothing => Line::NoStack {
                        after_ms,
                        answered: matches!(calls, Looked::JustOver),
                    },
                };
                let wrote = open.add(&file::texts(&[seen])).and_then(|()| {
                    if let Looked::Calls(calls) = &calls {
                        name_calls(&mut open, after_ms, calls)?;
                    }
                    if first {
                        // Last: the window's thread may hold the ring's lock.
                        open.add(&file::texts(&[self.records()]))?;
                    }
                    Ok(())
                });
                match wrote {
                    Ok(()) => self.open = Some(open),
                    Err(e) => {
                        *held(&self.shared.open) = None;
                        Self::failed(&e);
                    }
                }
            }
            Told::Over { ms } => {
                let reported = self.close(&[Line::Over { ms }]);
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
                done,
            } => {
                let reported = write && self.panic(&place, message, &calls);
                // The thread goes on before anything is logged: it may hold
                // the ring's lock.
                let _gone = done.send(());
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

    /// Writes the report of a panic, whole.
    fn panic(&self, place: &Place, message: Option<&'static str>, calls: &[usize]) -> bool {
        let Some((mut open, _)) = self.begin(&Line::panic(&place.file, place.line, message)) else {
            return false;
        };
        let wrote = open
            .add(&file::texts(&[Line::stack(0, calls)]))
            .and_then(|()| name_calls(&mut open, 0, calls))
            .and_then(|()| open.add(&file::texts(&[self.records()])))
            .and_then(|()| open.close());
        match wrote {
            Ok(()) => true,
            Err(e) => {
                Self::failed(&e);
                false
            }
        }
    }

    /// The last records of the log, as far as it can be read now.
    fn records(&self) -> Line {
        Line::Records {
            records: self.ring.try_last(RECORDS, file::Event::of),
        }
    }

    /// Begins a report with its first line.
    fn begin(&self, head: &Line) -> Option<(LogWriter, PathBuf)> {
        let key = held(&self.shared.key).clone()?;
        let begun =
            log_files::begin(&self.shared.folder, &key, UNTOLD).and_then(|(mut writer, path)| {
                writer.add(&file::texts(std::slice::from_ref(head)))?;
                Ok((writer, path))
            });
        match begun {
            Ok(begun) => Some(begun),
            Err(e) => {
                Self::failed(&e);
                None
            }
        }
    }

    /// Ends the open report with `lines`, and says whether there is one.
    fn close(&mut self, lines: &[Line]) -> bool {
        let Some(mut open) = self.open.take() else {
            return false;
        };
        let closed = open.add(&file::texts(lines)).and_then(|()| open.close());
        *held(&self.shared.open) = None;
        match closed {
            Ok(()) => true,
            Err(e) => {
                Self::failed(&e);
                false
            }
        }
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
        let names = log_files::list(&self.0.folder).ok()?;
        let open = held(&self.0.open).clone();
        Some(
            names
                .iter()
                .rev()
                // The one being written is there once it is whole.
                .filter(|name| Some(self.0.folder.join(name)) != open)
                .map(|name| file::read(&self.0.folder.join(name), plain(name), &key))
                .collect(),
        )
    }

    fn delete(&self, name: &str) -> bool {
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
/// `privacy.logs.reports`. To be called once the settings are there.
pub(crate) fn watch(recording: &mut Recording, cx: &mut gpui::App) {
    let recorder = recording.recorder();
    let following = recorder.clone();
    let apply = move |cx: &mut gpui::App| {
        let settings = &cx.global::<kyubi_ui::settings::SettingsGlobal>().0;
        // A value that does not resolve writes none.
        following.set_wanted(
            crate::application_group::<kyubi_settings::groups::Logs>(settings)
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
                        .update(cx, |workspace, cx| workspace.say_failed(text, cx));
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
