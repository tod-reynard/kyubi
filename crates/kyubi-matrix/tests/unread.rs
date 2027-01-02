// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of a started actor that is asked where its account stopped
//! reading (D520), against matrix-sdk's `MatrixMockServer`: a room that was
//! open when Kyubi was closed is answered for as it is now, not as it was
//! then, also where the homeserver's first answer leaves it out, and a
//! receipt the account just sent counts at once. Every
//! identifier is synthetic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::key_pool::AcctId;
use kyubi_core::layout::AcctRef;
use kyubi_core::send::{PanelContext, ReceiptKind, receipt_permit};
use kyubi_matrix::account::actor::{self, AccountEvent, AccountHandle as _, Command, Options};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow};
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand, receipt_reply};
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType as SendAs;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};

use super::actor_timelines::client_and_writer;
use super::receipts::focus;

const ROOM: &str = "!read:hs.test";

/// How long an awaited state may take before the test fails.
const STEP: Duration = Duration::from_secs(30);

/// A homeserver on which the room is far down the list: it speaks of it, and
/// of the message of the night, once the room itself is asked for or the list
/// down to it.
struct FarDown {
    told: AtomicBool,
}

impl Respond for FarDown {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
        let down_to = body["lists"]["all_rooms"]["ranges"][0][1].as_u64();
        let listed = !body["room_subscriptions"][ROOM].is_null() || down_to > Some(19);
        let asked = body["conn_id"] == "room-list" && listed;
        if !asked || self.told.swap(true, Ordering::Relaxed) {
            return ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "idle", "lists": { "all_rooms": { "count": 40 } } }))
                .set_delay(Duration::from_millis(50));
        }
        ResponseTemplate::new(200).set_body_json(json!({
            "pos": "told",
            "lists": { "all_rooms": { "count": 40 } },
            "rooms": { ROOM: { "timeline": [{
                "type": "m.room.message",
                "event_id": "$night:hs.test",
                "sender": "@bob:hs.test",
                "origin_server_ts": 9_000,
                "content": { "msgtype": "m.text", "body": "night" },
            }] } },
        }))
    }
}

fn body(rows: &Vector<TimelineRow>, key: Option<RowKey>) -> Option<&str> {
    let row = rows.iter().find(|row| Some(row.key) == key)?;
    match &row.content {
        RowContent::Message { body, .. } => Some(body),
        _ => None,
    }
}

/// The message `read` has the receipt at.
fn stands_at(rows: &Vector<TimelineRow>, read: ReceiptAnswer) -> Option<&str> {
    match read.at {
        ReceiptAt::Event(read) => body(rows, read.row),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_from_the_last_run_is_answered_for_as_it_is_now() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .respond_with(FarDown {
            told: AtomicBool::new(false),
        })
        .mount()
        .await;
    server
        .mock_send_receipt(SendAs::ReadPrivate)
        .expect_any_access_token()
        .ok()
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "unread-far-down").await;
    let acct = AcctId::new(writer.acct.as_u128());
    // The last run: one message, and read.
    let own = client.user_id().expect("signed in").to_owned();
    let f = EventFactory::new()
        .room(room_id!("!read:hs.test"))
        .sender(user_id!("@bob:hs.test"));
    let known = JoinedRoomBuilder::new(room_id!("!read:hs.test"))
        .add_timeline_event(
            f.text_msg("evening")
                .event_id(event_id!("$evening:hs.test")),
        )
        .add_receipt(
            f.read_receipts()
                .add(
                    event_id!("$evening:hs.test"),
                    &own,
                    ReceiptType::ReadPrivate,
                    ReceiptThread::Unthreaded,
                )
                .into_event(),
        );
    let known = server.sync_room(&client, known).await;
    // The last run learned that the room is not encrypted, too.
    server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    known
        .latest_encryption_state()
        .await
        .expect("it is not encrypted");

    // Read receipts are private and no room is read-only.
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let answer = lookup.keys.iter().map(|key| match key.as_str() {
                    READ_ONLY => Some(json!(false)),
                    "privacy.activity.read_receipts" => Some(json!("private")),
                    _ => None,
                });
                let _answered = lookup.reply.send(answer.collect());
            }
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (handle, mut events) = actor::start_with(writer.acct, client, writer, options)
        .await
        .expect("the actor starts");
    let answered = tokio::time::timeout(STEP, async {
        let mut listed = Vector::new();
        let room: RoomKey = loop {
            if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
                for diff in diffs {
                    diff.apply(&mut listed);
                }
                if let Some(entry) = listed.iter().next() {
                    break entry.room;
                }
            }
        };
        let claims = TimelineClaims::none();
        let open = Command::OpenTimeline { room, claims };
        handle.command(open).expect("the actor runs");
        let fetch = Command::FetchTimelines;
        handle.command(fetch).expect("the actor runs");
        let (done, mut answer) = receipt_reply();
        let asked = Command::Unread(UnreadCommand::Receipt { room, done });
        handle.command(asked).expect("the actor runs");
        let mut rows = Vector::new();
        let mut answered = None;
        while body(&rows, answered.and_then(|a: ReceiptAnswer| a.newest)) != Some("night") {
            tokio::select! {
                event = events.recv() => {
                    if let AccountEvent::Timeline { diffs, .. } = event.expect("the actor runs") {
                        for diff in diffs {
                            diff.apply(&mut rows);
                        }
                    }
                }
                at = &mut answer, if answered.is_none() => {
                    answered = Some(at.expect("answered"));
                }
            }
        }
        let read = answered.expect("answered");
        assert_eq!(stands_at(&rows, read), Some("evening"));

        // What the account sends now is known before the homeserver, which
        // here never does, gives it back.
        let panel = PanelContext {
            account: AcctRef::new(0),
            acct,
            room: room.0,
            thread: None,
        };
        let permit = receipt_permit(focus(Some(panel)), panel, ReceiptKind::Read);
        let sends = ReceiptCommand::Permitted(permit.expect("a permit"));
        let sends = Command::Receipts(sends);
        handle.command(sends).expect("the actor runs");
        // A question right behind it gets that answer too (D1110).
        let (done, answer) = receipt_reply();
        let asked = Command::Unread(UnreadCommand::Receipt { room, done });
        handle.command(asked).expect("the actor runs");
        let answer = answer.await.expect("answered");
        assert_eq!(stands_at(&rows, answer), Some("night"));
    });
    answered.await.expect("the answers are about the night too");

    let (done, stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    let _stopped = stopped.await;
    drop(events);
    let _removed = std::fs::remove_dir_all(&dir);
}
