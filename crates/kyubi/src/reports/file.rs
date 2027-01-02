// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a report holds, line by line as JSON, and the text it reads as
//! (D1160). No type here has a place for a log record's values, its account,
//! a path or a text made from values.

use std::fmt::Write as _;
use std::path::Path;

use kyubi_core::log_file::{LogEnd, LogFileKind};
use kyubi_matrix::storage::log_stream::{self, LogKey};
use kyubi_platform::stack;
use kyubi_ui::logs::Record;
use kyubi_ui::reports::{Report, ReportKind};
use serde::{Deserialize, Serialize};

/// How many calls one line names: naming takes long, and a line has to stay
/// under the size of a frame.
pub(super) const NAMED_AT_ONCE: usize = 32;
/// How many characters of a function's name are kept.
const MOST_NAME: usize = 300;
/// How many functions one address may stand for, as where the compiler put
/// one into another.
const MOST_IN_ONE: usize = 16;

/// The version and system of the kyubi that wrote a report, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct About {
    at_ms: u64,
    version: String,
    system: String,
    processor: String,
}

impl About {
    fn now() -> Self {
        Self {
            at_ms: now_ms(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            system: std::env::consts::OS.to_owned(),
            processor: std::env::consts::ARCH.to_owned(),
        }
    }
}

/// The time, in Unix milliseconds.
pub(super) fn now_ms() -> u64 {
    u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or(0)
}

/// Where in the program one call is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Call {
    module: String,
    offset: u64,
}

/// A function that an address stands for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Function {
    name: String,
    file: Option<String>,
    line: Option<u32>,
}

/// What a report says of a log record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Event {
    time_ms: u64,
    level: String,
    target: String,
    name: String,
}

impl Event {
    pub(super) fn of(record: &Record) -> Self {
        Self {
            time_ms: record.time_ms,
            level: record.level.to_owned(),
            target: record.target.clone(),
            name: record.name.clone(),
        }
    }
}

/// One line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub(super) enum Line {
    /// The first of a freeze's.
    Freeze { about: About },
    /// The first of a panic's.
    Panic {
        about: About,
        file: String,
        line: u32,
        /// A text that stands in the source as it is.
        message: Option<String>,
    },
    /// The calls of the thread, innermost first. An address that is in no
    /// known program is `None`.
    Stack {
        after_ms: u64,
        calls: Vec<Option<Call>>,
    },
    /// There are no calls to see, because the window had just answered or
    /// because it could not be looked at.
    NoStack { after_ms: u64, answered: bool },
    /// The functions of the calls from the one numbered `from` on.
    Names {
        after_ms: u64,
        from: usize,
        calls: Vec<Vec<Function>>,
    },
    /// The last log records, unless the log was in use.
    Records { records: Option<Vec<Event>> },
    /// The freeze is over.
    Over { ms: u64 },
}

impl Line {
    pub(super) fn freeze() -> Self {
        Self::Freeze {
            about: About::now(),
        }
    }

    pub(super) fn panic(file: &str, line: u32, message: Option<&'static str>) -> Self {
        Self::Panic {
            about: About::now(),
            file: file.to_owned(),
            line,
            message: message.map(|text| cut(text.to_owned())),
        }
    }

    pub(super) fn stack(after_ms: u64, calls: &[usize]) -> Self {
        let call = |&at: &usize| {
            stack::place(at).map(|place| Call {
                module: place.module,
                offset: place.offset as u64,
            })
        };
        Self::Stack {
            after_ms,
            calls: calls.iter().map(call).collect(),
        }
    }

    /// Names `calls`, of which the first is the one numbered `from`. Slow.
    pub(super) fn names(after_ms: u64, from: usize, calls: &[usize]) -> Self {
        let functions = |&at: &usize| {
            let named = stack::names(at).into_iter().take(MOST_IN_ONE);
            named
                .map(|named| Function {
                    name: cut(named.function),
                    file: named.file,
                    line: named.line,
                })
                .collect()
        };
        Self::Names {
            after_ms,
            from,
            calls: calls.iter().map(functions).collect(),
        }
    }
}

fn cut(mut name: String) -> String {
    if let Some((at, _)) = name.char_indices().nth(MOST_NAME) {
        name.truncate(at);
        name.push('…');
    }
    name
}

/// The lines as they are written.
pub(super) fn texts(lines: &[Line]) -> Vec<String> {
    // They hold texts, numbers and lists alone, which always have a form.
    lines
        .iter()
        .filter_map(|line| serde_json::to_string(line).ok())
        .collect()
}

/// A report that is no report that can be read.
fn unreadable(name: String) -> Report {
    Report {
        name,
        kind: ReportKind::Unreadable,
        at_ms: None,
        text: "This report cannot be read: it is damaged, or was written with other keys or by \
               another version of Kyubi."
            .to_owned(),
    }
}

/// Reads the report at `path`, which the list calls `name`.
pub(super) fn read(path: &Path, name: String, key: &LogKey) -> Report {
    let known = log_stream::kind(path).is_ok_and(|kind| matches!(kind, LogFileKind::Known));
    if !known {
        return unreadable(name);
    }
    let mut lines = Vec::new();
    let end = log_stream::read(path, key, |text| {
        let some = text.lines().filter(|line| !line.trim().is_empty());
        // A line that a later version knows is left out.
        lines.extend(some.filter_map(|line| serde_json::from_str::<Line>(line).ok()));
    });
    match end {
        Ok(end) => report(name.clone(), &lines, end).unwrap_or_else(|| unreadable(name)),
        Err(_) => unreadable(name),
    }
}

