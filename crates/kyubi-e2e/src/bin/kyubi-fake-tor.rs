// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-fake-tor`: a stand-in for the `kyubi-tor` helper in the
//! network-leak harness and the fault-injection tests
//! ([testing-and-automation.md](../../../../docs/testing-and-automation.md#10-fault-injection)).
//!
//! It never starts arti and never contacts the Tor network (D44). It
//! prints the helper protocol's `listening` event with the port it is told
//! to report (the fake SOCKS recorder's), then a `bootstrap` event with
//! `ready: true`, as newline-delimited JSON on stdout
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#the-kyubi-tor-helper)),
//! and exits when stdin reaches EOF, as the real helper does.

use std::io::{BufRead, Write};

use clap::Parser;

/// The supervisor's arguments, which the fake accepts and ignores, and the
/// port it is to report, which the harness adds.
#[derive(Parser, Debug)]
struct Args {
    /// The SOCKS port to report in the `listening` event.
    #[arg(long)]
    report_port: u16,
    /// arti's state directory; unused.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// arti's cache directory; unused.
    #[arg(long)]
    cache_dir: Option<std::path::PathBuf>,
    /// The port hint: the supervisor's last port, or 0 for the first
    /// instance.
    #[arg(long)]
    port_hint: Option<u16>,
    /// Exit with code 1 this many milliseconds after reporting ready, as
    /// arti does when the consensus marks its version obsolete. For the
    /// supervisor's restart tests.
    #[arg(long)]
    exit_after_ready_ms: Option<u64>,
    /// Exit only as the first instance (port hint 0).
    #[arg(long)]
    exit_only_first: bool,
    /// Report the port hint plus one when there is a hint, as a helper does
    /// whose old port was taken.
    #[arg(long)]
    move_port: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let hint = args.port_hint.unwrap_or(0);
    let port = if args.move_port && hint != 0 {
        hint.wrapping_add(1)
    } else {
        args.report_port
    };
    let exit_after = args
        .exit_after_ready_ms
        .filter(|_| !args.exit_only_first || hint == 0);
    let mut out = std::io::stdout().lock();
    writeln!(out, r#"{{"type":"listening","port":{port},"protocol":1}}"#)?;
    out.flush()?;
    // Read the supervisor's messages until stdin ends; once `configure`
    // arrives, report ready, as the real helper does after its bootstrap.
    let mut ready = false;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !ready && line.contains(r#""type":"configure""#) {
            writeln!(
                out,
                r#"{{"type":"bootstrap","frac":1.0,"ready":true,"blocked":null,"text":"done"}}"#
            )?;
            out.flush()?;
            ready = true;
            if let Some(ms) = exit_after {
                exit_later(ms);
            }
        }
    }
    Ok(())
}

/// Exits the process with code 1 after `ms` milliseconds, from a thread,
/// while the main thread keeps reading stdin.
fn exit_later(ms: u64) {
    std::thread::spawn(move || {
        // A timed wait on a channel nobody sends on: the delay, without a
        // blocking sleep.
        let (_keep, wait) = std::sync::mpsc::channel::<()>();
        let _timed_out = wait.recv_timeout(std::time::Duration::from_millis(ms));
        #[expect(
            clippy::exit,
            reason = "the fake helper exits abruptly, as arti's exit(1) does"
        )]
        std::process::exit(1);
    });
}
