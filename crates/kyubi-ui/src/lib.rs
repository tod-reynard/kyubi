// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's GPUI views: the workspace, panels, room list, timeline, composer,
//! palette, themes and the keymap loader ([crate map](../../docs/architecture.md#crate-map)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

use eyeball_im as _;
use gpui as _;
use gpui_base as _;
use gpui_component as _;
use kyubi_core as _;
use kyubi_feature_api as _;
use kyubi_matrix as _;
use kyubi_settings as _;
use thiserror as _;
use tracing as _;
