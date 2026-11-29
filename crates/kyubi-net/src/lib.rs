// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one HTTP client constructor, which carries out `kyubi-core`'s egress
//! decisions (D16, D20;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-one-http-client-constructor)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]

use kyubi_core as _;
use reqwest as _;
use secrecy as _;
use thiserror as _;
use tokio as _;
use tracing as _;
use zeroize as _;
