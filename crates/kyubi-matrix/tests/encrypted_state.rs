// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of encrypted room state (D1090, D1091; component 185) through a
//! started actor, against matrix-sdk's `MatrixMockServer`: what the one
//! request asks and how often, that names and topics are read, also when
//! their key comes late, and that what an encrypted event may not say
//! doesn't count. The events are encrypted here, with a session of the
//! test's own, so that forged ones can be made too. Every identifier is
//! synthetic.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::encrypted_state::Shown;
use kyubi_matrix::account::actor::{Command, Options};
use kyubi_matrix::account::encrypted_state::StateMarks;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, stopper};
use kyubi_matrix::account::new_room::{CreateRoom, Encrypts, NewRoomKind, create_reply};
use kyubi_matrix::account::room_admin::{EditAnswer, RoomChange, RoomEdit};
use kyubi_matrix::account::room_info::{RoomDetails, RoomInfoCommand};
use matrix_sdk::Client;
use matrix_sdk::ruma::RoomId;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::Curve25519PublicKey;
use matrix_sdk_base::crypto::vodozemac::megolm::{
    GroupSession, InboundGroupSession, SessionConfig,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::actor_timelines::{Account, ROOM, create};
use crate::resend_state::answers;

const SENDER: &str = "@carol:hs.test";

/// A Megolm session of the room's, and its key.
pub(crate) struct Session {
    session: GroupSession,
    inbound: InboundGroupSession,
}

impl Session {
    pub(crate) fn new() -> Self {
        let session = GroupSession::new(SessionConfig::version_1());
        let inbound = InboundGroupSession::new(&session.session_key(), SessionConfig::version_1());
        Self { session, inbound }
    }

    fn key(&self) -> ExportedRoomKey {
        ExportedRoomKey {
            algorithm: EventEncryptionAlgorithm::MegolmV1AesSha2,
            room_id: RoomId::parse(ROOM).expect("a room ID"),
            sender_key: Curve25519PublicKey::from_bytes([7; 32]),
            session_id: self.session.session_id(),
            session_key: self.inbound.export_at_first_known_index(),
            sender_claimed_keys: std::iter::empty().collect(),
            forwarding_curve25519_key_chain: Vec::new(),
            shared_history: false,
        }
    }

    /// The event `id`, sent at `at`, that is packed under `packed` and has
    /// the state `inner` inside: a type, a state key if any, and content.
    pub(crate) fn seal(
        &mut self,
        id: &str,
        at: u64,
        packed: &str,
        (kind, key, content): (&str, Option<&str>, Value),
    ) -> Value {
        let mut inner = json!({ "type": kind, "content": content, "room_id": ROOM });
        if let Some(key) = key {
            inner["state_key"] = json!(key);
        }
        let ciphertext = self.session.encrypt(inner.to_string()).to_base64();
        state(
            "m.room.encrypted",
            packed,
            id,
            at,
            &json!({
                "algorithm": "m.megolm.v1.aes-sha2",
                "ciphertext": ciphertext,
                "session_id": self.session.session_id(),
            }),
        )
    }

    pub(crate) async fn give_to(&self, client: &Client) {
        let machine = client.olm_machine_for_testing().await;
        machine
            .as_ref()
            .expect("the client has its encryption")
            .store()
            .import_exported_room_keys(vec![self.key()], |_, _| {})
            .await
            .expect("the room key is kept");
    }
}

pub(crate) fn state(kind: &str, key: &str, id: &str, at: u64, content: &Value) -> Value {
    json!({
        "type": kind,
        "state_key": key,
        "event_id": id,
        "sender": SENDER,
        "origin_server_ts": at,
        "content": content,
    })
}

/// A room whose state is encrypted, if `on`, with a plain name from before.
pub(crate) fn first(on: bool) -> Value {
    let mut encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    if on {
        encryption["io.element.msc4362.encrypt_state_events"] = json!(true);
    }
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": { ROOM: {
            "name": "Plain",
            "initial": true,
            "required_state": [
                create(),
                state("m.room.encryption", "", "$encryption:hs.test", 1, &encryption),
                plain_name("Plain", "$plain:hs.test", 2),
            ],
        } },
    })
}

pub(crate) fn plain_name(name: &str, id: &str, at: u64) -> Value {
    state("m.room.name", "", id, at, &json!({ "name": name }))
}

