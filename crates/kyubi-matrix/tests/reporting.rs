// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's report path (`kyubi_matrix::account::reporting`)
//! against matrix-sdk's `MatrixMockServer`: each kind goes to the account's
//! own homeserver on the stable path where the server advertises the
//! version the endpoint is in, else on the unstable path MSC4151 and
//! MSC4260 name; the reason is sent as typed, never kept in the command's
//! `Debug`; and `M_UNRECOGNIZED` and `M_NOT_FOUND` come back as written-out
//! errors. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_matrix::account::reporting::{ReportCommand, ReportError, Subject, report_reply, send};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, RowKey};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::json;

fn message() -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": "$spam:hs.test",
        "sender": "@spammer:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "msgtype": "m.text", "body": "buy now" },
    }))
    .expect("raw event")
}

struct Account {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    room: RoomKey,
    timeline: Arc<Timeline>,
}

/// An account on a server advertising `versions`, with one joined room
/// holding one message, and every report answered with `status` and
/// `body`.
async fn account(versions: &[&str], status: u16, body: serde_json::Value) -> Account {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .respond_with_code_and_json(
            200,
            json!({ "versions": versions, "unstable_features": {} }),
        )
        .mount()
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"/report"))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server.server())
        .await;
    let client = server.client_builder().no_server_versions().build().await;
    let room_id = room_id!("!room:hs.test");
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(message()),
        )
        .await;
    let timeline = Arc::new(
        TimelineBuilder::new(&sdk_room)
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    Account {
        server,
        client,
        keys,
        room,
        timeline,
    }
}

impl Account {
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
                .find(
                    |r| matches!(&r.content, RowContent::Message { body, .. } if body == "buy now"),
                );
            if let Some(row) = found {
                return row.key;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for the message row");
    }

    async fn report(&self, subject: Subject, reason: &str) -> (Result<(), ReportError>, bool) {
        let (done, answer) = report_reply();
        let room = self.room;
        let timeline = Arc::clone(&self.timeline);
        let command = ReportCommand {
            room,
            subject,
            reason: reason.to_owned(),
            confirmed: false,
            done,
        };
        let unsupported = send(&self.client, &self.keys, command, move |r| {
            (r == room).then(|| (Arc::clone(&timeline), 0))
        })
        .await;
        (answer.await.expect("answered"), unsupported)
    }

    /// The path and body of every report request.
    async fn reports(&self) -> Vec<(String, serde_json::Value)> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "POST" && r.url.path().contains("/report"))
            .map(|r| {
                (
                    r.url.path().to_owned(),
                    serde_json::from_slice(&r.body).expect("json body"),
                )
            })
            .collect()
    }
}

/// A server advertising v1.14 takes all three kinds on their stable paths;
/// the reason goes as typed, and an empty one is left out of an event
/// report, where it is optional.
#[tokio::test(flavor = "multi_thread")]
async fn a_v1_14_server_takes_every_kind_on_the_stable_paths() {
    let a = account(&["v1.11", "v1.13", "v1.14"], 200, json!({})).await;
    let row = a.message_row().await;
    assert!(matches!(
        a.report(Subject::Room, "spam room").await.0,
        Ok(())
    ));
    assert!(matches!(
        a.report(Subject::Sender(row), "spammer").await.0,
        Ok(())
    ));
    assert!(matches!(a.report(Subject::Event(row), "").await.0, Ok(())));
    let sent = a.reports().await;
    assert_eq!(sent.len(), 3);
    let (room_path, room_body) = &sent[0];
    assert!(
        room_path.starts_with("/_matrix/client/v3/rooms/"),
        "{room_path}"
    );
    assert!(room_path.ends_with("/report"), "{room_path}");
    assert_eq!(room_body, &json!({ "reason": "spam room" }));
    let (user_path, user_body) = &sent[1];
    assert!(
        user_path.starts_with("/_matrix/client/v3/users/"),
        "{user_path}"
    );
    assert!(user_path.ends_with("/report"), "{user_path}");
    assert!(
        user_path.contains("spammer"),
        "the row's sender: {user_path}"
    );
    assert_eq!(user_body, &json!({ "reason": "spammer" }));
    let (event_path, event_body) = &sent[2];
    assert!(
        event_path.starts_with("/_matrix/client/v3/rooms/") && event_path.contains("/report/"),
        "{event_path}"
    );
    assert!(
        event_path.contains("spam:hs.test"),
        "the row's event: {event_path}"
    );
    assert_eq!(event_body, &json!({}));
}

