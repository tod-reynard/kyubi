// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what several rooms are set to and of the changes of them that
//! were agreed to as one list (`kyubi_matrix::account::several_rooms`, D1020
//! and D1021) against a homeserver that holds the rooms' state: a room that
//! is not as the list showed it gets nothing, what the list did not warn of
//! is not sent, and an event keeps what others wrote in it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{EditRefusal, History, Warning};
use kyubi_core::several_rooms::{
    Agreement, Edited, Fate, Held, Plan, Row, Setting, Subject, Value, held_in, plan, state_of,
};
use kyubi_matrix::account::actor::Busy;
use kyubi_matrix::account::moderation::{Failure, Moderation, ModerationCommand, Stopper, stopper};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::reach::Reaches;
use kyubi_matrix::account::read_only::{HeldBack, ReadOnly};
use kyubi_matrix::account::room_admin::{EditAnswer, LevelName, Question};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::several_rooms::{
    Forbidden, LeftWhy, LineAnswer, Names, RoomRead, RoomRun, SeveralRead, Warnings, run_several,
};
use kyubi_matrix::account::steer::Turns;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::RoomId;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value as Json, json};
use tokio::sync::mpsc;

const ONE: &str = "!one:a.example";
const TWO: &str = "!two:a.example";
const DEN: &str = "!den:a.example";
const LAIR: &str = "!lair:a.example";
const ADA: &str = "@ada:a.example";

const TOPIC: Setting = Setting::Topic;

type State = BTreeMap<(String, String, String), Json>;

/// The rooms as a homeserver holds them, and what it was asked to write.
#[derive(Clone, Default)]
struct Homeserver {
    state: Arc<Mutex<State>>,
    sent: Arc<Mutex<Vec<(String, String, Json)>>>,
    /// The rooms in the public list.
    listed: Arc<Mutex<Vec<String>>>,
    /// How many writes are answered with a pause first, and what somebody
    /// else sets meanwhile: room, type, content.
    pauses: Arc<Mutex<Vec<(String, String, Json)>>>,
    /// Event types whose content cannot be read.
    broken: Arc<Mutex<Vec<String>>>,
}

impl Respond for Homeserver {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let parts: Vec<String> = request
            .url
            .path()
            .split('/')
            .skip_while(|part| !matches!(*part, "rooms" | "room"))
            .skip(1)
            .map(|part| part.replace("%21", "!").replace("%3A", ":"))
            .collect();
        let part = |at: usize| parts.get(at).cloned().unwrap_or_default();
        let ok = |body: Json| ResponseTemplate::new(200).set_body_json(body);
        let room = part(0);
        if request.method.as_str() == "GET" {
            if part(1).is_empty() {
                let listed = self.listed.lock().expect("lock").contains(&room);
                return ok(json!({ "visibility": if listed { "public" } else { "private" } }));
            }
            if self.broken.lock().expect("lock").contains(&part(2)) {
                return ResponseTemplate::new(500);
            }
            let key = (room, part(2), part(3));
            return match self.state.lock().expect("lock").get(&key) {
                Some(content) => ok(content.clone()),
                None => ResponseTemplate::new(404)
                    .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
            };
        }
        if let Some((room, kind, content)) = self.pauses.lock().expect("lock").pop() {
            self.set(&room, &kind, content);
            return ResponseTemplate::new(429).set_body_json(json!({
                "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
            }));
        }
        let body: Json = serde_json::from_slice(&request.body).unwrap_or_default();
        let kind = if part(1).is_empty() {
            let mut listed = self.listed.lock().expect("lock");
            listed.retain(|held| *held != room);
            if body["visibility"] == "public" {
                listed.push(room.clone());
            }
            "list".to_owned()
        } else {
            self.set(&room, &part(2), body.clone());
            part(2)
        };
        self.sent.lock().expect("lock").push((room, kind, body));
        ok(json!({ "event_id": "$sent" }))
    }
}

impl Homeserver {
    fn set(&self, room: &str, kind: &str, content: Json) {
        self.set_of(room, kind, "", content);
    }

