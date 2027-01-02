// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of acting on people and changing what a room is set to
//! (`kyubi_matrix::account::{moderation, room_admin}`, D470 to D472)
//! against a homeserver that holds the room's state: a dry run sends
//! nothing, a question that is not answered sends nothing, each allowed act
//! is one request, and an edit keeps what others wrote.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::addresses::Stands;
use kyubi_core::moderation::{Act, ActQuestion, EditRefusal, LevelRefusal, Refusal};
use kyubi_decoder::Decoder;
use kyubi_matrix::account::actor::Busy;
use kyubi_matrix::account::attachments::PictureError;
use kyubi_matrix::account::moderation::{
    Answer, Batch, Failure, Moderation, ModerationCommand, Pair, Way, run_batch, stopper,
};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::reach::{OwnAsked, ReachStep, Reaches};
use kyubi_matrix::account::read_only::{HeldBack, ReadOnly};
use kyubi_matrix::account::room_addresses::{AddressRefusal, AddressesEdit};
use kyubi_matrix::account::room_admin::{
    EditAnswer, LevelChange, LevelName, Question, RoomChange, RoomEdit, ServersEdit, run_edits,
};
use kyubi_matrix::account::room_picture::{NewPicture, clean};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey, UserKey};
use kyubi_matrix::account::steer::Turns;
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UserId};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::mpsc;

const ROOM: &str = "!room:a.example";
const ADA: &str = "@ada:a.example";
const BEN: &str = "@ben:b.example";
const CLEO: &str = "@cleo:c.example";
/// The user of a mock server's client.
const OWN: &str = "@example:localhost";
const NEW: &str = "@new:d.example";

/// The content of each state event, by room, type and key.
type State = BTreeMap<(String, String, String), Value>;

/// A homeserver's rooms, and what it was asked to write, in order.
#[derive(Clone, Default)]
struct Held {
    state: Arc<Mutex<State>>,
    sent: Arc<Mutex<Vec<(String, Value)>>>,
    /// How many requests are answered with a pause first.
    pauses: Arc<Mutex<u32>>,
    /// State that somebody else sets during the next pause: type, key,
    /// content.
    meanwhile: Arc<Mutex<Option<(String, String, Value)>>>,
    /// Whether every act is refused.
    refuses: Arc<Mutex<bool>>,
    /// Whether an act with a reason is refused.
    refuses_reasons: Arc<Mutex<bool>>,
    /// Whether an act is done and its answer lost on the way.
    loses_answers: Arc<Mutex<bool>>,
    /// As `pauses`, for the acts with a reason alone.
    pauses_reasons: Arc<Mutex<u32>>,
    /// How many requests are answered before the pauses begin.
    passes: Arc<Mutex<u32>>,
    /// After how many acts somebody else gives the room which addresses.
    then: Arc<Mutex<Option<(usize, Value)>>>,
    /// Whether no address may be freed, and whether somebody else frees one
    /// just before.
    keeps: Arc<Mutex<bool>>,
    loses_address: Arc<Mutex<bool>>,
    /// Where each address leads, of any homeserver.
    directory: Arc<Mutex<BTreeMap<String, String>>>,
}

/// A path's parts after `/rooms/` or `/list/room/`, unescaped.
fn parts(request: &Request) -> Vec<String> {
    request
        .url
        .path()
        .split('/')
        .skip_while(|part| !matches!(*part, "rooms" | "room"))
        .skip(1)
        .map(|part| {
            part.replace("%21", "!")
                .replace("%3A", ":")
                .replace("%40", "@")
                .replace("%23", "#")
        })
        .collect()
}

impl Respond for Held {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let parts = parts(request);
        let part = |at: usize| parts.get(at).map_or_default(String::as_str);
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let addresses = request.url.path().contains("/directory/room/");
        if request.method.as_str() == "GET" {
            return match part(1) {
                "" if addresses => match self.directory.lock().expect("lock").get(part(0)) {
                    Some(room) => ok(json!({ "room_id": room, "servers": [] })),
                    None => ResponseTemplate::new(404)
                        .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "none"})),
                },
                "aliases" => ok(json!({ "aliases": self.leading_to(part(0)) })),
                "state" => {
                    let key = (part(0).into(), part(2).into(), part(3).into());
                    let whole = request.url.query() == Some("format=event");
                    match self.state.lock().expect("lock").get(&key) {
                        Some(content) if whole => ok(json!({
                            "type": part(2), "state_key": part(3), "content": content,
                            "sender": OWN, "event_id": "$sent", "origin_server_ts": 1,
                            "room_id": part(0),
                        })),
                        Some(content) => ok(content.clone()),
                        None => ResponseTemplate::new(404)
                            .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "none"})),
                    }
                }
                "members" => ok(json!({ "chunk": self.members(part(0)) })),
                _ => ok(json!({ "visibility": "private" })),
            };
        }
        let reasoned = body.get("reason").is_some();
        let counted = if reasoned && *self.pauses_reasons.lock().expect("lock") > 0 {
            &self.pauses_reasons
        } else {
            &self.pauses
        };
        {
            let mut pauses = counted.lock().expect("lock");
            let mut passes = self.passes.lock().expect("lock");
            if *passes > 0 {
                *passes -= 1;
            } else if *pauses > 0 {
                *pauses -= 1;
                if let Some((kind, key, content)) = self.meanwhile.lock().expect("lock").take() {
                    self.set(&kind, &key, content);
                }
                return ResponseTemplate::new(429).set_body_json(json!({
                    "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
                }));
            }
        }
        if addresses {
            let answer = self.lead(request.method.as_str(), part(0), &body);
            self.somebody_else();
            return answer;
        }
        if *self.refuses.lock().expect("lock")
            || reasoned && *self.refuses_reasons.lock().expect("lock")
        {
            return ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
        }
        let what = match part(1) {
            "state" if part(2) == ALIAS && !self.all_lead_to(part(0), &body) => {
                return ResponseTemplate::new(400)
                    .set_body_json(json!({ "errcode": "M_BAD_ALIAS", "error": "no" }));
            }
            "state" => {
                let key = (part(0).into(), part(2).into(), part(3).into());
                self.state.lock().expect("lock").insert(key, body.clone());
                part(2).to_owned()
            }
            "" => "list".to_owned(),
            act => act.to_owned(),
        };
        self.sent.lock().expect("lock").push((what, body.clone()));
        self.somebody_else();
        if *self.loses_answers.lock().expect("lock") {
            let user = body["user_id"].as_str().unwrap_or_default();
            self.set("m.room.member", user, json!({ "membership": "invite" }));
            return ResponseTemplate::new(502);
        }
        ok(json!({ "event_id": "$sent" }))
    }
}

impl Held {
    fn set(&self, kind: &str, key: &str, content: Value) {
        self.state
            .lock()
            .expect("lock")
            .insert((ROOM.into(), kind.into(), key.into()), content);
    }

    fn get(&self, kind: &str) -> Value {
        self.state
            .lock()
            .expect("lock")
            .get(&(ROOM.into(), kind.into(), String::new()))
            .cloned()
            .unwrap_or_default()
    }

    /// The addresses of the accounts' homeserver that lead to `room`.
    fn leading_to(&self, room: &str) -> Vec<String> {
        let directory = self.directory.lock().expect("lock");
        let leading = directory
            .iter()
            .filter(|(address, to)| *to == room && address.ends_with(":localhost"));
        leading.map(|(address, _)| address.clone()).collect()
    }

    /// Somebody else changes the room's addresses, once it is their turn.
    fn somebody_else(&self) {
        let sent = self.sent.lock().expect("lock").len();
        let mut then = self.then.lock().expect("lock");
        if let Some((_, content)) = then.take_if(|(after, _)| *after == sent) {
            self.set(ALIAS, "", content);
        }
    }

    /// Whether every address in the content of a room's address event leads
    /// to it.
    fn all_lead_to(&self, room: &str, content: &Value) -> bool {
        let directory = self.directory.lock().expect("lock");
        let others = content["alt_aliases"].as_array();
        let mut all = others.into_iter().flatten().chain(content.get("alias"));
        all.all(|address| {
            let to = directory.get(address.as_str().unwrap_or_default());
            to.is_some_and(|to| to == room)
        })
    }

