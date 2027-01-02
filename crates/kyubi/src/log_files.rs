// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The encrypted log files of `advanced.logs.to_file` (D74, D635): the thread
//! that writes them, and `kyubi logs`, which lists them and prints one's
//! outline.
//!
//! The thread looks at the ring about every second. What it does with what
//! came in is the core's answer (`log_file_step`, LE-6), and so is when a
//! file is full and how many are kept (LE-7 to LE-9). It writes the
//! redacted form of a record, the one every reader gets.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use kyubi_core::dirs::RootSource;
use kyubi_core::log_file::{
    LogEnd, LogFileKind, LogFileStep, file_is_full, files_to_delete, log_file_step,
};
use kyubi_matrix::log_events;
use kyubi_matrix::storage::StateKey;
use kyubi_matrix::storage::log_stream::{self, LogKey, LogWriter};
use kyubi_ui::logs::{LogRing, outline_json, to_json};

use crate::logs::repeats::Saying;
use crate::{Dirs, authenticate, build_kind, choose_dirs, read_harness, refuse};

/// The log files' folder in `<cache>`.
const FOLDER: &str = "logs";
/// Their extension.
const EXTENSION: &str = "kylog";
/// How long the thread waits before it looks again.
const ROUND: Duration = Duration::from_secs(1);

/// What the writing thread is told.
#[derive(Default)]
struct Told {
    /// `advanced.logs.to_file`, as it is in force.
    to_file: bool,
    key: Option<LogKey>,
    ending: bool,
}

struct Shared {
    told: Mutex<Told>,
    changed: Condvar,
}

impl Shared {
    fn told(&self) -> MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The writing of this run's log files.
#[derive(Clone)]
pub(crate) struct LogFiles(Arc<Shared>);

/// The thread, for the end of the process.
pub(crate) struct Writing {
    files: LogFiles,
    /// What says the numbers of the records held back (D774), whose last
    /// ones belong in the file.
    saying: Saying,
    thread: Option<JoinHandle<()>>,
}

impl LogFiles {
    /// Starts the thread over `ring`, which `saying` fills too. It writes
    /// nothing before it has a key and is told to.
    ///
    /// # Errors
    ///
    /// When the system starts no thread.
    pub(crate) fn start(ring: LogRing, saying: Saying, cache: &Path) -> io::Result<Writing> {
        let files = Self(Arc::new(Shared {
            told: Mutex::default(),
            changed: Condvar::new(),
        }));
        let shared = Arc::clone(&files.0);
        let mut run = Run {
            ring,
            folder: cache.join(FOLDER),
            open: None,
            written: 0,
            failed: false,
        };
        let thread = std::thread::Builder::new()
            .name("kyubi-log-files".to_owned())
            .spawn(move || run.serve(&shared))?;
        Ok(Writing {
            files,
            saying,
            thread: Some(thread),
        })
    }

    /// Gives the thread the key, once the state key is there.
    pub(crate) fn unlocked(&self, state: &StateKey) {
        self.0.told().key = Some(LogKey::of(state));
        self.0.changed.notify_all();
    }

    /// Applies `advanced.logs.to_file`.
    pub(crate) fn set_to_file(&self, to_file: bool) {
        let mut told = self.0.told();
        if told.to_file != to_file {
            told.to_file = to_file;
            drop(told);
            self.0.changed.notify_all();
        }
    }
}

impl Writing {
    /// What the start hands the thread's orders to.
    pub(crate) fn files(&self) -> LogFiles {
        self.files.clone()
    }

    /// Writes what is still in the ring, closes the file, and waits for that.
    /// Once it has, there is nothing more to do.
    pub(crate) fn end(&mut self) {
        self.saying.end();
        self.files.0.told().ending = true;
        self.files.0.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _panicked = thread.join();
        }
    }
}

/// The thread's own state.
struct Run {
    ring: LogRing,
    folder: PathBuf,
    open: Option<LogWriter>,
    /// The newest record written.
    written: u64,
    /// Whether the disk failed since the setting was last turned on.
    failed: bool,
}