    fn set_of(&self, room: &str, kind: &str, key: &str, content: Json) {
        let key = (room.to_owned(), kind.to_owned(), key.to_owned());
        self.state.lock().expect("lock").insert(key, content);
    }

    fn get(&self, room: &str, kind: &str) -> Json {
        let key = (room.to_owned(), kind.to_owned(), String::new());
        let state = self.state.lock().expect("lock");
        state.get(&key).cloned().unwrap_or_default()
    }

    /// What was written since the last call: room, type, content.
    fn sent(&self) -> Vec<(String, String, Json)> {
        std::mem::take(&mut *self.sent.lock().expect("lock"))
    }

    fn events(&self, room: &str) -> Vec<Json> {
        let state = self.state.lock().expect("lock");
        let of = state.iter().filter(|((held, ..), _)| held == room);
        of.enumerate()
            .map(|(at, ((_, kind, key), content))| {
                json!({
                    "type": kind, "state_key": key, "content": content,
                    "sender": if kind == "m.room.member" { key } else { ADA },
                    "event_id": format!("$event{at}"), "origin_server_ts": 1, "room_id": room,
                })
            })
            .collect()
    }

    /// A room Ada made, in which this account has `level`.
    fn room(&self, room: &str, own: &str, level: i64) {
        self.set(
            room,
            "m.room.create",
            json!({ "creator": ADA, "room_version": "10" }),
        );
        self.set(
            room,
            "m.room.power_levels",
            json!({
                "users": { ADA: 100, own: level },
                "events": { "m.room.power_levels": 50, "org.kept": 10 },
                "org.unknown": "kept",
            }),
        );
        self.set(room, "m.room.join_rules", json!({ "join_rule": "invite" }));
        self.set_of(room, "m.room.member", own, json!({ "membership": "join" }));
    }

    /// A space Ada made that lists `rooms`.
    fn space(&self, space: &str, own: &str, rooms: &[&str]) {
        self.room(space, own, 50);
        self.set(
            space,
            "m.room.create",
            json!({ "creator": ADA, "room_version": "10", "type": "m.space" }),
        );
        for room in rooms {
            self.set_of(
                space,
                "m.space.child",
                room,
                json!({ "via": ["a.example"] }),
            );
        }
    }
}

struct Fixture {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    gate: ReadOnly,
    held: Homeserver,
    names: Names,
}

/// Two rooms in which this account is a moderator, and whatever `more` adds.
async fn fixture(more: impl FnOnce(&Homeserver, &str)) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_string();
    let held = Homeserver::default();
    held.room(ONE, &own, 50);
    held.room(TWO, &own, 50);
    more(&held, &own);
    Mock::given(path_regex(
        r"^/_matrix/client/v3/(rooms/[^/]+/state/.*|directory/list/room/.*)$",
    ))
    .respond_with(held.clone())
    .mount(server.server())
    .await;
    let keys = Keys::default();
    let f = Fixture {
        gate: ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None),
        server,
        client,
        keys,
        held,
        names: Names::default(),
    };
    for room in [ONE, TWO, DEN, LAIR] {
        if f.held.get(room, "m.room.create") != Json::Null {
            f.sync(room).await;
        }
    }
    f
}

fn id(room: &str) -> &RoomId {
    <&RoomId>::try_from(room).expect("room ID")
}

impl Fixture {
    /// Brings all of a room's state to the account.
    async fn sync(&self, room: &str) {
        let mut builder = JoinedRoomBuilder::new(id(room));
        for event in self.held.events(room) {
            let event: Raw<AnySyncStateEvent> =
                Raw::new(&event).expect("an event").cast_unchecked();
            builder = builder.add_state_event(event);
        }
        self.server.sync_room(&self.client, builder).await;
    }

    fn key(&self, room: &str) -> RoomKey {
        self.keys.room(id(room))
    }

