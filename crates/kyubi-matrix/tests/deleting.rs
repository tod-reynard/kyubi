// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of finding and deleting many messages
//! (`kyubi_matrix::account::deleting`, D467 and D468) against a homeserver
//! that holds a room's events: the search reads back only as far as it has
//! to and names what it found, each deletion is one request, nothing goes
//! without an agreement or `--yes`, and the edits of a message go with it.

use std::sync::{Arc, Mutex};

use kyubi_core::sweep::{DeleteRefusal, range};
use kyubi_matrix::account::deleting::{
    Answer, Batch, Found, Outcome, Search, Told, Which, Who, run_batch, run_search,
};
use kyubi_matrix::account::moderation::{Failure, stopper};
use kyubi_matrix::account::read_only::{HeldBack, ReadOnly};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UserId};
use matrix_sdk::send_queue::LocalEchoContent;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::mpsc;

const ROOM: &str = "!room:a.example";
const ADA: &str = "@ada:a.example";
const BEN: &str = "@ben:spam.example";
const CLEO: &str = "@cleo:spam.example";
/// The clock of these tests: every event is so many minutes before it.
const NOW: u64 = 1_000_000_000;
const MINUTE: u64 = 60_000;

/// A room's events, the newest first, and what was asked of it.
#[derive(Clone, Default)]
struct Room {
    events: Arc<Mutex<Vec<Value>>>,
    /// The filters the pages were asked for with.
    pages: Arc<Mutex<Vec<Value>>>,
    /// Each deletion: the event, and the request's body.
    deleted: Arc<Mutex<Vec<(String, Value)>>>,
    /// How many deletions are answered with a pause first.
    pauses: Arc<Mutex<u32>>,
    /// Whether the room cannot be read.
    unreadable: Arc<Mutex<bool>>,
}

/// How many events a page of this homeserver has.
const PAGE: usize = 3;

impl Respond for Room {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let path = request.url.path().replace("%24", "$");
        let events = self.events.lock().expect("lock").clone();
        if let Some((_, of)) = path.split_once("/redact/") {
            let mut pauses = self.pauses.lock().expect("lock");
            if *pauses > 0 {
                *pauses -= 1;
                return ResponseTemplate::new(429).set_body_json(json!({
                    "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
                }));
            }
            let of = of.split('/').next().unwrap_or_default();
            let body = serde_json::from_slice(&request.body).unwrap_or_default();
            self.deleted.lock().expect("lock").push((of.into(), body));
            return ok(json!({ "event_id": "$redaction" }));
        }
        if *self.unreadable.lock().expect("lock") {
            return ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
        }
        let query = |name: &str| {
            let mut pairs = request.url.query_pairs();
            pairs.find(|(key, _)| key == name).map(|(_, value)| value)
        };
        assert_eq!(query("dir").as_deref(), Some("b"));
        let filter: Value = query("filter")
            .and_then(|filter| serde_json::from_str(&filter).ok())
            .unwrap_or_default();
        self.pages.lock().expect("lock").push(filter.clone());
        let from: usize = query("from").map_or(0, |from| from.parse().expect("a token"));
        let wanted = |event: &&Value| match filter["senders"].as_array() {
            Some(senders) => senders.contains(&event["sender"]),
            None => true,
        };
        let left: Vec<&Value> = events.iter().filter(wanted).skip(from).collect();
        let mut body = json!({ "start": "0", "chunk": left.iter().take(PAGE).collect::<Vec<_>>() });
        if left.len() > PAGE {
            body["end"] = json!((from + PAGE).to_string());
        }
        ok(body)
    }
}

/// An event `ago` minutes before now.
fn event(id: &str, sender: &str, ago: u64, kind: &str, content: impl Into<Value>) -> Value {
    let content = content.into();
    json!({
        "event_id": id, "sender": sender, "type": kind, "content": content,
        "origin_server_ts": NOW - ago * MINUTE, "room_id": ROOM,
    })
}

fn said(id: &str, sender: &str, ago: u64) -> Value {
    let content = json!({ "msgtype": "m.text", "body": "hello" });
    event(id, sender, ago, "m.room.message", content)
}

fn edited(id: &str, of: &str, sender: &str, ago: u64) -> Value {
    let content = json!({
        "msgtype": "m.text", "body": "* hello",
        "m.new_content": { "msgtype": "m.text", "body": "hello" },
        "m.relates_to": { "rel_type": "m.replace", "event_id": of },
    });
    event(id, sender, ago, "m.room.message", content)
}

