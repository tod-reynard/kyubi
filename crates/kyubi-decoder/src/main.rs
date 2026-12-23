// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`, the process that decodes received pictures for kyubi
//! (D841, D850). It gives up everything it could reach, says what it could
//! still reach, and then answers questions until its input ends. It writes
//! nothing but those answers: no log, no message of a panic, since either
//! could quote a file.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::sync::{Arc, Barrier, Mutex, PoisonError, mpsc};

use kyubi_core::decoding::{MOST_FILE_BYTES, MOST_IN_HAND};
use kyubi_decoder::wire::{Head, Hello, Question};
use kyubi_decoder::{MEMORY, decode};
use kyubi_platform::{Attempts, confine_self, reach};

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    // Threads come first, up and running: none can start once the process is
    // confined.
    let Ok(work) = workers() else {
        return ExitCode::FAILURE;
    };
    let Ok(attempts) = Attempts::usual() else {
        return ExitCode::FAILURE;
    };
    if confine_self(MEMORY).is_err() {
        return ExitCode::FAILURE;
    }
    let reach = reach(&attempts);
    if Hello::of(reach).write(&mut io::stdout().lock()).is_err() {
        return ExitCode::FAILURE;
    }
    // Ends when kyubi closes the pipe, or with kyubi.
    while let Ok(job) = next(&mut io::stdin().lock()) {
        if work.send(job).is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// A question and its file, or none when there was no memory for the file.
type Job = (Question, Option<Vec<u8>>);

fn next(from: &mut impl Read) -> io::Result<Job> {
    let question = Question::read(from)?;
    if question.bytes > MOST_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut file = from.take(question.bytes);
    let len = usize::try_from(question.bytes).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(len).is_err() {
        io::copy(&mut file, &mut io::sink())?;
        return Ok((question, None));
    }
    file.read_to_end(&mut bytes)?;
    if bytes.len() == len {
        Ok((question, Some(bytes)))
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Starts a thread for each picture that may be in hand, and waits until
/// each runs (B860).
fn workers() -> io::Result<mpsc::Sender<Job>> {
    let (work, jobs) = mpsc::channel::<Job>();
    let jobs = Arc::new(Mutex::new(jobs));
    let runs = Arc::new(Barrier::new(MOST_IN_HAND as usize + 1));
    for _ in 0..MOST_IN_HAND {
        let jobs = Arc::clone(&jobs);
        let running = Arc::clone(&runs);
        std::thread::Builder::new().spawn(move || {
            running.wait();
            loop {
                let job = jobs.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok((question, bytes)) = job else { return };
                if answer(question, bytes).is_err() {
                    return;
                }
            }
        })?;
    }
    runs.wait();
    Ok(work)
}

fn answer(question: Question, bytes: Option<Vec<u8>>) -> io::Result<()> {
    // A decoder that panics refuses its file. Nothing of it is used again.
    let image = catch_unwind(AssertUnwindSafe(|| {
        decode(question.kind, question.side, &bytes?)
    }))
    .unwrap_or(None);
    let head = Head {
        id: question.id,
        size: image.as_ref().map(image::RgbaImage::dimensions),
    };
    let mut out = io::stdout().lock();
    head.write(&mut out)?;
    if let Some(image) = image {
        out.write_all(image.as_raw())?;
    }
    out.flush()
}
