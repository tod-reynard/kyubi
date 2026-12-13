// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's pins path (`kyubi_matrix::account::pins`)
//! against matrix-sdk's `MatrixMockServer`: a row of the live timeline is
//! pinned and unpinned through `m.room.pinned_events` over the list read
//! from the homeserver, a pin that changes nothing sends nothing, a failed
//! read sends no list, a row the timeline does not hold is refused without
//! a request, and the pinned-events list arrives as kyubi-owned rows. Every
//! identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::pins::{
    PinChange, PinCommand, PinError, PinEvent, Pins, locate_reply, pin_reply,
};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, RowKey, TimelineRow};
use matrix_sdk::Room;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{owned_event_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::json;
use tokio::sync::mpsc;

const EVENT: &str = "$hello:hs.test";

fn message() -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": EVENT,
        "sender": "@other:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "msgtype": "m.text", "body": "hello" },
    }))
    .expect("raw event")
}

fn pinned(ids: &[&str]) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.pinned_events",
        "event_id": "$pins:hs.test",
        "sender": "@other:hs.test",
        "state_key": "",
        "origin_server_ts": 1_699_999_999_000_u64,
        "content": { "pinned": ids },
    }))
    .expect("raw state")
}

struct Account {
    server: MatrixMockServer,
    pins: Pins,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    keys: Keys,
    room: RoomKey,
    timeline: Arc<Timeline>,
}

/// An account with one joined room holding one message and the given
/// pinned list, and the room's live timeline at generation 0.
async fn account(pinned_ids: &[&str]) -> Account {
    account_with(Some(pinned_ids)).await
}

/// As [`account`], with the pinned list in the sync response only when
/// `pinned_ids` is given: without it the room's info holds none, as for a
/// room the account's sliding sync has not subscribed to.
async fn account_with(pinned_ids: Option<&[&str]>) -> Account {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let mut joined = JoinedRoomBuilder::new(room_id);
    if let Some(ids) = pinned_ids {
        joined = joined.add_state_event(pinned(ids));
    }
    let sdk_room: Room = server
        .sync_room(&client, joined.add_timeline_event(message()))
        .await;
    let timeline = Arc::new(
        TimelineBuilder::new(&sdk_room)
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, events) = mpsc::unbounded_channel();
    let pins = Pins::new(client, keys.clone(), tx);
    Account {
        server,
        pins,
        events,
        keys,
        room,
        timeline,
    }
}

impl Account {
    /// The live timeline's rows, once the message is in it.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn message_row(&self) -> RowKey {
        for _ in 0..200 {
            let found = self
                .timeline
                .items()
                .await
                .iter()
                .map(|i| rows::row(&self.keys, self.room, 0, i, None))
                .find(|r| matches!(&r.content, RowContent::Message { body } if body == "hello"));
            if let Some(row) = found {
                return row.key;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for the message row");
    }

    async fn change(&mut self, pin: bool, row: RowKey) -> Result<PinChange, PinError> {
        let (done, answer) = pin_reply();
        let room = self.room;
        let command = if pin {
            PinCommand::Pin {
                room,
                row,
                confirmed: false,
                done,
            }
        } else {
            PinCommand::Unpin {
                room,
                row,
                confirmed: false,
                done,
            }
        };
        let timeline = Arc::clone(&self.timeline);
        self.pins
            .command(command, move |r| {
                (r == room).then(|| (Arc::clone(&timeline), 0))
            })
            .await;
        answer.await.expect("answered")
    }

    /// Has the homeserver answer a read of the room's pinned list with
    /// `ids`, or with `404` when there is none.
    async fn serve_list(&self, ids: Option<&[&str]>) {
        let response = match ids {
            Some(ids) => ResponseTemplate::new(200).set_body_json(json!({ "pinned": ids })),
            None => ResponseTemplate::new(404)
                .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "no list" })),
        };
        Mock::given(method("GET"))
            .and(path_regex(r"/state/m\.room\.pinned_events"))
            .respond_with(response)
            .mount(self.server.server())
            .await;
    }

    /// The bodies of the `m.room.pinned_events` state events sent.
    async fn sent_lists(&self) -> Vec<serde_json::Value> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.method.as_str() == "PUT" && r.url.path().contains("/state/m.room.pinned_events")
            })
            .map(|r| serde_json::from_slice(&r.body).expect("json body"))
            .collect()
    }
}

