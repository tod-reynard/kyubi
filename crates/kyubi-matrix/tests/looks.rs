// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The looks for messages that waited before a session started
//! (`account/look.rs`, D434), against a mock homeserver: which rooms are
//! asked about, what is told of, where a look ends, and that nothing of it
//! is a new notification. What the core decides of each has its own tests
//! and proofs; these check what the shell hands it and does with the
//! answers.

use std::collections::HashMap;
use std::time::Duration;

use kyubi_core::notify::ListState;
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::look::{LookEnd, LookEvent, LookFurther};
use kyubi_matrix::account::notify::{NotifyFacts, ProfileIds, ReadPart, ThreadsActive};
use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
use kyubi_matrix::account::rows::RoomKey;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent, AnyTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedEventId, RoomId, event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::RoomMessagesResponseTemplate;
use matrix_sdk::test_utils::wiremock::ResponseTemplate;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::mock_server::Server;
use crate::notify::facts;

const SENDER: &str = "@carol:hs.test";
/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";

fn garden() -> &'static RoomId {
    room_id!("!garden:hs.test")
}

fn kitchen() -> &'static RoomId {
    room_id!("!kitchen:hs.test")
}

fn raw(value: Value) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(value).expect("a raw event")
}

/// Message `name` of `sender`, sent at `at`.
fn sent(name: &str, sender: &str, at: u64) -> Raw<AnySyncTimelineEvent> {
    raw(json!({
        "type": "m.room.message",
        "event_id": format!("${name}:hs.test"),
        "sender": sender,
        "origin_server_ts": at,
        "content": { "msgtype": "m.text", "body": name },
    }))
}

fn said(name: &str, at: u64) -> Raw<AnySyncTimelineEvent> {
    sent(name, SENDER, at)
}

/// A reply in the thread of `root`.
fn reply(name: &str, root: &str, at: u64) -> Raw<AnySyncTimelineEvent> {
    raw(json!({
        "type": "m.room.message",
        "event_id": format!("${name}:hs.test"),
        "sender": SENDER,
        "origin_server_ts": at,
        "content": {
            "msgtype": "m.text",
            "body": name,
            "m.relates_to": { "rel_type": "m.thread", "event_id": format!("${root}:hs.test") },
        },
    }))
}

/// Where the first sync says that older events of `room` are.
fn before(room: &RoomId) -> String {
    format!("before-{}", room.strip_sigil())
}

/// `room` as the first sync brings it: its newest event alone, with more
/// before it, and the homeserver's counts.
fn opened(
    room: &RoomId,
    newest: Raw<AnySyncTimelineEvent>,
    counted: u64,
    mentions: u64,
) -> JoinedRoomBuilder {
    let member: Raw<AnySyncStateEvent> = serde_json::from_value(json!({
        "type": "m.room.member",
        "state_key": OWN,
        "event_id": "$me:hs.test",
        "sender": OWN,
        "origin_server_ts": 0,
        "content": { "membership": "join", "displayname": "Me" },
    }))
    .expect("a raw state event");
    JoinedRoomBuilder::new(room)
        .add_state_event(member)
        .add_timeline_event(newest)
        .set_timeline_limited()
        .set_timeline_prev_batch(before(room))
        .set_unread_notifications_count(json!({
            "notification_count": counted,
            "highlight_count": mentions,
        }))
}

/// `message`, which mentions the account.
fn to_me(message: &Raw<AnySyncTimelineEvent>) -> Raw<AnySyncTimelineEvent> {
    let mut event = message.deserialize_as::<Value>().expect("JSON");
    event["content"]["m.mentions"] = json!({ "user_ids": [OWN] });
    raw(event)
}

