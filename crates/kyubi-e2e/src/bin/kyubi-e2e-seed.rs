// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Seeds the throwaway local homeserver for kyubi's end-to-end tests and
//! writes the fixture file
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#a-throwaway-local-homeserver)).
//!
//! `just e2e` and `just e2e-up` run it; it also answers the two port
//! questions the recipes ask, so the live port has one definition
//! ([`kyubi_e2e_peer::live_port`]).

#![forbid(unsafe_code)]
#![warn(dead_code_pub_in_binary)]

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use kyubi_e2e_peer::scenario::{self, Scenario};

#[derive(Parser)]
#[command(
    name = "kyubi-e2e-seed",
    about = "Seed the end-to-end harness homeserver"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Register the scenario's users, create its rooms and write the fixture.
    Seed {
        /// The homeserver, `http://127.0.0.1:<port>`.
        #[arg(long)]
        homeserver: String,
        /// The server's registration token.
        #[arg(long)]
        token: String,
        /// The run ID every localpart ends with: lower-case letters and digits.
        #[arg(long)]
        run_id: String,
        /// The scenario, `e2e/scenarios/<scenario>.toml`.
        #[arg(long, default_value = "default")]
        scenario: String,
        /// Where to write the fixture file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Print this worktree's fixed loopback port for live sessions.
    LivePort,
    /// Print a loopback port that is free now, for one test run.
    FreePort,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::LivePort => Ok(kyubi_e2e_peer::live_port().to_string()),
        Command::FreePort => free_port(),
        Command::Seed {
            homeserver,
            token,
            run_id,
            scenario,
            out,
        } => seed(&homeserver, &token, &run_id, &scenario, &out),
    };
    match result {
        Ok(line) => {
            let _ignored = writeln!(std::io::stdout().lock(), "{line}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            let _ignored = writeln!(std::io::stderr().lock(), "kyubi-e2e-seed: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn free_port() -> anyhow::Result<String> {
    let listener =
        std::net::TcpListener::bind(("127.0.0.1", 0)).context("could not bind a loopback port")?;
    Ok(listener.local_addr()?.port().to_string())
}

/// Seeds `e2e/scenarios/<scenario>.toml` of this worktree
/// ([`kyubi_e2e_peer::scenario`]) and writes its fixture.
fn seed(
    homeserver: &str,
    token: &str,
    run_id: &str,
    scenario: &str,
    out: &std::path::Path,
) -> anyhow::Result<String> {
    let spec = Scenario::read(&scenario::scenarios_dir(), scenario)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("could not start the tokio runtime")?;
    let fixture = runtime.block_on(scenario::seed(&spec, homeserver, token, run_id))?;
    fixture.write(out).context("could not write the fixture")?;
    Ok(format!(
        "{{\"seeded\":true,\"run_id\":\"{run_id}\",\"scenario\":\"{scenario}\",\"users\":{},\"rooms\":{}}}",
        fixture.users.len(),
        fixture.rooms.len()
    ))
}
