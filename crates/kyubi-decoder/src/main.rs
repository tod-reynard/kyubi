// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`, the process that decodes one received picture for kyubi,
//! or cleans one font of a theme (D841, D850, D1005). It gives up everything it could reach, says what it could
//! still reach, waits for a file, answers and ends. It writes nothing but
//! that answer: no log, no message of a panic, since either could quote a
//! file.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use kyubi_core::decoding::MOST_FILE_BYTES;
use kyubi_decoder::wire::{Head, Hello, Question, Wanted, read_exactly};
use kyubi_decoder::{MEMORY, PROCESSOR, clean_font, decode, draw};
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
    let file = read_exactly(&mut input, question.bytes)?;
    // A decoder that panics refuses its file. Nothing of it is used again.
    let (head, answer) = catch_unwind(AssertUnwindSafe(|| match question.wanted {
        Wanted::Picture(kind, side) => decode(kind, side, &file).map(|image| {
            (
                Head::Picture(image.width(), image.height()),
                image.into_raw(),
            )
        }),
        Wanted::Drawing(side, palette) => draw(side, &palette, &file).map(|drawn| {
            let (width, height) = drawn.image.dimensions();
            (
                Head::Drawing(width, height, drawn.says),
                drawn.image.into_raw(),
            )
        }),
        Wanted::Font(number) => {
            clean_font(&file, number).map(|font| (Head::File(font.len() as u64), font))
        }
    }))
    .ok()
    .flatten()
    .unwrap_or((Head::Refused, Vec::new()));
    let mut out = io::stdout().lock();
    head.write(&mut out)?;
    out.write_all(&answer)?;
    out.flush()
}