    /// Makes or frees an address, as a homeserver's directory does.
    fn lead(&self, method: &str, address: &str, body: &Value) -> ResponseTemplate {
        let mut directory = self.directory.lock().expect("lock");
        let refused = |status, code| {
            ResponseTemplate::new(status).set_body_json(json!({ "errcode": code, "error": "no" }))
        };
        if method == "DELETE" {
            if *self.keeps.lock().expect("lock") {
                return refused(403, "M_FORBIDDEN");
            }
            if *self.loses_address.lock().expect("lock") {
                directory.remove(address);
            }
            if directory.remove(address).is_none() {
                return refused(404, "M_NOT_FOUND");
            }
        } else {
            if directory.contains_key(address) {
                return refused(409, "M_UNKNOWN");
            }
            let room = body["room_id"].as_str().unwrap_or_default();
            directory.insert(address.to_owned(), room.to_owned());
        }
        let what = (format!("{method} {address}"), Value::Null);
        self.sent.lock().expect("lock").push(what);
        ResponseTemplate::new(200).set_body_json(json!({}))
    }

    /// What was written since the last call.
    fn sent(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.sent.lock().expect("lock"))
    }

    fn events(&self, room: &str) -> Vec<Value> {
        self.state
            .lock()
            .expect("lock")
            .iter()
            .filter(|((held, ..), _)| held == room)
            .enumerate()
            .map(|(at, ((_, kind, key), content))| {
                json!({
                    "type": kind, "state_key": key, "content": content,
                    "sender": if kind == "m.room.member" { key } else { ADA },
                    "event_id": format!("$event{at}"), "origin_server_ts": 1, "room_id": room,
                })
            })
            .collect()
    }

    fn members(&self, room: &str) -> Vec<Value> {
        let mut events = self.events(room);
        events.retain(|event| event["type"] == "m.room.member");
        events
    }
}

struct Fixture {
    server: MatrixMockServer,
    /// The accounts kyubi holds.
    own_users: OwnUsers,
    reaches: Reaches,
    client: Client,
    keys: Keys,
    /// What says whether the room is read-only for the account (D350).
    gate: ReadOnly,
    held: Held,
}

/// A joined room in which this account has level 50, Ada 100, Ben and Cleo
/// nothing of their own, and nobody else is.
async fn fixture() -> Fixture {
    fixture_with(|_| {}).await
}

/// [`fixture`], with whatever else `more` puts in the room.
async fn fixture_with(more: impl FnOnce(&Held)) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_string();
    let held = Held::default();
    held.set(
        "m.room.create",
        "",
        json!({ "creator": ADA, "room_version": "10" }),
    );
    held.set(
        "m.room.power_levels",
        "",
        json!({
            "users": { ADA: 100, own.as_str(): 50 },
            "events": { "m.room.server_acl": 50, "m.room.power_levels": 50, "org.kept": 10 },
            "org.unknown": "kept",
        }),
    );
    held.set("m.room.join_rules", "", json!({ "join_rule": "invite" }));
    for user in [ADA, BEN, CLEO, own.as_str()] {
        held.set("m.room.member", user, json!({ "membership": "join" }));
    }
    more(&held);
    Mock::given(path_regex(
        r"^/_matrix/client/v3/(rooms/[^/]+/(state/.*|members|aliases|kick|ban|unban|invite)|directory/(list/)?room/.*)$",
    ))
    .respond_with(held.clone())
    .mount(server.server())
    .await;
    let mut builder = JoinedRoomBuilder::new(id(ROOM));
    for event in held.events(ROOM) {
        let event: Raw<AnySyncStateEvent> = Raw::new(&event).expect("an event").cast_unchecked();
        builder = builder.add_state_event(event);
    }
    server.sync_room(&client, builder).await;
    let keys = Keys::default();
    let acct = AcctId::new_random();
    let own_users = OwnUsers::new();
    Fixture {
        server,
        gate: ReadOnly::new(client.clone(), keys.clone(), acct, None),
        reaches: Reaches::new(acct, Some(own_users.profile("default")), keys.clone()),
        own_users,
        client,
        keys,
        held,
    }
}

fn id(room: &str) -> &RoomId {
    <&RoomId>::try_from(room).expect("room ID")
}

impl Fixture {
    fn room(&self) -> RoomKey {
        self.keys.room(id(ROOM))
    }

    fn user(&self, user: &str) -> UserKey {
        self.keys.user(&UserId::parse(user).expect("user ID"))
    }

    fn batch(&self, act: Act, users: &[(&str, Option<ActQuestion>)]) -> Batch {
        Batch {
            act,
            pairs: users
                .iter()
                .map(|(user, agreed)| Pair {
                    room: self.room(),
                    user: self.user(user),
                    agreed: *agreed,
                    own: None,
                })
                .collect(),
            reason: Reason::given(" spam "),
            answers: false,
            pattern: false,
            yes: false,
            unshared: false,
            ahead: Vec::new(),
        }
    }

    async fn run(&self, batch: &Batch, dry: bool) -> Vec<Answer> {
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        run_batch(
            &self.client,
            &self.keys,
            (&self.gate, &self.reaches),
            batch,
            dry,
            stop,
            &answers,
        )
        .await;
        drop(answers);
        let mut all = Vec::new();
        while let Some(answer) = heard.recv().await {
            all.push(answer);
        }
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, answer)| answer).collect()
    }

    /// The questions a dry run of `act` on `users` leads to.
    async fn asked(&self, act: Act, users: &[&str]) -> Vec<Option<ActQuestion>> {
        let users: Vec<_> = users.iter().map(|user| (*user, None)).collect();
        self.run(&self.batch(act, &users), true)
            .await
            .into_iter()
            .map(|answer| match answer {
                Answer::Asks(question) => Some(question),
                _ => None,
            })
            .collect()
    }

    async fn edit(&self, edit: RoomEdit, agreed: Option<Question>) -> EditAnswer {
        self.edit_or_look(edit, agreed, false).await
    }

    /// [`Self::edit`], or with `dry` only what it would do.
    async fn edit_or_look(
        &self,
        edit: RoomEdit,
        agreed: Option<Question>,
        dry: bool,
    ) -> EditAnswer {
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let changes = [RoomChange {
            room: self.room(),
            edit,
            agreed,
        }];
        run_edits(
            &self.client,
            &self.keys,
            &self.gate,
            &changes,
            dry,
            stop,
            &answers,
        )
        .await;
        heard.recv().await.expect("an answer").1
    }
}

/// A removal asks first and sends nothing; agreed to, it is one request
/// with the reason. Someone of a higher power is refused.
#[tokio::test]
async fn a_removal_asks_and_then_is_one_request() {
    let f = fixture().await;
    let asked = f.asked(Act::Remove, &[BEN]).await;
    assert_eq!(f.held.sent(), []);
    let answers = f.run(&f.batch(Act::Remove, &[(BEN, None)]), false).await;
    assert_eq!(answers.first().map(|a| a.name()), Some("asks"));
    assert_eq!(f.held.sent(), []);

    let answers = f
        .run(&f.batch(Act::Remove, &[(BEN, asked[0])]), false)
        .await;
    assert_eq!(answers, [Answer::Done]);
    assert_eq!(
        f.held.sent(),
        [("kick".into(), json!({ "user_id": BEN, "reason": "spam" }))]
    );

    let answers = f.run(&f.batch(Act::Remove, &[(ADA, None)]), false).await;
    assert_eq!(answers, [Answer::Refused(Refusal::Rank)]);
    assert_eq!(f.held.sent(), []);
}

/// What was agreed to for one person says nothing about another, nor about
/// the same person once their membership has changed.
#[tokio::test]
async fn an_agreement_covers_who_was_shown() {
    let f = fixture().await;
    f.held
        .set("m.room.member", BEN, json!({ "membership": "knock" }));
    let asked = f.asked(Act::Remove, &[BEN]).await;
    assert!(asked[0].is_some());
    f.held
        .set("m.room.member", BEN, json!({ "membership": "join" }));
    let answers = f
        .run(
            &f.batch(Act::Remove, &[(BEN, asked[0]), (CLEO, asked[0])]),
            false,
        )
        .await;
    assert!(answers.iter().all(|a| matches!(a, Answer::Asks(_))));
    assert_eq!(f.held.sent(), []);
}