/// The settings where every room is at `level`.
fn settings_at(level: &'static str) -> RoomSettingsLookups {
    let values = HashMap::from([
        ("notifications.messages.enabled", json!(true)),
        ("notifications.messages.level", json!(level)),
        ("notifications.details.show_encrypted_text", json!(true)),
        ("notifications.details.show_room", json!(false)),
        ("notifications.details.content", json!("full")),
        ("notifications.details.images", json!(true)),
        ("notifications.details.show_account", json!(true)),
        ("notifications.messages.from_own_accounts", json!(false)),
        ("notifications.quiet.hours", json!(false)),
        ("notifications.quiet.from", json!("22:00")),
        ("notifications.quiet.to", json!("08:00")),
        ("notifications.quiet.days", json!(["monday"])),
        ("notifications.quiet.whole_days", json!([])),
        ("notifications.messages.direct_level", json!("same")),
    ]);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let RoomRequest::Rooms(lookup) = request {
                let level = RoomsOwn {
                    value: json!(level),
                    own: false,
                    locked: false,
                    certain: true,
                };
                let _answered = lookup.reply.send(vec![Some(level); lookup.rooms.len()]);
            } else if let Some(lookup) = request.into_lookup() {
                let answer = lookup.keys.iter();
                let answer = answer.map(|key| values.get(key.as_str()).cloned());
                let _answered = lookup.reply.send(answer.collect());
            }
        }
    });
    route
}

/// The homeserver's answer with older events, the newest first; without
/// `end` the room starts there.
fn older(
    events: Vec<Raw<AnySyncTimelineEvent>>,
    end: Option<&str>,
) -> RoomMessagesResponseTemplate {
    let events: Vec<Raw<AnyTimelineEvent>> = events.into_iter().map(Raw::cast_unchecked).collect();
    let page = RoomMessagesResponseTemplate::default().events(events);
    match end {
        Some(end) => page.end_token(end),
        None => page,
    }
}

/// The account's own receipts, each for a message by its name and a part of
/// the room. In one event, as a homeserver sends them.
fn receipts<const N: usize>(
    room: JoinedRoomBuilder,
    read: [(&str, ReceiptThread); N],
) -> JoinedRoomBuilder {
    let own = user_id!("@example:localhost");
    let factory = EventFactory::new();
    let mut receipts = factory.read_receipts();
    for (name, thread) in read {
        let event: OwnedEventId = format!("${name}:hs.test").try_into().expect("an event ID");
        receipts = receipts.add(&event, own, ReceiptType::ReadPrivate, thread);
    }
    room.add_receipt(receipts.into_event())
}

/// An account whose notification task runs, before its first sync.
struct Account {
    client: Client,
    ids: ProfileIds,
    states: mpsc::UnboundedSender<ListState>,
    further: mpsc::UnboundedSender<LookFurther>,
    heard: mpsc::UnboundedReceiver<AccountEvent>,
}

/// What the looks of an account told until none was left.
#[derive(Debug, Default)]
struct Told {
    /// The messages that wait, in order.
    unread: Vec<NotifyFacts>,
    /// The rooms looked through, and where older ones may wait.
    looked: Vec<(RoomKey, Option<u64>)>,
    /// How many messages of the account's somebody else had deleted.
    deleted: usize,
}

impl Told {
    fn texts(&self) -> Vec<&str> {
        self.unread
            .iter()
            .map(|facts| facts.body.as_str())
            .collect()
    }

    fn further(&self) -> Vec<Option<u64>> {
        self.looked.iter().map(|(_, further)| *further).collect()
    }
}

impl Account {
    /// One whose rooms are at "All messages".
    async fn new(server: &Server) -> Self {
        Self::at(server, "all").await
    }

    async fn at(server: &Server, level: &'static str) -> Self {
        server.mock_room_state_encryption().plain().mount().await;
        let ids = ProfileIds::default();
        let (further, asked) = mpsc::unbounded_channel();
        let (states, mut listed) = mpsc::unbounded_channel();
        let threads = ThreadsActive::default();
        threads.set(true);
        let stream = futures_util::stream::poll_fn(move |cx| listed.poll_recv(cx));
        let route = Some(settings_at(level));
        facts::ask_next_account_through(asked);
        let (client, heard) =
            facts::account_from(server, &ids, route, stream, Some(0), threads).await;
        Self {
            client,
            ids,
            states,
            further,
            heard,
        }
    }