/// What `lines` say, if they are a report's.
pub(super) fn report(name: String, lines: &[Line], end: LogEnd) -> Option<Report> {
    let (first, rest) = lines.split_first()?;
    let mut text = String::new();
    let (kind, about) = match first {
        Line::Freeze { about } => {
            let over = rest.iter().find_map(|line| match line {
                Line::Over { ms } => Some(ms / 1000),
                _ => None,
            });
            (ReportKind::Freeze { seconds: over }, about)
        }
        Line::Panic { about, .. } => (ReportKind::Panic, about),
        _ => return None,
    };
    head(&mut text, first, rest, about);
    if matches!(end, LogEnd::CutShort) {
        text.push_str("The end of the file is missing.\n");
    }
    // They are written first and read after the first look.
    let mut records = rest.iter().find_map(|line| match line {
        Line::Records { records } => Some(records.as_deref()),
        _ => None,
    });
    for (n, line) in rest.iter().enumerate() {
        let earlier = rest.get(..n).unwrap_or_default();
        match line {
            Line::Stack { after_ms, calls } => {
                title(&mut text, kind, *after_ms);
                let same = earlier.iter().rev().find_map(|line| match line {
                    Line::Stack { calls, .. } => Some(calls),
                    _ => None,
                });
                if same == Some(calls) {
                    text.push_str("  the same as before\n");
                } else {
                    stack_text(&mut text, *after_ms, calls, rest);
                }
            }
            Line::NoStack { after_ms, answered } => {
                title(&mut text, kind, *after_ms);
                text.push_str(if *answered {
                    "  not known: it answered at that moment\n"
                } else {
                    "  not known: it could not be looked at\n"
                });
            }
            Line::Records { .. }
            | Line::Freeze { .. }
            | Line::Panic { .. }
            | Line::Names { .. }
            | Line::Over { .. } => continue,
        }
        if let Some(records) = records.take() {
            records_text(&mut text, records);
        }
    }
    if let Some(records) = records {
        records_text(&mut text, records);
    }
    Some(Report {
        name,
        kind,
        at_ms: Some(about.at_ms),
        text,
    })
}

/// What the report is of, when it was, and what kyubi it was.
fn head(text: &mut String, first: &Line, rest: &[Line], about: &About) {
    let when = time(about.at_ms, "%Y-%m-%d %H:%M:%S UTC");
    // Writing to a `String` does not fail.
    let _written = if let Line::Panic {
        file,
        line,
        message,
        ..
    } = first
    {
        let message = message
            .as_deref()
            .unwrap_or("left out, because it may quote something private");
        write!(
            text,
            "A part of Kyubi failed\nWhen: {when}\nWhere: {file}:{line}\nMessage: {message}\n"
        )
    } else {
        let over = rest.iter().find_map(|line| match line {
            Line::Over { ms } => Some(*ms),
            _ => None,
        });
        let last = rest.iter().filter_map(|line| match line {
            Line::Stack { after_ms, .. } | Line::NoStack { after_ms, .. } => Some(*after_ms),
            _ => None,
        });
        let long = match over {
            Some(ms) => format!("at least {} seconds", ms / 1000),
            None => format!(
                "at least {} seconds; then Kyubi ended, or was ended, without answering",
                last.max().unwrap_or(0) / 1000
            ),
        };
        write!(
            text,
            "Kyubi did not respond\nWhen it was noticed: {when}\nHow long: {long}\n"
        )
    };
    let _written = writeln!(
        text,
        "Kyubi {} on {} ({})",
        about.version, about.system, about.processor
    );
}

fn title(text: &mut String, kind: ReportKind, after_ms: u64) {
    let _written = if kind == ReportKind::Panic {
        writeln!(text, "\nWhat it was doing, the last call first")
    } else {
        writeln!(
            text,
            "\nWhat the window was doing after {} seconds, the last call first",
            after_ms / 1000
        )
    };
}

/// The calls of one look, with the names that `lines` have for them.
fn stack_text(text: &mut String, after_ms: u64, calls: &[Option<Call>], lines: &[Line]) {
    if calls.is_empty() {
        text.push_str("  not known\n");
    }
    for (n, call) in calls.iter().enumerate() {
        let functions = lines.iter().find_map(|line| match line {
            Line::Names {
                after_ms: after,
                from,
                calls,
            } if *after == after_ms => calls.get(n.checked_sub(*from)?),
            _ => None,
        });
        let place = call.as_ref().map_or_else(
            || "?".to_owned(),
            |call| format!("{}+{:#x}", call.module, call.offset),
        );
        let _written = writeln!(text, "{n:>3}  {place}");
        for function in functions.into_iter().flatten() {
            let _written = write!(text, "       {}", function.name);
            if let Some(file) = &function.file {
                let _written = write!(text, " ({file}:{})", function.line.unwrap_or(0));
            }
            text.push('\n');
        }
    }
}

fn records_text(text: &mut String, records: Option<&[Event]>) {
    text.push_str("\nThe last log events, without their values\n");
    match records {
        None => text.push_str("  not known: the log was in use\n"),
        Some([]) => text.push_str("  none\n"),
        Some(records) => {
            for event in records {
                let _written = writeln!(
                    text,
                    "  {} {:<5} {} {}",
                    time(event.time_ms, "%H:%M:%S%.3f"),
                    event.level,
                    event.name,
                    event.target
                );
            }
        }
    }
}

/// A time in UTC, or a question mark for one that is none.
fn time(ms: u64, form: &str) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
        .map_or_else(|| "?".to_owned(), |at| at.strftime(form).to_string())
}