/// Someone who was never in the room can be banned ahead of time.
#[tokio::test]
async fn a_ban_ahead_of_time() {
    let f = fixture().await;
    let asked = f.asked(Act::Ban, &[NEW]).await;
    let answers = f.run(&f.batch(Act::Ban, &[(NEW, asked[0])]), false).await;
    assert_eq!(answers, [Answer::Done]);
    let sent = f.held.sent();
    assert_eq!(sent[0].0, "ban");
    assert_eq!(sent[0].1["user_id"], NEW);
}

/// The levels of several people are one event, on top of the one the
/// homeserver holds, with every field of it.
#[tokio::test]
async fn levels_of_several_people_are_one_event() {
    let f = fixture().await;
    // Another administrator's change that no sync has brought yet.
    let mut newer = f.held.get("m.room.power_levels");
    newer["users"][NEW] = json!(7);
    f.held.set("m.room.power_levels", "", newer.clone());

    let asked = f.asked(Act::SetLevel(25), &[BEN, CLEO]).await;
    let batch = f.batch(Act::SetLevel(25), &[(BEN, asked[0]), (CLEO, asked[1])]);
    assert_eq!(f.run(&batch, false).await, [Answer::Done, Answer::Done]);
    newer["users"][BEN] = json!(25);
    newer["users"][CLEO] = json!(25);
    assert_eq!(f.held.sent(), [("m.room.power_levels".into(), newer)]);
}

/// A homeserver that wants a pause gets it, and the act is sent again.
#[tokio::test]
async fn a_pause_is_waited_for() {
    let f = fixture().await;
    let asked = f.asked(Act::Remove, &[BEN]).await;
    *f.held.pauses.lock().expect("lock") = 2;
    let answers = f
        .run(&f.batch(Act::Remove, &[(BEN, asked[0])]), false)
        .await;
    assert_eq!(answers, [Answer::Done]);
    assert_eq!(f.held.sent().len(), 1);
}

/// Somebody else's change during a pause is not written over: the levels
/// are read again, and only the one asked for is added.
#[tokio::test]
async fn a_level_changed_during_a_pause_stays() {
    let f = fixture().await;
    let asked = f.asked(Act::SetLevel(25), &[BEN, CLEO]).await;
    let mut newer = f.held.get("m.room.power_levels");
    newer["users"][NEW] = json!(7);
    *f.held.pauses.lock().expect("lock") = 1;
    *f.held.meanwhile.lock().expect("lock") =
        Some(("m.room.power_levels".into(), String::new(), newer.clone()));
    let batch = f.batch(Act::SetLevel(25), &[(BEN, asked[0]), (CLEO, asked[1])]);
    assert_eq!(f.run(&batch, false).await, [Answer::Done, Answer::Done]);
    newer["users"][BEN] = json!(25);
    newer["users"][CLEO] = json!(25);
    assert_eq!(f.held.sent(), [("m.room.power_levels".into(), newer)]);
}

/// An act rests on what the homeserver holds, not on a list the account has
/// from before, and is judged again after a pause: whoever asked to join
/// and was let in meanwhile is not removed by turning the request down.
#[tokio::test]
async fn somebody_let_in_meanwhile_is_not_turned_down() {
    let f = fixture().await;
    f.held
        .set("m.room.member", BEN, json!({ "membership": "knock" }));
    let room = f.client.get_room(id(ROOM)).expect("the room");
    room.mark_members_missing();
    room.sync_members().await.expect("the members");
    assert!(room.are_members_synced());
    let asked = f.asked(Act::Remove, &[BEN]).await;
    assert!(asked[0].is_some());
    // A pause, in which another moderator lets Ben in.
    let batch = f.batch(Act::Remove, &[(BEN, asked[0])]);
    let joined = json!({ "membership": "join" });
    *f.held.pauses.lock().expect("lock") = 1;
    *f.held.meanwhile.lock().expect("lock") = Some(("m.room.member".into(), BEN.into(), joined));
    let answers = f.run(&batch, false).await;
    assert!(matches!(answers[..], [Answer::Asks(_)]), "{answers:?}");
    // The account's own list says still that he asks.
    assert_eq!(f.asked(Act::Remove, &[BEN]).await, asked);
    let answers = f.run(&batch, false).await;
    assert!(matches!(answers[..], [Answer::Asks(_)]), "{answers:?}");
    assert_eq!(f.held.sent(), []);
}

/// An invitation to another account of the user, in whichever profile, is
/// asked about first, also with `--yes` and in a dry run, and reaches no
/// homeserver before (D821). The others of the batch go on, and the answer
/// serves the pair it was given for.
#[tokio::test]
async fn an_account_of_the_users_own_is_asked_about_first() {
    let f = fixture().await;
    let user = UserId::parse(NEW).expect("user ID");
    f.own_users.record(AcctId::new_random(), "another", &user);
    let mut batch = f.batch(Act::Invite, &[(NEW, None)]);
    batch.yes = true;
    let requests = async || {
        let all = f.server.server().received_requests().await;
        all.unwrap_or_default().len()
    };
    let before = requests().await;
    let mut asked = None;
    for dry in [true, false] {
        let answers = f.run(&batch, dry).await;
        let [Answer::AsksOwn(own)] = answers[..] else {
            unreachable!("asked about first: {answers:?}");
        };
        assert_eq!((own.user(), own.unread()), (f.user(NEW), false));
        asked = Some(own);
    }
    assert_eq!(requests().await, before, "nobody is asked about them");

    // The yes to a direct chat is none to an invitation, nor is another
    // account's.
    let acct = AcctId::new_random();
    for other in [
        OwnAsked::new(acct, f.user(NEW), ReachStep::Invite, false),
        OwnAsked::new(acct, f.user(NEW), ReachStep::DirectChat, false),
    ] {
        batch.pairs[0].own = Some(other);
        let answers = f.run(&batch, false).await;
        assert!(matches!(answers[..], [Answer::AsksOwn(_)]), "{answers:?}");
    }
    assert_eq!(f.held.sent(), []);
    batch.pairs[0].own = asked;
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
    assert_eq!(f.held.sent().len(), 1);
}

/// One person is invited, or has a ban lifted, without a question. An
/// invitation waits for a pause as every act does.
#[tokio::test]
async fn an_invitation_and_a_lifted_ban_are_one_request_each() {
    let f = fixture().await;
    *f.held.pauses.lock().expect("lock") = 2;
    let answers = f.run(&f.batch(Act::Invite, &[(NEW, None)]), false).await;
    assert_eq!(answers, [Answer::Done]);
    assert_eq!(
        f.held.sent(),
        [("invite".into(), json!({ "user_id": NEW, "reason": "spam" }))]
    );
    f.held
        .set("m.room.member", BEN, json!({ "membership": "ban" }));
    let answers = f.run(&f.batch(Act::Unban, &[(BEN, None)]), false).await;
    assert_eq!(answers, [Answer::Done]);
    let sent = f.held.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "unban");
}

/// An answer to a request lets in who still asks, and nobody who withdrew or
/// was turned down meanwhile, whatever the list said (MO-24, B1413).
#[tokio::test]
async fn an_answer_lets_in_only_who_still_asks() {
    let f = fixture().await;
    let mut batch = f.batch(Act::Invite, &[(NEW, None)]);
    batch.answers = true;
    let gone = Answer::Refused(Refusal::NotAsking);
    assert_eq!(f.run(&batch, false).await, [gone]);
    f.held
        .set("m.room.member", NEW, json!({ "membership": "leave" }));
    assert_eq!(f.run(&batch, false).await, [gone]);
    assert_eq!(f.held.sent(), []);
    f.held
        .set("m.room.member", NEW, json!({ "membership": "knock" }));
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
    assert_eq!(f.held.sent().len(), 1);
}