    /// One sync that brings `room`, which is not encrypted.
    async fn sync(&self, server: &Server, room: JoinedRoomBuilder) {
        let room = server.sync_room(&self.client, room).await;
        let known = room.latest_encryption_state().await;
        assert!(!known.expect("the homeserver says").is_encrypted());
    }

    /// The push rules of a homeserver that knows no thread subscriptions,
    /// with `keywords`: every message notifies, and a mention highlights.
    async fn rules(&self, server: &Server, keywords: &Value) {
        let rules = json!({
            "type": "m.push_rules",
            "content": { "global": {
                "override": [{
                    "rule_id": ".m.rule.is_user_mention",
                    "default": true,
                    "enabled": true,
                    "conditions": [{
                        "kind": "event_property_contains",
                        "key": "content.m\\.mentions.user_ids",
                        "value": OWN,
                    }],
                    "actions": ["notify", { "set_tweak": "highlight" }],
                }],
                "content": keywords,
                "underride": [{
                    "rule_id": ".m.rule.message",
                    "default": true,
                    "enabled": true,
                    "conditions": [{
                        "kind": "event_match", "key": "type", "pattern": "m.room.message",
                    }],
                    "actions": ["notify"],
                }],
            } },
        });
        server
            .mock_sync()
            .ok_and_run(&self.client, |builder| {
                builder.add_custom_global_account_data(rules);
            })
            .await;
    }

    /// The user wants older messages of the room, and waits for the end of the
    /// look.
    fn look_further(&self, room: RoomKey) -> oneshot::Receiver<LookEnd> {
        let (done, end) = oneshot::channel();
        let ask = LookFurther {
            room,
            done: Some(done),
        };
        self.further.send(ask).expect("the task listens");
        end
    }

    /// The session's first sync is through.
    fn started(&self) {
        for state in [ListState::SettingUp, ListState::Running] {
            self.states.send(state).expect("the task listens");
        }
    }

    /// What the looks told until none was left. Nothing before the start is
    /// a notification.
    async fn told(&mut self) -> Told {
        let mut told = Told::default();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(20), self.heard.recv()).await;
            match event.expect("the looks end").expect("the task runs") {
                AccountEvent::Unread(facts) => told.unread.push(*facts),
                AccountEvent::Looks(LookEvent::Looked { room, further }) => {
                    told.looked.push((room, further));
                }
                AccountEvent::Looks(LookEvent::Waiting(0)) => return told,
                AccountEvent::DeletedByOthers(list) => told.deleted = list.len(),
                AccountEvent::Notification(facts) => {
                    assert_eq!(facts.body, "", "a notification of what waited");
                }
                _ => {}
            }
        }
    }
}

