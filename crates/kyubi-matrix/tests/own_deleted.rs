// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's messages that somebody else deleted
//! (`account/own_deleted.rs`, D1081), against a mock homeserver: which
//! deletions of a sync are listed and with what, that nothing is asked of the
//! homeserver, and what is kept. The rules of the list have their own proofs;
//! these check what the shell hands the core and does with its answers.

use std::sync::Arc;
use std::time::Duration;

use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::notify::ProfileIds;
use kyubi_matrix::account::own_deleted::{DeletedByOther, OwnDeleted, Parts};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id, user_id};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::mock_server::Server;
use crate::restore::MemoryStore;

const WARDEN: &str = "@warden:hs.test";
/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";
/// Another account of the profile.
const SECOND: &str = "@second:hs.test";

/// When the messages here were sent: long ago.
const THEN: u64 = 1_766_000_000_000;

fn garden() -> &'static RoomId {
    room_id!("!garden:hs.test")
}

fn kitchen() -> &'static RoomId {
    room_id!("!kitchen:hs.test")
}

/// An event of a room, by its name.
fn event(kind: &str, name: &str, sender: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": format!("${name}:hs.test"),
        "sender": sender,
        "origin_server_ts": THEN,
        "content": content,
    })
}

fn said(name: &str, sender: &str) -> Value {
    let content = json!({ "msgtype": "m.text", "body": "hello" });
    event("m.room.message", name, sender, &content)
}

/// `sender` deletes `target`, with the event `name`.
fn deletion(name: &str, target: &str, sender: &str, reason: &Value) -> Value {
    let target = format!("${target}:hs.test");
    let content = json!({ "redacts": target, "reason": reason });
    let mut event = event("m.room.redaction", name, sender, &content);
    event["redacts"] = json!(target);
    event
}

/// A sync that brings events of `room`, and who the warden is.
async fn brings(server: &Server, client: &Client, room: &RoomId, events: Vec<Value>) {
    let mut warden = event(
        "m.room.member",
        "warden",
        WARDEN,
        &json!({ "membership": "join", "displayname": "Warden" }),
    );
    warden["state_key"] = json!(WARDEN);
    let warden: Raw<AnySyncStateEvent> = serde_json::from_value(warden).expect("raw");
    let room = events
        .into_iter()
        .map(|event| serde_json::from_value::<Raw<AnySyncTimelineEvent>>(event).expect("raw"))
        .fold(
            JoinedRoomBuilder::new(room).add_state_event(warden),
            JoinedRoomBuilder::add_timeline_event,
        );
    server.sync_room(client, room).await;
}

/// The settings where `messages.timeline.show_deleted_messages` is `value`, or can't be
/// read.
fn setting(value: Option<&'static str>) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                assert_eq!(lookup.keys, ["messages.timeline.show_deleted_messages"]);
                let _answered = lookup.reply.send(vec![value.map(|value| json!(value))]);
            }
        }
    });
    route
}

/// One session of an account, and what it told.
struct Session {
    deleted: OwnDeleted,
    heard: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Session {
    async fn start(client: &Client, key: &Arc<StoreKey>, value: Option<&'static str>) -> Self {
        client.event_cache().expect("it listens to the syncs");
        let (events, heard) = mpsc::unbounded_channel();
        let ids = ProfileIds::default();
        ids.add_own(user_id!("@second:hs.test"));
        let (deleted, _, _, follow) = OwnDeleted::start(Parts {
            client: client.clone(),
            acct: AcctId::new_random(),
            keys: Keys::default(),
            ids,
            own_users: None,
            lookups: Some(setting(value)),
            events,
            key: Arc::clone(key),
        })
        .await;
        tokio::spawn(follow);
        Self { deleted, heard }
    }

    async fn list(&mut self) -> Vec<DeletedByOther> {
        let event = tokio::time::timeout(Duration::from_secs(20), self.heard.recv()).await;
        let list = match event.expect("something is told").expect("it runs") {
            AccountEvent::DeletedByOthers(list) => Some(list),
            _ => None,
        };
        list.expect("nothing else is told")
    }

    /// Nothing more is told for a while.
    async fn silent(&mut self) {
        let event = tokio::time::timeout(Duration::from_secs(1), self.heard.recv()).await;
        assert!(event.is_err(), "{event:?}");
    }
}

fn key() -> Arc<StoreKey> {
    Arc::new(StoreKey::create(&MemoryStore::default(), AcctId::new_random()).expect("a store key"))
}

/// The requests that are no part of a sync or of the client's own start, nor
/// of its keys, which it looks after beside the syncs.
async fn asked(server: &Server) -> Vec<String> {
    let requests = server.server().received_requests().await;
    let paths = requests.expect("they are kept").into_iter();
    paths
        .map(|request| request.url.path().to_owned())
        .filter(|path| !["/sync", "/versions"].iter().any(|end| path.ends_with(end)))
        .filter(|path| !path.contains("/keys/"))
        .collect()
}

/// A deletion by somebody else is told with who and why, those of one hand and
/// one reason as one, and nothing is asked for it. Seen ones stay so, and the
/// next session has the list.
#[tokio::test(flavor = "multi_thread")]
async fn who_deleted_a_message_and_why_is_told_and_kept() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let key = key();
    let mut session = Session::start(&client, &key, Some("own")).await;
    let names = ["one", "two", "three"];
    let mine = names.map(|name| said(name, OWN)).to_vec();
    brings(&server, &client, garden(), mine).await;
    let before = asked(&server).await;

