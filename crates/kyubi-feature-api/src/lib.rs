// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract every feature module implements: `FeatureModule`, `Gate` and
//! the registries ([features-and-mscs.md](../../docs/features-and-mscs.md)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::missing_errors_doc)]
#![warn(clippy::iter_over_hash_type)]

use gpui as _;
use inventory as _;
use kyubi_core as _;
use kyubi_matrix as _;
use kyubi_settings as _;
use ruma as _;
use schemars as _;
use serde as _;
use serde_json as _;