/// D1081: a deletion among what waited is told, though the homeserver's copy
/// of the message is empty by then.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_before_the_start_is_told() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let deletion = json!({
        "type": "m.room.redaction",
        "event_id": "$deletion:hs.test",
        "sender": SENDER,
        "origin_server_ts": 4_000,
        "redacts": "$mine:hs.test",
        "content": { "redacts": "$mine:hs.test" },
    });
    let mut mine = sent("mine", OWN, 3_000)
        .deserialize_as::<Value>()
        .expect("JSON");
    mine["content"] = json!({});
    mine["unsigned"] = json!({ "redacted_because": deletion.clone() });
    server
        .mock_room_messages()
        .ok(older(vec![raw(deletion), raw(mine)], None))
        .mount()
        .await;
    let newest = opened(garden(), said("newest", 9_000), 2, 0);
    account.sync(&server, newest).await;
    account.started();
    let mut told = account.told().await;
    // The list has a task of its own, which may tell of it later.
    if told.deleted == 0 {
        let event = tokio::time::timeout(Duration::from_secs(20), account.heard.recv()).await;
        match event.expect("it is told").expect("the task runs") {
            AccountEvent::DeletedByOthers(list) => told.deleted = list.len(),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!((told.texts(), told.deleted), (vec!["newest"], 1));
}

/// What waits behind a room's newest event is found by one request and told
/// after it, the oldest first; the look ends once it found as many as the homeserver
/// counted. A room it counts nothing for is asked nothing, and a room with a
/// mention goes first.
#[tokio::test(flavor = "multi_thread")]
async fn it_finds_what_the_homeserver_counted() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    for (room, events) in [
        (garden(), vec![said("second", 5_000), said("first", 4_000)]),
        (kitchen(), vec![to_me(&said("for you", 3_000))]),
    ] {
        server
            .mock_room_messages()
            .match_from(&before(room))
            .match_limit(30)
            .ok(older(events, Some("more")))
            .expect(1)
            .mount()
            .await;
    }
    let quiet = room_id!("!quiet:hs.test");
    for room in [
        opened(garden(), said("third", 9_000), 3, 0),
        opened(kitchen(), said("beside it", 8_000), 2, 1),
        opened(quiet, said("nothing", 7_000), 0, 0),
    ] {
        account.sync(&server, room).await;
    }
    account.started();
    let told = account.told().await;
    assert_eq!(
        told.texts(),
        ["beside it", "for you", "third", "first", "second"]
    );
    assert_eq!(told.further(), [None, None]);
    let marked: Vec<bool> = told.unread.iter().map(|f| f.push_highlight).collect();
    assert_eq!(marked, [false, true, false, false, false]);
    assert_eq!(
        told.unread[1].event,
        account.ids.event(kitchen(), event_id!("$for you:hs.test"))
    );
    // What the navigator marks the room with counts what was found too.
    let kitchen = account.client.get_room(kitchen()).expect("the room");
    let counted = async {
        while kitchen.num_unread_mentions() != 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let counted = tokio::time::timeout(Duration::from_secs(5), counted).await;
    assert!(counted.is_ok(), "{}", kitchen.num_unread_mentions());
}

/// Where the homeserver counts nothing in any room, its counts say nothing:
/// a look ends at the account's receipt, or at what it sent itself, and a
/// room whose newest event the account sent is not asked about. A change of
/// its own profile reads nothing.
#[tokio::test(flavor = "multi_thread")]
async fn without_counts_it_ends_where_the_account_read() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let renamed = raw(json!({
        "type": "m.room.member",
        "state_key": OWN,
        "event_id": "$renamed:hs.test",
        "sender": OWN,
        "origin_server_ts": 4_500,
        "content": { "membership": "join", "displayname": "Me too" },
        "unsigned": { "prev_content": { "membership": "join", "displayname": "Me" } },
    }));
    let first = vec![
        renamed,
        said("found", 4_000),
        said("read", 3_000),
        said("old", 2_000),
    ];
    let second = vec![
        said("after", 4_000),
        sent("mine", OWN, 3_000),
        said("before", 2_000),
    ];
    for (room, events) in [(garden(), first), (kitchen(), second)] {
        server
            .mock_room_messages()
            .match_from(&before(room))
            .ok(older(events, Some("more")))
            .expect(1)
            .mount()
            .await;
    }
    let answered = room_id!("!answered:hs.test");
    let read = opened(garden(), said("newest", 9_000), 0, 0);
    for room in [
        receipts(read, [("read", ReceiptThread::Main)]),
        opened(kitchen(), said("later", 8_000), 0, 0),
        opened(answered, sent("answer", OWN, 7_000), 0, 0),
    ] {
        account.sync(&server, room).await;
    }
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["newest", "found", "later", "after"]);
    assert_eq!(told.further(), [None, None]);
}