struct Fixture {
    _server: MatrixMockServer,
    client: Client,
    keys: Keys,
    gate: ReadOnly,
    room: Room,
}

/// A room of Ada and this account, whose level is `own`, with `events`, the
/// newest first.
async fn fixture(own: i64, events: Vec<Value>) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let me = client.user_id().expect("logged in").to_string();
    let room = Room::default();
    *room.events.lock().expect("lock") = events;
    Mock::given(path_regex(
        r"^/_matrix/client/v3/rooms/[^/]+/(messages|redact/.*)$",
    ))
    .respond_with(room.clone())
    .mount(server.server())
    .await;
    let state = |kind: &str, content: Value| {
        Raw::new(&json!({
            "type": kind, "state_key": "", "content": content, "sender": ADA,
            "event_id": format!("${kind}"), "origin_server_ts": 1,
        }))
        .expect("an event")
        .cast_unchecked()
    };
    let builder = JoinedRoomBuilder::new(id())
        .add_state_event(state(
            "m.room.create",
            json!({ "creator": ADA, "room_version": "10" }),
        ))
        .add_state_event(state(
            "m.room.power_levels",
            json!({ "users": { ADA: 100, me.as_str(): own } }),
        ));
    server.sync_room(&client, builder).await;
    let keys = Keys::default();
    Fixture {
        _server: server,
        gate: ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None),
        client,
        keys,
        room,
    }
}

fn id() -> &'static RoomId {
    <&RoomId>::try_from(ROOM).expect("room ID")
}

impl Fixture {
    fn person(&self, user: &str) -> Who {
        Who::User(self.keys.user(&UserId::parse(user).expect("user ID")))
    }

    fn search(&self, who: Vec<Who>, past: Option<&str>, last: Option<&str>) -> Search {
        let all = past.is_none() && last.is_none();
        Search {
            rooms: vec![self.keys.room(id())],
            who,
            range: range(past, last, all, NOW).expect("a range"),
            types: Vec::new(),
        }
    }

