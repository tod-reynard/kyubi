// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of what a row says of its message's text (D266), against
//! matrix-sdk's `MatrixMockServer`: what it was sent as, and the text
//! `kyubi-ui` looks for links in (D266, D269).

use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, SentAs};
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::TimelineBuilder;
use serde_json::{Value, json};

const ADDRESS: &str = "see https://example.org/a.";

fn event(n: usize, content: &Value) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": format!("$m{n}:hs.test"),
        "sender": "@carol:hs.test",
        "origin_server_ts": 1_000 + n,
        "content": content,
    }))
    .expect("a raw event")
}

/// A row carries its plain text where the core finds a link in it and
/// the event has no HTML: a text's, a notice's, an action's or a caption's,
/// and never a file's name. It says whether it is an action or a notice.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_carries_its_text_and_what_it_was_sent_as() {
    let html = json!({
        "msgtype": "m.text", "body": ADDRESS,
        "format": "org.matrix.custom.html", "formatted_body": "<b>see</b>",
    });
    let image = |body: &str| {
        json!({
            "msgtype": "m.image", "body": body, "filename": "a.png",
            "url": "mxc://hs.test/a",
        })
    };
    // Each content, what it was sent as, and the text it carries.
    let cases = [
        (
            json!({ "msgtype": "m.text", "body": ADDRESS }),
            SentAs::Text,
            Some(ADDRESS),
        ),
        (
            json!({ "msgtype": "m.text", "body": "see example.org" }),
            SentAs::Text,
            None,
        ),
        (
            json!({ "msgtype": "m.text", "body": "in #garden:example.org" }),
            SentAs::Text,
            Some("in #garden:example.org"),
        ),
        (
            json!({ "msgtype": "m.notice", "body": ADDRESS }),
            SentAs::Notice,
            Some(ADDRESS),
        ),
        (
            json!({ "msgtype": "m.emote", "body": ADDRESS }),
            SentAs::Emote,
            Some(ADDRESS),
        ),
        (
            json!({ "msgtype": "m.emote", "body": "waves" }),
            SentAs::Emote,
            None,
        ),
        (html, SentAs::Text, None),
        (image(ADDRESS), SentAs::Text, Some(ADDRESS)),
        (
            json!({
                "msgtype": "m.image", "body": "https://example.org",
                "url": "mxc://hs.test/a",
            }),
            SentAs::Text,
            None,
        ),
    ];
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let mut joined = JoinedRoomBuilder::new(room_id!("!text:hs.test"));
    for (n, (content, ..)) in cases.iter().enumerate() {
        joined = joined.add_timeline_event(event(n, content));
    }
    let room = server.sync_room(&client, joined).await;
    let timeline = TimelineBuilder::new(&room)
        .build()
        .await
        .expect("a timeline");
    let keys = Keys::default();
    let rows: Vec<_> = timeline
        .items()
        .await
        .iter()
        .filter(|item| item.as_event().is_some())
        .map(|item| rows::row(&keys, RoomKey(1), 0, item, None))
        .collect();
    assert_eq!(rows.len(), cases.len());
    for (row, (content, sent, addressed)) in rows.iter().zip(&cases) {
        assert!(
            matches!(&row.content, RowContent::Message { sent_as, .. } if sent_as == sent),
            "{content}"
        );
        let source = row.source.as_deref().expect("a source");
        assert_eq!(source.addressed.as_deref(), *addressed, "{content}");
    }
}
