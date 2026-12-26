// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of marking rooms read without opening them (D431,
//! `kyubi_matrix::account::mark_read`), against matrix-sdk's
//! `MatrixMockServer`: which receipts go out, public or private, and that a
//! failure ends the run. Every identifier is synthetic.

use kyubi_core::notify::SharedEvent;
use kyubi_matrix::account::mark_read::{MarkRead, MarkReader, Marked, ReadRoom};
use kyubi_matrix::account::notify::{ProfileIds, ReadPart};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use matrix_sdk::ThreadingSupport;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, room_id};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::mock_server::Server;

fn message(id: &str, thread: Option<&str>) -> Raw<AnySyncTimelineEvent> {
    let mut content = json!({ "msgtype": "m.text", "body": "a message" });
    if let Some(root) = thread {
        content["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": root });
    }
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": "@other:hs.test",
        "origin_server_ts": 1_000,
        "content": content,
    }))
    .expect("a raw event")
}

fn first() -> &'static RoomId {
    room_id!("!first:hs.test")
}

fn second() -> &'static RoomId {
    room_id!("!second:hs.test")
}

struct World {
    server: Server,
    reader: MarkReader,
    rooms: [RoomKey; 2],
    root: SharedEvent,
}

/// Two joined rooms; the first holds a thread between two messages.
async fn world(settings: Option<(String, RoomSettingsLookups)>) -> World {
    let server = Server::new().await;
    let client = server
        .client_builder()
        .on_builder(|builder| {
            builder.with_threading_support(ThreadingSupport::Enabled {
                with_subscriptions: false,
            })
        })
        .build()
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(first())
                .add_timeline_event(message("$root:hs.test", None))
                .add_timeline_event(message("$reply-1:hs.test", Some("$root:hs.test")))
                .add_timeline_event(message("$reply-2:hs.test", Some("$root:hs.test")))
                .add_timeline_event(message("$last:hs.test", None)),
        )
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(second()).add_timeline_event(message("$only:hs.test", None)),
        )
        .await;
    // The event cache takes a sync's events in on a task of its own.
    for id in [first(), second()] {
        for _ in 0..200 {
            let cache = client.event_cache().expect("an event cache");
            let (room, _keep) = cache.room(id).await.expect("the room's cache");
            if !room.events().await.expect("its events").is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
    let keys = Keys::default();
    let ids = ProfileIds::default();
    World {
        server,
        rooms: [keys.room(first()), keys.room(second())],
        root: ids.event(first(), event_id!("$root:hs.test")),
        reader: MarkReader {
            client,
            keys,
            ids: Some(ids),
            settings,
            threaded: true,
        },
    }
}

impl World {
    /// Marks both rooms read, the first with its thread, and gives each
    /// room's answer.
    async fn mark_both(&self) -> Vec<Marked> {
        self.mark_in_turn(None).await
    }

    async fn mark_in_turn(&self, turn: Option<oneshot::Receiver<()>>) -> Vec<Marked> {
        let (done, mut answers) = mpsc::unbounded_channel();
        self.reader
            .run(MarkRead {
                rooms: vec![
                    ReadRoom {
                        room: self.rooms[0],
                        threads: vec![self.root],
                    },
                    ReadRoom {
                        room: self.rooms[1],
                        threads: Vec::new(),
                    },
                ],
                turn,
                done,
            })
            .await;
        let mut heard = Vec::new();
        while let Some(answer) = answers.recv().await {
            heard.push(answer);
        }
        heard
    }

    /// Both rooms, answered as not marked.
    fn none_marked(&self) -> [Marked; 2] {
        self.rooms.map(|room| Marked { room, read: None })
    }

    /// Waits until the event cache holds `count` events of a room.
    async fn holds(&self, id: &RoomId, count: usize) {
        let mut held = 0;
        for _ in 0..200 {
            let cache = self.reader.client.event_cache().expect("an event cache");
            let (room, _keep) = cache.room(id).await.expect("the room's cache");
            held = room.events().await.expect("its events").len();
            if held >= count {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(held >= count, "the event cache holds {held}");
    }

    /// The receipts sent, as (the path's end, the thread named).
    async fn receipts(&self) -> Vec<(String, Option<String>)> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter_map(|request| {
                let path = request.url.path();
                let (_, what) = path.split_once("/receipt/")?;
                let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
                let thread = body.get("thread_id").and_then(Value::as_str);
                Some((what.replace("%24", "$"), thread.map(ToOwned::to_owned)))
            })
            .collect()
    }
}

/// A room gets one receipt without a thread, for its newest event, and one
/// for its thread's newest reply; the next room follows. They are private
/// where nothing says otherwise (SA-9).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_and_its_threads_are_marked_read_room_after_room() {
    let world = world(None).await;
    world
        .server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    let answers = world.mark_both().await;
    let [first, second] = world.rooms;
    assert_eq!(
        answers,
        [
            Marked {
                room: first,
                read: Some(vec![
                    (ReadPart::Whole, 1_000),
                    (ReadPart::Thread(world.root), 1_000)
                ]),
            },
            Marked {
                room: second,
                read: Some(vec![(ReadPart::Whole, 1_000)]),
            },
        ]
    );
    assert_eq!(
        world.receipts().await,
        [
            ("m.read.private/$last:hs.test".to_owned(), None),
            (
                "m.read.private/$reply-2:hs.test".to_owned(),
                Some("$root:hs.test".to_owned())
            ),
            ("m.read.private/$only:hs.test".to_owned(), None),
        ]
    );
}

/// A room whose newest event is a thread's reply gets its receipt for the
/// newest event outside threads, where the SDK looks for it, and its count
/// goes once the receipt comes back. The thread gets its own, though nobody
/// named it.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_is_newest_keeps_no_count() {
    let mut world = world(None).await;
    world
        .server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    let client = world.reader.client.clone();
    world
        .server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(second())
                .add_timeline_event(message("$new:hs.test", Some("$only:hs.test"))),
        )
        .await;
    world.holds(second(), 2).await;
    let room = client.get_room(second()).expect("the room");
    assert_eq!(room.num_unread_messages(), 1);
    let answers = world.mark_both().await;
    assert!(answers.iter().all(|marked| marked.read.is_some()));
    let sent = world.receipts().await;
    let thread = Some("$only:hs.test".to_owned());
    assert_eq!(
        sent.get(2..).expect("the second room's"),
        [
            ("m.read.private/$only:hs.test".to_owned(), None),
            ("m.read.private/$new:hs.test".to_owned(), thread.clone()),
        ]
    );
    let own = client.user_id().expect("a user").to_owned();
    let receipts = EventFactory::new()
        .read_receipts()
        .add(
            event_id!("$only:hs.test"),
            &own,
            ReceiptType::ReadPrivate.to_string().as_str().into(),
            ReceiptThread::Unthreaded,
        )
        .into_event();
    world
        .server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(second()).add_receipt(receipts),
        )
        .await;
    for _ in 0..200 {
        if room.num_unread_messages() == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(room.num_unread_messages(), 0);

    // A client that keeps replies in the timeline counts them there.
    world.reader.threaded = false;
    world.mark_both().await;
    let sent = world.receipts().await;
    assert_eq!(
        sent.last(),
        Some(&("m.read.private/$new:hs.test".to_owned(), None))
    );
}