/// In an encrypted room an invitation that shares the history says so when
/// it fails, and can go out without it (Q70). Then the answer is the
/// homeserver's own.
#[tokio::test]
async fn an_invitation_can_go_without_the_history() {
    let f = fixture_with(|held| {
        held.set(
            "m.room.encryption",
            "",
            json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
        );
    })
    .await;
    *f.held.refuses.lock().expect("lock") = true;
    let mut batch = f.batch(Act::Invite, &[(NEW, None)]);
    assert_eq!(
        f.run(&batch, false).await,
        [Answer::Failed(Failure::HistoryUnshared)]
    );
    batch.unshared = true;
    assert_eq!(
        f.run(&batch, false).await,
        [Answer::Failed(Failure::NotAllowed)]
    );
    *f.held.refuses.lock().expect("lock") = false;
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
    assert_eq!(f.held.sent().len(), 1);
}

/// Two commands that change the levels of one room at the same time take
/// turns, and neither writes over what the other wrote (D681).
#[tokio::test]
async fn two_changes_of_levels_keep_each_other() {
    let f = fixture().await;
    let asked = f.asked(Act::SetLevel(25), &[BEN, CLEO]).await;
    let (events, _heard) = mpsc::unbounded_channel();
    let mut moderation = Moderation::new(
        f.client.clone(),
        AcctId::new_random(),
        f.keys.clone(),
        (f.gate.clone(), f.reaches.clone()),
        events,
        Busy::default(),
        Turns::default(),
    );
    let mut runs = Vec::new();
    for (user, agreed) in [(BEN, asked[0]), (CLEO, asked[1])] {
        let (steers, stop) = stopper();
        let (answers, heard) = mpsc::unbounded_channel();
        let batch = f.batch(Act::SetLevel(25), &[(user, agreed)]);
        moderation.command(ModerationCommand::Act {
            batch,
            stop,
            answers,
        });
        runs.push((steers, heard));
    }
    for (_steers, heard) in &mut runs {
        assert_eq!(heard.recv().await, Some((0, Answer::Done)));
    }
    let levels = f.held.get("m.room.power_levels");
    let of = |user: &str| levels["users"][user].as_i64();
    assert_eq!((of(BEN), of(CLEO)), (Some(25), Some(25)));
}

/// Where the answer to an invitation with the history was lost, the room
/// says whether the person is invited.
#[tokio::test]
async fn an_invitation_whose_answer_was_lost_is_done() {
    let f = fixture_with(|held| {
        held.set(
            "m.room.encryption",
            "",
            json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
        );
    })
    .await;
    *f.held.loses_answers.lock().expect("lock") = true;
    let mut batch = f.batch(Act::Invite, &[(NEW, None)]);
    batch.reason = None;
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
}

/// The SDK's invitation, which shares the history, takes no reason. So the
/// invitation goes out once more with it, and where that fails the answer
/// says that the person is invited all the same.
#[tokio::test]
async fn an_invitation_with_the_history_says_why_after_it() {
    let f = fixture_with(|held| {
        held.set(
            "m.room.encryption",
            "",
            json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
        );
    })
    .await;
    let plain = || ("invite".to_owned(), json!({ "user_id": NEW }));
    let mut batch = f.batch(Act::Invite, &[(NEW, None)]);
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
    let reasoned = json!({ "user_id": NEW, "reason": "spam" });
    assert_eq!(f.held.sent(), [plain(), ("invite".into(), reasoned)]);

    // A pause before the reason. Where the invitation still stands it goes
    // out then; somebody who declined it meanwhile is not invited again.
    let again = json!({ "user_id": NEW, "reason": "spam" });
    for (now, sent) in [
        ("invite", vec![plain(), ("invite".into(), again)]),
        ("leave", vec![plain()]),
    ] {
        f.held
            .set("m.room.member", NEW, json!({ "membership": "leave" }));
        *f.held.pauses_reasons.lock().expect("lock") = 1;
        *f.held.meanwhile.lock().expect("lock") = Some((
            "m.room.member".into(),
            NEW.into(),
            json!({ "membership": now }),
        ));
        let answer = if now == "invite" {
            Answer::Done
        } else {
            Answer::Failed(Failure::ReasonNotSent)
        };
        assert_eq!(f.run(&batch, false).await, [answer]);
        assert_eq!(f.held.sent(), sent, "{now}");
    }
    f.held
        .set("m.room.member", NEW, json!({ "membership": "leave" }));

    *f.held.refuses_reasons.lock().expect("lock") = true;
    assert_eq!(
        f.run(&batch, false).await,
        [Answer::Failed(Failure::ReasonNotSent)]
    );
    assert_eq!(f.held.sent(), [plain()]);

    batch.reason = None;
    assert_eq!(f.run(&batch, false).await, [Answer::Done]);
    assert_eq!(f.held.sent(), [plain()], "one request without a reason");
}

/// Stopping keeps what is left from being sent, and says so.
#[tokio::test]
async fn a_stop_sends_nothing_more() {
    let f = fixture().await;
    let asked = f.asked(Act::Remove, &[BEN, CLEO]).await;
    let batch = f.batch(Act::Remove, &[(BEN, asked[0]), (CLEO, asked[1])]);
    let (answers, mut heard) = mpsc::unbounded_channel();
    let (stopper, stop) = stopper();
    stopper.stop();
    let guards = (&f.gate, &f.reaches);
    run_batch(&f.client, &f.keys, guards, &batch, false, stop, &answers).await;
    for at in 0..2 {
        assert_eq!(
            heard.recv().await,
            Some((at, Answer::Failed(Failure::Stopped)))
        );
    }
    assert_eq!(f.held.sent(), []);
}

/// While the user has a batch paused nothing is sent, and what they agreed
/// to is judged again when it goes on: one of the two was let go meanwhile
/// (D681). The view hears of each request that is on its way, and of the one
/// the homeserver put off.
#[tokio::test]
async fn a_paused_batch_is_judged_again() {
    let f = fixture().await;
    let asked = f.asked(Act::Remove, &[BEN, CLEO]).await;
    let batch = f.batch(Act::Remove, &[(BEN, asked[0]), (CLEO, asked[1])]);
    let (answers, mut heard) = mpsc::unbounded_channel();
    let (mut stopper, stop) = stopper();
    let mut ways = stopper.ways().expect("asked for once");
    stopper.hold();
    let guards = (&f.gate, &f.reaches);
    let run = run_batch(&f.client, &f.keys, guards, &batch, false, stop, &answers);
    let ((), ()) = tokio::join!(run, async {
        let quiet = tokio::time::timeout(Duration::from_millis(80), heard.recv());
        assert!(quiet.await.is_err(), "it is paused");
        assert_eq!(f.held.sent(), []);
        f.held
            .set("m.room.member", BEN, json!({ "membership": "leave" }));
        *f.held.pauses.lock().expect("lock") = 1;
        stopper.go_on();
        assert_eq!(
            heard.recv().await,
            Some((0, Answer::Refused(Refusal::NotThere)))
        );
        assert_eq!(heard.recv().await, Some((1, Answer::Done)));
    });
    for way in [Way::Out, Way::PutOff, Way::Out] {
        assert_eq!(ways.recv().await, Some((1, way)));
    }
    assert_eq!(ways.recv().await, None);
    assert_eq!(f.held.sent().len(), 1);
}

/// In a room the user keeps read-only (D350) no act and no edit is sent,
/// and a dry run says so before the user is asked anything.
#[tokio::test]
async fn a_read_only_room_holds_back_acts_and_edits() {
    let mut f = fixture().await;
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
    let held_back = Failure::HeldBack(HeldBack::ReadOnly);
    for act in [
        Act::Invite,
        Act::Remove,
        Act::Ban,
        Act::Unban,
        Act::SetLevel(50),
    ] {
        for dry in [true, false] {
            let answers = f.run(&f.batch(act, &[(BEN, None)]), dry).await;
            assert_eq!(answers, [Answer::Failed(held_back)]);
        }
    }
    assert_eq!(
        f.edit(RoomEdit::Name("Den".into()), None).await,
        EditAnswer::Failed(held_back)
    );
    assert_eq!(f.held.sent(), []);
}

fn deny(entry: &str) -> RoomEdit {
    RoomEdit::Servers(ServersEdit {
        deny_add: vec![entry.into()],
        ..ServersEdit::default()
    })
}