    fn moderation(&self) -> Moderation {
        let (events, _heard) = mpsc::unbounded_channel();
        let acct = AcctId::new_random();
        let profile = OwnUsers::new().profile("default");
        let reaches = Reaches::new(acct, Some(profile), self.keys.clone());
        Moderation::new(
            self.client.clone(),
            acct,
            self.keys.clone(),
            (self.gate.clone(), reaches),
            events,
            Busy::default(),
            Turns::default(),
        )
    }

    /// Follows rooms as a page does.
    fn follow(
        &self,
        page: &mut Moderation,
        rooms: &[&str],
    ) -> mpsc::UnboundedReceiver<SeveralRead> {
        let (answers, heard) = mpsc::unbounded_channel();
        page.command(ModerationCommand::FollowSeveral {
            rooms: rooms.iter().map(|room| self.key(room)).collect(),
            names: self.names.clone(),
            answers,
        });
        heard
    }

    /// Reads rooms as the page does, with what the homeserver is asked for.
    async fn read(&self, rooms: &[&str]) -> Vec<RoomRead> {
        let mut page = self.moderation();
        let mut heard = self.follow(&mut page, rooms);
        let mut read: Vec<RoomRead> = Vec::new();
        loop {
            let news = heard.recv().await.expect("a reading");
            for room in news.rooms {
                read.retain(|held| held.room != room.room);
                read.push(room);
            }
            if !news.asking {
                read.sort_by_key(|room| rooms.iter().position(|r| self.key(r) == room.room));
                return read;
            }
        }
    }

    fn level(&self, kind: &str) -> Setting {
        self.names.level_setting(&LevelName::Event(kind.into()))
    }

    fn topic(&self, topic: &str) -> Value {
        Value::Other(self.names.topic_number(topic))
    }

    /// The list of changes of `edits`, as the page makes it, and what it
    /// warns of in each room.
    fn list(&self, read: &[RoomRead], edits: &[(Setting, Value)]) -> (Plan, Vec<RoomRun>) {
        let levels: Vec<LevelName> = edits
            .iter()
            .filter_map(|(setting, _)| self.names.level(*setting))
            .chain([LevelName::UsersDefault])
            .collect();
        let facts: Vec<_> = read.iter().map(|r| r.facts(&self.names, &levels)).collect();
        let rows = || -> Vec<Row> {
            edits
                .iter()
                .map(|(setting, new)| Row {
                    subject: Subject {
                        setting: *setting,
                        only_rooms: false,
                    },
                    edited: Some(Edited {
                        new: *new,
                        allowed: read
                            .iter()
                            .filter(|r| r.allows(&self.names, *setting, *new).is_ok())
                            .map(|r| r.room.0)
                            .collect(),
                        left_out: Vec::new(),
                    }),
                })
                .collect()
        };
        let runs = plan(&facts, &rows())
            .agreed()
            .into_iter()
            .map(|changes| {
                let read = read
                    .iter()
                    .find(|r| r.room.0 == changes.room())
                    .expect("a room that was read");
                let new: Vec<_> = changes.lines().iter().map(|l| (l.setting, l.new)).collect();
                RoomRun {
                    warnings: read.warnings(&self.names, &new),
                    changes,
                }
            })
            .collect();
        (plan(&facts, &rows()), runs)
    }

    async fn run(&self, runs: Vec<RoomRun>) -> Vec<LineAnswer> {
        let (_stopper, stop) = stopper();
        self.run_with(runs, stop).await
    }

    async fn run_with(
        &self,
        runs: Vec<RoomRun>,
        stop: kyubi_matrix::account::steer::Stop,
    ) -> Vec<LineAnswer> {
        let (answers, mut heard) = mpsc::unbounded_channel();
        run_several(
            &self.client,
            &self.keys,
            &self.gate,
            &self.names,
            runs,
            stop,
            answers,
        )
        .await;
        let mut all = Vec::new();
        while let Some(answer) = heard.recv().await {
            all.push(answer);
        }
        all.sort_by_key(|(at, _)| *at);
        let places: Vec<usize> = all.iter().map(|(at, _)| *at).collect();
        assert_eq!(places, (0..all.len()).collect::<Vec<_>>(), "each line once");
        all.into_iter().map(|(_, answer)| answer).collect()
    }
}