/// What was said before the account joined does not wait for it, nor does
/// the invitation it came by.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_ends_where_the_account_joined() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let member = |id: &str, sender: &str, membership: &str, before: Value, at: u64| {
        raw(json!({
            "type": "m.room.member",
            "state_key": OWN,
            "event_id": id,
            "sender": sender,
            "origin_server_ts": at,
            "content": { "membership": membership, "displayname": "Me" },
            "unsigned": before,
        }))
    };
    let invited = json!({ "prev_content": { "membership": "invite" } });
    let events = vec![
        said("since", 5_000),
        member("$joined:hs.test", OWN, "join", invited, 4_000),
        member("$invited:hs.test", SENDER, "invite", json!({}), 3_000),
        said("before", 2_000),
    ];
    server
        .mock_room_messages()
        .ok(older(events, Some("more")))
        .expect(1)
        .mount()
        .await;
    let room = opened(garden(), said("newest", 9_000), 0, 0);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["newest", "since"]);
    assert_eq!(told.further(), [None]);
}

/// A receipt for the main timeline does not read a reply in a thread, and
/// one for its thread does.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_waits_until_its_own_thread_is_read() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let events = vec![
        to_me(&reply("waits", "one", 6_000)),
        to_me(&reply("read there", "two", 5_000)),
        said("two", 2_000),
        said("one", 1_000),
    ];
    server
        .mock_room_messages()
        .ok(older(events, None))
        .expect(1)
        .mount()
        .await;
    let room = opened(garden(), said("newest", 9_000), 1, 0);
    let two = ReceiptThread::Thread(event_id!("$two:hs.test").to_owned());
    let read = [("newest", ReceiptThread::Main), ("read there", two)];
    account.sync(&server, receipts(room, read)).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["waits"]);
    let root = account.ids.event(garden(), event_id!("$one:hs.test"));
    assert_eq!(told.unread[0].root, Some(root));
}

/// After three requests the look stops and says where; the user has it go
/// on from there, and at the room's start nothing is left.
#[tokio::test(flavor = "multi_thread")]
async fn it_stops_after_three_requests_until_the_user_asks() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let newest = before(garden());
    for (from, name, at, end) in [
        (newest.as_str(), "d", 5_000, Some("p2")),
        ("p2", "c", 4_000, Some("p3")),
        ("p3", "b", 3_000, Some("p4")),
        ("p4", "a", 2_000, None),
    ] {
        server
            .mock_room_messages()
            .match_from(from)
            .ok(older(vec![said(name, at)], end))
            .expect(1)
            .mount()
            .await;
    }
    let room = opened(garden(), said("e", 9_000), 40, 0);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["e", "d", "c", "b"]);
    assert_eq!(told.further(), [Some(3_000)]);

    let (key, _) = told.looked[0];
    let end = account.look_further(key);
    let told = account.told().await;
    assert_eq!(told.texts(), ["a"]);
    assert_eq!(told.looked, [(key, None)]);
    let end = end.await.expect("an answer");
    assert!(!end.further && !end.failed, "{end:?}");
}

/// Once nobody waits for a look that the user asked for, it asks for nothing
/// more, and can be gone on with from where it stopped. One that was called
/// off before the account took it up asks for nothing at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_is_called_off_asks_no_further() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let newest = before(garden());
    for (from, name, at, end) in [
        (newest.as_str(), "f", 7_000, "p2"),
        ("p2", "e", 6_000, "p3"),
        ("p3", "d", 5_000, "p4"),
    ] {
        server
            .mock_room_messages()
            .match_from(from)
            .ok(older(vec![said(name, at)], Some(end)))
            .expect(1)
            .mount()
            .await;
    }
    let slow = json!({ "start": "p4", "end": "p5", "chunk": [said("c", 4_000)] });
    server
        .mock_room_messages()
        .match_from("p4")
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(slow)
                .set_delay(Duration::from_millis(600)),
        )
        .expect(1)
        .mount()
        .await;
    let room = opened(garden(), said("g", 9_000), 40, 0);
    account.sync(&server, room).await;
    account.started();
    let (key, further) = account.told().await.looked[0];
    assert_eq!(further, Some(5_000));

    drop(account.look_further(key));
    let told = account.told().await;
    assert!(told.unread.is_empty() && told.looked.is_empty());
    // The mock server knows no request from "p5".
    let end = account.look_further(key);
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(end);
    let told = account.told().await;
    let got = (told.texts(), told.looked.as_slice());
    let want = [(key, Some(4_000))];
    assert_eq!(got, (vec!["c"], want.as_slice()), "the request ends");
}

