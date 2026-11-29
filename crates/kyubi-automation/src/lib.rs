// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dev-only automation endpoint that `kyubi-ctl` drives (D25;
//! [testing-and-automation.md](../../docs/testing-and-automation.md#live-automation-of-the-running-app)). Never part of a release build.
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]

#[cfg(not(debug_assertions))]
compile_error!("kyubi-automation is dev-only and never part of a release build (D25)");

use gpui as _;
use interprocess as _;
use kyubi_automation_proto as _;
use kyubi_core as _;
use kyubi_feature_api as _;
use kyubi_matrix as _;
use kyubi_ui as _;
use schemars as _;
use serde_json as _;
use tokio as _;
