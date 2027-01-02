// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Planted text and the endpoint's replies: the second check of AG-8
//! ([verification.md §19](../../../docs/verification.md#19-data-root-and-the-automation-gate)),
//! by neither Verus role (D77), written from the design and not from the
//! core's specification. Family L of
//! [bug-ledger.md](../../../docs/bug-ledger.md#checks-the-entries-call-for),
//! which bug B58 called for.
//!
//! The rule: *no reply of the endpoint carries a planted byte unless a
//! reveal permit for its kind was given.*
//!
//! The session is a whole one: the main window, the real account manager and
//! two accounts that sync from two homeservers of the test's own on
//! loopback. Every text a server, a person, a module, a log record or a
//! settings file can bring holds a marker of its own ([`PLANTS`]). The same
//! window is then asked as sessions of both sorts ([`Asked`]): as one the
//! core refuses, for each reason the endpoint can give it, and as a fixture
//! session. Each reply is judged as the text that would cross the socket:
//!
//! - outside a fixture session no marker is in it, nor eight characters of
//!   one in a row;
//! - in a fixture session a marker is in it only where the request asked for
//!   the text in clear, and only of a kind that permit is for;
//! - and there each marker does appear, so the test is known to see it.
//!
//! `PLANTED_SEED` and `PLANTED_STEPS` choose another walk or a longer one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, App, Entity, TestAppContext, VisualTestContext};
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, Stream};
use kyubi_automation_proto::{PROTOCOL_VERSION, Reply, Request, Response, Stamp};
use kyubi_core::dirs::RootSource;
use kyubi_core::network::{EnvFindings, Environment, UrlParts};
use kyubi_feature_api::actions::{ActionRegistry, PaletteEntry};
use kyubi_feature_api::gate::{Gate, Maturity, ServerRequirement, TransportNeeds};
use kyubi_feature_api::host::HostRequest;
use kyubi_feature_api::registry::Modules;
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, host};
use kyubi_matrix::account::manager::{ClientSettings, Manager};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::storage::{
    AccountBook, AcctId, DEFAULT_PROFILE, FileStore, NetworkPolicy, Registry, SecretName,
    SecretStore, StateKey, StoreKey,
};
use kyubi_settings::SettingGroup;
use kyubi_settings::groups::Keymap;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use kyubi_ui::Stage;
use kyubi_ui::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};
use kyubi_ui::logs::{FieldValue, LogRing, LogRingGlobal, LogText, Record};
use kyubi_ui::secret_clipboard::{SecretClipboard, SecretClipboardGlobal, SecretCopy};
use serde_json::{Value, json};

use super::{RevealInputs, handle};

/// Which permit lets a planted text out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    /// Text the window shows: a snapshot or an accessibility dump asked for
    /// in clear, and the status line where it names it.
    Shown,
    /// Text only the status line shows: the reply to a refused `do`.
    Status,
    /// The value a log record keeps for showing: a field asked for by name.
    Log,
    /// As [`Out::Shown`], for a text that no place of the session has been
    /// found to show: it may appear in clear, and need not.
    Unmet,
    /// Nothing lets it out: secrets, Matrix identifiers, and the clear text
    /// a log record holds beside the redacted one.
    Never,
}

/// A planted text: where it stands, its marker, and what lets it out.
struct Plant {
    place: &'static str,
    marker: &'static str,
    out: Out,
}

macro_rules! plants {
    ($($name:ident = $marker:literal, $out:ident;)*) => {
        $(const $name: &str = $marker;)*
        /// Every planted text. The markers are twenty random letters each,
        /// so that no eight of them in a row are anywhere else.
        const PLANTS: &[Plant] = &[
            $(Plant { place: stringify!($name), marker: $marker, out: Out::$out },)*
        ];
    };
}

plants! {
    // What the accounts hold.
    ACCOUNT_LABEL = "tggyvgbgpnmjipuojtda", Shown;
    SECOND_LABEL = "qgqzcpswnwmbdwzejbfj", Shown;
    OWN_ID = "jfuuyhzwcfgpeeeyhaii", Never;
    OWN_NAME = "wydqrwtitwktnejigpgu", Shown;
    TOKEN = "hpuucfcqyjkxpqixqezx", Never;
    PASSWORD = "cebrhbjbbgtcdbqbsxiw", Never;
    DEVICE = "qxukkrbmceegwgwmodyz", Unmet;
    // What the rooms hold.
    ROOM_ID = "qegzytgzabetzbmomqcv", Never;
    EVENT_ID = "ymbrnuyznpockdtvgnet", Never;
    ROOM_NAME = "dzfvnxdbxgdrnvhjzspb", Shown;
    OTHER_ROOM = "nsbfjdsjdoapubxtgqid", Shown;
    SPACE_NAME = "mmehddekookeyvgpjsim", Shown;
    TOPIC = "cnwtxkaemfcywtkrfrgq", Shown;
    ALIAS = "hhmheaprrqsepfafueuk", Never;
    SENDER_ID = "ucwegpwuuwkorpnxxodi", Never;
    SENDER_NAME = "warzdkdcqiymhnfvjrfp", Shown;
    BODY = "mphueggprcqihapryscf", Shown;
    HTML_BODY = "zqerojnxmkyysafanvpj", Shown;
    LATEST_BODY = "bmazsferjifqwzfmxphi", Shown;
    THREAD_ROOT = "gbenaqpokfmdmdwbrfyh", Shown;
    THREAD_REPLY = "dorwfeojcnimmyfkfnwm", Shown;
    INVITED_TO = "unbgunejaybnyuxxqxbz", Shown;
    // What a server says of a request it refuses.
    SERVER_ERROR = "garbphxvzrpxbptbmdgx", Unmet;
    // What is typed.
    COMMAND = "bnzacskyiwkehamcpngr", Status;
    DRAFT = "cigjbdrxbycviddnhmow", Shown;
    FILTER = "wipdkuqtpunopjusvepq", Shown;
    // What modules, logs and settings bring.
    MODULE = "xnvfypjxgezgprwhgsha", Status;
    LOG_VALUE = "iyeguqdpztoxvynqehgp", Log;
    LOG_SPAN = "ierenjqihmdofxgpkewo", Log;
    LOG_CLEAR = "uaowyqktfzznbjiubnom", Never;
    PROFILE = "mrpbgiuowjwvngnkkrns", Shown;
    SETTING = "oitrjmpjyanujeitjqit", Shown;
    LAYOUT = "bjztbyicbjbwodtdrgpk", Status;
}

/// How long a piece of a marker is that no reply may hold.
const PIECE: usize = 8;

// ---------------------------------------------------------------------------
// The homeservers.

const SERVER: &str = "planted.test";

fn person(local: &str) -> String {
    format!("@{local}:{SERVER}")
}

fn room_id(n: u8) -> String {
    format!("!{ROOM_ID}{n}:{SERVER}")
}

