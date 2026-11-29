// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The verified SOCKS5 subset parser and credential-to-slot map of the Tor
//! helper, proved with Verus against the properties in
//! [verification.md, 7](../../docs/verification.md#7-kyubi-socks). It depends on
//! `vstd` alone and does no I/O.
//!
//! No component is written yet. The first is the workspace layout, the first
//! item of TODO.md, *Verified core*.
#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::missing_errors_doc)]

use vstd::prelude::*;

verus! {

// Trusted models of the environment live here, and nowhere else in the crate
// (docs/verification.md, One trusted module per verified crate).
#[verus::trusted]
mod trusted;

} // verus!