/// A list that would shut out the account's own server is never sent. One
/// that shuts out a server with members asks and names it, and goes on top
/// of what the homeserver holds.
#[tokio::test]
async fn a_server_list_never_shuts_out_its_writer() {
    let f = fixture().await;
    let own = f.client.user_id().expect("logged in").server_name();
    for entry in ["*", own.host()] {
        assert_eq!(f.edit(deny(entry), None).await, EditAnswer::ShutsOutOwn);
    }
    assert_eq!(f.held.sent(), []);

    f.held.set(
        "m.room.server_acl",
        "",
        json!({ "allow": ["*"], "deny": ["bad.example"], "org.unknown": 1 }),
    );
    let question = Question::Servers {
        room: f.room(),
        names: vec!["b.example".into()],
    };
    assert_eq!(
        f.edit(deny("B.example"), None).await,
        EditAnswer::Asks(question.clone())
    );
    assert_eq!(f.held.sent(), []);
    assert_eq!(
        f.edit(deny("B.example"), Some(question.clone())).await,
        EditAnswer::Done
    );
    let sent = f.held.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["allow"], json!(["*"]));
    assert_eq!(sent[0].1["deny"], json!(["bad.example", "B.example"]));
    assert_eq!(sent[0].1["org.unknown"], 1);

    // What was agreed to for one server is not agreed to for two.
    assert_eq!(
        f.edit(deny("?.example"), Some(question)).await,
        EditAnswer::Asks(Question::Servers {
            room: f.room(),
            names: vec!["a.example".into(), "c.example".into()],
        })
    );
}

/// New permissions change only what was changed, and none above the
/// account's own power.
#[tokio::test]
async fn permissions_change_only_what_was_changed() {
    let f = fixture().await;
    let set = |name, level| RoomEdit::Levels(vec![LevelChange { name, level }]);
    assert_eq!(
        f.edit(set(LevelName::Ban, Some(60)), None).await,
        EditAnswer::LevelRefused(LevelName::Ban, LevelRefusal::AboveOwn)
    );
    assert_eq!(
        f.edit(set(LevelName::Event("org.kept".into()), Some(10)), None)
            .await,
        EditAnswer::Refused(EditRefusal::Unchanged)
    );
    let opens = Question::Levels {
        room: f.room(),
        opens: vec![LevelName::Redact],
        own_falls: false,
    };
    let open = set(LevelName::Redact, Some(0));
    assert_eq!(
        f.edit(open.clone(), None).await,
        EditAnswer::Asks(opens.clone())
    );
    assert_eq!(f.held.sent(), []);
    let mut wanted = f.held.get("m.room.power_levels");
    wanted["redact"] = json!(0);
    assert_eq!(f.edit(open, Some(opens)).await, EditAnswer::Done);
    assert_eq!(f.held.sent(), [("m.room.power_levels".into(), wanted)]);
}

/// A name is one event, written trimmed; a room that no space holds has
/// nobody to let in; the public list is a request of its own that needs
/// the level of the room's address.
#[tokio::test]
async fn settings_are_one_request_each() {
    use kyubi_core::membership::JoinRule;
    let f = fixture().await;
    assert_eq!(
        f.edit(RoomEdit::Name(" The den ".into()), None).await,
        EditAnswer::Done
    );
    assert_eq!(
        f.held.sent(),
        [("m.room.name".into(), json!({ "name": "The den" }))]
    );
    assert_eq!(
        f.edit(RoomEdit::Join(JoinRule::Restricted, Vec::new()), None)
            .await,
        EditAnswer::NoSpace
    );
    assert_eq!(
        f.edit(RoomEdit::Join(JoinRule::Invite, Vec::new()), None)
            .await,
        EditAnswer::Refused(EditRefusal::Unchanged)
    );
    assert_eq!(f.held.sent(), []);
    assert_eq!(f.edit(RoomEdit::Listed(true), None).await, EditAnswer::Done);
    assert_eq!(
        f.held.sent(),
        [("list".into(), json!({ "visibility": "public" }))]
    );
}

/// A topic is Markdown and is written in every form over what the event
/// holds, a clear one has no form left, and one that could not be sent
/// without showing what it hides is not sent (D950).
#[tokio::test]
async fn a_topic_is_written_in_every_form() {
    const TOPIC: &str = "m.room.topic";
    let f = fixture_with(|held| {
        held.set(
            TOPIC,
            "",
            json!({
                "topic": "old",
                "m.topic": { "m.text": [{ "body": "old" }] },
                "org.unknown": "kept",
            }),
        );
    })
    .await;
    let set = |topic: &str| RoomEdit::Topic(topic.to_owned());
    assert_eq!(
        f.edit(set(" *Tea* and trains\n"), None).await,
        EditAnswer::Done
    );
    let written = json!({
        "topic": "*Tea* and trains",
        "m.topic": { "m.text": [
            { "body": "<em>Tea</em> and trains", "mimetype": "text/html" },
            { "body": "*Tea* and trains" },
        ] },
        "org.unknown": "kept",
    });
    assert_eq!(f.held.sent(), [(TOPIC.into(), written)]);
    let hidden = format!("||{}||", "a word ".repeat(9_000));
    assert_eq!(f.edit(set(&hidden), None).await, EditAnswer::SpoilerTooLong);
    assert_eq!(f.held.sent(), []);
    assert_eq!(f.edit(set(" "), None).await, EditAnswer::Done);
    let sent = f.held.sent();
    assert_eq!(sent[0].1["topic"], "");
    assert_eq!(sent[0].1["m.topic"], json!({ "m.text": [{ "body": "" }] }));
}

/// A new join rule lets in the rooms the user was shown, and none that an
/// earlier rule left behind unused. The rooms a restricted rule names
/// already stay, and so does what else is in the event.
#[tokio::test]
async fn a_join_rule_lets_in_the_rooms_shown() {
    use kyubi_core::membership::JoinRule;
    let f = fixture().await;
    let allow = |room: &str| json!([{ "type": "m.room_membership", "room_id": room }]);
    let club = f.keys.room(id("!club:a.example"));
    let rule = |rule| RoomEdit::Join(rule, vec![club]);
    f.held.set(
        "m.room.join_rules",
        "",
        json!({ "join_rule": "invite", "allow": allow("!left:c.example"), "org.unknown": 1 }),
    );
    assert_eq!(
        f.edit(RoomEdit::Join(JoinRule::Restricted, Vec::new()), None)
            .await,
        EditAnswer::NoSpace
    );
    assert_eq!(
        f.edit(rule(JoinRule::Restricted), None).await,
        EditAnswer::Done
    );
    assert_eq!(
        f.held.get("m.room.join_rules"),
        json!({ "join_rule": "restricted", "allow": allow("!club:a.example"), "org.unknown": 1 })
    );

    // Another administrator's room, not in the account's store.
    f.held.set(
        "m.room.join_rules",
        "",
        json!({ "join_rule": "restricted", "allow": allow("!theirs:a.example") }),
    );
    assert_eq!(
        f.edit(rule(JoinRule::KnockRestricted), None).await,
        EditAnswer::Done
    );
    assert_eq!(
        f.held.get("m.room.join_rules"),
        json!({ "join_rule": "knock_restricted", "allow": allow("!theirs:a.example") })
    );
    assert_eq!(f.edit(rule(JoinRule::Invite), None).await, EditAnswer::Done);
    assert_eq!(
        f.held.get("m.room.join_rules"),
        json!({ "join_rule": "invite" })
    );
}

/// What a setting is changed from is what the homeserver holds, which no
/// sync has brought here; what cannot be undone or opens the room asks.
#[tokio::test]
async fn a_setting_is_compared_with_the_homeservers() {
    use kyubi_core::membership::JoinRule;
    use kyubi_core::moderation::{History, Warning};
    let f = fixture().await;
    let public = || RoomEdit::Join(JoinRule::Public, Vec::new());
    let asks = Question::Setting(Warning::AnyoneJoins);
    assert_eq!(f.edit(public(), None).await, EditAnswer::Asks(asks.clone()));
    assert_eq!(f.held.sent(), []);
    assert_eq!(f.edit(public(), Some(asks)).await, EditAnswer::Done);
    assert_eq!(
        f.edit(public(), None).await,
        EditAnswer::Refused(EditRefusal::Unchanged)
    );
    assert_eq!(
        f.edit(RoomEdit::History(History::Shared), None).await,
        EditAnswer::Refused(EditRefusal::Unchanged)
    );
    assert_eq!(
        f.edit(RoomEdit::History(History::Joined), None).await,
        EditAnswer::Done
    );
    assert_eq!(
        f.held.get("m.room.history_visibility"),
        json!({ "history_visibility": "joined" })
    );
    assert_eq!(
        f.edit(RoomEdit::Encrypt, None).await,
        EditAnswer::Asks(Question::Setting(Warning::CannotUndo))
    );
    f.held.set(
        "m.room.encryption",
        "",
        json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
    );
    assert_eq!(
        f.edit(RoomEdit::Encrypt, None).await,
        EditAnswer::Refused(EditRefusal::Unchanged)
    );
}

