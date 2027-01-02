// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of upgrading a room (D1266) against a homeserver that holds the
//! state of its rooms and makes the new one: what the question is made of,
//! that one request goes out and only for what was agreed to, and that a
//! space gets the new room before it loses the old one. Every identifier is
//! synthetic.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use kyubi_core::room_upgrade::Why;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::json;

use super::super::moderation::{Stopper, stopper};
use super::*;
use crate::storage::AcctId;

const OLD: &str = "!old:a.example";
const NEW: &str = "!new:a.example";
const SPACE: &str = "!space:a.example";
const ADA: &str = "@ada:a.example";
const BEN: &str = "@ben:b.example";
const CLEO: &str = "@cleo:c.example";
/// The user of a mock server's client.
const OWN: &str = "@example:localhost";

const CREATE: &str = "m.room.create";
const MEMBER: &str = "m.room.member";
const LEVELS: &str = "m.room.power_levels";
const RULES: &str = "m.room.join_rules";
const TOMBSTONE: &str = "m.room.tombstone";
const CHILD: &str = "m.space.child";
const PARENT: &str = "m.space.parent";

/// What comes of the request to upgrade.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Upgrades {
    #[default]
    Yes,
    /// The homeserver says no.
    Refused,
    /// It is done, and the answer is lost on the way.
    AnswerLost,
    /// The request is lost on the way.
    RequestLost,
    /// The same, and somebody else says just then that the new room replaced
    /// this one.
    SomebodyElse,
    /// It is done after the answer "I don't know", and after the first look
    /// at the old room.
    Late,
}

#[derive(Default)]
struct Inner {
    /// The content of each state event, by room, type and key.
    state: BTreeMap<(String, String, String), Value>,
    /// What was asked to be changed, in order: what, where, content.
    sent: Vec<(String, String, Value)>,
    upgrades: Upgrades,
    /// How many requests to upgrade are answered with a pause first.
    pauses: u32,
    /// An upgrade that is still to be done.
    late: Option<Value>,
    /// Whom to stop once a change of this kind was asked for.
    stops: Option<(&'static str, Stopper)>,
    /// Whether somebody else made the new room.
    foreign: bool,
    /// Who leaves the old room once the new one is made.
    leaves: Option<&'static str>,
}

/// The homeserver.
#[derive(Clone, Default)]
struct Home(Arc<Mutex<Inner>>);

impl Home {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.0.lock().expect("no thread panicked with it"))
    }

    fn set(&self, room: &str, kind: &str, key: &str, content: Value) {
        self.with(|home| {
            home.state
                .insert((room.into(), kind.into(), key.into()), content)
        });
    }

    /// What was asked to be changed since the last call, without the contents.
    fn sent(&self) -> Vec<(String, String)> {
        let sent = self.with(|home| std::mem::take(&mut home.sent));
        sent.into_iter().map(|(what, at, _)| (what, at)).collect()
    }

    fn members(&self, room: &str) -> Vec<Value> {
        let mut events = self.events(room);
        events.retain(|event| event["type"] == MEMBER);
        events
    }

    fn events(&self, room: &str) -> Vec<Value> {
        let foreign = self.with(|home| home.foreign);
        self.with(|home| {
            let held = home.state.iter().filter(|((at, ..), _)| at == room);
            held.enumerate()
                .map(|(at, ((_, kind, key), content))| {
                    let ada = room == OLD || room == NEW && foreign;
                    let creator = if ada { ADA } else { OWN };
                    json!({
                        "type": kind, "state_key": key, "content": content,
                        "sender": if kind == MEMBER { key } else { creator },
                        "event_id": format!("${}{at}", room.trim_start_matches('!').replace(':', "-")),
                        "origin_server_ts": 1, "room_id": room,
                    })
                })
                .collect()
        })
    }

    /// Makes the new room, with this account alone in it.
    fn upgrade(&self, body: &Value) {
        if let Some(user) = self.with(|home| home.leaves.take()) {
            self.set(OLD, MEMBER, user, json!({ "membership": "leave" }));
        }
        let mut create = json!({
            "room_version": body["new_version"],
            "predecessor": { "room_id": OLD },
        });
        if let Some(creators) = body.get("additional_creators") {
            create["additional_creators"] = creators.clone();
        }
        self.set(NEW, CREATE, "", create);
        self.set(NEW, LEVELS, "", json!({ "users": { ADA: 100 } }));
        self.set(NEW, RULES, "", json!({ "join_rule": "invite" }));
        self.set(NEW, MEMBER, OWN, json!({ "membership": "join" }));
        let mark = json!({ "body": "moved", "replacement_room": NEW });
        self.set(OLD, TOMBSTONE, "", mark);
    }

    fn write(&self, what: &str, at: &str, key: &str, body: Value) -> ResponseTemplate {
        let ok = ResponseTemplate::new(200);
        let forbidden = || {
            ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }))
        };
        self.with(|home| {
            if let Some((_, stopper)) = home.stops.take_if(|(kind, _)| *kind == what) {
                stopper.stop();
            }
        });
        if what != "upgrade" {
            let to = if what == "invite" {
                body["user_id"].as_str().unwrap_or_default().to_owned()
            } else {
                self.set(at, what, key, body.clone());
                key.to_owned()
            };
            let on = format!("{at} {to}");
            self.with(|home| home.sent.push((what.to_owned(), on, body)));
            return ok.set_body_json(json!({ "event_id": "$sent" }));
        }
        let pause = self.with(|home| {
            let pause = home.pauses > 0;
            home.pauses = home.pauses.saturating_sub(1);
            pause
        });
        if pause {
            return ResponseTemplate::new(429).set_body_json(json!({
                "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
            }));
        }
        let sent = (what.to_owned(), at.to_owned(), body.clone());
        self.with(|home| home.sent.push(sent));
        match self.with(|home| home.upgrades) {
            Upgrades::Yes => {
                self.upgrade(&body);
                ok.set_body_json(json!({ "replacement_room": NEW }))
            }
            Upgrades::Refused => forbidden(),
            Upgrades::AnswerLost => {
                self.upgrade(&body);
                ResponseTemplate::new(502)
            }
            Upgrades::RequestLost => ResponseTemplate::new(502),
            Upgrades::SomebodyElse => {
                self.upgrade(&body);
                self.with(|home| home.foreign = true);
                ResponseTemplate::new(502)
            }
            Upgrades::Late => {
                self.with(|home| home.late = Some(body));
                ResponseTemplate::new(504)
            }
        }
    }
}