/// The homeserver's count is of the time before the look. Where the user
/// reads the room meanwhile, the look does not go on to find what they read,
/// and nothing older is offered.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_ends_once_the_user_reads_the_room() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let newest = before(garden());
    for (from, name, at, end) in [
        (newest.as_str(), "d", 5_000, "p2"),
        ("p2", "c", 4_000, "p3"),
        ("p3", "b", 3_000, "p4"),
    ] {
        server
            .mock_room_messages()
            .match_from(from)
            .ok(older(vec![said(name, at)], Some(end)))
            .expect(1)
            .mount()
            .await;
    }
    let room = opened(garden(), said("e", 9_000), 40, 0);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    let (key, further) = told.looked[0];
    assert_eq!(further, Some(3_000));

    let read = receipts(
        JoinedRoomBuilder::new(garden()),
        [("e", ReceiptThread::Main)],
    );
    account.sync(&server, read).await;
    // The mock server knows no request from "p4".
    let end = account.look_further(key);
    let told = account.told().await;
    assert_eq!(told.texts(), Vec::<&str>::new());
    assert_eq!(told.looked, [(key, None)]);
    let end = end.await.expect("an answer");
    assert!(!end.further && !end.failed, "{end:?}");
}

/// Older events that an open timeline loaded are gone over like those the
/// look asked for: both load into the room's one event cache.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_timeline_loaded_meanwhile_is_not_passed_over() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let newest = before(garden());
    for (from, name, at, end) in [
        (newest.as_str(), "e", 6_000, Some("p2")),
        ("p2", "d", 5_000, Some("p3")),
        ("p3", "c", 4_000, Some("p4")),
        ("p4", "b", 3_000, Some("p5")),
        ("p5", "a", 2_000, None),
    ] {
        server
            .mock_room_messages()
            .match_from(from)
            .ok(older(vec![said(name, at)], end))
            .expect(1)
            .mount()
            .await;
    }
    let room = opened(garden(), said("f", 9_000), 40, 0);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["f", "e", "d", "c"]);

    let caches = account.client.event_cache().expect("an event cache");
    let (cache, _keep) = caches.room(garden()).await.expect("the room's");
    let page = cache.pagination().run_backwards_once(30).await;
    assert_eq!(page.expect("a page").events.len(), 1);
    let (key, _) = told.looked[0];
    let end = account.look_further(key);
    let told = account.told().await;
    assert_eq!(told.texts(), ["a", "b"]);
    assert_eq!(told.looked, [(key, None)]);
    let end = end.await.expect("an answer");
    assert!(!end.further && !end.failed, "{end:?}");
}

