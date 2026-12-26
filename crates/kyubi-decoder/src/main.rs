// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`, the process that decodes one received picture for kyubi
//! (D841, D850). It gives up everything it could reach, says what it could
//! still reach, waits for a file, answers and ends. One that was started for
//! an animation goes on answering for its frames (D752). It writes nothing but
//! that answer: no log, no message of a panic, since either could quote a
//! file.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Read, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use kyubi_core::decoding::MOST_FILE_BYTES;
use kyubi_decoder::wire::{FilmOpened, FrameHead, FrameQuestion, Head, Hello, Question};
use kyubi_decoder::{Decoded, FILM, FILM_MEMORY, FILM_PROCESSOR, MEMORY, PROCESSOR, decode, film};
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
fn serve() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let question = Question::read(&mut input)?;
    let file = read_file(&mut input, question.bytes)?;
    // A decoder that panics refuses its file. Nothing of it is used again.
    let decoded = catch_unwind(AssertUnwindSafe(|| {
        decode(question.kind, question.side, &file)
    }))
    .unwrap_or(None);
    let mut out = io::stdout().lock();
    match decoded {
        Some(Decoded { image, moves }) => {
            let (width, height) = image.dimensions();
            Head::Picture {
                width,
                height,
                moves,
            }
            .write(&mut out)?;
            out.write_all(image.as_raw())?;
        }
        None => Head::Refused.write(&mut out)?,
    }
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
    let len = usize::try_from(bytes).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut file = Vec::new();
    file.try_reserve_exact(len)
        .map_err(|_none| io::ErrorKind::OutOfMemory)?;
    input.take(bytes).read_to_end(&mut file)?;
    if file.len() != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(file)
}
