// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `read_only_requests` drives a started actor with: a homeserver that
//! takes every request and keeps it, an account with rooms of every kind,
//! and a settings route whose `writing.composer.read_only` a test sets by room. It
//! has no tests of its own. Every identifier is synthetic.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Events, Options, PageAnswer,
    RestartBounds, page_reply,
};
use kyubi_matrix::account::attachments;
use kyubi_matrix::account::broadcast::KEEP_OUT;
use kyubi_matrix::account::crypto::{FlowKey, VerificationStep};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::held::Held;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::{
    RoomRequest, RoomSettingsLookups, RoomsOwn, SpaceSetting,
};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow, UserKey};
use kyubi_matrix::account::saved::{SavedCommand, SavedId};
use kyubi_matrix::account::spaces::{HierarchyUpdate, SpaceChild, SpaceRef};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use matrix_sdk::ruma::UserId;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{any, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, Ed25519SecretKey};
use matrix_sdk_test::test_json::keys_query_sets::{
    KeyQueryResponseTemplate, KeyQueryResponseTemplateDeviceOptions,
};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{STEP, client_and_writer};

/// The account's own user.
pub(crate) const ME: &str = "@alice:hs.test";
/// Who made the rooms, and has the direct room with the account.
pub(crate) const CAROL: &str = "@carol:hs.test";
/// Carol's device.
pub(crate) const CAROLS: &str = "CAROLDEV";
/// The account's device, and the one it has besides.
const OWN: &str = "ALICEDEV";
const PHONE: &str = "ALICEPHONE";
/// Members of the rooms to act on, one an act.
pub(crate) const BEN: &str = "@ben:hs.test";
pub(crate) const DAN: &str = "@dan:hs.test";
pub(crate) const FAY: &str = "@fay:hs.test";
/// Somebody banned from the rooms.
pub(crate) const EVE: &str = "@eve:hs.test";
/// Somebody in none of the rooms.
pub(crate) const NEW: &str = "@new:hs.test";

/// The two rooms a test compares: one it makes read-only, and its neighbour.
/// They hold the same things.
pub(crate) const QUIET: &str = "!quiet:hs.test";
pub(crate) const OPEN: &str = "!open:hs.test";
/// Two joined spaces. [`ATTIC`] lists the two rooms above.
pub(crate) const SHELF: &str = "!shelf:hs.test";
pub(crate) const ATTIC: &str = "!attic:hs.test";
/// The direct room with [`CAROL`].
pub(crate) const DIRECT: &str = "!direct:hs.test";
/// Rooms the account is invited to.
pub(crate) const INVITED: &str = "!invited:hs.test";
pub(crate) const WELCOME: &str = "!welcome:hs.test";
pub(crate) const UNWANTED: &str = "!unwanted:hs.test";
/// A room it asked to join.
pub(crate) const KNOCKED: &str = "!knocked:hs.test";
/// A joined room to leave.
pub(crate) const LEAVING: &str = "!leaving:hs.test";
/// A room that [`SHELF`] lists and the account is not in.
pub(crate) const CHILD: &str = "!child:hs.test";

/// How long the actor's events must stay quiet to count as settled.
const PAUSE: Duration = Duration::from_millis(400);

/// The state of a room: its content by type and key.
type State = BTreeMap<(String, String), Value>;

/// A request the homeserver got: its method, its path unescaped, its body.
#[derive(Clone, Debug)]
pub(crate) struct Got {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) body: Value,
}

impl Got {
    fn of(request: &Request) -> Self {
        let mut path = request.url.path().to_owned();
        for (escaped, plain) in [("%21", "!"), ("%24", "$"), ("%3A", ":"), ("%40", "@")] {
            path = path.replace(escaped, plain);
        }
        Self {
            method: request.method.as_str().to_owned(),
            path,
            body: serde_json::from_slice(&request.body).unwrap_or(Value::Null),
        }
    }

    /// Whether it asks the homeserver to change something. All but a few
    /// requests that are no `GET` count, so one nobody thought of does too.
    /// The rest is a client's upkeep, which goes on whatever the user does:
    /// syncing, its filter, its own device's keys and asking for others'.
    pub(crate) fn changes(&self) -> bool {
        let upkeep = ["/sync", "/filter", "/keys/upload", "/keys/query"];
        self.method != "GET" && !upkeep.iter().any(|end| self.path.ends_with(end))
    }
}

