// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/`.

#[path = "../ballot.rs"]
mod ballot;
#[path = "../confirm.rs"]
mod confirm;
#[path = "../convert.rs"]
mod convert;
#[path = "../module.rs"]
mod module;
#[path = "../ruma_agrees.rs"]
mod ruma_agrees;
#[path = "../view.rs"]
mod view;