impl Respond for Home {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        let parts: Vec<String> = path
            .split('/')
            .skip_while(|part| *part != "rooms")
            .skip(1)
            .map(|part| {
                part.replace("%21", "!")
                    .replace("%3A", ":")
                    .replace("%40", "@")
            })
            .collect();
        let part = |at: usize| parts.get(at).map_or_default(String::as_str);
        let (room, what) = (part(0), part(1));
        if request.method.as_str() != "GET" {
            let body = serde_json::from_slice(&request.body).unwrap_or_default();
            let what = if what == "state" { part(2) } else { what };
            return self.write(what, room, part(3), body);
        }
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        if what == "members" {
            return ok(json!({ "chunk": self.members(room) }));
        }
        let key = (room.into(), part(2).into(), part(3).into());
        let content = self.with(|home| home.state.get(&key).cloned());
        if part(2) == TOMBSTONE
            && let Some(body) = self.with(|home| home.late.take())
        {
            self.upgrade(&body);
        }
        content.map_or_else(
            || {
                ResponseTemplate::new(404)
                    .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" }))
            },
            ok,
        )
    }
}

struct Fixture {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    read_only: ReadOnly,
    reaches: Reaches,
    home: Home,
}

/// An account with level 100 in a room of version 10 with Ada, who has as
/// much, and Ben and Cleo, who have nothing. It may change the space the room
/// is in, which the room names as its own. The homeserver has versions 9 to
/// 12 and recommends 12.
async fn fixture() -> Fixture {
    fixture_with(|_| {}).await
}

