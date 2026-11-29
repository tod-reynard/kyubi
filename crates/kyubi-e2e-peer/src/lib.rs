// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dev-only scripted Matrix peers and homeserver seeding for end-to-end tests
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#scripted-peers)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]

use matrix_sdk as _;
use tokio as _;
