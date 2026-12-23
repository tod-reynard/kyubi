// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the rooms a Matrix link names
//! (`kyubi_matrix::account::links::named`) against matrix-sdk's
//! `MatrixMockServer`: a room can write any alias into its own state, so a
//! claim alone never decides which room an alias link opens (bug B263).
//! Every identifier is synthetic.

use kyubi_core::ids::MatrixUri;
use kyubi_matrix::account::links::named;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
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
