// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! That a question for the receipt waits until the first sync answers are in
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

type States = mpsc::UnboundedSender<State>;

/// Listens to the answers whose states are sent on what is given back.
fn listens(client: &Client) -> (Heard, States, JoinHandle<()>) {
    let (state, states) = mpsc::unbounded_channel();
    let states = futures_util::stream::unfold(states, async |mut states| {
        Some((states.recv().await?, states))
    });
    let (heard, listens) = Heard::listen(client, states);
    (heard, state, tokio::spawn(listens))
}

/// Gives a question time to come out, and says that none did.
async fn none_due(heard: &mut Heard) {
    tokio::time::sleep(Duration::from_millis(50)).await;
    heard.due.try_recv().unwrap_err();
}

#[tokio::test]
async fn a_question_waits_until_the_answer_is_in_the_timeline() {
    let (server, client, timeline) = before().await;
    let (mut heard, state, _listens) = listens(&client);
    assert!(heard.waits(tea()));
    let _holds = heard.hold(question(), Arc::clone(&timeline));

    // The room list starts with a state that follows no answer.
    state.send(State::Init).expect("listened to");
    none_due(&mut heard).await;

    server.sync_room(&client, with("$2:hs.test")).await;
    state.send(State::SettingUp).expect("listened to");
    let (room, _due) = heard.due.recv().await.expect("the wait is over");
    let newest = timeline.latest_event_id().await;
    assert_eq!(newest.as_deref(), Some(event_id!("$2:hs.test")));
    assert_eq!(room, tea());
    heard.settle(room);
    assert!(!heard.waits(tea()));
    assert!(heard.waits(room_id!("!milk:hs.test")), "one not asked of");
}

/// The first answer is about the twenty rooms at the top of the list, and
/// says nothing of an open room further down (B523).
#[tokio::test]
async fn a_first_answer_that_leaves_the_room_out_ends_no_wait() {
    let (server, client, timeline) = before().await;
    let (mut heard, state, _listens) = listens(&client);
    let _holds = heard.hold(question(), Arc::clone(&timeline));
    state.send(State::SettingUp).expect("listened to");
    none_due(&mut heard).await;

    server.sync_room(&client, with("$2:hs.test")).await;
    state.send(State::Running).expect("listened to");
    let _due = heard.due.recv().await.expect("the wait is over");
    let newest = timeline.latest_event_id().await;
    assert_eq!(newest.as_deref(), Some(event_id!("$2:hs.test")));
}

/// A homeserver without more news keeps its third answer back, so neither a
/// question from before the second nor a later one waits for that (B529).
#[tokio::test]
async fn a_room_two_answers_do_not_speak_of_has_nothing_new() {
    let (_server, client, timeline) = before().await;
    let (mut heard, state, _listens) = listens(&client);
    let _holds = heard.hold(question(), Arc::clone(&timeline));
    // After a request that failed, the first twenty rooms are asked for again.
    for early in [State::SettingUp, State::Recovering] {
        state.send(early).expect("listened to");
        none_due(&mut heard).await;
    }
    state.send(State::Running).expect("listened to");
    let soon = Duration::from_secs(2);
    for _ in 0..2 {
        let due = tokio::time::timeout(soon, heard.due.recv()).await;
        let _due = due.expect("no third answer").expect("the wait is over");
        let _holds = heard.hold(question(), Arc::clone(&timeline));
    }
}

#[tokio::test]
async fn an_answer_that_does_not_come_is_not_waited_for_for_ever() {
    let (_server, client, timeline) = before().await;
    let (mut heard, _state, _listens) = listens(&client);
    heard.until = Some(Instant::now() + Duration::from_millis(50));
    assert!(heard.waits(tea()));
    let _holds = heard.hold(question(), timeline);
    let _due = heard.due.recv().await.expect("the wait is over");
    assert!(!heard.waits(tea()));
}
