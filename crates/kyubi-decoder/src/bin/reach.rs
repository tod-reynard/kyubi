// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stand-in for a decoder that was taken over: it confines itself as
//! `kyubi-decoder` does and then tries everything a taken-over process would
//! want, once from its first thread and once from one started before. With
//! `threads` it may start more, and tries from one of those too.
//! `tests/it/confinement.rs` starts it both confined and free, since an
//! attempt that fails in a free process proves nothing.
//!
//! `kyubi-decoder-reach confined|threads|free <memory> <file> <new file> <address>`,
//! and on Windows `--parent <process>`.
//!
//! `kyubi-decoder-reach overflows|aborts|spins <memory>` confines itself,
//! says so, and then does that.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use kyubi_platform::{Allowance, Attempts, Reach, confine_self, reach};

/// Longer than any answer: the process takes this much memory at the end.
const TOO_MUCH: usize = 2 << 30;

const fn allowance(memory: u64, threads: bool) -> Allowance {
    Allowance {
        memory,
        processor: Duration::from_secs(2),
        threads,
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout();
    let _closed = writeln!(out, "{line}");
    let _closed = out.flush();
}

fn told(who: &str, reach: Reach) {
    say(&format!("{who} {reach:?}"));
}

/// Falls over as `mode` says, once confined. The end is the system's to make.
fn fall(mode: &str, memory: &str) -> ExitCode {
    if !memory
        .parse()
        .is_ok_and(|memory| confine_self(allowance(memory, false)).is_ok())
    {
        return ExitCode::FAILURE;
    }
    say("confined");
    match mode {
        "overflows" => {
            let _depth = deeper(1);
        }
        "aborts" => std::process::abort(),
        "spins" => loop {
            std::hint::spin_loop();
        },
        _ => {}
    }
    ExitCode::SUCCESS
}

/// Calls itself until its stack is used up.
#[expect(unconditional_recursion, reason = "the stack's end is a fault")]
fn deeper(depth: u64) -> u64 {
    let here = std::hint::black_box([depth; 512]);
    deeper(depth + 1) + here[usize::from(depth.is_multiple_of(2))]
}

fn main() -> ExitCode {
    // No message of a panic goes anywhere, and none reads a file for it.
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [mode, memory] | [mode, memory, _, _] = args.as_slice() {
        return fall(mode, memory);
    }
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
    let threads = mode == "threads";
    if (threads || mode == "confined")
        && let Err(e) = confine_self(allowance(memory, threads))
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
    if threads {
        let later = std::thread::Builder::new().spawn(move || reach(&attempts));
        match later.map(std::thread::JoinHandle::join) {
            Ok(Ok(reach)) => told("later", reach),
            Ok(Err(_)) => say("later panicked"),
            Err(_) => say("no later thread"),
        }
    }
    let mut much: Vec<u8> = Vec::new();
    say(if much.try_reserve_exact(TOO_MUCH).is_ok() {
        "memory unlimited"
    } else {
        "memory limited"
    });
    ExitCode::SUCCESS
}
