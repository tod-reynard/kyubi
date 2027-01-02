// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching rooms' member lists for the network map
//! (`kyubi_matrix::account::network_members`, D1270, D1271) against
//! `MatrixMockServer`.

use std::sync::Arc;

use kyubi_matrix::account::moderation::stopper;
use kyubi_matrix::account::network_members::{
    FetchMembers, Fetched, FetchedLists, NotFetched, fetch,
};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::ruma::{RoomId, UserId, event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::ResponseTemplate;
use matrix_sdk::{Client, RoomMemberships};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use crate::restore::MemoryStore;

fn fox() -> &'static UserId {
    user_id!("@fox:hs.test")
}

fn mira() -> &'static UserId {
    user_id!("@mira:hs.test")
}

fn first() -> &'static RoomId {
    room_id!("!first:hs.test")
}

fn second() -> &'static RoomId {
    room_id!("!second:hs.test")
}

fn third() -> &'static RoomId {
    room_id!("!third:hs.test")
}

/// The lists of an account that has fetched none, with its key.
fn lists() -> (FetchedLists, Arc<StoreKey>) {
    let key =
        Arc::new(StoreKey::create(&MemoryStore::default(), AcctId::new_random()).expect("a key"));
    (FetchedLists::new(Arc::clone(&key)), key)
}

/// An account in `rooms`, of each of which it knows itself alone.
async fn account(server: &MatrixMockServer, rooms: &[&RoomId]) -> Client {
    let client = server.client_builder().build().await;
    for &room in rooms {
        let events = EventFactory::new().room(room).sender(fox());
        let own = events.member(fox()).event_id(event_id!("$own"));
        let joined = JoinedRoomBuilder::new(room).add_state_event(own);
        server.sync_room(&client, joined).await;
    }
    client
}

/// Has the homeserver give one list, of two people.
async fn gives_one(server: &MatrixMockServer, room: &RoomId) {
    let events = EventFactory::new().room(room).sender(fox());
    let members = [(fox(), event_id!("$fox")), (mira(), event_id!("$mira"))];
    let members = members.map(|(who, id)| events.member(who).event_id(id).into_raw());
    let answer = server.mock_get_members().ok(members.into());
    answer.mock_once().mount().await;
}

/// The rooms whose list was asked for, in order.
async fn asked(server: &MatrixMockServer) -> Vec<String> {
    let all = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let paths = all.iter().map(|request| request.url.path().to_owned());
    paths.filter(|path| path.ends_with("/members")).collect()
}

fn command(
    rooms: Vec<RoomKey>,
    turn: Option<oneshot::Receiver<()>>,
) -> (
    FetchMembers,
    kyubi_matrix::account::steer::Stopper,
    mpsc::UnboundedReceiver<Fetched>,
) {
    let (stopper, stop) = stopper();
    let (done, answers) = mpsc::unbounded_channel();
    let command = FetchMembers {
        rooms,
        turn,
        stop,
        done,
    };
    (command, stopper, answers)
}

fn all_of(mut answers: mpsc::UnboundedReceiver<Fetched>) -> Vec<Result<(), NotFetched>> {
    std::iter::from_fn(|| answers.try_recv().ok())
        .map(|fetched| fetched.list)
        .collect()
}

/// A run whose turn never comes asks nothing. One that goes asks for each
/// room once, and the account then holds the people it had not heard of.
#[tokio::test]
async fn each_list_is_asked_for_once_and_in_turn() {
    let server = MatrixMockServer::new().await;
    let client = account(&server, &[first(), second()]).await;
    let keys = Keys::default();
    let rooms = vec![keys.room(first()), keys.room(second())];
    let (lists, _key) = lists();

    let (go, turn) = oneshot::channel();
    drop(go);
    let (called_off, _stopper, answers) = command(rooms.clone(), Some(turn));
    fetch(&client, &keys, &lists, called_off).await;
    assert_eq!(all_of(answers), [Err(NotFetched::Stopped); 2]);
    assert_eq!(asked(&server).await, [""; 0]);

    gives_one(&server, first()).await;
    gives_one(&server, second()).await;
    let (go, turn) = oneshot::channel();
    go.send(()).expect("it waits");
    let (goes, _stopper, answers) = command(rooms.clone(), Some(turn));
    fetch(&client, &keys, &lists, goes).await;
    assert_eq!(all_of(answers), [Ok(()); 2]);
    assert_eq!(asked(&server).await.len(), 2);
    for room in [first(), second()] {
        let room = client.get_room(room).expect("joined");
        let members = room.members_no_sync(RoomMemberships::JOIN).await;
        assert_eq!(members.expect("they are read").len(), 2);
    }

    // What the account holds is not asked for again.
    let (again, _stopper, answers) = command(rooms, None);
    fetch(&client, &keys, &lists, again).await;
    assert_eq!(all_of(answers), [Ok(()); 2]);
    assert_eq!(asked(&server).await.len(), 2);
}

