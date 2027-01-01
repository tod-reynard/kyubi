// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stand-in for a decoding process that was taken over and lies to
//! kyubi, or falls over. What it does with a file is written in the file,
//! and its one argument says how it reports. `tests/it/client.rs` starts it.
//!
//! `kyubi-decoder-hostile honest|silent|old|reaches|unknown`

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
#![expect(
    clippy::disallowed_methods,
    reason = "a stand-in for a process that hangs"
)]

use std::io::{self, Read as _, StdinLock, Write as _};
use std::time::Duration;

use kyubi_core::decoding::PROTOCOL;
use kyubi_decoder::wire::{FilmOpened, FrameHead, FrameQuestion, Head, Hello, Question, Wanted};
use kyubi_decoder::{FILM, Says};

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mode = std::env::args().nth(1).unwrap_or_default();
    let (protocol, reached) = match mode.as_str() {
        "honest" => (PROTOCOL, 0),
        "old" => (PROTOCOL.wrapping_sub(1), 0),
        "reaches" => (PROTOCOL, 1),
        "unknown" => (PROTOCOL, 0x80),
        _ => return,
    };
    let hello = Hello { protocol, reached };
    let _closed = hello.write(&mut io::stdout().lock());
    let mut input = io::stdin().lock();
    let mut file = String::new();
    if std::env::args().any(|arg| arg == FILM) {
        let _closed = plays(&mut input);
        return;
    }
    if let Ok(question) = Question::read(&mut input)
        && input.take(question.bytes).read_to_string(&mut file).is_ok()
    {
        match question.wanted {
            Wanted::Picture(_, side) => act(side, false, &file),
            Wanted::Drawing(side, _) => act(side, true, &file),
            Wanted::Font(number) => act_font(number, &file),
        }
    }
}

fn answer(head: Head, follows: &[u8]) {
    let mut out = io::stdout().lock();
    let _closed = head.write(&mut out);
    let _closed = out.write_all(follows);
    let _closed = out.flush();
}

/// What it does where a font was asked for. The font it can give is the one
/// the test sent, in hexadecimal after a word.
fn act_font(number: u32, file: &str) {
    let (word, hex) = file.split_once(' ').unwrap_or((file, ""));
    let font: Vec<u8> = (0..hex.len() / 2)
        .filter_map(|at| u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok())
        .collect();
    let length = font.len() as u64;
    match word {
        // Whatever the test sent, as if it were cleaned.
        "font" => answer(Head::File(length), &font),
        "picture" => {
            let head = Head::Picture {
                width: 1,
                height: 1,
                moves: false,
            };
            answer(head, &[number.to_le_bytes()[0]; 4]);
        }
        "empty" => answer(Head::File(0), &[]),
        "short" => answer(Head::File(length + 1), &font),
        "endless" => answer(Head::File(u64::MAX), &font),
        _ => act(number, false, word),
    }
}

fn act(side: u32, drawn: bool, file: &str) {
    let pixel = [1, 2, 3, 255];
    let send = |size: Option<(u32, u32)>, pixels: &[u8]| {
        let head = size.map_or(Head::Refused, |(width, height)| {
            if drawn {
                Head::Drawing(width, height, Says::default())
            } else {
                Head::Picture {
                    width,
                    height,
                    moves: false,
                }
            }
        });
        answer(head, pixels);
    };
    match file {
        "fine" => send(Some((1, 1)), &pixel),
        // Long enough for others to come and go.
        "slow" => {
            std::thread::sleep(Duration::from_millis(500));
            send(Some((1, 1)), &pixel);
        }
        "refuse" => send(None, &[]),
        "hang" => std::thread::sleep(Duration::from_secs(600)),
        // Wider than was asked, with every pixel it names.
        "wide" => send(Some((side + 1, 1)), &pixel.repeat(side as usize + 1)),
        "nothing" => send(Some((0, 0)), &[]),
        "endless" => send(Some((u32::MAX, u32::MAX)), &pixel),
        "short" => send(Some((2, 1)), &pixel),
        "babble" => {
            let _closed = io::stdout().lock().write_all(&[9; 64]);
        }
        // The size a drawing must have, and one it must not, smaller though it is.
        "drawn" => send(Some((side, 1)), &pixel.repeat(side as usize)),
        "narrow" => send(Some((side - 1, 1)), &pixel.repeat(side as usize - 1)),
        // Goes on after its answer.
        "more" => send(Some((1, 1)), &pixel.repeat(1 << 20)),
        // Everything else, "end" among them, ends without an answer.
        _ => {}
    }
}

/// Plays the animation whose file says what to do, in two words: what it is
/// opened as, and what comes of its second frame.
fn plays(input: &mut StdinLock<'_>) -> io::Result<()> {
    let mut len = [0; 8];
    input.read_exact(&mut len)?;
    let mut file = String::new();
    input
        .by_ref()
        .take(u64::from_le_bytes(len))
        .read_to_string(&mut file)?;
    let (opens, second) = file.split_once(' ').unwrap_or((&file, "fine"));
    let mut out = io::stdout().lock();
    let of = |width, height| FilmOpened::Plays { width, height };
    match opens {
        "fine" => of(4, 2),
        "still" => FilmOpened::Still,
        "refuse" => FilmOpened::Refused,
        "large" => FilmOpened::TooLarge,
        // Sizes that no animation may have.
        "nothing" => of(0, 4),
        "endless" => of(u32::MAX, u32::MAX),
        "many" => of(3841, 2160),
        "long" => of(8193, 1),
        "hang" => {
            std::thread::sleep(Duration::from_secs(600));
            return Ok(());
        }
        "babble" => return out.write_all(&[9; 64]),
        _ => return Ok(()),
    }
    .write(&mut out)?;
    out.flush()?;
    let frame = |out: &mut io::StdoutLock<'_>, asked: FrameQuestion, stated_ms| {
        FrameHead::Frame { stated_ms }.write(out)?;
        out.write_all(&[7; 4].repeat((asked.width * asked.height) as usize))
    };
    let mut asked_before = 0;
    while let Some(asked) = FrameQuestion::read(input)? {
        asked_before += 1;
        if asked_before != 2 {
            frame(&mut out, asked, 0)?;
            out.flush()?;
            continue;
        }
        match second {
            "fine" => frame(&mut out, asked, u32::MAX)?,
            "ended" => FrameHead::Ended.write(&mut out)?,
            "failed" => FrameHead::Failed.write(&mut out)?,
            "short" => {
                FrameHead::Frame { stated_ms: 40 }.write(&mut out)?;
                return out.write_all(&[7; 4]);
            }
            "babble" => out.write_all(&[9; 64])?,
            "hang" => std::thread::sleep(Duration::from_secs(600)),
            _ => return Ok(()),
        }
        out.flush()?;
    }
    Ok(())
}
