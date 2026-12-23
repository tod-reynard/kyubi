// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! That a question for the receipt waits until the first sync answer is in
//! the room's timeline, and does not wait for ever. Every identifier is
//! synthetic.

use matrix_sdk::ruma::{RoomId, event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::timeline::TimelineBuilder;

use super::super::rows::RoomKey;
use super::super::unread::receipt_reply;
use super::*;

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// The room with one more message.
fn with(id: &str) -> JoinedRoomBuilder {
    let f = EventFactory::new()
        .room(tea())
        .sender(user_id!("@hana:hs.test"));
    let id = OwnedEventId::try_from(id).expect("an event ID");
    JoinedRoomBuilder::new(tea()).add_timeline_event(f.text_msg("tea?").event_id(&id))
}

/// An account that knows the room from before, and the room's timeline.
async fn before() -> (MatrixMockServer, Client, Arc<Timeline>) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room = server.sync_room(&client, with("$1:hs.test")).await;
    let timeline = TimelineBuilder::new(&room)
        .build()
        .await
        .expect("a timeline");
    (server, client, Arc::new(timeline))
}

fn question() -> UnreadCommand {
    let room = RoomKey(1);
    let (done, _answer) = receipt_reply();
    UnreadCommand::Receipt { room, done }
}

#[tokio::test]
async fn a_question_waits_until_the_first_answer_is_in_the_timeline() {
    let (server, client, timeline) = before().await;
    let (state, states) = mpsc::unbounded_channel();
    let states = futures_util::stream::unfold(states, async |mut states| {
        Some((states.recv().await?, states))
    });
    let (mut heard, listens) = Heard::listen(&client, states);
    let _listens = tokio::spawn(listens);
    assert!(heard.waits());
    let _holds = heard.hold(question(), Arc::clone(&timeline));

    // The room list starts with a state that follows no answer.
    state.send(State::Init).expect("listened to");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(heard.due.try_recv().is_err());

    server.sync_room(&client, with("$2:hs.test")).await;
    state.send(State::SettingUp).expect("listened to");
    let _due = heard.due.recv().await.expect("the wait is over");
    let newest = timeline.latest_event_id().await;
    assert_eq!(newest.as_deref(), Some(event_id!("$2:hs.test")));
    assert!(!heard.waits());
}

#[tokio::test]
async fn an_answer_that_does_not_come_is_not_waited_for_for_ever() {
    let (_server, client, timeline) = before().await;
    let states = futures_util::stream::pending();
    let (mut heard, listens) = Heard::listen(&client, states);
    let _listens = tokio::spawn(listens);
    let limit = Duration::from_millis(50);
    let _holds = heard.hold_for(question(), timeline, limit);
    let _due = heard.due.recv().await.expect("the wait is over");
    assert!(heard.waits(), "nothing has come");
    heard.over();
    assert!(!heard.waits());
}
