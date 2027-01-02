// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/` ([testing-and-automation.md, Layout](../../../../docs/testing-and-automation.md#3-unit-and-integration-tests)):
//! each test binary links the crate and its dependencies again, which costs
//! disk and link time. Select one file's tests with a nextest filter on
//! its module, such as `test(/^acl::/)`.

#[path = "../acl.rs"]
mod acl;
#[path = "../browsers.rs"]
mod browsers;
#[path = "../console.rs"]
mod console;
#[path = "../contrast.rs"]
mod contrast;
#[path = "../handover.rs"]
mod handover;
#[path = "../harden.rs"]
mod harden;
#[path = "../instance.rs"]
mod instance;
#[path = "../names.rs"]
mod names;
#[path = "../received.rs"]
mod received;
#[path = "../secret_mem.rs"]
mod secret_mem;
#[path = "../spawn.rs"]
mod spawn;
#[cfg(feature = "stack")]
#[path = "../stack.rs"]
mod stack;
