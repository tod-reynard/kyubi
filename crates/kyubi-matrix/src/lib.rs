// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account actors, one `matrix_sdk::Client` each, the local key pool (D46),
//! device naming and keyring access ([crate map](../../docs/architecture.md#crate-map)).
//!
//! - [`storage`]: the keyring entries, the store keys, the sealed account
//!   registry and the stored session (D14, D32);
//! - [`account`]: `build_client`, the one `matrix_sdk::Client` constructor,
//!   password login and restore, and the account actor that the UI reaches
//!   only through `AccountHandle`.
//! - [`key_pool`]: the local key pool between the accounts of a profile
//!   (D46), under the verified key-pool policy;
//! - [`html`]: the parser of a received formatted body, for the core's
//!   sanitizer;
//! - [`markdown`]: what a draft is sent as, and where its markup stands
//!   (D180);
//! - [`markdown_file`]: a received Markdown file as HTML, within bounds, for
//!   the same sanitizer (D571);
//! - [`networks`]: which country and network an address belongs to, from
//!   tables that ship with kyubi (D980);
//! - [`room`]: the invite without MSC4268's history share (Q70);
//! - [`typed_links`]: the links typed as plain text (D266, D269).
//!
//! The `use ... as _` lines link the planned dependencies not used yet, so
//! the whole graph builds, lints and passes `cargo deny`.

#![forbid(unsafe_code)]
#![warn(clippy::expect_used, clippy::indexing_slicing)]

pub mod account;
pub mod exit_lists;
pub mod fault;
pub mod html;
pub mod key_pool;
pub mod log_events;
pub mod markdown;
pub mod markdown_file;
pub mod networks;
pub mod reason;
pub mod room;
pub mod storage;
pub mod typed_links;

use vstd::prelude::*;

verus! {

// Trusted models of the libraries the crate's verified island calls live
// here, and nowhere else in the crate (docs/verification.md, Verified
// islands). Everything outside a verus!{} block is ordinary, unverified Rust.
#[verus::trusted]
mod trusted;

} // verus!

use eyeball as _;
use ruma as _;
