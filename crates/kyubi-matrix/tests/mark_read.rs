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
use kyubi_matrix::account::unread::SentReceipts;
use matrix_sdk::ThreadingSupport;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, room_id};
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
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

/// A settings route that answers each lookup's keys with `value`.
fn route(
    value: impl Fn(&str, bool) -> Option<Value> + Send + 'static,
) -> (String, RoomSettingsLookups) {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let of = |key: &String| value(key, lookup.facts.thread);
                let answer = lookup.keys.iter().map(of).collect();
                let _answered = lookup.reply.send(answer);
            }
        }
    });
    ("account".to_owned(), route)
}

/// A route under which receipts are sent as `how` says, in rooms that are
/// not read-only.
pub(crate) fn receipts_sent(how: &'static str) -> (String, RoomSettingsLookups) {
    route(move |key, _| {
        Some(if key == READ_ONLY {
            json!(false)
        } else {
            json!(how)
        })
    })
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
            news: None,
            sent: SentReceipts::default(),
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
/// where the setting says so (SA-9).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_and_its_threads_are_marked_read_room_after_room() {
    let world = world(Some(receipts_sent("private"))).await;
    world
        .server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    let answers = world.mark_both().await;
    // A room opened before the homeserver returns them goes by them (B1002).
    for room in world.rooms {
        assert!(world.reader.sent.of(room).is_some());
    }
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
    let mut world = world(Some(receipts_sent("private"))).await;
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

/// `privacy.receipts.send` makes them public, but a thread's stays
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
        let world = world(Some(route(move |key, thread| match key {
            READ_ONLY => read_only.clone(),
            _ if threads_too || !thread => Some(json!("public")),
            _ => Some(json!("private")),
        })))
        .await;
        for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
            world.server.mock_send_receipt(kind).ok().mount().await;
        }
        let answers = world.mark_both().await;
        assert!(answers.iter().all(|marked| marked.read.is_some()));
        let sent = world.receipts().await;
        assert_eq!(sent.len(), 3);
        for (what, thread) in sent {
            let apart = thread.is_some_and(|thread| thread != "main");
            let public = !held && (threads_too || !apart);
            assert_eq!(what.starts_with("m.read/"), public, "{what}");
        }
    }
}

/// With `none` a room is marked read without a request: each room is answered
/// as it is with receipts, and counts nothing any more (D522).
#[tokio::test(flavor = "multi_thread")]
async fn without_receipts_the_rooms_are_read_here() {
    let told = world(Some(receipts_sent("private"))).await;
    let mock = told.server.mock_send_receipt(ReceiptType::ReadPrivate);
    mock.ok().mount().await;
    let as_with_receipts = told.mark_both().await;

    let kept = world(Some(receipts_sent("none"))).await;
    for id in [first(), second()] {
        let marked = EventFactory::new().marked_unread(true);
        let joined = JoinedRoomBuilder::new(id).add_account_data(marked);
        kept.server.sync_room(&kept.reader.client, joined).await;
    }
    let rooms = [first(), second()].map(|id| kept.reader.client.get_room(id).expect("joined"));
    assert!(rooms.iter().all(|room| room.num_unread_messages() > 0));
    assert_eq!(kept.mark_both().await, as_with_receipts);
    assert!(rooms.iter().all(|room| room.num_unread_messages() == 0));
    let requests = kept.server.server().received_requests().await;
    for request in requests.unwrap_or_default() {
        let path = request.url.path();
        let about = ["/receipt/", "/read_markers", "marked_unread"];
        assert!(!about.iter().any(|about| path.contains(about)), "{path}");
    }
}

/// A receipt without a thread covers a room's threads too. Where these send
/// none, the room's is for what is outside them and tells nothing of them,
/// and takes the unread flag back all the same; where the room alone sends
/// none, only the thread's goes out (D522).
#[tokio::test(flavor = "multi_thread")]
async fn a_rooms_receipt_tells_nothing_of_threads_that_send_none() {
    for in_threads in [false, true] {
        let world = world(Some(route(move |key, thread| {
            Some(match key {
                READ_ONLY => json!(false),
                _ if thread == in_threads => json!("private"),
                _ => json!("none"),
            })
        })))
        .await;
        let mock = world.server.mock_send_receipt(ReceiptType::ReadPrivate);
        mock.ok().mount().await;
        let account_data = Mock::given(path_regex("/account_data/.*marked_unread$"));
        let taken_back =
            account_data.respond_with(ResponseTemplate::new(200).set_body_json(json!({})));
        taken_back.mount(world.server.server()).await;
        let marked = EventFactory::new().marked_unread(true);
        let joined = JoinedRoomBuilder::new(first()).add_account_data(marked);
        world.server.sync_room(&world.reader.client, joined).await;

        let answers = world.mark_both().await;
        assert!(answers.iter().all(|marked| marked.read.is_some()));
        let named = |thread: &str, event: &str| {
            let what = format!("m.read.private/{event}:hs.test");
            (what, Some(thread.to_owned()))
        };
        let expected = if in_threads {
            vec![named("$root:hs.test", "$reply-2")]
        } else {
            vec![named("main", "$last"), named("main", "$only")]
        };
        assert_eq!(world.receipts().await, expected);
        let requests = world.server.server().received_requests().await;
        let mut requests = requests.unwrap_or_default().into_iter();
        let flag = requests.any(|request| request.url.path().contains("marked_unread"));
        assert_eq!(flag, !in_threads);
    }
}

/// Where only replies are held, no receipt for the room can name one without
/// telling of the thread, so the room's is kept here (D522).
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_is_not_named_for_a_room_whose_threads_send_none() {
    let world = world(Some(route(|key, thread| {
        Some(match key {
            READ_ONLY => json!(false),
            _ if thread => json!("none"),
            _ => json!("private"),
        })
    })))
    .await;
    let mock = world.server.mock_send_receipt(ReceiptType::ReadPrivate);
    mock.ok().mount().await;
    let third = room_id!("!third:hs.test");
    let reply = message("$lone:hs.test", Some("$gone:hs.test"));
    let joined = JoinedRoomBuilder::new(third).add_timeline_event(reply);
    world.server.sync_room(&world.reader.client, joined).await;
    world.holds(third, 1).await;
    let (done, mut answers) = mpsc::unbounded_channel();
    let room = world.reader.keys.room(third);
    let read = ReadRoom {
        room,
        threads: Vec::new(),
    };
    let command = MarkRead {
        rooms: vec![read],
        turn: None,
        done,
    };
    world.reader.run(command).await;
    let answer = answers.recv().await.expect("an answer");
    assert!(answer.read.is_some());
    assert_eq!(world.receipts().await, []);
}

/// A receipt the server refuses ends the run: the rooms after it are
/// answered as not marked, and nothing is sent for them.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_ends_the_run() {
    let world = world(Some(receipts_sent("private"))).await;
    // No receipt endpoint is mounted, so the server answers 404.
    let answers = world.mark_both().await;
    assert_eq!(answers, world.none_marked());
    for room in world.rooms {
        assert_eq!(world.reader.sent.of(room), None);
    }
    let sent = world.receipts().await;
    assert!(sent.iter().all(|(what, _)| what.contains("$last")));
}

/// A run waits for its turn, and then names what was the newest event when
/// it was asked for: a message that arrived meanwhile stays unread. One
/// whose turn never comes sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_arrives_before_the_turn_stays_unread() {
    let world = world(Some(receipts_sent("private"))).await;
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
    let world = world(Some(receipts_sent("private"))).await;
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
