// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account actors, one `matrix_sdk::Client` each, key-share execution, device
//! naming and keyring access ([crate map](../../docs/architecture.md#crate-map)).
//!
//! So far it holds [`storage`]: the keyring entries, the store keys, the
//! sealed account registry and the stored session (D14, D32). The account
//! actor comes later in M2 ([milestones.md](../../docs/milestones.md)). The
//! `use ... as _` lines link the planned dependencies not used yet, so the
//! whole graph builds, lints and passes `cargo deny`.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]

pub mod storage;

use argon2 as _;
use eyeball as _;
use eyeball_im as _;
use kyubi_core as _;
use kyubi_net as _;
use matrix_sdk_base as _;
use matrix_sdk_ui as _;
use ruma as _;
use secrecy as _;
use tokio as _;
use tracing as _;
