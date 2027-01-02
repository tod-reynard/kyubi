// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Timed mutes and the facts behind "Does this notify?" in the account
//! actor (`super::quiet`, D340 to D342), over matrix-sdk's mock server: the
//! mutes are kept sealed and survive a restart, and a message's push rule
//! and a room's push mode come out of rule sets that ruma and matrix-sdk
//! evaluate themselves, without a request.

use std::sync::Arc;

use kyubi_core::quiet::{Mute, PushRule, RoomPush};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::levels::Levels;
use kyubi_matrix::account::notify::{ProfileIds, ThreadsActive};
use kyubi_matrix::account::quiet::{Mutes, Parts, Quiet, wall_clock};
use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
use kyubi_matrix::account::rows::{Keys, RoomKey, row};
use kyubi_matrix::storage::{AcctId, FileStore, StoreKey};
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, RoomId, event_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, Room};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::RoomExt as _;
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";
const SENDER: &str = "@carol:hs.test";

fn room() -> &'static RoomId {
    room_id!("!quiet:hs.test")
}

fn other_room() -> &'static RoomId {
    room_id!("!other:hs.test")
}

fn store_key() -> Arc<StoreKey> {
    let dir = std::env::temp_dir().join(format!("kyubi-quiet-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = StoreKey::create(&store, AcctId::new_random()).expect("a store key");
    let _removed = std::fs::remove_dir_all(dir);
    Arc::new(key)
}

type Told = mpsc::UnboundedReceiver<AccountEvent>;

async fn start(client: &Client, keys: &Keys, key: &Arc<StoreKey>) -> (Quiet, Told) {
    start_with(client, keys, key, None).await
}

/// [`start`], with a settings route for the levels.
async fn start_with(
    client: &Client,
    keys: &Keys,
    key: &Arc<StoreKey>,
    route: Option<RoomSettingsLookups>,
) -> (Quiet, Told) {
    let (events, told) = mpsc::unbounded_channel();
    let acct = AcctId::new_random();
    let quiet = Quiet::start(Parts {
        client: client.clone(),
        acct,
        keys: keys.clone(),
        ids: Some(ProfileIds::default()),
        lookups: None,
        levels: Levels::new(client.clone(), acct, route),
        threads: ThreadsActive::default(),
        events,
        key: Arc::clone(key),
    })
    .await;
    (quiet, told)
}

/// A settings route that says `level` for every room, set outside of it.
fn at_level(level: &'static str) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            match request {
                RoomRequest::Rooms(lookup) => {
                    let level = RoomsOwn {
                        value: json!(level),
                        own: false,
                        locked: false,
                        certain: true,
                    };
                    let _gone = lookup.reply.send(vec![Some(level); lookup.rooms.len()]);
                }
                RoomRequest::Lookup(lookup) => {
                    let keys = [
                        "notifications.messages.direct_level",
                        "notifications.messages.level",
                    ];
                    assert_eq!(lookup.keys, keys);
                    let _gone = lookup
                        .reply
                        .send(vec![Some(json!("all")), Some(json!("mentions"))]);
                }
                _ => {}
            }
        }
    });
    route
}

/// The mutes told last, if any were since the last call.
fn told(events: &mut Told) -> Option<Mutes> {
    let mut last = None;
    while let Ok(event) = events.try_recv() {
        if let AccountEvent::Mutes(mutes) = event {
            last = Some(mutes);
        }
    }
    last
}

/// D340: a mute is told to the UI, kept sealed, read back by the next start,
/// and taken off; one that has ended goes with the next write; a room the
/// account has no key for is refused.
#[tokio::test]
async fn mutes_are_kept_sealed_and_survive_a_restart() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let keys = Keys::default();
    let key = store_key();
    let (one, two) = (keys.room(room()), keys.room(other_room()));
    let (quiet, mut events) = start(&client, &keys, &key).await;
    assert_eq!(told(&mut events), None, "no mutes, nothing told");
    let end = wall_clock() + 3_600_000;

    assert!(quiet.mute(Some(one), Some(Mute::Until(end))).await);
    assert!(quiet.mute(None, Some(Mute::Always)).await);
    let both = Mutes {
        account: Some(Mute::Always),
        rooms: vec![(one, Mute::Until(end))],
    };
    assert_eq!(told(&mut events), Some(both.clone()));
    assert!(!quiet.mute(Some(RoomKey(u64::MAX)), None).await);
    assert_eq!(told(&mut events), None, "a refusal changes nothing");

    // What the store holds is sealed: it is not the JSON.
    let held = client
        .state_store()
        .get_custom_value(b"notifications.mutes.v1")
        .await
        .expect("the store reads")
        .expect("the mutes were written");
    let text = String::from_utf8_lossy(&held);
    assert!(!text.contains("hs.test") && !text.contains("always"));

    let (quiet, mut events) = start(&client, &keys, &key).await;
    assert_eq!(told(&mut events), Some(both), "told again at the start");

    // Taking one off leaves the other; an ended one is dropped.
    assert!(quiet.mute(Some(two), Some(Mute::Until(1))).await);
    assert!(quiet.mute(None, None).await);
    assert_eq!(
        told(&mut events),
        Some(Mutes {
            account: None,
            rooms: vec![(one, Mute::Until(end))],
        })
    );

    // Under another key the value does not open, and counts as none.
    let (quiet, mut events) = start(&client, &keys, &store_key()).await;
    assert_eq!(told(&mut events), None);
    assert!(quiet.mute(Some(two), Some(Mute::Always)).await);
    assert_eq!(
        told(&mut events),
        Some(Mutes {
            account: None,
            rooms: vec![(two, Mute::Always)],
        }),
        "the next mute replaces it"
    );
}