/// Answers the room list with what is `told`, one after the other, and the
/// request for encrypted state with what the room `has`.
#[derive(Clone)]
pub(crate) struct Server {
    told: Arc<Mutex<Vec<Value>>>,
    pub(crate) has: Arc<Mutex<Vec<Value>>>,
}

impl Server {
    pub(crate) fn new(first: Value, has: Vec<Value>) -> Self {
        Self {
            told: Arc::new(Mutex::new(vec![first])),
            has: Arc::new(Mutex::new(has)),
        }
    }

    /// Has the next sync bring `events` as state of the room.
    pub(crate) fn tell(&self, events: &[Value]) {
        self.tell_room(&json!({ "required_state": events }));
    }

    /// Has the next sync say `room` of the room.
    pub(crate) fn tell_room(&self, room: &Value) {
        let mut told = self.told.lock().expect("no test panicked");
        let pos = told.len() + 1;
        told.push(json!({
            "pos": pos.to_string(),
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": { ROOM: room },
        }));
    }
}

impl Respond for Server {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
        let pos = request.url.query_pairs().find(|(name, _)| name == "pos");
        let pos = pos.map(|(_, pos)| pos.into_owned());
        let at: usize = pos.as_deref().map_or(0, |pos| pos.parse().unwrap_or(0));
        let answer = match body["conn_id"].as_str() {
            Some("room-list") => self.told.lock().ok().and_then(|told| told.get(at).cloned()),
            Some("encrypted-state") => {
                // With nothing to say it leaves the room out.
                let has = self.has.lock().expect("no test panicked").clone();
                let rooms = if has.is_empty() {
                    json!({})
                } else {
                    json!({ ROOM: { "required_state": has } })
                };
                Some(json!({ "pos": "1", "rooms": rooms }))
            }
            _ => None,
        };
        match answer {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": pos.as_deref().unwrap_or("1") }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// An account in the room of `server` that has `keys`, whose details are
/// followed.
pub(crate) async fn start(name: &str, server: &Server, keys: &[&Session]) -> Account {
    let account = Account::start_over(name, server.clone(), Options::default(), async |client| {
        for key in keys {
            key.give_to(client).await;
        }
    })
    .await;
    follow(&account);
    account
}

/// Has the account say what the room is, whenever that changes.
fn follow(account: &Account) {
    account.command(Command::RoomInfo(RoomInfoCommand::Open {
        room: account.room,
    }));
}

/// An encrypted name.
pub(crate) fn name(session: &mut Session, id: &str, at: u64, name: &str) -> Value {
    let inner = ("m.room.name", Some(""), json!({ "name": name }));
    session.seal(id, at, "m.room.name:", inner)
}

/// The deletion of the event `id`.
pub(crate) fn deletion(id: &str) -> Value {
    json!({
        "type": "m.room.redaction",
        "event_id": format!("$gone{}", id.trim_start_matches('$')),
        "sender": SENDER,
        "origin_server_ts": 100,
        "content": { "redacts": id },
    })
}

/// How the room is shown: its name in the list and in its info, and the
/// name's mark.
fn named(account: &Account) -> Option<(&str, &str, Shown)> {
    let room = details(account)?;
    Some((listed(account)?, &room.name, room.sealed?.name))
}

pub(crate) fn listed(account: &Account) -> Option<&str> {
    account.listed.iter().next().map(|entry| &*entry.name)
}

pub(crate) fn details(account: &Account) -> Option<&RoomDetails> {
    account.details.as_deref()
}

pub(crate) fn marks(account: &Account) -> Option<StateMarks> {
    details(account)?.sealed
}

/// How often the encrypted state was asked for, and the last such request.
async fn asked(account: &Account) -> (usize, Value) {
    let requests = account.sync_requests().await;
    let mut asked = requests
        .into_iter()
        .filter(|body| body["conn_id"] == "encrypted-state");
    let first = asked.next().unwrap_or_default();
    (usize::from(!first.is_null()) + asked.count(), first)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rooms_encrypted_name_and_topic_are_read_and_asked_for_once() {
    let mut session = Session::new();
    let server = Server::new(
        first(true),
        vec![
            plain_name("Plain", "$plain:hs.test", 2),
            session.seal(
                "$name:hs.test",
                10,
                "m.room.name:",
                ("m.room.name", Some(""), json!({ "name": "Garden" })),
            ),
            session.seal(
                "$topic:hs.test",
                11,
                "m.room.topic:",
                (
                    "m.room.topic",
                    Some(""),
                    json!({ "topic": "**Beans**", "m.topic": { "m.text": [
                        { "body": "<strong>Beans</strong>", "mimetype": "text/html" },
                        { "body": "**Beans**" },
                    ] } }),
                ),
            ),
        ],
    );
    let mut account = start("sealed-name", &server, &[&session]).await;
    account
        .until(|account| {
            listed(account) == Some("Garden")
                && details(account).is_some_and(|room| room.topic.is_some())
        })
        .await;
    let topic = details(&account).and_then(|room| room.topic.clone());
    let topic = topic.expect("a topic");
    assert_eq!(&*topic.text, "Beans");
    assert_eq!(topic.html.as_deref(), Some("<strong>Beans</strong>"));
    assert_eq!(details(&account).map(|room| &*room.name), Some("Garden"));
    assert_eq!(
        marks(&account),
        Some(StateMarks {
            name: Shown::Sealed,
            topic: Shown::Sealed,
            avatar: Shown::Nothing,
        })
    );

    // A plain name that somebody's older client sets later doesn't count,
    // and the room says so.
    server.tell(&[plain_name("Loud", "$loud:hs.test", 20)]);
    account
        .until(|account| {
            marks(account).is_some_and(|marks| marks.name == Shown::SealedDespitePlain)
        })
        .await;
    account.settle().await;
    assert_eq!(listed(&account), Some("Garden"));
    assert_eq!(details(&account).map(|room| &*room.name), Some("Garden"));

    // A new encrypted one comes with the sync, without a request.
    server.tell(&[session.seal(
        "$name2:hs.test",
        30,
        "m.room.name:",
        ("m.room.name", Some(""), json!({ "name": "Orchard" })),
    )]);
    account
        .until(|account| listed(account) == Some("Orchard"))
        .await;

    let (count, request) = asked(&account).await;
    assert_eq!(count, 1);
    assert_eq!(request["lists"], Value::Null);
    assert_eq!(request["extensions"], Value::Null);
    assert_eq!(
        request["room_subscriptions"][ROOM]["required_state"],
        json!([
            ["m.room.encrypted", "*"],
            ["m.room.name", ""],
            ["m.room.topic", ""],
            ["m.room.avatar", ""],
        ])
    );
    account.stop().await;
}

/// The homeserver asks for the level of the encrypted event, and the room for
/// that of the topic: whoever lacks one of them isn't offered to change it.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_topic_needs_both_levels() {
    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-topic-levels", &server, &[]).await;
    let own = account.client.user_id().expect("logged in").to_string();
    let joined = json!({ "membership": "join" });
    server.tell(&[state("m.room.member", &own, "$own:hs.test", 3, &joined)]);
    for (at, events, may) in [
        (4, json!({ "m.room.topic": 0, "m.room.encrypted": 0 }), true),
        (5, json!({ "m.room.topic": 0 }), false),
        (6, json!({ "m.room.encrypted": 0, "m.room.topic": 0 }), true),
        (7, json!({ "m.room.encrypted": 0 }), false),
    ] {
        let levels = json!({ "events": events, "state_default": 50 });
        let id = format!("$levels{at}:hs.test");
        server.tell(&[state("m.room.power_levels", "", &id, at, &levels)]);
        account
            .until(|account| details(account).is_some_and(|room| room.may_set_topic == may))
            .await;
    }
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_whose_key_comes_late_is_read_then() {
    let mut session = Session::new();
    let name = session.seal(
        "$name:hs.test",
        10,
        "m.room.name:",
        ("m.room.name", Some(""), json!({ "name": "Garden" })),
    );
    let server = Server::new(first(true), vec![name]);
    let mut account = start("sealed-late", &server, &[]).await;
    account
        .until(|account| marks(account).is_some_and(|marks| marks.name == Shown::PlainWhileLocked))
        .await;
    assert_eq!(listed(&account), Some("Plain"));
    session.give_to(&account.client).await;
    account
        .until(|account| {
            listed(account) == Some("Garden")
                && marks(account).is_some_and(|marks| marks.name == Shown::Sealed)
        })
        .await;
    account.stop().await;
}

/// Manage reads a room when a setting changes, which can be before Kyubi has
/// opened what came encrypted. It is read again then (B1280).
#[tokio::test(flavor = "multi_thread")]
async fn manage_says_so_once_an_encrypted_name_has_been_read() {
    let mut session = Session::new();
    let name = name(&mut session, "$name:hs.test", 10, "Garden");
    let server = Server::new(first(true), vec![name]);
    let mut account = start("sealed-managed", &server, &[]).await;
    answers(
        &account,
        r"/state/m\.room\.power_levels/$",
        json!({ "users_default": 100 }),
    )
    .await;
    account.command(Command::Moderation(ModerationCommand::Follow {
        room: account.room,
    }));
    account
        .until(|account| account.managed.last() == Some(&Some(Shown::PlainWhileLocked)))
        .await;
    session.give_to(&account.client).await;
    account
        .until(|account| account.managed.last() == Some(&Some(Shown::Sealed)))
        .await;
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_gives_way_to_the_plain_value_and_stops_no_sync() {
    let mut session = Session::new();
    let topic = json!({ "topic": "Beans" });
    let server = Server::new(
        first(true),
        vec![
            session.seal(
                "$name:hs.test",
                10,
                "m.room.name:",
                ("m.room.name", Some(""), json!({ "name": "Garden" })),
            ),
            session.seal(
                "$topic:hs.test",
                11,
                "m.room.topic:",
                ("m.room.topic", Some(""), topic),
            ),
        ],
    );
    let mut account = start("sealed-deleted", &server, &[&session]).await;
    account
        .until(|account| {
            listed(account) == Some("Garden")
                && details(account).is_some_and(|room| room.topic.is_some())
        })
        .await;
    // Of a deletion a sync has only the event that did it.
    server.tell_room(&json!({
        "timeline": [deletion("$name:hs.test"), deletion("$topic:hs.test")],
    }));
    account
        .until(|account| {
            named(account) == Some(("Plain", "Plain", Shown::PlainMarked))
                && details(account).is_some_and(|room| room.topic.is_none())
        })
        .await;
    assert_eq!(
        marks(&account).map(|marks| marks.topic),
        Some(Shown::Nothing)
    );
    // The account goes on syncing: the SDK's store has no event twice.
    server.tell(&[name(&mut session, "$name2:hs.test", 30, "Orchard")]);
    account
        .until(|account| named(account) == Some(("Orchard", "Orchard", Shown::Sealed)))
        .await;
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_name_without_its_key_ends_the_older_encrypted_one() {
    let (mut known, mut unknown) = (Session::new(), Session::new());
    let first_name = name(&mut known, "$name:hs.test", 10, "Garden");
    let server = Server::new(first(true), vec![first_name]);
    let mut account = start("sealed-newer", &server, &[&known]).await;
    account
        .until(|account| named(account) == Some(("Garden", "Garden", Shown::Sealed)))
        .await;
    // It comes with the timeline, as most do.
    let newer = name(&mut unknown, "$name2:hs.test", 20, "Orchard");
    server.tell_room(&json!({ "timeline": [newer] }));
    account
        .until(|account| named(account) == Some(("Plain", "Plain", Shown::PlainWhileLocked)))
        .await;
    unknown.give_to(&account.client).await;
    account
        .until(|account| named(account) == Some(("Orchard", "Orchard", Shown::Sealed)))
        .await;
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_encrypted_name_counts_over_a_plain_one() {
    let mut session = Session::new();
    let empty = name(&mut session, "$name:hs.test", 10, "");
    let server = Server::new(first(true), vec![empty]);
    let mut account = start("sealed-empty", &server, &[&session]).await;
    let unnamed = |account: &Account, mark| {
        named(account).is_some_and(|(listed, info, shown)| {
            shown == mark && listed == info && !["Plain", "Loud"].contains(&listed)
        })
    };
    account
        .until(|account| unnamed(account, Shown::Sealed))
        .await;
    server.tell(&[plain_name("Loud", "$loud:hs.test", 20)]);
    account
        .until(|account| unnamed(account, Shown::SealedDespitePlain))
        .await;
    account.settle().await;
    assert!(unnamed(&account, Shown::SealedDespitePlain));
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_picture_stays_when_a_sync_names_another() {
    let mut session = Session::new();
    let tree = json!({ "url": "mxc://hs.test/tree" });
    let picture = session.seal(
        "$avatar:hs.test",
        14,
        "m.room.avatar:",
        ("m.room.avatar", Some(""), tree),
    );
    let server = Server::new(first(true), vec![picture]);
    let mut account = start("sealed-picture", &server, &[&session]).await;
    let sealed =
        |account: &Account| marks(account).is_some_and(|marks| marks.avatar == Shown::Sealed);
    account.until(sealed).await;
    account.settle().await;
    let face = |account: &Account| details(account).map(|room| room.face);
    let listed_face = |account: &Account| account.listed.iter().next().map(|entry| entry.face);
    let before = (face(&account), listed_face(&account));
    assert!(before.0.is_some_and(|face| face.avatar.is_some()));
    // The homeserver knows no picture, and says so with each message.
    for avatar in [json!(null), json!("mxc://hs.test/other")] {
        server.tell_room(&json!({ "avatar": avatar, "joined_count": 3 }));
        account.settle().await;
        assert_eq!((face(&account), listed_face(&account)), before);
    }
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_knows_the_encrypted_name_and_the_plain_one_before_it() {
    let mut session = Session::new();
    let garden = name(&mut session, "$name:hs.test", 10, "Garden");
    let server = Server::new(first(true), vec![garden]);
    let mut account = start("sealed-restart", &server, &[&session]).await;
    server.tell(&[plain_name("Loud", "$loud:hs.test", 20)]);
    account
        .until(|account| named(account) == Some(("Garden", "Garden", Shown::SealedDespitePlain)))
        .await;
    account.settle().await;

    // The homeserver leaves the room out of its answer this time.
    server.has.lock().expect("no test panicked").clear();
    let mut account = account.start_again(Options::default()).await;
    assert_eq!(listed(&account), Some("Garden"));
    follow(&account);
    account
        .until(|account| named(account) == Some(("Garden", "Garden", Shown::SealedDespitePlain)))
        .await;
    account.settle().await;
    server.tell_room(&json!({ "timeline": [deletion("$name:hs.test")] }));
    account
        .until(|account| named(account) == Some(("Loud", "Loud", Shown::PlainMarked)))
        .await;
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_encrypted_event_may_not_say_does_not_count() {
    let mut session = Session::new();
    let levels = json!({ "users": { "@mallory:hs.test": 100 } });
    let server = Server::new(
        first(true),
        vec![
            // Another state than the event is packed under.
            session.seal(
                "$other:hs.test",
                10,
                "m.room.name:",
                ("m.room.power_levels", Some(""), levels.clone()),
            ),
            // A message, not a state event.
            session.seal(
                "$message:hs.test",
                11,
                "m.room.topic:",
                ("m.room.topic", None, json!({ "topic": "Beans" })),
            ),
            // States that stay readable for the homeserver.
            session.seal(
                "$levels:hs.test",
                12,
                "m.room.power_levels:",
                ("m.room.power_levels", Some(""), levels),
            ),
            session.seal(
                "$member:hs.test",
                13,
                "m.room.member:@mallory:hs.test",
                (
                    "m.room.member",
                    Some("@mallory:hs.test"),
                    json!({ "membership": "join" }),
                ),
            ),
            // The one that counts, by which the test knows that all were read.
            session.seal(
                "$avatar:hs.test",
                14,
                "m.room.avatar:",
                (
                    "m.room.avatar",
                    Some(""),
                    json!({ "url": "mxc://hs.test/tree" }),
                ),
            ),
        ],
    );
    // Those that come with the sync itself pass through the SDK first (D1095).
    let rules = (
        "m.room.join_rules",
        Some(""),
        json!({ "join_rule": "public" }),
    );
    let synced = [
        session.seal("$rules:hs.test", 20, "m.room.join_rules:", rules),
        name(&mut session, "$last:hs.test", 21, "Garden"),
    ];
    let mut account = start("sealed-forged", &server, &[&session]).await;
    account
        .until(|account| marks(account).is_some_and(|marks| marks.avatar == Shown::Sealed))
        .await;
    assert_eq!(listed(&account), Some("Plain"));
    let room = details(&account).expect("the room is read");
    assert_eq!(room.topic, None);
    let marks = room.sealed.expect("its state is encrypted");
    assert_eq!(
        (marks.name, marks.topic),
        (Shown::PlainMarked, Shown::Nothing)
    );
    server.tell(&synced);
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    let room = account.client.joined_rooms().remove(0);
    for (kind, key) in [
        ("m.room.power_levels", ""),
        ("m.room.member", "@mallory:hs.test"),
    ] {
        let held = room.get_state_event(kind.into(), key).await;
        assert!(held.expect("the store is read").is_none(), "{kind}");
    }
    assert_eq!(room.join_rule(), None);
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_without_it_is_never_asked_about() {
    let mut session = Session::new();
    let name = session.seal(
        "$name:hs.test",
        10,
        "m.room.name:",
        ("m.room.name", Some(""), json!({ "name": "Garden" })),
    );
    let server = Server::new(first(false), vec![name.clone()]);
    let mut account = start("sealed-off", &server, &[&session]).await;
    server.tell(&[name, plain_name("Loud", "$loud:hs.test", 20)]);
    account
        .until(|account| listed(account) == Some("Loud"))
        .await;
    // Longer than the wait before a request.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    account.settle().await;
    assert_eq!(asked(&account).await.0, 0);
    assert_eq!(marks(&account), None);
    assert_eq!(listed(&account), Some("Loud"));
    account.stop().await;
}

/// Once a room's state is encrypted it stays so (ST-3): where the room no
/// longer says it is, a new name isn't sent in the clear, and isn't sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_not_sent_in_the_clear_where_the_flag_is_gone() {
    let mut session = Session::new();
    let server = Server::new(
        first(true),
        vec![name(&mut session, "$name:hs.test", 10, "Garden")],
    );
    let mut account = start("sealed-downgrade", &server, &[&session]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    let plain = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    server.tell(&[
        state("m.room.encryption", "", "$plain2:hs.test", 20, &plain),
        name(&mut session, "$name2:hs.test", 21, "Orchard"),
    ]);
    account
        .until(|account| listed(account) == Some("Orchard"))
        .await;
    let answer = rename(&account, "Beans").await;
    assert_eq!(answer, EditAnswer::Failed(Failure::NotEncrypted));
    assert_eq!(states_sent(&account).await, [""; 0]);
    account.stop().await;
}

/// Gives the room a new name, as somebody who may.
async fn rename(account: &Account, name: &str) -> EditAnswer {
    edit(account, RoomEdit::Name(name.into())).await
}

/// Changes the room, as somebody who may.
async fn edit(account: &Account, edit: RoomEdit) -> EditAnswer {
    let own = account.client.user_id().expect("logged in").to_string();
    let levels = json!({ "users": { own: 100 } });
    Mock::given(path_regex(r"/state/m\.room\.power_levels/$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(levels))
        .mount(account.server.server())
        .await;

    let (answers, mut heard) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    let change = RoomChange {
        room: account.room,
        edit,
        agreed: None,
    };
    account.command(Command::Moderation(ModerationCommand::Edit {
        changes: vec![change],
        dry: false,
        stop,
        answers,
    }));
    heard.recv().await.expect("an answer").1
}

/// The paths after `/state/` that something was sent to.
pub(crate) async fn states_sent(account: &Account) -> Vec<String> {
    let requests = account.server.server().received_requests().await;
    let sent = requests.unwrap_or_default().into_iter();
    let sent = sent.filter(|r| r.method.as_str() == "PUT");
    sent.filter_map(|r| Some(r.url.path().split_once("/state/")?.1.to_owned()))
        .collect()
}

/// matrix-sdk 0.20.1 reads the unstable name of the flag alone, and a room
/// saved by a Kyubi before 2026-12-26 has none. Kyubi tells it, so that a new
/// name can leave encrypted there too.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_leaves_encrypted_under_the_proposals_own_flag() {
    let mut session = Session::new();
    let mut before = first(false);
    let encryption = &mut before["rooms"][ROOM]["required_state"][1]["content"];
    encryption["encrypt_state_events"] = json!(true);
    let server = Server::new(
        before,
        vec![name(&mut session, "$name:hs.test", 10, "Garden")],
    );
    let mut account = start("sealed-stable-flag", &server, &[&session]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    can_encrypt(&account).await;
    let sent = json!({ "event_id": "$sent" });
    answer_encrypted(&account, ResponseTemplate::new(200).set_body_json(sent)).await;
    assert_eq!(rename(&account, "Beans").await, EditAnswer::Done);
    assert_eq!(
        states_sent(&account).await,
        ["m.room.encrypted/m.room.name:"]
    );
    account.stop().await;
}

/// A room that encrypts its name encrypts where its picture is, too, also as
/// it is taken away.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_changed_encrypted() {
    let mut session = Session::new();
    let server = Server::new(
        first(true),
        vec![name(&mut session, "$name:hs.test", 10, "Garden")],
    );
    let mut account = start("sealed-new-picture", &server, &[&session]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    can_encrypt(&account).await;
    let sent = json!({ "event_id": "$sent" });
    answer_encrypted(&account, ResponseTemplate::new(200).set_body_json(sent)).await;
    assert_eq!(
        edit(&account, RoomEdit::Picture(None)).await,
        EditAnswer::Done
    );
    assert_eq!(
        states_sent(&account).await,
        ["m.room.encrypted/m.room.avatar:"]
    );
    account.stop().await;
}

/// Sets the account up to encrypt what it sends: without an identity of its
/// own it encrypts nothing.
pub(crate) async fn can_encrypt(account: &Account) {
    for (path, answer) in [
        ("/keys/upload$", json!({ "one_time_key_counts": {} })),
        ("/keys/device_signing/upload$", json!({})),
        ("/keys/signatures/upload$", json!({ "failures": {} })),
        // Bob has no device. Left out, he would be waited for.
        (
            "/keys/query$",
            json!({ "device_keys": { "@bob:hs.test": {} } }),
        ),
        ("/keys/claim$", json!({ "one_time_keys": {} })),
        ("/sendToDevice/", json!({})),
    ] {
        Mock::given(path_regex(path))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(account.server.server())
            .await;
    }
    let encryption = account.client.encryption();
    let made = encryption.bootstrap_cross_signing(None).await;
    made.expect("cross-signing is set up");
    account
        .server
        .mock_get_members()
        .ok(Vec::new())
        .mount()
        .await;
}

/// How the homeserver answers an encrypted state event.
pub(crate) async fn answer_encrypted(account: &Account, answer: ResponseTemplate) {
    Mock::given(path_regex(r"/state/m\.room\.encrypted/"))
        .and(method("PUT"))
        .respond_with(answer)
        .mount(account.server.server())
        .await;
}

/// A room whose state is encrypted from its creation gets its name after it,
/// encrypted. Where that fails the user is told, and nobody gets the name in
/// the clear (D1093).
#[tokio::test(flavor = "multi_thread")]
async fn a_new_rooms_name_goes_out_encrypted_or_not_at_all() {
    let sent = json!({ "event_id": "$sent" });
    let refusal = json!({ "errcode": "M_FORBIDDEN", "error": "" });
    for (of, answer, named) in [
        (
            "sealed-new",
            ResponseTemplate::new(200).set_body_json(sent),
            true,
        ),
        (
            "sealed-new-refused",
            ResponseTemplate::new(403).set_body_json(refusal),
            false,
        ),
    ] {
        let server = Server::new(first(false), Vec::new());
        let session = Session::new();
        let account = start(of, &server, &[&session]).await;
        can_encrypt(&account).await;
        answer_encrypted(&account, answer).await;
        Mock::given(path_regex("/createRoom$"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "room_id": "!new:hs.test" })),
            )
            .expect(1)
            .mount(account.server.server())
            .await;
        let (done, answer) = create_reply();
        account.command(Command::CreateRoom(CreateRoom {
            name: "Orchard".to_owned(),
            kind: NewRoomKind::Room {
                encrypts: Encrypts::MessagesAndState,
            },
            done,
        }));
        let made = answer.await.expect("an answer").expect("it is created");
        assert_eq!(made.named, named);
        assert_eq!(
            states_sent(&account).await,
            ["m.room.encrypted/m.room.name:"]
        );
        let requests = account.server.server().received_requests().await;
        let told = requests.unwrap_or_default().into_iter();
        let mut told = told.map(|r| String::from_utf8_lossy(&r.body).into_owned());
        assert!(!told.any(|body| body.contains("Orchard")));
        account.stop().await;
    }
}
