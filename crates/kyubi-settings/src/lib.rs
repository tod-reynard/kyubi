// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings registry, per-scope schemas, lossless JSONC, YAML and TOML
//! editing and file watching ([configuration.md](../../docs/configuration.md)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]
#![warn(clippy::iter_over_hash_type)]

use inventory as _;
use jsonc_parser as _;
use jsonschema as _;
use kyubi_core as _;
use kyubi_settings_macros as _;
use notify as _;
use notify_debouncer_full as _;
use schemars as _;
use serde as _;
use serde_json as _;
use serde_path_to_error as _;
use serde_saphyr as _;
use thiserror as _;
use toml_edit as _;
use tracing as _;
use yaml_edit as _;
