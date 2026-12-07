// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's member list (`kyubi_matrix::account::members`)
//! against matrix-sdk's `MatrixMockServer`: a room's joined members arrive
//! by interned key with their display names, the account's own marked,
//! from one `/members` request; a member who left is not listed; a room
//! the account does not know is refused without a request. Every
//! identifier is synthetic.

use kyubi_matrix::account::members::{self, MembersError};
use kyubi_matrix::account::rows::Keys;
use matrix_sdk::ruma::{event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;

#[tokio::test(flavor = "multi_thread")]
async fn the_joined_members_arrive_by_key_with_their_display_names() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    server
        .mock_get_members()
        .ok(vec![
            factory
                .member(user_id!("@alice:hs.test"))
                .display_name("Alice")
                .event_id(event_id!("$m1:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@bob:hs.test"))
                .event_id(event_id!("$m2:hs.test"))
                .into_raw(),
            factory
                .member(own.clone())
                .display_name("Me")
                .event_id(event_id!("$m3:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@carol:hs.test"))
                .leave()
                .event_id(event_id!("$m4:hs.test"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let listed = members::list(&client, &keys, room)
        .await
        .expect("the members are read");
    let mut seen: Vec<(String, Option<String>, bool)> = listed
        .iter()
        .map(|m| {
            let user = keys.user_id(m.user).expect("interned by the actor");
            (user.to_string(), m.display_name.clone(), m.own)
        })
        .collect();
    seen.sort();
    let mut wanted = vec![
        ("@alice:hs.test".to_owned(), Some("Alice".to_owned()), false),
        ("@bob:hs.test".to_owned(), None, false),
        (own.to_string(), Some("Me".to_owned()), true),
    ];
    wanted.sort();
    assert_eq!(seen, wanted, "the joined members, the own one marked");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_room_is_refused_without_a_request() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server
        .mock_get_members()
        .ok(Vec::new())
        .never()
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id!("!elsewhere:hs.test"));
    let refused = members::list(&client, &keys, room).await;
    assert!(matches!(refused, Err(MembersError::UnknownRoom)));
}