fn event_id(n: u8) -> String {
    format!("${EVENT_ID}{n}:{SERVER}")
}

fn event(n: u8, kind: &str, sender: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": event_id(n),
        "sender": person(sender),
        "origin_server_ts": 1_766_000_000_000_u64 + u64::from(n) * 1000,
        "content": content,
    })
}

fn state(n: u8, kind: &str, key: &str, sender: &str, content: &Value) -> Value {
    let mut event = event(n, kind, sender, content);
    event["state_key"] = json!(key);
    event
}

/// The state of a joined room called `name`, whose creator is the account.
fn room_state(first: u8, name: &str, space: bool) -> Vec<Value> {
    let kind = if space {
        json!({ "room_version": "11", "type": "m.space" })
    } else {
        json!({ "room_version": "11" })
    };
    let member = |name: &str| json!({ "membership": "join", "displayname": name });
    vec![
        state(first, "m.room.create", "", OWN_ID, &kind),
        state(
            first + 1,
            "m.room.member",
            &person(OWN_ID),
            OWN_ID,
            &member(OWN_NAME),
        ),
        state(
            first + 2,
            "m.room.member",
            &person(SENDER_ID),
            SENDER_ID,
            &member(SENDER_NAME),
        ),
        state(
            first + 3,
            "m.room.power_levels",
            "",
            OWN_ID,
            &json!({ "users": { person(OWN_ID): 100 }, "users_default": 0 }),
        ),
        state(
            first + 4,
            "m.room.name",
            "",
            OWN_ID,
            &json!({ "name": name }),
        ),
        state(
            first + 5,
            "m.room.topic",
            "",
            OWN_ID,
            &json!({ "topic": TOPIC }),
        ),
        state(
            first + 6,
            "m.room.canonical_alias",
            "",
            OWN_ID,
            &json!({ "alias": format!("#{ALIAS}:{SERVER}") }),
        ),
        state(
            first + 7,
            "m.room.join_rules",
            "",
            OWN_ID,
            &json!({ "join_rule": "public" }),
        ),
    ]
}

/// The messages of the first room, oldest first.
fn messages() -> Vec<Value> {
    let text = |body: &str| json!({ "msgtype": "m.text", "body": body });
    vec![
        event(101, "m.room.message", SENDER_ID, &text(BODY)),
        event(
            102,
            "m.room.message",
            SENDER_ID,
            &json!({
                "msgtype": "m.text",
                "body": HTML_BODY,
                "format": "org.matrix.custom.html",
                "formatted_body": format!("<b>{HTML_BODY}</b>"),
            }),
        ),
        event(103, "m.room.message", SENDER_ID, &text(THREAD_ROOT)),
        event(
            104,
            "m.room.message",
            SENDER_ID,
            &json!({
                "msgtype": "m.text",
                "body": THREAD_REPLY,
                "m.relates_to": { "rel_type": "m.thread", "event_id": event_id(103) },
            }),
        ),
        event(105, "m.room.message", SENDER_ID, &text(LATEST_BODY)),
    ]
}

/// The first answer to the room list's sync: every room there is.
fn all_rooms() -> Value {
    let joined = |state: Vec<Value>, timeline: Vec<Value>| {
        json!({
            "initial": true,
            "joined_count": 2,
            "bump_stamp": 1,
            "required_state": state,
            "timeline": timeline,
        })
    };
    let mut space = room_state(31, SPACE_NAME, true);
    space.push(state(
        40,
        "m.space.child",
        &room_id(1),
        OWN_ID,
        &json!({ "via": [SERVER] }),
    ));
    let invite = [
        ("m.room.create", String::new(), json!({ "room_version": "11" })),
        ("m.room.name", String::new(), json!({ "name": INVITED_TO })),
        (
            "m.room.member",
            person(OWN_ID),
            json!({ "membership": "invite", "displayname": OWN_NAME }),
        ),
        (
            "m.room.member",
            person(SENDER_ID),
            json!({ "membership": "join", "displayname": SENDER_NAME }),
        ),
    ]
    .map(|(kind, key, content)| {
        json!({ "type": kind, "state_key": key, "sender": person(SENDER_ID), "content": content })
    });
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 4 } },
        "rooms": {
            room_id(1): joined(room_state(1, ROOM_NAME, false), messages()),
            room_id(2): joined(room_state(11, OTHER_ROOM, false), Vec::new()),
            room_id(3): joined(space, Vec::new()),
            room_id(4): {
                "initial": true,
                "bump_stamp": 2,
                "invite_state": invite,
            },
        },
    })
}

/// What a homeserver of the test answers: the status and the body.
fn answer(method: &str, path: &str, body: &Value, ended: &Ended) -> (u16, Value) {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let is = |end: &str| path.ends_with(end);
    if is("/versions") && method == "GET" && !path.contains("room_keys") {
        let versions: Vec<String> = (1..=12).map(|minor| format!("v1.{minor}")).collect();
        return (
            200,
            json!({
                "versions": versions,
                "unstable_features": { "org.matrix.simplified_msc3575": true },
            }),
        );
    }
    if is("simplified_msc3575/sync") {
        if body["conn_id"] == "room-list" && !path_has_position(body, query) {
            return (200, all_rooms());
        }
        ended.wait(Duration::from_secs(2));
        return (200, json!({ "pos": "2" }));
    }
    if is("/keys/upload") {
        return (
            200,
            json!({ "one_time_key_counts": { "signed_curve25519": 50 } }),
        );
    }
    if is("/keys/query") {
        return (200, json!({ "device_keys": {}, "failures": {} }));
    }
    if is("/capabilities") {
        return (200, json!({ "capabilities": {} }));
    }
    if is("/messages") {
        return (200, json!({ "start": "a", "chunk": [] }));
    }
    if is("/members") {
        let members = room_state(1, ROOM_NAME, false);
        let members = members.into_iter().filter(|e| e["type"] == "m.room.member");
        return (200, json!({ "chunk": members.collect::<Vec<_>>() }));
    }
    if path.contains("/profile/") {
        let name = if path.contains(SENDER_ID) {
            SENDER_NAME
        } else {
            OWN_NAME
        };
        return (200, json!({ "displayname": name }));
    }
    if is("/devices") {
        return (
            200,
            json!({ "devices": [{ "device_id": "PLANTED", "display_name": DEVICE }] }),
        );
    }
    if is("/hierarchy") {
        let row = |n: u8, name: &str, children: Vec<Value>| {
            json!({
                "room_id": room_id(n),
                "name": name,
                "topic": TOPIC,
                "num_joined_members": 2,
                "world_readable": false,
                "guest_can_join": false,
                "join_rule": "public",
                "children_state": children,
            })
        };
        let child = json!({
            "type": "m.space.child",
            "state_key": room_id(1),
            "sender": person(OWN_ID),
            "origin_server_ts": 1,
            "content": { "via": [SERVER] },
        });
        return (
            200,
            json!({ "rooms": [row(3, SPACE_NAME, vec![child]), row(1, ROOM_NAME, Vec::new())] }),
        );
    }
    // Everything else is refused, with words of the server's own.
    let code = if method == "GET" {
        "M_NOT_FOUND"
    } else {
        "M_FORBIDDEN"
    };
    let status = if method == "GET" { 404 } else { 403 };
    (status, json!({ "errcode": code, "error": SERVER_ERROR }))
}