    let why = json!("Off topic");
    let first = deletion("d1", "one", WARDEN, &why);
    brings(&server, &client, garden(), vec![first]).await;
    let list = session.list().await;
    let [entry] = list.as_slice() else {
        panic!("{list:?}");
    };
    assert_eq!(
        (entry.by.name.as_str(), entry.by.id.as_deref()),
        ("Warden", Some(WARDEN))
    );
    let reason = entry.reason.as_ref().map(|reason| reason.text.as_str());
    assert_eq!(reason, Some("Off topic"));
    assert_eq!((entry.deletion.at, entry.deletion.seen), (THEN, false));

    // Of the same hand and for the same reason, and one with none.
    let second = deletion("d2", "two", WARDEN, &why);
    brings(&server, &client, garden(), vec![second]).await;
    let list = session.list().await;
    assert_eq!((list[0].run, list[1].run), (list[1].run, entry.run));
    let third = deletion("d3", "three", WARDEN, &json!(3));
    brings(&server, &client, garden(), vec![third]).await;
    let list = session.list().await;
    assert!(list[0].reason.is_none() && list[0].run != list[1].run);
    assert_eq!(asked(&server).await, before);

    session.deleted.seen(&[list[0].deletion.event]).await;
    let seen = |list: &[DeletedByOther]| -> Vec<bool> {
        list.iter().map(|entry| entry.deletion.seen).collect()
    };
    assert_eq!(seen(&session.list().await), [true, false, false]);
    session.deleted.seen(&[list[0].deletion.event]).await;
    session.silent().await;

    let mut next = Session::start(&client, &key, Some("own")).await;
    let list = next.list().await;
    assert_eq!(seen(&list), [true, false, false]);
    assert_eq!(list[1].run, list[2].run);
    assert_ne!(list[0].run, list[1].run);
    // Heard again it is no news, and a session with another key has none.
    let again = deletion("d1", "one", WARDEN, &why);
    brings(&server, &client, garden(), vec![again]).await;
    next.silent().await;
    let other = self::key();
    Session::start(&client, &other, None).await.silent().await;
}

/// Not listed: what the account, or another of the profile, deleted; what
/// somebody else wrote; a reaction; what was deleted before; and what this
/// computer has no copy of.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_user_knows_or_nobody_can_tell_is_not_listed() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let mut session = Session::start(&client, &key(), Some("all")).await;
    let to = json!({ "m.relates_to": {
        "rel_type": "m.annotation", "event_id": "$own:hs.test", "key": "+1",
    } });
    let events = vec![
        said("own", OWN),
        said("second", OWN),
        said("theirs", WARDEN),
        event("m.reaction", "reaction", OWN, &to),
        said("twice", OWN),
        said("listed", OWN),
    ];
    brings(&server, &client, garden(), events).await;
    let none = Value::Null;
    let gone = vec![
        deletion("d1", "own", OWN, &none),
        deletion("d2", "second", SECOND, &none),
        deletion("d3", "theirs", WARDEN, &none),
        deletion("d4", "reaction", WARDEN, &none),
        deletion("d5", "unknown", WARDEN, &none),
        // The second of these two deletes nothing any more.
        deletion("d6", "twice", OWN, &none),
        deletion("d7", "twice", WARDEN, &none),
        deletion("d8", "listed", WARDEN, &none),
    ];
    brings(&server, &client, garden(), gone).await;
    let list = session.list().await;
    assert_eq!(list.len(), 1, "{list:?}");
    session.silent().await;
}

/// A room whose setting is `none` lists nothing; one whose setting can't be
/// read does.
#[tokio::test(flavor = "multi_thread")]
async fn the_room_s_setting_decides() {
    for (value, listed) in [(Some("none"), false), (None, true)] {
        let server = Server::new().await;
        let client = server.client_builder().build().await;
        let mut session = Session::start(&client, &key(), value).await;
        brings(&server, &client, kitchen(), vec![said("one", OWN)]).await;
        let gone = deletion("d1", "one", WARDEN, &Value::Null);
        brings(&server, &client, kitchen(), vec![gone]).await;
        if listed {
            assert_eq!(session.list().await.len(), 1);
        }
        session.silent().await;
    }
}
