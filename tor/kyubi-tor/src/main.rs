// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Tor helper: arti behind a local SOCKS5 bridge, one isolated client per
//! account (D5, D6; [privacy-and-security.md](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![warn(dead_code_pub_in_binary)]

use anyhow as _;
use arti_client as _;
use kyubi_socks as _;
use rustls as _;
use secrecy as _;
use tokio as _;
use tracing as _;
use tracing_subscriber as _;
use zeroize as _;

/// Exits with failure: there is nothing to run until the crate's milestone.
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