/// A list that can't be had does not keep the next from its own, a room the
/// account left is not asked for, and after a cancel no request goes out.
#[tokio::test]
async fn a_failure_ends_one_room_and_a_cancel_the_run() {
    let server = MatrixMockServer::new().await;
    let client = account(&server, &[first(), second(), third()]).await;
    let left = room_id!("!left:hs.test");
    server.sync_room(&client, LeftRoomBuilder::new(left)).await;
    let keys = Keys::default();
    let rooms = [left, first(), second(), third()];
    let rooms = rooms.map(|room| keys.room(room)).into();
    let (lists, _key) = lists();

    // A 403, since the SDK asks again after a 500.
    let no = ResponseTemplate::new(403)
        .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
    let refuses = server.mock_get_members().respond_with(no);
    refuses.mock_once().mount().await;
    gives_one(&server, second()).await;

    let (goes, stopper, mut answers) = command(rooms, None);
    let run = tokio::spawn({
        let (client, lists) = (client.clone(), lists.clone());
        async move { fetch(&client, &keys, &lists, goes).await }
    });
    let mut told = Vec::new();
    while let Some(fetched) = answers.recv().await {
        told.push(fetched.list);
        if fetched.list.is_ok() {
            stopper.stop();
        }
    }
    run.await.expect("it ends");
    assert_eq!(
        told,
        [
            Err(NotFetched::Left),
            Err(NotFetched::Failed),
            Ok(()),
            Err(NotFetched::Stopped),
        ]
    );
    let asked = asked(&server).await;
    assert!(!asked.iter().any(|path| path.contains("left")));
    assert!(!asked.iter().any(|path| path.contains("third")));
}

/// Once the homeserver has ended the session, the other rooms are not asked
/// for.
#[tokio::test]
async fn a_session_that_ended_ends_the_run() {
    let server = MatrixMockServer::new().await;
    let client = account(&server, &[first(), second()]).await;
    let keys = Keys::default();
    let rooms = vec![keys.room(first()), keys.room(second())];
    let (lists, _key) = lists();
    let refuses = server.mock_get_members().error_unknown_token(false);
    refuses.mount().await;
    let (goes, _stopper, answers) = command(rooms, None);
    fetch(&client, &keys, &lists, goes).await;
    assert_eq!(all_of(answers), [Err(NotFetched::Failed); 2]);
    assert!(
        !asked(&server)
            .await
            .iter()
            .any(|path| path.contains("second"))
    );
}

/// Where the homeserver asks for a pause, and the SDK's own tries are used
/// up, the room is asked for again after it.
#[tokio::test]
async fn a_pause_of_the_homeserver_s_is_kept() {
    let server = MatrixMockServer::new().await;
    let client = account(&server, &[first()]).await;
    let keys = Keys::default();
    let (lists, _key) = lists();
    let later = ResponseTemplate::new(429).set_body_json(
        json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "later", "retry_after_ms": 1 }),
    );
    let waits = server.mock_get_members().respond_with(later);
    waits.up_to_n_times(4).mount().await;
    gives_one(&server, first()).await;

    let (goes, _stopper, answers) = command(vec![keys.room(first())], None);
    fetch(&client, &keys, &lists, goes).await;
    assert_eq!(all_of(answers), [Ok(())]);
    assert_eq!(asked(&server).await.len(), 5);
}
