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

use kyubi_matrix::account::links::{Permalink, PermalinkError, Through, permalink, permalink_text};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, RowKey};
use matrix_sdk::Room;
use matrix_sdk::ruma::events::room::member::RoomMemberEvent;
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
    assert_eq!(link.through, Through::Servers);
    let link = link.link;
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

/// A state event with the key `key`.
fn state(kind: &str, key: &str, content: &serde_json::Value) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": kind,
        "event_id": format!("$state-{kind}-{}:hs.test", key.len()),
        "sender": "@mod:other.test",
        "state_key": key,
        "origin_server_ts": 1_699_999_995_000_u64,
        "content": content,
    }))
    .expect("raw state")
}

/// The permalink of the one message of a room with `events` in its state,
/// through the account `@example:localhost` of the mock client, and how often
/// the homeserver was asked who is in the room. It answers with `members`.
async fn link_of(
    events: Vec<Raw<AnySyncStateEvent>>,
    members: Vec<Raw<RoomMemberEvent>>,
) -> (Permalink, usize) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    server.mock_get_members().ok(members).mount().await;
    let builder = events.into_iter().fold(
        JoinedRoomBuilder::new(room_id)
            .add_state_event(create())
            .add_timeline_event(message()),
        JoinedRoomBuilder::add_state_event,
    );
    let sdk_room = server.sync_room(&client, builder).await;
    let timeline = Arc::new(
        TimelineBuilder::new(&sdk_room)
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    let row = message_row(&keys, room, &timeline).await;
    let before = room_reads(&server).await;
    let link = permalink(&client, &keys, Some((timeline, 0)), room, row)
        .await
        .expect("a permalink");
    (link, room_reads(&server).await - before)
}

fn via(link: &Permalink) -> Vec<&str> {
    let (_, query) = link.link.split_once('?').unwrap_or_default();
    query
        .split('&')
        .filter_map(|item| item.strip_prefix("via="))
        .collect()
}

fn member(user: &str, n: u32) -> Raw<RoomMemberEvent> {
    let mut event: serde_json::Value = joined(user, n).deserialize_as_unchecked().expect("JSON");
    event["room_id"] = json!("!room:hs.test");
    serde_json::from_value(event).expect("raw member")
}

/// Most of the members whom the store knows are on the account's own server,
/// the most powerful one too, as where the others were not loaded: the link
/// names the other server and asks nobody (B1680, D1320).
#[tokio::test(flavor = "multi_thread")]
async fn a_permalink_leaves_the_accounts_own_server_out() {
    let (link, asked) = link_of(
        vec![
            state(
                "m.room.power_levels",
                "",
                &json!({ "users": { "@example:localhost": 100 } }),
            ),
            joined("@example:localhost", 1),
            joined("@b:localhost", 2),
            joined("@c:localhost", 3),
            joined("@a:one.test", 4),
        ],
        vec![],
    )
    .await;
    assert_eq!(via(&link), ["one.test"]);
    assert_eq!((link.through, asked), (Through::Servers, 0));
}

/// The servers of the room's addresses come first, the main one before the
/// others, also where it is the account's own: everybody's link names it. A
/// server that the room shuts out is not named.
#[tokio::test(flavor = "multi_thread")]
async fn a_permalink_names_the_rooms_addresses_first() {
    let addresses = json!({
        "alias": "#room:localhost",
        "alt_aliases": ["#room:two.test", "#room:shut.test"],
    });
    let (link, asked) = link_of(
        vec![
            state("m.room.canonical_alias", "", &addresses),
            state(
                "m.room.server_acl",
                "",
                &json!({ "allow": ["*"], "deny": ["shut.test"] }),
            ),
            joined("@example:localhost", 1),
            joined("@a:one.test", 2),
            joined("@b:one.test", 3),
            joined("@c:two.test", 4),
            joined("@d:shut.test", 5),
        ],
        vec![],
    )
    .await;
    assert_eq!(via(&link), ["localhost", "two.test", "one.test"]);
    assert_eq!((link.through, asked), (Through::Servers, 0));
}

/// Where the store knows nobody on another server, the homeserver is asked
/// who is in the room. Only where that brings nobody either does the link
/// name the account's own server, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_permalink_asks_who_is_there_before_it_names_the_own_server() {
    let own = || vec![joined("@example:localhost", 1)];
    let (link, asked) = link_of(
        own(),
        vec![member("@example:localhost", 1), member("@a:one.test", 2)],
    )
    .await;
    assert_eq!(via(&link), ["one.test"]);
    assert_eq!((link.through, asked), (Through::Servers, 1));

    let (link, asked) = link_of(own(), vec![member("@example:localhost", 1)]).await;
    assert_eq!(via(&link), ["localhost"]);
    assert_eq!((link.through, asked), (Through::OwnOnly, 1));
}