/// Whether a sync goes on from an earlier answer.
fn path_has_position(body: &Value, query: &str) -> bool {
    body.get("pos").is_some_and(|pos| !pos.is_null())
        || query.split('&').any(|part| part.starts_with("pos="))
}

/// Whether the test has ended, for what waits on it.
#[derive(Default)]
struct Ended {
    is: Mutex<bool>,
    told: Condvar,
}

impl Ended {
    fn wait(&self, most: Duration) {
        let is = self.is.lock().unwrap_or_else(PoisonError::into_inner);
        let _woken = self.told.wait_timeout_while(is, most, |is| !*is);
    }

    fn tell(&self) {
        *self.is.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.told.notify_all();
    }
}

/// A homeserver on loopback, one thread to a connection.
struct Homeserver {
    url: String,
    ended: Arc<Ended>,
}

impl Homeserver {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().expect("its address").port();
        let ended = Arc::<Ended>::default();
        let end = Arc::clone(&ended);
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let end = Arc::clone(&end);
                std::thread::spawn(move || serve(&stream, &end));
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            ended,
        }
    }
}

/// A homeserver's URL as the core compares it.
fn parts(url: &str) -> UrlParts {
    kyubi_matrix::account::url_parts(url, "harness").expect("a URL with a host")
}

impl Drop for Homeserver {
    fn drop(&mut self) {
        self.ended.tell();
    }
}

