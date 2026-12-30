// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`, the process that decodes one received picture for kyubi,
//! or cleans one font of a theme (D841, D850, D1005). It gives up everything it
//! could reach, says what it could still reach, waits for a file, answers and
//! ends. One that was started for an animation goes on answering for its
//! frames (D752). It writes nothing but
//! that answer: no log, no message of a panic, since either could quote a
//! file.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Read, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use kyubi_core::decoding::MOST_FILE_BYTES;
use kyubi_decoder::wire::{
    FilmOpened, FrameHead, FrameQuestion, Head, Hello, Question, Wanted, read_exactly,
};
use kyubi_decoder::{
    Decoded, FILM, FILM_MEMORY, FILM_PROCESSOR, MEMORY, PROCESSOR, clean_font, decode, draw, film,
};
use kyubi_media::MediaError;
use kyubi_media::animation::Answer;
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
    let plays = std::env::args_os().any(|arg| arg == FILM);
    let (memory, processor) = if plays {
        (FILM_MEMORY, FILM_PROCESSOR)
    } else {
        (MEMORY, PROCESSOR)
    };
    if confine_self(memory, processor).is_err() {
        return ExitCode::FAILURE;
    }
    let hello = Hello::of(reach(&attempts));
    // An error is kyubi gone, or done with this process before it had a
    // file. There is nobody to tell.
    let serve = if plays { serve_film } else { serve };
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
    let file = read_file(&mut input, question.bytes)?;
    // A decoder that panics refuses its file. Nothing of it is used again.
    let (head, answer) = catch_unwind(AssertUnwindSafe(|| match question.wanted {
        Wanted::Picture(kind, side) => decode(kind, side, &file).map(|decoded| {
            let Decoded { image, moves } = decoded;
            let (width, height) = image.dimensions();
            let head = Head::Picture {
                width,
                height,
                moves,
            };
            (head, image.into_raw())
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

/// Reads the one file, and answers with a frame of it for as long as it is
/// asked for one.
fn serve_film() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut len = [0; 8];
    input.read_exact(&mut len)?;
    let file = read_file(&mut input, u64::from_le_bytes(len))?;
    let opened = catch_unwind(|| film(file.into())).unwrap_or(Err(MediaError::Decode));
    let (answer, film) = match opened {
        Ok(Some(film)) => {
            let (width, height) = film.size();
            (FilmOpened::Plays { width, height }, Some(film))
        }
        Ok(None) => (FilmOpened::Still, None),
        Err(MediaError::Size) => (FilmOpened::TooLarge, None),
        Err(_) => (FilmOpened::Refused, None),
    };
    answer.write(&mut out)?;
    out.flush()?;
    let Some(mut film) = film else { return Ok(()) };
    while let Some(asked) = FrameQuestion::read(&mut input)? {
        let size = (asked.width, asked.height);
        // Nothing more is asked of a decoder that panicked: kyubi ends this
        // process on the answer.
        let answer = catch_unwind(AssertUnwindSafe(|| film.frame(asked.which, size)))
            .unwrap_or(Answer::Failed);
        match answer {
            Answer::Frame(shown) if shown.bgra.dimensions() == size => {
                let stated_ms = shown.stated_ms;
                FrameHead::Frame { stated_ms }.write(&mut out)?;
                out.write_all(shown.bgra.as_raw())?;
            }
            Answer::Ended => FrameHead::Ended.write(&mut out)?,
            Answer::Frame(_) | Answer::Failed => FrameHead::Failed.write(&mut out)?,
        }
        out.flush()?;
    }
    Ok(())
}

/// The `bytes` of a file from `input`.
fn read_file(input: &mut impl Read, bytes: u64) -> io::Result<Vec<u8>> {
    if bytes > MOST_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    read_exactly(input, bytes)
}
