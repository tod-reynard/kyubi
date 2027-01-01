// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confined process's side of a question: one file, one answer.

use std::io::{self, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};

use kyubi_core::decoding::MOST_FILE_BYTES;

use crate::wire::{Head, Question, Wanted, read_exactly};
use crate::{Decoded, Drawing};

/// What came of a file.
#[derive(Debug)]
pub enum Answer {
    /// The picture in it.
    Picture(Decoded),
    /// The drawing it is.
    Drawing(Drawing),
    /// The cleaned file.
    File(Vec<u8>),
}

/// Reads the one file this process is started for from its input, and
/// answers with what `decode` makes of it. Only a confined process calls
/// this.
///
/// # Errors
///
/// When kyubi is gone, or done with this process before it had a file.
pub fn serve(decode: impl Fn(Wanted, &[u8]) -> Option<Answer>) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let question = Question::read(&mut input)?;
    if question.bytes > MOST_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let file = read_exactly(&mut input, question.bytes)?;
    // A decoder that panics refuses its file. Nothing of it is used again.
    let answer = catch_unwind(AssertUnwindSafe(|| decode(question.wanted, &file)))
        .ok()
        .flatten();
    let (head, answer) = match answer {
        Some(Answer::Picture(Decoded { image, moves })) => {
            let (width, height) = image.dimensions();
            let head = Head::Picture {
                width,
                height,
                moves,
            };
            (head, image.into_raw())
        }
        Some(Answer::Drawing(Drawing { image, says })) => {
            let (width, height) = image.dimensions();
            (Head::Drawing(width, height, says), image.into_raw())
        }
        Some(Answer::File(file)) => (Head::File(file.len() as u64), file),
        None => (Head::Refused, Vec::new()),
    };
    let mut out = io::stdout().lock();
    head.write(&mut out)?;
    out.write_all(&answer)?;
    out.flush()
}