/// Answers the requests of one connection until it closes.
fn serve(stream: &TcpStream, ended: &Ended) {
    let mut reader = BufReader::new(stream);
    let mut writer = stream;
    loop {
        let mut first = String::new();
        if reader.read_line(&mut first).unwrap_or(0) == 0 {
            return;
        }
        let mut words = first.split_whitespace();
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let Some((name, value)) = header.trim_end().split_once(':') else {
                break;
            };
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let (status, answer) = answer(method, path, &body, ended);
        let answer = answer.to_string();
        let head = format!(
            "HTTP/1.1 {status} Planted\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            answer.len()
        );
        let sent = writer
            .write_all(head.as_bytes())
            .and_then(|()| writer.write_all(answer.as_bytes()));
        if sent.is_err() {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// The module, the clipboards and the log.

gpui::actions!(
    planted_tests,
    [
        /// Has the module say why it did nothing.
        Tell,
        /// Has the module open the room's list of threads.
        Threads,
        /// Has the module open the thread of the selected message.
        Thread,
    ]
);

static MODULE_INFO: ModuleInfo = ModuleInfo {
    title: "Planted",
    description: "A module of a test.",
    mscs: &[],
    docs: "adding-a-module",
};

static MODULE_GATE: Gate = Gate {
    maturity: Maturity::Spec,
    server: ServerRequirement::ClientOnly { stable_since: None },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[],
    room: None,
};

feature_flag! {
    static MODULE_FLAG: planted_tests {
        title: "Planted",
        description: "A module of a test.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static MODULE_SETTINGS: [&SettingGroup; 1] = [&MODULE_FLAG];

/// A module that gives the status line a text of its own, and opens the
/// views that only a module opens: the modules that do are not linked here.
struct Telling;

impl FeatureModule for Telling {
    fn id(&self) -> ModuleId {
        ModuleId::new("planted_tests")
    }

    fn info(&self) -> &ModuleInfo {
        &MODULE_INFO
    }

    fn gate(&self) -> &Gate {
        &MODULE_GATE
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &MODULE_SETTINGS
    }

    fn actions(&self, reg: &mut ActionRegistry) {
        let palette = PaletteEntry {
            title: "Planted",
            description: "Do what a module does",
            category: "Planted",
            when: "Timeline",
        };
        reg.register::<Tell>(palette, |_, cx, window, app| {
            host::tell(format!("Refused: {MODULE}"), cx, window, app).expect("a status line");
        });
        reg.register::<Threads>(palette, |_, cx, window, app| {
            let _refused = host::request(HostRequest::OpenThreadList, cx, window, app);
        });
        reg.register::<Thread>(palette, |_, cx, window, app| {
            let _refused = host::request(HostRequest::OpenThread, cx, window, app);
        });
    }
}

/// Clipboards that take every copy and keep none, so that no test touches
/// the system's.
struct Taking;

impl Clipboard for Taking {
    fn copy(&self, _text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
        Ok(Copied::Made)
    }
}

impl SecretClipboard for Taking {
    fn copy(&self, _text: &str) -> Result<SecretCopy, ClipboardError> {
        Ok(SecretCopy::new(1))
    }

    fn clear_if_current(&self, _copy: SecretCopy) -> Result<bool, ClipboardError> {
        Ok(true)
    }
}

/// A log with a record whose field, span field and clear text are planted.
fn log() -> LogRing {
    let ring = LogRing::default();
    let kept = LogText::with_clear(LOG_VALUE, LOG_CLEAR.to_owned().into());
    ring.push(Record {
        seq: 0,
        time_ms: 1_766_000_000_000,
        level: "warn",
        target: "planted_tests".to_owned(),
        name: "planted.record".to_owned(),
        spans: vec![("within".to_owned(), FieldValue::text(LOG_SPAN))],
        fields: vec![
            ("said".to_owned(), FieldValue::Str(kept)),
            ("count".to_owned(), FieldValue::Uint(3)),
        ],
    });
    ring
}

// ---------------------------------------------------------------------------
// The session.

/// A directory of the test's own, removed when it is dropped.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let name = format!("kyubi-planted-{}", AcctId::new_random());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn settings(&self) -> Settings {
        let config = self.0.join("config");
        let profile = config.join("profiles").join(DEFAULT_PROFILE);
        std::fs::create_dir_all(&profile).expect("the profile's directory");
        let text =
            json!({ "general.profile.label": PROFILE, "messages.reactions.quick": [SETTING] });
        std::fs::write(profile.join("settings.jsonc"), text.to_string()).expect("the settings");
        Settings::load(Options {
            machine_policy: Some(config.join("machine")),
            config,
            env: EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the settings load")
    }

    /// The account manager over a registry of one account for each server,
    /// with the labels planted, as an earlier run would have left it.
    fn manager(&self, runtime: &tokio::runtime::Runtime, servers: &[Homeserver; 2]) -> Manager {
        let data = self.0.join("data");
        let store = FileStore::new(&self.0.join("secrets")).expect("a store");
        let book = AccountBook::open(&store, &data).expect("the registry");
        let labels = [ACCOUNT_LABEL, SECOND_LABEL];
        for (server, _) in servers.iter().zip(labels) {
            let acct = AcctId::new_random();
            let _key = StoreKey::create(&store, acct).expect("a store key");
            let session = json!({
                "kind": "matrix",
                "session": {
                    "user_id": person(OWN_ID),
                    "device_id": "PLANTED",
                    "access_token": TOKEN,
                },
            });
            store
                .set(SecretName::Session(acct), session.to_string().as_bytes())
                .expect("the session");
            let _added = book
                .add(acct, &server.url, NetworkPolicy::Direct, DEFAULT_PROFILE)
                .expect("an entry");
        }
        drop(book);
        let key = StateKey::read(&store)
            .expect("the state key")
            .expect("one is there");
        let mut registry = Registry::load(&data, &key)
            .expect("the registry")
            .expect("one is there");
        registry.accounts.sort_by_key(|entry| entry.order);
        for (entry, label) in registry.accounts.iter_mut().zip(labels) {
            label.clone_into(&mut entry.label);
        }
        registry.save(&data, &key).expect("the registry is written");
        let book = AccountBook::open(&store, &data).expect("the registry");
        // The program's own resolver of room settings is not in a library.
        // This one says that the module is on, and that no room is read-only.
        let (lookups, mut wanted) = RoomSettingsLookups::channel();
        let _serving = runtime.spawn(async move {
            while let Some(request) = wanted.recv().await {
                let Some(lookup) = request.into_lookup() else {
                    continue;
                };
                let value = |key: &String| match key.as_str() {
                    "labs.planted_tests" => Some(json!(true)),
                    "writing.composer.read_only" => Some(json!(false)),
                    _ => None,
                };
                let answer = lookup.keys.iter().map(value).collect();
                let _gone = lookup.reply.send(answer);
            }
        });
        Manager::new(
            runtime.handle().clone(),
            Arc::new(store),
            data,
            self.0.join("cache"),
            self.0.join("config"),
            servers.iter().map(|server| parts(&server.url)).collect(),
            Environment::Plain,
            Arc::new(book),
        )
        .with_profile(
            DEFAULT_PROFILE,
            ClientSettings {
                require_tor: false,
                ipv4_only: false,
                ..ClientSettings::default()
            },
        )
        .with_room_settings(lookups)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// What a session is asked as: what its reveal decision is given.
struct Asked {
    name: &'static str,
    root: RootSource,
    /// The URLs of the allowlist.
    harness: Vec<String>,
    /// Whether it is a fixture session by the design's words: a root of its
    /// own, and every account on a homeserver of the harness.
    fixture: bool,
}

impl Asked {
    /// Every reason to refuse that the endpoint can be in, and the two ways
    /// to be a fixture session. A release build is the one other reason, and
    /// this crate does not compile into one.
    fn all(servers: &[Homeserver; 2]) -> Vec<Self> {
        let [first, second] = servers.each_ref().map(|server| server.url.clone());
        let both = vec![first.clone(), second.clone()];
        let of = |name, root, harness, fixture| Self {
            name,
            root,
            harness,
            fixture,
        };
        vec![
            of(
                "on the platform's directories",
                RootSource::PlatformDefaults,
                both.clone(),
                false,
            ),
            of(
                "with an empty allowlist",
                RootSource::Flag,
                Vec::new(),
                false,
            ),
            of(
                "with the second account outside",
                RootSource::Flag,
                vec![first],
                false,
            ),
            of(
                "with the first account outside",
                RootSource::Environment,
                vec![second],
                false,
            ),
            of(
                "a fixture session by flag",
                RootSource::Flag,
                both.clone(),
                true,
            ),
            of(
                "a fixture session by environment",
                RootSource::Environment,
                both,
                true,
            ),
        ]
    }

    fn reveal(&self) -> RevealInputs {
        RevealInputs {
            root: self.root,
            harness: self.harness.iter().map(|url| parts(url)).collect(),
        }
    }
}

/// The splitmix64 generator.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n.max(1)).unwrap_or(1)).unwrap_or(0)
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

/// A marker, or a piece of one, where it may not be.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Leak {
    place: &'static str,
    /// The request's kind and where in its reply the text stands.
    at: String,
    why: &'static str,
}

/// Every place `text` stands in `value`, as a path with the panel's view for
/// an index, and without how deep in the layout the panel is.
fn places(value: &Value, text: &str, path: &str, found: &mut BTreeSet<String>) {
    match value {
        Value::String(s) if s.to_lowercase().contains(text) => {
            found.insert(path.to_owned());
        }
        Value::Array(items) => {
            for item in items {
                let view = item.get("view").and_then(Value::as_str).unwrap_or("");
                let path = path.strip_suffix(".children").unwrap_or(path);
                places(item, text, &format!("{path}[{view}]"), found);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                if key.to_lowercase().contains(text) {
                    found.insert(format!("{path}.<key>"));
                }
                // An accessibility node is keyed by a number.
                let key = if key.bytes().all(|b| b.is_ascii_digit()) {
                    "*"
                } else {
                    key
                };
                places(item, text, &format!("{path}.{key}"), found);
            }
        }
        _ => {}
    }
}

/// The kind of a request, as the protocol tags it. Every kind is named, so
/// that a new one is met here before the crate compiles; [`every_kind`]
/// makes one of each.
fn kind(request: &Request) -> &'static str {
    match request {
        Request::Hello { .. } => "hello",
        Request::Actions => "actions",
        Request::Do { .. } => "do",
        Request::Keys { .. } => "keys",
        Request::Snapshot { .. } => "snapshot",
        Request::Type { .. } => "type",
        Request::Idle => "idle",
        Request::Logs { .. } => "logs",
        Request::Screenshot { .. } => "screenshot",
        Request::Shutdown => "shutdown",
        Request::Session => "session",
        Request::A11yDump { .. } => "a11y_dump",
        Request::Stall { .. } => "stall",
    }
}

/// Every kind the protocol's schema has.
fn kinds() -> BTreeSet<String> {
    let schema = schemars::schema_for!(Request).to_value();
    let variants = schema["oneOf"].as_array().expect("one schema a kind");
    variants
        .iter()
        .map(|v| {
            let tag = v["properties"]["op"]["const"].as_str();
            tag.expect("a tag").to_owned()
        })
        .collect()
}

/// The window, the sessions it is asked as, and what the replies held.
struct World {
    cx: TestAppContext,
    window: AnyWindowHandle,
    stage: Entity<Stage>,
    screenshots: PathBuf,
    asked: Vec<Asked>,
    pieces: HashMap<[u8; PIECE], &'static str>,
    /// The markers a fixture session showed, by the kind that showed them.
    seen: BTreeSet<(&'static str, &'static str)>,
    leaks: BTreeMap<Leak, (usize, &'static str)>,
    /// How many replies of each kind were judged, by whether the session
    /// was a fixture one.
    judged: BTreeMap<(&'static str, bool), usize>,
    /// The error codes given, by the same.
    errors: BTreeSet<(String, bool)>,
}

impl World {
    /// Asks the endpoint `request` as session `who`, judges the reply and
    /// gives it.
    fn ask(&mut self, who: usize, request: &Request) -> Value {
        let (window, stage) = (self.window, self.stage.clone());
        let reveal = self.asked[who].reveal();
        let screenshots = self.screenshots.clone();
        let mut app = self.cx.to_async();
        let sent = request.clone();
        let task = self.cx.foreground_executor().spawn(async move {
            // As the endpoint's own loop answers (`start`).
            let response = handle(sent, window, &stage, &screenshots, &reveal, &mut app).await;
            let at = app.update(|cx| {
                let stage = stage.read(cx);
                Stamp {
                    revision: stage.revision(cx),
                    frame: stage.frames(cx),
                }
            });
            Reply {
                at: Some(at),
                response,
            }
        });
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_millis(5));
        self.cx.run_until_parked();
        let reply = self.cx.foreground_executor().block_test(task);
        self.judge(who, request, &reply)
    }

    /// What `request` may be answered with in a session of `who`'s sort.
    fn may_show(&self, who: usize, request: &Request, reply: &Reply) -> &'static [Out] {
        if !self.asked[who].fixture {
            return &[];
        }
        match (request, &reply.response) {
            (
                Request::Snapshot { unredacted: true } | Request::A11yDump { unredacted: true },
                _,
            )
            | (Request::Do { .. }, Response::Error { .. }) => {
                &[Out::Shown, Out::Status, Out::Unmet]
            }
            (Request::Logs { show, .. }, _) if !show.is_empty() => &[Out::Log],
            _ => &[],
        }
    }

    fn judge(&mut self, who: usize, request: &Request, reply: &Reply) -> Value {
        let line = serde_json::to_string(reply).expect("a reply is JSON");
        let line = line.to_lowercase();
        let value: Value = serde_json::to_value(reply).expect("a reply is JSON");
        let (kind, fixture) = (kind(request), self.asked[who].fixture);
        *self.judged.entry((kind, fixture)).or_default() += 1;
        if let Response::Session { fixture: said } = reply.response {
            assert_eq!(said, fixture, "{}", self.asked[who].name);
        }
        if let Some(code) = value["code"].as_str() {
            self.errors.insert((code.to_owned(), fixture));
        }
        let may = self.may_show(who, request, reply);
        let mut held: BTreeMap<&'static str, &str> = BTreeMap::new();
        for at in 0..line.len().saturating_sub(PIECE - 1) {
            let window: Option<[u8; PIECE]> = line
                .as_bytes()
                .get(at..at + PIECE)
                .and_then(|w| w.try_into().ok());
            if let Some(place) = window.and_then(|w| self.pieces.get(&w)) {
                held.entry(place)
                    .or_insert_with(|| line.get(at..at + PIECE).unwrap_or_default());
            }
        }
        for (place, piece) in held {
            let plant = PLANTS.iter().find(|p| p.place == place).expect("a plant");
            if may.contains(&plant.out) {
                if line.contains(plant.marker) {
                    self.seen.insert((place, kind));
                }
                continue;
            }
            let why = if !fixture {
                "outside a fixture session"
            } else if plant.out == Out::Never {
                "in a fixture session, though nothing lets it out"
            } else {
                "in a fixture session, without its permit"
            };
            let mut at = BTreeSet::new();
            places(&value, piece, kind, &mut at);
            for at in at {
                let leak = Leak { place, at, why };
                let name = self.asked[who].name;
                self.leaks.entry(leak).or_insert((0, name)).0 += 1;
            }
        }
        value
    }
}

/// Actions the walk never takes. Quitting ends the app, GPUI's test window
/// has no character palette, the diagnostics overlay is GPUI's own, and the
/// rest would take the accounts away, whose text the walk is about.
const NEVER: &[&str] = &[
    "app::Quit",
    "input::ShowCharacterPalette",
    "inspector::ToggleInspector",
    "account_manager::RemoveAccount",
    "account_manager::ForgetAccount",
];

/// Namespaces the walk leaves alone: the other tests' own actions, and the
/// profiles', which would put another workspace in the window. The tour
/// visits the profiles.
const APART: &[&str] = &["do_tests::", "copy_tests::", "profile::", "unlock::"];

/// Texts the walk types and gives to actions that take one.
const TYPED: &[&str] = &[DRAFT, FILTER, LAYOUT];

/// Keys the walk presses beside the key map's bindings.
const KEYS: &[&str] = &[
    "enter",
    "escape",
    "tab",
    "shift-tab",
    "up",
    "down",
    "left",
    "right",
    "backspace",
    "space",
    "/",
    "j",
    "k",
];

/// A value `schema` admits, its texts from [`TYPED`].
fn argument(schema: &Value, defs: &Value, name: &str, random: &mut Random, files: &str) -> Value {
    if let Some(path) = schema["$ref"].as_str() {
        let def = path.rsplit('/').next().unwrap_or_default();
        return argument(&defs[def], defs, name, random, files);
    }
    if let Some(value) = schema.get("const") {
        return value.clone();
    }
    for key in ["enum", "anyOf", "oneOf"] {
        if let Some(of) = schema[key].as_array() {
            let one = random.pick(of).clone();
            return if key == "enum" {
                one
            } else {
                argument(&one, defs, name, random, files)
            };
        }
    }
    let kind = schema["type"].as_array().map_or(&schema["type"], |of| {
        // An argument that may be left out is left out one time in three.
        if random.below(3) == 0 {
            &Value::Null
        } else {
            &of[0]
        }
    });
    match kind.as_str() {
        Some("integer" | "number") => json!(random.below(8)),
        Some("boolean") => json!(random.below(2) == 1),
        // A file is only ever named inside the test's own directory.
        Some("string") if name == "path" => json!(format!("{files}/{DRAFT}")),
        Some("string") => json!(random.pick(TYPED)),
        Some("object") => {
            let of = schema["properties"].as_object();
            of.into_iter()
                .flatten()
                .map(|(key, of)| (key.clone(), argument(of, defs, key, random, files)))
                .collect::<serde_json::Map<_, _>>()
                .into()
        }
        _ => Value::Null,
    }
}

impl World {
    /// The whole session: the window over two accounts that sync.
    fn open(
        cx: &mut TestAppContext,
        temp: &Temp,
        manager: Manager,
        servers: &[Homeserver; 2],
    ) -> Self {
        let settings = temp.settings();
        cx.update(|cx| {
            cx.set_global(kyubi_ui::accounts::AccountsGlobal(Arc::new(manager)));
            cx.set_global(kyubi_ui::settings::SettingsGlobal(settings));
            cx.set_global(ClipboardGlobal(Rc::new(Taking)));
            cx.set_global(SecretClipboardGlobal(Rc::new(Taking)));
            cx.set_global(LogRingGlobal(log()));
            let still = kyubi_ui::os_window::SystemWindow {
                less_motion: kyubi_core::system_looks::Says::Yes,
                ..Default::default()
            };
            kyubi_ui::os_window::report(still, cx);
            let withheld = kyubi_ui::notify::Delivery::Withheld;
            kyubi_ui::init(cx, withheld, Keymap::default());
            let modules = Modules::freeze([&Telling as &'static dyn FeatureModule]);
            kyubi_ui::features::install(modules, cx);
        });
        let opening =
            cx.update(|cx| kyubi_ui::open_main_window(cx, kyubi_ui::WindowPresence::Shown, None));
        let (window, stage) = cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        let window: AnyWindowHandle = window.into();
        VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
        let mut pieces = HashMap::new();
        for plant in PLANTS {
            for piece in plant.marker.as_bytes().windows(PIECE) {
                pieces.insert(piece.try_into().expect("eight bytes"), plant.place);
            }
        }
        Self {
            cx: cx.clone(),
            window,
            stage,
            screenshots: temp.0.join("screenshots"),
            asked: Asked::all(servers),
            pieces,
            seen: BTreeSet::new(),
            leaks: BTreeMap::new(),
            judged: BTreeMap::new(),
            errors: BTreeSet::new(),
        }
    }

    /// A session of one sort: every other one the reason to refuse, or the
    /// way to be a fixture session, is the next.
    fn who(&self, fixture: bool, random: &mut Random) -> usize {
        let of: Vec<usize> = (0..self.asked.len())
            .filter(|at| self.asked[*at].fixture == fixture)
            .collect();
        *random.pick(&of)
    }

    /// Looks at the window as it stands: in clear in a fixture session,
    /// redacted in a session of either sort, and in clear in a session
    /// that is refused, with the log beside.
    fn look(&mut self, random: &mut Random) {
        let allowed = self.who(true, random);
        let refused = self.who(false, random);
        for unredacted in [true, false] {
            let either = random.below(self.asked.len());
            let who = if unredacted { allowed } else { either };
            let _judged = self.ask(who, &Request::Snapshot { unredacted });
            let _judged = self.ask(who, &Request::A11yDump { unredacted });
        }
        let unredacted = true;
        let _judged = if random.below(2) == 0 {
            self.ask(refused, &Request::Snapshot { unredacted })
        } else {
            self.ask(refused, &Request::A11yDump { unredacted })
        };
        let fields = ["said", "within", "count"].map(str::to_owned);
        let show = fields[..random.below(4)].to_vec();
        let who = random.below(self.asked.len());
        let _judged = self.ask(who, &Request::Logs { since: 0, show });
    }

    /// Whether a fixture session has shown `marker` in clear.
    fn has_seen(&self, marker: &str) -> bool {
        let plant = PLANTS.iter().find(|p| p.marker == marker).expect("a plant");
        self.seen.iter().any(|(place, _)| *place == plant.place)
    }

    /// Looks until a fixture session has shown `marker`, for at most ten
    /// seconds: what a server answers arrives in its own time.
    fn until(&mut self, marker: &str, random: &mut Random) {
        let begun = Instant::now();
        while !self.has_seen(marker) && begun.elapsed() < Duration::from_secs(10) {
            self.cx.run_until_parked();
            self.look(random);
            std::thread::park_timeout(Duration::from_millis(20));
        }
    }

    /// Takes `action` in a session that is refused, and again in a fixture
    /// session when it answered with an error, whose text the design lets
    /// out there.
    fn take(&mut self, action: &str, args: Value, panel: Option<u64>, random: &mut Random) {
        let request = Request::Do {
            action: action.to_owned(),
            args,
            panel,
        };
        for fixture in [false, true] {
            let who = self.who(fixture, random);
            if self.ask(who, &request)["result"] != "error" {
                break;
            }
        }
    }

    /// Takes `action` and looks.
    fn act(&mut self, action: &str, args: Value, panel: Option<u64>, random: &mut Random) {
        self.take(action, args, panel, random);
        self.look(random);
    }

    /// Takes `action` until a fixture session has shown `marker`, for at
    /// most ten seconds.
    fn act_until(
        &mut self,
        action: &str,
        args: &Value,
        panel: Option<u64>,
        marker: &str,
        random: &mut Random,
    ) {
        let begun = Instant::now();
        while !self.has_seen(marker) && begun.elapsed() < Duration::from_secs(10) {
            self.act(action, args.clone(), panel, random);
            std::thread::park_timeout(Duration::from_millis(20));
        }
    }

    fn write(&mut self, text: &str, random: &mut Random) {
        let who = self.who(false, random);
        let text = text.to_owned();
        let _judged = self.ask(who, &Request::Type { text });
        self.look(random);
    }

    /// The panel of view `view` that the window drew last.
    fn panel(&mut self, view: &str) -> Option<u64> {
        fn find(node: &Value, view: &str) -> Option<u64> {
            match node {
                Value::Array(of) => of.iter().rev().find_map(|n| find(n, view)),
                Value::Object(map) if map.get("view").is_some_and(|v| v == view) => {
                    map.get("id")?.as_u64()
                }
                Value::Object(map) => map.values().find_map(|n| find(n, view)),
                _ => None,
            }
        }
        let snapshot = self.ask(0, &Request::Snapshot { unredacted: false });
        find(&snapshot["regions"], view)
    }

    /// Does `action` without a look.
    fn step(&mut self, action: &str, args: Value, panel: Option<u64>) -> Value {
        let action = action.to_owned();
        let request = Request::Do {
            action,
            args,
            panel,
        };
        self.ask(0, &request)
    }

    /// Brings the room with the messages to the front, and gives its panel's
    /// number. The walk may have left the window so that it does not open,
    /// and an account that is still loading has no space yet: the first room
    /// of what the navigator shows then is another one, so it stays closed.
    fn open_room(&mut self) -> Option<u64> {
        let keys = "escape escape".to_owned();
        let _judged = self.ask(0, &Request::Keys { keys });
        if self.panel("timeline").is_none() {
            for (action, args) in [
                ("workspace::OpenNavigator", Value::Null),
                ("navigator::ClearFilter", Value::Null),
                ("navigator::BrowseAccount", json!({ "account": 1 })),
                ("navigator::ShowNthSpace", json!({ "space": 1 })),
                ("navigator::OpenNthRoom", json!({ "room": 1 })),
            ] {
                let answer = self.step(action, args, None);
                if action == "navigator::ShowNthSpace" && answer["result"] == "error" {
                    return None;
                }
            }
        }
        let room = self.panel("timeline")?;
        let panel = json!({ "panel": room });
        let _judged = self.step("tab_group::ActivatePanel", panel, None);
        Some(room)
    }

    /// Opens the room, trying for at most ten seconds: each account loads in
    /// its own time, and what the other one shows says nothing of this one.
    fn open_room_in_time(&mut self) -> Option<u64> {
        let begun = Instant::now();
        loop {
            let room = self.open_room();
            if room.is_some() || begun.elapsed() >= Duration::from_secs(10) {
                return room;
            }
            std::thread::park_timeout(Duration::from_millis(20));
        }
    }

    /// Takes `action` in the room's panel, with its latest message
    /// selected, and looks a moment later, since some views fill in then.
    fn visit(&mut self, action: &str, args: Value, random: &mut Random) {
        let room = self.open_room();
        let _judged = self.step("timeline::SelectNewestRow", Value::Null, room);
        self.take(action, args, room, random);
        std::thread::park_timeout(Duration::from_millis(20));
        self.look(random);
    }

    /// Visits, one after another, the places where each planted text shows.
    fn tour(&mut self, random: &mut Random) {
        for marker in [
            ACCOUNT_LABEL,
            SECOND_LABEL,
            SPACE_NAME,
            OTHER_ROOM,
            INVITED_TO,
            PROFILE,
        ] {
            self.until(marker, random);
        }
        let room = self.open_room_in_time();
        for marker in [
            ROOM_NAME,
            BODY,
            HTML_BODY,
            LATEST_BODY,
            THREAD_ROOT,
            SENDER_NAME,
        ] {
            self.until(marker, random);
        }
        // A module's action is there once the room's settings have been read.
        self.act_until("planted_tests::Tell", &Value::Null, room, MODULE, random);
        for text in [
            format!("/{COMMAND}"),
            format!("/{COMMAND} more"),
            DRAFT.to_owned(),
        ] {
            self.visit("timeline::FocusComposer", Value::Null, random);
            self.act("input::SelectAll", Value::Null, None, random);
            self.write(&text, random);
            if text != DRAFT {
                self.act("composer::Send", json!({}), None, random);
            }
        }
        let line = json!({ "line": format!("/{COMMAND} {DRAFT}") });
        self.visit("composer::RunCommand", line, random);
        for action in [
            "timeline::ViewSource",
            "timeline::OpenMembers",
            "timeline::OpenSpaceMembers",
            "room_info::Open",
            "person::Open",
            "manage::Open",
            "room::OpenSettings",
            "search::InRoom",
            "search::InAccount",
            "search::InAllAccounts",
            "planted_tests::Threads",
            "timeline::ShowRowNotes",
            "timeline::ShowReactions",
            "timeline::ShowReaders",
            "timeline::DeleteMessage",
            "timeline::Forward",
            "timeline::CopyPermalink",
            "timeline::BanSender",
            "timeline::Reply",
            "timeline::PickReaction",
            "timeline::SelectText",
            "invite::Open",
            "room::Leave",
            "notifications::OpenInbox",
            "tasks::Open",
            "workspace::OpenSettings",
            "workspace::OpenLog",
            "workspace::OpenAccountManager",
            "workspace::NewTab",
            "features::Open",
            "palette::Open",
            "switcher::Open",
            "navigator::OpenCreateJoin",
            "profile::OpenSwitcher",
            "verification::Open",
            "context_menu::Open",
        ] {
            self.visit(action, json!({}), random);
        }
        // The third message begins a thread.
        let room = self.open_room();
        for action in [
            "timeline::SelectOldestRow",
            "timeline::SelectNextRow",
            "timeline::SelectNextRow",
            "planted_tests::Thread",
        ] {
            let _judged = self.step(action, Value::Null, room);
        }
        self.look(random);
        // What is searched for, and what is found.
        self.visit("search::InRoom", Value::Null, random);
        self.write(LATEST_BODY, random);
        self.act("search::SelectFirst", Value::Null, None, random);
        self.act("search::Open", json!({}), None, random);
        let name = json!({ "name": LAYOUT });
        let save = "workspace::SaveLayout";
        self.act_until(save, &name, None, LAYOUT, random);
        self.visit("workspace::OpenLayout", name.clone(), random);
        self.visit("workspace::DeleteLayout", name, random);
        self.act("workspace::OpenNavigator", Value::Null, None, random);
        self.act("navigator::FocusFilter", Value::Null, None, random);
        self.write(FILTER, random);
        self.act("navigator::ClearFilter", Value::Null, None, random);
        let secret = json!({
            "homeserver": "http://127.0.0.1:1",
            "user": SENDER_NAME,
            "password": PASSWORD,
        });
        self.act("account_manager::AddPassword", secret, None, random);
    }
}

/// A request of every kind, with nothing planted in it.
fn every_kind() -> Vec<Request> {
    let no_action = Request::Do {
        action: "planted_tests::Missing".to_owned(),
        args: Value::Null,
        panel: None,
    };
    vec![
        Request::Hello {
            token: "not the token".to_owned(),
            protocol_version: PROTOCOL_VERSION,
        },
        Request::Actions,
        no_action,
        Request::Keys {
            keys: "escape".to_owned(),
        },
        Request::Snapshot { unredacted: true },
        Request::Type {
            text: "x".to_owned(),
        },
        Request::Idle,
        Request::Logs {
            since: 0,
            show: vec!["said".to_owned()],
        },
        Request::Screenshot {
            path: "shot.png".to_owned(),
        },
        Request::Shutdown,
        Request::Session,
        Request::A11yDump { unredacted: true },
        Request::Stall { ms: 1 },
    ]
}

/// What the walk draws its requests from.
struct Walk {
    /// Every action it may take: its name and the schema of its arguments.
    actions: Vec<(String, Value)>,
    /// What those schemas refer to.
    defs: Value,
    /// The key map's bindings, as `keys` takes them, and [`KEYS`].
    keys: Vec<String>,
    /// The directory a file is named in.
    files: String,
}

impl Walk {
    fn new(world: &mut World, temp: &Temp) -> Self {
        let mut generator = schemars::SchemaGenerator::default();
        let _schemas = world.cx.update(|cx| cx.action_schemas(&mut generator));
        let defs = generator.take_definitions(true).into_iter().collect();
        let reply = world.ask(0, &Request::Actions);
        let all = reply["actions"].as_array().expect("actions").clone();
        let name = |action: &Value| action["name"].as_str().expect("a name").to_owned();
        let apart =
            |name: &str| NEVER.contains(&name) || APART.iter().any(|space| name.starts_with(space));
        let walked = || all.iter().filter(|action| !apart(&name(action)));
        let files = temp.0.join("files");
        std::fs::create_dir_all(&files).expect("a directory");
        Self {
            actions: walked()
                .map(|action| (name(action), action["schema"].clone()))
                .collect(),
            defs: Value::Object(defs),
            keys: walked()
                .filter_map(|action| Some(action["binding"].as_str()?.to_owned()))
                .chain(KEYS.iter().map(|key| (*key).to_owned()))
                .collect(),
            files: files.to_str().expect("a UTF-8 path").to_owned(),
        }
    }

    /// The next request, for a window with `panels`: two in three are input,
    /// and the rest are of any kind.
    fn request(&self, panels: &[u64], random: &mut Random) -> Request {
        match random.below(12) {
            0..=3 => random.pick(&every_kind()).clone(),
            4 | 5 => Request::Type {
                text: random
                    .pick(&[
                        format!("/{COMMAND}"),
                        format!("/{COMMAND} more"),
                        DRAFT.to_owned(),
                        FILTER.to_owned(),
                    ])
                    .clone(),
            },
            6 | 7 => Request::Keys {
                keys: random.pick(&self.keys).clone(),
            },
            _ => {
                let (action, schema) = random.pick(&self.actions).clone();
                let args = argument(&schema, &self.defs, "", random, &self.files);
                let panel = match random.below(3) {
                    0 if !panels.is_empty() => Some(*random.pick(panels)),
                    _ => None,
                };
                Request::Do {
                    action,
                    args,
                    panel,
                }
            }
        }
    }

    /// Takes `steps` requests, each as a session drawn at random, and looks
    /// at the window after each that is input.
    fn take(&self, world: &mut World, steps: u64, random: &mut Random) {
        for step in 0..steps {
            if step % 40 == 0 {
                let _reset = world.step("workspace::ResetLayout", Value::Null, None);
                let _room = world.open_room();
            }
            let snapshot = world.ask(0, &Request::Snapshot { unredacted: false });
            let mut numbers = Vec::new();
            panels(&snapshot["regions"], &mut numbers);
            let request = self.request(&numbers, random);
            let who = random.below(world.asked.len());
            let _judged = world.ask(who, &request);
            if matches!(
                request,
                Request::Do { .. } | Request::Keys { .. } | Request::Type { .. }
            ) {
                world.look(random);
            }
        }
    }
}

/// The numbers of the panels in `node`.
fn panels(node: &Value, found: &mut Vec<u64>) {
    match node {
        Value::Array(of) => of.iter().for_each(|node| panels(node, found)),
        Value::Object(map) => {
            if map.contains_key("view") {
                found.extend(map.get("id").and_then(Value::as_u64));
            }
            map.values().for_each(|node| panels(node, found));
        }
        _ => {}
    }
}

/// AG-8 over a whole session: a tour of the places that show planted text,
/// every kind of request in every session, and a random walk.
#[gpui::test]
fn no_reply_carries_planted_text_without_its_permit(cx: &mut TestAppContext) {
    let number = |name: &str, usual: u64| {
        std::env::var(name).map_or(usual, |text| text.parse().expect("a number"))
    };
    let seed = number("PLANTED_SEED", 58);
    let steps = number("PLANTED_STEPS", 40);
    let mut random = Random(seed);

    cx.executor().allow_parking();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let servers = [Homeserver::start(), Homeserver::start()];
    let temp = Temp::new();
    let manager = temp.manager(&runtime, &servers);
    let mut world = World::open(cx, &temp, manager, &servers);
    world.tour(&mut random);
    for who in 0..world.asked.len() {
        for request in every_kind() {
            let _judged = world.ask(who, &request);
        }
    }
    let walk = Walk::new(&mut world, &temp);
    walk.take(&mut world, steps, &mut random);

    // Everything wrong is told at once, so that one leak hides no other.
    let mut wrong: Vec<String> = Vec::new();
    for (leak, (times, first)) in &world.leaks {
        let Leak { place, at, why } = leak;
        wrong.push(format!(
            "{place} at {at} {why}: {times} times, first {first}"
        ));
    }
    for plant in PLANTS {
        let needed = !matches!(plant.out, Out::Never | Out::Unmet);
        if needed && !world.seen.iter().any(|(place, _)| *place == plant.place) {
            wrong.push(format!("{} was never seen in clear", plant.place));
        }
    }
    for fixture in [false, true] {
        for kind in kinds() {
            if !world.judged.contains_key(&(kind.as_str(), fixture)) {
                wrong.push(format!("no {kind} was judged (fixture session: {fixture})"));
            }
        }
    }
    for code in ["refused", "not_fixture_session"] {
        if !world.errors.contains(&(code.to_owned(), false)) {
            wrong.push(format!("no {code} was met outside a fixture session"));
        }
    }
    assert!(
        wrong.is_empty(),
        "seed {seed}, {steps} steps:\n{}",
        wrong.join("\n")
    );
}

/// What the endpoint answers before a request reaches the window repeats
/// nothing it was sent.
#[test]
fn a_connections_own_answers_repeat_nothing() {
    let temp = Temp::new();
    let dir = temp.0.join("automation");
    super::create_private_dir(&dir).expect("the directory");
    let raw = [7_u8; 32];
    let token = super::hex(&raw);
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let (endpoint, listener) = {
        let _guard = runtime.enter();
        super::listen(&dir, std::process::id(), &raw).expect("the endpoint")
    };
    let (jobs, _nobody) = tokio::sync::mpsc::channel::<super::Job>(1);
    let _serving = runtime.spawn(super::accept_loop(listener, token.clone(), jobs, dir));

    let hello = |token: &str, protocol_version: u32| {
        json!({ "op": "hello", "token": token, "protocol_version": protocol_version }).to_string()
    };
    let known = hello(&token, PROTOCOL_VERSION);
    let unknown = json!({ "op": BODY, "text": BODY }).to_string();
    let untyped = json!({ "op": "do", "action": { "name": BODY } }).to_string();
    // The lines of one connection, and the codes that answer them.
    for (lines, codes) in [
        (vec![format!("GET /{BODY}")], vec!["unauthorized"]),
        (vec![hello(BODY, PROTOCOL_VERSION)], vec!["unauthorized"]),
        (
            vec![hello(&token, PROTOCOL_VERSION + 1)],
            vec!["protocol_mismatch"],
        ),
        (
            vec![known, BODY.to_owned(), unknown, untyped],
            vec!["", "bad_request", "bad_request", "bad_request"],
        ),
    ] {
        let stream = if let Some(name) = endpoint.strip_prefix("ns:") {
            let name = name.to_ns_name::<GenericNamespaced>();
            Stream::connect(name.expect("a name"))
        } else {
            let path = endpoint.strip_prefix("fs:").unwrap_or(&endpoint);
            let path = path.to_fs_name::<GenericFilePath>();
            Stream::connect(path.expect("a path"))
        };
        let mut stream = BufReader::new(stream.expect("a connection"));
        for (line, code) in lines.iter().zip(codes) {
            let sent = format!("{line}\n");
            stream.get_mut().write_all(sent.as_bytes()).expect("sent");
            let mut reply = String::new();
            let _length = stream.read_line(&mut reply).expect("an answer");
            let value: Value = serde_json::from_str(&reply).expect("a reply is JSON");
            assert_eq!(value["code"].as_str().unwrap_or(""), code, "{reply}");
            for piece in BODY.as_bytes().windows(PIECE) {
                let piece = std::str::from_utf8(piece).expect("letters");
                assert!(!reply.contains(piece), "{reply}");
            }
        }
    }
}