impl Run {
    fn serve(&mut self, shared: &Shared) {
        loop {
            let (to_file, key, ending) = {
                let told = shared.told();
                (told.to_file, told.key.clone(), told.ending)
            };
            if !to_file {
                self.failed = false;
            }
            self.round(to_file, key.as_ref(), false);
            if ending {
                // After what was left was written.
                self.round(to_file, key.as_ref(), true);
                return;
            }
            let told = shared.told();
            if told.ending || told.to_file != to_file || told.key.is_some() != key.is_some() {
                continue;
            }
            let _woken = if to_file && key.is_some() {
                shared
                    .changed
                    .wait_timeout(told, ROUND)
                    .map_or_else(|e| e.into_inner().0, |(told, _)| told)
            } else {
                shared
                    .changed
                    .wait(told)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }
    }

    /// Does what the core says until there is nothing more to do now.
    fn round(&mut self, to_file: bool, key: Option<&LogKey>, ending: bool) {
        loop {
            let to_file = to_file && !self.failed;
            match (
                log_file_step(to_file, key.is_some(), self.open.is_some(), ending),
                key,
            ) {
                (LogFileStep::Begin, Some(key)) => match begin(&self.folder, key, "") {
                    Ok((writer, _)) => self.open = Some(writer),
                    Err(e) => self.fail(&e),
                },
                (LogFileStep::Write, _) => {
                    self.write();
                    return;
                }
                (LogFileStep::Close, _) => {
                    if let Some(Err(e)) = self.open.take().map(LogWriter::close) {
                        self.fail(&e);
                    }
                }
                (LogFileStep::Begin | LogFileStep::Hold | LogFileStep::Nothing, _) => return,
            }
        }
    }

    fn write(&mut self) {
        let Some(writer) = &mut self.open else {
            return;
        };
        let records = self.ring.since(self.written);
        let Some(last) = records.last().map(|record| record.seq) else {
            return;
        };
        let lines: Vec<String> = records.iter().map(|r| to_json(r).to_string()).collect();
        let outcome = writer.add(&lines);
        self.written = last;
        let full = file_is_full(writer.written());
        if let Err(e) = outcome {
            // It ends inside a frame, so nothing may follow.
            self.open = None;
            self.fail(&e);
        } else if full && let Some(Err(e)) = self.open.take().map(LogWriter::close) {
            self.fail(&e);
        }
    }

    /// No more files until the setting is turned on again; the log view says
    /// so.
    fn fail(&mut self, e: &io::Error) {
        self.failed = true;
        tracing::warn!(
            name: log_events::LOG_FILE_FAILED,
            os_error = e.raw_os_error().unwrap_or(-1)
        );
    }
}

/// Begins a file in `folder` named by the time and `mark`, and deletes the
/// oldest ones over the number that is kept. Returns its path, too.
pub(crate) fn begin(folder: &Path, key: &LogKey, mark: &str) -> io::Result<(LogWriter, PathBuf)> {
    // `<cache>` is closed to others; this closes what an older or moved one
    // is not.
    kyubi_platform::make_private_dir(folder)?;
    let now = jiff::Timestamp::now()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string();
    let mut made = Err(io::Error::from(io::ErrorKind::AlreadyExists));
    let mut own = OsString::new();
    for n in 0..10 {
        // After the plain name in the order of names, too.
        let name = if n == 0 {
            format!("{now}{mark}.{EXTENSION}")
        } else {
            format!("{now}_{n}{mark}.{EXTENSION}")
        };
        // One that the mark was taken off has its name still.
        if !mark.is_empty() && folder.join(name.replace(mark, "")).exists() {
            continue;
        }
        made = LogWriter::begin(&folder.join(&name), key);
        own = name.into();
        match &made {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            _ => break,
        }
    }
    let made = made?;
    let all = list(folder)?;
    // The new one is not the last by name where the clock went back.
    let others = all.iter().filter(|name| **name != own);
    for old in others.take(files_to_delete(all.len())) {
        // One that stays, or that someone else deleted, does not keep the new
        // one from being written: the next one that is begun tries again.
        let _stays = fs::remove_file(folder.join(old));
    }
    Ok((made, folder.join(own)))
}

/// The names of the log files in `folder`, oldest first.
pub(crate) fn list(folder: &Path) -> io::Result<Vec<OsString>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        if Path::new(&name).extension().is_some_and(|e| e == EXTENSION) {
            names.push(name);
        }
    }
    names.sort_unstable();
    Ok(names)
}

/// `kyubi logs [<file>] [--show FIELD]...`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Command {
    data_root: Option<PathBuf>,
    /// The file to print; without one, the files there are.
    file: Option<PathBuf>,
    show: Vec<String>,
    from: authenticate::KeySource,
}