/// Pinning a live row sends the room's list with the event added.
#[tokio::test(flavor = "multi_thread")]
async fn pinning_a_row_sends_the_list_with_its_event() {
    let mut a = account(&[]).await;
    a.serve_list(Some(&[])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
    assert_eq!(a.sent_lists().await, [json!({ "pinned": [EVENT] })]);
}

/// Unpinning a pinned row sends the list without it; unpinning a row that
/// is not pinned changes nothing and sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn unpinning_sends_the_list_without_the_event() {
    let mut a = account(&[EVENT, "$older:hs.test"]).await;
    a.serve_list(Some(&[EVENT, "$older:hs.test"])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(false, row).await, Ok(PinChange::Changed)));
    assert_eq!(
        a.sent_lists().await,
        [json!({ "pinned": ["$older:hs.test"] })]
    );

    let mut b = account(&["$older:hs.test"]).await;
    b.serve_list(Some(&["$older:hs.test"])).await;
    let row = b.message_row().await;
    assert!(matches!(
        b.change(false, row).await,
        Ok(PinChange::Unchanged)
    ));
    assert_eq!(b.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// With no pinned list in the room's info, pinning reads the list from the
/// homeserver, so a pin someone else set survives; a room with no list at
/// all (`404`) gets one with the event alone.
#[tokio::test(flavor = "multi_thread")]
async fn pinning_without_a_synced_list_keeps_the_servers_list() {
    for (answer, want) in [
        (
            Some(&["$foreign:hs.test"][..]),
            json!({ "pinned": ["$foreign:hs.test", EVENT] }),
        ),
        (None, json!({ "pinned": [EVENT] })),
    ] {
        let mut a = account_with(None).await;
        a.serve_list(answer).await;
        a.server
            .mock_set_room_pinned_events()
            .ok(owned_event_id!("$set:hs.test"))
            .mount()
            .await;
        let row = a.message_row().await;
        assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
        assert_eq!(a.sent_lists().await, [want]);
    }
}

/// The list is read from the homeserver before every change, even where
/// the room's info holds one: a list the store kept, older than the
/// homeserver's, is not written back over a pin set elsewhere, and an
/// unpin the homeserver's list makes needless sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_reads_the_homeservers_list_over_the_stores() {
    let mut a = account(&["$a:hs.test"]).await;
    a.serve_list(Some(&["$a:hs.test", "$b:hs.test"])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
    assert_eq!(
        a.sent_lists().await,
        [json!({ "pinned": ["$a:hs.test", "$b:hs.test", EVENT] })]
    );

    // The store says the event is pinned, the homeserver that it no longer
    // is: the unpin changes nothing.
    let mut b = account(&[EVENT]).await;
    b.serve_list(Some(&[])).await;
    let row = b.message_row().await;
    assert!(matches!(
        b.change(false, row).await,
        Ok(PinChange::Unchanged)
    ));
    assert_eq!(b.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// A failed read of the homeserver's list changes nothing: the pin is
/// answered with a request error and no list is sent, the store's
/// included.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_sends_no_list() {
    let mut a = account(&["$a:hs.test"]).await;
    Mock::given(method("GET"))
        .and(path_regex(r"/state/m\.room\.pinned_events"))
        .respond_with(
            ResponseTemplate::new(500)
                .set_body_json(json!({ "errcode": "M_UNKNOWN", "error": "down" })),
        )
        .mount(a.server.server())
        .await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(
        a.change(true, row).await,
        Err(PinError::Request(_))
    ));
    assert_eq!(a.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// A row the timeline does not hold, and a room with no open timeline, are
/// refused without a request; a refusal from the homeserver comes back as
/// a request error.
#[tokio::test(flavor = "multi_thread")]
async fn refusals_send_nothing_or_report_the_server() {
    let mut a = account(&[]).await;
    let row = a.message_row().await;
    assert!(matches!(
        a.change(true, RowKey(u64::MAX)).await,
        Err(PinError::NoSuchRow)
    ));
    let (done, answer) = pin_reply();
    a.pins
        .command(
            PinCommand::Pin {
                room: a.room,
                row,
                confirmed: false,
                done,
            },
            |_| None,
        )
        .await;
    assert!(matches!(
        answer.await.expect("answered"),
        Err(PinError::NotOpen)
    ));
    assert_eq!(a.sent_lists().await, [] as [serde_json::Value; 0]);

    a.serve_list(Some(&[])).await;
    a.server
        .mock_set_room_pinned_events()
        .unauthorized()
        .mount()
        .await;
    assert!(matches!(
        a.change(true, row).await,
        Err(PinError::Request(_))
    ));
}

/// The pinned-events list arrives as rows of kyubi's own, keyed apart from
/// the live timeline's rows, and an entry of it can be unpinned.
#[tokio::test(flavor = "multi_thread")]
async fn the_pinned_list_arrives_as_rows_and_unpins() {
    let mut a = account(&[EVENT]).await;
    a.serve_list(Some(&[EVENT])).await;
    a.server
        .mock_room_event()
        .match_event_id()
        .ok(matrix_sdk_test::event_factory::EventFactory::new()
            .text_msg("hello")
            .sender(matrix_sdk::ruma::user_id!("@other:hs.test"))
            .event_id(matrix_sdk::ruma::event_id!("$hello:hs.test"))
            .room(room_id!("!room:hs.test"))
            .into_event())
        .mount()
        .await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let live = a.message_row().await;
    let room = a.room;
    a.pins
        .command(PinCommand::OpenList { room }, |_| None)
        .await;
    let mut list: Vec<TimelineRow> = Vec::new();
    for _ in 0..200 {
        while let Ok(event) = a.events.try_recv() {
            if let AccountEvent::Pins(PinEvent::List { room: r, rows }) = event {
                assert_eq!(r, room);
                list = rows;
            }
        }
        if !list.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(list.len(), 1, "the one pinned event");
    let entry = list.first().expect("one row");
    assert!(matches!(&entry.content, RowContent::Message { body } if body == "hello"));
    assert_ne!(entry.key, live, "the list's rows are keyed apart");
    // The entry's event is found in the live timeline by its event, and
    // not without a live timeline.
    let timeline = Arc::clone(&a.timeline);
    let (done, found) = locate_reply();
    a.pins
        .command(
            PinCommand::Locate {
                room,
                entry: entry.key,
                done,
            },
            move |r| (r == room).then(|| (Arc::clone(&timeline), 0)),
        )
        .await;
    assert_eq!(found.await.expect("answered"), Some(live));
    let (done, found) = locate_reply();
    a.pins
        .command(
            PinCommand::Locate {
                room,
                entry: entry.key,
                done,
            },
            |_| None,
        )
        .await;
    assert_eq!(found.await.expect("answered"), None);
    // Unpinned from the list, with no live timeline at hand.
    let (done, answer) = pin_reply();
    a.pins
        .command(
            PinCommand::Unpin {
                room,
                row: entry.key,
                confirmed: false,
                done,
            },
            |_| None,
        )
        .await;
    assert!(matches!(
        answer.await.expect("answered"),
        Ok(PinChange::Changed)
    ));
    assert_eq!(a.sent_lists().await, [json!({ "pinned": [] })]);
    a.pins
        .command(PinCommand::CloseList { room }, |_| None)
        .await;
    a.pins.stop();
}