/// The server's default rules that these tests turn on, with `extra` rules
/// by kind put before them.
fn rules(master: bool, everything: bool, extra: &[(&str, Value)]) -> Value {
    let rule = |id: &str, enabled: bool, conditions: Value, notifies: bool| {
        json!({
            "rule_id": id,
            "default": true,
            "enabled": enabled,
            "conditions": conditions,
            "actions": if notifies { json!(["notify"]) } else { json!([]) },
        })
    };
    let is = |key: &str, pattern: &str| json!([{ "kind": "event_match", "key": key, "pattern": pattern }]);
    let mut global = json!({
        "override": [
            rule(".m.rule.master", master, json!([]), false),
            rule(".m.rule.suppress_notices", true, is("content.msgtype", "m.notice"), false),
            rule(".m.rule.is_user_mention", true, json!([{
                "kind": "event_property_contains",
                "key": "content.m\\.mentions.user_ids",
                "value": OWN,
            }]), true),
        ],
        "content": [],
        "room": [],
        "sender": [],
        "underride": [
            rule(".m.rule.room_one_to_one", true, json!([
                { "kind": "room_member_count", "is": "2" },
                { "kind": "event_match", "key": "type", "pattern": "m.room.message" },
            ]), everything),
            rule(".m.rule.message", true, is("type", "m.room.message"), everything),
        ],
    });
    for (kind, rule) in extra {
        if let Some(list) = global[*kind].as_array_mut() {
            // The master rule stays first, as the specification has it.
            let at = usize::from(*kind == "override");
            list.insert(at, rule.clone());
        }
    }
    json!({ "type": "m.push_rules", "content": { "global": global } })
}

fn simple(id: &str, enabled: bool, notifies: bool) -> Value {
    json!({
        "rule_id": id,
        "default": false,
        "enabled": enabled,
        "actions": if notifies { json!(["notify"]) } else { json!([]) },
    })
}

/// matrix-sdk's own mute of a room: an override whose condition is the room.
fn mute_of(room: &RoomId) -> Value {
    json!({
        "rule_id": room,
        "default": false,
        "enabled": true,
        "conditions": [{ "kind": "event_match", "key": "room_id", "pattern": room }],
        "actions": [],
    })
}

fn member(user: &str) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.member",
        "state_key": user,
        "event_id": format!("$member-{}:hs.test", user.len()),
        "sender": user,
        "origin_server_ts": 0,
        "content": { "membership": "join" },
    }))
    .expect("a raw state event")
}

fn message(id: &str, sender: &str, content: &Value) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": sender,
        "origin_server_ts": 1_000,
        "content": content,
    }))
    .expect("a raw event")
}

/// A client whose account has `rules`, in the room with four messages: a
/// plain one, a notice, a mention and one of the account's own.
async fn account(server: &MatrixMockServer, rules: Value) -> (Client, Room) {
    let client = server.client_builder().build().await;
    server
        .mock_sync()
        .ok_and_run(&client, |builder| {
            builder.add_custom_global_account_data(rules);
        })
        .await;
    server.mock_room_state_encryption().plain().mount().await;
    let text = json!({ "msgtype": "m.text", "body": "hello" });
    let notice = json!({ "msgtype": "m.notice", "body": "beep" });
    let mention = json!({
        "msgtype": "m.text",
        "body": "hello you",
        "m.mentions": { "user_ids": [OWN] },
    });
    let room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room())
                .add_state_event(member(OWN))
                .add_state_event(member(SENDER))
                .add_timeline_event(message("$plain:hs.test", SENDER, &text))
                .add_timeline_event(message("$notice:hs.test", SENDER, &notice))
                .add_timeline_event(message("$mention:hs.test", SENDER, &mention))
                .add_timeline_event(message("$own:hs.test", OWN, &text)),
        )
        .await;
    room.request_encryption_state()
        .await
        .expect("not encrypted");
    (client, room)
}