/// A look that waits its turn goes by what was so when its room was chosen:
/// a message that came since is none of those the homeserver counted, and a
/// receipt that came since ends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_waited_its_turn_is_not_misled() {
    for read_meanwhile in [false, true] {
        let server = Server::new().await;
        let mut account = Account::new(&server).await;
        let for_you = to_me(&said("for you", 3_000));
        let slow = json!({ "start": before(kitchen()), "chunk": [for_you] });
        server
            .mock_room_messages()
            .match_from(&before(kitchen()))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(slow)
                    .set_delay(Duration::from_secs(1)),
            )
            .expect(1)
            .mount()
            .await;
        server
            .mock_room_messages()
            .match_from(&before(garden()))
            .ok(older(vec![said("waits", 4_000)], Some("more")))
            .expect(u64::from(!read_meanwhile))
            .mount()
            .await;
        let topic = raw(json!({
            "type": "m.room.topic",
            "state_key": "",
            "event_id": "$topic:hs.test",
            "sender": SENDER,
            "origin_server_ts": 8_000,
            "content": { "topic": "Tulips" },
        }));
        account
            .sync(&server, opened(kitchen(), said("beside it", 9_000), 2, 1))
            .await;
        account.sync(&server, opened(garden(), topic, 1, 0)).await;
        account.started();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let room = JoinedRoomBuilder::new(garden());
        let room = if read_meanwhile {
            receipts(room, [("topic", ReceiptThread::Main)])
        } else {
            room.add_timeline_event(raw(json!({
                "type": "m.room.message",
                "event_id": "$since:hs.test",
                "sender": SENDER,
                "origin_server_ts": 9_500,
                "content": { "msgtype": "m.text", "body": "" },
            })))
        };
        account.sync(&server, room).await;
        let told = account.told().await;
        let texts = told.texts();
        assert_eq!(texts.contains(&"waits"), !read_meanwhile, "{texts:?}");
        assert_eq!(told.further(), [None, None]);
    }
}

/// A vote stands in the thread of its poll, and a reaction taken back says
/// nothing of where it stood: neither reads what is outside threads.
#[tokio::test(flavor = "multi_thread")]
async fn a_vote_in_a_thread_reads_nothing_outside_it() {
    let of_own = |id: &str, kind: &str, at: u64, content: Value| {
        raw(json!({
            "type": kind, "event_id": id, "sender": OWN, "origin_server_ts": at, "content": content,
        }))
    };
    let vote = json!({
        "m.relates_to": { "rel_type": "m.reference", "event_id": "$poll:hs.test" },
        "org.matrix.msc3381.poll.response": { "answers": ["yes"] },
    });
    for last in [
        of_own(
            "$vote:hs.test",
            "org.matrix.msc3381.poll.response",
            9_000,
            vote,
        ),
        of_own("$gone:hs.test", "m.reaction", 9_000, json!({})),
    ] {
        let server = Server::new().await;
        let mut account = Account::new(&server).await;
        let events = vec![reply("poll", "root", 5_000), said("root", 4_000)];
        server
            .mock_room_messages()
            .ok(older(events, None))
            .expect(1)
            .mount()
            .await;
        account.sync(&server, opened(garden(), last, 0, 0)).await;
        account.started();
        let told = account.told().await;
        assert!(told.texts().contains(&"root"), "{:?}", told.texts());
    }
}

/// A request that fails ends the look, keeps what was found and offers to
/// go on.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_request_ends_the_look() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    let refusal = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
    server
        .mock_room_messages()
        .respond_with_code_and_json(403, refusal)
        .expect(1)
        .mount()
        .await;
    let room = opened(garden(), said("newest", 9_000), 2, 0);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["newest"]);
    assert_eq!(told.further(), [Some(9_000)]);
}

/// A muted room is not asked about, but older messages may wait there; what
/// arrives during the looks is heard once, as a notification.
#[tokio::test(flavor = "multi_thread")]
async fn a_muted_room_is_only_remembered() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    server
        .mock_room_messages()
        .ok(older(vec![said("hidden", 1_000)], None))
        .never()
        .mount()
        .await;
    let muted = json!({
        "type": "m.push_rules",
        "content": { "global": { "override": [{
            "rule_id": garden(),
            "default": false,
            "enabled": true,
            "conditions": [{
                "kind": "event_match", "key": "room_id", "pattern": garden(),
            }],
            "actions": [],
        }] } },
    });
    server
        .mock_sync()
        .ok_and_run(&account.client, |builder| {
            builder.add_custom_global_account_data(muted);
            builder.add_joined_room(opened(garden(), said("newest", 9_000), 5, 0));
        })
        .await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), Vec::<&str>::new());
    assert_eq!(told.further(), [Some(9_000)]);
}

