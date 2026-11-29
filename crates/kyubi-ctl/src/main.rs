// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dev-only shell command that drives a development build of kyubi (D25;
//! [testing-and-automation.md](../../docs/testing-and-automation.md#subcommands)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(dead_code_pub_in_binary)]

use clap as _;
use interprocess as _;
use kyubi_automation_proto as _;
use kyubi_e2e_peer as _;
use serde_json as _;
use tokio as _;
use xa11y as _;

/// Exits with failure: there is nothing to run until the crate's milestone.
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
