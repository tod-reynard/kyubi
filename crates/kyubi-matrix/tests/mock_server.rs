// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mock homeserver of these tests, and that a test can drop it anywhere.
//!
//! `wiremock` waits for its own locks with `futures::executor::block_on`
//! when a server or a guard is dropped. Inside a poll that has used up
//! tokio's budget those locks never gave way, and the test spun for good, in
//! a few of a hundred runs on a busy machine (`docs/check-ledger.md`,
//! 2026-12-22 to 2026-12-26). `crates/wiremock` waits without a budget
//! (D337), so a test needs no care of its own.

use std::task::Poll;

use matrix_sdk::test_utils::mocks::MatrixMockServer;
use tokio::task::coop;

/// The mock homeserver, by the name these tests have for it.
pub(crate) type Server = MatrixMockServer;

/// Runs `last` in a poll that has no budget left.
async fn without_budget(last: impl FnOnce()) {
    let mut last = Some(last);
    std::future::poll_fn(|cx| {
        while let Poll::Ready(step) = coop::poll_proceed(cx) {
            step.made_progress();
        }
        if let Some(last) = last.take() {
            last();
        }
        Poll::Ready(())
    })
    .await;
}

/// A server and a guard are dropped in a poll that has no budget left, where
/// those of `wiremock` 0.6.5 as released spin for good (D337).
#[tokio::test]
async fn a_drop_needs_no_budget() {
    let server = MatrixMockServer::new().await;
    let guard = server.mock_sync().ok(|_| {}).mount_as_scoped().await;
    without_budget(move || drop(guard)).await;
    without_budget(move || drop(server)).await;
}
