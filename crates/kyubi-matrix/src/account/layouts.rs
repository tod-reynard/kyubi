// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows' saved layouts as the account manager reads and writes them
//! (D110;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)):
//! one reader at start, and one writer, which carries out the queued
//! writes, set-asides and deletions of set-aside copies in the order they
//! were asked, writes only the latest of consecutive layouts, and writes
//! nothing over a file whose set-aside failed. What each step decides is
//! `storage::windows`' plain functions; this module runs them around the
//! I/O, on a blocking thread, and logs outcomes only (D22).

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::fault::Fault;
use crate::log_events;
use crate::storage::AccountBook;
use crate::storage::windows::{
    OpAction, OpKind, ReadOutcome, ReadPlan, WriterState, read_plan, superseded, writer_after,
    writer_step,
};

/// What reading the windows' saved layouts gave
/// ([`super::manager::Manager::load_window_layouts`]). `Debug` prints no
/// content.
pub enum WindowsRead {
    /// There is no file: a first start, or every file was set aside.
    None,
    /// The file's opened bytes.
    Read(Zeroizing<Vec<u8>>),
    /// The file did not open under the key, and was set aside.
    SetAside,
    /// The file could not be read, which may pass, or did not open and
    /// could not be set aside: a save would overwrite it, so none is made
    /// in this run.
    Failed,
    /// The registry was not read as it is on disk (it did not open and was
    /// set aside, or could not be listed): the accounts the file names are
    /// not known, so nothing is restored and nothing saved in this run.
    NoRegistry,
}

impl WindowsRead {
    /// The outcome's name, for the log.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read(_) => "read",
            Self::SetAside => "set_aside",
            Self::Failed => "failed",
            Self::NoRegistry => "no_registry",
        }
    }
}

impl std::fmt::Debug for WindowsRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// An operation for the writer.
pub(crate) enum Op {
    /// Seal and write a layout; answered with whether it was written.
    Write {
        plaintext: Zeroizing<Vec<u8>>,
        done: oneshot::Sender<bool>,
    },
    /// Set the file aside; answered with whether it is out of the way.
    SetAside {
        reason: &'static str,
        done: oneshot::Sender<bool>,
    },
    /// Delete every set-aside copy.
    ClearRejected,
}

impl Op {
    fn kind(&self) -> OpKind {
        match self {
            Self::Write { .. } => OpKind::Write,
            Self::SetAside { .. } => OpKind::SetAside,
            Self::ClearRejected => OpKind::ClearRejected,
        }
    }
}

/// The one writer of the file: a queue, and the state the writes are
/// carried out under. Every operation is queued before the blocking task
/// that carries it out is spawned, and each task carries out the whole
/// queue under the state's lock, so the operations land in the order they
/// were queued, whichever task runs first.
#[derive(Default)]
pub(crate) struct WindowsWriter {
    queue: Mutex<VecDeque<Op>>,
    state: Mutex<WriterState>,
}

impl WindowsWriter {
    fn state(&self) -> MutexGuard<'_, WriterState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues `op`; [`Self::drain`] carries it out.
    pub(crate) fn push(&self, op: Op) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(op);
    }

    /// Reads the file at start, under the writer's lock: a file that does
    /// not open is set aside before the answer, and a failed set-aside
    /// blocks every write. Blocking.
    pub(crate) fn read(&self, book: &AccountBook) -> WindowsRead {
        let mut state = self.state();
        let listed = book.set_aside().is_none() && book.registry().is_ok();
        let read = if listed {
            book.read_windows()
        } else {
            Ok(None)
        };
        let answer = match read_plan(listed, ReadOutcome::of(&read)) {
            ReadPlan::Nothing => WindowsRead::None,
            ReadPlan::Restore => match read {
                Ok(Some(bytes)) => WindowsRead::Read(bytes),
                _ => WindowsRead::Failed,
            },
            ReadPlan::SetAside => {
                let ok = set_aside(book, "unreadable");
                *state = writer_after(*state, OpKind::SetAside, ok);
                if ok {
                    WindowsRead::SetAside
                } else {
                    WindowsRead::Failed
                }
            }
            ReadPlan::Off if !listed => WindowsRead::NoRegistry,
            ReadPlan::Off => WindowsRead::Failed,
        };
        log_events::ended!(
            matches!(answer, WindowsRead::None | WindowsRead::Read(_)), debug | warn,
            name: log_events::LAYOUT_READ,
            outcome = answer.name()
        );
        answer
    }

    /// Carries out every queued operation, in order. Blocking.
    pub(crate) fn drain(&self, book: &AccountBook) {
        let mut state = self.state();
        loop {
            let ops: Vec<Op> = self
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain(..)
                .collect();
            if ops.is_empty() {
                return;
            }
            let kinds: Vec<OpKind> = ops.iter().map(Op::kind).collect();
            // The writes a later one replaced, answered with its outcome.
            let mut riders: Vec<oneshot::Sender<bool>> = Vec::new();
            for (at, op) in ops.into_iter().enumerate() {
                let kind = op.kind();
                let action = writer_step(*state, kind, superseded(&kinds, at));
                match op {
                    Op::Write { plaintext, done } => {
                        let (outcome, why) = match action {
                            OpAction::Superseded => {
                                riders.push(done);
                                continue;
                            }
                            OpAction::Refused => ("refused", Some("not_read")),
                            OpAction::Perform => match book.write_windows(&plaintext) {
                                Ok(()) => ("written", None),
                                Err(error) => ("failed", Some(Fault::of(&error).why)),
                            },
                        };
                        let ok = why.is_none();
                        log_events::ended!(
                            ok, debug | warn,
                            name: log_events::LAYOUT_WRITTEN,
                            outcome,
                            superseded = riders.len(),
                            why
                        );
                        for rider in riders.drain(..) {
                            let _answered = rider.send(ok);
                        }
                        let _answered = done.send(ok);
                    }
                    Op::SetAside { reason, done } => {
                        let ok = set_aside(book, reason);
                        *state = writer_after(*state, kind, ok);
                        let _answered = done.send(ok);
                    }
                    Op::ClearRejected => {
                        let cleared = book.clear_windows_rejected();
                        log_events::ended!(
                            cleared.is_ok(), debug | warn,
                            name: log_events::LAYOUT_REJECTED_CLEARED,
                            ok = cleared.is_ok(),
                            copies = cleared.as_ref().map_or(0, |n| *n)
                        );
                        *state = writer_after(*state, kind, cleared.is_ok());
                    }
                }
            }
            // A replaced write always has its replacing one in the same
            // batch; should none have answered, the riders were not written.
            for rider in riders {
                let _answered = rider.send(false);
            }
        }
    }
}

/// Sets the windows' saved layouts aside and logs it, by `reason` only.
/// Answers whether the file is out of the way.
fn set_aside(book: &AccountBook, reason: &'static str) -> bool {
    let result = book.set_windows_aside();
    tracing::warn!(
        name: log_events::LAYOUT_SET_ASIDE,
        reason,
        ok = result.is_ok(),
        copy = result.as_ref().is_ok_and(Option::is_some),
        why = result.as_ref().err().map(kyubi_net::failure::io_word)
    );
    result.is_ok()
}
