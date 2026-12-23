// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of a row's permalink (`kyubi_matrix::account::links`,
//! `timeline::CopyPermalink`; TODO.md, "Matrix links in the shell")
//! against matrix-sdk's `MatrixMockServer`: the link the core writes from
//! the room ID, the event ID and the room's routing servers is the one
//! ruma's `MatrixToUri` writes for the same event through the SDK's
//! `Room::route`, no member or state read goes to the server for it, a
//! row the live timeline does not hold or a timeline that is not open is
//! refused, and an identifier ruma takes and the core's parser refuses is
//! an error. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_matrix::account::links::{PermalinkError, permalink, permalink_text};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, RowKey};
use matrix_sdk::Room;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, event_id, owned_server_name, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::json;

const EVENT: &str = "$hello:hs.test";

fn message() -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": EVENT,
        "sender": "@a:one.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "msgtype": "m.text", "body": "hello" },
    }))
    .expect("raw event")
}

fn joined(user: &str, n: u32) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.member",
        "event_id": format!("$m{n}:hs.test"),
        "sender": user,
        "state_key": user,
        "origin_server_ts": 1_699_999_990_000_u64 + u64::from(n),
        "content": { "membership": "join" },
    }))
    .expect("raw member")
}

/// The room's create event. Without one the SDK knows no creator, so
/// `Room::power_levels` fails with `InsufficientData` and every member,
/// the moderator too, is read at the default power level 0. Room version
/// 11 makes the sender the creator without the creator power level 12
/// would give it, so the moderator's 100 is the power-levels event's.
fn create() -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.create",
        "event_id": "$create:hs.test",
        "sender": "@mod:other.test",
        "state_key": "",
        "origin_server_ts": 1_699_999_970_000_u64,
        "content": { "room_version": "11" },
    }))
    .expect("raw create")
}

fn power_levels() -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.power_levels",
        "event_id": "$pl:hs.test",
        "sender": "@mod:other.test",
        "state_key": "",
        "origin_server_ts": 1_699_999_980_000_u64,
        "content": { "users": { "@mod:other.test": 100 } },
    }))
    .expect("raw power levels")
}

/// A joined room whose members are on three servers, a moderator on the
/// least populous one, with one message, and its live timeline.
async fn room() -> (MatrixMockServer, Room, Keys, RoomKey, Arc<Timeline>) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let builder = JoinedRoomBuilder::new(room_id)
        .add_state_event(create())
        .add_state_event(power_levels())
        .add_state_event(joined("@mod:other.test", 1))
        .add_state_event(joined("@a:one.test", 2))
        .add_state_event(joined("@b:one.test", 3))
        .add_state_event(joined("@c:one.test", 4))
        .add_state_event(joined("@d:two.test", 5))
        .add_state_event(joined("@e:two.test", 6))
        .add_timeline_event(message());
    let sdk_room = server.sync_room(&client, builder).await;
    let timeline = Arc::new(
        TimelineBuilder::new(&sdk_room)
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    (server, sdk_room, keys, room, timeline)
}

/// How many requests for the room's members or state the server has had:
/// what `Room::route` would ask for if the store did not answer it. The
/// timeline's own requests, such as a back-pagination, are not counted.
async fn room_reads(server: &MatrixMockServer) -> usize {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| {
            let path = r.url.path();
            path.contains("/members") || path.contains("/state")
        })
        .count()
}

/// The message's row in the live timeline at generation 0.
#[expect(
    clippy::panic,
    reason = "a test helper that fails the test with what it waited for"
)]
async fn message_row(keys: &Keys, room: RoomKey, timeline: &Timeline) -> RowKey {
    for _ in 0..200 {
        let found = timeline
            .items()
            .await
            .iter()
            .map(|i| rows::row(keys, room, 0, i, None))
            .find(|r| matches!(&r.content, RowContent::Message { body, .. } if body == "hello"));
        if let Some(row) = found {
            return row.key;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for the message row");
}

/// The permalink is ruma's for the same event and routing servers: the
/// moderator's server first, then the others by population, and no request
/// goes out for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_rows_permalink_is_the_one_ruma_writes() {
    let (server, sdk_room, keys, room, timeline) = room().await;
    let row = message_row(&keys, room, &timeline).await;
    let before = room_reads(&server).await;

    let link = permalink(
        &sdk_room.client(),
        &keys,
        Some((Arc::clone(&timeline), 0)),
        room,
        row,
    )
    .await
    .expect("a permalink");

    assert_eq!(
        room_reads(&server).await,
        before,
        "a permalink reads no member or state from the server"
    );
    let ruma = sdk_room
        .matrix_to_event_permalink(event_id!("$hello:hs.test"))
        .await
        .expect("ruma's permalink")
        .to_string();
    assert_eq!(link, ruma);
    assert_eq!(
        link,
        "https://matrix.to/#/!room:hs.test/$hello:hs.test?via=other.test&via=one.test&via=two.test"
    );
}

/// No live timeline, or a row it does not hold, gives no permalink.
#[tokio::test(flavor = "multi_thread")]
async fn a_permalink_needs_an_open_timeline_and_its_row() {
    let (_server, sdk_room, keys, room, timeline) = room().await;
    let row = message_row(&keys, room, &timeline).await;
    let client = sdk_room.client();

    let closed = permalink(&client, &keys, None, room, row).await;
    assert_eq!(closed, Err(PermalinkError::NotOpen));

    let unknown = permalink(
        &client,
        &keys,
        Some((Arc::clone(&timeline), 0)),
        room,
        RowKey(u64::MAX),
    )
    .await;
    assert_eq!(unknown, Err(PermalinkError::NoSuchRow));
}

/// ruma takes `$` alone as an event ID; the core's grammar asks for at
/// least one byte after the sigil (ID-1), so the permalink is an error
/// rather than ruma's text.
#[test]
fn an_identifier_the_core_refuses_is_an_error() {
    let bare = <&EventId>::try_from("$").expect("ruma takes a bare sigil");
    let refused = permalink_text(room_id!("!room:hs.test"), bare, &[]);
    assert_eq!(refused, Err(PermalinkError::Identifier));

    let written = permalink_text(
        room_id!("!room:hs.test"),
        event_id!("$hello:hs.test"),
        &[owned_server_name!("hs.test")],
    );
    assert_eq!(
        written.as_deref(),
        Ok("https://matrix.to/#/!room:hs.test/$hello:hs.test?via=hs.test")
    );
}