const DONE: LineAnswer = LineAnswer::Edit(EditAnswer::Done);

fn fates(plan: &Plan) -> Vec<Fate> {
    plan.pairs().iter().map(|pair| pair.fate).collect()
}

/// One topic for two rooms is one request for each, over the event there is;
/// a room that has it already gets none.
#[tokio::test]
async fn one_topic_for_rooms_that_differ() {
    let f = fixture(|held, own| {
        held.room(DEN, own, 50);
        held.set(
            ONE,
            "m.room.topic",
            json!({ "topic": "old", "org.kept": 1 }),
        );
        held.set(DEN, "m.room.topic", json!({ "topic": "  new " }));
    })
    .await;
    let read = f.read(&[ONE, TWO, DEN]).await;
    let (plan, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    assert_eq!(fates(&plan), [Fate::Change, Fate::Change, Fate::Same]);
    assert_eq!(f.run(runs).await, [DONE, DONE]);
    let sent = f.held.sent();
    let rooms: Vec<_> = sent
        .iter()
        .map(|(room, kind, _)| (&**room, &**kind))
        .collect();
    assert_eq!(rooms, [(ONE, "m.room.topic"), (TWO, "m.room.topic")]);
    assert_eq!(sent[0].2["topic"], "new");
    assert_eq!(sent[0].2["org.kept"], 1);
}

/// In a room whose state is encrypted a topic never leaves in the clear, and
/// one that this account can't read stops the room. The next room gets its
/// own either way (D1092).
#[tokio::test]
async fn an_encrypted_topic_is_not_replaced_in_the_clear() {
    let f = fixture(|held, _| {
        held.set(
            ONE,
            "m.room.encryption",
            json!({
                "algorithm": "m.megolm.v1.aes-sha2",
                "io.element.msc4362.encrypt_state_events": true,
            }),
        );
    })
    .await;
    let read = f.read(&[ONE, TWO]).await;
    assert_eq!(
        read.iter().map(|r| r.sealed).collect::<Vec<_>>(),
        [true, false]
    );
    let edits = [(TOPIC, f.topic("new"))];
    let clear = |f: &Fixture| {
        let sent = f.held.sent().into_iter();
        sent.filter(|(_, kind, _)| kind == "m.room.topic")
            .map(|(room, ..)| room)
            .collect::<Vec<_>>()
    };
    let (_, runs) = f.list(&read, &edits);
    assert_eq!(f.run(runs).await[1], DONE);
    assert_eq!(clear(&f), [TWO]);

    let (_, runs) = f.list(&read[..1], &edits);
    let locked = json!({
        "type": "m.room.encrypted", "state_key": "m.room.topic:", "sender": ADA,
        "event_id": "$locked", "origin_server_ts": 1, "room_id": ONE,
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg",
            "session_id": "a session this account has no key of",
        },
    });
    f.held
        .set_of(ONE, "m.room.encrypted", "m.room.topic:", locked);
    assert_eq!(f.run(runs).await, [LineAnswer::Left(LeftWhy::Unread)]);
    assert_eq!(clear(&f), Vec::<String>::new());
}

/// Somebody changed one of a room's values since the list was made: nothing
/// goes to that room, not the other change either, and the next room gets
/// its own.
#[tokio::test]
async fn a_room_that_changed_since_is_left_alone() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE, TWO]).await;
    let history = Value::History(History::Joined);
    let (_, runs) = f.list(
        &read,
        &[(TOPIC, f.topic("new")), (Setting::History, history)],
    );
    f.held.set(
        ONE,
        "m.room.history_visibility",
        json!({ "history_visibility": "invited" }),
    );
    let left = LineAnswer::Left(LeftWhy::Another);
    assert_eq!(f.run(runs).await, [left.clone(), left, DONE, DONE]);
    assert!(f.held.sent().iter().all(|(room, ..)| room == TWO));
}

