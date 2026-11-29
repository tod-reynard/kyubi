// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account actors, one `matrix_sdk::Client` each, key-share execution, device
//! naming and keyring access ([crate map](../../docs/architecture.md#crate-map)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]

#[cfg(target_os = "macos")]
use apple_native_keyring_store as _;
use argon2 as _;
use chacha20poly1305 as _;
use eyeball as _;
use eyeball_im as _;
use keyring_core as _;
use kyubi_core as _;
use kyubi_net as _;
use matrix_sdk as _;
use matrix_sdk_base as _;
use matrix_sdk_ui as _;
use ruma as _;
use secrecy as _;
use serde as _;
use serde_json as _;
use thiserror as _;
use tokio as _;
use tracing as _;
use uuid as _;
#[cfg(windows)]
use windows_native_keyring_store as _;
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
use zbus_secret_service_keyring_store as _;
use zeroize as _;
