// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/` ([testing-and-automation.md, Layout](../../../../docs/testing-and-automation.md#3-unit-and-integration-tests)):
//! each test binary links the crate and its dependencies again, which costs
//! disk and link time. Select one file's tests with a nextest filter on
//! its module, such as `test(/^gui::/)`.

#[path = "../a11y.rs"]
mod a11y;
#[path = "../e2ee.rs"]
mod e2ee;
#[path = "../e2ee_mock.rs"]
mod e2ee_mock;
#[path = "../gui.rs"]
mod gui;
#[path = "../inventory.rs"]
mod inventory;
#[path = "../keyring.rs"]
mod keyring;
#[path = "../knocking.rs"]
mod knocking;
#[path = "../leak.rs"]
mod leak;
#[path = "../membership.rs"]
mod membership;
#[path = "../mock.rs"]
mod mock;
#[path = "../outage.rs"]
mod outage;
#[path = "../pins.rs"]
mod pins;
#[path = "../polls.rs"]
mod polls;
#[path = "../real.rs"]
mod real;
#[path = "../receipts.rs"]
mod receipts;
#[path = "../reporting.rs"]
mod reporting;
#[path = "../room_preview.rs"]
mod room_preview;
#[path = "../room_settings.rs"]
mod room_settings;
#[path = "../scenarios.rs"]
mod scenarios;
#[path = "../send_as.rs"]
mod send_as;
#[path = "../spaces.rs"]
mod spaces;
#[path = "../supervisor.rs"]
mod supervisor;
#[path = "../threads.rs"]
mod threads;
#[path = "../tls.rs"]
mod tls;
#[path = "../tor.rs"]
mod tor;
#[path = "../tor_login.rs"]
mod tor_login;
#[path = "../wire.rs"]
mod wire;