/// [`fixture`], with whatever else `more` puts in the rooms.
async fn fixture_with(more: impl FnOnce(&Home)) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let home = Home::default();
    let create = json!({ "creator": ADA, "room_version": "10" });
    home.set(OLD, CREATE, "", create);
    home.set(OLD, LEVELS, "", levels(100, 100));
    home.set(OLD, RULES, "", json!({ "join_rule": "invite" }));
    for user in [ADA, BEN, CLEO, OWN] {
        home.set(OLD, MEMBER, user, json!({ "membership": "join" }));
    }
    let parent = json!({ "via": ["a.example"], "canonical": true });
    home.set(OLD, PARENT, SPACE, parent);
    let space = json!({ "creator": OWN, "room_version": "10", "type": "m.space" });
    home.set(SPACE, CREATE, "", space);
    home.set(SPACE, LEVELS, "", json!({ "users": { OWN: 100 } }));
    home.set(SPACE, MEMBER, OWN, json!({ "membership": "join" }));
    let child = json!({ "via": ["a.example"], "order": "tea", "suggested": true });
    home.set(SPACE, CHILD, OLD, child);
    more(&home);
    let capabilities = json!({ "capabilities": { "m.room_versions": {
        "default": "12",
        "available": {
            "9": "stable", "10": "stable", "11": "stable", "12": "stable",
            "org.example.odd": "unstable",
        },
    } } });
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/capabilities"))
        .respond_with(ResponseTemplate::new(200).set_body_json(capabilities))
        .mount(server.server())
        .await;
    Mock::given(path_regex(
        r"^/_matrix/client/v3/rooms/[^/]+/(state/.*|members|upgrade|invite)$",
    ))
    .respond_with(home.clone())
    .mount(server.server())
    .await;
    let keys = Keys::default();
    let acct = AcctId::new_random();
    let fixture = Fixture {
        read_only: ReadOnly::new(client.clone(), keys.clone(), acct, None),
        reaches: Reaches::new(acct, None, keys.clone()),
        server,
        client,
        keys,
        home,
    };
    fixture.sync(OLD).await;
    fixture.sync(SPACE).await;
    fixture
}

/// The power levels of the old room, which an upgrade takes 100 in.
fn levels(ada: i64, own: i64) -> Value {
    json!({ "users": { ADA: ada, OWN: own }, "events": { TOMBSTONE: 100 } })
}

fn id(room: &str) -> &RoomId {
    <&RoomId>::try_from(room).expect("a room ID")
}

/// What was asked to be changed, as [`Home::sent`] says it.
fn requests(of: &[(&str, &str)]) -> Vec<(String, String)> {
    let of = of.iter();
    of.map(|(what, at)| ((*what).to_owned(), (*at).to_owned()))
        .collect()
}

impl Fixture {
    /// The account hears of `room` as the homeserver holds it.
    async fn sync(&self, room: &str) {
        let mut builder = JoinedRoomBuilder::new(id(room));
        for event in self.home.events(room) {
            let event: Raw<AnySyncStateEvent> =
                Raw::new(&event).expect("an event").cast_unchecked();
            builder = builder.add_state_event(event);
        }
        self.server.sync_room(&self.client, builder).await;
    }

    fn room(&self, room: &str) -> RoomKey {
        self.keys.room(id(room))
    }

    fn user(&self, user: &str) -> UserKey {
        self.keys.user(&UserId::parse(user).expect("a user ID"))
    }

    async fn look(&self) -> Look {
        let (_stopper, mut stop) = stopper();
        *look(&self.client, &self.keys, self.room(OLD), &mut stop)
            .await
            .expect("the room can be read")
    }

    /// What the user agrees to who upgrades to `version` with `creators`.
    async fn agree(&self, version: &str, creators: &[&str]) -> Agreed {
        let look = self.look().await;
        let place = look.versions.iter().position(|v| v.text == version);
        let creators = creators.iter().map(|user| self.user(user).0).collect();
        let (wish, question) = look
            .asks(place.expect("it is offered"), creators)
            .expect("nothing forbids it");
        Agreed { wish, question }
    }

    fn upgrade(&self, agreed: Option<Agreed>, spaces: &[&str], people: &[&str]) -> Upgrade {
        Upgrade {
            room: self.room(OLD),
            new_room: agreed.is_none().then(|| self.room(NEW)),
            agreed,
            spaces: spaces.iter().map(|space| self.room(space)).collect(),
            people: people.iter().map(|user| self.user(user)).collect(),
        }
    }

