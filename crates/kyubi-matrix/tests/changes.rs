// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of what a row says of a change of the room (D1030, D1031),
//! against matrix-sdk's `MatrixMockServer`: every state event is a change
//! with its type, whoever knows the type, and a message is none.

use kyubi_matrix::account::changes::{Change, Deed, Difference, Was, What};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent};
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::TimelineBuilder;
use serde_json::{Value, json};

const CAROL: &str = "@carol:hs.test";
const DAVE: &str = "@dave:hs.test";

fn state(
    n: usize,
    kind: &str,
    key: &str,
    before: &Value,
    after: &Value,
) -> Raw<AnySyncTimelineEvent> {
    let mut event = json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("$c{n}:hs.test"),
        "sender": CAROL,
        "origin_server_ts": 1_000 + n,
        "content": after,
    });
    if !before.is_null() {
        event["unsigned"] = json!({ "prev_content": before });
    }
    serde_json::from_value(event).expect("a raw event")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_state_event_is_a_change() {
    let member =
        |membership: &str, name: &str| json!({"membership": membership, "displayname": name});
    let topic = |topic: &str| json!({ "topic": topic });
    let events = [
        state(
            0,
            "m.room.member",
            DAVE,
            &Value::Null,
            &member("invite", "Dave"),
        ),
        state(
            1,
            "m.room.member",
            DAVE,
            &member("join", "Dave"),
            &member("ban", "Dave"),
        ),
        state(
            2,
            "m.room.member",
            CAROL,
            &member("join", "Carol"),
            &member("join", "Caro"),
        ),
        state(3, "m.room.topic", "", &topic("Tea"), &topic("Coffee")),
        state(
            4,
            "com.example.lamp",
            "",
            &json!({"on": false}),
            &json!({"on": true}),
        ),
        state(
            5,
            "m.room.power_levels",
            "",
            &json!({}),
            &json!({"users": {DAVE: 50}}),
        ),
    ];
    let count = events.len();
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let mut joined = JoinedRoomBuilder::new(room_id!("!changes:hs.test"));
    for event in events {
        joined = joined.add_timeline_event(event);
    }
    let room = server.sync_room(&client, joined).await;
    let timeline = TimelineBuilder::new(&room)
        .build()
        .await
        .expect("a timeline");
    let keys = Keys::default();
    let changes: Vec<(std::sync::Arc<Change>, Difference)> = timeline
        .items()
        .await
        .iter()
        .filter(|item| item.as_event().is_some())
        .map(|item| {
            let row = rows::row(&keys, RoomKey(1), 0, item, None);
            let RowContent::Change(change) = row.content else {
                panic!("a change");
            };
            let source = row.source.expect("a source");
            let json = source.original.as_deref().expect("the event's JSON");
            (change, Difference::read(json).expect("a difference"))
        })
        .collect();
    assert_eq!(changes.len(), count);
    let kinds: Vec<(&str, bool, bool)> = changes
        .iter()
        .map(|(change, _)| (&*change.event_type, change.known, change.is_member()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("m.room.member", true, true),
            ("m.room.member", true, true),
            ("m.room.member", true, true),
            ("m.room.topic", true, false),
            ("com.example.lamp", false, false),
            ("m.room.power_levels", true, false),
        ]
    );
    let said: Vec<bool> = changes.iter().map(|(_, d)| d.said).collect();
    assert_eq!(said, [false, true, true, true, true, true]);
    let member = |at: usize| match &changes[at].0.what {
        What::Member { who, deed, .. } => (who.name.clone(), *deed),
        _ => panic!("a membership"),
    };
    assert_eq!(member(0), ("Dave".to_owned(), Deed::Invited));
    assert_eq!(member(1), ("Dave".to_owned(), Deed::Banned));
    let What::Profile {
        name: Some(name), ..
    } = &changes[2].0.what
    else {
        panic!("a name");
    };
    assert!(name.before == Was::Set("Carol".into()) && name.after.as_deref() == Some("Caro"));
    let What::Value(topic) = &changes[3].0.what else {
        panic!("a topic");
    };
    assert!(topic.before == Was::Set("Tea".into()) && topic.after.as_deref() == Some("Coffee"));
    assert!(changes[4].0.what == What::Other);
    let [line] = &*changes[4].1.lines else {
        panic!("one line");
    };
    assert_eq!(
        (line.before.as_deref(), line.after.as_deref()),
        (Some("false"), Some("true"))
    );
    let What::Levels(levels) = &changes[5].0.what else {
        panic!("levels");
    };
    let people: Vec<_> = levels.people.iter().map(|p| (p.before, p.after)).collect();
    assert_eq!(people, [(Some(0), Some(50))]);
}