/// Turns the room's encryption on, with its state too, and has the
/// homeserver ask `level` for encrypted state.
fn sealed(held: &Held, level: u64) {
    held.set(
        "m.room.encryption",
        "",
        json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "io.element.msc4362.encrypt_state_events": true,
        }),
    );
    held.set("m.room.name", "", json!({ "name": "The old den" }));
    let mut levels = held.get("m.room.power_levels");
    levels["events"]["m.room.encrypted"] = json!(level);
    held.set("m.room.power_levels", "", levels);
}

/// In a room whose state is encrypted a name and a topic leave encrypted,
/// under the type and key they are, and what a homeserver acts on leaves as
/// it is (ST-5, D1092). The next change starts from the encrypted value.
#[tokio::test]
async fn a_name_leaves_encrypted_where_the_rooms_state_is() {
    let f = fixture_with(|held| sealed(held, 50)).await;
    f.server.mock_crypto_endpoints_preset().await;
    for edit in [
        RoomEdit::Name("The den".into()),
        RoomEdit::Topic("Red foxes".into()),
        RoomEdit::Name("The burrow".into()),
    ] {
        assert_eq!(f.edit(edit, None).await, EditAnswer::Done);
        let sent = f.held.sent();
        assert_eq!(sent.len(), 1);
        for (kind, body) in sent {
            assert_eq!(kind, "m.room.encrypted");
            assert_eq!(body["algorithm"], "m.megolm.v1.aes-sha2");
            let body = body.to_string();
            // With their spaces: a short word alone turns up in a ciphertext
            // by chance, which has none.
            for said in ["The den", "Red foxes", "The burrow"] {
                assert!(!body.contains(said), "{body}");
            }
        }
    }
    let state = f.held.state.lock().expect("lock").clone();
    let sealed = state
        .keys()
        .filter(|(_, kind, _)| kind == "m.room.encrypted");
    let sealed: Vec<_> = sealed.map(|(_, _, key)| key.as_str()).collect();
    assert_eq!(sealed, ["m.room.name:", "m.room.topic:"]);
    assert_eq!(f.held.get("m.room.name"), json!({ "name": "The old den" }));

    let edit = f.edit(deny("bad.example"), None).await;
    assert_eq!(edit, EditAnswer::Done);
    let sent = f.held.sent();
    assert_eq!(
        sent.first().map(|(kind, _)| &**kind),
        Some("m.room.server_acl")
    );
}

/// There the homeserver asks for the level of encrypted events, whatever
/// the room asks for a name.
#[tokio::test]
async fn an_encrypted_name_needs_the_level_of_encrypted_events() {
    let f = fixture_with(|held| sealed(held, 60)).await;
    let edit = f.edit(RoomEdit::Name("The den".into()), None).await;
    assert_eq!(edit, EditAnswer::Refused(EditRefusal::Level(60)));
    assert_eq!(f.held.sent(), []);
}

/// Nothing leaves for a change that was given up on while the SDK still made
/// ready to encrypt it: it would undo a newer one.
#[tokio::test]
async fn an_encrypted_name_given_up_on_does_not_go_out_later() {
    let f = fixture_with(|held| sealed(held, 50)).await;
    f.server.mock_crypto_endpoints_preset().await;
    let slow = ResponseTemplate::new(200)
        .set_body_json(json!({ "chunk": f.held.members(ROOM) }))
        .set_delay(Duration::from_millis(600));
    Mock::given(path_regex("/members$"))
        .respond_with(slow)
        .with_priority(1)
        .mount(f.server.server())
        .await;
    let edit = f.edit(RoomEdit::Name("The den".into()), None);
    let given_up = tokio::time::timeout(Duration::from_millis(300), edit).await;
    given_up.expect_err("the keys are not asked for yet");
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(f.held.sent(), []);

    let edit = f.edit(RoomEdit::Name("The burrow".into()), None).await;
    assert_eq!(edit, EditAnswer::Done);
    assert_eq!(f.held.sent().len(), 1);
}

/// Whether a room's state is encrypted is asked of the homeserver too, whose
/// syncs may be behind; what this account can't encrypt yet isn't sent.
#[tokio::test]
async fn a_name_is_not_sent_in_the_clear_before_a_sync_says_so() {
    let megolm = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let f = fixture_with(|held| held.set("m.room.encryption", "", megolm)).await;
    sealed(&f.held, 50);
    let edit = f.edit(RoomEdit::Name("The den".into()), None).await;
    assert_eq!(edit, EditAnswer::Failed(Failure::NotEncrypted));
    assert_eq!(f.held.sent(), []);
}

/// Cleans `file` as the actor does for a room's picture.
async fn cleaned(file: Vec<u8>) -> Result<NewPicture, PictureError> {
    let pictures = Pictures::new(Decoder::in_process_with(|_| None));
    clean(&pictures, AcctId::new_random(), file).await
}

/// A small PNG.
fn png() -> Vec<u8> {
    let mut file = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([30, 120, 60, 255]))
        .write_to(&mut file, image::ImageFormat::Png)
        .expect("a picture");
    file.into_inner()
}

/// Has the homeserver answer uploads with `answer`.
async fn takes_uploads(f: &Fixture, answer: ResponseTemplate) {
    Mock::given(path_regex(r"^/_matrix/client/v1/media/config$"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "m.upload.size": 1_000_000 })),
        )
        .mount(f.server.server())
        .await;
    Mock::given(path_regex(r"^/_matrix/media/[^/]+/upload"))
        .respond_with(answer)
        .mount(f.server.server())
        .await;
}

/// How often something was uploaded.
async fn uploads(f: &Fixture) -> usize {
    let requests = f.server.server().received_requests().await;
    let requests = requests.expect("they are recorded");
    let uploads = requests
        .iter()
        .filter(|r| r.url.path().starts_with("/_matrix/media/"));
    uploads.count()
}

/// A room gets a picture, which is uploaded once whatever pause the
/// homeserver asks for, and loses it again. What the event said of the
/// picture before goes, and what Kyubi does not know stays.
#[tokio::test]
async fn a_room_gets_a_picture_and_loses_it() {
    let f = fixture_with(|held| {
        let info = json!({ "w": 1, "h": 1 });
        let old = json!({ "url": "mxc://a.example/old", "info": info, "org.kept": true });
        held.set("m.room.avatar", "", old);
    })
    .await;
    let taken = json!({ "content_uri": "mxc://a.example/new" });
    takes_uploads(&f, ResponseTemplate::new(200).set_body_json(taken)).await;
    *f.held.pauses.lock().expect("lock") = 1;
    let picture = cleaned(png()).await.expect("a picture");
    assert!(picture.shown().is_some(), "it can be looked at before");
    let edit = f.edit(RoomEdit::Picture(Some(picture)), None).await;
    assert_eq!(edit, EditAnswer::Done);
    let new = json!({ "url": "mxc://a.example/new", "org.kept": true });
    assert_eq!(f.held.sent(), [("m.room.avatar".to_owned(), new)]);
    assert_eq!(uploads(&f).await, 1);

    let edit = f.edit(RoomEdit::Picture(None), None).await;
    assert_eq!(edit, EditAnswer::Done);
    let none = json!({ "org.kept": true });
    assert_eq!(f.held.sent(), [("m.room.avatar".to_owned(), none)]);
    assert_eq!(uploads(&f).await, 1);
}