/// At "Mentions and keywords" the homeserver's count of every message says
/// nothing of what notifies: a busy room without a mention is not asked
/// about, and a look for one ends once it is found.
#[tokio::test(flavor = "multi_thread")]
async fn at_mentions_only_mentions_are_looked_for() {
    let server = Server::new().await;
    let mut account = Account::at(&server, "mentions").await;
    account.rules(&server, &json!([])).await;
    server
        .mock_room_messages()
        .match_from(&before(garden()))
        .ok(older(vec![said("ordinary", 1_000)], None))
        .never()
        .mount()
        .await;
    let events = vec![
        said("beside it", 5_000),
        to_me(&said("for you", 4_000)),
        said("before it", 3_000),
    ];
    server
        .mock_room_messages()
        .match_from(&before(kitchen()))
        .ok(older(events, Some("more")))
        .expect(1)
        .mount()
        .await;
    for room in [
        opened(garden(), said("busy", 9_000), 40, 0),
        opened(kitchen(), said("newest", 8_000), 30, 1),
    ] {
        account.sync(&server, room).await;
    }
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["for you"]);
    assert_eq!(told.further(), [None]);
}

/// A keyword whose rule does not highlight is no mention to the homeserver,
/// so a room it counts more in than mentions is looked through, back to the
/// account's receipt.
#[tokio::test(flavor = "multi_thread")]
async fn a_keyword_is_looked_for_at_mentions() {
    let server = Server::new().await;
    let mut account = Account::at(&server, "mentions").await;
    let events = vec![
        said("the tulips are out", 5_000),
        said("read", 3_000),
        said("tulips, long ago", 2_000),
    ];
    server
        .mock_room_messages()
        .ok(older(events, Some("more")))
        .expect(1)
        .mount()
        .await;
    let keyword = json!({
        "rule_id": "tulips",
        "default": false,
        "enabled": true,
        "pattern": "tulips",
        "actions": ["notify"],
    });
    account.rules(&server, &json!([keyword])).await;
    let room = opened(garden(), said("newest", 9_000), 7, 0);
    let room = receipts(room, [("read", ReceiptThread::Main)]);
    account.sync(&server, room).await;
    account.started();
    let told = account.told().await;
    assert_eq!(told.texts(), ["the tulips are out"]);
    assert_eq!(told.further(), [None]);
}

/// What the account sent, from here or another device, reads the part of
/// the room it stands in, also a reaction to a reply in a thread; what
/// arrives read already says so.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_account_sends_reads_its_part_of_the_room() {
    let server = Server::new().await;
    let mut account = Account::new(&server).await;
    account.started();
    assert_eq!(account.told().await.looked, []);
    let reaction = raw(json!({
        "type": "m.reaction",
        "event_id": "$reaction:hs.test",
        "sender": OWN,
        "origin_server_ts": 4_000,
        "content": { "m.relates_to": {
            "rel_type": "m.annotation", "event_id": "$reply:hs.test", "key": "+1",
        } },
    }));
    let room = opened(garden(), said("root", 1_000), 0, 0)
        .add_timeline_event(reply("reply", "root", 2_000))
        .add_timeline_event(reaction)
        .add_timeline_event(sent("mine", OWN, 5_000));
    account.sync(&server, room).await;
    let mut parts = Vec::new();
    let mut read = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_secs(4), account.heard.recv()).await
    {
        match event {
            AccountEvent::ReadUpTo { part, at, .. } => parts.push((part, at)),
            AccountEvent::Notification(facts) => read.push((facts.body, facts.read)),
            _ => {}
        }
    }
    let root = account.ids.event(garden(), event_id!("$root:hs.test"));
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts.contains(&(ReadPart::Main, 5_000)), "{parts:?}");
    assert!(
        parts.contains(&(ReadPart::Thread(root), 4_000)),
        "{parts:?}"
    );
    assert_eq!(
        read,
        [("root".to_owned(), true), ("reply".to_owned(), true)]
    );
}