/// `privacy.receipts.public` makes them public, but a thread's stays
/// private where a `[thread]` block says so, and all do in a read-only room,
/// or where nobody can say whether it is one (WA-2).
#[tokio::test(flavor = "multi_thread")]
async fn the_setting_makes_the_receipts_public() {
    // Unconstrained, or a dropped `MockGuard` can spin for ever: it waits
    // for its lock inside this poll, which tokio stops serving once the
    // poll has used its budget up.
    tokio::task::unconstrained(mark_under_each_setting()).await;
}

async fn mark_under_each_setting() {
    let writable = json!(false);
    for (threads_too, read_only) in [
        (true, Some(writable.clone())),
        (false, Some(writable)),
        (true, Some(json!(true))),
        (true, None),
    ] {
        let held = read_only != Some(json!(false));
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                if let Some(lookup) = request.into_lookup() {
                    let public = threads_too || !lookup.facts.thread;
                    let of = |key: &String| match key.as_str() {
                        READ_ONLY => read_only.clone(),
                        _ => Some(json!(public)),
                    };
                    let answer = lookup.keys.iter().map(of).collect();
                    let _answered = lookup.reply.send(answer);
                }
            }
        });
        let world = world(Some(("account".to_owned(), route))).await;
        for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
            world.server.mock_send_receipt(kind).ok().mount().await;
        }
        let answers = world.mark_both().await;
        assert!(answers.iter().all(|marked| marked.read.is_some()));
        let sent = world.receipts().await;
        assert_eq!(sent.len(), 3);
        for (what, thread) in sent {
            let public = !held && (threads_too || thread.is_none());
            assert_eq!(what.starts_with("m.read/"), public, "{what}");
        }
    }
}

