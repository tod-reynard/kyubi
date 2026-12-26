// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`, the process that decodes one received picture for kyubi
//! (D841, D850). It gives up everything it could reach, says what it could
//! still reach, waits for a file, answers and ends. It writes nothing but
//! that answer: no log, no message of a panic, since either could quote a
//! file.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Read as _, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use kyubi_core::decoding::MOST_FILE_BYTES;
use kyubi_decoder::wire::{Head, Hello, Question, Wanted};
use kyubi_decoder::{Drawing, MEMORY, PROCESSOR, Says, decode, draw};
use kyubi_platform::{Attempts, STARTED_BY_REACH, confine_self, reach};

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    // Started by one that is not confined: a report of this one's would
    // stand for that one's, whose output it shares.
    if std::env::args_os().any(|arg| arg == STARTED_BY_REACH) {
        return ExitCode::SUCCESS;
    }
    let Ok(attempts) = Attempts::usual() else {
        return ExitCode::FAILURE;
    };
    if confine_self(MEMORY, PROCESSOR).is_err() {
        return ExitCode::FAILURE;
    }
    let hello = Hello::of(reach(&attempts));
    // An error is kyubi gone, or done with this process before it had a
    // file. There is nobody to tell.
    match hello.write(&mut io::stdout().lock()).and_then(|()| serve()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Reads the one file and answers.
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where these run (D850)"
)]
fn serve() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let question = Question::read(&mut input)?;
    if question.bytes > MOST_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let len = usize::try_from(question.bytes).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut file = Vec::new();
    file.try_reserve_exact(len)
        .map_err(|_none| io::ErrorKind::OutOfMemory)?;
    input.take(question.bytes).read_to_end(&mut file)?;
    if file.len() != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    // A decoder that panics refuses its file. Nothing of it is used again.
    let drawn = catch_unwind(AssertUnwindSafe(|| match question.wanted {
        Wanted::Picture(kind) => decode(kind, question.side, &file).map(|image| Drawing {
            image,
            says: Says::default(),
        }),
        Wanted::Drawing(palette) => draw(question.side, &palette, &file),
    }))
    .unwrap_or(None);
    let mut out = io::stdout().lock();
    let size = drawn.as_ref().map(|drawn| drawn.image.dimensions());
    let says = drawn.as_ref().map_or_default(|drawn| drawn.says);
    Head { size, says }.write(&mut out)?;
    if let Some(drawn) = drawn {
        out.write_all(drawn.image.as_raw())?;
    }
    out.flush()
}
