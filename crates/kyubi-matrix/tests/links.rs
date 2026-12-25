// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the rooms a Matrix link names
//! (`kyubi_matrix::account::links::named`) against matrix-sdk's
//! `MatrixMockServer`: a room can write any alias into its own state, so a
//! claim alone never decides which room an alias link opens (bug B263).
//! Every identifier is synthetic.

use kyubi_core::ids::MatrixUri;
use kyubi_matrix::account::links::{LinkError, join, named};
use kyubi_matrix::reason::Reason;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder};
use serde_json::json;

const LINK: &str = "https://matrix.to/#/%23garden:hs.test";

fn garden() -> &'static RoomId {
    room_id!("!garden:hs.test")
}

fn claimant() -> &'static RoomId {
    room_id!("!claimant:other.test")
}

/// `#garden:hs.test` written into a room's own state, as an alternative
/// alias or as the main one.
fn claims(alternative: bool) -> Raw<AnySyncStateEvent> {
    let content = if alternative {
        json!({ "alias": "#own:other.test", "alt_aliases": ["#garden:hs.test"] })
    } else {
        json!({ "alias": "#garden:hs.test" })
    };
    serde_json::from_value(json!({
        "type": "m.room.canonical_alias",
        "event_id": "$alias:other.test",
        "sender": "@mallory:other.test",
        "state_key": "",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": content,
    }))
    .expect("raw canonical alias")
}

/// An account in the garden, which claims nothing, and in a room that
/// claims the garden's alias.
async fn joined_both(server: &MatrixMockServer, alternative: bool) -> Client {
    let client = server.client_builder().build().await;
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_joined_room(JoinedRoomBuilder::new(garden()));
            sync.add_joined_room(
                JoinedRoomBuilder::new(claimant()).add_state_event(claims(alternative)),
            );
        })
        .await;
    client
}

/// The rooms the link names, by their IDs.
async fn rooms(client: &Client) -> Vec<String> {
    let uri = MatrixUri::parse_link(LINK).expect("a Matrix link");
    named(client, &uri)
        .await
        .expect("an identifier")
        .iter()
        .map(|room| room.room_id().to_string())
        .collect()
}

/// B263: the room the homeserver names is held for the link, and the room
/// that only claims the alias is not, however it claims it.
#[tokio::test]
async fn an_alias_names_the_room_its_server_says() {
    for alternative in [true, false] {
        let server = MatrixMockServer::new().await;
        let client = joined_both(&server, alternative).await;
        server
            .mock_room_directory_resolve_alias()
            .ok(garden().as_str(), vec!["hs.test".to_owned()])
            .mock_once()
            .mount()
            .await;
        assert_eq!(rooms(&client).await, [garden().to_string()]);
    }
}

/// B263: an alias its server does not know opens no room that claims it:
/// the user is asked, once, without a retry.
#[tokio::test]
async fn an_alias_nobody_vouches_for_opens_no_room() {
    let server = MatrixMockServer::new().await;
    let client = joined_both(&server, true).await;
    server
        .mock_room_directory_resolve_alias()
        .error500()
        .expect(1)
        .mount()
        .await;
    assert_eq!(rooms(&client).await, Vec::<String>::new());
}

/// An alias no joined room claims is asked of nobody: the link's question
/// comes first, and following it tells the server nothing before the user
/// agrees.
#[tokio::test]
async fn an_alias_no_joined_room_claims_asks_no_server() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_joined_room(JoinedRoomBuilder::new(garden()));
        })
        .await;
    server
        .mock_room_directory_resolve_alias()
        .error500()
        .never()
        .mount()
        .await;
    assert_eq!(rooms(&client).await, Vec::<String>::new());
}

/// Joins the garden by its alias with the reason `why`, and gives what the
/// homeserver was sent for it.
async fn joins(
    server: &MatrixMockServer,
    client: &Client,
    why: Option<&str>,
) -> (Result<OwnedRoomId, LinkError>, Vec<serde_json::Value>) {
    let uri = MatrixUri::parse_link(LINK).expect("a link");
    let reason = why.and_then(Reason::given);
    let joined = join(client, &uri, reason.as_ref()).await;
    let requests = server.server().received_requests().await;
    let sent = requests
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().contains("/join/"))
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect();
    (joined, sent)
}

/// A join says why, in the one request, and answers once the room is there.
#[tokio::test]
async fn a_join_says_why() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let alias = server.mock_room_directory_resolve_alias();
    alias.ok(garden().as_str(), Vec::new()).mount().await;
    Mock::given(path_regex(r"^/_matrix/client/v3/join/.*$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "room_id": garden() })))
        .mount(server.server())
        .await;
    let (joined, ()) = tokio::join!(joins(&server, &client, Some("the seeds ")), async {
        server
            .sync_room(&client, JoinedRoomBuilder::new(garden()))
            .await;
    });
    assert_eq!(joined.0.expect("joined"), garden());
    assert_eq!(joined.1, [json!({ "reason": "the seeds" })]);
}

/// Only the SDK's join takes up an invitation whole, with the history its
/// inviter shared, and that takes no reason: so with one nothing is sent.
#[tokio::test]
async fn an_invitation_is_not_taken_up_with_a_reason() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let alias = server.mock_room_directory_resolve_alias();
    alias.ok(garden().as_str(), Vec::new()).mount().await;
    server
        .sync_room(&client, InvitedRoomBuilder::new(garden()))
        .await;
    let (joined, sent) = joins(&server, &client, Some("the seeds")).await;
    assert_eq!(joined, Err(LinkError::ReasonForInvitation));
    assert_eq!(sent, [] as [serde_json::Value; 0]);
    // Nor is a room joined that the account is in under another address.
    server
        .sync_room(&client, JoinedRoomBuilder::new(garden()))
        .await;
    let (joined, sent) = joins(&server, &client, Some("the seeds")).await;
    assert_eq!(joined, Err(LinkError::ReasonForJoined));
    assert_eq!(sent, [] as [serde_json::Value; 0]);
}