/// Parses what follows `logs`.
pub(crate) fn parse(it: &mut impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut command = Command::default();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--show") => {
                let field = it.next().ok_or("--show needs a field name")?;
                command.show.push(field.to_string_lossy().into_owned());
            }
            Some("--data-root") => {
                let dir = it.next().ok_or("--data-root needs a directory")?;
                command.data_root = Some(PathBuf::from(dir));
            }
            Some(option) if option.starts_with("--") => {
                if !command.from.take(option, it)? {
                    return Err(
                        "logs takes a file, --show FIELD, --data-root <dir>, --key-file <path> \
                         and --passphrase-fd <n>"
                            .to_owned(),
                    );
                }
            }
            _ if command.file.is_none() => command.file = Some(PathBuf::from(arg)),
            _ => return Err("logs takes one file".to_owned()),
        }
    }
    Ok(command)
}

/// Runs `kyubi logs`.
pub(crate) fn run(command: Command) -> ExitCode {
    let out = io::stdout();
    match print(command, &mut out.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => refuse(&reason),
    }
}

/// Prints the name and size of each file in `folder`.
pub(crate) fn print_names(folder: &Path, out: &mut impl io::Write) -> io::Result<()> {
    for name in list(folder)? {
        let size = fs::metadata(folder.join(&name)).map_or(0, |about| about.len());
        // A reader that has seen enough closes the pipe.
        if writeln!(out, "{}\t{size}", name.display()).is_err() {
            break;
        }
    }
    Ok(())
}

/// The file the user named: one from the list of `folder`, or a path.
pub(crate) fn chosen(folder: &Path, file: PathBuf) -> PathBuf {
    let listed = folder.join(&file);
    if file.components().count() == 1 && listed.is_file() {
        listed
    } else {
        file
    }
}

/// The log files' key, for a command that reads one.
pub(crate) fn key(
    source: RootSource,
    dirs: &Dirs,
    from: &authenticate::KeySource,
) -> Result<LogKey, String> {
    let harness = dirs.root.as_deref().map(read_harness).transpose()?;
    let store = authenticate::open(source, dirs, harness.flatten().as_deref(), from)?;
    let state = StateKey::read(store.as_ref())
        .map_err(|e| format!("the key was not read: {e}"))?
        .ok_or("there are no keys here yet; start Kyubi first")?;
    Ok(LogKey::of(&state))
}

/// What one `kyubi logs` prints, on `out`.
fn print(command: Command, out: &mut impl io::Write) -> Result<(), String> {
    let (source, dirs) = choose_dirs(build_kind(), command.data_root)?;
    let folder = dirs.cache.join(FOLDER);
    let Some(file) = command.file else {
        return print_names(&folder, out).map_err(|e| format!("the log files were not read: {e}"));
    };
    let file = chosen(&folder, file);
    let failed = |e: io::Error| format!("the log file could not be read: {e}");
    let mut wrote = Ok(());
    let mut bad = false;
    let mut outline = |text: &str| {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
                bad = true;
                continue;
            };
            if wrote.is_ok() {
                wrote = writeln!(out, "{}", outline_json(&record, &command.show));
            }
        }
    };
    let end = match log_stream::kind(&file).map_err(failed)? {
        // Anyone can write a plain file, so only a test's is read.
        LogFileKind::Plain if cfg!(debug_assertions) => {
            outline(&fs::read_to_string(&file).map_err(failed)?);
            LogEnd::Closed
        }
        LogFileKind::Plain => return Err("this is no log file of Kyubi's".to_owned()),
        LogFileKind::Unknown => {
            return Err("the log file is of another version of Kyubi, or damaged".to_owned());
        }
        LogFileKind::Known => {
            let key = key(source, &dirs, &command.from)?;
            log_stream::read(&file, &key, &mut outline).map_err(|e| e.to_string())?
        }
    };
    if bad {
        return Err("a line of the log file is no record".to_owned());
    }
    let note = match end {
        LogEnd::Closed => return Ok(()),
        LogEnd::NotClosed => "the file has no end: Kyubi is still writing it, or stopped abruptly",
        LogEnd::CutShort => "the file was cut short; its last part is missing",
    };
    #[expect(
        clippy::print_stderr,
        reason = "`kyubi logs` prints records alone on stdout, so a note about the file goes to stderr"
    )]
    {
        eprintln!("kyubi: {note}");
    }
    Ok(())
}

/// What `kyubi logs` with `words` prints.
#[cfg(test)]
pub(crate) fn printed(words: &[&str]) -> String {
    let mut out = Vec::new();
    parse(&mut words.iter().map(OsString::from))
        .and_then(|command| print(command, &mut out))
        .expect("it prints");
    String::from_utf8(out).expect("text")
}

#[cfg(test)]
mod tests;