/// An upload stays on the homeserver. So nothing is uploaded for a room that
/// takes no picture from this account, and nothing is written where the
/// homeserver does not take the picture.
#[tokio::test]
async fn a_picture_is_uploaded_only_for_a_room_that_takes_it() {
    let f = fixture_with(|held| {
        let mut levels = held.get("m.room.power_levels");
        levels["events"]["m.room.avatar"] = json!(100);
        held.set("m.room.power_levels", "", levels);
    })
    .await;
    let taken = json!({ "content_uri": "mxc://a.example/new" });
    takes_uploads(&f, ResponseTemplate::new(200).set_body_json(taken)).await;
    let picture = cleaned(png()).await.expect("a picture");
    let edit = f.edit(RoomEdit::Picture(Some(picture)), None).await;
    assert_eq!(edit, EditAnswer::Refused(EditRefusal::Level(100)));
    assert_eq!(uploads(&f).await, 0);

    let f = fixture().await;
    takes_uploads(&f, ResponseTemplate::new(413)).await;
    let picture = cleaned(png()).await.expect("a picture");
    let edit = f.edit(RoomEdit::Picture(Some(picture)), None).await;
    assert_eq!(edit, EditAnswer::Picture(PictureError::NotTaken));
    assert_eq!(f.held.sent(), []);

    let none = cleaned(b"%PDF-1.7 hello".to_vec()).await;
    assert_eq!(none.err(), Some(PictureError::NotAPicture));
}

/// The upload stands in the account's line as every act does: it waits for
/// as long as the homeserver wants, and is over once the user stops. What was
/// uploaded is not uploaded again when the change itself failed.
#[tokio::test]
async fn an_upload_waits_stops_and_is_kept() {
    let taken = json!({ "content_uri": "mxc://a.example/new" });
    let taken = || ResponseTemplate::new(200).set_body_json(taken.clone());
    let f = fixture().await;
    let slow = json!({
        "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
    });
    Mock::given(path_regex(r"^/_matrix/media/[^/]+/upload"))
        .respond_with(ResponseTemplate::new(429).set_body_json(slow))
        .up_to_n_times(1)
        .mount(f.server.server())
        .await;
    takes_uploads(&f, taken()).await;
    let picture = cleaned(png()).await.expect("a picture");
    let set = || RoomEdit::Picture(Some(picture.clone()));
    *f.held.refuses.lock().expect("lock") = true;
    let refused = EditAnswer::Failed(Failure::NotAllowed);
    assert_eq!(f.edit(set(), None).await, refused);
    assert_eq!(uploads(&f).await, 2, "once put off, and once taken");
    *f.held.refuses.lock().expect("lock") = false;
    assert_eq!(f.edit(set(), None).await, EditAnswer::Done);
    assert_eq!(uploads(&f).await, 2);

    // Stopped as the room was read, and while the upload is under way.
    for reading in [true, false] {
        let f = fixture().await;
        let (stopper, stop) = stopper();
        let stopper = Arc::new(stopper);
        let stops = Arc::clone(&stopper);
        let path = if reading {
            r"/state/m\.room\.avatar"
        } else {
            "/_matrix/media/[^/]+/upload"
        };
        Mock::given(path_regex(path))
            .respond_with(move |_: &Request| {
                stops.stop();
                let none = json!({ "errcode": "M_NOT_FOUND", "error": "none" });
                let none = ResponseTemplate::new(404).set_body_json(none);
                let waits = Duration::from_secs(if reading { 0 } else { 60 });
                none.set_delay(waits)
            })
            .with_priority(1)
            .mount(f.server.server())
            .await;
        takes_uploads(&f, taken()).await;
        let new = cleaned(png()).await.expect("a picture");
        let changes = [RoomChange {
            room: f.room(),
            edit: RoomEdit::Picture(Some(new)),
            agreed: None,
        }];
        let (answers, mut heard) = mpsc::unbounded_channel();
        run_edits(&f.client, &f.keys, &f.gate, &changes, false, stop, &answers).await;
        let answer = heard.recv().await.expect("an answer").1;
        assert_eq!(answer, EditAnswer::Failed(Failure::Stopped));
        assert_eq!(uploads(&f).await, usize::from(!reading));
        assert_eq!(f.held.sent(), []);
    }
}

/// A picture that moves goes out as it is, so one larger than a room's
/// picture may be is refused, and not passed off as made smaller.
#[tokio::test]
async fn a_moving_picture_has_to_be_small() {
    let moving = |width| {
        let mut file = Vec::new();
        let mut gif = image::codecs::gif::GifEncoder::new(&mut file);
        for shade in [30, 200] {
            let frame = image::RgbaImage::from_pixel(width, 4, image::Rgba([shade, 120, 60, 255]));
            gif.encode_frame(image::Frame::new(frame)).expect("a frame");
        }
        drop(gif);
        file
    };
    let small = cleaned(moving(1024)).await.expect("a picture");
    assert!(small.moves());
    let large = cleaned(moving(1025)).await;
    assert_eq!(large.err(), Some(PictureError::MovesTooLarge));
}

const ALIAS: &str = "m.room.canonical_alias";

/// A room whose main address is `#tea:localhost`, listed beside one of
/// another homeserver, with a third that is in no list.
async fn with_addresses() -> Fixture {
    fixture_with(|held| {
        held.set(
            ALIAS,
            "",
            json!({
                "alias": "#tea:localhost", "alt_aliases": ["#tea:b.example"],
                "org.unknown": "kept",
            }),
        );
        let mut directory = held.directory.lock().expect("lock");
        for address in ["#tea:localhost", "#tea:b.example", "#old:localhost"] {
            directory.insert(address.into(), ROOM.into());
        }
        directory.insert("#coffee:localhost".into(), "!other:a.example".into());
        directory.insert("#coffee:b.example".into(), "!other:a.example".into());
        directory.insert("#green:b.example".into(), ROOM.into());
    })
    .await
}

fn addresses(wanted: &[(&str, Stands)]) -> RoomEdit {
    let mut edit = AddressesEdit::default();
    for (address, stands) in wanted {
        edit.want(address, *stands);
    }
    RoomEdit::Addresses(edit)
}

/// An address is made before the room names it and freed after the room has
/// stopped naming it, so that the room never names one that leads nowhere.
#[tokio::test]
async fn addresses_are_made_shown_and_freed_in_that_order() {
    let f = with_addresses().await;
    let edit = addresses(&[
        ("#tea:localhost", Stands::Gone),
        ("#new:localhost", Stands::Main),
        ("#green:b.example", Stands::Listed),
    ]);
    let asked = f.edit(edit.clone(), None).await;
    let question = Question::Addresses {
        room: f.room(),
        names: vec!["#tea:localhost".into()],
    };
    assert_eq!(asked, EditAnswer::Asks(question.clone()));
    assert_eq!(f.held.sent(), []);
    assert_eq!(f.edit(edit, Some(question)).await, EditAnswer::Done);
    let sent = f.held.sent();
    let names: Vec<&str> = sent.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["PUT #new:localhost", ALIAS, "DELETE #tea:localhost"]
    );
    assert_eq!(
        f.held.get(ALIAS),
        json!({
            "alias": "#new:localhost",
            "alt_aliases": ["#tea:b.example", "#green:b.example"],
            "org.unknown": "kept",
        })
    );
}

/// Agreeing to free one address frees no other.
#[tokio::test]
async fn an_address_is_freed_only_if_it_was_shown() {
    let f = with_addresses().await;
    let question = |names: &[&str]| Question::Addresses {
        room: f.room(),
        names: names.iter().map(ToString::to_string).collect(),
    };
    let edit = addresses(&[
        ("#tea:localhost", Stands::Gone),
        ("#old:localhost", Stands::Gone),
    ]);
    let EditAnswer::Asks(asked) = f
        .edit(edit.clone(), Some(question(&["#old:localhost"])))
        .await
    else {
        panic!("nothing was asked");
    };
    assert_eq!(f.held.sent(), []);
    let Question::Addresses { names, .. } = &asked else {
        panic!("another question: {asked:?}");
    };
    assert!(
        names.contains(&"#tea:localhost".to_owned()),
        "{}",
        names.len()
    );
    assert_eq!(f.edit(edit, Some(asked)).await, EditAnswer::Done);
    assert_eq!(f.held.leading_to(ROOM), [""; 0]);
}