/// The homeserver: it holds the rooms' state, says yes to every request but
/// those a test has it refuse, and gives each event an ID of its own.
#[derive(Clone, Default)]
pub(crate) struct Homeserver {
    state: Arc<Mutex<BTreeMap<String, State>>>,
    account_data: Arc<Mutex<BTreeMap<String, Value>>>,
    backup: Arc<Mutex<Option<Value>>>,
    sent: Arc<Mutex<u64>>,
    /// A request whose path holds one of these is refused with this status.
    pub(crate) refuses: Arc<Mutex<Vec<(&'static str, u16)>>>,
    /// The keys the account's device gave the homeserver, as `/keys/query`
    /// answers them.
    own_keys: Arc<Mutex<Value>>,
    /// Whether the account has a cross-signing identity from another device.
    identity: bool,
}

impl Homeserver {
    /// The ID of the event it took last.
    pub(crate) fn last_sent(&self) -> String {
        format!("$sent{}", self.sent.lock().expect("lock"))
    }
}

/// The public keys of Carol's identity and device and, where the account has
/// one from before, of its own identity with its other device. They are
/// fixed and synthetic.
fn fixed_keys(identity: bool) -> Value {
    let curve = Curve25519PublicKey::from_bytes([9; 32]);
    let of = |user: &str, device: &str, seed: u8| {
        let secret = |n: u8| Ed25519SecretKey::from_slice(&[seed + n; 32]);
        KeyQueryResponseTemplate::new(UserId::parse(user).expect("a user ID"))
            .with_cross_signing_keys(secret(0), secret(1), secret(2))
            .with_device(
                device.into(),
                &curve,
                &secret(3),
                KeyQueryResponseTemplateDeviceOptions::new().verified(true),
            )
            .build_response()
    };
    let mut all = json!({
        "device_keys": { ME: {} }, "master_keys": {}, "self_signing_keys": {},
        "user_signing_keys": {}, "failures": {},
    });
    let mut users = vec![of(CAROL, CAROLS, 10)];
    if identity {
        users.push(of(ME, PHONE, 20));
    }
    for user in users {
        let parts = [
            ("device_keys", json!(user.device_keys)),
            ("master_keys", json!(user.master_keys)),
            ("self_signing_keys", json!(user.self_signing_keys)),
            ("user_signing_keys", json!(user.user_signing_keys)),
        ];
        for (part, held) in parts {
            let held = held.as_object().expect("an object").clone();
            all[part].as_object_mut().expect("an object").extend(held);
        }
    }
    all
}

/// Adds the entries of `more` to `held`, and those of what both hold.
fn merge(held: &mut Value, more: &Value) {
    match (held.as_object_mut(), more.as_object()) {
        (Some(held), Some(more)) => {
            for (key, value) in more {
                merge(held.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        _ => *held = more.clone(),
    }
}

/// The one reply of the thread of `root`.
fn thread_reply(root: &str) -> Value {
    let room = if root.contains("quiet") { QUIET } else { OPEN };
    json!({
        "type": "m.room.message",
        "event_id": root.replace("root", "reply"),
        "room_id": room,
        "sender": CAROL,
        "origin_server_ts": 5_000,
        "content": {
            "msgtype": "m.text", "body": "in the thread",
            "m.relates_to": { "rel_type": "m.thread", "event_id": root },
        },
    })
}

impl Homeserver {
    fn get(&self, parts: &[&str]) -> Option<Value> {
        let state = self.state.lock().expect("lock");
        Some(match parts {
            ["rooms", room, "state", kind, rest @ ..] => {
                let key = rest.first().copied().unwrap_or_default();
                state
                    .get(*room)?
                    .get(&((*kind).to_owned(), key.to_owned()))?
                    .clone()
            }
            ["rooms", room, "members"] => {
                let members = state.get(*room)?.iter();
                let members: Vec<Value> = members
                    .filter(|((kind, _), _)| kind == "m.room.member")
                    .map(|((kind, key), content)| event(room, kind, key, content))
                    .collect();
                json!({ "chunk": members })
            }
            ["rooms", room, "event", id] => json!({
                "type": "m.room.message", "event_id": id, "room_id": room, "sender": CAROL,
                "origin_server_ts": 1_000,
                "content": { "msgtype": "m.text", "body": "root" },
            }),
            ["rooms", _, "relations", id, ..] if id.contains("root") => {
                json!({ "chunk": [thread_reply(id)] })
            }
            ["rooms", _, "relations" | "threads" | "messages", ..] => json!({ "chunk": [] }),
            ["rooms", room, "hierarchy"] => {
                let listed = |id: &str, kind: Option<&str>, children: Value| {
                    json!({
                        "room_id": id, "room_type": kind, "name": id, "num_joined_members": 2,
                        "world_readable": false, "guest_can_join": false,
                        "join_rule": "public", "children_state": children,
                    })
                };
                let child = json!([{
                    "type": "m.space.child", "state_key": CHILD, "sender": CAROL,
                    "origin_server_ts": 1, "content": { "via": ["hs.test"] },
                }]);
                json!({ "rooms": [
                    listed(room, Some("m.space"), child),
                    listed(CHILD, None, json!([])),
                ] })
            }
            ["user", _, "account_data", kind] => {
                self.account_data.lock().expect("lock").get(*kind)?.clone()
            }
            ["room_keys", "version"] => self.backup.lock().expect("lock").clone()?,
            ["room_keys", "keys"] => json!({ "rooms": {} }),
            ["room_keys", "keys", _] => json!({ "sessions": {} }),
            ["room_keys", ..] => return None,
            ["devices"] => json!({ "devices": [
                { "device_id": OWN, "display_name": "Here" },
                { "device_id": PHONE, "display_name": "Phone" },
            ] }),
            ["devices", device] => json!({ "device_id": device, "display_name": "Desk" }),
            ["profile", _] => json!({ "displayname": "Alice", "m.tz": "Etc/UTC" }),
            ["room_summary", room] | ["im.nheko.summary", "rooms", room, "summary"] => json!({
                "room_id": room, "num_joined_members": 2, "world_readable": false,
                "guest_can_join": false, "join_rule": "public", "name": "Seen first",
            }),
            ["media", "config"] => json!({ "m.upload.size": 1_000_000 }),
            ["directory", "list", "room", _] => json!({ "visibility": "private" }),
            _ => json!({}),
        })
    }

    fn change(&self, method: &str, parts: &[&str], body: &Value) -> Value {
        let numbered = |what: &str| {
            let mut sent = self.sent.lock().expect("lock");
            *sent += 1;
            format!("{what}{sent}")
        };
        match parts {
            ["rooms", room, "state", kind, rest @ ..] => {
                let key = rest.first().copied().unwrap_or_default();
                let mut state = self.state.lock().expect("lock");
                let room = state.entry((*room).to_owned()).or_default();
                room.insert(((*kind).to_owned(), key.to_owned()), body.clone());
                drop(state);
                json!({ "event_id": numbered("$state") })
            }
            ["rooms", _, "send" | "redact", ..] => json!({ "event_id": numbered("$sent") }),
            ["rooms", room, "join"] | ["join" | "knock", room] => json!({ "room_id": room }),
            ["account", "deactivate"] => json!({ "id_server_unbind_result": "success" }),
            ["createRoom"] => json!({ "room_id": format!("!{}:hs.test", numbered("made")) }),
            ["user", _, "account_data", kind] => {
                let mut held = self.account_data.lock().expect("lock");
                held.insert((*kind).to_owned(), body.clone());
                json!({})
            }
            ["room_keys", "version"] if method == "POST" => {
                let mut backup = body.clone();
                backup["version"] = json!("1");
                backup["count"] = json!(0);
                backup["etag"] = json!("1");
                *self.backup.lock().expect("lock") = Some(backup);
                json!({ "version": "1" })
            }
            ["room_keys", ..] => json!({ "count": 0, "etag": "1" }),
            ["keys", "query"] => {
                let mut all = fixed_keys(self.identity);
                merge(&mut all, &self.own_keys.lock().expect("lock"));
                all
            }
            ["keys", "upload"] => {
                let device = &body["device_keys"];
                if let Some(name) = device["device_id"].as_str() {
                    let own = json!({ "device_keys": { ME: { name: device } } });
                    merge(&mut self.own_keys.lock().expect("lock"), &own);
                }
                json!({ "one_time_key_counts": { "signed_curve25519": 50 } })
            }
            ["keys", "device_signing", "upload"] => {
                let mut own = self.own_keys.lock().expect("lock");
                for (part, kind) in [
                    ("master_key", "master_keys"),
                    ("self_signing_key", "self_signing_keys"),
                    ("user_signing_key", "user_signing_keys"),
                ] {
                    own[kind] = json!({ ME: body[part] });
                }
                json!({})
            }
            ["keys", "signatures", "upload"] => {
                let own = &body[ME];
                let devices = own.as_object().into_iter().flatten();
                let devices: Map<String, Value> = devices
                    .filter(|(_, signed)| signed.get("device_id").is_some())
                    .map(|(name, signed)| (name.clone(), signed.clone()))
                    .collect();
                let signed = json!({ "device_keys": { ME: devices } });
                merge(&mut self.own_keys.lock().expect("lock"), &signed);
                json!({ "failures": {} })
            }
            ["upload"] => json!({ "content_uri": format!("mxc://hs.test/{}", numbered("file")) }),
            _ => json!({}),
        }
    }
}

impl Respond for Homeserver {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let got = Got::of(request);
        let refused = self
            .refuses
            .lock()
            .expect("lock")
            .iter()
            .find_map(|(part, status)| {
                (got.path.contains(part) && got.changes()).then_some(*status)
            });
        if let Some(status) = refused {
            return ResponseTemplate::new(status)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
        }
        // Past `/_matrix`, the API's name and its version.
        let parts: Vec<&str> = got.path.split('/').skip(4).collect();
        let answer = if got.method == "GET" {
            self.get(&parts)
        } else {
            Some(self.change(&got.method, &parts, &got.body))
        };
        match answer {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(404)
                .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
        }
    }
}

/// A state event of `room`.
fn event(room: &str, kind: &str, key: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "state_key": key,
        "event_id": id(&format!("{kind}{}", key.replace([':', '@'], "-")), room),
        "room_id": room,
        "sender": if kind == "m.room.member" { key } else { CAROL },
        "origin_server_ts": 1,
        "content": content,
    })
}

/// The name of one of the tests' rooms: its ID's word.
fn word(room: &str) -> &str {
    let (name, _server) = room.split_once(':').unwrap_or((room, ""));
    name.trim_start_matches('!')
}

/// The ID of the event `what` of `room`.
pub(crate) fn id(what: &str, room: &str) -> String {
    format!("${what}-{}:hs.test", word(room))
}

/// The state of a joined room in which the account may do everything.
fn state_of(room: &str) -> State {
    let mut create = json!({ "room_version": "10", "creator": CAROL });
    if [SHELF, ATTIC].contains(&room) {
        create["type"] = json!("m.space");
    }
    let mut state = State::new();
    let mut set = |kind: &str, key: &str, content: Value| {
        state.insert((kind.to_owned(), key.to_owned()), content);
    };
    set("m.room.create", "", create);
    set("m.room.name", "", json!({ "name": word(room) }));
    set(
        "m.room.power_levels",
        "",
        json!({ "users": { CAROL: 100, ME: 100 }, "users_default": 0 }),
    );
    set("m.room.join_rules", "", json!({ "join_rule": "invite" }));
    set(
        "m.room.history_visibility",
        "",
        json!({ "history_visibility": "shared" }),
    );
    for member in [ME, CAROL] {
        set("m.room.member", member, json!({ "membership": "join" }));
    }
    if [QUIET, OPEN].contains(&room) {
        for member in [BEN, DAN, FAY] {
            set("m.room.member", member, json!({ "membership": "join" }));
        }
        set("m.room.member", EVE, json!({ "membership": "ban" }));
        set(
            "m.room.pinned_events",
            "",
            json!({ "pinned": [id("pinned", room)] }),
        );
    }
    let children: &[&str] = match room {
        SHELF => &[CHILD],
        ATTIC => &[QUIET, OPEN],
        _ => &[],
    };
    for child in children {
        set("m.space.child", child, json!({ "via": ["hs.test"] }));
    }
    state
}

/// What was said in [`QUIET`] and in [`OPEN`].
fn timeline_of(room: &str) -> Vec<Value> {
    let said = |what: &str, sender: &str, kind: &str, content: Value| {
        json!({
            "type": kind, "event_id": id(&what.replace(' ', "-"), room), "sender": sender,
            "origin_server_ts": 1_000, "content": content,
        })
    };
    let text = |what: &str, sender: &str| {
        said(
            what,
            sender,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": what }),
        )
    };
    vec![
        text("root", CAROL),
        text("pinned", CAROL),
        text("mine", ME),
        text("regretted", ME),
        text("doomed", ME),
        text("doomed too", CAROL),
        text("liked", CAROL),
        said(
            "like",
            ME,
            "m.reaction",
            json!({ "m.relates_to": {
                "rel_type": "m.annotation", "event_id": id("liked", room), "key": "+",
            } }),
        ),
        said(
            "poll",
            ME,
            "org.matrix.msc3381.poll.start",
            json!({
                "org.matrix.msc3381.poll.start": {
                    "question": { "org.matrix.msc1767.text": "Lunch?" },
                    "kind": "org.matrix.msc3381.poll.disclosed",
                    "max_selections": 1,
                    "answers": [
                        { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                        { "id": "b", "org.matrix.msc1767.text": "Soup" },
                    ],
                },
            }),
        ),
        text("last", CAROL),
    ]
}

/// The first answer of the room list's sync: every room, and which one is
/// the direct room with Carol.
fn first_sync(home: &Homeserver) -> Value {
    let mut rooms = Map::new();
    for room in [QUIET, OPEN, SHELF, ATTIC, DIRECT, LEAVING] {
        let state = state_of(room);
        let required: Vec<Value> = state
            .iter()
            .map(|((kind, key), content)| event(room, kind, key, content))
            .collect();
        let timeline = if [QUIET, OPEN].contains(&room) {
            timeline_of(room)
        } else {
            Vec::new()
        };
        rooms.insert(
            room.to_owned(),
            json!({
                "name": word(room), "initial": true, "required_state": required,
                "timeline": timeline, "joined_count": 2,
            }),
        );
        home.state
            .lock()
            .expect("lock")
            .insert(room.to_owned(), state);
    }
    for (room, membership) in [
        (INVITED, "invite"),
        (WELCOME, "invite"),
        (UNWANTED, "invite"),
        (KNOCKED, "knock"),
    ] {
        let sender = if membership == "knock" { ME } else { CAROL };
        let stripped = |kind: &str, key: &str, sender: &str, content: Value| json!({ "type": kind, "state_key": key, "sender": sender, "content": content });
        rooms.insert(
            room.to_owned(),
            json!({ "initial": true, "invite_state": [
                stripped("m.room.create", "", CAROL, json!({ "room_version": "10" })),
                stripped("m.room.name", "", CAROL, json!({ "name": word(room) })),
                stripped("m.room.member", ME, sender, json!({ "membership": membership })),
            ] }),
        );
    }
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": rooms.len() } },
        "rooms": rooms,
        "extensions": { "account_data": { "global": [
            { "type": "m.direct", "content": { CAROL: [DIRECT] } },
        ] } },
    })
}

