// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A confined process, for the programs that read what somebody else made:
//! `kyubi-decoder` (D850) and `kyubi-player` (D851).

use std::ffi::OsStr;
use std::io::{self, PipeReader, PipeWriter};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use kyubi_core::decoding::ProcessReport;
use kyubi_platform::{Confined, spawn_confined};

use crate::client::lock;
use crate::wire::Hello;

/// How long a process may take from its start to its report.
const TO_REPORT: Duration = Duration::from_secs(10);

/// A confined process that was started, and its pipes. Dropping it ends it.
#[derive(Debug)]
pub struct Process {
    /// Shared with the watch over how long it takes.
    confined: Arc<Mutex<Confined>>,
    /// What is written here it reads.
    pub input: PipeWriter,
    /// What it writes is read here. A hostile process may have written it.
    pub output: PipeReader,
}

impl Drop for Process {
    fn drop(&mut self) {
        lock(&self.confined).kill();
    }
}

impl Process {
    /// Starts `program`, which may take `memory` bytes.
    ///
    /// # Errors
    ///
    /// When it can't be started or confined.
    pub fn start(program: &Path, args: &[&OsStr], memory: u64) -> io::Result<Self> {
        let (confined, pipes) = spawn_confined(program, args, memory)?;
        Ok(Self {
            confined: Arc::new(Mutex::new(confined)),
            input: pipes.input,
            output: pipes.output,
        })
    }

    /// Whether it still runs.
    #[must_use]
    pub fn runs(&self) -> bool {
        lock(&self.confined).runs()
    }

    /// What ends it from another thread, that of a watch over its time.
    pub fn killer(&self) -> impl Fn() + Send + 'static {
        let confined = Arc::clone(&self.confined);
        move || lock(&confined).kill()
    }

    /// Runs `exchange` over the pipes, which ends at the latest when `limit`
    /// is over: the process is ended then, and both pipes with it. Says also
    /// whether it was.
    ///
    /// # Errors
    ///
    /// When nothing could watch the time, and nothing was exchanged.
    pub fn within<T>(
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
    #[must_use]
    pub fn report(&mut self) -> Option<ProcessReport> {
        self.within(TO_REPORT, |_, output| Hello::read(output))
            .ok()?
            .0
            .ok()
            .map(Hello::report)
    }
}