/// A value that is the new one by now is done and gets no request, and what
/// cannot be read stops the room.
#[tokio::test]
async fn done_already_and_unread() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let edits = [(TOPIC, f.topic("new"))];
    let (_, runs) = f.list(&read, &edits);
    f.held.set(ONE, "m.room.topic", json!({ "topic": "new" }));
    assert_eq!(f.run(runs).await, [DONE]);
    let (_, runs) = f.list(&read, &edits);
    f.held
        .broken
        .lock()
        .expect("lock")
        .push("m.room.topic".into());
    assert_eq!(f.run(runs).await, [LineAnswer::Left(LeftWhy::Unread)]);
    assert_eq!(f.held.sent(), []);
}

/// What somebody else sets while the homeserver wants a pause is not
/// written over.
#[tokio::test]
async fn a_change_during_a_pause_stays() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE, TWO]).await;
    let (_, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    let theirs = (
        ONE.to_owned(),
        "m.room.topic".to_owned(),
        json!({ "topic": "theirs" }),
    );
    f.held.pauses.lock().expect("lock").push(theirs);
    let left = LineAnswer::Left(LeftWhy::Another);
    assert_eq!(f.run(runs).await, [left, DONE]);
    assert_eq!(f.held.get(ONE, "m.room.topic")["topic"], "theirs");
}

/// A room's permissions go last and in one event that keeps the rest of it.
#[tokio::test]
async fn permissions_are_one_event_and_last() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let edits = [
        (f.level("m.room.name"), Value::Level(25)),
        (f.level("m.room.pinned_events"), Value::Level(0)),
        (TOPIC, f.topic("new")),
    ];
    let (_, runs) = f.list(&read, &edits);
    assert_eq!(runs[0].warnings.settings.len(), 0);
    let asked = runs[0].warnings.levels.clone();
    assert!(
        matches!(asked, Some(Question::Levels { opens, own_falls: false, .. })
            if opens == [LevelName::Event("m.room.pinned_events".into())])
    );
    let mut expected = f.held.get(ONE, "m.room.power_levels");
    expected["events"]["m.room.name"] = json!(25);
    expected["events"]["m.room.pinned_events"] = json!(0);
    assert_eq!(f.run(runs).await, [DONE, DONE, DONE]);
    let sent = f.held.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1, "m.room.topic");
    assert_eq!(sent[1].2, expected);
}

/// What the new permissions would open is judged with all of them, and what
/// the list did not show is not sent: the lines say so.
#[tokio::test]
async fn what_the_list_did_not_warn_of_is_not_sent() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let name = f.level("m.room.name");
    let edits = [(name, Value::Level(0)), (Setting::Listed, Value::On(true))];
    let (_, mut runs) = f.list(&read, &edits);
    assert!(runs[0].warnings.levels.is_some());
    runs[0].warnings = Warnings::default();
    let answers = f.run(runs).await;
    let asks = |answer: &LineAnswer| matches!(answer, LineAnswer::Edit(EditAnswer::Asks(_)));
    assert_eq!(answers.iter().filter(|a| asks(a)).count(), 1);
    assert_eq!(answers.iter().filter(|a| **a == DONE).count(), 1);
    let sent = f.held.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, "list");
}

/// The warnings of settings are the view's for one room.
#[tokio::test]
async fn settings_warn_as_for_one_room() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let new = [
        (Setting::Encryption, Value::On(true)),
        (Setting::Join, Value::Join(JoinRule::Public)),
        (Setting::History, Value::History(History::World)),
        (Setting::Listed, Value::On(true)),
    ];
    let warnings = read[0].warnings(&f.names, &new);
    let of: Vec<_> = warnings.settings.iter().map(|(_, w)| *w).collect();
    assert_eq!(
        of,
        [
            Warning::CannotUndo,
            Warning::AnyoneJoins,
            Warning::AnyoneReads
        ]
    );
    assert!(warnings.levels.is_none());
}