    fn with(&self) -> With<'_> {
        With {
            client: &self.client,
            keys: &self.keys,
            read_only: &self.read_only,
            reaches: &self.reaches,
        }
    }

    /// Carries out `upgrade`; the account hears of the new room a while after
    /// it is made. Gives the name of each step's answer.
    async fn run(&self, upgrade: Upgrade, stop: Stop) -> Vec<(usize, &'static str)> {
        let with = self.with();
        let (answers, mut come) = mpsc::unbounded_channel();
        let hearing = async {
            loop {
                let made = self.home.with(|home| {
                    let create = (NEW.to_owned(), CREATE.to_owned(), String::new());
                    home.state.contains_key(&create)
                });
                if made {
                    self.sync(NEW).await;
                    std::future::pending::<()>().await;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::select! {
            _invited = Box::pin(with.run(upgrade, stop, &answers)) => {}
            () = Box::pin(hearing) => {}
        }
        drop(answers);
        let mut all = Vec::new();
        while let Some((at, answer)) = come.recv().await {
            all.push((at, answer.name()));
        }
        all.sort_unstable();
        all
    }

    /// [`Self::run`], which nobody stops.
    async fn go(&self, upgrade: Upgrade) -> Vec<(usize, &'static str)> {
        let (_stopper, stop) = stopper();
        self.run(upgrade, stop).await
    }

    fn content(&self, room: &str, kind: &str, key: &str) -> Value {
        let key = (room.to_owned(), kind.to_owned(), key.to_owned());
        self.home
            .with(|home| home.state.get(&key).cloned())
            .unwrap_or_default()
    }
}

/// The question is made of what the homeserver says: the newer versions with
/// the recommended one chosen, everybody else, who has as much power, and the
/// space. To look sends nothing.
#[tokio::test]
async fn a_look_reads_what_an_upgrade_means() {
    let f = fixture().await;
    let look = f.look().await;
    assert_eq!(look.line, Line::Upgrade);
    let versions: Vec<_> = look.versions.iter().map(|v| v.text.as_str()).collect();
    assert_eq!((versions, look.chosen), (vec!["12", "11"], Some(0)));
    let mut others: Vec<_> = look.others.iter().map(|other| other.id.as_str()).collect();
    others.sort_unstable();
    assert_eq!(others, [ADA, BEN, CLEO]);
    assert!(look.invite, "nobody gets in without an invitation");
    let leaders: Vec<_> = look.leaders.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(leaders, [ADA]);
    let places = [Place {
        space: f.room(SPACE),
        name: look.places[0].name.clone(),
        may: true,
    }];
    assert_eq!(look.places, places);
    assert_eq!(look.new_room, None);
    let agreed = f.agree("12", &[ADA]).await;
    assert!(agreed.question.shut && agreed.question.unlimited);
    assert_eq!(agreed.question.others, 3);
    assert_eq!(f.home.sent(), []);
    let said = format!("{look:?} {agreed:?}");
    assert!(!said.contains(".example"), "{said}");
}

/// One request makes the new room. It is put into the space as the old one
/// was there, which the new one says too; only then the old one is taken out,
/// and then the others are invited.
#[tokio::test]
async fn an_upgrade_is_one_request_and_what_follows() {
    let f = fixture().await;
    let agreed = f.agree("12", &[ADA]).await;
    let upgrade = f.upgrade(Some(agreed), &[SPACE], &[BEN, CLEO]);
    let answers = f.go(upgrade).await;
    let good = [(0, "replaced"), (1, "placed"), (2, "done"), (3, "done")];
    assert_eq!(answers, good);
    let create = f.content(NEW, CREATE, "");
    assert_eq!(create["room_version"], "12");
    assert_eq!(create["additional_creators"], json!([ADA]));
    let child = f.content(SPACE, CHILD, NEW);
    assert_eq!(child["order"], "tea");
    assert_eq!(child["suggested"], true);
    assert_eq!(f.content(NEW, PARENT, SPACE)["canonical"], true);
    assert_eq!(f.content(SPACE, CHILD, OLD)["via"], Value::Null);
    let sent = f.home.sent();
    let at = |what: &str, on: String| {
        let found = sent.iter().position(|(w, o)| w == what && *o == on);
        found.unwrap_or_else(|| panic!("no {what} on {on} in {sent:?}"))
    };
    assert_eq!(at("upgrade", OLD.to_owned()), 0);
    let put = at(CHILD, format!("{SPACE} {NEW}"));
    let out = at(CHILD, format!("{SPACE} {OLD}"));
    let invited = [BEN, CLEO].map(|user| at("invite", format!("{NEW} {user}")));
    assert!(put < out && invited.iter().all(|at| *at > out), "{sent:?}");
    assert_eq!(sent.len(), 6, "and nothing else: {sent:?}");
}

/// A room that anybody can join since the question is asked about again, and
/// so is one that somebody else has replaced; nothing is sent.
#[tokio::test]
async fn what_changed_since_is_not_upgraded() {
    let f = fixture().await;
    let agreed = f.agree("12", &[]).await;
    // No sync has brought it yet.
    f.home.set(OLD, RULES, "", json!({ "join_rule": "public" }));
    let answers = f.go(f.upgrade(Some(agreed), &[SPACE], &[BEN])).await;
    assert_eq!(answers, [(0, "changed")]);
    f.home.set(OLD, RULES, "", json!({ "join_rule": "invite" }));

    let old = f.client.get_room(id(OLD)).expect("it is synced");
    let known = old.latest_encryption_state().await;
    assert!(!known.expect("the homeserver says").is_encrypted());
    let agreed = f.agree("12", &[]).await;
    let content = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    f.home.set(OLD, "m.room.encryption", "", content);
    let answers = f.go(f.upgrade(Some(agreed), &[], &[])).await;
    assert_eq!(answers, [(0, "changed")]);
    f.home.with(|home| {
        let key = (OLD.into(), "m.room.encryption".into(), String::new());
        home.state.remove(&key)
    });
    assert_eq!(f.home.sent(), []);

    let agreed = f.agree("12", &[ADA]).await;
    // No sync has brought that Ada lost her power.
    f.home.set(OLD, LEVELS, "", levels(50, 100));
    let answers = f.go(f.upgrade(Some(agreed), &[], &[])).await;
    assert_eq!(answers, [(0, "creator")]);

    let agreed = f.agree("12", &[]).await;
    let mark = json!({ "body": "moved", "replacement_room": "!other:b.example" });
    f.home.set(OLD, TOMBSTONE, "", mark);
    let answers = f.go(f.upgrade(Some(agreed), &[], &[])).await;
    assert_eq!(answers, [(0, "already_replaced")]);
    assert_eq!(f.home.sent(), []);
}

/// Who comes or goes between the question and the yes changes nothing of it,
/// as long as somebody else is there.
#[tokio::test]
async fn one_more_member_is_no_other_question() {
    let f = fixture().await;
    let agreed = f.agree("11", &[]).await;
    f.home
        .set(OLD, MEMBER, CLEO, json!({ "membership": "leave" }));
    let answers = f.go(f.upgrade(Some(agreed), &[], &[])).await;
    assert_eq!(answers, [(0, "replaced")]);
    assert_eq!(f.home.sent(), requests(&[("upgrade", OLD)]));
}

/// The request goes out once. Where its answer is lost, the old room says
/// whether it was done; where it was not, that stays open, and nothing is
/// done in the space.
#[tokio::test]
async fn a_lost_answer_makes_no_second_room() {
    for (upgrades, then) in [
        (Upgrades::AnswerLost, vec![(0, "replaced"), (1, "placed")]),
        (Upgrades::Late, vec![(0, "replaced"), (1, "placed")]),
        (Upgrades::RequestLost, vec![(0, "unclear")]),
        // That is none of this account's: nobody is brought there.
        (Upgrades::SomebodyElse, vec![(0, "unclear")]),
        (Upgrades::Refused, vec![(0, "not_allowed")]),
    ] {
        let f = fixture().await;
        f.home.with(|home| home.upgrades = upgrades);
        let agreed = f.agree("12", &[]).await;
        let answers = f.go(f.upgrade(Some(agreed), &[SPACE], &[])).await;
        assert_eq!(answers, then);
        let sent = f.home.sent();
        let asked = sent.iter().filter(|(what, _)| what == "upgrade").count();
        assert_eq!(asked, 1);
        assert!(then.len() > 1 || sent.len() == 1, "{sent:?}");
    }
}

/// A homeserver that wants a pause gets it, and the question is held against
/// the room again before the next try.
#[tokio::test]
async fn a_pause_is_waited_for() {
    let f = fixture().await;
    f.home.with(|home| home.pauses = 1);
    let agreed = f.agree("12", &[]).await;
    let answers = f.go(f.upgrade(Some(agreed), &[], &[])).await;
    assert_eq!(answers, [(0, "replaced")]);
    assert_eq!(f.home.sent(), requests(&[("upgrade", OLD)]));
}

/// Stopped before it began, nothing is sent.
#[tokio::test]
async fn a_stopped_upgrade_sends_nothing() {
    let f = fixture().await;
    let agreed = f.agree("12", &[]).await;
    let (stopper, stop) = stopper();
    stopper.stop();
    let upgrade = f.upgrade(Some(agreed), &[SPACE], &[BEN]);
    assert_eq!(f.run(upgrade, stop).await, [(0, "stopped")]);
    assert_eq!(f.home.sent(), []);
}

/// A space whose list the account may not change is left as it is, and the
/// question says so before.
#[tokio::test]
async fn a_space_of_others_is_left_alone() {
    let f = fixture_with(|home| {
        let levels = json!({ "users": { ADA: 100 } });
        home.set(SPACE, LEVELS, "", levels);
        let create = json!({ "creator": ADA, "room_version": "10", "type": "m.space" });
        home.set(SPACE, CREATE, "", create);
    })
    .await;
    assert!(f.look().await.places.iter().all(|place| !place.may));
    let agreed = f.agree("12", &[]).await;
    let answers = f.go(f.upgrade(Some(agreed), &[SPACE], &[])).await;
    assert_eq!(answers, [(0, "replaced"), (1, "no_place")]);
    assert_eq!(f.home.sent(), requests(&[("upgrade", OLD)]));
}

/// In a room that somebody else upgraded the others are brought along, and
/// what is done already is not done again.
#[tokio::test]
async fn the_rest_of_an_upgrade_is_done_later() {
    let f = fixture().await;
    f.home.upgrade(&json!({ "new_version": "12" }));
    f.home
        .set(NEW, MEMBER, ADA, json!({ "membership": "invite" }));
    f.sync(OLD).await;
    f.sync(NEW).await;
    let look = f.look().await;
    assert_eq!(look.line, Line::BringAlong);
    assert_eq!(look.new_room, Some(f.room(NEW)));
    let mut others: Vec<_> = look.others.iter().map(|other| other.id.as_str()).collect();
    others.sort_unstable();
    assert_eq!(others, [BEN, CLEO], "Ada is invited already");
    assert!(look.versions.is_empty() && look.chosen.is_none());
    let linked = linked(&f.keys, &f.client.get_room(id(OLD)).expect("the room")).await;
    assert!(linked.replaced);
    assert_eq!(linked.new_room.map(|to| to.room), Some(f.room(NEW)));
    let back = super::linked(&f.keys, &f.client.get_room(id(NEW)).expect("the room")).await;
    assert_eq!(back.old_room.map(|to| to.room), Some(f.room(OLD)));

    let answers = f.go(f.upgrade(None, &[SPACE], &[BEN])).await;
    assert_eq!(answers, [(0, "placed"), (1, "done")]);
    f.home.sent();
    let answers = f.go(f.upgrade(None, &[SPACE], &[])).await;
    assert_eq!(answers, [(0, "placed")]);
    assert_eq!(f.home.sent(), []);
}

/// Who marks a room as replaced can name any other. The others are brought
/// along only where that one says that it replaced this one.
#[tokio::test]
async fn a_room_that_does_not_say_so_replaced_nothing() {
    let f = fixture().await;
    f.home.upgrade(&json!({ "new_version": "12" }));
    f.home.set(NEW, CREATE, "", json!({ "room_version": "12" }));
    f.sync(OLD).await;
    f.sync(NEW).await;
    let look = f.look().await;
    assert_eq!(look.line, Line::Nothing(Why::NotInNewRoom));
    assert_eq!(look.new_room, None);
    let answers = f.go(f.upgrade(None, &[SPACE], &[BEN])).await;
    assert_eq!(answers, [(0, "changed")]);
    assert_eq!(f.home.sent(), []);
}

/// The yes was to one room. If another has taken its place since, it is asked
/// about again.
#[tokio::test]
async fn the_others_go_where_the_user_was_asked_about() {
    let f = fixture().await;
    f.home.upgrade(&json!({ "new_version": "12" }));
    f.sync(OLD).await;
    f.sync(NEW).await;
    let mut upgrade = f.upgrade(None, &[SPACE], &[BEN]);
    upgrade.new_room = Some(f.room("!other:b.example"));
    assert_eq!(f.go(upgrade).await, [(0, "changed")]);
    assert_eq!(f.home.sent(), []);
}

/// Somebody who left the old room since the question is not invited.
#[tokio::test]
async fn who_left_since_is_not_invited() {
    let f = fixture().await;
    f.home.with(|home| home.leaves = Some(BEN));
    let agreed = f.agree("12", &[]).await;
    let answers = f.go(f.upgrade(Some(agreed), &[], &[BEN, CLEO])).await;
    assert_eq!(answers, [(0, "replaced"), (1, "gone"), (2, "done")]);
    let invited = format!("{NEW} {CLEO}");
    let sent = requests(&[("upgrade", OLD), ("invite", &invited)]);
    assert_eq!(f.home.sent(), sent);
}

/// Stopped between the two changes of a space, both rooms are in it, and
/// nobody is invited.
#[tokio::test]
async fn a_stop_leaves_both_rooms_in_the_space() {
    let f = fixture().await;
    let agreed = f.agree("12", &[]).await;
    let (stopper, stop) = stopper();
    f.home.with(|home| home.stops = Some((CHILD, stopper)));
    let upgrade = f.upgrade(Some(agreed), &[SPACE], &[BEN]);
    let answers = f.run(upgrade, stop).await;
    assert_eq!(answers[0], (0, "replaced"));
    assert_eq!(answers.len(), 3);
    assert!(answers[1..].iter().all(|(_, name)| *name == "stopped"));
    for room in [OLD, NEW] {
        assert_ne!(f.content(SPACE, CHILD, room)["via"], Value::Null);
    }
    assert!(f.home.sent().iter().all(|(what, _)| what != "invite"));
}

/// Where no sync brings the new room, each step says what became of it: an
/// invitation as an invitation.
#[tokio::test]
async fn a_room_that_does_not_come_is_not_gone_on_with() {
    let f = fixture().await;
    let agreed = f.agree("12", &[]).await;
    let upgrade = f.upgrade(Some(agreed), &[SPACE], &[BEN]);
    let (answers, mut come) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    let _invited = Box::pin(f.with().run(upgrade, stop, &answers)).await;
    drop(answers);
    let mut all = Vec::new();
    while let Some((_, answer)) = come.recv().await {
        all.push(answer);
    }
    assert!(matches!(
        all[..],
        [
            UpgradeAnswer::Replaced(_),
            UpgradeAnswer::Failed(Failure::UnknownRoom),
            UpgradeAnswer::Invited(Answer::Failed(Failure::UnknownRoom)),
        ]
    ));
    assert_eq!(f.home.sent(), requests(&[("upgrade", OLD)]));
}

/// Somebody else made the new room, and this account has no power there. It
/// takes the old one's place all the same, without naming the space itself.
#[tokio::test]
async fn a_room_of_others_gets_its_place_too() {
    let f = fixture().await;
    f.home.with(|home| home.foreign = true);
    f.home.upgrade(&json!({ "new_version": "12" }));
    f.sync(OLD).await;
    f.sync(NEW).await;
    let answers = f.go(f.upgrade(None, &[SPACE], &[])).await;
    assert_eq!(answers, [(0, "placed")]);
    assert_eq!(f.content(NEW, PARENT, SPACE), Value::Null);
    assert_eq!(f.content(SPACE, CHILD, OLD)["via"], Value::Null);
}

/// Without enough power in the room there is nothing to do, and the line says
/// which level it takes.
#[tokio::test]
async fn a_room_of_others_is_not_upgraded() {
    let f = fixture_with(|home| {
        home.set(OLD, LEVELS, "", levels(100, 50));
    })
    .await;
    assert_eq!(f.look().await.line, Line::Nothing(Why::Level(100)));
}
