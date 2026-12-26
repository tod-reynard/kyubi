// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A mock homeserver an async test can drop anywhere.
//!
//! `wiremock` 0.6.5 waits for its own locks with
//! `futures::executor::block_on` when a server is dropped. Inside a poll
//! that has used up tokio's budget those locks never give way, so the test
//! spins for good, in a few of a hundred runs on a busy machine
//! (`docs/check-ledger.md`, 2026-12-22). [`Server`] is dropped on a thread
//! of its own, where tokio counts nothing. A later wiremock is the
//! upstream wait `wiremock-drop` (docs/upstream.toml).

use std::ops::Deref;
use std::task::Poll;

use matrix_sdk::test_utils::mocks::MatrixMockServer;
use tokio::task::coop;

/// A [`MatrixMockServer`] that is dropped outside the test's poll.
pub(crate) struct Server(Option<MatrixMockServer>);

impl Server {
    /// Starts a mock homeserver.
    pub(crate) async fn new() -> Self {
        Self(Some(MatrixMockServer::new().await))
    }
}

impl Deref for Server {
    type Target = MatrixMockServer;

    fn deref(&self) -> &MatrixMockServer {
        self.0.as_ref().expect("held until it is dropped")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let server = self.0.take();
        let dropped = std::thread::spawn(move || drop(server)).join();
        // What the server found missing, unless the test fails already.
        if let Err(missing) = dropped
            && !std::thread::panicking()
        {
            std::panic::resume_unwind(missing);
        }
    }
}

/// Dropped in a poll that has no budget left, where a plain
/// `MatrixMockServer` spins for good.
#[tokio::test]
async fn a_server_is_dropped_in_a_poll_without_budget() {
    let mut server = Some(Server::new().await);
    std::future::poll_fn(|cx| {
        while let Poll::Ready(step) = coop::poll_proceed(cx) {
            step.made_progress();
        }
        drop(server.take());
        Poll::Ready(())
    })
    .await;
}
