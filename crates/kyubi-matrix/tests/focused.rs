// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's event-focused timelines
//! (`kyubi_matrix::account::focused`, D68) against matrix-sdk's
//! `MatrixMockServer`: an event the live timeline has not loaded arrives
//! with its context from `/context` as rows of kyubi's own, with the
//! event's row named; older rows arrive as diffs when asked for; a target
//! the actor could not resolve is answered as failed without a request.
//! Every identifier is synthetic.

use std::time::Duration;

use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::focused::{FocusEvent, Focused};
use kyubi_matrix::account::rows::{Keys, RowContent, RowKey, TimelineRow};
use matrix_sdk::ruma::{event_id, owned_event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomContextResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use tokio::sync::mpsc;

/// What the focused timeline sent first: its rows and the event's row, or
/// that it failed.
async fn first(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
) -> Option<(u64, Vec<TimelineRow>, Option<RowKey>)> {
    for _ in 0..200 {
        while let Ok(event) = events.try_recv() {
            match event {
                AccountEvent::Focused(FocusEvent::Rows {
                    focus,
                    rows,
                    target,
                }) if !rows.is_empty() => return Some((focus, rows, target)),
                AccountEvent::Focused(FocusEvent::Failed { .. }) => return None,
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    None
}

/// The focused event and one event on each side arrive as rows, oldest
/// first, and the event's row is named. `/context` is asked once.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_opens_with_its_context_as_rows() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let factory = EventFactory::new()
        .sender(user_id!("@other:hs.test"))
        .room(room_id);
    server
        .mock_room_event_context()
        .room(room_id)
        .match_event_id()
        .ok(RoomContextResponseTemplate::new(
            factory
                .text_msg("the pinned one")
                .event_id(event_id!("$target:hs.test"))
                .into_event(),
        )
        .events_before(vec![
            factory
                .text_msg("just before")
                .event_id(event_id!("$before:hs.test"))
                .into_event(),
        ])
        .events_after(vec![
            factory
                .text_msg("just after")
                .event_id(event_id!("$after:hs.test"))
                .into_event(),
        ])
        .start("start-token")
        .end("end-token"))
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut focused = Focused::new(client, keys, tx);
    focused
        .open(room, 1007, Some(owned_event_id!("$target:hs.test")))
        .await;
    let (focus, rows, target) = first(&mut events).await.expect("the rows arrive");
    assert_eq!(focus, 1007, "under the UI's number");
    let bodies: Vec<&str> = rows
        .iter()
        .filter_map(|r| match &r.content {
            RowContent::Message { body, .. } => Some(body.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(bodies, ["just before", "the pinned one", "just after"]);
    let at = target.expect("the event's row is named");
    let named = rows.iter().find(|r| r.key == at).map(|r| &r.content);
    assert!(
        matches!(named, Some(RowContent::Message { body, .. }) if body == "the pinned one"),
        "the named row is the event's"
    );

    focused.close(1007);
    focused.stop();
}

/// A target the actor could not resolve to an event fails at once, and
/// nothing is requested.
#[tokio::test(flavor = "multi_thread")]
async fn an_unresolved_target_fails_without_a_request() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    server
        .mock_room_event_context()
        .ok(RoomContextResponseTemplate::new(
            EventFactory::new()
                .sender(user_id!("@other:hs.test"))
                .room(room_id)
                .text_msg("never asked")
                .into_event(),
        ))
        .never()
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut focused = Focused::new(client, keys, tx);
    focused.open(room, 9, None).await;
    let failed = matches!(
        events.try_recv(),
        Ok(AccountEvent::Focused(FocusEvent::Failed { focus: 9 }))
    );
    assert!(failed, "answered as failed");
}

/// Older rows of an open focused timeline are loaded on request: they
/// arrive as diffs after the first rows, from `/messages` at the context's
/// start token, and the answer says the page loaded; a timeline that is
/// not open answers that the request failed.
#[tokio::test(flavor = "multi_thread")]
async fn older_rows_arrive_as_diffs_on_request() {
    use eyeball_im::Vector;
    use kyubi_matrix::account::actor::{Busy, PageAnswer, page_reply};
    use matrix_sdk::test_utils::mocks::RoomMessagesResponseTemplate;

    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let factory = EventFactory::new()
        .sender(user_id!("@other:hs.test"))
        .room(room_id);
    server
        .mock_room_event_context()
        .room(room_id)
        .match_event_id()
        .ok(RoomContextResponseTemplate::new(
            factory
                .text_msg("the pinned one")
                .event_id(event_id!("$target:hs.test"))
                .into_event(),
        )
        .start("start-token")
        .end("end-token"))
        .mock_once()
        .mount()
        .await;
    server
        .mock_room_messages()
        .match_from("start-token")
        .ok(RoomMessagesResponseTemplate::default().events(vec![
            factory
                .text_msg("an older one")
                .event_id(event_id!("$older:hs.test"))
                .into_raw_timeline(),
        ]))
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut focused = Focused::new(client, keys, tx);
    focused
        .open(room, 1008, Some(owned_event_id!("$target:hs.test")))
        .await;
    let (_, rows, _) = first(&mut events).await.expect("the rows arrive");
    let mut mirror: Vector<TimelineRow> = rows.into_iter().collect();

    let busy = Busy::default();
    let (done, answer) = page_reply();
    focused.paginate(1008, done, busy.raise());
    assert!(
        matches!(answer.await.expect("answered"), PageAnswer::Loaded { .. }),
        "the page loaded"
    );
    let bodies = |mirror: &Vector<TimelineRow>| -> Vec<String> {
        mirror
            .iter()
            .filter_map(|r| match &r.content {
                RowContent::Message { body, .. } => Some(body.clone()),
                _ => None,
            })
            .collect()
    };
    for _ in 0..200 {
        while let Ok(event) = events.try_recv() {
            if let AccountEvent::Focused(FocusEvent::Timeline {
                focus: 1008, diffs, ..
            }) = event
            {
                for diff in diffs {
                    diff.apply(&mut mirror);
                }
            }
        }
        if bodies(&mirror).len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(bodies(&mirror), ["an older one", "the pinned one"]);

    let (done, answer) = page_reply();
    focused.paginate(4, done, busy.raise());
    assert_eq!(answer.await.expect("answered"), PageAnswer::Failed);
    focused.stop();
}