/// A receipt the server refuses ends the run: the rooms after it are
/// answered as not marked, and nothing is sent for them.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_ends_the_run() {
    let world = world(None).await;
    // No receipt endpoint is mounted, so the server answers 404.
    let answers = world.mark_both().await;
    assert_eq!(answers, world.none_marked());
    let sent = world.receipts().await;
    assert!(sent.iter().all(|(what, _)| what.contains("$last")));
}

/// A run waits for its turn, and then names what was the newest event when
/// it was asked for: a message that arrived meanwhile stays unread. One
/// whose turn never comes sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_arrives_before_the_turn_stays_unread() {
    let world = world(None).await;
    world
        .server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    let (call_off, turn) = oneshot::channel();
    drop(call_off);
    assert_eq!(world.mark_in_turn(Some(turn)).await, world.none_marked());
    assert_eq!(world.receipts().await, []);

    let (go, turn) = oneshot::channel();
    let arrives = async {
        // The run has chosen its events well within this time.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let late = message("$late:hs.test", None);
        world
            .server
            .sync_room(
                &world.reader.client,
                JoinedRoomBuilder::new(second()).add_timeline_event(late),
            )
            .await;
        world.holds(second(), 2).await;
        assert_eq!(world.receipts().await, [], "nothing goes out before");
        go.send(()).expect("the run waits");
    };
    let (answers, ()) = tokio::join!(world.mark_in_turn(Some(turn)), arrives);
    assert!(answers.iter().all(|marked| marked.read.is_some()));
    let sent = world.receipts().await;
    assert_eq!(sent.len(), 3);
    assert!(sent.iter().all(|(what, _)| !what.contains("$late")));
}

/// An event dated in the future counts as sent now, so that a receipt for
/// it does not cover what is sent later.
#[tokio::test(flavor = "multi_thread")]
async fn a_date_in_the_future_reads_no_later_message() {
    let world = world(None).await;
    world
        .server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    let ahead = Raw::from_json_string(
        json!({
            "type": "m.room.message",
            "event_id": "$ahead:hs.test",
            "sender": "@other:hs.test",
            "origin_server_ts": 9_000_000_000_000_u64,
            "content": { "msgtype": "m.text", "body": "from the future" },
        })
        .to_string(),
    )
    .expect("a raw event");
    world
        .server
        .sync_room(
            &world.reader.client,
            JoinedRoomBuilder::new(second()).add_timeline_event(ahead),
        )
        .await;
    world.holds(second(), 2).await;
    let answers = world.mark_both().await;
    let read = answers.last().and_then(|marked| marked.read.clone());
    let [(ReadPart::Whole, at)] = read.expect("it was marked")[..] else {
        panic!("one receipt");
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_millis();
    assert!(at > 1_000 && u128::from(at) <= now, "{at}");
}
