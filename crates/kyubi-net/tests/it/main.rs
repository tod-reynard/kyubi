// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/` ([testing-and-automation.md, Layout](../../../../docs/testing-and-automation.md#3-unit-and-integration-tests)):
//! each test binary links the crate and its dependencies again, which costs
//! disk and link time. Select one file's tests with a nextest filter on
//! its module, such as `test(/^client::/)`.

#[path = "../client.rs"]
mod client;
#[path = "../downloads.rs"]
mod downloads;
#[path = "../family.rs"]
mod family;
#[path = "../gates.rs"]
mod gates;
#[path = "../log_events.rs"]
mod log_events;
#[path = "../loopback.rs"]
mod loopback;
#[path = "../route.rs"]
mod route;
#[path = "../slots.rs"]
mod slots;
#[path = "../timing.rs"]
mod timing;
#[path = "../turn_queue.rs"]
mod turn_queue;