    async fn found(&self, search: &Search) -> Outcome {
        let (told, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        run_search(&self.client, &self.keys, &self.gate, search, stop, &told).await;
        drop(told);
        let mut outcome = None;
        while let Some(told) = heard.recv().await {
            if let Told::Over(over) = told {
                outcome = Some(over);
            }
        }
        outcome.expect("the search says when it is over")
    }

    async fn delete(&self, list: Vec<Which>, agreed: Option<usize>, yes: bool) -> Vec<Answer> {
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let batch = Batch {
            list,
            reason: Reason::given("spam"),
            agreed,
            yes,
            unasked: Vec::new(),
        };
        run_batch(&self.client, &self.keys, &self.gate, &batch, stop, &answers).await;
        drop(answers);
        let mut all = Vec::new();
        while let Some((at, answer)) = heard.recv().await {
            assert_eq!(at, all.len(), "in the list's order");
            all.push(answer);
        }
        all
    }

    /// The events that were deleted since the last call, in order.
    fn deleted(&self) -> Vec<String> {
        let deleted = std::mem::take(&mut *self.room.deleted.lock().expect("lock"));
        deleted.into_iter().map(|(event, _)| event).collect()
    }
}

fn which(found: &[Found]) -> Vec<Which> {
    found.iter().cloned().map(Which::Found).collect()
}

/// Ben's and Cleo's messages, an edit, a reaction, a topic, a deleted
/// message and a message of Ada's.
fn busy() -> Vec<Value> {
    let mut deleted = event("$gone", BEN, 4, "m.room.message", json!({}));
    deleted["unsigned"] = json!({ "redacted_because": {} });
    let mut topic = event("$topic", BEN, 6, "m.room.topic", json!({ "topic": "x" }));
    topic["state_key"] = json!("");
    let reaction = json!({ "m.relates_to": {
        "rel_type": "m.annotation", "event_id": "$ada", "key": "+",
    } });
    vec![
        said("$ben3", BEN, 1),
        edited("$ben1-edit", "$ben1", BEN, 2),
        said("$ada", ADA, 3),
        deleted,
        event("$reaction", BEN, 5, "m.reaction", reaction),
        topic,
        said("$cleo", CLEO, 7),
        said("$ben2", BEN, 8),
        said("$ben1", BEN, 90),
    ]
}

/// Everybody of a server by a pattern, back to the beginning: messages and
/// their edits, the edits last, and neither a reaction, a setting, a
/// deleted message nor somebody else's. Agreed to, each is one request with
/// the reason.
#[tokio::test]
async fn what_a_pattern_finds_is_deleted_one_by_one() {
    let f = fixture(50, busy()).await;
    let who = vec![Who::Pattern("@*:spam.example".to_owned())];
    let outcome = f.found(&f.search(who, None, None)).await;
    assert_eq!(outcome.missed, []);
    assert_eq!(outcome.found.len(), 5);
    assert!(outcome.found.iter().all(|found| found.refused.is_none()));
    let edits: Vec<bool> = outcome.found.iter().map(|found| found.edit).collect();
    assert_eq!(edits, [false, false, false, false, true]);
    let mut ids: Vec<&str> = outcome.senders.iter().map(|s| s.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, [BEN, CLEO]);

    // Nobody agreed, and there was no `--yes`.
    assert_eq!(
        f.delete(which(&outcome.found), None, false).await,
        [Answer::Asks; 5]
    );
    assert_eq!(f.deleted(), <[String; 0]>::default());

    *f.room.pauses.lock().expect("lock") = 1;
    let answers = f.delete(which(&outcome.found), Some(5), false).await;
    assert_eq!(answers, [Answer::Done; 5]);
    let deleted = f.room.deleted.lock().expect("lock").clone();
    assert!(deleted.iter().all(|(_, body)| body["reason"] == "spam"));
    let mut order = f.deleted();
    assert_eq!(order.pop().as_deref(), Some("$ben1-edit"));
    order.sort_unstable();
    assert_eq!(order, ["$ben1", "$ben2", "$ben3", "$cleo"]);
}

/// One person named whole: the homeserver is asked for their events alone.
/// The last two are messages, whatever stands between them.
#[tokio::test]
async fn the_last_two_of_one_person() {
    let f = fixture(50, busy()).await;
    let search = f.search(vec![f.person(BEN)], None, Some("2"));
    let outcome = f.found(&search).await;
    let messages: Vec<u64> = outcome.found.iter().map(|found| found.at_ms).collect();
    assert_eq!(messages, [NOW - MINUTE, NOW - 8 * MINUTE]);
    let pages = f.room.pages.lock().expect("lock").clone();
    assert!(pages.iter().all(|filter| filter["senders"] == json!([BEN])));
}

/// The past hour leaves out what is older, and `*` names everybody.
#[tokio::test]
async fn the_past_hour_of_everybody() {
    let f = fixture(50, busy()).await;
    let search = f.search(vec![Who::Pattern("*".to_owned())], Some("1h"), None);
    let outcome = f.found(&search).await;
    let messages = outcome.found.iter().filter(|found| !found.edit);
    let ago: Vec<u64> = messages.map(|found| (NOW - found.at_ms) / MINUTE).collect();
    assert_eq!(ago, [1, 3, 7, 8]);
}

/// Named types find what is no message, and only that.
#[tokio::test]
async fn a_type_finds_reactions() {
    let f = fixture(50, busy()).await;
    let search = Search {
        types: vec!["m.reaction".to_owned()],
        ..f.search(vec![Who::Pattern("*".to_owned())], None, None)
    };
    let outcome = f.found(&search).await;
    assert_eq!(
        f.delete(which(&outcome.found), None, true).await,
        [Answer::Done]
    );
    assert_eq!(f.deleted(), ["$reaction"]);
}

/// A room the user keeps read-only (D350) is not read for a deletion, and
/// one that becomes so in the middle of one keeps the rest.
#[tokio::test]
async fn a_read_only_room_keeps_its_messages() {
    let mut f = fixture(50, busy()).await;
    let search = f.search(vec![Who::Pattern("*".to_owned())], None, None);
    let found = f.found(&search).await.found;
    f.room.pages.lock().expect("lock").clear();
    let held_back = Failure::HeldBack(HeldBack::ReadOnly);

    // Read-only from the third question on.
    let (route, mut lookups) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        let mut asked = 0;
        while let Some(request) = lookups.recv().await {
            if let Some(lookup) = request.into_lookup() {
                asked += 1;
                let values = vec![Some(json!(asked > 2)); lookup.keys.len()];
                let _gone = lookup.reply.send(values);
            }
        }
    });
    let (client, keys) = (f.client.clone(), f.keys.clone());
    f.gate = ReadOnly::new(client, keys, AcctId::new_random(), Some(route));
    let answers = f.delete(which(&found), Some(found.len()), false).await;
    assert_eq!(answers[..2], [Answer::Done; 2]);
    assert!(answers[2..].iter().all(|a| *a == Answer::Failed(held_back)));
    assert!(answers.len() > 2 && f.deleted().len() == 2);

    let outcome = f.found(&search).await;
    assert_eq!(outcome.missed, [(search.rooms[0], held_back)]);
    assert_eq!(
        f.room.pages.lock().expect("lock").len(),
        0,
        "nothing is read"
    );
}

