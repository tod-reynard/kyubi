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

use std::io::{self, Read as _, Write as _};
use std::time::Duration;

use kyubi_core::decoding::PROTOCOL;
use kyubi_decoder::Says;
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
    let mut file = String::new();
    if let Ok(question) = Question::read(&mut input)
        && input.take(question.bytes).read_to_string(&mut file).is_ok()
    {
        act(question.side, &file);
    }
}

fn act(side: u32, file: &str) {
    let pixel = [1, 2, 3, 255];
    let send = |size, pixels: &[u8]| {
        let mut out = io::stdout().lock();
        let says = Says::default();
        let _closed = Head { size, says }.write(&mut out);
        let _closed = out.write_all(pixels);
        let _closed = out.flush();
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