/// The one command of a bot's that [`BOT_COMMAND`] names.
pub(crate) const BOT_COMMAND: &str = "wipe";

/// What the homeserver says of the bots' commands in the rooms `asked` is
/// about: Carol offers [`BOT_COMMAND`] in each.
fn described(asked: &Value) -> Value {
    let content = json!({ "command": BOT_COMMAND });
    let asked = asked["room_subscriptions"].as_object();
    let rooms: Map<String, Value> = asked
        .into_iter()
        .flatten()
        .map(|(room, _)| {
            let kind = "org.matrix.msc4391.command_description";
            let mut described = event(room, kind, BOT_COMMAND, &content);
            described["sender"] = json!(CAROL);
            (room.clone(), json!({ "required_state": [described] }))
        })
        .collect();
    json!({ "pos": "1", "rooms": rooms })
}

/// The answers of the room list's connection, in order; then nothing new.
#[derive(Clone, Default)]
struct Syncs(Arc<Mutex<VecDeque<Value>>>);

impl Respond for Syncs {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
        if body["conn_id"] == "bot-commands" {
            return ResponseTemplate::new(200).set_body_json(described(&body));
        }
        let next = (body["conn_id"] == "room-list")
            .then(|| self.0.lock().expect("lock").pop_front())
            .flatten();
        match next {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// What `writing.composer.read_only` resolves to: `None` where it cannot be read.
#[derive(Clone, Debug)]
pub(crate) struct ReadOnlyIs {
    /// Outside any room, and in each room not named here.
    pub(crate) account: Option<Value>,
    /// In these rooms.
    pub(crate) rooms: Vec<(&'static str, Option<Value>)>,
    /// In these spaces asked about as spaces.
    pub(crate) as_spaces: Vec<(&'static str, Option<Value>)>,
    /// In the threads of these rooms.
    pub(crate) threads: Vec<(&'static str, Option<Value>)>,
}

impl ReadOnlyIs {
    /// Off everywhere.
    pub(crate) fn off() -> Self {
        Self {
            account: Some(json!(false)),
            rooms: Vec::new(),
            as_spaces: Vec::new(),
            threads: Vec::new(),
        }
    }

    fn at(&self, room: Option<&str>, as_space: bool, thread: bool) -> Option<Value> {
        let Some(room) = room else {
            return self.account.clone();
        };
        let own = |list: &[(&str, Option<Value>)]| {
            let found = list.iter().find(|(id, _)| *id == room);
            found.map(|(_, value)| value.clone())
        };
        as_space
            .then(|| own(&self.as_spaces))
            .flatten()
            .or_else(|| thread.then(|| own(&self.threads)).flatten())
            .or_else(|| own(&self.rooms))
            .unwrap_or_else(|| self.account.clone())
    }
}

/// The settings route: `writing.composer.read_only` as `says` has it, public read
/// receipts and typing notices, which a read-only room must hold back all
/// the same, and no question before a send.
fn settings(says: &Arc<Mutex<ReadOnlyIs>>) -> RoomSettingsLookups {
    let says = Arc::clone(says);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let request = match request {
                // No space and no room keeps out a message to several rooms.
                RoomRequest::Spaces(asked) => {
                    let none = vec![SpaceSetting::default(); asked.spaces.len()];
                    let _answered = asked.reply.send(none);
                    continue;
                }
                RoomRequest::Rooms(asked) => {
                    let off = (asked.key == KEEP_OUT).then_some(RoomsOwn {
                        value: json!(false),
                        own: false,
                        locked: false,
                    });
                    let _answered = asked.reply.send(vec![off; asked.rooms.len()]);
                    continue;
                }
                // A space's place on the rail is kept, so its order goes out.
                RoomRequest::EditSpaces(edit) => {
                    let _answered = edit.reply.send(Ok("{}".to_owned().into()));
                    continue;
                }
                request => request,
            };
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let room = lookup.room_id.as_ref().map(|id| id.as_str());
            let says = says.lock().expect("lock").clone();
            let read_only = says.at(room, lookup.as_space, lookup.facts.thread);
            let value = |key: &str| match key {
                READ_ONLY => read_only.clone(),
                "writing.composer.confirm_send" => Some(json!("never")),
                "writing.composer.markdown"
                | "privacy.activity.typing_notices"
                | "interface.navigator.share_space_order"
                | attachments::STRIP => Some(json!(true)),
                "privacy.activity.read_receipts" => Some(json!("public")),
                attachments::ORIGINAL_QUALITY | KEEP_OUT => Some(json!(false)),
                attachments::FILENAME_MODE => Some(json!("neutral")),
                attachments::UNSTRIPPABLE => Some(json!("ask")),
                attachments::REVIEW => Some(json!("always")),
                attachments::MAX_DIMENSION => Some(json!(2048)),
                attachments::JPEG_QUALITY => Some(json!(85)),
                _ => None,
            };
            let answer = lookup.keys.iter().map(|key| value(key)).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

/// A started account and what the test has seen of it.
pub(crate) struct Rig {
    server: MatrixMockServer,
    pub(crate) home: Homeserver,
    syncs: Syncs,
    pub(crate) says: Arc<Mutex<ReadOnlyIs>>,
    pub(crate) handle: ActorHandle,
    events: Events,
    dir: PathBuf,
    rooms: HashMap<&'static str, RoomKey>,
    people: HashMap<&'static str, UserKey>,
    spaces: HashMap<RoomKey, SpaceRef>,
    /// The rows of the open timelines.
    rows: HashMap<RoomKey, Vector<TimelineRow>>,
    thread_rows: HashMap<ThreadKey, Vector<TimelineRow>>,
    /// The thread of each room.
    pub(crate) threads: HashMap<RoomKey, ThreadKey>,
    /// What holds back each room's sends.
    pub(crate) held: HashMap<RoomKey, Held>,
    /// The verification flows, and the last step of each.
    pub(crate) flows: Vec<(FlowKey, VerificationStep)>,
    /// What the open space browser lists.
    pub(crate) children: Vector<SpaceChild>,
    /// The requests up to here are none of the test's.
    from: usize,
}

impl Rig {
    /// Starts an account whose settings say that nothing is read-only, and
    /// waits until its rooms are there. `identity` says whether it has a
    /// cross-signing identity that another device of its made.
    pub(crate) async fn start(name: &str, identity: bool) -> Self {
        let server = MatrixMockServer::new().await;
        let versions = server.mock_versions().with_simplified_sliding_sync();
        versions.ok().mount().await;
        let home = Homeserver {
            own_keys: Arc::new(Mutex::new(json!({}))),
            identity,
            ..Homeserver::default()
        };
        let syncs = Syncs::default();
        syncs.0.lock().expect("lock").push_back(first_sync(&home));
        let sync = server.mock_sliding_sync().respond_with(syncs.clone());
        sync.mount().await;
        Mock::given(any())
            .and(path_regex("^/_matrix/(client|media)/"))
            .respond_with(home.clone())
            .with_priority(200)
            .mount(server.server())
            .await;
        let says = Arc::new(Mutex::new(ReadOnlyIs::off()));
        let (client, dir, writer) = client_and_writer(&server, name).await;
        let options = Options {
            room_settings: Some(settings(&says)),
            // What failed on the way is soon tried again.
            restart_bounds: Some(RestartBounds {
                first_ms: 200,
                cap_ms: 200,
                wake_ms: 200,
            }),
            ..Options::default()
        };
        let (handle, events) = actor::start_with(writer.acct, client, writer, options)
            .await
            .expect("the actor starts");
        let mut rig = Self {
            server,
            home,
            syncs,
            says,
            handle,
            events,
            dir,
            rooms: HashMap::new(),
            people: HashMap::new(),
            spaces: HashMap::new(),
            rows: HashMap::new(),
            thread_rows: HashMap::new(),
            threads: HashMap::new(),
            held: HashMap::new(),
            flows: Vec::new(),
            children: Vector::new(),
            from: 0,
        };
        rig.know().await;
        rig.command(Command::RefreshServerFacts {
            policy: kyubi_core::egress::NetworkPolicy::Direct,
            capabilities: Vec::new(),
        });
        rig.settle().await;
        rig.mark().await;
        rig
    }

    /// Learns the actor's keys for the rooms and the people.
    async fn know(&mut self) {
        let rooms = [
            QUIET, OPEN, SHELF, ATTIC, DIRECT, INVITED, WELCOME, UNWANTED, KNOCKED, LEAVING,
        ];
        let people = [ME, CAROL, BEN, DAN, FAY, EVE, NEW];
        let saved = |ids: &[&str]| {
            ids.iter()
                .map(|id| SavedId::new((*id).to_owned()))
                .collect()
        };
        let (done, found) = oneshot::channel();
        self.command(Command::Saved(SavedCommand::Find {
            rooms: saved(&rooms),
            threads: Vec::new(),
            people: saved(&people),
            done,
        }));
        let found = self.answer(found).await;
        for (room, key) in rooms.into_iter().zip(found.rooms) {
            self.rooms
                .insert(room, key.expect("the account has the room"));
        }
        for (user, key) in people.into_iter().zip(found.people) {
            self.people.insert(user, key.expect("a user ID"));
        }
        let (done, joined) = oneshot::channel();
        self.command(Command::JoinedRooms { done });
        for room in self.answer(joined).await {
            self.spaces.insert(room.room, room.handle);
        }
    }

    pub(crate) fn room(&self, room: &str) -> RoomKey {
        self.rooms[room]
    }

    pub(crate) fn user(&self, user: &str) -> UserKey {
        self.people[user]
    }

    pub(crate) fn space(&self, room: &str) -> SpaceRef {
        self.spaces[&self.room(room)].clone()
    }

    /// Sets what `writing.composer.read_only` resolves to from now on.
    pub(crate) fn read_only(&self, is: ReadOnlyIs) {
        *self.says.lock().expect("lock") = is;
    }

    pub(crate) fn command(&self, command: Command) {
        self.handle.command(command).expect("the actor runs");
    }

    fn take(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Timeline { room, diffs, .. } => {
                let rows = self.rows.entry(room).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::Threads(ThreadEvent::Timeline { thread, diffs, .. }) => {
                let rows = self.thread_rows.entry(thread).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::Held { room, held } => match held {
                Some(held) => {
                    self.held.insert(room, held);
                }
                None => {
                    self.held.remove(&room);
                }
            },
            AccountEvent::Hierarchy {
                update: HierarchyUpdate::Rooms(diffs),
                ..
            } => {
                for diff in diffs {
                    diff.apply(&mut self.children);
                }
            }
            AccountEvent::Verification { flow, step } => {
                self.flows.retain(|(key, _)| *key != flow);
                self.flows.push((flow, step));
            }
            _ => {}
        }
    }

    /// Takes the actor's events until none came for a while.
    pub(crate) async fn settle(&mut self) {
        tokio::time::timeout(STEP, async {
            while let Ok(event) = tokio::time::timeout(PAUSE, self.events.recv()).await {
                self.take(event.expect("the actor runs"));
            }
        })
        .await
        .expect("the events settle");
    }

    /// Settles until `there` finds what it looks for.
    #[expect(clippy::panic, reason = "what never came fails the test")]
    pub(crate) async fn until<T>(&mut self, what: &str, there: impl Fn(&Self) -> Option<T>) -> T {
        let found = tokio::time::timeout(STEP, async {
            loop {
                if let Some(found) = there(self) {
                    return found;
                }
                self.settle().await;
            }
        });
        if let Ok(found) = found.await {
            return found;
        }
        let got = self.server.server().received_requests().await;
        let got: Vec<Got> = got.expect("recorded").iter().map(Got::of).collect();
        let paths: Vec<_> = got.iter().map(|got| (&got.method, &got.path)).collect();
        panic!("not in time: {what}, after {paths:?}")
    }

    /// Takes the actor's events until `answer` comes.
    pub(crate) async fn answer<T>(&mut self, mut answer: oneshot::Receiver<T>) -> T {
        tokio::time::timeout(STEP, async {
            loop {
                tokio::select! {
                    biased;
                    answered = &mut answer => return answered.expect("answered"),
                    event = self.events.recv() => self.take(event.expect("the actor runs")),
                }
            }
        })
        .await
        .expect("the answer comes")
    }

    /// Waits until the actor has served every command sent before.
    pub(crate) async fn served(&mut self) {
        let (done, answer) = page_reply();
        self.command(Command::Paginate {
            room: RoomKey(u64::MAX),
            done,
        });
        assert_eq!(self.answer(answer).await, PageAnswer::Failed);
    }

    /// Opens the timeline of `room` and its thread, as two panels do.
    pub(crate) async fn open(&mut self, room: &str) {
        let key = self.room(room);
        self.command(Command::OpenTimeline {
            room: key,
            claims: TimelineClaims::none(),
        });
        self.command(Command::FetchTimelines);
        let root = self
            .until("the room's messages", |rig| rig.find(key, "root"))
            .await;
        let (done, thread) = oneshot::channel();
        self.command(Command::Threads(ThreadCommand::Resolve {
            room: key,
            row: root,
            done,
        }));
        let thread = self.answer(thread).await.expect("a thread's root");
        self.command(Command::Threads(ThreadCommand::Open { room: key, thread }));
        self.threads.insert(key, thread);
        self.until("the thread's messages", |rig| {
            let rows = rig.thread_rows.get(&thread)?;
            body(rows, "in the thread")
        })
        .await;
    }

    pub(crate) fn find(&self, room: RoomKey, text: &str) -> Option<RowKey> {
        body(self.rows.get(&room)?, text)
    }

    pub(crate) fn find_in_thread(&self, thread: ThreadKey, text: &str) -> Option<RowKey> {
        body(self.thread_rows.get(&thread)?, text)
    }

    /// The row of `room` whose message reads `text`.
    pub(crate) fn row(&self, room: &str, text: &str) -> RowKey {
        self.find(self.room(room), text).expect("the message's row")
    }

    /// The row of the room's poll.
    pub(crate) fn poll(&self, room: &str) -> RowKey {
        let typed = |row: &&TimelineRow| matches!(row.content, RowContent::Typed { .. });
        let rows = &self.rows[&self.room(room)];
        rows.iter().find(typed).expect("the poll's row").key
    }

    /// Has the next sync bring `events` in `room`.
    pub(crate) fn sync(&self, room: &str, events: &Value) {
        let answer = json!({ "pos": "3", "rooms": { room: { "timeline": events } } });
        self.syncs.0.lock().expect("lock").push_back(answer);
    }

    /// Every request since [`Self::mark`] that asks for a change.
    pub(crate) async fn changes(&self) -> Vec<Got> {
        let got = self.server.server().received_requests().await;
        let got = got.expect("the requests are recorded");
        let got = got.iter().skip(self.from).map(Got::of);
        got.filter(Got::changes).collect()
    }

    /// Counts the requests from now on.
    pub(crate) async fn mark(&mut self) {
        let got = self.server.server().received_requests().await;
        self.from = got.expect("the requests are recorded").len();
    }

    /// Waits until `times` requests since [`Self::mark`] have the method
    /// `method` and a path that holds `part`, and gives them.
    #[expect(clippy::panic, reason = "what never came fails the test")]
    pub(crate) async fn went(&mut self, method: &str, part: &str, times: usize) -> Vec<Got> {
        let waited = Duration::from_secs(20);
        let found = tokio::time::timeout(waited, async {
            loop {
                let mut found = self.changes().await;
                found.retain(|got| got.method == method && got.path.contains(part));
                if found.len() >= times {
                    return found;
                }
                self.settle().await;
            }
        });
        if let Ok(found) = found.await {
            return found;
        }
        let all = self.changes().await;
        panic!("{method} {part} did not come {times} times, but {all:#?}")
    }

    /// How many requests the homeserver ever got with `part` in the path.
    pub(crate) async fn asked(&self, part: &str) -> usize {
        let got = self.server.server().received_requests().await;
        let got = got.expect("the requests are recorded");
        got.iter()
            .map(Got::of)
            .filter(|got| got.path.contains(part))
            .count()
    }

    /// Stops the actor and removes the account's directory.
    pub(crate) async fn stop(self) {
        let (done, stopped) = oneshot::channel();
        self.command(Command::Stop { done });
        tokio::time::timeout(STEP, stopped)
            .await
            .expect("the actor stops in time")
            .expect("the actor stopped");
        drop(self.events);
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

/// The row whose message reads `text`.
fn body(rows: &Vector<TimelineRow>, text: &str) -> Option<RowKey> {
    let reads = |row: &&TimelineRow| matches!(&row.content, RowContent::Message { body, .. } if body == text);
    rows.iter().find(reads).map(|row| row.key)
}