/// An edit of an own message that waits for the connection goes with the
/// message: sent later, it would bring the text back. An edit of another
/// message goes on waiting.
#[tokio::test]
async fn an_edit_that_waits_goes_with_its_message() {
    let mine = "@example:localhost";
    let f = fixture(0, vec![said("$mine", mine, 1), said("$other", mine, 2)]).await;
    assert_eq!(f.client.user_id().map(UserId::as_str), Some(mine));
    f.client.send_queue().set_enabled(false).await;
    let queue = f.client.get_room(id()).expect("the room").send_queue();
    for of in ["$mine", "$other"] {
        let edit = json!({
            "msgtype": "m.text", "body": "* better",
            "m.new_content": { "msgtype": "m.text", "body": "better" },
            "m.relates_to": { "rel_type": "m.replace", "event_id": of },
        });
        let edit = Raw::new(&edit).expect("an edit").cast_unchecked();
        let kind = "m.room.message".to_owned();
        queue.send_raw(edit, kind).await.expect("the edit waits");
    }

    let search = f.search(vec![f.person(mine)], None, Some("1"));
    let found = f.found(&search).await.found;
    assert_eq!(
        f.delete(which(&found), Some(1), false).await,
        [Answer::Done]
    );
    assert_eq!(f.deleted(), ["$mine"]);
    let (waiting, _updates) = queue.subscribe().await.expect("the queue");
    let [left] = &waiting[..] else {
        panic!("one edit is left, not {}", waiting.len());
    };
    let LocalEchoContent::Event {
        serialized_event, ..
    } = &left.content
    else {
        panic!("an event");
    };
    assert!(serialized_event.raw().0.json().get().contains("$other"));
}

/// Without the power to delete others' messages they are listed as such,
/// and nothing is sent, not even with `--yes`.
#[tokio::test]
async fn without_the_power_only_own_messages_go() {
    let f = fixture(0, Vec::new()).await;
    let me = f.client.user_id().expect("logged in").to_string();
    *f.room.events.lock().expect("lock") = vec![said("$mine", &me, 1), said("$ben", BEN, 2)];
    let search = f.search(vec![Who::Pattern("*".to_owned())], None, None);
    let outcome = f.found(&search).await;
    let refused: Vec<_> = outcome.found.iter().map(|found| found.refused).collect();
    assert_eq!(refused, [None, Some(DeleteRefusal::NotAllowed)]);
    let answers = f.delete(which(&outcome.found), None, true).await;
    let not_allowed = Answer::Refused(DeleteRefusal::NotAllowed);
    assert_eq!(answers, [Answer::Done, not_allowed]);
    assert_eq!(f.deleted(), ["$mine"]);
}

/// A room that cannot be read is said, and a search that was stopped sends
/// nothing more.
#[tokio::test]
async fn a_room_that_cannot_be_read_is_named() {
    let f = fixture(50, busy()).await;
    let search = f.search(vec![Who::Pattern("*".to_owned())], None, None);
    *f.room.unreadable.lock().expect("lock") = true;
    let outcome = f.found(&search).await;
    assert_eq!(outcome.found, []);
    assert_eq!(outcome.missed, [(search.rooms[0], Failure::Unreadable)]);

    *f.room.unreadable.lock().expect("lock") = false;
    let (told, mut heard) = mpsc::unbounded_channel();
    let (stopper, stop) = stopper();
    stopper.stop();
    run_search(&f.client, &f.keys, &f.gate, &search, stop, &told).await;
    assert_eq!(heard.recv().await, Some(Told::Over(Outcome::default())));
    assert_eq!(f.room.pages.lock().expect("lock").len(), 0);
}