/// Where the account is nobody in particular it may change nothing, and the
/// reason names the level that takes.
#[tokio::test]
async fn a_member_may_change_nothing() {
    let f = fixture(|held, own| held.room(DEN, own, 0)).await;
    let read = f.read(&[ONE, DEN]).await;
    let new = f.topic("new");
    assert_eq!(
        read[1].allows(&f.names, TOPIC, new),
        Err(Forbidden::Level(50))
    );
    let (plan, runs) = f.list(&read, &[(TOPIC, new)]);
    assert!(matches!(fates(&plan)[..], [Fate::Change, Fate::Cannot(_)]));
    assert_eq!(f.run(runs).await, [DONE]);
    assert!(f.held.sent().iter().all(|(room, ..)| room == ONE));
}

/// An entry above the account's own power is not its to change, nor may one
/// be set there.
#[tokio::test]
async fn a_level_above_ones_own() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let name = f.level("m.room.name");
    let refused = read[0].allows(&f.names, name, Value::Level(100));
    assert!(matches!(refused, Err(Forbidden::Entry(_))));
    assert_eq!(read[0].allows(&f.names, name, Value::Level(0)), Ok(()));
}

/// "Members of its spaces" names the spaces the list named. If the room is
/// in others by the time it is sent, it is left alone.
#[tokio::test]
async fn a_rule_lets_in_the_spaces_that_were_shown() {
    let rule = (Setting::Join, Value::Join(JoinRule::Restricted));
    let f = fixture(|held, own| {
        held.space(DEN, own, &[ONE]);
        held.space(LAIR, own, &[]);
    })
    .await;
    let read = f.read(&[ONE, TWO]).await;
    let (plan, runs) = f.list(&read, &[rule]);
    assert!(matches!(fates(&plan)[..], [Fate::Change, Fate::Cannot(_)]));
    let shown = plan.pairs()[0].let_in.expect("a set of spaces");
    assert_eq!(f.names.rooms(shown), [f.key(DEN)]);
    assert_eq!(f.run(runs).await, [DONE]);
    let written = json!({
        "join_rule": "restricted",
        "allow": [{ "type": "m.room_membership", "room_id": DEN }],
    });
    assert_eq!(f.held.sent()[0].2, written);

    f.held
        .set(ONE, "m.room.join_rules", json!({ "join_rule": "invite" }));
    let (_, runs) = f.list(&read, &[rule]);
    f.held
        .set_of(LAIR, "m.space.child", ONE, json!({ "via": ["a.example"] }));
    f.sync(LAIR).await;
    assert_eq!(f.run(runs).await, [LineAnswer::Left(LeftWhy::Spaces)]);
    assert_eq!(f.held.sent(), []);
}

/// A rule that lets people in by something Kyubi does not know is not known.
#[tokio::test]
async fn an_unknown_entry_of_a_rule_is_unread() {
    let f = fixture(|held, _| {
        let allow = json!([
            { "type": "m.room_membership", "room_id": DEN },
            { "type": "org.example.club", "club": "chess" },
        ]);
        held.set(
            ONE,
            "m.room.join_rules",
            json!({ "join_rule": "restricted", "allow": allow }),
        );
    })
    .await;
    let read = f.read(&[ONE]).await;
    let facts = read[0].facts(&f.names, &[]);
    let subject = Subject {
        setting: Setting::Join,
        only_rooms: false,
    };
    assert_eq!(held_in(&facts, subject), Held::Unread);
}

/// A cancel ends it before the next request, and every line is told.
#[tokio::test]
async fn a_cancel_tells_every_line() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE, TWO]).await;
    let (_, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    let (stopper, stop): (Stopper, _) = stopper();
    stopper.stop();
    let stopped = LineAnswer::Edit(EditAnswer::Failed(Failure::Stopped));
    assert_eq!(f.run_with(runs, stop).await, [stopped.clone(), stopped]);
    assert_eq!(f.held.sent(), []);
}

