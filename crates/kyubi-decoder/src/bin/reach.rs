// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stand-in for a decoder that was taken over: it confines itself as
//! `kyubi-decoder` does and then tries everything a taken-over process would
//! want, once from its first thread and once from one started before.
//! `tests/it/confinement.rs` starts it both confined and free, since an
//! attempt that fails in a free process proves nothing.
//!
//! `kyubi-decoder-reach confined|free <memory> <file> <new file> <address>`,
//! and on Windows `--parent <process>`.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::mpsc;

use kyubi_platform::{Attempts, Reach, confine_self, reach};

/// Longer than any answer: the process takes this much memory at the end.
const TOO_MUCH: usize = 2 << 30;

fn say(line: &str) {
    let mut out = std::io::stdout();
    let _closed = writeln!(out, "{line}");
    let _closed = out.flush();
}

fn told(who: &str, reach: Reach) {
    say(&format!("{who} {reach:?}"));
}

fn main() -> ExitCode {
    // No message of a panic goes anywhere, and none reads a file for it.
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, memory, file, new_file, address, ..] = args.as_slice() else {
        return ExitCode::SUCCESS;
    };
    let (Ok(memory), Ok(address), Ok(mut attempts)) =
        (memory.parse(), address.parse(), Attempts::usual())
    else {
        return ExitCode::FAILURE;
    };
    attempts.files.push(file.into());
    attempts.new_file = new_file.into();
    attempts.address = Some(address);

    let (go, started) = mpsc::channel::<()>();
    let theirs = attempts.clone();
    let (up, running) = mpsc::channel::<()>();
    let earlier = std::thread::spawn(move || {
        let _up = up.send(());
        let _go = started.recv();
        reach(&theirs)
    });
    let _runs = running.recv();
    if mode == "confined"
        && let Err(e) = confine_self(memory)
    {
        say(&format!("not confined: {e}"));
        return ExitCode::FAILURE;
    }
    told("first", reach(&attempts));
    let _gone = go.send(());
    match earlier.join() {
        Ok(reach) => told("earlier", reach),
        Err(_) => say("earlier panicked"),
    }
    let mut much: Vec<u8> = Vec::new();
    say(if much.try_reserve_exact(TOO_MUCH).is_ok() {
        "memory unlimited"
    } else {
        "memory limited"
    });
    ExitCode::SUCCESS
}
