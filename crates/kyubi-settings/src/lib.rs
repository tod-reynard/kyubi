// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings registry, per-scope schemas, lossless JSONC, YAML and TOML
//! editing and file watching ([configuration.md](../../docs/configuration.md)).
//!
//! Every decision over the parsed values (what a layer may set, how layers
//! combine, which are trusted) is `kyubi-core`'s (D15). This crate reads,
//! writes, validates and converts.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]
#![warn(clippy::iter_over_hash_type)]

// `#[derive(Setting)]` expands to `::kyubi_settings::...` paths, which this
// line makes valid inside the crate too.
extern crate self as kyubi_settings;

pub mod accounts;
pub mod areas;
pub mod check;
pub mod convert;
pub mod edit;
pub mod edit_dir;
pub mod groups;
pub mod here;
pub mod jsonc;
pub mod keymap;
pub mod look;
mod old_keys;
pub mod profiles;
pub mod read;
pub mod reformat;
mod registry;
mod renamed;
pub mod rooms;
pub mod schema;
pub mod shape;
pub mod store;
pub mod text;
pub mod theme;
pub mod toml;
pub mod tree;
pub mod watch;
pub mod write;
pub mod yaml;

pub use kyubi_settings_macros::{SafeOrder, Setting};
pub use registry::{
    Deprecation, Effect, GroupRef, MergeKind, Registry, RegistryError, SafeOrder, SafeOrderDecl,
    Scope, Setting, SettingGroup, SettingMeta, Storage, SyncMode, Tag, ValueError,
};
pub use renamed::RENAMED;

use vstd::prelude::*;

verus! {

// Trusted models of the libraries the crate's verified island calls live
// here, and nowhere else in the crate (docs/verification.md, Verified
// islands). Everything outside a verus!{} block is ordinary, unverified Rust.
#[verus::trusted]
mod trusted;

} // verus!

use kyubi_core as _;
use tracing as _;

/// What `#[derive(Setting)]` expands to. Not API.
#[doc(hidden)]
pub mod __private {
    pub use {inventory, schemars, serde, serde_json};

    use crate::ValueError;

    fn path_string(path: &serde_path_to_error::Path) -> String {
        let text = path.to_string();
        if text == "." { String::new() } else { text }
    }

    /// Deserializes `value` as `T`, keeping the path of the first error.
    pub fn check_value<T: serde::de::DeserializeOwned>(
        value: serde_json::Value,
    ) -> Result<(), ValueError> {
        serde_path_to_error::deserialize::<_, T>(value)
            .map(drop)
            .map_err(|e| ValueError {
                key: None,
                path: path_string(e.path()),
                message: e.inner().to_string(),
            })
    }

    /// Deserializes `value` as `T` for the setting `key`.
    pub fn from_value<T: serde::de::DeserializeOwned>(
        key: &'static str,
        value: serde_json::Value,
    ) -> Result<T, ValueError> {
        serde_path_to_error::deserialize::<_, T>(value).map_err(|e| ValueError {
            key: Some(key),
            path: path_string(e.path()),
            message: e.inner().to_string(),
        })
    }
}
