// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text that `kyubi config edit` gives out, deleted however the command
//! ends (D623): also by Ctrl-C, by a signal and by closing the terminal,
//! which end a program without dropping what it holds.

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_settings::edit_dir::EditDir;

/// The directory of the text, shared with the thread that hears of an end.
#[derive(Clone, Default)]
pub(crate) struct GivenOut(Arc<Inner>);

#[derive(Default)]
struct Inner {
    files: Mutex<Option<EditDir>>,
    /// Whether an editor has the terminal, and with it Ctrl-C.
    editing: AtomicBool,
}

impl GivenOut {
    /// The directory, if a text is out. Whoever ends the command waits while
    /// this is held.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Option<EditDir>> {
        self.0.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `write` to its end before whoever ends the command may.
    pub(crate) fn kept<T>(&self, write: impl FnOnce() -> T) -> T {
        let _held = self.lock();
        write()
    }

    /// Runs `edit`, during which Ctrl-C is the editor's.
    pub(crate) fn while_editing<T>(&self, edit: impl FnOnce() -> T) -> T {
        self.0.editing.store(true, Ordering::Relaxed);
        let result = edit();
        self.0.editing.store(false, Ordering::Relaxed);
        result
    }

    /// Deletes the text. Answers whether it is gone; else it can be tried
    /// again.
    pub(crate) fn delete(&self) -> bool {
        let mut files = self.lock();
        match files.take().map(EditDir::close) {
            Some(Err(left)) => {
                *files = Some(left);
                false
            }
            Some(Ok(())) | None => true,
        }
    }

    /// Has a thread of its own delete the text and end the process when the
    /// user or the system asks for that.
    ///
    /// # Errors
    ///
    /// The system does not say when it does.
    pub(crate) fn watch(&self) -> io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        // Heard from here on, not only once the thread runs.
        let ends = {
            let _entered = runtime.enter();
            ends(self.clone())?
        };
        let given_out = self.clone();
        std::thread::Builder::new()
            .name("stop".to_owned())
            .spawn(move || {
                let code = runtime.block_on(ends);
                let _gone = given_out.delete();
                // The main thread waits for the editor or an answer, which
                // only the end of the process ends.
                std::process::exit(code)
            })?;
        Ok(())
    }

    fn editing(&self) -> bool {
        self.0.editing.load(Ordering::Relaxed)
    }
}

/// Ends once the command is to end, with its exit code: as a shell gives it
/// for the signal.
#[cfg(unix)]
fn ends(given_out: GivenOut) -> io::Result<impl Future<Output = i32> + Send + 'static> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut quit = signal(SignalKind::quit())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    Ok(async move {
        loop {
            let (code, of_the_editor) = tokio::select! {
                _ = interrupt.recv() => (130, true),
                _ = quit.recv() => (131, true),
                _ = terminate.recv() => (143, false),
                _ = hangup.recv() => (129, false),
            };
            if !(of_the_editor && given_out.editing()) {
                return code;
            }
        }
    })
}

#[cfg(windows)]
fn ends(given_out: GivenOut) -> io::Result<impl Future<Output = i32> + Send + 'static> {
    use tokio::signal::windows as signal;
    let mut interrupt = signal::ctrl_c()?;
    let mut quit = signal::ctrl_break()?;
    let mut close = signal::ctrl_close()?;
    let mut logoff = signal::ctrl_logoff()?;
    let mut shutdown = signal::ctrl_shutdown()?;
    Ok(async move {
        loop {
            let of_the_editor = tokio::select! {
                _ = interrupt.recv() => true,
                _ = quit.recv() => true,
                _ = close.recv() => false,
                _ = logoff.recv() => false,
                _ = shutdown.recv() => false,
            };
            if !(of_the_editor && given_out.editing()) {
                return 130;
            }
        }
    })
}
