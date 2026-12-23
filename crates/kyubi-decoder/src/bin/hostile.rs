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
    clippy::exit,
    reason = "a stand-in for a process that hangs or ends in the middle"
)]

use std::io::{self, Read as _, Write as _};
use std::time::Duration;

use kyubi_core::decoding::PROTOCOL;
use kyubi_decoder::wire::{Head, Hello, Question};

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
    while let Ok(question) = Question::read(&mut input) {
        let mut file = String::new();
        let mut bytes = (&mut input).take(question.bytes);
        if bytes.read_to_string(&mut file).is_err() {
            return;
        }
        std::thread::spawn(move || act(question, &file));
    }
}

fn act(Question { id, side, .. }: Question, file: &str) {
    let pixel = [1, 2, 3, 255];
    let send = |id, size, pixels: &[u8]| {
        let mut out = io::stdout().lock();
        let _closed = Head { id, size }.write(&mut out);
        let _closed = out.write_all(pixels);
        let _closed = out.flush();
    };
    match file {
        "fine" => send(id, Some((1, 1)), &pixel),
        // Long enough for a file sent after it to end the process.
        "slow" => {
            std::thread::sleep(Duration::from_millis(500));
            send(id, Some((1, 1)), &pixel);
        }
        "refuse" => send(id, None, &[]),
        "end" => std::process::exit(0),
        "hang" => std::thread::sleep(Duration::from_secs(600)),
        // Wider than was asked, with every pixel it names.
        "wide" => send(id, Some((side + 1, 1)), &pixel.repeat(side as usize + 1)),
        "nothing" => send(id, Some((0, 0)), &[]),
        "endless" => send(id, Some((u32::MAX, u32::MAX)), &pixel),
        "short" => {
            send(id, Some((2, 1)), &pixel);
            std::process::exit(0);
        }
        "stranger" => send(id + 1, Some((1, 1)), &pixel),
        "twice" => {
            send(id, Some((1, 1)), &pixel);
            send(id, Some((1, 1)), &pixel);
        }
        _ => {}
    }
}
