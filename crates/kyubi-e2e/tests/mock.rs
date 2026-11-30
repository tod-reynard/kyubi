// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0, the mock tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#tiers)):
//! the scripted-peer constructor against matrix-sdk's `MatrixMockServer`,
//! in-process, on every platform.

use kyubi_e2e_peer::{Peer, PeerError};
use matrix_sdk::test_utils::mocks::MatrixMockServer;

/// The peer discovers simplified sliding sync from `/versions` (D13).
#[tokio::test]
async fn peer_builds_against_a_server_with_simplified_sliding_sync() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    Peer::build_client(&server.uri(), None)
        .await
        .expect("a server that advertises MSC4186 should be accepted");
}

/// Without the flag the build fails, as kyubi's "server not supported"
/// state needs it to.
#[tokio::test]
async fn peer_refuses_a_server_without_simplified_sliding_sync() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().ok().mount().await;
    let result = Peer::build_client(&server.uri(), None).await;
    assert!(
        matches!(result, Err(PeerError::Build(_))),
        "a server without MSC4186 should fail the build"
    );
}

/// A peer is a plain matrix-rust-sdk client: its requests carry the SDK's
/// own User-Agent, the value kyubi must match (D23).
#[tokio::test]
async fn peer_sends_the_sdk_default_user_agent() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    Peer::build_client(&server.uri(), None)
        .await
        .expect("the build should succeed");
    let requests = server
        .server()
        .received_requests()
        .await
        .expect("wiremock records requests");
    assert!(
        !requests.is_empty(),
        "the build should have fetched /versions"
    );
    for request in requests {
        let agent = request
            .headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok());
        assert_eq!(agent, Some("matrix-rust-sdk"));
    }
}
