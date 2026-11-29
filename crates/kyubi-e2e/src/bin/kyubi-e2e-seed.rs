// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Seeds the throwaway local homeserver for kyubi's end-to-end tests
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#end-to-end-matrix-tests)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(dead_code_pub_in_binary)]

use kyubi_e2e_peer as _;

/// Exits with failure: there is nothing to run until the crate's milestone.
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
