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

#[derive(Parser, Debug)]
struct Args {
    /// The SOCKS port to report in the `listening` event.
    #[arg(long)]
    report_port: u16,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        r#"{{"type":"listening","port":{},"protocol":1}}"#,
        args.report_port
    )?;
    writeln!(
        out,
        r#"{{"type":"bootstrap","frac":1.0,"ready":true,"blocked":null,"text":"done"}}"#
    )?;
    out.flush()?;
    drop(out);
    // Read and ignore the GUI's messages (configure, add_client) until EOF.
    for line in std::io::stdin().lock().lines() {
        if line.is_err() {
            break;
        }
    }
    Ok(())
}