/// An address that leads to another room is never written into this one.
#[tokio::test]
async fn an_address_of_another_room_is_named() {
    let f = with_addresses().await;
    for (address, refusal) in [
        (
            "#coffee:localhost",
            AddressRefusal::Taken("#coffee:localhost".into()),
        ),
        (
            "#coffee:b.example",
            AddressRefusal::Elsewhere("#coffee:b.example".into()),
        ),
        (
            "#nowhere:b.example",
            AddressRefusal::Elsewhere("#nowhere:b.example".into()),
        ),
    ] {
        let edit = addresses(&[(address, Stands::Main)]);
        assert_eq!(f.edit(edit, None).await, EditAnswer::Address(refusal));
        assert_eq!(f.held.sent(), []);
    }
    // One that is listed already leads here no longer.
    let gone = f
        .held
        .directory
        .lock()
        .expect("lock")
        .remove("#tea:b.example");
    assert!(gone.is_some());
    let edit = addresses(&[("#old:localhost", Stands::Main)]);
    assert_eq!(
        f.edit(edit, None).await,
        EditAnswer::Address(AddressRefusal::Event)
    );
}

/// After a pause the addresses are read again, so that what somebody else
/// wrote meanwhile stays, and what was done already is not done twice.
#[tokio::test]
async fn addresses_changed_during_a_pause_stay() {
    let f = with_addresses().await;
    *f.held.pauses.lock().expect("lock") = 1;
    *f.held.meanwhile.lock().expect("lock") = Some((
        ALIAS.into(),
        String::new(),
        json!({ "alias": "#tea:localhost", "alt_aliases": ["#green:b.example"] }),
    ));
    let edit = addresses(&[("#new:localhost", Stands::Listed)]);
    assert_eq!(f.edit(edit, None).await, EditAnswer::Done);
    assert_eq!(
        f.held.get(ALIAS),
        json!({
            "alias": "#tea:localhost",
            "alt_aliases": ["#green:b.example", "#new:localhost"],
        })
    );
    let made = f.held.sent();
    assert_eq!(
        made.iter()
            .filter(|(name, _)| name == "PUT #new:localhost")
            .count(),
        1
    );
}

/// A look makes, writes and frees nothing, and says already which address is
/// another room's, also where the user is asked about one too.
#[tokio::test]
async fn a_look_at_addresses_changes_nothing() {
    let f = with_addresses().await;
    let new = ("#new:localhost", Stands::Main);
    let taken = ("#coffee:localhost", Stands::Listed);
    let gone = ("#old:localhost", Stands::Gone);
    let look =
        async |wanted: &[(&str, Stands)]| f.edit_or_look(addresses(wanted), None, true).await;
    assert_eq!(look(&[new]).await, EditAnswer::Ready);
    let asks = look(&[new, gone]).await;
    assert!(matches!(asks, EditAnswer::Asks(Question::Addresses { .. })));
    let refusal = EditAnswer::Address(AddressRefusal::Taken("#coffee:localhost".into()));
    assert_eq!(look(&[new, taken]).await, refusal);
    assert_eq!(look(&[new, taken, gone]).await, refusal);
    assert_eq!(f.held.sent(), []);
}

/// What somebody else lists while addresses are made stays listed.
#[tokio::test]
async fn an_address_listed_while_others_are_made_stays() {
    let f = with_addresses().await;
    let content = json!({ "alias": "#tea:localhost", "alt_aliases": ["#green:b.example"] });
    *f.held.then.lock().expect("lock") = Some((1, content));
    let edit = addresses(&[("#new:localhost", Stands::Listed)]);
    assert_eq!(f.edit(edit, None).await, EditAnswer::Done);
    let now = json!({
        "alias": "#tea:localhost",
        "alt_aliases": ["#green:b.example", "#new:localhost"],
    });
    assert_eq!(f.held.get(ALIAS), now);
}

/// Somebody else lists an address again that is about to be freed: it is
/// taken from the list once more first, and never freed while it is there.
#[tokio::test]
async fn an_address_is_not_freed_while_the_room_names_it() {
    let f = with_addresses().await;
    let content = json!({ "alt_aliases": ["#tea:b.example", "#tea:localhost"] });
    *f.held.then.lock().expect("lock") = Some((1, content));
    let edit = addresses(&[("#tea:localhost", Stands::Gone)]);
    let question = Question::Addresses {
        room: f.room(),
        names: vec!["#tea:localhost".into()],
    };
    assert_eq!(f.edit(edit, Some(question)).await, EditAnswer::Done);
    let sent = f.held.sent();
    let names: Vec<&str> = sent.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [ALIAS, ALIAS, "DELETE #tea:localhost"]);
    assert_eq!(
        f.held.get(ALIAS),
        json!({ "alt_aliases": ["#tea:b.example"] })
    );
}

/// A pause between two requests goes on with what is left, whichever request
/// it holds up, and the step is not told to have done nothing: an address
/// was made before it.
#[tokio::test]
async fn a_change_of_addresses_goes_on_after_a_pause() {
    for passes in 0..4 {
        let f = with_addresses().await;
        *f.held.passes.lock().expect("lock") = passes;
        *f.held.pauses.lock().expect("lock") = 1;
        let edit = addresses(&[
            ("#new:localhost", Stands::Main),
            ("#tea:localhost", Stands::Gone),
            ("#old:localhost", Stands::Gone),
        ]);
        let question = Question::Addresses {
            room: f.room(),
            names: vec!["#tea:localhost".into(), "#old:localhost".into()],
        };
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (mut stopper, stop) = stopper();
        let mut ways = stopper.ways().expect("the first to ask");
        let changes = [RoomChange {
            room: f.room(),
            edit,
            agreed: Some(question),
        }];
        let (client, keys, gate) = (&f.client, &f.keys, &f.gate);
        run_edits(client, keys, gate, &changes, false, stop, &answers).await;
        let answer = heard.recv().await.expect("an answer").1;
        assert_eq!(answer, EditAnswer::Done, "{passes}");
        let sent = f.held.sent();
        let mut names: Vec<&str> = sent.iter().map(|(name, _)| name.as_str()).collect();
        names[2..].sort_unstable();
        let all = [
            "PUT #new:localhost",
            ALIAS,
            "DELETE #old:localhost",
            "DELETE #tea:localhost",
        ];
        assert_eq!(names, all, "{passes}");
        let mut put_off = 0;
        while let Ok((_, way)) = ways.try_recv() {
            put_off += u32::from(way == Way::PutOff);
        }
        assert_eq!(put_off, u32::from(passes == 0), "{passes}");
    }
}

/// A homeserver that lets nobody free an address says so after the rest was
/// done, and one that somebody else freed meanwhile is no failure.
#[tokio::test]
async fn a_change_of_addresses_can_be_done_in_part() {
    let f = with_addresses().await;
    *f.held.keeps.lock().expect("lock") = true;
    let edit = addresses(&[("#tea:localhost", Stands::Gone)]);
    let question = Question::Addresses {
        room: f.room(),
        names: vec!["#tea:localhost".into()],
    };
    let answer = f.edit(edit.clone(), Some(question.clone())).await;
    let partly = AddressRefusal::Partly(Failure::NotAllowed);
    assert_eq!(answer, EditAnswer::Address(partly));
    assert_eq!(f.held.get(ALIAS)["alias"], Value::Null);
    *f.held.keeps.lock().expect("lock") = false;
    *f.held.loses_address.lock().expect("lock") = true;
    assert_eq!(f.edit(edit, Some(question)).await, EditAnswer::Done);
}

/// Who may not write the room's event makes no address for it either.
#[tokio::test]
async fn addresses_need_the_level_of_the_rooms_event() {
    let f = fixture_with(|held| {
        held.set(
            "m.room.power_levels",
            "",
            json!({ "users": { ADA: 100, OWN: 50 }, "events": { ALIAS: 60 } }),
        );
    })
    .await;
    let edit = addresses(&[("#new:localhost", Stands::Unlisted)]);
    assert_eq!(
        f.edit(edit, None).await,
        EditAnswer::Refused(EditRefusal::Level(60))
    );
    assert_eq!(f.held.sent(), []);
}