/// QT-12 and NL-7 against ruma's own evaluation: for each level set outside
/// the room and each rule set, what the plain message, the notice and the
/// mention match, and what the room lets through. A rule another client made
/// for the room comes before that level, and one that turned the default for
/// ordinary messages off does not. Asking makes no request, and the account's
/// own message is known as its own.
#[tokio::test(flavor = "multi_thread")]
async fn rule_sets_are_read_as_what_they_mean() {
    // Unconstrained, or a mock dropped by `ok_and_run` or a dropped server
    // can wait for ever: its lock is not served in a poll that has used
    // tokio's budget up.
    Box::pin(tokio::task::unconstrained(read_every_rule_set())).await;
}

/// The body of [`rule_sets_are_read_as_what_they_mean`].
async fn read_every_rule_set() {
    use PushRule::{AllOff, NoRule, Notice, Notifies, RoomMentionsOnly, RoomMuted, SenderMuted};
    let id = room().as_str();
    let cases = [
        (
            "the defaults",
            rules(false, true, &[]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "the master rule",
            rules(true, true, &[]),
            [AllOff; 3],
            RoomPush::AllOff,
        ),
        (
            "a muted room",
            rules(false, true, &[("override", mute_of(room()))]),
            [RoomMuted; 3],
            RoomPush::Nothing,
        ),
        (
            "another room muted",
            rules(false, true, &[("override", mute_of(other_room()))]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "mentions only",
            rules(false, true, &[("room", simple(id, true, false))]),
            [RoomMentionsOnly, Notice, Notifies],
            RoomPush::Mentions,
        ),
        (
            "every message of the room",
            rules(false, false, &[("room", simple(id, true, true))]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "a room rule that is off",
            rules(false, true, &[("room", simple(id, false, false))]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "a muted sender",
            rules(false, true, &[("sender", simple(SENDER, true, false))]),
            [SenderMuted, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "mentions only by default",
            rules(false, false, &[]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
    ];
    let at_mentions = [
        (
            "nothing set",
            rules(false, true, &[]),
            [RoomMentionsOnly, Notice, Notifies],
            RoomPush::Mentions,
        ),
        (
            "every message of the room, set elsewhere",
            rules(false, true, &[("room", simple(id, true, true))]),
            [Notifies, Notice, Notifies],
            RoomPush::Every,
        ),
        (
            "a sender whose messages always notify",
            rules(false, true, &[("sender", simple(SENDER, true, true))]),
            [Notifies, Notice, Notifies],
            RoomPush::Mentions,
        ),
    ];
    let at_mute = [(
        "a mute",
        rules(false, true, &[]),
        [RoomMuted; 3],
        RoomPush::Nothing,
    )];
    let cases = cases
        .map(|case| ("all", case))
        .into_iter()
        .chain(at_mentions.map(|case| ("mentions", case)))
        .chain(at_mute.map(|case| ("mute", case)));
    for (level, (name, rules, messages, push)) in cases {
        let server = MatrixMockServer::new().await;
        let (client, room) = account(&server, rules).await;
        let keys = Keys::default();
        let (quiet, _events) =
            start_with(&client, &keys, &store_key(), Some(at_level(level))).await;
        let key = keys.room(room.room_id());
        let timeline = room.timeline().await.expect("a timeline");
        let items = timeline.items().await;
        let row_of = |event: &EventId| {
            items
                .iter()
                .find(|item| {
                    item.as_event()
                        .is_some_and(|item| item.event_id() == Some(event))
                })
                .map(|item| row(&keys, key, 0, item, None).key)
                .expect("the row")
        };
        let before = requests(&server).await;
        for (event, rule) in [
            (event_id!("$plain:hs.test"), messages[0]),
            (event_id!("$notice:hs.test"), messages[1]),
            (event_id!("$mention:hs.test"), messages[2]),
        ] {
            let facts = quiet
                .message(key, row_of(event), &timeline, 0)
                .await
                .expect("the message is found");
            assert_eq!(facts.rule, rule, "{name}: {event}");
            assert!(!facts.own && facts.event.is_some());
        }
        let own = quiet
            .message(key, row_of(event_id!("$own:hs.test")), &timeline, 0)
            .await
            .expect("the message is found");
        assert!(own.own);
        // Ruma asks no rule about it, and a muted room's level answers first.
        let expected = match push {
            RoomPush::Nothing => RoomMuted,
            _ => NoRule,
        };
        assert_eq!(own.rule, expected, "{name}");
        let facts = quiet.room(key).await.expect("the room is known");
        assert_eq!(facts.push, push, "{name}");
        assert!(facts.settings.is_some(), "without a route: the defaults");
        assert_eq!(requests(&server).await, before, "{name}: a request");
    }
}

async fn requests(server: &MatrixMockServer) -> usize {
    server
        .server()
        .received_requests()
        .await
        .map_or(0, |requests| requests.len())
}
