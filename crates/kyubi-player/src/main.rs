// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-player`, the process that plays one received video or sound for
//! kyubi (D841, D851). It gives up everything it could reach, says what it
//! could still reach, and then answers questions about its file until kyubi
//! is gone. With the argument `still` it decodes one HEIC or AVIF picture
//! instead, and ends (D856). It writes nothing but those answers: no log, no
//! message of a panic, since either could quote the file.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(ffmpeg)]
mod ffmpeg;
#[cfg(ffmpeg)]
mod serve;
#[cfg(ffmpeg)]
mod still;
#[cfg(ffmpeg)]
mod turn;

use std::io;
#[cfg(not(ffmpeg))]
use std::io::Write as _;
use std::process::ExitCode;

use kyubi_decoder::wire::Hello;
use kyubi_platform::{Attempts, STARTED_BY_REACH, confine_self, reach};
use kyubi_player::{ALLOWANCE, STILL, STILL_ALLOWANCE};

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
    let still = std::env::args_os().nth(1).is_some_and(|arg| arg == STILL);
    let allowance = if still { STILL_ALLOWANCE } else { ALLOWANCE };
    if confine_self(allowance).is_err() {
        return ExitCode::FAILURE;
    }
    let hello = Hello::of(reach(&attempts));
    // An error is kyubi gone, or a question that is none. There is nobody to
    // tell.
    let serve = if still { serve_still } else { serve };
    match hello.write(&mut io::stdout().lock()).and_then(|()| serve()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(ffmpeg)]
fn serve() -> io::Result<()> {
    serve::serve()
}

#[cfg(ffmpeg)]
fn serve_still() -> io::Result<()> {
    still::serve()
}

#[cfg(not(ffmpeg))]
fn serve_still() -> io::Result<()> {
    kyubi_decoder::serve(|_, _| None)
}

/// Without FFmpeg it plays nothing: this program was built to be checked, not
/// to be used (build.rs).
#[cfg(not(ffmpeg))]
fn serve() -> io::Result<()> {
    use kyubi_player::wire::{Ask, Reply};
    loop {
        Ask::read(&mut io::stdin().lock())?;
        let mut out = io::stdout().lock();
        Reply::Refused.write(&mut out)?;
        out.flush()?;
    }
}