/// A server that advertises neither v1.13 nor v1.14 gets room and user
/// reports on the unstable paths MSC4151 and MSC4260 name, which no flag
/// announces; event reports stay on the v3 path.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_server_gets_the_unstable_paths() {
    let a = account(&["v1.1", "v1.11"], 200, json!({})).await;
    let row = a.message_row().await;
    assert!(matches!(a.report(Subject::Room, "r").await.0, Ok(())));
    assert!(matches!(
        a.report(Subject::Sender(row), "u").await.0,
        Ok(())
    ));
    assert!(matches!(a.report(Subject::Event(row), "e").await.0, Ok(())));
    let paths: Vec<String> = a.reports().await.into_iter().map(|(p, _)| p).collect();
    assert!(
        paths.first().is_some_and(|p| p
            .starts_with("/_matrix/client/unstable/org.matrix.msc4151/rooms/")
            && p.ends_with("/report")),
        "{paths:?}"
    );
    assert!(
        paths
            .get(1)
            .is_some_and(|p| p.starts_with("/_matrix/client/unstable/org.matrix.msc4260/users/")),
        "{paths:?}"
    );
    assert!(
        paths
            .get(2)
            .is_some_and(|p| p.starts_with("/_matrix/client/v3/rooms/") && p.contains("/report/")),
        "{paths:?}"
    );
}

/// `M_UNRECOGNIZED` is "the homeserver does not take this kind", and the
/// caller hears it so that it reads the server facts again; `M_NOT_FOUND`
/// is its own answer.
#[tokio::test(flavor = "multi_thread")]
async fn unrecognized_and_not_found_are_written_out() {
    let a = account(
        &["v1.11"],
        404,
        json!({ "errcode": "M_UNRECOGNIZED", "error": "Unrecognized request" }),
    )
    .await;
    let (result, unsupported) = a.report(Subject::Room, "r").await;
    assert!(matches!(result, Err(ReportError::NotSupported)));
    assert!(unsupported);

    let b = account(
        &["v1.14"],
        404,
        json!({ "errcode": "M_NOT_FOUND", "error": "Unknown room" }),
    )
    .await;
    let (result, unsupported) = b.report(Subject::Room, "r").await;
    assert!(matches!(result, Err(ReportError::NotFound)));
    assert!(!unsupported);
    assert_eq!(
        ReportError::NotFound.to_string(),
        "the homeserver does not know what was reported"
    );
}

/// A row the timeline does not hold is refused without a request.
#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_row_is_refused_without_a_request() {
    let a = account(&["v1.14"], 200, json!({})).await;
    let _row = a.message_row().await;
    let (result, _) = a.report(Subject::Event(RowKey(u64::MAX)), "e").await;
    assert!(matches!(result, Err(ReportError::NoSuchRow)));
    assert_eq!(a.reports().await.len(), 0);
}

/// The command's `Debug` gives the reason's length, never its text.
#[test]
fn the_reason_is_not_in_debug_output() {
    let (done, _answer) = report_reply();
    let command = ReportCommand {
        room: RoomKey(1),
        subject: Subject::Room,
        reason: "a private reason".to_owned(),
        confirmed: false,
        done,
    };
    let shown = format!("{command:?}");
    assert!(!shown.contains("private"), "{shown}");
    assert!(shown.contains("reason_chars: 16"), "{shown}");
}

/// A member of the members view is reported by the actor's interned key:
/// the user ID comes from the interner, the request goes to the user
/// report path with the reason as typed, and a key the actor never made is
/// refused without a request.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_is_reported_by_key() {
    let a = account(&["v1.11", "v1.13", "v1.14"], 200, json!({})).await;
    let member = a.keys.user(matrix_sdk::ruma::user_id!("@member:hs.test"));
    assert!(matches!(
        a.report(Subject::Member(member), "abuse").await.0,
        Ok(())
    ));
    assert!(matches!(
        a.report(Subject::Member(rows::UserKey(u64::MAX)), "never sent")
            .await
            .0,
        Err(ReportError::NoSuchMember)
    ));
    let sent = a.reports().await;
    assert_eq!(sent.len(), 1, "the unknown key sent nothing");
    let (path, body) = &sent[0];
    assert!(path.starts_with("/_matrix/client/v3/users/"), "{path}");
    assert!(path.contains("member"), "the member's user: {path}");
    assert!(path.ends_with("/report"), "{path}");
    assert_eq!(body, &json!({ "reason": "abuse" }));
}