/// In a room the user keeps read-only (D350) nothing is changed, and the
/// next room gets its own.
#[tokio::test]
async fn a_read_only_room_is_left_alone() {
    let mut f = fixture(|_, _| {}).await;
    let (route, mut lookups) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = lookups.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let _gone = lookup
                    .reply
                    .send(vec![Some(json!(true)); lookup.keys.len()]);
            }
        }
    });
    f.gate = ReadOnly::new(
        f.client.clone(),
        f.keys.clone(),
        AcctId::new_random(),
        Some(route),
    );
    let read = f.read(&[ONE]).await;
    let (_, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    let held_back = Failure::HeldBack(HeldBack::ReadOnly);
    let expected = LineAnswer::Edit(EditAnswer::Failed(held_back));
    assert_eq!(f.run(runs).await, [expected]);
    assert_eq!(f.held.sent(), []);
}

/// Encryption is turned on by the SDK's own request, once for each room that
/// has none.
#[tokio::test]
async fn encryption_is_turned_on() {
    let f = fixture(|_, _| {}).await;
    for room in [ONE, TWO] {
        let mut levels = f.held.get(room, "m.room.power_levels");
        levels["events"]["m.room.encryption"] = json!(50);
        f.held.set(room, "m.room.power_levels", levels);
        f.sync(room).await;
    }
    let read = f.read(&[ONE, TWO]).await;
    let (plan, runs) = f.list(&read, &[(Setting::Encryption, Value::On(true))]);
    assert_eq!(fates(&plan), [Fate::Change, Fate::Change]);
    let warned = [(Setting::Encryption, Warning::CannotUndo)];
    assert!(runs.iter().all(|r| r.warnings.settings == warned));
    let f = Arc::new(f);
    let run = tokio::spawn({
        let f = Arc::clone(&f);
        async move { f.run(runs).await }
    });
    // The SDK waits until the sync brings what it wrote.
    for room in [ONE, TWO] {
        while f.held.get(room, "m.room.encryption") == Json::Null {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        f.sync(room).await;
    }
    assert_eq!(run.await.expect("it ran"), [DONE, DONE]);
    let sent = f.held.sent();
    assert_eq!(sent.len(), 2);
    let algorithm = |(.., content): &(_, _, Json)| content["algorithm"].clone();
    assert!(sent.iter().all(|s| algorithm(s) == "m.megolm.v1.aes-sha2"));
}

/// While the user has it paused nothing is sent, and what somebody else set
/// meanwhile stays.
#[tokio::test]
async fn a_paused_run_reads_again() {
    let f = Arc::new(fixture(|_, _| {}).await);
    let read = f.read(&[ONE, TWO]).await;
    let (_, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    let (stopper, stop): (Stopper, _) = stopper();
    stopper.hold();
    let run = tokio::spawn({
        let f = Arc::clone(&f);
        async move { f.run_with(runs, stop).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(f.held.sent(), []);
    f.held
        .set(ONE, "m.room.topic", json!({ "topic": "theirs" }));
    stopper.go_on();
    let left = LineAnswer::Left(LeftWhy::Another);
    assert_eq!(run.await.expect("it ran"), [left, DONE]);
    assert_eq!(f.held.get(ONE, "m.room.topic")["topic"], "theirs");
}

/// What a permission opens can change after the list was made: here everyone
/// got the level that is set. The list did not say so, and nothing is sent.
#[tokio::test]
async fn a_level_that_opens_more_by_now_is_not_sent() {
    let f = fixture(|_, _| {}).await;
    let read = f.read(&[ONE]).await;
    let (_, runs) = f.list(&read, &[(f.level("m.room.name"), Value::Level(20))]);
    assert!(runs[0].warnings.is_empty());
    let mut levels = f.held.get(ONE, "m.room.power_levels");
    levels["users_default"] = json!(20);
    f.held.set(ONE, "m.room.power_levels", levels);
    let answers = f.run(runs).await;
    let asks = |answer: &LineAnswer| {
        matches!(
            answer,
            LineAnswer::Edit(EditAnswer::Asks(Question::Levels { .. }))
        )
    };
    assert!(answers.len() == 1 && asks(&answers[0]), "{answers:?}");
    assert_eq!(f.held.sent(), []);
}

/// An account that was removed from a room is told so on the page, and a
/// list made before sends nothing there.
#[tokio::test]
async fn a_room_the_account_was_removed_from() {
    let f = fixture(|_, _| {}).await;
    let mut page = f.moderation();
    let mut heard = f.follow(&mut page, &[ONE]);
    while heard.recv().await.expect("a reading").asking {}
    let read = f.read(&[ONE]).await;
    let (_, runs) = f.list(&read, &[(TOPIC, f.topic("new"))]);
    let own = f.client.user_id().expect("logged in");
    let removed = json!({
        "type": "m.room.member", "state_key": own, "content": { "membership": "leave" },
        "sender": ADA, "event_id": "$removed", "origin_server_ts": 2,
    });
    let removed: Raw<AnySyncTimelineEvent> = Raw::new(&removed).expect("an event").cast_unchecked();
    let left = LeftRoomBuilder::new(id(ONE)).add_timeline_event(removed);
    f.server.sync_room(&f.client, left).await;
    let news = tokio::time::timeout(Duration::from_secs(10), heard.recv())
        .await
        .expect("news in time")
        .expect("the store's");
    assert!(!news.rooms[0].joined);
    let refused = LineAnswer::Edit(EditAnswer::Refused(EditRefusal::NotInRoom));
    assert_eq!(f.run(runs).await, [refused]);
    assert_eq!(f.held.sent(), []);
}

/// A space that is not on the page takes a room of it in: whose members the
/// room could let in is read again.
#[tokio::test]
async fn another_space_for_a_room_is_heard_of() {
    let f = fixture(|held, own| held.space(DEN, own, &[])).await;
    let mut page = f.moderation();
    let mut heard = f.follow(&mut page, &[ONE]);
    while heard.recv().await.expect("a reading").asking {}
    f.held
        .set_of(DEN, "m.space.child", ONE, json!({ "via": ["a.example"] }));
    f.sync(DEN).await;
    let news = tokio::time::timeout(Duration::from_secs(10), heard.recv())
        .await
        .expect("news in time")
        .expect("the store's");
    let spaces = news.rooms[0].let_in.expect("a set of spaces");
    assert_eq!(f.names.rooms(spaces), [f.key(DEN)]);
}

/// The page hears of the rooms from the store at once, then of what only the
/// homeserver knows, and again when a room changes.
#[tokio::test]
async fn a_page_follows_its_rooms() {
    let f = fixture(|held, _| held.listed.lock().expect("lock").push(TWO.into())).await;
    let mut page = f.moderation();
    let mut heard = f.follow(&mut page, &[ONE, TWO]);
    let subject = Subject {
        setting: Setting::Listed,
        only_rooms: false,
    };
    let agreement = |news: &SeveralRead| {
        let facts: Vec<_> = news.rooms.iter().map(|r| r.facts(&f.names, &[])).collect();
        state_of(&facts, subject).agreement
    };
    let first = heard.recv().await.expect("the store's");
    assert!(first.asking && first.rooms.len() == 2);
    assert_eq!(agreement(&first), Agreement::Unclear);
    let second = heard.recv().await.expect("the homeserver's");
    assert!(!second.asking);
    assert_eq!(agreement(&second), Agreement::Different);

    f.held
        .set(ONE, "m.room.topic", json!({ "topic": "theirs" }));
    f.sync(ONE).await;
    let news = tokio::time::timeout(Duration::from_secs(10), heard.recv())
        .await
        .expect("news in time")
        .expect("the store's");
    assert_eq!(news.rooms.len(), 1);
    let facts = news.rooms[0].facts(&f.names, &[]);
    let topic = Subject {
        setting: TOPIC,
        only_rooms: false,
    };
    assert_eq!(held_in(&facts, topic), Held::Is(f.topic("theirs")));
    // What the homeserver said before is not forgotten.
    assert_eq!(held_in(&facts, subject), Held::Is(Value::On(false)));
}
