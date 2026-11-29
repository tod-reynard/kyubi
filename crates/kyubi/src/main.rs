// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi, a keyboard-driven Matrix client: startup, wiring, the tokio runtime
//! and the window ([crate map](../../docs/architecture.md#crate-map)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![warn(dead_code_pub_in_binary)]

use anyhow as _;
use directories as _;
use gpui as _;
use gpui_platform as _;
use gpui_tokio as _;
#[cfg(feature = "automation")]
use kyubi_automation as _;
use kyubi_core as _;
use kyubi_feature_api as _;
use kyubi_matrix as _;
use kyubi_media as _;
use kyubi_net as _;
use kyubi_settings as _;
use kyubi_ui as _;
use miette as _;
use serde_json as _;
use tokio as _;
use tracing as _;
use tracing_subscriber as _;

/// Exits with failure: there is nothing to run until the crate's milestone.
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
