// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The build tier of the feature-module gate
//! ([features-and-mscs.md, Build tier](../../../docs/features-and-mscs.md#build-tier)).
//!
//! Each module is an optional dependency behind a Cargo feature
//! `feature-<name>`, and is named below under the matching `#[cfg]`, so
//! the linker keeps its `inventory` registration. No module crate exists
//! yet; each module's task adds its line here, its optional dependency and
//! its feature in `Cargo.toml`, and the feature to the default set when it
//! is planned for the release.

use kyubi_feature_api::registry::Modules;

/// Every linked module, frozen into the registries.
///
/// The registries are frozen without the startup duplicate check: finding
/// clashing module IDs, event-type claims, renderer keys, action names,
/// slash commands and default bindings is a `kyubi-core` decision not yet
/// written (TODO.md, the registry duplicate check). Its inputs are
/// `Modules::claims`.
pub(crate) fn modules() -> Modules {
    Modules::collect()
}
